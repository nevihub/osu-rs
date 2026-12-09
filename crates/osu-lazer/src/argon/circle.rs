//! The hit circle drawable and its state machine.
//!
//! lazer: osu.Game.Rulesets.Osu/Objects/Drawables/DrawableHitCircle.cs DrawableHitCircle,
//! osu.Game.Rulesets.Osu/Objects/Drawables/DrawableOsuHitObject.cs DrawableOsuHitObject,
//! osu.Game/Rulesets/Objects/Drawables/DrawableHitObject.cs DrawableHitObject (UpdateState, HitStateUpdateTime, ApplyResult,
//! UpdateComboColour), osu.Game/Skinning/SkinnableDrawable.cs, osu.Game.Rulesets.Osu/Skinning/Default/DefaultApproachCircle.cs.
//!
//! Not ported (each stops with `todo!` where it would matter): `Shake` (note lock), the editor's `SuppressHitAnimations`, the
//! pooling of drawables, sample playback (`PlaySamples`), the `IsPresent` override of `DrawableHitObject` (an Idle object counts as
//! present once its lifetime has started; never changes what is drawn), and the proxy of the approach circle (osu-ui has no proxy
//! drawables: the approach circle is drawn inside its circle, where lazer draws it in the `approachCircles` layer above all circles).

use super::colour::color4_bytes;
use super::fx::{fade_colour, fade_in_from_zero, fade_out, fade_to, scale_to};
use super::main_circle_piece::{ArgonMainCirclePiece, ArmedState};
use super::pieces::{add_default_approach_circle, update_circulars, OBJECT_DIMENSIONS};
use super::samples::add_samples;
use super::skin::ArgonSkin;
use super::visibility::ObjectVisibility;
use crate::legacy::circle::{add_approach_circle, CircleKind, LegacyMainCirclePiece};
use crate::triangles::main_circle_piece::MainCirclePiece as TrianglesMainCirclePiece;
use osu_core::{HitObject, HitObjectKind, HitWindows};
use osu_ui::node::HitObjectInfo;
use osu_ui::{v2, Anchor, Axes, Color4, ColourInfo, Easing, Kind, NodeId, Op, Tree};

/// lazer: HitResult, the values of the osu! hit circle.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HitResult {
    None,
    Miss,
    Meh,
    Ok,
    Great,
    /// A slider head with the Classic mod's `NoSliderHeadAccuracy` (lazer: `SliderHeadCircle` judged as a `SliderTick`).
    LargeTickMiss,
    LargeTickHit,
}

impl HitResult {
    pub fn name(self) -> &'static str {
        match self {
            HitResult::None => "None",
            HitResult::Miss => "Miss",
            HitResult::Meh => "Meh",
            HitResult::Ok => "Ok",
            HitResult::Great => "Great",
            HitResult::LargeTickMiss => "LargeTickMiss",
            HitResult::LargeTickHit => "LargeTickHit",
        }
    }

    /// lazer: HitResultExtensions.IsHit
    pub fn is_hit(self) -> bool {
        matches!(self, HitResult::Meh | HitResult::Ok | HitResult::Great | HitResult::LargeTickHit)
    }
}

/// lazer: HitWindows.ResultFor (the osu! windows: Great, Ok, Meh, Miss).
pub fn result_for(windows: &HitWindows, time_offset: f64) -> HitResult {
    let t = time_offset.abs();
    if t <= windows.great {
        HitResult::Great
    } else if t <= windows.ok {
        HitResult::Ok
    } else if t <= windows.meh {
        HitResult::Meh
    } else if t <= windows.miss {
        HitResult::Miss
    } else {
        HitResult::None
    }
}

/// lazer: DrawableOsuHitObject.applyDim's `Color4(195, 195, 195, 255)`
fn dim_colour() -> ColourInfo {
    ColourInfo::from_color4(color4_bytes(195, 195, 195, 255))
}

