//! Renders small scenes offscreen and checks pixels. Needs a GPU adapter; without one the test fails.

use osu_render::{rgb8, Approach, RenderConfig, Renderer, Scene, SliderId};

fn renderer(w: u32, h: u32) -> Renderer {
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    pollster::block_on(Renderer::new_offscreen(w, h, cfg))
        .expect("no usable GPU adapter: these tests need one and must not pass without it")
}

fn px(img: &image::RgbaImage, p: [f32; 2]) -> [u8; 4] {
    img.get_pixel(p[0].round() as u32, p[1].round() as u32).0
}

fn close(a: [u8; 4], b: [u8; 4], tol: i32) -> bool {
    (0..3).all(|i| (a[i] as i32 - b[i] as i32).abs() <= tol)
}

#[test]
fn hit_circle_inside_border_outside() {
    let mut r = renderer(640, 480);
    let mut s = Scene::new();
    let color = rgb8(255, 0, 0);
    s.hit_circle([256.0, 192.0], 40.0, color, 1.0, 0, None);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    let c = r.playfield_to_screen([256.0, 192.0]);
    let radius_px = 40.0 * r.layout().scale;
    // Inside: mostly the fill colour (red), not white, not background.
    let inside = px(&img, [c[0] + radius_px * 0.4, c[1]]);
    assert!(inside[0] > 180 && inside[1] < 60 && inside[2] < 60, "inside should be red, got {inside:?}");
    // Border: white ring just inside the edge.
    let border = px(&img, [c[0] + radius_px - 2.0, c[1]]);
    assert!(border[0] > 220 && border[1] > 220 && border[2] > 220, "border should be white, got {border:?}");
    // Outside: background.
    let outside = px(&img, [c[0] + radius_px + 4.0, c[1]]);
    assert!(close(outside, [0, 0, 0, 255], 2), "outside should be background, got {outside:?}");
    // Round: same colour at the same distance in a diagonal direction.
    let d = radius_px * 0.4 * std::f32::consts::FRAC_1_SQRT_2;
    let diag = px(&img, [c[0] + d, c[1] + d]);
    assert!(close(diag, inside, 12), "diagonal {diag:?} vs axis {inside:?}");
    // Edge is anti-aliased: some pixel along the edge is neither border-white nor background.
    let mut mid = false;
    for k in 0..32 {
        let ang = k as f32 * 0.19;
        for i in 0..6 {
            let rr = radius_px - 3.0 + i as f32;
            let p = px(&img, [c[0] + rr * ang.cos(), c[1] + rr * ang.sin()]);
            // Outer edge: a pixel between white border and the black background.
            mid |= rr > radius_px - 1.5 && p[0] > 20 && p[0] < 235 && p[1] > 20 && p[1] < 235;
        }
    }
    assert!(mid, "edge should have partially covered pixels");
}

#[test]
fn approach_circle_is_a_ring() {
    let mut r = renderer(640, 480);
    let mut s = Scene::new();
    s.hit_circle([256.0, 192.0], 30.0, rgb8(0, 255, 0), 1.0, 3, Some(Approach { scale: 2.0, alpha: 1.0 }));
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    let c = r.playfield_to_screen([256.0, 192.0]);
    let rad = 30.0 * r.layout().scale;
    let on_ring = px(&img, [c[0] + rad * 2.0 - 1.5, c[1]]);
    assert!(on_ring[1] > 150, "approach ring should be lit, got {on_ring:?}");
    let off_ring = px(&img, [c[0] + rad * 1.5, c[1]]);
    assert!(close(off_ring, [0, 0, 0, 255], 2), "between circle and ring must be background, got {off_ring:?}");
}

#[test]
fn slider_overlap_is_even_and_snaking_clips() {
    let mut r = renderer(640, 480);
    let l = r.layout();
    // A path that doubles back over itself: right, then back left on the same line, then down.
    let path = [[100.0, 190.0], [400.0, 190.0], [150.0, 190.0], [150.0, 300.0]];
    let mut s = Scene::new();
    s.slider_body(SliderId(1), &path, 30.0, rgb8(255, 100, 0), 0.5, 0.0, 1.0);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    // On the doubled-back stretch (drawn twice) vs on the single stretch: same colour at the centre line.
    let doubled = px(&img, l.to_screen([300.0, 190.0]));
    let single = px(&img, l.to_screen([150.0, 270.0]));
    assert!(close(doubled, single, 3), "overlap must not darken: {doubled:?} vs {single:?}");
    assert!(doubled[0] > 20, "slider should be visible, got {doubled:?}");
    // Same off-centre, where the two passes cross at a different distance from their centre lines.
    let a = px(&img, l.to_screen([300.0, 200.0]));
    let b = px(&img, l.to_screen([150.0, 280.0]));
    assert!(a[0] > 20 && b[0] > 20);

    // Snaking: only the first half visible.
    s.clear();
    s.slider_body_cached(SliderId(1), 30.0, rgb8(255, 100, 0), 1.0, 0.0, 0.2);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    let visible = px(&img, l.to_screen([150.0, 190.0]));
    let hidden = px(&img, l.to_screen([380.0, 190.0]));
    assert!(visible[0] > 100, "start of slider visible, got {visible:?}");
    assert!(close(hidden, [0, 0, 0, 255], 2), "end of slider hidden, got {hidden:?}");
}

#[test]
fn cached_unknown_slider_is_an_error() {
    let mut r = renderer(64, 64);
    let mut s = Scene::new();
    s.slider_body_cached(SliderId(99), 30.0, rgb8(1, 2, 3), 1.0, 0.0, 1.0);
    assert!(matches!(r.render(&s), Err(osu_render::RenderError::UnknownSlider(99))));
}

#[test]
fn text_and_rect_draw_where_asked() {
    let mut r = renderer(320, 200);
    let mut s = Scene::new();
    s.rect([10.0, 10.0], [50.0, 20.0], [0.0, 1.0, 0.0, 1.0]);
    s.text([100.0, 50.0], 48.0, [1.0, 1.0, 1.0, 1.0], osu_render::Align::Left, "88");
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    assert!(close(px(&img, [30.0, 20.0]), [0, 255, 0, 255], 2));
    assert!(close(px(&img, [5.0, 5.0]), [0, 0, 0, 255], 2));
    let lit = (100..180).flat_map(|x| (50..110).map(move |y| (x, y))).filter(|&(x, y)| img.get_pixel(x, y).0[0] > 128).count();
    assert!(lit > 200, "text should light pixels, got {lit}");
}

#[test]
fn mapping_round_trips_and_is_centred() {
    let r = renderer(800, 600);
    let l = r.layout();
    // 800x600: area width = min(640, 480*4/3 = 640) -> scale 1.25, playfield centred.
    assert!((l.scale - 1.25).abs() < 1e-5);
    let c = r.playfield_to_screen([256.0, 192.0]);
    assert!((c[0] - 400.0).abs() < 1e-3 && (c[1] - 300.0).abs() < 1e-3);
    let p = r.screen_to_playfield(r.playfield_to_screen([12.5, 77.0]));
    assert!((p[0] - 12.5).abs() < 1e-3 && (p[1] - 77.0).abs() < 1e-3);
}
