//! Buffered containers against osu-framework's `BufferedContainer`: the blur is checked against a CPU transcription of `sh_Blur.fs`
//! (taps half way between texels, so the bilinear sampling is exact), the plain blit against drawing the children directly, and the
//! cache against the redraw counters. Needs a GPU adapter; without one the tests fail.
#![allow(clippy::needless_range_loop)] // the CPU reference indexes a 2D grid by (x, y) as the shader does

use osu_render::{Blend, Corners, Renderer, Scene, UiQuad, UiTexture};
use crate::common::{begin, blur_line, kernel_size, pixel, renderer_sized};

const W: u32 = 192;
const H: u32 = 160;

fn rect_quad(x: f32, y: f32, w: f32, h: f32) -> Corners<[f32; 2]> {
    Corners { tl: [x, y], tr: [x + w, y], bl: [x, y + h], br: [x + w, y + h] }
}

fn white_box(s: &mut Scene, x: f32, y: f32, w: f32, h: f32, colour: [f32; 4]) {
    let mut q = UiQuad::new(UiTexture::White, rect_quad(x, y, w, h), Corners::splat(colour));
    q.blend = Blend::Alpha;
    s.ui_quad(&q);
}

#[test]
fn plain_container_draws_like_its_children() {
    let mut r = renderer_sized(W, H);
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
    let mut r = renderer_sized(W, H);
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

/// framework: sh_Grayscale.fs: the colour mixed towards its luminance (0.299, 0.587, 0.114) by `GrayscaleStrength`.
#[test]
fn grayscale_mixes_towards_the_luminance() {
    let mut r = renderer_sized(W, H);
    for strength in [0.5f32, 1.0] {
        let mut s = Scene::new();
        let mut b = begin(3, [40.0, 40.0, 60.0, 50.0]);
        b.grayscale = strength;
        s.buffered_begin(&b);
        white_box(&mut s, 50.0, 50.0, 30.0, 20.0, [0.8, 0.4, 0.2, 1.0]);
        s.buffered_end();
        r.render(&s).unwrap();
        let got = pixel(&r.read_pixels().unwrap(), 60, 55);
        let luminance = 0.8 * 0.299 + 0.4 * 0.587 + 0.2 * 0.114;
        for (c, v) in [0.8f32, 0.4, 0.2].into_iter().enumerate() {
            let want = (v + (luminance - v) * strength) * 255.0;
            assert!((f32::from(got[c]) - want).abs() <= 1.5, "strength {strength} channel {c}: {got:?}, want {want}");
        }
    }
}

#[test]
fn cached_container_redraws_only_when_its_content_changes() {
    let mut r = renderer_sized(W, H);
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

/// Many quads under one mask (the HUD square graph's cubes): the mask record is hashed once per container, not
/// once per quad, but a change to the mask alone — border colour, then corner radius — must still redraw, and the
/// redrawn frame must be the picture a fresh renderer draws.
#[test]
fn a_cached_container_redraws_when_only_its_mask_changes() {
    fn masked(border: [f32; 4], corner_radius: f32) -> Scene {
        let mut s = Scene::new();
        let mut b = begin(31, [30.0, 30.0, 140.0, 90.0]);
        b.cached = true;
        s.buffered_begin(&b);
        s.push_masking(&osu_render::MaskingInfo {
            screen_space_aabb: [30, 30, 140, 90],
            masking_rect: [30.0, 30.0, 140.0, 90.0],
            to_masking_space: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [-30.0, -30.0, 1.0]],
            corner_radius,
            corner_exponent: 2.0,
            border_thickness: 2.0,
            border_colour: Corners::splat(border),
            blend_range: 1.0,
            ..Default::default()
        });
        white_box(&mut s, 30.0, 30.0, 140.0, 90.0, [0.2, 0.4, 0.6, 1.0]);
        for i in 0..48 {
            white_box(&mut s, 40.0 + (i % 12) as f32 * 10.0, 40.0 + (i / 12) as f32 * 10.0, 6.0, 6.0, [1.0, 0.5, 0.2, 1.0]);
        }
        s.pop_masking();
        s.buffered_end();
        s
    }
    let red = [1.0, 0.0, 0.0, 1.0];
    let blue = [0.0, 0.0, 1.0, 1.0];
    let mut r = renderer_sized(W, H);
    let first = r.render(&masked(red, 4.0)).unwrap();
    assert_eq!((first.fb_redraws, first.fb_reused), (1, 0));
    let a = r.read_pixels().unwrap();
    let second = r.render(&masked(red, 4.0)).unwrap();
    assert_eq!((second.fb_redraws, second.fb_reused), (0, 1), "same mask under many quads: blitted again");
    assert_eq!(r.read_pixels().unwrap(), a);
    for (border, radius) in [(blue, 4.0), (blue, 9.0)] {
        let scene = masked(border, radius);
        let stats = r.render(&scene).unwrap();
        assert_eq!((stats.fb_redraws, stats.fb_reused), (1, 0), "a mask-only change redraws");
        let mut fresh = renderer_sized(W, H);
        fresh.render(&scene).unwrap();
        assert_eq!(r.read_pixels().unwrap(), fresh.read_pixels().unwrap(), "the redrawn frame is a fresh renderer's");
    }
    // back to the first look: the digest cache is per call, so this differs from the last drawn frame and redraws
    let stats = r.render(&masked(red, 4.0)).unwrap();
    assert_eq!((stats.fb_redraws, stats.fb_reused), (1, 0));
    assert_eq!(r.read_pixels().unwrap(), a);
}

#[test]
fn cached_blit_is_the_same_picture_as_the_redraw() {
    let mut r = renderer_sized(W, H);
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

/// A cached container that stops changing keeps only the buffers its blits read, and every later change (content, blur, size, the
/// original shown too) draws what a renderer that never freed one draws.
#[test]
fn a_settled_container_frees_its_scratch_buffers_and_draws_every_change_right() {
    #[derive(Clone, Copy)]
    struct Look {
        size: [f32; 2],
        sigma: f32,
        original: bool,
        colour: [f32; 4],
    }
    let make = |l: Look| {
        let mut s = Scene::new();
        let mut b = begin(11, [30.0, 30.0, l.size[0], l.size[1]]);
        b.cached = true;
        b.blur_sigma = [l.sigma; 2];
        b.blur_radius = [kernel_size(l.sigma); 2];
        b.draw_original = l.original;
        s.buffered_begin(&b);
        white_box(&mut s, 50.0, 45.0, 20.0, 20.0, l.colour);
        s.buffered_end();
        s
    };
    let base = Look { size: [70.0, 60.0], sigma: 4.0, original: false, colour: [1.0, 0.5, 0.2, 1.0] };
    let looks = [
        base,
        Look { original: true, ..base },
        Look { sigma: 2.0, ..base },
        Look { size: [90.0, 80.0], ..base },
        Look { sigma: 0.0, ..base },
        Look { colour: [0.2, 0.9, 0.4, 1.0], ..base },
        base,
    ];
    let before = osu_render::gpu_memory().frame_buffers;
    let mut settled = renderer_sized(W, H);
    for (n, look) in looks.into_iter().enumerate() {
        let mut fresh = renderer_sized(W, H);
        fresh.render(&make(look)).unwrap();
        let want = fresh.read_pixels().unwrap();
        drop(fresh);
        for frame in 0..300 {
            let stats = settled.render(&make(look)).unwrap();
            assert_eq!(stats.fb_redraws, u32::from(frame == 0), "look {n} frame {frame}");
            if matches!(frame, 0 | 1 | 239 | 240 | 241 | 299) {
                assert!(settled.read_pixels().unwrap() == want, "look {n} frame {frame} differs from a fresh renderer's");
            }
        }
        // (each nextest test has this process to itself, so the counter is this renderer's)
        let one = (look.size[0] * look.size[1]) as u64 * 4;
        let kept = 1 + u64::from(look.original);
        assert_eq!(osu_render::gpu_memory().frame_buffers - before, kept * one, "look {n} keeps {kept} buffers");
    }
    for _ in 0..6 {
        settled.render(&Scene::new()).unwrap();
    }
    assert_eq!(osu_render::gpu_memory().frame_buffers, before, "a container nobody draws any more keeps none");
}

fn blurred_box(size: [f32; 2]) -> Scene {
    let mut s = Scene::new();
    let mut b = begin(12, [30.0, 30.0, size[0], size[1]]);
    b.cached = true;
    b.blur_sigma = [3.0; 2];
    b.blur_radius = [kernel_size(3.0); 2];
    s.buffered_begin(&b);
    white_box(&mut s, 50.0, 45.0, 20.0, 20.0, [1.0, 0.5, 0.2, 1.0]);
    s.buffered_end();
    s
}

/// Buffers made ahead are made one a frame, the container draws the same with them as without and makes none itself, and what it
/// leaves behind goes one a frame.
#[test]
fn buffers_made_ahead_are_used_and_let_go_one_a_frame() {
    let sizes = [[70, 60], [90, 80]];
    let [first, second] = sizes.map(|[w, h]| u64::from(w * h * 4));
    let scenes = sizes.map(|s| blurred_box(s.map(|v| v as f32)));
    let mut r = renderer_sized(W, H);
    let none = osu_render::gpu_memory().frame_buffers;
    let check = |r: &mut Renderer, scene: &Scene, steps: &[(u64, u64)]| for (n, (a, b)) in steps.iter().enumerate() {
        r.render(scene).unwrap();
        assert_eq!(osu_render::gpu_memory().frame_buffers - none, a * first + b * second, "step {n} of {steps:?}");
    };
    r.reserve_frame_buffers(12, &sizes);
    check(&mut r, &Scene::new(), &[(1, 0), (2, 0), (3, 0), (3, 1)]);
    // the same request again keeps them
    r.reserve_frame_buffers(12, &sizes);
    check(&mut r, &Scene::new(), &[(3, 2), (3, 3), (3, 3)]);
    for (scene, steps) in scenes.iter().zip([&[(3, 3), (3, 3)][..], &[(2, 3), (1, 3), (0, 3), (0, 3)]]) {
        check(&mut r, scene, steps);
        let got = r.read_pixels().unwrap();
        let mut fresh = renderer_sized(W, H);
        fresh.render(scene).unwrap();
        assert!(got == fresh.read_pixels().unwrap());
    }
    // not used after all
    r.reserve_frame_buffers(12, &sizes[..1]);
    check(&mut r, &scenes[1], &[(1, 3), (2, 3), (3, 3)]);
    r.reserve_frame_buffers(12, &[]);
    check(&mut r, &scenes[1], &[(2, 3), (1, 3), (0, 3)]);
    // nine at once, as when a play is left behind the loader
    r.reserve_frame_buffers(12, &[[70, 60], [90, 80], [90, 80]]);
    for _ in 0..12 { r.render(&Scene::new()).unwrap(); }
    r.reserve_frame_buffers(12, &[]);
    check(&mut r, &Scene::new(), &[(2, 6), (1, 6), (0, 6), (0, 5), (0, 4), (0, 3), (0, 2), (0, 1), (0, 0)]);
}

/// Two containers let go in the same frame: one buffer of the six goes a frame.
#[test]
fn several_containers_buffers_go_one_a_frame() {
    let mut r = renderer_sized(W, H);
    let none = osu_render::gpu_memory().frame_buffers;
    let mut s = Scene::new();
    for id in [21, 22] {
        s.buffered_begin(&osu_render::BufferedBegin { blur_sigma: [3.0; 2], blur_radius: [kernel_size(3.0); 2], ..begin(id, [30.0, 30.0, 70.0, 60.0]) });
        white_box(&mut s, 50.0, 45.0, 20.0, 20.0, [1.0; 4]);
        s.buffered_end();
    }
    r.render(&s).unwrap();
    let held: Vec<_> = (0..12).map(|_| {
        r.render(&Scene::new()).unwrap();
        (osu_render::gpu_memory().frame_buffers - none) / (70 * 60 * 4)
    }).collect();
    assert_eq!(held, [6, 6, 6, 6, 5, 4, 3, 2, 1, 0, 0, 0]);
}

/// The buffers made ahead never hold more than 64 MB: a size waits until the ones before it are in use, and one that is too big by
/// itself (4K's) is made when it is drawn.
#[test]
fn buffers_made_ahead_stay_under_their_limit() {
    let mut r = renderer_sized(W, H);
    let none = osu_render::gpu_memory().frame_buffers;
    let three = |side: u64| 3 * 4 * side * side;
    assert!(three(2048) + 4 * 2100 * 2100 > 64 << 20 && three(2400) > 64 << 20);
    r.reserve_frame_buffers(12, &[[2400, 2400], [2048, 2048], [2100, 2100]]);
    let mut held = |scene: &Scene| (0..9).map(|_| {
        r.render(scene).unwrap();
        osu_render::gpu_memory().frame_buffers - none
    }).max().unwrap();
    assert_eq!(held(&Scene::new()), three(2048));
    assert_eq!(held(&blurred_box([2048.0; 2])), three(2048) + three(2100));
}

/// A container that changes size every frame retires more than one a frame can free: the backlog stays bounded.
#[test]
fn a_container_resized_every_frame_does_not_fill_the_memory() {
    let mut r = renderer_sized(W, H);
    let none = osu_render::gpu_memory().frame_buffers;
    for n in 0..40 {
        r.render(&blurred_box([1400.0 + n as f32, 1400.0])).unwrap();
        let held = osu_render::gpu_memory().frame_buffers - none;
        assert!(held <= (256 << 20) + 3 * 4 * 1440 * 1400, "frame {n}: {held}");
    }
}
