//! `Popover` and `PopoverContainer`: a transient view next to the control that opened it. The container places the popover on the side of the
//! target with the most free room; the dismiss layer above the content hides it on a mouse down anywhere outside the popover.
//!
//! lazer: osu.Game/Graphics/UserInterfaceV2/OsuPopover.cs OsuPopover
//! framework: osu.Framework/Graphics/UserInterface/Popover.cs Popover, osu.Framework/Graphics/Cursor/PopoverContainer.cs PopoverContainer
//! framework: osu.Framework/Graphics/Containers/VisibilityContainer.cs, OverlayContainer.cs (the blocking of hover, mouse down and move)
//!
//! shortcut: `Popover.ComputeIsMaskedAway` is not modelled; the popover's own `Width`/`Height` shadowing (`Size` forwarded to the body) is
//! not needed by the one popover ported (its body sizes itself); the pop in and out samples (`UI/overlay-pop-in`, `overlay-pop-out`) are
//! reported by the host as samples when the popover changes state.

use crate::song_select::ui::{fill_box, named};
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// lazer: OsuPopover.fade_duration
const FADE_DURATION: f64 = 250.0;
/// lazer: OsuPopover.scale_duration
const SCALE_DURATION: f64 = 500.0;

/// What a popover asks of its container, through shared flags (the handlers run inside the input update).
#[derive(Default)]
pub struct PopoverSignals {
    /// `Popover.OnKeyDown` Escape: `this.HidePopover()`
    pub hide_requested: Cell<bool>,
    /// `Scheduler.AddDelayed(Hide, 50)` of an option click: the time (ms of the input clock) the popover hides itself (`Popover.Hide`, not
    /// `HidePopover`: the container keeps it as its current popover)
    pub hide_at: Cell<Option<f64>>,
}

/// One built popover: `OsuPopover` with the framework's `Popover` parts.
pub struct Popover {
    pub root: NodeId,
    /// `BoundingBoxContainer`
    pub bounding: NodeId,
    pub arrow: NodeId,
    pub body: NodeId,
    pub background: NodeId,
    /// `Content`: what the owner adds to
    pub content: NodeId,
    pub signals: Rc<PopoverSignals>,
    /// `State.Value == Visible`
    visible: bool,
    /// the `OsuPopover.wasOpened` flag
    was_opened: bool,
}

