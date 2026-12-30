//! History. A million commits have to fit, so texts lie in one string and
//! people are numbers.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use crate::graph::{Dot, Graph, Seg};
use crate::{Oid, number, run};

/// What to show the history of.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Spec {
    /// Names of branches, commits; everything when it is empty.
    pub revs: Vec<String>,
    /// Only what touched this file, also under its older names.
    pub file: String,
    /// Only commits that add or take away this text.
    pub code: String,
    /// Where the head has been.
    pub reflog: bool,
    /// Only commits made on the branch itself: what merges brought in is left
    /// out. Without names it is the current branch.
    pub own: bool,
}

impl Spec {
    /// Whether rows follow each other, so that lines make sense.
    pub fn is_whole(&self) -> bool {
        self.file.is_empty() && self.code.is_empty() && !self.reflog
    }
}

#[derive(Default)]
pub struct Log {
    pub oids: Vec<Oid>,
    pub times: Vec<i64>,
    who: Vec<u32>,
    people: Vec<(String, String)>,
    words: String,
    ends: Vec<u32>,
    pub dots: Vec<Dot>,
    segs: Vec<Seg>,
    seg_ends: Vec<u32>,
    parents: Vec<Oid>,
    parent_ends: Vec<u32>,
    /// The first of its rows are all there is.
    pub whole: bool,
    /// In a merged history: the repository of each row.
    pub from: Vec<u32>,
    /// Only what was made on the branch itself.
    pub own: bool,
}

impl Log {
    pub fn len(&self) -> usize {
        self.oids.len()
    }
    pub fn is_empty(&self) -> bool {
        self.oids.is_empty()
    }
    fn part<T>(all: &[T], ends: &[u32], i: usize) -> std::ops::Range<usize> {
        let _ = all;
        (if i == 0 { 0 } else { ends[i - 1] as usize })..ends[i] as usize
    }
    pub fn subject(&self, i: usize) -> &str {
        &self.words[Log::part(self.words.as_bytes(), &self.ends, i)]
    }
    pub fn author(&self, i: usize) -> &str {
        &self.people[self.who[i] as usize].0
    }
    pub fn mail(&self, i: usize) -> &str {
        &self.people[self.who[i] as usize].1
    }
    pub fn segs(&self, i: usize) -> &[Seg] {
        if self.seg_ends.is_empty() { &[] } else { &self.segs[Log::part(&self.segs, &self.seg_ends, i)] }
    }
    pub fn parents(&self, i: usize) -> &[Oid] {
        &self.parents[Log::part(&self.parents, &self.parent_ends, i)]
    }
    pub fn find(&self, o: Oid) -> Option<usize> {
        self.oids.iter().position(|x| *x == o)
    }

    /// Rows with this in the message, the author or the name of the commit.
    pub fn search(&self, what: &str) -> Vec<u32> {
        let low = what.to_lowercase();
        let small = low.is_ascii();
        let has = |s: &str| if small { contains(s.as_bytes(), low.as_bytes()) } else { s.to_lowercase().contains(&low) };
        let people: Vec<bool> = self.people.iter().map(|(n, m)| has(n) || has(m)).collect();
        let hex = low.len() >= 4 && low.bytes().all(|c| c.is_ascii_hexdigit());
        (0..self.len()).filter(|i| people[self.who[*i] as usize] || has(self.subject(*i)) || (hex && self.oids[*i].begins(&low))).map(|i| i as u32).collect()
    }

    /// Several histories as one, the newest first; without lines. Of those
    /// that aren't whole it ends where the first of them does: what is older
    /// has gaps still.
    pub fn merge(all: &[(u32, std::sync::Arc<Log>)]) -> Log {
        let until = all.iter().filter(|(_, l)| !l.whole).filter_map(|(_, l)| l.times.last().copied()).max().unwrap_or(i64::MIN);
        let mut order: Vec<(i64, u32, u32)> = all.iter().enumerate().flat_map(|(n, (_, l))| (0..l.len()).filter(move |i| l.times[*i] >= until).map(move |i| (l.times[i], n as u32, i as u32))).collect();
        order.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        let mut out = Reader::default();
        for (_, n, i) in order {
            let (repo, l) = &all[n as usize];
            let i = i as usize;
            out.put(l.oids[i], l.parents(i), l.times[i], l.author(i), l.mail(i), l.subject(i));
            out.log.from.push(*repo);
        }
        out.log.whole = all.iter().all(|(_, l)| l.whole);
        out.log.own = all.iter().any(|(_, l)| l.own);
        out.log
    }
}

/// Without regard to the size of ASCII letters; `low` is small already.
fn contains(s: &[u8], low: &[u8]) -> bool {
    let Some(first) = low.first() else { return true };
    if s.len() < low.len() {
        return false;
    }
    let last = s.len() - low.len();
    let mut at = 0;
    while let Some(i) = memchr::memchr2(*first, first.to_ascii_uppercase(), &s[at..=last]) {
        if s[at + i..at + i + low.len()].eq_ignore_ascii_case(low) {
            return true;
        }
        at += i + 1;
        if at > last {
            break;
        }
    }
    false
}

/// Takes commits in as git gives them out.
#[derive(Default)]
struct Reader {
    log: Log,
    graph: Option<Graph>,
    names: HashMap<(String, String), u32>,
    rest: Vec<u8>,
    seen: Option<std::collections::HashSet<Oid>>,
}

