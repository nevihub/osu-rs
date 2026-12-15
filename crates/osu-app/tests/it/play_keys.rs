use osu_app::play_keys::*;
use osu_app::settings::FrameLimit;
use osu_menu::PlayOptions;

// lazer: HoldToConfirmContainer.BeginConfirm / AbortConfirm
#[test]
fn a_press_during_the_release_drain_goes_on_from_the_level_reached() {
    let mut h = RetryHold::default();
    h.press(0.0, RETRY_HOLD_MS);
    h.release_with(100.0, 200.0);
    let at_release = h.progress_with(100.0, 200.0);
    // still inside the 200 ms of black after the release: the level is where it was
    h.press(250.0, RETRY_HOLD_MS);
    assert!((h.progress_with(250.0, 200.0) - at_release).abs() < 1e-9);
    assert!(matches!(h, RetryHold::Holding { from, .. } if (from - at_release).abs() < 1e-9));
    // the rest takes `delay * (1 - progress)`, not the whole delay
    let rest = 200.0 * (1.0 - at_release);
    assert!(!h.fired_with(250.0 + rest - 1.0, 200.0));
    assert!(h.fired_with(250.0 + rest, 200.0));
    // pressed halfway down the fade-out: starts from the faded level
    let mut h = RetryHold::default();
    h.press(0.0, RETRY_HOLD_MS);
    h.release_with(100.0, 200.0);
    let mid = 100.0 + RETRY_RELEASE_HOLD_MS + RETRY_FADE_OUT_MS / 2.0;
    let level = h.progress_with(mid, 200.0);
    assert!(level > 0.0 && level < h.progress_with(100.0, 200.0));
    h.press(mid, RETRY_HOLD_MS);
    assert!((h.progress_with(mid, 200.0) - level).abs() < 1e-9);
    // a fresh press from idle still takes the whole delay
    let mut h = RetryHold::default();
    h.press(0.0, RETRY_HOLD_MS);
    assert!(!h.fired_with(199.0, 200.0));
    assert!(h.fired_with(200.0, 200.0));
}



#[test]
fn the_players_own_hold_time_is_used() {
    let mut h = RetryHold::default();
    h.press(0.0, RETRY_HOLD_MS);
    assert!((h.progress_with(100.0, 400.0) - 0.4375).abs() < 1e-12);
    assert!(!h.fired_with(399.0, 400.0));
    assert!(h.fired_with(400.0, 400.0));
    let mut z = RetryHold::default();
    z.press(10.0, 0.0);
    assert_eq!(z.progress_with(10.0, 0.0), 1.0);
    assert!(z.fired_with(10.0, 0.0), "a delay of 0 fires at once");
}

// lazer: HoldToConfirmContainer.BeginConfirm transforms to 1 over `UIHoldActivationDelay * (1 - progress)`: the
// re-press continues from the level the player's own delay (400 here, not the 200 default) had reached.
#[test]
fn a_repress_continues_from_the_level_the_players_delay_reached() {
    let mut h = RetryHold::default();
    h.press(0.0, 400.0);
    h.release_with(100.0, 400.0);
    let level = h.progress_with(100.0, 400.0);
    assert!((level - 0.4375).abs() < 1e-12, "ease_out(100/400) is 0.4375, got {level}");
    h.press(100.0, 400.0);
    assert!(
        (h.progress_with(100.0, 400.0) - level).abs() < 1e-12,
        "the re-press starts at {}, not the level the fixed 200 ms reached",
        h.progress_with(100.0, 400.0)
    );
    // and the rest takes the player's delay scaled by what is left, not the fixed one
    let rest = 400.0 * (1.0 - level);
    assert!(!h.fired_with(100.0 + rest - 1.0, 400.0));
    assert!(h.fired_with(100.0 + rest, 400.0));
}

#[test]
fn a_hold_fires_after_the_delay_and_not_before() {
    let mut h = RetryHold::default();
    h.press(1000.0, RETRY_HOLD_MS);
    assert!(!h.fired(1100.0));
    assert!(!h.fired(1199.9));
    assert!(h.fired(1200.0));
    assert!(!h.active(), "the hold is over once it fired");
    assert!(!h.fired(1300.0), "fires once");
}

#[test]
fn the_fade_follows_the_ease_out_curve() {
    let mut h = RetryHold::default();
    h.press(0.0, RETRY_HOLD_MS);
    assert_eq!(h.progress(0.0), 0.0);
    // Easing.Out at half time is 0.75.
    assert!((h.progress(100.0) - 0.75).abs() < 1e-12);
    assert!((h.progress(200.0) - 1.0).abs() < 1e-12);
}

#[test]
fn letting_go_early_cancels_and_the_fade_goes_out_later() {
    let mut h = RetryHold::default();
    h.press(0.0, RETRY_HOLD_MS);
    h.release(100.0);
    assert!(!h.fired(150.0), "no restart after an early release");
    // It stays for 200 ms, then fades out over 200 ms.
    assert!((h.progress(299.0) - 0.75).abs() < 1e-12);
    assert!(h.progress(400.0) < 0.75 && h.progress(400.0) > 0.0);
    assert!(h.progress(500.0).abs() < 1e-9);
    assert!(!h.fired(450.0) && h.active());
    assert!(!h.fired(500.0) && !h.active());
}

#[test]
fn a_release_without_a_press_does_nothing() {
    let mut h = RetryHold::default();
    h.release(5.0);
    assert!(!h.active());
    h.press(0.0, RETRY_HOLD_MS);
    h.press(50.0, RETRY_HOLD_MS);
    assert!(h.fired(200.0), "a second press does not restart the hold");
}

