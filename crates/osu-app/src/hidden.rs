//! The Hidden mod's fading, ported from lazer's `OsuModHidden` (`applyHiddenState`, `getFadeOutParameters`). The mod
//! also shortens the fade-in of circles (`ApplyToBeatmap`); `osu-core` does that when it builds the map. Every
//! function returns the alpha factor the object's normal look is multiplied by.
//!
//! Not drawn with Hidden: the approach circles of circles, slider heads and spinners (lazer hides them).
//!
//! // shortcut: the hit animation of an object that is hit before it faded (a slider head hit late) multiplies with
//! this factor instead of replacing the fade the way lazer's transforms do; the difference is only visible for hits
//! made after the object has already vanished, where the factor is 0 anyway.

use crate::anim::{out_quad, progress};

/// lazer: OsuModHidden.FADE_OUT_DURATION_MULTIPLIER.
pub const FADE_OUT_DURATION_MULTIPLIER: f64 = 0.3;
/// lazer: DrawableSliderTick.ANIM_DURATION.
const TICK_ANIM_DURATION: f64 = 150.0;

/// A circle, a slider head, a slider tail or a repeat's circle: the fade starts when the fade-in is complete and
/// takes `0.3 * preempt` (`FadeOut` is linear). `start`, `preempt` and `fade_in` are the head's (or the circle's).
/// lazer: OsuModHidden.cs OsuModHidden.applyHiddenState, getFadeOutParameters (default case)
pub fn circle_alpha(t: f64, start: f64, preempt: f64, fade_in: f64) -> f32 {
    let fade_start = start - preempt + fade_in;
    (1.0 - progress(t, fade_start, preempt * FADE_OUT_DURATION_MULTIPLIER)) as f32
}

/// A slider's body: it fades from the end of its fade-in to the slider's end with `Easing.Out`.
/// lazer: OsuModHidden.cs OsuModHidden.applyHiddenState, getFadeOutParameters (Slider)
pub fn slider_body_alpha(t: f64, start: f64, end: f64, preempt: f64, fade_in: f64) -> f32 {
    let fade_start = start - preempt + fade_in;
    (1.0 - out_quad(progress(t, fade_start, end - fade_start))) as f32
}

/// A slider tick: it fades during the `min(preempt - 150, 1000)` ms before its time.
/// lazer: OsuModHidden.cs OsuModHidden.applyHiddenState, getFadeOutParameters (SliderTick)
pub fn tick_alpha(t: f64, start: f64, preempt: f64) -> f32 {
    let dur = (preempt - TICK_ANIM_DURATION).min(1000.0);
    (1.0 - progress(t, start - dur, dur)) as f32
}

/// A spinner: it stays until its end, then fades over `0.3 * preempt`.
/// lazer: OsuModHidden.cs OsuModHidden.applyHiddenState, getFadeOutParameters (Spinner)
pub fn spinner_alpha(t: f64, end: f64, preempt: f64) -> f32 {
    (1.0 - progress(t, end, preempt * FADE_OUT_DURATION_MULTIPLIER)) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_circle_is_gone_before_its_hit_time() {
        // AR 9: preempt 600, fade-in 0.4 * 600 = 240 with Hidden. Fade starts 360 ms before and lasts 180 ms.
        let (start, pre, fin) = (1000.0, 600.0, 240.0);
        assert_eq!(circle_alpha(start - 600.0, start, pre, fin), 1.0);
        assert_eq!(circle_alpha(start - 360.0, start, pre, fin), 1.0);
        assert!((circle_alpha(start - 270.0, start, pre, fin) - 0.5).abs() < 1e-6);
        assert_eq!(circle_alpha(start - 180.0, start, pre, fin), 0.0);
        assert_eq!(circle_alpha(start, start, pre, fin), 0.0);
    }

    #[test]
    fn a_slider_body_fades_over_its_whole_length() {
        let a = slider_body_alpha(1000.0, 1000.0, 2000.0, 600.0, 400.0);
        assert!(a > 0.0 && a < 1.0);
        assert_eq!(slider_body_alpha(2000.0, 1000.0, 2000.0, 600.0, 400.0), 0.0);
        assert_eq!(slider_body_alpha(500.0, 1000.0, 2000.0, 600.0, 400.0), 1.0);
    }
}
