//! `OsuCursorContainer` with the Argon cursor (or, for the Triangles skin, lazer's `DefaultCursor` and `DefaultCursorTrail`): the cursor that follows the replay's position and expands while a key is down, the trail
//! node, the ripple visualiser and the particles of a file skin.
//!
//! lazer: osu.Game.Rulesets.Osu/UI/Cursor/OsuCursorContainer.cs, OsuCursor.cs, CursorRippleVisualiser.cs, CursorTrail.cs,
//! osu.Game.Rulesets.Osu/UI/Cursor/SkinnableCursor.cs (`Expand`, `Contract`), osu.Game.Rulesets.Osu/Skinning/Argon/ArgonCursor.cs,
//! ArgonCursorTrail.cs, osu.Game/Rulesets/UI/GameplayCursorContainer.cs; for the Triangles skin OsuCursor.DefaultCursor and
//! OsuCursorContainer.DefaultCursorTrail.
//!
//! The trail (`cursor_trail.rs`) is one `Kind::Quads` node, as the oracle's tree has one drawable `ArgonCursorTrail`; its parts, fade and
//! quads are `CursorTrail`'s, the renderer draws them as textured quads.
//!
//! Unfinished:
//! - ripples (`cursor_ripples.rs`): a file skin's `cursor-ripple` is not drawn, the default ring is.
//! - `ModScaleAdjust` is 1 (no mod of osu-rs sets it); `GameplayCursorSize` and `AutoCursorSize` come in through `set_scale`.
//! - the popped-out state (`PopOut`: fade to 0.05, scale 0.8) is not reached by a replay.

use super::cursor_ripples::CursorRipples;
use super::cursor_trail::{CursorTrail, TrailParams};
use super::particles::CursorParticles;
use crate::legacy::LegacyFieldSkin;
use crate::argon::colour::{color4_bytes, darken, opacity};
use crate::argon::pieces::{add_circle, add_circular_container, gradient_vertical, update_circulars};
use osu_ui::{v2, Anchor, Axes, BlendingParameters, Color4, ColourInfo, Easing, EdgeEffect, EdgeEffectType, Kind, NodeId, Op, Texture, Tree, Vec2};

/// lazer: OsuCursor.SIZE
pub const SIZE: f32 = 28.0;
/// lazer: SkinnableCursor.pressed_scale
const PRESSED_SCALE: f32 = 1.2;
/// lazer: SkinnableCursor.released_scale
const RELEASED_SCALE: f32 = 1.0;
/// lazer: LegacyCursor.pressed_scale
const LEGACY_PRESSED_SCALE: f32 = 1.3;
/// lazer: LegacyCursor.REVOLUTION_DURATION
const LEGACY_REVOLUTION_DURATION: f64 = 10000.0;

/// How the skin's cursor expands and contracts (`SkinnableCursor.Expand` / `Contract`).
#[derive(Clone, Copy)]
struct ExpandStyle {
    pressed: f32,
    expand_duration: f64,
    expand_easing: Easing,
    contract_duration: f64,
    contract_easing: Easing,
    /// `OsuCursor.cursorExpand`: without it `Expand` does nothing (`Contract` still runs)
    expands: bool,
}

pub struct Cursor {
    pub root: NodeId,
    /// the `OsuCursor`
    pub cursor: NodeId,
    /// `OsuCursor.cursorScaleContainer`
    scale_container: NodeId,
    /// `SkinnableCursor.ExpandTarget`
    pub expand_target: NodeId,
    /// the trail node (`ArgonCursorTrail`)
    pub trail_node: NodeId,
    show_trail: bool,
    /// `OsuCursorContainer.LoadComplete` runs the trail's `showTrail.BindValueChanged(..., true)` at the first update:
    /// a `set_show_trail` before the wrapper is loaded starts its 200 ms fade at that update instead of snapping the alpha.
    pending_trail_show: bool,
    /// `OsuCursorContainer.fadeContainer`: the space the cursor's position is in
    fade: NodeId,
    trail: CursorTrail,
    /// the last mouse position the trail was given (a move event comes only when it changes)
    last_mouse: Option<(f32, f32)>,
    /// `LegacyCursor.LoadComplete`: `ExpandTarget.Spin(REVOLUTION_DURATION, Clockwise)` is scheduled at the first update,
    /// when lazer's `LoadComplete` runs, not while the playfield is constructed (a reused tree can still hold the old clock).
    spin_pending: bool,
    expand: ExpandStyle,
    circulars: Vec<NodeId>,
    /// lazer: OsuCursorContainer.downCount
    down_count: i32,
    left: bool,
    right: bool,
    /// `LegacyCursorParticles` of a file skin that has `star2`
    pub(super) particles: Option<CursorParticles>,
    /// `CursorRippleVisualiser`
    ripples: CursorRipples,
}

