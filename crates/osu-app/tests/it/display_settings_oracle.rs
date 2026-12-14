//! Display and output-device settings against `reference/golden/display-settings/display-settings.json`:
//! the oracle drives the framework's window code and lazer's real `LayoutSettings` /
//! `AudioDevicesSettings` on fixed fake displays and device lists (two identical runs).
//! The exclusive-mode pick is compared in `game.rs` `display_tests` (it is private there).

use crate::common::golden;
use osu_app::lazer_settings::{
    apply_change_with_devices, fullscreen_resolutions, output_device_items, resolution_items, set_display_modes, windowed_resolutions,
};
use osu_app::settings::{DisplayMode, Settings};
use osu_lazer::settings::model::SettingChange;

fn wh(s: &str) -> [u32; 2] {
    let (w, h) = s.split_once('x').unwrap_or_else(|| panic!("size {s}"));
    [w.parse().unwrap(), h.parse().unwrap()]
}

fn sizes(v: &serde_json::Value) -> Vec<[u32; 2]> {
    v.as_array().unwrap().iter().map(|s| wh(s.as_str().unwrap())).collect()
}

/// The fake displays fed to the oracle, in the oracle's input order (`DisplaySettingsCommand.cs`).
const DISPLAY_A_MODES: [[u32; 2]; 10] = [
    [1920, 1080],
    [1920, 1080],
    [1280, 720],
    [800, 600],
    [640, 480],
    [1920, 600],
    [1080, 1920],
    [1366, 768],
    [1024, 768],
    [720, 1280],
];
const DISPLAY_A_USABLE: [u32; 2] = [1920, 1040];
const DISPLAY_B_MODES: [[u32; 2]; 4] = [[1366, 768], [1024, 768], [800, 600], [640, 480]];
const DISPLAY_B_USABLE: [u32; 2] = [1366, 728];
/// The oracle fake window's `BorderSize.Top`.
const TOP_BAR: u32 = 28;

fn row<'a>(g: &'a serde_json::Value, step: &str) -> &'a serde_json::Value {
    g["layout_settings"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["step"].as_str().unwrap() == step)
        .unwrap_or_else(|| panic!("layout row {step}"))
}

