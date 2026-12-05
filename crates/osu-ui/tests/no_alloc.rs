//! A steady-state frame (clock moves, transforms and loops run, flow containers lay out, autosize runs, the tree is walked into a
//! `Scene`) must not touch the heap. A counting global allocator counts every allocation, reallocation and free on the thread that
//! armed it; the test warms up the tree and the scene for a few frames, then requires zero calls over many armed frames.

use osu_render::Scene;
use osu_ui::*;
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

fn count<R>(f: impl FnOnce() -> R) -> (R, usize) {
    HEAP_CALLS.store(0, Ordering::SeqCst);
    ARMED.with(|a| a.set(true));
    let r = f();
    ARMED.with(|a| a.set(false));
    (r, HEAP_CALLS.load(Ordering::SeqCst))
}

/// About 2,000 drawables: panels with boxes under flows and plain containers, looping and one-shot transforms, an autosize container.
fn build(tree: &mut Tree) -> usize {
    let root = tree.root();
    tree.set_size(root, v2(1920.0, 1080.0));
    for p in 0..20 {
        let flowing = p % 2 == 0;
        let panel = tree.add(root, if flowing { Kind::FillFlow } else { Kind::Container });
        tree.set_position(panel, v2((p % 5) as f32 * 380.0, (p / 5) as f32 * 260.0));
        if flowing {
            tree.set_size(panel, v2(360.0, 240.0));
            tree.set_spacing(panel, v2(2.0, 2.0));
        } else {
            tree.set_auto_size_axes(panel, Axes::BOTH);
        }
        tree.set_masking(panel, true);
        for i in 0..99 {
            let b = tree.add(panel, Kind::Box);
            tree.set_size(b, v2(20.0 + (i % 7) as f32 * 3.0, 15.0 + (i % 5) as f32 * 2.0));
            tree.set_colour(b, ColourInfo::from_color4(Color4::new(0.2 + (i % 8) as f32 / 10.0, 0.5, 0.9, 1.0)));
            if !flowing {
                tree.set_position(b, v2((i % 11) as f32 * 30.0, (i / 11) as f32 * 24.0));
            }
            if i % 3 == 0 {
                // an endless loop on alpha and rotation
                let s = tree.apply_op(b, Op::FadeTo { alpha: 0.4, duration: 400.0 + i as f64, easing: Easing::InOutSine });
                let s = tree.seq_then(s, 0.0);
                let s = tree.seq_append_op(s, Op::FadeTo { alpha: 1.0, duration: 300.0, easing: Easing::OutQuint });
                tree.seq_loop(s, 100.0);
                tree.apply_op(b, Op::RotateTo { rotation: 20.0 + i as f32, duration: 120.0, easing: Easing::OutElastic });
            } else if i % 3 == 1 {
                // a one-shot that finishes during the warm-up
                tree.apply_op(b, Op::ScaleTo { scale: v2(1.5, 1.5), duration: 50.0, easing: Easing::OutBack });
            }
        }
    }
    tree.node_count()
}

#[test]
fn update_and_emit_do_not_allocate_in_steady_state() {
    let mut tree = Tree::new();
    let n = build(&mut tree);
    assert!(n >= 2000, "the tree should have about 2000 drawables, has {n}");
    let mut scene = Scene::new();
    let mut emitter = Emitter::new();

    let mut time = 0.0;
    for _ in 0..30 {
        time += 16.0;
        tree.set_clock_time(ClockId(0), time);
        tree.update();
        scene.clear();
        emitter.emit(&tree, &mut scene, EmitOptions::default());
    }
    assert!(scene.len() > 1000, "the scene should hold the boxes, has {}", scene.len());

    let ((), calls) = count(|| {
        for _ in 0..120 {
            time += 16.0;
            tree.set_clock_time(ClockId(0), time);
            tree.update();
            scene.clear();
            emitter.emit(&tree, &mut scene, EmitOptions::default());
        }
    });
    assert_eq!(calls, 0, "a steady-state frame touched the heap {calls} times over 120 frames");
}
