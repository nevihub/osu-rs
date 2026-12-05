//! Buffered containers against osu-framework's `BufferedContainer`: the blur is checked against a CPU transcription of `sh_Blur.fs`
//! (taps half way between texels, so the bilinear sampling is exact), the plain blit against drawing the children directly, and the
//! cache against the redraw counters. Needs a GPU adapter; without one the tests fail.
#![allow(clippy::needless_range_loop)] // the CPU reference indexes a 2D grid by (x, y) as the shader does

use osu_render::{Blend, BufferedBegin, Corners, RenderConfig, Renderer, Scene, UiQuad, UiTexture};

const W: u32 = 192;
const H: u32 = 160;

fn renderer() -> Renderer {
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    pollster::block_on(Renderer::new_offscreen(W, H, cfg)).expect("no usable GPU adapter: these tests need one and must not pass without it")
}

fn rect_quad(x: f32, y: f32, w: f32, h: f32) -> Corners<[f32; 2]> {
    Corners { tl: [x, y], tr: [x + w, y], bl: [x, y + h], br: [x + w, y + h] }
}

fn white_box(s: &mut Scene, x: f32, y: f32, w: f32, h: f32, colour: [f32; 4]) {
    let mut q = UiQuad::new(UiTexture::White, rect_quad(x, y, w, h), Corners::splat(colour));
    q.blend = Blend::Alpha;
    s.ui_quad(&q);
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

fn begin(id: u64, rect: [f32; 4]) -> BufferedBegin {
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

fn pixel(img: &image::RgbaImage, x: u32, y: u32) -> [u8; 4] {
    img.get_pixel(x, y).0
}

#[test]
fn plain_container_draws_like_its_children() {
    let mut r = renderer();
    let mut direct = Scene::new();
    white_box(&mut direct, 50.0, 50.0, 30.0, 20.0, [0.8, 0.4, 0.2, 0.5]);
    r.render(&direct).unwrap();
    let want = r.read_pixels().unwrap();

    let mut s = Scene::new();
    s.buffered_begin(&begin(1, [40.0, 40.0, 60.0, 50.0]));
    white_box(&mut s, 50.0, 50.0, 30.0, 20.0, [0.8, 0.4, 0.2, 0.5]);
    s.buffered_end();
    let stats = r.render(&s).unwrap();
    let got = r.read_pixels().unwrap();
    assert_eq!(stats.fb_redraws, 1);
    // framework: the frame buffer holds the premultiplied-looking colour (src * a over transparent black) and the blit
    // multiplies by alpha again, so a translucent child is darker than drawn directly: 0.8 * 0.5 * 0.5 per channel
    let inside = pixel(&got, 60, 55);
    let direct_px = pixel(&want, 60, 55);
    assert_eq!(direct_px[0], (0.8f32 * 0.5 * 255.0).round() as u8);
    let expect_r = (0.8f32 * 0.5 * 0.5 * 255.0).round() as i32;
    assert!((i32::from(inside[0]) - expect_r).abs() <= 1, "{inside:?} vs {expect_r}");
    // outside the container nothing changes
    assert_eq!(pixel(&got, 20, 20), pixel(&want, 20, 20));
    // an opaque child is identical
    let mut s = Scene::new();
    s.buffered_begin(&begin(1, [40.0, 40.0, 60.0, 50.0]));
    white_box(&mut s, 50.0, 50.0, 30.0, 20.0, [0.8, 0.4, 0.2, 1.0]);
    s.buffered_end();
    r.render(&s).unwrap();
    let got = r.read_pixels().unwrap();
    let mut direct = Scene::new();
    white_box(&mut direct, 50.0, 50.0, 30.0, 20.0, [0.8, 0.4, 0.2, 1.0]);
    r.render(&direct).unwrap();
    let want = r.read_pixels().unwrap();
    for (a, b) in got.pixels().zip(want.pixels()) {
        for c in 0..4 {
            assert!((i32::from(a.0[c]) - i32::from(b.0[c])).abs() <= 1, "{a:?} {b:?}");
        }
    }
}

/// `sh_Blur.fs` on one row or column of texel values: the taps at `i - 0.5` from the texel centre are the mean of two texels.
fn blur_line(line: &[f32], radius: i32, sigma: f32) -> Vec<f32> {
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
                // the tap at c + x (texel centres at c + 0.5): between texels c + i - 1 and c + i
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

#[test]
fn blur_matches_the_shader_on_the_cpu() {
    let sigma = 3.0f32;
    let radius = kernel_size(sigma);
    let rect = [30.0, 30.0, 100.0, 80.0];
    let mut s = Scene::new();
    let mut b = begin(2, rect);
    b.blur_sigma = [sigma, sigma];
    b.blur_radius = [radius, radius];
    s.buffered_begin(&b);
    white_box(&mut s, 60.0, 55.0, 20.0, 14.0, [1.0; 4]);
    s.buffered_end();
    let mut r = renderer();
    r.render(&s).unwrap();
    let got = r.read_pixels().unwrap();

    // the buffer: opaque white (rgb 1, alpha 1) where the box is, transparent black elsewhere
    let (bw, bh) = (rect[2] as usize, rect[3] as usize);
    let mut grid = vec![vec![0.0f32; bw]; bh];
    for (y, row) in grid.iter_mut().enumerate() {
        for (x, v) in row.iter_mut().enumerate() {
            let (sx, sy) = (rect[0] as usize + x, rect[1] as usize + y);
            *v = if (60..80).contains(&sx) && (55..69).contains(&sy) { 1.0 } else { 0.0 };
        }
    }
    for row in grid.iter_mut() {
        *row = blur_line(row, radius, sigma);
    }
    for x in 0..bw {
        let col: Vec<f32> = (0..bh).map(|y| grid[y][x]).collect();
        let out = blur_line(&col, radius, sigma);
        for y in 0..bh {
            grid[y][x] = out[y];
        }
    }
    let mut worst = 0.0f32;
    for y in 0..bh {
        for x in 0..bw {
            // the blit multiplies the colour by the alpha: both equal the blurred value
            let want = grid[y][x] * grid[y][x] * 255.0;
            let px = pixel(&got, rect[0] as u32 + x as u32, rect[1] as u32 + y as u32);
            worst = worst.max((f32::from(px[0]) - want).abs());
        }
    }
    assert!(worst <= 2.5, "worst difference {worst}/255");
    // the blur reaches outside the box, so something was drawn there
    assert!(pixel(&got, 56, 60)[0] > 0);
}

#[test]
fn cached_container_redraws_only_when_its_content_changes() {
    let mut r = renderer();
    let frame = |r: &mut Renderer, x: f32, colour: [f32; 4], cached: bool| {
        let mut s = Scene::new();
        let mut b = begin(7, [x, 40.0, 60.0, 50.0]);
        b.cached = cached;
        b.blur_sigma = [2.0; 2];
        b.blur_radius = [kernel_size(2.0); 2];
        s.buffered_begin(&b);
        white_box(&mut s, x + 10.0, 50.0, 30.0, 20.0, colour);
        s.buffered_end();
        r.render(&s).unwrap()
    };
    let a = frame(&mut r, 40.0, [1.0, 0.5, 0.25, 1.0], true);
    assert_eq!((a.fb_redraws, a.fb_reused), (1, 0));
    let b = frame(&mut r, 40.0, [1.0, 0.5, 0.25, 1.0], true);
    assert_eq!((b.fb_redraws, b.fb_reused), (0, 1), "same content: the buffers are blitted again");
    let moved = frame(&mut r, 52.0, [1.0, 0.5, 0.25, 1.0], true);
    assert_eq!((moved.fb_redraws, moved.fb_reused), (0, 1), "moving the container is not a change of its content");
    let changed = frame(&mut r, 52.0, [0.2, 0.5, 0.25, 1.0], true);
    assert_eq!((changed.fb_redraws, changed.fb_reused), (1, 0), "a child's colour changed");
    // not cached: every frame redraws
    for _ in 0..2 {
        let u = frame(&mut r, 52.0, [0.2, 0.5, 0.25, 1.0], false);
        assert_eq!((u.fb_redraws, u.fb_reused), (1, 0));
    }
    // and a cached frame after those draws the new content
    let c = frame(&mut r, 52.0, [0.2, 0.5, 0.25, 1.0], true);
    assert_eq!(c.fb_reused + c.fb_redraws, 1);
}

#[test]
fn cached_blit_is_the_same_picture_as_the_redraw() {
    let mut r = renderer();
    let make = || {
        let mut s = Scene::new();
        let mut b = begin(9, [30.0, 30.0, 70.0, 60.0]);
        b.cached = true;
        b.blur_sigma = [4.0; 2];
        b.blur_radius = [kernel_size(4.0); 2];
        b.draw_original = true;
        b.effect_colour = Corners::splat([0.3, 0.7, 1.0, 1.0]);
        b.background = [0.3, 0.7, 1.0, 0.0];
        s.buffered_begin(&b);
        white_box(&mut s, 50.0, 45.0, 20.0, 20.0, [1.0; 4]);
        s.buffered_end();
        s
    };
    let first = r.render(&make()).unwrap();
    let a = r.read_pixels().unwrap();
    let second = r.render(&make()).unwrap();
    let b = r.read_pixels().unwrap();
    assert_eq!(first.fb_redraws, 1);
    assert_eq!(second.fb_reused, 1);
    assert_eq!(a, b);
    // the glow (blurred, tinted copy) is behind the original: the box is white, the halo blue-ish
    assert_eq!(pixel(&a, 60, 55)[..3], [255, 255, 255]);
    let halo = pixel(&a, 46, 55);
    assert!(halo[2] > halo[0], "{halo:?}");
}
