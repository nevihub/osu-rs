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
//! shortcut: the values arrive with the score (`ResultsScore::breakdown`), computed before the screen is built; lazer asks the
//! difficulty cache and the calculator in the background and shows the spinner meanwhile. A missing breakdown leaves an empty chart.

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

/// `new PerformanceBreakdownChart(score) { RelativeSizeAxes = X, AutoSizeAxes = Y }`.
pub fn build(tree: &mut Tree, parent: NodeId, breakdown: Option<&PerformanceBreakdown>) -> NodeId {
    let root = class(tree, parent, "PerformanceBreakdownChart");
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_auto_size_axes(root, Axes::Y);

    let Some(breakdown) = breakdown else { return root };
    let spinner = loading_spinner_with_box(tree, root);
    let content = tree.add(root, Kind::Grid);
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

    // computePerformance finished: setPerformance
    tree.apply_op(spinner, Op::FadeOut { duration: 500.0, easing: Easing::None });
    tree.apply_op(content, Op::FadeIn { duration: 200.0, easing: Easing::None });
    tree.set_text(achieved_value, &rounded(breakdown.total));
    tree.set_text(maximum_value, &rounded(breakdown.perfect_total));
    let rows: Vec<&(String, f64, f64)> = breakdown.attributes.iter().filter(|(_, _, perfect)| !almost_eq(*perfect, 0.0, 1e-3)).collect();
    tree.set_grid_dimensions(chart, &vec![Dimension::AUTO_SIZE; rows.len()], &[Dimension::AUTO_SIZE, Dimension::DISTRIBUTED, Dimension::AUTO_SIZE]);
    for (r, (name, value, perfect)) in rows.into_iter().enumerate() {
        let percentage = (value / perfect) as f32;
        grid_text(tree, chart, r, 0, name, FontWeight::Regular, Color4::WHITE, Anchor::CENTRE_LEFT);
        let bar_cell = tree.add_grid_cell(chart, r, 1, Kind::Container);
        tree.set_relative_size_axes(bar_cell, Axes::BOTH);
        tree.set_padding(bar_cell, MarginPadding { left: 10.0, right: 10.0, top: 0.0, bottom: 0.0 });
        bar(tree, bar_cell, percentage);
        grid_text(tree, chart, r, 2, &format!("{}%", (percentage * 100.0).round()), FontWeight::SemiBold, Color4::WHITE, Anchor::CENTRE_RIGHT);
    }
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unavailable_breakdown_has_no_loading_spinner() {
        let mut tree = Tree::new();
        let parent = tree.root();
        let chart = build(&mut tree, parent, None);
        assert!(tree.node(chart).children.is_empty());
    }
}
