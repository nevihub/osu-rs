//! `FilterControl`: the search text box, the star difficulty range slider, the converts toggle and the sort, group and collection dropdowns.
//!
//! lazer: osu.Game/Screens/Select/FilterControl.cs, FilterControl.DifficultyRangeSlider.cs, SongSelectSearchTextBox.cs,
//! osu.Game/Graphics/UserInterfaceV2/ShearedSearchTextBox.cs, ShearedDropdown.cs, osu.Game/Graphics/UserInterface/ShearedButton.cs,
//! ShearedToggleButton.cs, ShearedRangeSlider.cs, ShearedSliderBar.cs, ShearedNub.cs, osu.Game/Graphics/UserInterface/OsuTextBox.cs.
//!
//! The controls are the offline set: the collection dropdown lists the given collections and its rows' +/- buttons report
//! membership changes for the app to keep as its own (lazer's realm is never written); no scoped beatmap set (its display stays
//! hidden), no ruleset or mods in the criteria.

use super::criteria::{FilterCriteria, GroupMode, OptionalRange, SortMode};
use super::data::CollectionInfo;
use super::screen::{Env, SHEAR};
use super::ui::{black_a, fill_box, font, hex_colour, named, sprite_icon, text, white_a};
use crate::dropdown_core::{DropState, NavKey};
use crate::osu_dropdown::swap_in_scroll;
use crate::results::scroll::Scroll;
use super::menu::MenuParts;
use crate::hover::{add_hover_sounds, HoverSampleSet};
use crate::report::{Pending, PendingEntry, Reporter, SamplePlay};
use crate::text_box_view::{play_feedback_sample, TextBoxCfg, TextBoxView};
use crate::text_edit::{EditKey, Feedback, KeyMods};
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// lazer: FilterControl.corner_radius
const CORNER_RADIUS: f32 = 10.0;
/// lazer: ShearedButton.CORNER_RADIUS
const BUTTON_CORNER_RADIUS: f32 = 7.0;
/// lazer: ShearedNub.HEIGHT
const NUB_HEIGHT: f32 = 30.0;
/// lazer: ShearedNub.CORNER_RADIUS
const NUB_CORNER_RADIUS: f32 = 5.0;
/// lazer: DifficultyRangeSlider (`NubWidth = ShearedNub.HEIGHT * 1.16f`)
const NUB_WIDTH: f32 = NUB_HEIGHT * 1.16;
/// lazer: `OsuConfigManager` defaults of `DisplayStarsMinimum` and `DisplayStarsMaximum`
const STARS_MINIMUM: f64 = 0.0;
const STARS_LOWER_MAXIMUM: f64 = 10.0;
const STARS_MAXIMUM: f64 = 10.1;

/// A node with relative size axes and the framework's default size of one on them.
pub(super) fn rel(tree: &mut Tree, n: NodeId, axes: Axes) -> NodeId {
    tree.set_relative_size_axes(n, axes);
    if axes.0 & 1 != 0 {
        tree.set_width(n, 1.0);
    }
    if axes.0 & 2 != 0 {
        tree.set_height(n, 1.0);
    }
    n
}

pub(super) fn centre(tree: &mut Tree, n: NodeId) -> NodeId {
    tree.set_anchor(n, Anchor::CENTRE);
    tree.set_origin(n, Anchor::CENTRE);
    n
}

pub(super) fn centre_left(tree: &mut Tree, n: NodeId) -> NodeId {
    tree.set_anchor(n, Anchor::CENTRE_LEFT);
    tree.set_origin(n, Anchor::CENTRE_LEFT);
    n
}

pub(super) fn col(c: Color4) -> ColourInfo {
    ColourInfo::from_color4(c)
}

/// The add order of a `ReverseChildIDFillFlowContainer`'s children is its layout order and the reverse of its child list (its `Compare`
/// sorts by reversed `ChildID`): depth `index` puts later children first in the list while the flow still lays out by `ChildID`.
fn reverse_child_ids(tree: &mut Tree, flow: NodeId) {
    let kids: Vec<NodeId> = {
        let mut k = tree.node(flow).children.clone();
        k.sort_by_key(|c| tree.node(*c).child_id);
        k
    };
    for (i, c) in kids.iter().enumerate() {
        tree.change_child_depth(*c, i as f32);
    }
}

/// lazer: WedgeBackground (three boxes).
pub(super) fn wedge_background(tree: &mut Tree, parent: NodeId, p: &super::theme::OverlayColourProvider, mirror: bool) -> NodeId {
    let w = named(tree, parent, "WedgeBackground");
    rel(tree, w, Axes::BOTH);
    if mirror {
        tree.set_anchor(w, Anchor::TOP_RIGHT);
        tree.set_scale(w, v2(-1.0, 1.0));
    }
    let b1 = fill_box(tree, w);
    tree.set_width(b1, 0.6);
    tree.set_alpha(b1, 0.5);
    tree.set_blending(b1, BlendingParameters::ADDITIVE);
    let c = p.background2();
    tree.set_colour(b1, super::ui::gradient_h(c, Color4::new(c.r, c.g, c.b, 0.0)));
    let b2 = fill_box(tree, w);
    tree.set_width(b2, 0.7);
    let bg = p.background5();
    tree.set_colour(b2, col(Color4::new(bg.r, bg.g, bg.b, 0.9)));
    let b3 = fill_box(tree, w);
    tree.set_width(b3, 0.3);
    tree.set_anchor(b3, Anchor::TOP_RIGHT);
    tree.set_origin(b3, Anchor::TOP_RIGHT);
    tree.set_colour(b3, super::ui::gradient_h(Color4::new(bg.r, bg.g, bg.b, 0.9), Color4::new(bg.r, bg.g, bg.b, 0.6)));
    w
}

/// lazer: ShearedButton. Returns `(button, text)`; `height` is `None` for a relative height.
pub(super) struct ShearedButton {
    pub root: NodeId,
    pub text: NodeId,
    /// the `Content` container
    pub content: NodeId,
    background_layer: NodeId,
    background: NodeId,
    button_content: NodeId,
}

/// lazer: ShearedToggleButton `Active` and `IsHovered`, shared between the button's handler and `FilterControl::update`.
#[derive(Clone)]
pub(super) struct ToggleState {
    pub active: Rc<Cell<bool>>,
    hovered: Rc<Cell<bool>>,
    /// the user clicked (the owner reads `Active` and clears this)
    pub toggled: Rc<Cell<bool>>,
    applied: Rc<Cell<Option<(bool, bool)>>>,
}

impl ToggleState {
    fn new(active: bool) -> ToggleState {
        ToggleState { active: Rc::new(Cell::new(active)), hovered: Rc::new(Cell::new(false)), toggled: Rc::new(Cell::new(false)), applied: Rc::new(Cell::new(Some((active, false)))) }
    }
}

impl ShearedButton {
    /// lazer: ShearedToggleButton.LoadComplete (`Action = Active.Toggle`) and ShearedButton.OnHover / OnHoverLost.
    pub(super) fn bind_toggle(&self, tree: &mut Tree, input: &mut InputManager, active: bool) -> ToggleState {
        let st = ToggleState::new(active);
        tree.set_input(self.root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        let s2 = st.clone();
        input.set_handler(
            self.root,
            Box::new(move |_tree, _ctx, ev| match &ev.kind {
                EventKind::Hover => {
                    s2.hovered.set(true);
                    false
                }
                EventKind::HoverLost => {
                    s2.hovered.set(false);
                    false
                }
                EventKind::Click { button: MouseButton::Left, .. } => {
                    s2.active.set(!s2.active.get());
                    s2.toggled.set(true);
                    true
                }
                _ => false,
            }),
        );
        st
    }

    /// lazer: ShearedToggleButton.UpdateActiveState + ShearedButton.updateState (the colours follow `Active` and `IsHovered`).
    pub(super) fn sync_toggle(&self, tree: &mut Tree, p: super::theme::OverlayColourProvider, st: &ToggleState) {
        let now = (st.active.get(), st.hovered.get());
        if st.applied.get() == Some(now) {
            return;
        }
        st.applied.set(Some(now));
        let (active, hovered) = now;
        let (mut dark, mut light, text_col) = if active {
            (p.highlight1(), super::theme::from_hsl(p.hue as f32 / 360.0, 1.0, 0.8, 1.0), p.background6())
        } else {
            (p.background3(), p.background1(), p.content1())
        };
        if hovered {
            dark = crate::mod_select::parts::lighten(dark, 0.2);
            light = crate::mod_select::parts::lighten(light, 0.2);
        }
        tree.apply_op(self.background, Op::FadeColour { colour: col(dark), duration: 150.0, easing: Easing::OutQuint });
        tree.apply_op(self.button_content, Op::FadeColour { colour: col(text_col), duration: 150.0, easing: Easing::OutQuint });
        tree.set_border_colour(self.background_layer, super::ui::gradient_v(dark, light));
    }
}

pub(super) fn sheared_button(tree: &mut Tree, input: &mut InputManager, root: NodeId, env: &Env, label: &str, toggle: bool, active: bool) -> ShearedButton {
    let p = env.provider;
    tree.set_type_name(root, if toggle { "ShearedToggleButton" } else { "ShearedButton" });
    tree.set_shear(root, SHEAR);
    // HoverClickSounds (HoverSounds for the toggle)
    add_hover_sounds(tree, input, root, HoverSampleSet::Default, !toggle, env.hover_playback.clone(), Rc::new(Cell::new(true)));
    let content = tree.add(root, Kind::Container);
    rel(tree, content, Axes::BOTH);
    centre(tree, content);
    tree.set_corner_radius(content, BUTTON_CORNER_RADIUS);
    tree.set_masking(content, true);

    // updateState with the toggle's active colours
    let (dark, light, text_col) = if toggle && active {
        (p.highlight1(), super::theme::from_hsl(p.hue as f32 / 360.0, 1.0, 0.8, 1.0), p.background6())
    } else if toggle {
        (p.background3(), p.background1(), p.content1())
    } else {
        (p.background3(), p.background1(), p.background6())
    };
    let background_layer = fill_container_named(tree, content);
    tree.set_corner_radius(background_layer, BUTTON_CORNER_RADIUS);
    tree.set_masking(background_layer, true);
    tree.set_border_thickness(background_layer, 2.0);
    tree.set_border_colour(background_layer, super::ui::gradient_v(dark, light));
    let bg = fill_box(tree, background_layer);
    tree.set_colour(bg, col(dark));

    let button_content = tree.add(content, Kind::Container);
    centre(tree, button_content);
    tree.set_auto_size_axes(button_content, Axes::BOTH);
    tree.set_shear(button_content, v2(-SHEAR.x, 0.0));
    tree.set_colour(button_content, col(text_col));
    let t = text(tree, button_content, label, font(Typeface::TorusAlternate, 17.0, FontWeight::Regular));
    tree.set_margin(t, MarginPadding { left: 15.0, right: 15.0, ..MarginPadding::default() });

    let flash = fill_box(tree, content);
    tree.set_colour(flash, col(white_a(0.9)));
    tree.set_blending(flash, BlendingParameters::ADDITIVE);
    tree.set_alpha(flash, 0.0);
    ShearedButton { root, text: t, content, background_layer, background: bg, button_content }
}

fn fill_container_named(tree: &mut Tree, parent: NodeId) -> NodeId {
    super::ui::fill_container(tree, parent)
}

/// lazer: OsuTextBox / TextBox: the background box and the `TextContainer` with the placeholder, the caret and the text flow.
pub struct TextBoxParts {
    pub root: NodeId,
    pub text_container: NodeId,
    pub placeholder: NodeId,
    pub caret: NodeId,
    pub text_flow: NodeId,
}

/// `loaded`: the caret's beat synced container has run `LoadComplete` (it adds its box then).
#[allow(clippy::too_many_arguments)]
pub fn osu_text_box(tree: &mut Tree, root: NodeId, type_name: &'static str, bg: Color4, font_size: f32, placeholder_font: FontUsage, placeholder_text: &str, placeholder_colour: Color4, loaded: bool) -> TextBoxParts {
    tree.set_type_name(root, type_name);
    tree.set_masking(root, true);
    tree.set_corner_radius(root, 5.0);
    let b = fill_box(tree, root);
    tree.set_colour(b, col(bg));
    // TextContainer: AutoSizeAxes X, RelativeSizeAxes Y, Height 0.5 (OsuTextBox), Position (LeftRightPadding, 0)
    let tc = tree.add(root, Kind::Container);
    tree.set_relative_size_axes(tc, Axes::Y);
    tree.set_auto_size_axes(tc, Axes::X);
    tree.set_height(tc, 0.5);
    centre_left(tree, tc);
    tree.set_position(tc, v2(10.0, 0.0));
    let placeholder = text(tree, tc, placeholder_text, placeholder_font);
    centre_left(tree, placeholder);
    tree.set_colour(placeholder, col(placeholder_colour));
    // OsuCaret: hidden until focused
    let caret = named(tree, tc, "OsuCaret");
    centre_left(tree, caret);
    tree.set_height(caret, font_size);
    if loaded {
        // focused (HoldFocus): shown, white, `DisplayAt` with the caret at the start of the text
        tree.set_width(caret, 3.0);
        tree.set_position(caret, v2(-1.5, 0.0));
    } else {
        tree.set_colour(caret, col(white_a(0.0)));
        tree.set_alpha(caret, 0.0);
    }
    let beat = named(tree, caret, "CaretBeatSyncedContainer");
    rel(tree, beat, Axes::BOTH);
    tree.set_height(beat, 0.9);
    centre_left(tree, beat);
    tree.set_masking(beat, true);
    tree.set_corner_radius(beat, 1.0);
    if loaded {
        let _ = fill_box(tree, beat);
    }
    let flow = tree.add(tc, Kind::FillFlow);
    centre_left(tree, flow);
    tree.set_direction(flow, FillDirection::Horizontal);
    tree.set_auto_size_axes(flow, Axes::BOTH);
    TextBoxParts { root, text_container: tc, placeholder, caret, text_flow: flow }
}

/// lazer: ShearedDropdown (with its header and the unopened menu).
/// The items a dropdown's menu holds when the oracle's screen is built.
#[derive(Clone, Copy)]
pub(super) enum MenuItems<'a> {
    /// `ShearedMenuItem` rows, the first one highlighted (the menu preselects it)
    Sheared(&'a [&'a str], f32),
    /// `DrawableCollectionMenuItem` rows with their `NoFocusChangeIconButton`
    Collection(&'a [&'a str], f32),
}

