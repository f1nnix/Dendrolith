//! What the app knows.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use dendrolith_git::Oid;
use dendrolith_git::find::Kind;
use dendrolith_git::log::{Log, Spec};
use dendrolith_git::refs::Refs;
use dendrolith_git::status::{Entry, Status};
use serde::{Deserialize, Serialize};

use crate::effects::Step;
use crate::page::Page;
use crate::settings::Settings;

/// One question under way, and whether to ask again after it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Asked {
    pub now: bool,
    pub again: bool,
}

impl Asked {
    /// True if it may be asked now.
    pub fn go(&mut self) -> bool {
        if self.now {
            self.again = true;
            return false;
        }
        self.now = true;
        true
    }
    /// True if it has to be asked again.
    pub fn done(&mut self) -> bool {
        self.now = false;
        std::mem::take(&mut self.again)
    }
}

/// A name on a commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chip {
    pub name: String,
    /// head, branch, remote, tag
    pub kind: &'static str,
}

#[derive(Clone, Debug)]
pub struct Repo {
    pub id: u32,
    pub path: PathBuf,
    pub git: PathBuf,
    pub kind: Kind,
    pub parent: Option<u32>,
    pub depth: usize,
    /// Its place in the parent.
    pub inner: String,
    pub name: String,
    pub url: String,
    /// The branch `.gitmodules` names.
    pub wants: String,
    pub empty: bool,
    pub status: Option<Arc<Status>>,
    pub refs: Option<Arc<Refs>>,
    /// Commits that aren't pushed.
    pub fresh: HashSet<Oid>,
    pub chips: Arc<HashMap<Oid, Vec<Chip>>>,
    pub pin: Option<Oid>,
    /// Commits only here and only at the pin.
    pub apart: Option<(u32, u32)>,
    pub error: String,
    pub ask_status: Asked,
    pub ask_refs: Asked,
    /// Jobs under way.
    pub busy: u32,
}

impl Repo {
    /// Whether git can be asked about it.
    pub fn is_real(&self) -> bool {
        !self.empty && self.kind != Kind::Folder
    }
    pub fn entries(&self) -> &[Entry] {
        self.status.as_ref().map_or(&[], |s| &s.entries)
    }
    pub fn branch(&self) -> Option<&str> {
        self.status.as_ref()?.branch.as_deref()
    }
    /// The commit it is at isn't the one its parent wants.
    pub fn is_off(&self) -> bool {
        self.kind == Kind::Submodule && self.apart.is_some_and(|(a, b)| a + b > 0)
    }
}

