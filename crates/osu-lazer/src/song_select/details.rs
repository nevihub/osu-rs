//! `BeatmapDetailsArea`: the local scores area under the title wedge.
//!
//! lazer: osu.Game/Screens/Select/BeatmapDetailsArea.cs, BeatmapDetailsArea.Header.cs, BeatmapDetailsArea.WedgeSelector.cs, BeatmapLeaderboardWedge.cs
//!
//! shortcut: only the Ranking tab with the Local scope is built (the config default of the oracle run); the Details tab (`BeatmapMetadataWedge`: the
//! user rating, the retries and fails graph, the source, tags, genres and the note) needs online data for most of it and is not built, so the tab
//! and scope selection do not switch anything yet. The strip under the selected tab is placed directly instead of moving over 300 ms.
//! The Sort dropdown reorders the rows (`ScoreInfoExtensions.OrderByCriteria`) and a right mouse down on a row opens the score's context menu
//! (`score_menu`): items that need a replay file, the export or the score database are greyed out until the app can do them (`ScoreMenuCaps`).
//! Upgrade the Details tab by porting the wedge for the offline fields (source, tags, genre, language) when a map shows them.

use super::filter_control::{centre, rel, sheared_button, sheared_dropdown, wedge_background, Dropdown, MenuItems};
use super::menu::{context_menu, osu_scroll_container};
use super::screen::{shear_aligning_wrapper, Env, SHEAR};
use super::ui::{circle, col, font, named};
use super::wedge::WEDGE_CONTENT_MARGIN;
use crate::hover::{add_hover_sounds, HoverSampleSet};
use crate::text::{add_osu_text_flow, osu_text_flow_add_text};
use osu_ui::*;
use super::context_menu::{ContextMenu, MenuEntry, MenuItemType};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// lazer: BeatmapLeaderboardWedge `personal_best_height`
const PERSONAL_BEST_HEIGHT: f32 = 112.0;
/// lazer: BeatmapLeaderboardWedge `scores_scroll_top_padding` / `scores_scroll_left_padding`
const SCORES_SCROLL_TOP_PADDING: f32 = 5.0;
const SCORES_SCROLL_LEFT_PADDING: f32 = 80.0;
/// lazer: BeatmapLeaderboardScore.HEIGHT
const LEADERBOARD_SCORE_HEIGHT: f32 = 50.0;
/// lazer: BeatmapLeaderboardWedge.SPACING_BETWEEN_SCORES
const SPACING_BETWEEN_SCORES: f32 = 4.0;
/// lazer: BeatmapDetailsArea.load `header_height`
const HEADER_HEIGHT: f32 = 35.0;

pub struct DetailsArea {
    pub root: NodeId,
    /// the two `ShearAligningWrapper`s (content, header) the screen's update keeps aligned
    pub wrappers: Vec<NodeId>,
    strip: NodeId,
    ranking_tab: NodeId,
    ranking_text: NodeId,
    dropdowns: Vec<Dropdown>,
    /// the `scores` flow of `BeatmapLeaderboardWedge` (rows go under it) and the "No records yet!" container
    scores: NodeId,
    placeholder: NodeId,
    rows: Vec<NodeId>,
    provider: super::theme::OverlayColourProvider,
    /// `OsuSetting.ScoreDisplayMode` is `ScoringMode.Classic`: the rows' right content is 200 wide instead of 170 (`BeatmapLeaderboardScore`
    /// `scoringMode`). The scores handed to `set_scores` are already the display scores.
    pub classic_score: bool,
    /// the scores as `set_scores` got them, and the order of the Sort dropdown
    all_scores: Vec<LeaderboardScore>,
    sort: LeaderboardSortMode,
    ctx_menu: ContextMenu,
    /// a right click on a row: its index in the shown order and the row's corner (set by the row's handler, taken by `process`)
    menu_request: Rc<RefCell<Option<(usize, Vec2)>>>,
    /// what each entry of the open menu does (`None` for a spacer)
    menu_actions: Vec<Option<ScoreMenuAction>>,
    menu_score: Option<LeaderboardScore>,
    menu_caps: ScoreMenuCaps,
    events: Vec<DetailsEvent>,
    /// the `date_ms` of the scores whose rows were left-clicked since the host last took them (`BeatmapLeaderboardScore.OnClick`: lazer
    /// presents the score's results). The identity is the clicked row's own score, so the Sort order does not matter.
    clicks: Rc<RefCell<Vec<i64>>>,
}

