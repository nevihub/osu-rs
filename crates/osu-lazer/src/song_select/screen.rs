//! The song select screen around the carousel: title wedge, details area, filter control, no-results placeholder and the screen's glue
//! (selection and filter debounces, typing, Esc, the hotkeys).
//!
//! lazer: osu.Game/Screens/Select/SongSelect.cs `SongSelect.load` (the layout), `SoloSongSelect.cs`.
//!
//! The footer (`ScreenFooter` with the mods, random and options buttons) and the beatmap background belong to `OsuGame`, not to the
//! screen's drawable tree, so the oracle's `song-select` dump has neither: they are in `footer.rs` and `background.rs`.

use super::carousel::{Carousel, Model};
use super::context_menu::{ContextMenu, MenuEntry, MenuItemType, TernaryState};
use super::criteria::FilterCriteria;
use super::data::SetInfo;
use super::details::DetailsArea;
use super::filter_control::FilterControl;
use super::placeholder::NoResultsPlaceholder;
use super::theme::OverlayColourProvider;
use super::ui::{fill_box, fill_container, gradient_h, named, Circulars, Glyphs};
use super::view::CarouselView;
use super::wedge::TitleWedge;
use crate::hover::LastHoverPlayback;
use osu_ui::*;

/// lazer: OsuGame.SHEAR
pub const SHEAR: Vec2 = v2(0.2, 0.0);
/// lazer: SongSelect.CORNER_RADIUS_HIDE_OFFSET
pub const CORNER_RADIUS_HIDE_OFFSET: f32 = 20.0;
/// lazer: FilterControl.HEIGHT_FROM_SCREEN_TOP (`141 - corner_radius`)
pub const FILTER_HEIGHT_FROM_SCREEN_TOP: f32 = 141.0 - 10.0;
/// lazer: ScreenFooter.HEIGHT
pub const FOOTER_HEIGHT: f32 = 50.0;

/// What the screen's widgets share: the glyphs, the registry of circular containers, the hover sound state, the colour provider.
#[derive(Clone)]
pub struct Env {
    pub glyphs: Glyphs,
    pub circulars: Circulars,
    pub hover_playback: LastHoverPlayback,
    pub provider: OverlayColourProvider,
    /// the textures of the mod icons (the leaderboard rows draw them)
    pub mod_icons: super::footer_mods::ModIconEnv,
}

/// lazer: SongSelect (the layout of `SongSelect.load` and the parts of `Update` that size it).
pub struct SongSelectScreen {
    pub root: NodeId,
    pub model: Carousel,
    pub view: CarouselView,
    pub filter: FilterControl,
    pub wedge: TitleWedge,
    pub details: DetailsArea,
    pub placeholder: NoResultsPlaceholder,
    main_grid: NodeId,
    left_side: NodeId,
    mouse_contained: bool,
    /// the `widescreenBonusWidth` the grid's columns were last set for
    grid_bonus: Option<f32>,
    wedges_container: NodeId,
    details_wrapper: NodeId,
    title_wrapper: NodeId,
    wrappers: Vec<NodeId>,
    right_gradient: NodeId,
    /// `filterDebounce`: ms left until the queued criteria are applied
    filter_countdown: Option<f64>,
    /// Criteria already handed to the carousel, independent of the next song-select text change.
    carousel_filter: Option<(FilterCriteria, f64)>,
    /// the last frame's step (ms), for the dropdown menus' scroll containers
    last_dt: f64,
    /// `filterDebounce == null`
    first_filter_done: bool,
    /// `debounceQueuedSelection` and `debounceElapsedTime`
    queued: Option<(u32, u16)>,
    queued_elapsed: f64,
    /// `Beatmap.Value` (the global beatmap), as `(set, difficulty)`
    pub selected: Option<(u32, u16)>,
    out: Vec<ScreenEvent>,
    /// what the `ScrollAdjustsVolume` handler collected since the last drain
    volume_out: std::rc::Rc<std::cell::RefCell<Vec<ScreenEvent>>>,
    clock: f64,
    queued_wedge: Option<(u32, u16)>,
    /// what the wedge shows now, kept to show a mod-adjusted star rating that arrives later
    wedge_data: Option<super::wedge::WedgeData>,
    /// star ratings arrived and the list has not been sorted with them yet, and the clock when it last was
    stars_dirty: bool,
    stars_sorted_at: f64,
    /// `(circles, sliders, spinners)` of a beatmap: the working beatmap's counts, which the library does not carry
    pub object_counts: Box<dyn Fn(u32, u16) -> (u32, u32, u32)>,
    /// The numbers of the beatmap's file (the library carries none of them): read when a difficulty becomes the global beatmap.
    pub load_map: Option<MapLoader>,
    /// the set panels' context menu (`OsuContextMenuContainer`'s menu, `PanelBeatmapSet.ContextMenuItems`)
    panel_menu: ContextMenu,
    panel_glyphs: Glyphs,
    /// the set whose panel menu is open, and its carousel item (for Expand)
    panel_menu_model: Option<Model>,
    /// Menu indices belong to one installed library, even while a dialog is open.
    pub(super) library_token: std::rc::Rc<()>,
    /// `LocalisationParameters.PreferOriginalScript` (`FrameworkSetting.ShowUnicode`): the panels and the title wedge show
    /// each set's original-script title/artist instead of the romanised ones (missing originals fall back, `RomanisableString.GetPreferred`)
    prefer_unicode: bool,
}

