//! With real repositories in a folder of their own.

use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use dendrolith_git::diff::{ADDED, GONE};
use dendrolith_git::find::Kind;
use dendrolith_git::{detail, find, log, patch, refs, run, status};

static TIME: AtomicU64 = AtomicU64::new(0);

fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new(run::exe())
        .current_dir(dir)
        .args(["-c", "user.name=Ann", "-c", "user.email=ann@example.com", "-c", "protocol.file.allow=always", "-c", "init.defaultBranch=main", "-c", "commit.gpgsign=false"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        // A second apart: that is what git sorts by.
        .env("GIT_COMMITTER_DATE", format!("{} +0000", 1_700_000_000 + TIME.fetch_add(1, Ordering::SeqCst)))
        .output()
        .unwrap();
    assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8(o.stdout).unwrap()
}

fn commit(dir: &Path, file: &str, body: &str, message: &str) {
    std::fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
    std::fs::write(dir.join(file), body).unwrap();
    git(dir, &["add", "-A", "--", file]);
    git(dir, &["commit", "-qm", message]);
}

fn repo(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "-q"]);
    commit(dir, "readme", "one\ntwo\nthree\n", "First");
}

static GO: AtomicBool = AtomicBool::new(false);

#[test]
fn repositories_inside_repositories() {
    let t = tempfile::tempdir().unwrap();
    let t = std::fs::canonicalize(t.path()).unwrap();
    repo(&t.join("lib-origin"));
    let top = t.join("top");
    repo(&top);
    git(&top, &["submodule", "--quiet", "add", "../lib-origin", "libs/core"]);
    git(&top, &["submodule", "--quiet", "add", "../lib-origin", "libs/gone"]);
    git(&top, &["commit", "-qm", "Two libraries"]);
    git(&top, &["submodule", "--quiet", "deinit", "-f", "libs/gone"]);
    std::fs::remove_dir_all(top.join("libs/gone")).unwrap();
    // One in the submodule, one that is ignored, one in node_modules.
    repo(&top.join("libs/core/inside"));
    repo(&top.join("notes"));
    std::fs::write(top.join(".gitignore"), "notes\n").unwrap();
    repo(&top.join("node_modules/x"));
    git(&top, &["worktree", "add", "-q", "side", "-b", "side"]);

    let f = find::find(&top, &GO);
    let seen: Vec<_> = f.iter().map(|f| (f.path.strip_prefix(&t).unwrap().to_str().unwrap(), f.kind, f.parent, f.empty)).collect();
    assert_eq!(
        seen,
        [
            ("top", Kind::Root, None, false),
            ("top/libs/core", Kind::Submodule, Some(0), false),
            ("top/libs/core/inside", Kind::Nested, Some(1), false),
            ("top/libs/gone", Kind::Submodule, Some(0), true),
            ("top/notes", Kind::Nested, Some(0), false),
            ("top/side", Kind::Tree, Some(0), false),
            ("top/side/libs/core", Kind::Submodule, Some(5), true),
            ("top/side/libs/gone", Kind::Submodule, Some(5), true),
        ]
    );
    assert_eq!((f[1].inner.as_str(), f[1].url.as_str()), ("libs/core", "../lib-origin"));
    assert_eq!(find::outermost(&top.join("libs/core/inside")), Some(top.clone()));

    // A folder that is no repository holds them too.
    let f = find::find(&t, &GO);
    assert_eq!((f[0].kind, f[1].kind, f[1].parent), (Kind::Folder, Kind::Root, Some(0)));

    // A commit inside moves the submodule away from its pin.
    let core = top.join("libs/core");
    let pin = find::pin(&top, "libs/core").unwrap();
    commit(&core, "a", "a\n", "More");
    assert_eq!(find::apart(&core, "HEAD", &pin.to_string()), Some((1, 0)));
    let s = status::read(&top, &top.join(".git")).unwrap();
    let e = s.entries.iter().find(|e| e.path == "libs/core").unwrap();
    assert!(e.sub && e.unstaged() && !e.staged());
    let d = detail::local(&top, false, &["libs/core".into()], false, 3, &GO).unwrap();
    assert_eq!(d.files[0].sub.unwrap().0, pin);
}

