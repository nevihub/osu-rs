//! Replay timeline marks (osu-rs practice tool): coloured event ticks and a filled difficulty graph
//! on the song progress bar of a watched replay.
//!
//! The bar this sits on is lazers Argon or default (Triangles) song-progress bar: both map a map
//! time to a fraction of the bar with `(time - firstHitTime) / (lastHitTime - firstHitTime)`
//! (`ArgonSongProgressBar.Update` / `DefaultSongProgressBar.Update`), and the ticks use the same
//! mapping ([`x_at`]), so the bar's own fill and the ticks agree. A click on the bar seeks with the
//! inverse mapping ([`seek_time_at_x`]), snapped to a tick within [`SEEK_SNAP_PX`] px, which read
//! back through [`x_at`] is the tick's own time. lazer has no such marks; the colours are lazer's
//! `OsuColour.ForHitResult` ones for Miss, Meh and Ok plus an orange for a slider break.
//!
//! The data is plain (`ReplayTimelineData`): the host rejudges the replay once when it loads it and
//! hands the events and the difficulty-graph points in; nothing here knows about replay files. With
//! no in-range events and no graph, [`ReplayTimeline::add`] builds no nodes at all.

use crate::colour::from_hex;
use osu_ui::*;
use osu_render::{Corners, UiQuad, UiTexture};

/// Tick width in bar pixels.
pub const TICK_WIDTH: f32 = 2.0;
/// A click this many local px from a tick's centre snaps to that tick's time.
pub const SEEK_SNAP_PX: f32 = 6.0;
/// The difficulty graph's muted fill (behind the ticks, so the ticks stay readable over it).
pub const GRAPH_COLOUR: Color4 = Color4::new(0.45, 0.52, 0.60, 0.35);

/// What happened at one moment of the replay (plain data; the host maps its own event kinds onto this).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TimelineKind {
    Miss,
    SliderBreak,
    Meh,
    Ok,
}

impl TimelineKind {
    /// lazer: `OsuColour.ForHitResult` (Miss `ed1121`, Meh `ffcc22`, Ok `88b300`); the slider
    /// break's orange is osu-rs's own (lazer's `ForHitResult` has no slider-break colour here).
    pub fn colour(self) -> Color4 {
        match self {
            TimelineKind::Miss => from_hex("ed1121"),
            TimelineKind::SliderBreak => from_hex("ff7f00"),
            TimelineKind::Meh => from_hex("ffcc22"),
            TimelineKind::Ok => from_hex("88b300"),
        }
    }
}

/// The marks of one watched replay: `(map time ms, kind)` events and `(map time ms, value 0..1)`
/// difficulty-graph points, sorted by time (the order is kept; lookups do not require it).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReplayTimelineData {
    pub events: Vec<(f64, TimelineKind)>,
    pub graph: Vec<(f64, f64)>,
}

/// The bar fraction of `time` on a bar running `start..end` (ms), `None` outside the bar (an event
/// there has no place on it) or when the bar is empty.
pub fn fraction(time: f64, start: f64, end: f64) -> Option<f64> {
    if end <= start || !time.is_finite() {
        return None;
    }
    let f = (time - start) / (end - start);
    f.is_finite().then_some(f).filter(|f| (0.0..=1.0).contains(f))
}

/// The x (px from the bar's left end) of `time` on a bar `width` px wide: the lazer progress
/// bars' `(time - first) / (last - first) * width`, `None` outside the bar.
pub fn x_at(time: f64, start: f64, end: f64, width: f32) -> Option<f32> {
    fraction(time, start, end).map(|f| f as f32 * width)
}

/// The map time at local x `x` on a bar `width` px wide running `start..end` (ms): the inverse of
/// [`x_at`], with the fraction clamped to the bar (a click just past an end seeks to that end).
pub fn time_at_x(x: f32, width: f32, start: f64, end: f64) -> Option<f64> {
    if width <= 0.0 || end <= start || !x.is_finite() {
        return None;
    }
    let f = (f64::from(x) / f64::from(width)).clamp(0.0, 1.0);
    Some(start + f * (end - start))
}

