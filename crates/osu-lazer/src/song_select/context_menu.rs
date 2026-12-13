//! `OsuContextMenu` with its items: opens at the pointer, shows `DrawableOsuMenuItem` rows, reports the row that was chosen.
//! An item with `Items` (the panel menu's "Collections") opens a sub menu after a 100 ms hover (or at once on click):
//! `Menu.openSubmenuFor` builds the sub menu once and refills it per triggering item; a stateful (ternary) item in the
//! sub menu shows its checkbox icon and stays open when clicked (`DrawableStatefulMenuItem.CloseMenuOnClick == false`).
//!
//! lazer: osu.Game/Graphics/UserInterface/OsuContextMenu.cs, OsuMenu.cs, DrawableOsuMenuItem.cs, DrawableStatefulMenuItem.cs,
//! MenuItemType.cs; osu-framework Graphics/UserInterface/Menu.cs (`menuItemHovered`, `openSubmenuFor`)
//!
//! PROVEN against the oracle (`tests/it/song_select_menu_open.rs`): the item structure (background box, `TextContainer` with the normal and
//! the bold text, the hidden hotkey display), the width from the widest text, the open animation (fade 280 ms and height 300 ms, OutQuint)
//! and the hover look. And against `tests/it/song_select_panel_menu.rs`: the set panel's menu (Expand, spacer, Collections with its
//! sub menu of ternary collection items, Delete) and the sub menu's opening. Not compared: the closing animation, a menu taller than
//! `MaxHeight` (its scroll bar is not driven), a sub menu of a sub menu.

use super::menu::{MenuParts, context_menu_shape};
use crate::hover::{HoverSampleSet, add_hover_sounds};
use super::ui::{fill_box, font, hex_colour, named, sprite_icon, text};
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// lazer: MenuItemType
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuItemType {
    Standard,
    Highlighted,
    Destructive,
}

/// lazer: TernaryState (framework)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TernaryState {
    False,
    True,
    Indeterminate,
}

/// One entry of a context menu (`OsuMenuItem` or `OsuMenuItemSpacer`).
#[derive(Clone, Debug, PartialEq)]
pub struct MenuEntry {
    pub label: String,
    pub kind: MenuItemType,
    /// `Action.Disabled` is false: a disabled item is drawn at alpha 0.2 and cannot be chosen
    pub enabled: bool,
    /// `OsuMenuItemSpacer`
    pub spacer: bool,
    /// `MenuItem.Items`: shown in the sub menu this entry opens (a chevron marks the row)
    pub children: Vec<MenuEntry>,
    /// `TernaryStateMenuItem`: the entry is drawn as a `DrawableStatefulMenuItem` with this state; `icon` is its
    /// state glyph (`GetIconForState`: check / dot circle / none), `None` while the state is `False`
    pub ternary: Option<TernaryState>,
    pub icon: Option<Texture>,
}

impl MenuEntry {
    pub fn new(label: &str, kind: MenuItemType, enabled: bool) -> MenuEntry {
        MenuEntry { label: label.to_string(), kind, enabled, spacer: false, children: Vec::new(), ternary: None, icon: None }
    }

    pub fn spacer() -> MenuEntry {
        // lazer: OsuMenuItemSpacer: base(" ")
        MenuEntry { label: " ".to_string(), kind: MenuItemType::Standard, enabled: true, spacer: true, children: Vec::new(), ternary: None, icon: None }
    }

    /// An item with a sub menu (`new OsuMenuItem(...) { Items = ... }`).
    pub fn with_children(label: &str, kind: MenuItemType, children: Vec<MenuEntry>) -> MenuEntry {
        MenuEntry { label: label.to_string(), kind, enabled: true, spacer: false, children, ternary: None, icon: None }
    }

    /// A ternary toggle item (`TernaryStateToggleMenuItem`).
    pub fn ternary(label: &str, state: TernaryState, icon: Option<Texture>) -> MenuEntry {
        MenuEntry { label: label.to_string(), kind: MenuItemType::Standard, enabled: true, spacer: false, children: Vec::new(), ternary: Some(state), icon }
    }
}

