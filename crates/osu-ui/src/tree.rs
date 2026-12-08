//! The tree: structure, properties, per-frame update (life, transforms, flow layout, autosize) and geometry.
//!
//! framework: osu.Framework/Graphics/{Drawable, Containers/CompositeDrawable, Containers/FillFlowContainer}.cs
//!
//! The public geometry accessors (`draw_size`, `draw_info`, `screen_space_draw_quad`, ...) compute from the properties on demand
//! and always reflect them. What a frame needs (`DrawInfo`, `DrawColourInfo`, what each leaf draws) is cached and recomputed
//! only when invalidated (`cache.rs`); the setters here do the invalidating. The only state that lags the properties is what the
//! framework also computes once per frame: flow positions and autosize results, written during `update`.

use crate::cache::*;
use crate::colour::{BlendingParameters, Color4, ColourInfo, DrawColourInfo};
use crate::easing::Easing;
use crate::math::*;
use crate::node::*;
use crate::text::{BuilderMode, FontUsage, TextBuilder, TextBuilderOptions, TextState, DEFAULT_NEVER_FIXED_WIDTH};
use crate::texture::Texture;
use crate::transform::{Member, Seq, SeqEvent, Value};
use osu_render::FontStore;

/// A `HitTest::Custom` function.
type HitFn = Box<dyn Fn(&Tree, NodeId, Vec2) -> bool>;

pub struct Tree {
    pub(crate) input_id: u64,
    pub(crate) input_generation: u64,
    /// Detached nodes are included; this makes zero a cheap, conservative test.
    pub(crate) focus_requests: usize,
    pub(crate) nodes: Vec<Node>,
    free: Vec<u32>,
    clocks: Vec<f64>,
    pub(crate) seqs: Vec<Option<Seq>>,
    pub(crate) free_seqs: Vec<u32>,
    /// The record buffers of freed sequences (their capacity is reused by the next sequences).
    pub(crate) seq_vec_pool: Vec<Vec<crate::transform::TfRec>>,
    /// Sequences created since the last sweep, and how many make the next sweep worthwhile.
    pub(crate) seq_created: u32,
    pub(crate) seq_sweep_at: u32,
    pub(crate) seq_live: Vec<bool>,
    pub(crate) next_uid: u64,
    pub(crate) events: Vec<SeqEvent>,
    /// Nodes added since the last update (their `load` is pending).
    pub(crate) unloaded: Vec<NodeId>,
    /// `Ready` nodes that no update frame has reached yet (`Loaded` is pending), see `settle_loaded`.
    pub(crate) pending_loaded: Vec<NodeId>,
    /// `settle_loaded` has something new to look at: a node became `Ready`, alive or present, or was attached.
    pub(crate) load_dirty: bool,
    /// `HitTest::Custom` functions.
    hit_fns: Vec<HitFn>,
    /// Object pools (`pool.rs`).
    pub(crate) pools: Vec<crate::pool::PoolData>,
    /// The hot, dense per-node data (`cache.rs`, 12 bytes/node), indexed like `nodes`.
    pub(crate) hot: Vec<Hot>,
    /// Cached `DrawInfo` and `DrawColourInfo` per node (`cache.rs`), indexed like `nodes`.
    pub(crate) draw_cache: Vec<CachedDraw>,
    /// Cached leaf draw records (`emit.rs`), indexed like `nodes`.
    pub(crate) recs: Vec<crate::emit::Rec>,
    /// Flagged nodes whose parent was clean when they were flagged: where `refresh` starts.
    pub(crate) dirty_roots: Vec<NodeId>,
    /// Nodes whose `IsMaskedAway` went stale (`mask.rs`): where the masking pass starts.
    pub(crate) mask_roots: Vec<NodeId>,
    pub(crate) mask_scratch: Vec<(u32, u32)>,
    /// The masking bounds of the root (`Game.ChildMaskingBounds`); `None`: the root's own screen-space bounds (`Parent == null`).
    pub(crate) screen_bounds: Option<RectF>,
    pub(crate) reference: bool,
    /// Each clock's time at the end of the previous update.
    clock_prev: Vec<f64>,
    flow_children: Vec<NodeId>,
    flow_positions: Vec<Vec2>,
    flow_layout: Vec<Vec2>,
    flow_rows: Vec<usize>,
    flow_row_offsets: Vec<f32>,
    /// The glyph store `SpriteText` lays out with (`SpriteText.store`); text is not laid out while there is none.
    pub(crate) fonts: Option<FontStore>,
    /// Further glyph stores for texts that lay out with a store of their own (`TextState::store` 1..): lazer's `ArgonCounterSpriteText`
    /// replaces `CreateTextBuilder`'s store with a `GlyphStore` of its own.
    pub(crate) extra_fonts: Vec<FontStore>,
    /// Text nodes whose layout is stale (`SpriteText.charactersCache`), laid out by `flush_text`.
    pub(crate) text_pending: Vec<NodeId>,
    /// Scratch of `set_text_fmt` (swapped with the node's string, so both keep their capacity).
    text_scratch: String,
    /// Counts the changes that can alter a draw size (every `inv_size`, `inv_children_space` and re-parenting): a draw size read at
    /// one epoch is still right at the same epoch.
    pub(crate) size_epoch: u64,
    pub(crate) grid_scratch: crate::grid::GridScratch,
    /// What `layout_text` fills in place instead of making new option sets and buffers.
    text_scratch_opts: Option<TextLayoutScratch>,
    /// `flush_text` is writing a text node's own size: that must not mark the layout stale again.
    pub(crate) in_text_flush: bool,
}

impl Default for Tree {
    fn default() -> Self {
        Self::new()
    }
}

impl Tree {
    /// A tree with one root container (id 0) and one clock (`ClockId(0)`, time 0).
    pub fn new() -> Tree {
        let mut root = Node::new(Kind::Container);
        root.is_alive = true;
        root.ever_alive = true;
        let mut root_hot = Hot::new(false);
        root_hot.set_alive(true);
        static NEXT_INPUT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Tree {
            input_id: NEXT_INPUT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            input_generation: 0,
            focus_requests: 0,
            nodes: vec![root],
            hot: vec![root_hot],
            draw_cache: vec![CachedDraw::INITIAL],
            recs: vec![crate::emit::Rec::None],
            dirty_roots: vec![NodeId(0)],
            mask_roots: vec![NodeId(0)],
            mask_scratch: Vec::new(),
            screen_bounds: None,
            reference: false,
            clock_prev: vec![0.0],
            unloaded: vec![NodeId(0)],
            pending_loaded: Vec::new(),
            load_dirty: false,
            pools: Vec::new(),
            hit_fns: Vec::new(),
            free: Vec::new(),
            clocks: vec![0.0],
            seqs: Vec::new(),
            free_seqs: Vec::new(),
            seq_vec_pool: Vec::new(),
            seq_created: 0,
            seq_sweep_at: 64,
            seq_live: Vec::new(),
            next_uid: 0,
            events: Vec::new(),
            flow_children: Vec::new(),
            flow_positions: Vec::new(),
            flow_layout: Vec::new(),
            flow_rows: Vec::new(),
            flow_row_offsets: Vec::new(),
            fonts: None,
            extra_fonts: Vec::new(),
            text_pending: Vec::new(),
            text_scratch: String::new(),
            size_epoch: 0,
            grid_scratch: Default::default(),
            text_scratch_opts: None,
            in_text_flush: false,
        }
    }

