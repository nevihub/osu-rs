//! Pixel snapshots for before/after comparisons of renderer changes.
//! `cargo run --release -p osu-render --example snap -- save <dir>` writes PNGs of fixed scenes.
//! `... --example snap -- diff <dirA> <dirB>` prints the largest per-channel difference and the number of
//! differing pixels per picture.

#[path = "demo/scene.rs"]
mod scene;

use osu_render::{rgb8, Blend, RenderConfig, Renderer, Scene, SliderId};
use std::path::Path;

fn overlap_scene(s: &mut Scene, t: f32) {
    s.clear();
    let wave = |y: f32, x0: f32| -> Vec<[f32; 2]> {
        (0..80).map(|i| [x0 + i as f32 * 4.0, y + 40.0 * (i as f32 * 0.12).sin()]).collect()
    };
    let cols = [(rgb8(255, 100, 0), rgb8(60, 20, 0)), (rgb8(0, 200, 255), rgb8(0, 40, 80)), (rgb8(255, 60, 160), rgb8(80, 10, 50))];
    // (alpha, start, end) a mix of full, translucent, snaking in, snaking out and both.
    let specs = [(1.0, 0.0, 1.0), (0.5, 0.0, 1.0), (0.7, 0.0, 0.55), (0.8, 0.3, 1.0), (0.6, 0.25, 0.7), (1.0, 0.0, (t * 0.5).fract().max(0.05))];
    for (i, &(a, st, en)) in specs.iter().enumerate() {
        let (b, c) = cols[i % 3];
        let pts = wave(60.0 + i as f32 * 40.0, 60.0 + i as f32 * 20.0);
        s.slider_body(SliderId(900 + i as u64), &pts, 30.0, b, c, 0.2, a, st, en);
        if i == 2 {
            // A shape between sliders: it must stay above the sliders before it and below the ones after it.
            s.disc([200.0, 180.0], 60.0, [1.0, 1.0, 0.2, 0.8], [1.0, 1.0, 0.2, 0.8], Blend::Alpha);
        }
    }
    s.slider_body_gradient(
        SliderId(950), &wave(330.0, 80.0), 30.0, [1.0, 1.0, 1.0, 1.0], [0.2, 0.3, 0.9, 1.0], [0.6, 0.7, 1.0, 1.0], 0.1, 0.4, 0.15, 0.9, 0.0, 0.8,
    );
    s.disc([300.0, 340.0], 20.0, [1.0; 4], [1.0; 4], Blend::Alpha);
}

fn pictures(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    let paths = scene::busy_paths();
    let demo_paths = scene::DemoPaths::new();
    let mut s = Scene::new();
    let mut r = pollster::block_on(Renderer::new_offscreen(1920, 1080, RenderConfig::default())).expect("renderer");
    for (name, t) in [("busy_0.37", 0.37f32), ("busy_1.9", 1.9)] {
        scene::busy_scene(&mut s, &paths, t, false);
        r.render(&s).unwrap();
        r.read_pixels().unwrap().save(dir.join(format!("{name}.png"))).unwrap();
    }
    let mut r = pollster::block_on(Renderer::new_offscreen(1280, 960, RenderConfig::default())).expect("renderer");
    for t in [0.6f32, 1.3, 2.9] {
        scene::demo_scene(&mut s, &demo_paths, t, false, [330.0, 250.0], &["hud line".to_string()]);
        r.render(&s).unwrap();
        r.read_pixels().unwrap().save(dir.join(format!("demo_{t}.png"))).unwrap();
    }
    for t in [0.3f32, 1.1] {
        overlap_scene(&mut s, t);
        r.render(&s).unwrap();
        r.read_pixels().unwrap().save(dir.join(format!("overlap_{t}.png"))).unwrap();
    }
}

fn diff(a: &Path, b: &Path) {
    let mut names: Vec<_> = std::fs::read_dir(a).unwrap().map(|e| e.unwrap().file_name()).collect();
    names.sort();
    for n in names {
        let ia = image::open(a.join(&n)).unwrap().to_rgba8();
        let ib = image::open(b.join(&n)).unwrap().to_rgba8();
        assert_eq!(ia.dimensions(), ib.dimensions());
        let (mut max, mut count) = (0i32, 0u32);
        for (pa, pb) in ia.pixels().zip(ib.pixels()) {
            let d = pa.0.iter().zip(pb.0.iter()).map(|(x, y)| (*x as i32 - *y as i32).abs()).max().unwrap();
            if d > 0 {
                count += 1;
                max = max.max(d);
            }
        }
        println!("{:?}: max channel diff {max}, {count} of {} pixels differ", n, ia.width() * ia.height());
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["save", dir] => pictures(Path::new(dir)),
        ["diff", a, b] => diff(Path::new(a), Path::new(b)),
        _ => eprintln!("usage: snap save <dir> | snap diff <dirA> <dirB>"),
    }
}
