//! lazer's `SegmentedGraph<T>` (osu.Game/Graphics/UserInterface/SegmentedGraph.cs): a drawable that draws one quad per segment, a
//! run of values at or above a tier. It has no children; its segments are on the node (`Node::segmented`, a container node with
//! no children, so the tree shape is the oracle's) and `emit.rs` draws them where the framework's draw node does.

use crate::colour::{ColourInfo, DrawColourInfo};
use crate::math::*;
use crate::node::NodeId;
use crate::tree::Tree;
use osu_render::{Corners, UiQuad, UiTexture};

/// lazer: SegmentedGraph.SegmentInfo
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SegmentInfo {
    pub tier: i32,
    pub start: f32,
    pub end: f32,
}

impl SegmentInfo {
    pub fn length(&self) -> f32 {
        self.end - self.start
    }
}

/// The graph's tiers and segments (`SegmentedGraph.tierColours`, `segments`).
#[derive(Clone, Debug, Default)]
pub struct SegmentedState {
    pub tier_colours: Vec<ColourInfo>,
    pub segments: Vec<SegmentInfo>,
}

// lazer: SegmentedGraph.recalculateTiers, recalculateSegments (the values are `int`: converted to float like `Convert.ToSingle`)
pub(crate) fn segments_of(values: &[i32], tier_count: usize) -> Vec<SegmentInfo> {
    let mut segments = Vec::new();
    if values.is_empty() {
        segments.push(SegmentInfo { tier: 0, start: 0.0, end: 1.0 });
        return segments;
    }
    let mut floats: Vec<f32> = values.iter().map(|&v| v as f32).collect();
    let min = floats.iter().copied().fold(f32::INFINITY, f32::min);
    if min < 0.0 {
        for f in &mut floats {
            *f += min.abs();
        }
    }
    let max = floats.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    // `(int)Math.Floor(v * tierCount)`; a NaN (0 / 0) converts to int.MinValue on x86 and is below every tier
    let tiers: Vec<i32> = floats.iter().map(|&f| (f / max * tier_count as f32).floor() as i32).collect();
    let mut pending: Vec<Option<f32>> = vec![None; tier_count];
    let n = tiers.len();
    for (i, &t) in tiers.iter().enumerate() {
        let at = i as f32 * 1.0 / n as f32;
        for (tier, p) in pending.iter_mut().enumerate() {
            if t >= tier as i32 {
                if p.is_none() {
                    *p = Some(at.clamp(0.0, 1.0));
                }
            } else if let Some(start) = p.take() {
                segments.push(SegmentInfo { tier: tier as i32, start, end: at.clamp(0.0, 1.0) });
            }
        }
    }
    for (tier, p) in pending.iter().enumerate() {
        if let Some(start) = *p {
            segments.push(SegmentInfo { tier: tier as i32, start, end: 1.0 });
        }
    }
    segments.sort_by(|a, b| a.tier.cmp(&b.tier).then(a.start.total_cmp(&b.start)));
    segments
}

impl Tree {
    /// Makes this node a `SegmentedGraph` (`TierColours`, `Values`): the node stays a childless container; the emitter draws the segments.
    pub fn set_segmented_graph(&mut self, id: NodeId, tier_colours: &[crate::colour::SrgbColour], values: &[i32]) {
        let st = SegmentedState { tier_colours: tier_colours.iter().map(|&c| ColourInfo::single(c)).collect(), segments: segments_of(values, tier_colours.len()) };
        self.nodes[id.0 as usize].segmented = Some(Box::new(st));
        self.sync_cflags(id);
    }
}

/// framework: ColourInfo.Interpolate(Quad)
fn interpolate_quad(c: &ColourInfo, q: &Quad) -> ColourInfo {
    if c.has_single_colour {
        return *c;
    }
    ColourInfo { tl: c.interpolate_at(q.tl), tr: c.interpolate_at(q.tr), bl: c.interpolate_at(q.bl), br: c.interpolate_at(q.br), has_single_colour: false }
}

/// lazer: SegmentedGraphDrawNode.ApplyState, Draw, getSegmentColour. `ci` is the graph's own `DrawColourInfo`; `emit` gets each quad.
pub(crate) fn draw_segments(st: &SegmentedState, draw_size: Vec2, matrix: &Matrix3, ci: &DrawColourInfo, blend: osu_render::Blend, mut emit: impl FnMut(&UiQuad)) {
    for s in &st.segments {
        if s.length() * draw_size.x <= 1.0 {
            continue;
        }
        let (x0, x1) = (s.start * draw_size.x, s.end * draw_size.x);
        let quad = Quad { tl: matrix.transform(v2(x0, 0.0)), tr: matrix.transform(v2(x1, 0.0)), bl: matrix.transform(v2(x0, draw_size.y)), br: matrix.transform(v2(x1, draw_size.y)) };
        let rel = Quad { tl: v2(s.start, 0.0), tr: v2(s.end, 0.0), bl: v2(s.start, 1.0), br: v2(s.end, 1.0) };
        let mut colour = interpolate_quad(&ci.colour, &rel);
        let tier_colour = if s.tier >= 0 { st.tier_colours[s.tier as usize] } else { ColourInfo::single(crate::colour::SrgbColour::from_vector([0.0; 4])) };
        colour.apply_child(tier_colour);
        let mut q = UiQuad::new(
            UiTexture::White,
            Corners { tl: [quad.tl.x, quad.tl.y], tr: [quad.tr.x, quad.tr.y], bl: [quad.bl.x, quad.bl.y], br: [quad.br.x, quad.br.y] },
            crate::emit::corners(&colour),
        );
        q.blend = blend;
        emit(&q);
    }
}
