//! The legacy judgement pieces: `LegacyJudgementPieceOld`, `LegacyJudgementPieceNew` (with its `ParticleExplosion`),
//! `LegacyJudgementPieceSliderTickHit`, and the `lighting` sprite.
//!
//! lazer: osu.Game/Skinning/LegacyJudgementPieceOld.cs, LegacyJudgementPieceNew.cs, osu.Game/Graphics/ParticleExplosion.cs,
//! osu.Game.Rulesets.Osu/Skinning/Legacy/LegacyJudgementPieceSliderTickHit.cs, OsuLegacySkinTransformer.cs
//! (`SkinComponentLookup<HitResult>`), osu.Game/Skinning/LegacySkin.cs (`getJudgementAnimation`, `getParticleTexture`).
//!
//! (the particles are one `Kind::Quads` leaf filled by `Particles::build_quads` each frame, as `ParticleExplosionDrawNode.Blit` does)
//!
//! A judgement whose skin has numbered frames (`hit300-0`, ...) is `GetAnimation(name, animatable: true, looping: false)`: a
//! `SkinnableTextureAnimation` with frames of `SIXTY_FRAME_TIME` (`applyConfigFrameRate` is false, so `AnimationFramerate` is not read),
//! which goes to its first frame in `PlayAnimation` (`GotoFrame(0)`), runs on the judgement's clock and stays on the last frame. A judgement
//! drawable is not a child of its hit object, so there is no `IAnimationTimeReference`. The pieces skip their transforms for it (below).
//! PROVEN for `LegacyJudgementPieceNew` with a `Great` (main drawable and temporary old piece): `tests/it/legacy_playfield.rs`
//! `animated_judgement_matches_lazer` (oracle `legacy-user-skin-anim`, tree at 18 times over three judgements: frames, sizes, transforms).
//! STRONG (read in the source, no oracle capture: autoplay only hits `Great`): the `Old` piece and the `Meh`/`Ok`/miss results use the same code.
//!
//! shortcut: `OsuLegacySkinTransformer` stops a `LargeTickMiss`/`IgnoreMiss` lookup at its own skin when the skin is older than version 2 and
//! has a `sliderpoint` picture (it returns `Drawable.Empty()` rather than a later skin's miss picture); `style_for` takes the first skin of the
//! chain that has one. Upgrade when a skin like that turns up (needs the transformer's own skin, not the chain).

use std::sync::atomic::{AtomicBool, Ordering};
use super::animation::TextureAnimation;
use super::skin::LegacyFieldSkin;
use osu_judge::HitResult;
use osu_render::{Blend, Corners, UiQuad, UiTexture};
use osu_ui::colour::BlendFactor;
use osu_ui::{v2, Anchor, Color4, ColourInfo, Axes, BlendingParameters, Easing, Kind, NodeId, Op, Texture, Tree};

/// Whether new-style judgements get their particle explosion (`set_particles`; on unless the player turned hit lighting off).
static PARTICLES: AtomicBool = AtomicBool::new(true);

/// The window's hit lighting setting: off leaves the judgements' particle explosions out (an osu-rs choice, see the builder).
pub fn set_particles(on: bool) {
    PARTICLES.store(on, Ordering::Relaxed);
}

/// `particleCount` and `duration` of `new ParticleExplosion(particleTexture, 150, 1600)`
const PARTICLE_COUNT: usize = 150;
const PARTICLE_DURATION: f64 = 1600.0;

/// lazer: HitResultExtensions.IsMiss
pub fn is_miss(result: HitResult) -> bool {
    matches!(result, HitResult::IgnoreMiss | HitResult::Miss | HitResult::SmallTickMiss | HitResult::LargeTickMiss | HitResult::ComboBreak)
}

/// lazer: ParticleExplosion.ParticlePart
#[derive(Clone, Copy, Debug)]
pub struct ParticlePart {
    pub distance: f32,
    pub duration: f64,
    pub direction: f32,
}

/// lazer: the `ParticleExplosion` of a `LegacyJudgementPieceNew`: its node and what its draw node reads.
pub struct Particles {
    pub node: NodeId,
    /// the `Kind::Quads` leaf the parts' quads are put in (`None`: the tree has only the oracle's `Sprite`, which draws one quad)
    pub draw: Option<NodeId>,
    pub texture: Texture,
    /// `startTime`: where `Restart` found the transform start time
    pub start_time: f64,
    pub parts: Vec<ParticlePart>,
}

