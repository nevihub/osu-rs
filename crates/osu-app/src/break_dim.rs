//! The background brightness behind a play, with lazer's lightening during breaks.

use crate::anim::out_quint;

/// lazer: UserDimContainer.BREAK_LIGHTEN_AMOUNT.
pub const BREAK_LIGHTEN_AMOUNT: f32 = 0.3;
/// lazer: UserDimContainer.BACKGROUND_FADE_DURATION (the colour fades in this time with Easing.OutQuint).
pub const FADE_MS: f64 = 800.0;
/// lazer: DrawableRuleset.GameplayStartTime is the first object minus this.
const LEAD_IN_MS: f64 = 2000.0;

/// The dim in force. lazer: UserDimContainer.DimLevel (`max(UserDimLevel - breakLightening, 0)`).
pub fn dim_level(user_dim: f32, lighten: bool, break_time: bool) -> f32 {
    let lightening = if lighten && break_time { BREAK_LIGHTEN_AMOUNT } else { 0.0 };
    (user_dim - lightening).max(0.0)
}

/// Whether the background counts as being in break time at `t`.
/// lazer: BreakTracker.updateBreakTime: inside a break with an effect, before the gameplay start, or once the score
/// has completed. shortcut: "completed" is `t >= last object end` (lazer: the last judgement is in); upgrade when the
/// judge exposes its completion time.
pub fn is_break_time(in_break: bool, t: f64, first_hit_ms: f64, end_ms: f64) -> bool {
    in_break || t < first_hit_ms - LEAD_IN_MS || t >= end_ms
}

/// The fading colour of the background container: `FadeColour(Gray(1 - DimLevel), 800, OutQuint)`.
#[derive(Debug, Clone, Default)]
pub struct BreakDim {
    /// `(from, to, since)` of the running fade, brightness 0..1.
    fade: Option<(f32, f32, f64)>,
}

impl BreakDim {
    pub fn new() -> Self {
        Self::default()
    }

    /// Brightness (0 black, 1 the picture as it is) at map time `t` while the target brightness is `1 - dim`.
    /// The first call, and a call with `t` before the last change (a seek or restart), snap to the target.
    pub fn brightness(&mut self, t: f64, dim: f32) -> f32 {
        let to = 1.0 - dim;
        let (from, cur_to, since) = match self.fade {
            Some(f) if t >= f.2 => f,
            _ => {
                self.fade = Some((to, to, t));
                return to;
            }
        };
        let now = from + (cur_to - from) * out_quint(((t - since) / FADE_MS).clamp(0.0, 1.0)) as f32;
        if (to - cur_to).abs() > 1e-6 {
            self.fade = Some((now, to, t));
        }
        now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dim_level_lightens_only_in_breaks() {
        assert!((dim_level(1.0, true, true) - 0.7).abs() < 1e-6);
        assert_eq!(dim_level(1.0, true, false), 1.0);
        assert_eq!(dim_level(1.0, false, true), 1.0);
        assert_eq!(dim_level(0.2, true, true), 0.0);
    }

    #[test]
    fn break_time_before_start_in_break_and_after_end() {
        assert!(is_break_time(false, 0.0, 5000.0, 90_000.0));
        assert!(!is_break_time(false, 3000.0, 5000.0, 90_000.0));
        assert!(is_break_time(true, 40_000.0, 5000.0, 90_000.0));
        assert!(is_break_time(false, 90_000.0, 5000.0, 90_000.0));
    }

    #[test]
    fn fade_runs_800_ms_out_quint_and_seek_snaps() {
        let mut b = BreakDim::new();
        assert_eq!(b.brightness(0.0, 1.0), 0.0);
        // Break starts at 1000: target brightness 0.3.
        assert_eq!(b.brightness(1000.0, 0.7), 0.0);
        let mid = b.brightness(1400.0, 0.7);
        assert!((mid - 0.3 * out_quint(0.5) as f32).abs() < 1e-5, "{mid}");
        assert!((b.brightness(1800.0, 0.7) - 0.3).abs() < 1e-5);
        assert!((b.brightness(5000.0, 0.7) - 0.3).abs() < 1e-6);
        // Break ends mid-way: fades back from where it was.
        let a = b.brightness(6000.0, 1.0);
        assert!((a - 0.3).abs() < 1e-6);
        // A seek back snaps.
        assert_eq!(b.brightness(100.0, 1.0), 0.0);
    }
}
