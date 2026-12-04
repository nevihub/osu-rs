//! Rough cost of `Judge::update` on a dense map, and a check that it does not allocate once warmed up.
//!
//! cargo run --release -p osu-judge --example bench_update -- <map.osu> <frames.json> [--mods NM] [--rounds 20]
//!
//! The passes are recorded once with `run_replay_observed`, then replayed into a fresh `Judge` (after `reset`),
//! so the timed loop is only `update` calls with an output buffer that already has room.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

use osu_core::{load_playable, Mods, Vec2};
use osu_judge::golden::parse_frames;
use osu_judge::{run_replay_observed, Judge, Judgement};

struct Counting;

static ALLOCS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static A: Counting = Counting;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut positional = Vec::new();
    let mut mods = "NM".to_string();
    let mut rounds = 20usize;

    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--mods" => mods = it.next().expect("--mods needs a value").clone(),
            "--rounds" => rounds = it.next().expect("--rounds needs a value").parse().expect("rounds is a number"),
            _ => positional.push(a.clone()),
        }
    }

    let [map_path, frames_path] = positional.as_slice() else {
        eprintln!("usage: bench_update <map.osu> <frames.json> [--mods NM] [--rounds 20]");
        std::process::exit(2);
    };

    let mods = Mods::from_codes(&mods).expect("mods");
    let map = Arc::new(load_playable(&std::fs::read(map_path).expect("read map"), &mods).expect("load map"));
    let frames = parse_frames(&serde_json::from_str(&std::fs::read_to_string(frames_path).expect("read frames")).expect("json")).expect("frames");

    // Record the passes.
    let mut passes: Vec<(f64, Vec2, bool, bool)> = Vec::new();
    let outcome = run_replay_observed(Arc::clone(&map), &frames.frames, &mut |f, _| passes.push((f.time, Vec2::new(f.x, f.y), f.left, f.right)));
    println!("{} objects, {} judgements, {} update passes", map.objects.len(), outcome.judgements.len(), passes.len());

    let mut judge = Judge::new(Arc::clone(&map));
    let mut out: Vec<Judgement> = Vec::with_capacity(outcome.judgements.len() + 64);

    // Warm-up round, then timed rounds. Allocations are counted over the timed update calls only.
    let mut best = f64::INFINITY;
    let mut total_allocs = 0usize;
    let mut total_ns = 0.0;

    for round in 0..=rounds {
        judge.reset();
        out.clear();

        let before = ALLOCS.load(Ordering::Relaxed);
        let start = Instant::now();

        for &(t, pos, l, r) in &passes {
            judge.update(t, pos, l, r, &mut out);
        }

        let elapsed = start.elapsed().as_nanos() as f64;
        let allocs = ALLOCS.load(Ordering::Relaxed) - before;

        assert_eq!(out.len(), outcome.judgements.len(), "a replayed round must give the same judgements");

        if round == 0 {
            println!("warm-up round: {allocs} allocations in {} updates", passes.len());
            continue;
        }

        best = best.min(elapsed);
        total_allocs += allocs;
        total_ns += elapsed;
    }

    let per_update_best = best / passes.len() as f64;
    let per_update_mean = total_ns / (rounds as f64 * passes.len() as f64);
    println!("timed rounds: {rounds}; allocations in timed update calls: {total_allocs}");
    println!("ns per update: best round {per_update_best:.1}, mean {per_update_mean:.1}");
}
