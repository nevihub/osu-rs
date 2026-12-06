//! `TrianglesPiece` and the small pieces of the Triangles skin's hit circle.
//!
//! lazer: osu.Game.Rulesets.Osu/Skinning/Default/TrianglesPiece.cs, GlowPiece.cs, FlashPiece.cs, NumberPiece.cs, ExplodePiece.cs,
//! RingPiece.cs (shared with Argon: `crate::argon::pieces::add_ring_piece`).

use crate::argon::pieces::{add_circular_container, OBJECT_DIMENSIONS};
use crate::rng::DotNetRandom;
use crate::text::init_osu_sprite_text;
use osu_ui::{Anchor, Axes, BlendingParameters, Color4, EdgeEffect, EdgeEffectType, FontWeight, Kind, NodeId, OsuFont, Texture, Tree, Typeface, Vec2};

/// lazer: TrianglesPiece(): `TriangleScale = 1.2f; SpawnRatio = 0.5f; HideAlphaDiscrepancies = false; ClampAxes = Axes.None;`
/// and `CreateNewTriangles => false`. The particles are made by `reset_triangles_piece`.
///
/// The caller sets `Blending`, `Alpha` and the relative size.
pub fn add_triangles_piece(tree: &mut Tree, parent: NodeId) -> NodeId {
    let t = tree.add(parent, Kind::Triangles);
    tree.set_type_name(t, "TrianglesPiece");
    // the random source is the first `Reset(seed)`'s; a piece that is never reset would draw from `RNG` (never the case here)
    tree.set_triangles_legacy(t, 1.2, 0.5, false, Axes::NONE, false, Box::new(|| panic!("a TrianglesPiece that was never reset")));
    t
}

/// lazer: `triangles.Reset((int)obj.HitObject.StartTime)` (`CirclePiece.onHitObjectApplied`, `ExplodePiece.onHitObjectApplied`):
/// the particles are made again from `new Random(seed)`.
///
/// A pooled drawable keeps its particles between uses (`main_circle_piece::TrianglesPools`); the caller has put them in the node
/// (`Tree::triangles_legacy_load`), so a `Reset` with as many as the piece wants only places them anew. PROVEN against the oracle's
/// particles (`check/triangle_particles.py`, test `triangle_particles_match_lazer`).
///
/// The spinner's `DrawablePool<DrawableSpinner>` keeps its piece's particles in the node itself (`playfield::spinner`, `Playfield`'s
/// spinner pool): a spinner that reuses a drawable finds them there, as above. STRONG, not proven against the oracle (no golden has a
/// spinner that reuses a drawable with the Triangles skin); `tests/it/spinner_pool.rs` checks it against the model.
pub fn reset_triangles_piece(tree: &mut Tree, piece: NodeId, start_time: f64) {
    let mut rng = DotNetRandom::new(start_time as i32);
    tree.triangles_legacy_reset(piece, Some(Box::new(move || rng.next_double() as f32)));
}

/// lazer: GlowPiece (a Container with a `ring-glow` sprite), `Colour` is set by the main piece.
pub fn add_glow_piece(tree: &mut Tree, parent: NodeId, ring_glow: &Texture) -> NodeId {
    let g = tree.add(parent, Kind::Container);
    tree.set_type_name(g, "GlowPiece");
    centre(tree, g);
    // load: Child = new Sprite { Anchor/Origin = Centre, Texture = ring-glow, Blending = Additive, Alpha = 0.5 }
    let s = tree.add(g, Kind::Sprite);
    centre(tree, s);
    tree.set_texture(s, Some(ring_glow.clone()));
    tree.set_blending(s, BlendingParameters::ADDITIVE);
    tree.set_alpha(s, 0.5);
    tree.set_relative_size_axes(g, Axes::BOTH);
    g
}

/// lazer: FlashPiece (the Triangles skin's, in `Skinning/Default`).
pub fn add_flash_piece(tree: &mut Tree, parent: NodeId, circulars: &mut Vec<NodeId>) -> NodeId {
    let f = tree.add(parent, Kind::Container);
    tree.set_type_name(f, "FlashPiece");
    let c = add_circular_container(tree, f, circulars);
    let b = tree.add(c, Kind::Box);
    tree.set_relative_size_axes(b, Axes::BOTH);
    tree.set_relative_size_axes(c, Axes::BOTH);
    tree.set_size(f, OBJECT_DIMENSIONS);
    centre(tree, f);
    tree.set_blending(f, BlendingParameters::ADDITIVE);
    tree.set_alpha(f, 0.0);
    f
}

/// lazer: NumberPiece. Returns the piece and the `OsuSpriteText` of its `SkinnableSpriteText`.
pub fn add_number_piece(tree: &mut Tree, parent: NodeId) -> (NodeId, NodeId) {
    let n = tree.add(parent, Kind::Container);
    tree.set_type_name(n, "NumberPiece");
    centre(tree, n);
    let glow = tree.add(n, Kind::Container);
    tree.set_masking(glow, true);
    tree.set_edge_effect(glow, EdgeEffect { kind: EdgeEffectType::Glow, radius: 60.0, roundness: 0.0, offset: Vec2::ZERO, colour: Color4::new(1.0, 1.0, 1.0, 0.5), hollow: false });
    // SkinnableSpriteText: a SkinnableDrawable (relative size) whose content is the lookup's default: an OsuSpriteText, centred
    let skinnable = tree.add(n, Kind::Container);
    tree.set_type_name(skinnable, "SkinnableSpriteText");
    let text = tree.add(skinnable, Kind::Text);
    init_osu_sprite_text(tree, text);
    tree.set_font(text, OsuFont::get_font(Typeface::Venera, 40.0, FontWeight::Bold, false, false));
    tree.set_use_full_glyph_height(text, false);
    centre(tree, text);
    tree.set_text(text, "1");
    tree.set_relative_size_axes(skinnable, Axes::BOTH);
    (n, text)
}

/// lazer: ExplodePiece (a Container with a `TrianglesPiece`, hidden until the object is hit).
pub fn add_explode_piece(tree: &mut Tree, parent: NodeId) -> (NodeId, NodeId) {
    let e = tree.add(parent, Kind::Container);
    tree.set_type_name(e, "ExplodePiece");
    let t = add_triangles_piece(tree, e);
    tree.set_blending(t, BlendingParameters::ADDITIVE);
    tree.set_relative_size_axes(t, Axes::BOTH);
    tree.set_alpha(t, 0.2);
    tree.set_size(e, OBJECT_DIMENSIONS);
    centre(tree, e);
    tree.set_blending(e, BlendingParameters::ADDITIVE);
    tree.set_alpha(e, 0.0);
    (e, t)
}

fn centre(tree: &mut Tree, n: NodeId) {
    tree.set_anchor(n, Anchor::CENTRE);
    tree.set_origin(n, Anchor::CENTRE);
}
