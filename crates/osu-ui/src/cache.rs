//! Invalidation caches and per-frame work bookkeeping. A port of the idea of osu-framework's invalidation model
//! (Drawable.Invalidate / Invalidation flags / LayoutValue / InvalidationSource, CompositeDrawable.OnInvalidate and
//! InvalidateChildrenSizeDependencies, FlowContainer.layout / childLayout), not of its class structure.
//!
//! What is cached, per node, and what makes it stale:
//! - `Node::di` (`Drawable.DrawInfo`): the node's own position, scale, rotation, shear, origin, anchor, margin and size, the
//!   parent's size and padding, and the parent's `DrawInfo`. A change flags the node and every alive descendant (`inv_di`).
//! - `Node::ci` (`Drawable.DrawColourInfo`): colour, alpha and blending of the node and all ancestors (`inv_ci`).
//! - `Hot::rec`: what a leaf draws (see `emit.rs`), derived from `di`, `ci`, draw size and text; `Node::cmask`: what a masking
//!   composite hands to the renderer (masking, border, edge effect), derived from the same.
//!
//! Invariant: if a node is flagged, every alive descendant is flagged too (flags are set on the way down, and a node is only
//! cleaned after its parent). A node that is not alive or not present is left flagged and is cleaned when it comes back
//! (`force_inv`). `Tree::refresh` (called at the end of `Tree::update`) recomputes only flagged nodes, parents first.
//!
//! Per-frame work is skipped with a count: `Hot::busy` is the number of nodes in the subtree (itself included) that have work
//! (transforms, children with a lifetime, a pending flow layout or auto size). `Tree::update` only enters subtrees with
//! `busy > 0`. Setting `Tree::set_reference_mode(true)` makes every frame do everything (the behaviour before the caches),
//! which tests compare against.

use crate::colour::DrawColourInfo;
use crate::emit::{composite_masking, leaf_rec, text_parts_into};
use crate::math::*;
use crate::node::*;
use crate::tree::Tree;
use crate::triangles::triangle_quads_into;

pub(crate) const INV_DI: u8 = 1;
pub(crate) const INV_CI: u8 = 2;
/// A leaf's drawn geometry (size, text) changed; `INV_DI` implies it.
pub(crate) const INV_GEO: u8 = 4;
pub(crate) const INV_ALL: u8 = INV_DI | INV_CI | INV_GEO;

/// `Hot::cflags` of a container.
pub(crate) const CF_MASKING: u8 = 1;
/// `Hot::cflags` of any node: it has a proxy (`Node::proxied`), so it is not drawn where it stands.
pub(crate) const CF_PROXIED: u8 = 2;
/// `Hot::cflags` of any node: it is a `ProxyDrawable` (`Node::proxy_of`).
pub(crate) const CF_PROXY: u8 = 4;
/// `Hot::cflags` of a container: it is a `BufferedContainer` (`Node::buffered.is_some()`).
pub(crate) const CF_BUFFERED: u8 = 8;
/// `Hot::cflags` of a container: it is a `SegmentedGraph` (`Node::segmented.is_some()`).
pub(crate) const CF_SEGMENTED: u8 = 16;

/// `Hot::flags` bits.
pub(crate) const HF_PRESENT: u8 = 1;
pub(crate) const HF_LEAF: u8 = 2;
pub(crate) const HF_ALIVE: u8 = 4;
pub(crate) const HF_OWN_BUSY: u8 = 8;
/// `Drawable.maskingBacking.IsValid` (was `Node::mask_valid`): in the dense array so the invalidation
/// walks (`inv_children`) do not touch the big `Node` of every descendant just to clear it.
pub(crate) const HF_MASK_VALID: u8 = 16;

pub(crate) const NO_PARENT: u32 = u32::MAX;

/// The per-node data the frame loops read, kept apart from the big `Node` and `Rec` so the loops walk dense memory (12 bytes/node).
#[derive(Clone, Copy)]
pub(crate) struct Hot {
    /// Nodes with per-frame work in this subtree, itself included.
    pub busy: u32,
    /// Parent node index, or `NO_PARENT`.
    pub parent: u32,
    /// `INV_*` bits: which cached values are stale.
    pub inv: u8,
    pub cflags: u8,
    pub flags: u8,
    /// The leaf's blending could not be drawn exactly (see `EmitStats::blend_approximated`).
    pub approx: bool,
}

