//! Pictures of the pause and results screens at 1920x1080 and 1280x720, for comparing with the stable screenshots
//! in `.assets/stable-ref` (local only). `cargo run -p osu-app --release --example screens_diff -- <out dir>`.
//! `HOVER=x,y` (1920x1080 design pixels) puts the pointer there (the performance graph tooltip).

use osu_app::screens::{self, PauseKind, ResultView, View};
use osu_app::ui_assets::UiAssets;
use osu_render::{Blend, RenderConfig, Renderer, Scene};
use std::path::PathBuf;

fn save(r: &mut Renderer, scene: &Scene, dir: &std::path::Path, name: &str) {
    r.render(scene).expect("render");
    r.read_pixels().expect("pixels").save(dir.join(name)).expect("save");
    println!("wrote {name}");
}

fn main() {
    let dir = PathBuf::from(std::env::args().nth(1).expect("an output folder"));
    std::fs::create_dir_all(&dir).unwrap();
    // SERIES=1 gives the results a hit-error series (the stable reference screenshot is a no-error watch).
    let series: Vec<osu_app::input::HitSample> = if std::env::var("SERIES").is_ok() {
        (0..120).map(|i| osu_app::input::HitSample { time_ms: i as f64 * 1000.0, error_ms: ((i * 37 % 23) as f64 - 11.0) * if i > 60 { 2.0 } else { 0.8 } }).collect()
    } else {
        Vec::new()
    };
    let (early_ms, late_ms) = osu_app::input::early_late(&series);
    let sm = osu_app::input::Summary {
        accuracy: 1.0,
        max_combo: 261,
        great: 120,
        ok: 0,
        meh: 0,
        miss: 0,
        tick_hit: 33,
        tick_miss: 0,
        tail_hit: 0,
        tail_miss: 0,
        max_basic: 0,
        mean_error_ms: Some(-2.4),
        unstable_rate: Some(83.7),
        total_score: 457_312,
        would_fail_ms: None,
        hit_errors: series.as_slice().into(),
        early_ms,
        late_ms,
        span_ms: (0.0, 120_000.0),
    };
    for (w, h) in [(1920u32, 1080u32), (1280, 720), (1920, 1200)] {
        let mut r = pollster::block_on(Renderer::new_offscreen(w, h, RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() })).expect("gpu");
        let ui = UiAssets::load(&mut r);
        let v = View::new(w as f32, h as f32);
        let mut scene = Scene::new();
        if let Ok(s) = std::env::var("HOVER") {
            let p: Vec<f32> = s.split(',').filter_map(|x| x.parse().ok()).collect();
            osu_app::hub::set_pointer([p[0] * v.s, p[1] * v.s]);
        }
        scene.set_window_space(true);
        scene.rect([0.0, 0.0], [w as f32, h as f32], [0.1, 0.1, 0.1, 1.0]);
        scene.disc([w as f32 * 0.5, h as f32 * 0.5], 60.0, [0.5, 0.5, 0.8, 1.0], [1.0, 1.0, 1.0, 1.0], Blend::Alpha);
        scene.set_window_space(false);
        screens::draw_pause(&mut scene, &ui, &v, PauseKind::Pause, None, None);
        save(&mut r, &scene, &dir, &format!("pause-{h}.png"));
        scene.clear();
        let rv = ResultView {
            title: "Ben Briggs - Wave Island [Easy]",
            creator: "Gero",
            played: "Played by osu! on 12/4/2026 9:07:20 AM.",
            summary: &sm,
            rank: "S",
            mods: vec![],
            life: &[],
            geki_katu: (33, 0),
            watched: false,
            since_open_ms: 5000.0,
            attempts: Some((3, Some(0.97))),
            background: None,
            new_best: false,
        };
        screens::draw_results(&mut scene, &ui, &v, &rv, false);
        save(&mut r, &scene, &dir, &format!("results-{h}.png"));
    }
}
