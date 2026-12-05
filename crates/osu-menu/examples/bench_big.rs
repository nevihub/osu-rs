//! Headless bench on the big library:
//! `cargo run --release -p osu-menu --example bench_big -- <cache dir holding stable-index-v1.bin> [stable songs path]`.
//! The stable folder itself is never opened; its path only has to match the one stored in the cache.
use osu_library::Library;
use osu_menu::{Menu, PreparedModel};
use std::path::PathBuf;
use std::time::Instant;

fn working_set_mb() -> f64 {
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command", &format!("(Get-Process -Id {}).WorkingSet64 / 1MB", std::process::id())])
        .output()
        .ok();
    out.and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse().ok()).unwrap_or(f64::NAN)
}

fn main() {
    let mut a = std::env::args().skip(1);
    let cache = PathBuf::from(a.next().expect("cache dir"));
    let songs = PathBuf::from(a.next().unwrap_or_else(|| "C:/Games/osu!/Songs".into()));
    let index = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reference/library/index.json");
    let index = index.exists().then_some(index);
    let own = std::env::temp_dir().join("osu-bench-no-songs");
    println!("start working set {:.0} MB", working_set_mb());
    let t = Instant::now();
    let lib = Library::open_with_stable(index.as_deref(), &own, Some(&cache), Some(&songs)).expect("open");
    let diffs: usize = lib.sets().iter().map(|s| s.difficulties.len()).sum();
    println!(
        "Library::open_with_stable {:.1} ms, {} sets, {} difficulties, stable sets {}",
        t.elapsed().as_secs_f64() * 1e3,
        lib.sets().len(),
        diffs,
        lib.stable_set_count()
    );
    println!("after library working set {:.0} MB", working_set_mb());
    let t = Instant::now();
    let mut menu = Menu::new(&lib);
    println!("Menu::new {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    println!("after menu working set {:.0} MB", working_set_mb());
    let mut q = String::new();
    for c in "love live sunshine".chars() {
        q.push(c);
        // The same keystroke 25 times (set_query refilters from scratch each time); the minimum and median are shown.
        let mut v: Vec<f64> = (0..25)
            .map(|_| {
                let t = Instant::now();
                menu.set_query(&q);
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        v.sort_by(f64::total_cmp);
        println!("query {q:?}: min {:.2} ms, median {:.2} ms, {:?}", v[0], v[12], menu.result_counts());
    }
    menu.set_query("");
    let t = Instant::now();
    let prepared = PreparedModel::new(&lib);
    println!("PreparedModel::new (worker thread part of a swap) {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let t = Instant::now();
    menu.replace_library_with(&lib, prepared);
    println!("replace_library_with (UI thread part of a swap) {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let t = Instant::now();
    menu.replace_library(&lib);
    println!("replace_library (old way, all on the UI thread) {:.1} ms", t.elapsed().as_secs_f64() * 1e3);
    let t = Instant::now();
    let h = lib.search("love live");
    println!("Library::search 'love live' (first call, builds haystacks) {:.1} ms -> {} hits", t.elapsed().as_secs_f64() * 1e3, h.len());
    let t = Instant::now();
    let h = lib.search("love live");
    println!("Library::search again {:.2} ms -> {}", t.elapsed().as_secs_f64() * 1e3, h.len());
    println!("end working set {:.0} MB", working_set_mb());
}
