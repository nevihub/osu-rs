//! `Scene::view` draws the frame as a window of its own size inside a rectangle of the surface (lazer's `ScalingContainer`), and
//! `Scene::play_rect` moves only the playfield.

use osu_render::{Blend, Corners, Scene, UiQuad, UiTexture};
use crate::common::renderer_sized;

fn px(img: &image::RgbaImage, x: u32, y: u32) -> [u8; 3] {
    let p = img.get_pixel(x, y).0;
    [p[0], p[1], p[2]]
}

#[test]
fn large_arc_keeps_both_caps_and_glow_then_restores_the_view() {
    let mut r = renderer_sized(640, 480);
    r.set_fill_stats(true);
    let mut s = Scene::new();
    s.view = Some([80.25, 46.5, 448.0, 398.0]);
    s.set_window_space(true);
    // The arc centre line has radius 160. Its ends lie at y = +/-80 and the round caps
    // extend another 8 px, followed by 16 px of additive glow.
    s.arc([224.0, 200.0], 168.0, 16.0, 0.0, std::f32::consts::FRAC_PI_6, [1.0; 4], 16.0, Blend::Additive);
    s.rect([-32.0, 16.0], [64.0, 24.0], [0.0, 1.0, 0.0, 1.0]);
    let stats = r.render(&s).unwrap();
    assert!(stats.fill_px < 25_000, "a short arc shaded its full disc of {} pixels", stats.fill_px);
    let img = r.read_pixels().unwrap();
    for y in [166, 326] {
        assert_eq!(px(&img, 443, y), [255; 3]);
    }
    for y in [150, 342] {
        let red = px(&img, 443, y)[0];
        assert!((20..210).contains(&red), "cap glow at {y} was {red}");
    }
    assert_eq!(px(&img, 464, 246), [255; 3], "outermost point of the centre line");
    assert_eq!(px(&img, 90, 72), [0, 255, 0], "later shapes draw beyond the arc");
    assert_eq!(px(&img, 72, 72), [0, 0, 0], "the view still clips later shapes");
}

#[test]
fn rotated_arcs_use_playfield_scale_and_keep_the_first_and_last_caps() {
    use std::f32::consts::{FRAC_PI_2, PI};

    let mut r = renderer_sized(800, 600);
    let mut s = Scene::new();
    // The centre maps to (400, 310). At scale 1.25 the ring centre line has radius 170
    // and the caps extend 10 pixels past its ends.
    s.arc([256.0, 192.0], 144.0, 16.0, -FRAC_PI_2, FRAC_PI_2, [1.0; 4], 0.0, Blend::Alpha);
    s.arc([256.0, 192.0], 144.0, 16.0, FRAC_PI_2, 0.0, [1.0; 4], 0.0, Blend::Alpha);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    for (x, y) in [(230, 318), (570, 318), (400, 131), (400, 488)] {
        assert_eq!(px(&img, x, y), [255; 3], "missing arc at {x}, {y}");
    }

    let mut batched = Scene::new();
    batched.arc([256.0, 192.0], 144.0, 16.0, 0.0, PI, [1.0; 4], 0.0, Blend::Alpha);
    batched.arc([256.0, 192.0], 32.0, 4.0, 0.0, 0.1, [1.0; 4], 0.0, Blend::Alpha);
    assert_eq!(r.render(&batched).unwrap().draw_calls, 1, "whole rings and small arcs should still batch");
}

#[test]
fn window_shapes_are_placed_and_clipped_in_the_view() {
    let mut r = renderer_sized(64, 64);
    let mut s = Scene::new();
    s.view = Some([16.0, 8.0, 32.0, 32.0]);
    s.backdrop = Some([0.0, 0.0, 1.0, 1.0]);
    s.set_window_space(true);
    // a rectangle at the view's own (0, 0), 10 x 10, and one covering far more than the view
    s.rect([0.0, 0.0], [10.0, 10.0], [1.0, 0.0, 0.0, 1.0]);
    s.rect([20.0, 20.0], [100.0, 100.0], [0.0, 1.0, 0.0, 1.0]);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    assert_eq!(px(&img, 16, 8), [255, 0, 0], "the view's corner");
    assert_eq!(px(&img, 25, 17), [255, 0, 0]);
    assert_eq!(px(&img, 26, 18), [0, 0, 255], "uncovered pixels of the view show the backdrop too (the clear ignores the viewport)");
    assert_eq!(px(&img, 15, 8), [0, 0, 255], "left of the view is the backdrop");
    assert_eq!(px(&img, 16, 7), [0, 0, 255], "above the view is the backdrop");
    assert_eq!(px(&img, 40, 30), [0, 255, 0]);
    assert_eq!(px(&img, 47, 39), [0, 255, 0], "the last pixel of the view");
    assert_eq!(px(&img, 48, 39), [0, 0, 255], "the shape does not leave the view");
    assert_eq!(px(&img, 47, 40), [0, 0, 255]);
}

