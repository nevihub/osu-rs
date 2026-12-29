//! Replay playback: how lazer steps game time while a replay plays, and the driver that feeds a [`Judge`].
//!
//! lazer: osu.Game/Rulesets/UI/FrameStabilityContainer.cs (`updateClock`, `applyFrameStability`, `updateReplay`),
//! osu.Game/Rulesets/Replays/FramedReplayInputHandler.cs (`SetFrameFromTime`) and
//! osu.Game.Rulesets.Osu/Replays/OsuFramedReplayInputHandler.cs (`CollectReplayInputs`).

use std::sync::Arc;

use osu_core::{PlayableBeatmap, Vec2};

use crate::health::{FailConditions, FailInfo, HealthSetup};
use crate::assist::InputSource;
use crate::judge::Judge;
use crate::result::{Judgement, ScoreState};

/// lazer: FrameStabilityContainer.applyFrameStability `sixty_frame_time`.
pub const SIXTY_FRAME_TIME: f64 = 1000.0 / 60.0;

/// lazer: `sixty_frame_time * 1.2f` — the `1.2f` is a float, so the threshold is 20.000000794… ms, not exactly 20.
pub const FRAME_STABILITY_THRESHOLD: f64 = SIXTY_FRAME_TIME * (1.2f32 as f64);

/// The step of the reference clock in the golden files (`step_ms`): the oracle's host moves the game clock by this
/// much per update frame.
pub const HOST_STEP_MS: f64 = 16.0;

/// lazer: FramedBeatmapClock sets `DriftRecoveryHalfLife = 80` on its InterpolatingFramedClock.
const DRIFT_RECOVERY_HALF_LIFE: f64 = 80.0;

/// lazer: InterpolatingFramedClock.AllowableErrorMilliseconds (two 60 fps frames, times the rate).
const ALLOWABLE_ERROR_MS: f64 = 1000.0 / 60.0 * 2.0;

/// The gameplay clock that FrameStabilityContainer uses as its reference, as the headless oracle host drives it.
///
/// The chain (all times here are the final, offset-applied ones this clock returns; the decoupled time is the
/// final time minus the platform offset):
///
/// - `MasterGameplayClockContainer` seeks its `FramedBeatmapClock` to `StartTime = min(0, gameplay start)`.
///   `FramedBeatmapClock.Seek` seeks the decoupling clock to `StartTime - TotalAppliedOffset`. At that moment the
///   track has no mod adjustments bound yet (they are bound in `StartGameplayClock.addAdjustmentsToTrack`, after
///   the seek), so the track rate is 1 and the total offset is the platform offset at rate 1: 15 ms. The decoupled
///   seek position `StartTime - 15` is negative, the track seek clamps to 0 and fails, so the decoupling clock
///   runs on its own (`pendingSourceRestartAfterNegativeSeek`) and the first reading is `StartTime`.
/// - The scheduled `StartGameplayClock` then binds the mods' adjustments (track rate becomes the mods' rate) and
///   starts the decoupling clock (its source stays stopped: the seek failed). From the next reading the platform
///   offset is rate-adjusted to `15 * rate`, so the first advance is one host step at the rate plus the offset
///   change `15 * rate - 15`. While the decoupled time is negative it advances by host step × rate per frame
///   (lazer: `DecouplingFramedClock.ProcessFrame`, realtime elapsed × Rate).
/// - In the frame where the decoupled time first reaches 0 (final time first reaches `15 * rate`) the decoupling
///   clock seeks the track to it and starts the track, but still reports its own time that frame. The track's
///   first update only sets its reference time (its seek cleared it), so on the next frame the decoupled time
///   stalls at the crossing value while the already-interpolating clock (`FramedBeatmapClock.interpolatedTrack`)
///   advances a step and damps back towards the stalled source: an error of one map step, decaying by half every
///   80 ms of real time (lazer: `InterpolatingFramedClock.ProcessFrame`). In final times that is a source starting
///   one map step behind the crossing pass and reaching it on the next pass. Beyond `AllowableErrorMilliseconds`
///   the interpolating clock snaps to the source and stops interpolating until the next elapsed frame.
///
/// The step is the host's frame time: [`HOST_STEP_MS`] (16 ms, the golden files' `step_ms`) by default, 4 ms for the
/// oracle's `player` runs ([`ReferenceClock::with_step`]).
pub struct ReferenceClock {
    /// The host step in real ms.
    step: f64,
    /// The playback rate (the mods' rate; 1.0 by default).
    rate: f64,
    /// The interpolated track time before applying the offset.
    time: f64,
    started: bool,
    /// The rate-adjusted platform offset currently applied (15 at the seek, `15 * rate` once the track
    /// adjustments are bound; see the struct doc).
    offset: f64,
    rate_adjusted_offset: f64,
    /// The unadjusted source time once the decoupled clock has handed over to the track.
    source: Option<f64>,
    /// Whether the interpolating clock is damping towards the source (it stops for one frame after snapping
    /// to it past the allowable error).
    interpolating: bool,
}

