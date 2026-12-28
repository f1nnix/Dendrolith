//! Repositories inside repositories.
//!
//! A folder is walked once, by several threads, for `.git`. Each repository
//! belongs to the nearest one around it: as a submodule, which its parent
//! knows of, as one that just lies there, or as another working copy.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};

use crate::run;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Not in another one.
    Root,
    Submodule,
    /// Lies in another one that doesn't track it.
    Nested,
    /// Another working copy of a repository.
    Tree,
    /// A folder that only holds repositories.
    Folder,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub path: PathBuf,
    pub git: PathBuf,
    pub kind: Kind,
    /// Place of the parent in the list; it comes before its children.
    pub parent: Option<usize>,
    /// From the parent, or from the top.
    pub inner: String,
    pub url: String,
    /// The branch `.gitmodules` names.
    pub branch: String,
    /// A submodule that isn't there yet.
    pub empty: bool,
}

/// Folders that hold thousands of files and nobody's own repositories.
const SKIP: [&str; 14] = ["node_modules", ".build", "DerivedData", "SourcePackages", "__pycache__", ".venv", ".tox", ".gradle", ".cargo", ".Trash", ".cache", "Caches", "bower_components", ".terraform"];
const DEEPEST: usize = 14;

fn skipped(name: &str, path: &Path) -> bool {
    SKIP.contains(&name)
        || [".app", ".framework", ".xcodeproj", ".xcassets", ".photoslibrary", ".xcframework", ".bundle"].iter().any(|e| name.ends_with(e))
        // Rust's and others' folders of what was built say so themselves.
        || (name == "target" && path.join("CACHEDIR.TAG").exists())
}

/// Where `.git` really is.
pub fn git_dir(repo: &Path) -> Option<PathBuf> {
    let p = repo.join(".git");
    let m = std::fs::symlink_metadata(&p).ok()?;
    if m.is_dir() || (m.is_symlink() && p.is_dir()) {
        return p.join("HEAD").exists().then_some(p);
    }
    let s = std::fs::read_to_string(&p).ok()?;
    let to = Path::new(s.strip_prefix("gitdir:")?.trim());
    let to = if to.is_absolute() { to.to_path_buf() } else { repo.join(to) };
    std::fs::canonicalize(to).ok().filter(|g| g.join("HEAD").exists())
}

/// The outermost repository around a place, but never the home folder: many
/// keep their settings in one there.
pub fn outermost(p: &Path) -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    p.ancestors().take_while(|a| Some(*a) != home.as_deref() && a.parent().is_some()).filter(|a| git_dir(a).is_some()).last().map(|a| a.to_path_buf())
}

fn walk(root: &Path, stop: &AtomicBool) -> Vec<PathBuf> {
    let found = Mutex::new(vec![]);
    let line = Mutex::new(vec![(root.to_path_buf(), 0)]);
    let (more, busy) = (Condvar::new(), AtomicUsize::new(1));
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let mut l = line.lock().unwrap();
                    let (dir, depth): (PathBuf, usize) = loop {
                        if busy.load(Ordering::SeqCst) == 0 || stop.load(Ordering::Relaxed) {
                            more.notify_all();
                            return;
                        }
                        match l.pop() {
                            Some(d) => break d,
                            None => l = more.wait(l).unwrap(),
                        }
                    };
                    drop(l);
                    let mut inner = vec![];
                    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                        let name = e.file_name();
                        let name = name.to_string_lossy();
                        if name == ".git" {
                            found.lock().unwrap().push(dir.clone());
                            continue;
                        }
                        // Links aren't followed: they may lead round in a circle.
                        if depth < DEEPEST && e.file_type().is_ok_and(|t| t.is_dir()) && !skipped(&name, &e.path()) {
                            inner.push((e.path(), depth + 1));
                        }
                    }
                    let n = inner.len();
                    busy.fetch_add(n, Ordering::SeqCst);
                    let mut l = line.lock().unwrap();
                    l.extend(inner);
                    let left = busy.fetch_sub(1, Ordering::SeqCst) - 1;
                    drop(l);
                    if n > 1 || left == 0 {
                        more.notify_all();
                    } else if n == 1 {
                        more.notify_one();
                    }
                }
            });
        }
    });
    found.into_inner().unwrap()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Module {
    pub path: String,
    pub url: String,
    pub branch: String,
}

