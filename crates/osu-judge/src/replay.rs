//! Replay playback: how lazer steps game time while a replay plays, and the driver that feeds a [`Judge`].
//!
//! lazer: osu.Game/Rulesets/UI/FrameStabilityContainer.cs (`updateClock`, `applyFrameStability`, `updateReplay`),
//! osu.Game/Rulesets/Replays/FramedReplayInputHandler.cs (`SetFrameFromTime`) and
//! osu.Game.Rulesets.Osu/Replays/OsuFramedReplayInputHandler.cs (`CollectReplayInputs`).

use std::sync::Arc;

use osu_core::{PlayableBeatmap, Vec2};

use crate::health::{FailInfo, HealthSetup};
use crate::judge::Judge;
use crate::result::{Judgement, ScoreState};

/// lazer: FrameStabilityContainer.applyFrameStability `sixty_frame_time`.
pub const SIXTY_FRAME_TIME: f64 = 1000.0 / 60.0;

/// The step of the reference clock in the golden files (`step_ms`): the oracle's host moves the game clock by this
/// much per update frame.
pub const HOST_STEP_MS: f64 = 16.0;

/// lazer: FramedBeatmapClock sets `DriftRecoveryHalfLife = 80` on its InterpolatingFramedClock.
const DRIFT_RECOVERY_HALF_LIFE: f64 = 80.0;

/// The gameplay clock that FrameStabilityContainer uses as its reference, as the headless oracle host drives it.
///
/// lazer: MasterGameplayClockContainer starts at `min(0, first object - 2000)`. Until it reaches the track's start
/// (time 0) it is a DecouplingFramedClock running on the host's step. Two passes after it has reached 0 the track
/// is the source of an InterpolatingFramedClock (FramedBeatmapClock.interpolatedTrack), which then moves by the
/// host step and damps its error towards the source (osu.Framework InterpolatingFramedClock.ProcessFrame).
/// The error at the hand-over is one step, so the clock runs slow for a while and then settles on the source.
pub struct ReferenceClock {
    time: f64,
    started: bool,
    non_negative_passes: u32,
    /// The source (track) time once interpolating.
    source: Option<f64>,
}

impl ReferenceClock {
    pub fn new(first_object_time: f64) -> Self {
        Self { time: (first_object_time - 2000.0).min(0.0), started: false, non_negative_passes: 0, source: None }
    }

    /// The time of the first update frame, then of each following one.
    pub fn next_time(&mut self) -> f64 {
        if !self.started {
            self.started = true;
        } else if let Some(source) = &mut self.source {
            // lazer: InterpolatingFramedClock.ProcessFrame while interpolating.
            *source += HOST_STEP_MS;
            let current = self.time + HOST_STEP_MS;
            // lazer: Interpolation.DampContinuously -> Damp(current, target, 0.5, elapsed / halfTime) -> Lerp.
            let amount = 1.0 - 0.5_f64.powf(HOST_STEP_MS / DRIFT_RECOVERY_HALF_LIFE);
            self.time = (current + (*source - current) * amount).max(self.time);
        } else {
            self.time += HOST_STEP_MS;
        }

        if self.source.is_none() && self.time >= 0.0 {
            self.non_negative_passes += 1;

            if self.non_negative_passes == 2 {
                // The source is one step behind the clock at the hand-over.
                self.source = Some(self.time - HOST_STEP_MS);
            }
        }

        self.time
    }
}


/// One replay frame: the cursor and the two buttons from `time` on. Times are map ms.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ReplayFrame {
    pub time: f64,
    pub x: f32,
    pub y: f32,
    pub left: bool,
    pub right: bool,
}

/// What a replay produced.
#[derive(Clone, Debug)]
pub struct ReplayOutcome {
    /// Every judgement, in the order lazer raises them.
    pub judgements: Vec<Judgement>,
    pub score: ScoreState,
    /// False when time ran far past the last object and some objects were still unjudged (a bug, never expected).
    pub finished: bool,
    /// The time of every update pass, in order (what lazer's playfield saw as `Time.Current`).
    pub passes: Vec<f64>,
    /// The health after each pass (parallel to `passes`): drain of the pass, then its judgements.
    pub pass_health: Vec<f64>,
    /// The health at the end.
    pub health: f64,
    /// The first moment the health reached lazer's fail condition (see [`Judge::would_have_failed`]).
    pub would_fail: Option<FailInfo>,
    /// The judge's health setup (drain rate and the rest).
    pub health_setup: HealthSetup,
}

