//! Three settings rows against the oracle golden `reference/golden/settings-a/settings-a.json`
//! (`tools/lazer-oracle`'s settings list: lazer's own ids, captions, controls and defaults):
//! "Show FPS" (`OsuSetting.ShowFpsDisplay`), "Use hardware acceleration"
//! (`FrameworkSetting.HardwareVideoDecoder`) and "Resolution" (`FrameworkSetting.WindowedSize` /
//! `SizeFullscreen`, with the "Screen mode" dropdown). Each row must be present in the panel and live:
//! a change lands in [`Settings`] and round-trips through its file.
//!
//! lazer: osu.Game/Overlays/Settings/Sections/Graphics/{RendererSettings,LayoutSettings,VideoSettings}.cs

use crate::common::root;
use osu_app::lazer_settings::{apply_change, build_model, resolution_items, DEFAULT_RESOLUTION};
use osu_app::settings::{DisplayMode, FrameLimit, Settings};
use osu_lazer::settings::model::{SettingChange, FLAGS};
use osu_lazer::settings::slice::{SettingsSlice, SliceConfig};
use serde_json::Value;

fn golden() -> Option<Value> {
    let path = root().join("reference/golden/settings-a/settings-a.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        skipped!("no golden {}", path.display());
        return None;
    };
    Some(serde_json::from_str(&text).expect("golden json"))
}

fn entry<'a>(g: &'a Value, id: &str) -> &'a Value {
    g["settings"].as_array().expect("settings").iter().find(|e| e["id"] == id).unwrap_or_else(|| panic!("golden has no {id}"))
}

fn flag_spec(key: &str) -> &'static osu_lazer::settings::model::FlagSpec {
    FLAGS.iter().find(|f| f.key == key).unwrap_or_else(|| panic!("no flag spec {key}"))
}

/// PROVEN: "Show FPS" and "Use hardware acceleration" are the golden's rows (caption, control, default), live in
/// the model and stored in osu-rs's settings. The hardware toggle changes nothing else: video is out of scope.
#[test]
fn show_fps_and_hardware_rows_match_the_oracle_golden() {
    let Some(g) = golden() else { return };

    let fps = entry(&g, "show_fps");
    assert_eq!(fps["lazer"], "OsuSetting.ShowFpsDisplay");
    assert_eq!(fps["caption"], "Show FPS");
    assert_eq!(fps["control"], "checkbox");
    assert_eq!(fps["default"], false);
    let spec = flag_spec("show_fps");
    assert!(spec.available, "Show FPS is built (not greyed out)");
    assert_eq!(spec.default, fps["default"].as_bool().unwrap());
    assert!(!Settings::default().show_fps);

    let hw = entry(&g, "hw_video");
    assert_eq!(hw["lazer"], "FrameworkSetting.HardwareVideoDecoder");
    assert_eq!(hw["caption"], "Use hardware acceleration");
    assert_eq!(hw["control"], "checkbox");
    assert_eq!(hw["default"], true);
    assert_eq!(hw["decoder_default"], "Any");
    let spec = flag_spec("hw_video");
    assert!(spec.available, "Use hardware acceleration is built (not greyed out)");
    assert_eq!(spec.default, hw["default"].as_bool().unwrap());
    assert!(Settings::default().hw_video);

    let mut s = Settings::default();
    assert!(apply_change(&mut s, &SettingChange::Flag("show_fps", true), &[], &[]));
    assert!(s.show_fps);
    assert!(apply_change(&mut s, &SettingChange::Flag("hw_video", false), &[], &[]));
    assert!(!s.hw_video);
    // both round-trip through the settings file's JSON
    let v = s.to_json();
    assert_eq!(v["show_fps"], true);
    assert_eq!(v["use_hardware_acceleration"], false);
    let back = Settings::from_json(&v, &Settings::default());
    assert!(back.show_fps);
    assert!(!back.hw_video);
}