impl Hot {
    pub fn new(leaf: bool) -> Hot {
        Hot {
            busy: 0,
            parent: NO_PARENT,
            inv: INV_ALL,
            cflags: 0,
            flags: HF_PRESENT | if leaf { HF_LEAF } else { 0 },
            approx: false,
        }
    }

    #[inline]
    pub fn present(self) -> bool {
        self.flags & HF_PRESENT != 0
    }
    #[inline]
    pub fn set_present(&mut self, v: bool) {
        if v { self.flags |= HF_PRESENT } else { self.flags &= !HF_PRESENT }
    }
    #[inline]
    pub fn leaf(self) -> bool {
        self.flags & HF_LEAF != 0
    }
    #[inline]
    pub fn alive(self) -> bool {
        self.flags & HF_ALIVE != 0
    }
    #[inline]
    pub fn set_alive(&mut self, v: bool) {
        if v { self.flags |= HF_ALIVE } else { self.flags &= !HF_ALIVE }
    }
    #[inline]
    pub fn own_busy(self) -> bool {
        self.flags & HF_OWN_BUSY != 0
    }
    #[inline]
    pub fn set_own_busy(&mut self, v: bool) {
        if v { self.flags |= HF_OWN_BUSY } else { self.flags &= !HF_OWN_BUSY }
    }
    pub fn mask_valid(self) -> bool {
        self.flags & HF_MASK_VALID != 0
    }
    pub fn set_mask_valid(&mut self, v: bool) {
        if v { self.flags |= HF_MASK_VALID } else { self.flags &= !HF_MASK_VALID }
    }
}

/// Cached `DrawInfo` and `DrawColourInfo` per node, kept out of `Node` and `Hot`.
#[derive(Clone, Copy)]
pub(crate) struct CachedDraw {
    pub di: DrawInfo,
    pub ci: DrawColourInfo,
    /// The node's `DrawSize` as computed by the last `compute`/`read_geometry`, valid while `size_valid`
    /// (cleared by `inv_size` of the node or of an ancestor it is relatively sized against, by
    /// `clear_drawn` on detach/death, and on `add_internal`; the global `Tree::size_epoch` is kept for
    /// `Circulars`-style whole-tree checks, but one node's resize no longer invalidates every cache).
    pub draw_size: Vec2,
    pub size_valid: bool,
    /// Alive and present, with every ancestor alive and present ("drawn"), as of the last
    /// `compute`/`read_geometry`. Cleared eagerly for a subtree when its presence or aliveness
    /// ends (`sync_present`, life checks, `unlink`), so a clean node (`inv == 0`) reads it in O(1).
    pub drawn: bool,
}

impl CachedDraw {
    pub const INITIAL: CachedDraw = CachedDraw { di: DrawInfo::IDENTITY, ci: DrawColourInfo::ROOT, draw_size: Vec2::ZERO, size_valid: false, drawn: false };
}

impl Tree {
    // ---- invalidation ----

    /// `Drawable.DrawInfo` of `id` and of every alive descendant is stale.
    pub(crate) fn inv_di(&mut self, id: NodeId) {
        self.input_generation += 1;
        // maskingBacking / childMaskingBoundsBacking: DrawInfo
        self.inv_mask(id);
        let h = &mut self.hot[id.0 as usize];
        if h.inv & INV_DI != 0 {
            return;
        }
        let was = h.inv;
        h.inv |= INV_DI;
        if was == 0 {
            self.dirty_roots.push(id);
        }
        if !h.leaf() {
            self.inv_children(id, INV_DI);
        }
    }

    /// `Drawable.DrawColourInfo` of `id` and of every alive descendant is stale.
    pub(crate) fn inv_ci(&mut self, id: NodeId) {
        let h = &mut self.hot[id.0 as usize];
        if h.inv & INV_CI != 0 {
            return;
        }
        let was = h.inv;
        h.inv |= INV_CI;
        if was == 0 {
            self.dirty_roots.push(id);
        }
        if !h.leaf() {
            self.inv_children(id, INV_CI);
        }
    }

    /// A leaf's drawn geometry (size, text, font size) changed.
    pub(crate) fn inv_geo(&mut self, id: NodeId) {
        let h = &mut self.hot[id.0 as usize];
        let was = h.inv;
        h.inv |= INV_GEO;
        if was == 0 {
            self.dirty_roots.push(id);
        }
    }

