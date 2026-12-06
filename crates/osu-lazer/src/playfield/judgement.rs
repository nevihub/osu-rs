//! `DrawableOsuJudgement` with the Argon skin's judgement pieces: the text and ring explosion of a hit, the dot of a missed slider tick,
//! the hit lighting, and the proxied content that is drawn above the hit objects. With the Triangles skin the pieces are lazer's
//! `DefaultJudgementPiece` (`OsuJudgementPiece`) and `DefaultJudgementPieceSliderTickMiss`.
//!
//! lazer: osu.Game.Rulesets.Osu/UI/OsuPlayfield.cs (`onNewResult`, `onJudgementLoaded`), osu.Game/Rulesets/Judgements/DrawableJudgement.cs,
//! osu.Game/Rulesets/Judgements/TextJudgementPiece.cs, osu.Game.Rulesets.Osu/Objects/Drawables/DrawableOsuJudgement.cs,
//! osu.Game.Rulesets.Osu/Objects/Drawables/SkinnableLighting.cs, osu.Game.Rulesets.Osu/Skinning/Argon/ArgonJudgementPiece.cs,
//! osu.Game.Rulesets.Osu/Skinning/Argon/ArgonJudgementPieceSliderTickMiss.cs, osu.Game.Rulesets.Osu/Skinning/Argon/OsuArgonSkinTransformer.cs,
//! osu.Game/Rulesets/Judgements/DefaultJudgementPiece.cs, TextJudgementPiece.cs,
//! osu.Game.Rulesets.Osu/Skinning/Default/DefaultJudgementPieceSliderTickMiss.cs, OsuTrianglesSkinTransformer.cs.
//!
//! Each shown judgement is a new node tree (lazer takes one from a pool: nothing drawn differs). The tree frees the node when its
//! lifetime has ended; the owner then removes the proxy in the layer above the hit objects (`Judgements::prune`).
//!
//! shortcut: `HitLighting` is on (lazer's default) and `DisplayJudgements` too; neither is a setting here. Upgrade when the settings
//! screen has them.

use crate::argon::pieces::{add_circle, add_ring_piece, update_circulars};
use crate::hud::util::colour_for_hit_result;
use crate::text::add_osu_sprite_text;
use osu_judge::HitResult;
use osu_ui::{v2, Anchor, Axes, BlendingParameters, Color4, ColourInfo, Easing, FontWeight, Kind, NodeId, Op, OsuFont, Tree, Typeface};

/// DrawableJudgement.judgement_size
const JUDGEMENT_SIZE: f32 = 128.0;
/// ArgonSliderScorePoint.SIZE
const SCORE_POINT_SIZE: f32 = 12.0;
/// DrawableSliderTick.DEFAULT_TICK_SIZE
const DEFAULT_TICK_SIZE: f32 = 16.0;

/// Whether `OsuPlayfield`'s judgement pooler has a pool for `result` (`judgementPooler.Get` returns null for any other).
pub fn is_pooled(result: HitResult) -> bool {
    matches!(result, HitResult::Great | HitResult::Ok | HitResult::Meh | HitResult::Miss | HitResult::LargeTickHit | HitResult::SliderTailHit | HitResult::LargeTickMiss | HitResult::IgnoreMiss)
}

/// lazer: HitResult.IsHit (for the pooled results)
fn is_hit(result: HitResult) -> bool {
    !matches!(result, HitResult::Miss | HitResult::LargeTickMiss | HitResult::IgnoreMiss)
}

/// lazer: HitResult.IsTick (for the pooled results)
fn is_tick(result: HitResult) -> bool {
    matches!(result, HitResult::LargeTickHit | HitResult::SliderTailHit | HitResult::LargeTickMiss)
}

