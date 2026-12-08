//! Renders small scenes offscreen and checks pixels. Needs a GPU adapter; without one the test fails.

use osu_render::{rgb8, Align, Blend, RenderConfig, Renderer, Scene, SliderId};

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

const WHITE: [f32; 4] = [1.0; 4];

#[test]
fn capture_copies_the_drawn_frame_and_one_request_gives_one_copy() {
    let mut r = renderer(200, 120);
    let mut s = Scene::new();
    s.set_window_space(true);
    s.rect([0.0, 0.0], [100.0, 120.0], rgb8(255, 0, 0));
    assert!(r.request_capture());
    // A frame is drawn; the capture is then there for a worker to finish.
    r.render(&s).unwrap();
    let cap = r.take_capture().expect("a capture after the frame");
    assert_eq!(cap.size(), (200, 120));
    // The next frame is drawn while the worker waits.
    r.render(&Scene::new()).unwrap();
    assert!(r.take_capture().is_none(), "one capture per request");
    let img = std::thread::spawn(move || cap.finish()).join().unwrap().unwrap();
    assert!(close(px(&img, [20.0, 60.0]), [255, 0, 0, 255], 3), "{:?}", px(&img, [20.0, 60.0]));
    assert!(close(px(&img, [150.0, 60.0]), [0, 0, 0, 255], 3), "{:?}", px(&img, [150.0, 60.0]));
}

#[test]
fn disc_inside_border_outside() {
    let mut r = renderer(640, 480);
    let mut s = Scene::new();
    let color = rgb8(255, 0, 0);
    s.disc([256.0, 192.0], 40.0, color, color, Blend::Alpha);
    s.ring([256.0, 192.0], 40.0, 3.0, WHITE, WHITE, 0.0, Blend::Alpha);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    let c = r.playfield_to_screen([256.0, 192.0]);
    let radius_px = 40.0 * r.layout().scale;
    let inside = px(&img, [c[0] + radius_px * 0.4, c[1]]);
    assert!(inside[0] > 180 && inside[1] < 60 && inside[2] < 60, "inside should be red, got {inside:?}");
    let border = px(&img, [c[0] + radius_px - 2.0, c[1]]);
    assert!(border[0] > 220 && border[1] > 220 && border[2] > 220, "border should be white, got {border:?}");
    let outside = px(&img, [c[0] + radius_px + 4.0, c[1]]);
    assert!(close(outside, [0, 0, 0, 255], 2), "outside should be background, got {outside:?}");
    let d = radius_px * 0.4 * std::f32::consts::FRAC_1_SQRT_2;
    let diag = px(&img, [c[0] + d, c[1] + d]);
    assert!(close(diag, inside, 12), "diagonal {diag:?} vs axis {inside:?}");
    let mut mid = false;
    for k in 0..32 {
        let ang = k as f32 * 0.19;
        for i in 0..6 {
            let rr = radius_px - 3.0 + i as f32;
            let p = px(&img, [c[0] + rr * ang.cos(), c[1] + rr * ang.sin()]);
            mid |= rr > radius_px - 1.5 && p[0] > 20 && p[0] < 235 && p[1] > 20 && p[1] < 235;
        }
    }
    assert!(mid, "edge should have partially covered pixels");
}

#[test]
fn disc_gradient_runs_top_to_bottom() {
    let mut r = renderer(640, 480);
    let mut s = Scene::new();
    s.disc([256.0, 192.0], 50.0, [1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0], Blend::Alpha);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    let c = r.playfield_to_screen([256.0, 192.0]);
    let rad = 50.0 * r.layout().scale;
    let top = px(&img, [c[0], c[1] - rad * 0.8]);
    let bottom = px(&img, [c[0], c[1] + rad * 0.8]);
    assert!(top[0] > top[2] + 80, "top should be red-ish, got {top:?}");
    assert!(bottom[2] > bottom[0] + 80, "bottom should be blue-ish, got {bottom:?}");
}

#[test]
fn ring_is_hollow() {
    let mut r = renderer(640, 480);
    let mut s = Scene::new();
    s.ring([256.0, 192.0], 60.0, 5.0, [0.0, 1.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0], 0.0, Blend::Alpha);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    let c = r.playfield_to_screen([256.0, 192.0]);
    let rad = 60.0 * r.layout().scale;
    let on_ring = px(&img, [c[0] + rad - 2.0, c[1]]);
    assert!(on_ring[1] > 150, "ring should be lit, got {on_ring:?}");
    let inside = px(&img, [c[0] + rad * 0.5, c[1]]);
    assert!(close(inside, [0, 0, 0, 255], 2), "inside of a hollow ring is background, got {inside:?}");
    let outside = px(&img, [c[0] + rad + 4.0, c[1]]);
    assert!(close(outside, [0, 0, 0, 255], 2), "outside is background, got {outside:?}");
}

