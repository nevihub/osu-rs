//! The viewport and playfield a gameplay screen puts around its hit objects, and the container that follows the clock and creates the
//! hit circles.
//!
//! lazer: osu.Game/Graphics/Containers/ScalingContainer.cs (ScalingDrawSizePreservingFillContainer),
//! osu.Framework/Graphics/Containers/DrawSizePreservingFillContainer.cs, osu.Game.Rulesets.Osu/UI/OsuPlayfieldAdjustmentContainer.cs,
//! osu.Game.Rulesets.Osu/UI/OsuPlayfield.cs (`BASE_SIZE`), osu.Game/Rulesets/UI/HitObjectContainer.cs (`Compare`: later objects
//! first), osu.Game/Rulesets/Objects/HitObjectLifetimeEntry.cs (an object lives from `StartTime - TimePreempt`).

use super::circle::{DrawableHitCircle, HitResult};
use super::skin::ArgonSkin;
use crate::hit_object_order::HitObjectOrder;
use osu_core::{HitObject, HitObjectKind};
use osu_ui::{v2, Anchor, Axes, ClockId, FillMode, Kind, NodeId, Tree};

/// lazer: OsuPlayfield.BASE_SIZE
pub const PLAYFIELD_BASE_SIZE: (f32, f32) = (512.0, 384.0);

/// The ancestors of the `HitObjectContainer` for a window of `width` x `height` (the root node's size), and the container itself.
pub struct Stage {
    /// `OsuPlayfield.borderContainer`, which holds the `PlayfieldBorder`
    pub border_container: NodeId,
    pub hit_object_container: NodeId,
    /// `OsuPlayfield`'s other layers, in its order: `SmokeContainer`, spinner proxies, `FollowPointRenderer`, `JudgementContainer`,
    /// the layer above the hit objects and the approach circle proxies.
    pub smoke: NodeId,
    pub spinner_proxies: NodeId,
    pub follow_points: NodeId,
    pub judgement_layer: NodeId,
    pub judgement_above: NodeId,
    pub approach_proxies: NodeId,
    pub playfield: NodeId,
    pub scaling_container: NodeId,
    parent: NodeId,
    content: NodeId,
    fit: NodeId,
}

impl Stage {
    /// Builds `ScalingDrawSizePreservingFillContainer > OsuPlayfieldAdjustmentContainer > Container (4:3, Fit) > ScalingContainer >
    /// OsuPlayfield > HitObjectContainer` under `parent`, which must be the size of the window. Runs the frame's layout once to read
    /// the sizes the `ScalingContainer`'s `Update` reads.
    pub fn new(tree: &mut Tree, parent: NodeId) -> Stage {
        // DrawSizePreservingFillContainer (TargetDrawSize 1024 x 768, Strategy Minimum): content.Scale = min(ratio), Size = 1 / Scale
        let outer = tree.add(parent, Kind::Container);
        tree.set_type_name(outer, "ScalingDrawSizePreservingFillContainer");
        tree.set_relative_size_axes(outer, Axes::BOTH);
        let content = tree.add(outer, Kind::Container);
        tree.set_relative_size_axes(content, Axes::BOTH);
        let parent_size = tree.child_size(parent);
        let ratio = (parent_size.x / 1024.0).min(parent_size.y / 768.0);
        tree.set_scale(content, v2(ratio, ratio));
        let inv = if ratio == 0.0 { 0.0 } else { 1.0 / ratio };
        tree.set_size(content, v2(inv, inv));

        let adjustment = tree.add(content, Kind::Container);
        tree.set_type_name(adjustment, "OsuPlayfieldAdjustmentContainer");
        tree.set_anchor(adjustment, Anchor::CENTRE);
        tree.set_origin(adjustment, Anchor::CENTRE);
        tree.set_relative_size_axes(adjustment, Axes::BOTH);
        tree.set_size(adjustment, v2(0.8, 0.8));

        let fit = tree.add(adjustment, Kind::Container);
        tree.set_anchor(fit, Anchor::CENTRE);
        tree.set_origin(fit, Anchor::CENTRE);
        tree.set_relative_size_axes(fit, Axes::BOTH);
        tree.set_fill_mode(fit, FillMode::Fit);
        tree.set_fill_aspect_ratio(fit, 4.0 / 3.0);

        let scaling = tree.add(fit, Kind::Container);
        tree.set_type_name(scaling, "ScalingContainer");
        tree.set_relative_size_axes(scaling, Axes::BOTH);

        let playfield = tree.add(scaling, Kind::Container);
        tree.set_type_name(playfield, "OsuPlayfield");
        // lazer: OsuPlayfield.UpdateSubTreeMasking => false
        tree.set_skip_masking(playfield, true);
        tree.set_anchor(playfield, Anchor::CENTRE);
        tree.set_origin(playfield, Anchor::CENTRE);
        tree.set_relative_size_axes(playfield, Axes::BOTH);

        // OsuPlayfield.InternalChildren: borderContainer, Smoke, spinnerProxies, FollowPoints, judgementLayer, HitObjectContainer,
        // judgementAboveHitObjectLayer, approachCircles (all relative to the playfield)
        let layer = |tree: &mut Tree, name: &'static str| {
            let n = tree.add(playfield, Kind::Container);
            tree.set_type_name(n, name);
            tree.set_relative_size_axes(n, Axes::BOTH);
            n
        };
        let border_container = layer(tree, "Container");
        let smoke = layer(tree, "SmokeContainer");
        let spinner_proxies = layer(tree, "ProxyContainer");
        let follow_points = layer(tree, "FollowPointRenderer");
        let judgement_layer = layer(tree, "JudgementContainer");
        let hoc = layer(tree, "HitObjectContainer");
        let judgement_above = layer(tree, "Container");
        let approach_proxies = layer(tree, "ProxyContainer");

