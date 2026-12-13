//! `IntroScreen` around the sequences (welcome sample, track start, the 8 s safety load) against the oracle's `intro-screen`
//! probe (`reference/golden/intro-screen/intro-screen.json`, two fresh runs byte-identical, `tools/lazer-oracle/IntroScreenProbeCommand.cs`):
//! each kind's themed beatmap hash/file, seeya and welcome samples, and the delays from lazer's own constants and literals.
//! The sequences' own timelines are proven by the intro tree goldens; this covers the screen around them in `osu-app`
//! (`menu_screen`'s welcome/track plan, `lazer_menu`'s exit fade and safety load). The safety load's notification is not ported,
//! and with our elapsed-time intro clocks a sequence always ends before 8 s, so the safety branch itself is only bounded here
//! (the menu is entered by 8 s on a clock jump), its length taken from the oracle.

use crate::common::root;
use osu_app::lazer_menu::{intro_welcome_samples, MenuAction, EXIT_DELAY_MS, INTRO_SAFETY_MS, INTRO_TRACK_DELAY_MS, INTRO_TRACK_LEAD_MS};
use osu_lazer::main_menu::beat::BeatSource;
use osu_lazer::main_menu::intro_any::IntroKind;
use serde_json::Value;

fn probes() -> Option<Vec<Value>> {
    let path = root().join("reference/golden/intro-screen/intro-screen.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        skipped!("no golden {}", path.display());
        return None;
    };
    let g: Value = serde_json::from_str(&text).expect("golden json");
    Some(g["probes"].as_array().expect("probes").clone())
}

fn one<'a>(probes: &'a [Value], name: &str) -> &'a Value {
    probes.iter().find(|p| p["name"] == name).unwrap_or_else(|| panic!("probe {name}"))
}

#[test]
fn intro_screen_samples_and_delays_match_lazer() {
    let Some(probes) = probes() else { return };
    for (label, kind) in [("circles", IntroKind::Circles), ("welcome", IntroKind::Welcome), ("triangles", IntroKind::Triangles)] {
        let row = probes.iter().find(|p| p["name"] == "intro" && p["kind"] == label).expect("intro row");
        assert_eq!(row["beatmap_hash"].as_str(), Some(kind.beatmap_hash()), "{label} themed hash");
        assert_eq!(row["beatmap_file"].as_str(), Some(kind.beatmap_file()), "{label} themed file");
        assert_eq!(row["seeya_sample"].as_str(), Some(kind.seeya_sample()), "{label} seeya sample");
        let golden: Vec<&str> = row["welcome_samples"].as_array().expect("welcome_samples").iter().map(|s| s.as_str().expect("sample")).collect();
        assert_eq!(golden.as_slice(), intro_welcome_samples(kind, false, true), "{label} welcome samples (unthemed: the case the load plays)");
    }
    // The themed triangles play no welcome sample (their track starts at once); lazer only loads it.
    assert!(intro_welcome_samples(IntroKind::Triangles, true, true).is_empty(), "themed triangles: no welcome sample");

    let value = |name: &str| one(&probes, name)["value"].as_f64().unwrap_or_else(|| panic!("{name} value"));
    assert_eq!(value("track_start_delay"), osu_lazer::main_menu::intro_circles::TRACK_START_DELAY, "track-start delay (Circles)");
    assert_eq!(value("track_start_delay"), INTRO_TRACK_DELAY_MS as f64, "track-start delay (the app's plan)");
    assert_eq!(value("delay_for_menu"), osu_lazer::main_menu::intro_circles::MENU_DELAY, "Circles: menu load");
    assert_eq!(value("delay_step_two"), osu_lazer::main_menu::intro_welcome::STEP_TWO_MS, "Welcome: menu load");
    assert_eq!(value("exit_delay"), EXIT_DELAY_MS, "the goodbye fade");
    let doubles = |name: &str| one(&probes, name)["doubles"].as_array().expect("doubles").iter().map(|v| v.as_f64().expect("number")).collect::<Vec<_>>();
    assert_eq!(doubles("safety_ms"), vec![INTRO_SAFETY_MS], "the 8 s safety load");
    assert_eq!(doubles("track_start_doubles"), vec![INTRO_TRACK_LEAD_MS], "StartTrack's 2600 (negated preview lead, fade length)");
}

#[test]
fn the_intro_is_over_by_the_safety_bound() {
    if probes().is_none() {
        return;
    }
    let assets = root().join(".assets/lazer");
    let Ok(fonts) = osu_lazer::main_menu::events::try_load_fonts(&assets) else {
        skipped!(".assets/lazer has no fonts");
        return;
    };
    let saved = osu_app::settings::current();
    osu_app::settings::update_live(|s| s.intro_sequence = 2);
    let mut menu = osu_app::lazer_menu::LazerMenu::new(fonts, &assets, [1920.0, 1080.0]);
    osu_app::settings::update_live(|s| *s = saved);
    // Start the (triangles) intro, then jump the clock to the safety bound: the menu is entered, intro finished.
    menu.set_manual_clock(0.0);
    let first = menu.frame(&BeatSource::default());
    assert!(first.iter().any(|a| matches!(a, MenuAction::IntroStarted(_))), "the intro starts: {first:?}");
    menu.set_manual_clock(INTRO_SAFETY_MS);
    let jumped = menu.frame(&BeatSource::default());
    assert!(jumped.iter().any(|a| matches!(a, MenuAction::IntroFinished)), "entered by the safety bound: {jumped:?}");
}
