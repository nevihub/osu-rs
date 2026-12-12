//! The parent geometry (`Geom`) threaded down by the refresh in `cache.rs`, computed once per parent: the
//! `*_with` methods are the `tree.rs` accessors with it already computed, bit-identical, no ancestor walks.
use crate::{colour::{ColourInfo, DrawColourInfo}, math::*, node::*, tree::Tree};

/// The geometry of a parent that the parent-first refresh (`cache.rs`) threads down to its children: the
/// parent's `DrawSize`, its `ChildSize` and its `RelativeToAbsoluteFactor`. Each is computed once with the
/// same `f32` operations the on-demand walks (`draw_size` / `child_size` / `relative_to_absolute_factor`)
/// use, so a child gets bit-identical values without re-walking its ancestors.
pub(crate) struct Geom {
    draw_size: Vec2,
    child_size: Vec2,
    rel_factor: Vec2,
}

impl Tree {
    /// The `Geom` of `id`: its `DrawSize`, `ChildSize` and `RelativeToAbsoluteFactor`, computed once (one
    /// ancestor walk, at a refresh root in `cache.rs`). The operations are those of `draw_size`,
    /// `child_size` and `relative_to_absolute_factor` in `tree.rs`, in the same order.
    pub(crate) fn geom_of(&self, id: NodeId) -> Geom {
        let draw_size = self.draw_size(id);
        let child_size = draw_size - self.nodes[id.0 as usize].padding.total();
        Geom { draw_size, child_size, rel_factor: child_size / self.nodes[id.0 as usize].relative_child_size }
    }

    /// The `Geom` of `id` from its already computed `DrawSize` (the value `child_draw_info_with` returns).
    pub(crate) fn geom_below(&self, id: NodeId, draw_size: Vec2) -> Geom {
        let n = &self.nodes[id.0 as usize];
        let child_size = draw_size - n.padding.total();
        Geom { draw_size, child_size, rel_factor: child_size / n.relative_child_size }
    }

    /// `ApplyRelativeAxes` with the parent's relative factor already computed (the parent-first refresh in
    /// `cache.rs` threads it down in `Geom`): the same `f32` operations in the same order.
    pub(crate) fn apply_axes_with(conv: Vec2, axes: Axes, mut v: Vec2, fill_mode: FillMode, ratio: f32) -> Vec2 {
        if axes != Axes::NONE {
            if axes.has(Axes::X) {
                v.x *= conv.x;
            }
            if axes.has(Axes::Y) {
                v.y *= conv.y;
            }
            // FillMode only makes sense if both axes are relatively sized
            if axes == Axes::BOTH && fill_mode != FillMode::Stretch {
                if fill_mode == FillMode::Fill {
                    v = Vec2::splat(v.x.max(v.y * ratio));
                } else if fill_mode == FillMode::Fit {
                    v = Vec2::splat(v.x.min(v.y * ratio));
                }
                v.y /= ratio;
            }
        }
        v
    }

    /// `draw_size` with the parent's `Geom` already computed (see `Geom`): no ancestor walk, same result.
    /// `None` is the root (whose factor is `Vector2.One`, as in `relative_factor_of_parent`).
    pub(crate) fn draw_size_with(&self, id: NodeId, parent: Option<&Geom>) -> Vec2 {
        let n = &self.nodes[id.0 as usize];
        if n.relative_size_axes == Axes::NONE {
            return n.size;
        }
        let conv = parent.map_or(Vec2::ONE, |g| g.rel_factor);
        Self::apply_axes_with(conv, n.relative_size_axes, n.size, n.fill_mode, n.fill_aspect_ratio)
    }

    /// `draw_position` with the parent's `Geom` already computed (see `Geom`): same result, no walk.
    fn draw_position_with(&self, id: NodeId, parent: Option<&Geom>) -> Vec2 {
        let n = &self.nodes[id.0 as usize];
        let mut offset = Vec2::ZERO;
        if let (Some(p), true) = (n.parent, n.relative_position_axes != Axes::NONE) {
            offset = self.nodes[p.0 as usize].relative_child_offset;
            if !n.relative_position_axes.has(Axes::X) {
                offset.x = 0.0;
            }
            if !n.relative_position_axes.has(Axes::Y) {
                offset.y = 0.0;
            }
        }
        let conv = if n.relative_position_axes == Axes::NONE { Vec2::ONE } else { parent.map_or(Vec2::ONE, |g| g.rel_factor) };
        Self::apply_axes_with(conv, n.relative_position_axes, n.position - offset, FillMode::Stretch, n.fill_aspect_ratio)
    }