impl Particles {
    /// lazer: ParticleExplosion.Restart (`startTime`, the fade, and 150 new parts drawn from the framework's `RNG`).
    pub fn restart(&mut self, tree: &mut Tree) {
        self.start_time = tree.transform_start_time(self.node);
        tree.apply_op(self.node, Op::FadeOutFromOne { duration: PARTICLE_DURATION, easing: Easing::None });
        self.parts.clear();
        for _ in 0..PARTICLE_COUNT {
            // `distance = RNG.NextSingle(0.5f)`, `duration = RNG.NextDouble(availableDuration / 3, availableDuration)`,
            // `direction = RNG.NextSingle(0, MathF.PI * 2)`
            let distance = crate::rng::next_single() * 0.5;
            let duration = crate::rng::next_double_range(PARTICLE_DURATION / 3.0, PARTICLE_DURATION);
            let direction = crate::rng::next_single() * (std::f32::consts::PI * 2.0);
            self.parts.push(ParticlePart { distance, duration, direction });
        }
    }

    /// lazer: ParticleExplosionDrawNode.Blit: one quad per part at `Time.Current - startTime`, in window pixels, into the node's quads
    /// (cleared first; nothing while the node is not present). Call it after the frame's update and `Tree::refresh`.
    pub fn build_quads(&self, tree: &mut Tree) {
        let Some(draw) = self.draw else { return };
        tree.quads_mut(draw).clear();
        if !tree.node(self.node).is_present() {
            return;
        }
        let time = tree.time_of(self.node) - self.start_time;
        let di = tree.draw_info(self.node);
        let ci = tree.draw_colour_info(self.node);
        // the node's own colour is transparent (it draws nothing itself): the parts take its parent's colour and its own alpha
        let parent = tree.node(self.node).parent.expect("the explosion is in a piece");
        let base = tree.draw_colour_info(parent).colour.multiply_alpha(tree.node(self.node).alpha);
        let size = tree.node(self.node).size;
        let blend = if ci.blending.destination == BlendFactor::One { Blend::Additive } else { Blend::Alpha };
        let (w, h) = (self.texture.display_width(), self.texture.display_height());
        let quads = tree.quads_mut(draw);
        for p in &self.parts {
            // `progressAtTime`, `PositionAtTime` (around the centre of the box) and `AlphaAtTime`
            let progress = (time / p.duration).clamp(0.0, 1.0) as f32;
            let travelled = p.distance * progress;
            let (x, y) = (0.5 + travelled * p.direction.sin(), 0.5 + travelled * p.direction.cos());
            let (left, top) = (x * size.x - w / 2.0, y * size.y - h / 2.0);
            let at = |px: f32, py: f32| {
                let v = di.matrix.transform(v2(px, py));
                [v.x, v.y]
            };
            let colour = base.multiply_alpha(1.0 - progress);
            let colours = Corners { bl: colour.bl.0.to_array(), br: colour.br.0.to_array(), tr: colour.tr.0.to_array(), tl: colour.tl.0.to_array() };
            let mut q = UiQuad::new(
                UiTexture::Image(self.texture.image()),
                Corners { tl: at(left, top), tr: at(left + w, top), bl: at(left, top + h), br: at(left + w, top + h) },
                colours,
            );
            q.blend = blend;
            quads.push(q);
        }
    }
}

/// How the judgement of a result is drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PieceStyle {
    /// `LegacyJudgementPieceOld`
    Old,
    /// `LegacyJudgementPieceNew` (the skin has the result's particle texture)
    New,
    /// `LegacyJudgementPieceSliderTickHit`
    TickHit,
}

