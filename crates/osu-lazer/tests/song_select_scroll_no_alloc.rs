//! Scrolling song select's carousel (and searching it) must not allocate in steady state: panels are pooled (`view.rs`: a panel that
//! leaves the screen is detached with all its state and comes back through `attach` + `prepare`, as lazer's `DrawablePool`s do), the
//! view keeps its scratch vectors, and the model's scroll and display range work in place.
//!
//! Same method as `crates/osu-ui/tests/no_alloc.rs`: a counting global allocator counts every allocation, reallocation and free on
//! the thread that armed it. The test warms the screen up (the pools reach the size a screen needs), then requires zero calls over
//! frames of wheel scrolling on the synthetic 82k-difficulty library. `DEBUG_ALLOC=1` prints where the first calls came from.
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/test-support/skip.rs"));


use osu_lazer::song_select::slice::{SliceConfig, SongSelectSlice};
use osu_lazer::song_select::synthetic::synthetic_library;
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counting;

static HEAP_CALLS: AtomicUsize = AtomicUsize::new(0);
static PRINTED: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
}

fn note() {
    if ARMED.try_with(Cell::get).unwrap_or(false) {
        let n = HEAP_CALLS.fetch_add(1, Ordering::Relaxed);
        if n < 12 && std::env::var_os("DEBUG_ALLOC").is_some() && PRINTED.fetch_add(1, Ordering::Relaxed) < 12 {
            // the capture allocates: disarm while it runs
            ARMED.with(|a| a.set(false));
            let bt = std::backtrace::Backtrace::force_capture().to_string();
            let frames: Vec<&str> = bt.lines().filter(|l| l.contains("osu_") && !l.contains("no_alloc")).take(8).collect();
            eprintln!("alloc #{n}:\n  {}", frames.join("\n  "));
            ARMED.with(|a| a.set(true));
        }
    }
}

// SAFETY: forwards to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        note();
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        note();
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        note();
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static A: Counting = Counting;

fn count<R>(f: impl FnOnce() -> R) -> (R, usize) {
    HEAP_CALLS.store(0, Ordering::SeqCst);
    ARMED.with(|a| a.set(true));
    let r = f();
    ARMED.with(|a| a.set(false));
    (r, HEAP_CALLS.load(Ordering::SeqCst))
}

fn frame(s: &mut SongSelectSlice, t: &mut f64) {
    *t += 16.0;
    s.step_app(*t, 16.0);
}

#[test]
fn scrolling_the_82k_library_allocates_nothing_in_steady_state() {
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.assets/lazer");
    if !assets.join("resources").exists() && !assets.exists() {
        skipped!("no .assets/lazer");
        return;
    }
    let sets = synthetic_library(20_500, 4);
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: Vec::new(), assets, sets, select: Some((10_000, 0)), script: serde_json::Value::Null };
    let mut s = SongSelectSlice::new(cfg);
    let mut t = 0.0;
    // settle: the selection scrolls into view; then scroll up and down through a lot of the list so that the pools reach the size a
    // screen needs and every buffer has seen its largest frame
    for _ in 0..200 {
        frame(&mut s, &mut t);
    }
    for i in 0..4000 {
        if i % 3 == 0 {
            s.screen.model.on_scroll(if (i / 600) % 2 == 0 { -2.0 } else { 2.0 });
        }
        frame(&mut s, &mut t);
    }
    for _ in 0..200 {
        frame(&mut s, &mut t);
    }
    let made = s.screen.view.made;
    let reused = s.screen.view.reused;
    let (_, calls) = count(|| {
        for i in 0..1500 {
            if i % 3 == 0 {
                s.screen.model.on_scroll(if (i / 400) % 2 == 0 { -1.0 } else { 1.0 });
            }
            frame(&mut s, &mut t);
        }
    });
    let after = s.screen.view.made;
    let came_back = s.screen.view.reused - reused;
    println!("panels made while scrolling: before {made:?}, after {after:?}; {came_back} panels came back from the pools; heap calls over 1500 frames: {calls}");
    assert!(came_back > 100, "the scroll did not move panels through the pools ({came_back})");
    assert_eq!(made, after, "the pools had to make panels in steady state");
    assert_eq!(calls, 0, "scrolling allocated {calls} times (DEBUG_ALLOC=1 shows where)");
}
