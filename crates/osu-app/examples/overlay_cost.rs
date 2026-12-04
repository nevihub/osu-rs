//! What the stats overlay costs per frame: the same scene rendered with the overlay hidden and shown, on the real GPU
//! (offscreen 1920x1080). Prints the added CPU time of building the overlay and of rendering it.
//! `cargo run -p osu-app --release --example overlay_cost`

use osu_app::overlay::StatsOverlay;
use osu_render::{RenderConfig, Renderer, Scene};
use std::time::Instant;

fn main() {
    let (w, h) = (1920u32, 1080u32);
    let mut r = pollster::block_on(Renderer::new_offscreen(w, h, RenderConfig::default())).expect("gpu");
    let mut o = StatsOverlay::default();
    let mut scene = Scene::new();
    let base = |s: &mut Scene| {
        s.clear();
        s.set_window_space(true);
        for i in 0..60 {
            s.rect([20.0 + i as f32 * 25.0, 300.0], [20.0, 200.0], [0.3, 0.4, 0.8, 1.0]);
        }
        s.set_window_space(false);
    };
    for shown in [false, true, false, true] {
        o.set_visible(shown);
        // Warm up: glyphs are rasterised on first use.
        for _ in 0..200 {
            base(&mut scene);
            if shown {
                o.paint(&mut scene, (w, h));
            }
            r.render(&scene).unwrap();
        }
        let n = 3000;
        let (mut build, mut render, mut total) = (0.0f64, 0.0f64, 0.0f64);
        for _ in 0..n {
            let t0 = Instant::now();
            base(&mut scene);
            let t1 = Instant::now();
            if shown {
                o.paint(&mut scene, (w, h));
            }
            let t2 = Instant::now();
            r.render(&scene).unwrap();
            let t3 = Instant::now();
            build += (t2 - t1).as_secs_f64();
            render += (t3 - t2).as_secs_f64();
            total += (t3 - t0).as_secs_f64();
            // The frame bookkeeping the window owner does in both cases.
            o.record(t0, t3);
        }
        let k = 1000.0 / n as f64;
        println!(
            "overlay {}: paint {:.4} ms, render {:.4} ms, whole frame {:.4} ms (average of {n}, {} shapes)",
            if shown { "shown " } else { "hidden" },
            build * k,
            render * k,
            total * k,
            scene.len()
        );
    }
}
