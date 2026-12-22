//! The statistic items of the osu! ruleset and the container that lays them out.
//!
//! lazer: osu.Game.Rulesets.Osu/OsuRuleset.cs OsuRuleset.CreateStatisticsForScore,
//! osu.Game/Screens/Ranking/Statistics/StatisticsPanel.cs StatisticsPanel.populateStatistics (the flow of items),
//! StatisticItemContainer.cs, StatisticItemHeader.cs, StatisticItem.cs, SimpleStatisticTable.cs, SimpleStatisticItem.cs,
//! AverageHitError.cs, UnstableRate.cs, HitEventTimingDistributionGraph.cs,
//! osu.Game/Rulesets/Scoring/HitEventExtensions.cs (CalculateAverageHitError, CalculateUnstableRate).
//!
//! The "Performance Breakdown" chart is `perf_chart.rs` and the "Accuracy Heatmap" is `heatmap.rs`.
//!
//! lazer: StatisticsPanel.cs populateStatistics, ReplayDownloadButton.cs ReplayDownloadButton

use super::data::{is_basic_result, HitEvent, ResultsScore};
use super::util::*;
use super::Env;
use crate::argon::pieces::add_circle;
use crate::hud::util::{colour_for_hit_result, rgba};
use osu_judge::HitResult;
use osu_ui::grid::Dimension;
use osu_ui::*;
use std::rc::Rc;

/// `StatisticItem.FONT_SIZE`
pub const FONT_SIZE: f32 = 13.0;

/// `timing_distribution_bins`: bins on each side of the centre
const BINS: usize = 50;
const TOTAL_BINS: usize = BINS * 2 + 1;
const CENTRE_BIN: usize = BINS;
/// `axis_points`
const AXIS_POINTS: u32 = 5;
const MINIMUM_HEIGHT: f32 = 0.02;
const BAR_DURATION: f64 = 300.0;

/// The timing distribution's bin size and its bins: results with counts, in display order.
pub type Distribution = (f64, Vec<Vec<(HitResult, i32)>>);

/// What `build` made that needs a per-frame update.
pub struct Built {
    /// the flow holding the item containers
    pub flow: NodeId,
    pub graph: Option<TimingGraph>,
    pub replay: Option<(NodeId, super::buttons::AnimatedButton)>,
    pub heatmap: Option<super::heatmap::Heatmap>,
    /// the performance chart, waiting for its calculation unless the score came with it
    pub perf: super::perf_chart::PerfChart,
}

/// lazer: StatisticsPanel.populateStatistics, the part that fills `flow` for a score.
pub fn build(tree: &mut Tree, env: &mut Env, parent: NodeId, score: &ResultsScore) -> Built {
    let flow = flow(tree, parent, FillDirection::Full, Axes::Y);
    tree.set_relative_size_axes(flow, Axes::X);
    centre(tree, flow);
    let hit_events_available = !score.hit_events.is_empty();
    let timed: Vec<HitEvent> = score.hit_events.iter().copied().filter(|e| e.timed).collect();
    let mut graph = None;
    let mut heatmap = None;

    // OsuRuleset.CreateStatisticsForScore
    let content = item_container(tree, flow, "Performance Breakdown", true);
    let mut perf = super::perf_chart::build(tree, content, score.breakdown.is_some() || score.breakdown_pending);
    if let Some(b) = &score.breakdown {
        perf.set_performance(tree, b);
    }

    let mut replay = None;
    if hit_events_available {
        let content = item_container(tree, flow, "Timing Distribution", false);
        let inner = self::flow(tree, content, FillDirection::Full, Axes::Y);
        tree.set_relative_size_axes(inner, Axes::X);
        tree.set_spacing(inner, v2(15.0, 15.0));
        let circulars = env.circulars.clone();
        graph = TimingGraph::new(tree, Rc::new(move |n| circulars.add_on_draw(n)), inner, &timed, 150.0);
        simple_table(tree, inner, &timed);
        let content = item_container(tree, flow, "Accuracy Heatmap", false);
        heatmap = Some(super::heatmap::build(tree, content, score));
    }
    if !timed.iter().any(|e| e.position.is_some() && e.last_object_end.is_some()) {
        // `More statistics available after watching a replay!` and a `ReplayDownloadButton`
        let notice = self::flow(tree, flow, FillDirection::Vertical, Axes::Y);
        tree.set_relative_size_axes(notice, Axes::X);
        anchor_origin(tree, notice, Anchor::TOP_CENTRE);
        let placeholder = class(tree, notice, "MessagePlaceholder");
        tree.set_auto_size_axes(placeholder, Axes::BOTH);
        anchor_origin(tree, placeholder, Anchor::TOP_CENTRE);
        let t = text(tree, placeholder, "More statistics available after watching a replay!", default_font(FONT_SIZE, FontWeight::Medium));
        anchor_origin(tree, t, Anchor::TOP_CENTRE);
        tree.set_colour(t, col(gray_byte(0x88)));
        let (root, button) = super::buttons::replay_button_with_root(tree, env, notice, 50.0);
        tree.set_scale(root, v2(1.5, 1.5));
        anchor_origin(tree, root, Anchor::TOP_CENTRE);
        replay = Some((t, button));
    }
    Built { flow, graph, heatmap, perf, replay }
}

