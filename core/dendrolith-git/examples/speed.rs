//! How long the common questions take: `cargo run --release --example speed -- folder …`
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use dendrolith_git::{detail, find, log, refs, run, status};

fn time<T>(what: &str, mut f: impl FnMut() -> T) -> T {
    let mut all: Vec<f64> = vec![];
    let mut out = None;
    for _ in 0..5 {
        let t = Instant::now();
        out = Some(f());
        all.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    all.sort_by(f64::total_cmp);
    println!("{:8.1} ms  {what}", all[2]);
    out.unwrap()
}

fn main() {
    let go = AtomicBool::new(false);
    run::exe();
    for a in std::env::args().skip(1) {
        let d = Path::new(&a);
        println!("{a}");
        let f = time("find repositories", || find::find(d, &go));
        println!("             {} found", f.len());
        time("status of all, at once", || {
            std::thread::scope(|s| {
                let all: Vec<_> = f.iter().filter(|f| !f.empty && f.kind != find::Kind::Folder).map(|f| s.spawn(|| status::read(&f.path, &f.git))).collect();
                all.into_iter().filter_map(|h| h.join().unwrap().ok()).map(|s| s.entries.len()).sum::<usize>()
            })
        });
        let Some(r) = f.iter().find(|f| f.kind == find::Kind::Root) else { continue };
        time("refs", || refs::read(&r.path).unwrap().tags.len());
        time("first 400 commits", || log::read(&r.path, &log::Spec::default(), 400, &go).unwrap().len());
        let l = time("whole history", || log::read(&r.path, &log::Spec::default(), 0, &go).unwrap());
        println!("             {} commits", l.len());
        time("search it", || l.search("parser").len());
        time("a commit", || (detail::commit(&r.path, "HEAD").unwrap(), detail::changes(&r.path, None, "HEAD", None, false, 3, &go).unwrap().lines.len()).1);
    }
}
