//! `OsuContextMenu` with its items: opens at the pointer, shows `DrawableOsuMenuItem` rows, reports the row that was chosen.
//!
//! lazer: osu.Game/Graphics/UserInterface/OsuContextMenu.cs, OsuMenu.cs, DrawableOsuMenuItem.cs, MenuItemType.cs
//!
//! PROVEN against the oracle (`tests/it/song_select_menu_open.rs`): the item structure (background box, `TextContainer` with the normal and
//! the bold text, the hidden hotkey display), the width from the widest text, the open animation (fade 280 ms and height 300 ms, OutQuint)
//! and the hover look. Not compared: the closing animation, a menu with several items or a spacer (the oracle's scores have one item).

use super::menu::MenuParts;
use crate::hover::{add_hover_sounds, HoverSampleSet};
use super::ui::{fill_box, font, hex_colour, named, text};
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

/// One entry of a context menu (`OsuMenuItem` or `OsuMenuItemSpacer`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MenuEntry {
    pub label: String,
    pub kind: MenuItemType,
    /// `Action.Disabled` is false: a disabled item is drawn at alpha 0.2 and cannot be chosen
    pub enabled: bool,
    /// `OsuMenuItemSpacer`
    pub spacer: bool,
}

impl MenuEntry {
    pub fn new(label: &str, kind: MenuItemType, enabled: bool) -> MenuEntry {
        MenuEntry { label: label.to_string(), kind, enabled, spacer: false }
    }

    pub fn spacer() -> MenuEntry {
        MenuEntry { label: String::new(), kind: MenuItemType::Standard, enabled: true, spacer: true }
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
    entries: RefCell<Vec<MenuEntry>>,
    /// the row under the pointer and the time it was hovered (`DrawableMenuItem.Hovered` -> `Menu.menuItemHovered`), for the sub menu's delay
    hovered: Cell<Option<(usize, f64)>>,
    /// `Menu.submenu` was created (once, by the first hover that lasts `HOVER_OPEN_DELAY`)
    sub_created: Cell<bool>,
}

/// lazer: Menu.HoverOpenDelay
const HOVER_OPEN_DELAY: f64 = 100.0;

pub struct ContextMenu {
    parts: MenuParts,
    state: Rc<State>,
    rows: Vec<NodeId>,
    /// each item's `Foreground` container (its width is the item's `ContentDrawWidth`)
    foregrounds: Vec<NodeId>,
    shown: Cell<Option<bool>>,
    /// the height the items need (`itemsFlow.Height` of lazer's menu), capped at `MaxHeight`
    target_height: Cell<f32>,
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
        ContextMenu { parts, state, rows: Vec::new(), foregrounds: Vec::new(), shown: Cell::new(None), target_height: Cell::new(0.0), playback: Default::default() }
    }

