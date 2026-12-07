//! Pictures of the song select, pause, fail and results screens on the user's real library (local only).
//! `cargo run -p osu-app --release --example stable_look` writes `crates/osu-app/proof/stable-look/*.png`.

use osu_app::menu_images::{self, MenuImages};
use osu_app::ui_assets::UiAssets;
use osu_library::Library;
use osu_menu::{Event, Key, Menu};
use osu_render::{RenderConfig, Renderer, Scene};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn settle(r: &mut Renderer, menu: &mut Menu, _lib: &Library, images: &mut MenuImages, w: u32, h: u32, mouse: Option<[f32; 2]>) -> Scene {
    r.resize(w, h);
    let mut scene = Scene::new();
    if let Some([x, y]) = mouse {
        menu.handle(Event::MouseMove { x, y });
    }
    // Scroll settles and the pictures arrive from the worker threads.
    for i in 0..400 {
        menu.update(0.05);
        scene.clear();
        menu.build(&mut scene, w, h);
        images.pump(menu, r);
        if i > 40 && images.pending == 0 {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    for _ in 0..30 {
        menu.update(0.05);
    }
    scene.clear();
    menu.build(&mut scene, w, h);
    scene
}

fn save(r: &mut Renderer, scene: &Scene, dir: &Path, name: &str) {
    r.render(scene).expect("render");
    r.read_pixels().expect("pixels").save(dir.join(name)).expect("save");
    println!("wrote {name}");
}

/// The `nth` set with four or more difficulties and a picture; its difficulty number `diff` (from the easiest).
fn pick(lib: &Library, menu: &mut Menu, nth: usize, diff: usize) {
    let set = lib
        .sets()
        .iter()
        .enumerate()
        .filter(|(_, s)| s.difficulties.len() >= 4 && s.difficulties.iter().any(|d| !d.background_file.is_empty()))
        .nth(nth)
        .map(|(i, _)| i)
        .expect("a set");
    let mut order: Vec<usize> = (0..lib.sets()[set].difficulties.len()).collect();
    order.sort_by(|a, b| {
        let st = |i: usize| lib.sets()[set].difficulties[i].star_rating.unwrap_or(0.0);
        st(*a).total_cmp(&st(*b))
    });
    let d = osu_library::DifficultyRef { set: osu_library::SetId(set), index: order[diff.min(order.len() - 1)] };
    assert!(menu.select(d));
}

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let index = root.join("../../reference/library/index.json");
    if !index.exists() {
        println!("SKIPPED: {} is absent", index.display());
        return;
    }
    let dir = root.join("proof/stable-look");
    std::fs::create_dir_all(&dir).unwrap();
    let lib = std::sync::Arc::new(Library::open(Some(&index), &std::env::temp_dir().join("osu-rs-stable-look-songs")).expect("library"));
    let mut menu = Menu::new(&lib);
    let mut r = pollster::block_on(Renderer::new_offscreen(1920, 1080, RenderConfig::default())).expect("gpu");
    let ui = UiAssets::load(&mut r);
    if let Some(u) = ui.menu_ui() {
        menu.set_ui(u);
    }
    menu_images::reserve_slots(&mut r, &mut menu);
    let mut images = MenuImages::new(std::sync::Arc::clone(&lib));

    pick(&lib, &mut menu, 40, 0);
    let s = settle(&mut r, &mut menu, &lib, &mut images, 1920, 1080, Some([1300.0, 240.0]));
    save(&mut r, &s, &dir, "01-song-select.png");
    pick(&lib, &mut menu, 120, 1);
    let s = settle(&mut r, &mut menu, &lib, &mut images, 1920, 1080, Some([960.0, 540.0]));
    save(&mut r, &s, &dir, "02-song-select-b.png");
    for (w, h) in [(1280, 720), (2560, 1440)] {
        let s = settle(&mut r, &mut menu, &lib, &mut images, w, h, None);
        save(&mut r, &s, &dir, &format!("03-song-select-{h}p.png"));
    }
    menu.handle(Event::Key(Key::F(1)));
    for _ in 0..3 {
        menu.handle(Event::Key(Key::F(2)));
    }
    menu.handle(Event::Key(Key::F(5)));
    let s = settle(&mut r, &mut menu, &lib, &mut images, 1920, 1080, Some([700.0, 300.0]));
    save(&mut r, &s, &dir, "04-mods.png");

    // The play screens over a stand-in for the frozen play (a dark field).
    let mut scene = Scene::new();
    let v = osu_app::screens::View::new(1920.0, 1080.0);
    let field = |sc: &mut Scene| {
        sc.set_window_space(true);
        sc.rect([0.0, 0.0], [1920.0, 1080.0], [0.0, 0.0, 0.0, 1.0]);
        sc.disc([900.0, 500.0], 60.0, [0.5, 0.5, 0.8, 1.0], [1.0, 1.0, 1.0, 1.0], osu_render::Blend::Alpha);
        sc.set_window_space(false);
    };
    field(&mut scene);
    osu_app::screens::draw_pause(&mut scene, &ui, &v, osu_app::screens::PauseKind::Pause, Some(1), None);
    save(&mut r, &scene, &dir, "05-pause.png");
    scene.clear();
    field(&mut scene);
    osu_app::screens::draw_pause(&mut scene, &ui, &v, osu_app::screens::PauseKind::Fail, Some(0), Some("Failed at 41.3 s"));
    save(&mut r, &scene, &dir, "06-fail.png");
    let bg = lib.sets().iter().enumerate().find_map(|(i, set)| {
        let d = set.difficulties.first()?;
        if d.background_file.is_empty() {
            return None;
        }
        let bytes = lib.read_file(osu_library::SetId(i), &d.background_file).ok()?;
        let px = menu_images::prepare(&bytes, 1280, 720)?;
        r.add_image(&px, 1280, 720).map(|id| osu_menu::Img { id, size: [1280.0, 720.0] })
    });
    let sm = osu_app::input::Summary {
        accuracy: 0.9731,
        max_combo: 412,
        great: 391,
        ok: 14,
        meh: 2,
        miss: 1,
        tick_hit: 120,
        tick_miss: 3,
        tail_hit: 40,
        tail_miss: 2,
        spinner: Default::default(),
        max_basic: 0,
        mean_error_ms: Some(-2.4),
        unstable_rate: Some(83.7),
        total_score: 1_284_330,
        would_fail_ms: None,
        hit_errors: Vec::new().into(),
        hit_events: Vec::new().into(),
        early_ms: None,
        late_ms: None,
        span_ms: (0.0, 1.0),
    };
    for (name, rank, misses) in [("07-results.png", osu_app::screens::rank_of(sm.accuracy, sm.miss, false), 1), ("08-results-ss.png", "X", 0)] {
        let mut sm2 = sm.clone();
        if misses == 0 {
            sm2.accuracy = 1.0;
            sm2.miss = 0;
            sm2.tick_miss = 0;
            sm2.tail_miss = 0;
        }
        let rv = osu_app::screens::ResultView {
            title: "Artist - Song Title [Insane]",
            creator: "Mapper",
            played: "Played by osu-rs on 12/4/2026 9:07:20 AM.",
            summary: &sm2,
            rank,
            mods: vec!["hidden"],
            life: &[],
            geki_katu: (0, 0),
            watched: false,
            since_open_ms: 5000.0,
            attempts: Some((3, Some(0.97))),
            background: bg,
            new_best: false,
        };
        scene.clear();
        osu_app::screens::draw_results(&mut scene, &ui, &v, &rv, false);
        save(&mut r, &scene, &dir, name);
    }
}
