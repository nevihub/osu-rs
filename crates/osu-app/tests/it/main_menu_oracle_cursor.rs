//! The menu cursor's size and rotation against the oracle's `menu-cursor` target
//! (`tools/lazer-oracle/MainMenuCursorTarget.cs`): lazer's `MenuCursorContainer` alone, driven by
//! `tools/lazer-oracle/scripts/main-menu-cursor.json` (move, press, a short move, a long move down,
//! a diagonal move, release). Goldens in `reference/golden/ui/menu-cursor/` (each from two fresh
//! oracle runs, identical apart from `wall_ms`/`host_time`):
//! - `menu-cursor.json`: `MenuCursorSize 1.5`, `CursorRotation on` (the defaults the target sets).
//! - `rotation-off.json`: `ORACLE_CURSOR_ROTATION=off` (size 1.5 with rotation off; its sprite quads
//!   differ from the on golden's exactly at the drag snapshots 1552/1800/2100 ms).
//! - `size-05.json`: `ORACLE_MENU_CURSOR_SIZE=0.5` (rotation on).
//!
//! Ours is driven the same way through `LazerMenu` on a 4 ms manual clock; the cursor sprite's quad (size from
//! `MenuCursorSize * 0.15` times the press shrink, position at the pointer, rotation from the drag) is compared
//! corner by corner with each golden's main sprite (`Cursor/menu-cursor`) quad. The additive pink layer lazer
//! fades in on a press is not drawn by this client (one sprite); the rows are size and rotation.
//!
//! Skips when the golden or `.assets/lazer` are missing.

use crate::common::root;
use osu_app::lazer_menu::LazerMenu;
use osu_lazer::main_menu::beat::BeatSource;
use osu_ui::MouseButton;
use serde_json::Value;

fn golden_quads(file: &str) -> Option<Vec<(f64, [f32; 8])>> {
    let path = root().join("reference/golden/ui/menu-cursor").join(file);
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

fn run(menu_cursor_size: f32, cursor_rotation: bool, times: &[f64]) -> Option<Vec<(f64, [f32; 8])>> {
    let assets = root().join(".assets/lazer");
    let fonts = osu_lazer::main_menu::events::try_load_fonts(&assets).ok()?;
    osu_app::settings::update_live(|s| {
        s.menu_cursor_size = menu_cursor_size;
        s.cursor_rotation = cursor_rotation;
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

/// The cursor quad (size, place and rotation) at every snapshot of the drag script, against `file` (in
/// `reference/golden/ui/menu-cursor/`), ours driven with the given settings.
/// Row "Setting: Menu cursor size" (the 1.5 and 0.5 goldens) and row "Setting: Rotate cursor when dragging"
/// (the on golden against `rotation-off.json`).
fn check(file: &str, menu_cursor_size: f32, cursor_rotation: bool) {
    let Some(want) = golden_quads(file) else {
        skipped!("no golden reference/golden/ui/menu-cursor/{file}");
        return;
    };
    // t=0 is before the first move: lazer's cursor sits at the origin, ours is hidden until the pointer arrives
    let want: Vec<(f64, [f32; 8])> = want.into_iter().filter(|(t, _)| *t > 0.0).collect();
    assert!(want.len() >= 8, "{} snapshots", want.len());
    let times: Vec<f64> = want.iter().map(|(t, _)| *t).collect();
    let Some(ours) = run(menu_cursor_size, cursor_rotation, &times) else {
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
    eprintln!("menu cursor {file}: {} snapshots, worst quad difference {worst:.3} px", want.len());
}

#[test]
fn menu_cursor_size_and_rotation_match_the_oracle() {
    check("menu-cursor.json", 1.5, true);
}

/// Row "Setting: Rotate cursor when dragging": with the setting off, lazer's cursor does not turn during the
/// drag (golden `rotation-off.json`); ours must not turn either.
#[test]
fn cursor_does_not_rotate_when_dragging_with_the_setting_off() {
    check("rotation-off.json", 1.5, false);
}

/// Row "Setting: Menu cursor size": at 0.5 (the slider's low end) the cursor sprite is a third of the 1.5
/// golden's size (golden `size-05.json`).
#[test]
fn menu_cursor_size_05_matches_the_oracle() {
    check("size-05.json", 0.5, true);
}

/// Planted fault, kept as a test: a cursor that rotates with the setting off fails the rotation-off golden.
#[test]
#[should_panic(expected = "cursor quad")]
fn a_cursor_rotating_with_the_setting_off_fails_the_off_compare() {
    check("rotation-off.json", 1.5, true);
}

/// Planted fault, kept as a test: a cursor that ignores the size setting (still 1.5) fails the 0.5 golden.
#[test]
#[should_panic(expected = "cursor quad")]
fn a_cursor_ignoring_its_size_setting_fails_the_05_compare() {
    check("size-05.json", 1.5, true);
}
