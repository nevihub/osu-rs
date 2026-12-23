//! `BeatmapDetailsArea`: the local scores area under the title wedge.
//!
//! lazer: osu.Game/Screens/Select/BeatmapDetailsArea.cs, BeatmapDetailsArea.Header.cs, BeatmapDetailsArea.WedgeSelector.cs, BeatmapLeaderboardWedge.cs
//!
//! The Ranking tab (Local scope, the config default of the oracle run) and the Details tab (`BeatmapMetadataWedge`, `details_metadata.rs`) switch
//! on a click of their tab item: the strip under the selected tab moves over 300 ms, the leaderboard wedge fades out and is rebuilt when the tab is
//! chosen again. The Sort dropdown reorders the rows (`ScoreInfoExtensions.OrderByCriteria`) and a right mouse down on a row opens the score's
//! context menu (`score_menu`): items that need a replay file, the export or the score database are greyed out until the app can do them
//! (`ScoreMenuCaps`).
//!
//! The personal best bar stays hidden as in lazer's offline game: `LeaderboardManager` hands the Local scope no `UserScore` (STRONG: its only
//! offline `LeaderboardScores.Success` call passes `null`), and `SetScores` shows the bar only for a user score. The rows fade in as in
//! `SetScores` (200 ms plus 30 ms per row). On refresh, `clearScores` fades the previous rows out in view order.
//!
//! shortcut: the scope dropdown lists the online scopes but only Local works offline.

use super::filter_control::{centre, centre_left, rel, sheared_button, sheared_dropdown, wedge_background, Dropdown, MenuItems};
use super::menu::{context_menu, osu_scroll_container};
use super::screen::{shear_aligning_wrapper, Env, SHEAR};
use super::ui::{circle, col, font, gradient_v, named};
use super::wedge::WEDGE_CONTENT_MARGIN;
use crate::hover::{add_hover_sounds, HoverSampleSet};
use crate::text::{add_osu_text_flow, osu_text_flow_add_text};
use osu_ui::*;
use super::context_menu::{ContextMenu, MenuEntry, MenuItemType};
use super::details_metadata::{MetadataData, MetadataWedge};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// lazer: BeatmapLeaderboardWedge `personal_best_height`
pub const PERSONAL_BEST_HEIGHT: f32 = 112.0;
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
    /// the tab items and their texts: Details, Ranking
    tabs: [(NodeId, NodeId); 2],
    tab_state: Rc<TabState>,
    /// `leaderboardControls` (the scope and sort dropdowns and the mods toggle)
    controls: NodeId,
    /// the container the current wedge goes into
    content: NodeId,
    /// the `BeatmapLeaderboardWedge`
    leaderboard_wedge: NodeId,
    /// the wedge exists (`false` while the Details tab shows)
    leaderboard_alive: bool,
    /// the `BeatmapMetadataWedge` while the Details tab is shown
    metadata: Option<MetadataWedge>,
    metadata_data: MetadataData,
    pending_metadata: Option<MetadataData>,
    /// `Header.Type`: 0 Details, 1 Ranking
    selected: usize,
    strip_target: f32,
    env: Env,
    dropdowns: Vec<Dropdown>,
    /// the `scores` flow of `BeatmapLeaderboardWedge` (rows go under it) and the "No records yet!" container
    scores: NodeId,
    scores_scroll: NodeId,
    placeholder: NodeId,
    rows: Vec<NodeId>,
    provider: super::theme::OverlayColourProvider,
    /// `OsuSetting.ScoreDisplayMode` is `ScoringMode.Classic`: the rows' right content is 200 wide instead of 170 (`BeatmapLeaderboardScore`
    /// `scoringMode`). The scores handed to `set_scores` are already the display scores.
    pub classic_score: bool,
    /// The selected map's maximum achievable combo (lazer: `ScoreInfo.GetMaximumAchievableCombo`), for the perfect-combo colour; `None` when unknown.
    pub map_max_combo: Option<u32>,
    /// the scores as `set_scores` got them, and the order of the Sort dropdown
    all_scores: Vec<LeaderboardScore>,
    sort: LeaderboardSortMode,
    ctx_menu: ContextMenu,
    /// A right click captures the row's score and position before the ranking can change.
    menu_request: Rc<RefCell<Option<(LeaderboardScore, Vec2)>>>,
    /// what each entry of the open menu does (`None` for a spacer)
    menu_actions: Vec<Option<ScoreMenuAction>>,
    menu_score: Option<LeaderboardScore>,
    menu_caps: ScoreMenuCaps,
    events: Vec<DetailsEvent>,
    /// Identities of the clicked scores (lazer: `BeatmapLeaderboardScore.OnClick`).
    clicks: Rc<RefCell<Vec<ScoreId>>>,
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
        LeaderboardSortMode::Date => b.id.date_ms.cmp(&a.id.date_ms),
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
    /// `ISongSelect.AddToSearch`: a clicked source, tag or genre; the text to append to the search box
    AddToSearch(String),
    /// `LinkAction.OpenUserProfile` of the creator: the user name
    OpenUserProfile(String),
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
    // lazer: `if (Score.Files.Count <= 0) return items.ToArray();` (a local score has files exactly when its replay was saved)
    if !score.has_replay {
        return (entries, actions);
    }
    if !entries.is_empty() {
        entries.push(MenuEntry::spacer());
        actions.push(None);
    }
    entries.push(MenuEntry::new("Watch replay", MenuItemType::Standard, caps.watch_replay));
    actions.push(Some(ScoreMenuAction::WatchReplay));
    entries.push(MenuEntry::new("Export", MenuItemType::Standard, caps.export));
    actions.push(Some(ScoreMenuAction::Export));
    entries.push(MenuEntry::new("Delete", MenuItemType::Destructive, caps.delete));
    actions.push(Some(ScoreMenuAction::Delete));
    (entries, actions)
}

