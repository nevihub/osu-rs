//! The spins-per-minute reading of a spinner, as lazer shows it.

use std::collections::VecDeque;

/// lazer: SpinnerSpmCalculator.spm_count_duration (not 600, to avoid frame rounding issues).
const SPM_COUNT_DURATION: f64 = 595.0;

/// lazer: osu-framework `Precision.DOUBLE_EPSILON`.
const DOUBLE_EPSILON: f64 = 1e-7;

#[derive(Clone, Copy, Default, Debug)]
struct RotationRecord {
    rotation: f32,
    time: f64,
}

/// lazer: SpinnerSpmCalculator. Fed the spinner's total rotation (degrees) at every update; the result is the
/// rate over the last ~595 ms of samples.
#[derive(Clone, Debug)]
pub struct SpmCalculator {
    records: VecDeque<RotationRecord>,
    last_record: RotationRecord,
    result: f64,
}

impl Default for SpmCalculator {
    fn default() -> Self {
        Self::new()
    }
}

impl SpmCalculator {
    pub fn new() -> Self {
        // Room for the samples of 595 ms at the fastest judge-pass rate input can drive (one pass per
        // 8 kHz mouse report: 4760 samples), so a steady frame never grows the buffer.
        SpmCalculator { records: VecDeque::with_capacity(8192), last_record: RotationRecord::default(), result: 0.0 }
    }

    /// lazer: SpinnerSpmCalculator.resetState (the spinner was applied again): no samples, a result of 0.
    pub fn reset(&mut self) {
        self.records.clear();
        self.last_record = RotationRecord::default();
        self.result = 0.0;
    }

    /// The spins per minute as of the last `set_rotation` (lazer: `Result`).
    pub fn result(&self) -> f64 {
        self.result
    }

    /// lazer: SpinnerSpmCalculator.SetRotation. `now` is `Time.Current` (map time in ms), `current_rotation` the
    /// spinner's `TotalRotation` in degrees.
    /// Returns the new `Result` when it changed.
    pub fn set_rotation(&mut self, now: f64, current_rotation: f32) -> Option<f64> {
        // If we've gone back in time, it's fine to work with a fresh set of records for now.
        if !self.records.is_empty() && now < self.last_record.time {
            self.records.clear();
        }

        // Never calculate SPM by same time of record to avoid 0 / 0 = NaN or X / 0 = Infinity result.
        if !self.records.is_empty() && (now - self.last_record.time).abs() <= DOUBLE_EPSILON {
            return None;
        }

        let mut changed = None;
        if let Some(&first) = self.records.front() {
            let mut record = first;
            while let Some(&head) = self.records.front()
                && now - head.time > SPM_COUNT_DURATION
            {
                record = head;
                self.records.pop_front();
            }

            // float - float, then widened for the double division.
            let value = f64::from(current_rotation - record.rotation) / (now - record.time) * 1000.0 * 60.0 / 360.0;
            if value != self.result {
                self.result = value;
                changed = Some(value);
            }
        }

        self.last_record = RotationRecord { rotation: current_rotation, time: now };
        self.records.push_back(self.last_record);
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Degrees per ms of one spin per minute is 360 / 60000; a rotation `d` over `ms` reads `d / ms * 1000 * 60 / 360`.
    fn spm(degrees: f64, ms: f64) -> f64 {
        degrees / ms * 1000.0 * 60.0 / 360.0
    }

    #[test]
    fn first_sample_gives_nothing() {
        let mut c = SpmCalculator::new();
        c.set_rotation(1000.0, 0.0);
        assert_eq!(c.result(), 0.0);
    }

    #[test]
    fn steady_spin_reads_its_rate() {
        // 720 degrees a second is 2 spins a second, 120 a minute; sampled every 16 ms for 320 ms.
        let mut c = SpmCalculator::new();
        for k in 0..=20 {
            c.set_rotation(1000.0 + f64::from(k) * 16.0, (f64::from(k) * 16.0 * 0.72) as f32);
        }
        assert!((c.result() - 120.0).abs() < 0.01, "{}", c.result());
    }

    /// Hand-computed with lazer's rules: the base is the oldest record, or when records are older than 595 ms the
    /// newest of those (which is then dropped).
    #[test]
    fn hand_computed_window() {
        let mut c = SpmCalculator::new();
        c.set_rotation(0.0, 0.0);
        c.set_rotation(200.0, 100.0);
        // base (0 ms): 100 degrees in 200 ms.
        assert!((c.result() - spm(100.0, 200.0)).abs() < 1e-9, "{}", c.result());
        assert!((c.result() - 83.333_333_333_333_33).abs() < 1e-9);
        c.set_rotation(400.0, 400.0);
        // The 0 ms record is 400 ms old: still the base. 400 degrees in 400 ms.
        assert!((c.result() - 1000.0 / 6.0).abs() < 1e-9, "{}", c.result());
        c.set_rotation(600.0, 700.0);
        // The 0 ms record is 600 ms old, over 595: it is dequeued and is the base. 700 degrees in 600 ms.
        assert!((c.result() - spm(700.0, 600.0)).abs() < 1e-9, "{}", c.result());
        assert!((c.result() - 194.444_444_444_444_4).abs() < 1e-9);
        c.set_rotation(800.0, 1000.0);
        // The 200 ms record (100 degrees) is 600 ms old: the base. 900 degrees in 600 ms = 250 spm.
        assert!((c.result() - 250.0).abs() < 1e-9, "{}", c.result());
        assert_eq!(c.records.len(), 3);
    }

    #[test]
    fn window_edge_is_exclusive_at_595() {
        let mut c = SpmCalculator::new();
        c.set_rotation(0.0, 0.0);
        c.set_rotation(595.0, 360.0);
        // 595 ms old is not over 595: the record stays and is the base. 1 spin in 595 ms.
        assert!((c.result() - spm(360.0, 595.0)).abs() < 1e-9);
        assert_eq!(c.records.len(), 2);
        c.set_rotation(595.5, 360.0);
        // The first record is now 595.5 ms old: dequeued and used as the base. 360 degrees in 595.5 ms.
        assert!((c.result() - spm(360.0, 595.5)).abs() < 1e-9, "{}", c.result());
        assert_eq!(c.records.len(), 2);
    }

    #[test]
    fn same_time_is_ignored_and_rewind_starts_afresh() {
        let mut c = SpmCalculator::new();
        c.set_rotation(100.0, 0.0);
        c.set_rotation(200.0, 60.0);
        let r = c.result();
        assert!((r - spm(60.0, 100.0)).abs() < 1e-9);
        c.set_rotation(200.0, 9999.0);
        assert_eq!(c.result(), r);
        assert_eq!(c.records.len(), 2);
        // Back in time: the records are dropped and this sample starts a new series (the result stays until the next).
        c.set_rotation(50.0, 10.0);
        assert_eq!(c.records.len(), 1);
        assert_eq!(c.result(), r);
        c.set_rotation(150.0, 70.0);
        assert!((c.result() - spm(60.0, 100.0)).abs() < 1e-9);
        c.reset();
        assert_eq!(c.result(), 0.0);
    }
}
