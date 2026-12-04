//! Timing, difficulty (slider velocity) and effect control points.
//!
//! lazer: osu.Game/Beatmaps/ControlPoints/*.cs, Beatmaps/Legacy/LegacyControlPointInfo.cs and the
//! control point handling of Beatmaps/Formats/LegacyBeatmapDecoder.cs (handleTimingPoint,
//! addControlPoint, flushPendingPoints).

use crate::samples::SamplePoint;

/// Default beat length of lazer's `TimingControlPoint.DEFAULT` (60 BPM).
pub const DEFAULT_BEAT_LENGTH: f64 = 1000.0;

/// lazer: TimingControlPoint. `beat_length` is clamped to 6..=60000 like lazer's bindable.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TimingPoint {
    pub time: f64,
    pub beat_length: f64,
    pub time_signature: i32,
    pub omit_first_bar_line: bool,
}

impl TimingPoint {
    pub const DEFAULT: TimingPoint = TimingPoint {
        time: 0.0,
        beat_length: DEFAULT_BEAT_LENGTH,
        time_signature: 4,
        omit_first_bar_line: false,
    };

    /// Beats per minute.
    pub fn bpm(&self) -> f64 {
        60000.0 / self.beat_length
    }
}

/// lazer: DifficultyControlPoint. `slider_velocity` is clamped to 0.1..=10.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DifficultyPoint {
    pub time: f64,
    pub slider_velocity: f64,
    pub generate_ticks: bool,
}

impl DifficultyPoint {
    pub const DEFAULT: DifficultyPoint = DifficultyPoint {
        time: 0.0,
        slider_velocity: 1.0,
        generate_ticks: true,
    };

    fn is_redundant(&self, existing: &DifficultyPoint) -> bool {
        self.generate_ticks == existing.generate_ticks && self.slider_velocity == existing.slider_velocity
    }
}

/// lazer: EffectControlPoint (only kiai matters for the osu! ruleset).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct EffectPoint {
    pub time: f64,
    pub kiai: bool,
}

impl EffectPoint {
    pub const DEFAULT: EffectPoint = EffectPoint { time: 0.0, kiai: false };

    fn is_redundant(&self, existing: &EffectPoint) -> bool {
        self.kiai == existing.kiai
    }
}

trait Timed {
    fn time(&self) -> f64;
}
impl Timed for TimingPoint {
    fn time(&self) -> f64 {
        self.time
    }
}
impl Timed for DifficultyPoint {
    fn time(&self) -> f64 {
        self.time
    }
}
impl Timed for EffectPoint {
    fn time(&self) -> f64 {
        self.time
    }
}
impl Timed for SamplePoint {
    fn time(&self) -> f64 {
        self.time
    }
}

/// lazer: ControlPointInfo.BinarySearch(list, time): the last point whose time is `<= time`.
fn binary_search<T: Timed>(list: &[T], time: f64) -> Option<&T> {
    // Points are sorted by time with unique times, so this is the partition point.
    let idx = list.partition_point(|p| p.time() <= time);
    if idx == 0 { None } else { Some(&list[idx - 1]) }
}

/// Inserts `point`, replacing a point of the same type at exactly the same time
/// (lazer: ControlPointGroup.Add removes the existing point of that type).
fn insert_sorted<T: Timed>(list: &mut Vec<T>, point: T) {
    let t = point.time();
    let idx = list.partition_point(|p| p.time() < t);
    if idx < list.len() && list[idx].time() == t {
        list[idx] = point;
    } else {
        list.insert(idx, point);
    }
}

/// All control points of a beatmap, sorted by time.
#[derive(Clone, Debug, Default)]
pub struct ControlPoints {
    timing: Vec<TimingPoint>,
    difficulty: Vec<DifficultyPoint>,
    effect: Vec<EffectPoint>,
    /// Sample points as the decoder left them. lazer applies hit sounds with these, before the
    /// converter clones the control points, so [`ControlPoints::deep_clone`] keeps them as they are.
    samples: Vec<SamplePoint>,
}

impl ControlPoints {
    pub fn timing_points(&self) -> &[TimingPoint] {
        &self.timing
    }

    pub fn difficulty_points(&self) -> &[DifficultyPoint] {
        &self.difficulty
    }

