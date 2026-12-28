//! Places in a file where two sides changed the same.

use std::ops::Range;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Block {
    /// Lines of the whole thing, marks included.
    pub all: Range<usize>,
    pub ours: Range<usize>,
    pub base: Option<Range<usize>>,
    pub theirs: Range<usize>,
    /// What git writes after the marks.
    pub our_name: String,
    pub their_name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Take {
    Ours,
    Theirs,
    Both,
}

fn mark<'a>(l: &'a str, c: &str) -> Option<&'a str> {
    let r = l.strip_prefix(c)?;
    (r.is_empty() || r.starts_with(' ') || r.starts_with('\r')).then(|| r.trim())
}

pub fn find(lines: &[&str]) -> Vec<Block> {
    let mut out = vec![];
    let mut now: Option<(Block, u8)> = None;
    for (i, l) in lines.iter().enumerate() {
        if let Some(n) = mark(l, "<<<<<<<") {
            now = Some((Block { all: i..i, ours: i + 1..i + 1, our_name: n.into(), ..Block::default() }, 0));
            continue;
        }
        let Some((b, at)) = &mut now else { continue };
        if *at == 0 && mark(l, "|||||||").is_some() {
            b.ours.end = i;
            b.base = Some(i + 1..i + 1);
            *at = 1;
        } else if *at < 2 && mark(l, "=======").is_some() {
            if let (Some(r), 1) = (&mut b.base, *at) { r.end = i } else { b.ours.end = i }
            b.theirs = i + 1..i + 1;
            *at = 2;
        } else if let (2, Some(n)) = (*at, mark(l, ">>>>>>>")) {
            b.theirs.end = i;
            b.all.end = i + 1;
            b.their_name = n.into();
            out.push(now.take().expect("it is there").0);
        }
    }
    out
}

/// The text with one of its blocks settled, or with all.
pub fn settle(text: &str, which: Option<usize>, take: Take) -> String {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let bare: Vec<&str> = lines.iter().map(|l| l.trim_end_matches('\n')).collect();
    let (mut out, mut at) = (String::with_capacity(text.len()), 0);
    for (i, b) in find(&bare).iter().enumerate() {
        if which.is_some_and(|w| w != i) {
            continue;
        }
        out.extend(lines[at..b.all.start].iter().copied());
        if take != Take::Theirs {
            out.extend(lines[b.ours.clone()].iter().copied());
        }
        if take != Take::Ours {
            out.extend(lines[b.theirs.clone()].iter().copied());
        }
        at = b.all.end;
    }
    out.extend(lines[at..].iter().copied());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const T: &str = "a\n<<<<<<< HEAD\nours\n||||||| base\nold\n=======\ntheirs\nmore\n>>>>>>> topic\nb\n<<<<<<< HEAD\n=======\nx\n>>>>>>> topic\n";

    #[test]
    fn finds_and_settles() {
        let l: Vec<&str> = T.lines().collect();
        let b = find(&l);
        assert_eq!((b.len(), b[0].ours.clone(), b[0].base.clone(), b[0].theirs.clone(), b[0].their_name.as_str()), (2, 2..3, Some(4..5), 6..8, "topic"));
        assert_eq!(settle(T, None, Take::Ours), "a\nours\nb\n");
        assert_eq!(settle(T, None, Take::Both), "a\nours\ntheirs\nmore\nb\nx\n");
        assert_eq!(find(&settle(T, Some(0), Take::Theirs).lines().collect::<Vec<_>>()).len(), 1);
    }
}
