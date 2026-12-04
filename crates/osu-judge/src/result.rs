//! Hit results, the judgements the judge raises, and combo / accuracy bookkeeping.
//!
//! lazer: osu.Game/Rulesets/Scoring/HitResult.cs (the `HitResultExtensions` helpers),
//! osu.Game/Rulesets/Scoring/ScoreProcessor.cs `ApplyResultInternal` and `GetBaseScoreForResult`.

use osu_core::NestedKind as CoreNested;

/// lazer: `HitResult`. `None` is not a variant: an object without a result holds `Option::None`.
///
/// The declaration order is lazer's declaration order (it matters for `IsScorable`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum HitResult {
    Miss,
    Meh,
    Ok,
    Good,
    Great,
    Perfect,
    SmallTickMiss,
    SmallTickHit,
    LargeTickMiss,
    LargeTickHit,
    SmallBonus,
    LargeBonus,
    IgnoreMiss,
    IgnoreHit,
    ComboBreak,
    SliderTailHit,
}

impl HitResult {
    /// Every result, in declaration order. `index()` is the position in this list.
    pub const ALL: [HitResult; 16] = [
        HitResult::Miss,
        HitResult::Meh,
        HitResult::Ok,
        HitResult::Good,
        HitResult::Great,
        HitResult::Perfect,
        HitResult::SmallTickMiss,
        HitResult::SmallTickHit,
        HitResult::LargeTickMiss,
        HitResult::LargeTickHit,
        HitResult::SmallBonus,
        HitResult::LargeBonus,
        HitResult::IgnoreMiss,
        HitResult::IgnoreHit,
        HitResult::ComboBreak,
        HitResult::SliderTailHit,
    ];

    pub const COUNT: usize = 16;

    pub fn index(self) -> usize {
        self as usize
    }

    /// lazer's enum name, as the golden files write it.
    pub fn name(self) -> &'static str {
        match self {
            HitResult::Miss => "Miss",
            HitResult::Meh => "Meh",
            HitResult::Ok => "Ok",
            HitResult::Good => "Good",
            HitResult::Great => "Great",
            HitResult::Perfect => "Perfect",
            HitResult::SmallTickMiss => "SmallTickMiss",
            HitResult::SmallTickHit => "SmallTickHit",
            HitResult::LargeTickMiss => "LargeTickMiss",
            HitResult::LargeTickHit => "LargeTickHit",
            HitResult::SmallBonus => "SmallBonus",
            HitResult::LargeBonus => "LargeBonus",
            HitResult::IgnoreMiss => "IgnoreMiss",
            HitResult::IgnoreHit => "IgnoreHit",
            HitResult::ComboBreak => "ComboBreak",
            HitResult::SliderTailHit => "SliderTailHit",
        }
    }

    pub fn from_name(name: &str) -> Option<HitResult> {
        HitResult::ALL.iter().copied().find(|r| r.name() == name)
    }

    /// lazer: `HitResultExtensions.IsHit`.
    pub fn is_hit(self) -> bool {
        !matches!(
            self,
            HitResult::IgnoreMiss | HitResult::Miss | HitResult::SmallTickMiss | HitResult::LargeTickMiss | HitResult::ComboBreak
        )
    }

    /// lazer: `HitResultExtensions.AffectsCombo`.
    pub fn affects_combo(self) -> bool {
        matches!(
            self,
            HitResult::Miss
                | HitResult::Meh
                | HitResult::Ok
                | HitResult::Good
                | HitResult::Great
                | HitResult::Perfect
                | HitResult::LargeTickHit
                | HitResult::LargeTickMiss
                | HitResult::ComboBreak
                | HitResult::SliderTailHit
        )
    }

    /// lazer: `HitResultExtensions.IncreasesCombo`.
    pub fn increases_combo(self) -> bool {
        self.affects_combo() && self.is_hit()
    }

    /// lazer: `HitResultExtensions.BreaksCombo`.
    pub fn breaks_combo(self) -> bool {
        self.affects_combo() && !self.is_hit()
    }

    /// lazer: `HitResultExtensions.IsBonus`.
    pub fn is_bonus(self) -> bool {
        matches!(self, HitResult::SmallBonus | HitResult::LargeBonus)
    }

    /// lazer: `HitResultExtensions.IsScorable`. lazer compares the enum numbers
    /// (`result >= Miss && result < IgnoreMiss`), which in declaration order is Miss up to LargeBonus.
    pub fn is_scorable(self) -> bool {
        match self {
            HitResult::ComboBreak | HitResult::SliderTailHit => true,
            HitResult::IgnoreMiss | HitResult::IgnoreHit => false,
            _ => true,
        }
    }

    /// lazer: `HitResultExtensions.AffectsAccuracy`.
    pub fn affects_accuracy(self) -> bool {
        match self {
            HitResult::ComboBreak => false,
            _ => self.is_scorable() && !self.is_bonus(),
        }
    }

    /// lazer: `ScoreProcessor.GetBaseScoreForResult`.
    pub fn base_score(self) -> i64 {
        match self {
            HitResult::SmallTickHit => 10,
            HitResult::LargeTickHit => 30,
            HitResult::SliderTailHit => 150,
            HitResult::Meh => 50,
            HitResult::Ok => 100,
            HitResult::Good => 200,
            HitResult::Great | HitResult::Perfect => 300,
            HitResult::SmallBonus => 10,
            HitResult::LargeBonus => 50,
            _ => 0,
        }
    }

    /// lazer: `Judgement.MinResult` for a judgement with this `MaxResult`.
    pub fn min_result(self) -> HitResult {
        match self {
            HitResult::SmallBonus | HitResult::LargeBonus | HitResult::IgnoreHit => HitResult::IgnoreMiss,
            HitResult::SmallTickHit => HitResult::SmallTickMiss,
            HitResult::LargeTickHit => HitResult::LargeTickMiss,
            HitResult::SliderTailHit => HitResult::IgnoreMiss,
            _ => HitResult::Miss,
        }
    }
}

