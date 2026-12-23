//! `SoloResultsScreen`: the results screen of a local play (the score panels, the statistics panel, the bottom bar).
//!
//! lazer: osu.Game/Screens/Ranking/ResultsScreen.cs ResultsScreen (+ VerticalScrollContainer), SoloResultsScreen.cs
//!
//! shortcut: `FetchScores` / `FetchNextPage` are online leaderboard fetches; offline the screen shows the played score alone and the app
//! may add other local scores with [`ResultsScreen::add_scores`] (LEAD: lazer's local leaderboard scope would list the beatmap's other
//! local scores here). The hold of `HotkeyRetryOverlay` (the quick-retry key's progress) and the `OverlayActivationMode` medal gate are the app's.

use super::collections::Collections;
pub use super::collections::Manager as CollectionManager;
use super::buttons::{favourite_button, replay_download_button, AnimatedButton, RetryButton};
use super::data::ResultsScore;
use super::events::ResultsEvent;
use super::hotkey_retry::HotkeyRetryOverlay;
use super::panel::PanelState;
use super::panel_list::ScorePanelList;
use super::scroll::Scroll;
use super::stats_panel::{StatsPanel, SIDE_PADDING};
use super::util::*;
use super::Env;
use crate::actions::GlobalAction;
use osu_ui::grid::Dimension;
use osu_ui::*;
use std::cell::RefCell;
use std::rc::Rc;

/// `BACKGROUND_BLUR`
const BACKGROUND_BLUR: f32 = 10.0;
/// `TwoLayerButton.SIZE_EXTENDED.Y`
const BOTTOM_HEIGHT: f32 = 50.0;
/// `768 - TwoLayerButton.SIZE_EXTENDED.Y`
const SCREEN_HEIGHT: f32 = 768.0 - BOTTOM_HEIGHT;

/// The properties lazer's callers set on the screen (`AllowRetry`, `IsLocalPlay`, the `Player` it was pushed from).
#[derive(Clone, Copy, Debug)]
pub struct ScreenConfig {
    pub allow_retry: bool,
    pub allow_watching_replay: bool,
    pub is_local_play: bool,
    /// the screen follows a `Player` (a play just ended): the panel flairs and the retry button exist
    pub has_player: bool,
    /// the `Player` the screen follows is a `ReplayPlayer` (`player is ReplayPlayer`)
    pub replay_player: bool,
}

impl Default for ScreenConfig {
    fn default() -> Self {
        ScreenConfig { allow_retry: false, allow_watching_replay: true, is_local_play: false, has_player: false, replay_player: false }
    }
}

#[derive(Clone, Copy, Debug)]
enum Cmd {
    Toggle,
    Back,
}

pub struct ResultsScreen {
    pub root: NodeId,
    pub scroll: Scroll,
    /// `VerticalScrollContainer.content`
    vcontent: NodeId,
    pub stats: StatsPanel,
    pub list: ScorePanelList,
    detached: NodeId,
    bottom: NodeId,
    pub buttons: NodeId,
    retry: Option<RetryButton>,
    /// `HotkeyRetryOverlay`, when the screen allows the quick retry
    hotkey_retry: Option<HotkeyRetryOverlay>,
    /// `rankApplauseSound`
    applause_sound: Option<NodeId>,
    /// the other buttons of the bottom bar
    bottom_buttons: Vec<AnimatedButton>,
    collections: Collections,
    /// the first of `bottom_buttons` is the replay button
    replay_button: bool,
    pub score: Rc<ResultsScore>,
    /// the index of the panel that was moved out of the list for the statistics
    detached_panel: Option<usize>,
    inbox: Rc<RefCell<Vec<Cmd>>>,
    entered: bool,
}

