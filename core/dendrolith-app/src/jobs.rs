//! Which steps of git make up what a person asks for. Nothing is done here.

use std::collections::HashSet;
use std::path::Path;

use dendrolith_git::Oid;
use dendrolith_git::find::Kind;
use dendrolith_git::status::{Entry, Under, What};

use crate::effects::Step;
use crate::model::{Draft, Repo, Win};
use crate::settings::Settings;

/// Takes files into the index.
/// More files than this are staged as one.
const MANY: usize = 200;

pub fn stage(dir: &Path, all: &[&Entry]) -> Vec<Step> {
    let paths = all.iter().flat_map(|e| std::iter::once(e.path.as_str()).chain(e.from.as_deref().filter(|_| e.unstaged())));
    // A file on the disk for each of thousands takes seconds, one pack for all of
    // them does not; and `add` looks for each path among all the others.
    if all.len() > MANY && all.iter().all(|e| !e.path.ends_with('/')) {
        return vec![Step::new(dir, ["-c", "core.bigFileThreshold=1", "update-index", "--add", "--remove", "--replace", "-z", "--stdin"]).with(paths.map(|p| format!("{p}\0")).collect::<String>())];
    }
    vec![Step::new(dir, ["add", "-A"]).paths(paths)]
}

pub fn unstage(r: &Repo, all: &[&Entry]) -> Vec<Step> {
    let paths = all.iter().flat_map(|e| std::iter::once(e.path.as_str()).chain(e.from.as_deref()));
    // Before the first commit there is nothing to go back to.
    let born = r.status.as_ref().is_some_and(|s| !s.head.is_none());
    vec![if born { Step::new(&r.path, ["reset", "-q"]).paths(paths) } else { Step::new(&r.path, ["rm", "-r", "-q", "--cached", "--force"]).paths(paths) }]
}

/// Puts tracked files back as they were in the last commit. New ones go to
/// the Trash, which isn't git's.
pub fn discard(r: &Repo, all: &[&Entry]) -> Vec<Step> {
    let known: Vec<&&Entry> = all.iter().filter(|e| e.what != What::Untracked).collect();
    // Added and never committed: out of the index, the file itself goes to the Trash.
    let (new, old): (Vec<&&Entry>, Vec<&&Entry>) = known.into_iter().partition(|e| e.x == b'A');
    let mut out = vec![];
    if !new.is_empty() {
        out.push(Step::new(&r.path, ["rm", "-r", "-q", "--cached", "--force"]).paths(new.iter().map(|e| e.path.as_str())));
    }
    if !old.is_empty() {
        out.push(Step::new(&r.path, ["reset", "-q"]).paths(old.iter().flat_map(|e| std::iter::once(e.path.as_str()).chain(e.from.as_deref()))));
        // What was renamed is there under its new name still: the caller puts that away.
        let back = old.iter().filter(|e| !e.sub).map(|e| e.from.as_deref().unwrap_or(&e.path));
        out.push(Step::new(&r.path, ["checkout", "-q", "HEAD"]).paths(back));
        for e in old.iter().filter(|e| e.sub) {
            out.push(Step::new(&r.path, ["submodule", "update", "--init", "--", &e.path]));
        }
    }
    out
}

/// Files that are in no commit: they go to the Trash when they are discarded.
pub fn trashed<'a>(all: &[&'a Entry]) -> Vec<&'a str> {
    all.iter().filter(|e| e.what == What::Untracked || (e.what == What::Changed && (e.x == b'A' || e.x == b'R') && e.y != b'D')).map(|e| e.path.as_str()).collect()
}

/// Puts everything aside. Git cleans up after itself by `:/`, which isn't
/// understood when paths are taken by the letter.
pub fn put_aside(dir: &Path, args: Vec<String>) -> Step {
    let mut s = Step::new(dir, args);
    s.env.push(("GIT_LITERAL_PATHSPECS".into(), "0".into()));
    s
}

fn commit(dir: &Path, d: &Draft, only: &[&str]) -> Step {
    let mut a = vec!["commit", "-q", "-F", "-", "--cleanup=whitespace"];
    if d.amend {
        a.push("--amend");
    }
    if d.signoff {
        a.push("--signoff");
    }
    if d.bare {
        a.push("--no-verify");
    }
    if !only.is_empty() {
        a.extend(["--only", "--"]);
        a.extend(only);
    }
    Step::new(dir, a).with(d.text())
}