/// The screen-mode choices and the framework default (`SDL3Window.SupportedWindowModes` /
/// `DefaultWindowMode` on a desktop host), plus the kept app default.
#[test]
fn window_mode_choices_and_default_match_the_framework_golden() {
    let Some(g) = golden("reference/golden/display-settings/display-settings.json") else { return };
    let modes = &g["window_modes"];
    let supported: Vec<&str> = modes["supported_desktop_sdl3"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    let ours: Vec<&str> = DisplayMode::CHOICES.iter().map(|m| m.label()).collect();
    assert_eq!(ours, supported, "the dropdown offers exactly the framework's desktop modes, in order");
    assert_eq!(modes["default_desktop"].as_str().unwrap(), "Windowed", "the framework's desktop default");
    // The app's own default stays Fullscreen (the kept difference, docs/LAZER-PORT.md).
    assert_eq!(Settings::default().display, DisplayMode::Fullscreen);
}

/// `LayoutSettings`' resolution lists on the two fake displays, stored picks, the fullscreen reset on a
/// display switch, and the windowed clamp (golden rows named per assert).
#[test]
fn resolution_lists_and_stored_picks_match_layoutsettings() {
    let Some(g) = golden("reference/golden/display-settings/display-settings.json") else { return };
    let saved = osu_app::settings::current();

    // Fullscreen list on display A, sentinel first ("Default").
    let s = Settings { fullscreen_size: [9999, 9999], ..Settings::default() };
    let (fs_sizes, fs_labels, fs_selected) = resolution_items(DisplayMode::Fullscreen, &DISPLAY_A_MODES, DISPLAY_A_USABLE, &s);
    assert_eq!(fs_sizes, sizes(&row(&g, "load_display_a")["fullscreen_list"]));
    assert_eq!(fs_labels[0], "Default");
    assert_eq!(fs_selected, 0);
    assert_eq!(fullscreen_resolutions(&DISPLAY_A_MODES), fs_sizes[1..].to_vec());

    // Windowed list on display A with the stored size offered: exact match, no insertion needed.
    let s = Settings { windowed_size: [1366, 768], ..Settings::default() };
    assert_eq!(
        windowed_resolutions(&DISPLAY_A_MODES, DISPLAY_A_USABLE, s.windowed_size),
        sizes(&row(&g, "load_display_a")["windowed_list"])
    );

    // Lists on display B after the switch (golden `switch_display_b`): fullscreen exact; the windowed
    // list in lazer holds only [800x600] while the stored 1366x768 (unoffered there) is kept as the
    // pick -- shown unlisted in lazer, inserted into our list so the model can select it.
    let (fs_b, _, _) = resolution_items(DisplayMode::Fullscreen, &DISPLAY_B_MODES, DISPLAY_B_USABLE, &Settings::default());
    assert_eq!(fs_b, sizes(&row(&g, "switch_display_b")["fullscreen_list"]));
    let win_b_golden = sizes(&row(&g, "switch_display_b")["windowed_list"]);
    assert_eq!(win_b_golden, vec![[800, 600]]);
    assert_eq!(
        windowed_resolutions(&DISPLAY_B_MODES, DISPLAY_B_USABLE, [1366, 768]),
        vec![[1366, 768], [800, 600]],
        "ours inserts the kept pick (1366x768) where lazer lists it unlisted; the stored pick itself is kept"
    );
    assert_eq!(row(&g, "switch_display_b")["size_windowed_config"].as_str().unwrap(), "1366x768");

    // The fullscreen stored pick resets to Default when the display stops offering it (golden: the
    // 1600x900 pick becomes 9999x9999 on the switch to display B).
    osu_app::settings::update_live(|s| s.fullscreen_size = [1600, 900]);
    set_display_modes(DISPLAY_B_MODES.to_vec(), DISPLAY_B_USABLE, TOP_BAR);
    assert_eq!(
        osu_app::settings::current().fullscreen_size,
        wh(row(&g, "switch_display_b")["size_fullscreen"].as_str().unwrap()),
        "1600x900 unoffered on display B resets to the golden 9999x9999"
    );

    // Windowed picks: an unchanged pick is stored unclamped (golden `pick_windowed_1366x768_maximised`),
    // a new oversized pick is clamped into the usable bounds minus the titlebar (golden
    // `pick_windowed_2560x1440_clamped` -> 1366x700 on display B).
    let mut s = Settings { display: DisplayMode::Windowed, windowed_size: [1366, 768], ..Settings::default() };
    assert!(apply_change_with_devices(&mut s, &SettingChange::Resolution([1366, 768]), &[], &[], &[]));
    assert_eq!(s.windowed_size, [1366, 768], "unchanged pick: no clamp, as in lazer");
    assert!(apply_change_with_devices(&mut s, &SettingChange::Resolution([2560, 1440]), &[], &[], &[]));
    assert_eq!(
        s.windowed_size,
        wh(row(&g, "pick_windowed_2560x1440_clamped")["size_windowed_config"].as_str().unwrap()),
        "clamped to usable 1366x728 minus the 28px titlebar"
    );

    // Fullscreen and borderless picks: stored verbatim / ignored (golden `pick_fullscreen_1920x1080`).
    let mut s = Settings { display: DisplayMode::Fullscreen, ..Settings::default() };
    assert!(apply_change_with_devices(&mut s, &SettingChange::Resolution([1920, 1080]), &[], &[], &[]));
    assert_eq!(s.fullscreen_size, [1920, 1080]);
    let mut s = Settings { display: DisplayMode::Borderless, windowed_size: [1366, 768], ..Settings::default() };
    assert!(apply_change_with_devices(&mut s, &SettingChange::Resolution([800, 600]), &[], &[], &[]));
    assert_eq!(s.windowed_size, [1366, 768], "borderless: the resolution rows do not write");

    osu_app::settings::update_live(|s| *s = saved);
}

/// The output-device list (`AudioDevicesSettings.updateItems`): Default (empty id) first, the active
/// devices in order, duplicates dropped, an unplugged preferred device kept listed, and what a pick
/// stores (golden `audio_devices` rows; a pick of "" stores Default).
#[test]
fn output_device_list_and_picks_match_audiodevicessettings() {
    let Some(g) = golden("reference/golden/display-settings/display-settings.json") else { return };
    for case in g["audio_devices"]["rows"].as_array().unwrap() {
        let names: Vec<String> = case["names_in"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n.as_str().unwrap().to_string())
            .filter(|n| n != "(null)")
            .collect();
        let preferred = case["preferred_in"].as_str().unwrap();
        let real: Vec<osu_audio::OutputDevice> = names.iter().map(|n| osu_audio::OutputDevice { id: n.clone(), name: n.clone() }).collect();
        let saved = if preferred.is_empty() { None } else { Some(preferred) };
        let items = output_device_items(&real, saved);
        let want_values: Vec<&str> = case["items"].as_array().unwrap().iter().map(|i| i["value"].as_str().unwrap()).collect();
        let our_values: Vec<&str> = items.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(our_values, want_values, "{:?}", case["case_label"]);
        // Labels: "Default" for the empty id, the device name otherwise; an unplugged saved device has
        // no stored name here (endpoint id only), so its label is the placeholder.
        for (item, want) in items.iter().zip(case["items"].as_array().unwrap()) {
            let want_label = want["label"].as_str().unwrap();
            if want_label == preferred && !names.contains(&preferred.to_string()) && !preferred.is_empty() {
                assert_eq!(item.name, "Unavailable device", "the unplugged placeholder stays a shortcut");
            } else {
                assert_eq!(item.name, want_label, "{:?} item {:?}", case["case_label"], want["value"]);
            }
        }
        // The pick the golden current holds stores exactly that device ("" -> Default/None).
        let current = case["current_after_load"].as_str().unwrap();
        let index = our_values.iter().position(|v| *v == current).unwrap();
        let mut s = Settings::default();
        assert!(apply_change_with_devices(&mut s, &SettingChange::OutputDevice(index), &[], &[], &items));
        let stored = s.output_device.as_deref().unwrap_or("");
        assert_eq!(stored, current, "{:?}", case["case_label"]);
    }
}
