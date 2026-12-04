//! `Scene::rect` covers exactly the pixels it names.

use osu_render::{RenderConfig, Renderer, Scene};

#[test]
fn rect_covers_exactly_its_pixels() {
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    let mut r = pollster::block_on(Renderer::new_offscreen(64, 64, cfg)).expect("no usable GPU adapter");
    let mut s = Scene::new();
    s.set_window_space(true);
    // Pixels x 10..30, y 20..40.
    s.rect([10.0, 20.0], [20.0, 20.0], [1.0; 4]);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    let mut wrong = Vec::new();
    for y in 0..64u32 {
        for x in 0..64u32 {
            let inside = (10..30).contains(&x) && (20..40).contains(&y);
            let want = if inside { 255 } else { 0 };
            if img.get_pixel(x, y).0[0] != want {
                wrong.push((x, y));
            }
        }
    }
    let xs = (wrong.iter().map(|p| p.0).min(), wrong.iter().map(|p| p.0).max());
    let ys = (wrong.iter().map(|p| p.1).min(), wrong.iter().map(|p| p.1).max());
    assert!(wrong.is_empty(), "{} wrong pixels, x range {xs:?}, y range {ys:?}", wrong.len());
}
