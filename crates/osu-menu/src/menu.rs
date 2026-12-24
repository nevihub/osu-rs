//! The menu's state and input handling. Drawing is in `draw.rs`.

use crate::filter::{self, Criteria};
use crate::geo::{Geo, Lay, Row};
use crate::images::{ImageKey, Images, Want};
use crate::overlay::{self, ModKind, OvItem, Stepper};
use crate::ui::{Img, Ui};
use crate::header::{parse_header, Header};
use crate::model::{Group, GroupMode, HeaderCache, HeaderDef, Model, PreparedModel, SortMode};
use crate::options::{Override, PlayOptions};
use crate::scores::ScoreRow;
use crate::text::Fonts;
use osu_library::{DifficultyRef, Library, SetId};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

/// Keys the menu understands. The app maps its window keys to these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    /// Previous difficulty of the open set.
    Left,
    /// Next difficulty of the open set.
    Right,
    Enter,
    /// Clears the search; with an empty search it quits.
    Escape,
    Backspace,
    /// Clears the whole search.
    Delete,
    /// Next sort mode.
    Tab,
    /// Function keys, for the practice options:
    /// F1 opens or closes the options overlay, F2 random, F3 beatmap options, F12/F11 speed up/down, F4 Hard Rock, F5 Hidden,
    /// F6 pick AR/CS/OD/HP, F7/F8 value down/up, F9 clear the picked value, F10 reverse the sort.
    F(u8),
}

/// What happened in the window.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Typed text (not key presses): goes into the search box.
    Text(String),
    /// IME preedit (winit `Ime::Preedit`): the whole composing text with its selection as byte indices; empty text
    /// means the preedit was cleared (cancelled, or the window's synthetic clear right before a commit).
    ImePreedit { text: String, cursor: Option<(usize, usize)> },
    /// IME commit (winit `Ime::Commit`): the confirmed text, appended to the search query.
    ImeCommit(String),
    /// IME disabled (winit `Ime::Disabled`): any composition still showing is dropped.
    ImeDisabled,
    Key(Key),
    /// Mouse wheel in notches; positive scrolls the list up.
    Wheel(f32),
    MouseMove { x: f32, y: f32 },
    /// Left button pressed at the position.
    Click { x: f32, y: f32 },
    RightClick { x: f32, y: f32 },
    Resized { width: u32, height: u32 },
}

/// The chosen difficulty and options, to start playing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayRequest {
    pub difficulty: DifficultyRef,
    pub options: PlayOptions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub difficulty: DifficultyRef,
    /// The set differs from the previous selection (a preview needs restarting; a new difficulty of the same set
    /// does not).
    pub set_changed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Play(PlayRequest),
    ManageCollections(DifficultyRef),
    SaveCollection(osu_library::Collection),
    SelectionChanged(Selection),
    /// Escape with an empty search.
    Quit,
}

/// Counters of the last `build`, for tests and speed checks.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub rows_built: usize,
    pub shapes: usize,
}

pub struct Menu {
    pub(crate) lib: Arc<Library>,
    pub(crate) model: Model,
    pub(crate) fonts: Fonts,
    pub(crate) pic_cache: crate::look::PicCache,
    pub(crate) query: String,
    pub(crate) crit: Criteria,
    pub(crate) sort: SortMode,
    pub(crate) reverse: bool,
    pub(crate) group: GroupMode,
    /// Which drop-down list is open under its box.
    pub(crate) dropdown: Option<Dropdown>,
    /// The modal Beatmap Options screen.
    pub(crate) bm_menu: bool,
    pub(crate) picker: Option<CollectionPicker>,
    /// How far each hovered row has slid left (0..1), by `row_key`.
    pub(crate) slide: HashMap<u32, [f32; 2]>,
    /// Draw the skin's cursor at the mouse (the app hides the system cursor when it turns this on).
    pub draw_cursor: bool,
    /// The rows of the list as drawn: group headers and the sets of the open group (all sets when not grouped).
    pub(crate) groups: Vec<Group>,
    /// Every filtered row, with the sets of closed groups too.
    full: Vec<Group>,
    /// `(sets, difficulties)` of the filtered list, counted when it is built.
    counts: (usize, usize),
    pub(crate) hdrs: Vec<HeaderDef>,
    /// Title of the open group header (one is open at a time).
    open_hdr: Option<String>,
    /// The header the keyboard cursor is on, when it is not on a set.
    pub(crate) cursor_hdr: Option<u32>,
    now_ms: i64,
    pub(crate) pool: Vec<u16>,
    /// Position in `groups` of every difficulty, `u32::MAX` when filtered out or in a closed group.
    visible_pos: Vec<u32>,
    /// Position in `full` of every difficulty, `u32::MAX` when filtered out.
    full_pos: Vec<u32>,
    pub(crate) sel: Option<(u32, u16)>,
    reported: Option<(u32, u16)>,
    pub(crate) scroll: f32,
    target: f32,
    pub(crate) geo: Geo,
    pub(crate) mouse: Option<[f32; 2]>,
    pub(crate) caret_t: f32,
    /// Seconds of [`Menu::update`] since the menu opened, for the skin's animated `menu-back` button.
    pub(crate) back_t: f32,
    /// The IME composition being composed into the search box (shown after `query`, with its selection underlined).
    pub(crate) ime_composition: String,
    /// The IME selection inside `ime_composition`, in characters.
    pub(crate) ime_selection: (usize, usize),
    /// An empty preedit was received and held back: a following commit drops it, anything else flushes it (cancel).
    pub(crate) ime_pending_empty: bool,
    /// Where the search caret sat at the last draw (for the IME candidate window), in window pixels.
    pub(crate) search_caret_rect: Option<([f32; 2], [f32; 2])>,
    pub(crate) options: PlayOptions,
    pub(crate) focus: Override,
    headers: HeaderCache,
    pending: Vec<DifficultyRef>,
    pending_done: usize,
    since_refilter: f32,
    /// Star ratings arrived (see [`Menu::apply_stars`]) and the list has not been sorted with them yet.
    stars_dirty: bool,
    stars_wait: f32,
    pub(crate) details: HashMap<DifficultyRef, Option<Header>>,
    sel_age: f32,
    pub(crate) stats: Stats,
    /// Draw a dark backdrop over the whole window first. Turn it off to show something behind the menu.
    pub draw_backdrop: bool,
    pub(crate) ui: Option<Ui>,
    pub(crate) images: Images,
    /// The options overlay is open, and how far it has faded in (0..1).
    pub(crate) overlay: bool,
    pub(crate) overlay_t: f32,
    /// The local ranking panel: the difficulty the rows belong to and the rows, best first (see [`Menu::set_scores`]).
    pub(crate) scores: Option<(DifficultyRef, Vec<ScoreRow>)>,
    rng: u64,
    /// The status line of the background scan of the stable Songs folder (see [`crate::scan_line`]).
    pub(crate) scan_note: Option<String>,
    /// Stable's panel slide in and out (see [`crate::wipe`]).
    pub wipe: crate::wipe::Wipe,
}

/// One row of the list, see [`Menu::list_rows`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListRow {
    pub header: bool,
    pub title: String,
    /// A header whose group is open.
    pub open: bool,
    /// The keyboard cursor is on this header.
    pub cursor: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Dropdown {
    Group,
    Sort,
}

