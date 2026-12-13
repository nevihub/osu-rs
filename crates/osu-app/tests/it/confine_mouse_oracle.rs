//! Cursor confinement against lazer's own `ConfineMouseTracker`: the oracle (`lazer-oracle confine-mouse`)
//! runs the real tracker over real config bindables for every window mode, minimise-on-focus-loss value,
//! playing state and "Confine mouse cursor to window" choice, and records the framework mode it sets.

use crate::common::golden;
use osu_app::input_modes::{framework_confine_mode, FrameworkConfineMouseMode, LocalUserPlayingState, OsuConfineMouseMode};
use osu_app::settings::DisplayMode;

/// PROVEN: all 54 cases of `reference/golden/confine-mouse/confine-mouse.json` (two oracle runs byte-identical).
#[test]
fn confinement_matches_lazers_tracker_in_every_case() {
    let Some(g) = golden("reference/golden/confine-mouse/confine-mouse.json") else { return };
    let cases = g["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), 54);
    for c in cases {
        let display = match c["window_mode"].as_str().unwrap() {
            "Windowed" => DisplayMode::Windowed,
            "Borderless" => DisplayMode::Borderless,
            "Fullscreen" => DisplayMode::Fullscreen,
            other => panic!("window mode {other}"),
        };
        let state = match c["playing_state"].as_str().unwrap() {
            "NotPlaying" => LocalUserPlayingState::NotPlaying,
            "Break" => LocalUserPlayingState::Break,
            "Playing" => LocalUserPlayingState::Playing,
            other => panic!("playing state {other}"),
        };
        let osu = match c["osu_confine_mode"].as_str().unwrap() {
            "Never" => OsuConfineMouseMode::Never,
            "DuringGameplay" => OsuConfineMouseMode::DuringGameplay,
            "Always" => OsuConfineMouseMode::Always,
            other => panic!("osu confine mode {other}"),
        };
        let want = match c["framework_confine_mode"].as_str().unwrap() {
            "Never" => FrameworkConfineMouseMode::Never,
            "Fullscreen" => FrameworkConfineMouseMode::Fullscreen,
            "Always" => FrameworkConfineMouseMode::Always,
            other => panic!("framework confine mode {other}"),
        };
        let minimise = c["minimise_on_focus_loss_in_fullscreen"].as_bool().unwrap();
        assert_eq!(framework_confine_mode(osu, state, display, minimise), want, "{c}");
    }
}
