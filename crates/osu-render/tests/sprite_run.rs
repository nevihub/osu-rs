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
