//! The background brightness behind a play, with lazer's lightening during breaks.

use crate::anim::{out_quad, out_quint};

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

/// Share of the dim not applied yet when play starts (stable's intro look: the picture shows, lightly dimmed).
/// Measured on stable 1080p60, PADORU [AF's Extreme] at 100 % dim: the picture's brightness over a HUD-free region
/// is 0.40 of its full value when play starts.
const INTRO_START: f32 = 0.40;
/// The share left when the first object's approach starts (measured 0.25).
const INTRO_MID: f32 = 0.25;
/// Phase 1, play start to the first object's appearance: `INTRO_START` to `INTRO_MID`, OutQuint over this long
/// (measured: exponential-looking, tau 0.5 s, settled after about 1.3 s).
const INTRO_EASE_MS: f64 = 1300.0;
/// Phase 2, from the first object's appearance (`first_hit - preempt`): the rest fades to 0, OutQuad over this long
/// (measured: 90 % gone after 1.2 s, 98 % after 1.7 s).
const INTRO_FADE_MS: f64 = 1800.0;

/// How much of the user's dim is still held back at map time `t`: 1 is the picture at full brightness, 0 the full
/// dim. `start` is the play's first map time, `first_hit` the first object's time, `preempt` its approach time.
/// Brightness is `(1 - dim) + dim * intro_level(..)`. Not lazer's rule (lazer's PlayerLoader shows the undimmed
/// picture and dims it in an 800 ms fade as the player starts); this is stable's measured curve, which the user wants.
/// shortcut: fitted at 100 % dim only and assumed to scale with the dim; check against stable at 50 %.
pub fn intro_level(t: f64, start: f64, first_hit: f64, preempt: f64) -> f32 {
    let mid_at = first_hit - preempt;
    let phase1 = |t: f64| INTRO_MID + (INTRO_START - INTRO_MID) * (1.0 - out_quint(((t - start) / INTRO_EASE_MS).clamp(0.0, 1.0)) as f32);
    if t < mid_at {
        return phase1(t);
    }
    phase1(mid_at) * (1.0 - out_quad(((t - mid_at) / INTRO_FADE_MS).clamp(0.0, 1.0)) as f32)
}

/// lazer's intro: PlayerLoader shows the picture undimmed, and when the Player appears the container's colour fades
/// from white to `Gray(1 - dim)` in 800 ms OutQuint. `normal` is that target's brightness (with the break lightening),
/// `start` the play's first map time. Brightness is never below `normal`.
// lazer: PlayerLoader.ContentIn (FadeColour White 800 OutQuint), Player.StartGameplay / UserDimContainer.UpdateVisuals
// (FadeColour Gray(1 - DimLevel) 800 OutQuint)
// shortcut: assumes the target is constant over the first 800 ms (true while the lead-in is longer than that);
// upgrade by starting `BreakDim` from white.
pub fn lazer_intro(normal: f32, t: f64, start: f64) -> f32 {
    let left = 1.0 - out_quint(((t - start) / FADE_MS).clamp(0.0, 1.0)) as f32;
    normal + (1.0 - normal) * left
}

/// The picture's brightness at `t` for the chosen presentation: stable's measured intro curve, or lazer's fade.
pub fn intro_brightness(p: crate::settings::Presentation, normal: f32, user_dim: f32, t: f64, start: f64, first_hit: f64, preempt: f64) -> f32 {
    match p {
        crate::settings::Presentation::Stable => with_intro(normal, user_dim, intro_level(t, start, first_hit, preempt)),
        crate::settings::Presentation::Lazer => lazer_intro(normal, t, start),
    }
}

/// Brightness of the picture given the normal fade's `normal` and the intro `level`: the intro only lightens.
pub fn with_intro(normal: f32, user_dim: f32, level: f32) -> f32 {
    normal.max((1.0 - user_dim) + user_dim * level)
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
    fn intro_curve_matches_the_measured_stable_shape() {
        // PADORU: first object 1011 ms, preempt 555 ms, play starts at -989 ms.
        let (s, f, p) = (-989.0, 1011.0, 555.0);
        assert!((intro_level(s, s, f, p) - 0.40).abs() < 1e-6);
        assert!((intro_level(f - p, s, f, p) - 0.25).abs() < 0.01);
        // 1.2 s into the final fade it is nearly gone (measured 2.6 of 25).
        let v = intro_level(f - p + 1230.0, s, f, p);
        assert!(v < 0.04, "{v}");
        assert_eq!(intro_level(f - p + 1800.0, s, f, p), 0.0);
        assert_eq!(intro_level(1e9, s, f, p), 0.0);
        let mut prev = 1.0;
        for i in 0..400 {
            let v = intro_level(s + i as f64 * 15.0, s, f, p);
            assert!(v <= prev + 1e-6);
            prev = v;
        }
        assert!((with_intro(0.0, 1.0, 0.4) - 0.4).abs() < 1e-6);
        assert_eq!(with_intro(1.0, 0.0, 0.0), 1.0);
        assert_eq!(with_intro(0.3, 0.7, 0.0), 0.3);
    }

    #[test]
    fn stable_presentation_keeps_the_measured_intro() {
        let (s, f, p) = (-989.0, 1011.0, 555.0);
        for t in [s, -500.0, f - p, f, f + 3000.0] {
            let want = with_intro(0.1, 1.0, intro_level(t, s, f, p));
            assert_eq!(intro_brightness(crate::settings::Presentation::Stable, 0.1, 1.0, t, s, f, p), want);
        }
    }

    #[test]
    fn lazer_intro_starts_undimmed_and_fades_to_the_dim_in_800_ms() {
        use crate::settings::Presentation::Lazer;
        assert_eq!(intro_brightness(Lazer, 0.0, 1.0, -989.0, -989.0, 1011.0, 555.0), 1.0);
        let mid = intro_brightness(Lazer, 0.0, 1.0, -589.0, -989.0, 1011.0, 555.0);
        assert!((mid - (1.0 - out_quint(0.5) as f32)).abs() < 1e-6);
        assert_eq!(intro_brightness(Lazer, 0.2, 0.8, -189.0, -989.0, 1011.0, 555.0), 0.2);
        assert_eq!(intro_brightness(Lazer, 0.2, 0.8, 5000.0, -989.0, 1011.0, 555.0), 0.2);
    }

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
