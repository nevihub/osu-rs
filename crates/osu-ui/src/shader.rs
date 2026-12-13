//! Quads drawn by one of lazer's own shaders instead of the texture shader (`ArgonHealthDisplayBar`, `ArgonHealthDisplayBackground`):
//! the node is an ordinary `Box` in the tree (size, colour, alpha, blending as in lazer), and its owner gives the shader's uniform
//! block here each frame, as `ApplyState` copies it into the draw node. The emit walk adds the shader to that node's quad.

use crate::node::NodeId;
use osu_render::UiShader;

/// The shader of each node that has one, indexed by node.
#[derive(Default, Debug, Clone)]
pub struct QuadShaders {
    slots: Vec<Option<UiShader>>,
    /// Slots holding a shader, so `is_empty` (the emit walk's per-frame test) is O(1).
    count: usize,
}

impl QuadShaders {
    /// Sets (or with `None` removes) the shader of a node.
    pub fn set(&mut self, id: NodeId, shader: Option<UiShader>) {
        let i = id.0 as usize;
        if self.slots.len() <= i {
            if shader.is_none() {
                return;
            }
            self.slots.resize(i + 1, None);
        }
        let old = self.slots[i];
        if old.is_some() != shader.is_some() {
            if shader.is_some() {
                self.count += 1;
            } else {
                self.count -= 1;
            }
        }
        self.slots[i] = shader;
    }

    #[inline]
    pub fn get(&self, id: NodeId) -> Option<UiShader> {
        self.slots.get(id.0 as usize).copied().flatten()
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }
}
