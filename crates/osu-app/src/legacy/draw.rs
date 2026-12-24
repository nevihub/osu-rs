//! Drawing the hit objects, judgements and cursor with the legacy skin's pictures.
//!
//! Every function names the lazer piece it follows. Times are map ms, positions playfield units
//! (the spinner and the cursor have their own space, see their functions).

use super::{CircleSet, Img, JudgeSet, Legacy};
use crate::anim::{out_quad, progress, Approach, FollowEvent};
use crate::input::SpinnerBonus;
use osu_render::{Blend, Color, Scene, SliderId};

/// How long the hit lighting lasts: 200 ms in, 200 ms hold, 1000 ms out.
pub const LIGHTING_LIFE: f64 = 1400.0;

/// lazer: LegacyMainCirclePiece `legacy_fade_duration`.
const HIT_FADE: f64 = 240.0;

/// The look of one circle piece for one frame.
#[derive(Clone, Copy)]
pub struct PieceArgs {
    pub center: [f32; 2],
    /// `HitObject.Scale`.
    pub scale: f32,
    pub accent: Color,
    /// lazer: DrawableOsuHitObject.applyDim, a colour factor.
    pub dim: f32,
    /// Fade-in (or miss fade) alpha before the hit.
    pub alpha: f32,
    /// The Hidden mod's fade of the piece (1 without Hidden); already part of `alpha`, and kept apart because the
    /// hit animation replaces `alpha` but is a child of the faded parent in lazer (`OsuModHidden.applyHiddenState`).
    pub hidden: f32,
    /// A further alpha factor for the whole piece (the slider's fade-out, a repeat's fade-out).
    pub fade: f32,
    /// Milliseconds since the hit, once hit.
    pub since_hit: Option<f64>,
    /// lazer: `OsuRulesetSetting.HitAnimations`. Off: the drawable's own 60 ms (Out) fade multiplies the piece
    /// (see [`crate::anim::hit_root_fade`]) and a version > 1.0 number skips its own short fade.
    pub hit_animations: bool,
    /// The combo number, `None` for pieces without one.
    pub number: Option<u32>,
    /// Opacity of the additive kiai flash on the circle picture (`anim::kiai_flash`; 0 outside kiai).
    pub kiai: f32,
}

/// Decimal digits of `n` in `buf`.
fn digits(n: u32, buf: &mut [u8; 12]) -> &str {
    let mut i = buf.len();
    let mut n = n;
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    std::str::from_utf8(&buf[i..]).unwrap_or("0")
}

fn grey(dim: f32, alpha: f32) -> Color {
    [dim, dim, dim, alpha]
}

impl Legacy {
    /// lazer: LegacyMainCirclePiece, the circle picture. After the hit it fades out over 240 ms (linear) while
    /// growing to 1.4 (Out), as `updateStateTransforms` does.
    pub fn circle_back(&self, scene: &mut Scene, set: &CircleSet, p: &PieceArgs) {
        let (alpha, k) = hit_look(p);
        // lazer: the dim is the object's colour and the combo colour the picture's: the framework multiplies them in linear light.
        let tint = crate::anim::tinted([p.accent[0], p.accent[1], p.accent[2]], p.dim);
        let col = [tint[0], tint[1], tint[2], alpha * p.fade];
        crate::drawlog::layer("circle");
        set.circle.draw_k(scene, p.center, p.scale * k, 0.0, col, Blend::Alpha);
        if p.kiai > 0.0 {
            crate::drawlog::layer("circle-kiai");
            // lazer: LegacyKiaiFlashingDrawable: a second copy of the circle, additive, tinted by `kiaiTintColour`,
            // inside the same container (`CircleSprite.Colour` = the combo colour), so its colour is combo colour times
            // tint, and it shares the piece's hit transform and the object's dim.
            let t = crate::anim::kiai_tint([p.accent[0], p.accent[1], p.accent[2]]);
            let t = crate::anim::tinted(crate::anim::tinted_by([p.accent[0], p.accent[1], p.accent[2]], t), p.dim);
            let c = [t[0], t[1], t[2], alpha * p.fade * p.kiai];
            set.circle.draw_k(scene, p.center, p.scale * k, 0.0, c, Blend::Additive);
        }
    }

    /// The overlay layer of the piece: the overlay and the number, in the order `HitCircleOverlayAboveNumber`
    /// says (overlay on top by default).
    /// lazer: LegacyMainCirclePiece.cs LegacyMainCirclePiece.load, updateStateTransforms
    pub fn circle_front(&self, scene: &mut Scene, set: &CircleSet, p: &PieceArgs) {
        let (alpha, k) = hit_look(p);
        let over = |scene: &mut Scene| {
            if let Some(o) = &set.overlay {
                crate::drawlog::layer("overlay");
                o.draw_k(scene, p.center, p.scale * k, 0.0, grey(p.dim, alpha * p.fade), Blend::Alpha);
            }
        };
        if !set.overlay_above_number {
            over(scene);
        }
        if let (Some(n), Some(font)) = (p.number, &self.number) {
            // lazer: LegacyMainCirclePiece.updateStateTransforms: skins newer than 1.0 only fade the number out
            // (in 240 / 4 ms), and with hit animations off that fade is bypassed (the drawable's 60 ms fade still applies);
            // older ones scale and fade it with the circle.
            let (na, nk) = match p.since_hit {
                Some(e) if self.version > 1.0 && p.hit_animations => ((1.0 - progress(e, 0.0, HIT_FADE / 4.0) as f32) * p.hidden, 1.0),
                Some(_) if self.version > 1.0 => (p.hidden * crate::anim::hit_root_fade(p.since_hit, false), 1.0),
                _ => (alpha, k),
            };
            let mut buf = [0u8; 12];
            // lazer: OsuLegacySkinTransformer HitCircleText: a blanket 0.8 scale.
            crate::drawlog::layer("number");
            if crate::drawlog::on() {
                crate::drawlog::text(p.center, p.scale * nk * 0.8, grey(p.dim, na * p.fade), false, digits(n, &mut buf));
            }
            scene.sprite_text(font, p.center, [0.5, 0.5], p.scale * nk * 0.8, grey(p.dim, na * p.fade), Blend::Alpha, digits(n, &mut buf));
        }
        if set.overlay_above_number {
            over(scene);
        }
    }

    /// A whole circle piece: circle, then overlay layer.
    pub fn circle(&self, scene: &mut Scene, set: &CircleSet, p: &PieceArgs) {
        self.circle_back(scene, set, p);
        self.circle_front(scene, set, p);
    }