        let mut stage = Stage { border_container, hit_object_container: hoc, smoke, spinner_proxies, follow_points, judgement_layer, judgement_above, approach_proxies, playfield, scaling_container: scaling, parent, content, fit };
        stage.update_scaling(tree, fit);
        stage
    }

    /// Rescales the stage in place after the root/parent window size changed, without rebuilding any drawables.
    ///
    /// lazer: `DrawSizePreservingFillContainer` + `OsuPlayfieldAdjustmentContainer.ScalingContainer.Update`.
    pub fn resize(&mut self, tree: &mut Tree) {
        let parent_size = tree.child_size(self.parent);
        let ratio = (parent_size.x / 1024.0).min(parent_size.y / 768.0);
        tree.set_scale(self.content, v2(ratio, ratio));
        let inv = if ratio == 0.0 { 0.0 } else { 1.0 / ratio };
        tree.set_size(self.content, v2(inv, inv));
        let w = tree.child_size(self.fit).x;
        let scale = w / PLAYFIELD_BASE_SIZE.0;
        tree.set_scale(self.scaling_container, v2(scale, scale));
        tree.set_position(self.scaling_container, v2(0.0, 8.0 * scale));
        tree.set_size(self.scaling_container, v2(1.0 / scale, 1.0 / scale));
    }

    /// lazer: OsuPlayfieldAdjustmentContainer.ScalingContainer.Update (`PlayfieldShift` is set by the gameplay screen:
    /// `AlignWithStoryboard`).
    fn update_scaling(&mut self, tree: &mut Tree, fit: NodeId) {
        // the layout has to be current to read the parent's child size
        tree.update();
        let w = tree.child_size(fit).x;
        let scale = w / PLAYFIELD_BASE_SIZE.0;
        tree.set_scale(self.scaling_container, v2(scale, scale));
        tree.set_position(self.scaling_container, v2(0.0, 8.0 * scale));
        tree.set_size(self.scaling_container, v2(1.0 / scale, 1.0 / scale));
    }
}

enum Slot {
    /// Not created yet (before `StartTime - TimePreempt`).
    Pending,
    Alive(Box<DrawableHitCircle>),
    /// Created and gone (its lifetime ended and the tree removed it).
    Dead,
}

/// The hit circles of a map, created and removed as the clock passes their lifetimes, under a `Stage`.
pub struct HitCircleScene {
    pub stage: Stage,
    skin: ArgonSkin,
    clock: ClockId,
    objects: Vec<HitObject>,
    slots: Vec<Slot>,
    order: HitObjectOrder,
    time: f64,
}

impl HitCircleScene {
    /// `objects`: the circles of the map in order; other kinds are skipped (`todo!` for sliders and spinners is in the caller's hands:
    /// they are not part of this port, they are left out).
    pub fn new(tree: &mut Tree, parent: NodeId, clock: ClockId, objects: &[HitObject], skin: ArgonSkin) -> HitCircleScene {
        let stage = Stage::new(tree, parent);
        let circles: Vec<HitObject> = objects.iter().filter(|o| matches!(o.kind, HitObjectKind::Circle)).cloned().collect();
        let slots = circles.iter().map(|_| Slot::Pending).collect();
        let order = HitObjectOrder::new(stage.hit_object_container);
        HitCircleScene { stage, skin, clock, objects: circles, slots, order, time: f64::MIN }
    }

    pub fn objects(&self) -> &[HitObject] {
        &self.objects
    }

