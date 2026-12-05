//! `FailingLayer`: the red edges the playfield gets when health runs low.
//!
//! lazer: osu.Game/Screens/Play/HUD/FailingLayer.cs (and the `HealthDisplay.Current` it takes from `HealthDisplay`)

use super::util::*;
use osu_ui::*;

const MAX_ALPHA: f64 = 0.4;
const FADE_TIME: f64 = 400.0;
const GRADIENT_SIZE: f32 = 0.2;
/// `low_health_threshold`: `0.20f` widened to double
const LOW_HEALTH_THRESHOLD: f64 = 0.20f32 as f64;

pub struct FailingLayer {
    pub root: NodeId,
    pub boxes: NodeId,
}

impl FailingLayer {
    /// `new FailingLayer()`, loaded with `HealthProcessor is DrainingHealthProcessor`, `FadePlayfieldWhenHealthLow = true` (the default
    /// setting) and `ShowHealth = true` (`HUDOverlay.ShowHealthBar`).
    pub fn add(tree: &mut Tree, parent: NodeId) -> FailingLayer {
        let root = composite(tree, parent, "FailingLayer");
        let boxes = composite(tree, root, "Container");
        tree.set_alpha(boxes, 0.0);
        tree.set_blending(boxes, BlendingParameters::ADDITIVE);
        let left = box_node(tree, boxes);
        fill_parent(tree, left);
        tree.set_colour(left, ColourInfo::gradient_horizontal(SrgbColour(Color4::WHITE), SrgbColour(with_alpha(Color4::WHITE, 0.0))));
        tree.set_width(left, GRADIENT_SIZE);
        let right = box_node(tree, boxes);
        fill_parent(tree, right);
        tree.set_width(right, GRADIENT_SIZE);
        tree.set_colour(right, ColourInfo::gradient_horizontal(SrgbColour(with_alpha(Color4::WHITE, 0.0)), SrgbColour(Color4::WHITE)));
        tree.set_anchor(right, Anchor::TOP_RIGHT);
        tree.set_origin(right, Anchor::TOP_RIGHT);
        fill_parent(tree, boxes);
        fill_parent(tree, root);
        // load: `boxes.Colour = color.Red`
        tree.set_colour(boxes, col(hex("ed1121")));
        // LoadComplete -> updateState: `this.FadeTo(1, 400, OutQuint)`
        tree.apply_op(root, Op::FadeTo { alpha: 1.0, duration: FADE_TIME, easing: Easing::OutQuint });
        FailingLayer { root, boxes }
    }

    /// `FailingLayer.Update` (`Current.Value` is the health: no initial animation here).
    pub fn update(&mut self, tree: &mut Tree, health: f64, elapsed: f64) {
        let target = (MAX_ALPHA * (1.0 - health / LOW_HEALTH_THRESHOLD)).clamp(0.0, MAX_ALPHA);
        let alpha = tree.node(self.boxes).alpha as f64;
        // Interpolation.Lerp(double, double, double): `Clock.ElapsedFrameTime * 0.01f`
        let amount = elapsed * 0.01f32 as f64;
        tree.set_alpha(self.boxes, (alpha + (target - alpha) * amount) as f32);
    }
}
