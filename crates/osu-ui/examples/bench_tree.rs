//! Rough speed of one frame (clock step, transforms, flow layout, autosize, walk into a `Scene`) over a tree of about 2,000 drawables.
//! Run: `cargo run --release -p osu-ui --example bench_tree`. Numbers taken while other builds run are rough.

use osu_render::Scene;
use osu_ui::*;
use std::time::Instant;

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
        for i in 0..99 {
            let b = tree.add(panel, Kind::Box);
            tree.set_size(b, v2(20.0 + (i % 7) as f32 * 3.0, 15.0 + (i % 5) as f32 * 2.0));
            tree.set_colour(b, ColourInfo::from_color4(Color4::new(0.2 + (i % 8) as f32 / 10.0, 0.5, 0.9, 1.0)));
            if !flowing {
                tree.set_position(b, v2((i % 11) as f32 * 30.0, (i / 11) as f32 * 24.0));
            }
            if i % 2 == 0 {
                let s = tree.apply_op(b, Op::FadeTo { alpha: 0.4, duration: 400.0 + i as f64, easing: Easing::InOutSine });
                let s = tree.seq_then(s, 0.0);
                let s = tree.seq_append_op(s, Op::FadeTo { alpha: 1.0, duration: 300.0, easing: Easing::OutQuint });
                tree.seq_loop(s, 100.0);
                tree.apply_op(b, Op::RotateTo { rotation: 20.0 + i as f32, duration: 120.0, easing: Easing::OutElastic });
            }
        }
    }
    tree.node_count()
}

fn main() {
    let mut tree = Tree::new();
    let n = build(&mut tree);
    let mut scene = Scene::new();
    let mut emitter = Emitter::new();
    let mut time = 0.0;
    for _ in 0..60 {
        time += 16.0;
        tree.set_clock_time(ClockId(0), time);
        tree.update();
        scene.clear();
        emitter.emit(&tree, &mut scene, EmitOptions::default());
    }
    let frames = 2000;
    let (mut t_update, mut t_emit) = (0.0f64, 0.0f64);
    for _ in 0..frames {
        time += 16.0;
        tree.set_clock_time(ClockId(0), time);
        let a = Instant::now();
        tree.update();
        let b = Instant::now();
        scene.clear();
        let stats = emitter.emit(&tree, &mut scene, EmitOptions::default());
        let c = Instant::now();
        std::hint::black_box(stats);
        t_update += (b - a).as_secs_f64();
        t_emit += (c - b).as_secs_f64();
    }
    println!(
        "{n} drawables, {frames} frames: update {:.1} us/frame, emit {:.1} us/frame ({} scene commands), total {:.1} us/frame",
        t_update / frames as f64 * 1e6,
        t_emit / frames as f64 * 1e6,
        scene.len(),
        (t_update + t_emit) / frames as f64 * 1e6
    );
}
