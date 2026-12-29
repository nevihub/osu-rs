//! The beatmap carousel's model: the filtered, sorted item list with Y positions, selection, keyboard traversal, scrolling and
//! the range of items that need a drawable (virtualisation). No drawables here; `view.rs` turns the range into panels.
//!
//! lazer: osu.Game/Graphics/Carousel/Carousel.cs Carousel<T>
//! lazer: osu.Game/Graphics/Carousel/CarouselItem.cs CarouselItem
//! lazer: osu.Game/Graphics/Carousel/Carousel.ScrollContainer.cs (scroll layout), osu-framework ScrollContainer (Current / Target)
//! lazer: osu.Game/Screens/Select/BeatmapCarousel.cs BeatmapCarousel
//! lazer: osu.Game/Screens/Select/BeatmapCarouselFilterGrouping.cs BeatmapCarouselFilterGrouping.Run (every group mode, see `grouping.rs`)
//!
//! shortcut: lazer makes an item for every matching beatmap and hides it (`IsVisible = false`); here the beatmap items of a set that is
//! not expanded (or of a collapsed group) are not made at all, and set items of a collapsed group are made hidden (they take part in
//! set traversal as lazer's do). The items are rebuilt from the state (`expanded_group`, `expanded_set`) instead of toggled.
//! shortcut: the carousel filter runs synchronously (lazer runs it on a thread behind a 100 ms debounce); the screen applies the debounce.
//! A set is entered at its first difficulty in carousel order. lazer: SongSelect.requestRecommendedSelection takes
//! `DifficultyRecommender.GetRecommendedBeatmap(...) ?? First()`, and the recommender needs the logged-in user's online pp,
//! so an offline client always gets `First()`.

use super::criteria::{FilterCriteria, GroupMode, SortMode};
use super::data::SetInfo;
use super::filter::{check_criteria_match, compare_beatmaps, compare_difficulty, should_group_beatmaps_together, sort_sets, Bits, SearchIndex};
use super::index_slot::IndexSlot;
use crate::scroll_drag::{DragScroll, DragTracker, ScrollCmd};
use super::grouping::{compare_defs, date_bucket, define_group, GroupContext, GroupDef, ScoreRank, DATE_GROUPS, NO_GROUP};
use std::cmp::Ordering;
use std::collections::HashMap;

pub const SPACING: f32 = 3.0;
/// `CarouselItem.DEFAULT_HEIGHT`
pub const DEFAULT_HEIGHT: f32 = 45.0;
/// `PanelBeatmapSet.HEIGHT`
pub const SET_HEIGHT: f32 = DEFAULT_HEIGHT * 1.6;
/// `PanelBeatmap.HEIGHT`
pub const BEATMAP_HEIGHT: f32 = DEFAULT_HEIGHT;
/// `PanelBeatmapStandalone.HEIGHT`
pub const STANDALONE_HEIGHT: f32 = DEFAULT_HEIGHT * 1.6;
/// `PanelGroup.HEIGHT`
pub const GROUP_HEIGHT: f32 = DEFAULT_HEIGHT * 1.2;
/// `OsuGameBase.SAMPLE_DEBOUNCE_TIME`
pub const SAMPLE_DEBOUNCE_TIME: f64 = 20.0;
const NONE: u32 = u32::MAX;

/// What an item stands for: a `GroupDefinition`, a `GroupedBeatmapSet` or a `GroupedBeatmap` (indexes into the library's sets, and
/// the group: the key of its definition in `Carousel::group_defs`, `NO_GROUP` for `Group == null`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Model {
    Group(u32),
    Set(u32, u32),
    Beatmap(u32, u16, u32),
}

impl Model {
    /// The set of a set or beatmap model.
    pub fn set(self) -> Option<u32> {
        match self {
            Model::Group(_) => None,
            Model::Set(s, _) | Model::Beatmap(s, _, _) => Some(s),
        }
    }
}

