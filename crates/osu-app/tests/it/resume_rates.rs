use super::*;

/// lazer: `MasterGameplayClockContainer.addAdjustmentsToTrack` adds the replay's `UserPlaybackRate` as Frequency beside
/// the mods' adjustments, so changing replay playback speed changes pitch too (and does not replace the mod's speed).
#[test]
fn replay_playback_speed_is_frequency_on_top_of_mod_speed() {
    let (mut app, _dev) = watch_missed_circle();
    app.key(KeyCode::ShiftLeft, true, false);
    assert_eq!(app.rate, 2.0);
    assert_eq!(app.audio.speed_mode(), SpeedMode::Resample, "plain replay 2x follows with pitch");
    app.key(KeyCode::ShiftLeft, false, false);
    assert_eq!(app.rate, 1.0);
    assert_eq!(app.audio.speed_mode(), SpeedMode::PreservePitch);

    // Double Time keeps its Tempo 1.5; the user's 2x rate adds Frequency 2 (total 3x, pitch 2x).
    let (mut app, _dev) = test_app_with_mods(ONE_CIRCLE_AT_10S, Mods::from_codes("DT").unwrap());
    app.args.extras = crate::mod_extras::ModExtras::default();
    app.watch.replay = Some(Replay::from_frames(&app.pf.map, &[]));
    app.rate = 1.5;
    app.judge.set_rate(1.5);
    app.audio.try_set_rate(1.5).unwrap();
    app.audio.set_speed_mode(app.args.extras.speed_mode(1.5)).unwrap();
    assert_eq!(app.audio.speed_mode(), SpeedMode::PreservePitch);
    app.set_replay_user_rate(2.0);
    assert_eq!(app.rate, 3.0);
    assert_eq!(app.replay_user_rate(), 2.0);
    assert_eq!(app.audio.speed_mode(), SpeedMode::PitchShifted(2000));
}

#[test]
fn f6_during_fast_forward_restores_the_exact_recorded_speed() {
    let (mut app, _dev) = watch_missed_circle();
    waited_analysis(&mut app);
    // Valid mod speeds passed through --rate and saved scores need not be multiples of 0.01; the
    // replay's user playback rate starts at 1.0 and fast-forward doubles that, not the total rate.
    app.args.mods.rate = 1.125;
    app.rate = 1.125;
    app.judge.set_rate(app.rate);
    app.audio.try_set_rate(app.rate).unwrap();
    app.key(KeyCode::ShiftLeft, true, false);
    assert_eq!(app.rate, 2.25);
    assert_eq!(app.replay_user_rate(), 2.0);
    app.key(KeyCode::F6, true, false);
    assert_eq!(app.rate, 1.125);
    assert!(app.watch.replay.is_none() && app.section.range().is_some());
    assert!(app.watch.before_fast_forward.is_none());
}

/// lazer: `MasterGameplayClockContainer.addAdjustmentsToTrack` adds `UserPlaybackRate` as Frequency beside the
/// mods' adjustments, so a replay's 0.05x normal speed and 1.75x DT at 2x (3.5x) are not clamped to the
/// practice speed limits (0.25..3.0), and Shift doubles the user rate rather than the combined rate.
#[test]
fn replay_user_playback_rate_applies_independently_on_top_of_mod_speed() {
    let (mut app, _dev) = watch_missed_circle();
    app.set_replay_user_rate(0.05);
    assert_eq!(app.rate, 0.05);
    assert_eq!(app.replay_user_rate(), 0.05);
    assert_eq!(app.audio.speed_mode(), SpeedMode::Resample, "normal slow replay follows the speed with pitch");
    app.key(KeyCode::ShiftLeft, true, false);
    assert_eq!(app.rate, 0.10, "fast-forward doubles the user rate, not the clamped total");
    assert_eq!(app.replay_user_rate(), 0.10);
    app.key(KeyCode::ShiftLeft, false, false);
    assert_eq!(app.rate, 0.05);
    assert_eq!(app.replay_user_rate(), 0.05);

    let mut mods = Mods::from_codes("DT").unwrap();
    mods.rate = 1.75;
    let (mut app, _dev) = test_app_with_mods(ONE_CIRCLE_AT_10S, mods);
    app.args.extras = crate::mod_extras::ModExtras::default();
    app.watch.replay = Some(Replay::from_frames(&app.pf.map, &[]));
    app.rate = 1.75;
    app.judge.set_rate(1.75);
    app.audio.try_set_rate(1.75).unwrap();
    app.audio.set_speed_mode(app.args.extras.speed_mode(1.75)).unwrap();
    app.key(KeyCode::ShiftLeft, true, false);
    assert_eq!(app.rate, 3.5, "1.75x DT at user 2x is 3.5x, not clamped to 3");
    assert_eq!(app.replay_user_rate(), 2.0);
    assert_eq!(app.audio.speed_mode(), SpeedMode::PitchShifted(2000));
    app.key(KeyCode::ShiftLeft, false, false);
    assert_eq!(app.rate, 1.75);
    assert_eq!(app.replay_user_rate(), 1.0);
    app.set_replay_user_rate(2.0);
    assert_eq!(app.rate, 3.5);
    assert_eq!(app.replay_user_rate(), 2.0);
    assert_eq!(app.audio.speed_mode(), SpeedMode::PitchShifted(2000));
}

#[test]
fn practising_a_mistake_drops_a_replay_only_slow_rate() {
    let (mut app, _dev) = watch_missed_circle();
    waited_analysis(&mut app);
    app.set_replay_user_rate(0.05);
    app.key(KeyCode::F6, true, false);
    assert!(app.watch.replay.is_none() && app.section.range().is_some());
    assert_eq!(app.rate, 1.0);
    assert_eq!(app.audio.speed_mode(), SpeedMode::PreservePitch);
}

#[test]
fn practice_speed_limits_are_unchanged() {
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    app.set_rate(0.05);
    assert_eq!(app.rate, 0.25);
    app.set_rate(4.0);
    assert_eq!(app.rate, 3.0);
}