/// lazer: LeaderboardSortMode (the order of the Sort dropdown)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LeaderboardSortMode {
    Score,
    Accuracy,
    MaxCombo,
    Misses,
    Date,
}

impl LeaderboardSortMode {
    pub const ALL: [LeaderboardSortMode; 5] = [Self::Score, Self::Accuracy, Self::MaxCombo, Self::Misses, Self::Date];
}

/// lazer: ScoreInfoExtensions.OrderByCriteria (a stable sort, as LINQ's `OrderBy` is)
pub fn order_by_criteria(scores: &[LeaderboardScore], mode: LeaderboardSortMode) -> Vec<LeaderboardScore> {
    use std::cmp::Ordering;
    let mut v = scores.to_vec();
    let by_score = |a: &LeaderboardScore, b: &LeaderboardScore| b.score.cmp(&a.score);
    v.sort_by(|a, b| match mode {
        LeaderboardSortMode::Score => by_score(a, b),
        LeaderboardSortMode::Accuracy => b.accuracy.partial_cmp(&a.accuracy).unwrap_or(Ordering::Equal).then_with(|| by_score(a, b)),
        LeaderboardSortMode::MaxCombo => b.combo.cmp(&a.combo).then_with(|| by_score(a, b)),
        LeaderboardSortMode::Misses => a.misses.cmp(&b.misses).then_with(|| by_score(a, b)),
        LeaderboardSortMode::Date => b.date_ms.cmp(&a.date_ms),
    });
    v
}

/// What an item of the score menu does when chosen.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ScoreMenuAction {
    UseTheseMods,
    WatchReplay,
    Export,
    Delete,
}

/// A chosen menu item for the app to act on.
#[derive(Clone, Debug, PartialEq)]
pub enum DetailsEvent {
    ScoreMenu(ScoreMenuAction, LeaderboardScore),
}

/// Which items of the score menu the app can carry out; the others are drawn greyed out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScoreMenuCaps {
    pub use_mods: bool,
    pub watch_replay: bool,
    pub export: bool,
    pub delete: bool,
}

impl Default for ScoreMenuCaps {
    fn default() -> Self {
        ScoreMenuCaps { use_mods: true, watch_replay: false, export: false, delete: false }
    }
}

/// lazer: BeatmapLeaderboardScore.IHasContextMenu.ContextMenuItems for a local score (it has files, no online id): "Use these mods"
/// when the score has mods, a spacer, "Watch replay", "Export", "Delete". An item the app cannot carry out is disabled (`Action.Disabled`).
// shortcut: "Copy link" is left out (no online id, as for any local score); the mods are not filtered by `IsValidMod`/`ModType.System`.
pub fn score_menu(score: &LeaderboardScore, caps: &ScoreMenuCaps) -> (Vec<MenuEntry>, Vec<Option<ScoreMenuAction>>) {
    let mut entries = Vec::new();
    let mut actions = Vec::new();
    if !score.mods.is_empty() {
        entries.push(MenuEntry::new("Use these mods", MenuItemType::Highlighted, caps.use_mods));
        actions.push(Some(ScoreMenuAction::UseTheseMods));
    }
    if !entries.is_empty() {
        entries.push(MenuEntry::spacer());
        actions.push(None);
    }
    entries.push(MenuEntry::new("Watch replay", MenuItemType::Standard, caps.watch_replay && score.has_replay));
    actions.push(Some(ScoreMenuAction::WatchReplay));
    entries.push(MenuEntry::new("Export", MenuItemType::Standard, caps.export));
    actions.push(Some(ScoreMenuAction::Export));
    entries.push(MenuEntry::new("Delete", MenuItemType::Destructive, caps.delete));
    actions.push(Some(ScoreMenuAction::Delete));
    (entries, actions)
}

/// One saved play as the leaderboard lists it (the fields of `ScoreInfo` the panel shows).
#[derive(Clone, Debug, PartialEq)]
pub struct LeaderboardScore {
    /// `X`, `XH`, `S`, `SH`, `A`, `B`, `C`, `D` or `F`
    pub rank: String,
    pub name: String,
    pub score: u64,
    pub combo: u32,
    /// 0..1
    pub accuracy: f64,
    /// mod codes without spaces
    pub mods: String,
    /// ms since 1970 (UTC)
    pub date_ms: i64,
    /// `Statistics[Miss]` (the Misses sort)
    pub misses: u32,
    /// a replay file exists for the score (the menu's "Watch replay" is enabled only then)
    pub has_replay: bool,
}

