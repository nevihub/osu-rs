//! `BarHitErrorMeter`: the bar of coloured hit windows with a line per hit and the moving average chevron.
//!
//! lazer: osu.Game/Screens/Play/HUD/HitErrorMeters/{HitErrorMeter, BarHitErrorMeter}.cs
//!
//! Children are added (with their relative axes) before their parent gets a size, as lazer's object initializers do: a drawable that
//! has no parent yet keeps its size 1 when its axes become relative.

use super::feed::{HudJudgement, HudSetup};
use super::util::*;
use osu_judge::HitResult;
use osu_ui::*;

const JUDGEMENT_LINE_WIDTH: f32 = 14.0;
const MAX_CONCURRENT_JUDGEMENTS: usize = 50;
const CENTRE_MARKER_SIZE: f32 = 8.0;
const BAR_HEIGHT: f32 = 200.0;
const BAR_WIDTH: f32 = 2.0;
const CHEVRON_SIZE: f32 = 8.0;
const ICON_SIZE: f32 = 14.0;
/// `JudgementLineThickness` default
const JUDGEMENT_LINE_THICKNESS: f32 = 4.0;

pub struct BarHitErrorMeter {
    pub root: NodeId,
    pub inner: NodeId,
    pub colour_bars: NodeId,
    pub colour_bars_early: NodeId,
    pub colour_bars_late: NodeId,
    pub judgements: NodeId,
    pub label_early: NodeId,
    pub label_late: NodeId,
    pub arrow_container: NodeId,
    pub arrow: NodeId,
    max_hit_window: f64,
    floating_average: f64,
    /// Active `(line, circle)` pairs attached to `self.judgements`.
    active_lines: Vec<(NodeId, NodeId)>,
    /// Detached `(line, circle)` pairs waiting in the pool (lazer: `DrawablePool<JudgementLine>`).
    line_pool: Vec<(NodeId, NodeId)>,
}