impl ReferenceClock {
    /// lazer: FramedBeatmapClock.WINDOWS_BASE_AUDIO_OFFSET. In the oracle's fresh temp config
    /// `AudioUseExperimentalWasapi` defaults to false (osu.Framework FrameworkConfigManager), so the
    /// −25 experimental part does not apply and the platform offset is this, rate-adjusted; the other
    /// offsets (user, online, per-beatmap) are 0 there.
    pub const WINDOWS_BASE_AUDIO_OFFSET: f64 = 15.0;

    /// A clock at the default [`HOST_STEP_MS`].
    pub fn new(first_object_time: f64) -> Self {
        Self::with_step(first_object_time, HOST_STEP_MS)
    }

    /// A clock whose host frames are `step` ms apart.
    pub fn with_step(first_object_time: f64, step: f64) -> Self {
        Self::with_start(first_object_time - 2000.0, step)
    }

    /// A clock that starts at `gameplay_start` (or 0 when that is later): lazer's `DrawableOsuRuleset.GameplayStartTime`,
    /// `first.StartTime - Math.Max(2000, first.TimePreempt)`.
    pub fn with_start(gameplay_start: f64, step: f64) -> Self {
        Self::with_start_rate(gameplay_start, step, 1.0)
    }

    /// A clock at playback `rate`: its map-time steps are the host `step` times the rate.
    pub fn with_start_rate(gameplay_start: f64, step: f64, rate: f64) -> Self {
        Self::with_offset(gameplay_start, step, rate, Self::WINDOWS_BASE_AUDIO_OFFSET)
    }

    fn with_offset(gameplay_start: f64, step: f64, rate: f64, offset: f64) -> Self {
        // lazer: FramedBeatmapClock.cs FramedBeatmapClock.Seek subtracts the offset
        // before seeking the decoupled track, the source of the interpolator.
        let time = gameplay_start.min(0.0) - offset;
        // lazer: DecouplingFramedClock.Seek. With no platform offset a seek to zero
        // succeeds immediately. Only a negative seek needs the later hand-over.
        let source = (time >= 0.0).then_some(time);
        Self { step, rate, time, started: false, offset, rate_adjusted_offset: offset * rate, source, interpolating: false }
    }

