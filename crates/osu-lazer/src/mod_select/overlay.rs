//! `UserModSelectOverlay` on `osu-ui`: the header, the five mod columns, the search box and the customisation panel.
//!
//! lazer: osu.Game/Overlays/Mods/ModSelectOverlay.cs ModSelectOverlay, UserModSelectOverlay.cs, ModColumn.cs, ModSelectColumn.cs,
//! ModCustomisationPanel.cs, ModCustomisationHeader.cs, ModCustomisationSection.cs, osu.Game/Graphics/Containers/ShearedOverlayContainer.cs,
//! ShearedOverlayHeader.cs, osu.Game/Graphics/UserInterfaceV2/ShearedSearchTextBox.cs
//!
//! The search box takes text, filters the columns and handles the keyboard like lazer (`search.rs`, `text_input`, `key_down`).
//!
//! The context menu: lazer's `ModSelectOverlay` wraps its main area in an `OsuContextMenuContainer` (PROVEN: it is in the oracle's tree,
//! so it is built, hidden), but the only things that open it are the preset panels (`ModPresetPanel.ContextMenuItems`: Edit, Delete). Mod
//! panels, the customisation panel and the columns have no context menu (STRONG: `rg ContextMenu osu.Game/Overlays/Mods`), and osu-rs has
//! no preset column in the oracle's overlay, so the menu never opens there. It is kept because the tree compare needs the node (the preset
//! column builds its own menu).
//!
//! The enum setting's dropdown is the ported `OsuDropdown` (`osu_dropdown.rs`) and the seed's number box the ported `TextBox` (`text_box_view.rs`).
//!
//! shortcut: the select all button does not exist (lazer's `UserModSelectOverlay` has none); the preset column (`ModPresetColumn`, `preset_column.rs`) is built
//! only when the host calls `enable_presets` (song select does, as lazer's `ShowPresets = true`; the oracle's slice does not); the customisation
//! panel's slider and checkbox are the player loader's (`player_loader::widgets`), not `SettingsSlider`.

use super::model::*;
use super::parts::*;
use super::add_preset::{AddPresetUi, EditPresetUi, PopoverKey};
use super::preset_column::{toggled, PresetAction, PresetColumn};
use super::presets::{ModPreset, PresetSource};
use super::search::SearchBox;
use crate::popover::PopoverContainer;
use crate::report::Reporter;
use crate::hover::{add_hover_sounds, HoverSampleSet, LastHoverPlayback};
use crate::osu_dropdown::{wire_rows, DropValue, DropdownEnv, OsuDropdown};
use crate::dropdown_core::NavKey;
use crate::player_loader::widgets::{item_label, Bound, CustomBound, Env as WidgetEnv, Flag, IconButton, ItemShell, LoaderGlyphs, Num};
use crate::text_box_view::{TextBoxCfg, TextBoxView};
use crate::text_edit::{number_filter, EditKey, KeyMods, TextEdit};
use crate::player_loader::settings::{CheckItem, SliderItem};
use crate::player_loader::Outbox;
use crate::results::scroll::Scroll;
use crate::song_select::theme::OverlayColourProvider;
use crate::song_select::ui::*;
use osu_ui::icons::IconStore;
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

/// lazer: `OverlayColourScheme.Green`
pub const GREEN: OverlayColourProvider = OverlayColourProvider { hue: 125 };
/// lazer: ShearedOverlayContainer.PADDING, ModSelectOverlay's header and footer heights
const HEADER_HEIGHT: f32 = 84.0;
const COLUMN_WIDTH: f32 = 320.0;
const COLUMN_HEADER_HEIGHT: f32 = 42.0;
/// lazer: ModSelectOverlay.distance
const DISTANCE: f32 = 700.0;

/// What the overlay tells its host.
#[derive(Clone, Debug, PartialEq)]
pub enum ModSelectEvent {
    /// The set of selected mods or one of their settings changed.
    Changed,
    /// The header's close button, or Escape.
    Close,
    /// The presets osu-rs keeps itself changed (one was added, edited or deleted): the whole list, for the host to save.
    PresetsChanged(Vec<ModPreset>),
}

#[derive(Clone)]
pub(crate) enum PresetPopover {
    Add(Rc<AddPresetUi>),
    Edit(Rc<EditPresetUi>),
}

/// The state behind the panels: one `Mod` per definition (its settings survive deselecting, as lazer's `ModState.Mod`) and which are on.
pub struct Selection {
    pub states: Vec<Mod>,
    pub active: Vec<bool>,
    /// Changes whenever anything about the selection does (the mods or one of their settings): what the footer shows follows it.
    pub version: u64,
    /// Changes only when the list of selected mods does (`SelectedMods.Value`): the customisation panel rebuilds its sections and collapses then,
    /// not when a setting of a selected mod changes (lazer: `ModCustomisationPanel` binds `SelectedMods`, and a setting only changes the mod's bindable).
    pub list_version: u64,
    /// Changes when a setting that reshapes the sections (`ExtendedLimits` moves the difficulty sliders' ranges) changes: the sections are
    /// rebuilt but the panel stays as it is.
    pub rebuild_version: u64,
    pub events: Vec<ModSelectEvent>,
    /// osu-rs: the Fun mods are greyed out and cannot be switched on (default). The slices that compare the overlay with lazer's own
    /// switch it off, as lazer lets every mod be picked.
    pub restrict_fun: bool,
}

impl Selection {
    /// Whether `def` is out of reach (see [`ModDef::is_unavailable`]).
    pub fn is_unavailable(&self, def: &ModDef) -> bool {
        self.restrict_fun && def.is_unavailable()
    }

    pub fn new() -> Selection {
        Selection { states: ModDef::all().iter().map(Mod::new).collect(), active: vec![false; ModDef::all().len()], version: 0, list_version: 0, rebuild_version: 0, events: Vec::new(), restrict_fun: true }
    }

    /// `SelectedMods.Value`: the active mods in column order.
    pub fn selected(&self) -> Vec<Mod> {
        self.states.iter().zip(&self.active).filter(|(_, a)| **a).map(|(m, _)| m.clone()).collect()
    }

    fn changed(&mut self) {
        self.version += 1;
        self.events.push(ModSelectEvent::Changed);
    }

    /// `ModSelectOverlay.updateFromInternalSelection` for a panel that was switched: `active[index] = on`, then
    /// `UserModSelectOverlay.ComputeNewModsFromSelection` removes what the new mod is incompatible with.
    pub fn set_active(&mut self, index: usize, on: bool) {
        // osu-rs: a Fun mod cannot be switched on
        if self.active[index] == on || on && self.is_unavailable(self.states[index].def) {
            return;
        }
        let old = self.selected();
        self.active[index] = on;
        let candidate = self.selected();
        let result = compute_new_mods_from_selection(&old, &candidate);
        for (i, m) in self.states.iter().enumerate() {
            self.active[i] = result.iter().any(|r| r.def.acronym == m.def.acronym);
        }
        self.list_version += 1;
        self.changed();
    }

    /// `SelectedMods.Value = mods` by the overlay itself (a preset panel): the same as from outside, and the host hears of it.
    pub(super) fn set_selected_and_notify(&mut self, mods: &[Mod]) {
        self.set_selected(mods);
        self.changed();
    }

    /// `ModSelectOverlay.DeselectAll`
    pub fn deselect_all(&mut self) {
        if self.active.iter().any(|a| *a) {
            self.active.iter_mut().for_each(|a| *a = false);
            self.list_version += 1;
            self.changed();
        }
    }

    /// `SelectedMods.Value = mods` from outside (`updateFromExternalSelection`): the settings are copied, the rest reset.
    pub fn set_selected(&mut self, mods: &[Mod]) {
        let restrict = self.restrict_fun;
        for (i, m) in self.states.iter_mut().enumerate() {
            // osu-rs: a Fun mod cannot be selected from outside either
            if let Some(s) = mods.iter().find(|s| s.def.acronym == m.def.acronym && !(restrict && s.def.is_unavailable())) {
                *m = s.clone();
                self.active[i] = true;
            } else {
                m.reset();
                self.active[i] = false;
            }
        }
        self.version += 1;
        self.list_version += 1;
    }
}

impl Default for Selection {
    fn default() -> Self {
        Selection::new()
    }
}

/// The textures and sample state the overlay needs.
#[derive(Clone)]
pub struct ModSelectEnv {
    pub parts: PartsEnv,
    pub widgets: WidgetEnv,
    pub chevron_down: Option<Texture>,
    pub times: Option<Texture>,
    pub search: Option<Texture>,
    pub glyphs: Glyphs,
}

impl ModSelectEnv {
    /// Loads the glyphs from the extracted resources in `assets` (`.assets/lazer`).
    pub fn load(assets: &Path, playback: LastHoverPlayback, circulars: Circulars) -> ModSelectEnv {
        let mut textures = TextureStore::new(assets, "resources", 2.0);
        let mod_icon = textures.get("Icons/BeatmapDetails/mod-icon");
        let mod_extender = textures.get("Icons/BeatmapDetails/mod-icon-extender");
        let mut store = IconStore::load(assets).ok();
        let mod_glyphs: Vec<Option<Texture>> = ModDef::all().iter().map(|d| store.as_mut().and_then(|s| s.osu_icon(d.icon))).collect();
        let (chevron_down, times, search) = match store.as_mut() {
            Some(s) => (s.solid('\u{f078}'), s.solid(osu_ui::icons::fa::TIMES), s.solid('\u{f002}')),
            None => (None, None, None),
        };
        let provider = GREEN;
        let widgets = WidgetEnv { circulars: circulars.clone(), glyphs: LoaderGlyphs::load(assets), playback: playback.clone(), out: Outbox::default(), provider };
        ModSelectEnv { parts: PartsEnv { provider, circulars, playback, mod_icon, mod_extender, mod_glyphs: Rc::new(mod_glyphs) }, widgets, chevron_down, times, search, glyphs: Glyphs::load(assets) }
    }
}

pub(super) struct Column {
    /// `UserModColumn`
    pub(super) node: NodeId,
    pub(super) scroll: Scroll,
    pub(super) panels: Vec<ModPanel>,
    /// `TopLevelContent`
    pub(super) top: NodeId,
    /// `ColumnDimContainer`
    pub(super) dim: NodeId,
    /// `ColumnDimContainer.Active`
    pub(super) active: bool,
    /// `ColumnDimContainer.IsHovered`, kept by the dim container's handler
    pub(super) hovered: Rc<Cell<bool>>,
    /// a click the dim container took (`ColumnDimContainer.OnClick`), consumed by `update`
    pub(super) dim_clicked: Rc<Cell<bool>>,
    /// the hover state the dim colour was last set for (an inactive column: `GrayC` when hovered, else `Gray8`)
    pub(super) hover_applied: bool,
    /// the items flow (`ModSearchContainer`)
    pub(super) items: NodeId,
}

enum Control {
    Slider(SliderItem),
    Check(CheckItem),
    Dropdown(Rc<OsuDropdown>, ItemShell),
    Seed(Rc<SeedBox>),
}

struct Section {
    root: NodeId,
    controls: Vec<Control>,
}

/// `ModCustomisationPanel` with its header.
pub(crate) struct Customisation {
    root: NodeId,
    content: NodeId,
    scroll: Scroll,
    sections_flow: NodeId,
    header: NodeId,
    header_background: NodeId,
    header_hover: NodeId,
    header_flash: NodeId,
    header_icon: NodeId,
    header_hovered: bool,
    enabled: Rc<Cell<bool>>,
    expanded: bool,
    sections: Vec<Section>,
    /// the `Selection::version` the sections were built for
    built_for: u64,
    /// the `Selection::rebuild_version` the sections were built for
    built_rebuild: u64,
    leave_ms: f64,
    /// `aboveColumnsContent`: takes the pointer while the panel is expanded
    above: NodeId,
    /// the column scroll and the search box: grey while the panel is expanded (`updateCustomisationVisualState`)
    dimmed: Vec<NodeId>,
    /// a click on the blocking layer (`ModCustomisationPanel.OnClick`)
    collapse_request: Rc<Cell<bool>>,
    /// The seed box that has the keyboard (`SettingsNumberBox`), if any.
    pub(crate) seed_focus: Rc<RefCell<Option<Rc<SeedBox>>>>,
}

/// lazer: `ModSelectHotkeyStyle` (`OsuSetting.ModSelectHotkeyStyle`, default `Sequential`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ModSelectHotkeyStyle {
    /// The keys of a column in order: the n-th key toggles the n-th visible mod.
    #[default]
    Sequential,
    /// Stable's own letters (`ClassicModHotkeyHandler`).
    Classic,
}

pub struct ModSelect {
    /// the columns built, left to right
    column_types: &'static [ModType],
    pub root: NodeId,
    /// `ModColumn.hotkeyStyle`
    hotkey_style: ModSelectHotkeyStyle,
    pub selection: Rc<RefCell<Selection>>,
    env: ModSelectEnv,
    columns: Vec<Column>,
    column_scroll: Scroll,
    header: NodeId,
    above: NodeId,
    close: IconButton,
    pub(crate) custom: Customisation,
    /// `ModSpeedHotkeyHandler`
    pub hotkeys: NodeId,
    key_events: Rc<RefCell<Vec<ModSelectEvent>>>,
    /// `ShearedSearchTextBox`
    pub search: SearchBox,
    /// the search term the columns were last filtered by
    applied_term: String,
    /// when the focus manager drops the focus of a hidden overlay (`PopOut` has run: 216 ms later in lazer)
    blur_at: Option<f64>,
    /// `ColumnFlowContainer` and the `OsuContextMenuContainer` (where `enable_presets` puts the preset column and its menu)
    flow: NodeId,
    /// the overlay's own `OsuContextMenu` (`OsuContextMenuContainer.Menu`): the preset panels' menu
    ctx_menu_parts: crate::song_select::menu::MenuParts,
    /// `ModPresetColumn` (`ShowPresets`): off unless the host asks for it
    preset: Option<PresetColumn>,
    /// the preset actions a key asked for, handled by the next `update`
    pending_presets: Vec<PresetAction>,
    /// the game's `PopoverContainer` (the add preset popover), built with the preset column
    popovers: Option<PopoverContainer>,
    /// the `PopoverContainer` of the main area (`ModSelectOverlay`'s own), its content and its dismiss layer: what `popovers` is made of
    popover_nodes: (NodeId, NodeId, NodeId),
    /// the open `AddPresetPopover` or `EditPresetPopover`
    pub(crate) preset_popover: Option<PresetPopover>,
    /// Enter in the popover (the create/save happens in the next `update`, where the input manager is at hand)
    pending_preset_submit: bool,
    /// the modifier keys held (`InputState.Keyboard.Keys`)
    mods: KeyMods,
    /// the time of the last `update`, for the samples a key plays
    now: f64,
}