impl BarHitErrorMeter {
    /// `new BarHitErrorMeter()`, loaded and with its `LoadComplete` run (so the appearance transforms start at the clock's time now).
    pub fn add(tree: &mut Tree, parent: NodeId, uprights: &mut Uprights, circulars: &mut Vec<NodeId>, setup: &HudSetup) -> BarHitErrorMeter {
        // hitWindows = HitWindows.GetAllAvailableWindows().Where(w => w.result.IsHit()): the largest window first
        let hw = setup.hit_windows;
        let windows = [(HitResult::Meh, hw.meh), (HitResult::Ok, hw.ok), (HitResult::Great, hw.great)];

        let root = composite(tree, parent, "BarHitErrorMeter");
        tree.set_auto_size_axes(root, Axes::BOTH);
        // HitErrorMeter.load: `AlwaysPresent = true`
        tree.set_always_present(root, true);

        let inner = composite(tree, root, "Container");
        let _pool = composite(tree, inner, "DrawablePool");

        // colourBars
        let colour_bars = composite(tree, inner, "Container");
        tree.set_name(colour_bars, "colour axis");
        let colour_bars_early = composite(tree, colour_bars, "Container");
        let colour_bars_late = composite(tree, colour_bars, "Container");
        // createColourBars
        let max_hit_window = windows[0].1.max(1.0);
        for bars in [colour_bars_early, colour_bars_late] {
            for (i, &(result, length)) in windows.iter().enumerate() {
                let height = (length / max_hit_window) as f32;
                add_colour_bar(tree, bars, result, height, i == 0);
            }
        }
        for (n, scale) in [(colour_bars_early, v2(1.0, -1.0)), (colour_bars_late, v2(1.0, 1.0))] {
            tree.set_anchor(n, Anchor::CENTRE);
            tree.set_origin(n, Anchor::TOP_CENTRE);
            tree.set_width(n, BAR_WIDTH);
            tree.set_relative_size_axes(n, Axes::Y);
            tree.set_alpha(n, 0.0);
            tree.set_height(n, 0.5);
            tree.set_scale(n, scale);
        }
        let judgements = composite(tree, colour_bars, "Container");
        tree.set_name(judgements, "judgements");
        tree.set_anchor(judgements, Anchor::TOP_CENTRE);
        tree.set_origin(judgements, Anchor::TOP_CENTRE);
        tree.set_relative_size_axes(judgements, Axes::Y);
        tree.set_width(judgements, JUDGEMENT_LINE_WIDTH);
        let label_early = uprights.add(tree, colour_bars, ScaleMode::Vertical, 1.0);
        tree.set_auto_size_axes(label_early, Axes::BOTH);
        tree.set_anchor(label_early, Anchor::TOP_CENTRE);
        tree.set_origin(label_early, Anchor::CENTRE);
        tree.set_y(label_early, -10.0);
        let label_late = uprights.add(tree, colour_bars, ScaleMode::Vertical, 1.0);
        tree.set_auto_size_axes(label_late, Axes::BOTH);
        tree.set_anchor(label_late, Anchor::BOTTOM_CENTRE);
        tree.set_origin(label_late, Anchor::CENTRE);
        tree.set_y(label_late, 10.0);
        tree.set_x(colour_bars, CHEVRON_SIZE);
        tree.set_anchor(colour_bars, Anchor::CENTRE_LEFT);
        tree.set_origin(colour_bars, Anchor::CENTRE_LEFT);
        tree.set_width(colour_bars, JUDGEMENT_LINE_WIDTH);
        tree.set_relative_size_axes(colour_bars, Axes::Y);

        // arrowContainer
        let arrow_container = composite(tree, inner, "Container");
        tree.set_name(arrow_container, "average chevron");
        let arrow = sprite_icon(tree, arrow_container, CHEVRON_SIZE, Icon::ChevronRight);
        tree.set_anchor(arrow, Anchor::TOP_CENTRE);
        tree.set_origin(arrow, Anchor::CENTRE);
        tree.set_relative_position_axes(arrow, Axes::Y);
        tree.set_y(arrow, 0.5);
        tree.set_anchor(arrow_container, Anchor::CENTRE_LEFT);
        tree.set_origin(arrow_container, Anchor::CENTRE_RIGHT);
        tree.set_width(arrow_container, CHEVRON_SIZE);
        tree.set_x(arrow_container, CHEVRON_SIZE);
        tree.set_relative_size_axes(arrow_container, Axes::Y);
        tree.set_alpha(arrow_container, 0.0);
        tree.set_scale(arrow_container, v2(0.0, 1.0));

        tree.set_auto_size_axes(inner, Axes::X);
        tree.set_height(inner, BAR_HEIGHT);
        tree.set_margin(inner, MarginPadding::all(2.0));

        // LoadComplete
        tree.set_height(colour_bars, 0.0);
        tree.apply_op(colour_bars, Op::ResizeHeightTo { height: 1.0, duration: 800.0, easing: Easing::OutQuint });
        // recreateCentreMarker(Circle)
        let great = colour_for_hit_result(HitResult::Great);
        for (name, colour, size, depth) in [("middle marker behind", great, CENTRE_MARKER_SIZE, f32::MAX), ("middle marker in front", darken(great, 0.3), CENTRE_MARKER_SIZE / 2.0, f32::MIN)] {
            let d = circle(tree, colour_bars, circulars);
            tree.set_name(d, name);
            tree.set_colour(d, col(colour));
            tree.set_anchor(d, Anchor::CENTRE);
            tree.set_origin(d, Anchor::CENTRE);
            tree.change_child_depth(d, depth);
            tree.set_size(d, v2(size, size));
            let s = tree.apply_op(d, Op::FadeInFromZero { duration: 500.0, easing: Easing::OutQuint });
            tree.seq_append_op(s, Op::ScaleTo { scale: v2(0.0, 0.0), duration: 0.0, easing: Easing::None });
            tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 1000.0, easing: Easing::OutElasticHalf });
        }
        // recreateLabels(Icons)
        for (l, icon) in [(label_early, Icon::Hare), (label_late, Icon::Tortoise)] {
            sprite_icon(tree, l, ICON_SIZE, icon);
            tree.apply_op(l, Op::FadeInFromZero { duration: 500.0, easing: Easing::None });
        }
        // ColourBarVisibility
        for n in [colour_bars_early, colour_bars_late] {
            tree.apply_op(n, Op::FadeTo { alpha: 1.0, duration: 500.0, easing: Easing::OutQuint });
        }
        // ShowMovingAverage, delayed 450 ms for the initial appearance
        tree.begin_delayed_sequence(arrow_container, 450.0, false);
        tree.apply_op(arrow_container, Op::FadeTo { alpha: 1.0, duration: 250.0, easing: Easing::OutQuint });
        tree.apply_op(arrow_container, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 250.0, easing: Easing::OutQuint });
        tree.end_delayed_sequence(arrow_container, 450.0, false);

        BarHitErrorMeter { root, inner, colour_bars, colour_bars_early, colour_bars_late, judgements, label_early, label_late, arrow_container, arrow, max_hit_window, floating_average: 0.0, active_lines: Vec::new(), line_pool: Vec::new() }
    }

    /// Disposes detached pooled `JudgementLine` subtrees when the HUD is torn down while its `Tree` lives on.
    pub fn dispose_pools(&mut self, tree: &mut Tree) {
        for (line, _) in self.line_pool.drain(..) {
            tree.dispose(line);
        }
    }

    /// The judgements of this frame (`Schedule(() => OnNewJudgement(j))`, run at the meter's next update).
    pub fn update(&mut self, tree: &mut Tree, now: f64, results: &[HudJudgement]) {
        for j in results {
            self.on_new_judgement(tree, now, j);
        }
    }

    // lazer: BarHitErrorMeter.OnNewJudgement
    fn on_new_judgement(&mut self, tree: &mut Tree, now: f64, j: &HudJudgement) {
        const ARROW_MOVE_DURATION: f64 = 800.0;
        if !j.result.is_hit() || !j.has_hit_window {
            return;
        }
        if !j.result.is_scorable() || j.result.is_bonus() {
            return;
        }
        if tree.node(self.judgements).children.len() > MAX_CONCURRENT_JUDGEMENTS {
            const QUICK_FADE_TIME: f64 = 100.0;
            let old = tree.node(self.judgements).children.iter().copied().find(|&c| tree.node(c).lifetime_end > now + QUICK_FADE_TIME * 1.1);
            if let Some(old) = old {
                tree.clear_transforms(old, None);
                let s = tree.apply_op(old, Op::FadeOut { duration: QUICK_FADE_TIME, easing: Easing::None });
                tree.seq_append_op(s, Op::Expire { calculate_lifetime_start: false });
            }
        }
        self.add_judgement_line(tree, j);
        self.floating_average = self.floating_average * 0.9 + j.time_offset * 0.1;
        let y = self.relative_judgement_position(self.floating_average);
        tree.apply_op(self.arrow, Op::MoveToY { y, duration: ARROW_MOVE_DURATION, easing: Easing::OutQuint });
    }

    // lazer: BarHitErrorMeter.getRelativeJudgementPosition
    fn relative_judgement_position(&self, value: f64) -> f32 {
        (((value / self.max_hit_window) as f32 + 1.0) / 2.0).clamp(0.0, 1.0)
    }

    // lazer: BarHitErrorMeter.JudgementLine (DrawablePool<JudgementLine>, PrepareForUse, the pool's setup action)
    fn add_judgement_line(&mut self, tree: &mut Tree, j: &HudJudgement) -> NodeId {
        const FADE_IN: f64 = 100.0;
        const FADE_OUT: f64 = 5000.0;
        let (line, c) = match self.line_pool.pop() {
            Some(pair) => pair,
            None => {
                let line = tree.new_detached(Kind::Container);
                tree.set_type_name(line, "JudgementLine");
                tree.set_remove_when_not_alive(line, false);
                // the circle child is built (relative) before the line has a size
                let c = tree.add(line, Kind::Container);
                tree.set_type_name(c, "Circle");
                tree.set_masking(c, true);
                let b = tree.add(c, Kind::Box);
                tree.set_relative_size_axes(b, Axes::BOTH);
                tree.set_relative_size_axes(c, Axes::BOTH);
                tree.set_relative_size_axes(line, Axes::X);
                tree.set_relative_position_axes(line, Axes::Y);
                tree.set_blending(line, BlendingParameters::ADDITIVE);
                tree.set_origin(line, Anchor::CENTRE);
                tree.set_anchor(line, Anchor::TOP_CENTRE);
                // LoadComplete: `Height = thickness`
                tree.set_height(line, JUDGEMENT_LINE_THICKNESS);
                tree.load_now(line);
                (line, c)
            }
        };
        tree.set_lifetime(line, f64::MIN, f64::MAX);
        tree.attach(self.judgements, line);
        // PrepareForUse: `Alpha = 0; Width = 0`
        tree.set_alpha(line, 0.0);
        tree.set_width(line, 0.0);
        let s = tree.apply_op(line, Op::FadeTo { alpha: 0.6, duration: FADE_IN, easing: Easing::OutQuint });
        let s = tree.seq_append_op(s, Op::ResizeWidthTo { width: 1.0, duration: FADE_IN, easing: Easing::OutQuint });
        let s = tree.seq_then(s, 0.0);
        let s = tree.seq_append_op(s, Op::FadeOut { duration: FADE_OUT, easing: Easing::None });
        let s = tree.seq_append_op(s, Op::ResizeWidthTo { width: 0.0, duration: FADE_OUT, easing: Easing::InQuint });
        tree.seq_append_op(s, Op::Expire { calculate_lifetime_start: false });
        // the pool's setup: `Y = ...; Colour = ...` and `judgementsContainer.Add`
        tree.set_y(line, self.relative_judgement_position(j.time_offset));
        tree.set_colour(line, col(colour_for_hit_result(j.result)));
        self.active_lines.push((line, c));
        line
    }

    /// After the layout: returns expired `JudgementLine`s to the pool and runs `CircularContainer.Update` on active ones.
    pub fn post_update(&mut self, tree: &mut Tree, now: f64) {
        let mut i = 0;
        while i < self.active_lines.len() {
            let (line, c) = self.active_lines[i];
            let node = tree.node(line);
            if !node.is_alive && node.lifetime_end != f64::MAX && now >= node.lifetime_end {
                self.active_lines.remove(i);
                tree.detach(line);
                tree.clear_transforms_after(line, f64::MIN, true, None);
                tree.set_lifetime(line, f64::MIN, f64::MAX);
                self.line_pool.push((line, c));
            } else {
                update_circulars(tree, &[c]);
                i += 1;
            }
        }
    }
}

// lazer: BarHitErrorMeter.createColourBars.createColourBar
fn add_colour_bar(tree: &mut Tree, parent: NodeId, result: HitResult, height: f32, require_gradient: bool) {
    let colour = colour_for_hit_result(result);
    if require_gradient {
        // the first bar needs gradient rendering
        const GRADIENT_START: f32 = 0.8;
        let c = composite(tree, parent, "Container");
        let b1 = box_node(tree, c);
        fill_parent(tree, b1);
        tree.set_colour(b1, col(colour));
        tree.set_height(b1, height * GRADIENT_START);
        let b2 = box_node(tree, c);
        fill_parent(tree, b2);
        tree.set_relative_position_axes(b2, Axes::BOTH);
        tree.set_colour(b2, ColourInfo::gradient_vertical(SrgbColour(colour), SrgbColour(with_alpha(colour, 0.0))));
        tree.set_y(b2, GRADIENT_START);
        tree.set_height(b2, height * (1.0 - GRADIENT_START));
        fill_parent(tree, c);
    } else {
        let b = box_node(tree, parent);
        fill_parent(tree, b);
        tree.set_colour(b, col(colour));
        tree.set_height(b, height);
    }
}
