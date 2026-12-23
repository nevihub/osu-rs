//! `ScorePanelList`: the scrolling row of score panels, one expanded and the rest contracted.
//!
//! lazer: osu.Game/Screens/Ranking/ScorePanelList.cs ScorePanelList (+ Flow, Scroll)

use super::events::ResultsEvent;
use super::panel::{PanelClick, PanelState, ScorePanel, CONTRACTED_WIDTH, EXPANDED_WIDTH};
use super::scroll::Scroll;
use super::util::*;
use super::Env;
use osu_ui::*;
use std::cell::RefCell;
use std::rc::Rc;

/// Normal spacing between all panels.
const PANEL_SPACING: f32 = 5.0;
/// Spacing around both sides of the expanded panel. This is added on top of `PANEL_SPACING`.
const EXPANDED_PANEL_SPACING: f32 = 15.0;
/// Minimum distance from either end point of the list that the list can be considered scrolled to the end point.
const SCROLL_ENDPOINT_DISTANCE: f64 = 100.0;

#[derive(Clone, Copy, Debug)]
enum ListCmd {
    Left,
    Right,
}

pub struct ScorePanelList {
    pub root: NodeId,
    pub scroll: Scroll,
    /// the `Flow`
    pub flow: NodeId,
    pub panels: Vec<ScorePanel>,
    selected: Option<u64>,
    /// the index into `panels` of the expanded panel
    expanded: Option<usize>,
    loaded: bool,
    handle_input: bool,
    /// the scroll offset `ScheduleAfterChildren` sets once the layout is done
    scroll_to: Option<f64>,
    instant_scroll_target: Option<f64>,
    inbox: Rc<RefCell<Vec<ListCmd>>>,
    /// `PostExpandAction` was asked for
    post_expand: bool,
}

impl ScorePanelList {
    pub fn new(tree: &mut Tree, input: &mut InputManager, parent: NodeId) -> ScorePanelList {
        let root = class(tree, parent, "ScorePanelList");
        rel_both(tree, root);
        let scroll = Scroll::new(tree, input, root, "Scroll", true);
        rel_both(tree, scroll.root);
        // it sits in the screen's vertical `VerticalScrollContainer`: a drag mostly up or down is that container's
        scroll.handle.set_parent(Some(false));
        let flow = tree.add(scroll.content, Kind::FillFlow);
        tree.set_type_name(flow, "Flow");
        centre(tree, flow);
        tree.set_direction(flow, FillDirection::Horizontal);
        tree.set_spacing(flow, v2(PANEL_SPACING, 0.0));
        tree.set_auto_size_axes(flow, Axes::BOTH);

        let inbox: Rc<RefCell<Vec<ListCmd>>> = Rc::default();
        {
            let sink = inbox.clone();
            tree.set_input(root, InputProps { handle_non_positional_input: true, ..InputProps::DEFAULT });
            input.set_handler(
                root,
                Box::new(move |_tree, _ctx, e| match e.kind {
                    EventKind::KeyDown { key, .. } if key == Key::parse("Left") => {
                        sink.borrow_mut().push(ListCmd::Left);
                        true
                    }
                    EventKind::KeyDown { key, .. } if key == Key::parse("Right") => {
                        sink.borrow_mut().push(ListCmd::Right);
                        true
                    }
                    _ => false,
                }),
            );
        }
        ScorePanelList { root, scroll, flow, panels: Vec::new(), selected: None, expanded: None, loaded: false, handle_input: true, scroll_to: None, instant_scroll_target: None, inbox, post_expand: false }
    }

    /// `SelectedScore.Value`
    pub fn selected(&self) -> Option<u64> {
        self.selected
    }

    pub fn is_empty(&self) -> bool {
        self.panels.is_empty()
    }

    /// `AddScore(score, isNewLocalScore)`: the index of the panel.
    pub fn add_score(&mut self, tree: &mut Tree, env: &mut Env, score: Rc<super::data::ResultsScore>, is_new_local_score: bool, now: f64) -> usize {
        let panel = ScorePanel::new(tree, env, self.flow, score, is_new_local_score);
        self.panels.push(panel);
        let idx = self.panels.len() - 1;
        if self.loaded {
            self.display_score(tree, env, idx, now);
        }
        idx
    }

    /// `SelectedScore.Value = id`
    pub fn select(&mut self, tree: &mut Tree, env: &mut Env, id: Option<u64>, now: f64) {
        if self.selected == id {
            return;
        }
        let old = self.selected;
        self.selected = id;
        if self.loaded {
            self.selected_score_changed(tree, env, old, now);
        }
    }

