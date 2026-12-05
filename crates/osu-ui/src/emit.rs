//! The per-frame walk that turns the tree into `osu_render::Scene` commands (window pixels, drawn in tree order).
//!
//! framework: osu.Framework/Graphics/Containers/CompositeDrawable.cs CompositeDrawable.UpdateSubTree / BuildDrawNodeTree (what is drawn,
//! in which order); Drawable.DrawColourInfo for the colour. Nothing here allocates once the `Scene` has grown to its working size.
//!
//! `Emitter::emit` draws from the caches `Tree::refresh` keeps (`cache.rs`): a walk over the alive, present nodes that pushes each
//! leaf's ready record. `Emitter::emit_reference` computes everything from the properties as the framework does; the two draw the
//! same (tests compare them command for command).
//!
//! What `Scene` can not draw yet (proposals for osu-render are in the crate's report): clipping to a rounded rectangle (masking),
//! border, edge effects (shadow, glow), per-corner colour gradients and sheared quads. In strict mode (`EmitOptions::strict`) the
//! walk stops with `todo!` on the first such drawable; otherwise it draws the nearest thing and counts the loss in `EmitStats`.

use crate::cache::*;
use crate::colour::{BlendFactor, DrawColourInfo};
use crate::math::*;
use crate::node::*;
use crate::tree::Tree;
use osu_render::{Align, Blend, Scene};

#[derive(Clone, Copy, Debug, Default)]
pub struct EmitOptions {
    /// Stop with `todo!` at anything the `Scene` can not draw, instead of drawing an approximation.
    pub strict: bool,
}

/// What one walk drew and what it could not draw exactly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EmitStats {
    pub boxes: u32,
    pub texts: u32,
    pub containers_visited: u32,
    /// Containers with `Masking` whose clip is not applied (and rounded corners / border not drawn).
    pub masking_unclipped: u32,
    pub edge_effects_skipped: u32,
    pub gradients_flattened: u32,
    pub sheared_as_bounds: u32,
}

/// Where an emit walk puts what it draws. `Scene` goes through `SceneSink`; tests record the calls.
pub trait Sink {
    /// `Scene::pill` of an unrounded, borderless box: centre, size, angle in radians, colour (r, g, b, a), additive blending.
    fn pill(&mut self, center: [f32; 2], size: [f32; 2], angle: f32, colour: [f32; 4], additive: bool);
    /// `Scene::text` left-aligned, `pos` the top-left of the line.
    fn text(&mut self, pos: [f32; 2], size: f32, colour: [f32; 4], s: &str);
}

struct SceneSink<'a>(&'a mut Scene);

impl Sink for SceneSink<'_> {
    #[inline]
    fn pill(&mut self, center: [f32; 2], size: [f32; 2], angle: f32, colour: [f32; 4], additive: bool) {
        self.0.pill(center, size, angle, 0.0, colour, 0.0, [0.0; 4], 0.0, 0.0, if additive { Blend::Additive } else { Blend::Alpha });
    }
    #[inline]
    fn text(&mut self, pos: [f32; 2], size: f32, colour: [f32; 4], s: &str) {
        self.0.text(pos, size, colour, Align::Left, s);
    }
}

/// A leaf's geometry part of its record: framework `Drawable.DrawRectangle` through `DrawInfo.Matrix`.
/// In strict mode the walk stops with `todo!` at what the `Scene` can not draw.
pub(crate) fn rec_geometry(tree: &Tree, id: NodeId, di: &DrawInfo, rec: &mut Rec, strict: bool) {
    let n = tree.node(id);
    let q = Quad::from_rect(tree.draw_rectangle(id)).mul(&di.matrix);
    let (e1, e2) = (q.tr - q.tl, q.bl - q.tl);
    let (l1, l2) = ((e1.x * e1.x + e1.y * e1.y).sqrt(), (e2.x * e2.x + e2.y * e2.y).sqrt());
    let dot = e1.x * e2.x + e1.y * e2.y;
    let rectangular = dot.abs() <= 1e-4 * (l1 * l2).max(1.0);
    rec.flags &= !REC_SHEARED;
    match n.kind {
        Kind::Box => {
            rec.kind = REC_BOX;
            if rectangular {
                let center = (q.tl + q.br) * 0.5;
                rec.p = [center.x, center.y];
                rec.s = [l1, l2];
                rec.x = e1.y.atan2(e1.x);
            } else {
                if strict {
                    todo!("osu-render: sheared quad on node {:?}", n.name);
                }
                rec.flags |= REC_SHEARED;
                let b = q.aabb_float();
                rec.p = [b.x + b.w / 2.0, b.y + b.h / 2.0];
                rec.s = [b.w, b.h];
                rec.x = 0.0;
            }
        }
        Kind::Text => {
            rec.kind = REC_TEXT;
            if !rectangular || e1.y.abs() > 1e-4 {
                if strict {
                    todo!("osu-render: rotated or sheared text on node {:?}", n.name);
                }
                rec.flags |= REC_SHEARED;
            }
            rec.p = [q.tl.x, q.tl.y];
            rec.x = n.font_size * n.scale.y;
        }
        Kind::Container | Kind::FillFlow => unreachable!("composites are walked, not drawn"),
    }
}