    fn inv_children(&mut self, id: NodeId, bit: u8) {
        let mut i = 0;
        while i < self.nodes[id.0 as usize].alive.len() {
            let c = self.nodes[id.0 as usize].alive[i];
            i += 1;
            let h = &mut self.hot[c.0 as usize];
            if h.inv & bit == 0 {
                h.inv |= bit;
                let leaf = h.leaf();
                // A leaf's `mask_valid`/`child_mask_bounds` are never read (the masking pass tracks composites
                // only, and nothing sets them on a leaf), so clearing them there is a no-op skipped here.
                if bit == INV_DI && !leaf {
                    h.set_mask_valid(false);
                    self.mask_bounds[c.0 as usize] = None;
                }
                if !leaf {
                    self.inv_children(c, bit);
                }
            }
        }
    }

    /// Flags everything of `id` and its alive subtree (the node comes back to life or to presence, and nothing about its
    /// cached values can be trusted).
    pub(crate) fn force_inv(&mut self, id: NodeId) {
        let h = &mut self.hot[id.0 as usize];
        h.inv = INV_ALL;
        let leaf = h.leaf();
        self.dirty_roots.push(id);
        if !leaf {
            self.force_inv_children(id);
        }
    }

    fn force_inv_children(&mut self, id: NodeId) {
        let mut i = 0;
        while i < self.nodes[id.0 as usize].alive.len() {
            let c = self.nodes[id.0 as usize].alive[i];
            i += 1;
            let h = &mut self.hot[c.0 as usize];
            h.inv = INV_ALL;
            if !h.leaf() {
                self.force_inv_children(c);
            }
        }
    }

    /// `Invalidation.DrawSize` of `id` itself: draw size changed (own size or relative size axes, or the parent's size for a
    /// relatively sized node). Children see their parent's `ChildSize` change.
    pub(crate) fn inv_size(&mut self, id: NodeId) {
        self.size_epoch += 1;
        self.draw_cache[id.0 as usize].size_valid = false;
        let kind = self.nodes[id.0 as usize].kind;
        if kind == Kind::FillFlow || kind == Kind::Grid {
            self.mark_layout(id);
        }
        self.inv_di(id);
        if kind.is_composite() {
            self.inv_children_space(id);
        } else {
            self.inv_geo(id);
        }
    }

    /// The space the children live in (`ChildSize`, `ChildOffset`, `RelativeChildSize/Offset`) changed:
    /// `CompositeDrawable.OnInvalidate` for `Invalidation.DrawSize`.
    pub(crate) fn inv_children_space(&mut self, id: NodeId) {
        // Delegates can hit an attached child before it joins the alive list.
        self.input_generation += 1;
        self.size_epoch += 1;
        let mut i = 0;
        while i < self.nodes[id.0 as usize].alive.len() {
            let c = self.nodes[id.0 as usize].alive[i];
            i += 1;
            // RequiredParentSizeToFit invalidations also invalidate the children's DrawInfo
            self.inv_di(c);
            if self.nodes[c.0 as usize].relative_size_axes != Axes::NONE {
                self.inv_size(c);
                // the invalidation comes from the parent: a SpriteText lays its characters out again when it is next read (its
                // own size write then tells the parent; nothing tells the parent before)
                self.mark_text_from_parent(c);
            }
        }
        // Relatively sized children that are not alive keep a cached `DrawSize` the walk above does not
        // reach (their `inv_size` is only called for alive children); clear theirs (and their relative
        // descendants') here, or a read of a dead node's size (the dump's) would return the stale value.
        let mut i = 0;
        while i < self.nodes[id.0 as usize].children.len() {
            let c = self.nodes[id.0 as usize].children[i];
            i += 1;
            if self.nodes[c.0 as usize].relative_size_axes != Axes::NONE && !self.hot[c.0 as usize].alive() {
                self.clear_size_relative(c);
            }
        }
    }

    /// Clears the cached `DrawSize` validity of `id` and of every descendant relatively sized against it
    /// (through relative links only: a non-relatively sized node's draw size does not depend on its parent,
    /// so nothing below it can have gone stale from above).
    pub(crate) fn clear_size_relative(&mut self, id: NodeId) {
        self.draw_cache[id.0 as usize].size_valid = false;
        let mut i = 0;
        while i < self.nodes[id.0 as usize].children.len() {
            let c = self.nodes[id.0 as usize].children[i];
            i += 1;
            if self.nodes[c.0 as usize].relative_size_axes != Axes::NONE {
                self.clear_size_relative(c);
            }
        }
    }

