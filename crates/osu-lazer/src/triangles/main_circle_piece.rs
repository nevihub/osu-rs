//! lazer: osu.Game.Rulesets.Osu/Skinning/Default/MainCirclePiece.cs MainCirclePiece, CirclePiece.cs CirclePiece (the Triangles skin's
//! hit circle body).

use super::pieces::*;
use super::TrianglesTextures;
use crate::argon::fx::{fade_out, fade_to, scale_to};
use crate::argon::main_circle_piece::ArmedState;
use crate::argon::pieces::{add_ring_piece, KiaiFlash, OBJECT_DIMENSIONS, OBJECT_RADIUS};
use osu_ui::triangles::LegacyParticle;
use osu_ui::{v2, Anchor, Color4, ColourInfo, Easing, Kind, NodeId, Op, Tree};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The particles a hit circle drawable's two `TrianglesPiece`s (`CirclePiece`, `ExplodePiece`) hold.
#[derive(Clone, Default)]
pub struct PieceParts {
    circle: Vec<LegacyParticle>,
    explode: Vec<LegacyParticle>,
}

/// lazer: `DrawablePool<DrawableHitCircle>` (and the slider head's), as far as the triangles go. A pool hands out the drawable that
/// went back last (a stack), and a drawable keeps its `TrianglesPiece`s' particles while it waits: `Triangles.Reset(seed)` of the
/// next use finds as many particles as it wants only when none left the top of the piece during the last use (`CreateNewTriangles`
/// is false), and then places them anew and keeps their scales and shades. A drawable that was never used has no particles (its
/// `LoadComplete` made the `Reset()` at size zero). The 20 drawables a pool makes ahead are all such, so an empty pool hands out one.
///
/// PROVEN (oracle `triangle_particles` of `spinner_heavy` at 45300 to 46700 ms, see `check/triangle_particles.py`).
#[derive(Clone, Default)]
pub struct TrianglesPools(Arc<Mutex<HashMap<&'static str, Vec<PieceParts>>>>);

impl TrianglesPools {
    /// `DrawablePool.Get`: the drawable that went back last, or a new one.
    fn get(&self, kind: &'static str) -> PieceParts {
        self.0.lock().expect("triangles pools").get_mut(kind).and_then(|p| p.pop()).unwrap_or_default()
    }

    /// `DrawablePool.Return`
    fn put(&self, kind: &'static str, parts: PieceParts) {
        self.0.lock().expect("triangles pools").entry(kind).or_default().push(parts);
    }
}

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
    circle_triangles: NodeId,
    explode_triangles: NodeId,
    /// the pool (`HitCircle` or `SliderHeadCircle`) the drawable came from and goes back to
    pool_kind: &'static str,
    /// the particles as of the last `checkpoint`
    kept: PieceParts,
    /// the drawable went back to its pool
    released: bool,
}

impl MainCirclePiece {
    /// lazer: `new MainCirclePiece()` and its `load` / the children's. `start_time` is the hit object's (`CirclePiece`'s and
    /// `ExplodePiece`'s `Reset((int)obj.HitObject.StartTime)`).
    ///
    /// `pool_kind` names the pool of the drawable (`HitCircle` or `SliderHeadCircle`, the oracle's `hit_object` type): its
    /// `TrianglesPiece`s start with what the drawable the pool hands out kept.
    pub fn add(tree: &mut Tree, parent: NodeId, start_time: f64, pool_kind: &'static str, textures: &TrianglesTextures, circulars: &mut Vec<NodeId>) -> MainCirclePiece {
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
        let taken = textures.pools.get(pool_kind);
        tree.triangles_legacy_load(circle_triangles, &taken.circle);
        tree.triangles_legacy_load(explode_triangles, &taken.explode);
        reset_triangles_piece(tree, circle_triangles, start_time);
        reset_triangles_piece(tree, explode_triangles, start_time);

        let mut piece = MainCirclePiece { root, glow, circle, number, number_text, ring, flash, explode, kiai_flash, circle_triangles, explode_triangles, pool_kind, kept: taken, released: false };
        piece.checkpoint(tree);
        piece
    }

    /// Remembers the particles, which are what the drawable keeps in its pool when it goes back (the node is gone by then).
    pub fn checkpoint(&mut self, tree: &Tree) {
        if self.released {
            return;
        }
        self.kept.circle.clear();
        self.kept.circle.extend_from_slice(tree.triangles_legacy_parts(self.circle_triangles));
        self.kept.explode.clear();
        self.kept.explode.extend_from_slice(tree.triangles_legacy_parts(self.explode_triangles));
    }

    /// `DrawablePool.Return`: the drawable's particles wait for the next one the pool hands out.
    pub fn release(&mut self, textures: &TrianglesTextures) {
        if std::mem::replace(&mut self.released, true) {
            return;
        }
        textures.pools.put(self.pool_kind, std::mem::take(&mut self.kept));
    }

    /// The `BeatSyncedContainer` update of the piece's `KiaiFlash`.
    pub fn update_beat(&mut self, tree: &mut Tree, src: &crate::main_menu::beat::BeatSource, time: f64) {
        self.kiai_flash.update_beat(tree, src, time);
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