/// Which repositories a commit would go to: the deepest first, and for each
/// the submodules whose new commit it takes along.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Plan {
    pub parts: Vec<PlanPart>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct PlanPart {
    pub repo: u32,
    /// Its own files are committed, not only pointers.
    pub own: bool,
    pub takes: Vec<String>,
}

pub fn plan(w: &Win, pointers: bool) -> Plan {
    let d = w.draft();
    let mut own: HashSet<u32> = w.shown().iter().filter(|r| !w.without.contains(&r.id)).filter(|r| r.status.as_ref().is_some_and(|s| s.conflicts() == 0 && (s.staged() > 0 || s.under == Some(Under::Merge)))).map(|r| r.id).collect();
    // The last commit can be given another message without any change.
    if let (true, Some(id)) = (d.amend, w.owner()) {
        own.insert(id);
    }
    let mut all = own.clone();
    if pointers {
        for id in &own {
            let mut at = *id;
            // Up as long as each is a submodule of the next.
            while let Some(r) = w.repo(at).filter(|r| r.kind == Kind::Submodule) {
                let Some(p) = r.parent.filter(|p| !w.without.contains(p)) else { break };
                all.insert(p);
                at = p;
            }
        }
    }
    let mut parts: Vec<(usize, PlanPart)> = all
        .iter()
        .filter_map(|id| {
            let r = w.repo(*id)?;
            let mut takes: Vec<String> = w.repos.iter().filter(|c| pointers && c.parent == Some(*id) && c.kind == Kind::Submodule && all.contains(&c.id)).map(|c| c.inner.clone()).collect();
            takes.sort();
            Some((r.depth, PlanPart { repo: *id, own: own.contains(id), takes }))
        })
        .collect();
    parts.sort_by_key(|(depth, p)| (std::cmp::Reverse(*depth), p.repo));
    Plan { parts: parts.into_iter().map(|(_, p)| p).collect() }
}

/// The commits themselves. Before and after each the head is asked for, to
/// undo it by: what the app knows of it may be old.
pub fn commits(w: &Win, plan: &Plan) -> Vec<Step> {
    let d = w.draft();
    let mut out = vec![];
    for p in &plan.parts {
        let Some(r) = w.repo(p.repo) else { continue };
        let takes: Vec<&str> = p.takes.iter().map(|s| s.as_str()).collect();
        out.push(Step::new(&r.path, ["rev-parse", "-q", "--verify", "HEAD"]).or_not());
        if !takes.is_empty() {
            let mut a = vec!["add", "--"];
            a.extend(&takes);
            out.push(Step::new(&r.path, a));
        }
        if p.own {
            out.push(commit(&r.path, &d, &[]));
        } else {
            // What else is staged there wasn't asked for and stays.
            out.push(commit(&r.path, &Draft { amend: false, ..d.clone() }, &takes));
        }
        out.push(Step::new(&r.path, ["rev-parse", "HEAD"]));
    }
    out
}

/// Pushing what is ahead, the deepest first: a parent must not point at a
/// commit nobody else has.
pub fn push(r: &Repo, s: &Settings, force: bool) -> Option<Step> {
    let branch = r.branch()?;
    let refs = r.refs.as_ref()?;
    let mut a: Vec<String> = vec!["push".into(), "--progress".into()];
    if s.tags {
        a.push("--follow-tags".into());
    }
    if force {
        a.extend(["--force-with-lease".into(), "--force-if-includes".into()]);
    }
    match refs.branch(branch).and_then(|b| b.upstream.as_deref().filter(|_| !b.gone)) {
        Some(up) => {
            let (remote, to) = split(refs, up)?;
            a.extend([remote, format!("refs/heads/{branch}:refs/heads/{to}")]);
        }
        None => a.extend(["--set-upstream".into(), refs.main_remote()?.name.clone(), format!("refs/heads/{branch}")]),
    }
    Some(Step::new(&r.path, a))
}

/// `origin/topic/x` as a remote and its branch.
pub fn split(refs: &dendrolith_git::refs::Refs, up: &str) -> Option<(String, String)> {
    refs.remotes.iter().filter_map(|r| up.strip_prefix(&*r.name)?.strip_prefix('/').map(|b| (r.name.clone(), b.to_string()))).max_by_key(|(r, _)| r.len())
}

pub fn pull(w: &Win, r: &Repo, s: &Settings) -> Vec<Step> {
    let mut a = vec!["pull", "--progress"];
    a.push(if s.rebase { "--rebase" } else { "--no-rebase" });
    if s.autostash {
        a.push("--autostash");
    }
    let mut out = vec![Step::new(&r.path, a)];
    out.extend(follow(w, r, s));
    out
}