/// lazer: LegacyColourCompatibility.DisallowZeroAlpha
fn disallow_zero_alpha(c: Color4) -> Color4 {
    if c.a == 0.0 {
        Color4::new(c.r, c.g, c.b, 1.0)
    } else {
        c
    }
}

/// The body of a hit circle: the skin's `MainCirclePiece`.
pub enum CirclePieceKind {
    /// lazer: ArgonMainCirclePiece
    Argon(ArgonMainCirclePiece),
    /// lazer: Skinning/Default/MainCirclePiece (the Triangles skin's)
    Triangles(TrianglesMainCirclePiece),
    /// lazer: Skinning/Legacy/LegacyMainCirclePiece (a file skin's)
    Legacy(LegacyMainCirclePiece),
}

impl CirclePieceKind {
    /// lazer: `indexInCurrentCombo.BindValueChanged(..., true)`
    pub fn set_index_in_combo(&self, tree: &mut Tree, index: i32) {
        match self {
            CirclePieceKind::Argon(p) => p.set_index_in_combo(tree, index),
            CirclePieceKind::Triangles(p) => p.set_index_in_combo(tree, index),
            CirclePieceKind::Legacy(p) => p.set_index_in_combo(tree, index),
        }
    }

    /// The beat-synced part of the piece: a file skin's `LegacyKiaiFlashingDrawable`, the Argon and Triangles pieces' `KiaiFlash`.
    pub fn update_beat(&mut self, tree: &mut Tree, src: &crate::main_menu::beat::BeatSource, time: f64) {
        match self {
            CirclePieceKind::Argon(p) => p.update_beat(tree, src, time),
            CirclePieceKind::Triangles(p) => p.update_beat(tree, src, time),
            CirclePieceKind::Legacy(p) => p.update_beat(tree, src, time),
        }
    }

    /// lazer: the `accentColour.BindValueChanged` of the piece's `LoadComplete`
    pub fn set_accent_colour(&mut self, tree: &mut Tree, colour: Color4) {
        match self {
            CirclePieceKind::Argon(p) => p.set_accent_colour(tree, colour),
            CirclePieceKind::Triangles(p) => p.set_accent_colour(tree, colour),
            CirclePieceKind::Legacy(p) => p.set_accent_colour(tree, colour),
        }
    }

    /// The transforms the piece makes when its first frame has run (`ArgonMainCirclePiece`'s scheduled rebuild; the Triangles piece
    /// makes them in `LoadComplete` and the drawable's `UpdateState` makes them again).
    pub fn rebuild_state_transforms(&mut self, tree: &mut Tree, state_update_time: f64, hit_state_update_time: f64, state: ArmedState) {
        match self {
            CirclePieceKind::Argon(p) => p.rebuild_state_transforms(tree, hit_state_update_time, state),
            CirclePieceKind::Triangles(p) => p.update_state_transforms(tree, state_update_time, hit_state_update_time, state),
            CirclePieceKind::Legacy(p) => p.update_state_transforms(tree, hit_state_update_time, state),
        }
    }

    /// lazer: the piece's `updateStateTransforms` (`ApplyCustomUpdateState`)
    pub fn update_state_transforms(&mut self, tree: &mut Tree, state_update_time: f64, hit_state_update_time: f64, state: ArmedState) {
        match self {
            CirclePieceKind::Argon(p) => p.update_state_transforms(tree, hit_state_update_time, state),
            CirclePieceKind::Triangles(p) => p.update_state_transforms(tree, state_update_time, hit_state_update_time, state),
            CirclePieceKind::Legacy(p) => p.update_state_transforms(tree, hit_state_update_time, state),
        }
    }

    /// The Triangles piece's particles, remembered for the pool the drawable goes back to (`TrianglesPools`).
    pub fn checkpoint(&mut self, tree: &Tree) {
        if let CirclePieceKind::Triangles(p) = self {
            p.checkpoint(tree);
        }
    }

