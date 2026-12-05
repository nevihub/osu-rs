//! CPU and GPU time per frame for a UI scene: 200 masked rounded boxes with glow/shadow edge effects, a fill quad each,
//! and 500 glyphs (25 labels of 20 characters, each label inside its own rounded mask), offscreen 1920x1080.
//! `cargo run --release -p osu-render --example ui_bench [-- frames]`
//! Also counts heap allocations made by `Scene` filling and by `render` once the buffers have grown (steady state).

use osu_render::{
    Blend, CompositeMasking, Corners, EdgeEffect, EdgeEffectKind, FontStore, RenderConfig, Renderer, Scene, SpriteTextPart, UiQuad, UiTexture,
};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

struct Counting;
static ALLOCS: AtomicU64 = AtomicU64::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        ALLOCS.fetch_add(1, Ordering::Relaxed);
        unsafe { System.realloc(p, l, n) }
    }
}
#[global_allocator]
static A: Counting = Counting;

fn rect(x: f32, y: f32, w: f32, h: f32) -> Corners<[f32; 2]> {
    Corners { tl: [x, y], tr: [x + w, y], bl: [x, y + h], br: [x + w, y + h] }
}

fn mask(x: f32, y: f32, w: f32, h: f32, radius: f32, kind: EdgeEffectKind) -> CompositeMasking {
    CompositeMasking {
        draw_rectangle: [0.0, 0.0, w, h],
        matrix: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [x, y, 1.0]],
        matrix_inverse: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [-x, -y, 1.0]],
        screen_space_aabb: [x as i32 - 16, y as i32 - 16, x as i32 + w as i32 + 16, y as i32 + h as i32 + 16],
        corner_radius: radius,
        corner_exponent: 2.0,
        border_thickness: 2.0,
        border_colour: Corners::splat([1.0, 1.0, 1.0, 0.8]),
        masking_smoothness: 1.0,
        edge_effect: EdgeEffect { kind, colour: [0.0, 0.0, 0.0, 0.4], offset: [0.0, 2.0], roundness: radius, radius: 10.0, hollow: false },
        draw_colour: Corners::splat([1.0; 4]),
    }
}

/// Fills `s` with the frame at animation time `t`. Glyph quads are laid out into `parts` (reused).
fn fill(s: &mut Scene, parts: &[Vec<SpriteTextPart>], t: f32) {
    s.clear();
    for i in 0..200usize {
        let (col, row) = (i % 20, i / 20);
        let (x, y) = (20.0 + col as f32 * 94.0 + (t + i as f32).sin() * 3.0, 20.0 + row as f32 * 100.0);
        let kind = if i % 3 == 0 { EdgeEffectKind::Glow } else { EdgeEffectKind::Shadow };
        s.composite_masking_begin(&mask(x, y, 80.0, 40.0, 10.0 + (i % 5) as f32 * 2.0, kind));
        let shade = 0.2 + (i % 7) as f32 * 0.1;
        s.ui_quad(&UiQuad::new(
            UiTexture::White,
            rect(0.0, 0.0, 80.0, 40.0),
            Corners { tl: [shade, 0.3, 0.6, 1.0], tr: [0.6, shade, 0.3, 1.0], bl: [0.3, 0.6, shade, 1.0], br: [shade, shade, shade, 1.0] },
        ));
        s.composite_masking_end();
    }
    for (i, run) in parts.iter().enumerate() {
        let (x, y) = (60.0 + (i % 5) as f32 * 360.0, 560.0 + (i / 5) as f32 * 90.0);
        let mut m = mask(x, y, 330.0, 56.0, 14.0, EdgeEffectKind::Shadow);
        m.matrix[2] = [x, y, 1.0];
        m.matrix_inverse[2] = [-x, -y, 1.0];
        s.composite_masking_begin(&m);
        s.ui_quad(&UiQuad::new(UiTexture::White, rect(0.0, 0.0, 330.0, 56.0), Corners::splat([0.1, 0.15, 0.3, 1.0])));
        s.ui_sprite_text(run, Corners::splat([1.0; 4]), None, Blend::Alpha);
        s.composite_masking_end();
    }
}

