//! `ShearedSearchTextBox` with its `InnerSearchTextBox` (an `OsuTextBox` through `FocusedTextBox` and `SearchTextBox`): the shell of the
//! mod select's search box around the shared `TextBoxView` (the characters that fall in and out, the caret, the placeholder and the focus).
//!
//! lazer: osu.Game/Graphics/UserInterface/ShearedSearchTextBox.cs, SearchTextBox.cs, FocusedTextBox.cs, OsuTextBox.cs (`OsuCaret`),
//! osu-framework TextBox.cs, BasicTextBox.cs (`FallingDownContainer`)
//!
//! The editing is `text_edit.rs`: the caret moves with the arrow keys, Home and End (a word at a time with Ctrl), Shift selects, Ctrl+A, C, X
//! and V use the clipboard, Delete and Backspace remove, and the keys sound like `OsuTextBox`'s.
//!
//! Clicking in the box places the caret, dragging selects and a double-click selects the word (`text_edit.rs`'s mouse port).

use super::parts::{PANEL_CORNER_RADIUS, SHEAR};
use crate::report::Reporter;
use crate::song_select::theme::OverlayColourProvider;
use crate::song_select::ui::*;
use crate::text_box_view::{TextBoxCfg, TextBoxView};
use crate::text_edit::{EditKey, Feedback, KeyMods};
use std::rc::Rc;
use osu_ui::*;

fn at(tree: &mut Tree, n: NodeId, a: Anchor) -> NodeId {
    tree.set_anchor(n, a);
    tree.set_origin(n, a);
    n
}

fn col(c: Color4) -> ColourInfo {
    ColourInfo::from_color4(c)
}

/// A reporter that drops everything (an edit made by the program, which plays no sample).
struct Silent;

impl Reporter for Silent {
    fn report(&mut self, _kind: &str, _event: &str, _details: &[(&str, String)]) {}
}

pub struct SearchBox {
    /// `ShearedSearchTextBox`
    pub root: NodeId,
    view: Rc<std::cell::RefCell<TextBoxView>>,
}

