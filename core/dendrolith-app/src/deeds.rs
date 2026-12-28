//! Commands that change something with git: each is asked for in words, made
//! into steps and begun as a task.

use std::collections::HashSet;
use std::path::PathBuf;

use crux_core::Command;
use dendrolith_git::Oid;
use dendrolith_git::find::Kind;
use dendrolith_git::log::Spec;
use dendrolith_git::status::{Entry, Under, What as Is};

use crate::app::*;
use crate::effects::*;
use crate::jobs;
use crate::model::*;
use crate::run::{commits, go, go_changes, open_panel, picked, repo_of};
use crate::tr::{t, tf, tn};

/// The repository a command is about: named first in what follows it, or the
/// one that is looked at.
pub fn target<'a>(w: &'a Win, arg: &str) -> Option<&'a Repo> {
    let named = arg.split(' ').next().and_then(|a| a.parse().ok()).and_then(|id| w.repo(id));
    named
        .or_else(|| w.picked())
        .or_else(|| match &w.place {
            Place::History(_) => w.history.picked.last().and_then(|i| repo_of(w, *i)).and_then(|id| w.repo(id)),
            _ => w.files.last().and_then(|f| w.repo(f.repo)),
        })
        .or_else(|| w.repos.iter().find(|r| r.is_real()))
}

fn rest(arg: &str) -> &str {
    arg.split_once(' ').map_or("", |a| a.1)
}

/// Those of them that have a commit to come back to.
fn heads(w: &Win, all: &[u32]) -> Vec<u32> {
    all.iter().copied().filter(|id| w.repo(*id).and_then(|r| r.status.as_ref()).is_some_and(|s| !s.head.is_none())).collect()
}

/// Asks before a task that can't be taken back, or that others will see.
fn confirm(window: u32, title: String, text: String, button: String, danger: bool, task: Task) -> Cmd {
    ask(window, title, text, vec![button, t("Cancel")], danger.then_some(0), move |n| (n == 0).then(|| Event::Task { window, task: Box::new(task) }))
}

fn text(name: &str, value: &str, hint: &str) -> Slot {
    Slot { name: t(name), value: value.into(), hint: hint.into(), kind: "text".into(), options: vec![] }
}
fn check(name: &str, on: bool) -> Slot {
    Slot { name: t(name), value: on.to_string(), kind: "check".into(), ..Slot::default() }
}
fn choice(name: &str, value: &str, options: Vec<String>) -> Slot {
    Slot { name: t(name), value: value.into(), kind: "choice".into(), options, ..Slot::default() }
}
fn long(name: &str, value: &str) -> Slot {
    Slot { name: t(name), value: value.into(), kind: "long".into(), ..Slot::default() }
}
fn folder(name: &str, value: &str) -> Slot {
    Slot { name: t(name), value: value.into(), kind: "folder".into(), ..Slot::default() }
}

/// Blanks can't be in the name of a branch; people type them.
fn branch_name(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join("-")
}

fn task(window: u32, t: Task) -> Option<Event> {
    Some(Event::Task { window, task: Box::new(t) })
}

pub fn run(m: &mut Model, window: u32, id: &str, arg: &str) -> Cmd {
    match id.split('.').next().unwrap_or("") {
        "file" => files(m, window, id, arg),
        "commit" => committing(m, window, id, arg),
        "repo" | "all" | "remote" => repos(m, window, id, arg),
        "sub" | "tree" => subs(m, window, id, arg),
        "stash" => stashes(m, window, id, arg),
        "branch" | "tag" => branches(m, window, id, arg),
        "log" => history(m, window, id, arg),
        "flow" => flow(m, window, id, arg),
        "under" => under(m, window, id, arg),
        _ => done(),
    }
}

// ----- files -----------------------------------------------------------------------

pub fn discard(m: &mut Model, window: u32) -> Cmd {
    let Some(w) = m.win(window) else { return done() };
    let some = picked(w).into_iter().flat_map(|(r, all)| all.into_iter().map(|e| FileId { repo: r.id, path: e.path.clone() })).collect();
    discard_some(m, window, some)
}

pub fn discard_some(m: &mut Model, window: u32, some: Vec<FileId>) -> Cmd {
    let Some(w) = m.win(window) else { return done() };
    let mut parts: Vec<(&Repo, Vec<&Entry>)> = vec![];
    for f in &some {
        if let (Some(r), Some(e)) = (w.repo(f.repo), w.entry(f))
            && !w.is_nested(r, e)
        {
            match parts.iter_mut().find(|p| p.0.id == r.id) {
                Some(p) => p.1.push(e),
                None => parts.push((r, vec![e])),
            }
        }
    }
    let n: usize = parts.iter().map(|p| p.1.len()).sum();
    if n == 0 {
        return done();
    }
    let (mut steps, mut trash, mut lost) = (vec![], vec![], false);
    let mut back = Back::No;
    let ids: Vec<u32> = parts.iter().map(|p| p.0.id).collect();
    for (r, all) in &parts {
        let git = jobs::discard(r, all);
        // What there was is kept as a commit nobody sees, to come back from.
        let keep: Vec<String> = all.iter().filter(|e| e.what == Is::Changed && e.y != b'D' && e.x != b'D' && e.x != b'A' && e.x != b'R' && !e.sub).map(|e| e.path.clone()).collect();
        lost |= all.iter().any(|e| e.what == Is::Conflict || e.sub);
        if !git.is_empty() {
            steps.push(Step::new(&r.path, ["stash", "create"]).or_not());
            if parts.len() == 1 && !keep.is_empty() {
                back = Back::Tree { repo: r.id, step: steps.len() - 1, paths: keep };
            }
        }
        steps.extend(git);
        trash.extend(jobs::trashed(all).iter().map(|p| r.path.join(p).display().to_string()));
    }
    let title = match (&parts[..], n) {
        ([(_, one)], 1) => tf("Discard the changes in {}?", &[one[0].name()]),
        _ => tn("Discard the changes in {} file?|Discard the changes in {} files?", n),
    };
    let text = if !trash.is_empty() { t("New files go to the Trash.") } else if lost { t("This can't be undone.") } else { t("They can be brought back with Undo Git Action.") };
    if steps.is_empty() {
        // Only new files: that is no matter of git.
        return Command::new(move |ctx| async move {
            let buttons = vec![t("Discard"), t("Cancel")];
            if ctx.request_from_shell(ShellOp::Ask { window, title, text, buttons, danger: Some(0) }).await == Answer::Button(0) {
                ctx.notify_shell(ShellOp::Trash { paths: trash });
            }
        });
    }
    let mut job = Task::new(t("Discard"), 0, steps).back(back).after(if trash.is_empty() { After::Nothing } else { After::Trash(trash) });
    job.repos = ids;
    confirm(window, title, text, t("Discard"), true, job)
}

fn files(m: &mut Model, window: u32, id: &str, arg: &str) -> Cmd {
    let home = m.home.clone();
    let w = m.win(window).expect("it is there");
    // Where the last one lies, the next one may too.
    let near = m.known.first().and_then(|k| k.path.parent()).map_or(home, |p| p.to_path_buf()).display().to_string();
    match id {
        "file.create" => {
            let slots = vec![text("Name", "", ""), folder("Folder", &near)];
            form(window, t("New Repository"), slots, t("Create"), move |v| {
                let name = v[0].trim().to_string();
                let path = if name.is_empty() { PathBuf::from(&v[1]) } else { PathBuf::from(&v[1]).join(name) };
                Some(Event::Command { window, id: "file.create-at".into(), arg: path.display().to_string() })
            })
        }
        "file.create-at" => {
            // The folder is made by git: `init` takes one that isn't there.
            let path = PathBuf::from(arg);
            let up = path.parent().map_or(path.clone(), |p| p.to_path_buf());
            let mut j = Task::new(t("New Repository"), 0, vec![Step::new(&up, ["init", "-q", "-b", "main", "--", arg])]).after(After::Open(path));
            j.repos.clear();
            begin(m, window, j)
        }
        "file.clone" => {
            let slots = vec![text("Address", arg, "https://… git@…"), folder("Folder", &near), text("Name", "", &t("As in the address")), check("With submodules", true)];
            form(window, t("Clone"), slots, t("Clone"), move |v| {
                let url = v[0].trim().trim_start_matches("git clone ").trim().to_string();
                let last = url.trim_end_matches('/').trim_end_matches(".git").rsplit(['/', ':']).next().unwrap_or("").to_string();
                let name = if v[2].trim().is_empty() { last } else { v[2].trim().to_string() };
                if url.is_empty() || name.is_empty() {
                    return None;
                }
                let dir = PathBuf::from(&v[1]);
                let mut a = vec!["clone".to_string(), "--progress".into()];
                if v[3] == "true" {
                    a.extend(["--recurse-submodules".into(), "--jobs=8".into()]);
                }
                a.extend(["--".into(), url, name.clone()]);
                let mut j = Task::new(tf("Clone {}", &[&name]), 0, vec![Step::new(&dir, a)]).after(After::Open(dir.join(&name)));
                j.repos.clear();
                task(window, j)
            })
        }
        "file.export" => {
            let some = picked(w);
            let parts: Vec<(u32, PathBuf, Vec<String>)> = some.iter().map(|(r, e)| (r.id, r.path.clone(), e.iter().map(|e| e.path.clone()).collect())).collect();
            let Some((repo, dir, paths)) = parts.into_iter().next() else { return done() };
            let name = format!("{}.patch", paths[0].rsplit('/').next().unwrap_or("changes"));
            save(window, name, move |to| {
                let mut a = vec!["diff".to_string(), "--binary".into(), format!("--output={to}"), "HEAD".into(), "--".into()];
                a.extend(paths);
                Task::new(t("Export as Patch"), repo, vec![Step::new(&dir, a)])
            })
        }
        // Git forgets the file; it stays in the folder.
        "file.untrack" => {
            let some = picked(w);
            let mut j = Task::new(t("Stop Tracking"), 0, vec![]);
            j.repos.clear();
            for (r, all) in some {
                let all: Vec<&str> = all.iter().filter(|e| e.what != Is::Untracked).map(|e| e.path.as_str()).collect();
                if !all.is_empty() {
                    j.steps.push(Step::new(&r.path, ["rm", "-r", "-q", "--cached"]).paths(all));
                    j.repos.push(r.id);
                }
            }
            begin(m, window, j)
        }
        // One side of a conflict for whole files.
        "file.ours" | "file.theirs" => {
            let ours = id == "file.ours";
            let mut j = Task::new(t("Settle a Conflict"), 0, vec![]);
            j.repos.clear();
            for (r, all) in picked(w) {
                let all: Vec<&&Entry> = all.iter().filter(|e| e.what == Is::Conflict).collect();
                let (gone, there): (Vec<&&Entry>, Vec<&&Entry>) = all.into_iter().partition(|e| if ours { e.x == b'D' } else { e.y == b'D' });
                if !gone.is_empty() {
                    j.steps.push(Step::new(&r.path, ["rm", "-q", "--force"]).paths(gone.iter().map(|e| e.path.as_str())));
                }
                if !there.is_empty() {
                    let paths = || there.iter().map(|e| e.path.as_str());
                    j.steps.push(Step::new(&r.path, ["checkout", "-q", if ours { "--ours" } else { "--theirs" }]).paths(paths()));
                    j.steps.push(Step::new(&r.path, ["add"]).paths(paths()));
                }
                j.repos.push(r.id);
            }
            begin(m, window, j)
        }
        _ => done(),
    }
}

