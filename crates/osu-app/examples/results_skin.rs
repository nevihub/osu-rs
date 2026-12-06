//! Pictures of the results screen with a skin's own `ranking-panel`, to put next to stable's 1080p screenshots (local only).
//! `OSU_RS_UI_SKIN="C:/Games/osu!/Skins/Aristia(Edit)+trail" cargo run -p osu-app --release --example results_skin -- <out dir> <background.jpg>`
//! writes `results-d.png` (a failed-looking play, like stable's `results-top.jpg`) and `results-s.png` (a perfect one,
//! like the recording at 1.6 s after opening). `HOVER=x,y` puts the pointer there.

use osu_app::input::Summary;
use osu_app::screens::{self, ResultView, View};
use osu_app::ui_assets::UiAssets;
use osu_menu::Img;
use osu_render::{RenderConfig, Renderer, Scene};
use std::path::PathBuf;

fn summary(great: u32, ok: u32, meh: u32, miss: u32, combo: u32, accuracy: f64, score: u64) -> Summary {
    Summary {
        accuracy,
        max_combo: combo,
        great,
        ok,
        meh,
        miss,
        tick_hit: 0,
        tick_miss: 0,
        tail_hit: 0,
        tail_miss: 0,
        max_basic: 0,
        mean_error_ms: Some(-6.75),
        unstable_rate: Some(323.21),
        total_score: score,
        would_fail_ms: None,
        hit_errors: Vec::new().into(),
        early_ms: Some(-6.75),
        late_ms: Some(56.21),
        span_ms: (0.0, 1000.0),
    }
}

fn main() {
    let dir = PathBuf::from(std::env::args().nth(1).expect("an output folder"));
    let bg_path = std::env::args().nth(2).expect("a background picture");
    std::fs::create_dir_all(&dir).unwrap();
    let (w, h) = (1920u32, 1080u32);
    let mut r = pollster::block_on(Renderer::new_offscreen(w, h, RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() })).expect("gpu");
    let ui = UiAssets::load(&mut r);
    println!("skin results art: {}, glyphs {}, back frames {}", ui.skin_results, ui.glyphs.len(), ui.back_frames.len());
    let bg = image::open(&bg_path).expect("background").to_rgba8();
    let id = r.add_image(bg.as_raw(), bg.width(), bg.height()).expect("upload");
    let background = Some(Img { id, size: [bg.width() as f32, bg.height() as f32] });
    let v = View::new(w as f32, h as f32);
    if let Ok(s) = std::env::var("HOVER") {
        let p: Vec<f32> = s.split(',').filter_map(|x| x.parse().ok()).collect();
        osu_app::hub::set_pointer([p[0] * v.s, p[1] * v.s]);
    }
    // A play that drops to no health at once and stays there, with a bump.
    let low: Vec<f32> = (0..200)
        .map(|i| match i {
            0..=4 => 1.0 - i as f32 * 0.2,
            5..=19 => 0.04,
            20..=24 => 0.04 + (i - 19) as f32 * 0.03,
            25..=26 => 0.2,
            27..=40 => 0.05,
            41..=44 => 0.05 + (i - 40) as f32 * 0.2,
            45..=47 => 0.8,
            48..=60 => 0.05,
            _ => 0.04,
        })
        .collect();
    let full = vec![1.0f32; 200];
    let d = summary(15, 10, 2, 107, 9, 0.1393, 8496);
    let s = summary(134, 0, 0, 0, 192, 1.0, 707_262);
    let mut scene = Scene::new();
    for (name, sm, rank, mods, life, gk, open) in [
        ("results-d.png", &d, "D", vec!["doubletime", "hidden", "nofail"], &low, (4, 4), 6000.0),
        ("results-s.png", &s, "S", vec!["autoplay"], &full, (43, 0), 1600.0),
    ] {
        let rv = ResultView {
            title: "Turbo - PADORU / PADORU [AF's Extreme]",
            creator: "DeRandom Otaku",
            played: if name.contains("-d") { "Played by  on 12/4/2026 10:27:44 PM." } else { "Played by osu! on 12/4/2026 10:35:43 PM." },
            summary: sm,
            rank,
            mods,
            life,
            geki_katu: gk,
            watched: name.contains("-s"),
            since_open_ms: open,
            attempts: None,
            background,
            new_best: false,
        };
        scene.clear();
        screens::draw_results(&mut scene, &ui, &v, &rv, false);
        r.render(&scene).expect("render");
        r.read_pixels().expect("pixels").save(dir.join(name)).expect("save");
        println!("wrote {name}");
    }
}
