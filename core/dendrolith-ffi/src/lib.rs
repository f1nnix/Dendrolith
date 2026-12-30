//! What the macOS app talks to. Small states are given whole after each event;
//! of the long lists only the rows that are on the screen.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use dendrolith_app::app::Event;
use dendrolith_app::effects::{Answer, ShellOp, Slot};
use dendrolith_app::menus::{self, MenuItem};
use dendrolith_app::model::PaletteRow;
use dendrolith_app::page::{RowView, Span};
use dendrolith_app::state::*;
use dendrolith_app::{run, tr};
use dendrolith_runtime::{Do, Engine};

uniffi::setup_scaffolding!();

// ----- the shapes of things ------------------------------------------------------

#[uniffi::remote(Record)]
pub struct ButtonState {
    pub title: String,
    pub id: String,
    pub arg: String,
    pub main: bool,
}

#[uniffi::remote(Record)]
pub struct Notice {
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub buttons: Vec<ButtonState>,
}

#[uniffi::remote(Record)]
pub struct GoesTo {
    pub repo: u32,
    pub name: String,
    pub color: u32,
    pub pointer: bool,
    pub branch: String,
}

#[uniffi::remote(Record)]
pub struct DraftState {
    pub stamp: u64,
    pub subject: String,
    pub body: String,
    pub amend: bool,
    pub signoff: bool,
    pub bare: bool,
    pub hint: String,
    pub button: String,
    pub ready: bool,
    pub goes: Vec<GoesTo>,
    pub can_amend: bool,
}

#[uniffi::remote(Record)]
pub struct ChipView {
    pub name: String,
    pub kind: String,
}

#[uniffi::remote(Record)]
pub struct PageHead {
    pub kind: String,
    pub title: String,
    pub body: String,
    pub author: String,
    pub mail: String,
    pub time: i64,
    pub committer: String,
    pub oid: String,
    pub parents: Vec<String>,
    pub repo: u32,
    pub chips: Vec<ChipView>,
    pub files: u32,
    pub added: u32,
    pub gone: u32,
}

#[uniffi::remote(Record)]
pub struct PageState {
    pub stamp: u64,
    pub there: bool,
    pub error: String,
    pub height: f64,
    pub rows: u32,
    pub widest: u32,
    pub digits: u32,
    pub local: bool,
    pub from: u32,
    pub to: u32,
    pub head: PageHead,
    pub token: u32,
}

#[uniffi::remote(Record)]
pub struct PaletteState {
    pub mode: String,
    pub hint: String,
    pub query: String,
    pub picked: u32,
    pub rows: Vec<PaletteRow>,
}

#[uniffi::remote(Record)]
pub struct WindowState {
    pub id: u32,
    pub title: String,
    pub detail: String,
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
    pub job: u32,
    pub job_title: String,
    pub job_says: String,

    pub notice: Notice,
    pub draft: DraftState,
    pub filter: String,
    pub query: String,
    pub empty: String,
    pub loading: bool,
    pub of: String,
    pub can_own: bool,
    pub own: bool,
    pub straight: bool,

    pub side_stamp: u64,
    pub list_stamp: u64,
    pub list_len: u32,
    pub show_stamp: u64,
    pub show_row: i64,
    pub page: PageState,
    pub palette: Option<PaletteState>,
}

#[uniffi::remote(Record)]
pub struct SideRow {
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub tip: String,
    pub icon: String,
    pub depth: u32,
    pub picked: bool,
    pub fold: u32,
    pub fold_key: String,
    pub count: u32,
    pub ahead: u32,
    pub behind: u32,
    pub over: u32,
    pub under: u32,
    pub color: u32,
    pub dim: bool,
    pub strong: bool,
    pub warn: bool,
    pub busy: bool,
    pub id: String,
    pub arg: String,
    pub menu: String,
    pub twice: String,
}

#[uniffi::remote(Record)]
pub struct Side {
    pub repos: Vec<SideRow>,
    pub places: Vec<SideRow>,
}

#[uniffi::remote(Record)]
pub struct FileRow {
    pub head: bool,
    pub repo: u32,
    pub path: String,
    pub name: String,
    pub dir: String,
    pub from: String,
    pub letter: String,
    pub check: u32,
    pub picked: bool,
    pub count: u32,
    pub color: u32,
    pub without: bool,
    pub sub: bool,
}

#[uniffi::remote(Record)]
pub struct SegView {
    pub way: u8,
    pub lane: u8,
    pub color: u8,
}