fn main() {
    let frames: u32 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(2000);
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../.assets/lazer");
    let mut fonts = FontStore::new(100.0);
    fonts.add_font_files(std::path::Path::new(dir), "Fonts.Torus.Torus-Regular").expect("fonts in .assets/lazer");
    // 25 labels of 20 glyphs at 40 px (kerning applied), local to each label's mask.
    let size = 40.0f32;
    let mut runs: Vec<Vec<SpriteTextPart>> = Vec::new();
    let mut glyphs = 0;
    for l in 0..25 {
        let text: String = (0..20).map(|k| (b'A' + ((l * 7 + k * 3) % 26) as u8) as char).collect();
        let (mut pen, mut last) = (8.0f32, None);
        let mut run = Vec::with_capacity(20);
        for ch in text.chars() {
            let g = fonts.get("Torus-Regular", ch).expect("glyph");
            if let Some(l) = last {
                pen += fonts.kerning(&g, l) * size;
            }
            let (gx, gy, gw, gh) = (pen + g.x_offset * size, 4.0 + g.y_offset * size, g.width * size, g.height * size);
            pen += g.x_advance * size;
            last = Some(ch);
            if let Some(texture) = g.texture {
                run.push(SpriteTextPart { quad: rect(gx - 1.0, gy - 1.0, gw + 2.0, gh + 2.0), inflation_percentage: [1.0 / gw, 1.0 / gh], texture });
                glyphs += 1;
            }
        }
        runs.push(run);
    }
    let mut r = pollster::block_on(Renderer::new_offscreen(1920, 1080, RenderConfig::default())).expect("renderer");
    let timing = r.set_gpu_timing(true);
    let mut s = Scene::new();
    fill(&mut s, &runs, 0.0);
    let first = r.render(&s).expect("first frame");
    r.wait_idle();
    println!("first frame (atlas upload, pipelines): {:?}", first.cpu_time);
    for i in 0..300 {
        fill(&mut s, &runs, i as f32 * 0.01);
        r.render(&s).expect("warmup");
        if i % 8 == 7 {
            r.wait_idle();
        }
    }
    r.wait_idle();

    let (mut fill_t, mut cpu, mut gpu) = (Duration::ZERO, Vec::new(), Vec::new());
    let (mut fill_allocs, mut render_allocs) = (0u64, 0u64);
    let mut last = osu_render::FrameStats::default();
    let wall = Instant::now();
    for i in 0..frames {
        let a0 = ALLOCS.load(Ordering::Relaxed);
        let tf = Instant::now();
        fill(&mut s, &runs, i as f32 * 0.004);
        fill_t += tf.elapsed();
        let a1 = ALLOCS.load(Ordering::Relaxed);
        let st = r.render(&s).expect("frame");
        let a2 = ALLOCS.load(Ordering::Relaxed);
        fill_allocs += a1 - a0;
        render_allocs += a2 - a1;
        cpu.push(st.cpu_time);
        if let Some(g) = st.gpu_time {
            gpu.push(g);
        }
        last = st;
        if i % 8 == 7 {
            r.wait_idle();
        }
    }
    r.wait_idle();
    let wall = wall.elapsed();
    cpu.sort();
    gpu.sort();
    let us = |d: Duration| d.as_secs_f64() * 1e6;
    println!(
        "adapter {} | {} masked boxes with edge effects + {} glyphs in 25 masked labels | {} frames",
        r.adapter_name(),
        200,
        glyphs,
        frames
    );
    println!(
        "render() CPU: mean {:.1} us, p50 {:.1} us, p99 {:.1} us | scene fill {:.1} us/frame | {} draw calls, {} instances, {} pipeline switches, {} bytes uploaded",
        cpu.iter().map(|d| us(*d)).sum::<f64>() / cpu.len() as f64,
        us(cpu[cpu.len() / 2]),
        us(cpu[cpu.len() * 99 / 100]),
        us(fill_t) / frames as f64,
        last.draw_calls,
        last.instances,
        last.pipeline_switches,
        last.bytes_uploaded
    );
    if timing && !gpu.is_empty() {
        println!("GPU render pass (timestamp queries, {} samples): p50 {:.1} us, p99 {:.1} us, max {:.1} us", gpu.len(), us(gpu[gpu.len() / 2]), us(gpu[gpu.len() * 99 / 100]), us(*gpu.last().unwrap()));
    } else {
        println!("GPU timestamps unavailable on this adapter (wall per frame incl. GPU {:.1} us)", us(wall) / frames as f64);
    }
    println!("steady-state heap allocations per frame: scene fill {:.2}, render {:.2}", fill_allocs as f64 / frames as f64, render_allocs as f64 / frames as f64);
    // Baseline: what wgpu itself allocates per frame for an empty scene (encoder, command buffer, readback bookkeeping).
    let empty = Scene::new();
    for _ in 0..50 {
        r.render(&empty).expect("empty");
    }
    r.wait_idle();
    let a0 = ALLOCS.load(Ordering::Relaxed);
    for _ in 0..200 {
        r.render(&empty).expect("empty");
    }
    println!("baseline: render of an empty scene allocates {:.2} per frame", (ALLOCS.load(Ordering::Relaxed) - a0) as f64 / 200.0);
    let mut one = Scene::new();
    one.ui_quad(&UiQuad::new(UiTexture::White, rect(0.0, 0.0, 10.0, 10.0), Corners::splat([1.0; 4])));
    for _ in 0..50 {
        r.render(&one).expect("one");
    }
    r.wait_idle();
    let a0 = ALLOCS.load(Ordering::Relaxed);
    for _ in 0..200 {
        r.render(&one).expect("one");
    }
    println!("baseline: render of a one-quad UI scene allocates {:.2} per frame (the rest of the {:.0} is wgpu command recording per state change)", (ALLOCS.load(Ordering::Relaxed) - a0) as f64 / 200.0, render_allocs as f64 / frames as f64);
}
