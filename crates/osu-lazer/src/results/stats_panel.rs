//! `StatisticsPanel`: the panel that slides in beside the expanded score panel and holds the extended statistics.
//!
//! lazer: osu.Game/Screens/Ranking/Statistics/StatisticsPanel.cs StatisticsPanel (a `VisibilityContainer`),
//! osu.Game/Graphics/UserInterface/LoadingSpinner.cs LoadingSpinner (`Show`/`Hide`)
//!
//! The local score already has its hit events. Lazer schedules the content on the first
//! visible frame. Its children start updating on the next pass. Performance can arrive later.

use super::buttons::loading_spinner;
use super::data::ResultsScore;
use super::panel::EXPANDED_WIDTH;
use super::util::*;
use super::Env;
use osu_ui::*;
use std::cell::RefCell;
use std::rc::Rc;

pub const SIDE_PADDING: f32 = 20.0;
#[derive(Clone, Copy, PartialEq, Debug)]
enum Stage {
    /// `Score.BindValueChanged(populateStatistics, true)` ran in `load`; its `Schedule` waits for the panel to be present
    WaitPresent,
    Scheduled(f64),
    Done,
}

pub struct StatsPanel {
    pub root: NodeId,
    pub content: NodeId,
    pub spinner: NodeId,
    visible: bool,
    was_opened: bool,
    stage: Stage,
    replay: Option<(NodeId, super::buttons::AnimatedButton)>,
    replay_local: std::cell::Cell<bool>,
    graph: Option<super::stat_items::TimingGraph>,
    heatmap: Option<super::heatmap::Heatmap>,
    /// the performance chart, once the content is built
    perf: Option<super::perf_chart::PerfChart>,
    /// a calculation that finished before the content was built
    late_performance: Option<super::data::PerformanceBreakdown>,
    score: Option<Rc<ResultsScore>>,
    clicks: Rc<RefCell<u32>>,
}

impl StatsPanel {
    pub fn new(tree: &mut Tree, env: &mut Env, parent: NodeId, score: Option<Rc<ResultsScore>>) -> StatsPanel {
        let root = class(tree, parent, "StatisticsPanel");
        rel_both(tree, root);
        // StartHidden
        tree.set_alpha(root, 0.0);
        let inner = container(tree, root);
        rel_both(tree, inner);
        tree.set_padding(inner, MarginPadding { left: EXPANDED_WIDTH + SIDE_PADDING * 2.0, right: SIDE_PADDING, ..MarginPadding::ZERO });
        let content = container(tree, inner);
        rel_both(tree, content);
        let spinner = loading_spinner(tree, inner, 60.0);

        let clicks: Rc<RefCell<u32>> = Rc::default();
        {
            let c = clicks.clone();
            tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
            env.input.set_handler(
                root,
                Box::new(move |_tree, _ctx, e| match e.kind {
                    // OnClick: ToggleVisibility()
                    EventKind::Click { .. } => {
                        *c.borrow_mut() += 1;
                        true
                    }
                    _ => false,
                }),
            );
        }
        let stage = if score.is_some() { Stage::WaitPresent } else { Stage::Done };
        StatsPanel { root, content, spinner, visible: false, was_opened: false, stage, replay: None, replay_local: Default::default(), graph: None, heatmap: None, perf: None, late_performance: None, score, clicks }
    }

    /// lazer: the continuation of `PerformanceBreakdownChart.computePerformance` (`setPerformance`). A result that comes before the content is built
    /// waits for it.
    pub fn set_performance(&mut self, tree: &mut Tree, breakdown: super::data::PerformanceBreakdown) {
        match &mut self.perf {
            Some(chart) => chart.set_performance(tree, &breakdown),
            None => self.late_performance = Some(breakdown),
        }
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Clicks on the panel since the last call (`OnClick` toggles).
    pub fn take_clicks(&self) -> u32 {
        std::mem::take(&mut *self.clicks.borrow_mut())
    }

    /// `State.Value = visible`: `PopIn` or `PopOut`.
    pub fn set_visible(&mut self, tree: &mut Tree, env: &mut Env, visible: bool) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        if visible {
            tree.apply_op(self.root, Op::FadeIn { duration: 350.0, easing: Easing::OutQuint });
            env.out.play(&mut *env.rep, "Results/statistics-panel-pop-in", 1.0);
            self.was_opened = true;
        } else {
            tree.apply_op(self.root, Op::FadeOut { duration: 250.0, easing: Easing::OutQuint });
            if self.was_opened {
                env.out.play(&mut *env.rep, "Results/statistics-panel-pop-out", 1.0);
            }
        }
    }

    /// The graph's bars now have their first height, including on the pass
    /// that loaded the statistics content.
    pub fn update_after_children(&mut self, tree: &mut Tree) {
        if let Some(g) = &mut self.graph {
            g.update(tree);
        }
    }

    pub fn set_replay_local(&self, tree: &mut Tree, local: bool) {
        self.replay_local.set(local);
        if let Some((label, b)) = &self.replay {
            b.set_replay_local(tree, local);
            tree.set_text(*label, if local { "More statistics available after watching a replay!" } else { "No local replay available for additional statistics." });
        }
    }

    /// Schedule the already available play data on the first visible pass.
    pub fn update(&mut self, tree: &mut Tree, env: &mut Env) {
        if let Some((_, b)) = &self.replay {
            b.update(tree);
            if b.take_clicks() > 0 && self.replay_local.get() {
                env.out.push(super::events::ResultsEvent::WatchReplay);
            }
        }
        if let Some(h) = &mut self.heatmap {
            h.update(tree);
        }
        match self.stage {
            Stage::WaitPresent => {
                if tree.node(self.spinner).loaded() {
                    // lazer: LoadingSpinner.cs LoadingSpinner.LoadComplete. VisibilityContainer
                    // binds its state here. The score is already local, so the scheduled
                    // completion hides the spinner before its 50 ms fade can advance.
                    class(tree, self.spinner, "LoadingSpinnerBeatSyncer");
                    self.stage = Stage::Scheduled(tree.time_of(self.root));
                }
            }
            Stage::Scheduled(start) => {
                self.stage = Stage::Done;
                let score = self.score.clone().expect("populate without a score");
                let built = super::stat_items::build(tree, env, self.content, &score);
                let flow = built.flow;
                self.replay = built.replay;
                self.set_replay_local(tree, self.replay_local.get());
                self.graph = built.graph;
                self.heatmap = built.heatmap;
                let mut perf = built.perf;
                if let Some(b) = self.late_performance.take() {
                    perf.set_performance(tree, &b);
                }
                self.perf = Some(perf);
                // lazer: StatisticsPanel.cs StatisticsPanel.populateStatistics.
                // The fade starts when the scheduled task completes, before the
                // first pass that updates the attached content.
                tree.set_alpha(flow, 0.0);
                let sequence = tree.begin_absolute_sequence(flow, start, false);
                tree.apply_op(flow, Op::FadeIn { duration: 250.0, easing: Easing::OutQuint });
                tree.end_absolute_sequence(sequence);
            }
            Stage::Done => {}
        }
    }
}
