//! The small drawables the Argon hit circle is made of: the framework's `Circle` / `CircularContainer`, lazer's `RingPiece`,
//! `KiaiFlash`, the Argon `FlashPiece` and the `DefaultApproachCircle`.
//!
//! Order of construction matters in one place: a drawable whose `RelativeSizeAxes` is set while its parent still has size zero keeps
//! the size 1 (the framework sets the axes before the drawable is parented, where the conversion factor is 1). So every relative child
//! is added before its parent gets its size.

use crate::main_menu::beat::{BeatSource, BeatSynced};
use osu_ui::{v2, Anchor, Axes, BlendingParameters, Color4, ColourInfo, EdgeEffect, EdgeEffectType, Kind, NodeId, SrgbColour, Texture, Tree, Vec2};

pub const OBJECT_RADIUS: f32 = 64.0;
pub const OBJECT_DIMENSIONS: Vec2 = v2(OBJECT_RADIUS * 2.0, OBJECT_RADIUS * 2.0);

/// framework: CircularContainer. `Update` sets `CornerRadius = Math.Min(DrawSize.X, DrawSize.Y) / 2f`; the owner calls
/// `update_circulars` every frame for the nodes it lists here.
pub fn add_circular_container(tree: &mut Tree, parent: NodeId, circulars: &mut Vec<NodeId>) -> NodeId {
    let c = tree.add(parent, Kind::Container);
    tree.set_type_name(c, "CircularContainer");
    tree.set_masking(c, true);
    circulars.push(c);
    c
}

/// framework: Circle (a CircularContainer with a relative `Box` child). Size it after this returns.
pub fn add_circle(tree: &mut Tree, parent: NodeId, circulars: &mut Vec<NodeId>) -> NodeId {
    let c = tree.add(parent, Kind::Container);
    tree.set_type_name(c, "Circle");
    tree.set_masking(c, true);
    let b = tree.add(c, Kind::Box);
    tree.set_relative_size_axes(b, Axes::BOTH);
    circulars.push(c);
    c
}

/// framework: CircularContainer.Update, for every listed node (after the frame's transforms, before the draw).
///
/// A node that is not drawn (itself or an ancestor not present) is not visited by `GenerateDrawNodeSubtree`, so its radius stays.
pub fn update_circulars(tree: &mut Tree, circulars: &[NodeId]) {
    for &c in circulars {
        let mut drawn = true;
        let mut at = Some(c);
        while let Some(n) = at {
            let node = tree.node(n);
            if !node.is_present() || !node.is_alive {
                drawn = false;
                break;
            }
            at = node.parent;
        }
        if !drawn {
            continue;
        }
        let ds = tree.draw_size(c);
        tree.set_corner_radius(c, ds.x.min(ds.y) / 2.0);
    }
}

/// lazer: osu.Game.Rulesets.Osu/Skinning/Default/RingPiece.cs RingPiece(thickness). `Size` is `OBJECT_DIMENSIONS`.
pub fn add_ring_piece(tree: &mut Tree, parent: NodeId, thickness: f32, circulars: &mut Vec<NodeId>) -> NodeId {
    let r = add_circular_container(tree, parent, circulars);
    tree.set_type_name(r, "RingPiece");
    let b = tree.add(r, Kind::Box);
    tree.set_always_present(b, true);
    tree.set_alpha(b, 0.0);
    tree.set_relative_size_axes(b, Axes::BOTH);
    tree.set_size(r, OBJECT_DIMENSIONS);
    tree.set_anchor(r, Anchor::CENTRE);
    tree.set_origin(r, Anchor::CENTRE);
    tree.set_border_thickness(r, thickness);
    tree.set_border_colour(r, ColourInfo::from_color4(Color4::WHITE));
    r
}

/// lazer: osu.Game.Rulesets.Osu/Skinning/Default/KiaiFlash.cs KiaiFlash (a `BeatSyncedContainer` with
/// `EarlyActivationMilliseconds = 80`: `update_beat` is its `Update`, `on_new_beat` its `OnNewBeat`).
pub struct KiaiFlash {
    pub node: NodeId,
    pub child: NodeId,
    /// the `BeatSyncedContainer` state
    beat: BeatSynced,
}

impl KiaiFlash {
    const FADE_LENGTH: f64 = 80.0;
    const FLASH_OPACITY: f32 = 0.25;
    /// `EarlyActivationMilliseconds`
    pub const EARLY_ACTIVATION: f64 = 80.0;

    pub fn add(tree: &mut Tree, parent: NodeId) -> KiaiFlash {
        let node = tree.add(parent, Kind::Container);
        tree.set_type_name(node, "KiaiFlash");
        tree.set_blending(node, BlendingParameters::ADDITIVE);
        let child = tree.add(node, Kind::Box);
        tree.set_colour(child, ColourInfo::from_color4(Color4::WHITE));
        tree.set_alpha(child, 0.0);
        tree.set_relative_size_axes(child, Axes::BOTH);
        tree.set_relative_size_axes(node, Axes::BOTH);
        KiaiFlash { node, child, beat: BeatSynced::new(Self::EARLY_ACTIVATION) }
    }