#[test]
fn refs_and_history() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path().join("r");
    repo(&d);
    git(&d, &["checkout", "-qb", "topic/one"]);
    commit(&d, "b", "b\n", "On a branch");
    git(&d, &["tag", "-a", "v1", "-m", "one"]);
    git(&d, &["checkout", "-q", "main"]);
    commit(&d, "c", "c\n", "On main");
    git(&d, &["merge", "-q", "--no-ff", "-m", "Together", "topic/one"]);
    std::fs::write(d.join("readme"), "changed\n").unwrap();
    git(&d, &["stash", "push", "-q", "-m", "later"]);
    git(&d, &["remote", "add", "origin", "../nowhere"]);

    let r = refs::read(&d).unwrap();
    assert_eq!(r.branches.iter().map(|b| (b.name.as_str(), b.head)).collect::<Vec<_>>(), [("main", true), ("topic/one", false)]);
    assert_eq!((r.tags[0].name.as_str(), r.tags[0].oid), ("v1", r.branches[1].oid));
    assert_eq!((r.stashes.len(), r.stashes[0].text.as_str()), (1, "On main: later"));
    assert_eq!((r.remotes[0].name.as_str(), r.main_branch().as_deref()), ("origin", Some("main")));

    let l = log::read(&d, &log::Spec::default(), 0, &GO).unwrap();
    assert_eq!((l.len(), l.subject(0), l.subject(3)), (4, "Together", "First"));
    assert_eq!((l.parents(0).len(), l.whole, l.segs(0).len()), (2, true, 2));
    let some = log::read(&d, &log::Spec::default(), 2, &GO).unwrap();
    assert!(!some.whole && some.oids == l.oids[..2]);
    // The branch itself: the merge stays and has both its parents, but one line.
    let own = log::read(&d, &log::Spec { own: true, ..Default::default() }, 0, &GO).unwrap();
    assert_eq!((0..own.len()).map(|i| own.subject(i)).collect::<Vec<_>>(), ["Together", "On main", "First"]);
    assert_eq!((own.parents(0).len(), own.segs(0).len(), own.own, l.own), (2, 1, true, false));
    assert!(own.dots.iter().all(|x| x.lane == 0));
    let topic = log::read(&d, &log::Spec { revs: vec!["topic/one".into()], own: true, ..Default::default() }, 0, &GO).unwrap();
    assert_eq!((topic.len(), topic.subject(0)), (2, "On a branch"));
    let file = log::read(&d, &log::Spec { file: "b".into(), ..Default::default() }, 0, &GO).unwrap();
    assert_eq!((file.len(), file.subject(0)), (1, "On a branch"));
    let c = detail::commit(&d, &l.oids[0].to_string()).unwrap();
    assert_eq!((c.subject.as_str(), c.author.as_str(), c.parents.len()), ("Together", "Ann", 2));
    let x = detail::changes(&d, None, &l.oids[0].to_string(), None, false, 3, &GO).unwrap();
    assert_eq!(x.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["b"]);

    let e = t.path().join("empty");
    std::fs::create_dir(&e).unwrap();
    git(&e, &["init", "-q"]);
    assert!(log::read(&e, &log::Spec::default(), 0, &GO).unwrap().is_empty());
    assert!(log::read(&e, &log::Spec { own: true, ..Default::default() }, 0, &GO).unwrap().is_empty());
    let s = status::read(&e, &e.join(".git")).unwrap();
    assert!(s.head.is_none() && s.branch.as_deref() == Some("main"));
}

fn apply(dir: &Path, p: &[u8], args: &[&str]) {
    let mut a: Vec<String> = vec!["apply".into(), "--whitespace=nowarn".into()];
    a.extend(args.iter().map(|s| s.to_string()));
    a.push("-".into());
    let o = run::change(dir, &a, Some(p), &[], &GO, |_| {});
    assert!(o.ok, "{}\n{}", o.err, String::from_utf8_lossy(p));
}