/// lazer: DrawableOsuMenuItem `MARGIN_VERTICAL` (the text container's vertical padding), `MARGIN_HORIZONTAL`, `TEXT_SIZE`, `TRANSITION_LENGTH`
const MARGIN_VERTICAL: f32 = 4.0;
const MARGIN_HORIZONTAL: f32 = 10.0;
const TEXT_SIZE: f32 = 17.0;
const TRANSITION_LENGTH: f64 = 80.0;
/// the height of an item: the 17 point text line plus the two vertical paddings of the text container
const ROW_HEIGHT: f32 = TEXT_SIZE + 2.0 * MARGIN_VERTICAL;
/// `DrawableSpacer.Scale = (1, 0.6)`
const SPACER_SCALE: f32 = 0.6;
/// lazer: OsuContextMenu `ItemsContainer.Padding = Vertical 4`
const VERTICAL_PADDING: f32 = 4.0;
/// lazer: OsuContextMenu `MaxHeight`
const MAX_HEIGHT: f32 = 250.0;
/// lazer: OsuMenu `FADE_DURATION` and `DELAY_BEFORE_FADE_OUT`, `UpdateSize`'s 300 ms resize
const FADE_DURATION: f64 = 280.0;
const DELAY_BEFORE_FADE_OUT: f64 = 50.0;
const RESIZE_DURATION: f64 = 300.0;

#[derive(Default)]
struct State {
    open: Cell<bool>,
    chosen: Cell<Option<usize>>,
    /// a sub menu entry that was clicked (its index in the sub menu); the menu stays open
    chosen_sub: Cell<Option<usize>>,
    entries: RefCell<Vec<MenuEntry>>,
    /// the sub menu's entries (the triggering item's `Items`)
    sub_entries: RefCell<Vec<MenuEntry>>,
    /// the row under the pointer and the time it was hovered (`DrawableMenuItem.Hovered` -> `Menu.menuItemHovered`), for the sub menu's delay
    hovered: Cell<Option<(usize, f64)>>,
    hovered_sub: Cell<Option<(usize, f64)>>,
    /// the main row whose sub menu is open (`submenu.triggeringItem`)
    sub_for: Cell<Option<usize>>,
    /// a click on a row with items: open its sub menu at once (`Menu.menuItemClicked`)
    open_sub_now: Cell<Option<usize>>,
    /// the built sub menu (`Menu.submenu`, created by the first `openSubmenuFor`)
    sub: RefCell<Option<MenuParts>>,
}

/// lazer: Menu.HoverOpenDelay
const HOVER_OPEN_DELAY: f64 = 100.0;

pub struct ContextMenu {
    parts: MenuParts,
    state: Rc<State>,
    rows: Vec<NodeId>,
    /// each item's `Foreground` container (its width is the item's `ContentDrawWidth`)
    foregrounds: Vec<NodeId>,
    sub_rows: Vec<NodeId>,
    sub_foregrounds: Vec<NodeId>,
    /// each sub item's state icon (`ToggleTextContainer.stateIcon`), for `set_sub_state`
    sub_icons: Vec<Option<NodeId>>,
    shown: Cell<Option<bool>>,
    sub_shown: Cell<Option<bool>>,
    /// the height the items need (`itemsFlow.Height` of lazer's menu), capped at `MaxHeight`
    target_height: Cell<f32>,
    sub_target_height: Cell<f32>,
    /// the chevron glyph for rows with items (`DrawableOsuMenuItem.load`); set by the owner (`set_chevron`)
    chevron: RefCell<Option<Texture>>,
    playback: crate::hover::LastHoverPlayback,
}

impl ContextMenu {
    /// Takes over a menu built by `menu::context_menu` (hidden, no items).
    pub fn new(tree: &mut Tree, input: &mut InputManager, parts: MenuParts) -> ContextMenu {
        let state = Rc::new(State::default());
        tree.set_input(parts.menu, InputProps { handle_positional_input: true, accepts_focus: true, ..InputProps::DEFAULT });
        let st = state.clone();
        input.set_handler(
            parts.menu,
            Box::new(move |_tree, _ctx, ev| {
                if matches!(ev.kind, EventKind::FocusLost { .. }) {
                    st.open.set(false);
                }
                // shortcut: the menu blocks the hover of what lies under it (the oracle's panel under an open menu is not hovered, no tooltip),
                // when `Menu.OnHover` is read
                matches!(ev.kind, EventKind::Hover)
            }),
        );
        ContextMenu { parts, state, rows: Vec::new(), foregrounds: Vec::new(), sub_rows: Vec::new(), sub_foregrounds: Vec::new(), sub_icons: Vec::new(), shown: Cell::new(None), sub_shown: Cell::new(None), target_height: Cell::new(0.0), sub_target_height: Cell::new(0.0), chevron: RefCell::new(None), playback: Default::default() }
    }

