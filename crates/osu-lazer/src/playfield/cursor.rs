//! `OsuCursorContainer` with the Argon cursor (or, for the Triangles skin, lazer's `DefaultCursor` and `DefaultCursorTrail`): the cursor that follows the replay's position and expands while a key is down, the trail
//! node, the ripple visualiser and the (empty) particles.
//!
//! lazer: osu.Game.Rulesets.Osu/UI/Cursor/OsuCursorContainer.cs, OsuCursor.cs, CursorRippleVisualiser.cs, CursorTrail.cs,
//! osu.Game.Rulesets.Osu/UI/Cursor/SkinnableCursor.cs (`Expand`, `Contract`), osu.Game.Rulesets.Osu/Skinning/Argon/ArgonCursor.cs,
//! ArgonCursorTrail.cs, osu.Game/Rulesets/UI/GameplayCursorContainer.cs; for the Triangles skin OsuCursor.DefaultCursor and
//! OsuCursorContainer.DefaultCursorTrail.
//!
//! Unfinished:
//! - the trail: `ArgonCursorTrail` is one node (as in the oracle's tree) whose quads come from lazer's `CursorTrail` draw node and its
//!   `CursorTrail` shader. Neither `osu-ui` nor `osu-render` has a primitive for it, so the trail is not drawn. `Cursor::draw_trail`
//!   stops with `todo!`. Upgrade with a `Kind::CursorTrail` in `osu-ui` and a shader in `osu-render` (proposal for their owners).
//! - ripples: `OsuRulesetSetting.ShowCursorRipples` is off by default; the visualiser holds its pool only (as in the oracle's dump).
//! - the cursor scale (`GameplayCursorSize`, `AutoCursorSize`, `ModScaleAdjust`) is 1, lazer's default for the offline player.
//! - the popped-out state (`PopOut`: fade to 0.05, scale 0.8) is not reached by a replay.

use crate::argon::colour::{color4_bytes, darken, opacity};
use crate::argon::pieces::{add_circle, add_circular_container, gradient_vertical, update_circulars};
use osu_ui::{v2, Anchor, Axes, BlendingParameters, Color4, ColourInfo, Easing, EdgeEffect, EdgeEffectType, Kind, NodeId, Op, Tree, Vec2};

/// lazer: OsuCursor.SIZE
pub const SIZE: f32 = 28.0;
/// lazer: SkinnableCursor.pressed_scale
const PRESSED_SCALE: f32 = 1.2;
/// lazer: SkinnableCursor.released_scale
const RELEASED_SCALE: f32 = 1.0;

pub struct Cursor {
    pub root: NodeId,
    /// the `OsuCursor`
    pub cursor: NodeId,
    /// `SkinnableCursor.ExpandTarget`
    pub expand_target: NodeId,
    /// the trail node (`ArgonCursorTrail`)
    pub trail: NodeId,
    circulars: Vec<NodeId>,
    /// lazer: OsuCursorContainer.downCount
    down_count: i32,
    left: bool,
    right: bool,
}

impl Cursor {
    /// `OsuCursorContainer` as the oracle's tree has it, under `parent` (the playfield).
    pub fn add(tree: &mut Tree, parent: NodeId, triangles: bool) -> Cursor {
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, "OsuCursorContainer");
        tree.set_relative_size_axes(root, Axes::BOTH);
        // OsuCursorContainer(): InternalChild = fadeContainer
        let fade = tree.add(root, Kind::Container);
        tree.set_relative_size_axes(fade, Axes::BOTH);

        // cursorTrail = new SkinnableDrawable(CursorTrail, ...): the Argon skin gives an ArgonCursorTrail
        let trail_skin = tree.add(fade, Kind::Container);
        tree.set_type_name(trail_skin, "SkinnableDrawable");
        tree.set_relative_size_axes(trail_skin, Axes::BOTH);
        let trail = tree.add(trail_skin, Kind::Container);
        centre(tree, trail);
        tree.set_relative_size_axes(trail, Axes::BOTH);
        if triangles {
            // DefaultCursorTrail.load: Texture = cursortrail, Scale = new Vector2(1 / Texture.ScaleAdjust)
            // PROVEN (oracle `--skin triangles`: scale 0.5): `Cursor/cursortrail` is a @2x texture, `ScaleAdjust` 2
            tree.set_type_name(trail, "DefaultCursorTrail");
            tree.set_scale(trail, v2(0.5, 0.5));
        } else {
            tree.set_type_name(trail, "ArgonCursorTrail");
            // ArgonCursorTrail.load: Scale = 0.8 / Texture.ScaleAdjust, Blending = Additive, Alpha = 0.8 (`cursortrail` is a @2x texture)
            // PROVEN (oracle: scale 0.4): `Cursor/cursortrail` is a @2x texture, `ScaleAdjust` 2
            tree.set_scale(trail, v2(0.4, 0.4));
            tree.set_blending(trail, BlendingParameters::ADDITIVE);
            tree.set_alpha(trail, 0.8);
        }