/// What is fetched already goes into the branch.
pub fn take_in(w: &Win, r: &Repo, s: &Settings) -> Vec<Step> {
    let mut a = if s.rebase { vec!["rebase"] } else { vec!["merge", "--no-edit"] };
    if s.autostash {
        a.push("--autostash");
    }
    a.push("@{upstream}");
    let mut out = vec![Step::new(&r.path, a)];
    out.extend(follow(w, r, s));
    out
}

pub fn fetch(r: &Repo, s: &Settings) -> Step {
    let mut a = vec!["fetch", "--all", "--progress", "--recurse-submodules=no"];
    if s.prune {
        a.push("--prune");
    }
    if s.tags {
        a.push("--tags");
    }
    Step::new(&r.path, a)
}

/// Submodules go to where the new commit wants them: those that stood at
/// their pin and have no changes. One with work of its own is left alone, and
/// one on a branch takes the branch along.
fn follow(w: &Win, r: &Repo, s: &Settings) -> Vec<Step> {
    if !s.follow {
        return vec![];
    }
    let mut out = vec![];
    for c in w.repos.iter().filter(|c| c.parent == Some(r.id) && c.kind == Kind::Submodule && c.is_real()) {
        let Some(st) = &c.status else { continue };
        if c.apart != Some((0, 0)) || st.under.is_some() || st.entries.iter().any(|e| e.what != What::Untracked) {
            continue;
        }
        let mut a = vec!["submodule", "update"];
        if st.branch.is_some() {
            a.push("--merge");
        }
        a.extend(["--", &c.inner]);
        out.push(Step::new(&r.path, a).or_not());
        out.extend(follow(w, c, s));
    }
    out
}

pub fn switch(w: &Win, r: &Repo, s: &Settings, args: &[&str]) -> Vec<Step> {
    let mut a = vec!["checkout", "--progress"];
    a.extend(args);
    let mut out = vec![Step::new(&r.path, a)];
    out.extend(follow(w, r, s));
    out
}

/// A submodule that is on no branch gets onto one without losing a commit:
/// the branch must be behind it or be new.
pub fn attach(r: &Repo) -> Option<(String, Vec<Step>)> {
    let refs = r.refs.as_ref()?;
    let head = r.status.as_ref()?.head;
    // One that is just here is the best.
    let name = refs.branches.iter().find(|b| b.oid == head).map(|b| b.name.clone()).or((!r.wants.is_empty() && r.wants != ".").then(|| r.wants.clone())).or_else(|| refs.main_branch())?;
    let mut out = vec![];
    if refs.branch(&name).is_some_and(|b| b.oid != head) {
        out.push(Step::new(&r.path, ["merge-base", "--is-ancestor", &format!("refs/heads/{name}"), "HEAD"]));
    }
    out.push(Step::new(&r.path, ["checkout", "-q", "-B", &name]));
    if let Some(remote) = refs.main_remote().filter(|m| m.branches.iter().any(|b| b.name == name)) {
        out.push(Step::new(&r.path, ["branch", "-q", &format!("--set-upstream-to={}/{name}", remote.name), &name]).or_not());
    }
    Some((name, out))
}

/// Rewrites the commits after `base` by a list for `git rebase -i`.
pub fn rewrite(r: &Repo, base: Option<Oid>, list: &[String], files: &[(String, String)]) -> Vec<Step> {
    let dir = r.git.join("dendrolith");
    let mut out: Vec<Step> = files.iter().map(|(n, t)| Step { dir: r.path.clone(), writes: Some((dir.join(n), t.clone().into_bytes())), ..Step::default() }).collect();
    let todo = dir.join("todo");
    out.push(Step { dir: r.path.clone(), writes: Some((todo.clone(), (list.join("\n") + "\n").into_bytes())), ..Step::default() });
    let base = base.map_or("--root".to_string(), |b| b.to_string());
    let mut s = Step::new(&r.path, ["rebase", "-i", "--autostash", "--empty=keep", &base]);
    s.env.push(("GIT_SEQUENCE_EDITOR".into(), format!("cp {}", quoted(&todo.to_string_lossy()))));
    out.push(s);
    out
}

/// For a shell.
pub fn quoted(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Back to where a branch was, if nothing else moved it since. Changes in
/// files stay.
pub fn back_to(r: &Repo, now: Oid, then: Oid, how: &str) -> Vec<Step> {
    let mut check = Step::new(&r.path, ["rev-parse", "HEAD"]);
    check.expects = Some(now.to_string());
    vec![check, Step::new(&r.path, ["reset", "-q", how, &then.to_string()])]
}
