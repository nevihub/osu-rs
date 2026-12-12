//! lazer's `OsuDropdown<T>` as the mod customisation panel uses it (`SettingsEnumDropdown` -> `SettingsDropdown.DropdownControl`): the header
//! with its chevron, the menu that opens below it with the rows, the hover, the selection, the keyboard and the close on a click elsewhere.
//!
//! lazer: osu.Game/Graphics/UserInterface/OsuDropdown.cs (`OsuDropdownHeader`, `OsuDropdownMenu`, `DrawableOsuDropdownMenuItem`),
//! osu.Game/Overlays/Settings/SettingsDropdown.cs (`MaxHeight = 200`), osu-framework Dropdown.cs, DropdownHeader.cs, DropdownSearchBar.cs,
//! Menu.cs
//!
//! The interaction state is `dropdown_core::DropState` (the song select's `ShearedDropdown` shares it); this draws it.
//!
//! Typing into the open menu goes to the search text box and filters the rows (`SearchContainer`, see `DropState::set_search`); the wheel
//! scrolls a menu taller than its `MaxHeight`, and the keys scroll the preselected row into view.
//!
//! shortcut: no disabled state of the whole dropdown (`Current.Disabled`), no `AlwaysShowSearchBar` (the search bar shows only
//! while it holds text, lazer's default).

use crate::dropdown_core::{DropState, NavKey};
use crate::hover::{add_hover_sounds, HoverSampleSet, LastHoverPlayback};
use crate::player_loader::widgets::CustomBound;
use crate::report::{Pending, Reporter};
use crate::results::scroll::Scroll;
use crate::song_select::menu::{build_menu, MenuParts};
use crate::song_select::theme::OverlayColourProvider;
use crate::song_select::ui::*;
use crate::text_box_view::{play_feedback_sample, TextBoxCfg, TextBoxView};
use crate::text_edit::{EditKey, Feedback, KeyMods};
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn col(c: Color4) -> ColourInfo {
    ColourInfo::from_color4(c)
}

fn rel(tree: &mut Tree, n: NodeId, axes: Axes) {
    tree.set_relative_size_axes(n, axes);
    if axes.has(Axes::X) {
        tree.set_width(n, 1.0);
    }
    if axes.has(Axes::Y) {
        tree.set_height(n, 1.0);
    }
}

fn centre_left(tree: &mut Tree, n: NodeId) {
    tree.set_anchor(n, Anchor::CENTRE_LEFT);
    tree.set_origin(n, Anchor::CENTRE_LEFT);
}

/// lazer: `OsuDropdown`'s corner radius, `OsuDropdownHeader.Height`, a row's height (`Foreground.Padding = 2` around a 16 high label),
/// the menu's padding (`ItemsContainer.Padding = 5`)
const CORNER_RADIUS: f32 = 5.0;
const HEADER_HEIGHT: f32 = 40.0;
const ROW_HEIGHT: f32 = 20.0;
const MENU_PADDING: f32 = 5.0;
/// `Menu.UpdateSize` and the open / close fades: `300, Easing.OutQuint`
const MENU_TIME: f64 = 300.0;

/// A dropdown's value: which row is chosen (the bindable `Current`).
type Listener = Box<dyn Fn(usize)>;

pub struct DropValue {
    value: Cell<usize>,
    default: usize,
    version: Cell<u64>,
    listener: RefCell<Option<Listener>>,
}

impl DropValue {
    pub fn new(value: usize, default: usize) -> Rc<DropValue> {
        Rc::new(DropValue { value: Cell::new(value), default, version: Cell::new(0), listener: RefCell::new(None) })
    }

    pub fn get(&self) -> usize {
        self.value.get()
    }

    pub fn version(&self) -> u64 {
        self.version.get()
    }

    pub fn on_change(&self, f: impl Fn(usize) + 'static) {
        *self.listener.borrow_mut() = Some(Box::new(f));
    }

    pub fn set(&self, v: usize) -> bool {
        if v == self.value.get() {
            return false;
        }
        self.value.set(v);
        self.version.set(self.version.get() + 1);
        if let Some(l) = self.listener.borrow().as_ref() {
            l(v);
        }
        true
    }
}

impl CustomBound for DropValue {
    fn is_default(&self) -> bool {
        self.value.get() == self.default
    }