/// `StatisticItemContainer` of an item with `name` and the width of `full_width`. Returns the node the item's content goes in.
fn item_container(tree: &mut Tree, parent: NodeId, name: &str, full_width: bool) -> NodeId {
    let root = class(tree, parent, "StatisticItemContainer");
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_auto_size_axes(root, Axes::Y);
    tree.set_padding(root, MarginPadding::all(5.0));
    tree.set_width(root, if full_width { 1.0 } else { 0.5 });
    anchor_origin(tree, root, Anchor::TOP_CENTRE);

    let outer = container(tree, root);
    tree.set_relative_size_axes(outer, Axes::X);
    tree.set_auto_size_axes(outer, Axes::Y);
    tree.set_masking(outer, true);
    tree.set_corner_radius(outer, 20.0);
    tree.set_corner_exponent(outer, 2.5);

    let bg = fill_box(tree, outer);
    tree.set_colour(bg, vertical(with_alpha(gray(0.25), 0.8), with_alpha(gray(0.18), 0.95)));

    let pad2 = container(tree, outer);
    tree.set_relative_size_axes(pad2, Axes::X);
    tree.set_auto_size_axes(pad2, Axes::Y);
    tree.set_padding(pad2, MarginPadding::all(2.0));
    let pad15 = container(tree, pad2);
    tree.set_relative_size_axes(pad15, Axes::X);
    tree.set_auto_size_axes(pad15, Axes::Y);
    tree.set_padding(pad15, MarginPadding { top: 40.0, left: 15.0, right: 15.0, bottom: 15.0 });

    let fades = container(tree, outer);
    rel_both(tree, fades);
    let top = fill_box(tree, fades);
    tree.set_relative_size_axes(top, Axes::X);
    tree.set_size(top, v2(1.0, 30.0));
    tree.set_colour(top, vertical(gray(0.25), with_alpha(gray(0.25), 0.0)));
    let bottom = fill_box(tree, fades);
    tree.set_relative_size_axes(bottom, Axes::X);
    tree.set_size(bottom, v2(1.0, 20.0));
    anchor_origin(tree, bottom, Anchor::BOTTOM_LEFT);
    tree.set_colour(bottom, vertical(with_alpha(gray(0.18), 0.0), gray(0.18)));

    if !name.is_empty() {
        header(tree, outer, name);
    }

    // the hollow shadow container over the item
    let edge = container(tree, root);
    rel_both(tree, edge);
    tree.set_masking(edge, true);
    tree.set_corner_radius(edge, 20.0);
    tree.set_corner_exponent(edge, 2.5);
    tree.set_edge_effect(edge, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 2.0, roundness: 0.0, offset: Vec2::ZERO, colour: gray(0.18), hollow: true });
    let clear = fill_box(tree, edge);
    // `Color4.Transparent` is white with no alpha (osuTK), not black
    tree.set_colour(clear, col(with_alpha(Color4::WHITE, 0.0)));
    pad15
}

