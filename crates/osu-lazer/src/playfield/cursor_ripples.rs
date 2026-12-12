//! `CursorRippleVisualiser`: a ring that grows from a click, one per key press, while `OsuRulesetSetting.ShowCursorRipples` is on.
//!
//! lazer: osu.Game.Rulesets.Osu/UI/Cursor/CursorRippleVisualiser.cs CursorRippleVisualiser, CursorRipple, DefaultCursorRipple
//! (the ring is `RingPiece(3)`, osu.Game.Rulesets.Osu/Skinning/Default/RingPiece.cs).
//!
//! The ripples come from a `DrawablePool` of 20 as in lazer (`osu_ui::Tree::create_pool`), so a steady state of clicks allocates nothing.
//!
//! A file skin's `cursor-ripple` (`OsuLegacySkinTransformer`, `OsuSkinComponents.CursorRipple`) replaces the default ring: one frame is a
//! plain sprite, more are a non-looping `SkinnableTextureAnimation`.
//!
//! shortcut: a multi-frame ripple animation's clock starts when its pool item is created here, where lazer's starts when the item loads;
//! upgrade with an oracle capture of an animated file skin's ripples (`settings_effects.rs` proves the one-frame sprite).

use crate::argon::pieces::{add_ring_piece, update_circulars};
use crate::legacy::animation::TextureAnimation;
use crate::legacy::skin::Frames;
use osu_ui::{v2, Anchor, Axes, BlendingParameters, ClockId, Easing, Kind, NodeId, Op, PoolConfig, PoolId, Tree, Vec2};
use std::cell::RefCell;
use std::rc::Rc;

/// lazer: `new DrawablePool<CursorRipple>(20)`
const POOL_SIZE: usize = 20;
/// lazer: `ScaleTo(1, 700, Easing.Out)` and `FadeOutFromOne(700)`
const DURATION: f64 = 700.0;

/// The ripple and its ring of one pooled `CursorRipple`, for the corner radius `CircularContainer.Update` gives the ring.
type Rings = Rc<RefCell<Vec<(NodeId, NodeId)>>>;

pub struct CursorRipples {
    /// the pool's own node, `DrawablePool`, the first child of the visualiser
    pool_node: NodeId,
    visualiser: NodeId,
    pool: PoolId,
    /// `showRipples`
    show: bool,
    /// `CursorScale`
    scale: Vec2,
    rings: Rings,
    /// the ripples' `SkinnableTextureAnimation`s (a multi-frame file skin's `cursor-ripple`)
    anims: Rc<RefCell<Vec<TextureAnimation>>>,
}

impl CursorRipples {
    /// `new CursorRippleVisualiser()` under `parent` (`OsuCursorContainer`'s fade container): `AddInternal(ripplePool)`.
    /// `ripple`: the file skin's `cursor-ripple` frames (`OsuLegacySkinTransformer`), else the default ring.
    pub fn add(tree: &mut Tree, parent: NodeId, ripple: Option<Frames>) -> CursorRipples {
        let visualiser = tree.add(parent, Kind::Container);
        tree.set_type_name(visualiser, "CursorRippleVisualiser");
        tree.set_relative_size_axes(visualiser, Axes::BOTH);
        let pool_node = tree.add(visualiser, Kind::Container);
        tree.set_type_name(pool_node, "DrawablePool");
        let rings: Rings = Rc::default();
        let made = rings.clone();
        let anims: Rc<RefCell<Vec<TextureAnimation>>> = Rc::default();
        let made_anims = anims.clone();
        let pool = tree.create_pool(PoolConfig {
            initial_size: POOL_SIZE,
            maximum_size: None,
            create: Box::new(move |tree: &mut Tree| create_ripple(tree, &made, ripple.as_ref(), &made_anims)),
            prepare_for_use: Some(Box::new(prepare_for_use)),
            free_after_use: None,
        });
        CursorRipples { pool_node, visualiser, pool, show: false, scale: Vec2::ONE, rings, anims }
    }

    pub fn visualiser(&self) -> NodeId {
        self.visualiser
    }

    /// `showRipples` (`OsuRulesetSetting.ShowCursorRipples`, off by default in lazer).
    pub fn set_show(&mut self, show: bool) {
        self.show = show;
    }

    /// `CursorScale = new Vector2(e.NewValue)`
    pub fn set_cursor_scale(&mut self, scale: f32) {
        self.scale = v2(scale, scale);
    }