/// lazer: CarouselItem
#[derive(Clone, Debug)]
pub struct Item {
    pub model: Model,
    /// `CarouselYPosition`
    pub y: f64,
    /// `DrawHeight`
    pub height: f32,
    pub depth_layer: i32,
    pub visible: bool,
    pub expanded: bool,
    pub lenience_above: f32,
    pub lenience_below: f32,
    /// `NestedItemCount` (group items)
    pub nested: u32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sound {
    /// `SongSelect/select-difficulty` from keyboard traversal
    Traversal,
    /// `SongSelect/select-difficulty` from activating a difficulty
    ChangeDifficulty,
    /// `SongSelect/select-expand`
    ChangeSet,
    /// `SongSelect/select-group`
    ToggleGroup,
    /// `SongSelect/random-spin` at this frequency, then `select-random`
    RandomSpin(f64),
    /// `SongSelect/select-random`, played right after the spin sample
    RandomSelect,
    /// `UI/generic-error`: a random or rewind that found nothing to go to (`SongSelect.CreateFooterButtons`' `errorSample`)
    GenericError,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// `RequestSelection(GroupedBeatmap)`: the screen debounces and sets the global beatmap (set, difficulty, group)
    RequestSelection(u32, u16, u32),
    /// `RequestPresentBeatmap`: start the map (`SelectAndRun(b, OnStart)`)
    RequestPresent(u32, u16),
    /// `NewItemsPresented`: a filter pass finished
    NewItemsPresented,
    Sound(Sound),
}

/// What `GlobalAction` the carousel handles (`Carousel.OnPressed`) plus the scroll container's keys.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Select,
    SelectPrevious,
    SelectNext,
    ActivatePreviousSet,
    ActivateNextSet,
    ExpandPreviousGroup,
    ExpandNextGroup,
    ToggleCurrentGroup,
    /// lazer: `GlobalAction.IncreaseModSpeed` / `DecreaseModSpeed`, handled by the host's `ModSpeedHotkeyHandler`
    /// port (song select's mods are the host's, not the model's); the model does nothing with them.
    IncreaseModSpeed,
    DecreaseModSpeed,
    PageUp,
    PageDown,
    ListStart,
    ListEnd,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Traversal {
    Keyboard,
    Set,
    Group,
    Page,
    Edge,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PendingScroll {
    None,
    Standard,
    Immediate,
}

/// lazer: Carousel.Selection
#[derive(Clone, Copy, Debug, Default)]
struct Selection {
    model: Option<Model>,
    item: Option<usize>,
    y: Option<f64>,
}

/// osu-framework ScrollContainer: `Current` follows `Target` exponentially.
#[derive(Clone, Debug)]
pub struct ScrollModel {
    pub current: f64,
    pub target: f64,
    distance_decay: f64,
    /// the content height (`Panels.Height`) and the viewport height (`DrawHeight`)
    pub content: f32,
    pub viewport: f32,
    /// `Scrollbar.DrawSize.Y`, set by the view
    pub scrollbar_size: f32,
    /// the content or the scrollbar is being dragged, or the right mouse button scrolls absolutely (`IsDragging`)
    pub is_dragging: bool,
    tracker: DragTracker,
}

const DISTANCE_DECAY_JUMP: f64 = 0.01;
const DISTANCE_DECAY_CLAMPING: f64 = 0.012;
const CLAMP_EXTENSION: f64 = 500.0;
/// `ScrollContainer.ScrollDistance`
const SCROLL_DISTANCE: f64 = 80.0;
/// `Carousel.ScrollContainer.ScrollbarPaddingTop` (5)
pub const SCROLLBAR_PADDING_TOP: f64 = 5.0;
/// `Carousel.ScrollContainer.ScrollbarPaddingBottom` (5), set to 70 by `BeatmapCarousel` ("account for the osu! logo being in the way")
pub const SCROLLBAR_PADDING_BOTTOM: f64 = 70.0;

impl ScrollModel {
    fn new() -> Self {
        ScrollModel { current: 0.0, target: 0.0, distance_decay: f64::INFINITY, content: 0.0, viewport: 0.0, scrollbar_size: 0.0, is_dragging: false, tracker: DragTracker::default() }
    }

    /// `ScrollableExtent`
    pub fn extent(&self) -> f64 {
        (self.content as f64 - self.viewport as f64).max(0.0)
    }

    /// `Clamp(position, extension)`
    pub fn clamp(&self, position: f64, extension: f64) -> f64 {
        position.clamp(-extension, self.extent() + extension)
    }

    /// `ScrollTo(value, animated, decay)`
    pub fn scroll_to(&mut self, value: f64, animated: bool, decay: Option<f64>) {
        self.target = self.clamp(value, CLAMP_EXTENSION);
        if animated {
            self.distance_decay = decay.unwrap_or(DISTANCE_DECAY_JUMP);
        } else {
            self.current = self.target;
        }
    }

    /// `OnScroll`: `scrollByOffset(ScrollDistance * -delta, true, 0.01)` (a non-precise wheel)
    pub fn on_scroll(&mut self, delta_y: f64) {
        let v = self.target + SCROLL_DISTANCE * -delta_y;
        self.scroll_to(v, true, Some(0.01));
    }

    /// What the song list's scroll container does with one command its input handler queued (the wheel, a drag of the content or of the
    /// scrollbar, the right-mouse absolute scroll).
    pub fn apply(&mut self, cmd: ScrollCmd) {
        crate::scroll_drag::apply(self, cmd);
    }

    /// `OffsetScrollPosition`
    pub fn offset(&mut self, offset: f64) {
        self.target += offset;
        self.current += offset;
    }

    /// `updatePosition` for `dt` milliseconds (not dragging)
    pub fn update(&mut self, dt: f64) {
        if dt <= 0.0 {
            // no time passed: `exp(-inf * 0)` would be NaN (a frame of the stepped clock can have dt 0)
            return;
        }
        let mut decay = self.distance_decay;
        if !self.is_dragging && self.current != self.clamp(self.current, 0.0) && self.target != self.clamp(self.target, -0.01) {
            self.target = self.clamp(self.target, CLAMP_EXTENSION);
            if (self.current < self.target && self.target < 0.0) || (self.current > self.target && self.target > self.extent()) {
                decay = DISTANCE_DECAY_CLAMPING * 2.0;
            }
            let c = self.clamp(self.target, 0.0);
            self.target = c + (self.target - c) * (-DISTANCE_DECAY_CLAMPING * dt).exp();
            let ct = self.clamp(self.target, 0.0);
            if (ct - self.target).abs() <= 1e-3 {
                self.target = ct;
            }
        }
        // Interpolation.Lerp(Target, Current, Math.Exp(-decay * dt))
        let k = (-decay * dt).exp();
        self.current = self.target + (self.current - self.target) * k;
        if (self.current - self.target).abs() <= 1e-3 {
            self.current = self.target;
        }
    }
}

impl DragScroll for ScrollModel {
    fn tracker(&mut self) -> &mut DragTracker {
        &mut self.tracker
    }
    fn current(&self) -> f64 {
        self.current
    }
    fn target(&self) -> f64 {
        self.target
    }
    fn set_target(&mut self, target: f64) {
        self.target = target;
    }
    fn extent(&self) -> f64 {
        ScrollModel::extent(self)
    }
    fn scroll_to(&mut self, value: f64, animated: bool, decay: f64) {
        ScrollModel::scroll_to(self, value, animated, Some(decay));
    }
    /// `Carousel.ScrollContainer.FromScrollbarPosition`: the bar's travel is padded at both ends
    fn scroll_from_scrollbar(&self, position: f32) -> f32 {
        // ScrollbarMovementExtent = Math.Max(DisplayableContent - Scrollbar.DrawSize[ScrollDim], 0)
        let movement = (self.viewport as f64 - self.scrollbar_size as f64).max(0.0);
        if movement.abs() < 1e-7 {
            return 0.0;
        }
        (self.extent() * ((position as f64 - SCROLLBAR_PADDING_TOP) / (movement - (SCROLLBAR_PADDING_TOP + SCROLLBAR_PADDING_BOTTOM)))) as f32
    }
    fn scrollbar_size(&self) -> f32 {
        self.scrollbar_size
    }
}

pub struct Carousel {
    pub sets: Vec<SetInfo>,
    /// `BeatmapInfo.StarRating` per difficulty (flat, as `flat_base`): the rows' own, then what the background rater finds. The rows are the
    /// library's too and stay as they are.
    stars: Vec<f64>,
    index: IndexSlot,
    /// difficulties of the ruleset that are not hidden (bits as in `SearchIndex::term_bits`)
    eligible: Bits,
    /// `criteria.Ruleset` (osu!standard)
    ruleset: i32,
    pub criteria: Option<FilterCriteria>,
    // sorting: recomputed when the sort mode or the grouping of beatmaps changes
    sorted_for: Option<(SortMode, bool)>,
    set_order: Vec<u32>,
    /// per set, its difficulty indices in `compareDifficulty` order (stable)
    diff_order: Vec<u16>,
    /// sets whose slice of `diff_order` is stale after `apply_star_ratings`; only recorded while a grouped-together order is built
    diff_dirty: std::collections::HashSet<u32>,
    flat_order: Vec<(u32, u16)>,
    /// `BeatmapDifficultyCache` values: the star rating of a difficulty for the selected mods, where one has arrived. The panels and the wedge
    /// show it (`starRatingDisplay.Current`); sorting, grouping and filtering keep using `BeatmapInfo.StarRating` (`stars`).
    shown_stars: HashMap<(u32, u16), f64>,

    pub items: Vec<Item>,
    /// indices of the visible items, ascending, rebuilt with `items` (`rebuild_items` is its only writer)
    visible_indices: Vec<u32>,
    flat_base: Vec<u32>,
    together: bool,
    /// `BeatmapItemsCount` of the last pass
    pub matched_beatmaps: usize,
    /// the matching difficulties (bits over `flat_base[set] + difficulty`)
    matched: Bits,

    /// the group mode of the last pass (`GroupMode.Variant` is `None` for osu!standard) and whether there are group headers
    group_mode: GroupMode,
    group_active: bool,
    /// Local definition indices become panel keys by adding this mode's base.
    group_base: u32,
    group_defs: Vec<GroupDef>,
    def_ids: HashMap<String, u32>,
    /// Local group index of every difficulty (`NO_GROUP` when it is in none).
    group_keys: Vec<u32>,
    /// `(mode, built_at_ms, valid_until_ms)` the `group_keys` were built under (see `ensure_group_keys`).
    group_keys_for: Option<(GroupMode, i64, i64)>,
    /// the matching difficulties in display order, group after group, and the groups' ranges in it
    entries: Vec<(u32, u16)>,
    passes: Vec<Pass>,
    /// `Pass` index of a group key (`NONE` when the group has no beatmaps in this pass)
    pass_of_key: Vec<u32>,
    /// the user's top local rank per difficulty (by `MD5Hash`), for `GroupMode.RankAchieved`
    local_ranks: HashMap<String, ScoreRank>,
    /// `criteria.LocalUserUsername`
    pub local_user: String,
    /// `DateTimeOffset.Now` override for the date groups (tests)
    pub now_ms: Option<i64>,

    expanded_set: Option<(u32, u32)>,
    expanded_group: Option<u32>,
    selection: Selection,
    keyboard: Selection,
    selection_valid: bool,
    pending_scroll: PendingScroll,

    pub scroll: ScrollModel,
    pub draw_height: f32,
    pub bleed_top: f32,
    pub bleed_bottom: f32,
    pub distance_offscreen_to_preload: f32,
    displayed_range: Option<(i64, i64)>,
    /// the number of panels that are drawn (`Scroll.Panels.Count`), used for the page size
    pub panel_count: usize,

    time: f64,
    audio_last_playback: f64,
    pub events: Vec<Event>,

    visited: std::collections::HashSet<(u32, u16)>,
    history: Vec<(u32, u16, u32)>,
    rng: crate::rng::DotNetRandom,
    /// lazer: `OsuSetting.RandomSelectAlgorithm` is `Random` (any beatmap, repeats allowed) instead of `RandomPermutation`
    pub true_random: bool,
}

/// One group of the last pass: its key, its range in `entries` and its `NestedItemCount`.
#[derive(Clone, Copy, Debug)]
struct Pass {
    key: u32,
    start: usize,
    end: usize,
    nested: u32,
}

impl Carousel {
    pub fn new(sets: Vec<SetInfo>) -> Carousel {
        use std::hash::{BuildHasher, RandomState};
        Self::with_seed(sets, RandomState::new().hash_one(()) as i32)
    }

    /// lazer: BeatmapCarousel.cs NextRandom draws with RNG.Next(count). A separate
    /// stream keeps the picks independent of visual effects and reproducible from a seed.
    pub fn with_seed(sets: Vec<SetInfo>, seed: i32) -> Carousel {
        let index = IndexSlot::new(&sets);
        let n = sets.len();
        let mut flat_base = Vec::with_capacity(n + 1);
        let mut total = 0u32;
        for s in &sets {
            flat_base.push(total);
            total += s.difficulties.len() as u32;
        }
        flat_base.push(total);
        let mut eligible = vec![0u64; total.div_ceil(64) as usize];
        for (si, s) in sets.iter().enumerate() {
            for (di, d) in s.difficulties.iter().enumerate() {
                if d.rare().ruleset == 0 && !d.rare().hidden {
                    let i = flat_base[si] as usize + di;
                    eligible[i >> 6] |= 1 << (i & 63);
                }
            }
        }
        let stars = sets.iter().flat_map(|s| s.difficulties.iter()).map(|d| d.star_rating.unwrap_or(0.0)).collect();
        Carousel {
            sets,
            stars,
            index,
            eligible,
            ruleset: 0,
            criteria: None,
            sorted_for: None,
            set_order: Vec::new(),
            diff_order: Vec::new(),
            diff_dirty: Default::default(),
            flat_order: Vec::new(),
            items: Vec::new(),
            visible_indices: Vec::new(),
            flat_base,
            together: true,
            matched_beatmaps: 0,
            matched: Vec::new(),
            group_mode: GroupMode::None,
            group_active: false,
            group_base: 0,
            group_defs: Vec::new(),
            def_ids: HashMap::new(),
            group_keys: Vec::new(),
            group_keys_for: None,
            entries: Vec::new(),
            passes: Vec::new(),
            pass_of_key: Vec::new(),
            local_ranks: HashMap::new(),
            local_user: "Guest".to_string(),
            now_ms: None,
            expanded_set: None,
            expanded_group: None,
            selection: Selection::default(),
            keyboard: Selection::default(),
            selection_valid: true,
            pending_scroll: PendingScroll::None,
            scroll: ScrollModel::new(),
            draw_height: 0.0,
            bleed_top: 0.0,
            bleed_bottom: 0.0,
            // BeatmapCarousel ctor: DistanceOffscreenToPreload = 100
            distance_offscreen_to_preload: 100.0,
            displayed_range: None,
            shown_stars: HashMap::new(),
            panel_count: 0,
            time: 0.0,
            audio_last_playback: 0.0,
            events: Vec::new(),
            visited: Default::default(),
            history: Vec::new(),
            rng: crate::rng::DotNetRandom::new(seed),
            true_random: false,
        }
    }

    /// New star ratings from the app's background rater: `(set, difficulty, stars)`. Returns how many changed. The order is stale until the
    /// next `filter` (the screen applies it at most once a second). Only the `Difficulty` sort orders sets by stars, so every other built
    /// order is kept: grouped together, just the changed sets' within-set order is rebuilt at the next `filter`; the star groups are the
    /// only groups rebuilt (and only when they are the cached ones).
    pub fn apply_star_ratings(&mut self, updates: &[(u32, u16, f64)]) -> usize {
        let mut n = 0;
        let track_sets = matches!(self.sorted_for, Some((sort, true)) if sort != SortMode::Difficulty);
        for &(s, d, stars) in updates {
            if let Some(i) = self.flat(s, d)
                && self.stars[i] != stars
            {
                self.stars[i] = stars;
                n += 1;
                if track_sets { self.diff_dirty.insert(s); }
            }
        }
        if n > 0 {
            // the star groups follow the ratings; no other group reads them
            if matches!(self.group_keys_for, Some((GroupMode::Difficulty, ..))) {
                self.group_keys_for = None;
            }
            if matches!(self.sorted_for, Some((SortMode::Difficulty, _))) {
                self.sorted_for = None;
            }
        }
        n
    }

    /// The star rating the panels and the wedge show for `(set, difficulty)`: the mod-adjusted value when one has arrived, else `StarRating`
    /// (what `GetBindableDifficulty` starts with: `new StarDifficulty(beatmapInfo.StarRating, 0)`).
    pub fn shown_stars(&self, s: u32, d: u16) -> f64 {
        self.shown_stars.get(&(s, d)).copied().unwrap_or_else(|| self.flat(s, d).map_or(0.0, |i| self.stars[i]))
    }

    /// The place of `(set, difficulty)` in `stars`.
    fn flat(&self, s: u32, d: u16) -> Option<usize> {
        self.sets.get(s as usize)?.difficulties.get(d as usize)?;
        Some(self.flat_base[s as usize] as usize + d as usize)
    }

    /// The stored star ratings (`BeatmapInfo.StarRating`) of a set's difficulties.
    pub fn stars_of(&self, s: u32) -> &[f64] {
        &self.stars[self.flat_base[s as usize] as usize..self.flat_base[s as usize + 1] as usize]
    }

    /// New mod-adjusted star ratings `(set, difficulty, stars)`; `None` goes back to the stored rating. Returns how many shown values changed.
    pub fn set_shown_stars(&mut self, updates: &[(u32, u16, Option<f64>)]) -> usize {
        let mut n = 0;
        for &(s, d, stars) in updates {
            let before = self.shown_stars(s, d);
            match stars {
                Some(v) => {
                    self.shown_stars.insert((s, d), v);
                }
                None => {
                    self.shown_stars.remove(&(s, d));
                }
            }
            if self.shown_stars(s, d) != before {
                n += 1;
            }
        }
        n
    }

    /// The user's top local rank per difficulty (`MD5Hash` to rank), what `GroupMode.RankAchieved` groups by (lazer:
    /// `BeatmapCarousel.GetBeatmapInfoGuidToTopRankMapping`). Takes effect with the next `filter`.
    pub fn set_local_ranks(&mut self, ranks: HashMap<String, ScoreRank>) {
        self.local_ranks = ranks;
        self.group_keys_for = None;
    }

    /// The top local ranks last fed in (`set_local_ranks`), kept when the sets are replaced.
    pub fn local_ranks(&self) -> &HashMap<String, ScoreRank> {
        &self.local_ranks
    }

    /// `DisplayableItems`
    pub fn displayable_items(&self) -> usize {
        self.items.len()
    }

    /// A play has the window: nobody searches until the menu is back, so the search index goes (see `rebuild_index`).
    pub fn release_index(&mut self) {
        self.index.release();
    }

    /// The menu is back: a released search index is made again on a thread. A filter that comes first waits for it.
    pub fn rebuild_index(&mut self) {
        self.index.rebuild(&self.sets);
    }

    /// Whether the search index is in memory or on its way.
    pub fn has_index(&self) -> bool {
        self.index.wanted()
    }

    /// The size of the carousel (`DrawHeight`) and its bleed (`BleedTop`, `BleedBottom`).
    pub fn set_geometry(&mut self, draw_height: f32, bleed_top: f32, bleed_bottom: f32) {
        if draw_height != self.draw_height {
            // OnInvalidate(DrawSize): selectionValid.Invalidate()
            self.selection_valid = false;
        }
        self.draw_height = draw_height;
        self.bleed_top = bleed_top;
        self.bleed_bottom = bleed_bottom;
        self.scroll.viewport = draw_height;
    }

    fn visible_half_height(&self) -> f32 {
        (self.draw_height + self.bleed_bottom + self.bleed_top) / 2.0
    }

    pub fn beatmaps_grouped_together(&self) -> bool {
        self.together
    }

    // ------------------------------------------------------------------ filtering

    /// lazer: BeatmapCarousel.Filter + Carousel.performFilter (synchronous) + HandleFilterCompleted + refreshAfterSelection
    pub fn filter(&mut self, criteria: FilterCriteria) {
        let together = should_group_beatmaps_together(&criteria);
        self.ensure_sorted(&criteria, together);
        self.together = together;
        self.build_entries(&criteria);
        self.rebuild_items();
        self.criteria = Some(criteria);

        // Carousel.performFilter, on the update thread:
        self.displayed_range = None;
        self.handle_filter_completed();
        self.refresh_after_selection();
        // `if (!Scroll.UserScrolling) ScrollToSelection(immediate: true)`
        self.scroll_to_selection(true);
        self.events.push(Event::NewItemsPresented);
    }

    fn ensure_sorted(&mut self, criteria: &FilterCriteria, together: bool) {
        if self.sorted_for == Some((criteria.sort, together)) {
            if together && !self.diff_dirty.is_empty() {
                self.resort_diff_dirty();
            }
            return;
        }
        let sets = &self.sets;
        let sort = criteria.sort;
        if together {
            self.set_order.clear();
            self.set_order.extend((0..sets.len() as u32).filter(|&s| !sets[s as usize].difficulties.is_empty()));
            sort_sets(sets, &mut self.set_order, sort);
            // The sort between sets cannot change the order inside them. Account for
            // any star updates that arrived just before switching sort modes.
            if matches!(self.sorted_for, Some((_, true))) {
                self.resort_diff_dirty();
            } else {
                self.diff_order.clear();
                self.diff_order.reserve(self.flat_base[sets.len()] as usize);
                for (si, s) in sets.iter().enumerate() {
                    let base = self.flat_base[si] as usize;
                    self.diff_order.extend(0..s.difficulties.len() as u16);
                    let of = |d: u16| (&s.difficulties[d as usize], self.stars[base + d as usize]);
                    self.diff_order[base..].sort_by(|&a, &b| compare_difficulty(of(a), of(b)));
                }
            }
            self.flat_order.clear();
        } else {
            let mut flat: Vec<(u32, u16)> = Vec::with_capacity(self.flat_base[sets.len()] as usize);
            for (si, s) in sets.iter().enumerate() {
                flat.extend((0..s.difficulties.len() as u16).map(|d| (si as u32, d)));
            }
            let star = |s: u32, d: u16| self.stars[self.flat_base[s as usize] as usize + d as usize];
            flat.sort_by(|&(sa, da), &(sb, db)| compare_beatmaps(&sets[sa as usize], da as usize, &sets[sb as usize], db as usize, (star(sa, da), star(sb, db)), sort, false));
            self.flat_order = flat;
            self.set_order.clear();
            self.diff_order.clear();
        }
        self.diff_dirty.clear();
        self.sorted_for = Some((criteria.sort, together));
    }

    /// Re-sorts only the sets whose difficulties changed star rating since `diff_order` was built. Each slice is reset to difficulty
    /// order first, so equal-star ties keep their original index order exactly as the stable full rebuild would leave them.
    fn resort_diff_dirty(&mut self) {
        for s in self.diff_dirty.drain() {
            let Some(set) = self.sets.get(s as usize) else { continue };
            let n = set.difficulties.len();
            if n < 2 {
                continue;
            }
            let base = self.flat_base[s as usize] as usize;
            let of = |d: u16| (&set.difficulties[d as usize], self.stars[base + d as usize]);
            let slice = &mut self.diff_order[base..base + n];
            for (i, v) in slice.iter_mut().enumerate() {
                *v = i as u16;
            }
            slice.sort_by(|&a, &b| compare_difficulty(of(a), of(b)));
        }
    }

    /// The matching filter (as bits over all difficulties), then the grouping filter: `entries` and `passes`.
    fn build_entries(&mut self, criteria: &FilterCriteria) {
        let ruleset = self.ruleset;
        // The search terms are matched for all difficulties at once (cached per term); a scoped set and the numeric id fallback of a
        // single number term need the per-difficulty check of lazer's code.
        let fast = criteria.selected_beatmap_set.is_none() && criteria.search_number.is_none();
        // Without a term every difficulty is a candidate, and a list back from a play need not wait for the index.
        let mut bits: Bits = if fast && !criteria.search_terms.is_empty() { self.index.get(&self.sets).terms_bits(&criteria.search_terms) } else { vec![u64::MAX; self.eligible.len()] };
        // hidden beatmaps and other rulesets are skipped (BeatmapCarouselFilterMatching)
        if fast {
            bits.iter_mut().zip(&self.eligible).for_each(|(a, e)| *a &= *e);
        }
        if !fast || criteria.has_non_term_filters() {
            let index = &*self.index.get(&self.sets);
            for si in 0..self.sets.len() {
                let base = self.flat_base[si] as usize;
                for di in 0..self.sets[si].difficulties.len() {
                    let flat = base + di;
                    if !SearchIndex::has(&bits, flat) {
                        continue;
                    }
                    let ok = (fast || !self.sets[si].difficulties[di].rare().hidden) && check_criteria_match(index, &self.sets, si, di, self.stars[flat], criteria, ruleset, fast);
                    if !ok {
                        bits[flat >> 6] &= !(1 << (flat & 63));
                    }
                }
            }
        }
        // bits beyond the last difficulty are not matches
        let total = self.flat_base[self.sets.len()] as usize;
        if !total.is_multiple_of(64) {
            let last = bits.len() - 1;
            bits[last] &= (1u64 << (total % 64)) - 1;
        }
        self.matched = bits;

        // the matching beatmaps in sort order: whole sets in `set_order` (their difficulties in `diff_order`), or single difficulties
        let mut sorted: Vec<(u32, u16)> = std::mem::take(&mut self.entries);
        sorted.clear();
        if self.together {
            for &si in &self.set_order {
                let base = self.flat_base[si as usize] as usize;
                let n = self.sets[si as usize].difficulties.len();
                for k in 0..n {
                    let d = self.diff_order[base + k];
                    if SearchIndex::has(&self.matched, base + d as usize) {
                        sorted.push((si, d));
                    }
                }
            }
        } else {
            for &(si, di) in &self.flat_order {
                if SearchIndex::has(&self.matched, self.flat_base[si as usize] as usize + di as usize) {
                    sorted.push((si, di));
                }
            }
        }

        // the group mode (`GroupMode.Variant` of a ruleset with one variant is `None`)
        let mode = if criteria.group == GroupMode::Variant { GroupMode::None } else { criteria.group };
        if mode != self.group_mode {
            // lazer: BeatmapCarouselFilterGrouping.cs BeatmapCarouselFilterGrouping.getGroupsBy
            // Titles identify groups only within one grouping. Keep old panel IDs distinct
            // while the view retires them, but release their definitions immediately.
            let next = self.group_base as usize + self.group_defs.len();
            self.group_base = if next + self.stars.len() > NO_GROUP as usize { 0 } else { next as u32 };
            self.group_defs.clear();
            self.def_ids.clear();
            self.group_keys_for = None;
            self.expanded_group = None;
            self.group_mode = mode;
        }
        self.group_active = self.group_mode != GroupMode::None;
        self.passes.clear();
        if !self.group_active {
            self.entries = sorted;
            self.passes.push(Pass { key: NO_GROUP, start: 0, end: self.entries.len(), nested: 0 });
            self.matched_beatmaps = self.entries.len();
            self.pass_of_key.clear();
            return;
        }
        self.ensure_group_keys();
        // getGroupsBy: the beatmaps go to their group in sort order, the groups are ordered by `Order`, then `Title`
        let mut used: Vec<u32> = Vec::new();
        let mut counts: Vec<u32> = vec![0; self.group_defs.len()];
        for &(s, d) in &sorted {
            let k = self.group_keys[self.flat_base[s as usize] as usize + d as usize];
            if k != NO_GROUP {
                if counts[k as usize] == 0 {
                    used.push(k);
                }
                counts[k as usize] += 1;
            }
        }
        used.sort_by(|&a, &b| compare_defs(&self.group_defs[a as usize], &self.group_defs[b as usize]));
        self.pass_of_key.clear();
        self.pass_of_key.resize(self.group_defs.len(), NONE);
        let mut at = 0usize;
        for (p, &k) in used.iter().enumerate() {
            self.pass_of_key[k as usize] = p as u32;
            self.passes.push(Pass { key: self.group_base + k, start: at, end: at + counts[k as usize] as usize, nested: 0 });
            at += counts[k as usize] as usize;
        }
        let mut fill: Vec<usize> = self.passes.iter().map(|p| p.start).collect();
        let mut grouped = vec![(0u32, 0u16); at];
        for &(s, d) in &sorted {
            let k = self.group_keys[self.flat_base[s as usize] as usize + d as usize];
            if k != NO_GROUP {
                let p = self.pass_of_key[k as usize] as usize;
                grouped[fill[p]] = (s, d);
                fill[p] += 1;
            }
        }
        // `NestedItemCount`: set headers when the sets are grouped together, else the beatmaps
        for p in 0..self.passes.len() {
            let (a, b) = (self.passes[p].start, self.passes[p].end);
            let nested = if self.together { (a..b).filter(|&i| i == a || grouped[i].0 != grouped[i - 1].0).count() } else { b - a };
            self.passes[p].nested = nested as u32;
        }
        self.matched_beatmaps = grouped.len();
        self.entries = grouped;
    }

    /// Reuse relative date groups until the first map crosses a date boundary.
    /// A clock that moves back before the last build also needs fresh keys.
    fn ensure_group_keys(&mut self) {
        let now = self.now_ms.unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0));
        if let Some((mode, built_at, valid_until)) = self.group_keys_for
            && mode == self.group_mode
            && (built_at..valid_until).contains(&now)
        {
            return;
        }
        let ctx = GroupContext { now_ms: now, local_user: &self.local_user };
        let total = self.flat_base[self.sets.len()] as usize;
        let mut keys = std::mem::take(&mut self.group_keys);
        keys.clear();
        keys.reserve(total);
        let mut valid_until = i64::MAX;
        let mut date_keys = [None; DATE_GROUPS];
        let mode = self.group_mode;
        let set_wide = matches!(mode,
            GroupMode::Artist | GroupMode::Author | GroupMode::Title | GroupMode::DateAdded | GroupMode::DateRanked
                | GroupMode::RankedStatus | GroupMode::Source | GroupMode::Collections | GroupMode::MyMaps | GroupMode::Favourites
        );
        for s in &self.sets {
            for d in s.difficulties.iter() {
                // Intern a relative title once per bucket, including "Never".
                let date = match mode {
                    GroupMode::DateAdded => Some(Some(s.date_added())),
                    GroupMode::LastPlayed => Some(d.last_played_ms),
                    _ => None,
                };
                let mut define = || {
                    let rank = if mode == GroupMode::RankAchieved { d.md5.as_ref().and_then(|m| m.with_str(|m| self.local_ranks.get(m).copied())) } else { None };
                    let Some(def) = define_group(mode, s, d, self.stars[keys.len()], rank, &ctx) else { return NO_GROUP };
                    *self.def_ids.entry(def.uncased()).or_insert_with(|| {
                        let k = self.group_defs.len() as u32;
                        self.group_defs.push(def);
                        k
                    })
                };
                let key = if let Some(date) = date {
                    let (bucket, until) = date_bucket(date, now);
                    valid_until = valid_until.min(until);
                    *date_keys[bucket].get_or_insert_with(define)
                } else {
                    define()
                };
                if set_wide {
                    keys.resize(keys.len() + s.difficulties.len(), key);
                    break;
                }
                keys.push(key);
            }
        }
        self.group_keys = keys;
        self.group_keys_for = Some((self.group_mode, now, valid_until));
    }