/// `StatisticItemHeader`
fn header(tree: &mut Tree, parent: NodeId, name: &str) -> NodeId {
    let root = class(tree, parent, "StatisticItemHeader");
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_auto_size_axes(root, Axes::Y);
    tree.set_margin(root, MarginPadding { left: 12.0, right: 12.0, top: 8.0, bottom: 0.0 });
    let c = container(tree, root);
    tree.set_auto_size_axes(c, Axes::BOTH);
    tree.set_margin(c, MarginPadding { bottom: 20.0, ..MarginPadding::ZERO });
    text(tree, c, name, default_font(16.0, FontWeight::Bold));
    let line = fill_box(tree, c);
    tree.set_relative_size_axes(line, Axes::X);
    tree.set_size(line, v2(1.0, 2.0));
    anchor_origin(tree, line, Anchor::BOTTOM_CENTRE);
    tree.set_origin(line, Anchor::TOP_CENTRE);
    tree.set_margin(line, MarginPadding { top: 4.0, ..MarginPadding::ZERO });
    // `colourProvider?.Highlight1 ?? #66FFCC`: the results screen provides none
    tree.set_colour(line, col(hex("#66FFCC")));
    root
}

fn vertical(top: Color4, bottom: Color4) -> ColourInfo {
    ColourInfo::gradient_vertical(SrgbColour(top), SrgbColour(bottom))
}

// ---------------------------------------------------------------------------------------------------------------------------------
// numbers

/// `HitEventExtensions.AffectsUnstableRate`: the events of objects with hit windows (a slider repeat has none) that were hit.
fn affects_unstable_rate(e: &HitEvent) -> bool {
    e.windows && e.result.is_hit()
}

/// lazer: HitEventExtensions.CalculateAverageHitError
pub fn average_hit_error(events: &[HitEvent]) -> Option<f64> {
    let offsets: Vec<f64> = events.iter().filter(|e| affects_unstable_rate(e)).map(|e| e.time_offset).collect();
    if offsets.is_empty() {
        return None;
    }
    Some(offsets.iter().sum::<f64>() / offsets.len() as f64)
}

/// lazer: HitEventExtensions.CalculateUnstableRate (`.Result`)
pub fn unstable_rate(events: &[HitEvent]) -> Option<f64> {
    let (mut count, mut sum_of_squares, mut mean) = (0u32, 0.0f64, 0.0f64);
    for e in events {
        if !affects_unstable_rate(e) {
            continue;
        }
        count += 1;
        // division by gameplay rate accounts for `TimeOffset` scaling with the rate
        let current = e.time_offset / e.gameplay_rate;
        let next_mean = mean + (current - mean) / count as f64;
        sum_of_squares += (current - mean) * (current - next_mean);
        mean = next_mean;
    }
    if count == 0 {
        return None;
    }
    Some(10.0 * (sum_of_squares / count as f64).sqrt())
}

/// `double.ToString("N2")`: two decimals with thousands separators.
fn n2(v: f64) -> String {
    let s = format!("{:.2}", v.abs());
    let (int, frac) = s.split_once('.').unwrap_or((&s, "00"));
    let mut grouped = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    format!("{}{grouped}.{frac}", if v < 0.0 && s != "0.00" { "-" } else { "" })
}

/// `AverageHitError.DisplayValue`
fn average_hit_error_text(v: Option<f64>) -> String {
    match v {
        None => "(not available)".to_string(),
        Some(o) if o < 0.0 => format!("{} ms early", n2(o.abs())),
        Some(o) => format!("{} ms late", n2(o.abs())),
    }
}

/// `UnstableRate.DisplayValue`
fn unstable_rate_text(v: Option<f64>) -> String {
    v.map_or_else(|| "(not available)".to_string(), n2)
}

/// lazer: `new AverageHitError(hitEvents) { FontSize = size }` (the offset control's line below its graph). `events` are all the play's.
pub fn average_hit_error_item(tree: &mut Tree, parent: NodeId, events: &[HitEvent], size: f32) -> NodeId {
    simple_item_sized(tree, parent, "AverageHitError", "Average Hit Error", &average_hit_error_text(average_hit_error(events)), size)
}