    fn set_default(&self) {
        self.set(self.default);
    }
}

/// What a dropdown needs from its surroundings.
#[derive(Clone)]
pub struct DropdownEnv {
    pub provider: OverlayColourProvider,
    pub playback: LastHoverPlayback,
    pub chevron_down: Option<Texture>,
    pub chevron_right: Option<Texture>,
}

struct Row {
    row: NodeId,
    background: NodeId,
    chevron: NodeId,
}

/// Replaces `build_menu`'s static scroll container by the ported `Scroll`, keeping the node order (the items flow goes in its content).
pub(crate) fn swap_in_scroll(tree: &mut Tree, input: &mut InputManager, parts: &MenuParts) -> (Scroll, NodeId) {
    let contents = parts.contents;
    // the static scroll container (after the background box) goes, the ported one takes its place
    tree.remove(parts.scroll);
    let scroll = Scroll::new(tree, input, contents, "OsuScrollContainer", false);
    rel(tree, scroll.root, Axes::BOTH);
    tree.set_masking(scroll.root, false);
    // the flow of the items moves into the new content
    let items = tree.add(scroll.content, Kind::FillFlow);
    tree.set_type_name(items, "SearchableItemsFlow");
    tree.set_relative_size_axes(items, Axes::X);
    tree.set_auto_size_axes(items, Axes::Y);
    tree.set_direction(items, FillDirection::Vertical);
    // shortcut: a closed (masked away) menu keeps updating its rows, so the fade of the row that was just chosen finishes as lazer's does; upgrade
    // with osu-ui's masking pass (see the note on the section flow in `mod_select/overlay.rs`)
    for n in [parts.menu, parts.contents, scroll.root, scroll.content, items] {
        tree.set_always_update_children(n, true);
    }
    (scroll, items)
}

/// What the frame last drew of one row.
#[derive(Clone, Copy, PartialEq, Eq)]
struct RowLook {
    preselected: bool,
    selected: bool,
    hovering: bool,
}

#[derive(Default)]
struct Applied {
    open: Option<bool>,
    selected: Option<usize>,
    header_hovered: bool,
    /// the search bar's visibility state last applied (`OsuDropdownSearchBar`'s `State`)
    search_shown: Option<bool>,
    rows: Vec<Option<RowLook>>,
    /// the menu has been open once (`OsuDropdownMenu.wasOpened`)
    was_opened: bool,
}

pub struct OsuDropdown {
    /// the `Dropdown` itself (`ModDropdownControl`)
    pub root: NodeId,
    header_background: NodeId,
    header_text: NodeId,
    chevron: NodeId,
    menu: NodeId,
    items: NodeId,
    scroll_content: NodeId,
    /// `OsuScrollContainer` of the menu
    scroll: RefCell<Scroll>,
    /// the row that `PreselectItem` moved to: `ScrollIntoView` once it is laid out
    scroll_row: Cell<Option<usize>>,
    prev_now: Cell<f64>,
    /// the "Sub menu container" of the menu: `Menu.openSubmenuFor` fills it at the first hover of a row
    sub_container: NodeId,
    sub_wanted: Cell<bool>,
    sub_built: Cell<bool>,
    rows: Vec<Row>,
    labels: Vec<String>,
    max_height: f32,
    provider: OverlayColourProvider,
    pub state: Rc<DropState>,
    pub value: Rc<DropValue>,
    /// the pointer is over the header (`DropdownHeader.IsHovered`)
    header_hovered: Rc<Cell<bool>>,
    applied: RefCell<Applied>,
    /// the hidden search text box's `sampleLastPlaybackTime`
    confirm_last: Cell<f64>,
    /// the hidden search text box (`DropdownSearchBar`): it has the focus while the menu is open
    search: Rc<RefCell<TextBoxView>>,
    /// `OsuDropdownSearchBar` (the search text box's always-present wrapper over the header)
    search_bar: NodeId,
    now_seen: Cell<f64>,
}