    /// `anchor_position` with the parent's `ChildSize` already computed (see `Geom`); `None` is the root.
    fn anchor_position_with(&self, id: NodeId, parent: Option<&Geom>) -> Vec2 {
        match parent {
            Some(g) => self.relative_anchor_position(id) * g.child_size,
            None => Vec2::ZERO,
        }
    }

    /// `origin_position` with the node's own `DrawSize` already computed (see `Geom`): `layout_size` is
    /// `draw_size` plus the margins, as in `layout_size`.
    fn origin_position_with(&self, id: NodeId, draw_size: Vec2) -> Vec2 {
        let n = &self.nodes[id.0 as usize];
        let r = if n.origin == Anchor::CUSTOM {
            n.custom_origin
        } else if n.origin == Anchor::TOP_LEFT {
            Vec2::ZERO
        } else {
            Self::compute_anchor_position(draw_size + v2(n.margin.total_horizontal(), n.margin.total_vertical()), n.origin)
        };
        r - v2(n.margin.left, n.margin.top)
    }

    /// `draw_translation` with the parent's `Geom` already computed (see `Geom`).
    fn draw_translation_with(&self, id: NodeId, parent: Option<&Geom>) -> Vec2 {
        let mut pos = self.draw_position_with(id, parent) + self.anchor_position_with(id, parent);
        if let Some(p) = self.nodes[id.0 as usize].parent {
            pos = pos + self.child_offset(p);
        }
        pos
    }

    /// `child_draw_info` with the parent's `Geom` already computed (see `Geom`): also returns the node's
    /// own `DrawSize`, from which the caller builds the `Geom` for the children. Bit-identical.
    pub(crate) fn child_draw_info_with(&self, id: NodeId, parent: &DrawInfo, parent_geom: Option<&Geom>) -> (DrawInfo, Vec2) {
        let n = &self.nodes[id.0 as usize];
        let draw_size = self.draw_size_with(id, parent_geom);
        let mut di = *parent;
        di.apply_transform(self.draw_translation_with(id, parent_geom), n.scale, n.rotation, n.shear, self.origin_position_with(id, draw_size));
        (di, draw_size)
    }

    /// `child_draw_colour_info` with the node's and the parent's `DrawSize` already computed (see `Geom`):
    /// bit-identical. `parent_geom` is `Some` whenever the gradient branch can be taken (the node has a parent).
    pub(crate) fn child_draw_colour_info_with(&self, id: NodeId, parent_ci: &DrawColourInfo, parent_di: &DrawInfo, di: &DrawInfo, draw_size: Vec2, parent_geom: Option<&Geom>) -> DrawColourInfo {
        let n = &self.nodes[id.0 as usize];
        if n.buffered.is_some() {
            let mut blending = n.blending;
            blending.apply_default_to_inherited();
            return DrawColourInfo { colour: ColourInfo::WHITE, blending };
        }
        let mut ci = *parent_ci;
        let mut local = n.blending;
        if n.parent.is_some() {
            local.copy_from_parent(&ci.blending);
        }
        local.apply_default_to_inherited();
        ci.blending = local;
        let our = if n.alpha != 1.0 { n.colour.multiply_alpha(n.alpha) } else { n.colour };
        if ci.colour.has_single_colour {
            ci.colour.apply_child(our);
        } else {
            let interp = Quad::from_rect(RectF::new(0.0, 0.0, draw_size.x, draw_size.y)).mul(&di.matrix.mul(&parent_di.inverse));
            let ps = parent_geom.expect("a gradient colour needs a parent").draw_size;
            ci.colour.apply_child_quad(our, [interp.tl / ps, interp.tr / ps, interp.bl / ps, interp.br / ps]);
        }
        ci
    }
}
