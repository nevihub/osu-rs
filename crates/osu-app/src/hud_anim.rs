//! The moving parts of the score counter and the health display, kept as little state machines that are fed the
//! judge's numbers once per frame. They follow lazer's own rules (the `// lazer:` comments name them), so a picture
//! taken at a map time shows what the game shows there.
//!
//! The state sits in `Cell`s because the HUD is drawn through a shared reference. A time that goes backwards (a seek,
//! a restart) snaps every part to its target.

use crate::anim::{out_quad, out_quint};
use std::cell::Cell;

/// lazer: `Interpolation.DampContinuously(current, target, halfLife, elapsed)`.
pub fn damp(current: f64, target: f64, half_life: f64, elapsed: f64) -> f64 {
    if half_life <= 0.0 {
        return target;
    }
    current + (target - current) * (1.0 - 0.5f64.powf(elapsed / half_life))
}

#[derive(Clone, Copy)]
struct RollState {
    from: f64,
    to: i64,
    start: f64,
    last: f64,
    init: bool,
}

/// lazer: `RollingCounter<long>` with `ScoreCounter`'s `Easing.Out`: each change starts a new transform of the
/// displayed number from where it is now to the new value, over a fixed duration (`RollingDuration`).
pub struct Roll {
    state: Cell<RollState>,
}

impl Default for Roll {
    fn default() -> Self {
        Self { state: Cell::new(RollState { from: 0.0, to: 0, start: 0.0, last: f64::NEG_INFINITY, init: false }) }
    }
}

impl Roll {
    fn value(s: &RollState, t: f64, duration: f64) -> f64 {
        let to = s.to as f64;
        if duration <= 0.0 || t >= s.start + duration {
            return to;
        }
        if t <= s.start {
            return s.from;
        }
        // lazer: Interpolation.ValueAt with Easing.Out (quadratic out).
        s.from + out_quad((t - s.start) / duration) * (to - s.from)
    }

    /// The number the counter shows at map time `t` when the judge's value is `target`. `duration` is lazer's
    /// `RollingDuration`: 1000 ms for the legacy counter, 250 ms for the Argon one.
    pub fn shown(&self, t: f64, target: i64, duration: f64) -> i64 {
        let mut s = self.state.get();
        if !s.init || t < s.last {
            s = RollState { from: target as f64, to: target, start: t, last: t, init: true };
        } else if target != s.to {
            s.from = Self::value(&s, t, duration);
            s.to = target;
            s.start = t;
        }
        s.last = t;
        self.state.set(s);
        Self::value(&s, t, duration).round() as i64
    }
}

/// The score as the counters write it: at least `digits` digits with leading zeros (lazer: `ScoreCounter.FormatCount`
/// with `RequiredDisplayDigits`; 6 for the standardised score).
pub fn format_score(score: i64, digits: usize, out: &mut String) {
    use std::fmt::Write;
    out.clear();
    let _ = write!(out, "{:0>width$}", score.max(0), width = digits);
}

#[derive(Clone, Copy)]
struct HealthState {
    init: bool,
    last: f64,
    /// lazer: `healthBarValue` and `glowBarValue` of `ArgonHealthDisplay`.
    main: f64,
    glow: f64,
    /// The miss display (`displayingMiss`): when it began, and the glow value it holds.
    miss_since: Option<f64>,
    miss_glow: f64,
    seen_miss: f64,
    /// Legacy fill width as a fraction of the full width (lazer: `fill.Width / maxFillWidth`).
    legacy: f64,
}

impl Default for HealthState {
    fn default() -> Self {
        Self { init: false, last: f64::NEG_INFINITY, main: 1.0, glow: 1.0, miss_since: None, miss_glow: 1.0, seen_miss: f64::NEG_INFINITY, legacy: 1.0 }
    }
}

/// What the Argon health display draws this frame.
#[derive(Clone, Copy, Debug)]
pub struct ArgonHealth {
    pub main: f64,
    /// The end of the glow (damage) part; never below `main`.
    pub glow: f64,
    /// 0 white .. 1 the red of a miss (the bar colour of the glow part).
    pub miss: f32,
    /// Alpha of the whole main bar (lazer fades it out at 0 health).
    pub main_alpha: f32,
}

/// The animation state of the score counter and the health display of one skin.
#[derive(Default)]
pub struct HudState {
    pub score: Roll,
    pub health: HealthAnim,
}

/// The health display's animation state.
#[derive(Default)]
pub struct HealthAnim {
    state: Cell<HealthState>,
}

impl HealthAnim {
    /// lazer: `LegacyHealthDisplay.Update`: `fill.Width = Interpolation.ValueAt(clamp(elapsed, 0, 200), width, target,
    /// 0, 200, Easing.OutQuint)`. Returns the fill as a fraction of its full width.
    pub fn legacy_fill(&self, t: f64, health: f64) -> f64 {
        let mut s = self.state.get();
        if !s.init || t < s.last {
            s = HealthState { init: true, last: t, legacy: health, main: health, glow: health, ..HealthState::default() };
        } else {
            let dt = (t - s.last).clamp(0.0, 200.0);
            s.legacy += (health - s.legacy) * out_quint(dt / 200.0);
            s.last = t;
        }
        self.state.set(s);
        s.legacy
    }

