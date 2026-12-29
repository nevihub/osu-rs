//! A steady-state frame (clock moves, transforms and loops run, flow containers lay out, autosize runs, the tree is walked into a
//! `Scene`) must not touch the heap. A counting global allocator counts every allocation, reallocation and free on the thread that
//! armed it; the test warms up the tree and the scene for a few frames, then requires zero calls over many armed frames.
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/test-support/skip.rs"));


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

/// Text and sprites: 90 labels (some with shadows, some fading in loops, in flows under masking panels) and 40 textured sprites that
/// rotate. Once laid out, a frame must not touch the heap either.
#[test]
fn text_and_sprites_do_not_allocate_in_steady_state() {
    let dir = manifest_dir().join("../../.assets/lazer");
    let mut fonts = osu_render::FontStore::new(100.0);
    for w in ["Regular", "Light", "SemiBold", "Bold"] {
        if fonts.add_font_files(&dir, &format!("Fonts.Torus.Torus-{w}")).is_err() {
            skipped!(".assets/lazer has no fonts");
            return;
        }
    }
    let mut textures = TextureStore::new(&dir, "resources", 2.0);
    let disc = textures.get("Gameplay/osu/disc").expect("disc texture");

    let mut tree = Tree::new();
    tree.set_fonts(fonts);
    let root = tree.root();
    tree.set_size(root, v2(1920.0, 1080.0));
    for p in 0..9 {
        let panel = tree.add(root, Kind::FillFlow);
        tree.set_position(panel, v2((p % 3) as f32 * 600.0, (p / 3) as f32 * 340.0));
        tree.set_size(panel, v2(560.0, 300.0));
        tree.set_masking(panel, true);
        tree.set_corner_radius(panel, 12.0);
        tree.set_direction(panel, FillDirection::Vertical);
        for i in 0..10 {
            let t = tree.add(panel, Kind::Text);
            tree.set_font(t, OsuFont::get_font(Typeface::Torus, 14.0 + (i % 3) as f32 * 4.0, FontWeight::Regular, false, false));
            tree.set_text(t, "Score 1234567 and some more words to draw");
            tree.set_shadow(t, i % 2 == 0);
            if i % 3 == 0 {
                let s = tree.apply_op(t, Op::FadeTo { alpha: 0.4, duration: 400.0, easing: Easing::InOutSine });
                let s = tree.seq_then(s, 0.0);
                let s = tree.seq_append_op(s, Op::FadeTo { alpha: 1.0, duration: 300.0, easing: Easing::OutQuint });
                tree.seq_loop(s, 100.0);
            }
        }
    }
    for i in 0..40 {
        let sp = tree.add(root, Kind::Sprite);
        tree.set_texture(sp, Some(disc.clone()));
        tree.set_position(sp, v2(10.0 + (i % 20) as f32 * 90.0, 1000.0 + (i / 20) as f32 * 40.0));
        tree.set_origin(sp, Anchor::CENTRE);
        tree.apply_op(sp, Op::RotateTo { rotation: 90.0, duration: 200.0, easing: Easing::None });
    }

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
    assert!(scene.len() > 1000, "the scene should hold the glyphs and sprites, has {}", scene.len());

    let ((), calls) = count(|| {
        for _ in 0..120 {
            time += 16.0;
            tree.set_clock_time(ClockId(0), time);
            tree.update();
            scene.clear();
            emitter.emit(&tree, &mut scene, EmitOptions::default());
        }
    });
    assert_eq!(calls, 0, "a steady-state text and sprite frame touched the heap {calls} times over 120 frames");
}

/// A pool of panels (a masked container with a flow of boxes, one looping on alpha) that are got, attached under a host and returned when
/// their lifetime ends, one per frame; a subtree is also detached and attached again every frame. In steady state a whole frame (get,
/// attach, update, expiry and return, emit) must not touch the heap.
#[test]
fn pool_get_and_return_do_not_allocate_in_steady_state() {
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(1920.0, 1080.0));
    let host = tree.add(root, Kind::Container);
    let kept = tree.add(root, Kind::Container);
    let pool = tree.create_pool(PoolConfig {
        initial_size: 12,
        maximum_size: None,
        create: Box::new(|tree: &mut Tree| {
            let panel = tree.new_detached(Kind::Container);
            tree.set_size(panel, v2(300.0, 60.0));
            tree.set_masking(panel, true);
            let flow = tree.add(panel, Kind::FillFlow);
            tree.set_size(flow, v2(300.0, 60.0));
            tree.set_spacing(flow, v2(2.0, 2.0));
            for i in 0..6 {
                let b = tree.add(flow, Kind::Box);
                tree.set_size(b, v2(20.0 + i as f32 * 4.0, 14.0));
                if i == 0 {
                    let s = tree.apply_op(b, Op::FadeTo { alpha: 0.4, duration: 400.0, easing: Easing::InOutSine });
                    let s = tree.seq_then(s, 0.0);
                    let s = tree.seq_append_op(s, Op::FadeTo { alpha: 1.0, duration: 300.0, easing: Easing::OutQuint });
                    tree.seq_loop(s, 100.0);
                }
            }
            panel
        }),
        prepare_for_use: Some(Box::new(|tree: &mut Tree, id: NodeId| tree.set_alpha(id, 0.9))),
        free_after_use: Some(Box::new(|tree: &mut Tree, id: NodeId| tree.set_x(id, 0.0))),
    });
    // a subtree that is taken out and put back every frame
    let moved = tree.add(kept, Kind::Container);
    for _ in 0..8 {
        let b = tree.add(moved, Kind::Box);
        tree.set_size(b, v2(10.0, 10.0));
    }

    let mut scene = Scene::new();
    let mut emitter = Emitter::new();
    let mut time = 0.0;
    let mut frame = |tree: &mut Tree, time: &mut f64, scene: &mut Scene, n: usize| {
        *time += 16.0;
        tree.set_clock_time(ClockId(0), *time);
        let end = *time + 80.0;
        let p = tree.pool_get(pool, |tree, id| {
            tree.set_lifetime(id, f64::MIN, end);
            tree.set_position(id, v2((n % 6) as f32 * 310.0, (n % 5) as f32 * 70.0));
        });
        tree.attach(host, p);
        tree.detach(moved);
        tree.attach(kept, moved);
        tree.update();
        scene.clear();
        emitter.emit(tree, scene, EmitOptions::default());
    };
    for n in 0..60 {
        frame(&mut tree, &mut time, &mut scene, n);
    }
    assert!(scene.len() > 20, "the scene should hold the panels, has {}", scene.len());
    assert!(
        tree.pool_in_use(pool) > 2 && tree.pool_available(pool) > 0,
        "panels come and go: {} in use, {} free",
        tree.pool_in_use(pool),
        tree.pool_available(pool)
    );
    let size_before = tree.pool_size(pool);

    let ((), calls) = count(|| {
        for n in 60..180 {
            frame(&mut tree, &mut time, &mut scene, n);
        }
    });
    assert_eq!(calls, 0, "a steady-state frame with pool get and return touched the heap {calls} times over 120 frames");
    assert_eq!(tree.pool_size(pool), size_before, "the pool did not need to grow");
}

fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}
