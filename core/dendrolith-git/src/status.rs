//! What is changed in the working copy.

use std::path::Path;

use crate::{Oid, number, run, text, zeros};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum What {
    Changed,
    Untracked,
    Conflict,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    /// Where it was, if it was renamed or copied.
    pub from: Option<String>,
    /// Git's letters: in the index, and in the folder; `.` is none.
    pub x: u8,
    pub y: u8,
    pub what: What,
    /// A repository of its own at this place. In what isn't tracked its path ends in `/`.
    pub sub: bool,
}

impl Entry {
    pub fn staged(&self) -> bool {
        self.what == What::Changed && self.x != b'.'
    }
    pub fn unstaged(&self) -> bool {
        self.what != What::Changed || self.y != b'.'
    }
    /// The one letter that says most.
    pub fn letter(&self) -> u8 {
        match self.what {
            What::Untracked => b'A',
            What::Conflict => b'U',
            What::Changed if self.x == b'.' => self.y,
            What::Changed if self.y == b'D' => b'D',
            What::Changed => self.x,
        }
    }
    pub fn name(&self) -> &str {
        self.path.trim_end_matches('/').rsplit('/').next().unwrap_or(&self.path)
    }
    pub fn dir(&self) -> &str {
        self.path.trim_end_matches('/').rsplit_once('/').map_or("", |(d, _)| d)
    }
}

/// Something begun and not finished.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Under {
    Merge,
    Rebase { done: u32, of: u32 },
    Pick,
    Revert,
    Bisect,
    Mail,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub head: Oid,
    /// None when the head is on no branch.
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub entries: Vec<Entry>,
    pub under: Option<Under>,
    /// What git would write in the message of a merge.
    pub message: String,
}

impl Status {
    pub fn conflicts(&self) -> usize {
        self.entries.iter().filter(|e| e.what == What::Conflict).count()
    }
    pub fn staged(&self) -> usize {
        self.entries.iter().filter(|e| e.staged()).count()
    }
}

pub fn read(dir: &Path, git_dir: &Path) -> Result<Status, String> {
    // Submodules are asked for themselves, all at once: git would go one after another.
    let args = ["status", "--porcelain=v2", "-z", "--branch", "--untracked-files=all", "--ignore-submodules=dirty"];
    let mut s = parse(&run::ask(dir, &args)?);
    s.under = under(git_dir);
    if s.under.is_some() {
        let m = std::fs::read_to_string(git_dir.join("MERGE_MSG")).unwrap_or_default();
        s.message = m.lines().filter(|l| !l.starts_with('#')).collect::<Vec<_>>().join("\n").trim().to_string();
    }
    Ok(s)
}

pub fn under(git: &Path) -> Option<Under> {
    let n = |p: &str| std::fs::read(git.join(p)).ok().map(|b| number(&b) as u32);
    if git.join("rebase-merge").exists() {
        return Some(Under::Rebase { done: n("rebase-merge/msgnum").unwrap_or(0), of: n("rebase-merge/end").unwrap_or(0) });
    }
    if git.join("rebase-apply").exists() {
        if git.join("rebase-apply/applying").exists() {
            return Some(Under::Mail);
        }
        return Some(Under::Rebase { done: n("rebase-apply/next").unwrap_or(0), of: n("rebase-apply/last").unwrap_or(0) });
    }
    [("MERGE_HEAD", Under::Merge), ("CHERRY_PICK_HEAD", Under::Pick), ("REVERT_HEAD", Under::Revert), ("BISECT_LOG", Under::Bisect)]
        .into_iter()
        .find(|(f, _)| git.join(f).exists())
        .map(|(_, u)| u)
}

pub fn parse(b: &[u8]) -> Status {
    let mut s = Status::default();
    let mut all = zeros(b);
    while let Some(l) = all.next() {
        match l.first() {
            Some(b'#') => {
                let l = text(&l[2..]);
                let (k, v) = l.split_once(' ').unwrap_or((&l, ""));
                match k {
                    "branch.oid" => s.head = Oid::parse(v).unwrap_or_default(),
                    "branch.head" => s.branch = (v != "(detached)").then(|| v.to_string()),
                    "branch.upstream" => s.upstream = Some(v.into()),
                    "branch.ab" => {
                        let mut n = v.split(' ').map(|n| n[1..].parse().unwrap_or(0));
                        (s.ahead, s.behind) = (n.next().unwrap_or(0), n.next().unwrap_or(0));
                    }
                    _ => {}
                }
            }
            Some(b'?') => {
                let path = text(&l[2..]);
                // With all files asked for, a folder is there only if it is a repository.
                s.entries.push(Entry { sub: path.ends_with('/'), path, from: None, x: b'.', y: b'A', what: What::Untracked });
            }
            // `1 XY sub mH mI mW hH hI path`, `2 … X100 path` and the old path after a zero.
            Some(k @ (b'1' | b'2' | b'u')) => {
                let n = match k {
                    b'1' => 9,
                    b'2' => 10,
                    _ => 11,
                };
                let f: Vec<&[u8]> = l.splitn(n, |c| *c == b' ').collect();
                if f.len() < n || f[1].len() != 2 {
                    continue;
                }
                let from = if *k == b'2' { all.next().map(text) } else { None };
                let what = if *k == b'u' { What::Conflict } else { What::Changed };
                s.entries.push(Entry { path: text(f[n - 1]), from, x: f[1][0], y: f[1][1], what, sub: f[2][0] == b'S' });
            }
            _ => {}
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_all_kinds() {
        let h = "a".repeat(40);
        let s = format!(
            "# branch.oid {h}\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -1\01 .M N... 100644 100644 100644 {h} {h} src/a b.rs\01 M. SC.. 160000 160000 160000 {h} {h} lib\02 R. N... 100644 100644 100644 {h} {h} R100 new.rs\0old.rs\0u UU N... 100644 100644 100644 100644 {h} {h} {h} both.rs\0? notes.txt\0? nested/\0"
        );
        let s = parse(s.as_bytes());
        assert_eq!((s.branch.as_deref(), s.ahead, s.behind), (Some("main"), 2, 1));
        let e: Vec<_> = s.entries.iter().map(|e| (e.path.as_str(), e.letter() as char, e.staged(), e.unstaged(), e.sub)).collect();
        assert_eq!(
            e,
            [
                ("src/a b.rs", 'M', false, true, false),
                ("lib", 'M', true, false, true),
                ("new.rs", 'R', true, false, false),
                ("both.rs", 'U', false, true, false),
                ("notes.txt", 'A', false, true, false),
                ("nested/", 'A', false, true, true)
            ]
        );
        assert_eq!(s.entries[2].from.as_deref(), Some("old.rs"));
        assert_eq!((s.entries[0].name(), s.entries[0].dir()), ("a b.rs", "src"));
        assert_eq!(s.entries[5].name(), "nested");
    }
}
