//! `Panel`: the base of the carousel's panels (rounded content with the selection, hover, keyboard and activation layers).
//!
//! lazer: osu.Game/Screens/Select/Panel.cs Panel, Panel.PulsatingBox

use super::theme::OverlayColourProvider;
use super::ui::*;
use crate::hover::{add_hover_sounds, HoverSampleSet, LastHoverPlayback};
use osu_ui::colour::lerp_color4;
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// lazer: Panel.CORNER_RADIUS
pub const CORNER_RADIUS: f32 = 10.0;
/// lazer: Panel.active_x_offset
const ACTIVE_X_OFFSET: f32 = 25.0;
/// lazer: Panel.DURATION
pub const DURATION: f64 = 400.0;

/// What a panel tells the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PanelEvent {
    /// `Panel.OnClick`: `carousel.Activate(item)` for the panel with this id.
    Clicked(u32),
    /// a right mouse down on the panel (`ContextMenuContainer.OnMouseDown` for `Panel : IHasContextMenu`): the panel
    /// id and the pointer position in screen space, where the context menu opens
    ContextMenu(u32, Vec2),
}

pub type PanelEvents = Rc<RefCell<Vec<PanelEvent>>>;

/// What a panel builds itself from.
pub struct PanelEnv<'a> {
    pub provider: OverlayColourProvider,
    pub glyphs: &'a Glyphs,
    pub circulars: &'a Circulars,
    pub events: &'a PanelEvents,
    pub hover_playback: &'a LastHoverPlayback,
}

/// `Panel.PulsatingBox`: the panel's selection layer and its inner box (the beat flash).
pub struct PulsatingBox {
    pub node: NodeId,
    pub inner: NodeId,
    pub depth_layer: i32,
}

impl PulsatingBox {
    /// `PulsatingBox.OnNewBeat`: the box flashes on the beats its depth layer allows (`getFlashInterval`).
    ///
    /// lazer: osu.Game/Screens/Select/Panel.cs Panel.PulsatingBox.OnNewBeat
    pub fn on_new_beat(&self, tree: &mut Tree, beat_index: i32, beat_length: f64, beats_per_bar: i32) {
        if beat_index as i64 % flash_interval(self.depth_layer, beats_per_bar) != 0 {
            return;
        }
        let mut length = beat_length;
        while length < 250.0 {
            length *= 2.0;
        }
        let s = tree.apply_op(self.inner, Op::FadeTo { alpha: 0.8, duration: 40.0, easing: Easing::Out });
        let s = tree.seq_then(s, 0.0);
        tree.seq_append_op(s, Op::FadeTo { alpha: 0.4, duration: length, easing: Easing::Out });
    }
}

/// `PulsatingBox.getFlashInterval`: the interval between flashes of a depth layer, as a number of beats.
pub fn flash_interval(depth_layer: i32, beats_per_bar: i32) -> i64 {
    fn smallest_prime_factor(value: i32) -> i32 {
        let mut i = 2;
        while i <= value / i {
            if value % i == 0 {
                return i;
            }
            i += 1;
        }
        value
    }
    let mut beats_per_flash = 1i64;
    let mut remaining_bar = beats_per_bar;
    for _ in 0..depth_layer {
        let mut factor = smallest_prime_factor(remaining_bar);
        // when running out of prime factors, use 2 for higher multiple of beatsPerBar
        if factor <= 1 {
            factor = 2;
        }
        beats_per_flash *= factor as i64;
        // divide out factor just used, so next iteration takes the next smallest prime factor
        if remaining_bar % factor == 0 {
            remaining_bar /= factor;
        }
    }
    beats_per_flash
}

/// The kinds of panel (`this is PanelBeatmap || this is PanelBeatmapStandalone` decides the offset).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PanelKind {
    Set,
    Beatmap,
    Standalone,
    Group,
}

/// The nodes and state of a `Panel`.
pub struct PanelCore {
    pub root: NodeId,
    pub top_level: NodeId,
    pub background_container: NodeId,
    pub icon_container: NodeId,
    pub padding_container: NodeId,
    pub content: NodeId,
    pub hover_layer: NodeId,
    pub selection_layer: PulsatingBox,
    pub keyboard_layer: NodeId,
    pub activation_flash: NodeId,
    pub kind: PanelKind,
    panel_x_offset: f32,
    pub selected: bool,
    pub expanded: bool,
    pub keyboard_selected: bool,
    accent: Option<Color4>,
    edge_tween: Option<EdgeTween>,
    provider: OverlayColourProvider,
    pub in_use: bool,
    /// the id the screen gave this panel (`PanelEvent::Clicked`)
    pub id: u32,
}