/// One built legacy judgement body (the `Drawable` of the `SkinnableDrawable`).
pub struct LegacyBody {
    pub style: PieceStyle,
    pub piece: NodeId,
    /// the sprite (or first frame) of the judgement text
    pub main: NodeId,
    /// `temporaryOldStyle` of a new piece: the old piece, and its sprite
    pub temporary: Option<(NodeId, NodeId)>,
    pub particles: Option<Particles>,
    /// the node `GetAboveHitObjectsProxiedContent` proxies: the old piece, the temporary old piece of a new one, or the tick sprite
    pub above: NodeId,
    /// more than one frame: no transforms (the animation plays them)
    pub animated: bool,
    /// the main drawable's animation, and the temporary old piece's: their frame clocks (`animated`)
    anims: Vec<TextureAnimation>,
    /// a new judgement's animations have not had their `LoadComplete`: the clock time of `PlayAnimation`, which it waits to pass
    anim_wait: Option<f64>,
    /// `LoadComplete` has run (the judgement was in the tree once)
    loaded: bool,
}

fn centre(tree: &mut Tree, n: NodeId) {
    tree.set_anchor(n, Anchor::CENTRE);
    tree.set_origin(n, Anchor::CENTRE);
}

/// What `OsuLegacySkinTransformer` / `LegacySkin` give for `result`: `None` when the skin has no component (the default judgement is
/// shown).
pub fn style_for(skin: &LegacyFieldSkin, result: HitResult) -> Option<PieceStyle> {
    match result {
        HitResult::LargeTickHit | HitResult::SliderTailHit => {
            // `getSliderPointTexture`: only a skin older than version 2 has one
            let old = skin.config.version.is_some_and(|v| v < 2.0);
            let tex = if result == HitResult::LargeTickHit { &skin.slider_point_30 } else { &skin.slider_point_10 };
            (old && tex.is_some()).then_some(PieceStyle::TickHit)
        }
        HitResult::Miss | HitResult::LargeTickMiss | HitResult::IgnoreMiss | HitResult::Meh | HitResult::Ok | HitResult::Great => {
            let pics = skin.judgement(result_name(result))?;
            if pics.particle.is_some() { Some(PieceStyle::New) } else { Some(PieceStyle::Old) }
        }
        _ => None,
    }
}

/// The key of `LegacyFieldSkin::judgements`.
fn result_name(result: HitResult) -> &'static str {
    match result {
        HitResult::Miss => "Miss",
        HitResult::LargeTickMiss => "LargeTickMiss",
        HitResult::IgnoreMiss => "IgnoreMiss",
        HitResult::Meh => "Meh",
        HitResult::Ok => "Ok",
        _ => "Great",
    }
}

/// `lazer: LegacySkinExtensions.SIXTY_FRAME_TIME`: the frame length of `GetAnimation` without `applyConfigFrameRate`
const FRAME_LENGTH: f64 = 1000.0 / 60.0;

/// `createMainDrawable()` = `getJudgementAnimation`: a `Sprite` of the one picture, or a `SkinnableTextureAnimation` (`looping: false`)
/// of the numbered frames. Its node, and the animation when it is one.
fn add_main(tree: &mut Tree, parent: NodeId, frames: &[Texture]) -> (NodeId, Option<TextureAnimation>) {
    if frames.len() > 1 {
        let anim = TextureAnimation::add(tree, parent, frames, FRAME_LENGTH, 0.0).once();
        (anim.root, Some(anim))
    } else {
        let main = tree.add(parent, Kind::Sprite);
        tree.set_texture(main, Some(frames[0].clone()));
        (main, None)
    }
}

/// `new LegacyJudgementPieceOld(result, createMainDrawable, finalScale, forceTransforms)`: its node, the main drawable and its animation.
fn add_old(tree: &mut Tree, parent: NodeId, frames: &[Texture]) -> (NodeId, NodeId, Option<TextureAnimation>) {
    let piece = tree.add(parent, Kind::Container);
    tree.set_type_name(piece, "LegacyJudgementPieceOld");
    tree.set_auto_size_axes(piece, Axes::BOTH);
    centre(tree, piece);
    let (main, anim) = add_main(tree, piece, frames);
    (piece, main, anim)
}

