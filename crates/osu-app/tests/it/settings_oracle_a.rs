//! The first half of the Settings overlay rows against lazer's own config managers (oracle `settings-a`, golden
//! `reference/golden/settings-a/settings-a.json`, two fresh runs byte-identical): each row's control type, default and
//! range or options in osu-rs's settings model (`osu_lazer::settings::model` specs and the dedicated bindables the app
//! builds), the app defaults where they differ on purpose, and the panel captions our panel actually draws.
//!
//! Kept differences (each pinned here, not hidden): the frame limiter's options and default (osu-rs: Unlimited / fps
//! caps / VSync, default 1000 fps — docs/DECISIONS.md; lazer: refresh-rate multiples, default 2x), and the screen-mode
//! default (osu-rs Fullscreen, lazer Windowed — docs/LAZER-PORT.md). Song-select blur is off like lazer's. Rows osu-rs has no feature for (the gameplay blur slider)
//! have the spec only; Show FPS, hardware acceleration and resolution are in `settings_oracle_fps`. The Windows-key and
//! confine-cursor rows are drawn and wired (their app defaults are pinned below; the behaviour is unit-tested in
//! `osu_app::input_modes`). Cursor sensitivity is compared against the recorded mouse handler trajectories. Skips when the
//! golden or the fonts are missing.

use crate::common::root;
use osu_app::settings::{DisplayMode, FrameLimit, Settings};
use osu_lazer::settings::model::{CHOICES, FLAGS, NUMS};
use std::collections::HashMap;

fn golden() -> Option<HashMap<String, serde_json::Value>> {
    let path = root().join("reference/golden/settings-a/settings-a.json");
    let text = std::fs::read_to_string(&path).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).expect("golden json");
    let mut by_id = HashMap::new();
    for s in v["settings"].as_array().expect("settings") {
        by_id.insert(s["id"].as_str().expect("id").to_string(), s.clone());
    }
    assert_eq!(by_id.len(), 22, "the golden holds every first-half control");
    Some(by_id)
}

fn fnum(v: &serde_json::Value, key: &str) -> f64 {
    v[key].as_f64().unwrap_or_else(|| panic!("{key} is a number"))
}

fn cursor_golden() -> Option<serde_json::Value> {
    let path = root().join("reference/golden/settings-a/settings-a.json");
    let text = std::fs::read_to_string(&path).ok()?;
    let fixture: serde_json::Value = serde_json::from_str(&text).expect("golden json");
    Some(fixture.get("cursor_sensitivity").expect("recapture the settings-a cursor traces").clone())
}

fn vec2(v: &serde_json::Value, prefix: &str) -> [f32; 2] {
    [fnum(v, &format!("{prefix}_x")) as f32, fnum(v, &format!("{prefix}_y")) as f32]
}

#[test]
fn relative_cursor_trajectories_match_lazer() {
    use osu_app::input_modes::{scaled_delta, SensitivityCursor};
    let Some(golden) = cursor_golden() else {
        skipped!("no golden reference/golden/settings-a/settings-a.json");
        return;
    };
    let trajectories = golden["trajectories"].as_array().expect("relative trajectories");
    assert_eq!(trajectories.len(), 3);
    for (trajectory, sensitivity) in trajectories.iter().zip([1.0, 1.01, 2.0]) {
        assert_eq!(fnum(trajectory, "sensitivity"), sensitivity);
        let mut cursor = SensitivityCursor::default();
        for step in trajectory["steps"].as_array().expect("trajectory steps") {
            let want = vec2(step, "pos");
            let got = if step["kind"] == "absolute" {
                cursor.apply(vec2(step, "input"), None, sensitivity, true, None, false)
            } else {
                assert_eq!(step["kind"], "relative");
                let raw_delta = vec2(step, "raw_delta");
                assert_eq!(scaled_delta(raw_delta, sensitivity, true), vec2(step, "input_delta"));
                // Deliberately use a different OS position to catch a fallback to the hidden pointer.
                cursor.apply([150.0, 200.0], Some(raw_delta), sensitivity, true, None, false)
            };
            assert_eq!(got, want, "{} step {}", trajectory["name"], step["step"]);
        }
    }
    let mut cursor = SensitivityCursor::default();
    for step in golden["pen_absolute"]["steps"].as_array().expect("pen steps") {
        assert_eq!(step["kind"], "pen_absolute");
        let got = cursor.apply(vec2(step, "input"), None, 2.0, true, Some([800.0, 600.0]), false);
        assert_eq!(got, vec2(step, "pos"), "absolute pen step {}", step["step"]);
    }
}

