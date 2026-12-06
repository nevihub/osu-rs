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
///
/// The framework interpolates colours in linear light (PROVEN on the spinner's middle: oracle G 0.876 and 0.296), so the
/// ramp runs in linear light and the factor is its sRGB value. lazer: `SRGBColour` interpolation.
pub fn dim_at(t: f64, start: f64) -> f32 {
    let k = progress(t, start - MISS_WINDOW, 100.0);
    if k >= 1.0 {
        return 1.0;
    }
    let from = linear_from_srgb(195.0 / 255.0);
    srgb_from_linear(from + (1.0 - from) * k) as f32
}

/// A colour times a grey factor the way the framework multiplies colours: in linear light, unless one side is white.
/// lazer: `SRGBColour.operator *` (what a child's colour does to its parent's in `DrawColourInfo`).
pub fn tinted(c: [f32; 3], factor: f32) -> [f32; 3] {
    if factor == 1.0 {
        return c;
    }
    let f = linear_from_srgb(f64::from(factor));
    c.map(|v| if v == 1.0 { factor } else { srgb_from_linear(linear_from_srgb(f64::from(v)) * f) as f32 })
}

/// A colour times another one, channel by channel, in linear light (white on either side leaves the other).
pub fn tinted_by(c: [f32; 3], t: [f32; 3]) -> [f32; 3] {
    let mut out = c;
    for i in 0..3 {
        out[i] = if t[i] == 1.0 {
            c[i]
        } else if c[i] == 1.0 {
            t[i]
        } else {
            srgb_from_linear(linear_from_srgb(f64::from(c[i])) * linear_from_srgb(f64::from(t[i]))) as f32
        };
    }
    out
}

/// The linear-light value of an sRGB-encoded channel (0..1).
pub fn linear_from_srgb(c: f64) -> f64 {
    if c <= 0.040_45 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// The sRGB-encoded value of a linear-light channel (0..1).
pub fn srgb_from_linear(c: f64) -> f64 {
    if c <= 0.003_130_8 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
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
        // lazer: DrawableHitCircle.UpdateStartTimeStateTransforms: the approach circle fades out in 50 ms at the
        // start time whatever happens to the circle.
        let approach = Approach {
            scale: (4.0 - 3.0 * progress(t, appear, preempt)) as f32,
            alpha: (0.9 * progress(t, appear, (fade_in * 2.0).min(preempt)) * (1.0 - progress(t, start, 50.0))) as f32,
        };
        Some(CircleLook { alpha, dim, approach: Some(approach), since_hit: None })
    } else {
        let e = t - hit;
        let alpha = 1.0 - out_quad(e / CIRCLE_LIFETIME);
        Some(CircleLook { alpha: alpha as f32, dim: 1.0, approach: None, since_hit: Some(e) })
    }
}

/// What happened to a hit circle, slider head, tick or repeat, as far as the clock has got.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fate {
    /// No result yet.
    Pending,
    /// Hit; the result came at this map time.
    Hit(f64),
    /// Missed; the result came at this map time.
    Miss(f64),
}

/// lazer: DrawableHitCircle.UpdateHitStateTransforms: a missed circle (or slider head) fades out over 100 ms
/// from the miss. Before the result it looks like a pending circle: fully formed, waiting.
pub fn circle_look_fate(t: f64, start: f64, fate: Fate, preempt: f64, fade_in: f64) -> Option<CircleLook> {
    match fate {
        Fate::Hit(h) => circle_look_at(t, start, h, preempt, fade_in),
        Fate::Pending => circle_look_at(t, start, f64::INFINITY, preempt, fade_in),
        Fate::Miss(m) => {
            if t >= m + MISS_FADE {
                return None;
            }
            let mut look = circle_look_at(t, start, f64::INFINITY, preempt, fade_in)?;
            look.alpha *= (1.0 - progress(t, m, MISS_FADE)) as f32;
            Some(look)
        }
    }
}