/// lazer: FramedReplayInputHandler, with every frame already received.
struct FrameCursor<'a> {
    frames: &'a [ReplayFrame],
    /// lazer: currentFrameIndex.
    index: isize,
    /// lazer: CurrentTime.
    current_time: f64,
}

impl<'a> FrameCursor<'a> {
    fn new(frames: &'a [ReplayFrame]) -> Self {
        Self { frames, index: -1, current_time: f64::NEG_INFINITY }
    }

    fn frame_time(&self, index: isize) -> f64 {
        if index < 0 {
            f64::NEG_INFINITY
        } else if index as usize >= self.frames.len() {
            f64::INFINITY
        } else {
            self.frames[index as usize].time
        }
    }

    /// lazer: FramedReplayInputHandler.SetFrameFromTime. Returns the time to use: the replay clock always stops
    /// exactly on a frame time when the proposed time reaches the next frame.
    fn set_frame_from_time(&mut self, mut time: f64) -> f64 {
        let mut frame_start = self.frame_time(self.index);
        let mut frame_end = self.frame_time(self.index + 1);

        // If the proposed time is after the current frame end time, we progress forwards to precisely the new
        // frame's time (regardless of incoming time).
        if frame_end <= time {
            time = frame_end;
            self.index += 1;
        }
        // If the proposed time is before the current frame start time, and we are at the frame boundary, we
        // progress backwards.
        else if time < frame_start && self.current_time == frame_start {
            self.index -= 1;
        }

        frame_start = self.frame_time(self.index);
        frame_end = self.frame_time(self.index + 1);

        self.current_time = time.clamp(frame_start, frame_end);
        self.current_time
    }

    /// lazer: OsuFramedReplayInputHandler.CollectReplayInputs: the cursor is interpolated between the frames
    /// around the current time; the buttons are those of the current frame (none before the first frame).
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

/// lazer: Interpolation.ValueAt for Vector2 with no easing.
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

/// Plays `frames` through a fresh [`Judge`], generating the update passes the way lazer's replay playback does.
///
/// lazer's game loop runs the playfield once per host frame, and `FrameStabilityContainer.UpdateSubTree` repeats
/// that pass while the replay clock is behind the reference clock ([`ReferenceClock`]). So time visits the reference
/// clock's value of every host frame and every replay frame time in between (the replay handler snaps to the next
/// frame as soon as the proposed time reaches it, one frame per pass). The passes stop at the one that judges the
/// last object.
pub fn run_replay(map: Arc<PlayableBeatmap>, frames: &[ReplayFrame]) -> ReplayOutcome {
    run_replay_observed(map, frames, &mut |_, _| {})
}

/// [`run_replay`] that calls `observer(input, judge)` after every pass, for debugging and drawing.
pub fn run_replay_observed(map: Arc<PlayableBeatmap>, frames: &[ReplayFrame], observer: &mut dyn FnMut(&ReplayFrame, &Judge)) -> ReplayOutcome {
    let mut judge = Judge::new(Arc::clone(&map));
    let mut out: Vec<Judgement> = Vec::with_capacity(map.objects.len() * 4);
    let mut passes: Vec<f64> = Vec::new();
    let mut pass_health: Vec<f64> = Vec::new();

    let last_end = map.objects.iter().map(|o| o.end_time).fold(f64::NEG_INFINITY, f64::max);

    if map.objects.is_empty() {
        return outcome(&judge, out, true, passes, pass_health);
    }

    let dummy;
    let frames: &[ReplayFrame] = if frames.is_empty() {
        dummy = [ReplayFrame { time: map.objects[0].start_time - map.objects[0].time_preempt, x: 0.0, y: 0.0, left: false, right: false }];
        &dummy
    } else {
        frames
    };

    let mut cursor = FrameCursor::new(frames);
    let mut clock = ReferenceClock::new(map.objects[0].start_time);
    // lazer: DrawableRuleset.GameplayStartTime.
    let gameplay_start = map.objects[0].start_time - 2000.0;

    let mut pass = |time: f64, cursor: &FrameCursor, judge: &mut Judge, out: &mut Vec<Judgement>, passes: &mut Vec<f64>, pass_health: &mut Vec<f64>| {
        let (pos, left, right) = cursor.input();
        judge.update(time, pos, left, right, out);
        passes.push(time);
        pass_health.push(judge.health());
        observer(&ReplayFrame { time, x: pos.x, y: pos.y, left, right }, judge);
    };

    // lazer: applyFrameStability, first consumption: jump straight to the reference time.
    let mut reference = clock.next_time();
    let mut manual = cursor.set_frame_from_time(reference);
    pass(manual, &cursor, &mut judge, &mut out, &mut passes, &mut pass_health);

    let mut finished = judge.all_judged();

    'host: while !finished {
        reference = clock.next_time();

        // One host frame: lazer: FrameStabilityContainer.UpdateSubTree, looping while the replay clock is behind.
        loop {
            let mut proposed = reference;

            // lazer: applyFrameStability.
            if manual < gameplay_start {
                // (lazer also sets the manual clock to this time; it is overwritten below before anything reads it)
                proposed = gameplay_start.min(proposed);
            } else if (manual - proposed).abs() > SIXTY_FRAME_TIME * 1.2 {
                proposed = if proposed > manual { proposed.min(manual + SIXTY_FRAME_TIME) } else { proposed.max(manual - SIXTY_FRAME_TIME) };
            }

            let time = cursor.set_frame_from_time(proposed);
            manual = time;
            pass(time, &cursor, &mut judge, &mut out, &mut passes, &mut pass_health);

            if judge.all_judged() {
                finished = true;
                break 'host;
            }

            if time > last_end + 60_000.0 {
                break 'host;
            }

            // lazer: RequiresCatchUp while the replay clock is behind the reference clock.
            if time == reference {
                break;
            }
        }
    }