    /// The group definition of a key.
    pub fn group_def(&self, key: u32) -> &GroupDef {
        &self.group_defs[(key - self.group_base) as usize]
    }

    /// Whether the last pass had group headers.
    pub fn grouped(&self) -> bool {
        self.group_active
    }

    /// The group a difficulty is in under the current pass (`NO_GROUP` without groups), `None` when it is not in the list.
    fn group_of(&self, set: u32, diff: u16) -> Option<u32> {
        let flat = self.flat_base[set as usize] as usize + diff as usize;
        if !SearchIndex::has(&self.matched, flat) {
            return None;
        }
        if !self.group_active {
            return Some(NO_GROUP);
        }
        match self.group_keys[flat] {
            NO_GROUP => None,
            k => Some(self.group_base + k),
        }
    }

    /// `grouping.ItemMap.ContainsKey(GroupedBeatmap)`
    fn contains_beatmap(&self, set: u32, diff: u16, key: u32) -> bool {
        self.group_of(set, diff) == Some(key)
    }

    /// `GetCarouselItems().OfType<GroupedBeatmap>().FirstOrDefault(gb => gb.Beatmap == beatmap)`: the group of the first instance.
    fn first_instance(&self, set: u32, diff: u16) -> Option<u32> {
        self.group_of(set, diff)
    }