    /// `Parent.Invalidate(.., InvalidationSource.Child)`: a child's geometry or presence changed, which can change the parent's
    /// flow layout (`FlowContainer.childLayout`) and auto size (`childrenSizeDependencies`). `axes` is `Some` for the position and
    /// size fast path (`InvalidateChildrenSizeDependencies`, which ignores bypassed and non-auto-sized axes).
    pub(crate) fn child_changed(&mut self, id: NodeId, axes: Option<Axes>) {
        let Some(p) = self.nodes[id.0 as usize].parent else { return };
        let pn = &self.nodes[p.0 as usize];
        let (kind, auto, cell) = (pn.kind, pn.auto_size_axes, pn.grid_cell);
        if kind == Kind::FillFlow || kind == Kind::Grid {
            self.mark_layout(p);
        }
        if cell {
            // CellContainer.OnInvalidate: a child's change reaches the grid (`RequiredParentSizeToFit | Presence`)
            if let Some(g) = self.nodes[p.0 as usize].parent {
                self.mark_layout(g);
            }
        }
        if auto == Axes::NONE {
            // `Invalidate(.., InvalidationSource.Child)` (not the size and position fast path, which keeps a valid state valid): the
            // composite's childrenSizeDependencies go stale, which makes a masked away composite update its children once
            if axes.is_none() {
                self.mark_csd_invalid(p);
            }
        } else {
            if let Some(a) = axes {
                let bypass = self.nodes[id.0 as usize].bypass_auto_size_axes();
                if a.0 & !bypass.0 & auto.0 == 0 {
                    return;
                }
            }
            self.mark_autosize(p);
        }
    }

    pub(crate) fn mark_layout(&mut self, id: NodeId) {
        let n = &mut self.nodes[id.0 as usize];
        if (n.kind == Kind::FillFlow || n.kind == Kind::Grid) && !n.layout_dirty {
            n.layout_dirty = true;
            self.sync_busy(id);
        }
    }

    /// `childrenSizeDependencies.Invalidate()` of a composite that is not auto-sized.
    pub(crate) fn mark_csd_invalid(&mut self, id: NodeId) {
        let n = &mut self.nodes[id.0 as usize];
        if !n.csd_invalid {
            n.csd_invalid = true;
            self.sync_busy(id);
        }
    }

    pub(crate) fn mark_autosize(&mut self, id: NodeId) {
        let n = &mut self.nodes[id.0 as usize];
        if n.auto_size_axes != Axes::NONE && !n.autosize_dirty {
            n.autosize_dirty = true;
            self.sync_busy(id);
        }
    }

    /// Clears the cached `drawn` bit of `id` and every node under it (their cached values may say
    /// "drawn" while an ancestor is not present/alive any more).
    pub(crate) fn clear_drawn(&mut self, id: NodeId) {
        self.draw_cache[id.0 as usize].drawn = false;
        // Detaching/dying changes the parent factor a relatively sized node's draw size reads: drop the
        // cached size for the whole subtree (the next refresh or read recomputes it).
        self.draw_cache[id.0 as usize].size_valid = false;
        let mut i = 0;
        while i < self.nodes[id.0 as usize].children.len() {
            let c = self.nodes[id.0 as usize].children[i];
            i += 1;
            self.clear_drawn(c);
        }
    }

    /// Is `id` drawn: alive and present, with every ancestor alive and present? O(1) for a clean
    /// node (its cached `drawn` bit, kept in step by `compute` and the presence/aliveness
    /// transitions); otherwise the ancestor walk.
    pub fn is_drawn(&self, id: NodeId) -> bool {
        if !self.reference && self.hot[id.0 as usize].inv == 0 {
            return self.draw_cache[id.0 as usize].drawn;
        }
        let mut at = Some(id);
        while let Some(n) = at {
            let node = &self.nodes[n.0 as usize];
            if !node.is_present() || !node.is_alive {
                return false;
            }
            at = node.parent;
        }
        true
    }

    /// `Invalidation.Presence`: after anything that can change `IsPresent`.
    pub(crate) fn sync_present(&mut self, id: NodeId) {
        let now = self.nodes[id.0 as usize].is_present();
        if now == self.hot[id.0 as usize].present() {
            return;
        }
        self.input_generation += 1;
        self.hot[id.0 as usize].set_present(now);
        if !now {
            self.clear_drawn(id);
        }
        // Invalidation.Presence
        self.inv_mask_presence(id);
        if now {
            self.load_dirty = true;
            // while not present the subtree was skipped by `refresh`
            self.force_inv(id);
        }
        self.child_changed(id, None);
    }

