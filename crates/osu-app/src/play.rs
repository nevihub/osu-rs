//! Play mode: the player's input goes to `osu_judge::Judge` and everything on screen follows its results.
//!
//! Every input event is fed to the judge as one update at the time the event arrived; the frame is one more
//! update. The judge decides everything; this type only records what it said, in the shapes the painter and
//! the HUD ask for (`Judging`), and keeps the few things the judge does not keep (when a result came, the hit
//! error list, how the follow circle moved).

use crate::anim::{self, FollowEvent};
use crate::input::{
    Follow, HitErrorMark, HudStats, InputFrame, Judging, NestedMark, ObjectResult, SpinnerLook, Summary,
};
use crate::skin::Judgement as Mark;
use crate::sounds::{Director, SoundPlan, TimedSound};
use osu_core::{HitObjectKind, NestedKind as CoreNested, PlayableBeatmap, Vec2};
use osu_judge::{HitResult, Judge, Judgement, NestedKind};
use std::sync::Arc;

/// Base of lazer's frame-rate independent smoothing of the spinner disc (`Interpolation.Damp`), per ms.
const SPINNER_DAMP: f64 = 0.985;

pub struct PlayMode {
    map: Arc<PlayableBeatmap>,
    judge: Judge,
    /// Scratch for what the judge raises (kept to avoid allocating every frame).
    raised: Vec<Judgement>,
    /// Result of each circle, slider head and spinner.
    heads: Vec<Option<ObjectResult>>,
    /// Results of the ticks, repeats and tail of each slider (empty for other objects).
    parts: Vec<Vec<Option<NestedMark>>>,
    /// What changed the follow circle of each slider, in order.
    follow: Vec<Vec<FollowEvent>>,
    /// Whether the judge said the slider was tracked at the last look.
    tracked: Vec<bool>,
    /// Smoothed 0..1 "is being spun" of each spinner.
    spin: Vec<f32>,
    /// Slider and spinner indices, ascending by start time.
    sliders: Vec<u32>,
    spinners: Vec<u32>,
    longest_slider: f64,
    longest_spinner: f64,
    marks: Vec<HitErrorMark>,
    /// Decides the sounds (`None`: no sounds are made).
    director: Option<Director>,
    sound_out: Vec<TimedSound>,
    paused: bool,
    rate: f64,
    last_time: f64,
    end_time: f64,
    // Timing error statistics over the hits that have one (circles and slider heads that were hit).
    err_count: u32,
    err_sum: f64,
    ur_mean: f64,
    ur_sum_squares: f64,
}

fn mark_of(r: HitResult) -> Mark {
    match r {
        HitResult::Great | HitResult::Perfect => Mark::Great,
        HitResult::Ok | HitResult::Good => Mark::Ok,
        HitResult::Meh => Mark::Meh,
        HitResult::Miss => Mark::Miss,
        other if other.is_hit() => Mark::Great,
        _ => Mark::Miss,
    }
}

impl PlayMode {
    pub fn new(map: Arc<PlayableBeatmap>) -> Self {
        let n = map.objects.len();
        let mut parts = Vec::with_capacity(n);
        let mut follow = Vec::with_capacity(n);
        let mut sliders = Vec::new();
        let mut spinners = Vec::new();
        let (mut longest_slider, mut longest_spinner) = (0.0f64, 0.0f64);
        for (i, o) in map.objects.iter().enumerate() {
            match &o.kind {
                HitObjectKind::Slider(s) => {
                    parts.push(vec![None; s.nested.len()]);
                    follow.push(Vec::with_capacity(s.nested.len() + 4));
                    sliders.push(i as u32);
                    longest_slider = longest_slider.max(o.end_time - o.start_time);
                }
                HitObjectKind::Spinner(_) => {
                    parts.push(Vec::new());
                    follow.push(Vec::new());
                    spinners.push(i as u32);
                    longest_spinner = longest_spinner.max(o.end_time - o.start_time);
                }
                HitObjectKind::Circle => {
                    parts.push(Vec::new());
                    follow.push(Vec::new());
                }
            }
        }
        let end_time = map.objects.iter().map(|o| o.end_time).fold(0.0, f64::max);
        Self {
            judge: Judge::new(Arc::clone(&map)),
            map,
            raised: Vec::with_capacity(64),
            heads: vec![None; n],
            parts,
            follow,
            tracked: vec![false; n],
            spin: vec![0.0; n],
            sliders,
            spinners,
            longest_slider,
            longest_spinner,
            marks: Vec::with_capacity(n),
            director: None,
            sound_out: Vec::with_capacity(64),
            paused: false,
            rate: 1.0,
            last_time: f64::NEG_INFINITY,
            end_time,
            err_count: 0,
            err_sum: 0.0,
            ur_mean: 0.0,
            ur_sum_squares: 0.0,
        }
    }

    /// Makes the sounds of `plan` follow the judge (see [`Director`]).
    pub fn with_sounds(mut self, plan: Arc<SoundPlan>) -> Self {
        self.director = Some(Director::new(Arc::clone(&self.map), plan));
        self
    }