    /// Which difficulties of `set` (by index) pass the filter, in the group `group` (`PanelBeatmapSet.VisibleBeatmaps`).
    pub fn visible_difficulties(&self, set: u32, group: u32) -> Vec<bool> {
        (0..self.sets[set as usize].difficulties.len()).map(|d| self.group_of(set, d as u16) == Some(group)).collect()
    }

    /// `visible_difficulties` into a vector the caller keeps.
    pub fn visible_difficulties_into(&self, set: u32, group: u32, out: &mut Vec<bool>) {
        out.clear();
        out.extend((0..self.sets[set as usize].difficulties.len()).map(|d| self.group_of(set, d as u16) == Some(group)));
    }

    /// The matching difficulties of `set` in display order (in group `group`).
    fn matched_diffs(&self, set: u32, group: u32) -> impl Iterator<Item = u16> + '_ {
        let base = self.flat_base[set as usize] as usize;
        let n = self.sets[set as usize].difficulties.len();
        // `diff_order` is only built for sets grouped together
        (0..n).map(move |k| if self.together { self.diff_order[base + k] } else { k as u16 }).filter(move |&d| self.group_of(set, d) == Some(group))
    }

    /// The items from the state: group headers, set headers (or standalone beatmaps), and the beatmaps of the expanded set.
    ///
    /// lazer: BeatmapCarouselFilterGrouping.Run (the items), BeatmapCarousel.setExpansionStateOfGroup / setExpansionStateOfSetItems (their
    /// `IsVisible` and `IsExpanded`)
    fn rebuild_items(&mut self) {
        let mut items = std::mem::take(&mut self.items);
        items.clear();
        let mk = |model, height, depth_layer, visible, expanded, nested| Item { model, y: 0.0, height, depth_layer, visible, expanded, lenience_above: 0.0, lenience_below: 0.0, nested };
        for pass in &self.passes {
            let key = pass.key;
            let grouped = self.group_active;
            // without groups everything is visible; `canMakeVisible = !GroupItems.Any() || ExpandedGroup == set.Group`
            let visible = !grouped || self.expanded_group == Some(key);
            if grouped {
                items.push(mk(Model::Group(key), GROUP_HEIGHT, -2, true, visible, pass.nested));
            }
            let members = &self.entries[pass.start..pass.end];
            if self.together {
                let mut i = 0;
                while i < members.len() {
                    let s = members[i].0;
                    let mut j = i + 1;
                    while j < members.len() && members[j].0 == s {
                        j += 1;
                    }
                    let expanded = self.expanded_set == Some((s, key));
                    items.push(mk(Model::Set(s, key), SET_HEIGHT, -1, visible, expanded, 0));
                    if expanded && visible {
                        for &(_, d) in &members[i..j] {
                            items.push(mk(Model::Beatmap(s, d, key), BEATMAP_HEIGHT, 0, true, false, 0));
                        }
                    }
                    i = j;
                }
            } else {
                for &(s, d) in members {
                    items.push(mk(Model::Beatmap(s, d, key), STANDALONE_HEIGHT, 0, visible, false, 0));
                }
            }
        }
        self.visible_indices.clear();
        self.visible_indices.extend(items.iter().enumerate().filter(|(_, i)| i.visible).map(|(i, _)| i as u32));
        self.items = items;
    }

    /// lazer: BeatmapCarousel.HandleFilterCompleted
    fn handle_filter_completed(&mut self) {
        self.attempt_select_single_filtered_result();
        if let Some(Model::Beatmap(s, d, g)) = self.selection.model {
            // Check whether the selection-group mapping is still valid post-filter.
            if !self.contains_beatmap(s, d, g) {
                // If the group no longer exists (or the item no longer exists in the previous group), grab an arbitrary other instance of
                // the beatmap under the first group encountered. Only on a positive hit, so the selection is not lost.
                if let Some(k) = self.first_instance(s, d) {
                    self.set_current_selection(Some(Model::Beatmap(s, d, k)));
                }
            }
        }
        // Transfer the previous flag states across to the new models: the items are made from `expanded_set` and `expanded_group`.
    }

    /// Every matching beatmap with its group, in display order (`GetCarouselItems().OfType<GroupedBeatmap>()` including the hidden ones).
    fn grouped_beatmaps(&self) -> impl Iterator<Item = (u32, u16, u32)> + '_ {
        self.passes.iter().flat_map(move |p| self.entries[p.start..p.end].iter().map(move |&(s, d)| (s, d, p.key)))
    }

    fn attempt_select_single_filtered_result(&mut self) {
        let Some(&(first, _)) = self.entries.first() else { return };
        // are all the matching beatmaps of one set?
        if self.entries.iter().any(|&(s, _)| s != first) {
            return;
        }
        let beatmaps: Vec<(u32, u16, u32)> = self.grouped_beatmaps().collect();
        // do not request recommended selection if the user already had selected a difficulty within the single filtered beatmap set
        if let Some(Model::Beatmap(s, d, g)) = self.selection.model
            && beatmaps.contains(&(s, d, g))
        {
            // the selection might not have an item, if it was fully filtered away previously: request to reselect it
            if self.selection.item.is_none() {
                self.events.push(Event::RequestSelection(s, d, g));
            }
            return;
        }
        // lazer: SongSelect.requestRecommendedSelection: the recommender has no online statistics offline, so `First()`
        if let Some(&(s, d, g)) = beatmaps.first() {
            self.events.push(Event::RequestSelection(s, d, g));
        }
    }

    // ------------------------------------------------------------------ selection

    /// The item of a model (`grouping.ItemMap`), `None` when it has none (the beatmaps of a set that is not expanded are not made).
    pub fn item_of(&self, m: Model) -> Option<usize> {
        self.items.iter().position(|i| i.model == m)
    }

    /// `CurrentSelection` as a beatmap (`CurrentGroupedBeatmap`)
    pub fn current_beatmap(&self) -> Option<(u32, u16)> {
        match self.selection.model {
            Some(Model::Beatmap(s, d, _)) => Some((s, d)),
            _ => None,
        }
    }

    /// The group of `CurrentGroupedBeatmap`
    pub fn current_group(&self) -> Option<u32> {
        match self.selection.model {
            Some(Model::Beatmap(_, _, g)) => Some(g),
            _ => None,
        }
    }

    pub fn current_selection_item(&self) -> Option<usize> {
        self.selection.item
    }

    pub fn keyboard_selection_item(&self) -> Option<usize> {
        self.keyboard.item
    }

    /// `CurrentBeatmap = value`: the carousel finds the group of the beatmap (the first one it is in).
    pub fn set_current_beatmap(&mut self, value: Option<(u32, u16)>) {
        let Some((s, d)) = value else {
            self.set_current_selection(None);
            return;
        };
        if self.current_beatmap() == Some((s, d)) {
            return;
        }
        // it is not universally guaranteed that the carousel items are made at this time: default to a null group
        let key = self.first_instance(s, d).unwrap_or(NO_GROUP);
        self.set_current_selection(Some(Model::Beatmap(s, d, key)));
    }

    /// lazer: Carousel.CurrentSelection set
    fn set_current_selection(&mut self, value: Option<Model>) {
        if self.selection.model != value {
            self.handle_item_selected(value);
            self.selection = Selection { model: value, item: None, y: None };
            self.keyboard = self.selection;
            self.selection_valid = false;
        }
        // Check keyboard selection equality separately.
        if self.keyboard.model != value {
            self.keyboard = self.selection;
            self.selection_valid = false;
        }
    }

    /// lazer: BeatmapCarousel.HandleItemSelected
    fn handle_item_selected(&mut self, model: Option<Model>) {
        match model {
            Some(Model::Set(..)) | Some(Model::Group(_)) => panic!("Groups should never become selected"),
            Some(Model::Beatmap(s, _, g)) => {
                self.set_expanded_group((g != NO_GROUP).then_some(g));
                self.set_expanded_set(s, g);
            }
            None => {}
        }
    }

    /// lazer: BeatmapCarousel.setExpandedGroup
    fn set_expanded_group(&mut self, group: Option<u32>) {
        if self.expanded_group != group {
            self.expanded_group = group;
            self.rebuild_items();
            self.selection_valid = false;
        }
    }

    /// lazer: BeatmapCarousel.setExpandedSet. It is stored even when the sets are not grouped together.
    fn set_expanded_set(&mut self, set: u32, group: u32) {
        if self.expanded_set != Some((set, group)) {
            self.expanded_set = Some((set, group));
            if self.together {
                self.rebuild_items();
                self.selection_valid = false;
            }
        }
    }

    // ------------------------------------------------------------------ activation and traversal

    fn set_keyboard_selection(&mut self, model: Option<Model>) {
        self.keyboard = Selection { model, item: None, y: None };
        self.selection_valid = false;
    }

    /// lazer: Carousel.Activate. Returns the item (for the panel's `Activated()` flash).
    pub fn activate(&mut self, item: usize) {
        let model = self.items[item].model;
        self.set_keyboard_selection(Some(model));
        self.handle_item_activated(model);
        self.selection_valid = false;
    }

    /// lazer: BeatmapCarousel.HandleItemActivated
    fn handle_item_activated(&mut self, model: Model) {
        match model {
            Model::Group(g) => {
                // Special case: collapsing an open group.
                if self.expanded_group == Some(g) {
                    self.set_expanded_group(None);
                } else {
                    self.set_expanded_group(Some(g));
                    // If the active selection is within this group, it should get keyboard focus immediately.
                    if let Some(sel @ Model::Beatmap(s, d, _)) = self.selection.model
                        && self.item_of(sel).is_some()
                    {
                        let Model::Beatmap(_, _, sg) = sel else { unreachable!() };
                        self.events.push(Event::RequestSelection(s, d, sg));
                    }
                }
            }
            Model::Set(s, g) => self.select_recommended_difficulty_for_set(s, g),
            Model::Beatmap(s, d, g) => {
                if self.selection.model == Some(model) {
                    self.events.push(Event::RequestPresent(s, d));
                } else {
                    self.events.push(Event::RequestSelection(s, d, g));
                }
            }
        }
        // lazer: osu.Game/Screens/Select/BeatmapCarousel.cs BeatmapCarousel.playActivationSound
        // All supported variants return after playing. The separate activation timestamp retains its default of 0.
        if self.time >= SAMPLE_DEBOUNCE_TIME {
            self.events.push(Event::Sound(match model {
                Model::Group(_) => Sound::ToggleGroup,
                Model::Set(..) => Sound::ChangeSet,
                Model::Beatmap(..) => Sound::ChangeDifficulty,
            }));
        }
    }

    fn select_recommended_difficulty_for_set(&mut self, set: u32, group: u32) {
        // shortcut: the first matching difficulty stands for lazer's recommended difficulty
        let first = self.matched_diffs(set, group).next();
        if let Some(d) = first {
            self.events.push(Event::RequestSelection(set, d, group));
        }
    }

    /// `CheckValidForGroupSelection`
    fn check_valid_for_group_selection(&self, it: &Item) -> bool {
        matches!(it.model, Model::Group(_))
    }

    /// `CheckValidForSetSelection`
    fn check_valid_for_set_selection(&self, it: &Item) -> bool {
        match it.model {
            Model::Set(..) => true,
            Model::Beatmap(..) => !self.together,
            Model::Group(_) => false,
        }
    }

    fn should_activate_on_keyboard_selection(&self, it: &Item) -> bool {
        self.together && matches!(it.model, Model::Beatmap(..))
    }

    // lazer: osu.Game/Graphics/Carousel/Carousel.cs Carousel.playTraversalSound
    fn play_traversal_sound(&mut self) {
        if self.time - self.audio_last_playback >= SAMPLE_DEBOUNCE_TIME {
            self.events.push(Event::Sound(Sound::Traversal));
            self.audio_last_playback = self.time;
        }
    }

    /// The key handling of `Carousel.OnPressed` / `OnKeyDown` and the scroll container's keys (the traversal itself is "scheduled", so it runs
    /// here when the action arrives; callers that batch inputs per frame call this once per action).
    pub fn on_action(&mut self, action: Action) -> bool {
        match action {
            Action::Select => self.activate_selection(),
            Action::SelectPrevious => {
                self.traverse(Traversal::Keyboard, -1);
                true
            }
            Action::SelectNext => {
                self.traverse(Traversal::Keyboard, 1);
                true
            }
            Action::ActivatePreviousSet => {
                self.traverse(Traversal::Set, -1);
                true
            }
            Action::ActivateNextSet => {
                self.traverse(Traversal::Set, 1);
                true
            }
            Action::ExpandPreviousGroup => {
                self.traverse(Traversal::Group, -1);
                true
            }
            Action::ExpandNextGroup => {
                self.traverse(Traversal::Group, 1);
                true
            }
            Action::ToggleCurrentGroup => {
                self.toggle_current_group();
                true
            }
            // lazer: SongSelect.OnPressed (Increase/DecreaseModSpeed) -> ModSpeedHotkeyHandler.ChangeSpeed: the
            // host owns the selected mods, so it intercepts these before the model (see `song_select::host`).
            Action::IncreaseModSpeed | Action::DecreaseModSpeed => false,
            Action::PageUp => {
                self.traverse(Traversal::Page, -1);
                true
            }
            Action::PageDown => {
                self.traverse(Traversal::Page, 1);
                true
            }
            Action::ListStart => {
                self.traverse(Traversal::Edge, -1);
                true
            }
            Action::ListEnd => {
                self.traverse(Traversal::Edge, 1);
                true
            }
        }
    }

    /// lazer: Carousel.OnPressed `GlobalAction.ToggleCurrentGroup`
    fn toggle_current_group(&mut self) {
        if self.items.is_empty() {
            return;
        }
        if !self.selection_valid {
            self.refresh_after_selection();
            self.selection_valid = true;
        }
        let Some(k) = self.keyboard.item else { return };
        if self.check_valid_for_group_selection(&self.items[k]) {
            // If keyboard selection is a group, toggle group and then change keyboard selection to actual selection.
            self.activate(k);
        } else {
            // If current keyboard selection is not a group, toggle the closest group and move keyboard selection to that group.
            for i in (0..=k).rev() {
                if self.check_valid_for_group_selection(&self.items[i]) {
                    self.activate(i);
                    return;
                }
            }
        }
    }

    fn activate_selection(&mut self) -> bool {
        if let Some(i) = self.keyboard.item {
            self.activate(i);
            return true;
        }
        false
    }

    /// Selection indices are only valid after `refreshAfterSelection`; lazer's scheduled traversal runs in `Update` (after it).
    fn traverse(&mut self, t: Traversal, direction: i32) {
        if !self.selection_valid {
            self.refresh_after_selection();
            self.selection_valid = true;
        }
        match t {
            Traversal::Keyboard => self.traverse_keyboard_selection(direction),
            Traversal::Set => self.traverse_set_selection(direction),
            Traversal::Group => self.traverse_selection(direction, |c, it| c.check_valid_for_group_selection(it)),
            Traversal::Page => self.traverse_keyboard_page(direction),
            Traversal::Edge => self.traverse_keyboard_edge(direction),
        }
    }

    fn traverse_keyboard_selection(&mut self, direction: i32) {
        let n = self.items.len();
        if n == 0 {
            return;
        }
        let original = match self.keyboard.item {
            Some(i) => i,
            None if direction > 0 => n - 1,
            None => 0,
        };
        let mut new = original;
        loop {
            new = ((new as i64 + direction as i64 + n as i64) % n as i64) as usize;
            let it = &self.items[new];
            if it.visible {
                let model = it.model;
                if self.selection.model != Some(model) && self.should_activate_on_keyboard_selection(&self.items[new]) {
                    self.activate(new);
                } else {
                    self.play_traversal_sound();
                    self.set_keyboard_selection(Some(model));
                }
                return;
            }
            if new == original {
                break;
            }
        }
    }

    fn traverse_keyboard_page(&mut self, direction: i32) {
        let n = self.items.len();
        if n == 0 {
            return;
        }
        let start = self.keyboard.item.unwrap_or(if direction > 0 { n - 1 } else { 0 });
        // Reduced by 50% to account for the search bar covering the top items.
        let page = (self.panel_count / 2).max(1);
        let mut visible_count = 0;
        let mut i = start as i64;
        while i >= 0 && (i as usize) < n {
            i += direction as i64;
            if i < 0 || i as usize >= n {
                break;
            }
            let it = &self.items[i as usize];
            if !it.visible {
                continue;
            }
            visible_count += 1;
            if visible_count >= page {
                let m = it.model;
                self.set_keyboard_selection(Some(m));
                self.scroll_to_selection(false);
                self.play_traversal_sound();
                return;
            }
        }
        // not enough items left for a page: go to the last or first item
        let fallback = if direction > 0 { self.items.iter().rev().find(|x| x.visible) } else { self.items.iter().find(|x| x.visible) };
        if let Some(f) = fallback {
            let m = f.model;
            if self.keyboard.model != Some(m) {
                self.set_keyboard_selection(Some(m));
                self.scroll_to_selection(false);
                self.play_traversal_sound();
            }
        }
    }

    fn traverse_keyboard_edge(&mut self, direction: i32) {
        let item = if direction > 0 { self.items.iter().rev().find(|x| x.visible) } else { self.items.iter().find(|x| x.visible) };
        if let Some(it) = item {
            let m = it.model;
            if self.keyboard.model != Some(m) {
                self.set_keyboard_selection(Some(m));
                self.scroll_to_selection(false);
                self.play_traversal_sound();
            }
        }
    }

    fn traverse_set_selection(&mut self, direction: i32) {
        // If the user has a different keyboard selection and requests set selection, first transfer the keyboard selection to actual selection.
        if let Some(k) = self.keyboard.item
            && self.selection.item != Some(k)
        {
            self.activate(k);
            return;
        }
        self.traverse_selection(direction, |c, it| c.check_valid_for_set_selection(it));
    }

    /// lazer: Carousel.traverseSelection
    fn traverse_selection(&mut self, direction: i32, predicate: impl Fn(&Carousel, &Item) -> bool) {
        let n = self.items.len();
        if n == 0 {
            return;
        }
        let (original, mut new);
        match self.keyboard.item {
            None => {
                new = if direction > 0 { n - 1 } else { 0 };
                original = new;
            }
            Some(k) => {
                original = k;
                new = k;
                // going backwards from a non-match, return to the header it belongs to
                if direction < 0 {
                    while new > 0 && !predicate(self, &self.items[new]) {
                        new -= 1;
                    }
                }
            }
        }
        loop {
            new = ((new as i64 + direction as i64 + n as i64) % n as i64) as usize;
            if new == original {
                break;
            }
            let it = &self.items[new];
            if !it.expanded && predicate(self, it) {
                self.activate(new);
                return;
            }
        }
    }

    // ------------------------------------------------------------------ layout

    /// lazer: BeatmapCarousel.GetSpacingBetweenPanels
    fn spacing_between(&self, top: usize, bottom: usize) -> f32 {
        let (t, b) = (&self.items[top], &self.items[bottom]);
        // Group panels do not overlap with any other panel but should overlap with themselves.
        if matches!(t.model, Model::Group(_)) != matches!(b.model, Model::Group(_)) {
            return SPACING * 2.0;
        }
        if self.together {
            if matches!(b.model, Model::Set(..)) && b.expanded {
                return SPACING * 2.0;
            }
            if matches!(t.model, Model::Beatmap(..)) && matches!(b.model, Model::Set(..)) {
                return SPACING * 2.0;
            }
            if matches!(t.model, Model::Beatmap(..)) || matches!(b.model, Model::Beatmap(..)) {
                return SPACING;
            }
        } else if self.selection.model.is_some() && (Some(top) == self.selection.item || Some(bottom) == self.selection.item) {
            return SPACING * 2.0;
        }
        -SPACING
    }

    /// lazer: Carousel.updateItemYPosition over every item
    fn update_y_positions(&mut self, mut offset: f32) -> f32 {
        let mut prev: Option<usize> = None;
        for i in 0..self.items.len() {
            let visible = self.items[i].visible;
            let spacing = match prev {
                Some(p) if visible => self.spacing_between(p, i),
                _ => 0.0,
            };
            offset += spacing;
            self.items[i].y = offset as f64;
            if spacing > 0.0 {
                self.items[i].lenience_above = spacing / 2.0;
                if let Some(p) = prev {
                    self.items[p].lenience_below = spacing / 2.0;
                }
            }
            if visible {
                offset += self.items[i].height;
                prev = Some(i);
            }
        }
        offset
    }

    /// lazer: Carousel.refreshAfterSelection
    fn refresh_after_selection(&mut self) {
        let half = self.visible_half_height();
        self.displayed_range = None;
        let prev_keyboard = self.keyboard;
        self.keyboard = Selection { model: self.keyboard.model, item: None, y: None };
        self.selection = Selection { model: self.selection.model, item: None, y: None };

        // FindCarouselItemsForSelection
        self.keyboard.item = self.keyboard.model.and_then(|m| self.item_of(m));
        self.selection.item = self.selection.model.and_then(|m| self.item_of(m));

        let y_end = self.update_y_positions(half);

        if let Some(i) = self.keyboard.item {
            self.keyboard.y = Some(self.items[i].y + self.items[i].height as f64 / 2.0);
        }
        if let Some(i) = self.selection.item {
            self.selection.y = Some(self.items[i].y + self.items[i].height as f64 / 2.0);
        }
        self.scroll.content = y_end + half;
        // keep the view stable around the keyboard selection
        if let (Some(p), Some(c)) = (prev_keyboard.y, self.keyboard.y)
            && c != p
        {
            self.scroll.offset(c - p);
        }
    }

    /// lazer: Carousel.ScrollToSelection
    pub fn scroll_to_selection(&mut self, immediate: bool) {
        if self.pending_scroll == PendingScroll::Immediate {
            return;
        }
        self.pending_scroll = if immediate { PendingScroll::Immediate } else { PendingScroll::Standard };
    }

    /// lazer: BeatmapCarousel.GetScrollTarget
    fn scroll_target(&self) -> Option<f64> {
        if let Some(y) = self.keyboard.y {
            return Some(y);
        }
        // attempt a fallback to other possibly expanded panels (set first, then group)
        let set = self.expanded_set.and_then(|(s, g)| self.item_of(Model::Set(s, g)));
        let item = set.or_else(|| self.expanded_group.and_then(|g| self.item_of(Model::Group(g))));
        item.map(|i| self.items[i].y)
    }

    // ------------------------------------------------------------------ frame

    /// lazer: Carousel.Update + UpdateAfterChildren (selection refresh, scroll). `dt` is the frame time in ms.
    pub fn update(&mut self, dt: f64) {
        self.time += dt;
        if !self.selection_valid {
            self.refresh_after_selection();
            // Always scroll to selection in this case, centering the selection.
            self.scroll_to_selection(false);
            self.selection_valid = true;
        }
        if self.pending_scroll != PendingScroll::None {
            let half = self.visible_half_height() as f64;
            if let Some(t) = self.scroll_target() {
                self.scroll.scroll_to(t - half + self.bleed_top as f64, self.pending_scroll == PendingScroll::Standard, None);
            }
            self.pending_scroll = PendingScroll::None;
        }
        self.scroll.update(dt);
    }

    /// Wheel input over the carousel (`ScrollContainer.OnScroll`)
    pub fn on_scroll(&mut self, delta_y: f64) {
        self.scroll.on_scroll(delta_y);
    }

    /// lazer: Carousel.getDisplayRange: the item index range `[first, last]` that needs drawables, `None` for no items.
    /// Returns a new range only when it changed since the last call (as `displayedRange` does).
    pub fn take_display_range(&mut self) -> Option<Option<(usize, usize)>> {
        let range = self.display_range();
        let key = range.map(|(a, b)| (a as i64, b as i64)).unwrap_or((-1, -1));
        if self.displayed_range == Some(key) {
            return None;
        }
        self.displayed_range = Some(key);
        Some(range)
    }

    pub fn display_range(&self) -> Option<(usize, usize)> {
        if self.items.is_empty() {
            return None;
        }
        let bottom = self.scroll.current + self.draw_height as f64 + self.bleed_bottom as f64;
        let upper = self.scroll.current - self.bleed_top as f64;
        let pre = self.distance_offscreen_to_preload as f64;
        // List.BinarySearch(CarouselItem) with the CarouselYPosition comparer: the index of an equal item, else the complement of the next larger one
        let search = |y: f64| -> i64 {
            let mut lo = 0usize;
            let mut hi = self.items.len();
            while lo < hi {
                let mid = (lo + hi) / 2;
                match self.items[mid].y.partial_cmp(&y).unwrap_or(Ordering::Equal) {
                    Ordering::Less => lo = mid + 1,
                    Ordering::Greater => hi = mid,
                    Ordering::Equal => return mid as i64,
                }
            }
            !(lo as i64)
        };
        let mut first = search(upper - pre);
        if first < 0 {
            first = !first;
        }
        let mut last = search(bottom + pre);
        if last < 0 {
            last = !last;
        }
        let first = (first - 1).max(0) as usize;
        let last = (last - 1).max(0) as usize;
        Some((first, last))
    }

    /// The visible item indices in `[a, b]`, in order: exactly `(a..=b).filter(|&i| items[i].visible)`,
    /// found by binary search over `visible_indices` instead of scanning every item in the range. In
    /// grouped mode a display range spans the invisible set items of collapsed groups (they share one
    /// Y, so the range can cover most of the library), and the view asked this on every range change
    /// while scrolling.
    pub fn visible_in_range(&self, a: usize, b: usize) -> &[u32] {
        if a > b {
            return &[];
        }
        let lo = self.visible_indices.partition_point(|&i| (i as usize) < a);
        let hi = self.visible_indices.partition_point(|&i| (i as usize) <= b);
        &self.visible_indices[lo..hi]
    }

    // ------------------------------------------------------------------ random

    /// The range of `entries` random works on: the expanded group when there is one (users expect random to only operate on it), else all.
    fn random_range(&self) -> impl Iterator<Item = (u32, u16, u32)> + '_ {
        let only = self.expanded_group.filter(|g| self.passes.iter().any(|p| p.key == *g));
        self.grouped_beatmaps().filter(move |&(_, _, g)| only.is_none_or(|o| o == g))
    }

    /// lazer: BeatmapCarousel.playSpinSample: the spin sample pitched by how far the selection travels, then `select-random`.
    // shortcut: the distance uses the item y before the selection change is applied (lazer reads it after, once the expansion moved the
    // items), upgrade when a test shows the pitch differs audibly.
    fn play_spin(&mut self, from: Option<f64>, to: Model) {
        let distance = match (from, self.item_of(to)) {
            (Some(a), Some(i)) => ((a - self.items[i].y).abs() / f64::from(SET_HEIGHT)).ceil(),
            _ => 0.0,
        };
        self.events.push(Event::Sound(Sound::RandomSpin(1.0 + (distance / 200.0).clamp(0.0, 1.0))));
        self.events.push(Event::Sound(Sound::RandomSelect));
    }

    /// lazer: BeatmapCarousel.NextRandom `ScheduleAfterChildren`: `if (selectionBefore != null && CurrentSelectionItem != null) playSpinSample(..)`;
    /// with nothing selected before, the spin and select samples stay silent.
    fn play_spin_after_next(&mut self, from: Option<f64>, to: Model) {
        if from.is_some() {
            self.play_spin(from, to);
        }
    }

    fn selection_y(&self) -> Option<f64> {
        self.selection.item.and_then(|i| self.items.get(i)).map(|item| item.y)
    }

    fn random_index(&mut self, len: usize) -> usize {
        self.rng.next_int(len.try_into().expect("carousel larger than a .NET list")) as usize
    }

    /// lazer: BeatmapCarousel.NextRandom (RandomSelectAlgorithm.RandomPermutation, the default)
    pub fn next_random(&mut self) -> bool {
        if self.entries.is_empty() {
            return false;
        }
        // lazer: BeatmapCarousel.NextRandom records CurrentSelectionItem, which can be
        // missing while filtered out or before the new selection's first layout.
        let before = match self.selection.item.and(self.selection.model) {
            Some(Model::Beatmap(s, d, g)) => Some((s, d, g)),
            _ => None,
        };
        if let Some((s, d, g)) = before {
            self.history.push((s, d, g));
            self.visited.insert((s, d));
        }
        let success = if self.together { self.next_random_set() } else { self.next_random_beatmap() };
        if !success && before.is_some() {
            self.history.pop();
        }
        success
    }

    fn next_random_beatmap(&mut self) -> bool {
        let visible: Vec<(u32, u16, u32)> = self.random_range().collect();
        if self.true_random {
            // lazer: RandomSelectAlgorithm.Random: `visibleBeatmaps.ElementAt(RNG.Next(visibleBeatmaps.Count))`
            if visible.is_empty() {
                return false;
            }
            let pick = visible[self.random_index(visible.len())];
            let from = self.selection_y();
            self.play_spin_after_next(from, Model::Set(pick.0, pick.2));
            self.events.push(Event::RequestSelection(pick.0, pick.1, pick.2));
            return true;
        }
        let mut not_visited: Vec<(u32, u16, u32)> = visible.iter().copied().filter(|b| !self.visited.contains(&(b.0, b.1))).collect();
        if not_visited.is_empty() {
            for b in &visible {
                self.visited.remove(&(b.0, b.1));
            }
            not_visited = visible.clone();
            if let Some(Model::Beatmap(s, d, g)) = self.selection.model {
                not_visited.retain(|b| *b != (s, d, g));
            }
        }
        if not_visited.is_empty() {
            return false;
        }
        let pick = not_visited[self.random_index(not_visited.len())];
        let from = self.selection_y();
        self.play_spin_after_next(from, Model::Set(pick.0, pick.2));
        self.events.push(Event::RequestSelection(pick.0, pick.1, pick.2));
        true
    }

    fn next_random_set(&mut self) -> bool {
        let mut sets: Vec<(u32, u32)> = Vec::new();
        for (s, _, g) in self.random_range() {
            if sets.last() != Some(&(s, g)) {
                sets.push((s, g));
            }
        }
        if self.true_random {
            // lazer: RandomSelectAlgorithm.Random
            if sets.is_empty() {
                return false;
            }
            let (s, g) = sets[self.random_index(sets.len())];
            let from = self.selection_y();
            self.play_spin_after_next(from, Model::Set(s, g));
            self.select_recommended_difficulty_for_set(s, g);
            return true;
        }
        let visited_sets: std::collections::HashSet<u32> = self.visited.iter().map(|b| b.0).collect();
        let mut not_visited: Vec<(u32, u32)> = sets.iter().copied().filter(|(s, _)| !visited_sets.contains(s)).collect();
        if not_visited.is_empty() {
            let all: std::collections::HashSet<u32> = sets.iter().map(|x| x.0).collect();
            self.visited.retain(|b| !all.contains(&b.0));
            not_visited = sets.clone();
            if let Some((cs, _)) = self.current_beatmap() {
                not_visited.retain(|(s, _)| *s != cs);
            }
        }
        if not_visited.is_empty() {
            return false;
        }
        let (s, g) = not_visited[self.random_index(not_visited.len())];
        let from = self.selection_y();
        self.play_spin_after_next(from, Model::Set(s, g));
        self.select_recommended_difficulty_for_set(s, g);
        true
    }

    /// lazer: BeatmapCarousel.PreviousRandom
    pub fn previous_random(&mut self) -> bool {
        if self.entries.is_empty() {
            return false;
        }
        if let Some((s, d, g)) = self.history.pop() {
            // going back may be in another grouping mode: the beatmap first, the same group when it still has it
            let key = if self.contains_beatmap(s, d, g) { Some(g) } else { self.first_instance(s, d) };
            let Some(key) = key else { return false };
            // lazer: BeatmapCarousel.PreviousRandom only unvisits the current map in RandomPermutation.
            // True random keeps its visits in case the player switches back to Never repeat.
            if !self.true_random && let Some(cur) = self.current_beatmap() {
                self.visited.remove(&cur);
            }
            // PreviousRandom reads the distance immediately; with no current item it is 0, and it plays only when a beatmap is selected
            let from = self.selection_y();
            if matches!(self.selection.model, Some(Model::Beatmap(..))) {
                self.play_spin(from, Model::Set(s, key));
            }
            self.events.push(Event::RequestSelection(s, d, key));
            return true;
        }
        false
    }

    /// The `RequestSelection` of the screen: `carousel.CurrentGroupedBeatmap = groupedBeatmap`.
    pub fn apply_request_selection(&mut self, set: u32, diff: u16, group: u32) {
        self.set_current_selection(Some(Model::Beatmap(set, diff, group)));
    }

    /// Drains the events the carousel raised since the last call.
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    /// Index in `items` of the `n`-th visible item (used by the tests and the screen's reselection)
    pub fn visible_items(&self) -> impl Iterator<Item = (usize, &Item)> {
        self.items.iter().enumerate().filter(|(_, i)| i.visible)
    }

    pub fn flat_base(&self, set: usize) -> usize {
        self.flat_base[set] as usize
    }
}