/// Builds the body of `result` under `parent` (the `SkinnableDrawable`), or `None` when the skin gives none.
pub fn create(tree: &mut Tree, parent: NodeId, skin: &LegacyFieldSkin, result: HitResult) -> Option<LegacyBody> {
    let style = style_for(skin, result)?;
    if style == PieceStyle::TickHit {
        let tex = if result == HitResult::LargeTickHit { skin.slider_point_30.clone() } else { skin.slider_point_10.clone() };
        let sprite = tree.add(parent, Kind::Sprite);
        tree.set_type_name(sprite, "LegacyJudgementPieceSliderTickHit");
        tree.set_texture(sprite, tex);
        centre(tree, sprite);
        return Some(LegacyBody { style, piece: sprite, main: sprite, temporary: None, particles: None, above: sprite, animated: false, anims: Vec::new(), anim_wait: None, loaded: true });
    }
    let pics = skin.judgement(result_name(result))?;
    let frames = pics.frames.as_slice();
    frames.first()?;
    let animated = frames.len() > 1;
    if style == PieceStyle::Old {
        let (piece, main, anim) = add_old(tree, parent, frames);
        // (an animation's `LoadComplete` starts its clock: see `load_complete`)
        return Some(LegacyBody { style, piece, main, temporary: None, particles: None, above: piece, animated, anims: anim.into_iter().collect(), anim_wait: None, loaded: !animated });
    }
    // LegacyJudgementPieceNew
    let piece = tree.add(parent, Kind::Container);
    tree.set_type_name(piece, "LegacyJudgementPieceNew");
    tree.set_auto_size_axes(piece, Axes::BOTH);
    centre(tree, piece);
    let (main, main_anim) = add_main(tree, piece, frames);
    centre(tree, main);
    let mut anims: Vec<TextureAnimation> = main_anim.into_iter().collect();
    if !PARTICLES.load(Ordering::Relaxed) {
        // osu-rs on purpose (the player's choice, 2026-12-07): with hit lighting off the explosion is left out; lazer draws it whatever
        // `OsuSetting.HitLighting` says. The piece is otherwise lazer's new style.
        let mut temporary = None;
        let mut above = piece;
        if !is_miss(result) {
            let (old, old_main, old_anim) = add_old(tree, piece, frames);
            tree.set_blending(old, BlendingParameters::ADDITIVE);
            centre(tree, old);
            anims.extend(old_anim);
            temporary = Some((old, old_main));
            above = old;
        }
        return Some(LegacyBody { style, piece, main, temporary, particles: None, above, animated, anims, anim_wait: None, loaded: false });
    }
    let particle_texture = pics.particle.clone().expect("a new-style piece has a particle texture");
    // `ParticleExplosion(particleTexture, 150, 1600) { Size = 140, Depth = float.MaxValue, Anchor/Origin = Centre }`, additive
    let node = tree.add_with_depth(piece, Kind::Sprite, f32::MAX);
    tree.set_type_name(node, "ParticleExplosion");
    tree.set_texture(node, Some(particle_texture.clone()));
    tree.set_size(node, v2(140.0, 140.0));
    centre(tree, node);
    tree.set_blending(node, BlendingParameters::ADDITIVE);
    // The node is the explosion as the oracle's tree has it (a `Sprite`: its place, fade and blending). A `Sprite` draws one quad, the
    // explosion's draw node blits one per part. With `particle_quads` (the window) the node draws nothing itself and `draw` (a
    // `Kind::Quads` leaf next to it) holds the parts' quads (`build_quads`); without it (the tree checks against the oracle compare the
    // tree's shape, which has no such leaf) the node stays the plain sprite.
    let draw = skin.particle_quads.then(|| {
        tree.set_colour(node, ColourInfo::from_color4(Color4::new(1.0, 1.0, 1.0, 0.0)));
        let draw = tree.add_with_depth(piece, Kind::Quads, f32::MAX);
        tree.set_type_name(draw, "ParticleExplosionQuads");
        tree.set_always_present(draw, true);
        draw
    });
    let particles = Particles { node, draw, texture: particle_texture, start_time: 0.0, parts: Vec::with_capacity(PARTICLE_COUNT) };
    // (`ParticleExplosion.LoadComplete` calls `Restart()` when the judgement is first added to the tree: see `load_complete`)
    let mut temporary = None;
    let mut above = piece;
    if !is_miss(result) {
        // `temporaryOldStyle = new LegacyJudgementPieceOld(result, createMainDrawable, 1.05f, true) { Blending = Additive, Centre }`
        let (old, old_main, old_anim) = add_old(tree, piece, frames);
        tree.set_blending(old, BlendingParameters::ADDITIVE);
        centre(tree, old);
        anims.extend(old_anim);
        temporary = Some((old, old_main));
        above = old;
    }
    Some(LegacyBody { style, piece, main, temporary, particles: Some(particles), above, animated, anims, anim_wait: None, loaded: false })
}

