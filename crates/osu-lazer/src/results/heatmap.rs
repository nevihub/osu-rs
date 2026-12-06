//! `AccuracyHeatmap`: where on their circles the player hit, relative to the movement that led to each circle.
//!
//! lazer: osu.Game.Rulesets.Osu/Statistics/AccuracyHeatmap.cs AccuracyHeatmap (`load`, `AddPoint`, `FindRelativeHitPosition`, `GridPoint`,
//! `HitPoint.Update`, `MissPoint.Update`), osu.Game.Rulesets.Osu/OsuRuleset.cs CreateStatisticsForScore.
//!
//! PROVEN: `FindRelativeHitPosition` against lazer (`tests/it/results_slice.rs`, golden `reference/golden/heatmap.json`, oracle command
//! `heatmap`). The tree with hit events is compared with the oracle's `ui-tree results` in `tests/it/results_slice.rs` (see there for what
//! is compared). The grid binning and the point colours are STRONG (read in the source).
//!
//! shortcut: a point nobody hit has `IsPresent == false` in lazer (`Count > 0`); the tree has no per-node presence override, so such a
//! point is kept at alpha 0 instead (it draws nothing either way; its node is where lazer has one). Upgrade with a presence override in osu-ui.
//! shortcut: the points get their alpha and colour when the heatmap is built, where lazer sets them in `Update` (the same values, one frame later).

use super::data::{HitEvent, ResultsScore};
use super::util::*;
use crate::hud::textures::{icon, Icon};
use crate::hud::util::{circle, update_circulars};
use crate::text::init_osu_sprite_text;
use osu_core::Vec2 as CoreVec2;
use osu_ui::easing::Easing as Ease;
use osu_ui::grid::Dimension;
use osu_ui::*;

/// Size of the inner circle containing the "hit" points, relative to the size of the heatmap.
const INNER_PORTION: f32 = 0.8;
/// Number of rows/columns of points.
const POINTS_PER_DIMENSION: usize = 33;
const ROTATION: f32 = 45.0;
const LINE_THICKNESS: f32 = 2.0;
const LINE_EXTENSION: f32 = 0.2;

/// `AccuracyHeatmap.FindRelativeHitPosition`: the position of a hit relative to the movement from `previous` to `next`, in object radii.
// lazer: AccuracyHeatmap.FindRelativeHitPosition
pub fn find_relative_hit_position(previous: CoreVec2, next: CoreVec2, hit: CoreVec2, object_radius: f32, rotation: f32) -> CoreVec2 {
    // Angle between the end point and the hit point, and between the end point and the start point.
    let angle1 = f64::from(next.y - hit.y).atan2(f64::from(hit.x - next.x));
    let angle2 = f64::from(next.y - previous.y).atan2(f64::from(previous.x - next.x));
    let final_angle = angle2 - angle1;
    // Distance between the hit point and the end point.
    let dx = hit.x - next.x;
    let dy = hit.y - next.y;
    let normalised_distance = (dx * dx + dy * dy).sqrt() / object_radius;
    let rotated_angle = final_angle - f64::from(rotation.to_radians());
    CoreVec2::new(-normalised_distance * (rotated_angle.cos() as f32), -normalised_distance * (rotated_angle.sin() as f32))
}

/// What `build` made that needs a per-frame update (the corner radii of the circles).
pub struct Heatmap {
    pub root: NodeId,
    circulars: Vec<NodeId>,
}

impl Heatmap {
    /// `CircularContainer.Update` of the heatmap's circles.
    pub fn update(&mut self, tree: &mut Tree) {
        update_circulars(tree, &self.circulars);
    }
}

#[derive(Clone, Copy, Default)]
struct Cell {
    count: u32,
}