/// The look of a circle (or slider head) with the Classic mod's early fade: one that is not hit fades out over `meh - ok` ms from
/// `start + ok`, so it is gone when its Meh window ends. A hit circle looks as without the mod.
/// lazer: OsuModClassic.applyEarlyFading (`ApplyCustomUpdateState` of the hit circle: `dho.Delay(okWindow).FadeOut(mehWindow - okWindow)` from
/// `StateUpdateTime` = the start time, for every state but Hit; the Miss fade-out that follows starts from alpha 0).
pub fn classic_circle_look(t: f64, start: f64, fate: Fate, preempt: f64, fade_in: f64, ok: f64, meh: f64) -> Option<CircleLook> {
    let mut look = circle_look_fate(t, start, fate, preempt, fade_in)?;
    if !matches!(fate, Fate::Hit(_)) {
        look.alpha *= (1.0 - progress(t, start + ok, meh - ok)) as f32;
    }
    Some(look)
}

/// The horizontal offset, in playfield pixels, `e` ms after a shake began.
/// lazer: DrawableExtensions.Shake (`shakeDuration` 30 for a hit circle and a slider, magnitude 8): +8 over half a duration (OutSine), then
/// -8, +8, -8 over a duration each (InOutSine), then back to 0 over half a duration (InSine).
pub fn shake_offset(e: f64, duration: f64) -> f32 {
    const MAGNITUDE: f64 = 8.0;
    use std::f64::consts::PI;
    let out_sine = |x: f64| (x * PI / 2.0).sin();
    let in_out_sine = |x: f64| -((PI * x).cos() - 1.0) / 2.0;
    let in_sine = |x: f64| 1.0 - (x * PI / 2.0).cos();
    let half = duration / 2.0;
    let lerp = |a: f64, b: f64, x: f64| a + (b - a) * x;
    if e <= 0.0 {
        return 0.0;
    }
    let v = if e < half {
        lerp(0.0, MAGNITUDE, out_sine(e / half))
    } else if e < half + duration {
        lerp(MAGNITUDE, -MAGNITUDE, in_out_sine((e - half) / duration))
    } else if e < half + 2.0 * duration {
        lerp(-MAGNITUDE, MAGNITUDE, in_out_sine((e - half - duration) / duration))
    } else if e < half + 3.0 * duration {
        lerp(MAGNITUDE, -MAGNITUDE, in_out_sine((e - half - 2.0 * duration) / duration))
    } else if e < 4.0 * duration {
        lerp(-MAGNITUDE, 0.0, in_sine((e - half - 3.0 * duration) / half))
    } else {
        0.0
    };
    v as f32
}

/// lazer: DrawableHitCircle `ArmedState.Miss`: `FadeOut(100)`.
pub const MISS_FADE: f64 = 100.0;

/// A slider tick with a result. lazer: DrawableSliderTick.UpdateHitStateTransforms: a hit fades out in 150 ms
/// (OutQuint) while growing; a miss fades out in the same time without growing. Before its result it sits
/// there as it was at its start time.
pub fn tick_look_fate(t: f64, appear: f64, start: f64, fate: Fate) -> Option<(f32, f32)> {
    match fate {
        Fate::Hit(h) => tick_look(t, appear, h),
        Fate::Pending => tick_look(t.min(start - 1e-6), appear, start),
        Fate::Miss(m) => {
            if t < m {
                return tick_look(t.min(start - 1e-6), appear, start);
            }
            if t >= m + TICK_ANIM {
                return None;
            }
            let (_, scale) = tick_look(start - 1e-6, appear, start)?;
            Some(((1.0 - out_quint((t - m) / TICK_ANIM)) as f32, scale))
        }
    }
}

/// One thing that changes the follow circle of a slider. Times are map ms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FollowEvent {
    /// The slider is tracked now (lazer: `OnSliderPress`).
    Press(f64),
    /// Tracking was lost (`OnSliderRelease`).
    Release(f64),
    /// A tick or repeat was hit (`OnSliderTick`).
    Tick(f64),
    /// The slider ended (`OnSliderEnd`).
    End(f64),
    /// A tick, repeat or the tail was missed (lazer: `OnSliderBreak`; Argon ignores it).
    Break(f64),
    /// The tail was missed: the slider is over without an end animation of the hit kind (`End` for Argon).
    EndMissed(f64),
}

