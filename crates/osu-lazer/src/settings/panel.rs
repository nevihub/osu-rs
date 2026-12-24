//! lazer's `SettingsPanel` / `SettingsOverlay`: the panel with the sidebar, the sections in a scroll container, the header, the search box
//! and the footer.
//!
//! lazer: osu.Game/Overlays/SettingsPanel.cs, SettingsOverlay.cs, Settings/SettingsHeader.cs, SettingsFooter.cs, Sidebar.cs,
//! SidebarIconButton.cs; osu.Game/Overlays/SectionsContainer (osu.Game/Graphics/Containers/SectionsContainer.cs)
//!
//! shortcut: the header does not collapse when scrolled (lazer's `ExpandableHeader`), the footer's build display opens no changelog, and the
//! search matches the captions and section titles as plain text.

use super::form::*;
use super::keys::{build_key_panel, KeyPanel};
use super::model::SettingsModel;
use super::sections::{build_sections, Section, SectionCtx};
use crate::hover::{add_hover_sounds, HoverSampleSet, LastHoverPlayback};
use crate::player_loader::widgets::{LoadingLayer, PURPLE};
use crate::results::scroll::{Scroll, ScrollCmd};
use crate::report::{Pending, Reporter};
use crate::song_select::ui::*;
use crate::text_box_view::{TextBoxCfg, TextBoxView};
use crate::text_edit::{EditKey, KeyMods};
use crate::text::{add_osu_text_flow, osu_text_flow_add_text};
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub const PANEL_WIDTH: f32 = 400.0;
pub const SIDEBAR_WIDTH: f32 = 170.0;
const HEADER_HEIGHT: f32 = 98.0;
const SEARCH_HEIGHT: f32 = 47.0;
const FOOTER_HEIGHT: f32 = 118.0;
const TRANSITION_MS: f64 = 500.0;

fn pad(top: f32, right: f32, bottom: f32, left: f32) -> MarginPadding {
    MarginPadding { top, right, bottom, left }
}

pub struct PanelOptions {
    pub glyphs: SettingsGlyphs,
    pub version: String,
    /// osu-rs's own settings (presentation, controls, player loader, exclusive audio)
    pub app_extras: bool,
    pub playback: LastHoverPlayback,
    /// shown at once, as the oracle's panel is at its first frame
    pub shown: bool,
}

/// `OsuGameBase.SFX_STEREO_STRENGTH`
const SFX_STEREO_STRENGTH: f64 = 0.6;

struct SidebarButton {
    root: NodeId,
    icon_text: NodeId,
    container: NodeId,
    indicator: NodeId,
    nodes: Vec<NodeId>,
    selected: Cell<Option<bool>>,
}

/// A Maintenance delete button (lazer's `DangerousSettingsButtonV2`s): the host shows the
/// `MassDeleteConfirmationDialog` first and deletes only after the hold-to-confirm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaintenanceKind {
    Beatmaps,
    BeatmapVideos,
    BeatmapOffsets,
    Skins,
    Collections,
    Scores,
    ModPresets,
}

impl MaintenanceKind {
    /// Whether this bulk delete ships enabled. `Skins` and `Scores` do not (osu-rs, user decision
    /// 2026-12-09): deleting every imported skin folder is irreversible and the skins folder can be a
    /// linked or portable stable `Skins` folder this client does not recognise as stable's, and the score
    /// delete sweeps the replay folder, which can be linked to a lazer/stable replays folder — neither can
    /// be proved to hold only osu-rs's own data. Every layer enforces this (the section builds the buttons
    /// disabled, the panel's delete callback drops them, the host refuses the dialog, and the app's
    /// dispatcher refuses the kind), so no dialog or dispatch can reach them.
    pub const fn shipped(self) -> bool {
        !matches!(self, MaintenanceKind::Skins | MaintenanceKind::Scores)
    }

    /// lazer: `DeleteConfirmationContentStrings` (the `MassDeleteConfirmationDialog` body of each button).
    pub fn delete_body(self) -> &'static str {
        match self {
            // osu-rs: every body gains one line at the end, because lazer's wording would mislead here: only
            // osu-rs's own imported/saved data is deleted, the lazer library is read-only and survives.
            MaintenanceKind::Beatmaps => "Are you sure you want to delete all beatmaps?\nOnly beatmaps imported into osu-rs are deleted. Beatmaps in your osu! lazer library are read-only and stay.",
            MaintenanceKind::BeatmapVideos => "Are you sure you want to delete all beatmaps videos? This cannot be undone!\nOnly videos in beatmaps imported into osu-rs are deleted.",
            MaintenanceKind::BeatmapOffsets => "Are you sure you want to reset all local beatmap offsets? This cannot be undone!\nOnly offsets saved by osu-rs are reset. Offsets from your osu! lazer library are read-only and stay in effect.",
            MaintenanceKind::Skins => "Are you sure you want to delete all skins? This cannot be undone!\nOnly skins imported into osu-rs are deleted. Skins in your osu! lazer library are read-only and stay.",
            MaintenanceKind::Collections => "Are you sure you want to delete all collections? This cannot be undone!\nOnly collections saved by osu-rs are deleted. Collections in your osu! lazer library are read-only and stay.",
            MaintenanceKind::Scores => "Are you sure you want to delete all scores? This cannot be undone!\nOnly scores saved by osu-rs are deleted. Scores from your osu! lazer library are read-only and stay.",
            MaintenanceKind::ModPresets => "Are you sure you want to delete all mod presets?\nOnly mod presets saved by osu-rs are deleted. Mod presets in your osu! lazer library are read-only and stay.",
        }
    }
}

/// A Maintenance restore button (lazer's plain `SettingsButtonV2`s, no confirmation dialog).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaintenanceRestore {
    HiddenDifficulties,
    RecentlyDeletedBeatmaps,
    RecentlyDeletedModPresets,
}

/// What the panel did that the host should know about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelEvent {
    /// the player asked to close the panel (a click outside, Escape)
    CloseRequested,
    /// the "Open osu! folder" button was pressed
    OpenFolder,
    /// the "Check for updates" button was pressed
    CheckForUpdates,
    /// the "Browse skins" button was pressed (osu-rs extra)
    BrowseSkins,
    /// the "Clear downloaded skins" button was pressed (osu-rs extra)
    ClearDownloads,
    /// a Maintenance delete button was pressed: show its `MassDeleteConfirmationDialog`
    MaintenanceDelete(MaintenanceKind),
    /// a Maintenance restore button was pressed: undo osu-rs's own soft deletes of that kind
    MaintenanceRestore(MaintenanceRestore),
}