    pub(super) fn set_calculated_pp(&mut self, now: f64, id: u64, pp: f64) {
        if let Some(panel) = self.panels.iter_mut().find(|p| p.score.id == id) {
            panel.set_calculated_pp(now, pp);
        }
    }

    /// The star rating of the score with `id` arrived after its panel was built.
    pub(super) fn set_stars(&mut self, tree: &mut Tree, now: f64, id: u64, stars: f64) {
        if let Some(panel) = self.panels.iter_mut().find(|p| p.score.id == id) {
            panel.set_stars(tree, now, stars);
        }
    }

    pub(super) fn set_total_scores(&mut self, tree: &mut Tree, now: f64, total_for: impl Fn(u64) -> Option<i64>) {
        for panel in &mut self.panels {
            if let Some(total) = total_for(panel.score.id) {
                panel.set_total_score(tree, now, total);
                tree.set_layout_position(panel.tracking, -(total as f32));
            }
        }
        if let Some(i) = self.expanded {
            self.instant_scroll_target = None;
            self.scroll_to = Some((self.flow_index(i) as f32 * (CONTRACTED_WIDTH + PANEL_SPACING)) as f64);
        }
    }

    /// The panels in the flow's order: `OrderByDescending(layout position)` (the total score), `ThenBy(OnlineID)`.
    fn order(&self) -> Vec<usize> {
        let mut o: Vec<usize> = (0..self.panels.len()).collect();
        o.sort_by(|&a, &b| self.panels[b].score.total_score.cmp(&self.panels[a].score.total_score).then(a.cmp(&b)));
        o
    }

    pub fn panel_index_of(&self, id: u64) -> Option<usize> {
        self.panels.iter().position(|p| p.score.id == id)
    }

    /// `Flow.GetPanelIndex`
    fn flow_index(&self, panel: usize) -> usize {
        self.order().iter().position(|&p| p == panel).unwrap_or(0)
    }

    fn display_score(&mut self, tree: &mut Tree, env: &mut Env, idx: usize, now: f64) {
        // flow.SetLayoutPosition(trackingContainer, score.TotalScore) with the flow sorting by descending position
        let p = &self.panels[idx];
        tree.set_layout_position(p.tracking, -(p.score.total_score as f32));
        // trackingContainer.Show()
        tree.set_alpha(p.tracking, 1.0);
        let id = p.score.id;
        if self.selected == Some(id) {
            self.selected_score_changed(tree, env, None, now);
        } else if let (Some(e), Some(i)) = (self.expanded, Some(idx)) {
            // a panel added before the expanded one: keep the scroll position relative to it
            if self.flow_index(i) < self.flow_index(e) {
                let stride = (CONTRACTED_WIDTH + PANEL_SPACING) as f64;
                if let Some(target) = self.scroll_to.as_mut() {
                    *target += stride;
                } else {
                    self.instant_scroll_target = Some(self.instant_scroll_target.unwrap_or(self.scroll.target) + stride);
                }
            }
        }
    }

    /// `selectedScoreChanged`: contract the old panel, expand the new one, scroll to it.
    fn selected_score_changed(&mut self, tree: &mut Tree, env: &mut Env, old: Option<u64>, now: f64) {
        if let Some(o) = old.filter(|&o| Some(o) != self.selected)
            && let Some(i) = self.panel_index_of(o)
        {
            self.panels[i].set_state(tree, env, PanelState::Contracted, now);
            tree.set_margin(self.panels[i].tracking, MarginPadding::ZERO);
        }
        let Some(id) = self.selected else {
            self.expanded = None;
            return;
        };
        let Some(i) = self.panel_index_of(id) else {
            self.expanded = None;
            return;
        };
        self.expanded = Some(i);
        tree.set_margin(self.panels[i].tracking, MarginPadding { left: EXPANDED_PANEL_SPACING, right: EXPANDED_PANEL_SPACING, ..MarginPadding::ZERO });
        self.panels[i].set_state(tree, env, PanelState::Expanded, now);
        env.out.push(ResultsEvent::ScoreSelected { id });
        // ScheduleAfterChildren: scroll to the new panel, accounting for the centre anchor/origins of panels
        self.scroll_to = Some((self.flow_index(i) as f32 * (CONTRACTED_WIDTH + PANEL_SPACING)) as f64);
    }

