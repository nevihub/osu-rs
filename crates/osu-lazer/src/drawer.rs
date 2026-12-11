//! The sliding side panel both right-edge overlays share: the notification panel (`notification::panel`) and osu-rs's changelog
//! panel (`changelog`). One shape, sized by the caller: anchored top right, hidden at `x = width`, sliding in over the purple
//! `Background4`, with a masked scroll flow the wheel moves in steps of 80 px.
//!
//! lazer: osu.Game/Overlays/NotificationOverlay.cs (`load`, `PopIn`, `PopOut`: `X = WIDTH; Width = WIDTH; RelativeSizeAxes = Axes.Y`,
//! the `mainContent` edge effect and its fades), osu.Game/Overlays/OverlayContainer.cs (`ToggleVisibility`)
//!
//! shortcut: the panel scrolls by the wheel in steps of `ScrollContainer.ScrollDistance` with no momentum, the scroll bar does not
//! move and cannot be dragged; upgrade to `scroll_drag::DragScroll` when a panel holds more than a screen of entries in daily use
//! (the notification panel's shortcut, kept in one place here).

use crate::song_select::menu::osu_scroll_container;
use crate::song_select::theme::OverlayColourProvider;
use crate::song_select::ui::{col, fill_box, named};
use osu_ui::*;

/// lazer: `NotificationOverlay.TRANSITION_LENGTH`
const TRANSITION_LENGTH: f64 = 600.0;
/// lazer: `WaveContainer.SHADOW_OPACITY`, `APPEAR_DURATION`, `DISAPPEAR_DURATION` (the panel's `mainContent` edge effect)
const SHADOW_OPACITY: f32 = 0.2;
const APPEAR_DURATION: f64 = 800.0;
const DISAPPEAR_DURATION: f64 = 500.0;
/// framework: `ScrollContainer.ScrollDistance`
const SCROLL_DISTANCE: f32 = 80.0;

/// The slide-in panel's shell under `parent`: the root that moves, the masked container (with the edge effect) over the scheme's
/// `Background4`, and the scroll flow the caller's content goes into. Hidden (`x = width`, alpha 0) until [`Drawer::show`].
pub struct Drawer {
    /// The overlay root: anchored top right, `X = width` while hidden.
    pub root: NodeId,
    /// The masked container the slide and fades apply to.
    pub main: NodeId,
    /// The flow scrolling moves (the caller's content is added under this).
    pub scroll_content: NodeId,
    width: f32,
    visible: bool,
    scroll: f32,
}

impl Drawer {
    /// Builds the shell hidden at the right edge of `parent`, over `scheme`'s `Background4` (lazer's `load` shape).
    pub fn new(tree: &mut Tree, parent: NodeId, name: &'static str, width: f32, scheme: OverlayColourProvider) -> Drawer {
        let root = named(tree, parent, name);
        tree.set_anchor(root, Anchor::TOP_RIGHT);
        tree.set_origin(root, Anchor::TOP_RIGHT);
        tree.set_relative_size_axes(root, Axes::Y);
        tree.set_height(root, 1.0);
        tree.set_width(root, width);
        tree.set_position(root, v2(width, 0.0));
        let main = named(tree, root, "Container");
        tree.set_relative_size_axes(main, Axes::BOTH);
        tree.set_width(main, 1.0);
        tree.set_height(main, 1.0);
        tree.set_masking(main, true);
        tree.set_edge_effect(main, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 10.0, roundness: 0.0, offset: v2(0.0, 0.0), colour: Color4::new(0.0, 0.0, 0.0, 0.0), hollow: true });
        tree.set_alpha(main, 0.0);
        let bg = fill_box(tree, main);
        tree.set_colour(bg, col(scheme.background4()));
        let (scroll, scroll_content, bar) = osu_scroll_container(tree, main);
        // the bar does not move (see the module shortcut)
        tree.set_alpha(bar, 0.0);
        tree.set_masking(scroll, true);
        Drawer { root, main, scroll_content, width, visible: false, scroll: 0.0 }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// `OverlayContainer.PopIn`: the panel slides in from the right.
    pub fn show(&mut self, tree: &mut Tree) {
        if self.visible {
            return;
        }
        self.visible = true;
        tree.apply_op(self.root, Op::MoveToX { x: 0.0, duration: TRANSITION_LENGTH, easing: Easing::OutQuint });
        tree.apply_op(self.main, Op::FadeTo { alpha: 1.0, duration: TRANSITION_LENGTH / 2.0, easing: Easing::OutQuint });
        tree.apply_op(self.main, Op::FadeEdgeEffectTo { alpha: SHADOW_OPACITY, duration: APPEAR_DURATION, easing: Easing::Out });
    }

    /// `OverlayContainer.PopOut`: the panel slides out.
    pub fn hide(&mut self, tree: &mut Tree) {
        if !self.visible {
            return;
        }
        self.visible = false;
        tree.apply_op(self.root, Op::MoveToX { x: self.width, duration: TRANSITION_LENGTH, easing: Easing::OutQuint });
        tree.apply_op(self.main, Op::FadeTo { alpha: 0.0, duration: TRANSITION_LENGTH / 2.0, easing: Easing::OutQuint });
        tree.apply_op(self.main, Op::FadeEdgeEffectTo { alpha: 0.0, duration: DISAPPEAR_DURATION, easing: Easing::In });
    }

    /// `OverlayContainer.ToggleVisibility`.
    pub fn toggle(&mut self, tree: &mut Tree) {
        if self.visible {
            self.hide(tree);
        } else {
            self.show(tree);
        }
    }

    /// The wheel over the panel: a step of 80 per notch, clamped to the content.
    pub fn scroll(&mut self, tree: &mut Tree, notches: f32) {
        let content_h = tree.draw_rectangle(self.scroll_content).h;
        let view_h = tree.draw_rectangle(self.main).h;
        let max = (content_h - view_h).max(0.0);
        self.scroll = (self.scroll + SCROLL_DISTANCE * -notches).clamp(0.0, max);
        tree.set_position(self.scroll_content, v2(0.0, -self.scroll));
    }

    /// How far the panel's content is scrolled (pixels from the top).
    pub fn scroll_offset(&self) -> f32 {
        self.scroll
    }

    /// Back to the top (a rebuilt listing starts there).
    pub fn reset_scroll(&mut self, tree: &mut Tree) {
        self.scroll = 0.0;
        tree.set_position(self.scroll_content, v2(0.0, 0.0));
    }

    /// Whether `screen` is over the shown panel.
    pub fn panel_contains(&self, tree: &Tree, screen: Vec2) -> bool {
        self.visible && tree.contains(self.main, screen)
    }
}

/// What a host-side panel driver (the app's shared panel host) needs from a sliding panel: show, hide, toggle, scroll, hit test.
/// Both overlays here are one; their own extras (the notification panel's toast flush and read marking) stay in their `show`/`hide`.
pub trait SlidePanel {
    fn is_visible(&self) -> bool;
    /// `OverlayContainer.ToggleVisibility`.
    fn toggle(&mut self, tree: &mut Tree, time: f64);
    /// `OverlayContainer.PopOut`.
    fn hide(&mut self, tree: &mut Tree, time: f64);
    /// The wheel over the panel, in notches.
    fn scroll(&mut self, tree: &mut Tree, notches: f32);
    /// How far the panel's content is scrolled (pixels from the top).
    fn scroll_offset(&self) -> f32;
    /// Whether `screen` is over the shown panel.
    fn panel_contains(&self, tree: &Tree, screen: Vec2) -> bool;
}
