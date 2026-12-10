//! `RollingCounter<T>`: a text whose number follows `Current` with a transform of `DisplayedCount`.
//!
//! lazer: osu.Game/Graphics/UserInterface/RollingCounter.cs RollingCounter; the results screen's subclasses: StatisticCounter,
//! TotalScoreCounter (osu.Game/Screens/Ranking/Expanded/), AccuracyStatistic.Counter.

use super::util::*;
use crate::hud::util::{format_accuracy, Rolling};
use osu_ui::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CountFormat {
    /// `count.ToString()`
    Plain,
    /// `count.ToString("N0")`
    Thousands,
    /// `count.FormatAccuracy()`
    Accuracy,
}

pub struct RollingCounter {
    /// the counter (an `AutoSizeAxes = Both` container, or the class's own sizing)
    pub root: NodeId,
    pub text: NodeId,
    rolling: Rolling,
    duration: f64,
    easing: Easing,
    format: CountFormat,
    shown: Option<f64>,
}

impl RollingCounter {
    /// `new RollingCounter<T>()` of the class `type_name` under `parent`: the counter container with its text, `DisplayedCount` 0.
    #[allow(clippy::too_many_arguments)]
    pub fn new(tree: &mut Tree, parent: NodeId, type_name: &'static str, font: FontUsage, spacing: Vec2, format: CountFormat, duration: f64, easing: Easing, integer: bool) -> RollingCounter {
        let root = class(tree, parent, type_name);
        tree.set_auto_size_axes(root, Axes::BOTH);
        let text = text(tree, root, "", font);
        tree.set_spacing(text, spacing);
        let mut c = RollingCounter { root, text, rolling: Rolling::new(0.0, integer), duration, easing, format, shown: None };
        c.refresh(tree, 0.0);
        c
    }

    fn format(&self, v: f64) -> String {
        match self.format {
            CountFormat::Plain => format!("{}", v as i64),
            CountFormat::Thousands => thousands(v as i64),
            CountFormat::Accuracy => format_accuracy(v),
        }
    }

    fn refresh(&mut self, tree: &mut Tree, now: f64) {
        let v = self.rolling.displayed(now);
        if self.shown != Some(v) {
            self.shown = Some(v);
            let s = self.format(v);
            tree.set_text(self.text, &s);
        }
    }

    /// `Current.Value = value` at `now` (`TransformCount`), the transform starting at `start` (`now` plus the delay of the sequence).
    pub fn set_current(&mut self, now: f64, start: f64, value: f64) {
        // fast mode: the final number at once, no count-up (the start delay still applies where the caller set one)
        self.rolling.set_current(start, now, value, crate::fast_mode::duration(self.duration), self.easing);
    }

    /// `DisplayedCount` follows its transform.
    pub fn update(&mut self, tree: &mut Tree, now: f64) {
        self.refresh(tree, now);
    }

    /// `FinishTransforms(true)`: the displayed count takes `Current`.
    pub fn finish(&mut self, tree: &mut Tree) {
        self.rolling.finish();
        self.refresh(tree, 0.0);
    }

    pub fn current(&self) -> f64 {
        self.rolling.current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(counter: &RollingCounter, tree: &Tree) -> String {
        tree.node(counter.text).text.as_ref().map_or_else(String::new, |t| t.text.clone())
    }

    #[test]
    fn fast_mode_shows_the_final_number_at_once() {
        let mut tree = Tree::new();
        let root = tree.root();
        let mut counter = RollingCounter::new(&mut tree, root, "StatisticCounter", torus(20.0, FontWeight::Regular), v2(0.0, 0.0), CountFormat::Plain, 3000.0, Easing::OutQuint, true);
        // off: 1 ms into a 3 s count-up the number is nowhere near its final value yet
        crate::fast_mode::set(false);
        counter.set_current(0.0, 0.0, 1234.0);
        counter.update(&mut tree, 1.0);
        let off_shown: i64 = shown(&counter, &tree).parse().unwrap();
        assert!(off_shown < 1234, "off: still counting up at {off_shown}");
        // on: the same moment shows the final number
        crate::fast_mode::set(true);
        let mut fast_counter = RollingCounter::new(&mut tree, root, "StatisticCounter", torus(20.0, FontWeight::Regular), v2(0.0, 0.0), CountFormat::Plain, 3000.0, Easing::OutQuint, true);
        fast_counter.set_current(0.0, 0.0, 1234.0);
        fast_counter.update(&mut tree, 1.0);
        assert_eq!(shown(&fast_counter, &tree), "1234");
        crate::fast_mode::set(false);
    }
}