/// lazer: HitResult.GetDescription().ToUpper() (the results that get a text piece)
fn description_upper(result: HitResult) -> &'static str {
    match result {
        HitResult::Miss => "MISS",
        HitResult::Meh => "MEH",
        HitResult::Ok => "OK",
        HitResult::Great => "GREAT",
        other => panic!("no text judgement piece for {}", other.name()),
    }
}

/// One shown judgement.
struct Shown {
    root: NodeId,
    /// the proxy of `aboveHitObjectsContent` in the layer above the hit objects
    proxy: NodeId,
    circulars: Vec<NodeId>,
    born_pass: u64,
    /// what `PrepareForUse` still has to do: lazer's pool hands the drawable over in the update of the hit object, after the judgement
    /// layer's update of this frame, so it sits in the tree unloaded (`Ready`, not alive, at the origin) until the layer's next update.
    pending: Option<Pending>,
}

/// What `DrawableOsuJudgement.PrepareForUse` and `DrawableJudgement.runAnimation` act on.
struct Pending {
    result: HitResult,
    time: f64,
    position: osu_core::Vec2,
    accent: Color4,
    lighting: NodeId,
    content: Body,
}

#[derive(Clone, Copy)]
enum Body {
    Empty(NodeId),
    Dot(NodeId),
    Text { piece: NodeId, text: NodeId, ring: Option<NodeId> },
    /// The Triangles skin's `OsuJudgementPiece` (nothing is proxied above the hit objects)
    Default { piece: NodeId, text: NodeId },
}

/// The judgements on screen.
#[derive(Default)]
pub struct Judgements {
    shown: Vec<Shown>,
}

/// What `OsuPlayfield.onNewResult` hands to `DrawableOsuJudgement.Apply`.
pub struct Judged {
    pub result: HitResult,
    /// `Result.TimeAbsolute`
    pub time: f64,
    /// the judged object's `ToScreenSpace(OriginPosition)` in the playfield's space
    pub position: osu_core::Vec2,
    /// `HitObject.Scale`
    pub scale: f32,
    /// the judged object's `AccentColour`
    pub accent: Color4,
    /// the Triangles skin's pieces
    pub triangles: bool,
}

