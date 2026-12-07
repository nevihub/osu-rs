//! `Scene::view` draws the frame as a window of its own size inside a rectangle of the surface (lazer's `ScalingContainer`), and
//! `Scene::play_rect` moves only the playfield.

use osu_render::{Blend, Corners, RenderConfig, Renderer, Scene, UiQuad, UiTexture};

fn renderer() -> Renderer {
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    pollster::block_on(Renderer::new_offscreen(64, 64, cfg)).expect("no usable GPU adapter: these tests need one and must not pass without it")
}

fn px(img: &image::RgbaImage, x: u32, y: u32) -> [u8; 3] {
    let p = img.get_pixel(x, y).0;
    [p[0], p[1], p[2]]
}

#[test]
fn window_shapes_are_placed_and_clipped_in_the_view() {
    let mut r = renderer();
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
    let mut r = renderer();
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
    let mut r = renderer();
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
