//! Escape during a play against lazer's own: the oracle's `ui-tree fail` (a live play of `linear.osu` with no input) with scripts that press
//! Escape (`osu-lazer/check/capture_esc.sh`, goldens `reference/golden/ui/events/esc-pause.json` and `esc-fail.json`, two runs identical apart
//! from `wall_ms`). `route_overlay_key` is what `App` asks about every key while a play is on; the three things the oracle shows:
//!
//! - Escape in the play pauses (`PauseOverlay` visible, the clock stops), Escape on the pause overlay resumes at once (no orange cursor:
//!   `OsuResumeOverlay.PopIn` finds the gameplay cursor hidden under the pause overlay), Escape again pauses, and so on;
//! - Escape while the fail animation runs shows the `FailOverlay` at once (it comes at host 10108 ms by itself);
//! - Escape on the `FailOverlay` quits (the screen exits).
//!
//! The Escape at the pause overlay is Continue's click in lazer (`PauseOverlay.BackAction`); here it chooses Continue. DIVERGENCE (kept, not
//! decided): lazer then resumes at once, ours shows the orange cursor when the pointer is in the playfield (`App::begin_resume`; the tests
//! `resume_input::*pause*` and `keyboard_continue_*` encode that). Proves `ShowFailNow` and that the quit comes out of the fail overlay's Back.

use osu_app::lazer_play::{route_overlay_key, OverlayKeyAction, OverlayKeyState, PlayMenuEvent, PlayMenus};
use osu_audio::{AudioConfig, AudioEngine, FakeDeviceConfig};
use osu_lazer::overlay::PlayInfo;
use osu_render::FontStore;
use std::path::Path;
use winit::keyboard::KeyCode;

fn golden(name: &str) -> Option<serde_json::Value> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../reference/golden/ui/events/{name}.json"));
    let Ok(text) = std::fs::read_to_string(&p) else {
        skipped!("{} is missing (osu-lazer/check/capture_esc.sh)", p.display());
        return None;
    };
    Some(serde_json::from_str(&text).expect("golden json"))
}

/// The times (host ms) at which the trace shows `drawable_type` becoming `state` ("visible" or "hidden").
fn overlay_times(g: &serde_json::Value, drawable_type: &str, state: &str) -> Vec<f64> {
    g["trace"]
        .as_array()
        .expect("trace")
        .iter()
        .filter(|e| e["kind"] == "overlay" && e["state"] == state && e["drawable"]["type"] == drawable_type)
        .map(|e| e["t"].as_f64().expect("t"))
        .collect()
}

/// The script's Escape times.
fn escapes(g: &serde_json::Value) -> Vec<f64> {
    g["script"].as_array().expect("script").iter().filter(|e| e["key"] == "Escape").map(|e| e["t"].as_f64().expect("t")).collect()
}

fn gameplay_at(g: &serde_json::Value, host: f64) -> f64 {
    g["snapshots"].as_array().expect("snapshots").iter().find(|s| s["host_time"].as_f64() == Some(host)).unwrap_or_else(|| panic!("no snapshot at {host}"))["gameplay_time"].as_f64().expect("gameplay_time")
}

fn menus() -> Option<(PlayMenus, AudioEngine, Box<dyn std::any::Any>)> {
    let Some(assets) = osu_app::skin::asset_dir() else {
        skipped!("lazer's extracted resources are missing");
        return None;
    };
    let (audio, dev) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
    Some((PlayMenus::new(FontStore::new(100.0), &assets, [1366.0, 768.0], None, None), audio, Box::new(dev)))
}

fn state(overlay_up: bool, in_pause_phase: bool, fail_animating: bool) -> OverlayKeyState {
    OverlayKeyState { overlay_up, resume_wait: false, in_pause_phase, pause_key: KeyCode::Escape, fail_animating }
}

/// Lets the overlay's fade-in run (the wall clock: `PlayMenus` frames at real time).
fn settle(m: &mut PlayMenus, audio: &AudioEngine) -> Vec<PlayMenuEvent> {
    std::thread::sleep(std::time::Duration::from_millis(20));
    m.frame(audio)
}

