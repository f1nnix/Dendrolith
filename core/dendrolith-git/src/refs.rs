//! Branches, remotes, tags, stashes.

use std::path::Path;

use crate::{Oid, number, run, text, zeros};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Branch {
    pub name: String,
    pub oid: Oid,
    pub upstream: Option<String>,
    /// It follows a branch that is no more.
    pub gone: bool,
    pub ahead: u32,
    pub behind: u32,
    pub time: i64,
    pub head: bool,
    /// The folder it is checked out in, if that is another one.
    pub tree: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tip {
    pub name: String,
    pub oid: Oid,
    pub time: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Remote {
    pub name: String,
    pub url: String,
    pub branches: Vec<Tip>,
    /// The branch a clone begins with.
    pub head: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stash {
    pub oid: Oid,
    pub time: i64,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Refs {
    pub branches: Vec<Branch>,
    pub remotes: Vec<Remote>,
    pub tags: Vec<Tip>,
    pub stashes: Vec<Stash>,
}

impl Refs {
    pub fn branch(&self, name: &str) -> Option<&Branch> {
        self.branches.iter().find(|b| b.name == name)
    }
    pub fn head(&self) -> Option<&Branch> {
        self.branches.iter().find(|b| b.head)
    }
    /// Where a branch is pushed that follows nothing yet.
    pub fn main_remote(&self) -> Option<&Remote> {
        self.remotes.iter().find(|r| r.name == "origin").or(self.remotes.first())
    }
    /// The branch everything comes together in, by what the remote says and by custom.
    pub fn main_branch(&self) -> Option<String> {
        let told = self.main_remote().and_then(|r| r.head.clone());
        told.or_else(|| ["main", "master", "trunk", "develop"].iter().find(|n| self.branch(n).is_some() || self.remotes.iter().any(|r| r.branches.iter().any(|b| b.name == **n))).map(|n| n.to_string()))
    }
}

pub fn read(dir: &Path) -> Result<Refs, String> {
    // Two questions at once; the stash is one of a few reflogs, so it is read only if it is there.
    std::thread::scope(|s| {
        let heads = s.spawn(|| {
            let f = "--format=%(refname:lstrip=2)%00%(objectname)%00%(upstream:lstrip=2)%00%(upstream:track,nobracket)%00%(committerdate:unix)%00%(HEAD)%00%(worktreepath)";
            run::ask(dir, &["for-each-ref", f, "refs/heads"])
        });
        let rest = s.spawn(|| {
            let f = "--format=%(refname)%00%(objectname)%00%(*objectname)%00%(creatordate:unix)%00%(symref:lstrip=3)";
            run::ask(dir, &["for-each-ref", f, "refs/remotes", "refs/tags", "refs/stash"])
        });
        let urls = run::ask(dir, &["config", "-z", "--get-regexp", r"^remote\..*\.url$"]).unwrap_or_default();
        let mut r = Refs { branches: branches(&heads.join().expect("it doesn't fall")?), ..Refs::default() };
        let stash = others(&mut r, &rest.join().expect("it doesn't fall")?, &urls);
        if stash {
            r.stashes = stashes(&run::ask(dir, &["stash", "list", "-z", "--format=%H%x1f%ct%x1f%gs"])?);
        }
        let here = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.into());
        for b in &mut r.branches {
            if b.tree.as_deref().is_some_and(|t| Path::new(t) == here || Path::new(t) == dir) {
                b.tree = None;
            }
        }
        Ok(r)
    })
}

fn branches(b: &[u8]) -> Vec<Branch> {
    let word = |s: &str, k: &str| s.split(", ").find_map(|p| p.strip_prefix(k)).and_then(|n| n.trim().parse().ok()).unwrap_or(0);
    b.split(|c| *c == b'\n')
        .filter_map(|l| {
            let f: Vec<&[u8]> = l.split(|c| *c == 0).collect();
            let [name, oid, up, track, time, head, tree] = f[..] else { return None };
            let track = text(track);
            Some(Branch {
                name: text(name),
                oid: Oid::read(oid)?,
                upstream: (!up.is_empty()).then(|| text(up)),
                gone: track == "gone",
                ahead: word(&track, "ahead"),
                behind: word(&track, "behind"),
                time: number(time),
                head: head == b"*",
                tree: (!tree.is_empty()).then(|| text(tree)),
            })
        })
        .collect()
}

/// Whether there is a stash.
fn others(r: &mut Refs, b: &[u8], urls: &[u8]) -> bool {
    for l in zeros(urls) {
        let l = text(l);
        if let Some((k, url)) = l.split_once('\n')
            && let Some(name) = k.strip_prefix("remote.").and_then(|k| k.strip_suffix(".url"))
            && !r.remotes.iter().any(|r| r.name == name)
        {
            r.remotes.push(Remote { name: name.into(), url: url.into(), ..Remote::default() });
        }
    }
    let mut stash = false;
    for l in b.split(|c| *c == b'\n') {
        let f: Vec<&[u8]> = l.split(|c| *c == 0).collect();
        let [name, oid, inner, time, to] = f[..] else { continue };
        let (name, time) = (text(name), number(time));
        let Some(oid) = Oid::read(inner).or_else(|| Oid::read(oid)) else { continue };
        if name == "refs/stash" {
            stash = true;
        } else if let Some(t) = name.strip_prefix("refs/tags/") {
            r.tags.push(Tip { name: t.into(), oid, time });
        } else if let Some(n) = name.strip_prefix("refs/remotes/") {
            // A remote may have a `/` in its name: the longest that fits.
            let Some(i) = (0..r.remotes.len()).filter(|i| n.strip_prefix(&*r.remotes[*i].name).is_some_and(|x| x.starts_with('/'))).max_by_key(|i| r.remotes[*i].name.len()) else { continue };
            let n = n[r.remotes[i].name.len() + 1..].to_string();
            if n == "HEAD" {
                let to = text(to);
                r.remotes[i].head = Some(to.split_once('/').map_or(to.clone(), |(_, b)| b.to_string())).filter(|h| !h.is_empty());
            } else {
                r.remotes[i].branches.push(Tip { name: n, oid, time });
            }
        }
    }
    // The newest first: that is the one looked for.
    r.tags.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| b.name.cmp(&a.name)));
    stash
}

fn stashes(b: &[u8]) -> Vec<Stash> {
    zeros(b)
        .filter_map(|l| {
            let mut f = l.splitn(3, |c| *c == 0x1f);
            Some(Stash { oid: Oid::read(f.next()?)?, time: number(f.next()?), text: text(f.next()?) })
        })
        .collect()
}