fn rel(tree: &mut Tree, n: NodeId, axes: Axes) -> NodeId {
    tree.set_relative_size_axes(n, axes);
    if axes.has(Axes::X) {
        tree.set_width(n, 1.0);
    }
    if axes.has(Axes::Y) {
        tree.set_height(n, 1.0);
    }
    n
}

fn at(tree: &mut Tree, n: NodeId, a: Anchor) -> NodeId {
    tree.set_anchor(n, a);
    tree.set_origin(n, a);
    n
}

fn col(c: Color4) -> ColourInfo {
    ColourInfo::from_color4(c)
}

/// framework: `Colour4.ToHSV` and `FromHSV` (as written there)
fn hsv_of(c: Color4) -> (f32, f32, f32) {
    let (r, g, b) = (c.r, c.g, c.b);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let v = max;
    let s = if max == 0.0 { 0.0 } else { d / max };
    let mut h = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d) % 6.0
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h /= 6.0;
    if h < 0.0 {
        h += 1.0;
    }
    (h, s, v)
}

fn from_hsv(h: f32, s: f32, v: f32) -> Color4 {
    let h6 = h * 6.0;
    let i = h6.floor();
    let f = h6 - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = match (i as i32).rem_euclid(6) {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    Color4::new(r, g, b, 1.0)
}

impl ModSelect {
    /// `new UserModSelectOverlay` under `parent`, loaded and shown (the oracle's frame 0 pushes it).
    // osu-rs: no Fun column (user decision 2026-12-07: a practice client has no Fun mods); `new_with_fun` builds lazer's five columns.
    pub fn new(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: ModSelectEnv) -> ModSelect {
        Self::build(tree, input, parent, env, false)
    }

    /// The overlay as lazer builds it, with the Fun column and every mod pickable: for the compares with the oracle only.
    pub fn new_with_fun(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: ModSelectEnv) -> ModSelect {
        Self::build(tree, input, parent, env, true)
    }

    fn build(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: ModSelectEnv, with_fun: bool) -> ModSelect {
        let p = GREEN;
        let selection = Rc::new(RefCell::new(Selection::new()));
        selection.borrow_mut().restrict_fun = !with_fun;
        let column_types: &'static [ModType] = if with_fun { &ModType::COLUMNS } else { &ModType::COLUMNS[..4] };
        let root = named(tree, parent, "UserModSelectOverlay");
        rel(tree, root, Axes::BOTH);
        let inner = tree.add(root, Kind::Container);
        rel(tree, inner, Axes::BOTH);
        // ShearedOverlayContainer: the dim behind
        let bg = fill_box(tree, inner);
        tree.set_colour(bg, col(Color4::new(p.background6().r, p.background6().g, p.background6().b, 0.75)));
        // the overlay takes the pointer: what is under it (the song select) gets nothing while it is open
        tree.set_input(bg, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        input.set_handler(bg, Box::new(|_, _, ev| matches!(ev.kind, EventKind::Hover | EventKind::MouseDown { .. } | EventKind::Click { .. } | EventKind::Scroll { .. } | EventKind::DoubleClick { .. })));
        // MainAreaContent: `Padding = new MarginPadding { Top = header.Height + PADDING, Bottom = footer + PADDING }`
        let main = tree.add(inner, Kind::Container);
        rel(tree, main, Axes::BOTH);
        tree.set_padding(main, pad(HEADER_HEIGHT + 14.0, 0.0, 64.0, 0.0));
        let ctx_menu = named(tree, main, "OsuContextMenuContainer");
        rel(tree, ctx_menu, Axes::BOTH);
        let ctx_content = tree.add(ctx_menu, Kind::Container);
        rel(tree, ctx_content, Axes::BOTH);
        let popover = named(tree, ctx_content, "PopoverContainer");
        rel(tree, popover, Axes::BOTH);
        let popover_content = tree.add(popover, Kind::Container);
        rel(tree, popover_content, Axes::BOTH);

        // the columns
        let columns_holder = tree.add(popover_content, Kind::Container);
        rel(tree, columns_holder, Axes::BOTH);
        tree.set_relative_position_axes(columns_holder, Axes::BOTH);
        // lazer: `Top = RankingInformationDisplay.HEIGHT + PADDING (50 + 6), Bottom = PADDING (14)`
        tree.set_padding(columns_holder, pad(56.0, 0.0, 14.0, 0.0));
        let mut column_scroll = Scroll::new(tree, input, columns_holder, "ColumnScrollContainer", true);
        rel(tree, column_scroll.root, Axes::BOTH);
        tree.set_masking(column_scroll.root, false);
        let flow = tree.add(column_scroll.content, Kind::FillFlow);
        tree.set_type_name(flow, "ColumnFlowContainer");
        tree.set_anchor(flow, Anchor::BOTTOM_LEFT);
        tree.set_origin(flow, Anchor::BOTTOM_LEFT);
        tree.set_direction(flow, FillDirection::Horizontal);
        tree.set_shear(flow, v2(SHEAR, 0.0));
        tree.set_relative_size_axes(flow, Axes::Y);
        tree.set_height(flow, 1.0);
        tree.set_auto_size_axes(flow, Axes::X);
        tree.set_margin(flow, MarginPadding { left: 70.0, right: 70.0, ..MarginPadding::ZERO });
        tree.set_padding(flow, pad(0.0, 0.0, 10.0, 0.0));
        let mut columns = Vec::new();
        for &ty in column_types {
            columns.push(build_column(tree, input, flow, ty, &env));
        }
        column_scroll.set_scrollbar_visible(true);

        // aboveColumnsContent
        let above = tree.add(popover_content, Kind::Container);
        rel(tree, above, Axes::BOTH);
        tree.set_padding(above, pad(0.0, 100.0, 15.0, 100.0));
        let search = SearchBox::build(tree, input, above, env.search.clone(), p);
        let mut custom = build_customisation(tree, input, above, &env, p);
        // `ModCustomisationPanel.ReceivePositionalInputAt => true` while `HandlePositionalInput` (expanded): the panel is a blocking layer over
        // the whole overlay, and a click on it collapses the panel. `aboveColumnsContent` stands in for it (the same area, in front of the columns).
        custom.above = above;
        custom.dimmed = vec![column_scroll.root, search.root];
        {
            let collapse = custom.collapse_request.clone();
            input.set_handler(
                above,
                Box::new(move |_, _, ev| match &ev.kind {
                    EventKind::Click { .. } => {
                        collapse.set(true);
                        true
                    }
                    EventKind::Hover | EventKind::MouseDown { .. } | EventKind::Scroll { .. } | EventKind::DoubleClick { .. } => true,
                    _ => false,
                }),
            );
        }
        let dismiss = named(tree, popover, "DismissOnMouseDownContainer");
        rel(tree, dismiss, Axes::BOTH);
        let popover_nodes = (popover, popover_content, dismiss);
        let ctx_menu_parts = build_context_menu(tree, input, ctx_menu, p);

        // ShearedOverlayHeader (depth MinValue: after the main area)
        let (header, close) = build_header(tree, input, inner, &env, p);
        let key_events: Rc<RefCell<Vec<ModSelectEvent>>> = Rc::default();
        let hotkeys = named(tree, root, "ModSpeedHotkeyHandler");

        // StartHidden: `PopOut` has run and finished
        tree.set_alpha(root, 0.0);
        tree.set_y(header, -HEADER_HEIGHT);
        tree.set_alpha(above, 0.0);
        tree.set_y(above, -DISTANCE);
        for (i, c) in columns.iter().enumerate() {
            tree.set_alpha(c.top, 0.0);
            tree.set_y(c.top, if i % 2 == 0 { -DISTANCE } else { DISTANCE });
        }
        ModSelect { column_types, root, hotkey_style: ModSelectHotkeyStyle::default(), selection, env, columns, column_scroll, header, above, close, custom, hotkeys, key_events, search, applied_term: String::new(), blur_at: None, flow, ctx_menu_parts, preset: None, pending_presets: Vec::new(), popovers: None, popover_nodes, preset_popover: None, pending_preset_submit: false, mods: KeyMods::default(), now: 0.0 }
    }

    /// The setting's value (`ModColumn` creates its handler again when the bindable changes).
    pub fn set_hotkey_style(&mut self, style: ModSelectHotkeyStyle) {
        self.hotkey_style = style;
    }

    /// `ModSelectOverlay.PopIn`: the overlay fades in, the header and the search row slide in, the columns come from above and below one
    /// after the other. `delay` is added to every start (the frame the oracle's `Show()` ran at has a fractional start).
    pub fn show(&mut self, tree: &mut Tree, delay: f64) {
        const FADE_IN: f64 = 400.0;
        // Fast mode: no stagger and no fade or slide at all.
        let (delay, fade_in) = if crate::fast_mode::is_on() { (0.0, 0.0) } else { (delay, FADE_IN) };
        self.reset_hidden(tree);
        let s = tree.delay(self.root, delay);
        tree.seq_append_op(s, Op::FadeTo { alpha: 1.0, duration: fade_in, easing: Easing::OutQuint });
        let s = tree.delay(self.header, delay);
        tree.seq_append_op(s, Op::MoveToY { y: 0.0, duration: fade_in, easing: Easing::OutQuint });
        let s = tree.delay(self.above, delay);
        tree.seq_append_op(s, Op::FadeTo { alpha: 1.0, duration: fade_in, easing: Easing::OutQuint });
        tree.seq_append_op(s, Op::MoveToY { y: 0.0, duration: fade_in, easing: Easing::OutQuint });
        // lazer: `allFiltered` columns appear at once, the others one after the other, from above and below in turn
        let mut non_filtered = 0usize;
        for c in self.preset.iter().map(|p| &p.col).chain(self.columns.iter()) {
            let all_filtered = !c.panels.is_empty() && c.panels.iter().all(|p| !p.visible);
            let (col_delay, duration) = if all_filtered { (0.0, 0.0) } else { (crate::fast_mode::duration(non_filtered as f64 * 30.0), fade_in) };
            let start_y = if all_filtered { 0.0 } else if non_filtered.is_multiple_of(2) { -DISTANCE } else { DISTANCE };
            tree.set_y(c.top, start_y);
            let s = tree.delay(c.top, delay + col_delay);
            tree.seq_append_op(s, Op::MoveToY { y: 0.0, duration, easing: Easing::OutQuint });
            tree.seq_append_op(s, Op::FadeTo { alpha: 1.0, duration, easing: Easing::OutQuint });
            if !all_filtered {
                non_filtered += 1;
            }
        }
        // `setTextBoxFocus(textSearchStartsActive.Value)`
        self.blur_at = None;
        self.set_text_box_focus(tree, global_text_search_starts_active());
    }

    /// The state `PopOut` leaves (and the one the overlay is built in): invisible, the parts off to their start places.
    fn reset_hidden(&mut self, tree: &mut Tree) {
        for n in [self.root, self.header, self.above] {
            tree.clear_transforms(n, None);
        }
        tree.set_alpha(self.root, 0.0);
        tree.set_y(self.header, -HEADER_HEIGHT);
        tree.set_alpha(self.above, 0.0);
        tree.set_y(self.above, -DISTANCE);
        for (i, c) in self.preset.iter().map(|p| &p.col).chain(self.columns.iter()).enumerate() {
            tree.clear_transforms(c.top, None);
            tree.set_alpha(c.top, 0.0);
            tree.set_y(c.top, if i % 2 == 0 { -DISTANCE } else { DISTANCE });
        }
    }

    /// `ModSelectOverlay.PopOut` (with `ShearedOverlayContainer.PopOut`) and `Hide`'s clearing of the search.
    pub fn hide(&mut self, tree: &mut Tree, now: f64) {
        const FADE_OUT: f64 = 500.0;
        let fade_out = crate::fast_mode::duration(FADE_OUT);
        // ShearedOverlayContainer.PopOut
        tree.apply_op(self.root, Op::FadeOut { duration: fade_out, easing: Easing::OutQuint });
        tree.apply_op(self.header, Op::MoveToY { y: -HEADER_HEIGHT, duration: fade_out, easing: Easing::OutQuint });
        tree.apply_op(self.above, Op::FadeOut { duration: fade_out / 2.0, easing: Easing::OutQuint });
        tree.apply_op(self.above, Op::MoveToY { y: -DISTANCE, duration: fade_out / 2.0, easing: Easing::OutQuint });
        let mut non_filtered = 0usize;
        for c in self.preset.iter().map(|p| &p.col).chain(self.columns.iter()) {
            let all_filtered = !c.panels.is_empty() && c.panels.iter().all(|p| !p.visible);
            let duration = if all_filtered { 0.0 } else { fade_out };
            let y = if all_filtered { 0.0 } else if non_filtered.is_multiple_of(2) { -DISTANCE } else { DISTANCE };
            tree.apply_op(c.top, Op::MoveToY { y, duration, easing: Easing::OutQuint });
            tree.apply_op(c.top, Op::FadeOut { duration, easing: Easing::OutQuint });
            if !all_filtered {
                non_filtered += 1;
            }
        }
        // PopOut collapses immediately. The host stops updating this layer once hidden.
        self.custom.collapse_request.set(false);
        set_expanded(tree, &mut self.custom, false);
        // `Hide()`: `SearchTextBox.Current.Value = string.Empty`
        if self.search.set_text(tree, "") {
            self.apply_search_term(tree);
        }
        // the focus manager lets go of a hidden overlay's text box once it is no longer present
        self.blur_at = Some(now + crate::fast_mode::duration(216.0));
    }

    pub(super) fn update_blur(&mut self, tree: &mut Tree, now: f64) {
        if self.blur_at.is_some_and(|t| now >= t) {
            self.blur_at = None;
            self.set_text_box_focus(tree, false);
        }
    }

    /// `ScheduleAfterChildren(() => { columnScroll.ScrollToEnd(false); columnScroll.ScrollTo(0); })`: the columns scroll in from the right.
    pub fn scroll_in(&mut self, tree: &Tree) {
        let end = self.column_scroll.scrollable_extent(tree);
        self.column_scroll.scroll_to(tree, end, false);
        self.column_scroll.scroll_to(tree, 0.0, true);
    }

    /// The middle of the customisation panel's header (what the pointer hovers to open it), in screen space.
    pub fn customisation_header_point(&self, tree: &Tree) -> Vec2 {
        let q = tree.screen_space_draw_quad(self.custom.root);
        v2((q.tl.x + q.tr.x) / 2.0, q.tl.y + 20.0)
    }

    /// Whether the customisation panel is expanded (`ExpandedState != Collapsed`).
    pub fn customisation_expanded(&self) -> bool {
        self.custom.expanded
    }

    /// The columns scroll's target (`ScrollContainer.Target`).
    #[cfg(test)]
    pub(super) fn column_scroll_target(&self) -> f64 {
        self.column_scroll.target
    }

    /// Changes whenever the selection does.
    pub fn version(&self) -> u64 {
        self.selection.borrow().version
    }

    /// `SelectedMods.Value`.
    pub fn selected(&self) -> Vec<Mod> {
        self.selection.borrow().selected()
    }

    /// Sets the selection from outside (`SelectedMods.Value = mods`).
    pub fn set_selected(&mut self, mods: &[Mod]) {
        self.selection.borrow_mut().set_selected(mods);
    }

    /// The events since the last call.
    pub fn take_events(&mut self) -> Vec<ModSelectEvent> {
        let mut e = std::mem::take(&mut self.selection.borrow_mut().events);
        e.append(&mut self.key_events.borrow_mut());
        e
    }

    /// `ShowPresets`: puts the "Personal Presets" column in front of the mod columns (`ModSelectOverlay.createColumns`). Once.
    pub fn enable_presets(&mut self, tree: &mut Tree, input: &mut InputManager) {
        if self.preset.is_none() {
            let mut col = PresetColumn::build(tree, input, self.flow, self.ctx_menu_parts, &self.env);
            // like the others, the column starts hidden (`StartHidden`)
            tree.set_alpha(col.col.top, 0.0);
            tree.set_y(col.col.top, -DISTANCE);
            col.set_presets(tree, input, Vec::new());
            self.preset = Some(col);
            // the `PopoverContainer` of the overlay's main area (the popovers are added to it)
            let (root, content, dismiss) = self.popover_nodes;
            self.popovers = Some(PopoverContainer::adopt(tree, input, root, content, dismiss));
        }
    }

    /// The presets the column lists (lazer's and osu-rs's), in lazer's order: by name (`OrderBy(preset => preset.Name)`).
    pub fn set_presets(&mut self, tree: &mut Tree, input: &mut InputManager, mut presets: Vec<ModPreset>) {
        presets.sort_by_cached_key(|p| p.name.to_lowercase());
        if let Some(col) = self.preset.as_mut() {
            col.set_presets(tree, input, presets);
            let terms: Vec<&str> = self.applied_term.split(' ').filter(|t| !t.is_empty()).collect();
            col.filter(tree, &terms);
        }
    }

    /// The presets the column shows now.
    pub fn presets(&self) -> &[ModPreset] {
        self.preset.as_ref().map_or(&[], |p| p.presets())
    }

    fn update_presets(&mut self, tree: &mut Tree, input: &mut InputManager) {
        let selected = self.selection.borrow().selected();
        let mut actions = std::mem::take(&mut self.pending_presets);
        if let Some(col) = self.preset.as_mut() {
            actions.extend(col.update(tree, input, &selected));
        }
        for a in actions {
            let Some(col) = self.preset.as_mut() else { return };
            let selected = self.selection.borrow().selected();
            match a {
                PresetAction::Toggle(i) => {
                    if let Some(preset) = col.presets().get(i) {
                        let mods = toggled(preset, &selected);
                        self.selection.borrow_mut().set_selected_and_notify(&mods);
                    }
                }
                PresetAction::Add => {
                    // AddPresetButton.UpdateActiveState: `Active` toggles; active shows the popover, inactive hides it
                    if matches!(self.preset_popover, Some(PresetPopover::Add(_))) {
                        if let Some(p) = self.popovers.as_mut() {
                            p.hide_popover(tree);
                        }
                    } else if let (Some(p), Some(target)) = (self.popovers.as_mut(), self.preset.as_ref().map(|c| c.add_node())) {
                        let mut ui = None;
                        let parts = self.env.parts.clone();
                        p.show_popover(tree, target, |tree, parent| {
                            let (popover, built) = AddPresetUi::build(tree, input, parent, &parts);
                            ui = Some(built);
                            popover
                        });
                        self.preset_popover = ui.map(PresetPopover::Add);
                    }
                }
                PresetAction::Edit(i) => {
                    if let Some(preset) = col.presets().get(i).cloned()
                        && preset.source == PresetSource::Own
                        && let (Some(p), Some(target)) = (self.popovers.as_mut(), col.panel_node(i))
                    {
                        let mut ui = None;
                        let parts = self.env.parts.clone();
                        p.show_popover(tree, target, |tree, parent| {
                            let (popover, built) = EditPresetUi::build(tree, input, parent, preset, &parts);
                            ui = Some(built);
                            popover
                        });
                        self.preset_popover = ui.map(PresetPopover::Edit);
                    }
                }
                PresetAction::Delete(i) => {
                    let mut list = col.presets().to_vec();
                    if list.get(i).is_some_and(|p| p.source == PresetSource::Own) {
                        list.remove(i);
                        self.replace_presets(tree, input, list);
                    }
                }
            }
        }
    }

    /// The popover container's requests (the dismiss layer, Escape), the popover's own frame and the create/save button.
    fn update_preset_popover(&mut self, tree: &mut Tree, input: &mut InputManager, elapsed: f64, now: f64) {
        if let Some(p) = self.popovers.as_mut() {
            p.process_requests(tree, now);
        }
        if self.preset_popover.is_some() && self.popovers.as_ref().is_none_or(|p| p.current_popover().is_none()) {
            // `AddPresetPopover.UpdateState`: hidden, `button.Active.Value = false`
            self.preset_popover = None;
            self.pending_preset_submit = false;
        }
        let add_active = matches!(self.preset_popover, Some(PresetPopover::Add(_)));
        if let Some(c) = self.preset.as_mut() {
            c.set_add_active(add_active);
        }
        match self.preset_popover.clone() {
            Some(PresetPopover::Add(ui)) => {
                ui.update(tree, now);
                if ui.take_create_click() || std::mem::take(&mut self.pending_preset_submit) {
                    self.create_preset(tree, input, &ui);
                }
            }
            Some(PresetPopover::Edit(ui)) => {
                let selected = self.selection.borrow().selected();
                ui.update(tree, now, elapsed, &selected);
                if ui.take_save_click() || std::mem::take(&mut self.pending_preset_submit) {
                    self.save_edited_preset(tree, input, &ui);
                }
            }
            None => {}
        }
    }

    /// `AddPresetPopover.createPreset`: the selected mods without the system ones, under the typed name and description; the popover hides.
    fn create_preset(&mut self, tree: &mut Tree, input: &mut InputManager, ui: &AddPresetUi) {
        let mods: Vec<Mod> = self.selection.borrow().selected().into_iter().filter(|m| m.def.ty != ModType::System).collect();
        let mut list = self.presets().to_vec();
        list.push(ModPreset { name: ui.name(), description: ui.description(), mods, source: PresetSource::Own });
        self.replace_presets(tree, input, list);
        if let Some(p) = self.popovers.as_mut() {
            p.hide_popover(tree);
        }
        self.preset_popover = None;
    }

    /// `EditPresetPopover.save`: updates the edited preset's name, description and `saveableMods`, then hides the popover.
    fn save_edited_preset(&mut self, tree: &mut Tree, input: &mut InputManager, ui: &EditPresetUi) {
        let mut list = self.presets().to_vec();
        if let Some(target) = list.iter_mut().find(|p| *p == ui.original()) {
            target.name = ui.name();
            target.description = ui.description();
            target.mods = ui.mods();
            self.replace_presets(tree, input, list);
        }
        if let Some(p) = self.popovers.as_mut() {
            p.hide_popover(tree);
        }
        self.preset_popover = None;
    }

    /// A change the user made to the list: shown, and told to the host to save.
    fn replace_presets(&mut self, tree: &mut Tree, input: &mut InputManager, list: Vec<ModPreset>) {
        self.set_presets(tree, input, list);
        let own: Vec<ModPreset> = self.presets().iter().filter(|p| p.source == PresetSource::Own).cloned().collect();
        self.key_events.borrow_mut().push(ModSelectEvent::PresetsChanged(own));
    }

    /// Deselects everything (the footer's button).
    pub fn deselect_all(&mut self) {
        self.selection.borrow_mut().deselect_all();
    }

    /// The search box's `Update` (its placeholder text and the caret's beat) runs before the frame's input is handled.
    pub fn before_input(&mut self, tree: &mut Tree, now: f64) {
        self.search.update(tree, now, "tab to search...", "search...");
    }

    /// `UpdateAfterChildren`: the search box's caret and placeholder, once the characters are laid out (run after the frame's layout).
    pub fn after_layout(&mut self, tree: &mut Tree) {
        self.search.update_after_children(tree);
        match &self.preset_popover {
            Some(PresetPopover::Add(ui)) => ui.update_after_children(tree),
            Some(PresetPopover::Edit(ui)) => ui.update_after_children(tree),
            None => {}
        }
        if let Some(p) = self.popovers.as_mut() {
            p.update_after_children(tree);
        }
        for s in &self.custom.sections {
            for ctl in &s.controls {
                match ctl {
                    Control::Seed(sb) => sb.update_after_children(tree),
                    Control::Dropdown(d, _) => d.update_after_children(tree),
                    _ => {}
                }
            }
        }
        self.update_scroll_padding(tree);
    }

    /// `ScrollbarOverlapsContent = false`: the content makes room for a scrollbar while it overflows (a filtered column that fits loses it).
    fn update_scroll_padding(&mut self, tree: &mut Tree) {
        for c in self.columns.iter_mut().chain(self.preset.iter_mut().map(|p| &mut p.col)) {
            let overflow = c.scroll.available_content(tree) > c.scroll.displayable_content(tree) + 1.0;
            tree.set_padding(c.scroll.content, if overflow { pad(0.0, 13.0, 0.0, 0.0) } else { MarginPadding::ZERO });
        }
        let overflow = self.column_scroll.available_content(tree) > self.column_scroll.displayable_content(tree) + 1.0;
        tree.set_padding(self.column_scroll.content, if overflow { pad(0.0, 0.0, 13.0, 0.0) } else { MarginPadding::ZERO });
    }

    /// One frame: panel clicks, panel states, the scrolls and the customisation panel. `elapsed` is ms since the last frame.
    pub fn update(&mut self, tree: &mut Tree, input: &mut InputManager, elapsed: f64, now: f64) {
        self.now = now;
        self.update_blur(tree, now);
        // the close button
        if self.close.clicked.replace(false) {
            self.key_events.borrow_mut().push(ModSelectEvent::Close);
        }
        // panel clicks: `ModSelectPanel.Action`
        for (ci, ty) in self.column_types.iter().enumerate() {
            let defs: Vec<&'static ModDef> = ModDef::of_type(*ty).collect();
            for (pi, def) in defs.iter().enumerate() {
                if self.columns[ci].panels[pi].input.clicked.replace(false) {
                    let idx = def.index();
                    let mut s = self.selection.borrow_mut();
                    let on = !s.active[idx];
                    s.set_active(idx, on);
                }
            }
        }
        if self.preset.is_some() {
            self.update_presets(tree, input);
            self.update_preset_popover(tree, input, elapsed, now);
        }
        let (active, selected) = {
            let s = self.selection.borrow();
            (s.active.clone(), s.selected())
        };
        for (ci, ty) in self.column_types.iter().enumerate() {
            for (pi, def) in ModDef::of_type(*ty).enumerate() {
                let idx = def.index();
                // IncompatibilityDisplayingModPanel.updateIncompatibility
                let incompatible = !selected.is_empty() && selected.iter().all(|m| m.def.acronym != def.acronym) && {
                    let mut with: Vec<Mod> = selected.clone();
                    with.push(self.selection.borrow().states[idx].clone());
                    !is_compatible_set(&with)
                };
                // osu-rs: a Fun mod looks like an incompatible one (grey) all the time
                self.columns[ci].panels[pi].update(tree, active[idx], incompatible || self.selection.borrow().is_unavailable(def));
                let extended = crate::song_select::footer_mods::extended_information(&self.selection.borrow().states[idx]);
                self.columns[ci].panels[pi].set_extended_information(tree, &extended);
            }
        }
        // the scrolls, with `ScrollbarOverlapsContent = false`
        for c in self.columns.iter_mut().chain(self.preset.iter_mut().map(|p| &mut p.col)) {
            c.scroll.update_after_children(tree, elapsed);
        }
        self.column_scroll.update_after_children(tree, elapsed);
        // dim container clicks: `ColumnDimContainer.OnClick` (`RequestScroll` while inactive; the focus drop is the handler's).
        // Consumed only now, after the scroll containers applied this frame's input: the click's MouseDown queued a
        // `target = current` command on the column scroll, which in lazer runs at the MouseDown, before the Click's scroll.
        let scroll_to: Vec<NodeId> = self
            .columns
            .iter_mut()
            .chain(self.preset.iter_mut().map(|p| &mut p.col))
            .filter(|c| c.dim_clicked.replace(false) && !c.active)
            .map(|c| c.dim)
            .collect();
        for dim in scroll_to {
            self.scroll_column_into_view(tree, dim);
        }
        self.update_scroll_padding(tree);
        self.update_column_activity(tree);
        self.update_customisation(tree, input, elapsed, now);
    }

    /// `ColumnScrollContainer.Update`: the columns fully on screen (or being scrolled to) are active, the others fade to Gray8.
    // lazer: ModSelectColumn.cs ModSelectColumn.ReceivePositionalInputAtSubTree (`&& Active.Value`): an inactive column's
    // subtree takes no positional input, so a click on it reaches only its `ColumnDimContainer` (`OnClick` scrolls it into view)
    fn update_column_activity(&mut self, tree: &mut Tree) {
        // lazer: ModSelectOverlay.cs ColumnScrollContainer.Update
        let scroll = &self.column_scroll;
        let extent = scroll.scrollable_extent(tree);
        let width = tree.draw_size(scroll.root).x as f64;
        let left_visible = scroll.current.clamp(0.0, extent.max(0.0));
        let right_visible = left_visible + width;
        let left_move = scroll.current.min(scroll.target);
        let right_move = scroll.current.max(scroll.target) + width;
        let content_quad = tree.screen_space_draw_quad(scroll.content);
        let content_w = tree.draw_size(scroll.content).x;
        if content_w <= 0.0 {
            return;
        }
        let k = (content_quad.tr.x - content_quad.tl.x) / content_w;
        if k <= 0.0 {
            return;
        }
        for c in self.columns.iter_mut().chain(self.preset.iter_mut().map(|p| &mut p.col)) {
            let q = tree.screen_space_draw_quad(c.dim);
            let size = tree.draw_size(c.dim);
            let top_left = ((q.tl.x - content_quad.tl.x) / k) as f64;
            // local (DrawWidth - DrawHeight * SHEAR.X, 0) stays on the top edge: its x is the top-left plus that length
            let bottom_right = top_left + (size.x - size.y * SHEAR) as f64;
            let almost_bigger = |a: f64, b: f64| a - b > -1e-3;
            let definitely_bigger = |a: f64, b: f64| a - b > 1e-3;
            let visible = almost_bigger(top_left, left_visible) && definitely_bigger(right_visible, bottom_right);
            let moving = almost_bigger(top_left, left_move) && definitely_bigger(right_move, bottom_right);
            let active = visible || moving;
            let hovered = c.hovered.get();
            if active != c.active || (!active && hovered != c.hover_applied) {
                if active != c.active {
                    // lazer: ModSelectColumn.ReceivePositionalInputAtSubTree is false while the column is inactive
                    let mut props = tree.node(c.node).input;
                    props.block_positional_subtree = !active;
                    tree.set_input(c.node, props);
                }
                c.active = active;
                c.hover_applied = hovered;
                // lazer: ColumnDimContainer.updateState: White, else GrayC when hovered, else Gray8
                let target = if active {
                    Color4::WHITE
                } else if hovered {
                    Color4::new(0.8, 0.8, 0.8, 1.0)
                } else {
                    Color4::new(0.533_333_36, 0.533_333_36, 0.533_333_36, 1.0)
                };
                tree.apply_op(c.dim, Op::FadeColour { colour: ColourInfo::from_color4(target), duration: 800.0, easing: Easing::OutQuint });
            }
        }
    }

    /// lazer: ModSelectOverlay.cs ColumnDimContainer.load (`RequestScroll`) -> OsuScrollContainer.cs ScrollIntoView with `extraScroll: 140`
    fn scroll_column_into_view(&mut self, tree: &mut Tree, dim: NodeId) {
        let scroll = &self.column_scroll;
        let content_w = tree.draw_size(scroll.content).x;
        if content_w <= 0.0 {
            return;
        }
        let cq = tree.screen_space_draw_quad(scroll.content);
        let k = (cq.tr.x - cq.tl.x) / content_w;
        if k <= 0.0 {
            return;
        }
        let dq = tree.screen_space_draw_quad(dim);
        let min = ((dq.tl.x - cq.tl.x) / k) as f64;
        let max = ((dq.br.x - cq.tl.x) / k) as f64;
        let displayable = scroll.displayable_content(tree) as f64;
        let current = scroll.current;
        let target = if min < current || (min > current && (max - min) > displayable) {
            min - 140.0
        } else if max > current + displayable {
            max - displayable + 140.0
        } else {
            return;
        };
        self.column_scroll.scroll_to(tree, target, true);
    }

    fn update_customisation(&mut self, tree: &mut Tree, input: &mut InputManager, elapsed: f64, now: f64) {
        // a number box with the focus takes the keyboard from the search box (the framework gives the focus to one drawable)
        if self.custom.seed_focus.borrow().is_some() && self.search.has_focus() {
            self.set_text_box_focus(tree, false);
        }
        let (list_version, rebuild_version) = {
            let s = self.selection.borrow();
            (s.list_version, s.rebuild_version)
        };
        let c = &mut self.custom;
        // `updateMods` (the list of selected mods changed) rebuilds the sections and collapses the panel; a setting changing leaves the panel as it is
        let list_changed = c.built_for != list_version;
        if list_changed || c.built_rebuild != rebuild_version {
            c.built_for = list_version;
            c.built_rebuild = rebuild_version;
            // updateCustomisation: enabled when a selected mod has settings; `updateMods` rebuilds the sections and collapses
            let selected = self.selection.borrow().selected();
            let any = selected.iter().any(|m| !m.def.settings.is_empty());
            if let Some(sb) = c.seed_focus.borrow_mut().take() {
                sb.blur(tree);
            }
            for s in c.sections.drain(..) {
                tree.remove(s.root);
            }
            if c.enabled.replace(any) != any {
                let col = if any { Color4::WHITE } else { Color4::new(0.6, 0.6, 0.6, 1.0) };
                tree.apply_op(c.root, Op::FadeColour { colour: ColourInfo::from_color4(col), duration: 300.0, easing: Easing::OutQuint });
                // lazer: ModCustomisationHeader.cs ModCustomisationHeader.LoadComplete
                if any {
                    tree.set_tooltip(c.header, None);
                    let flash = tree.apply_op(c.header_flash, Op::FadeInFromZero { duration: 150.0, easing: Easing::OutQuad });
                    tree.seq_then(flash, 0.0);
                    tree.seq_append_op(flash, Op::FadeOutFromOne { duration: 350.0, easing: Easing::OutQuad });
                } else {
                    tree.set_tooltip_text(c.header, CUSTOMISATION_DISABLED);
                }
            }
            if list_changed {
                set_expanded(tree, c, false);
            }
            for m in &selected {
                if let Some(sec) = build_section(tree, input, c.sections_flow, &self.env, m, self.selection.clone(), c.seed_focus.clone()) {
                    c.sections.push(sec);
                }
            }
        }
        // the header hover opens the panel; leaving it (and the content) for the grace time closes it
        if c.collapse_request.replace(false) && c.expanded {
            set_expanded(tree, c, false);
        }
        // lazer: ModCustomisationHeader.cs ModCustomisationHeader.OnHover, OnHoverLost
        let hovered = tree.node(c.header).input.is_hovered;
        if hovered != c.header_hovered {
            c.header_hovered = hovered;
            if hovered && c.enabled.get() {
                set_expanded(tree, c, true);
                tree.apply_op(c.header_hover, Op::FadeTo { alpha: 0.4, duration: 200.0, easing: Easing::OutQuint });
            } else if !hovered {
                tree.apply_op(c.header_hover, Op::FadeOut { duration: 200.0, easing: Easing::OutQuint });
            }
        }
        if c.expanded {
            // lazer: ModCustomisationPanel.cs FocusGrabbingContainer.Update
            let mouse = tree.to_local_space(c.content, input.state.mouse_position);
            let bounds = tree.draw_rectangle(c.content).inflate(Vec2::splat(40.0));
            if bounds.contains(mouse) || input.dragged().is_some() {
                c.leave_ms = 180.0;
            } else {
                if c.leave_ms <= 0.0 {
                    set_expanded(tree, c, false);
                }
                c.leave_ms -= elapsed;
            }
        }
        // `scrollContainer.Height = Math.Min(AvailableContent, DrawHeight - header_height)`
        let avail = c.scroll.available_content(tree);
        let panel_h = tree.draw_size(c.root).y;
        tree.set_height(c.scroll.root, avail.min(panel_h - 42.0).max(0.0));
        c.scroll.update_after_children(tree, elapsed);
        for s in &c.sections {
            for ctl in &s.controls {
                match ctl {
                    Control::Slider(i) => {
                        i.shell.revert.late_build(tree);
                        i.update(tree, now);
                        i.update_after_children(tree);
                    }
                    Control::Check(i) => {
                        i.shell.revert.late_build(tree);
                        i.update(tree, now);
                    }
                    Control::Dropdown(d, shell) => {
                        shell.revert.late_build(tree);
                        d.update(tree, now);
                        shell.update(tree);
                    }
                    Control::Seed(sb) => {
                        sb.shell.revert.late_build(tree);
                        sb.update(tree, now);
                    }
                }
            }
        }
    }
}

fn set_expanded(tree: &mut Tree, c: &mut Customisation, expanded: bool) {
    if c.expanded == expanded {
        return;
    }
    c.expanded = expanded;
    if !expanded && let Some(sb) = c.seed_focus.borrow_mut().take() {
        sb.blur(tree);
    }
    // updateDisplay
    tree.clear_transforms(c.content, None);
    if expanded {
        tree.set_auto_size_duration(c.content, 400.0);
        tree.set_auto_size_easing(c.content, Easing::OutQuint);
        tree.set_auto_size_axes(c.content, Axes::Y);
        tree.apply_op(c.content, Op::FadeIn { duration: 120.0, easing: Easing::OutQuint });
    } else {
        tree.set_auto_size_axes(c.content, Axes::NONE);
        tree.apply_op(c.content, Op::ResizeHeightTo { height: 42.0, duration: 400.0, easing: Easing::OutQuint });
        tree.apply_op(c.content, Op::FadeOut { duration: 400.0, easing: Easing::OutSine });
    }
    // the blocking layer is on while expanded; the columns and the search box go grey (`ModSelectOverlay.updateCustomisationVisualState`)
    tree.set_input(c.above, InputProps { handle_positional_input: expanded, ..InputProps::DEFAULT });
    let grey = if expanded { Color4::new(0.5, 0.5, 0.5, 1.0) } else { Color4::WHITE };
    for n in &c.dimmed {
        tree.apply_op(*n, Op::FadeColour { colour: ColourInfo::from_color4(grey), duration: 400.0, easing: Easing::OutQuint });
    }
    // ModCustomisationHeader: the chevron flips and the background colour follows
    tree.apply_op(c.header_icon, Op::ScaleTo { scale: if expanded { v2(1.0, -1.0) } else { v2(1.0, 1.0) }, duration: 300.0, easing: Easing::OutQuint });
    let colour = if expanded { GREEN.light4() } else { GREEN.dark3() };
    tree.apply_op(c.header_background, Op::FadeColour { colour: col(colour), duration: 500.0, easing: Easing::OutQuint });
}

fn build_column(tree: &mut Tree, input: &mut InputManager, flow: NodeId, ty: ModType, env: &ModSelectEnv) -> Column {
    let mut column = build_column_shell(tree, input, flow, "UserModColumn", ty.title(), for_mod_type(ty));
    for def in ModDef::of_type(ty) {
        column.panels.push(add_panel(tree, input, column.items, def, &env.parts));
    }
    column
}

/// A `ModSelectColumn` with its header and the empty scrolling flow of items.
pub(super) fn build_column_shell(tree: &mut Tree, input: &mut InputManager, flow: NodeId, type_name: &'static str, title: &str, accent: Color4) -> Column {
    let p = GREEN;
    // ColumnDimContainer
    let dim = named(tree, flow, "ColumnDimContainer");
    tree.set_relative_size_axes(dim, Axes::Y);
    tree.set_height(dim, 1.0);
    tree.set_auto_size_axes(dim, Axes::X);
    let column = named(tree, dim, type_name);
    tree.set_width(column, COLUMN_WIDTH);
    tree.set_relative_size_axes(column, Axes::Y);
    tree.set_height(column, 1.0);
    tree.set_margin(column, MarginPadding { right: 10.0, ..MarginPadding::ZERO });
    let top = tree.add(column, Kind::Container);
    rel(tree, top, Axes::BOTH);
    tree.set_corner_radius(top, PANEL_CORNER_RADIUS);
    tree.set_masking(top, true);
    // header
    let header = tree.add(top, Kind::Container);
    tree.set_relative_size_axes(header, Axes::X);
    tree.set_width(header, 1.0);
    tree.set_height(header, COLUMN_HEADER_HEIGHT + PANEL_CORNER_RADIUS);
    let hb = tree.add(header, Kind::Box);
    tree.set_relative_size_axes(hb, Axes::X);
    tree.set_width(hb, 1.0);
    tree.set_height(hb, COLUMN_HEADER_HEIGHT + PANEL_CORNER_RADIUS);
    tree.set_colour(hb, col(accent));
    // lazer: ModSelectColumn.cs (`triangles = new TrianglesV2 { Velocity = 0.7f, ClampAxes = Axes.Y }`), drawing from the framework's static `RNG`
    let tri = tree.add(header, Kind::Triangles);
    tree.set_type_name(tri, "TrianglesV2");
    {
        let st = tree.triangles_mut(tri);
        st.velocity = 0.7;
        st.clamp_axes = Axes::Y;
    }
    tree.set_triangles_rng(tri, Box::new(crate::rng::next_single));
    tree.set_relative_size_axes(tri, Axes::X);
    tree.set_width(tri, 1.0);
    tree.set_height(tri, COLUMN_HEADER_HEIGHT);
    tree.set_shear(tri, v2(-SHEAR, 0.0));
    let (h, s, v) = hsv_of(accent);
    let tri_colour = from_hsv(h, s + 0.2, v - 0.1);
    tree.set_colour(tri, ColourInfo::gradient_vertical(SrgbColour(tri_colour), SrgbColour(accent)));
    // headerText: the first word SemiBold
    let flow_text = crate::text::add_osu_text_flow(tree, header);
    tree.set_type_name(flow_text.outer, "OsuTextFlowContainer");
    tree.set_relative_size_axes(flow_text.outer, Axes::X);
    tree.set_width(flow_text.outer, 1.0);
    tree.set_text_flow_auto_size_axes(flow_text, Axes::Y);
    at(tree, flow_text.outer, Anchor::CENTRE_LEFT);
    tree.set_shear(flow_text.outer, v2(-SHEAR, 0.0));
    tree.set_padding(flow_text.outer, pad(0.0, 17.0, PANEL_CORNER_RADIUS, 17.0));
    let hfont = font(Typeface::TorusAlternate, 17.0, FontWeight::Regular);
    // `AddText` splits on whitespace; the first word is SemiBold
    let mut words = title.splitn(2, ' ');
    let first = words.next().unwrap_or("");
    let rest = words.next();
    let first_text = if rest.is_some() { format!("{first} ") } else { first.to_string() };
    for n in crate::text::osu_text_flow_add_text(tree, flow_text, &first_text, &hfont, Some(FontWeight::SemiBold)) {
        tree.set_shadow(n, false);
        tree.set_colour(n, col(Color4::BLACK));
    }
    if let Some(r) = rest {
        for n in crate::text::osu_text_flow_add_text(tree, flow_text, r, &hfont, None) {
            tree.set_shadow(n, false);
            tree.set_colour(n, col(Color4::BLACK));
        }
    }
    // content
    let wrap = tree.add(top, Kind::Container);
    rel(tree, wrap, Axes::BOTH);
    tree.set_padding(wrap, pad(COLUMN_HEADER_HEIGHT, 0.0, 0.0, 0.0));
    let content = tree.add(wrap, Kind::Container);
    rel(tree, content, Axes::BOTH);
    tree.set_masking(content, true);
    tree.set_corner_radius(content, PANEL_CORNER_RADIUS);
    tree.set_border_thickness(content, 3.0);
    tree.set_border_colour(content, ColourInfo::gradient_vertical(SrgbColour(p.background4()), SrgbColour(p.background3())));
    let cb = fill_box(tree, content);
    tree.set_colour(cb, col(p.background4()));
    let grid = tree.add(content, Kind::Grid);
    rel(tree, grid, Axes::BOTH);
    tree.set_padding(grid, pad(1.0, 0.0, 3.0, 0.0));
    tree.set_grid_dimensions(grid, &[Dimension::AUTO_SIZE, Dimension::DISTRIBUTED], &[]);
    let control = tree.add_grid_cell(grid, 0, 0, Kind::Container);
    tree.set_relative_size_axes(control, Axes::X);
    tree.set_width(control, 1.0);
    tree.set_padding(control, pad(0.0, 14.0, 0.0, 14.0));
    let cell = tree.add_grid_cell(grid, 1, 0, Kind::Container);
    tree.set_type_name(cell, "OsuScrollContainer");
    rel(tree, cell, Axes::BOTH);
    let scroll = Scroll::on(tree, input, cell, false);
    // the column sits in the horizontal `ColumnScrollContainer`: a drag mostly sideways is that container's
    scroll.handle.set_parent(Some(true));
    let items = tree.add(scroll.content, Kind::FillFlow);
    tree.set_type_name(items, "ModSearchContainer");
    tree.set_relative_size_axes(items, Axes::X);
    tree.set_width(items, 1.0);
    tree.set_auto_size_axes(items, Axes::Y);
    tree.set_direction(items, FillDirection::Vertical);
    tree.set_spacing(items, v2(0.0, 7.0));
    tree.set_padding(items, MarginPadding::all(7.0));
    // ModSelectColumn.Active starts true: white
    // lazer: ModSelectOverlay.cs ColumnDimContainer.OnHover / OnHoverLost (`updateState`); OnHover returns `Active.Value`;
    // OnClick scrolls an inactive column into view (`RequestScroll`, consumed in `update`) and drops the focus
    let hovered = Rc::new(Cell::new(false));
    let dim_clicked = Rc::new(Cell::new(false));
    tree.set_input(dim, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    {
        let (h, c) = (hovered.clone(), dim_clicked.clone());
        input.set_handler(
            dim,
            Box::new(move |_tree, ctx, ev| match &ev.kind {
                EventKind::Hover => {
                    h.set(true);
                    false
                }
                EventKind::HoverLost => {
                    h.set(false);
                    false
                }
                EventKind::Click { button: MouseButton::Left, .. } => {
                    c.set(true);
                    // lazer: ColumnDimContainer.OnClick drops the focus (scheduled, so the click dispatches first)
                    ctx.change_focus(None);
                    true
                }
                _ => false,
            }),
        );
    }
    Column { node: column, scroll, panels: Vec::new(), top, dim, active: true, hovered, dim_clicked, hover_applied: false, items }
}

const CUSTOMISATION_DISABLED: &str = "No mod selected which can be customised.";

fn build_customisation(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &ModSelectEnv, p: OverlayColourProvider) -> Customisation {
    let root = named(tree, parent, "ModCustomisationPanel");
    at(tree, root, Anchor::TOP_RIGHT);
    tree.set_width(root, 400.0);
    tree.set_relative_size_axes(root, Axes::Y);
    tree.set_height(root, 1.0);
    // Enabled = false: `FadeColour(Gray(0.6))`, finished
    tree.set_colour(root, col(Color4::new(0.6, 0.6, 0.6, 1.0)));
    // content (FocusGrabbingContainer), first child: the header has depth MinValue
    let content = named(tree, root, "FocusGrabbingContainer");
    // lazer: ModCustomisationPanel.cs FocusGrabbingContainer inherits InputBlockingContainer.cs OnHover, OnMouseDown and OnClick.
    // A click on empty content can dismiss a dropdown without reaching the panel's outside-click handler.
    tree.set_input(content, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    input.set_handler(content, Box::new(|_, _, ev| matches!(ev.kind, EventKind::Hover | EventKind::MouseDown { .. } | EventKind::Click { .. })));
    tree.set_relative_size_axes(content, Axes::X);
    tree.set_width(content, 1.0);
    tree.set_height(content, 42.0);
    tree.set_border_colour(content, col(p.dark3()));
    tree.set_border_thickness(content, 2.0);
    tree.set_corner_radius(content, 10.0);
    tree.set_masking(content, true);
    tree.set_edge_effect(content, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 20.0, roundness: 5.0, offset: v2(0.0, 5.0), colour: black_a(0.25), hollow: false });
    tree.set_alpha(content, 0.0);
    let cb = fill_box(tree, content);
    tree.set_colour(cb, col(p.dark4()));
    let scroll = Scroll::new(tree, input, content, "OsuScrollContainer", false);
    tree.set_relative_size_axes(scroll.root, Axes::X);
    tree.set_width(scroll.root, 1.0);
    tree.set_margin(scroll.root, MarginPadding { top: 44.0, bottom: 2.0, ..MarginPadding::ZERO });
    let sections_flow = tree.add(scroll.content, Kind::FillFlow);
    tree.set_relative_size_axes(sections_flow, Axes::X);
    tree.set_width(sections_flow, 1.0);
    tree.set_auto_size_axes(sections_flow, Axes::Y);
    tree.set_direction(sections_flow, FillDirection::Vertical);
    tree.set_spacing(sections_flow, v2(0.0, 40.0));
    tree.set_margin(sections_flow, MarginPadding { top: 20.0, bottom: 25.0, ..MarginPadding::ZERO });
    // the header
    let header = named(tree, root, "ModCustomisationHeader");
    tree.set_relative_size_axes(header, Axes::X);
    tree.set_width(header, 1.0);
    tree.set_height(header, 42.0);
    tree.set_corner_radius(header, 10.0);
    tree.set_masking(header, true);
    let enabled = Rc::new(Cell::new(false));
    add_hover_sounds(tree, input, header, HoverSampleSet::Default, true, env.parts.playback.clone(), enabled.clone());
    tree.set_tooltip_text(header, CUSTOMISATION_DISABLED);
    // a clickable that does nothing: the click is used up here and does not reach the panel's own `OnClick` (collapse)
    tree.set_input(header, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    input.set_handler(header, Box::new(|_, _, ev| matches!(ev.kind, EventKind::MouseDown { .. } | EventKind::Click { .. } | EventKind::DoubleClick { .. })));
    let hc = tree.add(header, Kind::Container);
    rel(tree, hc, Axes::BOTH);
    let background = fill_box(tree, hc);
    tree.set_colour(background, col(p.dark3()));
    let hover = fill_box(tree, hc);
    tree.set_colour(hover, col(Color4::new(50.0 / 255.0, 50.0 / 255.0, 50.0 / 255.0, 1.0)));
    tree.set_blending(hover, BlendingParameters::ADDITIVE);
    tree.set_alpha(hover, 0.0);
    let flash = fill_box(tree, hc);
    tree.set_colour(flash, col(white_a(0.4)));
    tree.set_blending(flash, BlendingParameters::ADDITIVE);
    tree.set_alpha(flash, 0.0);
    let label = text(tree, hc, "Customise", font(Typeface::Torus, 20.0, FontWeight::SemiBold));
    at(tree, label, Anchor::CENTRE_LEFT);
    tree.set_use_full_glyph_height(label, false);
    tree.set_margin(label, MarginPadding { left: 20.0, ..MarginPadding::ZERO });
    let icon_box = tree.add(hc, Kind::Container);
    at(tree, icon_box, Anchor::CENTRE_RIGHT);
    tree.set_size(icon_box, v2(16.0, 16.0));
    tree.set_margin(icon_box, MarginPadding { right: 20.0, ..MarginPadding::ZERO });
    let icon = osu_ui::icons::add_sprite_icon(tree, icon_box, env.chevron_down.clone());
    at(tree, icon, Anchor::CENTRE);
    tree.set_relative_size_axes(icon, Axes::BOTH);
    tree.set_size(icon, v2(1.0, 1.0));
    Customisation {
        root,
        content,
        scroll,
        sections_flow,
        header,
        header_background: background,
        header_hover: hover,
        header_flash: flash,
        header_icon: icon,
        header_hovered: false,
        enabled,
        expanded: false,
        sections: Vec::new(),
        built_for: 0,
        built_rebuild: 0,
        leave_ms: 0.0,
        above: parent,
        dimmed: Vec::new(),
        collapse_request: Rc::default(),
        seed_focus: Rc::default(),
    }
}

/// `new ModCustomisationSection(mod, settings)`
fn build_section(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &ModSelectEnv, m: &Mod, selection: Rc<RefCell<Selection>>, seed_focus: Rc<RefCell<Option<Rc<SeedBox>>>>) -> Option<Section> {
    if m.def.settings.is_empty() {
        return None;
    }
    let p = GREEN;
    let root = named(tree, parent, "ModCustomisationSection");
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_width(root, 1.0);
    tree.set_auto_size_axes(root, Axes::Y);
    let flow = tree.add(root, Kind::FillFlow);
    tree.set_relative_size_axes(flow, Axes::X);
    tree.set_width(flow, 1.0);
    tree.set_auto_size_axes(flow, Axes::Y);
    tree.set_direction(flow, FillDirection::Vertical);
    tree.set_spacing(flow, v2(0.0, 8.0));
    tree.set_padding(flow, pad(0.0, 0.0, 0.0, 7.0));
    // shortcut: a section whose controls animate (a dropdown's menu) keeps updating its children: osu-ui's incremental masking pass leaves the flow
    // masked away from the frame the panel was still collapsed (see `osu-ui/src/mask.rs`), lazer's full pass does not; upgrade with the pass
    tree.set_always_update_children(flow, true);
    let title_row = tree.add(flow, Kind::Container);
    tree.set_relative_size_axes(title_row, Axes::X);
    tree.set_width(title_row, 1.0);
    tree.set_auto_size_axes(title_row, Axes::Y);
    tree.set_padding(title_row, pad(0.0, 27.0, 0.0, 20.0));
    tree.set_margin(title_row, MarginPadding { bottom: 4.0, ..MarginPadding::ZERO });
    let name = text(tree, title_row, m.def.name, font(Typeface::TorusAlternate, 20.0, FontWeight::SemiBold));
    at(tree, name, Anchor::CENTRE_LEFT);
    let tiny = add_tiny(tree, title_row, m.def, &env.parts, true);
    at(tree, tiny.root, Anchor::CENTRE_RIGHT);
    tree.set_scale(tiny.root, v2(0.5, 0.5));
    let index = m.def.index();
    let mut controls = Vec::new();
    for (si, def) in m.def.settings.iter().enumerate() {
        let sel = selection.clone();
        let value = m.values[si];
        match (def.kind, value) {
            (SettingKind::Bool { default }, SettingValue::Bool(v)) => {
                let flag = Flag::new(v, default);
                // `ExtendedLimits` moves the ranges of the difficulty sliders, which are built from it: they are rebuilt, the panel stays open
                let reshapes = def.property == "ExtendedLimits";
                flag.on_change(move |b| {
                    let mut s = sel.borrow_mut();
                    s.states[index].values[si] = SettingValue::Bool(b);
                    if reshapes {
                        s.rebuild_version += 1;
                    }
                    s.changed();
                });
                controls.push(Control::Check(CheckItem::new(tree, input, &env.widgets, flow, def.label, flag)));
            }
            (SettingKind::Int { default, min, max, precision }, SettingValue::Int(v)) => {
                let num = Num::new(v as f64, default as f64, min as f64, max as f64, precision as f64, false);
                num.on_change(move |x| {
                    let mut s = sel.borrow_mut();
                    s.states[index].values[si] = SettingValue::Int(x.round() as i32);
                    s.changed();
                });
                controls.push(Control::Slider(SliderItem::new(tree, input, &env.widgets, flow, "ModSettingsSlider", "ModSliderBar", def.label, num, 0.05)));
            }
            (SettingKind::Float { default, min, max, precision }, SettingValue::Float(v)) => {
                let num = Num::new(v as f64, default as f64, min as f64, max as f64, precision as f64, true);
                num.on_change(move |x| {
                    let mut s = sel.borrow_mut();
                    s.states[index].values[si] = SettingValue::Float(x as f32);
                    s.changed();
                });
                controls.push(Control::Slider(SliderItem::new(tree, input, &env.widgets, flow, "ModSettingsSlider", "ModSliderBar", def.label, num, 0.05)));
            }
            (SettingKind::Double { default, min, max, precision }, SettingValue::Double(v)) => {
                let num = Num::new(v, default, min, max, precision, false);
                num.on_change(move |x| {
                    let mut s = sel.borrow_mut();
                    s.states[index].values[si] = SettingValue::Double(x);
                    s.changed();
                });
                let item = SliderItem::new(tree, input, &env.widgets, flow, "ModSettingsSlider", "ModSliderBar", def.label, num, 0.05);
                // lazer: `SettingControlType = typeof(MultiplierSettingsSlider)` on the rate settings; its bar's `TooltipText => $"{base.TooltipText}x"`
                if matches!(def.property, "SpeedChange" | "InitialRate" | "FinalRate") {
                    item.slider.set_tooltip_format(|v| format!("{}x", crate::number_format::to_standard_formatted_string(v, false, false, 5, false)));
                }
                controls.push(Control::Slider(item));
            }
            (SettingKind::Difficulty, SettingValue::Difficulty(v)) => {
                // DifficultyBindable: a number 0..10 whose default is "not overridden"; the slider starts at the map's value, so it
                // shows 0 until moved. `ExtendedLimits` raises the range to the `ExtendedMinValue` / `ExtendedMaxValue` of the bindable
                // (the section is rebuilt when the setting changes, `Selection::rebuild_version`). shortcut: no "unset" step
                // lazer: OsuModDifficultyAdjust (ApproachRate: ExtendedMinValue -10, ExtendedMaxValue 11; the others 0 and 11)
                let (lo, hi) = match (m.bool("ExtendedLimits"), def.property) {
                    (false, _) => (0.0, 10.0),
                    (true, "ApproachRate") => (-10.0, 11.0),
                    (true, _) => (0.0, 11.0),
                };
                let num = Num::new(v.unwrap_or(5.0) as f64, 5.0, lo, hi, 0.1, true);
                num.on_change(move |x| {
                    let mut s = sel.borrow_mut();
                    s.states[index].values[si] = SettingValue::Difficulty(Some(x as f32));
                    s.changed();
                });
                controls.push(Control::Slider(SliderItem::new(tree, input, &env.widgets, flow, "ModSettingsSlider", "ModSliderBar", def.label, num, 0.05)));
            }
            (SettingKind::Enum { values, default: default_name }, SettingValue::Enum(v)) => {
                // lazer: ModSettingsEnumDropdown<T> (a `SettingsEnumDropdown<T>`): the label over an `OsuDropdown`
                let dv = DropValue::new(v, values.iter().position(|x| *x == default_name).unwrap_or(0));
                dv.on_change(move |i| {
                    let mut s = sel.borrow_mut();
                    s.states[index].values[si] = SettingValue::Enum(i);
                    s.changed();
                });
                let shell = ItemShell::new(tree, input, &env.widgets, flow, "ModSettingsEnumDropdown", Bound::Custom(dv.clone()), 16.0);
                let denv = DropdownEnv { provider: GREEN, playback: env.widgets.playback.clone(), chevron_down: env.chevron_down.clone(), chevron_right: env.glyphs.chevron_right.clone() };
                let dd = OsuDropdown::build(tree, input, shell.flow, "ModDropdownControl", values, dv, 200.0, &denv);
                wire_rows(tree, input, &dd);
                // `FlowContent.Insert(-1, labelText)` runs in the item's load, after the control was added
                item_label(tree, shell.flow, def.label);
                controls.push(Control::Dropdown(dd, shell));
            }
            (SettingKind::Seed, SettingValue::Seed(v)) => {
                let slot = seed_focus.clone();
                let sb = SeedBox::new(tree, input, &env.widgets, flow, def.label, v, slot, move |seed| {
                    let mut s = sel.borrow_mut();
                    s.states[index].values[si] = SettingValue::Seed(seed);
                    s.changed();
                });
                controls.push(Control::Seed(sb));
            }
            _ => {}
        }
    }
    let _ = p;
    Some(Section { root, controls })
}

/// A `Bindable<int?>`: the seed, or none.
type Listener = Box<dyn Fn(Option<i32>)>;

pub struct SeedCurrent {
    value: Cell<Option<i32>>,
    version: Cell<u64>,
    listener: RefCell<Option<Listener>>,
}

impl SeedCurrent {
    fn new(value: Option<i32>) -> Rc<SeedCurrent> {
        Rc::new(SeedCurrent { value: Cell::new(value), version: Cell::new(0), listener: RefCell::new(None) })
    }

    fn set(&self, v: Option<i32>) -> bool {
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

impl CustomBound for SeedCurrent {
    fn is_default(&self) -> bool {
        self.value.get().is_none()
    }

    fn set_default(&self) {
        self.set(None);
    }
}

/// A reporter that drops everything (a change the program made, or a focus lost with no input event to play a sample for).
struct Silent;

impl Reporter for Silent {
    fn report(&mut self, _kind: &str, _event: &str, _details: &[(&str, String)]) {}
}

/// lazer: `SettingsNumberBox` (an `OutlinedNumberBox`, `CommitOnFocusLost`): digits (and a leading minus sign) only, on the shared
/// `TextBoxView` (caret, selection, clipboard, word jumps, error flash and key sounds). The text is committed with Enter, or when the focus
/// leaves (Escape, another box, the panel closing). An empty box is "no seed"; text that is not an `int` is dropped on commit
/// (`NotifyInputError`, then `Current.TriggerChange` restores the old text).
// shortcut: the focus leaves on Enter, Escape, another box or the panel closing, not on any click elsewhere in the panel (lazer's
// FocusManager moves it); the colours of the outline and the selection are guesses (LEAD: `OutlinedTextBox` was not read for them)
pub struct SeedBox {
    shell: ItemShell,
    view: RefCell<TextBoxView>,
    outline: NodeId,
    current: Rc<SeedCurrent>,
    shown_version: Cell<u64>,
    outline_focused: Cell<bool>,
}

impl SeedBox {
    #[allow(clippy::too_many_arguments)]
    fn new(tree: &mut Tree, input: &mut InputManager, env: &WidgetEnv, parent: NodeId, label: &str, value: Option<i32>, slot: Rc<RefCell<Option<Rc<SeedBox>>>>, commit: impl Fn(Option<i32>) + 'static) -> Rc<SeedBox> {
        let current = SeedCurrent::new(value);
        *current.listener.borrow_mut() = Some(Box::new(commit));
        let shell = ItemShell::new(tree, input, env, parent, "SettingsNumberBox", Bound::Custom(current.clone()), 16.0);
        let outer = tree.add(shell.flow, Kind::Container);
        tree.set_relative_size_axes(outer, Axes::X);
        tree.set_width(outer, 1.0);
        tree.set_height(outer, 40.0);
        tree.set_corner_radius(outer, 5.0);
        tree.set_masking(outer, true);
        let outline = fill_box(tree, outer);
        tree.set_colour(outline, col(GREEN.light4()));
        let inner = tree.add(outer, Kind::Container);
        rel(tree, inner, Axes::BOTH);
        tree.set_padding(inner, MarginPadding { left: 1.0, right: 1.0, top: 1.0, bottom: 1.0 });
        tree.set_corner_radius(inner, 4.0);
        tree.set_masking(inner, true);
        let mut view = TextBoxView::build(
            tree,
            inner,
            TextBoxCfg {
                font: font(Typeface::Torus, 14.0, FontWeight::Regular),
                font_size: 14.0,
                background: GREEN.dark3(),
                background_focused: GREEN.dark3(),
                selection_colour: GREEN.light1(),
                commit_colour: GREEN.light4(),
                placeholder_text: String::new(),
                placeholder_font: font(Typeface::Torus, 14.0, FontWeight::Regular),
                placeholder_colour: GREEN.light4(),
                placeholder_margin: 0.0,
                placeholder_type: None,
                placeholder_tween: false,
                focused: false,
                text_shear: 0.0,
                caret_start_width: 0.0,
            },
        );
        view.edit = TextEdit::new().with_filter(number_filter).with_length_limit(11);
        let initial = value.map(|v| v.to_string()).unwrap_or_default();
        view.set_text(tree, &initial, &mut Silent);
        view.take_changes();
        // `FlowContent.Insert(-1, labelText)` runs in the item's load, after the control was added
        item_label(tree, shell.flow, label);
        let me = Rc::new(SeedBox { shell, view: RefCell::new(view), outline, current, shown_version: Cell::new(0), outline_focused: Cell::new(false) });
        tree.set_input(outer, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        let handle = me.clone();
        input.set_handler(
            outer,
            Box::new(move |tree, _ctx, ev| match ev.kind {
                EventKind::Click { .. } => {
                    if !handle.has_focus() {
                        // the framework moves the focus: the box that had it commits
                        let before = slot.borrow_mut().replace(handle.clone());
                        if let Some(b) = before {
                            b.blur(tree);
                        }
                        handle.view.borrow_mut().take_focus(tree);
                    }
                    true
                }
                EventKind::MouseDown { .. } | EventKind::DoubleClick { .. } => true,
                _ => false,
            }),
        );
        me
    }

    fn has_focus(&self) -> bool {
        self.view.borrow().has_focus()
    }

    /// Typed text (`TextBox.OnTextInput`).
    fn type_text(&self, tree: &mut Tree, s: &str, to: &mut dyn Reporter) {
        self.view.borrow_mut().insert(tree, s, to);
    }

    /// One IME event for the number box (its filter sanitizes the composition like any other text).
    pub(crate) fn ime(&self, tree: &mut Tree, event: &ImeEvent, to: &mut dyn Reporter) {
        self.view.borrow_mut().ime(tree, event, to);
    }

    /// The IME candidate-window rectangle of the number box, if it has the focus.
    pub(crate) fn ime_rect(&self, tree: &Tree) -> Option<(Vec2, Vec2)> {
        self.view.borrow().ime_rect(tree)
    }

    /// A `PlatformAction` key (arrows, Home, End, Delete, Backspace, Ctrl+A/C/V/X). Returns whether it was handled.
    fn edit_key(&self, tree: &mut Tree, key: EditKey, mods: KeyMods, to: &mut dyn Reporter) -> bool {
        self.view.borrow_mut().edit_key(tree, key, mods, to).0
    }

    /// Enter: `Commit`, then `OnCommit`.
    fn enter(&self, tree: &mut Tree, to: &mut dyn Reporter) {
        self.view.borrow_mut().commit(tree, to);
        self.apply(tree, to);
    }

    /// `Current.Value` from the text: empty is no seed, an `int` is the seed, anything else flashes the box and the old text comes back.
    fn apply(&self, tree: &mut Tree, to: &mut dyn Reporter) {
        let text = self.view.borrow().text().to_string();
        let parsed = if text.is_empty() { Some(None) } else { text.parse::<i32>().ok().map(Some) };
        match parsed {
            Some(v) => {
                self.current.set(v);
            }
            None => {
                let old = self.current.value.get().map(|v| v.to_string()).unwrap_or_default();
                let mut view = self.view.borrow_mut();
                view.notify_input_error(tree, to);
                view.set_text(tree, &old, &mut Silent);
            }
        }
    }

    /// The focus leaves: `CommitOnFocusLost`.
    fn blur(&self, tree: &mut Tree) {
        if !self.has_focus() {
            return;
        }
        self.view.borrow_mut().kill_focus(tree);
        self.apply(tree, &mut Silent);
    }

    /// `Update`: the value changed from outside (the revert button), the outline follows the focus, the caret beats.
    fn update(&self, tree: &mut Tree, now: f64) {
        let mut view = self.view.borrow_mut();
        if self.shown_version.get() != self.current.version.get() {
            self.shown_version.set(self.current.version.get());
            let t = self.current.value.get().map(|v| v.to_string()).unwrap_or_default();
            view.set_text(tree, &t, &mut Silent);
        }
        let focused = view.has_focus();
        if self.outline_focused.replace(focused) != focused {
            tree.set_colour(self.outline, col(if focused { GREEN.light1() } else { GREEN.light4() }));
        }
        view.update(tree, now);
        drop(view);
        self.shell.update(tree);
    }

    fn update_after_children(&self, tree: &mut Tree) {
        self.view.borrow_mut().update_after_children(tree);
    }
}

fn build_context_menu(tree: &mut Tree, input: &mut InputManager, parent: NodeId, p: OverlayColourProvider) -> crate::song_select::menu::MenuParts {
    let _ = p;
    // OsuContextMenu: hidden, `Alpha = 0`, closed
    let menu = named(tree, parent, "OsuContextMenu");
    tree.set_alpha(menu, 0.0);
    let contents = tree.add(menu, Kind::Container);
    tree.set_name(contents, "Our contents");
    rel(tree, contents, Axes::BOTH);
    tree.set_masking(contents, true);
    tree.set_corner_radius(contents, 5.0);
    tree.set_edge_effect(contents, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 4.0, roundness: 0.0, offset: Vec2::ZERO, colour: black_a(0.1), hollow: false });
    let b = fill_box(tree, contents);
    tree.set_colour(b, col(from_hsl_dark()));
    let scroll = Scroll::new(tree, input, contents, "OsuScrollContainer", false);
    rel(tree, scroll.root, Axes::BOTH);
    tree.set_masking(scroll.root, false);
    let items = tree.add(scroll.content, Kind::FillFlow);
    tree.set_type_name(items, "ItemsFlow");
    tree.set_relative_size_axes(items, Axes::X);
    tree.set_width(items, 1.0);
    tree.set_auto_size_axes(items, Axes::Y);
    tree.set_direction(items, FillDirection::Vertical);
    tree.set_padding(items, pad(4.0, 0.0, 4.0, 0.0));
    // lazer never hides the closed menu's scrollbar before the first layout: it shows at its minimum size, 10 x 10 with a draw height of 0 (PROVEN:
    // `reference/golden/mod-select-dropdown/dropdown.json`, `OsuContextMenu`'s `OsuScrollbar`, equal to this one)
    tree.set_alpha(scroll.scrollbar, 1.0);
    let sub = tree.add(menu, Kind::Container);
    tree.set_name(sub, "Sub menu container");
    crate::song_select::menu::MenuParts { menu, contents, background: b, scroll: scroll.root, scroll_content: scroll.content, items, scrollbar: scroll.scrollbar, submenu_container: sub }
}

/// `ThemeColours.ContextMenuBackground` of the oracle's dump (0.133, 0.188, 0.204)
fn from_hsl_dark() -> Color4 {
    Color4::new(0.133, 0.188, 0.204, 1.0)
}

fn build_header(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &ModSelectEnv, p: OverlayColourProvider) -> (NodeId, IconButton) {
    let root = named(tree, parent, "ShearedOverlayHeader");
    at(tree, root, Anchor::TOP_CENTRE);
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_width(root, 1.0);
    tree.set_height(root, HEADER_HEIGHT);
    let outer = tree.add(root, Kind::Container);
    tree.set_relative_size_axes(outer, Axes::X);
    tree.set_width(outer, 1.0);
    tree.set_height(outer, HEADER_HEIGHT);
    tree.set_padding(outer, pad(-14.0, 70.0, 0.0, 70.0));
    let blocking = named(tree, outer, "InputBlockingContainer");
    tree.set_relative_size_axes(blocking, Axes::X);
    tree.set_width(blocking, 1.0);
    tree.set_height(blocking, HEADER_HEIGHT + 14.0);
    tree.set_masking(blocking, true);
    tree.set_corner_radius(blocking, 14.0);
    tree.set_border_thickness(blocking, 2.0);
    tree.set_border_colour(blocking, ColourInfo::gradient_vertical(SrgbColour(Color4::BLACK), SrgbColour(p.dark4())));
    let bb = fill_box(tree, blocking);
    tree.set_colour(bb, col(p.dark4()));
    let content = tree.add(outer, Kind::Container);
    tree.set_relative_size_axes(content, Axes::X);
    tree.set_width(content, 1.0);
    tree.set_height(content, HEADER_HEIGHT);
    tree.set_masking(content, true);
    tree.set_corner_radius(content, 14.0);
    tree.set_border_thickness(content, 2.0);
    tree.set_border_colour(content, ColourInfo::gradient_vertical(SrgbColour(p.dark3()), SrgbColour(p.dark1())));
    tree.set_edge_effect(content, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 3.0, roundness: 0.0, offset: v2(0.0, 1.0), colour: black_a(0.1), hollow: false });
    let cb = fill_box(tree, content);
    tree.set_colour(cb, col(p.dark3()));
    let flow = tree.add(content, Kind::FillFlow);
    at(tree, flow, Anchor::CENTRE_LEFT);
    tree.set_relative_size_axes(flow, Axes::X);
    tree.set_width(flow, 1.0);
    tree.set_auto_size_axes(flow, Axes::Y);
    tree.set_margin(flow, MarginPadding { top: 14.0, ..MarginPadding::ZERO });
    tree.set_padding(flow, pad(0.0, 100.0, 0.0, 100.0));
    tree.set_direction(flow, FillDirection::Vertical);
    text(tree, flow, "Mod Select", font(Typeface::TorusAlternate, 20.0, FontWeight::Regular));
    let desc = crate::text::add_osu_text_flow(tree, flow);
    tree.set_relative_size_axes(desc.outer, Axes::X);
    tree.set_width(desc.outer, 1.0);
    tree.set_text_flow_auto_size_axes(desc, Axes::Y);
    let dfont = font(Typeface::Torus, 12.0, FontWeight::Regular);
    crate::text::osu_text_flow_add_text(tree, desc, "Mods provide different ways to enjoy gameplay. Some have an effect on the score you can achieve during ranked play. Others are just for fun.", &dfont, None);
    let close = IconButton::new(tree, input, &env.widgets, content, env.times.clone());
    at(tree, close.root, Anchor::CENTRE_RIGHT);
    tree.set_scale(close.root, v2(0.6, 0.6));
    tree.set_margin(close.root, MarginPadding { right: 21.0, top: 14.0, ..MarginPadding::ZERO });
    (root, close)
}

// ---- the search box: filtering, preselection, focus and the keys ----

/// lazer: `ModPanel.FilterTerms`
fn filter_terms(def: &ModDef) -> [String; 3] {
    [def.name.to_string(), def.name.replace(' ', ""), def.acronym.to_string()]
}

/// lazer: `SearchContainer.checkTerm` (contiguous): `haystack.Contains(needle, StringComparison.OrdinalIgnoreCase)`
fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

/// lazer: `SearchContainer.matchSubTree` for a `ModPanel`: every term of the search is part of one of the panel's filter terms.
fn mod_matches(def: &ModDef, terms: &[&str]) -> bool {
    let filter = filter_terms(def);
    terms.iter().all(|t| filter.iter().any(|f| contains_ignore_case(f, t)))
}

/// lazer: SequentialModHotkeyHandler.Create
fn sequential_hotkeys(ty: ModType) -> &'static [&'static str] {
    match ty {
        ModType::DifficultyReduction => &["Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P"],
        ModType::DifficultyIncrease => &["A", "S", "D", "F", "G", "H", "J", "K", "L"],
        ModType::Automation => &["Z", "X", "C", "V", "B", "N", "M"],
        _ => &[],
    }
}

/// lazer: ClassicModHotkeyHandler.mod_type_lookup (the acronyms of the mod classes each key lists, subclasses included).
fn classic_hotkey(key: Key) -> Option<&'static [&'static str]> {
    Some(match key.name() {
        "Q" => &["EZ"],
        "W" => &["NF"],
        "E" => &["HT", "DC"],
        "A" => &["HR"],
        "S" => &["SD", "PF"],
        "D" => &["DT", "NC"],
        "F" => &["HD", "TC"],
        "G" => &["FL", "BL"],
        "Z" => &["RX"],
        "V" => &["AT", "CN"],
        _ => return None,
    })
}

/// Keys the focused text box takes as text input (the framework hands `TextInput` to the focused box with the key press).
fn is_text_key(key: Key) -> bool {
    let n = key.name();
    n == "Space" || (n.len() == 1 && n.as_bytes()[0].is_ascii_uppercase()) || n.starts_with("Number")
}

impl ModSelect {
    /// `SearchTextBox.Current.BindValueChanged`: every column filters by the new term, then, with the focus, the preselection follows.
    pub(crate) fn apply_search_term(&mut self, tree: &mut Tree) {
        let term = self.search.text().to_string();
        let terms: Vec<&str> = term.split(' ').filter(|t| !t.is_empty()).collect();
        if let Some(col) = self.preset.as_mut() {
            col.filter(tree, &terms);
        }
        for (ci, ty) in self.column_types.iter().enumerate() {
            let defs: Vec<&'static ModDef> = ModDef::of_type(*ty).collect();
            for (pi, def) in defs.iter().enumerate() {
                let matching = mod_matches(def, &terms);
                self.columns[ci].panels[pi].set_visible(tree, matching);
            }
            // ModColumn.updateState: `Alpha = availableMods.All(mod => !mod.Visible) ? 0 : 1`
            let any = self.columns[ci].panels.iter().any(|p| p.visible);
            tree.set_alpha(self.columns[ci].node, if any { 1.0 } else { 0.0 });
        }
        self.applied_term = term;
        if self.search.has_focus() {
            self.preselect_mod(tree);
        }
    }

    /// lazer: ModSelectOverlay.preselectMod
    fn preselect_mod(&mut self, tree: &mut Tree) {
        let term = self.search.text().to_string();
        // the visible mods of the present columns, in column order
        let mut visible: Vec<(usize, usize, &'static ModDef)> = Vec::new();
        for (ci, ty) in self.column_types.iter().enumerate() {
            if !self.columns[ci].panels.iter().any(|p| p.visible) {
                continue;
            }
            for (pi, def) in ModDef::of_type(*ty).enumerate() {
                if self.columns[ci].panels[pi].visible {
                    visible.push((ci, pi, def));
                }
            }
        }
        // an exact acronym or name match, or otherwise the first visible mod
        let matching = visible
            .iter()
            .find(|(_, _, d)| d.acronym.eq_ignore_ascii_case(&term) || d.name.eq_ignore_ascii_case(&term))
            .or_else(|| visible.first())
            .map(|(c, p, _)| (*c, *p));
        for ci in 0..self.columns.len() {
            for pi in 0..self.columns[ci].panels.len() {
                let on = matching == Some((ci, pi)) && !term.is_empty();
                self.columns[ci].panels[pi].set_preselected(tree, on);
            }
        }
    }

    fn clear_preselection(&mut self, tree: &mut Tree) {
        for c in &mut self.columns {
            for p in &mut c.panels {
                p.set_preselected(tree, false);
            }
        }
    }

    /// lazer: ModSelectOverlay.setTextBoxFocus
    pub fn set_text_box_focus(&mut self, tree: &mut Tree, focus: bool) {
        if focus {
            self.search.take_focus(tree);
            self.preselect_mod(tree);
        } else {
            self.search.kill_focus(tree);
            self.clear_preselection(tree);
        }
    }

    /// Text typed while the overlay is open (`TextInput`): goes to the search box when it has the focus.
    pub fn text_input(&mut self, tree: &mut Tree, s: &str, to: &mut dyn Reporter) {
        match self.preset_popover.clone() {
            Some(PresetPopover::Add(ui)) => {
                ui.type_text(tree, s, to);
                return;
            }
            Some(PresetPopover::Edit(ui)) => {
                ui.type_text(tree, s, to);
                return;
            }
            None => {}
        }
        let seed = self.custom.seed_focus.borrow().clone();
        if let Some(sb) = seed {
            sb.type_text(tree, s, to);
            return;
        }
        if let Some(dd) = self.open_dropdown() {
            // the dropdown's search bar: typed text filters the rows
            dd.type_text(tree, s, to);
            return;
        }
        if self.search.insert(tree, s, to) {
            self.apply_search_term(tree);
        }
    }

    /// `ModSelectOverlay.OnPressed(Select)`
    fn select_pressed(&mut self) -> bool {
        if self.search.text().is_empty() {
            self.key_events.borrow_mut().push(ModSelectEvent::Close);
            return true;
        }
        // `AllAvailableMods.SingleOrDefault(m => m.Preselected.Value)`
        let mut found = None;
        for (ci, ty) in self.column_types.iter().enumerate() {
            for (pi, def) in ModDef::of_type(*ty).enumerate() {
                if self.columns[ci].panels[pi].is_preselected() {
                    found = Some(def.index());
                }
            }
        }
        if let Some(idx) = found {
            let mut s = self.selection.borrow_mut();
            let on = !s.active[idx];
            s.set_active(idx, on);
            drop(s);
            self.search.select_all();
        }
        true
    }

    /// A key release while the overlay is open: only the modifier keys matter (`InputState.Keyboard.Keys`).
    pub fn key_up(&mut self, key: Key) {
        match key {
            Key::LSHIFT | Key::RSHIFT => self.mods.shift = false,
            Key::LCONTROL | Key::RCONTROL => self.mods.ctrl = false,
            Key::LALT | Key::RALT => self.mods.alt = false,
            _ => {}
        }
    }

    /// A key press while the overlay is open, as lazer routes it: an open dropdown, the focused number box or search box (text editing),
    /// then the overlay's own `OnKeyDown` (`Tab`), the `GlobalAction`s (`Select`, `Back`, `DeselectAllMods`) and the column hotkeys.
    /// Returns whether it was handled.
    pub fn key_down(&mut self, tree: &mut Tree, key: Key, to: &mut dyn Reporter) -> bool {
        self.key_down_edit(tree, Some(key), EditKey::parse(key.name()), to)
    }

    /// A key the framework's `Key` table of `osu-ui` has no entry for (Home, End, Delete, Insert): only the text editing and the
    /// dropdown's keys use it.
    pub fn edit_key_down(&mut self, tree: &mut Tree, edit: EditKey, to: &mut dyn Reporter) -> bool {
        self.key_down_edit(tree, None, Some(edit), to)
    }

    /// The dropdown whose menu is open (`Dropdown` takes the keys while its search bar has the focus).
    pub(crate) fn open_dropdown(&self) -> Option<Rc<OsuDropdown>> {
        self.custom.sections.iter().flat_map(|s| s.controls.iter()).find_map(|c| match c {
            Control::Dropdown(d, _) if d.is_open() => Some(d.clone()),
            _ => None,
        })
    }

    fn key_down_edit(&mut self, tree: &mut Tree, key: Option<Key>, edit: Option<EditKey>, to: &mut dyn Reporter) -> bool {
        if let Some(k) = key
            && k.is_modifier()
        {
            match k {
                Key::LSHIFT | Key::RSHIFT => self.mods.shift = true,
                Key::LCONTROL | Key::RCONTROL => self.mods.ctrl = true,
                Key::LALT | Key::RALT => self.mods.alt = true,
                _ => {}
            }
            return false;
        }
        let mods = self.mods;
        // the popover has the focus (`ChangeFocus(nameTextBox)`): its keys first, and the rest of the overlay gets none
        if let Some(pop) = self.preset_popover.clone() {
            let res = match pop {
                PresetPopover::Add(ui) => ui.key_down(tree, key, edit, mods, to),
                PresetPopover::Edit(ui) => ui.key_down(tree, key, edit, mods, to),
            };
            match res {
                PopoverKey::Close => {
                    if let Some(p) = self.popovers.as_mut() {
                        p.hide_popover(tree);
                    }
                    self.preset_popover = None;
                }
                PopoverKey::Create => self.pending_preset_submit = true,
                PopoverKey::Handled | PopoverKey::Ignored => {}
            }
            return true;
        }
        let focused = self.search.has_focus();
        let expanded = self.custom.expanded;
        let seed = self.custom.seed_focus.borrow().clone();
        // an open dropdown menu: its search bar has the focus (`DropdownMenu.OnKeyDown`, the text box's Enter, Back)
        if let Some(dd) = self.open_dropdown() {
            let nav = match (key.map(Key::name), edit) {
                (Some("Up"), _) => Some(NavKey::Up),
                (Some("Down"), _) => Some(NavKey::Down),
                (Some("PageUp"), _) => Some(NavKey::PageUp),
                (Some("PageDown"), _) => Some(NavKey::PageDown),
                (Some("Enter"), _) => Some(NavKey::Enter),
                (Some("Escape"), _) => Some(NavKey::Escape),
                (_, Some(EditKey::Home)) => Some(NavKey::Home),
                (_, Some(EditKey::End)) => Some(NavKey::End),
                _ => None,
            };
            if let Some(n) = nav {
                dd.menu_key(tree, n, self.now, to);
                return true;
            }
            // the search text box's editing keys (`TextBox.OnPressed`)
            if let Some(ek) = edit {
                dd.search_key(tree, ek, mods, to);
                return true;
            }
            return key.is_some_and(is_text_key);
        }
        // `DropdownHeader.OnKeyDown`: Up and Down with the pointer over a closed dropdown's header
        if expanded && let Some(name) = key.map(Key::name) && (name == "Up" || name == "Down") {
            let by = if name == "Up" { -1 } else { 1 };
            let hovered = self.custom.sections.iter().flat_map(|s| s.controls.iter()).find_map(|c| match c {
                Control::Dropdown(d, _) if d.header_hovered() => Some(d.clone()),
                _ => None,
            });
            if let Some(d) = hovered
                && d.header_key(by)
            {
                return true;
            }
        }
        if let Some(sb) = seed {
            // `OsuTextBox` keys of a focused number box
            if let Some(ek) = edit
                && sb.edit_key(tree, ek, mods, to)
            {
                return true;
            }
            if edit == Some(EditKey::BackSpace) {
                return true;
            }
            if key == Some(Key::ENTER) {
                sb.enter(tree, to);
                sb.blur(tree);
                self.custom.seed_focus.borrow_mut().take();
                return true;
            }
            if key == Some(Key::ESCAPE) {
                sb.blur(tree);
                self.custom.seed_focus.borrow_mut().take();
            } else if key.is_some_and(is_text_key) || edit.is_some() {
                return true;
            }
        }
        // framework: ScrollContainer.OnPressed (`PlatformAction.MoveBackwardLine` / `MoveForwardLine`, bound to Home / End): the column scroll
        // container always handles keyboard scrolling (`ReceivePositionalInputAt` is true) and sits before the text box in the key binding
        // queue, so a plain Home or End scrolls the columns and never moves the caret (PROVEN: `reference/golden/mod-select-textbox`, 5000 and 5500 ms)
        if let Some(ek @ (EditKey::Home | EditKey::End)) = edit
            && !mods.shift
            && !mods.ctrl
            && !mods.alt
        {
            let extent = self.column_scroll.scrollable_extent(tree);
            self.column_scroll.scroll_to(tree, if ek == EditKey::Home { 0.0 } else { extent }, true);
            return true;
        }
        // framework: ScrollContainer.OnKeyDown (PageUp / PageDown): the same container handles keyboard scrolling and sits in the
        // non-positional queue before the focused text box (which takes no page keys), so a page key scrolls the columns by one
        // displayable width (`OnUserScroll(Target +/- DisplayableContent)`)
        if let Some(k) = key
            && !self.column_scroll.handle.is_dragging()
            && (k == Key::parse("PageUp") || k == Key::parse("PageDown"))
        {
            let delta = if k == Key::parse("PageDown") { 1.0 } else { -1.0 };
            let page = self.column_scroll.displayable_content(tree) as f64;
            let target = self.column_scroll.target;
            self.column_scroll.scroll_to(tree, target + delta * page, true);
            return true;
        }
        let Some(key) = key else {
            // Home, End, Delete and Insert: text editing of the focused search box
            if focused && let Some(ek) = edit {
                let (handled, changed) = self.search.edit_key(tree, ek, mods, to);
                if changed {
                    self.apply_search_term(tree);
                }
                return handled;
            }
            return false;
        };
        if key == Key::TAB {
            // lazer: ModSelectOverlay.OnKeyDown
            if !expanded {
                self.set_text_box_focus(tree, !focused);
            }
            return true;
        }
        if key == Key::ESCAPE {
            // GlobalAction.Back: the customisation panel first, then the focused text box (`ClearTextOnBackKey`), then the overlay
            if expanded {
                self.custom.collapse_request.set(true);
                return true;
            }
            if focused && self.search.back_pressed(tree, to) {
                self.apply_search_term(tree);
                return true;
            }
            self.key_events.borrow_mut().push(ModSelectEvent::Close);
            return true;
        }
        let backspace = Key::parse("BackSpace");
        if focused {
            if let Some(ek) = edit {
                let (handled, changed) = self.search.edit_key(tree, ek, mods, to);
                if changed {
                    self.apply_search_term(tree);
                }
                if handled || key == backspace {
                    return true;
                }
            }
            if key == Key::ENTER {
                return self.select_pressed();
            }
            return is_text_key(key);
        }
        if key == Key::ENTER || key == Key::SPACE {
            return self.select_pressed();
        }
        if key == backspace {
            // GlobalAction.DeselectAllMods: the footer's button, unless the customisation panel is open
            if !expanded {
                self.deselect_all();
                return true;
            }
            return false;
        }
        // ModPresetColumn.OnKeyDown: the number keys toggle the first ten presets
        if let Some(col) = &self.preset
            && let Some(index) = ["Number1", "Number2", "Number3", "Number4", "Number5", "Number6", "Number7", "Number8", "Number9", "Number0"].iter().position(|k| Key::parse(k) == key)
            && let Some(a) = col.key_action(index)
        {
            self.pending_presets.push(a);
            return true;
        }
        // ModColumn.OnKeyDown: no hotkey with Ctrl, Alt or Super held (a key repeat is not delivered here)
        if self.mods.ctrl || self.mods.alt {
            return false;
        }
        for (ci, ty) in self.column_types.iter().enumerate() {
            // createHotkeyHandler: only the difficulty and automation columns have one
            if sequential_hotkeys(*ty).is_empty() {
                continue;
            }
            let defs: Vec<&'static ModDef> = ModDef::of_type(*ty).collect();
            // the visible mods of the column, in column order
            let visible: Vec<usize> = (0..defs.len()).filter(|pi| self.columns[ci].panels[*pi].visible).collect();
            if self.hotkey_style == ModSelectHotkeyStyle::Classic {
                // lazer: ClassicModHotkeyHandler.HandleModHotkeyPressed
                let Some(acronyms) = classic_hotkey(key) else { continue };
                let matching: Vec<usize> = visible.iter().copied().filter(|pi| acronyms.contains(&defs[*pi].acronym)).map(|pi| defs[pi].index()).collect();
                if matching.is_empty() {
                    continue;
                }
                let mut s = self.selection.borrow_mut();
                if let [only] = matching[..] {
                    let on = !s.active[only];
                    s.set_active(only, on);
                    return true;
                }
                // `allowIncompatibleSelection` is false here (the free mod overlay is not ported): at most one of them is active
                let n = matching.len() as isize;
                let mut current = matching.iter().position(|i| s.active[*i]).map_or(-1, |c| c as isize);
                if current < 0 && self.mods.shift {
                    current = n;
                }
                let to_select = if self.mods.shift { current - 1 } else { current + 1 };
                if (0..n).contains(&current) {
                    s.set_active(matching[current as usize], false);
                }
                if (0..n).contains(&to_select) {
                    s.set_active(matching[to_select as usize], true);
                }
                return true;
            }
            // lazer: SequentialModHotkeyHandler.HandleModHotkeyPressed
            let keys = sequential_hotkeys(*ty);
            let Some(index) = keys.iter().position(|k| Key::parse(k) == key) else { continue };
            if let Some(pi) = visible.get(index) {
                let idx = defs[*pi].index();
                let mut s = self.selection.borrow_mut();
                let on = !s.active[idx];
                s.set_active(idx, on);
                return true;
            }
        }
        false
    }
}

static HOTKEY_STYLE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// The host gives `OsuSetting.ModSelectHotkeyStyle`; every overlay opened afterwards (`ModsLayer::open`) takes it.
pub fn set_global_hotkey_style(style: ModSelectHotkeyStyle) {
    HOTKEY_STYLE.store(style as u8, std::sync::atomic::Ordering::Relaxed);
}

/// The setting as the host last gave it.
pub fn global_hotkey_style() -> ModSelectHotkeyStyle {
    if HOTKEY_STYLE.load(std::sync::atomic::Ordering::Relaxed) == 1 { ModSelectHotkeyStyle::Classic } else { ModSelectHotkeyStyle::Sequential }
}

static TEXT_SEARCH_STARTS_INACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The host gives `OsuSetting.ModSelectTextSearchStartsActive` (default on).
pub fn set_global_text_search_starts_active(on: bool) {
    TEXT_SEARCH_STARTS_INACTIVE.store(!on, std::sync::atomic::Ordering::Relaxed);
}

/// lazer: `ModSelectOverlay.textSearchStartsActive`.
pub fn global_text_search_starts_active() -> bool {
    !TEXT_SEARCH_STARTS_INACTIVE.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
mod hotkey_tests {
    use super::*;

    fn input_dir() -> std::path::PathBuf {
        crate::manifest_dir().join("../../reference/upstream/osu/osu.Game/Overlays/Mods/Input")
    }

    /// The keys `Key.X` names in a C# fragment, in order.
    fn keys_in(s: &str) -> Vec<String> {
        s.split("Key.").skip(1).map(|t| t.chars().take_while(|c| c.is_ascii_alphanumeric()).collect()).collect()
    }

    #[test]
    fn sequential_keys_are_lazers_per_column_rows() {
        let want: [(ModType, &str); 3] = [(ModType::DifficultyReduction, "QWERTYUIOP"), (ModType::DifficultyIncrease, "ASDFGHJKL"), (ModType::Automation, "ZXCVBNM")];
        for (ty, letters) in want {
            let got: String = sequential_hotkeys(ty).iter().map(|k| k.to_string()).collect();
            assert_eq!(got, letters, "{ty:?}");
        }
        for ty in [ModType::Conversion, ModType::Fun, ModType::System] {
            assert!(sequential_hotkeys(ty).is_empty(), "{ty:?} has no hotkeys (NoopModHotkeyHandler)");
        }
    }

    #[test]
    fn sequential_keys_match_the_lazer_source() {
        // lazer: SequentialModHotkeyHandler.Create
        let Ok(src) = std::fs::read_to_string(format!("{}/SequentialModHotkeyHandler.cs", input_dir().display())) else { return };
        let mut rows: Vec<String> = Vec::new();
        for line in src.lines().filter(|l| l.contains("new[] { Key.")) {
            rows.push(keys_in(line).concat());
        }
        let ours: Vec<String> = [ModType::DifficultyReduction, ModType::DifficultyIncrease, ModType::Automation].iter().map(|t| sequential_hotkeys(*t).concat()).collect();
        assert_eq!(rows, ours);
    }

    #[test]
    fn classic_keys_match_the_lazer_source() {
        // lazer: ClassicModHotkeyHandler.mod_type_lookup: the keys and how many mod classes each lists
        let Ok(src) = std::fs::read_to_string(format!("{}/ClassicModHotkeyHandler.cs", input_dir().display())) else { return };
        let mut want: Vec<(String, usize)> = Vec::new();
        for line in src.lines().filter(|l| l.trim_start().starts_with("[Key.")) {
            want.push((keys_in(line)[0].clone(), line.matches("typeof(").count()));
        }
        assert_eq!(want.len(), 10);
        for (k, n) in &want {
            let got = classic_hotkey(Key::parse(k)).unwrap_or_else(|| panic!("no classic binding for {k}"));
            assert_eq!(got.len(), *n, "{k}");
        }
        // and nothing else is bound
        for c in 'A'..='Z' {
            let k = c.to_string();
            assert_eq!(classic_hotkey(Key::parse(&k)).is_some(), want.iter().any(|(w, _)| *w == k), "{k}");
        }
    }

    #[test]
    fn classic_acronyms_are_stables_letters() {
        let table: [(&str, &[&str]); 10] = [("Q", &["EZ"]), ("W", &["NF"]), ("E", &["HT", "DC"]), ("A", &["HR"]), ("S", &["SD", "PF"]), ("D", &["DT", "NC"]), ("F", &["HD", "TC"]), ("G", &["FL", "BL"]), ("Z", &["RX"]), ("V", &["AT", "CN"])];
        for (k, acr) in table {
            assert_eq!(classic_hotkey(Key::parse(k)), Some(acr), "{k}");
        }
    }
}