    /// Keeps `Hot::cflags` (what the walk counts for a container) in step.
    pub(crate) fn sync_cflags(&mut self, id: NodeId) {
        let n = &self.nodes[id.0 as usize];
        let f = (if n.masking { CF_MASKING } else { 0 })
            | (if n.proxied { CF_PROXIED } else { 0 })
            | (if n.proxy_of.is_some() { CF_PROXY } else { 0 })
            | (if n.buffered.is_some() { CF_BUFFERED } else { 0 })
            | (if n.segmented.is_some() { CF_SEGMENTED } else { 0 });
        self.hot[id.0 as usize].cflags = f;
    }

    // ---- per-frame work accounting ----

    fn tf_active(n: &Node) -> bool {
        n.trackers.iter().any(|t| !t.transforms.is_empty()) || (!n.remove_completed_transforms && !n.trackers.is_empty())
    }

    pub(crate) fn wants_busy(n: &Node) -> bool {
        Self::tf_active(n) || n.kind == Kind::Triangles || n.timed_children > 0 || n.life_dirty || n.layout_dirty || n.autosize_dirty || n.csd_invalid || n.waiting_prepare
    }

    /// Recomputes whether `id` itself has per-frame work and, if that changed, adjusts the counts up the chain.
    pub(crate) fn sync_busy(&mut self, id: NodeId) {
        let want = Self::wants_busy(&self.nodes[id.0 as usize]);
        let h = &mut self.hot[id.0 as usize];
        if want != h.own_busy() {
            h.set_own_busy(want);
            self.busy_adjust(id, if want { 1 } else { -1 });
        }
    }

    pub(crate) fn busy_adjust(&mut self, id: NodeId, delta: i32) {
        let mut cur = id.0;
        while cur != NO_PARENT {
            let h = &mut self.hot[cur as usize];
            h.busy = h.busy.wrapping_add(delta as u32);
            cur = h.parent;
        }
    }

    // ---- refresh ----

    /// Brings every cached value (`DrawInfo`, `DrawColourInfo`, leaf records) up to date. `Tree::update` calls this; call it
    /// after changing properties without an update if the tree is then emitted.
    pub fn refresh(&mut self) {
        self.flush_text();
        if self.reference {
            self.force_inv(NodeId(0));
        }
        let mut roots = std::mem::take(&mut self.dirty_roots);
        for r in roots.drain(..) {
            self.refresh_root(r);
        }
        // roots pushed while refreshing (none expected) are kept for the next call
        roots.append(&mut self.dirty_roots);
        self.dirty_roots = roots;
    }

    /// Are the caches up to date (no `refresh` pending)?
    pub fn is_refreshed(&self) -> bool {
        self.dirty_roots.is_empty()
    }

    fn refresh_root(&mut self, id: NodeId) {
        if self.hot[id.0 as usize].inv == 0 {
            return;
        }
        // Only nodes that are drawn are computed: all ancestors alive and present, none of them flagged (a flagged ancestor is a
        // root of its own and computes this subtree). Walk dense `hot` only!
        let mut cur = id.0;
        loop {
            let h = self.hot[cur as usize];
            if !h.alive() || !h.present() {
                return;
            }
            if h.parent == NO_PARENT {
                break;
            }
            let p = h.parent;
            if self.hot[p as usize].inv & (INV_DI | INV_CI) != 0 {
                return;
            }
            cur = p;
        }
        let (pdi, pci) = match self.hot[id.0 as usize].parent {
            NO_PARENT => (DrawInfo::IDENTITY, DrawColourInfo::ROOT),
            p => {
                let dc = self.draw_cache[p as usize];
                (dc.di, dc.ci)
            }
        };
        // The parent's geometry (`Geom`, geometry.rs), computed once here (one ancestor walk); `compute`
        // threads it down so no node below re-walks its ancestors for its draw size, anchor or origin.
        let pgeom = match self.hot[id.0 as usize].parent {
            NO_PARENT => None,
            p => Some(self.geom_of(NodeId(p))),
        };
        self.compute(id, &pdi, &pci, pgeom.as_ref());
    }