#[cfg(test)]
mod tests {
    use super::super::criteria::OptionalRange;
    use super::super::data::DifficultyInfo;
    use super::super::synthetic::synthetic_library;
    use super::*;

    #[test]
    fn carousel_activation_uses_the_startup_gate_and_traversal_debounces() {
        let mut carousel = Carousel::new(Vec::new());
        for (time, expected) in [(19.0, false), (20.0, true), (21.0, true)] {
            carousel.time = time;
            carousel.handle_item_activated(Model::Beatmap(0, 0, 0));
            assert_eq!(carousel.take_events().contains(&Event::Sound(Sound::ChangeDifficulty)), expected);
        }
        for (time, expected) in [(21.0, true), (40.0, false), (41.0, true)] {
            carousel.time = time;
            carousel.play_traversal_sound();
            assert_eq!(carousel.take_events().contains(&Event::Sound(Sound::Traversal)), expected);
        }
    }

    // ---- star rating updates: kept orders must match a full resort exactly ----

    fn diff(name: &str, stars: f64, bpm: f64, length_ms: f64, last_played_ms: Option<i64>) -> DifficultyInfo {
        DifficultyInfo { name: name.into(), star_rating: Some(stars), bpm, length_ms, last_played_ms, ..DifficultyInfo::default() }
    }