/// `LegacyJudgementPieceOld.PlayAnimation`, inside the sequence the caller began at the result's time.
fn play_old(tree: &mut Tree, piece: NodeId, result: HitResult, version: Option<f32>, final_scale: f32, force_transforms: bool, animated: bool) -> Option<f32> {
    const FADE_IN_LENGTH: f64 = 120.0;
    const FADE_OUT_DELAY: f64 = 500.0;
    const FADE_OUT_LENGTH: f64 = 600.0;
    tree.apply_op(piece, Op::FadeInFromZero { duration: FADE_IN_LENGTH, easing: Easing::None });
    let s = tree.delay(piece, FADE_OUT_DELAY);
    tree.seq_append_op(s, Op::FadeOut { duration: FADE_OUT_LENGTH, easing: Easing::None });

    // legacy judgements don't play any transforms if they are an animation.... UNLESS they are the temporary displayed judgement from new piece.
    if animated && !force_transforms {
        return None;
    }
    let scale = |s: f32, duration: f64, easing: Easing| Op::ScaleTo { scale: v2(s, s), duration, easing };
    if is_miss(result) {
        if result != HitResult::Miss {
            // missed ticks / slider end don't get the normal animation
            tree.apply_op(piece, scale(1.2, 0.0, Easing::None));
            tree.apply_op(piece, scale(1.0, 100.0, Easing::In));
            let s = tree.delay(piece, FADE_OUT_DELAY / 2.0);
            tree.seq_append_op(s, Op::FadeOut { duration: FADE_OUT_LENGTH, easing: Easing::None });
        } else {
            tree.apply_op(piece, scale(1.6, 0.0, Easing::None));
            tree.apply_op(piece, scale(1.0, 100.0, Easing::In));
            if version.is_some_and(|v| v > 1.0) {
                tree.apply_op(piece, Op::MoveTo { position: v2(0.0, -5.0), duration: 0.0, easing: Easing::None });
                tree.apply_op(piece, Op::MoveToOffset { offset: v2(0.0, 80.0), duration: FADE_OUT_DELAY + FADE_OUT_LENGTH, easing: Easing::In });
            }
            // RNG.NextSingle(-8.6f, 8.6f)
            let rotation = -8.6f32 + crate::rng::next_single() * (8.6f32 - -8.6f32);
            tree.apply_op(piece, Op::RotateTo { rotation: 0.0, duration: 0.0, easing: Easing::None });
            let q = tree.apply_op(piece, Op::RotateTo { rotation, duration: FADE_IN_LENGTH, easing: Easing::None });
            let q = tree.seq_then(q, 0.0);
            tree.seq_append_op(q, Op::RotateTo { rotation: rotation * 2.0, duration: FADE_OUT_DELAY + FADE_OUT_LENGTH - FADE_IN_LENGTH, easing: Easing::In });
            return Some(rotation);
        }
    } else {
        // lazer: LegacyJudgementPieceOld.PlayAnimation. These multipliers
        // are float before promotion to double. The second jump falls just
        // after 144 ms, so a frame at exactly 144 ms still has scale 0.9.
        let fifth = FADE_IN_LENGTH * f64::from(0.2_f32);
        let q = tree.apply_op(piece, scale(0.6, 0.0, Easing::None));
        let q = tree.seq_then(q, 0.0);
        let q = tree.seq_append_op(q, scale(1.1, FADE_IN_LENGTH * f64::from(0.8_f32), Easing::None)); // t = 0.8
        let q = tree.seq_then(q, 0.0);
        let q = tree.seq_delay(q, fifth); // t = 1.0
        let q = tree.seq_append_op(q, scale(0.9, fifth, Easing::None)); // t = 1.2
        let q = tree.seq_then(q, 0.0);
        // stable dictates scale of 0.9->1 over time 1.0 to 1.4, but we are already at 1.2, so the value is forced to 0.95 first
        let q = tree.seq_append_op(q, scale(0.95, 0.0, Easing::None));
        tree.seq_append_op(q, scale(final_scale, fifth, Easing::None)); // t = 1.4
    }
    None
}