    /// `DrawablePool.Return` of the drawable, as far as the Triangles piece's particles go.
    pub fn release(&mut self, skin: &ArgonSkin) {
        if let (CirclePieceKind::Triangles(p), Some(textures)) = (self, &skin.triangles) {
            p.release(textures);
        }
    }

    /// lazer: ArgonMainCirclePiece.FlashPiece.Update (the Triangles piece has no per-frame work)
    pub fn update_flash(&mut self, tree: &mut Tree) {
        if let CirclePieceKind::Argon(p) = self {
            p.flash.update(tree);
        }
    }
}

/// One `DrawableHitCircle` and the hit object data its state machine reads.
pub struct DrawableHitCircle {
    pub root: NodeId,
    pub scale_container: NodeId,
    pub hit_area: NodeId,
    pub shake_container: NodeId,
    /// `CirclePiece` (a `SkinnableDrawable`)
    pub circle_piece: NodeId,
    /// `ApproachCircle` (a `ProxyableSkinnableDrawable`)
    pub approach_circle: NodeId,
    approach_sprite: NodeId,
    pub samples: NodeId,
    pub piece: CirclePieceKind,
    circulars: Vec<NodeId>,

    start_time: f64,
    time_preempt: f64,
    time_fade_in: f64,
    combo_index: i32,
    index_in_combo: i32,
    windows: Option<HitWindows>,
    hit_animations: bool,
    /// Hidden and Traceable (`ApplyCustomUpdateState` of the mods)
    vis: ObjectVisibility,

    kind: &'static str,
    state: ArmedState,
    result: HitResult,
    /// `JudgementResult.RawTime`
    raw_time: Option<f64>,
}

/// What a `DrawableHitCircle` takes from its hit object: a hit circle itself, or the head circle of a slider
/// (lazer: `DrawableSliderHead`, whose `CirclePieceComponent` is `SliderHeadHitCircle` and whose `UpdatePosition` does nothing).
pub struct CircleInit<'a> {
    /// `HitObject` type name in the oracle's `hit_object` field: `HitCircle` or `SliderHeadCircle`.
    pub kind: &'static str,
    /// The class name the oracle writes: `DrawableHitCircle` or `DrawableSliderHead`.
    pub type_name: &'static str,
    pub start_time: f64,
    pub time_preempt: f64,
    pub time_fade_in: f64,
    pub combo_index: i32,
    /// `IHasComboInformation.ComboIndexWithOffsets` (the beatmap skin's colour index)
    pub combo_index_with_offsets: i32,
    pub index_in_combo: i32,
    pub windows: Option<HitWindows>,
    /// `StackedPosition`; `None` for a slider head (always drawn at 0, 0).
    pub position: Option<osu_core::Vec2>,
    pub scale: f32,
    pub samples: &'a [osu_core::HitSample],
    /// `ArgonMainCirclePiece(withOuterFill)`: true for a hit circle, false for a slider head.
    pub outer_fill: bool,
}

impl DrawableHitCircle {
    /// lazer: `new DrawableHitCircle(hitCircle)`, loaded and applied (`load`, `OnApply`, `LoadComplete`) at the current time of its clock.
    /// `depth` orders it among its siblings (`HitObjectContainer.Compare`).
    pub fn add(tree: &mut Tree, parent: NodeId, obj: &HitObject, skin: &ArgonSkin, depth: f32) -> DrawableHitCircle {
        assert!(matches!(obj.kind, HitObjectKind::Circle), "DrawableHitCircle is for hit circles");
        let init = CircleInit {
            kind: "HitCircle",
            type_name: "DrawableHitCircle",
            start_time: obj.start_time,
            time_preempt: obj.time_preempt,
            time_fade_in: obj.time_fade_in,
            combo_index: obj.combo_index,
            combo_index_with_offsets: obj.combo_index_with_offsets,
            index_in_combo: obj.index_in_combo,
            windows: obj.hit_windows,
            position: Some(obj.stacked_position()),
            scale: obj.scale,
            samples: &obj.samples,
            outer_fill: true,
        };
        Self::add_with(tree, parent, &init, skin, depth)
    }