impl Judgements {
    /// `judgementLayer.Add(judgementPooler.Get(result.Type, doj => doj.Apply(result, judgedObject)))` and the proxy of its content.
    /// `layer` is the `JudgementContainer`, `above` the layer above the hit objects.
    pub fn show(&mut self, tree: &mut Tree, layer: NodeId, above: NodeId, pass: u64, j: &Judged) {
        let result = j.result;
        let root = tree.add(layer, Kind::Container);
        tree.set_type_name(root, "DrawableOsuJudgement");
        tree.set_origin(root, Anchor::CENTRE);
        // DrawableJudgement.RemoveCompletedTransforms => false
        tree.set_remove_completed_transforms(root, false);
        let mut circulars = Vec::new();

        // DrawableJudgement(): AddInternal(aboveHitObjectsContent = new Container { Depth = float.MinValue, RelativeSizeAxes = Axes.Both })
        let above_content = tree.add_with_depth(root, Kind::Container, f32::MIN);
        tree.set_relative_size_axes(above_content, Axes::BOTH);

        // DrawableJudgement.load -> prepareDrawables: the skinned body
        let body = tree.add(root, Kind::Container);
        tree.set_type_name(body, "SkinnableDrawable");
        tree.set_relative_size_axes(body, Axes::BOTH);
        // OsuArgonSkinTransformer: LargeTickHit and SliderTailHit have no Argon piece, so `CreateDefaultJudgement` runs: a tick that is
        // hit shows nothing. IgnoreMiss and LargeTickMiss are the dot, everything else the text with the ring explosion.
        let content = match result {
            HitResult::LargeTickHit | HitResult::SliderTailHit => {
                Body::Empty(add_empty(tree, body))
            }
            HitResult::IgnoreMiss | HitResult::LargeTickMiss => {
                // ArgonJudgementPieceSliderTickMiss: a CompositeDrawable holding a Circle
                let piece = tree.add(body, Kind::Container);
                tree.set_type_name(piece, if j.triangles { "DefaultJudgementPieceSliderTickMiss" } else { "ArgonJudgementPieceSliderTickMiss" });
                centre(tree, piece);
                let dot = add_circle(tree, piece, &mut circulars);
                centre(tree, dot);
                tree.set_blending(dot, BlendingParameters::ADDITIVE);
                tree.set_colour(dot, ColourInfo::from_color4(colour_for_hit_result(result)));
                let dot_size = if j.triangles { DEFAULT_TICK_SIZE } else { SCORE_POINT_SIZE };
                tree.set_size(dot, v2(dot_size, dot_size));
                Body::Dot(dot)
            }
            _ if j.triangles => {
                // OsuJudgementPiece (a DefaultJudgementPiece): AutoSizeAxes Both, Origin Centre; TextJudgementPiece.load adds the text
                let piece = tree.add(body, Kind::Container);
                tree.set_type_name(piece, "OsuJudgementPiece");
                tree.set_origin(piece, Anchor::CENTRE);
                tree.set_anchor(piece, Anchor::CENTRE);
                tree.set_auto_size_axes(piece, Axes::BOTH);
                let text = add_osu_sprite_text(tree, piece);
                centre(tree, text);
                tree.set_font(text, OsuFont::get_font(Typeface::Venera, 20.0, FontWeight::Bold, false, false));
                tree.set_scale(text, v2(0.85, 1.0));
                tree.set_colour(text, ColourInfo::from_color4(colour_for_hit_result(result)));
                tree.set_text(text, description_upper(result));
                Body::Default { piece, text }
            }
            _ => {
                // ArgonJudgementPiece: AutoSizeAxes Both, Origin Centre; TextJudgementPiece.load adds the text, ArgonJudgementPiece.load the ring
                let piece = tree.add(body, Kind::Container);
                tree.set_type_name(piece, "ArgonJudgementPiece");
                centre(tree, piece);
                tree.set_auto_size_axes(piece, Axes::BOTH);
                let colour = colour_for_hit_result(result);
                let text = add_osu_sprite_text(tree, piece);
                centre(tree, text);
                tree.set_blending(text, BlendingParameters::ADDITIVE);
                tree.set_spacing(text, v2(5.0, 0.0));
                tree.set_font(text, OsuFont::get_font(Typeface::Torus, 20.0, FontWeight::Bold, false, false));
                tree.set_colour(text, ColourInfo::from_color4(colour));
                tree.set_text(text, description_upper(result));
                let ring = if is_hit(result) { Some(add_ring_explosion(tree, piece, result, colour, &mut circulars)) } else { None };
                Body::Text { piece, text, ring }
            }
        };

        // DrawableOsuJudgement.load: Lighting (Depth = float.MaxValue, Alpha = 0)
        let lighting = tree.add_with_depth(root, Kind::Container, f32::MAX);
        tree.set_type_name(lighting, "SkinnableLighting");
        centre(tree, lighting);
        tree.set_relative_size_axes(lighting, Axes::BOTH);
        tree.set_blending(lighting, BlendingParameters::ADDITIVE);
        tree.set_alpha(lighting, 0.0);
        let empty = add_empty(tree, lighting);
        centre(tree, empty);

        // the content proxied above the hit objects: `IAnimatableJudgement.GetAboveHitObjectsProxiedContent`
        match content {
            Body::Empty(_) => {}
            Body::Dot(dot) => {
                tree.create_proxy(above_content, dot);
            }
            Body::Text { text, .. } => {
                tree.create_proxy(above_content, text);
            }
            // DefaultJudgementPiece.GetAboveHitObjectsProxiedContent => null
            Body::Default { .. } => {}
        }

        // DrawableOsuJudgement.Apply (the position is set by `PrepareForUse`, see `start_pending`)
        tree.set_scale(root, v2(j.scale, j.scale));
        // the sizes come last: the relative children were added while the parent had no size (see `argon::pieces`)
        tree.set_size(root, v2(JUDGEMENT_SIZE, JUDGEMENT_SIZE));

        // OsuPlayfield.onNewResult: the proxied content is drawn in front of the earlier judgements' (`ChangeChildDepth(-TimeAbsolute)`)
        let proxy = tree.create_proxy(above, above_content);
        tree.change_child_depth(proxy, (-j.time) as f32);
        self.shown.push(Shown { root, proxy, circulars, born_pass: pass, pending: Some(Pending { result, time: j.time, position: j.position, accent: j.accent, lighting, content }) });
    }