    /// The glyph rows with items draw at their right edge (`FontAwesome.Solid.ChevronRight`).
    pub fn set_chevron(&self, chevron: Option<Texture>) {
        *self.chevron.borrow_mut() = chevron;
    }

    /// Opens the menu with `entries` at `at` (screen space).
    // shortcut: the hover and click samples of the items use a playback state of their own (not the screen's), and the open and close
    // samples of `OsuMenuSamples` are not played; a menu taller than `MaxHeight` is cut off, its scroll bar is not driven; items of a
    // sub menu have no sub menus of their own.
    pub fn show(&mut self, tree: &mut Tree, input: &mut InputManager, at: Vec2, entries: &[MenuEntry]) {
        for r in self.rows.drain(..) {
            tree.remove(r);
        }
        self.foregrounds.clear();
        // a fresh menu has no sub menu yet (the old one closed with the menu and is rebuilt on the next hover, as laz's `submenu` after `Items` is set again)
        if let Some(sub) = self.state.sub.borrow_mut().take() {
            tree.remove(sub.menu);
        }
        self.sub_rows.clear();
        self.sub_foregrounds.clear();
        self.sub_icons.clear();
        self.state.sub_for.set(None);
        self.state.open_sub_now.set(None);
        self.state.hovered.set(None);
        self.state.hovered_sub.set(None);
        self.sub_shown.set(None);
        if entries.is_empty() {
            self.state.open.set(false);
            return;
        }
        *self.state.entries.borrow_mut() = entries.to_vec();
        let chevron = self.chevron.borrow().clone();
        let built = build_rows(tree, input, self.parts.items, entries, &self.playback, &self.state, false, chevron.as_ref());
        self.rows = built.rows;
        self.foregrounds = built.foregrounds;
        self.sub_icons.clear();
        let (total, content_height) = menu_heights(entries);
        for n in [self.parts.items, self.parts.scroll_content] {
            tree.set_auto_size_axes(n, Axes::NONE);
            tree.set_height(n, content_height);
        }
        // the scroll bar of a menu whose content fits covers the menu's height (`ScrollContainer` sizes it by displayable / available content)
        tree.set_size(self.parts.scrollbar, v2(10.0, 1.0));
        let was_closed = !self.state.open.get();
        if was_closed {
            // the menu is closed (height 0) until `UpdateSize` resizes it
            tree.set_height(self.parts.menu, 0.0);
        }
        // the menu sits in the context menu container: its position is the pointer in the container's space
        let parent = tree.node(self.parts.menu).parent;
        let local = parent.map_or(at, |p| tree.to_local_space(p, at));
        tree.set_position(self.parts.menu, local);
        self.state.chosen.set(None);
        self.state.chosen_sub.set(None);
        self.state.open.set(true);
        self.shown.set(None);
        self.target_height.set(total);
        let menu = self.parts.menu;
        input.change_focus(tree, Some(menu));
        self.update(tree);
    }

    /// `Menu.openSubmenuFor(item)`: builds the sub menu once, fills it with the item's `Items` and opens it at the item's top-right.
    fn open_submenu(&mut self, tree: &mut Tree, input: &mut InputManager, index: usize) {
        let entries = self.state.entries.borrow().get(index).map(|e| e.children.clone()).unwrap_or_default();
        if entries.is_empty() {
            self.close_submenu(tree);
            return;
        }
        if self.state.sub.borrow().is_none() {
            // a fresh sub menu has never been hidden: its alpha is 1, so its opening fade is a no-op in lazer
            // (only the height animates); `hidden: false` keeps the shape's alpha at 1
            let sub = context_menu_shape(tree, self.parts.submenu_container, false);
            *self.state.sub.borrow_mut() = Some(sub);
        }
        let parts = (*self.state.sub.borrow()).expect("the sub menu");
        for r in self.sub_rows.drain(..) {
            tree.remove(r);
        }
        self.sub_foregrounds.clear();
        *self.state.sub_entries.borrow_mut() = entries.clone();
        let built = build_rows(tree, input, parts.items, &entries, &self.playback, &self.state, true, None);
        self.sub_rows = built.rows;
        self.sub_foregrounds = built.foregrounds;
        self.sub_icons = built.icons;
        let (total, content_height) = menu_heights(&entries);
        for n in [parts.items, parts.scroll_content] {
            tree.set_auto_size_axes(n, Axes::NONE);
            tree.set_height(n, content_height);
        }
        tree.set_size(parts.scrollbar, v2(10.0, 1.0));
        // a sub menu that is already open keeps its height and resizes to the new items (`Menu.UpdateSize`);
        // a closed one starts at height 0 until `UpdateSize` resizes it
        let was_open = self.sub_shown.get() == Some(true);
        if !was_open {
            tree.set_height(parts.menu, 0.0);
        }
        tree.set_position(parts.menu, Vec2::ZERO);
        // `Menu.Update`'s position layout: the (auto-sized) sub menu container is put at the triggering item's
        // right edge, top-aligned with it (the left/bottom flips at the window's edges are not ported)
        if let Some(&row) = self.rows.get(index) {
            let q = tree.screen_space_draw_quad(row);
            let corner = v2(q.tr.x, q.tl.y);
            let local = tree.to_local_space(self.parts.menu, corner);
            tree.set_position(self.parts.submenu_container, local);
            tree.set_origin(self.parts.submenu_container, Anchor::TOP_LEFT);
        }
        self.state.sub_for.set(Some(index));
        if !was_open {
            self.sub_shown.set(None);
        }
        self.sub_target_height.set(total);
        if was_open {
            tree.apply_op(parts.menu, Op::ResizeHeightTo { height: total, duration: RESIZE_DURATION, easing: Easing::OutQuint });
        }
        self.apply_sub_width(tree, parts);
    }