/// The seek time for a click at local x `x`: the nearest tick's own time when one is within
/// [`SEEK_SNAP_PX`] px, else [`time_at_x`].
pub fn seek_time_at_x(x: f32, width: f32, start: f64, end: f64, events: &[(f64, TimelineKind)]) -> Option<f64> {
    let mut nearest: Option<(f32, f64)> = None;
    for &(time, _) in events {
        if let Some(tick_x) = x_at(time, start, end, width) {
            let d = (tick_x - x).abs();
            if nearest.is_none_or(|(best, _)| d < best) {
                nearest = Some((d, time));
            }
        }
    }
    match nearest {
        Some((d, time)) if d <= SEEK_SNAP_PX => Some(time),
        _ => time_at_x(x, width, start, end),
    }
}

/// The filled graph's polygon for a `width` x `height` bar: one top vertex per in-range point
/// (x from [`x_at`], y = `height * (1 - value)`, the value clamped to 0..1, so the tallest point
/// reaches the top), then the two bottom corners back to the first point's x. Empty when no point
/// is in range; a single point gives its top vertex and the bottom corner under it.
pub fn graph_polygon(graph: &[(f64, f64)], start: f64, end: f64, width: f32, height: f32) -> Vec<Vec2> {
    let mut out = Vec::new();
    for &(time, value) in graph {
        if let Some(x) = x_at(time, start, end, width) {
            out.push(v2(x, height * (1.0 - value.clamp(0.0, 1.0) as f32)));
        }
    }
    if let (Some(first), Some(last)) = (out.first().copied(), out.last().copied()) {
        out.push(v2(last.x, height));
        out.push(v2(first.x, height));
    }
    out
}

fn col(c: Color4) -> ColourInfo {
    ColourInfo::from_color4(c)
}

/// The ticks and graph drawn on one progress bar, as children of the bar. [`Self::layout`] puts
/// them at the bar's current size; call it after the frame's layout (the bars' `post_update`).
pub struct ReplayTimeline {
    root: NodeId,
    graph_node: Option<NodeId>,
    ticks: Vec<(f64, TimelineKind, NodeId)>,
    graph: Vec<(f64, f64)>,
    start: f64,
    end: f64,
    tick_height: f32,
    last_size: Vec2,
    last_matrix: Option<Matrix3>,
}

