//! lazer's `BeatmapListingOverlay`: the header, the search box and the status row, a scrolling grid of beatmap cards with their cover
//! pictures, and each card's download button with its progress bar. Headless: it holds no network and no files; the host feeds it
//! results (`set_page`), pictures (`set_cover`) and download states (`set_card_state`) and takes the player's requests (`take_events`).
//!
//! lazer: osu.Game/Overlays/BeatmapListingOverlay.cs, BeatmapListing/{BeatmapListingHeader, BeatmapListingSearchControl,
//! BeatmapSearchFilterRow, FilterTabItem, BeatmapListingFilterControl}.cs, Beatmaps/Drawables/Cards/{BeatmapCard, BeatmapCardNormal,
//! BeatmapCardContent, BeatmapCardThumbnail, BeatmapCardDownloadProgressBar, BeatmapCardExtraInfoRow, DifficultySpectrumDisplay}.cs,
//! Statistics/*.cs, Buttons/{BeatmapCardIconButton, DownloadButton}.cs, Beatmaps/Drawables/BeatmapSetOnlineStatusPill.cs
//! osu-framework: the 345 x 80 card, the `FillFlowContainer` grid (`Spacing` 10, `Margin.Top` 15) and the fetch-on-scroll of `Update`.
//!
//! Ported: the 345 x 80 card (cover thumbnail, title, artist, mapper, the status pill and the difficulty spectrum, the play count,
//! favourite count and date shown on hover, the download button, the download progress bar in the highlight colour and, while the
//! archive is imported, in yellow), the grid and its paging by scrolling, the search box, the status row, the not-found message.
//!
//! shortcut: lazer's listing has filter rows for genre, language, extra, played, ranks and explicit content, a sort tab control and the
//! card size tabs; the mirror serves none of them (it has no such parameters), so only the status row is here, and results come
//! newest first as the mirror gives them. The "Leaderboard" status is left out (the mirror takes one status at a time). The cards are
//! always the Normal size; the expanding difficulty list, the preview play button, the favourite button, the video and storyboard
//! pills, the hype, nomination and spotlight badges and the context menu need osu!web data or an account and are not built. A click
//! on a card's body does nothing (lazer opens the beatmap set overlay); the download button downloads. The failed state is a red line on
//! the card (lazer shows a notification toast). The header has the title and description of `BeatmapListingTitle` without its icon and
//! the cover of the first result behind the search control. The search words are sent 300 ms after the last key (lazer: 200 ms).
//! The prompt, the not-found line and the "by" lines are the English texts of osu!web (LEAD: the localisation files are not in the source tree).

use crate::colour::from_hex;
use crate::hover::{add_hover_sounds, HoverSampleSet, LastHoverPlayback};
use crate::hud::util::col;
use crate::results::scroll::Scroll;
use crate::report::Pending;
use crate::text_box_view::{TextBoxCfg, TextBoxView};
use crate::text_edit::{EditKey, KeyMods};
use crate::song_select::theme::{for_star_difficulty, OverlayColourProvider};
use crate::song_select::ui::{fill_box, font, named, text};
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// `BeatmapCard.WIDTH`, `BeatmapCardNormal.HEIGHT`, `BeatmapCard.CORNER_RADIUS`, `BeatmapCard.TRANSITION_DURATION`
pub const CARD_WIDTH: f32 = 345.0;
pub const CARD_HEIGHT: f32 = 80.0;
const CORNER_RADIUS: f32 = 8.0;
const TRANSITION: f64 = 360.0;
/// `OverlayContainer` fade
const FADE_MS: f64 = 250.0;
/// `BeatmapListingOverlay.time_between_fetches`
const TIME_BETWEEN_FETCHES: f64 = 500.0;
/// `pagination_scroll_distance`
const PAGINATION_SCROLL_DISTANCE: f64 = 500.0;
/// the pause between the last key and the search
const SEARCH_DELAY_MS: f64 = 300.0;
/// the covers kept in memory (a registered picture stays registered): past this the oldest cards show no picture
pub const MAX_COVERS: usize = 400;

/// The status filters, in the order of `osu_mirror::StatusFilter::ALL` (the host maps the index).
pub const STATUS_LABELS: [&str; 6] = ["Any", "Ranked", "Qualified", "Loved", "Pending", "Graveyard"];

/// The glyphs the overlay draws (FontAwesome solid, as lazer's `SpriteIcon`s).
#[derive(Clone, Default)]
pub struct ListingGlyphs {
    pub search: Option<Texture>,
    /// `FontAwesome.Solid.Download`
    pub download: Option<Texture>,
    /// `FontAwesome.Solid.Check`
    pub check: Option<Texture>,
    /// `FontAwesome.Solid.Play`
    pub play: Option<Texture>,
    /// `FontAwesome.Solid.Heart`
    pub heart: Option<Texture>,
    /// `FontAwesome.Regular.CalendarAlt`
    pub calendar: Option<Texture>,
}

/// What one card shows (a `APIBeatmapSet` as far as the card reads it).
#[derive(Clone, Debug, PartialEq)]
pub struct ListingCard {
    pub id: u64,
    pub title: String,
    pub artist: String,
    pub creator: String,
    /// osu!web's status word (`ranked`, `loved`, `graveyard`, ...)
    pub status: String,
    pub play_count: u64,
    pub favourites: u64,
    /// `yyyy-MM-dd`
    pub date: String,
    /// the star rating of each osu!standard difficulty (the spectrum)
    pub stars: Vec<f64>,
}

/// lazer: `DownloadState` of the card's `BeatmapDownloadTracker`.
#[derive(Clone, Debug, PartialEq)]
pub enum CardState {
    /// `NotDownloaded`
    Idle,
    /// `Downloading` with its progress 0 to 1
    Downloading(f32),
    /// `Importing`
    Importing,
    /// `LocallyAvailable`
    Done,
    /// a download that ended in an error, with the line to show
    Failed(String),
}

