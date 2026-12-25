//! `DrawableOsuJudgement` with the Argon skin's judgement pieces: the text and ring explosion of a hit, the dot of a missed slider tick,
//! the hit lighting, and the proxied content that is drawn above the hit objects. With the Triangles skin the pieces are lazer's
//! `DefaultJudgementPiece` (`OsuJudgementPiece`) and `DefaultJudgementPieceSliderTickMiss`.
//!
//! lazer: osu.Game.Rulesets.Osu/UI/OsuPlayfield.cs (`judgementPooler`, `onNewResult`, `onJudgementLoaded`),
//! osu.Game/Rulesets/UI/JudgementPooler.cs (`JudgementPooler`, `DrawableJudgementPool`),
//! osu.Game/Rulesets/Judgements/DrawableJudgement.cs (`PrepareForUse`, `FreeAfterUse`, `runAnimation`),
//! osu.Game/Rulesets/Judgements/TextJudgementPiece.cs, osu.Game.Rulesets.Osu/Objects/Drawables/DrawableOsuJudgement.cs,
//! osu.Game.Rulesets.Osu/Objects/Drawables/SkinnableLighting.cs, osu.Game.Rulesets.Osu/Skinning/Argon/ArgonJudgementPiece.cs,
//! osu.Game.Rulesets.Osu/Skinning/Argon/ArgonJudgementPieceSliderTickMiss.cs, osu.Game.Rulesets.Osu/Skinning/Argon/OsuArgonSkinTransformer.cs,
//! osu.Game/Rulesets/Judgements/DefaultJudgementPiece.cs, TextJudgementPiece.cs,
//! osu.Game.Rulesets.Osu/Skinning/Default/DefaultJudgementPieceSliderTickMiss.cs, OsuTrianglesSkinTransformer.cs.
//!
//! `DrawableOsuJudgement` subtrees are pooled per `HitResult` (lazer's `JudgementPooler` / `DrawablePool`): each pooled judgement
//! stays detached in `Judgements::pools` until `show` attaches it to `judgementLayer` and its proxy to `judgementAboveHitObjectLayer`.
//! When its lifetime ends, `Judgements::prune` detaches both, clears transforms and restores initial state, and returns the subtree
//! to its `HitResult` pool.
//!
//! `OsuSetting.HitLighting` arrives as `Judged::hit_lighting` (read per judgement, as `DrawableOsuJudgement.ApplyHitAnimations` reads
//! the config when the animation starts); `Playfield::display_judgements` is lazer's `Playfield.DisplayJudgements`.

use crate::argon::pieces::{add_circle, add_ring_piece, update_circulars};
use crate::hud::util::colour_for_hit_result;
use crate::text::add_osu_sprite_text;
use osu_judge::HitResult;
use crate::legacy::judgement::LegacyBody;
use crate::legacy::LegacyFieldSkin;
use osu_ui::{v2, Anchor, Axes, BlendingParameters, Color4, ColourInfo, Easing, FontWeight, Kind, NodeId, Op, OsuFont, Tree, Typeface};
use std::sync::Arc;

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

/// Number of pooled `HitResult` slots (lazer: `OsuPlayfield`'s `judgementPooler`).
const POOL_COUNT: usize = 8;

/// Maps a pooled `HitResult` to its `Judgements::pools` slot.
fn pool_index(result: HitResult) -> usize {
    match result {
        HitResult::Great => 0,
        HitResult::Ok => 1,
        HitResult::Meh => 2,
        HitResult::Miss => 3,
        HitResult::LargeTickHit => 4,
        HitResult::SliderTailHit => 5,
        HitResult::LargeTickMiss => 6,
        HitResult::IgnoreMiss => 7,
        other => panic!("unpooled HitResult {}", other.name()),
    }
}

/// A prepared `DrawableOsuJudgement` subtree and its proxy, either detached in a pool or attached on screen.
struct PooledJudgement {
    root: NodeId,
    /// the proxy of `aboveHitObjectsContent` in the layer above the hit objects
    proxy: NodeId,
    lighting: NodeId,
    content: Body,
    circulars: Vec<NodeId>,
    triangles: bool,
    /// the file skin the body was made for, and the body (`Body::Legacy`)
    legacy: Option<Arc<LegacyFieldSkin>>,
    lbody: Option<LegacyBody>,
}

