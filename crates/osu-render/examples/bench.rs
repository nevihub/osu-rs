//! CPU time per `Renderer::render` call for a busy frame (200 circles, 30 sliders, HUD), offscreen.
//! `cargo run --release -p osu-render --example bench [-- frames [wait_every]]`
//! `wait_every` (default 16) is how many frames pass between `wait_idle` calls that keep the GPU queue short; the frame
//! right after each wait is slower (the device cleans up), so 0 turns the waits off.

#[path = "demo/scene.rs"]
mod scene;

use osu_render::{RenderConfig, Renderer, Scene};
use std::time::Duration;

fn main() {
    let frames: u32 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(4000);
    let wait_every: u32 = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(16);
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

    let wall = std::time::Instant::now();
    let mut total_render = Duration::ZERO;
    let mut total_build = Duration::ZERO;
    let mut worst = Duration::ZERO;
    let mut last = osu_render::FrameStats::default();
    let mut times: Vec<(Duration, u32)> = Vec::with_capacity(frames as usize);
    let mut bytes = 0u64;
    for i in 0..frames {
        let tb = std::time::Instant::now();
        scene::busy_scene(&mut s, &paths, i as f32 * 0.004, true);
        total_build += tb.elapsed();
        let st = r.render(&s).expect("frame");
        total_render += st.cpu_time;
        worst = worst.max(st.cpu_time);
        last = st;
        bytes += st.bytes_uploaded;
        times.push((st.cpu_time, i));
        if wait_every > 0 && i % wait_every == wait_every - 1 {
            r.wait_idle(); // keep the GPU queue short; excluded from the CPU time above
        }
    }
    r.wait_idle();
    let wall = wall.elapsed();
    times.sort();
    let us = |d: Duration| d.as_secs_f64() * 1e6;
    let worst5: Vec<String> = times.iter().rev().take(5).map(|(d, i)| format!("#{i}(i%wait={}) {:.0}us", if wait_every > 0 { i % wait_every } else { 0 }, us(*d))).collect();
    println!(
        "fast-half mean {:.1} us, p50 {:.1} us, p99 {:.1} us, p99.9 {:.1} us | {} pipeline switches, {} bytes uploaded/frame | worst: {} | wall per frame incl. GPU {:.1} us",
        times[..times.len() / 2].iter().map(|t| us(t.0)).sum::<f64>() / (times.len() / 2) as f64,
        us(times[times.len() / 2].0),
        us(times[times.len() * 99 / 100].0),
        us(times[times.len() * 999 / 1000].0),
        last.pipeline_switches,
        bytes / frames as u64,
        worst5.join(", "),
        wall.as_secs_f64() * 1e6 / frames as f64
    );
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