/// What the player asked of the host.
#[derive(Clone, Debug, PartialEq)]
pub enum ListingEvent {
    /// a search to run: the words and the index into [`STATUS_LABELS`]
    Search { text: String, status: usize },
    /// the player scrolled near the end: the next page (`FetchNextPage`)
    NextPage,
    /// the download button of a card that is not downloaded
    Download(u64),
    /// the button of a card that is in the library (`GoToBeatmapButton`: `PresentBeatmap`)
    Present(u64),
}

#[derive(Default)]
struct Shared {
    events: RefCell<Vec<ListingEvent>>,
    status: Cell<usize>,
    /// the status the tab row was drawn for
    tabs_drawn: Cell<usize>,
}

struct CardNodes {
    id: u64,
    root: NodeId,
    cover: NodeId,
    cover_placeholder: NodeId,
    dim: NodeId,
    mapped_by: NodeId,
    stats: NodeId,
    button: NodeId,
    button_icon: NodeId,
    idle_row: NodeId,
    note: NodeId,
    progress_wrap: NodeId,
    progress_fill: NodeId,
    state: Rc<RefCell<CardState>>,
    has_cover: bool,
}

struct Tab {
    text: NodeId,
}

pub struct BeatmapListingOverlay {
    pub root: NodeId,
    scroll: Scroll,
    shared: Rc<Shared>,
    p: OverlayColourProvider,
    glyphs: ListingGlyphs,
    playback: LastHoverPlayback,
    results: NodeId,
    cards_flow: NodeId,
    message: NodeId,
    loading_text: NodeId,
    search: Rc<RefCell<TextBoxView>>,
    search_pending: Pending,
    tabs: Vec<Tab>,
    cards: Vec<CardNodes>,
    search_due: Option<f64>,
    searched_once: bool,
    shown: bool,
    more: bool,
    loading: bool,
    last_fetch: f64,
    now: f64,
}

fn pad(top: f32, right: f32, bottom: f32, left: f32) -> MarginPadding {
    MarginPadding { top, right, bottom, left }
}

fn hex(s: &str) -> Color4 {
    from_hex(s)
}

