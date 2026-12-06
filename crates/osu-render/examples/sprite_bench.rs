//! CPU cost of 750 trail sprites as 750 `ui_quad` calls and as one sprite run: filling the scene, then `Renderer::render_to`'s
//! build and upload. The two ways are timed in alternating blocks, so a busy PC hits both alike; medians are printed.
//! `cargo run -p osu-render --release --example sprite_bench`

use osu_render::{Blend, RenderConfig, Renderer, Scene, SpriteGeom, SpritePart, UiSpriteRun, UiTexture};
use std::time::Instant;

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn main() {
    let mut r = pollster::block_on(Renderer::new_offscreen(1920, 1080, RenderConfig::default())).expect("gpu");
    let parts: Vec<SpritePart> = (0..750)
        .map(|k| {
            let f = k as f32;
            SpritePart { position: [200.0 + f * 1.3, 300.0 + (f * 0.1).sin() * 90.0], scale: [1.0, 1.0], fade: (f / 750.0).powf(1.7) }
        })
        .collect();
    let run = UiSpriteRun {
        geom: SpriteGeom {
            texture: UiTexture::White,
            matrix: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            size: [20.0, 20.0],
            origin: [0.5, 0.5],
            cursor_scale: [1.0, 1.0],
            colours: [[0.5, 0.7, 1.0, 1.0]; 4],
            blend: Blend::Additive,
        },
        parts,
    };
    let mut scene = Scene::new();
    // [fill, build, upload] per variant
    let mut t: [[Vec<f64>; 3]; 2] = Default::default();
    for round in 0..40 {
        for (variant, tv) in t.iter_mut().enumerate() {
            for i in 0..100 {
                scene.clear();
                let s = Instant::now();
                if variant == 0 {
                    for q in run.quads() {
                        scene.ui_quad(&q);
                    }
                } else {
                    scene.ui_sprite_run(&run);
                }
                let fill = s.elapsed();
                let st = r.render(&scene).unwrap();
                if round >= 2 && i >= 10 {
                    tv[0].push(fill.as_secs_f64() * 1e6);
                    tv[1].push(st.phases.build.as_secs_f64() * 1e6);
                    tv[2].push(st.phases.upload.as_secs_f64() * 1e6);
                }
            }
        }
    }
    for (name, v) in ["750 ui_quad calls", "one sprite run"].iter().zip(t.iter_mut()) {
        let [a, b, c] = v;
        let (fill, build, upload) = (median(a), median(b), median(c));
        println!("{name:18}: scene fill {fill:6.1} us, build {build:6.1} us, upload {upload:6.1} us, total {:6.1} us", fill + build + upload);
    }
}
