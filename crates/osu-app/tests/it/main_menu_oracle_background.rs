//! The main menu background's dim against the oracle's `main-menu-bg` target
//! (`tools/lazer-oracle/MainMenuBackgroundTarget.cs`): lazer's `MainMenu` in its screen stack, dumped from the
//! stack so the `BackgroundScreenDefault` behind it is in the tree. Script
//! `tools/lazer-oracle/scripts/main-menu-background.json`: click the logo (TopLevel: `FadeColour(Gray(0.8), 500,
//! OutSine)`), Escape back (Initial: back to white), click again. Golden
//! `reference/golden/ui/main-menu-bg/main-menu-bg.json` (two fresh oracle runs identical apart from
//! `wall_ms`/`host_time`).
//!
//! Ours is driven the same way through `LazerMenu` (the script's times, on a 4 ms manual clock): the grey level
//! of the picture (`background_level`) at each snapshot against the background screen's colour in the golden.
//! The golden also shows the menu picture unblurred (no `BufferedContainer` under `BackgroundScreenDefault`);
//! the shared `Background` blur sigma itself is proven by `the_background_matches_lazers_blurred_background`.
//!
//! Skips when the golden or `.assets/lazer` are missing.

use crate::common::root;
use osu_app::lazer_menu::LazerMenu;
use osu_lazer::main_menu::beat::BeatSource;
use osu_ui::{Key, MouseButton};
use serde_json::Value;

fn golden_levels() -> Option<Vec<(f64, f32)>> {
    let path = root().join("reference/golden/ui/main-menu-bg/main-menu-bg.json");
    let text = std::fs::read_to_string(path).ok()?;
    let gold: Value = serde_json::from_str(&text).ok()?;
    let mut out = Vec::new();
    for snap in gold["snapshots"].as_array()? {
        let t = snap["time"].as_f64()?;
        let nodes = snap["nodes"].as_array()?;
        let bg = nodes.iter().find(|n| n["type"] == "BackgroundScreenDefault")?;
        // no blur on the menu picture: nothing buffered under the background screen
        let base = format!("{}.", bg["path"].as_str()?);
        assert!(
            !nodes.iter().any(|n| n["path"].as_str().is_some_and(|p| p.starts_with(&base)) && (n["type"] == "BufferedContainer" || n.get("buffered").is_some())),
            "the menu background is blurred at {t} ms"
        );
        let grey = bg["colour"].as_array().map_or(1.0, |c| c[0].as_f64().unwrap_or(1.0) as f32);
        out.push((t, grey));
    }
    Some(out)
}

/// Drives `LazerMenu` through the background script and records the picture's grey level at `times`.
fn run(times: &[f64]) -> Option<Vec<(f64, f32)>> {
    let assets = root().join(".assets/lazer");
    let fonts = osu_lazer::main_menu::events::try_load_fonts(&assets).ok()?;
    let mut menu = LazerMenu::new(fonts, &assets, [1920.0, 1080.0]);
    menu.skip_intro();
    let mut out = Vec::new();
    let end = times.iter().cloned().fold(0.0, f64::max);
    let mut t = 0.0;
    while t <= end {
        match t as i64 {
            1000 | 4600 => menu.mouse_move(960.0, 540.0),
            1400 | 5000 => {
                menu.mouse_button(MouseButton::Left, true);
                menu.mouse_button(MouseButton::Left, false);
            }
            3300 => {
                menu.key(Key::ESCAPE, true);
                menu.key(Key::ESCAPE, false);
            }
            _ => {}
        }
        menu.set_manual_clock(t);
        let _ = menu.frame(&BeatSource::default());
        if times.contains(&t) {
            out.push((t, menu.background_level()));
        }
        t += 4.0;
    }
    Some(out)
}

#[test]
fn main_menu_background_dim_matches_the_oracle() {
    let Some(want) = golden_levels() else {
        skipped!("no golden reference/golden/ui/main-menu-bg/main-menu-bg.json");
        return;
    };
    assert!(want.len() >= 10, "{} snapshots", want.len());
    let times: Vec<f64> = want.iter().map(|(t, _)| *t).collect();
    let Some(ours) = run(&times) else {
        skipped!(".assets/lazer has no fonts");
        return;
    };
    assert_eq!(ours.len(), want.len());
    let mut worst = 0.0_f32;
    for ((t, grey), (_, have)) in want.iter().zip(&ours) {
        worst = worst.max((have - grey).abs());
        assert!((have - grey).abs() < 1e-4, "background level at {t} ms: ours {have}, lazer {grey}");
    }
    eprintln!("main menu background: {} snapshots, worst difference {worst:e}", want.len());
}