// What a dropdown's pointer interaction leaves for its owner (the menu is open, which row is chosen, whether the user chose one) is the
// `DropState` of `dropdown_core.rs`, which the mod customisation's dropdown shares.
//
// lazer: osu-framework Dropdown (header click toggles the menu, a row click selects it, a click elsewhere closes it).
// Typing into an open menu filters its rows (`DropdownSearchBar.SearchTerm` -> `SearchContainer`, `DropState::set_search`), the keys move the
// preselection (`DropdownMenu.OnKeyDown`, `FilterControl::dropdown_key`) and the wheel scrolls a menu taller than its `MaxHeight`.
// The search text box of the open menu is an `OsuTextBox` (`TextBoxView`): caret, selection, word jumps, clipboard, and the key samples.

struct RowParts {
    row: NodeId,
    highlight: NodeId,
    text: NodeId,
    /// collection rows only: the +/- button (`DrawableCollectionMenuItem.addOrRemoveButton`) and its glyph icon
    toggle_button: Option<NodeId>,
    toggle_glyph: Option<NodeId>,
}

pub(super) struct Dropdown {
    pub value_text: NodeId,
    label_container: NodeId,
    background: NodeId,
    search_bar: NodeId,
    /// the search text box (`DropdownSearchTextBox`): the typed term, its caret and its key samples
    search: RefCell<TextBoxView>,
    /// what the search text box did outside an input handler (the key samples), until `take_pending`
    pending: RefCell<Pending>,
    /// the clock, from the steps `update` was given (the text box's 15 ms sample guard and its caret beat)
    now: Cell<f64>,
    /// `OsuTextBox.sampleLastPlaybackTime` of the confirm sample the menu's Enter plays
    confirm_last: Cell<f64>,
    /// the text box has had the focus once (its caret's beat container is loaded)
    focused_once: Cell<bool>,
    /// the search bar is shown (`DropdownSearchBar.updateTextBoxVisibility`: it has text)
    search_visible: Cell<bool>,
    /// the pointer is over the header (`IsHovered`, set by the header's hover events)
    hovered: Rc<Cell<bool>>,
    /// `(hovered, search bar visible)` of the last `updateColour`
    header_applied: Cell<(bool, bool)>,
    menu: NodeId,
    items: NodeId,
    scroll_content: NodeId,
    /// the menu's `OsuScrollContainer`
    scroll: RefCell<Scroll>,
    /// the row `PreselectItem` moved to: scrolled into view once laid out
    scroll_row: Cell<Option<usize>>,
    /// collection dropdown only: whether the selected beatmap is in each row's collection (the +/- buttons' minus side)
    collection_in: RefCell<Vec<bool>>,
    chevron: NodeId,
    /// the menu has been open once (`OsuDropdownMenu.wasOpened`)
    was_opened: Cell<bool>,
    /// lazer: the menu's `MaxHeight`
    max_height: f32,
    rows: Vec<RowParts>,
    labels: Vec<String>,
    collection_rows: bool,
    state: Rc<DropState>,
    applied_open: Cell<Option<bool>>,
    shown_text: RefCell<String>,
}

/// `OsuDropdownMenu`'s animation time.
const MENU_TIME: f64 = 300.0;

/// The pixels of one menu row (`ShearedMenuItem`: the content and the foreground's padding).
const MENU_ROW_HEIGHT: f32 = 20.0;

impl Dropdown {
    /// lazer: ShearedDropdownHeader.Update: the label's width pads the value area and the search bar.
    pub(super) fn update(&self, tree: &mut Tree, dt: f64) {
        self.now.set(self.now.get() + dt);
        // `DropdownSearchBar.Update`: the text box has the focus while the menu is open
        {
            let mut s = self.search.borrow_mut();
            if self.state.open.get() != s.has_focus() {
                if self.state.open.get() {
                    s.take_focus(tree);
                } else {
                    s.kill_focus(tree);
                }
            }
            // a caret that was never shown has not run `LoadComplete` (no beats): only the clock of the text box moves
            if s.has_focus() {
                self.focused_once.set(true);
            }
            if self.focused_once.get() {
                s.update(tree, self.now.get());
            } else {
                s.set_clock(self.now.get());
            }
        }
        let w = tree.draw_size(self.label_container).x;
        tree.set_padding(self.search_bar, MarginPadding { left: w, ..MarginPadding::default() });
        tree.set_padding(self.background, MarginPadding { left: w - BUTTON_CORNER_RADIUS, ..MarginPadding::default() });
        self.apply_state(tree);
        if let Some(row) = self.scroll_row.take() {
            self.scroll_into_view(tree, row);
        }
        self.scroll.borrow_mut().update_after_children(tree, dt);
    }

    /// lazer: `ScrollContainer.ScrollIntoView(row)` (animated, no extra scroll).
    fn scroll_into_view(&self, tree: &Tree, row: usize) {
        let Some(r) = self.rows.get(row) else { return };
        let (rq, cq) = (tree.screen_space_draw_quad(r.row), tree.screen_space_draw_quad(self.scroll_content));
        let draw_h = tree.draw_size(self.scroll_content).y;
        let scale = if draw_h > 0.0 { (cq.br.y - cq.tl.y) / draw_h } else { 1.0 };
        if scale <= 0.0 {
            return;
        }
        let (min, max) = (((rq.tl.y - cq.tl.y) / scale) as f64, ((rq.br.y - cq.tl.y) / scale) as f64);
        let mut scroll = self.scroll.borrow_mut();
        let displayable = scroll.displayable_content(tree) as f64;
        let current = scroll.current;
        if min < current || (max - min) > displayable {
            scroll.scroll_to(tree, min, true);
        } else if max > current + displayable {
            scroll.scroll_to(tree, max - displayable, true);
        }
    }

    /// `Menu.UpdateSize`: the rows that pass the search, capped at `MaxHeight`.
    fn open_height(&self) -> f32 {
        (self.state.visible_rows().len() as f32 * MENU_ROW_HEIGHT + 10.0).min(self.max_height)
    }

    pub(super) fn is_open(&self) -> bool {
        self.state.open.get()
    }

    /// A key while the menu is open (`DropdownMenu.OnKeyDown`, the search text box's Enter, `Back`).
    pub(super) fn key(&self, tree: &Tree, key: NavKey) -> bool {
        let handled = self.key_inner(tree, key);
        // `Commit()` closes the menu in `OnCommit` (`dropdown-close`) and then plays the confirm sample of `OnTextCommitted`
        self.flush_samples();
        if key == NavKey::Enter {
            let mut last = self.confirm_last.get();
            play_feedback_sample(Feedback::TextConfirm, 0.0, self.now.get(), &mut last, &mut *self.pending.borrow_mut());
            self.confirm_last.set(last);
        }
        handled
    }

    /// The samples the menu's state played (`dropdown-open`, `dropdown-close`) go to the trace.
    fn flush_samples(&self) {
        for name in self.state.take_samples() {
            SamplePlay::new(name).report(&mut *self.pending.borrow_mut());
        }
    }

    fn key_inner(&self, tree: &Tree, key: NavKey) -> bool {
        if self.state.key(key) {
            return true;
        }
        // the menu's scroll container: PageUp and PageDown scroll a page, Home and End go to the start and the end
        let mut scroll = self.scroll.borrow_mut();
        let page = scroll.displayable_content(tree) as f64;
        let target = scroll.target;
        match key {
            NavKey::PageUp => scroll.scroll_to(tree, target - page, true),
            NavKey::PageDown => scroll.scroll_to(tree, target + page, true),
            NavKey::Home => scroll.scroll_to(tree, 0.0, true),
            NavKey::End => {
                let extent = scroll.scrollable_extent(tree);
                scroll.scroll_to(tree, extent, true);
            }
            _ => return false,
        }
        true
    }

    /// Typed text goes to the search text box (`DropdownSearchTextBox`), whose text is the search term.
    pub(super) fn type_text(&self, tree: &mut Tree, s: &str) {
        if self.search.borrow_mut().insert(tree, s, &mut *self.pending.borrow_mut()) {
            self.sync_search();
        }
    }

    /// One IME event for the search text box.
    pub(super) fn ime(&self, tree: &mut Tree, event: &ImeEvent) {
        let before = self.search.borrow().text().to_string();
        self.search.borrow_mut().ime(tree, event, &mut *self.pending.borrow_mut());
        if self.search.borrow().text() != before {
            self.sync_search();
        }
    }

    /// The IME candidate-window rectangle of this dropdown's search box, if it has the focus.
    pub fn ime_rect(&self, tree: &Tree) -> Option<(Vec2, Vec2)> {
        self.search.borrow().ime_rect(tree)
    }

    /// A text editing key of the search text box (Backspace, Delete, Home, End, Ctrl+A, ...). Returns whether it handled the key.
    pub(super) fn edit_key(&self, tree: &mut Tree, key: EditKey, mods: KeyMods) -> bool {
        let (handled, changed) = self.search.borrow_mut().edit_key(tree, key, mods, &mut *self.pending.borrow_mut());
        if changed {
            self.sync_search();
        }
        handled
    }

    fn sync_search(&self) {
        let term = self.search.borrow().text().to_string();
        self.state.set_search(&term);
    }

    /// Shows what the pointer did: the menu open or closed, the hovered and the chosen row, the value text.
    fn apply_state(&self, tree: &mut Tree) {
        let st = &self.state;
        // lazer: ShearedDropdownHeader.updateColour
        let now = (self.hovered.get(), self.search_visible.get());
        if self.header_applied.get() != now {
            self.header_applied.set(now);
            let p = super::theme::OverlayColourProvider::BLUE;
            let (hovered, search) = now;
            let (chevron, background) = if search {
                (if hovered { crate::colour::multiply(p.light4(), 1.5) } else { Color4::new(1.0, 1.0, 1.0, 1.0) }, p.background5())
            } else {
                (Color4::new(1.0, 1.0, 1.0, 1.0), if hovered { p.light4() } else { p.background5() })
            };
            tree.set_colour(self.chevron, col(chevron));
            tree.set_colour(self.background, col(background));
        }
        if !st.touched.get() {
            return;
        }
        let open = st.open.get();
        // the typed term: shown in the search text box, which is visible while it has text (`DropdownSearchBar.updateTextBoxVisibility`)
        let term = st.search_text();
        {
            // the menu cleared the term itself (`Back`, closing): the text box follows without a sound
            let mut v = self.search.borrow_mut();
            if v.text() != term {
                v.set_text(tree, &term, &mut Silent);
            }
        }
        if self.search_visible.get() != !term.is_empty() {
            self.search_visible.set(!term.is_empty());
            tree.set_alpha(self.search_bar, if term.is_empty() { 0.0 } else { 1.0 });
        }
        if st.take_filter_changed() {
            for (i, r) in self.rows.iter().enumerate() {
                tree.set_alpha(r.row, if st.is_visible(i) { 1.0 } else { 0.0 });
            }
            // `OsuDropdownMenu.UpdateSize`: the menu resizes to the rows that are left
            if open && self.applied_open.get() == Some(true) {
                tree.apply_op(self.menu, Op::ResizeHeightTo { height: self.open_height(), duration: MENU_TIME, easing: Easing::OutQuint });
            }
        }
        if let Some(row) = st.take_scroll_to() {
            self.scroll_row.set(Some(row));
        }
        // the menu opens or closes (`OsuDropdownMenu.AnimateOpen` / `AnimateClose`, `UpdateSize`, `ShearedDropdownHeader.updateChevron`)
        if self.applied_open.get() != Some(open) {
            let first = self.applied_open.get().is_none();
            self.applied_open.set(Some(open));
            if open {
                self.was_opened.set(true);
                // `Menu.updateState`: `ContentContainer.ScrollToStart(false)`
                self.scroll.borrow_mut().scroll_to(tree, 0.0, false);
                for n in [self.items, self.scroll_content] {
                    tree.set_auto_size_axes(n, Axes::Y);
                }
                tree.apply_op(self.menu, Op::FadeIn { duration: MENU_TIME, easing: Easing::OutQuint });
            } else if self.was_opened.get() {
                tree.apply_op(self.menu, Op::FadeOut { duration: MENU_TIME, easing: Easing::OutQuint });
            }
            if !(first && !open) {
                let h = if open { self.open_height() } else { 0.0 };
                tree.apply_op(self.menu, Op::ResizeHeightTo { height: h, duration: MENU_TIME, easing: Easing::OutQuint });
                tree.apply_op(self.chevron, Op::ScaleTo { scale: if open { v2(1.0, -1.0) } else { v2(1.0, 1.0) }, duration: MENU_TIME, easing: Easing::OutQuint });
            }
        }
        let disabled = st.disabled.borrow();
        for (i, r) in self.rows.iter().enumerate() {
            let a = if (st.hovered.get() == Some(i) || st.preselected.get() == Some(i)) && !disabled.get(i).copied().unwrap_or(false) {
                1.0
            } else if st.selected.get() == i {
                0.5
            } else {
                0.0
            };
            tree.set_alpha(r.highlight, a);
            tree.set_alpha(r.text, if disabled.get(i).copied().unwrap_or(false) { 0.4 } else { 1.0 });
            // lazer: DrawableCollectionMenuItem.updateButtonVisibility: shown while hovered, preselected or the
            // selected beatmap is in the collection (only a real collection row has a button to show)
            if i >= 1 && i + 1 < self.rows.len()
                && let Some(btn) = r.toggle_button
            {
                let show = self.collection_in.borrow().get(i).copied().unwrap_or(false) || st.hovered.get() == Some(i) || st.preselected.get() == Some(i);
                tree.set_alpha(btn, if show { 1.0 } else { 0.0 });
            }
        }
        if let Some(label) = self.labels.get(st.selected.get()) {
            let mut shown = self.shown_text.borrow_mut();
            if *shown != *label {
                tree.set_text(self.value_text, label);
                shown.clone_from(label);
            }
        }
    }