#[test]
fn additive_adds_and_alpha_replaces() {
    let mut r = renderer(320, 240);
    let mut s = Scene::new();
    s.disc([256.0, 192.0], 60.0, [0.5, 0.0, 0.0, 1.0], [0.5, 0.0, 0.0, 1.0], Blend::Alpha);
    s.disc([256.0, 192.0], 40.0, [0.0, 0.5, 0.0, 1.0], [0.0, 0.5, 0.0, 1.0], Blend::Additive);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    let c = r.playfield_to_screen([256.0, 192.0]);
    let p = px(&img, c);
    assert!(close(p, [128, 128, 0, 255], 3), "additive green over red should be yellow-ish, got {p:?}");
    // Half-alpha additive adds half the colour.
    s.clear();
    s.disc([256.0, 192.0], 60.0, [0.2, 0.2, 0.2, 1.0], [0.2, 0.2, 0.2, 1.0], Blend::Alpha);
    s.disc([256.0, 192.0], 40.0, [1.0, 1.0, 1.0, 0.5], [1.0, 1.0, 1.0, 0.5], Blend::Additive);
    r.render(&s).unwrap();
    let p = px(&r.read_pixels().unwrap(), c);
    assert!(close(p, [179, 179, 179, 255], 3), "0.2 + 0.5 = 0.7, got {p:?}");
}

#[test]
fn glow_fades_with_distance() {
    let mut r = renderer(640, 480);
    let mut s = Scene::new();
    s.glow([256.0, 192.0], 10.0, 40.0, WHITE, Blend::Alpha);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    let c = r.playfield_to_screen([256.0, 192.0]);
    let k = r.layout().scale;
    let inside = px(&img, [c[0] + 5.0 * k, c[1]])[0];
    let near = px(&img, [c[0] + 20.0 * k, c[1]])[0];
    let far = px(&img, [c[0] + 45.0 * k, c[1]])[0];
    let gone = px(&img, [c[0] + 60.0 * k, c[1]])[0];
    assert!(inside > 240 && inside > near && near > far && far > 0 && gone < 4, "{inside} {near} {far} {gone}");
}

#[test]
fn arc_covers_its_span_only() {
    let mut r = renderer(640, 480);
    let mut s = Scene::new();
    // Centred on straight down (+y), 40 degrees each side.
    let half = 40f32.to_radians();
    s.arc([256.0, 192.0], 80.0, 8.0, std::f32::consts::FRAC_PI_2, half, WHITE, 0.0, Blend::Alpha);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    let c = r.playfield_to_screen([256.0, 192.0]);
    let rad = 76.0 * r.layout().scale;
    let at = |deg: f32| {
        let a = deg.to_radians();
        px(&img, [c[0] + rad * a.cos(), c[1] + rad * a.sin()])[0]
    };
    assert!(at(90.0) > 240 && at(60.0) > 240 && at(125.0) > 240, "inside span");
    assert!(at(0.0) < 5 && at(180.0) < 5 && at(270.0) < 5, "outside span");
    // Round cap reaches a little past the end of the span.
    let end = 130f32.to_radians();
    let r_out = (80.0 - 4.0) * r.layout().scale;
    let beyond = px(&img, [c[0] + r_out * (end + 0.02).cos(), c[1] + r_out * (end + 0.02).sin()])[0];
    assert!(beyond > 150, "round cap, got {beyond}");
}

#[test]
fn pill_border_fill_and_rotation() {
    let mut r = renderer(640, 480);
    let mut s = Scene::new();
    // Hollow pill: border only.
    s.pill([128.0, 100.0], [100.0, 30.0], 0.0, 15.0, [0.0; 4], 4.0, WHITE, 0.0, 0.0, Blend::Alpha);
    // Filled pill rotated by 90 degrees: tall instead of wide.
    s.pill([384.0, 192.0], [100.0, 30.0], std::f32::consts::FRAC_PI_2, 15.0, [1.0, 0.0, 0.0, 1.0], 0.0, WHITE, 0.0, 0.0, Blend::Alpha);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    let k = r.layout().scale;
    let c = r.playfield_to_screen([128.0, 100.0]);
    assert!(px(&img, [c[0], c[1] - 13.0 * k])[0] > 200, "top border lit");
    assert!(close(px(&img, c), [0, 0, 0, 255], 2), "hollow inside is background");
    let t = r.playfield_to_screen([384.0, 192.0]);
    assert!(px(&img, [t[0], t[1] + 40.0 * k])[0] > 200, "rotated pill is tall");
    assert!(close(px(&img, [t[0] + 40.0 * k, t[1]]), [0, 0, 0, 255], 2), "rotated pill is narrow");
}