    /// The time of the first update frame, then of each following one.
    pub fn next_time(&mut self) -> f64 {
        // Map-time step of one host frame (see the struct doc).
        let map_step = self.step * self.rate;
        if !self.started {
            self.started = true;
        } else if let Some(source) = &mut self.source {
            // The track (now the decoupled clock's source) advances one map step; on the first frame after the
            // hand-over this only brings the source back to the crossing pass (the stall in the struct doc).
            *source += map_step;
            if self.interpolating {
                // lazer: InterpolatingFramedClock.ProcessFrame while interpolating.
                let current = self.time + map_step;
                // lazer: Interpolation.DampContinuously -> Damp(current, target, 0.5, elapsed / halfTime) -> Lerp, with the
                // realtime (unscaled) elapsed, so the damping amount uses the host step, not the map step.
                let amount = 1.0 - 0.5_f64.powf(self.step / DRIFT_RECOVERY_HALF_LIFE);
                let damped = current + (*source - current) * amount;
                if (*source - damped).abs() <= ALLOWABLE_ERROR_MS * self.rate {
                    self.time = damped.max(self.time);
                } else {
                    // Past the allowable error the interpolating clock takes the source time and stops
                    // interpolating until the next frame with source elapsed (the branch below).
                    self.time = (*source).max(self.time);
                    self.interpolating = false;
                }
            } else {
                self.time = (*source).max(self.time);
                // lazer: InterpolatingFramedClock.ProcessFrame, not interpolating: take the source time, and
                // start interpolating from the next frame if the source elapsed.
                self.interpolating = map_step != 0.0;
            }
        } else {
            self.offset = self.rate_adjusted_offset;
            self.time += map_step;
        }

        // lazer: DecouplingFramedClock.ProcessFrame: when the decoupled time reaches 0 it seeks and starts the
        // track (and reports its own time that frame). The decoupled time is the final time minus the applied
        // offset. The track value starting one map step behind the crossing pass is that stall, seen next frame.
        if self.source.is_none() && self.time >= 0.0 {
            self.source = Some(self.time - map_step);
            self.interpolating = true;
        }

        // lazer: FramedBeatmapClock.cs wraps InterpolatingFramedClock in OffsetCorrectionClock.
        // Damping offset-applied times can round an update onto the next replay frame.
        self.time + self.offset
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
    /// True when the last object has been judged. A partial recording can end earlier.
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
struct FrameCursor {
    frames: Arc<[ReplayFrame]>,
    /// lazer: currentFrameIndex.
    index: isize,
    /// lazer: CurrentTime.
    current_time: f64,
}

impl FrameCursor {
    fn new(frames: &[ReplayFrame]) -> Self {
        Self::from_shared(Arc::from(frames))
    }

    fn from_shared(frames: Arc<[ReplayFrame]>) -> Self {
        Self { frames, index: -1, current_time: f64::NEG_INFINITY }
    }

    /// A practice seek skips only earlier frames. Leave the press at the jump for
    /// SetFrameFromTime, even when the next display frame arrives after its release.
    fn seek(&mut self, time: f64) {
        self.index = self.frames.partition_point(|f| f.time < time) as isize - 1;
        self.current_time = time.max(self.frame_time(self.index));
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
        // lazer: FramedReplayInputHandler with no frames (`HasFrames` false) gives no input: an empty replay, such as
        // Auto on a map without objects, presses nothing.
        if n == 0 {
            return (Vec2::default(), false, false);
        }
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

/// A replay played live: lazer's `FrameStabilityContainer.UpdateSubTree` over a `FramedReplayInputHandler`, for a
/// game loop with its own frame times (the app's window, the fixture's 4 ms steps).
///
/// Each host frame gives the reference clock's time to [`ReplayStepper::step`], which runs one update pass for every
/// step lazer would make: the replay handler snaps to each replay frame it meets, a gap over 1.2 sixtieths of a second
/// is crossed one sixtieth at a time, and the passes repeat until the clock has caught up with the reference. Every pass
/// carries the replay's input at its time: the cursor interpolated between the two frames around it, and the buttons of
/// the frame behind it.
///
/// lazer: FrameStabilityContainer.updateClock / applyFrameStability / updateReplay,
/// FramedReplayInputHandler.SetFrameFromTime, OsuFramedReplayInputHandler.CollectReplayInputs.
pub struct ReplayStepper {
    cursor: FrameCursor,
    /// lazer: `manualClock.CurrentTime`, the time of the last pass.
    manual: f64,
    /// lazer: `firstConsumption`.
    first: bool,
    /// lazer: `DrawableRuleset.GameplayStartTime`.
    gameplay_start: f64,
}

impl ReplayStepper {
    /// `gameplay_start` is lazer's `GameplayStartTime`: the first object start minus the larger of 2000 ms and its preempt.
    pub fn new(frames: &[ReplayFrame], gameplay_start: f64) -> Self {
        Self::from_shared(Arc::from(frames), gameplay_start)
    }

    /// Live stepping over the same immutable frames as the replay analysis overlay.
    pub fn from_shared(frames: Arc<[ReplayFrame]>, gameplay_start: f64) -> Self {
        Self { cursor: FrameCursor::from_shared(frames), manual: f64::NEG_INFINITY, first: true, gameplay_start }
    }

    /// One host frame at reference time `reference`: calls `pass(frame)` for each update pass, the last one at
    /// `reference` unless the replay clock could not get there. Does not allocate.
    pub fn step(&mut self, reference: f64, mut pass: impl FnMut(&ReplayFrame)) {
        loop {
            let mut proposed = reference;

            // lazer: applyFrameStability. The first update seeks straight to the proposed time.
            if self.first {
                self.first = false;
            } else if self.manual < self.gameplay_start {
                proposed = self.gameplay_start.min(proposed);
            } else if (self.manual - proposed).abs() > FRAME_STABILITY_THRESHOLD {
                proposed = if proposed > self.manual { proposed.min(self.manual + SIXTY_FRAME_TIME) } else { proposed.max(self.manual - SIXTY_FRAME_TIME) };
            }

            let (before, at) = (self.manual, self.cursor.index);
            let time = self.cursor.set_frame_from_time(proposed);
            self.manual = time;
            let (pos, left, right) = self.cursor.input();
            pass(&ReplayFrame { time, x: pos.x, y: pos.y, left, right });

            // lazer: RequiresCatchUp while the replay clock is behind the reference clock. A pass that moved neither
            // the time nor the frame cannot get any closer (lazer's own limit is 10 ms of real time).
            if time == reference || (time == before && self.cursor.index == at) {
                break;
            }
        }
    }

    /// A seek or restart to `time`: the next step includes frames exactly at `time`.
    pub fn seek(&mut self, time: f64) {
        self.cursor.seek(time);
        self.manual = time;
        self.first = false;
    }

    /// The last pass's time (negative infinity before the first).
    pub fn time(&self) -> f64 {
        self.manual
    }
}

/// One update pass of a replay: what lazer's playfield sees as `Time.Current` and the replay input at it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ReplayPass {
    /// The pass's time.
    pub time: f64,
    /// The replay's input at `time` (its `time` is the same).
    pub input: ReplayFrame,
    /// The reference clock's time of the host frame this pass belongs to.
    pub reference: f64,
}

/// The update passes of a replay at a chosen host step, one per `next()`, in lazer's order: [`run_replay_observed`]'s loop
/// as an iterator (that function runs at [`HOST_STEP_MS`]). Endless: the caller stops when it has what it needs, for
/// example when its [`Judge`] has judged everything. Does not allocate after `new`.
///
/// lazer: FrameStabilityContainer.updateClock / applyFrameStability / updateReplay.
pub struct ReplayPasses {
    cursor: FrameCursor,
    clock: ReferenceClock,
    /// lazer: `DrawableRuleset.GameplayStartTime`.
    gameplay_start: f64,
    reference: f64,
    /// lazer: `manualClock.CurrentTime`.
    manual: f64,
    started: bool,
    /// Whether the last pass reached the reference, so the next one starts a new host frame.
    host_frame_done: bool,
}

impl ReplayPasses {
    /// `first_object_time`: `objects[0].start_time`; `first_object_preempt`: its `time_preempt` (with 2000 ms, how long before it the play starts; also the dummy frame of an empty
    /// replay, which stands on a dummy frame); `step`: the host frame time in ms.
    pub fn new(frames: &[ReplayFrame], first_object_time: f64, first_object_preempt: f64, step: f64) -> Self {
        Self::new_with_rate(frames, first_object_time, first_object_preempt, step, 1.0)
    }

    /// [`ReplayPasses::new`] at playback `rate` (the mods' rate): the reference clock steps by the host
    /// `step` times the rate and hands over by lazer's derived rule ([`ReferenceClock`]).
    pub fn new_with_rate(frames: &[ReplayFrame], first_object_time: f64, first_object_preempt: f64, step: f64, rate: f64) -> Self {
        Self::new_with_offset(frames, first_object_time, first_object_preempt, step, rate, ReferenceClock::WINDOWS_BASE_AUDIO_OFFSET)
    }

    /// Replay a capture using its host's base audio offset, before rate adjustment.
    /// The oracle uses 0 ms on macOS/Linux and the default 15 ms on Windows.
    pub fn new_with_offset(frames: &[ReplayFrame], first_object_time: f64, first_object_preempt: f64, step: f64, rate: f64, offset: f64) -> Self {
        Self::from_shared(Arc::from(frames), first_object_time, first_object_preempt, step, rate, offset)
    }

    fn from_shared(frames: Arc<[ReplayFrame]>, first_object_time: f64, first_object_preempt: f64, step: f64, rate: f64, offset: f64) -> Self {
        let frames = if frames.is_empty() {
            Arc::from([ReplayFrame { time: first_object_time - first_object_preempt, x: 0.0, y: 0.0, left: false, right: false }])
        } else {
            frames
        };
        Self {
            cursor: FrameCursor::from_shared(frames),
            clock: ReferenceClock::with_offset(first_object_time - first_object_preempt.max(2000.0), step, rate, offset),
            gameplay_start: first_object_time - first_object_preempt.max(2000.0),
            reference: 0.0,
            manual: 0.0,
            started: false,
            host_frame_done: true,
        }
    }

    fn pass(&self, time: f64) -> ReplayPass {
        let (pos, left, right) = self.cursor.input();
        ReplayPass { time, input: ReplayFrame { time, x: pos.x, y: pos.y, left, right }, reference: self.reference }
    }
}

impl Iterator for ReplayPasses {
    type Item = ReplayPass;

    fn next(&mut self) -> Option<ReplayPass> {
        if !self.started {
            // lazer: applyFrameStability, first consumption: jump straight to the reference time.
            self.started = true;
            self.reference = self.clock.next_time();
            self.manual = self.cursor.set_frame_from_time(self.reference);
            // the loop starts a new host frame after the first pass whatever the first pass reached
            self.host_frame_done = true;
            return Some(self.pass(self.manual));
        }
        if self.host_frame_done {
            self.reference = self.clock.next_time();
        }
        let mut proposed = self.reference;
        if self.manual < self.gameplay_start {
            proposed = self.gameplay_start.min(proposed);
        } else if (self.manual - proposed).abs() > FRAME_STABILITY_THRESHOLD {
            proposed = if proposed > self.manual { proposed.min(self.manual + SIXTY_FRAME_TIME) } else { proposed.max(self.manual - SIXTY_FRAME_TIME) };
        }
        let time = self.cursor.set_frame_from_time(proposed);
        self.manual = time;
        self.host_frame_done = time == self.reference;
        Some(self.pass(time))
    }
}

/// A judge for a replay. Its input comes from a replay: lazer's own replays hold the keys (Relax presses nothing), but the frames of
/// a Relax golden are those of a legacy score, which have no key presses, so Relax presses (lazer: `OsuModRelax.ApplyToPlayer`,
/// `IsLegacyScore`).
fn replay_judge(map: &Arc<PlayableBeatmap>, autopilot: Option<&[ReplayFrame]>, conditions: FailConditions, source: Option<InputSource>) -> Judge {
    let mut judge = Judge::new(Arc::clone(map));
    // (the default would wipe Target Practice's own Sudden Death rule)
    if conditions != FailConditions::default() {
        judge.set_fail_conditions(conditions);
    }
    judge.set_input_source(source.unwrap_or(if map.mods.assist.relax { InputSource::LegacyReplay } else { InputSource::Replay }));

    if let Some(frames) = autopilot {
        judge.set_autopilot_frames(frames.iter().map(|f| (f.time, Vec2::new(f.x, f.y))).collect());
    }

    judge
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
    run_replay_autopilot(map, frames, None, observer)
}

/// [`run_replay_observed`] for a map with Autopilot: `autopilot` are the frames of lazer's `OsuAutoGenerator` the mod follows (the replay's
/// own cursor is applied first, then Autopilot moves it). Without them Autopilot stops the judge with a message.
pub fn run_replay_autopilot(map: Arc<PlayableBeatmap>, frames: &[ReplayFrame], autopilot: Option<&[ReplayFrame]>, observer: &mut dyn FnMut(&ReplayFrame, &Judge)) -> ReplayOutcome {
    run_replay_conditions(map, frames, autopilot, FailConditions::default(), observer)
}

/// [`run_replay_autopilot`] with the fail conditions of Sudden Death or Perfect on (they only set `would_fail`; the play is not stopped).
pub fn run_replay_conditions(map: Arc<PlayableBeatmap>, frames: &[ReplayFrame], autopilot: Option<&[ReplayFrame]>, conditions: FailConditions, observer: &mut dyn FnMut(&ReplayFrame, &Judge)) -> ReplayOutcome {
    let judge = replay_judge(&map, autopilot, conditions, None);
    run_replay_impl(map, frames, judge, false, observer)
}

/// [`run_replay`] with the input source the recording itself carries: `InputSource::Replay` for frames that hold the
/// keys the judge pressed (a lazer replay, or one marked as such), where Relax presses nothing over them. Callers that
/// cannot tell (the golden frames, keyless traces) use [`run_replay`], whose Relax synthesis is unchanged.
pub fn run_replay_with_source(map: Arc<PlayableBeatmap>, frames: &[ReplayFrame], autopilot: Option<&[ReplayFrame]>, source: InputSource) -> ReplayOutcome {
    run_replay_for_playback(map, frames, autopilot, Some(source), true)
}

/// Replay under the player's hit-animation setting, which changes the input
/// lifetime of judged slider heads under Classic note lock.
pub fn run_replay_for_playback(map: Arc<PlayableBeatmap>, frames: &[ReplayFrame], autopilot: Option<&[ReplayFrame]>, source: Option<InputSource>, hit_animations: bool) -> ReplayOutcome {
    let mut judge = replay_judge(&map, autopilot, FailConditions::default(), source);
    judge.set_hit_animations(hit_animations);
    run_replay_impl(map, frames, judge, false, &mut |_, _| {})
}

/// Analyse only the recorded input. Normal replay playback can run beyond a partial recording
/// and judge the rest of the map as misses. A practice report must stop at the last frame or fail.
pub fn run_recording(map: Arc<PlayableBeatmap>, frames: &[ReplayFrame], conditions: FailConditions, source: Option<InputSource>) -> ReplayOutcome {
    run_recording_with_hit_animations(map, frames, conditions, source, true)
}

/// Rejudge only the recorded frames with the same Classic note lock as the player.
pub fn run_recording_with_hit_animations(
    map: Arc<PlayableBeatmap>, frames: &[ReplayFrame], conditions: FailConditions,
    source: Option<InputSource>, hit_animations: bool,
) -> ReplayOutcome {
    let mut judge = replay_judge(&map, None, conditions, source);
    judge.set_hit_animations(hit_animations);
    run_replay_impl(map, frames, judge, true, &mut |_, _| {})
}

fn run_replay_impl(map: Arc<PlayableBeatmap>, frames: &[ReplayFrame], mut judge: Judge, recorded_only: bool, observer: &mut dyn FnMut(&ReplayFrame, &Judge)) -> ReplayOutcome {
    let mut out = Vec::with_capacity(map.objects.len() * 4);
    let mut passes = Vec::new();
    let mut pass_health = Vec::new();
    let finished = drive_replay(&map, Arc::from(frames), &mut judge, recorded_only, &mut out, |f, judge, _| {
        passes.push(f.time);
        pass_health.push(judge.health());
        observer(f, judge);
    });
    outcome(&judge, out, finished, passes, pass_health)
}

/// Inputs for playback and rewind, ending at the same judgement as a full replay.
/// The replay handler already interpolated and snapped each input. Retain it directly
/// and reuse the judgement buffer after every pass.
pub fn playback_inputs(
    map: Arc<PlayableBeatmap>, frames: Arc<[ReplayFrame]>, autopilot: Option<&[ReplayFrame]>, source: Option<InputSource>,
) -> Box<[ReplayFrame]> {
    playback_inputs_with_hit_animations(map, frames, autopilot, source, true)
}

/// Like [`playback_inputs`], with the player's Classic slider head lifetime.
pub fn playback_inputs_with_hit_animations(
    map: Arc<PlayableBeatmap>, frames: Arc<[ReplayFrame]>, autopilot: Option<&[ReplayFrame]>,
    source: Option<InputSource>, hit_animations: bool,
) -> Box<[ReplayFrame]> {
    let mut judge = replay_judge(&map, autopilot, FailConditions::default(), source);
    judge.set_hit_animations(hit_animations);
    let mut inputs = Vec::new();
    drive_replay(&map, frames, &mut judge, false, &mut Vec::new(), |f, _, out| {
        inputs.push(*f);
        out.clear();
    });
    inputs.into_boxed_slice()
}

fn drive_replay(
    map: &PlayableBeatmap, frames: Arc<[ReplayFrame]>, judge: &mut Judge, recorded_only: bool,
    out: &mut Vec<Judgement>, mut on_pass: impl FnMut(&ReplayFrame, &Judge, &mut Vec<Judgement>),
) -> bool {
    let Some(first) = map.objects.first() else { return true };
    let last_end = map.objects.iter().map(|o| o.end_time).fold(f64::NEG_INFINITY, f64::max);
    let input_end = if recorded_only { frames.last().map_or(f64::NEG_INFINITY, |f| f.time) } else { f64::INFINITY };
    // Share the player's frame stepping, including catch-up passes and playback rate.
    let playback = ReplayPasses::from_shared(
        frames, first.start_time, first.time_preempt, HOST_STEP_MS, map.mods.rate, ReferenceClock::WINDOWS_BASE_AUDIO_OFFSET,
    );
    let mut finished = false;
    for pass in playback {
        if pass.time > input_end {
            break;
        }
        let f = pass.input;
        judge.update(pass.time, Vec2::new(f.x, f.y), f.left, f.right, out);
        on_pass(&f, judge, out);
        finished = judge.all_judged();
        if finished || pass.time > last_end + 60_000.0 || (recorded_only && !map.mods.no_fail && judge.would_have_failed().is_some()) {
            break;
        }
    }
    finished
}

/// Plays `frames` with a pass at exactly each of `passes` (lazer's own `Time.Current` values, as a judge file
/// records them). The replay handler's snapping is still applied; the caller can compare `outcome.passes` with the
/// input to see whether the replay clock agreed.
pub fn run_replay_at(map: Arc<PlayableBeatmap>, frames: &[ReplayFrame], passes: &[f64]) -> ReplayOutcome {
    run_replay_at_autopilot(map, frames, None, passes)
}

/// [`run_replay_at`] for a map with Autopilot (see [`run_replay_autopilot`]).
pub fn run_replay_at_autopilot(map: Arc<PlayableBeatmap>, frames: &[ReplayFrame], autopilot: Option<&[ReplayFrame]>, passes: &[f64]) -> ReplayOutcome {
    run_replay_at_conditions(map, frames, autopilot, FailConditions::default(), passes)
}

/// [`run_replay_at_autopilot`] with the fail conditions of Sudden Death or Perfect on.
pub fn run_replay_at_conditions(map: Arc<PlayableBeatmap>, frames: &[ReplayFrame], autopilot: Option<&[ReplayFrame]>, conditions: FailConditions, passes: &[f64]) -> ReplayOutcome {
    run_replay_at_observed(map, frames, autopilot, conditions, passes, |_, _| {})
}

/// Replay on the oracle's clock. Observe the position delivered by the replay handler before screen
/// scaling, the gameplay actions (including Relax), and the resulting state after every pass.
pub fn run_replay_at_observed(
    map: Arc<PlayableBeatmap>, frames: &[ReplayFrame], autopilot: Option<&[ReplayFrame]>,
    conditions: FailConditions, passes: &[f64], mut observer: impl FnMut(&ReplayFrame, &Judge),
) -> ReplayOutcome {
    let mut judge = replay_judge(&map, autopilot, conditions, None);
    let mut out: Vec<Judgement> = Vec::with_capacity(map.objects.len() * 4);
    let mut cursor = FrameCursor::new(frames);
    let mut seen = Vec::with_capacity(passes.len());
    let mut pass_health = Vec::with_capacity(passes.len());

    for &t in passes {
        let time = cursor.set_frame_from_time(t);
        let (pos, left, right) = cursor.input();
        judge.update(time, pos, left, right, &mut out);
        let [left, right] = judge.pressed_buttons();
        observer(&ReplayFrame { time, x: pos.x, y: pos.y, left, right }, &judge);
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

#[cfg(test)]
mod tests {

    #[test]
    fn an_empty_replay_presses_nothing() {
        let mut c = FrameCursor::new(&[]);
        c.seek(1000.0);
        c.set_frame_from_time(2000.0);
        let (_, left, right) = c.input();
        assert!(!left && !right);
    }

    use super::*;

    fn frame(time: f64, x: f32, y: f32, left: bool) -> ReplayFrame {
        ReplayFrame { time, x, y, left, right: false }
    }

    fn collect(s: &mut ReplayStepper, reference: f64) -> Vec<ReplayFrame> {
        let mut v = Vec::new();
        s.step(reference, |f| v.push(*f));
        v
    }

    #[test]
    fn a_host_frame_ends_on_the_reference_with_the_cursor_interpolated() {
        let frames = [frame(0.0, 0.0, 0.0, false), frame(100.0, 100.0, 0.0, true), frame(200.0, 100.0, 100.0, false)];
        let mut s = ReplayStepper::new(&frames, f64::NEG_INFINITY);
        // first consumption: the handler snaps to the first frame, then catches up one sixtieth at a time
        let first = collect(&mut s, 50.0);
        assert_eq!(first.first().map(|f| f.time), Some(0.0));
        let last = first.last().unwrap();
        assert_eq!(last.time, 50.0);
        assert!((last.x - 50.0).abs() < 1e-4 && last.y == 0.0, "{last:?}");
        assert!(!last.left, "the buttons are those of the frame behind (the one at 0)");
        // a small step is one pass, at the reference
        let next = collect(&mut s, 60.0);
        assert_eq!(next.len(), 1);
        assert!((next[0].x - 60.0).abs() < 1e-4);
    }

    #[test]
    fn a_pass_stops_on_each_replay_frame_it_crosses() {
        let frames = [frame(0.0, 0.0, 0.0, false), frame(10.0, 10.0, 0.0, true), frame(15.0, 10.0, 5.0, false)];
        let mut s = ReplayStepper::new(&frames, f64::NEG_INFINITY);
        collect(&mut s, 0.0);
        // 0 -> 18 ms in one host frame: frames at 10 and 15 are met on the way, none is skipped
        let passes = collect(&mut s, 18.0);
        let times: Vec<f64> = passes.iter().map(|f| f.time).collect();
        assert_eq!(times, vec![10.0, 15.0, 18.0]);
        assert!(passes[0].left && !passes[1].left, "{passes:?}");
        assert_eq!(passes[2].y, 5.0, "past the last frame the cursor stays there");
    }

    #[test]
    fn a_rate_aware_clock_steps_by_the_host_step_times_the_rate() {
        // The golden files' reference passes at a 16 ms host step (mods-proof HT and NC, start time 0):
        // 0.75 steps 12 ms map time after a first step of 8.25, then damps towards the source one step
        // behind from the first pass whose decoupled time reaches 0; 1.5 steps 24 ms after a first step of 31.5.
        let mut ht = ReferenceClock::with_start_rate(0.0, HOST_STEP_MS, 0.75);
        let ht_passes: Vec<f64> = (0..5).map(|_| ht.next_time()).collect();
        assert_eq!(ht_passes[..3], [0.0, 8.25, 20.25]);
        assert!((ht_passes[3] - 30.696_606_759_553_49).abs() < 1e-9, "HT passes {ht_passes:?}");

        let mut nc = ReferenceClock::with_start_rate(0.0, HOST_STEP_MS, 1.5);
        let nc_passes: Vec<f64> = (0..4).map(|_| nc.next_time()).collect();
        assert_eq!(nc_passes[..2], [0.0, 31.5]);
        assert!((nc_passes[2] - 52.393_213_519_106_98).abs() < 1e-9, "NC passes {nc_passes:?}");

        // rate 1 is unchanged, including before the hand-over
        let mut nm = ReferenceClock::with_start_rate(-1968.0, HOST_STEP_MS, 1.0);
        assert_eq!((0..4).map(|_| nm.next_time()).collect::<Vec<_>>(), [-1968.0, -1952.0, -1936.0, -1920.0]);

        // DT 2.0 on repeat_sliders (start -1968): the decoupled time reaches 0 at the pass at 31 ms
        // (final time >= 15 * rate = 30), one pass earlier than a 16 * rate hand-over would give, so the
        // next pass already damps towards the stalled source instead of stepping straight to 63.
        let mut dt2 = ReferenceClock::with_start_rate(-1968.0, HOST_STEP_MS, 2.0);
        let dt2_passes: Vec<f64> = (0..65).map(|_| dt2.next_time()).collect();
        let at_crossing = dt2_passes.iter().position(|&t| t == 31.0).expect("a pass at 31 ms");
        assert!((dt2_passes[at_crossing + 1] - 58.857_618_025_475_97).abs() < 1e-9, "DT2 passes around the hand-over: {:?}", &dt2_passes[at_crossing - 1..at_crossing + 3]);
    }

    #[test]
    fn offset_is_applied_after_drift_recovery_at_a_replay_boundary() {
        // lazer: FramedBeatmapClock.cs FramedBeatmapClock. A real replay has a frame at
        // 334 ms. The preceding update lands one ULP before it, so both passes are due.
        let mut clock = ReferenceClock::with_start(-1827.0, 16.0);
        for _ in 0..136 {
            clock.next_time();
        }
        assert_eq!(clock.next_time(), 333.999_999_999_999_94);
        assert!(clock.next_time() > 334.0);
    }

    #[test]
    fn a_zero_offset_track_starts_directly_or_recovers_from_a_negative_seek() {
        // macOS ui-tree player at step 4. linear starts at 0, repeat_sliders at -1968.
        let mut direct = ReferenceClock::with_offset(0.0, 4.0, 1.0, 0.0);
        assert_eq!((0..5).map(|_| direct.next_time()).collect::<Vec<_>>(), [0.0, 4.0, 8.0, 12.0, 16.0]);
        let mut lead_in = ReferenceClock::with_offset(-1968.0, 4.0, 1.0, 0.0);
        for _ in 0..492 { lead_in.next_time(); }
        assert_eq!(lead_in.next_time(), 0.0);
        for expected in [3.863_745_315_699_382_4, 7.732_131_966_147_230_5, 11.605_001_850_443_323] {
            assert!((lead_in.next_time() - expected).abs() < 1e-9);
        }
    }

    #[test]
    fn a_seek_between_frames_interpolates_from_the_previous_frame() {
        let frames = [frame(0.0, 0.0, 0.0, false), frame(100.0, 100.0, 0.0, true), frame(200.0, 100.0, 100.0, false)];
        let mut s = ReplayStepper::new(&frames, f64::NEG_INFINITY);
        collect(&mut s, 50.0);
        s.seek(150.0);
        let p = collect(&mut s, 160.0);
        assert_eq!(p.len(), 1);
        assert!(p[0].left);
        assert!((p[0].y - 60.0).abs() < 1e-4, "{:?}", p[0]);
    }
}
