//! Pictures of the song select and the mods screen at 1920 x 1080 (and 1280 x 720), for comparing with osu! stable's own
//! screenshots. Uses a small made-up library (`.assets/fakelib/index.json`, made by `.assets/fakelib/gen.py`) whose set
//! names match the ones in the stable screenshots, and the stable default skin art in `.assets/stable-skin`.
//! `cargo run -p osu-menu --release --example stable_1to1 -- <out folder>` writes the PNGs.

use osu_library::{DifficultyRef, Library, SetId};
use osu_menu::{Event, GroupMode, Key, Menu};
use osu_render::{RenderConfig, Renderer, Scene};
use std::path::{Path, PathBuf};

const THUMB: [u32; 2] = [192, 144];
const BG: [u32; 2] = [1280, 720];

fn pump(menu: &mut Menu, lib: &Library, r: &mut Renderer) {
    for _ in 0..4 {
        for want in menu.take_image_wants() {
            match lib.read_file(want.set, &want.file) {
                Ok(bytes) => {
                    let [w, h] = [want.slot.size[0] as u32, want.slot.size[1] as u32];
                    let px = image::load_from_memory(&bytes).map(|i| i.resize_to_fill(w, h, image::imageops::FilterType::Triangle).to_rgba8().into_raw()).ok();
                    match px {
                        Some(px) => {
                            if menu.accept_image(want.key, want.ticket) {
                                r.update_image(want.slot.id, &px, w, h);
                            }
                        }
                        None => menu.image_failed(want.key, want.ticket),
                    }
                }
                Err(_) => menu.image_failed(want.key, want.ticket),
            }
        }
    }
}

fn settle(r: &mut Renderer, menu: &mut Menu, lib: &Library, w: u32, h: u32, mouse: Option<[f32; 2]>) -> Scene {
    r.resize(w, h);
    let mut scene = Scene::new();
    if let Some([x, y]) = mouse {
        menu.handle(Event::MouseMove { x, y });
    }
    for _ in 0..80 {
        menu.update(0.05);
        scene.clear();
        menu.build(&mut scene, w, h);
        pump(menu, lib, r);
    }
    scene.clear();
    menu.build(&mut scene, w, h);
    scene
}

fn save(r: &mut Renderer, scene: &Scene, dirs: &[&Path], name: &str) {
    r.render(scene).expect("render");
    let img = r.read_pixels().expect("pixels");
    for d in dirs {
        img.save(d.join(name)).expect("save");
    }
    println!("wrote {name}");
}