fn save(window: u32, name: String, make: impl FnOnce(String) -> Task + Send + 'static) -> Cmd {
    Command::new(move |ctx| async move {
        if let Answer::Words(v) = ctx.request_from_shell(ShellOp::SavePanel { window, name }).await
            && let Some(to) = v.into_iter().next()
        {
            ctx.send_event(Event::Task { window, task: Box::new(make(to)) });
        }
    })
}

// ----- committing ------------------------------------------------------------------

fn committing(m: &mut Model, window: u32, id: &str, arg: &str) -> Cmd {
    let pointers = m.settings.pointers;
    let w = m.win_mut(window).expect("it is there");
    match id {
        "commit.signoff" | "commit.bare" => {
            let d = w.draft_mut();
            if id == "commit.bare" { d.bare = !d.bare } else { d.signoff = !d.signoff }
            w.draft_stamp += 1;
            crux_core::render::render()
        }
        "commit.amend" => {
            let Some(r) = w.owner().and_then(|id| w.repo(id)) else { return done() };
            let (repo, dir) = (r.id, r.path.clone());
            w.draft_stamp += 1;
            let d = w.draft_mut();
            d.amend = !d.amend;
            if !d.amend {
                // The message that was put here goes; one that was written stays.
                if d.text() == d.loaded {
                    (d.subject, d.body) = Default::default();
                }
                d.loaded.clear();
                return crux_core::render::render();
            }
            if !d.text().is_empty() {
                return crux_core::render::render();
            }
            both(crux_core::render::render(), ask_git(AskOp::Text { dir, args: ["log", "-1", "--format=%B"].map(String::from).to_vec() }, move |out| Event::Message { window, repo, out }))
        }
        // Leaves a repository out of a commit in all, or takes it in again.
        "commit.without" => {
            if let Ok(r) = arg.parse::<u32>()
                && !w.without.remove(&r)
            {
                w.without.insert(r);
            }
            w.list_stamp += 1;
            crux_core::render::render()
        }
        "commit.now" | "commit.push" => {
            if w.place != Place::Changes {
                return go_changes(m, window);
            }
            let merging = w.owner().and_then(|id| w.repo(id)).and_then(|r| r.status.as_ref()).filter(|s| s.under.is_some()).map(|s| s.message.clone());
            let conflicts: usize = w.shown().iter().filter(|r| !w.without.contains(&r.id)).filter_map(|r| r.status.as_ref()).map(|s| s.conflicts()).sum();
            if conflicts > 0 && w.owner().is_some() {
                return toast(window, tn("{} conflict is left to settle|{} conflicts are left to settle", conflicts));
            }
            // An unfinished merge brings its own message.
            if let (true, Some(text)) = (w.draft().text().is_empty(), merging) {
                *w.draft_mut() = Draft { amend: w.draft().amend, ..Draft::read(&text) };
            }
            let d = w.draft();
            if d.subject.trim().is_empty() {
                return shell(ShellOp::Perform { window, what: "message".into(), arg: String::new() });
            }
            let plan = jobs::plan(w, pointers);
            if plan.parts.is_empty() {
                let n: usize = w.shown().iter().filter(|r| !w.without.contains(&r.id)).map(|r| count(w, r)).sum();
                if n == 0 {
                    return toast(window, t("There is nothing to commit"));
                }
                let id = id.to_string();
                return ask(window, t("Nothing is staged"), tn("Commit all changes in {} file?|Commit all changes in {} files?", n), vec![t("Stage All and Commit"), t("Cancel")], None, move |b| (b == 0).then_some(Event::StageAnd { window, id }));
            }
            // A commit on no branch is soon lost: in submodules that is the usual state.
            let loose: Vec<&Repo> = plan.parts.iter().filter_map(|p| w.repo(p.repo)).filter(|r| r.kind == Kind::Submodule && r.branch().is_none() && r.status.as_ref().is_some_and(|s| s.under.is_none())).collect();
            if arg != "anyway" && !loose.is_empty() {
                let mut j = Task::new(t("Get onto a Branch"), 0, vec![]);
                j.repos.clear();
                let mut names = vec![];
                for r in &loose {
                    if let Some((name, steps)) = jobs::attach(r) {
                        names.push(format!("{} → {name}", r.name));
                        j.steps.extend(steps);
                        j.repos.push(r.id);
                    }
                }
                j.after = After::Run(if id == "commit.push" { "commit.push" } else { "commit.now" }, "anyway".into());
                let id = id.to_string();
                let title = if loose.len() == 1 { tf("{} is on no branch", &[&loose[0].name]) } else { tn("{} submodule is on no branch|{} submodules are on no branch", loose.len()) };
                let text = t("A commit there is easily lost: no branch leads to it.");
                if names.is_empty() {
                    return ask(window, title, text, vec![t("Commit Anyway"), t("Cancel")], None, move |b| (b == 0).then_some(Event::Command { window, id, arg: "anyway".into() }));
                }
                return ask(window, title, format!("{text}\n\n{}", names.join("\n")), vec![t("Get onto the Branch and Commit"), t("Commit Anyway"), t("Cancel")], None, move |b| match b {
                    0 => task(window, j),
                    1 => Some(Event::Command { window, id, arg: "anyway".into() }),
                    _ => None,
                });
            }
            let steps = jobs::commits(w, &plan);
            let mut j = Task::new(t("Commit"), 0, steps);
            j.repos = plan.parts.iter().map(|p| p.repo).collect();
            j.after = After::Committed { plan, draft: d, at: w.at, push: id == "commit.push" };
            begin(m, window, j)
        }
        "commit.undo" => {
            let Some(r) = target(w, arg) else { return done() };
            let Some(s) = r.status.as_ref().filter(|s| !s.head.is_none()) else { return done() };
            let (head, repo, dir) = (s.head, r.id, r.path.clone());
            // One without a parent is taken back by unmaking the branch.
            let one = w.history.log.as_ref().and_then(|l| Some(l.parents(l.find(head)?).is_empty())).unwrap_or(false);
            let steps = if one { vec![Step::new(&dir, ["update-ref", "-d", "HEAD"])] } else { vec![Step::new(&dir, ["reset", "-q", "--soft", "HEAD^"])] };
            let mut j = Task::new(t("Undo Last Commit"), repo, steps);
            j.back = if one { Back::Steps(vec![Step::new(&dir, ["update-ref", "HEAD", &head.to_string()])]) } else { Back::Heads { how: "--soft", before: vec![repo] } };
            j.say = t("The changes are staged again");
            let words = ask_git(AskOp::Text { dir, args: ["log", "-1", "--format=%B", &head.to_string()].map(String::from).to_vec() }, move |out| Event::Message { window, repo, out });
            if r.refs.as_ref().is_some_and(|r| !r.remotes.is_empty()) && !r.fresh.contains(&head) {
                return confirm(window, t("Undo a commit that is pushed?"), t("Others may have it already. The branch can be pushed again only by force."), t("Undo Commit"), true, j);
            }
            both(words, begin(m, window, j))
        }
        _ => done(),
    }
}