    /// `DrawableOsuJudgement.PrepareForUse` and `DrawableJudgement.runAnimation` of the judgements added in an earlier pass: the layer's
    /// update in the next frame loads them. Call it at the start of a pass, before the hit objects are updated.
    pub fn start_pending(&mut self, tree: &mut Tree) {
        for s in self.shown.iter_mut() {
            let Some(p) = s.pending.take() else { continue };
            let (result, root, lighting) = (p.result, s.root, p.lighting);
            // Lighting.SetColourFrom: `targetResult.IsHit && !targetResult.Type.IsTick() ? AccentColour : Color4.Transparent`
            let colour = if is_hit(result) && !is_tick(result) { p.accent } else { Color4::new(1.0, 1.0, 1.0, 0.0) };
            tree.set_colour(lighting, ColourInfo::from_color4(colour));
            tree.set_position(root, v2(p.position.x, p.position.y));

            // DrawableJudgement.runAnimation
            tree.set_lifetime(root, p.time, f64::MAX);
            let seq = tree.begin_absolute_sequence(root, p.time, true);
            if is_hit(result) {
                // DrawableOsuJudgement.ApplyHitAnimations (hit lighting on)
                tree.set_alpha(lighting, 0.0);
                let q = tree.apply_op(lighting, Op::ScaleTo { scale: v2(0.8, 0.8), duration: 0.0, easing: Easing::None });
                tree.seq_append_op(q, Op::ScaleTo { scale: v2(1.2, 1.2), duration: 600.0, easing: Easing::Out });
                let q = tree.apply_op(lighting, Op::FadeIn { duration: 200.0, easing: Easing::None });
                let q = tree.seq_then(q, 0.0);
                let q = tree.seq_delay(q, 200.0);
                tree.seq_append_op(q, Op::FadeOut { duration: 1000.0, easing: Easing::None });
                // extend the lifetime to cover lighting fade
                tree.set_lifetime(root, p.time, tree.latest_transform_end_time(lighting));
            }
            let drawable = match p.content {
                Body::Empty(e) => e,
                Body::Default { piece, text } => {
                    // OsuJudgementPiece.PlayAnimation
                    if result != HitResult::Miss {
                        let q = tree.apply_op(text, Op::ScaleTo { scale: v2(0.8, 1.0), duration: 0.0, easing: Easing::None });
                        tree.seq_append_op(q, Op::ScaleTo { scale: v2(1.2, 1.0), duration: 1800.0, easing: Easing::OutQuint });
                    }
                    // DefaultJudgementPiece.PlayAnimation
                    if !is_hit(result) {
                        tree.apply_op(piece, Op::ScaleTo { scale: v2(1.6, 1.6), duration: 0.0, easing: Easing::None });
                        tree.apply_op(piece, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 100.0, easing: Easing::In });
                        tree.apply_op(piece, Op::MoveTo { position: v2(0.0, 0.0), duration: 0.0, easing: Easing::None });
                        tree.apply_op(piece, Op::MoveToOffset { offset: v2(0.0, 100.0), duration: 800.0, easing: Easing::InQuint });
                        tree.apply_op(piece, Op::RotateTo { rotation: 0.0, duration: 0.0, easing: Easing::None });
                        tree.apply_op(piece, Op::RotateTo { rotation: 40.0, duration: 800.0, easing: Easing::InQuint });
                    }
                    tree.apply_op(piece, Op::FadeOutFromOne { duration: 800.0, easing: Easing::None });
                    piece
                }
                Body::Dot(dot) => {
                    let piece = tree.node(dot).parent.expect("the dot's piece");
                    // ArgonJudgementPieceSliderTickMiss.PlayAnimation
                    tree.apply_op(piece, Op::ScaleTo { scale: v2(1.4, 1.4), duration: 0.0, easing: Easing::None });
                    tree.apply_op(piece, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 150.0, easing: Easing::Out });
                    tree.apply_op(piece, Op::FadeOutFromOne { duration: 600.0, easing: Easing::None });
                    piece
                }
                Body::Text { piece, text, ring } => {
                    // ArgonJudgementPiece.PlayAnimation
                    if is_hit(result) {
                        tree.apply_op(piece, Op::FadeOutFromOne { duration: 800.0, easing: Easing::None });
                        let q = tree.apply_op(text, Op::FadeInFromZero { duration: 300.0, easing: Easing::OutQuint });
                        let q = tree.seq_append_op(q, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 0.0, easing: Easing::None });
                        tree.seq_append_op(q, Op::ScaleTo { scale: v2(1.2, 1.2), duration: 1800.0, easing: Easing::OutQuint });
                    } else {
                        tree.apply_op(piece, Op::FadeOutFromOne { duration: 800.0, easing: Easing::None });
                        tree.apply_op(piece, Op::ScaleTo { scale: v2(1.6, 1.6), duration: 0.0, easing: Easing::None });
                        tree.apply_op(piece, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 100.0, easing: Easing::In });
                        tree.apply_op(piece, Op::MoveTo { position: v2(0.0, 0.0), duration: 0.0, easing: Easing::None });
                        tree.apply_op(piece, Op::MoveToOffset { offset: v2(0.0, 100.0), duration: 800.0, easing: Easing::InQuint });
                        tree.apply_op(piece, Op::RotateTo { rotation: 0.0, duration: 0.0, easing: Easing::None });
                        tree.apply_op(piece, Op::RotateTo { rotation: 40.0, duration: 800.0, easing: Easing::InQuint });
                    }
                    if let Some(ring) = ring {
                        play_ring_explosion(tree, ring, result);
                    }
                    piece
                }
            };
            // a derived version of DrawableJudgement may be proposing a lifetime. If not adjusted (or the skinned portion requires greater
            // bounds than calculated) use the skinned source's lifetime.
            let last = tree.latest_transform_end_time(drawable);
            let end = tree.node(root).lifetime_end;
            if end == f64::MAX || last > end {
                tree.set_lifetime(root, p.time, last);
            }
            tree.end_absolute_sequence(seq);
        }
    }

    /// Removes the proxy of every judgement the tree has removed (its lifetime ended). Call it after `Tree::update`.
    pub fn prune(&mut self, tree: &mut Tree) {
        self.shown.retain(|s| {
            if tree.node(s.root).type_name == Some("DrawableOsuJudgement") {
                return true;
            }
            tree.remove(s.proxy);
            false
        });
    }

    /// `CircularContainer.Update` of the ring pieces and the dot, for the judgements the draw tree of this pass has visited.
    pub fn update_circulars(&mut self, tree: &mut Tree, pass: u64) {
        for s in &self.shown {
            // an object added in this pass is not visited by the draw tree generation of this pass (see `Playfield::finish_frame`)
            if s.born_pass != pass {
                update_circulars(tree, &s.circulars);
            }
        }
    }

    pub fn len(&self) -> usize {
        self.shown.len()
    }

    pub fn is_empty(&self) -> bool {
        self.shown.is_empty()
    }
}

