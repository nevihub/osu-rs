//! `BreakTracker`: which part of a play is break time, as lazer's `Player` sees it (`Player.IsBreakTime`), with the pieces it is made
//! of (`BreakPeriod`, `PeriodTracker`, `DrawableOsuRuleset.GameplayStartTime`). Headless: times in, flags out.
//!
//! What reads `IsBreakTime` in lazer (the host feeds each of these with [`BreakTracker::is_break_time`]):
//! the background's `UserDimContainer` (the dim is lightened by `BREAK_LIGHTEN_AMOUNT`), the Flashlight mod (the light grows in a break),
//! `LegacyCursorParticles` (stars in a break), `InputCountController` (the key counters stop counting), `Player.Resume` (a break resumes
//! without the resume overlay), the pause-on-focus-lost check. [`crate::hud::breaks::BreakOverlay`] reads [`BreakTracker::current`].
//!
//! lazer: osu.Game/Screens/Play/BreakTracker.cs, osu.Game/Beatmaps/Timing/BreakPeriod.cs, osu.Game/Utils/PeriodTracker.cs,
//! osu.Game/Screens/Play/BreakOverlay.cs (`BREAK_FADE_DURATION`), osu.Game.Rulesets.Osu/UI/DrawableOsuRuleset.cs (`GameplayStartTime`)

/// `BreakPeriod.MIN_BREAK_DURATION`: the shortest break that has any effect.
pub const MIN_BREAK_DURATION: f64 = 650.0;

/// `BreakOverlay.BREAK_FADE_DURATION` (`BreakPeriod.MIN_BREAK_DURATION / 2`): the overlay fades over this long, and a break counts as over
/// this long before its end (`BreakTracker.Breaks`).
pub const BREAK_FADE_DURATION: f64 = MIN_BREAK_DURATION / 2.0;

/// `BreakPeriod.HasEffect`: `Duration >= MIN_BREAK_DURATION`.
// lazer: osu.Game/Beatmaps/Timing/BreakPeriod.cs BreakPeriod.HasEffect
pub fn has_effect(start_time: f64, end_time: f64) -> bool {
    end_time - start_time >= MIN_BREAK_DURATION
}

/// `DrawableOsuRuleset.GameplayStartTime`: `first.StartTime - Math.Max(2000, first.TimePreempt)`, 0 for a map without objects.
/// `first` is the first object's `(start time, time preempt)`.
// lazer: osu.Game.Rulesets.Osu/UI/DrawableOsuRuleset.cs DrawableOsuRuleset.GameplayStartTime
pub fn gameplay_start_time(first: Option<(f64, f64)>) -> f64 {
    match first {
        Some((start_time, time_preempt)) => start_time - 2000.0_f64.max(time_preempt),
        None => 0.0,
    }
}

/// `PeriodTracker` over `(start, end)` periods: remembers the period it last found (`nearestIndex`) and walks from there.
// lazer: osu.Game/Utils/PeriodTracker.cs PeriodTracker
#[derive(Clone, Debug, Default)]
pub struct PeriodTracker {
    periods: Vec<(f64, f64)>,
    nearest_index: usize,
}

impl PeriodTracker {
    /// `new PeriodTracker(periods)`: ordered by start (`OrderBy` is stable).
    pub fn new(periods: impl IntoIterator<Item = (f64, f64)>) -> PeriodTracker {
        let mut periods: Vec<(f64, f64)> = periods.into_iter().collect();
        // `Period`'s constructor throws unless start < end
        assert!(periods.iter().all(|p| p.0 < p.1), "Invalid period provided, start must be less than end");
        periods.sort_by(|a, b| a.0.total_cmp(&b.0));
        PeriodTracker { periods, nearest_index: 0 }
    }

    /// `IsInAny(time, out period)`: the period that contains `time` (ends included), if any.
    // lazer: osu.Game/Utils/PeriodTracker.cs PeriodTracker.IsInAny
    pub fn is_in_any(&mut self, time: f64) -> Option<(f64, f64)> {
        if self.periods.is_empty() {
            return None;
        }
        if time > self.periods[self.nearest_index].1 {
            while time > self.periods[self.nearest_index].1 && self.nearest_index < self.periods.len() - 1 {
                self.nearest_index += 1;
            }
        } else {
            while time < self.periods[self.nearest_index].0 && self.nearest_index > 0 {
                self.nearest_index -= 1;
            }
        }
        let nearest = self.periods[self.nearest_index];
        (time >= nearest.0 && time <= nearest.1).then_some(nearest)
    }
}

/// `BreakTracker`: `CurrentPeriod` and `IsBreakTime`, updated once per frame with the gameplay clock's time.
#[derive(Clone, Debug)]
pub struct BreakTracker {
    gameplay_start_time: f64,
    breaks: PeriodTracker,
    current: Option<(f64, f64)>,
    is_break_time: bool,
}

