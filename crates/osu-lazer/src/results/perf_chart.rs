//! `PerformanceBreakdownChart`: the "Performance Breakdown" item of the statistics panel.
//!
//! lazer: osu.Game/Screens/Ranking/Statistics/PerformanceBreakdownChart.cs PerformanceBreakdownChart (`load`, `setPerformance`,
//! `setTotalValues`, `createAttributeRow`), osu.Game/Graphics/UserInterface/Bar.cs Bar, SimpleStatisticTable.Spacer,
//! osu.Game/Graphics/UserInterface/LoadingSpinner.cs LoadingSpinner (with a box),
//! osu.Game/Rulesets/Difficulty/PerformanceAttributes.cs and OsuPerformanceAttributes.cs GetAttributesForDisplay.
//!
//! PROVEN for the state the oracle reaches (the oracle's made-up play has no performance: "Achieved PP" 0, "Maximum" 0, no rows): the
//! tree is compared with `ui-tree results`. The rows of a real play are STRONG (read in the source, unit tests); the numbers come from
//! `osu_pp::performance_breakdown`, PROVEN against the oracle's `perf` command.
//!
//! Timing as in lazer: the chart is built with its spinner shown (`LoadComplete`'s `spinner.Show()`), and `PerfChart::set_performance` is
//! what `computePerformance`'s continuation calls once the calculation has finished (`setPerformance`: the spinner hides, the content
//! fades in over 200 ms). A score that arrives with its breakdown gets it at once, which is what the oracle's tree shows (its made-up
//! play's calculation is done by the first frame); one that does not (`ResultsScore::breakdown_pending`) keeps the spinner until the host
//! calls `ResultsScreen::set_performance`. shortcut: with no breakdown and nothing pending the chart stays empty, where lazer spins for
//! ever (`ResultsScore::breakdown_pending`).

use super::data::PerformanceBreakdown;
use super::stat_items::FONT_SIZE;
use super::util::*;
use crate::text::init_osu_sprite_text;
use osu_ui::grid::{Dimension, GridSizeMode};
use osu_ui::*;

/// lazer: `OsuPerformanceAttributes.GetAttributesForDisplay` (after the total): the display name of each attribute.
pub const ATTRIBUTE_NAMES: [&str; 5] = ["Aim", "Speed", "Accuracy", "Flashlight Bonus", "Reading"];

/// `Math.Round(value, MidpointRounding.AwayFromZero).ToLocalisableString()`
fn rounded(v: f64) -> String {
    format!("{}", v.round())
}

/// `new LoadingSpinner(true)` hidden: a box with triangles and the spinning icon.
fn loading_spinner_with_box(tree: &mut Tree, parent: NodeId) -> NodeId {
    let s = class(tree, parent, "LoadingSpinner");
    tree.set_size(s, v2(60.0, 60.0));
    centre(tree, s);
    tree.set_alpha(s, 0.0);
    let main = class(tree, s, "Container");
    rel_both(tree, main);
    centre(tree, main);
    tree.set_scale(main, v2(0.6, 0.6));
    tree.set_masking(main, true);
    tree.set_corner_radius(main, 20.0);
    let bx = fill_box(tree, main);
    tree.set_colour(bx, col(Color4::BLACK));
    tree.set_alpha(bx, 0.7);
    let tri = class(tree, main, "TrianglesV2");
    rel_both(tree, tri);
    centre(tree, tri);
    tree.set_colour(tri, col(Color4::BLACK));
    tree.set_alpha(tri, 0.2);
    let icon = class(tree, main, "SpriteIcon");
    rel_both(tree, icon);
    tree.set_anchor(icon, Anchor::CENTRE);
    tree.set_origin(icon, Anchor::CUSTOM);
    tree.set_scale(icon, v2(0.6, 0.6));
    // its `LoadingSpinnerBeatSyncer`
    class(tree, s, "LoadingSpinnerBeatSyncer");
    s
}

/// `SimpleStatisticTable.Spacer`, built in `s`.
fn spacer_parts(tree: &mut Tree, s: NodeId) {
    tree.set_type_name(s, "Spacer");
    rel_both(tree, s);
    let circle = class(tree, s, "CircularContainer");
    tree.set_relative_size_axes(circle, Axes::Y);
    tree.set_size(circle, v2(3.0, 1.0));
    centre(tree, circle);
    tree.set_masking(circle, true);
    // `CircularContainer.Update`: `CornerRadius = min(DrawSize) / 2`, and the spacer is much taller than it is wide
    tree.set_corner_radius(circle, 1.5);
    let b = fill_box(tree, circle);
    tree.set_colour(b, col(hex("#222")));
}