    /// `add` for any object a hit circle drawable represents.
    pub fn add_with(tree: &mut Tree, parent: NodeId, obj: &CircleInit, skin: &ArgonSkin, depth: f32) -> DrawableHitCircle {
        let centre = |tree: &mut Tree, n: NodeId| {
            tree.set_anchor(n, Anchor::CENTRE);
            tree.set_origin(n, Anchor::CENTRE);
        };

        let root = tree.add_with_depth(parent, Kind::Container, depth);
        tree.set_type_name(root, obj.type_name);
        // lazer: DrawableHitObject.UpdateSubTreeMasking => false
        tree.set_skip_masking(root, true);
        // PoolableDrawableWithLifetime.RemoveCompletedTransforms => false
        tree.set_remove_completed_transforms(root, false);

        // DrawableHitObject.load: `Samples = new PausableSkinnableSound`
        let samples = add_samples(tree, root, obj.samples);
        // DrawableOsuHitObject.load
        tree.set_alpha(root, 0.0);

        // DrawableHitCircle.load
        tree.set_origin(root, Anchor::CENTRE);
        let mut circulars = Vec::new();

        let scale_container = tree.add(root, Kind::Container);
        centre(tree, scale_container);
        let hit_area = tree.add(scale_container, Kind::Container);
        tree.set_type_name(hit_area, "HitReceptor");
        // HitReceptor: Size = OBJECT_DIMENSIONS, Anchor/Origin Centre, CornerRadius = OBJECT_RADIUS, CornerExponent = 2 (not masking: no effect)
        tree.set_size(hit_area, OBJECT_DIMENSIONS);
        centre(tree, hit_area);
        let shake_container = tree.add(scale_container, Kind::Container);
        tree.set_type_name(shake_container, "ShakeContainer");
        let circle_piece = tree.add(shake_container, Kind::Container);
        tree.set_type_name(circle_piece, "SkinnableDrawable");
        centre(tree, circle_piece);
        let mut piece = match &skin.triangles {
            _ if skin.is_legacy() => {
                let legacy = skin.legacy.as_ref().expect("a legacy skin has its pictures");
                let kind = if obj.kind == "SliderHeadCircle" { CircleKind::SliderHead } else { CircleKind::HitCircle };
                CirclePieceKind::Legacy(LegacyMainCirclePiece::add(tree, circle_piece, legacy, kind, skin.hit_animations))
            }
            Some(textures) if skin.is_triangles() => CirclePieceKind::Triangles(TrianglesMainCirclePiece::add(tree, circle_piece, obj.start_time, obj.kind, textures, &mut circulars)),
            _ => CirclePieceKind::Argon(ArgonMainCirclePiece::add(tree, circle_piece, obj.outer_fill, skin.hit_lighting, &mut circulars)),
        };
        tree.set_relative_size_axes(circle_piece, Axes::BOTH);
        let approach_circle = tree.add(shake_container, Kind::Container);
        tree.set_type_name(approach_circle, "ProxyableSkinnableDrawable");
        centre(tree, approach_circle);
        let approach_sprite = match &skin.legacy {
            Some(legacy) if skin.is_legacy() => add_approach_circle(tree, approach_circle, legacy),
            _ => add_default_approach_circle(tree, approach_circle, &skin.approach_circle),
        };
        centre(tree, approach_sprite);
        tree.set_relative_size_axes(approach_circle, Axes::BOTH);
        tree.set_alpha(approach_circle, 0.0);
        tree.set_scale(approach_circle, v2(4.0, 4.0));
        tree.set_relative_size_axes(shake_container, Axes::BOTH);
        tree.set_relative_size_axes(scale_container, Axes::BOTH);

        // Size = HitArea.DrawSize
        tree.set_size(root, OBJECT_DIMENSIONS);

        // PositionBindable / StackHeightBindable -> UpdatePosition; ScaleBindable -> scaleContainer.Scale
        if let Some(p) = obj.position {
            tree.set_position(root, v2(p.x, p.y));
        }
        tree.set_scale(scale_container, v2(obj.scale, obj.scale));

        // DrawableHitObject.OnApply: LifetimeStart = StartTime - InitialLifetimeOffset (the approach circle follows, see `set_lifetime`)
        let lifetime_start = obj.start_time - obj.time_preempt;
        tree.set_lifetime(root, lifetime_start, f64::MAX);
        tree.set_lifetime(approach_circle, lifetime_start, f64::MAX);

        // DrawableHitObject.LoadComplete: UpdateComboColour (a bindable flow that reaches the pieces), then updateStateFromResult
        let accent = skin.accent(obj.combo_index, obj.combo_index_with_offsets);
        tree.set_hit_object(root, Some(HitObjectInfo { kind: obj.kind, start_time: obj.start_time, combo_index: obj.combo_index, index_in_combo: obj.index_in_combo, state: "Idle", result: "None" }));
        piece.set_index_in_combo(tree, obj.index_in_combo);
        piece.set_accent_colour(tree, accent);
        tree.set_colour(approach_sprite, ColourInfo::from_color4(disallow_zero_alpha(accent)));

        let mut c = DrawableHitCircle {
            root,
            scale_container,
            hit_area,
            shake_container,
            circle_piece,
            approach_circle,
            approach_sprite,
            samples,
            piece,
            circulars,
            start_time: obj.start_time,
            time_preempt: obj.time_preempt,
            time_fade_in: obj.time_fade_in,
            combo_index: obj.combo_index,
            index_in_combo: obj.index_in_combo,
            windows: obj.windows,
            hit_animations: skin.hit_animations,
            vis: skin.vis,
            kind: obj.kind,
            state: ArmedState::Idle,
            result: HitResult::None,
            raw_time: None,
        };
        c.update_state(tree, ArmedState::Idle, true);
        // the piece's scheduled `ApplyTransformsAt / ClearTransformsAfter / updateStateTransforms` of its first frame
        let t = c.hit_state_update_time();
        c.piece.rebuild_state_transforms(tree, c.start_time, t, ArmedState::Idle);
        c
    }

