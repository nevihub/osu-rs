//! Main-thread cost of adding slider meshes in batches of 16, offscreen (rough: other builds may run).
//! `cargo run --release -p osu-render --example mesh_add [-- sliders]`
//! "old" = `prewarm_sliders` per batch (uploads at once, buffers grow by doubling) minus the tessellation time, which
//! the old path did on workers; "new" = `reserve_slider_meshes` once, then `add_slider_meshes` per batch and one
//! frame (whose upload carries the batch).

use osu_render::{tessellate_slider, RenderConfig, Renderer, Scene, SliderId};
use std::time::Instant;

fn path(i: usize) -> Vec<[f32; 2]> {
    let (cx, cy) = (60.0 + (i * 37 % 380) as f32, 60.0 + (i * 53 % 260) as f32);
    (0..120).map(|k| [cx + k as f32 * 3.0, cy + (k as f32 * 0.15 + i as f32).sin() * 40.0]).collect()
}

fn stats(mut v: Vec<f64>) -> String {
    v.sort_by(|a, b| a.total_cmp(b));
    format!("median {:.3} ms, p99 {:.3} ms, max {:.3} ms ({} batches)", v[v.len() / 2], v[v.len() * 99 / 100], v[v.len() - 1], v.len())
}

fn main() {
    let n: usize = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(600);
    let paths: Vec<_> = (0..n).map(path).collect();
    let make = || pollster::block_on(Renderer::new_offscreen(1920, 1080, RenderConfig::default())).expect("renderer");
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1000.0;

    // Old: add + immediate upload per batch, minus tessellation.
    let mut r = make();
    let mut old = Vec::new();
    for (b, chunk) in paths.chunks(16).enumerate() {
        let t_tess = Instant::now();
        let meshes: Vec<_> = chunk.iter().map(|p| tessellate_slider(p)).collect();
        let tt = ms(t_tess);
        drop(meshes);
        let t2 = Instant::now();
        r.prewarm_sliders(chunk.iter().enumerate().map(|(i, p)| (SliderId((b * 16 + i) as u64), p.as_slice())));
        old.push((ms(t2) - tt).max(0.0));
    }
    println!("old per batch (add + upload, tessellation subtracted): {}", stats(old));

    // New: reserve once, add per batch, one frame per batch.
    let mut r = make();
    let s = Scene::new();
    r.render(&s).unwrap();
    let (mut add, mut frame) = (Vec::new(), Vec::new());
    let made: Vec<_> = paths.iter().map(|p| tessellate_slider(p)).collect();
    let pts: usize = paths.iter().map(Vec::len).sum();
    let t = Instant::now();
    r.reserve_slider_meshes((pts * 224 + n * 224) as u64, (pts * 48 + n * 96) as u64);
    println!("reserve once: {:.3} ms", ms(t));
    let mut it = made.into_iter().enumerate().peekable();
    while it.peek().is_some() {
        let batch: Vec<_> = it.by_ref().take(16).map(|(i, m)| (SliderId(i as u64), m)).collect();
        let t = Instant::now();
        r.add_slider_meshes(batch);
        add.push(ms(t));
        let t = Instant::now();
        r.render(&s).unwrap();
        frame.push(ms(t));
    }
    println!("new add per batch: {}", stats(add));
    println!("new frame carrying a batch: {}", stats(frame));
}
