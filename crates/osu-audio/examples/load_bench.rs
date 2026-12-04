//! How long loading a song takes, and the heap it needs. No sound device.
//!
//! `cargo run --release -p osu-audio --example load_bench -- <list.txt> [runs] [start_ms]`
//! `list.txt` has one audio file path per line. Per file, a fresh engine for every run, median over `runs`
//! (default 5) of
//! - `load_music`: decode everything, then install (the call returns when the song can play);
//! - `load_music_streaming(start_ms)` (default 0): the call returns after the head is ready; then the time until the
//!   rest is decoded too, and how far off the estimated length was.
//!
//! Heap numbers come from a counting allocator: `peak` = highest heap use above the start during the call
//! (including the worker's, once it runs), `held` = heap still held after the load finished.

use osu_audio::{AudioConfig, AudioEngine, FakeDeviceConfig};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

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

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

fn mib(b: usize) -> f64 {
    b as f64 / 1048576.0
}

fn engine() -> AudioEngine {
    AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default()).0
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let list = std::fs::read_to_string(&args[0]).expect("list file");
    let runs: usize = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(5);
    let start_ms: f64 = args.get(2).and_then(|a| a.parse().ok()).unwrap_or(0.0);
    for path in list.lines().filter(|l| !l.trim().is_empty()) {
        let bytes = std::fs::read(path).expect("audio file");
        let (mut t_full, mut peak_full, mut held_full, mut frames) = (Vec::new(), 0usize, 0usize, 0usize);
        for _ in 0..runs {
            let e = engine();
            let b = bytes.clone();
            let base = LIVE.load(Ordering::Relaxed);
            PEAK.store(base, Ordering::Relaxed);
            let t = Instant::now();
            let info = e.load_music(b).expect("decode");
            t_full.push(t.elapsed().as_secs_f64() * 1000.0);
            frames = info.frames;
            peak_full = PEAK.load(Ordering::Relaxed) - base;
            held_full = LIVE.load(Ordering::Relaxed) - base;
        }
        println!(
            "{}: {:.0} KiB, {} frames ({:.0} s)\n  load_music:           returns after {:.1} ms; peak heap {:.1} MiB, held {:.1} MiB",
            &path[path.len().saturating_sub(12)..],
            bytes.len() as f64 / 1024.0,
            frames,
            frames as f64 / 44100.0,
            median(&mut t_full),
            mib(peak_full),
            mib(held_full)
        );
        streaming(&bytes, runs, start_ms, frames);
        let _ = (start_ms, Duration::ZERO);
    }
}

fn streaming(bytes: &[u8], runs: usize, start_ms: f64, frames_exact: usize) {
    let (mut t_head, mut t_all, mut peak, mut held, mut est_err) = (Vec::new(), Vec::new(), 0usize, 0usize, 0.0f64);
    for _ in 0..runs {
        let e = engine();
        let b = bytes.to_vec();
        let base = LIVE.load(Ordering::Relaxed);
        PEAK.store(base, Ordering::Relaxed);
        let t = Instant::now();
        let info = e.load_music_streaming(b, start_ms).expect("decode");
        t_head.push(t.elapsed().as_secs_f64() * 1000.0);
        est_err = info.frames as f64 - frames_exact as f64;
        loop {
            let p = e.music_progress().expect("music");
            if p.complete {
                assert_eq!(p.frames, frames_exact, "a streamed load has the same length");
                break;
            }
            assert!(p.error.is_none(), "{:?}", p.error);
            std::thread::sleep(Duration::from_micros(200));
        }
        t_all.push(t.elapsed().as_secs_f64() * 1000.0);
        peak = PEAK.load(Ordering::Relaxed) - base;
        held = LIVE.load(Ordering::Relaxed) - base;
    }
    println!(
        "  load_music_streaming: returns after {:.1} ms; complete after {:.1} ms; peak heap {:.1} MiB, held {:.1} MiB; length estimate off by {est_err:+.0} frames",
        median(&mut t_head),
        median(&mut t_all),
        mib(peak),
        mib(held)
    );
}
