//! Commands. A menu, a key, the palette and a click all come here.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use crux_core::render::render;
use dendrolith_git::Oid;
use dendrolith_git::conflict::{self, Take};
use dendrolith_git::find::Kind;
use dendrolith_git::log::Spec;
use dendrolith_git::status::{Entry, What as Is};

use crate::app::*;
use crate::deeds;
use crate::effects::*;
use crate::jobs;
use crate::model::*;
use crate::page::{Row, What};
use crate::palette;
use crate::tr::{t, tf, tn};

/// Rows of the history that come at once, before all the others.
const FIRST: usize = 400;

/// What only the shell can do.
const SHELLS: [&str; 10] = ["edit.undo", "edit.redo", "edit.cut", "edit.copy", "edit.paste", "edit.select-all", "view.find", "shell.fullscreen", "shell.minimize", "shell.settings"];

pub fn run(m: &mut Model, window: u32, id: &str, arg: &str) -> Cmd {
    let (id, arg) = match id.split_once(' ') {
        Some((i, a)) if arg.is_empty() => (i, a),
        _ => (id, arg),
    };
    if m.win(window).is_none() {
        // Settings are there without a window too.
        if let Some(k) = id.strip_prefix("set.") {
            return both(set(m, window, k, arg), render());
        }
        if id == "shell.settings" {
            return shell(ShellOp::Perform { window, what: id.into(), arg: String::new() });
        }
        // The last window may be closed; what begins with nothing works still.
        if !["file.new-window", "file.open", "file.open-path", "file.create", "file.clone", "palette.known"].contains(&id) {
            return done();
        }
        let w = new_window(m, String::new());
        let new = shell(ShellOp::NewWindow { window: w, frame: String::new() });
        return if id == "file.new-window" { both(new, render()) } else { both(new, run(m, w, id, arg)) };
    }
    m.front = window;
    if let Some(k) = id.strip_prefix("set.") {
        return set(m, window, k, arg);
    }
    if SHELLS.contains(&id) {
        return shell(ShellOp::Perform { window, what: id.into(), arg: arg.into() });
    }
    let group = id.split('.').next().unwrap_or("");
    match group {
        "go" => goes(m, window, id, arg),
        "page" => pages(m, window, id, arg),
        "palette" => palettes(m, window, id, arg),
        "file" => files(m, window, id, arg),
        "view" | "side" | "window" | "known" | "git" => views(m, window, id, arg),
        "log" => match id {
            "log.select" | "log.step" | "log.search" | "log.code" => rows(m, window, id, arg),
            _ => deeds::run(m, window, id, arg),
        },
        _ => deeds::run(m, window, id, arg),
    }
}

// ----- where one is ----------------------------------------------------------------

pub fn go(m: &mut Model, window: u32, at: At, place: Option<Place>) -> Cmd {
    let Some(w) = m.win_mut(window) else { return done() };
    if let At::One(id) = at
        && w.repo(id).is_none_or(|r| !r.is_real())
    {
        return done();
    }
    // Going to another repository, one looks at the same side of it.
    let place = place.unwrap_or_else(|| match &w.place {
        Place::History(s) if s.reflog && at != At::All => w.place.clone(),
        Place::History(_) => Place::History(Spec::default()),
        _ => Place::Changes,
    });
    if (at, &place) == (w.at, &w.place) {
        return done();
    }
    let now = Spot { at: w.at, place: w.place.clone() };
    w.back.push(now);
    if w.back.len() > 100 {
        w.back.remove(0);
    }
    w.forth.clear();
    move_to(m, window, at, place)
}

fn move_to(m: &mut Model, window: u32, at: At, place: Place) -> Cmd {
    let Some(w) = m.win_mut(window) else { return done() };
    if at != w.at {
        w.draft_stamp += 1;
    }
    (w.at, w.place) = (at, place);
    w.filter.clear();
    both(show(m, window), both(keep(m), render()))
}

pub fn go_changes(m: &mut Model, window: u32) -> Cmd {
    let Some(at) = m.win(window).map(|w| w.at) else { return done() };
    go(m, window, at, Some(Place::Changes))
}

/// Shows anew what the place holds.
pub fn show(m: &mut Model, window: u32) -> Cmd {
    let Some(w) = m.win_mut(window) else { return done() };
    w.files.clear();
    w.anchor = None;
    w.lines = None;
    w.closed.clear();
    w.log_stop.store(true, Ordering::Relaxed);
    let (query, token, seek) = (std::mem::take(&mut w.history.query), w.history.token, w.history.seek.take());
    w.history = History { token, query: if matches!(w.place, Place::History(_)) { query } else { String::new() }, seek, ..History::default() };
    w.list_stamp += 1;
    w.side_stamp += 1;
    w.show_stamp += 1;
    match &w.place {
        Place::Changes => first_file(m, window),
        Place::History(_) => both(clear_page(m, window), ask_log(m, window)),
        Place::Stash(_) => show_page(m, window),
    }
}

fn clear_page(m: &mut Model, window: u32) -> Cmd {
    if let Some(w) = m.win_mut(window) {
        w.ask_page();
        w.page = None;
        w.page_error.clear();
        w.lines = None;
        w.page_stamp += 1;
    }
    render()
}

fn flat(w: &Win) -> Vec<FileId> {
    w.listed().into_iter().flat_map(|(r, all)| all.into_iter().map(|e| FileId { repo: r.id, path: e.path.clone() })).collect()
}