    /// The row the user chose since the last call.
    pub(super) fn take_changed(&self) -> Option<usize> {
        self.state.changed.replace(false).then(|| self.state.selected.get())
    }

    /// Chooses a row from outside (`Current.Value = ...`): the value text follows, nothing is reported back.
    pub(super) fn select(&self, tree: &mut Tree, i: usize) {
        self.state.selected.set(i);
        if let Some(label) = self.labels.get(i) {
            tree.set_text(self.value_text, label);
            *self.shown_text.borrow_mut() = label.clone();
        }
    }

    /// Replaces the rows of the menu (`Items = ...` after the first load).
    pub(super) fn set_rows(&mut self, tree: &mut Tree, input: &mut InputManager, env: &Env, labels: &[String], disabled: &[bool]) {
        for r in self.rows.drain(..) {
            tree.remove(r.row);
        }
        self.labels = labels.to_vec();
        *self.state.disabled.borrow_mut() = disabled.to_vec();
        let max = labels.len();
        if self.state.selected.get() >= max {
            self.state.selected.set(0);
        }
        self.rows = build_rows(tree, input, env, self.items, &self.labels, self.collection_rows, &self.state);
        for (i, r) in self.rows.iter().enumerate() {
            tree.set_alpha(r.row, if self.state.is_visible(i) { 1.0 } else { 0.0 });
        }
        self.applied_open.set(None);
        if self.state.touched.get() {
            self.apply_state(tree);
        }
    }
}

