//! The pure parts of the stable-style play keys: hold to retry, skipping the intro, the frame-limiter cycle and the
//! mod select hotkeys. The window code in `app.rs` and `menu_screen.rs` only calls these.

use crate::settings::FrameLimit;
use osu_menu::PlayOptions;
use winit::keyboard::KeyCode;

// ---- hold to retry ----------------------------------------------------------------------------------------------

/// How long the quick-retry key is held before the play restarts, in ms.
/// lazer: `OsuSetting.UIHoldActivationDelay` default 200 (range 0 to 500); `HoldToConfirmContainer`.
pub const RETRY_HOLD_MS: f64 = 200.0;
/// After a release the black stays this long, then fades out over the same time.
/// lazer: `HoldToConfirmContainer.AbortConfirm` (`Delay(200)`, then `fadeout_delay` = 200 with `Easing.InSine`).
pub const RETRY_RELEASE_HOLD_MS: f64 = 200.0;
pub const RETRY_FADE_OUT_MS: f64 = 200.0;

/// lazer: `Easing.Out` (quad).
fn ease_out(t: f64) -> f64 {
    osu_ui::Easing::Out.apply(t.clamp(0.0, 1.0))
}

/// lazer: `Easing.InSine`.
fn ease_in_sine(t: f64) -> f64 {
    osu_ui::Easing::InSine.apply(t.clamp(0.0, 1.0))
}

/// The black fade of a held quick-retry key (lazer: `HotkeyRetryOverlay`; stable shows the same kind of fade). Times
/// are in ms on any steady clock.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum RetryHold {
    #[default]
    Idle,
    /// Held since `since`; `from` is where the fade stood when the hold began (0, or the drain's level after a quick re-press).
    Holding { since: f64, from: f64 },
    /// Let go early at `at`, when the fade stood at `progress`.
    Released { at: f64, progress: f64 },
}

/// What the pause key does when it goes down in a live play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseKeyAction {
    /// The hold starts and the pause comes when `UIHoldActivationDelay` has passed with the key still down (`BeginConfirm`).
    BeginHold,
    /// The pause comes at once (`Confirm`).
    Immediate,
}

/// lazer: `HoldForMenuButton.HoldButton.OnPressed` (`GlobalAction.Back` and `PauseGameplay`): with `AlwaysRequireHoldingForPause` the press
/// begins the hold, otherwise it confirms at once.
pub fn pause_key_action(require_hold: bool) -> PauseKeyAction {
    if require_hold { PauseKeyAction::BeginHold } else { PauseKeyAction::Immediate }
}

impl RetryHold {
    /// The key went down (a repeat is the caller's to ignore), with the player's own hold time (`UIHoldActivationDelay`).
    // lazer: HoldToConfirmContainer.BeginConfirm: `TransformBindableTo(progress, 1, delay * (1 - progress), Easing.Out)` replaces the
    // drain's transforms, so a press during the release's black or fade-out goes on from the level it has reached,
    // measured over the player's delay, not the fixed default.
    pub fn press(&mut self, now: f64, hold_ms: f64) {
        if !matches!(self, RetryHold::Holding { .. }) {
            let from = self.progress_with(now, hold_ms);
            *self = RetryHold::Holding { since: now, from };
        }
    }

    /// The key went up.
    pub fn release(&mut self, now: f64) {
        self.release_with(now, RETRY_HOLD_MS);
    }

    /// [`release`](Self::release) with the player's own hold time (`UIHoldActivationDelay`).
    pub fn release_with(&mut self, now: f64, hold_ms: f64) {
        if let RetryHold::Holding { .. } = *self {
            *self = RetryHold::Released { at: now, progress: self.progress_with(now, hold_ms) };
        }
    }

    /// How far the hold is, 0 to 1 (the black's opacity).
    pub fn progress(&self, now: f64) -> f64 {
        self.progress_with(now, RETRY_HOLD_MS)
    }

    /// [`progress`](Self::progress) with the player's own hold time (`UIHoldActivationDelay`; 0 fires at once).
    pub fn progress_with(&self, now: f64, hold_ms: f64) -> f64 {
        match *self {
            RetryHold::Idle => 0.0,
            RetryHold::Holding { since, from } => {
                let span = hold_ms * (1.0 - from);
                if span <= 0.0 { 1.0 } else { from + (1.0 - from) * ease_out((now - since) / span) }
            }
            RetryHold::Released { at, progress } => {
                let after = now - at - RETRY_RELEASE_HOLD_MS;
                if after <= 0.0 {
                    progress
                } else {
                    progress * (1.0 - ease_in_sine(after / RETRY_FADE_OUT_MS))
                }
            }
        }
    }

