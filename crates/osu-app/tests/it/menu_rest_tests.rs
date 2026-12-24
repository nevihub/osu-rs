//! What a play lets go of and the menus get back unchanged: the big logo's extra copies, the pictures waiting for their upload and
//! the main menu's background. The settings panel: `settings_rest_tests.rs`.
use super::tests::{fixture, menu_inputs, menu_on_song_select, play_ends, start_play};
use super::*;
use crate::app::PlayEnd;
use crate::menu_bg::{MenuBackground, MenuBgInputs};
use osu_lazer::main_menu::background::BackgroundSource;
use osu_ui::texture::TextureStore;
use std::path::Path;

fn offscreen() -> Renderer {
    pollster::block_on(Renderer::new_offscreen(320, 180, Default::default())).unwrap()
}

fn noise(w: u32, h: u32, seed: u32) -> image::RgbaImage {
    image::RgbaImage::from_fn(w, h, |x, y| {
        let v = (x * 31 + y * 17 + seed) * 2_654_435;
        image::Rgba([v as u8, (v >> 8) as u8, (v >> 16) as u8, 255 - (x % 7) as u8])
    })
}

fn waiting() -> (usize, usize) {
    osu_render::ui_registry_stats()
}

#[test]
fn a_picture_too_big_for_the_atlas_is_registered_once_for_every_store() {
    let dir = tempfile::tempdir().unwrap();
    noise(1024, 1024, 1).save(dir.path().join("Textures.Menu.logo.png")).unwrap();
    noise(32, 32, 2).save(dir.path().join("Textures.Icons.small.png")).unwrap();
    let get = |name| TextureStore::new(dir.path(), "resources", 2.0).get(name).unwrap();
    let (a, b) = (get("Menu/logo"), get("Menu/logo"));
    assert_eq!(a.image(), b.image());
    assert_eq!((b.width(), b.height(), b.scale_adjust(), b.name()), (1024, 1024, 2.0, "Menu/logo"));
    assert_ne!(get("Icons/small").image(), get("Icons/small").image(), "an atlas picture keeps a place per store");
    // the copy is uploaded and its pixels are gone: the next screen still gets it
    osu_render::release_ui_pixels_after_upload(true);
    offscreen().prewarm_ui_images(&[a.image()]);
    osu_render::release_ui_pixels_after_upload(false);
    assert_eq!(get("Menu/logo").image(), a.image());
}

#[test]
fn waiting_pictures_rest_and_come_back_with_the_same_pixels() {
    let dir = tempfile::tempdir().unwrap();
    let made: Vec<_> = (0..4).map(|i| noise(20 + i, 30, i)).collect();
    for (i, p) in made.iter().enumerate() { p.save(dir.path().join(format!("Textures.Icons.rest{i}.png"))).unwrap() }
    let load = || (0..4).map(|i| TextureStore::new(dir.path(), "resources", 2.0).get(&format!("Icons/rest{i}")).unwrap().image()).collect::<Vec<_>>();
    let ours = |f: &Path| f.starts_with(dir.path());
    let (one, two) = (load(), load());
    let full = waiting();
    let same = |img, i: usize| osu_render::ui_image_pixels(img).is_some_and(|(p, w, h)| p[..] == made[i].as_raw()[..] && (w, h) == made[i].dimensions());

    osu_render::rest_ui_images(ours);
    assert_eq!(waiting().0, full.0 - 8);
    osu_render::wake_ui_images();
    assert_eq!(waiting(), full);
    for i in 0..4 { assert!(same(one[i], i) && same(two[i], i)) }

    // drawn while resting: read there and then, uploaded, and not read again by the wake
    osu_render::rest_ui_images(ours);
    osu_render::release_ui_pixels_after_upload(true);
    let mut r = offscreen();
    r.prewarm_ui_images(&one[..1]);
    osu_render::release_ui_pixels_after_upload(false);
    assert!(r.ui_image_place(one[0]).is_some());
    osu_render::wake_ui_images();
    assert_eq!(waiting().0, full.0 - 1);
    assert!(same(two[0], 0));
}

fn picture(bg: &MenuBackground, host: &mut Renderer) -> Vec<u8> {
    let mut scene = Scene::new();
    bg.draw(&mut scene, 320.0, 180.0, 1.0, &Default::default());
    host.render(&scene).unwrap();
    host.read_pixels().unwrap().into_raw()
}

