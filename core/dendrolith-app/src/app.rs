//! What happens when something happens.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crux_core::{App, Command, render::render};
use dendrolith_git::Oid;
use dendrolith_git::find::{Found, Kind};
use dendrolith_git::log::Spec;
use dendrolith_git::refs::Refs;
use dendrolith_git::status::What as Is;

use crate::effects::*;
use crate::jobs::{self, Plan};
use crate::model::*;
use crate::page::{Page, What};
use crate::settings::Settings;
use crate::tr::{self, t, tf, tn};
use crate::{deeds, palette, run};

pub type Cmd = Command<Effect, Event>;

#[derive(Default)]
pub struct Dendrolith;

#[derive(Clone, Debug, Default)]
pub struct Start {
    pub settings: String,
    pub session: String,
    pub open: Vec<PathBuf>,
    pub languages: Vec<String>,
    pub home: PathBuf,
}

/// How something that was done can be taken back.
#[derive(Clone, Debug)]
pub enum Back {
    No,
    /// The heads go back; `--soft` keeps the index, `--keep` moves the files too.
    Heads { how: &'static str, before: Vec<u32> },
    /// Files come back from a tree that was written before, at this step.
    Tree { repo: u32, step: usize, paths: Vec<String> },
    Steps(Vec<Step>),
}

/// What comes after a job.
#[derive(Clone, Debug)]
pub enum After {
    Nothing,
    Committed { plan: Plan, draft: Draft, at: At, push: bool },
    Trash(Vec<String>),
    /// Opens a repository that was just made.
    Open(PathBuf),
    /// Looks for repositories again.
    Find,
    Changes,
    /// Goes on with another command.
    Run(&'static str, String),
    /// Goes on with a command as soon as it is known what is staged.
    Staged(&'static str),
    /// What was fetched is taken into the branches.
    Bring(Vec<u32>),
}

/// Something to do with git, and all that belongs to it.
#[derive(Clone, Debug)]
pub struct Task {
    pub title: String,
    pub repos: Vec<u32>,
    pub steps: Vec<Step>,
    pub say: String,
    pub back: Back,
    pub after: After,
    pub quiet: bool,
    pub apart: bool,
}

impl Task {
    pub fn new(title: String, repo: u32, steps: Vec<Step>) -> Task {
        Task { title, repos: vec![repo], steps, say: String::new(), back: Back::No, after: After::Nothing, quiet: false, apart: false }
    }
    pub fn say(mut self, s: String) -> Task {
        self.say = s;
        self
    }
    pub fn after(mut self, a: After) -> Task {
        self.after = a;
        self
    }
    pub fn back(mut self, b: Back) -> Task {
        self.back = b;
        self
    }
}

pub enum Event {
    Start(Box<Start>),
    Command { window: u32, id: String, arg: String },
    Open { window: u32, path: PathBuf },
    Draft { window: u32, subject: String, body: String },
    /// Rows of the page that are chosen; none when the end is before the start.
    Lines { window: u32, from: usize, to: usize },
    Changed(Vec<PathBuf>),
    Progress { job: u32, text: String },
    Tick,
    Keep,
    // Answers
    Found { window: u32, out: Told },
    Status { repo: u32, out: Told },
    Refs { repo: u32, out: Told },
    Pins { out: Told },
    Log { window: u32, token: u32, out: Told },
    Page { window: u32, token: u32, what: What, repo: u32, dir: PathBuf, file: String, out: Told },
    Files { window: u32, repo: u32, out: Told },
    Did { window: u32, job: u32, task: Box<Task>, out: Did },
    Task { window: u32, task: Box<Task> },
    /// The message of a commit, for a draft that is empty.
    Message { window: u32, repo: u32, out: Told },
    /// Stages all that is shown and goes on with a command.
    StageAnd { window: u32, id: String },
}

pub fn done() -> Cmd {
    Command::done()
}
pub fn both(a: Cmd, b: Cmd) -> Cmd {
    a.and(b)
}
pub fn all(cmds: impl IntoIterator<Item = Cmd>) -> Cmd {
    cmds.into_iter().fold(done(), both)
}
pub fn shell(op: ShellOp) -> Cmd {
    Command::notify_shell(op).into()
}
pub fn toast(window: u32, text: String) -> Cmd {
    shell(ShellOp::Toast { window, text })
}
pub fn ask_git(op: AskOp, on: impl FnOnce(Told) -> Event + Send + 'static) -> Cmd {
    Command::request_from_shell(op).then_send(on)
}
pub fn disk(op: DiskOp) -> Cmd {
    Command::notify_shell(op).into()
}

/// Asks, and goes on with the event for the button; the last one is no.
pub fn ask(window: u32, title: String, text: String, buttons: Vec<String>, danger: Option<u32>, on: impl FnOnce(u32) -> Option<Event> + Send + 'static) -> Cmd {
    Command::new(|ctx| async move {
        if let Answer::Button(n) = ctx.request_from_shell(ShellOp::Ask { window, title, text, buttons, danger }).await
            && let Some(e) = on(n)
        {
            ctx.send_event(e);
        }
    })
}

/// A small form, and what follows from the words in it.
pub fn form(window: u32, title: String, slots: Vec<Slot>, button: String, on: impl FnOnce(Vec<String>) -> Option<Event> + Send + 'static) -> Cmd {
    Command::new(|ctx| async move {
        if let Answer::Words(w) = ctx.request_from_shell(ShellOp::Form { window, title, slots, button }).await
            && let Some(e) = on(w)
        {
            ctx.send_event(e);
        }
    })
}

impl App for Dendrolith {
    type Event = Event;
    type Model = Model;
    type ViewModel = ();
    type Effect = Effect;

    fn view(&self, _: &Model) {}

    fn update(&self, event: Event, m: &mut Model) -> Cmd {
        let out = happen(event, m);
        for w in m.windows.iter_mut().filter(|w| w.items_stamp != w.list_stamp) {
            (w.items, w.items_stamp) = (crate::state::items(w), w.list_stamp);
        }
        out
    }
}

fn happen(event: Event, m: &mut Model) -> Cmd {
    match event {
        Event::Start(s) => start(m, *s),
        Event::Command { window, id, arg } => run::run(m, window, &id, &arg),
        Event::Open { window, path } => open(m, window, path),
        Event::Draft { window, subject, body } => {
            let Some(w) = m.win_mut(window) else { return done() };
            let d = w.draft_mut();
            if d.subject == subject && d.body == body {
                return done();
            }
            (d.subject, d.body) = (subject, body);
            both(keep(m), render())
        }
        Event::Lines { window, from, to } => {
            let Some(w) = m.win_mut(window) else { return done() };
            let new = (to > from).then_some((from, to));
            if w.lines == new {
                return done();
            }
            w.lines = new;
            w.page_stamp += 1;
            render()
        }
        Event::Changed(p) => changed(m, &p),
        Event::Progress { job, text } => {
            if let Some(r) = m.running.iter_mut().find(|r| r.id == job) {
                r.says = text;
            }
            render()
        }
        Event::Tick => tick(m),
        Event::Keep => {
            m.keeping = false;
            disk(DiskOp::Keep { name: "session.json".into(), text: kept(m) })
        }
        Event::Found { window, out } => found(m, window, out),
        Event::Status { repo, out } => status(m, repo, out),
        Event::Refs { repo, out } => refs(m, repo, out),
        Event::Pins { out } => {
            let Told::Pins(p) = out else { return done() };
            for (id, pin, apart) in p {
                for w in &mut m.windows {
                    if let Some(r) = w.repo_mut(id)
                        && (r.pin, r.apart) != (pin, apart)
                    {
                        (r.pin, r.apart) = (pin, apart);
                        w.side_stamp += 1;
                    }
                }
            }
            render()
        }
        Event::Log { window, token, out } => log(m, window, token, out),
        Event::Page { window, token, what, repo, dir, file, out } => page(m, window, token, what, repo, dir, file, out),
        Event::Files { window, repo, out } => {
            if let (Some(w), Told::Files(f)) = (m.win_mut(window), out)
                && let Some(p) = &mut w.palette
            {
                p.files.push((repo, Arc::new(f)));
                palette::refresh(m, window);
            }
            render()
        }
        Event::Task { window, task } => begin(m, window, *task),
        Event::Did { window, job, task, out } => did(m, window, job, *task, out),
        Event::Message { window, repo, out } => {
            let (Some(w), Told::Text(text)) = (m.win_mut(window), out) else { return done() };
            let d = w.drafts.entry(Some(repo)).or_default();
            if d.text().is_empty() {
                let new = Draft::read(&text);
                (d.subject, d.body, d.loaded) = (new.subject.clone(), new.body.clone(), new.text());
                w.draft_stamp += 1;
            }
            render()
        }
        Event::StageAnd { window, id } => {
            let Some(w) = m.win(window) else { return done() };
            let without = w.without.clone();
            let all = w.listed().into_iter().filter(|(r, _)| !without.contains(&r.id)).map(|(r, e)| (r, e.into_iter().filter(|e| e.what != Is::Conflict).collect())).collect();
            let Some(mut j) = run::stage_task(w, true, all) else { return done() };
            j.after = After::Staged(if id == "commit.push" { "commit.push" } else { "commit.now" });
            begin(m, window, j)
        }
    }
}

pub fn trouble(window: u32, title: String, text: String) -> Cmd {
    ask(window, title, text, vec![t("OK")], None, |_| None)
}

// ----- beginning -------------------------------------------------------------------

fn start(m: &mut Model, s: Start) -> Cmd {
    tr::use_first(&s.languages);
    m.settings = Settings::read(&s.settings);
    m.settings_stamp += 1;
    m.home = s.home;
    let k: Kept = serde_json::from_str(&s.session).unwrap_or_default();
    m.known = k.known;
    let mut out = done();
    if s.open.is_empty() {
        for w in k.windows.into_iter().filter(|w| w.root.is_some()) {
            let id = new_window(m, w.frame.clone());
            let win = m.win_mut(id).expect("it was just made");
            win.sidebar = !w.no_sidebar;
            win.own = w.own;
            win.folded = w.folded.into_iter().collect();
            if w.history {
                win.place = Place::History(Spec::default());
            }
            out = both(out, shell(ShellOp::NewWindow { window: id, frame: w.frame }));
            out = both(out, open_in(m, id, w.root.expect("only those"), w.repo));
            // The messages wait until their repositories are there.
            if let Some(win) = m.win_mut(id) {
                win.says = serde_json::to_string(&w.drafts).unwrap_or_default();
            }
        }
    }
    if m.windows.is_empty() {
        let id = new_window(m, String::new());
        out = both(out, shell(ShellOp::NewWindow { window: id, frame: String::new() }));
    }
    for p in s.open {
        out = both(out, open(m, m.front, p));
    }
    all([out, wait_fetch(m), render()])
}

pub fn new_window(m: &mut Model, frame: String) -> u32 {
    let id = m.next();
    m.windows.push(Win { id, frame, sidebar: true, ..Win::default() });
    m.front = id;
    id
}

fn kept(m: &Model) -> String {
    let windows = m
        .windows
        .iter()
        .filter(|w| w.root.is_some())
        .map(|w| KeptWin {
            root: w.root.clone(),
            repo: w.picked().map(|r| r.path.clone()),
            frame: w.frame.clone(),
            no_sidebar: !w.sidebar,
            history: matches!(w.place, Place::History(_)),
            own: w.own,
            folded: {
                let mut f: Vec<String> = w.folded.iter().cloned().collect();
                f.sort();
                f
            },
            drafts: w.drafts.iter().filter(|(_, d)| !d.text().is_empty()).filter_map(|(k, d)| Some((k.map_or(Some(PathBuf::new()), |k| w.repo(k).map(|r| r.path.clone()))?, d.text()))).collect(),
        })
        .collect();
    serde_json::to_string_pretty(&Kept { known: m.known.clone(), windows }).expect("it can be written")
}

/// Writes the session a little later: much changes at once.
pub fn keep(m: &mut Model) -> Cmd {
    if std::mem::replace(&mut m.keeping, true) {
        return done();
    }
    Command::request_from_shell(LaterOp(600)).then_send(|()| Event::Keep)
}

pub fn keep_settings(m: &mut Model) -> Cmd {
    m.settings_stamp += 1;
    both(disk(DiskOp::Keep { name: "settings.json".into(), text: m.settings.write() }), render())
}

fn wait_fetch(m: &Model) -> Cmd {
    let n = if m.settings.fetch == 0 { 1 } else { m.settings.fetch };
    Command::request_from_shell(LaterOp(n as u64 * 60_000)).then_send(|()| Event::Tick)
}

/// Fetches by itself, without a word if it fails.
fn tick(m: &mut Model) -> Cmd {
    let mut out = wait_fetch(m);
    if m.settings.fetch == 0 {
        return out;
    }
    for w in m.windows.iter().map(|w| w.id).collect::<Vec<_>>() {
        let some: Vec<u32> = m.win(w).map(|w| w.repos.iter().filter(|r| r.is_real() && r.busy == 0 && r.refs.as_ref().is_some_and(|f| !f.remotes.is_empty())).map(|r| r.id).collect()).unwrap_or_default();
        if let Some(mut t) = deeds::fetch(m, w, &some) {
            t.quiet = true;
            // Nobody may be there to answer: it fails instead of asking.
            for s in &mut t.steps {
                s.env = [("GIT_ASKPASS", "/usr/bin/false"), ("SSH_ASKPASS", "/usr/bin/false")].map(|(k, v)| (k.to_string(), v.to_string())).into();
            }
            out = both(out, begin(m, w, t));
        }
    }
    out
}

pub fn open(m: &mut Model, window: u32, path: PathBuf) -> Cmd {
    // One that is open is shown where it is. But an empty window was made to
    // have two of them side by side, unless another window is about just this.
    let empty = m.win(window).is_some_and(|w| w.root.is_none());
    if let Some((w, r)) = m.windows.iter().filter(|w| !empty || w.root.as_ref() == Some(&path)).find_map(|w| w.repos.iter().find(|r| r.path == path).map(|r| (w.id, r.id))) {
        m.front = w;
        return all([shell(ShellOp::FocusWindow { window: w }), run::go(m, w, At::One(r), None)]);
    }
    // One that is made inside the open folder is looked for there.
    if let Some(w) = m.win_mut(window)
        && w.root.as_ref().is_some_and(|r| path.starts_with(r) && path != *r)
        && !w.repos.is_empty()
    {
        w.wanted = Some(path);
        return find(m, window);
    }
    let free = m.win(window).filter(|w| w.root.is_none()).map(|w| w.id);
    let (id, new) = match free {
        Some(id) => (id, done()),
        None => {
            let id = new_window(m, String::new());
            (id, shell(ShellOp::NewWindow { window: id, frame: String::new() }))
        }
    };
    let go = open_in(m, id, path.clone(), Some(path));
    all([new, go, render()])
}

fn open_in(m: &mut Model, id: u32, root: PathBuf, wanted: Option<PathBuf>) -> Cmd {
    let Some(w) = m.win_mut(id) else { return done() };
    w.root = Some(root);
    w.wanted = wanted;
    find(m, id)
}

/// Looks for repositories in the window's folder.
pub fn find(m: &mut Model, id: u32) -> Cmd {
    let Some(w) = m.win_mut(id) else { return done() };
    let Some(root) = w.root.clone() else { return done() };
    if !w.finding.go() {
        return done();
    }
    w.side_stamp += 1;
    ask_git(AskOp::Find { root, stop: Arc::default() }, move |out| Event::Found { window: id, out })
}

fn found(m: &mut Model, window: u32, out: Told) -> Cmd {
    let mut last = m.last;
    let home = m.home.clone();
    let Some(w) = m.win_mut(window) else { return done() };
    let again = w.finding.done();
    let list = match out {
        Told::Found(l) if l.iter().any(|f| f.kind != Kind::Folder) => l,
        other => {
            let root = w.root.take().unwrap_or_default();
            let was = !w.repos.is_empty();
            w.repos.clear();
            w.side_stamp += 1;
            let text = if let Told::Failed(e) = other { e } else { root.display().to_string() };
            let make = root.clone();
            let known = m.known.len();
            m.known.retain(|k| k.path != root);
            let c = if m.known.len() != known { keep(m) } else { done() };
            if was {
                // It was there a moment ago: that is told, not asked about.
                return all([c, render(), toast(window, tf("{} isn't there any more", &[&name_of(&root)]))]);
            }
            return all([
                c,
                render(),
                ask(window, t("There is no repository in this folder"), text, vec![t("Create One Here"), t("Cancel")], None, move |n| (n == 0).then(|| Event::Command { window, id: "file.create-at".into(), arg: make.display().to_string() })),
            ]);
        }
    };
    let root = list[0].path.clone();
    let mut old: HashMap<PathBuf, Repo> = w.repos.drain(..).map(|r| (r.path.clone(), r)).collect();
    let mut new: Vec<Repo> = vec![];
    for Found { path, git, kind, parent, inner, url, branch, empty } in list {
        let depth = parent.map_or(0, |p| new[p].depth + 1);
        let parent = parent.map(|p| new[p].id);
        let name = if kind == Kind::Folder || path != home { name_of(&path) } else { "~".into() };
        match old.remove(&path) {
            Some(r) if r.empty == empty => new.push(Repo { git, kind, parent, depth, inner, url, wants: branch, ..r }),
            r => {
                let id = r.map(|r| r.id).unwrap_or_else(|| {
                    last += 1;
                    last
                });
                new.push(Repo {
                    id, path, git, kind, parent, depth, inner, name, url, empty,
                    wants: branch,
                    status: None,
                    refs: None,
                    fresh: HashSet::new(),
                    chips: Arc::default(),
                    pin: None,
                    apart: None,
                    error: String::new(),
                    ask_status: Asked::default(),
                    ask_refs: Asked::default(),
                    busy: 0,
                });
            }
        }
    }
    w.repos = new;
    w.root = Some(root.clone());
    let first = w.wanted.is_some() || w.repos.iter().all(|r| r.status.is_none());
    if let Some(p) = w.wanted.take() {
        // The folder may be one inside a repository.
        w.at = w.repos.iter().filter(|r| r.is_real() && p.starts_with(&r.path)).max_by_key(|r| r.depth).map_or(At::All, |r| At::One(r.id));
    }
    if let At::One(id) = w.at
        && w.repo(id).is_none_or(|r| !r.is_real())
    {
        w.at = At::All;
    }
    // Only one: there is no "all".
    let real: Vec<u32> = w.repos.iter().filter(|r| r.is_real()).map(|r| r.id).collect();
    if let (At::All, [one]) = (w.at, &real[..]) {
        w.at = At::One(*one);
    }
    if !w.says.is_empty() {
        let drafts: Vec<(PathBuf, String)> = serde_json::from_str(&std::mem::take(&mut w.says)).unwrap_or_default();
        for (p, text) in drafts {
            let owner = w.repos.iter().find(|r| r.path == p).map(|r| r.id);
            if owner.is_some() || p.as_os_str().is_empty() {
                w.drafts.insert(owner, Draft::read(&text));
            }
        }
        w.draft_stamp += 1;
    }
    w.side_stamp += 1;
    w.list_stamp += 1;
    m.last = last;
    if first {
        m.known.retain(|k| k.path != root);
        m.known.insert(0, Known { path: root, time: m.time });
        m.known.truncate(200);
    }
    // The one that is looked at comes first.
    let at = m.win(window).map(|w| w.at);
    let mut order = real;
    order.sort_by_key(|id| At::One(*id) != at.unwrap_or_default());
    let mut out = watch(m);
    for id in order {
        out = all([out, ask_status(m, id), ask_refs(m, id)]);
    }
    if again {
        out = both(out, find(m, window));
    }
    if first {
        out = all([out, run::show(m, window), keep(m)]);
    }
    both(out, render())
}

pub fn watch(m: &Model) -> Cmd {
    let mut dirs: Vec<PathBuf> = m.windows.iter().filter_map(|w| w.root.clone()).collect();
    // The folder of git may lie elsewhere: that of another working copy.
    for r in m.windows.iter().flat_map(|w| &w.repos).filter(|r| r.is_real()) {
        if !dirs.iter().any(|d| r.git.starts_with(d)) {
            dirs.push(r.git.clone());
        }
    }
    let repos = m.windows.iter().flat_map(|w| &w.repos).filter(|r| r.is_real()).map(|r| r.path.clone()).collect();
    disk(DiskOp::Watch { dirs, repos })
}

// ----- asking and being told -------------------------------------------------------

fn repo_mut(m: &mut Model, id: u32) -> Option<&mut Repo> {
    m.windows.iter_mut().find_map(|w| w.repo_mut(id))
}

pub fn ask_status(m: &mut Model, id: u32) -> Cmd {
    let Some(r) = repo_mut(m, id).filter(|r| r.is_real()) else { return done() };
    if !r.ask_status.go() {
        return done();
    }
    let op = AskOp::Status { dir: r.path.clone(), git: r.git.clone(), first: r.status.is_none() };
    ask_git(op, move |out| Event::Status { repo: id, out })
}

pub fn ask_refs(m: &mut Model, id: u32) -> Cmd {
    let Some(r) = repo_mut(m, id).filter(|r| r.is_real()) else { return done() };
    if !r.ask_refs.go() {
        return done();
    }
    ask_git(AskOp::Refs { dir: r.path.clone() }, move |out| Event::Refs { repo: id, out })
}

fn ask_pins(m: &Model, parent: u32) -> Cmd {
    let Some(w) = m.window_of(parent).and_then(|w| m.win(w)) else { return done() };
    let Some(p) = w.repo(parent).filter(|p| p.is_real()) else { return done() };
    let subs: Vec<_> = w.repos.iter().filter(|r| r.parent == Some(parent) && r.kind == Kind::Submodule && r.is_real()).map(|r| (r.id, r.inner.clone(), r.path.clone())).collect();
    if subs.is_empty() {
        return done();
    }
    ask_git(AskOp::Pins { dir: p.path.clone(), subs }, |out| Event::Pins { out })
}

/// Asks again for all that may be another after something was done.
pub fn refresh(m: &mut Model, id: u32) -> Cmd {
    let up = m.window_of(id).and_then(|w| m.win(w)).and_then(|w| w.repo(id)).and_then(|r| r.parent);
    let mut out = both(ask_status(m, id), ask_refs(m, id));
    if let Some(p) = up {
        out = both(out, ask_status(m, p));
    }
    out
}

fn status(m: &mut Model, id: u32, out: Told) -> Cmd {
    let Some(window) = m.window_of(id) else { return done() };
    let w = m.win_mut(window).expect("it was just found");
    let r = w.repo_mut(id).expect("it was just found");
    let again = r.ask_status.done();
    let (mut moved, mut other, mut first) = (false, false, false);
    match out {
        Told::Status(mut s, fresh, _) => {
            // Conflicts first, then by name: new files among the others.
            s.entries.sort_by(|a, b| (a.what != Is::Conflict, &a.path).cmp(&(b.what != Is::Conflict, &b.path)));
            let old = r.status.as_deref();
            first = old.is_none();
            moved = old.is_none_or(|o| o.head != s.head);
            other = old != Some(&*s) || !r.error.is_empty();
            r.error.clear();
            r.fresh = fresh.into_iter().collect();
            r.status = Some(Arc::new(*s));
        }
        Told::Failed(e) => {
            other = r.error != e;
            r.error = e;
        }
        _ => {}
    }
    let parent = r.parent.filter(|_| r.kind == Kind::Submodule && moved);
    let shown = w.at == At::All || w.at == At::One(id);
    let mut out = done();
    if other {
        w.side_stamp += 1;
        w.list_stamp += 1;
        let gone: Vec<FileId> = w.files.iter().filter(|f| f.repo == id && w.entry(f).is_none()).cloned().collect();
        w.files.retain(|f| !gone.contains(f));
    }
    if shown && w.place == Place::Changes {
        // What a file holds may be another while git says the same of it.
        if w.files.is_empty() {
            out = both(out, run::first_file(m, window));
        } else if m.win(window).is_some_and(|w| w.files.iter().any(|f| f.repo == id)) {
            out = both(out, run::show_page(m, window));
        }
    }
    if first || other {
        out = both(out, ask_pins(m, id));
    }
    if let Some(p) = parent {
        out = both(out, ask_pins(m, p));
    }
    if again {
        out = both(out, ask_status(m, id));
    } else if let Some(w) = m.win_mut(window)
        && let Some((then, wait)) = &mut w.then
    {
        wait.remove(&id);
        if wait.is_empty() {
            let then = *then;
            w.then = None;
            out = both(out, run::run(m, window, then, ""));
        }
    }
    both(out, render())
}

fn chips(r: &Refs, detached: Option<Oid>) -> HashMap<Oid, Vec<Chip>> {
    let mut out: HashMap<Oid, Vec<Chip>> = HashMap::new();
    let mut put = |o: Oid, name: &str, kind| out.entry(o).or_default().push(Chip { name: name.into(), kind });
    if let Some(o) = detached {
        put(o, "HEAD", "head");
    }
    for b in r.branches.iter().filter(|b| b.head) {
        put(b.oid, &b.name, "head");
    }
    for b in r.branches.iter().filter(|b| !b.head) {
        put(b.oid, &b.name, "branch");
    }
    for x in &r.remotes {
        for b in &x.branches {
            put(b.oid, &format!("{}/{}", x.name, b.name), "remote");
        }
    }
    for x in &r.tags {
        put(x.oid, &x.name, "tag");
    }
    out
}

fn refs(m: &mut Model, id: u32, out: Told) -> Cmd {
    let Some(window) = m.window_of(id) else { return done() };
    let w = m.win_mut(window).expect("it was just found");
    let r = w.repo_mut(id).expect("it was just found");
    let again = r.ask_refs.done();
    let mut out_ = done();
    if let Told::Refs(new) = out
        && r.refs.as_deref() != Some(&*new)
    {
        let detached = if new.head().is_none() { r.status.as_ref().map(|s| s.head).filter(|h| !h.is_none()) } else { None };
        r.chips = Arc::new(chips(&new, detached));
        let was = r.refs.replace(Arc::new(*new)).is_some();
        w.side_stamp += 1;
        w.list_stamp += 1;
        if was && matches!(&w.place, Place::History(_)) && (w.at == At::All || w.at == At::One(id)) {
            out_ = run::ask_log(m, window);
        } else if matches!(w.place, Place::Stash(o) if w.at == At::One(id) && !crate::state::stashes(w).iter().any(|x| x.oid == o)) {
            out_ = run::go_changes(m, window);
        }
    }
    if again {
        out_ = both(out_, ask_refs(m, id));
    }
    both(out_, render())
}

fn log(m: &mut Model, window: u32, token: u32, out: Told) -> Cmd {
    let Some(w) = m.win_mut(window) else { return done() };
    let h = &mut w.history;
    if h.token != token {
        return done();
    }
    let new = match out {
        Told::Log(l) => l,
        Told::Failed(e) => {
            (h.loading, h.error) = (false, e);
            h.log = None;
            w.list_stamp += 1;
            return render();
        }
        _ => return done(),
    };
    // The first rows may come after all of them.
    if !new.whole && h.log.as_ref().is_some_and(|l| l.whole) && !h.loading {
        return done();
    }
    h.loading = !new.whole;
    h.error.clear();
    // The same commits stay picked wherever they are now.
    let picked: Vec<Oid> = h.log.as_ref().map(|l| h.picked.iter().filter_map(|i| l.oids.get(*i as usize).copied()).collect()).unwrap_or_default();
    let same = !picked.is_empty() && picked.iter().zip(&h.picked).all(|(o, i)| new.oids.get(*i as usize) == Some(o));
    if !same {
        h.picked = picked.iter().filter_map(|o| new.find(*o)).map(|i| i as u32).collect();
    }
    h.log = Some(new);
    h.search();
    w.list_stamp += 1;
    let mut go = done();
    if let Some(s) = w.history.seek {
        let l = w.history.log.as_ref().expect("it was just set");
        // In place of a commit that came with a merge, the first one after it:
        // that merge, or not far from it.
        let near = || s.near.filter(|_| l.whole).and_then(|t| l.times.iter().rposition(|x| *x >= t));
        match l.find(s.oid).or_else(near) {
            Some(i) => {
                (w.history.picked, w.history.anchor, w.history.seek) = (vec![i as u32], i as u32, None);
                w.show_stamp += 1;
                go = run::show_page(m, window);
                return both(go, render());
            }
            // It came with a merge.
            None if l.whole && l.own && s.near.is_none() => {
                w.own = false;
                return all([run::ask_log(m, window), keep(m), render()]);
            }
            None if l.whole => w.history.seek = None,
            None => return render(),
        }
    }
    if w.history.picked.is_empty() && !w.history.is_empty() {
        w.history.picked = w.history.at(0).map(|i| i as u32).into_iter().collect();
        w.history.anchor = w.history.picked.first().copied().unwrap_or(0);
        go = run::show_page(m, window);
    }
    both(go, render())
}

fn page(m: &mut Model, window: u32, token: u32, what: What, repo: u32, dir: PathBuf, file: String, out: Told) -> Cmd {
    let tab = m.settings.tab;
    let Some(w) = m.win_mut(window) else { return done() };
    if w.page_token != token {
        return done();
    }
    w.page_error.clear();
    let new = match out {
        Told::Local(p) => Page::local(p, &w.closed, tab),
        Told::Commit(c, d) => Page::commit(what, repo, dir, (what != What::Compare).then_some(*c), d, &w.closed, tab),
        Told::Blame(b) => Page::blame(repo, dir, file, b, tab),
        Told::Failed(e) => {
            w.page = None;
            w.page_error = e;
            w.page_stamp += 1;
            return render();
        }
        _ => return done(),
    };
    // Rows that are chosen stay so while nothing changed under them.
    if w.lines.is_some_and(|(a, b)| w.page.as_ref().is_none_or(|p| b > new.rows.len() || p.text(a..b) != new.text(a..b))) {
        w.lines = None;
    }
    w.page = Some(Arc::new(new));
    w.page_stamp += 1;
    render()
}

/// Something in the folders is another. Git's own folder tells of more than
/// the files do.
fn changed(m: &mut Model, paths: &[PathBuf]) -> Cmd {
    let (mut files, mut heads, mut look): (HashSet<u32>, HashSet<u32>, HashSet<u32>) = Default::default();
    for w in &m.windows {
        for p in paths {
            let near = |f: fn(&Repo) -> &Path| w.repos.iter().filter(|r| r.is_real() && p.starts_with(f(r))).max_by_key(|r| f(r).as_os_str().len());
            if let Some(r) = near(|r| &r.git) {
                let rest = p.strip_prefix(&r.git).unwrap_or(p);
                files.insert(r.id);
                if rest != Path::new("index") {
                    heads.insert(r.id);
                }
                // Another working copy shares the branches.
                if rest.starts_with("refs") || rest.ends_with("packed-refs") {
                    heads.extend(w.repos.iter().filter(|o| o.kind == Kind::Tree && o.git.starts_with(&r.git)).map(|o| o.id));
                }
            } else if let Some(r) = near(|r| &r.path) {
                files.insert(r.id);
                if p.ends_with(".gitmodules") {
                    look.insert(w.id);
                }
            }
            if p.ends_with(".git") && !w.repos.iter().any(|r| r.is_real() && r.path.join(".git") == *p) {
                look.insert(w.id);
            }
        }
    }
    let mut out = done();
    for id in files {
        out = both(out, ask_status(m, id));
    }
    for id in heads {
        out = both(out, ask_refs(m, id));
    }
    for w in look {
        out = both(out, find(m, w));
    }
    out
}

// ----- doing -----------------------------------------------------------------------

pub fn begin(m: &mut Model, window: u32, mut task: Task) -> Cmd {
    if task.steps.is_empty() {
        return done();
    }
    let id = m.next();
    let stop: Arc<std::sync::atomic::AtomicBool> = Arc::default();
    m.running.push(Running { id, window, title: task.title.clone(), says: String::new(), stop: stop.clone(), quiet: task.quiet, repos: task.repos.clone() });
    if let Some(w) = m.win_mut(window) {
        for r in &task.repos {
            if let Some(r) = w.repo_mut(*r) {
                r.busy += 1;
            }
        }
        // Where the heads are before and after it: git is asked, since what is
        // known here may be old by now.
        if let Back::Heads { before, .. } = &task.back {
            let ask: Vec<Step> = before.iter().filter_map(|r| w.repo(*r)).map(|r| Step::new(&r.path, ["rev-parse", "HEAD"])).collect();
            task.steps.splice(0..0, ask.clone());
            task.steps.extend(ask);
        }
    }
    let job = Job { id, steps: task.steps.clone(), stop, apart: task.apart };
    let task = Box::new(task);
    both(Command::request_from_shell(job).then_send(move |out| Event::Did { window, job: id, task, out }), render())
}

fn did(m: &mut Model, window: u32, job: u32, task: Task, out: Did) -> Cmd {
    m.running.retain(|r| r.id != job);
    if let Some(w) = m.win_mut(window) {
        for r in &task.repos {
            if let Some(r) = w.repo_mut(*r) {
                r.busy = r.busy.saturating_sub(1);
            }
        }
    }
    let mut go = done();
    for r in &task.repos {
        go = both(go, refresh(m, *r));
    }
    go = both(go, render());
    if let (After::Bring(repos), false) = (&task.after, out.stopped) {
        // Where fetching failed there is nothing new; the others go on.
        let bad: HashSet<&PathBuf> = out.bad.iter().map(|i| &task.steps[*i].dir).collect();
        let good: Vec<u32> = repos.iter().copied().filter(|r| m.win(window).and_then(|w| w.repo(*r)).is_some_and(|r| !bad.contains(&r.path))).collect();
        if repos.len() > 1 || out.ok {
            let says = if bad.is_empty() { done() } else { toast(window, tn("{} repository couldn't be fetched|{} repositories couldn't be fetched", bad.len())) };
            return all([go, says, deeds::bring(m, window, &good)]);
        }
    }
    if !out.ok {
        if task.quiet || out.stopped {
            return go;
        }
        // Some may have been done before one failed: a commit in the deepest one stays.
        if let After::Committed { plan, draft, at, .. } = &task.after {
            remember_commits(m, window, plan, draft, *at, &out);
        }
        let low = out.error.to_lowercase();
        if low.contains("conflict") || low.contains("could not apply") {
            let under = run::go_changes(m, window);
            return all([go, under, toast(window, t("There are conflicts to settle"))]);
        }
        // All was done but the last: the changes that were put aside are others here.
        if task.steps.get(out.at).is_some_and(|s| s.args.starts_with(&["stash".into(), "pop".into()])) && task.steps.len() > 1 {
            let under = run::go_changes(m, window);
            return all([go, under, toast(window, t("The changes don't fit here. They are kept as a stash too."))]);
        }
        let title = tf("“{}” didn't work", &[&task.title]);
        if low.contains("[rejected]") || low.contains("non-fast-forward") {
            let repos = task.repos.clone();
            let ids = repos.iter().map(|r| r.to_string()).collect::<Vec<_>>().join(" ");
            return both(go, ask(window, title, t("The remote has commits that aren't here yet."), vec![t("Pull and Push"), t("Cancel")], None, move |n| (n == 0).then_some(Event::Command { window, id: "repo.sync".into(), arg: ids })));
        }
        if low.contains("would be overwritten by") && task.steps[out.at].args.first().is_some_and(|a| a == "checkout") {
            let (step, repo) = (task.steps[out.at].clone(), task.repos[0]);
            let mut again = Task::new(task.title.clone(), repo, vec![jobs::put_aside(&step.dir, ["stash", "push", "-q", "-u"].map(String::from).into()), step.clone(), Step::new(&step.dir, ["stash", "pop", "-q"])]);
            again.after = task.after.clone();
            return both(go, ask(window, title, t("Files with changes are different there. The changes can be put aside and brought back after it."), vec![t("Bring Them Along"), t("Cancel")], None, move |n| (n == 0).then(|| Event::Task { window, task: Box::new(again) })));
        }
        let text = if out.error.is_empty() && task.steps.get(out.at).is_some_and(|s| s.args.first().is_some_and(|a| a == "merge-base")) { t("The branch has commits that aren't here. Merge or rebase first.") } else { out.error };
        return both(go, trouble(window, title, text));
    }
    let took = match &task.back {
        Back::No => None,
        Back::Steps(s) => Some(s.clone()),
        Back::Tree { repo, step, paths } => m.win(window).and_then(|w| w.repo(*repo)).map(|r| {
            let tree = String::from_utf8_lossy(&out.outs[*step]).trim().to_string();
            vec![Step::new(&r.path, ["restore", &format!("--source={tree}"), "--worktree"]).paths(paths.iter().map(|p| p.as_str()))]
        }),
        Back::Heads { how, before } => {
            let n = out.outs.len() - before.len();
            let mut steps = vec![];
            for (i, r) in before.iter().enumerate() {
                let at = |i: usize| Oid::read(out.outs[i].trim_ascii());
                if let (Some(then), Some(now), Some(r)) = (at(i), at(n + i), m.win(window).and_then(|w| w.repo(*r)))
                    && now != then
                {
                    steps.extend(jobs::back_to(r, now, then, how));
                }
            }
            (!steps.is_empty()).then_some(steps)
        }
    };
    if let (Some(steps), Some(w)) = (took, m.win_mut(window)) {
        w.undo(Undo { title: task.title.clone(), repos: task.repos.clone(), steps, draft: None });
    }
    if !task.say.is_empty() {
        go = both(go, toast(window, task.say.clone()));
    }
    let more = match task.after {
        After::Nothing => done(),
        After::Changes => run::go_changes(m, window),
        After::Find => find(m, window),
        After::Trash(paths) => shell(ShellOp::Trash { paths }),
        After::Open(p) => open(m, window, p),
        After::Run(id, arg) => run::run(m, window, id, &arg),
        After::Staged(id) => {
            // Git was just asked; the command waits for the answers.
            if let Some(w) = m.win_mut(window) {
                w.then = Some((id, task.repos.iter().copied().collect()));
            }
            done()
        }
        After::Bring(repos) => deeds::bring(m, window, &repos),
        After::Committed { plan, draft, at, push } => {
            remember_commits(m, window, &plan, &draft, at, &out);
            let repos: Vec<u32> = plan.parts.iter().map(|p| p.repo).collect();
            if let Some(w) = m.win_mut(window) {
                let owner = match at {
                    At::All => None,
                    At::One(id) => Some(id),
                };
                // Unless something else was written meanwhile.
                if w.drafts.get(&owner).is_some_and(|d| d.text() == draft.text()) {
                    w.drafts.remove(&owner);
                    w.draft_stamp += 1;
                }
                w.list_stamp += 1;
            }
            let say = if repos.len() > 1 { toast(window, tn("Committed in {} repository|Committed in {} repositories", repos.len())) } else { done() };
            // Pushing asks git itself what is ahead: what is known here is from before.
            let push = if push { deeds::push(m, window, &repos, true) } else { done() };
            all([say, push, keep(m)])
        }
    };
    both(go, more)
}

/// A commit is taken back by moving the branch; what was in it is staged again.
fn remember_commits(m: &mut Model, window: u32, plan: &Plan, draft: &Draft, at: At, out: &Did) {
    let Some(w) = m.win_mut(window) else { return };
    let (mut steps, mut repos, mut i) = (vec![], vec![], 0);
    for p in &plan.parts {
        let at = |i: usize| out.outs.get(i).and_then(|b| Oid::read(b.trim_ascii()));
        let then = at(i).unwrap_or(Oid::NONE);
        i += !p.takes.is_empty() as usize + 2;
        let now = at(i);
        i += 1;
        let (Some(now), Some(r)) = (now, w.repo(p.repo)) else { break };
        repos.push(p.repo);
        let mut one = if then.is_none() {
            let mut check = Step::new(&r.path, ["rev-parse", "HEAD"]);
            check.expects = Some(now.to_string());
            vec![check, Step::new(&r.path, ["update-ref", "-d", "HEAD"])]
        } else {
            jobs::back_to(r, now, then, "--soft")
        };
        // The last one goes first.
        one.extend(std::mem::take(&mut steps));
        steps = one;
    }
    if !steps.is_empty() {
        w.undo(Undo { title: t("Commit"), repos, steps, draft: Some((at, draft.clone())) });
    }
}

/// How many files a repository has to commit or to look at.
pub fn count(w: &Win, r: &Repo) -> usize {
    r.entries().iter().filter(|e| !w.is_nested(r, e)).count()
}