impl Popover {
    /// `new OsuPopover(withPadding)` under `parent` (a `DismissOnMouseDownContainer`), as `dismissOnMouseDownContainer.Add(popover)` leaves it:
    /// hidden by `StartHidden` (the framework runs `PopOut` and finishes it when the popover loads, before `Show` is called), so alpha 0
    /// and scale 0.7. `type_name` is the C# class of the popover.
    pub fn build(tree: &mut Tree, parent: NodeId, type_name: &'static str, padding: MarginPadding, background: Color4) -> Popover {
        let root = named(tree, parent, type_name);
        let bounding = tree.add(root, Kind::Container);
        tree.set_auto_size_axes(bounding, Axes::BOTH);
        // `CreateArrow()` is `Empty()` in OsuPopover; `BypassAutoSizeAxes = Both`
        let arrow = named(tree, bounding, "EmptyDrawable");
        tree.set_bypass_auto_size_axes(arrow, Axes::BOTH);
        // `Arrow.Colour = Background4`
        tree.set_colour(arrow, ColourInfo::from_color4(background));
        let body = tree.add(bounding, Kind::Container);
        tree.set_auto_size_axes(body, Axes::BOTH);
        // OsuPopover constructor
        tree.set_masking(body, true);
        tree.set_corner_radius(body, 10.0);
        tree.set_margin(body, MarginPadding::all(10.0));
        tree.set_edge_effect(body, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 5.0, roundness: 0.0, offset: v2(0.0, 2.0), colour: Color4::new(0.0, 0.0, 0.0, 0.3), hollow: false });
        let bg = fill_box(tree, body);
        tree.set_colour(bg, ColourInfo::from_color4(background));
        let content = tree.add(body, Kind::Container);
        tree.set_auto_size_axes(content, Axes::BOTH);
        tree.set_padding(content, padding);
        // `ReceivePositionalInputAt => Body.ReceivePositionalInputAt || Arrow.ReceivePositionalInputAt`
        let hit = tree.register_hit_fn(move |tree, _, pos| tree.receive_positional_input_at(body, pos) || tree.receive_positional_input_at(arrow, pos));
        tree.set_hit_test(root, HitTest::Custom(hit));
        tree.set_input(root, InputProps { handle_positional_input: true, handle_non_positional_input: true, requests_focus: true, accepts_focus: true, drag_blocks_click: false, propagate_input: false, ..InputProps::DEFAULT });
        let mut p = Popover { root, bounding, arrow, body, background: bg, content, signals: Rc::new(PopoverSignals::default()), visible: false, was_opened: false };
        // LoadAsyncComplete: `StartHidden` -> `PopOut(); FinishTransforms(true)`, with no sample (`wasOpened` is false)
        p.pop_out(tree);
        tree.finish_transforms(root, None);
        p
    }

    /// The handler of the popover node: `OverlayContainer` blocks hover, mouse down and move over its body, `Popover.OnKeyDown` hides on
    /// Escape, and `FooterButtonOptions.Popover.OnKeyDown` is added by the owner through `on_key`.
    pub fn install_handler(&self, input: &mut InputManager, on_key: impl Fn(&mut Tree, &mut HandlerCtx, Key) -> bool + 'static) {
        let signals = self.signals.clone();
        input.set_handler(
            self.root,
            Box::new(move |tree, ctx, ev| match &ev.kind {
                // OverlayContainer: `OnHover`, `OnMouseDown`, `OnMouseMove` => BlockPositionalInput (true)
                EventKind::Hover | EventKind::MouseDown { .. } | EventKind::MouseMove { .. } => true,
                // OnScroll: `BlockScrollInput && base.ReceivePositionalInputAt(...)` (the popover's own 0x0 rectangle): never
                EventKind::Scroll { .. } => false,
                EventKind::KeyDown { key, .. } => {
                    if on_key(tree, ctx, *key) {
                        return true;
                    }
                    // Popover.OnKeyDown
                    if *key == Key::ESCAPE {
                        signals.hide_requested.set(true);
                        return true;
                    }
                    false
                }
                _ => false,
            }),
        );
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// `Popover.PopoverAnchor` setter: where the popover attaches to the target. `AnchorUpdated` does nothing in `OsuPopover`.
    pub fn set_popover_anchor(&mut self, tree: &mut Tree, value: Anchor) {
        tree.set_origin(self.bounding, value);
        tree.set_anchor(self.bounding, opposite(value));
        tree.set_anchor(self.body, value);
        tree.set_origin(self.body, value);
        tree.set_anchor(self.arrow, value);
        tree.set_rotation(self.arrow, rotation_for(value));
        tree.set_alpha(self.arrow, if value == Anchor::CENTRE { 0.0 } else { 1.0 });
    }

    /// `Show()`: `PopIn` (the state change reaches `UpdateState` when the popover has loaded, in the same frame).
    pub fn show(&mut self, tree: &mut Tree) {
        if self.visible {
            return;
        }
        self.visible = true;
        // VisibilityContainer: `PropagatePositionalInputSubTree` and `PropagateNonPositionalInputSubTree` need `State == Visible`
        let mut p = tree.node(self.root).input;
        p.propagate_input = true;
        tree.set_input(self.root, p);
        self.pop_in(tree);
    }

    /// `Hide()`: `PopOut`.
    pub fn hide(&mut self, tree: &mut Tree) {
        if !self.visible {
            return;
        }
        self.visible = false;
        let mut p = tree.node(self.root).input;
        p.propagate_input = false;
        tree.set_input(self.root, p);
        self.pop_out(tree);
    }

    /// lazer: OsuPopover.PopIn
    fn pop_in(&mut self, tree: &mut Tree) {
        tree.apply_op(self.root, Op::ScaleTo { scale: v2(1.0, 1.0), duration: crate::fast_mode::duration(SCALE_DURATION), easing: Easing::OutElasticHalf });
        tree.apply_op(self.root, Op::FadeIn { duration: crate::fast_mode::duration(FADE_DURATION), easing: Easing::OutQuint });
        self.was_opened = true;
    }

    /// lazer: OsuPopover.PopOut
    fn pop_out(&mut self, tree: &mut Tree) {
        tree.apply_op(self.root, Op::ScaleTo { scale: v2(0.7, 0.7), duration: crate::fast_mode::duration(SCALE_DURATION), easing: Easing::OutQuint });
        tree.apply_op(self.root, Op::FadeOut { duration: crate::fast_mode::duration(FADE_DURATION), easing: Easing::OutQuint });
    }

    /// Whether `PopIn` ran before (the pop out sample plays only then).
    pub fn was_opened(&self) -> bool {
        self.was_opened
    }

    /// `Expire()`: the popover leaves the tree when its transforms are done.
    pub fn expire(&self, tree: &mut Tree) {
        tree.apply_op(self.root, Op::Expire { calculate_lifetime_start: false });
    }
}