pub fn first_file(m: &mut Model, window: u32) -> Cmd {
    let Some(w) = m.win_mut(window) else { return done() };
    let first = w.listed().into_iter().find_map(|(r, all)| all.first().map(|e| FileId { repo: r.id, path: e.path.clone() }));
    w.anchor = first.clone();
    w.files = first.into_iter().collect();
    w.list_stamp += 1;
    show_page(m, window)
}

pub fn ask_log(m: &mut Model, window: u32) -> Cmd {
    let Some(w) = m.win_mut(window) else { return done() };
    let Place::History(spec) = w.place.clone() else { return done() };
    w.log_stop.store(true, Ordering::Relaxed);
    w.log_stop = Arc::default();
    w.history.token += 1;
    w.history.loading = true;
    let (token, stop) = (w.history.token, w.log_stop.clone());
    let own = w.own && spec.is_whole();
    let spec = Spec { own, ..spec };
    let on = move |out| Event::Log { window, token, out };
    match w.at {
        At::One(id) => {
            let Some(dir) = w.repo(id).map(|r| r.path.clone()) else { return done() };
            // Nothing is there before the first commit.
            let whole = ask_git(AskOp::Log { dir: dir.clone(), spec: spec.clone(), most: 0, stop: stop.clone() }, on);
            both(ask_git(AskOp::Log { dir, spec, most: FIRST, stop }, on), whole)
        }
        At::All => {
            let dirs: Vec<_> = w.shown().iter().filter(|r| r.status.as_ref().is_none_or(|s| !s.head.is_none())).map(|r| (r.id, r.path.clone())).collect();
            both(ask_git(AskOp::Logs { dirs: dirs.clone(), own, most: 60, stop: stop.clone() }, on), ask_git(AskOp::Logs { dirs, own, most: 0, stop }, on))
        }
    }
}

/// The repository of a row of the history.
pub fn repo_of(w: &Win, at: u32) -> Option<u32> {
    match w.at {
        At::One(id) => Some(id),
        At::All => w.history.log.as_ref()?.from.get(at as usize).copied(),
    }
}

/// Picked commits, as they stand in the list.
pub fn commits(w: &Win) -> Vec<(u32, Oid)> {
    let Some(l) = &w.history.log else { return vec![] };
    let mut p = w.history.picked.clone();
    p.sort();
    p.iter().filter_map(|i| Some((repo_of(w, *i)?, *l.oids.get(*i as usize)?))).collect()
}

pub fn show_page(m: &mut Model, window: u32) -> Cmd {
    let how = How { blank: m.settings.blank, context: m.settings.context };
    let Some(w) = m.win_mut(window) else { return done() };
    match w.place.clone() {
        Place::Changes => {
            let files: Vec<Local> = w
                .files
                .iter()
                .filter_map(|f| {
                    let (r, e) = (w.repo(f.repo)?, w.entry(f)?);
                    let changed = e.what == Is::Changed;
                    Some(Local {
                        repo: r.id,
                        dir: r.path.clone(),
                        path: e.path.clone(),
                        from: e.from.clone(),
                        staged: e.staged(),
                        unstaged: changed && e.unstaged(),
                        fresh: e.what == Is::Untracked,
                        conflict: e.what == Is::Conflict,
                    })
                })
                .collect();
            if files.is_empty() {
                return clear_page(m, window);
            }
            let (token, stop) = w.ask_page();
            ask_git(AskOp::Local { files, how, stop }, move |out| Event::Page { window, token, what: What::Local, repo: 0, dir: Default::default(), file: String::new(), out })
        }
        Place::History(spec) => {
            let all = commits(w);
            let two = all.len() == 2 && all[0].0 == all[1].0;
            let last = w.history.picked.last().and_then(|i| Some((repo_of(w, *i)?, *w.history.log.as_ref()?.oids.get(*i as usize)?)));
            let Some((repo, rev)) = (if two { Some(all[0]) } else { last }) else { return clear_page(m, window) };
            let from = two.then(|| all[1].1.to_string());
            let file = (!spec.file.is_empty()).then_some(spec.file);
            ask_commit(w, repo, from, rev.to_string(), file, how, if two { What::Compare } else { What::Commit })
        }
        Place::Stash(o) => {
            let At::One(repo) = w.at else { return clear_page(m, window) };
            ask_commit(w, repo, Some(format!("{o}^1")), o.to_string(), None, how, What::Stash)
        }
    }
}

fn ask_commit(w: &mut Win, repo: u32, from: Option<String>, rev: String, file: Option<String>, how: How, what: What) -> Cmd {
    let Some(dir) = w.repo(repo).map(|r| r.path.clone()) else { return done() };
    let (token, stop) = w.ask_page();
    let window = w.id;
    ask_git(AskOp::Commit { dir: dir.clone(), from, rev, file, how, stop }, move |out| Event::Page { window, token, what, repo, dir, file: String::new(), out })
}

/// Rows of the sidebar one can go to, as they are shown.
pub fn stops(w: &Win) -> Vec<At> {
    let real: Vec<&Repo> = w.repos.iter().filter(|r| r.is_real() && !w.parents(r.id).iter().any(|p| w.folded.contains(&fold_key(w, *p)))).collect();
    let mut out = vec![];
    if w.repos.iter().filter(|r| r.is_real()).count() > 1 {
        out.push(At::All);
    }
    out.extend(real.iter().map(|r| At::One(r.id)));
    out
}

/// What a repository is called among folded things.
pub fn fold_key(w: &Win, id: u32) -> String {
    w.repo(id).map(|r| format!("repo {}", r.path.display())).unwrap_or_default()
}