/// Reads the numbers of a difficulty's beatmap file.
pub type MapLoader = Box<dyn FnMut(u32, u16) -> Option<MapNumbers>>;

/// What a beatmap file gives the wedge: the difficulty settings and the object counts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapNumbers {
    pub approach_rate: f32,
    pub circle_size: f32,
    pub overall_difficulty: f32,
    pub drain_rate: f32,
    pub circles: u32,
    pub sliders: u32,
    pub spinners: u32,
}

/// lazer: SongSelect.SELECTION_DEBOUNCE
pub const SELECTION_DEBOUNCE: f64 = 150.0;
/// lazer: SongSelect.filter_delay
pub const FILTER_DELAY: f64 = 250.0;
// lazer: BeatmapCarousel.cs constructor, Carousel.cs Carousel.FilterAsync
const CAROUSEL_DEBOUNCE: f64 = 100.0;

/// What the screen asks of the app.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ScreenEvent {
    /// the global beatmap changed (after the selection debounce): the wedge, the details and the background follow it
    BeatmapChanged(Option<(u32, u16)>),
    /// start the map (`SelectAndRun(b, OnStart)`); the flag is lazer's `SoloSongSelect.OnStart` Ctrl check: the play
    /// starts with autoplay added (the host stamps it, it holds the keyboard state)
    Play(u32, u16, bool),
    /// F1
    OpenMods,
    /// F3
    OpenOptions,
    /// Esc with an empty search box (`GlobalAction.Back`)
    Exit,
    /// a carousel sample
    Sound(super::carousel::Sound),
    /// `ScrollAdjustsVolume`: the volume overlay's `Adjust(IncreaseVolume, delta, precise)`
    AdjustVolume { delta: f32, precise: bool },
    /// the set panel menu's Delete (`ISongSelect.Delete(beatmapSet)`): the set index in the library list
    DeleteSet(u32),
    /// "Manage collections..." was chosen (the collection dropdown's last row, or the panel menu's
    /// Collections > "Manage..."): the owner shows lazers `ManageCollectionsDialog`
    OpenCollections,
}

/// The keys the screen's own bindings use (the carousel's keys go to `Carousel::on_action`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScreenKey {
    Escape,
    Enter,
    F1,
    F2,
    ShiftF2,
    F3,
}

/// `PanelBeatmapSet.ContextMenuItems` (its Collections sub menu ends with "Manage...", lazers
/// `manageCollectionsDialog.Show` item, forwarded here as `OpenCollections`).
fn panel_set_menu_entries(set: &SetInfo, expanded: bool, collections: &[super::data::CollectionInfo], glyphs: &Glyphs) -> Vec<MenuEntry> {
    use MenuItemType::{Destructive, Highlighted, Standard};
    let mut items = Vec::new();
    if expanded {
        // `SoloSongSelect` is assumed: Edit (the editor is out of scope here; choosing it only closes the menu)
        items.push(MenuEntry::new("Edit", Standard, true));
        items.push(MenuEntry::spacer());
    } else {
        items.push(MenuEntry::new("Expand", Highlighted, true));
        items.push(MenuEntry::spacer());
    }
    if set.online() > 0 {
        items.push(MenuEntry::new("Details...", Standard, true));
        items.push(MenuEntry::new("Copy link", Standard, true));
        items.push(MenuEntry::spacer());
    }
    // `createCollectionMenuItem` per collection (Realm order by name; the filter keeps them sorted): the ternary
    // state counts this set's difficulties the collection already holds
    let diffs: Vec<_> = set.difficulties.iter().filter_map(|d| d.md5.as_ref()).filter(|m| !m.is_empty()).collect();
    let children: Vec<MenuEntry> = collections
        .iter()
        .map(|c| {
            let count = diffs.iter().filter(|m| c.md5s.iter().any(|h| ***m == *h.as_str())).count();
            let (state, icon) = if count == 0 {
                (TernaryState::False, None)
            } else if count == diffs.len() {
                (TernaryState::True, glyphs.check.clone())
            } else {
                (TernaryState::Indeterminate, glyphs.dot_circle.clone())
            };
            MenuEntry::ternary(&c.name, state, icon)
        })
        .collect();
    let mut children = children;
    // lazer: PanelBeatmapSet.ContextMenuItems adds `Manage...` (OsuMenuItem -> manageCollectionsDialog.Show)
    children.push(MenuEntry::new("Manage...", Standard, true));
    items.push(MenuEntry::with_children("Collections", Standard, children));
    if set.difficulties.iter().any(|d| d.rare().hidden) {
        items.push(MenuEntry::new("Restore all hidden", Standard, true));
    }
    items.push(MenuEntry::new("Delete", Destructive, set.can_delete));
    items
}

/// `new ShearAligningWrapper(drawable)` around a node already added: the wrapper takes the node's relative axes.
pub fn shear_aligning_wrapper(tree: &mut Tree, parent: NodeId, inner_rel: Axes) -> NodeId {
    let w = named(tree, parent, "ShearAligningWrapper");
    tree.set_relative_size_axes(w, inner_rel);
    // AutoSizeAxes = Axes.Both & ~drawable.RelativeSizeAxes
    tree.set_auto_size_axes(w, Axes(!inner_rel.0 & 3));
    w
}