    /// True once, when the key has been held long enough; the hold is over after that.
    pub fn fired(&mut self, now: f64) -> bool {
        self.fired_with(now, RETRY_HOLD_MS)
    }

    /// [`fired`](Self::fired) with the player's own hold time.
    pub fn fired_with(&mut self, now: f64, hold_ms: f64) -> bool {
        if let RetryHold::Holding { since, from } = *self
            && now - since >= hold_ms * (1.0 - from)
        {
            *self = RetryHold::Idle;
            return true;
        }
        if let RetryHold::Released { at, .. } = *self
            && now - at >= RETRY_RELEASE_HOLD_MS + RETRY_FADE_OUT_MS
        {
            *self = RetryHold::Idle;
        }
        false
    }

    pub fn active(&self) -> bool {
        !matches!(self, RetryHold::Idle)
    }
}

// ---- skip -------------------------------------------------------------------------------------------------------

/// lazer: `MasterGameplayClockContainer.MINIMUM_SKIP_TIME`.
pub const MINIMUM_SKIP_MS: f64 = 1000.0;

/// Where the skip key takes the play, when it can: `first` is the first object's `(start_time, time_preempt)`, `now` the
/// map time. `None` when there is nothing to skip (the play is already within `MINIMUM_SKIP_MS` of the gameplay start).
/// lazer: `DrawableOsuRuleset.GameplayStartTime` (`first.StartTime - max(2000, first.TimePreempt)`) and
/// `MasterGameplayClockContainer.Skip`; lazer has no break skip (only the intro, and the outro with a storyboard).
pub fn skip_target(first: Option<(f64, f64)>, now: f64) -> Option<f64> {
    skip_target_from(first, now, 0.0)
}

/// [`skip_target`] for a play whose clock starts at `clock_start` (`MasterGameplayClockContainer.StartTime`, earlier than 0 for a
/// lead-in or a storyboard that begins before the music). lazer: `MasterGameplayClockContainer.Skip` always aims at
/// `GameplayStartTime - MINIMUM_SKIP_TIME`, never at the storyboard's start; only the double skip exception below
/// (`StartTime < -10000`, the clock still before 0, a target past 6000) goes to 0 first.
pub fn skip_target_from(first: Option<(f64, f64)>, now: f64, clock_start: f64) -> Option<f64> {
    let (start, preempt) = first?;
    let gameplay_start = start - preempt.max(2000.0);
    let mut target = gameplay_start - MINIMUM_SKIP_MS;
    // lazer: `if (CurrentTime > GameplayStartTime - MINIMUM_SKIP_TIME) return;` and the overlay's `inSkipPeriod` is
    // `progress > 0`, so standing exactly on the target offers nothing.
    if now >= target {
        return None;
    }
    if clock_start < -10_000.0 && now < 0.0 && target > 6000.0 {
        target = 0.0;
    }
    Some(target)
}

/// Where a restart starts: the lead-in, or for a quick restart the skip target when the intro can be skipped from
/// the lead-in. A map whose first object is too early to skip (or with no objects) starts at the lead-in either way.
/// lazer: `PlayerLoader.prepareNewPlayer` (`AutomaticallySkipIntro |= QuickRestart`), `Player.StartGameplay`
/// (`SkipWhenReady`), `SkipOverlay.SkipWhenReady` (the button is enabled only inside the skip period, and the
/// overlay expires when there is nothing to skip), `MasterGameplayClockContainer.Skip`.
/// A quick restart's `SkipWhenReady` repeats its click every 200 ms, so the double skip's first step to 0 is followed by the second
/// at once and the restart lands on the full target.
/// shortcut: the 200 ms poll of `SkipWhenReady` and the skip click's `UI/submit-select` sample are not modelled;
/// the seek lands on the same target at once.
pub fn restart_start_time(first: Option<(f64, f64)>, lead_in: f64, quick_restart: bool) -> f64 {
    if quick_restart { skip_target(first, lead_in).unwrap_or(lead_in) } else { lead_in }
}

// ---- frame limiter ----------------------------------------------------------------------------------------------

/// The frame limit after `cur` in the options panel's list (wrapping), as stable's F7 cycles its limiter.
pub fn next_frame_limit(cur: FrameLimit) -> FrameLimit {
    let c = FrameLimit::CHOICES;
    let i = c.iter().position(|x| *x == cur).map_or(0, |i| i + 1);
    c[i % c.len()]
}

// ---- mod select hotkeys -----------------------------------------------------------------------------------------