#[test]
fn unconfined_cursor_handoff_matches_lazer() {
    use osu_app::input_modes::{relative_lock_wanted, SensitivityCursor};
    let Some(golden) = cursor_golden() else {
        skipped!("no golden reference/golden/settings-a/settings-a.json");
        return;
    };
    let reference = &golden["window_exit_reentry"];
    assert_eq!(reference["exercised"], true);
    let steps = reference["steps"].as_array().expect("windowed handler steps");
    let step = |name: &str| steps.iter().find(|step| step["action"] == name)
        .unwrap_or_else(|| panic!("no cursor step {name}"));
    let bounds = Some([fnum(reference, "width") as f32, fnum(reference, "height") as f32]);
    let mut cursor = SensitivityCursor::default();
    let is_locked = |c: &SensitivityCursor| relative_lock_wanted(true, true, true, c.exited_window(), c.last_was_relative());
    let absolute = |cursor: &mut SensitivityCursor, name: &str, active| {
        let event = step(name);
        let os = vec2(&event["inputs"][0], "input");
        assert_eq!(cursor.apply(os, None, fnum(event, "sensitivity"), active, bounds, false), vec2(event, "pos"), "{name}");
    };
    let relative = |cursor: &mut SensitivityCursor, name: &str, os, expect_locked| {
        let event = step(name);
        let pos = cursor.apply(os, Some(vec2(event, "raw_delta")), fnum(event, "sensitivity"), true, bounds, false);
        assert_eq!(pos, vec2(event, "pos"), "{name}");
        assert_eq!(is_locked(cursor), expect_locked, "{name}");
        pos
    };

    absolute(&mut cursor, "mouse_move_absolute_inside", true);
    relative(&mut cursor, "mouse_move_relative_scaled", [405.0, 290.0], true);
    let handoff = relative(&mut cursor, "mouse_move_relative_outside", [605.0, 290.0], false);
    let exit = step("feedback_exit_outside_unconfined");
    assert_eq!(exit["window_relative_mouse_mode"], false);
    assert_eq!(handoff, vec2(&exit["host_cursor_warps_since_previous_step"][0], "warp"));

    absolute(&mut cursor, "mouse_move_absolute_outside_unscaled", true);
    absolute(&mut cursor, "mouse_move_absolute_reseed_inside", true);
    relative(&mut cursor, "next_scaled_relative_after_reentry", [405.0, 290.0], true);

    absolute(&mut cursor, "mouse_move_absolute_while_relative_off", false);
    assert!(!is_locked(&cursor));
    let enabled = step("set_use_relative_mode_true_live");
    assert_eq!(enabled["window_relative_mouse_mode"], true);
    cursor.apply(vec2(enabled, "pos"), None, fnum(enabled, "sensitivity"), true, bounds, false);
    relative(&mut cursor, "scaled_relative_after_use_relative_true", [201.0, 202.0], true);
}

/// A float bindable's numbers widened to double (lazer's `FormSliderBar<float>` precision 0.01 reads back as the f32 value).
fn widened(ours: f64, golden_kind: &str) -> f64 {
    if golden_kind == "float" { ours as f32 as f64 } else { ours }
}

fn check_flag(by_id: &HashMap<String, serde_json::Value>, id: &str) {
    let g = &by_id[id];
    assert_eq!(g["control"], "checkbox", "{id} control");
    let spec = FLAGS.iter().find(|f| f.key == id).unwrap_or_else(|| panic!("no flag spec {id}"));
    assert_eq!(g["default"].as_bool(), Some(spec.default), "{id} default");
}

fn check_num(by_id: &HashMap<String, serde_json::Value>, id: &str) {
    let g = &by_id[id];
    assert_eq!(g["control"], "slider", "{id} control");
    let spec = NUMS.iter().find(|n| n.key == id).unwrap_or_else(|| panic!("no num spec {id}"));
    let kind = g["number_kind"].as_str().unwrap();
    assert_eq!(kind == "float", spec.single, "{id} float or double");
    for (key, ours) in [("default", spec.default), ("min", spec.min), ("max", spec.max), ("precision", spec.precision)] {
        let want = fnum(g, key);
        let got = widened(ours, kind);
        assert!((got - want).abs() <= 1e-12 * want.abs().max(1.0), "{id} {key}: ours {got}, lazer {want}");
    }
}

fn check_choice(by_id: &HashMap<String, serde_json::Value>, id: &str) {
    let g = &by_id[id];
    assert_eq!(g["control"], "dropdown", "{id} control");
    let spec = CHOICES.iter().find(|c| c.key == id).unwrap_or_else(|| panic!("no choice spec {id}"));
    let options: Vec<&str> = g["options"].as_array().expect("options").iter().map(|o| o["text"].as_str().expect("option text")).collect();
    assert_eq!(options, spec.items, "{id} options");
    let def_value = g["default"].as_str().expect("default option");
    let def_text = g["options"].as_array().unwrap().iter().find(|o| o["value"] == def_value).expect("default is an option")["text"].as_str().unwrap();
    assert_eq!(def_text, spec.items[spec.default], "{id} default option");
}

