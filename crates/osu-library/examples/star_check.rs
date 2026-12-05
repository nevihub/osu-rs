//! Measuring tool for the star-rating worker (not used by the game).
//!
//! `star_check accuracy <index.json> [N]`  compares our nomod stars with lazer's stored value for N lazer maps
//!                                         (evenly spread), and for every map file in reference/maps.
//! `star_check worker <stable-songs> <cache-dir-copy> [limit]`  runs the background worker over the stable library
//!                                         (cache dir must hold a copy of stable-index-v1.bin; ratings go there).
//! `star_check panics <stable-songs> <cache-dir-copy> [limit]`  rates in the foreground with catch_unwind.

use osu_library::{DifficultyRef, Library, SetId, StarWorker};
use std::path::Path;
use std::time::{Duration, Instant};

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(String::as_str) {
        Some("accuracy") => accuracy(Path::new(&a[2]), a.get(3).and_then(|s| s.parse().ok()).unwrap_or(500)),
        Some("worker") => worker(Path::new(&a[2]), Path::new(&a[3]), a.get(4).and_then(|s| s.parse().ok())),
        Some("panics") => panics(Path::new(&a[2]), Path::new(&a[3]), a.get(4).and_then(|s| s.parse().ok())),
        _ => eprintln!("see the file header"),
    }
}

fn accuracy(index: &Path, n: usize) {
    let lib = Library::open_with_cache(Some(index), Path::new("nonexistent-songs-dir"), None).unwrap();
    let mut all = Vec::new();
    for (si, s) in lib.sets().iter().enumerate() {
        for (di, d) in s.difficulties.iter().enumerate() {
            if d.star_rating.is_some() {
                all.push(DifficultyRef { set: SetId(si), index: di });
            }
        }
    }
    let step = (all.len() / n).max(1);
    let (mut diffs, mut worst, mut fails, mut over) = (Vec::new(), (0.0f64, String::new()), 0, 0);
    let t = Instant::now();
    for r in all.iter().step_by(step) {
        let (set, d) = lib.difficulty(*r).unwrap();
        let Ok(bytes) = lib.read_osu(*r) else { continue };
        match osu_pp::stars(&bytes, &osu_pp::Mods::NOMOD) {
            Ok(ours) => {
                let e = ours - d.star_rating.unwrap();
                if e.abs() > 0.01 {
                    over += 1;
                }
                if e.abs() > worst.0.abs() {
                    worst = (e, format!("{} - {} [{}] ours {ours:.4} lazer {:.4}", set.artist, set.title, d.name, d.star_rating.unwrap()));
                }
                diffs.push(e);
            }
            Err(_) => fails += 1,
        }
    }
    report("lazer library sample", &diffs, fails, over, &worst, t.elapsed());
    // reference/maps: match by md5 against the index.
    let mut md5s = std::collections::HashMap::new();
    for (si, s) in lib.sets().iter().enumerate() {
        for (di, d) in s.difficulties.iter().enumerate() {
            if let (Some(m), Some(st)) = (&d.md5, d.star_rating) {
                md5s.insert(m.clone(), (st, DifficultyRef { set: SetId(si), index: di }));
            }
        }
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/maps");
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.extension().is_none_or(|x| x != "osu") {
            continue;
        }
        let b = std::fs::read(&p).unwrap();
        let m = format!("{:x}", md5::compute(&b));
        let ours = osu_pp::stars(&b, &osu_pp::Mods::NOMOD).map(|s| format!("{s:.4}")).unwrap_or_else(|e| e.to_string());
        match md5s.get(&m) {
            Some((st, _)) => println!("{:<22} ours {ours}  lazer {st:.4}", p.file_name().unwrap().to_string_lossy()),
            None => println!("{:<22} ours {ours}  lazer (map not in the library)", p.file_name().unwrap().to_string_lossy()),
        }
    }
}

fn report(what: &str, diffs: &[f64], fails: usize, over: usize, worst: &(f64, String), took: Duration) {
    let mut abs: Vec<f64> = diffs.iter().map(|d| d.abs()).collect();
    abs.sort_by(f64::total_cmp);
    let mean = abs.iter().sum::<f64>() / abs.len().max(1) as f64;
    let p = |q: f64| abs.get(((abs.len() as f64 * q) as usize).min(abs.len().saturating_sub(1))).copied().unwrap_or(0.0);
    println!(
        "{what}: {} maps ({fails} failed), |ours-lazer| mean {mean:.5} median {:.5} p95 {:.5} p99 {:.5} max {:.5}; {over} differ by more than 0.01; took {:.1}s\n  worst: {}",
        abs.len(),
        p(0.5),
        p(0.95),
        p(0.99),
        p(1.0),
        took.as_secs_f64(),
        worst.1
    );
}