/// `Bar` with `Length = length`, laid out as `createAttributeRow` does.
fn bar(tree: &mut Tree, parent: NodeId, length: f32) -> NodeId {
    let bar = class(tree, parent, "Bar");
    tree.set_relative_size_axes(bar, Axes::X);
    centre(tree, bar);
    tree.set_masking(bar, true);
    tree.set_corner_radius(bar, 2.5);
    tree.set_height(bar, 5.0);
    let background = fill_box(tree, bar);
    tree.set_colour(background, col(with_alpha(Color4::WHITE, 0.5)));
    let fill = fill_box(tree, bar);
    tree.set_width(fill, 0.0);
    tree.set_colour(fill, col(hex("#66FFCC")));
    // `Length` set: `bar.ResizeTo(new Vector2(length, 1), 250, InOutCubic)`
    tree.apply_op(fill, Op::ResizeTo { size: v2(length.clamp(0.0, 1.0), 1.0), duration: 250.0, easing: Easing::InOutCubic });
    bar
}

/// An `OsuSpriteText` in cell (`row`, `column`) of `grid`, at the font size of the statistic items.
#[allow(clippy::too_many_arguments)]
fn grid_text(tree: &mut Tree, grid: NodeId, row: usize, column: usize, s: &str, weight: FontWeight, colour: Color4, anchor: Anchor) -> NodeId {
    let t = tree.add_grid_cell(grid, row, column, Kind::Text);
    init_osu_sprite_text(tree, t);
    tree.set_font(t, default_font(FONT_SIZE, weight));
    tree.set_text(t, s);
    anchor_origin(tree, t, anchor);
    tree.set_colour(t, col(colour));
    t
}

/// The chart's drawables that `setPerformance` fills.
pub struct PerfChart {
    pub root: NodeId,
    parts: Option<Parts>,
}

struct Parts {
    spinner: NodeId,
    content: NodeId,
    chart: NodeId,
    achieved_value: NodeId,
    maximum_value: NodeId,
}

impl PerfChart {
    /// lazer: `PerformanceBreakdownChart.setPerformance`: hide the spinner, fade the content in and fill it. Does nothing for a chart built
    /// without a spinner (an unavailable breakdown) and when called a second time (the calculation finishes once).
    pub fn set_performance(&mut self, tree: &mut Tree, breakdown: &PerformanceBreakdown) {
        let Some(p) = self.parts.take() else { return };
        // computePerformance finished: setPerformance
        tree.apply_op(p.spinner, Op::FadeOut { duration: 500.0, easing: Easing::None });
        tree.apply_op(p.content, Op::FadeIn { duration: 200.0, easing: Easing::None });
        tree.set_text(p.achieved_value, &rounded(breakdown.total));
        tree.set_text(p.maximum_value, &rounded(breakdown.perfect_total));
        let rows: Vec<&(String, f64, f64)> = breakdown.attributes.iter().filter(|(_, _, perfect)| !almost_eq(*perfect, 0.0, 1e-3)).collect();
        tree.set_grid_dimensions(p.chart, &vec![Dimension::AUTO_SIZE; rows.len()], &[Dimension::AUTO_SIZE, Dimension::DISTRIBUTED, Dimension::AUTO_SIZE]);
        for (r, (name, value, perfect)) in rows.into_iter().enumerate() {
            let percentage = (value / perfect) as f32;
            grid_text(tree, p.chart, r, 0, name, FontWeight::Regular, Color4::WHITE, Anchor::CENTRE_LEFT);
            let bar_cell = tree.add_grid_cell(p.chart, r, 1, Kind::Container);
            tree.set_relative_size_axes(bar_cell, Axes::BOTH);
            tree.set_padding(bar_cell, MarginPadding { left: 10.0, right: 10.0, top: 0.0, bottom: 0.0 });
            bar(tree, bar_cell, percentage);
            grid_text(tree, p.chart, r, 2, &format!("{}%", (percentage * 100.0).round()), FontWeight::SemiBold, Color4::WHITE, Anchor::CENTRE_RIGHT);
        }
    }

    /// Whether the calculation's result is still awaited (the spinner shows).
    pub fn waiting(&self) -> bool {
        self.parts.is_some()
    }
}