    fn make_set(id: u64, title: &str, artist: &str, creator: &str, source: &str, date_added_ms: i64, difficulties: Vec<DifficultyInfo>) -> SetInfo {
        let mut s = SetInfo::new(id, title, artist, creator);
        s.song_source = source.into();
        s.date_added_ms = Some(date_added_ms);
        s.difficulties = difficulties.into();
        s
    }

    /// Tie-rich library: `alpha`/`Alpha` fold equal (lowercase first), three `beta` sets tie on title (then `DateAdded`, then id),
    /// equal stars inside set 2, a hidden and a non-osu! difficulty (both stay in `diff_order`, never match).
    fn star_test_library() -> Vec<SetInfo> {
        let mut hidden = diff("Hidden", 9.9, 999.0, 999_000.0, Some(9999));
        hidden.rare = Some(Box::new(osu_core::Rare { hidden: true, ..Default::default() }));
        let mut taiko = diff("Taiko", 0.5, 0.0, 0.0, None);
        taiko.rare = Some(Box::new(osu_core::Rare { ruleset: 1, ..Default::default() }));
        vec![
            make_set(100, "beta", "Zed", "bob", "SrcB", 300, vec![diff("Hard", 4.0, 180.0, 200_000.0, Some(5000)), diff("Easy", 1.5, 120.0, 100_000.0, None), diff("Insane", 5.5, 180.0, 210_000.0, Some(9000))]),
            make_set(20, "Alpha", "Yan", "amy", "SrcA", 200, vec![diff("Normal", 2.0, 170.0, 150_000.0, Some(8000)), hidden]),
            make_set(30, "alpha", "Xi", "cat", "SrcA", 400, vec![diff("Solo", 3.0, 170.0, 150_000.0, None), diff("Duo", 3.0, 170.0, 150_000.0, None)]),
            make_set(40, "Gamma", "Wu", "bob", "", 100, vec![diff("Hard", 4.2, 90.0, 120_000.0, Some(1000)), taiko]),
            make_set(50, "beta", "Zed", "bob", "SrcB", 500, vec![diff("Only", 1.0, 180.0, 80_000.0, None)]),
            make_set(200, "beta", "Zed", "amy", "SrcB", 300, vec![diff("Only", 6.0, 60.0, 300_000.0, Some(7000))]),
        ]
    }