// ----- repositories and remotes ----------------------------------------------------

pub fn fetch(m: &Model, window: u32, all: &[u32]) -> Option<Task> {
    let w = m.win(window)?;
    let repos: Vec<&Repo> = all.iter().filter_map(|id| w.repo(*id)).filter(|r| r.is_real() && r.refs.as_ref().is_some_and(|f| !f.remotes.is_empty())).collect();
    if repos.is_empty() {
        return None;
    }
    let mut j = Task::new(t("Fetch"), 0, repos.iter().map(|r| jobs::fetch(r, &m.settings)).collect());
    j.repos = repos.iter().map(|r| r.id).collect();
    j.apart = j.repos.len() > 1;
    Some(j)
}

/// Takes what was fetched into the branches: parents first, so that
/// submodules have gone to their pins before their own turn comes.
pub fn bring(m: &mut Model, window: u32, all: &[u32]) -> Cmd {
    let s = m.settings.clone();
    let Some(w) = m.win(window) else { return done() };
    let mut repos: Vec<&Repo> = all.iter().filter_map(|id| w.repo(*id)).filter(|r| r.branch().is_some() && r.refs.as_ref().and_then(|f| f.head()).is_some_and(|b| b.upstream.is_some() && !b.gone)).collect();
    if repos.is_empty() {
        return toast(window, t("Nothing to pull: no branch follows a remote one"));
    }
    repos.sort_by_key(|r| r.depth);
    let mut j = Task::new(t("Pull"), 0, vec![]);
    j.repos = repos.iter().map(|r| r.id).collect();
    for r in &repos {
        j.steps.extend(jobs::take_in(w, r, &s));
    }
    // Submodules that follow are asked about again too.
    j.repos.extend(repos.iter().flat_map(|r| w.inside(r.id)).filter(|c| c.kind == Kind::Submodule).map(|c| c.id));
    let mut seen = HashSet::new();
    j.repos.retain(|r| seen.insert(*r));
    j.back = Back::Heads { how: "--keep", before: heads(w, &repos.iter().map(|r| r.id).collect::<Vec<_>>()) };
    j.say = if repos.len() > 1 { tn("Pulled in {} repository|Pulled in {} repositories", repos.len()) } else { String::new() };
    begin(m, window, j)
}

fn pull(m: &mut Model, window: u32, all: &[u32]) -> Cmd {
    let Some(mut j) = fetch(m, window, all) else { return toast(window, t("There is no remote")) };
    j.title = t("Pull");
    j.after = After::Bring(j.repos.clone());
    begin(m, window, j)
}

/// Pushes what is ahead. Right after a commit it isn't known yet what is.
pub fn push(m: &mut Model, window: u32, all: &[u32], fresh: bool) -> Cmd {
    let Some(w) = m.win(window) else { return done() };
    let mut repos: Vec<&Repo> = all.iter().filter_map(|id| w.repo(*id)).filter(|r| r.is_real()).collect();
    let one = repos.len() == 1;
    repos.retain(|r| {
        let Some(b) = r.refs.as_ref().and_then(|f| f.head()) else { return fresh && r.branch().is_some() };
        // A branch that follows nothing is published only when it alone is asked for.
        fresh || b.ahead > 0 || (one && (b.upstream.is_none() || b.gone))
    });
    repos.sort_by_key(|r| std::cmp::Reverse(r.depth));
    let mut j = Task::new(t("Push"), 0, vec![]);
    j.repos.clear();
    for r in repos {
        if let Some(s) = jobs::push(r, &m.settings, false) {
            j.steps.push(s);
            j.repos.push(r.id);
        }
    }
    match j.repos.len() {
        0 if one && w.repo(all[0]).is_some_and(|r| r.refs.as_ref().is_some_and(|f| f.remotes.is_empty())) => {
            let id = all[0];
            return ask(window, t("There is no remote to push to"), String::new(), vec![t("Add Remote…"), t("Cancel")], None, move |n| (n == 0).then_some(Event::Command { window, id: "remote.add".into(), arg: id.to_string() }));
        }
        0 => return toast(window, t("There is nothing to push")),
        n => j.say = if n > 1 { tn("Pushed {} repository|Pushed {} repositories", n) } else { t("Pushed") },
    }
    begin(m, window, j)
}

fn repos(m: &mut Model, window: u32, id: &str, arg: &str) -> Cmd {
    let terminal = m.settings.terminal.clone();
    let editor = m.settings.editor.clone();
    let w = m.win(window).expect("it is there");
    let all: Vec<u32> = w.repos.iter().filter(|r| r.is_real()).map(|r| r.id).collect();
    // Without a name, in all of them when all are shown.
    let some: Vec<u32> = if arg.is_empty() { w.shown().iter().map(|r| r.id).collect() } else { arg.split(' ').filter_map(|a| a.parse().ok()).collect() };
    let one = target(w, arg);
    match id {
        "repo.fetch" | "all.fetch" => match fetch(m, window, if id == "all.fetch" { &all } else { &some }) {
            Some(j) => begin(m, window, j),
            None => toast(window, t("There is no remote")),
        },
        "repo.pull" => pull(m, window, &some),
        "all.pull" => pull(m, window, &all),
        "repo.push" => push(m, window, &some, false),
        "all.push" => push(m, window, &all, false),
        "repo.sync" => {
            let s = &m.settings;
            let mut j = Task::new(t("Pull and Push"), 0, vec![]);
            j.repos.clear();
            let mut repos: Vec<&Repo> = some.iter().filter_map(|id| w.repo(*id)).filter(|r| r.branch().is_some() && r.refs.as_ref().is_some_and(|f| !f.remotes.is_empty())).collect();
            repos.sort_by_key(|r| std::cmp::Reverse(r.depth));
            for r in &repos {
                if r.refs.as_ref().and_then(|f| f.head()).is_some_and(|b| b.upstream.is_some() && !b.gone) {
                    j.steps.extend(jobs::pull(w, r, s));
                }
                j.steps.extend(jobs::push(r, s, false));
                j.repos.push(r.id);
            }
            j.say = t("Pushed");
            begin(m, window, j)
        }
        "repo.push-force" => {
            let Some((r, s)) = one.and_then(|r| Some((r, jobs::push(r, &m.settings, true)?))) else { return toast(window, t("There is no remote")) };
            let j = Task::new(t("Force Push"), r.id, vec![s]).say(t("Pushed"));
            confirm(window, tf("Force push {}?", &[r.branch().unwrap_or("")]), t("The branch at the remote becomes the same as here. If somebody else pushed there since the last fetch, nothing happens."), t("Force Push"), true, j)
        }
        "repo.reveal" | "repo.terminal" | "repo.editor" | "repo.copy-path" => {
            let Some(path) = one.map(|r| r.path.clone()).or(w.root.clone()).map(|p| p.display().to_string()) else { return done() };
            match id {
                "repo.reveal" => shell(ShellOp::Reveal { path }),
                "repo.terminal" => shell(ShellOp::OpenWith { path, app: terminal }),
                "repo.editor" => shell(ShellOp::OpenWith { path, app: editor }),
                _ => both(shell(ShellOp::Copy { text: path }), toast(window, t("Copied"))),
            }
        }
        "repo.gc" => {
            let Some(r) = one else { return done() };
            let j = Task::new(t("Clean Up"), r.id, vec![Step::new(&r.path, ["gc"])]).say(t("Cleaned up"));
            begin(m, window, j)
        }
        "repo.patch" => open_panel(window, t("Apply Patch"), true, |p| ("repo.patch-file", p)),
        "repo.patch-file" => {
            let Some(r) = target(w, "") else { return done() };
            let into = Task::new(t("Apply Patch"), r.id, vec![Step::new(&r.path, ["apply", "--3way", "--whitespace=nowarn", arg])]).after(After::Changes);
            let mail = Task::new(t("Apply Patch"), r.id, vec![Step::new(&r.path, ["am", "--3way", arg])]).back(Back::Heads { how: "--keep", before: heads(w, &[r.id]) });
            ask(window, tf("Apply {}", &[&name_of(arg.as_ref())]), t("A patch made of commits can become commits again."), vec![t("As Changes"), t("As Commits"), t("Cancel")], None, move |n| match n {
                0 => task(window, into),
                1 => task(window, mail),
                _ => None,
            })
        }
        "repo.identity" => {
            let Some(r) = one else { return done() };
            let (id, dir) = (r.id, r.path.clone());
            Command::new(move |ctx| async move {
                let args = ["config", "--local", "--get-regexp", "^user\\."].map(String::from).to_vec();
                let now = match ctx.request_from_shell(AskOp::Text { dir: dir.clone(), args }).await {
                    Told::Text(s) => s,
                    _ => String::new(),
                };
                let of = |k: &str| now.lines().find_map(|l| l.strip_prefix(k)).unwrap_or("").trim().to_string();
                let slots = vec![text("Name", &of("user.name"), &t("As everywhere")), text("Mail", &of("user.email"), &t("As everywhere"))];
                if let Answer::Words(v) = ctx.request_from_shell(ShellOp::Form { window, title: t("Author in This Repository"), slots, button: t("Save") }).await {
                    let steps = [("user.name", v[0].trim()), ("user.email", v[1].trim())]
                        .map(|(k, v)| if v.is_empty() { Step::new(&dir, ["config", "--local", "--unset-all", k]).or_not() } else { Step::new(&dir, ["config", "--local", k, v]) });
                    ctx.send_event(Event::Task { window, task: Box::new(Task::new(t("Author in This Repository"), id, steps.to_vec())) });
                }
            })
        }
        "remote.add" => {
            let Some(r) = one else { return done() };
            let first = r.refs.as_ref().is_none_or(|f| f.remotes.is_empty());
            let (id, dir) = (r.id, r.path.clone());
            form(window, t("Add Remote"), vec![text("Name", if first { "origin" } else { "" }, ""), text("Address", "", "https://… git@…")], t("Add"), move |v| {
                let (n, u) = (branch_name(&v[0]), v[1].trim().to_string());
                (!n.is_empty() && !u.is_empty()).then(|| Task::new(t("Add Remote"), id, vec![Step::new(&dir, ["remote", "add", &n, &u]), Step::new(&dir, ["fetch", "--progress", &n]).or_not()])).and_then(|j| task(window, j))
            })
        }
        "remote.edit" => {
            let Some(r) = one else { return done() };
            let old = rest(arg).to_string();
            let Some(url) = r.refs.as_ref().and_then(|f| f.remotes.iter().find(|x| x.name == old)).map(|x| x.url.clone()) else { return done() };
            let (id, dir) = (r.id, r.path.clone());
            form(window, tf("Remote {}", &[&old]), vec![text("Name", &old, ""), text("Address", &url, "")], t("Save"), move |v| {
                let (n, u) = (branch_name(&v[0]), v[1].trim().to_string());
                let mut steps = vec![];
                if u != url && !u.is_empty() {
                    steps.push(Step::new(&dir, ["remote", "set-url", &old, &u]));
                }
                if n != old && !n.is_empty() {
                    steps.push(Step::new(&dir, ["remote", "rename", &old, &n]));
                }
                task(window, Task::new(t("Change a Remote"), id, steps))
            })
        }
        "remote.remove" => {
            let Some(r) = one else { return done() };
            let name = rest(arg);
            let Some(url) = r.refs.as_ref().and_then(|f| f.remotes.iter().find(|x| x.name == name)).map(|x| x.url.clone()) else { return done() };
            let j = Task::new(t("Remove Remote"), r.id, vec![Step::new(&r.path, ["remote", "remove", name])]).back(Back::Steps(vec![Step::new(&r.path, ["remote", "add", name, &url])]));
            confirm(window, tf("Remove the remote {}?", &[name]), t("Only its name here is removed; nothing changes there."), t("Remove"), true, j)
        }
        "remote.copy" => {
            let Some(url) = one.and_then(|r| r.refs.as_ref()).and_then(|f| f.remotes.iter().find(|x| x.name == rest(arg))).map(|x| x.url.clone()) else { return done() };
            both(shell(ShellOp::Copy { text: url }), toast(window, t("Copied")))
        }
        _ => done(),
    }
}

