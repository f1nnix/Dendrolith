//! Tells which repositories change on the disk. A build writes thousands of
//! files: they are made into one word for each repository on the way.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use notify::{RecommendedWatcher, RecursiveMode, Watcher};

#[derive(Default, Clone)]
struct Known {
    /// Real folders, and the names they were asked for by.
    names: BTreeMap<PathBuf, PathBuf>,
    repos: HashSet<PathBuf>,
}

pub struct Watch {
    watcher: Option<RecommendedWatcher>,
    known: Arc<Mutex<Known>>,
}

/// Changes come in bursts: one answer for each. When they don't end, the
/// answers become rarer.
const SOON: Duration = Duration::from_millis(60);
const RARE: Duration = Duration::from_millis(1200);

/// Of what git writes for itself, only this tells of something new.
fn noise(inside: &Path) -> bool {
    let name = inside.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
    name.ends_with(".lock")
        || ["FETCH_HEAD", "COMMIT_EDITMSG", "ORIG_HEAD", "gc.pid", "gc.log", "description"].contains(&&*name)
        || inside.components().any(|c| ["objects", "logs", "hooks", "info", "lfs", "dendrolith"].iter().any(|n| c.as_os_str() == *n))
}

fn sift(k: &Known, all: &BTreeSet<PathBuf>) -> Vec<PathBuf> {
    let mut out = BTreeSet::new();
    let mut last: Option<(PathBuf, Option<PathBuf>)> = None;
    for p in all {
        let Some((real, name)) = k.names.iter().filter(|(r, _)| p.starts_with(r)).max_by_key(|(r, _)| r.as_os_str().len()) else { continue };
        let p = if real == name { p.clone() } else { name.join(p.strip_prefix(real).unwrap_or(Path::new(""))) };
        // `…/.git/…`, or the folder of git of another working copy.
        let git = p.ancestors().find(|a| a.file_name().is_some_and(|n| n == ".git"));
        if let Some(g) = git {
            let inside = p.strip_prefix(g).unwrap_or(Path::new(""));
            if inside.as_os_str().is_empty() || !noise(inside) {
                out.insert(p);
            }
            continue;
        }
        if p.file_name().is_some_and(|n| n == ".gitmodules") {
            out.insert(p.clone());
        }
        // Files of one folder follow each other.
        let dir = p.parent().unwrap_or(&p).to_path_buf();
        let repo = match &last {
            Some((d, r)) if *d == dir => r.clone(),
            _ => {
                let r = p.ancestors().find(|a| k.repos.contains(*a)).map(|a| a.to_path_buf());
                last = Some((dir, r.clone()));
                r
            }
        };
        out.extend(repo);
    }
    out.into_iter().collect()
}

impl Watch {
    pub fn new(tell: impl Fn(Vec<PathBuf>) + Send + 'static) -> Watch {
        let known: Arc<Mutex<Known>> = Arc::default();
        let (tx, rx) = mpsc::channel::<PathBuf>();
        let watcher = notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
            for p in e.map(|e| e.paths).unwrap_or_default() {
                let _ = tx.send(p);
            }
        })
        .ok();
        let k = known.clone();
        std::thread::Builder::new()
            .name("watch".into())
            .spawn(move || {
                let (mut wait, mut told) = (SOON, Instant::now());
                while let Ok(p) = rx.recv() {
                    wait = if told.elapsed() > wait * 3 { SOON } else { (wait * 3 / 2).min(RARE) };
                    let mut all = BTreeSet::from([p]);
                    std::thread::sleep(wait);
                    all.extend(rx.try_iter());
                    let now = k.lock().unwrap().clone();
                    let out = sift(&now, &all);
                    told = Instant::now();
                    if !out.is_empty() {
                        tell(out);
                    }
                }
            })
            .expect("a thread can be made");
        Watch { watcher, known }
    }

    pub fn set(&mut self, dirs: &[PathBuf], repos: &[PathBuf]) {
        let Some(w) = &mut self.watcher else { return };
        let mut names: BTreeMap<PathBuf, PathBuf> = dirs.iter().filter_map(|d| Some((std::fs::canonicalize(d).ok()?, d.clone()))).collect();
        // What lies in another one is watched with it.
        let all: Vec<PathBuf> = names.keys().cloned().collect();
        names.retain(|r, _| !all.iter().any(|o| o != r && r.starts_with(o)));
        let old = std::mem::replace(&mut *self.known.lock().unwrap(), Known { names: names.clone(), repos: repos.iter().cloned().collect() }).names;
        for d in old.keys().filter(|d| !names.contains_key(*d)) {
            let _ = w.unwatch(d);
        }
        for d in names.keys().filter(|d| !old.contains_key(*d)) {
            let _ = w.watch(d, RecursiveMode::Recursive);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_word_for_each() {
        let k = Known { names: BTreeMap::from([("/private/w".into(), "/w".into())]), repos: ["/w", "/w/sub"].map(PathBuf::from).into() };
        let all = ["/private/w/a.txt", "/private/w/b/c.txt", "/private/w/sub/x", "/private/w/.git/index", "/private/w/.git/index.lock", "/private/w/.git/objects/aa/bb", "/private/w/.git/logs/HEAD", "/private/w/.git/modules/sub/HEAD", "/other/x"];
        let out = sift(&k, &all.map(PathBuf::from).into());
        assert_eq!(out, ["/w", "/w/.git/index", "/w/.git/modules/sub/HEAD", "/w/sub"].map(PathBuf::from));
    }
}
