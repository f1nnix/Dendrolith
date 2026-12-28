//! One field and a list under it: commands, repositories, branches, files.

use crate::commands;
use crate::deeds::target;
use crate::model::{At, Model, Palette, PaletteRow, Win};
use crate::run::state;
use crate::tr::t;

/// How well letters fit into a name, and which of its letters they are.
pub fn fits(query: &str, name: &str) -> Option<(i32, Vec<u32>)> {
    let n: Vec<char> = name.chars().collect();
    let low: Vec<char> = n.iter().map(|c| c.to_lowercase().next().unwrap_or(*c)).collect();
    let q: Vec<char> = query.to_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
    if q.is_empty() {
        return Some((0, vec![]));
    }
    let start = |i: usize| i == 0 || !n[i - 1].is_alphanumeric() || (n[i].is_uppercase() && n[i - 1].is_lowercase());
    // A whole piece is better than letters here and there.
    let whole = low.windows(q.len()).enumerate().filter(|(_, w)| *w == &q[..]).map(|(i, _)| i).max_by_key(|i| (start(*i), std::cmp::Reverse(*i)));
    if let Some(i) = whole {
        let score = 1000 + if start(i) { 500 } else { 0 } - i as i32 - n.len() as i32 / 4;
        return Some((score, (i as u32..(i + q.len()) as u32).collect()));
    }
    let (mut at, mut score, mut hits) = (0, 0, vec![]);
    for (k, c) in q.iter().enumerate() {
        let next = (at..low.len()).filter(|i| low[*i] == *c);
        // The start of a word is taken before a nearer letter, if the rest fits.
        let first = next.clone().next()?;
        let rest = |from: usize| q[k + 1..].iter().try_fold(from, |a, c| (a..low.len()).find(|i| low[*i] == *c).map(|i| i + 1)).is_some();
        let i = next.take(200).find(|i| start(*i) && rest(*i + 1)).filter(|_| !hits.last().is_some_and(|h| *h as usize + 1 == first)).unwrap_or(first);
        score += if start(i) { 20 } else { 1 } + if hits.last().is_some_and(|h| *h as usize + 1 == i) { 15 } else { 0 };
        hits.push(i as u32);
        at = i + 1;
    }
    Some((score - n.len() as i32 / 4, hits))
}

fn best(rows: Vec<PaletteRow>, query: &str, most: usize) -> Vec<PaletteRow> {
    let mut out: Vec<(i32, usize, PaletteRow)> = rows
        .into_iter()
        .enumerate()
        .filter_map(|(i, mut r)| {
            let (score, hits) = match fits(query, &r.title) {
                Some(f) => f,
                // The menu or the folder it is in counts too, but less; and so does the English name.
                None => {
                    let menu = fits(query, &format!("{} {}", r.detail, r.title));
                    let english = || commands::all().iter().find(|c| !r.id.is_empty() && c.id == r.id && r.arg.is_empty()).and_then(|c| fits(query, c.title));
                    (menu.or_else(english)?.0 - 500, vec![])
                }
            };
            r.hits = hits;
            Some((score, i, r))
        })
        .collect();
    out.sort_by_key(|o| (-o.0, o.1));
    out.truncate(most);
    out.into_iter().map(|o| o.2).collect()
}

pub fn open(m: &mut Model, window: u32, mode: &str, query: &str) {
    if let Some(w) = m.win_mut(window) {
        w.palette = Some(Palette { mode: mode.into(), query: query.into(), ..Palette::default() });
    }
    refresh(m, window);
}

pub fn refresh(m: &mut Model, window: u32) {
    let Some((mode, query)) = m.win(window).and_then(|w| w.palette.as_ref()).map(|p| (p.mode.clone(), p.query.clone())) else { return };
    let rows = rows(m, window, &mode, &query);
    if let Some(p) = m.win_mut(window).and_then(|w| w.palette.as_mut()) {
        p.picked = p.picked.min(rows.len().saturating_sub(1));
        p.rows = rows;
    }
}

/// What the field says before anything is typed.
pub fn hint(mode: &str) -> String {
    match mode {
        "known" => t("Go to a repository"),
        "branches" => t("Switch to a branch"),
        "merge" => t("Merge into the current branch"),
        "rebase" => t("Rebase the current branch onto"),
        "delete" => t("Delete a branch"),
        "files" => t("History of a file"),
        _ => t("What to do"),
    }
}