    /// `Menu.Close` on the sub menu: the fade and delayed height of `OsuMenu.AnimateClose` / `UpdateSize`.
    fn close_submenu(&mut self, tree: &mut Tree) {
        self.close_submenu_inner(tree);
    }

    /// The sub menu's width follows its widest item at once (`Menu.UpdateAfterChildren` + `UpdateSize`).
    fn apply_sub_width(&self, tree: &mut Tree, parts: MenuParts) {
        let width = self.sub_foregrounds.iter().map(|&f| tree.draw_size(f).x).fold(0.0f32, f32::max);
        let current = tree.draw_size(parts.menu).x;
        if width > 0.0 && (width - current).abs() > f32::EPSILON {
            tree.set_width(parts.menu, width);
        }
    }

    /// Applies the open state of the menu: `OsuMenu.AnimateOpen` / `AnimateClose` and `UpdateSize` (the width follows the items' content
    /// width at once, the height resizes over 300 ms). The sub menu opens for the hovered item after `HoverOpenDelay` (`Menu.menuItemHovered`).
    pub fn update(&self, tree: &mut Tree) {
        let open = self.state.open.get();
        // a click on an item with items opens its sub menu at once (`Menu.menuItemClicked`); a hover opens it after the delay.
        // `update` cannot build rows (no input manager): the deferred open is requested by the row handler and filled here only when the
        // rows were already built by `open_submenu_now` from the handler... see `request_submenu`.
        if open
            && let Some((index, at)) = self.state.hovered.get()
            && tree.time_of(self.parts.menu) - at >= HOVER_OPEN_DELAY
            && self.state.sub_for.get() != Some(index)
        {
            // filled by `update_hover` (the owner calls it with the input manager); here only the close of a stale sub menu
            let has_children = self.state.entries.borrow().get(index).is_some_and(|e| !e.children.is_empty());
            if !has_children && self.state.sub_for.get().is_some() {
                // `openSubmenuFor` on an item without items closes the sub menu
                self.close_submenu_inner(tree);
            }
        }
        if open {
            // Menu.UpdateAfterChildren: the widest `ContentDrawWidth`
            let width = self.foregrounds.iter().map(|&f| tree.draw_size(f).x).fold(0.0f32, f32::max);
            let current = tree.draw_size(self.parts.menu).x;
            if (width - current).abs() > f32::EPSILON {
                tree.set_width(self.parts.menu, width);
            }
            if let Some(parts) = *self.state.sub.borrow()
                && self.state.sub_for.get().is_some()
            {
                self.apply_sub_width(tree, parts);
                if self.sub_shown.get() != Some(true) {
                    self.sub_shown.set(Some(true));
                    let menu = parts.menu;
                    let mut props = tree.node(menu).input;
                    props.propagate_input = true;
                    tree.set_input(menu, props);
                    tree.apply_op(menu, Op::FadeIn { duration: FADE_DURATION, easing: Easing::OutQuint });
                    tree.apply_op(menu, Op::ResizeHeightTo { height: self.sub_target_height.get(), duration: RESIZE_DURATION, easing: Easing::OutQuint });
                }
            }
        }
        if self.shown.get() != Some(open) {
            self.shown.set(Some(open));
            let menu = self.parts.menu;
            // shortcut: a closed menu leaves the input queues at once (a `VisibilityContainer`'s `PropagatePositionalInputSubTree`: the oracle's
            // hovered item loses its hover within 100 ms of the click), when the source of that is read
            let mut props = tree.node(menu).input;
            props.propagate_input = open;
            tree.set_input(menu, props);
            if open {
                tree.apply_op(menu, Op::FadeIn { duration: FADE_DURATION, easing: Easing::OutQuint });
                tree.apply_op(menu, Op::ResizeHeightTo { height: self.target_height.get(), duration: RESIZE_DURATION, easing: Easing::OutQuint });
            } else {
                // closing the parent closes its sub menu too (`Menu.Close`)
                self.close_submenu_inner(tree);
                tree.add_delay(menu, DELAY_BEFORE_FADE_OUT, false);
                tree.apply_op(menu, Op::FadeOut { duration: FADE_DURATION, easing: Easing::OutQuint });
                tree.add_delay(menu, -DELAY_BEFORE_FADE_OUT, false);
                // "Delay until the fade out finishes from AnimateClose."
                tree.add_delay(menu, DELAY_BEFORE_FADE_OUT + FADE_DURATION, false);
                tree.apply_op(menu, Op::ResizeHeightTo { height: 0.0, duration: 0.0, easing: Easing::None });
                tree.add_delay(menu, -(DELAY_BEFORE_FADE_OUT + FADE_DURATION), false);
            }
        }
    }