    fn compute(&mut self, id: NodeId, pdi: &DrawInfo, pci: &DrawColourInfo, pgeom: Option<&crate::geometry::Geom>) {
        let h = self.hot[id.0 as usize];
        let inv = h.inv;
        let di_stale = inv & INV_DI != 0;
        // The node's own draw size (from the threaded parent geometry, `Geom` in geometry.rs) is reused for
        // its colour interpolation, its origin and the geometry handed to its children.
        let (di, draw_size) = if di_stale {
            let (di, draw_size) = self.child_draw_info_with(id, pdi, pgeom);
            self.draw_cache[id.0 as usize].di = di;
            (di, draw_size)
        } else {
            (self.draw_cache[id.0 as usize].di, self.draw_size_with(id, pgeom))
        };
        // `compute` only runs on drawn nodes (alive+present chain checked by `refresh_root`, present
        // children recursed below): record the draw size and the drawn bit for O(1) reads.
        {
            let dc = &mut self.draw_cache[id.0 as usize];
            dc.draw_size = draw_size;
            dc.size_valid = true;
            dc.drawn = true;
        }
        // a gradient parent colour is interpolated over the child's quad, so it depends on the DrawInfo too
        let ci_stale = inv & INV_CI != 0 || (di_stale && !pci.colour.has_single_colour);
        let ci = if ci_stale {
            let ci = self.child_draw_colour_info_with(id, pci, pdi, &di, draw_size, pgeom);
            self.draw_cache[id.0 as usize].ci = ci;
            ci
        } else {
            self.draw_cache[id.0 as usize].ci
        };
        self.hot[id.0 as usize].inv = 0;
        if h.leaf() {
            if di_stale || ci_stale || inv & INV_GEO != 0 {
                self.refresh_leaf(id, &di, &ci, di_stale || inv & INV_GEO != 0);
            }
        } else {
            if di_stale || ci_stale || inv & INV_GEO != 0 {
                if h.cflags & CF_MASKING != 0 {
                    let m = composite_masking(self, id, &di, &ci);
                    let slot = &mut self.nodes[id.0 as usize].cmask;
                    match (m, slot.as_deref_mut()) {
                        (Some(m), Some(old)) => *old = m,
                        (Some(m), None) => *slot = Some(Box::new(m)),
                        (None, _) => *slot = None,
                    }
                } else {
                    self.nodes[id.0 as usize].cmask = None;
                }
            }
            if di_stale || ci_stale {
                let geom = self.geom_below(id, draw_size);
                let mut i = 0;
                while i < self.nodes[id.0 as usize].alive.len() {
                    let c = self.nodes[id.0 as usize].alive[i];
                    i += 1;
                    if self.hot[c.0 as usize].present() {
                        self.compute(c, &di, &ci, Some(&geom));
                    }
                }
            }
        }
    }

    /// A leaf's record (and a text leaf's glyph quads, when the geometry changed) from fresh `DrawInfo` and `DrawColourInfo`.
    fn refresh_leaf(&mut self, id: NodeId, di: &DrawInfo, ci: &DrawColourInfo, geometry: bool) {
        if self.nodes[id.0 as usize].kind == Kind::Text && geometry {
            let mut parts = std::mem::take(&mut self.nodes[id.0 as usize].parts);
            text_parts_into(&self.nodes[id.0 as usize].text.as_deref().expect("text state").characters, di, &mut parts);
            self.nodes[id.0 as usize].parts = parts;
        }
        let mut approx = false;
        if self.nodes[id.0 as usize].kind == Kind::Triangles {
            let mut quads = std::mem::take(&mut self.nodes[id.0 as usize].triangles.as_deref_mut().expect("triangles state").quads);
            triangle_quads_into(self, id, di, ci, false, &mut approx, &mut quads);
            self.nodes[id.0 as usize].triangles.as_deref_mut().expect("triangles state").quads = quads;
        }
        let rec = leaf_rec(self, id, di, ci, false, &mut approx);
        self.recs[id.0 as usize] = rec;
        self.hot[id.0 as usize].approx = approx;
    }

    /// What a dump does in the framework: it reads every drawable's `Size`, `DrawInfo` and `DrawColourInfo`, and a read validates what it
    /// computed. A node the update does not reach (not alive, or under a node that is not present) is therefore as it was when it was
    /// first read, until something invalidates it: invalidations reach alive children only, and flow layouts and auto sizes are
    /// only computed by an update (an auto size also when its `Size` is read, which is what this does for the ones still pending).
    /// Call it after `update` before `dump` to reproduce what the oracle's dump shows for such nodes; a node that is alive and present
    /// is not changed by it. (osu-framework: `CompositeDrawable.Size/Width/Height` getters, `Drawable.DrawInfo` / `DrawColourInfo`
    /// layout members. PROVEN by the `load-state-*` fixtures.)
    pub fn read_all(&mut self) {
        self.refresh();
        self.settle_sizes(NodeId(0), true);
        // an auto size that changed here changes what is drawn
        self.refresh();
        self.read_geometry(NodeId(0), DrawInfo::IDENTITY, DrawColourInfo::ROOT, true);
    }