/// The rows of a menu, with their pointer handlers.
fn build_rows(tree: &mut Tree, input: &mut InputManager, env: &Env, items: NodeId, labels: &[String], collection: bool, state: &Rc<DropState>) -> Vec<RowParts> {
    let n = labels.len();
    state.set_labels(labels);
    let mut rows = Vec::with_capacity(n);
    for (i, label) in labels.iter().enumerate() {
        let parts = menu_item(tree, input, env, items, label, collection, i == 0, i + 1 == n);
        tree.set_input(parts.row, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        let st = state.clone();
        input.set_handler(
            parts.row,
            Box::new(move |_tree, ctx, ev| match &ev.kind {
                EventKind::Hover => {
                    st.row_hover(i);
                    false
                }
                EventKind::HoverLost => {
                    st.row_hover_lost(i);
                    false
                }
                EventKind::Click { button: MouseButton::Left, .. } => {
                    if st.is_disabled(i) {
                        return true;
                    }
                    if st.row_click(i) {
                        ctx.report("sample", "UI/select", &[]);
                    }
                    true
                }
                _ => false,
            }),
        );
        // lazer: `NoFocusChangeIconButton.Action = addOrRemove` (`ChangeFocusOnClick => false`): a click on a real
        // collection row's +/- button toggles the selected beatmap there and does not choose the row (the button
        // handles the click, so it never reaches the row). Row 0 ("All beatmaps") and the last ("Manage...") have
        // no collection in lazer, so their buttons stay inert.
        if collection && i >= 1 && i + 1 < n
            && let Some(btn) = parts.toggle_button
        {
            tree.set_input(btn, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
            let st = state.clone();
            input.set_handler(
                btn,
                Box::new(move |_tree, _ctx, ev| match &ev.kind {
                    EventKind::Click { button: MouseButton::Left, .. } => {
                        st.push_collection_toggle(i);
                        true
                    }
                    _ => false,
                }),
            );
        }
        rows.push(parts);
    }
    rows
}

#[allow(clippy::too_many_arguments)]
pub(super) fn sheared_dropdown(tree: &mut Tree, input: &mut InputManager, root: NodeId, env: &Env, type_name: &'static str, label: &str, value: &str, items: MenuItems) -> Dropdown {
    let p = env.provider;
    tree.set_type_name(root, type_name);
    rel(tree, root, Axes::X);
    tree.set_auto_size_axes(root, Axes::Y);
    let flow = tree.add(root, Kind::FillFlow);
    rel(tree, flow, Axes::X);
    tree.set_auto_size_axes(flow, Axes::Y);
    tree.set_direction(flow, FillDirection::Vertical);

    // ShearedDropdownHeader (Height 30: DropdownHeader)
    let header = named(tree, flow, "ShearedDropdownHeader");
    rel(tree, header, Axes::X);
    tree.set_height(header, 30.0);
    tree.set_shear(header, SHEAR);
    tree.set_corner_radius(header, BUTTON_CORNER_RADIUS);
    tree.set_masking(header, true);
    // Background
    let background = tree.add(header, Kind::Container);
    rel(tree, background, Axes::BOTH);
    centre_left(tree, background);
    tree.set_colour(background, col(p.background5()));
    let _ = fill_box(tree, background);
    // Foreground
    let foreground = tree.add(header, Kind::Container);
    rel(tree, foreground, Axes::X);
    tree.set_auto_size_axes(foreground, Axes::Y);
    centre_left(tree, foreground);
    let grid = tree.add(foreground, Kind::Grid);
    rel(tree, grid, Axes::X);
    tree.set_auto_size_axes(grid, Axes::Y);
    tree.set_grid_dimensions(grid, &[Dimension::AUTO_SIZE], &[Dimension::AUTO_SIZE, Dimension::DISTRIBUTED]);
    let label_container = tree.add_grid_cell(grid, 0, 0, Kind::Container);
    tree.change_child_depth(label_container, f32::MAX);
    tree.set_auto_size_axes(label_container, Axes::BOTH);
    tree.set_corner_radius(label_container, BUTTON_CORNER_RADIUS);
    tree.set_masking(label_container, true);
    let lb = fill_box(tree, label_container);
    tree.set_colour(lb, col(p.background3()));
    let label_text = text(tree, label_container, label, font(Typeface::Torus, 16.0, FontWeight::SemiBold));
    tree.set_margin(label_text, MarginPadding { left: 10.0, right: 10.0, top: 7.0, bottom: 7.0 });
    tree.set_shear(label_text, v2(-SHEAR.x, 0.0));
    let value_container = tree.add_grid_cell(grid, 0, 1, Kind::Container);
    centre_left(tree, value_container);
    tree.set_relative_size_axes(value_container, Axes::X);
    tree.set_auto_size_axes(value_container, Axes::Y);
    tree.set_padding(value_container, MarginPadding { left: 10.0, right: 10.0, ..MarginPadding::default() });
    tree.set_shear(value_container, v2(-SHEAR.x, 0.0));
    let value_text = text(tree, value_container, value, font(Typeface::Torus, 16.0, FontWeight::Regular));
    centre_left(tree, value_text);
    tree.set_relative_size_axes(value_text, Axes::X);
    tree.set_type_name(value_text, "TruncatingSpriteText");
    tree.set_truncate(value_text, true);
    tree.set_padding(value_text, MarginPadding { right: 15.0, ..MarginPadding::default() });
    let chevron = sprite_icon(tree, value_container, env.glyphs.chevron_down.clone(), 10.0);
    tree.set_anchor(chevron, Anchor::CENTRE_RIGHT);
    tree.set_origin(chevron, Anchor::CENTRE_RIGHT);
    tree.set_position(chevron, v2(0.0, 1.0));

    // ShearedDropdownSearchBar (hidden, always present)
    let search_bar = named(tree, header, "ShearedDropdownSearchBar");
    rel(tree, search_bar, Axes::BOTH);
    tree.set_alpha(search_bar, 0.0);
    tree.set_always_present(search_bar, true);
    let tbroot = tree.add(search_bar, Kind::Container);
    tree.set_type_name(tbroot, "DropdownSearchTextBox");
    tree.set_masking(tbroot, true);
    tree.set_corner_radius(tbroot, 5.0);
    rel(tree, tbroot, Axes::BOTH);
    let mut search = TextBoxView::build(
        tree,
        tbroot,
        TextBoxCfg {
            font: font(Typeface::Torus, 16.0, FontWeight::Regular),
            font_size: 16.0,
            background: p.background5(),
            background_focused: p.background5(),
            selection_colour: p.background1(),
            commit_colour: p.highlight1(),
            placeholder_text: String::new(),
            placeholder_font: font(Typeface::Torus, 16.0, FontWeight::Regular),
            placeholder_colour: p.foreground1(),
            placeholder_margin: 0.0,
            placeholder_type: None,
            placeholder_tween: false,
            focused: false,
            text_shear: -SHEAR.x,
            caret_start_width: 0.0,
        },
    );
    // the dropdown menu owns the focus while open (`Menu.OnFocusLost` closes it): this box does not take the input manager's focus itself
    search.set_sync_input_focus(false);
    tree.set_alpha(search.placeholder, 0.0);
    // the menu's text box has not been focused yet: its caret's beat container has not run `LoadComplete`
    search.set_unloaded_caret(tree);
    let click = named(tree, header, "ClickHandler");
    rel(tree, click, Axes::BOTH);
    add_hover_sounds(tree, input, header, HoverSampleSet::Default, true, env.hover_playback.clone(), Rc::new(Cell::new(true)));
    let state = Rc::new(DropState::default());
    state.report_samples.set(true);
    let hovered = Rc::new(Cell::new(false));
    // the header opens and closes the menu
    tree.set_input(click, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    {
        let st = state.clone();
        let hovered = hovered.clone();
        input.set_handler(
            click,
            Box::new(move |_tree, ctx, ev| match &ev.kind {
                // ShearedDropdownHeader.OnHover / OnHoverLost: `updateColour` (the colour follows in `apply_state`); neither handles the event
                EventKind::Hover => {
                    hovered.set(true);
                    false
                }
                EventKind::HoverLost => {
                    hovered.set(false);
                    false
                }
                EventKind::Click { button: MouseButton::Left, .. } => {
                    st.toggle();
                    ctx.report("sample", "UI/default-select", &[]);
                    // `OsuDropdownMenu.AnimateOpen` / `AnimateClose`
                    for name in st.take_samples() {
                        SamplePlay::new(name).report(ctx);
                    }
                    true
                }
                _ => false,
            }),
        );
    }
    // a click elsewhere takes the focus and closes the menu (`Menu.OnFocusLost`)
    tree.set_input(root, InputProps { handle_positional_input: true, accepts_focus: true, ..InputProps::DEFAULT });
    {
        let st = state.clone();
        input.set_handler(
            root,
            Box::new(move |_tree, ctx, ev| {
                if matches!(ev.kind, EventKind::FocusLost { .. }) {
                    st.close();
                    for name in st.take_samples() {
                        SamplePlay::new(name).report(ctx);
                    }
                }
                false
            }),
        );
    }

    // ShearedDropdownMenu: closed
    let (menu, menu_items, menu_scroll, scroll, rows, labels, collection_rows) = match items {
        MenuItems::Sheared(rows, flow_height) | MenuItems::Collection(rows, flow_height) => {
            // lazer: the menu of a dropdown whose items were set before it loaded holds its item rows
            let parts = super::menu::build_menu(tree, flow, "ShearedDropdownMenu", "SearchableItemsFlow", p.background5(), 5.0, false);
            // the ported scroll container takes the static one's place (the wheel scrolls a menu taller than its `MaxHeight`)
            let (scroll, items_flow) = swap_in_scroll(tree, input, &parts);
            {
                let drag = scroll.handle.clone();
                input.set_handler(
                    scroll.root,
                    Box::new(move |tree, _ctx, ev| match ev.kind {
                        EventKind::Scroll { delta, precise } => drag.wheel(delta, precise),
                        _ => drag.handle(tree, ev),
                    }),
                );
            }
            let parts = MenuParts { items: items_flow, scroll_content: scroll.content, ..parts };
            tree.set_padding(parts.items, MarginPadding { left: 5.0, right: 5.0, top: 5.0, bottom: 5.0 });
            let collection = matches!(items, MenuItems::Collection(..));
            let labels: Vec<String> = rows.iter().map(|s| s.to_string()).collect();
            let built = build_rows(tree, input, env, parts.items, &labels, collection, &state);
            // The menu is hidden before its first update lays out more than the first row: the flow and its scroll content are one row plus the padding
            // high and the other rows keep the position they were added at.
            // shortcut: fixed heights instead of the layout that the hidden menu never runs, when the menu can open it lays out as usual
            for n in [parts.items, parts.scroll_content] {
                tree.set_auto_size_axes(n, Axes::NONE);
                tree.set_height(n, flow_height);
            }
            (parts.menu, parts.items, parts.scroll_content, scroll, built, labels, collection)
        }
    };
    rel(tree, menu, Axes::X);
    tree.set_height(menu, 0.0);
    tree.set_shear(menu, SHEAR);
    tree.set_padding(menu, MarginPadding { left: -6.0, right: 6.0, ..MarginPadding::default() });
    // ShearedDropdownMenu: Margin = new MarginPadding { Top = 5f }
    tree.set_margin(menu, MarginPadding { top: 5.0, ..MarginPadding::default() });
    tree.set_alpha(menu, 0.0);
    if type_name == "CollectionDropdown" {
        tree.set_type_name(menu, "ShearedCollectionDropdownMenu");
    }
    Dropdown {
        value_text,
        label_container,
        background,
        search_bar,
        search: RefCell::new(search),
        pending: RefCell::new(Pending::default()),
        now: Cell::new(0.0),
        confirm_last: Cell::new(f64::MIN),
        search_visible: Cell::new(false),
        hovered,
        header_applied: Cell::new((false, false)),
        focused_once: Cell::new(false),
        menu,
        items: menu_items,
        scroll_content: menu_scroll,
        scroll: RefCell::new(scroll),
        scroll_row: Cell::new(None),
        collection_in: RefCell::new(Vec::new()),
        chevron,
        was_opened: Cell::new(false),
        max_height: 200.0,
        rows,
        labels,
        collection_rows,
        state,
        applied_open: Cell::new(None),
        shown_text: RefCell::new(String::new()),
    }
}

/// lazer: ShearedDropdownMenu.ShearedMenuItem (a `DrawableOsuDropdownMenuItem` with its foreground sheared back); `collection` is
/// CollectionDropdown's `DrawableCollectionMenuItem`, which adds the `NoFocusChangeIconButton` (shown on the last row, "Manage collections...").
#[allow(clippy::too_many_arguments)]
fn menu_item(tree: &mut Tree, input: &mut InputManager, env: &Env, parent: NodeId, label: &str, collection: bool, first: bool, last: bool) -> RowParts {
    let p = env.provider;
    let row = named(tree, parent, if collection { "DrawableCollectionMenuItem" } else { "ShearedMenuItem" });
    rel(tree, row, Axes::X);
    tree.set_height(row, 20.0);
    tree.set_masking(row, true);
    tree.set_corner_radius(row, 5.0);
    let bg = fill_box(tree, row);
    tree.set_colour(bg, col(p.background3()));
    tree.set_alpha(bg, if first && !collection { 1.0 } else { 0.0 });
    let fg = tree.add(row, Kind::Container);
    rel(tree, fg, Axes::X);
    tree.set_height(fg, 20.0);
    tree.set_padding(fg, MarginPadding { left: 2.0, right: 2.0, top: 2.0, bottom: 2.0 });
    tree.set_shear(fg, v2(-SHEAR.x, 0.0));
    let content = named(tree, fg, "Content");
    rel(tree, content, Axes::X);
    tree.set_height(content, 16.0);
    let icon = sprite_icon(tree, content, None, 8.0);
    centre_left(tree, icon);
    tree.set_position(icon, v2(-3.0, 1.0));
    tree.set_alpha(icon, 0.0);
    tree.set_colour(icon, col(p.background5()));
    let t = text(tree, content, label, font(Typeface::Torus, 16.0, FontWeight::Regular));
    tree.set_type_name(t, "TruncatingSpriteText");
    centre_left(tree, t);
    rel(tree, t, Axes::X);
    tree.set_truncate(t, true);
    add_hover_sounds(tree, input, row, HoverSampleSet::Default, false, env.hover_playback.clone(), Rc::new(Cell::new(true)));
    let (toggle_button, toggle_glyph) = if collection {
        // NoFocusChangeIconButton (IconButton): 30 x 30 at 0.65 scale, the foreground's shear undone. Its plus/minus
        // glyph and visibility follow the selected beatmap (`updateButtonVisibility`); hidden until then.
        let btn = named(tree, row, "NoFocusChangeIconButton");
        tree.set_size(btn, v2(30.0, 30.0));
        tree.set_anchor(btn, Anchor::CENTRE_RIGHT);
        tree.set_origin(btn, Anchor::CENTRE_RIGHT);
        tree.set_position(btn, v2(-10.0, 0.0));
        tree.set_scale(btn, v2(0.65, 0.65));
        tree.set_shear(btn, v2(-SHEAR.x, 0.0));
        // lazer's closed menu, as its dump shows: the last row's button is still at alpha 1 (its item's
        // `LoadComplete` never hid it: `updateButtonVisibility` sets 0 only for a null collection, and the manage
        // item's drawable is never loaded while the menu stays closed); the other rows start hidden and the
        // collection rows follow the selected beatmap from there
        tree.set_alpha(btn, if last { 1.0 } else { 0.0 });
        add_hover_sounds(tree, input, btn, HoverSampleSet::Default, true, env.hover_playback.clone(), Rc::new(Cell::new(true)));
        let holder = tree.add(btn, Kind::Container);
        rel(tree, holder, Axes::BOTH);
        let chip = tree.add(holder, Kind::Container);
        centre(tree, chip);
        rel(tree, chip, Axes::BOTH);
        tree.set_masking(chip, true);
        tree.set_corner_radius(chip, 10.0);
        tree.set_corner_exponent(chip, 2.5);
        tree.set_edge_effect(chip, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 5.0, roundness: 0.0, offset: v2(0.0, 0.0), colour: Color4::new(0.0, 0.0, 0.0, 0.04), hollow: false });
        let hover = fill_box(tree, chip);
        tree.set_colour(hover, col(white_a(0.1)));
        tree.set_alpha(hover, 0.0);
        let glyph = sprite_icon(tree, chip, env.glyphs.plus_square.clone(), 18.0);
        centre(tree, glyph);
        (Some(btn), Some(glyph))
    } else {
        (None, None)
    };
    let _ = last;
    RowParts { row, highlight: bg, text: t, toggle_button, toggle_glyph }
}

/// A grid cell's content whose own row is a relative-axes widget.
fn cell(tree: &mut Tree, grid: NodeId, col_i: usize, kind: Kind) -> NodeId {
    tree.add_grid_cell(grid, 0, col_i, kind)
}

/// lazer: ShearedNub
#[allow(dead_code)]
struct Nub {
    root: NodeId,
    /// `ShearedNub.main`: the coloured, glowing body
    main: NodeId,
    text: NodeId,
}

fn sheared_nub(tree: &mut Tree, parent: NodeId, accent: Color4, label: &str, text_colour: Color4) -> Nub {
    let root = named(tree, parent, "ShearedNub");
    tree.set_size(root, v2(NUB_WIDTH, NUB_HEIGHT));
    tree.set_origin(root, Anchor::TOP_CENTRE);
    tree.set_relative_position_axes(root, Axes::X);
    let shadow = tree.add(root, Kind::Container);
    rel(tree, shadow, Axes::BOTH);
    tree.set_shear(shadow, SHEAR);
    tree.set_masking(shadow, true);
    tree.set_corner_radius(shadow, NUB_CORNER_RADIUS);
    tree.set_edge_effect(shadow, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 20.0, roundness: 0.0, offset: v2(0.0, 0.0), colour: black_a(0.2), hollow: false });
    let sb = fill_box(tree, shadow);
    tree.set_alpha(sb, 0.0);
    tree.set_always_present(sb, true);
    let main = tree.add(root, Kind::Container);
    rel(tree, main, Axes::BOTH);
    tree.set_anchor(main, Anchor::TOP_CENTRE);
    tree.set_origin(main, Anchor::TOP_CENTRE);
    tree.set_shear(main, SHEAR);
    tree.set_colour(main, col(accent));
    tree.set_border_colour(main, col(Color4::new(1.0, 1.0, 1.0, 1.0)));
    tree.set_border_thickness(main, 8.5);
    tree.set_masking(main, true);
    tree.set_corner_radius(main, NUB_CORNER_RADIUS);
    tree.set_edge_effect(main, EdgeEffect { kind: EdgeEffectType::Glow, radius: 8.0, roundness: 4.0, offset: v2(0.0, 0.0), colour: { let h = super::theme::OverlayColourProvider::BLUE.highlight1(); Color4::new(h.r, h.g, h.b, 0.0) }, hollow: false });
    // Current = true: the fill is shown
    let fb = fill_box(tree, main);
    tree.set_always_present(fb, true);
    let t = text(tree, root, label, font(Typeface::Torus, 16.0, FontWeight::SemiBold));
    centre(tree, t);
    tree.set_use_full_glyph_height(t, false);
    tree.set_position(t, v2(-3.0, 0.0));
    tree.set_colour(t, col(text_colour));
    Nub { root, main, text: t }
}

/// lazer: DifficultyBoundSliderBar.UpdateDisplay: the nub's accent, its glowing accent and its text colour for `value`.
fn nub_colours(value: f64, is_upper: bool, is_default: bool) -> (Color4, Color4, Color4) {
    let gray4 = hex_colour("444444");
    // lazer: FilterControl.DifficultyRangeSlider.cs spectrum skips the grey unrated stop.
    let mut nub = super::theme::for_star_difficulty(value.max(0.1));
    // Handle edge case colors for color harmony
    if (7.5..8.0).contains(&value) {
        nub = osu_ui::colour::lerp_color4(value, nub, gray4, 7.5, 8.0, |x| x);
    } else if value >= 8.0 {
        nub = gray4;
    }
    // Except for infinity, which should be white: OsuColour.ForegroundTextColourFor
    let text = if is_default && is_upper {
        let brightness = 0.299 * nub.r + 0.587 * nub.g + 0.114 * nub.b;
        let g = if brightness > 0.5 { 0.2 } else { 0.9 };
        Color4::new(g, g, g, 1.0)
    } else {
        super::theme::for_star_difficulty_text(value)
    };
    // Nub.GlowingAccentColour = nubColour.Lighten(0.1f)
    (nub, crate::colour::multiply(nub, 1.1), text)
}

#[test]
fn zero_star_filter_uses_the_blue_endpoint_without_recolouring_unrated_maps() {
    assert_eq!(nub_colours(0.0, false, true).0, hex_colour("4290fb"));
    assert_eq!(nub_colours(0.05, false, false).0, hex_colour("4290fb"));
    assert_eq!(nub_colours(1.25, false, false).0, hex_colour("4fc0ff"));
    assert_eq!(super::theme::for_star_difficulty(0.0), hex_colour("aaaaaa"));
}

/// lazer: DifficultyBoundSliderBar.UpdateDisplay + ShearedNub.updateDisplay: the nub takes the colour of its value and glows while the bar is
/// hovered or dragged.
fn update_nub(tree: &mut Tree, bar: &BoundSlider, value: f64, is_upper: bool, is_default: bool, glowing: bool) {
    update_nub_ids(tree, &BarIds::of(bar), value, is_upper, is_default, glowing);
}

/// The nodes `update_nub` acts on (the handler of the slider keeps these; the sliders themselves stay with the control).
#[derive(Clone, Copy)]
struct BarIds {
    label: NodeId,
    nub_main: NodeId,
}

impl BarIds {
    fn of(b: &BoundSlider) -> BarIds {
        BarIds { label: b.label, nub_main: b.nub_main }
    }
}

fn update_nub_ids(tree: &mut Tree, bar: &BarIds, value: f64, is_upper: bool, is_default: bool, glowing: bool) {
    let (accent, glowing_accent, text) = nub_colours(value, is_upper, is_default);
    tree.set_colour(bar.label, col(text));
    let glow = super::theme::OverlayColourProvider::BLUE.highlight1();
    let glow_with = |a: f32| Color4::new(glow.r, glow.g, glow.b, a);
    let main = bar.nub_main;
    if glowing {
        let s = tree.apply_op(main, Op::FadeColour { colour: col(crate::colour::multiply(glowing_accent, 1.1)), duration: 40.0, easing: Easing::OutQuint });
        let s = tree.seq_then(s, 0.0);
        tree.seq_append_op(s, Op::FadeColour { colour: col(glowing_accent), duration: 800.0, easing: Easing::OutQuint });
        let s = tree.apply_op(main, Op::FadeEdgeEffectColourTo { colour: Color4::new(1.0, 1.0, 1.0, 0.1), duration: 40.0, easing: Easing::OutQuint });
        let s = tree.seq_then(s, 0.0);
        tree.seq_append_op(s, Op::FadeEdgeEffectColourTo { colour: glow_with(0.1), duration: 800.0, easing: Easing::OutQuint });
    } else {
        tree.apply_op(main, Op::FadeEdgeEffectColourTo { colour: glow_with(0.0), duration: 800.0, easing: Easing::OutQuint });
        tree.apply_op(main, Op::FadeColour { colour: col(accent), duration: 800.0, easing: Easing::OutQuint });
    }
}

/// lazer: ShearedSliderBar / DifficultyBoundSliderBar
struct BoundSlider {
    root: NodeId,
    left_box: NodeId,
    right_box: NodeId,
    nub: NodeId,
    label: NodeId,
    nub_container: NodeId,
    /// `ShearedNub.main` (the node `FadeColour` and `FadeEdgeEffectTo` of `ShearedNub.updateDisplay` act on)
    nub_main: NodeId,
}

#[allow(clippy::too_many_arguments)]
fn bound_slider(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &Env, is_upper: bool, nub_accent: Color4, label: &str, label_colour: Color4) -> BoundSlider {
    let root = named(tree, parent, "DifficultyBoundSliderBar");
    rel(tree, root, Axes::X);
    tree.set_height(root, NUB_HEIGHT);
    tree.set_shear(root, SHEAR);
    let main = tree.add(root, Kind::Container);
    rel(tree, main, Axes::BOTH);
    centre_left(tree, main);
    tree.set_masking(main, true);
    tree.set_corner_radius(main, 5.0);
    let grey = Color4::new(0.4, 0.4, 0.4, 0.2);
    let dark = Color4::new(0.05, 0.05, 0.05, 0.7);
    let mk = |tree: &mut Tree, left: bool, c: Color4| {
        let b = tree.add(main, Kind::Box);
        tree.set_relative_size_axes(b, Axes::Y);
        tree.set_height(b, 1.0);
        tree.set_edge_smoothness(b, v2(0.0, 0.5));
        let a = if left { Anchor::CENTRE_LEFT } else { Anchor::CENTRE_RIGHT };
        tree.set_anchor(b, a);
        tree.set_origin(b, a);
        tree.set_colour(b, col(c));
        b
    };
    let left_box = mk(tree, true, if is_upper { grey } else { dark });
    let right_box = mk(tree, false, if is_upper { dark } else { grey });
    let nub_container = tree.add(root, Kind::Container);
    rel(tree, nub_container, Axes::BOTH);
    tree.set_shear(nub_container, v2(-SHEAR.x, 0.0));
    let nub = sheared_nub(tree, nub_container, nub_accent, label, label_colour);
    add_hover_sounds(tree, input, root, HoverSampleSet::Default, true, env.hover_playback.clone(), Rc::new(Cell::new(true)));
    BoundSlider { root, left_box, right_box, nub: nub.root, label: nub.text, nub_container, nub_main: nub.main }
}

/// lazer: FilterControl.DifficultyRangeSlider
struct RangeSlider {
    root: NodeId,
    lower: BoundSlider,
    upper: BoundSlider,
    border_container: NodeId,
    slider_container: NodeId,
    pending_bound: Rc<Cell<Option<(bool, f64)>>>,
    current_bounds: Rc<Cell<(f64, f64)>>,
    /// `ShearedNub.Glowing` of the lower and the upper nub: its bar is hovered or dragged
    glow: Rc<[Cell<bool>; 2]>,
}

fn range_slider(tree: &mut Tree, input: &mut InputManager, root: NodeId, env: &Env) -> RangeSlider {
    let p = env.provider;
    tree.set_type_name(root, "DifficultyRangeSlider");
    rel(tree, root, Axes::X);
    tree.set_height(root, NUB_HEIGHT);
    let grid = tree.add(root, Kind::Grid);
    rel(tree, grid, Axes::BOTH);
    tree.set_grid_dimensions(grid, &[], &[Dimension::AUTO_SIZE, Dimension::DISTRIBUTED]);
    let label_cell = tree.add_grid_cell(grid, 0, 0, Kind::Container);
    tree.set_auto_size_axes(label_cell, Axes::X);
    tree.set_relative_size_axes(label_cell, Axes::Y);
    tree.set_height(label_cell, 1.0);
    tree.set_masking(label_cell, true);
    tree.set_corner_radius(label_cell, 5.0);
    tree.set_shear(label_cell, SHEAR);
    let lb = fill_box(tree, label_cell);
    tree.set_colour(lb, col(p.background3()));
    let lt = text(tree, label_cell, "Star Rating", font(Typeface::Torus, 16.0, FontWeight::SemiBold));
    centre(tree, lt);
    tree.set_shear(lt, v2(-SHEAR.x, 0.0));
    tree.set_margin(lt, MarginPadding { left: 12.0, right: 12.0, top: 5.0, bottom: 5.0 });

    let slider_container = tree.add_grid_cell(grid, 0, 1, Kind::Container);
    rel(tree, slider_container, Axes::BOTH);
    tree.set_padding(slider_container, MarginPadding { left: -10.0, ..MarginPadding::default() });

    // the spectrum (Depth 1, added with SliderContainer.AddRange: it sorts after the sliders)
    let spectrum = tree.add(slider_container, Kind::Container);
    rel(tree, spectrum, Axes::BOTH);
    tree.set_shear(spectrum, SHEAR);
    tree.set_corner_radius(spectrum, 5.0);
    tree.set_masking(spectrum, true);
    const STOPS: [(f32, &str); 13] = [
        (0.0, "4290FB"),
        (0.1, "4290FB"),
        (1.25, "4FC0FF"),
        (2.0, "4FFFD5"),
        (2.5, "7CFF4F"),
        (3.3, "F6F05C"),
        (4.2, "FF8068"),
        (4.9, "FF4E6F"),
        (5.8, "C645B8"),
        (6.7, "6563DE"),
        (7.7, "18158E"),
        (9.0, "000000"),
        (10.0, "000000"),
    ];
    for w in STOPS.windows(2) {
        let b = fill_box(tree, spectrum);
        tree.set_relative_position_axes(b, Axes::X);
        tree.set_position(b, v2(w[0].0 / 10.0, 0.0));
        tree.set_width(b, (w[1].0 - w[0].0) / 10.0);
        tree.set_colour(b, super::ui::gradient_h(hex_colour(w[0].1), hex_colour(w[1].1)));
    }

    // UpperBoundSlider, LowerBoundSlider, then the nub proxies
    let upper_accent = Color4::new(0x44 as f32 / 255.0, 0x44 as f32 / 255.0, 0x44 as f32 / 255.0, 1.0);
    let upper = bound_slider(tree, input, slider_container, env, true, upper_accent, "\u{221e}", Color4::new(0.9, 0.9, 0.9, 1.0));
    let lower = bound_slider(tree, input, slider_container, env, false, hex_colour("4290FB"), "0.0", black_a(0.75));
    for n in ["ProxyDrawable", "ProxyDrawable"] {
        let proxy = tree.add(slider_container, Kind::Container);
        tree.set_type_name(proxy, n);
        tree.set_alpha(proxy, 0.0);
    }
    // the border of the selected range (Depth -1)
    let border_container = tree.add(slider_container, Kind::Container);
    rel(tree, border_container, Axes::BOTH);
    tree.set_relative_position_axes(border_container, Axes::X);
    let inner = tree.add(border_container, Kind::Container);
    rel(tree, inner, Axes::BOTH);
    tree.set_border_colour(inner, col(p.highlight1()));
    tree.set_border_thickness(inner, 2.0);
    tree.set_masking(inner, true);
    tree.set_shear(inner, SHEAR);
    tree.set_corner_radius(inner, 5.0);
    let ib = fill_box(tree, inner);
    tree.set_colour(ib, col(Color4::new(1.0, 1.0, 1.0, 0.0)));
    tree.change_child_depth(spectrum, 1.0);
    tree.change_child_depth(border_container, -1.0);
    // lazer: ShearedRangeSlider.cs ScreenSpaceHalfwayPoint / BoundSliderBar.ReceivePositionalInputAt,
    // ShearedSliderBar.cs ShouldHandleAsRelativeDrag, osu-framework SliderBar.cs handleMouseInput
    let pending_bound = Rc::new(Cell::new(None));
    let pending = Rc::clone(&pending_bound);
    let current_bounds = Rc::new(Cell::new((STARS_MINIMUM, STARS_MAXIMUM)));
    let bounds_ref = Rc::clone(&current_bounds);
    let (lower_root, upper_root) = (lower.root, upper.root);
    let (lower_nub, upper_nub) = (lower.nub, upper.nub);
    let glow: Rc<[Cell<bool>; 2]> = Rc::new([Cell::new(false), Cell::new(false)]);
    let glow_ref = Rc::clone(&glow);
    let dragging: Cell<Option<bool>> = Cell::new(None);
    let (lower_bar, upper_bar) = (BarIds::of(&lower), BarIds::of(&upper));
    let active_upper = Cell::new(false);
    let handle_click = Cell::new(false);
    let relative_at_mouse_down: Cell<Option<f32>> = Cell::new(None);
    let apply = move |tree: &Tree, is_upper: bool, mouse_pos: Vec2, down_pos: Option<Vec2>, rel_down: Option<f32>| {
        let bound_root = if is_upper { upper_root } else { lower_root };
        let range_padding = NUB_WIDTH / 2.0;
        let usable = tree.draw_size(bound_root).x - NUB_WIDTH;
        if usable <= 0.0 {
            return;
        }
        let local_x = tree.to_local_space(bound_root, mouse_pos).x;
        let amt = if let (Some(rel), Some(d)) = (rel_down, down_pos) {
            let down_x = tree.to_local_space(bound_root, d).x;
            rel + (local_x - down_x) / usable
        } else {
            (local_x - range_padding) / usable
        };
        let max = if is_upper { STARS_MAXIMUM } else { STARS_LOWER_MAXIMUM };
        let raw = STARS_MINIMUM + (max - STARS_MINIMUM) * f64::from(amt.clamp(0.0, 1.0));
        let value = (raw * 10.0).round() / 10.0;
        pending.set(Some((is_upper, value)));
    };
    tree.set_input(slider_container, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    // lazer: ShearedSliderBar.updateGlow: `Nub.Glowing = IsHovered || IsDragged`; a bar receives the pointer on its own side of the halfway point
    let bounds_glow = Rc::clone(&current_bounds);
    let update_glow = move |tree: &mut Tree, hovered: Option<bool>, dragged: Option<bool>| {
        let (lo, hi) = bounds_glow.get();
        for (i, is_upper) in [(0, false), (1, true)] {
            let want = hovered == Some(is_upper) || dragged == Some(is_upper);
            if glow_ref[i].get() != want {
                glow_ref[i].set(want);
                let (bar, value) = if is_upper { (&upper_bar, hi) } else { (&lower_bar, lo) };
                update_nub_ids(tree, bar, value, is_upper, is_upper && value == STARS_MAXIMUM, want);
            }
        }
    };
    let side_of = move |tree: &Tree, pos: Vec2| {
        let lower_x = tree.to_screen_space(lower_nub, Vec2::ZERO).x;
        let upper_x = tree.to_screen_space(upper_nub, Vec2::ZERO).x;
        pos.x > (lower_x + upper_x) / 2.0
    };
    input.set_handler(slider_container, Box::new(move |tree, _, event| match &event.kind {
        EventKind::MouseMove { .. } | EventKind::Hover => {
            let side = side_of(tree, event.mouse_position);
            update_glow(tree, Some(side), dragging.get());
            false
        }
        EventKind::HoverLost => {
            update_glow(tree, None, dragging.get());
            false
        }
        EventKind::DragEnd { button: MouseButton::Left, .. } => {
            dragging.set(None);
            let side = side_of(tree, event.mouse_position);
            update_glow(tree, Some(side), None);
            false
        }
        EventKind::MouseDown { button: MouseButton::Left, .. } => {
            let lower_x = tree.to_screen_space(lower_nub, Vec2::ZERO).x;
            let upper_x = tree.to_screen_space(upper_nub, Vec2::ZERO).x;
            let is_upper = event.mouse_position.x > (lower_x + upper_x) / 2.0;
            active_upper.set(is_upper);
            let active_nub = if is_upper { upper_nub } else { lower_nub };
            if tree.receive_positional_input_at(active_nub, event.mouse_position) {
                let (lo, hi) = bounds_ref.get();
                let norm = if is_upper {
                    ((hi - STARS_MINIMUM) / (STARS_MAXIMUM - STARS_MINIMUM)) as f32
                } else {
                    ((lo - STARS_MINIMUM) / (STARS_LOWER_MAXIMUM - STARS_MINIMUM)) as f32
                };
                relative_at_mouse_down.set(Some(norm));
                handle_click.set(false);
            } else {
                relative_at_mouse_down.set(None);
                handle_click.set(true);
            }
            true
        }
        EventKind::Click { button: MouseButton::Left, .. } => {
            if handle_click.get() {
                apply(tree, active_upper.get(), event.mouse_position, None, None);
            }
            true
        }
        EventKind::DragStart { button: MouseButton::Left, down_position } => {
            if let Some(d) = down_position {
                let diff = *d - event.mouse_position;
                if diff.x.abs() < diff.y.abs() {
                    handle_click.set(false);
                    return false;
                }
            }
            apply(tree, active_upper.get(), event.mouse_position, *down_position, relative_at_mouse_down.get());
            dragging.set(Some(active_upper.get()));
            update_glow(tree, Some(active_upper.get()), Some(active_upper.get()));
            true
        }
        EventKind::Drag { button: MouseButton::Left, down_position, .. } => {
            apply(tree, active_upper.get(), event.mouse_position, *down_position, relative_at_mouse_down.get());
            true
        }
        _ => false,
    }));
    RangeSlider { root, lower, upper, border_container, slider_container, pending_bound, current_bounds, glow }
}

/// lazer: ScopedBeatmapSetDisplay: hidden while no set is scoped (the offline song select never scopes one here).
fn scoped_beatmap_set_display(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &Env) -> NodeId {
    let p = env.provider;
    let root = named(tree, parent, "ScopedBeatmapSetDisplay");
    rel(tree, root, Axes::X);
    tree.set_height(root, 0.0);
    tree.set_masking(root, true);
    tree.set_corner_radius(root, 8.0);
    add_hover_sounds(tree, input, root, HoverSampleSet::Default, true, env.hover_playback.clone(), Rc::new(Cell::new(true)));
    let content = tree.add(root, Kind::Container);
    rel(tree, content, Axes::X);
    tree.set_height(content, 0.0);
    let bg = fill_box(tree, content);
    tree.set_colour(bg, col(p.highlight1()));
    let row = tree.add(content, Kind::Container);
    rel(tree, row, Axes::X);
    tree.set_height(row, 14.0);
    tree.set_padding(row, MarginPadding { top: 2.0, right: 6.0, bottom: 2.0, left: 6.0 });
    tree.set_shear(row, v2(-SHEAR.x, 0.0));
    let flow = tree.add_text_flow(row, "OsuTextFlowContainer");
    let fnode = flow.outer;
    centre_left(tree, fnode);
    rel(tree, fnode, Axes::X);
    tree.set_padding(fnode, MarginPadding { top: 5.0, right: 80.0, bottom: 5.0, left: 0.0 });
    tree.set_colour(fnode, col(p.background6()));
    let back_root = tree.add(row, Kind::Container);
    let back = sheared_button(tree, input, back_root, env, "Back", false, false);
    tree.set_anchor(back.root, Anchor::CENTRE_RIGHT);
    tree.set_origin(back.root, Anchor::CENTRE_RIGHT);
    tree.set_relative_size_axes(back.root, Axes::Y);
    tree.set_height(back.root, 1.0);
    tree.set_width(back.root, 80.0);
    let flash = fill_box(tree, content);
    tree.set_alpha(flash, 0.0);
    root
}

pub struct FilterControl {
    pub root: NodeId,
    /// the oracle's `CellContainer` of the dropdown row and the slider row are laid out by their grids
    /// `SongSelectSearchTextBox`: lazer's `OsuTextBox`, always focused unless a dropdown menu has the focus (`HoldFocus`)
    search: Rc<std::cell::RefCell<TextBoxView>>,
    /// the samples the search box played while typing, until `take_pending`
    pending: Pending,
    /// the clock, from the steps `update` was given
    now: f64,
    /// the modifier keys held (the text box's `PlatformAction`s)
    mods: KeyMods,
    status: NodeId,
    sort: SortMode,
    group: GroupMode,
    sort_text: NodeId,
    group_text: NodeId,
    show_converts: bool,
    provider: super::theme::OverlayColourProvider,
    toggle: ShearedButton,
    toggle_state: ToggleState,
    slider: RangeSlider,
    dropdowns: Vec<Dropdown>,
    lower: f64,
    upper: f64,
    dirty: bool,
    env: Env,
    /// the collections the dropdown lists, ordered by name (rows 1.. of the collection dropdown)
    collections: Vec<CollectionInfo>,
    /// the chosen collection (`None` is "All beatmaps")
    collection_selected: Option<usize>,
    collection_hashes: Option<Rc<std::collections::HashSet<String>>>,
    /// lazer: `OsuSetting.SongSelectCollectionFilter` (`""` for "All beatmaps", otherwise `BeatmapCollection.ID.ToString()`)
    config_collection_filter: String,
    collection_filter_dirty: bool,
    /// the user chose a sort mode in the dropdown since the last call (lazer's bound `SongSelectSortingMode`)
    sort_dirty: bool,
    /// the user chose a group mode in the dropdown since the last call (lazer's bound `SongSelectGroupMode`)
    group_dirty: bool,
    /// the selected beatmap's MD5 for the collection rows' +/- buttons (`DrawableCollectionMenuItem`'s bound beatmap)
    collection_beatmap_md5: Option<String>,
    /// collections whose membership the +/- buttons changed since the last call (handed to the app to save as its own)
    toggled_collections: Vec<CollectionInfo>,
    /// the user chose "Manage collections..." in the collection dropdown since the last call (lazer's
    /// `selectionChanged` rolls the selection back and shows the manage dialog instead)
    manage_requested: bool,
    star_bounds_dirty: bool,
    /// the user clicked the converts toggle since the last call (its new value is saved like the star bounds)
    show_converts_dirty: bool,
}

/// The rows of the sort dropdown, in the order the oracle lists them (the enum's order).
const SORT_ITEMS: &[&str] = &["Artist", "Author", "BPM", "Date Added", "Date Ranked", "Date Submitted", "Difficulty", "Last Played", "Length", "Source", "Title"];
const GROUP_ITEMS: &[&str] = &[
    "None", "Artist", "Author", "BPM", "Collections", "Date Added", "Date Ranked", "Difficulty", "Favourites", "Last Played", "Length", "My Maps", "Rank Achieved",
    "Ranked Status", "Source", "Title",
];

/// The sort mode of each row of `SORT_ITEMS`.
const SORT_MODES: [SortMode; 11] = [
    SortMode::Artist,
    SortMode::Author,
    SortMode::Bpm,
    SortMode::DateAdded,
    SortMode::DateRanked,
    SortMode::DateSubmitted,
    SortMode::Difficulty,
    SortMode::LastPlayed,
    SortMode::Length,
    SortMode::Source,
    SortMode::Title,
];

/// The group mode of each row of `GROUP_ITEMS`.
const GROUP_MODES: [GroupMode; 16] = [
    GroupMode::None,
    GroupMode::Artist,
    GroupMode::Author,
    GroupMode::Bpm,
    GroupMode::Collections,
    GroupMode::DateAdded,
    GroupMode::DateRanked,
    GroupMode::Difficulty,
    GroupMode::Favourites,
    GroupMode::LastPlayed,
    GroupMode::Length,
    GroupMode::MyMaps,
    GroupMode::RankAchieved,
    GroupMode::RankedStatus,
    GroupMode::Source,
    GroupMode::Title,
];

pub fn sort_label(m: SortMode) -> &'static str {
    // lazer: SortMode `[LocalisableDescription]` strings (SortStrings / SongSelectStrings)
    match m {
        SortMode::Artist => "Artist",
        SortMode::Author => "Author",
        SortMode::Bpm => "BPM",
        SortMode::DateAdded => "Date Added",
        SortMode::DateRanked => "Date Ranked",
        SortMode::DateSubmitted => "Date Submitted",
        SortMode::Difficulty => "Difficulty",
        SortMode::LastPlayed => "Last Played",
        SortMode::Length => "Length",
        SortMode::Source => "Source",
        SortMode::Title => "Title",
    }
}

pub fn group_label(m: GroupMode) -> &'static str {
    match m {
        GroupMode::None => "None",
        GroupMode::Artist => "Artist",
        GroupMode::Author => "Author",
        GroupMode::Bpm => "BPM",
        GroupMode::Collections => "Collections",
        GroupMode::DateAdded => "Date Added",
        GroupMode::DateRanked => "Date Ranked",
        GroupMode::Difficulty => "Difficulty",
        GroupMode::Favourites => "Favourites",
        GroupMode::LastPlayed => "Last Played",
        GroupMode::Length => "Length",
        GroupMode::MyMaps => "My Maps",
        GroupMode::RankAchieved => "Rank Achieved",
        GroupMode::RankedStatus => "Ranked Status",
        GroupMode::Source => "Source",
        GroupMode::Title => "Title",
        GroupMode::Variant => "Variant",
    }
}