#[test]
fn ui_quads_follow_the_view_and_their_masks() {
    let mut r = renderer_sized(64, 64);
    let mut s = Scene::new();
    s.view = Some([16.0, 8.0, 32.0, 32.0]);
    s.backdrop = Some([0.0, 0.0, 0.0, 1.0]);
    let q = |x: f32, y: f32, w: f32, h: f32| Corners { tl: [x, y], tr: [x + w, y], bl: [x, y + h], br: [x + w, y + h] };
    s.ui_quad(&UiQuad::new(UiTexture::White, q(0.0, 0.0, 10.0, 10.0), Corners::splat([1.0, 0.0, 0.0, 1.0])));
    s.ui_quad(&UiQuad::new(UiTexture::White, q(20.0, 20.0, 100.0, 100.0), Corners::splat([0.0, 1.0, 0.0, 1.0])));
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    assert_eq!(px(&img, 16, 8), [255, 0, 0]);
    assert_eq!(px(&img, 25, 17), [255, 0, 0]);
    assert_eq!(px(&img, 26, 18), [0, 0, 0]);
    assert_eq!(px(&img, 36, 28), [0, 255, 0], "the quad starts at view (20, 20)");
    assert_eq!(px(&img, 35, 27), [0, 0, 0]);
    assert_eq!(px(&img, 47, 39), [0, 255, 0]);
    assert_eq!(px(&img, 48, 39), [0, 0, 0]);
}

#[test]
fn play_rect_moves_the_playfield_only() {
    let mut r = renderer_sized(64, 64);
    let rect = [10.0, 6.0, 40.0, 30.0];
    let mut s = Scene::new();
    s.play_rect = Some(rect);
    s.disc([256.0, 200.0], 40.0, [1.0; 4], [1.0; 4], Blend::Alpha);
    s.set_window_space(true);
    s.rect([0.0, 60.0], [4.0, 4.0], [1.0, 0.0, 0.0, 1.0]);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    let l = osu_render::Layout::for_rect(rect);
    let c = l.to_screen([256.0, 200.0]);
    assert!(px(&img, c[0] as u32, c[1] as u32)[0] > 200, "the disc is at the rectangle's centre {c:?}");
    assert_eq!(px(&img, 1, 61), [255, 0, 0], "window-space shapes stay where they are");
}

/// `Scene::under` is drawn first over the whole surface (the scaled frame's backdrop), the scene in its view above it, and `Scene::over` last
/// over the whole surface, ignoring the view (lazer's overlays under `ExcludeOverlays`).
#[test]
fn under_and_over_scenes_draw_around_the_view() {
    let mut r = renderer_sized(64, 64);
    let mut under = Scene::new();
    under.set_window_space(true);
    under.rect([0.0, 0.0], [64.0, 64.0], [0.0, 0.0, 1.0, 1.0]);
    let mut over = Scene::new();
    over.set_window_space(true);
    // window pixels: this square lies partly outside the view and covers the frame's corner
    over.rect([10.0, 2.0], [12.0, 12.0], [1.0, 1.0, 0.0, 1.0]);
    let mut s = Scene::new();
    s.view = Some([16.0, 8.0, 32.0, 32.0]);
    s.set_window_space(true);
    s.rect([0.0, 0.0], [10.0, 10.0], [1.0, 0.0, 0.0, 1.0]);
    s.under = Some(Box::new(under));
    s.over = Some(Box::new(over));
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    assert_eq!(px(&img, 2, 2), [0, 0, 255], "the under scene fills the surface");
    assert_eq!(px(&img, 26, 30), [0, 0, 255], "pixels of the view nothing covers show it");
    assert_eq!(px(&img, 25, 17), [255, 0, 0], "the frame draws in its view");
    assert_eq!(px(&img, 12, 4), [255, 255, 0], "the over scene draws outside the view");
    assert_eq!(px(&img, 18, 10), [255, 255, 0], "and over the frame, in window pixels");
    assert_eq!(px(&img, 22, 10), [255, 0, 0], "to its own edge");
}