#[test]
fn the_menu_background_leaves_for_a_play_and_is_back_before_the_menu_draws() {
    let fx = fixture();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("menu-background.png");
    noise(320, 180, 9).save(&file).unwrap();
    let skin = MenuBgInputs { source: BackgroundSource::Skin, seasonal: 0, skin: Some(dir.path().to_string_lossy().into()), beatmap: None, intro_is_welcome: false };
    let (mut host, none) = (offscreen(), Path::new("no assets"));
    let mut bg = MenuBackground::new();
    bg.set_first_load_async(false);
    bg.pump(&mut host, &fx.lib, none, &skin, 0.0);
    let before = picture(&bg, &mut host);
    assert!(before.chunks(4).any(|p| p != &before[..4]), "the picture is drawn");
    let gpu = osu_render::gpu_memory().pictures;

    // straight back to the main menu; a second play before the picture is back; and back by way of song select
    for route in 0..3 {
        bg.rest(&mut host, &fx.lib, none);
        assert_eq!(osu_render::gpu_memory().pictures, gpu - 320 * 180 * 4);
        if route == 1 {
            bg.wake();
            bg.rest(&mut host, &fx.lib, none);
        }
        if route == 2 {
            bg.wake();
            let t = Instant::now();
            while osu_render::gpu_memory().pictures != gpu {
                assert!(t.elapsed() < Duration::from_secs(20));
                bg.pump_wake(&mut host, false);
            }
        }
        bg.pump(&mut host, &fx.lib, none, &skin, 16.0);
        assert_eq!(picture(&bg, &mut host), before, "route {route}");
        assert_eq!(osu_render::gpu_memory().pictures, gpu);
    }

    // the file went away meanwhile: the menu asks for a picture anew instead of staying black for good
    bg.rest(&mut host, &fx.lib, none);
    std::fs::remove_file(&file).unwrap();
    bg.pump(&mut host, &fx.lib, none, &skin, 16.0);
    assert!(bg.active_target().is_none());
}

#[test]
fn a_play_rests_the_menus_and_its_end_wakes_them_but_a_retry_does_not() {
    let fx = fixture();
    crate::settings::update_live(|s| s.presentation = crate::settings::Presentation::Lazer);
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    let resting = |m: &MenuApp| m.lazer.as_ref().unwrap().is_resting();
    menu.renderer = Some(offscreen());
    let launch = start_play(&mut menu, &fx, false);
    menu.rest_for_play();
    assert!(resting(&menu));
    assert!(matches!(play_ends(&mut menu, &fx, PlayEnd::Retry, &launch), Build::Loader(_)));
    menu.wake_search_index();
    assert!(resting(&menu), "a retry decodes nothing for the menus");
    let _ = menu.screens.play_failed("the attach failed");
    menu.wake_search_index();
    assert!(!resting(&menu));
    crate::scores::import_lazer(Vec::new());
}

#[test]
fn standalone_menu_gpu_texture_evicts_and_reloads_with_identical_pixels() {
    let dir = tempfile::tempdir().unwrap();
    noise(1024, 1024, 42).save(dir.path().join("Textures.Menu.evict-test.png")).unwrap();
    let tex = TextureStore::new(dir.path(), "resources", 1.0).get("Menu/evict-test").unwrap();
    let img = tex.image();
    let mut host = offscreen();
    let draw = |host: &mut Renderer| {
        let mut scene = Scene::new();
        let quad = osu_render::Corners { tl: [0.0, 0.0], tr: [320.0, 0.0], bl: [0.0, 180.0], br: [320.0, 180.0] };
        scene.ui_quad(&osu_render::UiQuad::new(osu_render::UiTexture::Image(img), quad, osu_render::Corners::splat([1.0; 4])));
        host.render(&scene).unwrap();
        host.read_pixels().unwrap().into_raw()
    };
    osu_render::release_ui_pixels_after_upload(true);
    let before = draw(&mut host);
    osu_render::release_ui_pixels_after_upload(false);
    let gpu_loaded = osu_render::gpu_memory().ui_pages;
    assert!(host.ui_image_place(img).is_some());

    let evicted = host.evict_standalone_ui_images(|p| p.starts_with(dir.path()));
    assert_eq!(evicted, 1);
    assert!(host.ui_image_place(img).is_none());
    assert!(osu_render::gpu_memory().ui_pages < gpu_loaded, "evicted standalone texture must free GPU memory");

    // Drawing before wake reloads on demand with identical pixels; waking afterwards also restores cleanly.
    let after_ondemand = draw(&mut host);
    assert_eq!(after_ondemand, before);
    assert_eq!(osu_render::gpu_memory().ui_pages, gpu_loaded);

    assert_eq!(host.evict_standalone_ui_images(|p| p.starts_with(dir.path())), 1);
    osu_render::wake_ui_images();
    assert_eq!(draw(&mut host), before);
    assert_eq!(osu_render::gpu_memory().ui_pages, gpu_loaded);
}