    /// lazer: LegacyApproachCircle: the picture tinted by the combo colour, `ap.scale` times its size.
    pub fn approach_circle(&self, scene: &mut Scene, center: [f32; 2], scale: f32, accent: Color, ap: Approach) {
        if let Some(img) = &self.approach {
            crate::drawlog::layer("approach");
            img.draw_k(scene, center, scale * ap.scale, 0.0, [accent[0], accent[1], accent[2], ap.alpha], Blend::Alpha);
        }
    }

    /// lazer: LegacySliderBody + LegacyDrawableSliderPath.ColourAt. An empty `points` reuses the mesh of `id`.
    #[allow(clippy::too_many_arguments)]
    pub fn slider_body(&self, scene: &mut Scene, id: SliderId, points: &[[f32; 2]], scale: f32, accent: Color, dim: f32, alpha: f32, range: (f32, f32), traceable: bool) {
        // lazer: GetBodyAccentColour: the track override or the combo colour at opacity 0.7.
        let track = self.slider_track.unwrap_or(accent);
        let c = |v: Color| [v[0] * dim, v[1] * dim, v[2] * dim, v[3]];
        // lazer: ColourAt: outer = AccentColour.Darken(0.1), inner = lighten(AccentColour, 0.5).
        let outer = c([track[0] / 1.1, track[1] / 1.1, track[2] / 1.1, 0.7]);
        let inner = c([lighten(track[0], 0.5), lighten(track[1], 0.5), lighten(track[2], 0.5), 0.7]);
        let (outer, inner, border) = if traceable {
            // lazer: OsuModTraceable.applySliderState: `AccentColour = accent.Opacity(0)` (the track is invisible, the shadow stays),
            // `BorderColour = accent` (the combo colour at full opacity, not the skin's border).
            ([outer[0], outer[1], outer[2], 0.0], [inner[0], inner[1], inner[2], 0.0], c(accent))
        } else {
            (outer, inner, c(self.slider_border))
        };
        // lazer: LegacySliderBody shadow_portion = 1 - LEGACY_CIRCLE_RADIUS / OBJECT_RADIUS, border_portion 0.1875,
        // the shadow colour is black at opacity 0.25. The path radius is OBJECT_RADIUS * scale.
        let shadow_portion = 1.0 - elements_circle_radius() / 64.0;
        scene.slider_body_gradient(id, points, 64.0 * scale, border, outer, inner, shadow_portion, 0.25, 0.1875, alpha, range.0, range.1);
    }

    /// lazer: DrawableSliderTick with the legacy `sliderscorepoint`: the picture at the tick's place, `k` times its size.
    pub fn score_point(&self, scene: &mut Scene, center: [f32; 2], scale: f32, k: f32, alpha: f32) {
        if let Some(img) = &self.score_point {
            crate::drawlog::layer("tick");
            img.draw_k(scene, center, scale * k, 0.0, [1.0, 1.0, 1.0, alpha], Blend::Alpha);
        }
    }

    /// lazer: LegacyReverseArrow. `appear` is the repeat's animation start; `hit` the hit time once hit.
    #[allow(clippy::too_many_arguments)]
    pub fn reverse_arrow(&self, scene: &mut Scene, center: [f32; 2], scale: f32, angle: f32, t: f64, appear: f64, hit: Option<f64>, span_duration: f64, accent: Color, dim: f32, alpha: f32) {
        let Some(a) = &self.arrow else { return };
        crate::drawlog::layer("arrow");
        let (k, rot) = match hit {
            Some(h) => (1.0 + 0.4 * out_quad(progress(t, h, span_duration.min(300.0))) as f32, 0.0),
            None => {
                let loop_t = (t - appear).rem_euclid(300.0);
                if a.rotates {
                    let f = (loop_t / 300.0) as f32;
                    (1.3 + (1.0 - 1.3) * f, (5.625 + (-5.625 - 5.625) * f).to_radians())
                } else {
                    (1.3 + (1.0 - 1.3) * out_quad(loop_t / 300.0) as f32, 0.0)
                }
            }
        };
        // lazer: arrow.Colour = black on light combo colours when the picture is the classic skin's.
        let light = accent[0] + accent[1] + accent[2] > 600.0 / 255.0;
        let tint = if a.black_on_light && light { 0.0 } else { 1.0 };
        a.img.draw_k(scene, center, scale * k, angle + rot, [tint * dim, tint * dim, tint * dim, alpha], Blend::Alpha);
    }

    /// lazer: LegacySliderBall (ball frames, `sliderb-nd`, `sliderb-spec`) and LegacyFollowCircle.
    /// `angle` is the direction of travel; `e` the time since the slider started; `follow` the follow circle's
    /// `(scale, alpha)` (relative to the ball) when it is visible. `ball_on` is false from the slider's end: lazer's
    /// LegacySliderBall `FadeOut()`s instantly at `HitStateUpdateTime`, while the follow circle runs its own fade.
    #[allow(clippy::too_many_arguments)]
    pub fn ball(&self, scene: &mut Scene, center: [f32; 2], scale: f32, angle: f32, e: f64, velocity: f64, accent: Color, follow: Option<(f32, f32)>, alpha: f32, ball_on: bool) {
        if let (Some(fc), Some((fs, fa))) = (&self.follow_circle, follow) {
            // lazer: LegacyFollowCircle: the content is drawn at half its size ("2x the hitcircle resolution").
            crate::drawlog::layer("follow-circle");
            fc.at(e).draw_k(scene, center, scale * 0.5 * fs, 0.0, [1.0, 1.0, 1.0, fa * alpha], Blend::Alpha);
        }
        let Some(b) = self.ball.as_ref().filter(|_| ball_on) else { return };
        if let Some(nd) = &b.nd {
            crate::drawlog::layer("ball-nd");
            // lazer: layerNd is un-rotated and tinted (5, 5, 5).
            nd.draw_k(scene, center, scale, 0.0, [5.0 / 255.0, 5.0 / 255.0, 5.0 / 255.0, alpha], Blend::Alpha);
        }
        let delay = osu_skin::SkinStack::slider_ball_frame_delay_ms(velocity);
        let n = b.frames.len();
        if n > 0 {
            crate::drawlog::layer("ball");
            let i = if n == 1 { 0 } else { (((e.max(0.0) + 1e-7) / delay) as usize) % n };
            // lazer: AllowSliderBallTint: the combo colour replaces the skin's `SliderBall` colour.
            let col = if b.allow_tint { accent } else { b.colour };
            b.frames[i].draw_k(scene, center, scale, angle, [col[0], col[1], col[2], alpha], Blend::Alpha);
        }
        if let Some(sp) = &b.spec {
            crate::drawlog::layer("ball-spec");
            sp.draw_k(scene, center, scale, 0.0, [1.0, 1.0, 1.0, alpha], Blend::Additive);
        }
    }