    pub fn effect_points(&self) -> &[EffectPoint] {
        &self.effect
    }

    /// lazer: `LegacyControlPointInfo.SamplePoints`.
    pub fn sample_points(&self) -> &[SamplePoint] {
        &self.samples
    }

    /// lazer: SamplePointAt. Before the first point the first point applies; with no points, the default.
    pub fn sample_point_at(&self, time: f64) -> SamplePoint {
        binary_search(&self.samples, time)
            .or_else(|| self.samples.first())
            .copied()
            .unwrap_or(SamplePoint::DEFAULT)
    }

    /// lazer: TimingPointAt. Falls back to the first timing point, then to the 60 BPM default.
    pub fn timing_point_at(&self, time: f64) -> TimingPoint {
        binary_search(&self.timing, time)
            .or_else(|| self.timing.first())
            .copied()
            .unwrap_or(TimingPoint::DEFAULT)
    }

    /// lazer: DifficultyPointAt.
    pub fn difficulty_point_at(&self, time: f64) -> DifficultyPoint {
        binary_search(&self.difficulty, time).copied().unwrap_or(DifficultyPoint::DEFAULT)
    }

    /// lazer: EffectPointAt.
    pub fn effect_point_at(&self, time: f64) -> EffectPoint {
        binary_search(&self.effect, time).copied().unwrap_or(EffectPoint::DEFAULT)
    }

    /// lazer: ControlPointInfo.Add for a timing point (never redundant).
    pub(crate) fn add_timing(&mut self, point: TimingPoint) {
        insert_sorted(&mut self.timing, point);
    }

    /// lazer: LegacyControlPointInfo.Add for a difficulty point (dropped when redundant).
    pub(crate) fn add_difficulty(&mut self, point: DifficultyPoint) {
        let existing = self.difficulty_point_at(point.time);
        if point.is_redundant(&existing) {
            return;
        }
        insert_sorted(&mut self.difficulty, point);
    }

    /// lazer: ControlPointInfo.Add for an effect point (dropped when redundant).
    pub(crate) fn add_effect(&mut self, point: EffectPoint) {
        let existing = self.effect_point_at(point.time);
        if point.is_redundant(&existing) {
            return;
        }
        insert_sorted(&mut self.effect, point);
    }

    /// lazer: LegacyControlPointInfo.CheckAlreadyExisting for a sample point (dropped when redundant).
    /// "intentionally don't use SamplePointAt (we always need to consider the first sample point)".
    pub(crate) fn add_sample(&mut self, point: SamplePoint) {
        if let Some(existing) = binary_search(&self.samples, point.time)
            && point.is_redundant(existing)
        {
            return;
        }
        insert_sorted(&mut self.samples, point);
    }

    /// lazer: ControlPointInfo.DeepClone. The converter re-adds every point in time order, which
    /// drops points that are only redundant once sorted.
    pub(crate) fn deep_clone(&self) -> ControlPoints {
        let mut out = ControlPoints::default();
        for p in &self.timing {
            out.add_timing(*p);
        }
        for p in &self.difficulty {
            out.add_difficulty(*p);
        }
        for p in &self.effect {
            out.add_effect(*p);
        }
        out.samples = self.samples.clone();
        out
    }
}

/// One control point line waiting to be flushed (lazer: pendingControlPoints).
#[derive(Clone, Copy, Debug)]
enum Pending {
    Timing(TimingPoint),
    Difficulty(DifficultyPoint),
    Effect(EffectPoint),
    Sample(SamplePoint),
}

/// The values of one `[TimingPoints]` line.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TimingLine {
    pub time: f64,
    pub beat_length: f64,
    pub time_signature: i32,
    pub timing_change: bool,
    pub kiai: bool,
    pub omit_first_bar_line: bool,
    /// The sample control point of the line (its `time` is replaced by `time` above).
    pub sample: SamplePoint,
}

/// Builds [`ControlPoints`] from `[TimingPoints]` lines the way lazer's decoder does.
#[derive(Debug, Default)]
pub(crate) struct ControlPointBuilder {
    points: ControlPoints,
    pending: Vec<Pending>,
    pending_time: f64,
}