/// PROVEN: control type, default, range and options of every first-half row in the settings model match lazer's config
/// managers (the oracle's `settings-a` golden). The frame limiter is the kept difference: both controls are compared on
/// caption and kind here, and their shared VSync/Unlimited meanings in `kept_defaults_are_the_documented_ones`.
#[test]
fn settings_controls_match_the_oracle() {
    let Some(by_id) = golden() else {
        skipped!("no golden reference/golden/settings-a/settings-a.json");
        return;
    };
    for id in ["show_fps", "beatmap_skins", "beatmap_colours", "beatmap_hitsounds", "song_select_blur", "win_key", "mouse_disable_wheel", "cursor_rotation", "mod_search_active", "hw_video"] {
        check_flag(&by_id, id);
    }
    for id in ["blur", "sensitivity", "menu_cursor_size"] {
        check_num(&by_id, id);
    }
    for id in ["background_source", "confine_mouse", "hotkey_style"] {
        check_choice(&by_id, id);
    }

    // the dedicated bindables the model builds (lazer's MouseHandler and the mouse subsection's two check boxes)
    let frames: Vec<String> = FrameLimit::CHOICES.iter().map(|f| f.label()).collect();
    let frame_refs: Vec<&str> = frames.iter().map(String::as_str).collect();
    let keys = (
        osu_lazer::settings::model::KeyChoice { scan: 0x2c, label: "Z".into() },
        osu_lazer::settings::model::KeyChoice { scan: 0x2d, label: "X".into() },
    );
    let m = osu_lazer::settings::model::SettingsModel::new(&frame_refs, &["Argon"], keys);
    let g = &by_id["raw_input"];
    assert_eq!(g["control"], "checkbox", "raw_input control");
    assert_eq!(g["default"].as_bool(), Some(m.raw_input.default_value()), "raw_input default");
    let g = &by_id["disable_buttons"];
    assert_eq!(g["control"], "checkbox", "disable_buttons control");
    assert_eq!(g["default"].as_bool(), Some(m.disable_buttons.default_value()), "disable_buttons default");
    // screen mode: options equal, model default Windowed (the app's own default is the kept difference below)
    let g = &by_id["window_mode"];
    assert_eq!(g["control"], "dropdown", "window_mode control");
    let options: Vec<&str> = g["options"].as_array().unwrap().iter().map(|o| o["text"].as_str().unwrap()).collect();
    assert_eq!(options, m.window_mode.items(), "window_mode options");
    assert!(m.window_mode.is_default() && m.window_mode.get() == 0, "window_mode model default is its first option");
    let def_text = g["options"].as_array().unwrap().iter().find(|o| o["value"] == g["default"]).expect("default is an option")["text"].as_str().unwrap();
    assert_eq!(def_text, m.window_mode.items()[m.window_mode.get()], "window_mode default option text");
    // frame limiter: same kind and caption; the option lists are the kept difference, pinned below
    let g = &by_id["frame_limit"];
    assert_eq!(g["control"], "dropdown", "frame_limit control");
    assert_eq!(g["caption"], "Frame limiter", "frame_limit caption");
    let lazer_texts: Vec<&str> = g["options"].as_array().unwrap().iter().map(|o| o["text"].as_str().unwrap()).collect();
    assert!(lazer_texts.contains(&"VSync") && lazer_texts.iter().any(|t| t.to_lowercase().contains("unlimited")), "lazer frame limiter offers VSync and unlimited: {lazer_texts:?}");
    let ours = m.frame_limit.items();
    assert!(ours.iter().any(|t| t == "VSync") && ours.iter().any(|t| t.to_lowercase().contains("unlimited")), "osu-rs frame limiter offers VSync and unlimited: {ours:?}");
    // resolution: lazer's windowed and fullscreen sizes are in the golden (osu-rs's rows: `settings_oracle_fps`)
    for id in ["resolution_windowed", "resolution_fullscreen"] {
        let g = &by_id[id];
        assert_eq!(g["control"], "size", "{id} control");
        assert_eq!(g["caption"], "Resolution", "{id} caption");
        assert_eq!(g["default"].as_array().unwrap().len(), 2, "{id} default is a size");
    }
}

