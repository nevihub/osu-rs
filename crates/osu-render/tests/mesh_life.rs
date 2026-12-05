//! Slider meshes of a finished map are dropped when the next map is attached (not on a restart), and the pie shape.
//! Offscreen; needs a GPU.

use osu_render::{rgb8, tessellate_slider, Blend, RenderConfig, Renderer, Scene, SliderId};

fn renderer() -> Renderer {
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    pollster::block_on(Renderer::new_offscreen(640, 480, cfg)).expect("no usable GPU adapter: these tests need one")
}

fn path(k: f32) -> Vec<[f32; 2]> {
    (0..40).map(|i| [60.0 + i as f32 * 9.0, 100.0 + k * 40.0 + (i as f32 * 0.3).sin() * 40.0]).collect()
}

fn scene(base: u64, n: u64) -> Scene {
    let mut s = Scene::new();
    for i in 0..n {
        s.slider_body_cached(SliderId(base + i), 25.0, rgb8(255, 255, 255), rgb8(40, 80, 200), 0.15, 1.0, 0.0, 1.0);
    }
    s
}

fn add(r: &mut Renderer, base: u64, paths: &[Vec<[f32; 2]>]) -> usize {
    r.add_slider_meshes(paths.iter().enumerate().map(|(i, p)| (SliderId(base + i as u64), tessellate_slider(p))).collect::<Vec<_>>())
}

#[test]
fn a_second_map_frees_the_first_maps_meshes_and_a_restart_keeps_them() {
    let first: Vec<_> = (0..4).map(|k| path(k as f32)).collect();
    let second: Vec<_> = (0..2).map(|k| path(1.0 + k as f32)).collect();
    let mut r = renderer();
    r.reserve_slider_meshes(1 << 20, 1 << 20);
    assert_eq!(add(&mut r, 0, &first), 4);
    r.render(&scene(0, 4)).unwrap();
    let held = r.slider_meshes_held();
    assert_eq!(held.0, 4);
    // A restart or seek of the same map: nothing is cleared, nothing is tessellated again.
    let built = r.meshes_built();
    r.render(&scene(0, 4)).unwrap();
    assert_eq!(r.slider_meshes_held(), held);
    assert_eq!(r.meshes_built(), built);
    // Map two is attached: the first map's meshes go and the second's draw like on a fresh renderer.
    r.clear_slider_meshes();
    assert_eq!(r.slider_meshes_held(), (0, 0));
    assert_eq!(add(&mut r, 100, &second), 2);
    assert_eq!(r.slider_meshes_held().0, 2);
    r.render(&scene(100, 2)).unwrap();
    let got = r.read_pixels().unwrap();
    let mut fresh = renderer();
    add(&mut fresh, 100, &second);
    fresh.render(&scene(100, 2)).unwrap();
    assert_eq!(got.as_raw(), fresh.read_pixels().unwrap().as_raw());
}

#[test]
fn a_pie_covers_its_slice_once() {
    let mut r = renderer();
    let mut s = Scene::new();
    s.set_window_space(true);
    // Translucent white pie from 0 (+x) to 90 degrees (down on screen), centred on 45 degrees.
    s.pie([320.0, 240.0], 100.0, std::f32::consts::FRAC_PI_4, std::f32::consts::FRAC_PI_4, [1.0, 1.0, 1.0, 0.5], Blend::Alpha);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    let at = |x: u32, y: u32| img.get_pixel(x, y).0[0];
    let inside = at(380, 300);
    assert!((110..=145).contains(&inside), "{inside}");
    // Near the centre it is as bright as at the rim: one coverage, no overlapping strips.
    assert!((at(330, 245) as i32 - inside as i32).abs() <= 2, "{} vs {inside}", at(330, 245));
    assert_eq!(at(260, 240), 0, "outside the slice");
    assert_eq!(at(320, 150), 0, "outside the slice");
    assert_eq!(at(500, 240), 0, "beyond the radius");
}