    /// The circle at `index` in `objects()`, if it is alive.
    pub fn circle(&self, index: usize) -> Option<&DrawableHitCircle> {
        match self.slots.get(index)? {
            Slot::Alive(c) => Some(c),
            _ => None,
        }
    }

    pub fn circle_mut(&mut self, index: usize) -> Option<&mut DrawableHitCircle> {
        match self.slots.get_mut(index)? {
            Slot::Alive(c) => Some(c),
            _ => None,
        }
    }

    /// Index of the circle that starts at `start_time`.
    pub fn index_of(&self, start_time: f64) -> Option<usize> {
        self.objects.iter().position(|o| o.start_time == start_time)
    }

    /// Moves the gameplay clock to `time` (ms), creates the circles whose lifetime has begun and runs one frame
    /// (`Tree::update`, the per-frame work of the pieces, `Tree::refresh`). A caller that jumps over a circle's start time creates
    /// it late: the real game runs a frame at every replay frame, so step through hits (`hit`) in order.
    pub fn set_time(&mut self, tree: &mut Tree, time: f64) {
        self.set_clock(tree, time);
        self.create_due(tree);
        self.update(tree);
    }

    /// Moves the gameplay clock to `time` (ms) without running a frame: what a replay frame's input is applied at
    /// (`hit` / `apply_result` take this time as the result's `Time.Current`).
    pub fn set_clock(&mut self, tree: &mut Tree, time: f64) {
        self.time = time;
        tree.set_clock_time(self.clock, time);
    }

    /// Creates the circles whose lifetime has begun at the current time (`HitObjectContainer` adding an entry that became alive).
    pub fn create_due(&mut self, tree: &mut Tree) {
        let time = self.time;
        let container = self.stage.hit_object_container;
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if let Slot::Pending = slot {
                let o = &self.objects[i];
                if time >= o.start_time - o.time_preempt {
                    // lazer: osu.Game/Rulesets/UI/HitObjectContainer.cs HitObjectContainer.Compare (start time, then reverse child id)
                    let c = DrawableHitCircle::add(tree, container, o, &self.skin, 0.0);
                    self.order.added(tree, c.root, o.start_time);
                    *slot = Slot::Alive(Box::new(c));
                }
            }
        }
    }

    /// One frame at the current time: `begin_frame` then `finish_frame`.
    pub fn update(&mut self, tree: &mut Tree) {
        self.begin_frame(tree);
        self.finish_frame(tree);
    }

    /// The update thread's part of a frame: `Tree::update` (transforms, lifetimes, layout), what the objects' `Update` and
    /// `UpdateAfterChildren` do (`FlashPiece.Update`, `UpdateResult(false)`: a circle that can no longer be hit is missed). A dump
    /// of the tree taken here sees `CornerRadius` as the previous frame's draw left it (the framework's `CircularContainer` sets it
    /// when its draw node is generated).
    pub fn begin_frame(&mut self, tree: &mut Tree) {
        tree.update();
        let time = self.time;
        for slot in self.slots.iter_mut() {
            if let Slot::Alive(c) = slot {
                // the tree frees a node whose lifetime has ended (the node's type name is reset with it)
                if tree.node(c.root).type_name != Some("DrawableHitCircle") {
                    *slot = Slot::Dead;
                    continue;
                }
                // DrawableHitObject.UpdateAfterChildren -> UpdateResult(false)
                c.check_for_result(tree, time);
                c.update_flash(tree);
            }
        }
    }

    /// The draw thread's part: every `CircularContainer` takes its corner radius from its size
    /// (`CircularContainer.GenerateDrawNodeSubtree`), then `Tree::refresh`. Emit after this.
    pub fn finish_frame(&mut self, tree: &mut Tree) {
        for slot in self.slots.iter_mut() {
            if let Slot::Alive(c) = slot {
                c.update_circulars(tree);
            }
        }
        tree.refresh();
    }

    /// A press at the current time on circle `index` (lazer: `HitReceptor.Hit` -> `UpdateResult(true)`); returns the result.
    pub fn hit(&mut self, tree: &mut Tree, index: usize) -> HitResult {
        let time = self.time;
        match &mut self.slots[index] {
            Slot::Alive(c) => c.hit(tree, time),
            _ => HitResult::None,
        }
    }

    /// Applies `result` to circle `index` at the current time (the autoplay's hit, a forced miss).
    pub fn apply_result(&mut self, tree: &mut Tree, index: usize, result: HitResult) {
        let time = self.time;
        if let Slot::Alive(c) = &mut self.slots[index] {
            c.apply_result(tree, result, time);
        }
    }

    pub fn time(&self) -> f64 {
        self.time
    }
}
