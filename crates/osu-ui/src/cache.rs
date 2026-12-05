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
use crate::emit::{composite_masking, leaf_rec, text_parts_into, Rec};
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

/// The per-node data the frame loops read, kept apart from the big `Node` so the loops walk dense memory.
#[derive(Clone, Copy)]
pub(crate) struct Hot {
    /// Nodes with per-frame work in this subtree, itself included.
    pub busy: u32,
    /// `Drawable.IsPresent`, kept in step by the setters.
    pub present: bool,
    pub leaf: bool,
    pub cflags: u8,
    /// The leaf's blending could not be drawn exactly (see `EmitStats::blend_approximated`).
    pub approx: bool,
    pub rec: Rec,
}

impl Hot {
    pub fn new(leaf: bool) -> Hot {
        Hot { busy: 0, present: true, leaf, cflags: 0, approx: false, rec: Rec::None }
    }
}

impl Tree {
    // ---- invalidation ----

    /// `Drawable.DrawInfo` of `id` and of every alive descendant is stale.
    pub(crate) fn inv_di(&mut self, id: NodeId) {
        let n = &mut self.nodes[id.0 as usize];
        if n.inv & INV_DI != 0 {
            return;
        }
        let was = n.inv;
        n.inv |= INV_DI;
        if was == 0 {
            self.dirty_roots.push(id);
        }
        self.inv_children(id, INV_DI);
    }

    /// `Drawable.DrawColourInfo` of `id` and of every alive descendant is stale.
    pub(crate) fn inv_ci(&mut self, id: NodeId) {
        let n = &mut self.nodes[id.0 as usize];
        if n.inv & INV_CI != 0 {
            return;
        }
        let was = n.inv;
        n.inv |= INV_CI;
        if was == 0 {
            self.dirty_roots.push(id);
        }
        self.inv_children(id, INV_CI);
    }

    /// A leaf's drawn geometry (size, text, font size) changed.
    pub(crate) fn inv_geo(&mut self, id: NodeId) {
        let n = &mut self.nodes[id.0 as usize];
        let was = n.inv;
        n.inv |= INV_GEO;
        if was == 0 {
            self.dirty_roots.push(id);
        }
    }

    fn inv_children(&mut self, id: NodeId, bit: u8) {
        let mut i = 0;
        while i < self.nodes[id.0 as usize].alive.len() {
            let c = self.nodes[id.0 as usize].alive[i];
            i += 1;
            let n = &mut self.nodes[c.0 as usize];
            if n.inv & bit == 0 {
                n.inv |= bit;
                self.inv_children(c, bit);
            }
        }
    }

    /// Flags everything of `id` and its alive subtree (the node comes back to life or to presence, and nothing about its
    /// cached values can be trusted).
    pub(crate) fn force_inv(&mut self, id: NodeId) {
        self.nodes[id.0 as usize].inv = INV_ALL;
        self.dirty_roots.push(id);
        self.force_inv_children(id);
    }

    fn force_inv_children(&mut self, id: NodeId) {
        let mut i = 0;
        while i < self.nodes[id.0 as usize].alive.len() {
            let c = self.nodes[id.0 as usize].alive[i];
            i += 1;
            self.nodes[c.0 as usize].inv = INV_ALL;
            self.force_inv_children(c);
        }
    }