        // rippleVisualiser = new CursorRippleVisualiser(): AddInternal(ripplePool)
        let ripples = tree.add(fade, Kind::Container);
        tree.set_type_name(ripples, "CursorRippleVisualiser");
        tree.set_relative_size_axes(ripples, Axes::BOTH);
        let pool = tree.add(ripples, Kind::Container);
        tree.set_type_name(pool, "DrawablePool");

        // new SkinnableDrawable(CursorParticles): the Argon skin has none
        let particles = tree.add(fade, Kind::Container);
        tree.set_type_name(particles, "SkinnableDrawable");
        tree.set_relative_size_axes(particles, Axes::BOTH);
        let empty = tree.add(particles, Kind::Container);
        tree.set_type_name(empty, "EmptyDrawable");
        centre(tree, empty);

        // GameplayCursorContainer / CursorContainer.load: Add(ActiveCursor = CreateCursor()), into `Content` (the fade container)
        let mut circulars = Vec::new();
        let cursor = tree.add(fade, Kind::Container);
        tree.set_type_name(cursor, "OsuCursor");
        tree.set_origin(cursor, Anchor::CENTRE);
        // OsuCursor.load: InternalChild = cursorScaleContainer
        let scale_container = tree.add(cursor, Kind::Container);
        centre(tree, scale_container);
        tree.set_relative_size_axes(scale_container, Axes::BOTH);
        let skinnable = tree.add(scale_container, Kind::Container);
        tree.set_type_name(skinnable, "SkinnableDrawable");
        centre(tree, skinnable);
        tree.set_relative_size_axes(skinnable, Axes::BOTH);

        let expand_target = if triangles {
            add_default_cursor(tree, skinnable, &mut circulars)
        } else {
            // ArgonCursor
            let argon = tree.add(skinnable, Kind::Container);
            tree.set_type_name(argon, "ArgonCursor");
            centre(tree, argon);
            tree.set_relative_size_axes(argon, Axes::BOTH);
            let pink = color4_bytes(0xFC, 0x61, 0x8F, 255);
            let expand_target = add_circular_container(tree, argon, &mut circulars);
            centre(tree, expand_target);
            tree.set_relative_size_axes(expand_target, Axes::BOTH);
            tree.set_border_thickness(expand_target, 6.0);
            tree.set_border_colour(expand_target, gradient_vertical(pink, color4_bytes(0xBB, 0x1A, 0x41, 255)));
            let fill = tree.add(expand_target, Kind::Box);
            tree.set_relative_size_axes(fill, Axes::BOTH);
            tree.set_alpha(fill, 0.4);
            tree.set_colour(fill, ColourInfo::from_color4(darken(pink, 0.6)));
            let ring = add_circular_container(tree, expand_target, &mut circulars);
            centre(tree, ring);
            tree.set_relative_size_axes(ring, Axes::BOTH);
            tree.set_border_thickness(ring, 2.0);
            tree.set_border_colour(ring, ColourInfo::from_color4(opacity(Color4::WHITE, 0.8)));
            let ring_box = tree.add(ring, Kind::Box);
            tree.set_relative_size_axes(ring_box, Axes::BOTH);
            tree.set_always_present(ring_box, true);
            tree.set_alpha(ring_box, 0.0);
            let dot = add_circle(tree, argon, &mut circulars);
            centre(tree, dot);
            tree.set_relative_size_axes(dot, Axes::BOTH);
            tree.set_scale(dot, v2(0.2, 0.2));
            tree.set_colour(dot, ColourInfo::from_color4(color4_bytes(255, 255, 255, 255)));
            tree.set_edge_effect(dot, EdgeEffect { kind: EdgeEffectType::Glow, radius: 20.0, roundness: 0.0, offset: Vec2::ZERO, colour: color4_bytes(171, 255, 255, 100), hollow: false });

            expand_target
        };

