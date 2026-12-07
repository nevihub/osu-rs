//! `Drawable.IsMaskedAway`: a composite whose screen-space bounds miss the masking bounds its parent hands down does not update its
//! children (`CompositeDrawable.RequiresChildrenUpdate`, used by `UpdateSubTree`).
//!
//! framework: osu.Framework/Graphics/Drawable.cs (`UpdateSubTreeMasking`, `ComputeMaskingBounds`, `ComputeIsMaskedAway`, `IsMaskedAway`,
//! `maskingBacking`, `lastMaskingBounds`), Graphics/Containers/CompositeDrawable.cs (`UpdateSubTreeMasking`, `ComputeIsMaskedAway`,
//! `ComputeChildMaskingBounds`, `ChildMaskingBounds`, `RequiresChildrenUpdate`, `CanBeFlattened`), FlowContainer.RequiresChildrenUpdate,
//! BufferedContainer.ComputeChildMaskingBounds; GameHost runs `Root.UpdateSubTreeMasking()` after `Root.UpdateSubTree()` every frame.
//!
//! The flag is the result of the last masking pass, so `UpdateSubTree` of the next frame reads one frame old data, exactly as the
//! framework does. The pass here is incremental: the framework's walk revisits everything but only recomputes a node whose
//! `maskingBacking` was invalidated (by `DrawInfo`, `RequiredParentSizeToFit` and `Presence` invalidations) or whose bounds changed, and
//! a bounds change always comes with a `DrawInfo` invalidation of the node. So the pass starts at the nodes invalidated since the last
//! one (`Tree::mask_roots`) and walks down through the stale composites; a composite whose `ChildMaskingBounds` changed since its children were
//! last checked (`children_mask_last`) re-checks them too (`lastMaskingBounds`), and a `Presence` invalidation always queues the node
//! (`inv_mask_presence`), because a node skipped while not present stays invalid and would never be queued again. Only composites are tracked (nothing in the tree reads a
//! leaf's flag).
//!
//! shortcut: `HasProxy` nodes take their parent's bounds (`proxy.ComputeMaskingBounds()` is not followed), `BufferedContainer`'s
//! `RequiresChildrenUpdate` (`childrenUpdateVersion != updateVersion`) and `Popover.ComputeIsMaskedAway` are not modelled, `CanBeFlattened`
//! knows `Masking`, proxies and buffered containers only (no custom draw nodes, no `ForceLocalVertexBatch`), and a masked composite that
//! becomes `RequiresChildrenUpdate` after its own update (a flow layout or a child's presence going stale later in the frame) does not make the
//! pass visit its stale children until their next invalidation. Upgrade when a screen depends on one of them.

use crate::math::RectF;
use crate::node::*;
use crate::tree::Tree;

/// `Precision.FLOAT_EPSILON`
const FLOAT_EPSILON: f32 = 1e-3;

/// framework: Precision.AlmostIntersects(RectangleF, RectangleF)
fn almost_intersects(a: RectF, b: RectF) -> bool {
    a.x <= b.x + b.w + FLOAT_EPSILON && b.x <= a.x + a.w + FLOAT_EPSILON && a.y <= b.y + b.h + FLOAT_EPSILON && b.y <= a.y + a.h + FLOAT_EPSILON
}

impl Tree {
    /// `Drawable.IsMaskedAway` as of the last masking pass (`Tree::update` ends with one). Only composites are tracked: a leaf is never
    /// reported as masked away.
    pub fn is_masked_away(&self, id: NodeId) -> bool {
        self.nodes[id.0 as usize].masked_away
    }

    /// The masking bounds the root hands down in the framework: `Game.ChildMaskingBounds`, the window. `None` (the default) is
    /// what a drawable without a parent has: its own screen-space bounds, so the root is never masked away.
    pub fn set_screen_bounds(&mut self, bounds: Option<RectF>) {
        self.screen_bounds = bounds;
        self.inv_mask_subtree(NodeId(0));
    }

    /// `protected override bool RequiresChildrenUpdate => true` of a composite (`DrawableHitObject`, `CompositeComponent`, ...).
    pub fn set_always_update_children(&mut self, id: NodeId, always: bool) {
        self.n(id).always_update_children = always;
    }

    /// `protected override bool ComputeIsMaskedAway(RectangleF) => false` of a drawable (`ShearAligningWrapper`, ...).
    pub fn set_never_masked_away(&mut self, id: NodeId, never: bool) {
        self.n(id).never_masked_away = never;
        self.inv_mask_subtree(id);
    }

    /// `public override bool UpdateSubTreeMasking() => false` (`ScreenFooter`, `OsuPlayfield`, `DrawableHitObject`): the node's own flag and
    /// those of everything below it keep the value they have (never masked away when they were never evaluated).
    pub fn set_skip_masking(&mut self, id: NodeId, skip: bool) {
        self.n(id).skip_masking = skip;
        self.inv_mask_subtree(id);
    }