    outcome(&judge, out, finished, passes, pass_health)
}

/// Plays `frames` with a pass at exactly each of `passes` (lazer's own `Time.Current` values, as a judge file
/// records them). The replay handler's snapping is still applied; the caller can compare `outcome.passes` with the
/// input to see whether the replay clock agreed.
pub fn run_replay_at(map: Arc<PlayableBeatmap>, frames: &[ReplayFrame], passes: &[f64]) -> ReplayOutcome {
    let mut judge = Judge::new(Arc::clone(&map));
    let mut out: Vec<Judgement> = Vec::with_capacity(map.objects.len() * 4);
    let mut cursor = FrameCursor::new(frames);
    let mut seen = Vec::with_capacity(passes.len());
    let mut pass_health = Vec::with_capacity(passes.len());

    for &t in passes {
        let time = cursor.set_frame_from_time(t);
        let (pos, left, right) = cursor.input();
        judge.update(time, pos, left, right, &mut out);
        seen.push(time);
        pass_health.push(judge.health());
    }

    let finished = judge.all_judged();
    outcome(&judge, out, finished, seen, pass_health)
}

fn outcome(judge: &Judge, judgements: Vec<Judgement>, finished: bool, passes: Vec<f64>, pass_health: Vec<f64>) -> ReplayOutcome {
    ReplayOutcome {
        judgements,
        score: judge.score().clone(),
        finished,
        passes,
        pass_health,
        health: judge.health(),
        would_fail: judge.would_have_failed(),
        health_setup: judge.health_setup().clone(),
    }
}

/// The input the judge sees at each of `passes`: the replay handler's snapped time, the interpolated cursor and the
/// buttons, exactly as [`run_replay_at`] feeds them to [`Judge::update`]. For callers that run their own judge
/// wrapper over a replay.
pub fn replay_inputs_at(frames: &[ReplayFrame], passes: &[f64]) -> Vec<ReplayFrame> {
    let mut cursor = FrameCursor::new(frames);
    let mut inputs = Vec::with_capacity(passes.len());

    for &t in passes {
        let time = cursor.set_frame_from_time(t);
        let (pos, left, right) = cursor.input();
        inputs.push(ReplayFrame { time, x: pos.x, y: pos.y, left, right });
    }

    inputs
}