        // OsuCursor(): Size = SIZE (after the children, see `argon::pieces`)
        tree.set_size(cursor, v2(SIZE, SIZE));
        Cursor { root, cursor, expand_target, trail, circulars, down_count: 0, left: false, right: false }
    }

    /// The replay's input at the pass: `CursorContainer.OnMouseMove` (the position) and `OsuCursorContainer.OnPressed` / `OnReleased`
    /// for the left and right button. Call it in the input phase of the pass, with the clock at the pass's time.
    pub fn set_input(&mut self, tree: &mut Tree, x: f32, y: f32, left: bool, right: bool) {
        tree.set_position(self.cursor, v2(x, y));
        for (button, now) in [(0, left), (1, right)] {
            let was = if button == 0 { self.left } else { self.right };
            if now && !was {
                self.down_count += 1;
                self.update_expanded_state(tree);
            } else if !now && was {
                // Math.Max(0, downCount - 1)
                self.down_count = (self.down_count - 1).max(0);
                if self.down_count == 0 {
                    self.update_expanded_state(tree);
                }
            }
            if button == 0 {
                self.left = now;
            } else {
                self.right = now;
            }
        }
    }

    /// lazer: OsuCursorContainer.updateExpandedState
    fn update_expanded_state(&self, tree: &mut Tree) {
        if self.down_count > 0 {
            // OsuCursor.Expand (`cursorExpand` is true unless the skin says otherwise) -> SkinnableCursor.Expand
            let s = tree.apply_op(self.expand_target, Op::ScaleTo { scale: v2(RELEASED_SCALE, RELEASED_SCALE), duration: 0.0, easing: Easing::None });
            tree.seq_append_op(s, Op::ScaleTo { scale: v2(PRESSED_SCALE, PRESSED_SCALE), duration: 400.0, easing: Easing::OutElasticHalf });
        } else {
            // SkinnableCursor.Contract
            tree.apply_op(self.expand_target, Op::ScaleTo { scale: v2(RELEASED_SCALE, RELEASED_SCALE), duration: 400.0, easing: Easing::OutQuad });
        }
    }

    /// `CircularContainer.Update` of the cursor's circles, for the draw tree generation of this pass.
    pub fn update_circulars(&self, tree: &mut Tree) {
        update_circulars(tree, &self.circulars);
    }

    /// `CursorTrail`'s draw node: quads of the parts that have not faded.
    pub fn draw_trail(&self) -> ! {
        todo!("CursorTrail: no draw primitive for lazer's `CursorTrail` shader in osu-ui / osu-render")
    }
}

/// `Anchor = Origin = Centre`
fn centre(tree: &mut Tree, n: NodeId) {
    tree.set_anchor(n, Anchor::CENTRE);
    tree.set_origin(n, Anchor::CENTRE);
}

/// lazer: OsuCursor.DefaultCursor. Returns its `ExpandTarget`.
fn add_default_cursor(tree: &mut Tree, parent: NodeId, circulars: &mut Vec<NodeId>) -> NodeId {
    let cursor = tree.add(parent, Kind::Container);
    tree.set_type_name(cursor, "DefaultCursor");
    centre(tree, cursor);
    tree.set_relative_size_axes(cursor, Axes::BOTH);
    let expand_target = add_circular_container(tree, cursor, circulars);
    centre(tree, expand_target);
    tree.set_relative_size_axes(expand_target, Axes::BOTH);
    tree.set_border_thickness(expand_target, SIZE / 6.0);
    tree.set_border_colour(expand_target, ColourInfo::from_color4(Color4::WHITE));
    tree.set_edge_effect(expand_target, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 5.0, roundness: 0.0, offset: Vec2::ZERO, colour: opacity(PINK, 0.5), hollow: false });
    let always = tree.add(expand_target, Kind::Box);
    tree.set_relative_size_axes(always, Axes::BOTH);
    tree.set_alpha(always, 0.0);
    tree.set_always_present(always, true);
    let inner = add_circular_container(tree, expand_target, circulars);
    centre(tree, inner);
    tree.set_relative_size_axes(inner, Axes::BOTH);
    tree.set_border_thickness(inner, SIZE / 3.0);
    tree.set_border_colour(inner, ColourInfo::from_color4(opacity(Color4::WHITE, 0.5)));
    let inner_box = tree.add(inner, Kind::Box);
    tree.set_relative_size_axes(inner_box, Axes::BOTH);
    tree.set_alpha(inner_box, 0.0);
    tree.set_always_present(inner_box, true);
    let dot = add_circle(tree, cursor, circulars);
    centre(tree, dot);
    tree.set_relative_size_axes(dot, Axes::BOTH);
    tree.set_scale(dot, v2(0.14, 0.14));
    tree.set_colour(dot, ColourInfo::from_color4(color4_bytes(34, 93, 204, 255)));
    tree.set_edge_effect(dot, EdgeEffect { kind: EdgeEffectType::Glow, radius: 8.0, roundness: 0.0, offset: Vec2::ZERO, colour: Color4::WHITE, hollow: false });
    expand_target
}

/// osuTK `Color4.Pink`
const PINK: Color4 = Color4::new(1.0, 0.7529412, 0.79607844, 1.0);