// ----- submodules and working copies -----------------------------------------------

fn subs(m: &mut Model, window: u32, id: &str, arg: &str) -> Cmd {
    let settings = m.settings.clone();
    let w = m.win(window).expect("it is there");
    let Some(r) = target(w, arg) else { return done() };
    let up = r.parent.and_then(|p| w.repo(p)).filter(|p| p.is_real());
    // Commands for all submodules begin at the one that has some.
    let holder = if w.repos.iter().any(|c| c.parent == Some(r.id) && c.kind == Kind::Submodule) { Some(r) } else { up.or(w.repos.iter().find(|x| w.repos.iter().any(|c| c.parent == Some(x.id) && c.kind == Kind::Submodule))) };
    let under = |p: &Repo| {
        let mut v: Vec<u32> = w.inside(p.id).iter().filter(|c| c.is_real()).map(|c| c.id).collect();
        v.push(p.id);
        v
    };
    let mut j = Task::new(String::new(), r.id, vec![]);
    match id {
        "sub.add" => {
            let (repo, dir) = (r.id, r.path.clone());
            let slots = vec![text("Address", "", "https://… git@…"), text("Folder", "", &t("As in the address")), text("Branch", "", &t("As at the remote"))];
            return form(window, tf("Add a Submodule to {}", &[&r.name]), slots, t("Add"), move |v| {
                let url = v[0].trim();
                if url.is_empty() {
                    return None;
                }
                let mut a = vec!["submodule", "add", "--progress"];
                let b = branch_name(&v[2]);
                if !b.is_empty() {
                    a.extend(["-b", &b]);
                }
                a.extend(["--", url]);
                let to = v[1].trim().trim_matches('/');
                if !to.is_empty() {
                    a.push(to);
                }
                task(window, Task::new(t("Add Submodule"), repo, vec![Step::new(&dir, a)]).after(After::Find))
            });
        }
        "sub.get" => {
            let Some(p) = (if r.empty { up } else { holder }) else { return done() };
            j.title = t("Get Submodules");
            let mut a = vec!["submodule", "update", "--init", "--recursive", "--progress", "--jobs=8"];
            if r.empty {
                a.extend(["--", &r.inner]);
            }
            j.steps = vec![Step::new(&p.path, a)];
            // Those that are there and have gone on stay where they are.
            if !r.empty {
                let empty: Vec<&str> = w.repos.iter().filter(|c| c.parent == Some(p.id) && c.kind == Kind::Submodule && c.empty).map(|c| c.inner.as_str()).collect();
                if empty.is_empty() {
                    return toast(window, t("All submodules are here"));
                }
                j.steps[0].args.push("--".into());
                j.steps[0].args.extend(empty.iter().map(|s| s.to_string()));
            }
            j.repos = vec![p.id];
            j.after = After::Find;
        }
        "sub.pins" => {
            let Some(p) = holder else { return done() };
            j = Task::new(t("Put Submodules at Their Pins"), p.id, vec![Step::new(&p.path, ["submodule", "update", "--init", "--recursive", "--progress"])]).after(After::Find);
            j.repos = under(p);
            let off = w.inside(p.id).iter().filter(|c| c.is_off()).count();
            return confirm(window, tf("Put the submodules of {} at their pins?", &[&p.name]), tn("{} of them is at another commit. Branches stay as they are.|{} of them are at other commits. Branches stay as they are.", off), t("Put at Pins"), false, j);
        }
        "sub.newest" => {
            let Some(p) = holder else { return done() };
            j.title = t("Take the Newest from Remote");
            j.steps = vec![Step::new(&p.path, ["submodule", "update", "--remote", "--merge", "--progress"])];
            j.repos = under(p);
        }
        "sub.sync" => {
            let Some(p) = holder else { return done() };
            j.title = t("Copy Addresses from .gitmodules");
            j.steps = vec![Step::new(&p.path, ["submodule", "sync", "--recursive"])];
            j.repos = under(p);
            j.say = t("Addresses are copied");
        }
        // The commit it is at becomes the pin: a change of the parent, staged.
        "sub.take" => {
            let Some(p) = up else { return done() };
            j.title = t("Take the Pin into the Parent");
            j.steps = vec![Step::new(&p.path, ["add", "--", &r.inner])];
            j.back = Back::Steps(vec![Step::new(&p.path, ["reset", "-q", "--", &r.inner])]);
            j.repos = vec![p.id, r.id];
            let at = p.id;
            let then = go(m, window, At::One(at), Some(Place::Changes));
            return both(then, begin(m, window, j));
        }
        "sub.pin" => {
            let Some(p) = up else { return done() };
            j.title = t("Go Back to the Pin");
            j.steps = vec![Step::new(&p.path, ["submodule", "update", "--init", "--", &r.inner])];
            j.repos = vec![r.id, p.id];
            j.back = Back::Steps(match (r.branch(), r.status.as_ref()) {
                (Some(b), _) => vec![Step::new(&r.path, ["checkout", "-q", b])],
                (None, Some(s)) => vec![Step::new(&r.path, ["checkout", "-q", "--detach", &s.head.to_string()])],
                _ => vec![],
            });
            // Its own commits are on a branch, or they would be lost.
            let own = r.apart.map_or(0, |a| a.0);
            if own > 0 && r.branch().is_none() {
                return confirm(window, tf("Go back to the pin of {}?", &[&r.name]), tn("{} commit there is on no branch and will be hard to find.|{} commits there are on no branch and will be hard to find.", own as usize), t("Go Back"), true, j);
            }
        }
        "sub.attach" => {
            let Some((name, steps)) = jobs::attach(r) else { return toast(window, t("There is no branch to get onto")) };
            j.title = tf("Get onto {}", &[&name]);
            j.say = tf("{} is on {} now", &[&r.name, &name]);
            j.steps = steps;
        }
        "sub.remove" => {
            let Some(p) = up.filter(|_| r.kind == Kind::Submodule) else { return done() };
            j.title = t("Remove Submodule");
            j.steps = vec![Step::new(&p.path, ["submodule", "deinit", "-f", "--", &r.inner]), Step::new(&p.path, ["rm", "-q", "-f", "--", &r.inner])];
            j.repos = vec![p.id];
            j.after = After::Find;
            let mut text = tf("Its folder goes, and {} no longer mentions it. That is a change to commit.", &[&p.name]);
            let n = count(w, r);
            if n > 0 {
                text = format!("{}\n\n{text}", tn("{} file there has changes that aren't committed.|{} files there have changes that aren't committed.", n));
            } else if !r.fresh.is_empty() {
                text = format!("{}\n\n{text}", tn("{} commit there isn't pushed.|{} commits there aren't pushed.", r.fresh.len()));
            }
            return confirm(window, tf("Remove the submodule {}?", &[&r.name]), text, t("Remove"), true, j);
        }
        // A repository that only lies inside becomes a part of its parent.
        "sub.adopt" => {
            let Some(p) = up.filter(|_| r.kind == Kind::Nested) else { return done() };
            let url = r.refs.as_ref().and_then(|f| f.main_remote()).map(|x| x.url.clone()).unwrap_or_default();
            let (repo, dir, inner) = (p.id, p.path.clone(), r.inner.clone());
            return form(window, tf("Make {} a Submodule of {}", &[&r.name, &p.name]), vec![text("Address", &url, "https://… git@…")], t("Make a Submodule"), move |v| {
                let url = v[0].trim();
                let url = if url.is_empty() { format!("./{inner}") } else { url.to_string() };
                task(window, Task::new(t("Make It a Submodule"), repo, vec![Step::new(&dir, ["submodule", "add", "--", &url, &inner])]).after(After::Find))
            });
        }
        // The parent doesn't tell of it any more.
        "sub.ignore" => {
            let Some(p) = up.filter(|_| r.kind != Kind::Submodule) else { return done() };
            return both(disk(DiskOp::Append { path: p.path.join(".gitignore"), line: format!("/{}/", r.inner) }), toast(window, tf("{} is ignored in {}", &[&r.name, &p.name])));
        }
        "tree.add" => {
            let (repo, dir) = (r.id, r.path.clone());
            let near = r.path.parent().unwrap_or(&r.path).display().to_string();
            let name = r.name.clone();
            let branch = rest(arg);
            return form(window, tf("Add a Working Copy of {}", &[&r.name]), vec![text("Branch", branch, &t("A new one is made if there is none")), folder("Folder", &near), text("Name", "", &format!("{name}-…"))], t("Add"), move |v| {
                let b = branch_name(&v[0]);
                let n = if v[2].trim().is_empty() { format!("{name}-{}", b.replace('/', "-")) } else { v[2].trim().into() };
                let to = PathBuf::from(&v[1]).join(n);
                // Git finds the branch, or one at a remote; or it is made.
                (!b.is_empty()).then(|| Task::new(t("Add Working Copy"), repo, vec![Step { args: vec![b.clone(), to.display().to_string()], ..Step::new(&dir, ["tree"]) }])).and_then(|mut j| {
                    j.steps = vec![Step::new(&dir, ["branch", "--no-track", &b, "HEAD"]).or_not(), Step::new(&dir, ["worktree", "add", &to.display().to_string(), &b])];
                    j.after = After::Open(to);
                    task(window, j)
                })
            });
        }
        "tree.remove" => {
            if r.kind != Kind::Tree {
                return done();
            }
            // `…/.git/worktrees/name`: asked from the one it belongs to.
            let Some(main) = r.git.parent().and_then(|p| p.parent()) else { return done() };
            j.title = t("Remove Working Copy");
            j.steps = vec![Step::new(main, ["worktree", "remove", &r.path.display().to_string()])];
            j.after = After::Find;
            return confirm(window, tf("Remove the working copy {}?", &[&r.name]), t("Its folder is deleted. The branch and its commits stay. With changes that aren't committed nothing happens."), t("Remove"), true, j);
        }
        _ => return done(),
    }
    let _ = settings;
    begin(m, window, j)
}