    pub fn state(&self) -> ArmedState {
        self.state
    }

    pub fn result(&self) -> HitResult {
        self.result
    }

    pub fn start_time(&self) -> f64 {
        self.start_time
    }

    /// lazer: DrawableHitObject.HitStateUpdateTime = `Result?.TimeAbsolute ?? HitObject.GetEndTime()`
    pub fn hit_state_update_time(&self) -> f64 {
        match self.raw_time {
            // JudgementResult.TimeAbsolute: clamped by the end time plus HitObject.MaximumJudgementOffset
            Some(raw) => raw.min(self.start_time + self.windows.map_or(0.0, |w| w.miss)),
            None => self.start_time,
        }
    }

    /// lazer: DrawableHitCircle.LifetimeEnd (the setter passes the value on to the approach circle).
    fn set_lifetime_end(&self, tree: &mut Tree, end: f64) {
        let s = tree.node(self.root).lifetime_start;
        tree.set_lifetime(self.root, s, end);
        let s = tree.node(self.approach_circle).lifetime_start;
        tree.set_lifetime(self.approach_circle, s, end);
    }

    /// lazer: DrawableHitObject.UpdateState
    fn update_state(&mut self, tree: &mut Tree, new_state: ArmedState, force: bool) {
        if self.state == new_state && !force {
            return;
        }
        self.set_lifetime_end(tree, f64::MAX);

        // clearExistingStateTransforms: the base calls, which bypass the DHO's own empty overrides
        tree.apply_transforms_at(self.root, f64::MIN, true);
        tree.clear_transforms_after(self.root, f64::MIN, true, None);

        let initial_transforms_time = self.start_time - self.time_preempt;
        let seq = tree.begin_absolute_sequence(self.root, initial_transforms_time, true);
        self.update_initial_transforms(tree);
        tree.end_absolute_sequence(seq);

        // StateUpdateTime = HitObject.StartTime
        let seq = tree.begin_absolute_sequence(self.root, self.start_time, true);
        self.update_start_time_state_transforms(tree);
        tree.end_absolute_sequence(seq);

        let hit_time = self.hit_state_update_time();
        let seq = tree.begin_absolute_sequence(self.root, hit_time, true);
        self.update_hit_state_transforms(tree, new_state);
        tree.end_absolute_sequence(seq);

        self.state = new_state;
        // DrawableHitObject.IsPresent: an Idle object counts as present once its lifetime has begun, even at alpha 0 (Hidden fades it out
        // before its time). shortcut: written only when Hidden or Traceable is on (it never changes what is drawn).
        if self.vis.mods.active() {
            tree.set_always_present(self.root, new_state == ArmedState::Idle);
        }
        self.write_hit_object_info(tree);

        if tree.node(self.root).lifetime_end == f64::MAX && (new_state != ArmedState::Idle || self.windows.is_none()) {
            // `HitStateUpdateTime + (Samples?.Length ?? 0)`: the samples have no length here.
            // shortcut: sample length 0 (no audio); never reached for a hit circle (UpdateHitStateTransforms always Expire()s).
            let end = tree.latest_transform_end_time(self.root).max(hit_time);
            self.set_lifetime_end(tree, end);
        }

        // ApplyCustomUpdateState: the piece's `updateStateTransforms`
        self.piece.update_state_transforms(tree, self.start_time, hit_time, new_state);
        // the mods' `ApplyCustomUpdateState`, subscribed after the piece's
        self.vis.apply_circle(tree, self.root, self.circle_piece, self.approach_circle, self.start_time, self.time_preempt, self.time_fade_in);
        // the Classic mod's callback, subscribed after the visibility mods'
        if let Some(w) = self.windows {
            self.vis.apply_classic_early_fade(tree, self.root, new_state == ArmedState::Hit, self.start_time, w.ok, w.meh);
        }
    }

