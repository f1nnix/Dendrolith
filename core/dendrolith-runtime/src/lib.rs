//! Runs the app: gives it events, does what it asks for, and hands the shell
//! what only a shell can do.

mod watch;
mod work;

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crux_core::{App, Request};
use dendrolith_app::app::{Cmd, Dendrolith, Event, Start};
use dendrolith_app::effects::*;
use dendrolith_app::model::Model;

pub use dendrolith_app as app;

/// For the shell.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Render,
    /// With a number when an answer is waited for.
    Shell(Option<u64>, ShellOp),
}

enum Done {
    Ask(Request<AskOp>, Told),
    Job(Request<Job>, Did),
    Disk(Request<DiskOp>, Wrote),
    Later(Request<LaterOp>),
    Progress(u32, String),
    Changed(Vec<PathBuf>),
    Flushed,
}

type Wake = Arc<dyn Fn() + Send + Sync>;

pub struct Engine {
    pub model: Model,
    app: Dendrolith,
    live: Vec<Cmd>,
    asked: HashMap<u64, Request<ShellOp>>,
    last: u64,
    support: PathBuf,
    tx: mpsc::Sender<Done>,
    rx: mpsc::Receiver<Done>,
    /// Writes that must come one after another.
    line: mpsc::Sender<Option<Request<DiskOp>>>,
    pool: work::Pool,
    /// Folders in which something is done now, and jobs that wait for them.
    held: HashSet<PathBuf>,
    waiting: Vec<Request<Job>>,
    watch: Option<watch::Watch>,
    wake: Wake,
    /// Things that threads are at now.
    pending: usize,
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

fn write(op: &DiskOp, support: &Path) -> Wrote {
    let r = match op {
        DiskOp::Keep { name, text } => {
            // Whole or not at all.
            let (to, by) = (support.join(name), support.join(format!("{name}.saving")));
            std::fs::create_dir_all(support).and_then(|_| std::fs::write(&by, text)).and_then(|_| std::fs::rename(&by, &to))
        }
        DiskOp::Write { path, text } => std::fs::write(path, text),
        DiskOp::Append { path, line } => {
            let old = std::fs::read_to_string(path).unwrap_or_default();
            if old.lines().any(|l| l == line) {
                return Wrote::Done;
            }
            let gap = if old.is_empty() || old.ends_with('\n') { "" } else { "\n" };
            std::fs::OpenOptions::new().create(true).append(true).open(path).and_then(|mut f| writeln!(f, "{gap}{line}"))
        }
        DiskOp::Watch { .. } => Ok(()),
    };
    r.map_or_else(|e| Wrote::Failed(e.to_string()), |_| Wrote::Done)
}

/// What a job holds while it goes. Fetching changes nothing that others do.
fn holds(j: &Job) -> HashSet<PathBuf> {
    j.steps.iter().map(|s| if s.args.first().is_some_and(|a| a == "fetch") { s.dir.join(".git/fetch") } else { s.dir.clone() }).collect()
}

impl Engine {
    /// `wake` is called from any thread when there is something to `pump`.
    pub fn new(support: &Path, wake: Wake) -> Engine {
        let (tx, rx) = mpsc::channel();
        let (line, jobs) = mpsc::channel::<Option<Request<DiskOp>>>();
        let (out, ring, dir) = (tx.clone(), wake.clone(), support.to_path_buf());
        std::thread::Builder::new()
            .name("keep".into())
            .spawn(move || {
                while let Ok(job) = jobs.recv() {
                    let done = match job {
                        Some(r) => {
                            let o = write(&r.operation, &dir);
                            Done::Disk(r, o)
                        }
                        None => Done::Flushed,
                    };
                    if out.send(done).is_err() {
                        break;
                    }
                    ring();
                }
            })
            .expect("a thread can be made");
        Engine {
            model: Model::default(),
            app: Dendrolith,
            live: vec![],
            asked: HashMap::new(),
            last: 0,
            support: support.into(),
            tx,
            rx,
            line,
            pool: work::Pool::new(),
            held: HashSet::new(),
            waiting: vec![],
            watch: None,
            wake,
            pending: 0,
        }
    }

    pub fn start(&mut self, open: Vec<PathBuf>, languages: Vec<String>) -> Vec<Do> {
        let read = |n: &str| std::fs::read_to_string(self.support.join(n)).unwrap_or_default();
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
        let s = Start { settings: read("settings.json"), session: read("session.json"), open, languages, home };
        self.send(Event::Start(Box::new(s)))
    }

    pub fn send(&mut self, e: Event) -> Vec<Do> {
        let mut out = vec![];
        self.feed(e, &mut out);
        out
    }

    fn feed(&mut self, e: Event, out: &mut Vec<Do>) {
        self.model.time = now();
        let cmd = self.app.update(e, &mut self.model);
        self.live.push(cmd);
        self.settle(out);
    }

    /// Goes on until nothing more happens by itself.
    fn settle(&mut self, out: &mut Vec<Do>) {
        loop {
            let (mut effects, mut events) = (vec![], vec![]);
            for c in &mut self.live {
                effects.extend(c.effects());
                events.extend(c.events());
            }
            self.live.retain_mut(|c| !c.is_done());
            if effects.is_empty() && events.is_empty() {
                return;
            }
            for f in effects {
                self.perform(f, out);
            }
            for e in events {
                let cmd = self.app.update(e, &mut self.model);
                self.live.push(cmd);
            }
        }
    }