/// lazer: HitEventExtensions.CalculateMedianHitError
pub fn median_hit_error(events: &[HitEvent]) -> Option<f64> {
    let mut offsets: Vec<f64> = events.iter().filter(|e| affects_unstable_rate(e)).map(|e| e.time_offset).collect();
    if offsets.is_empty() {
        return None;
    }
    offsets.sort_by(f64::total_cmp);
    let centre = offsets.len() / 2;
    // the average of the 2 central values if the length is even
    Some(if offsets.len().is_multiple_of(2) { (offsets[centre - 1] + offsets[centre]) / 2.0 } else { offsets[centre] })
}

/// lazer: `hitEvents.Count(HitEventExtensions.AffectsUnstableRate)`
pub fn count_affecting_unstable_rate(events: &[HitEvent]) -> usize {
    events.iter().filter(|e| affects_unstable_rate(e)).count()
}

/// `SimpleStatisticTable(1, [AverageHitError, UnstableRate])`
fn simple_table(tree: &mut Tree, parent: NodeId, timed: &[HitEvent]) -> NodeId {
    let root = class(tree, parent, "SimpleStatisticTable");
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_auto_size_axes(root, Axes::Y);
    let grid = tree.add(root, Kind::Grid);
    tree.measure_grid_once_per_frame(grid);
    tree.set_relative_size_axes(grid, Axes::X);
    tree.set_auto_size_axes(grid, Axes::Y);
    tree.set_grid_dimensions(grid, &[Dimension::AUTO_SIZE], &[Dimension::DISTRIBUTED]);
    let column = tree.add_grid_cell(grid, 0, 0, Kind::FillFlow);
    tree.set_relative_size_axes(column, Axes::X);
    tree.set_auto_size_axes(column, Axes::Y);
    tree.set_direction(column, FillDirection::Vertical);
    simple_item(tree, column, "AverageHitError", "Average Hit Error", &average_hit_error_text(average_hit_error(timed)));
    simple_item(tree, column, "UnstableRate", "Unstable Rate", &unstable_rate_text(unstable_rate(timed)));
    root
}

/// `SimpleStatisticItem`: a name on the left and the value on the right.
fn simple_item(tree: &mut Tree, parent: NodeId, class_name: &'static str, name: &str, value: &str) -> NodeId {
    simple_item_sized(tree, parent, class_name, name, value, FONT_SIZE)
}

/// `SimpleStatisticItem` with its `FontSize` set.
fn simple_item_sized(tree: &mut Tree, parent: NodeId, class_name: &'static str, name: &str, value: &str, size: f32) -> NodeId {
    let item = class(tree, parent, class_name);
    tree.set_relative_size_axes(item, Axes::X);
    tree.set_auto_size_axes(item, Axes::Y);
    let n = text(tree, item, name, default_font(size, FontWeight::Medium));
    anchor_origin(tree, n, Anchor::CENTRE_LEFT);
    let v = text(tree, item, value, default_font(size, FontWeight::Bold));
    anchor_origin(tree, v, Anchor::CENTRE_RIGHT);
    item
}

// ---------------------------------------------------------------------------------------------------------------------------------
// the timing distribution graph

/// `HitResultExtensions.GetIndexForOrderedDisplay` (the `[Order(n)]` of the enum).
fn display_index(r: HitResult) -> u8 {
    match r {
        HitResult::Perfect => 0,
        HitResult::Great => 1,
        HitResult::Good => 2,
        HitResult::Ok => 3,
        HitResult::Meh => 4,
        HitResult::Miss => 5,
        HitResult::LargeTickHit => 6,
        HitResult::SmallTickHit => 7,
        HitResult::SliderTailHit => 8,
        HitResult::LargeBonus => 9,
        HitResult::SmallBonus => 10,
        HitResult::LargeTickMiss => 11,
        HitResult::SmallTickMiss => 12,
        HitResult::IgnoreHit => 13,
        HitResult::IgnoreMiss => 14,
        HitResult::ComboBreak => 16,
    }
}

/// The bins of `updateDisplay` (with `hitOffset = 0`) and the bin size. `None` without events that count.
pub fn distribution(events: &[HitEvent]) -> Option<Distribution> {
    // lazer: HitEventTimingDistributionGraph..ctor, `e.Result.IsBasic() && e.Result.IsHit()`
    let events: Vec<HitEvent> = events.iter().filter(|e| e.windows && is_basic_result(e.result) && e.result.is_hit()).copied().collect();
    let bin_size = bin_size_of(&events)?;
    Some((bin_size, bins_at(&events, bin_size, 0.0)))
}