fn row(title: String, detail: String, icon: &str, id: &str, arg: String) -> PaletteRow {
    PaletteRow { title, detail, icon: icon.into(), id: id.into(), arg, key: String::new(), hits: vec![] }
}

fn repos(m: &Model, w: &Win) -> Vec<PaletteRow> {
    w.repos
        .iter()
        .filter(|r| r.is_real() && w.at != At::One(r.id))
        .map(|r| {
            let up = r.parent.and_then(|p| w.repo(p)).map(|p| p.name.clone()).unwrap_or_default();
            let at = if r.inner.is_empty() { m.tilde(&r.path) } else { format!("{up}/{}", r.inner) };
            row(r.name.clone(), at, "repo", "go.repo", r.id.to_string())
        })
        .collect()
}

fn rows(m: &Model, window: u32, mode: &str, query: &str) -> Vec<PaletteRow> {
    let Some(w) = m.win(window) else { return vec![] };
    let few = if query.is_empty() { 1000 } else { 100 };
    match mode {
        "commands" => {
            let mut out = vec![];
            for (i, c) in commands::all().iter().enumerate() {
                if c.id.is_empty() || c.id == "palette.commands" || c.id.starts_with("edit.") {
                    continue;
                }
                let (enabled, on, title) = state(m, window, c.id);
                if enabled {
                    let title = if title.is_empty() { t(c.title) } else { title };
                    out.push(PaletteRow { key: c.key.into(), ..row(title, t(commands::menu_of(i)), if on { "on" } else { "" }, c.id, String::new()) });
                }
            }
            out.extend(repos(m, w));
            best(out, query, few)
        }
        "known" => {
            let mut out = repos(m, w);
            out.extend(m.known.iter().filter(|k| w.root.as_ref() != Some(&k.path)).map(|k| row(crate::model::name_of(&k.path), k.path.parent().map(|p| m.tilde(p)).unwrap_or_default(), "folder", "file.open-path", k.path.display().to_string())));
            best(out, query, few)
        }
        "branches" | "merge" | "rebase" | "delete" => {
            let Some(r) = target(w, "") else { return vec![] };
            let Some(refs) = &r.refs else { return vec![] };
            let id = match mode {
                "merge" => "branch.merge",
                "rebase" => "branch.rebase",
                "delete" => "branch.delete",
                _ => "branch.switch",
            };
            let mut mine: Vec<_> = refs.branches.iter().filter(|b| !b.head).collect();
            // Those that were worked on last come first.
            mine.sort_by_key(|b| std::cmp::Reverse(b.time));
            let mut out: Vec<PaletteRow> = mine.iter().map(|b| row(b.name.clone(), r.name.clone(), "branch", id, format!("{} {}", r.id, b.name))).collect();
            for x in &refs.remotes {
                for b in x.branches.iter().filter(|b| mode != "branches" || refs.branch(&b.name).is_none()) {
                    let n = format!("{}/{}", x.name, b.name);
                    out.push(row(n.clone(), r.name.clone(), "remote", id, format!("{} {n}", r.id)));
                }
            }
            best(out, query, few)
        }
        "files" => {
            let Some(p) = &w.palette else { return vec![] };
            let mut out = vec![];
            for (id, all) in &p.files {
                let Some(r) = w.repo(*id) else { continue };
                let name = |f: &str| f.rsplit('/').next().unwrap_or(f).to_string();
                // Of many thousands only those that fit are made to rows.
                for f in all.iter().filter(|f| query.is_empty() || fits(query, &name(f)).is_some() || (query.contains('/') && fits(query, f).is_some())).take(if query.is_empty() { 200 } else { 5000 }) {
                    let dir = f.rsplit_once('/').map_or("", |d| d.0);
                    let detail = if p.files.len() > 1 { format!("{} {dir}", r.name) } else { dir.to_string() };
                    out.push(row(name(f), detail, "file", "file.history", format!("{id} {f}")));
                }
            }
            best(out, query, 200)
        }
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fitting() {
        let s = |q, n| fits(q, n).map(|f| f.0).unwrap_or(-1);
        assert!(s("save", "Save As…") > s("save", "Don't Save"));
        assert!(s("sa", "Select All") > s("sa", "Uppercase a"));
        assert_eq!(fits("sa", "Select All").unwrap().1, [0, 7]);
        assert_eq!(fits("mdl", "model.rs").unwrap().1, [0, 2, 4]);
        assert!(fits("xyz", "Save").is_none());
    }
}
