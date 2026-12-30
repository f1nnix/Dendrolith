//! What the app asks of the world.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crux_core::capability::Operation;
use crux_core::macros::effect;
use crux_core::render::RenderOperation;
use dendrolith_git::Oid;
use dendrolith_git::blame::Blame;
use dendrolith_git::detail::Commit;
use dendrolith_git::diff::Diff;
use dendrolith_git::find::Found;
use dendrolith_git::log::{Log, Spec};
use dendrolith_git::refs::Refs;
use dendrolith_git::status::Status;

#[effect]
pub enum Effect {
    Render(RenderOperation),
    Shell(ShellOp),
    Ask(AskOp),
    Do(Job),
    Disk(DiskOp),
    Later(LaterOp),
}

/// A line of a small form.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Slot {
    pub name: String,
    pub value: String,
    pub hint: String,
    /// text, check, choice, long, folder
    pub kind: String,
    pub options: Vec<String>,
}

/// For the shell: windows, questions, the clipboard.
#[derive(Clone, Debug, PartialEq)]
pub enum ShellOp {
    /// Buttons from the one Return presses; the last one cancels.
    Ask { window: u32, title: String, text: String, buttons: Vec<String>, danger: Option<u32> },
    /// A small form; no answer when it is given up.
    Form { window: u32, title: String, slots: Vec<Slot>, button: String },
    OpenPanel { window: u32, title: String, files: bool },
    SavePanel { window: u32, name: String },
    Copy { text: String },
    Toast { window: u32, text: String },
    Reveal { path: String },
    /// Opens a folder or a file in another program; empty is the usual one.
    OpenWith { path: String, app: String },
    OpenUrl { url: String },
    Trash { paths: Vec<String> },
    NewWindow { window: u32, frame: String },
    FocusWindow { window: u32 },
    CloseWindow { window: u32 },
    /// Something only the shell does, by the name of its command.
    Perform { window: u32, what: String, arg: String },
    Quit,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    None,
    Button(u32),
    Words(Vec<String>),
}
impl Operation for ShellOp {
    type Output = Answer;
}

/// A file of the working copy to show the changes of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Local {
    pub repo: u32,
    pub dir: PathBuf,
    pub path: String,
    pub from: Option<String>,
    pub staged: bool,
    pub unstaged: bool,
    pub fresh: bool,
    pub conflict: bool,
}

/// How changes are shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct How {
    /// Without changes of blanks.
    pub blank: bool,
    pub context: u32,
}

/// Questions to git. They change nothing and go side by side.
#[derive(Clone, Debug)]
pub enum AskOp {
    Find { root: PathBuf, stop: Arc<AtomicBool> },
    Status { dir: PathBuf, git: PathBuf, first: bool },
    Refs { dir: PathBuf },
    /// Where a parent wants its submodules, and how far they are from there.
    Pins { dir: PathBuf, subs: Vec<(u32, String, PathBuf)> },
    Log { dir: PathBuf, spec: Spec, most: usize, stop: Arc<AtomicBool> },
    /// The histories of several repositories as one.
    Logs { dirs: Vec<(u32, PathBuf)>, own: bool, most: usize, stop: Arc<AtomicBool> },
    Local { files: Vec<Local>, how: How, stop: Arc<AtomicBool> },
    /// A commit, or all between two.
    Commit { dir: PathBuf, from: Option<String>, rev: String, file: Option<String>, how: How, stop: Arc<AtomicBool> },
    Blame { dir: PathBuf, rev: String, file: String },
    Files { dir: PathBuf },
    /// What `git` says to anything else.
    Text { dir: PathBuf, args: Vec<String> },
}

/// The changes of one side of the working copy of one repository.
#[derive(Clone, Debug)]
pub struct Piece {
    pub repo: u32,
    pub dir: PathBuf,
    pub staged: bool,
    pub diff: Arc<Diff>,
    /// The texts of files with conflicts.
    pub conflicts: Vec<(String, String)>,
}

#[derive(Clone)]
pub enum Told {
    Found(Vec<Found>),
    Status(Box<Status>, Vec<Oid>, u32),
    Refs(Box<Refs>),
    Pins(Vec<(u32, Option<Oid>, Option<(u32, u32)>)>),
    Log(Arc<Log>),
    Local(Vec<Piece>),
    Commit(Box<Commit>, Arc<Diff>),
    Blame(Arc<Blame>),
    Files(Vec<String>),
    Text(String),
    Failed(String),
}
impl std::fmt::Debug for Told {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Told::Failed(s) => write!(f, "Failed({s})"),
            _ => f.write_str("Told"),
        }
    }
}
impl Operation for AskOp {
    type Output = Told;
}

/// One thing after another; the first that fails ends it.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Step {
    pub dir: PathBuf,
    pub args: Vec<String>,
    pub input: Option<Vec<u8>>,
    pub env: Vec<(String, String)>,
    /// It goes on when this one fails.
    pub or_not: bool,
    /// What git has to say here, or the job ends: the world is another one by now.
    pub expects: Option<String>,
    /// A file to write before, in the repository's folder.
    pub writes: Option<(PathBuf, Vec<u8>)>,
}

impl Step {
    pub fn new<S: Into<String>>(dir: &std::path::Path, args: impl IntoIterator<Item = S>) -> Step {
        Step { dir: dir.into(), args: args.into_iter().map(Into::into).collect(), ..Step::default() }
    }
    pub fn with(mut self, input: impl Into<Vec<u8>>) -> Step {
        self.input = Some(input.into());
        self
    }
    pub fn or_not(mut self) -> Step {
        self.or_not = true;
        self
    }
    /// Paths go through a pipe: there may be thousands.
    pub fn paths<'a>(mut self, all: impl IntoIterator<Item = &'a str>) -> Step {
        self.args.extend(["--pathspec-from-file=-".into(), "--pathspec-file-nul".into()]);
        self.input = Some(all.into_iter().collect::<Vec<_>>().join("\0").into_bytes());
        self
    }
}

/// Changes something with git.
#[derive(Clone, Debug, Default)]
pub struct Job {
    pub id: u32,
    pub steps: Vec<Step>,
    pub stop: Arc<AtomicBool>,
    /// Several repositories at once: steps of one folder still go one by one.
    pub apart: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Did {
    pub ok: bool,
    /// The step that failed, and what git said.
    pub at: usize,
    pub error: String,
    pub outs: Vec<Vec<u8>>,
    pub stopped: bool,
    /// All steps that failed, when several repositories went at once.
    pub bad: Vec<usize>,
}
impl Operation for Job {
    type Output = Did;
}

#[derive(Clone, Debug)]
pub enum DiskOp {
    /// Writes one of the app's own files.
    Keep { name: String, text: String },
    /// Watches these folders and no others. What changes in a repository is
    /// told by its folder, what changes in git's own by its path.
    Watch { dirs: Vec<PathBuf>, repos: Vec<PathBuf> },
    Write { path: PathBuf, text: String },
    Append { path: PathBuf, line: String },
}
#[derive(Clone, Debug, PartialEq)]
pub enum Wrote {
    Done,
    Failed(String),
}
impl Operation for DiskOp {
    type Output = Wrote;
}

/// Answers after some milliseconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaterOp(pub u64);
impl Operation for LaterOp {
    type Output = ();
}
