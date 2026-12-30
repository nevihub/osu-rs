//! Play mode: the player's input goes to `osu_judge::Judge` and everything on screen follows its results.
//!
//! Every input event is fed to the judge as one update at the time the event arrived; the frame is one more
//! update. The judge decides everything; this type only records what it said, in the shapes the painter and
//! the HUD ask for (`Judging`), and keeps the few things the judge does not keep (when a result came, the hit
//! error list, how the follow circle moved).

use crate::anim::{self, FollowEvent};
use crate::input::{
    Follow, HitErrorMark, HitSample, HudStats, InputFrame, Judging, NestedMark, ObjectResult, SectionStats, SpinnerBonus, SpinnerLook, Summary,
};
use crate::skin::Judgement as Mark;
use osu_lazer::playfield::{SpinnerRestore, SpinnerStep, TrackingRestore};
use osu_lazer::spm::SpmCalculator;
use crate::sounds::{Director, SoundPlan, TimedSound};
use osu_core::{HitObjectKind, NestedKind as CoreNested, PlayableBeatmap, Vec2};
use osu_judge::{FailInfo, HitResult, Judge, Judgement, NestedKind, SpinnerView};
use osu_practice::section_acc::SectionAcc;
use std::sync::Arc;

/// Base of lazer's frame-rate independent smoothing of the spinner disc (`Interpolation.Damp`), per ms.
const SPINNER_DAMP: f64 = 0.985;

/// A spinner's display state between frames.
#[derive(Clone, Default)]
struct SpinnerState {
    /// Smoothed 0..1 "is being spun" of this spinner.
    tracking: f32,
    spm: SpmCalculator,
    /// The `completedFullSpins` last seen.
    completed_spins: i32,
    /// The latest change of it that showed a bonus.
    bonus: Option<SpinnerBonus>,
    /// lazer: `SpinnerRotationTracker.Rotation` (degrees) as the last pass left it: the disc, damped towards the rotation.
    disc: f32,
    /// lazer: `DrawableSpinner.Progress` as the last pass left it.
    progress: f32,
    /// What the body draws: `disc` and `progress` as the pass before the last one left them. The legacy body
    /// (`LegacySpinner.Update`) runs before `RotationTracker.Update` in a pass, so it reads the values of the pass before.
    shown_disc: f32,
    shown_progress: f32,
    /// DrawableSpinner timestamps seen on the pass itself, before the legacy body sees them.
    started: Option<f64>,
    reached: Option<f64>,
    /// The pass at which the body first saw the spinner complete (`Result.TimeCompleted` was set a pass before).
    completed_at: Option<f64>,
    /// The latest hit spinner tick and the alpha of the `spin` picture then (see [`SpinnerLook::spin_fade`]).
    spin_fade: Option<(f64, f32)>,
    /// The latest bonus tick that was hit (`LegacyNewStyleSpinner` flashes the glow).
    flash: Option<f64>,
}

impl SpinnerState {
    fn reset(&mut self) {
        self.tracking = 0.0;
        self.spm.reset();
        self.completed_spins = 0;
        self.bonus = None;
        self.disc = 0.0;
        self.progress = 0.0;
        self.shown_disc = 0.0;
        self.shown_progress = 0.0;
        self.started = None;
        self.reached = None;
        self.completed_at = None;
        self.spin_fade = None;
        self.flash = None;
    }

    fn advance(&mut self, time: f64, elapsed: f64, start_time: f64, end_time: f64, v: SpinnerView) {
        // lazer: LegacySpinner.Update and ArgonSpinnerTicks.Update read the rotation
        // and progress before this pass advances the tracker.
        self.shown_disc = self.disc;
        self.shown_progress = self.progress;
        if self.completed_at.is_none() && self.reached.is_some() {
            self.completed_at = Some(time);
        }
        // lazer: SpinnerRotationTracker.cs SpinnerRotationTracker.Update
        let amount = 1.0 - 0.99f64.powf(elapsed);
        self.disc = (f64::from(self.disc) + (f64::from(v.rotation) - f64::from(self.disc)) * amount) as f32;
        self.progress = v.progress;
        // lazer: DrawableSpinner.cs DrawableSpinner.UpdateAfterChildren and CheckForResult
        if v.spinning {
            self.started.get_or_insert(time);
        }
        // A short spinner can have full progress even during preempt.
        if time >= start_time && v.progress >= 1.0 {
            self.reached.get_or_insert(time);
        }

        // lazer: DrawableSpinner.cs DrawableSpinner.UpdateAfterChildren samples from
        // LifetimeStart, then freezes the rate while the completed spinner fades.
        if time <= end_time {
            self.spm.set_rotation(time, v.total_rotation);
        }
        if v.completed_spins != self.completed_spins {
            self.completed_spins = v.completed_spins;
            if v.bonus_score > 0 {
                self.bonus = Some(SpinnerBonus { time_ms: time, score: v.bonus_score, max: v.bonus_score == v.max_bonus_score });
            }
        }
    }
}

/// Follow circles are driven by the passes of the gameplay clock. A single
/// host frame can contain a release, a new press and several slider ticks.
struct FollowCircles {
    events: Vec<Vec<FollowEvent>>,
    /// DrawableSlider.Tracking, as seen by the follow circle.
    tracked: Vec<bool>,
    /// SliderInputManager.Tracking after the previous pass.
    seen_tracking: Vec<bool>,
    sliders: crate::object_window::ObjectWindow,
    /// The first slider whose follow circle can still change. Judged sliders
    /// still receive nested results but the tracking binding ignores them.
    first: usize,
    longest_slider: f64,
    longest_preempt: f64,
}

impl FollowCircles {
    // lazer: FollowCircle.cs FollowCircle.updateStateTransforms
    fn note(&mut self, map: &PlayableBeatmap, j: &Judgement) {
        let Some(NestedKind::Tick | NestedKind::Repeat | NestedKind::Tail) = j.nested else { return };
        let obj = &map.objects[j.index];
        let HitObjectKind::Slider(s) = &obj.kind else { return };
        let Some(n) = j.nested_index.and_then(|k| s.nested.get(k)) else { return };
        let at = n.start_time + j.time_offset;
        let events = &mut self.events[j.index];
        if !j.result.is_hit() {
            events.push(FollowEvent::Break(at));
        } else if matches!(n.kind, CoreNested::Tick | CoreNested::Repeat) {
            events.push(FollowEvent::Tick(at));
        }
        if n.kind == CoreNested::Tail {
            // The follow circle ends with the slider, not with the early tail result.
            events.push(if j.result.is_hit() { FollowEvent::End(obj.end_time) } else { FollowEvent::EndMissed(obj.end_time) });
        }
    }

    fn advance(
        &mut self, map: &PlayableBeatmap, judge: &Judge, time: f64, raised: &[Judgement],
        mut touch: impl FnMut(usize), mut field: Option<&mut Vec<TrackingRestore>>,
    ) {
        for j in raised {
            self.note(map, j);
        }
        let sliders = self.sliders.range(map, time - self.longest_slider - 100.0, time + self.longest_preempt);
        for n in self.first.max(sliders.start)..sliders.end {
            let i = self.sliders.ids()[n] as usize;
            let obj = &map.objects[i];
            if obj.start_time - obj.time_preempt > time {
                continue;
            }
            let manager = judge.slider_tracking(i).unwrap_or(false);
            if manager == self.seen_tracking[i] && manager == self.tracked[i] {
                continue;
            }
            touch(i);
            // lazer: DrawableSlider.cs DrawableSlider.Update runs before the child manager,
            // except that PostProcessHeadJudgement already applied a head hit during input.
            let previous = std::mem::replace(&mut self.seen_tracking[i], manager);
            let head_hit = raised.iter().any(|j| j.index == i && j.nested == Some(NestedKind::Head) && j.result.is_hit());
            let now = if head_hit { manager } else { previous };
            if now == self.tracked[i] {
                continue;
            }
            // lazer: FollowCircle.cs FollowCircle.load ignores changes once judged.
            // The copy happens before the slider gets its result in the same pass.
            if judge.object_result(i).is_some() && !raised.iter().any(|j| j.index == i && j.nested.is_none()) {
                continue;
            }
            self.tracked[i] = now;
            let at = time.max(obj.start_time);
            self.events[i].push(if now { FollowEvent::Press(at) } else { FollowEvent::Release(at) });
            if let Some(changes) = &mut field {
                changes.push(TrackingRestore { index: i, tracking: now, time });
            }
        }
        if !raised.is_empty() {
            // Overlapping sliders can finish out of order. Only retire a contiguous
            // prefix, after delivering the pass that judged each slider.
            while self.first < sliders.end {
                let i = self.sliders.ids()[self.first] as usize;
                if judge.object_result(i).is_none() && !judge.is_skipped(i) {
                    break;
                }
                self.first += 1;
            }
        }
    }
}

