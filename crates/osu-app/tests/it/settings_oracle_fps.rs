//! Three settings rows against the oracle golden `reference/golden/settings-a/settings-a.json`
//! (`tools/lazer-oracle`'s settings list: lazer's own ids, captions, controls and defaults):
//! "Show FPS" (`OsuSetting.ShowFpsDisplay`), "Use hardware acceleration"
//! (`FrameworkSetting.HardwareVideoDecoder`) and "Resolution" (`FrameworkSetting.WindowedSize` /
//! `SizeFullscreen`, with the "Screen mode" dropdown). Each row must be present in the panel and live:
//! a change lands in [`Settings`] and round-trips through its file.
//!
//! lazer: osu.Game/Overlays/Settings/Sections/Graphics/{RendererSettings,LayoutSettings,VideoSettings}.cs

use crate::common::{golden, root};
use osu_app::lazer_settings::{apply_change, build_model, resolution_items, DEFAULT_RESOLUTION};
use osu_app::settings::{DisplayMode, FrameLimit, Settings};
use osu_lazer::settings::model::{SettingChange, FLAGS};
use osu_lazer::settings::slice::{SettingsSlice, SliceConfig};
use serde_json::Value;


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
    let Some(g) = golden("reference/golden/settings-a/settings-a.json") else { return };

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
    let Some(g) = golden("reference/golden/settings-a/settings-a.json") else { return };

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


/// The game has one event/draw thread. Compare its effective limit, not the independent
/// update rate lazer uses when it runs the rules and renderer on different threads.
#[test]
fn frame_sync_survives_import_panel_selection_and_monitor_changes() {
    use osu_app::{args, fps_view, settings};

    let Some(g) = golden("reference/golden/frame-sync/limits.json") else { return };
    let dir = tempfile::tempdir().unwrap();
    let ini = dir.path().join("framework.ini");
    let current = settings::frame_limit();
    let monitor = fps_view::monitor_hz();
    let args = args::parse(std::iter::once("song".to_owned())).unwrap();
    let cli = args::parse(["song", "--fps-cap", "144"].into_iter().map(String::from)).unwrap();
    let frames = &FrameLimit::CHOICES;
    let mut seen = std::collections::HashSet::new();
    for row in g["rows"].as_array().unwrap().iter().filter(|r| r["execution"] == "SingleThread") {
        let name = row["frame_sync"].as_str().unwrap();
        let refresh = row["refresh_hz"].as_f64().unwrap();
        assert!(seen.insert((name, refresh.to_bits())));
        std::fs::write(&ini, format!("FrameSync = {name}\n")).unwrap();
        let seed = settings::seed_from_lazer(dir.path(), None);
        let mut s = Settings { frame_limit: FrameLimit::Fps(240), ..Settings::default() };
        let model = build_model(&s, &[], frames);
        let index = frames.iter().position(|f| *f == seed.frame_limit).unwrap();
        model.frame_limit.set(index);
        assert_eq!(model.take_changes(), [SettingChange::FrameLimit(index)]);
        assert!(apply_change(&mut s, &SettingChange::FrameLimit(index), &[], frames));
        let saved = Settings::from_json(&s.to_json(), &Settings::default());
        assert_eq!(saved.frame_limit, seed.frame_limit);
        settings::update_live(|a| a.frame_limit = saved.frame_limit);
        fps_view::set_monitor_hz(refresh);
        assert_eq!(settings::frame_limit(), saved.frame_limit);
        let expected = row["draw_hz"].as_f64().unwrap();
        assert!((expected - row["update_hz"].as_f64().unwrap()).abs() < 1e-9);
        assert!((args.active_cap().unwrap() - expected).abs() < 1e-8, "{row}");
        assert_eq!(args.present_for(s.frame_limit) == osu_render::PresentPreference::Vsync, row["vsync"], "{row}");
        assert_eq!(cli.active_cap(), Some(144.0));
        assert_eq!(cli.present_for(s.frame_limit), osu_render::PresentPreference::LowestLatency);
    }
    assert_eq!(seen.len(), 48);
    settings::update_live(|s| s.frame_limit = FrameLimit::Limit4x);
    for (refresh, cap) in [(144.0, 576.0), (280.0, 1000.0), (0.0, 240.0)] {
        fps_view::set_monitor_hz(refresh);
        assert_eq!(args.active_cap(), Some(cap));
        assert_eq!(fps_view::aim_hz(settings::frame_limit()), cap);
    }
    for limit in FrameLimit::CHOICES.into_iter().chain([FrameLimit::Fps(144)]) {
        let s = Settings { frame_limit: limit, ..Settings::default() };
        assert_eq!(Settings::from_json(&s.to_json(), &Settings::default()).frame_limit, limit);
    }
    settings::update_live(|s| s.frame_limit = FrameLimit::Unlimited);
    let menu = args::parse(std::iter::empty()).unwrap();
    for refresh in [60.0, 144.0, 280.0] {
        fps_view::set_monitor_hz(refresh);
        assert_eq!(menu.active_cap(), None);
        assert_eq!(args.active_cap(), None);
        assert_eq!(cli.active_cap(), Some(144.0));
    }
    settings::update_live(|s| s.frame_limit = FrameLimit::Fps(1440));
    assert_eq!(menu.active_cap(), Some(1440.0));
    assert_eq!(FrameLimit::Fps(144).cap_at(60.0), Some(144.0));
    let zero = args::parse(["song", "--fps-cap", "0"].into_iter().map(String::from)).unwrap();
    assert_eq!(zero.active_cap(), None);
    use osu_render::PresentPreference::{LowestLatency, Uncapped};
    assert_eq!(zero.present_for(FrameLimit::VSync), Uncapped);
    assert_eq!(args.present_for(FrameLimit::Unlimited), Uncapped);
    assert_eq!(args.present_for(FrameLimit::Fps(1000)), LowestLatency);
    assert_eq!(cli.present_for(FrameLimit::Unlimited), LowestLatency);
    fps_view::set_monitor_hz(monitor);
    settings::update_live(|s| s.frame_limit = current);
}