/// PROVEN: the app defaults that follow lazer match the golden, and the three kept differences are exactly the documented
/// ones (frame limiter 1000 fps, screen mode Fullscreen).
#[test]
fn kept_defaults_are_the_documented_ones() {
    let Some(by_id) = golden() else {
        skipped!("no golden reference/golden/settings-a/settings-a.json");
        return;
    };
    let s = Settings::default();
    let flag = |id: &str, ours: bool| assert_eq!(by_id[id]["default"].as_bool(), Some(ours), "{id} app default");
    flag("beatmap_skins", s.beatmap_skins);
    flag("beatmap_colours", s.beatmap_colours);
    // `None` follows lazer's saved choice, whose own default is the golden's
    flag("beatmap_hitsounds", s.beatmap_hitsounds.unwrap_or(true));
    flag("mouse_disable_wheel", s.mouse_disable_wheel);
    flag("raw_input", s.raw_input);
    flag("disable_buttons", s.disable_mouse_buttons);
    flag("cursor_rotation", s.cursor_rotation);
    flag("mod_search_active", s.mod_search_active);
    flag("win_key", s.disable_win_key);
    assert!((s.sensitivity - fnum(&by_id["sensitivity"], "default")).abs() < 1e-9, "cursor sensitivity app default");
    let confine_text = by_id["confine_mouse"]["options"][s.confine_mouse as usize]["text"].as_str().unwrap();
    let confine_default = by_id["confine_mouse"]["options"].as_array().unwrap().iter().find(|o| o["value"] == by_id["confine_mouse"]["default"]).expect("default is an option")["text"].as_str().unwrap();
    assert_eq!(confine_text, confine_default, "confine mouse app default is lazer's default option");
    assert!((s.menu_cursor_size as f64 - fnum(&by_id["menu_cursor_size"], "default")).abs() < 1e-9, "menu cursor size app default");
    let bg = by_id["background_source"]["options"][s.background_source as usize]["text"].as_str().unwrap();
    assert_eq!(bg, by_id["background_source"]["options"][0]["text"].as_str().unwrap(), "background source app default is lazer's default option");

    // kept: frame limiter (docs/DECISIONS.md: osu-rs's own 1000 fps, not lazer's 2x refresh rate)
    assert_eq!(by_id["frame_limit"]["default"], "Limit2x", "lazer frame limiter default");
    assert_eq!(s.frame_limit, FrameLimit::Fps(1000), "osu-rs frame limiter default is the kept 1000 fps");
    // kept: screen mode (docs/LAZER-PORT.md: new installs start Fullscreen, lazer Windowed)
    assert_eq!(by_id["window_mode"]["default"], "Windowed", "lazer screen mode default");
    assert_eq!(s.display, DisplayMode::Fullscreen, "osu-rs screen mode default is the kept Fullscreen");
    assert_eq!(DisplayMode::CHOICES.iter().map(|d| d.label()).collect::<Vec<_>>(), vec!["Windowed", "Borderless", "Fullscreen"], "screen mode options are lazer's");
    // song-select background blur: off by default like lazer (user decision 2026-12-09, docs/DECISIONS.md)
    flag("song_select_blur", s.song_select_blur);
}

/// PROVEN: the panel draws the built rows under lazer's captions and none of the rows osu-rs has no feature for
/// (`settings_slice` compares the built panel node by node; this pins which first-half captions appear at all).
#[test]
fn panel_captions_match_the_oracle() {
    use osu_lazer::settings::slice::{oracle_model, SettingsSlice, SliceConfig};
    let Some(by_id) = golden() else {
        skipped!("no golden reference/golden/settings-a/settings-a.json");
        return;
    };
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return;
    }
    // a section's items are only in the dump once it is scrolled to (the sidebar clicks of `settings_slice`)
    // a caption may be laid out as several text fragments, so the check is over the dump's texts joined in order
    let section_texts = |y: f64| -> String {
        let script = serde_json::json!({"events": [{"t": 100, "type": "move", "x": 119.5, "y": y}, {"t": 200, "type": "click", "button": "left"}]});
        let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: vec![3000.0], assets: assets.clone(), script };
        let mut s = SettingsSlice::new(cfg, oracle_model());
        s.run(3000.0);
        s.snapshots[0].lines.iter().map(|l| serde_json::from_str::<serde_json::Value>(l).expect("dump line")["text"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>().join("")
    };
    // (sidebar button y at 1920x1080, the first-half ids built in that section; `blur` shares its caption with the built song-select check box)
    for (y, ids) in [
        (161.71875, &["raw_input", "sensitivity", "confine_mouse", "mouse_disable_wheel", "disable_buttons"][..]),
        (226.40625, &["cursor_rotation", "menu_cursor_size", "background_source", "hotkey_style", "mod_search_active", "song_select_blur"][..]),
        (291.09375, &["beatmap_skins", "beatmap_colours", "beatmap_hitsounds", "win_key"][..]),
        (407.53125, &["frame_limit", "window_mode"][..]),
    ] {
        let texts = section_texts(y);
        for id in ids {
            let caption = by_id[*id]["caption"].as_str().unwrap();
            assert!(texts.contains(caption), "{id}: caption {caption:?} is not drawn by our panel in its section");
        }
    }
}