/// lazer: HitEventTimingDistributionGraph.load, the bin size (`None` without events).
fn bin_size_of(events: &[HitEvent]) -> Option<f64> {
    if events.is_empty() {
        return None;
    }
    let max = events.iter().map(|e| e.time_offset.abs()).fold(0.0f64, f64::max);
    Some((max / BINS as f64).ceil().max(1.0))
}

/// lazer: HitEventTimingDistributionGraph.updateDisplay, the bins for a `hit_offset`.
fn bins_at(events: &[HitEvent], bin_size: f64, hit_offset: f64) -> Vec<Vec<(HitResult, i32)>> {
    let mut bins: Vec<Vec<(HitResult, i32)>> = vec![Vec::new(); TOTAL_BINS];
    let mut round_up = true;
    for e in events {
        let time = e.time_offset + hit_offset;
        let mut bin_offset = time / bin_size;
        // .NET's midpoint handling is replaced by cycling between downwards and upwards rounding
        if (bin_offset - bin_offset.trunc()).abs() == 0.5 {
            bin_offset = bin_offset.trunc() + bin_offset.signum() * if round_up { 1.0 } else { 0.0 };
            round_up = !round_up;
        }
        let index = CENTRE_BIN as i64 + bin_offset.round() as i64;
        // may be out of range when applying an offset: such results are dropped
        if index >= 0 && (index as usize) < TOTAL_BINS {
            let bin = &mut bins[index as usize];
            match bin.iter_mut().find(|(r, _)| *r == e.result) {
                Some((_, n)) => *n += 1,
                None => bin.push((e.result, 1)),
            }
        }
    }
    for b in bins.iter_mut() {
        b.sort_by_key(|(r, _)| display_index(*r));
    }
    bins
}

/// What registers a `CircularContainer` of the graph with the screen's per-frame fixups.
pub type AddCircular = Rc<dyn Fn(NodeId)>;

struct Bar {
    node: NodeId,
    /// `boxOriginals` with the value each shows
    boxes: Vec<(NodeId, i32)>,
    /// `lastDrawHeight`
    last_height: Option<f32>,
    /// `offsetAdjustment`, `hasHitOffset` and `boxAdjustment`
    offset_adjustment: f32,
    has_hit_offset: bool,
    box_adjustment: Option<NodeId>,
}

/// `HitEventTimingDistributionGraph`: 101 stacked bars and an axis below.
pub struct TimingGraph {
    pub root: NodeId,
    bars: Vec<Bar>,
    max_count: f32,
    /// the events that count and `binSize`
    events: Vec<HitEvent>,
    bin_size: f64,
    /// `UpdateOffset`'s scheduled `updateDisplay`: runs on the next `update`
    pending_offset: Option<f64>,
    add_circular: AddCircular,
}