/// What part of an object a judgement belongs to. `None` in [`Judgement::nested`] means the object itself.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NestedKind {
    Head,
    Tick,
    Repeat,
    Tail,
    /// A spinner tick or bonus tick.
    SpinnerTick,
}

impl NestedKind {
    pub fn name(self) -> &'static str {
        match self {
            NestedKind::Head => "head",
            NestedKind::Tick => "tick",
            NestedKind::Repeat => "repeat",
            NestedKind::Tail => "tail",
            NestedKind::SpinnerTick => "spinner_tick",
        }
    }

    pub fn from_name(name: &str) -> Option<NestedKind> {
        [NestedKind::Head, NestedKind::Tick, NestedKind::Repeat, NestedKind::Tail, NestedKind::SpinnerTick]
            .into_iter()
            .find(|k| k.name() == name)
    }
}

impl From<CoreNested> for NestedKind {
    fn from(k: CoreNested) -> Self {
        match k {
            CoreNested::Head => NestedKind::Head,
            CoreNested::Tick => NestedKind::Tick,
            CoreNested::Repeat => NestedKind::Repeat,
            CoreNested::Tail => NestedKind::Tail,
        }
    }
}

/// One judgement lazer would raise (lazer: `JudgementResult` as seen by `ScoreProcessor.NewJudgement`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Judgement {
    /// Index of the top-level object in `PlayableBeatmap::objects`.
    pub index: usize,
    pub nested: Option<NestedKind>,
    /// The judged object's own start time (lazer: `HitObject.StartTime`).
    pub time: f64,
    /// lazer: `JudgementResult.TimeOffset`: how early (negative) or late the result was, clamped by
    /// `HitObject.MaximumJudgementOffset`.
    pub time_offset: f64,
    pub result: HitResult,
    pub max_result: HitResult,
}

/// Combo, accuracy and result counts (lazer: `ScoreProcessor`, without health and total score).
#[derive(Clone, Debug, PartialEq)]
pub struct ScoreState {
    pub combo: u32,
    pub max_combo: u32,
    /// Number of judgements per result kind, indexed by [`HitResult::index`].
    pub counts: [u32; HitResult::COUNT],
    current_base_score: i64,
    current_max_base_score: i64,
}

