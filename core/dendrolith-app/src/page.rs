//! What the content panel shows: rows of changes, of a file with its authors,
//! of a conflict. Only rows on the screen are made into text and colours.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use dendrolith_git::blame::Blame;
use dendrolith_git::conflict;
use dendrolith_git::detail::Commit;
use dendrolith_git::diff::{ADDED, CONTEXT, Diff, File, GONE, Line, NO_END};
use dendrolith_git::{Oid, words};
use dendrolith_lang::lang::{self, Lang, LangId};
use dendrolith_lang::lex;

use crate::effects::Piece;

/// Heights, from Islands' tokens: `code`, `page-strip`, `row-height`.
pub const LINE: u32 = 20;
pub const FILE: u32 = 36;
pub const PLACE: u32 = 28;
/// Between two files.
pub const GAP: u32 = 10;
/// Longer files begin folded: they are nearly always made by a program.
const LONG: u32 = 4000;
/// Letters of a line that are shown.
const WIDEST: usize = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    File { part: u32, file: u32 },
    Place { part: u32, hunk: u32, file: u32 },
    Line { part: u32, file: u32, line: u32 },
    Note { part: u32, file: u32, what: Note },
    Gap,
    /// A line of a file with conflicts, and the block it is in.
    Clash { part: u32, at: u32, line: u32, side: Side, block: u32 },
    ClashHead { part: u32, at: u32, block: u32 },
    By { line: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Note {
    Binary,
    Long,
    Renamed,
    Mode,
    Empty,
    Submodule,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Out,
    Ours,
    Base,
    Theirs,
    Mark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// The working copy: it can be staged and discarded.
    Local,
    Commit,
    Compare,
    Stash,
    Blame,
}

struct Clash {
    path: String,
    text: String,
    lines: Vec<Range<usize>>,
    blocks: Vec<conflict::Block>,
    lang: LangId,
    states: Vec<u32>,
}

struct Part {
    repo: u32,
    dir: PathBuf,
    staged: bool,
    diff: Arc<Diff>,
    clashes: Vec<Clash>,
}

pub struct Page {
    pub what: What,
    pub commit: Option<Commit>,
    parts: Vec<Part>,
    blame: Option<(Arc<Blame>, String, LangId, Vec<u32>)>,
    pub rows: Vec<Row>,
    tops: Vec<u32>,
    /// The rows of its files.
    heads: Vec<u32>,
    /// In letters.
    pub widest: u32,
    /// Of the greatest number of a line.
    pub digits: u32,
    /// Colours at the beginning of each line, found when a file is first seen.
    colours: Mutex<HashMap<(u32, u32), Arc<(Arc<Lang>, Vec<u32>, u32)>>>,
    tab: u32,
}

impl std::fmt::Debug for Page {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?} {} rows", self.what, self.rows.len())
    }
}

/// A piece of a row, in UTF-16.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    pub end: u32,
    pub kind: u8,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RowView {
    /// file, place, line, note, gap, clash, clash-head, by
    pub kind: String,
    pub top: f64,
    pub height: f32,
    pub text: String,
    pub detail: String,
    pub old: u32,
    pub new: u32,
    /// `+`, `-`, a blank; for a file its letter; for a conflict o, b, t, m.
    pub sign: String,
    pub spans: Vec<Span>,
    pub words: Vec<Span>,
    pub added: u32,
    pub gone: u32,
    pub open: bool,
    pub staged: bool,
    pub repo: u32,
    /// Of a commit in blame, and of a submodule.
    pub oid: String,
    pub time: i64,
    /// The first line by this commit.
    pub first: bool,
}

/// What a file is called on this page: for folding.
fn key(part: &Part, f: &File) -> String {
    format!("{}{}{}", part.repo, if part.staged { "+" } else { " " }, f.path)
}

impl Page {
    fn new(what: What, tab: u32) -> Page {
        Page { what, commit: None, parts: vec![], blame: None, rows: vec![], tops: vec![], heads: vec![], widest: 0, digits: 0, colours: Mutex::default(), tab }
    }

