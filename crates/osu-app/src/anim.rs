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

/// osu-framework Easing.Out / OutQuad (the one in `osu_ui::Easing`).
#[inline]
pub fn out_quad(x: f64) -> f64 {
    osu_ui::Easing::OutQuad.apply(x)
}

/// osu-framework Easing.OutQuint.
#[inline]
pub fn out_quint(x: f64) -> f64 {
    osu_ui::Easing::OutQuint.apply(x)
}

/// osu-framework Easing.OutElasticHalf.
#[inline]
pub fn out_elastic_half(x: f64) -> f64 {
    osu_ui::Easing::OutElasticHalf.apply(x)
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
/// lazer: SRGBColour.cs SRGBColour.operator *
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
/// lazer: DrawableHitCircle.cs DrawableHitCircle.UpdateInitialTransforms, UpdateStartTimeStateTransforms; ArgonMainCirclePiece.cs ArgonMainCirclePiece.updateStateTransforms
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
/// lazer: DrawableSliderTick.cs DrawableSliderTick.UpdateHitStateTransforms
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

/// lazer: SnakingSliderBody.UpdateProgress. Returns the visible part of the path as fractions of its length.
/// With snaking in off the body starts whole; with snaking out off it stays whole on the last span.
/// `span`/`span_progress` are `Slider.SpanAt`/`ProgressAt` of the completion (0 until the head is hit).
pub fn snake_range(
    t: f64,
    start: f64,
    preempt: f64,
    span_count: i32,
    span: i32,
    span_progress: f64,
    (snaking_in, snaking_out): (bool, bool),
) -> (f64, f64) {
    let mut s = 0.0;
    let mut e = if snaking_in { clamp01((t - (start - preempt)) / (preempt / 3.0)) } else { 1.0 };
    if span >= span_count - 1 {
        if span.min(span_count - 1) % 2 == 1 {
            s = 0.0;
            e = if snaking_out { span_progress } else { 1.0 };
        } else {
            s = if snaking_out { span_progress } else { 0.0 };
        }
    }
    if s > e { (e, s) } else { (s, e) }
}

/// Slider body alpha. lazer: DrawableSlider.UpdateInitialTransforms (`Body.FadeInFromZero(TimeFadeIn)`),
/// UpdateHitStateTransforms (`Body.FadeOut(40)` when the head was hit and snaking out is on; with a missed head the
/// body only takes part in the slider's own `FadeOut(240)`).
pub fn slider_body_alpha(t: f64, start: f64, end: f64, preempt: f64, fade_in: f64, head_hit: bool, snaking_out: bool) -> f32 {
    let appear = start - preempt;
    let out = if head_hit && snaking_out { 1.0 - progress(t, end, 40.0) } else { 1.0 };
    (progress(t, appear, fade_in) * out) as f32
}

/// lazer: DrawableHitCircle.UpdateHitStateTransforms / DrawableSliderTail.UpdateHitStateTransforms:
/// with hit animations off the whole drawable `FadeOut(60, Out)` at the hit (the piece's own hit
/// transforms still run underneath). Multiplier for a piece's alpha `e` ms after its hit.
pub const HIT_ROOT_FADE: f64 = 60.0;

pub fn hit_root_fade(since_hit: Option<f64>, hit_animations: bool) -> f32 {
    if hit_animations {
        return 1.0;
    }
    match since_hit {
        Some(e) => (1.0 - out_quad(progress(e, 0.0, HIT_ROOT_FADE))) as f32,
        None => 1.0,
    }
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
/// `FadeOut().Delay(preempt / 3 for the first repeat when snaking in is on).FadeIn(150)`; later repeats fade over
/// `min(SpanDuration, 150)`).
pub fn arrow_alpha(t: f64, repeat_appear: f64, repeat_index: i32, slider_preempt: f64, span_duration: f64, snaking_in: bool) -> f32 {
    let (delay, fade) = if repeat_index > 0 {
        (0.0, span_duration.min(150.0))
    } else if snaking_in {
        (slider_preempt / 3.0, 150.0)
    } else {
        (0.0, 150.0)
    };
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