/// A saved play is keyed by the beatmap revision and the UTC timestamp in milliseconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScoreId {
    pub md5: Rc<str>,
    pub date_ms: i64,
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
    pub id: ScoreId,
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
        let (strip, tabs, controls, dropdowns, tab_state) = build_header(tree, input, header, env);

        let content_wrapper = shear_aligning_wrapper(tree, root, Axes::BOTH);
        tree.change_child_depth(content_wrapper, 1.0);
        let content = tree.add(content_wrapper, Kind::Container);
        tree.set_shear(content, v2(-SHEAR.x, 0.0));
        tree.set_padding(content, MarginPadding { top: HEADER_HEIGHT, ..MarginPadding::default() });
        rel(tree, content, Axes::BOTH);
        let (scores, scores_scroll, placeholder, menu_parts, leaderboard_wedge) = build_leaderboard_wedge(tree, content, env);
        let ctx_menu = ContextMenu::new(tree, input, menu_parts);

        DetailsArea {
            root,
            wrappers: vec![content_wrapper, header_wrapper],
            strip,
            tabs,
            tab_state,
            controls,
            content,
            leaderboard_wedge,
            leaderboard_alive: true,
            metadata: None,
            metadata_data: MetadataData::default(),
            pending_metadata: None,
            selected: 1,
            strip_target: f32::NAN,
            env: env.clone(),
            dropdowns,
            scores,
            scores_scroll,
            placeholder,
            rows: Vec::new(),
            provider: env.provider,
            classic_score: false,
            map_max_combo: None,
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
    // shortcut: no flag or full-date tooltip. Upgrade with the tooltip provider.
    pub fn set_scores(&mut self, tree: &mut Tree, input: &mut InputManager, scores: &[LeaderboardScore]) {
        self.all_scores = scores.to_vec();
        self.rebuild_rows(tree, input);
    }

    /// The rows for `all_scores` in the order of the Sort dropdown (lazer: `LeaderboardManager.localScoresChanged` `OrderByCriteria`).
    fn rebuild_rows(&mut self, tree: &mut Tree, input: &mut InputManager) {
        if !self.leaderboard_alive {
            return;
        }
        // lazer: BeatmapLeaderboardWedge.cs BeatmapLeaderboardWedge.clearScores.
        // Only current rows are in this list. A second refresh must leave the
        // lifetime of rows from an earlier batch untouched.
        let mut delay = 0.0;
        let view = self.scores_scroll;
        let size = tree.draw_size(view);
        for row in self.rows.drain(..) {
            // Keep the old picture, but never dispatch a click or a menu
            // request for a score the host has already replaced.
            input.clear_handler(row);
            tree.set_input(row, InputProps::DEFAULT);
            // framework: ConvexPolygonExtensions.Intersects. Both rectangles
            // share the scroll's shear and have no relative rotation, so
            // in scroll space their separating axes are just x and y.
            let q = tree.screen_space_draw_quad(row);
            let tl = tree.to_local_space(view, q.tl);
            let br = tree.to_local_space(view, q.br);
            let seq = tree.delay(row, delay);
            tree.seq_append_op(seq, Op::MoveToX { x: -10.0, duration: 120.0, easing: Easing::Out });
            tree.seq_append_op(seq, Op::FadeOut { duration: 120.0, easing: Easing::Out });
            tree.expire(row, false);
            if tl.x <= size.x && br.x >= 0.0 && tl.y <= size.y && br.y >= 0.0 {
                delay += 20.0;
            }
        }
        let scores = order_by_criteria(&self.all_scores, self.sort);
        tree.set_alpha(self.placeholder, if scores.is_empty() { 1.0 } else { 0.0 });
        for (i, sc) in scores.iter().enumerate() {
            let renv = RowEnv { icons: &self.env.mod_icons, playback: self.env.hover_playback.clone(), classic: self.classic_score, max_combo: self.map_max_combo };
            let (row, fades) = build_score_row(tree, input, self.scores, &self.provider, i + 1, sc, &renv);
            tree.set_y(row, i as f32 * (LEADERBOARD_SCORE_HEIGHT + SPACING_BETWEEN_SCORES));
            // lazer: BeatmapLeaderboardWedge.SetScores: `d.FadeOut().MoveToX(-20f).Delay(delay).FadeIn(300, OutQuint).MoveToX(0f, 300, OutQuint)`,
            // `delay` starting at 200 ms and growing by 30 ms per row
            let seq = tree.apply_op(row, Op::FadeOut { duration: 0.0, easing: Easing::None });
            let seq = tree.seq_append_op(seq, Op::MoveToX { x: -20.0, duration: 0.0, easing: Easing::None });
            let seq = tree.seq_delay(seq, 200.0 + 30.0 * i as f64);
            let seq = tree.seq_append_op(seq, Op::FadeIn { duration: 300.0, easing: Easing::OutQuint });
            tree.seq_append_op(seq, Op::MoveToX { x: 0.0, duration: 300.0, easing: Easing::OutQuint });
            // a right mouse down opens the score's context menu (framework: `ContextMenuContainer.OnMouseDown`)
            tree.set_input(row, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
            let request = self.menu_request.clone();
            // `BeatmapLeaderboardScore : OsuClickableContainer`, `Action = () => ScoreSelected?.Invoke(Score)`
            let clicks = self.clicks.clone();
            let score = sc.clone();
            input.set_handler(
                row,
                Box::new(move |tree, _ctx, ev| match &ev.kind {
                    EventKind::MouseDown { button: MouseButton::Right, .. } => {
                        // lazer: ContextMenuContainer.cs ContextMenuContainer.OnMouseDown uses e.ScreenSpaceMousePosition.
                        // A move or leave may already be queued by the time process() opens the menu.
                        *request.borrow_mut() = Some((score.clone(), ev.mouse_position));
                        true
                    }
                    EventKind::Click { .. } => {
                        clicks.borrow_mut().push(score.id.clone());
                        true
                    }
                    // lazer: BeatmapLeaderboardScore.OnHover / OnHoverLost -> updateState (200 ms OutQuint colour fades)
                    EventKind::Hover => {
                        for f in &fades {
                            tree.apply_op(f.node, Op::FadeColour { colour: f.hover, duration: 200.0, easing: Easing::OutQuint });
                        }
                        true
                    }
                    EventKind::HoverLost => {
                        for f in &fades {
                            tree.apply_op(f.node, Op::FadeColour { colour: f.idle, duration: 200.0, easing: Easing::OutQuint });
                        }
                        false
                    }
                    _ => false,
                }),
            );
            self.rows.push(row);
        }
    }

    /// What the area does with the pointer between frames: a sort chosen in the header, a right click on a score, an item of the open menu.
    pub fn process(&mut self, tree: &mut Tree, input: &mut InputManager) {
        if let Some(i) = self.dropdowns[0].take_changed()
            && let Some(m) = LeaderboardSortMode::ALL.get(i)
        {
            self.set_sort(tree, input, *m);
        }
        if let Some(data) = self.pending_metadata.take() {
            self.set_metadata(tree, input, data);
        }
        if let Some(tab) = self.tab_state.request.take() {
            self.select_tab(tree, input, tab);
        }
        if let Some(m) = self.metadata.as_ref() {
            self.events.extend(m.take_events());
        }
        if !self.leaderboard_alive {
            return;
        }
        let request = self.menu_request.borrow_mut().take();
        if let Some((score, at)) = request {
            let (entries, actions) = score_menu(&score, &self.menu_caps);
            self.menu_actions = actions;
            self.menu_score = Some(score);
            self.ctx_menu.show(tree, input, at, &entries);
        }
        if let Some(chosen) = self.ctx_menu.take_chosen()
            && let (Some(action), Some(score)) = (self.menu_actions.get(chosen).copied().flatten(), self.menu_score.clone())
        {
            self.events.push(DetailsEvent::ScoreMenu(action, score));
        }
        self.ctx_menu.update(tree);
    }

    /// The identities of the scores whose rows were clicked since the last call.
    pub fn take_score_clicks(&self) -> Vec<ScoreId> {
        std::mem::take(&mut *self.clicks.borrow_mut())
    }

    /// lazer: ShearAligningWrapper.Update of both wrappers and WedgeSelector.updateDisplay (the strip under the selected tab).
    pub fn update(&mut self, tree: &mut Tree, dt: f64) {
        for &wrapper in &self.wrappers {
            super::screen::update_shear_aligning(tree, wrapper);
        }
        for dd in &self.dropdowns {
            dd.update(tree, dt);
        }
        // WedgeSelector.updateDisplay: strip.MoveToX(SelectedTab.Text.ToSpaceOfOtherDrawable(Vector2.Zero, this).X, 300, OutQuint), strip.ResizeWidthTo(SelectedTab.Text.Width, 0)
        let (tab, text) = self.tabs[self.selected];
        let x = tree.node(tab).position.x + tree.node(text).position.x;
        let w = tree.draw_size(text).x;
        if self.strip_target.is_nan() {
            tree.set_x(self.strip, x);
        } else if x != self.strip_target {
            tree.apply_op(self.strip, Op::MoveToX { x, duration: 300.0, easing: Easing::OutQuint });
        }
        self.strip_target = x;
        tree.set_width(self.strip, w);
        if let Some(m) = self.metadata.as_mut() {
            m.update(tree);
        }
    }

    /// lazer: BeatmapMetadataWedge.updateDisplay: the selected difficulty's metadata.
    pub fn queue_metadata(&mut self, data: MetadataData) {
        self.pending_metadata = Some(data);
    }

    /// lazer: BeatmapMetadataWedge.updateDisplay.
    pub fn set_metadata(&mut self, tree: &mut Tree, input: &mut InputManager, data: MetadataData) {
        if let Some(m) = self.metadata.as_mut() {
            m.set_data(tree, input, &self.env, &data);
        }
        self.metadata_data = data;
    }

    /// `Header.Type` (0 Details, 1 Ranking): `BeatmapDetailsArea.updateDisplay` and `leaderboardControls.FadeTo`.
    pub fn select_tab(&mut self, tree: &mut Tree, input: &mut InputManager, tab: usize) {
        if self.selected == tab {
            return;
        }
        self.selected = tab;
        self.tab_state.selected.set(tab);
        tab_displays(tree, &self.tabs, &self.tab_state, &self.env.provider);
        tree.apply_op(self.controls, Op::FadeTo { alpha: if tab == 1 { 1.0 } else { 0.0 }, duration: 300.0, easing: Easing::OutQuint });
        if tab == 0 {
            // currentContent.Hide(); currentContent.Expire()
            tree.apply_op(self.leaderboard_wedge, Op::FadeOut { duration: 300.0, easing: Easing::OutQuint });
            tree.apply_op(self.leaderboard_wedge, Op::Expire { calculate_lifetime_start: false });
            self.leaderboard_alive = false;
            self.rows.clear();
            self.menu_actions.clear();
            self.menu_score = None;
            self.menu_request.borrow_mut().take();
            let mut m = MetadataWedge::build(tree, input, self.content, &self.env);
            m.set_data(tree, input, &self.env, &self.metadata_data);
            m.show(tree);
            self.metadata = Some(m);
        } else {
            if let Some(m) = self.metadata.take() {
                m.hide_and_expire(tree);
            }
            // a new BeatmapLeaderboardWedge (its `Show()` fades it in)
            let (scores, scores_scroll, placeholder, menu_parts, wedge) = build_leaderboard_wedge(tree, self.content, &self.env);
            self.scores = scores;
            self.scores_scroll = scores_scroll;
            self.placeholder = placeholder;
            self.ctx_menu = ContextMenu::new(tree, input, menu_parts);
            self.leaderboard_wedge = wedge;
            self.leaderboard_alive = true;
            tree.set_alpha(wedge, 0.0);
            tree.apply_op(wedge, Op::FadeIn { duration: 300.0, easing: Easing::OutQuint });
            self.rebuild_rows(tree, input);
        }
    }
}

/// `WedgeSelector.TabItem.updateDisplay` of every tab: the text colour and weight.
fn tab_displays(tree: &mut Tree, tabs: &[(NodeId, NodeId); 2], state: &TabState, p: &super::theme::OverlayColourProvider) {
    for (i, (_, text)) in tabs.iter().enumerate() {
        let active = state.selected.get() == i;
        let c = if active || state.hovered[i].get() { p.content1() } else { p.content2() };
        tree.apply_op(*text, Op::FadeColour { colour: col(c), duration: 300.0, easing: Easing::OutQuint });
        tree.set_font(*text, font(Typeface::Torus, 16.0, if active { FontWeight::SemiBold } else { FontWeight::Regular }));
    }
}

/// The state the tab items' handlers share.
pub struct TabState {
    selected: Cell<usize>,
    hovered: [Cell<bool>; 2],
    /// a tab chosen by a click, taken by `process`
    request: Cell<Option<usize>>,
}

/// The strip, the tab items with their texts, `leaderboardControls`, the dropdowns and the tab state of the header.
type HeaderParts = (NodeId, [(NodeId, NodeId); 2], NodeId, Vec<Dropdown>, Rc<TabState>);

/// lazer: BeatmapDetailsArea.Header.load
fn build_header(tree: &mut Tree, input: &mut InputManager, header: NodeId, env: &Env) -> HeaderParts {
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
    let state = Rc::new(TabState { selected: Cell::new(1), hovered: [Cell::new(false), Cell::new(false)], request: Cell::new(None) });
    let mut tab_nodes = [(tabs, tabs); 2];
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
        tab_nodes[i] = (item, t);
    }
    // TabItem.OnHover / OnHoverLost / OnClick (`OnActivatedByUser` plays `UI/tabselect-select`)
    for i in 0..2 {
        let (item, _) = tab_nodes[i];
        tree.set_input(item, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        let st = state.clone();
        let nodes = tab_nodes;
        let provider = env.provider;
        input.set_handler(
            item,
            Box::new(move |tree, ctx, ev| match &ev.kind {
                EventKind::Hover => {
                    st.hovered[i].set(true);
                    tab_displays(tree, &nodes, &st, &provider);
                    true
                }
                EventKind::HoverLost => {
                    st.hovered[i].set(false);
                    tab_displays(tree, &nodes, &st, &provider);
                    false
                }
                EventKind::Click { button: MouseButton::Left, .. } => {
                    if st.selected.get() != i {
                        crate::report::SamplePlay::new("UI/tabselect-select").report(ctx);
                        st.request.set(Some(i));
                    }
                    true
                }
                _ => false,
            }),
        );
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

    (strip, tab_nodes, controls, vec![sort, scope], state)
}

/// lazer: BeatmapLeaderboardWedge.load with no scores: the empty scroll, the hidden personal best, the "No records yet!" placeholder and the hidden loading layer.
fn build_leaderboard_wedge(tree: &mut Tree, parent: NodeId, env: &Env) -> (NodeId, NodeId, NodeId, super::menu::MenuParts, NodeId) {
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
    (scores, scroll, ph_container, menu, wedge)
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

/// lazer: `BeatmapLeaderboardScore.avatar_size`
const AVATAR_SIZE: f32 = 50.0;

/// A `ClickableAvatar` with its content and the `DrawableAvatar` of a user with no picture of their own: the guest avatar, fitted.
/// `shear` and `scale` are what `BeatmapLeaderboardScore.createAvatar` puts on the leaderboard's (a result panel passes none).
pub(crate) fn add_clickable_avatar(tree: &mut Tree, input: &mut InputManager, parent: NodeId, guest: Option<Texture>, shear: Vec2, scale: f32, sounds: Option<(crate::hover::LastHoverPlayback, HoverSampleSet)>) -> NodeId {
    let c = named(tree, parent, "ClickableAvatar");
    rel(tree, c, Axes::BOTH);
    tree.set_anchor(c, Anchor::CENTRE);
    tree.set_origin(c, Anchor::CENTRE);
    tree.set_shear(c, shear);
    tree.set_scale(c, v2(scale, scale));
    // `OsuClickableContainer` adds `new HoverClickSounds(sampleSet)` first
    if let Some((playback, set)) = sounds {
        add_hover_sounds(tree, input, c, set, true, playback, Rc::new(Cell::new(true)));
    }
    let content = tree.add(c, Kind::Container);
    rel(tree, content, Axes::BOTH);
    let a = tree.add(content, Kind::Sprite);
    tree.set_type_name(a, "DrawableAvatar");
    tree.set_texture(a, guest);
    rel(tree, a, Axes::BOTH);
    centre(tree, a);
    tree.set_fill_mode(a, FillMode::Fit);
    c
}

/// `OsuSpriteText` helper: anchor and origin together.
fn placed(tree: &mut Tree, t: NodeId, a: Anchor) {
    tree.set_anchor(t, a);
    tree.set_origin(t, a);
}

/// What `build_score_row` needs beyond the score: the pictures, and the sound setup of the hover-and-click samples.
struct RowEnv<'a> {
    icons: &'a super::footer_mods::ModIconEnv,
    playback: crate::hover::LastHoverPlayback,
    classic: bool,
    max_combo: Option<u32>,
}

/// lazer: BeatmapLeaderboardScore.RankLabel: a container with one `Heading2` text (`#1`), sheared back, dark with a shadow-less text when
/// `dark_text`.
fn rank_label(tree: &mut Tree, parent: NodeId, p: &super::theme::OverlayColourProvider, rank_number: usize, dark_text: bool) -> NodeId {
    let label = named(tree, parent, "RankLabel");
    let num = crate::hud::util::osu_text(tree, label, &format!("#{rank_number}"), font(Typeface::Torus, 18.0, FontWeight::SemiBold));
    tree.set_shear(num, v2(-SHEAR.x, 0.0));
    centre(tree, num);
    tree.set_shadow(num, !dark_text);
    tree.set_colour(num, col(if dark_text { p.background3() } else { p.content1() }));
    label
}

/// lazer: BeatmapLeaderboardScore.ScoreComponentLabel (`name` over `value`, the value not sizing the label, an empty drawable `min_width` wide).
fn score_component_label(tree: &mut Tree, parent: NodeId, p: &super::theme::OverlayColourProvider, name: &str, value: &str, perfect: bool, min_width: f32) -> NodeId {
    let label = named(tree, parent, "ScoreComponentLabel");
    tree.set_auto_size_axes(label, Axes::BOTH);
    let content = tree.add(label, Kind::FillFlow);
    tree.set_type_name(content, "FillFlowContainer");
    tree.set_auto_size_axes(content, Axes::BOTH);
    tree.set_direction(content, FillDirection::Vertical);
    let title = crate::hud::util::osu_text(tree, content, name, font(Typeface::Torus, 12.0, FontWeight::SemiBold));
    tree.set_colour(title, col(p.content2()));
    let v = crate::hud::util::osu_text(tree, content, value, font(Typeface::Torus, 16.0, FontWeight::Regular));
    tree.set_bypass_auto_size_axes(v, Axes::X);
    // `Colours.Lime1` when perfect
    tree.set_colour(v, col(if perfect { crate::colour::from_hex("b2ff66") } else { Color4::new(1.0, 1.0, 1.0, 1.0) }));
    let empty = named(tree, content, "EmptyDrawable");
    tree.set_width(empty, min_width);
    label
}

/// lazer: UpdateableFlag(CountryCode.Unknown): a `DelayedLoadWrapper` holding a container with the `DrawableFlag` (`Flags/__`: offline, no
/// score has a country) and `new HoverClickSounds()`.
fn updateable_flag(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &RowEnv) -> NodeId {
    let flag = named(tree, parent, "UpdateableFlag");
    tree.set_anchor(flag, Anchor::CENTRE_LEFT);
    tree.set_origin(flag, Anchor::CENTRE_LEFT);
    tree.set_size(flag, v2(20.0, 14.0));
    let wrapper = named(tree, flag, "DelayedLoadWrapper");
    rel(tree, wrapper, Axes::BOTH);
    let c = tree.add(wrapper, Kind::Container);
    rel(tree, c, Axes::BOTH);
    let f = tree.add(c, Kind::Sprite);
    tree.set_type_name(f, "DrawableFlag");
    rel(tree, f, Axes::BOTH);
    tree.set_texture(f, env.icons.flag_unknown.clone());
    add_hover_sounds(tree, input, c, HoverSampleSet::Default, true, env.playback.clone(), Rc::new(Cell::new(true)));
    flag
}

/// lazer: BeatmapLeaderboardScore.load (`sheared` true: the row itself carries no shear in the oracle, the scroll container above has it, and
/// every text and the avatar are sheared back); `classic` is `ScoringMode.Classic` (200 wide right content instead of 170).
fn build_score_row(tree: &mut Tree, input: &mut InputManager, parent: NodeId, p: &super::theme::OverlayColourProvider, rank_number: usize, sc: &LeaderboardScore, env: &RowEnv) -> (NodeId, Vec<HoverFade>) {
    use super::grouping::ScoreRank;
    use super::panel_group::{rank_colour, rank_letter_colour};
    use super::ui::{fill_box, gradient_h};
    use crate::colour::darken;
    const CORNER: f32 = 10.0;
    const GRADE_WIDTH: f32 = 35.0;
    // lazer: BeatmapLeaderboardScore scoringMode.BindValueChanged: Standardised 170, Classic expanded_right_content_width
    let right_width: f32 = if env.classic { 200.0 } else { 170.0 };
    const RANK_LABEL_WIDTH: f32 = 40.0;
    let icons = env.icons;
    let rank = ScoreRank::from_code(&sc.rank).unwrap_or(ScoreRank::D);
    let rc = rank_colour(rank);
    let bg = p.background3();
    let clear = Color4::new(bg.r, bg.g, bg.b, 0.0);
    let unshear = v2(-SHEAR.x, 0.0);

    let row = named(tree, parent, "BeatmapLeaderboardScore");
    rel(tree, row, Axes::X);
    tree.set_height(row, LEADERBOARD_SCORE_HEIGHT);
    // `OsuClickableContainer` adds `new HoverClickSounds()` (the default sample set) before its content
    add_hover_sounds(tree, input, row, HoverSampleSet::Default, true, env.playback.clone(), Rc::new(Cell::new(true)));
    // its content container
    let content = tree.add(row, Kind::Container);
    rel(tree, content, Axes::BOTH);

    let body = tree.add(content, Kind::Container);
    rel(tree, body, Axes::BOTH);
    tree.set_masking(body, true);
    tree.set_corner_radius(body, CORNER);
    let back = fill_box(tree, body);
    tree.set_alpha(back, 0.4);
    tree.set_colour(back, col(bg));
    // lazer: BeatmapLeaderboardScore.updateState: the hovered colours are `Lighten(0.2f)` (`Multiply(1.2)`)
    let lift = |c: Color4| crate::colour::multiply(c, 1.2);
    let mut fades = vec![HoverFade { node: back, idle: col(bg), hover: col(lift(bg)) }];

    // rankLabelStandalone: highlightGradient (hidden: no highlight) and the `#1` label
    let standalone = tree.add(body, Kind::Container);
    tree.set_width(standalone, RANK_LABEL_WIDTH);
    tree.set_relative_size_axes(standalone, Axes::Y);
    tree.set_height(standalone, 1.0);
    let highlight = tree.add(standalone, Kind::Container);
    rel(tree, highlight, Axes::BOTH);
    tree.set_padding(highlight, MarginPadding { right: -10.0, ..MarginPadding::default() });
    tree.set_alpha(highlight, 0.0);
    fill_box(tree, highlight);
    let label = rank_label(tree, standalone, p, rank_number, false);
    rel(tree, label, Axes::BOTH);

    // centre content, between the rank label and the right content
    let centre_c = tree.add(body, Kind::Container);
    tree.set_name(centre_c, "Centre container");
    rel(tree, centre_c, Axes::BOTH);
    tree.set_padding(centre_c, MarginPadding { left: RANK_LABEL_WIDTH, right: right_width, ..MarginPadding::default() });
    let inner = tree.add(centre_c, Kind::Container);
    rel(tree, inner, Axes::BOTH);
    tree.set_masking(inner, true);
    tree.set_corner_radius(inner, CORNER);
    let fore = fill_box(tree, inner);
    tree.set_alpha(fore, 0.4);
    tree.set_colour(fore, col(p.background5()));
    fades.push(HoverFade { node: fore, idle: col(p.background5()), hover: col(lift(p.background5())) });
    // lazer: BeatmapLeaderboardScore's `CoverBackground` (`Colour = GradientHorizontal(White.Opacity(0.5), 222A27)`) with no cover picture offline:
    // `Users/CoverBackground.Cover` shows a `Box` with `GradientVertical(Black.Opacity(0.1), Black.Opacity(0.75))`, so the gradients multiply to a black
    // wash that is clearer at the top left
    let cover = tree.add(inner, Kind::Container);
    tree.set_type_name(cover, "CoverBackground");
    rel(tree, cover, Axes::BOTH);
    tree.set_shear(cover, unshear);
    tree.set_anchor(cover, Anchor::BOTTOM_LEFT);
    tree.set_origin(cover, Anchor::BOTTOM_LEFT);
    tree.set_colour(cover, gradient_h(Color4::new(1.0, 1.0, 1.0, 0.5), Color4::new(0.133, 0.165, 0.153, 1.0)));
    // `CoverBackground`: a `DelayedLoadUnloadWrapper` holding the `Cover`, which shows a box where there is no picture
    let cover_wrap = named(tree, cover, "DelayedLoadUnloadWrapper");
    rel(tree, cover_wrap, Axes::BOTH);
    let cover_inner = named(tree, cover_wrap, "Cover");
    rel(tree, cover_inner, Axes::BOTH);
    let cover_box = fill_box(tree, cover_inner);
    tree.set_colour(cover_box, gradient_v(Color4::new(0.0, 0.0, 0.0, 0.1), Color4::new(0.0, 0.0, 0.0, 0.75)));

    // the grid: avatar (auto), name and date (rest), statistics (auto)
    let grid = tree.add(inner, Kind::Grid);
    rel(tree, grid, Axes::BOTH);
    tree.set_grid_dimensions(grid, &[], &[Dimension::AUTO_SIZE, Dimension::DISTRIBUTED, Dimension::AUTO_SIZE]);

    // column 0: the avatar (`UpdateableAvatar`: a `DelayedLoadWrapper` > `ClickableAvatar`; no online user, so `Online/avatar-guest`) and the
    // rank label that fades in over it on hover (only in the narrow display modes, so it stays hidden)
    let c0 = tree.add_grid_cell(grid, 0, 0, Kind::Container);
    tree.set_auto_size_axes(c0, Axes::BOTH);
    tree.set_masking(c0, true);
    tree.set_corner_radius(c0, CORNER);
    let wrapper = named(tree, c0, "DelayedLoadWrapper");
    tree.set_size(wrapper, v2(AVATAR_SIZE, AVATAR_SIZE));
    add_clickable_avatar(tree, input, wrapper, icons.avatar_guest.clone(), unshear, 1.1, Some((env.playback.clone(), HoverSampleSet::Default)));
    let overlay = tree.add(c0, Kind::Container);
    rel(tree, overlay, Axes::BOTH);
    tree.set_alpha(overlay, 0.0);
    let ob = fill_box(tree, overlay);
    tree.set_colour(ob, col(Color4::new(0.0, 0.0, 0.0, 0.5)));
    let ol = rank_label(tree, overlay, p, rank_number, false);
    tree.set_auto_size_axes(ol, Axes::BOTH);
    centre(tree, ol);
    // lazer: the overlay is hidden (alpha 0) but its label still has its auto size when read (`CompositeDrawable.Size`)
    tree.settle_auto_size(ol);

    // column 1: flag, team flag and date over the name
    let c1 = tree.add_grid_cell(grid, 0, 1, Kind::FillFlow);
    tree.set_type_name(c1, "FillFlowContainer");
    centre_left(tree, c1);
    rel(tree, c1, Axes::X);
    tree.set_auto_size_axes(c1, Axes::Y);
    tree.set_direction(c1, FillDirection::Vertical);
    tree.set_padding(c1, MarginPadding { left: CORNER, right: CORNER, ..MarginPadding::default() });
    let top = tree.add(c1, Kind::FillFlow);
    tree.set_type_name(top, "FillFlowContainer");
    tree.set_shear(top, unshear);
    tree.set_direction(top, FillDirection::Horizontal);
    tree.set_spacing(top, v2(5.0, 5.0));
    tree.set_auto_size_axes(top, Axes::BOTH);
    tree.set_masking(top, true);
    updateable_flag(tree, input, top, env);
    // `UpdateableTeamFlag(Score.User.Team)`: no team, so `hideOnNull` makes it not present
    // shortcut: the team flag is an empty, hidden node (offline scores have no team), upgrade with online users
    let team = named(tree, top, "UpdateableTeamFlag");
    centre_left(tree, team);
    tree.set_size(team, v2(30.0, 15.0));
    tree.set_masking(team, true);
    tree.set_alpha(team, 0.0);
    let date = crate::hud::util::osu_text(tree, top, &super::humanize::short_relative(sc.id.date_ms, super::humanize::current_now_ms()), font(Typeface::Torus, 14.0, FontWeight::SemiBold));
    tree.set_type_name(date, "DateLabel");
    centre_left(tree, date);
    tree.set_colour(date, col(p.content2()));
    tree.set_use_full_glyph_height(date, false);
    let name = crate::hud::util::osu_text(tree, c1, &sc.name, font(Typeface::Torus, 18.0, FontWeight::SemiBold));
    tree.set_type_name(name, "TruncatingSpriteText");
    tree.set_truncate(name, true);
    tree.set_relative_size_axes(name, Axes::X);
    tree.set_width(name, 1.0);
    tree.set_shear(name, unshear);

    // column 2: combo and accuracy
    let c2 = tree.add_grid_cell(grid, 0, 2, Kind::Container);
    tree.set_anchor(c2, Anchor::CENTRE_RIGHT);
    tree.set_origin(c2, Anchor::CENTRE_RIGHT);
    tree.set_auto_size_axes(c2, Axes::BOTH);
    let stats = tree.add(c2, Kind::FillFlow);
    tree.set_type_name(stats, "FillFlowContainer");
    tree.set_name(stats, "Statistics container");
    tree.set_anchor(stats, Anchor::CENTRE_RIGHT);
    tree.set_origin(stats, Anchor::CENTRE_RIGHT);
    tree.set_padding(stats, MarginPadding { right: 10.0, ..MarginPadding::default() });
    tree.set_spacing(stats, v2(20.0, 0.0));
    tree.set_shear(stats, unshear);
    tree.set_auto_size_axes(stats, Axes::BOTH);
    tree.set_direction(stats, FillDirection::Horizontal);
    // lazer: ScoreInfoExtensions.IsPerfect: `MaxCombo == GetMaximumAchievableCombo()`
    score_component_label(tree, stats, p, "MAX COMBO", &format!("{}x", sc.combo), env.max_combo == Some(sc.combo), 60.0);
    score_component_label(tree, stats, p, "ACCURACY", &format!("{:.2}%", sc.accuracy * 100.0), sc.accuracy == 1.0, 55.0);

    // rightContent: rank gradient, grade strip, triangles, grade letter, score and mods
    let right = tree.add(body, Kind::Container);
    tree.set_name(right, "Right content");
    placed(tree, right, Anchor::TOP_RIGHT);
    tree.set_relative_size_axes(right, Axes::Y);
    tree.set_height(right, 1.0);
    tree.set_width(right, right_width);
    let rin = tree.add(right, Kind::Container);
    rel(tree, rin, Axes::BOTH);
    placed(tree, rin, Anchor::TOP_RIGHT);
    let g = tree.add(rin, Kind::Container);
    rel(tree, g, Axes::BOTH);
    tree.set_padding(g, MarginPadding { right: GRADE_WIDTH, ..MarginPadding::default() });
    let gb = fill_box(tree, g);
    tree.set_colour(gb, gradient_h(clear, rc));
    let sb = fill_box(tree, rin);
    tree.set_relative_size_axes(sb, Axes::Y);
    tree.set_width(sb, GRADE_WIDTH);
    placed(tree, sb, Anchor::TOP_RIGHT);
    tree.set_colour(sb, col(rc));
    // lazer: `new TrianglesV2 { SpawnRatio = 2, Velocity = 0.7f }` drawing from the framework's static `RNG`
    let tri = tree.add(rin, Kind::Triangles);
    tree.set_type_name(tri, "TrianglesV2");
    tree.triangles_mut(tri).velocity = 0.7;
    tree.set_triangles_spawn_ratio(tri, 2.0);
    tree.set_triangles_rng(tri, Box::new(crate::rng::next_single));
    rel(tree, tri, Axes::BOTH);
    placed(tree, tri, Anchor::TOP_RIGHT);
    tree.set_shear(tri, unshear);
    let dark = darken(rc, 0.2);
    tree.set_colour(tri, gradient_h(clear, dark));
    let strip = tree.add(rin, Kind::Container);
    tree.set_shear(strip, unshear);
    placed(tree, strip, Anchor::CENTRE_RIGHT);
    tree.set_relative_size_axes(strip, Axes::Y);
    tree.set_height(strip, 1.0);
    tree.set_width(strip, GRADE_WIDTH);
    let letter = crate::hud::util::osu_text(tree, strip, rank.letter(), font(Typeface::Venera, 14.0, FontWeight::Bold));
    centre(tree, letter);
    tree.set_spacing(letter, v2(-2.0, -2.0));
    tree.set_colour(letter, rank_letter_colour(rank));
    tree.set_shadow_colour(letter, Color4::new(0.0, 0.0, 0.0, 0.3));
    tree.set_shadow_offset(letter, v2(0.0, 0.08));
    tree.set_use_full_glyph_height(letter, false);
    // totalScoreBackground
    let tsb = tree.add(rin, Kind::Container);
    rel(tree, tsb, Axes::BOTH);
    centre_left(tree, tsb);
    tree.set_padding(tsb, MarginPadding { right: GRADE_WIDTH, ..MarginPadding::default() });
    let tmask = tree.add(tsb, Kind::Container);
    rel(tree, tmask, Axes::BOTH);
    tree.set_masking(tmask, true);
    tree.set_corner_radius(tmask, CORNER);
    let t1 = fill_box(tree, tmask);
    tree.set_colour(t1, gradient_h(clear, bg));
    fades.push(HoverFade { node: t1, idle: gradient_h(clear, bg), hover: gradient_h(lift(clear), lift(bg)) });
    let t2 = fill_box(tree, tmask);
    tree.set_colour(t2, gradient_h(clear, Color4::new(rc.r, rc.g, rc.b, 0.5)));
    let texts = tree.add(tmask, Kind::FillFlow);
    tree.set_type_name(texts, "FillFlowContainer");
    placed(tree, texts, Anchor::CENTRE_RIGHT);
    tree.set_auto_size_axes(texts, Axes::BOTH);
    tree.set_direction(texts, FillDirection::Vertical);
    tree.set_padding(texts, MarginPadding { left: CORNER, right: CORNER, ..MarginPadding::default() });
    tree.set_spacing(texts, v2(0.0, -2.0));
    // `OsuFont.Style.Subtitle.With(weight: Light, fixedWidth: true)`
    let score = crate::hud::util::osu_text(tree, texts, &super::panel_group::group_digits(sc.score), font(Typeface::Torus, 28.0, FontWeight::Light).with_fixed_width(true));
    placed(tree, score, Anchor::TOP_RIGHT);
    tree.set_use_full_glyph_height(score, false);
    tree.set_spacing(score, v2(-1.5, -1.5));
    tree.set_shear(score, unshear);
    // lazer: BeatmapLeaderboardScore.updateModDisplay: `new ModIcon(mod) { Scale = 0.3, Height = MOD_ICON_SIZE.Y * 3 / 4 }` in `modsContainer`
    let mods = score_mods(&sc.mods);
    let flow = tree.add(texts, Kind::FillFlow);
    tree.set_type_name(flow, "FillFlowContainer");
    placed(tree, flow, Anchor::TOP_RIGHT);
    tree.set_auto_size_axes(flow, Axes::BOTH);
    tree.set_direction(flow, FillDirection::Horizontal);
    tree.set_spacing(flow, v2(-10.0, 0.0));
    tree.set_shear(flow, unshear);
    if !mods.is_empty() {
        tree.set_padding(flow, MarginPadding { top: 4.0, ..MarginPadding::default() });
        for m in super::footer_mods::as_ordered(&mods) {
            let icon = super::footer_mods::add_mod_icon(tree, flow, m, icons, false);
            tree.set_scale(icon, v2(0.3, 0.3));
            tree.set_height(icon, 80.0 * 3.0 / 4.0);
        }
    }
    (row, fades)
}

/// A node whose colour follows the row's hover (`BeatmapLeaderboardScore.updateState`, 200 ms OutQuint).
struct HoverFade {
    node: NodeId,
    idle: ColourInfo,
    hover: ColourInfo,
}

/// The mods of a score's `mods` text (two-letter acronyms without spaces), the ones the mod table knows.
fn score_mods(text: &str) -> Vec<crate::mod_select::model::Mod> {
    let mut out = Vec::new();
    let b = text.as_bytes();
    let mut i = 0;
    while i + 2 <= b.len() {
        if let Some(def) = text.get(i..i + 2).and_then(|a| crate::mod_select::model::ModDef::find(a)) {
            out.push(crate::mod_select::model::Mod::new(def));
        }
        i += 2;
    }
    out
}