impl FilterControl {
    pub fn build(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &Env) -> FilterControl {
        let p = env.provider;
        let root = named(tree, parent, "FilterControl");
        tree.set_anchor(root, Anchor::TOP_RIGHT);
        tree.set_origin(root, Anchor::TOP_RIGHT);
        tree.set_relative_size_axes(root, Axes::X);
        tree.set_width(root, 1.0);
        tree.set_auto_size_axes(root, Axes::Y);
        tree.set_shear(root, SHEAR);
        tree.set_margin(root, MarginPadding { top: -CORNER_RADIUS, right: -40.0, ..MarginPadding::default() });

        // the masked background
        let bg_container = super::ui::fill_container(tree, root);
        tree.set_corner_radius(bg_container, CORNER_RADIUS);
        tree.set_masking(bg_container, true);
        wedge_background(tree, bg_container, &p, true);

        // outer flow: [inner flow, scoped display], reversed
        let outer = tree.add(root, Kind::FillFlow);
        tree.set_type_name(outer, "ReverseChildIDFillFlowContainer");
        rel(tree, outer, Axes::X);
        tree.set_auto_size_axes(outer, Axes::Y);
        tree.set_direction(outer, FillDirection::Vertical);
        tree.set_padding(outer, MarginPadding { top: CORNER_RADIUS + 5.0, bottom: 2.0, right: 40.0, left: 2.0 });
        let inner = tree.add(outer, Kind::FillFlow);
        tree.set_type_name(inner, "ReverseChildIDFillFlowContainer");
        rel(tree, inner, Axes::X);
        tree.set_auto_size_axes(inner, Axes::Y);
        tree.set_direction(inner, FillDirection::Vertical);
        tree.set_spacing(inner, v2(0.0, 5.0));

        // the search box in a container sheared back
        let search_wrap = tree.add(inner, Kind::Container);
        rel(tree, search_wrap, Axes::X);
        tree.set_auto_size_axes(search_wrap, Axes::Y);
        tree.set_shear(search_wrap, v2(-SHEAR.x, 0.0));
        let sb = named(tree, search_wrap, "SongSelectSearchTextBox");
        rel(tree, sb, Axes::X);
        tree.set_height(sb, 54.0);
        tree.set_shear(sb, SHEAR);
        tree.set_masking(sb, true);
        tree.set_corner_radius(sb, BUTTON_CORNER_RADIUS);
        let sbb = fill_box(tree, sb);
        tree.set_colour(sbb, col(p.background3()));
        let sgrid = tree.add(sb, Kind::Grid);
        rel(tree, sgrid, Axes::BOTH);
        tree.set_grid_dimensions(sgrid, &[], &[Dimension::DISTRIBUTED, Dimension::with_mode(GridSizeMode::Absolute, 50.0)]);
        let tcell = cell(tree, sgrid, 0, Kind::Container);
        // the inner text box is the cell's content: build it as the cell's child instead
        tree.set_type_name(tcell, "InnerTextBox");
        tree.set_masking(tcell, true);
        let mut tb = TextBoxView::build(
            tree,
            tcell,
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
                text_shear: -SHEAR.x,
                caret_start_width: 0.0,
            },
        );
        // lazer: FilterControl.cs `SongSelectSearchTextBox { HoldFocus = true }`
        tb.set_hold_focus(true);
        tree.set_corner_radius(tcell, BUTTON_CORNER_RADIUS);
        rel(tree, tcell, Axes::BOTH);
        centre_left(tree, tcell);
        // the text box's mouse handling (`TextBox.OnMouseDown` / drag / double-click), on the cell it fills
        let tb_shared = Rc::new(RefCell::new(tb));
        tree.set_input(tcell, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        crate::text_box_view::install_mouse_handler(input, tcell, tb_shared.clone());
        // lazer: ShearedFilterTextBox: the status text under the text, the text container shortened by its height
        tree.set_height(tb_shared.borrow().text_container, 0.5 * (54.0 - 12.0) / 54.0);
        tree.set_margin(tb_shared.borrow().text_container, MarginPadding { bottom: 12.0, ..MarginPadding::default() });
        let status = text(tree, tb_shared.borrow().text_container, "", font(Typeface::Torus, 12.0, FontWeight::SemiBold));
        tree.set_anchor(status, Anchor::BOTTOM_LEFT);
        tree.set_origin(status, Anchor::TOP_LEFT);
        tree.set_margin(status, MarginPadding { top: 2.0, left: -1.0, ..MarginPadding::default() });
        tree.set_colour(status, col(hex_colour("ffcc22")));
        let icon = tree.add_grid_cell(sgrid, 0, 1, Kind::Sprite);
        osu_ui::icons::init_sprite_icon(tree, icon, env.glyphs.search.clone());
        tree.set_size(icon, v2(16.0, 16.0));
        centre(tree, icon);
        tree.set_shear(icon, v2(-SHEAR.x, 0.0));

        // the slider row
        let slider_grid = tree.add(inner, Kind::Grid);
        rel(tree, slider_grid, Axes::X);
        tree.set_auto_size_axes(slider_grid, Axes::Y);
        tree.set_shear(slider_grid, v2(-SHEAR.x, 0.0));
        tree.set_grid_dimensions(slider_grid, &[Dimension::AUTO_SIZE], &[Dimension::DISTRIBUTED, Dimension::with_mode(GridSizeMode::Absolute, 0.0), Dimension::AUTO_SIZE]);
        let sc = tree.add_grid_cell(slider_grid, 0, 0, Kind::Container);
        let slider = range_slider(tree, input, sc, env);
        let _e = tree.add_grid_cell(slider_grid, 0, 1, Kind::Container);
        tree.set_type_name(_e, "EmptyDrawable");
        let tc = tree.add_grid_cell(slider_grid, 0, 2, Kind::Container);
        let toggle = sheared_button(tree, input, tc, env, "Show converts", true, true);
        centre(tree, toggle.root);
        tree.set_auto_size_axes(toggle.root, Axes::X);
        tree.set_height(toggle.root, 30.0);
        tree.set_relative_size_axes(toggle.content, Axes::Y);
        tree.set_auto_size_axes(toggle.content, Axes::X);
        let _ = toggle.text;
        let toggle_state = toggle.bind_toggle(tree, input, true);

        // the dropdown row
        let dd_grid = tree.add(inner, Kind::Grid);
        rel(tree, dd_grid, Axes::X);
        tree.set_height(dd_grid, 30.0);
        tree.set_shear(dd_grid, v2(-SHEAR.x, 0.0));
        tree.set_grid_dimensions(
            dd_grid,
            &[Dimension::AUTO_SIZE],
            &[
                Dimension::new(GridSizeMode::Distributed, 0.0, 0.0, 180.0),
                Dimension::with_mode(GridSizeMode::Absolute, 5.0),
                Dimension::new(GridSizeMode::Distributed, 0.0, 0.0, 180.0),
                Dimension::with_mode(GridSizeMode::Absolute, 5.0),
                Dimension::DISTRIBUTED,
                Dimension::AUTO_SIZE,
            ],
        );
        let c0 = tree.add_grid_cell(dd_grid, 0, 0, Kind::Container);
        let sort = sheared_dropdown(tree, input, c0, env, "ShearedDropdown", "Sort", sort_label(SortMode::Title), MenuItems::Sheared(SORT_ITEMS, 30.0));
        let e1 = tree.add_grid_cell(dd_grid, 0, 1, Kind::Container);
        tree.set_type_name(e1, "EmptyDrawable");
        let c2 = tree.add_grid_cell(dd_grid, 0, 2, Kind::Container);
        let group = sheared_dropdown(tree, input, c2, env, "GroupModeDropdown", "Group", group_label(GroupMode::None), MenuItems::Sheared(GROUP_ITEMS, 10.0));
        let e3 = tree.add_grid_cell(dd_grid, 0, 3, Kind::Container);
        tree.set_type_name(e3, "EmptyDrawable");
        let c4 = tree.add_grid_cell(dd_grid, 0, 4, Kind::Container);
        let collection = sheared_dropdown(tree, input, c4, env, "CollectionDropdown", "Collection", "All beatmaps", MenuItems::Collection(&["All beatmaps", "Manage collections..."], 10.0));

        // the scoped set display
        scoped_beatmap_set_display(tree, input, outer, env);

        // children were added in layout order; the list order is the reverse
        reverse_child_ids(tree, inner);
        reverse_child_ids(tree, outer);
        let _ = (slider.border_container, slider.slider_container, slider.lower.nub_container, slider.upper.nub_container);

        FilterControl {
            root,
            pending: Pending::default(),
            now: 0.0,
            mods: KeyMods::default(),
            status,
            search: tb_shared,
            sort: SortMode::Title,
            group: GroupMode::None,
            sort_text: sort.value_text,
            group_text: group.value_text,
            dropdowns: vec![sort, group, collection],
            env: env.clone(),
            collections: Vec::new(),
            collection_selected: None,
            collection_hashes: None,
            config_collection_filter: String::new(),
            collection_filter_dirty: false,
            sort_dirty: false,
            group_dirty: false,
            collection_beatmap_md5: None,
            toggled_collections: Vec::new(),
            manage_requested: false,
            star_bounds_dirty: false,
            show_converts_dirty: false,
            show_converts: true,
            provider: env.provider,
            toggle,
            toggle_state,
            slider,
            lower: STARS_MINIMUM,
            upper: STARS_MAXIMUM,
            dirty: false,
        }
    }

