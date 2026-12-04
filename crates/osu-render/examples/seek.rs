//! Frame times around a seek: set A of 30 sliders for 1500 frames, then set B for 1500 frames, then A again
//! (a seek or section loop back), A, B, A. Prints the worst frame of each phase and the first frame after each
//! switch. `cargo run --release -p osu-render --example seek`

#[path = "demo/scene.rs"]
mod scene;

use osu_render::{rgb8, Blend, RenderConfig, Renderer, Scene, SliderId};
use std::time::Duration;

fn main() {
    let mut r = pollster::block_on(Renderer::new_offscreen(1920, 1080, RenderConfig::default())).expect("renderer");
    let paths = scene::busy_paths();
    let mut s = Scene::new();
    let mut run = |r: &mut Renderer, set: u64, first: bool, i: u32| {
        s.clear();
        for (k, p) in paths.iter().enumerate() {
            let id = SliderId(set * 1000 + k as u64);
            let end = ((i as f32 * 0.002 + k as f32 * 0.1).fract()).max(0.1);
            let (b, c) = (rgb8(255, 100, 0), rgb8(60, 20, 0));
            if first {
                s.slider_body(id, p, 27.0, b, c, 0.2, 0.9, 0.0, end);
            } else {
                s.slider_body_cached(id, 27.0, b, c, 0.2, 0.9, 0.0, end);
            }
        }
        s.disc([256.0, 192.0], 3.0, [1.0; 4], [1.0; 4], Blend::Alpha);
        r.render(&s).expect("frame")
    };
    println!("{:>5} {:>6} {:>12} {:>12} {:>10} {:>8}", "phase", "set", "first frame", "worst after", "avg", "built");
    for (phase, set) in [1u64, 2, 1, 1, 2, 1].into_iter().enumerate() {
        let (mut worst, mut total, mut first_t) = (Duration::ZERO, Duration::ZERO, Duration::ZERO);
        for i in 0..1500u32 {
            let st = run(&mut r, set, i == 0, i + phase as u32 * 1500);
            if i == 0 {
                first_t = st.cpu_time;
            } else {
                worst = worst.max(st.cpu_time);
                total += st.cpu_time;
            }
            if i % 16 == 15 {
                r.wait_idle();
            }
        }
        println!(
            "{:>5} {:>6} {:>10.0}us {:>10.0}us {:>8.0}us {:>8}",
            phase,
            if set == 1 { "A" } else { "B" },
            first_t.as_secs_f64() * 1e6,
            worst.as_secs_f64() * 1e6,
            total.as_secs_f64() * 1e6 / 1499.0,
            r.meshes_built()
        );
    }
}
