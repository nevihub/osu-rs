//! The menu cursor's size and rotation against the oracle's `menu-cursor` target
//! (`tools/lazer-oracle/MainMenuCursorTarget.cs`): lazer's `MenuCursorContainer` alone (MenuCursorSize 1.5),
//! driven by `tools/lazer-oracle/scripts/main-menu-cursor.json` (move, press, a short move, a long move down,
//! a diagonal move, release). Golden `reference/golden/ui/menu-cursor/menu-cursor.json` (two fresh runs
//! identical apart from `wall_ms`/`host_time`).
//!
//! Ours is driven the same way through `LazerMenu` on a 4 ms manual clock; the cursor sprite's quad (size from
//! `MenuCursorSize * 0.15` times the press shrink, position at the pointer, rotation from the drag) is compared
//! corner by corner with the golden's main sprite (`Cursor/menu-cursor`) quad. The additive pink layer lazer
//! fades in on a press is not drawn by this client (one sprite); the row is size and rotation.
//!
//! Skips when the golden or `.assets/lazer` are missing.

use crate::common::root;
use osu_app::lazer_menu::LazerMenu;
use osu_lazer::main_menu::beat::BeatSource;
use osu_ui::MouseButton;
use serde_json::Value;

fn golden_quads() -> Option<Vec<(f64, [f32; 8])>> {
    let path = root().join("reference/golden/ui/menu-cursor/menu-cursor.json");
    let text = std::fs::read_to_string(path).ok()?;
    let gold: Value = serde_json::from_str(&text).ok()?;
    let mut out = Vec::new();
    for snap in gold["snapshots"].as_array()? {
        let t = snap["time"].as_f64()?;
        let sprite = snap["nodes"].as_array()?.iter().find(|n| {
            n["type"] == "Sprite" && n["texture"]["name"].as_str() == Some("Cursor/menu-cursor")
        })?;
        let q = sprite["quad"].as_array().expect("quad");
        let mut corners = [0.0_f32; 8];
        for (i, v) in q.iter().enumerate() {
            corners[i] = v.as_f64().expect("quad number") as f32;
        }
        out.push((t, corners));
    }
    Some(out)
}

fn run(times: &[f64]) -> Option<Vec<(f64, [f32; 8])>> {
    let assets = root().join(".assets/lazer");
    let fonts = osu_lazer::main_menu::events::try_load_fonts(&assets).ok()?;
    osu_app::settings::update_live(|s| {
        s.menu_cursor_size = 1.5;
        s.cursor_rotation = true;
    });
    let mut menu = LazerMenu::new(fonts, &assets, [1920.0, 1080.0]);
    menu.skip_intro();
    let mut out = Vec::new();
    let end = times.iter().cloned().fold(0.0, f64::max);
    let mut t = 0.0;
    while t <= end {
        match t as i64 {
            100 => menu.mouse_move(600.0, 400.0),
            1000 => menu.mouse_button(MouseButton::Left, true),
            1200 => menu.mouse_move(600.0, 500.0),
            1400 => menu.mouse_move(600.0, 720.0),
            1600 => menu.mouse_move(920.0, 720.0),
            2000 => menu.mouse_button(MouseButton::Left, false),
            _ => {}
        }
        menu.set_manual_clock(t);
        let _ = menu.frame(&BeatSource::default());
        if times.contains(&t) {
            let q = menu.menu_cursor_quad().unwrap_or_else(|| panic!("the cursor is shown at {t} ms"));
            out.push((t, [q.quad.tl[0], q.quad.tl[1], q.quad.tr[0], q.quad.tr[1], q.quad.br[0], q.quad.br[1], q.quad.bl[0], q.quad.bl[1]]));
        }
        t += 4.0;
    }
    Some(out)
}

/// The cursor quad (size, place and rotation) at every snapshot of the drag script.
#[test]
fn menu_cursor_size_and_rotation_match_the_oracle() {
    let Some(want) = golden_quads() else {
        skipped!("no golden reference/golden/ui/menu-cursor/menu-cursor.json");
        return;
    };
    // t=0 is before the first move: lazer's cursor sits at the origin, ours is hidden until the pointer arrives
    let want: Vec<(f64, [f32; 8])> = want.into_iter().filter(|(t, _)| *t > 0.0).collect();
    assert!(want.len() >= 8, "{} snapshots", want.len());
    let times: Vec<f64> = want.iter().map(|(t, _)| *t).collect();
    let Some(ours) = run(&times) else {
        skipped!(".assets/lazer has no fonts");
        return;
    };
    assert_eq!(ours.len(), want.len());
    let mut worst = 0.0_f32;
    for ((t, w), (_, o)) in want.iter().zip(&ours) {
        for i in 0..8 {
            worst = worst.max((o[i] - w[i]).abs());
            assert!((o[i] - w[i]).abs() <= 0.5, "cursor quad at {t} ms, corner coord {i}: ours {}, lazer {}", o[i], w[i]);
        }
    }
    eprintln!("menu cursor: {} snapshots, worst quad difference {worst:.3} px", want.len());
}