    /// The hover-driven sub menu opening (needs the input manager to build its rows): called by the owner each frame after `update`.
    /// lazer: `Menu.menuItemHovered` schedules `openSubmenuFor` after `HoverOpenDelay` while the item stays hovered.
    pub fn update_hover(&mut self, tree: &mut Tree, input: &mut InputManager) {
        if !self.state.open.get() {
            return;
        }
        if let Some(index) = self.state.open_sub_now.take() {
            self.open_submenu(tree, input, index);
            self.update(tree);
            return;
        }
        let Some((index, at)) = self.state.hovered.get() else { return };
        if tree.time_of(self.parts.menu) - at < HOVER_OPEN_DELAY {
            return;
        }
        if self.state.sub_for.get() == Some(index) {
            return;
        }
        let has_children = self.state.entries.borrow().get(index).is_some_and(|e| !e.children.is_empty());
        if has_children {
            self.open_submenu(tree, input, index);
        } else {
            self.close_submenu(tree);
        }
        self.update(tree);
    }

    /// Updates a sub menu entry's ternary state and icon (`TernaryStateMenuItem`'s bound state after a toggle click).
    pub fn set_sub_state(&self, tree: &mut Tree, index: usize, state: TernaryState, icon: Option<Texture>) {
        if let Some(e) = self.state.sub_entries.borrow_mut().get_mut(index) {
            e.ternary = Some(state);
            e.icon = icon.clone();
        }
        if let Some(&icon_node) = self.sub_icons.get(index).and_then(|i| i.as_ref()) {
            tree.set_texture(icon_node, icon.clone());
            tree.set_alpha(icon_node, if icon.is_some() { 1.0 } else { 0.0 });
        }
    }

    /// Closes the menu (its items stay): `Menu.Close`.
    pub fn close(&self, tree: &mut Tree) {
        self.state.open.set(false);
        self.state.chosen.set(None);
        self.update(tree);
    }

    pub fn is_open(&self) -> bool {
        self.state.open.get()
    }

    /// The entry the user chose since the last call.
    pub fn take_chosen(&self) -> Option<usize> {
        self.state.chosen.take()
    }

    /// The sub menu entry that was clicked since the last call (the menu stays open).
    pub fn take_chosen_sub(&self) -> Option<usize> {
        self.state.chosen_sub.take()
    }

    /// The sub menu's current entries (for the owner's toggle bookkeeping).
    pub fn sub_entries(&self) -> Vec<MenuEntry> {
        self.state.sub_entries.borrow().clone()
    }

    /// The menu's current entries (for the owner's chosen-row bookkeeping).
    pub fn current_entries(&self) -> Vec<MenuEntry> {
        self.state.entries.borrow().clone()
    }
}

/// `(capped height, content height)` of a menu's items. A spacer's text is a single space (no line height), so its
/// row is only the text container's vertical padding, scaled by `DrawableSpacer.Scale` - the height lazer's flow
/// lays it out at (4.8 units in the panel menu capture).
fn menu_heights(entries: &[MenuEntry]) -> (f32, f32) {
    let y: f32 = entries.iter().map(|e| if e.spacer { 2.0 * MARGIN_VERTICAL * SPACER_SCALE } else { ROW_HEIGHT }).sum();
    ((y + VERTICAL_PADDING * 2.0).min(MAX_HEIGHT), y + VERTICAL_PADDING * 2.0)
}

