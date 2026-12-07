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