impl TimingGraph {
    /// Builds the graph under `parent`; `None` when no event counts (the graph then has no content, as in lazer: `load` returns early).
    pub fn new(tree: &mut Tree, add_circular: AddCircular, parent: NodeId, events: &[HitEvent], height: f32) -> Option<TimingGraph> {
        let root = class(tree, parent, "HitEventTimingDistributionGraph");
        tree.set_relative_size_axes(root, Axes::X);
        tree.set_height(root, height);
        let events: Vec<HitEvent> = events.iter().filter(|e| e.windows && is_basic_result(e.result) && e.result.is_hit()).copied().collect();
        let bin_size = bin_size_of(&events)?;
        let bins = bins_at(&events, bin_size, 0.0);
        let max_count = bins.iter().map(|b| b.iter().map(|(_, n)| *n).sum::<i32>()).max().unwrap_or(0) as f32;

        tree.set_padding(root, MarginPadding { left: 5.0, right: 5.0, ..MarginPadding::ZERO });
        let grid = tree.add(root, Kind::Grid);
        rel_both(tree, grid);
        tree.set_grid_dimensions(grid, &[Dimension::DISTRIBUTED, Dimension::AUTO_SIZE], &[]);
        let bar_grid = tree.add_grid_cell(grid, 0, 0, Kind::Grid);
        rel_both(tree, bar_grid);
        let columns = vec![Dimension::DISTRIBUTED; TOTAL_BINS];
        tree.set_grid_dimensions(bar_grid, &[], &columns);

        let mut bars = Vec::with_capacity(TOTAL_BINS);
        for (i, values) in bins.iter().enumerate() {
            let node = tree.add_grid_cell(bar_grid, 0, i, Kind::Container);
            tree.set_type_name(node, "Bar");
            rel_both(tree, node);
            bars.push(Bar::load(tree, &*add_circular, node, values, i == CENTRE_BIN));
        }

        let axis = tree.add_grid_cell(grid, 1, 0, Kind::Container);
        tree.set_relative_size_axes(axis, Axes::X);
        tree.set_height(axis, FONT_SIZE);
        // our axis holds one centre element and 5 points on each side
        let max_value = BINS as f64 * bin_size;
        let step = max_value / AXIS_POINTS as f64;
        let zero = text(tree, axis, "0", default_font(FONT_SIZE, FontWeight::SemiBold));
        centre(tree, zero);
        tree.set_colour(zero, col(pink()));
        tree.set_y(zero, 2.0);
        for i in 1..=AXIS_POINTS {
            let value = i as f64 * step;
            let position = if max_value == 0.0 { 0.0 } else { (value / max_value) as f32 };
            let alpha = 1.0 - position * 0.8;
            for (sign, label) in [(-1.0f32, format!("-{}", value.round() as i64)), (1.0, format!("+{}", value.round() as i64))] {
                let t = text(tree, axis, &label, default_font(FONT_SIZE, FontWeight::SemiBold));
                centre(tree, t);
                tree.set_relative_position_axes(t, Axes::X);
                tree.set_x(t, sign * position / 2.0);
                tree.set_alpha(t, alpha);
            }
        }
        Some(TimingGraph { root, bars, max_count, events, bin_size, pending_offset: None, add_circular })
    }

    /// Once per frame: a bar animates to its values when it first has a height (`LoadComplete`), and jumps to them when its height
    /// changes (`OnInvalidate`).
    pub fn update(&mut self, tree: &mut Tree) {
        let max = self.max_count;
        for bar in self.bars.iter_mut() {
            if !tree.node(bar.node).loaded() {
                continue;
            }
            let height = tree.draw_size(bar.node).y;
            match bar.last_height {
                None => {
                    bar.update_metrics(tree, max, height, true);
                    bar.last_height = Some(height);
                }
                Some(last) if last != height => {
                    bar.update_metrics(tree, max, height, false);
                    bar.last_height = Some(height);
                }
                _ => {}
            }
        }
        if let Some(offset) = self.pending_offset
            && self.bars.iter().all(|b| b.last_height.is_some())
        {
            self.pending_offset = None;
            self.update_display(tree, offset);
        }
    }

    /// lazer: HitEventTimingDistributionGraph.UpdateOffset (the display is redone on the next `update`).
    pub fn update_offset(&mut self, hit_offset: f64) {
        self.pending_offset = Some(hit_offset);
    }

    /// lazer: HitEventTimingDistributionGraph.updateDisplay, once the bars exist: each bar shows the shifted count in red.
    fn update_display(&mut self, tree: &mut Tree, hit_offset: f64) {
        let bins = bins_at(&self.events, self.bin_size, hit_offset);
        let max = self.max_count;
        // `!Precision.AlmostEquals(hitOffset, 0)`
        let has_hit_offset = hit_offset.abs() > 1e-3;
        for (bar, bin) in self.bars.iter_mut().zip(bins) {
            let adjustment = bin.iter().map(|(_, n)| *n).sum::<i32>() as f32;
            bar.update_offset(tree, &*self.add_circular, adjustment, has_hit_offset);
            let height = bar.last_height.unwrap_or(0.0);
            bar.update_metrics(tree, max, height, true);
            bar.last_height = Some(tree.draw_size(bar.node).y);
        }
    }
}

fn pink() -> Color4 {
    rgba(255, 192, 203, 255)
}

/// `new Circle { Depth = depth }`: `argon::pieces::add_circle` with a depth.
fn add_circle_with_depth(tree: &mut Tree, parent: NodeId, circulars: &mut Vec<NodeId>, depth: f32) -> NodeId {
    let c = tree.add_with_depth(parent, Kind::Container, depth);
    tree.set_type_name(c, "Circle");
    tree.set_masking(c, true);
    let b = tree.add(c, Kind::Box);
    tree.set_relative_size_axes(b, Axes::BOTH);
    circulars.push(c);
    c
}

