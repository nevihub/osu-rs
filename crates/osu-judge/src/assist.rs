//! The state of the input, assist and judging mods the judge runs (`osu_core::AssistMods`): Relax's key presser, Autopilot's cursor
//! follower and the input blocking of Alternate and Single Tap. The rules that touch objects (Strict Tracking, Spun Out, Accuracy
//! Challenge) live in `judge.rs` next to what they change.

use std::sync::Arc;

use osu_core::{HitObjectKind, InputBlock, PlayableBeatmap, Vec2};

/// Where the input of a play comes from, which decides what the input mods do.
///
/// lazer: `OsuModRelax.ApplyToPlayer` (`osuInputManager.ReplayInputHandler != null`, `ruleset.ReplayScore.ScoreInfo.IsLegacyScore`),
/// `OsuInputManager.AllowGameplayInputs` and `AllowUserCursorMovement`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum InputSource {
    /// A player: Relax presses for them and their keys do nothing (`AllowGameplayInputs = false`); Autopilot moves the cursor and
    /// their mouse does nothing (`AllowUserCursorMovement = false`).
    #[default]
    User,
    /// A replay lazer recorded: it holds the keys, so Relax presses nothing (`hasReplay && !legacyReplay`). Autopilot still moves the
    /// cursor after the replay's own cursor was applied.
    Replay,
    /// A replay of a legacy score: its frames carry no key presses with Relax on, so Relax presses by itself, over the replay's keys.
    LegacyReplay,
}

/// lazer: the fields of `OsuModRelax` (`isDownState`, `wasLeft`, `lastStateChangeTime`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct RelaxState {
    pub down: bool,
    pub was_left: bool,
    pub last_change: f64,
}

impl RelaxState {
    pub const FRESH: RelaxState = RelaxState { down: false, was_left: false, last_change: 0.0 };
}

/// lazer: `OsuModAutopilot`: the frames of `OsuAutoGenerator` and `currentFrame`.
#[derive(Clone, Debug)]
pub(crate) struct AutopilotState {
    pub frames: Option<Arc<[(f64, Vec2)]>>,
    pub current: isize,
}

/// lazer: `Period`.
#[derive(Clone, Copy, Debug)]
struct Period {
    start: f64,
    end: f64,
}

/// lazer: `PeriodTracker` (it remembers the period it looked at last, so periods that overlap give lazer's answers).
#[derive(Clone, Debug)]
struct PeriodTracker {
    periods: Vec<Period>,
    nearest: usize,
}

impl PeriodTracker {
    fn new(mut periods: Vec<Period>) -> Self {
        // lazer: `OrderBy(period => period.Start)` is a stable sort.
        periods.sort_by(|a, b| a.start.total_cmp(&b.start));
        Self { periods, nearest: 0 }
    }

    fn is_in_any(&mut self, time: f64) -> bool {
        if self.periods.is_empty() {
            return false;
        }

        if time > self.periods[self.nearest].end {
            while time > self.periods[self.nearest].end && self.nearest < self.periods.len() - 1 {
                self.nearest += 1;
            }
        } else {
            while time < self.periods[self.nearest].start && self.nearest > 0 {
                self.nearest -= 1;
            }
        }

        let p = self.periods[self.nearest];
        time >= p.start && time <= p.end
    }
}

/// lazer: `InputBlockingMod` (`LastAcceptedAction`, `nonGameplayPeriods`, `checkCorrectAction`).
#[derive(Clone, Debug)]
pub(crate) struct BlockState {
    kind: InputBlock,
    /// lazer: `LastAcceptedAction`: 0 is the left button, 1 the right one.
    last_accepted: Option<usize>,
    non_gameplay: PeriodTracker,
}

