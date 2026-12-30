//! Questions to git, answered on a few threads, and changes made with it.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use dendrolith_app::effects::*;
use dendrolith_app::tr::t;
use dendrolith_git::diff::Diff;
use dendrolith_git::log::Log;
use dendrolith_git::{Oid, blame, conflict, detail, find, log, refs, run, status};

type Run = Box<dyn FnOnce() + Send>;

/// Ten threads: two of them only for what somebody waits for, so that a page
/// is there at once while a hundred repositories are looked through.
pub struct Pool {
    line: Arc<(Mutex<(VecDeque<Run>, VecDeque<Run>)>, Condvar)>,
}

impl Pool {
    pub fn new() -> Pool {
        let line: Arc<(Mutex<(VecDeque<Run>, VecDeque<Run>)>, Condvar)> = Arc::default();
        for n in 0..10 {
            let line = line.clone();
            std::thread::Builder::new()
                .name(format!("git {n}"))
                .spawn(move || {
                    loop {
                        let mut l = line.0.lock().unwrap();
                        let next = loop {
                            if let Some(r) = l.0.pop_front() {
                                break r;
                            }
                            if n >= 2
                                && let Some(r) = l.1.pop_front()
                            {
                                break r;
                            }
                            l = line.1.wait(l).unwrap();
                        };
                        drop(l);
                        next();
                    }
                })
                .expect("a thread can be made");
        }
        Pool { line }
    }

    pub fn add(&self, soon: bool, run: Run) {
        let mut l = self.line.0.lock().unwrap();
        if soon { l.0.push_back(run) } else { l.1.push_back(run) }
        drop(l);
        // Any of them may be the one that must not take it.
        self.line.1.notify_all();
    }
}

/// Whether somebody looks at an empty place meanwhile.
pub fn is_soon(op: &AskOp) -> bool {
    !matches!(op, AskOp::Status { .. } | AskOp::Refs { .. } | AskOp::Pins { .. } | AskOp::Log { most: 0, .. } | AskOp::Logs { most: 0, .. })
}

/// Does the same for each, a few at a time, and keeps their order.
fn each<T: Sync, R: Send>(all: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let out: Mutex<Vec<(usize, R)>> = Mutex::default();
    std::thread::scope(|s| {
        for _ in 0..all.len().min(6) {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(x) = all.get(i) else { break };
                    let r = f(x);
                    out.lock().unwrap().push((i, r));
                }
            });
        }
    });
    let mut out = out.into_inner().unwrap();
    out.sort_by_key(|o| o.0);
    out.into_iter().map(|o| o.1).collect()
}

/// Repositories whose index was put in order, and when.
static KEPT: Mutex<Option<HashMap<PathBuf, Instant>>> = Mutex::new(None);

/// When git takes long to say what changed, it reads files again because its
/// notes of them are old. A plain `git status` writes them anew.
fn put_in_order(dir: &Path) {
    let mut k = KEPT.lock().unwrap();
    let all = k.get_or_insert_default();
    if all.get(dir).is_some_and(|t| t.elapsed() < Duration::from_secs(600)) {
        return;
    }
    all.insert(dir.into(), Instant::now());
    drop(k);
    let _ = run::command(dir).args(["status", "--porcelain", "--untracked-files=no", "--ignore-submodules=all"]).output();
}