/// Whose things are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum At {
    #[default]
    All,
    One(u32),
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Place {
    #[default]
    Changes,
    History(Spec),
    /// A stash, by its commit.
    Stash(Oid),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FileId {
    pub repo: u32,
    pub path: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub subject: String,
    pub body: String,
    pub amend: bool,
    pub signoff: bool,
    /// Hooks are stepped over.
    pub bare: bool,
    /// The message of the last commit, put here for changing it.
    pub loaded: String,
}

impl Draft {
    pub fn text(&self) -> String {
        let (s, b) = (self.subject.trim(), self.body.trim());
        if b.is_empty() { s.into() } else { format!("{s}\n\n{b}") }
    }
    pub fn read(text: &str) -> Draft {
        let (s, b) = text.split_once('\n').unwrap_or((text, ""));
        Draft { subject: s.trim().into(), body: b.trim().into(), ..Draft::default() }
    }
}

#[derive(Default)]
pub struct History {
    pub log: Option<Arc<Log>>,
    /// Which question the log answers; a later one makes it stale.
    pub token: u32,
    pub loading: bool,
    pub error: String,
    pub query: String,
    /// Rows of the log that are shown, when something is looked for.
    pub hits: Option<Vec<u32>>,
    /// Picked rows, by place in the log; the last one is the one shown.
    pub picked: Vec<u32>,
    pub anchor: u32,
    /// A commit to go to when it comes.
    pub seek: Option<Seek>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seek {
    pub oid: Oid,
    /// None when somebody asked for it: if it isn't among the branch's own
    /// commits, all are shown. When it was only picked before, its time: one
    /// near it does as well.
    pub near: Option<i64>,
}

impl History {
    pub fn len(&self) -> usize {
        self.hits.as_ref().map(|h| h.len()).unwrap_or_else(|| self.log.as_ref().map_or(0, |l| l.len()))
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// From a row that is shown to its place in the log.
    pub fn at(&self, row: usize) -> Option<usize> {
        match &self.hits {
            Some(h) => h.get(row).map(|i| *i as usize),
            None => (row < self.len()).then_some(row),
        }
    }
    pub fn row(&self, at: u32) -> Option<usize> {
        match &self.hits {
            Some(h) => h.binary_search(&at).ok(),
            None => ((at as usize) < self.len()).then_some(at as usize),
        }
    }
    pub fn search(&mut self) {
        self.hits = match &self.log {
            Some(l) if !self.query.trim().is_empty() => Some(l.search(self.query.trim())),
            _ => None,
        };
    }
}

/// Where a person was: for going back.
#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    pub at: At,
    pub place: Place,
}

#[derive(Clone, Debug)]
pub struct Undo {
    pub title: String,
    pub repos: Vec<u32>,
    pub steps: Vec<Step>,
    /// Goes back into the message.
    pub draft: Option<(At, Draft)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PaletteRow {
    pub title: String,
    pub detail: String,
    pub icon: String,
    pub key: String,
    pub id: String,
    pub arg: String,
    /// Letters that were found, by place among characters.
    pub hits: Vec<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct Palette {
    pub mode: String,
    pub query: String,
    pub rows: Vec<PaletteRow>,
    pub picked: usize,
    pub files: Vec<(u32, Arc<Vec<String>>)>,
}

#[derive(Default)]
pub struct Win {
    pub id: u32,
    pub frame: String,
    /// None before anything is open.
    pub root: Option<PathBuf>,
    pub repos: Vec<Repo>,
    pub finding: Asked,
    pub at: At,
    /// A repository to go to when it is found.
    pub wanted: Option<PathBuf>,
    pub place: Place,
    pub back: Vec<Spot>,
    pub forth: Vec<Spot>,
    pub sidebar: bool,
    pub folded: HashSet<String>,

    pub files: Vec<FileId>,
    pub anchor: Option<FileId>,
    /// The rows of the list, made anew when `list_stamp` is another.
    pub items: Vec<crate::state::Item>,
    pub items_stamp: u64,
    pub filter: String,
    pub drafts: HashMap<Option<u32>, Draft>,
    /// Repositories left out of a commit in all.
    pub without: HashSet<u32>,

    pub history: History,
    /// The history is only of what was made on the branch itself.
    pub own: bool,

    pub page: Option<Arc<Page>>,
    pub page_token: u32,
    pub page_error: String,
    /// Rows of the page that are chosen: where it began and where it ends.
    pub lines: Option<(usize, usize)>,
    /// Files of the page folded by hand.
    pub closed: HashSet<String>,
    pub stop: Arc<AtomicBool>,
    pub log_stop: Arc<AtomicBool>,

    pub palette: Option<Palette>,
    pub undo: Vec<Undo>,
    /// A command that waits until these repositories have told of themselves.
    pub then: Option<(&'static str, HashSet<u32>)>,
    pub says: String,
    pub side_stamp: u64,
    pub list_stamp: u64,
    pub page_stamp: u64,
    pub draft_stamp: u64,
    /// The list goes to its picked row.
    pub show_stamp: u64,
}

impl Win {
    pub fn repo(&self, id: u32) -> Option<&Repo> {
        self.repos.iter().find(|r| r.id == id)
    }
    pub fn repo_mut(&mut self, id: u32) -> Option<&mut Repo> {
        self.repos.iter_mut().find(|r| r.id == id)
    }
    pub fn picked(&self) -> Option<&Repo> {
        match self.at {
            At::One(id) => self.repo(id),
            At::All => None,
        }
    }
    /// The repositories that are shown.
    pub fn shown(&self) -> Vec<&Repo> {
        match self.at {
            At::All => self.repos.iter().filter(|r| r.is_real()).collect(),
            At::One(id) => self.repo(id).into_iter().filter(|r| r.is_real()).collect(),
        }
    }
    /// Every one that is inside this, the deepest first.
    pub fn inside(&self, id: u32) -> Vec<&Repo> {
        let mut all: Vec<&Repo> = self.repos.iter().filter(|r| r.id != id && self.parents(r.id).contains(&id)).collect();
        all.sort_by_key(|r| std::cmp::Reverse(r.depth));
        all
    }
    /// From the nearest to the outermost.
    pub fn parents(&self, id: u32) -> Vec<u32> {
        let mut out = vec![];
        let mut now = self.repo(id).and_then(|r| r.parent);
        while let Some(p) = now {
            out.push(p);
            now = self.repo(p).and_then(|r| r.parent);
        }
        out
    }
    pub fn owner(&self) -> Option<u32> {
        match self.at {
            At::All => None,
            At::One(id) => Some(id),
        }
    }
    pub fn draft(&self) -> Draft {
        self.drafts.get(&self.owner()).cloned().unwrap_or_default()
    }
    pub fn draft_mut(&mut self) -> &mut Draft {
        self.drafts.entry(self.owner()).or_default()
    }
    pub fn entry(&self, f: &FileId) -> Option<&Entry> {
        self.repo(f.repo)?.entries().iter().find(|e| e.path == f.path)
    }
    /// Whether this is another repository that lies in the folder, not a file of it.
    pub fn is_nested(&self, repo: &Repo, e: &Entry) -> bool {
        e.sub && e.path.ends_with('/') && self.repos.iter().any(|r| r.parent == Some(repo.id) && r.inner == e.path.trim_end_matches('/'))
    }
    /// The files that are listed, in their order.
    pub fn listed(&self) -> Vec<(&Repo, Vec<&Entry>)> {
        let low = self.filter.to_lowercase();
        self.shown()
            .into_iter()
            .map(|r| (r, r.entries().iter().filter(|e| !self.is_nested(r, e) && (low.is_empty() || e.path.to_lowercase().contains(&low))).collect::<Vec<_>>()))
            .collect()
    }
    /// A new question for the page; what was asked before is stopped.
    pub fn ask_page(&mut self) -> (u32, Arc<AtomicBool>) {
        self.stop.store(true, Ordering::Relaxed);
        self.stop = Arc::default();
        self.page_token += 1;
        (self.page_token, self.stop.clone())
    }
    pub fn undo(&mut self, u: Undo) {
        self.undo.push(u);
        if self.undo.len() > 50 {
            self.undo.remove(0);
        }
    }
}

/// Something with git under way.
#[derive(Clone, Debug)]
pub struct Running {
    pub id: u32,
    pub window: u32,
    pub title: String,
    pub says: String,
    pub stop: Arc<AtomicBool>,
    /// By itself: it isn't shown and its failures aren't told.
    pub quiet: bool,
    pub repos: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Known {
    pub path: PathBuf,
    pub time: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    pub known: Vec<Known>,
    pub windows: Vec<KeptWin>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KeptWin {
    pub root: Option<PathBuf>,
    pub repo: Option<PathBuf>,
    pub frame: String,
    pub no_sidebar: bool,
    pub history: bool,
    pub own: bool,
    pub folded: Vec<String>,
    /// By the folder of the repository; empty is for all.
    pub drafts: Vec<(PathBuf, String)>,
}

#[derive(Default)]
pub struct Model {
    pub settings: Settings,
    pub settings_stamp: u64,
    pub windows: Vec<Win>,
    pub front: u32,
    pub last: u32,
    pub known: Vec<Known>,
    pub running: Vec<Running>,
    pub time: f64,
    pub home: PathBuf,
    pub keeping: bool,
}

impl Model {
    pub fn next(&mut self) -> u32 {
        self.last += 1;
        self.last
    }
    pub fn win(&self, id: u32) -> Option<&Win> {
        self.windows.iter().find(|w| w.id == id)
    }
    pub fn win_mut(&mut self, id: u32) -> Option<&mut Win> {
        self.windows.iter_mut().find(|w| w.id == id)
    }
    pub fn window_of(&self, repo: u32) -> Option<u32> {
        self.windows.iter().find(|w| w.repo(repo).is_some()).map(|w| w.id)
    }
    /// `~/dev/thing`
    pub fn tilde(&self, p: &Path) -> String {
        match p.strip_prefix(&self.home) {
            Ok(r) if !self.home.as_os_str().is_empty() => if r.as_os_str().is_empty() { "~".into() } else { format!("~/{}", r.display()) },
            _ => p.display().to_string(),
        }
    }
}

pub fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())
}
