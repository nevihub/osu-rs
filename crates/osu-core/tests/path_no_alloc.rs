//! `SliderPath::path_to_progress_into` reuses the caller's buffer: once the capacity is reached a call does not touch the heap.

use osu_core::{load_playable, HitObjectKind, Mods};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counting;

static HEAP_CALLS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
}

fn note() {
    if ARMED.try_with(Cell::get).unwrap_or(false) {
        HEAP_CALLS.fetch_add(1, Ordering::Relaxed);
    }
}

// SAFETY: forwards to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        note();
        // SAFETY: the caller upholds `GlobalAlloc::alloc`'s contract; forward the request unchanged.
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        note();
        // SAFETY: the caller passes a live allocation from this allocator for `l`; forward the free unchanged.
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        note();
        // SAFETY: the caller upholds `GlobalAlloc::realloc`'s contract; forward the resize unchanged.
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static A: Counting = Counting;

#[test]
fn reusing_the_buffer_does_not_allocate() {
    let dir = manifest_dir().join("../../reference/maps");
    let map = load_playable(&std::fs::read(dir.join("repeat_sliders.osu")).expect("map"), &Mods::none()).expect("loads");
    let sliders: Vec<_> = map.objects.iter().filter_map(|o| if let HitObjectKind::Slider(s) = &o.kind { Some(s) } else { None }).collect();
    assert!(!sliders.is_empty());
    let mut buf = Vec::new();
    // warm the buffer to the longest full path
    for s in &sliders {
        s.path.path_to_progress_into(&mut buf, 0.0, 1.0);
    }
    HEAP_CALLS.store(0, Ordering::SeqCst);
    ARMED.with(|a| a.set(true));
    for s in &sliders {
        for (p0, p1) in [(0.0, 1.0), (0.0, 0.4), (0.3, 0.9)] {
            s.path.path_to_progress_into(&mut buf, p0, p1);
        }
    }
    ARMED.with(|a| a.set(false));
    assert_eq!(HEAP_CALLS.load(Ordering::SeqCst), 0);
}

/// Audit finding 9 regression: one `load_playable` must not heap-collect every hit-object line into a
/// `Vec<&str>`, nor clone every slider's control points for the distance check. `heap_calls` counts
/// alloc+dealloc+realloc on the loading thread. Before the fix one load was 101,759 heap calls on
/// long_hard.osu and 8,119 on catmull.osu; after it they are 91,384 and 7,079 (each Catmull slider still
/// clones once, for the unoptimised distance check). The bounds sit between the two so the old code fails
/// while small unrelated drift does not. The printed time is corrected only by eye: this Mac builds with
/// other workers, so timings here are rough.
#[test]
fn load_playable_heap_calls_and_time() {
    use osu_core::PathType;
    let dir = manifest_dir().join("../../reference/maps");
    for (name, max_calls) in [("long_hard.osu", 96_000usize), ("catmull.osu", 7_800usize)] {
        let bytes = std::fs::read(dir.join(name)).expect("map");
        let mods = Mods::none();
        // Warm once so any one-off lazy init is outside the counted and timed runs.
        let _ = load_playable(&bytes, &mods).expect("map loads");
        HEAP_CALLS.store(0, Ordering::SeqCst);
        ARMED.with(|a| a.set(true));
        let map = load_playable(&bytes, &mods).expect("map loads");
        let (objects, sliders, catmull) = {
            let mut sliders = 0usize;
            let mut catmull = 0usize;
            for o in &map.objects {
                if let HitObjectKind::Slider(s) = &o.kind {
                    sliders += 1;
                    if s.path.control_points().iter().any(|c| c.path_type == Some(PathType::Catmull)) {
                        catmull += 1;
                    }
                }
            }
            (map.objects.len(), sliders, catmull)
        };
        ARMED.with(|a| a.set(false));
        let calls = HEAP_CALLS.load(Ordering::SeqCst);
        drop(map);
        let start = std::time::Instant::now();
        let mut total_objects = 0usize;
        for _ in 0..20 {
            let m = load_playable(&bytes, &mods).expect("map loads");
            total_objects += m.objects.len();
        }
        let elapsed = start.elapsed();
        eprintln!(
            "LOAD_PLAYABLE {name} objects={objects} sliders={sliders} catmull={catmull} heap_calls_one_load={calls} \
             time_twenty_loads={elapsed:?} per_load={:?} timed_objects={total_objects}",
            elapsed / 20
        );
        assert_eq!(total_objects, objects * 20, "timed loads of {name} returned different objects");
        assert!(calls <= max_calls, "{name}: {calls} heap calls in one load, over the {max_calls} bound (audit finding 9)");
    }
}

fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}