#[uniffi::remote(Record)]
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
    pub fresh: bool,
    pub head: bool,
    pub repo: String,
    pub repo_color: u32,
}

#[uniffi::remote(Record)]
pub struct KnownRow {
    pub path: String,
    pub name: String,
    pub dir: String,
}

#[uniffi::remote(Record)]
pub struct PaletteRow {
    pub title: String,
    pub detail: String,
    pub icon: String,
    pub key: String,
    pub id: String,
    pub arg: String,
    pub hits: Vec<u32>,
}

#[uniffi::remote(Record)]
pub struct Span {
    pub start: u32,
    pub end: u32,
    pub kind: u8,
}

#[uniffi::remote(Record)]
pub struct RowView {
    pub kind: String,
    pub top: f64,
    pub height: f32,
    pub text: String,
    pub detail: String,
    pub old: u32,
    pub new: u32,
    pub sign: String,
    pub spans: Vec<Span>,
    pub words: Vec<Span>,
    pub added: u32,
    pub gone: u32,
    pub open: bool,
    pub staged: bool,
    pub repo: u32,
    pub oid: String,
    pub time: i64,
    pub first: bool,
}

#[uniffi::remote(Record)]
pub struct MenuItem {
    pub depth: u32,
    pub title: String,
    pub id: String,
    pub arg: String,
    pub key: String,
    pub enabled: bool,
    pub on: bool,
    pub danger: bool,
    pub line: bool,
}

#[uniffi::remote(Record)]
pub struct Slot {
    pub name: String,
    pub value: String,
    pub hint: String,
    pub kind: String,
    pub options: Vec<String>,
}

#[uniffi::remote(Enum)]
pub enum ShellOp {
    Ask { window: u32, title: String, text: String, buttons: Vec<String>, danger: Option<u32> },
    Form { window: u32, title: String, slots: Vec<Slot>, button: String },
    OpenPanel { window: u32, title: String, files: bool },
    SavePanel { window: u32, name: String },
    Copy { text: String },
    Toast { window: u32, text: String },
    Reveal { path: String },
    OpenWith { path: String, app: String },
    OpenUrl { url: String },
    Trash { paths: Vec<String> },
    NewWindow { window: u32, frame: String },
    FocusWindow { window: u32 },
    CloseWindow { window: u32 },
    Perform { window: u32, what: String, arg: String },
    Quit,
}

#[uniffi::remote(Enum)]
pub enum Answer {
    None,
    Button(u32),
    Words(Vec<String>),
}

/// Something for the shell to do: nothing but drawing again when `op` is none.
#[derive(uniffi::Record)]
pub struct Act {
    pub id: Option<u64>,
    pub op: Option<ShellOp>,
}

#[derive(uniffi::Record)]
pub struct CommandState {
    pub enabled: bool,
    pub on: bool,
    /// When it isn't called as in the menu.
    pub title: String,
}

/// Rows of the page, and the file the first of them belongs to.
#[derive(uniffi::Record)]
pub struct PageRows {
    pub first: u32,
    pub rows: Vec<RowView>,
    /// The strip of the file whose lines are at the top; none when it is
    /// seen itself.
    pub over: Option<RowView>,
    pub over_row: u32,
    /// Where that file ends.
    pub until: f64,
}

/// What the core needs of the shell while it works.
#[uniffi::export(with_foreign)]
pub trait Shell: Send + Sync {
    /// Something is ready: call `pump` on the main thread. Comes from any.
    fn wake(&self);
}

fn acts(d: Vec<Do>) -> Vec<Act> {
    d.into_iter()
        .map(|d| match d {
            Do::Render => Act { id: None, op: None },
            Do::Shell(id, op) => Act { id, op: Some(op) },
        })
        .collect()
}

#[derive(uniffi::Object)]
pub struct Core {
    engine: Mutex<Engine>,
}

impl Core {
    fn engine(&self) -> MutexGuard<'_, Engine> {
        self.engine.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn send(&self, e: Event) -> Vec<Act> {
        acts(self.engine().send(e))
    }
}

#[uniffi::export]
impl Core {
    #[uniffi::constructor]
    pub fn new(support: String, shell: Arc<dyn Shell>) -> Arc<Core> {
        Arc::new(Core { engine: Mutex::new(Engine::new(Path::new(&support), Arc::new(move || shell.wake()))) })
    }

