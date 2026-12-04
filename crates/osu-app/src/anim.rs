//! Appearance maths for circles, ticks, balls and follow circles, ported from lazer's drawables.
//! Pure functions of time: no state, so a seek or a pause needs no special handling.
//!
//! Skin: lazer's default skin is Argon (`SkinManager.CurrentSkinInfo` starts as `ArgonSkin`), so where
//! the Argon and the triangles skin differ, Argon wins. `skin` draws the shapes from these numbers.


/// lazer: OsuHitObject.OBJECT_RADIUS.
pub const OBJECT_RADIUS: f32 = 64.0;
/// lazer: OsuHitWindows.MISS_WINDOW.
pub const MISS_WINDOW: f64 = 400.0;
/// lazer: DrawableSliderBall.FOLLOW_AREA.
pub const FOLLOW_AREA: f32 = 2.4;
/// lazer: DrawableSlider.UpdateHitStateTransforms `fade_out_time`.
pub const SLIDER_FADE_OUT: f64 = 240.0;
/// lazer: DrawableSpinner `fade_out_duration`.
pub const SPINNER_FADE_OUT: f64 = 240.0;
/// How long after its end time a slider still draws something (follow circle shrink, 300 ms).
pub const SLIDER_LINGER: f64 = 300.0;
/// lazer: DrawableSliderTick.ANIM_DURATION.
pub const TICK_ANIM: f64 = 150.0;
/// lazer: ArgonSliderScorePoint.SIZE (diameter, before the object scale).
pub const TICK_SIZE: f32 = 12.0;
/// lazer: ArgonMainCirclePiece.OUTER_GRADIENT_SIZE: `128 - BORDER_THICKNESS * 4`, the Argon slider ball
/// diameter (ArgonSliderBall.Size) before the object scale.
pub const BALL_DIAMETER: f32 = 128.0 - (128.0 * (2.0 / 58.0)) * 4.0;

#[inline]
pub fn clamp01(x: f64) -> f64 {
    x.clamp(0.0, 1.0)
}

/// Linear progress of `t` through `[t0, t0 + dur]`, clamped to 0..1. A zero duration is a step at `t0`.
#[inline]
pub fn progress(t: f64, t0: f64, dur: f64) -> f64 {
    if dur <= 0.0 {
        if t >= t0 { 1.0 } else { 0.0 }
    } else {
        clamp01((t - t0) / dur)
    }
}

/// osu-framework Easing.Out / OutQuad. osu.Framework/Graphics/Transforms/DefaultEasingFunction.cs
#[inline]
pub fn out_quad(x: f64) -> f64 {
    x * (2.0 - x)
}

/// osu-framework Easing.OutQuint.
#[inline]
pub fn out_quint(x: f64) -> f64 {
    let y = x - 1.0;
    y * y * y * y * y + 1.0
}

/// osu-framework Easing.OutElasticHalf.
pub fn out_elastic_half(x: f64) -> f64 {
    use std::f64::consts::PI;
    let elastic_const = 2.0 * PI / 0.3;
    let elastic_const2 = 0.3 / 4.0;
    let offset_half = 2f64.powi(-10) * ((0.5 - elastic_const2) * elastic_const).sin();
    2f64.powf(-10.0 * x) * ((0.5 * x - elastic_const2) * elastic_const).sin() + 1.0 - offset_half * x
}

/// Approach circle at one moment: radius relative to the hit circle, and opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Approach {
    pub scale: f32,
    pub alpha: f32,
}

/// How long the Argon hit circle piece lives after its hit (its own fade-out).
/// lazer: ArgonMainCirclePiece.updateStateTransforms `fade_out_time` (hit lighting is on by default,
/// OsuConfigManager `HitLighting` = true, so the piece fades over 800 ms).
pub const CIRCLE_LIFETIME: f64 = 800.0;

/// What a hit circle (or a slider head) looks like at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CircleLook {
    /// Alpha of the whole piece: the fade-in before the hit, the 800 ms fade-out after it.
    pub alpha: f32,
    /// Factor on the colour of the whole piece: lazer dims a fresh circle to 195/255 until 400 ms before
    /// its hit time.
    pub dim: f32,
    /// Approach circle, while it is still approaching.
    pub approach: Option<Approach>,
    /// Milliseconds since the hit, once hit. The piece animates its layers from this.
    pub since_hit: Option<f64>,
}