    /// Does the next frame's `UpdateSubTree` update the children of `id` (`IsPresent && RequiresChildrenUpdate`)? A composite masked away at
    /// the last masking pass does not (unless its children's size dependencies went stale, or it is a flow with a stale layout).
    pub fn updates_children(&self, id: NodeId) -> bool {
        self.hot[id.0 as usize].present() && self.requires_children_update(id)
    }

    /// Does the next frame's `UpdateSubTree` reach `id` (its `Update` runs)? Every ancestor updates its children, so none of them is
    /// masked away at the last masking pass (and the node itself is alive and present).
    pub fn is_updated(&self, id: NodeId) -> bool {
        let mut cur = id.0;
        loop {
            let h = self.hot[cur as usize];
            if !h.alive() || !h.present() {
                return false;
            }
            if h.parent == crate::cache::NO_PARENT {
                return true;
            }
            let p = NodeId(h.parent);
            if !self.updates_children(p) {
                return false;
            }
            cur = h.parent;
        }
    }

    /// framework: CompositeDrawable.RequiresChildrenUpdate (`!IsMaskedAway || !childrenSizeDependencies.IsValid`; a flow container
    /// also while its layout is stale)
    pub(crate) fn requires_children_update(&self, id: NodeId) -> bool {
        let n = &self.nodes[id.0 as usize];
        if !n.masked_away || n.always_update_children {
            return true;
        }
        n.autosize_dirty || n.csd_invalid || (n.kind == Kind::FillFlow && n.layout_dirty)
    }

    /// `maskingBacking` and `childMaskingBoundsBacking` of `id` are stale (`Invalidation.DrawInfo | RequiredParentSizeToFit | Presence`).
    pub(crate) fn inv_mask(&mut self, id: NodeId) {
        let n = &mut self.nodes[id.0 as usize];
        n.child_mask_bounds = None;
        if n.mask_valid {
            n.mask_valid = false;
            self.mask_roots.push(id);
        }
    }

    /// `Invalidation.Presence`: as `inv_mask`, but queued even when the flag is already invalid. A node the pass skipped while it was not
    /// present stays invalid and was dropped from the queue; nothing else would visit it once it is present again.
    pub(crate) fn inv_mask_presence(&mut self, id: NodeId) {
        let n = &mut self.nodes[id.0 as usize];
        n.child_mask_bounds = None;
        n.mask_valid = false;
        self.mask_roots.push(id);
    }

    /// As `inv_mask`, for a node and every alive node below it (a node that comes alive or present, or a changed root).
    pub(crate) fn inv_mask_subtree(&mut self, id: NodeId) {
        let n = &mut self.nodes[id.0 as usize];
        n.child_mask_bounds = None;
        n.mask_valid = false;
        self.mask_roots.push(id);
        let mut i = 0;
        while i < self.nodes[id.0 as usize].alive.len() {
            let c = self.nodes[id.0 as usize].alive[i];
            i += 1;
            self.inv_mask_below(c);
        }
    }

    fn inv_mask_below(&mut self, id: NodeId) {
        let n = &mut self.nodes[id.0 as usize];
        n.child_mask_bounds = None;
        n.mask_valid = false;
        let mut i = 0;
        while i < self.nodes[id.0 as usize].alive.len() {
            let c = self.nodes[id.0 as usize].alive[i];
            i += 1;
            self.inv_mask_below(c);
        }
    }

    /// The screen-space axis-aligned bounds of `id` (`ScreenSpaceDrawQuad.AABBFloat`); `di` is up to date for a node the pass reaches.
    fn own_aabb(&self, id: NodeId) -> RectF {
        self.screen_space_draw_quad_with(id, &self.draw_cache[id.0 as usize].di).aabb_float()
    }

    /// framework: Drawable.ComputeMaskingBounds
    fn compute_masking_bounds(&mut self, id: NodeId) -> RectF {
        match self.nodes[id.0 as usize].parent {
            None => match self.screen_bounds {
                Some(b) => b,
                None => self.own_aabb(id),
            },
            Some(p) => self.child_masking_bounds(p),
        }
    }

    /// framework: CompositeDrawable.ChildMaskingBounds (cached until a `DrawInfo`, `RequiredParentSizeToFit` or `Presence` invalidation)
    fn child_masking_bounds(&mut self, id: NodeId) -> RectF {
        if let Some(b) = self.nodes[id.0 as usize].child_mask_bounds {
            return b;
        }
        let n = &self.nodes[id.0 as usize];
        let (buffered, masking) = (n.buffered.is_some(), n.masking);
        let bounds = if buffered {
            // BufferedContainer.ComputeChildMaskingBounds: the children are never masked away
            self.own_aabb(id)
        } else if masking {
            let inherited = self.compute_masking_bounds(id);
            RectF::intersect(inherited, self.own_aabb(id))
        } else {
            self.compute_masking_bounds(id)
        };
        self.nodes[id.0 as usize].child_mask_bounds = Some(bounds);
        bounds
    }

