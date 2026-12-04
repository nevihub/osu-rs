//! Replay playback: how lazer steps game time while a replay plays, and the driver that feeds a [`Judge`].
//!
//! lazer: osu.Game/Rulesets/UI/FrameStabilityContainer.cs (`updateClock`, `applyFrameStability`, `updateReplay`),
//! osu.Game/Rulesets/Replays/FramedReplayInputHandler.cs (`SetFrameFromTime`) and
//! osu.Game.Rulesets.Osu/Replays/OsuFramedReplayInputHandler.cs (`CollectReplayInputs`).

use std::sync::Arc;

use osu_core::{PlayableBeatmap, Vec2};

use crate::judge::Judge;
use crate::result::{Judgement, ScoreState};

/// lazer: FrameStabilityContainer.applyFrameStability `sixty_frame_time`.
pub const SIXTY_FRAME_TIME: f64 = 1000.0 / 60.0;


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

/// Plays `frames` through a fresh [`Judge`], stepping time as lazer's replay playback does.
///
/// lazer's game loop runs the playfield once per host frame, and `FrameStabilityContainer.UpdateSubTree` repeats
/// that pass while the replay clock is behind the reference clock. So time visits the reference clock's value of
/// every host frame (every [`SIXTY_FRAME_TIME`] from the time of the first replay frame plus `reference_phase`) and every replay
/// frame time between two of them (the replay handler snaps to the next frame as soon as the proposed time reaches
/// it, one frame per pass).
///
/// What lazer cannot give is the reference clock's phase: its headless host reads wall time somewhere, so the
/// times of the passes between replay frames differ from one run to the next. Judgements raised by time passing
/// (a slider tail judged ahead of its end, a missed circle, spinner rotation counted per pass) depend on them.
pub fn run_replay(map: Arc<PlayableBeatmap>, frames: &[ReplayFrame]) -> ReplayOutcome {
    run_replay_observed(map, frames, &mut |_, _| {})
}

/// [`run_replay`] that calls `observer(input, judge)` after every pass, for debugging and drawing.
pub fn run_replay_observed(map: Arc<PlayableBeatmap>, frames: &[ReplayFrame], observer: &mut dyn FnMut(&ReplayFrame, &Judge)) -> ReplayOutcome {
    run_replay_phased(map, frames, 0.0, observer)
}

/// Plays `frames` with a pass at exactly each of `passes` (lazer's own `Time.Current` values, when a judge file
/// records them), so no pass time has to be guessed.
pub fn run_replay_at(map: Arc<PlayableBeatmap>, frames: &[ReplayFrame], passes: &[f64]) -> ReplayOutcome {
    let mut judge = Judge::new(Arc::clone(&map));
    let mut out: Vec<Judgement> = Vec::with_capacity(map.objects.len() * 4);
    let mut cursor = FrameCursor::new(frames);

    for &t in passes {
        let time = cursor.set_frame_from_time(t);
        let (pos, left, right) = cursor.input();
        judge.update(time, pos, left, right, &mut out);
    }

    let finished = judge.all_judged();
    ReplayOutcome { judgements: out, score: judge.score().clone(), finished }
}

/// [`run_replay_observed`] with the reference clock shifted by `reference_phase` ms (0 <= phase < 1000/60).
pub fn run_replay_phased(
    map: Arc<PlayableBeatmap>,
    frames: &[ReplayFrame],
    reference_phase: f64,
    observer: &mut dyn FnMut(&ReplayFrame, &Judge),
) -> ReplayOutcome {
    let mut judge = Judge::new(Arc::clone(&map));
    let mut out: Vec<Judgement> = Vec::with_capacity(map.objects.len() * 4);

    let last_end = map.objects.iter().map(|o| o.end_time).fold(f64::NEG_INFINITY, f64::max);

    if map.objects.is_empty() {
        return ReplayOutcome { judgements: out, score: judge.score().clone(), finished: true };
    }

    let dummy;
    let frames: &[ReplayFrame] = if frames.is_empty() {
        dummy = [ReplayFrame { time: map.objects[0].start_time - map.objects[0].time_preempt, x: 0.0, y: 0.0, left: false, right: false }];
        &dummy
    } else {
        frames
    };

    let mut cursor = FrameCursor::new(frames);

    // lazer: the first consumption jumps straight to the reference time. Nothing can happen before the first frame
    // or before the first object appears, so start at the earlier of the two.
    let first_alive = map.objects.iter().map(|o| o.start_time - o.time_preempt).fold(f64::INFINITY, f64::min);
    let first = frames[0].time.min(first_alive);

    let mut pass = |time: f64, cursor: &FrameCursor, judge: &mut Judge, out: &mut Vec<Judgement>| {
        let (pos, left, right) = cursor.input();
        judge.update(time, pos, left, right, out);
        observer(&ReplayFrame { time, x: pos.x, y: pos.y, left, right }, judge);
    };

    // The first pass.
    let time = cursor.set_frame_from_time(first);
    pass(time, &cursor, &mut judge, &mut out);

    let mut manual = time;
    // The reference clock steps by one sixty-frame time per host frame. Its phase is not known (see above); by default
    // it is the phase of the first replay frame, so that a replay recorded at 60 Hz gets a pass on every frame.
    let anchor = frames[0].time + reference_phase;
    let mut reference = anchor + ((time - anchor) / SIXTY_FRAME_TIME).ceil().max(0.0) * SIXTY_FRAME_TIME;
    if reference <= time {
        reference += SIXTY_FRAME_TIME;
    }
    let mut finished = false;

    'host: loop {
        // One host frame: lazer: FrameStabilityContainer.UpdateSubTree.
        loop {
            // lazer: applyFrameStability: move at most one sixty-frame time per pass.
            let mut proposed = reference;
            if (manual - proposed).abs() > SIXTY_FRAME_TIME * 1.2 {
                proposed = if proposed > manual { proposed.min(manual + SIXTY_FRAME_TIME) } else { proposed.max(manual - SIXTY_FRAME_TIME) };
            }

            let time = cursor.set_frame_from_time(proposed);
            pass(time, &cursor, &mut judge, &mut out);
            manual = time;

            if judge.all_judged() {
                finished = true;
                break 'host;
            }

            if time > last_end + 60_000.0 {
                break 'host;
            }

            // lazer: RequiresCatchUp while the replay clock is behind the reference clock.
            if (time - reference).abs() <= 0.0 {
                break;
            }
        }

        reference += SIXTY_FRAME_TIME;
    }

    ReplayOutcome { judgements: out, score: judge.score().clone(), finished }
}