impl FollowEvent {
    pub fn time(self) -> f64 {
        match self {
            FollowEvent::Press(t)
            | FollowEvent::Release(t)
            | FollowEvent::Tick(t)
            | FollowEvent::End(t)
            | FollowEvent::Break(t)
            | FollowEvent::EndMissed(t) => t,
        }
    }
}

/// One animated number: a move from `from` to `to`, or, with `mid`, a pulse out to `mid` in 40 ms and back to
/// `to` in 200 ms (both OutQuint).
#[derive(Clone, Copy)]
struct Chan {
    t0: f64,
    from: f64,
    to: f64,
    dur: f64,
    mid: Option<f64>,
}

impl Chan {
    fn rest(v: f64) -> Self {
        Chan { t0: f64::NEG_INFINITY, from: v, to: v, dur: 1.0, mid: None }
    }

    fn value(&self, t: f64) -> f64 {
        if t <= self.t0 {
            return self.from;
        }
        match self.mid {
            Some(mid) if t < self.t0 + 40.0 => self.from + (mid - self.from) * out_quint(progress(t, self.t0, 40.0)),
            Some(mid) => mid + (self.to - mid) * out_quint(progress(t, self.t0 + 40.0, 200.0)),
            None => self.from + (self.to - self.from) * out_quint(progress(t, self.t0, self.dur)),
        }
    }
}