/// lazer: OsuMenu.cs OsuMenu.CreateDrawableMenuItem. Stateful entries keep their menu open.
/// Also used by the standalone menu in CollectionPopover (no context menu or submenu of its own).
pub(crate) struct ToggleRows {
    state: Rc<State>,
    built: BuiltRows,
}

impl ToggleRows {
    pub fn new(tree: &mut Tree, input: &mut InputManager, items: NodeId, entries: Vec<MenuEntry>, playback: &crate::hover::LastHoverPlayback) -> Self {
        let state = Rc::new(State::default());
        let built = build_rows(tree, input, items, &entries, playback, &state, true, None);
        *state.sub_entries.borrow_mut() = entries;
        Self { state, built }
    }

    pub fn width(&self, tree: &Tree) -> f32 {
        self.built.foregrounds.iter().map(|&f| tree.draw_size(f).x).fold(0.0, f32::max)
    }

    pub fn take_chosen(&self) -> Option<usize> {
        self.state.chosen_sub.take()
    }

    pub fn set_check(&self, tree: &mut Tree, i: usize, icon: Option<Texture>) {
        if let Some(node) = self.built.icons[i] {
            tree.set_alpha(node, if icon.is_some() { 1.0 } else { 0.0 });
            tree.set_texture(node, icon);
        }
    }
}

struct BuiltRows {
    rows: Vec<NodeId>,
    foregrounds: Vec<NodeId>,
    icons: Vec<Option<NodeId>>,
}