pub struct SettingsPanel {
    pub root: NodeId,
    pub model: Rc<SettingsModel>,
    sx: Sx,
    scroll: Scroll,
    scroll_content: NodeId,
    search_container: NodeId,
    sections: Vec<Section>,
    buttons: Vec<Rc<SidebarButton>>,
    current: Rc<Cell<usize>>,
    pub keys: KeyPanel,
    non_masked: NodeId,
    shown: bool,
    search: SearchParts,
    /// the key samples the search box played, until `take_search_samples`
    search_pending: Pending,
    /// the panel's clock, from the frames' elapsed times (the caret's beat)
    now: f64,
    sections_height: Rc<Cell<f32>>,
    footer_height: f32,
    events: Rc<RefCell<Vec<PanelEvent>>>,
    wheel: Rc<RefCell<Vec<ScrollCmd>>>,
    pending_scroll: Rc<Cell<Option<usize>>>,
    pending_scroll_target: Cell<Option<NodeId>>,
    audio_offset_item: Option<NodeId>,
    keys_request: Rc<Cell<bool>>,
    header: NodeId,
    fixed_header: NodeId,
    header_bg: NodeId,
    header_bg_box: NodeId,
    last_clicked: Option<usize>,
    dim_current: Vec<Cell<Option<bool>>>,
    loading: LoadingLayer,
    /// the pop in and pop out samples the host plays (name, balance)
    pop_samples: RefCell<Vec<(&'static str, f64)>>,
}

struct SearchParts {
    fixed: NodeId,
    /// lazer: `SettingsSearchTextBox` (an `OsuTextBox` with `HoldFocus`)
    view: Rc<std::cell::RefCell<TextBoxView>>,
}

/// A reporter that drops everything (a change the program made, not the player's typing: no sample plays).
struct Silent;

impl Reporter for Silent {
    fn report(&mut self, _kind: &str, _event: &str, _details: &[(&str, String)]) {}
}

impl SettingsPanel {
    pub fn new(tree: &mut Tree, input: &mut InputManager, parent: NodeId, model: Rc<SettingsModel>, opts: PanelOptions) -> SettingsPanel {
        let p = PURPLE;
        let sx = Sx {
            p,
            circulars: Circulars::default(),
            playback: opts.playback.clone(),
            glyphs: Rc::new(opts.glyphs.clone()),
            pollers: Pollers::default(),
            terms: Rc::default(),
        };
        // the panel: Width = WIDTH + sidebar, RelativeSizeAxes = Y
        let root = named(tree, parent, "OracleSettingsPanel");
        tree.set_relative_size_axes(root, Axes::Y);
        tree.set_width(root, PANEL_WIDTH + SIDEBAR_WIDTH);
        tree.set_height(root, 1.0);
        tree.set_input(root, InputProps { handle_positional_input: true, handle_non_positional_input: true, ..InputProps::DEFAULT });
        // NonMaskedContent: the content column to the right of the sidebar
        let non_masked = named(tree, root, "NonMaskedContent");
        tree.set_relative_size_axes(non_masked, Axes::Y);
        tree.set_width(non_masked, PANEL_WIDTH);
        tree.set_height(non_masked, 1.0);
        tree.set_x(non_masked, SIDEBAR_WIDTH);
        // 0: the key binding panel (hidden)
        let keys = build_key_panel(tree, input, &sx, non_masked, &model);
        // 1: the background (twice as wide as the content, anchored right, so it also covers the strip under the sidebar)
        let background = tree.add(non_masked, Kind::Box);
        anchor_origin(tree, background, Anchor::TOP_RIGHT);
        tree.set_relative_size_axes(background, Axes::BOTH);
        tree.set_size(background, v2(1.0, 1.0));
        tree.set_scale(background, v2(2.0, 1.0));
        tree.set_colour(background, col(p.background4()));
        // 2: the loading layer (hidden)
        let loading = LoadingLayer::new(tree, &loader_env(&sx), non_masked, false);
        // 3: the popover container with the sections container
        let popover = named(tree, non_masked, "PopoverContainer");
        tree.set_relative_size_axes(popover, Axes::BOTH);
        tree.set_width(popover, 1.0);
        tree.set_height(popover, 1.0);
        let holder = tree.add(popover, Kind::Container);
        tree.set_relative_size_axes(holder, Axes::BOTH);
        tree.set_width(holder, 1.0);
        tree.set_height(holder, 1.0);
        let sections_container = named(tree, holder, "SettingsSectionsContainer");
        tree.set_relative_size_axes(sections_container, Axes::BOTH);
        tree.set_width(sections_container, 1.0);
        tree.set_height(sections_container, 1.0);
        tree.set_masking(sections_container, true);
        // lazer: SettingsPanel.cs `MaskingSmoothness = 0` (the framework clamps it to 0.01)
        tree.set_masking_smoothness(sections_container, 0.0);
        tree.set_edge_effect(
            sections_container,
            EdgeEffect { kind: EdgeEffectType::Shadow, radius: 10.0, roundness: 0.0, offset: Vec2::ZERO, colour: Color4::new(0.0, 0.0, 0.0, 0.2), hollow: true },
        );
        let dismiss = named(tree, popover, "DismissOnMouseDownContainer");
        tree.set_relative_size_axes(dismiss, Axes::BOTH);
        tree.set_width(dismiss, 1.0);
        tree.set_height(dismiss, 1.0);

        // the scroll container (UserTrackingScrollContainer), padded by the fixed header
        let scroll = Scroll::new(tree, input, sections_container, "UserTrackingScrollContainer", false);
        tree.set_relative_size_axes(scroll.root, Axes::BOTH);
        tree.set_width(scroll.root, 1.0);
        tree.set_height(scroll.root, 1.0);
        tree.set_padding(scroll.root, pad(SEARCH_HEIGHT, 0.0, 0.0, 0.0));
        let mut scroll = scroll;
        scroll.set_scrollbar_visible(false);
        let scroll_content = scroll.content;
        tree.set_auto_size_axes(scroll_content, Axes::NONE);
        let search_container = tree.add(scroll_content, Kind::FillFlow);
        tree.set_type_name(search_container, "SearchContainer");
        tree.set_relative_size_axes(search_container, Axes::X);
        tree.set_width(search_container, 1.0);
        tree.set_auto_size_axes(search_container, Axes::Y);
        tree.set_direction(search_container, FillDirection::Vertical);
        // lazer: the sections start below the header (the scroll's `Content` is offset by the header's height)
        tree.set_y(search_container, HEADER_HEIGHT);
        let keys_request: Rc<Cell<bool>> = Rc::default();
        let events: Rc<RefCell<Vec<PanelEvent>>> = Rc::default();
        let ids = {
            let r = keys_request.clone();
            let ev = events.clone();
            let ctx = SectionCtx {
                model: &model,
                app_extras: opts.app_extras,
                open_keys: Rc::new(move || r.set(true)),
                open_folder: Rc::new({ let ev = ev.clone(); move || ev.borrow_mut().push(PanelEvent::OpenFolder) }),
                browse_skins: Rc::new({ let ev = ev.clone(); move || ev.borrow_mut().push(PanelEvent::BrowseSkins) }),
                clear_downloads: Rc::new({ let ev = ev.clone(); move || ev.borrow_mut().push(PanelEvent::ClearDownloads) }),
                check_updates: Rc::new({ let ev = ev.clone(); move || ev.borrow_mut().push(PanelEvent::CheckForUpdates) }),
                maintenance_delete: {
                    let ev = ev.clone();
                    // a kind that does not ship (Delete ALL skins / scores) never becomes an event, even
                    // if a section wired its button by mistake: the button is built disabled as well
                    Rc::new(move |kind| {
                        if kind.shipped() {
                            ev.borrow_mut().push(PanelEvent::MaintenanceDelete(kind));
                        }
                    })
                },
                maintenance_restore: Rc::new(move |kind| ev.borrow_mut().push(PanelEvent::MaintenanceRestore(kind))),
            };
            build_sections(tree, input, &sx, search_container, &ctx)
        };
        let sections = ids;
        let audio_offset_item = sx.terms.borrow().iter().find(|(_, term)| term == "audio offset").map(|(id, _)| *id);

        // the footer
        let footer = named(tree, scroll_content, "OsuContextMenuContainer");
        anchor_origin(tree, footer, Anchor::BOTTOM_LEFT);
        tree.set_relative_size_axes(footer, Axes::X);
        tree.set_width(footer, 1.0);
        tree.set_height(footer, FOOTER_HEIGHT);
        build_footer(tree, input, &sx, footer, &opts);

        // 1: the header background (a container as high as the header and the search box)
        let header_bg = tree.add(sections_container, Kind::Container);
        tree.set_relative_size_axes(header_bg, Axes::X);
        tree.set_width(header_bg, 1.0);
        tree.set_height(header_bg, HEADER_HEIGHT + SEARCH_HEIGHT);
        let header_bg_box = fill_box(tree, header_bg);
        tree.set_colour(header_bg_box, col(sx.p.background5()));
        tree.set_alpha(header_bg_box, 0.0);
        // 2: the header
        let header = build_header(tree, &sx, sections_container);
        // 3: the fixed header with the search box
        let search = build_search(tree, &sx, sections_container);
        // the search box's mouse handling (click places the caret, drag selects, double-click the word)
        {
            let box_root = search.view.borrow().root;
            tree.set_input(box_root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
            crate::text_box_view::install_mouse_handler(input, box_root, search.view.clone());
        }

        // the sidebar
        let current = Rc::new(Cell::new(0usize));
        let pending_scroll: Rc<Cell<Option<usize>>> = Rc::new(Cell::new(None));
        let (sidebar, buttons) = build_sidebar(tree, input, &sx, root, &sections, current.clone(), pending_scroll.clone());

        // wheel over the sections
        let wheel = scroll.wheel_inbox();
        {
            let drag = scroll.handle.clone();
            tree.set_input(scroll.root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
            input.set_handler(
                scroll.root,
                Box::new(move |tree, _ctx, ev| match ev.kind {
                    EventKind::Scroll { delta, precise } => drag.wheel(delta, precise),
                    _ => drag.handle(tree, ev),
                }),
            );
        }
        {
            // a click on the strip of the popover container outside the content closes the panel: handled by the host (it knows the screen)
            let _ = dismiss;
        }
        let _ = sidebar;
        let fixed_header = search.fixed;
        let mut panel = SettingsPanel {
            root,
            model,
            sx,
            scroll,
            scroll_content,
            search_container,
            sections,
            buttons,
            current,
            keys,
            non_masked,
            shown: false,
            search,
            search_pending: Pending::default(),
            now: 0.0,
            sections_height: Rc::default(),
            footer_height: FOOTER_HEIGHT,
            events,
            wheel,
            pending_scroll,
            pending_scroll_target: Cell::new(None),
            audio_offset_item,
            keys_request,
            header,
            fixed_header,
            header_bg,
            header_bg_box,
            last_clicked: None,
            dim_current: Vec::new(),
            loading,
            pop_samples: RefCell::new(Vec::new()),
        };
        panel.dim_current = (0..panel.sections.len()).map(|_| Cell::new(None)).collect();
        // dim handlers: a click on a section that is not the current one scrolls to it
        panel.wire_section_clicks(tree, input);
        if opts.shown {
            panel.shown = true;
        } else {
            tree.set_x(root, -(PANEL_WIDTH + SIDEBAR_WIDTH));
        }
        panel
    }

    fn wire_section_clicks(&self, tree: &mut Tree, input: &mut InputManager) {
        for (i, s) in self.sections.iter().enumerate() {
            let (cur, pend) = (self.current.clone(), self.pending_scroll.clone());
            tree.set_input(s.dim, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
            input.set_handler(
                s.dim,
                Box::new(move |_tree, _ctx, ev| match &ev.kind {
                    EventKind::Click { button: MouseButton::Left, .. } => {
                        if cur.get() != i {
                            pend.set(Some(i));
                        }
                        true
                    }
                    // the dim swallows the pointer over a section that is not the current one
                    EventKind::Hover | EventKind::MouseDown { .. } | EventKind::Scroll { .. } if cur.get() != i => !matches!(ev.kind, EventKind::Scroll { .. }),
                    _ => false,
                }),
            );
        }
    }

    pub fn is_shown(&self) -> bool {
        self.shown
    }

    /// `SettingsOverlay.Show`: the panel slides in.
    pub fn show(&mut self, tree: &mut Tree) {
        if self.shown {
            return;
        }
        self.shown = true;
        // lazer: SettingsPanel.PopInSampleName, PopInOutSampleBalance (OsuFocusedOverlayContainer plays it from PopIn)
        self.pop_samples.borrow_mut().push(("UI/settings-pop-in", -SFX_STEREO_STRENGTH));
        tree.apply_op(self.root, Op::MoveToX { x: 0.0, duration: crate::fast_mode::duration(TRANSITION_MS), easing: Easing::OutQuint });
    }

    /// lazer: `SettingsOverlay.ShowAtControl<AudioOffsetAdjustControl>()`: clears search, opens the panel, and scrolls to Audio offset.
    pub fn show_at_offset(&mut self, tree: &mut Tree) {
        // lazer: SearchTextBox.Current.SetDefault()
        if self.search.view.borrow_mut().set_text(tree, "", &mut Silent) {
            self.apply_search(tree);
        }
        self.show(tree);
        self.last_clicked = None;
        self.pending_scroll_target.set(self.audio_offset_item);
    }

    pub fn audio_offset_item(&self) -> Option<NodeId> {
        self.audio_offset_item
    }

    pub fn scroll_position(&self) -> f64 {
        self.scroll.current
    }

    /// Puts a panel built again where the one before it was: its search and then its scroll.
    pub fn restore_view(&mut self, tree: &mut Tree, search: &str, scroll: f64) {
        if self.search.view.borrow_mut().set_text(tree, search, &mut Silent) {
            self.apply_search(tree);
        }
        // the scroll clamps to the content, whose height `update` sets from the laid-out sections
        tree.update();
        self.update(tree);
        tree.update();
        self.scroll.scroll_to(tree, scroll, false);
    }

    /// The samples the panel's own opening and closing played since the last call (`(name, balance)`).
    pub fn take_pop_samples(&self) -> Vec<(&'static str, f64)> {
        std::mem::take(&mut *self.pop_samples.borrow_mut())
    }

    /// `SettingsOverlay.Hide`: the panel slides out.
    pub fn hide(&mut self, tree: &mut Tree) {
        if !self.shown {
            return;
        }
        self.shown = false;
        self.pop_samples.borrow_mut().push(("UI/overlay-pop-out", -SFX_STEREO_STRENGTH));
        self.keys.hide(tree);
        tree.apply_op(self.root, Op::MoveToX { x: -(PANEL_WIDTH + SIDEBAR_WIDTH), duration: crate::fast_mode::duration(TRANSITION_MS), easing: Easing::OutQuint });
    }

    /// Shown, or still sliding in or out.
    pub fn is_visible(&self, tree: &Tree) -> bool {
        self.shown || tree.node(self.root).position.x > -(PANEL_WIDTH + SIDEBAR_WIDTH) + 0.5
    }

    /// lazer: the settings overlay's Back action (Escape): a waiting key row, then the key panel, then the overlay itself close.
    /// Returns true when the overlay closed. A waiting key row takes the key itself (send it to the input first).
    pub fn escape(&mut self, tree: &mut Tree) -> bool {
        if self.keys.is_listening() {
            return false;
        }
        if self.keys.is_shown() {
            self.keys.hide(tree);
            return false;
        }
        self.hide(tree);
        true
    }

    /// Is `screen` over the panel (the part that is on screen)?
    pub fn contains(&self, tree: &Tree, screen: Vec2) -> bool {
        self.shown && tree.receive_positional_input_at(self.root, screen)
    }

    pub fn take_events(&self) -> Vec<PanelEvent> {
        std::mem::take(&mut *self.events.borrow_mut())
    }

    pub fn open_keys(&self, tree: &mut Tree) {
        self.keys.show(tree);
    }

    /// The pollers and `Update` of the panel: values, the current section, the search.
    pub fn update(&mut self, tree: &mut Tree) {
        self.sx.run_pollers(tree);
        self.sx.circulars.update(tree);
        // the scroll content: sections, then the footer
        let h = tree.draw_size(self.search_container).y;
        self.sections_height.set(h);
        tree.set_height(self.scroll_content, HEADER_HEIGHT + h + self.footer_height);
        if self.keys_request.replace(false) {
            self.keys.show(tree);
        }
        if let Some(i) = self.pending_scroll.take() {
            self.pending_scroll_target.set(None);
            self.scroll_to_section(tree, i);
        }
        if self.wheel.borrow().iter().any(|c| matches!(c, ScrollCmd::Wheel { .. } | ScrollCmd::Drag { .. } | ScrollCmd::Scrollbar { .. })) {
            // the player scrolls by hand: the clicked section no longer holds the selection
            self.last_clicked = None;
            self.pending_scroll_target.set(None);
        }
        self.update_current(tree);
    }

    /// `ScrollContainer.UpdateAfterChildren`
    pub fn update_after_children(&mut self, tree: &mut Tree, elapsed: f64) -> bool {
        self.now += elapsed;
        self.search.view.borrow_mut().update(tree, self.now);
        self.search.view.borrow_mut().update_after_children(tree);
        let expected_h = HEADER_HEIGHT + tree.draw_size(self.search_container).y + self.footer_height;
        if (tree.draw_size(self.scroll_content).y - expected_h).abs() <= 1.0
            && let Some(target) = self.pending_scroll_target.take()
        {
            self.scroll_to_control(tree, target);
        }
        let keys = self.keys.update_after_children(tree, elapsed);
        self.scroll.update_after_children(tree, elapsed) | keys
    }

    /// lazer: SectionsContainer.ScrollTo(Drawable target): `scrollContainer.GetChildPosInContent(target) - scrollContainer.DisplayableContent * 0.1`.
    pub fn scroll_to_control(&mut self, tree: &mut Tree, target: NodeId) {
        let pos = tree.to_local_space(self.scroll_content, tree.to_screen_space(target, Vec2::ZERO)).y;
        let target_scroll = pos - self.scroll.displayable_content(tree) * 0.1;
        let extent = self.scroll.scrollable_extent(tree);
        self.scroll.scroll_to(tree, (target_scroll as f64).clamp(0.0, extent), true);
    }

    /// lazer: SectionsContainer.ScrollTo(section): the section's position in the content less a tenth of the visible height; past the end, the end.
    pub fn scroll_to_section(&mut self, tree: &mut Tree, i: usize) {
        self.last_clicked = Some(i);
        let target = self.scroll_target(tree, i);
        if target as f64 > self.scroll.scrollable_extent(tree) {
            let e = self.scroll.scrollable_extent(tree);
            self.scroll.scroll_to(tree, e, true);
        } else {
            self.scroll.scroll_to(tree, target as f64, true);
        }
    }

    /// The same without the scroll animation (the scripted check).
    pub fn scroll_to_section_now(&mut self, tree: &mut Tree, i: usize) {
        self.last_clicked = Some(i);
        let target = self.scroll_target(tree, i);
        let e = self.scroll.scrollable_extent(tree);
        self.scroll.scroll_to(tree, (target as f64).min(e), false);
    }

    fn scroll_target(&self, tree: &Tree, i: usize) -> f32 {
        HEADER_HEIGHT + self.section_top(tree, i) - self.scroll.displayable_content(tree) * 0.1
    }

    /// The section's top in the search container (the flow's layout position).
    fn section_top(&self, tree: &Tree, i: usize) -> f32 {
        tree.draw_position(self.sections[i].root).y
    }

    /// lazer: SectionsContainer.Update: the header scrolls away, and the selected section follows the scroll.
    fn update_current(&mut self, tree: &mut Tree) {
        let scroll = self.scroll.current;
        let offset = (scroll as f32).clamp(0.0, HEADER_HEIGHT);
        tree.set_y(self.header, -offset);
        tree.set_y(self.fixed_header, -offset + HEADER_HEIGHT);
        tree.set_y(self.header_bg, -offset);
        // lazer: SettingsPanel.cs SettingsSectionsContainer.UpdateAfterChildren: `HeaderBackground.Alpha = -ExpandableHeader.Y / ExpandableHeader.LayoutSize.Y`
        tree.set_alpha(self.header_bg_box, offset / HEADER_HEIGHT);
        let displayable = self.scroll.displayable_content(tree);
        let smallest = (0..self.sections.len()).map(|i| tree.draw_size(self.sections[i].root).y).fold(f32::MAX, f32::min);
        let lenience = (smallest / 2.0).min(displayable * 0.05);
        let centre = SEARCH_HEIGHT + displayable * 0.1 + lenience;
        let n = self.sections.len();
        let extent = self.scroll.scrollable_extent(tree);
        let cur = if let Some(c) = self.last_clicked {
            c
        } else if scroll <= 1e-7 {
            0
        } else if scroll >= extent - 1e-7 && extent > 0.0 {
            n - 1
        } else {
            let mut c = 0;
            for i in 0..n {
                if HEADER_HEIGHT + self.section_top(tree, i) - scroll as f32 - centre <= 0.0 {
                    c = i;
                } else {
                    break;
                }
            }
            c
        };
        self.current.set(cur);
        for (i, s) in self.sections.iter().enumerate() {
            let is_cur = i == cur;
            if self.dim_current[i].get() != Some(is_cur) {
                let first = self.dim_current[i].get().is_none();
                self.dim_current[i].set(Some(is_cur));
                tree.apply_op(s.dim, Op::FadeTo { alpha: if is_cur { 0.0 } else { 0.8 }, duration: 300.0, easing: Easing::OutQuint });
                // `ShouldBeConsideredForInput`: only the current section's content takes input; the dim takes the click of the others
                tree.set_input(s.dim, InputProps { handle_positional_input: !is_cur, ..InputProps::DEFAULT });
                if first {
                    fin(tree, s.dim);
                }
            }
        }
        for (i, b) in self.buttons.iter().enumerate() {
            let sel = i == cur;
            if b.selected.get() != Some(sel) {
                let first = b.selected.get().is_none();
                b.selected.set(Some(sel));
                let p = self.sx.p;
                let colour = if sel { Color4::WHITE } else { p.light3() };
                tree.apply_op(b.container, Op::FadeColour { colour: col(colour), duration: 300.0, easing: Easing::OutQuint });
                tree.apply_op(b.indicator, Op::FadeTo { alpha: if sel { 1.0 } else { 0.0 }, duration: 300.0, easing: Easing::OutQuint });
                if first {
                    fin(tree, b.container);
                    fin(tree, b.indicator);
                }
                let _ = (&b.icon_text, &b.nodes, b.root);
            }
        }
    }

    /// Typed characters for the search box.
    pub fn type_text(&mut self, tree: &mut Tree, s: &str) {
        let s: String = s.chars().filter(|c| !c.is_control()).collect();
        self.search.view.borrow_mut().set_clock(self.now);
        if self.search.view.borrow_mut().insert(tree, &s, &mut self.search_pending) {
            self.apply_search(tree);
        }
    }

    /// One IME event for the search box.
    pub fn ime(&mut self, tree: &mut Tree, event: &ImeEvent) {
        self.search.view.borrow_mut().set_clock(self.now);
        let before = self.search.view.borrow().text().to_string();
        self.search.view.borrow_mut().ime(tree, event, &mut self.search_pending);
        if self.search.view.borrow().text() != before {
            self.apply_search(tree);
        }
    }

    /// The IME candidate-window rectangle of the search box, if it has the focus.
    pub fn ime_rect(&self, tree: &Tree) -> Option<(Vec2, Vec2)> {
        self.search.view.borrow().ime_rect(tree)
    }

    pub fn backspace(&mut self, tree: &mut Tree) {
        self.search.view.borrow_mut().set_clock(self.now);
        let (_, changed) = self.search.view.borrow_mut().edit_key(tree, EditKey::BackSpace, KeyMods::default(), &mut self.search_pending);
        if changed {
            self.apply_search(tree);
        }
    }

    pub fn search_text(&self) -> String {
        self.search.view.borrow().text().to_string()
    }

    /// The key samples the search box played since the last call: `(name, frequency)`.
    pub fn take_search_samples(&mut self) -> Vec<(String, f64)> {
        std::mem::take(&mut self.search_pending.0)
            .into_iter()
            .filter(|e| e.kind == "sample")
            .map(|e| (e.event, e.details.iter().find(|(k, _)| k == "frequency").and_then(|(_, v)| v.parse().ok()).unwrap_or(1.0)))
            .collect()
    }

    /// lazer: SettingsPanel's `SearchContainer` filtering: items whose terms contain every word stay; a section with nothing left hides.
    fn apply_search(&mut self, tree: &mut Tree) {
        let words: Vec<String> = self.search.view.borrow().text().to_lowercase().split_whitespace().map(|w| w.to_string()).collect();
        let terms = self.sx.terms.borrow().clone();
        let mut section_visible = vec![false; self.sections.len()];
        let mut sub_visible: std::collections::HashMap<u32, bool> = std::collections::HashMap::new();
        for (item, term) in &terms {
            let sec = self.sections.iter().position(|s| is_descendant(tree, *item, s.root));
            let header = sec.map(|i| self.sections[i].header_terms.join(" ")).unwrap_or_default();
            let visible = words.iter().all(|w| term.contains(w.as_str()) || header.contains(w.as_str()));
            tree.set_alpha(*item, if visible { 1.0 } else { 0.0 });
            if let Some(i) = sec.filter(|_| visible) {
                {
                    section_visible[i] = true;
                    for sub in &self.sections[i].subsections {
                        if is_descendant(tree, *item, *sub) {
                            sub_visible.insert(sub.0, true);
                        }
                    }
                }
            }
        }
        for (i, s) in self.sections.iter().enumerate() {
            tree.set_alpha(s.root, if words.is_empty() || section_visible[i] { 1.0 } else { 0.0 });
            for sub in &s.subsections {
                tree.set_alpha(*sub, if words.is_empty() || sub_visible.get(&sub.0).copied().unwrap_or(false) { 1.0 } else { 0.0 });
            }
        }
        // the scroll starts over at the top (`SearchContainer.SearchTerm`)
        self.scroll.scroll_to(tree, 0.0, false);
    }

    pub fn wheel_inbox(&self) -> Rc<RefCell<Vec<ScrollCmd>>> {
        self.wheel.clone()
    }

    pub fn loading(&mut self) -> &mut LoadingLayer {
        &mut self.loading
    }

    pub fn non_masked(&self) -> NodeId {
        self.non_masked
    }
}

fn is_descendant(tree: &Tree, mut n: NodeId, ancestor: NodeId) -> bool {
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

fn loader_env(sx: &Sx) -> crate::player_loader::widgets::Env {
    crate::player_loader::widgets::Env {
        circulars: sx.circulars.clone(),
        glyphs: crate::player_loader::widgets::LoaderGlyphs::default(),
        playback: sx.playback.clone(),
        out: crate::player_loader::events::Outbox::default(),
        provider: sx.p,
    }
}

fn build_header(tree: &mut Tree, sx: &Sx, parent: NodeId) -> NodeId {
    let header = named(tree, parent, "SettingsHeader");
    tree.set_relative_size_axes(header, Axes::X);
    tree.set_width(header, 1.0);
    tree.set_auto_size_axes(header, Axes::Y);
    let flow = add_osu_text_flow(tree, header);
    tree.set_type_name(flow.outer, "OsuTextFlowContainer");
    tree.set_relative_size_axes(flow.outer, Axes::X);
    tree.set_width(flow.outer, 1.0);
    tree.set_text_flow_auto_size_axes(flow, Axes::Y);
    tree.set_padding(flow.outer, pad(20.0, 22.0, 20.0, 12.0));
    osu_text_flow_add_text(tree, flow, crate::lang::tr_current("settings"), &font(Typeface::TorusAlternate, 40.0, FontWeight::Regular), None);
    tree.text_flow_new_line(flow, false);
    let words = osu_text_flow_add_text(tree, flow, crate::lang::tr_current("change the way osu! behaves"), &font(Typeface::Torus, 18.0, FontWeight::Regular), None);
    for w in words {
        tree.set_colour(w, col(sx.p.content2()));
    }
    header
}

fn build_search(tree: &mut Tree, sx: &Sx, parent: NodeId) -> SearchParts {
    let fixed = tree.add(parent, Kind::Container);
    anchor_origin(tree, fixed, Anchor::TOP_CENTRE);
    tree.set_relative_size_axes(fixed, Axes::X);
    tree.set_width(fixed, 1.0);
    tree.set_height(fixed, SEARCH_HEIGHT);
    tree.set_y(fixed, HEADER_HEIGHT);
    tree.set_padding(fixed, pad(6.0, 22.0, 6.0, 12.0));
    let root = tree.add(fixed, Kind::Container);
    anchor_origin(tree, root, Anchor::TOP_CENTRE);
    // lazer: SettingsSearchTextBox is an OsuTextBox with `HoldFocus`: the caret shows from the start
    let box_root = root;
    tree.set_type_name(box_root, "SettingsSearchTextBox");
    tree.set_masking(box_root, true);
    tree.set_corner_radius(box_root, 5.0);
    anchor_origin(tree, box_root, Anchor::TOP_CENTRE);
    tree.set_relative_size_axes(box_root, Axes::X);
    tree.set_width(box_root, 1.0);
    tree.set_height(box_root, 35.0);
    let view = TextBoxView::build(
        tree,
        box_root,
        TextBoxCfg {
            font: font(Typeface::Torus, 17.5, FontWeight::Regular),
            font_size: 17.5,
            background: sx.p.background5(),
            background_focused: sx.p.background5(),
            selection_colour: sx.p.background1(),
            commit_colour: sx.p.highlight1(),
            placeholder_text: "type to search".to_string(),
            placeholder_font: font(Typeface::Torus, 17.5, FontWeight::Regular),
            placeholder_colour: sx.p.foreground1(),
            placeholder_margin: 2.0,
            placeholder_type: None,
            placeholder_tween: false,
            focused: true,
            text_shear: 0.0,
            caret_start_width: 0.0,
        },
    );
    tree.set_padding(view.text_container, pad(0.0, 35.0, 0.0, 0.0));
    let icon = sprite_icon(tree, box_root, sx.glyphs.search.clone(), 20.0);
    anchor_origin(tree, icon, Anchor::CENTRE_RIGHT);
    tree.set_margin(icon, pad(0.0, 10.0, 0.0, 0.0));
    SearchParts { fixed, view: Rc::new(std::cell::RefCell::new(view)) }
}

/// A `ConstrainedIconContainer` of the given size around a `SpriteIcon` at its texture's size, scaled to fit.
fn constrained_icon_fit(tree: &mut Tree, parent: NodeId, glyph: Option<Texture>, size: f32) -> NodeId {
    let c = named(tree, parent, "ConstrainedIconContainer");
    tree.set_size(c, v2(size, size));
    let side = glyph.as_ref().map_or(100.0, |g| g.width().max(g.height()) as f32);
    let i = osu_ui::icons::add_sprite_icon(tree, c, glyph);
    anchor_origin(tree, i, Anchor::CENTRE);
    let scale = size / side;
    tree.set_scale(i, v2(scale, scale));
    c
}

fn build_footer(tree: &mut Tree, input: &mut InputManager, sx: &Sx, parent: NodeId, opts: &PanelOptions) {
    let c = tree.add(parent, Kind::Container);
    tree.set_relative_size_axes(c, Axes::X);
    tree.set_width(c, 1.0);
    tree.set_height(c, FOOTER_HEIGHT);
    let footer = named(tree, c, "SettingsFooter");
    tree.set_relative_size_axes(footer, Axes::X);
    tree.set_width(footer, 1.0);
    tree.set_height(footer, FOOTER_HEIGHT);
    tree.set_padding(footer, pad(20.0, 22.0, 30.0, 12.0));
    let flow = tree.add(footer, Kind::FillFlow);
    anchor_origin(tree, flow, Anchor::TOP_CENTRE);
    tree.set_relative_size_axes(flow, Axes::X);
    tree.set_width(flow, 1.0);
    tree.set_auto_size_axes(flow, Axes::Y);
    tree.set_direction(flow, FillDirection::Vertical);
    tree.set_padding(flow, pad(0.0, 0.0, 10.0, 0.0));
    let icon_c = constrained_icon_fit(tree, flow, sx.glyphs.osu_logo.clone(), 20.0);
    anchor_origin(tree, icon_c, Anchor::TOP_CENTRE);
    tree.set_colour(icon_c, col(Color4::new(0.5, 0.5, 0.5, 1.0)));
    let name = text(tree, footer, "osu!", font(Typeface::Torus, 18.0, FontWeight::Bold));
    anchor_origin(tree, name, Anchor::TOP_CENTRE);
    tree.set_position(name, v2(0.0, 30.0));
    let build = named(tree, footer, "BuildDisplay");
    anchor_origin(tree, build, Anchor::TOP_CENTRE);
    tree.set_auto_size_axes(build, Axes::X);
    tree.set_height(build, 20.0);
    tree.set_position(build, v2(0.0, 48.0));
    add_hover_sounds(tree, input, build, HoverSampleSet::Default, true, sx.playback.clone(), Rc::new(Cell::new(true)));
    let inner = tree.add(build, Kind::Container);
    tree.set_relative_size_axes(inner, Axes::Y);
    tree.set_height(inner, 1.0);
    tree.set_auto_size_axes(inner, Axes::X);
    let pill = tree.add(inner, Kind::Container);
    anchor_origin(tree, pill, Anchor::CENTRE);
    tree.set_relative_size_axes(pill, Axes::Y);
    tree.set_height(pill, 1.0);
    tree.set_auto_size_axes(pill, Axes::X);
    tree.set_masking(pill, true);
    tree.set_corner_radius(pill, 10.0);
    tree.set_corner_exponent(pill, 2.5);
    tree.set_edge_effect(pill, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 5.0, roundness: 0.0, offset: Vec2::ZERO, colour: Color4::new(0.0, 0.0, 0.0, 0.04), hollow: false });
    let pill_bg = fill_box(tree, pill);
    tree.set_alpha(pill_bg, 0.0);
    let v = text(tree, pill, &opts.version, font(Typeface::Torus, 16.0, FontWeight::Regular));
    anchor_origin(tree, v, Anchor::CENTRE);
    tree.set_padding(v, pad(5.0, 5.0, 5.0, 5.0));
    // OsuContextMenu (the footer's own, closed)
    let menu = named(tree, parent, "OsuContextMenu");
    let mc = tree.add(menu, Kind::Container);
    tree.set_relative_size_axes(mc, Axes::BOTH);
    tree.set_width(mc, 1.0);
    tree.set_height(mc, 1.0);
    tree.set_masking(mc, true);
    tree.set_corner_radius(mc, 5.0);
    tree.set_edge_effect(mc, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 4.0, roundness: 0.0, offset: Vec2::ZERO, colour: Color4::new(0.0, 0.0, 0.0, 0.1), hollow: false });
    let mb = fill_box(tree, mc);
    tree.set_colour(mb, col(Color4::new(0.13, 0.19, 0.2, 1.0)));
    let msc = tree.add(mc, Kind::Container);
    tree.set_type_name(msc, "OsuScrollContainer");
    tree.set_relative_size_axes(msc, Axes::BOTH);
    let msc_content = tree.add(msc, Kind::Container);
    tree.set_relative_size_axes(msc_content, Axes::X);
    tree.set_width(msc_content, 1.0);
    tree.set_height(msc_content, 8.0);
    let items = tree.add(msc_content, Kind::FillFlow);
    tree.set_type_name(items, "ItemsFlow");
    tree.set_relative_size_axes(items, Axes::X);
    tree.set_width(items, 1.0);
    tree.set_auto_size_axes(items, Axes::Y);
    tree.set_padding(items, pad(4.0, 0.0, 4.0, 0.0));
    let _ = tree.add(menu, Kind::Container);
}

fn build_sidebar(tree: &mut Tree, input: &mut InputManager, sx: &Sx, parent: NodeId, sections: &[Section], current: Rc<Cell<usize>>, pending: Rc<Cell<Option<usize>>>) -> (NodeId, Vec<Rc<SidebarButton>>) {
    let sidebar = named(tree, parent, "SettingsSidebar");
    tree.set_relative_size_axes(sidebar, Axes::Y);
    tree.set_width(sidebar, SIDEBAR_WIDTH);
    tree.set_height(sidebar, 1.0);
    let bg = fill_box(tree, sidebar);
    tree.set_colour(bg, col(sx.p.background5()));
    let sc = tree.add(sidebar, Kind::Container);
    tree.set_type_name(sc, "OsuScrollContainer");
    tree.set_relative_size_axes(sc, Axes::BOTH);
    tree.set_width(sc, 1.0);
    tree.set_height(sc, 1.0);
    tree.set_masking(sc, true);
    let content = tree.add(sc, Kind::Container);
    tree.set_relative_size_axes(content, Axes::X);
    tree.set_width(content, 1.0);
    tree.set_auto_size_axes(content, Axes::Y);
    let flow = tree.add(content, Kind::FillFlow);
    anchor_origin(tree, flow, Anchor::CENTRE_LEFT);
    tree.set_relative_size_axes(flow, Axes::X);
    tree.set_width(flow, 1.0);
    tree.set_auto_size_axes(flow, Axes::Y);
    tree.set_direction(flow, FillDirection::Vertical);
    let mut buttons = Vec::new();
    for (i, s) in sections.iter().enumerate() {
        let root = named(tree, flow, "SidebarIconButton");
        // lazer: SidebarIconButton.load: `UseSmallerSidebarButton` scales the height, the icon and the text by 0.8 and indents the button by the icon size
        let scale = if s.small { 0.8f32 } else { 1.0 };
        tree.set_relative_size_axes(root, Axes::X);
        tree.set_width(root, 1.0);
        tree.set_height(root, 46.0 * scale);
        tree.set_padding(root, pad(2.5 * scale, 5.0 + if s.small { 20.0 } else { 0.0 }, 2.5 * scale, 5.0 + if s.small { 20.0 } else { 0.0 }));
        let container = tree.add(root, Kind::Container);
        anchor_origin(tree, container, Anchor::CENTRE);
        tree.set_relative_size_axes(container, Axes::BOTH);
        tree.set_width(container, 1.0);
        tree.set_height(container, 1.0);
        tree.set_masking(container, true);
        tree.set_corner_radius(container, 5.0);
        let b = tree.add(container, Kind::Box);
        anchor_origin(tree, b, Anchor::CENTRE);
        tree.set_relative_size_axes(b, Axes::BOTH);
        tree.set_size(b, v2(1.0, 1.0));
        tree.set_colour(b, col(sx.p.background5()));
        let content = tree.add(container, Kind::Container);
        tree.set_relative_size_axes(content, Axes::BOTH);
        tree.set_width(content, 1.0);
        tree.set_height(content, 1.0);
        let icon = constrained_icon_fit(tree, content, s.icon.clone(), 20.0 * scale);
        tree.set_anchor(icon, Anchor::CENTRE_LEFT);
        tree.set_origin(icon, Anchor::CENTRE);
        // shortcut: lazer's button lays the icon 12.5 further right than its `X = 20` says (its own padding is not ported)
        tree.set_x(icon, 32.5);
        let t = text(tree, content, s.title, font(Typeface::Torus, 16.0 * scale, FontWeight::Regular));
        anchor_origin(tree, t, Anchor::CENTRE_LEFT);
        tree.set_x(t, 50.0);
        let indicator = tree.add(container, Kind::Container);
        tree.set_type_name(indicator, "CircularContainer");
        anchor_origin(tree, indicator, Anchor::CENTRE_LEFT);
        tree.set_size(indicator, v2(4.0, 18.0));
        tree.set_x(indicator, 9.0);
        tree.set_masking(indicator, true);
        tree.set_corner_radius(indicator, 2.0);
        let ib = fill_box(tree, indicator);
        tree.set_colour(indicator, col(Color4::new(0.55, 0.4, 1.0, 1.0)));
        tree.set_alpha(indicator, 0.0);
        let _ = ib;
        // shortcut: a hidden layer where lazer keeps its (here unused) click flash, so the hover layer has lazer's child index
        let flash = fill_box(tree, container);
        tree.set_alpha(flash, 0.0);
        add_hover_sounds(tree, input, root, HoverSampleSet::ButtonSidebar, true, sx.playback.clone(), Rc::new(Cell::new(true)));
        let btn = Rc::new(SidebarButton { root, icon_text: t, container: content, indicator, nodes: vec![b], selected: Cell::new(None) });
        tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        let (cur, pend, bgbox, p) = (current.clone(), pending.clone(), b, sx.p);
        // lazer: osu.Game/Graphics/UserInterface/OsuAnimatedButton.cs OsuAnimatedButton (the hover layer is added on the first hover)
        let hover_box: Rc<Cell<Option<NodeId>>> = Rc::new(Cell::new(None));
        input.set_handler(
            root,
            Box::new(move |tree, _ctx, ev| match &ev.kind {
                EventKind::Hover => {
                    let hb = match hover_box.get() {
                        Some(h) => h,
                        None => {
                            let h = fill_box(tree, container);
                            tree.set_colour(h, col(Color4::new(0.4, 0.3, 0.7, 1.0)));
                            tree.set_blending(h, BlendingParameters::ADDITIVE);
                            tree.set_alpha(h, 0.0);
                            hover_box.set(Some(h));
                            h
                        }
                    };
                    tree.set_alpha(hb, 0.1);
                    tree.apply_op(bgbox, Op::FadeColour { colour: col(p.background4()), duration: 300.0, easing: Easing::OutQuint });
                    false
                }
                EventKind::HoverLost => {
                    if let Some(hb) = hover_box.get() {
                        tree.set_alpha(hb, 0.0);
                    }
                    tree.apply_op(bgbox, Op::FadeColour { colour: col(p.background5()), duration: 300.0, easing: Easing::OutQuint });
                    false
                }
                EventKind::Click { button: MouseButton::Left, .. } => {
                    if cur.get() != i {
                        pend.set(Some(i));
                    }
                    true
                }
                _ => false,
            }),
        );
        buttons.push(btn);
    }
    (sidebar, buttons)
}

#[cfg(test)]
mod tests {
    use crate::settings::slice::{oracle_model, SettingsSlice, SliceConfig};

    // lazer: SettingsPanel.cs SettingsSectionsContainer.UpdateAfterChildren
    #[test]
    fn the_header_background_fades_in_with_the_scrolled_header() {
        let assets = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.assets/lazer");
        if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
            eprintln!("SKIPPED: .assets/lazer has no fonts");
            return;
        }
        let mut s = SettingsSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: vec![], assets, script: serde_json::Value::Null }, oracle_model());
        s.run(100.0);
        for (scroll, alpha) in [(0.0, 0.0), (24.5, 0.25), (49.0, 0.5), (98.0, 1.0), (400.0, 1.0)] {
            s.panel.scroll.scroll_to(&s.tree, scroll, false);
            s.panel.update_current(&mut s.tree);
            assert_eq!(s.tree.node(s.panel.header_bg_box).alpha, alpha, "scrolled by {scroll}");
        }
    }
}