impl Reader {
    fn put(&mut self, o: Oid, parents: &[Oid], time: i64, name: &str, mail: &str, subject: &str) {
        let l = &mut self.log;
        if let Some(g) = &mut self.graph {
            // No line goes to what isn't shown. The commit itself keeps all
            // its parents: what rewrites commits looks for merges there.
            let to = if l.own { &parents[..parents.len().min(1)] } else { parents };
            l.dots.push(g.add(o, to, &mut l.segs));
            l.seg_ends.push(l.segs.len() as u32);
        }
        l.oids.push(o);
        l.times.push(time);
        l.parents.extend_from_slice(parents);
        l.parent_ends.push(l.parents.len() as u32);
        // Neighbours are often by the same person.
        let same = l.who.last().copied().filter(|w| l.people[*w as usize].0 == name && l.people[*w as usize].1 == mail);
        let who = same.unwrap_or_else(|| {
            *self.names.entry((name.to_string(), mail.to_string())).or_insert_with(|| {
                l.people.push((name.into(), mail.into()));
                l.people.len() as u32 - 1
            })
        });
        l.who.push(who);
        l.words.push_str(subject);
        l.ends.push(l.words.len() as u32);
    }

    fn line(&mut self, b: &[u8]) {
        // `git log --follow` puts a line end before a commit now and then.
        let b = b.strip_prefix(b"\n").unwrap_or(b);
        let mut f = b.splitn(6, |c| *c == 0x1f);
        let mut next = || f.next().unwrap_or_default();
        let Some(o) = Oid::read(next()) else { return };
        if let Some(s) = &mut self.seen
            && !s.insert(o)
        {
            return;
        }
        let mut parents = [Oid::NONE; 16];
        let mut n = 0;
        for p in next().split(|c| *c == b' ').filter_map(Oid::read).take(16) {
            parents[n] = p;
            n += 1;
        }
        let time = number(next());
        let (name, mail) = (String::from_utf8_lossy(next()), String::from_utf8_lossy(next()));
        let subject = String::from_utf8_lossy(next());
        self.put(o, &parents[..n], time, &name, &mail, &subject);
    }

    fn feed(&mut self, b: &[u8]) {
        let mut b = b;
        if !self.rest.is_empty() {
            let Some(z) = memchr::memchr(0, b) else { return self.rest.extend_from_slice(b) };
            let mut l = std::mem::take(&mut self.rest);
            l.extend_from_slice(&b[..z]);
            self.line(&l);
            b = &b[z + 1..];
        }
        while let Some(z) = memchr::memchr(0, b) {
            self.line(&b[..z]);
            b = &b[z + 1..];
        }
        self.rest.extend_from_slice(b);
    }
}

/// `most` 0 is all of them.
pub fn read(dir: &Path, spec: &Spec, most: usize, stop: &AtomicBool) -> Result<Log, String> {
    let count = format!("-n{most}");
    let mut a: Vec<&str> = vec!["log", "-z", if spec.reflog { "--format=%H%x1f%P%x1f%ct%x1f%an%x1f%ae%x1f%gs" } else { "--format=%H%x1f%P%x1f%ct%x1f%an%x1f%ae%x1f%s" }];
    if most > 0 {
        a.push(&count);
    }
    // Both orders are the same as long as clocks go right, so the first rows
    // stay where they are when the rest comes. Only the second waits for all.
    if most == 0 && spec.is_whole() {
        a.push("--date-order");
    }
    if spec.reflog {
        a.push("-g");
    }
    if spec.own {
        a.push("--first-parent");
    }
    let code = format!("-S{}", spec.code);
    if !spec.code.is_empty() {
        a.push(&code);
    }
    if !spec.file.is_empty() {
        a.push("--follow");
    }
    if spec.revs.is_empty() && spec.own {
        a.push("HEAD");
    } else if spec.revs.is_empty() && !spec.reflog {
        // The stash is a commit too, but nobody means it by history.
        a.extend(["--exclude=refs/stash", "--exclude=refs/notes/*", "--all", "HEAD"]);
    } else {
        a.extend(spec.revs.iter().map(|r| r.as_str()));
    }
    a.push("--");
    if !spec.file.is_empty() {
        a.push(&spec.file);
    }
    let mut r = Reader { graph: spec.is_whole().then(Graph::default), ..Reader::default() };
    r.log.own = spec.own;
    if spec.reflog {
        r.seen = Some(Default::default());
    }
    let res = run::stream(dir, &a, stop, |b| {
        r.feed(b);
        true
    });
    if let Err(e) = res {
        // Nothing has been committed yet.
        if e.contains("does not have any commits") || e.contains("bad revision 'HEAD'") || e.contains("ambiguous argument 'HEAD'") {
            return Ok(Log { whole: true, own: spec.own, ..Log::default() });
        }
        return Err(e);
    }
    let rest = std::mem::take(&mut r.rest);
    if !rest.is_empty() {
        r.line(&rest);
    }
    r.log.whole = most == 0 || r.log.len() < most;
    Ok(r.log)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_without_regard_to_size() {
        assert!(contains(b"Fix the Parser", b"parser"));
        assert!(contains(b"aab", b"ab") && !contains(b"aa", b"ab") && contains(b"", b""));
        assert!(!contains(b"ab", b"abc"));
    }

    #[test]
    fn takes_pieces_cut_anywhere() {
        let h = |c: &str| c.repeat(40);
        let all = format!("{}\x1f{}\x1f20\x1fAnn\x1fa@x\x1fSecond\0{}\x1f\x1f10\x1fBob\x1fb@x\x1fFirst\0", h("b"), h("a"), h("a"));
        for size in 1..60 {
            let mut r = Reader { graph: Some(Graph::default()), ..Reader::default() };
            for p in all.as_bytes().chunks(size) {
                r.feed(p);
            }
            let l = r.log;
            assert_eq!((l.len(), l.subject(0), l.subject(1), l.author(1), l.parents(0).len()), (2, "Second", "First", "Bob", 1));
            assert_eq!(l.search("bob"), [1]);
            assert_eq!(l.search("bbbb"), [0]);
        }
    }
}