    pub fn local(pieces: Vec<Piece>, closed: &HashSet<String>, tab: u32) -> Page {
        let mut p = Page::new(What::Local, tab);
        for x in pieces {
            let clashes = x.conflicts.into_iter().map(|(path, text)| Clash::new(path, text)).collect();
            p.parts.push(Part { repo: x.repo, dir: x.dir, staged: x.staged, diff: x.diff, clashes });
        }
        p.lay(closed);
        p
    }

    pub fn commit(what: What, repo: u32, dir: PathBuf, commit: Option<Commit>, diff: Arc<Diff>, closed: &HashSet<String>, tab: u32) -> Page {
        let mut p = Page::new(what, tab);
        p.commit = commit;
        p.parts.push(Part { repo, dir, staged: false, diff, clashes: vec![] });
        p.lay(closed);
        p
    }

    pub fn blame(repo: u32, dir: PathBuf, file: String, b: Arc<Blame>, tab: u32) -> Page {
        let mut p = Page::new(What::Blame, tab);
        p.parts.push(Part { repo, dir, staged: false, diff: Arc::default(), clashes: vec![] });
        let id = lang::detect(file.rsplit('/').next(), b.lines.first().map_or("", |l| &l.1));
        let l = lang::get(id);
        let mut s = lex::FIRST;
        let states = b.lines.iter().map(|(_, t)| {
            let next = lex::advance(&l, t, s);
            std::mem::replace(&mut s, next)
        }).collect();
        p.rows = (0..b.lines.len() as u32).map(|line| Row::By { line }).collect();
        p.widest = b.lines.iter().map(|l| l.1.len()).max().unwrap_or(0).min(WIDEST) as u32;
        p.digits = digits(b.lines.len() as u32);
        p.blame = Some((b, file, id, states));
        p.measure();
        p
    }

    /// The same page with other files folded.
    pub fn again(&self, closed: &HashSet<String>) -> Page {
        let mut p = Page::new(self.what, self.tab);
        p.commit = self.commit.clone();
        p.parts = self.parts.iter().map(|x| Part { repo: x.repo, dir: x.dir.clone(), staged: x.staged, diff: x.diff.clone(), clashes: x.clashes.iter().map(|c| Clash::new(c.path.clone(), c.text.clone())).collect() }).collect();
        p.blame = self.blame.clone();
        if p.blame.is_some() {
            p.rows = self.rows.clone();
            (p.widest, p.digits) = (self.widest, self.digits);
            p.measure();
        } else {
            p.lay(closed);
        }
        p
    }

    fn lay(&mut self, closed: &HashSet<String>) {
        let (mut rows, mut widest, mut most) = (vec![], 0, 0);
        for (n, part) in self.parts.iter().enumerate() {
            let part_ = n as u32;
            for (at, c) in part.clashes.iter().enumerate() {
                let (mut i, at) = (0, at as u32);
                let out = |i: usize, side, block: usize, rows: &mut Vec<Row>| rows.push(Row::Clash { part: part_, at, line: i as u32, side, block: block as u32 });
                for (k, b) in c.blocks.iter().enumerate() {
                    // Only the neighbourhood of a conflict is of interest.
                    for j in b.all.start.saturating_sub(4).max(i)..b.all.start {
                        out(j, Side::Out, k, &mut rows);
                    }
                    rows.push(Row::ClashHead { part: part_, at, block: k as u32 });
                    b.ours.clone().for_each(|j| out(j, Side::Ours, k, &mut rows));
                    b.base.iter().flat_map(|b| b.clone()).for_each(|j| out(j, Side::Base, k, &mut rows));
                    out(b.theirs.start - 1, Side::Mark, k, &mut rows);
                    b.theirs.clone().for_each(|j| out(j, Side::Theirs, k, &mut rows));
                    i = b.all.end;
                    let next = c.blocks.get(k + 1).map_or(c.lines.len(), |n| n.all.start);
                    for j in i..(i + 4).min(next) {
                        out(j, Side::Out, k, &mut rows);
                    }
                    i = (i + 4).min(next);
                }
                most = most.max(c.lines.len() as u32);
                widest = widest.max(c.lines.iter().map(|l| l.len()).max().unwrap_or(0));
            }
            for (i, f) in part.diff.files.iter().enumerate() {
                let file = i as u32;
                if !rows.is_empty() {
                    rows.push(Row::Gap);
                }
                rows.push(Row::File { part: part_, file });
                if !is_open(part, f, closed) {
                    continue;
                }
                let mut note = |what| rows.push(Row::Note { part: part_, file, what });
                if f.sub.is_some() {
                    note(Note::Submodule);
                    continue;
                }
                if f.from.is_some() {
                    note(Note::Renamed);
                }
                if f.letter == b'M' && f.old_mode != f.new_mode && !f.old_mode.is_empty() && !f.new_mode.is_empty() {
                    note(Note::Mode);
                }
                if f.long > 0 {
                    note(Note::Long);
                } else if f.binary {
                    note(Note::Binary);
                } else if f.hunks.is_empty() && f.from.is_none() && f.old_mode == f.new_mode || (f.hunks.is_empty() && b"AD".contains(&f.letter)) {
                    note(Note::Empty);
                }
                for h in f.hunks.clone() {
                    let x = &part.diff.hunks[h];
                    rows.push(Row::Place { part: part_, hunk: h as u32, file });
                    for l in x.lines.clone() {
                        rows.push(Row::Line { part: part_, file, line: l as u32 });
                        let l = &part.diff.lines[l];
                        widest = widest.max((l.end - l.start) as usize);
                        most = most.max(l.old).max(l.new);
                    }
                }
            }
        }
        self.rows = rows;
        self.widest = widest.min(WIDEST) as u32;
        self.digits = digits(most);
        self.measure();
    }