/// The item rows of one menu (`DrawableOsuMenuItem` / `DrawableStatefulMenuItem` / `DrawableSpacer`), with their hover/click handlers.
#[allow(clippy::too_many_arguments)]
fn build_rows(tree: &mut Tree, input: &mut InputManager, items_parent: NodeId, entries: &[MenuEntry], playback: &crate::hover::LastHoverPlayback, state: &Rc<State>, sub: bool, chevron: Option<&Texture>) -> BuiltRows {
    let hover_colour = ColourInfo::from_color4(hex_colour("172023"));
    let mut rows = Vec::new();
    let mut foregrounds = Vec::new();
    let mut icons = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        let stateful = e.ternary.is_some();
        // lazer: DrawableOsuMenuItem (`DrawableSpacer` for a spacer: scaled to 0.6 high, a line over the text container;
        // `DrawableStatefulMenuItem` for a `StatefulMenuItem`)
        let row = named(tree, items_parent, if e.spacer { "DrawableSpacer" } else if stateful { "DrawableStatefulMenuItem" } else { "DrawableOsuMenuItem" });
        tree.set_relative_size_axes(row, Axes::X);
        tree.set_width(row, 1.0);
        tree.set_auto_size_axes(row, Axes::Y);
        // Background (`CreateBackground`): a Box, `BackgroundColour = Color4.Transparent` (osuTK's is transparent white)
        let hover = fill_box(tree, row);
        tree.set_colour(hover, ColourInfo::from_color4(Color4::new(1.0, 1.0, 1.0, 0.0)));
        // Foreground: AutoSizeAxes Both, holds the TextContainer
        let foreground = tree.add(row, Kind::Container);
        tree.set_auto_size_axes(foreground, Axes::BOTH);
        let text_container = named(tree, foreground, if stateful { "ToggleTextContainer" } else { "TextContainer" });
        tree.set_auto_size_axes(text_container, Axes::BOTH);
        if !e.children.is_empty() {
            // DrawableOsuMenuItem.UpdateAfterChildren: the text's right padding leaves room for the chevron (the empty hotkey display measures 0)
            tree.set_padding(text_container, MarginPadding { right: 15.0, ..MarginPadding::default() });
        }
        let flow = tree.add(text_container, Kind::FillFlow);
        tree.set_type_name(flow, "FillFlowContainer");
        tree.set_anchor(flow, Anchor::CENTRE_LEFT);
        tree.set_origin(flow, Anchor::CENTRE_LEFT);
        tree.set_auto_size_axes(flow, Axes::BOTH);
        tree.set_direction(flow, FillDirection::Horizontal);
        tree.set_spacing(flow, v2(10.0, 10.0));
        tree.set_padding(flow, MarginPadding { left: MARGIN_HORIZONTAL, right: MARGIN_HORIZONTAL, top: MARGIN_VERTICAL, bottom: MARGIN_VERTICAL });
        // CheckboxContainer: RelativeSizeAxes Y, Width 10; shown on every item when the menu holds a stateful
        // item (`OsuMenu.Update` sets `ShowCheckbox` on every item of such a menu: the Collections sub menu's
        // plain "Manage..." row shows its (empty) checkbox too, beside the ternary collection rows)
        let checkbox = named(tree, flow, "Container");
        tree.set_relative_size_axes(checkbox, Axes::Y);
        tree.set_width(checkbox, MARGIN_HORIZONTAL);
        tree.set_alpha(checkbox, if entries.iter().any(|e| e.ternary.is_some()) { 1.0 } else { 0.0 });
        let mut icon_node = None;
        if stateful {
            // ToggleTextContainer: the state icon centred in the checkbox container, hidden while the state has no icon
            let icon = sprite_icon(tree, checkbox, e.icon.clone(), 10.0);
            tree.set_anchor(icon, Anchor::CENTRE);
            tree.set_origin(icon, Anchor::CENTRE);
            tree.set_alpha(icon, if e.icon.is_some() { 1.0 } else { 0.0 });
            tree.set_always_present(icon, true);
            icon_node = Some(icon);
        }
        let texts = named(tree, flow, "Container");
        tree.set_anchor(texts, Anchor::CENTRE_LEFT);
        tree.set_origin(texts, Anchor::CENTRE_LEFT);
        tree.set_auto_size_axes(texts, Axes::BOTH);
        let normal = text(tree, texts, &e.label, font(Typeface::Torus, TEXT_SIZE, FontWeight::Regular));
        tree.set_anchor(normal, Anchor::CENTRE_LEFT);
        tree.set_origin(normal, Anchor::CENTRE_LEFT);
        tree.set_always_present(normal, true);
        let bold = text(tree, texts, &e.label, font(Typeface::Torus, TEXT_SIZE, FontWeight::Bold));
        tree.set_anchor(bold, Anchor::CENTRE_LEFT);
        tree.set_origin(bold, Anchor::CENTRE_LEFT);
        tree.set_always_present(bold, true);
        tree.set_alpha(bold, 0.0);
        let colour = match e.kind {
            MenuItemType::Standard => Color4::WHITE,
            MenuItemType::Highlighted => hex_colour("ffcc22"),
            // `colours.Red1`
            MenuItemType::Destructive => hex_colour("ff6666"),
        };
        tree.set_colour(text_container, ColourInfo::from_color4(colour));
        if e.spacer {
            // DrawableSpacer's line (added in its constructor, before `load` sets `BackgroundColourHover`, so it reads
            // the framework default `Color4.DarkGray`)
            let line = fill_box(tree, row);
            tree.set_anchor(line, Anchor::CENTRE);
            tree.set_origin(line, Anchor::CENTRE);
            tree.set_relative_size_axes(line, Axes::X);
            tree.set_width(line, 0.9);
            tree.set_height(line, 2.0);
            let dark_gray = 169.0 / 255.0;
            tree.set_colour(line, ColourInfo::from_color4(Color4::new(dark_gray, dark_gray, dark_gray, 1.0)));
        }
        // HotkeyDisplay: hidden (no item has a hotkey here)
        let hotkey = named(tree, row, "HotkeyDisplay");
        tree.set_anchor(hotkey, Anchor::CENTRE_RIGHT);
        tree.set_origin(hotkey, Anchor::CENTRE_RIGHT);
        tree.set_margin(hotkey, MarginPadding { right: 10.0, top: 1.0, ..MarginPadding::default() });
        tree.set_alpha(hotkey, 0.0);
        tree.set_auto_size_axes(hotkey, Axes::BOTH);
        let hotkey_flow = tree.add(hotkey, Kind::FillFlow);
        tree.set_type_name(hotkey_flow, "FillFlowContainer");
        tree.set_auto_size_axes(hotkey_flow, Axes::BOTH);
        let enabled = Rc::new(Cell::new(e.enabled));
        add_hover_sounds(tree, input, row, HoverSampleSet::Default, true, playback.clone(), enabled);
        // the chevron of an item with a sub menu (`load`, after the hover sounds: only for a vertical menu, which these are)
        if !e.children.is_empty()
            && let Some(chevron) = chevron
        {
            let ch = sprite_icon(tree, row, Some(chevron.clone()), 8.0);
            tree.set_anchor(ch, Anchor::CENTRE_RIGHT);
            tree.set_origin(ch, Anchor::CENTRE_RIGHT);
            tree.set_margin(ch, MarginPadding { left: 10.0, right: 10.0, ..MarginPadding::default() });
        }
        icons.push(icon_node);
        if e.spacer {
            tree.set_scale(row, v2(1.0, SPACER_SCALE));
            // DrawableOsuMenuItem.updateState: not actionable -> alpha 0.2
            tree.set_alpha(row, 0.2);
            rows.push(row);
            foregrounds.push(foreground);
            continue;
        }
        tree.set_alpha(row, if e.enabled { 1.0 } else { 0.2 });
        tree.set_input(row, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        let st = state.clone();
        input.set_handler(
            row,
            Box::new(move |tree, _ctx, ev| match &ev.kind {
                // lazer: DrawableOsuMenuItem.updateState and DrawableMenuItem.UpdateBackgroundColour
                EventKind::Hover => {
                    if sub {
                        st.hovered_sub.set(Some((i, tree.time_of(row))));
                    } else {
                        st.hovered.set(Some((i, tree.time_of(row))));
                    }
                    if st
                        .entries
                        .borrow()
                        .get(i)
                        .is_some_and(|e| e.enabled)
                        || sub && st.sub_entries.borrow().get(i).is_some_and(|e| e.enabled)
                    {
                        tree.apply_op(hover, Op::FadeColour { colour: hover_colour, duration: 0.0, easing: Easing::None });
                        tree.apply_op(bold, Op::FadeIn { duration: TRANSITION_LENGTH, easing: Easing::OutQuint });
                        tree.apply_op(normal, Op::FadeOut { duration: TRANSITION_LENGTH, easing: Easing::OutQuint });
                    }
                    false
                }
                EventKind::HoverLost => {
                    if sub {
                        if st.hovered_sub.get().is_some_and(|(h, _)| h == i) {
                            st.hovered_sub.set(None);
                        }
                    } else if st.hovered.get().is_some_and(|(h, _)| h == i) {
                        st.hovered.set(None);
                    }
                    tree.apply_op(hover, Op::FadeColour { colour: ColourInfo::from_color4(Color4::new(1.0, 1.0, 1.0, 0.0)), duration: 0.0, easing: Easing::None });
                    tree.apply_op(bold, Op::FadeOut { duration: TRANSITION_LENGTH, easing: Easing::OutQuint });
                    tree.apply_op(normal, Op::FadeIn { duration: TRANSITION_LENGTH, easing: Easing::OutQuint });
                    false
                }
                EventKind::Click { button: MouseButton::Left, .. } => {
                    if sub {
                        // a stateful item stays open when clicked (`CloseMenuOnClick == false`); the owner toggles its state
                        if st.sub_entries.borrow().get(i).is_some_and(|e| e.enabled) {
                            st.chosen_sub.set(Some(i));
                        }
                    } else if st.entries.borrow().get(i).is_some_and(|e| !e.children.is_empty()) {
                        // `Menu.menuItemClicked`: an item with items opens its sub menu instead of invoking an action
                        st.open_sub_now.set(Some(i));
                    } else if st.entries.borrow().get(i).is_some_and(|e| e.enabled) {
                        st.chosen.set(Some(i));
                        st.open.set(false);
                    }
                    true
                }
                _ => false,
            }),
        );
        rows.push(row);
        foregrounds.push(foreground);
    }
    BuiltRows { rows, foregrounds, icons }
}

impl ContextMenu {
    fn close_submenu_inner(&self, tree: &mut Tree) {
        // `&self` twin of `close_submenu` (the animation only): used from `update`
        if self.state.sub_for.take().is_none() {
            return;
        }
        self.sub_shown.set(Some(false));
        let Some(parts) = *self.state.sub.borrow() else { return };
        let menu = parts.menu;
        let mut props = tree.node(menu).input;
        props.propagate_input = false;
        tree.set_input(menu, props);
        tree.add_delay(menu, DELAY_BEFORE_FADE_OUT, false);
        tree.apply_op(menu, Op::FadeOut { duration: FADE_DURATION, easing: Easing::OutQuint });
        tree.add_delay(menu, -DELAY_BEFORE_FADE_OUT, false);
        tree.add_delay(menu, DELAY_BEFORE_FADE_OUT + FADE_DURATION, false);
        tree.apply_op(menu, Op::ResizeHeightTo { height: 0.0, duration: 0.0, easing: Easing::None });
        tree.add_delay(menu, -(DELAY_BEFORE_FADE_OUT + FADE_DURATION), false);
    }
}