    pub fn search_text(&self) -> String {
        self.search.borrow().text().to_string()
    }

    /// The criteria the controls make (lazer: FilterControl.CreateCriteria).
    pub fn create_criteria(&self) -> FilterCriteria {
        let mut c = FilterCriteria::new();
        c.sort = self.sort;
        c.group = self.group;
        // lazer: FilterControl.CreateCriteria `CollectionBeatmapMD5Hashes = collectionDropdown.Current.Value.Collection?.PerformRead(c => c.BeatmapMD5Hashes)`
        c.collection_md5 = self.collection_hashes.clone();
        // AllowConvertedBeatmaps = showConvertedBeatmapsButton.Active.Value
        c.allow_converted_beatmaps = self.show_converts;
        c.user_star_difficulty = self.user_star_difficulty();
        c.apply_queries(self.search.borrow().text());
        c
    }

    fn user_star_difficulty(&self) -> OptionalRange<f64> {
        OptionalRange {
            min: (self.lower != STARS_MINIMUM).then_some(self.lower),
            max: (self.upper != STARS_MAXIMUM).then_some(self.upper),
            is_lower_inclusive: true,
            is_upper_inclusive: true,
            ..Default::default()
        }
    }

    pub(super) fn reset_star_difficulty(&mut self, tree: &mut Tree) {
        self.slider.pending_bound.set(None);
        let changed = (self.lower, self.upper) != (STARS_MINIMUM, STARS_MAXIMUM);
        self.lower = STARS_MINIMUM;
        self.upper = STARS_MAXIMUM;
        self.slider.current_bounds.set((self.lower, self.upper));
        self.update_star_labels(tree);
        if changed {
            self.dirty = true;
            self.star_bounds_dirty = true;
        }
    }