    /// lazer: FollowPointConnection with the legacy `followpoint` animation. `e` is the time since the point
    /// appeared (the animation's own clock).
    pub fn follow_point(&self, scene: &mut Scene, center: [f32; 2], angle: f32, scale: f32, alpha: f32, e: f64) {
        if let Some(a) = &self.follow_point {
            crate::drawlog::layer("follow-point");
            a.at(e).draw_k(scene, center, scale, angle, [1.0, 1.0, 1.0, alpha], Blend::Alpha);
        }
    }

    /// lazer: DrawableJudgement + LegacyJudgementPieceOld, or LegacyJudgementPieceNew when the skin has a particle
    /// image for this result. `e` is the time since the result, `seed` varies the random rotation of a miss and
    /// the particles (lazer rolls `RNG`). `miss` is a miss of a circle or head (not of a tick or tail part).
    #[allow(clippy::too_many_arguments)]
    pub fn judgement(&self, scene: &mut Scene, set: &JudgeSet, pos: [f32; 2], scale: f32, miss: bool, tick_miss: bool, e: f64, seed: u32) {
        // Both pieces fade in over 120 ms and out from 500 ms over 600 ms: nothing is left after 1100 ms.
        if !(0.0..=1100.0).contains(&e) {
            return;
        }
        let multi = set.frames.frames.len() > 1;
        let fade_in = 120.0;
        let alpha = progress(e, 0.0, fade_in) * (1.0 - progress(e, 500.0, 600.0));
        let fade_in_alpha = progress(e, 0.0, fade_in);
        let img = set.frames.at(e);
        let Some(particle) = &set.particle else {
            // lazer: LegacyJudgementPieceOld.PlayAnimation
            // The fixture runs the real seeded cursor/particle stream. The standalone painter
            // also needs a stable angle across redraws when there is no retained playfield.
            let angle = if miss { self.miss_rolls.get(&(seed as usize)).copied().unwrap_or_else(|| hash_range(seed) * 8.6) } else { 0.0 };
            let look = old_look(e, multi, miss, tick_miss, angle, self.version, 1.0, false);
            crate::drawlog::layer("judgement");
            let c = [pos[0], pos[1] + (look.dy * f64::from(scale)) as f32];
            img.draw_k(scene, c, scale * look.k as f32, look.rot.to_radians() as f32, [1.0, 1.0, 1.0, (fade_in_alpha * look.alpha) as f32], Blend::Alpha);
            return;
        };

        // lazer: LegacyJudgementPieceNew. Particles first (Depth = MaxValue puts them behind the main piece).
        // lazer: ParticleExplosion(texture, 150, 1600) in a 140 x 140 box, restarted 100 ms into its animation;
        // each particle has a random distance (up to half the box), direction and life (a third to all of 1600 ms),
        // fades out linearly and flies straight; the whole sprite also fades out linearly over 1600 ms. Additive.
        // shortcut: lazer rolls `RNG`; the rolls here come from a hash of the seed, so a picture repeats between runs.
        const PARTICLES: u32 = 150;
        const DURATION: f64 = 1600.0;
        const BOX: f32 = 140.0;
        let t = e + 100.0;
        crate::drawlog::layer("judgement-particle");
        let sprite_alpha = 1.0 - progress(t, 0.0, DURATION);
        // osu-rs choice (as 43e2ca0 in the lazer painter): hit lighting off leaves the particles out.
        for i in 0..if self.hit_lighting { PARTICLES } else { 0 } {
            let distance = unit(seed, i, 0) * 0.5;
            let life = DURATION / 3.0 + f64::from(unit(seed, i, 1)) * (DURATION - DURATION / 3.0);
            let direction = unit(seed, i, 2) * std::f32::consts::TAU;
            let prog = progress(t, 0.0, life);
            let a = (alpha * sprite_alpha * (1.0 - prog)) as f32;
            if a <= 0.002 {
                continue;
            }
            let travelled = distance * prog as f32 * BOX * scale;
            let c = [pos[0] + travelled * direction.sin(), pos[1] + travelled * direction.cos()];
            particle.draw_k(scene, c, scale, 0.0, [1.0, 1.0, 1.0, a], Blend::Additive);
        }
        // The main piece: no transform when it is an animation, else 0.9 -> 1.05 over 1100 ms.
        let k = if multi { 1.0 } else { 0.9 + 0.15 * progress(e, 0.0, 1100.0) as f32 };
        crate::drawlog::layer("judgement");
        img.draw_k(scene, pos, scale * k, 0.0, [1.0, 1.0, 1.0, alpha as f32], Blend::Alpha);
        // lazer: "new judgement shows old as a temporary effect": the old piece (final scale 1.05, transforms forced),
        // additive, hidden, then FadeTo(0.5, 56, Out) from 16 ms before the result and FadeOut(300).
        let temp = if e < 40.0 { 0.5 * out_quad(progress(e + 16.0, 0.0, 56.0)) } else { 0.5 * (1.0 - progress(e, 40.0, 300.0)) };
        let look = old_look(e, multi, false, false, 0.0, self.version, 1.05, true);
        crate::drawlog::layer("judgement-old");
        img.draw_k(scene, pos, scale * look.k as f32, 0.0, [1.0, 1.0, 1.0, (alpha * temp) as f32], Blend::Additive);
    }

    /// lazer: DrawableOsuJudgement.ApplyHitAnimations with SkinnableLighting (`lighting.png`): additive, tinted by the
    /// combo colour, `ScaleTo(0.8).ScaleTo(1.2, 600, Out)`, `FadeIn(200).Then().Delay(200).FadeOut(1000)`, at the
    /// object's scale behind the judgement picture. `e` is the time since the result.
    pub fn lighting(&self, scene: &mut Scene, pos: [f32; 2], scale: f32, accent: Color, e: f64) {
        let Some(img) = self.lighting.as_ref().filter(|_| self.hit_lighting) else { return };
        if !(0.0..LIGHTING_LIFE).contains(&e) {
            return;
        }
        let alpha = if e < 200.0 {
            e / 200.0
        } else if e < 400.0 {
            1.0
        } else {
            1.0 - (e - 400.0) / 1000.0
        };
        let k = 0.8 + 0.4 * out_quad(progress(e, 0.0, 600.0)) as f32;
        crate::drawlog::layer("lighting");
        img.draw_k(scene, pos, scale * k, 0.0, [accent[0], accent[1], accent[2], alpha as f32], Blend::Additive);
    }

    /// Whether any of the miss pictures is a deliberate nothing (an empty set draws nothing).
    pub fn judgement_set(&self, kind: crate::skin::Judgement) -> Option<&JudgeSet> {
        match kind {
            crate::skin::Judgement::Miss => self.miss.as_ref(),
            crate::skin::Judgement::Meh => self.meh.as_ref(),
            crate::skin::Judgement::Ok => self.ok.as_ref(),
            crate::skin::Judgement::Great => self.great.as_ref(),
        }
    }
}