/// framework: AnchorExtensions.Opposite
pub fn opposite(a: Anchor) -> Anchor {
    let mut v = a.0;
    if a.has(Anchor::X0) || a.has(Anchor::X2) {
        v ^= Anchor::X0 | Anchor::X2;
    }
    if a.has(Anchor::Y0) || a.has(Anchor::Y2) {
        v ^= Anchor::Y0 | Anchor::Y2;
    }
    Anchor(v)
}

/// framework: AnchorExtensions.PositionOnQuad
pub fn position_on_quad(a: Anchor, q: &Quad) -> Vec2 {
    let centre = v2((q.tl.x + q.br.x) / 2.0, (q.tl.y + q.br.y) / 2.0);
    let mut p = v2(0.0, 0.0);
    if a.has(Anchor::X0) {
        p.x = q.tl.x;
    } else if a.has(Anchor::X1) {
        p.x = centre.x;
    } else if a.has(Anchor::X2) {
        p.x = q.br.x;
    }
    if a.has(Anchor::Y0) {
        p.y = q.tl.y;
    } else if a.has(Anchor::Y1) {
        p.y = centre.y;
    } else if a.has(Anchor::Y2) {
        p.y = q.br.y;
    }
    p
}

/// framework: Popover.getRotationFor
fn rotation_for(a: Anchor) -> f32 {
    match a {
        Anchor::TOP_LEFT => -45.0,
        Anchor::TOP_RIGHT => 45.0,
        Anchor::CENTRE_LEFT => -90.0,
        Anchor::CENTRE_RIGHT => 90.0,
        Anchor::BOTTOM_LEFT => -135.0,
        Anchor::BOTTOM_CENTRE => -180.0,
        Anchor::BOTTOM_RIGHT => 135.0,
        _ => 0.0,
    }
}

/// `Popover.AllowableAnchors` (the default list, in the framework's order)
const ALLOWABLE: [Anchor; 8] =
    [Anchor::TOP_LEFT, Anchor::TOP_CENTRE, Anchor::TOP_RIGHT, Anchor::CENTRE_LEFT, Anchor::CENTRE_RIGHT, Anchor::BOTTOM_LEFT, Anchor::BOTTOM_CENTRE, Anchor::BOTTOM_RIGHT];

struct Current {
    /// `CurrentTarget`
    target: NodeId,
    popover: Popover,
}

/// `PopoverContainer`: `content` (what the popovers are for) and the `DismissOnMouseDownContainer` the popovers are added to.
pub struct PopoverContainer {
    pub root: NodeId,
    content: NodeId,
    dismiss: NodeId,
    current: Option<Current>,
    /// set by the dismiss container's `OnMouseDown`: `this.HidePopover()`
    dismissed: Rc<Cell<bool>>,
    /// popovers that were hidden, waiting for their expiry (their node leaves the tree by itself)
    pub visibility_changes: Rc<RefCell<Vec<bool>>>,
}

impl PopoverContainer {
    /// `new PopoverContainer { RelativeSizeAxes = Both }` under `parent`.
    pub fn build(tree: &mut Tree, input: &mut InputManager, parent: NodeId) -> PopoverContainer {
        let root = named(tree, parent, "PopoverContainer");
        tree.set_relative_size_axes(root, Axes::BOTH);
        tree.set_width(root, 1.0);
        tree.set_height(root, 1.0);
        let content = tree.add(root, Kind::Container);
        tree.set_relative_size_axes(content, Axes::BOTH);
        tree.set_width(content, 1.0);
        tree.set_height(content, 1.0);
        let dismiss = named(tree, root, "DismissOnMouseDownContainer");
        tree.set_relative_size_axes(dismiss, Axes::BOTH);
        tree.set_width(dismiss, 1.0);
        tree.set_height(dismiss, 1.0);
        Self::adopt(tree, input, root, content, dismiss)
    }

