//! The update passes of lazer's replay playback at a chosen host step, for headless runs.
//!
//! This is a copy of the pass generation in `osu-judge/src/replay.rs` (`run_replay_observed`, `ReferenceClock`, `FrameCursor`) with
//! the host step as a parameter: `osu-judge` fixes it at 16 ms, the oracle's `player` runs use 4 ms. PROPOSAL for osu-judge:
//! a `step_ms` parameter on `ReferenceClock` and a pass iterator, so this copy can go.
//!
//! lazer: osu.Game/Rulesets/UI/FrameStabilityContainer.cs (`updateClock`, `applyFrameStability`, `updateReplay`),
//! osu.Game/Rulesets/Replays/FramedReplayInputHandler.cs (`SetFrameFromTime`),
//! osu.Game.Rulesets.Osu/Replays/OsuFramedReplayInputHandler.cs (`CollectReplayInputs`).

use osu_core::Vec2;
use osu_judge::{ReplayFrame, SIXTY_FRAME_TIME};

/// lazer: FramedBeatmapClock sets `DriftRecoveryHalfLife = 80` on its InterpolatingFramedClock.
const DRIFT_RECOVERY_HALF_LIFE: f64 = 80.0;

/// The clock time of the pass where the interpolating clock takes over (fitted to the oracle, see `ReferenceClock::next_time`).
const HANDOVER_TIME_MS: f64 = 16.0;

/// `osu_judge::ReferenceClock` with the host step as a parameter.
pub struct ReferenceClock {
    step: f64,
    time: f64,
    started: bool,
    source: Option<f64>,
}

impl ReferenceClock {
    pub fn new(first_object_time: f64, step: f64) -> Self {
        Self { step, time: (first_object_time - 2000.0).min(0.0), started: false, source: None }
    }

    pub fn next_time(&mut self) -> f64 {
        if !self.started {
            self.started = true;
        } else if let Some(source) = &mut self.source {
            *source += self.step;
            let current = self.time + self.step;
            let amount = 1.0 - 0.5_f64.powf(self.step / DRIFT_RECOVERY_HALF_LIFE);
            self.time = (current + (*source - current) * amount).max(self.time);
        } else {
            self.time += self.step;
        }
        // shortcut: the hand-over to the interpolating clock is fitted, not derived. The oracle's `player --step-ms 4` passes on
        // repeat_sliders.osu (first object at 32 ms, so the pre-roll runs from -1968) follow `time_k = s_k + 4 * r^((s_k - 12) / 4)`
        // exactly (r = 0.5^(step / half life), s_k the source on the step grid) to 1e-9 at seven snapshots from 101 to 1400 ms:
        // the clock runs undamped one step above the source until the pass at 16 ms, where the source starts (12 ms). With a 16 ms
        // step that pass is the second non-negative one, which is what `osu_judge::ReferenceClock` counts. Upgrade when the
        // hand-over is read from InterpolatingFramedClock with the track's start (seek to 0) modelled.
        if self.source.is_none() && self.time >= HANDOVER_TIME_MS {
            self.source = Some(self.time - self.step);
        }
        self.time
    }
}

struct FrameCursor {
    frames: Vec<ReplayFrame>,
    index: isize,
    current_time: f64,
}

impl FrameCursor {
    fn frame_time(&self, index: isize) -> f64 {
        if index < 0 {
            f64::NEG_INFINITY
        } else if index as usize >= self.frames.len() {
            f64::INFINITY
        } else {
            self.frames[index as usize].time
        }
    }

    fn set_frame_from_time(&mut self, mut time: f64) -> f64 {
        let mut frame_start = self.frame_time(self.index);
        let mut frame_end = self.frame_time(self.index + 1);
        if frame_end <= time {
            time = frame_end;
            self.index += 1;
        } else if time < frame_start && self.current_time == frame_start {
            self.index -= 1;
        }
        frame_start = self.frame_time(self.index);
        frame_end = self.frame_time(self.index + 1);
        self.current_time = time.clamp(frame_start, frame_end);
        self.current_time
    }

    fn input(&self) -> (Vec2, bool, bool) {
        let n = self.frames.len();
        let start = &self.frames[self.index.max(0) as usize];
        let end = &self.frames[((self.index + 1).min(n as isize - 1)) as usize];
        let pos = interpolate(self.current_time, start, end);
        match self.index {
            i if i < 0 => (pos, false, false),
            i => {
                let f = &self.frames[i as usize];
                (pos, f.left, f.right)
            }
        }
    }
}

fn interpolate(time: f64, start: &ReplayFrame, end: &ReplayFrame) -> Vec2 {
    let current = (time - start.time) as f32;
    let duration = (end.time - start.time) as f32;
    let v1 = Vec2::new(start.x, start.y);
    let v2 = Vec2::new(end.x, end.y);
    if duration == 0.0 || current == 0.0 {
        return v1;
    }
    let t = (current / duration) as f64 as f32;
    v1 + t * (v2 - v1)
}

/// One update pass: what lazer's playfield sees as `Time.Current` and the replay input at it.
#[derive(Clone, Copy, Debug)]
pub struct Pass {
    pub time: f64,
    pub cursor: Vec2,
    pub left: bool,
    pub right: bool,
    /// The reference clock's time of the host frame this pass belongs to.
    pub reference: f64,
}

/// The passes of a replay, one per call, in lazer's order (`osu_judge::run_replay_observed`'s loop as an iterator).
pub struct PassDriver {
    cursor: FrameCursor,
    clock: ReferenceClock,
    gameplay_start: f64,
    reference: f64,
    manual: f64,
    started: bool,
    host_frame_done: bool,
}

impl PassDriver {
    /// `first_object_time`: `objects[0].start_time`; `first_object_preempt`: its `time_preempt` (only for an empty replay).
    pub fn new(frames: &[ReplayFrame], first_object_time: f64, first_object_preempt: f64, step: f64) -> PassDriver {
        let dummy = [ReplayFrame { time: first_object_time - first_object_preempt, x: 0.0, y: 0.0, left: false, right: false }];
        let frames = if frames.is_empty() { dummy.to_vec() } else { frames.to_vec() };
        PassDriver {
            cursor: FrameCursor { frames, index: -1, current_time: f64::NEG_INFINITY },
            clock: ReferenceClock::new(first_object_time, step),
            gameplay_start: first_object_time - 2000.0,
            reference: 0.0,
            manual: 0.0,
            started: false,
            host_frame_done: true,
        }
    }

    fn pass(&self, time: f64) -> Pass {
        let (cursor, left, right) = self.cursor.input();
        Pass { time, cursor, left, right, reference: self.reference }
    }

    /// The next pass.
    pub fn next_pass(&mut self) -> Pass {
        if !self.started {
            self.started = true;
            self.reference = self.clock.next_time();
            self.manual = self.cursor.set_frame_from_time(self.reference);
            // lazer's loop starts a new host frame after the first pass whatever the first pass reached
            self.host_frame_done = true;
            return self.pass(self.manual);
        }
        if self.host_frame_done {
            self.reference = self.clock.next_time();
        }
        let mut proposed = self.reference;
        if self.manual < self.gameplay_start {
            proposed = self.gameplay_start.min(proposed);
        } else if (self.manual - proposed).abs() > SIXTY_FRAME_TIME * 1.2 {
            proposed = if proposed > self.manual { proposed.min(self.manual + SIXTY_FRAME_TIME) } else { proposed.max(self.manual - SIXTY_FRAME_TIME) };
        }
        let time = self.cursor.set_frame_from_time(proposed);
        self.manual = time;
        self.host_frame_done = time == self.reference;
        self.pass(time)
    }
}