    fn write_hit_object_info(&self, tree: &mut Tree) {
        tree.set_hit_object(
            self.root,
            Some(HitObjectInfo {
                kind: self.kind,
                start_time: self.start_time,
                combo_index: self.combo_index,
                index_in_combo: self.index_in_combo,
                state: self.state.name(),
                result: self.result.name(),
            }),
        );
    }

    /// lazer: DrawableHitObject.UpdateInitialTransforms + DrawableOsuHitObject.UpdateInitialTransforms + DrawableHitCircle's.
    fn update_initial_transforms(&self, tree: &mut Tree) {
        // DrawableHitObject: this.FadeInFromZero()
        fade_in_from_zero(tree, self.root, 0.0, Easing::None);

        // DrawableOsuHitObject: DimmablePieces => { CirclePiece }; applyDim(piece)
        fade_colour(tree, self.circle_piece, dim_colour(), 0.0, Easing::None);
        // BeginDelayedSequence(InitialLifetimeOffset - OsuHitWindows.MISS_WINDOW)
        let offset = self.time_preempt - HitWindows::MISS_WINDOW;
        tree.begin_delayed_sequence(self.circle_piece, offset, true);
        fade_colour(tree, self.circle_piece, ColourInfo::from_color4(Color4::WHITE), 100.0, Easing::None);
        tree.end_delayed_sequence(self.circle_piece, offset, true);

        // DrawableHitCircle
        fade_in_from_zero(tree, self.circle_piece, self.time_fade_in, Easing::None);
        fade_to(tree, self.approach_circle, 0.9, (self.time_fade_in * 2.0).min(self.time_preempt), Easing::None);
        scale_to(tree, self.approach_circle, v2(1.0, 1.0), self.time_preempt, Easing::None);
        tree.expire(self.approach_circle, true);
    }