impl BreakTracker {
    /// `new BreakTracker(gameplayStartTime, scoreProcessor) { Breaks = breaks }`. `breaks` are the map's `(start time, end time)` pairs;
    /// those without an effect are dropped and the others end `BREAK_FADE_DURATION` early (`BreakTracker.Breaks`). Before the first
    /// [`BreakTracker::update`] it is break time (`new BindableBool(true)`) with no period.
    // lazer: osu.Game/Screens/Play/BreakTracker.cs BreakTracker.Breaks_set
    pub fn new(gameplay_start_time: f64, breaks: impl IntoIterator<Item = (f64, f64)>) -> BreakTracker {
        let periods = breaks.into_iter().filter(|b| has_effect(b.0, b.1)).map(|b| (b.0, b.1 - BREAK_FADE_DURATION));
        BreakTracker { gameplay_start_time, breaks: PeriodTracker::new(periods), current: None, is_break_time: true }
    }

    /// One frame at gameplay time `time` (ms). `completed` is `scoreProcessor.HasCompleted` (every object judged). Returns `IsBreakTime`.
    // lazer: osu.Game/Screens/Play/BreakTracker.cs BreakTracker.updateBreakTime
    pub fn update(&mut self, time: f64, completed: bool) -> bool {
        if let Some(b) = self.breaks.is_in_any(time) {
            self.current = Some(b);
            self.is_break_time = true;
        } else {
            self.current = None;
            self.is_break_time = time < self.gameplay_start_time || completed;
        }
        self.is_break_time
    }

    /// `CurrentPeriod`: the break the last update was inside, as `(start, end - BREAK_FADE_DURATION)`.
    pub fn current(&self) -> Option<(f64, f64)> {
        self.current
    }

    /// `IsBreakTime` as of the last update.
    pub fn is_break_time(&self) -> bool {
        self.is_break_time
    }

    pub fn gameplay_start_time(&self) -> f64 {
        self.gameplay_start_time
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fade_is_half_the_shortest_break() {
        assert_eq!(BREAK_FADE_DURATION, 325.0);
    }

    #[test]
    fn a_break_has_an_effect_from_650_ms() {
        assert!(has_effect(1000.0, 1650.0));
        assert!(!has_effect(1000.0, 1649.9));
    }

    #[test]
    fn gameplay_starts_two_seconds_or_one_preempt_before_the_first_object() {
        // AR 9 preempt 600: two seconds win
        assert_eq!(gameplay_start_time(Some((5000.0, 600.0))), 3000.0);
        // AR 0 preempt 1800: still two seconds
        assert_eq!(gameplay_start_time(Some((5000.0, 1800.0))), 3000.0);
        // a preempt over 2000 (Difficulty Adjust below AR 0 with a slow rate) wins
        assert_eq!(gameplay_start_time(Some((5000.0, 2400.0))), 2600.0);
        assert_eq!(gameplay_start_time(None), 0.0);
    }

    #[test]
    fn a_break_ends_one_fade_before_the_map_says() {
        // spinner_heavy.osu's break
        let mut t = BreakTracker::new(0.0, [(81632.0, 96968.0)]);
        assert!(!t.update(81631.9, false));
        assert_eq!(t.current(), None);
        assert!(t.update(81632.0, false));
        assert_eq!(t.current(), Some((81632.0, 96643.0)));
        assert!(t.update(96643.0, false), "the period's end is inside");
        assert!(!t.update(96643.1, false));
        assert_eq!(t.current(), None);
        // not 140 ms (the app's old value): 96968 - 140 = 96828 is already outside
        assert!(!t.update(96800.0, false));
    }

    #[test]
    fn short_breaks_are_ignored() {
        let mut t = BreakTracker::new(0.0, [(10_000.0, 10_649.0)]);
        assert!(!t.update(10_300.0, false));
        assert_eq!(t.current(), None);
    }

    #[test]
    fn before_the_gameplay_start_and_after_the_last_judgement_it_is_break_time() {
        let mut t = BreakTracker::new(3000.0, []);
        assert!(t.is_break_time(), "break time until the first update");
        assert!(t.update(-2000.0, false));
        assert!(t.update(2999.9, false));
        assert!(!t.update(3000.0, false));
        assert!(!t.update(50_000.0, false));
        assert!(t.update(50_000.0, true), "ScoreProcessor.HasCompleted");
        assert_eq!(t.current(), None, "completion is no break period");
    }

    #[test]
    fn seeking_between_breaks_finds_the_right_one() {
        let mut t = BreakTracker::new(0.0, [(30_000.0, 40_000.0), (10_000.0, 12_000.0), (60_000.0, 70_000.0)]);
        assert!(t.update(65_000.0, false));
        assert_eq!(t.current(), Some((60_000.0, 69_675.0)));
        assert!(t.update(11_000.0, false));
        assert_eq!(t.current(), Some((10_000.0, 11_675.0)));
        assert!(!t.update(20_000.0, false));
        assert!(t.update(35_000.0, false));
        assert_eq!(t.current(), Some((30_000.0, 39_675.0)));
    }
}
