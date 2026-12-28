//! A patch of only the lines that were chosen.

use crate::diff::{ADDED, CONTEXT, Diff, File, GONE, NO_END};

const NO_NEWLINE: &[u8] = b"\\ No newline at end of file\n";

/// Of one file, for `git apply`, or for `git apply --reverse` when it takes
/// lines back. None when nothing of it was chosen.
///
/// The file it is applied to has one of the two sides: a line of that side
/// that wasn't chosen is there and stays, one of the other isn't.
pub fn make(d: &Diff, f: &File, picked: impl Fn(usize) -> bool, back: bool) -> Option<Vec<u8>> {
    let (stays, goes) = if back { (ADDED, GONE) } else { (GONE, ADDED) };
    let (mut body, mut all, mut any) = (vec![], true, false);
    let mut shift = 0i64;
    for h in &d.hunks[f.hunks.clone()] {
        let (mut lines, mut old, mut new, mut some, mut kept) = (vec![], 0u32, 0u32, false, true);
        // A line that stays and has no line end: where it begins, and its text.
        let mut open: Option<(usize, usize)> = None;
        let mut last: Option<(usize, usize)> = None;
        for i in h.lines.clone() {
            let l = &d.lines[i];
            let kind = match l.kind {
                NO_END => {
                    if kept {
                        lines.extend_from_slice(NO_NEWLINE);
                        open = last.filter(|(at, _)| lines[*at] == CONTEXT);
                    }
                    continue;
                }
                CONTEXT => CONTEXT,
                k if picked(i) => {
                    some = true;
                    k
                }
                k => {
                    all = false;
                    if k == goes {
                        kept = false;
                        continue;
                    }
                    debug_assert_eq!(k, stays);
                    CONTEXT
                }
            };
            kept = true;
            // What comes after it gives it a line end: that is a change of its own.
            if kind != CONTEXT
                && let Some((at, i)) = open.take()
            {
                let body = d.bytes(&d.lines[i]);
                lines.truncate(at);
                let (first, then) = if back { (ADDED, GONE) } else { (GONE, ADDED) };
                for (k, end) in [(first, true), (then, false)] {
                    lines.push(k);
                    lines.extend_from_slice(body);
                    lines.push(b'\n');
                    if end {
                        lines.extend_from_slice(NO_NEWLINE);
                    }
                }
            }
            last = Some((lines.len(), i));
            old += (kind != ADDED) as u32;
            new += (kind != GONE) as u32;
            lines.push(kind);
            lines.extend_from_slice(d.bytes(l));
            lines.push(b'\n');
        }
        if !some {
            continue;
        }
        any = true;
        // The side the file has now keeps its numbers; the other moves with what was left out.
        let (a, b) = if back { ((h.new as i64 - shift).max(0), h.new as i64) } else { (h.old as i64, (h.old as i64 + shift).max(0)) };
        shift += new as i64 - old as i64;
        let at = |n: i64, len: u32| if len == 0 { n.max(0) } else { n.max(1) };
        body.extend_from_slice(format!("@@ -{},{old} +{},{new} @@\n", at(a, old), at(b, new)).as_bytes());
        body.extend(lines);
    }
    if !any {
        return None;
    }
    let old = f.from.as_deref().filter(|_| all).unwrap_or(&f.path);
    let (a, b) = (quote(&format!("a/{old}")), quote(&format!("b/{}", f.path)));
    let mut out = format!("diff --git {a} {b}\n").into_bytes();
    // A file that comes or goes does so only as a whole; otherwise some of it is there on both sides.
    let comes = f.letter == b'A' && (all || !back);
    let ends = f.letter == b'D' && (all || back);
    if comes {
        out.extend(format!("new file mode {}\n--- /dev/null\n+++ {b}\n", f.new_mode).bytes());
    } else if ends {
        out.extend(format!("deleted file mode {}\n--- {a}\n+++ /dev/null\n", f.old_mode).bytes());
    } else {
        out.extend(format!("--- {a}\n+++ {b}\n").bytes());
    }
    out.extend(body);
    Some(out)
}

fn quote(s: &str) -> String {
    if s.contains(['"', '\\', '\n', '\t']) { format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\t', "\\t")) } else { s.into() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::parse;

    const D: &str = "diff --git a/f b/f\nindex 1..2 100644\n--- a/f\n+++ b/f\n@@ -1,3 +1,4 @@\n one\n-two\n+TWO\n+more\n three\n";

    #[test]
    fn one_line_forward_and_back() {
        let d = parse(D.into());
        let make = |i: usize, back| String::from_utf8(make(&d, &d.files[0], |n| n == i, back).unwrap()).unwrap();
        // Only `more` is added: `two` stays.
        assert!(make(3, false).ends_with("@@ -1,3 +1,4 @@\n one\n two\n+more\n three\n"));
        // `more` is taken back from the new file, which has `TWO`.
        assert!(make(3, true).ends_with("@@ -1,3 +1,4 @@\n one\n TWO\n+more\n three\n"));
        assert!(super::make(&d, &d.files[0], |_| false, false).is_none());
    }
}