/// `IAnimatableJudgement.PlayAnimation` of the body, inside the absolute sequence the caller began at the result's time.
/// Returns the miss angle drawn from the shared framework RNG for other painters of this frame.
pub fn play(tree: &mut Tree, body: &mut LegacyBody, skin: &LegacyFieldSkin, result: HitResult) -> Option<f32> {
    let version = skin.config.version;
    // `animation?.GotoFrame(0)` (of the piece, and of the temporary old piece's own): the first frame, position 0 from now (`Seek` of a
    // loaded animation consumes the clock). A judgement that is new counts again from its animation's `LoadComplete`: see
    // `update_animations`.
    let now = tree.time_of(body.piece);
    for a in body.anims.iter_mut() {
        a.goto_first_frame(tree, now);
    }
    body.anim_wait = (!body.loaded && !body.anims.is_empty()).then_some(now);
    match body.style {
        PieceStyle::TickHit => {
            // LegacyJudgementPieceSliderTickHit.PlayAnimation
            let q = tree.apply_op(body.piece, Op::MoveToOffset { offset: v2(0.0, -10.0), duration: 300.0, easing: Easing::Out });
            let q = tree.seq_then(q, 0.0);
            tree.seq_append_op(q, Op::FadeOut { duration: 60.0, easing: Easing::None });
        }
        PieceStyle::Old => return play_old(tree, body.piece, result, version, 1.0, false, body.animated),
        PieceStyle::New => {
            const FADE_IN_LENGTH: f64 = 120.0;
            const FADE_OUT_DELAY: f64 = 500.0;
            const FADE_OUT_LENGTH: f64 = 600.0;
            if let Some(p) = body.particles.as_mut() {
                // start the particles already some way into their animation to break cluster away from centre
                tree.begin_delayed_sequence(p.node, -100.0, true);
                p.restart(tree);
                tree.end_delayed_sequence(p.node, -100.0, true);
            }
            tree.apply_op(body.piece, Op::FadeInFromZero { duration: FADE_IN_LENGTH, easing: Easing::None });
            let s = tree.delay(body.piece, FADE_OUT_DELAY);
            tree.seq_append_op(s, Op::FadeOut { duration: FADE_OUT_LENGTH, easing: Easing::None });
            // new style non-miss judgements show the original style temporarily, with additive colour
            if let Some((old, _)) = body.temporary {
                let _ = play_old(tree, old, result, version, 1.05, true, body.animated);
                // Hide() => this.FadeOut()
                tree.apply_op(old, Op::FadeOut { duration: 0.0, easing: Easing::None });
                let s = tree.delay(old, -16.0);
                let s = tree.seq_append_op(s, Op::FadeTo { alpha: 0.5, duration: 56.0, easing: Easing::Out });
                let s = tree.seq_then(s, 0.0);
                tree.seq_append_op(s, Op::FadeOut { duration: 300.0, easing: Easing::None });
            }
            // legacy judgements don't play any transforms if they are an animation
            if body.animated {
                return None;
            }
            tree.apply_op(body.main, Op::ScaleTo { scale: v2(0.9, 0.9), duration: 0.0, easing: Easing::None });
            tree.apply_op(body.main, Op::ScaleTo { scale: v2(1.05, 1.05), duration: FADE_OUT_DELAY + FADE_OUT_LENGTH, easing: Easing::None });
        }
    }
    None
}

/// lazer: ParticleExplosion.LoadComplete runs when its parent is first present.
/// A fractional judgement can already be partway into the fade on the first
/// update. A judgement at exactly the clock time starts with zero alpha.
pub fn try_load(tree: &mut Tree, body: &mut LegacyBody) -> bool {
    if body.loaded {
        return true;
    }
    if let Some(p) = body.particles.as_mut() {
        tree.apply_transforms_at(body.piece, tree.time_of(body.piece), false);
        if !tree.node(body.piece).is_present() {
            return false;
        }
        p.restart(tree);
    }
    body.loaded = true;
    true
}

