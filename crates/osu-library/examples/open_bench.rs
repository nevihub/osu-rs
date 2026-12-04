//! Times `Library::open` on the real index and reports the heap it leaves behind.
//!
//! `cargo run -p osu-library --release --example open_bench -- [runs]`
//! The first run after the index changed reads the JSON and writes the cache; later ones read the cache.
//! Heap numbers come from a counting allocator: `live` is what the open library still holds,
//! `peak` is the highest heap use during the open.

use osu_library::Library;
use std::alloc::{GlobalAlloc, Layout, System};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: forwards to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let now = LIVE.fetch_add(l.size(), Ordering::Relaxed) + l.size();
        PEAK.fetch_max(now, Ordering::Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        LIVE.fetch_sub(l.size(), Ordering::Relaxed);
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if n >= l.size() {
            let now = LIVE.fetch_add(n - l.size(), Ordering::Relaxed) + (n - l.size());
            PEAK.fetch_max(now, Ordering::Relaxed);
        } else {
            LIVE.fetch_sub(l.size() - n, Ordering::Relaxed);
        }
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static A: Counting = Counting;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let runs: usize = args.iter().find_map(|a| a.parse().ok()).unwrap_or(7);
    let index = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reference/library/index.json");
    let songs = std::env::temp_dir().join("osu-rs-no-songs");
    let mut times = Vec::new();
    for i in 0..runs {
        let base = LIVE.load(Ordering::Relaxed);
        PEAK.store(base, Ordering::Relaxed);
        let t = Instant::now();
        let lib = Library::open(Some(&index), &songs).expect("open");
        let source = lib.index_source();
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        let live = LIVE.load(Ordering::Relaxed) - base;
        let peak = PEAK.load(Ordering::Relaxed) - base;
        println!("run {i}: {ms:.1} ms ({source:?}), {} sets, live {:.1} MiB, peak {:.1} MiB", lib.sets().len(), live as f64 / 1048576.0, peak as f64 / 1048576.0);
        times.push(ms);
        drop(lib);
    }
    times.sort_by(|a, b| a.total_cmp(b));
    println!("median {:.1} ms, min {:.1} ms over {runs} runs", times[runs / 2], times[0]);
}