/// lazer: DrawableHitCircle.UpdateInitialTransforms (circle `FadeInFromZero(TimeFadeIn)`, approach circle
/// `FadeTo(0.9, min(TimeFadeIn * 2, TimePreempt))` and `ScaleTo(1, TimePreempt)` from scale 4),
/// DrawableOsuHitObject.applyDim (dim), DrawableHitCircle.UpdateHitStateTransforms (approach circle gone at
/// the hit time) and ArgonMainCirclePiece.updateStateTransforms (whole piece `FadeOut(800, OutQuad)`;
/// the layers animate from `since_hit`, see `skin::hit_circle`).
///
/// Every object is hit exactly on time.
pub fn circle_look(t: f64, start: f64, preempt: f64, fade_in: f64) -> Option<CircleLook> {
    circle_look_at(t, start, start, preempt, fade_in)
}

/// Colour factor of a fresh circle: lazer dims it to 195/255 until 400 ms before its hit time, then ramps
/// to white over 100 ms. lazer: DrawableOsuHitObject.applyDim.
pub fn dim_at(t: f64, start: f64) -> f32 {
    let k = progress(t, start - MISS_WINDOW, 100.0);
    (195.0 / 255.0 + (1.0 - 195.0 / 255.0) * k) as f32
}

/// `circle_look` for a circle hit at `hit` (map time) instead of exactly on time.
pub fn circle_look_at(t: f64, start: f64, hit: f64, preempt: f64, fade_in: f64) -> Option<CircleLook> {
    let appear = start - preempt;
    if t < appear || t >= hit + CIRCLE_LIFETIME {
        return None;
    }
    let dim = dim_at(t, start);
    if t < hit {
        let alpha = progress(t, appear, fade_in) as f32;
        let approach = Approach {
            scale: (4.0 - 3.0 * progress(t, appear, preempt)) as f32,
            alpha: (0.9 * progress(t, appear, (fade_in * 2.0).min(preempt))) as f32,
        };
        Some(CircleLook { alpha, dim, approach: Some(approach), since_hit: None })
    } else {
        let e = t - hit;
        let alpha = 1.0 - out_quad(e / CIRCLE_LIFETIME);
        Some(CircleLook { alpha: alpha as f32, dim: 1.0, approach: None, since_hit: Some(e) })
    }
}

/// lazer: SnakingSliderBody.UpdateProgress with snaking in and out on (both default to true,
/// OsuRulesetConfigManager). Returns the visible part of the path as fractions of its length.
/// `completion` is `Slider.completion_at_time` (0 until the head is hit at the start time).
pub fn snake_range(
    t: f64,
    start: f64,
    preempt: f64,
    span_count: i32,
    span: i32,
    span_progress: f64,
) -> (f64, f64) {
    let mut s = 0.0;
    let mut e = clamp01((t - (start - preempt)) / (preempt / 3.0));
    if span >= span_count - 1 {
        if span.min(span_count - 1) % 2 == 1 {
            s = 0.0;
            e = span_progress;
        } else {
            s = span_progress;
        }
    }
    if s > e { (e, s) } else { (s, e) }
}

/// Slider body alpha. lazer: DrawableSlider.UpdateInitialTransforms (`Body.FadeInFromZero(TimeFadeIn)`),
/// UpdateHitStateTransforms (`Body.FadeOut(40)` when the head was hit and snaking out is on).
pub fn slider_body_alpha(t: f64, start: f64, end: f64, preempt: f64, fade_in: f64) -> f32 {
    let appear = start - preempt;
    (progress(t, appear, fade_in) * (1.0 - progress(t, end, 40.0))) as f32
}

/// Alpha of the whole slider after its end. lazer: DrawableSlider.UpdateHitStateTransforms `FadeOut(240)`.
pub fn slider_out_alpha(t: f64, end: f64) -> f32 {
    (1.0 - progress(t, end, SLIDER_FADE_OUT)) as f32
}