impl ControlPointBuilder {
    /// lazer: LegacyBeatmapDecoder.handleTimingPoint, for the parts that matter to the osu! ruleset.
    /// `line.time` already has the old-format offset applied.
    pub(crate) fn add_line(&mut self, line: TimingLine) -> Result<(), String> {
        let TimingLine { time, beat_length, time_signature, timing_change, kiai, omit_first_bar_line, sample } = line;

        // If beat_length is NaN, the speed multiplier stays 1 because every comparison against NaN is false.
        let speed_multiplier = if beat_length < 0.0 { 100.0 / -beat_length } else { 1.0 };

        if timing_change {
            if beat_length.is_nan() {
                return Err("Beat length cannot be NaN in a timing control point".into());
            }

            let point = TimingPoint {
                time,
                beat_length: beat_length.clamp(6.0, 60000.0),
                time_signature,
                omit_first_bar_line,
            };
            self.add_pending(time, Pending::Timing(point), true);
        }

        let diff = DifficultyPoint {
            time,
            generate_ticks: !beat_length.is_nan(),
            slider_velocity: speed_multiplier.clamp(0.1, 10.0),
        };
        self.add_pending(time, Pending::Difficulty(diff), timing_change);

        self.add_pending(time, Pending::Effect(EffectPoint { time, kiai }), timing_change);
        self.add_pending(time, Pending::Sample(SamplePoint { time, ..sample }), timing_change);
        Ok(())
    }

    fn add_pending(&mut self, time: f64, point: Pending, timing_change: bool) {
        if time != self.pending_time {
            self.flush();
        }

        if timing_change {
            self.pending.insert(0, point);
        } else {
            self.pending.push(point);
        }

        self.pending_time = time;
    }

    /// lazer: flushPendingPoints. Later (non timing change) points win over earlier ones.
    fn flush(&mut self) {
        let (mut seen_timing, mut seen_diff, mut seen_effect, mut seen_sample) = (false, false, false, false);

        for p in self.pending.iter().rev() {
            match *p {
                Pending::Timing(t) if !seen_timing => {
                    seen_timing = true;
                    self.points.add_timing(t);
                }
                Pending::Difficulty(d) if !seen_diff => {
                    seen_diff = true;
                    self.points.add_difficulty(d);
                }
                Pending::Effect(e) if !seen_effect => {
                    seen_effect = true;
                    self.points.add_effect(e);
                }
                Pending::Sample(p) if !seen_sample => {
                    seen_sample = true;
                    self.points.add_sample(p);
                }
                _ => {}
            }
        }

        self.pending.clear();
    }