impl DetailsArea {
    /// lazer: BeatmapDetailsArea.load
    pub fn build(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &Env) -> DetailsArea {
        let root = named(tree, parent, "BeatmapDetailsArea");
        tree.set_relative_size_axes(root, Axes::X);

        let header_wrapper = shear_aligning_wrapper(tree, root, Axes::X);
        let header = named(tree, header_wrapper, "Header");
        tree.set_shear(header, v2(-SHEAR.x, 0.0));
        tree.set_relative_size_axes(header, Axes::X);
        tree.set_height(header, HEADER_HEIGHT);
        let (strip, ranking_tab, ranking_text, dropdowns) = build_header(tree, input, header, env);

        let content_wrapper = shear_aligning_wrapper(tree, root, Axes::BOTH);
        tree.change_child_depth(content_wrapper, 1.0);
        let content = tree.add(content_wrapper, Kind::Container);
        tree.set_shear(content, v2(-SHEAR.x, 0.0));
        tree.set_padding(content, MarginPadding { top: HEADER_HEIGHT, ..MarginPadding::default() });
        rel(tree, content, Axes::BOTH);
        let (scores, placeholder, menu_parts) = build_leaderboard_wedge(tree, content, env);
        let ctx_menu = ContextMenu::new(tree, input, menu_parts);

        DetailsArea {
            root,
            wrappers: vec![content_wrapper, header_wrapper],
            strip,
            ranking_tab,
            ranking_text,
            dropdowns,
            scores,
            placeholder,
            rows: Vec::new(),
            provider: env.provider,
            classic_score: false,
            all_scores: Vec::new(),
            sort: LeaderboardSortMode::Score,
            ctx_menu,
            menu_request: Rc::default(),
            menu_actions: Vec::new(),
            menu_score: None,
            menu_caps: ScoreMenuCaps::default(),
            events: Vec::new(),
            clicks: Rc::default(),
        }
    }

    /// Which items of the score menu do something (`ScoreMenuCaps::default()`: only "Use these mods").
    pub fn set_menu_caps(&mut self, caps: ScoreMenuCaps) {
        self.menu_caps = caps;
    }

    /// What the user did that the app has to act on (a chosen item of the score menu).
    pub fn take_events(&mut self) -> Vec<DetailsEvent> {
        std::mem::take(&mut self.events)
    }

    /// The scores in the order the rows show them.
    pub fn shown_scores(&self) -> Vec<LeaderboardScore> {
        order_by_criteria(&self.all_scores, self.sort)
    }

    /// `BeatmapLeaderboardWedge.Sorting` (the Sort dropdown of the header).
    pub fn set_sort(&mut self, tree: &mut Tree, input: &mut InputManager, sort: LeaderboardSortMode) {
        if let Some(i) = LeaderboardSortMode::ALL.iter().position(|m| *m == sort) {
            self.dropdowns[0].select(tree, i);
        }
        if self.sort != sort {
            self.sort = sort;
            self.rebuild_rows(tree, input);
        }
    }

    pub fn sort(&self) -> LeaderboardSortMode {
        self.sort
    }

    /// lazer: BeatmapLeaderboardWedge.updateScores / the `scores` flow: one `BeatmapLeaderboardScore` per play, best first; the
    /// placeholder shows only when there are none.
    // shortcut: no avatar, flag, mod icons, personal best bar or row fade-in. Upgrade with the user's avatar (offline guest) and ModIcon.
    pub fn set_scores(&mut self, tree: &mut Tree, input: &mut InputManager, scores: &[LeaderboardScore]) {
        self.all_scores = scores.to_vec();
        self.rebuild_rows(tree, input);
    }