/// `(alpha, scale)` of a circle piece's layers at the hit animation `since_hit`.
pub(crate) fn hit_look(p: &PieceArgs) -> (f32, f32) {
    match p.since_hit {
        None => (p.alpha, 1.0),
        // lazer: the hit animation is on the piece inside the drawable Hidden fades, so the two alphas multiply;
        // with hit animations off the drawable's own 60 ms (Out) fade multiplies on top of that.
        Some(e) => ((1.0 - progress(e, 0.0, HIT_FADE) as f32) * p.hidden * crate::anim::hit_root_fade(Some(e), p.hit_animations), 1.0 + 0.4 * out_quad(progress(e, 0.0, HIT_FADE)) as f32),
    }
}

/// lazer: LegacySliderBody.lighten.
fn lighten(c: f32, amount: f32) -> f32 {
    let a = amount * 0.5;
    (c * (1.0 + 0.5 * a) + a).min(1.0)
}

fn elements_circle_radius() -> f32 {
    osu_skin::elements::LEGACY_CIRCLE_RADIUS
}

/// Deterministic number in -1..1 from a seed (lazer rolls `RNG.NextSingle(-8.6, 8.6)`; the picture must not change
/// between runs).
fn hash_range(seed: u32) -> f32 {
    let mut x = seed.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xFFFF) as f32 / 32767.5 - 1.0
}

/// What `LegacyJudgementPieceOld.PlayAnimation` does to the piece at `e` ms after the result.
struct OldLook {
    /// The fade-out (the fade-in over 120 ms is the same for every piece).
    alpha: f64,
    k: f64,
    /// Degrees.
    rot: f64,
    /// Playfield units, before the object scale.
    dy: f64,
}

/// lazer: LegacyJudgementPieceOld.PlayAnimation. `multi`: the picture is an animation of several frames (it plays no
/// transforms unless `force`, which the new piece's temporary old piece does). `final_scale` is the hit scale it ends on.
#[allow(clippy::too_many_arguments)]
fn old_look(e: f64, multi: bool, miss: bool, tick_miss: bool, angle: f32, version: f64, final_scale: f64, force: bool) -> OldLook {
    let fade_in = 120.0;
    let mut l = OldLook { alpha: 1.0 - progress(e, 500.0, 600.0), k: 1.0, rot: 0.0, dy: 0.0 };
    if multi && !force {
        return l;
    }
    if tick_miss {
        // lazer: isMissedTick: ScaleTo(1.2), ScaleTo(1, 100, In); the fade-out starts after 250 ms.
        l.k = 1.2 + (1.0 - 1.2) * progress(e, 0.0, 100.0).powi(2);
        l.alpha = 1.0 - progress(e, 250.0, 600.0);
    } else if miss {
        l.k = 1.6 + (1.0 - 1.6) * progress(e, 0.0, 100.0).powi(2);
        if version > 1.0 {
            // MoveTo(0, -5), then MoveToOffset(0, 80) over 1100 ms (In).
            l.dy = -5.0 + 80.0 * progress(e, 0.0, 1100.0).powi(2);
        }
        let r = f64::from(angle);
        l.rot = if e < fade_in { r * progress(e, 0.0, fade_in) } else { r + r * progress(e, fade_in, 1100.0 - fade_in).powi(2) };
    } else {
        // 0.6 -> 1.1 (96 ms), hold 24, -> 0.9 (24), -> 0.95 -> final scale (24).
        l.k = if e < 96.0 {
            0.6 + 0.5 * progress(e, 0.0, 96.0)
        } else if e < 120.0 {
            1.1
        } else if e < 144.0 {
            1.1 + (0.9 - 1.1) * progress(e, 120.0, 24.0)
        } else {
            0.95 + (final_scale - 0.95) * progress(e, 144.0, 24.0)
        };
    }
    l
}

