//! The per-frame walk that turns the tree into `osu_render::Scene` commands (window pixels, drawn in tree order).
//!
//! framework: osu.Framework/Graphics/Containers/CompositeDrawable.cs CompositeDrawable.UpdateSubTree / BuildDrawNodeTree (what is drawn,
//! in which order); Drawable.DrawColourInfo for the colour. Nothing here allocates once the `Scene` has grown to its working size.
//!
//! What `Scene` can not draw yet (proposals for osu-render are in the crate's report): clipping to a rounded rectangle (masking),
//! border, edge effects (shadow, glow), per-corner colour gradients and sheared quads. In strict mode (`EmitOptions::strict`) the
//! walk stops with `todo!` on the first such drawable; otherwise it draws the nearest thing and counts the loss in `EmitStats`.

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

#[derive(Default)]
pub struct Emitter {
    stats: EmitStats,
}

impl Emitter {
    pub fn new() -> Emitter {
        Emitter::default()
    }

    /// Appends the tree's drawing to `scene` (which the caller clears per frame). The scene is left in playfield space.
    pub fn emit(&mut self, tree: &Tree, scene: &mut Scene, options: EmitOptions) -> EmitStats {
        self.stats = EmitStats::default();
        scene.set_window_space(true);
        let root = tree.root();
        let n = tree.node(root);
        let di = tree.child_draw_info(root, &DrawInfo::IDENTITY);
        let ci = tree.child_draw_colour_info(root, &DrawColourInfo::ROOT, &DrawInfo::IDENTITY, &di);
        if n.is_present() {
            self.walk_composite(tree, scene, options, root, &di, &ci);
        }
        scene.set_window_space(false);
        self.stats
    }

    fn walk_composite(&mut self, tree: &Tree, scene: &mut Scene, o: EmitOptions, id: NodeId, di: &DrawInfo, ci: &DrawColourInfo) {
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
                self.walk_composite(tree, scene, o, *c, &cdi, &cci);
            } else {
                self.draw_leaf(tree, scene, o, *c, &cdi, &cci);
            }
        }
    }

    fn draw_leaf(&mut self, tree: &Tree, scene: &mut Scene, o: EmitOptions, id: NodeId, di: &DrawInfo, ci: &DrawColourInfo) {
        let n = tree.node(id);
        let q = Quad::from_rect(tree.draw_rectangle(id)).mul(&di.matrix);
        let colour = if ci.colour.has_single_colour {
            ci.colour.tl.0.to_array()
        } else {
            if o.strict {
                todo!("osu-render: per-corner colour gradient on node {:?}", n.name);
            }
            self.stats.gradients_flattened += 1;
            let (a, b, c, d) = (ci.colour.tl.0, ci.colour.tr.0, ci.colour.bl.0, ci.colour.br.0);
            [(a.r + b.r + c.r + d.r) / 4.0, (a.g + b.g + c.g + d.g) / 4.0, (a.b + b.b + c.b + d.b) / 4.0, (a.a + b.a + c.a + d.a) / 4.0]
        };
        let blend = if ci.blending.destination == BlendFactor::One { Blend::Additive } else { Blend::Alpha };

        let (e1, e2) = (q.tr - q.tl, q.bl - q.tl);
        let (l1, l2) = ((e1.x * e1.x + e1.y * e1.y).sqrt(), (e2.x * e2.x + e2.y * e2.y).sqrt());
        let dot = e1.x * e2.x + e1.y * e2.y;
        let rectangular = dot.abs() <= 1e-4 * (l1 * l2).max(1.0);

        match n.kind {
            Kind::Box => {
                self.stats.boxes += 1;
                if rectangular {
                    let center = (q.tl + q.br) * 0.5;
                    let angle = e1.y.atan2(e1.x);
                    scene.pill([center.x, center.y], [l1, l2], angle, 0.0, colour, 0.0, [0.0; 4], 0.0, 0.0, blend);
                } else {
                    if o.strict {
                        todo!("osu-render: sheared quad on node {:?}", n.name);
                    }
                    self.stats.sheared_as_bounds += 1;
                    let b = q.aabb_float();
                    scene.pill([b.x + b.w / 2.0, b.y + b.h / 2.0], [b.w, b.h], 0.0, 0.0, colour, 0.0, [0.0; 4], 0.0, 0.0, blend);
                }
            }
            Kind::Text => {
                self.stats.texts += 1;
                if !rectangular || e1.y.abs() > 1e-4 {
                    if o.strict {
                        todo!("osu-render: rotated or sheared text on node {:?}", n.name);
                    }
                    self.stats.sheared_as_bounds += 1;
                }
                scene.text([q.tl.x, q.tl.y], n.font_size * n.scale.y, colour, Align::Left, &n.text);
            }
            Kind::Container | Kind::FillFlow => unreachable!("composites are walked, not drawn"),
        }
    }
}
