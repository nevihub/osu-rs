//! Detaching and re-attaching subtrees, explicit loading, and `DrawablePool`.
//!
//! framework: osu.Framework/Graphics/Containers/{CompositeDrawable (AddInternal, RemoveInternal, loadChild), Container (Add, Remove)}.cs,
//! osu.Framework/Graphics/Pooling/{DrawablePool, PoolableDrawable}.cs
//!
//! A node is a slot of the tree's arena, so "a drawable that is not in a hierarchy" is a node with no parent:
//! - `Tree::new_detached` makes one (`new Container()` before `Add`). Its children are added with the usual `Tree::add`.
//! - `Tree::attach` is `Container.Add(drawable)` of a drawable that is not in a hierarchy (new or detached before).
//! - `Tree::detach` is `Container.Remove(drawable, disposeImmediately: false)`: the node and its subtree keep all state (alive
//!   children, transforms, caches, load state) and wait for the next `attach`. `Tree::dispose` frees a detached subtree.
//!   `Tree::remove` stays "remove and dispose".
//! - `Tree::load_now` is `Drawable.Load` of a subtree before it is attached (what a pool does to its drawables, what
//!   `LoadComponent` does), see `Tree::load_subtree` for what it decides.
//! - A pool (`Tree::create_pool`) keeps loaded, detached `PoolableDrawable` roots. `pool_get` is `DrawablePool.Get`: a free one
//!   (the last returned first) or a new one, marked in use and waiting for `PrepareForUse`, with the lifetime reset. A detached
//!   in-use drawable goes back to its pool by itself (`PoolableDrawable.OnInvalidate` for `Invalidation.Parent`: a drawable whose
//!   `Parent` became null returns), which is what removing it, or its lifetime ending under a parent, does. `FreeAfterUse` runs
//!   when it goes back; `PrepareForUse` runs in the first update frame that reaches it (it is present until then).
//!
//! Steady state (the pool has enough drawables and the vectors have their capacity) allocates nothing.

use crate::node::*;
use crate::tree::Tree;

/// `PoolableDrawable.PrepareForUse` / `FreeAfterUse`: what to do with a pooled drawable.
pub type PoolHook = Box<dyn FnMut(&mut Tree, NodeId)>;
/// `DrawablePool.CreateNewDrawable`
pub type PoolCreate = Box<dyn FnMut(&mut Tree) -> NodeId>;

/// A pool made by `Tree::create_pool`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PoolId(pub u32);

/// `new DrawablePool<T>(initialSize, maximumSize)` and the overridable parts of `T`.
pub struct PoolConfig {
    /// `initialSize`: drawables made and loaded when the pool is created.
    pub initial_size: usize,
    /// `maximumSize`: a returned drawable beyond it is disposed instead of kept.
    pub maximum_size: Option<usize>,
    /// `CreateNewDrawable`: builds a detached root (`Tree::new_detached`, then `Tree::add` for its children).
    pub create: PoolCreate,
    /// `PoolableDrawable.PrepareForUse`
    pub prepare_for_use: Option<PoolHook>,
    /// `PoolableDrawable.FreeAfterUse`
    pub free_after_use: Option<PoolHook>,
}

pub(crate) struct PoolData {
    maximum_size: Option<usize>,
    available: Vec<NodeId>,
    create: Option<PoolCreate>,
    prepare: Option<PoolHook>,
    free: Option<PoolHook>,
    count_in_use: usize,
    current_size: usize,
    excess_constructed: usize,
}

impl Tree {
    /// A drawable that is not in a hierarchy (`new Container()` and so on): no parent, `NotLoaded`.
    pub fn new_detached(&mut self, kind: Kind) -> NodeId {
        self.new_detached_with_depth(kind, 0.0)
    }

    /// As `new_detached`, with a `Depth`.
    pub fn new_detached_with_depth(&mut self, kind: Kind, depth: f32) -> NodeId {
        let id = self.alloc_node(kind, depth);
        self.init_kind(id);
        id
    }

    /// framework: `Drawable.Load` of a subtree that is not attached yet (`LoadComponent`, a pool loading its drawables): every node
    /// becomes `Ready`, and each container decides which of its children are alive. Nodes added to a loaded node afterwards are not
    /// alive until it next updates its children's life. A subtree attached to a loaded parent, or added with `Tree::add`, is
    /// loaded by itself; use this where the framework loads earlier than the attach (a drawable built in a `[BackgroundDependencyLoader]`
    /// method, which then adds more to a child that has already loaded).
    pub fn load_now(&mut self, id: NodeId) {
        self.load_subtree(id);
    }