impl BlockState {
    /// lazer: `InputBlockingMod.ApplyToDrawableRuleset`: the periods where the rule does not apply: before the first object's meh window
    /// opens, and from each break's start until the meh window of the first object after it opens.
    pub fn new(kind: InputBlock, map: &PlayableBeatmap) -> Self {
        // lazer: `getValidJudgementTime`: `StartTime - HitWindows.WindowFor(Meh)`. Only a circle has hit windows (a slider's and a
        // spinner's are `HitWindows.Empty`, a window of 0).
        let valid_time = |o: &osu_core::HitObject| match (&o.kind, o.hit_windows) {
            (HitObjectKind::Circle, Some(w)) => o.start_time - w.meh,
            _ => o.start_time,
        };

        let mut periods = Vec::with_capacity(map.breaks.len() + 1);

        if let Some(first) = map.objects.first() {
            periods.push(Period { start: f64::from(i32::MIN), end: valid_time(first) - 1.0 });

            for b in &map.breaks {
                // lazer: `ruleset.Objects.First(h => h.StartTime >= b.EndTime)` throws when a break has no object after it; such a map
                // does not load in lazer, here the break is left out.
                if let Some(next) = map.objects.iter().find(|h| h.start_time >= b.end_time) {
                    periods.push(Period { start: b.start_time, end: valid_time(next) - 1.0 });
                }
            }
        }

        Self { kind, last_accepted: None, non_gameplay: PeriodTracker::new(periods) }
    }

    /// A fresh play (`LastAcceptedAction` is forgotten; lazer clears it when the clock rewinds).
    pub fn reset(&mut self) {
        self.last_accepted = None;
        self.non_gameplay.nearest = 0;
    }

    /// lazer: `InputBlockingMod.Update` (`IUpdatableByPlayfield`, every pass): inside a non-gameplay period the last accepted key is forgotten.
    /// (The rewind half of lazer's check never happens here: time only moves forward.)
    pub fn update(&mut self, time: f64) {
        if self.last_accepted.is_some() && self.non_gameplay.is_in_any(time) {
            self.last_accepted = None;
        }
    }

    /// lazer: `InputBlockingMod.checkCorrectAction` for a press of button `action` (0 left, 1 right) at `time`: whether it reaches the
    /// playfield.
    pub fn accepts(&mut self, action: usize, time: f64) -> bool {
        if self.non_gameplay.is_in_any(time) {
            return true;
        }

        let valid = match self.kind {
            // lazer: OsuModAlternate.CheckValidNewAction
            InputBlock::Alternate => self.last_accepted != Some(action),
            // lazer: OsuModSingleTap.CheckValidNewAction
            InputBlock::SingleTap => self.last_accepted.is_none_or(|l| l == action),
        };

        if valid {
            self.last_accepted = Some(action);
        }

        valid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tracker(periods: &[(f64, f64)]) -> PeriodTracker {
        PeriodTracker::new(periods.iter().map(|&(start, end)| Period { start, end }).collect())
    }

    #[test]
    fn the_period_tracker_answers_like_lazers() {
        let mut t = tracker(&[(0.0, 10.0), (100.0, 200.0)]);
        assert!(t.is_in_any(5.0));
        assert!(!t.is_in_any(50.0));
        assert!(t.is_in_any(150.0));
        assert!(!t.is_in_any(250.0));
        assert!(t.is_in_any(10.0), "the end is in the period");
        assert!(!tracker(&[]).is_in_any(1.0));
    }

    #[test]
    fn alternate_blocks_the_same_key_twice_and_single_tap_a_second_key() {
        let mk = |kind| BlockState { kind, last_accepted: None, non_gameplay: tracker(&[]) };
        let mut al = mk(InputBlock::Alternate);
        assert!(al.accepts(0, 0.0));
        assert!(!al.accepts(0, 1.0));
        assert!(al.accepts(1, 2.0));
        assert!(!al.accepts(1, 3.0));
        assert!(al.accepts(0, 4.0));

        let mut sg = mk(InputBlock::SingleTap);
        assert!(sg.accepts(1, 0.0));
        assert!(sg.accepts(1, 1.0));
        assert!(!sg.accepts(0, 2.0));
        assert!(sg.accepts(1, 3.0));
    }

    #[test]
    fn a_non_gameplay_period_accepts_everything_and_remembers_nothing() {
        let mut al = BlockState { kind: InputBlock::Alternate, last_accepted: None, non_gameplay: tracker(&[(0.0, 100.0)]) };
        assert!(al.accepts(0, 50.0));
        assert!(al.accepts(0, 60.0), "inside a period the last accepted key is not updated");
        assert!(al.accepts(0, 150.0));
        assert!(!al.accepts(0, 160.0));
    }
}