impl SearchBox {
    /// `new ShearedSearchTextBox { Width = 300 }`, loaded and in the state `TakeFocus` leaves it in (the overlay's `PopIn` focuses it).
    pub fn build(tree: &mut Tree, input: &mut InputManager, parent: NodeId, search_icon: Option<Texture>, p: OverlayColourProvider) -> SearchBox {
        // ShearedSearchTextBox: Width 300, `HEIGHT = 42`, `Shear = SHEAR`
        let root = named(tree, parent, "ShearedSearchTextBox");
        tree.set_shear(root, v2(SHEAR, 0.0));
        tree.set_size(root, v2(300.0, 42.0));
        tree.set_masking(root, true);
        tree.set_corner_radius(root, PANEL_CORNER_RADIUS);
        let bg = fill_box(tree, root);
        tree.set_colour(bg, col(p.background3()));
        let grid = tree.add(root, Kind::Grid);
        tree.set_relative_size_axes(grid, Axes::BOTH);
        tree.set_width(grid, 1.0);
        tree.set_height(grid, 1.0);
        tree.set_grid_dimensions(grid, &[], &[Dimension::DISTRIBUTED, Dimension::with_mode(GridSizeMode::Absolute, 50.0)]);
        let text_box = tree.add_grid_cell(grid, 0, 0, Kind::Container);
        tree.set_type_name(text_box, "InnerSearchTextBox");
        tree.set_relative_size_axes(text_box, Axes::BOTH);
        tree.set_width(text_box, 1.0);
        tree.set_height(text_box, 1.0);
        at(tree, text_box, Anchor::CENTRE_LEFT);
        tree.set_masking(text_box, true);
        tree.set_corner_radius(text_box, PANEL_CORNER_RADIUS);
        let view = TextBoxView::build(
            tree,
            text_box,
            TextBoxCfg {
                font: font(Typeface::Torus, 20.0, FontWeight::SemiBold),
                font_size: 21.0,
                background: p.background4(),
                background_focused: p.background4(),
                selection_colour: p.background1(),
                commit_colour: p.highlight1(),
                placeholder_text: "search...".to_string(),
                placeholder_font: font(Typeface::Torus, 21.0, FontWeight::SemiBold),
                placeholder_colour: p.foreground1(),
                placeholder_margin: 0.0,
                placeholder_type: Some("SearchPlaceholder"),
                placeholder_tween: true,
                focused: true,
                text_shear: -SHEAR,
                caret_start_width: 0.0,
            },
        );
        let icon = tree.add_grid_cell(grid, 0, 1, Kind::Sprite);
        osu_ui::icons::init_sprite_icon(tree, icon, search_icon);
        tree.set_size(icon, v2(16.0, 16.0));
        at(tree, icon, Anchor::CENTRE);
        tree.set_shear(icon, v2(-SHEAR, 0.0));
        // the box's mouse handling (click/drag/double-click), on the inner text box node
        let view = Rc::new(std::cell::RefCell::new(view));
        tree.set_input(text_box, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        crate::text_box_view::install_mouse_handler(input, text_box, view.clone());
        SearchBox { root, view }
    }

    pub fn text(&self) -> String {
        self.view.borrow().text().to_string()
    }

    /// `SearchTextBox.HasFocus`
    pub fn has_focus(&self) -> bool {
        self.view.borrow().has_focus()
    }

    pub fn has_selection(&self) -> bool {
        self.view.borrow().has_selection()
    }

    /// `TakeFocus` (`FocusManager.ChangeFocus(this)`): the caret shows.
    pub fn take_focus(&mut self, tree: &mut Tree) {
        self.view.borrow_mut().take_focus(tree);
    }

    /// `KillFocus`
    pub fn kill_focus(&mut self, tree: &mut Tree) {
        self.view.borrow_mut().kill_focus(tree);
    }

    /// lazer: TextBox `SelectAll` (public; it needs the focus and plays no sample)
    pub fn select_all(&mut self) -> bool {
        self.view.borrow_mut().select_all()
    }

    /// `TextBox.OnTextInput` for text typed while focused: replaces a selection, adds the characters at the caret and plays the sample.
    /// Returns whether the text changed.
    pub fn insert(&mut self, tree: &mut Tree, s: &str, to: &mut dyn Reporter) -> bool {
        self.view.borrow_mut().insert(tree, s, to)
    }

    /// One IME event for the box (framework: the bound `TextBox`'s composition/result callbacks).
    pub fn ime(&mut self, tree: &mut Tree, event: &ImeEvent, to: &mut dyn Reporter) {
        self.view.borrow_mut().ime(tree, event, to);
    }

    /// The IME candidate-window rectangle (`updateImeWindowPosition`), if the box has the focus.
    pub fn ime_rect(&self, tree: &Tree) -> Option<(Vec2, Vec2)> {
        self.view.borrow().ime_rect(tree)
    }

    /// A `PlatformAction` key (arrows, Home, End, Delete, Backspace, Ctrl+A/C/V/X) while focused. Returns `(handled, text changed)`.
    pub fn edit_key(&mut self, tree: &mut Tree, key: EditKey, mods: KeyMods, to: &mut dyn Reporter) -> (bool, bool) {
        self.view.borrow_mut().edit_key(tree, key, mods, to)
    }

    /// `FocusedTextBox.OnPressed(Back)`: with text, clears it (handled); without, not handled.
    pub fn back_pressed(&mut self, tree: &mut Tree, to: &mut dyn Reporter) -> bool {
        if !self.view.borrow().has_focus() {
            return false;
        }
        if !self.view.borrow().text().is_empty() {
            self.view.borrow_mut().set_text(tree, "", to);
            self.view.borrow_mut().feedback(Feedback::TextRemove, to);
            return true;
        }
        false
    }

    /// `Text = value` (also `SearchTextBox.Current.Value = string.Empty` on hide): replaces all characters. Returns whether it changed.
    pub fn set_text(&mut self, tree: &mut Tree, s: &str) -> bool {
        self.view.borrow_mut().set_text(tree, s, &mut Silent)
    }

    /// `Update`: the placeholder text, the caret's beat. `now` is the frame's time.
    pub fn update(&mut self, tree: &mut Tree, now: f64, tab_to_search: &str, search: &str) {
        // ModSelectOverlay.Update: `SearchTextBox.PlaceholderText = HasFocus ? input_search_placeholder : tab_to_search_placeholder`
        let want = if self.view.borrow().has_focus() { search } else { tab_to_search };
        self.view.borrow_mut().set_placeholder(tree, want);
        self.view.borrow_mut().update(tree, now);
    }

    /// `UpdateAfterChildren`: `updateCursorAndLayout` once the characters are laid out.
    pub fn update_after_children(&mut self, tree: &mut Tree) {
        self.view.borrow_mut().update_after_children(tree);
    }
}
