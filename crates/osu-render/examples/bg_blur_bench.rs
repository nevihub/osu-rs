//! What a blurred beatmap background costs per frame (lazer's `Background.BlurTo`: the picture in a `BufferedContainer` whose frame
//! buffer is scaled down by `calculateBlurDownscale(sigma)`, two `sh_Blur` passes). Each case draws the same 1920 x 1080 frame
//! (`--size WxH` to change) `--frames` times and waits for the GPU after every frame (a read-back of 1 pixel's worth is not possible
//! here, so `read_pixels` is the wait; its copy cost is in every case and cancels in the difference).
//!
//!   cargo run --release -p osu-render --example bg_blur_bench -- [--size 1920x1080] [--picture 1920x1080] [--frames 200]
//!
//! Prints, per case, the mean milliseconds of a frame; "blur moving" redraws the buffer every frame (the sigma changes, as during the
//! 800 ms the blur moves between screens), "blur settled" is the cached container (its buffer is blitted only).

use osu_render::{Blend, BufferedBegin, Corners, RenderConfig, Renderer, Scene, UiQuad, UiTexture};
use std::time::Instant;

fn arg(name: &str, default: &str) -> String {
    let a: Vec<String> = std::env::args().collect();
    a.iter().position(|x| x == name).and_then(|i| a.get(i + 1).cloned()).unwrap_or_else(|| default.to_string())
}

fn dims(s: &str) -> (u32, u32) {
    let (w, h) = s.split_once('x').expect("WxH");
    (w.parse().expect("width"), h.parse().expect("height"))
}

/// framework: Blur.KernelSize
fn kernel_size(sigma: f32) -> i32 {
    if sigma == 0.0 {
        return 0;
    }
    let gauss = |x: f32| 0.39894f64 * (-0.5 * f64::from(x) * f64::from(x) / (f64::from(sigma) * f64::from(sigma))).exp() / f64::from(sigma);
    let threshold = f64::from(0.1f32) * gauss(0.0);
    for i in 0..200 {
        if gauss(i as f32) < threshold {
            return (i - 1).max(0);
        }
    }
    200
}

/// lazer: Background.calculateBlurDownscale
fn downscale(sigma: f32) -> f32 {
    if sigma <= 1.0 {
        return 1.0;
    }
    ((-0.18f32 * (0.004f32 * sigma).ln()) / 0.2).round() * 0.2
}

fn main() {
    let (w, h) = dims(&arg("--size", "1920x1080"));
    let (pw, ph) = dims(&arg("--picture", "1920x1080"));
    let frames: usize = arg("--frames", "200").parse().expect("frames");
    let mut r = pollster::block_on(Renderer::new_offscreen(w, h, RenderConfig::default())).expect("renderer");
    let mut rgba = Vec::with_capacity((pw * ph * 4) as usize);
    for y in 0..ph {
        for x in 0..pw {
            rgba.extend_from_slice(&[(x * 255 / pw) as u8, (y * 255 / ph) as u8, ((x / 32 + y / 32) % 2 * 200) as u8, 255]);
        }
    }
    let pic = r.create_picture(&rgba, pw, ph).expect("picture");
    let rect = [0.0, 0.0, w as f32, h as f32];
    let corners = Corners { tl: [0.0, 0.0], tr: [rect[2], 0.0], bl: [0.0, rect[3]], br: [rect[2], rect[3]] };
    let scene_for = |sigma: f32, cached: bool| {
        let mut s = Scene::new();
        let mut q = UiQuad::new(UiTexture::Picture(pic), corners, Corners::splat([1.0; 4]));
        q.blend = Blend::Alpha;
        if sigma <= 0.0 {
            s.ui_quad(&q);
            return s;
        }
        let scale = downscale(sigma);
        s.buffered_begin(&BufferedBegin {
            id: 1,
            rect,
            background: [0.0; 4],
            frame_buffer_scale: [scale; 2],
            blur_sigma: [sigma * scale; 2],
            blur_radius: [kernel_size(sigma * scale); 2],
            blur_rotation: 0.0,
            grayscale: 0.0,
            draw_original: false,
            effect_in_front: false,
            colour: Corners::splat([0.9, 0.9, 0.9, 1.0]),
            blend: Blend::Alpha,
            effect_colour: Corners::splat([0.9, 0.9, 0.9, 1.0]),
            effect_blend: Blend::Alpha,
            cached,
        });
        s.ui_quad(&q);
        s.buffered_end();
        s
    };
    println!("adapter {} | window {w}x{h} | picture {pw}x{ph} | {frames} frames", r.adapter_name());
    let mut run = |label: &str, make: &dyn Fn(usize) -> Scene| {
        for k in 0..20 {
            r.render(&make(k)).expect("render");
            r.read_pixels().expect("read");
        }
        let t0 = Instant::now();
        for k in 0..frames {
            r.render(&make(k)).expect("render");
            r.read_pixels().expect("read");
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0 / frames as f64;
        println!("{label:<44} {ms:7.3} ms/frame");
        ms
    };
    let plain = run("sharp picture (one quad)", &|_| scene_for(0.0, false));
    for sigma in [10.0f32, 15.0, 20.0] {
        let (scale, fb) = (downscale(sigma), sigma * downscale(sigma));
        let label = format!("blur {sigma} settled (scale {scale:.1}, sigma {fb:.1} in the buffer)");
        let settled = run(&label, &|_| scene_for(sigma, true));
        let label = format!("blur {sigma} moving (redrawn every frame)");
        let moving = run(&label, &|k| scene_for(sigma + (k % 2) as f32 * 0.01, true));
        println!("    cost over the sharp picture: settled {:+.3} ms, moving {:+.3} ms", settled - plain, moving - plain);
    }
}
