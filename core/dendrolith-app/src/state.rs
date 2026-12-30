//! What a window shows. Small things are made anew after each event; long
//! lists are asked for by their rows when a stamp says that they are others.

use dendrolith_git::find::Kind;
use dendrolith_git::graph::Way;
use dendrolith_git::refs::Stash;
use dendrolith_git::status::{Under, What as Is};

use crate::jobs;
use crate::model::*;
use crate::page::{RowView, What};
use crate::palette;
use crate::run::{count_files, fold_key, repo_of};
use crate::tr::{t, tf, tn};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ButtonState {
    pub title: String,
    pub id: String,
    pub arg: String,
    pub main: bool,
}

/// Something about the place that one should know, and what can be done.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notice {
    /// under, conflict, pin, loose
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub buttons: Vec<ButtonState>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DraftState {
    pub stamp: u64,
    pub subject: String,
    pub body: String,
    pub amend: bool,
    pub signoff: bool,
    pub bare: bool,
    /// What stands in the empty field.
    pub hint: String,
    /// On the button.
    pub button: String,
    pub ready: bool,
    /// Repositories the commit goes to, the first one first.
    pub goes: Vec<GoesTo>,
    pub can_amend: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GoesTo {
    pub repo: u32,
    pub name: String,
    pub color: u32,
    /// Only pointers to submodules are committed.
    pub pointer: bool,
    pub branch: String,
}

/// The head of the page when it shows a commit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageHead {
    /// commit, compare, stash, blame; empty for the working copy.
    pub kind: String,
    pub title: String,
    pub body: String,
    pub author: String,
    pub mail: String,
    pub time: i64,
    /// Who committed it, if somebody else.
    pub committer: String,
    pub oid: String,
    pub parents: Vec<String>,
    pub repo: u32,
    pub chips: Vec<ChipView>,
    pub files: u32,
    pub added: u32,
    pub gone: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageState {
    pub stamp: u64,
    pub there: bool,
    pub error: String,
    pub height: f64,
    pub rows: u32,
    pub widest: u32,
    pub digits: u32,
    pub local: bool,
    /// Rows that are chosen; none when they are the same.
    pub from: u32,
    pub to: u32,
    pub head: PageHead,
    /// Where its files begin: for steps from one to the next.
    pub token: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PaletteState {
    pub mode: String,
    pub hint: String,
    pub query: String,
    pub picked: u32,
    pub rows: Vec<PaletteRow>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WindowState {
    pub id: u32,
    pub title: String,
    pub detail: String,
    /// welcome, changes, history, stash
    pub place: String,
    pub sidebar: bool,
    pub finding: bool,
    pub all: bool,

    pub branch: String,
    pub ahead: u32,
    pub behind: u32,
    pub remote: bool,
    pub stashes: u32,
    pub changes: u32,

    /// The last thing under way.
    pub job: u32,
    pub job_title: String,
    pub job_says: String,

    pub notice: Notice,
    pub draft: DraftState,
    pub filter: String,
    pub query: String,
    /// For an empty list.
    pub empty: String,
    pub loading: bool,
    /// What the history is of, when it isn't of everything.
    pub of: String,
    /// Whether it can be of one branch's own commits only, and whether it is.
    pub can_own: bool,
    pub own: bool,
    /// The rows that are there now have one line beside them.
    pub straight: bool,

    pub side_stamp: u64,
    pub list_stamp: u64,
    pub list_len: u32,
    pub show_stamp: u64,
    /// The row to be on the screen.
    pub show_row: i64,
    pub page: PageState,
    pub palette: Option<PaletteState>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SideRow {
    /// repo, all, place, section, folder, branch, remote, remote-branch, tag, stash
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub tip: String,
    /// Name of a symbol.
    pub icon: String,
    pub depth: u32,
    pub picked: bool,
    /// 0 nothing to fold, 1 open, 2 folded
    pub fold: u32,
    pub fold_key: String,
    pub count: u32,
    pub ahead: u32,
    pub behind: u32,
    /// Commits here and at the pin of a submodule.
    pub over: u32,
    pub under: u32,
    pub color: u32,
    pub dim: bool,
    pub strong: bool,
    pub warn: bool,
    pub busy: bool,
    pub id: String,
    pub arg: String,
    /// For the other button and for two clicks.
    pub menu: String,
    pub twice: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Side {
    pub repos: Vec<SideRow>,
    pub places: Vec<SideRow>,
}

/// A row of the list of files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Head(u32),
    File { repo: u32, at: u32 },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileRow {
    /// It is the name of a repository above its files.
    pub head: bool,
    pub repo: u32,
    pub path: String,
    pub name: String,
    pub dir: String,
    pub from: String,
    pub letter: String,
    /// 0 off, 1 on, 2 in part
    pub check: u32,
    pub picked: bool,
    pub count: u32,
    pub color: u32,
    pub without: bool,
    pub sub: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SegView {
    /// 0 past, 1 into, 2 out
    pub way: u8,
    pub lane: u8,
    pub color: u8,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChipView {
    pub name: String,
    pub kind: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LogRow {
    pub oid: String,
    pub subject: String,
    pub author: String,
    pub mail: String,
    pub time: i64,
    pub lane: u8,
    pub color: u8,
    pub segs: Vec<SegView>,
    pub chips: Vec<ChipView>,
    pub picked: bool,
    pub merge: bool,
    /// It isn't at a remote yet.
    pub fresh: bool,
    pub head: bool,
    /// In a history of several.
    pub repo: String,
    pub repo_color: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct KnownRow {
    pub path: String,
    pub name: String,
    pub dir: String,
}

/// Each repository of a window has a colour of its own.
pub fn color(w: &Win, id: u32) -> u32 {
    w.repos.iter().filter(|r| r.kind != Kind::Folder).position(|r| r.id == id).unwrap_or(0) as u32
}

pub fn items(w: &Win) -> Vec<Item> {
    let mut out = vec![];
    if w.place != Place::Changes {
        return out;
    }
    let heads = w.at == At::All;
    for r in w.shown() {
        let low = w.filter.to_lowercase();
        let from = out.len();
        for (i, e) in r.entries().iter().enumerate() {
            if !w.is_nested(r, e) && (low.is_empty() || e.path.to_lowercase().contains(&low)) {
                out.push(Item::File { repo: r.id, at: i as u32 });
            }
        }
        if heads && out.len() > from {
            out.insert(from, Item::Head(r.id));
        }
    }
    out
}

pub fn known(m: &Model) -> Vec<KnownRow> {
    m.known.iter().map(|k| KnownRow { path: k.path.display().to_string(), name: name_of(&k.path), dir: k.path.parent().map(|p| m.tilde(p)).unwrap_or_default() }).collect()
}

fn notice(w: &Win, r: &Repo) -> Notice {
    let id = r.id.to_string();
    let button = |title: &str, what: &str, main| ButtonState { title: t(title), id: what.into(), arg: id.clone(), main };
    let Some(s) = &r.status else { return Notice::default() };
    if let Some(u) = &s.under {
        let n = s.conflicts();
        let title = match u {
            Under::Merge => t("A merge is under way"),
            Under::Rebase { done, of } if *of > 0 => tf("A rebase is under way: {} of {}", &[&done.to_string(), &of.to_string()]),
            Under::Rebase { .. } => t("A rebase is under way"),
            Under::Pick => t("A cherry-pick is under way"),
            Under::Revert => t("A revert is under way"),
            Under::Mail => t("Patches are being applied"),
            Under::Bisect => t("A bisect is under way"),
        };
        let mut buttons = vec![];
        if *u != Under::Bisect && *u != Under::Merge {
            buttons.push(button("Continue", "under.continue", n == 0));
            buttons.push(button("Skip", "under.skip", false));
        }
        buttons.push(button("Abort", "under.abort", false));
        let detail = if n > 0 { tn("{} conflict to settle|{} conflicts to settle", n) } else if *u == Under::Merge { t("Everything is settled: commit to finish it") } else { t("Everything is settled") };
        return Notice { kind: if n > 0 { "conflict" } else { "under" }.into(), title, detail, buttons };
    }
    if r.kind != Kind::Submodule {
        return Notice::default();
    }
    let up = r.parent.and_then(|p| w.repo(p)).map(|p| p.name.clone()).unwrap_or_default();
    if r.is_off() {
        let (here, there) = r.apart.unwrap_or_default();
        let detail = match (here, there) {
            (a, 0) => tn("{} commit more than @ wants|{} commits more than @ wants", a as usize),
            (0, b) => tn("{} commit behind what @ wants|{} commits behind what @ wants", b as usize),
            (a, b) => tf("{} more and {} fewer commits than {} wants", &[&a.to_string(), &b.to_string(), &up]),
        }
        .replace('@', &up);
        let mut buttons = vec![button("Take into Parent", "sub.take", false), button("Go Back to the Pin", "sub.pin", false)];
        if s.branch.is_none() {
            buttons.insert(0, button("Get onto a Branch", "sub.attach", false));
        }
        return Notice { kind: "pin".into(), title: t("Not at its pin"), detail, buttons };
    }
    if s.branch.is_none() {
        let name = jobs::attach(r).map(|a| a.0);
        let buttons = name.iter().map(|n| ButtonState { title: tf("Switch to {}", &[n]), id: "sub.attach".into(), arg: id.clone(), main: false }).collect();
        return Notice { kind: "loose".into(), title: t("On no branch"), detail: tf("It stands where {} wants it", &[&up]), buttons };
    }
    Notice::default()
}

fn draft(m: &Model, w: &Win) -> DraftState {
    let d = w.draft();
    let plan = jobs::plan(w, m.settings.pointers);
    let goes: Vec<GoesTo> = plan
        .parts
        .iter()
        .filter_map(|p| {
            let r = w.repo(p.repo)?;
            Some(GoesTo { repo: r.id, name: r.name.clone(), color: color(w, r.id), pointer: !p.own, branch: r.branch().unwrap_or("").into() })
        })
        .collect();
    // With nothing staged it asks whether all of it is meant.
    let stuck = w.owner().is_some() && w.shown().iter().filter_map(|r| r.status.as_ref()).any(|s| s.conflicts() > 0);
    let whole = goes.is_empty() && !d.amend && !stuck && w.shown().iter().any(|r| !w.without.contains(&r.id) && crate::app::count(w, r) > 0);
    let button = match &goes[..] {
        _ if d.amend => t("Change Commit"),
        _ if whole => t("Commit All…"),
        [one] if !one.branch.is_empty() => tf("Commit to {}", &[&one.branch]),
        [] | [_] => t("Commit"),
        more => tn("Commit in {} Repository|Commit in {} Repositories", more.len()),
    };
    let merging = w.picked().and_then(|r| r.status.as_ref()).filter(|s| s.under.is_some()).and_then(|s| s.message.lines().next().map(|l| l.to_string()));
    let ready = (whole || !goes.is_empty()) && (!d.subject.trim().is_empty() || merging.is_some());
    DraftState {
        stamp: w.draft_stamp,
        subject: d.subject,
        body: d.body,
        amend: d.amend,
        signoff: d.signoff,
        bare: d.bare,
        hint: merging.unwrap_or_else(|| t("Message")),
        button,
        ready,
        goes,
        can_amend: w.owner().is_some(),
    }
}

fn head(w: &Win) -> PageHead {
    let Some(p) = &w.page else { return PageHead::default() };
    let kind = match p.what {
        What::Local => return PageHead::default(),
        What::Commit => "commit",
        What::Compare => "compare",
        What::Stash => "stash",
        What::Blame => "blame",
    };
    let repo = p.repo(0).map(|r| r.0).or(w.owner()).unwrap_or(0);
    let files = p.files();
    let mut h = PageHead {
        kind: kind.into(),
        repo,
        files: files.len() as u32,
        added: files.iter().map(|f| f.1.added).sum(),
        gone: files.iter().map(|f| f.1.gone).sum(),
        ..PageHead::default()
    };
    if let Some(c) = &p.commit {
        (h.title, h.body, h.author, h.mail, h.time) = (c.subject.clone(), c.body.clone(), c.author.clone(), c.mail.clone(), c.time);
        h.oid = c.oid.to_string();
        if (&c.committer, &c.commit_mail) != (&c.author, &c.mail) && c.committer != "GitHub" {
            h.committer = c.committer.clone();
        }
        h.parents = c.parents.iter().map(|o| o.to_string()).collect();
        h.chips = w.repo(repo).and_then(|r| r.chips.get(&c.oid)).map(|c| chips(c)).unwrap_or_default();
    }
    match p.what {
        What::Compare => {
            let all = crate::run::commits(w);
            h.title = match &all[..] {
                [new, old] => tf("From {} to {}", &[&old.1.short(), &new.1.short()]),
                _ => String::new(),
            };
        }
        What::Blame => h.title = p.path(0).unwrap_or("").into(),
        _ => {}
    }
    h
}

fn chips(all: &[Chip]) -> Vec<ChipView> {
    all.iter().map(|c| ChipView { name: c.name.clone(), kind: c.kind.into() }).collect()
}

pub fn window(m: &Model, id: u32) -> Option<WindowState> {
    let w = m.win(id)?;
    let mut s = WindowState { id, sidebar: w.sidebar, finding: w.finding.now && w.repos.is_empty(), all: w.at == At::All, side_stamp: w.side_stamp, list_stamp: w.list_stamp, show_stamp: w.show_stamp, show_row: -1, ..WindowState::default() };
    s.palette = w.palette.as_ref().map(|p| PaletteState { mode: p.mode.clone(), hint: palette::hint(&p.mode), query: p.query.clone(), picked: p.picked as u32, rows: p.rows.clone() });
    if let Some(j) = m.running.iter().rev().find(|r| r.window == id && !r.quiet) {
        (s.job, s.job_title, s.job_says) = (j.id, j.title.clone(), j.says.clone());
    }
    let Some(root) = &w.root else {
        (s.place, s.title) = ("welcome".into(), "Dendrolith".into());
        return Some(s);
    };
    let shown = w.shown();
    match w.picked() {
        Some(r) => {
            s.title = r.name.clone();
            s.branch = r.branch().map(|b| b.to_string()).unwrap_or_else(|| r.status.as_ref().filter(|s| !s.head.is_none()).map(|s| s.head.short()).unwrap_or_default());
            s.detail = w.parents(r.id).iter().rev().filter_map(|p| w.repo(*p)).map(|p| p.name.clone()).collect::<Vec<_>>().join(" › ");
            s.notice = notice(w, r);
            if !r.error.is_empty() {
                s.notice = Notice { kind: "conflict".into(), title: t("Git can't read this repository"), detail: r.error.clone(), buttons: vec![] };
            }
            s.stashes = r.refs.as_ref().map_or(0, |f| f.stashes.len() as u32);
        }
        None => {
            s.title = name_of(root);
            s.detail = tn("{} repository|{} repositories", shown.len());
            // In all of them, those with conflicts come to the eye.
            let bad: Vec<&&Repo> = shown.iter().filter(|r| r.status.as_ref().is_some_and(|s| s.under.is_some())).collect();
            if let [first, ..] = bad[..] {
                s.notice = Notice {
                    kind: "conflict".into(),
                    title: tn("{} repository has something unfinished|{} repositories have something unfinished", bad.len()),
                    detail: bad.iter().map(|r| r.name.clone()).collect::<Vec<_>>().join(", "),
                    buttons: vec![ButtonState { title: tf("Go to {}", &[&first.name]), id: "go.repo".into(), arg: first.id.to_string(), main: false }],
                };
            }
        }
    }
    for r in &shown {
        if let Some(st) = &r.status {
            s.ahead += st.ahead;
            s.behind += st.behind;
            s.changes += crate::app::count(w, r) as u32;
        }
        s.remote |= r.refs.as_ref().is_some_and(|f| !f.remotes.is_empty());
    }
    s.place = match &w.place {
        Place::Changes => {
            s.list_len = w.items.len() as u32;
            s.filter = w.filter.clone();
            s.draft = draft(m, w);
            s.loading = shown.iter().any(|r| r.status.is_none() && r.error.is_empty());
            if w.items.is_empty() && !s.loading {
                s.empty = if w.filter.is_empty() { t("Nothing has changed") } else { t("Nothing is found") };
            }
            if let Some(f) = w.files.last() {
                s.show_row = w.items.iter().position(|i| is_file(w, i, f)).map_or(-1, |i| i as i64);
            }
            "changes"
        }
        Place::History(spec) => {
            s.list_len = w.history.len() as u32;
            s.query = w.history.query.clone();
            s.loading = w.history.loading;
            if w.history.is_empty() && (!w.history.loading || w.history.log.as_ref().is_some_and(|l| l.whole)) {
                s.empty = if !w.history.error.is_empty() && shown.iter().any(|r| r.status.as_ref().is_some_and(|s| !s.head.is_none())) { w.history.error.clone() } else if w.history.query.is_empty() { t("There are no commits yet") } else { t("Nothing is found") };
            }
            s.can_own = spec.is_whole();
            s.own = w.own && s.can_own;
            s.straight = w.history.log.as_ref().is_some_and(|l| l.own);
            s.of = if spec.reflog { t("Reflog") } else if !spec.file.is_empty() { spec.file.clone() } else if !spec.code.is_empty() { format!("“{}”", spec.code) } else if spec.revs.is_empty() && s.own { s.branch.clone() } else { spec.revs.join(" ") };
            s.show_row = w.history.picked.last().and_then(|p| w.history.row(*p)).map_or(-1, |r| r as i64);
            "history"
        }
        Place::Stash(o) => {
            let all = stashes(w);
            s.list_len = all.len() as u32;
            s.of = t("Stashes");
            s.show_row = all.iter().position(|x| x.oid == *o).map_or(-1, |i| i as i64);
            "stash"
        }
    }
    .into();
    let p = &mut s.page;
    p.stamp = w.page_stamp;
    p.token = w.page_token;
    p.error = w.page_error.clone();
    if let Some(x) = &w.page {
        p.there = true;
        (p.height, p.rows, p.widest, p.digits) = (x.height() as f64, x.rows.len() as u32, x.widest, x.digits);
        p.local = x.what == What::Local;
        if let Some((a, b)) = w.lines {
            (p.from, p.to) = (a as u32, b as u32);
        }
        p.head = head(w);
    }
    Some(s)
}

fn is_file(w: &Win, i: &Item, f: &FileId) -> bool {
    matches!(i, Item::File { repo, at } if *repo == f.repo && w.repo(*repo).and_then(|r| r.entries().get(*at as usize)).is_some_and(|e| e.path == f.path))
}

// ----- the sidebar -----------------------------------------------------------------

fn folded(w: &Win, key: &str, begins_open: bool) -> bool {
    w.folded.contains(key) == begins_open
}

pub fn side(m: &Model, id: u32) -> Side {
    let mut out = Side::default();
    let Some(w) = m.win(id).filter(|w| w.root.is_some()) else { return out };
    let real = w.repos.iter().filter(|r| r.is_real()).count();
    if real > 1 {
        let sum = |f: fn(&Repo) -> u32| w.repos.iter().map(f).sum::<u32>();
        out.repos.push(SideRow {
            kind: "all".into(),
            title: t("All Repositories"),
            icon: "square.stack.3d.up".into(),
            picked: w.at == At::All,
            count: w.repos.iter().map(|r| crate::app::count(w, r) as u32).sum(),
            ahead: sum(|r| r.status.as_ref().map_or(0, |s| s.ahead)),
            behind: sum(|r| r.status.as_ref().map_or(0, |s| s.behind)),
            id: "go.repo".into(),
            arg: "all".into(),
            menu: "all".into(),
            strong: true,
            ..SideRow::default()
        });
    }
    let mut hidden: Option<usize> = None;
    for r in &w.repos {
        // The folder the window is of isn't worth a row of its own.
        if hidden.is_some_and(|d| r.depth > d) || r.kind == Kind::Folder {
            continue;
        }
        hidden = None;
        let key = fold_key(w, r.id);
        let has = w.repos.iter().any(|c| c.parent == Some(r.id));
        let shut = has && folded(w, &key, true);
        if shut {
            hidden = Some(r.depth);
        }
        let s = r.status.as_ref();
        let (icon, tip) = match r.kind {
            Kind::Submodule if r.empty => ("shippingbox", t("A submodule that isn't here yet")),
            Kind::Submodule => ("shippingbox", t("Submodule")),
            Kind::Nested => ("square.on.square.dashed", t("A repository inside another one")),
            Kind::Tree => ("rectangle.on.rectangle", t("Another working copy")),
            Kind::Root | Kind::Folder => ("cube", String::new()),
        };
        let off = r.apart.filter(|_| r.is_off()).unwrap_or_default();
        let top = w.repos.first().is_some_and(|f| f.kind == Kind::Folder) as usize;
        out.repos.push(SideRow {
            kind: "repo".into(),
            title: r.name.clone(),
            detail: r.branch().map(|b| b.to_string()).or(s.filter(|s| !s.head.is_none()).map(|s| s.head.short())).unwrap_or_default(),
            tip: [m.tilde(&r.path), tip].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join("\n"),
            icon: icon.into(),
            depth: (r.depth - top.min(r.depth)) as u32,
            picked: w.at == At::One(r.id),
            fold: if !has { 0 } else { 1 + shut as u32 },
            fold_key: key,
            count: crate::app::count(w, r) as u32,
            ahead: s.map_or(0, |s| s.ahead),
            behind: s.map_or(0, |s| s.behind),
            over: off.0,
            under: off.1,
            color: color(w, r.id),
            dim: !r.is_real(),
            strong: true,
            warn: !r.error.is_empty() || s.is_some_and(|s| s.under.is_some()),
            busy: r.busy > 0,
            id: if r.empty { "sub.get" } else { "go.repo" }.into(),
            arg: r.id.to_string(),
            menu: "repo".into(),
            twice: String::new(),
        });
    }
    out.places = places(m, w);
    out
}

fn places(m: &Model, w: &Win) -> Vec<SideRow> {
    let mut out = vec![];
    let place = |title: &str, icon: &str, id: &str, picked: bool, count: usize| SideRow { kind: "place".into(), title: t(title), icon: icon.into(), id: id.into(), picked, count: count as u32, strong: true, ..SideRow::default() };
    let n: usize = w.shown().iter().map(|r| crate::app::count(w, r)).sum();
    out.push(place("Changes", "plusminus", "go.changes", w.place == Place::Changes, n));
    out.push(place("History", "clock", "go.history", matches!(&w.place, Place::History(s) if s.revs.is_empty()), 0));
    let Some((r, refs)) = w.picked().and_then(|r| Some((r, r.refs.as_ref()?))) else { return out };
    let id = r.id;
    let of = match &w.place {
        Place::History(s) => s.revs.first().map(|s| s.as_str()).unwrap_or(""),
        _ => "",
    };
    // Sections are the same in all repositories: folded in one, folded in others.
    let section = |out: &mut Vec<SideRow>, title: &str, key: &str, open: bool, n: usize| -> bool {
        if n == 0 {
            return false;
        }
        let shut = folded(w, key, open);
        out.push(SideRow { kind: "section".into(), title: t(title), fold: 1 + shut as u32, fold_key: key.into(), id: "side.fold".into(), arg: key.into(), count: if shut { n as u32 } else { 0 }, ..SideRow::default() });
        !shut
    };
    if section(&mut out, "Branches", "branches", true, refs.branches.len()) {
        let names: Vec<&str> = refs.branches.iter().map(|b| b.name.as_str()).collect();
        tree(w, &names, m.settings.group, &format!("branches {id}"), 0, &mut out, |i, title, depth| {
            let b = &refs.branches[i];
            SideRow {
                kind: "branch".into(),
                title,
                tip: match (&b.upstream, &b.tree) {
                    (_, Some(t)) => format!("{}\n{t}", b.name),
                    (Some(u), _) => format!("{} → {u}", b.name),
                    _ => b.name.clone(),
                },
                icon: if b.head { "checkmark" } else if b.tree.is_some() { "rectangle.on.rectangle" } else { "arrow.triangle.branch" }.into(),
                depth,
                picked: of == b.name,
                ahead: b.ahead,
                behind: b.behind,
                strong: b.head,
                dim: b.gone,
                id: "go.branch".into(),
                arg: format!("{id} {}", b.name),
                menu: "branch".into(),
                twice: "branch.switch".into(),
                ..SideRow::default()
            }
        });
    }
    for x in &refs.remotes {
        let key = format!("remote {}", x.name);
        let shut = folded(w, &key, false);
        out.push(SideRow { kind: "section".into(), title: x.name.clone(), tip: x.url.clone(), fold: 1 + shut as u32, fold_key: key.clone(), id: "side.fold".into(), arg: key.clone(), menu: "remote".into(), count: if shut { x.branches.len() as u32 } else { 0 }, detail: format!("{id} {}", x.name), ..SideRow::default() });
        if shut {
            continue;
        }
        let names: Vec<&str> = x.branches.iter().map(|b| b.name.as_str()).collect();
        tree(w, &names, m.settings.group, &format!("{key} {id}"), 0, &mut out, |i, title, depth| {
            let full = format!("{}/{}", x.name, x.branches[i].name);
            SideRow { kind: "remote-branch".into(), title, tip: full.clone(), icon: "cloud".into(), depth, picked: of == full, id: "go.branch".into(), arg: format!("{id} {full}"), menu: "remote-branch".into(), twice: "branch.switch".into(), ..SideRow::default() }
        });
    }
    if section(&mut out, "Tags", "tags", false, refs.tags.len()) {
        out.extend(refs.tags.iter().map(|x| SideRow { kind: "tag".into(), title: x.name.clone(), icon: "tag".into(), picked: of == x.name, id: "go.branch".into(), arg: format!("{id} {}", x.name), menu: "tag".into(), ..SideRow::default() }));
    }
    if section(&mut out, "Stashes", "stashes", true, refs.stashes.len()) {
        out.extend(refs.stashes.iter().map(|x| {
            let title = words(x).1.to_string();
            SideRow { kind: "stash".into(), title, tip: x.text.clone(), icon: "tray".into(), picked: w.place == Place::Stash(x.oid), id: "go.stash".into(), arg: format!("{id} {}", x.oid), menu: "stash".into(), twice: String::new(), ..SideRow::default() }
        }));
    }
    out
}

/// The stashes of the repository that is shown.
pub fn stashes(w: &Win) -> &[Stash] {
    let At::One(id) = w.at else { return &[] };
    w.repo(id).and_then(|r| r.refs.as_ref()).map_or(&[], |r| &r.stashes)
}

/// `On main: words`: where it was made, and what it was called.
fn words(x: &Stash) -> (&str, &str) {
    x.text.split_once(": ").unwrap_or(("", &x.text))
}

/// Names with slashes as folders; a folder of one isn't made.
fn tree(w: &Win, names: &[&str], group: bool, key: &str, depth: u32, out: &mut Vec<SideRow>, mut make: impl FnMut(usize, String, u32) -> SideRow) {
    let mut all: Vec<(usize, &str)> = names.iter().copied().enumerate().collect();
    all.sort_by_key(|a| a.1.to_lowercase());
    branch(w, &all, "", group, key, depth, out, &mut make);
}

#[allow(clippy::too_many_arguments)]
fn branch(w: &Win, all: &[(usize, &str)], prefix: &str, group: bool, key: &str, depth: u32, out: &mut Vec<SideRow>, make: &mut impl FnMut(usize, String, u32) -> SideRow) {
    let mut i = 0;
    while i < all.len() {
        let rest = &all[i].1[prefix.len()..];
        let dir = rest.split_once('/').filter(|_| group).map(|d| &all[i].1[..prefix.len() + d.0.len() + 1]);
        let n = dir.map_or(1, |d| all[i..].iter().take_while(|x| x.1.starts_with(d)).count());
        match dir {
            Some(d) if n > 1 => {
                let key_ = format!("{key} {d}");
                let shut = folded(w, &key_, true);
                out.push(SideRow { kind: "folder".into(), title: d[prefix.len()..].trim_end_matches('/').into(), icon: "folder".into(), depth, fold: 1 + shut as u32, fold_key: key_.clone(), id: "side.fold".into(), arg: key_, count: if shut { n as u32 } else { 0 }, dim: true, ..SideRow::default() });
                if !shut {
                    branch(w, &all[i..i + n], d, group, key, depth + 1, out, make);
                }
            }
            _ => out.push(make(all[i].0, rest.into(), depth)),
        }
        i += n;
    }
}

// ----- long lists ------------------------------------------------------------------

pub fn files(m: &Model, id: u32, from: usize, to: usize) -> Vec<FileRow> {
    let Some(w) = m.win(id) else { return vec![] };
    let some: std::collections::HashSet<(u32, &str)> = w.files.iter().map(|f| (f.repo, f.path.as_str())).collect();
    let check = |on: usize, off: usize| match (on, off) {
        (0, _) => 0,
        (_, 0) => 1,
        _ => 2,
    };
    w.items[from.min(w.items.len())..to.min(w.items.len())]
        .iter()
        .filter_map(|i| {
            Some(match *i {
                Item::Head(id) => {
                    let r = w.repo(id)?;
                    let all: Vec<_> = r.entries().iter().filter(|e| !w.is_nested(r, e)).collect();
                    FileRow {
                        head: true,
                        repo: id,
                        name: r.name.clone(),
                        dir: r.branch().unwrap_or("").into(),
                        count: all.len() as u32,
                        check: check(all.iter().filter(|e| e.staged()).count(), all.iter().filter(|e| e.unstaged()).count()),
                        color: color(w, id),
                        without: w.without.contains(&id),
                        ..FileRow::default()
                    }
                }
                Item::File { repo, at } => {
                    let r = w.repo(repo)?;
                    let e = r.entries().get(at as usize)?;
                    FileRow {
                        repo,
                        path: e.path.clone(),
                        name: e.name().into(),
                        dir: e.dir().into(),
                        from: e.from.clone().unwrap_or_default(),
                        letter: (if e.what == Is::Untracked { 'N' } else { e.letter() as char }).to_string(),
                        check: check(e.staged() as usize, e.unstaged() as usize),
                        picked: some.contains(&(repo, e.path.as_str())),
                        color: color(w, repo),
                        without: w.without.contains(&repo),
                        sub: e.sub,
                        ..FileRow::default()
                    }
                }
            })
        })
        .collect()
}

pub fn log(m: &Model, id: u32, from: usize, to: usize) -> Vec<LogRow> {
    let Some(w) = m.win(id) else { return vec![] };
    if let Place::Stash(o) = w.place {
        let all = stashes(w);
        let row = |x: &Stash| LogRow { oid: x.oid.to_string(), subject: words(x).1.into(), author: words(x).0.into(), time: x.time, picked: x.oid == o, ..LogRow::default() };
        return all[from.min(all.len())..to.min(all.len())].iter().map(row).collect();
    }
    let h = &w.history;
    let Some(l) = &h.log else { return vec![] };
    let lines = h.hits.is_none() && !l.dots.is_empty();
    (from..to.min(h.len()))
        .filter_map(|row| {
            let i = h.at(row)?;
            let r = repo_of(w, i as u32).and_then(|r| w.repo(r));
            let oid = l.oids[i];
            let dot = if lines { l.dots.get(i).copied() } else { None };
            Some(LogRow {
                oid: oid.to_string(),
                subject: l.subject(i).into(),
                author: l.author(i).into(),
                mail: l.mail(i).into(),
                time: l.times[i],
                lane: dot.map_or(0, |d| d.lane),
                color: dot.map_or(0, |d| d.color),
                segs: if lines { l.segs(i).iter().map(|s| SegView { way: match s.way { Way::Past => 0, Way::Into => 1, Way::Out => 2 }, lane: s.lane, color: s.color }).collect() } else { vec![] },
                chips: r.and_then(|r| r.chips.get(&oid)).map(|c| chips(c)).unwrap_or_default(),
                picked: h.picked.contains(&(i as u32)),
                // Where merges are what a branch is made of, they aren't quieter.
                merge: l.parents(i).len() > 1 && !l.own,
                fresh: r.is_some_and(|r| r.fresh.contains(&oid) && r.refs.as_ref().is_some_and(|f| !f.remotes.is_empty())),
                head: r.and_then(|r| r.status.as_ref()).is_some_and(|s| s.head == oid),
                repo: if w.at == At::All { r.map(|r| r.name.clone()).unwrap_or_default() } else { String::new() },
                repo_color: r.map_or(0, |r| color(w, r.id)),
            })
        })
        .collect()
}

pub fn page(m: &Model, id: u32, from: usize, to: usize) -> Vec<RowView> {
    let Some(w) = m.win(id) else { return vec![] };
    let Some(p) = &w.page else { return vec![] };
    (from..to.min(p.rows.len())).map(|i| p.view(i, &w.closed)).collect()
}

/// `3 files`, for the shell.
pub fn counted(n: usize) -> String {
    count_files(n)
}