/// A slider tick: `(alpha, scale)` where scale multiplies the tick size. None when not drawn.
/// lazer: DrawableSliderTick.UpdateInitialTransforms (`FadeOut().FadeIn(150)`, `ScaleTo(0.5)` then
/// `ScaleTo(1, 600, OutElasticHalf)`) and UpdateHitStateTransforms Hit (`FadeOut(150, OutQuint)`,
/// `ScaleTo(Scale * 1.5, 150, Out)`). `appear` is `start - time_preempt` of the tick.
pub fn tick_look(t: f64, appear: f64, start: f64) -> Option<(f32, f32)> {
    if t < appear || t >= start + TICK_ANIM {
        return None;
    }
    if t < start {
        let alpha = progress(t, appear, TICK_ANIM);
        let scale = 0.5 + 0.5 * out_elastic_half(progress(t, appear, TICK_ANIM * 4.0));
        Some((alpha as f32, scale as f32))
    } else {
        let e = (t - start) / TICK_ANIM;
        // Scale at the hit time carries on from the (finished or not) pop-in animation.
        let from = 0.5 + 0.5 * out_elastic_half(progress(start, appear, TICK_ANIM * 4.0));
        let scale = from * (1.0 + 0.5 * out_quad(e));
        Some(((1.0 - out_quint(e)) as f32, scale as f32))
    }
}

/// Alpha of a reverse arrow before it is hit. lazer: DrawableOsuHitObject.ApplyRepeatFadeIn (the arrow:
/// `FadeOut().Delay(preempt / 3 for the first repeat, snaking in).FadeIn(150)`; later repeats fade over
/// `min(SpanDuration, 150)`).
pub fn arrow_alpha(t: f64, repeat_appear: f64, repeat_index: i32, slider_preempt: f64, span_duration: f64) -> f32 {
    let (delay, fade) = if repeat_index > 0 { (0.0, span_duration.min(150.0)) } else { (slider_preempt / 3.0, 150.0) };
    progress(t, repeat_appear + delay, fade) as f32
}

/// Hit animation of a reverse arrow: `(alpha, scale)`. lazer: DrawableSliderRepeat.UpdateHitStateTransforms
/// (`FadeOut(min(300, SpanDuration), Out)`) and ArgonReverseArrow.Update (scale 1 to 1.5, Out).
pub fn arrow_hit(t: f64, hit: f64, span_duration: f64) -> Option<(f32, f32)> {
    let dur = span_duration.min(300.0);
    if t >= hit + dur {
        return None;
    }
    let k = out_quad(progress(t, hit, dur));
    Some(((1.0 - k) as f32, (1.0 + 0.5 * k) as f32))
}

/// The pulse of an unhit reverse arrow. lazer: ArgonReverseArrow.Update: every 300 ms the arrow grows to
/// 1.3 in 35 ms (Out) and relaxes in 250 ms (Out). `anim_start` is the repeat's lifetime start.
pub fn arrow_pulse(t: f64, anim_start: f64) -> f32 {
    let loop_t = (t - anim_start).rem_euclid(300.0);
    let s = if loop_t < 35.0 {
        1.0 + 0.3 * out_quad(loop_t / 35.0)
    } else {
        1.3 - 0.3 * out_quad((loop_t - 35.0) / 250.0).min(1.0)
    };
    s as f32
}

/// Slider ball alpha. lazer: ArgonSliderBall.updateStateTransforms (`FadeInFromZero(200, OutQuint)` at the
/// start time, `FadeOut(50, OutQuint)` at the end).
pub fn ball_alpha(t: f64, start: f64, end: f64) -> f32 {
    if t < start {
        return 0.0;
    }
    (out_quint(progress(t, start, 200.0)) * (1.0 - out_quint(progress(t, end, 50.0)))) as f32
}