fn local(files: &[Local], how: How, stop: &AtomicBool) -> Result<Vec<Piece>, String> {
    let mut by: BTreeMap<(usize, u32), (PathBuf, Vec<&Local>)> = BTreeMap::new();
    let mut order: Vec<u32> = vec![];
    for f in files {
        let n = order.iter().position(|r| *r == f.repo).unwrap_or_else(|| {
            order.push(f.repo);
            order.len() - 1
        });
        by.entry((n, f.repo)).or_insert_with(|| (f.dir.clone(), vec![])).1.push(f);
    }
    // Each side of each repository is a question of its own.
    let mut parts: Vec<(u32, &PathBuf, &Vec<&Local>, bool)> = vec![];
    for ((_, repo), (dir, some)) in &by {
        if some.iter().any(|f| f.unstaged || f.fresh || f.conflict) {
            parts.push((*repo, dir, some, false));
        }
        if some.iter().any(|f| f.staged) {
            parts.push((*repo, dir, some, true));
        }
    }
    let ask = |dir: &Path, staged: bool, names: &[String]| -> Result<Diff, String> {
        let mut all = Diff::default();
        // A command can't be longer than a megabyte.
        for some in names.chunks(1500) {
            let d = detail::local(dir, staged, some, how.blank, how.context, stop)?;
            if all.files.is_empty() { all = d } else { all.join(d) }
        }
        Ok(all)
    };
    let done = each(&parts, |(repo, dir, some, staged)| -> Result<Piece, String> {
        let mut conflicts = vec![];
        let mut diff = Diff::default();
        if *staged {
            let names: Vec<String> = some.iter().filter(|f| f.staged).flat_map(|f| std::iter::once(f.path.clone()).chain(f.from.clone())).collect();
            diff = ask(dir, true, &names)?;
        } else {
            let mut settled = vec![];
            for f in some.iter().filter(|f| f.conflict) {
                let text = std::fs::read_to_string(dir.join(&f.path)).unwrap_or_default();
                let lines: Vec<&str> = text.lines().collect();
                if conflict::find(&lines).is_empty() { settled.push(f.path.clone()) } else { conflicts.push((f.path.clone(), text)) }
            }
            if !settled.is_empty() {
                diff.join(detail::settled(dir, &settled, how.blank, how.context, stop)?);
            }
            let names: Vec<String> = some.iter().filter(|f| f.unstaged).map(|f| f.path.clone()).collect();
            if !names.is_empty() {
                diff.join(ask(dir, false, &names)?);
            }
            for f in some.iter().filter(|f| f.fresh) {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                diff.join(detail::fresh(dir, &f.path));
            }
            // As they stand in the list.
            let place: HashMap<&str, usize> = some.iter().enumerate().map(|(i, f)| (f.path.as_str(), i)).collect();
            diff.files.sort_by_key(|f| place.get(f.path.as_str()).copied().unwrap_or(usize::MAX));
        }
        Ok(Piece { repo: *repo, dir: (*dir).clone(), staged: *staged, diff: Arc::new(diff), conflicts })
    });
    done.into_iter().collect()
}

pub fn ask(op: &AskOp) -> Told {
    let told = |r: Result<Told, String>| r.unwrap_or_else(Told::Failed);
    match op {
        AskOp::Find { root, stop } => {
            // Inside a repository the outermost one is opened: it holds the others.
            let top = find::outermost(root).unwrap_or_else(|| root.clone());
            if !top.is_dir() {
                return Told::Failed(t("The folder isn't there any more"));
            }
            Told::Found(find::find(&top, stop))
        }
        AskOp::Status { dir, git, .. } => {
            let from = Instant::now();
            let (s, fresh) = std::thread::scope(|s| {
                let fresh = s.spawn(|| run::ask(dir, &["rev-list", "-n", "500", "HEAD", "--not", "--remotes", "--"]).unwrap_or_default());
                (status::read(dir, git), fresh.join().unwrap_or_default())
            });
            let took = from.elapsed();
            if took > Duration::from_millis(300) {
                put_in_order(dir);
            }
            let fresh = fresh.split(|b| *b == b'\n').filter_map(Oid::read).collect();
            told(s.map(|s| Told::Status(Box::new(s), fresh, took.as_millis() as u32)))
        }
        AskOp::Refs { dir } => told(refs::read(dir).map(|r| Told::Refs(Box::new(r)))),
        AskOp::Pins { dir, subs } => Told::Pins(each(subs, |(id, inner, path)| {
            let pin = find::pin(dir, inner);
            // A pin that isn't here yet is at least one commit ahead.
            let apart = pin.map(|p| find::apart(path, "HEAD", &p.to_string()).unwrap_or((0, 1)));
            (*id, pin, apart)
        })),
        AskOp::Log { dir, spec, most, stop } => told(log::read(dir, spec, *most, stop).map(|l| Told::Log(Arc::new(l)))),
        AskOp::Logs { dirs, own, most, stop } => {
            let spec = log::Spec { own: *own, ..Default::default() };
            let all: Vec<(u32, Arc<Log>)> = each(dirs, |(id, dir)| (*id, log::read(dir, &spec, *most, stop).ok()))
                .into_iter()
                .filter_map(|(id, l)| Some((id, Arc::new(l?))))
                .collect();
            Told::Log(Arc::new(Log::merge(&all)))
        }
        AskOp::Local { files, how, stop } => told(local(files, *how, stop).map(Told::Local)),
        AskOp::Commit { dir, from, rev, file, how, stop } => std::thread::scope(|s| {
            let commit = s.spawn(|| detail::commit(dir, rev));
            let diff = detail::changes(dir, from.as_deref(), rev, file.as_deref(), how.blank, how.context, stop);
            told(commit.join().unwrap_or_else(|_| Err(String::new())).and_then(|c| {
                let mut d = diff?;
                // New files lie in a stash as a commit of their own.
                if from.as_ref().is_some_and(|f| *f == format!("{rev}^1"))
                    && let Some(third) = c.parents.get(2)
                {
                    d.join(detail::changes(dir, None, &third.to_string(), None, how.blank, how.context, stop)?);
                }
                Ok(Told::Commit(Box::new(c), Arc::new(d)))
            }))
        }),
        AskOp::Blame { dir, rev, file } => told(blame::read(dir, rev, file).map(|b| Told::Blame(Arc::new(b)))),
        AskOp::Files { dir } => told(run::ask(dir, &["ls-files", "-z"]).map(|b| Told::Files(b.split(|c| *c == 0).filter(|l| !l.is_empty()).map(|l| String::from_utf8_lossy(l).into_owned()).collect()))),
        AskOp::Text { dir, args } => told(run::ask(dir, args).map(|b| Told::Text(String::from_utf8_lossy(&b).into_owned()))),
    }
}