fn worker(songs: &Path, cache: &Path, limit: Option<usize>) {
    let mut lib = Library::open_with_stable(None, Path::new("nonexistent-songs-dir"), Some(cache), Some(songs)).unwrap();
    let total: usize = lib.sets().iter().map(|s| s.difficulties.len()).sum();
    println!("library: {} sets, {total} difficulties, {} without stars", lib.sets().len(), lib.sets().iter().flat_map(|s| &s.difficulties).filter(|d| d.star_rating.is_none()).count());
    if let Some(l) = limit {
        // Keep only the first `l` sets to bound the run.
        println!("(limit {l} sets: using the full library but stopping early)");
    }
    let t = Instant::now();
    let w = StarWorker::start(&lib, cache);
    let mut got = 0;
    let (mut seen, mut polls, mut poll_sum, mut poll_max) = (0, 0u32, Duration::ZERO, Duration::ZERO);
    let mut last = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(4)); // a 240 Hz frame
        let p = Instant::now();
        let up = if w.generation() != seen { w.drain() } else { Vec::new() };
        seen = w.generation();
        got += lib.apply_stars(&up);
        let pt = p.elapsed();
        polls += 1;
        poll_sum += pt;
        poll_max = poll_max.max(pt);
        let (done, tot) = w.counts();
        if last.elapsed() > Duration::from_secs(10) {
            println!("  {done}/{tot} after {:.0}s, busy {:.0}s", t.elapsed().as_secs_f64(), w.busy_seconds());
            last = Instant::now();
        }
        if w.is_finished() || limit.is_some_and(|l| done >= l) {
            break;
        }
    }
    got += lib.apply_stars(&w.drain());
    let (done, tot) = w.counts();
    let wall = t.elapsed().as_secs_f64();
    println!("rated {done}/{tot} ({got} applied) in {wall:.1}s wall, busy {:.1}s => {:.2} ms per map", w.busy_seconds(), w.busy_seconds() * 1000.0 / done.max(1) as f64);
    println!("menu-side poll (generation + drain + apply): {polls} polls, mean {:?}, max {:?}", poll_sum / polls.max(1), poll_max);
    drop(w);
    std::thread::sleep(Duration::from_millis(500));
}

fn panics(songs: &Path, cache: &Path, limit: Option<usize>) {
    let lib = Library::open_with_stable(None, Path::new("nonexistent-songs-dir"), Some(cache), Some(songs)).unwrap();
    let (mut n, mut ok, mut err, mut pan) = (0usize, 0usize, 0usize, 0usize);
    let mut times = Vec::new();
    'o: for (si, s) in lib.sets().iter().enumerate() {
        for di in 0..s.difficulties.len() {
            let r = DifficultyRef { set: SetId(si), index: di };
            let Ok(b) = lib.read_osu(r) else { continue };
            let t = Instant::now();
            if std::env::var_os("STAR_TRACE").is_some() {
                println!("now {si} [{}] {} bytes", s.title, b.len());
            }
            match std::panic::catch_unwind(|| osu_pp::stars(&b, &osu_pp::Mods::NOMOD)) {
                Ok(Ok(_)) => ok += 1,
                Ok(Err(_)) => err += 1,
                Err(_) => {
                    pan += 1;
                    println!("PANIC: {} [{}]", s.title, s.difficulties[di].name);
                }
            }
            times.push(t.elapsed().as_secs_f64() * 1000.0);
            n += 1;
            if n % 5000 == 0 {
                println!("  {n} maps, {:.0}s of calculator+read time so far, {pan} panics", times.iter().sum::<f64>() / 1000.0);
            }
            if limit.is_some_and(|l| n >= l) {
                break 'o;
            }
        }
    }
    times.sort_by(f64::total_cmp);
    let sum: f64 = times.iter().sum();
    println!("{n} maps: {ok} rated, {err} errors, {pan} panics; ms per map mean {:.2} median {:.2} p99 {:.2} max {:.1}; total {:.1}s", sum / n as f64, times[n / 2], times[n * 99 / 100], times[n - 1], sum / 1000.0);
}