fn anchor_origin(tree: &mut Tree, n: NodeId, a: Anchor) -> NodeId {
    tree.set_anchor(n, a);
    tree.set_origin(n, a);
    n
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

/// `OsuColour.ForBeatmapSetOnlineStatus`
fn status_colour(status: &str) -> Color4 {
    match status {
        "ranked" | "approved" => hex("b3ff66"),
        "loved" => hex("ff66ab"),
        "qualified" => hex("66ccff"),
        "pending" => hex("ffd966"),
        "wip" => hex("ff9966"),
        "graveyard" => Color4::new(0.0, 0.0, 0.0, 1.0),
        _ => hex("8b4513"),
    }
}

/// `LocalisableString` of `Count.ToLocalisableString("N0")`: thousands separators.
fn n0(v: u64) -> String {
    let s = v.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn label(status: &str) -> String {
    status.to_uppercase()
}

impl BeatmapListingOverlay {
    /// Builds the overlay under `parent` (a container the size of the window, below the toolbar), hidden.
    pub fn new(tree: &mut Tree, input: &mut InputManager, parent: NodeId, glyphs: ListingGlyphs, playback: LastHoverPlayback) -> BeatmapListingOverlay {
        // lazer: BeatmapListingOverlay: `OverlayColourScheme.Blue`
        let p = OverlayColourProvider::BLUE;
        let shared = Rc::new(Shared::default());
        let root = named(tree, parent, "BeatmapListingOverlay");
        rel(tree, root, Axes::BOTH);
        tree.set_alpha(root, 0.0);
        // `BackgroundColour => ColourProvider.Background6`
        let bg = fill_box(tree, root);
        tree.set_colour(bg, col(p.background6()));
        // the whole overlay takes the pointer (the dismiss area of an `OnlineOverlay`)
        tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        input.set_handler(root, Box::new(|_t, _c, ev| matches!(ev.kind, EventKind::Scroll { .. } | EventKind::MouseDown { .. } | EventKind::Click { .. })));

        let scroll = Scroll::new(tree, input, root, "OnlineOverlayScrollFlow", false);
        rel(tree, scroll.root, Axes::BOTH);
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
        let page = tree.add(scroll.content, Kind::FillFlow);
        tree.set_type_name(page, "FillFlowContainer");
        tree.set_relative_size_axes(page, Axes::X);
        tree.set_width(page, 1.0);
        tree.set_auto_size_axes(page, Axes::Y);
        tree.set_direction(page, FillDirection::Vertical);

        // ---- the header: `OverlayHeader` with `BeatmapListingTitle` ----
        let header = named(tree, page, "BeatmapListingHeader");
        tree.set_relative_size_axes(header, Axes::X);
        tree.set_width(header, 1.0);
        tree.set_height(header, 70.0);
        let hb = fill_box(tree, header);
        tree.set_colour(hb, col(p.background5()));
        let title_flow = tree.add(header, Kind::FillFlow);
        tree.set_direction(title_flow, FillDirection::Horizontal);
        tree.set_auto_size_axes(title_flow, Axes::BOTH);
        tree.set_anchor(title_flow, Anchor::CENTRE_LEFT);
        tree.set_origin(title_flow, Anchor::CENTRE_LEFT);
        tree.set_position(title_flow, v2(50.0, 0.0));
        tree.set_spacing(title_flow, v2(10.0, 0.0));
        let title = text(tree, title_flow, "beatmap listing", font(Typeface::TorusAlternate, 30.0, FontWeight::Light));
        tree.set_anchor(title, Anchor::CENTRE_LEFT);
        tree.set_origin(title, Anchor::CENTRE_LEFT);
        let desc = text(tree, title_flow, "browse for new beatmaps", font(Typeface::Torus, 14.0, FontWeight::Regular));
        tree.set_anchor(desc, Anchor::BOTTOM_LEFT);
        tree.set_origin(desc, Anchor::BOTTOM_LEFT);
        tree.set_colour(desc, col(p.light1()));
        tree.set_y(desc, -6.0);

        // ---- the search control ----
        let search = named(tree, page, "BeatmapListingSearchControl");
        tree.set_relative_size_axes(search, Axes::X);
        tree.set_width(search, 1.0);
        tree.set_auto_size_axes(search, Axes::Y);
        let sb = fill_box(tree, search);
        tree.set_colour(sb, col(p.background4()));
        let inner = tree.add(search, Kind::Container);
        tree.set_relative_size_axes(inner, Axes::X);
        tree.set_width(inner, 1.0);
        tree.set_auto_size_axes(inner, Axes::Y);
        // Padding: Vertical 20, Horizontal `WaveOverlayContainer.HORIZONTAL_PADDING`
        tree.set_padding(inner, pad(20.0, 50.0, 20.0, 50.0));
        let col_flow = tree.add(inner, Kind::FillFlow);
        tree.set_relative_size_axes(col_flow, Axes::X);
        tree.set_width(col_flow, 1.0);
        tree.set_auto_size_axes(col_flow, Axes::Y);
        tree.set_direction(col_flow, FillDirection::Vertical);
        tree.set_spacing(col_flow, v2(0.0, 20.0));
        let box_root = tree.add(col_flow, Kind::Container);
        tree.set_relative_size_axes(box_root, Axes::X);
        tree.set_width(box_root, 1.0);
        tree.set_height(box_root, 40.0);
        tree.set_type_name(box_root, "BeatmapSearchTextBox");
        tree.set_masking(box_root, true);
        tree.set_corner_radius(box_root, 5.0);
        // lazer: BeatmapSearchTextBox is a `FocusedTextBox` (an `OsuTextBox` with `HoldFocus`)
        let tb = TextBoxView::build(
            tree,
            box_root,
            TextBoxCfg {
                font: font(Typeface::Torus, 20.0, FontWeight::Regular),
                font_size: 20.0,
                background: p.background5(),
                background_focused: p.background5(),
                selection_colour: p.background1(),
                commit_colour: p.highlight1(),
                placeholder_text: "type in keywords...".to_string(),
                placeholder_font: font(Typeface::Torus, 20.0, FontWeight::Regular),
                placeholder_colour: p.foreground1(),
                placeholder_margin: 0.0,
                placeholder_type: None,
                placeholder_tween: false,
                focused: true,
                text_shear: 0.0,
                caret_start_width: 0.0,
            },
        );
        tree.set_padding(tb.text_container, pad(0.0, 40.0, 0.0, 0.0));
        // the box's mouse handling and focus loss (`TextBox.OnMouseDown` / `OnFocusLost`), as in lazer
        let search_shared = Rc::new(RefCell::new(tb));
        tree.set_input(box_root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        crate::text_box_view::install_mouse_handler(input, box_root, search_shared.clone());
        let icon = osu_ui::icons::add_sprite_icon(tree, box_root, glyphs.search.clone());
        tree.set_size(icon, v2(20.0, 20.0));
        anchor_origin(tree, icon, Anchor::CENTRE_RIGHT);
        tree.set_margin(icon, pad(0.0, 10.0, 0.0, 0.0));
        // the filter rows: Padding Horizontal 10, Spacing 5; one row, the status
        let rows = tree.add(col_flow, Kind::FillFlow);
        tree.set_relative_size_axes(rows, Axes::X);
        tree.set_width(rows, 1.0);
        tree.set_auto_size_axes(rows, Axes::Y);
        tree.set_direction(rows, FillDirection::Vertical);
        tree.set_padding(rows, pad(0.0, 10.0, 0.0, 10.0));
        tree.set_spacing(rows, v2(5.0, 5.0));
        let row = tree.add(rows, Kind::FillFlow);
        tree.set_direction(row, FillDirection::Horizontal);
        tree.set_relative_size_axes(row, Axes::X);
        tree.set_width(row, 1.0);
        tree.set_auto_size_axes(row, Axes::Y);
        let head = tree.add(row, Kind::Container);
        tree.set_size(head, v2(100.0, 16.0));
        let head_text = text(tree, head, "Status", font(Typeface::Torus, 13.0, FontWeight::Regular));
        let _ = head_text;
        let tab_flow = tree.add(row, Kind::FillFlow);
        tree.set_direction(tab_flow, FillDirection::Horizontal);
        tree.set_auto_size_axes(tab_flow, Axes::BOTH);
        tree.set_spacing(tab_flow, v2(10.0, 0.0));
        let mut tabs = Vec::new();
        for (i, name) in STATUS_LABELS.iter().enumerate() {
            let item = tree.add(tab_flow, Kind::Container);
            tree.set_auto_size_axes(item, Axes::BOTH);
            let t = text(tree, item, name, font(Typeface::Torus, 13.0, FontWeight::Regular));
            tree.set_colour(t, col(p.light2()));
            tree.set_input(item, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
            let enabled = Rc::new(Cell::new(true));
            add_hover_sounds(tree, input, item, HoverSampleSet::TabSelect, false, playback.clone(), enabled);
            let s = shared.clone();
            let (light2, content1) = (p.light2(), p.content1());
            input.set_handler(
                item,
                Box::new(move |tree, _ctx, ev| match &ev.kind {
                    EventKind::Click { button: MouseButton::Left, .. } => {
                        if s.status.get() != i {
                            s.status.set(i);
                            s.events.borrow_mut().push(ListingEvent::Search { text: String::new(), status: i });
                        }
                        true
                    }
                    EventKind::Hover => {
                        let active = s.status.get() == i;
                        let c = lighten(if active { content1 } else { light2 }, 0.2);
                        tree.apply_op(t, Op::FadeColour { colour: col(c), duration: 200.0, easing: Easing::OutQuint });
                        true
                    }
                    EventKind::HoverLost => {
                        let active = s.status.get() == i;
                        tree.apply_op(t, Op::FadeColour { colour: col(if active { content1 } else { light2 }), duration: 200.0, easing: Easing::OutQuint });
                        true
                    }
                    _ => false,
                }),
            );
            tabs.push(Tab { text: t });
        }

        // ---- the results area: `Background5`, padded 20 ----
        let results = tree.add(page, Kind::Container);
        tree.set_type_name(results, "Container");
        tree.set_relative_size_axes(results, Axes::X);
        tree.set_width(results, 1.0);
        tree.set_auto_size_axes(results, Axes::Y);
        let rb = fill_box(tree, results);
        tree.set_colour(rb, col(p.background5()));
        let panel_target = tree.add(results, Kind::Container);
        tree.set_relative_size_axes(panel_target, Axes::X);
        tree.set_width(panel_target, 1.0);
        tree.set_auto_size_axes(panel_target, Axes::Y);
        tree.set_masking(panel_target, true);
        tree.set_padding(panel_target, pad(0.0, 20.0, 0.0, 20.0));
        // the card flow: `Spacing` 10, `Margin.Top` 15, `Margin.Bottom` `ExpandedContentScrollContainer.HEIGHT + 20`
        let cards_flow = tree.add(panel_target, Kind::FillFlow);
        tree.set_type_name(cards_flow, "ReverseChildIDFillFlowContainer`1");
        tree.set_relative_size_axes(cards_flow, Axes::X);
        tree.set_width(cards_flow, 1.0);
        tree.set_auto_size_axes(cards_flow, Axes::Y);
        tree.set_direction(cards_flow, FillDirection::Full);
        tree.set_spacing(cards_flow, v2(10.0, 10.0));
        tree.set_margin(cards_flow, pad(15.0, 0.0, 70.0, 0.0));
        // not found / error line, loading line (over the cards' place)
        let message = text(tree, panel_target, "", font(Typeface::Torus, 16.0, FontWeight::Regular));
        anchor_origin(tree, message, Anchor::TOP_CENTRE);
        tree.set_y(message, 100.0);
        tree.set_alpha(message, 0.0);
        let loading_text = text(tree, panel_target, "Loading...", font(Typeface::Torus, 16.0, FontWeight::Regular));
        anchor_origin(tree, loading_text, Anchor::TOP_CENTRE);
        tree.set_y(loading_text, 100.0);
        tree.set_colour(loading_text, col(p.light2()));
        tree.set_alpha(loading_text, 0.0);

        let mut me = BeatmapListingOverlay {
            root,
            scroll,
            shared,
            p,
            glyphs,
            playback,
            results,
            cards_flow,
            message,
            loading_text,
            search: search_shared,
            search_pending: Pending::default(),
            tabs,
            cards: Vec::new(),
            search_due: None,
            searched_once: false,
            shown: false,
            more: false,
            loading: false,
            last_fetch: 0.0,
            now: 0.0,
        };
        me.scroll.set_scrollbar_visible(true);
        me.draw_tabs(tree);
        me
    }

    // ---- visibility ----

    pub fn is_shown(&self) -> bool {
        self.shown
    }

    /// Shown, or still fading out: drawn.
    pub fn is_visible(&self, tree: &Tree) -> bool {
        self.shown || tree.node(self.root).alpha > 0.001
    }

    /// `OverlayContainer.PopIn`: fades in; the first time it opens it asks for the first page.
    pub fn show(&mut self, tree: &mut Tree) {
        if self.shown {
            return;
        }
        self.shown = true;
        tree.apply_op(self.root, Op::FadeIn { duration: crate::fast_mode::duration(FADE_MS), easing: Easing::OutQuint });
        if !self.searched_once {
            self.search_due = Some(self.now);
        }
    }

    pub fn hide(&mut self, tree: &mut Tree) {
        if !self.shown {
            return;
        }
        self.shown = false;
        tree.apply_op(self.root, Op::FadeOut { duration: crate::fast_mode::duration(FADE_MS), easing: Easing::OutQuint });
    }

    // ---- the search box ----

    /// Typed text goes to the search box (`FocusedTextBox`).
    pub fn type_text(&mut self, tree: &mut Tree, s: &str) {
        let s: String = s.chars().filter(|c| !c.is_control()).collect();
        self.search.borrow_mut().set_clock(self.now);
        if self.search.borrow_mut().insert(tree, &s, &mut self.search_pending) {
            self.text_changed(tree);
        }
    }

    /// One IME event for the search box (`FocusedTextBox`'s composition/result callbacks).
    pub fn ime(&mut self, tree: &mut Tree, event: &ImeEvent) {
        self.search.borrow_mut().set_clock(self.now);
        let before = self.search.borrow().text().to_string();
        self.search.borrow_mut().ime(tree, event, &mut self.search_pending);
        if self.search.borrow().text() != before {
            self.text_changed(tree);
        }
    }

    /// The IME candidate-window rectangle of the search box, if it has the focus.
    pub fn ime_rect(&self, tree: &Tree) -> Option<(Vec2, Vec2)> {
        if self.shown { self.search.borrow().ime_rect(tree) } else { None }
    }

    pub fn backspace(&mut self, tree: &mut Tree) {
        self.search.borrow_mut().set_clock(self.now);
        let (_, changed) = self.search.borrow_mut().edit_key(tree, EditKey::BackSpace, KeyMods::default(), &mut self.search_pending);
        if changed {
            self.text_changed(tree);
        }
    }

    pub fn search_text(&self) -> String {
        self.search.borrow().text().to_string()
    }

    /// The key samples the search box played since the last call: `(name, frequency)`.
    pub fn take_search_samples(&mut self) -> Vec<(String, f64)> {
        std::mem::take(&mut self.search_pending.0)
            .into_iter()
            .filter(|e| e.kind == "sample")
            .map(|e| (e.event, e.details.iter().find(|(k, _)| k == "frequency").and_then(|(_, v)| v.parse().ok()).unwrap_or(1.0)))
            .collect()
    }

    fn text_changed(&mut self, tree: &mut Tree) {
        self.search_due = Some(self.now + SEARCH_DELAY_MS);
        // `onTypingStarted`: `ScrollFlow.ScrollToStart()`
        self.scroll.scroll_to(tree, 0.0, true);
    }

    /// Sets the status filter from the host (it asks for the search itself).
    pub fn set_status(&mut self, tree: &mut Tree, index: usize) {
        self.shared.status.set(index.min(STATUS_LABELS.len() - 1));
        self.draw_tabs(tree);
    }

    pub fn status(&self) -> usize {
        self.shared.status.get()
    }

    fn draw_tabs(&mut self, tree: &mut Tree) {
        let cur = self.shared.status.get();
        for (i, t) in self.tabs.iter().enumerate() {
            let active = i == cur;
            // FilterTabItem.UpdateState
            tree.set_font(t.text, font(Typeface::Torus, 13.0, if active { FontWeight::Bold } else { FontWeight::Regular }));
            tree.apply_op(t.text, Op::FadeColour { colour: col(if active { self.p.content1() } else { self.p.light2() }), duration: 200.0, easing: Easing::OutQuint });
        }
        self.shared.tabs_drawn.set(cur);
    }

    // ---- results ----

    /// The host is running a search (`onSearchStarted`): the cards dim and "Loading..." shows when there are none.
    pub fn set_loading(&mut self, tree: &mut Tree, loading: bool) {
        self.loading = loading;
        tree.set_alpha(self.loading_text, if loading && self.cards.is_empty() { 1.0 } else { 0.0 });
        tree.apply_op(self.cards_flow, Op::FadeTo { alpha: if loading && !self.cards.is_empty() { 0.5 } else { 1.0 }, duration: 200.0, easing: Easing::OutQuint });
    }

    /// A page of results (`onSearchFinished`). `first` replaces the cards (page 0); otherwise the cards are appended, leaving out the
    /// ones already there. `more`: the page was full, another may follow.
    pub fn set_page(&mut self, tree: &mut Tree, input: &mut InputManager, page: &[ListingCard], first: bool, more: bool) {
        if first {
            self.clear_cards(tree);
            self.scroll.scroll_to(tree, 0.0, false);
        }
        self.more = more;
        self.searched_once = true;
        self.set_loading(tree, false);
        for d in page {
            if self.cards.iter().any(|c| c.id == d.id) {
                continue;
            }
            let c = self.build_card(tree, input, d);
            self.cards.push(c);
        }
        self.last_fetch = self.now;
        if self.cards.is_empty() {
            self.set_message(tree, Some("... nope, nothing here."));
        } else {
            self.set_message(tree, None);
        }
    }

    /// An error line in place of the results (the search failed), or `None` to clear it.
    pub fn set_message(&mut self, tree: &mut Tree, message: Option<&str>) {
        match message {
            Some(m) => {
                tree.set_text(self.message, m);
                tree.apply_op(self.message, Op::FadeIn { duration: 200.0, easing: Easing::OutQuint });
            }
            None => {
                tree.set_alpha(self.message, 0.0);
            }
        }
        // the message sits in the empty results area: give it the height lazer's `NotFoundDrawable` has
        let h = if message.is_some() && self.cards.is_empty() { 250.0 } else { 0.0 };
        tree.set_padding(self.results, pad(0.0, 0.0, h, 0.0));
        if message.is_some() {
            self.searched_once = true;
        }
        self.set_loading(tree, self.loading);
    }

    pub fn card_count(&self) -> usize {
        self.cards.len()
    }

    pub fn card_ids(&self) -> Vec<u64> {
        self.cards.iter().map(|c| c.id).collect()
    }

    /// The node of card `id`.
    pub fn card_node(&self, id: u64) -> Option<NodeId> {
        self.cards.iter().find(|c| c.id == id).map(|c| c.root)
    }

    fn clear_cards(&mut self, tree: &mut Tree) {
        for c in self.cards.drain(..) {
            tree.remove(c.root);
        }
    }

    /// The cover picture of card `id` (`UpdateableOnlineBeatmapSetCover` finished loading).
    pub fn set_cover(&mut self, tree: &mut Tree, id: u64, texture: Texture) {
        let Some(c) = self.cards.iter_mut().find(|c| c.id == id) else { return };
        tree.set_texture(c.cover, Some(texture));
        tree.apply_op(c.cover, Op::FadeIn { duration: 400.0, easing: Easing::OutQuint });
        c.has_cover = true;
    }

    /// The ids of the cards that have no cover yet, in order.
    pub fn cards_without_cover(&self) -> Vec<u64> {
        self.cards.iter().filter(|c| !c.has_cover).map(|c| c.id).collect()
    }

    pub fn card_state(&self, id: u64) -> Option<CardState> {
        self.cards.iter().find(|c| c.id == id).map(|c| c.state.borrow().clone())
    }

    /// The download state of card `id` (`BeatmapDownloadTracker`).
    pub fn set_card_state(&mut self, tree: &mut Tree, id: u64, state: CardState) {
        let Some(c) = self.cards.iter().find(|c| c.id == id) else { return };
        apply_state(tree, c, &self.p, &self.glyphs, &state);
        *c.state.borrow_mut() = state;
    }

    // ---- frames ----

    pub fn take_events(&mut self) -> Vec<ListingEvent> {
        std::mem::take(&mut *self.shared.events.borrow_mut())
    }

    /// Is `screen` over the overlay?
    pub fn contains(&self, tree: &Tree, screen: Vec2) -> bool {
        self.shown && tree.receive_positional_input_at(self.root, screen)
    }

    /// `Update` of the overlay at `now_ms` (the host's clock): the typing delay, the tabs, fetching the next page near the end.
    pub fn update(&mut self, tree: &mut Tree, now_ms: f64) {
        self.now = now_ms;
        if self.shared.status.get() != self.shared.tabs_drawn.get() {
            self.draw_tabs(tree);
        }
        if let Some(due) = self.search_due
            && now_ms >= due
            && self.shown
        {
            self.search_due = None;
            self.searched_once = true;
            self.loading = true;
            self.set_loading(tree, true);
            self.shared.events.borrow_mut().push(ListingEvent::Search { text: self.search.borrow().text().trim().to_string(), status: self.shared.status.get() });
        }
        // `BeatmapListingOverlay.Update`: the next page when scrolled within 500 of the end
        if self.shown
            && self.more
            && !self.loading
            && now_ms - self.last_fetch > TIME_BETWEEN_FETCHES
            && self.scroll.scrollable_extent(tree) > 0.0
            && self.scroll.is_scrolled_to_end(tree, PAGINATION_SCROLL_DISTANCE)
        {
            self.loading = true;
            self.last_fetch = now_ms;
            self.shared.events.borrow_mut().push(ListingEvent::NextPage);
        }
    }

    /// The host's search went out (the next page too): `loading` is on until the answer.
    pub fn update_after_children(&mut self, tree: &mut Tree, elapsed: f64) {
        self.search.borrow_mut().update(tree, self.now);
        self.search.borrow_mut().update_after_children(tree);
        self.scroll.update_after_children(tree, elapsed);
    }

    /// The host fetched a next page or failed to: nothing more to ask until the player scrolls again.
    pub fn page_finished(&mut self, more: bool) {
        self.loading = false;
        self.more = more;
        self.last_fetch = self.now;
    }

    // ---- a card ----

    fn build_card(&mut self, tree: &mut Tree, input: &mut InputManager, d: &ListingCard) -> CardNodes {
        let p = self.p;
        let g = self.glyphs.clone();
        let root = named(tree, self.cards_flow, "BeatmapCardNormal");
        tree.set_size(root, v2(CARD_WIDTH, CARD_HEIGHT));
        // `Anchor = TopCentre, Origin = TopCentre`: the rows of the flow are centred
        anchor_origin(tree, root, Anchor::TOP_CENTRE);
        tree.set_masking(root, true);
        tree.set_corner_radius(root, CORNER_RADIUS);
        tree.set_edge_effect(root, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 10.0, roundness: 0.0, offset: v2(0.0, 1.0), colour: Color4::new(0.0, 0.0, 0.0, 0.25), hollow: false });
        let bg = fill_box(tree, root);
        tree.set_colour(bg, col(p.background2()));
        // thumbnail: 80 x 80, rounded; the content's rounded edge overlaps its right side
        let thumb = named(tree, root, "BeatmapCardThumbnail");
        tree.set_size(thumb, v2(CARD_HEIGHT, CARD_HEIGHT));
        tree.set_masking(thumb, true);
        tree.set_corner_radius(thumb, CORNER_RADIUS);
        let placeholder = fill_box(tree, thumb);
        tree.set_colour(placeholder, col(p.background4()));
        let cover = tree.add(thumb, Kind::Sprite);
        rel(tree, cover, Axes::BOTH);
        tree.set_fill_mode(cover, FillMode::Fill);
        anchor_origin(tree, cover, Anchor::CENTRE);
        tree.set_alpha(cover, 0.0);
        let dim = fill_box(tree, thumb);
        tree.set_colour(dim, col(Color4::new(0.0, 0.0, 0.0, 1.0)));
        tree.set_alpha(dim, 0.0);

        // the content: `X = HEIGHT - CORNER_RADIUS`
        let content_w = CARD_WIDTH - CARD_HEIGHT + CORNER_RADIUS;
        let content = named(tree, root, "CollapsibleButtonContainer");
        tree.set_size(content, v2(content_w, CARD_HEIGHT));
        tree.set_x(content, CARD_HEIGHT - CORNER_RADIUS);
        tree.set_masking(content, true);
        tree.set_corner_radius(content, CORNER_RADIUS);
        let cb = fill_box(tree, content);
        tree.set_colour(cb, col(p.background2()));
        // the text area: left padding for the rounded edge, right padding for the buttons
        let text_w = content_w - 14.0 - 26.0;
        let text_area = tree.add(content, Kind::Container);
        tree.set_position(text_area, v2(14.0, 6.0));
        tree.set_size(text_area, v2(text_w, CARD_HEIGHT - 12.0));
        let title = text(tree, text_area, &d.title, font(Typeface::Torus, 18.0, FontWeight::SemiBold));
        tree.set_truncate(title, true);
        tree.set_max_width(title, text_w);
        let artist = text(tree, text_area, &format!("by {}", d.artist), font(Typeface::Torus, 14.0, FontWeight::SemiBold));
        tree.set_truncate(artist, true);
        tree.set_max_width(artist, text_w);
        tree.set_y(artist, 22.0);
        // "mapped by" in `Content2`, the name in white
        let mapped_by = tree.add(text_area, Kind::FillFlow);
        tree.set_direction(mapped_by, FillDirection::Horizontal);
        tree.set_auto_size_axes(mapped_by, Axes::BOTH);
        tree.set_y(mapped_by, 40.0);
        let mb = text(tree, mapped_by, "mapped by ", font(Typeface::Torus, 11.0, FontWeight::SemiBold));
        tree.set_colour(mb, col(p.content2()));
        tree.set_shadow(mb, false);
        let mn = text(tree, mapped_by, &d.creator, font(Typeface::Torus, 11.0, FontWeight::SemiBold));
        tree.set_shadow(mn, false);
        // statistics, shown on hover over the "mapped by" line: play count, favourites, date
        let stats = tree.add(text_area, Kind::FillFlow);
        tree.set_direction(stats, FillDirection::Horizontal);
        tree.set_auto_size_axes(stats, Axes::BOTH);
        tree.set_spacing(stats, v2(8.0, 0.0));
        tree.set_y(stats, 40.0);
        tree.set_alpha(stats, 0.0);
        for (glyph, s) in [(g.play.clone(), n0(d.play_count)), (g.heart.clone(), n0(d.favourites)), (g.calendar.clone(), d.date.clone())] {
            let item = tree.add(stats, Kind::FillFlow);
            tree.set_direction(item, FillDirection::Horizontal);
            tree.set_auto_size_axes(item, Axes::BOTH);
            tree.set_spacing(item, v2(4.0, 0.0));
            let ic = osu_ui::icons::add_sprite_icon(tree, item, glyph);
            tree.set_size(ic, v2(10.0, 10.0));
            tree.set_anchor(ic, Anchor::CENTRE_LEFT);
            tree.set_origin(ic, Anchor::CENTRE_LEFT);
            tree.set_colour(ic, col(p.content2()));
            let t = text(tree, item, &s, font(Typeface::Torus, 12.0, FontWeight::SemiBold));
            tree.set_anchor(t, Anchor::CENTRE_LEFT);
            tree.set_origin(t, Anchor::CENTRE_LEFT);
            tree.set_shadow(t, false);
        }
        // the bottom row: the status pill and the difficulty spectrum (`BeatmapCardExtraInfoRow`)
        let idle_row = tree.add(text_area, Kind::FillFlow);
        tree.set_direction(idle_row, FillDirection::Horizontal);
        tree.set_auto_size_axes(idle_row, Axes::BOTH);
        tree.set_spacing(idle_row, v2(3.0, 0.0));
        tree.set_anchor(idle_row, Anchor::BOTTOM_LEFT);
        tree.set_origin(idle_row, Anchor::BOTTOM_LEFT);
        let pill = tree.add(idle_row, Kind::Container);
        tree.set_type_name(pill, "BeatmapSetOnlineStatusPill");
        tree.set_masking(pill, true);
        tree.set_corner_radius(pill, 9.0);
        tree.set_auto_size_axes(pill, Axes::BOTH);
        tree.set_anchor(pill, Anchor::CENTRE_LEFT);
        tree.set_origin(pill, Anchor::CENTRE_LEFT);
        let pb = fill_box(tree, pill);
        tree.set_colour(pb, col(status_colour(&d.status)));
        let pt = text(tree, pill, &label(&d.status), font(Typeface::Torus, 13.0, FontWeight::Bold));
        tree.set_margin(pt, pad(1.0, 8.0, 1.0, 8.0));
        tree.set_colour(pt, col(p.background5()));
        tree.set_shadow(pt, false);
        anchor_origin(tree, pt, Anchor::CENTRE);
        let spectrum = tree.add(idle_row, Kind::FillFlow);
        tree.set_direction(spectrum, FillDirection::Horizontal);
        tree.set_auto_size_axes(spectrum, Axes::BOTH);
        tree.set_spacing(spectrum, v2(1.0, 0.0));
        tree.set_anchor(spectrum, Anchor::CENTRE_LEFT);
        tree.set_origin(spectrum, Anchor::CENTRE_LEFT);
        tree.set_margin(spectrum, pad(0.0, 0.0, 0.0, 4.0));
        // lazer: DifficultySpectrumDisplay shows up to 12 difficulties and "+N" for the rest
        for s in d.stars.iter().take(12) {
            let dot = tree.add(spectrum, Kind::Container);
            tree.set_masking(dot, true);
            tree.set_corner_radius(dot, 3.0);
            tree.set_size(dot, v2(6.0, 6.0));
            let b = fill_box(tree, dot);
            tree.set_colour(b, col(for_star_difficulty(*s)));
        }
        if d.stars.len() > 12 {
            let more = text(tree, spectrum, &format!("+{}", d.stars.len() - 12), font(Typeface::Torus, 10.0, FontWeight::Bold));
            tree.set_shadow(more, false);
        }
        // the line that replaces the bottom row after a download (`Done`) or an error (`Failed`)
        let note = text(tree, text_area, "", font(Typeface::Torus, 12.0, FontWeight::SemiBold));
        tree.set_anchor(note, Anchor::BOTTOM_LEFT);
        tree.set_origin(note, Anchor::BOTTOM_LEFT);
        tree.set_truncate(note, true);
        tree.set_max_width(note, text_w);
        tree.set_shadow(note, false);
        tree.set_alpha(note, 0.0);
        // the progress bar: `BeatmapCardDownloadProgressBar`, Height 5, `Background6` behind `Highlight1`
        let progress_wrap = tree.add(text_area, Kind::Container);
        tree.set_relative_size_axes(progress_wrap, Axes::X);
        tree.set_width(progress_wrap, 1.0);
        tree.set_height(progress_wrap, 5.0);
        tree.set_anchor(progress_wrap, Anchor::BOTTOM_LEFT);
        tree.set_origin(progress_wrap, Anchor::BOTTOM_LEFT);
        tree.set_y(progress_wrap, -6.0);
        tree.set_masking(progress_wrap, true);
        tree.set_corner_radius(progress_wrap, 2.5);
        tree.set_alpha(progress_wrap, 0.0);
        let pbg = fill_box(tree, progress_wrap);
        tree.set_colour(pbg, col(p.background6()));
        let progress_fill = tree.add(progress_wrap, Kind::Box);
        tree.set_relative_size_axes(progress_fill, Axes::BOTH);
        tree.set_size(progress_fill, v2(0.0, 1.0));
        tree.set_colour(progress_fill, col(p.highlight1()));

        // the button column on the right, shown on hover (`CollapsibleButtonContainer`)
        let button = named(tree, content, "DownloadButton");
        tree.set_size(button, v2(26.0, CARD_HEIGHT));
        anchor_origin(tree, button, Anchor::TOP_RIGHT);
        tree.set_alpha(button, 0.0);
        let bb = fill_box(tree, button);
        tree.set_colour(bb, col(p.background3()));
        let button_icon = osu_ui::icons::add_sprite_icon(tree, button, g.download.clone());
        tree.set_size(button_icon, v2(14.0, 14.0));
        anchor_origin(tree, button_icon, Anchor::CENTRE);
        tree.set_colour(button_icon, col(p.light1()));

        let state = Rc::new(RefCell::new(CardState::Idle));
        // hover over the card: the thumbnail dims, the details and the buttons show (`UpdateState`)
        let hovered_button = Rc::new(Cell::new(false));
        tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        add_hover_sounds(tree, input, root, HoverSampleSet::Button, false, self.playback.clone(), Rc::new(Cell::new(true)));
        {
            let st = state.clone();
            input.set_handler(
                root,
                Box::new(move |tree, _ctx, ev| {
                    let on = match ev.kind {
                        EventKind::Hover => true,
                        EventKind::HoverLost => false,
                        EventKind::Click { .. } => return true,
                        _ => return false,
                    };
                    let busy = matches!(*st.borrow(), CardState::Downloading(_) | CardState::Importing);
                    tree.apply_op(dim, Op::FadeTo { alpha: if on { 0.6 } else { 0.0 }, duration: TRANSITION, easing: Easing::OutQuint });
                    tree.apply_op(stats, Op::FadeTo { alpha: if on { 1.0 } else { 0.0 }, duration: TRANSITION, easing: Easing::OutQuint });
                    tree.apply_op(mapped_by, Op::FadeTo { alpha: if on { 0.0 } else { 1.0 }, duration: TRANSITION, easing: Easing::OutQuint });
                    tree.apply_op(button, Op::FadeTo { alpha: if on && !busy { 1.0 } else { 0.0 }, duration: TRANSITION, easing: Easing::OutQuint });
                    false
                }),
            );
        }
        // the button: a click downloads (or presents a map that is in the library)
        tree.set_input(button, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        {
            let (st, sh, id, hb) = (state.clone(), self.shared.clone(), d.id, hovered_button.clone());
            let (light1, content1) = (p.light1(), p.content1());
            input.set_handler(
                button,
                Box::new(move |tree, _ctx, ev| match &ev.kind {
                    EventKind::Click { button: MouseButton::Left, .. } => {
                        let cur = st.borrow().clone();
                        match cur {
                            CardState::Idle | CardState::Failed(_) => sh.events.borrow_mut().push(ListingEvent::Download(id)),
                            CardState::Done => sh.events.borrow_mut().push(ListingEvent::Present(id)),
                            CardState::Downloading(_) | CardState::Importing => {}
                        }
                        true
                    }
                    EventKind::Hover => {
                        hb.set(true);
                        tree.apply_op(button_icon, Op::FadeColour { colour: col(content1), duration: 200.0, easing: Easing::OutQuint });
                        false
                    }
                    EventKind::HoverLost => {
                        hb.set(false);
                        tree.apply_op(button_icon, Op::FadeColour { colour: col(light1), duration: 200.0, easing: Easing::OutQuint });
                        false
                    }
                    _ => false,
                }),
            );
        }
        CardNodes { id: d.id, root, cover, cover_placeholder: placeholder, dim, mapped_by, stats, button, button_icon, idle_row, note, progress_wrap, progress_fill, state, has_cover: false }
    }
}

fn lighten(c: Color4, amount: f32) -> Color4 {
    // osu-framework: Color4Extensions.Lighten(amount) = multiply by (amount + 1) and clamp
    let k = amount + 1.0;
    Color4::new((c.r * k).min(1.0), (c.g * k).min(1.0), (c.b * k).min(1.0), c.a)
}

/// `BeatmapCard.UpdateState` and the download button for `state`.
fn apply_state(tree: &mut Tree, c: &CardNodes, p: &OverlayColourProvider, g: &ListingGlyphs, state: &CardState) {
    let busy = matches!(state, CardState::Downloading(_) | CardState::Importing);
    // the idle content fades out while a download runs, the progress bar fades in (`IdleContent.FadeTo`, `DownloadInProgressContent.FadeTo`)
    let row_alpha = if busy || matches!(state, CardState::Done | CardState::Failed(_)) { 0.0 } else { 1.0 };
    tree.apply_op(c.idle_row, Op::FadeTo { alpha: row_alpha, duration: TRANSITION, easing: Easing::OutQuint });
    tree.apply_op(c.progress_wrap, Op::FadeTo { alpha: if busy { 1.0 } else { 0.0 }, duration: TRANSITION, easing: Easing::OutQuint });
    match state {
        CardState::Idle => {
            tree.set_alpha(c.note, 0.0);
            tree.set_texture(c.button_icon, g.download.clone());
        }
        CardState::Downloading(f) => {
            tree.set_colour(c.progress_fill, col(p.highlight1()));
            let f = f.clamp(0.0, 1.0);
            tree.apply_op(c.progress_fill, Op::ResizeWidthTo { width: f, duration: if f > 0.0 { TRANSITION } else { 0.0 }, easing: Easing::OutQuint });
        }
        CardState::Importing => {
            // `foregroundFill.FadeColour(colours.Yellow, ...)`
            tree.apply_op(c.progress_fill, Op::FadeColour { colour: col(hex("ffcc22")), duration: TRANSITION, easing: Easing::OutQuint });
            tree.apply_op(c.progress_fill, Op::ResizeWidthTo { width: 1.0, duration: TRANSITION, easing: Easing::OutQuint });
        }
        CardState::Done => {
            tree.set_text(c.note, "In your library");
            tree.set_colour(c.note, col(hex("b2ff66")));
            tree.apply_op(c.note, Op::FadeTo { alpha: 1.0, duration: TRANSITION, easing: Easing::OutQuint });
            tree.set_texture(c.button_icon, g.check.clone());
        }
        CardState::Failed(why) => {
            tree.set_text(c.note, &format!("Download failed: {why}"));
            tree.set_colour(c.note, col(hex("ff6666")));
            tree.apply_op(c.note, Op::FadeTo { alpha: 1.0, duration: TRANSITION, easing: Easing::OutQuint });
            tree.set_texture(c.button_icon, g.download.clone());
        }
    }
    let _ = (c.mapped_by, c.stats, c.button, c.dim, c.cover_placeholder, c.cover);
}
