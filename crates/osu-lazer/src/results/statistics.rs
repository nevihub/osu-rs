//! The statistic rows of the expanded score panel: accuracy, combo, performance and the hit result counts.
//!
//! lazer: osu.Game/Screens/Ranking/Expanded/Statistics/StatisticDisplay.cs StatisticDisplay, CounterStatistic.cs CounterStatistic,
//! ComboStatistic.cs ComboStatistic, AccuracyStatistic.cs AccuracyStatistic, HitResultStatistic.cs HitResultStatistic,
//! PerformanceStatistic.cs PerformanceStatistic, StatisticCounter.cs StatisticCounter

use super::accuracy::{ACCURACY_TRANSFORM_DURATION, ACCURACY_TRANSFORM_EASING};
use super::counter::{CountFormat, RollingCounter};
use super::data::{HitResultDisplayStatistic, ResultsScore, ScoreRank};
use super::util::*;
use crate::hud::util::colour_for_hit_result;
use osu_ui::*;

/// Frames between the performance statistic loading and the calculator's result being shown (LEAD: from the oracle's dump the value is
/// in by 500 ms and not yet at 100 ms; the real delay is a thread-pool round trip).
const PERFORMANCE_FRAMES: u32 = 2;

/// What a statistic displays.
enum Kind_ {
    Accuracy { counter: RollingCounter, value: f64 },
    Counter { counter: RollingCounter, count: i32, perfect: Option<(NodeId, bool)> },
    Performance { counter: RollingCounter, performance: Option<i32>, pending: Option<(i32, f32, Option<&'static str>)>, frames: Option<u32> },
}

pub struct StatisticDisplay {
    /// the class node (`AccuracyStatistic`, `ComboStatistic`, `HitResultStatistic`, ...)
    pub root: NodeId,
    pub header: NodeId,
    content: NodeId,
    kind: Kind_,
}

/// `StatisticDisplay.load` on the node `root` (a grid cell's content): the header pill and the container of the content. Returns the
/// header text and the container the content goes in.
fn build_frame(tree: &mut Tree, root: NodeId, type_name: &'static str, header: &str) -> (NodeId, NodeId) {
    tree.set_type_name(root, type_name);
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_auto_size_axes(root, Axes::Y);
    let flow = flow(tree, root, FillDirection::Vertical, Axes::Y);
    tree.set_relative_size_axes(flow, Axes::X);
    let pill = class(tree, flow, "CircularContainer");
    tree.set_relative_size_axes(pill, Axes::X);
    tree.set_height(pill, 12.0);
    tree.set_masking(pill, true);
    let b = fill_box(tree, pill);
    tree.set_colour(b, col(hex("#222")));
    let h = text(tree, pill, &header.to_uppercase(), torus(12.0, FontWeight::SemiBold));
    centre(tree, h);
    let holder = container(tree, flow);
    anchor_origin(tree, holder, Anchor::TOP_CENTRE);
    tree.set_auto_size_axes(holder, Axes::BOTH);
    (h, holder)
}

fn prepare_content(tree: &mut Tree, content: NodeId) {
    anchor_origin(tree, content, Anchor::TOP_CENTRE);
    tree.set_alpha(content, 0.0);
    tree.set_always_present(content, true);
}

/// `new StatisticCounter { Anchor = TopCentre, Origin = TopCentre }`
fn statistic_counter(tree: &mut Tree, parent: NodeId) -> RollingCounter {
    let c = RollingCounter::new(
        tree,
        parent,
        "StatisticCounter",
        torus(20.0, FontWeight::Regular).with_fixed_width(true),
        v2(-2.0, 0.0),
        CountFormat::Plain,
        ACCURACY_TRANSFORM_DURATION,
        ACCURACY_TRANSFORM_EASING,
        true,
    );
    anchor_origin(tree, c.root, Anchor::TOP_CENTRE);
    c
}

impl StatisticDisplay {
    /// `new AccuracyStatistic(accuracy)`
    pub fn accuracy(tree: &mut Tree, root: NodeId, accuracy: f64) -> StatisticDisplay {
        let (header, holder) = build_frame(tree, root, "AccuracyStatistic", "accuracy");
        let counter = RollingCounter::new(
            tree,
            holder,
            "Counter",
            torus(20.0, FontWeight::Regular).with_fixed_width(true),
            v2(-2.0, 0.0),
            CountFormat::Accuracy,
            ACCURACY_TRANSFORM_DURATION / 2.0,
            Easing::OutQuad,
            false,
        );
        prepare_content(tree, counter.root);
        let content = counter.root;
        StatisticDisplay { root, header, content, kind: Kind_::Accuracy { counter, value: accuracy } }
    }

    /// `new ComboStatistic(combo, maxCombo)`
    pub fn combo(tree: &mut Tree, root: NodeId, combo: i32, max_combo: i32) -> StatisticDisplay {
        let (header, holder) = build_frame(tree, root, "ComboStatistic", "max combo");
        // `base.CreateContent().With(_ => { Anchor = Anchor.CentreLeft; Origin = Anchor.CentreLeft; })`: the lambda sets the anchors of
        // the statistic itself (lazer: ComboStatistic.CreateContent), and the content keeps the ones `StatisticDisplay` gives it.
        anchor_origin(tree, root, Anchor::CENTRE_LEFT);
        let outer = flow(tree, holder, FillDirection::Horizontal, Axes::BOTH);
        tree.set_spacing(outer, v2(10.0, 0.0));
        prepare_content(tree, outer);
        let (counter, _max) = counter_content(tree, outer, Some(max_combo));
        let perfect = text(tree, outer, "PERFECT", torus(11.0, FontWeight::SemiBold));
        anchor_origin(tree, perfect, Anchor::CENTRE_LEFT);
        tree.set_colour(perfect, ColourInfo::gradient_vertical(SrgbColour(hex("#66FFCC")), SrgbColour(hex("#FF9AD7"))));
        tree.set_alpha(perfect, 0.0);
        tree.set_use_full_glyph_height(perfect, false);
        StatisticDisplay { root, header, content: outer, kind: Kind_::Counter { counter, count: combo, perfect: Some((perfect, combo == max_combo)) } }
    }

    /// `new HitResultStatistic(result)`
    pub fn hit_result(tree: &mut Tree, root: NodeId, r: &HitResultDisplayStatistic) -> StatisticDisplay {
        let (header, holder) = build_frame(tree, root, "HitResultStatistic", r.display_name);
        let (counter, content) = counter_content(tree, holder, r.max_count);
        prepare_content(tree, content);
        tree.set_colour(header, col(colour_for_hit_result(r.result)));
        StatisticDisplay { root, header, content, kind: Kind_::Counter { counter, count: r.count, perfect: None } }
    }

    /// `new PerformanceStatistic(score)`
    pub fn performance(tree: &mut Tree, root: NodeId, score: &ResultsScore) -> StatisticDisplay {
        let (header, holder) = build_frame(tree, root, "PerformanceStatistic", "pp");
        let counter = statistic_counter(tree, holder);
        prepare_content(tree, counter.root);
        let content = counter.root;
        // setPerformanceValue: the value rounds away from zero; the beatmap's status, the mods and a fail dim it
        let mut performance = score.pp.map(|pp| pp.round() as i32);
        // lazer: osu.Game/Screens/Ranking/Expanded/Statistics/PerformanceStatistic.cs PerformanceStatistic.setPerformanceValue
        // (first matching reason wins; `ResultsScreenStrings.NoPPFor...`)
        let tip: Option<&'static str> = if !score.beatmap.grants_performance_points {
            Some("Performance points are not granted for this score because the beatmap is not ranked.")
        } else if has_unranked_mods(&score.mods) {
            Some("Performance points are not granted for this score because of unranked mods.")
        } else if score.rank == ScoreRank::F {
            Some("Performance points are not granted for failed scores.")
        } else {
            None
        };
        let alpha = if tip.is_some() { 0.5 } else { 1.0 };
        let mut pending = None;
        if performance.is_some() {
            tree.set_alpha(root, alpha);
            if let Some(t) = tip {
                tree.set_tooltip_text(root, t);
            }
        } else if let Some(pp) = score.pp_calculated {
            // `Task.Run(... CalculateAsync ...)` then `Schedule(() => setPerformanceValue(...))`
            pending = Some((pp.round() as i32, alpha, tip));
        }
        let _ = &mut performance;
        StatisticDisplay { root, header, content, kind: Kind_::Performance { counter, performance, pending, frames: None } }
    }

    /// `Appear()` inside `BeginDelayedSequence(delay)` at `now`.
    pub fn appear(&mut self, tree: &mut Tree, now: f64, delay: f64) {
        let start = now + delay;
        // StatisticDisplay.Appear: content.FadeIn(100)
        tree.begin_delayed_sequence(self.content, delay, true);
        tree.apply_op(self.content, Op::FadeIn { duration: 100.0, easing: Easing::None });
        tree.end_delayed_sequence(self.content, delay, true);
        match &mut self.kind {
            Kind_::Accuracy { counter, value } => counter.set_current(now, start, *value),
            Kind_::Counter { counter, count, perfect } => {
                counter.set_current(now, start, *count as f64);
                if let Some((node, true)) = perfect {
                    let d = delay + ACCURACY_TRANSFORM_DURATION / 2.0;
                    tree.begin_delayed_sequence(*node, d, true);
                    tree.apply_op(*node, Op::FadeIn { duration: 50.0, easing: Easing::None });
                    tree.end_delayed_sequence(*node, d, true);
                }
            }
            Kind_::Performance { counter, performance, .. } => {
                // counter.Current.BindTo(performance): the value of a bindable that has none stays 0
                counter.set_current(now, start, performance.unwrap_or(0) as f64);
            }
        }
    }

    /// The calculator's result arrives a few frames after the statistic loaded.
    pub fn update_late(&mut self, tree: &mut Tree) {
        let root = self.root;
        if let Kind_::Performance { performance, pending, frames, .. } = &mut self.kind
            && let Some((value, alpha, tip)) = pending.filter(|_| tree.node(root).loaded())
        {
            let n = frames.map_or(0, |n| n + 1);
            *frames = Some(n);
            if n >= PERFORMANCE_FRAMES {
                *pending = None;
                *performance = Some(value);
                tree.set_alpha(root, alpha);
                if let Some(t) = tip {
                    tree.set_tooltip_text(root, t);
                }
            }
        }
    }

    pub fn counters(&mut self) -> &mut RollingCounter {
        match &mut self.kind {
            Kind_::Accuracy { counter, .. } | Kind_::Counter { counter, .. } | Kind_::Performance { counter, .. } => counter,
        }
    }
}

/// `CounterStatistic.CreateContent`: a horizontal flow of the counter and, with a maximum, the `/max` text. Returns the counter and the
/// flow. (`parent` is the container the content goes in; for `ComboStatistic` it is the outer flow.)
fn counter_content(tree: &mut Tree, parent: NodeId, max_count: Option<i32>) -> (RollingCounter, NodeId) {
    let f = flow(tree, parent, FillDirection::Horizontal, Axes::BOTH);
    let counter = statistic_counter(tree, f);
    if let Some(m) = max_count {
        let t = text(tree, f, &format!("/{m}"), torus(12.0, FontWeight::Regular).with_fixed_width(true));
        anchor_origin(tree, t, Anchor::BOTTOM_CENTRE);
        tree.set_spacing(t, v2(-2.0, 0.0));
    }
    (counter, f)
}

/// `PerformanceStatistic.hasUnrankedMods`: `modsToCheck.Any(m => !m.Ranked)`. A score here is never a legacy score, so the `ModClassic`
/// filter does not apply.
// lazer: osu.Game/Screens/Ranking/Expanded/Statistics/PerformanceStatistic.cs PerformanceStatistic.hasUnrankedMods
// shortcut: `Ranked` comes from the mod table with each mod's default configuration (`UsesDefaultConfiguration` is true), as a score's mods
// are acronyms only; an acronym the table does not know counts as unranked. Upgrade when `ResultsScore` carries mod settings.
fn has_unranked_mods(mods: &[String]) -> bool {
    mods.iter().any(|m| !crate::mod_select::model::ModDef::find(m).is_some_and(|d| d.ranked))
}