    /// The sound director, for tests.
    pub fn director(&self) -> Option<&Director> {
        self.director.as_ref()
    }

    /// The judge, for tests and tools that want to look at it.
    pub fn judge(&self) -> &Judge {
        &self.judge
    }

    /// Everything recorded about results is forgotten.
    fn clear(&mut self) {
        self.heads.iter_mut().for_each(|h| *h = None);
        self.parts.iter_mut().for_each(|p| p.iter_mut().for_each(|r| *r = None));
        self.follow.iter_mut().for_each(Vec::clear);
        self.tracked.iter_mut().for_each(|t| *t = false);
        self.spin.iter_mut().for_each(|s| *s = 0.0);
        self.marks.clear();
        self.sound_out.clear();
        self.raised.clear();
        self.last_time = f64::NEG_INFINITY;
        self.err_count = 0;
        self.err_sum = 0.0;
        self.ur_mean = 0.0;
        self.ur_sum_squares = 0.0;
    }

    fn feed(&mut self, time: f64, input: &InputFrame) {
        if self.paused {
            return;
        }
        let left = input.z || input.mouse_left;
        let right = input.x || input.mouse_right;
        let cursor = Vec2::new(input.cursor[0], input.cursor[1]);
        self.judge.update(time, cursor, left, right, &mut self.raised);
        let mut raised = std::mem::take(&mut self.raised);
        for j in &raised {
            self.apply(j);
        }
        if let Some(d) = self.director.as_mut() {
            d.on_update(time, &self.judge, &raised, &mut self.sound_out);
        }
        raised.clear();
        self.raised = raised;
        self.after_update(time);
    }

