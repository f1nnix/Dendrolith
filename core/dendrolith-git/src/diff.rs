//! What git says of changed lines, kept as it came, with marks where what is.

use std::ops::Range;

use crate::{Oid, text};

pub const CONTEXT: u8 = b' ';
pub const ADDED: u8 = b'+';
pub const GONE: u8 = b'-';
/// `\ No newline at end of file`
pub const NO_END: u8 = b'\\';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    pub kind: u8,
    /// Numbers in the old and the new file; 0 where it isn't.
    pub old: u32,
    pub new: u32,
    /// The text in `raw`, without the sign before it and the line end.
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hunk {
    pub old: u32,
    pub old_len: u32,
    pub new: u32,
    pub new_len: u32,
    /// What git writes after the second `@@`: the function it is in.
    pub place: String,
    pub lines: Range<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct File {
    pub path: String,
    pub from: Option<String>,
    /// `A`, `D`, `M`, `R`, `C`, `T`.
    pub letter: u8,
    pub old_mode: String,
    pub new_mode: String,
    pub binary: bool,
    /// The commit of a submodule, before and after.
    pub sub: Option<(Oid, Oid)>,
    pub hunks: Range<usize>,
    pub added: u32,
    pub gone: u32,
    /// Not read, because it is too long: how many bytes.
    pub long: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Diff {
    pub raw: Vec<u8>,
    pub files: Vec<File>,
    pub hunks: Vec<Hunk>,
    pub lines: Vec<Line>,
}

impl Diff {
    pub fn bytes(&self, l: &Line) -> &[u8] {
        &self.raw[l.start as usize..l.end as usize]
    }
    pub fn text(&self, l: &Line) -> std::borrow::Cow<'_, str> {
        String::from_utf8_lossy(self.bytes(l))
    }

    /// A file git doesn't know yet: all its lines are new.
    pub fn fresh(path: &str, body: Vec<u8>) -> Diff {
        let binary = body.iter().take(8000).any(|b| *b == 0);
        let mut d = Diff { raw: body, ..Diff::default() };
        let mut f = File { path: path.into(), letter: b'A', new_mode: "100644".into(), binary, ..File::default() };
        if !binary && !d.raw.is_empty() {
            let mut at = 0;
            while at < d.raw.len() {
                let end = memchr::memchr(b'\n', &d.raw[at..]).map(|n| at + n);
                d.lines.push(Line { kind: ADDED, old: 0, new: d.lines.len() as u32 + 1, start: at as u32, end: end.unwrap_or(d.raw.len()) as u32 });
                at = end.map_or(d.raw.len(), |e| e + 1);
            }
            f.added = d.lines.len() as u32;
            if d.raw.last() != Some(&b'\n') {
                d.lines.push(Line { kind: NO_END, old: 0, new: 0, start: 0, end: 0 });
            }
            d.hunks.push(Hunk { old: 0, old_len: 0, new: 1, new_len: f.added, place: String::new(), lines: 0..d.lines.len() });
            f.hunks = 0..1;
        }
        d.files.push(f);
        d
    }

    /// Puts another one after this.
    pub fn join(&mut self, o: Diff) {
        let (r, h, l) = (self.raw.len() as u32, self.hunks.len(), self.lines.len());
        self.raw.extend(o.raw);
        self.files.extend(o.files.into_iter().map(|f| File { hunks: f.hunks.start + h..f.hunks.end + h, ..f }));
        self.hunks.extend(o.hunks.into_iter().map(|x| Hunk { lines: x.lines.start + l..x.lines.end + l, ..x }));
        self.lines.extend(o.lines.into_iter().map(|x| Line { start: x.start + r, end: x.end + r, ..x }));
    }
}

/// `"a/with \"quotes\""`, as git writes names with odd letters.
fn unquote(b: &[u8]) -> String {
    let Some(q) = b.strip_prefix(b"\"").and_then(|b| b.strip_suffix(b"\"")) else { return text(b) };
    let (mut out, mut i) = (vec![], 0);
    while i < q.len() {
        if q[i] != b'\\' || i + 1 >= q.len() {
            out.push(q[i]);
            i += 1;
            continue;
        }
        i += 1;
        match q[i] {
            b'n' => out.push(b'\n'),
            b't' => out.push(b'\t'),
            b'r' => out.push(b'\r'),
            b'0'..=b'7' if i + 2 < q.len() => {
                out.push(((q[i] - b'0') as u32 * 64 + (q[i + 1] - b'0') as u32 * 8 + (q[i + 2] - b'0') as u32) as u8);
                i += 2;
            }
            c => out.push(c),
        }
        i += 1;
    }
    text(&out)
}

/// Without `a/` or `b/`; none for `/dev/null`.
fn side(b: &[u8]) -> Option<String> {
    let s = unquote(b.strip_suffix(b"\t").unwrap_or(b));
    if s == "/dev/null" { None } else { Some(s.get(2..).unwrap_or("").to_string()) }
}

/// `diff --git a/x b/x`: when nothing else says the name, both are the same.
fn same_name(rest: &[u8]) -> String {
    if rest.starts_with(b"\"") {
        let end = rest[1..].windows(2).position(|w| w == b"\" ").map_or(rest.len(), |i| i + 2);
        return side(&rest[..end]).unwrap_or_default();
    }
    text(&rest[(rest.len() / 2 + 3).min(rest.len())..])
}

/// `-12,3 +14` and the like.
fn range(b: &[u8]) -> (u32, u32) {
    let s = std::str::from_utf8(b).unwrap_or("");
    let (a, n) = s[1.min(s.len())..].split_once(',').unwrap_or((s.get(1..).unwrap_or(""), "1"));
    (a.parse().unwrap_or(0), n.parse().unwrap_or(0))
}

pub fn parse(raw: Vec<u8>) -> Diff {
    let mut d = Diff::default();
    let (mut old, mut new, mut old_left, mut new_left) = (0u32, 0u32, 0u32, 0u32);
    let mut at = 0;
    while at < raw.len() {
        let end = memchr::memchr(b'\n', &raw[at..]).map_or(raw.len(), |n| at + n);
        let l = &raw[at..end];
        let start = at;
        at = end + 1;
        let inside = old_left > 0 || new_left > 0;
        let first = l.first().copied().unwrap_or(CONTEXT);
        if inside || (first == NO_END && !d.hunks.is_empty()) {
            let (kind, o, n) = match first {
                ADDED => (ADDED, 0, new),
                GONE => (GONE, old, 0),
                NO_END => (NO_END, 0, 0),
                _ => (CONTEXT, old, new),
            };
            if kind != ADDED && kind != NO_END {
                old += 1;
                old_left = old_left.saturating_sub(1);
            }
            if kind != GONE && kind != NO_END {
                new += 1;
                new_left = new_left.saturating_sub(1);
            }
            let f = d.files.last_mut().expect("a hunk is in a file");
            f.added += (kind == ADDED) as u32;
            f.gone += (kind == GONE) as u32;
            d.lines.push(Line { kind, old: o, new: n, start: (start + !l.is_empty() as usize) as u32, end: end as u32 });
            d.hunks.last_mut().expect("lines are in a hunk").lines.end = d.lines.len();
            continue;
        }
        if let Some(rest) = l.strip_prefix(b"diff --git ") {
            let n = d.hunks.len();
            d.files.push(File { path: same_name(rest), letter: b'M', hunks: n..n, ..File::default() });
            continue;
        }
        if let Some(rest) = l.strip_prefix(b"diff --cc ") {
            // A merge with conflicts; its lines are read from the file itself.
            let n = d.hunks.len();
            d.files.push(File { path: unquote(rest), letter: b'U', hunks: n..n, ..File::default() });
            continue;
        }
        let Some(f) = d.files.last_mut() else { continue };
        if let Some(r) = l.strip_prefix(b"@@ ") {
            let mut p = r.splitn(4, |c| *c == b' ');
            let (o, ol) = range(p.next().unwrap_or_default());
            let (n, nl) = range(p.next().unwrap_or_default());
            p.next();
            (old, new, old_left, new_left) = (o, n, ol, nl);
            let k = d.lines.len();
            d.hunks.push(Hunk { old: o, old_len: ol, new: n, new_len: nl, place: text(p.next().unwrap_or_default()), lines: k..k });
            f.hunks.end = d.hunks.len();
        } else if let Some(r) = l.strip_prefix(b"--- ") {
            if let Some(s) = side(r) {
                if f.letter == b'D' {
                    f.path = s;
                }
            }
        } else if let Some(r) = l.strip_prefix(b"+++ ") {
            if let Some(s) = side(r) {
                f.path = s;
            }
        } else if let Some(r) = l.strip_prefix(b"new file mode ") {
            (f.letter, f.new_mode) = (b'A', text(r));
        } else if let Some(r) = l.strip_prefix(b"deleted file mode ") {
            (f.letter, f.old_mode) = (b'D', text(r));
        } else if let Some(r) = l.strip_prefix(b"old mode ") {
            f.old_mode = text(r);
        } else if let Some(r) = l.strip_prefix(b"new mode ") {
            f.new_mode = text(r);
        } else if let Some(r) = l.strip_prefix(b"rename from ").or_else(|| l.strip_prefix(b"copy from ")) {
            f.letter = if l[0] == b'r' { b'R' } else { b'C' };
            f.from = Some(unquote(r));
        } else if let Some(r) = l.strip_prefix(b"rename to ").or_else(|| l.strip_prefix(b"copy to ")) {
            f.path = unquote(r);
        } else if let Some(r) = l.strip_prefix(b"index ") {
            if let Some(m) = r.split(|c| *c == b' ').nth(1) {
                f.old_mode = text(m);
                f.new_mode = f.old_mode.clone();
            }
        } else if l.starts_with(b"Binary files ") || l.starts_with(b"GIT binary patch") {
            f.binary = true;
        }
    }
    d.raw = raw;
    // A submodule is a file of one line: `Subproject commit …`.
    for f in &mut d.files {
        if f.new_mode == "160000" || f.old_mode == "160000" {
            let mut s = (Oid::NONE, Oid::NONE);
            for l in d.hunks[f.hunks.clone()].iter().flat_map(|h| &d.lines[h.lines.clone()]) {
                let b = &d.raw[l.start as usize..l.end as usize];
                let o = b.strip_prefix(b"Subproject commit ").and_then(|b| Oid::read(b.get(..64).filter(|b| b.iter().all(|c| c.is_ascii_hexdigit())).or(b.get(..40))?)).unwrap_or_default();
                match l.kind {
                    GONE => s.0 = o,
                    ADDED => s.1 = o,
                    _ => {}
                }
            }
            f.sub = Some(s);
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: &str = "diff --git a/src/a.rs b/src/a.rs\nindex 111..222 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,3 +1,4 @@ fn main\n one\n-two\n+TWO\n+more\n three\n@@ -10 +11 @@\n-x\n\\ No newline at end of file\n+y\ndiff --git a/old name b/new name\nsimilarity index 100%\nrename from old name\nrename to new name\ndiff --git a/p.png b/p.png\nnew file mode 100644\nindex 000..333\nBinary files /dev/null and b/p.png differ\n";

    #[test]
    fn reads_files_hunks_and_lines() {
        let d = parse(ONE.into());
        let f: Vec<_> = d.files.iter().map(|f| (f.path.as_str(), f.letter as char, f.added, f.gone, f.binary, f.hunks.len())).collect();
        assert_eq!(f, [("src/a.rs", 'M', 3, 2, false, 2), ("new name", 'R', 0, 0, false, 0), ("p.png", 'A', 0, 0, true, 0)]);
        assert_eq!(d.hunks[0].place, "fn main");
        let l: Vec<_> = d.lines.iter().map(|l| (l.kind as char, l.old, l.new, d.text(l).into_owned())).collect();
        assert_eq!(l[1], ('-', 2, 0, "two".into()));
        assert_eq!(l[4], (' ', 3, 4, "three".into()));
        assert_eq!((l[6].0, l[7].clone()), ('\\', ('+', 0, 11, "y".into())));
    }

    #[test]
    fn a_line_that_looks_like_a_head() {
        let d = parse("diff --git a/q b/q\nindex 1..2 100644\n--- a/q\n+++ b/q\n@@ -1,2 +1,2 @@\n--- a/x\n+++ b/x\n z\n".into());
        assert_eq!(d.lines.iter().map(|l| d.text(l).into_owned()).collect::<Vec<_>>(), ["-- a/x", "++ b/x", "z"]);
    }

    #[test]
    fn names_with_odd_letters() {
        assert_eq!(unquote(br#""a/\321\204 \"q\"""#), "a/ф \"q\"");
        assert_eq!(same_name(b"a/x y b/x y"), "x y");
    }

    #[test]
    fn a_new_file_and_two_as_one() {
        let mut d = Diff::fresh("n", b"a\nb".to_vec());
        assert_eq!((d.files[0].added, d.lines.len()), (2, 3));
        d.join(parse(ONE.into()));
        assert_eq!(d.text(&d.lines[d.hunks[d.files[1].hunks.start].lines.start]), "one");
    }
}