/// One shown judgement.
struct Shown {
    item: PooledJudgement,
    result: HitResult,
    born_pass: u64,
    /// what `PrepareForUse` still has to do: lazer's pool hands the drawable over in the update of the hit object, after the judgement
    /// layer's update of this frame, so it sits in the tree unloaded (`Ready`, not alive, at the origin) until the layer's next update.
    pending: Option<Pending>,
    /// the legacy body's children are waiting for the first present frame
    load_due: bool,
}

/// What `DrawableOsuJudgement.PrepareForUse` and `DrawableJudgement.runAnimation` act on.
struct Pending {
    index: usize,
    time: f64,
    position: osu_core::Vec2,
    accent: Color4,
    hit_lighting: bool,
}

#[derive(Clone, Copy)]
enum Body {
    Empty(NodeId),
    Dot(NodeId),
    Text { piece: NodeId, text: NodeId, ring: Option<NodeId> },
    /// The Triangles skin's `OsuJudgementPiece` (nothing is proxied above the hit objects)
    Default { piece: NodeId, text: NodeId },
    /// A file skin's piece: `PooledJudgement::lbody`
    Legacy,
}

/// The judgements on screen and their per-`HitResult` pools (lazer: `JudgementPooler<DrawableOsuJudgement>`).
#[derive(Default)]
pub struct Judgements {
    /// Only the headless legacy painter asks for the random inputs to its animations.
    pub(super) miss_rolls: Option<Vec<(usize, f32)>>,
    shown: Vec<Shown>,
    pools: [Vec<PooledJudgement>; POOL_COUNT],
}

/// What `OsuPlayfield.onNewResult` hands to `DrawableOsuJudgement.Apply`.
pub struct Judged {
    pub index: usize,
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
    /// the file skin's pieces
    pub legacy: Option<Arc<LegacyFieldSkin>>,
    /// `config.Get<bool>(OsuSetting.HitLighting)`
    pub hit_lighting: bool,
}

impl Judgements {
    /// Pre-creates detached judgement subtrees per `HitResult` (lazer: `JudgementPooler.load` / `DrawableJudgementPool : base(20)`).
    pub fn prewarm(&mut self, tree: &mut Tree, triangles: bool, legacy: Option<&Arc<LegacyFieldSkin>>) {
        const INITIAL: [(HitResult, usize); POOL_COUNT] = [
            (HitResult::Great, 20),
            (HitResult::Ok, 4),
            (HitResult::Meh, 4),
            (HitResult::Miss, 4),
            (HitResult::LargeTickHit, 8),
            (HitResult::SliderTailHit, 8),
            (HitResult::LargeTickMiss, 4),
            (HitResult::IgnoreMiss, 4),
        ];
        for (result, count) in INITIAL {
            let slot = pool_index(result);
            self.pools[slot].reserve(count);
            for _ in 0..count {
                self.pools[slot].push(create_pooled(tree, result, triangles, legacy));
            }
        }
    }

    /// Disposes all detached pooled subtrees when the playfield is torn down while its `Tree` lives on.
    pub fn dispose_pools(&mut self, tree: &mut Tree) {
        for pool in &mut self.pools {
            for item in pool.drain(..) {
                tree.dispose(item.proxy);
                tree.dispose(item.root);
            }
        }
    }