    /// framework: `Container.Add(drawable)` for a drawable with no parent (new, or taken out by `detach`): `AddInternal`. It is loaded
    /// at once if `parent` is (`loadChild`), and alive after `parent`'s next life check.
    pub fn attach(&mut self, parent: NodeId, child: NodeId) {
        assert!(self.nodes[parent.0 as usize].kind.is_composite(), "only containers have children");
        assert!(child != NodeId(0), "the root can not be attached");
        assert!(self.nodes[child.0 as usize].parent.is_none() && self.nodes[child.0 as usize].child_id == 0, "May not add a drawable to multiple containers.");
        assert!(child != parent, "CompositeDrawable may not be added to itself.");
        self.add_internal(parent, child);
        let c = &self.nodes[child.0 as usize];
        if c.lifetime_start != f64::MIN || c.lifetime_end != f64::MAX {
            self.nodes[parent.0 as usize].timed_children += 1;
        }
        let b = self.hot[child.0 as usize].busy;
        if b != 0 {
            self.busy_adjust(parent, b as i32);
        }
        if self.nodes[parent.0 as usize].load_state != LoadState::NotLoaded {
            self.load_subtree(child);
        }
        self.load_dirty = true;
        self.set_life_dirty(parent);
        self.mark_layout(parent);
        self.mark_autosize(parent);
    }

    /// framework: `Container.Remove(drawable, disposeImmediately: false)` / `CompositeDrawable.RemoveInternal`: the node leaves its
    /// parent and keeps its subtree and state. A pooled drawable that is in use returns to its pool.
    pub fn detach(&mut self, child: NodeId) {
        let parent = self.nodes[child.0 as usize].parent.expect("the drawable is not in a hierarchy");
        let p = &mut self.nodes[parent.0 as usize];
        p.children.retain(|c| *c != child);
        p.alive.retain(|c| *c != child);
        self.unlink(parent, child);
        self.after_unlink_pooled(child);
    }

    /// framework: `Drawable.Depth = depth` of a drawable that is not in a hierarchy (taken out by `detach`, before it is added again).
    pub fn set_detached_depth(&mut self, id: NodeId, depth: f32) {
        assert!(self.nodes[id.0 as usize].parent.is_none(), "inside a parent: use change_child_depth");
        self.nodes[id.0 as usize].depth = depth;
    }

    /// `Drawable.Dispose` of a drawable that is not in a hierarchy: frees its slots.
    pub fn dispose(&mut self, id: NodeId) {
        assert!(self.nodes[id.0 as usize].parent.is_none() && id != NodeId(0), "dispose a detached drawable: detach it first");
        if self.nodes[id.0 as usize].pool != 0 {
            let pool = self.nodes[id.0 as usize].pool as usize - 1;
            self.pools[pool].available.retain(|a| *a != id);
        }
        self.free_subtree(id);
    }

    // ---- pools ----

    /// framework: `new DrawablePool<T>(initialSize, maximumSize)` after it has loaded: `initial_size` drawables are made and loaded.
    pub fn create_pool(&mut self, config: PoolConfig) -> PoolId {
        assert!(config.maximum_size.is_none_or(|m| config.initial_size <= m), "Initial size must be less than or equal to maximum size.");
        let index = self.pools.len() as u32;
        self.pools.push(PoolData {
            maximum_size: config.maximum_size,
            available: Vec::with_capacity(config.initial_size),
            create: Some(config.create),
            prepare: config.prepare_for_use,
            free: config.free_after_use,
            count_in_use: 0,
            current_size: 0,
            excess_constructed: 0,
        });
        let pool = PoolId(index);
        for _ in 0..config.initial_size {
            let id = self.pool_create(pool);
            self.pools[index as usize].available.push(id);
        }
        for i in 0..config.initial_size {
            let id = self.pools[index as usize].available[i];
            self.load_subtree(id);
        }
        self.pools[index as usize].current_size = config.initial_size;
        pool
    }

    fn pool_create(&mut self, pool: PoolId) -> NodeId {
        let mut create = self.pools[pool.0 as usize].create.take().expect("a pool's `create` is running");
        let id = create(self);
        self.pools[pool.0 as usize].create = Some(create);
        let n = &mut self.nodes[id.0 as usize];
        assert!(n.parent.is_none(), "a pooled drawable is created detached");
        assert!(n.pool == 0, "already in a pool");
        n.pool = pool.0 + 1;
        id
    }

