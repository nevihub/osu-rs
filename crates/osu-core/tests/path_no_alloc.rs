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

fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}