    /// `OnPressed`: a ripple at the mouse position (in the visualiser's space), unless the clock is rewinding (a replay here never rewinds).
    pub fn on_pressed(&mut self, tree: &mut Tree, x: f32, y: f32) {
        if !self.show {
            return;
        }
        let scale = self.scale;
        let ripple = tree.pool_get(self.pool, |tree, id| {
            tree.set_position(id, v2(x, y));
            tree.set_scale(id, scale);
        });
        tree.attach(self.visualiser, ripple);
    }

    /// `CircularContainer.Update` of the rings of the ripples that are in the tree; the file-skin animations advance with the clock.
    pub fn update_circulars(&self, tree: &mut Tree) {
        for &(ripple, ring) in self.rings.borrow().iter() {
            if tree.node(ripple).parent.is_some() {
                update_circulars(tree, std::slice::from_ref(&ring));
            }
        }
        if !self.anims.borrow().is_empty() {
            let now = tree.clock_time(ClockId(0));
            for anim in self.anims.borrow_mut().iter_mut() {
                anim.update(tree, now);
            }
        }
    }

    /// The pool's node (tests: the visualiser's first child).
    pub fn pool_node(&self) -> NodeId {
        self.pool_node
    }
}

/// `CursorRipple.load`: `AutoSizeAxes = Both`, `Origin = Centre`, `InternalChild = ripple = new SkinnableDrawable(CursorRipple, _ => new
/// DefaultCursorRipple()) { Blending = Additive }`; `DefaultCursorRipple`: `AutoSizeAxes = Both`, a `RingPiece(3)` of `OBJECT_DIMENSIONS`, alpha 0.1.
/// With a file skin's frames (`OsuLegacySkinTransformer`): one frame is a plain `Sprite`, more are a `SkinnableTextureAnimation`
/// (`GetAnimation(..., looping: false)`, centred in the skinnable like the default).
fn create_ripple(tree: &mut Tree, rings: &Rings, ripple: Option<&Frames>, anims: &Rc<RefCell<Vec<TextureAnimation>>>) -> NodeId {
    let root = tree.new_detached(Kind::Container);
    tree.set_type_name(root, "CursorRipple");
    tree.set_auto_size_axes(root, Axes::BOTH);
    tree.set_origin(root, Anchor::CENTRE);
    let skinnable = tree.add(root, Kind::Container);
    tree.set_type_name(skinnable, "SkinnableDrawable");
    tree.set_relative_size_axes(skinnable, Axes::BOTH);
    tree.set_blending(skinnable, BlendingParameters::ADDITIVE);
    if let Some(frames) = ripple {
        if let [frame] = frames.frames.as_slice() {
            let sprite = tree.add(skinnable, Kind::Sprite);
            tree.set_anchor(sprite, Anchor::CENTRE);
            tree.set_origin(sprite, Anchor::CENTRE);
            tree.set_texture(sprite, Some(frame.clone()));
            tree.set_size(sprite, v2(frame.display_width(), frame.display_height()));
            return root;
        }
        let start = tree.time_of(skinnable);
        let anim = TextureAnimation::add(tree, skinnable, &frames.frames, frames.frame_length_ms, start).once();
        tree.set_anchor(anim.root, Anchor::CENTRE);
        tree.set_origin(anim.root, Anchor::CENTRE);
        anims.borrow_mut().push(anim);
        return root;
    }
    let default = tree.add(skinnable, Kind::Container);
    tree.set_type_name(default, "DefaultCursorRipple");
    tree.set_auto_size_axes(default, Axes::BOTH);
    tree.set_anchor(default, Anchor::CENTRE);
    tree.set_origin(default, Anchor::CENTRE);
    let mut circulars = Vec::new();
    let ring = add_ring_piece(tree, default, 3.0, &mut circulars);
    tree.set_alpha(ring, 0.1);
    rings.borrow_mut().push((root, ring));
    root
}

/// `CursorRipple.PrepareForUse`: `ClearTransforms(true)`, `ripple.ScaleTo(0.1f).ScaleTo(1, 700, Easing.Out)`,
/// `this.FadeOutFromOne(700).Expire(true)`.
fn prepare_for_use(tree: &mut Tree, id: NodeId) {
    tree.clear_transforms_after(id, f64::NEG_INFINITY, true, None);
    let ripple = tree.node(id).children[0];
    let s = tree.apply_op(ripple, Op::ScaleTo { scale: v2(0.1, 0.1), duration: 0.0, easing: Easing::None });
    tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: DURATION, easing: Easing::Out });
    let s = tree.apply_op(id, Op::FadeOutFromOne { duration: DURATION, easing: Easing::None });
    tree.seq_append_op(s, Op::Expire { calculate_lifetime_start: true });
}