    /// `Update` of the list and of the panels (`LoadComplete`, the flow's padding, the keys, the clicks).
    pub fn update(&mut self, tree: &mut Tree, env: &mut Env, now: f64) {
        if !self.loaded && tree.node(self.root).loaded() {
            self.loaded = true;
            for i in 0..self.panels.len() {
                self.display_score(tree, env, i, now);
            }
            // SelectedScore.BindValueChanged(selectedScoreChanged, true)
            self.selected_score_changed(tree, env, None, now);
        }
        // Add padding to both sides such that the centre of an expanded panel on either side is in the middle of the screen.
        let mut offset = tree.draw_size(self.root).x / 2.0;
        if self.selected.is_some() {
            offset -= EXPANDED_WIDTH / 2.0 + EXPANDED_PANEL_SPACING;
        } else {
            offset -= CONTRACTED_WIDTH / 2.0;
        }
        tree.set_padding(self.flow, MarginPadding { left: offset, right: offset, ..MarginPadding::ZERO });

        let cmds: Vec<ListCmd> = self.inbox.borrow_mut().drain(..).collect();
        for c in cmds {
            if let Some(e) = self.expanded {
                let order = self.order();
                let pos = order.iter().position(|&p| p == e).unwrap_or(0);
                let target = match c {
                    ListCmd::Left => pos.checked_sub(1),
                    ListCmd::Right => (pos + 1 < order.len()).then_some(pos + 1),
                };
                if let Some(t) = target {
                    let id = self.panels[order[t]].score.id;
                    self.select(tree, env, Some(id), now);
                }
            }
        }

        let mut expand: Option<u64> = None;
        for i in 0..self.panels.len() {
            match self.panels[i].update(tree, env, now) {
                PanelClick::None => {}
                PanelClick::Expand => expand = Some(self.panels[i].score.id),
                PanelClick::PostExpand => self.post_expand = true,
            }
        }
        if let Some(id) = expand {
            // ScorePanel.State = Expanded; StateChanged -> SelectedScore.Value = Score
            self.select(tree, env, Some(id), now);
        }
    }

    /// `PostExpandAction` was invoked since the last call.
    pub fn take_post_expand(&mut self) -> bool {
        std::mem::take(&mut self.post_expand)
    }

    /// `Scroll.UpdateAfterChildren` and the list's `ScheduleAfterChildren`.
    pub fn update_after_children(&mut self, tree: &mut Tree, elapsed: f64) {
        if let Some(t) = self.instant_scroll_target.take() {
            self.scroll.scroll_to(tree, t, false);
        }
        self.scroll.update_after_children(tree, elapsed);
        if let Some(off) = self.scroll_to.take() {
            self.scroll.scroll_to(tree, off, true);
        }
    }

    /// `HandleInput = value` (also shows or hides the scrollbar)
    pub fn set_handle_input(&mut self, tree: &mut Tree, v: bool) {
        self.handle_input = v;
        self.scroll.set_scrollbar_visible(v);
        tree.set_input(self.root, InputProps { handle_non_positional_input: true, propagate_input: v, ..InputProps::DEFAULT });
    }

    pub fn handle_input(&self) -> bool {
        self.handle_input
    }

    /// `IsScrolledToStart`
    pub fn is_scrolled_to_start(&self, tree: &Tree) -> bool {
        !self.panels.is_empty() && self.all_panels_visible(tree) && self.scroll.scrollable_extent(tree) > 0.0 && self.scroll.current <= SCROLL_ENDPOINT_DISTANCE
    }

    /// `IsScrolledToEnd`
    pub fn is_scrolled_to_end(&self, tree: &Tree) -> bool {
        !self.panels.is_empty() && self.all_panels_visible(tree) && self.scroll.scrollable_extent(tree) > 0.0 && self.scroll.is_scrolled_to_end(tree, SCROLL_ENDPOINT_DISTANCE)
    }

    pub fn all_panels_visible(&self, tree: &Tree) -> bool {
        self.panels.iter().all(|p| tree.node(p.tracking).is_present())
    }

    /// `Detach(panel)`: the panel leaves its tracking container.
    pub fn detach(&mut self, tree: &mut Tree, idx: usize) {
        tree.detach(self.panels[idx].root);
        self.panels[idx].attached = false;
    }

    /// `Attach(panel)`
    pub fn attach(&mut self, tree: &mut Tree, idx: usize) {
        let p = &mut self.panels[idx];
        tree.attach(p.tracking, p.root);
        p.attached = true;
    }
}