    pub fn start(&self, open: Vec<String>, languages: Vec<String>) -> Vec<Act> {
        acts(self.engine().start(open.into_iter().map(PathBuf::from).collect(), languages))
    }
    pub fn pump(&self) -> Vec<Act> {
        acts(self.engine().pump())
    }
    pub fn answer(&self, id: u64, answer: Answer) -> Vec<Act> {
        acts(self.engine().answer(id, answer))
    }
    pub fn command(&self, window: u32, id: String, arg: String) -> Vec<Act> {
        self.send(Event::Command { window, id, arg })
    }
    pub fn open(&self, window: u32, path: String) -> Vec<Act> {
        self.send(Event::Open { window, path: path.into() })
    }
    pub fn draft(&self, window: u32, subject: String, body: String) -> Vec<Act> {
        self.send(Event::Draft { window, subject, body })
    }
    /// Rows of the page that are chosen; none when the end is before the start.
    pub fn lines(&self, window: u32, from: u32, to: u32) -> Vec<Act> {
        self.send(Event::Lines { window, from: from as usize, to: to as usize })
    }
    /// Before the program ends.
    pub fn close(&self) {
        self.engine().close()
    }
    pub fn is_idle(&self) -> bool {
        self.engine().is_idle()
    }

    // ----- what to draw

    pub fn window(&self, id: u32) -> Option<WindowState> {
        window(&self.engine().model, id)
    }
    pub fn side(&self, id: u32) -> Side {
        side(&self.engine().model, id)
    }
    pub fn files(&self, id: u32, from: u32, to: u32) -> Vec<FileRow> {
        files(&self.engine().model, id, from as usize, to as usize)
    }
    pub fn log(&self, id: u32, from: u32, to: u32) -> Vec<LogRow> {
        log(&self.engine().model, id, from as usize, to as usize)
    }
    pub fn known(&self) -> Vec<KnownRow> {
        known(&self.engine().model)
    }
    /// The rows between two heights.
    pub fn page(&self, id: u32, from: f64, to: f64) -> PageRows {
        let e = self.engine();
        let mut out = PageRows { first: 0, rows: vec![], over: None, over_row: 0, until: 0.0 };
        let Some(p) = e.model.win(id).and_then(|w| w.page.as_ref()).filter(|p| !p.rows.is_empty()) else { return out };
        let (a, b) = (p.row_at(from.max(0.0)), p.row_at(to.max(0.0)) + 1);
        out.first = a as u32;
        out.rows = page(&e.model, id, a, b);
        if let Some((row, until)) = p.over(a) {
            out.over = page(&e.model, id, row, row + 1).pop();
            (out.over_row, out.until) = (row as u32, until as f64);
        }
        out
    }
    /// The top of a row, and of the file before or after a height.
    pub fn page_top(&self, id: u32, row: u32) -> f64 {
        self.engine().model.win(id).and_then(|w| w.page.as_ref()).map_or(0.0, |p| p.top(row as usize) as f64)
    }
    pub fn page_row(&self, id: u32, y: f64) -> u32 {
        self.engine().model.win(id).and_then(|w| w.page.as_ref()).filter(|p| !p.rows.is_empty()).map_or(0, |p| p.row_at(y.max(0.0)) as u32)
    }
    /// The rows of its files.
    pub fn page_files(&self, id: u32) -> Vec<u32> {
        self.engine().model.win(id).and_then(|w| w.page.as_ref()).map_or(vec![], |p| p.files().iter().map(|f| f.0 as u32).collect())
    }

    // ----- menus, words, settings

    pub fn menus(&self, window: u32) -> Vec<MenuItem> {
        menus::bar(&self.engine().model, window)
    }
    pub fn menu(&self, window: u32, what: String, arg: String) -> Vec<MenuItem> {
        menus::context(&self.engine().model, window, &what, &arg)
    }
    pub fn state(&self, window: u32, id: String) -> CommandState {
        let (enabled, on, title) = run::state(&self.engine().model, window, &id);
        CommandState { enabled, on, title }
    }
    pub fn settings_stamp(&self) -> u64 {
        self.engine().model.settings_stamp
    }
    pub fn settings(&self) -> String {
        self.engine().model.settings.write()
    }
    /// `3 files`
    pub fn counted(&self, files: u32) -> String {
        counted(files as usize)
    }
    pub fn words(&self) -> std::collections::HashMap<String, String> {
        tr::words()
    }
}

/// What git gets from us besides our own surroundings.
#[uniffi::export]
pub fn set_environment(all: std::collections::HashMap<String, String>) {
    dendrolith_app::git::run::set_env(all.into_iter().collect());
}