/// lazer: ShearAligningWrapper.Update: left padding from the child's place in the parent
pub fn update_shear_aligning(tree: &mut Tree, wrapper: NodeId) {
    let Some(parent) = tree.node(wrapper).parent else { return };
    let parent_h = tree.draw_size(parent).y;
    let shear_width = SHEAR.x * parent_h;
    let child = tree.node(wrapper).children.first().copied();
    let relative_y = match child {
        // child.ToSpaceOfOtherDrawable(Vector2.Zero, Parent).Y: the parent's space at the child's (0, 0)
        Some(c) if parent_h != 0.0 => {
            let screen = tree.to_screen_space(c, v2(0.0, 0.0));
            tree.to_local_space(parent, screen).y / parent_h
        }
        _ => 0.0,
    };
    let pad = MarginPadding { left: shear_width * relative_y, ..MarginPadding::default() };
    if tree.node(wrapper).padding != pad {
        tree.set_padding(wrapper, pad);
    }
}

impl SongSelectScreen {
    /// Builds `SoloSongSelect`'s tree under `parent` and loads the carousel with `sets`.
    pub fn build(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &Env, sets: Vec<SetInfo>) -> SongSelectScreen {
        let root = named(tree, parent, "SoloSongSelect");
        tree.set_relative_size_axes(root, Axes::BOTH);
        tree.set_anchor(root, Anchor::CENTRE);
        tree.set_origin(root, Anchor::CENTRE);

        // SongSelect.load: AddRangeInternal
        let volume = named(tree, root, "ScrollAdjustsVolume");
        tree.set_relative_size_axes(volume, Axes::BOTH);
        tree.set_size(volume, v2(1.0, 1.0));
        tree.set_input(volume, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        let volume_out: std::rc::Rc<std::cell::RefCell<Vec<ScreenEvent>>> = Default::default();
        {
            // lazer: ScrollAdjustsVolume.OnScroll
            let out = volume_out.clone();
            input.set_handler(
                volume,
                Box::new(move |_tree, _ctx, ev| match &ev.kind {
                    EventKind::Scroll { delta, precise } if delta.y != 0.0 => {
                        out.borrow_mut().push(ScreenEvent::AdjustVolume { delta: delta.y, precise: *precise });
                        true
                    }
                    _ => false,
                }),
            );
        }
        let _lookup = named(tree, root, "RealmPopulatingOnlineLookupSource");
        let main = tree.add(root, Kind::Container);
        tree.set_relative_size_axes(main, Axes::BOTH);
        tree.set_anchor(main, Anchor::CENTRE);
        tree.set_origin(main, Anchor::CENTRE);
        tree.set_padding(main, MarginPadding { bottom: FOOTER_HEIGHT, ..MarginPadding::default() });

        let ocm = named(tree, main, "OsuContextMenuContainer");
        tree.set_relative_size_axes(ocm, Axes::BOTH);
        let ocm_child = fill_container(tree, ocm);
        let popover = named(tree, ocm_child, "PopoverContainer");
        tree.set_relative_size_axes(popover, Axes::BOTH);
        let content = fill_container(tree, popover);
        let dismiss = named(tree, popover, "DismissOnMouseDownContainer");
        tree.set_relative_size_axes(dismiss, Axes::BOTH);
        let panel_menu_parts = super::menu::context_menu(tree, ocm, env, true);
        let panel_menu = ContextMenu::new(tree, input, panel_menu_parts);
        panel_menu.set_chevron(env.glyphs.chevron_right.clone());

        // the left gradient, then the grid that limits the width
        let left_gradient = fill_box(tree, content);
        tree.set_width(left_gradient, 0.6);
        tree.set_colour(left_gradient, gradient_h(Color4::new(0.0, 0.0, 0.0, 0.3), Color4::new(0.0, 0.0, 0.0, 0.0)));
        let grid = tree.add(content, Kind::Grid);
        tree.set_relative_size_axes(grid, Axes::BOTH);

        // Content = { { left, Empty(), right } }: cells are added row-major
        let left = tree.add_grid_cell(grid, 0, 0, Kind::Container);
        let left_cell = tree.node(left).parent.expect("cell");
        tree.change_child_depth(left_cell, f32::MIN);
        let _empty = tree.add_grid_cell(grid, 0, 1, Kind::Container);
        tree.set_type_name(_empty, "EmptyDrawable");
        let right = tree.add_grid_cell(grid, 0, 2, Kind::Container);

        // left: Shear, Padding (-20 top and left)
        tree.set_relative_size_axes(left, Axes::BOTH);
        tree.set_shear(left, SHEAR);
        tree.set_padding(left, MarginPadding { top: -CORNER_RADIUS_HIDE_OFFSET, left: -CORNER_RADIUS_HIDE_OFFSET, ..MarginPadding::default() });
        let pad = fill_container(tree, left);
        tree.set_padding(pad, MarginPadding { right: 40.0, ..MarginPadding::default() });
        let lsi = named(tree, pad, "LeftSideInteractionContainer");
        tree.set_relative_size_axes(lsi, Axes::BOTH);
        // lazer: LeftSideInteractionContainer.cs LeftSideInteractionContainer.OnScroll
        tree.set_input(lsi, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        input.set_handler(lsi, Box::new(|_, _, ev| matches!(ev.kind, EventKind::Scroll { .. }) && !ev.keys.iter().any(|k| k.is_modifier())));
        let wedges = tree.add(left, Kind::FillFlow);
        tree.set_relative_size_axes(wedges, Axes::BOTH);
        tree.set_direction(wedges, FillDirection::Vertical);
        let title_wrapper = shear_aligning_wrapper(tree, wedges, Axes::X);
        let title = TitleWedge::build(tree, input, title_wrapper, env);
        let blocker = named(tree, wedges, "InputBlockingContainer");
        tree.set_relative_size_axes(blocker, Axes::X);
        tree.set_height(blocker, 4.0);
        let details_wrapper = shear_aligning_wrapper(tree, wedges, Axes::X);
        let details = DetailsArea::build(tree, input, details_wrapper, env);

        // right: the gradient, the padded carousel and placeholder, the filter control
        tree.set_relative_size_axes(right, Axes::BOTH);
        let right_gradient = fill_box(tree, right);
        let right_gradient_node = right_gradient;
        tree.set_anchor(right_gradient, Anchor::TOP_RIGHT);
        tree.set_origin(right_gradient, Anchor::TOP_RIGHT);
        tree.set_colour(right_gradient, gradient_h(Color4::new(0.0, 0.0, 0.0, 0.0), Color4::new(0.0, 0.0, 0.0, 0.5)));
        let padded = fill_container(tree, right);
        let carousel_top = FILTER_HEIGHT_FROM_SCREEN_TOP + 5.0;
        tree.set_padding(padded, MarginPadding { top: carousel_top, bottom: 5.0, ..MarginPadding::default() });
        let view = CarouselView::new(tree, input, padded, &env.glyphs, &env.circulars, &env.hover_playback, env.provider);
        // lazer: DrawableLinkCompiler.cs DrawableLinkCompiler.load uses the overlay's Light2 colour.
        let placeholder = NoResultsPlaceholder::build(tree, input, padded, env.provider.light2());
        let filter = FilterControl::build(tree, input, right, env);

        // SkinnableContainer(GlobalSkinnableContainers.SongSelect), ModSpeedHotkeyHandler, SongSelectTouchInputDetector
        let skinnable = named(tree, root, "SkinnableContainer");
        tree.set_relative_size_axes(skinnable, Axes::BOTH);
        tree.set_anchor(skinnable, Anchor::CENTRE);
        tree.set_origin(skinnable, Anchor::CENTRE);
        let comps = named(tree, skinnable, "DefaultSkinComponentsContainer");
        tree.set_relative_size_axes(comps, Axes::BOTH);
        let _hotkeys = named(tree, root, "ModSpeedHotkeyHandler");
        let _touch = named(tree, root, "SongSelectTouchInputDetector");

        let mut model = Carousel::new(sets);
        model.bleed_top = carousel_top;
        model.bleed_bottom = FOOTER_HEIGHT + 5.0;
        model.filter(FilterCriteria::new());

        SongSelectScreen {
            root,
            model,
            view,
            filter,
            wedge: title,
            details,
            placeholder,
            main_grid: grid,
            left_side: lsi,
            mouse_contained: false,
            grid_bonus: None,
            wedges_container: wedges,
            details_wrapper,
            title_wrapper,
            wrappers: vec![title_wrapper, details_wrapper],
            right_gradient: right_gradient_node,
            filter_countdown: None,
            carousel_filter: None,
            last_dt: 0.0,
            first_filter_done: true,
            queued: None,
            queued_elapsed: 0.0,
            selected: None,
            out: Vec::new(),
            volume_out,
            clock: 0.0,
            queued_wedge: None,
            wedge_data: None,
            stars_dirty: false,
            stars_sorted_at: f64::NEG_INFINITY,
            object_counts: Box::new(|_, _| (0, 0, 0)),
            load_map: None,
            panel_menu,
            panel_glyphs: env.glyphs.clone(),
            panel_menu_model: None,
            library_token: Default::default(),
            // lazer: LocalisationParameters.DEFAULT prefers the romanised side
            prefer_unicode: false,
        }
    }

    /// Whether the panels and the wedge prefer each set's original-script title/artist (`FrameworkSetting.ShowUnicode`).
    pub fn prefer_unicode(&self) -> bool {
        self.prefer_unicode
    }

    /// `FrameworkSetting.ShowUnicode` changed: the panels on show and the title wedge re-read their `RomanisableString`s on the
    /// other side (lazer: the `LocalisationManager` bindable re-localises every `RomanisableString` text). The model, the selection and the
    /// scroll are untouched: search and sort keep reading both sides and the romanised fields, as upstream's filter and sort do.
    pub fn set_prefer_unicode(&mut self, tree: &mut Tree, prefer: bool) {
        if self.prefer_unicode == prefer {
            return;
        }
        self.prefer_unicode = prefer;
        self.view.set_prefer_unicode(tree, &self.model, prefer);
        // the wedge's displayed beatmap (its `WedgeData` keeps the shown side, so a later star arrival re-shows the same side)
        if let (Some(data), Some((s, _))) = (self.wedge_data.as_mut(), self.selected)
            && let Some(set) = self.model.sets.get(s as usize)
        {
            if data.title != set.display_title(prefer) {
                data.title = set.display_title(prefer).to_string();
            }
            if data.artist != set.display_artist(prefer) {
                data.artist = set.display_artist(prefer).to_string();
            }
            self.wedge.set_title_text(tree, &data.title, &data.artist);
        }
    }

    /// Typed text goes to the search box (`HoldFocus`).
    pub fn type_text(&mut self, tree: &mut Tree, s: &str) {
        // an open dropdown menu has the focus: its search text box takes the text
        if self.filter.dropdown_type(tree, s) {
            return;
        }
        self.filter.type_text(tree, s);
    }

    /// One IME event: to the open dropdown's search box, else the song search box.
    pub fn ime(&mut self, tree: &mut Tree, event: &ImeEvent) {
        if self.filter.dropdown_ime(tree, event) {
            return;
        }
        self.filter.ime(tree, event);
    }

    /// The IME candidate-window rectangle of the focused box.
    pub fn ime_rect(&self, tree: &Tree) -> Option<(Vec2, Vec2)> {
        self.filter.ime_rect(tree)
    }

    pub fn backspace(&mut self, tree: &mut Tree) {
        self.filter.edit_key(tree, crate::text_edit::EditKey::BackSpace);
    }

    /// The screen's key bindings. Returns whether the key was consumed.
    pub fn key(&mut self, tree: &mut Tree, key: ScreenKey) -> bool {
        match key {
            // lazer: FocusedTextBox.OnPressed (GlobalAction.Back): a non-empty text is cleared and the press consumed, else the screen exits
            ScreenKey::Escape => {
                if self.filter.clear_search(tree) {
                    true
                } else {
                    self.out.push(ScreenEvent::Exit);
                    true
                }
            }
            // lazer: SongSelect.OnPressed GlobalAction.Select: ensureGlobalBeatmapValid, then SelectAndRun
            ScreenKey::Enter => {
                self.perform_debounce_selection();
                if let Some((s, d)) = self.selected {
                    self.out.push(ScreenEvent::Play(s, d, false));
                }
                true
            }
            ScreenKey::F1 => {
                self.out.push(ScreenEvent::OpenMods);
                true
            }
            // lazer: SongSelect.CreateFooterButtons `NextRandom` / `PreviousRandom`: `if (!carousel.NextRandom()) errorSample?.Play()`
            ScreenKey::F2 => {
                if !self.model.next_random() {
                    self.out.push(ScreenEvent::Sound(super::carousel::Sound::GenericError));
                }
                true
            }
            ScreenKey::ShiftF2 => {
                if !self.model.previous_random() {
                    self.out.push(ScreenEvent::Sound(super::carousel::Sound::GenericError));
                }
                true
            }
            ScreenKey::F3 => {
                self.out.push(ScreenEvent::OpenOptions);
                true
            }
        }
    }

    /// The filter control's criteria go to the carousel.
    fn apply_criteria(&mut self, tree: &mut Tree) {
        self.apply_filter(tree, self.filter.create_criteria());
    }

    fn apply_filter(&mut self, tree: &mut Tree, criteria: FilterCriteria) {
        // lazer: BeatmapCarousel.Filter `resetDisplay`: the sets were grouped together and now are not (or the other way): the panels start over
        let reset_display = self.model.beatmaps_grouped_together() != super::filter::should_group_beatmaps_together(&criteria);
        self.model.filter(criteria);
        if reset_display {
            self.view.expire_panels(tree, self.clock);
        }
        // HandleFilterCompleted: the set panels on show update which of their difficulties match
        self.view.refresh_visible(tree, &self.model);
    }

    /// The user's top local ranks changed (a play was saved, scores were cleared, lazer's were imported): the
    /// carousel takes them and refilters at once, so `GroupMode.RankAchieved` groups by them now (lazer:
    /// `BeatmapCarousel.GetBeatmapInfoGuidToTopRankMapping`, read on every filter pass there).
    pub fn set_local_ranks(&mut self, tree: &mut Tree, ranks: std::collections::HashMap<String, super::grouping::ScoreRank>) {
        self.model.set_local_ranks(ranks);
        self.apply_criteria(tree);
    }

    /// The library was reopened (the stable scan found sets): the carousel takes the new sets, keeping the search and the sort.
    pub fn replace_sets(&mut self, tree: &mut Tree, sets: Vec<SetInfo>) {
        self.view.clear_panels(tree);
        self.library_token = Default::default();
        self.panel_menu_model = None;
        self.out.retain(|event| !matches!(event, ScreenEvent::DeleteSet(_)));
        let ranks = self.model.local_ranks().clone();
        let mut model = Carousel::new(sets);
        model.set_local_ranks(ranks);
        model.bleed_top = self.model.bleed_top;
        model.bleed_bottom = self.model.bleed_bottom;
        self.model = model;
        self.selected = None;
        self.filter.set_collection_beatmap(tree, None);
        self.queued = None;
        self.queued_wedge = None;
        self.stars_dirty = false;
        self.apply_criteria(tree);
    }

    /// New star ratings `(set, difficulty, stars)` from the app's background rater. The list is sorted with them at most once a second.
    pub fn apply_star_ratings(&mut self, updates: &[(u32, u16, f64)]) {
        if self.model.apply_star_ratings(updates) > 0 {
            self.stars_dirty = true;
        }
    }

    /// The difficulties whose panels are on show: the ones `PanelBeatmap.computeStarRating` asks `BeatmapDifficultyCache` about.
    pub fn visible_beatmaps(&self) -> Vec<(u32, u16)> {
        self.view.live_beatmaps()
    }

    pub(super) fn set_wedge_mods(&mut self, tree: &mut Tree, mods: &[crate::mod_select::model::Mod]) {
        self.wedge.set_mods(mods);
        if let Some(data) = &self.wedge_data {
            self.wedge.set_beatmap(tree, data, self.clock);
        }
    }

    /// Mod-adjusted star ratings `(set, difficulty, stars)` from `BeatmapDifficultyCache` (`None`: back to the stored rating). The panels and the wedge
    /// show them; the order and the groups keep the stored rating.
    pub fn apply_shown_stars(&mut self, tree: &mut Tree, updates: &[(u32, u16, Option<f64>)]) {
        if self.model.set_shown_stars(updates) == 0 {
            return;
        }
        self.view.refresh_stars(tree, &self.model, self.clock);
        if let Some((s, d)) = self.selected
            && let Some(data) = self.wedge_data.as_mut()
        {
            let stars = self.model.shown_stars(s, d);
            if data.stars != stars {
                data.stars = stars;
                let data = data.clone();
                self.wedge.set_beatmap(tree, &data, self.clock);
            }
        }
    }

    /// `Beatmap.Value = ...`: the wedge and the details follow the global beatmap.
    pub fn set_global_beatmap(&mut self, tree: &mut Tree, sel: Option<(u32, u16)>) {
        self.selected = sel;
        // lazer: DrawableCollectionMenuItem's bound beatmap follows the global beatmap (its +/- buttons are about it)
        let collection_md5 = match sel {
            Some((s, d)) => self
                .model
                .sets
                .get(s as usize)
                .and_then(|set| set.difficulties.get(d as usize))
                .and_then(|diff| diff.md5.as_ref().filter(|m| !m.is_empty()).map(|m| m.to_string())),
            None => None,
        };
        self.filter.set_collection_beatmap(tree, collection_md5);
        let mut counts = None;
        if let Some((s, d)) = sel
            && let Some(load) = self.load_map.as_mut()
            && let Some(n) = load(s, d)
            && let Some(diff) = self.model.sets.get(s as usize).and_then(|set| set.difficulties.get(d as usize))
        {
            let file = (n.approach_rate, n.circle_size, n.overall_difficulty, n.drain_rate);
            // the rows are shared with the library: copied only when the file says something else
            if (diff.approach_rate, diff.circle_size, diff.overall_difficulty, diff.drain_rate) != file {
                let diff = &mut std::sync::Arc::make_mut(&mut self.model.sets[s as usize].difficulties)[d as usize];
                (diff.approach_rate, diff.circle_size, diff.overall_difficulty, diff.drain_rate) = file;
            }
            counts = Some((n.circles, n.sliders, n.spinners));
        }
        if let Some((s, d)) = sel
            && let Some(set) = self.model.sets.get(s as usize)
            && let Some(diff) = set.difficulties.get(d as usize)
        {
            let (c, sl, sp) = counts.unwrap_or_else(|| (self.object_counts)(s, d));
            self.details.queue_metadata(super::details_metadata::MetadataData {
                creator: set.creator.to_string(),
                source: set.song_source.to_string(),
                tags: set.tags.to_string(),
                user_tags: set.user_tags.clone(),
                submitted_ms: set.dates().submitted_ms,
                ranked_ms: set.dates().ranked_ms,
                online_id: set.online(),
            });
            let mut data = super::wedge::WedgeData::from_set(set, diff, c, sl, sp, self.prefer_unicode);
            data.stars = self.model.shown_stars(s, d);
            self.wedge.set_beatmap(tree, &data, self.clock);
            self.wedge_data = Some(data);
        }
    }

    fn perform_debounce_selection(&mut self) {
        if let Some(q) = self.queued.take() {
            self.queued_elapsed = 0.0;
            if self.selected != Some(q) {
                self.selected = Some(q);
                self.queued_wedge = Some(q);
                self.out.push(ScreenEvent::BeatmapChanged(Some(q)));
            }
        }
    }

    /// One frame of the screen's own logic: the carousel's requests, the selection and filter debounces, the placeholder.
    /// `key_held`: any keyboard key is down (the selection debounce doubles).
    pub fn update(&mut self, tree: &mut Tree, dt: f64, key_held: bool) -> Vec<ScreenEvent> {
        self.clock += dt;
        self.last_dt = dt;
        self.wedge.update(tree, self.clock);
        // lazer: SongSelect.cs SongSelect.load, NoResultsPlaceholder.cs NoResultsPlaceholder.updateText
        match self.placeholder.take_action() {
            Some(super::placeholder::Action::ClearSearch) => self.filter.set_search_text(tree, ""),
            Some(super::placeholder::Action::ResetStarDifficulty) => self.filter.reset_star_difficulty(tree),
            // offline with no API: beatmap listing / online search is not opened
            Some(super::placeholder::Action::SearchOnline) | None => {}
        }
        // lazer: CollectionDropdown.selectionChanged (the manage row rolls back and shows the dialog)
        if self.filter.take_manage_request() {
            self.out.push(ScreenEvent::OpenCollections);
        }
        // lazer: SongSelect.cs SongSelect.criteriaChanged and Carousel.cs Carousel.FilterAsync.
        // A second search cancels the first carousel request only when it reaches FilterAsync.
        if let Some((_, left)) = self.carousel_filter.as_mut() {
            *left -= dt;
        }
        if self.filter.take_dirty() {
            // lazer: criteriaChanged: the first filter is immediate, later ones wait `filter_delay`
            self.filter_countdown = Some(if self.first_filter_done { FILTER_DELAY } else { 0.0 });
            self.first_filter_done = true;
        }
        if let Some(left) = self.filter_countdown {
            let left = left - dt;
            if left <= 0.0 {
                self.filter_countdown = None;
                self.carousel_filter = Some((self.filter.create_criteria(), CAROUSEL_DEBOUNCE));
            } else {
                self.filter_countdown = Some(left);
            }
        }
        if self.carousel_filter.as_ref().is_some_and(|(_, left)| *left <= 0.0)
            && let Some((criteria, _)) = self.carousel_filter.take()
        {
            self.apply_filter(tree, criteria);
        }
        // the carousel's events
        for e in self.model.take_events() {
            match e {
                super::carousel::Event::RequestSelection(s, d, g) => {
                    self.model.apply_request_selection(s, d, g);
                    self.queued = Some((s, d));
                    self.queued_elapsed = 0.0;
                }
                super::carousel::Event::RequestPresent(s, d) => {
                    self.queued = Some((s, d));
                    self.perform_debounce_selection();
                    self.out.push(ScreenEvent::Play(s, d, false));
                }
                super::carousel::Event::NewItemsPresented => self.new_items_presented(tree),
                super::carousel::Event::Sound(s) => self.out.push(ScreenEvent::Sound(s)),
            }
        }
        // lazer: SongSelect.updateDebounce
        if self.queued.is_some() {
            self.queued_elapsed += dt;
            let interval = if key_held { SELECTION_DEBOUNCE * 2.0 } else { SELECTION_DEBOUNCE };
            if self.queued_elapsed >= interval {
                self.perform_debounce_selection();
            }
        }
        // star ratings arrived: sort with them (at most once a second) and show them on the panels
        if self.stars_dirty && self.clock - self.stars_sorted_at >= 1000.0 && self.filter_countdown.is_none() && self.carousel_filter.is_none() {
            self.stars_dirty = false;
            self.stars_sorted_at = self.clock;
            self.apply_criteria(tree);
            self.view.refresh_stars(tree, &self.model, self.clock);
            if let Some((s, d)) = self.selected {
                self.set_global_beatmap(tree, Some((s, d)));
            }
        }
        // the global beatmap changed this frame: the visuals follow it
        if let Some(q) = self.queued_wedge.take() {
            self.set_global_beatmap(tree, Some(q));
        }
        let mut out = std::mem::take(&mut self.out);
        out.append(&mut self.volume_out.borrow_mut());
        out
    }

    /// lazer: SongSelect.newItemsPresented, updateNoResultsPlaceholder
    fn new_items_presented(&mut self, tree: &mut Tree) {
        let count = self.model.matched_beatmaps;
        self.filter.set_status(tree, count);
        if count == 0 {
            let criteria = self.filter.create_criteria();
            self.placeholder.set_filter(tree, &criteria, self.model.sets.is_empty());
            self.placeholder.set_shown(tree, true);
            tree.apply_op(self.right_gradient, Op::ResizeWidthTo { width: 3.0, duration: 1000.0, easing: Easing::OutPow10 });
        } else {
            self.placeholder.set_shown(tree, false);
            tree.apply_op(self.right_gradient, Op::ResizeWidthTo { width: 1.0, duration: 400.0, easing: Easing::OutPow10 });
        }
    }

    /// The set panels' context menu between frames: a right click opens it (`PanelBeatmapSet.ContextMenuItems`), a
    /// chosen entry acts (Expand activates the set panel, a collection toggle rewrites that collection's hashes for
    /// every difficulty of the set, Delete asks the app to delete the set).
    /// shortcut: difficulty, standalone and group panels get no context menu yet (their `GetForwardActions` menus are
    /// not wired), when the panel menus are ported; upgrade `PanelBeatmap`/`PanelBeatmapStandalone.ContextMenuItems`.
    pub fn process_panels(&mut self, tree: &mut Tree, input: &mut InputManager) {
        for (model, at) in self.view.take_context_menus() {
            let Model::Set(s, _) = model else { continue };
            let Some(set) = self.model.sets.get(s as usize).cloned() else { continue };
            let expanded = self.model.item_of(model).is_some_and(|i| self.model.items[i].expanded);
            let entries = panel_set_menu_entries(&set, expanded, self.filter.collections(), &self.panel_glyphs);
            self.panel_menu_model = Some(model);
            self.panel_menu.show(tree, input, at, &entries);
        }
        if let Some(sub) = self.panel_menu.take_chosen_sub() {
            self.toggle_panel_collection(tree, input, sub);
        }
        if let Some(chosen) = self.panel_menu.take_chosen() {
            match self.panel_menu_label(chosen).as_deref() {
                // lazer: PanelBeatmapSet collapsed: `Expand` (Highlighted) -> `TriggerClick()`
                Some("Expand") => {
                    if let Some(model) = self.panel_menu_model
                        && let Some(i) = self.model.item_of(model)
                    {
                        self.model.activate(i);
                        self.view.activated(tree, model);
                    }
                }
                // lazer: `Delete` (Destructive) -> `songSelect.Delete(beatmapSet)`
                Some("Delete") => {
                    if let Some(Model::Set(s, _)) = self.panel_menu_model {
                        self.out.push(ScreenEvent::DeleteSet(s));
                    }
                }
                // Edit (expanded set), Details..., Copy link and Restore all hidden open lazer/editor/online surfaces
                // this client does not have (the editor and online are out of scope): choosing them only closes the menu.
                _ => {}
            }
            self.panel_menu_model = None;
        }
        self.panel_menu.update_hover(tree, input);
        self.panel_menu.update(tree);
    }

    fn panel_menu_label(&self, index: usize) -> Option<String> {
        // the label of the open menu's entry (the menu keeps its entries; the screen rebuilds them per panel)
        let entries = self.panel_menu_entries_cached();
        entries.get(index).map(|e| e.label.clone())
    }

    fn panel_menu_entries_cached(&self) -> Vec<MenuEntry> {
        self.panel_menu.current_entries()
    }

    /// A collection row of the open sub menu was clicked (`TernaryStateToggleMenuItem`): add every difficulty of the
    /// set to the collection, or remove them all when it already held them all, and keep the icon in step.
    fn toggle_panel_collection(&mut self, tree: &mut Tree, input: &mut InputManager, sub: usize) {
        let Some(Model::Set(s, _)) = self.panel_menu_model else { return };
        let Some(set) = self.model.sets.get(s as usize).cloned() else { return };
        let entries = self.panel_menu.sub_entries();
        let Some(entry) = entries.get(sub) else { return };
        // lazers Collections > "Manage..." (a plain OsuMenuItem): show the manage dialog and close the menu
        if entry.ternary.is_none() && entry.label == "Manage..." {
            self.out.push(ScreenEvent::OpenCollections);
            self.panel_menu.close(tree);
            self.panel_menu_model = None;
            return;
        }
        let was_true = entry.ternary == Some(TernaryState::True);
        let mut collections = self.filter.collections().to_vec();
        let Some(coll) = collections.iter_mut().find(|c| c.name == entry.label) else { return };
        for md5 in set.difficulties.iter().filter_map(|d| d.md5.as_ref()).filter(|m| !m.is_empty()) {
            if was_true {
                coll.md5s.retain(|m| *md5 != *m.as_str());
            } else if !coll.md5s.iter().any(|m| *md5 == *m.as_str()) {
                coll.md5s.push(md5.to_string());
            }
        }
        let updated = coll.clone();
        self.filter.set_collections(tree, input, &collections);
        self.filter.note_toggled_collection(updated);
        let (state, icon) = if was_true {
            (TernaryState::False, None)
        } else {
            (TernaryState::True, self.panel_glyphs.check.clone())
        };
        self.panel_menu.set_sub_state(tree, sub, state, icon);
    }

    pub fn transition(&mut self, tree: &mut Tree, arriving: bool, resuming: bool, focus_selected: bool) {
        // lazer: SongSelect.cs SongSelect.OnEntering / OnResuming / OnSuspending / OnExiting
        tree.set_always_present(self.root, true);
        let duration = crate::fast_mode::duration(if arriving && !resuming { 0.0 } else { 300.0 });
        let alpha = if arriving { Op::FadeIn { duration, easing: Easing::OutQuint } } else { Op::FadeOut { duration, easing: Easing::OutQuint } };
        tree.apply_op(self.root, alpha);
        self.view.visually_focus_selected = focus_selected;
        if !arriving && !focus_selected {
            return;
        }

        // lazer: BeatmapDetailsArea.cs BeatmapDetailsArea.PopIn / PopOut
        let details = self.details.root;
        if arriving && !resuming {
            tree.set_x(details, -150.0);
            tree.set_alpha(details, 0.0);
        }
        let x = if arriving { 0.0 } else { -150.0 };
        tree.apply_op(details, Op::MoveToX { x, duration: crate::fast_mode::duration(600.0), easing: Easing::OutQuint });
        let alpha = if arriving { Op::FadeIn { duration: crate::fast_mode::duration(200.0), easing: Easing::In } } else { Op::FadeOut { duration: crate::fast_mode::duration(200.0), easing: Easing::In } };
        tree.apply_op(details, alpha);
    }

    // lazer: LeftSideInteractionContainer.cs LeftSideInteractionContainer.Update
    pub(super) fn update_carousel(&mut self, tree: &mut Tree, input: &mut InputManager, dt: f64, now: f64) {
        self.update_layout(tree);
        // The title and ranking panels can take hover. Test the padded, sheared area underneath them.
        let inside = input.state.mouse_position_valid && tree.contains(self.left_side, input.state.mouse_position);
        if inside && !self.mouse_contained {
            self.model.scroll_to_selection(false);
        }
        self.mouse_contained = inside;
        self.view.update(tree, input, &mut self.model, dt, now);
    }

    /// lazer: SongSelect.Update: the details area's height and the grid's column widths.
    pub fn update_layout(&mut self, tree: &mut Tree) {
        // detailsArea.Height = wedgesContainer.ChildSize.Y - titleWedge.LayoutSize.Y - 4
        let child_size = tree.child_size(self.wedges_container).y;
        let title_h = tree.layout_size(self.wedge.root).y;
        tree.set_height(self.details.root, child_size - title_h - 4.0);

        // widescreenBonusWidth = Math.Max(0, DrawWidth / DrawHeight - 2f); DrawWidth/DrawHeight of the screen
        let ds = tree.draw_size(self.root);
        let widescreen_bonus = (ds.x / ds.y - 2.0).max(0.0);
        // the dimensions only change with the screen's shape: setting them every frame would allocate
        if self.grid_bonus != Some(widescreen_bonus) {
            self.grid_bonus = Some(widescreen_bonus);
            tree.set_grid_dimensions(
                self.main_grid,
                &[],
                &[
                    Dimension::new(GridSizeMode::Relative, 0.5, 0.0, 700.0 + widescreen_bonus * 100.0),
                    Dimension::DISTRIBUTED,
                    Dimension::new(GridSizeMode::Relative, 0.5, 500.0, 700.0 + widescreen_bonus * 300.0),
                ],
            );
        }
        for &w in &self.wrappers {
            update_shear_aligning(tree, w);
        }
        self.details.update(tree, self.last_dt);
        let dt = self.last_dt;
        self.filter.update(tree, dt);
        let _ = (self.details_wrapper, self.title_wrapper);
    }
}