pub struct PlayMode {
    blinds: Option<osu_lazer::playfield::blinds::Blinds>,
    map: Arc<PlayableBeatmap>,
    judge: Judge,
    /// Scratch for what the judge raises (kept to avoid allocating every frame).
    raised: Vec<Judgement>,
    /// Result of each circle, slider head and spinner.
    heads: Vec<Option<ObjectResult>>,
    /// The result of each slider itself (the Classic mod shows it on the tail).
    slider_results: Vec<Option<ObjectResult>>,
    /// Map time of the latest note-lock shake of each object (a circle, or a slider through its head).
    shakes: Vec<Option<f64>>,
    /// Results of the ticks, repeats and tail of each slider (empty for other objects).
    parts: Vec<Vec<Option<NestedMark>>>,
    follow: FollowCircles,
    /// Only spinners need rotation history. Parallel to `spinners`, not the entire beatmap.
    spinner_state: Vec<SpinnerState>,
    /// Objects whose per-object state above may be non-default since the last `clear`, each at most once
    /// (kept in sync with `touch_flags`): `clear` resets only these, so a short practice loop does not pay
    /// for the whole map. Every writer of the per-object state marks its object first (see `mark_touched`).
    touched: Vec<u32>,
    touch_flags: Vec<bool>,
    /// Spinner indices, ascending by start time.
    spinners: Vec<u32>,
    longest_spinner: f64,
    marks: Vec<HitErrorMark>,
    /// Decides the sounds (`None`: no sounds are made).
    director: Option<Director>,
    sound_out: Vec<TimedSound>,
    muted_beat_time: Option<f64>,
    /// The times of the presses Alternate or Single Tap blocked since `take_blocked` (each flashes the cursor red).
    blocked_out: Vec<f64>,
    paused: bool,
    last_time: f64,
    end_time: f64,
    last_ending_object: Option<usize>,
    /// Shared by the break tracker and the results delay, including between passes of a replay.
    completed: bool,
    /// The earliest object start time, computed once: the results' span reads it on every snapshot.
    first_start: f64,
    // Timing error statistics over the hits that have one (circles and slider heads that were hit).
    err_count: u32,
    err_sum: f64,
    /// The hits with a timing error, in order, for the results graph.
    err_series: Vec<HitSample>,
    ur_mean: f64,
    ur_sum_squares: f64,
    /// The health display's events: the latest hit (time, health after it) and the latest loss of health.
    last_hit: (f64, f64),
    last_miss: f64,
    /// The practice section and what happened inside it.
    section: Option<(f64, f64)>,
    sec: SectionAcc,
    /// Slider ends that were missed (the tail's own result is `IgnoreMiss`; other results also use that name).
    tail_misses: u32,
    /// Judgements raised since lazer's HUD last took them (only kept while `hud_feed` is on).
    hud_pending: Vec<osu_lazer::hud::HudJudgement>,
    hud_feed: bool,
    /// End time used by the last new or reverted judgement in PerformancePointsCounter.
    last_pp_end_time: Option<f64>,
    /// Judgements raised since lazer's playfield last took them (only kept while `field_feed` is on).
    field_pending: Vec<Judgement>,
    /// Nested judgements of objects still live at the target of a rebuilt replay: a fresh playfield applies
    /// these to restore those drawables' state without showing them as new judgements.
    field_restore: Vec<Judgement>,
    /// Original transition times for a rebuilt replay or multiple passes between draws.
    field_restore_tracking: Vec<TrackingRestore>,
    field_spinner_steps: Vec<SpinnerStep>,
    /// First entry for the final judge pass. Replay passes can share a timestamp.
    spinner_final_pass: usize,
    field_feed: bool,
    /// Every judgement of the play so far, in order: the results' `HitEvents` come from them (reset by `clear`).
    played: Vec<Judgement>,
    /// The player's input as replay frames (a frame each time the cursor or a button changed): what a saved score's `.osr` holds.
    /// Off while a replay drives the judge.
    recorded: Vec<osu_judge::ReplayFrame>,
    recording: bool,
    /// The clock rate the recorder paces itself by.
    rec_rate: f64,
    /// `(map time, health)` samples of this attempt, oldest first: what the results' life graph reads (see [`PlayMode::stats`]).
    /// Filled at every judgement pass and at least every `LIFE_STEP_MS`; reset by `clear`.
    life: Vec<(f64, f32)>,
    /// See [`Judging::hud_epoch`].
    epoch: u64,
}

/// The longest map time between two samples of the health history.
const LIFE_STEP_MS: f64 = 250.0;