/// Key of a list row in the slide map.
pub(crate) fn row_key(r: Row) -> u32 {
    match r {
        Row::Set(g) => g as u32 * 64,
        Row::Diff(g, k) => g as u32 * 64 + 1 + k.min(62) as u32,
    }
}

pub(crate) fn dref(set: u32, di: u16) -> DifficultyRef {
    DifficultyRef { set: SetId(set as usize), index: di as usize }
}

/// Scroll easing: the remaining distance shrinks by exp(-8 dt) (measured from stable's video: 0.77 of the distance
/// is left after each 1/30 s frame, over three scrolls).
const SCROLL_RATE: f32 = 8.0;
/// Hover slide (measured, see `draw.rs`): 77% of the slide is done within two frames, the last 23% takes about 0.6 s.
const SLIDE_FAST_RATE: f32 = 30.0;
const SLIDE_SLOW_RATE: f32 = 4.0;
const SLIDE_FAST_SHARE: f32 = 0.77;

/// A row's slide, 0 (rest) to 1 (fully slid), from its fast and slow parts.
pub(crate) fn slide_value(v: [f32; 2]) -> f32 {
    SLIDE_FAST_SHARE * v[0] + (1.0 - SLIDE_FAST_SHARE) * v[1]
}

/// How long the selection must rest before its `.osu` is read for the details panel.
const DETAIL_DELAY: f32 = 0.06;
/// Time `update` may spend reading `.osu` headers for AR/CS/OD/HP filters, per call.
const SCAN_BUDGET_MS: f64 = 2.0;

impl Menu {
    pub fn new(lib: Arc<Library>) -> Self {
        let model = Model::new(&lib);
        Self::new_with_model(lib, model)
    }

    /// Like [`Menu::new`] with the collection list the app merged (lazer's collections with stable's
    /// merged in by name and the app's own creations, renames and deletions applied over them): the
    /// Collections grouping then shows exactly that list. Later changes arrive through
    /// [`Menu::refresh_collections`]; this crate reads no files for either.
    pub fn new_with_collections(lib: Arc<Library>, collections: &[osu_library::Collection]) -> Self {
        let model = Model::new_with(&lib, collections);
        Self::new_with_model(lib, model)
    }

    /// Like [`Menu::new`] with the model built ahead of time (on the library thread at start-up, so the
    /// window thread does not pay for it before the first frame).
    pub fn new_prepared(lib: Arc<Library>, prepared: PreparedModel) -> Self {
        Self::new_with_model(lib, prepared.0)
    }