    pub fn root(&self) -> NodeId {
        NodeId(0)
    }

    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.0 as usize]
    }

    /// A subtree that stands for a pooled drawable which an earlier use already loaded (`LoadState.Loaded` stays through
    /// `DrawablePool.Return` and `Get`): its nodes count as having been alive, so they say `Loaded` before their parent makes them alive.
    pub fn mark_ever_alive(&mut self, id: NodeId) {
        self.nodes[id.0 as usize].ever_alive = true;
        for i in 0..self.nodes[id.0 as usize].children.len() {
            let c = self.nodes[id.0 as usize].children[i];
            self.mark_ever_alive(c);
        }
    }

    pub(crate) fn n(&mut self, id: NodeId) -> &mut Node {
        &mut self.nodes[id.0 as usize]
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len() - self.free.len()
    }

    /// The number of node slots (live and free): `NodeId(0..slot_count())` are valid ids for `node`, for walks over the whole tree.
    pub fn slot_count(&self) -> usize {
        self.nodes.len()
    }

    // ---- clocks ----

    pub fn add_clock(&mut self, time: f64) -> ClockId {
        self.clocks.push(time);
        self.clock_prev.push(time);
        ClockId(self.clocks.len() as u32 - 1)
    }

    pub fn set_clock_time(&mut self, c: ClockId, time: f64) {
        self.clocks[c.0 as usize] = time;
    }

    pub fn clock_time(&self, c: ClockId) -> f64 {
        self.clocks[c.0 as usize]
    }

    /// `Drawable.Clock = ...`: the node and its descendants (without a clock of their own) use this clock.
    pub fn set_clock(&mut self, id: NodeId, clock: Option<ClockId>) {
        self.n(id).clock = clock;
        // the life of this node's children and of this node itself is judged by the clock
        if self.nodes[id.0 as usize].kind.is_composite() {
            self.set_life_dirty(id);
        }
        if let Some(p) = self.nodes[id.0 as usize].parent {
            self.set_life_dirty(p);
        }
    }

    pub(crate) fn set_life_dirty(&mut self, id: NodeId) {
        let n = self.n(id);
        if !n.life_dirty {
            n.life_dirty = true;
            self.sync_busy(id);
        }
    }

    /// `Time.Current` of a node: the time of its own clock, else of the nearest ancestor with one, else clock 0.
    pub fn time_of(&self, id: NodeId) -> f64 {
        let mut cur = Some(id);
        while let Some(c) = cur {
            let n = &self.nodes[c.0 as usize];
            if let Some(clock) = n.clock {
                return self.clocks[clock.0 as usize];
            }
            cur = n.parent;
        }
        self.clocks[0]
    }

    // ---- structure ----

    /// Creates a drawable of `kind` and adds it to `parent` (`CompositeDrawable.AddInternal`).
    pub fn add(&mut self, parent: NodeId, kind: Kind) -> NodeId {
        self.add_with_depth(parent, kind, 0.0)
    }

    /// As `add`, with a `Depth` (higher depth draws earlier, behind).
    pub fn add_with_depth(&mut self, parent: NodeId, kind: Kind, depth: f32) -> NodeId {
        assert!(self.nodes[parent.0 as usize].kind.is_composite(), "only containers have children");
        let id = self.alloc_node(kind, depth);
        self.add_internal(parent, id);
        self.init_kind(id);
        self.unloaded.push(id);
        // the next update decides whether the new child is alive; a flow or auto-sized parent lays out again
        self.set_life_dirty(parent);
        self.mark_layout(parent);
        self.mark_autosize(parent);
        id
    }

    /// A new node of `kind` in a free slot, with no parent.
    pub(crate) fn alloc_node(&mut self, kind: Kind, depth: f32) -> NodeId {
        self.input_generation += 1;
        let mut node = Node::new(kind);
        node.input_birth = self.input_generation;
        node.depth = depth;
        let hot = Hot::new(!kind.is_composite());
        if let Some(i) = self.free.pop() {
            self.nodes[i as usize] = node;
            self.hot[i as usize] = hot;
            self.draw_cache[i as usize] = CachedDraw::INITIAL;
            self.recs[i as usize] = crate::emit::Rec::None;
            NodeId(i)
        } else {
            self.nodes.push(node);
            self.hot.push(hot);
            self.draw_cache.push(CachedDraw::INITIAL);
            self.recs.push(crate::emit::Rec::None);
            NodeId(self.nodes.len() as u32 - 1)
        }
    }

    /// The quads a `Kind::Quads` leaf draws (window pixels, in the order drawn). The owner clears and refills them each frame, after the
    /// frame's `refresh` (the quads are read at emit time, not cached).
    pub fn quads_mut(&mut self, id: NodeId) -> &mut Vec<osu_render::UiQuad> {
        let n = &mut self.nodes[id.0 as usize];
        assert!(n.kind == Kind::Quads, "not a Quads node");
        &mut n.quads
    }

    /// The sprite run a `Kind::Quads` leaf draws after its quads: many sprites that share their texture, colours and transform, as
    /// cheap as the owner can make them (`osu_render::UiSpriteRun`). Like the quads, it is read at emit time and refilled each frame.
    pub fn sprite_run_mut(&mut self, id: NodeId) -> &mut Option<osu_render::UiSpriteRun> {
        let n = &mut self.nodes[id.0 as usize];
        assert!(n.kind == Kind::Quads, "not a Quads node");
        &mut n.sprite_run
    }

    /// What a new node of its kind needs besides its fields.
    pub(crate) fn init_kind(&mut self, id: NodeId) {
        let kind = self.nodes[id.0 as usize].kind;
        if kind == Kind::Text {
            // SpriteText.IsPresent: not while the text is empty
            self.hot[id.0 as usize].set_present(false);
            self.mark_text(id);
        }
        if kind == Kind::Triangles {
            self.n(id).triangles = Some(Default::default());
            // TrianglesV2.Update runs every frame while present
            self.sync_busy(id);
        }
    }

    pub(crate) fn add_internal(&mut self, parent: NodeId, child: NodeId) {
        self.input_generation += 1;
        let p = &mut self.nodes[parent.0 as usize];
        p.next_child_id += 1;
        let child_id = p.next_child_id;
        let parent_rct = p.remove_completed_transforms;
        let depth = self.nodes[child.0 as usize].depth;
        // children are sorted by Depth descending, then ChildID ascending; a new child has the highest ChildID
        let pos = self.nodes[parent.0 as usize].children.partition_point(|c| self.nodes[c.0 as usize].depth >= depth);
        self.nodes[parent.0 as usize].children.insert(pos, child);
        let c = &mut self.nodes[child.0 as usize];
        c.child_id = child_id;
        c.parent = Some(parent);
        self.hot[child.0 as usize].parent = parent.0;
        self.size_epoch += 1;
        if !c.remove_completed_overridden {
            c.remove_completed_transforms = parent_rct;
        }
    }

    /// `CompositeDrawable.RemoveInternal`: removes `child` and everything under it.
    /// A pooled drawable is detached instead (`PoolableDrawable` is never disposed by a removal; it goes back to its pool).
    pub fn remove(&mut self, child: NodeId) {
        let parent = self.nodes[child.0 as usize].parent.expect("the root can not be removed");
        let p = &mut self.nodes[parent.0 as usize];
        p.children.retain(|c| *c != child);
        p.alive.retain(|c| *c != child);
        self.release_child(parent, child);
    }

    /// `CompositeDrawable.RemoveInternal(child, disposeImmediately: false)` followed by `AddInternal` in `new_parent`: the subtree keeps its
    /// state (its transforms go on) and gets the highest `ChildID` there. The caller sets the position it should have in the new parent.
    pub fn reparent(&mut self, child: NodeId, new_parent: NodeId) {
        assert!(self.nodes[new_parent.0 as usize].kind.is_composite(), "only containers have children");
        let old = self.nodes[child.0 as usize].parent.expect("the root can not be moved");
        let busy = self.hot[child.0 as usize].busy;
        let timed = {
            let c = &self.nodes[child.0 as usize];
            c.lifetime_start != f64::MIN || c.lifetime_end != f64::MAX
        };
        let p = &mut self.nodes[old.0 as usize];
        p.children.retain(|c| *c != child);
        p.alive.retain(|c| *c != child);
        self.unlink(old, child);
        self.add_internal(new_parent, child);
        if busy != 0 {
            self.busy_adjust(new_parent, busy as i32);
        }
        if timed {
            self.nodes[new_parent.0 as usize].timed_children += 1;
            self.sync_busy(new_parent);
        }
        self.set_life_dirty(new_parent);
        self.mark_layout(new_parent);
        self.mark_autosize(new_parent);
    }

    /// `child` has just left `parent`'s lists: take its work out of the parent chain's counts, mark the parent for layout
    /// and free the subtree (a pooled one goes back to its pool).
    pub(crate) fn release_child(&mut self, parent: NodeId, child: NodeId) {
        self.unlink(parent, child);
        if self.nodes[child.0 as usize].pool != 0 {
            self.after_unlink_pooled(child);
        } else {
            self.free_subtree(child);
        }
    }

    /// The bookkeeping of a child that left its parent's `children` and `alive` lists (`RemoveInternal`: `Parent = null`,
    /// `IsAlive = false`); the subtree stays as it is.
    pub(crate) fn unlink(&mut self, parent: NodeId, child: NodeId) {
        self.input_generation += 1;
        let b = self.hot[child.0 as usize].busy;
        if b != 0 {
            self.busy_adjust(parent, (b as i32).wrapping_neg());
        }
        let c = &mut self.nodes[child.0 as usize];
        let timed = c.lifetime_start != f64::MIN || c.lifetime_end != f64::MAX;
        c.parent = None;
        c.child_id = 0;
        c.is_alive = false;
        let ch = &mut self.hot[child.0 as usize];
        ch.parent = NO_PARENT;
        ch.set_alive(false);
        if timed {
            self.nodes[parent.0 as usize].timed_children -= 1;
            self.sync_busy(parent);
        }
        self.size_epoch += 1;
        self.mark_layout(parent);
        self.mark_autosize(parent);
    }

    pub(crate) fn free_subtree(&mut self, id: NodeId) {
        self.input_generation += 1;
        let kids = std::mem::take(&mut self.nodes[id.0 as usize].children);
        for k in kids {
            self.free_subtree(k);
        }
        let input = self.node(id).input;
        self.focus_requests -= usize::from(input.requests_focus && input.propagate_input);
        self.nodes[id.0 as usize] = Node::new(Kind::Container);
        let mut h = Hot::new(false);
        h.set_present(false);
        self.hot[id.0 as usize] = h;
        self.draw_cache[id.0 as usize] = CachedDraw::INITIAL;
        self.recs[id.0 as usize] = crate::emit::Rec::None;
        self.free.push(id.0);
    }

    /// `CompositeDrawable.ChangeInternalChildDepth`
    pub fn change_child_depth(&mut self, child: NodeId, depth: f32) {
        let parent = self.nodes[child.0 as usize].parent.expect("not inside a parent");
        if self.nodes[child.0 as usize].depth == depth {
            return;
        }
        let was_alive = self.nodes[parent.0 as usize].alive.contains(&child);
        self.nodes[parent.0 as usize].children.retain(|c| *c != child);
        self.nodes[parent.0 as usize].alive.retain(|c| *c != child);
        self.nodes[child.0 as usize].depth = depth;
        self.insert_sorted_children(parent, child);
        if was_alive {
            self.insert_alive(parent, child);
        }
        self.mark_layout(parent);
    }

    fn cmp_key(&self, id: NodeId) -> (f32, u64) {
        let n = &self.nodes[id.0 as usize];
        (n.depth, n.child_id)
    }

    /// `x` sorts before `y`: Depth descending, then ChildID ascending.
    fn before(&self, x: NodeId, y: NodeId) -> bool {
        let (xd, xi) = self.cmp_key(x);
        let (yd, yi) = self.cmp_key(y);
        xd > yd || (xd == yd && xi < yi)
    }

    fn insert_sorted_children(&mut self, parent: NodeId, child: NodeId) {
        self.input_generation += 1;
        let pos = self.nodes[parent.0 as usize].children.partition_point(|c| self.before(*c, child));
        self.nodes[parent.0 as usize].children.insert(pos, child);
    }

    fn insert_alive(&mut self, parent: NodeId, child: NodeId) {
        self.input_generation += 1;
        let pos = self.nodes[parent.0 as usize].alive.partition_point(|c| self.before(*c, child));
        self.nodes[parent.0 as usize].alive.insert(pos, child);
    }

    // ---- property setters (framework property semantics; each also invalidates what depends on the property, `cache.rs`) ----

    pub fn set_name(&mut self, id: NodeId, name: &str) {
        self.n(id).name = name.to_string();
    }

    /// The class name the dump writes for this node (see `Node::type_name`).
    pub fn set_type_name(&mut self, id: NodeId, name: &'static str) {
        self.n(id).type_name = Some(name);
    }

    /// Marks the node as a `DrawableHitObject` (written to the dump as `hit_object`).
    pub fn set_hit_object(&mut self, id: NodeId, info: Option<HitObjectInfo>) {
        self.n(id).hit_object = info.map(Box::new);
    }

    pub fn set_position(&mut self, id: NodeId, v: Vec2) {
        assert!(v.is_finite(), "Position must be finite, but is {v:?}.");
        let n = self.n(id);
        if n.position == v {
            return;
        }
        let axes = (n.position.x != v.x) as u8 | (((n.position.y != v.y) as u8) << 1);
        n.position = v;
        self.inv_di(id);
        self.child_changed(id, Some(Axes(axes)));
    }
    pub fn set_x(&mut self, id: NodeId, x: f32) {
        assert!(x.is_finite(), "X must be finite, but is {x}.");
        let n = self.n(id);
        if n.position.x == x {
            return;
        }
        n.position.x = x;
        self.inv_di(id);
        self.child_changed(id, Some(Axes::X));
    }
    pub fn set_y(&mut self, id: NodeId, y: f32) {
        assert!(y.is_finite(), "Y must be finite, but is {y}.");
        let n = self.n(id);
        if n.position.y == y {
            return;
        }
        n.position.y = y;
        self.inv_di(id);
        self.child_changed(id, Some(Axes::Y));
    }

    pub fn set_size(&mut self, id: NodeId, v: Vec2) {
        assert!(v.is_finite(), "Size must be finite, but is {v:?}.");
        let n = self.n(id);
        assert!(n.auto_size_axes.0 & 3 == 0, "The Size of a CompositeDrawable with AutoSizeAxes can not be set manually.");
        if let Some(t) = n.text.as_deref_mut() {
            // SpriteText.Size: Width and Height, each an explicit size
            let (w, h) = (t.explicit_width != Some(v.x), t.explicit_height != Some(v.y));
            if w {
                t.explicit_width = Some(v.x);
            }
            if h {
                t.explicit_height = Some(v.y);
            }
            let mut size = n.size;
            if w {
                size.x = v.x;
            }
            if h {
                size.y = v.y;
            }
            self.write_size(id, size);
            if w || h {
                self.mark_text(id);
            }
            return;
        }
        self.write_size(id, v);
    }
    pub fn set_width(&mut self, id: NodeId, w: f32) {
        assert!(w.is_finite(), "Width must be finite, but is {w}.");
        let n = self.n(id);
        assert!(!n.auto_size_axes.has(Axes::X), "The width of a CompositeDrawable with AutoSizeAxes can not be set manually.");
        let v = v2(w, n.size.y);
        if let Some(t) = n.text.as_deref_mut() {
            // SpriteText.Width: the width stays as set
            if t.explicit_width == Some(w) {
                return;
            }
            t.explicit_width = Some(w);
            self.write_size(id, v);
            self.mark_text(id);
            return;
        }
        self.write_size(id, v);
    }
    pub fn set_height(&mut self, id: NodeId, h: f32) {
        assert!(h.is_finite(), "Height must be finite, but is {h}.");
        let n = self.n(id);
        assert!(!n.auto_size_axes.has(Axes::Y), "The height of a CompositeDrawable with AutoSizeAxes can not be set manually.");
        let v = v2(n.size.x, h);
        if let Some(t) = n.text.as_deref_mut() {
            if t.explicit_height == Some(h) {
                return;
            }
            t.explicit_height = Some(h);
            self.write_size(id, v);
            self.mark_text(id);
            return;
        }
        self.write_size(id, v);
    }

    /// `Drawable.Size = ...` (also what auto size writes): the invalidation of a size change.
    pub(crate) fn write_size(&mut self, id: NodeId, v: Vec2) {
        let n = self.n(id);
        if n.size == v {
            return;
        }
        let axes = (n.size.x != v.x) as u8 | (((n.size.y != v.y) as u8) << 1);
        n.size = v;
        self.inv_size(id);
        self.child_changed(id, Some(Axes(axes)));
    }

    /// framework: Drawable.RelativeSizeAxes (the size is converted so the drawable keeps its size)
    pub fn set_relative_size_axes(&mut self, id: NodeId, value: Axes) {
        let cur = self.nodes[id.0 as usize].relative_size_axes;
        if value == cur {
            return;
        }
        assert!(self.nodes[id.0 as usize].auto_size_axes.0 & value.0 == 0, "No axis can be relatively sized and automatically sized at the same time.");
        let fill_mode = self.nodes[id.0 as usize].fill_mode;
        if fill_mode != FillMode::Stretch && (value == Axes::BOTH || cur == Axes::BOTH) {
            // size can not be preserved easily: left to the caller
        } else {
            let conv = self.relative_factor_of_parent(id);
            let n = &mut self.nodes[id.0 as usize];
            if (value.0 & 1) > (cur.0 & 1) {
                n.size.x = if almost_equals(conv.x, 0.0) { 0.0 } else { n.size.x / conv.x };
            } else if (cur.0 & 1) > (value.0 & 1) {
                n.size.x *= conv.x;
            }
            if (value.0 & 2) > (cur.0 & 2) {
                n.size.y = if almost_equals(conv.y, 0.0) { 0.0 } else { n.size.y / conv.y };
            } else if (cur.0 & 2) > (value.0 & 2) {
                n.size.y *= conv.y;
            }
        }
        let n = &mut self.nodes[id.0 as usize];
        n.relative_size_axes = value;
        if value.has(Axes::X) && n.size.x == 0.0 {
            n.size.x = 1.0;
        }
        if value.has(Axes::Y) && n.size.y == 0.0 {
            n.size.y = 1.0;
        }
        self.inv_size(id);
        self.child_changed(id, None);
    }

    /// framework: Drawable.RelativePositionAxes
    pub fn set_relative_position_axes(&mut self, id: NodeId, value: Axes) {
        let cur = self.nodes[id.0 as usize].relative_position_axes;
        if value == cur {
            return;
        }
        let conv = self.relative_factor_of_parent(id);
        let n = &mut self.nodes[id.0 as usize];
        if (value.0 & 1) > (cur.0 & 1) {
            n.position.x = if almost_equals(conv.x, 0.0) { 0.0 } else { n.position.x / conv.x };
        } else if (cur.0 & 1) > (value.0 & 1) {
            n.position.x *= conv.x;
        }
        if (value.0 & 2) > (cur.0 & 2) {
            n.position.y = if almost_equals(conv.y, 0.0) { 0.0 } else { n.position.y / conv.y };
        } else if (cur.0 & 2) > (value.0 & 2) {
            n.position.y *= conv.y;
        }
        n.relative_position_axes = value;
        self.inv_di(id);
        self.child_changed(id, None);
    }

    pub fn set_fill_mode(&mut self, id: NodeId, m: FillMode) {
        let n = self.n(id);
        if n.fill_mode == m {
            return;
        }
        n.fill_mode = m;
        self.inv_size(id);
        self.child_changed(id, None);
    }
    pub fn set_fill_aspect_ratio(&mut self, id: NodeId, r: f32) {
        assert!(r.is_finite() && r != 0.0, "FillAspectRatio must be finite and non-zero");
        let n = self.n(id);
        if n.fill_aspect_ratio == r {
            return;
        }
        n.fill_aspect_ratio = r;
        self.inv_size(id);
        self.child_changed(id, None);
    }
    pub fn set_scale(&mut self, id: NodeId, v: Vec2) {
        assert!(v.is_finite());
        let n = self.n(id);
        if n.scale == v {
            return;
        }
        n.scale = v;
        self.inv_di(id);
        self.sync_present(id);
        self.child_changed(id, None);
    }
    pub fn set_shear(&mut self, id: NodeId, v: Vec2) {
        assert!(v.is_finite());
        let n = self.n(id);
        if n.shear == v {
            return;
        }
        n.shear = v;
        self.inv_di(id);
        self.child_changed(id, None);
    }
    pub fn set_rotation(&mut self, id: NodeId, r: f32) {
        assert!(r.is_finite());
        let n = self.n(id);
        if n.rotation == r {
            return;
        }
        n.rotation = r;
        self.inv_di(id);
        self.child_changed(id, None);
    }
    pub fn set_origin(&mut self, id: NodeId, a: Anchor) {
        assert!(a.0 != 0, "Cannot set origin to 0.");
        let n = self.n(id);
        if n.origin == a {
            return;
        }
        n.origin = a;
        self.inv_di(id);
        self.child_changed(id, None);
    }
    /// `OriginPosition = ...`: a custom origin in the drawable's own units.
    pub fn set_origin_position(&mut self, id: NodeId, v: Vec2) {
        assert!(v.is_finite());
        let n = self.n(id);
        if n.origin == Anchor::CUSTOM && n.custom_origin == v {
            return;
        }
        n.custom_origin = v;
        n.origin = Anchor::CUSTOM;
        self.inv_di(id);
        self.child_changed(id, None);
    }
    pub fn set_anchor(&mut self, id: NodeId, a: Anchor) {
        assert!(a.0 != 0, "Cannot set anchor to 0.");
        let n = self.n(id);
        if n.anchor == a {
            return;
        }
        n.anchor = a;
        self.inv_di(id);
        self.child_changed(id, None);
    }
    /// `RelativeAnchorPosition = ...`: a custom anchor as a fraction of the parent's child size.
    pub fn set_relative_anchor_position(&mut self, id: NodeId, v: Vec2) {
        assert!(v.is_finite());
        let n = self.n(id);
        if n.anchor == Anchor::CUSTOM && n.custom_relative_anchor == v {
            return;
        }
        n.custom_relative_anchor = v;
        n.anchor = Anchor::CUSTOM;
        self.inv_di(id);
        self.child_changed(id, None);
    }
    pub fn set_margin(&mut self, id: NodeId, m: MarginPadding) {
        assert!(m.is_finite());
        let n = self.n(id);
        if n.margin == m {
            return;
        }
        n.margin = m;
        self.inv_di(id);
        self.child_changed(id, None);
    }
    pub fn set_padding(&mut self, id: NodeId, p: MarginPadding) {
        assert!(p.is_finite());
        if self.nodes[id.0 as usize].kind == Kind::Text {
            // SpriteText.Padding: space the characters keep from the sides
            let t = self.n(id).text.as_deref_mut().expect("text state");
            if t.padding == p {
                return;
            }
            t.padding = p;
            self.mark_text(id);
            return;
        }
        assert!(self.nodes[id.0 as usize].kind.is_composite(), "only containers have padding");
        let n = self.n(id);
        if n.padding == p {
            return;
        }
        n.padding = p;
        self.inv_children_space(id);
        self.mark_layout(id);
        self.mark_autosize(id);
    }
    pub fn set_colour(&mut self, id: NodeId, c: ColourInfo) {
        let n = self.n(id);
        if n.colour == c {
            return;
        }
        n.colour = c;
        self.inv_ci(id);
    }
    pub fn set_alpha(&mut self, id: NodeId, a: f32) {
        let n = self.n(id);
        if n.alpha == a {
            return;
        }
        n.alpha = a;
        self.inv_ci(id);
        self.sync_present(id);
    }
    pub fn set_always_present(&mut self, id: NodeId, v: bool) {
        let n = self.n(id);
        if n.always_present == v {
            return;
        }
        n.always_present = v;
        self.sync_present(id);
    }
    pub fn set_blending(&mut self, id: NodeId, b: BlendingParameters) {
        let n = self.n(id);
        if n.blending == b {
            return;
        }
        n.blending = b;
        self.inv_ci(id);
    }
    pub fn set_lifetime(&mut self, id: NodeId, start: f64, end: f64) {
        let n = self.n(id);
        if n.lifetime_start == start && n.lifetime_end == end {
            return;
        }
        let was_timed = n.lifetime_start != f64::MIN || n.lifetime_end != f64::MAX;
        n.lifetime_start = start;
        n.lifetime_end = end;
        self.input_generation += 1;
        let is_timed = start != f64::MIN || end != f64::MAX;
        if let Some(p) = self.nodes[id.0 as usize].parent {
            if was_timed != is_timed {
                let pn = &mut self.nodes[p.0 as usize];
                if is_timed {
                    pn.timed_children += 1;
                } else {
                    pn.timed_children -= 1;
                }
            }
            // the parent judges the new lifetime at the next update
            self.set_life_dirty(p);
        }
    }
    pub fn set_bypass_auto_size_axes(&mut self, id: NodeId, a: Axes) {
        let n = self.n(id);
        if n.bypass_auto_size_additional == a {
            return;
        }
        n.bypass_auto_size_additional = a;
        self.child_changed(id, None);
    }
    /// `AutoSizeAxes = ...`
    pub fn set_auto_size_axes(&mut self, id: NodeId, a: Axes) {
        let n = self.n(id);
        assert!(n.kind.is_composite());
        assert!(n.relative_size_axes.0 & a.0 == 0, "No axis can be relatively sized and automatically sized at the same time.");
        n.auto_size_axes = a;
        self.mark_autosize(id);
        self.mark_layout(id);
    }
    /// `AutoSizeDuration = ...` (`protected set`: a composite sets it on itself, usually in its constructor): the auto size then
    /// reaches a new size through an `AutoSizeTransform` (`Member::BaseSize`) instead of at once. framework:
    /// CompositeDrawable.AutoSizeDuration
    pub fn set_auto_size_duration(&mut self, id: NodeId, duration: f32) {
        assert!(self.nodes[id.0 as usize].kind.is_composite());
        assert!(duration >= 0.0, "AutoSizeDuration must not be negative");
        self.n(id).auto_size_duration = duration;
    }
    /// `AutoSizeEasing = ...`. framework: CompositeDrawable.AutoSizeEasing
    pub fn set_auto_size_easing(&mut self, id: NodeId, easing: Easing) {
        assert!(self.nodes[id.0 as usize].kind.is_composite());
        self.n(id).auto_size_easing = easing;
    }
    pub fn set_masking(&mut self, id: NodeId, m: bool) {
        if self.node(id).masking == m {
            return;
        }
        self.input_generation += 1;
        self.n(id).masking = m;
        self.sync_cflags(id);
        self.inv_geo(id);
    }
    pub fn set_corner_radius(&mut self, id: NodeId, r: f32) {
        let n = self.n(id);
        if n.corner_radius == r {
            return;
        }
        n.corner_radius = r;
        self.input_generation += 1;
        self.inv_geo(id);
        // CompositeDrawable.BoundingBox grows with the radius
        self.child_changed(id, None);
    }
    /// Makes `BoundingBox` the first child's, as lazer's `Notification.DragContainer` overrides it (its padding is then no part of what the parent fits).
    pub fn set_bounds_of_first_child(&mut self, id: NodeId, on: bool) {
        self.n(id).bounds_of_first_child = on;
        self.inv_geo(id);
        self.child_changed(id, None);
    }
    pub fn set_corner_exponent(&mut self, id: NodeId, e: f32) {
        assert!(e > 0.0 && e <= 10.0, "CornerExponent may not be <=0 or >10 for numerical correctness.");
        if self.node(id).corner_exponent == e {
            return;
        }
        self.input_generation += 1;
        self.n(id).corner_exponent = e;
        self.inv_geo(id);
    }
    pub fn set_masking_smoothness(&mut self, id: NodeId, s: f32) {
        self.n(id).masking_smoothness = s.max(0.01);
        self.inv_geo(id);
    }
    pub fn set_border_thickness(&mut self, id: NodeId, t: f32) {
        self.n(id).border_thickness = t;
        self.inv_geo(id);
    }
    pub fn set_border_colour(&mut self, id: NodeId, c: ColourInfo) {
        self.n(id).border_colour = c;
        self.inv_geo(id);
    }
    pub fn set_edge_effect(&mut self, id: NodeId, e: EdgeEffect) {
        // CompositeDrawable.EdgeEffect: `if (edgeEffect.Equals(value)) return;`
        if self.nodes[id.0 as usize].edge_effect == e {
            return;
        }
        self.n(id).edge_effect = e;
        self.sync_cflags(id);
        self.inv_geo(id);
    }
    /// Makes the node a `BufferedContainer` (with its default effect parameters), or an ordinary container again.
    pub fn set_buffered(&mut self, id: NodeId, b: Option<Buffered>) {
        self.n(id).buffered = b.map(Box::new);
        self.sync_cflags(id);
    }
    pub fn set_relative_child_size(&mut self, id: NodeId, v: Vec2) {
        assert!(v.is_finite() && v.x != 0.0 && v.y != 0.0, "RelativeChildSize must be finite and non-zero, but is {v:?}.");
        let n = self.n(id);
        if n.relative_child_size == v {
            return;
        }
        n.relative_child_size = v;
        self.inv_children_space(id);
        self.mark_layout(id);
    }
    pub fn set_relative_child_offset(&mut self, id: NodeId, v: Vec2) {
        assert!(v.is_finite());
        let n = self.n(id);
        if n.relative_child_offset == v {
            return;
        }
        n.relative_child_offset = v;
        self.inv_children_space(id);
        self.mark_layout(id);
    }
    pub fn set_direction(&mut self, id: NodeId, d: FillDirection) {
        let n = self.n(id);
        if n.direction == d {
            return;
        }
        n.direction = d;
        self.mark_layout(id);
    }
    pub fn set_spacing(&mut self, id: NodeId, s: Vec2) {
        if self.nodes[id.0 as usize].kind == Kind::Text {
            // SpriteText.Spacing: space between characters
            let t = self.n(id).text.as_deref_mut().expect("text state");
            if t.spacing == s {
                return;
            }
            t.spacing = s;
            self.mark_text(id);
            return;
        }
        let n = self.n(id);
        if n.spacing == s {
            return;
        }
        n.spacing = s;
        self.mark_layout(id);
    }
    pub fn set_maximum_size(&mut self, id: NodeId, s: Vec2) {
        let n = self.n(id);
        if n.maximum_size == s {
            return;
        }
        n.maximum_size = s;
        self.mark_layout(id);
    }
    /// `FlowContainer.LayoutDuration` (`set => AutoSizeDuration = value / 2`): the time a child takes to move to its layout position.
    pub fn set_layout_duration(&mut self, id: NodeId, d: f32) {
        self.set_auto_size_duration(id, d / 2.0);
    }
    /// `FlowContainer.LayoutEasing` (`set => AutoSizeEasing = value`)
    pub fn set_layout_easing(&mut self, id: NodeId, e: Easing) {
        self.set_auto_size_easing(id, e);
    }
    /// `FlowContainer.SetLayoutPosition`
    pub fn set_layout_position(&mut self, id: NodeId, v: f32) {
        let n = self.n(id);
        if n.layout_position == v {
            return;
        }
        n.layout_position = v;
        if let Some(p) = self.nodes[id.0 as usize].parent {
            self.mark_layout(p);
        }
    }
    // ---- SpriteText ----

    /// The glyph store `SpriteText` lays out with (`SpriteText.store`, the `FontStore` of the game). Text is laid out once there
    /// is one; changing it lays every text out again.
    pub fn set_fonts(&mut self, fonts: FontStore) {
        self.fonts = Some(fonts);
        for i in 0..self.nodes.len() {
            if self.nodes[i].text.is_some() {
                self.mark_text(NodeId(i as u32));
            }
        }
    }

    /// Adds a glyph store that single texts can lay out with (`set_text_store`); returns its number (1-based, 0 is the game's store).
    /// framework: SpriteText.CreateTextBuilder (a subclass passing its own `ITexturedGlyphLookupStore`).
    pub fn add_font_store(&mut self, fonts: FontStore) -> u8 {
        self.extra_fonts.push(fonts);
        self.extra_fonts.len() as u8
    }

    /// Makes `id` lay out with store `store` (a number from `add_font_store`, 0 for the game's store).
    pub fn set_text_store(&mut self, id: NodeId, store: u8) {
        assert!(store as usize <= self.extra_fonts.len(), "unknown font store");
        let t = self.text_mut(id);
        if t.store == store {
            return;
        }
        t.store = store;
        self.mark_text(id);
    }

    pub fn fonts(&self) -> Option<&FontStore> {
        self.fonts.as_ref()
    }

    /// `SpriteText.charactersCache.Invalidate()` + `InvalidateTextBuilder()`: the next flush lays the text out again.
    pub(crate) fn mark_text(&mut self, id: NodeId) {
        if self.in_text_flush {
            return;
        }
        let n = &mut self.nodes[id.0 as usize];
        let Some(t) = n.text.as_deref_mut() else { return };
        // a SpriteText's size comes from its characters, so everything that reads it comes after the layout
        if !t.dirty {
            t.dirty = true;
            self.text_pending.push(id);
        }
        self.inv_geo(id);
        self.child_changed(id, None);
    }

    /// `charactersCache.Invalidate()` by an `InvalidationSource.Parent` invalidation (`DrawSize` / `Presence`): only the cache. Nothing
    /// tells the parent: its auto size / flow layout see the new size once the text is read and writes it.
    pub(crate) fn mark_text_from_parent(&mut self, id: NodeId) {
        if self.in_text_flush {
            return;
        }
        let Some(t) = self.nodes[id.0 as usize].text.as_deref_mut() else { return };
        if !t.dirty {
            t.dirty = true;
            self.text_pending.push(id);
        }
    }

    fn text_mut(&mut self, id: NodeId) -> &mut TextState {
        self.nodes[id.0 as usize].text.as_deref_mut().expect("not a SpriteText")
    }

    /// `SpriteText.Text = ...`
    pub fn set_text(&mut self, id: NodeId, text: &str) {
        let t = self.text_mut(id);
        if t.text == text {
            return;
        }
        t.text.clear();
        t.text.push_str(text);
        self.mark_text(id);
        self.sync_present(id);
    }
    /// The count of changes that can alter a draw size so far; equal values mean no `draw_size` changed in between.
    pub fn size_epoch(&self) -> u64 {
        self.size_epoch
    }

    /// `SpriteText.Text = ...` from format arguments: the text is formatted into a buffer the tree keeps, so a frame that changes a text
    /// allocates nothing once the buffers have grown to the longest string.
    pub fn set_text_fmt(&mut self, id: NodeId, args: std::fmt::Arguments<'_>) {
        use std::fmt::Write;
        let mut scratch = std::mem::take(&mut self.text_scratch);
        scratch.clear();
        let _ = scratch.write_fmt(args);
        let t = self.text_mut(id);
        if t.text == scratch {
            self.text_scratch = scratch;
            return;
        }
        std::mem::swap(&mut t.text, &mut scratch);
        self.text_scratch = scratch;
        self.mark_text(id);
        self.sync_present(id);
    }
    /// `SpriteText.Font = ...`
    pub fn set_font(&mut self, id: NodeId, font: FontUsage) {
        self.text_mut(id).font = font;
        self.mark_text(id);
    }
    pub fn set_allow_multiline(&mut self, id: NodeId, v: bool) {
        let t = self.text_mut(id);
        if t.allow_multiline == v {
            return;
        }
        if v {
            t.truncate = false;
        }
        t.allow_multiline = v;
        self.mark_text(id);
    }
    pub fn set_truncate(&mut self, id: NodeId, v: bool) {
        let t = self.text_mut(id);
        if t.truncate == v {
            return;
        }
        if v {
            t.allow_multiline = false;
        }
        t.truncate = v;
        self.mark_text(id);
    }
    pub fn set_ellipsis_string(&mut self, id: NodeId, v: &str) {
        let t = self.text_mut(id);
        if t.ellipsis_string == v {
            return;
        }
        t.ellipsis_string = v.to_string();
        self.mark_text(id);
    }
    pub fn set_use_full_glyph_height(&mut self, id: NodeId, v: bool) {
        let t = self.text_mut(id);
        if t.use_full_glyph_height == v {
            return;
        }
        t.use_full_glyph_height = v;
        self.mark_text(id);
    }
    pub fn set_max_width(&mut self, id: NodeId, v: f32) {
        let t = self.text_mut(id);
        if t.max_width == v {
            return;
        }
        t.max_width = v;
        self.mark_text(id);
    }
    /// `SpriteText.Shadow`: only the draw node changes.
    pub fn set_shadow(&mut self, id: NodeId, v: bool) {
        let t = self.text_mut(id);
        if t.shadow == v {
            return;
        }
        t.shadow = v;
        self.inv_geo(id);
    }
    pub fn set_shadow_colour(&mut self, id: NodeId, c: Color4) {
        let t = self.text_mut(id);
        if t.shadow_colour == c {
            return;
        }
        t.shadow_colour = c;
        self.inv_geo(id);
    }
    /// `SpriteText.ShadowOffset` (in units of the font size)
    pub fn set_shadow_offset(&mut self, id: NodeId, o: Vec2) {
        let t = self.text_mut(id);
        if t.shadow_offset == o {
            return;
        }
        t.shadow_offset = o;
        // invalidate(true): the characters are computed again
        self.mark_text(id);
    }
    /// `SpriteText.FixedWidthExcludeCharacters`, `FallbackCharacter`, `FixedWidthReferenceCharacter` (virtual properties
    /// of the framework, overridden by subclasses): `None` keeps the defaults.
    pub fn set_text_characters(&mut self, id: NodeId, fixed_width_exclude: Option<Vec<char>>, fallback: char, fixed_width_reference: char) {
        let t = self.text_mut(id);
        t.fixed_width_exclude = fixed_width_exclude;
        t.fallback_character = fallback;
        t.fixed_width_reference_character = fixed_width_reference;
        self.mark_text(id);
    }

    /// A flow layout or an auto size is about to read its children: the texts among them lay out first (`SpriteText.Size` computes the
    /// characters when it is read).
    pub(crate) fn flush_text_children(&mut self, id: NodeId) {
        if self.text_pending.is_empty() || self.fonts.is_none() {
            return;
        }
        let mut i = 0;
        while i < self.nodes[id.0 as usize].children.len() {
            let c = self.nodes[id.0 as usize].children[i];
            i += 1;
            if self.nodes[c.0 as usize].text.as_deref().is_some_and(|t| t.dirty) {
                self.in_text_flush = true;
                self.layout_text(c);
                self.in_text_flush = false;
            }
        }
    }

    /// Lays out every text whose layout is stale (the framework does it when the size or the characters are read: the draw pass reads
    /// them all after each frame).
    pub fn flush_text(&mut self) {
        if self.text_pending.is_empty() || self.fonts.is_none() {
            return;
        }
        let mut list = std::mem::take(&mut self.text_pending);
        self.in_text_flush = true;
        for id in list.drain(..) {
            if self.nodes.get(id.0 as usize).is_some_and(|n| n.text.as_deref().is_some_and(|t| t.dirty)) {
                self.layout_text(id);
            }
        }
        self.in_text_flush = false;
        self.text_pending = list;
    }

    /// framework: SpriteText.computeCharacters (+ CreateTextBuilder)
    fn layout_text(&mut self, id: NodeId) {
        let store = self.nodes[id.0 as usize].text.as_deref().expect("text state").store;
        let mut fonts = if store == 0 { self.fonts.take().expect("fonts") } else { std::mem::replace(&mut self.extra_fonts[store as usize - 1], FontStore::new(100.0)) };
        // the option sets and the glyph buffers are the tree's and the node's own, filled in place: a layout allocates only when a
        // buffer has to grow
        let mut scratch = self.text_scratch_opts.take().unwrap_or_else(TextLayoutScratch::new);
        let mut chars = {
            // the node's font is lent to the options (swapped, not copied) for the length of the layout
            let t = self.nodes[id.0 as usize].text.as_deref_mut().expect("text state");
            std::mem::swap(&mut scratch.opts.font, &mut t.font);
            std::mem::take(&mut t.characters)
        };
        chars.clear();
        let n = &self.nodes[id.0 as usize];
        let t = n.text.as_deref().expect("text state");
        let requires_w = t.explicit_width.is_none() && !n.relative_size_axes.has(Axes::X);
        let requires_h = t.explicit_height.is_none() && !n.relative_size_axes.has(Axes::Y);
        let max_width = if requires_w {
            t.max_width
        } else {
            self.apply_relative_axes(id, n.relative_size_axes, v2(t.max_width.min(n.size.x), n.size.y), n.fill_mode).x - t.padding.right
        };
        let opts = &mut scratch.opts;
        opts.max_width = max_width;
        opts.use_font_size_as_height = t.use_full_glyph_height;
        opts.start_offset = v2(t.padding.left, t.padding.top);
        opts.spacing = t.spacing;
        opts.never_fixed_width.clear();
        opts.never_fixed_width.extend_from_slice(t.fixed_width_exclude.as_deref().unwrap_or(&DEFAULT_NEVER_FIXED_WIDTH));
        opts.fallback_character = t.fallback_character;
        opts.fixed_width_reference_character = t.fixed_width_reference_character;
        let truncating = t.truncate && !t.allow_multiline;
        // the ellipsis string's buffer is kept while the mode is another
        if let BuilderMode::Truncating(e) = &mut opts.mode {
            scratch.ellipsis_buf = std::mem::take(e);
        }
        if t.allow_multiline {
            opts.mode = BuilderMode::Multiline;
        } else if truncating {
            let mut e = std::mem::take(&mut scratch.ellipsis_buf);
            e.clear();
            e.push_str(&t.ellipsis_string);
            opts.mode = BuilderMode::Truncating(e);
        } else {
            opts.mode = BuilderMode::Single;
        }
        if truncating {
            // TruncatingTextBuilder: the ellipsis is measured with these options
            scratch.ellipsis.assign_ellipsis_of(&scratch.opts);
        }
        let (pad_right, pad_bottom, t_max) = (t.padding.right, t.padding.bottom, t.max_width);
        let (mut bounds, mut truncated, mut base) = (Vec2::ZERO, false, Some(0.0));
        if !t.text.is_empty() {
            let mut b = TextBuilder::new(&mut fonts, std::borrow::Cow::Borrowed(&scratch.opts));
            if truncating {
                b = b.with_ellipsis_options(&scratch.ellipsis);
            }
            b.characters = chars;
            b.scratch = std::mem::take(&mut scratch.glyphs);
            b.add_text(&t.text);
            bounds = b.bounds;
            truncated = b.is_truncated;
            base = b.try_line_base_height();
            chars = std::mem::take(&mut b.characters);
            scratch.glyphs = std::mem::take(&mut b.scratch);
        }
        if store == 0 {
            self.fonts = Some(fonts);
        } else {
            self.extra_fonts[store as usize - 1] = fonts;
        }
        let n = &mut self.nodes[id.0 as usize];
        std::mem::swap(&mut scratch.opts.font, &mut n.text.as_deref_mut().expect("text state").font);
        self.text_scratch_opts = Some(scratch);
        let mut size = n.size;
        if requires_w {
            size.x = bounds.x + pad_right;
        }
        if requires_h {
            size.y = bounds.y + pad_bottom;
        }
        size.x = size.x.min(t_max);
        let t = n.text.as_deref_mut().expect("text state");
        t.characters = chars;
        t.is_truncated = truncated;
        t.line_base_height = base;
        t.dirty = false;
        self.write_size(id, size);
        self.inv_geo(id);
    }

    // ---- Sprite ----

    fn sprite_mut(&mut self, id: NodeId) -> &mut SpriteState {
        let n = &mut self.nodes[id.0 as usize];
        assert!(matches!(n.kind, Kind::Sprite | Kind::Box), "not a Sprite");
        n.sprite.get_or_insert_with(Default::default)
    }

    /// `Sprite.Texture = ...`: also sets `FillAspectRatio`, and the size when it is still zero.
    pub fn set_texture(&mut self, id: NodeId, texture: Option<Texture>) {
        let sp = self.sprite_mut(id);
        if sp.texture == texture {
            return;
        }
        sp.texture = texture.clone();
        let (rel, rect) = (sp.texture_relative_size_axes, sp.texture_rectangle);
        let width = if rel.has(Axes::X) { texture.as_ref().map_or(1.0, |t| t.width() as f32) / rect.w } else { rect.w };
        let height = if rel.has(Axes::Y) { texture.as_ref().map_or(1.0, |t| t.height() as f32) / rect.h } else { rect.h };
        self.set_fill_aspect_ratio(id, width / height);
        self.inv_geo(id);
        if self.nodes[id.0 as usize].size == Vec2::ZERO {
            let size = texture.as_ref().map_or(Vec2::ZERO, |t| v2(t.display_width(), t.display_height()));
            self.set_size(id, size);
        }
    }
    // ---- CircularProgress ----

    fn circular_mut(&mut self, id: NodeId) -> &mut ProgressState {
        self.nodes[id.0 as usize].circular.as_mut().expect("not a CircularProgress")
    }

    /// `CircularProgress.Progress`
    pub fn set_progress(&mut self, id: NodeId, progress: f64) {
        assert!(progress.is_finite(), "Progress must be finite, but is {progress}.");
        self.circular_mut(id).progress = progress;
    }

    /// `CircularProgress.InnerRadius`
    pub fn set_inner_radius(&mut self, id: NodeId, inner_radius: f32) {
        assert!(inner_radius.is_finite(), "InnerRadius must be finite, but is {inner_radius}.");
        self.circular_mut(id).inner_radius = inner_radius.clamp(0.0, 1.0);
    }

    /// `CircularProgress.RoundedCaps`
    pub fn set_rounded_caps(&mut self, id: NodeId, rounded_caps: bool) {
        self.circular_mut(id).rounded_caps = rounded_caps;
    }

    /// lazer: `ArgonSpinnerProgressArc.ProgressFill`'s `GlowColour` and glow texture (the `SpinnerGlow` shader behind the arc).
    /// `size` is `glowSize`, `Blur.KernelSize(50)`, in the node's own units.
    pub fn set_progress_glow(&mut self, id: NodeId, texture: Texture, colour: Color4, size: f32) {
        self.circular_mut(id);
        self.nodes[id.0 as usize].progress_glow = Some(Box::new(crate::node::ProgressGlow { texture, colour, size }));
    }

    /// Makes this sprite a `SpriteIcon` (its texture is fitted and centred in the draw rectangle).
    pub fn set_sprite_icon(&mut self, id: NodeId, icon: bool) {
        let sp = self.sprite_mut(id);
        if sp.icon == icon {
            return;
        }
        sp.icon = icon;
        self.inv_geo(id);
    }
    /// Makes this node a framework `Triangle`: a `Box` drawn as a triangle (`DrawTriangle`).
    pub fn set_sprite_triangle(&mut self, id: NodeId, triangle: bool) {
        let sp = self.sprite_mut(id);
        if sp.triangle == triangle {
            return;
        }
        sp.triangle = triangle;
        self.inv_geo(id);
    }

    /// `LogoAnimation.AnimationProgress` (`Invalidate(Invalidation.DrawInfo)`); `None` makes it a plain sprite again.
    pub fn set_logo_progress(&mut self, id: NodeId, progress: Option<f32>) {
        let sp = self.sprite_mut(id);
        if sp.logo_progress == progress {
            return;
        }
        sp.logo_progress = progress;
        self.inv_geo(id);
    }

    pub fn set_texture_rectangle(&mut self, id: NodeId, r: RectF) {
        let sp = self.sprite_mut(id);
        if sp.texture_rectangle == r {
            return;
        }
        sp.texture_rectangle = r;
        self.inv_geo(id);
    }
    pub fn set_texture_relative_size_axes(&mut self, id: NodeId, a: Axes) {
        let sp = self.sprite_mut(id);
        if sp.texture_relative_size_axes == a {
            return;
        }
        sp.texture_relative_size_axes = a;
        self.inv_geo(id);
    }
    pub fn set_edge_smoothness(&mut self, id: NodeId, e: Vec2) {
        assert!(e.x <= 3.0 && e.y <= 3.0, "May not smooth more than 3 or will leak neighboring textures in atlas. Tried to smooth by ({}, {}).", e.x, e.y);
        let sp = self.sprite_mut(id);
        if sp.edge_smoothness == e {
            return;
        }
        sp.edge_smoothness = e;
        self.inv_geo(id);
    }

    /// `RemoveCompletedTransforms` of this node (as an overridden property); children added later inherit it.
    /// `Drawable.RemoveWhenNotAlive` (an override in the framework; false for a `DrawableHitObject`).
    pub fn set_remove_when_not_alive(&mut self, id: NodeId, v: bool) {
        self.n(id).remove_when_not_alive = v;
    }
    pub fn set_remove_completed_transforms(&mut self, id: NodeId, v: bool) {
        let was = self.nodes[id.0 as usize].remove_completed_transforms;
        if was && !v {
            // The node may have been skipped as idle: its last update time is the previous frame's, as if it had been updated.
            let prev = self.clock_prev[self.clock_of(id).0 as usize];
            self.n(id).last_update_transforms_time = prev;
        }
        let n = self.n(id);
        n.remove_completed_transforms = v;
        n.remove_completed_overridden = true;
        self.sync_busy(id);
    }

    /// The clock `id` runs on: its own, else the nearest ancestor's, else clock 0.
    pub(crate) fn clock_of(&self, id: NodeId) -> ClockId {
        let mut cur = Some(id);
        while let Some(c) = cur {
            let n = &self.nodes[c.0 as usize];
            if let Some(clock) = n.clock {
                return clock;
            }
            cur = n.parent;
        }
        ClockId(0)
    }

    // ---- reading and writing the members transforms act on ----

    pub(crate) fn read_member(&self, id: NodeId, m: Member) -> Value {
        let n = &self.nodes[id.0 as usize];
        match m {
            Member::Alpha => Value::F32(n.alpha),
            Member::Colour => Value::Colour(n.colour),
            Member::Rotation => Value::F32(n.rotation),
            Member::Scale => Value::V2(n.scale),
            Member::Shear => Value::V2(n.shear),
            Member::Size => Value::V2(n.size),
            Member::Width => Value::F32(n.size.x),
            Member::Height => Value::F32(n.size.y),
            Member::Position => Value::V2(n.position),
            Member::X => Value::F32(n.position.x),
            Member::Y => Value::F32(n.position.y),
            Member::Margin => Value::Margin(n.margin),
            Member::Padding => Value::Margin(n.padding),
            Member::RelativeChildSize => Value::V2(n.relative_child_size),
            Member::RelativeChildOffset => Value::V2(n.relative_child_offset),
            // SpriteText.Spacing lives in the text state, FillFlowContainer.Spacing on the node
            Member::Spacing => Value::V2(n.text.as_deref().map_or(n.spacing, |t| t.spacing)),
            Member::BorderColour => Value::Colour(n.border_colour),
            Member::EdgeEffect => Value::EdgeEffect(n.edge_effect),
            Member::BorderThickness => Value::F32(n.border_thickness),
            // CompositeDrawable.baseSize: `new Vector2(base.Width, base.Height)`
            Member::BaseSize => Value::V2(n.size),
        }
    }

    pub(crate) fn write_member(&mut self, id: NodeId, m: Member, v: Value) {
        match (m, v) {
            (Member::Alpha, Value::F32(x)) => self.set_alpha(id, x),
            (Member::Colour, Value::Colour(c)) => self.set_colour(id, c),
            (Member::Rotation, Value::F32(x)) => self.set_rotation(id, x),
            (Member::Scale, Value::V2(x)) => self.set_scale(id, x),
            (Member::Shear, Value::V2(x)) => self.set_shear(id, x),
            (Member::Size, Value::V2(x)) => self.set_size(id, x),
            (Member::Width, Value::F32(x)) => self.set_width(id, x),
            (Member::Height, Value::F32(x)) => self.set_height(id, x),
            (Member::Position, Value::V2(x)) => self.set_position(id, x),
            (Member::X, Value::F32(x)) => self.set_x(id, x),
            (Member::Y, Value::F32(x)) => self.set_y(id, x),
            (Member::Margin, Value::Margin(x)) => self.set_margin(id, x),
            (Member::Padding, Value::Margin(x)) => self.set_padding(id, x),
            (Member::RelativeChildSize, Value::V2(x)) => self.set_relative_child_size(id, x),
            (Member::RelativeChildOffset, Value::V2(x)) => self.set_relative_child_offset(id, x),
            (Member::Spacing, Value::V2(x)) => self.set_spacing(id, x),
            (Member::BorderColour, Value::Colour(c)) => self.set_border_colour(id, c),
            (Member::EdgeEffect, Value::EdgeEffect(e)) => self.set_edge_effect(id, e),
            (Member::BorderThickness, Value::F32(x)) => self.set_border_thickness(id, x),
            // `base.Width = v.X; base.Height = v.Y` (what auto size writes: no check of AutoSizeAxes)
            (Member::BaseSize, Value::V2(x)) => self.write_size(id, x),
            (m, v) => panic!("transform member {m:?} can not take {v:?}"),
        }
    }

    // ---- geometry ----

    /// `Parent?.RelativeToAbsoluteFactor ?? Vector2.One`, for the parent of `id`.
    fn relative_factor_of_parent(&self, id: NodeId) -> Vec2 {
        match self.nodes[id.0 as usize].parent {
            Some(p) => self.relative_to_absolute_factor(p),
            None => Vec2::ONE,
        }
    }

    /// `CompositeDrawable.RelativeToAbsoluteFactor`
    pub fn relative_to_absolute_factor(&self, id: NodeId) -> Vec2 {
        self.child_size(id) / self.nodes[id.0 as usize].relative_child_size
    }

    /// `CompositeDrawable.ChildSize`
    pub fn child_size(&self, id: NodeId) -> Vec2 {
        self.draw_size(id) - self.nodes[id.0 as usize].padding.total()
    }

    /// `CompositeDrawable.ChildOffset`
    pub fn child_offset(&self, id: NodeId) -> Vec2 {
        let p = &self.nodes[id.0 as usize].padding;
        v2(p.left, p.top)
    }

    /// framework: Drawable.ApplyRelativeAxes
    fn apply_relative_axes(&self, id: NodeId, axes: Axes, mut v: Vec2, fill_mode: FillMode) -> Vec2 {
        if axes != Axes::NONE {
            let conv = self.relative_factor_of_parent(id);
            if axes.has(Axes::X) {
                v.x *= conv.x;
            }
            if axes.has(Axes::Y) {
                v.y *= conv.y;
            }
            let ratio = self.nodes[id.0 as usize].fill_aspect_ratio;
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

    /// framework: Drawable.DrawSize
    pub fn draw_size(&self, id: NodeId) -> Vec2 {
        let n = &self.nodes[id.0 as usize];
        self.apply_relative_axes(id, n.relative_size_axes, n.size, n.fill_mode)
    }

    /// framework: Drawable.LayoutSize
    pub fn layout_size(&self, id: NodeId) -> Vec2 {
        let n = &self.nodes[id.0 as usize];
        self.draw_size(id) + v2(n.margin.total_horizontal(), n.margin.total_vertical())
    }

    pub fn draw_rectangle(&self, id: NodeId) -> RectF {
        let s = self.draw_size(id);
        RectF::new(0.0, 0.0, s.x, s.y)
    }

    /// framework: Drawable.LayoutRectangle
    pub fn layout_rectangle(&self, id: NodeId) -> RectF {
        let n = &self.nodes[id.0 as usize];
        let s = self.layout_size(id);
        RectF::new(-n.margin.left, -n.margin.top, s.x, s.y)
    }

    /// framework: Drawable.DrawPosition
    pub fn draw_position(&self, id: NodeId) -> Vec2 {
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
        self.apply_relative_axes(id, n.relative_position_axes, n.position - offset, FillMode::Stretch)
    }

    /// framework: Drawable.RelativeAnchorPosition
    pub fn relative_anchor_position(&self, id: NodeId) -> Vec2 {
        let n = &self.nodes[id.0 as usize];
        if n.anchor == Anchor::CUSTOM {
            return n.custom_relative_anchor;
        }
        let mut r = Vec2::ZERO;
        if n.anchor.has(Anchor::X1) {
            r.x = 0.5;
        } else if n.anchor.has(Anchor::X2) {
            r.x = 1.0;
        }
        if n.anchor.has(Anchor::Y1) {
            r.y = 0.5;
        } else if n.anchor.has(Anchor::Y2) {
            r.y = 1.0;
        }
        r
    }

    /// framework: Drawable.RelativeOriginPosition (throws for custom origins)
    pub fn relative_origin_position(&self, id: NodeId) -> Vec2 {
        let n = &self.nodes[id.0 as usize];
        assert!(n.origin != Anchor::CUSTOM, "Can not obtain relative origin position for custom origins.");
        let mut r = Vec2::ZERO;
        if n.origin.has(Anchor::X1) {
            r.x = 0.5;
        } else if n.origin.has(Anchor::X2) {
            r.x = 1.0;
        }
        if n.origin.has(Anchor::Y1) {
            r.y = 0.5;
        } else if n.origin.has(Anchor::Y2) {
            r.y = 1.0;
        }
        r
    }

    /// framework: Drawable.AnchorPosition
    pub fn anchor_position(&self, id: NodeId) -> Vec2 {
        match self.nodes[id.0 as usize].parent {
            Some(p) => self.relative_anchor_position(id) * self.child_size(p),
            None => Vec2::ZERO,
        }
    }

    /// framework: Drawable.computeAnchorPosition
    fn compute_anchor_position(size: Vec2, anchor: Anchor) -> Vec2 {
        let mut r = Vec2::ZERO;
        if anchor.has(Anchor::X1) {
            r.x = size.x / 2.0;
        } else if anchor.has(Anchor::X2) {
            r.x = size.x;
        }
        if anchor.has(Anchor::Y1) {
            r.y = size.y / 2.0;
        } else if anchor.has(Anchor::Y2) {
            r.y = size.y;
        }
        r
    }

    /// framework: Drawable.OriginPosition
    pub fn origin_position(&self, id: NodeId) -> Vec2 {
        let n = &self.nodes[id.0 as usize];
        let r = if n.origin == Anchor::CUSTOM {
            n.custom_origin
        } else if n.origin == Anchor::TOP_LEFT {
            Vec2::ZERO
        } else {
            Self::compute_anchor_position(self.layout_size(id), n.origin)
        };
        r - v2(n.margin.left, n.margin.top)
    }

    /// The position `computeDrawInfo` translates by (own position, anchor, and the parent's padding).
    fn draw_translation(&self, id: NodeId) -> Vec2 {
        let mut pos = self.draw_position(id) + self.anchor_position(id);
        if let Some(p) = self.nodes[id.0 as usize].parent {
            pos = pos + self.child_offset(p);
        }
        pos
    }

    /// framework: Drawable.computeDrawInfo, from the parent's already computed `DrawInfo`.
    pub fn child_draw_info(&self, id: NodeId, parent: &DrawInfo) -> DrawInfo {
        let n = &self.nodes[id.0 as usize];
        let mut di = *parent;
        di.apply_transform(self.draw_translation(id), n.scale, n.rotation, n.shear, self.origin_position(id));
        di
    }

    /// framework: Drawable.DrawInfo
    pub fn draw_info(&self, id: NodeId) -> DrawInfo {
        if !self.reference {
            let mut cur = id.0;
            let mut valid = true;
            while cur != NO_PARENT {
                let h = self.hot[cur as usize];
                if !h.alive() || h.inv & INV_DI != 0 {
                    valid = false;
                    break;
                }
                cur = h.parent;
            }
            if valid {
                return self.draw_cache[id.0 as usize].di;
            }
        }
        let parent = match self.nodes[id.0 as usize].parent {
            Some(p) => self.draw_info(p),
            None => DrawInfo::IDENTITY,
        };
        self.child_draw_info(id, &parent)
    }

    /// framework: Drawable.computeDrawColourInfo, from the parent's `DrawColourInfo` and the parent's and own `DrawInfo`.
    pub fn child_draw_colour_info(&self, id: NodeId, parent_ci: &DrawColourInfo, parent_di: &DrawInfo, di: &DrawInfo) -> DrawColourInfo {
        let n = &self.nodes[id.0 as usize];
        // framework: BufferedContainer.DrawColourInfo: "Children should not receive the true colour to avoid colour doubling when the
        // frame-buffers are rendered to the back-buffer" (`new DrawColourInfo(Color4.White, blending)`, the container's own blending with the
        // defaults applied and nothing inherited)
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
            let parent = n.parent.expect("a gradient colour needs a parent");
            let interp = Quad::from_rect(self.draw_rectangle(id)).mul(&di.matrix.mul(&parent_di.inverse));
            let ps = self.draw_size(parent);
            ci.colour.apply_child_quad(our, [interp.tl / ps, interp.tr / ps, interp.bl / ps, interp.br / ps]);
        }
        ci
    }

    /// framework: Drawable.DrawColourInfo
    pub fn draw_colour_info(&self, id: NodeId) -> DrawColourInfo {
        if !self.reference {
            let mut cur = id.0;
            let mut valid = true;
            while cur != NO_PARENT {
                let h = self.hot[cur as usize];
                if !h.alive() || h.inv & (INV_DI | INV_CI) != 0 {
                    valid = false;
                    break;
                }
                cur = h.parent;
            }
            if valid {
                return self.draw_cache[id.0 as usize].ci;
            }
        }
        let mut chain = [NodeId(0); 64];
        let mut len = 0;
        let mut cur = Some(id);
        while let Some(c) = cur {
            chain[len] = c;
            len += 1;
            cur = self.nodes[c.0 as usize].parent;
        }
        let mut di = DrawInfo::IDENTITY;
        let mut ci = DrawColourInfo::ROOT;
        for k in (0..len).rev() {
            let n = chain[k];
            let parent_di = di;
            di = self.child_draw_info(n, &parent_di);
            ci = self.child_draw_colour_info(n, &ci, &parent_di, &di);
        }
        ci
    }

    /// framework: Drawable.ScreenSpaceDrawQuad
    pub fn screen_space_draw_quad(&self, id: NodeId) -> Quad {
        self.screen_space_draw_quad_with(id, &self.draw_info(id))
    }

    /// `screen_space_draw_quad` with the node's `DrawInfo` already at hand.
    pub fn screen_space_draw_quad_with(&self, id: NodeId, di: &DrawInfo) -> Quad {
        let rect = self.draw_rectangle(id);
        // lazer: GlowingDrawable.ComputeScreenSpaceDrawQuad: `base.ComputeScreenSpaceDrawQuad().AABBFloat.Inflate(KernelSize(BlurSigma))`
        if let Some(b) = self.nodes[id.0 as usize].buffered.as_deref().filter(|b| b.glow) {
            let aabb = Quad::from_rect(rect).mul(&di.matrix).aabb_float();
            return Quad::from_rect(aabb.inflate(v2(blur_kernel_size(b.blur_sigma.x) as f32, blur_kernel_size(b.blur_sigma.y) as f32)));
        }
        // framework: Sprite.ComputeScreenSpaceDrawQuad (the smoothed edge is part of the quad)
        match self.nodes[id.0 as usize].sprite.as_deref() {
            Some(sp) if sp.edge_smoothness != Vec2::ZERO => {
                let s = di.inverse.extract_scale();
                Quad::from_rect(rect.inflate(v2(s[0], s[1]) * sp.edge_smoothness)).mul(&di.matrix)
            }
            _ => Quad::from_rect(rect).mul(&di.matrix),
        }
    }

    /// The local-to-parent matrix of `ToParentSpace` (the framework multiplies `DrawInfo.Matrix` by the parent's inverse; this
    /// applies the same transform to an identity, which is the same up to float rounding).
    // shortcut: rounding of the result differs from the framework's product by ~1e-7 relative; used for BoundingBox (flow, autosize) only.
    fn local_matrix(&self, id: NodeId) -> Matrix3 {
        let n = &self.nodes[id.0 as usize];
        let mut di = DrawInfo::IDENTITY;
        di.apply_transform(self.draw_translation(id), n.scale, n.rotation, n.shear, self.origin_position(id));
        di.matrix
    }

    pub fn to_parent_space_rect(&self, id: NodeId, r: RectF) -> Quad {
        Quad::from_rect(r).mul(&self.local_matrix(id))
    }

    /// framework: Drawable.BoundingBox / CompositeDrawable.BoundingBox
    pub fn bounding_box(&self, id: NodeId) -> RectF {
        let n = &self.nodes[id.0 as usize];
        if n.bounds_of_first_child
            && let Some(first) = n.children.first()
        {
            return self.bounding_box(*first);
        }
        let c_radius = if n.kind.is_composite() { n.corner_radius } else { 0.0 };
        if c_radius == 0.0 {
            return self.to_parent_space_rect(id, self.layout_rectangle(id)).aabb_float();
        }
        let draw_rect = self.layout_rectangle(id).shrink(c_radius);
        let m = self.local_matrix(id);
        let offset = m.transform(Vec2::ZERO);
        let u = m.transform(v2(c_radius, 0.0)) - offset;
        let v = m.transform(v2(0.0, c_radius)) - offset;
        let inflation = v2((u.x * u.x + v.x * v.x).sqrt(), (u.y * u.y + v.y * v.y).sqrt());
        let mut result = Quad::from_rect(draw_rect).mul(&m).aabb_float().inflate(inflation);
        // never larger than the bounding box without rounded corners
        let ds = self.draw_size(id);
        if ds.x < n.corner_radius * 2.0 || ds.y < n.corner_radius * 2.0 {
            result = RectF::intersect(result, self.to_parent_space_rect(id, self.layout_rectangle(id)).aabb_float());
        }
        result
    }

    /// framework: Drawable.RequiredParentSizeToFit
    fn required_parent_size_to_fit(&self, id: NodeId) -> Vec2 {
        let ap = self.anchor_position(id);
        let rap = self.relative_anchor_position(id);
        let ratio1 = v2(if rap.x <= 0.0 { 0.0 } else { 1.0 / rap.x }, if rap.y <= 0.0 { 0.0 } else { 1.0 / rap.y });
        let ratio2 = v2(if rap.x >= 1.0 { 0.0 } else { 1.0 / (1.0 - rap.x) }, if rap.y >= 1.0 { 0.0 } else { 1.0 / (1.0 - rap.y) });
        let bbox = self.bounding_box(id);
        let top_left_offset = ap - bbox.top_left();
        let tl1 = top_left_offset * ratio1;
        let tl2 = -top_left_offset * ratio2;
        let bottom_right_offset = ap - bbox.bottom_right();
        let br1 = bottom_right_offset * ratio1;
        let br2 = -bottom_right_offset * ratio2;
        Vec2::component_max(Vec2::component_max(tl1, tl2), Vec2::component_max(br1, br2))
    }

    // ---- hit testing ----

    /// framework: Drawable.ToLocalSpace(Vector2)
    pub fn to_local_space(&self, id: NodeId, screen: Vec2) -> Vec2 {
        self.draw_info(id).inverse.transform(screen)
    }

    /// framework: Drawable.ToScreenSpace(Vector2)
    pub fn to_screen_space(&self, id: NodeId, local: Vec2) -> Vec2 {
        self.draw_info(id).matrix.transform(local)
    }

    /// framework: Drawable.Contains / CompositeDrawable.Contains (rounded corners)
    pub fn contains(&self, id: NodeId, screen: Vec2) -> bool {
        let n = &self.nodes[id.0 as usize];
        let c_radius = if n.kind.is_composite() { n.corner_radius * 0.8 * n.corner_exponent / 2.0 + 0.2 * n.corner_radius } else { 0.0 };
        let local = self.to_local_space(id, screen);
        if c_radius == 0.0 {
            return self.draw_rectangle(id).contains(local);
        }
        self.draw_rectangle(id).shrink(c_radius).distance_exponentiated(local, n.corner_exponent) <= c_radius.powf(n.corner_exponent)
    }

    /// framework: Drawable.ReceivePositionalInputAt (the default: `Contains`; a node's `HitTest` stands for an override)
    pub fn receive_positional_input_at(&self, id: NodeId, screen: Vec2) -> bool {
        let n = &self.nodes[id.0 as usize];
        if n.input.receive_positional_everywhere {
            return true;
        }
        match n.hit_test {
            HitTest::Contains => self.contains(id, screen),
            HitTest::Delegate(other) => self.receive_positional_input_at(other, screen),
            HitTest::Inflated { target, margin } => {
                let t = target.unwrap_or(id);
                self.draw_rectangle(t).inflate_mp(margin).contains(self.to_local_space(t, screen))
            }
            HitTest::Custom(f) => (self.hit_fns[f.0 as usize])(self, id, screen),
        }
    }

    /// Sets what `ReceivePositionalInputAt` does for `id` (the default is `Contains`). Cheap: call it whenever the margin changes.
    pub fn set_hit_test(&mut self, id: NodeId, hit_test: HitTest) {
        if self.node(id).hit_test != hit_test {
            self.input_generation += 1;
            self.n(id).hit_test = hit_test;
        }
    }

    /// Registers an owner-supplied `ReceivePositionalInputAt` for `HitTest::Custom`.
    pub fn register_hit_fn(&mut self, f: impl Fn(&Tree, NodeId, Vec2) -> bool + 'static) -> HitFnId {
        self.hit_fns.push(Box::new(f));
        HitFnId(self.hit_fns.len() as u32 - 1)
    }

    // ---- per-frame update ----

    /// One frame: transforms, lifetimes, flow layout and autosize, in the framework's order
    /// (`Drawable.UpdateSubTree` / `CompositeDrawable.UpdateSubTree`), then `refresh` of the geometry and colour caches.
    /// Set the clocks' times first. Only subtrees with something to do are entered (`cache.rs`).
    pub fn update(&mut self) {
        if !self.unloaded.is_empty() {
            let mut list = std::mem::take(&mut self.unloaded);
            // parents are always added before their children, so this is parents first
            for id in list.drain(..) {
                self.load_node(id);
            }
            self.unloaded = list;
        }
        if self.reference {
            self.reference_load(NodeId(0), ClockId(0));
        }
        if self.hot[0].busy > 0 || self.reference {
            self.update_subtree(NodeId(0), ClockId(0));
        }
        self.settle_loaded();
        self.sweep_sequences();
        self.clock_prev.clear();
        self.clock_prev.extend_from_slice(&self.clocks);
        self.refresh();
        // GameHost: Root.UpdateSubTreeMasking() after Root.UpdateSubTree()
        self.update_masking();
    }

    /// The load of a node added since the last update, if it can be loaded: it is attached to a loaded parent (or is the root).
    /// A node inside a detached, unloaded subtree waits for `load_now` or for the subtree to be attached.
    fn load_node(&mut self, id: NodeId) {
        let n = &self.nodes[id.0 as usize];
        if n.load_state != LoadState::NotLoaded {
            return;
        }
        match n.parent {
            Some(p) if self.nodes[p.0 as usize].load_state == LoadState::NotLoaded => return,
            None if id != NodeId(0) => return,
            _ => {}
        }
        self.load_subtree(id);
    }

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
    fn reference_load(&mut self, id: NodeId, inherited: ClockId) {
        let clock = self.nodes[id.0 as usize].clock.unwrap_or(inherited);
        self.load_node(id);
        let mut i = 0;
        while i < self.nodes[id.0 as usize].children.len() {
            let c = self.nodes[id.0 as usize].children[i];
            self.reference_load(c, clock);
            i += 1;
        }
    }

    /// `Drawable.UpdateSubTree` -> `loadComplete`: a `Ready` node becomes `Loaded` when an update frame reaches it, which takes an alive
    /// node (the root always) whose parent is `Loaded` and present (`CompositeDrawable.UpdateSubTree` goes on to the children only while
    /// it is present). A node that is not alive, or that has a non-present ancestor, stays `Ready` (STRONG: read in `Drawable.UpdateSubTree`
    /// and `CompositeDrawable.UpdateSubTree`; PROVEN for the shapes of the `load-state` fixtures).
    fn settle_loaded(&mut self) {
        if !self.load_dirty || self.pending_loaded.is_empty() {
            self.load_dirty = false;
            return;
        }
        self.load_dirty = false;
        let mut i = 0;
        while i < self.pending_loaded.len() {
            let id = self.pending_loaded[i];
            i += 1;
            let n = &self.nodes[id.0 as usize];
            if n.load_state != LoadState::Ready {
                continue;
            }
            let reached = match n.parent {
                None => id == NodeId(0),
                Some(p) => n.is_alive && self.nodes[p.0 as usize].load_state == LoadState::Loaded && self.nodes[p.0 as usize].is_present(),
            };
            if reached {
                self.make_loaded(id);
            }
        }
        // anything still `Ready` is waiting for its ancestors
        let nodes = &self.nodes;
        self.pending_loaded.retain(|id| nodes[id.0 as usize].load_state == LoadState::Ready);
    }

    /// `loadComplete` of `id`, then of every alive child of it while it is present.
    fn make_loaded(&mut self, id: NodeId) {
        self.input_generation += 1;
        self.nodes[id.0 as usize].load_state = LoadState::Loaded;
        if !self.nodes[id.0 as usize].is_present() {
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

    fn update_subtree(&mut self, id: NodeId, inherited: ClockId) {
        let clock = self.nodes[id.0 as usize].clock.unwrap_or(inherited);
        let time = self.clocks[clock.0 as usize];

        // Drawable.UpdateTransforms
        self.nodes[id.0 as usize].transform_delay = 0.0;
        if !self.nodes[id.0 as usize].trackers.is_empty() {
            let mut events = std::mem::take(&mut self.events);
            self.update_transforms_at(id, time, false, &mut events);
            self.process_events(&mut events);
            self.events = events;
            self.sync_busy(id);
        }
        // PoolableDrawable.Update: PrepareForUse runs on the first update after `Get`
        if self.nodes[id.0 as usize].waiting_prepare {
            self.run_prepare_for_use(id);
        }
        // Update() of a plain drawable does nothing; a non-present drawable returns here.
        if self.nodes[id.0 as usize].kind == Kind::Triangles && self.nodes[id.0 as usize].is_present() {
            // Time.Elapsed: the clock's last frame
            let elapsed = time - self.clock_prev[clock.0 as usize];
            self.update_triangles(id, elapsed);
        }
        if !self.nodes[id.0 as usize].kind.is_composite() {
            return;
        }

        // CompositeDrawable.UpdateSubTree: children's life is updated even when we are invisible
        if self.nodes[id.0 as usize].timed_children > 0 || self.nodes[id.0 as usize].life_dirty || self.reference {
            self.nodes[id.0 as usize].life_dirty = false;
            self.update_children_life(id, clock);
            self.sync_busy(id);
        }
        if !self.nodes[id.0 as usize].is_present() {
            return;
        }

        // GridContainer.Update: the cells are laid out before the children update
        if self.nodes[id.0 as usize].kind == Kind::Grid && (self.nodes[id.0 as usize].layout_dirty || self.reference) {
            self.nodes[id.0 as usize].layout_dirty = false;
            self.grid_layout(id);
            self.sync_busy(id);
        }

        // `if (!IsPresent || !RequiresChildrenUpdate) return false`: a composite masked away at the last masking pass does not update its
        // children, run UpdateAfterChildren or validate its children's size dependencies
        if !self.requires_children_update(id) {
            return;
        }

        let h = self.hot[id.0 as usize];
        if self.reference || h.busy > u32::from(h.own_busy()) {
            let mut i = 0;
            while i < self.nodes[id.0 as usize].alive.len() {
                let c = self.nodes[id.0 as usize].alive[i];
                i += 1;
                if self.reference || self.hot[c.0 as usize].busy > 0 {
                    self.update_subtree(c, clock);
                }
            }
        }

        // UpdateAfterChildren: the layout and the auto size read the children's sizes, which lays their texts out (only when they run:
        // a text whose layout went stale by its parent's size is not read otherwise, and so does not tell the parent)
        {
            let n = &self.nodes[id.0 as usize];
            if n.layout_dirty || n.autosize_dirty {
                self.flush_text_children(id);
            }
        }
        if self.nodes[id.0 as usize].kind == Kind::FillFlow && (self.nodes[id.0 as usize].layout_dirty || self.reference) {
            self.perform_layout(id);
            // Validated after the layout, so the positions it writes do not invalidate it again. They do invalidate the
            // auto size (as in the framework), which is computed next.
            self.nodes[id.0 as usize].layout_dirty = false;
            self.sync_busy(id);
        }
        // updateChildrenSizeDependencies
        if self.nodes[id.0 as usize].autosize_dirty || self.nodes[id.0 as usize].csd_invalid || self.reference {
            self.update_auto_size(id);
            self.nodes[id.0 as usize].autosize_dirty = false;
            self.nodes[id.0 as usize].csd_invalid = false;
            self.sync_busy(id);
        }
    }

    /// framework: CompositeDrawable.CheckChildrenLife
    fn update_children_life(&mut self, id: NodeId, clock: ClockId) {
        let mut changed = false;
        let mut i = 0;
        while i < self.nodes[id.0 as usize].children.len() {
            let c = self.nodes[id.0 as usize].children[i];
            let child = &self.nodes[c.0 as usize];
            let time = self.clocks[child.clock.unwrap_or(clock).0 as usize];
            let should_be_alive = if child.lifetime_start == f64::MIN && child.lifetime_end == f64::MAX { true } else { time >= child.lifetime_start && time < child.lifetime_end };
            if should_be_alive {
                if !child.is_alive {
                    let first_time = !child.ever_alive;
                    self.nodes[c.0 as usize].is_alive = true;
                    self.nodes[c.0 as usize].ever_alive = true;
                    self.hot[c.0 as usize].set_alive(true);
                    self.load_dirty = true;
                    self.insert_alive(id, c);
                    // nothing cached about the subtree can be trusted: it was not kept in step while it was not alive
                    self.force_inv(c);
                    if first_time {
                        // never evaluated: nothing below it is valid either
                        self.mask_roots.push(c);
                    } else {
                        self.inv_mask_subtree(c);
                    }
                    changed = true;
                }
            } else {
                // Drawable.RemoveWhenNotAlive => Parent == null || Time.Current > LifetimeStart
                let remove_when_not_alive = child.remove_when_not_alive && time > child.lifetime_start;
                if child.is_alive || remove_when_not_alive {
                    self.nodes[id.0 as usize].alive.retain(|a| *a != c);
                    self.nodes[c.0 as usize].is_alive = false;
                    self.hot[c.0 as usize].set_alive(false);
                    changed = true;
                    if remove_when_not_alive {
                        self.nodes[id.0 as usize].children.remove(i);
                        self.release_child(id, c);
                        continue;
                    }
                }
            }
            i += 1;
        }
        if changed {
            self.input_generation += 1;
            // FlowContainer.UpdateChildrenLife -> InvalidateLayout; the auto size follows the alive children
            // (`Invalidate(Invalidation.Presence, InvalidationSource.Child)` of MakeChildAlive / MakeChildDead)
            self.mark_layout(id);
            self.mark_autosize(id);
            if self.nodes[id.0 as usize].auto_size_axes == Axes::NONE {
                self.mark_csd_invalid(id);
            }
        }
    }

    /// framework: `CompositeDrawable.Size` getter: reading the size of an auto-sized container runs `updateChildrenSizeDependencies`
    /// even when the container is not present (alpha 0), so a hidden container still has its auto size when something reads it (the
    /// oracle's tree dump does). Children first, since a container's size reads the sizes of its children.
    pub fn settle_auto_size(&mut self, id: NodeId) {
        if self.nodes[id.0 as usize].kind.is_composite() {
            let clock = self.clock_of(id);
            self.update_children_life(id, clock);
        }
        let mut i = 0;
        while i < self.nodes[id.0 as usize].alive.len() {
            let c = self.nodes[id.0 as usize].alive[i];
            i += 1;
            if self.nodes[c.0 as usize].kind.is_composite() {
                self.settle_auto_size(c);
            }
        }
        if self.nodes[id.0 as usize].auto_size_axes != Axes::NONE && self.nodes[id.0 as usize].kind.is_composite() {
            self.flush_text_children(id);
            self.update_auto_size(id);
            self.nodes[id.0 as usize].autosize_dirty = false;
        }
    }

    /// framework: CompositeDrawable.updateAutoSize / computeAutoSize
    pub(crate) fn update_auto_size(&mut self, id: NodeId) {
        if self.nodes[id.0 as usize].auto_size_axes == Axes::NONE {
            return;
        }
        let new_size = self.compute_auto_size(id);
        let n = &self.nodes[id.0 as usize];
        let (duration, easing) = (n.auto_size_duration as f64, n.auto_size_easing);
        self.auto_size_resize_to(id, new_size, duration, easing);
    }

    /// framework: CompositeDrawable.autoSizeResizeTo. A zero duration writes the size at once (dropping an `AutoSizeTransform` that is
    /// still running); otherwise a non-rewindable transform of `baseSize` is added, which starts at the current transform time.
    fn auto_size_resize_to(&mut self, id: NodeId, new_size: Vec2, duration: f64, easing: Easing) {
        // TransformsForTargetMember(nameof(baseSize)).FirstOrDefault() as AutoSizeTransform
        let current = self.nodes[id.0 as usize]
            .trackers
            .iter()
            .find(|t| t.group == Member::BaseSize)
            .and_then(|t| t.transforms.first())
            .map(|t| t.end);
        let current_end = match current {
            Some(Value::V2(v)) => v,
            _ => self.nodes[id.0 as usize].size,
        };
        if current_end == new_size {
            return;
        }
        if duration == 0.0 {
            if current.is_some() {
                self.clear_transforms(id, Some(Member::BaseSize));
            }
            self.write_size(id, new_size);
        } else {
            self.add_auto_size_transform(id, new_size, duration, easing);
        }
    }

    /// framework: CompositeDrawable.computeAutoSize: the size the children ask for (nothing is written).
    pub(crate) fn compute_auto_size(&mut self, id: NodeId) -> Vec2 {
        let axes = self.nodes[id.0 as usize].auto_size_axes;
        // computeAutoSize runs with zero padding and margin
        let original_padding = self.nodes[id.0 as usize].padding;
        let original_margin = self.nodes[id.0 as usize].margin;
        self.nodes[id.0 as usize].padding = MarginPadding::ZERO;
        self.nodes[id.0 as usize].margin = MarginPadding::ZERO;
        let mut max_bound = Vec2::ZERO;
        let mut i = 0;
        while i < self.nodes[id.0 as usize].alive.len() {
            let c = self.nodes[id.0 as usize].alive[i];
            i += 1;
            if !self.nodes[c.0 as usize].is_present() {
                continue;
            }
            let bound = self.required_parent_size_to_fit(c);
            let bypass = self.nodes[c.0 as usize].bypass_auto_size_axes();
            if !bypass.has(Axes::X) {
                max_bound.x = max_bound.x.max(bound.x);
            }
            if !bypass.has(Axes::Y) {
                max_bound.y = max_bound.y.max(bound.y);
            }
        }
        let ds = self.draw_size(id);
        if !axes.has(Axes::X) {
            max_bound.x = ds.x;
        }
        if !axes.has(Axes::Y) {
            max_bound.y = ds.y;
        }
        self.nodes[id.0 as usize].padding = original_padding;
        self.nodes[id.0 as usize].margin = original_margin;

        let b = max_bound + original_padding.total();
        let n = &self.nodes[id.0 as usize];
        v2(if axes.has(Axes::X) { b.x } else { n.size.x }, if axes.has(Axes::Y) { b.y } else { n.size.y })
    }

    /// Test hook: every drawn container whose layout is not pending is at rest: its auto size and its flow positions are what a
    /// new computation gives (within `tol` px). A pending layout is allowed to differ.
    pub fn check_layouts(&mut self, tol: f32) -> Result<(), String> {
        let mut stack = vec![NodeId(0)];
        while let Some(id) = stack.pop() {
            let n = &self.nodes[id.0 as usize];
            if !n.kind.is_composite() || !n.is_present() {
                continue;
            }
            stack.extend(n.alive.iter().copied());
            if n.auto_size_axes != Axes::NONE && !n.autosize_dirty {
                let (old, name) = (n.size, n.name.clone());
                let new = self.compute_auto_size(id);
                if (old.x - new.x).abs() > tol || (old.y - new.y).abs() > tol {
                    return Err(format!("auto size of {id:?} {name:?} is stale: {old:?}, a new computation gives {new:?}"));
                }
            }
            let n = &self.nodes[id.0 as usize];
            if n.kind == Kind::FillFlow && !n.layout_dirty && !n.children.is_empty() {
                let name = n.name.clone();
                let mut children = Vec::new();
                let mut positions = Vec::new();
                self.flowing_children(id, &mut children);
                self.compute_layout_positions(id, &children, &mut positions);
                for (c, p) in children.iter().zip(&positions) {
                    let have = self.nodes[c.0 as usize].position;
                    if (have.x - p.x).abs() > tol || (have.y - p.y).abs() > tol {
                        return Err(format!("flow layout of {id:?} {name:?} is stale: child {c:?} is at {have:?}, a new layout gives {p:?}"));
                    }
                }
            }
        }
        Ok(())
    }

    // ---- FillFlowContainer ----

    /// framework: FlowContainer.FlowingChildren: alive and present children ordered by layout position, then ChildID.
    fn flowing_children(&self, id: NodeId, out: &mut Vec<NodeId>) {
        out.clear();
        for c in &self.nodes[id.0 as usize].alive {
            if self.nodes[c.0 as usize].is_present() {
                out.push(*c);
            }
        }
        out.sort_unstable_by(|a, b| {
            let (na, nb) = (&self.nodes[a.0 as usize], &self.nodes[b.0 as usize]);
            na.layout_position.partial_cmp(&nb.layout_position).expect("layout positions are finite").then(na.child_id.cmp(&nb.child_id))
        });
    }

    fn spacing_factor(&self, c: NodeId) -> Vec2 {
        let mut result = self.relative_origin_position(c);
        let a = self.nodes[c.0 as usize].anchor;
        if a.has(Anchor::X2) {
            result.x = 1.0 - result.x;
        }
        if a.has(Anchor::Y2) {
            result.y = 1.0 - result.y;
        }
        result
    }

    /// framework: FlowContainer.performLayout
    fn perform_layout(&mut self, id: NodeId) {
        if self.nodes[id.0 as usize].children.is_empty() {
            return;
        }
        let mut children = std::mem::take(&mut self.flow_children);
        let mut positions = std::mem::take(&mut self.flow_positions);
        self.flowing_children(id, &mut children);
        self.compute_layout_positions(id, &children, &mut positions);
        assert_eq!(children.len(), positions.len(), "ComputeLayoutPositions must return 1 position per child.");
        for (c, pos) in children.iter().zip(positions.iter()) {
            let node = &self.nodes[c.0 as usize];
            assert!(node.relative_position_axes == Axes::NONE, "A flow container cannot contain a child with relative positioning (it is {}).", node.relative_position_axes.name());
            // the position the child is heading for: its FlowTransform's end value, else where it stands
            let existing = self.flow_transform_end(*c);
            let current = existing.unwrap_or(self.nodes[c.0 as usize].position);
            if almost_equals(current.x, pos.x) && almost_equals(current.y, pos.y) {
                continue;
            }
            // LayoutDuration is AutoSizeDuration * 2
            let layout_duration = self.nodes[id.0 as usize].auto_size_duration * 2.0;
            if layout_duration > 0.0 {
                let easing = self.nodes[id.0 as usize].auto_size_easing;
                self.add_flow_transform(*c, *pos, layout_duration as f64, easing);
            } else {
                if existing.is_some() {
                    self.clear_transforms(*c, Some(Member::Position));
                }
                self.set_position(*c, *pos);
            }
        }
        self.flow_children = children;
        self.flow_positions = positions;
    }

    /// framework: FillFlowContainer.ComputeLayoutPositions
    fn compute_layout_positions(&mut self, id: NodeId, children: &[NodeId], out: &mut Vec<Vec2>) {
        if self.nodes[id.0 as usize].text_flow.is_some() {
            return self.compute_text_flow_positions(id, children, out);
        }
        out.clear();
        if children.is_empty() {
            return;
        }
        let (direction, spacing, auto, maximum, relative_child_size) = {
            let n = &self.nodes[id.0 as usize];
            (n.direction, n.spacing, n.auto_size_axes, n.maximum_size, n.relative_child_size)
        };
        let mut max = maximum;
        if max == Vec2::ZERO {
            let s = self.child_size(id);
            // If we are autosize and haven't specified a maximum size, allow infinite expansion.
            max.x = if auto.has(Axes::X) { f32::MAX } else { s.x };
            max.y = if auto.has(Axes::Y) { f32::MAX } else { s.y };
        }

        let count = children.len();
        let mut layout = std::mem::take(&mut self.flow_layout);
        layout.clear();
        layout.resize(count, Vec2::ZERO);
        let mut row_indices = std::mem::take(&mut self.flow_rows);
        row_indices.clear();
        row_indices.resize(count, 0);
        let mut row_offsets = std::mem::take(&mut self.flow_row_offsets);
        row_offsets.clear();
        row_offsets.push(0.0);

        let mut row_height = 0.0f32;
        let mut row_begin_offset = 0.0f32;
        let mut current = Vec2::ZERO;
        let mut size = Vec2::ZERO;

        for i in 0..count {
            let c = children[i];
            let (crel, cfill, csize) = {
                let n = &self.nodes[c.0 as usize];
                (n.relative_size_axes, n.fill_mode, n.size)
            };
            let flow_axes = match direction {
                FillDirection::Full => Axes::BOTH,
                FillDirection::Horizontal => Axes::X,
                FillDirection::Vertical => Axes::Y,
            };
            // Relatively sized children in the fill direction of an autosizing flow would feed back into the size.
            if (crel.0 & auto.0 & flow_axes.0) != 0 && (cfill != FillMode::Fit || crel != Axes::BOTH || csize.x > relative_child_size.x || csize.y > relative_child_size.y || auto == Axes::BOTH) {
                panic!("Drawables inside a fill flow container may not have a relative size axis that the fill flow container is filling in and auto sizing for. The fill flow container is set to flow in the {direction:?} direction and autosize in {} axes and the child is set to relative size in {} axes.", auto.name(), crel.name());
            }

            if i == 0 {
                size = self.bounding_box(c).size();
                row_begin_offset = self.spacing_factor(c).x * size.x;
            }
            let sf = self.spacing_factor(c);
            let row_width = row_begin_offset + current.x + (1.0 - sf.x) * size.x;

            // We've exceeded our allowed width, move to a new row
            if direction != FillDirection::Horizontal && (row_width - 1e-3 > max.x || direction == FillDirection::Vertical) {
                current.x = 0.0;
                current.y += row_height;
                layout[i] = current;
                row_offsets.push(0.0);
                row_begin_offset = sf.x * size.x;
                row_height = 0.0;
            } else {
                layout[i] = current;
                // offset to the middle of the row, to be applied in case of centre anchor in a second pass
                *row_offsets.last_mut().expect("row") = row_begin_offset - row_width / 2.0;
            }
            row_indices[i] = row_offsets.len() - 1;

            let mut stride = Vec2::ZERO;
            if i < count - 1 {
                // the stride depends on the origins of the drawables on both sides of the step
                stride = (Vec2::ONE - sf) * size;
                let next = children[i + 1];
                size = self.bounding_box(next).size();
                stride = stride + self.spacing_factor(next) * size;
            }
            stride = stride + spacing;
            if stride.y > row_height {
                row_height = stride.y;
            }
            current.x += stride.x;
        }

        let height = layout[count - 1].y;
        let our_relative_anchor = self.relative_anchor_position(children[0]);

        // Second pass, adjusting the positions for anchors of children.
        out.reserve(count);
        for i in 0..count {
            let c = children[i];
            let rap = self.relative_anchor_position(c);
            match direction {
                FillDirection::Vertical => assert!(rap.y == our_relative_anchor.y, "All drawables in a FillFlowContainer must use the same RelativeAnchorPosition for the given FillDirection(Vertical) ({} != {}). Consider using multiple instances of FillFlowContainer if this is intentional.", our_relative_anchor.y, rap.y),
                FillDirection::Horizontal => assert!(rap.x == our_relative_anchor.x, "All drawables in a FillFlowContainer must use the same RelativeAnchorPosition for the given FillDirection(Horizontal) ({} != {}). Consider using multiple instances of FillFlowContainer if this is intentional.", our_relative_anchor.x, rap.x),
                FillDirection::Full => assert!(rap == our_relative_anchor, "All drawables in a FillFlowContainer must use the same RelativeAnchorPosition for the given FillDirection(Full) ({our_relative_anchor:?} != {rap:?}). Consider using multiple instances of FillFlowContainer if this is intentional."),
            }
            let mut p = layout[i];
            let a = self.nodes[c.0 as usize].anchor;
            if a.has(Anchor::X1) {
                // Begin flow at centre of row
                p.x += row_offsets[row_indices[i]];
            } else if a.has(Anchor::X2) {
                // Flow right-to-left
                p.x = -p.x;
            }
            if a.has(Anchor::Y1) {
                // Begin flow at centre of total height
                p.y -= height / 2.0;
            } else if a.has(Anchor::Y2) {
                // Flow bottom-to-top
                p.y = -p.y;
            }
            out.push(p);
        }
        self.flow_layout = layout;
        self.flow_rows = row_indices;
        self.flow_row_offsets = row_offsets;
    }

    /// (sequences alive, sequence slots): a count for tests that check sequences do not pile up.
    pub fn sequence_counts(&self) -> (usize, usize) {
        (self.seqs.iter().filter(|s| s.is_some()).count(), self.seqs.len())
    }

    pub fn tracker_count(&self, id: NodeId) -> usize {
        self.nodes[id.0 as usize].trackers.len()
    }
}

/// The option sets and the ellipsis glyph buffer of `Tree::layout_text`, kept between layouts.
struct TextLayoutScratch {
    opts: TextBuilderOptions,
    ellipsis: TextBuilderOptions,
    glyphs: Vec<crate::text::TextBuilderGlyph>,
    ellipsis_buf: String,
}

impl TextLayoutScratch {
    fn new() -> Self {
        let opts = TextBuilderOptions {
            font: FontUsage::default_usage(),
            max_width: 0.0,
            use_font_size_as_height: false,
            start_offset: Vec2::ZERO,
            spacing: Vec2::ZERO,
            never_fixed_width: Vec::new(),
            fallback_character: '?',
            fixed_width_reference_character: 'm',
            mode: BuilderMode::Single,
        };
        TextLayoutScratch { ellipsis: opts.clone(), opts, glyphs: Vec::new(), ellipsis_buf: String::new() }
    }
}

/// framework: osu.Framework/Utils/Blur.cs Blur.KernelSize (cutoff threshold 0.1)
pub fn blur_kernel_size(sigma: f32) -> i32 {
    if sigma == 0.0 {
        return 0;
    }
    const MAX_RADIUS: i32 = 200;
    let gauss = |x: f32| 0.39894f64 * (-0.5 * f64::from(x) * f64::from(x) / (f64::from(sigma) * f64::from(sigma))).exp() / f64::from(sigma);
    let threshold = f64::from(0.1f32) * gauss(0.0);
    for i in 0..MAX_RADIUS {
        if gauss(i as f32) < threshold {
            return (i - 1).max(0);
        }
    }
    MAX_RADIUS
}