fn goes(m: &mut Model, window: u32, id: &str, arg: &str) -> Cmd {
    let w = m.win(window).expect("it is there");
    if w.root.is_none() {
        return done();
    }
    let at = w.at;
    let mut words = arg.splitn(2, ' ');
    let first = words.next().and_then(|a| a.parse::<u32>().ok());
    let rest = words.next().unwrap_or("").to_string();
    match id {
        "go.repo" => go(m, window, first.map_or(At::All, At::One), None),
        "go.all" => {
            if stops(w).contains(&At::All) { go(m, window, At::All, None) } else { done() }
        }
        "go.next" | "go.prev" => {
            let all = stops(w);
            let n = all.iter().position(|a| *a == at).unwrap_or(0);
            let to = if id == "go.next" { n + 1 } else { n.wrapping_sub(1) };
            match all.get(to) {
                Some(a) => go(m, window, *a, None),
                None => done(),
            }
        }
        "go.parent" => {
            let up = w.owner().and_then(|id| w.parents(id).into_iter().find(|p| w.repo(*p).is_some_and(|r| r.is_real())));
            match up {
                Some(p) => go(m, window, At::One(p), None),
                None if stops(w).contains(&At::All) => go(m, window, At::All, None),
                None => done(),
            }
        }
        "go.back" | "go.forth" => {
            let w = m.win_mut(window).expect("it is there");
            let now = Spot { at: w.at, place: w.place.clone() };
            // What is gone meanwhile is passed over.
            loop {
                let Some(s) = (if id == "go.back" { w.back.pop() } else { w.forth.pop() }) else { return done() };
                let there = match s.at {
                    At::All => true,
                    At::One(id) => w.repo(id).is_some_and(|r| r.is_real()),
                };
                if there && s != now {
                    if id == "go.back" { w.forth.push(now) } else { w.back.push(now) }
                    return move_to(m, window, s.at, s.place);
                }
            }
        }
        "go.changes" => go(m, window, first.map_or(at, At::One), Some(Place::Changes)),
        "go.history" => go(m, window, first.map_or(at, At::One), Some(Place::History(Spec::default()))),
        "go.reflog" => {
            let Some(r) = deeds::target(w, arg).map(|r| r.id) else { return done() };
            go(m, window, At::One(r), Some(Place::History(Spec { reflog: true, ..Spec::default() })))
        }
        // Of one branch, a tag, or what is between two: `main..topic`.
        "go.branch" => match first {
            Some(r) => go(m, window, At::One(r), Some(Place::History(Spec { revs: vec![rest], ..Spec::default() }))),
            None => done(),
        },
        "go.stash" => match (first, Oid::parse(&rest)) {
            (Some(r), Some(o)) => go(m, window, At::One(r), Some(Place::Stash(o))),
            _ => done(),
        },
        "go.commit" => match (first, Oid::parse(&rest)) {
            (Some(r), Some(o)) => {
                let w = m.win_mut(window).expect("it is there");
                w.history.seek = Some(Seek { oid: o, near: None });
                w.history.query.clear();
                let place = Place::History(Spec::default());
                if (w.at, &w.place) == (At::One(r), &place) {
                    return both(show(m, window), render());
                }
                go(m, window, At::One(r), Some(place))
            }
            _ => done(),
        },
        _ => done(),
    }
}

// ----- the list --------------------------------------------------------------------

fn rows(m: &mut Model, window: u32, id: &str, arg: &str) -> Cmd {
    let w = m.win_mut(window).expect("it is there");
    if let Place::Stash(o) = w.place {
        let all = crate::state::stashes(w);
        let by = arg.split(' ').next().and_then(|n| n.parse::<i64>().ok());
        let now = all.iter().position(|x| x.oid == o).map_or(-1, |i| i as i64);
        let to = match (id, by) {
            ("log.select", Some(n)) => n,
            ("log.step", Some(n)) => (now + n).clamp(0, all.len() as i64 - 1),
            _ => return done(),
        };
        let Some(next) = usize::try_from(to).ok().and_then(|i| all.get(i)).map(|x| x.oid).filter(|x| *x != o) else { return done() };
        w.place = Place::Stash(next);
        w.list_stamp += 1;
        w.side_stamp += 1;
        w.show_stamp += 1;
        w.closed.clear();
        return both(show_page(m, window), render());
    }
    let h = &mut w.history;
    match id {
        "log.select" => {
            let (row, how) = arg.split_once(' ').unwrap_or((arg, ""));
            let Some(at) = row.parse::<usize>().ok().and_then(|r| h.at(r)).map(|i| i as u32) else { return done() };
            match how {
                "add" => {
                    if h.picked.contains(&at) && h.picked.len() > 1 { h.picked.retain(|p| *p != at) } else if !h.picked.contains(&at) { h.picked.push(at) }
                    h.anchor = at;
                }
                "extend" => {
                    let (a, b) = (h.row(h.anchor).unwrap_or(0), h.row(at).unwrap_or(0));
                    h.picked = (a.min(b)..=a.max(b)).filter_map(|r| h.at(r)).map(|i| i as u32).collect();
                    if a > b {
                        h.picked.reverse();
                    }
                }
                // The other button leaves what is picked if it is among it.
                "keep" if h.picked.contains(&at) => return done(),
                _ => {
                    if h.picked == [at] {
                        return done();
                    }
                    (h.picked, h.anchor) = (vec![at], at);
                }
            }
        }
        "log.step" => {
            let (by, how) = arg.split_once(' ').unwrap_or((arg, ""));
            let now = h.picked.last().and_then(|p| h.row(*p)).map(|r| r as i64);
            let to = (now.unwrap_or(-1) + by.parse::<i64>().unwrap_or(0)).clamp(0, h.len() as i64 - 1);
            if h.is_empty() || Some(to) == now {
                return done();
            }
            w.show_stamp += 1;
            return rows(m, window, "log.select", &format!("{to} {how}"));
        }
        "log.search" => {
            h.query = arg.into();
            h.search();
            // The first that was found, unless the picked one is among them.
            if !h.picked.iter().any(|p| h.row(*p).is_some()) {
                h.picked = h.at(0).map(|i| i as u32).into_iter().collect();
                h.anchor = h.picked.first().copied().unwrap_or(0);
            }
            w.show_stamp += 1;
        }
        // Commits that add or take away a text; git looks for them itself.
        _ => {
            let Place::History(s) = &w.place else { return done() };
            let spec = Spec { code: arg.into(), ..s.clone() };
            let at = w.at;
            w.history.query.clear();
            return go(m, window, at, Some(Place::History(spec)));
        }
    }
    w.lines = None;
    w.list_stamp += 1;
    both(show_page(m, window), render())
}

