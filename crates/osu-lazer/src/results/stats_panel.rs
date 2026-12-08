//! `StatisticsPanel`: the panel that slides in beside the expanded score panel and holds the extended statistics.
//!
//! lazer: osu.Game/Screens/Ranking/Statistics/StatisticsPanel.cs StatisticsPanel (a `VisibilityContainer`),
//! osu.Game/Graphics/UserInterface/LoadingSpinner.cs LoadingSpinner (`Show`/`Hide`)
//!
//! shortcut: the playable beatmap lookup and the `LoadComponentAsync` of the content take no thread here; the content is built on the
//! frame after the panel first shows and added `LOAD_FRAMES` frames later (LEAD: the real delay is a thread-pool round trip, a few frames).

use super::buttons::loading_spinner;
use super::data::ResultsScore;
use super::panel::EXPANDED_WIDTH;
use super::util::*;
use super::Env;
use osu_ui::*;
use std::cell::RefCell;
use std::rc::Rc;

pub const SIDE_PADDING: f32 = 20.0;
/// Frames between the first presence and the content being added (the background load).
const LOAD_FRAMES: u32 = 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    /// `Score.BindValueChanged(populateStatistics, true)` ran in `load`; its `Schedule` waits for the panel to be present
    WaitPresent,
    Loading(u32),
    Done,
}

pub struct StatsPanel {
    pub root: NodeId,
    pub content: NodeId,
    pub spinner: NodeId,
    /// the spinner's `MainContents`
    spinner_main: NodeId,
    visible: bool,
    was_opened: bool,
    stage: Stage,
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
        let spinner_main = tree.node(spinner).children[0];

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
        let mut p = StatsPanel { root, content, spinner, spinner_main, visible: false, was_opened: false, stage: Stage::Done, graph: None, heatmap: None, perf: None, late_performance: None, score, clicks };
        // populateStatistics: `spinner.Show()` (the panel is not present yet, so none of it runs before the first show)
        if p.score.is_some() {
            p.stage = Stage::WaitPresent;
            tree.apply_op(spinner_main, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 500.0, easing: Easing::OutQuint });
            let s = tree.apply_op(spinner, Op::FadeTo { alpha: 0.01, duration: 50.0, easing: Easing::None });
            let s = tree.seq_then(s, 0.0);
            tree.seq_append_op(s, Op::FadeIn { duration: 500.0, easing: Easing::OutQuint });
        }
        p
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

    /// The scheduled work of the panel: once present, build the content in the background, then add it and hide the spinner.
    pub fn update(&mut self, tree: &mut Tree, env: &mut Env) {
        if let Some(g) = &mut self.graph {
            g.update(tree);
        }
        if let Some(h) = &mut self.heatmap {
            h.update(tree);
        }
        match self.stage {
            Stage::WaitPresent => {
                if tree.node(self.root).is_present() {
                    self.stage = Stage::Loading(0);
                }
            }
            Stage::Loading(n) => {
                if n + 1 < LOAD_FRAMES {
                    self.stage = Stage::Loading(n + 1);
                    return;
                }
                self.stage = Stage::Done;
                let score = self.score.clone().expect("populate without a score");
                let built = super::stat_items::build(tree, env, self.content, &score);
                let flow = built.flow;
                self.graph = built.graph;
                self.heatmap = built.heatmap;
                let mut perf = built.perf;
                if let Some(b) = self.late_performance.take() {
                    perf.set_performance(tree, &b);
                }
                self.perf = Some(perf);
                // spinner.Hide(); content.Add(d); d.FadeIn(250, Easing.OutQuint)
                tree.apply_op(self.spinner_main, Op::ScaleTo { scale: v2(0.6, 0.6), duration: 500.0, easing: Easing::OutQuint });
                tree.apply_op(self.spinner, Op::FadeOut { duration: 250.0, easing: Easing::OutQuint });
                tree.set_alpha(flow, 0.0);
                tree.apply_op(flow, Op::FadeIn { duration: 250.0, easing: Easing::OutQuint });
            }
            Stage::Done => {}
        }
    }
}