static NEXT_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn next_epoch() -> u64 {
    NEXT_EPOCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Records object `i` in `touched` (once, via `flags`) for the next `clear`: the caller is about to write
/// per-object state of `i`, and `clear` resets exactly the recorded objects. Taking the two fields rather
/// than `&mut PlayMode` lets callers mark while another field (the map, the judge) is borrowed.
/// Invariant: an object whose per-object state is non-default is always recorded, so untouched objects
/// still hold the defaults `PlayMode::new` gave them and `clear` need not visit them.
fn mark_touched(touched: &mut Vec<u32>, flags: &mut [bool], i: usize) {
    if let Some(f) = flags.get_mut(i)
        && !*f
    {
        *f = true;
        touched.push(i as u32);
    }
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

/// A judge for `map`. With Autopilot on it follows the cursor frames of lazer's own auto player (`OsuAutoGenerator`), which the app's
/// generator ports.
fn new_judge(map: &Arc<PlayableBeatmap>) -> Judge {
    let mut judge = Judge::new(Arc::clone(map));
    if map.mods.assist.autopilot {
        judge.set_autopilot_frames(crate::autoplay::perfect_frames(map).iter().map(|f| (f.time, Vec2::new(f.x, f.y))).collect());
    }
    judge
}

// lazer: ReplayRecorder.RecordFrame and OsuReplayFrame.IsEquivalentTo: a button change always records a frame,
// anything else only when 1000 / 60 ms (times the clock rate) passed since the last one; a frame equal to the last
// one replaces it. shortcut: the position of a recorded frame is the cursor of this pass (lazer's is the mouse
// position at the update), which is the same sample.
fn record_input(frames: &mut Vec<osu_judge::ReplayFrame>, rate: f64, time: f64, cursor: Vec2, [left, right]: [bool; 2]) {
    if !time.is_finite() {
        return;
    }
    let last = frames.last().copied();
    let important = last.is_none_or(|l| l.left != left || l.right != right);
    let due = last.is_none_or(|l| time - l.time >= 1000.0 / 60.0 * rate);
    if last.is_none_or(|l| time >= l.time) && (important || due) {
        let frame = osu_judge::ReplayFrame { time, x: cursor.x, y: cursor.y, left, right };
        match frames.last_mut() {
            Some(l) if l.time == time && l.left == left && l.right == right && l.x == cursor.x && l.y == cursor.y => *l = frame,
            _ => frames.push(frame),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Pass {
    Input,
    Update,
    CatchUp,
}

impl PlayMode {
    /// The input comes from a replay (the watch mode's auto player, a replay file): its keys are used, so Relax presses nothing.
    pub fn set_replaying(&mut self, replaying: bool) {
        self.set_replay_source(if replaying { osu_judge::InputSource::Replay } else { osu_judge::InputSource::User });
    }

    /// A replay drives the judge from the source the recording itself carries (`crate::replay_source::source_of`):
    /// a marked recording's frames hold the keys the judge pressed, so they are used as recorded and Relax presses
    /// nothing over them. Recording stops (a replay is not re-recorded).
    pub fn set_replay_source(&mut self, source: osu_judge::InputSource) {
        self.recording = source == osu_judge::InputSource::User;
        self.judge.set_input_source(source);
    }

    pub fn new(map: Arc<PlayableBeatmap>) -> Self {
        let n = map.objects.len();
        let mut parts = Vec::with_capacity(n);
        let mut follow = Vec::with_capacity(n);
        let mut sliders = Vec::new();
        let mut spinners = Vec::new();
        let (mut longest_slider, mut longest_spinner, mut longest_preempt) = (0.0f64, 0.0f64, 0.0f64);
        for (i, o) in map.objects.iter().enumerate() {
            match &o.kind {
                HitObjectKind::Slider(s) => {
                    parts.push(vec![None; s.nested.len()]);
                    follow.push(Vec::with_capacity(s.nested.len() + 4));
                    sliders.push(i as u32);
                    longest_slider = longest_slider.max(o.end_time - o.start_time);
                    longest_preempt = longest_preempt.max(o.time_preempt);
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
        let last_ending_object = (0..map.objects.len()).max_by(|&a, &b| map.objects[a].end_time.total_cmp(&map.objects[b].end_time));
        let end_time = last_ending_object.map_or(0.0, |i| map.objects[i].end_time.max(0.0));
        let first_start = map.objects.iter().map(|o| o.start_time).fold(f64::INFINITY, f64::min);
        // one judgement per object plus one per nested part of each slider
        let judgements = n + parts.iter().map(Vec::len).sum::<usize>();
        Self {
            judge: new_judge(&map),
            blinds: osu_lazer::playfield::blinds::Blinds::for_map(&map),
            follow: FollowCircles {
                events: follow,
                tracked: vec![false; n],
                seen_tracking: vec![false; n],
                sliders: crate::object_window::ObjectWindow::new(&map, sliders),
                first: 0,
                longest_slider,
                longest_preempt,
            },
            map,
            raised: Vec::with_capacity(64),
            heads: vec![None; n],
            slider_results: vec![None; n],
            shakes: vec![None; n],
            parts,
            spinner_state: if spinners.is_empty() { Vec::new() } else { vec![SpinnerState::default(); spinners.len()] },
            touched: Vec::with_capacity(n),
            touch_flags: vec![false; n],
            field_spinner_steps: Vec::with_capacity(if spinners.is_empty() { 0 } else { 16 }),
            spinner_final_pass: 0,
            spinners,
            longest_spinner,
            marks: Vec::with_capacity(n),
            director: None,
            sound_out: Vec::with_capacity(64),
            muted_beat_time: None,
            blocked_out: Vec::with_capacity(8),
            paused: false,
            last_time: f64::NEG_INFINITY,
            end_time,
            last_ending_object,
            completed: false,
            first_start,
            err_count: 0,
            err_sum: 0.0,
            err_series: Vec::with_capacity(n),
            ur_mean: 0.0,
            ur_sum_squares: 0.0,
            last_hit: (f64::NEG_INFINITY, 1.0),
            last_miss: f64::NEG_INFINITY,
            section: None,
            sec: SectionAcc::default(),
            tail_misses: 0,
            hud_pending: Vec::with_capacity(64),
            hud_feed: false,
            last_pp_end_time: None,
            field_pending: Vec::with_capacity(64),
            field_restore: Vec::with_capacity(64),
            field_restore_tracking: Vec::with_capacity(16),
            played: Vec::with_capacity(judgements),
            // lazer records 60 frames a second plus one per button change (two per object at most).
            recorded: Vec::with_capacity((end_time.max(0.0) / (1000.0 / 60.0)) as usize + 2 * n + 64),
            life: Vec::with_capacity((end_time.max(0.0) / LIFE_STEP_MS) as usize + judgements + 64),
            recording: true,
            rec_rate: 1.0,
            field_feed: false,
            epoch: next_epoch(),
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
        // Only objects touched since the last clear can hold non-default per-object state (see
        // `mark_touched`), so a short practice loop resets the handful of objects it played, not the
        // whole map. The aggregate state below is scalars and whole-play lists, cleared as before.
        for k in 0..self.touched.len() {
            let i = self.touched[k] as usize;
            self.heads[i] = None;
            self.slider_results[i] = None;
            self.shakes[i] = None;
            self.parts[i].iter_mut().for_each(|r| *r = None);
            self.follow.events[i].clear();
            self.follow.tracked[i] = false;
            self.follow.seen_tracking[i] = false;
            if !self.spinners.is_empty() && matches!(self.map.objects[i].kind, HitObjectKind::Spinner(_)) {
                let slot = self.spinners.binary_search(&(i as u32)).expect("spinner index");
                self.spinner_state[slot].reset();
            }
            self.touch_flags[i] = false;
        }
        self.touched.clear();
        self.follow.first = 0;
        self.marks.clear();
        self.sound_out.clear();
        self.muted_beat_time = None;
        self.raised.clear();
        self.last_time = f64::NEG_INFINITY;
        self.completed = false;
        if let Some(b) = &mut self.blinds { b.reset(); }
        self.err_count = 0;
        self.err_sum = 0.0;
        self.err_series.clear();
        self.ur_mean = 0.0;
        self.ur_sum_squares = 0.0;
        self.last_hit = (f64::NEG_INFINITY, 1.0);
        self.last_miss = f64::NEG_INFINITY;
        self.sec = SectionAcc::default();
        self.tail_misses = 0;
        self.hud_pending.clear();
        self.last_pp_end_time = None;
        self.field_pending.clear();
        self.field_restore.clear();
        self.field_spinner_steps.clear();
        self.field_restore_tracking.clear();
        self.played.clear();
        // a restart starts a new attempt: its replay holds only that attempt's frames
        self.recorded.clear();
        self.life.clear();
        self.blocked_out.clear();
        self.epoch = next_epoch();
    }

    fn feed(&mut self, time: f64, input: &InputFrame) {
        self.feed_at(time, input, time, true);
    }

    fn feed_at(&mut self, time: f64, input: &InputFrame, reference_time: f64, record_user_input: bool) {
        if self.paused {
            return;
        }
        self.judge.set_hit_animations(crate::settings::hit_animations());
        let left = input.z || input.mouse_left;
        let right = input.x || input.mouse_right;
        let cursor = Vec2::new(input.cursor[0], input.cursor[1]);
        // lazer: `ReplayRecorder.RecordFrame` records the buttons of the input state, which with Relax on are the
        // ones `OsuModRelax` pressed through the input manager (the player's own keys do nothing then). So a Relax
        // play records the judge's effective buttons after each pass, never the raw ones; anything else records the
        // player's buttons as they are. A saved Relax recording is marked so playback knows (`replay_source::mark`).
        let record_relax = self.recording && self.map.mods.assist.relax;
        if record_user_input && self.recording && !record_relax {
            record_input(&mut self.recorded, self.rec_rate, time, cursor, [left, right]);
        }
        // lazer: FrameStabilityContainer catches up in 1/60 s passes, so a long frame never skips a note. The cursor and
        // buttons passed are those at `time`; the judge holds them for every catch-up pass. Input events arrive through
        // `input`, which comes here too, so each is judged after the passes up to its time and before later ones.
        let mut catching_up = false;
        let mut previous = self.last_time;
        self.judge.update_stepped_with(time, cursor, left, right, &mut self.raised, |judge, proposed, raised| {
            // lazer: FrameStabilityContainer.cs FrameStabilityContainer.UpdateSubTree
            // The host can feed several separate replay or live updates before
            // one draw. Only the field consuming a batch knows its last pass.
            self.follow.advance(
                &self.map, judge, proposed, raised,
                |i| mark_touched(&mut self.touched, &mut self.touch_flags, i),
                self.field_feed.then_some(&mut self.field_restore_tracking),
            );
            // The disc, bonus and SPM sampler see every catch-up pass, including
            // the last one before a stall carries the clock past the spinner's end.
            if !self.spinners.is_empty() {
                self.spinner_final_pass = self.field_spinner_steps.len();
                let objs = &self.map.objects;
                let hi = self.spinners.partition_point(|&i| objs[i as usize].start_time - objs[i as usize].time_preempt <= proposed);
                let lo = self.spinners.partition_point(|&i| objs[i as usize].start_time < proposed - self.longest_spinner - 500.0);
                if lo < hi {
                    let dt = if previous.is_finite() { (proposed - previous).clamp(0.0, 200.0) } else { 0.0 };
                    let k = (1.0 - SPINNER_DAMP.powf(dt)) as f32;
                    for (&i, st) in self.spinners[lo..hi].iter().zip(&mut self.spinner_state[lo..hi]) {
                        let i = i as usize;
                        mark_touched(&mut self.touched, &mut self.touch_flags, i);
                        let view = judge.spinner_view(i);
                        let on = view.is_some_and(|v| v.spinning);
                        st.tracking += (if on { 1.0 } else { 0.0 } - st.tracking) * k;
                        if let Some(v) = view {
                            st.advance(proposed, dt, objs[i].start_time, objs[i].end_time, v);
                            if self.field_feed {
                                self.field_spinner_steps.push(SpinnerStep {
                                    index: i, time: proposed, elapsed: dt, cursor: judge.cursor(), view: v, restore: None,
                                });
                            }
                        }
                    }
                }
                previous = previous.max(proposed);
            }
            if let Some(b) = &mut self.blinds { b.observe_health(proposed.max(self.last_time), judge.health()); }
            if record_relax {
                record_input(&mut self.recorded, self.rec_rate, proposed, cursor, judge.pressed_buttons());
            }
            // lazer: osu.Game/Rulesets/UI/FrameStabilityContainer.cs FrameStabilityContainer.updateClock
            // lazer: osu.Game/Screens/Play/Player.cs Player.updateSampleDisabledState
            let disabled = (reference_time - proposed).abs() > 200.0;
            if disabled {
                self.muted_beat_time = Some(reference_time);
            }
            if let Some(d) = self.director.as_mut() {
                if disabled && !catching_up {
                    d.pause(proposed, &mut self.sound_out);
                    catching_up = true;
                }
                if catching_up {
                    d.on_pass(proposed, judge, raised, &mut self.sound_out, disabled);
                } else if proposed < time {
                    // lazer: FrameStabilityContainer.UpdateSubTree updates DrawableSlider on every pass.
                    // Preserve tracking changes between frames without playing a new press early.
                    d.update_sliders(proposed, judge, raised, &mut self.sound_out, false);
                }
            }
        });
        self.publish(time, if catching_up { Pass::CatchUp } else { Pass::Update });
    }

    fn publish(&mut self, time: f64, pass: Pass) {
        self.blocked_out.extend_from_slice(self.judge.blocked_presses());
        // lazer: DrawableHitCircle.CheckForResult: a click the hit policy answered with `ClickAction.Shake` shakes the circle, or the
        // slider of a head; the shake begins at the click.
        for &(i, _) in self.judge.shakes() {
            mark_touched(&mut self.touched, &mut self.touch_flags, i);
            self.shakes[i] = Some(time);
        }
        let mut raised = std::mem::take(&mut self.raised);
        if self.field_feed {
            self.field_pending.extend_from_slice(&raised);
        }
        self.played.extend_from_slice(&raised);
        for j in &raised {
            self.last_pp_end_time = Some(j.end_time);
            if self.hud_feed {
                // lazer: the HUD sees a judgement in the frame the playfield applied it in.
                self.hud_pending.push(osu_lazer::hud::HudJudgement::from_judge(j, time, &self.map.objects));
            }
            self.note_health_and_section(time, j);
            self.apply(j);
            self.note_spinner_tick(j);
            // lazer: SliderInputManager.PostProcessHeadJudgement runs immediately. The parent
            // drawable and its loop will read this value at the next object update.
            if pass == Pass::Input {
                self.follow.note(&self.map, j);
                if j.nested == Some(NestedKind::Head) && j.result.is_hit() {
                    self.follow.seen_tracking[j.index] = self.judge.slider_tracking(j.index).unwrap_or(false);
                }
            }
        }
        if let Some(d) = self.director.as_mut() {
            match pass {
                Pass::Input => d.on_input(time, &self.judge, &raised, &mut self.sound_out),
                Pass::Update => d.on_update(time, &self.judge, &raised, &mut self.sound_out),
                Pass::CatchUp => {} // Already emitted in order at each intermediate pass.
            }
        }
        self.note_life(time, !raised.is_empty());
        // lazer: JudgementProcessor.cs JudgementProcessor.HasCompleted. A circle can be hit early
        // or late and a previous slider can end after it. Check all objects only on a
        // possible final result (or the first pass, which may skip expired objects).
        let reached_end = time >= self.end_time;
        if !self.completed && ((reached_end && self.last_time < self.end_time)
            || (!raised.is_empty() && (reached_end || self.last_ending_object.is_some_and(|i| self.judge.object_result(i).is_some()))))
        {
            self.completed = self.judge.all_judged();
        }
        if pass != Pass::Input {
            self.last_time = self.last_time.max(time);
        }
        raised.clear();
        self.raised = raised;
    }

    /// A rebuilt field has fresh trackers. Seed only the spinners that can still be
    /// live, just before the final pass: the body draws the preceding pass's disc.
    /// A seek can come before the first draw that enables the live feed.
    fn restore_spinner_motion(&mut self, target: f64) {
        let time = self.judge.now();
        if !time.is_finite() {
            return;
        }
        for (&index, st) in self.spinners.iter().zip(&self.spinner_state) {
            let index = index as usize;
            let o = &self.map.objects[index];
            if o.start_time - o.time_preempt > time || o.end_time <= target || self.judge.is_skipped(index) {
                continue;
            }
            if let Some(view) = self.judge.spinner_view(index) {
                self.field_spinner_steps.push(SpinnerStep {
                    index, time, elapsed: 0.0, cursor: self.judge.cursor(), view,
                    restore: Some(Box::new(SpinnerRestore {
                        disc: st.disc, spm: st.spm.clone(), time_started: st.started, time_completed: st.reached,
                    })),
                });
            }
        }
    }

    /// lazer: `LegacySpinner.UpdateStateTransforms` / `LegacyNewStyleSpinner.UpdateStateTransforms` act on the hit
    /// state of a spinner tick (a bonus tick is a `DrawableSpinnerTick` too). The state starts at the result's time,
    /// `Result.TimeAbsolute` = the pass's `Time.Current` = the tick's time plus its offset.
    fn note_spinner_tick(&mut self, j: &Judgement) {
        if j.nested != Some(NestedKind::SpinnerTick) || !j.result.is_hit() {
            return;
        }
        mark_touched(&mut self.touched, &mut self.touch_flags, j.index);
        let now = j.time + j.time_offset;
        let o = &self.map.objects[j.index];
        let slot = self.spinners.binary_search(&(j.index as u32)).expect("spinner tick index");
        let st = &mut self.spinner_state[slot];
        let from = match st.spin_fade {
            None => anim::spin_idle_alpha(now, o.start_time, o.end_time, o.time_fade_in),
            Some((at, v)) => anim::spin_tick_fade(now, at, f64::from(v)),
        };
        st.spin_fade = Some((now, from as f32));
        if j.max_result == HitResult::LargeBonus {
            st.flash = Some(now);
        }
    }

    /// Records one judgement the judge raised.
    fn apply(&mut self, j: &Judgement) {
        mark_touched(&mut self.touched, &mut self.touch_flags, j.index);
        let map = Arc::clone(&self.map);
        let o = &map.objects[j.index];
        match (&o.kind, j.nested) {
            (HitObjectKind::Circle, None) => self.head_result(j, o.start_time),
            (HitObjectKind::Slider(_), None) => {
                // lazer: the slider's own result (shown on the tail by `ClassicSliderBehaviour`).
                let time_ms = o.end_time + j.time_offset;
                self.slider_results[j.index] = Some(ObjectResult { kind: mark_of(j.result), time_ms, skipped: false });
            }
            (HitObjectKind::Spinner(_), None) => {
                let time_ms = o.end_time + j.time_offset;
                self.heads[j.index] = Some(ObjectResult { kind: mark_of(j.result), time_ms, skipped: false });
            }
            (HitObjectKind::Slider(s), Some(kind @ (NestedKind::Head | NestedKind::Tick | NestedKind::Repeat | NestedKind::Tail))) => {
                // lazer: the judgement says which part of the slider it is for.
                let Some(k) = j.nested_index.filter(|&k| k < s.nested.len()) else { return };
                let n = &s.nested[k];
                match kind {
                    NestedKind::Head => self.head_result(j, n.start_time),
                    _ => {
                        let hit = j.result.is_hit();
                        if kind == NestedKind::Tail && j.result == HitResult::IgnoreMiss {
                            self.tail_misses += 1;
                        }
                        let time_ms = n.start_time + j.time_offset;
                        self.parts[j.index][k] = Some(NestedMark { hit, time_ms });
                    }
                }
            }
            _ => {}
        }
    }

    /// Health display events and the numbers of the practice section for one judgement.
    fn note_health_and_section(&mut self, time: f64, j: &Judgement) {
        // lazer: HealthDisplay.onNewJudgement: a hit (not IgnoreHit) flashes the display.
        if j.result.is_hit() && j.result != HitResult::IgnoreHit {
            self.last_hit = (time, j.health);
        }
        // lazer: ArgonHealthDisplay.onNewJudgement: a result that is no hit and took health away.
        if !j.result.is_hit() && j.health_change < 0.0 {
            self.last_miss = time;
        }
        if self.in_section(j.time) {
            self.sec.record(j);
        }
    }

    /// Keeps the health of this pass for the life graph: at a judgement, and otherwise once `LIFE_STEP_MS` passed.
    fn note_life(&mut self, time: f64, judged: bool) {
        if !time.is_finite() {
            return;
        }
        let health = self.judge.health() as f32;
        match self.life.last_mut() {
            Some(l) if time <= l.0 => {
                if judged && time == l.0 {
                    l.1 = health;
                }
            }
            Some(l) if !judged && time - l.0 < LIFE_STEP_MS => {}
            _ => self.life.push((time, health)),
        }
    }

    /// The health as it stood at `time_ms` in this attempt: the history, linear between its samples.
    fn life_at(&self, time_ms: f64) -> f64 {
        let i = self.life.partition_point(|&(t, _)| t <= time_ms);
        match (i.checked_sub(1).map(|k| self.life[k]), self.life.get(i)) {
            (None, _) => 1.0,
            (Some((_, h)), None) => f64::from(h),
            (Some((t0, h0)), Some(&(t1, h1))) => {
                let u = ((time_ms - t0) / (t1 - t0)).clamp(0.0, 1.0);
                f64::from(h0) + f64::from(h1 - h0) * u
            }
        }
    }

    fn in_section(&self, t: f64) -> bool {
        // A note starting exactly at B belongs to the next section, even on a frame that runs late.
        self.section.is_some_and(|(a, b)| t >= a && t < b)
    }

    /// A circle or a slider head got its result.
    fn head_result(&mut self, j: &Judgement, planned: f64) {
        let kind = mark_of(j.result);
        let time_ms = planned + j.time_offset;
        self.heads[j.index] = Some(ObjectResult { kind, time_ms, skipped: false });
        if j.result.is_hit() {
            self.marks.push(HitErrorMark { time_ms, error_ms: j.time_offset, kind });
            // lazer: HitEventExtensions.CalculateUnstableRate divides each offset by that hit's own GameplayRate.
            let x = j.time_offset / j.gameplay_rate;
            self.err_count += 1;
            self.err_sum += j.time_offset;
            self.err_series.push(HitSample { time_ms: planned, error_ms: j.time_offset, result: j.result });
            let next_mean = self.ur_mean + (x - self.ur_mean) / f64::from(self.err_count);
            self.ur_sum_squares += (x - self.ur_mean) * (x - next_mean);
            self.ur_mean = next_mean;
            if self.in_section(planned) {
                self.sec.timing(x);
            }
        }
    }
}

impl Judging for PlayMode {
    fn before_update(&mut self, time_ms: f64, input: &InputFrame) {
        if self.paused {
            return;
        }
        self.judge.set_hit_animations(crate::settings::hit_animations());
        let time = self.judge.now();
        if !time.is_finite() {
            self.feed(time_ms, input);
            return;
        }
        let cursor = Vec2::new(input.cursor[0], input.cursor[1]);
        let left = input.z || input.mouse_left;
        let right = input.x || input.mouse_right;
        self.judge.apply_live_input(cursor, left, right, &mut self.raised);
        if self.recording {
            record_input(&mut self.recorded, self.rec_rate, time, cursor, self.judge.pressed_buttons());
        }
        self.publish(time, Pass::Input);
    }

    fn frame(&mut self, time_ms: f64, input: &InputFrame) {
        self.feed(time_ms, input);
    }

    fn catch_up_before(&mut self, time_ms: f64, held: &InputFrame) {
        // This intermediate pass can consume the 60 Hz recording slot for the
        // incoming move. Relax still records its own button changes on each pass.
        self.feed_at(time_ms.next_down(), held, time_ms, false);
    }

    fn replay_frame(&mut self, time_ms: f64, input: &InputFrame, reference_time: f64) {
        self.feed_at(time_ms, input, reference_time, true);
    }

    fn beat_samples_disabled(&self, reference_time: f64) -> bool {
        self.muted_beat_time == Some(reference_time)
    }

    fn reset(&mut self) {
        self.reset_holding(false, false);
    }

    fn seek(&mut self, time_ms: f64) {
        self.seek_holding(time_ms, false, false);
    }

    fn reset_holding(&mut self, left: bool, right: bool) {
        // The loops stop at the time play had reached.
        let at = if self.last_time.is_finite() { self.last_time } else { 0.0 };
        self.judge.reset_holding(left, right);
        self.clear();
        if let Some(d) = self.director.as_mut() {
            d.reset(at, &mut self.sound_out);
        }
    }

    fn seek_holding(&mut self, time_ms: f64, left: bool, right: bool) {
        self.judge.seek_holding(time_ms, left, right);
        self.clear();
        self.last_time = time_ms;
        self.completed = time_ms >= self.end_time && self.judge.all_judged();
        if let Some(d) = self.director.as_mut() {
            d.reset(time_ms, &mut self.sound_out);
        }
    }

    fn rebuild_replay(&mut self, passes: &[osu_judge::ReplayFrame]) -> usize {
        use crate::sounds::SoundEvent;
        // lazer: Playfield.Update pops results with RawTime > Current, newest first.
        // PerformancePointsCounter.onJudgementChanged uses the last popped object's
        // end time with the remaining score. A clamped TimeOffset is not the raw clock.
        let target = passes.last().map_or(f64::NEG_INFINITY, |f| f.time);
        let kept = self.played.partition_point(|j| {
            let result = match j.nested_index {
                Some(k) => self.judge.slider_nested_result(j.index, k).or_else(|| self.judge.spinner_tick_result(j.index, k)),
                None => self.judge.object_result(j.index),
            };
            result.is_some_and(|(_, raw)| raw <= target)
        });
        let pp_end = self.played.get(kept).map(|j| j.end_time).or(self.last_pp_end_time);

        // Replay the recorded passes into a fresh judge, then drop the effects of that history:
        // only the state at the target stays, and later passes make only new effects.
        let paused = self.paused;
        self.paused = false;
        self.reset();
        self.sound_out.clear();
        // A seek clears gameplay voices. Recreate just the loops still running at
        // the target, using their latest parameters, without replaying one-shots.
        let mut active = Vec::<SoundEvent>::new();
        // Collect the history's raised judgements for the playfield's state restoration, but only the
        // nested results of objects that are still live at the target: fully judged objects are left
        // out of a rebuilt playfield and the rest must not be emitted as new effects.
        let field_feed = self.field_feed;
        self.field_feed = true;
        // lazer: BreakTracker.updateBreakTime. The completing press still counts, even when
        // later passes share its timestamp. Keep processing those passes for held state and audio.
        let mut countable = 0;
        for (pass, f) in passes.iter().enumerate() {
            let last = pass + 1 == passes.len();
            if last {
                self.restore_spinner_motion(target);
            }
            countable += usize::from(!self.completed);
            self.frame(f.time, &crate::offscreen::Replay::input_of(f));
            // Keep just the state leading into the final pass and its steps.
            // A seek should not replay old effects or buffer the whole recording.
            if !last {
                self.field_spinner_steps.clear();
            }
            self.field_restore_tracking.clear();
            for sound in self.sound_out.drain(..) {
                match sound.event {
                    SoundEvent::Shot { .. } => {}
                    start @ SoundEvent::LoopStart { .. } => active.push(start),
                    SoundEvent::LoopStop { key } => active.retain(|e| !matches!(e, SoundEvent::LoopStart { key: k, .. } if *k == key)),
                    SoundEvent::LoopSet { key, volume, balance, ratio } => {
                        if let Some(e) = active.iter_mut().find(|e| matches!(e, SoundEvent::LoopStart { key: k, .. } if *k == key))
                            && let SoundEvent::LoopStart { cue, .. } = *e
                        {
                            *e = SoundEvent::LoopStart { key, cue, volume, balance, ratio };
                        }
                    }
                }
            }
        }
        self.field_feed = field_feed;
        let mut history = std::mem::take(&mut self.field_pending);
        history.retain(|j| j.nested.is_some() && self.judge.object_result(j.index).is_none() && !self.judge.is_skipped(j.index));
        self.field_restore = history;
        // Keep the follow-circle tracking transitions of live sliders at the pass times straight
        // playback saw, for the rebuilt playfield to restore their animation progress.
        self.field_restore_tracking.clear();
        for &i in self.follow.sliders.ids() {
            let i = i as usize;
            if self.judge.object_result(i).is_some() || self.judge.is_skipped(i) {
                continue;
            }
            for event in &self.follow.events[i] {
                match *event {
                    FollowEvent::Press(time) => self.field_restore_tracking.push(TrackingRestore { index: i, tracking: true, time }),
                    FollowEvent::Release(time) => self.field_restore_tracking.push(TrackingRestore { index: i, tracking: false, time }),
                    _ => {}
                }
            }
        }
        // With no new result, another seek within this gap keeps the same counter.
        if self.played.len() == kept {
            self.last_pp_end_time = pp_end;
        }
        self.hud_pending.clear();
        self.blocked_out.clear();
        if paused {
            if let Some(d) = self.director.as_mut() {
                d.pause(self.last_time, &mut self.sound_out);
                self.sound_out.clear();
            }
        } else {
            self.sound_out.extend(active.into_iter().map(|event| TimedSound { time: self.last_time, event }));
        }
        self.paused = paused;
        countable
    }

    fn recorded_frames(&self) -> Option<Vec<osu_judge::ReplayFrame>> {
        self.recording.then(|| self.recorded.clone())
    }

    fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        if paused && let Some(d) = self.director.as_mut() {
            d.pause(if self.last_time.is_finite() { self.last_time } else { 0.0 }, &mut self.sound_out);
        }
    }

    fn set_rate(&mut self, rate: f64) {
        // lazer: the judge stamps its rate on every result; the unstable rate divides by that stamp.
        self.judge.set_rate(rate.max(0.01));
        self.rec_rate = rate.max(0.01);
    }

    fn take_sounds(&mut self, out: &mut Vec<TimedSound>) {
        out.append(&mut self.sound_out);
    }

    fn take_blocked(&mut self, out: &mut Vec<f64>) {
        out.append(&mut self.blocked_out);
    }

    fn result(&self, index: usize) -> Option<ObjectResult> {
        if self.judge.is_skipped(index) {
            return Some(ObjectResult { kind: Mark::Great, time_ms: self.map.objects[index].start_time, skipped: true });
        }
        self.heads.get(index).copied().flatten()
    }

    fn slider_result(&self, index: usize) -> Option<ObjectResult> {
        if self.judge.is_skipped(index) {
            return None;
        }
        self.slider_results.get(index).copied().flatten()
    }

    fn shake_start(&self, index: usize) -> Option<f64> {
        self.shakes.get(index).copied().flatten()
    }

    fn nested(&self, index: usize, k: usize, planned_ms: f64) -> Option<NestedMark> {
        if self.judge.is_skipped(index) {
            return Some(NestedMark { hit: true, time_ms: planned_ms });
        }
        self.parts.get(index)?.get(k).copied().flatten()
    }

    fn follow_events(&self, index: usize) -> Option<&[FollowEvent]> {
        self.follow.events.get(index).map(Vec::as_slice)
    }

    fn follow(&self, index: usize, t: f64) -> Follow {
        let (scale, alpha) = anim::follow_from_events(&self.follow.events[index], t);
        Follow::Anim { scale, alpha }
    }

    fn spinner(&self, index: usize) -> Option<SpinnerLook> {
        let v = self.judge.spinner_view(index)?;
        let slot = self.spinners.binary_search(&(index as u32)).expect("spinner index");
        let st = &self.spinner_state[slot];
        Some(SpinnerLook {
            rotation: st.shown_disc.to_radians(),
            progress: st.shown_progress.clamp(0.0, 1.0),
            tracking: st.tracking,
            spm: st.spm.result(),
            completed_spins: v.completed_spins,
            bonus: st.bonus,
            completed_at: st.completed_at,
            spin_fade: st.spin_fade,
            flash: st.flash,
            result_at: self.judge.object_result(index).map(|(_, at)| at),
        })
    }

    fn hud_epoch(&self) -> u64 {
        self.epoch
    }

    fn set_hud_feed(&mut self, on: bool) {
        self.hud_feed = on;
        if !on {
            self.hud_pending.clear();
        }
    }

    fn blinds(&self) -> Option<&osu_lazer::playfield::blinds::Blinds> { self.blinds.as_ref() }

    fn played_judgements(&self) -> &[Judgement] {
        &self.played
    }

    fn field_judge(&self) -> Option<&Judge> {
        Some(&self.judge)
    }

    fn set_field_feed(&mut self, on: bool) {
        self.field_feed = on;
        if !on {
            self.field_pending.clear();
            self.field_restore.clear();
            self.field_spinner_steps.clear();
            self.field_restore_tracking.clear();
        }
    }

    fn take_field_judgements(&mut self, out: &mut Vec<Judgement>) {
        out.append(&mut self.field_pending);
    }

    fn take_field_restore(&mut self, out: &mut Vec<Judgement>) {
        out.append(&mut self.field_restore);
    }

    fn take_field_restore_tracking(&mut self, out: &mut Vec<TrackingRestore>) {
        out.append(&mut self.field_restore_tracking);
    }

    fn take_field_spinner_steps(&mut self, out: &mut Vec<SpinnerStep>) {
        // The field reads the final spinner state directly from the judge.
        // Keep only the passes that would otherwise be lost between draws.
        self.field_spinner_steps.truncate(self.spinner_final_pass);
        out.append(&mut self.field_spinner_steps);
    }

    fn take_hud_judgements(&mut self, out: &mut Vec<osu_lazer::hud::HudJudgement>) {
        out.append(&mut self.hud_pending);
    }

    fn last_hud_judgement_pp(&self) -> Option<(f64, osu_judge::JudgementScore)> {
        self.last_pp_end_time.map(|time| (time, self.judge.score().snapshot()))
    }

    fn hud_state(&self, time_ms: f64) -> osu_lazer::hud::HudState {
        // lazer: osu.Game/Rulesets/Scoring/DrainingHealthProcessor.cs Update: health drains at every frame, the judge at its passes.
        let state = osu_lazer::hud::HudState::from_judge(&self.judge);
        if self.last_time.is_finite() { state.with_drain(self.judge.health_setup(), self.last_time, time_ms) } else { state }
    }

    /// Everything is as the play stands now, except the health: at a time before the latest pass it is read from the history, which the
    /// results' life graph needs (stable draws its graph from the replay's life bar string, which samples the health over the play too).
    fn stats(&self, time_ms: f64) -> HudStats {
        let s = self.judge.score();
        let health = if self.last_time.is_finite() && time_ms < self.last_time { self.life_at(time_ms) } else { self.judge.health() };
        let n = f64::from(self.err_count);
        HudStats {
            combo: s.combo,
            max_combo: s.max_combo,
            accuracy: s.accuracy(),
            score: s.total_score().max(0) as u64,
            // lazer: GameplayScoreCounter shows GetDisplayScore(scoreDisplayMode); under Stable
            // presentation `classic_score` is on, so the counters show the classic score.
            display_score: if crate::settings::classic_score() { s.classic_score().max(0) } else { s.total_score().max(0) } as u64,
            health,
            last_hit_ms: self.last_hit.0,
            last_hit_health: self.last_hit.1,
            last_miss_ms: self.last_miss,
            unstable_rate: (self.err_count > 0).then(|| 10.0 * (self.ur_sum_squares / n).sqrt()),
            mean_error_ms: (self.err_count > 0).then(|| self.err_sum / n),
        }
    }

    fn cursor_override(&self) -> Option<[f32; 2]> {
        (self.map.mods.assist.autopilot && self.last_time.is_finite()).then(|| {
            let c = self.judge.cursor();
            [c.x, c.y]
        })
    }

    fn set_enforce_fail(&mut self, enforce: bool) {
        self.judge.set_enforce_fail(enforce);
    }

    fn set_fail_conditions(&mut self, c: osu_judge::FailConditions) {
        self.judge.set_fail_conditions(c);
    }

    fn would_fail(&self) -> Option<FailInfo> {
        self.judge.would_have_failed()
    }

    fn is_failed(&self) -> bool {
        self.judge.is_failed()
    }

    fn set_section(&mut self, range: Option<(f64, f64)>) {
        self.section = range;
        self.sec = SectionAcc::default();
    }

    fn section_stats(&self) -> SectionStats {
        let s = self.sec.stats();
        SectionStats { accuracy: s.accuracy, misses: s.misses, judged: s.judged, unstable_rate: s.unstable_rate, mean_error_ms: s.mean_error_ms }
    }

    fn hit_errors(&self, time_ms: f64, window_ms: f64, out: &mut Vec<HitErrorMark>) {
        out.clear();
        let mut from = self.marks.len();
        while from > 0 && self.marks[from - 1].time_ms >= time_ms - window_ms - 500.0 {
            from -= 1;
        }
        out.extend(self.marks[from..].iter().filter(|m| m.time_ms >= time_ms - window_ms && m.time_ms <= time_ms).copied());
    }

    fn score_completed(&self) -> bool {
        self.completed
    }

    fn summary(&self) -> Option<Summary> {
        if self.last_time < self.end_time || !self.judge.all_judged() {
            return None;
        }
        self.snapshot()
    }

    /// The numbers as they stand now, finished or not (a failed play saves its score this way).
    fn snapshot(&self) -> Option<Summary> {
        let s = self.judge.score();
        let n = f64::from(self.err_count);
        let (early_ms, late_ms) = crate::input::early_late(&self.err_series);
        let (great, ok, meh, miss) = (s.count(HitResult::Great), s.count(HitResult::Ok), s.count(HitResult::Meh), s.count(HitResult::Miss));
        let (tick_hit, tick_miss) = (s.count(HitResult::LargeTickHit), s.count(HitResult::LargeTickMiss));
        // lazer: SliderTailCircle.CreateJudgement: a Classic play (`NoSliderHeadAccuracy` on) judges its
        // tails `LegacyTailJudgement` (`SmallTickHit`, missing as `SmallTickMiss`) instead of
        // `SliderTailHit` (missing as `IgnoreMiss`); both are this play's tail hits/misses.
        // lazer: osu.Game.Rulesets.Osu/Objects/SliderTailCircle.cs LegacyTailJudgement, OsuModClassic.cs NoSliderHeadAccuracy
        let tail_hit = s.count(HitResult::SliderTailHit) + s.count(HitResult::SmallTickHit);
        // Only the slider tails: the result `IgnoreMiss` also stands for other ignored misses.
        let tail_miss = self.tail_misses + s.count(HitResult::SmallTickMiss);
        // Nothing judged (the play started or sought past the last object): the score's statistics
        // are all zero, so the shown accuracy is 0 too, not the judge's vacuous 1 (lazer: `ScoreProcessor.Accuracy`
        // stays 1 until the first result, but a finished play with no results has no accuracy to show).
        let judged = great + ok + meh + miss + tick_hit + tick_miss + tail_hit + tail_miss;
        // lazer: ScoreProcessor.PopulateScore writes MaximumStatistics from the map's simulated perfect play (full
        // maximums), even when a failed play's Statistics holds only what was judged so far.
        let setup = self.judge.score_setup();
        Some(Summary {
            accuracy: if judged == 0 { 0.0 } else { s.accuracy() },
            max_combo: s.max_combo,
            great,
            ok,
            meh,
            miss,
            tick_hit,
            tick_miss,
            tail_hit,
            tail_miss,
            spinner: crate::scores::SpinnerCounts {
                small_hit: s.count(HitResult::SmallBonus),
                small_max: setup.maximum_statistics[HitResult::SmallBonus.index()],
                large_hit: s.count(HitResult::LargeBonus),
                large_max: setup.maximum_statistics[HitResult::LargeBonus.index()],
            },
            max_basic: setup.max_basic_judgements,
            max_tick: setup.maximum_statistics[HitResult::LargeTickHit.index()],
            max_tail: setup.maximum_statistics[HitResult::SliderTailHit.index()].saturating_add(setup.maximum_statistics[HitResult::SmallTickHit.index()]),
            mean_error_ms: (self.err_count > 0).then(|| self.err_sum / n),
            unstable_rate: (self.err_count > 0).then(|| 10.0 * (self.ur_sum_squares / n).sqrt()),
            total_score: s.total_score().max(0) as u64,
            would_fail_ms: self.judge.would_have_failed().map(|f| f.time),
            hit_errors: self.err_series.as_slice().into(),
            hit_events: osu_judge::hit_events(&self.map, &self.played).into(),
            early_ms,
            late_ms,
            span_ms: (if self.first_start.is_finite() { self.first_start } else { 0.0 }, self.end_time),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sounds::plan::{ObjectCues, Span};
    use crate::sounds::SoundEvent;

    #[test]
    fn live_slider_sounds_start_once_and_survive_a_same_update_key_swap() {
        use crate::sounds::plan::{Cue, CueKind, Outcome};
        use osu_core::SampleName;

        let map = Arc::new(osu_core::load_playable(
            include_bytes!("../../../tools/differential/live.osu"), &osu_core::Mods::none(),
        ).unwrap());
        let mut objects: Vec<_> = map.objects.iter().map(|_| ObjectCues::default()).collect();
        objects[0].parts = vec![Span { start: 0, len: 1 }, Span::default()];
        objects[0].looping = Span { start: 1, len: 1 };
        let cues = [SampleName::HitNormal, SampleName::SliderSlide].into_iter().map(|name| Cue {
            kind: CueKind::Hit(name), outcome: Outcome::NotFound, file: None,
            lookup: "test".into(), volume: 1.0, balance: 0.0,
        }).collect();
        let mut play = PlayMode::new(map).with_sounds(Arc::new(SoundPlan {
            cues, objects, files: Vec::new(), combo_break: None, positional: 0.0,
            always_play_first_combo_break: false, spinner_frequency_modulate: false, stats: Default::default(),
        }));
        let mut input = InputFrame { cursor: [100.0, 192.0], mouse_seen: true, ..Default::default() };
        play.frame(1000.0, &input);
        input.z = true;
        play.before_update(1000.25, &input);
        // lazer: DrawableHitObject.PlaySamples on the head, DrawableSlider.Update on the next pass.
        assert_eq!(play.sound_out, [TimedSound { time: 1000.0, event: SoundEvent::Shot { cue: 0 } }]);
        play.sound_out.clear();
        play.frame(1001.0, &input);
        assert!(matches!(play.sound_out[0], TimedSound { time: 1001.0, event: SoundEvent::LoopStart { cue: 1, .. } }));
        assert!(play.sound_out[1..].iter().all(|s| matches!(s.event, SoundEvent::LoopSet { .. })));
        play.sound_out.clear();
        input.z = false;
        play.before_update(1001.25, &input);
        input.x = true;
        play.before_update(1001.5, &input);
        assert!(play.sound_out.is_empty());
        play.frame(1002.0, &input);
        play.frame(1003.0, &input);
        assert!(play.sound_out.iter().all(|s| matches!(s.event, SoundEvent::LoopSet { .. })));
        input.x = false;
        play.before_update(1003.5, &input);
        play.frame(1004.0, &input);
        play.frame(1005.0, &input);
        let stops: Vec<_> = play.sound_out.iter().filter(|s| matches!(s.event, SoundEvent::LoopStop { .. })).collect();
        assert_eq!(stops.len(), 1);
        assert_eq!(stops[0].time, 1005.0);
    }

    #[test]
    fn stall_suppresses_old_hits_and_keeps_judging() {
        let mut mods = osu_core::Mods::none();
        mods.assist.relax = true;
        let map = Arc::new(osu_core::load_playable(
            b"osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1040,1,0\n256,192,1080,1,0\n256,192,1250,1,0\n",
            &mods,
        ).unwrap());
        let plan = Arc::new(SoundPlan {
            cues: Vec::new(),
            files: Vec::new(),
            objects: (0..3).map(|start| ObjectCues { hit: Span { start, len: 1 }, ..Default::default() }).collect(),
            combo_break: None,
            positional: 0.0,
            always_play_first_combo_break: false,
            spinner_frequency_modulate: false,
            stats: Default::default(),
        });
        let mut play = PlayMode::new(map).with_sounds(plan);
        let input = InputFrame { cursor: [256.0, 192.0], ..Default::default() };
        play.feed(1000.0, &input);
        play.feed(1300.0, &input);

        assert_eq!(play.played.len(), 3);
        assert!(play.played.iter().all(|judgement| judgement.result.is_hit()));
        assert_eq!(play.sound_out.len(), 1);
        assert!(matches!(play.sound_out[0].event, SoundEvent::Shot { cue: 2 }));
    }

    /// lazer: `SliderTailCircle.LegacyTailJudgement` (`MaxResult` `SmallTickHit`) when `OsuModClassic`'s
    /// `NoSliderHeadAccuracy` sets `ClassicSliderBehaviour`: a Classic play's tails are judged
    /// `SmallTickHit`/`SmallTickMiss`, and the saved score counts them as its tail hits/misses
    /// (as `lazer_scores::record_of` reads an imported Classic score).
    #[test]
    fn classic_slider_tails_count_as_small_ticks_in_snapshot() {
        let mods = osu_core::Mods::from_codes("CL").unwrap();
        let map = Arc::new(osu_core::load_playable(
            b"osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n100,100,1000,2,0,L|240:100,1,140\n340,100,3000,2,0,L|480:100,1,140\n",
            &mods,
        ).unwrap());
        let mut play = PlayMode::new(map);
        let mut t = 900.0;
        while t <= 3600.0 {
            let cursor: [f32; 2] = if t < 1000.0 {
                [100.0, 100.0]
            } else if t <= 1500.0 {
                // follow the first slider to its tail, button held
                [100.0 + 140.0 * ((t - 1000.0) / 500.0) as f32, 100.0]
            } else if t < 3000.0 {
                [340.0, 100.0]
            } else if t <= 3250.0 {
                // hit the second slider's head, then leave before its tail
                [340.0, 100.0]
            } else {
                [512.0, 384.0]
            };
            play.feed(t, &InputFrame { cursor, z: true, mouse_seen: true, ..Default::default() });
            t += 25.0;
        }
        let results: Vec<String> = play.played.iter().map(|j| format!("{:?}/{:?}", j.nested, j.result)).collect();
        let sm = play.snapshot().expect("the play's numbers");
        assert_eq!((sm.tail_hit, sm.tail_miss), (1, 1), "one classic tail hit, one missed; judgements: {results:?}");
    }

    /// A map of `n` circles 500 ms apart on one spot, Relax on (as in `stall_suppresses_old_hits_and_keeps_judging`).
    fn many_circles(n: usize) -> Arc<PlayableBeatmap> {
        let mut mods = osu_core::Mods::none();
        mods.assist.relax = true;
        let mut text = String::from(
            "osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n",
        );
        for i in 0..n {
            text.push_str(&format!("256,192,{},1,0\n", 1000 + (i as i64) * 500));
        }
        Arc::new(osu_core::load_playable(text.as_bytes(), &mods).unwrap())
    }

    /// `clear` (the seek/restart path) resets the objects the attempt touched and forgets the rest of the
    /// attempt, and replaying the same inputs afterwards reproduces the same numbers: a short loop pays
    /// for its objects, not for the map, without stale results, follow events or spinner state showing.
    #[test]
    fn seek_resets_touched_objects_and_replaying_reproduces_the_attempt() {
        let mut mods = osu_core::Mods::none();
        mods.assist.relax = true;
        let map = Arc::new(osu_core::load_playable(
            b"osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1040,1,0\n256,192,1080,1,0\n256,192,1250,1,0\n",
            &mods,
        ).unwrap());
        let mut play = PlayMode::new(map);
        let input = InputFrame { cursor: [256.0, 192.0], ..Default::default() };
        play.feed(1000.0, &input);
        play.feed(1300.0, &input);
        assert_eq!(play.played.len(), 3, "all three circles judged");
        let mut touched = play.touched.clone();
        touched.sort_unstable();
        assert_eq!(touched, [0, 1, 2], "exactly the judged objects are marked for the next clear");
        assert!(play.result(0).is_some() && play.result(1).is_some() && play.result(2).is_some());
        let before = play.snapshot().expect("the attempt's numbers");
        let epoch = play.hud_epoch();

        // Non-monotonic seek back, then the same seek again with nothing touched in between.
        play.seek(900.0);
        assert_ne!(play.hud_epoch(), epoch, "a seek still bumps the epoch the HUD/field rebuild on");
        assert!(play.touched.is_empty() && play.touch_flags.iter().all(|f| !f), "the seek consumed the touched set");
        assert!(play.marks.is_empty(), "the attempt's hit errors are forgotten");
        assert!(play.result(0).is_none() && play.result(1).is_none() && play.result(2).is_none(), "no stale results after seeking back");
        let epoch = play.hud_epoch();
        play.seek(900.0);
        assert_ne!(play.hud_epoch(), epoch, "an empty seek still bumps the epoch");
        assert!(play.result(0).is_none(), "seeking again with nothing touched changes nothing");

        // The same inputs after the seeks reproduce the attempt's judgements and numbers.
        play.feed(1000.0, &input);
        play.feed(1300.0, &input);
        assert_eq!(play.played.len(), 3, "the circles are judged again after the seek");
        let after = play.snapshot().expect("the replayed attempt's numbers");
        assert_eq!(
            (after.great, after.ok, after.meh, after.miss, after.total_score),
            (before.great, before.ok, before.meh, before.miss, before.total_score),
            "replaying after a seek reproduces the attempt"
        );
        assert_eq!(after.accuracy, before.accuracy);
    }

    /// The per-object state a slider attempt writes (follow events, part marks, tracking, shakes, spinner
    /// state) is reset by `clear` for touched objects, including state written outside the judgement path.
    #[test]
    fn reset_clears_every_per_object_field_of_a_touched_slider() {
        let mods = osu_core::Mods::from_codes("CL").unwrap();
        let map = Arc::new(osu_core::load_playable(
            b"osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n100,100,1000,2,0,L|240:100,1,140\n340,100,3000,2,0,L|480:100,1,140\n256,192,4000,8,0,5500\n",
            &mods,
        ).unwrap());
        let mut play = PlayMode::new(map);
        let mut t = 900.0;
        while t <= 3600.0 {
            let cursor: [f32; 2] = if t < 1000.0 {
                [100.0, 100.0]
            } else if t <= 1500.0 {
                [100.0 + 140.0 * ((t - 1000.0) / 500.0) as f32, 100.0]
            } else if t <= 3250.0 {
                [340.0, 100.0]
            } else {
                [512.0, 384.0]
            };
            play.feed(t, &InputFrame { cursor, z: true, mouse_seen: true, ..Default::default() });
            t += 25.0;
        }
        assert!(play.touch_flags[0] && play.touch_flags[1], "both sliders were played and marked");
        assert!(!play.follow.events[0].is_empty(), "the tracked slider wrote follow events");

        // Write every per-object field of the (touched) first slider, as the various writers do.
        play.shakes[0] = Some(1234.0);
        play.follow.tracked[0] = true;
        play.follow.seen_tracking[0] = true;
        play.follow.events[0].push(FollowEvent::Break(9999.0));
        play.parts[0][0] = Some(NestedMark { hit: true, time_ms: 77.0 });
        if let Some(mut r) = play.slider_results[0] {
            r.time_ms = 4242.0;
            play.slider_results[0] = Some(r);
        }
        // The third object has entered preempt. Only it needs a rate sampler.
        assert!(play.touch_flags[2]);
        assert_eq!(play.spinner_state.len(), 1);
        let st = &mut play.spinner_state[0];
        st.tracking = 0.75;
        st.started = Some(1.0);
        st.reached = Some(2.0);
        st.spm.set_rotation(1.0, 0.0);
        st.spm.set_rotation(101.0, 360.0);
        assert!(st.spm.result() > 0.0);
        st.disc = 42.0;
        st.progress = 0.5;
        st.shown_disc = 40.0;
        st.shown_progress = 0.4;
        st.completed_at = Some(1.0);
        st.completed_spins = 7;
        st.bonus = Some(SpinnerBonus { time_ms: 1.0, score: 100, max: true });
        st.flash = Some(1.0);
        st.spin_fade = Some((1.0, 0.5));

        play.reset();
        assert!(play.touched.is_empty() && play.touch_flags.iter().all(|f| !f));
        assert!(play.heads[0].is_none() && play.slider_results[0].is_none() && play.shakes[0].is_none(), "results and shakes forgotten");
        assert!(play.parts[0].iter().all(|p| p.is_none()), "part marks forgotten");
        assert!(play.follow.events[0].is_empty(), "follow events forgotten");
        assert!(!play.follow.tracked[0] && !play.follow.seen_tracking[0], "tracking forgotten");
        let st = &play.spinner_state[0];
        assert_eq!(st.tracking, 0.0);
        assert!(st.started.is_none() && st.reached.is_none());
        assert_eq!(st.spm.result(), 0.0);
        assert_eq!((st.disc, st.progress, st.shown_disc, st.shown_progress), (0.0, 0.0, 0.0, 0.0));
        assert!(st.completed_at.is_none());
        assert_eq!(st.completed_spins, 0);
        assert!(st.bonus.is_none() && st.flash.is_none() && st.spin_fade.is_none(), "spinner state forgotten");
        assert!(play.result(0).is_none() && play.slider_result(0).is_none() && play.shake_start(0).is_none());
        assert!(play.nested(0, 0, 1000.0).is_none(), "no stale part mark reads through the judge");
    }

    /// On a long map, playing only its first object marks only that object: the reset cost of a short loop
    /// at the map's start does not grow with the objects it never reached.
    #[test]
    fn short_attempt_on_a_long_map_touches_only_the_objects_it_played() {
        let mut play = PlayMode::new(many_circles(600));
        let input = InputFrame { cursor: [256.0, 192.0], ..Default::default() };
        play.feed(1000.0, &input);
        play.feed(1300.0, &input);
        assert_eq!(play.played.len(), 1, "only the first circle is due by 1300");
        assert_eq!(play.touched, [0], "599 untouched objects need no reset work");
        play.seek(900.0);
        assert!(play.touched.is_empty());
        assert!(play.result(0).is_none() && play.result(599).is_none());
    }

    /// Focused measurement (not a pass/fail gate): the cost of `seek` + re-feeding the first circle, and of
    /// `clear` with one touched object, on a 4000-object map. Run with:
    /// `cargo test -p osu-app --lib seek_reset_cost -- --ignored --nocapture`
    #[test]
    #[ignore = "measurement only; see the doc comment for the command"]
    fn seek_reset_cost_scales_with_touched_objects() {
        let mut play = PlayMode::new(many_circles(4000));
        let input = InputFrame { cursor: [256.0, 192.0], ..Default::default() };
        play.feed(1000.0, &input);
        play.feed(1300.0, &input);
        assert_eq!(play.touched, [0]);

        const N: usize = 2000;
        let t0 = std::time::Instant::now();
        for _ in 0..N {
            play.seek(900.0);
            play.feed(1000.0, &input);
            play.feed(1300.0, &input);
        }
        let per_seek = t0.elapsed().as_nanos() as f64 / N as f64;
        eprintln!("seek back + re-feed first circle on a 4000-object map: {per_seek:.0} ns/iter (touched={})", play.touched.len());

        // `clear` alone, with its one touched object re-marked each iteration.
        let t0 = std::time::Instant::now();
        for _ in 0..N {
            mark_touched(&mut play.touched, &mut play.touch_flags, 0);
            play.clear();
        }
        let per_clear = t0.elapsed().as_nanos() as f64 / N as f64;
        eprintln!("clear() with 1 touched object on a 4000-object map: {per_clear:.0} ns/iter");
        assert!(play.touched.is_empty());
    }
}
