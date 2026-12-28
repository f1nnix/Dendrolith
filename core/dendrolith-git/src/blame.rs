//! Who wrote each line.

use std::collections::HashMap;
use std::path::Path;

use crate::{Oid, number, run, text};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct By {
    pub oid: Oid,
    pub author: String,
    pub time: i64,
    pub subject: String,
    /// The file's name then.
    pub file: String,
}

#[derive(Clone, Debug, Default)]
pub struct Blame {
    pub by: Vec<By>,
    /// For each line its place in `by`, and its text.
    pub lines: Vec<(u32, String)>,
}

pub fn read(dir: &Path, rev: &str, file: &str) -> Result<Blame, String> {
    let mut a = vec!["blame", "--porcelain"];
    if !rev.is_empty() {
        a.push(rev);
    }
    a.extend(["--", file]);
    Ok(parse(&run::ask(dir, &a)?))
}

pub fn parse(b: &[u8]) -> Blame {
    let mut out = Blame::default();
    let mut places: HashMap<Oid, u32> = HashMap::new();
    let mut now = 0u32;
    for l in b.split(|c| *c == b'\n') {
        if let Some(t) = l.strip_prefix(b"\t") {
            out.lines.push((now, text(t)));
            continue;
        }
        let mut p = l.splitn(2, |c| *c == b' ');
        let (k, v) = (p.next().unwrap_or_default(), p.next().unwrap_or_default());
        if let Some(o) = Oid::read(k) {
            now = *places.entry(o).or_insert_with(|| {
                out.by.push(By { oid: o, ..By::default() });
                out.by.len() as u32 - 1
            });
            continue;
        }
        let Some(by) = out.by.get_mut(now as usize) else { continue };
        match k {
            b"author" => by.author = text(v),
            b"author-time" => by.time = number(v),
            b"summary" => by.subject = text(v),
            b"filename" => by.file = text(v),
            _ => {}
        }
    }
    out
}