    /// Sets the persisted star difficulty bounds (`OsuSetting.DisplayStarsMinimum` / `DisplayStarsMaximum`).
    pub fn set_star_difficulty(&mut self, tree: &mut Tree, min: f64, max: f64) {
        self.slider.pending_bound.set(None);
        let min = if min.is_finite() { (min.clamp(STARS_MINIMUM, STARS_LOWER_MAXIMUM) * 10.0).round() / 10.0 } else { STARS_MINIMUM };
        let max = if max.is_finite() { (max.clamp(0.1, STARS_MAXIMUM) * 10.0).round() / 10.0 } else { STARS_MAXIMUM };
        let max = max.max(((min * 10.0).round() + 1.0) / 10.0);
        let changed = (self.lower, self.upper) != (min, max);
        self.lower = min;
        self.upper = max;
        self.slider.current_bounds.set((self.lower, self.upper));
        self.update_star_labels(tree);
        if changed {
            self.dirty = true;
        }
    }

    /// Returns the new star difficulty bounds when the user or a reset changed them.
    pub fn take_star_bounds_change(&mut self) -> Option<(f64, f64)> {
        self.star_bounds_dirty.then(|| {
            self.star_bounds_dirty = false;
            (self.lower, self.upper)
        })
    }

    /// The current star difficulty bounds `(lower, upper)`.
    pub fn star_bounds(&self) -> (f64, f64) {
        (self.lower, self.upper)
    }

    fn update_star_labels(&self, tree: &mut Tree) {
        update_nub(tree, &self.slider.lower, self.lower, false, false, self.slider.glow[0].get());
        update_nub(tree, &self.slider.upper, self.upper, true, self.upper == STARS_MAXIMUM, self.slider.glow[1].get());
        tree.set_text(self.slider.lower.label, &format!("{:.1}", self.lower));
        let upper_label = if self.upper == STARS_MAXIMUM { "\u{221e}".to_owned() } else { format!("{:.1}", self.upper) };
        tree.set_text(self.slider.upper.label, &upper_label);
    }

    /// Takes the "criteria changed" flag (lazer: `updateCriteria` after a control changes).
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    /// Returns the sort mode the user chose in the dropdown since the last call (lazer's
    /// `config.BindWith(OsuSetting.SongSelectSortingMode, sortDropdown.Current)`: the choice writes the config, the
    /// app saves it here). A mode set from outside ([`Self::set_sort`]) is not reported back.
    pub fn take_sort_change(&mut self) -> Option<SortMode> {
        self.sort_dirty.then(|| {
            self.sort_dirty = false;
            self.sort
        })
    }

    /// Returns the group mode the user chose in the dropdown since the last call (lazer's bound `SongSelectGroupMode`).
    pub fn take_group_change(&mut self) -> Option<GroupMode> {
        self.group_dirty.then(|| {
            self.group_dirty = false;
            self.group
        })
    }

    pub fn set_sort(&mut self, tree: &mut Tree, m: SortMode) {
        if let Some(i) = SORT_MODES.iter().position(|s| *s == m) {
            self.dropdowns[0].select(tree, i);
        }
        if self.sort != m {
            self.sort = m;
            tree.set_text(self.sort_text, sort_label(m));
            self.dirty = true;
        }
    }

    pub fn set_group(&mut self, tree: &mut Tree, m: GroupMode) {
        if let Some(i) = GROUP_MODES.iter().position(|s| *s == m) {
            self.dropdowns[1].select(tree, i);
        }
        if self.group != m {
            self.group = m;
            tree.set_text(self.group_text, group_label(m));
            self.dirty = true;
        }
    }

    /// Sets the persisted collection filter ID (`""` for "All beatmaps").
    ///
    /// lazer: `CollectionDropdown.load` (`configManager.BindWith(OsuSetting.SongSelectCollectionFilter, configCollectionFilter)`)
    pub fn set_collection_filter(&mut self, tree: &mut Tree, id: &str) {
        self.config_collection_filter = id.to_string();
        if !self.collections.is_empty() {
            let index = (!id.is_empty()).then(|| self.collections.iter().position(|c| c.id == id)).flatten();
            self.choose_collection(tree, index);
        }
    }

    /// Returns the new collection filter ID when the user or a missing collection changed it (`""` for "All beatmaps").
    pub fn take_collection_filter_change(&mut self) -> Option<String> {
        self.collection_filter_dirty.then(|| {
            self.collection_filter_dirty = false;
            self.config_collection_filter.clone()
        })
    }