    /// Reading `Size`, `DrawSize` or `DrawWidth` of a composite in the framework computes its auto size first when it is stale, also when the
    /// node is not present and the update skipped it. This does that for `id` and the auto-sized nodes under it (the accessors here read
    /// what the update computed).
    /// (osu-framework: `CompositeDrawable.Size` getter -> `updateChildrenSizeDependencies`)
    pub fn read_size(&mut self, id: NodeId) {
        self.refresh();
        self.settle_sizes(id, false);
        self.refresh();
    }

    /// `CompositeDrawable.updateChildrenSizeDependencies` (what reading `Size` does) for every auto-sized node the update did not reach
    /// (it, or an ancestor, is not alive or not present) and whose auto size is stale, children first. The nodes the update did reach
    /// keep what it computed (in the framework they are valid, here a text laid out at the end of the frame can leave them marked).
    fn settle_sizes(&mut self, id: NodeId, parent_maintained: bool) {
        let h = self.hot[id.0 as usize];
        let maintained = parent_maintained && h.alive() && h.present();
        let mut i = 0;
        while i < self.nodes[id.0 as usize].children.len() {
            let c = self.nodes[id.0 as usize].children[i];
            i += 1;
            self.settle_sizes(c, maintained);
        }
        if !maintained && self.nodes[id.0 as usize].autosize_dirty && self.nodes[id.0 as usize].kind.is_composite() {
            self.update_auto_size(id);
            self.nodes[id.0 as usize].autosize_dirty = false;
            self.sync_busy(id);
        }
    }

    fn read_geometry(&mut self, id: NodeId, pdi: DrawInfo, pci: DrawColourInfo, drawn_above: bool) {
        let inv = self.hot[id.0 as usize].inv;
        let di_stale = inv & INV_DI != 0;
        let di = if di_stale {
            let di = self.child_draw_info(id, &pdi);
            self.draw_cache[id.0 as usize].di = di;
            di
        } else {
            self.draw_cache[id.0 as usize].di
        };
        let ci_stale = inv & INV_CI != 0 || (di_stale && !pci.colour.has_single_colour);
        let ci = if ci_stale {
            let ci = self.child_draw_colour_info(id, &pci, &pdi, &di);
            self.draw_cache[id.0 as usize].ci = ci;
            ci
        } else {
            self.draw_cache[id.0 as usize].ci
        };
        let h = self.hot[id.0 as usize];
        let drawn = drawn_above && h.alive() && h.present();
        {
            let ds = self.draw_size(id);
            let dc = &mut self.draw_cache[id.0 as usize];
            dc.draw_size = ds;
            dc.size_valid = true;
            dc.drawn = drawn;
        }
        // the leaf record and the glyph quads (INV_GEO) are not part of what a dump reads, and are left to `refresh`
        self.hot[id.0 as usize].inv &= !(INV_DI | INV_CI);
        let mut i = 0;
        while i < self.nodes[id.0 as usize].children.len() {
            let c = self.nodes[id.0 as usize].children[i];
            i += 1;
            self.read_geometry(c, di, ci, drawn);
        }
    }

    /// Test hook: every drawn node's cached `DrawInfo`, `DrawColourInfo` and leaf record equals what is computed from the
    /// properties from scratch (bit for bit). Call after `update`.
    pub fn check_caches(&self) -> Result<(), String> {
        if !self.dirty_roots.is_empty() {
            return Err("refresh is pending".into());
        }
        self.check_busy(NodeId(0))?;
        if !self.hot[0].present() {
            // nothing is drawn, and nothing below is kept up to date
            return Ok(());
        }
        self.check_node(NodeId(0), &DrawInfo::IDENTITY, &DrawColourInfo::ROOT)
    }

    /// `Hot::busy` is the node's own work plus its children's, and the own work is what `sync_busy` would decide.
    fn check_busy(&self, id: NodeId) -> Result<u32, String> {
        let n = &self.nodes[id.0 as usize];
        let h = self.hot[id.0 as usize];
        let want = Self::wants_busy(n);
        if want != h.own_busy() {
            return Err(format!("node {id:?} {:?}: own work is {want}, but own_busy is {}", n.name, h.own_busy()));
        }
        let timed = n.children.iter().filter(|c| self.nodes[c.0 as usize].lifetime_start != f64::MIN || self.nodes[c.0 as usize].lifetime_end != f64::MAX).count() as u32;
        if timed != n.timed_children {
            return Err(format!("node {id:?} {:?}: {timed} children have a lifetime, timed_children is {}", n.name, n.timed_children));
        }
        let mut sum = h.own_busy() as u32;
        for c in &n.children {
            sum += self.check_busy(*c)?;
        }
        if sum != h.busy {
            return Err(format!("node {id:?} {:?}: busy is {}, the subtree has {sum}", n.name, h.busy));
        }
        Ok(sum)
    }

