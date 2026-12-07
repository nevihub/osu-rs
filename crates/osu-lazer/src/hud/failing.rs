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
    /// `showLayer` as `updateState` last set it (`FadePlayfieldWhenHealthLow`)
    enabled: bool,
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
        FailingLayer { root, boxes, enabled: true }
    }

    /// `fadePlayfieldWhenHealthLow` changed: `updateState` fades the layer in or out over 400 ms (OutQuint). Nothing happens when it is
    /// the value the layer already has.
    // lazer: FailingLayer.updateState
    pub fn set_enabled(&mut self, tree: &mut Tree, on: bool) {
        if self.enabled != on {
            self.enabled = on;
            tree.apply_op(self.root, Op::FadeTo { alpha: if on { 1.0 } else { 0.0 }, duration: FADE_TIME, easing: Easing::OutQuint });
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    /// lazer: FailingLayer.updateState: switching `FadePlayfieldWhenHealthLow` off fades the layer out over 400 ms, on again fades it in.
    #[test]
    fn setting_fades_the_layer() {
        let mut tree = Tree::new();
        let clock = tree.add_clock(0.0);
        let root = tree.root();
        let host = tree.add(root, Kind::Container);
        tree.set_clock(host, Some(clock));
        let mut layer = FailingLayer::add(&mut tree, host);
        tree.set_clock_time(clock, 1000.0);
        tree.update();
        assert_eq!(tree.node(layer.root).alpha, 1.0);
        layer.set_enabled(&mut tree, false);
        tree.set_clock_time(clock, 1500.0);
        tree.update();
        assert_eq!(tree.node(layer.root).alpha, 0.0);
        layer.set_enabled(&mut tree, true);
        tree.set_clock_time(clock, 2000.0);
        tree.update();
        assert_eq!(tree.node(layer.root).alpha, 1.0);
    }
}
