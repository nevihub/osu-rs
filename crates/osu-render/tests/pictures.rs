//! Full-size pictures (`Renderer::create_picture`, `UiTexture::Picture`): a beatmap's background drawn as a UI quad, alone and inside a
//! blurred buffered container as lazer's `Background.BlurTo` does (`BufferedContainer(cachedFrameBuffer: true)`, `FrameBufferScale`
//! scaled down for a big sigma). The blur is checked against a CPU transcription of `sh_Blur.fs` (as `buffered.rs` does, taps half way
//! between texels), the scaled buffer against the full-size blur, the cache against the redraw counters. Needs a GPU adapter; without
//! one the tests fail.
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

fn picture_quad(id: osu_render::PictureId, rect: [f32; 4]) -> UiQuad {
    let mut q = UiQuad::new(UiTexture::Picture(id), rect_quad(rect[0], rect[1], rect[2], rect[3]), Corners::splat([1.0; 4]));
    q.blend = Blend::Alpha;
    q
}

fn pixel(img: &image::RgbaImage, x: u32, y: u32) -> [u8; 4] {
    img.get_pixel(x, y).0
}

/// A picture of `w` x `h` opaque grey texels: `f(x, y)` is the grey level.
fn grey(w: u32, h: u32, f: impl Fn(u32, u32) -> u8) -> Vec<u8> {
    let mut v = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let g = f(x, y);
            v.extend_from_slice(&[g, g, g, 255]);
        }
    }
    v
}

#[test]
fn a_picture_quad_shows_the_pixels_of_the_picture() {
    let mut r = renderer();
    // 4 x 2 texels, each its own colour; drawn 1:1 pixel (the picture is bigger than the UI atlas's 976 px limit would allow too)
    let colours: [[u8; 4]; 8] = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 0, 255], [0, 255, 255, 255], [255, 0, 255, 255], [128, 128, 128, 255], [255, 255, 255, 255]];
    let rgba: Vec<u8> = colours.iter().flatten().copied().collect();
    let pic = r.create_picture(&rgba, 4, 2).expect("picture");
    assert_eq!(r.picture_size(pic), Some([4, 2]));
    let mut s = Scene::new();
    s.ui_quad(&picture_quad(pic, [0.0, 0.0, 80.0, 40.0]));
    r.render(&s).unwrap();
    let got = r.read_pixels().unwrap();
    // each texel covers 20 x 20 pixels (bilinear between them: the pixel at 10 has its centre at 10.5, a fortieth of a texel past the
    // texel's centre, which mixes in 2.5 % of the next one, so 16/255 at most)
    for (i, c) in colours.iter().enumerate() {
        let (tx, ty) = ((i % 4) as u32, (i / 4) as u32);
        let px = pixel(&got, tx * 20 + 10, ty * 20 + 10);
        for k in 0..3 {
            assert!((i32::from(px[k]) - i32::from(c[k])).abs() <= 16, "texel {i}: {px:?} vs {c:?}");
        }
    }
    // outside the quad nothing is drawn
    assert_eq!(pixel(&got, 100, 100), [0, 0, 0, 255]);
    // `texture_rect` picks the part: the right half of the picture over the same quad
    let mut q = picture_quad(pic, [0.0, 0.0, 80.0, 40.0]);
    q.texture_rect = Some([0.5, 0.0, 0.5, 1.0]);
    let mut s = Scene::new();
    s.ui_quad(&q);
    r.render(&s).unwrap();
    let got = r.read_pixels().unwrap();
    // the quad now holds two texels of 40 px each: the middle of the first is the third texel of the picture
    let px = pixel(&got, 19, 10);
    assert!(px[2] >= 240 && px[0] <= 16 && px[1] <= 16, "the third texel at the left: {px:?}");
    // a removed picture draws nothing, and its id is free for the next
    assert!(r.remove_picture(pic));
    assert!(!r.remove_picture(pic));
    let mut s = Scene::new();
    s.ui_quad(&picture_quad(pic, [0.0, 0.0, 80.0, 40.0]));
    r.render(&s).unwrap();
    let got = r.read_pixels().unwrap();
    assert_eq!(pixel(&got, 10, 10), [0, 0, 0, 255]);
}

/// `sh_Blur.fs` on one row or column of texel values (see `buffered.rs`).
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

/// A picture with detail at every scale: a bright square, a ramp and some stripes.
fn test_picture(w: u32, h: u32) -> Vec<u8> {
    grey(w, h, |x, y| {
        let square = (w / 3..w / 2).contains(&x) && (h / 3..h / 2).contains(&y);
        let stripes = x > w * 2 / 3 && (x / 4) % 2 == 0;
        if square {
            255
        } else if stripes {
            200
        } else {
            (x * 90 / w) as u8
        }
    })
}

