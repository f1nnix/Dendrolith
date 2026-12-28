//! One commit with all it says and changes, and the changes of the folder.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use crate::diff::{self, Diff};
use crate::{Oid, number, run, text};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Commit {
    pub oid: Oid,
    pub parents: Vec<Oid>,
    pub author: String,
    pub mail: String,
    pub time: i64,
    /// Only if another person, or the same much later, committed it.
    pub committer: String,
    pub commit_mail: String,
    pub commit_time: i64,
    pub subject: String,
    pub body: String,
}

/// A diff longer than this is cut: nobody reads on, and it has to come at once.
const LONGEST: usize = 24 << 20;
/// A file nobody tracks yet is shown up to here.
const FRESH: u64 = 4 << 20;

pub fn commit(dir: &Path, rev: &str) -> Result<Commit, String> {
    let b = run::ask(dir, &["show", "-s", "-z", "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%cn%x1f%ce%x1f%ct%x1f%s%x1f%b", rev, "--"])?;
    let f: Vec<&[u8]> = b.strip_suffix(&[0]).unwrap_or(&b).splitn(10, |c| *c == 0x1f).collect();
    if f.len() < 10 {
        return Err("git said nothing of this commit".into());
    }
    Ok(Commit {
        oid: Oid::read(f[0]).unwrap_or_default(),
        parents: f[1].split(|c| *c == b' ').filter_map(Oid::read).collect(),
        author: text(f[2]),
        mail: text(f[3]),
        time: number(f[4]),
        committer: text(f[5]),
        commit_mail: text(f[6]),
        commit_time: number(f[7]),
        subject: text(f[8]),
        body: text(f[9]).trim().to_string(),
    })
}

fn limited(dir: &Path, args: &[&str], stop: &AtomicBool) -> Result<Diff, String> {
    let mut all = vec![];
    run::stream(dir, args, stop, |b| {
        all.extend_from_slice(b);
        all.len() < LONGEST
    })?;
    Ok(diff::parse(all))
}

/// What is asked of every diff.
fn how(blank: bool, context: u32) -> Vec<String> {
    let mut a: Vec<String> = ["--no-ext-diff", "--no-color", "--submodule=short", "--src-prefix=a/", "--dst-prefix=b/", "-M"].map(String::from).into();
    a.push(format!("-U{context}"));
    if blank {
        a.push("-w".into());
    }
    a
}

/// A commit against its first parent, or two of them against each other.
pub fn changes(dir: &Path, from: Option<&str>, to: &str, file: Option<&str>, blank: bool, context: u32, stop: &AtomicBool) -> Result<Diff, String> {
    let h = how(blank, context);
    let mut a = match from {
        Some(_) => vec!["diff"],
        None => vec!["show", "--format=", "--first-parent", "-m"],
    };
    a.extend(h.iter().map(|s| s.as_str()));
    a.extend(from);
    a.extend([to, "--"]);
    a.extend(file);
    limited(dir, &a, stop)
}

/// What is in the index against the head, or in the folder against the index.
pub fn local(dir: &Path, staged: bool, files: &[String], blank: bool, context: u32, stop: &AtomicBool) -> Result<Diff, String> {
    let h = how(blank, context);
    // What is inside a submodule is its own matter.
    let mut a = vec!["diff", "--ignore-submodules=dirty"];
    a.extend(h.iter().map(|s| s.as_str()));
    if staged {
        a.push("--cached");
    }
    a.push("--");
    a.extend(files.iter().map(|f| f.as_str()));
    limited(dir, &a, stop)
}

/// Files with conflicts that someone settled by hand, against the head.
pub fn settled(dir: &Path, files: &[String], blank: bool, context: u32, stop: &AtomicBool) -> Result<Diff, String> {
    let h = how(blank, context);
    let mut a = vec!["diff"];
    a.extend(h.iter().map(|s| s.as_str()));
    a.extend(["HEAD", "--"]);
    a.extend(files.iter().map(|f| f.as_str()));
    limited(dir, &a, stop)
}

/// A file nobody tracks yet.
pub fn fresh(dir: &Path, path: &str) -> Diff {
    let p = dir.join(path);
    let size = std::fs::symlink_metadata(&p).map_or(0, |m| m.len());
    if size > FRESH {
        return Diff { files: vec![diff::File { path: path.into(), letter: b'A', long: size, ..Default::default() }], ..Diff::default() };
    }
    let body = match std::fs::read_link(&p) {
        Ok(to) => to.to_string_lossy().into_owned().into_bytes(),
        Err(_) => std::fs::read(&p).unwrap_or_default(),
    };
    Diff::fresh(path, body)
}
