//! A sprite run draws the same picture as a `ui_quad` call for each of its quads.

use osu_render::{Blend, RenderConfig, Renderer, Scene, SpriteGeom, SpritePart, UiSpriteRun, UiTexture};

fn parts() -> Vec<SpritePart> {
    (0..300)
        .map(|k| {
            let f = k as f32;
            SpritePart { position: [20.0 + f * 0.9, 30.0 + (f * 0.37).sin() * 20.0], scale: [1.0 + f * 0.004, 1.5 - f * 0.002], fade: (f / 300.0).powf(1.7) }
        })
        .collect()
}

fn geom(blend: Blend) -> SpriteGeom {
    SpriteGeom {
        texture: UiTexture::White,
        matrix: [[1.2, 0.05, 0.0], [-0.04, 1.2, 0.0], [10.5, 7.25, 1.0]],
        size: [14.0, 14.0],
        origin: [0.5, 0.5],
        cursor_scale: [0.9, 0.9],
        colours: [[1.0, 0.4, 0.2, 0.8], [0.9, 0.9, 0.1, 1.0], [0.1, 0.4, 1.0, 0.7], [0.3, 1.0, 0.5, 1.0]],
        blend,
        sin: 0.0,
        cos: 1.0,
    }
}

#[test]
fn a_run_is_the_quads_it_stands_for() {
    let cfg = RenderConfig { background: [0.1, 0.1, 0.2, 1.0], ..Default::default() };
    let mut r = pollster::block_on(Renderer::new_offscreen(400, 120, cfg)).expect("no usable GPU adapter");
    r.render(&Scene::new()).unwrap();
    let empty = r.read_pixels().unwrap();
    for blend in [Blend::Alpha, Blend::Additive] {
        let run = UiSpriteRun { geom: geom(blend), parts: parts() };
        let mut quads = Scene::new();
        for q in run.quads() {
            quads.ui_quad(&q);
        }
        r.render(&quads).unwrap();
        let want = r.read_pixels().unwrap();
        let mut runs = Scene::new();
        runs.ui_sprite_run(&run);
        r.render(&runs).unwrap();
        let got = r.read_pixels().unwrap();
        assert!(want.as_raw() != empty.as_raw(), "{blend:?}: the quads draw something");
        assert!(want.as_raw() == got.as_raw(), "{blend:?}: the run draws other pixels than its quads");
    }
}

/// `TrailDrawNode.rotateAround`: a quarter turn turns each part's corners about its own position.
#[test]
fn a_rotated_run_turns_each_part_about_its_position() {
    let mut g = geom(Blend::Alpha);
    g.matrix = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    g.size = [10.0, 10.0];
    g.cursor_scale = [1.0, 1.0];
    let p = SpritePart { position: [100.0, 50.0], scale: [1.0, 1.0], fade: 1.0 };
    let still = g.corners(&p);
    assert_eq!(still[0], [95.0, 55.0]);
    g.sin = 1.0;
    g.cos = 0.0;
    let turned = g.corners(&p);
    // (dx, dy) about the part -> (-dy, dx): the bottom left (-5, 5) goes to (-5, -5)
    assert_eq!(turned[0], [95.0, 45.0]);
    assert_eq!(turned[2], [105.0, 55.0]);
}