// ----- stashes ---------------------------------------------------------------------

fn stashes(m: &mut Model, window: u32, id: &str, arg: &str) -> Cmd {
    let w = m.win(window).expect("it is there");
    if id == "stash.save" {
        let some: Vec<(u32, PathBuf)> = w.shown().iter().filter(|r| if arg.is_empty() { true } else { arg == r.id.to_string() }).filter(|r| count(w, r) > 0).map(|r| (r.id, r.path.clone())).collect();
        if some.is_empty() {
            return toast(window, t("There is nothing to stash"));
        }
        let files: Vec<(u32, PathBuf, Vec<String>)> = picked(w).iter().map(|(r, e)| (r.id, r.path.clone(), e.iter().map(|e| e.path.clone()).collect())).collect();
        let few = files.iter().map(|f| f.2.len()).sum::<usize>();
        let mut slots = vec![text("Message", "", &t("Stash")), check("With new files", true)];
        if few > 1 {
            slots.push(Slot { name: tn("Only the {} picked file|Only the {} picked files", few), ..check("", false) });
        }
        let title = if some.len() > 1 { tn("Stash in {} repository|Stash in {} repositories", some.len()) } else { t("Stash") };
        return form(window, title, slots, t("Stash"), move |v| {
            let mut j = Task::new(t("Stash"), 0, vec![]);
            let mut a = vec!["stash".to_string(), "push".into(), "-q".into()];
            if v[1] == "true" {
                a.push("--include-untracked".into());
            }
            if !v[0].trim().is_empty() {
                a.extend(["-m".into(), v[0].trim().into()]);
            }
            if v.get(2).is_some_and(|x| x == "true") {
                j.repos = files.iter().map(|f| f.0).collect();
                j.steps = files.iter().map(|(_, d, p)| Step::new(d, a.clone()).paths(p.iter().map(|p| p.as_str()))).collect();
            } else {
                j.repos = some.iter().map(|s| s.0).collect();
                j.steps = some.iter().map(|(_, d)| jobs::put_aside(d, a.clone())).collect();
            }
            let back = j.steps.iter().map(|s| Step::new(&s.dir, ["stash", "pop", "-q", "--index"])).collect();
            task(window, j.back(Back::Steps(back)))
        });
    }
    let Some(r) = target(w, arg) else { return done() };
    let Some(refs) = &r.refs else { return done() };
    let at = Oid::parse(rest(arg)).or(match w.place {
        Place::Stash(o) => Some(o),
        _ => None,
    });
    let Some(n) = at.map_or(Some(0), |o| refs.stashes.iter().position(|s| s.oid == o)) else { return done() };
    let Some(s) = refs.stashes.get(n).cloned() else { return done() };
    let name = format!("stash@{{{n}}}");
    // The list may be another one by now.
    let mut check_ = Step::new(&r.path, ["rev-parse", &name]);
    check_.expects = Some(s.oid.to_string());
    let store = Step::new(&r.path, ["stash", "store", "-m", &s.text, &s.oid.to_string()]);
    let mut j = Task::new(t("Stash"), r.id, vec![check_]);
    match id {
        "stash.pop" => {
            j.title = t("Take a Stash");
            j.steps.push(Step::new(&r.path, ["stash", "pop", "-q", &name]));
            j.after = After::Changes;
        }
        "stash.apply" => {
            j.title = t("Apply a Stash");
            j.steps.push(Step::new(&r.path, ["stash", "apply", "-q", &name]));
            j.after = After::Changes;
        }
        "stash.drop" => {
            j.title = t("Delete a Stash");
            j.steps.push(Step::new(&r.path, ["stash", "drop", "-q", &name]));
            j.back = Back::Steps(vec![store]);
            j.after = After::Changes;
            j.say = t("The stash is deleted");
        }
        "stash.branch" => {
            let (repo, dir) = (r.id, r.path.clone());
            return form(window, t("A Branch of the Stash"), vec![text("Name", "", "")], t("Create"), move |v| {
                let b = branch_name(&v[0]);
                (!b.is_empty()).then(|| Task::new(t("A Branch of the Stash"), repo, vec![Step::new(&dir, ["stash", "branch", &b, &name])]).after(After::Changes)).and_then(|j| task(window, j))
            });
        }
        _ => return done(),
    }
    begin(m, window, j)
}

// ----- branches and tags -----------------------------------------------------------

/// Makes a branch, here and wherever else it is wanted.
fn new_branch(w: &Win, window: u32, r: &Repo, from: &str, s: &crate::settings::Settings) -> Cmd {
    let inside: Vec<(u32, PathBuf)> = w.inside(r.id).iter().filter(|c| c.is_real() && c.kind == Kind::Submodule && c.status.as_ref().is_some_and(|s| !s.head.is_none())).map(|c| (c.id, c.path.clone())).collect();
    let mut slots = vec![text("Name", "", ""), text("From", if from.is_empty() { "HEAD" } else { from }, "HEAD"), check("Switch to it", true)];
    if !inside.is_empty() && from.is_empty() {
        slots.push(Slot { name: tn("In the {} submodule inside too|In the {} submodules inside too", inside.len()), ..check("", false) });
    }
    let (repo, dir, base) = (r.id, r.path.clone(), jobs::switch(w, r, s, &[]));
    form(window, tf("New Branch in {}", &[&r.name]), slots, t("Create"), move |v| {
        let b = branch_name(&v[0]);
        if b.is_empty() {
            return None;
        }
        let from = if v[1].trim().is_empty() { "HEAD" } else { v[1].trim() };
        let mut j = Task::new(tf("New Branch {}", &[&b]), repo, vec![]);
        if v[2] == "true" {
            j.steps.push(Step::new(&dir, ["checkout", "-q", "--no-track", "-b", &b, from]));
            // Submodules go along only when the branch begins elsewhere.
            if from != "HEAD" {
                j.steps.extend(base.into_iter().skip(1));
            }
        } else {
            j.steps.push(Step::new(&dir, ["branch", "--no-track", &b, from]));
        }
        if v.get(3).is_some_and(|x| x == "true") {
            for (id, d) in &inside {
                j.steps.push(if v[2] == "true" { Step::new(d, ["checkout", "-q", "-b", &b]) } else { Step::new(d, ["branch", &b]) });
                j.repos.push(*id);
            }
        }
        task(window, j)
    })
}

