//! The beatmap carousel's model: the filtered, sorted item list with Y positions, selection, keyboard traversal, scrolling and
//! the range of items that need a drawable (virtualisation). No drawables here; `view.rs` turns the range into panels.
//!
//! lazer: osu.Game/Graphics/Carousel/Carousel.cs Carousel<T>
//! lazer: osu.Game/Graphics/Carousel/CarouselItem.cs CarouselItem
//! lazer: osu.Game/Graphics/Carousel/Carousel.ScrollContainer.cs (scroll layout), osu-framework ScrollContainer (Current / Target)
//! lazer: osu.Game/Screens/Select/BeatmapCarousel.cs BeatmapCarousel
//! lazer: osu.Game/Screens/Select/BeatmapCarouselFilterGrouping.cs BeatmapCarouselFilterGrouping.Run (GroupMode.None only)
//!
//! shortcut: only `GroupMode::None` (lazer's default) builds items; any other group mode is `todo!` (group headers, `PanelGroup*`).
//! shortcut: the carousel filter runs synchronously (lazer runs it on a thread behind a 100 ms debounce); the screen applies the debounce.
//! shortcut: no difficulty recommender: a set is entered at its first (lowest star rating) difficulty.

use super::criteria::{FilterCriteria, GroupMode};
use super::data::SetInfo;
use super::filter::{check_criteria_match, compare_beatmaps, compare_difficulty, should_group_beatmaps_together, Bits, SearchIndex};
use std::cmp::Ordering;

pub const SPACING: f32 = 3.0;
/// `CarouselItem.DEFAULT_HEIGHT`
pub const DEFAULT_HEIGHT: f32 = 45.0;
/// `PanelBeatmapSet.HEIGHT`
pub const SET_HEIGHT: f32 = DEFAULT_HEIGHT * 1.6;
/// `PanelBeatmap.HEIGHT`
pub const BEATMAP_HEIGHT: f32 = DEFAULT_HEIGHT;
/// `PanelBeatmapStandalone.HEIGHT`
pub const STANDALONE_HEIGHT: f32 = DEFAULT_HEIGHT * 1.6;
/// `OsuGameBase.SAMPLE_DEBOUNCE_TIME`
pub const SAMPLE_DEBOUNCE_TIME: f64 = 20.0;
const NONE: u32 = u32::MAX;

/// What an item stands for: `GroupedBeatmapSet` (group `null`) or `GroupedBeatmap` (indexes into the library's sets).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Model {
    Set(u32),
    Beatmap(u32, u16),
}