#[derive(Clone, Copy)]
struct EdgeTween {
    start: f64,
    duration: f64,
    from: Color4,
    to: Color4,
}

impl PanelCore {
    /// `Panel.load` (the part of the constructor chain every panel shares); `height` is the subclass' `Height`.
    #[allow(clippy::too_many_arguments)] // mirrors `Panel`'s ctor inputs (type name, height, x offset)
    pub fn new(tree: &mut Tree, input: &mut InputManager, env: &PanelEnv, parent: NodeId, id: u32, type_name: &'static str, kind: PanelKind, height: f32, panel_x_offset: f32) -> PanelCore {
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, type_name);
        tree.set_anchor(root, Anchor::TOP_RIGHT);
        tree.set_origin(root, Anchor::TOP_RIGHT);
        tree.set_relative_size_axes(root, Axes::X);
        tree.set_height(root, height);
        // receives hover and click (`Panel.OnHover`, `OnClick`)
        tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });

        let top_level = tree.add(root, Kind::Container);
        tree.set_masking(top_level, true);
        tree.set_corner_radius(top_level, CORNER_RADIUS);
        tree.set_relative_size_axes(top_level, Axes::BOTH);
        tree.set_x(top_level, CORNER_RADIUS);

        let background_container = fill_container(tree, top_level);
        let icon_container = tree.add(top_level, Kind::Container);
        tree.set_anchor(icon_container, Anchor::CENTRE_LEFT);
        tree.set_origin(icon_container, Anchor::CENTRE_LEFT);
        tree.set_auto_size_axes(icon_container, Axes::BOTH);
        let padding_container = fill_container(tree, top_level);
        let content = fill_container(tree, padding_container);
        tree.set_corner_radius(content, CORNER_RADIUS);
        tree.set_masking(content, true);

        let hover_layer = fill_box(tree, top_level);
        tree.set_alpha(hover_layer, 0.0);
        tree.set_colour(hover_layer, ColourInfo::from_color4(with_alpha(super::theme::osu_blue(), 0.1)));
        tree.set_blending(hover_layer, BlendingParameters::ADDITIVE);

        // selectionLayer = new PulsatingBox { Alpha = 0, RelativeSizeAxes = Both, Width = 0.8f, Blending = Additive, TopRight }
        let sel = named(tree, top_level, "PulsatingBox");
        tree.set_relative_size_axes(sel, Axes::BOTH);
        tree.set_alpha(sel, 0.0);
        tree.set_width(sel, 0.8);
        tree.set_blending(sel, BlendingParameters::ADDITIVE);
        tree.set_anchor(sel, Anchor::TOP_RIGHT);
        tree.set_origin(sel, Anchor::TOP_RIGHT);
        let inner = fill_box(tree, sel);

        let keyboard_layer = fill_box(tree, top_level);
        tree.set_alpha(keyboard_layer, 0.0);
        let h1 = env.provider.highlight1();
        tree.set_colour(keyboard_layer, gradient_h(with_alpha(h1, 0.1), with_alpha(h1, 0.4)));
        tree.set_blending(keyboard_layer, BlendingParameters::ADDITIVE);

        let activation_flash = fill_box(tree, top_level);
        tree.set_colour(activation_flash, ColourInfo::from_color4(white_a(0.4)));
        tree.set_blending(activation_flash, BlendingParameters::ADDITIVE);
        tree.set_alpha(activation_flash, 0.0);

        add_hover_sounds(tree, input, top_level, HoverSampleSet::Default, false, env.hover_playback.clone(), Rc::new(Cell::new(true)));

        // Panel.OnHover / OnHoverLost / OnClick
        {
            let events = env.events.clone();
            input.set_handler(
                root,
                Box::new(move |tree, _ctx, ev| match &ev.kind {
                    EventKind::Hover => {
                        tree.apply_op(hover_layer, Op::FadeIn { duration: 100.0, easing: Easing::OutQuint });
                        true
                    }
                    EventKind::HoverLost => {
                        tree.apply_op(hover_layer, Op::FadeOut { duration: 1000.0, easing: Easing::OutQuint });
                        false
                    }
                    EventKind::MouseDown { button: MouseButton::Right, down_position } => {
                        let at = down_position.unwrap_or_else(|| tree.screen_space_draw_quad(root).tl);
                        events.borrow_mut().push(PanelEvent::ContextMenu(id, at));
                        true
                    }
                    EventKind::Click { .. } => {
                        events.borrow_mut().push(PanelEvent::Clicked(id));
                        true
                    }
                    _ => false,
                }),
            );
        }

        PanelCore {
            root,
            top_level,
            background_container,
            icon_container,
            padding_container,
            content,
            hover_layer,
            selection_layer: PulsatingBox { node: sel, inner, depth_layer: 0 },
            keyboard_layer,
            activation_flash,
            kind,
            panel_x_offset,
            selected: false,
            expanded: false,
            keyboard_selected: false,
            accent: None,
            edge_tween: None,
            provider: env.provider,
            in_use: false,
            id,
        }
    }

    /// shortcut: lazer's pooled panel runs `PrepareForUse` in its first `Update` and its transforms play when it shows; osu-rs prepares a panel
    /// when the carousel assigns an item, also in the bleed zone beyond the scroll's mask where parts of the panel are masked away and would
    /// not update their children: the transforms of every reuse would pile up. Every composite of the panel updates its children as it did
    /// before masking existed; upgrade by preparing a panel in its first update (`Tree::is_updated`). Call once the panel is built.
    pub fn keep_updating(tree: &mut Tree, root: NodeId) {
        if tree.node(root).kind.is_composite() {
            tree.set_always_update_children(root, true);
        }
        let mut i = 0;
        while i < tree.node(root).children.len() {
            let c = tree.node(root).children[i];
            i += 1;
            Self::keep_updating(tree, c);
        }
    }

    /// `Panel.LoadComplete`: the bindables' first callbacks (`Selected` and `KeyboardSelected` run immediately).
    pub fn load_complete(&mut self, tree: &mut Tree, now: f64) {
        self.update_selected_state(tree, now, true);
        self.update_x_offset(tree, true);
        self.on_keyboard_changed(tree, false);
        self.update_x_offset(tree, true);
    }

    /// `Panel.PrepareForUse`
    pub fn prepare_for_use(&mut self, tree: &mut Tree, now: f64, depth_layer: i32) {
        self.selection_layer.depth_layer = -depth_layer;
        self.update_accent_colour(tree, now);
        self.update_x_offset(tree, false);
        self.update_selected_state(tree, now, false);
        tree.apply_op(self.root, Op::FadeIn { duration: DURATION, easing: Easing::OutQuint });
        self.in_use = true;
    }

    /// `Panel.FreeAfterUse` (the panel is `Hide()`n and returns to its pool).
    pub fn free_after_use(&mut self, tree: &mut Tree) {
        tree.set_alpha(self.root, 0.0);
        self.in_use = false;
    }

    /// `Panel.AccentColour = value`
    pub fn set_accent(&mut self, tree: &mut Tree, now: f64, value: Option<Color4>) {
        if value == self.accent {
            return;
        }
        self.accent = value;
        self.update_accent_colour(tree, now);
    }

    pub fn accent(&self) -> Option<Color4> {
        self.accent
    }

    fn update_accent_colour(&mut self, tree: &mut Tree, now: f64) {
        let bg = self.accent.unwrap_or(Color4::WHITE);
        tree.set_colour(self.selection_layer.node, gradient_h(with_alpha(bg, 0.0), with_alpha(bg, 0.5)));
        self.update_selected_state(tree, now, false);
    }

    pub fn set_selected(&mut self, tree: &mut Tree, now: f64, v: bool) {
        if self.selected == v {
            return;
        }
        self.selected = v;
        self.update_selected_state(tree, now, true);
        self.update_x_offset(tree, true);
    }

    pub fn set_expanded(&mut self, tree: &mut Tree, now: f64, v: bool) {
        if self.expanded == v {
            return;
        }
        self.expanded = v;
        self.update_selected_state(tree, now, true);
        self.update_x_offset(tree, true);
    }

    pub fn set_keyboard_selected(&mut self, tree: &mut Tree, v: bool) {
        if self.keyboard_selected == v {
            return;
        }
        self.keyboard_selected = v;
        self.on_keyboard_changed(tree, true);
        self.update_x_offset(tree, true);
    }

    fn on_keyboard_changed(&mut self, tree: &mut Tree, _changed: bool) {
        let k = self.keyboard_layer;
        if self.keyboard_selected {
            let s = tree.apply_op(k, Op::FadeIn { duration: 80.0, easing: Easing::Out });
            let s = tree.seq_then(s, 0.0);
            tree.seq_append_op(s, Op::FadeTo { alpha: 0.5, duration: 2000.0, easing: Easing::OutQuint });
        } else {
            tree.apply_op(k, Op::FadeOut { duration: 1000.0, easing: Easing::OutQuint });
        }
    }

    /// `Panel.updateSelectedState`
    fn update_selected_state(&mut self, tree: &mut Tree, now: f64, animated: bool) {
        let selected_or_expanded = self.expanded || self.selected;
        let edge_colour = self.accent.unwrap_or_else(|| crate::colour::from_hex("4EBFFF"));
        let effect = if selected_or_expanded {
            EdgeEffect { kind: EdgeEffectType::Shadow, radius: 2.0, roundness: 0.0, offset: Vec2::ZERO, colour: Color4::new(0.0, 0.0, 0.0, 0.0), hollow: true }
        } else {
            EdgeEffect { kind: EdgeEffectType::Shadow, radius: 4.0, roundness: 0.0, offset: v2(0.0, 1.0), colour: Color4::new(0.0, 0.0, 0.0, 0.0), hollow: true }
        };
        tree.set_edge_effect(self.top_level, effect);
        let target = if selected_or_expanded { with_alpha(edge_colour, 0.8) } else { black_a(0.2) };
        let duration = if animated { DURATION } else { 0.0 };
        let from = Color4::new(0.0, 0.0, 0.0, 0.0);
        self.edge_tween = Some(EdgeTween { start: now, duration, from, to: target });
        // FadeEdgeEffectTo with no duration applies at once
        self.apply_edge_tween(tree, now);

        let sel = self.selection_layer.node;
        if selected_or_expanded {
            tree.apply_op(sel, Op::FadeIn { duration: 100.0, easing: Easing::OutQuint });
        } else {
            tree.apply_op(sel, Op::FadeOut { duration: 200.0, easing: Easing::OutQuint });
        }
    }

    fn apply_edge_tween(&mut self, tree: &mut Tree, now: f64) {
        let Some(t) = self.edge_tween else { return };
        let mut effect = tree.node(self.top_level).edge_effect;
        if now >= t.start + t.duration {
            effect.colour = t.to;
            self.edge_tween = None;
        } else {
            let end = t.start + t.duration;
            effect.colour = lerp_color4(now, t.from, t.to, t.start, end, |x| Easing::OutQuint.apply(x));
        }
        tree.set_edge_effect(self.top_level, effect);
    }

    /// `Panel.updateXOffset`
    fn update_x_offset(&mut self, tree: &mut Tree, animated: bool) {
        let mut x = self.panel_x_offset + CORNER_RADIUS;
        if !self.expanded && !self.selected {
            if self.kind == PanelKind::Beatmap || self.kind == PanelKind::Standalone {
                x += ACTIVE_X_OFFSET * 2.0;
            } else {
                x += ACTIVE_X_OFFSET * 4.0;
            }
        }
        if !self.keyboard_selected {
            x += ACTIVE_X_OFFSET;
        }
        tree.apply_op(self.top_level, Op::MoveToX { x, duration: if animated { DURATION } else { 0.0 }, easing: Easing::OutQuint });
    }

    /// `Panel.Activated`: `activationFlash.FadeOutFromOne(1000, OutQuint)`
    pub fn activated(&mut self, tree: &mut Tree) {
        tree.apply_op(self.activation_flash, Op::FadeOutFromOne { duration: 1000.0, easing: Easing::OutQuint });
    }

    /// `Panel.Update`: the content's left padding follows the icon's width; the edge effect's colour transform runs.
    pub fn update(&mut self, tree: &mut Tree, now: f64) {
        let w = tree.draw_size(self.icon_container).x;
        let mut p = tree.node(self.padding_container).padding;
        if p.left != w {
            p.left = w;
            tree.set_padding(self.padding_container, p);
        }
        if self.edge_tween.is_some() {
            self.apply_edge_tween(tree, now);
        }
    }

    pub fn provider(&self) -> OverlayColourProvider {
        self.provider
    }

    /// The `Icon` slot: the node a subclass puts its icon into.
    pub fn icon_slot(&self) -> NodeId {
        self.icon_container
    }
}
