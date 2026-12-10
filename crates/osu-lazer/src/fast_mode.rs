//! Fast mode (osu-rs's own setting, user decision 2026-12-09): screen changes, overlays, the player loader
//! and the results count-up happen at once instead of over their lazer transitions. Gameplay is unchanged:
//! nothing here is read by the playfield or the HUD's in-play animations.
//!
//! The host (`osu-app`'s settings) sets the switch; transition sites scale their durations with
//! [`duration`] (0 while it is on), so with it off every duration is exactly lazer's. Few sites instead
//! jump to the end state (the results panel's `finish`, the loader's push), which is the same switch read
//! at the point of the change rather than a second copy of any screen.

use std::sync::atomic::{AtomicBool, Ordering};

static FAST: AtomicBool = AtomicBool::new(false);

/// Turns fast mode on or off (the host calls this whenever the setting changes, and at start-up).
pub fn set(on: bool) {
    FAST.store(on, Ordering::Relaxed);
}

/// Whether fast mode is on.
pub fn is_on() -> bool {
    FAST.load(Ordering::Relaxed)
}

/// A transition's duration under the switch: 0 in fast mode, `ms` unchanged otherwise.
pub fn duration(ms: f64) -> f64 {
    if is_on() {
        0.0
    } else {
        ms
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_pass_through_until_the_switch_is_on() {
        set(false);
        assert_eq!(duration(500.0), 500.0);
        assert_eq!(duration(0.0), 0.0);
        set(true);
        assert!(is_on());
        assert_eq!(duration(500.0), 0.0);
        assert_eq!(duration(3000.0), 0.0);
        set(false);
        assert_eq!(duration(500.0), 500.0);
    }
}