fn step(s: &Step, stop: &AtomicBool, tell: &(dyn Fn(&str) + Sync)) -> Result<Vec<u8>, String> {
    if let Some((path, body)) = &s.writes {
        let p = s.dir.join(path);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(&p, body).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    if s.args.is_empty() {
        return Ok(vec![]);
    }
    let from = Instant::now();
    loop {
        let o = run::change(&s.dir, &s.args, s.input.as_deref(), &s.env, stop, tell);
        // Another program has the index in hand for a moment.
        if !o.ok && o.err.contains("index.lock") && from.elapsed() < Duration::from_secs(3) && !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(80));
            continue;
        }
        if !o.ok {
            return Err(o.err);
        }
        if let Some(e) = &s.expects
            && String::from_utf8_lossy(&o.out).trim() != e
        {
            return Err(t("Something else has changed here since then."));
        }
        return Ok(o.out);
    }
}

pub fn job(j: &Job, tell: &(dyn Fn(&str) + Sync)) -> Did {
    let mut did = Did { ok: true, outs: vec![vec![]; j.steps.len()], ..Did::default() };
    let results: Mutex<Vec<(usize, Result<Vec<u8>, String>)>> = Mutex::default();
    let run = |some: &[usize]| {
        for i in some {
            let s = &j.steps[*i];
            if j.stop.load(Ordering::Relaxed) {
                results.lock().unwrap().push((*i, Err(String::new())));
                break;
            }
            let r = step(s, &j.stop, tell);
            let over = r.is_err() && !s.or_not;
            let r = if r.is_err() && s.or_not { Ok(vec![]) } else { r };
            results.lock().unwrap().push((*i, r));
            if over {
                break;
            }
        }
    };
    if j.apart {
        let mut by: Vec<(&PathBuf, Vec<usize>)> = vec![];
        for (i, s) in j.steps.iter().enumerate() {
            match by.iter_mut().find(|b| *b.0 == s.dir) {
                Some(b) => b.1.push(i),
                None => by.push((&s.dir, vec![i])),
            }
        }
        each(&by, |b| run(&b.1));
    } else {
        run(&(0..j.steps.len()).collect::<Vec<_>>());
    }
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|r| r.0);
    let mut words: Vec<String> = vec![];
    for (i, r) in results {
        match r {
            Ok(o) => did.outs[i] = o,
            Err(e) => {
                if did.ok {
                    (did.ok, did.at) = (false, i);
                }
                did.bad.push(i);
                let e = if j.apart { format!("{}: {e}", j.steps[i].dir.file_name().unwrap_or_default().to_string_lossy()) } else { e };
                if !words.contains(&e) {
                    words.push(e);
                }
            }
        }
    }
    did.error = words.join("\n\n");
    did.stopped = !did.ok && j.stop.load(Ordering::Relaxed);
    did
}