/// `new AccuracyHeatmap(score, playableBeatmap) { RelativeSizeAxes = X, Height = 150 + 15 + FONT_SIZE * 2 }`.
pub fn build(tree: &mut Tree, parent: NodeId, score: &ResultsScore) -> Heatmap {
    let root = class(tree, parent, "AccuracyHeatmap");
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_height(root, 150.0 + 15.0 + super::stat_items::FONT_SIZE * 2.0);
    let mut circulars = Vec::new();

    let fit = class(tree, root, "Container");
    centre(tree, fit);
    rel_both(tree, fit);
    tree.set_fill_mode(fit, FillMode::Fit);

    let drawing = class(tree, fit, "Container");
    rel_both(tree, drawing);

    // the inner circle
    let inner = class(tree, drawing, "CircularContainer");
    centre(tree, inner);
    rel_both(tree, inner);
    tree.set_size(inner, v2(INNER_PORTION, INNER_PORTION));
    tree.set_masking(inner, true);
    tree.set_border_thickness(inner, LINE_THICKNESS);
    tree.set_border_colour(inner, col(Color4::WHITE));
    circulars.push(inner);
    let b = fill_box(tree, inner);
    tree.set_colour(b, col(hex("#202624")));

    // the axes and their labels, rotated by 45 degrees
    let rotated = class(tree, drawing, "Container");
    rel_both(tree, rotated);
    tree.set_padding(rotated, MarginPadding::all(1.0));
    centre(tree, rotated);
    tree.set_rotation(rotated, ROTATION);
    let axes = class(tree, rotated, "Container");
    rel_both(tree, axes);
    let line = |tree: &mut Tree, circulars: &mut Vec<NodeId>, alpha: f32, rotation: f32| {
        let c = circle(tree, axes, circulars);
        centre(tree, c);
        tree.set_relative_size_axes(c, Axes::Y);
        tree.set_size(c, v2(LINE_THICKNESS, INNER_PORTION + LINE_EXTENSION));
        tree.set_rotation(c, rotation);
        tree.set_alpha(c, alpha);
    };
    line(tree, &mut circulars, 0.6, -ROTATION * 2.0);
    line(tree, &mut circulars, 1.0, 0.0);
    for (label, origin, y) in [("Overshoot", Anchor::BOTTOM_LEFT, -(INNER_PORTION + LINE_EXTENSION) / 2.0), ("Undershoot", Anchor::TOP_RIGHT, (INNER_PORTION + LINE_EXTENSION) / 2.0)] {
        let t = tree.add(axes, Kind::Text);
        init_osu_sprite_text(tree, t);
        tree.set_font(t, default_font(12.0, FontWeight::Regular));
        tree.set_text(t, label);
        tree.set_anchor(t, Anchor::CENTRE);
        tree.set_origin(t, origin);
        tree.set_padding(t, MarginPadding::all(2.0));
        tree.set_rotation(t, -ROTATION);
        tree.set_relative_position_axes(t, Axes::BOTH);
        tree.set_y(t, y);
    }
    for rotation in [45.0, -45.0] {
        let c = circle(tree, axes, &mut circulars);
        tree.set_anchor(c, Anchor::CENTRE);
        tree.set_origin(c, Anchor::TOP_CENTRE);
        tree.set_relative_position_axes(c, Axes::BOTH);
        tree.set_y(c, -(INNER_PORTION + LINE_EXTENSION) / 2.0);
        tree.set_margin(c, MarginPadding::all(-LINE_THICKNESS / 2.0));
        tree.set_size(c, v2(LINE_THICKNESS, 10.0));
        tree.set_rotation(c, rotation);
    }

    // bufferedGrid > pointGrid
    let buffered = class(tree, fit, "BufferedContainer");
    rel_both(tree, buffered);
    tree.set_buffered(buffered, Some(Buffered { cached: true, background_colour: with_alpha(hex("#202624"), 0.0), ..Buffered::default() }));
    let grid = tree.add(buffered, Kind::Grid);
    rel_both(tree, grid);
    tree.set_grid_dimensions(grid, &vec![Dimension::DISTRIBUTED; POINTS_PER_DIMENSION], &vec![Dimension::DISTRIBUTED; POINTS_PER_DIMENSION]);

    // the counts of the events (`AddPoint`)
    let mut cells = vec![vec![Cell::default(); POINTS_PER_DIMENSION]; POINTS_PER_DIMENSION];
    let mut peak = 0u32;
    if !score.hit_events.is_empty() {
        let radius = osu_core::OBJECT_RADIUS * osu_core::calculate_scale_from_circle_size(score.circle_size, true);
        for e in score.hit_events.iter().filter(|e| e.timed) {
            if let Some(count) = add_point(&mut cells, e, radius) {
                peak = peak.max(count);
            }
        }
    }

    // the points: `centre` is the middle of the grid, a point is a hit point when its centre is inside the inner circle
    let centre_v = POINTS_PER_DIMENSION as f32 / 2.0;
    let inner_radius = centre_v * INNER_PORTION;
    let base_hit = hex("#66ffcc");
    let base_miss = hex("#ff6666");
    for (r, row) in cells.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            let (dx, dy) = (c as f32 + 0.5 - centre_v, r as f32 + 0.5 - centre_v);
            let is_hit = (dx * dx + dy * dy).sqrt() <= inner_radius;
            let node = tree.add_grid_cell(grid, r, c, Kind::Container);
            rel_both(tree, node);
            let present = cell.count > 0;
            if is_hit {
                tree.set_type_name(node, "HitPoint");
                // `CircularContainer.Update` runs only while the point is present: the circle of a point nobody hit keeps `CornerRadius` 0
                let mut own = Vec::new();
                let ci = circle(tree, node, &mut own);
                rel_both(tree, ci);
                if present {
                    circulars.extend(own);
                    // HitPoint.Update
                    const LIGHTEN_CUTOFF: f32 = 0.95;
                    const NON_RELATIVE_PORTION: f32 = 0.2;
                    let n = cell.count as f32;
                    let mut amount = NON_RELATIVE_PORTION * (n / 10.0).min(1.0);
                    amount += (1.0 - NON_RELATIVE_PORTION) * (n / peak as f32);
                    let amount = Ease::OutQuint.apply(f64::from(amount.min(1.0))) as f32;
                    tree.set_alpha(node, (amount / LIGHTEN_CUTOFF).min(1.0));
                    let lighten = (amount - LIGHTEN_CUTOFF).max(0.0);
                    tree.set_colour(node, col(Color4::new((base_hit.r * (1.0 + lighten)).min(1.0), (base_hit.g * (1.0 + lighten)).min(1.0), (base_hit.b * (1.0 + lighten)).min(1.0), base_hit.a)));
                }
            } else {
                tree.set_type_name(node, "MissPoint");
                let ic = osu_ui::icons::add_sprite_icon(tree, node, icon(Icon::Times));
                rel_both(tree, ic);
                if present {
                    // MissPoint.Update
                    tree.set_alpha(node, 0.8);
                    tree.set_colour(node, col(base_miss));
                }
            }
            if !present {
                // shortcut: `IsPresent` is `Count > 0` in lazer
                tree.set_alpha(node, 0.0);
            }
        }
    }
    Heatmap { root, circulars }
}

