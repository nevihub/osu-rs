//! Property snapshot and restore of a subtree: what a pooled drawable needs to go back to its freshly built look.
//!
//! framework: osu.Framework/Graphics/Pooling/PoolableDrawable.cs (`FreeAfterUse`), lazer's `DrawableHitObject.OnFree` /
//! `ClearTransformsAfter`: a pooled drawable has its transforms cleared and its values written back by its owner. osu-ui has no
//! generic "reset"; a snapshot taken right after the build gives one.
//!
//! A snapshot keeps, per node, the values transforms and `Update` methods change: position, size, scale, shear, rotation, colour,
//! alpha, always-present, blending, lifetime, edge effect, corner radius (`CircularContainer.Update` sets it), a `SpriteText`'s text and a `CircularProgress`'s arc. Everything else
//! (structure, anchors, fonts, textures, masking, ...) is not touched by either direction: a piece that changes more than this lists
//! must reset the rest itself. Nodes added to the subtree after the snapshot are ignored by `restore_subtree`; a node freed since
//! is a panic. The size of a `SpriteText` and of an auto-sized container is not restored (it is computed from the content).

use crate::colour::{BlendingParameters, ColourInfo};
use crate::math::*;
use crate::node::*;
use crate::tree::Tree;

struct NodeProps {
    id: NodeId,
    position: Vec2,
    size: Vec2,
    scale: Vec2,
    shear: Vec2,
    rotation: f32,
    colour: ColourInfo,
    alpha: f32,
    always_present: bool,
    blending: BlendingParameters,
    lifetime: (f64, f64),
    edge_effect: EdgeEffect,
    corner_radius: f32,
    text: Option<String>,
    circular: Option<(f64, f32)>,
    transform_delay: f64,
    last_update_transforms_time: f64,
}

/// The restorable properties of every node of a subtree (`Tree::snapshot_subtree`).
pub struct SubtreeSnapshot {
    nodes: Vec<NodeProps>,
}

impl SubtreeSnapshot {
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

impl Tree {
    /// Records the properties of `root` and every node below it (pre-order).
    pub fn snapshot_subtree(&self, root: NodeId) -> SubtreeSnapshot {
        self.snapshot_subtree_skipping(root, None)
    }

    /// `snapshot_subtree` leaving out everything below `skip` (the node itself is recorded).
    pub fn snapshot_subtree_skipping(&self, root: NodeId, skip: Option<NodeId>) -> SubtreeSnapshot {
        let mut nodes = Vec::new();
        self.snapshot_into(root, skip, &mut nodes);
        SubtreeSnapshot { nodes }
    }

    fn snapshot_into(&self, id: NodeId, skip: Option<NodeId>, out: &mut Vec<NodeProps>) {
        let n = &self.nodes[id.0 as usize];
        out.push(NodeProps {
            id,
            position: n.position,
            size: n.size,
            scale: n.scale,
            shear: n.shear,
            rotation: n.rotation,
            colour: n.colour,
            alpha: n.alpha,
            always_present: n.always_present,
            blending: n.blending,
            lifetime: (n.lifetime_start, n.lifetime_end),
            edge_effect: n.edge_effect,
            corner_radius: n.corner_radius,
            text: n.text.as_ref().map(|t| t.text.clone()),
            circular: n.circular.map(|c| (c.progress, c.inner_radius)),
            transform_delay: n.transform_delay,
            last_update_transforms_time: n.last_update_transforms_time,
        });
        if skip == Some(id) {
            return;
        }
        for &c in &n.children {
            self.snapshot_into(c, skip, out);
        }
    }

    /// Clears every transform of the snapshot's nodes and writes their recorded properties back, through the setters (so caches and
    /// invalidation see the change).
    pub fn restore_subtree(&mut self, snap: &SubtreeSnapshot) {
        let ids: Vec<NodeId> = snap.nodes.iter().map(|p| p.id).collect();
        self.restore_nodes(snap, &ids, true);
    }

    /// `restore_subtree` onto another subtree of the same shape: the i-th node (pre-order) below `root` takes the i-th recorded node's
    /// properties (nothing below `skip`), the colours left out when `colour` is false. This is a pooled drawable coming back with what its last use left in
    /// the values no new transform has reached. Returns false, writing nothing, when the shapes differ in node count.
    pub fn restore_subtree_onto(&mut self, snap: &SubtreeSnapshot, root: NodeId, skip: Option<NodeId>, colour: bool) -> bool {
        let mut ids = Vec::with_capacity(snap.nodes.len());
        self.collect_preorder(root, skip, &mut ids);
        if ids.len() != snap.nodes.len() {
            return false;
        }
        self.restore_nodes(snap, &ids, colour);
        true
    }

    fn collect_preorder(&self, id: NodeId, skip: Option<NodeId>, out: &mut Vec<NodeId>) {
        out.push(id);
        if skip == Some(id) {
            return;
        }
        for &c in &self.nodes[id.0 as usize].children {
            self.collect_preorder(c, skip, out);
        }
    }

    fn restore_nodes(&mut self, snap: &SubtreeSnapshot, ids: &[NodeId], colour: bool) {
        for (p, &id) in snap.nodes.iter().zip(ids) {
            self.clear_transforms(id, None);
            {
                let n = &mut self.nodes[id.0 as usize];
                n.transform_delay = p.transform_delay;
                n.last_update_transforms_time = p.last_update_transforms_time;
            }
            self.set_position(id, p.position);
            // the size of a text and of an auto-sized container is computed from what is in it: it follows the text restored below
            let computed = {
                let n = &self.nodes[id.0 as usize];
                n.text.is_some() || n.auto_size_axes != Axes::NONE
            };
            if !computed {
                self.set_size(id, p.size);
            }
            self.set_scale(id, p.scale);
            self.set_shear(id, p.shear);
            self.set_rotation(id, p.rotation);
            if colour {
                self.set_colour(id, p.colour);
            }
            self.set_alpha(id, p.alpha);
            self.set_always_present(id, p.always_present);
            self.set_blending(id, p.blending);
            self.set_lifetime(id, p.lifetime.0, p.lifetime.1);
            self.set_edge_effect(id, p.edge_effect);
            self.set_corner_radius(id, p.corner_radius);
            if let Some(text) = &p.text
                && self.nodes[id.0 as usize].text.as_ref().is_some_and(|t| t.text != *text)
            {
                self.set_text(id, text);
            }
            if let Some((progress, inner_radius)) = p.circular {
                self.set_progress(id, progress);
                self.set_inner_radius(id, inner_radius);
            }
        }
    }
}