    /// `judgementLayer.Add(judgementPooler.Get(result.Type, doj => doj.Apply(result, judgedObject)))` and the proxy of its content.
    /// `layer` is the `JudgementContainer`, `above` the layer above the hit objects.
    ///
    /// lazer: `OsuPlayfield.onNewResult`, `JudgementPooler.Get`, `DrawablePool.Get`.
    pub fn show(&mut self, tree: &mut Tree, layer: NodeId, above: NodeId, pass: u64, j: &Judged) {
        let result = j.result;
        let slot = pool_index(result);
        let item = match self.pools[slot].pop() {
            Some(pooled) if pooled.triangles == (j.triangles || j.legacy.is_some()) && same_skin(pooled.legacy.as_ref(), j.legacy.as_ref()) => pooled,
            Some(stale) => {
                tree.dispose(stale.proxy);
                tree.dispose(stale.root);
                create_pooled(tree, result, j.triangles, j.legacy.as_ref())
            }
            None => create_pooled(tree, result, j.triangles, j.legacy.as_ref()),
        };

        // DrawablePool.Get resets lifetime before Apply; DrawableOsuJudgement.Apply sets Scale
        // (Position is set by `PrepareForUse`, see `start_pending`).
        tree.set_lifetime(item.root, f64::MIN, f64::MAX);
        tree.set_scale(item.root, v2(j.scale, j.scale));

        // OsuPlayfield.onNewResult: judgementLayer.Add(explosion) and ChangeChildDepth(proxy, -TimeAbsolute)
        tree.attach(layer, item.root);
        tree.attach(above, item.proxy);
        tree.change_child_depth(item.proxy, (-j.time) as f32);
        self.shown.push(Shown { item, result, born_pass: pass, load_due: false, pending: Some(Pending { index: j.index, time: j.time, position: j.position, accent: j.accent, hit_lighting: j.hit_lighting }) });
    }