/// The mods of stable's mod select screen that have a hotkey.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModKey {
    Easy,
    NoFail,
    Half,
    HardRock,
    SuddenDeath,
    Double,
    Hidden,
    Flashlight,
    Relax,
    Autopilot,
    SpunOut,
    Auto,
    ScoreV2,
}

impl ModKey {
    pub const ALL: [ModKey; 13] = [
        ModKey::Easy, ModKey::NoFail, ModKey::Half, ModKey::HardRock, ModKey::SuddenDeath, ModKey::Double, ModKey::Hidden,
        ModKey::Flashlight, ModKey::Relax, ModKey::Autopilot, ModKey::SpunOut, ModKey::Auto, ModKey::ScoreV2,
    ];

    /// The line's name in stable's config file.
    pub fn cfg_name(self) -> &'static str {
        match self {
            ModKey::Easy => "keyEasy",
            ModKey::NoFail => "keyNoFail",
            ModKey::Half => "keyHalfTime",
            ModKey::HardRock => "keyHardRock",
            ModKey::SuddenDeath => "keySuddenDeath",
            ModKey::Double => "keyDoubleTime",
            ModKey::Hidden => "keyHidden",
            ModKey::Flashlight => "keyFlashlight",
            ModKey::Relax => "keyRelax",
            ModKey::Autopilot => "keyAutopilot",
            ModKey::SpunOut => "keySpunOut",
            ModKey::Auto => "keyAuto",
            ModKey::ScoreV2 => "keyScoreV2",
        }
    }

    /// Stable's default key.
    pub fn stable_default(self) -> KeyCode {
        match self {
            ModKey::Easy => KeyCode::KeyQ,
            ModKey::NoFail => KeyCode::KeyW,
            ModKey::Half => KeyCode::KeyE,
            ModKey::HardRock => KeyCode::KeyA,
            ModKey::SuddenDeath => KeyCode::KeyS,
            ModKey::Double => KeyCode::KeyD,
            ModKey::Hidden => KeyCode::KeyF,
            ModKey::Flashlight => KeyCode::KeyG,
            ModKey::Relax => KeyCode::KeyZ,
            ModKey::Autopilot => KeyCode::KeyX,
            ModKey::SpunOut => KeyCode::KeyC,
            ModKey::Auto => KeyCode::KeyV,
            ModKey::ScoreV2 => KeyCode::KeyB,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ModKey::Easy => "Easy",
            ModKey::NoFail => "No Fail",
            ModKey::Half => "Half Time",
            ModKey::HardRock => "Hard Rock",
            ModKey::SuddenDeath => "Sudden Death",
            ModKey::Double => "Double Time",
            ModKey::Hidden => "Hidden",
            ModKey::Flashlight => "Flashlight",
            ModKey::Relax => "Relax",
            ModKey::Autopilot => "Autopilot",
            ModKey::SpunOut => "Spun Out",
            ModKey::Auto => "Auto",
            ModKey::ScoreV2 => "ScoreV2",
        }
    }
}

/// The menu's speed step (osu-menu keeps it private).
const SPEED_STEP: f64 = 0.05;

/// Toggles `m` in the menu's options like a click on its icon does (the menu's own rules: Easy and Hard Rock exclude
/// each other, Half and Double are the speeds 0.75 and 1.5, a second press goes back to 1.0). Returns false for a mod
/// this client cannot play with (No Fail, Sudden Death, Flashlight, Relax, Autopilot, Spun Out, ScoreV2), changing nothing.
pub fn toggle_mod(o: &mut PlayOptions, m: ModKey) -> bool {
    let speed = |o: &mut PlayOptions, to: f64| {
        let target = if (o.speed - to).abs() < 1e-9 { 1.0 } else { to };
        o.step_speed(((target - o.speed) / SPEED_STEP).round() as i32);
    };
    match m {
        ModKey::Easy => o.toggle_easy(),
        ModKey::HardRock => o.toggle_hard_rock(),
        ModKey::Hidden => o.toggle_hidden(),
        ModKey::Half => speed(o, 0.75),
        ModKey::Double => speed(o, 1.5),
        ModKey::Auto => o.auto = !o.auto,
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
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

    use super::*;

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
        let before = o;
        for m in [ModKey::NoFail, ModKey::SuddenDeath, ModKey::Flashlight, ModKey::Relax, ModKey::Autopilot, ModKey::SpunOut, ModKey::ScoreV2] {
            assert!(!toggle_mod(&mut o, m), "{m:?}");
        }
        assert_eq!(o, before);
    }
}