/// `AccuracyHeatmap.AddPoint`: counts one hit in the grid. Returns the point's count, `None` when the event has no usable position.
fn add_point(cells: &mut [Vec<Cell>], e: &HitEvent, radius: f32) -> Option<u32> {
    let (last, position) = (e.last_object_end?, e.position?);
    let relative = find_relative_hit_position(last, e.object_end, position, radius, ROTATION);
    let local_centre = (POINTS_PER_DIMENSION as f32 - 1.0) / 2.0;
    let local_radius = local_centre * INNER_PORTION;
    let (x, y) = (local_centre + local_radius * relative.x, local_centre + local_radius * relative.y);
    // Find the most relevant hit point (`Math.Round` rounds half to even).
    let r = f64::from(y).round_ties_even();
    let c = f64::from(x).round_ties_even();
    let n = POINTS_PER_DIMENSION as f64;
    if r < 0.0 || r >= n || c < 0.0 || c >= n {
        return None;
    }
    let cell = &mut cells[r as usize][c as usize];
    cell.count += 1;
    Some(cell.count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hit_in_the_middle_of_the_circle_is_at_zero() {
        let p = find_relative_hit_position(CoreVec2::new(0.0, 0.0), CoreVec2::new(100.0, 0.0), CoreVec2::new(100.0, 0.0), 40.0, 45.0);
        assert_eq!((p.x, p.y), (-0.0, -0.0));
    }

    #[test]
    fn a_hit_at_the_edge_has_a_length_of_one() {
        let p = find_relative_hit_position(CoreVec2::new(0.0, 0.0), CoreVec2::new(100.0, 0.0), CoreVec2::new(100.0, 40.0), 40.0, 45.0);
        assert!(((p.x * p.x + p.y * p.y).sqrt() - 1.0).abs() < 1e-6, "{p:?}");
    }

    #[test]
    fn counting_puts_the_hit_in_the_grid() {
        let mut cells = vec![vec![Cell::default(); POINTS_PER_DIMENSION]; POINTS_PER_DIMENSION];
        let e = HitEvent {
            time_offset: 0.0,
            result: osu_judge::HitResult::Great,
            timed: true,
            gameplay_rate: 1.0,
            position: Some(CoreVec2::new(100.0, 0.0)),
            object_end: CoreVec2::new(100.0, 0.0),
            last_object_end: Some(CoreVec2::new(0.0, 0.0)),
        };
        assert_eq!(add_point(&mut cells, &e, 40.0), Some(1));
        assert_eq!(add_point(&mut cells, &e, 40.0), Some(2));
        assert_eq!(cells[16][16].count, 2);
    }
}