/// The follow circle `(scale, alpha)` at `t` after `events` (oldest first; events after `t` are ignored).
/// lazer: ArgonFollowCircle `OnSliderPress` (scale to 2.4 and fade in, 300 ms OutQuint), `OnSliderRelease`
/// (scale to 2.4 x 1.2 and fade out, 150 ms), `OnSliderEnd` (scale to 1 in 300 ms, fade out in 150 ms),
/// `OnSliderTick` (a pulse to 2.4 x 1.08, only while at least 98 % grown). A new transform on a property
/// starts from the value the property has at that moment.
pub fn follow_from_events(events: &[FollowEvent], t: f64) -> (f32, f32) {
    let full = f64::from(FOLLOW_AREA);
    let mut scale = Chan::rest(1.0);
    let mut alpha = Chan::rest(0.0);
    for e in events {
        let et = e.time();
        if et > t {
            continue;
        }
        let mut s_now = scale.value(et);
        let a_now = alpha.value(et);
        match e {
            FollowEvent::Press(_) => {
                if a_now < 1e-4 {
                    s_now = 1.0;
                }
                scale = Chan { t0: et, from: s_now, to: full, dur: 300.0, mid: None };
                alpha = Chan { t0: et, from: a_now, to: 1.0, dur: 300.0, mid: None };
            }
            FollowEvent::Release(_) => {
                scale = Chan { t0: et, from: s_now, to: full * 1.2, dur: 150.0, mid: None };
                alpha = Chan { t0: et, from: a_now, to: 0.0, dur: 150.0, mid: None };
            }
            FollowEvent::Break(_) => {}
            FollowEvent::End(_) | FollowEvent::EndMissed(_) => {
                scale = Chan { t0: et, from: s_now, to: 1.0, dur: 300.0, mid: None };
                alpha = Chan { t0: et, from: a_now, to: 0.0, dur: 150.0, mid: None };
            }
            FollowEvent::Tick(_) => {
                if s_now >= full * 0.98 {
                    scale = Chan { t0: et, from: s_now, to: full, dur: 240.0, mid: Some(full * 1.08) };
                }
            }
        }
    }
    (scale.value(t) as f32, alpha.value(t) as f32)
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
/// UpdateHitStateTransforms (`Body.FadeOut(40)` when the head was hit and snaking out is on; with a missed head the
/// body only takes part in the slider's own `FadeOut(240)`).
pub fn slider_body_alpha(t: f64, start: f64, end: f64, preempt: f64, fade_in: f64, head_hit: bool) -> f32 {
    let appear = start - preempt;
    let out = if head_hit { 1.0 - progress(t, end, 40.0) } else { 1.0 };
    (progress(t, appear, fade_in) * out) as f32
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

/// Opacity of the legacy kiai flash on every circle piece at map time `t`: lazer flashes the circle sprite's additive
/// copy on each beat of a kiai section.
///
/// lazer: LegacyKiaiFlashingDrawable.OnNewBeat (`FadeTo(0.3).Then().FadeOut(max(80, beatLength - 80), OutSine)`, only
/// when the effect point is kiai) fired by BeatSyncedContainer.Update (beat length doubled until at least 50 ms, the
/// transform starts at the last beat). The container fires one frame after the beat, so the kiai state is read 1 ms
/// after the beat time. STRONG: from the source; no screenshot.
// shortcut: the effect point is read at the beat, not at the frame that fires the event (differs by under one frame).
pub fn kiai_flash(t: f64, cp: &osu_core::ControlPoints) -> f32 {
    const OPACITY: f64 = 0.3;
    let tp = cp.timing_point_at(t);
    let mut beat = tp.beat_length;
    if beat.is_nan() || beat <= 0.0 {
        return 0.0;
    }
    while beat < 50.0 {
        beat *= 2.0;
    }
    let since = (t - tp.time).rem_euclid(beat);
    if !cp.effect_point_at(t - since + 1.0).kiai {
        return 0.0;
    }
    let dur = (beat - 80.0).max(80.0);
    if since >= dur {
        return 0.0;
    }
    (OPACITY * (1.0 - (since / dur * std::f64::consts::FRAC_PI_2).sin())) as f32
}

/// The additive tint of the kiai flash for a combo colour (RGB 0..1).
/// lazer: LegacyMainCirclePiece.LoadComplete `kiaiTintColour`: every channel gets `max(25, 300 - R - G - B)` added
/// (in 0..255 units, channels truncated to bytes), capped at 255.
pub fn kiai_tint(c: [f32; 3]) -> [f32; 3] {
    let b = |v: f32| (v * 255.0) as i32;
    let add = (300 - b(c[0]) - b(c[1]) - b(c[2])).max(25);
    let f = |v: f32| ((b(v) + add).min(255)) as f32 / 255.0;
    [f(c[0]), f(c[1]), f(c[2])]
}

/// lazer: the alpha of the legacy spinner's `spin` picture with no tick hit yet (`LegacySpinner.UpdateStateTransforms`):
/// `FadeInFromZero` over half the fade-in time before the start, then `FadeOutFromOne` over the last `min(400, duration)` ms.
pub fn spin_idle_alpha(t: f64, start: f64, end: f64, fade_in: f64) -> f64 {
    let len = 400.0f64.min(end - start);
    progress(t, start - fade_in / 2.0, fade_in / 2.0) * (1.0 - progress(t, end - len, len))
}

/// lazer: `spin.FadeOut(300)` of a hit spinner tick at `at`, where the `spin` picture's alpha was `from` (the framework
/// reads the start value when the transform first applies): the value of that fade at `t`.
pub fn spin_tick_fade(t: f64, at: f64, from: f64) -> f64 {
    from * (1.0 - progress(t, at, 300.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kiai_tint_adds_to_dark_colours() {
        // R+G+B = 300 -> add 25; black -> add 300 capped at 255.
        let t = kiai_tint([100.0 / 255.0, 100.0 / 255.0, 100.0 / 255.0]);
        assert!((t[0] - 125.0 / 255.0).abs() < 1e-6);
        assert_eq!(kiai_tint([0.0, 0.0, 0.0]), [1.0, 1.0, 1.0]);
    }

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
    fn a_dimmed_combo_colour_is_the_product_in_linear_light() {
        // lazer's oracle: the combo colour (0.0734, 0.5065, 1.0417) under the dim 195/255 draws (0.0448, 0.3812, 0.7971)
        let t = tinted([0.0734, 0.5065, 1.0417], 195.0 / 255.0);
        for (got, want) in t.iter().zip([0.0448, 0.3812, 0.7971]) {
            assert!((got - want).abs() < 6e-4, "{t:?}");
        }
        assert_eq!(tinted([0.2, 0.4, 0.6], 1.0), [0.2, 0.4, 0.6]);
        assert_eq!(tinted([1.0, 1.0, 1.0], 0.5), [0.5, 0.5, 0.5]);
        assert_eq!(tinted_by([0.2, 1.0, 0.6], [1.0, 0.5, 1.0]), [0.2, 0.5, 0.6]);
    }

    #[test]
    fn dim_ramp_midpoint() {
        let l = look(650.0).unwrap();
        // halfway in linear light, not in the encoded value
        let from = linear_from_srgb(195.0 / 255.0);
        let want = srgb_from_linear(from + (1.0 - from) * 0.5) as f32;
        assert!((l.dim - want).abs() < 1e-6);
        assert!(l.dim > ((195.0 / 255.0 + 1.0) / 2.0) as f32, "linear-light midpoint is brighter than the encoded one");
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

    #[test]
    fn missed_circle_fades_out_in_100_ms_from_the_miss() {
        // Object at 1000 ms, preempt 600, fade-in 400; missed at 1166.
        let at = |t: f64| circle_look_fate(t, 1000.0, Fate::Miss(1166.0), 600.0, 400.0);
        assert!((at(1100.0).unwrap().alpha - 1.0).abs() < 1e-6);
        assert!((at(1216.0).unwrap().alpha - 0.5).abs() < 1e-6);
        assert!(at(1266.0).is_none());
        // Never shown as hit, and the approach circle is gone 50 ms after the start time.
        assert!(at(1216.0).unwrap().since_hit.is_none());
        assert_eq!(at(1060.0).unwrap().approach.unwrap().alpha, 0.0);
    }

    #[test]
    fn pending_circle_waits_after_its_start_time() {
        let l = circle_look_fate(1100.0, 1000.0, Fate::Pending, 600.0, 400.0).unwrap();
        assert_eq!(l.alpha, 1.0);
        assert!(l.since_hit.is_none());
    }

    #[test]
    fn follow_circle_follows_press_release_and_end() {
        let ev = [FollowEvent::Press(1000.0), FollowEvent::Release(1500.0), FollowEvent::Press(1700.0), FollowEvent::End(2400.0)];
        assert_eq!(follow_from_events(&ev, 999.0), (1.0, 0.0));
        let (s, a) = follow_from_events(&ev, 1300.0);
        assert!((s - FOLLOW_AREA).abs() < 0.01 && a > 0.99);
        // 150 ms after the release it has faded out, grown to 1.2 times.
        let (s, a) = follow_from_events(&ev, 1650.0);
        assert!(a < 0.01 && (s - FOLLOW_AREA * 1.2).abs() < 0.05, "{s} {a}");
        // Pressed again while invisible: starts from scale 1.
        let (s, _) = follow_from_events(&ev, 1700.0);
        assert!((s - 1.0).abs() < 1e-4);
        let (s, a) = follow_from_events(&ev, 2800.0);
        assert!((s - 1.0).abs() < 0.01 && a < 0.01);
    }

    #[test]
    fn follow_circle_pulses_on_a_tick_only_when_grown() {
        let grown = [FollowEvent::Press(0.0), FollowEvent::Tick(1000.0)];
        let (peak, _) = follow_from_events(&grown, 1040.0);
        assert!((peak - FOLLOW_AREA * 1.08).abs() < 1e-3);
        let early = [FollowEvent::Press(0.0), FollowEvent::Tick(20.0)];
        let (s, _) = follow_from_events(&early, 60.0);
        assert!(s < FOLLOW_AREA, "{s}");
    }
}