    fn new_with_model(lib: Arc<Library>, model: Model) -> Self {
        let n = model.diffs.len();
        let mut m = Menu {
            lib,
            model,
            fonts: Fonts::new(),
            pic_cache: Default::default(),
            query: String::new(),
            crit: Criteria::default(),
            sort: SortMode::Title,
            reverse: false,
            group: GroupMode::None,
            dropdown: None,
            bm_menu: false,
            picker: None,
            slide: HashMap::new(),
            draw_cursor: false,
            groups: Vec::new(),
            full: Vec::new(),
            counts: (0, 0),
            hdrs: Vec::new(),
            open_hdr: None,
            cursor_hdr: None,
            now_ms: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64),
            pool: Vec::new(),
            visible_pos: vec![u32::MAX; n],
            full_pos: vec![u32::MAX; n],
            sel: None,
            reported: None,
            scroll: 0.0,
            target: 0.0,
            geo: Geo::new(1280, 720),
            mouse: None,
            caret_t: 0.0,
            back_t: 0.0,
            ime_composition: String::new(),
            ime_selection: (0, 0),
            ime_pending_empty: false,
            search_caret_rect: None,
            options: PlayOptions::default(),
            focus: Override::Ar,
            headers: HashMap::new(),
            pending: Vec::new(),
            pending_done: 0,
            since_refilter: 0.0,
            stars_dirty: false,
            stars_wait: 0.0,
            details: HashMap::new(),
            sel_age: 0.0,
            stats: Stats::default(),
            draw_backdrop: true,
            ui: None,
            images: Images::default(),
            overlay: false,
            overlay_t: 0.0,
            scores: None,
            rng: session_seed(),
            scan_note: None,
            wipe: Default::default(),
        };
        m.refilter(true);
        m.reported = m.sel;
        m
    }

    // ---- what the app can read and set ----

    pub fn library(&self) -> &Library {
        &self.lib
    }

    /// The difficulty the cursor is on.
    pub fn selection(&self) -> Option<DifficultyRef> {
        self.sel.map(|(s, d)| dref(s, d))
    }

    /// Moves the cursor to `d` (a starting selection). A search that hides it is cleared. Returns false when the
    /// library has no such difficulty. Reports no action; the app reads `selection()` after.
    pub fn select(&mut self, d: DifficultyRef) -> bool {
        self.cursor_hdr = None;
        if self.lib.difficulty(d).is_none() {
            return false;
        }
        let (s, di) = (d.set.0 as u32, d.index as u16);
        if !self.in_list(s, di) {
            self.query.clear();
            self.refilter(true);
        }
        if !self.in_list(s, di) {
            return false;
        }
        self.sel = Some((s, di));
        self.reported = self.sel;
        self.open_sel_header();
        self.reveal(true);
        self.scroll = self.target;
        true
    }

    /// Sets the status line drawn for the stable scan (`None` hides it); see [`crate::scan_line`].
    pub fn set_scan_note(&mut self, note: Option<String>) {
        self.scan_note = note;
    }

    /// Swaps in a newer library (the stable scan found sets). Search, sort, grouping, options and the overlay stay;
    /// the selection stays on the same map (found by md5, else the same set by online id, else the first set).
    pub fn replace_library(&mut self, lib: Arc<Library>) {
        let model = PreparedModel::new(&lib);
        self.replace_library_with(lib, model);
    }

    /// [`Menu::replace_library`] with the model built earlier (on another thread, see [`PreparedModel::new`]): only
    /// the filter and the selection are redone here.
    pub fn replace_library_with(&mut self, lib: Arc<Library>, model: PreparedModel) {
        let was = self.sel;
        let restored = self.selection().and_then(|d| lib.restore_difficulty(&self.lib, d));
        let keep = self.selection().and_then(|d| self.lib.difficulty(d)).map(|(set, d)| (set.online_id, d.name.clone()));
        self.lib = lib;
        self.model = model.0;
        self.bm_menu = false;
        self.picker = None;
        let n = self.model.diffs.len();
        self.visible_pos = vec![u32::MAX; n];
        self.full_pos = vec![u32::MAX; n];
        self.full.clear();
        self.counts = (0, 0);
        self.groups.clear();
        self.pool.clear();
        self.slide.clear();
        self.headers.clear();
        self.details.clear();
        self.pending.clear();
        self.pending_done = 0;
        self.stars_dirty = false;
        self.scores = None;
        self.images.forget_pictures();
        self.sel = None;
        self.cursor_hdr = None;
        self.open_hdr = None;
        self.refilter(true);
        let found = restored.or_else(|| {
            let (online, name) = keep?;
            let online = online?;
            self.lib.sets().iter().enumerate().find_map(|(si, s)| {
                if s.online_id != Some(online) {
                    return None;
                }
                let index = s.difficulties.iter().position(|d| d.name == name)?;
                Some(DifficultyRef { set: SetId(si), index })
            })
        });
        if let Some(d) = found.filter(|d| self.in_list(d.set.0 as u32, d.index as u16)) {
            self.select(d);
        }
        // The app is told when the cursor ended on another number or map (its preview is keyed by set number).
        self.reported = was;
    }

    /// Builds the rows of a menu made with [`PreparedModel::unlisted`]; the selection, options and sorting stay (a search that
    /// hides the selection is cleared, as in [`Menu::select`]). False when it has them already: `collections`, which may read files, is
    /// then not called.
    pub fn ensure_listed(&mut self, collections: impl FnOnce(&Library) -> Vec<osu_library::Collection>) -> bool {
        if !self.model.unlisted {
            return false;
        }
        self.model = PreparedModel::new_with_collections(&self.lib, &collections(&self.lib)).0;
        let n = self.model.diffs.len();
        self.visible_pos = vec![u32::MAX; n];
        self.full_pos = vec![u32::MAX; n];
        let kept = self.selection();
        self.refilter(true);
        if let Some(d) = kept {
            self.select(d);
        }
        true
    }

    /// Gives the menu its fonts and pictures. Without them it draws with the bundled font and no pictures.
    pub fn set_ui(&mut self, ui: Ui) {
        self.ui = Some(ui);
    }

    /// Slots for the panel pictures (all the same size). Replaces any earlier ones.
    pub fn set_thumb_slots(&mut self, slots: Vec<Img>) {
        self.images.set_thumb_slots(slots);
    }

    /// Two slots for the picture behind the menu (the same size).
    pub fn set_background_slots(&mut self, slots: Vec<Img>) {
        self.images.set_bg_slots(slots);
    }

    /// Forgets the fonts, pictures and slots (the renderer they belong to is gone).
    pub fn clear_ui(&mut self) {
        self.ui = None;
        self.images.clear();
    }

    /// Pictures the last frames asked for. The app loads them and answers with `accept_image` or `image_failed`.
    pub fn take_image_wants(&mut self) -> Vec<Want> {
        self.images.take_wants()
    }

    /// True when the picture is still wanted and its pixels should be uploaded into the slot now.
    pub fn accept_image(&mut self, key: ImageKey, ticket: u64) -> bool {
        self.images.accept(key, ticket)
    }

    pub fn image_failed(&mut self, key: ImageKey, ticket: u64) {
        self.images.failed(key, ticket);
    }

    pub fn overlay_open(&self) -> bool {
        self.overlay
    }

    /// A window point on the list row of the set at list position `set` (or on its difficulty `diff` when it is the
    /// open set), as the screen draws it now. For tests and the proof tool.
    pub fn list_hit_point(&self, set: usize, diff: Option<usize>) -> Option<[f32; 2]> {
        let lay = self.lay();
        let row = match diff {
            Some(k) => Row::Diff(set, k),
            None => Row::Set(set),
        };
        let cy = lay.row_y(row) + lay.row_h(row) / 2.0;
        let y = lay.geo.list.y + lay.geo.gap + cy - self.scroll;
        Some([self.geo.panel_x(y, diff.is_none()) + 200.0 * self.geo.s, y])
    }

    /// The list as drawn, top to bottom: a group header as `("#", title)` with `open`, a set as `("", title)`. For
    /// tests and the proof tool.
    pub fn list_rows(&self) -> Vec<ListRow> {
        self.groups
            .iter()
            .map(|g| {
                if g.set == u32::MAX {
                    let h = &self.hdrs[g.hdr as usize];
                    ListRow { header: true, title: h.title.clone(), open: self.header_open(g.hdr), cursor: self.cursor_hdr == Some(g.hdr) }
                } else {
                    ListRow { header: false, title: self.lib.sets()[g.set as usize].title.to_string(), open: false, cursor: false }
                }
            })
            .collect()
    }

    /// Gives the local ranking panel the scores of `d`, best first. The panel shows them only while `d` is selected.
    pub fn set_scores(&mut self, d: DifficultyRef, rows: Vec<ScoreRow>) {
        self.scores = Some((d, rows));
    }

    /// Sets the clock the date groups (Today, Last week, ...) measure from, in milliseconds since 1970. It starts at the
    /// system time.
    pub fn set_now_ms(&mut self, now_ms: i64) {
        self.now_ms = now_ms;
        self.refilter(false);
    }

    pub fn options(&self) -> &PlayOptions {
        &self.options
    }

    /// The beatmap options menu (F3 or the Options button) is open.
    pub fn bm_menu_open(&self) -> bool {
        self.bm_menu
    }

    pub fn set_options(&mut self, o: PlayOptions) {
        self.options = o;
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn set_query(&mut self, q: &str) {
        self.query = q.to_string();
        self.refilter(true);
    }

    pub fn sort(&self) -> SortMode {
        self.sort
    }

    pub fn set_sort(&mut self, mode: SortMode, reverse: bool) {
        self.group = GroupMode::None;
        self.sort = mode;
        self.reverse = reverse;
        self.refilter(true);
    }

    /// Sets and difficulties in the filtered list.
    pub fn result_counts(&self) -> (usize, usize) {
        self.counts
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// Current scroll position in pixels (content coordinates).
    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    /// Where the scroll is heading.
    pub fn scroll_target(&self) -> f32 {
        self.target
    }

    // ---- list state ----

    // Difficulty and rank sorting can put two difficulties from the same set in different groups.
    fn position(&self, positions: &[u32], s: u32, di: u16) -> Option<usize> {
        let p = positions[self.model.sets.get(s as usize)?.first as usize + di as usize];
        (p != u32::MAX).then_some(p as usize)
    }

    fn index_rows(model: &Model, rows: &[Group], pool: &[u16], positions: &mut [u32]) {
        positions.fill(u32::MAX);
        for (i, g) in rows.iter().enumerate().filter(|(_, g)| g.set != u32::MAX) {
            let first = model.sets[g.set as usize].first as usize;
            for &di in &pool[g.start as usize..g.start as usize + g.len as usize] {
                positions[first + di as usize] = i as u32;
            }
        }
    }

    fn in_list(&self, s: u32, di: u16) -> bool {
        if self.model.unlisted {
            return self.lib.sets().get(s as usize).is_some_and(|set| (di as usize) < set.difficulties.len());
        }
        self.position(&self.full_pos, s, di).is_some()
    }

    pub fn set_local_ranks(&mut self, ranks: &HashMap<String, String>) {
        use crate::model::RANKS;
        for (info, d) in self.model.diffs.iter_mut().zip(self.lib.sets().iter().flat_map(|s| s.difficulties.iter())) {
            info.rank = d.md5.as_ref().and_then(|m| m.with_str(|m| {
                if m.bytes().any(|b| b.is_ascii_uppercase()) { ranks.get(&m.to_ascii_lowercase()) } else { ranks.get(m) }
            }))
                .and_then(|rank| RANKS.iter().position(|&r| r == rank)).unwrap_or(RANKS.len() - 1);
        }
        if self.sort == SortMode::Rank || self.group == GroupMode::Rank {
            self.refilter(true);
        }
    }

    pub(crate) fn is_header(&self, gi: usize) -> bool {
        self.groups[gi].set == u32::MAX
    }

    /// Visible row of header `h`.
    pub(crate) fn header_row(&self, h: u32) -> Option<usize> {
        self.groups.iter().position(|g| g.set == u32::MAX && g.hdr == h)
    }

    pub(crate) fn header_open(&self, h: u32) -> bool {
        self.hdrs.get(h as usize).is_some_and(|d| self.open_hdr.as_deref() == Some(d.title.as_str()))
    }

    pub(crate) fn sel_pos(&self) -> Option<usize> {
        let (s, d) = self.sel?;
        self.position(&self.visible_pos, s, d)
    }

    pub(crate) fn lay(&self) -> Lay {
        let sp = self.sel_pos();
        // shortcut: in 03 the hovered pink row and the one below are 130px apart.
        // Recheck the expansion curve when a recording covers the vertical motion.
        let hover = self.slide.iter().filter_map(|(&key, &v)| {
            let i = (key / 64) as usize;
            (key % 64 == 0 && i < self.groups.len() && !self.is_header(i) && sp != Some(i) && sp != Some(i + 1))
                .then(|| (i, slide_value(v)))
        }).max_by(|a, b| a.1.total_cmp(&b.1));
        let mut geo = self.geo;
        let hover = hover.map(|(i, amount)| {
            // In 03 the hovered row starts at 195 vs 197 at rest (31), and its neighbours
            // are a full pitch away on either side. Move the hit regions with the panels.
            geo.gap -= 2.0 * geo.s * amount;
            (i, amount * (geo.diff_h - geo.set_h))
        });
        Lay { geo, n: self.groups.len(), sp, hover, sm: sp.map_or(0, |p| self.groups[p].len as usize) }
    }

    pub(crate) fn group_diffs(&self, g: usize) -> &[u16] {
        let gr = self.groups[g];
        &self.pool[gr.start as usize..gr.start as usize + gr.len as usize]
    }

    fn stars_of(&self, s: u32, di: u16) -> f64 {
        self.model.diff(s, di).stars.unwrap_or(0.0)
    }

    /// The header title of the selected set, when the list is grouped.
    fn sel_header_title(&self) -> Option<String> {
        let (s, d) = self.sel?;
        let p = self.position(&self.full_pos, s, d)?;
        let h = self.full[p].hdr;
        self.hdrs.get(h as usize).map(|d| d.title.clone())
    }

    /// Open the containing group for an explicit selection.
    fn open_sel_header(&mut self) {
        if self.group != GroupMode::None
            && let Some(t) = self.sel_header_title()
        {
            self.open_hdr = Some(t);
        }
        self.apply_visible();
    }

    /// Builds the drawn rows from the filtered ones: closed groups lose their sets.
    fn apply_visible(&mut self) {
        self.groups.clear();
        if self.group == GroupMode::None {
            self.groups.extend_from_slice(&self.full);
        } else {
            let open = self.open_hdr.as_ref().and_then(|t| self.hdrs.iter().position(|h| &h.title == t)).map(|i| i as u32);
            for g in &self.full {
                if g.set == u32::MAX || Some(g.hdr) == open {
                    self.groups.push(*g);
                }
            }
        }
        Self::index_rows(&self.model, &self.groups, &self.pool, &mut self.visible_pos);
    }

    /// Filters and sorts again. With `snap` the scroll jumps to keep the selection in view.
    fn refilter(&mut self, snap: bool) {
        if self.model.unlisted {
            self.sel = self.sel.or(self.model.start);
            return;
        }
        self.slide.clear();
        self.crit = filter::parse(&self.query);
        let mut full = std::mem::take(&mut self.full);
        let mut pool = std::mem::take(&mut self.pool);
        let mut pending = std::mem::take(&mut self.pending);
        let mut hdrs = std::mem::take(&mut self.hdrs);
        let sets = self.model.build_groups(
            &self.crit,
            self.sort,
            self.reverse,
            dref,
            &self.headers,
            &mut full,
            &mut pool,
            &mut pending,
            self.group,
            self.now_ms,
            &mut hdrs,
        );
        self.counts = (sets, pool.len());
        self.full = full;
        self.pool = pool;
        self.pending = pending;
        self.hdrs = hdrs;
        self.pending_done = 0;
        self.since_refilter = 0.0;
        Self::index_rows(&self.model, &self.full, &self.pool, &mut self.full_pos);
        let old = self.sel;
        // Keep the selection when it is still listed; else the nearest star rating in the first set.
        let keep = old.filter(|(s, d)| self.in_list(*s, *d));
        self.sel = match (keep, old) {
            (Some(k), _) => Some(k),
            (None, old) => {
                let want = old.map(|(s, d)| self.stars_of(s, d)).unwrap_or(0.0);
                let in_same_set = old.and_then(|(s, _)| self.full.iter().position(|g| g.set == s));
                let first_set = self.full.iter().position(|g| g.set != u32::MAX);
                in_same_set.or(first_set).map(|g| self.nearest(self.full[g], want))
            }
        };
        if self.group == GroupMode::None {
            self.open_hdr = None;
            self.cursor_hdr = None;
        } else {
            if self.cursor_hdr.is_some_and(|h| h as usize >= self.hdrs.len()) {
                self.cursor_hdr = None;
            }
            let open_exists = self.open_hdr.as_ref().is_some_and(|t| self.hdrs.iter().any(|h| &h.title == t));
            if keep.is_none() || (!open_exists && self.open_hdr.is_some()) {
                self.open_hdr = self.sel_header_title().or(if open_exists { self.open_hdr.clone() } else { None });
            }
        }
        self.apply_visible();
        if snap {
            self.reveal(true);
            self.scroll = self.target;
        } else {
            self.clamp_scroll();
        }
    }

    /// The difficulty of row `grp` whose stars are closest to `want`.
    fn nearest(&self, grp: Group, want: f64) -> (u32, u16) {
        let diffs = &self.pool[grp.start as usize..grp.start as usize + grp.len as usize];
        let best = diffs
            .iter()
            .copied()
            .min_by(|a, b| (self.stars_of(grp.set, *a) - want).abs().total_cmp(&(self.stars_of(grp.set, *b) - want).abs()))
            .unwrap_or(0);
        (grp.set, best)
    }

    fn clamp_scroll(&mut self) {
        let max = self.lay().max_scroll();
        self.target = self.target.clamp(0.0, max);
        self.scroll = self.scroll.clamp(0.0, max);
    }

    /// Chooses the scroll target that puts the selected row (the header the cursor is on, else the chosen difficulty,
    /// else the set) on the focus line, as stable does. `_centre` is kept from the earlier layout, where a new set was
    /// placed higher than a new difficulty.
    fn reveal(&mut self, _centre: bool) {
        let lay = self.lay();
        if let Some(h) = self.cursor_hdr
            && let Some(gi) = self.header_row(h)
        {
            let c = lay.row_y(Row::Set(gi)) + lay.row_h(Row::Set(gi)) / 2.0;
            self.target = c.clamp(0.0, lay.max_scroll());
            return;
        }
        let Some(p) = lay.sp else {
            self.clamp_scroll();
            return;
        };
        let row = match self.sel.and_then(|(_, d)| self.group_diffs(p).iter().position(|x| *x == d)) {
            Some(k) => Row::Diff(p, k),
            None => Row::Set(p),
        };
        let centre_y = lay.row_y(row) + lay.row_h(row) / 2.0;
        // 20, 21 and 31 settle at y435 regardless of set size. 17 shows one search result at y390.
        let offset = if !self.query.is_empty() && self.counts.0 == 1 {
            56.0
        } else {
            11.0
        };
        self.target = (centre_y + offset * self.geo.s).clamp(0.0, lay.max_scroll());
    }

    /// Changes the selection and keeps the rows on screen where they were: the rows below the old and new open sets
    /// move when one closes and another opens.
    fn set_selection(&mut self, new: Option<(u32, u16)>, centre: bool) {
        self.cursor_hdr = None;
        let before = self.lay();
        let anchor = before.row_at((self.scroll - before.geo.gap).max(0.0) + 0.5).map(|r| match r {
            Row::Set(g) | Row::Diff(g, _) => g,
        });
        let anchor_y = anchor.map(|g| before.set_y(g));
        self.sel = new;
        let after = self.lay();
        if let (Some(g), Some(y0)) = (anchor, anchor_y) {
            let shift = after.set_y(g) - y0;
            self.scroll += shift;
            self.target += shift;
        }
        self.clamp_scroll();
        self.reveal(centre);
    }

    fn select_group(&mut self, g: usize, centre: bool) {
        if g >= self.groups.len() {
            return;
        }
        if self.is_header(g) {
            self.toggle_header(self.groups[g].hdr);
            return;
        }
        let want = self.sel.map(|(s, d)| self.stars_of(s, d)).unwrap_or(0.0);
        let sel = self.nearest(self.groups[g], want);
        self.set_selection(Some(sel), centre);
    }

    /// Opens or closes a group header (stable: one group is open at a time) and puts the cursor on it. The header
    /// stays where it is on screen while the rows around it move.
    fn toggle_header(&mut self, h: u32) {
        let Some(title) = self.hdrs.get(h as usize).map(|d| d.title.clone()) else { return };
        let anchor = self.header_row(h).map(|gi| (gi, self.lay().set_y(gi)));
        self.open_hdr = if self.open_hdr.as_deref() == Some(title.as_str()) { None } else { Some(title) };
        self.cursor_hdr = Some(h);
        self.apply_visible();
        if let (Some((_, y0)), Some(gi)) = (anchor, self.header_row(h)) {
            let shift = self.lay().set_y(gi) - y0;
            self.scroll += shift;
            self.target += shift;
        }
        self.clamp_scroll();
        self.reveal(false);
    }

    fn move_sets(&mut self, delta: isize) {
        if self.groups.is_empty() {
            return;
        }
        let cur = match self.cursor_hdr.and_then(|h| self.header_row(h)) {
            Some(r) => r as isize,
            None => self.sel_pos().unwrap_or(0) as isize,
        };
        let g = (cur + delta).clamp(0, self.groups.len() as isize - 1) as usize;
        if g as isize == cur && (self.cursor_hdr.is_some() || self.sel_pos().is_some()) {
            return;
        }
        if self.is_header(g) {
            self.cursor_hdr = Some(self.groups[g].hdr);
            self.reveal(true);
        } else {
            self.select_group(g, true);
        }
    }

    fn move_diff(&mut self, delta: isize) {
        if let Some(h) = self.cursor_hdr {
            // On a header Right opens the group and Left closes it.
            if (delta > 0) != self.header_open(h) {
                self.toggle_header(h);
            }
            return;
        }
        let (Some(p), Some((s, d))) = (self.sel_pos(), self.sel) else { return };
        let diffs = self.group_diffs(p);
        let k = diffs.iter().position(|x| *x == d).unwrap_or(0) as isize;
        let nk = (k + delta).clamp(0, diffs.len() as isize - 1) as usize;
        let nd = diffs[nk];
        if nd != d {
            self.set_selection(Some((s, nd)), false);
        }
    }

    fn page(&self) -> isize {
        ((self.geo.list.h / self.geo.set_h) as isize - 1).max(1)
    }

    // ---- input ----

    pub fn handle(&mut self, ev: Event) -> Vec<Action> {
        let mut out = Vec::new();
        match ev {
            Event::Text(t) | Event::ImeCommit(t) if self.picker.is_some() => {
                if let Some(picker) = &mut self.picker {
                    picker.name.extend(t.chars().filter(|c| !c.is_control()));
                }
            }
            Event::Wheel(n) if self.picker.is_some() => {
                if let Some(picker) = &mut self.picker {
                    picker.scroll(-n.signum() as isize);
                }
            }
            Event::Text(t) if self.bm_menu => {
                if let Ok(i @ 1..=9) = t.parse::<usize>()
                    && let Some(&item) = self.bm_items().get(i - 1)
                {
                    self.press_bm(item, &mut out);
                }
            }
            Event::ImeCommit(_) | Event::Wheel(_) if self.bm_menu => {}
            Event::Text(t) if self.overlay => {
                match t.as_str() {
                    "1" => self.press_overlay(OvItem::Reset, 0.0),
                    "2" => self.press_overlay(OvItem::Close, 0.0),
                    _ => {}
                }
            }
            Event::Text(t) => {
                let before = self.query.len();
                self.query.extend(t.chars().filter(|c| !c.is_control()));
                if self.query.len() != before {
                    self.query_changed();
                }
            }
            Event::ImePreedit { text, cursor } => self.ime_preedit(text, cursor),
            Event::ImeCommit(t) => {
                // a commit drops the held-back synthetic empty preedit (it is a result, not a cancellation)
                self.ime_pending_empty = false;
                self.ime_composition.clear();
                self.ime_selection = (0, 0);
                let before = self.query.len();
                self.query.extend(t.chars().filter(|c| !c.is_control()));
                if self.query.len() != before {
                    self.query_changed();
                }
            }
            Event::ImeDisabled => {
                self.ime_pending_empty = false;
                self.ime_composition.clear();
                self.ime_selection = (0, 0);
            }
            Event::Key(k) => self.key(k, &mut out),
            Event::Wheel(n) => {
                let max = self.lay().max_scroll();
                self.target = (self.target - n * self.geo.set_h * 1.5).clamp(0.0, max);
            }
            Event::MouseMove { x, y } => self.mouse = Some([x, y]),
            Event::RightClick { x, y } => {
                if !self.overlay && !self.bm_menu && self.dropdown.is_none() {
                    match self.row_at_point(&self.lay(), x, y) {
                        Some(Row::Set(i)) if !self.is_header(i) => self.select_group(i, false),
                        Some(Row::Diff(i, k)) => self.set_selection(Some((self.groups[i].set, self.group_diffs(i)[k])), false),
                        _ => return out,
                    }
                    self.bm_menu = true;
                }
            }
            Event::Click { x, y } => {
                self.mouse = Some([x, y]);
                self.click(x, y, &mut out);
            }
            Event::Resized { width, height } => {
                self.geo = Geo::new(width, height);
                self.reveal(false);
                self.clamp_scroll();
            }
        }
        self.sync(&mut out);
        out
    }

    /// One IME preedit for the search box (the search caret is always at the end, so the composition replaces the
    /// previous one at the end of the query). An empty preedit is held back one step: the window sends one right
    /// before every commit, and only a following non-commit event makes it the cancellation it looks like.
    fn ime_preedit(&mut self, text: String, cursor: Option<(usize, usize)>) {
        if self.overlay || self.bm_menu {
            self.ime_pending_empty = false;
            self.ime_composition.clear();
            self.ime_selection = (0, 0);
            return;
        }
        if text.is_empty() {
            self.ime_pending_empty = true;
            return;
        }
        self.ime_pending_empty = false;
        self.ime_selection = match cursor {
            Some((start, end)) => {
                // winit's cursor bytes are char boundaries; floor anyway so a stray offset cannot panic
                let to_chars = |byte: usize| {
                    let mut byte = byte.min(text.len());
                    while byte > 0 && !text.is_char_boundary(byte) {
                        byte -= 1;
                    }
                    text[..byte].chars().count()
                };
                let start = to_chars(start);
                (start, to_chars(end).max(start))
            }
            None => {
                let n = text.chars().count();
                (n, n)
            }
        };
        self.ime_composition = text;
        self.caret_t = 0.0;
    }

    /// The IME candidate-window rectangle (window pixels) while the search box is the focused text box: on the
    /// song select with no options overlay up. `None` anywhere else (IME then stays disallowed on the window).
    pub fn ime_rect(&self) -> Option<([f32; 2], [f32; 2])> {
        if self.overlay || self.bm_menu {
            return None;
        }
        self.search_caret_rect
    }

    fn query_changed(&mut self) {
        self.caret_t = 0.0;
        self.refilter(true);
    }

    fn key(&mut self, k: Key, out: &mut Vec<Action>) {
        if self.bm_menu {
            match k {
                Key::Escape | Key::F(3) => self.press_bm(BmItem::Cancel, out),
                Key::F(1) => self.press_bm(BmItem::OpenMods, out),
                Key::Enter if self.picker.is_some() => self.press_bm(BmItem::Create, out),
                _ if self.picker.is_some() => {
                    if let Some(picker) = &mut self.picker {
                        match k {
                            Key::Backspace => { picker.name.pop(); }
                            Key::Up => picker.scroll(-1),
                            Key::Down => picker.scroll(1),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
            return;
        }
        match k {
            Key::Up => self.move_sets(-1),
            Key::Down => self.move_sets(1),
            Key::PageUp => self.move_sets(-self.page()),
            Key::PageDown => self.move_sets(self.page()),
            Key::Home => self.move_sets(-(self.groups.len() as isize)),
            Key::End => self.move_sets(self.groups.len() as isize),
            Key::Left => self.move_diff(-1),
            Key::Right => self.move_diff(1),
            Key::Enter => match self.cursor_hdr {
                Some(h) => self.toggle_header(h),
                None => self.play(out),
            },
            Key::Escape if self.overlay => self.overlay = false,
            Key::Escape if self.dropdown.is_some() => self.dropdown = None,
            Key::Escape => {
                if self.query.is_empty() {
                    out.push(Action::Quit);
                } else {
                    self.query.clear();
                    self.query_changed();
                }
            }
            Key::Backspace => {
                if self.query.pop().is_some() {
                    self.query_changed();
                }
            }
            Key::Delete => {
                if !self.query.is_empty() {
                    self.query.clear();
                    self.query_changed();
                }
            }
            Key::Tab => {
                self.group = GroupMode::None;
                self.sort = self.sort.next();
                self.refilter(true);
            }
            Key::F(n) => self.function_key(n),
        }
    }

    fn function_key(&mut self, n: u8) {
        match n {
            // As osu! (stable and lazer's song select footer): F1 mods, F2 random, F3 beatmap options.
            1 => self.overlay = !self.overlay,
            2 => self.random(),
            3 if !self.overlay => { self.dropdown = None; self.bm_menu = true; }
            // Our practice keys (not in osu!): Easy is in the mods screen (F1); F12 speeds up, F11 slows down.
            12 => self.options.step_speed(1),
            4 => self.options.toggle_hard_rock(),
            5 => self.options.toggle_hidden(),
            6 => self.focus = self.focus.next(),
            7 => self.step_focus(-1),
            8 => self.step_focus(1),
            9 => self.options.set(self.focus, None),
            11 => self.options.step_speed(-1),
            10 => {
                self.reverse = !self.reverse;
                self.refilter(true);
            }
            _ => {}
        }
    }

    /// The map's own value of an override, when its `.osu` has been read; else 5.
    pub(crate) fn base_value(&self, o: Override) -> f32 {
        let h = self.selection().and_then(|d| match self.details.get(&d) {
            Some(Some(h)) => Some([h.ar, h.cs, h.od, h.hp]),
            _ => self.headers.get(&d).copied(),
        });
        match (h, o) {
            (Some(h), Override::Ar) if !h[0].is_nan() => h[0],
            (Some(h), Override::Cs) if !h[1].is_nan() => h[1],
            (Some(h), Override::Od) if !h[2].is_nan() => h[2],
            (Some(h), Override::Hp) if !h[3].is_nan() => h[3],
            _ => 5.0,
        }
    }

    fn step_focus(&mut self, steps: i32) {
        let base = self.base_value(self.focus);
        self.options.step_override(self.focus, steps, base);
    }

    fn play(&mut self, out: &mut Vec<Action>) {
        if self.sel_pos().is_none() {
            return;
        }
        if let Some(d) = self.selection() {
            out.push(Action::Play(PlayRequest { difficulty: d, options: self.options }));
        }
    }

    /// The app supplies its merged local collections. Keep the picker tied to this difficulty.
    pub fn manage_collections(&mut self, md5: String, collections: Vec<osu_library::Collection>) {
        self.bm_menu = true;
        self.picker = Some(CollectionPicker { md5, collections, first: 0, name: String::new() });
    }

    pub fn refresh_collections(&mut self, collections: &[osu_library::Collection]) {
        self.model.coll_names = collections.iter().map(|c| c.name.clone()).collect();
        let memberships = Model::memberships(collections);
        for (set, info) in self.lib.sets().iter().zip(&mut self.model.sets) {
            info.coll = set.difficulties.iter().filter_map(|d| d.md5.as_ref()?.with_str(|m| memberships.get(m).copied())).min().unwrap_or(u32::MAX);
        }
        // An open manage picker lists the same collections: refresh it too (its typed name stays).
        if let Some(picker) = &mut self.picker {
            picker.collections = collections.to_vec();
            picker.first = picker.first.min(picker.collections.len().saturating_sub(4));
        }
        if self.group == GroupMode::Collections {
            self.refilter(true);
        }
    }

    pub(crate) fn bm_items(&self) -> Vec<BmItem> {
        use BmItem::*;
        if let Some(picker) = &self.picker {
            (picker.first..picker.collections.len()).take(4).map(Collection).chain([Create, Cancel]).collect()
        } else if self.selection().is_none() {
            vec![ResetPractice, ClearSearch, OpenMods, Cancel]
        } else {
            vec![Manage, ResetPractice, ClearSearch, ClearScoresDisabled, OpenMods, Cancel]
        }
    }

    fn press_bm(&mut self, item: BmItem, out: &mut Vec<Action>) {
        self.bm_menu = false;
        let picker = self.picker.take();
        match item {
            BmItem::ResetPractice => self.options = PlayOptions::default(),
            BmItem::ClearSearch => {
                self.query.clear();
                self.query_changed();
            }
            BmItem::OpenMods => self.overlay = true,
            BmItem::Manage => {
                if let Some(d) = self.selection() {
                    out.push(Action::ManageCollections(d));
                }
            }
            BmItem::Create | BmItem::Collection(_) => {
                if let Some(picker) = picker {
                    if let Some(change) = picker.toggle(item) {
                        out.push(Action::SaveCollection(change));
                    } else {
                        self.picker = Some(picker);
                        self.bm_menu = true;
                    }
                }
            }
            BmItem::ClearScoresDisabled => self.bm_menu = true,
            BmItem::Cancel => {}
        }
    }

    fn click(&mut self, x: f32, y: f32, out: &mut Vec<Action>) {
        let g = self.geo;
        if self.overlay {
            if let Some((item, frac)) = overlay::hit(&g.for_overlay(), x, y) {
                self.press_overlay(item, frac);
            }
            return;
        }
        // An open drop-down list or pop-up takes the click first.
        if let Some(dd) = self.dropdown.take() {
            let n = if dd == Dropdown::Group { GroupMode::ALL.len() } else { SortMode::ALL.len() };
            let bx = if dd == Dropdown::Group { g.group_box() } else { g.sort_box() };
            for i in 0..n {
                if g.dd_item(bx, i).contains(x, y) {
                    match dd {
                        Dropdown::Group => self.set_group(GroupMode::ALL[i]),
                        Dropdown::Sort => {
                            self.group = GroupMode::None;
                            if self.sort == SortMode::ALL[i] {
                                self.reverse = !self.reverse;
                            } else {
                                self.sort = SortMode::ALL[i];
                                self.reverse = false;
                            }
                            self.refilter(true);
                        }
                    }
                    return;
                }
            }
            if bx.contains(x, y) {
                return;
            }
        }
        if self.bm_menu {
            let items = self.bm_items();
            for (i, &item) in items.iter().enumerate() {
                if g.bm_item(i, items.len()).contains(x, y) {
                    self.press_bm(item, out);
                    break;
                }
            }
            return;
        }
        if g.group_box().contains(x, y) {
            self.dropdown = Some(Dropdown::Group);
            return;
        }
        if g.sort_box().contains(x, y) {
            self.dropdown = Some(Dropdown::Sort);
            return;
        }
        if g.options_btn().contains(x, y) {
            self.bm_menu = true;
            return;
        }
        // The group tabs.
        for (i, mode) in GroupMode::TABS.iter().enumerate() {
            if g.tab(i).contains(x, y) {
                self.set_group(*mode);
                return;
            }
        }
        if g.mods_btn().contains(x, y) {
            self.overlay = true;
            return;
        }
        if g.random_btn().contains(x, y) {
            self.random();
            return;
        }
        let (cc, cr) = g.cookie();
        if (x - cc[0]).powi(2) + (y - cc[1]).powi(2) <= cr * cr {
            self.play(out);
            return;
        }
        if g.back_btn().contains(x, y) {
            out.push(Action::Quit);
            return;
        }
        if y < g.list.y || y >= g.bottom_bar_y {
            return;
        }
        let lay = self.lay();
        let cy = y - lay.geo.list.y - lay.geo.gap + self.scroll;
        let Some(row) = lay.row_at(cy) else { return };
        // A panel is only where it is drawn: its left edge bends with the row's height.
        let ry = lay.geo.list.y + lay.geo.gap + lay.row_y(row) - self.scroll;
        let mid = ry + lay.geo.panel_h / 2.0;
        if x < g.panel_x(mid, matches!(row, Row::Set(i) if !self.is_header(i))) + self.wipe.offset() * g.s || cy - lay.row_y(row) > g.panel_h {
            return;
        }
        match row {
            Row::Set(gi) => {
                if self.is_header(gi) || Some(gi) != lay.sp {
                    self.select_group(gi, false);
                }
            }
            Row::Diff(gi, k) => {
                let d = self.group_diffs(gi)[k];
                let set = self.groups[gi].set;
                if self.sel == Some((set, d)) {
                    self.play(out);
                } else {
                    self.set_selection(Some((set, d)), false);
                }
            }
        }
    }

    fn press_overlay(&mut self, item: OvItem, frac: f32) {
        match item {
            OvItem::Mod(k) => {
                let o = &mut self.options;
                match k {
                    ModKind::Easy => o.toggle_easy(),
                    ModKind::HardRock => o.toggle_hard_rock(),
                    ModKind::Hidden => o.toggle_hidden(),
                    ModKind::Half => set_speed(o, 0.75),
                    ModKind::Double => set_speed(o, 1.5),
                    ModKind::Auto => o.toggle_auto(),
                    ModKind::NoFail => o.toggle_no_fail(),
                    ModKind::SuddenDeath => o.toggle_sudden_death(),
                    ModKind::Flashlight => o.toggle_flashlight(),
                    ModKind::Relax => o.toggle_relax(),
                    ModKind::Autopilot => o.toggle_autopilot(),
                    ModKind::SpunOut => o.toggle_spun_out(),
                    ModKind::ScoreV2 => {}
                }
            }
            OvItem::Slider(st) => self.set_slider(st, frac),
            OvItem::Reset => self.options = PlayOptions::default(),
            OvItem::Close => self.overlay = false,
        }
    }

    /// Sets a practice value from a position along its slider (0..1).
    fn set_slider(&mut self, st: Stepper, frac: f32) {
        match st {
            Stepper::Speed => {
                let v = crate::options::SPEED_MIN + (crate::options::SPEED_MAX - crate::options::SPEED_MIN) * frac as f64;
                let steps = ((v - self.options.speed) / crate::options::SPEED_STEP).round() as i32;
                self.options.step_speed(steps);
            }
            Stepper::Diff(o) => self.options.set(o, Some(frac * 10.0)),
        }
    }

    pub fn group(&self) -> GroupMode {
        self.group
    }

    /// Enter a group with its headers collapsed, retaining the current preview (18, 19).
    pub fn set_group(&mut self, g: GroupMode) {
        self.group = g;
        self.open_hdr = None;
        self.cursor_hdr = None;
        if let Some(sort) = g.order() {
            self.sort = sort;
            self.reverse = false;
        }
        self.refilter(true);
        if g != GroupMode::None {
            self.cursor_hdr = self.sel_header_title().and_then(|t| self.hdrs.iter().position(|h| h.title == t)).map(|i| i as u32);
            self.open_hdr = None;
            self.apply_visible();
            // The short collapsed list rests centred in the play area, independent of the highlighted header.
            let lay = self.lay();
            if lay.content_h() <= self.geo.list.h {
                self.target = (lay.content_h() / 2.0 + 46.0 * self.geo.s).clamp(0.0, lay.max_scroll());
            } else {
                self.reveal(true);
            }
            self.scroll = self.target;
        }
    }

    /// A random set of the list (stable's Random button), with the difficulty nearest to the star rating chosen now.
    fn random(&mut self) {
        let n_sets = self.full.iter().filter(|g| g.set != u32::MAX).count();
        if n_sets == 0 {
            return;
        }
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos() as u64);
        let k = ((self.rng ^ t.wrapping_mul(0x9E37_79B9)) % n_sets as u64) as usize;
        let Some(grp) = self.full.iter().filter(|g| g.set != u32::MAX).nth(k).copied() else { return };
        if self.group != GroupMode::None {
            self.open_hdr = self.hdrs.get(grp.hdr as usize).map(|h| h.title.clone());
            self.apply_visible();
        }
        if let Some(g) = self.position(&self.visible_pos, grp.set, self.pool[grp.start as usize]) {
            self.select_group(g, true);
        }
    }

    // ---- time ----

    /// Advances smooth scrolling and the caret, reads the selected map's details once it rests, and works on any
    /// AR/CS/OD/HP filter for at most about 2 ms. Returns actions when the filter work changed the selection.
    pub fn update(&mut self, dt: f32) -> Vec<Action> {
        let dt = dt.clamp(0.0, 0.25);
        self.caret_t += dt;
        self.back_t += dt;
        self.wipe.advance(dt);
        self.images.begin_frame(dt);
        let to = if self.overlay { 1.0 } else { 0.0 };
        self.overlay_t += (to - self.overlay_t) * (1.0 - (-dt * 18.0).exp());
        if (to - self.overlay_t).abs() < 0.01 {
            self.overlay_t = to;
        }
        self.update_slides(dt);
        let k = 1.0 - (-dt * SCROLL_RATE).exp();
        self.scroll += (self.target - self.scroll) * k;
        if (self.target - self.scroll).abs() < 0.3 {
            self.scroll = self.target;
        }
        self.sel_age += dt;
        if self.sel_age >= DETAIL_DELAY
            && let Some(d) = self.selection()
        {
            self.load_detail(d);
        }
        self.scan_headers(dt);
        self.refresh_stars(dt);
        let mut out = Vec::new();
        self.sync(&mut out);
        out
    }

    /// Eases each row's slide towards 1 under the mouse and 0 elsewhere.
    fn update_slides(&mut self, dt: f32) {
        let lay = self.lay();
        let hover = if self.overlay || self.bm_menu || self.dropdown.is_some() { None } else { self.mouse.and_then(|[x, y]| self.row_at_point(&lay, x, y)) };
        if let Some(r) = hover {
            self.slide.entry(row_key(r)).or_insert([0.0; 2]);
        }
        let hk = hover.map(row_key);
        let (kf, ks) = (1.0 - (-dt * SLIDE_FAST_RATE).exp(), 1.0 - (-dt * SLIDE_SLOW_RATE).exp());
        self.slide.retain(|key, v| {
            let to = if Some(*key) == hk { 1.0 } else { 0.0 };
            v[0] += (to - v[0]) * kf;
            v[1] += (to - v[1]) * ks;
            slide_value(*v) > 0.004 || to > 0.0
        });
    }

    fn load_detail(&mut self, d: DifficultyRef) {
        if self.details.contains_key(&d) {
            return;
        }
        let h = self.lib.read_osu(d).ok().map(|b| parse_header(&b, true));
        if let Some(h) = h {
            self.headers.entry(d).or_insert([h.ar, h.cs, h.od, h.hp]);
        }
        self.details.insert(d, h);
    }

    /// Takes star ratings worked out after the library was opened (from `osu_library::StarWorker::drain`): the text,
    /// the star display, the star sort and the star filter use them from now on. An update whose md5 no longer
    /// matches the library is skipped. The list is sorted again at most about once a second. Returns how many were taken.
    pub fn apply_stars(&mut self, updates: &[osu_library::StarUpdate]) -> usize {
        let mut n = 0;
        for u in updates {
            let Some((_, d)) = self.lib.difficulty(u.at) else { continue };
            if d.md5.as_ref().is_none_or(|m| *m != *u.md5) {
                continue;
            }
            if !self.model.unlisted {
                self.model.set_stars(u.at.set.0 as u32, u.at.index as u16, u.stars);
            }
            n += 1;
        }
        if n > 0 && !self.stars_dirty {
            self.stars_dirty = true;
            self.stars_wait = 0.0;
        }
        n
    }

    /// Sorts the list again once star ratings have arrived and a second has passed since the first.
    fn refresh_stars(&mut self, dt: f32) {
        if !self.stars_dirty {
            return;
        }
        self.stars_wait += dt;
        if self.stars_wait >= 1.0 {
            self.stars_dirty = false;
            self.refilter(false);
        }
    }

    /// Reads headers of difficulties waiting on an AR/CS/OD/HP filter.
    fn scan_headers(&mut self, dt: f32) {
        self.since_refilter += dt;
        if self.pending_done >= self.pending.len() {
            return;
        }
        let start = Instant::now();
        let mut read = 0usize;
        while self.pending_done < self.pending.len() && start.elapsed().as_secs_f64() * 1000.0 < SCAN_BUDGET_MS {
            let d = self.pending[self.pending_done];
            self.pending_done += 1;
            let v = match self.lib.read_osu(d) {
                Ok(b) => {
                    let h = parse_header(&b, false);
                    [h.ar, h.cs, h.od, h.hp]
                }
                Err(_) => [f32::NAN; 4],
            };
            self.headers.insert(d, v);
            read += 1;
        }
        let finished = self.pending_done >= self.pending.len();
        if read > 0 && (finished || self.since_refilter > 0.25) {
            self.refilter(false);
        }
    }

    /// Difficulties still waiting for their `.osu` to be read for an AR/CS/OD/HP filter.
    pub fn scanning(&self) -> usize {
        self.pending.len().saturating_sub(self.pending_done)
    }

    fn sync(&mut self, out: &mut Vec<Action>) {
        if self.sel != self.reported {
            if let Some((s, d)) = self.sel {
                out.push(Action::SelectionChanged(Selection {
                    difficulty: dref(s, d),
                    set_changed: self.reported.map(|r| r.0) != Some(s),
                }));
            }
            self.reported = self.sel;
            self.sel_age = 0.0;
        }
    }
}

pub(crate) struct CollectionPicker {
    pub md5: String,
    pub collections: Vec<osu_library::Collection>,
    first: usize,
    pub name: String,
}

impl CollectionPicker {
    fn scroll(&mut self, delta: isize) {
        self.first = self.first.saturating_add_signed(delta).min(self.collections.len().saturating_sub(4));
    }

    fn toggle(&self, item: BmItem) -> Option<osu_library::Collection> {
        let mut c = match item {
            BmItem::Collection(i) => self.collections.get(i)?.clone(),
            BmItem::Create => {
                let name = self.name.trim();
                if name.is_empty() || self.collections.iter().any(|c| c.name.eq_ignore_ascii_case(name)) {
                    return None;
                }
                let id = format!("stable-{:016x}", session_seed());
                osu_library::Collection { id, name: name.to_owned(), md5s: Vec::new() }
            }
            _ => return None,
        };
        if c.md5s.contains(&self.md5) {
            c.md5s.retain(|m| m != &self.md5);
        } else {
            c.md5s.push(self.md5.clone());
        }
        Some(c)
    }
}

#[derive(Clone, Copy)]
pub(crate) enum BmItem {
    ResetPractice,
    ClearSearch,
    OpenMods,
    Manage,
    Create,
    Collection(usize),
    /// Stable's "Clear local scores", drawn greyed out and inert: players cannot clear scores in osu-rs
    /// (user decision 2026-12-14); the slot keeps stable's six-button layout.
    ClearScoresDisabled,
    Cancel,
}

/// Sets the speed to `to`, or back to 1 when it already is `to` (the Half and Double icons of stable).
fn set_speed(o: &mut PlayOptions, to: f64) {
    let target = if (o.speed - to).abs() < 1e-9 { 1.0 } else { to };
    o.step_speed(((target - o.speed) / crate::options::SPEED_STEP).round() as i32);
}

/// A seed that differs every session (lazer's `RNG` is a time-seeded `Random`).
fn session_seed() -> u64 {
    let ns = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    // splitmix64 of the clock, never 0 (xorshift stays at 0)
    let mut z = ns.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (z ^ (z >> 31)) | 1
}