    /// Opens the menu with `entries` at `at` (screen space).
    // lazer: Menu.openSubmenuFor builds the (empty, closed) sub menu on the first item hover; `update` does that. Items with sub menus
    // (none offline) would fill and open it: shortcut: a sub menu is never opened or filled, when an item has `Items` upgrade.
    // shortcut: the hover and click samples of the items use a playback state of their own (not the screen's), and the open and close
    // samples of `OsuMenuSamples` are not played; a menu taller than `MaxHeight` is cut off, its scroll bar is not driven
    pub fn show(&mut self, tree: &mut Tree, input: &mut InputManager, at: Vec2, entries: &[MenuEntry]) {
        for r in self.rows.drain(..) {
            tree.remove(r);
        }
        self.foregrounds.clear();
        if entries.is_empty() {
            self.state.open.set(false);
            return;
        }
        *self.state.entries.borrow_mut() = entries.to_vec();
        let hover_colour = ColourInfo::from_color4(hex_colour("172023"));
        let mut y = 0.0;
        for (i, e) in entries.iter().enumerate() {
            // lazer: DrawableOsuMenuItem (`DrawableSpacer` for a spacer: scaled to 0.6 high, a line over the text container)
            let row = named(tree, self.parts.items, if e.spacer { "DrawableSpacer" } else { "DrawableOsuMenuItem" });
            tree.set_relative_size_axes(row, Axes::X);
            tree.set_width(row, 1.0);
            tree.set_auto_size_axes(row, Axes::Y);
            y += if e.spacer { ROW_HEIGHT * SPACER_SCALE } else { ROW_HEIGHT };
            // Background (`CreateBackground`): a Box, `BackgroundColour = Color4.Transparent` (osuTK's is transparent white)
            let hover = fill_box(tree, row);
            tree.set_colour(hover, ColourInfo::from_color4(Color4::new(1.0, 1.0, 1.0, 0.0)));
            // Foreground: AutoSizeAxes Both, holds the TextContainer
            let foreground = tree.add(row, Kind::Container);
            tree.set_auto_size_axes(foreground, Axes::BOTH);
            let text_container = named(tree, foreground, "TextContainer");
            tree.set_auto_size_axes(text_container, Axes::BOTH);
            let flow = tree.add(text_container, Kind::FillFlow);
            tree.set_type_name(flow, "FillFlowContainer");
            tree.set_anchor(flow, Anchor::CENTRE_LEFT);
            tree.set_origin(flow, Anchor::CENTRE_LEFT);
            tree.set_auto_size_axes(flow, Axes::BOTH);
            tree.set_direction(flow, FillDirection::Horizontal);
            tree.set_spacing(flow, v2(10.0, 10.0));
            tree.set_padding(flow, MarginPadding { left: MARGIN_HORIZONTAL, right: MARGIN_HORIZONTAL, top: MARGIN_VERTICAL, bottom: MARGIN_VERTICAL });
            // CheckboxContainer: RelativeSizeAxes Y, Width 10; hidden unless an item is stateful
            let checkbox = named(tree, flow, "Container");
            tree.set_relative_size_axes(checkbox, Axes::Y);
            tree.set_width(checkbox, MARGIN_HORIZONTAL);
            tree.set_alpha(checkbox, 0.0);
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
            add_hover_sounds(tree, input, row, HoverSampleSet::Default, true, self.playback.clone(), enabled);
            if e.spacer {
                tree.set_scale(row, v2(1.0, SPACER_SCALE));
                let line = fill_box(tree, row);
                tree.set_anchor(line, Anchor::CENTRE);
                tree.set_origin(line, Anchor::CENTRE);
                tree.set_relative_size_axes(line, Axes::X);
                tree.set_width(line, 0.9);
                tree.set_height(line, 2.0);
                tree.set_colour(line, hover_colour);
                self.rows.push(row);
                self.foregrounds.push(foreground);
                continue;
            }
            tree.set_alpha(row, if e.enabled { 1.0 } else { 0.2 });
            tree.set_input(row, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
            let st = self.state.clone();
            input.set_handler(
                row,
                Box::new(move |tree, _ctx, ev| match &ev.kind {
                    // lazer: DrawableOsuMenuItem.updateState and DrawableMenuItem.UpdateBackgroundColour
                    EventKind::Hover => {
                        st.hovered.set(Some((i, tree.time_of(row))));
                        if st.entries.borrow().get(i).is_some_and(|e| e.enabled) {
                            tree.apply_op(hover, Op::FadeColour { colour: hover_colour, duration: 0.0, easing: Easing::None });
                            tree.apply_op(bold, Op::FadeIn { duration: TRANSITION_LENGTH, easing: Easing::OutQuint });
                            tree.apply_op(normal, Op::FadeOut { duration: TRANSITION_LENGTH, easing: Easing::OutQuint });
                        }
                        false
                    }
                    EventKind::HoverLost => {
                        if st.hovered.get().is_some_and(|(h, _)| h == i) {
                            st.hovered.set(None);
                        }
                        tree.apply_op(hover, Op::FadeColour { colour: ColourInfo::from_color4(Color4::new(1.0, 1.0, 1.0, 0.0)), duration: 0.0, easing: Easing::None });
                        tree.apply_op(bold, Op::FadeOut { duration: TRANSITION_LENGTH, easing: Easing::OutQuint });
                        tree.apply_op(normal, Op::FadeIn { duration: TRANSITION_LENGTH, easing: Easing::OutQuint });
                        false
                    }
                    EventKind::Click { button: MouseButton::Left, .. } => {
                        if st.entries.borrow().get(i).is_some_and(|e| e.enabled) {
                            st.chosen.set(Some(i));
                            st.open.set(false);
                        }
                        true
                    }
                    _ => false,
                }),
            );
            self.rows.push(row);
            self.foregrounds.push(foreground);
        }
        let total = (y + VERTICAL_PADDING * 2.0).min(MAX_HEIGHT);
        let content_height = y + VERTICAL_PADDING * 2.0;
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
        self.state.open.set(true);
        self.shown.set(None);
        self.target_height.set(total);
        let menu = self.parts.menu;
        input.change_focus(tree, Some(menu));
        self.update(tree);
    }

    /// Applies the open state of the menu: `OsuMenu.AnimateOpen` / `AnimateClose` and `UpdateSize` (the width follows the items' content
    /// width at once, the height resizes over 300 ms).
    pub fn update(&self, tree: &mut Tree) {
        let open = self.state.open.get();
        // Menu.menuItemHovered: after `HoverOpenDelay`, `if (item.IsHovered) openSubmenuFor(item)`: `CreateSubMenu` the first time; the item
        // has no `Items`, so `submenu.Close()` (the sub menu starts closed: nothing animates)
        if !self.state.sub_created.get()
            && open
            && let Some((_, at)) = self.state.hovered.get()
            && tree.time_of(self.parts.menu) - at >= HOVER_OPEN_DELAY
        {
            self.state.sub_created.set(true);
            let sub = super::menu::context_menu_shape(tree, self.parts.submenu_container, true);
            // OsuMenu.CreateSubMenu: `Anchor = TopRight` (vertical)
            tree.set_anchor(sub.menu, Anchor::TOP_RIGHT);
        }
        if open {
            // Menu.UpdateAfterChildren: the widest `ContentDrawWidth`
            let width = self.foregrounds.iter().map(|&f| tree.draw_size(f).x).fold(0.0f32, f32::max);
            let current = tree.draw_size(self.parts.menu).x;
            if (width - current).abs() > f32::EPSILON {
                tree.set_width(self.parts.menu, width);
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
}