/// Follow circle `(scale, alpha)`; scale is relative to the ball (`FOLLOW_AREA` when fully grown).
/// `last_tick` is the time of the latest tick or repeat at or before `t` (hit exactly on time).
/// lazer: DefaultFollowCircle / ArgonFollowCircle OnSliderPress (`ScaleTo(2.4, 300, OutQuint)`,
/// `FadeIn(300, OutQuint)`), OnSliderTick (pulse to 2.4 * 1.08 in 40 ms then back in 200 ms, only when the
/// circle is at least 98 % grown), OnSliderEnd (`ScaleTo(1, 300, OutQuint)`, `FadeOut(150, OutQuint)`).
pub fn follow_look(t: f64, start: f64, end: f64, last_tick: Option<f64>) -> Option<(f32, f32)> {
    if t < start || t >= end + SLIDER_LINGER {
        return None;
    }
    let full = FOLLOW_AREA as f64;
    let grown = |at: f64| 1.0 + (full - 1.0) * out_quint(progress(at, start, 300.0));
    if t >= end {
        let e = t - end;
        let scale = full + (1.0 - full) * out_quint(progress(t, end, 300.0));
        let alpha = 1.0 - out_quint(e / 150.0).min(1.0);
        return Some((scale as f32, alpha as f32));
    }
    let alpha = out_quint(progress(t, start, 300.0));
    let mut scale = grown(t);
    if let Some(tk) = last_tick {
        let base = grown(tk);
        if base >= full * 0.98 {
            let dt = t - tk;
            if dt < 40.0 {
                scale = base + (full * 1.08 - base) * out_quint(dt / 40.0);
            } else if dt < 240.0 {
                scale = full * 1.08 + (full - full * 1.08) * out_quint((dt - 40.0) / 200.0);
            }
        }
    }
    Some((scale as f32, alpha as f32))
}

/// Spinner disc and centre scale. lazer: ArgonSpinnerDisc.updateStateTransforms: from `preempt / 2` after
/// it appears the disc grows to 0.2 over `preempt / 4` (OutQuint) and the centre to 0.3; from the start time
/// the disc grows to 1 and the centre to 0.8 over `preempt / 2`; after the end (hit) the disc grows to 1.2
/// over 320 ms (Out). Returns `(disc scale, centre scale)`.
pub fn spinner_scales(t: f64, start: f64, end: f64, preempt: f64) -> (f32, f32) {
    let appear = start - preempt;
    let a = out_quint(progress(t, appear + preempt / 2.0, preempt / 4.0));
    let b = out_quint(progress(t, start, preempt / 2.0));
    let hit = out_quad(progress(t, end, 320.0));
    let disc = (0.2 * a + 0.8 * b) * (1.0 + 0.2 * hit);
    let centre = 0.3 * a + 0.5 * b;
    (disc as f32, centre as f32)
}