impl Model {
    pub fn set(self) -> u32 {
        match self {
            Model::Set(s) | Model::Beatmap(s, _) => s,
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
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// `RequestSelection`: the screen debounces and sets the global beatmap
    RequestSelection(u32, u16),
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
    PageUp,
    PageDown,
    ListStart,
    ListEnd,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Traversal {
    Keyboard,
    Set,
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
}

const DISTANCE_DECAY_JUMP: f64 = 0.01;
const DISTANCE_DECAY_CLAMPING: f64 = 0.012;
const CLAMP_EXTENSION: f64 = 500.0;
/// `ScrollContainer.ScrollDistance`
const SCROLL_DISTANCE: f64 = 80.0;

impl ScrollModel {
    fn new() -> Self {
        ScrollModel { current: 0.0, target: 0.0, distance_decay: f64::INFINITY, content: 0.0, viewport: 0.0 }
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
        if self.current != self.clamp(self.current, 0.0) && self.target != self.clamp(self.target, -0.01) {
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

/// A small xorshift (lazer's `RNG` is a time-seeded `Random`; the sequence is not part of any check).
struct Rng(u64);

impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

pub struct Carousel {
    pub sets: Vec<SetInfo>,
    index: SearchIndex,
    /// difficulties of the ruleset that are not hidden (bits as in `SearchIndex::term_bits`)
    eligible: Bits,
    /// `criteria.Ruleset` (osu!standard)
    ruleset: i32,
    pub criteria: Option<FilterCriteria>,
    // sorting: recomputed when the sort mode or the grouping of beatmaps changes
    sorted_for: Option<(super::criteria::SortMode, bool)>,
    set_order: Vec<u32>,
    /// per set, its difficulty indices in `compareDifficulty` order (stable)
    diff_order: Vec<u16>,
    flat_order: Vec<(u32, u16)>,

    pub items: Vec<Item>,
    /// item index of a set item / of a beatmap item (`flat_base[set] + diff`), `NONE` when not an item
    set_item: Vec<u32>,
    flat_item: Vec<u32>,
    flat_base: Vec<u32>,
    together: bool,
    /// `BeatmapItemsCount` of the last pass
    pub matched_beatmaps: usize,
    /// the matching difficulties (bits over `flat_base[set] + difficulty`)
    matched: Bits,

    expanded_set: Option<u32>,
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
    history: Vec<(u32, u16)>,
    rng: Rng,
}

impl Carousel {
    pub fn new(sets: Vec<SetInfo>) -> Carousel {
        let index = SearchIndex::new(&sets);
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
                if d.ruleset == 0 && !d.hidden {
                    let i = flat_base[si] as usize + di;
                    eligible[i >> 6] |= 1 << (i & 63);
                }
            }
        }
        Carousel {
            sets,
            index,
            eligible,
            ruleset: 0,
            criteria: None,
            sorted_for: None,
            set_order: Vec::new(),
            diff_order: Vec::new(),
            flat_order: Vec::new(),
            items: Vec::new(),
            set_item: vec![NONE; n],
            flat_item: vec![NONE; total as usize],
            flat_base,
            together: true,
            matched_beatmaps: 0,
            matched: Vec::new(),
            expanded_set: None,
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
            panel_count: 0,
            time: 0.0,
            audio_last_playback: f64::NEG_INFINITY,
            events: Vec::new(),
            visited: Default::default(),
            history: Vec::new(),
            rng: Rng(0x9E37_79B9_7F4A_7C15),
        }
    }

    /// New star ratings from the app's background rater: `(set, difficulty, stars)`. Returns how many changed. The order is stale until the
    /// next `filter` (the screen applies it at most once a second).
    pub fn apply_star_ratings(&mut self, updates: &[(u32, u16, f64)]) -> usize {
        let mut n = 0;
        for &(s, d, stars) in updates {
            if let Some(diff) = self.sets.get_mut(s as usize).and_then(|set| set.difficulties.get_mut(d as usize))
                && diff.star_rating != stars
            {
                diff.star_rating = stars;
                n += 1;
            }
        }
        if n > 0 {
            self.sorted_for = None;
        }
        n
    }

    /// Forgets the matches of recent search terms (a measuring aid: the next search of a term is a cold one).
    pub fn clear_search_cache(&mut self) {
        self.index.clear_cache();
    }

    /// `DisplayableItems`
    pub fn displayable_items(&self) -> usize {
        self.items.len()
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
        if criteria.group != GroupMode::None {
            todo!("song select group mode {:?}: group headers (PanelGroup, BeatmapCarouselFilterGrouping.getGroupsBy)", criteria.group);
        }
        let together = should_group_beatmaps_together(&criteria);
        self.ensure_sorted(&criteria, together);
        self.together = together;
        self.build_items(&criteria);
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
            return;
        }
        let sets = &self.sets;
        let sort = criteria.sort;
        if together {
            let mut order: Vec<u32> = (0..sets.len() as u32).filter(|&s| !sets[s as usize].difficulties.is_empty()).collect();
            // every beatmap of a set orders the same between sets (set-level keys), so the first one stands in
            order.sort_by(|&a, &b| compare_beatmaps(&sets[a as usize], 0, &sets[b as usize], 0, sort, true));
            self.set_order = order;
            let mut diff_order = Vec::with_capacity(self.flat_item.len());
            for s in sets {
                let mut idx: Vec<u16> = (0..s.difficulties.len() as u16).collect();
                idx.sort_by(|&a, &b| compare_difficulty(&s.difficulties[a as usize], &s.difficulties[b as usize]));
                diff_order.extend(idx);
            }
            self.diff_order = diff_order;
            self.flat_order.clear();
        } else {
            let mut flat: Vec<(u32, u16)> = Vec::with_capacity(self.flat_item.len());
            for (si, s) in sets.iter().enumerate() {
                flat.extend((0..s.difficulties.len() as u16).map(|d| (si as u32, d)));
            }
            flat.sort_by(|&(sa, da), &(sb, db)| compare_beatmaps(&sets[sa as usize], da as usize, &sets[sb as usize], db as usize, sort, false));
            self.flat_order = flat;
            self.set_order.clear();
            self.diff_order.clear();
        }
        self.sorted_for = Some((sort, together));
    }

    /// The matching filter (as bits over all difficulties), then the grouping filter with `GroupMode.None`.
    ///
    /// lazer makes an item for every matching beatmap and hides those of collapsed sets (`IsVisible = false`); they take no space and
    /// nothing can reach them, so here a set item is followed by its beatmap items only while the set is expanded (the same list as
    /// lazer's visible items, with 20k items instead of 100k for a big library).
    fn build_items(&mut self, criteria: &FilterCriteria) {
        self.items.clear();
        self.set_item.iter_mut().for_each(|x| *x = NONE);
        self.flat_item.iter_mut().for_each(|x| *x = NONE);
        let ruleset = self.ruleset;
        // The search terms are matched for all difficulties at once (cached per term); a scoped set and the numeric id fallback of a
        // single number term need the per-difficulty check of lazer's code.
        let fast = criteria.selected_beatmap_set.is_none() && criteria.search_number.is_none();
        let mut bits: Bits = if fast { self.index.terms_bits(&criteria.search_terms) } else { vec![u64::MAX; self.eligible.len()] };
        // hidden beatmaps and other rulesets are skipped (BeatmapCarouselFilterMatching)
        if fast {
            bits.iter_mut().zip(&self.eligible).for_each(|(a, e)| *a &= *e);
        }
        if !fast || criteria.has_non_term_filters() {
            for si in 0..self.sets.len() {
                let base = self.flat_base[si] as usize;
                for di in 0..self.sets[si].difficulties.len() {
                    let flat = base + di;
                    if !SearchIndex::has(&bits, flat) {
                        continue;
                    }
                    let ok = (fast || !self.sets[si].difficulties[di].hidden) && check_criteria_match(&self.index, &self.sets, si, di, criteria, ruleset, fast);
                    if !ok {
                        bits[flat >> 6] &= !(1 << (flat & 63));
                    }
                }
            }
        }
        // bits beyond the last difficulty are not matches
        let total = self.flat_item.len();
        if !total.is_multiple_of(64) {
            let last = bits.len() - 1;
            bits[last] &= (1u64 << (total % 64)) - 1;
        }
        self.matched_beatmaps = bits.iter().map(|w| w.count_ones() as usize).sum();
        self.matched = bits;

        if self.together {
            for oi in 0..self.set_order.len() {
                let si = self.set_order[oi] as usize;
                let (a, b) = (self.flat_base[si] as usize, self.flat_base[si + 1] as usize);
                if (a..b).any(|i| SearchIndex::has(&self.matched, i)) {
                    self.set_item[si] = self.items.len() as u32;
                    self.items.push(Item {
                        model: Model::Set(si as u32),
                        y: 0.0,
                        height: SET_HEIGHT,
                        depth_layer: -1,
                        visible: true,
                        expanded: false,
                        lenience_above: 0.0,
                        lenience_below: 0.0,
                    });
                }
            }
        } else {
            for oi in 0..self.flat_order.len() {
                let (si, di) = self.flat_order[oi];
                let slot = self.flat_base[si as usize] as usize + di as usize;
                if !SearchIndex::has(&self.matched, slot) {
                    continue;
                }
                self.flat_item[slot] = self.items.len() as u32;
                if self.set_item[si as usize] == NONE {
                    self.set_item[si as usize] = self.items.len() as u32;
                }
                self.items.push(Item {
                    model: Model::Beatmap(si, di),
                    y: 0.0,
                    height: STANDALONE_HEIGHT,
                    depth_layer: 0,
                    visible: true,
                    expanded: false,
                    lenience_above: 0.0,
                    lenience_below: 0.0,
                });
            }
        }
        // `Filters.Last().BeatmapItemsCount` is the grouping filter's count
    }

    /// Which difficulties of `set` (by index) pass the filter (`PanelBeatmapSet.VisibleBeatmaps`).
    pub fn visible_difficulties(&self, set: u32) -> Vec<bool> {
        let base = self.flat_base[set as usize] as usize;
        (0..self.sets[set as usize].difficulties.len()).map(|d| SearchIndex::has(&self.matched, base + d)).collect()
    }

    /// The matching difficulties of `set` in display order.
    fn matched_diffs(&self, set: u32) -> impl Iterator<Item = u16> + '_ {
        let base = self.flat_base[set as usize] as usize;
        let n = self.sets[set as usize].difficulties.len();
        // `diff_order` is only built for sets grouped together
        (0..n)
            .map(move |k| if self.together { self.diff_order[base + k] } else { k as u16 })
            .filter(move |&d| SearchIndex::has(&self.matched, base + d as usize))
    }

    /// lazer: BeatmapCarousel.HandleFilterCompleted
    fn handle_filter_completed(&mut self) {
        self.attempt_select_single_filtered_result();
        // lazer re-finds a filtered-away `GroupedBeatmap` under another group here; with no groups the model is the same, so nothing is found
        if let Some(set) = self.expanded_set {
            self.set_expanded_set(set);
        }
    }

    fn attempt_select_single_filtered_result(&mut self) {
        if self.items.is_empty() {
            return;
        }
        // are all the matching beatmaps of one set?
        let only_set = if self.together {
            if self.items.len() != 1 {
                return;
            }
            self.items[0].model.set()
        } else {
            let first = self.items[0].model.set();
            if self.items.iter().any(|i| i.model.set() != first) {
                return;
            }
            first
        };
        let beatmaps: Vec<(u32, u16)> = if self.together {
            self.matched_diffs(only_set).map(|d| (only_set, d)).collect()
        } else {
            self.items.iter().filter_map(|i| if let Model::Beatmap(s, d) = i.model { Some((s, d)) } else { None }).collect()
        };
        if let Some(Model::Beatmap(s, d)) = self.selection.model
            && beatmaps.contains(&(s, d))
        {
            if self.selection.item.is_none() {
                self.events.push(Event::RequestSelection(s, d));
            }
            return;
        }
        // RequestRecommendedSelection(beatmaps)
        if let Some(&(s, d)) = beatmaps.first() {
            self.events.push(Event::RequestSelection(s, d));
        }
    }

    // ------------------------------------------------------------------ selection

    pub fn item_of(&self, m: Model) -> Option<usize> {
        let i = match m {
            Model::Set(s) => *self.set_item.get(s as usize)?,
            Model::Beatmap(s, d) => *self.flat_item.get(*self.flat_base.get(s as usize)? as usize + d as usize)?,
        };
        if i == NONE {
            return None;
        }
        // a set model only has an item when sets are grouped together
        let it = &self.items[i as usize];
        if it.model == m { Some(i as usize) } else { None }
    }

    /// `CurrentSelection` as a beatmap (`CurrentGroupedBeatmap`)
    pub fn current_beatmap(&self) -> Option<(u32, u16)> {
        match self.selection.model {
            Some(Model::Beatmap(s, d)) => Some((s, d)),
            _ => None,
        }
    }

    pub fn current_selection_item(&self) -> Option<usize> {
        self.selection.item
    }

    pub fn keyboard_selection_item(&self) -> Option<usize> {
        self.keyboard.item
    }

    /// `CurrentGroupedBeatmap = value` / `CurrentBeatmap = value`
    pub fn set_current_beatmap(&mut self, value: Option<(u32, u16)>) {
        let m = value.map(|(s, d)| Model::Beatmap(s, d));
        self.set_current_selection(m);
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
            Some(Model::Set(_)) => panic!("Groups should never become selected"),
            Some(Model::Beatmap(s, _)) => {
                // setExpandedGroup(group) with no groups: nothing to do
                self.set_expanded_set(s);
            }
            None => {}
        }
    }

    /// lazer: BeatmapCarousel.setExpandedSet
    fn set_expanded_set(&mut self, set: u32) {
        let last = self.expanded_set;
        self.expanded_set = Some(set);
        if !self.together {
            return;
        }
        if let Some(l) = last {
            self.set_expansion_of_set_items(l, false);
        }
        self.set_expansion_of_set_items(set, true);
    }

    /// lazer: BeatmapCarousel.setExpansionStateOfSetItems (no groups: `canMakeVisible` is true). The set's beatmap items are made visible
    /// by adding them after the set item, and hidden by removing them.
    fn set_expansion_of_set_items(&mut self, set: u32, expanded: bool) {
        let Some(first) = self.set_item.get(set as usize).copied().filter(|&i| i != NONE) else { return };
        let first = first as usize;
        let have = self.items.get(first + 1).is_some_and(|i| matches!(i.model, Model::Beatmap(s, _) if s == set));
        self.items[first].expanded = expanded;
        if expanded == have {
            return;
        }
        if expanded {
            let beatmaps: Vec<u16> = self.matched_diffs(set).collect();
            let rows = beatmaps.iter().map(|&d| Item {
                model: Model::Beatmap(set, d),
                y: 0.0,
                height: BEATMAP_HEIGHT,
                depth_layer: 0,
                visible: true,
                expanded: false,
                lenience_above: 0.0,
                lenience_below: 0.0,
            });
            self.items.splice(first + 1..first + 1, rows);
            let base = self.flat_base[set as usize] as usize;
            for (k, d) in beatmaps.iter().enumerate() {
                self.flat_item[base + *d as usize] = (first + 1 + k) as u32;
            }
            self.reindex_sets_from(first + 1 + beatmaps.len());
        } else {
            let mut end = first + 1;
            while end < self.items.len() && matches!(self.items[end].model, Model::Beatmap(s, _) if s == set) {
                let Model::Beatmap(_, d) = self.items[end].model else { unreachable!() };
                self.flat_item[self.flat_base[set as usize] as usize + d as usize] = NONE;
                end += 1;
            }
            self.items.drain(first + 1..end);
            self.reindex_sets_from(first + 1);
        }
    }

    /// After items were added or removed before `from`, the set items from there on moved.
    fn reindex_sets_from(&mut self, from: usize) {
        for i in from..self.items.len() {
            if let Model::Set(s) = self.items[i].model {
                self.set_item[s as usize] = i as u32;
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
            Model::Set(s) => self.select_recommended_difficulty_for_set(s),
            Model::Beatmap(s, d) => {
                if self.selection.model == Some(model) {
                    self.events.push(Event::RequestPresent(s, d));
                } else {
                    self.events.push(Event::RequestSelection(s, d));
                }
            }
        }
        // playActivationSound: `audioFeedbackLastPlaybackTime` is never written (the switch returns first), so it always plays
        self.events.push(Event::Sound(match model {
            Model::Set(_) => Sound::ChangeSet,
            Model::Beatmap(..) => Sound::ChangeDifficulty,
        }));
    }

    fn select_recommended_difficulty_for_set(&mut self, set: u32) {
        // shortcut: the first matching difficulty stands for lazer's recommended difficulty
        let first = self.matched_diffs(set).next();
        if let Some(d) = first {
            self.events.push(Event::RequestSelection(set, d));
        }
    }

    fn check_valid_for_set_selection(&self, it: &Item) -> bool {
        match it.model {
            Model::Set(_) => true,
            Model::Beatmap(..) => !self.together,
        }
    }

    fn should_activate_on_keyboard_selection(&self, it: &Item) -> bool {
        self.together && matches!(it.model, Model::Beatmap(..))
    }

    fn play_traversal_sound(&mut self) {
        if self.time - self.audio_last_playback >= SAMPLE_DEBOUNCE_TIME {
            self.events.push(Event::Sound(Sound::Traversal));
            self.audio_last_playback = self.time;
        }
    }

    /// The key handling of `Carousel.OnPressed` / `OnKeyDown` and the scroll container (the traversal itself is "scheduled", so it runs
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
            // `CheckValidForGroupSelection` is false without groups, and `ToggleCurrentGroup` finds no group header
            Action::ExpandPreviousGroup | Action::ExpandNextGroup | Action::ToggleCurrentGroup => true,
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
                // going backwards from a non-set, return to the set header it belongs to
                if direction < 0 {
                    while new > 0 && !self.check_valid_for_set_selection(&self.items[new]) {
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
            if !it.expanded && self.check_valid_for_set_selection(it) {
                self.activate(new);
                return;
            }
        }
    }

    // ------------------------------------------------------------------ layout

    /// lazer: BeatmapCarousel.GetSpacingBetweenPanels
    fn spacing_between(&self, top: usize, bottom: usize) -> f32 {
        let (t, b) = (&self.items[top], &self.items[bottom]);
        if self.together {
            if matches!(b.model, Model::Set(_)) && b.expanded {
                return SPACING * 2.0;
            }
            if matches!(t.model, Model::Beatmap(..)) && matches!(b.model, Model::Set(_)) {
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
        self.expanded_set.and_then(|s| self.item_of(Model::Set(s))).map(|i| self.items[i].y)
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

    // ------------------------------------------------------------------ random

    /// lazer: BeatmapCarousel.NextRandom (RandomSelectAlgorithm.RandomPermutation, the default)
    pub fn next_random(&mut self) -> bool {
        if self.items.is_empty() {
            return false;
        }
        let selection_before = self.selection.item;
        let before = self.current_beatmap();
        if let Some(b) = before {
            self.history.push(b);
            self.visited.insert(b);
        }
        let success = if self.together { self.next_random_set() } else { self.next_random_beatmap() };
        if !success {
            if before.is_some() {
                self.history.pop();
            }
            return false;
        }
        let _ = selection_before;
        true
    }

    fn next_random_beatmap(&mut self) -> bool {
        let visible: Vec<(u32, u16)> = self.items.iter().filter_map(|i| if let Model::Beatmap(s, d) = i.model { Some((s, d)) } else { None }).collect();
        let mut not_visited: Vec<(u32, u16)> = visible.iter().copied().filter(|b| !self.visited.contains(b)).collect();
        if not_visited.is_empty() {
            for b in &visible {
                self.visited.remove(b);
            }
            not_visited = visible.clone();
            if let Some(cur) = self.current_beatmap() {
                not_visited.retain(|b| *b != cur);
            }
        }
        if not_visited.is_empty() {
            return false;
        }
        let pick = not_visited[self.rng.next(not_visited.len())];
        self.events.push(Event::RequestSelection(pick.0, pick.1));
        true
    }

    fn next_random_set(&mut self) -> bool {
        let sets: Vec<u32> = self.items.iter().filter_map(|i| if let Model::Set(s) = i.model { Some(s) } else { None }).collect();
        let visited_sets: std::collections::HashSet<u32> = self.visited.iter().map(|b| b.0).collect();
        let mut not_visited: Vec<u32> = sets.iter().copied().filter(|s| !visited_sets.contains(s)).collect();
        if not_visited.is_empty() {
            let all: std::collections::HashSet<u32> = sets.iter().copied().collect();
            self.visited.retain(|b| !all.contains(&b.0));
            not_visited = sets.clone();
            if let Some((cs, _)) = self.current_beatmap() {
                not_visited.retain(|s| *s != cs);
            }
        }
        if not_visited.is_empty() {
            return false;
        }
        let pick = not_visited[self.rng.next(not_visited.len())];
        self.select_recommended_difficulty_for_set(pick);
        true
    }

    /// lazer: BeatmapCarousel.PreviousRandom
    pub fn previous_random(&mut self) -> bool {
        if self.items.is_empty() {
            return false;
        }
        if let Some(prev) = self.history.pop() {
            let Some(_item) = self.item_of(Model::Beatmap(prev.0, prev.1)) else { return false };
            if let Some(cur) = self.current_beatmap() {
                self.visited.remove(&cur);
            }
            self.events.push(Event::RequestSelection(prev.0, prev.1));
            return true;
        }
        false
    }

    /// The `RequestSelection` of the screen: `carousel.CurrentGroupedBeatmap = groupedBeatmap`.
    pub fn apply_request_selection(&mut self, set: u32, diff: u16) {
        self.set_current_beatmap(Some((set, diff)));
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