    /// `DrawableOsuJudgement.PrepareForUse` and `DrawableJudgement.runAnimation` of the judgements added in an earlier pass: the layer's
    /// update in the next frame loads them. Call it at the start of a pass, before the hit objects are updated.
    pub fn start_pending(&mut self, tree: &mut Tree) {
        for s in self.shown.iter_mut() {
            if std::mem::take(&mut s.load_due)
                && let Some(body) = s.item.lbody.as_mut()
            {
                s.load_due = !crate::legacy::judgement::try_load(tree, body);
            }
        }
        for s in self.shown.iter_mut() {
            let Some(p) = s.pending.take() else { continue };
            let legacy_skin = s.item.legacy.clone();
            let (result, root, lighting) = (s.result, s.item.root, s.item.lighting);
            // Lighting.SetColourFrom: `targetResult.IsHit && !targetResult.Type.IsTick() ? AccentColour : Color4.Transparent`
            let colour = if is_hit(result) && !is_tick(result) { p.accent } else { Color4::new(1.0, 1.0, 1.0, 0.0) };
            tree.set_colour(lighting, ColourInfo::from_color4(colour));
            tree.set_position(root, v2(p.position.x, p.position.y));

            // DrawableJudgement.runAnimation
            tree.set_lifetime(root, p.time, f64::MAX);
            let seq = tree.begin_absolute_sequence(root, p.time, true);
            if is_hit(result) {
                // DrawableOsuJudgement.ApplyHitAnimations
                tree.set_alpha(lighting, 0.0);
                if p.hit_lighting {
                let q = tree.apply_op(lighting, Op::ScaleTo { scale: v2(0.8, 0.8), duration: 0.0, easing: Easing::None });
                tree.seq_append_op(q, Op::ScaleTo { scale: v2(1.2, 1.2), duration: 600.0, easing: Easing::Out });
                let q = tree.apply_op(lighting, Op::FadeIn { duration: 200.0, easing: Easing::None });
                let q = tree.seq_then(q, 0.0);
                let q = tree.seq_delay(q, 200.0);
                tree.seq_append_op(q, Op::FadeOut { duration: 1000.0, easing: Easing::None });
                // extend the lifetime to cover lighting fade
                tree.set_lifetime(root, p.time, tree.latest_transform_end_time(lighting));
                }
            }
            let drawable = match s.item.content {
                Body::Empty(e) => e,
                Body::Legacy => {
                    let body = s.item.lbody.as_mut().expect("a legacy judgement has its body");
                    let roll = crate::legacy::judgement::play(tree, body, legacy_skin.as_ref().expect("a legacy judgement has its skin"), result);
                    if let (Some(roll), Some(log)) = (roll, &mut self.miss_rolls) {
                        log.push((p.index, roll));
                    }
                    crate::legacy::judgement::body_node(body)
                }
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
            s.load_due = s.item.lbody.as_mut().is_some_and(|body| !crate::legacy::judgement::try_load(tree, body));
        }
    }

    /// Detaches every judgement whose lifetime has ended and returns it to its `HitResult` pool. Call it after `Tree::update`.
    ///
    /// lazer: `PoolableDrawable.Return` / `DrawableJudgement.FreeAfterUse`.
    pub fn prune(&mut self, tree: &mut Tree, time: f64) {
        let mut i = 0;
        while i < self.shown.len() {
            let root = self.shown[i].item.root;
            let node = tree.node(root);
            // Match Drawable.RemoveWhenNotAlive: `!is_alive && time > lifetime_start` once `start_pending` has run.
            if self.shown[i].pending.is_none() && !node.is_alive && time > node.lifetime_start {
                let s = self.shown.remove(i);
                tree.detach(s.item.root);
                tree.detach(s.item.proxy);
                reset_for_pool(tree, &s.item);
                self.pools[pool_index(s.result)].push(s.item);
            } else {
                i += 1;
            }
        }
    }

    /// `CircularContainer.Update` of the ring pieces and the dot, for the judgements the draw tree of this pass has visited.
    pub fn update_circulars(&mut self, tree: &mut Tree, pass: u64) {
        for s in &self.shown {
            // an object added in this pass is not visited by the draw tree generation of this pass (see `Playfield::finish_frame`)
            if s.born_pass != pass {
                update_circulars(tree, &s.item.circulars);
            }
        }
    }

    /// `Animation.Update` of the legacy pieces' numbered frames, in the judgement layer's update of the pass (after `start_pending`).
    pub fn update_animations(&mut self, tree: &mut Tree) {
        for s in self.shown.iter_mut() {
            if let Some(body) = s.item.lbody.as_mut() {
                crate::legacy::judgement::update_animations(tree, body);
            }
        }
    }

    /// `ParticleExplosionDrawNode.Blit` of the legacy pieces on screen (after the frame's update and `Tree::refresh`).
    pub fn build_quads(&self, tree: &mut Tree) {
        for s in &self.shown {
            if let Some(body) = s.item.lbody.as_ref() {
                crate::legacy::judgement::build_quads(tree, body);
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

/// Builds a detached, loaded `DrawableOsuJudgement` subtree and its `ProxyDrawable` for `result`.
///
/// lazer: `JudgementPooler.DrawableJudgementPool.CreateNewDrawable`, `DrawableJudgement.load`, `DrawableOsuJudgement.load`.
fn create_pooled(tree: &mut Tree, result: HitResult, triangles: bool, legacy: Option<&Arc<LegacyFieldSkin>>) -> PooledJudgement {
    // a file skin without a piece for the result shows lazer's default judgement, which the Triangles skin draws
    let triangles = triangles || legacy.is_some();
    let root = tree.new_detached(Kind::Container);
    tree.set_type_name(root, "DrawableOsuJudgement");
    tree.set_origin(root, Anchor::CENTRE);
    // DrawableJudgement.RemoveCompletedTransforms => false
    tree.set_remove_completed_transforms(root, false);
    // Pooled: `Judgements::prune` detaches and returns to the pool when lifetime ends instead of disposing.
    tree.set_remove_when_not_alive(root, false);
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
    let lbody = legacy.and_then(|l| crate::legacy::judgement::create(tree, body, l, result));
    let content = match result {
        _ if lbody.is_some() => Body::Legacy,
        _ if legacy.is_some_and(|l| l.hides_miss(result)) => Body::Empty(add_empty(tree, body)),
        HitResult::LargeTickHit | HitResult::SliderTailHit => {
            Body::Empty(add_empty(tree, body))
        }
        HitResult::IgnoreMiss | HitResult::LargeTickMiss => {
            // ArgonJudgementPieceSliderTickMiss: a CompositeDrawable holding a Circle
            let piece = tree.add(body, Kind::Container);
            tree.set_type_name(piece, if triangles { "DefaultJudgementPieceSliderTickMiss" } else { "ArgonJudgementPieceSliderTickMiss" });
            centre(tree, piece);
            let dot = add_circle(tree, piece, &mut circulars);
            centre(tree, dot);
            tree.set_blending(dot, BlendingParameters::ADDITIVE);
            tree.set_colour(dot, ColourInfo::from_color4(colour_for_hit_result(result)));
            let dot_size = if triangles { DEFAULT_TICK_SIZE } else { SCORE_POINT_SIZE };
            tree.set_size(dot, v2(dot_size, dot_size));
            Body::Dot(dot)
        }
        _ if triangles => {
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
    match legacy.and_then(|l| l.lighting.clone()) {
        // SkinnableLighting("lighting"): a `SkinnableSprite` that draws the skin's picture
        Some(texture) => {
            let sprite = tree.add(lighting, Kind::Sprite);
            tree.set_texture(sprite, Some(texture));
            centre(tree, sprite);
        }
        None => {
            let empty = add_empty(tree, lighting);
            centre(tree, empty);
        }
    }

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
        Body::Legacy => {
            tree.create_proxy(above_content, lbody.as_ref().expect("a legacy judgement has its body").above);
        }
    }

    // the sizes come last: the relative children were added while the parent had no size (see `argon::pieces`)
    tree.set_size(root, v2(JUDGEMENT_SIZE, JUDGEMENT_SIZE));

    // DrawableJudgement.ProxiedAboveHitObjectsContent: detached proxy, attached to `judgementAboveHitObjectLayer` while shown
    let proxy = tree.new_detached(Kind::Container);
    tree.link_proxy(proxy, above_content);

    tree.load_now(root);
    tree.load_now(proxy);

    PooledJudgement { root, proxy, lighting, content, circulars, triangles, legacy: legacy.cloned(), lbody }
}

/// Clears all transforms and restores the initial pre-animation state before returning a judgement to its pool.
///
/// lazer: `DrawableJudgement.runAnimation` (`ApplyTransformsAt(double.MinValue, true); ClearTransforms(true);`).
fn reset_for_pool(tree: &mut Tree, item: &PooledJudgement) {
    tree.clear_transforms_after(item.root, f64::MIN, true, None);
    tree.set_position(item.root, v2(0.0, 0.0));
    tree.set_lifetime(item.root, f64::MIN, f64::MAX);
    tree.set_alpha(item.lighting, 0.0);
    tree.set_scale(item.lighting, v2(1.0, 1.0));
    match item.content {
        Body::Empty(_) => {}
        Body::Legacy => {
            let body = item.lbody.as_ref().expect("a legacy judgement has its body");
            crate::legacy::judgement::reset(tree, body);
        }
        Body::Dot(dot) => {
            let piece = tree.node(dot).parent.expect("the dot's piece");
            tree.set_alpha(piece, 1.0);
            tree.set_scale(piece, v2(1.0, 1.0));
        }
        Body::Default { piece, text } => {
            tree.set_alpha(piece, 1.0);
            tree.set_scale(piece, v2(1.0, 1.0));
            tree.set_position(piece, v2(0.0, 0.0));
            tree.set_rotation(piece, 0.0);
            tree.set_scale(text, v2(0.85, 1.0));
        }
        Body::Text { piece, text, ring } => {
            tree.set_alpha(piece, 1.0);
            tree.set_scale(piece, v2(1.0, 1.0));
            tree.set_position(piece, v2(0.0, 0.0));
            tree.set_rotation(piece, 0.0);
            tree.set_alpha(text, 1.0);
            tree.set_scale(text, v2(1.0, 1.0));
            if let Some(ring) = ring {
                tree.set_alpha(ring, 1.0);
            }
        }
    }
}

/// Whether two pooled judgements were made for the same file skin (or both for none).
fn same_skin(a: Option<&Arc<LegacyFieldSkin>>, b: Option<&Arc<LegacyFieldSkin>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        _ => false,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_skins_slider_points_hide_the_default_miss() {
        use crate::hud::legacy::FolderSkinStack;
        let base = std::env::temp_dir().join(format!("osu-rs-empty-miss-{}", std::process::id()));
        let dirs = [base.join("user"), base.join("classic")];
        for d in &dirs {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(dirs[0].join("skin.ini"), "[General]\nVersion: 1.0\n").unwrap();
        image::RgbaImage::from_pixel(4, 4, image::Rgba([255u8; 4])).save(dirs[0].join("sliderpoint30.png")).unwrap();
        let mut tree = Tree::new();
        tree.set_fonts(osu_render::FontStore::new(100.0));
        let skin = Arc::new(LegacyFieldSkin::load(&mut tree, &FolderSkinStack::new(&dirs), "old").unwrap());
        std::fs::remove_dir_all(base).unwrap();
        let tick = create_pooled(&mut tree, HitResult::LargeTickMiss, false, Some(&skin));
        assert!(matches!(tick.content, Body::Empty(_)), "sliderpoint30 without slidertickmiss draws nothing");
        // no sliderpoint10: the search goes on to the default piece
        let end = create_pooled(&mut tree, HitResult::IgnoreMiss, false, Some(&skin));
        assert!(matches!(end.content, Body::Dot(_)));

        // an empty miss plays and leaves like any other judgement
        let root = tree.root();
        let (layer, above) = (tree.add(root, Kind::Container), tree.add(root, Kind::Container));
        let mut judgements = Judgements::default();
        let j = Judged { index: 0, result: HitResult::LargeTickMiss, time: 1000.0, position: osu_core::Vec2::new(0.0, 0.0), scale: 1.0, accent: Color4::WHITE, triangles: false, legacy: Some(skin), hit_lighting: true };
        judgements.show(&mut tree, layer, above, 1, &j);
        for t in [1000.0, 1100.0] {
            tree.set_clock_time(osu_ui::ClockId(0), t);
            judgements.start_pending(&mut tree);
            tree.update();
            judgements.prune(&mut tree, t);
        }
        assert!(judgements.is_empty());
    }

    #[test]
    fn judgements_pool_reuses_root_and_proxy_after_prune() {
        let mut tree = Tree::new();
        let root = tree.root();
        let layer = tree.add(root, Kind::Container);
        let above = tree.add(root, Kind::Container);
        let mut judgements = Judgements::default();
        judgements.prewarm(&mut tree, false, None);
        assert_eq!(judgements.pools[pool_index(HitResult::Great)].len(), 20);

        let j1 = Judged {
            index: 0,
            result: HitResult::Great,
            time: 1000.0,
            position: osu_core::Vec2::new(100.0, 200.0),
            scale: 1.0,
            accent: Color4::WHITE,
            triangles: false,
            legacy: None,
            hit_lighting: true,
        };
        judgements.show(&mut tree, layer, above, 1, &j1);
        assert_eq!(judgements.pools[pool_index(HitResult::Great)].len(), 19);
        let first_root = judgements.shown[0].item.root;
        let first_proxy = judgements.shown[0].item.proxy;

        tree.set_clock_time(osu_ui::ClockId(0), 1000.0);
        judgements.start_pending(&mut tree);
        tree.update();
        assert!(tree.node(first_root).is_alive);

        // Advance past lighting fade (1400 ms) so lifetime ends and prune returns it to the pool.
        tree.set_clock_time(osu_ui::ClockId(0), 2500.0);
        tree.update();
        judgements.prune(&mut tree, 2500.0);
        assert!(judgements.is_empty());
        assert_eq!(judgements.pools[pool_index(HitResult::Great)].len(), 20);
        assert!(tree.node(first_root).parent.is_none());
        assert!(tree.node(first_proxy).parent.is_none());

        // Next Great pops the exact same root and proxy (LIFO).
        let j2 = Judged { time: 2600.0, ..j1 };
        judgements.show(&mut tree, layer, above, 2, &j2);
        assert_eq!(judgements.shown[0].item.root, first_root);
        assert_eq!(judgements.shown[0].item.proxy, first_proxy);
        judgements.dispose_pools(&mut tree);
    }
}