fn file_id(arg: &str) -> Option<FileId> {
    let (r, p) = arg.split_once(' ')?;
    Some(FileId { repo: r.parse().ok()?, path: p.into() })
}

/// The picked files as git tells of them, by repository.
pub fn picked(w: &Win) -> Vec<(&Repo, Vec<&Entry>)> {
    let some: HashSet<&FileId> = w.files.iter().collect();
    if w.place != Place::Changes {
        return vec![];
    }
    w.shown()
        .into_iter()
        .map(|r| (r, r.entries().iter().filter(|e| some.contains(&FileId { repo: r.id, path: e.path.clone() })).collect::<Vec<_>>()))
        .filter(|(_, e)| !e.is_empty())
        .collect()
}

/// A file a command is about: picked in the list, or the one of the page.
pub fn one_file(w: &Win, arg: &str) -> Option<FileId> {
    file_id(arg).or_else(|| (w.place == Place::Changes).then(|| w.files.last().cloned()).flatten()).or_else(|| {
        let p = w.page.as_ref()?;
        let row = w.lines.map_or(0, |l| l.0);
        Some(FileId { repo: p.repo(row)?.0, path: p.path(row)?.into() })
    })
}

pub fn stage_task(w: &Win, on: bool, some: Vec<(&Repo, Vec<&Entry>)>) -> Option<Task> {
    let mut task = Task::new(if on { t("Stage") } else { t("Unstage") }, 0, vec![]);
    task.repos.clear();
    for (r, all) in some {
        let all: Vec<&Entry> = all.into_iter().filter(|e| if on { e.unstaged() } else { e.staged() } && !w.is_nested(r, e)).collect();
        if all.is_empty() {
            continue;
        }
        task.repos.push(r.id);
        task.steps.extend(if on { jobs::stage(&r.path, &all) } else { jobs::unstage(r, &all) });
    }
    task.apart = task.repos.len() > 1;
    (!task.steps.is_empty()).then_some(task)
}

fn stage(m: &mut Model, window: u32, on: bool, some: impl Fn(&Win) -> Vec<(&Repo, Vec<&Entry>)>) -> Cmd {
    let w = m.win(window).expect("it is there");
    match stage_task(w, on, some(w)) {
        Some(t) => begin(m, window, t),
        None => done(),
    }
}