/// `Animation.Update` of the body's animations: the frame for the clock's time. Call it in the pass's judgement layer update (after `load_complete`).
pub fn update_animations(tree: &mut Tree, body: &mut LegacyBody) {
    if body.anims.is_empty() {
        return;
    }
    let now = tree.time_of(body.piece);
    // `AnimationClockComposite.LoadComplete` consumes the clock: the position is 0 from there. A new judgement's animations load in the
    // first pass after `PlayAnimation` whose clock time is later (PROVEN: oracle `legacy-user-skin-anim`: hits at 6410, 6608 and 6805 map
    // time, frames 4 ms after the first later pass; a pass at the same clock time, as a replay frame's, is not a frame of lazer's).
    if let Some(played) = body.anim_wait
        && now > played + 0.001
    {
        body.anim_wait = None;
        for a in body.anims.iter_mut() {
            a.goto_first_frame(tree, now);
        }
    }
    for a in body.anims.iter_mut() {
        a.update(tree, now);
    }
}

/// `ParticleExplosionDrawNode.Blit` of the body's particles.
pub fn build_quads(tree: &mut Tree, body: &LegacyBody) {
    if let Some(p) = &body.particles {
        p.build_quads(tree);
    }
}

/// The node whose `LatestTransformEndTime` is the judgement's own lifetime (`JudgementBody.Drawable`).
pub fn body_node(body: &LegacyBody) -> NodeId {
    body.piece
}

/// `ApplyTransformsAt(double.MinValue)` of a pooled judgement: the body is back at what its constructor made.
pub fn reset(tree: &mut Tree, body: &LegacyBody) {
    for n in [Some(body.piece), body.temporary.map(|t| t.0)].into_iter().flatten() {
        tree.set_alpha(n, 1.0);
        tree.set_scale(n, v2(1.0, 1.0));
        tree.set_position(n, v2(0.0, 0.0));
        tree.set_rotation(n, 0.0);
    }
    tree.set_scale(body.main, v2(1.0, 1.0));
    if let Some(p) = &body.particles {
        tree.set_alpha(p.node, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `ParticleExplosion` of one part, in a 140 box at the origin, read `time` after its start (lazer: ParticleExplosionDrawNode.Blit).
    fn quad_centre_and_alpha(distance: f32, duration: f64, direction: f32, time: f64) -> ([f32; 2], f32) {
        let mut tree = Tree::new();
        let root = tree.root();
        let clock = tree.add_clock(time);
        tree.set_clock(root, Some(clock));
        let node = tree.add(root, Kind::Sprite);
        tree.set_size(node, v2(140.0, 140.0));
        let draw = tree.add(root, Kind::Quads);
        let texture = Texture::from_rgba("t", "test", vec![255; 4 * 4], 2, 2, 1.0).expect("texture");
        let p = Particles { node, draw: Some(draw), texture, start_time: 0.0, parts: vec![ParticlePart { distance, duration, direction }] };
        tree.refresh();
        p.build_quads(&mut tree);
        let q = tree.quads_mut(draw)[0];
        let c = [(q.quad.tl[0] + q.quad.br[0]) / 2.0, (q.quad.tl[1] + q.quad.br[1]) / 2.0];
        (c, q.colour.tl[3])
    }

    #[test]
    fn parts_fly_outward_and_fade_over_their_own_duration() {
        // lazer: ParticlePart.PositionAtTime / AlphaAtTime: the box centre plus `distance * progress` in (sin, cos) of `direction`
        let (c0, a0) = quad_centre_and_alpha(0.5, 1000.0, 0.0, 0.0);
        assert_eq!((c0, a0), ([70.0, 70.0], 1.0));
        let (c, a) = quad_centre_and_alpha(0.5, 1000.0, 0.0, 500.0);
        assert!((c[0] - 70.0).abs() < 1e-3 && (c[1] - (70.0 + 0.25 * 140.0)).abs() < 1e-3, "{c:?}");
        assert!((a - 0.5).abs() < 1e-5, "{a}");
        // past its duration a part rests at its end point, invisible
        let (c, a) = quad_centre_and_alpha(0.5, 1000.0, 0.0, 1500.0);
        assert!((c[1] - (70.0 + 0.5 * 140.0)).abs() < 1e-3 && a == 0.0, "{c:?} {a}");
    }
}