    fn measure(&mut self) {
        let mut y = 0;
        self.tops = Vec::with_capacity(self.rows.len() + 1);
        for r in &self.rows {
            self.tops.push(y);
            y += match r {
                Row::File { .. } => FILE,
                Row::Place { .. } | Row::ClashHead { .. } | Row::Note { .. } => PLACE,
                Row::Gap => GAP,
                _ => LINE,
            };
        }
        self.tops.push(y);
        self.heads = (0..self.rows.len() as u32).filter(|i| matches!(self.rows[*i as usize], Row::File { .. })).collect();
    }

    pub fn height(&self) -> u32 {
        self.tops.last().copied().unwrap_or(0)
    }
    /// The row at a height.
    pub fn row_at(&self, y: f64) -> usize {
        let y = y.max(0.0) as u32;
        self.tops.partition_point(|t| *t <= y).saturating_sub(1).min(self.rows.len().saturating_sub(1))
    }

    pub fn top(&self, row: usize) -> u32 {
        self.tops.get(row).copied().unwrap_or_else(|| self.height())
    }
    /// The strip of the file a row is in, and where that file ends.
    pub fn over(&self, row: usize) -> Option<(usize, u32)> {
        let n = self.heads.partition_point(|h| *h as usize <= row);
        let head = *self.heads.get(n.checked_sub(1)?)? as usize;
        let end = self.heads.get(n).map_or(self.height(), |h| self.top(*h as usize));
        Some((head, end))
    }

    pub fn repo(&self, row: usize) -> Option<(u32, &PathBuf, bool)> {
        let n = match *self.rows.get(row)? {
            Row::File { part, .. } | Row::Place { part, .. } | Row::Line { part, .. } | Row::Note { part, .. } | Row::Clash { part, .. } | Row::ClashHead { part, .. } => part,
            Row::By { .. } => 0,
            Row::Gap => return None,
        };
        self.parts.get(n as usize).map(|p| (p.repo, &p.dir, p.staged))
    }

