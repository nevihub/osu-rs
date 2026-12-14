//! The tree's load states: `Drawable.Load` of subtrees and the `Ready` -> `Loaded` step an update frame makes,
//! split from `tree.rs` (a child module of it, so it reads the tree's private state as before).
//!
//! framework: osu.Framework/Graphics/{Drawable, Containers/CompositeDrawable}.cs
use super::*;

impl Tree {
    /// framework: `Drawable.Load` of a subtree: the node and every child, whether alive or not (`CompositeDrawable.load` loads all
    /// children aggressively), become `Ready`; each composite then decides which of its children are alive
    /// (`LoadAsyncComplete` -> `CheckChildrenLife`), children before their parent. Nothing else about a node is touched: it is
    /// `Loaded` (`LoadComplete`) only once an update frame reaches it.
    pub(crate) fn load_subtree(&mut self, id: NodeId) {
        if self.nodes[id.0 as usize].load_state != LoadState::NotLoaded {
            return;
        }
        self.nodes[id.0 as usize].load_state = LoadState::Ready;
        self.pending_loaded.push(id);
        self.load_dirty = true;
        let mut i = 0;
        while i < self.nodes[id.0 as usize].children.len() {
            let c = self.nodes[id.0 as usize].children[i];
            self.load_subtree(c);
            i += 1;
        }
        if self.nodes[id.0 as usize].kind.is_composite() {
            let clock = self.clock_of(id);
            self.update_children_life(id, clock);
        }
    }

    /// Reference mode: the load of every node, depth first as before the work lists existed.
    pub(super) fn reference_load(&mut self, id: NodeId, inherited: ClockId) {
        let clock = self.nodes[id.0 as usize].clock.unwrap_or(inherited);
        self.load_node(id);
        let mut i = 0;
        while i < self.nodes[id.0 as usize].children.len() {
            let c = self.nodes[id.0 as usize].children[i];
            self.reference_load(c, clock);
            i += 1;
        }
    }

    /// Pause child updates between a host's layout passes. Already loaded children keep
    /// their layout, and new ones stay Ready until the next pass after resuming.
    pub fn defer_child_updates(&mut self, id: NodeId, defer: bool) {
        self.n(id).defer_child_updates = defer;
        self.load_dirty = true;
    }

    /// `Drawable.UpdateSubTree` -> `loadComplete`: a `Ready` node becomes `Loaded` when an update frame reaches it, which takes an alive
    /// node (the root always) whose parent is `Loaded` and present (`CompositeDrawable.UpdateSubTree` goes on to the children only while
    /// it is present). A node that is not alive, or that has a non-present ancestor, stays `Ready` (STRONG: read in `Drawable.UpdateSubTree`
    /// and `CompositeDrawable.UpdateSubTree`; PROVEN for the shapes of the `load-state` fixtures).
    pub(super) fn settle_loaded(&mut self) {
        if !self.load_dirty || self.pending_loaded.is_empty() {
            self.load_dirty = false;
            return;
        }
        self.load_dirty = false;
        let mut i = 0;
        let mut progressed = false;
        while i < self.pending_loaded.len() {
            let id = self.pending_loaded[i];
            i += 1;
            let n = &self.nodes[id.0 as usize];
            if n.load_state != LoadState::Ready {
                progressed = true;
                continue;
            }
            let reached = match n.parent {
                None => id == NodeId(0),
                Some(p) => n.is_alive && self.nodes[p.0 as usize].loaded() && !self.nodes[p.0 as usize].defer_child_updates && self.nodes[p.0 as usize].is_present(),
            };
            if reached {
                progressed = true;
                self.make_loaded(id);
            }
        }
        // anything still `Ready` is waiting for its ancestors; when nothing reached `Loaded` and every entry was
        // still `Ready`, the retain would keep the whole list unchanged, so it is skipped.
        if progressed {
            let nodes = &self.nodes;
            self.pending_loaded.retain(|id| nodes[id.0 as usize].load_state == LoadState::Ready);
        }
    }

    /// `loadComplete` of `id`, then of every alive child of it while it is present.
    pub(super) fn make_loaded(&mut self, id: NodeId) {
        self.input_generation += 1;
        self.nodes[id.0 as usize].load_state = LoadState::Loaded;
        if self.nodes[id.0 as usize].defer_child_updates || !self.nodes[id.0 as usize].is_present() {
            return;
        }
        let mut i = 0;
        while i < self.nodes[id.0 as usize].alive.len() {
            let c = self.nodes[id.0 as usize].alive[i];
            i += 1;
            if self.nodes[c.0 as usize].load_state == LoadState::Ready {
                self.make_loaded(c);
            }
        }
    }
}
