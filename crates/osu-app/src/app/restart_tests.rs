use super::{beatmap_toggles_differ, fail_sweep_live_at, overlay_retry_key, pause_cooldown_active_at, results_due, results_key, scorable_after_restart, tick_retry_hold, PlayPhase, ResultsKey, RESULTS_OPEN_MS};
use std::time::Duration;
use crate::settings::Controls;
use winit::keyboard::KeyCode;

#[test]
fn detach_audio_cleanup_stops_pause_and_fountain_loops() {
    use osu_audio::{AudioConfig, AudioEngine, FakeDeviceConfig};
    use osu_lazer::{overlay::PlayInfo, star_fountain::FountainSound};
    use osu_render::FontStore;

    let assets = crate::skin::asset_dir().expect("lazer assets");
    let (audio, mut dev) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
    let mut menus = crate::lazer_play::PlayMenus::new(FontStore::new(100.0), &assets, [1366.0, 768.0], None, None);
    let mut fountain = crate::fountain_audio::FountainAudio::default();
    fountain.load_for_skin(&audio, Some("Argon"));
    menus.show_pause(0, PlayInfo { progress: None, accuracy: None });
    menus.frame(&audio);
    fountain.apply(&audio, &[FountainSound::LoopStart]);
    dev.step();
    assert_eq!(audio.stats().active_loops, 2);

    super::stop_overlay_loops(&audio, Some(&mut menus), &mut fountain);
    // Let the normal 8 ms loop fade finish before inspecting the mix.
    dev.step();
    assert_eq!(audio.stats().active_loops, 0);
}

#[test]
fn winit_stamps_are_no_input_reading_so_the_latency_parts_are_unavailable() {
    use crate::probe::Path;
    use osu_audio::HitStamps;
    assert_eq!(super::hit_stamps(Path::Raw, 1_000, 2_000), HitStamps { input_qpc: 1_000, seen_qpc: 2_000 });
    let w = super::hit_stamps(Path::Winit, 1_000, 2_000);
    // zero stamps are "not known" to the recorder (osu-audio: a_hit_without_stamps_has_no_input_game_or_total)
    assert_eq!(w, HitStamps::default());
}

#[test]
fn stable_controls_keep_todays_results_and_overlay_keys() {
    let q = KeyCode::Backquote;
    assert_eq!(results_key(Controls::Stable, KeyCode::Escape, q), Some(ResultsKey::Back));
    assert_eq!(results_key(Controls::Stable, KeyCode::Enter, q), Some(ResultsKey::Back));
    assert_eq!(results_key(Controls::Stable, KeyCode::KeyR, q), Some(ResultsKey::Retry));
    assert_eq!(results_key(Controls::Stable, q, q), None);
    assert!(overlay_retry_key(Controls::Stable));
}

#[test]
fn lazer_controls_follow_lazers_results_and_overlay_keys() {
    let q = KeyCode::Backquote;
    assert_eq!(results_key(Controls::Lazer, KeyCode::Escape, q), Some(ResultsKey::Back));
    assert_eq!(results_key(Controls::Lazer, KeyCode::Enter, q), None);
    assert_eq!(results_key(Controls::Lazer, KeyCode::KeyR, q), None);
    assert_eq!(results_key(Controls::Lazer, q, q), Some(ResultsKey::RetryHold));
    assert!(!overlay_retry_key(Controls::Lazer));
}

#[test]
fn a_failed_play_never_opens_the_results() {
    let end = 10_000.0;
    let t = end + RESULTS_OPEN_MS;
    assert!(results_due(true, false, false, t, end, 1.0));
    assert!(!results_due(true, false, true, t, end, 1.0), "failed on the last object: fail screen only");
    assert!(!results_due(true, true, false, t, end, 1.0));
    assert!(!results_due(true, false, false, t - 1.0, end, 1.0));
    assert!(!results_due(false, false, false, t, end, 1.0));
    // At 1.5x the same real time is 1.5 times the map time.
    assert!(!results_due(true, false, false, t, end, 1.5));
    assert!(results_due(true, false, false, end + RESULTS_OPEN_MS * 1.5, end, 1.5));
}

#[test]
fn quick_retry_stays_live_during_the_fail_sweep_only() {
    let ms = Duration::from_millis;
    assert!(fail_sweep_live_at(PlayPhase::Fail, Some(ms(0))));
    assert!(fail_sweep_live_at(PlayPhase::Fail, Some(ms(2499))));
    assert!(!fail_sweep_live_at(PlayPhase::Fail, Some(ms(2500))), "the clock has stopped, the fail overlay is up");
    assert!(!fail_sweep_live_at(PlayPhase::Fail, None), "the stable look has no sweep");
    assert!(!fail_sweep_live_at(PlayPhase::Play, Some(ms(10))));
    // the hold fires through `tick_retry_hold` while the sweep is live, and is dropped when it is not
    let mut hold = crate::play_keys::RetryHold::default();
    hold.press(0.0, crate::settings::hold_delay());
    assert!(tick_retry_hold(&mut hold, true, crate::settings::hold_delay() + 1.0));
    hold.press(0.0, crate::settings::hold_delay());
    assert!(!tick_retry_hold(&mut hold, false, 10_000.0));
    assert!(!hold.active());
}

/// lazer: Player binds `BeatmapSkins` / `BeatmapColours` / `BeatmapHitsounds` live to the play's skin container:
/// a play prepared at `Prepare` with any of them different from now is made again at `Start`.
#[test]
fn any_moved_beatmap_toggle_remakes_the_prepared_play() {
    let built = (true, true, true);
    assert!(!beatmap_toggles_differ(built, built), "nothing moved: the prepared play stands");
    assert!(beatmap_toggles_differ(built, (false, true, true)), "BeatmapSkins moved");
    assert!(beatmap_toggles_differ(built, (true, false, true)), "BeatmapColours moved");
    assert!(beatmap_toggles_differ(built, (true, true, false)), "BeatmapHitsounds moved");
    assert!(beatmap_toggles_differ((false, false, false), built), "toggles turned on after Prepare count too");
}

#[test]
fn the_pause_cooldown_lasts_1s_of_gameplay_and_only_while_playing() {
    // lazer: Player.PauseCooldownActive in gameplay time: paused time does not count, because the
    // clock stands still while paused, so `now` here is the gameplay time after resuming.
    assert!(!pause_cooldown_active_at(true, None, 0.0));
    assert!(pause_cooldown_active_at(true, Some(5000.0), 5000.0));
    assert!(pause_cooldown_active_at(true, Some(5000.0), 5999.0));
    assert!(!pause_cooldown_active_at(true, Some(5000.0), 6000.0), "exactly 1 s later the pause is allowed again");
    assert!(!pause_cooldown_active_at(false, Some(5000.0), 5000.0), "no cooldown outside the Playing state (break, replay, failed)");
}

#[test]
fn restart_after_speed_change_is_not_scorable() {
    assert!(scorable_after_restart(true, 1.0, 1.0));
    assert!(!scorable_after_restart(true, 1.25, 1.0));
    assert!(scorable_after_restart(true, 1.5, 1.5));
    assert!(!scorable_after_restart(false, 1.0, 1.0));
}