#[test]
fn sprite_upload_and_tint() {
    let mut r = renderer(320, 240);
    // 4x4 picture: left half opaque, right half transparent. Colour is dropped (tint mask).
    let mut rgba = Vec::new();
    for _ in 0..4 {
        for x in 0..4 {
            rgba.extend_from_slice(&[10, 20, 30, if x < 2 { 255 } else { 0 }]);
        }
    }
    let id = r.add_sprite(&rgba, 4, 4, false).expect("sprite fits");
    assert_eq!(r.sprite_size(id), Some([4, 4]));
    let mut s = Scene::new();
    s.sprite(id, [0.0, 0.0, 4.0, 4.0], [256.0, 192.0], [80.0, 80.0], 0.0, [0.0, 1.0, 0.0, 1.0], Blend::Alpha);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    let c = r.playfield_to_screen([256.0, 192.0]);
    let k = r.layout().scale;
    let left = px(&img, [c[0] - 20.0 * k, c[1]]);
    let right = px(&img, [c[0] + 20.0 * k, c[1]]);
    assert!(close(left, [0, 255, 0, 255], 4), "opaque half takes the tint, got {left:?}");
    assert!(close(right, [0, 0, 0, 255], 2), "transparent half shows background, got {right:?}");
}

#[test]
fn slider_overlap_is_even_and_snaking_clips() {
    let mut r = renderer(640, 480);
    let l = r.layout();
    // A path that doubles back over itself: right, then back left on the same line, then down.
    let path = [[100.0, 190.0], [400.0, 190.0], [150.0, 190.0], [150.0, 300.0]];
    let mut s = Scene::new();
    s.slider_body(SliderId(1), &path, 30.0, rgb8(255, 100, 0), rgb8(130, 50, 0), 0.2, 0.5, 0.0, 1.0);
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
    s.slider_body_cached(SliderId(1), 30.0, rgb8(255, 100, 0), rgb8(130, 50, 0), 0.2, 1.0, 0.0, 0.2);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    let visible = px(&img, l.to_screen([150.0, 190.0]));
    let hidden = px(&img, l.to_screen([380.0, 190.0]));
    assert!(visible[0] > 100, "start of slider visible, got {visible:?}");
    assert!(close(hidden, [0, 0, 0, 255], 2), "end of slider hidden, got {hidden:?}");
}

/// Regression: wedge joins used to leave T-junction cracks, single unshaded pixels inside the body.
#[test]
fn slider_body_has_no_stray_pixels() {
    let mut r = renderer(1280, 960);
    let loop_path: Vec<[f32; 2]> = (0..=200)
        .map(|i| {
            let t = i as f32 / 200.0 * std::f32::consts::TAU * 1.15;
            [150.0 + 90.0 * t.sin(), 240.0 + 60.0 * (2.0 * t).sin() * 0.7 + 12.0 * t.cos()]
        })
        .collect();
    for (k, radius) in [27.0f32, 33.0, 12.0].into_iter().enumerate() {
        let mut s = Scene::new();
        s.slider_body(SliderId(50 + k as u64), &loop_path, radius, rgb8(255, 100, 0), rgb8(60, 60, 200), 0.2, 1.0, 0.0, 1.0);
        r.render(&s).unwrap();
        let img = r.read_pixels().unwrap();
        let mut holes = 0;
        for y in 2..img.height() - 2 {
            for x in 2..img.width() - 2 {
                let p = img.get_pixel(x, y).0;
                if p[..3] != [0, 0, 0] {
                    continue;
                }
                let around = [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|(dx, dy)| img.get_pixel((x as i32 + dx) as u32, (y as i32 + dy) as u32).0);
                if around.iter().all(|n| n[2] > 100) {
                    holes += 1;
                }
            }
        }
        assert_eq!(holes, 0, "radius {radius}: background pixels surrounded by slider body");
    }
}

#[test]
fn cached_unknown_slider_is_an_error() {
    let mut r = renderer(64, 64);
    let mut s = Scene::new();
    s.slider_body_cached(SliderId(99), 30.0, rgb8(1, 2, 3), rgb8(1, 2, 3), 0.2, 1.0, 0.0, 1.0);
    assert!(matches!(r.render(&s), Err(osu_render::RenderError::UnknownSlider(99))));
}

