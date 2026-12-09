//! Break, fail and pause audio, and the hold-to-retry fade, against lazer's own answers:
//!
//! * the tape numbers: oracle `break-fail-audio` (`tools/lazer-oracle/BreakFailAudioCommand.cs`, golden
//!   `reference/golden/break-fail/break-fail-audio.json`, two fresh runs byte-identical) reads lazer's
//!   `FailAnimationContainer` duration and bindables, `AudioFilter`'s cutoffs and Q, the overlay transition and the
//!   hold delay default, and evaluates lazer's own `Interpolation.ValueAt` for the frequency, low-pass, pause-loop
//!   volume and hold-progress series. Ours is `osu_audio::fail`, `play_keys::RetryHold`, `track_audio` and the
//!   `HotkeyRetryOverlay` tree box.
//! * the sample plays: `reference/golden/ui/events/esc-fail.json` and `reference/golden/combo-break/on.json` (hosted
//!   live plays) each play `Gameplay/Argon/failsound` once at full volume; `esc-pause.json` plays
//!   `Gameplay/pause-loop` (looping) at each `PauseOverlay` PopIn. Ours plays the same name through `PlayMenus`
//!   into the fake device, and the pause loop starts/stops with the overlays (`lazer_play`).
//! * the Esc glue itself (overlay shown/hidden at the Escapes, the fail overlay at once, quit on the fail
//!   overlay) is proven in `esc_play.rs` against the same goldens; this file adds the loop it starts.
//!
//! Skips (saying so) when a golden or `.assets/lazer` is missing.

use crate::common::{read_json, root};
use osu_app::lazer_play::PlayMenus;
use osu_app::play_keys::{RetryHold, RETRY_FADE_OUT_MS, RETRY_HOLD_MS, RETRY_RELEASE_HOLD_MS};
use osu_app::sounds::plan::Builtin;
use osu_audio::fail::{frequency, low_pass_cutoff, DURATION_MS, FILTER_Q, HIGH_PASS_CUTOFF, LOW_PASS_END_CUTOFF, MAX_LOW_PASS_CUTOFF, VOLUME};
use osu_audio::{AudioConfig, AudioEngine, FakeAudioDevice, FakeDeviceConfig};
use osu_lazer::overlay::PlayInfo;
use osu_lazer::results::hotkey_retry::HotkeyRetryOverlay;
use osu_lazer::track_audio::TrackAudio;
use osu_render::FontStore;
use osu_ui::Tree;
use serde_json::Value;

fn golden(rel: &str) -> Option<Value> {
    let p = root().join(rel);
    if !p.exists() {
        skipped!("{} is missing (see this file's header)", p.display());
        return None;
    }
    Some(read_json(&p))
}

fn series(g: &Value, name: &str) -> Vec<(f64, f64)> {
    g["probes"]
        .as_array()
        .expect("probes")
        .iter()
        .filter(|p| p["name"] == name)
        .map(|p| (p["t"].as_f64().expect("t"), p["value"].as_f64().expect("value")))
        .collect()
}

fn trace_samples(g: &Value, needle: &str) -> Vec<Value> {
    g["trace"]
        .as_array()
        .expect("trace")
        .iter()
        .filter(|e| e["kind"] == "sample" && e["name"].as_str().is_some_and(|n| n.contains(needle)))
        .cloned()
        .collect()
}

/// Pulls `callbacks` fake-device buffers and returns the peak absolute sample.
fn render_peak(dev: &mut FakeAudioDevice, callbacks: usize) -> f32 {
    let mut peak = 0.0f32;
    for _ in 0..callbacks {
        for s in dev.step() {
            peak = peak.max(s.abs());
        }
    }
    peak
}

fn menus() -> Option<(PlayMenus, AudioEngine, FakeAudioDevice)> {
    let assets = osu_app::skin::asset_dir()?;
    let (audio, dev) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
    Some((PlayMenus::new(FontStore::new(100.0), &assets, [1366.0, 768.0], None, None), audio, dev))
}