impl OsuDropdown {
    /// An `OsuDropdown` of `labels` under `parent`, with `value` bound as `Current`.
    #[allow(clippy::too_many_arguments)]
    pub fn build(tree: &mut Tree, input: &mut InputManager, parent: NodeId, type_name: &'static str, labels: &[&str], value: Rc<DropValue>, max_height: f32, env: &DropdownEnv) -> Rc<OsuDropdown> {
        let p = env.provider;
        let root = named(tree, parent, type_name);
        tree.set_relative_size_axes(root, Axes::X);
        tree.set_width(root, 1.0);
        tree.set_auto_size_axes(root, Axes::Y);
        let flow = tree.add(root, Kind::FillFlow);
        rel(tree, flow, Axes::X);
        tree.set_auto_size_axes(flow, Axes::Y);
        tree.set_direction(flow, FillDirection::Vertical);

        // OsuDropdownHeader: Height 40, Margin bottom 4, CornerRadius 5, masking
        let header = named(tree, flow, "OsuDropdownHeader");
        rel(tree, header, Axes::X);
        tree.set_height(header, HEADER_HEIGHT);
        tree.set_margin(header, MarginPadding { bottom: 4.0, ..MarginPadding::ZERO });
        tree.set_masking(header, true);
        tree.set_corner_radius(header, CORNER_RADIUS);
        // Background (a `Container` with a white `Box`, coloured by the header)
        let header_background = tree.add(header, Kind::Container);
        centre_left(tree, header_background);
        rel(tree, header_background, Axes::BOTH);
        tree.set_colour(header_background, col(p.background5()));
        let bb = fill_box(tree, header_background);
        tree.set_colour(bb, col(Color4::WHITE));
        // Foreground: padding 10
        let foreground = tree.add(header, Kind::Container);
        centre_left(tree, foreground);
        rel(tree, foreground, Axes::X);
        tree.set_auto_size_axes(foreground, Axes::Y);
        tree.set_padding(foreground, MarginPadding { left: 10.0, right: 10.0, top: 10.0, bottom: 10.0 });
        let grid = tree.add(foreground, Kind::Grid);
        rel(tree, grid, Axes::X);
        tree.set_auto_size_axes(grid, Axes::Y);
        tree.set_grid_dimensions(grid, &[Dimension::AUTO_SIZE], &[Dimension::DISTRIBUTED, Dimension::AUTO_SIZE]);
        // the text and the chevron are the cells' content
        let current = labels.get(value.get()).copied().unwrap_or("");
        let header_text = tree.add_grid_cell(grid, 0, 0, Kind::Text);
        crate::text::init_osu_sprite_text(tree, header_text);
        tree.set_font(header_text, font(Typeface::Torus, 16.0, FontWeight::Regular));
        tree.set_text(header_text, current);
        tree.set_type_name(header_text, "TruncatingSpriteText");
        centre_left(tree, header_text);
        rel(tree, header_text, Axes::X);
        tree.set_truncate(header_text, true);
        let chevron = tree.add_grid_cell(grid, 0, 1, Kind::Sprite);
        osu_ui::icons::init_sprite_icon(tree, chevron, env.chevron_down.clone());
        tree.set_size(chevron, v2(10.0, 10.0));
        tree.set_anchor(chevron, Anchor::CENTRE_RIGHT);
        tree.set_origin(chevron, Anchor::CENTRE_RIGHT);
        tree.set_margin(chevron, MarginPadding { right: 2.0, ..MarginPadding::ZERO });
        // OsuDropdownSearchBar: hidden, always present, Padding.Right = 26
        let search_bar = named(tree, header, "OsuDropdownSearchBar");
        rel(tree, search_bar, Axes::BOTH);
        tree.set_alpha(search_bar, 0.0);
        tree.set_always_present(search_bar, true);
        tree.set_padding(search_bar, MarginPadding { right: 26.0, ..MarginPadding::ZERO });
        let search_root = tree.add(search_bar, Kind::Container);
        tree.set_type_name(search_root, "DropdownSearchTextBox");
        rel(tree, search_root, Axes::BOTH);
        let mut search = TextBoxView::build(
            tree,
            search_root,
            TextBoxCfg {
                font: font(Typeface::Torus, 16.0, FontWeight::Regular),
                font_size: 16.0,
                background: p.background5(),
                background_focused: p.background5(),
                selection_colour: p.background1(),
                commit_colour: p.highlight1(),
                placeholder_text: "type to search".to_string(),
                placeholder_font: font(Typeface::Torus, 16.0, FontWeight::Regular),
                placeholder_colour: p.foreground1(),
                placeholder_margin: 0.0,
                placeholder_type: None,
                placeholder_tween: false,
                focused: false,
                text_shear: 0.0,
                caret_start_width: 0.0,
            },
        );
        // the search box's mouse handling (click places the caret, drag selects, double-click the word); the
        // dropdown root owns the input manager's focus while open (its loss closes the menu), so this box does not take it itself
        search.set_sync_input_focus(false);
        let search_shared = Rc::new(RefCell::new(search));
        tree.set_input(search_root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        crate::text_box_view::install_mouse_handler(input, search_root, search_shared.clone());
        let click = named(tree, header, "ClickHandler");
        rel(tree, click, Axes::BOTH);
        add_hover_sounds(tree, input, header, HoverSampleSet::Default, true, env.playback.clone(), Rc::new(Cell::new(true)));

        // OsuDropdownMenu: closed
        // the menu is `build_menu`'s with the ported scroll container (its scroll bar shows and hides as lazer's does)
        let parts = build_menu(tree, flow, "OsuDropdownMenu", "SearchableItemsFlow", p.background5(), CORNER_RADIUS, false);
        let (scroll, items) = swap_in_scroll(tree, input, &parts);
        // `ScrollContainer.OnScroll`: the wheel over the menu scrolls it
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
        rel(tree, parts.menu, Axes::X);
        tree.set_height(parts.menu, 0.0);
        tree.set_alpha(parts.menu, 0.0);
                tree.set_padding(items, MarginPadding { left: MENU_PADDING, right: MENU_PADDING, top: MENU_PADDING, bottom: MENU_PADDING });
        let state = Rc::new(DropState::default());
        state.report_samples.set(true);
        state.set_labels(&labels.iter().map(|l| l.to_string()).collect::<Vec<_>>());
        state.selected.set(value.get());
        let selected = value.get();
        let mut rows = Vec::new();
        for (i, label) in labels.iter().enumerate() {
            rows.push(build_row(tree, input, items, label, i == selected, &state, env));
        }
        // The menu is hidden before its first update lays out more than the first row: the flow and its scroll content are one row plus the
        // padding high and the other rows keep the position they were added at.
        // shortcut: fixed heights instead of the layout that the hidden menu never runs; they are laid out as usual from the first opening
        for n in [items, scroll.content] {
            tree.set_auto_size_axes(n, Axes::NONE);
            tree.set_height(n, ROW_HEIGHT + 2.0 * MENU_PADDING);
        }

        let dd = Rc::new(OsuDropdown {
            root,
            header_background,
            header_text,
            chevron,
            menu: parts.menu,
            items,
            scroll_content: scroll.content,
            sub_container: tree.node(parts.menu).children[1],
            sub_wanted: Cell::new(false),
            sub_built: Cell::new(false),
            prev_now: Cell::new(0.0),
            scroll: RefCell::new(scroll),
            scroll_row: Cell::new(None),
            rows,
            labels: labels.iter().map(|s| s.to_string()).collect(),
            max_height,
            provider: p,
            state: state.clone(),
            value,
            header_hovered: Rc::new(Cell::new(false)),
            applied: RefCell::new(Applied { rows: vec![None; labels.len()], ..Applied::default() }),
            confirm_last: Cell::new(f64::MIN),
            search: search_shared,
            search_bar,
            now_seen: Cell::new(0.0),
        });

        // the header: hover colour, and a click toggles the menu (`dropdown.ToggleMenu()`); an open menu moves the focus to the search
        // text box (`DropdownSearchBar.onMenuStateChanged`)
        tree.set_input(click, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        {
            let (d, search) = (dd.clone(), root);
            input.set_handler(
                click,
                Box::new(move |_tree, ctx, ev| match &ev.kind {
                    EventKind::Hover => {
                        d.header_hovered.set(true);
                        false
                    }
                    EventKind::HoverLost => {
                        d.header_hovered.set(false);
                        false
                    }
                    EventKind::Click { button: MouseButton::Left, .. } => {
                        d.state.toggle();
                        d.flush_samples(ctx);
                        if d.state.open.get() {
                            ctx.change_focus(Some(search));
                        }
                        true
                    }
                    _ => false,
                }),
            );
        }
        // Dropdown is an `IFocusManager` that keeps clicks inside it from moving the focus: here the dropdown takes focus itself, so a
        // click on a row or the header (found below it) keeps the focus on the search text box. Focus going anywhere else closes the menu
        // (`DropdownSearchBar.Update`: `if (textBox.HasFocus) OpenMenu() else CloseMenu()`).
        tree.set_input(root, InputProps { handle_positional_input: true, accepts_focus: true, ..InputProps::DEFAULT });

        let d = dd.clone();
        input.set_handler(
            root,
            Box::new(move |tree, ctx, ev| {
                if let EventKind::FocusLost { next } = &ev.kind {
                    let inside = next.is_some_and(|x| is_inside(tree, x, d.root));
                    if !inside && d.state.open.get() {
                        d.state.close();
                        d.flush_samples(ctx);
                    }
                }
                false
            }),
        );
        dd
    }

    fn flush_samples(&self, to: &mut dyn Reporter) {
        for name in self.state.take_samples() {
            to.report("sample", name, &sample_details());
        }
    }

    pub fn is_open(&self) -> bool {
        self.state.open.get()
    }

    /// `UpdateAfterChildren`: the hidden search text box, the menu's scroll container.
    pub fn update_after_children(&self, tree: &mut Tree) {
        self.search.borrow_mut().update_after_children(tree);
        let elapsed = (self.now_seen.get() - self.prev_now.replace(self.now_seen.get())).max(0.0);
        if let Some(row) = self.scroll_row.take() {
            self.scroll_into_view(tree, row);
        }
        self.scroll.borrow_mut().update_after_children(tree, elapsed);
    }

    /// `Menu.UpdateSize`: the rows that pass the search, capped at `MaxHeight`.
    fn open_height(&self) -> f32 {
        (self.state.visible_rows().len() as f32 * ROW_HEIGHT + 2.0 * MENU_PADDING).min(self.max_height)
    }

    /// The pointer is over the header: its Up and Down keys step the value while the menu is closed.
    pub fn header_hovered(&self) -> bool {
        self.header_hovered.get()
    }

    /// The keys of the menu's scroll container: PageUp and PageDown scroll a page, Home and End go to the start and the end.
    fn scroll_key(&self, tree: &Tree, key: NavKey) -> bool {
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

    /// lazer: `ScrollContainer.ScrollIntoView(row)` (animated, no extra scroll).
    fn scroll_into_view(&self, tree: &Tree, row: usize) {
        let Some(r) = self.rows.get(row) else { return };
        let (rq, cq) = (tree.screen_space_draw_quad(r.row), tree.screen_space_draw_quad(self.scroll_content));
        let draw_h = tree.draw_size(self.scroll_content).y;
        let scale = if draw_h > 0.0 { (cq.br.y - cq.tl.y) / draw_h } else { 1.0 };
        if scale <= 0.0 {
            return;
        }
        let min = ((rq.tl.y - cq.tl.y) / scale) as f64;
        let max = ((rq.br.y - cq.tl.y) / scale) as f64;
        let mut scroll = self.scroll.borrow_mut();
        let displayable = scroll.displayable_content(tree) as f64;
        let current = scroll.current;
        if min < current || (max - min) > displayable {
            scroll.scroll_to(tree, min, true);
        } else if max > current + displayable {
            scroll.scroll_to(tree, max - displayable, true);
        }
    }

    /// Text typed while the menu is open goes to the search text box (`DropdownSearchBar`), and its text is the search term.
    pub fn type_text(&self, tree: &mut Tree, s: &str, to: &mut dyn Reporter) {
        if self.search.borrow_mut().insert(tree, s, to) {
            self.sync_search();
        }
    }

    /// One IME event for the search box (`DropdownSearchBar` forwards the IME callbacks to its text box).
    pub fn ime(&self, tree: &mut Tree, event: &ImeEvent, to: &mut dyn Reporter) {
        let before = self.search.borrow().text().to_string();
        self.search.borrow_mut().ime(tree, event, to);
        if self.search.borrow().text() != before {
            self.sync_search();
        }
    }

    /// The IME candidate-window rectangle of the search box, if it has the focus.
    pub fn ime_rect(&self, tree: &Tree) -> Option<(Vec2, Vec2)> {
        self.search.borrow().ime_rect(tree)
    }

    /// A text editing key (Backspace, Delete, the arrows, Home, End) of the search text box. Returns whether it was handled.
    pub fn search_key(&self, tree: &mut Tree, key: EditKey, mods: KeyMods, to: &mut dyn Reporter) -> bool {
        let (handled, changed) = self.search.borrow_mut().edit_key(tree, key, mods, to);
        if changed {
            self.sync_search();
        }
        handled
    }

    fn sync_search(&self) {
        let term = self.search.borrow().text().to_string();
        self.state.set_search(&term);
    }

    /// A key while the menu is open (`DropdownMenu.OnKeyDown`, the search text box's Enter and Escape). Returns whether it was handled.
    pub fn menu_key(&self, tree: &Tree, key: NavKey, now: f64, to: &mut dyn Reporter) -> bool {
        let handled = self.state.key(key) || self.scroll_key(tree, key);
        // `Commit()` closes the menu in `OnCommit` (`dropdown-close`) and then plays the confirm sample of `OnTextCommitted`
        self.flush_samples(to);
        if key == NavKey::Enter {
            let mut last = self.confirm_last.get();
            play_feedback_sample(Feedback::TextConfirm, 0.0, now, &mut last, to);
            self.confirm_last.set(last);
        }
        handled
    }

    /// `DropdownHeader.OnKeyDown`: Up and Down with the pointer over the header (the menu closed) move the value one row.
    pub fn header_key(&self, by: i64) -> bool {
        if !self.header_hovered.get() || self.state.open.get() {
            return false;
        }
        self.state.step_selection(by);
        true
    }

    /// One frame: the value, the open state and the rows, drawn.
    pub fn update(&self, tree: &mut Tree, now: f64) {
        let st = &self.state;
        self.now_seen.set(now);
        // lazer: Menu.openSubmenuFor (a hovered row of a menu that is not top level): the sub menu is created, empty and closed
        if self.sub_wanted.get() && !self.sub_built.replace(true) {
            let sub = build_menu(tree, self.sub_container, "OsuMenu", "ItemsFlow", Color4::new(0.0, 0.0, 0.0, 0.5), 0.0, false);
            tree.set_size(sub.menu, v2(0.0, 0.0));
            tree.set_padding(sub.items, MarginPadding { top: 5.0, bottom: 5.0, ..MarginPadding::ZERO });
            // shortcut: the menu hides 300 ms after it was made, over 300 ms (LEAD: the oracle's first frame has it shown, the later ones hidden)
            let s = tree.delay(sub.menu, 300.0);
            tree.seq_append_op(s, Op::FadeOut { duration: 300.0, easing: Easing::OutQuint });
        }
        // `DropdownSearchBar.Update`: the text box has the focus while the menu is open
        let search_focused = {
            let mut s = self.search.borrow_mut();
            if st.open.get() != s.has_focus() {
                if st.open.get() {
                    s.take_focus(tree);
                } else {
                    s.kill_focus(tree);
                }
            }
            s.update(tree, now);
            s.has_focus()
        };
        // lazer: DropdownSearchBar.updateTextBoxVisibility (`State = textBox.HasFocus && !string.IsNullOrEmpty(SearchTerm)`, no
        // `AlwaysDisplayOnFocus` here) and OsuDropdown.cs OsuDropdownSearchBar.PopIn/PopOut (`FadeIn()`/`FadeOut()`: duration 0,
        // `Easing.None`): the typed text shows over the header at once, and hides at once when cleared or the menu closes
        {
            let show = search_focused && !st.search_text().is_empty();
            let mut a = self.applied.borrow_mut();
            if a.search_shown != Some(show) {
                a.search_shown = Some(show);
                if show {
                    tree.apply_op(self.search_bar, Op::FadeIn { duration: 0.0, easing: Easing::None });
                } else {
                    tree.apply_op(self.search_bar, Op::FadeOut { duration: 0.0, easing: Easing::None });
                }
            }
        }
        // the value changed from the menu, or from outside (the revert button)
        if st.changed.replace(false) {
            self.value.set(st.selected.get());
        }
        let v = self.value.get();
        if st.selected.get() != v {
            st.selected.set(v);
        }
        let mut a = self.applied.borrow_mut();
        let p = self.provider;
        // OsuDropdownHeader.updateColour: the hover colour of the background
        let hovered = self.header_hovered.get();
        if a.header_hovered != hovered {
            a.header_hovered = hovered;
            tree.set_colour(self.header_background, col(if hovered { p.light4() } else { p.background5() }));
        }
        if a.selected != Some(v) {
            a.selected = Some(v);
            if let Some(l) = self.labels.get(v) {
                tree.set_text(self.header_text, l);
            }
        }
        // the menu opens or closes (`OsuDropdownMenu.AnimateOpen` / `AnimateClose`, `UpdateSize`, `OsuDropdownHeader.updateChevron`)
        let open = st.open.get();
        if st.touched.get() && a.open != Some(open) {
            let first = a.open.is_none();
            a.open = Some(open);
            if open {
                a.was_opened = true;
                // `Menu.updateState`: `ContentContainer.ScrollToStart(false)`
                self.scroll.borrow_mut().scroll_to(tree, 0.0, false);
                for n in [self.items, self.scroll_content] {
                    tree.set_auto_size_axes(n, Axes::Y);
                }
                tree.apply_op(self.menu, Op::FadeIn { duration: MENU_TIME, easing: Easing::OutQuint });
            } else if a.was_opened {
                tree.apply_op(self.menu, Op::FadeOut { duration: MENU_TIME, easing: Easing::OutQuint });
            }
            let h = if open { self.open_height() } else { 0.0 };
            if !(first && !open) {
                tree.apply_op(self.menu, Op::ResizeHeightTo { height: h, duration: MENU_TIME, easing: Easing::OutQuint });
                tree.apply_op(self.chevron, Op::ScaleTo { scale: if open { v2(1.0, -1.0) } else { v2(1.0, 1.0) }, duration: MENU_TIME, easing: Easing::OutQuint });
            }
        }
        // the search term changed (typed, cleared, or reset by the menu closing): the text box follows, the rows that do not match leave
        // the flow, the menu resizes
        {
            let term = st.search_text();
            let mut s = self.search.borrow_mut();
            if s.text() != term {
                s.set_text(tree, &term, &mut Pending::default());
            }
        }
        if st.take_filter_changed() {
            for (i, r) in self.rows.iter().enumerate() {
                let alpha = if st.is_visible(i) { 1.0 } else { 0.0 };
                if tree.node(r.row).alpha != alpha {
                    tree.set_alpha(r.row, alpha);
                }
            }
            if open && a.open == Some(true) {
                tree.apply_op(self.menu, Op::ResizeHeightTo { height: self.open_height(), duration: MENU_TIME, easing: Easing::OutQuint });
            }
        }
        if let Some(row) = st.take_scroll_to() {
            self.scroll_row.set(Some(row));
        }
        // the rows
        if st.touched.get() || a.rows.iter().any(Option::is_some) || true {
            let hovered_row = st.hovered.get();
            for (i, r) in self.rows.iter().enumerate() {
                let look = RowLook { preselected: st.preselected.get() == Some(i), selected: v == i, hovering: hovered_row == Some(i) };
                if a.rows[i] == Some(look) {
                    continue;
                }
                let first = a.rows[i].is_none();
                let before = a.rows[i];
                a.rows[i] = Some(look);
                if first {
                    // the built look (the selected row's highlight) stands
                    if !look.preselected && !look.hovering {
                        continue;
                    }
                }
                // DrawableOsuDropdownMenuItem.UpdateBackgroundColour
                let target = if look.preselected { p.light4() } else { p.background3() };
                tree.apply_op(r.background, Op::FadeColour { colour: col(target), duration: 100.0, easing: Easing::OutQuint });
                if look.preselected || look.selected {
                    tree.apply_op(r.background, Op::FadeIn { duration: 100.0, easing: Easing::OutQuint });
                } else {
                    tree.apply_op(r.background, Op::FadeOut { duration: 600.0, easing: Easing::OutQuint });
                }
                // Content.Hovering
                if before.map(|b| b.hovering) != Some(look.hovering) && (look.hovering || before.is_some()) {
                    if look.hovering {
                        tree.apply_op(r.chevron, Op::FadeIn { duration: 400.0, easing: Easing::OutQuint });
                        tree.apply_op(r.chevron, Op::MoveToX { x: 0.0, duration: 400.0, easing: Easing::OutQuint });
                    } else {
                        tree.apply_op(r.chevron, Op::FadeOut { duration: 200.0, easing: Easing::None });
                        tree.apply_op(r.chevron, Op::MoveToX { x: -3.0, duration: 200.0, easing: Easing::In });
                    }
                }
            }
        }
        let _ = &self.rows[..].first().map(|r| r.row);
    }
}

/// The details of a sample play the trace expects (a resources-store sample at full volume).
fn sample_details() -> [(&'static str, String); 5] {
    [("store", "\"resources\"".to_string()), ("volume", "1".to_string()), ("balance", "0".to_string()), ("frequency", "1".to_string()), ("looping", "false".to_string())]
}

fn is_inside(tree: &Tree, mut n: NodeId, ancestor: NodeId) -> bool {
    loop {
        if n == ancestor {
            return true;
        }
        match tree.node(n).parent {
            Some(p) => n = p,
            None => return false,
        }
    }
}

/// lazer: `DrawableOsuDropdownMenuItem` (a `Content` with the chevron and the label, a `HoverSounds`)
#[allow(clippy::too_many_arguments)]
fn build_row(tree: &mut Tree, input: &mut InputManager, parent: NodeId, label: &str, selected: bool, state: &Rc<DropState>, env: &DropdownEnv) -> Row {
    let p = env.provider;
    let i = state.count.get().saturating_sub(0);
    let _ = i;
    let row = named(tree, parent, "DrawableOsuDropdownMenuItem");
    rel(tree, row, Axes::X);
    tree.set_auto_size_axes(row, Axes::Y);
    tree.set_masking(row, true);
    tree.set_corner_radius(row, CORNER_RADIUS);
    // see `swap_in_scroll`: the fade of the row's highlight runs while the menu closes around it
    tree.set_always_update_children(row, true);
    let background = fill_box(tree, row);
    tree.set_colour(background, col(p.background3()));
    tree.set_alpha(background, if selected { 1.0 } else { 0.0 });
    let foreground = tree.add(row, Kind::Container);
    rel(tree, foreground, Axes::X);
    tree.set_auto_size_axes(foreground, Axes::Y);
    tree.set_padding(foreground, MarginPadding { left: 2.0, right: 2.0, top: 2.0, bottom: 2.0 });
    let content = named(tree, foreground, "Content");
    rel(tree, content, Axes::X);
    tree.set_auto_size_axes(content, Axes::Y);
    let chevron = sprite_icon(tree, content, env.chevron_right.clone(), 8.0);
    centre_left(tree, chevron);
    tree.set_position(chevron, v2(-3.0, 1.0));
    tree.set_margin(chevron, MarginPadding { left: 3.0, right: 3.0, ..MarginPadding::ZERO });
    tree.set_alpha(chevron, 0.0);
    tree.set_colour(chevron, col(p.background5()));
    let t = text(tree, content, label, font(Typeface::Torus, 16.0, FontWeight::Regular));
    tree.set_type_name(t, "TruncatingSpriteText");
    centre_left(tree, t);
    rel(tree, t, Axes::X);
    tree.set_truncate(t, true);
    tree.set_padding(t, MarginPadding { left: 15.0, ..MarginPadding::ZERO });
    add_hover_sounds(tree, input, row, HoverSampleSet::Default, false, env.playback.clone(), Rc::new(Cell::new(true)));
    Row { row, background, chevron }
}

/// Wires the pointer handlers of the rows once the dropdown exists (they need its index in the list).
pub fn wire_rows(tree: &mut Tree, input: &mut InputManager, dd: &Rc<OsuDropdown>) {
    for (i, r) in dd.rows.iter().enumerate() {
        tree.set_input(r.row, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        let d = dd.clone();
        input.set_handler(
            r.row,
            Box::new(move |_tree, ctx, ev| match &ev.kind {
                EventKind::Hover => {
                    d.state.row_hover(i);
                    d.sub_wanted.set(true);
                    false
                }
                EventKind::HoverLost => {
                    d.state.row_hover_lost(i);
                    false
                }
                EventKind::Click { button: MouseButton::Left, .. } => {
                    if d.state.is_disabled(i) {
                        return true;
                    }
                    // `DropdownMenuItem`'s action: `Current.Value = value`, then `Menu.Close()`
                    d.state.row_click(i);
                    d.flush_samples(ctx);
                    true
                }
                _ => false,
            }),
        );
    }
}
