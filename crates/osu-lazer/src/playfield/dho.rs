//! The state machine every drawable hit object shares, for the objects that are not hit circles (`DrawableSlider` and the nested
//! `DrawableSliderTail`, `DrawableSliderRepeat`, `DrawableSliderTick`, `DrawableSpinner`). The hit circle keeps its own copy in
//! `argon/circle.rs` (the same code with the circle's pieces written in).
//!
//! lazer: osu.Game/Rulesets/Objects/Drawables/DrawableHitObject.cs DrawableHitObject (UpdateState, HitStateUpdateTime,
//! StateUpdateTime, clearExistingStateTransforms), osu.Game.Rulesets.Osu/Objects/Drawables/DrawableOsuHitObject.cs
//! (dimming, `ApplyRepeatFadeIn`).

use crate::argon::colour::color4_bytes;
use crate::argon::fx::{fade_colour, fade_in_from_zero, fade_out};
use crate::argon::ArmedState;
use osu_core::HitWindows;
use osu_judge::HitResult as JResult;
use osu_ui::{Color4, ColourInfo, Easing, NodeId, Op, Tree};

/// What the state machine reads of a hit object.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    /// `HitObject.StartTime` (`StateUpdateTime`)
    pub start_time: f64,
    /// `HitObject.TimePreempt` (`InitialLifetimeOffset`)
    pub time_preempt: f64,
    /// `HitObject.HitWindows == HitWindows.Empty`
    pub empty_windows: bool,
    /// `Samples.Length`: the longest of the hit object's samples, in ms (`PausableSkinnableSound.Length`)
    pub sample_length: f64,
}

/// The three transform phases and the custom state callback of one object.
pub trait StateHooks {
    /// `UpdateInitialTransforms`, run inside an absolute sequence at `StartTime - InitialLifetimeOffset`.
    fn initial(&mut self, tree: &mut Tree);
    /// `UpdateStartTimeStateTransforms`, run inside an absolute sequence at `StartTime`.
    fn start(&mut self, tree: &mut Tree);
    /// `UpdateHitStateTransforms(state)`, run inside an absolute sequence at `HitStateUpdateTime`.
    fn hit(&mut self, tree: &mut Tree, state: ArmedState);
    /// `State.Value = state` and the hit object info the oracle reports.
    fn commit(&mut self, tree: &mut Tree, state: ArmedState);
    /// `ApplyCustomUpdateState`: the pieces' own `updateStateTransforms`, and the dim re-applied to nested objects.
    fn custom(&mut self, tree: &mut Tree, hit_time: f64, state: ArmedState);
    /// `clearExistingStateTransforms`: `ApplyTransformsAt(MinValue, true)` and `ClearTransformsAfter(MinValue, true)` (the slider
    /// ball overrides both to stop at itself).
    fn clear(&mut self, tree: &mut Tree) {
        let _ = tree;
    }
}

/// lazer: DrawableHitObject.UpdateState (the part after the early return for an unchanged state).
pub fn run_update_state<H: StateHooks>(tree: &mut Tree, root: NodeId, t: &Timing, hit_time: f64, new_state: ArmedState, h: &mut H) {
    set_lifetime_end(tree, root, f64::MAX);
    h.clear(tree);

    let seq = tree.begin_absolute_sequence(root, t.start_time - t.time_preempt, true);
    h.initial(tree);
    tree.end_absolute_sequence(seq);

    let seq = tree.begin_absolute_sequence(root, t.start_time, true);
    h.start(tree);
    tree.end_absolute_sequence(seq);

    let seq = tree.begin_absolute_sequence(root, hit_time, true);
    h.hit(tree, new_state);
    tree.end_absolute_sequence(seq);

    h.commit(tree, new_state);

    if tree.node(root).lifetime_end == f64::MAX && (new_state != ArmedState::Idle || t.empty_windows) {
        // `HitStateUpdateTime + (Samples?.Length ?? 0)`
        // shortcut: only the Argon spinner samples have a length (`argon::samples::samples_length`), the others count as 0.
        let end = tree.latest_transform_end_time(root).max(hit_time + t.sample_length);
        set_lifetime_end(tree, root, end);
    }

    h.custom(tree, hit_time, new_state);
}