    /// The rows for `all_scores` in the order of the Sort dropdown (lazer: `LeaderboardManager.localScoresChanged` `OrderByCriteria`).
    fn rebuild_rows(&mut self, tree: &mut Tree, input: &mut InputManager) {
        for r in self.rows.drain(..) {
            tree.remove(r);
        }
        let scores = order_by_criteria(&self.all_scores, self.sort);
        tree.set_alpha(self.placeholder, if scores.is_empty() { 1.0 } else { 0.0 });
        for (i, sc) in scores.iter().enumerate() {
            let row = build_score_row(tree, self.scores, &self.provider, i + 1, sc, self.classic_score);
            tree.set_y(row, i as f32 * (LEADERBOARD_SCORE_HEIGHT + SPACING_BETWEEN_SCORES));
            // a right mouse down opens the score's context menu (framework: `ContextMenuContainer.OnMouseDown`)
            tree.set_input(row, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
            let request = self.menu_request.clone();
            // `BeatmapLeaderboardScore : OsuClickableContainer`, `Action = () => ScoreSelected?.Invoke(Score)`
            // shortcut: no hover highlight or click sound on the row (`BeatmapLeaderboardScore` has the standard hover flash)
            let clicks = self.clicks.clone();
            let date_ms = sc.date_ms;
            input.set_handler(
                row,
                Box::new(move |tree, _ctx, ev| match &ev.kind {
                    EventKind::MouseDown { button: MouseButton::Right, down_position } => {
                        let at = down_position.unwrap_or_else(|| tree.screen_space_draw_quad(row).tl);
                        *request.borrow_mut() = Some((i, at));
                        true
                    }
                    EventKind::Click { .. } => {
                        clicks.borrow_mut().push(date_ms);
                        true
                    }
                    _ => false,
                }),
            );
            self.rows.push(row);
        }
        self.menu_actions.clear();
    }

    /// What the area does with the pointer between frames: a sort chosen in the header, a right click on a score, an item of the open menu.
    /// `pointer` is the mouse in screen space.
    pub fn process(&mut self, tree: &mut Tree, input: &mut InputManager, pointer: Option<Vec2>) {
        if let Some(i) = self.dropdowns[0].take_changed()
            && let Some(m) = LeaderboardSortMode::ALL.get(i)
        {
            self.set_sort(tree, input, *m);
        }
        let request = self.menu_request.borrow_mut().take();
        if let Some((index, fallback)) = request {
            let shown = self.shown_scores();
            if let Some(score) = shown.get(index) {
                let (entries, actions) = score_menu(score, &self.menu_caps);
                self.menu_actions = actions;
                self.menu_score = Some(score.clone());
                self.ctx_menu.show(tree, input, pointer.unwrap_or(fallback), &entries);
            }
        }
        if let Some(chosen) = self.ctx_menu.take_chosen()
            && let (Some(action), Some(score)) = (self.menu_actions.get(chosen).copied().flatten(), self.menu_score.clone())
        {
            self.events.push(DetailsEvent::ScoreMenu(action, score));
        }
        self.ctx_menu.update(tree);
    }

    /// The `date_ms` of the scores whose rows were clicked since the last call.
    pub fn take_score_clicks(&self) -> Vec<i64> {
        std::mem::take(&mut *self.clicks.borrow_mut())
    }

    /// lazer: ShearAligningWrapper.Update of both wrappers and WedgeSelector.updateDisplay (the strip under the selected tab).
    pub fn update(&mut self, tree: &mut Tree) {
        for i in 0..self.wrappers.len() {
            super::screen::update_shear_aligning(tree, self.wrappers[i]);
        }
        for dd in &self.dropdowns {
            dd.update(tree);
        }
        // strip.MoveToX(SelectedTab.Text.ToSpaceOfOtherDrawable(Vector2.Zero, this).X), strip.ResizeWidthTo(SelectedTab.Text.Width)
        let x = tree.node(self.ranking_tab).position.x + tree.node(self.ranking_text).position.x;
        let w = tree.draw_size(self.ranking_text).x;
        tree.set_x(self.strip, x);
        tree.set_width(self.strip, w);
    }
}

/// lazer: BeatmapDetailsArea.Header.load
fn build_header(tree: &mut Tree, input: &mut InputManager, header: NodeId, env: &Env) -> (NodeId, NodeId, NodeId, Vec<Dropdown>) {
    let p = env.provider;
    let pad = tree.add(header, Kind::Container);
    rel(tree, pad, Axes::BOTH);
    tree.set_padding(pad, MarginPadding { left: WEDGE_CONTENT_MARGIN, right: 5.0, ..MarginPadding::default() });

    // WedgeSelector<Selection>(20f)
    let selector = named(tree, pad, "WedgeSelector");
    tree.set_anchor(selector, Anchor::CENTRE_LEFT);
    tree.set_origin(selector, Anchor::CENTRE_LEFT);
    tree.set_size(selector, v2(200.0, 22.0));
    tree.set_margin(selector, MarginPadding { top: 2.0, ..MarginPadding::default() });
    let strip = circle(tree, selector, &env.circulars);
    tree.set_anchor(strip, Anchor::BOTTOM_LEFT);
    tree.set_origin(strip, Anchor::BOTTOM_LEFT);
    tree.set_height(strip, 2.0);
    tree.set_colour(strip, col(p.highlight1()));
    let tabs = tree.add(selector, Kind::FillFlow);
    tree.set_type_name(tabs, "TabFillFlowContainer");
    rel(tree, tabs, Axes::BOTH);
    tree.set_masking(tabs, true);
    tree.set_corner_radius(tabs, 0.0);
    tree.set_direction(tabs, FillDirection::Horizontal);
    tree.set_spacing(tabs, v2(20.0, 0.0));
    let mut ranking = (tabs, tabs);
    for (i, (label, active)) in [("Details", false), ("Ranking", true)].into_iter().enumerate() {
        // WedgeSelector.TabItem
        let item = named(tree, tabs, "TabItem");
        tree.set_auto_size_axes(item, Axes::BOTH);
        let t = tree.add(item, Kind::Text);
        crate::text::init_osu_sprite_text(tree, t);
        centre(tree, t);
        tree.set_text(t, label);
        tree.set_font(t, font(Typeface::Torus, 16.0, if active { FontWeight::SemiBold } else { FontWeight::Regular }));
        tree.set_colour(t, col(if active { p.content1() } else { p.content2() }));
        add_hover_sounds(tree, input, item, HoverSampleSet::TabSelect, false, env.hover_playback.clone(), Rc::new(Cell::new(true)));
        if i == 1 {
            ranking = (item, t);
        }
    }

    // leaderboardControls
    let controls = tree.add(pad, Kind::FillFlow);
    tree.set_anchor(controls, Anchor::CENTRE_RIGHT);
    tree.set_origin(controls, Anchor::CENTRE_RIGHT);
    rel(tree, controls, Axes::X);
    tree.set_height(controls, 30.0);
    tree.set_spacing(controls, v2(5.0, 0.0));
    tree.set_direction(controls, FillDirection::Horizontal);
    tree.set_padding(controls, MarginPadding { left: 258.0, ..MarginPadding::default() });

    // selectedModsToggle
    let toggle_root = tree.add(controls, Kind::Container);
    let toggle = sheared_button(tree, input, toggle_root, env, "Selected Mods", true, false);
    tree.set_anchor(toggle.root, Anchor::CENTRE_RIGHT);
    tree.set_origin(toggle.root, Anchor::CENTRE_RIGHT);
    tree.set_auto_size_axes(toggle.root, Axes::X);
    tree.set_height(toggle.root, 30.0);
    // Eyeballed to make spacing match.
    tree.set_margin(toggle.root, MarginPadding { left: -9.2, ..MarginPadding::default() });
    tree.set_relative_size_axes(toggle.content, Axes::Y);
    tree.set_auto_size_axes(toggle.content, Axes::X);

    // sortDropdown (LeaderboardSortMode: Score, Accuracy, Max Combo, Misses, Date)
    let sort_root = tree.add(controls, Kind::Container);
    let sort = sheared_dropdown(tree, input, sort_root, env, "ShearedDropdown", "Sort", "Score", MenuItems::Sheared(&["Score", "Accuracy", "Max Combo", "Misses", "Date"], 30.0));
    tree.set_anchor(sort_root, Anchor::TOP_RIGHT);
    tree.set_origin(sort_root, Anchor::TOP_RIGHT);
    tree.set_width(sort_root, 0.4);

    // scopeDropdown (BeatmapLeaderboardScope; shortcut: the online scopes are listed but cannot work offline)
    let scope_root = tree.add(controls, Kind::Container);
    let scope = sheared_dropdown(tree, input, scope_root, env, "ScopeDropdown", "Scope", "Local", MenuItems::Sheared(&["Local", "Global", "Country", "Friend", "Team"], 30.0));
    tree.set_anchor(scope_root, Anchor::TOP_RIGHT);
    tree.set_origin(scope_root, Anchor::TOP_RIGHT);
    tree.set_width(scope_root, 0.4);

    (strip, ranking.0, ranking.1, vec![sort, scope])
}

/// lazer: BeatmapLeaderboardWedge.load with no scores: the empty scroll, the hidden personal best, the "No records yet!" placeholder and the hidden loading layer.
fn build_leaderboard_wedge(tree: &mut Tree, parent: NodeId, env: &Env) -> (NodeId, NodeId, super::menu::MenuParts) {
    let p = env.provider;
    let wedge = named(tree, parent, "BeatmapLeaderboardWedge");
    rel(tree, wedge, Axes::BOTH);
    let ctx = named(tree, wedge, "OsuContextMenuContainer");
    rel(tree, ctx, Axes::BOTH);
    let content = tree.add(ctx, Kind::Container);
    rel(tree, content, Axes::BOTH);

    // scoresScroll: ScrollbarVisible = false, Shear = OsuGame.SHEAR
    let (scroll, scroll_content, bar) = osu_scroll_container(tree, content);
    tree.set_shear(scroll, SHEAR);
    tree.set_masking(scroll, true);
    tree.set_corner_radius(scroll, 0.0);
    // ScrollbarVisible = false; the bar has been sized to the visible share of the content (all of it)
    tree.set_alpha(bar, 0.0);
    tree.set_size(bar, v2(10.0, 1.0));
    let scores = tree.add(scroll_content, Kind::Container);
    rel(tree, scores, Axes::X);
    tree.set_auto_size_axes(scores, Axes::Y);
    tree.set_padding(scores, MarginPadding { top: SCORES_SCROLL_TOP_PADDING, left: SCORES_SCROLL_LEFT_PADDING, bottom: LEADERBOARD_SCORE_HEIGHT * 3.0, ..MarginPadding::default() });

    // personalBestDisplay: hidden until the user has a score
    let pb = tree.add(content, Kind::Container);
    tree.set_anchor(pb, Anchor::BOTTOM_LEFT);
    tree.set_origin(pb, Anchor::BOTTOM_LEFT);
    rel(tree, pb, Axes::X);
    tree.set_height(pb, PERSONAL_BEST_HEIGHT);
    tree.set_shear(pb, SHEAR);
    tree.set_margin(pb, MarginPadding { left: -40.0, ..MarginPadding::default() });
    tree.set_corner_radius(pb, 10.0);
    tree.set_masking(pb, true);
    tree.set_position(pb, v2(-100.0, 1.0));
    tree.set_alpha(pb, 0.0);
    let _bg = wedge_background(tree, pb, &p, false);
    let pb_ctx = named(tree, pb, "OsuContextMenuContainer");
    tree.set_shear(pb_ctx, v2(-SHEAR.x, 0.0));
    rel(tree, pb_ctx, Axes::BOTH);
    let pb_content = tree.add(pb_ctx, Kind::Container);
    rel(tree, pb_content, Axes::BOTH);
    let pb_inner = tree.add(pb_content, Kind::Container);
    rel(tree, pb_inner, Axes::X);
    tree.set_auto_size_axes(pb_inner, Axes::Y);
    tree.set_padding(pb_inner, MarginPadding { top: 5.0, bottom: 5.0, left: 70.0, right: 10.0 });
    // The hidden personal best has laid out once: the padding plus the score container's margin. shortcut: fixed height, when it shows scores it is auto sized again
    tree.set_auto_size_axes(pb_inner, Axes::NONE);
    tree.set_height(pb_inner, 30.0);
    let pb_text = crate::hud::util::osu_text(tree, pb_inner, "", font(Typeface::Torus, 14.0, FontWeight::SemiBold));
    tree.set_colour(pb_text, col(p.content2()));
    let pb_score = tree.add(pb_inner, Kind::Container);
    rel(tree, pb_score, Axes::X);
    tree.set_auto_size_axes(pb_score, Axes::Y);
    tree.set_margin(pb_score, MarginPadding { top: 20.0, ..MarginPadding::default() });
    let _ = context_menu(tree, pb_ctx, env, false);

    // placeholderContainer with the MessagePlaceholder for "No records yet!"
    let ph_container = tree.add(content, Kind::Container);
    centre(tree, ph_container);
    rel(tree, ph_container, Axes::BOTH);
    message_placeholder(tree, ph_container, "No records yet!");

    // loading: hidden (StartHidden)
    let loading = named(tree, content, "LoadingLayer");
    rel(tree, loading, Axes::BOTH);
    centre(tree, loading);
    tree.set_alpha(loading, 0.0);

    let menu = context_menu(tree, ctx, env, true);
    (scores, ph_container, menu)
}

/// lazer: MessagePlaceholder (a `Placeholder`: an `OsuTextFlowContainer`) with its exclamation icon and the message.
fn message_placeholder(tree: &mut Tree, parent: NodeId, message: &str) -> TextFlow {
    let flow = add_osu_text_flow(tree, parent);
    tree.set_type_name(flow.outer, "MessagePlaceholder");
    centre(tree, flow.outer);
    tree.set_padding(flow.outer, MarginPadding { left: 20.0, right: 20.0, top: 20.0, bottom: 20.0 });
    tree.set_relative_size_axes(flow.outer, Axes::X);
    tree.set_width(flow.outer, 1.0);
    tree.set_text_flow_auto_size_axes(flow, Axes::Y);
    tree.set_text_anchor(flow, Anchor::TOP_CENTRE);
    let f = font(Typeface::Torus, 22.0, FontWeight::Regular);
    // AddIcon(FontAwesome.Solid.ExclamationCircle, cp => cp.Padding = new MarginPadding { Right = 10 })
    let icon = osu_text_flow_add_text(tree, flow, "\u{f06a}", &f, None);
    for n in icon {
        tree.set_padding(n, MarginPadding { right: 10.0, ..MarginPadding::default() });
    }
    osu_text_flow_add_text(tree, flow, message, &f, None);
    flow
}

/// `yyyy-MM-dd` of ms since 1970 (UTC).
// shortcut: lazer's DateLabel shows the humanised age ("3 days ago") with the full date as its tooltip; the date is shown instead.
fn date_text(ms: i64) -> String {
    let z = ms.div_euclid(86_400_000) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

/// `OsuSpriteText` helper: anchor and origin together.
fn placed(tree: &mut Tree, t: NodeId, a: Anchor) {
    tree.set_anchor(t, a);
    tree.set_origin(t, a);
}

/// lazer: BeatmapLeaderboardScore.load (sheared); `classic` is `ScoringMode.Classic` (200 wide right content instead of 170).
fn build_score_row(tree: &mut Tree, parent: NodeId, p: &super::theme::OverlayColourProvider, rank_number: usize, sc: &LeaderboardScore, classic: bool) -> NodeId {
    use super::grouping::ScoreRank;
    use super::panel_group::{rank_colour, rank_letter_colour};
    use super::ui::{fill_box, gradient_h};
    use crate::colour::darken;
    const CORNER: f32 = 10.0;
    const GRADE_WIDTH: f32 = 35.0;
    // lazer: BeatmapLeaderboardScore scoringMode.BindValueChanged: Standardised 170, Classic expanded_right_content_width
    let right_width: f32 = if classic { 200.0 } else { 170.0 };
    const RANK_LABEL_WIDTH: f32 = 40.0;
    let rank = ScoreRank::from_code(&sc.rank).unwrap_or(ScoreRank::D);
    let rc = rank_colour(rank);
    let bg = p.background3();
    let clear = Color4::new(bg.r, bg.g, bg.b, 0.0);

    let row = named(tree, parent, "BeatmapLeaderboardScore");
    rel(tree, row, Axes::X);
    tree.set_height(row, LEADERBOARD_SCORE_HEIGHT);
    tree.set_shear(row, SHEAR);
    let unshear = v2(-SHEAR.x, 0.0);

    let body = tree.add(row, Kind::Container);
    rel(tree, body, Axes::BOTH);
    tree.set_masking(body, true);
    tree.set_corner_radius(body, CORNER);
    let back = fill_box(tree, body);
    tree.set_alpha(back, 0.4);
    tree.set_colour(back, col(bg));

    // rankLabelStandalone: "#1"
    let label = tree.add(body, Kind::Container);
    tree.set_width(label, RANK_LABEL_WIDTH);
    tree.set_relative_size_axes(label, Axes::Y);
    tree.set_height(label, 1.0);
    let num = crate::hud::util::osu_text(tree, label, &format!("#{rank_number}"), font(Typeface::Torus, 14.0, FontWeight::Bold));
    tree.set_shear(num, unshear);
    centre(tree, num);
    tree.set_colour(num, col(p.content2()));

    // centre content, left of the right content
    let centre_c = tree.add(body, Kind::Container);
    rel(tree, centre_c, Axes::BOTH);
    tree.set_padding(centre_c, MarginPadding { left: RANK_LABEL_WIDTH - CORNER, right: right_width - CORNER, ..MarginPadding::default() });
    let inner = tree.add(centre_c, Kind::Container);
    rel(tree, inner, Axes::BOTH);
    tree.set_masking(inner, true);
    tree.set_corner_radius(inner, CORNER);
    let fore = fill_box(tree, inner);
    tree.set_alpha(fore, 0.4);
    tree.set_colour(fore, col(p.background5()));
    // the cover's gradient (no cover picture offline)
    let cover = fill_box(tree, inner);
    tree.set_colour(cover, gradient_h(Color4::new(1.0, 1.0, 1.0, 0.1), Color4::new(0.133, 0.165, 0.153, 1.0)));

    let info = tree.add(inner, Kind::Container);
    tree.set_anchor(info, Anchor::CENTRE_LEFT);
    tree.set_origin(info, Anchor::CENTRE_LEFT);
    tree.set_shear(info, unshear);
    tree.set_auto_size_axes(info, Axes::BOTH);
    tree.set_padding(info, MarginPadding { left: CORNER + 20.0, ..MarginPadding::default() });
    let date = crate::hud::util::osu_text(tree, info, &date_text(sc.date_ms), font(Typeface::Torus, 12.0, FontWeight::Regular));
    tree.set_colour(date, col(p.content2()));
    let name = crate::hud::util::osu_text(tree, info, &sc.name, font(Typeface::Torus, 20.0, FontWeight::SemiBold));
    tree.set_y(name, 14.0);

    // statistics: combo and accuracy
    let stats = tree.add(inner, Kind::Container);
    tree.set_anchor(stats, Anchor::CENTRE_RIGHT);
    tree.set_origin(stats, Anchor::CENTRE_RIGHT);
    tree.set_shear(stats, unshear);
    tree.set_auto_size_axes(stats, Axes::BOTH);
    tree.set_padding(stats, MarginPadding { right: 10.0, ..MarginPadding::default() });
    for (i, (title, value, w)) in [("COMBO", format!("{}x", sc.combo), 60.0f32), ("ACCURACY", format!("{:.2}%", sc.accuracy * 100.0), 70.0)].into_iter().enumerate() {
        let c = tree.add(stats, Kind::Container);
        tree.set_size(c, v2(w, 34.0));
        tree.set_x(c, if i == 0 { 0.0 } else { 80.0 });
        let t = crate::hud::util::osu_text(tree, c, title, font(Typeface::Torus, 12.0, FontWeight::SemiBold));
        tree.set_colour(t, col(p.content2()));
        let v = crate::hud::util::osu_text(tree, c, &value, font(Typeface::Torus, 16.0, FontWeight::Regular));
        tree.set_y(v, 14.0);
    }

    // rightContent: rank gradient, grade strip, score, mods
    let right = tree.add(body, Kind::Container);
    placed(tree, right, Anchor::TOP_RIGHT);
    tree.set_relative_size_axes(right, Axes::Y);
    tree.set_height(right, 1.0);
    tree.set_width(right, right_width);
    let g = tree.add(right, Kind::Container);
    rel(tree, g, Axes::BOTH);
    tree.set_padding(g, MarginPadding { right: GRADE_WIDTH, ..MarginPadding::default() });
    let gb = fill_box(tree, g);
    tree.set_colour(gb, gradient_h(clear, rc));
    let strip = tree.add(right, Kind::Container);
    placed(tree, strip, Anchor::TOP_RIGHT);
    tree.set_relative_size_axes(strip, Axes::Y);
    tree.set_height(strip, 1.0);
    tree.set_width(strip, GRADE_WIDTH);
    let sb = fill_box(tree, strip);
    tree.set_colour(sb, col(rc));
    let letter = crate::hud::util::osu_text(tree, strip, rank.letter(), font(Typeface::Torus, 14.0, FontWeight::Bold));
    tree.set_shear(letter, unshear);
    centre(tree, letter);
    tree.set_colour(letter, rank_letter_colour(rank));
    // totalScoreBackground
    let tsb = tree.add(right, Kind::Container);
    rel(tree, tsb, Axes::BOTH);
    tree.set_padding(tsb, MarginPadding { right: GRADE_WIDTH, ..MarginPadding::default() });
    let tmask = tree.add(tsb, Kind::Container);
    rel(tree, tmask, Axes::BOTH);
    tree.set_masking(tmask, true);
    tree.set_corner_radius(tmask, CORNER);
    let t1 = fill_box(tree, tmask);
    tree.set_colour(t1, gradient_h(clear, bg));
    let t2 = fill_box(tree, tmask);
    tree.set_colour(t2, gradient_h(clear, Color4::new(rc.r, rc.g, rc.b, 0.5)));
    let _ = darken;
    let texts = tree.add(tmask, Kind::Container);
    placed(tree, texts, Anchor::CENTRE_RIGHT);
    tree.set_shear(texts, unshear);
    tree.set_auto_size_axes(texts, Axes::BOTH);
    tree.set_padding(texts, MarginPadding { left: CORNER, right: CORNER, ..MarginPadding::default() });
    let score = crate::hud::util::osu_text(tree, texts, &super::panel_group::group_digits(sc.score), font(Typeface::Torus, 22.0, FontWeight::Light));
    placed(tree, score, Anchor::TOP_RIGHT);
    if !sc.mods.is_empty() {
        let m = crate::hud::util::osu_text(tree, texts, &sc.mods, font(Typeface::Torus, 12.0, FontWeight::SemiBold));
        placed(tree, m, Anchor::TOP_RIGHT);
        tree.set_y(m, 26.0);
    }
    row
}