#[test]
fn skip_goes_to_one_second_before_the_gameplay_start() {
    // First object at 5000 ms with a 600 ms preempt: gameplay starts at 3000, the skip lands on 2000.
    assert_eq!(skip_target(Some((5000.0, 600.0)), -2000.0), Some(2000.0));
    // A slow approach rate (preempt 1800 ms, still under 2000) behaves the same; 2400 ms moves it.
    assert_eq!(skip_target(Some((10_000.0, 2400.0)), 0.0), Some(6600.0));
    // Already close: nothing to skip, also exactly on the target.
    assert_eq!(skip_target(Some((5000.0, 600.0)), 2000.0), None);
    assert_eq!(skip_target(Some((5000.0, 600.0)), 4000.0), None);
    // A first object that starts right away has no intro.
    assert_eq!(skip_target(Some((1500.0, 600.0)), -500.0), None);
    assert_eq!(skip_target(None, 0.0), None);
}

// lazer: MasterGameplayClockContainer.Skip: the target is GameplayStartTime - 1000 whatever the storyboard's start is, except
// the double skip for a clock start before -10000 (storyboards with very long intros): first to 0, then the full skip.
#[test]
fn a_storyboard_start_moves_the_clock_not_the_skip_target() {
    let first = Some((20_000.0, 600.0));
    assert_eq!(skip_target_from(first, -3000.0, -3000.0), Some(17_000.0));
    assert_eq!(skip_target_from(first, -12_000.0, -12_000.0), Some(0.0));
    assert_eq!(skip_target_from(first, 0.0, -12_000.0), Some(17_000.0));
    // a target of 6000 or less goes straight there
    assert_eq!(skip_target_from(Some((8000.0, 600.0)), -12_000.0, -12_000.0), Some(5000.0));
}

// lazer: PlayerLoader.prepareNewPlayer (`AutomaticallySkipIntro |= QuickRestart`), Player.StartGameplay
// (`SkipWhenReady`), MasterGameplayClockContainer.Skip: a quick restart lands on the skip target, a normal
// restart (the pause/fail menu Retry buttons, `Player.Restart()`) shows the intro from the lead-in.
#[test]
fn a_quick_restart_skips_a_long_intro_but_a_normal_restart_shows_it() {
    // First object at 20 s, preempt 1200 ms: gameplay starts at 18 s, the skip lands a second before, at 17 s,
    // and the lead-in of such a map is 0.
    let long_intro = Some((20_000.0, 1200.0));
    assert_eq!(restart_start_time(long_intro, 0.0, true), 17_000.0);
    assert_eq!(restart_start_time(long_intro, 0.0, false), 0.0);
    // No skippable intro: the first object comes too early (gameplay start -500, target -1500, lead-in -500),
    // so even a quick restart starts at the lead-in, as does a map with no objects.
    assert_eq!(restart_start_time(Some((1500.0, 600.0)), -500.0, true), -500.0);
    assert_eq!(restart_start_time(None, 0.0, true), 0.0);
    // Exactly on the target there is nothing to skip.
    assert_eq!(restart_start_time(Some((5000.0, 600.0)), 2000.0, true), 2000.0);
}

#[test]
fn the_frame_limit_cycles_through_the_panels_list() {
    let mut l = FrameLimit::CHOICES[0];
    let mut seen = vec![l];
    for _ in 0..FrameLimit::CHOICES.len() {
        l = next_frame_limit(l);
        seen.push(l);
    }
    assert_eq!(seen.first(), seen.last(), "comes back round");
    assert_eq!(&seen[..FrameLimit::CHOICES.len()], &FrameLimit::CHOICES[..]);
    assert_eq!(next_frame_limit(FrameLimit::Fps(144)), FrameLimit::CHOICES[0], "a value not in the list starts the cycle");
}

#[test]
fn mod_hotkeys_toggle_like_the_icons() {
    let mut o = PlayOptions::default();
    assert!(toggle_mod(&mut o, ModKey::Easy));
    assert!(o.easy);
    assert!(toggle_mod(&mut o, ModKey::HardRock));
    assert!(o.hard_rock && !o.easy);
    assert!(toggle_mod(&mut o, ModKey::Hidden) && o.hidden);
    assert!(toggle_mod(&mut o, ModKey::Double));
    assert_eq!(o.speed, 1.5);
    assert!(toggle_mod(&mut o, ModKey::Half));
    assert_eq!(o.speed, 0.75);
    assert!(toggle_mod(&mut o, ModKey::Half));
    assert_eq!(o.speed, 1.0);
    assert!(toggle_mod(&mut o, ModKey::Auto) && o.auto);
    assert!(toggle_mod(&mut o, ModKey::NoFail) && o.no_fail);
    assert!(toggle_mod(&mut o, ModKey::SuddenDeath) && o.sudden_death && !o.no_fail);
    assert!(toggle_mod(&mut o, ModKey::Flashlight) && o.flashlight);
    assert!(toggle_mod(&mut o, ModKey::Relax) && o.assist.relax && !o.auto, "Relax turns Auto off (lazer: ModRelax)");
    assert!(toggle_mod(&mut o, ModKey::Autopilot) && o.assist.autopilot && !o.assist.relax);
    assert!(toggle_mod(&mut o, ModKey::SpunOut) && o.assist.spun_out && !o.assist.autopilot);
    let before = o;
    assert!(!toggle_mod(&mut o, ModKey::ScoreV2));
    assert_eq!(o, before);
}
