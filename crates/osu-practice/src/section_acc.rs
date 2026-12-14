//! Running practice statistics over a run of judgements: a live attempt in the app and a column
//! of the replay report use the same updates.

use osu_judge::{HitResult, Judgement};

/// Timing and accuracy of the objects inside one section.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SectionStats {
    /// lazer's accuracy formula over the section's judgements (1 when nothing was judged).
    pub accuracy: f64,
    pub misses: u32,
    /// Judgements counted.
    pub judged: u32,
    /// lazer: unstable rate over the section's hits (`None` without a hit).
    pub unstable_rate: Option<f64>,
    /// Signed error in real milliseconds, adjusted by the playback rate at each hit.
    pub mean_error_ms: Option<f64>,
}

/// Running practice statistics. Both a live attempt and a column of the replay report use the same updates.
#[derive(Clone, Copy, Default)]
pub struct SectionAcc {
    base: i64,
    max_base: i64,
    misses: u32,
    judged: u32,
    pub basics: u32,
    pub err_count: u32,
    mean: f64,
    sum_squares: f64,
}

impl SectionAcc {
    pub fn record(&mut self, j: &Judgement) {
        if j.max_result.affects_accuracy() {
            self.max_base += j.max_result.base_score();
            self.judged += 1;
        }
        if j.result.affects_accuracy() {
            self.base += j.result.base_score();
        }
        self.basics += u32::from(j.result.is_basic());
        self.misses += u32::from(j.result == HitResult::Miss);
    }

    pub fn timing(&mut self, error_ms: f64) {
        self.err_count += 1;
        let next = self.mean + (error_ms - self.mean) / f64::from(self.err_count);
        self.sum_squares += (error_ms - self.mean) * (error_ms - next);
        self.mean = next;
    }

    /// Remove a prefix without replaying the window. The last term removes the variance between the two groups.
    pub fn since(self, earlier: Self) -> Self {
        let err_count = self.err_count - earlier.err_count;
        let (n, p) = (f64::from(err_count), f64::from(earlier.err_count));
        let mean = if err_count == 0 { 0.0 } else { self.mean + (self.mean - earlier.mean) * p / n };
        let between = (mean - earlier.mean).powi(2) * n * p / (n + p).max(1.0);
        Self {
            base: self.base - earlier.base,
            max_base: self.max_base - earlier.max_base,
            judged: self.judged - earlier.judged,
            basics: self.basics - earlier.basics,
            misses: self.misses - earlier.misses,
            err_count,
            mean,
            sum_squares: (self.sum_squares - earlier.sum_squares - between).max(0.0),
        }
    }

    pub fn stats(self) -> SectionStats {
        SectionStats {
            accuracy: if self.max_base > 0 { self.base as f64 / self.max_base as f64 } else { 1.0 },
            misses: self.misses,
            judged: self.judged,
            unstable_rate: (self.err_count > 0).then(|| 10.0 * (self.sum_squares / f64::from(self.err_count)).sqrt()),
            mean_error_ms: (self.err_count > 0).then_some(self.mean),
        }
    }
}