#[test]
fn the_fail_tape_matches_the_oracle_probe() {
    let Some(g) = golden("reference/golden/break-fail/break-fail-audio.json") else { return };
    assert_eq!(g["duration_ms"].as_f64().unwrap(), DURATION_MS, "FailAnimationContainer.duration");
    assert_eq!(g["fail_volume"].as_f64().unwrap(), f64::from(VOLUME), "volumeAdjustment");
    assert_eq!(g["track_freq_initial"].as_f64().unwrap(), 1.0);
    assert_eq!(g["highpass_target"].as_i64().unwrap(), i64::from(HIGH_PASS_CUTOFF));
    assert_eq!(g["lowpass_target"].as_i64().unwrap(), i64::from(LOW_PASS_END_CUTOFF));
    assert_eq!(g["max_lowpass_cutoff"].as_i64().unwrap(), i64::from(MAX_LOW_PASS_CUTOFF));
    assert_eq!(g["lowpass_initial"].as_i64().unwrap(), i64::from(MAX_LOW_PASS_CUTOFF), "a low-pass starts detached at the maximum");
    assert_eq!(g["highpass_initial"].as_i64().unwrap(), 1, "AudioFilter.getInitialCutoff(HighPass)");
    // lazer's fQ is the float 0.7; ours is the double 0.7.
    assert!((g["filter_q"].as_f64().unwrap() - FILTER_Q).abs() < 1e-6, "filter Q: lazer {}, ours {FILTER_Q}", g["filter_q"]);

    for (t, want) in series(&g, "fail_frequency") {
        let ours = frequency(t);
        assert!((ours - want).abs() < 1e-12, "frequency at {t} ms: ours {ours}, lazer {want}");
    }
    for (t, want) in series(&g, "fail_lowpass_cutoff") {
        assert_eq!(f64::from(low_pass_cutoff(t)), want, "low-pass cutoff at {t} ms");
    }
    // The pause loop's fades, as our easings evaluate them (the transition itself is the probe's header).
    assert_eq!(g["transition_ms"].as_f64().unwrap(), 200.0);
    for (t, want) in series(&g, "pause_loop_volume_in") {
        let ours = osu_ui::Easing::InQuint.apply((t / 200.0).clamp(0.0, 1.0));
        assert!((ours - want).abs() < 1e-12, "pause-loop fade-in at {t} ms: ours {ours}, lazer {want}");
    }
    for (t, want) in series(&g, "pause_loop_volume_out") {
        let ours = 1.0 - osu_ui::Easing::OutQuad.apply((t / 200.0).clamp(0.0, 1.0));
        assert!((ours - want).abs() < 1e-12, "pause-loop fade-out at {t} ms: ours {ours}, lazer {want}");
    }
}

#[test]
fn the_fail_sound_plays_once_like_the_oracle_traces() {
    for rel in ["reference/golden/ui/events/esc-fail.json", "reference/golden/combo-break/on.json"] {
        let Some(g) = golden(rel) else { return };
        let plays = trace_samples(&g, "failsound");
        assert_eq!(plays.len(), 1, "{rel}: lazer plays the fail sound once: {plays:?}");
        assert_eq!(plays[0]["name"], "Gameplay/Argon/failsound", "{rel}");
        assert_eq!(plays[0]["volume"].as_f64().unwrap(), 1.0, "{rel}");
        assert_eq!(plays[0]["frequency"].as_f64().unwrap(), 1.0, "{rel}");
        assert_eq!(plays[0]["looping"], false, "{rel}");
    }
    // Ours: the Argon skin answers the `Gameplay/failsound` lookup with that same resource name, and playing it
    // through `PlayMenus` (as `App` does at the fail) makes sound in the fake device.
    assert_eq!(Builtin::Argon.resource_names("Gameplay/failsound")[0], "Gameplay/Argon/failsound");
    let Some((mut m, audio, mut dev)) = menus() else {
        skipped!("lazer's extracted resources are missing");
        return;
    };
    assert_eq!(render_peak(&mut dev, 5), 0.0, "silent before the fail sound");
    m.play_sample(&audio, "Gameplay/Argon/failsound");
    let peak = render_peak(&mut dev, 100);
    assert!(peak > 0.05, "ours plays Gameplay/Argon/failsound audibly (peak {peak})");
}