    /// The file a row belongs to.
    pub fn file(&self, row: usize) -> Option<&File> {
        let (part, file) = match *self.rows.get(row)? {
            Row::File { part, file } | Row::Place { part, file, .. } | Row::Line { part, file, .. } | Row::Note { part, file, .. } => (part, file),
            _ => return None,
        };
        self.parts[part as usize].diff.files.get(file as usize)
    }
    pub fn path(&self, row: usize) -> Option<&str> {
        match *self.rows.get(row)? {
            Row::Clash { part, at, .. } | Row::ClashHead { part, at, .. } => self.parts[part as usize].clashes.get(at as usize).map(|c| c.path.as_str()),
            Row::By { .. } => self.blame.as_ref().map(|b| b.1.as_str()),
            _ => self.file(row).map(|f| f.path.as_str()),
        }
    }
    pub fn key(&self, row: usize) -> Option<String> {
        let Row::File { part, .. } = *self.rows.get(row)? else { return None };
        Some(key(&self.parts[part as usize], self.file(row)?))
    }
    pub fn keys(&self) -> Vec<String> {
        self.parts.iter().flat_map(|p| p.diff.files.iter().map(|f| key(p, f))).collect()
    }
    pub fn is_open(&self, row: usize, closed: &HashSet<String>) -> bool {
        let Some(Row::File { part, .. }) = self.rows.get(row) else { return false };
        self.file(row).is_some_and(|f| is_open(&self.parts[*part as usize], f, closed))
    }
    /// All files, with their rows.
    pub fn files(&self) -> Vec<(usize, &File)> {
        self.heads.iter().filter_map(|i| Some((*i as usize, self.file(*i as usize)?))).collect()
    }
    pub fn clash(&self, row: usize) -> Option<(&str, &str, usize)> {
        let Row::ClashHead { part, at, block } = *self.rows.get(row)? else { return None };
        let c = &self.parts[part as usize].clashes[at as usize];
        Some((&c.path, &c.text, block as usize))
    }
    pub fn blamed(&self, row: usize) -> Option<Oid> {
        let (Row::By { line }, Some((b, ..))) = (self.rows.get(row)?, &self.blame) else { return None };
        Some(b.by[b.lines[*line as usize].0 as usize].oid)
    }

    /// Patches of the chosen rows, one for each file: with the folder, and
    /// whether the file is staged.
    pub fn patches(&self, rows: Range<usize>, back: bool) -> Vec<(u32, PathBuf, bool, Vec<u8>)> {
        let mut lines: Vec<((u32, u32), HashSet<usize>)> = vec![];
        for r in &self.rows[rows.start.min(self.rows.len())..rows.end.min(self.rows.len())] {
            if let Row::Line { part, file, line } = *r {
                match lines.last_mut() {
                    Some((k, s)) if *k == (part, file) => _ = s.insert(line as usize),
                    _ => lines.push(((part, file), HashSet::from([line as usize]))),
                }
            }
        }
        lines
            .into_iter()
            .filter_map(|((p, f), some)| {
                let part = &self.parts[p as usize];
                let patch = dendrolith_git::patch::make(&part.diff, &part.diff.files[f as usize], |l| some.contains(&l), back)?;
                Some((part.repo, part.dir.clone(), part.staged, patch))
            })
            .collect()
    }

    /// The rows of the place one is in.
    pub fn place(&self, row: usize) -> Range<usize> {
        let same = |r: &Row| matches!(r, Row::Line { .. });
        let start = (0..=row.min(self.rows.len().saturating_sub(1))).rev().find(|i| !same(&self.rows[*i])).unwrap_or(0);
        let end = (start + 1..self.rows.len()).find(|i| !same(&self.rows[*i])).unwrap_or(self.rows.len());
        start..end
    }

