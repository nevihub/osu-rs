//! Slider meshes made ahead of time, the split acquire / render_to API and the clear colour. Offscreen; needs a GPU.

use osu_render::{rgb8, tessellate_slider, RenderConfig, Renderer, Scene, SliderId};

fn renderer() -> Renderer {
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    pollster::block_on(Renderer::new_offscreen(640, 480, cfg)).expect("no usable GPU adapter: these tests need one")
}

fn path(k: f32) -> Vec<[f32; 2]> {
    (0..40).map(|i| [60.0 + i as f32 * 9.0, 100.0 + k * 40.0 + (i as f32 * 0.3).sin() * 40.0]).collect()
}

fn scene(paths: &[Vec<[f32; 2]>], with_points: bool) -> Scene {
    let mut s = Scene::new();
    for (i, p) in paths.iter().enumerate() {
        let (border, body) = (rgb8(255, 255, 255), rgb8(40, 80, 200));
        if with_points {
            s.slider_body(SliderId(i as u64), p, 25.0, border, body, 0.15, 1.0, 0.0, 1.0);
        } else {
            s.slider_body_cached(SliderId(i as u64), 25.0, border, body, 0.15, 1.0, 0.0, 1.0);
        }
    }
    s
}

#[test]
fn prewarmed_sliders_draw_the_same_without_tessellating_in_the_frame() {
    let paths: Vec<_> = (0..5).map(|k| path(k as f32)).collect();
    let mut cold = renderer();
    cold.render(&scene(&paths, true)).unwrap();
    let want = cold.read_pixels().unwrap();

    let mut warm = renderer();
    let n = warm.prewarm_sliders(paths.iter().enumerate().map(|(i, p)| (SliderId(i as u64), p.as_slice())));
    assert_eq!(n, 5);
    assert_eq!(warm.meshes_built(), 5);
    // Already held: nothing built again.
    assert_eq!(warm.prewarm_sliders([(SliderId(0), paths[0].as_slice())]), 0);
    // The ids are drawn by id alone: the points are not needed any more.
    let st = warm.render(&scene(&paths, false)).unwrap();
    assert_eq!(warm.meshes_built(), 5);
    assert_eq!(st.bytes_uploaded, 5 * std::mem::size_of::<[f32; 26]>() as u64, "only the slider instances are uploaded in the frame");
    assert_eq!(warm.read_pixels().unwrap().as_raw(), want.as_raw());
}

#[test]
fn meshes_tessellated_elsewhere_can_be_added() {
    let paths: Vec<_> = (0..3).map(|k| path(k as f32)).collect();
    let mut cold = renderer();
    cold.render(&scene(&paths, true)).unwrap();
    let want = cold.read_pixels().unwrap();

    let meshes: Vec<_> = std::thread::scope(|sc| {
        let handles: Vec<_> = paths.iter().enumerate().map(|(i, p)| sc.spawn(move || (SliderId(i as u64), tessellate_slider(p)))).collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut r = renderer();
    assert_eq!(r.add_slider_meshes(meshes), 3);
    r.render(&scene(&paths, false)).unwrap();
    assert_eq!(r.read_pixels().unwrap().as_raw(), want.as_raw());
}

#[test]
fn acquire_then_render_to_is_render() {
    let paths = vec![path(0.0)];
    let mut a = renderer();
    a.render(&scene(&paths, true)).unwrap();
    let want = a.read_pixels().unwrap();
    let mut b = renderer();
    let frame = b.acquire().unwrap();
    assert!(frame.is_drawable());
    b.render_to(frame, &scene(&paths, true)).unwrap();
    assert_eq!(b.read_pixels().unwrap().as_raw(), want.as_raw());
}

#[test]
fn the_clear_colour_can_change() {
    let mut r = renderer();
    r.set_clear_color([0.0, 1.0, 0.0, 1.0]);
    r.render(&Scene::new()).unwrap();
    let img = r.read_pixels().unwrap();
    assert_eq!(img.get_pixel(10, 10).0, [0, 255, 0, 255]);
}