fn branches(m: &mut Model, window: u32, id: &str, arg: &str) -> Cmd {
    let s = m.settings.clone();
    let w = m.win(window).expect("it is there");
    let Some(r) = target(w, arg) else { return done() };
    let Some(refs) = r.refs.clone() else { return done() };
    let name = rest(arg).to_string();
    let here = r.branch().unwrap_or("").to_string();
    let (repo, dir) = (r.id, r.path.clone());
    let before = heads(w, &[repo]);
    let one = |title: String, steps: Vec<Step>| Task::new(title, repo, steps);
    match id {
        "branch.new" => new_branch(w, window, r, &name, &s),
        "branch.switch" => {
            if name == here {
                return done();
            }
            // One at a remote gets a branch here that follows it.
            let far = refs.remotes.iter().find_map(|x| name.strip_prefix(&format!("{}/", x.name)).filter(|b| x.branches.iter().any(|t| t.name == *b)).map(|b| b.to_string())).filter(|_| refs.branch(&name).is_none());
            let steps = match &far {
                Some(b) if refs.branch(b).is_some() => jobs::switch(w, r, &s, &[b]),
                Some(b) => jobs::switch(w, r, &s, &["-b", b, "--track", &name]),
                None => jobs::switch(w, r, &s, &[&name]),
            };
            let mut j = one(tf("Switch to {}", &[far.as_deref().unwrap_or(&name)]), steps);
            j.repos.extend(w.inside(repo).iter().filter(|c| c.kind == Kind::Submodule && c.is_real()).map(|c| c.id));
            begin(m, window, j)
        }
        "branch.everywhere" => {
            let all: Vec<(u32, PathBuf, String, bool)> = w.repos.iter().filter(|r| r.is_real() && r.kind != Kind::Tree && r.status.as_ref().is_some_and(|s| !s.head.is_none())).map(|r| (r.id, r.path.clone(), r.name.clone(), r.refs.as_ref().is_some())).collect();
            let has: Vec<(u32, HashSet<String>)> = w.repos.iter().filter_map(|r| Some((r.id, r.refs.as_ref()?.branches.iter().map(|b| b.name.clone()).chain(r.refs.as_ref()?.remotes.iter().flat_map(|x| x.branches.iter().map(|b| b.name.clone()))).collect()))).collect();
            form(window, t("Same Branch in All"), vec![text("Branch", &here, ""), check("Make it where there is none", true)], t("Switch All"), move |v| {
                let b = branch_name(&v[0]);
                let mut j = Task::new(tf("Switch All to {}", &[&b]), 0, vec![]);
                j.repos.clear();
                for (id, dir, ..) in &all {
                    if has.iter().any(|(r, set)| r == id && set.contains(&b)) {
                        j.steps.push(Step::new(dir, ["checkout", "-q", &b]));
                    } else if v[1] == "true" {
                        j.steps.push(Step::new(dir, ["checkout", "-q", "-b", &b]));
                    } else {
                        continue;
                    }
                    j.repos.push(*id);
                }
                j.say = tf("{} is the branch in {} now", &[&b, &tn("{} repository|{} repositories", j.repos.len())]);
                if b.is_empty() { None } else { task(window, j) }
            })
        }
        "branch.merge" => {
            if name.is_empty() || name == here {
                return done();
            }
            let mut a = vec!["merge", "--no-edit"];
            if s.autostash {
                a.push("--autostash");
            }
            a.push(&name);
            let j = one(tf("Merge {}", &[&name]), vec![Step::new(&dir, a)]).back(Back::Heads { how: "--keep", before });
            begin(m, window, j)
        }
        "branch.rebase" => {
            if name.is_empty() || name == here {
                return done();
            }
            let mut a = vec!["rebase"];
            if s.autostash {
                a.push("--autostash");
            }
            a.push(&name);
            let j = one(tf("Rebase onto {}", &[&name]), vec![Step::new(&dir, a)]).back(Back::Heads { how: "--keep", before });
            begin(m, window, j)
        }
        "branch.rename" => {
            let old = if name.is_empty() { here } else { name };
            if old.is_empty() {
                return done();
            }
            form(window, tf("Rename {}", &[&old]), vec![text("Name", &old, "")], t("Rename"), move |v| {
                let b = branch_name(&v[0]);
                (!b.is_empty() && b != old).then(|| Task::new(tf("Rename {}", &[&old]), repo, vec![Step::new(&dir, ["branch", "-m", &old, &b])]).back(Back::Steps(vec![Step::new(&dir, ["branch", "-m", &b, &old])]))).and_then(|j| task(window, j))
            })
        }
        "branch.delete" => {
            // Without a name: the palette asks which.
            if name.is_empty() {
                return crate::run::run(m, window, "palette.delete", "");
            }
            if let Some((remote, b)) = refs.branch(&name).is_none().then(|| jobs::split(&refs, &name)).flatten() {
                let j = one(tf("Delete {}", &[&name]), vec![Step::new(&dir, ["push", "--progress", &remote, "--delete", &format!("refs/heads/{b}")])]);
                return confirm(window, tf("Delete {} at {}?", &[&b, &remote]), t("It is deleted for everybody."), t("Delete"), true, j);
            }
            let Some(b) = refs.branch(&name) else { return done() };
            if b.head {
                return toast(window, t("This branch is in use now. Switch to another one first."));
            }
            let oid = b.oid.to_string();
            let mut slots = vec![];
            let far = b.upstream.as_deref().filter(|_| !b.gone).and_then(|u| jobs::split(&refs, u));
            if let Some((remote, _)) = &far {
                slots.push(Slot { name: tf("At {} too", &[remote]), ..check("", false) });
            }
            let title = tf("Delete {}?", &[&name]);
            let make = move |also: bool| {
                let mut j = Task::new(tf("Delete {}", &[&name]), repo, vec![Step::new(&dir, ["branch", "-D", &name])]);
                j.back = Back::Steps(vec![Step::new(&dir, ["branch", &name, &oid])]);
                if let (true, Some((remote, b))) = (also, &far) {
                    j.steps.push(Step::new(&dir, ["push", "--progress", remote, "--delete", &format!("refs/heads/{b}")]));
                }
                j
            };
            if slots.is_empty() {
                return begin_said(m, window, make(false));
            }
            form(window, title, slots, t("Delete"), move |v| task(window, make(v[0] == "true")))
        }
        "branch.publish" => crate::run::run(m, window, "repo.push", &repo.to_string()),
        "branch.push" => {
            let Some(b) = refs.branch(&name) else { return done() };
            let (remote, to) = match b.upstream.as_deref().and_then(|u| jobs::split(&refs, u)) {
                Some(x) => x,
                None => match refs.main_remote() {
                    Some(m) => (m.name.clone(), name.clone()),
                    None => return toast(window, t("There is no remote")),
                },
            };
            let j = one(tf("Push {}", &[&name]), vec![Step::new(&dir, ["push", "--progress", "--set-upstream", &remote, &format!("refs/heads/{name}:refs/heads/{to}")])]).say(t("Pushed"));
            begin(m, window, j)
        }
        "branch.follow" => {
            let b = if name.is_empty() { here } else { name };
            let none = t("Nothing");
            let mut all = vec![none.clone()];
            all.extend(refs.remotes.iter().flat_map(|x| x.branches.iter().map(|t| format!("{}/{}", x.name, t.name))));
            let now = refs.branch(&b).and_then(|b| b.upstream.clone()).unwrap_or(none.clone());
            form(window, tf("What {} Follows", &[&b]), vec![choice("Branch", &now, all)], t("Save"), move |v| {
                let step = if v[0] == none { Step::new(&dir, ["branch", "--unset-upstream", &b]) } else { Step::new(&dir, ["branch", "-q", &format!("--set-upstream-to={}", v[0]), &b]) };
                task(window, Task::new(tf("What {} Follows", &[&b]), repo, vec![step]))
            })
        }
        "branch.compare" => {
            let main = refs.main_branch().filter(|b| *b != here);
            let base = if name.is_empty() { main } else { Some(name) };
            match base {
                Some(b) => go(m, window, At::One(repo), Some(Place::History(Spec { revs: vec![format!("{b}..HEAD")], ..Spec::default() }))),
                None => toast(window, t("This is the main branch")),
            }
        }
        "branch.copy" | "tag.copy" => both(shell(ShellOp::Copy { text: name }), toast(window, t("Copied"))),
        "tag.push" => {
            let Some(x) = refs.main_remote() else { return toast(window, t("There is no remote")) };
            let j = one(tf("Push {}", &[&name]), vec![Step::new(&dir, ["push", "--progress", &x.name, &format!("refs/tags/{name}")])]).say(t("Pushed"));
            begin(m, window, j)
        }
        "tag.delete" => {
            let Some(o) = refs.tags.iter().find(|x| x.name == name).map(|x| x.oid) else { return done() };
            let far = refs.main_remote().map(|x| x.name.clone());
            let mut slots = vec![];
            if let Some(x) = &far {
                slots.push(Slot { name: tf("At {} too", &[x]), ..check("", false) });
            }
            let title = tf("Delete {}?", &[&name]);
            let make = move |also: bool| {
                let mut j = Task::new(tf("Delete {}", &[&name]), repo, vec![Step::new(&dir, ["tag", "-d", &name])]);
                j.back = Back::Steps(vec![Step::new(&dir, ["tag", &name, &o.to_string()])]);
                if let (true, Some(x)) = (also, &far) {
                    j.steps.push(Step::new(&dir, ["push", "--progress", x, "--delete", &format!("refs/tags/{name}")]));
                }
                j
            };
            if slots.is_empty() {
                return begin_said(m, window, make(false));
            }
            form(window, title, slots, t("Delete"), move |v| task(window, make(v[0] == "true")))
        }
        _ => done(),
    }
}