/// A number in `0..1` from `(seed, i, k)`.
fn unit(seed: u32, i: u32, k: u32) -> f32 {
    let mut x = seed.wrapping_mul(0x9E37_79B9) ^ i.wrapping_mul(0x85EB_CA6B) ^ k.wrapping_mul(0xC2B2_AE35) ^ 0x27D4_EB2F;
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

/// The follow circle of a slider as lazer's `LegacyFollowCircle` animates it: `(scale, alpha)` at `t` after
/// `events`, or `None` while it is invisible. `end` is the slider's end time.
///
/// lazer: FollowCircle (tracking changes), LegacyFollowCircle.OnSliderPress (`ScaleTo(1).ScaleTo(2, min(180,
/// remaining), Out)`, `FadeTo(0).FadeTo(1, min(60, remaining))`), OnSliderEnd (`ScaleTo(1.6, 200, Out)`,
/// `FadeOut(200, In)`), OnSliderTick (`ScaleTo(2.2).ScaleTo(2, 200)` while the scale is at least 2), OnSliderBreak
/// (`ScaleTo(4, 100)`, `FadeTo(0, 100)`). A new transform on a property starts from the value it has at that moment.
pub fn follow_state(events: impl Iterator<Item = FollowEvent>, t: f64, end: f64) -> Option<(f32, f32)> {
    #[derive(Clone, Copy)]
    struct Seg {
        t0: f64,
        from: f64,
        to: f64,
        dur: f64,
        /// 0 linear, 1 out (quad), 2 in (quad)
        ease: u8,
    }
    impl Seg {
        fn rest(v: f64) -> Self {
            Seg { t0: f64::NEG_INFINITY, from: v, to: v, dur: 1.0, ease: 0 }
        }
        fn value(&self, t: f64) -> f64 {
            // a transform with no duration (a press with no time left) is over the moment it starts
            if self.dur <= 0.0 && t >= self.t0 {
                return self.to;
            }
            if t <= self.t0 {
                return self.from;
            }
            let k = progress(t, self.t0, self.dur);
            let k = match self.ease {
                1 => out_quad(k),
                2 => k * k,
                _ => k,
            };
            self.from + (self.to - self.from) * k
        }
    }
    let mut scale = Seg::rest(1.0);
    let mut alpha = Seg::rest(0.0);
    for ev in events {
        let et = ev.time();
        if et > t {
            break;
        }
        let (s_now, a_now) = (scale.value(et), alpha.value(et));
        match ev {
            FollowEvent::Press(_) => {
                let remaining = (end - et).max(0.0);
                scale = Seg { t0: et, from: 1.0, to: 2.0, dur: remaining.min(180.0), ease: 1 };
                alpha = Seg { t0: et, from: 0.0, to: 1.0, dur: remaining.min(60.0), ease: 0 };
            }
            FollowEvent::Release(_) | FollowEvent::EndMissed(_) => {}
            FollowEvent::Tick(_) => {
                if s_now >= 2.0 {
                    scale = Seg { t0: et, from: 2.2, to: 2.0, dur: 200.0, ease: 0 };
                }
            }
            FollowEvent::End(_) => {
                scale = Seg { t0: et, from: s_now, to: 1.6, dur: 200.0, ease: 1 };
                alpha = Seg { t0: et, from: a_now, to: 0.0, dur: 200.0, ease: 2 };
            }
            FollowEvent::Break(_) => {
                scale = Seg { t0: et, from: s_now, to: 4.0, dur: 100.0, ease: 0 };
                alpha = Seg { t0: et, from: a_now, to: 0.0, dur: 100.0, ease: 0 };
            }
        }
    }
    let a = alpha.value(t);
    (a > 0.002).then(|| (scale.value(t) as f32, a as f32))
}

/// The spinner of the legacy skin (`LegacyOldStyleSpinner` or `LegacyNewStyleSpinner`, and `LegacySpinner`).
pub struct SpinnerArgs {
    pub t: f64,
    pub start: f64,
    pub end: f64,
    pub fade_in: f64,
    pub rotation: f32,
    pub progress: f32,
    /// A deterministic number for the metre blink.
    pub seed: u32,
    pub index: usize,
    /// Hidden hides the spinner's approach circle.
    pub hide_approach: bool,
    /// lazer: `DrawableSpinner.SpinsPerMinute`, the number on the rpm panel.
    pub spm: f64,
    /// The latest change of the completed spins that shows a bonus (the counter above the `spin` picture).
    pub bonus: Option<SpinnerBonus>,
    /// The pass at which the body first saw the spinner complete.
    pub completed_at: Option<f64>,
    /// The latest hit spinner tick and the alpha of the `spin` picture then.
    pub spin_fade: Option<(f64, f32)>,
    /// When the latest bonus tick was hit.
    pub flash: Option<f64>,
    /// `HitStateUpdateTime`: when the spinner got its result.
    pub result_at: Option<f64>,
    /// Whether the judge drives this spinner (without it the times above are not known and the end time stands in).
    pub judged: bool,
}

impl Legacy {
    /// lazer: LegacySpinner (positions in stable's 640 x 480 window space, shifted into the playfield) and
    /// LegacyOldStyleSpinner or LegacyNewStyleSpinner, as the skin's pictures say.
    pub fn spinner(&self, scene: &mut Scene, a: &SpinnerArgs) {
        let Some(s) = &self.spinner else { return };
        // lazer: `DrawableSpinner.UpdateHitStateTransforms`: `FadeOut(240)` from `HitStateUpdateTime`, the result's time.
        let gone = if a.judged { a.result_at.map_or(0.0, |r| progress(a.t, r, 240.0)) } else { progress(a.t, a.end, 240.0) };
        let fade = progress(a.t, a.start - a.fade_in, a.fade_in) * (1.0 - gone);
        if fade <= 0.0 {
            return;
        }
        let fade = fade as f32;
        // lazer: LegacySpinner.Size 640 x 480 at Position (0, -8) from the playfield centre (256, 192).
        let at = |bx: f32, by: f32| [bx - 64.0, by - 56.0];
        const SCALE: f32 = osu_skin::elements::SPINNER_SPRITE_SCALE;
        const Y_CENTRE: f32 = 45.0 - 16.0 + 219.0;
        const TOP: f32 = 45.0 - 16.0;
        let white = [1.0, 1.0, 1.0, fade];
        if s.new_style {
            // lazer: LegacyNewStyleSpinner. The five pieces sit in a container scaled by 0.8..1 as the progress
            // fills (Out); glow, bottom disc, top disc, spinning middle, fixed middle, in that order.
            let k = SCALE * (0.8 + out_quad(f64::from(a.progress.clamp(0.0, 1.0))) as f32 * 0.2);
            let c = at(320.0, Y_CENTRE);
            if let Some(g) = &s.glow {
                crate::drawlog::layer("spinner-glow");
                // lazer: `glow.Alpha = DrawableSpinner.Progress` in every `Update`, which runs after the transforms: the
                // `FadeOut(300)` of a hit never shows. A bonus tick's `FlashColour(White, 200)` goes from white back to the
                // glow colour in linear light.
                let base = [3.0 / 255.0, 151.0 / 255.0, 1.0];
                let flash = a.flash.map_or(1.0, |f| progress(a.t, f, 200.0) as f32);
                let tint = base.map(|b| if flash >= 1.0 { b } else { srgb_from_linear(linear_from_srgb(1.0) * (1.0 - flash) + linear_from_srgb(b) * flash) });
                g.draw_k(scene, c, k, 0.0, [tint[0], tint[1], tint[2], fade * a.progress.clamp(0.0, 1.0)], Blend::Additive);
            }
            // turnRatio: the top disc turns at half speed when the skin has a `spinner-middle2` picture.
            let top_rot = a.rotation * if s.middle2.is_some() { 0.5 } else { 1.0 };
            if let Some(d) = &s.bottom {
                crate::drawlog::layer("spinner-bottom");
                d.draw_k(scene, c, k, top_rot / 3.0, white, Blend::Alpha);
            }
            if let Some(d) = &s.top {
                crate::drawlog::layer("spinner-top");
                d.draw_k(scene, c, k, top_rot, white, Blend::Alpha);
            }
            if let Some(d) = &s.middle2 {
                crate::drawlog::layer("spinner-middle2");
                d.draw_k(scene, c, k, a.rotation, white, Blend::Alpha);
            }
            if let Some(d) = &s.middle {
                crate::drawlog::layer("spinner-middle");
                // The fixed middle turns from white to red over the spinner's duration. lazer: `FadeColour(Color4.Red, Duration)`;
                // the framework interpolates colours in linear light (PROVEN: oracle G 0.876 and 0.296 at progress 0.259 and 0.929).
                let red = progress(a.t, a.start, a.end - a.start) as f32;
                let green = srgb_from_linear(1.0 - red);
                d.draw_k(scene, c, k, 0.0, [1.0, green, green, fade], Blend::Alpha);
            }
        }
        if let Some(bg) = &s.background {
            let c = s.background_colour;
            crate::drawlog::layer("spinner-background");
            bg.draw_k(scene, at(320.0, Y_CENTRE), SCALE, 0.0, [c[0], c[1], c[2], fade], Blend::Alpha);
        }
        if let Some(d) = &s.circle {
            crate::drawlog::layer("spinner-circle");
            d.draw_k(scene, at(320.0, Y_CENTRE), SCALE, a.rotation, white, Blend::Alpha);
        }
        if let Some(m) = &s.metre
            && let Some(id) = m.id
        {
            // lazer: the metre shows `barCount / 10` of its final height from the bottom, one bar more at random
            // (`spinnerBlink`), masked by its container.
            let final_h = 692.0 * SCALE;
            let mut p = a.progress * 100.0;
            if s.blink {
                p = p.min(99.0);
            }
            let mut bars = (p as i32) / 10;
            if s.blink && hash01(a.seed) < ((p as i32 % 10) as f32 / 10.0) {
                bars += 1;
            }
            let mh = bars as f32 / 10.0 * final_h;
            let full_h = m.size[1] * SCALE;
            let top = (final_h - mh).max(0.0);
            // Visible rows of the picture, in box units from its top: [top, full_h].
            if top < full_h {
                let rows_px = (full_h - top) / SCALE / m.size[1] * m.px[1];
                let src = [0.0, m.px[1] - rows_px, m.px[0], rows_px];
                let (w, h) = (m.size[0] * SCALE, full_h - top);
                let c = at(w / 2.0, TOP + top + h / 2.0);
                crate::drawlog::layer("spinner-metre");
                crate::drawlog::image(c, [w, h], 0.0, white, false);
                scene.sprite(id, src, c, [w, h], 0.0, white, Blend::Alpha);
            }
        }
        if let Some(ap) = s.approach.as_ref().filter(|_| !a.hide_approach) {
            // lazer: the approach circle shrinks from SPRITE_SCALE * 1.86 to SPRITE_SCALE * 0.1 over the duration.
            let k = SCALE * 1.86 + (SCALE * 0.1 - SCALE * 1.86) * progress(a.t, a.start, a.end - a.start) as f32;
            crate::drawlog::layer("spinner-approachcircle");
            ap.draw_k(scene, at(320.0, Y_CENTRE), k, 0.0, white, Blend::Alpha);
        }
        // lazer: LegacySpinner.bonusCounter (the score font, centred at Y = SPINNER_TOP_OFFSET + 299), behind the
        // rpm panel. Each change of the completed spins that leaves a bonus score above 0 sets the text and restarts
        // the animation: the maximum one is scaled 1.4 to 1.8 over 1000 ms and fades over 500 ms (both Out), a
        // lower one is scaled 2 x to 1.28 x the sprite scale over 800 ms and fades over 800 ms (both Out).
        if let (Some(font), Some(b)) = (&self.hud.spinner_score, a.bonus) {
            let e = a.t - b.time_ms;
            if e >= 0.0 {
                let (scale, alpha) = if b.max {
                    (1.4 + (1.8 - 1.4) * out_quad(progress(e, 0.0, 1000.0)) as f32, 1.0 - out_quad(progress(e, 0.0, 500.0)) as f32)
                } else {
                    (SCALE * 2.0 + (SCALE * 1.28 - SCALE * 2.0) * out_quad(progress(e, 0.0, 800.0)) as f32, 1.0 - out_quad(progress(e, 0.0, 800.0)) as f32)
                };
                if alpha > 0.0 {
                    let mut buf = [0u8; 12];
                    let text = digits(b.score.max(0) as u32, &mut buf);
                    crate::drawlog::layer("spinner-bonus");
                    crate::drawlog::text(at(320.0, TOP + 299.0), scale, [1.0, 1.0, 1.0, fade * alpha], false, text);
                    scene.sprite_text(font, at(320.0, TOP + 299.0), [0.5, 0.5], scale, [1.0, 1.0, 1.0, fade * alpha], Blend::Alpha, text);
                }
            }
        }
        // The rpm panel slides in from 50 units below over `fade_in` (Out).
        let slide = 50.0 * (1.0 - out_quad(progress(a.t, a.start - a.fade_in, a.fade_in)) as f32);
        if let Some(r) = &s.rpm {
            crate::drawlog::layer("spinner-rpm");
            let c = at(233.0 + r.size[0] * SCALE / 2.0, 445.0 + slide + r.size[1] * SCALE / 2.0);
            r.draw_k(scene, c, SCALE, 0.0, white, Blend::Alpha);
        }
        if let Some(font) = &self.hud.spinner_score {
            let mut buf = [0u8; 12];
            crate::drawlog::layer("spinner-rpm-text");
            if crate::drawlog::on() {
                // the log notes the centre of the text; the origin is the top right corner
                let txt = digits(a.spm.trunc() as u32, &mut buf);
                let [w, h] = font.measure(txt);
                let corner = at(400.0, 448.0 + slide);
                crate::drawlog::text([corner[0] - w * SCALE * 0.9 / 2.0, corner[1] + h * SCALE * 0.9 / 2.0], SCALE * 0.9, [1.0; 4], false, txt);
            }
            // Origin top right at (400, 448); scale 0.625 * 0.9. lazer: `Math.Truncate(spm).ToString("#0")`.
            scene.sprite_text(font, at(400.0, 448.0 + slide), [1.0, 0.0], SCALE * 0.9, white, Blend::Alpha, digits(a.spm.trunc() as u32, &mut buf));
        }
        if let Some(sp) = &s.spin {
            // lazer: `Drawable.IsPresent` needs an alpha above 0.0001, so a picture faded that far is not drawn at all.
            let k = fade * spin_alpha(a);
            if k > 0.0001 {
                crate::drawlog::layer("spinner-spin");
                sp.draw_k(scene, at(320.0, TOP + 335.0), SCALE, 0.0, [1.0, 1.0, 1.0, k], Blend::Alpha);
            }
        }
        if let Some(c) = &s.clear
            && a.progress >= 1.0
        {
            // lazer: LegacySpinner.onCompletedChanged: from the pass that saw `completed`, but not later than 400 ms before the
            // hit state's time (the end time while the spinner has no result).
            let done = a.completed_at.unwrap_or_else(|| self.spinner_done(a.index, a.t)).min(a.end - 400.0);
            let e = a.t - done;
            let k = if e < 0.0 {
                SCALE * 2.0
            } else if e < 240.0 {
                SCALE * 2.0 + (SCALE * 0.8 - SCALE * 2.0) * out_quad(e / 240.0) as f32
            } else {
                SCALE * 0.8 + (SCALE - SCALE * 0.8) * progress(e, 240.0, 160.0) as f32
            };
            let al = out_quad(progress(e, 0.0, 400.0)) as f32 * (1.0 - progress(a.t, a.end - 50.0, 50.0) as f32);
            crate::drawlog::layer("spinner-clear");
            c.draw_k(scene, at(320.0, TOP + 115.0), k, 0.0, [1.0, 1.0, 1.0, al], Blend::Alpha);
        }
    }

    /// When spinner `index` was seen complete first (for the `clear` animation).
    fn spinner_done(&self, index: usize, t: f64) -> f64 {
        let (i, at) = self.spinner_clear.get();
        if i == index && at <= t {
            return at;
        }
        self.spinner_clear.set((index, t));
        t
    }
}

fn hash01(seed: u32) -> f32 {
    (hash_range(seed) + 1.0) / 2.0
}

impl Legacy {
    /// The cursor picture's rotation at `clock` (map time and the gameplay clock's start where the spin begins).
    /// lazer: `OsuCursor.CurrentRotation` (`LegacyCursor`'s `ExpandTarget.Rotation`, spun in `LoadComplete` when
    /// `CursorRotate` is on; it starts when the gameplay clock stands at its start, not at map time 0).
    pub(crate) fn cursor_rotation(&self, clock: [f64; 2]) -> f32 {
        let [t, spin_from] = clock;
        match &self.cursor {
            Some(c) if c.rotate => (((t - spin_from) / 10_000.0).rem_euclid(1.0) * std::f64::consts::TAU) as f32,
            _ => 0.0,
        }
    }

    /// lazer: LegacyCursor (the `cursor` picture, rotating once per 10 s when `CursorRotate`, 1.3 times larger
    /// while a button is held when `CursorExpand`) and `cursormiddle` (not rotated). Drawn in window space. `clock` is the map time and the
    /// gameplay clock's start, where the rotation begins; `expand` the scale the buttons give it (1 to 1.3).
    pub fn cursor(&self, scene: &mut Scene, pos: [f32; 2], clock: [f64; 2], expand: f32, size: f32, tint: [f32; 4]) {
        let Some(c) = &self.cursor else { return };
        // lazer: LegacyCursor.Expand / Contract (`overlay::CursorExpand` follows the inputs at their own times).
        let cur = if c.expand { expand } else { 1.0 };
        let angle = self.cursor_rotation(clock);
        let k = size * cur;
        let origin = |img: &Img, k: f32| {
            if c.centre {
                pos
            } else {
                [pos[0] + img.size[0] * k / 2.0, pos[1] + img.size[1] * k / 2.0]
            }
        };
        crate::drawlog::layer("cursor");
        c.cursor.draw_k(scene, origin(&c.cursor, k), k, angle, tint, Blend::Alpha);
        if let Some(m) = &c.middle {
            crate::drawlog::layer("cursormiddle");
            m.draw_k(scene, origin(m, size), size, 0.0, tint, Blend::Alpha);
        }
    }

    /// lazer: LegacyCursorParticles: each `star2` particle, additive, tinted by `StarBreakAdditive`.
    /// `stars` are `(position in window pixels, scale, angle, alpha)`.
    pub fn cursor_stars(&self, scene: &mut Scene, unit: f32, tint: [f32; 4], stars: impl Iterator<Item = ([f32; 2], f32, f32, f32)>) {
        let Some(img) = &self.star else { return };
        let c = self.star_colour;
        crate::drawlog::layer("star");
        for (pos, scale, angle, alpha) in stars {
            img.draw_k(scene, pos, scale * unit, angle, [c[0] * tint[0], c[1] * tint[1], c[2] * tint[2], alpha * tint[3]], Blend::Additive);
        }
    }

    /// lazer: OsuCursor.CalculateCursorScale also drives CursorTrail.CursorScale.
    pub(crate) fn cursor_scale(&self, cs: f32) -> f32 {
        osu_lazer::playfield::Playfield::cursor_scale_for(self.cursor_size, self.auto_cursor_size, cs)
    }

    /// A smooth trail's spacing depends on the configured cursor size.
    pub fn apply_play_settings(&mut self, s: &crate::settings::Settings, cs: f32, trail: &mut crate::cursor::Trail) {
        self.cursor_size = s.cursor_size;
        self.auto_cursor_size = s.auto_cursor_size;
        self.hit_lighting = s.hit_lighting;
        self.show_trail = s.cursor_trail;
        self.configure_trail(cs, trail);
    }

    /// How this skin's cursor trail lays parts down, and how long they live. lazer: LegacyCursorTrail
    /// (`InterpolateMovements`, `IntervalMultiplier`, `AvoidDrawingNearCursor`, `FadeDuration`).
    /// lazer: LegacyCursorTrail.cs LegacyCursorTrail.FadeDuration, IntervalMultiplier, InterpolateMovements, AvoidDrawingNearCursor
    fn configure_trail(&self, cs: f32, trail: &mut crate::cursor::Trail) {
        use crate::cursor::TrailMode;
        let (mode, life) = match self.cursor.as_ref().and_then(|c| c.trail.as_ref().map(|t| (t, c.trail_disjoint))) {
            Some((_, true)) | None => (TrailMode::Disjoint, 150.0),
            Some((tr, false)) => {
                let scale = self.cursor_scale(cs);
                (TrailMode::Spaced { interval: tr.size[0] * scale / 2.5 * (1.0 / self.cursor_size.max(1.0)), avoid_near_cursor: true }, 500.0)
            }
        };
        trail.set_mode(mode, life);
    }

    /// lazer: LegacyCursorTrail. A stamp of the `cursortrail` picture for each trail point of the last 150 ms (separate
    /// stamps, normal blending) or 500 ms (smooth trail, additive). With `ShowCursorTrail` off nothing is drawn.
    /// `points` are `(age in ms, position in window space, the scale the cursor had when the stamp was made)`:
    /// lazer: `CursorTrail.addPart` stores `NewPartScale` (`OsuCursor.CurrentExpandedScale`) on each part, while the
    /// rotation is the draw node's current `PartRotation` for every part (`OsuCursorContainer.Update` sets it from
    /// `ActiveCursor.CurrentRotation`), applied only when `CursorTrailRotate` allows it (`LegacyCursorTrail.load`).
    /// `clock` is the cursor's clock, as in [`Legacy::cursor`].
    pub fn cursor_trail(&self, scene: &mut Scene, size: f32, tint: [f32; 4], clock: [f64; 2], points: impl Iterator<Item = (f64, [f32; 2], f32)>) {
        if !self.show_trail {
            return;
        }
        let Some(c) = &self.cursor else { return };
        let Some(tr) = &c.trail else { return };
        let life = if c.trail_disjoint { 150.0 } else { 500.0 };
        let blend = if c.trail_disjoint { Blend::Alpha } else { Blend::Additive };
        let angle = if c.trail_rotate { self.cursor_rotation(clock) } else { 0.0 };
        crate::drawlog::layer("cursortrail");
        for (age, p, stamp_scale) in points {
            if !(0.0..life).contains(&age) {
                continue;
            }
            let alpha = (1.0 - age / life) as f32 * tint[3];
            let k = if c.expand { size * stamp_scale } else { size };
            tr.draw_k(scene, p, k, angle, [tint[0], tint[1], tint[2], alpha], blend);
        }
    }
}

/// lazer: the alpha of `LegacySpinner.spin` (the `spin` picture) at `a.t`. Its transforms: `FadeInFromZero` over half the
/// fade-in time before the start; `FadeOutFromOne` over the last `min(400, duration)` ms; and `FadeOut(300)` from every
/// hit tick, each starting from where the picture stands then (a run of ticks stretches the fade), whose insertion
/// removes the transforms that start later, the end fade among them. The result re-adds the fade-in and the end fade,
/// which removes the tick fades: after it only those two remain.
fn spin_alpha(a: &SpinnerArgs) -> f32 {
    let fade_in = progress(a.t, a.start - a.fade_in / 2.0, a.fade_in / 2.0);
    if let Some(r) = a.result_at.filter(|_| a.judged) {
        let len = 400.0f64.min(a.end - a.start);
        return (fade_in * (1.0 - progress(a.t, r - len, len))) as f32;
    }
    match a.spin_fade {
        Some((at, from)) if a.t >= at => crate::anim::spin_tick_fade(a.t, at, f64::from(from)) as f32,
        _ => crate::anim::spin_idle_alpha(a.t, a.start, a.end, a.fade_in) as f32,
    }
}

/// The linear-light value of an sRGB-encoded channel.
fn linear_from_srgb(c: f32) -> f32 {
    if c <= 0.040_45 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// The sRGB-encoded value of a linear-light channel.
fn srgb_from_linear(c: f32) -> f32 {
    if c <= 0.003_130_8 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

#[cfg(test)]
mod hidden_tests {
    use super::*;

    fn piece(hidden: f32, since_hit: Option<f64>) -> PieceArgs {
        PieceArgs { center: [0.0; 2], scale: 1.0, accent: [1.0; 4], dim: 1.0, alpha: hidden, hidden, fade: 1.0, since_hit, hit_animations: true, number: None, kiai: 0.0 }
    }

    #[test]
    fn hit_after_hidden_fade_stays_invisible() {
        // Hidden already faded the piece out: the hit animation must not bring it back.
        assert_eq!(hit_look(&piece(0.0, Some(0.0))).0, 0.0);
        assert_eq!(hit_look(&piece(0.0, Some(50.0))).0, 0.0);
        // Half faded: the hit animation is multiplied.
        assert!((hit_look(&piece(0.5, Some(0.0))).0 - 0.5).abs() < 1e-6);
    }

    #[test]
    fn hit_without_hidden_is_unchanged() {
        assert_eq!(hit_look(&piece(1.0, Some(0.0))).0, 1.0);
        let (a, k) = hit_look(&piece(1.0, Some(HIT_FADE)));
        assert_eq!(a, 0.0);
        assert!((k - 1.4).abs() < 1e-5);
        assert_eq!(hit_look(&piece(1.0, None)), (1.0, 1.0));
    }

    #[test]
    fn hit_animations_off_fades_the_whole_piece_over_60_ms() {
        // lazer: DrawableHitCircle.UpdateHitStateTransforms `FadeOut(60, Out)` on the whole drawable, over the
        // piece's own 240 ms fade; the piece's growth is unchanged.
        let mut p = piece(1.0, Some(30.0));
        p.hit_animations = false;
        let (a, k) = hit_look(&p);
        let own = 1.0 - 30.0 / HIT_FADE;
        assert!((a - own as f32 * 0.25).abs() < 1e-6, "alpha {a}");
        assert!((k - (1.0 + 0.4 * crate::anim::out_quad(30.0 / HIT_FADE) as f32)).abs() < 1e-6);
        // Gone after 60 ms even though the piece's own fade (240 ms) has barely started.
        p.since_hit = Some(60.0);
        assert_eq!(hit_look(&p).0, 0.0);
        // Pending: no fade either way.
        p.since_hit = None;
        assert_eq!(hit_look(&p), (1.0, 1.0));
    }

    #[test]
    fn colour_fades_run_in_linear_light() {
        // lazer's fixed spinner middle: green 0.876 and 0.296 at progress 0.259 and 0.929 (oracle, spinner_heavy.osu)
        assert!((srgb_from_linear(1.0 - 0.2592) - 0.876).abs() < 1e-3);
        assert!((srgb_from_linear(1.0 - 0.9288) - 0.296).abs() < 2e-3);
        assert_eq!(srgb_from_linear(0.0), 0.0);
        assert!((srgb_from_linear(1.0) - 1.0).abs() < 1e-6);
    }
}

#[cfg(test)]
mod spinner_tests {
    use super::*;

    fn args(t: f64, spin_fade: Option<(f64, f32)>, result_at: Option<f64>) -> SpinnerArgs {
        SpinnerArgs {
            t,
            start: 1000.0,
            end: 3000.0,
            fade_in: 400.0,
            rotation: 0.0,
            progress: 0.0,
            seed: 0,
            index: 0,
            hide_approach: false,
            spm: 0.0,
            bonus: None,
            completed_at: None,
            spin_fade,
            flash: None,
            result_at,
            judged: true,
        }
    }

    #[test]
    fn the_spin_picture_fades_in_and_out_with_no_tick() {
        assert_eq!(spin_alpha(&args(700.0, None, None)), 0.0);
        assert!((spin_alpha(&args(900.0, None, None)) - 0.5).abs() < 1e-6);
        assert_eq!(spin_alpha(&args(2000.0, None, None)), 1.0);
        // the last 400 ms of a 2000 ms spinner
        assert!((spin_alpha(&args(2800.0, None, None)) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn a_hit_tick_fades_the_spin_picture_over_300_ms_and_the_next_one_stretches_it() {
        // the tick at 1500 starts from 1; 100 ms in it stands at 2/3
        assert!((spin_alpha(&args(1600.0, Some((1500.0, 1.0)), None)) - 2.0 / 3.0).abs() < 1e-6);
        // a second tick 150 ms later found it at 0.5 and fades from there: 0.25 another 150 ms on
        assert!((crate::anim::spin_tick_fade(1650.0, 1500.0, 1.0) - 0.5).abs() < 1e-9);
        assert!((spin_alpha(&args(1800.0, Some((1650.0, 0.5)), None)) - 0.25).abs() < 1e-6);
    }

    #[test]
    fn the_result_replaces_the_tick_fades_with_the_end_fade() {
        // result at 3000: the end fade runs 2600..3000, whatever the ticks did before
        assert_eq!(spin_alpha(&args(2500.0, Some((1500.0, 1.0)), Some(3000.0))), 1.0);
        assert!((spin_alpha(&args(2800.0, Some((1500.0, 1.0)), Some(3000.0))) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn the_glow_flash_goes_back_through_linear_light() {
        assert!((linear_from_srgb(srgb_from_linear(0.3)) - 0.3).abs() < 1e-5);
        assert!((linear_from_srgb(1.0) - 1.0).abs() < 1e-6);
    }
}