#[test]
fn text_and_rect_draw_where_asked() {
    let mut r = renderer(320, 200);
    let mut s = Scene::new();
    s.set_window_space(true);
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
    // 800x600: area width = min(640, 480*4/3 = 640) -> scale 1.25, playfield centred, then lazer's 8 osu! px
    // shift down (OsuPlayfieldAdjustmentContainer, AlignWithStoryboard): 8 * 1.25 = 10 px.
    assert!((l.scale - 1.25).abs() < 1e-5);
    let c = r.playfield_to_screen([256.0, 192.0]);
    assert!((c[0] - 400.0).abs() < 1e-3 && (c[1] - 310.0).abs() < 1e-3);
    let p = r.screen_to_playfield(r.playfield_to_screen([12.5, 77.0]));
    assert!((p[0] - 12.5).abs() < 1e-3 && (p[1] - 77.0).abs() < 1e-3);
}

fn wave(y: f32) -> Vec<[f32; 2]> {
    (0..40).map(|i| [40.0 + i as f32 * 8.0, y + 20.0 * (i as f32 * 0.3).sin()]).collect()
}

/// A seek or section loop back to sliders seen long ago must not tessellate or upload them again.
#[test]
fn seek_back_does_not_retessellate() {
    let mut r = renderer(640, 480);
    let slider_scene = |s: &mut Scene, cached: bool| {
        s.clear();
        for k in 0..12u64 {
            let (b, c) = (rgb8(255, 100, 0), rgb8(60, 20, 0));
            if cached {
                s.slider_body_cached(SliderId(k), 20.0, b, c, 0.2, 1.0, 0.0, 0.8);
            } else {
                s.slider_body(SliderId(k), &wave(40.0 + k as f32 * 25.0), 20.0, b, c, 0.2, 1.0, 0.0, 0.8);
            }
        }
    };
    let mut s = Scene::new();
    slider_scene(&mut s, false);
    r.render(&s).unwrap();
    assert_eq!(r.meshes_built(), 12);
    slider_scene(&mut s, true);
    let steady = r.render(&s).unwrap();
    let first = { r.render(&s).unwrap(); r.read_pixels().unwrap() };
    // Far longer than the old 1200-frame eviction age, with the sliders not drawn at all.
    s.clear();
    s.disc([100.0, 100.0], 10.0, WHITE, WHITE, Blend::Alpha);
    for i in 0..3000 {
        r.render(&s).unwrap();
        if i % 500 == 0 {
            r.wait_idle();
        }
    }
    // Seek back: the sliders are drawn again by id alone (as the app does after a gap of one frame it passes the
    // points, so draw once with points and once without; neither may build a mesh).
    slider_scene(&mut s, true);
    let back = r.render(&s).unwrap();
    assert_eq!(r.meshes_built(), 12, "meshes were tessellated again");
    assert_eq!(back.bytes_uploaded, steady.bytes_uploaded, "meshes were uploaded again");
    slider_scene(&mut s, false);
    r.render(&s).unwrap();
    assert_eq!(r.meshes_built(), 12, "meshes were tessellated again when given their points");
    let img = r.read_pixels().unwrap();
    assert_eq!(img.as_raw(), first.as_raw(), "picture changed after the gap");
}

/// Over its byte budget the arena drops the oldest meshes, keeps the last frame's, and what is left still draws right.
#[test]
fn over_budget_meshes_are_dropped_oldest_first_and_the_rest_draw_right() {
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], mesh_budget_mib: 0, ..Default::default() };
    let mut r = pollster::block_on(Renderer::new_offscreen(640, 480, cfg)).expect("gpu");
    let (b, c) = (rgb8(255, 100, 0), rgb8(60, 20, 0));
    let mut s = Scene::new();
    s.slider_body(SliderId(1), &wave(100.0), 20.0, b, c, 0.2, 1.0, 0.0, 1.0);
    r.render(&s).unwrap();
    s.clear();
    s.slider_body(SliderId(2), &wave(300.0), 20.0, b, c, 0.2, 1.0, 0.0, 1.0);
    r.render(&s).unwrap();
    // Frame 3: slider 2 was drawn in the previous frame and stays; slider 1, older, is dropped (zero budget) and
    // the buffers are compacted, which moves slider 2 to the start.
    s.clear();
    s.slider_body_cached(SliderId(2), 20.0, b, c, 0.2, 1.0, 0.0, 1.0);
    r.render(&s).unwrap();
    s.clear();
    s.slider_body_cached(SliderId(2), 20.0, b, c, 0.2, 1.0, 0.0, 1.0);
    s.slider_body_cached(SliderId(1), 20.0, b, c, 0.2, 1.0, 0.0, 1.0);
    assert!(matches!(r.render(&s), Err(osu_render::RenderError::UnknownSlider(1))));
    s.clear();
    s.slider_body_cached(SliderId(2), 20.0, b, c, 0.2, 1.0, 0.0, 1.0);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    let l = r.layout();
    let on = px(&img, l.to_screen([40.0 + 20.0 * 8.0, 300.0 + 20.0 * (6.0f32).sin()]));
    assert!(close(on, [60, 20, 0, 255], 3), "slider 2 must still draw after the buffers were compacted, got {on:?}");
}