pub fn modules(repo: &Path) -> Vec<Module> {
    let mut out: Vec<Module> = vec![];
    for l in std::fs::read_to_string(repo.join(".gitmodules")).unwrap_or_default().lines() {
        let l = l.trim();
        if l.starts_with("[submodule") {
            out.push(Module::default());
        } else if let (Some(m), Some((k, v))) = (out.last_mut(), l.split_once('=')) {
            let v = v.trim().trim_matches('"').to_string();
            match k.trim() {
                "path" => m.path = v.trim_end_matches('/').into(),
                "url" => m.url = v,
                "branch" => m.branch = v,
                _ => {}
            }
        }
    }
    out.retain(|m| !m.path.is_empty());
    out
}

/// All repositories from this folder down, parents before their children.
pub fn find(root: &Path, stop: &AtomicBool) -> Vec<Found> {
    let mut all: BTreeMap<PathBuf, Option<PathBuf>> = walk(root, stop).into_iter().filter_map(|p| git_dir(&p).map(|g| (p, Some(g)))).collect();
    // Submodules that aren't there yet, and what they know of theirs.
    let known: BTreeMap<PathBuf, Vec<Module>> = all.keys().map(|p| (p.clone(), modules(p))).collect();
    for (p, m) in &known {
        for m in m {
            all.entry(p.join(&m.path)).or_insert(None);
        }
    }
    let mut out: Vec<Found> = vec![];
    if !all.contains_key(root) {
        out.push(Found { path: root.into(), git: PathBuf::new(), kind: Kind::Folder, parent: None, inner: String::new(), url: String::new(), branch: String::new(), empty: false });
    }
    let mut line: Vec<usize> = if out.is_empty() { vec![] } else { vec![0] };
    // Sorted by their parts, so that what is inside comes right after.
    for (p, git) in all {
        while line.last().is_some_and(|l| !p.starts_with(&out[*l].path)) {
            line.pop();
        }
        let parent = line.last().copied();
        let inner = parent.and_then(|i| p.strip_prefix(&out[i].path).ok()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let module = parent.and_then(|i| known.get(&out[i].path)).and_then(|m| m.iter().find(|m| m.path == inner));
        let kind = match (&git, parent) {
            _ if module.is_some() => Kind::Submodule,
            (Some(g), _) if g.parent().is_some_and(|g| g.ends_with("worktrees")) => Kind::Tree,
            (_, Some(i)) if out[i].kind != Kind::Folder => Kind::Nested,
            _ => Kind::Root,
        };
        let empty = git.is_none();
        line.push(out.len());
        let m = module.cloned().unwrap_or_default();
        out.push(Found { path: p, git: git.unwrap_or_default(), kind, parent, inner, url: m.url, branch: m.branch, empty });
    }
    // One that is tracked without being in `.gitmodules` is a submodule all the same.
    for i in 0..out.len() {
        let inner: Vec<(usize, String)> = (i + 1..out.len()).filter(|c| out[*c].parent == Some(i) && out[*c].kind == Kind::Nested).map(|c| (c, out[c].inner.clone())).collect();
        if inner.is_empty() || out[i].kind == Kind::Folder {
            continue;
        }
        let mut args = vec!["ls-files", "-s", "-z", "--"];
        args.extend(inner.iter().map(|(_, p)| p.as_str()));
        let said = run::ask(&out[i].path, &args).unwrap_or_default();
        for l in crate::zeros(&said).filter(|l| l.starts_with(b"160000 ")) {
            let l = crate::text(l);
            if let Some((c, _)) = l.split_once('\t').and_then(|(_, p)| inner.iter().find(|(_, x)| x == p)) {
                out[*c].kind = Kind::Submodule;
            }
        }
    }
    out
}

/// The commit the parent wants a submodule at, by its index.
pub fn pin(parent: &Path, inner: &str) -> Option<crate::Oid> {
    let b = run::ask(parent, &["ls-files", "-s", "-z", "--", inner]).ok()?;
    let l = crate::zeros(&b).find(|l| l.starts_with(b"160000 "))?;
    l.split(|c| *c == b' ').nth(1).and_then(crate::Oid::read)
}

/// How many commits are only here, and only there.
pub fn apart(dir: &Path, here: &str, there: &str) -> Option<(u32, u32)> {
    let b = run::ask(dir, &["rev-list", "--left-right", "--count", &format!("{here}...{there}"), "--"]).ok()?;
    let s = crate::text(&b);
    let mut n = s.split_whitespace().filter_map(|n| n.parse().ok());
    Some((n.next()?, n.next()?))
}
