//! `OsuContextMenu` with its items: opens at the pointer, shows `DrawableOsuMenuItem` rows, reports the row that was chosen.
//!
//! lazer: osu.Game/Graphics/UserInterface/OsuContextMenu.cs, OsuMenu.cs, DrawableOsuMenuItem.cs, MenuItemType.cs
//!
//! shortcut: the rows are a fixed 26 high and the menu a fixed width (lazer sizes both from the text), there is no open animation and no
//! bold text on hover; upgrade by comparing a menu with items against the oracle, which has only dumped the closed menu so far.

use super::menu::MenuParts;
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

/// lazer: DrawableOsuMenuItem `MARGIN_VERTICAL` twice plus the 17 point text, rounded
const ROW_HEIGHT: f32 = 26.0;
const MENU_WIDTH: f32 = 190.0;
/// lazer: OsuContextMenu `ItemsContainer.Padding = Vertical 4`
const VERTICAL_PADDING: f32 = 4.0;

#[derive(Default)]
struct State {
    open: Cell<bool>,
    chosen: Cell<Option<usize>>,
    entries: RefCell<Vec<MenuEntry>>,
}

pub struct ContextMenu {
    parts: MenuParts,
    state: Rc<State>,
    rows: Vec<NodeId>,
    shown: Cell<Option<bool>>,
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
                false
            }),
        );
        ContextMenu { parts, state, rows: Vec::new(), shown: Cell::new(None) }
    }

    /// Opens the menu with `entries` at `at` (screen space).
    pub fn show(&mut self, tree: &mut Tree, input: &mut InputManager, at: Vec2, entries: &[MenuEntry]) {
        for r in self.rows.drain(..) {
            tree.remove(r);
        }
        if entries.is_empty() {
            self.state.open.set(false);
            return;
        }
        *self.state.entries.borrow_mut() = entries.to_vec();
        let mut y = 0.0;
        for (i, e) in entries.iter().enumerate() {
            let row = named(tree, self.parts.items, if e.spacer { "DrawableSpacer" } else { "DrawableOsuMenuItem" });
            tree.set_relative_size_axes(row, Axes::X);
            tree.set_width(row, 1.0);
            let h = if e.spacer { ROW_HEIGHT * 0.6 } else { ROW_HEIGHT };
            tree.set_height(row, h);
            y += h;
            let hover = fill_box(tree, row);
            tree.set_colour(hover, ColourInfo::from_color4(hex_colour("172023")));
            tree.set_alpha(hover, 0.0);
            if e.spacer {
                let line = fill_box(tree, row);
                tree.set_anchor(line, Anchor::CENTRE);
                tree.set_origin(line, Anchor::CENTRE);
                tree.set_relative_size_axes(line, Axes::X);
                tree.set_width(line, 0.9);
                tree.set_height(line, 2.0);
                tree.set_colour(line, ColourInfo::from_color4(hex_colour("172023")));
                self.rows.push(row);
                continue;
            }
            let label = text(tree, row, &e.label, font(Typeface::Torus, 17.0, FontWeight::Regular));
            tree.set_anchor(label, Anchor::CENTRE_LEFT);
            tree.set_origin(label, Anchor::CENTRE_LEFT);
            tree.set_x(label, 20.0);
            let colour = match e.kind {
                MenuItemType::Standard => Color4::WHITE,
                MenuItemType::Highlighted => hex_colour("ffcc22"),
                // `colours.Red1`
                MenuItemType::Destructive => hex_colour("ff6666"),
            };
            tree.set_colour(label, ColourInfo::from_color4(colour));
            tree.set_alpha(row, if e.enabled { 1.0 } else { 0.2 });
            tree.set_input(row, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
            let st = self.state.clone();
            input.set_handler(
                row,
                Box::new(move |tree, _ctx, ev| match &ev.kind {
                    EventKind::Hover => {
                        if st.entries.borrow().get(i).is_some_and(|e| e.enabled) {
                            tree.set_alpha(hover, 1.0);
                        }
                        true
                    }
                    EventKind::HoverLost => {
                        tree.set_alpha(hover, 0.0);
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
        }
        let total = y + VERTICAL_PADDING * 2.0;
        for n in [self.parts.items, self.parts.scroll_content] {
            tree.set_auto_size_axes(n, Axes::NONE);
            tree.set_height(n, total);
        }
        tree.set_size(self.parts.menu, v2(MENU_WIDTH, total));
        // the menu sits in the context menu container: its position is the pointer in the container's space
        let parent = tree.node(self.parts.menu).parent;
        let local = parent.map_or(at, |p| tree.to_local_space(p, at));
        tree.set_position(self.parts.menu, local);
        self.state.chosen.set(None);
        self.state.open.set(true);
        self.shown.set(None);
        let menu = self.parts.menu;
        input.change_focus(tree, Some(menu));
        self.update(tree);
    }

    /// Applies the open state (alpha) of the menu.
    pub fn update(&self, tree: &mut Tree) {
        let open = self.state.open.get();
        if self.shown.get() != Some(open) {
            self.shown.set(Some(open));
            tree.set_alpha(self.parts.menu, if open { 1.0 } else { 0.0 });
            if !open && self.state.chosen.get().is_none() {
                tree.set_size(self.parts.menu, v2(MENU_WIDTH, 0.0));
            }
        }
    }

    pub fn is_open(&self) -> bool {
        self.state.open.get()
    }

    /// The entry the user chose since the last call.
    pub fn take_chosen(&self) -> Option<usize> {
        self.state.chosen.take()
    }
}
