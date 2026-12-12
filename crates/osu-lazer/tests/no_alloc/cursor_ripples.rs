//! Cursor ripples (`CursorRippleVisualiser`) must not touch the heap once the pool of 20 has been made: a click takes a ripple from the pool
//! and attaches it, its 700 ms of transforms run, it expires and returns. A whole frame (the press, the tree's update, the rings'
//! `CircularContainer.Update`, the walk into a `Scene`) is counted by the counting allocator; after a warm-up that runs every pooled ripple
//! once, every frame must make zero heap calls.
use osu_lazer::playfield::cursor_ripples::CursorRipples;
use osu_render::Scene;
use osu_ui::*;

use crate::counting::count;

#[test]
fn clicking_ripples_do_not_allocate_in_steady_state() {
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(1920.0, 1080.0));
    let host = tree.add(root, Kind::Container);
    tree.set_relative_size_axes(host, Axes::BOTH);
    let mut ripples = CursorRipples::add(&mut tree, host, None);
    let visualiser = ripples.visualiser();
    ripples.set_show(true);
    let mut gpu = Scene::new();
    let mut emitter = Emitter::new();
    let mut time = 0.0;
    let mut frame = |tree: &mut Tree, time: &mut f64, gpu: &mut Scene, n: usize, press: bool| {
        *time += 4.0;
        tree.set_clock_time(ClockId(0), *time);
        if press {
            ripples.on_pressed(tree, 100.0 + (n % 50) as f32 * 7.0, 80.0 + (n % 30) as f32 * 9.0);
        }
        tree.update();
        ripples.update_circulars(tree);
        gpu.clear();
        emitter.emit(tree, gpu, EmitOptions::default());
    };
    // a click every 40 ms (up to 18 ripples alive at once, below the pool's 20): the pool's ripples are all used and returned in the warm-up
    let mut n = 0;
    for _ in 0..1500 {
        frame(&mut tree, &mut time, &mut gpu, n, n % 10 == 0);
        n += 1;
    }
    let pool_size = tree.node(visualiser).children.len();
    assert!(pool_size > 5, "ripples should be alive after the warm-up, the visualiser has {pool_size} children");
    let ((), calls) = count(|| {
        for _ in 0..1500 {
            frame(&mut tree, &mut time, &mut gpu, n, n % 10 == 0);
            n += 1;
        }
    });
    assert_eq!(calls, 0, "a steady-state frame with ripples touched the heap {calls} times over 1500 frames");
    assert!(!gpu.is_empty(), "the ripples should draw");
}