    /// A `PopoverContainer` over nodes that are already in the tree: `root`, its `content` and its `DismissOnMouseDownContainer` (a host that
    /// builds the tree around the container before it knows it needs popovers).
    pub fn adopt(tree: &mut Tree, input: &mut InputManager, root: NodeId, content: NodeId, dismiss: NodeId) -> PopoverContainer {
        tree.set_input(dismiss, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        let dismissed = Rc::new(Cell::new(false));
        let d = dismissed.clone();
        input.set_handler(
            dismiss,
            Box::new(move |_, _, ev| {
                // DismissOnMouseDownContainer.OnMouseDown: `this.HidePopover(); return false;`
                if matches!(ev.kind, EventKind::MouseDown { .. }) {
                    d.set(true);
                }
                false
            }),
        );
        PopoverContainer { root, content, dismiss, current: None, dismissed, visibility_changes: Rc::default() }
    }

    /// `Content`: the children of the container (the footer).
    pub fn content(&self) -> NodeId {
        self.content
    }

    /// The `DismissOnMouseDownContainer` the popovers are children of.
    pub fn dismiss_node(&self) -> NodeId {
        self.dismiss
    }

    /// `CurrentTarget`
    pub fn current_target(&self) -> Option<NodeId> {
        self.current.as_ref().map(|c| c.target)
    }

    pub fn current_popover(&self) -> Option<&Popover> {
        self.current.as_ref().map(|c| &c.popover)
    }

    pub fn current_popover_mut(&mut self) -> Option<&mut Popover> {
        self.current.as_mut().map(|c| &mut c.popover)
    }

    /// `PopoverContainer.SetTarget(null)`: `CurrentPopover?.Hide(); CurrentPopover?.Expire()`. Returns whether a popover was open.
    pub fn hide_popover(&mut self, tree: &mut Tree) -> bool {
        match self.current.take() {
            Some(mut c) => {
                c.popover.hide(tree);
                c.popover.expire(tree);
                self.visibility_changes.borrow_mut().push(false);
                true
            }
            None => false,
        }
    }

    /// `SetTarget(target)` with the popover `build` makes (`GetPopover`): the previous popover is hidden and expired first, then the new
    /// one is added to the dismiss container and shown.
    pub fn show_popover(&mut self, tree: &mut Tree, target: NodeId, build: impl FnOnce(&mut Tree, NodeId) -> Popover) {
        self.hide_popover(tree);
        // framework: DismissOnMouseDownContainer acts on `CurrentPopover` at the mouse down; the one made now did not exist then (a click delivers its
        // mouse down in the same frame as the click that opens the popover)
        self.dismissed.set(false);
        let mut popover = build(tree, self.dismiss);
        popover.show(tree);
        self.current = Some(Current { target, popover });
        self.visibility_changes.borrow_mut().push(true);
    }

    /// The dismiss layer's mouse down, the popover's Escape and its delayed `Hide`, applied (call each frame after the input update, `now`
    /// being the input clock). Returns whether a popover was hidden by them.
    pub fn process_requests(&mut self, tree: &mut Tree, now: f64) -> bool {
        let mut hid = false;
        if self.dismissed.take() {
            hid |= self.hide_popover(tree);
        }
        if self.current.as_ref().is_some_and(|c| c.popover.signals.hide_requested.take()) {
            hid |= self.hide_popover(tree);
        }
        if let Some(c) = self.current.as_mut()
            && c.popover.signals.hide_at.get().is_some_and(|t| now >= t)
        {
            c.popover.signals.hide_at.set(None);
            c.popover.hide(tree);
            hid = true;
        }
        hid
    }

    /// framework: PopoverContainer.UpdateAfterChildren: the target left (not present) or is not in the tree: hide; otherwise place the
    /// popover. Call after `Tree::update` (the layout the placement reads), then `Tree::update` again.
    pub fn update_after_children(&mut self, tree: &mut Tree) {
        let Some(cur) = self.current.as_mut() else { return };
        if !tree.is_rooted(cur.target) || !tree.node(cur.target).is_present() {
            self.hide_popover(tree);
            return;
        }
        let root = self.root;
        let draw = tree.draw_size(root);
        let tq = tree.screen_space_draw_quad(cur.target);
        let local = Quad { tl: tree.to_local_space(root, tq.tl), tr: tree.to_local_space(root, tq.tr), bl: tree.to_local_space(root, tq.bl), br: tree.to_local_space(root, tq.br) };
        let mut best = Anchor::CENTRE;
        let mut biggest = 0.0f32;
        let total = (draw.x * draw.y).max(1.0);
        let bounding = tree.draw_size(cur.popover.bounding);
        for a in ALLOWABLE {
            let avail = available_size(draw, &local, a);
            let area = avail.x * avail.y / total;
            if avail.x < bounding.x || avail.y < bounding.y {
                continue;
            }
            // Precision.DefinitelyBigger(area, biggestArea, 0.01f)
            if area - 0.01 > biggest {
                biggest = area;
                best = a;
            }
        }
        cur.popover.set_popover_anchor(tree, opposite(best));
        let on_quad = position_on_quad(best, &local);
        tree.set_position(cur.popover.root, v2(on_quad.x - tree.node(root).padding.left, on_quad.y - tree.node(root).padding.top));
        // keep the body inside the container
        let bq = tree.screen_space_draw_quad(cur.popover.body);
        let (btl, bbr) = (tree.to_local_space(root, bq.tl), tree.to_local_space(root, bq.br));
        let mut adj = v2(0.0, 0.0);
        if btl.x < 0.0 {
            adj.x = -btl.x;
        } else if bbr.x > draw.x {
            adj.x = draw.x - bbr.x;
        }
        if btl.y < 0.0 {
            adj.y = -btl.y;
        } else if bbr.y > draw.y {
            adj.y = draw.y - bbr.y;
        }
        let pos = tree.node(cur.popover.root).position;
        tree.set_position(cur.popover.root, v2(pos.x + adj.x, pos.y + adj.y));
        tree.set_position(cur.popover.arrow, v2(-adj.x, -adj.y));
    }
}

/// framework: PopoverContainer.availableSizeAroundTargetForAnchor
fn available_size(draw: Vec2, target: &Quad, a: Anchor) -> Vec2 {
    let x = if a.has(Anchor::X0) {
        target.tl.x.max(0.0)
    } else if a.has(Anchor::X2) {
        (draw.x - target.br.x).max(0.0)
    } else {
        draw.x
    };
    let y = if a.has(Anchor::Y0) {
        target.tl.y.max(0.0)
    } else if a.has(Anchor::Y2) {
        (draw.y - target.br.y).max(0.0)
    } else {
        draw.y
    };
    v2(x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opposite_flips_both_axes() {
        assert_eq!(opposite(Anchor::TOP_LEFT), Anchor::BOTTOM_RIGHT);
        assert_eq!(opposite(Anchor::TOP_CENTRE), Anchor::BOTTOM_CENTRE);
        assert_eq!(opposite(Anchor::CENTRE_RIGHT), Anchor::CENTRE_LEFT);
        assert_eq!(opposite(Anchor::CENTRE), Anchor::CENTRE);
    }

    #[test]
    fn position_on_quad_picks_edges_and_centre() {
        let q = Quad::from_rect(RectF { x: 10.0, y: 20.0, w: 100.0, h: 40.0 });
        assert_eq!(position_on_quad(Anchor::TOP_LEFT, &q), v2(10.0, 20.0));
        assert_eq!(position_on_quad(Anchor::TOP_CENTRE, &q), v2(60.0, 20.0));
        assert_eq!(position_on_quad(Anchor::BOTTOM_RIGHT, &q), v2(110.0, 60.0));
        assert_eq!(position_on_quad(Anchor::CENTRE_LEFT, &q), v2(10.0, 40.0));
    }

    #[test]
    fn free_space_is_the_side_of_the_target() {
        let draw = v2(1000.0, 800.0);
        let target = Quad::from_rect(RectF { x: 400.0, y: 700.0, w: 100.0, h: 50.0 });
        // above the target: the whole width, 700 high
        assert_eq!(available_size(draw, &target, Anchor::TOP_CENTRE), v2(1000.0, 700.0));
        // left of it: 400 wide, the whole height
        assert_eq!(available_size(draw, &target, Anchor::CENTRE_LEFT), v2(400.0, 800.0));
        // below it: 800 - 750
        assert_eq!(available_size(draw, &target, Anchor::BOTTOM_LEFT), v2(400.0, 50.0));
    }
}