fn files(m: &mut Model, window: u32, id: &str, arg: &str) -> Cmd {
    let w = m.win_mut(window).expect("it is there");
    match id {
        "file.new-window" => {
            let id = new_window(m, String::new());
            return both(shell(ShellOp::NewWindow { window: id, frame: String::new() }), render());
        }
        "file.close" => return shell(ShellOp::CloseWindow { window }),
        "file.open" => return open_panel(window, t("Open a repository, or a folder with repositories"), false, |p| ("file.open-path", p)),
        "file.open-path" => return open(m, window, arg.into()),
        "file.create" | "file.create-at" | "file.clone" => return deeds::run(m, window, id, arg),
        "file.pick" | "file.add" | "file.extend" | "file.menu" => {
            let Some(f) = file_id(arg) else { return done() };
            match id {
                "file.add" => {
                    if w.files.contains(&f) && w.files.len() > 1 { w.files.retain(|x| *x != f) } else if !w.files.contains(&f) { w.files.push(f.clone()) }
                    w.anchor = Some(f);
                }
                "file.extend" => {
                    let all = flat(w);
                    let find = |f: &FileId| all.iter().position(|x| x == f);
                    let (Some(a), Some(b)) = (w.anchor.as_ref().and_then(find).or(Some(0)), find(&f)) else { return done() };
                    w.files = all[a.min(b)..=a.max(b)].to_vec();
                    if a > b {
                        w.files.reverse();
                    }
                }
                "file.menu" if w.files.contains(&f) => return done(),
                _ => {
                    if w.files == [f.clone()] {
                        return done();
                    }
                    (w.files, w.anchor) = (vec![f.clone()], Some(f));
                }
            }
        }
        "file.step" => {
            let (by, how) = arg.split_once(' ').unwrap_or((arg, ""));
            let all = flat(w);
            let now = w.files.last().and_then(|f| all.iter().position(|x| x == f)).map(|i| i as i64);
            let to = (now.unwrap_or(-1) + by.parse::<i64>().unwrap_or(0)).clamp(0, all.len() as i64 - 1);
            if all.is_empty() || Some(to) == now {
                return done();
            }
            w.show_stamp += 1;
            let f = &all[to as usize];
            return files(m, window, if how == "extend" { "file.extend" } else { "file.pick" }, &format!("{} {}", f.repo, f.path));
        }
        "file.all" => w.files = flat(w),
        // All of one repository.
        "file.repo" => {
            let Ok(r) = arg.parse::<u32>() else { return done() };
            w.files = flat(w).into_iter().filter(|f| f.repo == r).collect();
            w.anchor = w.files.first().cloned();
        }
        "file.filter" => {
            w.filter = arg.into();
            let all: HashSet<FileId> = flat(w).into_iter().collect();
            w.files.retain(|f| all.contains(f));
            if w.files.is_empty() {
                return both(first_file(m, window), render());
            }
        }
        // The box of one file; of all picked if it is one of them.
        "file.check" => {
            let Some(f) = file_id(arg) else { return done() };
            let Some(e) = w.entry(&f) else { return done() };
            let on = e.unstaged();
            if w.files.contains(&f) {
                return stage(m, window, on, picked);
            }
            return stage(m, window, on, |w| w.shown().into_iter().filter(|r| r.id == f.repo).map(|r| (r, r.entries().iter().filter(|e| e.path == f.path).collect())).collect());
        }
        // The box of a repository.
        "file.check-repo" => {
            let Ok(id) = arg.parse::<u32>() else { return done() };
            let on = w.listed().iter().any(|(r, all)| r.id == id && all.iter().any(|e| e.unstaged() && e.what != Is::Conflict));
            return stage(m, window, on, |w| w.listed().into_iter().filter(|(r, _)| r.id == id).map(|(r, e)| (r, e.into_iter().filter(|e| e.what != Is::Conflict).collect())).collect());
        }
        "file.toggle" => {
            let on = picked(w).iter().any(|(_, all)| all.iter().any(|e| e.unstaged()));
            return stage(m, window, on, picked);
        }
        // Conflicts are left out: to stage one says that it is settled.
        "file.stage-all" => return stage(m, window, true, |w| w.listed().into_iter().map(|(r, e)| (r, e.into_iter().filter(|e| e.what != Is::Conflict).collect())).collect()),
        "file.unstage-all" => return stage(m, window, false, |w| w.listed()),
        "file.discard" => return deeds::discard(m, window),
        "file.history" => {
            let Some(f) = one_file(w, arg) else { return done() };
            return go(m, window, At::One(f.repo), Some(Place::History(Spec { file: f.path, ..Spec::default() })));
        }
        "file.blame" => {
            let Some(f) = one_file(w, arg) else { return done() };
            // In the history: as it was in that commit.
            let rev = match (&w.place, commits(w).first()) {
                (Place::History(_), Some((_, o))) => o.to_string(),
                _ => String::new(),
            };
            let Some(dir) = w.repo(f.repo).map(|r| r.path.clone()) else { return done() };
            let (token, _) = w.ask_page();
            let (repo, file) = (f.repo, f.path.clone());
            return ask_git(AskOp::Blame { dir: dir.clone(), rev, file: f.path }, move |out| Event::Page { window, token, what: What::Blame, repo, dir, file, out });
        }
        "file.open-file" | "file.reveal" | "file.copy-path" | "file.edit" => {
            let Some(f) = one_file(w, arg) else { return done() };
            let Some(path) = w.repo(f.repo).map(|r| r.path.join(&f.path).display().to_string()) else { return done() };
            return match id {
                "file.open-file" => shell(ShellOp::OpenWith { path, app: String::new() }),
                "file.edit" => shell(ShellOp::OpenWith { path, app: m.settings.editor.clone() }),
                "file.reveal" => shell(ShellOp::Reveal { path }),
                _ => both(shell(ShellOp::Copy { text: f.path }), toast(window, t("Copied"))),
            };
        }
        // Another name, a kind of files or a folder isn't told of any more.
        "file.ignore" | "file.ignore-kind" | "file.ignore-folder" => {
            let all: Vec<(std::path::PathBuf, String)> = picked(w)
                .into_iter()
                .flat_map(|(r, e)| e.into_iter().map(|e| (r.path.join(".gitignore"), e.path.clone())))
                .filter_map(|(to, p)| {
                    let name = p.trim_end_matches('/').rsplit('/').next()?;
                    Some((to, match id {
                        "file.ignore" => format!("/{p}"),
                        "file.ignore-kind" => format!("*.{}", name.rsplit_once('.').filter(|(a, _)| !a.is_empty())?.1),
                        _ => format!("/{}/", p.trim_end_matches('/').rsplit_once('/')?.0),
                    }))
                })
                .collect();
            let mut seen = HashSet::new();
            return crate::app::all(all.into_iter().filter(|x| seen.insert(x.clone())).map(|(path, line)| disk(DiskOp::Append { path, line })));
        }
        _ => return deeds::run(m, window, id, arg),
    }
    let w = m.win_mut(window).expect("it is there");
    w.lines = None;
    w.closed.clear();
    w.list_stamp += 1;
    both(show_page(m, window), render())
}