    fn check_node(&self, id: NodeId, pdi: &DrawInfo, pci: &DrawColourInfo) -> Result<(), String> {
        let n = &self.nodes[id.0 as usize];
        let h = self.hot[id.0 as usize];
        let dc = self.draw_cache[id.0 as usize];
        if h.inv != 0 {
            return Err(format!("node {id:?} {:?} is still flagged ({})", n.name, h.inv));
        }
        let di = self.child_draw_info(id, pdi);
        let ci = self.child_draw_colour_info(id, pci, pdi, &di);
        if format!("{di:?}") != format!("{:?}", dc.di) {
            return Err(format!("node {id:?} {:?}: cached DrawInfo {:?} != {:?}", n.name, dc.di, di));
        }
        if format!("{ci:?}") != format!("{:?}", dc.ci) {
            return Err(format!("node {id:?} {:?}: cached DrawColourInfo {:?} != {:?}", n.name, dc.ci, ci));
        }
        if n.is_present() != h.present() {
            return Err(format!("node {id:?} {:?}: cached presence is wrong", n.name));
        }
        if h.leaf() {
            let mut approx = false;
            let rec = leaf_rec(self, id, &di, &ci, false, &mut approx);
            if format!("{rec:?}") != format!("{:?}", self.recs[id.0 as usize]) || approx != h.approx {
                return Err(format!("node {id:?} {:?}: cached record {:?} != {:?}", n.name, self.recs[id.0 as usize], rec));
            }
            if n.kind == Kind::Triangles {
                let mut quads = Vec::new();
                let mut a = false;
                triangle_quads_into(self, id, &di, &ci, false, &mut a, &mut quads);
                let have = n.triangles.as_deref().map(|t| &t.quads[..]).unwrap_or(&[]);
                if format!("{quads:?}") != format!("{have:?}") {
                    return Err(format!("node {id:?} {:?}: cached triangle quads differ", n.name));
                }
            }
            if n.kind == Kind::Text {
                let mut parts = Vec::new();
                text_parts_into(&n.text.as_deref().expect("text state").characters, &di, &mut parts);
                if format!("{parts:?}") != format!("{:?}", n.parts) {
                    return Err(format!("node {id:?} {:?}: cached glyph quads differ", n.name));
                }
            }
        } else {
            let m = composite_masking(self, id, &di, &ci);
            if format!("{m:?}") != format!("{:?}", n.cmask.as_deref()) {
                return Err(format!("node {id:?} {:?}: cached masking record {:?} != {:?}", n.name, n.cmask, m));
            }
            for c in &n.alive {
                if self.nodes[c.0 as usize].is_present() {
                    self.check_node(*c, &di, &ci)?;
                }
            }
        }
        Ok(())
    }

    /// Reference mode: every frame does all the work, as before the caches existed (loads, life checks, flow layouts, auto
    /// sizes, and a full recompute of every cache). For tests and benches; slow.
    pub fn set_reference_mode(&mut self, on: bool) {
        self.reference = on;
    }
}

impl Tree {
    /// Fast path for `change_child_depth`: when `depth` keeps `child` between its neighbours in the
    /// sorted `children` list, update the field in place without removing/reinserting.
    pub(crate) fn try_update_depth_in_place(&mut self, parent: NodeId, child: NodeId, depth: f32) -> bool {
        let kids = &self.nodes[parent.0 as usize].children;
        let Some(idx) = kids.iter().position(|&c| c == child) else { return false };
        let cid = self.nodes[child.0 as usize].child_id;
        let key = |n: NodeId| (self.nodes[n.0 as usize].depth, self.nodes[n.0 as usize].child_id);
        let prev_ok = idx == 0 || { let (pd, pi) = key(kids[idx - 1]); pd > depth || (pd == depth && pi < cid) };
        let next_ok = idx + 1 == kids.len() || { let (nd, ni) = key(kids[idx + 1]); depth > nd || (depth == nd && cid < ni) };
        if prev_ok && next_ok {
            self.nodes[child.0 as usize].depth = depth;
            self.input_generation += 1;
            self.mark_layout(parent);
            return true;
        }
        false
    }
}