/// `Anchor = Origin = Centre`
fn centre(tree: &mut Tree, n: NodeId) {
    tree.set_anchor(n, Anchor::CENTRE);
    tree.set_origin(n, Anchor::CENTRE);
}

/// `Drawable.Empty()`: an `EmptyDrawable` (a drawable that is never drawn); `SkinnableDrawable` centres its content.
fn add_empty(tree: &mut Tree, parent: NodeId) -> NodeId {
    let e = tree.add(parent, Kind::Container);
    tree.set_type_name(e, "EmptyDrawable");
    centre(tree, e);
    e
}

/// lazer: ArgonJudgementPiece.RingExplosion (constructor)
fn add_ring_explosion(tree: &mut Tree, parent: NodeId, result: HitResult, colour: Color4, circulars: &mut Vec<NodeId>) -> NodeId {
    const THICKNESS: f32 = 4.0;
    const SMALL_SIZE: f32 = 9.0;
    const LARGE_SIZE: f32 = 14.0;
    let ring = tree.add(parent, Kind::Container);
    tree.set_type_name(ring, "RingExplosion");
    centre(tree, ring);
    tree.set_blending(ring, BlendingParameters::ADDITIVE);
    // Colour = colours.ForHitResult(Result)
    tree.set_colour(ring, ColourInfo::from_color4(colour));
    let (small, large) = ring_counts(result);
    for _ in 0..small {
        let p = add_ring_piece(tree, ring, THICKNESS, circulars);
        tree.set_size(p, v2(SMALL_SIZE, SMALL_SIZE));
    }
    for _ in 0..large {
        let p = add_ring_piece(tree, ring, THICKNESS, circulars);
        tree.set_size(p, v2(LARGE_SIZE, LARGE_SIZE));
    }
    ring
}

