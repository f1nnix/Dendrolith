//! Menus: the one at the top, and those of the other button.

use dendrolith_git::find::Kind;
use dendrolith_git::status::What as Is;

use crate::commands;
use crate::model::*;
use crate::run::{self, commits, picked};
use crate::tr::{t, tf};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuItem {
    /// 0 is the bar itself, or the menu that was opened.
    pub depth: u32,
    pub title: String,
    /// Empty for a menu and for a line.
    pub id: String,
    pub arg: String,
    pub key: String,
    pub enabled: bool,
    pub on: bool,
    pub danger: bool,
    pub line: bool,
}

pub fn bar(m: &Model, window: u32) -> Vec<MenuItem> {
    let mut out = vec![];
    for c in commands::all() {
        let depth = c.depth as u32;
        if c.is_line() {
            out.push(MenuItem { depth, line: true, ..MenuItem::default() });
            continue;
        }
        let (enabled, on, title) = if c.id.is_empty() { (true, false, String::new()) } else { run::state(m, window, c.id) };
        let title = if title.is_empty() { t(c.title) } else { title };
        out.push(MenuItem { depth, title, id: c.id.into(), key: c.key.into(), enabled, on, ..MenuItem::default() });
        if c.list == "recent" {
            out.extend(m.known.iter().take(20).map(|k| MenuItem { depth: depth + 1, title: m.tilde(&k.path), id: "file.open-path".into(), arg: k.path.display().to_string(), enabled: true, ..MenuItem::default() }));
        }
    }
    out
}

struct Make {
    out: Vec<MenuItem>,
}

impl Make {
    fn add(&mut self, title: &str, id: &str, arg: &str) -> &mut MenuItem {
        self.said(t(title), id, arg)
    }
    fn said(&mut self, title: String, id: &str, arg: &str) -> &mut MenuItem {
        self.out.push(MenuItem { title, id: id.into(), arg: arg.into(), enabled: true, ..MenuItem::default() });
        self.out.last_mut().expect("it was just put there")
    }
    fn line(&mut self) {
        if self.out.last().is_some_and(|l| !l.line) {
            self.out.push(MenuItem { line: true, ..MenuItem::default() });
        }
    }
    fn end(mut self) -> Vec<MenuItem> {
        while self.out.last().is_some_and(|l| l.line) {
            self.out.pop();
        }
        // The keys are the same as in the menu bar.
        for x in &mut self.out {
            if let Some(c) = commands::all().iter().find(|c| !x.id.is_empty() && c.id == x.id && x.arg.is_empty()) {
                x.key = c.key.into();
            }
        }
        self.out
    }
}