impl Default for ScoreState {
    fn default() -> Self {
        Self::new()
    }
}

impl ScoreState {
    pub const fn new() -> Self {
        Self { combo: 0, max_combo: 0, counts: [0; HitResult::COUNT], current_base_score: 0, current_max_base_score: 0 }
    }

    /// lazer: `ScoreProcessor.Accuracy`: 1 while nothing counts yet.
    pub fn accuracy(&self) -> f64 {
        if self.current_max_base_score > 0 {
            self.current_base_score as f64 / self.current_max_base_score as f64
        } else {
            1.0
        }
    }

    pub fn count(&self, result: HitResult) -> u32 {
        self.counts[result.index()]
    }

    /// lazer: `ScoreProcessor.ApplyResultInternal`.
    pub(crate) fn apply(&mut self, result: HitResult, max_result: HitResult) {
        self.counts[result.index()] += 1;

        if result.increases_combo() {
            self.combo += 1;
        } else if result.breaks_combo() {
            self.combo = 0;
        }

        self.max_combo = self.max_combo.max(self.combo);

        if max_result.affects_accuracy() {
            self.current_max_base_score += max_result.base_score();
        }

        if result.affects_accuracy() {
            self.current_base_score += result.base_score();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combo_rules_follow_lazer() {
        // Misses and missed ticks break the combo; a missed slider tail (IgnoreMiss) does not.
        for r in [HitResult::Miss, HitResult::LargeTickMiss, HitResult::ComboBreak] {
            assert!(r.breaks_combo(), "{r:?}");
            assert!(!r.increases_combo());
        }
        for r in [HitResult::Great, HitResult::Ok, HitResult::Meh, HitResult::LargeTickHit, HitResult::SliderTailHit] {
            assert!(r.increases_combo(), "{r:?}");
        }
        for r in [HitResult::IgnoreMiss, HitResult::IgnoreHit, HitResult::SmallBonus, HitResult::LargeBonus] {
            assert!(!r.affects_combo(), "{r:?}");
        }
    }

    #[test]
    fn bonus_and_ignore_do_not_touch_accuracy() {
        for r in [HitResult::SmallBonus, HitResult::LargeBonus, HitResult::IgnoreHit, HitResult::IgnoreMiss, HitResult::ComboBreak] {
            assert!(!r.affects_accuracy(), "{r:?}");
        }
        for r in [HitResult::Great, HitResult::Miss, HitResult::LargeTickHit, HitResult::LargeTickMiss, HitResult::SliderTailHit] {
            assert!(r.affects_accuracy(), "{r:?}");
        }
    }

    #[test]
    fn accuracy_is_current_over_maximum_base_score() {
        let mut s = ScoreState::new();
        assert_eq!(s.accuracy(), 1.0);
        s.apply(HitResult::Great, HitResult::Great);
        s.apply(HitResult::Ok, HitResult::Great);
        // (300 + 100) / (300 + 300)
        assert_eq!(s.accuracy(), 400.0 / 600.0);
        s.apply(HitResult::Miss, HitResult::Great);
        assert_eq!(s.combo, 0);
        assert_eq!(s.max_combo, 2);
        // A missed tail costs 150 of accuracy but leaves the combo alone.
        s.apply(HitResult::Great, HitResult::Great);
        s.apply(HitResult::IgnoreMiss, HitResult::SliderTailHit);
        assert_eq!(s.combo, 1);
        assert_eq!(s.accuracy(), 700.0 / 1350.0);
    }

    #[test]
    fn min_results() {
        assert_eq!(HitResult::Great.min_result(), HitResult::Miss);
        assert_eq!(HitResult::LargeTickHit.min_result(), HitResult::LargeTickMiss);
        assert_eq!(HitResult::SliderTailHit.min_result(), HitResult::IgnoreMiss);
        assert_eq!(HitResult::IgnoreHit.min_result(), HitResult::IgnoreMiss);
        assert_eq!(HitResult::SmallBonus.min_result(), HitResult::IgnoreMiss);
    }

    #[test]
    fn names_round_trip() {
        for r in HitResult::ALL {
            assert_eq!(HitResult::from_name(r.name()), Some(r));
        }
    }
}