    /// framework: CompositeDrawable.ComputeIsMaskedAway (`CanBeFlattened` composites need two alive children for the check)
    fn compute_is_masked_away(&self, id: NodeId, bounds: RectF) -> bool {
        let n = &self.nodes[id.0 as usize];
        if n.never_masked_away {
            return false;
        }
        let can_be_flattened = !n.masking && !n.proxied && n.buffered.is_none();
        if can_be_flattened && n.alive.len() < 2 {
            return false;
        }
        !almost_intersects(bounds, self.own_aabb(id))
    }

    /// framework: Drawable.UpdateSubTreeMasking / CompositeDrawable.UpdateSubTreeMasking for the composites below a reached node.
    fn mask_visit(&mut self, id: NodeId) {
        if !self.hot[id.0 as usize].present() || self.nodes[id.0 as usize].skip_masking {
            return;
        }
        let bounds = self.compute_masking_bounds(id);
        let n = &self.nodes[id.0 as usize];
        if !n.mask_valid || n.mask_last != Some(bounds) {
            let masked = self.compute_is_masked_away(id, bounds);
            let n = &mut self.nodes[id.0 as usize];
            n.mask_last = Some(bounds);
            n.masked_away = masked;
            n.mask_valid = true;
        }
        let n = &self.nodes[id.0 as usize];
        if n.masked_away || n.alive.is_empty() || !self.requires_children_update(id) {
            return;
        }
        // The bounds handed to the children changed since they were last checked (a masking ancestor grew, or this node just stopped
        // being masked away): the framework compares `lastMaskingBounds` of every child each frame, so a child whose own geometry did
        // not change must be re-checked too. Only on a change, so a steady tree stays untouched.
        let child_bounds = self.child_masking_bounds(id);
        let stale_children = self.nodes[id.0 as usize].children_mask_last != Some(child_bounds);
        self.nodes[id.0 as usize].children_mask_last = Some(child_bounds);
        let mut i = 0;
        while i < self.nodes[id.0 as usize].alive.len() {
            let c = self.nodes[id.0 as usize].alive[i];
            i += 1;
            let cn = &mut self.nodes[c.0 as usize];
            if stale_children && cn.kind.is_composite() {
                cn.mask_valid = false;
            }
            let cn = &self.nodes[c.0 as usize];
            // a child whose flag is still valid is unchanged: its bounds only change with a `DrawInfo` invalidation
            if cn.kind.is_composite() && !cn.mask_valid && cn.proxy_of.is_none() {
                self.mask_visit(c);
            }
        }
    }

    /// Would `Root.UpdateSubTreeMasking()` get to `id`: it is alive and present and so is every ancestor, none of them masked away
    /// (or still updating its children)?
    fn mask_reachable(&self, id: NodeId) -> bool {
        let mut cur = id.0;
        loop {
            let h = self.hot[cur as usize];
            if (cur != 0 && !h.alive()) || !h.present() {
                return false;
            }
            if h.parent == crate::cache::NO_PARENT {
                return true;
            }
            if self.nodes[h.parent as usize].skip_masking || !self.requires_children_update(NodeId(h.parent)) {
                return false;
            }
            cur = h.parent;
        }
    }

    fn depth_of(&self, id: NodeId) -> u32 {
        let mut d = 0;
        let mut cur = id.0;
        while self.hot[cur as usize].parent != crate::cache::NO_PARENT {
            d += 1;
            cur = self.hot[cur as usize].parent;
        }
        d
    }

    /// framework: `GameHost.UpdateFrame`: `Root.UpdateSubTreeMasking()` (called at the end of `Tree::update`, after `refresh`)
    pub(crate) fn update_masking(&mut self) {
        if self.mask_roots.is_empty() {
            return;
        }
        let mut roots = std::mem::take(&mut self.mask_roots);
        // ancestors first: a node's reach depends on its ancestors' fresh flags
        if roots.len() > 1 {
            let mut keyed = std::mem::take(&mut self.mask_scratch);
            keyed.clear();
            keyed.extend(roots.iter().map(|r| (self.depth_of(*r), r.0)));
            keyed.sort_unstable();
            roots.clear();
            roots.extend(keyed.iter().map(|k| NodeId(k.1)));
            self.mask_scratch = keyed;
        }
        for r in roots.drain(..) {
            let n = &self.nodes[r.0 as usize];
            if n.mask_valid || !n.kind.is_composite() || n.proxy_of.is_some() || !self.mask_reachable(r) {
                continue;
            }
            self.mask_visit(r);
        }
        roots.append(&mut self.mask_roots);
        self.mask_roots = roots;
    }
}
