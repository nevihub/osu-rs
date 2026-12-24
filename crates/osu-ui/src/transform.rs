//! Transforms and transform sequences.
//!
//! framework: osu.Framework/Graphics/Transforms/{Transform, TargetGroupingTransformTracker, TransformSequence}.cs,
//! osu.Framework/Graphics/{TransformableExtensions, TransformSequenceExtensions}.cs, Transformable.cs
//!
//! A `Transform` changes one member (`Alpha`, `Position`, ...) between two times. A node keeps its transforms in
//! trackers, one per target grouping (`Width`/`Height` share `Size`, `X`/`Y` share `Position`), exactly as
//! `TargetGroupingTransformTracker` does, including rewinding when the clock goes back and
//! `RemoveCompletedTransforms = false`. A `TransformSequence` is a handle (`SeqId`) that is valid until the next
//! `Tree::update`: chain calls on it in the same frame.

use crate::colour::{lerp_color4, lerp_colour_info, Color4, ColourInfo};
use crate::easing::Easing;
use crate::math::{almost_equals_f64, v2, Axes, MarginPadding, Vec2};
use crate::node::{EdgeEffect, NodeId};
use crate::tree::Tree;

/// A transformable member of a drawable (the C# `TargetMember` names).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Member {
    Alpha,
    Colour,
    Rotation,
    Scale,
    Shear,
    Size,
    Width,
    Height,
    Position,
    X,
    Y,
    Margin,
    Padding,
    RelativeChildSize,
    RelativeChildOffset,
    Spacing,
    /// `CompositeDrawable.BorderColour` (`TransformTo(nameof(BorderColour), ...)`).
    BorderColour,
    /// `CompositeDrawable.EdgeEffect` (`TweenEdgeEffectTo` / `FadeEdgeEffectTo`: `TransformTo(nameof(EdgeEffect), ...)`).
    EdgeEffect,
    /// `CompositeDrawable.BorderThickness` (`TransformTo(nameof(BorderThickness), ...)`; the public setter is on `Container<T>`).
    BorderThickness,
    /// `CompositeDrawable.baseSize`, the private member the `AutoSizeTransform` of `AutoSizeDuration > 0` writes: the raw width and height,
    /// a grouping of its own (not `Size`).
    BaseSize,
}

const MEMBER_COUNT: usize = 20;

impl Member {
    fn index(self) -> usize {
        self as usize
    }
    fn bit(self) -> u32 {
        1 << self.index()
    }
    /// `TargetGrouping`: `Width`/`Height` group under `Size`, `X`/`Y` under `Position`.
    pub fn grouping(self) -> Member {
        match self {
            Member::Width | Member::Height => Member::Size,
            Member::X | Member::Y => Member::Position,
            other => other,
        }
    }
}

/// The value of a transformed member.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Value {
    F32(f32),
    V2(Vec2),
    Colour(ColourInfo),
    Margin(MarginPadding),
    EdgeEffect(EdgeEffect),
}