/// What can be taken back isn't asked about, it is told.
fn begin_said(m: &mut Model, window: u32, mut j: Task) -> Cmd {
    j.say = tf("Done: {}", &[&j.title]);
    begin(m, window, j)
}

// ----- commits ---------------------------------------------------------------------

/// The commits from the head down to one, if they follow each other on the
/// branch without merges; the newest first. And what is under them.
fn line_to(w: &Win, r: &Repo, last: Oid) -> Option<(Vec<Oid>, Option<Oid>)> {
    let l = w.history.log.as_ref()?;
    let mut at = r.status.as_ref()?.head;
    let mut out = vec![];
    loop {
        let i = l.find(at)?;
        let up = l.parents(i);
        if up.len() > 1 || out.len() > 2000 {
            return None;
        }
        out.push(at);
        if at == last {
            return Some((out, up.first().copied()));
        }
        at = *up.first()?;
    }
}

fn history(m: &mut Model, window: u32, id: &str, _arg: &str) -> Cmd {
    let s = m.settings.clone();
    let w = m.win(window).expect("it is there");
    let all = commits(w);
    let Some((repo, last)) = all.last().copied() else { return done() };
    let Some(r) = w.repo(repo) else { return done() };
    let (dir, refs) = (r.path.clone(), r.refs.clone().unwrap_or_default());
    // Only those of one repository go together.
    let some: Vec<Oid> = all.iter().filter(|a| a.0 == repo).map(|a| a.1).collect();
    let before = heads(w, &[repo]);
    let head = r.status.as_ref().map(|s| s.head).unwrap_or(Oid::NONE);
    let log = w.history.log.clone();
    let of = |o: Oid| log.as_ref().and_then(|l| l.find(o).map(|i| (l.subject(i).to_string(), l.parents(i).to_vec()))).unwrap_or_default();
    let name = last.short();
    match id {
        "log.copy" => both(shell(ShellOp::Copy { text: some.iter().map(|o| o.to_string()).collect::<Vec<_>>().join("\n") }), toast(window, t("Copied"))),
        "log.compare" => {
            let w = m.win_mut(window).expect("it is there");
            if some.len() == 1 && last != head {
                let Some(i) = w.history.log.as_ref().and_then(|l| l.find(head)) else { return done() };
                w.history.picked.push(i as u32);
            }
            w.list_stamp += 1;
            crate::run::show_page(m, window)
        }
        "log.checkout" => {
            // By the name of a branch, if there is one here.
            if let Some(b) = refs.branches.iter().find(|b| b.oid == last && !b.head && b.tree.is_none()) {
                let arg = format!("{repo} {}", b.name);
                return branches(m, window, "branch.switch", &arg);
            }
            let j = Task::new(tf("Check Out {}", &[&name]), repo, jobs::switch(w, r, &s, &["--detach", &last.to_string()])).say(tf("{} is on no branch now", &[&r.name]));
            begin(m, window, j)
        }
        "log.branch" => new_branch(w, window, r, &name, &s),
        "log.tag" => {
            let far = refs.main_remote().map(|x| x.name.clone());
            let mut slots = vec![text("Name", "", "v1.0"), text("Message", "", "")];
            if let Some(x) = &far {
                slots.push(Slot { name: tf("Push it to {}", &[x]), ..check("", false) });
            }
            form(window, tf("New Tag at {}", &[&name]), slots, t("Create"), move |v| {
                let n = branch_name(&v[0]);
                if n.is_empty() {
                    return None;
                }
                let mut j = Task::new(tf("New Tag {}", &[&n]), repo, vec![]);
                j.steps.push(if v[1].trim().is_empty() { Step::new(&dir, ["tag", &n, &last.to_string()]) } else { Step::new(&dir, ["tag", "-a", &n, "-m", v[1].trim(), &last.to_string()]) });
                j.back = Back::Steps(vec![Step::new(&dir, ["tag", "-d", &n])]);
                if let (Some(x), Some("true")) = (far, v.get(2).map(|s| s.as_str())) {
                    j.steps.push(Step::new(&dir, ["push", "--progress", &x, &format!("refs/tags/{n}")]));
                }
                task(window, j)
            })
        }
        "log.pick" | "log.revert" => {
            let pick = id == "log.pick";
            let mut a = vec![if pick { "cherry-pick".to_string() } else { "revert".into() }];
            if !pick {
                a.push("--no-edit".into());
            }
            if some.iter().any(|o| of(*o).1.len() > 1) {
                a.extend(["-m".into(), "1".into()]);
            }
            // What came first is picked first, and taken back last.
            if pick { a.extend(some.iter().rev().map(|o| o.to_string())) } else { a.extend(some.iter().map(|o| o.to_string())) }
            let j = Task::new(if pick { t("Cherry-Pick") } else { t("Revert") }, repo, vec![Step::new(&dir, a)]).back(Back::Heads { how: "--keep", before });
            begin(m, window, j)
        }
        "log.reset" => {
            let ways = [("--mixed", t("Stay, and aren't staged")), ("--soft", t("Stay, and are staged")), ("--keep", t("Go back too"))];
            let words: Vec<String> = ways.iter().map(|w| w.1.clone()).collect();
            form(window, tf("Reset {} to {}", &[r.branch().unwrap_or("HEAD"), &name]), vec![choice("Files", &words[0], words.clone())], t("Reset"), move |v| {
                let how = ways.iter().find(|w| w.1 == v[0]).map_or("--mixed", |w| w.0);
                let j = Task::new(t("Reset"), repo, vec![Step::new(&dir, ["reset", "-q", how, &last.to_string()])]).back(Back::Heads { how: if how == "--mixed" { "--mixed" } else { how }, before });
                task(window, j)
            })
        }
        "log.export" => {
            let one = last.to_string();
            save(window, format!("{name}.patch"), move |to| Task::new(t("Export as Patch"), repo, vec![Step::new(&dir, ["format-patch", "-1", &one, &format!("--output={to}")])]))
        }
        "log.reword" | "log.squash" | "log.drop" | "log.up" | "log.down" => {
            let no = t("Only commits of the current branch with no merges above them can be changed.");
            if r.status.as_ref().is_some_and(|s| s.under.is_some()) {
                return toast(window, t("Finish what is under way first"));
            }
            // How far down it goes: moving down and squashing reach one further.
            let Some((line, base)) = line_to(w, r, last) else { return trouble(window, t("This commit can't be changed"), no) };
            let further = matches!(id, "log.squash" | "log.down");
            let (line, base) = match (further, base) {
                (false, b) => (line, b),
                (true, None) => return done(),
                (true, Some(b)) => match line_to(w, r, b) {
                    Some(x) => x,
                    None => return trouble(window, t("This commit can't be changed"), no),
                },
            };
            let pushed = !refs.remotes.is_empty() && !r.fresh.contains(&last);
            let mut list: Vec<(String, Oid)> = line.iter().rev().map(|o| ("pick".to_string(), *o)).collect();
            let at = |l: &[(String, Oid)], o: Oid| l.iter().position(|x| x.1 == o).expect("it is in the line");
            let title = match id {
                "log.reword" => t("Edit Message"),
                "log.squash" => t("Squash"),
                "log.drop" => t("Drop"),
                _ => t("Move a Commit"),
            };
            let text = if pushed { t("It is pushed already, and others may have it. The branch can be pushed again only by force.") } else { String::new() };
            if id == "log.reword" {
                let git = r.git.join("dendrolith/message");
                let r = r.clone();
                return Command::new(move |ctx| async move {
                    let args = ["log", "-1", "--format=%B", &last.to_string()].map(String::from).to_vec();
                    let Told::Text(old) = ctx.request_from_shell(AskOp::Text { dir: dir.clone(), args }).await else { return };
                    let Answer::Words(v) = ctx.request_from_shell(ShellOp::Form { window, title: title.clone(), slots: vec![Slot { hint: text, ..long("Message", old.trim()) }], button: t("Save") }).await else { return };
                    let new = v[0].trim().to_string();
                    if new.is_empty() || new == old.trim() {
                        return;
                    }
                    let steps = if last == head {
                        vec![Step::new(&dir, ["commit", "-q", "--amend", "--only", "-F", "-"]).with(new)]
                    } else {
                        let i = at(&list, last);
                        let mut todo: Vec<String> = list.iter().map(|(w, o)| format!("{w} {o}")).collect();
                        todo.insert(i + 1, format!("exec git commit -q --amend --only -F {}", jobs::quoted(&git.to_string_lossy())));
                        jobs::rewrite(&r, base, &todo, &[("message".into(), new)])
                    };
                    ctx.send_event(Event::Task { window, task: Box::new(Task::new(title, repo, steps).back(Back::Heads { how: "--keep", before })) });
                });
            }
            for o in &some {
                let i = at(&list, *o);
                match id {
                    "log.squash" => list[i].0 = "squash".into(),
                    "log.drop" => list[i].0 = "drop".into(),
                    "log.up" => {
                        if i + 1 >= list.len() || some.len() > 1 {
                            return done();
                        }
                        list.swap(i, i + 1);
                    }
                    _ => {
                        if i == 0 || some.len() > 1 {
                            return done();
                        }
                        list.swap(i, i - 1);
                    }
                }
            }
            let todo: Vec<String> = list.iter().map(|(w, o)| format!("{w} {o}")).collect();
            let j = Task::new(title.clone(), repo, jobs::rewrite(r, base, &todo, &[])).back(Back::Heads { how: "--keep", before });
            if pushed {
                return confirm(window, format!("{title}: {}", of(last).0), text, title, true, j);
            }
            begin(m, window, j)
        }
        _ => done(),
    }
}