    /// lazer: DrawableHitCircle.UpdateStartTimeStateTransforms
    fn update_start_time_state_transforms(&self, tree: &mut Tree) {
        // always fade out at the circle's start time (to match user expectations).
        fade_out(tree, self.approach_circle, 50.0, Easing::None);
    }

    /// lazer: DrawableHitCircle.UpdateHitStateTransforms
    fn update_hit_state_transforms(&self, tree: &mut Tree, state: ArmedState) {
        // todo: temporary / arbitrary, used for lifetime optimisation.
        let s = tree.delay(self.root, 800.0);
        tree.seq_append_op(s, Op::FadeOut { duration: 0.0, easing: Easing::None });

        match state {
            ArmedState::Hit => {
                fade_out(tree, self.approach_circle, 0.0, Easing::None);
                if !self.hit_animations {
                    fade_out(tree, self.root, 60.0, Easing::Out);
                }
            }
            ArmedState::Idle => {
                // HitArea.Reset(): clears the hit action and the closest press position (not drawn)
            }
            ArmedState::Miss => {
                fade_out(tree, self.root, 100.0, Easing::None);
            }
        }

        // Expire(): LifetimeEnd = LatestTransformEndTime
        let end = tree.latest_transform_end_time(self.root);
        self.set_lifetime_end(tree, end);
    }

    /// lazer: DrawableHitObject.ApplyResult: the result is applied at `time` (`Time.Current`) and the state follows it.
    pub fn apply_result(&mut self, tree: &mut Tree, result: HitResult, time: f64) {
        assert!(self.result == HitResult::None, "Cannot apply result on a hitobject that already has a result.");
        assert!(result != HitResult::None, "applied a JudgementResult but did not update Type");
        self.result = result;
        self.raw_time = Some(time);
        let s = if result.is_hit() { ArmedState::Hit } else { ArmedState::Miss };
        self.update_state(tree, s, false);
    }

    /// lazer: DrawableHitCircle.CheckForResult, the user-triggered path without the hit policy: judges a press at `time`.
    /// Returns the result applied (`None` when the press is outside every window).
    pub fn hit(&mut self, tree: &mut Tree, time: f64) -> HitResult {
        if self.result != HitResult::None {
            return HitResult::None;
        }
        let windows = self.windows.expect("a hit circle has hit windows");
        let r = result_for(&windows, time - self.start_time);
        if r != HitResult::None {
            self.apply_result(tree, r, time);
        }
        r
    }

    /// lazer: DrawableHitObject.UpdateResult(false) -> DrawableHitCircle.CheckForResult(false, timeOffset): a circle that can no
    /// longer be hit is missed.
    pub fn check_for_result(&mut self, tree: &mut Tree, time: f64) {
        if self.result != HitResult::None {
            return;
        }
        let windows = self.windows.expect("a hit circle has hit windows");
        // HitWindows.CanBeHit(timeOffset) => timeOffset <= WindowFor(lowest successful result = Meh)
        if time - self.start_time > windows.meh {
            self.apply_result(tree, HitResult::Miss, time);
        }
    }

    /// lazer: DrawableHitCircle.Shake (note lock).
    pub fn shake(&mut self, tree: &mut Tree) {
        // `shakeContainer = new ShakeContainer { ShakeDuration = 30, ... }`
        crate::playfield::dho::shake(tree, self.shake_container, 30.0);
    }

    /// lazer: ArgonMainCirclePiece.FlashPiece.Update (after the frame's transforms).
    pub fn update_flash(&mut self, tree: &mut Tree) {
        self.piece.update_flash(tree);
    }

    /// framework: CircularContainer.GenerateDrawNodeSubtree (`CornerRadius = min(DrawSize) / 2`), for every circular piece.
    pub fn update_circulars(&mut self, tree: &mut Tree) {
        update_circulars(tree, &self.circulars);
    }

    #[allow(dead_code)]
    fn approach_sprite(&self) -> NodeId {
        self.approach_sprite
    }
}