impl Value {
    fn is_finite(&self) -> bool {
        match self {
            Value::F32(v) => v.is_finite(),
            Value::V2(v) => v.is_finite(),
            Value::Colour(_) => true,
            Value::Margin(m) => m.is_finite(),
            Value::EdgeEffect(e) => e.radius.is_finite() && e.roundness.is_finite() && e.offset.is_finite(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SeqId(pub u32);

/// What a tracker asks the tree to do after its pass.
#[derive(Clone, Copy, Debug)]
pub enum SeqEvent {
    Completed(SeqId),
    Aborted(SeqId),
}

#[derive(Clone)]
pub struct Transform {
    pub uid: u64,
    /// `TransformID`: orders transforms that start at the same time.
    pub id: u64,
    pub member: Member,
    pub start_time: f64,
    pub end_time: f64,
    pub start: Value,
    pub end: Value,
    pub easing: Easing,
    /// `MoveToOffset`: the end value is the position at start plus this.
    pub offset: Option<Vec2>,
    pub applied: bool,
    pub applied_to_end: bool,
    pub has_start_value: bool,
    pub rewindable: bool,
    /// A `FlowContainer.FlowTransform` (a child moving to its layout position over `LayoutDuration`).
    pub flow: bool,
    pub loop_count: i32,
    pub loop_delay: f64,
    pub completion: Option<SeqId>,
    pub abort: Option<SeqId>,
}

impl Transform {
    pub fn is_looping(&self) -> bool {
        self.loop_count == -1 || self.loop_count > 0
    }

    /// framework: TransformCustom.valueAt
    fn value_at(&self, time: f64) -> Value {
        if time < self.start_time {
            return self.start;
        }
        if time >= self.end_time {
            return self.end;
        }
        let (st, et) = (self.start_time, self.end_time);
        let e = self.easing;
        let ease = move |x: f64| e.apply(x);
        match (self.start, self.end) {
            (Value::F32(a), Value::F32(b)) => Value::F32(lerp_f32(time, a, b, st, et, ease)),
            (Value::V2(a), Value::V2(b)) => Value::V2(lerp_vec2(time, a, b, st, et, ease)),
            (Value::Colour(a), Value::Colour(b)) => Value::Colour(lerp_colour_info(time, a, b, st, et, ease)),
            (Value::Margin(a), Value::Margin(b)) => Value::Margin(MarginPadding {
                left: lerp_f32(time, a.left, b.left, st, et, ease),
                top: lerp_f32(time, a.top, b.top, st, et, ease),
                right: lerp_f32(time, a.right, b.right, st, et, ease),
                bottom: lerp_f32(time, a.bottom, b.bottom, st, et, ease),
            }),
            // framework: Interpolation GenericInterpolation.ValueAt(EdgeEffectParameters): Type and Hollow stay the start's
            (Value::EdgeEffect(a), Value::EdgeEffect(b)) => Value::EdgeEffect(EdgeEffect {
                kind: a.kind,
                hollow: a.hollow,
                colour: lerp_color4(time, a.colour, b.colour, st, et, ease),
                offset: lerp_vec2(time, a.offset, b.offset, st, et, ease),
                radius: lerp_f32(time, a.radius, b.radius, st, et, ease),
                roundness: lerp_f32(time, a.roundness, b.roundness, st, et, ease),
            }),
            _ => unreachable!("transform start and end value types differ"),
        }
    }

    fn apply(&mut self, tree: &mut Tree, node: NodeId, time: f64) {
        let v = self.value_at(time);
        tree.write_member(node, self.member, v);
        self.applied = true;
    }

    fn read_into_start_value(&mut self, tree: &Tree, node: NodeId) {
        self.start = tree.read_member(node, self.member);
        if let (Some(off), Value::V2(p)) = (self.offset, self.start) {
            self.end = Value::V2(p + off);
        }
    }
}

/// framework: Interpolation GenericInterpolation.ValueAt(double) then `(float)`
fn lerp_f64(time: f64, v1: f64, v2: f64, start: f64, end: f64, ease: impl Fn(f64) -> f64) -> f64 {
    if v1 == v2 {
        return v1;
    }
    let current = time - start;
    let duration = end - start;
    if current == 0.0 {
        return v1;
    }
    if duration == 0.0 {
        return v2;
    }
    let t = ease(current / duration);
    v1 + t * (v2 - v1)
}

fn lerp_f32(time: f64, v1: f32, v2: f32, start: f64, end: f64, ease: impl Fn(f64) -> f64) -> f32 {
    lerp_f64(time, v1 as f64, v2 as f64, start, end, ease) as f32
}

/// framework: Interpolation GenericInterpolation.ValueAt(Vector2): float arithmetic.
fn lerp_vec2(time: f64, v1: Vec2, v2: Vec2, start: f64, end: f64, ease: impl Fn(f64) -> f64) -> Vec2 {
    let current = (time - start) as f32;
    let duration = (end - start) as f32;
    if duration == 0.0 || current == 0.0 {
        return v1;
    }
    let t = ease((current / duration) as f64) as f32;
    v1 + t * (v2 - v1)
}

/// framework: TargetGroupingTransformTracker
pub struct Tracker {
    pub group: Member,
    pub transforms: Vec<Transform>,
    current_id: u64,
    target_members: u32,
    last_applied: [usize; MEMBER_COUNT],
    applied_to_end_reverts: u32,
}

impl Tracker {
    pub(crate) fn new(group: Member) -> Tracker {
        Tracker { group, transforms: Vec::new(), current_id: 0, target_members: 0, last_applied: [0; MEMBER_COUNT], applied_to_end_reverts: 0 }
    }

    pub fn has_member(&self, m: Member) -> bool {
        self.target_members & m.bit() != 0
    }

    fn get_last_applied_index(&self, member: Option<Member>) -> usize {
        match member {
            None => {
                // the minimum over the targeted members only: same result as scanning all
                // MEMBER_COUNT slots, but a tracker targets one or two members, not twenty
                let mut min = usize::MAX;
                let mut bits = self.target_members;
                while bits != 0 {
                    let m = bits.trailing_zeros() as usize;
                    bits &= bits - 1;
                    if self.last_applied[m] < min {
                        min = self.last_applied[m];
                    }
                }
                min
            }
            Some(m) => self.last_applied[m.index()],
        }
    }

    fn set_last_applied_index(&mut self, member: Member, index: usize) {
        self.last_applied[member.index()] = index;
    }

    fn reset_last_applied(&mut self) {
        self.last_applied = [0; MEMBER_COUNT];
    }

    /// framework: TargetGroupingTransformTracker.UpdateTransforms
    pub(crate) fn update_transforms(&mut self, tree: &mut Tree, node: NodeId, time: f64, rewinding: bool, remove_completed: bool, events: &mut Vec<SeqEvent>) {
        if rewinding && !remove_completed {
            self.reset_last_applied();
            self.applied_to_end_reverts = 0;
            // Under the case that completed transforms are not removed, reversing the clock is permitted. Look back through all
            // transforms and apply the start values of the ones applied before but now in the future.
            for i in (0..self.transforms.len()).rev() {
                let (applied, rewindable, start_time, member) = {
                    let t = &self.transforms[i];
                    (t.applied, t.rewindable, t.start_time, t.member)
                };
                if !applied || !rewindable {
                    continue;
                }
                if time >= start_time {
                    // in the middle of this transform: only the last one of each member is marked as not completely applied
                    if self.applied_to_end_reverts & member.bit() == 0 {
                        self.transforms[i].applied_to_end = false;
                        self.applied_to_end_reverts |= member.bit();
                    }
                } else {
                    // before the start: apply the value at the current time and mark as not yet applied
                    let t = &mut self.transforms[i];
                    t.apply(tree, node, time);
                    t.applied = false;
                    t.applied_to_end = false;
                }
            }
        }

        if self.transforms.is_empty() {
            return;
        }

        let mut i: isize = self.get_last_applied_index(None) as isize;
        while (i as usize) < self.transforms.len() && i >= 0 {
            let iu = i as usize;
            let t_can_rewind = !remove_completed && self.transforms[iu].rewindable;
            let mut flush = false;

            if time < self.transforms[iu].start_time {
                break;
            }

            if !self.transforms[iu].applied {
                // First time this transform is updated: finish and remove other still active transforms of the same member.
                let member = self.transforms[iu].member;
                let mut j = self.get_last_applied_index(Some(member));
                while j < i as usize {
                    if self.transforms[j].member != member {
                        j += 1;
                        continue;
                    }
                    if !self.transforms[j].applied_to_end {
                        // we may have applied the existing transforms too far into the future: re-apply with the new start as basis
                        let st = self.transforms[i as usize].start_time;
                        self.transforms[j].apply(tree, node, st);
                    }
                    if !t_can_rewind {
                        let u = self.transforms.remove(j);
                        flush = true;
                        i -= 1;
                        if let Some(s) = u.abort {
                            events.push(SeqEvent::Aborted(s));
                        }
                        // RemoveAt(j--) then ++j: j stays
                    } else {
                        self.transforms[j].applied_to_end = true;
                        j += 1;
                    }
                }
            }

            let iu = i as usize;
            if !self.transforms[iu].has_start_value {
                let mut t = std::mem::replace(&mut self.transforms[iu], placeholder());
                t.read_into_start_value(tree, node);
                t.has_start_value = true;
                self.transforms[iu] = t;
            }

            if !self.transforms[iu].applied_to_end {
                self.transforms[iu].apply(tree, node, time);
                let end_time = self.transforms[iu].end_time;
                self.transforms[iu].applied_to_end = time >= end_time;

                if self.transforms[iu].applied_to_end {
                    // `t` is the transform from here on; a removed one is held by value
                    let mut removed: Option<Transform> = None;
                    if !t_can_rewind {
                        removed = Some(self.transforms.remove(iu));
                        flush = true;
                        i -= 1;
                    }
                    let tref: &mut Transform = match removed.as_mut() {
                        Some(r) => r,
                        None => &mut self.transforms[iu],
                    };
                    if tref.loop_count > 0 {
                        tref.loop_count -= 1;
                    }
                    if tref.is_looping() {
                        let old_loop_count = tref.loop_count;
                        let mut looped: Transform = if t_can_rewind {
                            tref.loop_count = 0;
                            let mut c = tref.clone();
                            c.uid = tree.next_transform_uid();
                            c
                        } else {
                            removed.take().expect("removed transform")
                        };
                        looped.applied_to_end = false;
                        looped.applied = false;
                        looped.has_start_value = false;
                        if t_can_rewind {
                            looped.loop_count = old_loop_count;
                        }
                        looped.start_time += looped.loop_delay;
                        looped.end_time += looped.loop_delay;
                        // this could be added back at a lower index than where we are currently iterating, but running the same transform twice is no problem
                        let pos = self.transforms.partition_point(|x| (x.start_time, x.id) < (looped.start_time, looped.id));
                        self.transforms.insert(pos, looped);
                        flush = true;
                    } else if let Some(s) = tref.completion {
                        events.push(SeqEvent::Completed(s));
                    }
                }
            }

            if flush {
                self.reset_last_applied();
            } else {
                // `t` at index i
                let iu = i as usize;
                if iu < self.transforms.len() && self.transforms[iu].applied_to_end {
                    let m = self.transforms[iu].member;
                    self.set_last_applied_index(m, iu + 1);
                }
            }
            i += 1;
        }
    }

    /// framework: TargetGroupingTransformTracker.AddTransform
    pub(crate) fn add_transform(&mut self, mut transform: Transform, custom_id: Option<u64>, events: &mut Vec<SeqEvent>) {
        self.target_members |= transform.member.bit();
        transform.id = match custom_id {
            Some(id) => id,
            None => {
                self.current_id += 1;
                self.current_id
            }
        };
        let member = transform.member;
        let insertion = self.transforms.partition_point(|x| (x.start_time, x.id) < (transform.start_time, transform.id));
        self.transforms.insert(insertion, transform);
        self.reset_last_applied();
        // Remove all existing following transforms touching the same property as this one.
        let mut i = insertion + 1;
        while i < self.transforms.len() {
            if self.transforms[i].member == member {
                let t = self.transforms.remove(i);
                if let Some(s) = t.abort {
                    events.push(SeqEvent::Aborted(s));
                }
            } else {
                i += 1;
            }
        }
    }

    pub(crate) fn clear_transforms_after(&mut self, time: f64, member: Option<Member>, events: &mut Vec<SeqEvent>) {
        self.reset_last_applied();
        let mut i = 0;
        while i < self.transforms.len() {
            let t = &self.transforms[i];
            if t.start_time >= time && member.is_none_or(|m| t.member == m) {
                let t = self.transforms.remove(i);
                if let Some(s) = t.abort {
                    events.push(SeqEvent::Aborted(s));
                }
            } else {
                i += 1;
            }
        }
    }
}

fn placeholder() -> Transform {
    Transform {
        uid: 0,
        id: 0,
        member: Member::Alpha,
        start_time: 0.0,
        end_time: 0.0,
        start: Value::F32(0.0),
        end: Value::F32(0.0),
        easing: Easing::None,
        offset: None,
        applied: false,
        applied_to_end: false,
        has_start_value: false,
        rewindable: true,
        flow: false,
        loop_count: 0,
        loop_delay: 0.0,
        completion: None,
        abort: None,
    }
}

/// What a sequence remembers of a transform it holds (the transform itself may have completed and gone).
#[derive(Clone)]
pub(crate) struct TfRec {
    uid: u64,
    end_time: f64,
    looping: bool,
    /// A copy of an instant transform (start time == end time). The framework's sequence holds the `Transform` object itself, so an
    /// instant one that was applied and removed from its tracker when added (`RemoveCompletedTransforms`) is still re-added by
    /// `Loop` (`Spin` is `RotateTo(0).RotateTo(360, d).Loop()`). Longer transforms are not kept: their loss needs the sequence to be
    /// looped after they ended, which a `Loop` right after building never does.
    kept: Option<Transform>,
}

pub type SeqCallback = Box<dyn FnOnce(&mut Tree, NodeId)>;

/// framework: TransformSequence<T>
pub struct Seq {
    pub origin: NodeId,
    pub(crate) transforms: Vec<TfRec>,
    has_completed: bool,
    pub start_time: f64,
    pub current_time: f64,
    last: Option<u64>,
    last_end_time: f64,
    on_complete: Option<SeqCallback>,
    on_abort: Option<SeqCallback>,
}

impl Seq {
    fn end_time(&self) -> f64 {
        self.current_time.max(self.last_end_time)
    }
    fn has_end(&self) -> bool {
        self.last_end_time != f64::INFINITY
    }
}

/// An operation of `TransformableExtensions` / `TransformSequenceExtensions`, as data.
#[derive(Clone, Copy, Debug)]
pub enum Op {
    FadeTo { alpha: f32, duration: f64, easing: Easing },
    FadeIn { duration: f64, easing: Easing },
    FadeOut { duration: f64, easing: Easing },
    FadeInFromZero { duration: f64, easing: Easing },
    FadeOutFromOne { duration: f64, easing: Easing },
    FadeColour { colour: ColourInfo, duration: f64, easing: Easing },
    FlashColour { colour: ColourInfo, duration: f64, easing: Easing },
    RotateTo { rotation: f32, duration: f64, easing: Easing },
    ScaleTo { scale: Vec2, duration: f64, easing: Easing },
    ResizeTo { size: Vec2, duration: f64, easing: Easing },
    ResizeWidthTo { width: f32, duration: f64, easing: Easing },
    ResizeHeightTo { height: f32, duration: f64, easing: Easing },
    MoveTo { position: Vec2, duration: f64, easing: Easing },
    MoveToX { x: f32, duration: f64, easing: Easing },
    MoveToY { y: f32, duration: f64, easing: Easing },
    MoveToOffset { offset: Vec2, duration: f64, easing: Easing },
    // ShearTo, PaddingTo, MarginTo and SpacingTo: the framework spells them TransformTo(nameof(Shear)) and so on (SpacingTo is
    // TransformSpacingTo). PROVEN by the `transforms-members` fixture (oracle output in reference/golden/ui-framework).
    ShearTo { shear: Vec2, duration: f64, easing: Easing },
    PaddingTo { padding: MarginPadding, duration: f64, easing: Easing },
    MarginTo { margin: MarginPadding, duration: f64, easing: Easing },
    SpacingTo { spacing: Vec2, duration: f64, easing: Easing },
    /// `TransformTo(nameof(BorderThickness), value, duration, easing)` on a `Container`.
    BorderThicknessTo { thickness: f32, duration: f64, easing: Easing },
    /// `FadeEdgeEffectTo(float)`: the colour's alpha, the other parameters as they are when the call is made.
    FadeEdgeEffectTo { alpha: f32, duration: f64, easing: Easing },
    /// `FadeEdgeEffectTo(Color4)`
    FadeEdgeEffectColourTo { colour: Color4, duration: f64, easing: Easing },
    /// `TweenEdgeEffectTo`
    TweenEdgeEffectTo { effect: EdgeEffect, duration: f64, easing: Easing },
    Expire { calculate_lifetime_start: bool },
}

impl Tree {
    pub(crate) fn next_transform_uid(&mut self) -> u64 {
        self.next_uid += 1;
        self.next_uid
    }

    /// `Transformable.TransformStartTime`: the clock's time plus the pending `TransformDelay`.
    pub fn transform_start_time(&self, node: NodeId) -> f64 {
        self.time_of(node) + self.nodes[node.0 as usize].transform_delay
    }

    // ---- Transformable.AddTransform and friends ----

    fn tracker_index(&mut self, node: NodeId, group: Member) -> usize {
        let n = &mut self.nodes[node.0 as usize];
        if let Some(i) = n.trackers.iter().position(|t| t.group == group) {
            return i;
        }
        n.trackers.push(Tracker::new(group));
        n.trackers.len() - 1
    }

    /// framework: Transformable.AddTransform
    pub(crate) fn add_transform(&mut self, node: NodeId, transform: Transform, custom_id: Option<u64>) {
        let (start, end, group) = (transform.start_time, transform.end_time, transform.member.grouping());
        let ti = self.tracker_index(node, group);
        let mut events = std::mem::take(&mut self.events);
        self.nodes[node.0 as usize].trackers[ti].add_transform(transform, custom_id, &mut events);
        // If our newly added transform could have an immediate effect, make this effect happen immediately.
        let now = self.time_of(node);
        if start < now || end <= now {
            let force = !self.nodes[node.0 as usize].remove_completed_transforms && start <= now;
            self.update_transforms_at(node, now, force, &mut events);
        }
        self.process_events(&mut events);
        self.events = events;
        self.sync_busy(node);
    }

    /// framework: Transformable.updateTransforms
    pub(crate) fn update_transforms_at(&mut self, node: NodeId, time: f64, force_rewind: bool, events: &mut Vec<SeqEvent>) {
        if self.nodes[node.0 as usize].trackers.is_empty() {
            return;
        }
        let rewinding = self.nodes[node.0 as usize].last_update_transforms_time > time || force_rewind;
        self.nodes[node.0 as usize].last_update_transforms_time = time;
        let remove_completed = self.nodes[node.0 as usize].remove_completed_transforms;
        let mut trackers = std::mem::take(&mut self.nodes[node.0 as usize].trackers);
        for t in trackers.iter_mut() {
            t.update_transforms(self, node, time, rewinding, remove_completed, events);
        }
        let added = std::mem::take(&mut self.nodes[node.0 as usize].trackers);
        self.nodes[node.0 as usize].trackers = trackers;
        self.nodes[node.0 as usize].trackers.extend(added);
    }

    /// framework: TargetGroupingTransformTracker.invokePendingRemovalActions (a queue: first in, first out)
    pub(crate) fn process_events(&mut self, events: &mut Vec<SeqEvent>) {
        let mut i = 0;
        while i < events.len() {
            match events[i] {
                SeqEvent::Completed(s) => self.seq_transform_completed(s),
                SeqEvent::Aborted(s) => self.seq_transform_aborted(s),
            }
            i += 1;
        }
        events.clear();
    }

    /// framework: Transformable.ClearTransforms
    pub fn clear_transforms(&mut self, node: NodeId, member: Option<Member>) {
        let mut events = std::mem::take(&mut self.events);
        for t in self.nodes[node.0 as usize].trackers.iter_mut() {
            if member.is_none_or(|m| t.has_member(m)) {
                t.clear_transforms_after(f64::NEG_INFINITY, member, &mut events);
            }
        }
        self.process_events(&mut events);
        self.events = events;
        self.sync_busy(node);
        self.auto_size_after_clear(node);
    }

    /// framework: CompositeDrawable.ClearTransformsAfter: `if (AutoSizeAxes != Axes.None && AutoSizeDuration > 0) childrenSizeDependencies.Invalidate()`
    fn auto_size_after_clear(&mut self, node: NodeId) {
        let n = &self.nodes[node.0 as usize];
        if n.kind.is_composite() && n.auto_size_axes != Axes::NONE && n.auto_size_duration > 0.0 {
            self.mark_autosize(node);
        }
    }

    /// framework: Transformable.FinishTransforms
    pub fn finish_transforms(&mut self, node: NodeId, member: Option<Member>) {
        for ti in 0..self.nodes[node.0 as usize].trackers.len() {
            if member.is_some_and(|m| !self.nodes[node.0 as usize].trackers[ti].has_member(m)) {
                continue;
            }
            // the tree's scratch, kept grown to the longest flush: a fresh Vec here allocated on every call
            let mut flush = std::mem::take(&mut self.transform_scratch);
            {
                let tr = &mut self.nodes[node.0 as usize].trackers[ti];
                let mut i = 0;
                while i < tr.transforms.len() {
                    let t = &tr.transforms[i];
                    if !t.is_looping() && member.is_none_or(|m| t.member == m) {
                        flush.push(tr.transforms.remove(i));
                    } else {
                        i += 1;
                    }
                }
                tr.reset_last_applied();
            }
            for mut t in flush.drain(..) {
                if !t.has_start_value {
                    t.read_into_start_value(self, node);
                    t.has_start_value = true;
                }
                let end = t.end_time;
                t.apply(self, node, end);
                if let Some(s) = t.completion {
                    self.seq_transform_completed(s);
                }
            }
            self.transform_scratch = flush;
        }
        self.sync_busy(node);
    }

    /// framework: Transformable.RemoveTransform
    fn remove_transform_uid(&mut self, node: NodeId, uid: u64) -> Option<Transform> {
        let mut found = None;
        for tr in self.nodes[node.0 as usize].trackers.iter_mut() {
            if let Some(p) = tr.transforms.iter().position(|t| t.uid == uid) {
                let t = tr.transforms.remove(p);
                tr.reset_last_applied();
                found = Some(t);
                break;
            }
        }
        if found.is_some() {
            self.sync_busy(node);
        }
        found
    }

    fn modify_transform(&mut self, node: NodeId, uid: u64, f: impl FnOnce(&mut Transform)) {
        for tr in self.nodes[node.0 as usize].trackers.iter_mut() {
            if let Some(t) = tr.transforms.iter_mut().find(|t| t.uid == uid) {
                f(t);
                return;
            }
        }
    }

    fn read_transform<R>(&self, node: NodeId, uid: u64, f: impl FnOnce(&Transform) -> R) -> Option<R> {
        for tr in self.nodes[node.0 as usize].trackers.iter() {
            if let Some(t) = tr.transforms.iter().find(|t| t.uid == uid) {
                return Some(f(t));
            }
        }
        None
    }

    /// framework: Transformable.LatestTransformEndTime
    pub fn latest_transform_end_time(&self, node: NodeId) -> f64 {
        let mut max = self.transform_start_time(node);
        for tr in &self.nodes[node.0 as usize].trackers {
            for t in &tr.transforms {
                if t.end_time > max {
                    max = t.end_time + 1.0;
                }
            }
        }
        max
    }

    // ---- sequences ----

    fn new_seq(&mut self, origin: NodeId) -> SeqId {
        let start = self.transform_start_time(origin);
        let seq = Seq { origin, transforms: self.seq_vec_pool.pop().unwrap_or_default(), has_completed: true, start_time: start, current_time: start, last: None, last_end_time: start, on_complete: None, on_abort: None };
        self.seq_created += 1;
        if let Some(i) = self.free_seqs.pop() {
            self.seqs[i as usize] = Some(seq);
            SeqId(i)
        } else {
            self.seqs.push(Some(seq));
            SeqId(self.seqs.len() as u32 - 1)
        }
    }

    fn seq(&mut self, s: SeqId) -> &mut Seq {
        self.seqs[s.0 as usize].as_mut().expect("stale SeqId: sequences are valid until the next Tree::update")
    }

    /// framework: TransformSequence.onLoopingTransform
    fn seq_on_looping_transform(&mut self, s: SeqId) {
        let (origin, last) = {
            let q = self.seq(s);
            (q.origin, q.last.take())
        };
        if let Some(l) = last {
            self.modify_transform(origin, l, |t| t.completion = None);
        }
        let q = self.seq(s);
        q.last_end_time = f64::INFINITY;
        q.has_completed = false;
    }

    /// framework: TransformSequence.Add. Returns whether the transform became the sequence's `last`
    /// (its completion then reports to the sequence).
    fn seq_register(&mut self, s: SeqId, uid: u64, end_time: f64, looping: bool, kept: Option<Transform>) -> bool {
        self.seq(s).transforms.push(TfRec { uid, end_time, looping, kept });
        if looping {
            self.seq_on_looping_transform(s);
        }
        let (origin, last, last_end) = {
            let q = self.seq(s);
            (q.origin, q.last, q.last_end_time)
        };
        if last.is_none() || end_time > last_end {
            if let Some(l) = last {
                self.modify_transform(origin, l, |t| t.completion = None);
            }
            let q = self.seq(s);
            q.last = Some(uid);
            q.last_end_time = end_time;
            q.has_completed = false;
            true
        } else {
            false
        }
    }

    /// framework: TransformableExtensions.TransformTo(Transform)
    fn transform_with(&mut self, node: NodeId, mut tf: Transform) -> SeqId {
        let s = self.new_seq(node);
        tf.uid = self.next_transform_uid();
        tf.abort = Some(s);
        tf.completion = None;
        let kept = (tf.start_time == tf.end_time && tf.rewindable).then(|| tf.clone());
        if self.seq_register(s, tf.uid, tf.end_time, tf.is_looping(), kept) {
            tf.completion = Some(s);
        }
        self.add_transform(node, tf, None);
        s
    }

    /// `this.TransformTo(this.PopulateTransform(new AutoSizeTransform { Rewindable = false }, newSize, duration, easing))`
    pub(crate) fn add_auto_size_transform(&mut self, node: NodeId, new_size: Vec2, duration: f64, easing: Easing) {
        self.add_unrewindable_transform(node, Member::BaseSize, new_size, duration, easing, false);
    }

    /// `drawable.TransformTo(drawable.PopulateTransform(new FlowTransform { Rewindable = false }, pos, LayoutDuration, LayoutEasing))`
    pub(crate) fn add_flow_transform(&mut self, node: NodeId, pos: Vec2, duration: f64, easing: Easing) {
        self.add_unrewindable_transform(node, Member::Position, pos, duration, easing, true);
    }

    /// A custom transform of a vector member that is not rewindable and has no sequence (`AutoSizeTransform`, `FlowTransform`).
    fn add_unrewindable_transform(&mut self, node: NodeId, member: Member, to: Vec2, duration: f64, easing: Easing, flow: bool) {
        let start = self.transform_start_time(node);
        let tf = Transform {
            uid: self.next_transform_uid(),
            id: 0,
            member,
            start_time: start,
            end_time: start + duration,
            start: Value::V2(to),
            end: Value::V2(to),
            easing,
            offset: None,
            applied: false,
            applied_to_end: false,
            has_start_value: false,
            rewindable: false,
            flow,
            loop_count: 0,
            loop_delay: 0.0,
            completion: None,
            abort: None,
        };
        self.add_transform(node, tf, None);
    }

    /// The end value of the first `FlowTransform` of the node's `Position` transforms.
    pub(crate) fn flow_transform_end(&self, node: NodeId) -> Option<Vec2> {
        self.nodes[node.0 as usize]
            .trackers
            .iter()
            .find(|t| t.group == Member::Position)
            .and_then(|t| t.transforms.iter().find(|t| t.flow))
            .and_then(|t| match t.end {
                Value::V2(v) => Some(v),
                _ => None,
            })
    }

    /// framework: TransformableExtensions.TransformTo(member, value, duration, easing)
    pub fn transform_to(&mut self, node: NodeId, member: Member, value: Value, duration: f64, easing: Easing) -> SeqId {
        assert!(value.is_finite(), "newValue must be finite, but is {value:?}");
        assert!(duration >= 0.0, "duration must not be negative");
        let start = self.transform_start_time(node);
        let tf = Transform {
            uid: 0,
            id: 0,
            member,
            start_time: start,
            end_time: start + duration,
            start: Value::F32(0.0),
            end: value,
            easing,
            offset: None,
            applied: false,
            applied_to_end: false,
            has_start_value: false,
            rewindable: true,
            flow: false,
            loop_count: 0,
            loop_delay: 0.0,
            completion: None,
            abort: None,
        };
        // the start value is read when the transform first applies; it must have the member's type
        let mut tf = tf;
        tf.start = value;
        self.transform_with(node, tf)
    }

    /// One `Op` applied to a drawable: starts a new sequence.
    pub fn apply_op(&mut self, node: NodeId, op: Op) -> SeqId {
        match op {
            Op::FadeTo { alpha, duration, easing } => self.transform_to(node, Member::Alpha, Value::F32(alpha), duration, easing),
            Op::FadeIn { duration, easing } => self.transform_to(node, Member::Alpha, Value::F32(1.0), duration, easing),
            Op::FadeOut { duration, easing } => self.transform_to(node, Member::Alpha, Value::F32(0.0), duration, easing),
            Op::FadeInFromZero { duration, easing } => {
                let s = self.apply_op(node, Op::FadeTo { alpha: 0.0, duration: 0.0, easing: Easing::None });
                self.seq_append_op(s, Op::FadeIn { duration, easing })
            }
            Op::FadeOutFromOne { duration, easing } => {
                let s = self.apply_op(node, Op::FadeTo { alpha: 1.0, duration: 0.0, easing: Easing::None });
                self.seq_append_op(s, Op::FadeOut { duration, easing })
            }
            Op::FadeColour { colour, duration, easing } => self.transform_to(node, Member::Colour, Value::Colour(colour), duration, easing),
            Op::FlashColour { colour, duration, easing } => {
                // the last colour transform's end value, else the current colour
                let end = self.nodes[node.0 as usize]
                    .trackers
                    .iter()
                    .flat_map(|t| t.transforms.iter())
                    .rfind(|t| t.member == Member::Colour)
                    .map(|t| t.end)
                    .unwrap_or(Value::Colour(self.nodes[node.0 as usize].colour));
                let s = self.apply_op(node, Op::FadeColour { colour, duration: 0.0, easing: Easing::None });
                match end {
                    Value::Colour(c) => self.seq_append_op(s, Op::FadeColour { colour: c, duration, easing }),
                    _ => unreachable!(),
                }
            }
            Op::RotateTo { rotation, duration, easing } => self.transform_to(node, Member::Rotation, Value::F32(rotation), duration, easing),
            Op::ScaleTo { scale, duration, easing } => self.transform_to(node, Member::Scale, Value::V2(scale), duration, easing),
            Op::ResizeTo { size, duration, easing } => self.transform_to(node, Member::Size, Value::V2(size), duration, easing),
            Op::ResizeWidthTo { width, duration, easing } => self.transform_to(node, Member::Width, Value::F32(width), duration, easing),
            Op::ResizeHeightTo { height, duration, easing } => self.transform_to(node, Member::Height, Value::F32(height), duration, easing),
            Op::MoveTo { position, duration, easing } => self.transform_to(node, Member::Position, Value::V2(position), duration, easing),
            Op::MoveToX { x, duration, easing } => self.transform_to(node, Member::X, Value::F32(x), duration, easing),
            Op::MoveToY { y, duration, easing } => self.transform_to(node, Member::Y, Value::F32(y), duration, easing),
            Op::MoveToOffset { offset, duration, easing } => {
                let start = self.transform_start_time(node);
                let tf = Transform {
                    uid: 0,
                    id: 0,
                    member: Member::Position,
                    start_time: start,
                    end_time: start + duration,
                    start: Value::V2(Vec2::ZERO),
                    end: Value::V2(Vec2::ZERO),
                    easing,
                    offset: Some(offset),
                    applied: false,
                    applied_to_end: false,
                    has_start_value: false,
                    rewindable: true,
                    flow: false,
                    loop_count: 0,
                    loop_delay: 0.0,
                    completion: None,
                    abort: None,
                };
                self.transform_with(node, tf)
            }
            Op::ShearTo { shear, duration, easing } => self.transform_to(node, Member::Shear, Value::V2(shear), duration, easing),
            Op::PaddingTo { padding, duration, easing } => self.transform_to(node, Member::Padding, Value::Margin(padding), duration, easing),
            Op::MarginTo { margin, duration, easing } => self.transform_to(node, Member::Margin, Value::Margin(margin), duration, easing),
            Op::SpacingTo { spacing, duration, easing } => self.transform_to(node, Member::Spacing, Value::V2(spacing), duration, easing),
            Op::BorderThicknessTo { thickness, duration, easing } => self.transform_to(node, Member::BorderThickness, Value::F32(thickness), duration, easing),
            // framework: CompositeDrawable.FadeEdgeEffectTo / TransformableExtensions.FadeEdgeEffectTo read the current EdgeEffect
            Op::FadeEdgeEffectTo { alpha, duration, easing } => {
                let mut e = self.nodes[node.0 as usize].edge_effect();
                e.colour.a = alpha;
                self.transform_to(node, Member::EdgeEffect, Value::EdgeEffect(e), duration, easing)
            }
            Op::FadeEdgeEffectColourTo { colour, duration, easing } => {
                let mut e = self.nodes[node.0 as usize].edge_effect();
                e.colour = colour;
                self.transform_to(node, Member::EdgeEffect, Value::EdgeEffect(e), duration, easing)
            }
            Op::TweenEdgeEffectTo { effect, duration, easing } => self.transform_to(node, Member::EdgeEffect, Value::EdgeEffect(effect), duration, easing),
            Op::Expire { calculate_lifetime_start } => {
                // Drawable.Expire is not a transform: it acts at the sequence's current delay. As a drawable-level call it starts an empty sequence.
                let s = self.new_seq(node);
                self.expire(node, calculate_lifetime_start);
                s
            }
        }
    }

    /// framework: Drawable.Expire
    pub fn expire(&mut self, node: NodeId, calculate_lifetime_start: bool) {
        let end = self.latest_transform_end_time(node);
        let mut start = self.nodes[node.0 as usize].lifetime_start;
        if calculate_lifetime_start {
            let mut min = f64::MAX;
            for tr in &self.nodes[node.0 as usize].trackers {
                for t in &tr.transforms {
                    if t.start_time < min {
                        min = t.start_time;
                    }
                }
            }
            start = if min < i32::MAX as f64 { min } else { i32::MIN as f64 };
        }
        self.set_lifetime(node, start, end);
    }

    /// `drawable.Delay(delay)`: a new sequence offset by `delay`.
    pub fn delay(&mut self, node: NodeId, delay: f64) -> SeqId {
        let s = self.new_seq(node);
        self.seq_delay(s, delay)
    }

    /// framework: TransformSequence.Append(Generator)
    pub fn seq_append_with(&mut self, s: SeqId, gen_: impl FnOnce(&mut Tree, NodeId) -> SeqId) -> SeqId {
        let (origin, current) = {
            let q = self.seq(s);
            (q.origin, q.current_time)
        };
        // origin.BeginAbsoluteSequence(currentTime, false)
        let old_delay = self.nodes[origin.0 as usize].transform_delay;
        let new_delay = current - self.time_of(origin);
        self.nodes[origin.0 as usize].transform_delay = new_delay;
        let child = gen_(self, origin);
        // dispose of the absolute sequence: the delay must be the same as at the beginning
        let delay_now = self.nodes[origin.0 as usize].transform_delay;
        assert!(almost_equals_f64(new_delay, delay_now), "TransformStartTime at the end of absolute sequence is not the same as at the beginning, but should be.");
        self.nodes[origin.0 as usize].transform_delay = old_delay;

        let old_last = self.seq(s).last;
        let (child_len, child_completed) = {
            let c = self.seqs[child.0 as usize].as_ref().expect("child sequence");
            (c.transforms.len(), c.has_completed)
        };
        for k in 0..child_len {
            let rec = self.seqs[child.0 as usize].as_ref().expect("child sequence").transforms[k].clone();
            // Add(t): the transform is already in its tracker (or has completed and gone: its end time still counts)
            let uid = rec.uid;
            let (end, looping) = self.read_transform(origin, uid, |t| (t.end_time, t.is_looping())).unwrap_or((rec.end_time, rec.looping));
            self.modify_transform(origin, uid, |t| {
                t.completion = None;
                t.abort = Some(s);
            });
            let kept = rec.kept.map(|mut t| {
                t.abort = Some(s);
                t.completion = None;
                t
            });
            let became_last = self.seq_register(s, uid, end, looping, kept);
            if became_last {
                self.modify_transform(origin, uid, |t| t.completion = Some(s));
            }
        }
        // If we flatten a child that already completed, the final transform will no longer fire any events.
        if old_last != self.seq(s).last {
            self.seq(s).has_completed = child_completed;
        }
        s
    }

    pub fn seq_append_op(&mut self, s: SeqId, op: Op) -> SeqId {
        self.seq_append_with(s, |tree, node| tree.apply_op(node, op))
    }

    /// framework: TransformSequence.Delay
    pub fn seq_delay(&mut self, s: SeqId, delay: f64) -> SeqId {
        self.seq(s).current_time += delay;
        s
    }

    /// framework: TransformSequence.Then
    pub fn seq_then(&mut self, s: SeqId, delay: f64) -> SeqId {
        assert!(self.seq(s).has_end(), "Can not perform Then on an endless TransformSequence.");
        let end = self.seq(s).end_time();
        self.seq(s).current_time = end;
        self.seq_delay(s, delay)
    }

    /// framework: TransformSequence.Loop(pause) (endless)
    pub fn seq_loop(&mut self, s: SeqId, pause: f64) -> SeqId {
        assert!(self.seq(s).has_end(), "Can not perform Loop on an endless TransformSequence.");
        self.make_transforms_looping(s, pause, -1);
        self.seq_on_looping_transform(s);
        s
    }

    /// framework: TransformSequence.Loop(pause, numIters)
    pub fn seq_loop_n(&mut self, s: SeqId, pause: f64, num_iters: i32) -> SeqId {
        assert!(num_iters >= 1, "May not Loop for fewer than 1 iteration ({num_iters} attempted).");
        assert!(self.seq(s).has_end(), "Can not perform Loop on an endless TransformSequence.");
        self.make_transforms_looping(s, pause, num_iters);
        s
    }

    /// framework: TransformSequence.Loop(pause, numIters, generators): the ops loop as a child sequence.
    pub fn seq_loop_ops(&mut self, s: SeqId, pause: f64, num_iters: Option<i32>, ops: &[Op]) -> SeqId {
        self.seq_append_with(s, |tree, o| {
            let child = tree.new_seq(o);
            for op in ops {
                tree.seq_append_op(child, *op);
            }
            match num_iters {
                Some(n) => tree.seq_loop_n(child, pause, n),
                None => tree.seq_loop(child, pause),
            }
        })
    }

    /// framework: TransformSequence.makeTransformsLooping
    fn make_transforms_looping(&mut self, s: SeqId, pause: f64, num_iters: i32) {
        let (origin, uids, start, end) = {
            let q = self.seq(s);
            (q.origin, q.transforms.iter().map(|r| (r.uid, r.kept.clone())).collect::<Vec<_>>(), q.start_time, q.end_time())
        };
        let iter_duration = end - start + pause;
        let current_time = self.time_of(origin);
        let mut taken: Vec<Transform> = Vec::with_capacity(uids.len());
        for (uid, kept) in uids {
            // t.TargetTransformable.RemoveTransform(t) with the abort target detached (no abort notification); an instant transform that
            // already completed and left its tracker is still the sequence's, and is added back
            let Some(mut t) = self.remove_transform_uid(origin, uid).or(kept) else { continue };
            // Update start and end times such that no transformations need to be instantly looped right after they are added.
            let mut push_forward = 0;
            while t.end_time <= current_time {
                t.start_time += iter_duration;
                t.end_time += iter_duration;
                push_forward += 1;
            }
            // In the finite case, set LoopCount to the correct value to not add extra unneeded loops
            t.loop_count = if num_iters == -1 { -1 } else { num_iters - push_forward };
            taken.push(t);
        }
        // This sort is required such that no abortions happen.
        taken.sort_by(|a, b| (a.start_time, a.id).partial_cmp(&(b.start_time, b.id)).expect("finite times"));
        for mut t in taken {
            t.loop_delay = iter_duration;
            t.applied = false;
            t.applied_to_end = false; // force a reprocess of this transform
            let id = t.id;
            self.add_transform(origin, t, Some(id));
        }
    }

    /// framework: TransformSequence.OnComplete
    pub fn seq_on_complete(&mut self, s: SeqId, f: impl FnOnce(&mut Tree, NodeId) + 'static) {
        assert!(self.seq(s).has_end(), "Can not perform Then on an endless TransformSequence.");
        assert!(self.seq(s).on_complete.is_none(), "May not subscribe completion multiple times.");
        self.seq(s).on_complete = Some(Box::new(f));
        // Completion can be immediately triggered by instant transforms.
        if self.seq(s).has_completed {
            self.seq_transform_completed_inner(s);
        }
    }

    /// framework: TransformSequence.OnAbort
    pub fn seq_on_abort(&mut self, s: SeqId, f: impl FnOnce(&mut Tree, NodeId) + 'static) {
        assert!(self.seq(s).on_abort.is_none(), "May not subscribe abort multiple times.");
        self.seq(s).on_abort = Some(Box::new(f));
    }

    fn seq_transform_completed_inner(&mut self, s: SeqId) {
        let (origin, cb) = {
            let q = self.seq(s);
            (q.origin, q.on_complete.take())
        };
        if let Some(cb) = cb {
            cb(self, origin);
        }
    }

    /// framework: ITransformSequence.TransformCompleted
    fn seq_transform_completed(&mut self, s: SeqId) {
        if self.seqs.get(s.0 as usize).is_none_or(|x| x.is_none()) {
            return;
        }
        self.seq(s).has_completed = true;
        self.seq_transform_completed_inner(s);
    }

    /// framework: ITransformSequence.TransformAborted
    fn seq_transform_aborted(&mut self, s: SeqId) {
        if self.seqs.get(s.0 as usize).is_none_or(|x| x.is_none()) {
            return;
        }
        let (origin, mut uids) = {
            let q = self.seq(s);
            if q.transforms.is_empty() {
                return;
            }
            (q.origin, std::mem::take(&mut q.transforms))
        };
        for rec in uids.iter() {
            let uid = rec.uid;
            // t.AbortTargetSequence = null; t.CompletionTargetSequence = null; if (!t.HasStartValue) remove it from its transformable
            let mut remove = false;
            self.modify_transform(origin, uid, |t| {
                t.abort = None;
                t.completion = None;
                remove = !t.has_start_value;
            });
            if remove {
                self.remove_transform_uid(origin, uid);
            }
        }
        let (cb, origin) = {
            let q = self.seq(s);
            q.last = None;
            // the emptied buffer goes back, so that its capacity is kept
            uids.clear();
            if q.transforms.is_empty() {
                q.transforms = uids;
            }
            (q.on_abort.take(), q.origin)
        };
        if let Some(cb) = cb {
            cb(self, origin);
        }
    }

    /// Frees the sequences no transform refers to any more (called at the end of `update`). Handles become invalid.
    /// Looks at every node's transforms, so it only runs once as many sequences have been created since the last sweep as were
    /// alive after it (the cost per created sequence stays constant).
    pub(crate) fn sweep_sequences(&mut self) {
        if self.seq_created < self.seq_sweep_at {
            return;
        }
        self.seq_created = 0;
        let mut live = std::mem::take(&mut self.seq_live);
        live.clear();
        live.resize(self.seqs.len(), false);
        for (idx, h) in self.hot.iter().enumerate() {
            if !h.own_busy() {
                continue;
            }
            for tr in &self.nodes[idx].trackers {
                for t in &tr.transforms {
                    for s in [t.abort, t.completion].into_iter().flatten() {
                        live[s.0 as usize] = true;
                    }
                }
            }
        }
        for (i, slot) in self.seqs.iter_mut().enumerate() {
            if slot.is_some() && !live[i] {
                if let Some(seq) = slot.take() {
                    let mut v = seq.transforms;
                    v.clear();
                    self.seq_vec_pool.push(v);
                }
                self.free_seqs.push(i as u32);
            }
        }
        self.seq_sweep_at = (self.seqs.iter().filter(|s| s.is_some()).count() as u32).max(64);
        self.seq_live = live;
    }
}

/// The delays `Tree::begin_absolute_sequence` replaced (framework: `AbsoluteSequenceSender`s); hand it back to
/// `Tree::end_absolute_sequence`.
#[must_use = "end the sequence with Tree::end_absolute_sequence"]
pub struct AbsoluteSequence {
    /// (node, delay before, delay set)
    entries: Vec<(NodeId, f64, f64)>,
}

// Added for the lazer hit circle port (DrawableHitObject.UpdateState and the pieces that follow it).
impl Tree {
    /// framework: Transformable.AddDelay / CompositeDrawable.AddDelay: `TransformDelay += duration`, down the tree when `recursive`.
    pub fn add_delay(&mut self, node: NodeId, duration: f64, recursive: bool) {
        if duration == 0.0 && self.nodes[node.0 as usize].kind.is_composite() {
            return;
        }
        self.nodes[node.0 as usize].transform_delay += duration;
        if recursive {
            for i in 0..self.nodes[node.0 as usize].children.len() {
                let c = self.nodes[node.0 as usize].children[i];
                self.add_delay(c, duration, true);
            }
        }
    }

    /// framework: Transformable.BeginDelayedSequence: `add_delay(node, delay, recursive)` now, and `end_delayed_sequence` with the same
    /// arguments to leave it (the framework checks that the delay is back where it was left).
    pub fn begin_delayed_sequence(&mut self, node: NodeId, delay: f64, recursive: bool) {
        if delay != 0.0 {
            self.add_delay(node, delay, recursive);
        }
    }

    /// The end of a `begin_delayed_sequence` (the disposal of the framework's `DelayedSequenceSender`).
    pub fn end_delayed_sequence(&mut self, node: NodeId, delay: f64, recursive: bool) {
        if delay != 0.0 {
            self.add_delay(node, -delay, recursive);
        }
    }

    /// framework: Transformable.BeginAbsoluteSequence / CompositeDrawable.BeginAbsoluteSequence: every node of the subtree (all
    /// children, alive or not) starts its new transforms at `start_time` on the shared clock.
    pub fn begin_absolute_sequence(&mut self, node: NodeId, start_time: f64, recursive: bool) -> AbsoluteSequence {
        let mut entries = self.seq_entries_pool.pop().unwrap_or_default();
        self.collect_absolute(node, start_time, recursive, &mut entries);
        AbsoluteSequence { entries }
    }

    fn collect_absolute(&mut self, node: NodeId, start_time: f64, recursive: bool, out: &mut Vec<(NodeId, f64, f64)>) {
        let old = self.nodes[node.0 as usize].transform_delay;
        let new = start_time - self.time_of(node);
        self.nodes[node.0 as usize].transform_delay = new;
        out.push((node, old, new));
        if recursive {
            for i in 0..self.nodes[node.0 as usize].children.len() {
                let c = self.nodes[node.0 as usize].children[i];
                self.collect_absolute(c, start_time, true, out);
            }
        }
    }

    /// The disposal of the framework's `AbsoluteSequenceSender`s.
    pub fn end_absolute_sequence(&mut self, mut seq: AbsoluteSequence) {
        for (node, old, new) in seq.entries.drain(..) {
            let now = self.nodes[node.0 as usize].transform_delay;
            assert!(almost_equals_f64(new, now), "TransformStartTime at the end of absolute sequence is not the same as at the beginning, but should be. (begin={new} end={now})");
            self.nodes[node.0 as usize].transform_delay = old;
        }
        self.seq_entries_pool.push(seq.entries);
    }

    /// framework: Transformable.ApplyTransformsAt / CompositeDrawable.ApplyTransformsAt (only with `RemoveCompletedTransforms` false).
    pub fn apply_transforms_at(&mut self, node: NodeId, time: f64, propagate_children: bool) {
        assert!(!self.nodes[node.0 as usize].remove_completed_transforms, "Cannot arbitrarily apply transforms with RemoveCompletedTransforms active.");
        let mut events = std::mem::take(&mut self.events);
        self.update_transforms_at(node, time, false, &mut events);
        self.process_events(&mut events);
        self.events = events;
        self.sync_busy(node);
        self.auto_size_after_clear(node);
        if propagate_children {
            for i in 0..self.nodes[node.0 as usize].children.len() {
                let c = self.nodes[node.0 as usize].children[i];
                self.apply_transforms_at(c, time, true);
            }
        }
    }

    /// framework: Transformable.ClearTransformsAfter / CompositeDrawable.ClearTransformsAfter.
    pub fn clear_transforms_after(&mut self, node: NodeId, time: f64, propagate_children: bool, member: Option<Member>) {
        let mut events = std::mem::take(&mut self.events);
        for t in self.nodes[node.0 as usize].trackers.iter_mut() {
            if member.is_none_or(|m| t.has_member(m)) {
                t.clear_transforms_after(time, member, &mut events);
            }
        }
        self.process_events(&mut events);
        self.events = events;
        self.sync_busy(node);
        if propagate_children {
            for i in 0..self.nodes[node.0 as usize].children.len() {
                let c = self.nodes[node.0 as usize].children[i];
                self.clear_transforms_after(c, time, true, member);
            }
        }
    }
}

/// Convenience constructors for ops.
pub fn fade_to(alpha: f32, duration: f64, easing: Easing) -> Op {
    Op::FadeTo { alpha, duration, easing }
}

pub fn move_to(x: f32, y: f32, duration: f64, easing: Easing) -> Op {
    Op::MoveTo { position: v2(x, y), duration, easing }
}