    /// framework: `DrawablePool.Get`. The drawable is detached, in use and waiting for `PrepareForUse`; `setup` runs on it at once; add
    /// it to a container with `attach` (or `add`-ing nothing: its parent stays none until you do).
    pub fn pool_get(&mut self, pool: PoolId, setup: impl FnOnce(&mut Tree, NodeId)) -> NodeId {
        let id = match self.pools[pool.0 as usize].available.pop() {
            Some(id) => id,
            None => {
                let id = self.pool_create(pool);
                let p = &mut self.pools[pool.0 as usize];
                if p.maximum_size.is_none_or(|m| p.current_size < m) {
                    p.current_size += 1;
                } else {
                    p.excess_constructed += 1;
                }
                self.load_subtree(id);
                id
            }
        };
        self.pools[pool.0 as usize].count_in_use += 1;
        // PoolableDrawable.Assign
        let n = &mut self.nodes[id.0 as usize];
        assert!(!n.in_use, "This PoolableDrawable is already in use");
        n.in_use = true;
        n.waiting_prepare = true;
        self.sync_present(id);
        self.sync_busy(id);
        self.set_lifetime(id, f64::MIN, f64::MAX);
        setup(self, id);
        id
    }

    /// framework: `PoolableDrawable.Return`: for a drawable that is not in a hierarchy (one that was removed has returned already).
    pub fn pool_return(&mut self, id: NodeId) {
        assert!(self.nodes[id.0 as usize].in_use, "This PoolableDrawable was already returned");
        assert!(self.nodes[id.0 as usize].parent.is_none(), "Drawable was attempted to be returned to pool while still in a hierarchy");
        self.return_to_pool(id);
    }

    /// `PoolableDrawable.OnInvalidate`: a pooled drawable in use whose parent became null returns to its pool.
    pub(crate) fn after_unlink_pooled(&mut self, id: NodeId) {
        let n = &self.nodes[id.0 as usize];
        if n.pool != 0 && n.in_use {
            self.return_to_pool(id);
        }
    }

    fn return_to_pool(&mut self, id: NodeId) {
        let pool = self.nodes[id.0 as usize].pool as usize - 1;
        self.nodes[id.0 as usize].in_use = false;
        // FreeAfterUse
        if let Some(mut free) = self.pools[pool].free.take() {
            free(self, id);
            self.pools[pool].free = Some(free);
        }
        // DrawablePool.Return
        let p = &mut self.pools[pool];
        p.count_in_use -= 1;
        if p.maximum_size.is_some_and(|m| p.available.len() >= m) {
            // the pool is full: disassociate, and dispose (`DisposeOnDeathRemoval` is true without a pool)
            self.nodes[id.0 as usize].pool = 0;
            self.free_subtree(id);
            return;
        }
        p.available.push(id);
        let n = &mut self.nodes[id.0 as usize];
        n.waiting_prepare = false;
        self.sync_present(id);
        self.sync_busy(id);
    }

    /// `PoolableDrawable.Update`: `PrepareForUse`, once, in the first update that reaches the drawable.
    pub(crate) fn run_prepare_for_use(&mut self, id: NodeId) {
        let pool = self.nodes[id.0 as usize].pool as usize;
        if pool != 0 && self.pools[pool - 1].prepare.is_some() {
            let mut prepare = self.pools[pool - 1].prepare.take().expect("checked");
            prepare(self, id);
            self.pools[pool - 1].prepare = Some(prepare);
        }
        self.nodes[id.0 as usize].waiting_prepare = false;
        self.sync_present(id);
        self.sync_busy(id);
    }

    /// `DrawablePool.CountAvailable`
    pub fn pool_available(&self, pool: PoolId) -> usize {
        self.pools[pool.0 as usize].available.len()
    }

    /// `DrawablePool.CountInUse`
    pub fn pool_in_use(&self, pool: PoolId) -> usize {
        self.pools[pool.0 as usize].count_in_use
    }

    /// `DrawablePool.CurrentPoolSize`
    pub fn pool_size(&self, pool: PoolId) -> usize {
        self.pools[pool.0 as usize].current_size
    }

    /// `DrawablePool.CountExcessConstructed`
    pub fn pool_excess_constructed(&self, pool: PoolId) -> usize {
        self.pools[pool.0 as usize].excess_constructed
    }
}