impl Bar {
    /// `Bar.load`
    fn load(tree: &mut Tree, add_circular: &dyn Fn(NodeId), node: NodeId, values: &[(HitResult, i32)], is_centre: bool) -> Bar {
        let mut circles = Vec::new();
        let mut boxes = Vec::new();
        let mut make = |tree: &mut Tree, colour: Color4, value: i32| {
            let c = add_circle(tree, node, &mut circles);
            // the box child was added before the circle got its relative size
            rel_both(tree, c);
            anchor_origin(tree, c, Anchor::BOTTOM_CENTRE);
            tree.set_colour(c, col(colour));
            tree.set_height(c, 0.0);
            boxes.push((c, value));
        };
        if values.is_empty() {
            // a bin with no value draws a grey dot instead
            make(tree, if is_centre { Color4::WHITE } else { rgba(128, 128, 128, 255) }, 0);
        } else {
            // the stack is drawn from the back to the front, so the children are added in the opposite order
            for (i, &(r, n)) in values.iter().enumerate().rev() {
                make(tree, if is_centre && i == 0 { Color4::WHITE } else { colour_for_hit_result(r) }, n);
            }
            boxes.reverse();
        }
        if is_centre {
            // Depth = float.MinValue: drawn in front of the bars (and after the circle UpdateOffset adds later)
            let line = add_circle_with_depth(tree, node, &mut circles, f32::MIN);
            tree.set_relative_size_axes(line, Axes::X);
            anchor_origin(tree, line, Anchor::TOP_CENTRE);
            tree.set_origin(line, Anchor::BOTTOM_CENTRE);
            tree.set_colour(line, col(pink()));
            tree.set_size(line, v2(1.0, 4.0));
            tree.set_y(line, -1.0);
            let line = add_circle_with_depth(tree, node, &mut circles, f32::MIN);
            tree.set_relative_size_axes(line, Axes::X);
            anchor_origin(tree, line, Anchor::BOTTOM_CENTRE);
            tree.set_origin(line, Anchor::TOP_CENTRE);
            tree.set_colour(line, col(pink()));
            tree.set_size(line, v2(1.0, 4.0));
        }
        for c in circles {
            add_circular(c);
        }
        Bar { node, boxes, last_height: None, offset_adjustment: values.iter().map(|(_, n)| *n).sum::<i32>() as f32, has_hit_offset: false, box_adjustment: None }
    }

    /// lazer: HitEventTimingDistributionGraph.Bar.UpdateOffset
    fn update_offset(&mut self, tree: &mut Tree, add_circular: &dyn Fn(NodeId), adjustment: f32, has_hit_offset: bool) {
        if self.box_adjustment.is_none() {
            let mut circles = Vec::new();
            let c = add_circle(tree, self.node, &mut circles);
            rel_both(tree, c);
            anchor_origin(tree, c, Anchor::BOTTOM_CENTRE);
            tree.set_colour(c, col(Color4::new(1.0, 0.0, 0.0, 1.0)));
            tree.set_blending(c, BlendingParameters::ADDITIVE);
            tree.set_alpha(c, 0.6);
            tree.set_height(c, 0.0);
            for c in circles {
                add_circular(c);
            }
            self.box_adjustment = Some(c);
        }
        self.offset_adjustment = adjustment;
        self.has_hit_offset = has_hit_offset;
    }

    /// `Bar.updateMetrics`
    fn update_metrics(&self, tree: &mut Tree, max: f32, bounding_height: f32, animate: bool) {
        let mut offset_value = 0.0f32;
        for &(b, value) in &self.boxes {
            tree.apply_op(b, Op::MoveToY { y: offset_for_value(max, offset_value) * bounding_height, duration: BAR_DURATION, easing: Easing::OutQuint });
            tree.apply_op(b, Op::ResizeHeightTo { height: height_for_value(max, value as f32), duration: BAR_DURATION, easing: Easing::OutQuint });
            offset_value -= value as f32;
        }
        if let Some(adj) = self.box_adjustment {
            // drawAdjustmentBar
            tree.apply_op(adj, Op::ResizeHeightTo { height: height_for_value(max, self.offset_adjustment), duration: BAR_DURATION, easing: Easing::OutQuint });
            tree.apply_op(adj, Op::FadeTo { alpha: if self.has_hit_offset { 1.0 } else { 0.0 }, duration: BAR_DURATION, easing: Easing::OutQuint });
        }
        if !animate {
            for &(b, _) in &self.boxes {
                tree.finish_transforms(b, None);
            }
            if let Some(adj) = self.box_adjustment {
                tree.finish_transforms(adj, None);
            }
        }
    }
}