// ----- what is under way -----------------------------------------------------------

fn under(m: &mut Model, window: u32, id: &str, arg: &str) -> Cmd {
    let w = m.win(window).expect("it is there");
    let Some(r) = target(w, arg) else { return done() };
    let Some(u) = r.status.as_ref().and_then(|s| s.under.clone()) else { return done() };
    let conflicts = r.status.as_ref().map_or(0, |s| s.conflicts());
    let (repo, dir) = (r.id, r.path.clone());
    let git = match u {
        Under::Merge => "merge",
        Under::Rebase { .. } => "rebase",
        Under::Pick => "cherry-pick",
        Under::Revert => "revert",
        Under::Mail => "am",
        Under::Bisect => "bisect",
    };
    match id {
        "under.continue" => {
            if conflicts > 0 {
                return toast(window, tn("{} conflict is left to settle|{} conflicts are left to settle", conflicts));
            }
            if u == Under::Merge {
                let then = go(m, window, At::One(repo), Some(Place::Changes));
                return both(then, crate::run::run(m, window, "commit.now", ""));
            }
            begin(m, window, Task::new(t("Continue"), repo, vec![Step::new(&dir, [git, "--continue"])]))
        }
        "under.skip" => begin(m, window, Task::new(t("Skip"), repo, vec![Step::new(&dir, [git, "--skip"])])),
        "under.abort" => {
            let step = if u == Under::Bisect { Step::new(&dir, ["bisect", "reset"]) } else { Step::new(&dir, [git, "--abort"]) };
            let j = Task::new(t("Abort"), repo, vec![step]);
            if u == Under::Bisect {
                return begin(m, window, j);
            }
            confirm(window, t("Go back to where it began?"), t("Conflicts that are settled already have to be settled again."), t("Abort"), true, j)
        }
        _ => done(),
    }
}

// ----- Git Flow --------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
struct Flow {
    main: String,
    develop: String,
    feature: String,
    release: String,
    hotfix: String,
    tag: String,
}

impl Flow {
    /// From what `git config` says; none before it is set up.
    fn read(s: &str) -> Option<Flow> {
        let of = |k: &str| s.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_string());
        Some(Flow {
            main: of("gitflow.branch.master")?,
            develop: of("gitflow.branch.develop")?,
            feature: of("gitflow.prefix.feature").unwrap_or("feature/".into()),
            release: of("gitflow.prefix.release").unwrap_or("release/".into()),
            hotfix: of("gitflow.prefix.hotfix").unwrap_or("hotfix/".into()),
            tag: of("gitflow.prefix.versiontag").unwrap_or_default(),
        })
    }
}

fn flow(m: &mut Model, window: u32, id: &str, arg: &str) -> Cmd {
    let w = m.win(window).expect("it is there");
    let Some(r) = target(w, if id == "flow.start" { "" } else { arg }) else { return done() };
    let Some(refs) = r.refs.clone() else { return done() };
    let (repo, dir, here, before) = (r.id, r.path.clone(), r.branch().unwrap_or("").to_string(), heads(w, &[r.id]));
    let (id, kind) = (id.to_string(), arg.to_string());
    Command::new(move |ctx| async move {
        let args = ["config", "--get-regexp", "^gitflow\\."].map(String::from).to_vec();
        let now = match ctx.request_from_shell(AskOp::Text { dir: dir.clone(), args }).await {
            Told::Text(s) => Flow::read(&s),
            _ => None,
        };
        let form = |title: String, slots: Vec<Slot>, button: String| ShellOp::Form { window, title, slots, button };
        let send = |j: Task| Event::Task { window, task: Box::new(j) };
        if id == "flow.setup" || now.is_none() {
            let f = now.unwrap_or(Flow { main: refs.main_branch().unwrap_or("main".into()), develop: "develop".into(), feature: "feature/".into(), release: "release/".into(), hotfix: "hotfix/".into(), tag: String::new() });
            let slots = vec![text("Main branch", &f.main, ""), text("Branch of the work", &f.develop, ""), text("Features begin with", &f.feature, ""), text("Releases begin with", &f.release, ""), text("Hotfixes begin with", &f.hotfix, ""), text("Tags begin with", &f.tag, "")];
            let Answer::Words(v) = ctx.request_from_shell(form(t("Set Up Git Flow"), slots, t("Set Up"))).await else { return };
            let keys = ["gitflow.branch.master", "gitflow.branch.develop", "gitflow.prefix.feature", "gitflow.prefix.release", "gitflow.prefix.hotfix", "gitflow.prefix.versiontag"];
            let mut steps: Vec<Step> = keys.iter().zip(&v).map(|(k, v)| Step::new(&dir, ["config", "--local", k, v.trim()])).collect();
            if refs.branch(v[1].trim()).is_none() {
                steps.push(Step::new(&dir, ["branch", "--no-track", v[1].trim(), v[0].trim()]));
            }
            ctx.send_event(send(Task::new(t("Set Up Git Flow"), repo, steps).say(t("Git Flow is set up"))));
            return;
        }
        let f = now.expect("it was just looked at");
        if id == "flow.start" {
            let (title, prefix, base) = match kind.as_str() {
                "release" => (t("Start Release"), &f.release, &f.develop),
                "hotfix" => (t("Start Hotfix"), &f.hotfix, &f.main),
                _ => (t("Start Feature"), &f.feature, &f.develop),
            };
            let Answer::Words(v) = ctx.request_from_shell(form(title.clone(), vec![Slot { hint: prefix.clone(), ..text("Name", "", "") }], t("Start"))).await else { return };
            let n = branch_name(&v[0]);
            if !n.is_empty() {
                ctx.send_event(send(Task::new(title, repo, vec![Step::new(&dir, ["checkout", "-q", "--no-track", "-b", &format!("{prefix}{n}"), base])])));
            }
            return;
        }
        // Finishing: what it is says where it goes.
        let kinds = [(&f.feature, false), (&f.release, true), (&f.hotfix, true)];
        let Some((n, both_)) = kinds.iter().find_map(|(p, b)| here.strip_prefix(p.as_str()).filter(|_| !p.is_empty()).map(|n| (n.to_string(), *b))) else {
            ctx.request_from_shell(ShellOp::Toast { window, text: t("This branch isn't a feature, a release or a hotfix") }).await;
            return;
        };
        let mut slots = vec![check("Delete the branch after it", true)];
        if both_ {
            slots.push(text("Tag", &format!("{}{n}", f.tag), ""));
        }
        let to = if both_ { format!("{}, {}", f.main, f.develop) } else { f.develop.clone() };
        let Answer::Words(v) = ctx.request_from_shell(form(tf("Finish {} into {}", &[&here, &to]), slots, t("Finish"))).await else { return };
        let mut steps = vec![];
        if both_ {
            steps.push(Step::new(&dir, ["checkout", "-q", &f.main]));
            steps.push(Step::new(&dir, ["merge", "--no-ff", "--no-edit", &here]));
            let tag = v[1].trim();
            if !tag.is_empty() {
                steps.push(Step::new(&dir, ["tag", "-a", tag, "-m", tag]));
            }
        }
        steps.push(Step::new(&dir, ["checkout", "-q", &f.develop]));
        steps.push(Step::new(&dir, ["merge", "--no-ff", "--no-edit", &here]));
        if v[0] == "true" {
            steps.push(Step::new(&dir, ["branch", "-d", &here]));
        }
        let _ = before;
        ctx.send_event(send(Task::new(tf("Finish {}", &[&here]), repo, steps).say(tf("{} is finished", &[&here]))));
    })
}