/// With `OSU_RENDER_ADAPTER` set (for example `warp`) the offscreen renderer must really run on that adapter; the line
/// printed names the adapter every offscreen test in the run used. Without the variable it only prints the default one.
///
/// Run every pixel test on Microsoft's software DirectX 12 adapter:
/// `OSU_RENDER_ADAPTER=warp OSU_RENDER_BACKENDS=dx12 cargo test --profile fasttest -p osu-render --tests`
#[test]
fn offscreen_adapter_is_the_requested_one() {
    let r = renderer(16, 16);
    println!("offscreen adapter: {} ({:?})", r.adapter_name(), r.backend());
    if let Ok(want) = std::env::var("OSU_RENDER_ADAPTER") {
        let name = r.adapter_name().to_ascii_lowercase();
        if want.eq_ignore_ascii_case("warp") || want.eq_ignore_ascii_case("cpu") {
            assert!(name.contains("basic render") || name.contains("warp") || name.contains("llvmpipe"), "not a software adapter: {name}");
        } else {
            assert!(name.contains(&want.to_ascii_lowercase()), "{name} is not {want}");
        }
    }
}

/// A sprite drawn before the text that first grows the atlas in the same scene: its uv are made for the texture that is bound when
/// it is drawn, so it shows its own texels (the same pixels as when the atlas was already full).
#[test]
fn a_sprite_before_the_first_text_samples_its_own_texels() {
    let mut rgba = Vec::new();
    for y in 0..4 {
        for x in 0..4 {
            rgba.extend_from_slice(&[(x * 60) as u8, (y * 60) as u8, 200, 255]);
        }
    }
    let draw = |text_first: bool| {
        let mut r = renderer(320, 240);
        let id = r.add_sprite(&rgba, 4, 4, true).expect("sprite fits");
        let mut s = Scene::new();
        if text_first {
            s.text([10.0, 10.0], 20.0, [1.0; 4], Align::Left, "A");
        }
        s.sprite(id, [0.0, 0.0, 4.0, 4.0], [256.0, 192.0], [80.0, 80.0], 0.0, [1.0; 4], Blend::Alpha);
        if !text_first {
            s.text([10.0, 10.0], 20.0, [1.0; 4], Align::Left, "A");
        }
        r.render(&s).unwrap();
        let c = r.playfield_to_screen([256.0, 192.0]);
        (r.read_pixels().unwrap(), c)
    };
    // the text comes after the sprite (the atlas grows during this frame) and before it (grown by the time the sprite is made)
    let (late, c) = draw(false);
    let (early, _) = draw(true);
    for dx in [-30.0, -10.0, 10.0, 30.0] {
        for dy in [-30.0, 10.0, 30.0] {
            let p = [c[0] + dx, c[1] + dy];
            assert!(close(px(&late, p), px(&early, p), 1), "at {p:?}: {:?} vs {:?}", px(&late, p), px(&early, p));
        }
    }
}

#[test]
fn two_requests_in_a_row_give_two_copies() {
    let mut r = renderer(64, 64);
    let mut s = Scene::new();
    s.set_window_space(true);
    s.rect([0.0, 0.0], [64.0, 64.0], rgb8(0, 255, 0));
    // both asked for before a frame is drawn: each frame gives one
    assert!(r.request_capture());
    assert!(r.request_capture());
    r.render(&s).unwrap();
    assert!(r.take_capture().is_some(), "first copy");
    assert!(r.take_capture().is_none());
    r.render(&s).unwrap();
    assert!(r.take_capture().is_some(), "second copy");
    r.render(&s).unwrap();
    assert!(r.take_capture().is_none(), "no third");
    // a request on each of two frames in a row
    assert!(r.request_capture());
    r.render(&s).unwrap();
    assert!(r.request_capture());
    let a = r.take_capture();
    r.render(&s).unwrap();
    assert!(a.is_some() && r.take_capture().is_some());
}