/// `(countSmall, countLarge)` of the explosion for a result.
fn ring_counts(result: HitResult) -> (usize, usize) {
    match result {
        HitResult::Meh => (3, 0),
        HitResult::Ok | HitResult::Good => (4, 0),
        HitResult::Great | HitResult::Perfect => (4, 4),
        _ => (0, 0),
    }
}

/// lazer: ArgonJudgementPiece.RingExplosion.travel
fn ring_travel(result: HitResult) -> f32 {
    let travel = 52.0f32;
    match result {
        HitResult::Meh => travel * 0.3,
        HitResult::Ok | HitResult::Good => travel * 0.6,
        _ => travel,
    }
}

/// lazer: ArgonJudgementPiece.RingExplosion.PlayAnimation. Draws two numbers per piece from the framework's `RNG`.
fn play_ring_explosion(tree: &mut Tree, ring: NodeId, result: HitResult) {
    const START_POSITION_RATIO: f32 = 0.3;
    let travel = ring_travel(result);
    let mut children = [NodeId(0); 8];
    let slice = &tree.node(ring).children;
    let len = slice.len().min(children.len());
    children[..len].copy_from_slice(&slice[..len]);
    for &c in &children[..len] {
        // RNG.NextSingle(0, 360), RNG.NextSingle(travel / 2, travel)
        let direction = 0.0f32 + crate::rng::next_single() * (360.0f32 - 0.0f32);
        let distance = travel / 2.0 + crate::rng::next_single() * (travel - travel / 2.0);
        let (cos, sin) = (direction.cos(), direction.sin());
        tree.apply_op(c, Op::MoveTo { position: v2(cos * distance * START_POSITION_RATIO, sin * distance * START_POSITION_RATIO), duration: 0.0, easing: Easing::None });
        tree.apply_op(c, Op::MoveTo { position: v2(cos * distance, sin * distance), duration: 600.0, easing: Easing::OutQuint });
    }
    tree.apply_op(ring, Op::FadeOutFromOne { duration: 1000.0, easing: Easing::OutQuint });
}