fn find(lib: &Library, title: &str, diff: &str) -> DifficultyRef {
    for (i, s) in lib.sets().iter().enumerate() {
        if s.title == title
            && let Some(k) = s.difficulties.iter().position(|d| d.name == diff)
        {
            return DifficultyRef { set: SetId(i), index: k };
        }
    }
    panic!("{title} [{diff}] not in the library");
}

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).expect("output folder"));
    std::fs::create_dir_all(&out).unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let proof = root.join("proof/stable-1to1");
    std::fs::create_dir_all(&proof).unwrap();
    let index = root.join("../../.assets/fakelib/index.json");
    let lib = Library::open(Some(&index), &std::env::temp_dir().join("osu-rs-1to1-songs")).expect("library");
    let dirs: [&Path; 2] = [&out, &proof];
    let mut r = pollster::block_on(Renderer::new_offscreen(1920, 1080, RenderConfig::default())).expect("gpu");
    let mut menu = Menu::new(&lib);
    menu.draw_cursor = true;
    let thumbs: Vec<_> = (0..40).filter_map(|_| r.reserve_image(THUMB[0], THUMB[1]).map(|id| osu_menu::Img { id, size: [THUMB[0] as f32, THUMB[1] as f32] })).collect();
    let bgs: Vec<_> = (0..2).filter_map(|_| r.reserve_image(BG[0], BG[1]).map(|id| osu_menu::Img { id, size: [BG[0] as f32, BG[1] as f32] })).collect();
    menu.set_thumb_slots(thumbs);
    menu.set_background_slots(bgs);

    let wave = find(&lib, "Wave Island", "Easy");
    assert!(menu.select(wave));
    let s = settle(&mut r, &mut menu, &lib, 1920, 1080, Some([1300.0, 240.0]));
    save(&mut r, &s, &dirs, "03-song-select.png");
    // Frame cost while the list scrolls: update + build, 600 frames at 1080p (scene reused as the app does).
    {
        let mut scene = Scene::new();
        let t0 = std::time::Instant::now();
        let mut shapes = 0;
        for i in 0..600 {
            if i % 20 == 0 {
                menu.handle(Event::Wheel(if (i / 20) % 2 == 0 { -3.0 } else { 3.0 }));
            }
            menu.update(1.0 / 144.0);
            scene.clear();
            menu.build(&mut scene, 1920, 1080);
            shapes = scene.len();
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0 / 600.0;
        println!("menu frame (update+build, scrolling, 1920x1080): {ms:.3} ms, {shapes} shapes in the last frame");
        let _ = settle(&mut r, &mut menu, &lib, 1920, 1080, Some([1300.0, 240.0]));
    }
    let s = settle(&mut r, &mut menu, &lib, 1280, 720, Some([866.0, 160.0]));
    save(&mut r, &s, &dirs, "03-song-select-720p.png");
    // 16:10 (laptops such as 1920 x 1200): stable has no reference here; checked by eye for overlap and gaps.
    let s = settle(&mut r, &mut menu, &lib, 1920, 1200, Some([1300.0, 260.0]));
    save(&mut r, &s, &dirs, "03-song-select-1610.png");

    assert!(menu.select(find(&lib, "LP", "Insane")));
    let s = settle(&mut r, &mut menu, &lib, 1920, 1080, Some([10.0, 10.0]));
    save(&mut r, &s, &dirs, "02b-song-select.png");

    assert!(menu.select(wave));
    menu.handle(Event::Click { x: 1500.0, y: 50.0 });
    let s = settle(&mut r, &mut menu, &lib, 1920, 1080, Some([1500.0, 100.0]));
    save(&mut r, &s, &dirs, "06-group-dropdown.png");
    menu.handle(Event::Key(osu_menu::Key::Escape));
    menu.handle(Event::Click { x: 1900.0, y: 600.0 });
    menu.handle(Event::Click { x: 700.0, y: 1040.0 });
    let s = settle(&mut r, &mut menu, &lib, 1920, 1080, Some([720.0, 1000.0]));
    save(&mut r, &s, &dirs, "07-beatmap-options.png");
    menu.handle(Event::Click { x: 1900.0, y: 600.0 });

    // Group headers (the look is a guess: stable has no screenshot here).
    assert!(menu.select(wave));
    menu.set_group(GroupMode::Artist);
    let s = settle(&mut r, &mut menu, &lib, 1920, 1080, Some([1300.0, 240.0]));
    save(&mut r, &s, &dirs, "08-group-artist.png");
    menu.handle(Event::Key(Key::Up));
    menu.handle(Event::Key(Key::Up));
    let s = settle(&mut r, &mut menu, &lib, 1920, 1080, Some([10.0, 10.0]));
    save(&mut r, &s, &dirs, "09-group-cursor-on-header.png");
    menu.handle(Event::Key(Key::Enter));
    let s = settle(&mut r, &mut menu, &lib, 1920, 1080, Some([10.0, 10.0]));
    save(&mut r, &s, &dirs, "10-group-header-toggled.png");
    menu.set_group(GroupMode::Difficulty);
    let s = settle(&mut r, &mut menu, &lib, 1920, 1080, Some([10.0, 10.0]));
    save(&mut r, &s, &dirs, "11-group-difficulty.png");
    menu.set_group(GroupMode::None);

    menu.set_overlay(true);
    let s = settle(&mut r, &mut menu, &lib, 1920, 1080, Some([1300.0, 240.0]));
    save(&mut r, &s, &dirs, "04-mods.png");
    let s = settle(&mut r, &mut menu, &lib, 1920, 1080, Some([985.0, 580.0]));
    save(&mut r, &s, &dirs, "05-mods-auto.png");
    let s = settle(&mut r, &mut menu, &lib, 1280, 720, Some([660.0, 390.0]));
    save(&mut r, &s, &dirs, "04-mods-720p.png");
    // Other aspect ratios: song select and mods (no stable reference; the rule is height scale + edge anchoring).
    menu.set_overlay(false);
    for (w, h) in [(1920u32, 1200u32), (1280, 800), (2560, 1600), (1024, 768), (2560, 1080)] {
        let mouse = Some([w as f32 * 0.68, h as f32 * 0.22]);
        let s = settle(&mut r, &mut menu, &lib, w, h, mouse);
        save(&mut r, &s, &[out.as_path()], &format!("aspect-{w}x{h}-select.png"));
        menu.set_overlay(true);
        let s = settle(&mut r, &mut menu, &lib, w, h, mouse);
        save(&mut r, &s, &[out.as_path()], &format!("aspect-{w}x{h}-mods.png"));
        menu.set_overlay(false);
    }
}