    /// `Invalidation.DrawSize` of `id` itself: draw size changed (own size or relative size axes, or the parent's size for a
    /// relatively sized node). Children see their parent's `ChildSize` change.
    pub(crate) fn inv_size(&mut self, id: NodeId) {
        self.size_epoch += 1;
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
        if auto != Axes::NONE {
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

    pub(crate) fn mark_autosize(&mut self, id: NodeId) {
        let n = &mut self.nodes[id.0 as usize];
        if n.auto_size_axes != Axes::NONE && !n.autosize_dirty {
            n.autosize_dirty = true;
            self.sync_busy(id);
        }
    }

    /// `Invalidation.Presence`: after anything that can change `IsPresent`.
    pub(crate) fn sync_present(&mut self, id: NodeId) {
        let now = self.nodes[id.0 as usize].is_present();
        if now == self.hot[id.0 as usize].present {
            return;
        }
        self.hot[id.0 as usize].present = now;
        if now {
            // while not present the subtree was skipped by `refresh`
            self.force_inv(id);
        }
        self.child_changed(id, None);
    }

    /// Keeps `Hot::cflags` (what the walk counts for a container) in step.
    pub(crate) fn sync_cflags(&mut self, id: NodeId) {
        let n = &self.nodes[id.0 as usize];
        let f = (if n.masking { CF_MASKING } else { 0 }) | (if n.proxied { CF_PROXIED } else { 0 }) | (if n.proxy_of.is_some() { CF_PROXY } else { 0 });
        self.hot[id.0 as usize].cflags = f;
    }

    // ---- per-frame work accounting ----

    fn tf_active(n: &Node) -> bool {
        n.trackers.iter().any(|t| !t.transforms.is_empty()) || (!n.remove_completed_transforms && !n.trackers.is_empty())
    }

    /// Recomputes whether `id` itself has per-frame work and, if that changed, adjusts the counts up the chain.
    pub(crate) fn sync_busy(&mut self, id: NodeId) {
        let n = &self.nodes[id.0 as usize];
        let want = Self::tf_active(n) || n.kind == Kind::Triangles || n.timed_children > 0 || n.life_dirty || n.layout_dirty || n.autosize_dirty;
        if want != n.own_busy {
            self.nodes[id.0 as usize].own_busy = want;
            self.busy_adjust(id, if want { 1 } else { -1 });
        }
    }

    pub(crate) fn busy_adjust(&mut self, id: NodeId, delta: i32) {
        let mut cur = Some(id);
        while let Some(c) = cur {
            let h = &mut self.hot[c.0 as usize];
            h.busy = h.busy.wrapping_add(delta as u32);
            cur = self.nodes[c.0 as usize].parent;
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
        if self.nodes[id.0 as usize].inv == 0 {
            return;
        }
        // Only nodes that are drawn are computed: all ancestors alive and present, none of them flagged (a flagged ancestor is a
        // root of its own and computes this subtree).
        let mut cur = id;
        loop {
            let n = &self.nodes[cur.0 as usize];
            if !n.is_alive || !self.hot[cur.0 as usize].present {
                return;
            }
            match n.parent {
                None => break,
                Some(p) => {
                    if self.nodes[p.0 as usize].inv & (INV_DI | INV_CI) != 0 {
                        return;
                    }
                    cur = p;
                }
            }
        }
        let (pdi, pci) = match self.nodes[id.0 as usize].parent {
            Some(p) => (self.nodes[p.0 as usize].di, self.nodes[p.0 as usize].ci),
            None => (DrawInfo::IDENTITY, DrawColourInfo::ROOT),
        };
        self.compute(id, &pdi, &pci);
    }

    fn compute(&mut self, id: NodeId, pdi: &DrawInfo, pci: &DrawColourInfo) {
        let inv = self.nodes[id.0 as usize].inv;
        let di_stale = inv & INV_DI != 0;
        let di = if di_stale {
            let di = self.child_draw_info(id, pdi);
            self.nodes[id.0 as usize].di = di;
            di
        } else {
            self.nodes[id.0 as usize].di
        };
        // a gradient parent colour is interpolated over the child's quad, so it depends on the DrawInfo too
        let ci_stale = inv & INV_CI != 0 || (di_stale && !pci.colour.has_single_colour);
        let ci = if ci_stale {
            let ci = self.child_draw_colour_info(id, pci, pdi, &di);
            self.nodes[id.0 as usize].ci = ci;
            ci
        } else {
            self.nodes[id.0 as usize].ci
        };
        self.nodes[id.0 as usize].inv = 0;
        if self.hot[id.0 as usize].leaf {
            if di_stale || ci_stale || inv & INV_GEO != 0 {
                self.refresh_leaf(id, &di, &ci, di_stale || inv & INV_GEO != 0);
            }
        } else {
            if di_stale || ci_stale || inv & INV_GEO != 0 {
                let m = composite_masking(self, id, &di, &ci);
                let slot = &mut self.nodes[id.0 as usize].cmask;
                match (m, slot.as_deref_mut()) {
                    (Some(m), Some(old)) => *old = m,
                    (Some(m), None) => *slot = Some(Box::new(m)),
                    (None, _) => *slot = None,
                }
            }
            if di_stale || ci_stale {
                let mut i = 0;
                while i < self.nodes[id.0 as usize].alive.len() {
                    let c = self.nodes[id.0 as usize].alive[i];
                    i += 1;
                    if self.hot[c.0 as usize].present {
                        self.compute(c, &di, &ci);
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
        self.hot[id.0 as usize].rec = rec;
        self.hot[id.0 as usize].approx = approx;
    }

    /// Test hook: every drawn node's cached `DrawInfo`, `DrawColourInfo` and leaf record equals what is computed from the
    /// properties from scratch (bit for bit). Call after `update`.
    pub fn check_caches(&self) -> Result<(), String> {
        if !self.dirty_roots.is_empty() {
            return Err("refresh is pending".into());
        }
        self.check_busy(NodeId(0))?;
        if !self.hot[0].present {
            // nothing is drawn, and nothing below is kept up to date
            return Ok(());
        }
        self.check_node(NodeId(0), &DrawInfo::IDENTITY, &DrawColourInfo::ROOT)
    }

    /// `Hot::busy` is the node's own work plus its children's, and the own work is what `sync_busy` would decide.
    fn check_busy(&self, id: NodeId) -> Result<u32, String> {
        let n = &self.nodes[id.0 as usize];
        let want = Self::tf_active(n) || n.kind == Kind::Triangles || n.timed_children > 0 || n.life_dirty || n.layout_dirty || n.autosize_dirty;
        if want != n.own_busy {
            return Err(format!("node {id:?} {:?}: own work is {want}, but own_busy is {}", n.name, n.own_busy));
        }
        let timed = n.children.iter().filter(|c| self.nodes[c.0 as usize].lifetime_start != f64::MIN || self.nodes[c.0 as usize].lifetime_end != f64::MAX).count() as u32;
        if timed != n.timed_children {
            return Err(format!("node {id:?} {:?}: {timed} children have a lifetime, timed_children is {}", n.name, n.timed_children));
        }
        let mut sum = n.own_busy as u32;
        for c in &n.children {
            sum += self.check_busy(*c)?;
        }
        if sum != self.hot[id.0 as usize].busy {
            return Err(format!("node {id:?} {:?}: busy is {}, the subtree has {sum}", n.name, self.hot[id.0 as usize].busy));
        }
        Ok(sum)
    }

    fn check_node(&self, id: NodeId, pdi: &DrawInfo, pci: &DrawColourInfo) -> Result<(), String> {
        let n = &self.nodes[id.0 as usize];
        if n.inv != 0 {
            return Err(format!("node {id:?} {:?} is still flagged ({})", n.name, n.inv));
        }
        let di = self.child_draw_info(id, pdi);
        let ci = self.child_draw_colour_info(id, pci, pdi, &di);
        if format!("{di:?}") != format!("{:?}", n.di) {
            return Err(format!("node {id:?} {:?}: cached DrawInfo {:?} != {:?}", n.name, n.di, di));
        }
        if format!("{ci:?}") != format!("{:?}", n.ci) {
            return Err(format!("node {id:?} {:?}: cached DrawColourInfo {:?} != {:?}", n.name, n.ci, ci));
        }
        if n.is_present() != self.hot[id.0 as usize].present {
            return Err(format!("node {id:?} {:?}: cached presence is wrong", n.name));
        }
        if self.hot[id.0 as usize].leaf {
            let mut approx = false;
            let rec = leaf_rec(self, id, &di, &ci, false, &mut approx);
            if format!("{rec:?}") != format!("{:?}", self.hot[id.0 as usize].rec) || approx != self.hot[id.0 as usize].approx {
                return Err(format!("node {id:?} {:?}: cached record {:?} != {:?}", n.name, self.hot[id.0 as usize].rec, rec));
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