/// `new PerformanceBreakdownChart(score) { RelativeSizeAxes = X, AutoSizeAxes = Y }` and its `load`. `with_spinner`: false builds the bare
/// container (a score with no calculation, see the module's shortcut). Fill it with `PerfChart::set_performance`.
pub fn build(tree: &mut Tree, parent: NodeId, with_spinner: bool) -> PerfChart {
    let root = class(tree, parent, "PerformanceBreakdownChart");
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_auto_size_axes(root, Axes::Y);

    if !with_spinner {
        return PerfChart { root, parts: None };
    }
    let spinner = loading_spinner_with_box(tree, root);
    // lazer: PerformanceBreakdownChart.LoadComplete `spinner.Show()`, LoadingSpinner.PopIn: the contents scale to 1 and the spinner
    // fades to 0.01 over 50 ms, then in over TRANSITION_DURATION (500 ms)
    let main = tree.node(spinner).children[0];
    tree.apply_op(main, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 500.0, easing: Easing::OutQuint });
    tree.apply_op(spinner, Op::FadeTo { alpha: 0.01, duration: 50.0, easing: Easing::None });
    tree.begin_delayed_sequence(spinner, 50.0, false);
    tree.apply_op(spinner, Op::FadeIn { duration: 500.0, easing: Easing::OutQuint });
    tree.end_delayed_sequence(spinner, 50.0, false);
    let content = tree.add(root, Kind::Grid);
    tree.measure_grid_once_per_frame(content);
    tree.set_alpha(content, 0.0);
    tree.set_relative_size_axes(content, Axes::X);
    tree.set_auto_size_axes(content, Axes::Y);
    anchor_origin(tree, content, Anchor::TOP_CENTRE);
    tree.set_grid_dimensions(content, &[Dimension::AUTO_SIZE], &[Dimension::DISTRIBUTED, Dimension::with_mode(GridSizeMode::Absolute, 50.0), Dimension::DISTRIBUTED]);

    let chart = tree.add_grid_cell(content, 0, 0, Kind::Grid);
    tree.set_relative_size_axes(chart, Axes::X);
    tree.set_auto_size_axes(chart, Axes::Y);
    centre(tree, chart);
    tree.set_grid_dimensions(chart, &[], &[Dimension::AUTO_SIZE, Dimension::DISTRIBUTED, Dimension::AUTO_SIZE]);

    let spacer_cell = tree.add_grid_cell(content, 0, 1, Kind::Container);
    spacer_parts(tree, spacer_cell);

    let totals = tree.add_grid_cell(content, 0, 2, Kind::Grid);
    tree.set_relative_size_axes(totals, Axes::X);
    tree.set_auto_size_axes(totals, Axes::Y);
    centre(tree, totals);
    tree.set_grid_dimensions(totals, &[Dimension::AUTO_SIZE, Dimension::AUTO_SIZE], &[Dimension::DISTRIBUTED, Dimension::AUTO_SIZE]);
    let achieved = hex("#66FFCC");
    let gray7 = gray(0.7);
    grid_text(tree, totals, 0, 0, "Achieved PP", FontWeight::Regular, achieved, Anchor::CENTRE_LEFT);
    let achieved_value = grid_text(tree, totals, 0, 1, "", FontWeight::Regular, achieved, Anchor::CENTRE_RIGHT);
    grid_text(tree, totals, 1, 0, "Maximum", FontWeight::Regular, gray7, Anchor::CENTRE_LEFT);
    // lazer's `maximumPerformance` has `Anchor = Origin = CentreLeft` (not the right side, as the achieved value)
    let maximum_value = grid_text(tree, totals, 1, 1, "", FontWeight::Regular, gray7, Anchor::CENTRE_LEFT);
    PerfChart { root, parts: Some(Parts { spinner, content, chart, achieved_value, maximum_value }) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_breakdown_has_no_loading_spinner() {
        let mut tree = Tree::new();
        let parent = tree.root();
        let chart = build(&mut tree, parent, false);
        assert!(tree.node(chart.root).children.is_empty());
        assert!(!chart.waiting());
    }

    #[test]
    fn chart_waits_with_its_spinner_until_the_performance_arrives() {
        let mut tree = Tree::new();
        let parent = tree.root();
        let mut chart = build(&mut tree, parent, true);
        assert!(chart.waiting());
        assert_eq!(tree.node(chart.root).children.len(), 2, "the spinner and the hidden content");
        chart.set_performance(&mut tree, &PerformanceBreakdown { total: 123.5, perfect_total: 200.0, attributes: vec![("Aim".into(), 50.0, 100.0), ("Flashlight Bonus".into(), 0.0, 0.0)] });
        assert!(!chart.waiting());
        // a second call changes nothing
        let nodes = tree.node_count();
        chart.set_performance(&mut tree, &PerformanceBreakdown::default());
        assert_eq!(tree.node_count(), nodes);
    }
}