    /// lazer: `BeatSyncedContainer.Update`, with its `OnNewBeat` under `BeginDelayedSequence(-TimeSinceLastBeat)`;
    /// `time` is the gameplay clock's time, `src` the `GameplayClockContainer`'s beat source (the map's control points).
    /// Called for a drawable that is in the update tree (a live hit object's piece), as the legacy pieces are.
    pub fn update_beat(&mut self, tree: &mut Tree, src: &BeatSource, time: f64) {
        let Some(beat) = self.beat.update(src, time, 1.0) else { return };
        tree.begin_delayed_sequence(self.node, beat.sequence_delay, true);
        self.on_new_beat(tree, beat.effect.kiai, beat.timing.beat_length);
        tree.end_delayed_sequence(self.node, beat.sequence_delay, true);
    }

    /// lazer: KiaiFlash.OnNewBeat. `beat_length` is the timing point's beat length in ms.
    pub fn on_new_beat(&self, tree: &mut Tree, kiai_mode: bool, beat_length: f64) {
        use osu_ui::Easing;
        if !kiai_mode {
            return;
        }
        let s = super::fx::fade_to(tree, self.child, Self::FLASH_OPACITY, Self::EARLY_ACTIVATION, Easing::OutQuint);
        let s = tree.seq_then(s, 0.0);
        tree.seq_append_op(s, osu_ui::Op::FadeOut { duration: Self::FADE_LENGTH.max(beat_length - Self::FADE_LENGTH), easing: Easing::OutSine });
    }
}

/// lazer: ArgonMainCirclePiece.FlashPiece (a Circle that glows with its colour).
pub struct FlashPiece {
    pub node: NodeId,
    /// `FlashPiece.HitLighting`
    pub hit_lighting: bool,
}

impl FlashPiece {
    pub fn add(tree: &mut Tree, parent: NodeId, circulars: &mut Vec<NodeId>) -> FlashPiece {
        let node = add_circle(tree, parent, circulars);
        tree.set_type_name(node, "FlashPiece");
        let child = tree.node(node).children[0];
        tree.set_size(node, v2(OBJECT_RADIUS, OBJECT_RADIUS));
        tree.set_anchor(node, Anchor::CENTRE);
        tree.set_origin(node, Anchor::CENTRE);
        tree.set_alpha(node, 0.0);
        tree.set_blending(node, BlendingParameters::ADDITIVE);
        // The edge effect provides the fill due to not being rendered hollow.
        tree.set_alpha(child, 0.0);
        tree.set_always_present(child, true);
        FlashPiece { node, hit_lighting: false }
    }

    /// lazer: FlashPiece.Update (after Circle's)
    pub fn update(&self, tree: &mut Tree) {
        // `Update` is only run on drawables that are alive in every ancestor (a removed slider head is not updated any more)
        if tree.node(self.node).type_name != Some("FlashPiece") {
            return;
        }
        let mut at = Some(self.node);
        while let Some(n) = at {
            let node = tree.node(n);
            if !node.is_alive {
                return;
            }
            at = node.parent;
        }
        let colour = tree.node(self.node).colour.tl.0;
        let effect = EdgeEffect {
            kind: EdgeEffectType::Glow,
            radius: OBJECT_RADIUS * if self.hit_lighting { 1.2 } else { 0.6 },
            roundness: 0.0,
            offset: Vec2::ZERO,
            colour,
            hollow: false,
        };
        if tree.node(self.node).edge_effect != effect {
            tree.set_edge_effect(self.node, effect);
        }
    }
}

/// lazer: osu.Game.Rulesets.Osu/Skinning/Default/DefaultApproachCircle.cs DefaultApproachCircle (a Sprite). `texture` is
/// `textures.Get("Gameplay/osu/approachcircle").WithMaximumSize(OBJECT_DIMENSIONS * 2)`; the picture is 128 display pixels, below the
/// maximum, so it is the texture itself.
pub fn add_default_approach_circle(tree: &mut Tree, parent: NodeId, texture: &Texture) -> NodeId {
    let s = tree.add(parent, Kind::Sprite);
    tree.set_type_name(s, "DefaultApproachCircle");
    tree.set_texture(s, Some(texture.clone()));
    // In triangles and argon skins, we expanded hitcircles to take up the full 128 px which are clickable,
    // but still use the old approach circle sprite.
    let k = 128.0f32 / 118.0f32;
    tree.set_scale(s, v2(k, k));
    s
}

/// `ColourInfo.GradientVertical(top, bottom)`
pub fn gradient_vertical(top: Color4, bottom: Color4) -> ColourInfo {
    ColourInfo::gradient_vertical(SrgbColour(top), SrgbColour(bottom))
}
