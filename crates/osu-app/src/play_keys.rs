//! The pure parts of the stable-style play keys: hold to retry, skipping the intro, the frame-limiter cycle and the
//! mod select hotkeys. The window code in `app.rs` and `menu_screen.rs` only calls these.

use crate::settings::FrameLimit;
use osu_menu::PlayOptions;
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};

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

/// The frame limit after `cur` in the options panel's list (wrapping), as stable's F7 cycles its limiter
/// and lazer's Ctrl+F7 does.
/// lazer: Game.OnPressed (`FrameworkAction.CycleFrameSync`)
pub fn next_frame_limit(cur: FrameLimit) -> FrameLimit {
    let c = FrameLimit::choices();
    let i = c.iter().position(|x| *x == cur).map_or(0, |i| i + 1);
    c[i % c.len()]
}

/// Ctrl+F7 exactly: Ctrl+Alt+F7 is lazer's threading mode, which is not ported. A key binding row takes the key first.
/// lazer: FrameworkActionContainer.cs DefaultKeyBindings
pub fn cycles_frame_sync(key: PhysicalKey, mods: ModifiersState, listening: bool) -> bool {
    key == PhysicalKey::Code(KeyCode::F7) && mods == ModifiersState::CONTROL && !listening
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
/// each other, Half and Double are the speeds 0.75 and 1.5, a second press goes back to 1.0, and a mod turns off what
/// lazer marks incompatible with it). Returns false for ScoreV2, which this client cannot play with, changing nothing.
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
        ModKey::Auto => o.toggle_auto(),
        ModKey::NoFail => o.toggle_no_fail(),
        ModKey::SuddenDeath => o.toggle_sudden_death(),
        ModKey::Flashlight => o.toggle_flashlight(),
        ModKey::Relax => o.toggle_relax(),
        ModKey::Autopilot => o.toggle_autopilot(),
        ModKey::SpunOut => o.toggle_spun_out(),
        ModKey::ScoreV2 => return false,
    }
    true
}