impl ResultsScreen {
    /// `new SoloResultsScreen(score)` and its `load`.
    pub fn new(tree: &mut Tree, env: &mut Env, parent: NodeId, score: Rc<ResultsScore>, cfg: ScreenConfig, now: f64) -> ResultsScreen {
        let root = class(tree, parent, "SoloResultsScreen");
        centre(tree, root);
        rel_both(tree, root);
        let popover = class(tree, root, "PopoverContainer");
        rel_both(tree, popover);
        let inner = container(tree, popover);
        rel_both(tree, inner);
        let grid = tree.add(inner, Kind::Grid);
        rel_both(tree, grid);
        tree.set_grid_dimensions(grid, &[Dimension::DISTRIBUTED, Dimension::AUTO_SIZE], &[]);

        // VerticalScrollContainer { RelativeSizeAxes = Both, ScrollbarVisible = false }
        let cell = tree.add_grid_cell(grid, 0, 0, Kind::Container);
        tree.set_type_name(cell, "VerticalScrollContainer");
        rel_both(tree, cell);
        let mut scroll = Scroll::on(tree, env.input, cell, false);
        // Masking = false
        tree.set_masking(cell, false);
        scroll.set_scrollbar_visible(false);
        // OnScroll: the container takes the wheel without scrolling (the score panel list scrolls sideways)
        tree.set_input(cell, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        // (and the framework's `OnMouseDown` / `OnDragStart` of the base class)
        let drag = scroll.handle.clone();
        env.input.set_handler(cell, Box::new(move |tree, _ctx, e| matches!(e.kind, EventKind::Scroll { .. }) || drag.handle(tree, e)));
        let vcontent = container(tree, scroll.content);
        tree.set_relative_size_axes(vcontent, Axes::X);
        tree.set_width(vcontent, 1.0);
        tree.set_height(vcontent, SCREEN_HEIGHT);
        let child = container(tree, vcontent);
        rel_both(tree, child);

        let stats = StatsPanel::new(tree, env, child, Some(score.clone()));
        let mut list = ScorePanelList::new(tree, env.input, child);
        let detached = container(tree, child);
        rel_both(tree, detached);

        // the bottom panel
        let bottom = tree.add_grid_cell(grid, 1, 0, Kind::Container);
        tree.set_type_name(bottom, "Container");
        anchor_origin(tree, bottom, Anchor::BOTTOM_LEFT);
        tree.set_relative_size_axes(bottom, Axes::X);
        tree.set_width(bottom, 1.0);
        tree.set_height(bottom, BOTTOM_HEIGHT);
        tree.set_alpha(bottom, 0.0);
        let bg = fill_box(tree, bottom);
        tree.set_colour(bg, col(hex("#333")));
        let buttons = flow(tree, bottom, FillDirection::Horizontal, Axes::BOTH);
        centre(tree, buttons);
        tree.set_spacing(buttons, v2(5.0, 5.0));

        // DismissOnMouseDownContainer of the PopoverContainer
        let dismiss = class(tree, popover, "DismissOnMouseDownContainer");
        rel_both(tree, dismiss);
        // `InternalChild = new PopoverContainer { ... }` in the screen's `load`: the screen is loading, so `AddInternal` loads the whole
        // subtree at once; what is added to it afterwards (the score panel, the buttons) is alive after its parent's next life check
        tree.load_now(popover);

        // only show flair / animation when arriving after watching a play that isn't autoplay.
        let should_flair = cfg.has_player && !score.is_bot;
        list.add_score(tree, env, score.clone(), should_flair, now);
        list.select(tree, env, Some(score.id), now);

        let mut bottom_buttons = Vec::new();
        if cfg.allow_watching_replay {
            bottom_buttons.push(replay_download_button(tree, env, buttons, 300.0));
        }
        let mut retry = None;
        if cfg.has_player && cfg.allow_retry {
            retry = Some(RetryButton::new(tree, env, buttons, 300.0, cfg.replay_player));
        }
        // `allowHotkeyRetry`: (`AllowWatchingReplay` and `player is ReplayPlayer`) or (`player != null && AllowRetry`); added after the popover
        // lazer: osu.Game/Screens/Ranking/ResultsScreen.cs ResultsScreen.load
        let hotkey_retry = ((cfg.allow_watching_replay && cfg.has_player && cfg.replay_player) || (cfg.has_player && cfg.allow_retry)).then(|| HotkeyRetryOverlay::add(tree, root));
        let popovers = crate::popover::PopoverContainer::adopt(tree, env.input, popover, inner, dismiss);
        let collections = Collections::new(tree, env, buttons, popovers);
        if score.beatmap.set_online_id > 0 {
            bottom_buttons.push(favourite_button(tree, env, buttons));
        }

        let inbox: Rc<RefCell<Vec<Cmd>>> = Rc::default();
        {
            let sink = inbox.clone();
            tree.set_input(root, InputProps { handle_non_positional_input: true, key_binding_handler: true, ..InputProps::DEFAULT });
            env.input.set_handler(
                root,
                Box::new(move |_tree, _ctx, e| match e.kind {
                    // ResultsScreen.OnPressed
                    EventKind::KeyBindingPress { action, repeat } => {
                        if repeat {
                            return false;
                        }
                        if action == GlobalAction::Select.id() {
                            sink.borrow_mut().push(Cmd::Toggle);
                            return true;
                        }
                        // OsuScreen.OnBackButton, reached through the back button / escape
                        if action == GlobalAction::Back.id() {
                            sink.borrow_mut().push(Cmd::Back);
                            return true;
                        }
                        false
                    }
                    _ => false,
                }),
            );
        }
        ResultsScreen { root, scroll, vcontent, stats, list, detached, bottom, buttons, retry, hotkey_retry, applause_sound: None, bottom_buttons, collections, replay_button: cfg.allow_watching_replay, score, detached_panel: None, inbox, entered: false }
    }

    pub fn node(&self) -> NodeId {
        self.root
    }

    /// Whether the screen has a `HotkeyRetryOverlay` (the quick-retry key does something here).
    pub fn has_hotkey_retry(&self) -> bool {
        self.hotkey_retry.is_some()
    }

    /// The host's `HoldToConfirmContainer.Progress` of the overlay (0 to 1): its black fill.
    pub fn set_hotkey_retry_progress(&self, tree: &mut Tree, progress: f64) {
        if let Some(o) = &self.hotkey_retry {
            o.set_progress(tree, progress);
        }
    }

    /// `OnEntering`
    pub fn enter(&mut self, tree: &mut Tree, env: &mut Env) {
        if self.entered {
            return;
        }
        self.entered = true;
        env.out.push(ResultsEvent::Background { blur: BACKGROUND_BLUR, dim_gray: 0.5, duration: crate::fast_mode::duration(250.0), easing: Easing::None });
        tree.apply_op(self.bottom, Op::FadeTo { alpha: 1.0, duration: crate::fast_mode::duration(250.0), easing: Easing::None });
        env.out.play(&mut *env.rep, "UI/overlay-pop-in", 1.0);
    }

    pub fn set_total_scores(&mut self, tree: &mut Tree, now: f64, total_for: impl Fn(u64) -> Option<i64>) {
        self.list.set_total_scores(tree, now, total_for);
    }

    // lazer: PerformanceStatistic.setPerformanceValue receives the asynchronous answer.
    pub fn set_calculated_pp(&mut self, now: f64, pp: f64) {
        if self.score.pp.is_none() && pp.is_finite() {
            Rc::make_mut(&mut self.score).pp_calculated = Some(pp);
            self.list.set_calculated_pp(now, self.score.id, pp);
        }
    }

    /// The performance chart's calculation of the played score finished (see `ResultsScore::breakdown_pending`).
    pub fn set_performance(&mut self, tree: &mut Tree, breakdown: super::data::PerformanceBreakdown) {
        self.stats.set_performance(tree, breakdown);
    }

    /// The played score's modded star rating arrived (calculated in the background; until then its panel shows the stored rating).
    pub fn set_stars(&mut self, tree: &mut Tree, stars: f64, now: f64) {
        Rc::make_mut(&mut self.score).beatmap.stars = stars;
        self.list.set_stars(tree, now, self.score.id, stars);
    }

    /// `ScorePanelList.SelectedScore.Value = id`
    pub fn select_score(&mut self, tree: &mut Tree, env: &mut Env, id: u64, now: f64) {
        self.list.select(tree, env, Some(id), now);
    }

    /// The other scores of the beatmap's local leaderboard (`addScores`).
    pub fn add_scores(&mut self, tree: &mut Tree, env: &mut Env, scores: Vec<Rc<ResultsScore>>, now: f64) {
        for s in scores {
            let idx = self.list.add_score(tree, env, s, false, now);
            if self.detached_panel.is_some() {
                // `panel.Alpha = 0` while a panel is detached
                tree.set_alpha(self.list.panels[idx].root, 0.0);
            }
        }
    }

    /// `StatisticsPanel.ToggleVisibility()`
    pub fn toggle_statistics(&mut self, tree: &mut Tree, env: &mut Env, now: f64) {
        let v = !self.stats.is_visible();
        self.stats.set_visible(tree, env, v);
        self.on_statistics_state_changed(tree, env, v, now);
    }

    /// Set the played difficulty and the locally editable collection list.
    pub fn set_collections(&mut self, tree: &mut Tree, md5: &str, list: &[crate::song_select::data::CollectionInfo]) {
        self.collections.set(tree, md5, list);
    }

    /// While this is open, text entry and shortcuts go to the editor above the results.
    pub fn collection_manager(&mut self) -> Option<&mut CollectionManager> {
        self.collections.manager.as_mut().filter(|m| m.visible())
    }

    pub fn collection_editor(&self) -> Option<&crate::song_select::collections::ManageCollectionsDialog> {
        self.collections.manager.as_ref().and_then(|m| m.editor())
    }

    /// `OnBackButton`: hide the statistics first; otherwise the screen exits.
    pub fn on_back_button(&mut self, tree: &mut Tree, env: &mut Env, now: f64) {
        if self.collections.close(tree) {
            return;
        }
        if self.stats.is_visible() {
            self.stats.set_visible(tree, env, false);
            self.on_statistics_state_changed(tree, env, false, now);
        } else {
            // lazer: OsuScreen.cs OsuScreen.OnExiting (`sampleExit`): ResultsScreen is `ValidForResume` and plays the exit sound
            env.out.push(ResultsEvent::Sound(crate::report::screen_back()));
            env.out.push(ResultsEvent::Back);
        }
    }

    /// `onStatisticsStateChanged`
    fn on_statistics_state_changed(&mut self, tree: &mut Tree, env: &mut Env, visible: bool, now: f64) {
        env.out.push(ResultsEvent::StatisticsToggled { shown: visible });
        if visible {
            let selected = self.list.selected().expect("statistics shown without a selected score");
            let idx = self.list.panel_index_of(selected).expect("selected score without a panel");
            let panel_root = self.list.panels[idx].root;
            // Detach the panel in its original location, and move into the desired location in the local container.
            let screen_pos = tree.screen_space_draw_quad(panel_root).tl;
            self.list.detach(tree, idx);
            tree.attach(self.detached, panel_root);
            // Move into its original location in the local container first, then to the final location.
            let orig = tree.to_local_space(self.detached, screen_pos).x;
            let s = tree.apply_op(panel_root, Op::MoveToX { x: orig, duration: 0.0, easing: Easing::None });
            let s = tree.seq_then(s, 0.0);
            tree.seq_append_op(s, Op::MoveToX { x: SIDE_PADDING, duration: 400.0, easing: Easing::OutElasticQuarter });
            // Hide contracted panels.
            for p in &self.list.panels {
                if p.state() == PanelState::Contracted {
                    tree.apply_op(p.root, Op::FadeOut { duration: 150.0, easing: Easing::OutQuint });
                }
            }
            self.list.set_handle_input(tree, false);
            // Dim background.
            env.out.push(ResultsEvent::Background { blur: BACKGROUND_BLUR, dim_gray: 0.4, duration: 400.0, easing: Easing::OutQuint });
            self.detached_panel = Some(idx);
        } else if let Some(idx) = self.detached_panel.take() {
            let panel_root = self.list.panels[idx].root;
            let screen_pos = tree.screen_space_draw_quad(panel_root).tl;
            // Remove from the local container and re-attach.
            tree.detach(panel_root);
            self.list.attach(tree, idx);
            // Move into its original location in the attached container first, then to the final location.
            let parent = tree.node(panel_root).parent.expect("panel without parent");
            let orig = tree.to_local_space(parent, screen_pos).x;
            let s = tree.apply_op(panel_root, Op::MoveToX { x: orig, duration: 0.0, easing: Easing::None });
            let s = tree.seq_then(s, 0.0);
            tree.seq_append_op(s, Op::MoveToX { x: 0.0, duration: 250.0, easing: Easing::OutElasticQuarter });
            // Show contracted panels.
            for p in &self.list.panels {
                if p.state() == PanelState::Contracted {
                    tree.apply_op(p.root, Op::FadeIn { duration: 150.0, easing: Easing::OutQuint });
                }
            }
            self.list.set_handle_input(tree, true);
            // Un-dim background.
            env.out.push(ResultsEvent::Background { blur: BACKGROUND_BLUR, dim_gray: 0.5, duration: 250.0, easing: Easing::OutQuint });
        }
        let _ = now;
    }

    /// lazer: `ReplayDownloadButton.OnPressed` (`GlobalAction.SaveReplay`, F1): trigger the bottom replay button
    /// as its hotkey does (a click; without a local replay the button is disabled and nothing happens).
    pub fn trigger_replay_button(&self, tree: &mut Tree) {
        if self.replay_button
            && let Some(b) = self.bottom_buttons.first()
        {
            b.trigger_click(tree);
        }
    }

    /// Whether the selected score has a replay to watch (`ReplayDownloadButton.State` is `LocallyAvailable`): the button works then.
    pub fn set_replay_available(&self, tree: &mut Tree, available: bool) {
        self.stats.set_replay_local(tree, available && self.replay_button);
        if self.replay_button
            && let Some(b) = self.bottom_buttons.first()
        {
            b.set_replay_local(tree, available);
        }
    }

    /// `Update` of the screen and of its children, before the tree's update.
    pub fn update(&mut self, tree: &mut Tree, env: &mut Env, now: f64) {
        self.enter(tree, env);
        // VerticalScrollContainer.Update
        let draw_h = tree.draw_size(self.scroll.root).y;
        tree.set_height(self.vcontent, SCREEN_HEIGHT.max(draw_h));
        self.list.update(tree, env, now);
        if self.list.take_post_expand() {
            self.toggle_statistics(tree, env, now);
        }
        for _ in 0..self.stats.take_clicks() {
            self.toggle_statistics(tree, env, now);
        }
        self.stats.update(tree, env);
        if let Some(rank) = env.out.take_applause() {
            self.play_applause(tree, rank);
        }
        if let Some(r) = &self.retry {
            r.update(tree, env);
        }
        self.collections.update(tree, env, self.root, now);
        for b in &self.bottom_buttons {
            b.update(tree);
        }
        // `ReplayDownloadButton.button.Action` for `DownloadState.LocallyAvailable`
        if self.replay_button && self.bottom_buttons.first().is_some_and(|b| b.take_clicks() > 0) {
            env.out.push(ResultsEvent::WatchReplay);
        }
        let cmds: Vec<Cmd> = self.inbox.borrow_mut().drain(..).collect();
        for c in cmds {
            match c {
                Cmd::Toggle => {
                    if self.list.selected().is_some() {
                        self.toggle_statistics(tree, env, now);
                    }
                }
                Cmd::Back => self.on_back_button(tree, env, now),
            }
        }
    }

    /// `PlayApplause`: the previous sample is disposed, the new `PoolableSkinnableSample` is added to the screen (the sound itself is the host's).
    /// The Argon skin has only the `Results/applause-*` file; a legacy skin would put `applause` before it for a rank of B or better.
    fn play_applause(&mut self, tree: &mut Tree, rank: super::data::ScoreRank) {
        if let Some(old) = self.applause_sound.take() {
            tree.remove(old);
        }
        let file = rank.applause_sample();
        let sample = class(tree, self.root, "PoolableSkinnableSample");
        let audio = class(tree, sample, "AudioContainer");
        rel_both(tree, audio);
        let inner = container(tree, audio);
        rel_both(tree, inner);
        let d = class(tree, inner, "DrawableSample");
        tree.set_name(d, file);
        self.applause_sound = Some(sample);
    }

    /// `UpdateAfterChildren` of the scroll containers.
    pub fn update_after_children(&mut self, tree: &mut Tree, elapsed: f64) {
        self.stats.update_after_children(tree);
        self.list.update_after_children(tree, elapsed);
        self.scroll.update_after_children(tree, elapsed);
        self.collections.after_children(tree, elapsed);
    }
}