/// A leaf's colour part of its record: `Drawable.DrawColourInfo`.
pub(crate) fn rec_colour(tree: &Tree, id: NodeId, ci: &DrawColourInfo, rec: &mut Rec, strict: bool) {
    rec.flags &= !REC_GRADIENT;
    rec.colour = if ci.colour.has_single_colour {
        ci.colour.tl.0.to_array()
    } else {
        if strict {
            todo!("osu-render: per-corner colour gradient on node {:?}", tree.node(id).name);
        }
        rec.flags |= REC_GRADIENT;
        let (a, b, c, d) = (ci.colour.tl.0, ci.colour.tr.0, ci.colour.bl.0, ci.colour.br.0);
        [(a.r + b.r + c.r + d.r) / 4.0, (a.g + b.g + c.g + d.g) / 4.0, (a.b + b.b + c.b + d.b) / 4.0, (a.a + b.a + c.a + d.a) / 4.0]
    };
    rec.additive = ci.blending.destination == BlendFactor::One;
}

#[inline]
fn put(sink: &mut impl Sink, tree: &Tree, id: NodeId, rec: &Rec, stats: &mut EmitStats) {
    if rec.kind == REC_BOX {
        stats.boxes += 1;
        sink.pill(rec.p, rec.s, rec.x, rec.colour, rec.additive);
    } else {
        stats.texts += 1;
        sink.text(rec.p, rec.x, rec.colour, &tree.node(id).text);
    }
    stats.gradients_flattened += (rec.flags & REC_GRADIENT) as u32;
    stats.sheared_as_bounds += ((rec.flags & REC_SHEARED) >> 1) as u32;
}

#[derive(Default)]
pub struct Emitter {
    stats: EmitStats,
}

impl Emitter {
    pub fn new() -> Emitter {
        Emitter::default()
    }

    /// Appends the tree's drawing to `scene` (which the caller clears per frame). The scene is left in playfield space.
    ///
    /// Draws from the tree's caches (a walk over the alive, present nodes; no geometry is computed), so `Tree::update` (or
    /// `Tree::refresh`) must have run since the last property change. If it has not, or in strict mode, this falls back to
    /// `emit_reference`, which computes everything from the properties.
    pub fn emit(&mut self, tree: &Tree, scene: &mut Scene, options: EmitOptions) -> EmitStats {
        if options.strict || !tree.is_refreshed() {
            return self.emit_reference(tree, scene, options);
        }
        scene.set_window_space(true);
        let stats = self.emit_cached_to(tree, &mut SceneSink(scene));
        scene.set_window_space(false);
        stats
    }

    /// As `emit`, but computes every quad and colour from the properties as the framework does, without any cache.
    pub fn emit_reference(&mut self, tree: &Tree, scene: &mut Scene, options: EmitOptions) -> EmitStats {
        scene.set_window_space(true);
        let stats = self.emit_reference_to(tree, &mut SceneSink(scene), options);
        scene.set_window_space(false);
        stats
    }

    /// `emit` into any `Sink` (test hook).
    pub fn emit_cached_to<S: Sink>(&mut self, tree: &Tree, sink: &mut S) -> EmitStats {
        let mut stats = EmitStats::default();
        let root = tree.root();
        if tree.hot[root.0 as usize].present {
            walk_cached(tree, sink, root, &mut stats);
        }
        self.stats = stats;
        stats
    }

    /// `emit_reference` into any `Sink` (test hook).
    pub fn emit_reference_to<S: Sink>(&mut self, tree: &Tree, sink: &mut S, options: EmitOptions) -> EmitStats {
        self.stats = EmitStats::default();
        let root = tree.root();
        let n = tree.node(root);
        let di = tree.child_draw_info(root, &DrawInfo::IDENTITY);
        let ci = tree.child_draw_colour_info(root, &DrawColourInfo::ROOT, &DrawInfo::IDENTITY, &di);
        if n.is_present() {
            self.walk_composite(tree, sink, options, root, &di, &ci);
        }
        self.stats
    }

    fn walk_composite<S: Sink>(&mut self, tree: &Tree, sink: &mut S, o: EmitOptions, id: NodeId, di: &DrawInfo, ci: &DrawColourInfo) {
        let n = tree.node(id);
        self.stats.containers_visited += 1;
        if n.masking && (n.corner_radius > 0.0 || n.border_thickness > 0.0) {
            if o.strict {
                todo!("osu-render: clip to a rounded rectangle and draw a border (Masking, CornerRadius, BorderThickness) on node {:?}", n.name);
            }
            self.stats.masking_unclipped += 1;
        } else if n.masking {
            self.stats.masking_unclipped += 1;
        }
        if n.edge_effect.kind != EdgeEffectType::None {
            if o.strict {
                todo!("osu-render: edge effect (shadow/glow) on node {:?}", n.name);
            }
            self.stats.edge_effects_skipped += 1;
        }
        for c in &n.alive {
            let child = tree.node(*c);
            if !child.is_present() {
                continue;
            }
            let cdi = tree.child_draw_info(*c, di);
            let cci = tree.child_draw_colour_info(*c, ci, di, &cdi);
            if child.kind.is_composite() {
                self.walk_composite(tree, sink, o, *c, &cdi, &cci);
            } else {
                let mut rec = Rec::NONE;
                rec_geometry(tree, *c, &cdi, &mut rec, o.strict);
                rec_colour(tree, *c, &cci, &mut rec, o.strict);
                put(sink, tree, *c, &rec, &mut self.stats);
            }
        }
    }
}

fn walk_cached<S: Sink>(tree: &Tree, sink: &mut S, id: NodeId, stats: &mut EmitStats) {
    stats.containers_visited += 1;
    let cf = tree.hot[id.0 as usize].cflags;
    stats.masking_unclipped += (cf & CF_MASKING) as u32;
    stats.edge_effects_skipped += ((cf & CF_EDGE) >> 1) as u32;
    for c in &tree.node(id).alive {
        let h = &tree.hot[c.0 as usize];
        if !h.present {
            continue;
        }
        if h.leaf {
            put(sink, tree, *c, &h.rec, stats);
        } else {
            walk_cached(tree, sink, *c, stats);
        }
    }
}