    /// The user's collections as the dropdown lists them: "All beatmaps", the collections by name, "Manage collections...".
    ///
    /// lazer: CollectionDropdown.collectionsChanged (`r.All<BeatmapCollection>().OrderBy(c => c.Name)`)
    /// The names sort case-insensitively, then ordinally, as Realm sorts Latin text; other scripts sort by code point.
    pub fn set_collections(&mut self, tree: &mut Tree, input: &mut InputManager, collections: &[CollectionInfo]) {
        let mut sorted = collections.to_vec();
        sorted.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.name.cmp(&b.name)));
        self.collections = sorted;
        let mut labels = vec!["All beatmaps".to_string()];
        labels.extend(self.collections.iter().map(|c| c.name.clone()));
        labels.push("Manage collections...".to_string());
        let disabled = vec![false; labels.len()];
        let env = self.env.clone();
        self.dropdowns[2].set_rows(tree, input, &env, &labels, &disabled);
        // lazer: CollectionDropdown.collectionsChanged (`Current.Value = filters.SingleOrDefault(item => item.Collection?.PerformRead(c => c.ID.ToString()) == configCollectionFilter.Value) ?? allBeatmapsItem`)
        let index = (!self.config_collection_filter.is_empty())
            .then(|| self.collections.iter().position(|c| c.id == self.config_collection_filter))
            .flatten();
        self.choose_collection(tree, index);
        self.sync_collection_buttons(tree);
    }

    /// The selected beatmap the collection rows' +/- buttons are about (`DrawableCollectionMenuItem`'s bound
    /// `WorkingBeatmap`; `None` while there is no selected beatmap, when the buttons are disabled there).
    ///
    /// lazer: CollectionDropdown.DrawableCollectionMenuItem (the `beatmap.BindValueChanged` in its `LoadComplete`)
    pub fn set_collection_beatmap(&mut self, tree: &mut Tree, md5: Option<String>) {
        if self.collection_beatmap_md5 != md5 {
            self.collection_beatmap_md5 = md5;
            self.sync_collection_buttons(tree);
        }
    }

    /// lazer: DrawableCollectionMenuItem `beatmap.BindValueChanged` + `updateButtonVisibility`: each collection row's
    /// button is a minus square while the selected beatmap is in it, a plus square otherwise, and shown then at once
    /// (hover and preselection take over in the dropdown's own update while the menu is open).
    fn sync_collection_buttons(&self, tree: &mut Tree) {
        let dd = &self.dropdowns[2];
        let mut in_collection = vec![false; dd.rows.len()];
        for (i, r) in dd.rows.iter().enumerate() {
            // rows: 0 is "All beatmaps", 1..=collections.len() are the collections, the last is "Manage collections..."
            let inside = (1..=self.collections.len()).contains(&i)
                && self.collection_beatmap_md5.as_ref().is_some_and(|md5| self.collections[i - 1].md5s.iter().any(|m| m == md5));
            in_collection[i] = inside;
            if let Some(glyph) = r.toggle_glyph {
                tree.set_texture(glyph, if inside { self.env.glyphs.minus_square.clone() } else { self.env.glyphs.plus_square.clone() });
            }
            // only a real collection row's button follows the beatmap; "All beatmaps" (no collection) and
            // "Manage collections..." keep the alpha they were built with
            if (1..=self.collections.len()).contains(&i)
                && let Some(btn) = r.toggle_button
            {
                tree.set_alpha(btn, if inside { 1.0 } else { 0.0 });
            }
        }
        *dd.collection_in.borrow_mut() = in_collection;
    }

    // lazer: CollectionDropdown.DrawableCollectionMenuItem.addOrRemove
    // (`BeatmapMD5Hashes.Remove(...)` else `Add(...)`): toggle the selected beatmap in the row's collection. Offline
    // the changed collection is handed to the app (lazer's realm write); it keeps it as osu-rs's own.
    fn toggle_collection_beatmap(&mut self, tree: &mut Tree, row: usize) {
        let Some(md5) = self.collection_beatmap_md5.clone() else { return };
        if row == 0 || row > self.collections.len() {
            return;
        }
        let idx = row - 1;
        let coll = &mut self.collections[idx];
        if let Some(pos) = coll.md5s.iter().position(|m| *m == md5) {
            coll.md5s.remove(pos);
        } else {
            coll.md5s.push(md5);
        }
        self.toggled_collections.push(self.collections[idx].clone());
        self.dirty = true;
        if self.collection_selected == Some(idx) {
            self.collection_hashes = Some(Rc::new(self.collections[idx].md5s.iter().cloned().collect()));
        }
        self.sync_collection_buttons(tree);
    }

    /// The collections as last set (sorted as the dropdown lists them), for the panel context menu's toggles.
    pub fn collections(&self) -> &[CollectionInfo] {
        &self.collections
    }

    /// Queues a collection whose membership a panel context menu toggle changed, for the app to save as its own.
    pub fn note_toggled_collection(&mut self, collection: CollectionInfo) {
        self.toggled_collections.push(collection);
    }

    /// Whether the user chose "Manage collections..." in the collection dropdown since the last call (the
    /// screen forwards it as `OpenCollections`; lazers `manageCollectionsDialog.Show()`).
    pub fn take_manage_request(&mut self) -> bool {
        std::mem::take(&mut self.manage_requested)
    }

    /// The next collection whose membership the +/- buttons changed since the last call (the app saves it as its own).
    pub fn take_toggled_collection(&mut self) -> Option<CollectionInfo> {
        if self.toggled_collections.is_empty() {
            None
        } else {
            Some(self.toggled_collections.remove(0))
        }
    }

    // lazer: CollectionDropdown.selectionChanged (`configCollectionFilter.Value = ...`)
    fn choose_collection(&mut self, tree: &mut Tree, index: Option<usize>) {
        let hashes = index.map(|i| Rc::new(self.collections[i].md5s.iter().cloned().collect::<std::collections::HashSet<String>>()));
        let id = index.map(|i| self.collections[i].id.as_str()).unwrap_or("");
        let changed = self.collection_selected != index || self.collection_hashes.as_deref() != hashes.as_deref();
        if self.config_collection_filter != id {
            self.config_collection_filter = id.to_string();
            self.collection_filter_dirty = true;
        }
        self.collection_selected = index;
        self.collection_hashes = hashes;
        self.dropdowns[2].select(tree, index.map_or(0, |i| i + 1));
        if changed {
            self.dirty = true;
        }
    }

    /// The chosen collection's name (`None` for "All beatmaps").
    pub fn selected_collection(&self) -> Option<&str> {
        self.collection_selected.and_then(|i| self.collections.get(i)).map(|c| c.name.as_str())
    }

    /// What the user chose in the dropdowns since the last frame.
    fn apply_dropdown_choices(&mut self, tree: &mut Tree) {
        if let Some(i) = self.dropdowns[0].take_changed()
            && let Some(m) = SORT_MODES.get(i)
        {
            self.set_sort(tree, *m);
            // lazer: the bound config value follows the dropdown's `Current`
            self.sort_dirty = true;
        }
        if let Some(i) = self.dropdowns[1].take_changed()
            && let Some(m) = GROUP_MODES.get(i)
        {
            self.set_group(tree, *m);
            self.group_dirty = true;
        }
        if let Some(i) = self.dropdowns[2].take_changed() {
            // row 0 is "All beatmaps"; the last row is "Manage collections..."
            if i >= 1 && i <= self.collections.len() {
                self.choose_collection(tree, Some(i - 1));
            } else if i == 0 {
                self.choose_collection(tree, None);
            } else if i == self.collections.len() + 1 {
                // lazer: CollectionDropdown.selectionChanged rolls back to the previous filter and shows the
                // manage dialog (`Current.Value = filter.OldValue; manageCollectionsDialog?.Show()`)
                let rollback = self.collection_selected.map_or(0, |s| s + 1);
                self.dropdowns[2].select(tree, rollback);
                self.manage_requested = true;
            }
        }
        for row in self.dropdowns[2].state.take_collection_toggles() {
            self.toggle_collection_beatmap(tree, row);
        }
    }

    /// Whether a dropdown's menu is open: it has the focus (its search text box), so it takes the keys and the typed text.
    pub fn dropdown_open(&self) -> bool {
        self.dropdowns.iter().any(Dropdown::is_open)
    }

    /// A key for the open dropdown (`DropdownMenu.OnKeyDown`, the search box's commit, `Back`). Returns whether one was open.
    pub fn dropdown_key(&mut self, tree: &Tree, key: NavKey) -> bool {
        let Some(d) = self.dropdowns.iter().find(|d| d.is_open()) else { return false };
        d.key(tree, key)
    }

    /// Typed text for the open dropdown's search text box. Returns whether one was open.
    pub fn dropdown_type(&mut self, tree: &mut Tree, s: &str) -> bool {
        let Some(d) = self.dropdowns.iter().find(|d| d.is_open()) else { return false };
        d.type_text(tree, s);
        true
    }

    /// One IME event for the open dropdown's search text box. Returns whether one was open.
    pub fn dropdown_ime(&mut self, tree: &mut Tree, event: &ImeEvent) -> bool {
        let Some(d) = self.dropdowns.iter().find(|d| d.is_open()) else { return false };
        d.ime(tree, event);
        true
    }

    pub fn set_show_converts(&mut self, v: bool) {
        if self.show_converts != v {
            self.show_converts = v;
            self.toggle_state.active.set(v);
            self.dirty = true;
        }
    }

    /// Returns the new converts value when the user clicked the toggle since the last call (lazer's
    /// `config.BindWith(ShowConvertedBeatmaps, ...)`: the click writes the config, the app saves it here).
    pub fn take_show_converts_change(&mut self) -> Option<bool> {
        self.show_converts_dirty.then(|| {
            self.show_converts_dirty = false;
            self.show_converts
        })
    }

    /// Replaces the search text (the text box's `Current`).
    pub fn set_search_text(&mut self, tree: &mut Tree, s: &str) {
        if self.search.borrow_mut().set_text(tree, s, &mut Silent) {
            self.dirty = true;
        }
    }

    /// Typed characters (`TextBox.OnTextInput`: replace the selection, insert at the caret, play the key sample).
    pub fn type_text(&mut self, tree: &mut Tree, s: &str) {
        if self.search.borrow_mut().insert(tree, s, &mut self.pending) {
            self.dirty = true;
        }
    }

    /// One IME event for the dropdown's search box.
    pub fn ime(&mut self, tree: &mut Tree, event: &ImeEvent) {
        let before = self.search.borrow().text().to_string();
        self.search.borrow_mut().ime(tree, event, &mut self.pending);
        if self.search.borrow().text() != before {
            self.dirty = true;
        }
    }

    /// The IME candidate-window rectangle: the open dropdown's search box if one is open, else the search box.
    pub fn ime_rect(&self, tree: &Tree) -> Option<(Vec2, Vec2)> {
        if let Some(d) = self.dropdowns.iter().find(|d| d.is_open()) {
            return d.ime_rect(tree);
        }
        self.search.borrow().ime_rect(tree)
    }

    /// lazer: FilterControl.AddToSearch (a clicked source, tag or genre of the details area): appended after a space unless it is in there.
    pub fn add_to_search(&mut self, tree: &mut Tree, query: &str) {
        let cur = self.search.borrow().text().to_string();
        if cur.contains(query) {
            return;
        }
        let t = if cur.trim().is_empty() { query.to_string() } else { format!("{} {}", cur.trim(), query) };
        self.set_search_text(tree, &t);
    }

    /// lazer: `FocusedTextBox.OnPressed(GlobalAction.Back)` with text in the box: it is cleared (and the press consumed).
    pub fn clear_search(&mut self, tree: &mut Tree) -> bool {
        if self.search.borrow().text().is_empty() {
            return false;
        }
        self.search.borrow_mut().set_text(tree, "", &mut Silent);
        self.search.borrow_mut().feedback(Feedback::TextRemove, &mut self.pending);
        self.dirty = true;
        true
    }

    /// The modifier keys held (Shift, Control): what the text boxes' `PlatformAction`s are matched with.
    pub fn set_mods(&mut self, mods: KeyMods) {
        self.mods = mods;
    }

    /// A text editing key (`PlatformAction`: Backspace, Delete, Home, End, Ctrl+A, C, V, X, the arrows with Ctrl or Shift) for the focused text
    /// box: the open dropdown's, else the search box. Returns whether the box took the key.
    pub fn edit_key(&mut self, tree: &mut Tree, key: EditKey) -> bool {
        let mods = self.mods;
        if let Some(d) = self.dropdowns.iter().find(|d| d.is_open()) {
            return d.edit_key(tree, key, mods);
        }
        // `FilterControl`'s `SongSelectSearchTextBox.HandleLeftRightArrows` is false (a plain Left or Right is the carousel's) and its
        // `OnPressed(PlatformAction)` refuses `SelectBackwardChar` and `SelectForwardChar` (Shift+Left and Shift+Right are the group keys)
        if matches!(key, EditKey::Left | EditKey::Right) && !mods.ctrl {
            return false;
        }
        // PROVEN (`reference/golden/text-box-keys/events/song-select-search-keys.json`): a plain Home or End never reaches the search box (the
        // carousel's `ScrollContainer.OnPressed` takes `MoveBackwardLine` / `MoveForwardLine`, scrolling to the start or end) and a plain Delete
        // changes nothing in it (no sample, no text change). The cause: lazer: SearchTextBox.OnPressed returns false for MoveBackwardLine,
        // MoveForwardLine and DeleteForwardChar. With Shift or Ctrl they are the box's.
        if matches!(key, EditKey::Home | EditKey::End | EditKey::Delete) && !mods.ctrl && !mods.shift && !mods.alt {
            return false;
        }
        let (handled, changed) = self.search.borrow_mut().edit_key(tree, key, mods, &mut self.pending);
        if changed {
            self.dirty = true;
        }
        handled
    }

    /// The samples the text boxes played since the last call (the trace entries of `Pending`).
    pub fn take_pending(&mut self) -> Vec<PendingEntry> {
        let mut out = std::mem::take(&mut self.pending.0);
        for d in &self.dropdowns {
            out.append(&mut d.pending.borrow_mut().0);
        }
        out
    }

    /// The "N matches" status text (lazer: `ShearedSearchTextBox.StatusText`).
    pub fn set_status(&mut self, tree: &mut Tree, matches: usize) {
        let s = if matches == 1 { "1 match".to_string() } else { format!("{matches} matches") };
        tree.set_text(self.status, &s);
    }

    /// `UpdateAfterChildren` of the text boxes: the caret and the placeholder, once the characters are laid out (run after the frame's layout).
    pub fn after_layout(&mut self, tree: &mut Tree) {
        self.search.borrow_mut().update_after_children(tree);
        for d in &self.dropdowns {
            d.search.borrow_mut().update_after_children(tree);
        }
    }

    /// lazer: ShearedSliderBar.UpdateAfterChildren (the left and right boxes), DifficultyRangeSlider.updateBorderDisplay.
    pub fn update(&mut self, tree: &mut Tree, dt: f64) {
        self.now += dt;
        // `HoldFocus`: the search box has the focus unless a dropdown menu took it (and takes it back when the menu closes)
        let want = !self.dropdown_open();
        if want != self.search.borrow().has_focus() {
            if want {
                self.search.borrow_mut().take_focus(tree);
            } else {
                self.search.borrow_mut().kill_focus(tree);
            }
        }
        self.search.borrow_mut().update(tree, self.now);
        // lazer: ShearedToggleButton `Active` (bound to `ShowConvertedBeatmaps`)
        if self.toggle_state.toggled.take() {
            self.show_converts = self.toggle_state.active.get();
            self.dirty = true;
            self.show_converts_dirty = true;
        }
        self.toggle.sync_toggle(tree, self.provider, &self.toggle_state);
        // lazer: ShearedDropdownHeader.Update
        for d in &self.dropdowns {
            d.update(tree, dt);
        }
        self.apply_dropdown_choices(tree);
        if let Some((is_upper, value)) = self.slider.pending_bound.take() {
            // lazer: ShearedRangeSlider.cs ShearedRangeSlider.LoadComplete
            let previous = (self.lower, self.upper);
            if is_upper {
                self.upper = value.max(0.1);
                self.lower = self.lower.min(((self.upper * 10.0).round() - 1.0) / 10.0);
            } else {
                self.lower = value.min(10.0);
                self.upper = self.upper.max(((self.lower * 10.0).round() + 1.0) / 10.0);
            }
            if previous != (self.lower, self.upper) {
                self.slider.current_bounds.set((self.lower, self.upper));
                self.update_star_labels(tree);
                self.dirty = true;
                self.star_bounds_dirty = true;
            }
        }
        let range_padding = NUB_WIDTH / 2.0;
        let n_lower = ((self.lower - STARS_MINIMUM) / (STARS_LOWER_MAXIMUM - STARS_MINIMUM)) as f32;
        let n_upper = ((self.upper - STARS_MINIMUM) / (STARS_MAXIMUM - STARS_MINIMUM)) as f32;
        let slider_left = tree.node(self.slider.slider_container).padding.left;
        for (is_upper, b, n) in [(false, &self.slider.lower, n_lower), (true, &self.slider.upper, n_upper)] {
            let width = tree.draw_size(b.root).x;
            // lazer: ShearedSliderBar.Update: nubContainer.Padding = Horizontal RangePadding
            let pad = MarginPadding { left: range_padding, right: range_padding, ..MarginPadding::default() };
            if tree.node(b.nub_container).padding != pad {
                tree.set_padding(b.nub_container, pad);
            }
            // the nub's relative X is in the padded container: DrawPosition.X = value * (width - 2 * RangePadding)
            if tree.node(b.nub).position.x != n {
                tree.set_position(b.nub, v2(n, 0.0));
            }
            let nub_x = n * (width - range_padding * 2.0).max(0.0);
            // lazer: ShearedSliderBar.UpdateAfterChildren
            let left = (range_padding + nub_x - NUB_WIDTH / 2.0 + NUB_CORNER_RADIUS - 0.5).clamp(0.0, width.max(0.0));
            let right = (width - range_padding - nub_x - NUB_WIDTH / 2.0 + NUB_CORNER_RADIUS - 0.5).clamp(0.0, width.max(0.0));
            if is_upper {
                // lazer: BoundSliderBar.UpdateAfterChildren: LeftBox.X = the lower nub's centre in the parent's space, LeftBox.Size -= (X, 0)
                // (`ToParentSpace` gives the slider container's own space, which holds the bar at its padding)
                let x = slider_left + range_padding + n_lower * (width - range_padding * 2.0).max(0.0);
                tree.set_position(b.left_box, v2(x, 0.0));
                tree.set_width(b.left_box, left - x);
            } else {
                tree.set_width(b.left_box, left);
            }
            tree.set_width(b.right_box, right);
        }
        // lazer: DifficultyRangeSlider.updateBorderDisplay (instant)
        let lw = tree.draw_size(self.slider.lower.root).x;
        let uw = tree.draw_size(self.slider.upper.root).x;
        if lw > 0.0 && uw > 0.0 {
            let usable_l = lw - NUB_WIDTH;
            let usable_u = uw - NUB_WIDTH;
            let start = n_lower * usable_l / lw;
            let end = n_upper * usable_u / uw + NUB_WIDTH / uw;
            tree.set_position(self.slider.border_container, v2(start, 0.0));
            tree.set_width(self.slider.border_container, end - start);
        }
        let _ = self.slider.root;
    }
}

/// A reporter that drops everything (a change the program made, not the user's input: no sample plays).
struct Silent;

impl Reporter for Silent {
    fn report(&mut self, _kind: &str, _event: &str, _details: &[(&str, String)]) {}
}