/// PROVEN: the resolution rows are the golden's (`WindowedSize` 1366x768, `SizeFullscreen` the 9999 sentinel
/// "Default"), the screen-mode dropdown lists the golden's three modes, and the picked size lands in the
/// setting for the mode in force. The lists are lazer's (`LayoutSettings`): fullscreen is "Default" plus the
/// display's modes of at least 800x600, largest first; windowed is those that fit the usable bounds, with the
/// window's own size always listed.
#[test]
fn resolution_rows_match_the_oracle_golden() {
    let Some(g) = golden() else { return };

    let win = entry(&g, "resolution_windowed");
    assert_eq!(win["lazer"], "FrameworkSetting.WindowedSize");
    assert_eq!(win["caption"], "Resolution");
    assert_eq!(win["default"], serde_json::json!([1366, 768]));
    let full = entry(&g, "resolution_fullscreen");
    assert_eq!(full["lazer"], "FrameworkSetting.SizeFullscreen");
    assert_eq!(full["default"], serde_json::json!([9999, 9999]));
    let d = Settings::default();
    assert_eq!(d.windowed_size, [1366, 768]);
    assert_eq!(d.fullscreen_size, DEFAULT_RESOLUTION);

    let mode_row = entry(&g, "window_mode");
    let golden_modes: Vec<&str> = mode_row["options"].as_array().expect("options").iter().map(|o| o["text"].as_str().unwrap()).collect();
    let model = build_model(&d, &[], &FrameLimit::CHOICES);
    assert_eq!(model.window_mode.items(), golden_modes, "the Screen mode dropdown lists lazer's modes");

    let modes: Vec<[u32; 2]> = vec![[3840, 2160], [2560, 1440], [1920, 1080], [1920, 1080], [1280, 720], [1024, 768], [800, 600], [640, 480]];
    let (sizes, labels, selected) = resolution_items(DisplayMode::Fullscreen, &modes, [1920, 1080], &d);
    assert_eq!(sizes[0], DEFAULT_RESOLUTION);
    assert_eq!(labels[0], "Default");
    assert_eq!(
        &sizes[1..],
        &[[3840, 2160], [2560, 1440], [1920, 1080], [1280, 720], [1024, 768], [800, 600]],
        "fullscreen: modes of at least 800x600, largest first, duplicates dropped (640x480 out)"
    );
    assert_eq!(labels[3], "1920x1080");
    assert_eq!(selected, 0, "the default size selects Default");

    let (sizes, labels, selected) = resolution_items(DisplayMode::Windowed, &modes, [1920, 1080], &d);
    assert_eq!(sizes, vec![[1920, 1080], [1366, 768], [1280, 720], [1024, 768], [800, 600]], "windowed: what fits the usable bounds, the window's own size listed");
    assert_eq!(labels[selected], "1366x768");

    let mut s = Settings { display: DisplayMode::Windowed, ..Default::default() };
    assert!(apply_change(&mut s, &SettingChange::Resolution([1280, 720]), &[], &[]));
    assert_eq!(s.windowed_size, [1280, 720]);
    assert_eq!(s.fullscreen_size, DEFAULT_RESOLUTION);
    s.display = DisplayMode::Fullscreen;
    assert!(apply_change(&mut s, &SettingChange::Resolution([1920, 1080]), &[], &[]));
    assert_eq!(s.fullscreen_size, [1920, 1080]);
    assert!(apply_change(&mut s, &SettingChange::Resolution(DEFAULT_RESOLUTION), &[], &[]));
    assert_eq!(s.fullscreen_size, DEFAULT_RESOLUTION);
    // and through the file
    let v = s.to_json();
    assert_eq!(v["windowed_size"], serde_json::json!([1280, 720]));
    assert_eq!(v["size_fullscreen"], serde_json::json!([9999, 9999]));
    let back = Settings::from_json(&v, &Settings::default());
    assert_eq!(back.windowed_size, [1280, 720]);
    assert_eq!(back.fullscreen_size, DEFAULT_RESOLUTION);
}

/// PROVEN: the panel shows the three rows (in the Graphics section, where lazer has them) once the host has
/// fed it a monitor's modes, and building the panel reports no change.
#[test]
fn the_panel_rows_are_present() {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return;
    }
    let s = Settings::default();
    let model = build_model(&s, &[], &FrameLimit::CHOICES);
    let modes: Vec<[u32; 2]> = vec![[1920, 1080], [1280, 720], [800, 600]];
    let (sizes, labels, selected) = resolution_items(s.display, &modes, [1920, 1080], &s);
    model.set_resolution_items(sizes, labels, selected);
    let mut slice = SettingsSlice::new(
        SliceConfig { width: 1920, height: 1080, snapshot_times: vec![], assets, script: Value::Null },
        model.clone(),
    );
    slice.run(400.0);
    assert!(model.take_changes().is_empty(), "building the panel changes nothing");
    let texts: Vec<String> = slice
        .dump()
        .iter()
        .map(|l| {
            let v: Value = serde_json::from_str(l).expect("dump line");
            v["text"].as_str().unwrap_or("").to_string()
        })
        .collect();
    // captions wrap into word fragments, so search the joined texts
    let joined = texts.concat();
    for want in ["Show FPS", "Use hardware acceleration", "Resolution", "Screen mode"] {
        assert!(joined.contains(want), "the panel has a {want:?} row");
    }
    // the rows are live: flipping Show FPS reports the change once
    model.flag("show_fps").set(true);
    assert_eq!(model.take_changes(), vec![SettingChange::Flag("show_fps", true)]);
}
