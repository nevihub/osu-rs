//! CPU time per `Renderer::render` call for a busy frame (200 circles, 30 sliders, HUD), offscreen.
//! `cargo run --release -p osu-render --example bench [-- frames]`

#[path = "demo/scene.rs"]
mod scene;

use osu_render::{RenderConfig, Renderer, Scene};
use std::time::Duration;

fn main() {
    let frames: u32 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(4000);
    let mut r = pollster::block_on(Renderer::new_offscreen(1920, 1080, RenderConfig::default())).expect("renderer");
    let paths = scene::busy_paths();
    let mut s = Scene::new();
    // Warm up: first frame builds slider meshes and rasterises glyphs.
    scene::busy_scene(&mut s, &paths, 0.0, false);
    let first = r.render(&s).expect("first frame");
    r.wait_idle();
    println!("first frame (builds meshes, glyphs): {:?}", first.cpu_time);
    for i in 0..200 {
        scene::busy_scene(&mut s, &paths, i as f32 * 0.01, true);
        r.render(&s).expect("warmup");
    }
    r.wait_idle();

    let mut total_render = Duration::ZERO;
    let mut total_build = Duration::ZERO;
    let mut worst = Duration::ZERO;
    let mut last = Default::default();
    for i in 0..frames {
        let tb = std::time::Instant::now();
        scene::busy_scene(&mut s, &paths, i as f32 * 0.004, true);
        total_build += tb.elapsed();
        let st = r.render(&s).expect("frame");
        total_render += st.cpu_time;
        worst = worst.max(st.cpu_time);
        last = st;
        if i % 16 == 15 {
            r.wait_idle(); // keep the GPU queue short; excluded from the CPU time above
        }
    }
    r.wait_idle();
    println!(
        "adapter {} | {} frames | render() avg {:.1} us, worst {:.1} us | scene build avg {:.1} us | {} draw calls, {} instances",
        r.adapter_name(),
        frames,
        total_render.as_secs_f64() * 1e6 / frames as f64,
        worst.as_secs_f64() * 1e6,
        total_build.as_secs_f64() * 1e6 / frames as f64,
        last.draw_calls,
        last.instances
    );
}