    /// Records one judgement the judge raised.
    fn apply(&mut self, j: &Judgement) {
        let map = Arc::clone(&self.map);
        let o = &map.objects[j.index];
        match (&o.kind, j.nested) {
            (HitObjectKind::Circle, None) => self.head_result(j, o.start_time),
            (HitObjectKind::Spinner(_), None) => {
                let time_ms = o.end_time + j.time_offset;
                self.heads[j.index] = Some(ObjectResult { kind: mark_of(j.result), time_ms, skipped: false });
            }
            (HitObjectKind::Slider(s), Some(kind @ (NestedKind::Head | NestedKind::Tick | NestedKind::Repeat | NestedKind::Tail))) => {
                // The judgement carries the part's kind and time; the part is the one with both.
                let first = s.nested.partition_point(|n| n.start_time < j.time);
                let Some(k) = (first..s.nested.len())
                    .take_while(|&k| s.nested[k].start_time == j.time)
                    .find(|&k| NestedKind::from(s.nested[k].kind) == kind)
                else {
                    return;
                };
                let n = &s.nested[k];
                match kind {
                    NestedKind::Head => self.head_result(j, n.start_time),
                    _ => {
                        let hit = j.result.is_hit();
                        let time_ms = n.start_time + j.time_offset;
                        self.parts[j.index][k] = Some(NestedMark { hit, time_ms });
                        match (n.kind, hit) {
                            (CoreNested::Tick, true) => {
                                self.follow[j.index].push(FollowEvent::Tick(time_ms));
                            }
                            (CoreNested::Repeat, true) => {
                                self.follow[j.index].push(FollowEvent::Tick(time_ms));
                            }
                            (_, false) => self.follow[j.index].push(FollowEvent::Break(time_ms)),
                            _ => {}
                        }
                        if n.kind == CoreNested::Tail {
                            // lazer: the follow circle ends with the slider, not with the early tail result.
                            let end = o.end_time;
                            self.follow[j.index].push(if hit { FollowEvent::End(end) } else { FollowEvent::EndMissed(end) });
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// A circle or a slider head got its result.
    fn head_result(&mut self, j: &Judgement, planned: f64) {
        let kind = mark_of(j.result);
        let time_ms = planned + j.time_offset;
        self.heads[j.index] = Some(ObjectResult { kind, time_ms, skipped: false });
        if j.result.is_hit() {
            self.marks.push(HitErrorMark { time_ms, error_ms: j.time_offset, kind });
            // lazer: HitEventExtensions.CalculateUnstableRate divides by the gameplay rate.
            let x = j.time_offset / self.rate;
            self.err_count += 1;
            self.err_sum += j.time_offset;
            let next_mean = self.ur_mean + (x - self.ur_mean) / f64::from(self.err_count);
            self.ur_sum_squares += (x - self.ur_mean) * (x - next_mean);
            self.ur_mean = next_mean;
        }
    }

    /// Things that follow from the judge's state rather than from one judgement: follow circle presses and
    /// releases, spinner smoothing.
    fn after_update(&mut self, time: f64) {
        let objs = &self.map.objects;
        let hi = self.sliders.partition_point(|&i| objs[i as usize].start_time <= time);
        let lo = self.sliders.partition_point(|&i| objs[i as usize].start_time < time - self.longest_slider - 100.0);
        for &i in &self.sliders[lo..hi.max(lo)] {
            let i = i as usize;
            // lazer: FollowCircle ignores tracking changes once the slider is judged.
            if self.judge.object_result(i).is_some() {
                continue;
            }
            let now = self.judge.slider_tracking(i).unwrap_or(false);
            if now != self.tracked[i] {
                self.tracked[i] = now;
                let at = time.max(objs[i].start_time);
                self.follow[i].push(if now { FollowEvent::Press(at) } else { FollowEvent::Release(at) });
            }
        }

        let dt = if self.last_time.is_finite() { (time - self.last_time).clamp(0.0, 200.0) } else { 0.0 };
        let k = (1.0 - SPINNER_DAMP.powf(dt)) as f32;
        let hi = self.spinners.partition_point(|&i| objs[i as usize].start_time <= time);
        let lo = self.spinners.partition_point(|&i| objs[i as usize].start_time < time - self.longest_spinner - 500.0);
        for &i in &self.spinners[lo..hi.max(lo)] {
            let i = i as usize;
            let on = self.judge.spinner_view(i).is_some_and(|v| v.spinning);
            self.spin[i] += (if on { 1.0 } else { 0.0 } - self.spin[i]) * k;
        }
        self.last_time = self.last_time.max(time);
    }
}

impl Judging for PlayMode {
    fn frame(&mut self, time_ms: f64, input: &InputFrame) {
        self.feed(time_ms, input);
    }

    fn reset(&mut self) {
        // The loops stop at the time play had reached.
        let at = if self.last_time.is_finite() { self.last_time } else { 0.0 };
        self.judge.reset();
        self.clear();
        if let Some(d) = self.director.as_mut() {
            d.reset(at, &mut self.sound_out);
        }
    }

    fn seek(&mut self, time_ms: f64) {
        self.judge.seek(time_ms);
        self.clear();
        self.last_time = time_ms;
        if let Some(d) = self.director.as_mut() {
            d.reset(time_ms, &mut self.sound_out);
        }
    }

    fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        if paused && let Some(d) = self.director.as_mut() {
            d.pause(if self.last_time.is_finite() { self.last_time } else { 0.0 }, &mut self.sound_out);
        }
    }

    fn set_rate(&mut self, rate: f64) {
        self.rate = rate.max(0.01);
    }

    fn take_sounds(&mut self, out: &mut Vec<TimedSound>) {
        out.append(&mut self.sound_out);
    }

    fn result(&self, index: usize) -> Option<ObjectResult> {
        if self.judge.is_skipped(index) {
            return Some(ObjectResult { kind: Mark::Great, time_ms: self.map.objects[index].start_time, skipped: true });
        }
        self.heads.get(index).copied().flatten()
    }

    fn nested(&self, index: usize, k: usize, planned_ms: f64) -> Option<NestedMark> {
        if self.judge.is_skipped(index) {
            return Some(NestedMark { hit: true, time_ms: planned_ms });
        }
        self.parts.get(index)?.get(k).copied().flatten()
    }

    fn follow_events(&self, index: usize) -> Option<&[FollowEvent]> {
        self.follow.get(index).map(Vec::as_slice)
    }

    fn follow(&self, index: usize, t: f64) -> Follow {
        let (scale, alpha) = anim::follow_from_events(&self.follow[index], t);
        Follow::Anim { scale, alpha }
    }

    fn spinner(&self, index: usize) -> Option<SpinnerLook> {
        let v = self.judge.spinner_view(index)?;
        Some(SpinnerLook { rotation: v.rotation.to_radians(), progress: v.progress.clamp(0.0, 1.0), tracking: self.spin[index] })
    }

    fn stats(&self, _time_ms: f64) -> HudStats {
        let s = self.judge.score();
        HudStats { combo: s.combo, max_combo: s.max_combo, accuracy: s.accuracy(), score: 0 }
    }

    fn hit_errors(&self, time_ms: f64, window_ms: f64, out: &mut Vec<HitErrorMark>) {
        out.clear();
        let mut from = self.marks.len();
        while from > 0 && self.marks[from - 1].time_ms >= time_ms - window_ms - 500.0 {
            from -= 1;
        }
        out.extend(self.marks[from..].iter().filter(|m| m.time_ms >= time_ms - window_ms && m.time_ms <= time_ms).copied());
    }

    fn summary(&self) -> Option<Summary> {
        if !self.judge.all_judged() || self.last_time < self.end_time {
            return None;
        }
        let s = self.judge.score();
        let n = f64::from(self.err_count);
        Some(Summary {
            accuracy: s.accuracy(),
            max_combo: s.max_combo,
            great: s.count(HitResult::Great),
            ok: s.count(HitResult::Ok),
            meh: s.count(HitResult::Meh),
            miss: s.count(HitResult::Miss),
            tick_hit: s.count(HitResult::LargeTickHit),
            tick_miss: s.count(HitResult::LargeTickMiss),
            tail_hit: s.count(HitResult::SliderTailHit),
            tail_miss: s.count(HitResult::IgnoreMiss),
            mean_error_ms: (self.err_count > 0).then(|| self.err_sum / n),
            unstable_rate: (self.err_count > 0).then(|| 10.0 * (self.ur_sum_squares / n).sqrt()),
        })
    }
}