#[test]
fn the_retry_hold_matches_the_oracle_probe() {
    let Some(g) = golden("reference/golden/break-fail/break-fail-audio.json") else { return };
    assert_eq!(g["hold_delay_default_ms"].as_f64().unwrap(), RETRY_HOLD_MS, "UIHoldActivationDelay default");
    assert_eq!(g["release_hold_ms"].as_f64().unwrap(), RETRY_RELEASE_HOLD_MS);
    assert_eq!(g["fadeout_delay_ms"].as_f64().unwrap(), RETRY_FADE_OUT_MS);
    assert_eq!(g["final_fill_alpha"].as_f64().unwrap(), 1.0, "HotkeyRetryOverlay's finalFillAlpha");
    let hold = g["hold_delay_default_ms"].as_f64().unwrap();

    // Held: Out over the hold delay, firing at its end.
    let mut h = RetryHold::default();
    h.press(0.0, hold);
    for (t, want) in series(&g, "retry_progress") {
        let ours = h.progress_with(t, hold);
        assert!((ours - want).abs() < 1e-12, "hold progress at {t} ms: ours {ours}, lazer {want}");
    }
    assert!(!h.fired_with(hold - 0.1, hold), "not fired before the delay");
    assert!(h.fired_with(hold, hold), "fired at the delay, as the probe's progress reaches 1");

    // Released halfway: the level holds for the release hold, then drains InSine; the track and sample volume follow 1 - progress.
    let released_at = g["released_at_ms"].as_f64().unwrap();
    let mut h = RetryHold::default();
    h.press(0.0, hold);
    h.release_with(released_at, hold);
    assert!((h.progress_with(released_at, hold) - g["progress_at_release"].as_f64().unwrap()).abs() < 1e-12);
    for (dt, want) in series(&g, "retry_progress_after_release") {
        let ours = h.progress_with(released_at + dt, hold);
        assert!((ours - want).abs() < 1e-12, "after release at +{dt} ms: ours {ours}, lazer {want}");
    }
    let mut fx = TrackAudio::default();
    for (dt, want) in series(&g, "retry_audio_volume_after_release") {
        fx.set_hold_progress(Some(h.progress_with(released_at + dt, hold)));
        let ours = f64::from(fx.fx().volume);
        assert!((ours - want).abs() < 1e-6, "hold audio volume at +{dt} ms: ours {ours}, lazer {want}");
        assert!((fx.hold_volume() - want).abs() < 1e-12, "the samples' hold volume at +{dt} ms");
    }

    // Re-pressed mid-drain: from the level reached, over the rest of the delay.
    let repress_at = released_at + RETRY_RELEASE_HOLD_MS + RETRY_FADE_OUT_MS / 2.0;
    let mut h = RetryHold::default();
    h.press(0.0, hold);
    h.release_with(released_at, hold);
    let level = h.progress_with(repress_at, hold);
    assert!((level - g["repress_level"].as_f64().unwrap()).abs() < 1e-12, "level at the re-press");
    h.press(repress_at, hold);
    for (dt, want) in series(&g, "retry_progress_repress") {
        let ours = h.progress_with(repress_at + dt, hold);
        assert!((ours - want).abs() < 1e-12, "re-press progress at +{dt} ms: ours {ours}, lazer {want}");
    }

    // The black box's alpha is the progress (finalFillAlpha 1).
    let mut tree = Tree::new();
    let root = tree.root();
    let overlay = HotkeyRetryOverlay::add(&mut tree, root);
    let holder = overlay.root;
    let box_node = tree.node(holder).children[0];
    for p in [0.0, 0.4375, 0.75, 1.0] {
        overlay.set_progress(&mut tree, p);
        assert!((f64::from(tree.node(box_node).alpha) - p).abs() < 1e-6, "box alpha at progress {p}");
    }
}

#[test]
fn the_pause_loop_starts_and_stops_with_the_menu_overlays() {
    let Some(g) = golden("reference/golden/ui/events/esc-pause.json") else { return };
    // Lazer: the loop plays (looping) at each PopIn, the overlay visible times the Escapes press.
    let loop_times: Vec<f64> = trace_samples(&g, "pause-loop").iter().map(|e| e["t"].as_f64().unwrap()).collect();
    let shown: Vec<f64> = g["trace"]
        .as_array()
        .expect("trace")
        .iter()
        .filter(|e| e["kind"] == "overlay" && e["state"] == "visible" && e["drawable"]["type"] == "PauseOverlay")
        .map(|e| e["t"].as_f64().unwrap())
        .collect();
    assert_eq!(loop_times, shown, "lazer starts the pause loop exactly when the pause overlay shows");

    let Some((mut m, audio, mut dev)) = menus() else {
        skipped!("lazer's extracted resources are missing");
        return;
    };
    let _ = render_peak(&mut dev, 3);
    m.show_pause(0, PlayInfo { progress: None, accuracy: None });
    // The fade-in (InQuint over the probe's 200 ms) is nearly silent at first, then the loop is audible.
    let _ = m.frame(&audio);
    let early = render_peak(&mut dev, 20);
    std::thread::sleep(std::time::Duration::from_millis(260));
    let _ = m.frame(&audio);
    let settled = render_peak(&mut dev, 40);
    assert!(settled > 0.02, "ours plays the pause loop while the pause overlay is up (peak {settled}, early {early})");
    assert!(settled > early * 4.0, "ours fades the loop in (early {early}, settled {settled})");

    // Hiding fades it out over the same 200 ms and stops it: silence afterwards.
    m.hide_all();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let _ = m.frame(&audio);
    let _ = m.frame(&audio);
    let _ = render_peak(&mut dev, 30); // audio already queued ahead of the stop
    let after = render_peak(&mut dev, 60);
    assert_eq!(after, 0.0, "ours stops the pause loop after the fade-out (peak {after})");

    // The fail overlay has the same loop in lazer (esc-fail: pause-loop at the FailOverlay's PopIn).
    let Some(f) = golden("reference/golden/ui/events/esc-fail.json") else { return };
    let fail_loops: Vec<f64> = trace_samples(&f, "pause-loop").iter().map(|e| e["t"].as_f64().unwrap()).collect();
    assert_eq!(fail_loops, vec![8000.0], "lazer starts the loop at the FailOverlay's PopIn (esc-fail)");
    m.show_fail(0, PlayInfo { progress: None, accuracy: None });
    let _ = m.frame(&audio);
    std::thread::sleep(std::time::Duration::from_millis(260));
    let _ = m.frame(&audio);
    let fail_peak = render_peak(&mut dev, 40);
    assert!(fail_peak > 0.02, "ours plays the pause loop on the fail overlay too (peak {fail_peak})");
}
