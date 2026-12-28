//! Starts git.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{OnceLock, RwLock};

static EXE: OnceLock<PathBuf> = OnceLock::new();
static ENV: RwLock<Vec<(String, String)>> = RwLock::new(Vec::new());

/// Git itself. `/usr/bin/git` only looks for another one, each time.
pub fn exe() -> &'static Path {
    EXE.get_or_init(|| {
        for p in ["/opt/homebrew/bin/git", "/usr/local/bin/git"] {
            if Path::new(p).exists() {
                return p.into();
            }
        }
        if let Ok(o) = Command::new("/usr/bin/xcrun").args(["-f", "git"]).stderr(Stdio::null()).output() {
            let p = PathBuf::from(String::from_utf8_lossy(&o.stdout).trim());
            if o.status.success() && p.exists() {
                return p;
            }
        }
        "/usr/bin/git".into()
    })
}

/// What git gets from us besides our own surroundings: the person's `PATH`
/// for hooks, and who asks for a password.
pub fn set_env(all: Vec<(String, String)>) {
    *ENV.write().unwrap() = all;
}

pub fn command(dir: &Path) -> Command {
    let mut c = Command::new(exe());
    c.current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LITERAL_PATHSPECS", "1")
        .env("LC_MESSAGES", "C")
        .env("LANGUAGE", "en")
        .env("GIT_EDITOR", "true")
        .env("GIT_MERGE_AUTOEDIT", "no")
        .env_remove("LC_ALL")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if std::env::var_os("LANG").is_none() {
        c.env("LANG", "en_US.UTF-8");
    }
    for (k, v) in ENV.read().unwrap().iter() {
        c.env(k, v);
    }
    c.args(["-c", "core.quotepath=off", "-c", "color.ui=false", "-c", "log.showSignature=false"]);
    c
}

/// Asks without locking anything: nobody working in a terminal is disturbed.
pub fn ask<S: AsRef<str>>(dir: &Path, args: &[S]) -> Result<Vec<u8>, String> {
    let o = asking(dir, args).output().map_err(|e| e.to_string())?;
    if o.status.success() { Ok(o.stdout) } else { Err(said(&String::from_utf8_lossy(&o.stderr))) }
}

fn asking<S: AsRef<str>>(dir: &Path, args: &[S]) -> Command {
    let mut c = command(dir);
    c.env("GIT_OPTIONAL_LOCKS", "0").args(args.iter().map(|a| a.as_ref()));
    c
}

/// The same, given out in pieces as they come. False from `take` stops it.
pub fn stream<S: AsRef<str>>(dir: &Path, args: &[S], stop: &AtomicBool, mut take: impl FnMut(&[u8]) -> bool) -> Result<(), String> {
    let mut child = asking(dir, args).spawn().map_err(|e| e.to_string())?;
    let mut out = child.stdout.take().expect("it is piped");
    let mut buf = vec![0; 256 << 10];
    loop {
        let n = out.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        if stop.load(Ordering::Relaxed) || !take(&buf[..n]) {
            end(&mut child);
            return Ok(());
        }
    }
    let mut err = String::new();
    let _ = child.stderr.take().expect("it is piped").read_to_string(&mut err);
    if child.wait().map_err(|e| e.to_string())?.success() { Ok(()) } else { Err(said(&err)) }
}

fn end(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Out {
    pub ok: bool,
    pub code: i32,
    pub out: Vec<u8>,
    pub err: String,
}

/// Changes something. What git says of its progress is told on the way.
pub fn change(dir: &Path, args: &[String], input: Option<&[u8]>, env: &[(String, String)], stop: &AtomicBool, mut tell: impl FnMut(&str)) -> Out {
    let mut c = command(dir);
    c.args(args);
    for (k, v) in env {
        c.env(k, v);
    }
    if input.is_some() {
        c.stdin(Stdio::piped());
    }
    let mut child = match c.spawn() {
        Ok(c) => c,
        Err(e) => return Out { code: -1, err: e.to_string(), ..Out::default() },
    };
    let mut out = child.stdout.take().expect("it is piped");
    let mut err = child.stderr.take().expect("it is piped");
    let (mut all, mut words) = (vec![], vec![]);
    let over = AtomicBool::new(false);
    std::thread::scope(|s| {
        if let (Some(i), Some(mut to)) = (input, child.stdin.take()) {
            s.spawn(move || {
                let _ = to.write_all(i);
            });
        }
        let all = &mut all;
        s.spawn(move || {
            let _ = out.read_to_end(all);
        });
        // It may be silent for long, waiting for another computer.
        let (over, id) = (&over, child.id());
        let guard = s.spawn(move || {
            while !over.load(Ordering::Relaxed) {
                if stop.load(Ordering::Relaxed) {
                    // Git takes its lock files away when it is asked nicely.
                    let _ = Command::new("/bin/kill").arg(id.to_string()).status();
                    break;
                }
                std::thread::park_timeout(std::time::Duration::from_millis(50));
            }
        });
        let mut buf = [0; 4096];
        while let Ok(n) = err.read(&mut buf) {
            if n == 0 {
                break;
            }
            words.extend_from_slice(&buf[..n]);
            // The last line that is whole: `Receiving objects:  45% (…)`.
            let from = words.len().saturating_sub(400);
            if let Some(l) = String::from_utf8_lossy(&words[from..]).rsplit(['\r', '\n']).nth(1) {
                tell(l.trim());
            }
        }
        over.store(true, Ordering::Relaxed);
        guard.thread().unpark();
    });
    let status = child.wait();
    let code = status.as_ref().ok().and_then(|s| s.code()).unwrap_or(-1);
    let words = String::from_utf8_lossy(&words);
    let mut err = said(&words);
    if err.is_empty() && code != 0 {
        err = said(&String::from_utf8_lossy(&all));
    }
    Out { ok: code == 0, code, out: all, err }
}

/// Without progress, hints and the words before each line.
pub fn said(s: &str) -> String {
    let mut out: Vec<&str> = vec![];
    for l in s.split('\n') {
        let l = l.rsplit('\r').find(|p| !p.trim().is_empty()).unwrap_or("").trim_end();
        let bare = l.trim_start_matches("remote: ");
        if bare.is_empty() || l.starts_with("hint:") || (bare.contains('%') && bare.contains(" (")) {
            continue;
        }
        let l = ["fatal: ", "error: "].iter().find_map(|p| l.strip_prefix(p)).unwrap_or(l);
        if out.last() != Some(&l) {
            out.push(l);
        }
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_matters() {
        let s = "Receiving objects:  45% (9/20)\rReceiving objects: 100% (20/20), done.\nhint: try this\nfatal: not possible\nerror: other\n";
        assert_eq!(said(s), "not possible\nother");
    }

    #[test]
    fn asks_and_fails_in_words() {
        let d = tempfile::tempdir().unwrap();
        assert!(ask(d.path(), &["--version"]).unwrap().starts_with(b"git version"));
        assert!(ask(d.path(), &["log"]).unwrap_err().contains("not a git repository"));
    }
}