impl Cursor {
    /// `OsuCursorContainer` as the oracle's tree has it, under `parent` (the playfield).
    /// `legacy`: the file skin's pieces (`LegacyCursor`, `LegacyCursorTrail`, `LegacyCursorParticles`), else the Argon or Triangles ones.
    pub fn add(tree: &mut Tree, parent: NodeId, triangles: bool, trail_texture: Texture, legacy: Option<&LegacyFieldSkin>) -> Cursor {
        Self::add_inner(tree, parent, triangles, trail_texture, legacy)
    }

    fn add_inner(tree: &mut Tree, parent: NodeId, triangles: bool, trail_texture: Texture, legacy: Option<&LegacyFieldSkin>) -> Cursor {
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
        // CursorTrail is a Drawable with its own draw node: a `Kind::Quads` leaf (`IsPresent => true`)
        let trail = tree.add(trail_skin, Kind::Quads);
        tree.set_always_present(trail, true);
        centre(tree, trail);
        tree.set_relative_size_axes(trail, Axes::BOTH);
        // OsuLegacySkinTransformer: `LegacyCursorTrail` when the skin has `cursortrail`; the legacy skin without it has nothing of its own here
        // lazer: SkinManager.AllSources: user skin, DefaultClassicSkin (its pictures are the next layer of the file chain, already looked
        // through by `LegacyFieldSkin::load`), then TrianglesSkin: a chain without `cursortrail` ends at `DefaultCursorTrail`
        let (legacy_trail_texture, trail_params, triangles_trail) = match legacy {
            Some(l) => match &l.cursor.trail {
                Some(t) => (Some(t.clone()), TrailParams::legacy(l.cursor.disjoint_trail, l.cursor.trail_centre, l.cursor.trail_rotate), false),
                None => (None, TrailParams::skinned(true), true),
            },
            None => (None, TrailParams::skinned(triangles), triangles),
        };
        if let (Some(l), Some(_)) = (legacy, &legacy_trail_texture) {
            // LegacyCursorTrail: `Blending = disjoint ? Inherit : Additive`, `Texture.ScaleAdjust *= 1.6`; relative size, centre
            tree.set_type_name(trail, "LegacyCursorTrail");
            if !l.cursor.disjoint_trail {
                tree.set_blending(trail, BlendingParameters::ADDITIVE);
            }
        } else if triangles_trail {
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
        let ripples = CursorRipples::add(tree, fade, legacy.and_then(|l| l.cursor.ripple.clone()));

        // new SkinnableDrawable(CursorParticles): the Argon skin has none
        let particles = tree.add(fade, Kind::Container);
        tree.set_type_name(particles, "SkinnableDrawable");
        tree.set_relative_size_axes(particles, Axes::BOTH);
        let mut spewers = None;
        if let Some(l) = legacy.filter(|l| l.cursor.particles.is_some()) {
            // LegacyCursorParticles: a `CompositeDrawable` whose two `ParticleSpewer`s (break and kiai) are not present until they are active
            // the two `ParticleSpewer`s (break and kiai) are absent until they are active (`particles.rs`)
            let p = tree.add(particles, Kind::Container);
            tree.set_type_name(p, "LegacyCursorParticles");
            centre(tree, p);
            if let Some(tex) = &l.cursor.particles {
                spewers = Some(CursorParticles::add(tree, p, tex.clone(), l.config.star_break_additive));
            }
        } else {
            let empty = tree.add(particles, Kind::Container);
            tree.set_type_name(empty, "EmptyDrawable");
            centre(tree, empty);
        }

        // GameplayCursorContainer / CursorContainer.load: Add(ActiveCursor = CreateCursor()), into `Content` (the fade container)
        let mut circulars = Vec::new();
        let parts = add_osu_cursor(tree, fade, false, triangles, legacy, &mut circulars);
        let OsuCursorParts { cursor, scale_container, expand_target, .. } = parts;
        let legacy_cursor = legacy.filter(|l| l.cursor.cursor.is_some());

        // OsuCursor(): Size = SIZE (after the children, see `argon::pieces`)
        tree.set_size(cursor, v2(SIZE, SIZE));
        let trail_state = CursorTrail::new(tree, trail, legacy_trail_texture.unwrap_or(trail_texture), trail_params);
        // LegacyCursor.LoadComplete: `if (spin) ExpandTarget.Spin(REVOLUTION_DURATION, Clockwise)`; scheduled on the
        // first update by `pre_update`, when lazer's LoadComplete runs on the play's clock.
        let spin_pending = legacy_cursor.is_some_and(|l| l.cursor.rotate);
        let expand = match legacy_cursor {
            // LegacyCursor.Expand / Contract (`OsuCursor.cursorExpand`: `CursorExpand`)
            Some(l) => ExpandStyle { pressed: LEGACY_PRESSED_SCALE, expand_duration: 100.0, expand_easing: Easing::Out, contract_duration: 100.0, contract_easing: Easing::Out, expands: l.config.cursor_expand },
            None => ExpandStyle { pressed: PRESSED_SCALE, expand_duration: 400.0, expand_easing: Easing::OutElasticHalf, contract_duration: 400.0, contract_easing: Easing::OutQuad, expands: true },
        };
        Cursor { root, cursor, scale_container, expand_target, trail_node: trail, show_trail: true, pending_trail_show: false, fade, trail: trail_state, last_mouse: None, spin_pending, expand, circulars, down_count: 0, left: false, right: false, particles: spewers, ripples }
    }

    pub(super) fn begin_input(&mut self, time: f64) {
        if let Some(p) = self.particles.as_mut() {
            p.begin_input(time);
        }
    }

    /// Each distinct move reaches the cursor effects before the frame's update.
    // lazer: CursorContainer.OnMouseMove, LegacyCursorParticleSpewer.OnMouseMove
    pub(super) fn move_to(&mut self, tree: &mut Tree, x: f32, y: f32) {
        tree.set_position(self.cursor, v2(x, y));
        if self.last_mouse != Some((x, y)) {
            self.last_mouse = Some((x, y));
            let screen = tree.to_screen_space(self.fade, v2(x, y));
            self.trail.on_mouse_move(tree, screen);
            if let Some(p) = self.particles.as_mut() {
                p.on_mouse_move(screen);
            }
        }
    }

    /// Set the final position and button state for this pass.
    pub fn set_input(&mut self, tree: &mut Tree, x: f32, y: f32, left: bool, right: bool) {
        self.move_to(tree, x, y);
        if let Some(p) = self.particles.as_mut() {
            p.set_keys(left, right);
        }
        for (button, now) in [(0, left), (1, right)] {
            let was = if button == 0 { self.left } else { self.right };
            if now && !was {
                self.down_count += 1;
                self.update_expanded_state(tree);
                // CursorRippleVisualiser.OnPressed
                self.ripples.on_pressed(tree, x, y);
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
        let e = self.expand;
        if self.down_count > 0 {
            // OsuCursor.Expand (`cursorExpand` is true unless the skin says otherwise) -> SkinnableCursor.Expand
            if !e.expands {
                return;
            }
            let s = tree.apply_op(self.expand_target, Op::ScaleTo { scale: v2(RELEASED_SCALE, RELEASED_SCALE), duration: 0.0, easing: Easing::None });
            tree.seq_append_op(s, Op::ScaleTo { scale: v2(e.pressed, e.pressed), duration: e.expand_duration, easing: e.expand_easing });
        } else {
            // SkinnableCursor.Contract
            tree.apply_op(self.expand_target, Op::ScaleTo { scale: v2(RELEASED_SCALE, RELEASED_SCALE), duration: e.contract_duration, easing: e.contract_easing });
        }
    }

    /// The update of `OsuCursorContainer` and the trail, before the tree's update: `trail.NewPartScale = ActiveCursor.CurrentExpandedScale`
    /// (what the expand target had after the last update, as the container's `Update` runs before its children's) and `CursorTrail.Update`
    /// (the trail's own clock, in ms).
    pub fn pre_update(&mut self, tree: &mut Tree, trail_clock: f64, time: f64) {
        self.trail.new_part_scale = tree.node(self.expand_target).scale;
        // `trail.PartRotation = ActiveCursor.CurrentRotation` (read before the spin of this frame, as the container updates first)
        self.trail.part_rotation = tree.node(self.expand_target).rotation;
        self.trail.update(tree, trail_clock);
        if let Some(p) = self.particles.as_mut() {
            p.update(tree, time);
        }
        // `OsuCursorContainer.LoadComplete` (showTrail.BindValueChanged(..., true)): the initial hide fades from 1 over 200 ms.
        if std::mem::take(&mut self.pending_trail_show) {
            let wrapper = tree.node(self.trail_node).parent.expect("the trail's SkinnableDrawable");
            let alpha = if self.show_trail { 1.0 } else { 0.0 };
            tree.apply_op(wrapper, Op::FadeTo { alpha, duration: 200.0, easing: Easing::None });
        }
        // `LegacyCursor.LoadComplete`: `if (spin) ExpandTarget.Spin(REVOLUTION_DURATION, Clockwise)`.
        // `Spin` = `RotateTo(0).RotateTo(360, duration).Loop(0)`; osu-ui's sequence keeps the instant `RotateTo(0)` for `Loop` like the framework's.
        if std::mem::take(&mut self.spin_pending) {
            let s = tree.apply_op(self.expand_target, Op::RotateTo { rotation: 0.0, duration: 0.0, easing: Easing::None });
            tree.seq_append_op(s, Op::RotateTo { rotation: 360.0, duration: LEGACY_REVOLUTION_DURATION, easing: Easing::None });
            tree.seq_loop(s, 0.0);
        }
    }

    /// `CursorTrail`'s draw node: the quads of the parts that have not faded, into the trail node (after the frame's update).
    pub fn build_trail(&self, tree: &mut Tree) {
        if self.show_trail || tree.node(tree.node(self.trail_node).parent.unwrap()).alpha > 0.0 {
            self.trail.build_quads(tree);
        } else if let Some(run) = tree.sprite_run_mut(self.trail_node) {
            run.parts.clear();
        }
        if let Some(p) = self.particles.as_ref() {
            p.build_quads(tree);
        }
    }

    /// Whether the skin's cursor has particles to spew (`LegacyCursorParticles`).
    pub fn has_particles(&self) -> bool {
        self.particles.is_some()
    }

    /// The break spewer's `Active` alone (`Player.IsBreakTime`).
    pub fn set_break_active(&mut self, in_break: bool) {
        if let Some(p) = self.particles.as_mut() {
            p.set_break_time(in_break);
        }
    }

    /// `Player.IsBreakTime` (the break spewer's `Active`) and `LegacyCursorParticles.Update`'s kiai result (the kiai spewer's).
    pub fn set_particle_state(&mut self, in_break: bool, kiai_tracked: bool) {
        if let Some(p) = self.particles.as_mut() {
            p.finish_input();
            p.set_break_time(in_break);
            p.set_kiai_tracked(kiai_tracked);
        }
    }

    /// lazer: OsuCursor `cursorScale.BindValueChanged` (`cursorScaleContainer.Scale`) and OsuCursorContainer.updateTrailScale
    /// (`CursorTrail.CursorScale`). `scale` is `OsuCursor.CalculateCursorScale`; call it only when it changed.
    pub fn set_scale(&mut self, tree: &mut Tree, scale: f32, user_size: f32) {
        tree.set_scale(self.scale_container, v2(scale, scale));
        self.trail.set_cursor_scale(v2(scale, scale), user_size);
        self.ripples.set_cursor_scale(scale);
    }

    /// `OsuRulesetSetting.ShowCursorRipples` (`showRipples`; off by default).
    pub fn set_show_ripples(&mut self, show: bool) {
        self.ripples.set_show(show);
    }

    /// Turns the trail's drawing off or on (measurements).
    pub fn set_trail_enabled(&mut self, on: bool) {
        self.trail.enabled = on;
    }

    /// `OsuRulesetSetting.ShowCursorTrail`: lazer's `cursorTrail.FadeTo(show ? 1 : 0, 200)` on the trail's `SkinnableDrawable`.
    pub fn set_show_trail(&mut self, tree: &mut Tree, show: bool) {
        let wrapper = tree.node(self.trail_node).parent.expect("the trail's SkinnableDrawable");
        if self.show_trail != show {
            self.show_trail = show;
            if tree.node(wrapper).loaded() {
                let alpha = if show { 1.0 } else { 0.0 };
                tree.apply_op(wrapper, Op::FadeTo { alpha, duration: 200.0, easing: Easing::None });
            } else {
                // `OsuCursorContainer.LoadComplete` applies the bound value with `FadeTo(..., 200)` at the first update.
                self.pending_trail_show = true;
            }
        }
    }

    /// Trail parts drawn in the last built frame (tests).
    pub fn trail_drawn(&self, tree: &Tree) -> usize {
        self.trail.drawn(tree)
    }

    /// `CircularContainer.Update` of the cursor's circles, for the draw tree generation of this pass.
    pub fn update_circulars(&self, tree: &mut Tree) {
        update_circulars(tree, &self.circulars);
        self.ripples.update_circulars(tree);
    }
}

/// The pieces of an `OsuCursor` (or `OsuClickToResumeCursor`) that the containers around it work with.
struct OsuCursorParts {
    cursor: NodeId,
    scale_container: NodeId,
    resume_transition: NodeId,
    expand_target: NodeId,
}

/// `OsuCursor` under `parent`: the `OsuCursor.load` tree (`cursorScaleContainer`, the skinnable cursor). `resume` is `OsuClickToResumeCursor`, whose
/// `CreateCursorContent` wraps the content in `scaleTransitionContainer`. Does not set the size (the caller does, after the trail is made).
fn add_osu_cursor(tree: &mut Tree, parent: NodeId, resume: bool, triangles: bool, legacy: Option<&LegacyFieldSkin>, circulars: &mut Vec<NodeId>) -> OsuCursorParts {
    let legacy_cursor = legacy.filter(|l| l.cursor.cursor.is_some());
    let cursor = tree.add(parent, Kind::Container);
    tree.set_type_name(cursor, "OsuCursor");
    tree.set_origin(cursor, Anchor::CENTRE);
    // OsuCursor.load: InternalChild = CreateCursorContent(): `OsuClickToResumeCursor` wraps it in `scaleTransitionContainer`
    // lazer: OsuResumeOverlay.cs OsuClickToResumeCursor.CreateCursorContent
    let resume_transition = if resume {
        let node = tree.add(cursor, Kind::Container);
        centre(tree, node);
        tree.set_relative_size_axes(node, Axes::BOTH);
        node
    } else {
        cursor
    };
    // OsuCursor.CreateCursorContent: cursorScaleContainer
    let scale_container = tree.add(resume_transition, Kind::Container);
    centre(tree, scale_container);
    tree.set_relative_size_axes(scale_container, Axes::BOTH);
    let skinnable = tree.add(scale_container, Kind::Container);
    tree.set_type_name(skinnable, "SkinnableDrawable");
    centre(tree, skinnable);
    tree.set_relative_size_axes(skinnable, Axes::BOTH);

    // a chain without `cursor` ends at the Triangles skin's `DefaultCursor` (see the trail above)
    let expand_target = if let Some(l) = legacy_cursor {
        match (&l.cursor.cursor, &l.cursor.middle) {
            (Some(cursor_tex), middle) => {
                // LegacyCursor: `Size = new Vector2(50)`, `Anchor = Origin = Centre`; two `NonPlayfieldSprite`s, `Origin = centre ? Centre : TopLeft`
                let root = tree.add(skinnable, Kind::Container);
                tree.set_type_name(root, "LegacyCursor");
                tree.set_size(root, v2(50.0, 50.0));
                centre(tree, root);
                let origin = if l.cursor.centre { Anchor::CENTRE } else { Anchor::TOP_LEFT };
                let mut sprite = |tex: &Texture| {
                    let s = tree.add(root, Kind::Sprite);
                    tree.set_type_name(s, "NonPlayfieldSprite");
                    tree.set_texture(s, Some(tex.clone()));
                    tree.set_anchor(s, Anchor::CENTRE);
                    tree.set_origin(s, origin);
                    s
                };
                let expand_target = sprite(cursor_tex);
                if let Some(m) = middle {
                    sprite(m);
                }
                expand_target
            }
            (None, _) => unreachable!("filtered by legacy_cursor"),
        }
    } else if triangles || legacy.is_some() {
        add_default_cursor(tree, skinnable, circulars)
    } else {
        // ArgonCursor
        let argon = tree.add(skinnable, Kind::Container);
        tree.set_type_name(argon, "ArgonCursor");
        centre(tree, argon);
        tree.set_relative_size_axes(argon, Axes::BOTH);
        let pink = color4_bytes(0xFC, 0x61, 0x8F, 255);
        let expand_target = add_circular_container(tree, argon, circulars);
        centre(tree, expand_target);
        tree.set_relative_size_axes(expand_target, Axes::BOTH);
        tree.set_border_thickness(expand_target, 6.0);
        tree.set_border_colour(expand_target, gradient_vertical(pink, color4_bytes(0xBB, 0x1A, 0x41, 255)));
        let fill = tree.add(expand_target, Kind::Box);
        tree.set_relative_size_axes(fill, Axes::BOTH);
        tree.set_alpha(fill, 0.4);
        tree.set_colour(fill, ColourInfo::from_color4(darken(pink, 0.6)));
        let ring = add_circular_container(tree, expand_target, circulars);
        centre(tree, ring);
        tree.set_relative_size_axes(ring, Axes::BOTH);
        tree.set_border_thickness(ring, 2.0);
        tree.set_border_colour(ring, ColourInfo::from_color4(opacity(Color4::WHITE, 0.8)));
        let ring_box = tree.add(ring, Kind::Box);
        tree.set_relative_size_axes(ring_box, Axes::BOTH);
        tree.set_always_present(ring_box, true);
        tree.set_alpha(ring_box, 0.0);
        let dot = add_circle(tree, argon, circulars);
        centre(tree, dot);
        tree.set_relative_size_axes(dot, Axes::BOTH);
        tree.set_scale(dot, v2(0.2, 0.2));
        tree.set_colour(dot, ColourInfo::from_color4(color4_bytes(255, 255, 255, 255)));
        tree.set_edge_effect(dot, EdgeEffect { kind: EdgeEffectType::Glow, radius: 20.0, roundness: 0.0, offset: Vec2::ZERO, colour: color4_bytes(171, 255, 255, 100), hollow: false });

        expand_target
    };
    OsuCursorParts { cursor, scale_container, resume_transition, expand_target }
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

/// lazer: OsuResumeOverlay.OsuClickToResumeCursor: a bare `OsuCursor` (no trail, ripples or particles), with the content wrapped in
/// `scaleTransitionContainer`.
pub struct ResumeCursor {
    /// the `OsuClickToResumeCursor`
    pub cursor: NodeId,
    /// `scaleTransitionContainer`
    pub resume_transition: NodeId,
    scale_container: NodeId,
    circulars: Vec<NodeId>,
}

impl ResumeCursor {
    pub fn add(tree: &mut Tree, parent: NodeId, triangles: bool, legacy: Option<&LegacyFieldSkin>) -> ResumeCursor {
        let mut circulars = Vec::new();
        let p = add_osu_cursor(tree, parent, true, triangles, legacy, &mut circulars);
        tree.set_type_name(p.cursor, "OsuClickToResumeCursor");
        tree.set_size(p.cursor, v2(SIZE, SIZE));
        ResumeCursor { cursor: p.cursor, resume_transition: p.resume_transition, scale_container: p.scale_container, circulars }
    }

    /// `OsuCursor`'s `cursorScale.BindValueChanged` (`cursorScaleContainer.Scale`)
    pub fn set_scale(&self, tree: &mut Tree, scale: f32) {
        tree.set_scale(self.scale_container, v2(scale, scale));
    }

    pub fn update_circulars(&self, tree: &mut Tree) {
        update_circulars(tree, &self.circulars);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::legacy::skin::CirclePics;
    use crate::legacy::{CursorPics, LegacyFieldConfig, LegacyFieldSkin};
    use osu_ui::ClockId;

    fn trail_texture() -> Texture {
        Texture::from_rgba("cursortrail", "test", vec![255; 40], 10, 1, 1.0).unwrap()
    }

    fn legacy_skin(cursor: Texture, middle: Texture, trail: Texture, rotate: bool) -> LegacyFieldSkin {
        let none = || CirclePics { circle: None, overlay: None };
        LegacyFieldSkin {
            particle_quads: false,
            config: LegacyFieldConfig::default(),
            store: "test".to_string(),
            hit_circle: none(),
            slider_start: none(),
            slider_end: none(),
            approach_circle: None,
            has_hit_circle: false,
            number_font: None,
            lighting: None,
            judgements: Vec::new(),
            slider_point_30: None,
            slider_point_10: None,
            follow_circle: None,
            slider_ball: None,
            reverse_arrow: None,
            slider_score_point: None,
            follow_point: None,
            spinner: None,
            cursor: CursorPics {
                cursor: Some(cursor),
                middle: Some(middle),
                trail: Some(trail),
                particles: None,
                ripple: None,
                disjoint_trail: false,
                rotate,
                centre: true,
                trail_rotate: true,
                trail_centre: true,
            },
        }
    }

    /// lazer: `LegacyCursor.LoadComplete` schedules `ExpandTarget.Spin(10000, Clockwise)` on the first update, on the
    /// play's clock. Building the playfield on a tree whose clock still holds a previous play's time (osu-rs reuses
    /// one tree across retries and replays) or before the clock is moved from 0 to a negative lead-in must not move
    /// the spin's start: it starts at the first update's clock time, as the oracle's `legacy-playfield/repeat.json`
    /// shows for repeat_sliders (lead-in -1968 ms, rotation 74.515 degrees at gameplay 101.866 ms).
    #[test]
    fn legacy_cursor_spin_starts_at_load_complete_not_playfield_construction() {
        let mut tree = Tree::new();
        let root = tree.root();
        tree.set_size(root, v2(512.0, 384.0));
        // A stale clock left by an earlier play on the same tree.
        tree.set_clock_time(ClockId(0), 50_000.0);

        let cursor_tex = Texture::from_rgba("cursor", "test", vec![255; 16], 2, 2, 1.0).unwrap();
        let middle_tex = cursor_tex.clone();
        let trail_tex = trail_texture();
        let skin = legacy_skin(cursor_tex, middle_tex, trail_tex.clone(), true);
        let mut cursor = Cursor::add(&mut tree, root, false, trail_tex, Some(&skin));

        // repeat_sliders' gameplay start is -1968 ms; the first pass runs there.
        tree.set_clock_time(ClockId(0), -1968.0);
        cursor.pre_update(&mut tree, 0.0, -1968.0);
        tree.update();
        assert_eq!(tree.node(cursor.expand_target).rotation, 0.0, "the spin starts at the first update");

        let t = 101.866_065_983_073_63;
        tree.set_clock_time(ClockId(0), t);
        cursor.pre_update(&mut tree, 0.0, t);
        tree.update();
        let want = ((t + 1968.0) / 10_000.0 * 360.0) as f32;
        assert!(
            (tree.node(cursor.expand_target).rotation - want).abs() < 1e-3,
            "rotation {} at {t} ms, lazer has {want}",
            tree.node(cursor.expand_target).rotation
        );
    }

    /// lazer: `OsuCursorContainer.LoadComplete` binds `ShowCursorTrail` with
    /// `showTrail.BindValueChanged(v => cursorTrail.FadeTo(v.NewValue ? 1 : 0, 200), true)`, so a play that starts
    /// with the trail off fades the trail out over 200 ms from the first update rather than hiding it at once.
    #[test]
    fn cursor_trail_turned_off_at_load_fades_from_the_first_update() {
        let mut tree = Tree::new();
        let root = tree.root();
        tree.set_size(root, v2(512.0, 384.0));
        let tex = trail_texture();
        let mut cursor = Cursor::add(&mut tree, root, false, tex, None);
        let wrapper = tree.node(cursor.trail_node).parent.unwrap();
        cursor.set_show_trail(&mut tree, false);
        assert_eq!(tree.node(wrapper).alpha, 1.0, "the fade starts when the container loads, not while it is built");

        cursor.pre_update(&mut tree, 0.0, 0.0);
        tree.update();
        assert_eq!(tree.node(wrapper).alpha, 1.0, "at the load frame the fade is at its start");

        for (t, alpha) in [(100.0, 0.5), (200.0, 0.0)] {
            tree.set_clock_time(ClockId(0), t);
            cursor.pre_update(&mut tree, t, t);
            tree.update();
            assert!((tree.node(wrapper).alpha - alpha).abs() < 1e-5, "alpha {} at {t} ms, lazer has {alpha}", tree.node(wrapper).alpha);
        }
    }
}