    /// Five real changes, one no-op and two out of range; the second batch restores set 0 and ties set 2.
    fn star_batches() -> [Vec<(u32, u16, f64)>; 2] {
        [
            vec![(0, 0, 6.5), (0, 2, 0.5), (2, 1, 2.5), (4, 0, 7.25), (5, 0, 0.25), (2, 0, 3.0), (99, 0, 1.0), (0, 99, 1.0)],
            vec![(0, 0, 4.0), (0, 2, 5.5), (2, 0, 3.25), (2, 1, 3.25), (4, 0, 1.0), (5, 0, 6.0)],
        ]
    }

    #[derive(Debug, PartialEq)]
    struct Snapshot {
        set_order: Vec<u32>,
        diff_order: Vec<u16>,
        flat_order: Vec<(u32, u16)>,
        entries: Vec<(u32, u16)>,
        passes: Vec<(u32, usize, usize, u32)>,
        matched: Vec<u64>,
        matched_beatmaps: usize,
        items: Vec<(Model, bool, bool, u32)>,
        group_defs: Vec<(i32, String)>,
    }

    fn snapshot(c: &Carousel) -> Snapshot {
        Snapshot {
            set_order: c.set_order.clone(),
            diff_order: c.diff_order.clone(),
            flat_order: c.flat_order.clone(),
            entries: c.entries.clone(),
            passes: c.passes.iter().map(|p| (p.key, p.start, p.end, p.nested)).collect(),
            matched: c.matched.clone(),
            matched_beatmaps: c.matched_beatmaps,
            items: c.items.iter().map(|i| (i.model, i.visible, i.expanded, i.nested)).collect(),
            group_defs: c.group_defs.iter().map(|d| (d.order, d.title.clone())).collect(),
        }
    }

    fn test_carousel(sets: Vec<SetInfo>) -> Carousel {
        let mut c = Carousel::new(sets);
        c.set_geometry(800.0, 190.0, 60.0);
        c.now_ms = Some(1_700_000_000_000);
        c
    }

    fn criteria(sort: SortMode, group: GroupMode) -> FilterCriteria {
        let mut cr = FilterCriteria::new();
        cr.sort = sort;
        cr.group = group;
        cr
    }

    /// The optimized carousel (kept orders, per-set rebuilds) against the old behaviour (every batch invalidates everything):
    /// orders, entries, groups, matches and items must be identical after each batch, for every sorting mode and the flat modes.
    #[test]
    fn star_batches_match_a_full_resort_for_every_sort_and_group() {
        let library = star_test_library();
        let batches = star_batches();
        let mut combos: Vec<(SortMode, GroupMode)> = SortMode::ALL
            .iter()
            .flat_map(|&sort| [GroupMode::None, GroupMode::Difficulty, GroupMode::RankAchieved].map(move |group| (sort, group)))
            .collect();
        combos.push((SortMode::LastPlayed, GroupMode::LastPlayed));
        combos.push((SortMode::Title, GroupMode::Bpm));
        combos.push((SortMode::Bpm, GroupMode::Title));
        combos.push((SortMode::Title, GroupMode::DateAdded));
        for (sort, group) in combos {
            let mut opt = test_carousel(library.clone());
            let mut refr = test_carousel(library.clone());
            opt.filter(criteria(sort, group));
            refr.filter(criteria(sort, group));
            assert_eq!(snapshot(&opt), snapshot(&refr), "initial {sort:?}/{group:?}");
            for (batch, updates) in batches.iter().enumerate() {
                assert_eq!(opt.apply_star_ratings(updates), refr.apply_star_ratings(updates), "changed count {sort:?}/{group:?} batch {batch}");
                refr.sorted_for = None;
                refr.group_keys_for = None;
                opt.filter(criteria(sort, group));
                refr.filter(criteria(sort, group));
                assert_eq!(snapshot(&opt), snapshot(&refr), "{sort:?}/{group:?} after batch {batch}");
            }
            // a further filter with no new stars must not re-apply the dirty sets
            opt.filter(criteria(sort, group));
            refr.filter(criteria(sort, group));
            assert_eq!(snapshot(&opt), snapshot(&refr), "{sort:?}/{group:?} after a clean refilter");
        }
    }

    #[test]
    fn switching_set_sort_after_star_updates_matches_a_full_rebuild() {
        let sets = synthetic_library(100, 5);
        let mut carousel = test_carousel(sets.clone());
        carousel.filter(criteria(SortMode::Title, GroupMode::None));
        for (i, sort) in [SortMode::Length, SortMode::Bpm, SortMode::LastPlayed, SortMode::Artist].into_iter().enumerate() {
            let updates = [(3, 2, if i % 2 == 0 { 11.0 } else { 0.0 })];
            carousel.apply_star_ratings(&updates);
            carousel.filter(criteria(sort, GroupMode::None));
            let mut fresh = test_carousel(sets.clone());
            fresh.apply_star_ratings(&updates);
            fresh.filter(criteria(sort, GroupMode::None));
            assert_eq!(snapshot(&carousel), snapshot(&fresh), "{sort:?}");
        }
    }

    /// Hand-computed set orders (primary key, then Title, then `DateAdded` descending, then id descending) survive a star batch
    /// under every star-independent sorting mode, grouped together; the changed sets alone reorder within themselves.
    #[test]
    fn star_independent_set_orders_and_their_tie_fallbacks_survive_a_batch() {
        let expected: [(SortMode, [u32; 6]); 8] = [
            (SortMode::Title, [2, 1, 4, 5, 0, 3]),
            (SortMode::Artist, [3, 2, 1, 4, 5, 0]),
            (SortMode::Author, [1, 5, 4, 0, 3, 2]),
            (SortMode::Source, [3, 2, 1, 4, 5, 0]),
            (SortMode::DateAdded, [4, 2, 5, 0, 1, 3]),
            (SortMode::DateRanked, [2, 1, 4, 5, 0, 3]),
            (SortMode::Bpm, [5, 3, 2, 1, 4, 0]),
            (SortMode::LastPlayed, [0, 1, 5, 3, 2, 4]),
        ];
        let batches = star_batches();
        for (sort, order) in expected {
            let mut c = test_carousel(star_test_library());
            c.filter(criteria(sort, GroupMode::None));
            assert!(c.beatmaps_grouped_together(), "{sort:?}");
            assert_eq!(c.set_order, order, "{sort:?} initial");
            let items_before: Vec<Model> = c.items.iter().map(|i| i.model).collect();
            assert_eq!(c.apply_star_ratings(&batches[0]), 5, "{sort:?}");
            let items_after: Vec<Model> = c.items.iter().map(|i| i.model).collect();
            assert_eq!(items_after, items_before, "{sort:?} stays stale until the next filter");
            c.filter(criteria(sort, GroupMode::None));
            assert_eq!(c.set_order, order, "{sort:?} after the batch");
        }
        // within set 0 the new stars alone decide: Insane (0.5), Easy (1.5), Hard (6.5)
        let mut c = test_carousel(star_test_library());
        c.filter(criteria(SortMode::Title, GroupMode::None));
        let base = c.flat_base(0);
        assert_eq!(&c.diff_order[base..base + 3], &[1u16, 0, 2][..]);
        c.apply_star_ratings(&batches[0]);
        c.filter(criteria(SortMode::Title, GroupMode::None));
        assert_eq!(&c.diff_order[base..base + 3], &[2u16, 1, 0][..]);
        let base2 = c.flat_base(2);
        assert_eq!(&c.diff_order[base2..base2 + 2], &[1u16, 0][..], "set 2's tie broken by the new stars");
    }

    /// Equal stars keep the original difficulty index order, also after the stars moved away and back (a resort of the previous
    /// order would keep the moved order instead), and also when two batches land without a filter between them.
    #[test]
    fn equal_stars_keep_the_original_index_order_after_a_round_trip() {
        let library = || {
            vec![
                make_set(1, "aaa", "A", "m", "", 0, vec![diff("A", 1.0, 0.0, 0.0, None), diff("B", 2.0, 0.0, 0.0, None), diff("C", 3.0, 0.0, 0.0, None)]),
                make_set(2, "bbb", "B", "m", "", 0, vec![diff("Only", 1.0, 0.0, 0.0, None)]),
            ]
        };
        let mut c = test_carousel(library());
        c.filter(criteria(SortMode::Title, GroupMode::None));
        assert_eq!(&c.diff_order[..3], &[0u16, 1, 2][..]);
        c.apply_star_ratings(&[(0, 0, 3.0)]);
        c.filter(criteria(SortMode::Title, GroupMode::None));
        assert_eq!(&c.diff_order[..3], &[1u16, 0, 2][..], "B (2.0), then the tied A and C in index order");
        c.apply_star_ratings(&[(0, 1, 3.0)]);
        c.filter(criteria(SortMode::Title, GroupMode::None));
        assert_eq!(&c.diff_order[..3], &[0u16, 1, 2][..], "all tied: original index order, not the moved order");

        let mut c = test_carousel(library());
        c.filter(criteria(SortMode::Title, GroupMode::None));
        c.apply_star_ratings(&[(0, 0, 3.0)]);
        c.apply_star_ratings(&[(0, 1, 3.0)]);
        c.filter(criteria(SortMode::Title, GroupMode::None));
        assert_eq!(&c.diff_order[..3], &[0u16, 1, 2][..], "two batches before one filter");
    }

    /// The `Difficulty` sort does order sets by stars, so a batch must reorder the flat list globally, tie fallbacks included.
    #[test]
    fn difficulty_sort_resorts_globally_on_star_changes() {
        let sets = vec![
            make_set(1, "zeta", "A", "m", "", 0, vec![diff("a-low", 2.0, 0.0, 0.0, None), diff("a-high", 5.0, 0.0, 0.0, None)]),
            make_set(2, "alpha", "B", "m", "", 0, vec![diff("b-low", 2.0, 0.0, 0.0, None), diff("b-mid", 3.0, 0.0, 0.0, None)]),
            make_set(3, "mid", "C", "m", "", 0, vec![diff("c-mid", 2.0, 0.0, 0.0, None)]),
        ];
        let mut c = test_carousel(sets);
        c.filter(criteria(SortMode::Difficulty, GroupMode::None));
        assert!(!c.beatmaps_grouped_together());
        // the three 2.0 difficulties fall back to Title: alpha, mid, zeta
        assert_eq!(c.entries, [(1, 0), (2, 0), (0, 0), (1, 1), (0, 1)]);
        assert_eq!(c.apply_star_ratings(&[(0, 0, 4.5)]), 1);
        c.filter(criteria(SortMode::Difficulty, GroupMode::None));
        assert_eq!(c.entries, [(1, 0), (2, 0), (1, 1), (0, 0), (0, 1)]);
        assert_eq!(c.apply_star_ratings(&[(0, 0, 2.0)]), 1);
        c.filter(criteria(SortMode::Difficulty, GroupMode::None));
        assert_eq!(c.entries, [(1, 0), (2, 0), (0, 0), (1, 1), (0, 1)], "back to the Title fallback");
    }

    #[test]
    fn group_cache_separates_source_titles_from_star_headers() {
        let mut c = test_carousel(vec![
            make_set(1, "a", "A", "m", "2 stars", 0, vec![diff("a", 1.5, 100.0, 0.0, None)]),
            make_set(2, "b", "B", "m", "Other", 0, vec![diff("b", 2.5, 100.0, 0.0, None)]),
        ]);
        c.filter(criteria(SortMode::Title, GroupMode::Source));
        let old_key = c.group_of(0, 0).unwrap();
        c.filter(criteria(SortMode::Title, GroupMode::Difficulty));
        assert_eq!(group_headers(&c), [("1 star".into(), 1), ("2 stars".into(), 1)]);
        let new_key = c.group_of(1, 0).unwrap();
        assert_ne!(old_key, new_key);
        assert_eq!(c.group_def(new_key).title, "2 stars");
        assert_eq!(c.group_defs.len(), 2);
    }

