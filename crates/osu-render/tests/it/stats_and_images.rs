//! GPU timing, live present mode, and freeing pictures. Offscreen; needs a GPU adapter.

use osu_render::{Blend, PresentPreference, Renderer, Scene};
use crate::common::renderer_sized;

fn busy_scene() -> Scene {
    let mut s = Scene::new();
    for i in 0..400 {
        let x = (i % 20) as f32 * 25.0;
        let y = (i / 20) as f32 * 18.0;
        s.disc([x, y], 20.0, [1.0, 0.5, 0.2, 0.8], [0.2, 0.5, 1.0, 0.8], Blend::Alpha);
        s.ring([x, y], 20.0, 3.0, [1.0; 4], [1.0; 4], 0.0, Blend::Additive);
    }
    s
}

#[test]
fn gpu_time_arrives_a_frame_or_two_later_and_only_when_on() {
    let mut r = renderer_sized(1280, 720);
    let scene = busy_scene();
    // Off by default: no time.
    for _ in 0..5 {
        assert!(r.render(&scene).unwrap().gpu_time.is_none());
    }
    if !r.gpu_timing_supported() {
        eprintln!("adapter {} has no TIMESTAMP_QUERY: gpu_time stays None", r.adapter_name());
        assert!(!r.set_gpu_timing(true));
        assert!(r.render(&scene).unwrap().gpu_time.is_none());
        return;
    }
    assert!(r.set_gpu_timing(true));
    let mut first = None;
    let mut last = None;
    for i in 0..30 {
        let st = r.render(&scene).unwrap();
        if st.gpu_time.is_some() && first.is_none() {
            first = Some(i);
        }
        if st.gpu_time.is_some() {
            last = st.gpu_time;
        }
        // Let the GPU run ahead only a little, as a presenting frame loop would.
        if i % 2 == 1 {
            r.wait_idle();
        }
    }
    println!("first result on frame {first:?}, last gpu_time {last:?}");
    let t = last.expect("a timing result");
    assert!(first.unwrap() <= 4, "result took too long to arrive: frame {first:?}");
    assert!(t.as_nanos() > 0 && t.as_millis() < 500, "implausible gpu time {t:?}");
    assert!(!r.set_gpu_timing(false));
    assert!(r.render(&scene).unwrap().gpu_time.is_none());
}

#[test]
fn present_mode_is_none_offscreen() {
    let mut r = renderer_sized(64, 64);
    assert_eq!(r.set_present_mode(PresentPreference::Vsync), None);
    assert_eq!(r.present_mode(), None);
}

fn solid(w: u32, h: u32) -> Vec<u8> {
    (0..w * h).flat_map(|_| [200u8, 100, 50, 255]).collect()
}

#[test]
fn freeing_pictures_gives_pages_back() {
    let mut r = renderer_sized(128, 128);
    assert_eq!(r.image_memory().bytes, 0);
    // 24 pictures of 1000 x 1000 do not fit on one 4096 page (16 per page), so two pages are made.
    let ids: Vec<_> = (0..24).map(|_| r.add_image(&solid(1000, 1000), 1000, 1000).expect("fits")).collect();
    let m = r.image_memory();
    println!("after adding: {m:?}");
    assert_eq!((m.pages, m.images), (6, 24));
    // a page's limit is 2048, so each holds 4 pictures (2 x 2) in a 2048 x 2048 texture
    assert_eq!(m.bytes, 6 * 2048 * 2048 * 4);
    let page_bytes = 2048 * 2048 * 4;

    // Freeing some does not drop a page that still holds pictures; the freed ones stop working.
    assert!(r.remove_image(ids[0]));
    assert!(!r.remove_image(ids[0]), "freed twice");
    assert_eq!(r.sprite_size(ids[0]), None);
    assert_eq!(r.image_memory().images, 23);

    // Freeing every picture of the second page (4) drops that page: memory goes down by one page.
    for &id in &ids[4..8] {
        assert!(r.remove_image(id));
    }
    let m = r.image_memory();
    println!("after freeing page 2: {m:?}");
    assert_eq!(m.pages, 5);
    assert_eq!(m.bytes, 5 * page_bytes);

    for &id in &ids[1..4] {
        assert!(r.remove_image(id));
    }
    for &id in &ids[8..] {
        assert!(r.remove_image(id));
    }
    let m = r.image_memory();
    println!("after freeing all: {m:?}");
    assert_eq!((m.pages, m.bytes, m.images), (0, 0, 0));

    // A freed picture draws nothing, and new pictures work again (a page is made anew).
    let mut s = Scene::new();
    s.set_window_space(true);
    s.image(ids[0], [20.0, 20.0], [10.0, 10.0], 0.0, [1.0; 4], Blend::Alpha);
    r.render(&s).unwrap();
    let new = r.add_image(&solid(10, 10), 10, 10).unwrap();
    let mut s = Scene::new();
    s.set_window_space(true);
    s.image(new, [20.0, 20.0], [10.0, 10.0], 0.0, [1.0; 4], Blend::Alpha);
    r.render(&s).unwrap();
    let img = r.read_pixels().unwrap();
    assert_eq!(img.get_pixel(20, 20).0, [200, 100, 50, 255]);
    assert_eq!(r.image_memory().pages, 1);
}

#[test]
fn registered_pictures_free_and_upload_again() {
    let mut r = renderer_sized(64, 64);
    let lazy = osu_render::register_image(solid(8, 8), 8, 8).unwrap();
    let draw = |r: &mut Renderer| {
        let mut s = Scene::new();
        s.set_window_space(true);
        s.lazy_image(lazy, [20.0, 20.0], [8.0, 8.0], [1.0; 4]);
        r.render(&s).unwrap();
        r.read_pixels().unwrap().get_pixel(20, 20).0
    };
    assert_eq!(draw(&mut r), [200, 100, 50, 255]);
    assert_eq!(r.image_memory().pages, 1);
    r.remove_lazy_image(lazy);
    assert_eq!(r.image_memory().pages, 0);
    // Pixels are still registered: drawing uploads them again.
    assert_eq!(draw(&mut r), [200, 100, 50, 255]);
    assert_eq!(r.image_memory().pages, 1);
    // Drop the pixels as well: nothing is drawn and nothing is uploaded.
    r.remove_lazy_image(lazy);
    osu_render::unregister_image(lazy);
    assert_eq!(draw(&mut r), [0, 0, 0, 255]);
    assert_eq!(r.image_memory().pages, 0);
}
