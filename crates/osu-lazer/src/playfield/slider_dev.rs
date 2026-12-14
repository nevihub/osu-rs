//! Slider dev mode (osu-rs practice tool): for every visible slider, the true follow ring, the exact ball
//! position, the judged slider end and the tick/repeat positions. Off by default; created only when on.

use crate::argon::pieces::add_circular_container;
use osu_core::{NestedKind, Slider, Vec2 as CoreVec2, TAIL_LENIENCY};
use osu_ui::{v2, Anchor, Axes, Color4, ColourInfo, Kind, NodeId, Tree, Vec2};

/// Diameter of a dev dot in osu! pixels.
const DOT: f32 = 8.0;

/// What the dev overlay shows for one slider at one time. Positions are relative to the slider's start
/// (the unstacked head), in osu! pixels; add the stacked head position for playfield coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DevAt {
    /// Radius within which the cursor counts as tracking at this moment.
    pub follow_radius: f64,
    /// The slider ball's position at `time`.
    pub ball: CoreVec2,
    /// When the tail becomes judgeable (see [`judged_end_time`]).
    pub judged_end_time: f64,
    /// The ball's position at [`DevAt::judged_end_time`].
    pub judged_end: CoreVec2,
}

// lazer: SliderInputManager.getFollowRadius (expanded multiplies by DrawableSliderBall.FOLLOW_AREA, osu_judge::FOLLOW_AREA)
pub fn follow_radius(object_radius: f64, tracking: bool) -> f64 {
    if tracking { object_radius * f64::from(osu_judge::FOLLOW_AREA) } else { object_radius }
}

// lazer: SliderInputManager.Update calls updateTracking(IsMouseInFollowArea(Tracking)): before tracking
// starts the area is the plain radius, while tracking it is the expanded one.
pub fn at(slider: &Slider, object_radius: f64, tracking: bool, time: f64) -> DevAt {
    let judged_end_time = judged_end_time(slider);
    DevAt { follow_radius: follow_radius(object_radius, tracking), ball: slider.position_at_time(time), judged_end_time, judged_end: slider.position_at_time(judged_end_time) }
}

// lazer: SliderInputManager.TryJudgeNestedObject (DrawableSliderTail): the tail can be judged from
// TAIL_LENIENCY (-36 ms) before its own time, the slider's end, with no midpoint clamp (that clamp belongs to
// SliderEventGenerator's LegacyLastTick, which the judge does not use). osu-judge ports the same check. Never
// before the slider starts. The Classic mod changes the tail judgement's type, not this time or position.
pub fn judged_end_time(slider: &Slider) -> f64 {
    (slider.start_time + slider.span_count() as f64 * slider.span_duration + TAIL_LENIENCY).max(slider.start_time)
}

/// The dev overlay of one slider: a ring, two dots that move, and the static tick/repeat/end dots.
pub struct SliderDev {
    root: NodeId,
    ring: NodeId,
    ball_dot: NodeId,
    anchored: Vec<NodeId>,
    circulars: Vec<NodeId>,
}

fn dot(tree: &mut Tree, parent: NodeId, type_name: &'static str, colour: Color4, circulars: &mut Vec<NodeId>) -> NodeId {
    let c = add_circular_container(tree, parent, circulars);
    tree.set_type_name(c, type_name);
    tree.set_anchor(c, Anchor::CENTRE);
    tree.set_origin(c, Anchor::CENTRE);
    tree.set_size(c, v2(DOT, DOT));
    let fill = tree.add(c, Kind::Box);
    tree.set_relative_size_axes(fill, Axes::BOTH);
    tree.set_colour(fill, ColourInfo::from_color4(colour));
    c
}

impl SliderDev {
    pub fn add(tree: &mut Tree, slider_root: NodeId, slider: &Slider, head_position: CoreVec2, object_radius: f64) -> SliderDev {
        let mut circulars = Vec::new();
        let root = tree.add(slider_root, Kind::Container);
        tree.set_type_name(root, "SliderDevOverlay");
        tree.set_relative_size_axes(root, Axes::BOTH);
        tree.set_always_present(root, true);
        let mut anchored = Vec::new();
        // static dots: ticks and repeats (and, below, the judged end)
        for n in &slider.nested {
            if matches!(n.kind, NestedKind::Tick | NestedKind::Repeat) {
                let d = dot(tree, root, "SliderDevTick", Color4::new(1.0, 0.8, 0.0, 1.0), &mut circulars);
                tree.set_position(d, v2(n.position.x - head_position.x, n.position.y - head_position.y));
                anchored.push(d);
            }
        }
        let at = at(slider, object_radius, false, slider.start_time);
        let end_dot = dot(tree, root, "SliderDevEnd", Color4::new(1.0, 0.0, 0.0, 1.0), &mut circulars);
        tree.set_position(end_dot, v2(at.judged_end.x, at.judged_end.y));
        anchored.push(end_dot);
        let ball_dot = dot(tree, root, "SliderDevBall", Color4::new(0.0, 1.0, 0.0, 1.0), &mut circulars);
        tree.set_position(ball_dot, v2(at.ball.x, at.ball.y));
        anchored.push(ball_dot);
        let ring = add_circular_container(tree, root, &mut circulars);
        tree.set_type_name(ring, "SliderDevRing");
        tree.set_anchor(ring, Anchor::CENTRE);
        tree.set_origin(ring, Anchor::CENTRE);
        tree.set_border_thickness(ring, 2.0);
        tree.set_border_colour(ring, ColourInfo::from_color4(Color4::new(1.0, 0.0, 0.0, 1.0)));
        tree.set_position(ring, v2(at.ball.x, at.ball.y));
        let r = at.follow_radius as f32;
        tree.set_size(ring, v2(2.0 * r, 2.0 * r));
        anchored.push(ring);
        SliderDev { root, ring, ball_dot, anchored, circulars }
    }

    /// Moves the ring and the ball dot to `ball` (relative curve position) with diameter `2 * radius`.
    pub fn update(&self, tree: &mut Tree, ball: Vec2, radius: f32) {
        tree.set_position(self.ring, ball);
        tree.set_size(self.ring, v2(2.0 * radius, 2.0 * radius));
        tree.set_position(self.ball_dot, ball);
    }

    pub fn update_circulars(&self, tree: &mut Tree) {
        crate::argon::pieces::update_circulars(tree, &self.circulars);
    }

    /// Every positioned child, for the slider's relative-anchor fix-up (the ticks get the same).
    pub fn anchored(&self) -> &[NodeId] {
        &self.anchored
    }

    pub fn remove(self, tree: &mut Tree) {
        tree.remove(self.root);
    }

    pub fn root(&self) -> NodeId {
        self.root
    }

    pub fn ring(&self) -> NodeId {
        self.ring
    }

    pub fn ball_dot(&self) -> NodeId {
        self.ball_dot
    }
}