    #[test]
    fn group_cache_expires_at_the_exact_day_boundary() {
        let added = 1_700_000_010_000;
        let mut c = test_carousel(vec![make_set(1, "a", "A", "m", "", added, vec![diff("a", 1.5, 100.0, 0.0, None)])]);
        c.now_ms = Some(added + 86_400_000 - 1);
        c.filter(criteria(SortMode::Title, GroupMode::DateAdded));
        assert_eq!(group_headers(&c), [("Today".into(), 1)]);
        c.now_ms = Some(added + 86_400_000);
        c.filter(criteria(SortMode::Title, GroupMode::DateAdded));
        assert_eq!(group_headers(&c), [("Yesterday".into(), 1)]);
    }

    /// Date-group keys are reused while the pass time stays in the bucket interval they were built for, and
    /// rebuilt at the boundary (and when the clock goes back before the build instant).
    #[test]
    fn date_added_groups_reuse_keys_until_the_next_bucket_boundary() {
        let added = 1_700_000_010_000;
        let day = 86_400_000;
        let mut c = test_carousel(vec![
            make_set(1, "a", "A", "m", "", added, vec![diff("a", 1.5, 100.0, 0.0, None)]),
            make_set(2, "b", "B", "m", "", added, vec![diff("b", 2.5, 100.0, 0.0, None)]),
        ]);
        c.now_ms = Some(added + 1_000);
        c.filter(criteria(SortMode::Title, GroupMode::DateAdded));
        assert_eq!(group_headers(&c), [("Today".into(), 2)]);
        assert_eq!(c.group_keys_for, Some((GroupMode::DateAdded, added + 1_000, added + day)));
        // later in the same bucket: the keys are reused, not rebuilt at the new time
        c.now_ms = Some(added + day - 1);
        c.filter(criteria(SortMode::Title, GroupMode::DateAdded));
        assert_eq!(group_headers(&c), [("Today".into(), 2)]);
        assert_eq!(c.group_keys_for, Some((GroupMode::DateAdded, added + 1_000, added + day)));
        // at the boundary the title changes and the keys are rebuilt
        c.now_ms = Some(added + day);
        c.filter(criteria(SortMode::Title, GroupMode::DateAdded));
        assert_eq!(group_headers(&c), [("Yesterday".into(), 2)]);
        assert_eq!(c.group_keys_for, Some((GroupMode::DateAdded, added + day, added + 2 * day)));
        // a clock going backwards before the build instant also forces a rebuild
        c.now_ms = Some(added + 1_000);
        c.filter(criteria(SortMode::Title, GroupMode::DateAdded));
        assert_eq!(group_headers(&c), [("Today".into(), 2)]);
        assert_eq!(c.group_keys_for, Some((GroupMode::DateAdded, added + 1_000, added + day)));
    }

    #[test]
    fn last_played_groups_reuse_keys_until_the_next_bucket_boundary() {
        let played = 1_700_000_000_000;
        let day = 86_400_000;
        let mut c = test_carousel(vec![
            make_set(1, "aaa", "A", "m", "", 0, vec![diff("a1", 1.5, 100.0, 0.0, Some(played))]),
            make_set(2, "bbb", "B", "m", "", 0, vec![diff("b1", 2.5, 100.0, 0.0, None)]),
        ]);
        c.now_ms = Some(played + 1_000);
        c.filter(criteria(SortMode::Title, GroupMode::LastPlayed));
        assert_eq!(group_headers(&c), [("Today".into(), 1), ("Never".into(), 1)]);
        assert_eq!(c.group_keys_for, Some((GroupMode::LastPlayed, played + 1_000, played + day)));
        c.now_ms = Some(played + day - 1);
        c.filter(criteria(SortMode::Title, GroupMode::LastPlayed));
        assert_eq!(c.group_keys_for, Some((GroupMode::LastPlayed, played + 1_000, played + day)), "same bucket: keys reused");
        c.now_ms = Some(played + day);
        c.filter(criteria(SortMode::Title, GroupMode::LastPlayed));
        assert_eq!(group_headers(&c), [("Yesterday".into(), 1), ("Never".into(), 1)]);
    }

    /// A set-wide grouping interns one key per set: every difficulty of the set lands in the set's group, in
    /// Title order, also when a search narrows the matches.
    #[test]
    fn set_wide_groups_intern_once_per_set_for_every_difficulty() {
        let mut c = test_carousel(vec![
            make_set(1, "b-title", "Zed", "m", "", 0, vec![diff("x", 1.0, 100.0, 0.0, None), diff("y", 1.0, 100.0, 0.0, None)]),
            make_set(2, "a-title", "young", "m", "", 0, vec![diff("x", 3.0, 100.0, 0.0, None), diff("y", 2.0, 100.0, 0.0, None)]),
            make_set(3, "c-title", "Zed", "m", "", 0, vec![diff("x", 5.0, 100.0, 0.0, None)]),
        ]);
        c.filter(criteria(SortMode::Title, GroupMode::Artist));
        assert_eq!(group_headers(&c), [("Y".into(), 1), ("Z".into(), 2)]);
        // Title order inside each group; difficulties in star order inside each set (set 2: y (2.0) before x (3.0))
        assert_eq!(c.entries, [(1, 1), (1, 0), (0, 0), (0, 1), (2, 0)]);
        let mut crit = criteria(SortMode::Title, GroupMode::Artist);
        crit.apply_queries("b-title");
        c.filter(crit);
        assert_eq!(group_headers(&c), [("Z".into(), 1)]);
        assert_eq!(c.entries, [(0, 0), (0, 1)]);
    }

    fn group_headers(c: &Carousel) -> Vec<(String, u32)> {
        c.items
            .iter()
            .filter_map(|i| if let Model::Group(g) = i.model { Some((c.group_def(g).title.clone(), i.nested)) } else { None })
            .collect()
    }

    /// `Difficulty` groups follow the stars (sets split across groups, flat); a `Bpm` group does not move, though the within-set
    /// order behind it does.
    #[test]
    fn difficulty_groups_follow_the_stars_but_bpm_groups_do_not() {
        let library = || {
            vec![
                make_set(1, "aaa", "A", "m", "", 0, vec![diff("a1", 1.5, 100.0, 0.0, None), diff("a2", 5.5, 200.0, 0.0, None)]),
                make_set(2, "bbb", "B", "m", "", 0, vec![diff("b1", 2.5, 100.0, 0.0, None)]),
            ]
        };
        let mut c = test_carousel(library());
        c.filter(criteria(SortMode::Title, GroupMode::Difficulty));
        assert_eq!(group_headers(&c), [("1 star".into(), 1), ("2 stars".into(), 1), ("5 stars".into(), 1)]);
        assert_eq!(c.entries, [(0, 0), (1, 0), (0, 1)]);
        assert_eq!(c.apply_star_ratings(&[(0, 1, 2.9), (0, 0, 6.1)]), 2);
        c.filter(criteria(SortMode::Title, GroupMode::Difficulty));
        assert_eq!(group_headers(&c), [("2 stars".into(), 2), ("6 stars".into(), 1)]);
        assert_eq!(c.entries, [(0, 1), (1, 0), (0, 0)], "within the 2-star group the Title order is kept");

        let mut c = test_carousel(library());
        c.filter(criteria(SortMode::Title, GroupMode::Bpm));
        let headers = group_headers(&c);
        assert_eq!(headers, [("100 - 110 BPM".into(), 2), ("200 - 210 BPM".into(), 1)]);
        let entries = c.entries.clone();
        c.apply_star_ratings(&[(0, 1, 2.9), (0, 0, 6.1)]);
        c.filter(criteria(SortMode::Title, GroupMode::Bpm));
        assert_eq!(group_headers(&c), headers);
        assert_eq!(c.entries, entries);
    }

    /// Star ranges match the new stars at the next filter even though the sort order was kept, for both star ranges;
    /// a name search is unaffected either way.
    #[test]
    fn star_filters_see_the_new_stars_without_a_resort() {
        let library = || {
            vec![
                make_set(1, "aaa", "A", "m", "", 0, vec![diff("Low", 1.0, 0.0, 0.0, None), diff("High", 5.5, 0.0, 0.0, None)]),
                make_set(2, "bbb", "B", "m", "", 0, vec![diff("Mid", 3.0, 0.0, 0.0, None)]),
            ]
        };
        let mut by_stars = FilterCriteria::new();
        by_stars.apply_queries("stars>4");
        let mut by_user_stars = FilterCriteria::new();
        by_user_stars.user_star_difficulty = OptionalRange { min: Some(4.0), ..Default::default() };
        for crit in [by_stars, by_user_stars] {
            let mut c = test_carousel(library());
            c.filter(crit.clone());
            assert_eq!(c.entries, [(0, 1)]);
            assert_eq!(c.apply_star_ratings(&[(0, 0, 6.0), (0, 1, 2.0)]), 2);
            c.filter(crit);
            assert_eq!(c.entries, [(0, 0)]);
            assert_eq!(c.matched_beatmaps, 1);
        }
        let mut c = test_carousel(library());
        let mut crit = FilterCriteria::new();
        crit.apply_queries("high");
        c.filter(crit.clone());
        assert_eq!(c.entries, [(0, 1)]);
        c.apply_star_ratings(&[(0, 1, 0.5)]);
        c.filter(crit);
        assert_eq!(c.entries, [(0, 1)], "still found by name");
    }

    #[test]
    fn unchanged_star_batches_leave_the_order_alone() {
        let mut c = test_carousel(star_test_library());
        c.filter(criteria(SortMode::Title, GroupMode::None));
        let before = snapshot(&c);
        assert_eq!(c.apply_star_ratings(&[]), 0);
        assert_eq!(c.apply_star_ratings(&[(0, 0, 4.0), (2, 0, 3.0)]), 0);
        c.filter(criteria(SortMode::Title, GroupMode::None));
        assert_eq!(snapshot(&c), before);
    }

    /// Measurement (ignored, no wall-clock assertion): 82,000 difficulties under the Title sort, batches of 256 changed sets,
    /// with the old unconditional full resort forced on a second carousel for comparison
    /// (`cargo test -p osu-lazer --lib measure_apply_star_ratings -- --ignored --nocapture`).
    /// Each timed pass still includes the per-filter scan and item rebuild; only the global sort is skipped.
    #[test]
    #[ignore = "measurement: prints timings, run by hand"]
    fn measure_apply_star_ratings_title_82k_batches_of_256() {
        let sets = synthetic_library(20_500, 4);
        assert_eq!(sets.iter().map(|s| s.difficulties.len()).sum::<usize>(), 82_000);
        let crit = FilterCriteria::new();
        let batches = 16usize;
        let updates = |c: &Carousel, batch: usize| -> Vec<(u32, u16, f64)> {
            (0..256)
                .map(|i| {
                    let s = ((batch * 256 + i * 7919) % 20_500) as u32;
                    let d = (i % 4) as u16;
                    let stars = c.stars_of(s)[d as usize] + if i % 2 == 0 { 0.37 } else { -0.91 };
                    (s, d, stars)
                })
                .collect()
        };
        let run = |sets: Vec<SetInfo>, force_full_resort: bool| {
            let mut c = test_carousel(sets);
            c.filter(crit.clone());
            assert_eq!(c.matched_beatmaps, 82_000);
            let start = std::time::Instant::now();
            for batch in 0..batches {
                let updates = updates(&c, batch);
                assert_eq!(c.apply_star_ratings(&updates), 256);
                if force_full_resort {
                    c.sorted_for = None;
                    c.group_keys_for = None;
                }
                c.filter(crit.clone());
                assert_eq!(c.matched_beatmaps, 82_000);
                std::hint::black_box(c.matched_beatmaps);
            }
            start.elapsed()
        };
        let kept = run(sets.clone(), false);
        let full = run(sets, true);
        eprintln!(
            "82,000 difficulties, Title sort, {batches} batches of 256: kept orders {kept:?} total ({:?}/batch), forced full resort {full:?} total ({:?}/batch)",
            kept / batches as u32,
            full / batches as u32
        );
    }
}
