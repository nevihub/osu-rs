//! `LegacyBarHitErrorMeter`: the stable-style bar at the bottom centre with a line per hit and a moving average arrow.
//!
//! lazer: osu.Game/Screens/Play/HUD/HitErrorMeters/{HitErrorMeter, LegacyBarHitErrorMeter}.cs

use super::skin::STABLE_MAGIC_SCALE_FACTOR;
use crate::hud::feed::{HudJudgement, HudSetup};
use crate::hud::util::*;
use osu_judge::HitResult;
use osu_ui::*;

const BAR_HEIGHT: f32 = 3.0;
/// `JudgementLine.PrepareForUse`: `FadeOut(10000)` after the instant fade to 0.4.
const FADE_OUT: f64 = 10000.0;
/// `JudgementLine`'s alpha.
const LINE_ALPHA: f32 = 0.4;
/// Smallest alpha change written for a line: below the tree-compare alpha tolerance (1/255).
const LINE_ALPHA_EPS: f32 = 0.002;

pub struct LegacyBarHitErrorMeter {
    pub root: NodeId,
    pub judgements: NodeId,
    pub arrow: NodeId,
    max_hit_window: f64,
    floating_error: f32,
    /// Lines attached to `judgements`, with their spawn times and whether the expiry time was reached on an
    /// earlier frame (the pool returns them on the next one, as the `Expire` transform does).
    active_lines: Vec<(NodeId, f64, bool)>,
    /// Detached lines waiting in the pool (lazer: `DrawablePool<JudgementLine>`).
    line_pool: Vec<NodeId>,
}

impl LegacyBarHitErrorMeter {
    // lazer: osu.Game/Screens/Play/HUD/HitErrorMeters/LegacyBarHitErrorMeter.cs LegacyBarHitErrorMeter.load
    pub fn add(tree: &mut Tree, parent: NodeId, setup: &HudSetup) -> LegacyBarHitErrorMeter {
        // hitWindows = HitWindows.GetAllAvailableWindows().Where(w => w.result.IsHit()): the largest window first
        let hw = setup.hit_windows;
        let windows = [(HitResult::Meh, hw.meh), (HitResult::Ok, hw.ok), (HitResult::Great, hw.great)];

        let root = composite(tree, parent, "LegacyBarHitErrorMeter");
        // HitErrorMeter.load: `AlwaysPresent = true`
        tree.set_always_present(root, true);

        // the children are built (with their relative axes) before the meter has its size, as lazer's initializers do
        let back = box_node(tree, root);
        fill_parent(tree, back);
        tree.set_colour(back, col(Color4::BLACK));
        tree.set_alpha(back, 0.6);
        tree.set_auto_size_axes(root, Axes::X);
        tree.set_height(root, (BAR_HEIGHT * 4.0) * STABLE_MAGIC_SCALE_FACTOR);

        let colour_bar_container = composite(tree, root, "Container");
        tree.set_auto_size_axes(colour_bar_container, Axes::X);
        tree.set_height(colour_bar_container, BAR_HEIGHT * STABLE_MAGIC_SCALE_FACTOR);
        tree.set_anchor(colour_bar_container, Anchor::CENTRE);
        tree.set_origin(colour_bar_container, Anchor::CENTRE);

        let centre = box_node(tree, root);
        tree.set_anchor(centre, Anchor::CENTRE);
        tree.set_origin(centre, Anchor::CENTRE);
        tree.set_size(centre, v2(1.5, BAR_HEIGHT * 4.0) * STABLE_MAGIC_SCALE_FACTOR);

        // judgementLinePool = new DrawablePool<JudgementLine>(50)
        composite(tree, root, "DrawablePool");
        let judgements = composite(tree, root, "Container");
        fill_parent(tree, judgements);
        tree.set_anchor(judgements, Anchor::CENTRE);
        tree.set_origin(judgements, Anchor::CENTRE);

        let arrow = tree.add(root, Kind::Box);
        tree.set_type_name(arrow, "Triangle");
        tree.set_sprite_triangle(arrow, true);
        tree.set_size(arrow, v2(17.0, 8.0) * 0.6);
        tree.set_anchor(arrow, Anchor::TOP_CENTRE);
        tree.set_origin(arrow, Anchor::BOTTOM_CENTRE);
        tree.set_relative_position_axes(arrow, Axes::X);
        tree.set_scale(arrow, v2(1.0, -1.0));

        let mut max_hit_window = 1.0f64;
        for &(result, length) in &windows {
            max_hit_window = max_hit_window.max(length);
            let b = box_node(tree, colour_bar_container);
            tree.set_size(b, v2(length as f32, BAR_HEIGHT) * STABLE_MAGIC_SCALE_FACTOR);
            tree.set_anchor(b, Anchor::CENTRE);
            tree.set_origin(b, Anchor::CENTRE);
            tree.set_colour(b, col(colour_for_hit_result(result)));
        }
        LegacyBarHitErrorMeter { root, judgements, arrow, max_hit_window, floating_error: 0.0, active_lines: Vec::new(), line_pool: Vec::new() }
    }