    fn perform(&mut self, f: Effect, out: &mut Vec<Do>) {
        let (tx, wake) = (self.tx.clone(), self.wake.clone());
        match f {
            Effect::Render(_) => {
                if !out.contains(&Do::Render) {
                    out.push(Do::Render);
                }
            }
            Effect::Shell(r) => {
                let op = r.operation.clone();
                let waits = matches!(op, ShellOp::Ask { .. } | ShellOp::Form { .. } | ShellOp::OpenPanel { .. } | ShellOp::SavePanel { .. });
                if op == ShellOp::Quit {
                    self.flush();
                }
                let id = waits.then(|| {
                    self.last += 1;
                    self.asked.insert(self.last, r);
                    self.last
                });
                out.push(Do::Shell(id, op));
            }
            Effect::Disk(mut r) => {
                if let DiskOp::Watch { dirs, repos } = &r.operation {
                    let w = self.watch.get_or_insert_with(|| {
                        watch::Watch::new(move |p| {
                            let _ = tx.send(Done::Changed(p));
                            wake();
                        })
                    });
                    w.set(dirs, repos);
                    let _ = r.resolve(Wrote::Done);
                } else {
                    self.pending += 1;
                    let _ = self.line.send(Some(r));
                }
            }
            Effect::Ask(r) => {
                self.pending += 1;
                let soon = work::is_soon(&r.operation);
                self.pool.add(
                    soon,
                    Box::new(move || {
                        let o = work::ask(&r.operation);
                        let _ = tx.send(Done::Ask(r, o));
                        wake();
                    }),
                );
            }
            Effect::Do(r) => {
                self.pending += 1;
                self.waiting.push(r);
                self.jobs();
            }
            Effect::Later(r) => {
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(r.operation.0));
                    let _ = tx.send(Done::Later(r));
                    wake();
                });
            }
        }
    }

    /// Begins every job whose folders are free. One that waits keeps later
    /// ones for the same folders behind it.
    fn jobs(&mut self) {
        let mut taken = self.held.clone();
        for r in std::mem::take(&mut self.waiting) {
            let mine = holds(&r.operation);
            let free = mine.is_disjoint(&taken);
            taken.extend(mine.iter().cloned());
            if !free {
                self.waiting.push(r);
                continue;
            }
            self.held.extend(mine);
            let (tx, wake) = (self.tx.clone(), self.wake.clone());
            std::thread::spawn(move || {
                let id = r.operation.id;
                let (from, told) = (Instant::now(), AtomicU64::new(0));
                let o = work::job(&r.operation, &|s| {
                    // Not oftener than an eye can follow.
                    let at = from.elapsed().as_millis() as u64 + 100;
                    if at - told.load(Ordering::Relaxed) >= 60 {
                        told.store(at, Ordering::Relaxed);
                        let _ = tx.send(Done::Progress(id, s.to_string()));
                        wake();
                    }
                });
                let _ = tx.send(Done::Job(r, o));
                wake();
            });
        }
    }

    /// Waits until everything that is kept is on the disk.
    pub fn flush(&mut self) {
        let _ = self.line.send(None);
        let mut others = vec![];
        while let Ok(d) = self.rx.recv_timeout(Duration::from_secs(20)) {
            if matches!(d, Done::Flushed) {
                break;
            }
            others.push(d);
        }
        for d in others {
            let _ = self.tx.send(d);
        }
    }

    /// Before the program ends: what waits to be written is written now.
    pub fn close(&mut self) {
        if self.model.keeping {
            self.send(Event::Keep);
        }
        self.flush();
    }

    /// Whether nothing is under way, besides watching and waiting.
    pub fn is_idle(&self) -> bool {
        self.pending == 0
    }

    /// Takes in what threads have finished.
    pub fn pump(&mut self) -> Vec<Do> {
        let mut out = vec![];
        while let Ok(d) = self.rx.try_recv() {
            self.model.time = now();
            if matches!(d, Done::Ask(..) | Done::Disk(..) | Done::Job(..)) {
                self.pending -= 1;
            }
            match d {
                Done::Ask(mut r, o) => _ = r.resolve(o),
                Done::Disk(mut r, o) => _ = r.resolve(o),
                Done::Later(mut r) => _ = r.resolve(()),
                Done::Job(mut r, o) => {
                    for h in holds(&r.operation) {
                        self.held.remove(&h);
                    }
                    self.jobs();
                    let _ = r.resolve(o);
                }
                Done::Progress(job, text) => {
                    self.feed(Event::Progress { job, text }, &mut out);
                    continue;
                }
                Done::Changed(p) => {
                    self.feed(Event::Changed(p), &mut out);
                    continue;
                }
                Done::Flushed => continue,
            }
            self.settle(&mut out);
        }
        out
    }

    pub fn answer(&mut self, id: u64, a: Answer) -> Vec<Do> {
        let mut out = vec![];
        if let Some(mut r) = self.asked.remove(&id) {
            let _ = r.resolve(a);
            self.settle(&mut out);
        }
        out
    }
}