/// `offsetForValue`
fn offset_for_value(max: f32, value: f32) -> f32 {
    if max == 0.0 {
        0.0
    } else {
        (1.0 - MINIMUM_HEIGHT) * value / max
    }
}

/// `heightForValue`
fn height_for_value(max: f32, value: f32) -> f32 {
    MINIMUM_HEIGHT + offset_for_value(max, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(offset: f64, result: HitResult) -> HitEvent {
        HitEvent { time_offset: offset, result, timed: true, windows: true, gameplay_rate: 1.0, position: None, object_end: osu_core::Vec2::ZERO, last_object_end: None }
    }

    #[test]
    fn average_and_unstable_rate() {
        let events = [ev(-10.0, HitResult::Great), ev(10.0, HitResult::Great), ev(30.0, HitResult::Ok), ev(0.0, HitResult::Miss)];
        // the miss does not count: mean 10, variance (400 + 0 + 400) / 3
        assert_eq!(average_hit_error(&events), Some(10.0));
        let ur = unstable_rate(&events).unwrap();
        assert!((ur - 10.0 * (800.0f64 / 3.0).sqrt()).abs() < 1e-9, "{ur}");
        assert_eq!(unstable_rate(&[]), None);
        assert_eq!(average_hit_error(&[ev(0.0, HitResult::Miss)]), None);
    }

    #[test]
    fn unstable_rate_divides_by_the_rate() {
        let mut a = ev(10.0, HitResult::Great);
        let mut b = ev(-10.0, HitResult::Great);
        a.gameplay_rate = 1.5;
        b.gameplay_rate = 1.5;
        let plain = unstable_rate(&[ev(10.0, HitResult::Great), ev(-10.0, HitResult::Great)]).unwrap();
        assert!((unstable_rate(&[a, b]).unwrap() - plain / 1.5).abs() < 1e-9);
    }

    #[test]
    fn texts() {
        assert_eq!(n2(1234.5), "1,234.50");
        assert_eq!(average_hit_error_text(Some(-3.456)), "3.46 ms early");
        assert_eq!(average_hit_error_text(Some(0.0)), "0.00 ms late");
        assert_eq!(average_hit_error_text(None), "(not available)");
        assert_eq!(unstable_rate_text(Some(88.0)), "88.00");
    }

    #[test]
    fn bins_cycle_midpoints_and_sort_by_display_order() {
        // bin size: ceil(100 / 50) = 2; offsets 1 and -1 sit on the .5 midpoints and go to opposite neighbours in turn
        let events = [ev(100.0, HitResult::Meh), ev(1.0, HitResult::Great), ev(1.0, HitResult::Great), ev(0.0, HitResult::Ok), ev(0.0, HitResult::Great)];
        let (size, bins) = distribution(&events).unwrap();
        assert_eq!(size, 2.0);
        assert_eq!(bins.len(), TOTAL_BINS);
        assert_eq!(bins[CENTRE_BIN + 50], vec![(HitResult::Meh, 1)]);
        // the first midpoint rounds up (bin +1), the second down (bin 0)
        assert_eq!(bins[CENTRE_BIN + 1], vec![(HitResult::Great, 1)]);
        assert_eq!(bins[CENTRE_BIN], vec![(HitResult::Great, 2), (HitResult::Ok, 1)]);
    }

    #[test]
    fn minimum_bin_size_is_one() {
        let (size, _) = distribution(&[ev(0.0, HitResult::Great)]).unwrap();
        assert_eq!(size, 1.0);
        assert!(distribution(&[ev(5.0, HitResult::Miss)]).is_none());
    }
}