pub fn set_lifetime_end(tree: &mut Tree, node: NodeId, end: f64) {
    let s = tree.node(node).lifetime_start;
    tree.set_lifetime(node, s, end);
}

/// lazer: the default `ClearTransformsAfter` / `ApplyTransformsAt` over a whole subtree.
pub fn clear_all(tree: &mut Tree, root: NodeId) {
    tree.apply_transforms_at(root, f64::MIN, true);
    tree.clear_transforms_after(root, f64::MIN, true, None);
}

/// `DrawableOsuHitObject.applyDim`'s `new Color4(195, 195, 195, 255)`.
pub fn dim_colour() -> ColourInfo {
    ColourInfo::from_color4(color4_bytes(195, 195, 195, 255))
}

/// lazer: DrawableOsuHitObject.applyDim: `piece.FadeColour(dim); using (piece.BeginDelayedSequence(InitialLifetimeOffset - MISS_WINDOW))
/// piece.FadeColour(White, 100)`.
pub fn apply_dim(tree: &mut Tree, piece: NodeId, time_preempt: f64) {
    fade_colour(tree, piece, dim_colour(), 0.0, Easing::None);
    let offset = time_preempt - HitWindows::MISS_WINDOW;
    tree.begin_delayed_sequence(piece, offset, true);
    fade_colour(tree, piece, ColourInfo::from_color4(Color4::WHITE), 100.0, Easing::None);
    tree.end_delayed_sequence(piece, offset, true);
}

/// lazer: DrawableHitObject.UpdateInitialTransforms: `this.FadeInFromZero()`.
pub fn base_initial(tree: &mut Tree, root: NodeId) {
    fade_in_from_zero(tree, root, 0.0, Easing::None);
}

/// lazer: DrawableOsuHitObject.ApplyRepeatFadeIn
pub fn apply_repeat_fade_in(tree: &mut Tree, target: NodeId, mut fade_time: f64, snaking_in: bool, repeat_index: i32, span_duration: f64, time_preempt: f64) {
    // When snaking in is enabled, the first end circle needs to be delayed until the snaking completes.
    let delay_fade_in = snaking_in && repeat_index == 0;
    if repeat_index > 0 {
        fade_time = span_duration.min(fade_time);
    }
    fade_out(tree, target, 0.0, Easing::None);
    let delay = if delay_fade_in { time_preempt / 3.0 } else { 0.0 };
    let s = tree.delay(target, delay);
    tree.seq_append_op(s, osu_ui::Op::FadeIn { duration: fade_time, easing: Easing::None });
}

/// Short name of a result, as the oracle's `hit_object.result` writes it.
pub fn result_name(r: Option<JResult>) -> &'static str {
    match r {
        None => "None",
        Some(r) => r.name(),
    }
}

/// lazer: osu.Game/Extensions/DrawableExtensions.cs `Shake(shakeDuration, shakeMagnitude = 8, maximumLength = null)`, as
/// `ShakeContainer.Shake()` calls it: the transforms start at the current time of the container's clock.
pub fn shake(tree: &mut Tree, target: NodeId, shake_duration: f64) {
    const MAGNITUDE: f32 = 8.0;
    let s = tree.apply_op(target, Op::MoveToX { x: MAGNITUDE, duration: shake_duration / 2.0, easing: Easing::OutSine });
    let s = tree.seq_then(s, 0.0);
    let s = tree.seq_append_op(s, Op::MoveToX { x: -MAGNITUDE, duration: shake_duration, easing: Easing::InOutSine });
    let s = tree.seq_then(s, 0.0);
    // the maximum length is not set: the second shake is always played
    let s = tree.seq_append_op(s, Op::MoveToX { x: MAGNITUDE, duration: shake_duration, easing: Easing::InOutSine });
    let s = tree.seq_then(s, 0.0);
    let s = tree.seq_append_op(s, Op::MoveToX { x: -MAGNITUDE, duration: shake_duration, easing: Easing::InOutSine });
    let s = tree.seq_then(s, 0.0);
    tree.seq_append_op(s, Op::MoveToX { x: 0.0, duration: shake_duration / 2.0, easing: Easing::InSine });
}