    pub(crate) fn finish(mut self) -> ControlPoints {
        self.flush();
        self.points
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples::Bank;

    fn build(lines: &[(f64, f64, bool)]) -> ControlPoints {
        let mut b = ControlPointBuilder::default();
        for &(t, bl, tc) in lines {
            b.add_line(TimingLine {
                time: t,
                beat_length: bl,
                time_signature: 4,
                timing_change: tc,
                kiai: false,
                omit_first_bar_line: false,
                sample: SamplePoint::DEFAULT,
            })
            .unwrap();
        }
        b.finish().deep_clone()
    }

    #[test]
    fn lookup_falls_back_to_first_point_before_start() {
        let c = build(&[(1000.0, 500.0, true), (5000.0, 250.0, true)]);
        assert_eq!(c.timing_point_at(0.0).beat_length, 500.0);
        assert_eq!(c.timing_point_at(1000.0).beat_length, 500.0);
        assert_eq!(c.timing_point_at(4999.9).beat_length, 500.0);
        assert_eq!(c.timing_point_at(5000.0).beat_length, 250.0);
        assert_eq!(ControlPoints::default().timing_point_at(0.0).beat_length, 1000.0);
    }

    #[test]
    fn inherited_lines_become_slider_velocity() {
        let c = build(&[(0.0, 500.0, true), (1000.0, -50.0, false), (2000.0, -100.0, false)]);
        // 100 / 50 = 2.0, then back to 1.0 which differs from 2.0 so it is kept.
        assert_eq!(c.difficulty_point_at(1500.0).slider_velocity, 2.0);
        assert_eq!(c.difficulty_point_at(2500.0).slider_velocity, 1.0);
        // Before any difficulty point: the default.
        assert_eq!(c.difficulty_point_at(-5.0).slider_velocity, 1.0);
    }

    #[test]
    fn redundant_difficulty_points_are_dropped() {
        let c = build(&[(0.0, 500.0, true), (1000.0, 400.0, true)]);
        // Both uninherited lines carry velocity 1, equal to the default: nothing is stored.
        assert!(c.difficulty_points().is_empty());
    }

    #[test]
    fn beat_length_is_clamped() {
        let c = build(&[(0.0, 1.0, true)]);
        assert_eq!(c.timing_point_at(0.0).beat_length, 6.0);
        let c = build(&[(0.0, 1.0e9, true)]);
        assert_eq!(c.timing_point_at(0.0).beat_length, 60000.0);
    }

    #[test]
    fn slider_velocity_is_clamped() {
        let c = build(&[(0.0, 500.0, true), (10.0, -1.0, false)]);
        assert_eq!(c.difficulty_point_at(10.0).slider_velocity, 10.0);
    }

    #[test]
    fn nan_beat_length_disables_ticks() {
        let c = build(&[(0.0, 500.0, true), (10.0, f64::NAN, false)]);
        assert!(!c.difficulty_point_at(10.0).generate_ticks);
        assert!(c.difficulty_point_at(9.0).generate_ticks);
    }

    #[test]
    fn same_time_lines_resolve_like_lazer() {
        // Two timing-change lines at one time: the first one wins (inserts go to the front, flush walks from the end).
        let c = build(&[(0.0, 400.0, true), (0.0, 800.0, true)]);
        assert_eq!(c.timing_point_at(0.0).beat_length, 400.0);
        // A non-timing-change line at the same time wins for the difficulty point.
        let c = build(&[(0.0, 400.0, true), (0.0, -50.0, false)]);
        assert_eq!(c.difficulty_point_at(0.0).slider_velocity, 2.0);
    }

    fn sample_line(time: f64, timing_change: bool, bank: Bank, volume: i32, custom_bank: i32) -> TimingLine {
        TimingLine {
            time,
            beat_length: 500.0,
            time_signature: 4,
            timing_change,
            kiai: false,
            omit_first_bar_line: false,
            sample: SamplePoint { time, bank, volume, custom_bank },
        }
    }

    #[test]
    fn sample_points_drop_repeats_and_fall_back_to_the_first_point() {
        let mut b = ControlPointBuilder::default();
        b.add_line(sample_line(1000.0, true, Bank::Soft, 70, 0)).unwrap();
        // Same bank, volume and custom bank as the point in force: redundant, not stored.
        b.add_line(sample_line(2000.0, true, Bank::Soft, 70, 0)).unwrap();
        b.add_line(sample_line(3000.0, true, Bank::Drum, 70, 2)).unwrap();
        // Only the custom bank differs: kept.
        b.add_line(sample_line(4000.0, true, Bank::Drum, 70, 3)).unwrap();
        let c = b.finish().deep_clone();

        assert_eq!(c.sample_points().iter().map(|p| p.time).collect::<Vec<_>>(), [1000.0, 3000.0, 4000.0]);
        // Before the first point the first point applies.
        assert_eq!(c.sample_point_at(-50.0).bank, Bank::Soft);
        assert_eq!(c.sample_point_at(2999.9).bank, Bank::Soft);
        assert_eq!(c.sample_point_at(3000.0).custom_bank, 2);
        // No points at all: lazer's default.
        assert_eq!(ControlPoints::default().sample_point_at(5.0), SamplePoint::DEFAULT);
    }

    #[test]
    fn a_later_line_at_the_same_time_wins_the_sample_point_unless_both_change_timing() {
        let mut b = ControlPointBuilder::default();
        b.add_line(sample_line(0.0, true, Bank::Normal, 100, 0)).unwrap();
        b.add_line(sample_line(0.0, false, Bank::Drum, 40, 0)).unwrap();
        assert_eq!(b.finish().sample_point_at(0.0).bank, Bank::Drum);

        let mut b = ControlPointBuilder::default();
        b.add_line(sample_line(0.0, true, Bank::Soft, 50, 0)).unwrap();
        b.add_line(sample_line(0.0, true, Bank::Drum, 40, 0)).unwrap();
        assert_eq!(b.finish().sample_point_at(0.0).bank, Bank::Soft);
    }
}