#[test]
fn a_blurred_picture_matches_the_shader_on_the_cpu() {
    let (pw, ph) = (96u32, 80u32);
    let rgba = test_picture(pw, ph);
    let sigma = 3.0f32;
    let radius = kernel_size(sigma);
    let rect = [20.0, 20.0, pw as f32, ph as f32];
    let mut r = renderer();
    let pic = r.create_picture(&rgba, pw, ph).expect("picture");
    let mut s = Scene::new();
    let mut b = begin(2, rect);
    b.blur_sigma = [sigma; 2];
    b.blur_radius = [radius; 2];
    s.buffered_begin(&b);
    s.ui_quad(&picture_quad(pic, rect));
    s.buffered_end();
    r.render(&s).unwrap();
    let got = r.read_pixels().unwrap();

    let (bw, bh) = (pw as usize, ph as usize);
    let mut grid: Vec<Vec<f32>> = (0..bh).map(|y| (0..bw).map(|x| f32::from(rgba[(y * bw + x) * 4]) / 255.0).collect()).collect();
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
    let mut sum = 0.0f64;
    for y in 0..bh {
        for x in 0..bw {
            // opaque everywhere: the blit's multiplication by alpha changes nothing
            let want = grid[y][x] * 255.0;
            let px = pixel(&got, rect[0] as u32 + x as u32, rect[1] as u32 + y as u32);
            let d = (f32::from(px[0]) - want).abs();
            worst = worst.max(d);
            sum += f64::from(d);
        }
    }
    assert!(worst <= 2.5, "worst difference {worst}/255 (mean {:.3})", sum / (bw * bh) as f64);
}

#[test]
fn a_scaled_down_buffer_blurs_like_the_full_size_one() {
    // lazer: Background.BlurTo: `FrameBufferScale = s`, `BlurSigma = sigma * s`: the same blur from a smaller (cheaper) buffer
    let (pw, ph) = (96u32, 80u32);
    let rgba = test_picture(pw, ph);
    let rect = [20.0, 20.0, pw as f32, ph as f32];
    let mut r = renderer();
    let pic = r.create_picture(&rgba, pw, ph).expect("picture");
    let draw = |r: &mut Renderer, id: u64, scale: f32, sigma: f32| {
        let mut s = Scene::new();
        let mut b = begin(id, rect);
        b.frame_buffer_scale = [scale; 2];
        b.blur_sigma = [sigma * scale; 2];
        b.blur_radius = [kernel_size(sigma * scale); 2];
        s.buffered_begin(&b);
        s.ui_quad(&picture_quad(pic, rect));
        s.buffered_end();
        r.render(&s).unwrap();
        r.read_pixels().unwrap()
    };
    let full = draw(&mut r, 1, 1.0, 6.0);
    let half = draw(&mut r, 2, 0.5, 6.0);
    let mut sum = 0.0f64;
    let mut worst = 0u8;
    for y in 0..ph {
        for x in 0..pw {
            let (a, b) = (pixel(&full, 20 + x, 20 + y), pixel(&half, 20 + x, 20 + y));
            let d = a[0].abs_diff(b[0]);
            worst = worst.max(d);
            sum += f64::from(d);
        }
    }
    let mean = sum / f64::from(pw * ph);
    assert!(mean < 1.5 && worst <= 12, "the half-size buffer differs from the full one by {mean:.3} on average, {worst} at most");
}

#[test]
fn a_cached_container_redraws_when_its_picture_changes() {
    let (pw, ph) = (48u32, 40u32);
    let a = test_picture(pw, ph);
    let b = grey(pw, ph, |x, y| (x * 3 + y) as u8);
    let rect = [10.0, 10.0, pw as f32, ph as f32];
    let mut r = renderer();
    let pic = r.create_picture(&a, pw, ph).expect("picture");
    let frame = |r: &mut Renderer, pic| {
        let mut s = Scene::new();
        let mut begin = begin(9, rect);
        begin.cached = true;
        begin.blur_sigma = [2.0; 2];
        begin.blur_radius = [kernel_size(2.0); 2];
        s.buffered_begin(&begin);
        s.ui_quad(&picture_quad(pic, rect));
        s.buffered_end();
        let stats = r.render(&s).unwrap();
        (stats, r.read_pixels().unwrap())
    };
    let (first, shot_a) = frame(&mut r, pic);
    assert_eq!((first.fb_redraws, first.fb_reused), (1, 0));
    let (second, _) = frame(&mut r, pic);
    assert_eq!((second.fb_redraws, second.fb_reused), (0, 1), "the same picture is not drawn again");
    assert!(r.update_picture(pic, &b, pw, ph));
    let (third, shot_b) = frame(&mut r, pic);
    assert_eq!((third.fb_redraws, third.fb_reused), (1, 0), "new pixels in the picture redraw the buffer");
    assert_ne!(shot_a.as_raw(), shot_b.as_raw());
    // a picture of another size cannot replace it
    assert!(!r.update_picture(pic, &b, pw, ph - 1));
    // a removed picture's id taken by another one is a different picture to the cache too
    assert!(r.remove_picture(pic));
    let again = r.create_picture(&a, pw, ph).expect("picture");
    assert_eq!(again, pic, "the freed id is the first free one");
    let (fourth, shot_c) = frame(&mut r, again);
    assert_eq!(fourth.fb_redraws, 1);
    assert_eq!(shot_a.as_raw(), shot_c.as_raw());
}