    /// Disposes detached pooled `JudgementLine`s when the HUD is torn down while its `Tree` lives on.
    pub fn dispose_pools(&mut self, tree: &mut Tree) {
        for line in self.line_pool.drain(..) {
            tree.dispose(line);
        }
    }

    /// The judgements of this frame (`Schedule(() => OnNewJudgement(j))`, run at the meter's next update).
    pub fn update(&mut self, tree: &mut Tree, now: f64, results: &[HudJudgement]) {
        for j in results {
            self.on_new_judgement(tree, now, j);
        }
    }

    // lazer: LegacyBarHitErrorMeter.OnNewJudgement
    fn on_new_judgement(&mut self, tree: &mut Tree, now: f64, j: &HudJudgement) {
        if !j.result.is_hit() || !j.has_hit_window {
            return;
        }
        if !j.result.is_scorable() || j.result.is_bonus() {
            return;
        }
        let relative_position = self.relative_judgement_position(j.time_offset);
        let scale_x = tree.node(self.root).scale.x;
        let line = match self.line_pool.pop() {
            Some(l) => l,
            None => new_line(tree),
        };
        // judgementLinePool.Get(d => { X, Width, Colour; judgementContainer.Add(d) }), then PrepareForUse
        tree.set_lifetime(line, f64::MIN, f64::MAX);
        tree.attach(self.judgements, line);
        tree.set_x(line, relative_position);
        tree.set_width(line, 3.0 / scale_x.abs());
        tree.set_colour(line, col(colour_for_hit_result(j.result)));
        // JudgementLine.PrepareForUse: `this.FadeTo(0.4f).Then().FadeOut(10000).Expire()`; the fade-out is
        // driven in `post_update` (the same values, skipping sub-tolerance changes).
        tree.set_alpha(line, LINE_ALPHA);
        self.active_lines.push((line, now, false));
        self.floating_error = self.floating_error * 0.8 + relative_position * 0.2;
        tree.apply_op(self.arrow, Op::MoveToX { x: self.floating_error, duration: 800.0, easing: Easing::Out });
    }

    // lazer: LegacyBarHitErrorMeter.getRelativeJudgementPosition
    fn relative_judgement_position(&self, value: f64) -> f32 {
        (((value / self.max_hit_window) as f32) / 2.0).clamp(-0.5, 0.5)
    }

    /// After the layout: writes each line's linear fade-out alpha for this frame and returns expired
    /// `JudgementLine`s to the pool.
    pub fn post_update(&mut self, tree: &mut Tree, now: f64) {
        let mut i = 0;
        while i < self.active_lines.len() {
            let (line, start, end_seen) = self.active_lines[i];
            if now >= start + FADE_OUT && end_seen {
                self.active_lines.remove(i);
                tree.detach(line);
                tree.clear_transforms_after(line, f64::MIN, true, None);
                tree.set_lifetime(line, f64::MIN, f64::MAX);
                self.line_pool.push(line);
                continue;
            }
            if now >= start + FADE_OUT {
                self.active_lines[i].2 = true;
            }
            let elapsed = now - start;
            if elapsed >= 0.0 {
                let t = (elapsed / FADE_OUT).min(1.0);
                let alpha = (f64::from(LINE_ALPHA) + t * (0.0 - f64::from(LINE_ALPHA))) as f32;
                if (alpha - tree.node(line).alpha).abs() >= LINE_ALPHA_EPS {
                    tree.set_alpha(line, alpha);
                }
            }
            i += 1;
        }
    }
}

// lazer: LegacyBarHitErrorMeter.JudgementLine.load
fn new_line(tree: &mut Tree) -> NodeId {
    let line = tree.new_detached(Kind::Container);
    tree.set_type_name(line, "JudgementLine");
    tree.set_remove_when_not_alive(line, false);
    // InternalChild = new Box { RelativeSizeAxes = Both } (built before the line has a size)
    let b = tree.add(line, Kind::Box);
    tree.set_relative_size_axes(b, Axes::BOTH);
    tree.set_relative_size_axes(line, Axes::Y);
    tree.set_width(line, 3.0);
    tree.set_relative_position_axes(line, Axes::X);
    tree.set_blending(line, BlendingParameters::ADDITIVE);
    tree.set_anchor(line, Anchor::CENTRE);
    tree.set_origin(line, Anchor::CENTRE);
    tree.load_now(line);
    line
}
