//! Rough speed of one frame (clock step, transforms, flow layout, autosize, walk into a `Scene`) over trees of about 2,000 drawables.
//! Run: `cargo run --release -p osu-ui --example bench_tree`. Numbers taken while other builds run are rough.
//! Targets (docs/LAZER-PORT.md gameplay frame budget): 10 % animating <= 60 us per frame, fully static <= 20 us.

use osu_render::Scene;
use osu_ui::*;
use std::time::Instant;

/// Which boxes get an endless alpha loop plus a rotation: every `n`-th (0 = none).
fn animate(tree: &mut Tree, b: NodeId, i: usize, every: usize) {
    if every != 0 && i.is_multiple_of(every) {
        let s = tree.apply_op(b, Op::FadeTo { alpha: 0.4, duration: 400.0 + i as f64, easing: Easing::InOutSine });
        let s = tree.seq_then(s, 0.0);
        let s = tree.seq_append_op(s, Op::FadeTo { alpha: 1.0, duration: 300.0, easing: Easing::OutQuint });
        tree.seq_loop(s, 100.0);
        tree.apply_op(b, Op::RotateTo { rotation: 20.0 + i as f32, duration: 120.0, easing: Easing::OutElastic });
    }
}

/// 20 panels (10 fill flows, 10 autosizing containers) of 99 boxes; every `every`-th box animates.
fn build_panels(tree: &mut Tree, every: usize) -> usize {
    let root = tree.root();
    tree.set_size(root, v2(1920.0, 1080.0));
    let mut k = 0;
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
            animate(tree, b, k, every);
            k += 1;
        }
    }
    tree.node_count()
}

/// A chain of 12 nested containers (each offset a little), 166 boxes in each level; every `every`-th box animates.
/// With `move_top`, the outermost container also moves every frame (everything below is invalidated).
fn build_deep(tree: &mut Tree, every: usize, move_top: bool) -> usize {
    let root = tree.root();
    tree.set_size(root, v2(1920.0, 1080.0));
    let mut parent = root;
    let mut k = 0;
    for level in 0..12 {
        let c = tree.add(parent, Kind::Container);
        tree.set_size(c, v2(1800.0 - level as f32 * 40.0, 1000.0 - level as f32 * 30.0));
        tree.set_position(c, v2(10.0, 8.0));
        tree.set_masking(c, true);
        if level == 0 && move_top {
            let s = tree.apply_op(c, Op::MoveTo { position: v2(30.0, 20.0), duration: 700.0, easing: Easing::InOutSine });
            let s = tree.seq_then(s, 0.0);
            let s = tree.seq_append_op(s, Op::MoveTo { position: v2(10.0, 8.0), duration: 700.0, easing: Easing::InOutSine });
            tree.seq_loop(s, 0.0);
        }
        for i in 0..166 {
            let b = tree.add(c, Kind::Box);
            tree.set_size(b, v2(18.0, 12.0));
            tree.set_position(b, v2((i % 40) as f32 * 40.0, (i / 40) as f32 * 30.0));
            tree.set_colour(b, ColourInfo::from_color4(Color4::new(0.2 + (i % 8) as f32 / 10.0, 0.5, 0.9, 1.0)));
            animate(tree, b, k, every);
            k += 1;
        }
        parent = c;
    }
    tree.node_count()
}

/// One fill flow of 300 items. `every`: every n-th item fades in a loop (layout stays valid); `scaling`: those items scale instead
/// (the flow lays out again each frame).
fn build_flow(tree: &mut Tree, every: usize, scaling: bool) -> usize {
    let root = tree.root();
    tree.set_size(root, v2(1920.0, 1080.0));
    let flow = tree.add(root, Kind::FillFlow);
    tree.set_size(flow, v2(1200.0, 600.0));
    tree.set_spacing(flow, v2(3.0, 3.0));
    for i in 0..300usize {
        let b = tree.add(flow, Kind::Box);
        tree.set_size(b, v2(40.0 + (i % 5) as f32 * 4.0, 30.0));
        tree.set_colour(b, ColourInfo::from_color4(Color4::new(0.2 + (i % 8) as f32 / 10.0, 0.5, 0.9, 1.0)));
        if every != 0 && i.is_multiple_of(every) {
            if scaling {
                let s = tree.apply_op(b, Op::ScaleTo { scale: v2(1.3, 1.3), duration: 500.0, easing: Easing::InOutSine });
                let s = tree.seq_then(s, 0.0);
                let s = tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 500.0, easing: Easing::InOutSine });
                tree.seq_loop(s, 0.0);
            } else {
                animate(tree, b, i, 1);
            }
        }
    }
    tree.node_count()
}

struct Result {
    n: usize,
    update: f64,
    emit: f64,
    cmds: usize,
}

fn run(build: impl FnOnce(&mut Tree) -> usize) -> Result {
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
    let frames = 3000;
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
    let f = frames as f64;
    Result { n, update: t_update / f * 1e6, emit: t_emit / f * 1e6, cmds: scene.len() }
}

fn main() {
    println!("{:<44} {:>6} {:>10} {:>10} {:>10}", "case", "nodes", "update us", "emit us", "total us");
    let row = |name: &str, r: Result| {
        println!("{:<44} {:>6} {:>10.1} {:>10.1} {:>10.1}   ({} scene commands)", name, r.n, r.update, r.emit, r.update + r.emit, r.cmds);
    };
    row("panels, static", run(|t| build_panels(t, 0)));
    row("panels, 10% animating", run(|t| build_panels(t, 10)));
    row("panels, 100% animating", run(|t| build_panels(t, 1)));
    row("deep (12 levels), 10% animating", run(|t| build_deep(t, 10, false)));
    row("deep (12 levels), top container moving", run(|t| build_deep(t, 0, true)));
    row("flow of 300, static", run(|t| build_flow(t, 0, false)));
    row("flow of 300, 10% fading (layout stays valid)", run(|t| build_flow(t, 10, false)));
    row("flow of 300, 10% scaling (layout each frame)", run(|t| build_flow(t, 10, true)));

    // what the cached walk itself costs, without the Scene (the rest of "emit" is `Scene::pill`, which takes a cos and a sin per box)
    let mut tree = Tree::new();
    build_panels(&mut tree, 0);
    tree.update();
    let mut sink = Count(0.0);
    let mut emitter = Emitter::new();
    let t = Instant::now();
    for _ in 0..5000 {
        emitter.emit_cached_to(&tree, &mut sink);
    }
    println!("static panels, walk into a counting sink instead of a Scene: {:.1} us per frame ({})", t.elapsed().as_secs_f64() / 5000.0 * 1e6, sink.0);
}

struct Count(f32);

impl Sink for Count {
    #[inline]
    fn pill(&mut self, c: [f32; 2], s: [f32; 2], a: f32, col: [f32; 4], _additive: bool) {
        self.0 += c[0] + s[1] + a + col[3];
    }
    fn text(&mut self, _p: [f32; 2], _s: f32, _c: [f32; 4], _t: &str) {}
}