#[test]
fn escape_pauses_and_continues_like_lazer() {
    let Some(g) = golden("esc-pause") else { return };
    let Some((mut m, audio, _dev)) = menus() else { return };
    let esc = escapes(&g);
    let shown = overlay_times(&g, "PauseOverlay", "visible");
    let hidden = overlay_times(&g, "PauseOverlay", "hidden");
    assert_eq!(esc, vec![1000.0, 1600.0, 2200.0, 2800.0]);
    // lazer: the overlay shows at the 1st and 3rd Escape and hides at the 2nd and 4th, nothing else shows (no resume overlay in the trace)
    assert_eq!(shown, vec![esc[0], esc[2]]);
    assert_eq!(hidden, vec![esc[1], esc[3]]);
    assert!(overlay_times(&g, "OsuResumeOverlay", "visible").is_empty(), "lazer shows no orange cursor for an Escape resume");
    // the clock: stopped from the first Escape to the second, running after
    assert_eq!(gameplay_at(&g, 1100.0), gameplay_at(&g, 1500.0), "paused between the Escapes");
    assert!(gameplay_at(&g, 2100.0) > gameplay_at(&g, 1700.0), "running again after the second");

    for pair in esc.chunks(2) {
        // the play is on: nobody takes the key, the host pauses (`open_pause`)
        assert_eq!(route_overlay_key(Some(&mut m), state(false, false, false), KeyCode::Escape, true, false), OverlayKeyAction::PassThrough);
        m.show_pause(0, PlayInfo { progress: None, accuracy: None });
        let _ = settle(&mut m, &audio);
        assert!(m.is_active(), "the pause overlay is up at {}", pair[0]);
        // Escape on it: Continue (lazer resumes at once, see the header)
        let action = route_overlay_key(Some(&mut m), state(true, true, false), KeyCode::Escape, true, false);
        assert_eq!(action, OverlayKeyAction::Consumed, "Escape on the pause overlay at {}", pair[1]);
        let events = settle(&mut m, &audio);
        assert!(events.contains(&PlayMenuEvent::Resume), "Continue was chosen: {events:?}");
        m.hide_all();
        let _ = route_overlay_key(Some(&mut m), state(true, true, false), KeyCode::Escape, false, false);
    }
}

#[test]
fn escape_during_the_fail_animation_shows_the_overlay_and_on_it_quits() {
    let Some(g) = golden("esc-fail") else { return };
    let Some((mut m, audio, _dev)) = menus() else { return };
    let esc = escapes(&g);
    assert_eq!(esc, vec![8000.0, 12000.0]);
    // lazer: the FailOverlay shows at the first Escape (host 10108 without one), and the second one exits the screen
    assert_eq!(overlay_times(&g, "FailOverlay", "visible"), vec![esc[0]]);
    let exits: Vec<f64> = g["trace"].as_array().expect("trace").iter().filter(|e| e["kind"] == "screen" && e["change"] == "exit").map(|e| e["t"].as_f64().expect("t")).collect();
    assert_eq!(exits, vec![esc[1]]);

    // the animation runs: the overlay is not up, the key shows it
    assert!(!m.is_active());
    assert_eq!(route_overlay_key(Some(&mut m), state(true, false, true), KeyCode::Escape, true, false), OverlayKeyAction::ShowFailNow);
    // a repeat of the key does nothing, and other keys are consumed
    assert_eq!(route_overlay_key(Some(&mut m), state(true, false, true), KeyCode::Escape, true, true), OverlayKeyAction::Consumed);
    assert_eq!(route_overlay_key(Some(&mut m), state(true, false, true), KeyCode::KeyR, true, false), OverlayKeyAction::Consumed);
    m.show_fail(0, PlayInfo { progress: None, accuracy: None });
    let _ = settle(&mut m, &audio);
    assert!(m.fail_visible());
    // Escape on the fail overlay: its Back, which quits
    assert_eq!(route_overlay_key(Some(&mut m), state(true, false, false), KeyCode::Escape, true, false), OverlayKeyAction::Consumed);
    let events = settle(&mut m, &audio);
    assert!(events.contains(&PlayMenuEvent::Quit), "Escape on the fail overlay quits: {events:?}");
}
