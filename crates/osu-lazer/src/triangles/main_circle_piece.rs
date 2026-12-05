//! lazer: osu.Game.Rulesets.Osu/Skinning/Default/MainCirclePiece.cs MainCirclePiece, CirclePiece.cs CirclePiece (the Triangles skin's
//! hit circle body).

use super::pieces::*;
use super::TrianglesTextures;
use crate::argon::fx::{fade_out, fade_to, scale_to};
use crate::argon::main_circle_piece::ArmedState;
use crate::argon::pieces::{add_ring_piece, KiaiFlash, OBJECT_DIMENSIONS, OBJECT_RADIUS};
use osu_ui::{v2, Anchor, Color4, ColourInfo, Easing, Kind, NodeId, Op, Tree};

pub struct MainCirclePiece {
    pub root: NodeId,
    glow: NodeId,
    circle: NodeId,
    number: NodeId,
    number_text: NodeId,
    ring: NodeId,
    flash: NodeId,
    explode: NodeId,
    pub kiai_flash: KiaiFlash,
}

impl MainCirclePiece {
    /// lazer: `new MainCirclePiece()` and its `load` / the children's. `start_time` is the hit object's (`CirclePiece`'s and
    /// `ExplodePiece`'s `Reset((int)obj.HitObject.StartTime)`).
    pub fn add(tree: &mut Tree, parent: NodeId, start_time: f64, textures: &TrianglesTextures, circulars: &mut Vec<NodeId>) -> MainCirclePiece {
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, "MainCirclePiece");
        tree.set_anchor(root, Anchor::CENTRE);
        tree.set_origin(root, Anchor::CENTRE);

        let glow = add_glow_piece(tree, root, &textures.ring_glow);

        let (circle, circle_triangles, kiai_flash) = add_circle_piece(tree, root, textures);

        let (number, number_text) = add_number_piece(tree, root);
        let ring = add_ring_piece(tree, root, 9.0, circulars);
        let flash = add_flash_piece(tree, root, circulars);
        let (explode, explode_triangles) = add_explode_piece(tree, root);
        tree.set_size(root, OBJECT_DIMENSIONS);

        // CirclePiece.load / ExplodePiece.load: onHitObjectApplied -> triangles.Reset((int)obj.HitObject.StartTime)
        reset_triangles_piece(tree, circle_triangles, start_time);
        reset_triangles_piece(tree, explode_triangles, start_time);

        MainCirclePiece { root, glow, circle, number, number_text, ring, flash, explode, kiai_flash }
    }

    /// lazer: `indexInCurrentCombo.BindValueChanged(index => number.Text = (index.NewValue + 1).ToString(), true)`
    pub fn set_index_in_combo(&self, tree: &mut Tree, index: i32) {
        tree.set_text(self.number_text, &(index + 1).to_string());
    }

    /// lazer: the `accentColour.BindValueChanged` of LoadComplete: `explode.Colour = glow.Colour = circle.Colour = colour`.
    pub fn set_accent_colour(&mut self, tree: &mut Tree, colour: Color4) {
        let c = ColourInfo::from_color4(colour);
        tree.set_colour(self.explode, c);
        tree.set_colour(self.glow, c);
        tree.set_colour(self.circle, c);
    }

    /// lazer: MainCirclePiece.updateStateTransforms (`ApplyCustomUpdateState`). `state_update_time` is
    /// `DrawableHitObject.StateUpdateTime` (the hit object's start time), `hit_state_update_time` its `HitStateUpdateTime`.
    pub fn update_state_transforms(&mut self, tree: &mut Tree, state_update_time: f64, hit_state_update_time: f64, state: ArmedState) {
        let seq = tree.begin_absolute_sequence(self.root, state_update_time, true);
        fade_out(tree, self.glow, 400.0, Easing::None);
        tree.end_absolute_sequence(seq);

        let seq = tree.begin_absolute_sequence(self.root, hit_state_update_time, true);
        if state == ArmedState::Hit {
            const FLASH_IN: f64 = 40.0;
            const FLASH_OUT: f64 = 100.0;

            let s = fade_to(tree, self.flash, 0.8, FLASH_IN, Easing::None);
            let s = tree.seq_then(s, 0.0);
            tree.seq_append_op(s, Op::FadeOut { duration: FLASH_OUT, easing: Easing::None });

            tree.apply_op(self.explode, Op::FadeIn { duration: FLASH_IN, easing: Easing::None });
            scale_to(tree, self.root, v2(1.5, 1.5), 400.0, Easing::OutQuad);

            tree.begin_delayed_sequence(self.root, FLASH_IN, true);
            // after the flash, we can hide some elements that were behind it
            fade_out(tree, self.ring, 0.0, Easing::None);
            fade_out(tree, self.circle, 0.0, Easing::None);
            fade_out(tree, self.number, 0.0, Easing::None);
            fade_out(tree, self.root, 800.0, Easing::None);
            tree.end_delayed_sequence(self.root, FLASH_IN, true);
        }
        tree.end_absolute_sequence(seq);
    }
}

/// lazer: CirclePiece (the disc, `KiaiFlash` and `TrianglesPiece` in a masked circle). Returns it, its `TrianglesPiece` (the caller
/// resets it with `reset_triangles_piece`) and its `KiaiFlash`. The caller sets the colour.
pub fn add_circle_piece(tree: &mut Tree, parent: NodeId, textures: &TrianglesTextures) -> (NodeId, NodeId, KiaiFlash) {
        // CirclePiece: Size = OBJECT_DIMENSIONS, Masking, CornerRadius = Size.X / 2, CornerExponent = 2, centred
        let circle = tree.add(parent, Kind::Container);
        tree.set_type_name(circle, "CirclePiece");
        tree.set_masking(circle, true);
        tree.set_corner_radius(circle, OBJECT_RADIUS);
        tree.set_corner_exponent(circle, 2.0);
        tree.set_anchor(circle, Anchor::CENTRE);
        tree.set_origin(circle, Anchor::CENTRE);
        let disc = tree.add(circle, Kind::Sprite);
        tree.set_anchor(disc, Anchor::CENTRE);
        tree.set_origin(disc, Anchor::CENTRE);
        tree.set_texture(disc, Some(textures.disc.clone()));
        let kiai_flash = KiaiFlash::add(tree, circle);
        let circle_triangles = add_triangles_piece(tree, circle);
        tree.set_blending(circle_triangles, osu_ui::BlendingParameters::ADDITIVE);
        tree.set_relative_size_axes(circle_triangles, osu_ui::Axes::BOTH);
        tree.set_alpha(circle_triangles, 0.5);
        tree.set_size(circle, OBJECT_DIMENSIONS);

    (circle, circle_triangles, kiai_flash)
}