/// The menu for a thing: `what` says which kind it is, `arg` which one.
pub fn context(m: &Model, window: u32, what: &str, arg: &str) -> Vec<MenuItem> {
    let Some(w) = m.win(window) else { return vec![] };
    // A row of the list is a commit, or a stash where those are listed.
    let stash = if let (Place::Stash(o), At::One(id)) = (&w.place, w.at) { format!("{id} {o}") } else { String::new() };
    let (what, arg) = if what == "commit" && !stash.is_empty() { ("stash", stash.as_str()) } else { (what, arg) };
    let mut k = Make { out: vec![] };
    let (first, name) = arg.split_once(' ').unwrap_or((arg, ""));
    let r = first.parse::<u32>().ok().and_then(|id| w.repo(id));
    let id = first;
    let here = r.and_then(|r| r.branch()).unwrap_or("HEAD").to_string();
    match (what, r) {
        ("all", _) => {
            k.add("Fetch in All", "all.fetch", "");
            k.add("Pull in All", "all.pull", "");
            k.add("Push in All", "all.push", "");
            k.line();
            k.add("Same Branch in All…", "branch.everywhere", "");
            k.add("Get Submodules", "sub.get", "").enabled = w.repos.iter().any(|r| r.empty);
            k.add("Put Submodules at Their Pins…", "sub.pins", "").enabled = w.repos.iter().any(|r| r.is_off());
            k.line();
            k.add("Refresh", "view.refresh", "");
        }
        ("repo", Some(r)) => {
            if r.empty {
                k.add("Get This Submodule", "sub.get", id);
                return k.end();
            }
            k.add("Fetch", "repo.fetch", id);
            k.add("Pull", "repo.pull", id);
            k.add("Push", "repo.push", id);
            k.line();
            match r.kind {
                Kind::Submodule => {
                    if r.branch().is_none() {
                        k.add("Get onto a Branch", "sub.attach", id);
                    }
                    if r.is_off() {
                        k.add("Take the Pin into the Parent", "sub.take", id);
                        k.add("Go Back to the Pin…", "sub.pin", id);
                    }
                    k.add("Remove Submodule…", "sub.remove", id).danger = true;
                }
                Kind::Nested => {
                    if r.parent.and_then(|p| w.repo(p)).is_some_and(|p| p.is_real()) {
                        k.add("Make It a Submodule…", "sub.adopt", id);
                        k.add("Ignore in the Parent", "sub.ignore", id);
                    }
                }
                Kind::Tree => k.add("Remove Working Copy…", "tree.remove", id).danger = true,
                _ => {}
            }
            k.line();
            k.add("New Branch…", "branch.new", id);
            k.add("Stash…", "stash.save", id).enabled = !r.entries().is_empty();
            k.add("Add Submodule…", "sub.add", id);
            k.add("Add Working Copy…", "tree.add", id);
            k.add("Add Remote…", "remote.add", id);
            k.add("Author in This Repository…", "repo.identity", id);
            k.line();
            k.add("Show in Finder", "repo.reveal", id);
            k.add("Open in Terminal", "repo.terminal", id);
            k.add("Open in Editor", "repo.editor", id);
            k.add("Copy Path", "repo.copy-path", id);
        }
        ("branch", Some(r)) => {
            let b = r.refs.as_ref().and_then(|f| f.branch(name));
            let head = b.is_some_and(|b| b.head);
            if !head {
                k.said(tf("Switch to {}", &[name]), "branch.switch", arg);
                k.said(tf("Merge into {}", &[&here]), "branch.merge", arg);
                k.said(tf("Rebase {} onto It", &[&here]), "branch.rebase", arg);
                k.line();
            }
            if head {
                k.add("Pull", "repo.pull", id);
            }
            if b.is_some_and(|b| b.upstream.is_none() || b.gone) { k.add("Publish", "branch.push", arg) } else { k.add("Push", "branch.push", arg) };
            k.add("What It Follows…", "branch.follow", arg);
            k.line();
            k.add("New Branch from It…", "branch.new", arg);
            k.add("Working Copy of It…", "tree.add", arg).enabled = !head;
            if !head {
                k.said(tf("What {} Has More", &[&here]), "branch.compare", arg);
            }
            k.line();
            k.add("Copy Name", "branch.copy", arg);
            k.add("Rename…", "branch.rename", arg);
            k.add("Delete…", "branch.delete", arg).danger = true;
        }
        ("remote-branch", Some(_)) => {
            k.add("Switch to It", "branch.switch", arg);
            k.said(tf("Merge into {}", &[&here]), "branch.merge", arg);
            k.said(tf("Rebase {} onto It", &[&here]), "branch.rebase", arg);
            k.line();
            k.add("New Branch from It…", "branch.new", arg);
            k.said(tf("What {} Has More", &[&here]), "branch.compare", arg);
            k.line();
            k.add("Copy Name", "branch.copy", arg);
            k.add("Delete at the Remote…", "branch.delete", arg).danger = true;
        }
        ("remote", Some(_)) => {
            k.add("Fetch", "repo.fetch", id);
            k.line();
            k.add("Change…", "remote.edit", arg);
            k.add("Copy Address", "remote.copy", arg);
            k.add("Remove…", "remote.remove", arg).danger = true;
        }
        ("tag", Some(_)) => {
            k.add("Check Out", "branch.switch", arg);
            k.add("New Branch from It…", "branch.new", arg);
            k.add("Push", "tag.push", arg);
            k.line();
            k.add("Copy Name", "tag.copy", arg);
            k.add("Delete…", "tag.delete", arg).danger = true;
        }
        ("stash", Some(_)) => {
            k.add("Take", "stash.pop", arg);
            k.add("Apply and Keep", "stash.apply", arg);
            k.add("Make a Branch of It…", "stash.branch", arg);
            k.line();
            k.add("Delete", "stash.drop", arg).danger = true;
        }
        ("files", Some(r)) => {
            k.add("Stage All", "file.check-repo", id).enabled = r.entries().iter().any(|e| e.unstaged());
            let out = w.without.contains(&r.id);
            k.add(if out { "Take into the Commit" } else { "Leave Out of the Commit" }, "commit.without", id);
            k.line();
            k.said(tf("Go to {}", &[&r.name]), "go.repo", id);
            k.add("Stash…", "stash.save", id);
            k.line();
            k.add("Show in Finder", "repo.reveal", id);
        }
        ("file", _) => {
            let some = picked(w);
            let all: Vec<_> = some.iter().flat_map(|(_, e)| e.iter().copied()).collect();
            if all.is_empty() {
                return vec![];
            }
            if all.iter().any(|e| e.what == Is::Conflict) {
                k.add("Take Ours", "file.ours", "");
                k.add("Take Theirs", "file.theirs", "");
                k.add("Mark as Settled", "file.toggle", "");
            } else {
                k.add(if all.iter().any(|e| e.unstaged()) { "Stage" } else { "Unstage" }, "file.toggle", "");
            }
            k.add("Discard…", "file.discard", "").danger = true;
            k.add("Stash…", "stash.save", "");
            k.line();
            if let [one] = all[..] {
                if one.what != Is::Untracked {
                    k.add("File History", "file.history", "");
                    k.add("Blame", "file.blame", "");
                    k.line();
                }
                k.add("Open File", "file.open-file", "");
                k.add("Open in Editor", "file.edit", "");
                k.add("Show in Finder", "file.reveal", "");
                k.add("Copy Path", "file.copy-path", "");
                k.line();
            }
            if all.iter().any(|e| e.what == Is::Untracked) {
                k.add("Ignore", "file.ignore", "");
                if let Some((_, ext)) = all[0].name().rsplit_once('.').filter(|(a, _)| !a.is_empty()) {
                    k.said(tf("Ignore All *.{}", &[ext]), "file.ignore-kind", "");
                }
                if !all[0].dir().is_empty() {
                    k.said(tf("Ignore the Folder {}", &[all[0].dir()]), "file.ignore-folder", "");
                }
            } else {
                k.add("Stop Tracking", "file.untrack", "");
                k.add("Export as Patch…", "file.export", "");
            }
        }
        ("commit", _) => {
            let some = commits(w);
            if some.is_empty() {
                return vec![];
            }
            let of = w.repo(some[0].0).and_then(|r| r.branch()).unwrap_or("HEAD").to_string();
            if some.len() == 1 {
                k.add("Check Out", "log.checkout", "");
                k.add("New Branch Here…", "log.branch", "");
                k.add("New Tag Here…", "log.tag", "");
                k.line();
            }
            k.said(tf("Cherry-Pick into {}", &[&of]), "log.pick", "");
            k.add("Revert", "log.revert", "");
            if some.len() == 1 {
                k.said(tf("Reset {} to Here…", &[&of]), "log.reset", "");
                k.line();
                k.add("Edit Message…", "log.reword", "");
                k.add("Move Up", "log.up", "");
                k.add("Move Down", "log.down", "");
            } else {
                k.line();
            }
            k.add("Squash into Parent", "log.squash", "");
            k.add("Drop…", "log.drop", "").danger = true;
            k.line();
            if some.len() == 1 {
                k.add("Compare with the Head", "log.compare", "");
                k.add("Export as Patch…", "log.export", "");
            }
            k.add("Copy Commit Name", "log.copy", "");
        }
        ("page", _) => {
            let Some(p) = &w.page else { return vec![] };
            let Ok(row) = arg.parse::<usize>() else { return vec![] };
            let local = p.what == crate::page::What::Local;
            if w.lines.is_some() {
                k.add("Copy", "page.copy", "");
                k.line();
            }
            if local && p.file(row).is_some() {
                let staged = p.repo(row).is_some_and(|r| r.2);
                k.add(if staged { "Unstage" } else { "Stage" }, if staged { "page.unstage" } else { "page.stage" }, arg);
                k.add("Discard…", "page.discard", arg).danger = true;
                k.line();
            }
            if let (Some(path), Some((repo, ..))) = (p.path(row), p.repo(row)) {
                let f = format!("{repo} {path}");
                k.add("File History", "file.history", &f);
                k.add("Blame", "file.blame", &f);
                k.line();
                k.add("Open File", "file.open-file", &f);
                k.add("Show in Finder", "file.reveal", &f);
                k.add("Copy Path", "file.copy-path", &f);
            }
        }
        _ => {}
    }
    k.end()
}