    /// The text of the chosen rows, without signs.
    pub fn text(&self, rows: Range<usize>) -> String {
        let mut out = String::new();
        for r in &self.rows[rows.start.min(self.rows.len())..rows.end.min(self.rows.len())] {
            match *r {
                Row::Line { part, line, .. } => {
                    let d = &self.parts[part as usize].diff;
                    if d.lines[line as usize].kind != NO_END {
                        out += &d.text(&d.lines[line as usize]);
                        out.push('\n');
                    }
                }
                Row::Clash { part, at, line, .. } => {
                    let c = &self.parts[part as usize].clashes[at as usize];
                    out += &c.text[c.lines[line as usize].clone()];
                    out.push('\n');
                }
                Row::By { line } => {
                    if let Some((b, ..)) = &self.blame {
                        out += &b.lines[line as usize].1;
                        out.push('\n');
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// The language of a file, and the state before each line of its hunks.
    fn colours(&self, part: u32, file: u32) -> Arc<(Arc<Lang>, Vec<u32>, u32)> {
        if let Some(c) = self.colours.lock().unwrap().get(&(part, file)) {
            return c.clone();
        }
        let d = &self.parts[part as usize].diff;
        let f = &d.files[file as usize];
        let hunks = &d.hunks[f.hunks.clone()];
        let first = hunks.first().map_or(0, |h| h.lines.start);
        let start = d.lines.get(first).filter(|l| l.old.max(l.new) == 1).map(|l| d.text(l).into_owned()).unwrap_or_default();
        let l = lang::get(lang::detect(f.path.rsplit('/').next(), &start));
        let mut states = vec![];
        for h in hunks {
            let top = if h.old <= 1 && h.new <= 1 { lex::FIRST } else { 0 };
            let (mut old, mut new) = (top, top);
            for x in &d.lines[h.lines.clone()] {
                let state = if x.kind == GONE { old } else { new };
                states.push(state);
                if x.kind == NO_END {
                    continue;
                }
                let next = lex::advance(&l, &d.text(x), state);
                if x.kind != ADDED {
                    old = if x.kind == CONTEXT && old != new { lex::advance(&l, &d.text(x), old) } else { next };
                }
                if x.kind != GONE {
                    new = next;
                }
            }
        }
        let c = Arc::new((l, states, first as u32));
        self.colours.lock().unwrap().insert((part, file), c.clone());
        c
    }

    /// Changed words of a line: it is compared with the one that stands in
    /// the same place on the other side of the change.
    fn changed(&self, d: &Diff, i: usize) -> Vec<Range<usize>> {
        let l = &d.lines[i];
        let kind = |i: usize| d.lines.get(i).map_or(0, |l| l.kind);
        if l.kind != ADDED && l.kind != GONE {
            return vec![];
        }
        // A run of gone lines and then one of added.
        let mut start = i;
        while start > 0 && [ADDED, GONE, NO_END].contains(&kind(start - 1)) && !(kind(start - 1) == ADDED && kind(start) == GONE) && d.lines[start - 1].start < l.start && i - start < 400 {
            start -= 1;
        }
        let gone: Vec<usize> = (start..d.lines.len()).take_while(|j| [GONE, NO_END].contains(&kind(*j))).filter(|j| kind(*j) == GONE).take(400).collect();
        let Some(last) = gone.last() else { return vec![] };
        let added: Vec<usize> = (last + 1..d.lines.len()).skip_while(|j| kind(*j) == NO_END).take_while(|j| kind(*j) == ADDED).take(400).collect();
        let mine = if l.kind == GONE { &gone } else { &added };
        let Some(n) = mine.iter().position(|j| *j == i) else { return vec![] };
        let (Some(a), Some(b)) = (gone.get(n), added.get(n)) else { return vec![] };
        let (a, b) = (d.text(&d.lines[*a]), d.text(&d.lines[*b]));
        words::differ(&a, &b).map(|(x, y)| if l.kind == GONE { x } else { y }).unwrap_or_default()
    }

    pub fn view(&self, i: usize, closed: &HashSet<String>) -> RowView {
        let row = self.rows[i];
        let mut v = RowView { top: self.tops[i] as f64, height: (self.tops[i + 1] - self.tops[i]) as f32, ..RowView::default() };
        if let Some((repo, _, staged)) = self.repo(i) {
            (v.repo, v.staged) = (repo, staged);
        }
        match row {
            Row::File { part, .. } => {
                let f = self.file(i).expect("it is a file");
                v.kind = "file".into();
                let (dir, name) = f.path.rsplit_once('/').unwrap_or(("", &f.path));
                (v.text, v.detail, v.sign) = (name.into(), dir.into(), (f.letter as char).into());
                (v.added, v.gone) = (f.added, f.gone);
                v.open = is_open(&self.parts[part as usize], f, closed);
            }
            Row::Place { part, hunk, .. } => {
                let h = &self.parts[part as usize].diff.hunks[hunk as usize];
                v.kind = "place".into();
                let (at, len) = if h.new_len > 0 { (h.new, h.new_len) } else { (h.old, h.old_len) };
                (v.new, v.old) = (at, at + len.saturating_sub(1));
                v.text = h.place.clone();
            }
            Row::Line { part, file, line } => {
                let d = &self.parts[part as usize].diff;
                let l: &Line = &d.lines[line as usize];
                v.kind = "line".into();
                v.sign = (l.kind as char).into();
                (v.old, v.new) = (l.old, l.new);
                if l.kind == NO_END {
                    return v;
                }
                let t = d.text(l);
                let c = self.colours(part, file);
                let state = c.1.get((line - c.2) as usize).copied().unwrap_or(0);
                self.write(&mut v, &t, &c.0, state, &self.changed(d, line as usize));
            }
            Row::Note { what, .. } => {
                let f = self.file(i).expect("it is in a file");
                v.kind = "note".into();
                (v.sign, v.detail) = match what {
                    Note::Binary => ("binary".into(), String::new()),
                    Note::Long => ("long".into(), f.long.to_string()),
                    Note::Renamed => (if f.letter == b'C' { "copied" } else { "renamed" }.into(), f.from.clone().unwrap_or_default()),
                    Note::Mode => ("mode".into(), format!("{} → {}", f.old_mode, f.new_mode)),
                    Note::Empty => ("empty".into(), String::new()),
                    Note::Submodule => {
                        let (a, b) = f.sub.unwrap_or_default();
                        let s = |o: Oid| if o.is_none() { "—".to_string() } else { o.short() };
                        ("submodule".into(), format!("{} → {}", s(a), s(b)))
                    }
                };
            }
            Row::Gap => v.kind = "gap".into(),
            Row::Clash { part, at, line, side, .. } => {
                let c = &self.parts[part as usize].clashes[at as usize];
                v.kind = "clash".into();
                v.sign = match side {
                    Side::Out => " ",
                    Side::Ours => "o",
                    Side::Base => "b",
                    Side::Theirs => "t",
                    Side::Mark => "m",
                }
                .into();
                v.new = line + 1;
                if side != Side::Mark {
                    self.write(&mut v, &c.text[c.lines[line as usize].clone()], &lang::get(c.lang), c.states[line as usize], &[]);
                }
            }
            Row::ClashHead { part, at, block } => {
                let b = &self.parts[part as usize].clashes[at as usize].blocks[block as usize];
                v.kind = "clash-head".into();
                (v.text, v.detail, v.new) = (b.our_name.clone(), b.their_name.clone(), block + 1);
            }
            Row::By { line } => {
                let Some((b, _, l, states)) = &self.blame else { return v };
                let n = line as usize;
                let by = &b.by[b.lines[n].0 as usize];
                v.kind = "by".into();
                v.new = line + 1;
                v.first = n == 0 || b.lines[n - 1].0 != b.lines[n].0;
                let author = if by.oid.is_none() { crate::tr::t("Not committed yet") } else { by.author.clone() };
                (v.detail, v.oid, v.time) = (author, by.oid.to_string(), by.time);
                self.write(&mut v, &b.lines[n].1, &lang::get(*l), states[n], &[]);
            }
        }
        v
    }

    /// The text with tabs as blanks, and its colours, in UTF-16.
    fn write(&self, v: &mut RowView, t: &str, l: &Lang, state: u32, changed: &[Range<usize>]) {
        let t = t.trim_end_matches('\r');
        let cut = t.char_indices().nth(WIDEST).map_or(t.len(), |(i, _)| i);
        let parts = lex::parts(l, t, state);
        let plain = !t[..cut].contains('\t') && t[..cut].is_ascii();
        if plain {
            v.text = t[..cut].into();
            let fit = |r: Range<usize>, kind: u8| Span { start: r.start.min(cut) as u32, end: r.end.min(cut) as u32, kind };
            v.spans = parts.spans.iter().map(|s| fit(s.start as usize..s.end as usize, s.kind as u8)).filter(|s| s.end > s.start).collect();
            v.words = changed.iter().map(|r| fit(r.clone(), 0)).filter(|s| s.end > s.start).collect();
            return;
        }
        // Where each byte is among the letters written.
        let mut at = vec![0u32; t.len() + 1];
        let (mut out, mut n) = (String::with_capacity(t.len() + 16), 0u32);
        for (i, c) in t[..cut].char_indices() {
            at[i..i + c.len_utf8()].fill(n);
            if c == '\t' {
                let w = self.tab.max(1) - n % self.tab.max(1);
                out.extend(std::iter::repeat_n(' ', w as usize));
                n += w;
            } else {
                out.push(c);
                n += c.len_utf16() as u32;
            }
        }
        at[cut..].fill(n);
        let fit = |a: usize, b: usize, kind: u8| Span { start: at[a.min(t.len())], end: at[b.min(t.len())], kind };
        v.spans = parts.spans.iter().map(|s| fit(s.start as usize, s.end as usize, s.kind as u8)).filter(|s| s.end > s.start).collect();
        v.words = changed.iter().map(|r| fit(r.start, r.end, 0)).filter(|s| s.end > s.start).collect();
        v.text = out;
    }
}

fn is_open(part: &Part, f: &File, closed: &HashSet<String>) -> bool {
    // What is long, or was made by a program, is open only when it was asked for.
    let made = f.added + f.gone > LONG || ["Cargo.lock", "package-lock.json", "yarn.lock", "pnpm-lock.yaml", "Podfile.lock", "Package.resolved"].contains(&f.path.rsplit('/').next().unwrap_or(""));
    closed.contains(&key(part, f)) == made
}

fn digits(n: u32) -> u32 {
    n.max(1).ilog10() + 1
}

impl Clash {
    fn new(path: String, text: String) -> Clash {
        let mut lines = vec![];
        let mut at = 0;
        for l in text.split_inclusive('\n') {
            lines.push(at..at + l.trim_end_matches('\n').len());
            at += l.len();
        }
        let bare: Vec<&str> = lines.iter().map(|r| &text[r.clone()]).collect();
        let blocks = conflict::find(&bare);
        let id = lang::detect(path.rsplit('/').next(), bare.first().unwrap_or(&""));
        let l = lang::get(id);
        let mut s = lex::FIRST;
        let states = bare.iter().map(|t| {
            let next = lex::advance(&l, t, s);
            std::mem::replace(&mut s, next)
        }).collect();
        Clash { path, blocks, lang: id, states, lines, text }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dendrolith_git::diff::parse;

    const D: &str = "diff --git a/src/a.rs b/src/a.rs\nindex 1..2 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,3 +1,4 @@\n fn go() {\n-\tlet old = 1;\n+\tlet new = 1;\n+\tlet ф = \"x\";\n }\n";

    fn page() -> Page {
        Page::commit(What::Commit, 1, "/r".into(), None, Arc::new(parse(D.into())), &HashSet::new(), 4)
    }

    #[test]
    fn rows_have_places_text_and_colours() {
        let (p, none) = (page(), HashSet::new());
        assert_eq!((p.rows.len(), p.height()), (7, FILE + PLACE + 5 * LINE));
        assert_eq!((p.row_at(0.0), p.row_at(FILE as f64), p.row_at((FILE + PLACE) as f64), p.row_at(1e6)), (0, 1, 2, 6));
        let v = p.view(3, &none);
        assert_eq!((v.text.as_str(), v.sign.as_str(), v.old, v.new), ("    let old = 1;", "-", 2, 0));
        assert_eq!(v.words, [Span { start: 8, end: 11, kind: 0 }]);
        assert!(v.spans.iter().any(|s| (s.start, s.end) == (4, 7)));
        let v = p.view(5, &none);
        assert_eq!(v.text.encode_utf16().count(), 16);
        assert!(v.spans.iter().any(|s| (s.start, s.end) == (12, 15)), "{:?}", v.spans);
        assert_eq!(p.text(3..5), "\tlet old = 1;\n\tlet new = 1;\n");
        assert_eq!(p.place(4), 1..7);
    }

    #[test]
    fn a_file_folds() {
        let p = page();
        let closed = HashSet::from([p.key(0).unwrap()]);
        assert_eq!(p.again(&closed).rows.len(), 1);
        assert!(!p.is_open(0, &closed) && p.is_open(0, &HashSet::new()));
    }

    #[test]
    fn conflicts_show_both_sides() {
        let t = "a\n<<<<<<< HEAD\nx\n=======\ny\n>>>>>>> topic\nb\n";
        let p = Page::local(vec![Piece { repo: 1, dir: "/r".into(), staged: false, diff: Arc::default(), conflicts: vec![("f.txt".into(), t.into())] }], &HashSet::new(), 4);
        let signs: Vec<String> = (0..p.rows.len()).map(|i| p.view(i, &HashSet::new())).map(|v| format!("{}{}", v.sign, v.text)).collect();
        assert_eq!(signs, [" a", "HEAD", "ox", "m", "ty", " b"]);
        assert_eq!(p.clash(1).unwrap().2, 0);
    }
}
