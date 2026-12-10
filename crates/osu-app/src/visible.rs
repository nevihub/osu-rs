//! Which objects can be on screen at a time, without scanning the whole map.

use crate::anim::{CIRCLE_LIFETIME, SLIDER_LINGER, SPINNER_FADE_OUT};
use osu_core::{HitObject, HitObjectKind};

/// Objects that stay for longer than this after their start time (long sliders, spinners) are kept in a
/// short side list instead of widening the window every other object is searched in.
const LONG_LIMIT: f64 = 3000.0;

/// The time span in which an object draws anything: `(appear, gone)` in ms of map time.
pub fn lifetime(o: &HitObject) -> (f64, f64) {
    let appear = o.start_time - o.time_preempt;
    let gone = match &o.kind {
        HitObjectKind::Circle => o.start_time + CIRCLE_LIFETIME,
        // The head circle's piece outlives a short slider's own fade.
        HitObjectKind::Slider(_) => (o.end_time + SLIDER_LINGER).max(o.start_time + CIRCLE_LIFETIME),
        HitObjectKind::Spinner(_) => o.end_time + SPINNER_FADE_OUT,
    };
    // The judgement mark and its rings outlive the object by up to 1000 ms, the legacy hit lighting (and a hit that
    // came late) by up to 1700 ms.
    (appear, gone.max(o.end_time + 1700.0))
}

/// Index over the objects of one map, sorted by start time.
pub struct VisibleIndex {
    starts: Vec<f64>,
    spans: Vec<(f64, f64)>,
    long: Vec<u32>,
    max_preempt: f64,
}

impl VisibleIndex {
    /// Panics if the objects are not sorted by start time (lazer sorts them; a map that is not sorted is a
    /// bug upstream and must not silently draw wrongly).
    pub fn new(objects: &[HitObject]) -> Self {
        let starts: Vec<f64> = objects.iter().map(|o| o.start_time).collect();
        assert!(starts.windows(2).all(|w| w[0] <= w[1]), "hit objects are not sorted by start time");
        let spans: Vec<(f64, f64)> = objects.iter().map(lifetime).collect();
        let long = spans
            .iter()
            .enumerate()
            .filter(|(i, s)| s.1 - starts[*i] > LONG_LIMIT)
            .map(|(i, _)| i as u32)
            .collect();
        let max_preempt = objects.iter().map(|o| o.time_preempt).fold(0.0, f64::max);
        Self { starts, spans, long, max_preempt }
    }

    pub fn span(&self, i: usize) -> (f64, f64) {
        self.spans[i]
    }

    /// Fills `out` with the indices of the objects visible at `t`, in start-time order. Keeps `out`'s memory.
    pub fn at(&self, t: f64, out: &mut Vec<u32>) {
        out.clear();
        let hi = self.starts.partition_point(|&s| s <= t + self.max_preempt);
        let lo = self.starts.partition_point(|&s| s < t - LONG_LIMIT);
        let lo = lo.min(hi);
        for (i, &(a, g)) in self.spans.iter().enumerate().take(hi).skip(lo) {
            if a <= t && t < g {
                out.push(i as u32);
            }
        }
        let mut added_long = false;
        for &i in &self.long {
            let iu = i as usize;
            if iu >= lo && iu < hi {
                continue; // already looked at
            }
            let (a, g) = self.spans[iu];
            if a <= t && t < g {
                out.push(i);
                added_long = true;
            }
        }
        if added_long {
            out.sort_unstable();
        }
    }

    /// The same answer by looking at every object. For tests.
    pub fn at_brute_force(&self, t: f64) -> Vec<u32> {
        (0..self.spans.len() as u32)
            .filter(|&i| {
                let (a, g) = self.spans[i as usize];
                a <= t && t < g
            })
            .collect()
    }
}
