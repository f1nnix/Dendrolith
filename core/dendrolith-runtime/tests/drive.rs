//! The whole app without a window, on repositories made for it.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use dendrolith_app::app::Event;
use dendrolith_app::effects::*;
use dendrolith_app::model::*;
use dendrolith_app::{menus, state};
use dendrolith_runtime::{Do, Engine};

// ----- a place to work in ----------------------------------------------------------

struct Place {
    dir: tempfile::TempDir,
}

fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .current_dir(dir)
        .args(["-c", "protocol.file.allow=always"])
        .args(args)
        .envs([("GIT_CONFIG_GLOBAL", "/dev/null"), ("GIT_AUTHOR_NAME", "Ann Other"), ("GIT_AUTHOR_EMAIL", "ann@example.com"), ("GIT_COMMITTER_NAME", "Ann Other"), ("GIT_COMMITTER_EMAIL", "ann@example.com")])
        .output()
        .unwrap();
    assert!(o.status.success(), "git {args:?} in {dir:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn put(p: &Path, text: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

fn set_up(dir: &Path) {
    for (k, v) in [("user.name", "Ann Other"), ("user.email", "ann@example.com"), ("commit.gpgsign", "false"), ("protocol.file.allow", "always")] {
        git(dir, &["config", k, v]);
    }
}

impl Place {
    fn new() -> Place {
        Place { dir: tempfile::tempdir().unwrap() }
    }
    fn at(&self, p: &str) -> PathBuf {
        std::fs::canonicalize(self.dir.path()).unwrap().join(p)
    }
    fn repo(&self, name: &str) -> PathBuf {
        let d = self.at(name);
        std::fs::create_dir_all(&d).unwrap();
        git(&d, &["init", "-q", "-b", "main"]);
        set_up(&d);
        d
    }
    /// `app` with the submodule `lib`, which has the submodule `deep`, and
    /// with `tool`, that it knows nothing of. All have remotes of their own.
    fn nested(&self) -> PathBuf {
        for (name, sub) in [("deep", None), ("lib", Some("deep")), ("app", Some("lib"))] {
            let d = self.repo(&format!("seed/{name}"));
            put(&d.join(format!("{name}.txt")), "one\ntwo\nthree\n");
            if let Some(s) = sub {
                git(&d, &["submodule", "add", "-q", self.at(&format!("remote/{s}.git")).to_str().unwrap(), s]);
            }
            git(&d, &["add", "-A"]);
            git(&d, &["commit", "-q", "-m", &format!("Begin {name}")]);
            git(&self.at("seed"), &["clone", "-q", "--bare", name, self.at(&format!("remote/{name}.git")).to_str().unwrap()]);
        }
        git(&self.at(""), &["clone", "-q", "--recurse-submodules", "remote/app.git", "app"]);
        let app = self.at("app");
        let tool = self.repo("app/tool");
        put(&tool.join("tool.txt"), "one\n");
        git(&tool, &["add", "-A"]);
        git(&tool, &["commit", "-q", "-m", "Begin tool"]);
        for d in ["", "lib", "lib/deep"] {
            set_up(&app.join(d));
        }
        app
    }
}

struct Drive {
    e: Engine,
    bell: Arc<(Mutex<bool>, Condvar)>,
    answers: VecDeque<Answer>,
    asked: Vec<String>,
    shell: Vec<ShellOp>,
    w: u32,
    _support: tempfile::TempDir,
}

impl Drive {
    fn open(p: &Path) -> Drive {
        let support = tempfile::tempdir().unwrap();
        let mut d = Drive::begin(support);
        let out = d.e.start(vec![p.to_path_buf()], vec!["en".into()]);
        d.take(out);
        d.wait();
        d
    }
    fn begin(support: tempfile::TempDir) -> Drive {
        let bell: Arc<(Mutex<bool>, Condvar)> = Arc::default();
        let b = bell.clone();
        let e = Engine::new(
            support.path(),
            Arc::new(move || {
                *b.0.lock().unwrap() = true;
                b.1.notify_all();
            }),
        );
        Drive { e, bell, answers: VecDeque::new(), asked: vec![], shell: vec![], w: 0, _support: support }
    }
    fn take(&mut self, all: Vec<Do>) {
        for d in all {
            match d {
                Do::Render => {}
                Do::Shell(None, op) => {
                    if let ShellOp::NewWindow { window, .. } = op {
                        self.w = window;
                    }
                    if let ShellOp::Trash { paths } = &op {
                        paths.iter().for_each(|p| std::fs::remove_file(p).unwrap());
                    }
                    self.shell.push(op);
                }
                Do::Shell(Some(id), op) => {
                    let title = match &op {
                        ShellOp::Ask { title, text, .. } => format!("{title} {text}"),
                        ShellOp::Form { title, slots, .. } => format!("{title} {slots:?}"),
                        o => format!("{o:?}"),
                    };
                    let a = self.answers.pop_front().unwrap_or_else(|| panic!("nobody waited for: {title}"));
                    self.asked.push(title);
                    let more = self.e.answer(id, a);
                    self.take(more);
                }
            }
        }
    }
    /// Until nothing is under way.
    fn wait(&mut self) {
        let from = Instant::now();
        loop {
            let out = self.e.pump();
            self.take(out);
            if self.e.is_idle() {
                return;
            }
            assert!(from.elapsed() < Duration::from_secs(20), "it doesn't end");
            let (l, c) = &*self.bell;
            let mut r = l.lock().unwrap();
            if !*r {
                r = c.wait_timeout(r, Duration::from_millis(200)).unwrap().0;
            }
            *r = false;
        }
    }
    /// Until something comes true by itself.
    fn until(&mut self, what: &str, f: impl Fn(&Drive) -> bool) {
        let from = Instant::now();
        while !f(self) {
            assert!(from.elapsed() < Duration::from_secs(15), "never: {what}");
            std::thread::sleep(Duration::from_millis(10));
            self.wait();
        }
    }
    fn run(&mut self, id: &str, arg: &str) {
        let out = self.e.send(Event::Command { window: self.w, id: id.into(), arg: arg.into() });
        self.take(out);
        self.wait();
    }
    /// Runs it, with the answers to what it will ask.
    fn say(&mut self, id: &str, arg: &str, answers: Vec<Answer>) {
        self.answers = answers.into();
        self.run(id, arg);
        assert!(self.answers.is_empty(), "{id} asked less than was thought; asked {:?}", self.asked);
    }
    fn write(&mut self, subject: &str) {
        let out = self.e.send(Event::Draft { window: self.w, subject: subject.into(), body: String::new() });
        self.take(out);
    }
    fn lines(&mut self, from: usize, to: usize) {
        let out = self.e.send(Event::Lines { window: self.w, from, to });
        self.take(out);
    }
    fn refresh(&mut self) {
        self.run("view.refresh", "");
    }
    fn win(&self) -> &Win {
        self.e.model.win(self.w).unwrap()
    }
    fn repo(&self, name: &str) -> &Repo {
        self.win().repos.iter().find(|r| r.name == name).unwrap_or_else(|| panic!("no {name}"))
    }
    fn id(&self, name: &str) -> String {
        self.repo(name).id.to_string()
    }
    fn state(&self) -> state::WindowState {
        state::window(&self.e.model, self.w).unwrap()
    }
    fn files(&self) -> Vec<String> {
        state::files(&self.e.model, self.w, 0, 1000).iter().map(|f| if f.head { format!("[{}]", f.name) } else { format!("{}{} {}", ["-", "+", "~"][f.check as usize], f.letter, f.path) }).collect()
    }
    fn log(&self) -> Vec<String> {
        state::log(&self.e.model, self.w, 0, 1000).iter().map(|r| r.subject.clone()).collect()
    }
    fn page(&self) -> Vec<String> {
        state::page(&self.e.model, self.w, 0, 1000).iter().map(|r| format!("{} {}{}", r.kind, r.sign, r.text)).collect()
    }
    fn row(&self, text: &str) -> usize {
        self.page().iter().position(|r| r == text).unwrap_or_else(|| panic!("no {text:?} in {:#?}", self.page()))
    }
    fn toasts(&self) -> Vec<&str> {
        self.shell.iter().filter_map(|s| if let ShellOp::Toast { text, .. } = s { Some(text.as_str()) } else { None }).collect()
    }
}

fn words(w: &[&str]) -> Answer {
    Answer::Words(w.iter().map(|s| s.to_string()).collect())
}

// ----- nested repositories ---------------------------------------------------------

#[test]
fn a_commit_in_all_goes_from_the_deepest_up() {
    let p = Place::new();
    let app = p.nested();
    let mut d = Drive::open(&app);
    let names: Vec<(String, usize)> = d.win().repos.iter().map(|r| (r.name.clone(), r.depth)).collect();
    assert_eq!(names, [("app".into(), 0), ("lib".into(), 1), ("deep".into(), 2), ("tool".into(), 1)]);
    d.run("go.all", "");
    assert_eq!(d.state().empty, "Nothing has changed");

    for f in ["app.txt", "lib/lib.txt", "lib/deep/deep.txt", "tool/tool.txt"] {
        put(&app.join(f), "one\nTWO\nthree\n");
    }
    d.refresh();
    // The nested one isn't told as a new file of its parent.
    assert_eq!(d.files(), ["[app]", "-M app.txt", "[lib]", "-M lib.txt", "[deep]", "-M deep.txt", "[tool]", "-M tool.txt"]);
    d.run("file.stage-all", "");
    assert_eq!(d.files()[1], "+M app.txt");
    d.run("set.pointers", "true");
    // `lib` and `deep` are on no branch: it is asked and they get onto main.
    let s = d.state();
    assert_eq!(s.draft.goes.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["deep", "lib", "tool", "app"]);
    assert_eq!(s.draft.button, "Commit in 4 Repositories");
    d.write("Louder");
    d.say("commit.now", "", vec![Answer::Button(0)]);
    assert!(d.asked[0].starts_with("2 submodules are on no branch"), "{:?}", d.asked);
    for r in ["", "lib", "lib/deep", "tool"] {
        assert_eq!(git(&app.join(r), &["log", "-1", "--format=%s"]), "Louder", "{r}");
        assert_eq!(git(&app.join(r), &["status", "--porcelain", "--ignore-submodules=none"]).lines().filter(|l| !l.contains("tool")).count(), 0, "{r}");
        assert_eq!(git(&app.join(r), &["branch", "--show-current"]), "main", "{r}");
    }
    // The parents point at the new commits.
    assert_eq!(git(&app, &["rev-parse", "HEAD:lib"]), git(&app.join("lib"), &["rev-parse", "HEAD"]));
    assert_eq!(git(&app.join("lib"), &["rev-parse", "HEAD:deep"]), git(&app.join("lib/deep"), &["rev-parse", "HEAD"]));
    assert_eq!(d.state().draft.subject, "");

    // One history of all.
    d.run("go.history", "");
    assert_eq!(d.log().iter().filter(|s| *s == "Louder").count(), 4);
    d.run("go.changes", "");

    // And all of it taken back at once.
    let before = git(&app.join("lib/deep"), &["rev-parse", "HEAD^"]);
    d.run("git.undo", "");
    assert_eq!(git(&app.join("lib/deep"), &["rev-parse", "HEAD"]), before);
    assert_eq!(git(&app, &["log", "-1", "--format=%s"]), "Begin app");
    assert_eq!(d.state().draft.subject, "Louder");
    assert!(d.files().contains(&"+M deep.txt".into()), "{:?}", d.files());
}

#[test]
fn without_pointers_the_parent_is_offered_the_pin() {
    let p = Place::new();
    let app = p.nested();
    let mut d = Drive::open(&app);
    d.run("go.repo", &d.id("deep"));
    assert_eq!(d.state().notice.kind, "loose");
    d.run("sub.attach", "");
    assert_eq!(d.state().branch, "main");
    put(&app.join("lib/deep/new.txt"), "new\n");
    d.refresh();
    d.run("file.stage-all", "");
    d.write("Something new");
    d.run("commit.now", "");
    let s = d.state();
    assert_eq!((s.notice.kind.as_str(), s.notice.detail.as_str()), ("pin", "1 commit more than lib wants"));
    // Going back to the pin and again.
    d.run("sub.pin", "");
    assert_eq!(d.state().notice.kind, "loose");
    d.run("git.undo", "");
    assert_eq!((d.state().branch.as_str(), d.state().notice.kind.as_str()), ("main", "pin"));
    // The parent takes it: a staged change there.
    d.run("sub.take", "");
    assert_eq!(d.state().title, "lib");
    assert_eq!(d.files(), ["+M deep"]);
    assert!(d.page()[0].starts_with("file"), "{:?}", d.page());
    d.run("go.back", "");
    assert_eq!(d.state().title, "deep");
}

#[test]
fn pushing_and_pulling_all() {
    let p = Place::new();
    let app = p.nested();
    let mut d = Drive::open(&app);
    d.run("set.pointers", "true");
    for r in ["lib", "deep"] {
        d.run("sub.attach", &d.id(r));
    }
    put(&app.join("lib/deep/deep.txt"), "other\n");
    d.refresh();
    d.run("go.all", "");
    d.run("file.stage-all", "");
    d.write("Deeper");
    d.run("commit.push", "");
    assert_eq!(d.toasts(), ["deep is on main now", "lib is on main now"].iter().rev().copied().chain(["Committed in 3 repositories", "Pushed 3 repositories"]).collect::<Vec<_>>());
    for r in ["app", "lib", "deep"] {
        assert_eq!(git(&p.at(&format!("remote/{r}.git")), &["log", "-1", "--format=%s", "main"]), "Deeper", "{r}");
        assert_eq!(d.repo(r).status.as_ref().unwrap().ahead, 0);
    }

    // Somebody else pushes to the deepest one.
    git(&p.at(""), &["clone", "-q", "remote/deep.git", "other"]);
    let other = p.at("other");
    set_up(&other);
    put(&other.join("far.txt"), "far\n");
    git(&other, &["add", "-A"]);
    git(&other, &["commit", "-q", "-m", "From afar"]);
    git(&other, &["push", "-q"]);
    put(&app.join("lib/deep/near.txt"), "near\n");
    d.run("go.repo", &d.id("deep"));
    d.refresh();
    d.run("file.stage-all", "");
    d.run("set.pointers", "false");
    d.write("From here");
    // The remote refuses; pulling and pushing is offered.
    d.say("commit.push", "", vec![Answer::Button(0)]);
    assert!(d.asked.last().unwrap().contains("commits that aren't here yet"));
    assert_eq!(git(&other, &["ls-remote", "origin", "main"]).split_whitespace().next().unwrap(), git(&app.join("lib/deep"), &["rev-parse", "HEAD"]));
    assert!(app.join("lib/deep/far.txt").exists());

    // Others see it by pulling in all.
    git(&p.at(""), &["clone", "-q", "--recurse-submodules", "remote/app.git", "second"]);
    let second = p.at("second");
    let mut e = Drive::open(&second);
    set_up(&second);
    git(&second.join("lib/deep"), &["checkout", "-q", "main"]);
    git(&second.join("lib/deep"), &["reset", "-q", "--hard", "HEAD~1"]);
    e.refresh();
    e.run("all.pull", "");
    assert!(second.join("lib/deep/near.txt").exists());
    assert!(e.toasts().iter().any(|t| t.starts_with("Pulled in")), "{:?}", e.toasts());
}

#[test]
fn submodules_come_and_go() {
    let p = Place::new();
    let app = p.nested();
    // A clone without its submodules.
    git(&p.at(""), &["clone", "-q", "remote/app.git", "bare"]);
    let bare = p.at("bare");
    set_up(&bare);
    let mut d = Drive::open(&bare);
    assert!(d.repo("lib").empty);
    // Files as remotes aren't allowed to submodules by themselves.
    dendrolith_git::run::set_env(vec![("GIT_CONFIG_COUNT".into(), "1".into()), ("GIT_CONFIG_KEY_0".into(), "protocol.file.allow".into()), ("GIT_CONFIG_VALUE_0".into(), "always".into())]);
    d.run("sub.get", &d.id("lib"));
    assert!(!d.repo("lib").empty && bare.join("lib/deep/deep.txt").exists());
    // Another one is added.
    git(&app.join("tool"), &["clone", "-q", "--bare", ".", p.at("remote/tool.git").to_str().unwrap()]);
    d.say("sub.add", &d.id("bare"), vec![words(&[p.at("remote/tool.git").to_str().unwrap(), "parts/tool", ""])]);
    assert_eq!(d.repo("tool").inner, "parts/tool");
    assert_eq!(d.files(), ["+M .gitmodules", "+A parts/tool"]);
    d.write("Add tool");
    d.run("commit.now", "");
    // And removed again.
    d.say("sub.remove", &d.id("tool"), vec![Answer::Button(0)]);
    assert!(!d.win().repos.iter().any(|r| r.name == "tool"));
    assert!(!bare.join("parts/tool").exists());

    // One that only lies inside becomes a submodule.
    let mut d = Drive::open(&app);
    d.say("sub.adopt", &d.id("tool"), vec![words(&[p.at("remote/tool.git").to_str().unwrap()])]);
    assert_eq!(d.repo("tool").kind, dendrolith_git::find::Kind::Submodule);
}

#[test]
fn a_folder_of_repositories_and_working_copies() {
    let p = Place::new();
    let one = p.repo("many/one");
    put(&one.join("a.txt"), "a\n");
    git(&one, &["add", "-A"]);
    git(&one, &["commit", "-q", "-m", "First"]);
    let two = p.repo("many/group/two");
    put(&two.join("b.txt"), "b\n");
    let mut d = Drive::open(&p.at("many"));
    assert_eq!(d.state().title, "many");
    assert_eq!(d.files(), ["[two]", "-N b.txt"]);
    // A working copy is another repository in the window it lies in.
    let to = p.at("many");
    d.say("tree.add", &d.id("one"), vec![words(&["topic", to.to_str().unwrap(), ""])]);
    d.refresh();
    assert_eq!(d.repo("one-topic").branch(), Some("topic"));
    d.say("tree.remove", &d.id("one-topic"), vec![Answer::Button(0)]);
    assert!(!p.at("many/one-topic").exists());
    // The first commit of all.
    d.run("go.repo", &d.id("two"));
    d.run("file.stage-all", "");
    d.run("file.unstage-all", "");
    assert_eq!(d.files(), ["-N b.txt"]);
    d.write("Begin");
    d.say("commit.now", "", vec![Answer::Button(0)]);
    assert_eq!(git(&two, &["log", "--format=%s"]), "Begin");
    // Opening one inside goes to where it is open already.
    let n = d.e.model.windows.len();
    d.run("file.open-path", one.to_str().unwrap());
    assert_eq!((d.e.model.windows.len(), d.state().title.as_str()), (n, "one"));
}

// ----- the working copy ------------------------------------------------------------

#[test]
fn lines_are_staged_and_discarded() {
    let p = Place::new();
    let r = p.repo("r");
    let old: String = (1..=30).map(|n| format!("line {n}\n")).collect();
    put(&r.join("a.txt"), &old);
    git(&r, &["add", "-A"]);
    git(&r, &["commit", "-q", "-m", "First"]);
    let new = old.replace("line 3\n", "LINE 3\nmore\n").replace("line 25\n", "LINE 25\n");
    put(&r.join("a.txt"), &new);
    let mut d = Drive::open(&r);
    assert_eq!(d.files(), ["-M a.txt"]);
    // One line of the first place.
    let n = d.row("line +more");
    d.lines(n, n + 1);
    d.run("page.stage", &n.to_string());
    assert_eq!(d.files(), ["~M a.txt"]);
    assert_eq!(git(&r, &["show", ":a.txt"]), old.replace("line 3\n", "line 3\nmore\n").trim());
    // The second place as a whole.
    let n = d.row("line +LINE 25");
    d.run("page.stage", &n.to_string());
    assert!(git(&r, &["show", ":a.txt"]).contains("LINE 25"));
    // Taken back out of the index: rows of the staged side.
    let n = d.page().iter().rposition(|r| r == "line +LINE 25").unwrap();
    d.run("page.unstage", &n.to_string());
    assert!(!git(&r, &["show", ":a.txt"]).contains("LINE 25"));
    // Discarded, and back.
    let n = d.row("line +LINE 25");
    d.run("page.discard", &n.to_string());
    assert!(!std::fs::read_to_string(r.join("a.txt")).unwrap().contains("LINE 25"));
    d.run("git.undo", "");
    assert_eq!(std::fs::read_to_string(r.join("a.txt")).unwrap(), new);
    // The whole file, and back.
    d.say("file.discard", "", vec![Answer::Button(0)]);
    assert_eq!(std::fs::read_to_string(r.join("a.txt")).unwrap(), old);
    assert_eq!(d.state().empty, "Nothing has changed");
    d.run("git.undo", "");
    assert_eq!(std::fs::read_to_string(r.join("a.txt")).unwrap(), new);
}

#[test]
fn new_renamed_and_gone_files() {
    let p = Place::new();
    let r = p.repo("r");
    put(&r.join("old name.txt"), "some text\nthat stays\nthe same\n");
    put(&r.join("gone.txt"), "gone\n");
    git(&r, &["add", "-A"]);
    git(&r, &["commit", "-q", "-m", "First"]);
    std::fs::rename(r.join("old name.txt"), r.join("ünew.txt")).unwrap();
    std::fs::remove_file(r.join("gone.txt")).unwrap();
    put(&r.join("dir/fresh.txt"), "fresh\n");
    let mut d = Drive::open(&r);
    assert_eq!(d.files(), ["-N dir/fresh.txt", "-D gone.txt", "-D old name.txt", "-N ünew.txt"]);
    d.run("file.stage-all", "");
    assert_eq!(d.files(), ["+A dir/fresh.txt", "+D gone.txt", "+R ünew.txt"]);
    // Each is discarded in its own way.
    d.run("file.all", "");
    d.say("file.discard", "", vec![Answer::Button(0)]);
    assert_eq!(d.state().empty, "Nothing has changed", "{:?}", d.files());
    assert!(r.join("old name.txt").exists() && r.join("gone.txt").exists() && !r.join("ünew.txt").exists() && !r.join("dir/fresh.txt").exists());
    // Ignoring.
    put(&r.join("x.log"), "x\n");
    d.refresh();
    d.run("file.pick", &format!("{} x.log", d.id("r")));
    d.run("file.ignore-kind", "");
    d.refresh();
    assert_eq!(d.files(), ["-N .gitignore"]);
}

#[test]
fn hundreds_of_files_at_once() {
    let p = Place::new();
    let r = p.repo("r");
    for i in 0..300 {
        put(&r.join(format!("a/{i}.txt")), &format!("{i}\n"));
    }
    put(&r.join("was a file"), "x\n");
    git(&r, &["add", "-A"]);
    git(&r, &["commit", "-q", "-m", "First"]);
    for i in 0..100 {
        put(&r.join(format!("a/{i}.txt")), "other\n");
        std::fs::remove_file(r.join(format!("a/{}.txt", 100 + i))).unwrap();
        put(&r.join(format!("b/ü {i}.txt")), &format!("new {i}\n"));
    }
    std::fs::remove_file(r.join("was a file")).unwrap();
    put(&r.join("was a file/is a folder"), "y\n");
    let mut d = Drive::open(&r);
    d.run("file.stage-all", "");
    assert!(d.files().iter().all(|f| f.starts_with('+')), "{:?}", d.files().iter().find(|f| !f.starts_with('+')));
    assert_eq!(git(&r, &["status", "--porcelain", "--no-renames"]).lines().filter(|l| l.as_bytes()[1] == b' ').count(), 302);
    // What is in a pack is as good as what isn't.
    assert_eq!(git(&r, &["show", ":b/ü 7.txt"]).trim(), "new 7");
    git(&r, &["fsck", "--strict"]);
    d.run("file.unstage-all", "");
    assert!(d.files().iter().all(|f| f.starts_with('-')));
}

#[test]
fn changes_from_outside_are_seen() {
    let p = Place::new();
    let app = p.nested();
    let mut d = Drive::open(&app);
    d.run("go.all", "");
    put(&app.join("lib/deep/deep.txt"), "changed elsewhere\n");
    d.until("the change of a file", |d| d.files() == ["[deep]", "-M deep.txt"]);
    git(&app.join("lib/deep"), &["add", "-A"]);
    d.until("the index", |d| d.files() == ["[deep]", "+M deep.txt"]);
    git(&app.join("lib/deep"), &["checkout", "-q", "-b", "elsewhere"]);
    d.until("the branch", |d| d.repo("deep").branch() == Some("elsewhere"));
    // A repository that appears.
    let new = p.repo("app/fresh one");
    put(&new.join("x"), "x");
    d.until("a new repository", |d| d.win().repos.iter().any(|r| r.name == "fresh one"));
}

#[test]
fn conflicts_are_settled() {
    let p = Place::new();
    let r = p.repo("r");
    put(&r.join("a.txt"), "one\ntwo\nthree\n");
    git(&r, &["add", "-A"]);
    git(&r, &["commit", "-q", "-m", "First"]);
    git(&r, &["checkout", "-q", "-b", "theirs"]);
    put(&r.join("a.txt"), "one\nTHEIRS\nthree\n");
    git(&r, &["commit", "-q", "-a", "-m", "Theirs"]);
    git(&r, &["checkout", "-q", "main"]);
    put(&r.join("a.txt"), "one\nOURS\nthree\n");
    git(&r, &["commit", "-q", "-a", "-m", "Ours"]);
    let mut d = Drive::open(&r);
    d.run("branch.merge", &format!("{} theirs", d.id("r")));
    let s = d.state();
    assert_eq!((s.notice.kind.as_str(), s.place.as_str()), ("conflict", "changes"));
    assert_eq!(d.toasts().last(), Some(&"There are conflicts to settle"));
    let n = d.page().iter().position(|r| r.starts_with("clash-head")).unwrap();
    d.run("page.take", &format!("{n} both"));
    assert_eq!(std::fs::read_to_string(r.join("a.txt")).unwrap(), "one\nOURS\nTHEIRS\nthree\n");
    assert_eq!(d.state().notice.kind, "under");
    assert!(d.state().draft.ready);
    d.run("commit.now", "");
    assert_eq!(git(&r, &["log", "-1", "--format=%s"]), "Merge branch 'theirs'");
    assert_eq!(d.state().notice.kind, "");
}

// ----- history and branches --------------------------------------------------------

fn five(p: &Place) -> PathBuf {
    let r = p.repo("r");
    for n in 1..=5 {
        put(&r.join(format!("{n}.txt")), &format!("{n}\n"));
        git(&r, &["add", "-A"]);
        git(&r, &["commit", "-q", "-m", &format!("Commit {n}")]);
    }
    r
}

#[test]
fn commits_are_rewritten() {
    let p = Place::new();
    let r = five(&p);
    let mut d = Drive::open(&r);
    d.run("go.history", "");
    let line = |r: &Path| git(r, &["log", "--format=%s"]).replace('\n', ", ");
    assert_eq!(d.log(), ["Commit 5", "Commit 4", "Commit 3", "Commit 2", "Commit 1"]);
    assert_eq!(d.state().page.head.title, "Commit 5");
    d.run("log.select", "2");
    d.say("log.reword", "", vec![words(&["Commit three\n\nWith more words"])]);
    assert_eq!(line(&r), "Commit 5, Commit 4, Commit three, Commit 2, Commit 1");
    assert_eq!(git(&r, &["log", "-1", "--format=%b", "HEAD~2"]), "With more words");
    d.run("log.select", "0");
    d.say("log.reword", "", vec![words(&["Commit five"])]);
    d.run("log.select", "1");
    d.run("log.down", "");
    assert_eq!(line(&r), "Commit five, Commit three, Commit 4, Commit 2, Commit 1");
    d.run("log.select", "1");
    d.run("log.squash", "");
    assert_eq!(line(&r), "Commit five, Commit 4, Commit 2, Commit 1");
    assert_eq!(git(&r, &["show", "--format=", "--name-only", "HEAD~1"]), "3.txt\n4.txt");
    d.run("log.select", "2");
    d.run("log.drop", "");
    assert_eq!(line(&r), "Commit five, Commit 4, Commit 1");
    assert!(!r.join("2.txt").exists());
    for _ in 0..5 {
        d.run("git.undo", "");
    }
    assert_eq!(line(&r), "Commit 5, Commit 4, Commit 3, Commit 2, Commit 1");
    assert!(r.join("2.txt").exists());
    // The last one taken back, with its words.
    d.run("commit.undo", "");
    d.run("go.changes", "");
    assert_eq!((d.files(), d.state().draft.subject), (vec!["+A 5.txt".to_string()], "Commit 5".into()));
}

#[test]
fn branches_tags_and_stashes() {
    let p = Place::new();
    let r = five(&p);
    let mut d = Drive::open(&r);
    let id = d.id("r");
    d.say("branch.new", "", vec![words(&["my topic", "HEAD~2", "true"])]);
    assert_eq!(d.state().branch, "my-topic");
    put(&r.join("t.txt"), "t\n");
    d.refresh();
    d.run("file.stage-all", "");
    d.write("On topic");
    d.run("commit.now", "");
    d.run("branch.switch", &format!("{id} main"));
    d.run("branch.merge", &format!("{id} my-topic"));
    assert!(r.join("t.txt").exists());
    d.run("git.undo", "");
    assert!(!r.join("t.txt").exists());
    d.run("go.history", "");
    let n = d.log().iter().position(|s| s == "On topic").unwrap();
    d.run("log.select", &n.to_string());
    d.run("log.pick", "");
    assert_eq!(git(&r, &["log", "-1", "--format=%s"]), "On topic");
    d.say("log.tag", "", vec![words(&["v1", "The first"])]);
    assert_eq!(git(&r, &["tag"]), "v1");
    d.run("tag.delete", &format!("{id} v1"));
    d.run("git.undo", "");
    d.run("branch.delete", &format!("{id} my-topic"));
    assert_eq!(git(&r, &["branch", "--format=%(refname:short)"]), "main");
    d.run("git.undo", "");
    assert_eq!(git(&r, &["branch", "--format=%(refname:short)"]), "main\nmy-topic");

    // A stash and back, new files too.
    put(&r.join("new.txt"), "new\n");
    put(&r.join("1.txt"), "ONE\n");
    d.refresh();
    d.say("stash.save", "", vec![words(&["For later", "true"])]);
    d.run("go.changes", "");
    assert_eq!((d.files(), d.state().empty.as_str()), (vec![], "Nothing has changed"));
    let side = state::side(&d.e.model, d.w);
    let row = side.places.iter().find(|r| r.kind == "stash").unwrap().clone();
    assert_eq!(row.title, "For later");
    d.run("go.stash", &row.arg);
    let files: Vec<String> = d.page().into_iter().filter(|r| r.starts_with("file")).collect();
    assert_eq!(files, ["file M1.txt", "file Anew.txt"]);
    d.run("stash.drop", &row.arg);
    assert_eq!(git(&r, &["stash", "list"]), "");
    d.run("git.undo", "");
    d.run("stash.pop", "");
    assert_eq!(d.files(), ["-M 1.txt", "-N new.txt"]);

    // Changes that are in the way go along when they are asked to.
    git(&r, &["checkout", "-q", "-b", "far", "HEAD~3"]);
    put(&r.join("1.txt"), "other\n");
    git(&r, &["commit", "-q", "-m", "Other", "1.txt"]);
    git(&r, &["stash", "-q"]);
    git(&r, &["checkout", "-q", "main"]);
    put(&r.join("5.txt"), "FIVE\n");
    d.refresh();
    d.say("branch.switch", &format!("{id} far"), vec![Answer::Button(1)]);
    assert!(d.asked.last().unwrap().contains("put aside"), "{:?}", d.asked.last());
    assert_eq!(d.state().branch, "main");
    git(&r, &["checkout", "-q", "--", "5.txt"]);
    put(&r.join("1.txt"), "ours\n");
    put(&r.join("beside.txt"), "beside\n");
    git(&r, &["branch", "-q", "same", "HEAD"]);
    git(&r, &["checkout", "-q", "--", "1.txt"]);
    git(&r, &["checkout", "-q", "same"]);
    put(&r.join("9.txt"), "nine\n");
    git(&r, &["add", "9.txt"]);
    git(&r, &["commit", "-q", "-m", "Nine"]);
    git(&r, &["checkout", "-q", "main"]);
    put(&r.join("9.txt"), "nine\n");
    d.refresh();
    d.say("branch.switch", &format!("{id} same"), vec![Answer::Button(1)]);
    assert_eq!(d.state().branch, "main");
}

#[test]
fn git_flow() {
    let p = Place::new();
    let r = five(&p);
    let mut d = Drive::open(&r);
    d.say("flow.setup", "", vec![words(&["main", "develop", "feature/", "release/", "hotfix/", "v"])]);
    d.say("flow.start", "feature", vec![words(&["loud"])]);
    assert_eq!(d.state().branch, "feature/loud");
    put(&r.join("f.txt"), "f\n");
    d.refresh();
    d.run("file.stage-all", "");
    d.write("A feature");
    d.run("commit.now", "");
    d.say("flow.finish", "", vec![words(&["true"])]);
    assert_eq!(d.state().branch, "develop");
    d.say("flow.start", "release", vec![words(&["1.0"])]);
    d.say("flow.finish", "", vec![words(&["true", "v1.0"])]);
    assert_eq!(git(&r, &["tag"]), "v1.0");
    assert!(git(&r, &["ls-tree", "--name-only", "main"]).contains("f.txt"));
    assert_eq!(git(&r, &["branch", "--format=%(refname:short)"]), "develop\nmain");
}

#[test]
fn looking_through_history() {
    let p = Place::new();
    let r = five(&p);
    git(&r, &["mv", "3.txt", "three.txt"]);
    git(&r, &["commit", "-q", "-m", "Rename three"]);
    put(&r.join("three.txt"), "3\nand more\n");
    git(&r, &["commit", "-q", "-a", "-m", "Say more"]);
    let mut d = Drive::open(&r);
    let id = d.id("r");
    d.run("file.history", &format!("{id} three.txt"));
    assert_eq!(d.log(), ["Say more", "Rename three", "Commit 3"]);
    d.run("file.blame", &format!("{id} three.txt"));
    assert_eq!(d.state().page.head.kind, "blame");
    assert_eq!(d.page(), ["by 3", "by and more"]);
    d.run("page.blamed", "0");
    assert_eq!(d.state().page.head.title, "Commit 3");
    assert_eq!(d.state().of, "");
    d.run("log.search", "commit 4");
    assert_eq!(d.log(), ["Commit 4"]);
    assert_eq!(d.state().page.head.title, "Commit 4");
    d.run("log.search", "");
    assert_eq!(d.log().len(), 7);
    d.run("log.code", "and more");
    assert_eq!(d.log(), ["Say more"]);
    d.run("go.back", "");
    // Two at once are compared.
    d.run("log.select", "0");
    d.run("log.select", "3 add");
    assert_eq!(d.state().page.head.kind, "compare");
    d.run("go.reflog", "");
    assert_eq!(d.log().len(), 7);
    d.run("branch.compare", &format!("{id} HEAD~2"));
    assert_eq!(d.log(), ["Say more", "Rename three"]);
}

#[test]
fn only_what_a_branch_did_itself() {
    let p = Place::new();
    let r = p.repo("r");
    // Each a minute after the one before, so that their order is certain.
    let now = std::cell::Cell::new(1_900_000_000u64);
    let dated = |args: &[&str]| {
        now.set(now.get() + 60);
        let at = format!("{} +0000", now.get());
        let o = Command::new("git").current_dir(&r).args(args).envs([("GIT_CONFIG_GLOBAL", "/dev/null"), ("GIT_AUTHOR_DATE", at.as_str()), ("GIT_COMMITTER_DATE", at.as_str())]).output().unwrap();
        assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    };
    let commit = |name: &str| {
        put(&r.join(format!("{name}.txt")), name);
        git(&r, &["add", "-A"]);
        dated(&["commit", "-q", "-m", name]);
    };
    commit("Begin");
    git(&r, &["checkout", "-q", "-b", "topic"]);
    commit("Topic 1");
    commit("Topic 2");
    let topic = git(&r, &["rev-parse", "HEAD"]);
    git(&r, &["checkout", "-q", "main"]);
    commit("Main 1");
    dated(&["merge", "-q", "--no-ff", "-m", "Merge topic", "topic"]);
    commit("Main 2");
    git(&r, &["checkout", "-q", "-b", "next"]);
    commit("Next 1");
    git(&r, &["checkout", "-q", "main"]);
    let mut d = Drive::open(&r);
    let id = d.id("r");
    let on = |d: &Drive| dendrolith_app::run::state(&d.e.model, d.w, "view.own");
    // It is about the history only.
    d.run("view.own", "");
    assert!(!on(&d).0 && !on(&d).1);
    d.run("go.history", "");
    let all = ["Next 1", "Main 2", "Merge topic", "Main 1", "Topic 2", "Topic 1", "Begin"];
    assert_eq!(d.log(), all);
    // The picked commit came with a merge: that merge is picked instead.
    d.run("log.select", "4");
    d.run("view.own", "");
    assert_eq!(d.log(), ["Main 2", "Merge topic", "Main 1", "Begin"]);
    let s = d.state();
    assert_eq!((s.own, s.can_own, s.straight, s.of.as_str(), s.page.head.title.as_str(), s.show_row), (true, true, true, "main", "Main 1", 2));
    assert!(on(&d).0 && on(&d).1);
    // Another branch, also only itself; and the choice stays.
    d.run("go.branch", &format!("{id} topic"));
    assert_eq!((d.log(), d.state().of.as_str()), (vec!["Topic 2".to_string(), "Topic 1".into(), "Begin".into()], "topic"));
    d.run("go.branch", &format!("{id} next"));
    assert_eq!(d.log(), ["Next 1", "Main 2", "Merge topic", "Main 1", "Begin"]);
    // A merge is still known as one: nothing under it is rewritten.
    d.run("go.history", "");
    let head = git(&r, &["rev-parse", "HEAD"]);
    d.run("log.select", "2");
    d.answers = vec![Answer::Button(0)].into();
    d.run("log.drop", "");
    assert_eq!((git(&r, &["rev-parse", "HEAD"]), d.asked.len()), (head, 1));
    // The reflog and a file are of everything, as before.
    d.run("go.reflog", "");
    assert!(!on(&d).0 && !d.state().can_own);
    // A commit that somebody asks for is shown, whatever that takes.
    d.run("go.commit", &format!("{id} {topic}"));
    assert_eq!((d.log().len(), d.state().own, d.state().page.head.title.as_str()), (7, false, "Topic 2"));
    d.run("view.own", "");
    d.run("log.search", "main");
    assert_eq!(d.log(), ["Main 2", "Main 1"]);
    d.run("log.search", "");
    d.run("view.own", "");
    assert_eq!(d.log(), all);
    // It begins as it ended.
    d.run("view.own", "");
    d.e.close();
    let mut e = Drive::begin(std::mem::replace(&mut d._support, tempfile::tempdir().unwrap()));
    let out = e.e.start(vec![], vec!["en".into()]);
    e.take(out);
    e.wait();
    assert_eq!((e.state().own, e.log().len()), (true, 4));
}

#[test]
fn own_commits_of_all() {
    let p = Place::new();
    let app = p.nested();
    let tool = app.join("tool");
    git(&tool, &["checkout", "-q", "-b", "side"]);
    put(&tool.join("side.txt"), "one\n");
    git(&tool, &["add", "-A"]);
    git(&tool, &["commit", "-q", "-m", "On the side"]);
    git(&tool, &["checkout", "-q", "main"]);
    let mut d = Drive::open(&app);
    d.run("go.all", "");
    d.run("go.history", "");
    let n = d.log().len();
    assert!(d.log().contains(&"On the side".to_string()));
    d.run("view.own", "");
    assert_eq!((d.log().len(), d.log().contains(&"On the side".to_string()), d.state().of.as_str()), (n - 1, false, ""));
}

#[test]
fn palette_and_menus() {
    let p = Place::new();
    let app = p.nested();
    let mut d = Drive::open(&app);
    d.run("palette.known", "");
    d.run("palette.query", "dee");
    assert_eq!(d.state().palette.unwrap().rows[0].title, "deep");
    d.run("palette.take", "");
    assert_eq!(d.state().title, "deep");
    assert!(d.state().palette.is_none());
    d.run("palette.files", "");
    assert_eq!(d.state().palette.unwrap().rows.len(), 1);
    d.run("palette.close", "");
    d.run("palette.branches", "");
    d.run("palette.query", "main");
    d.run("palette.take", "");
    assert_eq!(d.state().branch, "main");
    // Every thing of the sidebar has a menu, and every command in it is known.
    for r in ["app", "lib", "deep", "tool"] {
        d.run("go.repo", &d.id(r));
        let side = state::side(&d.e.model, d.w);
        for s in side.repos.iter().chain(&side.places).filter(|s| !s.menu.is_empty()) {
            let arg = if s.menu == "remote" { &s.detail } else { &s.arg };
            let menu = menus::context(&d.e.model, d.w, &s.menu, arg);
            assert!(!menu.is_empty(), "{s:?}");
        }
    }
    assert!(menus::bar(&d.e.model, d.w).len() > 100);
}

/// Every command of the menus at every place: none falls, whatever is there.
#[test]
fn no_command_falls() {
    let p = Place::new();
    let app = p.nested();
    put(&app.join("app.txt"), "changed\n");
    put(&app.join("lib/new.txt"), "new\n");
    let mut d = Drive::open(&app);
    let ids: Vec<&str> = dendrolith_app::commands::all().iter().map(|c| c.id).filter(|i| !i.is_empty()).collect();
    for place in ["go.all", "go.changes", "go.history", "go.reflog"] {
        for id in &ids {
            if ["file.new-window", "file.close", "repo.gc"].contains(id) {
                continue;
            }
            // Everything that is asked is answered by no.
            d.answers = (0..4).map(|_| Answer::None).collect();
            d.run(place, "");
            d.run(id, "");
        }
    }
}

#[test]
fn it_begins_where_it_ended() {
    let p = Place::new();
    let app = p.nested();
    let mut d = Drive::open(&app);
    d.run("go.repo", &d.id("lib"));
    d.write("Not done yet");
    d.run("go.history", "");
    d.run("side.fold", "tags");
    d.e.close();
    let mut e = Drive::begin(std::mem::replace(&mut d._support, tempfile::tempdir().unwrap()));
    let out = e.e.start(vec![], vec!["en".into()]);
    e.take(out);
    e.wait();
    assert_eq!((e.state().title.as_str(), e.state().place.as_str()), ("lib", "history"));
    e.run("go.changes", "");
    assert_eq!(e.state().draft.subject, "Not done yet");
    // What isn't there any more is told of and forgotten.
    e.answers = vec![Answer::Button(1)].into();
    e.run("file.open-path", p.at("nowhere").to_str().unwrap());
}