/// Every line by itself, forward and back, in files of many shapes.
#[test]
fn any_line_can_be_staged_alone() {
    let t = tempfile::tempdir().unwrap();
    let shapes = [
        ("a\nb\nc\nd\ne\nf\ng\nh\ni\nj\nk\n", "a\nB\nB2\nc\nd\ne\nf\ng\nh\nj\nk\nl\n"),
        ("a\nb\nc", "a\nx\nc\nd\n"),
        ("a\nb\n", "a\nb"),
        ("", "one\ntwo\n"),
        ("one\ntwo\n", ""),
    ];
    for (n, (old, new)) in shapes.iter().enumerate() {
        let d = t.path().join(n.to_string());
        repo(&d);
        commit(&d, "f", old, "Old");
        std::fs::write(d.join("f"), new).unwrap();
        let x = detail::local(&d, false, &["f".into()], false, 3, &GO).unwrap();
        let picks: Vec<usize> = (0..x.lines.len()).filter(|i| [ADDED, GONE].contains(&x.lines[*i].kind)).collect();
        for i in &picks {
            // What follows a line without an end gives it one: more than one line changes.
            if x.lines.iter().any(|l| l.kind == b'\\') {
                continue;
            }
            git(&d, &["reset", "-q"]);
            let p = patch::make(&x, &x.files[0], |l| l == *i, false).unwrap();
            apply(&d, &p, &["--cached"]);
            let s = detail::local(&d, true, &["f".into()], false, 3, &GO).unwrap();
            let got: Vec<_> = s.lines.iter().filter(|l| [ADDED, GONE].contains(&l.kind)).map(|l| (l.kind, s.text(l).into_owned())).collect();
            assert_eq!(got, [(x.lines[*i].kind, x.text(&x.lines[*i]).into_owned())], "shape {n}, line {i}");
        }
        // All staged, then one taken back.
        for i in &picks {
            if x.lines.iter().any(|l| l.kind == b'\\') {
                continue;
            }
            git(&d, &["add", "f"]);
            let s = detail::local(&d, true, &["f".into()], false, 3, &GO).unwrap();
            let p = patch::make(&s, &s.files[0], |l| l == *i, true).unwrap();
            apply(&d, &p, &["--cached", "--reverse"]);
            let left = detail::local(&d, true, &["f".into()], false, 3, &GO).unwrap();
            let count = left.lines.iter().filter(|l| [ADDED, GONE].contains(&l.kind)).count();
            assert_eq!(count, picks.len() - 1, "shape {n}, line {i}");
        }
        // Whole.
        git(&d, &["reset", "-q"]);
        let p = patch::make(&x, &x.files[0], |_| true, false).unwrap();
        apply(&d, &p, &["--cached"]);
        assert!(detail::local(&d, false, &["f".into()], false, 3, &GO).unwrap().files.is_empty());
    }
}

#[test]
fn part_of_a_new_file() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path().join("r");
    repo(&d);
    std::fs::write(d.join("new"), "a\nb\nc\n").unwrap();
    let x = detail::fresh(&d, "new");
    let p = patch::make(&x, &x.files[0], |l| l == 1, false).unwrap();
    apply(&d, &p, &["--cached"]);
    assert_eq!(git(&d, &["show", ":new"]), "b\n");
    // And one of two taken back.
    git(&d, &["add", "new"]);
    let s = detail::local(&d, true, &["new".into()], false, 3, &GO).unwrap();
    let p = patch::make(&s, &s.files[0], |l| l == 0, true).unwrap();
    apply(&d, &p, &["--cached", "--reverse"]);
    assert_eq!(git(&d, &["show", ":new"]), "b\nc\n");
}

#[test]
fn a_line_after_one_without_an_end() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path().join("r");
    repo(&d);
    commit(&d, "f", "a\nb\nc", "Old");
    std::fs::write(d.join("f"), "a\nx\nc\nd\n").unwrap();
    let x = detail::local(&d, false, &["f".into()], false, 3, &GO).unwrap();
    let i = x.lines.iter().position(|l| x.text(l) == "x").unwrap();
    apply(&d, &patch::make(&x, &x.files[0], |l| l == i, false).unwrap(), &["--cached"]);
    assert_eq!(git(&d, &["show", ":f"]), "a\nb\nc\nx\n");
}
