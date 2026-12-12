//! Shared helpers for the `it` tests: making an offscreen renderer, and the CPU reference for framework's blur.

use osu_render::{Blend, BufferedBegin, Corners, RenderConfig, Renderer};

pub fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}

const NO_GPU: &str = "no usable GPU adapter: these tests need one and must not pass without it";

pub fn renderer_bg(w: u32, h: u32, bg: [f32; 4]) -> Renderer {
    let cfg = RenderConfig { background: bg, ..Default::default() };
    pollster::block_on(Renderer::new_offscreen(w, h, cfg)).expect(NO_GPU)
}

pub fn renderer_sized(w: u32, h: u32) -> Renderer {
    renderer_bg(w, h, [0.0, 0.0, 0.0, 1.0])
}

/// framework: Blur.KernelSize
pub fn kernel_size(sigma: f32) -> i32 {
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

pub fn begin(id: u64, rect: [f32; 4]) -> BufferedBegin {
    BufferedBegin {
        id,
        rect,
        background: [0.0; 4],
        frame_buffer_scale: [1.0; 2],
        blur_sigma: [0.0; 2],
        blur_radius: [0; 2],
        blur_rotation: 0.0,
        grayscale: 0.0,
        draw_original: false,
        effect_in_front: false,
        colour: Corners::splat([1.0; 4]),
        blend: Blend::Alpha,
        effect_colour: Corners::splat([1.0; 4]),
        effect_blend: Blend::Alpha,
        cached: false,
    }
}

pub fn pixel(img: &image::RgbaImage, x: u32, y: u32) -> [u8; 4] {
    img.get_pixel(x, y).0
}

/// `sh_Blur.fs` on one row or column of texel values: the taps at `i - 0.5` from the texel centre are the mean of two texels.
pub fn blur_line(line: &[f32], radius: i32, sigma: f32) -> Vec<f32> {
    let gauss = |x: f32| 0.39894f32 * (-0.5 * x * x / (sigma * sigma)).exp() / sigma;
    let n = line.len() as i32;
    let at = |i: i32| line[i.clamp(0, n - 1) as usize];
    (0..n)
        .map(|c| {
            let mut factor = gauss(0.0);
            let mut sum = at(c) * factor;
            let mut total = factor;
            let mut i = 2;
            while i <= 200 {
                let x = i as f32 - 0.5;
                factor = gauss(x) * 2.0;
                total += 2.0 * factor;
                sum += 0.5 * (at(c + i - 1) + at(c + i)) * factor;
                sum += 0.5 * (at(c - i) + at(c - i + 1)) * factor;
                if i >= radius {
                    break;
                }
                i += 2;
            }
            ((sum / total) * 255.0).round() / 255.0
        })
        .collect()
}