/// Whole spinner opacity. lazer: DrawableSpinner.UpdateHitStateTransforms `FadeOut(240)` after the end;
/// before that fully opaque from the moment it appears (the disc starts at scale 0).
pub fn spinner_alpha(t: f64, start: f64, end: f64, preempt: f64) -> f32 {
    if t < start - preempt {
        return 0.0;
    }
    (1.0 - progress(t, end, SPINNER_FADE_OUT)) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    // Object at start 1000 ms, preempt 600, fade-in 400 (AR 9): appears at 400.
    fn look(t: f64) -> Option<CircleLook> {
        circle_look(t, 1000.0, 600.0, 400.0)
    }

    #[test]
    fn not_drawn_before_appear() {
        assert!(look(399.0).is_none());
    }

    #[test]
    fn fade_and_approach_100ms_after_appear() {
        // t = 500: circle alpha 100/400; approach scale 4 - 3 * 100/600; approach alpha 0.9 * 100/min(800, 600).
        let l = look(500.0).unwrap();
        assert!((l.alpha - 0.25).abs() < 1e-6);
        let a = l.approach.unwrap();
        assert!((a.scale - 3.5).abs() < 1e-5);
        assert!((a.alpha - 0.15).abs() < 1e-5);
        assert!((l.dim - 195.0 / 255.0).abs() < 1e-6);
    }

    #[test]
    fn fade_and_approach_100ms_before_hit() {
        // t = 900: fully faded in; approach scale 4 - 3 * 500/600 = 1.5; approach alpha 0.9 * 500/600 = 0.75.
        let l = look(900.0).unwrap();
        assert_eq!(l.alpha, 1.0);
        let a = l.approach.unwrap();
        assert!((a.scale - 1.5).abs() < 1e-5);
        assert!((a.alpha - 0.75).abs() < 1e-6);
        // Dim lifted: 400 ms before the hit the 100 ms ramp starts (t 600..700), so at 900 it is white.
        assert_eq!(l.dim, 1.0);
    }

    #[test]
    fn dim_ramp_midpoint() {
        let l = look(650.0).unwrap();
        let want = (195.0 / 255.0 + (1.0 - 195.0 / 255.0) * 0.5) as f32;
        assert!((l.dim - want).abs() < 1e-6);
    }

    #[test]
    fn hit_piece_fades_over_800_ms() {
        let l = look(1000.0).unwrap();
        assert_eq!(l.alpha, 1.0);
        assert!(l.approach.is_none());
        assert_eq!(l.since_hit, Some(0.0));
        let mid = look(1400.0).unwrap();
        assert!((mid.alpha - 0.25).abs() < 1e-6, "OutQuad at 0.5 is 0.75, so alpha 0.25: {}", mid.alpha);
        assert!(look(1799.0).unwrap().alpha < 0.01);
        assert!(look(1800.0).is_none());
    }

    #[test]
    fn spinner_grows_in_two_steps_and_pops_out() {
        // preempt 600: appears at 400, starts growing at 700, 0.2 by 850, full by 1300.
        assert_eq!(spinner_scales(699.0, 1000.0, 3000.0, 600.0), (0.0, 0.0));
        let (d, c) = spinner_scales(900.0, 1000.0, 3000.0, 600.0);
        assert!((d - 0.2).abs() < 1e-3 && (c - 0.3).abs() < 1e-3);
        let (d, c) = spinner_scales(2000.0, 1000.0, 3000.0, 600.0);
        assert!((d - 1.0).abs() < 1e-3 && (c - 0.8).abs() < 1e-3);
        let (d, _) = spinner_scales(3320.0, 1000.0, 3000.0, 600.0);
        assert!((d - 1.2).abs() < 1e-3);
    }

    #[test]
    fn snaking_in_takes_a_third_of_preempt() {
        // slider start 1000, preempt 600: snake-in from 400 to 600.
        let r = |t| snake_range(t, 1000.0, 600.0, 1, 0, 0.0);
        assert_eq!(r(400.0), (0.0, 0.0));
        assert!((r(500.0).1 - 0.5).abs() < 1e-12);
        assert_eq!(r(700.0), (0.0, 1.0));
    }

    #[test]
    fn snaking_out_on_last_span() {
        // Single span, half way: the tail end of the body is gone up to 0.5.
        assert_eq!(snake_range(1500.0, 1000.0, 600.0, 1, 0, 0.5), (0.5, 1.0));
        // Two spans, second span (odd) going back: body shrinks from the far end.
        assert_eq!(snake_range(1500.0, 1000.0, 600.0, 2, 1, 0.25), (0.0, 0.25));
    }

    #[test]
    fn easing_end_points() {
        assert_eq!(out_quint(0.0), 0.0);
        assert!((out_quint(1.0) - 1.0).abs() < 1e-12);
        assert!((out_quad(0.5) - 0.75).abs() < 1e-12);
        assert!(out_elastic_half(0.0).abs() < 1e-9);
        assert!((out_elastic_half(1.0) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn follow_circle_grows_then_shrinks() {
        assert_eq!(follow_look(900.0, 1000.0, 2000.0, None), None);
        let (s, a) = follow_look(2000.0, 1000.0, 2000.0, None).unwrap();
        assert!((s - FOLLOW_AREA).abs() < 1e-3 && (a - 1.0).abs() < 1e-3);
        let (s, a) = follow_look(2150.0, 1000.0, 2000.0, None).unwrap();
        assert!(s < FOLLOW_AREA && s > 1.0 && a < 0.01);
    }

    #[test]
    fn tick_pops_in_and_fades_on_hit() {
        let (a, s) = tick_look(1075.0, 1000.0, 1500.0).unwrap();
        assert!((a - 0.5).abs() < 1e-6 && s > 0.5);
        assert!(tick_look(1650.0, 1000.0, 1500.0).is_none());
    }
}