impl ReplayTimeline {
    /// Builds the marks under `parent` (the progress bar), running `start..end` (ms, the bar's
    /// first and last hit times). `tick_height` 0 means the ticks fill the bar's height; `height`
    /// `Some(h)` sizes the marks `h` px tall anchored at the parent's bottom (the default bar's
    /// strip under its graph), `None` fills the parent. `None` (no nodes built) when nothing of
    /// `data` falls on the bar.
    pub fn add(tree: &mut Tree, parent: NodeId, data: &ReplayTimelineData, start: f64, end: f64, tick_height: f32, height: Option<f32>) -> Option<ReplayTimeline> {
        let events: Vec<(f64, TimelineKind)> = data.events.iter().copied().filter(|&(t, _)| fraction(t, start, end).is_some()).collect();
        let graph: Vec<(f64, f64)> = data.graph.iter().copied().filter(|&(t, v)| fraction(t, start, end).is_some() && v.is_finite()).collect();
        if events.is_empty() && graph.len() < 2 {
            return None;
        }
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, "ReplayTimeline");
        match height {
            Some(h) => {
                tree.set_anchor(root, Anchor::BOTTOM_LEFT);
                tree.set_origin(root, Anchor::BOTTOM_LEFT);
                tree.set_relative_size_axes(root, Axes::X);
                tree.set_height(root, h);
            }
            None => tree.set_relative_size_axes(root, Axes::BOTH),
        }
        let graph_node = (graph.len() >= 2).then(|| {
            let n = tree.add(root, Kind::Quads);
            tree.set_type_name(n, "ReplayTimelineGraph");
            n
        });
        let mut ticks = Vec::with_capacity(events.len());
        for (time, kind) in events {
            let n = tree.add(root, Kind::Box);
            tree.set_anchor(n, Anchor::TOP_LEFT);
            tree.set_origin(n, Anchor::TOP_LEFT);
            tree.set_size(n, v2(TICK_WIDTH, 0.0));
            tree.set_colour(n, col(kind.colour()));
            ticks.push((time, kind, n));
        }
        Some(ReplayTimeline { root, graph_node, ticks, graph, start, end, tick_height, last_size: Vec2::ZERO, last_matrix: None })
    }

    /// The marks' container node.
    pub fn root(&self) -> NodeId {
        self.root
    }

    /// The tick nodes: `(map time ms, kind, node)`, in data order.
    pub fn tick_nodes(&self) -> &[(f64, TimelineKind, NodeId)] {
        &self.ticks
    }

    /// The graph's quads node, when a graph is drawn.
    pub fn graph_node(&self) -> Option<NodeId> {
        self.graph_node
    }

    /// Puts the ticks and the graph at the root's current size. Returns whether the size changed
    /// since the last layout (the caller runs the tree again so the new places draw).
    pub fn layout(&mut self, tree: &mut Tree) -> bool {
        let size = tree.draw_size(self.root);
        if size.x <= 0.0 || size.y <= 0.0 {
            return false;
        }
        let changed = size != self.last_size;
        self.last_size = size;
        let th = if self.tick_height > 0.0 { self.tick_height.min(size.y) } else { size.y };
        for &(time, _, node) in &self.ticks {
            if let Some(x) = x_at(time, self.start, self.end, size.x) {
                tree.set_position(node, v2(x, size.y - th));
                tree.set_size(node, v2(TICK_WIDTH, th));
            }
        }
        // the quads are in window pixels: refill only when the size or the draw matrix moved
        let refill = changed || self.graph_node.is_some_and(|gn| self.last_matrix != Some(tree.draw_info(gn).matrix));
        if let Some(gn) = self.graph_node.filter(|_| refill) {
            self.last_matrix = Some(tree.draw_info(gn).matrix);
            let poly = graph_polygon(&self.graph, self.start, self.end, size.x, size.y);
            let tops = &poly[..poly.len().saturating_sub(2)];
            let di = tree.draw_info(gn);
            let ci = col(GRAPH_COLOUR);
            let corners = Corners { tl: ci.tl.0.to_array(), tr: ci.tr.0.to_array(), bl: ci.bl.0.to_array(), br: ci.br.0.to_array() };
            let quads = tree.quads_mut(gn);
            quads.clear();
            for pair in tops.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                if b.x <= a.x {
                    continue;
                }
                let at = |p: Vec2| {
                    let w = di.matrix.transform(p);
                    [w.x, w.y]
                };
                quads.push(UiQuad::new(
                    UiTexture::White,
                    Corners { tl: at(a), tr: at(b), bl: at(v2(a.x, size.y)), br: at(v2(b.x, size.y)) },
                    corners,
                ));
            }
        }
        changed
    }

    /// The seek time for a click at window pixel `p` on these marks: inside the marks' rectangle,
    /// [`seek_time_at_x`] at its local x; `None` outside or without a usable bar.
    pub fn seek_time_at(&self, tree: &Tree, window_p: Vec2) -> Option<f64> {
        let size = tree.draw_size(self.root);
        if size.x <= 0.0 || size.y <= 0.0 {
            return None;
        }
        let local = tree.to_local_space(self.root, window_p);
        if local.x < 0.0 || local.x > size.x || local.y < 0.0 || local.y > size.y {
            return None;
        }
        let events: Vec<(f64, TimelineKind)> = self.ticks.iter().map(|&(t, k, _)| (t, k)).collect();
        seek_time_at_x(local.x, size.x, self.start, self.end, &events)
    }
}
