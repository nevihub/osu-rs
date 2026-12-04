//! The song select with saved local scores (the "Local Ranking" panel), at 1920 x 1080 and 1280 x 720, drawn offscreen.
//! `cargo run -p osu-menu --release --example local_scores -- <out folder>` writes the PNGs. Uses `.assets/fakelib`.

use osu_library::{DifficultyRef, Library, SetId};
use osu_menu::{Event, Menu, ScoreRow};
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
    let index = root.join("../../.assets/fakelib/index.json");
    let lib = Library::open(Some(&index), &std::env::temp_dir().join("osu-rs-local-scores-songs")).expect("library");
    let mut r = pollster::block_on(Renderer::new_offscreen(1920, 1080, RenderConfig::default())).expect("gpu");
    let mut menu = Menu::new(&lib);
    menu.draw_cursor = true;
    let thumbs: Vec<_> = (0..40).filter_map(|_| r.reserve_image(THUMB[0], THUMB[1]).map(|id| osu_menu::Img { id, size: [THUMB[0] as f32, THUMB[1] as f32] })).collect();
    let bgs: Vec<_> = (0..2).filter_map(|_| r.reserve_image(BG[0], BG[1]).map(|id| osu_menu::Img { id, size: [BG[0] as f32, BG[1] as f32] })).collect();
    menu.set_thumb_slots(thumbs);
    menu.set_background_slots(bgs);
    let wave = find(&lib, "Wave Island", "Easy");
    assert!(menu.select(wave));
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let day = 86_400_000;
    let row = |rank: &str, score: u64, combo: u32, acc: f64, mods: &str, ago_ms: i64| ScoreRow { rank: rank.into(), name: "Player".into(), score, combo, accuracy: acc, mods: mods.into(), date_ms: now - ago_ms };
    let rows = vec![
        row("XH", 1_000_000, 412, 1.0, "HDDT", 40_000),
        row("S", 968_412, 410, 0.9871, "", 3 * 3_600_000),
        row("SH", 951_300, 398, 0.9702, "HD", 2 * day),
        row("A", 902_117, 301, 0.9344, "", 12 * day),
        row("B", 811_020, 250, 0.8512, "EZ", 45 * day),
        row("C", 620_555, 120, 0.7410, "", 400 * day),
        row("D", 301_200, 60, 0.5522, "HR", 800 * day),
    ];
    menu.set_scores(wave, rows);
    let s = settle(&mut r, &mut menu, &lib, 1920, 1080, Some([1300.0, 240.0]));
    save(&mut r, &s, &[out.as_path()], "local-scores-1080p.png");
    let s = settle(&mut r, &mut menu, &lib, 1280, 720, Some([866.0, 160.0]));
    save(&mut r, &s, &[out.as_path()], "local-scores-720p.png");
    // Another difficulty has none: stable's "No records set!".
    assert!(menu.select(find(&lib, "LP", "Insane")));
    let s = settle(&mut r, &mut menu, &lib, 1920, 1080, Some([1300.0, 240.0]));
    save(&mut r, &s, &[out.as_path()], "local-scores-none.png");
}
