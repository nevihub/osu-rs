//! The main menu buttons' hover and click sounds against the oracle traces: which sample plays at what time
//! (and at what volume/global volume), driven by the same input scripts the oracle ran.
//!
//! * `main-menu-sounds` (golden `reference/golden/ui/events/main-menu-sounds.json`, script
//!   `tools/lazer-oracle/scripts/main-menu-sounds.json`, target `main-menu`): the logo click, hovers and clicks
//!   of browse (`Menu/button-default-select`), play (`Menu/button-play-select`), multi and ranked
//!   (`Menu/button-daily-select`), and Escape back (`Menu/back-to-top`) across the TopLevel/Play/Multi states.
//! * `main-menu-exit` (golden `events/main-menu-exit.json`): the exit button's `UI/button-select` click.
//!
//! The two `UI/cursor-tap` plays per mouse click are the app-level menu cursor's (the slice has no cursor sprite
//! playing them) and are taken out of the golden, as in `main_menu_slice`.
//!
//! Skips when the goldens or `.assets/lazer` are missing.

use osu_lazer::main_menu::slice::{MainMenuSlice, SliceConfig, Target};
use serde_json::Value;
use crate::common::root;

struct Play {
    t: f64,
    name: String,
    volume: f64,
    global_volume: f64,
}

fn plays(trace: &[Value]) -> Vec<Play> {
    trace
        .iter()
        // UI/cursor-tap is the app cursor's; DailyChallenge/date-windup is the ranked intro screen the last
        // click pushes (not a menu button sound, and the slice does not push that screen)
        .filter(|e| e["kind"] == "sample" && e["name"] != "UI/cursor-tap" && e["name"] != "DailyChallenge/date-windup")
        .map(|e| Play {
            t: e["t"].as_f64().expect("t"),
            name: e["name"].as_str().expect("name").to_string(),
            volume: e["volume"].as_f64().unwrap_or(1.0),
            global_volume: e["global_volume"].as_f64().unwrap_or(1.0),
        })
        .collect()
}

fn check(script_name: &str, golden_dir: &str) {
    let assets = root().join(".assets/lazer");
    let golden_path = root().join(format!("reference/golden/ui/{golden_dir}/{script_name}.json"));
    let Ok(text) = std::fs::read_to_string(&golden_path) else {
        skipped!("no golden {}", golden_path.display());
        return;
    };
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return;
    }
    let gold: Value = serde_json::from_str(&text).expect("golden json");
    let want = plays(gold["trace"].as_array().expect("trace"));
    assert!(!want.is_empty(), "{script_name}: the golden has no samples");
    let script_text = std::fs::read_to_string(root().join(format!("tools/lazer-oracle/scripts/{script_name}.json"))).expect("script");
    let script: Value = serde_json::from_str(&script_text).expect("script json");
    let times: Vec<f64> = gold["snapshots"].as_array().expect("snapshots").iter().map(|s| s["time"].as_f64().expect("time")).collect();
    let end = times.iter().cloned().fold(0.0, f64::max);
    let mut slice = MainMenuSlice::new(SliceConfig { width: 1920, height: 1080, target: Target::Menu, snapshot_times: times, assets, script, grey_unavailable: false, menu_tips: true });
    slice.run(end);
    let ours = plays(&slice.trace);
    assert_eq!(ours.len(), want.len(), "{script_name}: sample count\nours:  {:?}\ntheirs: {:?}", ours.iter().map(|p| (&p.t, &p.name)).collect::<Vec<_>>(), want.iter().map(|p| (&p.t, &p.name)).collect::<Vec<_>>());
    for (o, w) in ours.iter().zip(&want) {
        assert_eq!(o.name, w.name, "sample at {} ms", w.t);
        assert!((o.t - w.t).abs() <= 1.0, "{}: ours at {} ms, lazer at {} ms", w.name, o.t, w.t);
        assert!((o.volume - w.volume).abs() < 1e-6, "{} volume at {} ms: ours {}, lazer {}", w.name, w.t, o.volume, w.volume);
        assert!((o.global_volume - w.global_volume).abs() < 1e-6, "{} global volume at {} ms: ours {}, lazer {}", w.name, w.t, o.global_volume, w.global_volume);
    }
    eprintln!("{script_name}: {} sample plays match the oracle", want.len());
}

/// Hover and click sounds across the button states (the dedicated sounds script).
#[test]
fn button_hover_and_click_sounds_match_the_oracle() {
    check("main-menu-sounds", "events");
    // the golden itself covers every sample family the row is about
    let gold: Value = serde_json::from_str(&std::fs::read_to_string(root().join("reference/golden/ui/events/main-menu-sounds.json")).expect("golden")).expect("json");
    let names: Vec<String> = plays(gold["trace"].as_array().expect("trace")).iter().map(|p| p.name.clone()).collect();
    let names: Vec<&str> = names.iter().map(|n| n.as_str()).collect();
    for name in ["Menu/button-hover", "Menu/button-default-select", "Menu/button-play-select", "Menu/button-daily-select", "Menu/back-to-top", "Menu/osu-logo-select"] {
        assert!(names.contains(&name), "the sounds golden has no {name}: {names:?}");
    }
}

/// The exit button's click sample (`UI/button-select`, the empty sample name of `MainMenuButton`).
#[test]
fn exit_button_click_sound_matches_the_oracle() {
    check("main-menu-exit", "events");
}
