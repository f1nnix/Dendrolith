//! Which words of a changed line are the changed ones.

use std::ops::Range;

fn pieces(s: &str) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = vec![];
    let mut last = 0u8;
    for (i, c) in s.char_indices() {
        let kind = if c.is_alphanumeric() || c == '_' { 1 } else if c.is_whitespace() { 2 } else { 3 };
        let end = i + c.len_utf8();
        match out.last_mut() {
            Some(r) if kind == last && kind != 3 => r.end = end,
            _ => out.push(i..end),
        }
        last = kind;
    }
    out
}

/// The parts that differ, in the old line and in the new one; none when the
/// lines have too little in common to be the same one.
pub fn differ(a: &str, b: &str) -> Option<(Vec<Range<usize>>, Vec<Range<usize>>)> {
    if a.len() > 2000 || b.len() > 2000 {
        return None;
    }
    let (pa, pb) = (pieces(a), pieces(b));
    let same = |i: usize, j: usize| a[pa[i].clone()] == b[pb[j].clone()];
    let head = (0..pa.len().min(pb.len())).take_while(|i| same(*i, *i)).count();
    let tail = (0..pa.len().min(pb.len()) - head).take_while(|i| same(pa.len() - 1 - i, pb.len() - 1 - i)).count();
    let (n, m) = (pa.len() - head - tail, pb.len() - head - tail);
    let (mut ka, mut kb) = (vec![false; n], vec![false; m]);
    if n * m > 0 && n * m <= 40_000 {
        // The longest row of words in both.
        let w = m + 1;
        let mut t = vec![0u16; (n + 1) * w];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                t[i * w + j] = if same(head + i, head + j) { t[(i + 1) * w + j + 1] + 1 } else { t[(i + 1) * w + j].max(t[i * w + j + 1]) };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n && j < m {
            if same(head + i, head + j) {
                (ka[i], kb[j]) = (true, true);
                (i, j) = (i + 1, j + 1);
            } else if t[(i + 1) * w + j] >= t[i * w + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    let gather = |s: &str, p: &[Range<usize>], k: &[bool]| {
        let mut out: Vec<Range<usize>> = vec![];
        for (i, r) in p[head..head + k.len()].iter().enumerate().filter(|(i, _)| !k[*i]) {
            match out.last_mut() {
                // One blank between two changed words is changed with them.
                Some(l) if l.end == r.start || (i > 0 && s[l.end..r.start].trim().is_empty()) => l.end = r.end,
                _ => out.push(r.clone()),
            }
        }
        out
    };
    let (ra, rb) = (gather(a, &pa, &ka), gather(b, &pb, &kb));
    let count = |s: &str, r: &[Range<usize>]| s.trim().chars().count() as i64 - r.iter().map(|r| s[r.clone()].chars().filter(|c| !c.is_whitespace()).count() as i64).sum::<i64>();
    let long = a.trim().chars().count().max(b.trim().chars().count()) as i64;
    (count(a, &ra).min(count(b, &rb)) * 100 >= long * 35).then_some((ra, rb))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_changed() {
        let (a, b) = ("let x = old_name(1, 2);", "let x = new_name(1, 3);");
        let (ra, rb) = differ(a, b).unwrap();
        assert_eq!(ra.iter().map(|r| &a[r.clone()]).collect::<Vec<_>>(), ["old_name", "2"]);
        assert_eq!(rb.iter().map(|r| &b[r.clone()]).collect::<Vec<_>>(), ["new_name", "3"]);
        assert!(differ("fn alpha() {", "return 12;").is_none());
        let (a, b) = differ("привет мир", "привет, мир").unwrap();
        assert!(a.is_empty() && b.len() == 1);
    }
}