    /// lazer: `ArgonHealthDisplay.Update` and the miss display.
    pub fn argon(&self, t: f64, health: f64, last_miss_ms: f64) -> ArgonHealth {
        let mut s = self.state.get();
        if !s.init || t < s.last {
            s = HealthState { init: true, last: t, main: health, glow: health, seen_miss: last_miss_ms, legacy: health, ..HealthState::default() };
        } else {
            let dt = (t - s.last).max(0.0);
            // A new loss of health starts the miss display (`triggerMissDisplay`).
            if last_miss_ms != s.seen_miss {
                s.seen_miss = last_miss_ms;
                if last_miss_ms.is_finite() {
                    s.miss_since = Some(t);
                    s.miss_glow = s.glow.max(s.main);
                }
            }
            s.main = damp(s.main, health, 50.0, dt);
            match s.miss_since {
                None => s.glow = damp(s.glow, health, 50.0, dt),
                Some(since) => {
                    // Held for 500 ms, then eased down to the health over 300 ms (OutQuint), then the display ends.
                    let e = t - since - 500.0;
                    if e >= 300.0 || health >= s.miss_glow {
                        s.glow = health;
                        s.miss_since = None;
                    } else if e > 0.0 {
                        s.glow = s.miss_glow + (health - s.miss_glow) * out_quint(e / 300.0);
                    } else {
                        s.glow = s.miss_glow;
                    }
                }
            }
            s.last = t;
        }
        self.state.set(s);
        let miss = match s.miss_since {
            Some(since) => (1.0 - ((t - since) / 800.0).clamp(0.0, 1.0) * 0.4) as f32,
            None => 0.0,
        };
        ArgonHealth { main: s.main, glow: s.glow.max(s.main), miss, main_alpha: if health > 0.0 { 1.0 } else { 0.0 } }
    }
}

/// lazer: `LegacyHealthDisplay.getFillColour`: the colour the new style fill and marker turn as health falls.
pub fn legacy_fill_colour(hp: f64) -> [f32; 3] {
    let lerp = |a: [f32; 3], b: [f32; 3], t: f64| -> [f32; 3] {
        let t = t.clamp(0.0, 1.0) as f32;
        [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1]), a[2] + t * (b[2] - a[2])]
    };
    if hp < 0.2 {
        lerp([0.0; 3], [1.0, 0.0, 0.0], (0.2 - hp) / 0.2)
    } else if hp < 0.5 {
        lerp([1.0; 3], [0.0; 3], (0.5 - hp) / 0.5)
    } else {
        [1.0; 3]
    }
}

/// lazer: `LegacyHealthDisplay.LegacyMarker`: the marker's scale `e` ms after a bulge: it jumps to 1.2 and goes to
/// 0.8 over 150 ms; before the first bulge it is 1.
pub fn marker_scale(e: f64) -> f32 {
    if !e.is_finite() || e < 0.0 {
        return 1.0;
    }
    (1.2 + (0.8 - 1.2) * (e / 150.0).clamp(0.0, 1.0)) as f32
}

/// lazer: `LegacyMarker.Flash`: the explode copy `e` ms after the flash: `(scale, alpha)`, `None` when over. The
/// scale goes 1 to 2 (epic) or 1.6 over 120 ms with the out easing, the alpha 1 to 0 the same way.
pub fn marker_explode(e: f64, epic: bool) -> Option<(f32, f32)> {
    if !(0.0..120.0).contains(&e) {
        return None;
    }
    let k = out_quad(e / 120.0) as f32;
    Some((1.0 + (if epic { 2.0 } else { 1.6 } - 1.0) * k, 1.0 - k))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roll_reaches_its_target_after_the_duration() {
        let r = Roll::default();
        assert_eq!(r.shown(0.0, 0, 1000.0), 0);
        assert_eq!(r.shown(10.0, 5000, 1000.0), 0);
        let mid = r.shown(510.0, 5000, 1000.0);
        assert!(mid > 2500 && mid < 5000, "{mid}");
        assert_eq!(r.shown(1010.0, 5000, 1000.0), 5000);
        // A new value in the middle of a roll starts from what is shown.
        assert_eq!(r.shown(1100.0, 9000, 1000.0), 5000);
        assert_eq!(r.shown(5000.0, 9000, 1000.0), 9000);
        // Time going back snaps.
        assert_eq!(r.shown(100.0, 7, 1000.0), 7);
    }

    #[test]
    fn scores_have_six_digits_at_least() {
        let mut s = String::new();
        format_score(1234, 6, &mut s);
        assert_eq!(s, "001234");
        format_score(12345678, 6, &mut s);
        assert_eq!(s, "12345678");
    }

    #[test]
    fn argon_miss_display_holds_then_falls() {
        let h = HealthAnim::default();
        let a = h.argon(0.0, 1.0, f64::NEG_INFINITY);
        assert_eq!((a.main, a.glow), (1.0, 1.0));
        // A miss at t=100 takes 0.2 of health away.
        let a = h.argon(100.0, 0.8, 100.0);
        assert!(a.glow >= 0.99 && a.miss > 0.0);
        let a = h.argon(500.0, 0.8, 100.0);
        assert!(a.main < 0.81 && a.glow > 0.99, "{a:?}");
        let a = h.argon(1000.0, 0.8, 100.0);
        assert!((a.glow - 0.8).abs() < 0.01 && a.miss == 0.0, "{a:?}");
    }
}
