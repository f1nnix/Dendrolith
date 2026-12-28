//! All commands, as they stand in the menus. The palette, the keys and the
//! menus are made of the same list.

use std::sync::LazyLock;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// How deep in the menus: 0 is the menu bar.
    pub depth: usize,
    pub title: &'static str,
    /// With what follows its name: `page.context 1`. Empty for a menu.
    pub id: &'static str,
    pub key: &'static str,
    /// A menu whose items are made while the program runs.
    pub list: &'static str,
}

impl Item {
    pub fn is_line(&self) -> bool {
        self.title == "-"
    }
}

static ALL: LazyLock<Vec<Item>> = LazyLock::new(|| {
    include_str!("menu.txt")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let depth = l.bytes().take_while(|b| *b == b'\t').count();
            let mut p = l.trim().split(" | ");
            let head = p.next().unwrap_or("");
            let (title, list) = head.split_once(" @").unwrap_or((head, ""));
            Item { depth, title, id: p.next().unwrap_or("").trim(), key: p.next().unwrap_or("").trim(), list }
        })
        .collect()
});

pub fn all() -> &'static [Item] {
    &ALL
}

/// The menu a command is in.
pub fn menu_of(i: usize) -> &'static str {
    ALL[..i].iter().rev().find(|x| x.depth < ALL[i].depth).map_or("", |x| x.title)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn well_formed() {
        let (mut ids, mut keys) = (HashSet::new(), HashSet::new());
        for (i, x) in all().iter().enumerate() {
            if x.is_line() || x.id.is_empty() {
                continue;
            }
            assert!(ids.insert(x.id), "{} twice", x.id);
            assert!(x.key.is_empty() || keys.insert(x.key), "{} twice", x.key);
            assert!(!menu_of(i).is_empty());
        }
        assert!(ids.len() > 70);
    }
}