pub fn open_panel(window: u32, title: String, files: bool, on: fn(String) -> (&'static str, String)) -> Cmd {
    crux_core::Command::new(move |ctx| async move {
        if let Answer::Words(w) = ctx.request_from_shell(ShellOp::OpenPanel { window, title, files }).await
            && let Some(p) = w.into_iter().next()
        {
            let (id, arg) = on(p);
            ctx.send_event(Event::Command { window, id: id.into(), arg });
        }
    })
}

// ----- the page --------------------------------------------------------------------

/// Which rows a command on the page is about.
fn span(w: &Win, arg: &str) -> Option<Range<usize>> {
    let p = w.page.as_ref()?;
    let chosen = w.lines.map(|(a, b)| a..b);
    let Ok(row) = arg.parse::<usize>() else { return chosen };
    if let Row::File { .. } = p.rows.get(row)? {
        let end = (row + 1..p.rows.len()).find(|i| matches!(p.rows[*i], Row::File { .. } | Row::Gap)).unwrap_or(p.rows.len());
        return Some(row..end);
    }
    let place = p.place(row);
    // Lines that are chosen in this place go before all of it.
    Some(chosen.filter(|c| c.start < place.end && place.start < c.end).unwrap_or(place))
}

fn pages(m: &mut Model, window: u32, id: &str, arg: &str) -> Cmd {
    let (blank, thin) = (m.settings.blank, m.settings.context == 0);
    let w = m.win_mut(window).expect("it is there");
    if id == "page.context" {
        let n = (m.settings.context as i64 + arg.parse::<i64>().unwrap_or(0)).clamp(0, 100) as u32;
        m.settings.context = n;
        return both(keep_settings(m), show_page(m, window));
    }
    let Some(p) = w.page.clone() else { return done() };
    match id {
        "page.fold" => {
            let Some(row) = arg.parse::<usize>().ok() else { return done() };
            let Some(k) = p.key(row) else { return done() };
            if !w.closed.remove(&k) {
                w.closed.insert(k);
            }
            again(w)
        }
        "page.fold-all" | "page.unfold-all" => {
            // The set holds what was turned over: long files begin folded.
            let open: Vec<(bool, String)> = p.files().iter().filter_map(|(i, _)| Some((p.is_open(*i, &w.closed), p.key(*i)?))).collect();
            for (is, k) in open {
                if is == (id == "page.fold-all") && !w.closed.remove(&k) {
                    w.closed.insert(k);
                }
            }
            again(w)
        }
        "page.copy" => match w.lines {
            Some((a, b)) => shell(ShellOp::Copy { text: p.text(a..b) }),
            None => done(),
        },
        "page.all" => {
            w.lines = Some((0, p.rows.len()));
            w.page_stamp += 1;
            render()
        }
        "page.none" => {
            w.lines = None;
            w.page_stamp += 1;
            render()
        }
        "page.stage" | "page.unstage" | "page.discard" => {
            let on = id == "page.stage";
            let Some(rows) = span(w, arg) else { return done() };
            if let Some(Row::File { .. }) = p.rows.get(rows.start) {
                let (Some((repo, ..)), Some(path)) = (p.repo(rows.start), p.path(rows.start)) else { return done() };
                let f = FileId { repo, path: path.into() };
                if id == "page.discard" {
                    return deeds::discard_some(m, window, vec![f]);
                }
                return stage(m, window, on, |w| w.shown().into_iter().filter(|r| r.id == f.repo).map(|r| (r, r.entries().iter().filter(|e| e.path == f.path).collect())).collect());
            }
            if blank {
                return toast(window, t("Changes of blanks are hidden: only whole files can be staged"));
            }
            let discard = id == "page.discard";
            let all = p.patches(rows, !on);
            let mut task = Task::new(if on { t("Stage") } else if discard { t("Discard") } else { t("Unstage") }, 0, vec![]);
            task.repos.clear();
            let mut back = vec![];
            for (repo, dir, staged, patch) in all {
                if !discard && staged == on {
                    continue;
                }
                let mut a = vec!["apply", "--whitespace=nowarn"];
                if thin {
                    a.push("--unidiff-zero");
                }
                a.extend(match (discard, staged) {
                    (false, _) => vec!["--cached"],
                    (true, true) => vec!["--index"],
                    (true, false) => vec![],
                });
                back.push(Step::new(&dir, a.clone()).with(patch.clone()));
                if !on {
                    a.push("--reverse");
                }
                task.steps.push(Step::new(&dir, a).with(patch));
                task.repos.push(repo);
            }
            if discard {
                task.back = Back::Steps(back);
            }
            w.lines = None;
            begin(m, window, task)
        }
        // Settles a conflict: `row ours`.
        "page.take" => {
            let (row, side) = arg.split_once(' ').unwrap_or((arg, ""));
            let Some(row) = row.parse::<usize>().ok() else { return done() };
            let (Some((path, text, block)), Some((repo, dir, _))) = (p.clash(row), p.repo(row)) else { return done() };
            let take = match side {
                "ours" => Take::Ours,
                "theirs" => Take::Theirs,
                _ => Take::Both,
            };
            let new = conflict::settle(text, Some(block), take);
            let lines: Vec<&str> = new.lines().collect();
            let rest = conflict::find(&lines).len();
            let mut s = Step { dir: dir.clone(), writes: Some((path.into(), new.into_bytes())), ..Step::default() };
            if rest == 0 {
                s.args = Step::new(dir, ["add", "--", path]).args;
            }
            let before = Step { dir: dir.clone(), writes: Some((path.into(), text.as_bytes().to_vec())), ..Step::default() };
            let mut task = Task::new(t("Settle a Conflict"), repo, vec![s]).back(Back::Steps(vec![before]));
            if rest == 0 {
                task.say = tf("{} is settled", &[path.rsplit('/').next().unwrap_or(path)]);
                // Back among the conflicts, as git had it.
                task.back = Back::No;
            }
            begin(m, window, task)
        }
        "page.blamed" => {
            let Some(row) = arg.parse::<usize>().ok() else { return done() };
            let (Some(o), Some((repo, ..))) = (p.blamed(row), p.repo(row)) else { return done() };
            if o.is_none() {
                return done();
            }
            goes(m, window, "go.commit", &format!("{repo} {o}"))
        }
        // The commit a submodule went to, in its own history.
        "page.sub" => {
            let Some(row) = arg.parse::<usize>().ok() else { return done() };
            let (Some(f), Some((repo, ..))) = (p.file(row), p.repo(row)) else { return done() };
            let Some(sub) = w.repos.iter().find(|r| r.parent == Some(repo) && r.inner == f.path && r.is_real()) else { return done() };
            let (id, to) = (sub.id, f.sub.map_or(Oid::NONE, |s| if s.1.is_none() { s.0 } else { s.1 }));
            goes(m, window, "go.commit", &format!("{id} {to}"))
        }
        "page.back" => show_page(m, window),
        _ => done(),
    }
}

fn again(w: &mut Win) -> Cmd {
    if let Some(p) = &w.page {
        w.page = Some(Arc::new(p.again(&w.closed)));
        w.lines = None;
        w.page_stamp += 1;
    }
    render()
}

// ----- the rest --------------------------------------------------------------------

fn palettes(m: &mut Model, window: u32, id: &str, arg: &str) -> Cmd {
    let w = m.win_mut(window).expect("it is there");
    match id {
        "palette.query" => {
            if let Some(p) = &mut w.palette {
                p.query = arg.into();
                p.picked = 0;
            }
            palette::refresh(m, window);
        }
        "palette.step" => {
            if let Some(p) = &mut w.palette {
                let n = p.rows.len() as i64;
                if n > 0 {
                    p.picked = (p.picked as i64 + arg.parse::<i64>().unwrap_or(0)).rem_euclid(n) as usize;
                }
            }
        }
        "palette.pick" => {
            if let (Some(p), Ok(i)) = (&mut w.palette, arg.parse::<usize>()) {
                p.picked = i.min(p.rows.len().saturating_sub(1));
            }
        }
        "palette.close" => w.palette = None,
        "palette.take" => {
            let row = w.palette.as_ref().and_then(|p| p.rows.get(p.picked).cloned());
            let Some(r) = row.filter(|r| !r.id.is_empty()) else { return done() };
            // A command may open the palette anew.
            w.palette = None;
            return both(run(m, window, &r.id, &r.arg), render());
        }
        _ => {
            let mode = id.trim_start_matches("palette.");
            if w.palette.as_ref().is_some_and(|p| p.mode == mode) {
                w.palette = None;
                return render();
            }
            let mut out = done();
            if mode == "files" {
                out = all(w.shown().iter().map(|r| (r.id, r.path.clone())).map(|(repo, dir)| ask_git(AskOp::Files { dir }, move |out| Event::Files { window, repo, out })));
            }
            palette::open(m, window, mode, arg);
            return both(out, render());
        }
    }
    render()
}

fn set(m: &mut Model, window: u32, k: &str, arg: &str) -> Cmd {
    let v = match (arg, m.settings.flag(k)) {
        ("", Some(now)) => (!now).into(),
        _ => serde_json::from_str(arg).unwrap_or_else(|_| arg.into()),
    };
    if !m.settings.set(k, v) {
        return done();
    }
    let mut out = keep_settings(m);
    if ["blank", "context", "tab"].contains(&k) {
        out = both(out, show_page(m, window));
    }
    for w in &mut m.windows {
        w.side_stamp += 1;
        w.list_stamp += 1;
    }
    out
}

fn views(m: &mut Model, window: u32, id: &str, arg: &str) -> Cmd {
    let w = m.win_mut(window).expect("it is there");
    match id {
        "view.sidebar" => {
            w.sidebar = !w.sidebar;
            both(keep(m), render())
        }
        // Only what was made on the branch itself, or what merges brought too.
        "view.own" => {
            if !matches!(&w.place, Place::History(s) if s.is_whole()) {
                return done();
            }
            w.own = !w.own;
            let h = &mut w.history;
            let last = h.picked.last().and_then(|i| h.log.as_ref().map(|l| (l, *i as usize))).filter(|(l, i)| *i < l.len());
            h.seek = h.seek.or(last.map(|(l, i)| Seek { oid: l.oids[i], near: Some(l.times[i]) }));
            all([ask_log(m, window), keep(m), render()])
        }
        "view.refresh" => {
            let all_: Vec<u32> = w.repos.iter().filter(|r| r.is_real()).map(|r| r.id).collect();
            let out = all(all_.into_iter().map(|r| both(ask_status(m, r), ask_refs(m, r))).collect::<Vec<_>>());
            all([out, find(m, window), render()])
        }
        "side.fold" => {
            if !w.folded.remove(arg) {
                w.folded.insert(arg.into());
            }
            w.side_stamp += 1;
            both(keep(m), render())
        }
        "window.frame" => {
            w.frame = arg.into();
            keep(m)
        }
        "window.front" => done(),
        "window.closed" => {
            w.stop.store(true, Ordering::Relaxed);
            w.log_stop.store(true, Ordering::Relaxed);
            m.windows.retain(|x| x.id != window);
            m.front = m.windows.last().map_or(0, |w| w.id);
            both(watch(m), keep(m))
        }
        "known.forget" => {
            m.known.retain(|k| k.path.display().to_string() != arg);
            both(keep(m), render())
        }
        "git.stop" => {
            for r in m.running.iter().filter(|r| r.id.to_string() == arg || arg.is_empty() && r.window == window) {
                r.stop.store(true, Ordering::Relaxed);
            }
            render()
        }
        "git.undo" => {
            let Some(u) = w.undo.pop() else { return done() };
            if let Some((at, d)) = u.draft {
                let owner = if let At::One(id) = at { Some(id) } else { None };
                let now = w.drafts.entry(owner).or_default();
                if now.text().is_empty() {
                    *now = d;
                    w.draft_stamp += 1;
                }
            }
            let mut task = Task::new(tf("Undo {}", &[&u.title]), 0, u.steps);
            task.repos = u.repos;
            task.say = tf("Undone: {}", &[&u.title]);
            begin(m, window, task)
        }
        _ => done(),
    }
}

/// Whether a command can be used now, whether it is on, and another title.
pub fn state(m: &Model, window: u32, id: &str) -> (bool, bool, String) {
    let yes = |b: bool| (b, false, String::new());
    let Some(w) = m.win(window) else {
        return yes(["file.new-window", "file.open", "file.create", "file.clone", "palette.known", "shell.settings"].contains(&id));
    };
    let real = w.repos.iter().filter(|r| r.is_real()).count();
    let is_open = w.root.is_some() && real > 0;
    let r = deeds::target(w, "");
    let picks = commits(w);
    let head = |r: &Repo| r.branch().map(|b| b.to_string());
    if let Some(k) = id.strip_prefix("set.") {
        return (true, m.settings.flag(k).unwrap_or(false), String::new());
    }
    match id {
        "git.undo" => {
            let u = w.undo.last();
            (u.is_some(), false, u.map(|u| tf("Undo {}", &[&u.title])).unwrap_or_default())
        }
        "view.sidebar" => (is_open, false, if w.sidebar { t("Hide Sidebar") } else { t("Show Sidebar") }),
        "view.own" => (is_open && matches!(&w.place, Place::History(s) if s.is_whole()), w.own, String::new()),
        "go.changes" => (is_open, w.place == Place::Changes, String::new()),
        "go.history" => (is_open, matches!(&w.place, Place::History(s) if !s.reflog), String::new()),
        "go.reflog" => (is_open, matches!(&w.place, Place::History(s) if s.reflog), String::new()),
        "go.all" => (real > 1, w.at == At::All && real > 1, String::new()),
        "go.next" | "go.prev" => yes(real > 1),
        "go.parent" => yes(w.owner().is_some() && real > 1),
        "go.back" => yes(!w.back.is_empty()),
        "go.forth" => yes(!w.forth.is_empty()),
        "commit.now" | "commit.push" => yes(is_open && w.place == Place::Changes),
        "commit.amend" => (is_open && w.owner().is_some(), w.draft().amend, String::new()),
        "commit.signoff" => (is_open, w.draft().signoff, String::new()),
        "commit.bare" => (is_open, w.draft().bare, String::new()),
        "commit.undo" => yes(r.and_then(|r| r.status.as_ref()).is_some_and(|s| !s.head.is_none())),
        "file.toggle" | "file.discard" => yes(!picked(w).is_empty()),
        "file.stage-all" => yes(is_open && w.listed().iter().any(|(_, e)| e.iter().any(|e| e.unstaged() && e.what != Is::Conflict))),
        "file.unstage-all" => yes(is_open && w.listed().iter().any(|(_, e)| e.iter().any(|e| e.staged()))),
        "file.history" | "file.blame" | "file.open-file" | "file.export" => yes(is_open && one_file(w, "").is_some()),
        "stash.save" => yes(w.shown().iter().any(|r| !r.entries().is_empty())),
        "stash.pop" => yes(r.and_then(|r| r.refs.as_ref()).is_some_and(|r| !r.stashes.is_empty())),
        "log.compare" => yes(!picks.is_empty()),
        i if i.starts_with("log.") => yes(!picks.is_empty()),
        "sub.take" | "sub.pin" => yes(r.is_some_and(|r| r.is_off())),
        "sub.attach" => yes(r.is_some_and(|r| r.kind == Kind::Submodule && r.status.is_some() && r.branch().is_none())),
        "sub.remove" => yes(r.is_some_and(|r| r.kind == Kind::Submodule)),
        "tree.remove" => yes(r.is_some_and(|r| r.kind == Kind::Tree)),
        "sub.get" | "sub.pins" | "sub.newest" | "sub.sync" => yes(w.repos.iter().any(|r| r.kind == Kind::Submodule)),
        "all.fetch" | "all.pull" | "all.push" | "branch.everywhere" => yes(real > 1),
        "branch.rename" | "branch.publish" | "flow.finish" => yes(r.and_then(head).is_some()),
        "page.fold-all" | "page.unfold-all" => yes(w.page.as_ref().is_some_and(|p| !p.files().is_empty())),
        i if ["file.new-window", "file.open", "file.create", "file.clone", "file.close", "palette.known", "palette.commands"].contains(&i) => yes(true),
        i if i.starts_with("edit.") || i.starts_with("shell.") || i.starts_with("set.") || i.starts_with("page.context") => yes(true),
        _ => yes(is_open),
    }
}

/// `3 files`
pub fn count_files(n: usize) -> String {
    tn("{} file|{} files", n)
}