/// Compact GPU SpriteRun path (>= 16 uniform-colour parts) matches individual UiQuads across the 15/16/17 threshold,
/// rotated trails, fractional scale, textured atlas slots and both Alpha and Additive blending.
#[test]
fn compact_sprite_run_matches_quads_across_threshold_rotation_and_texture() {
    let cfg = RenderConfig { background: [0.1, 0.1, 0.2, 1.0], ..Default::default() };
    let mut r = pollster::block_on(Renderer::new_offscreen(256, 128, cfg)).expect("no usable GPU adapter");
    let mut rgba = vec![0u8; 32 * 32 * 4];
    for y in 0..32u32 {
        for x in 0..32u32 {
            let i = ((y * 32 + x) * 4) as usize;
            let dx = x as f32 - 15.5;
            let dy = y as f32 - 15.5;
            let a = (1.0 - (dx * dx + dy * dy).sqrt() / 16.0).clamp(0.0, 1.0);
            rgba[i] = 255;
            rgba[i + 1] = (x * 8) as u8;
            rgba[i + 2] = (y * 8) as u8;
            rgba[i + 3] = (a * 255.0).round() as u8;
        }
    }
    let img = osu_render::register_ui_image(rgba, 32, 32).expect("ui image");
    let angle = 0.63f32;
    for blend in [Blend::Alpha, Blend::Additive] {
        for count in [15usize, 16, 17] {
            let run = UiSpriteRun {
                geom: SpriteGeom {
                    texture: UiTexture::Image(img),
                    matrix: [[1.15, 0.0, 0.0], [0.0, 1.15, 0.0], [8.25, 4.75, 1.0]],
                    size: [22.0, 18.0],
                    origin: [0.5, 0.5],
                    cursor_scale: [0.85, 0.9],
                    colours: [[0.9, 0.6, 0.4, 0.75]; 4],
                    blend,
                    sin: angle.sin(),
                    cos: angle.cos(),
                },
                parts: (0..count)
                    .map(|k| {
                        let f = k as f32;
                        SpritePart { position: [20.0 + f * 10.5, 40.0 + (f * 0.5).sin() * 14.0], scale: [0.9 + f * 0.03, 1.1 - f * 0.02], fade: (f + 1.0) / (count as f32 + 1.0) }
                    })
                    .collect(),
            };
            let mut quads = Scene::new();
            for q in run.quads() {
                quads.ui_quad(&q);
            }
            r.render(&quads).unwrap();
            let want = r.read_pixels().unwrap();
            let mut runs = Scene::new();
            runs.ui_sprite_run(&run);
            r.render(&runs).unwrap();
            let got = r.read_pixels().unwrap();
            let max_diff = want.as_raw().iter().zip(got.as_raw()).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
            assert!(max_diff <= 1, "{blend:?} count={count}: max pixel diff {max_diff} > 1");
        }
    }
}

/// Premultiplied Mixture+Additive unification keeps RGB accurate even after a Blend::None quad writes alpha < 1.
#[test]
fn blend_none_under_mixture_and_additive_matches_rgb() {
    let cfg = RenderConfig { background: [0.2, 0.3, 0.4, 1.0], ..Default::default() };
    let mut r = pollster::block_on(Renderer::new_offscreen(64, 64, cfg)).expect("no usable GPU adapter");
    let mut sc = Scene::new();
    let corners = osu_render::Corners { tl: [8.0, 8.0], tr: [56.0, 8.0], bl: [8.0, 56.0], br: [56.0, 56.0] };
    let mut none_q = osu_render::UiQuad::new(UiTexture::White, corners, osu_render::Corners::splat([0.4, 0.2, 0.6, 0.5]));
    none_q.blend = Blend::None;
    sc.ui_quad(&none_q);
    let mut mix_q = osu_render::UiQuad::new(UiTexture::White, corners, osu_render::Corners::splat([0.8, 0.4, 0.2, 0.5]));
    mix_q.blend = Blend::Alpha;
    sc.ui_quad(&mix_q);
    let mut add_q = osu_render::UiQuad::new(UiTexture::White, corners, osu_render::Corners::splat([0.2, 0.4, 0.2, 0.5]));
    add_q.blend = Blend::Additive;
    sc.ui_quad(&add_q);
    r.render(&sc).unwrap();
    let px = r.read_pixels().unwrap();
    let p = px.get_pixel(32, 32).0;
    // Expected RGB: after None=(0.4,0.2,0.6), after Mix(0.5)=(0.6,0.3,0.4), after Add(0.5)=(0.7,0.5,0.5)
    for (got, want) in [p[0], p[1], p[2]].into_iter().zip([179u8, 128, 128]) {
        assert!(got.abs_diff(want) <= 2, "pixel {:?} vs expected RGB [179, 128, 128]", p);
    }
}
