//! The judge: osu!lazer's gameplay judging for osu!standard, as a state machine with no window or clock of its own.
//!
//! One call to [`Judge::update`] is one lazer game frame (a pass of `FrameStabilityContainer.UpdateSubTree`):
//!
//! 1. **Input phase.** `InputManager.Update` applies the cursor, then button presses. A press reaches the hit
//!    receptors of the alive hit circles and slider heads, earliest start time first.
//! 2. **Lifetime phase.** `HitObjectContainer` (a `PooledDrawableWithLifetimeContainer`) makes objects alive at
//!    `StartTime - TimePreempt` and kills them at their lifetime end. Killing runs `DrawableHitObject.OnKilled`,
//!    which runs a last `UpdateResult(false)` (this is where sliders and spinners get their own result).
//! 3. **Update phase.** The alive objects update with the latest start time first (lazer sorts earlier objects
//!    towards the end of the child list so that they get input first). Each object checks for results in the
//!    order of its drawable children.
//!
//! lazer sources are named in `// lazer:` comments next to the ported logic.

use std::sync::Arc;

use osu_core::{HitObject, HitObjectKind, PlayableBeatmap, Slider, Vec2, TAIL_LENIENCY};

use crate::assist::{AutopilotState, BlockState, InputSource, RelaxState};
use crate::health::{FailInfo, HealthClass, HealthSetup, HealthState};
use crate::result::{HitResult, Judgement, NestedKind, ScoreSetup, ScoreState};

/// lazer: DrawableSliderBall.FOLLOW_AREA.
pub const FOLLOW_AREA: f32 = 2.4;

/// lazer: HitWindows.CanBeHit and OsuHitWindows.MISS_WINDOW. The miss window of the osu! ruleset.
const MISS_WINDOW: f64 = 400.0;

/// lazer: OsuModRelax.RELAX_LENIENCY. How early before a hit object's start time Relax triggers a hit.
const RELAX_LENIENCY: f64 = 12.0;

/// lazer: DrawableHitCircle.UpdateHitStateTransforms, also inherited by DrawableSliderHead.
const MISS_FADE_MS: f64 = 100.0;

/// lazer: AutoGenerator.KEY_UP_DELAY. How long Relax keeps a key down after it pressed.
const KEY_UP_DELAY: f64 = 50.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Btn {
    Left,
    Right,
}

/// lazer: `Slider.ClassicSliderBehaviour` as `OsuModClassic.ApplyToHitObject` sets it.
fn classic_sliders(m: &PlayableBeatmap) -> bool {
    m.mods.classic.is_some_and(|c| c.no_slider_head_accuracy)
}

/// Whether `OsuModClassic` put a `LegacyHitPolicy` on the playfield (`ClassicNoteLock`).
fn classic_note_lock(m: &PlayableBeatmap) -> bool {
    m.mods.classic.is_some_and(|c| c.classic_note_lock)
}

impl Btn {
    fn index(self) -> usize {
        match self {
            Btn::Left => 0,
            Btn::Right => 1,
        }
    }

    fn other(self) -> Btn {
        match self {
            Btn::Left => Btn::Right,
            Btn::Right => Btn::Left,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Phase {
    /// Not yet alive.
    Waiting,
    Alive,
    /// Dead: its lifetime ended, or it was skipped by a seek.
    Done,
}

/// A result of one object: the type, and `Time.Current` when it was applied (lazer: `JudgementResult.RawTime`).
#[derive(Clone, Copy, Debug)]
struct Res {
    ty: HitResult,
    raw: f64,
}

/// Which judged thing a result belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tgt {
    /// The object itself.
    Top(usize),
    /// Nested object `k` of the slider at index `i`.
    Nest(usize, usize),
    /// Tick `k` of the spinner at index `i`.
    Tick(usize, usize),
}

/// Static facts about a judged thing.
struct TgtInfo {
    index: usize,
    nested: Option<NestedKind>,
    /// Index into `Slider::nested` / `Spinner::ticks`.
    nested_index: Option<usize>,
    health_class: HealthClass,
    /// lazer: IHasComboInformation.NewCombo / LastInCombo of the judged object (false for nested objects).
    new_combo: bool,
    last_in_combo: bool,
    start: f64,
    end: f64,
    max_result: HitResult,
    /// lazer: HitObject.MaximumJudgementOffset.
    max_offset: f64,
}

/// What the hit policy says about a click.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ClickAction {
    Hit,
    Shake,
    /// lazer: ClickAction.Ignore. Nothing is judged and nothing shakes.
    Ignore,
}

/// lazer: SpinnerSpinHistory.
#[derive(Clone, Debug, Default)]
struct SpinHistory {
    completed_spins: i32,
    total_accumulated_rotation: f32,
    total_accumulated_rotation_at_last_completion: f32,
    current_spin_max_rotation: f32,
}

impl SpinHistory {
    /// lazer: SpinnerSpinHistory.TotalRotation.
    fn total_rotation(&self) -> f32 {
        (360 * self.completed_spins) as f32 + self.current_spin_max_rotation
    }

    fn current_spin_rotation(&self) -> f32 {
        self.total_accumulated_rotation - self.total_accumulated_rotation_at_last_completion
    }

    /// lazer: SpinnerSpinHistory.ReportDelta, forward playback only (the judge never rewinds).
    fn report_delta(&mut self, delta: f32) {
        if delta == 0.0 {
            return;
        }

        self.total_accumulated_rotation += delta;
        self.current_spin_max_rotation = self.current_spin_max_rotation.max(self.current_spin_rotation().abs());

        while self.current_spin_max_rotation >= 360.0 {
            let direction = sign(self.current_spin_rotation());
            self.completed_spins += 1;
            self.total_accumulated_rotation_at_last_completion += direction * 360.0;
            self.current_spin_max_rotation = self.current_spin_rotation().abs();
        }
    }
}

/// Math.Sign for a float (0 for 0).
fn sign(v: f32) -> f32 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// Dynamic state of a slider. lazer: DrawableSlider + SliderInputManager.
#[derive(Clone, Debug)]
struct SliderDyn {
    /// Result of each nested object, parallel to `Slider::nested`. Index 0 is the head.
    nested: Vec<Option<Res>>,
    /// Next tick or repeat to visit. Zero keeps the full scan for nonstandard child order.
    next_part: usize,
    /// The clamped follow position throughout approach. Compute it from the actual path.
    at_start: Vec2,
    /// lazer: DrawableSliderHead.HitAction (set by the first press that reached the head, hit or not).
    head_action: Option<Btn>,
    /// Last drawable lifetime set when the head was judged. A later settings change
    /// doesn't alter a fade that has already started.
    head_expire: f64,
    /// lazer: SliderInputManager.Tracking.
    tracking: bool,
    /// lazer: SliderInputManager.timeToAcceptAnyKeyAfter.
    accept_any_after: Option<f64>,
    /// lazer: SliderInputManager.lastPressedActions.
    last_pressed: [bool; 2],
    /// lazer: `DrawableSlider.Tracking`, the bindable that copies `SliderInputManager.Tracking` at the start of the slider's update.
    bound_tracking: bool,
    /// lazer: SliderInputManager.screenSpaceMousePosition (in playfield units here).
    mouse: Option<Vec2>,
}

/// osu-core sorts the children by start time. Keep the original container scan
/// for hand-built or degenerate sliders that do not have this shape.
fn first_timed_part(s: &Slider) -> usize {
    use osu_core::NestedKind::{Head, Repeat, Tail, Tick};
    if let [head, middle @ .., tail] = s.nested.as_slice()
        && head.kind == Head && tail.kind == Tail
        && middle.iter().all(|n| matches!(n.kind, Tick | Repeat))
        && s.nested.is_sorted_by(|a, b| a.start_time <= b.start_time)
    {
        1
    } else {
        0
    }
}

/// Dynamic state of a spinner. lazer: DrawableSpinner + SpinnerRotationTracker.
#[derive(Clone, Debug)]
struct SpinnerDyn {
    /// lazer: SpinnerRotationTracker.mousePosition.
    mouse: Option<Vec2>,
    /// lazer: SpinnerRotationTracker.lastAngle.
    last_angle: Option<f32>,
    /// lazer: SpinnerRotationTracker.Tracking.
    tracking: bool,
    history: SpinHistory,
    /// lazer: DrawableSpinner.completedFullSpins.
    completed_full_spins: i32,
    ticks: Vec<Option<Res>>,
}

#[derive(Clone, Debug)]
struct Obj {
    phase: Phase,
    /// Result of the object itself (a circle's hit, a slider's own result, a spinner's result).
    res: Option<Res>,
    /// lazer: DrawableHitCircle.HitReceptor.HitAction.
    hit_action: Option<Btn>,
    /// lazer: `DrawableHitCircle.HitReceptor.ClosestPressPosition`: of the presses that reached this circle's (or slider head's)
    /// receptor while it could be hit, the one nearest its centre.
    closest_press: Option<Vec2>,
    /// Skipped by `seek` (or passed before the first frame): never played, never counted.
    skipped: bool,
    /// While `Time.Current` is before this, a judged hit circle or slider is still in lazer's list of alive objects
    /// (it fades out first) and still counts as a note-lock blocker (`check_hittable`). Negative infinity: not judged,
    /// or gone with its result.
    expire: f64,
    slider: Option<SliderDyn>,
    spinner: Option<SpinnerDyn>,
}

/// Read-only view of a spinner for drawing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SpinnerView {
    /// lazer: `OsuSpinnerJudgementResult.TotalRotation`, in degrees.
    pub total_rotation: f32,
    /// lazer: `DrawableSpinner.Progress` (0 to 1).
    pub progress: f32,
    /// lazer: `DrawableSpinner.progressUnclamped`: `progress` before the clamp, above 1 when spun past the required
    /// spins. The spinning sound's pitch uses it (`spinningSample.Frequency`, DrawableSpinner.Update).
    pub progress_unclamped: f32,
    /// lazer: `DrawableSpinner.completedFullSpins`.
    pub completed_spins: i32,
    /// lazer: `DrawableSpinner.CurrentBonusScore`: the bonus score the completed spins past `SpinsRequiredForBonus`
    /// have earned (each is a `LargeBonus` tick, 50), for display.
    pub bonus_score: i32,
    /// lazer: `DrawableSpinner.MaximumBonusScore`.
    pub max_bonus_score: i32,
    /// Whether the spinner is being spun right now.
    pub spinning: bool,
    /// Signed rotation of the cursor around the spinner centre since the start, in degrees (positive is
    /// clockwise on screen), scaled by the speed mods like the judged rotation. For drawing the disc.
    pub rotation: f32,
}

/// lazer: DrawableHitCircle.UpdateHitStateTransforms: a miss replaces the delayed fade.
/// Expire sets LifetimeEnd one millisecond after the last transform ends.
const HIT_FADE_MS: f64 = 800.0;

/// lazer: DrawableSlider.cs and DrawableSpinner.cs UpdateHitStateTransforms:
/// both expire after a 240 ms fade plus the final millisecond of the transform.
const FADE_ALIVE_AFTER_RESULT: f64 = 241.0;

/// lazer: FrameStabilityContainer.applyFrameStability `sixty_frame_time`.
const SIXTY_FRAME_TIME: f64 = 1000.0 / 60.0;

/// lazer: `sixty_frame_time * 1.2f` — the `1.2f` is a float, so the threshold is 20.000000794… ms, not exactly 20.
const FRAME_STABILITY_THRESHOLD: f64 = SIXTY_FRAME_TIME * (1.2f32 as f64);

/// The judge. See the module docs.
pub struct Judge {
    map: Arc<PlayableBeatmap>,
    /// Everything that changes while playing. A separate struct so that the map can be borrowed while it is mutated.
    st: State,
}

/// lazer: HitObjectContainer.AliveObjects orders by StartTime, preserving the
/// enumeration order of PooledDrawableWithLifetimeContainer.aliveDrawableMap
/// at a tie. Its Dictionary reuses the last freed slot first. Input receptors
/// and drawable updates use a different order, so keep their list separate.
struct PolicyOrder {
    ordered: Vec<usize>,
    slot: Vec<usize>,
    freed: Vec<usize>,
    next_expiry: f64,
}

impl PolicyOrder {
    fn update(&mut self, m: &PlayableBeatmap, objs: &[Obj], spawned: &[usize], now: f64) {
        // lazer: LifetimeEntryManager.Update adds entries before removing expired ones.
        if let Some(&first) = spawned.first() {
            let mut from = self.ordered.len();
            while from > 0 && m.objects[self.ordered[from - 1]].start_time == m.objects[first].start_time {
                from -= 1;
            }
            for &i in spawned {
                self.slot[i] = self.freed.pop().map_or(self.ordered.len(), |j| self.slot[j]);
                self.ordered.push(i);
            }
            for group in self.ordered[from..].chunk_by_mut(|a, b| m.objects[*a].start_time == m.objects[*b].start_time) {
                group.sort_unstable_by_key(|&i| self.slot[i]);
            }
        }

        // A top-level judgement schedules the first possible retirement.
        if now < self.next_expiry {
            return;
        }
        self.next_expiry = f64::INFINITY;
        // Entries expiring on one pass are released in spawn order, even in a tie.
        let old = self.freed.len();
        self.ordered.retain(|&i| {
            if objs[i].res.is_some() {
                if now >= objs[i].expire {
                    self.freed.push(i);
                    return false;
                }
                self.next_expiry = self.next_expiry.min(objs[i].expire);
            }
            true
        });
        self.freed[old..].sort_unstable();
    }
}

struct State {
    /// The hit circles and slider heads (object index, is a head) the hit policy told to shake (`ClickAction.Shake`) since the last
    /// `Judge::update`: lazer's `DrawableHitCircle.CheckForResult` calls `Shake()` for them.
    shakes: Vec<(usize, bool)>,
    objs: Vec<Obj>,
    /// How many objects the scan `Judge::all_judged` replaced would still find wanting: those with
    /// `skipped == false` and `res.is_none()`. Kept in step at every place either changes (the bulk
    /// reset in `reset`, a skip in `mark_skipped`, a top-level result in `set_result`), so
    /// `all_judged` is this counter reaching zero instead of a scan of `objs`. Nested results never
    /// move it: an object counted from its own result alone, even while a nested object of it is
    /// still pending (a slider under strict tracking can be judged before its head).
    unjudged: usize,
    /// Input and update order, by (start time, beatmap index).
    alive: Vec<usize>,
    /// A top-level result was applied or a judged object still needs another update.
    retire_pending: bool,
    /// Only maps with simultaneous objects need to track drawable slots through their fades.
    policy: Option<PolicyOrder>,
    /// Next object that has not been made alive yet.
    next_spawn: usize,
    /// A seek can skip objects outside the spawned prefix only if starts are out of order.
    starts_sorted: bool,
    /// `Time.Current` of the frame being processed (negative infinity before the first frame).
    now: f64,
    /// Last completed drawable update. Input runs before the next update, including live reports between passes.
    last_update: f64,
    hit_animations: bool,
    cursor: Vec2,
    have_cursor: bool,
    pressed: [bool; 2],
    score: ScoreState,
    health: HealthState,
    /// lazer: `GetTrueGameplayRate()`, the speed of the song now. Starts as the map's `mods.rate`.
    rate: f64,
    /// lazer: `DrawableRuleset.GameplayStartTime`, the first object's start time minus 2000 ms.
    gameplay_start: f64,
    /// Where the input comes from (see [`InputSource`]).
    src: InputSource,
    /// The keys the input source held at the last pass (lazer: the replay handler's own state, apart from keys the mods pressed).
    input_keys: [bool; 2],
    /// lazer: `Clock.ElapsedFrameTime` of the frame-stable clock: how far this pass moved time.
    elapsed: f64,
    relax: RelaxState,
    autopilot: AutopilotState,
    /// Alternate or Single Tap, when on.
    block: Option<BlockState>,
    /// Times of the presses Alternate or Single Tap blocked since the last `Judge::update` (the cursor flashes red for each).
    blocked: Vec<f64>,
    /// True while `hit_circle` applies the result of lazer's `DrawableHitCircle.CheckForResult`, the only place that sets `CursorPositionAtHit`
    /// (a result applied by `MissForcefully` has none).
    checking: bool,
}

impl Judge {
    /// The moments between which an object can be in the alive list when time is stepped like lazer does it: from
    /// `StartTime - TimePreempt` until its result (a circle: its miss window at the latest; a slider or spinner: its end;
    /// 20 ms of slack for the step).
    fn lifetime_bound(o: &HitObject) -> (f64, f64) {
        let start = o.start_time - o.time_preempt;
        let end = match &o.kind {
            HitObjectKind::Circle => o.end_time + MISS_WINDOW + 20.0,
            HitObjectKind::Slider(_) | HitObjectKind::Spinner(_) => o.end_time + 20.0,
        };
        (start, end)
    }
}

/// The largest number of objects that can be alive at the same moment, for a play that steps time like lazer does
/// (passes at most about 17 ms apart). Each object counts from `StartTime - TimePreempt` until the last moment it can
/// still be in the alive list.
fn max_alive(map: &PlayableBeatmap, with_fades: bool) -> usize {
    let mut events: Vec<(f64, i32)> = Vec::with_capacity(map.objects.len() * 2);

    for o in &map.objects {
        let (start, end) = Judge::lifetime_bound(o);
        events.push((start, 1));
        // Keep space for the longest fade and one more pass (spawn before release).
        events.push((end + if with_fades { HIT_FADE_MS + 21.0 } else { 0.0 }, -1));
    }

    // At the same time an object that starts counts before an object that ends.
    events.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));

    let (mut now, mut most) = (0i32, 0i32);
    for (_, d) in events {
        now += d;
        most = most.max(now);
    }

    most as usize
}

impl Judge {
    pub fn new(map: Arc<PlayableBeatmap>) -> Self {
        let mut objs = Vec::with_capacity(map.objects.len());
        let mut starts_sorted = true;
        let mut prev_start = f64::NEG_INFINITY;

        for o in &map.objects {
            starts_sorted &= prev_start <= o.start_time;
            prev_start = o.start_time;
            objs.push(Obj {
                phase: Phase::Waiting,
                res: None,
                hit_action: None,
                closest_press: None,
                skipped: false,
                expire: f64::NEG_INFINITY,
                slider: match &o.kind {
                    HitObjectKind::Slider(s) => Some(SliderDyn {
                        nested: vec![None; s.nested.len()],
                        next_part: first_timed_part(s),
                        at_start: s.curve_position_at(0.0),
                        head_action: None,
                    head_expire: f64::INFINITY,
                        tracking: false,
                        accept_any_after: None,
                        bound_tracking: false,
                        last_pressed: [false; 2],
                        mouse: None,
                    }),
                    _ => None,
                },
                spinner: match &o.kind {
                    HitObjectKind::Spinner(s) => Some(SpinnerDyn {
                        mouse: None,
                        last_angle: None,
                        tracking: false,
                        history: SpinHistory::default(),
                        completed_full_spins: 0,
                        ticks: vec![None; s.ticks.len()],
                    }),
                    _ => None,
                },
            });
        }

        // Room for the most objects that can be alive together, so that `update` never has to grow the list.
        let ties = map.objects.windows(2).any(|p| p[0].start_time == p[1].start_time);
        let capacity = max_alive(&map, ties);
        let alive = Vec::with_capacity(capacity);
        let policy = ties.then(|| PolicyOrder {
            ordered: Vec::with_capacity(capacity),
            slot: vec![0; objs.len()],
            freed: Vec::with_capacity(capacity),
            next_expiry: f64::INFINITY,
        });
        let score = ScoreState::with_setup(ScoreSetup::simulate(&map));
        let mut health = HealthState::new(&map);
        // lazer: OsuModTargetPractice.ApplyToHealthProcessor: it fails like Sudden Death
        if map.mods.target_practice.is_some() {
            health.set_conditions(crate::health::FailConditions { sudden_death: true, perfect: false, ..Default::default() });
        }
        let rate = map.mods.rate;
        let gameplay_start = map.objects.first().map_or(f64::NEG_INFINITY, |o| o.start_time - o.time_preempt.max(2000.0));

        let block = map.mods.assist.input_block.map(|kind| BlockState::new(kind, &map));
        // Nothing is judged or skipped yet, so every object counts against `all_judged`.
        let unjudged = objs.len();
        let st = State {
            shakes: Vec::with_capacity(64),
            objs,
            unjudged,
            alive,
            retire_pending: false,
            policy,
            next_spawn: 0,
            starts_sorted,
            now: f64::NEG_INFINITY,
            last_update: f64::NEG_INFINITY,
            hit_animations: true,
            cursor: Vec2::ZERO,
            have_cursor: false,
            pressed: [false; 2],
            score,
            health,
            rate,
            gameplay_start,
            src: InputSource::User,
            input_keys: [false; 2],
            elapsed: 0.0,
            relax: RelaxState::FRESH,
            autopilot: AutopilotState { frames: None, current: -1 },
            block,
            blocked: Vec::with_capacity(8),
            checking: false,
        };

        Judge { map, st }
    }

    /// lazer: DrawableHitCircle.UpdateHitStateTransforms. This visual setting also
    /// decides when a judged circle or slider head leaves the input queue.
    pub fn set_hit_animations(&mut self, enabled: bool) {
        self.st.hit_animations = enabled;
    }

    /// Tells the judge where the input comes from. The default is [`InputSource::User`]. See [`InputSource`] for what the input mods
    /// (Relax, Autopilot) do with each. Survives `reset` and `seek`.
    pub fn set_input_source(&mut self, src: InputSource) {
        self.st.src = src;
    }

    /// The cursor positions Autopilot follows: the frames of lazer's `OsuAutoGenerator` for this map and mods (time in map ms, position in
    /// playfield units). Needed when the map's mods have Autopilot on; the judge stops with a message without them.
    ///
    /// lazer: `OsuModAutopilot.ApplyToDrawableRuleset` (`new OsuAutoGenerator(...).Generate().Frames`).
    pub fn set_autopilot_frames(&mut self, frames: Vec<(f64, Vec2)>) {
        self.st.autopilot.frames = Some(frames.into());
    }

    /// Where the cursor is now: the position the last pass worked with. With Autopilot on this is the cursor to draw (the player's mouse
    /// does not move it).
    pub fn cursor(&self) -> Vec2 {
        self.st.cursor
    }

    /// The effective buttons after the last pass, including any Relax pressed: with Relax on and a user behind them the
    /// player's own keys are not in here, so this is what a replay of the play must hold (lazer's recorder sees the
    /// synthesized presses through the input manager: `ReplayRecorder.OnPressed`, `OsuModRelax.PressHandler`).
    pub fn pressed_buttons(&self) -> [bool; 2] {
        self.st.pressed
    }

    /// The times of the presses Alternate or Single Tap blocked in the last `update` or `update_stepped` (lazer flashes the cursor red
    /// for each: `ruleset.Cursor.FlashColour(Colour4.Red, 1000, Easing.OutQuint)`).
    pub fn blocked_presses(&self) -> &[f64] {
        &self.st.blocked
    }

    pub fn map(&self) -> &Arc<PlayableBeatmap> {
        &self.map
    }

    /// The hit circles and slider heads (object index, is a head) that shook in the last `update` or `update_stepped`: a click the hit
    /// policy answered with `ClickAction.Shake` (too early, or note-locked behind an earlier object).
    pub fn shakes(&self) -> &[(usize, bool)] {
        &self.st.shakes
    }

    pub fn score(&self) -> &ScoreState {
        &self.st.score
    }

    /// What the score processor worked out before the first note: the score multiplier of the mods and the
    /// totals of a perfect play.
    pub fn score_setup(&self) -> &ScoreSetup {
        self.st.score.setup()
    }

    /// lazer: `HealthProcessor.Health` now (0..=1): full at the start, draining with time, changed by every result.
    pub fn health(&self) -> f64 {
        self.st.health.value()
    }

    /// What the health processor worked out before the first note: the drain rate, the no-drain periods, ...
    pub fn health_setup(&self) -> &HealthSetup {
        self.st.health.setup()
    }

    /// The first moment health reached lazer's fail condition without an Easy extra life refilling it (checked at
    /// every result except bonus results and `IgnoreHit`), if it has: the judgement that did it and the time of its
    /// pass. Failing is not enforced unless [`Judge::set_enforce_fail`] says so; the play goes on and this keeps the
    /// first moment.
    pub fn would_have_failed(&self) -> Option<FailInfo> {
        self.st.health.would_fail()
    }

    /// Whether the play has failed because failing is enforced (see [`Judge::set_enforce_fail`]).
    pub fn is_failed(&self) -> bool {
        self.st.health.is_failed()
    }

    /// With `true`, reaching the fail condition freezes score and health: later results are still raised but change
    /// neither (lazer: `HasFailed`, `FailedAtJudgement`). Off by default. Survives `reset` and `seek`.
    /// With the Easy mod, the extra lives (see [`Judge::set_extra_lives`]) are spent first, even with No Fail: those
    /// moments are no fail; once they are gone No Fail still keeps the play from failing.
    pub fn set_enforce_fail(&mut self, enforce: bool) {
        self.st.health.set_enforce_fail(enforce);
    }

    /// The fail conditions of Sudden Death and Perfect (lazer: `HealthProcessor.FailConditions`); they count like an empty health bar.
    /// Survives `reset` and `seek`.
    pub fn set_fail_conditions(&mut self, c: crate::health::FailConditions) {
        self.st.health.set_conditions(c);
    }

    /// lazer: `ModEasyWithExtraLives.Retries`: how many times reaching the fail condition refills health to the maximum
    /// instead of failing. Starts as 2 with the Easy mod and 0 without. Survives `reset` and `seek`, which restore it
    /// (a fresh play has all its lives again).
    pub fn set_extra_lives(&mut self, lives: u32) {
        self.st.health.set_extra_lives(lives);
    }

    /// Extra lives left in this play.
    pub fn extra_lives_left(&self) -> u32 {
        self.st.health.extra_lives_left()
    }

    /// The speed of the song now, as lazer's `GetTrueGameplayRate()` sees it (the aggregate frequency and tempo of the
    /// speed mods): 1.5 for Double Time. Starts as the map's `mods.rate`.
    pub fn rate(&self) -> f64 {
        self.st.rate
    }

    /// Tells the judge the speed of the song changed (the practice speed keys). lazer scales a spinner's rotation by
    /// this rate (`SpinnerRotationTracker.AddRotation`) and stamps it on every result (`JudgementResult.GameplayRate`,
    /// [`Judgement::gameplay_rate`]); nothing else in the rules depends on it: times are in map ms and the hit windows
    /// are in map ms. Takes effect from the next [`Judge::update`]. Survives `reset` and `seek`.
    ///
    /// The score multiplier is not touched: lazer fixes it from the mods before the first note.
    ///
    /// # Panics
    /// If `rate` is not a finite number. Only its size counts (lazer uses `Math.Abs(rate)`).
    pub fn set_rate(&mut self, rate: f64) {
        assert!(rate.is_finite(), "set_rate: the rate must be a finite number, got {rate}");
        self.st.rate = rate.abs();
    }

    /// `Time.Current` of the last frame, in map ms (negative infinity before the first frame).
    pub fn now(&self) -> f64 {
        self.st.now
    }

    /// Instant restart: the state of a fresh judge, with no key held (the rate and the enforce-fail switch are kept).
    /// Use [`Judge::reset_holding`] when a key may be down.
    pub fn reset(&mut self) {
        self.st.reset();
    }

    /// [`Judge::reset`] for a player whose keys are down at that moment. lazer carries only releases over a restart
    /// (osu-framework `PassThroughInputManager.syncReleasedInputs`): a key still held at the new start is not a new
    /// press. It creates no press and does not hit what is under the cursor; it counts as pressed (a held key is
    /// "already down", slider tracking and spinner spinning use it) until it is released and pressed again.
    /// [`Judge::reset`] is this with nothing held, which is right when the keys are known to be up.
    pub fn reset_holding(&mut self, left: bool, right: bool) {
        self.st.reset();
        self.st.pressed = [left, right];
    }

    /// Practice: jump to `time`. Objects that start before `time` count as not played: they raise no
    /// judgements and are not counted. Everything else starts fresh.
    pub fn seek(&mut self, time: f64) {
        self.st.reset();
        self.st.seek(&self.map, time);
    }

    /// [`Judge::seek`] with keys held at the jump, which stay "already pressed" like in [`Judge::reset_holding`].
    pub fn seek_holding(&mut self, time: f64, left: bool, right: bool) {
        self.reset_holding(left, right);
        self.st.seek(&self.map, time);
    }

    /// Whether every object has been judged or skipped. An object is judged when its own result is
    /// in: nested results (a slider's head, ticks and tail, a spinner's ticks) do not count on
    /// their own. This is the counter `State::unjudged` maintains, where the scan it replaced
    /// (`skipped || res.is_some()` per object) recomputed the same thing every call.
    pub fn all_judged(&self) -> bool {
        self.st.unjudged == 0
    }

    /// Result of the object itself, with `Time.Current` when it was applied.
    pub fn object_result(&self, index: usize) -> Option<(HitResult, f64)> {
        self.st.objs[index].res.map(|r| (r.ty, r.raw))
    }

    /// Result of nested object `k` of a slider (index into `Slider::nested`).
    pub fn slider_nested_result(&self, index: usize, k: usize) -> Option<(HitResult, f64)> {
        self.st.objs[index].slider.as_ref()?.nested.get(k).copied().flatten().map(|r| (r.ty, r.raw))
    }

    /// Result of tick `k` of a spinner (index into `Spinner::ticks`).
    pub fn spinner_tick_result(&self, index: usize, k: usize) -> Option<(HitResult, f64)> {
        self.st.objs[index].spinner.as_ref()?.ticks.get(k).copied().flatten().map(|r| (r.ty, r.raw))
    }

    pub fn is_alive(&self, index: usize) -> bool {
        self.st.objs[index].phase == Phase::Alive
    }

    /// Whether object `index` holds a drawable in lazer's `HitObjectContainer`: alive, and not yet gone after its result
    /// (a judged slider stays until its fade-out ends). The pooled drawable of a slider is rented while this is true.
    pub fn holds_drawable(&self, index: usize) -> bool {
        let o = &self.st.objs[index];
        o.phase == Phase::Alive && (o.res.is_none() || self.st.now < o.expire)
    }

    pub fn is_skipped(&self, index: usize) -> bool {
        self.st.objs[index].skipped
    }

    /// Whether a slider is being tracked (lazer: `SliderInputManager.Tracking`). `None` for other objects.
    pub fn slider_tracking(&self, index: usize) -> Option<bool> {
        self.st.objs[index].slider.as_ref().map(|s| s.tracking)
    }

    /// Next time a held cursor can decide a tick, repeat or tail. The event-time
    /// client can reach it between draws, before changing position or releasing.
    /// lazer: SliderInputManager.cs SliderInputManager.TryJudgeNestedObject
    pub fn next_slider_sample(&self) -> Option<f64> {
        if self.st.pressed == [false; 2] {
            return None;
        }
        let now = self.st.now;
        let mut next = f64::INFINITY;
        for &i in &self.st.alive {
            let Some(d) = &self.st.objs[i].slider else { continue };
            if d.nested[0].is_none() {
                continue;
            }
            let HitObjectKind::Slider(s) = &self.map.objects[i].kind else { continue };
            // On an ordered slider only the next unjudged part matters. The tail
            // cannot use its early window while a tick or repeat is still due.
            for k in d.next_part.max(1)..s.nested.len() {
                if d.nested[k].is_some() {
                    continue;
                }
                let n = &s.nested[k];
                let opening = n.start_time + TAIL_LENIENCY;
                let at = if n.kind == osu_core::NestedKind::Tail && opening > now { opening } else { n.start_time };
                if at > now {
                    next = next.min(at);
                    if d.next_part != 0 {
                        break;
                    }
                }
            }
        }
        next.is_finite().then_some(next)
    }

    /// Rotation and progress of a spinner. `None` for other objects.
    pub fn spinner_view(&self, index: usize) -> Option<SpinnerView> {
        let o = &self.st.objs[index];
        let s = o.spinner.as_ref()?;
        let HitObjectKind::Spinner(sp) = &self.map.objects[index].kind else { return None };
        // lazer: DrawableSpinner.score_per_tick = OsuScoreProcessor.GetBaseScoreForResult(LargeBonus).
        let score_per_tick = HitResult::LargeBonus.base_score() as i32;
        Some(SpinnerView {
            total_rotation: s.history.total_rotation(),
            progress: spinner_progress(s.history.total_rotation(), sp.spins_required),
            progress_unclamped: spinner_progress_unclamped(s.history.total_rotation(), sp.spins_required),
            completed_spins: s.completed_full_spins,
            // lazer: DrawableSpinner.CurrentBonusScore and MaximumBonusScore.
            bonus_score: score_per_tick * (s.completed_full_spins - sp.spins_required_for_bonus()).clamp(0, sp.maximum_bonus_spins.max(0)),
            max_bonus_score: score_per_tick * sp.maximum_bonus_spins,
            spinning: s.tracking,
            rotation: s.history.total_accumulated_rotation,
        })
    }

    /// Advances to `time` (map ms) with this input state and appends the judgements raised to `out`.
    ///
    /// One call is one lazer frame, so `time` must not run ahead of the last call by more than lazer's frame stability
    /// allows (about 17 ms, see [`Judge::update_stepped`]); a game loop whose frames can be longer than that, or whose
    /// song runs faster than 1x, calls [`Judge::update_stepped`] instead. A time earlier than the previous call is
    /// treated as the previous time.
    ///
    /// A jump past objects does not lose them: every object whose time has come is made alive and judged by this and
    /// the next calls, with the offsets of a pass at `time` (not what lazer would have said step by step).
    /// Does not allocate once `out` has room and the stepping stayed within lazer's frame stability.
    pub fn update(&mut self, time: f64, cursor: Vec2, left: bool, right: bool, out: &mut Vec<Judgement>) {
        self.st.shakes.clear();
        self.st.blocked.clear();
        let m: &PlayableBeatmap = &self.map;
        self.st.update(m, time, cursor, left, right, out);
    }

    /// Deliver one live report at the last completed gameplay clock. Call after the first
    /// update, then advance the clock once for the whole batch with [`Self::update_stepped`].
    /// A press can judge a head immediately. Slider holds, spinners and drain wait for the update.
    /// lazer: InputManager.Update, DrawableHitObject.UpdateResult, SliderInputManager.Update.
    pub fn apply_live_input(&mut self, cursor: Vec2, left: bool, right: bool, out: &mut Vec<Judgement>) {
        assert!(self.st.now.is_finite(), "live input requires a completed gameplay update");
        self.st.shakes.clear();
        self.st.blocked.clear();
        self.st.apply_input(&self.map, cursor, left, right, out);
    }

    /// Advances to `time` the way lazer's `FrameStabilityContainer.UpdateSubTree` does, and returns the number of
    /// passes it ran.
    ///
    /// lazer never lets the gameplay clock jump: when the reference clock (the music) is more than 1.2 sixtieths of a
    /// second ahead of the frame-stable clock, the frame-stable clock moves by one sixtieth (16.67 ms) and the whole
    /// playfield runs again, repeating until it has caught up (`applyFrameStability`, and the `RequiresCatchUp` loop of
    /// `UpdateSubTree`). So a stall of the game loop (dragging the window, a hitch) with the music running on produces
    /// many passes, and every object that passed in the stall is judged on its own pass, in order, with lazer's own
    /// offsets and health effects. The same applies to a song faster than 1x, whose steps per frame are longer
    /// than 20 ms at low frame rates.
    ///
    /// The cursor and the buttons are the ones at `time`; they are held for every step (a press that began and ended
    /// inside a stall is lost, as input events would be coalesced). The first call after construction, `reset` or a
    /// jump back is a single pass straight to `time` (lazer's first consumption). Before the first object's gameplay
    /// start (`start - 2000 ms`) the clock goes there in one pass (lazer: `GameplayStartTime`).
    /// lazer: FrameStabilityContainer.updateClock / applyFrameStability. lazer also stops the catch-up loop after 10 ms
    /// of real time and goes on in the next host frame; here it always finishes, which gives the same judgements.
    pub fn update_stepped(&mut self, time: f64, cursor: Vec2, left: bool, right: bool, out: &mut Vec<Judgement>) -> usize {
        self.update_stepped_with(time, cursor, left, right, out, |_, _, _| {})
    }

    /// Observes each applied pass and the judgements it just raised.
    pub fn update_stepped_with(&mut self, time: f64, cursor: Vec2, left: bool, right: bool, out: &mut Vec<Judgement>, mut on_pass: impl FnMut(&Self, f64, &[Judgement])) -> usize {
        self.st.shakes.clear();
        self.st.blocked.clear();
        let mut passes = 0;

        loop {
            let manual = self.st.now;
            let mut proposed = time;

            if manual.is_finite() && time > manual {
                if manual < self.st.gameplay_start {
                    proposed = self.st.gameplay_start.min(proposed);
                } else if (manual - proposed).abs() > FRAME_STABILITY_THRESHOLD {
                    proposed = proposed.min(manual + SIXTY_FRAME_TIME);
                }
            }

            let first_result = out.len();
            self.st.update(&self.map, proposed, cursor, left, right, out);
            on_pass(self, proposed, &out[first_result..]);
            passes += 1;

            // Done on arrival, and on anything that did not move forward (a time in the past runs one pass at the old time).
            if proposed >= time || self.st.now <= manual {
                return passes;
            }
        }
    }
}

impl State {
    fn reset(&mut self) {
        // On a sorted map only the spawned prefix can have been judged or skipped.
        // Unsorted maps can have scattered skips after a seek, so clear those in full.
        let upto = if self.starts_sorted { self.next_spawn } else { self.objs.len() };
        for o in &mut self.objs[..upto] {
            o.phase = Phase::Waiting;
            o.res = None;
            o.hit_action = None;
            o.closest_press = None;
            o.skipped = false;
            o.expire = f64::NEG_INFINITY;

            if let Some(s) = &mut o.slider {
                s.nested.iter_mut().for_each(|r| *r = None);
                s.next_part = s.next_part.min(1);
                s.head_action = None;
                s.head_expire = f64::INFINITY;
                s.tracking = false;
                s.accept_any_after = None;
                s.bound_tracking = false;
                s.last_pressed = [false; 2];
                s.mouse = None;
            }

            if let Some(s) = &mut o.spinner {
                s.mouse = None;
                s.last_angle = None;
                s.tracking = false;
                s.history = SpinHistory::default();
                s.completed_full_spins = 0;
                s.ticks.iter_mut().for_each(|r| *r = None);
            }
        }

        // Nothing is judged or skipped after a reset.
        self.unjudged = self.objs.len();
        self.alive.clear();
        self.retire_pending = false;
        if let Some(order) = &mut self.policy {
            order.ordered.clear();
            order.freed.clear();
            order.next_expiry = f64::INFINITY;
        }
        self.next_spawn = 0;
        self.now = f64::NEG_INFINITY;
        self.last_update = f64::NEG_INFINITY;
        self.cursor = Vec2::ZERO;
        self.have_cursor = false;
        self.pressed = [false; 2];
        self.score = ScoreState::with_setup(*self.score.setup());
        self.health.reset();
        self.input_keys = [false; 2];
        self.elapsed = 0.0;
        self.relax = RelaxState::FRESH;
        self.autopilot.current = -1;
        self.blocked.clear();

        if let Some(b) = &mut self.block {
            b.reset();
        }
    }

    /// Marks object `i` skipped: it counts as done from now on, so it stops counting against
    /// `all_judged` -- unless it already did not (already judged, or already skipped), in which
    /// case the old scan's `skipped || res.is_some()` was already true for it and nothing changes.
    fn mark_skipped(&mut self, i: usize) {
        let obj = &mut self.objs[i];
        let was_unjudged = !obj.skipped && obj.res.is_none();
        obj.phase = Phase::Done;
        obj.skipped = true;

        if was_unjudged {
            self.unjudged -= 1;
        }
    }

    fn seek(&mut self, m: &PlayableBeatmap, time: f64) {
        if self.starts_sorted {
            let past = m.objects.partition_point(|o| o.start_time < time);
            for i in 0..past {
                self.mark_skipped(i);
            }
            self.next_spawn = past;
        } else {
            for (i, o) in m.objects.iter().enumerate() {
                if o.start_time < time {
                    self.mark_skipped(i);
                }
            }
        }

        self.now = time;
        self.last_update = time;
        // Input runs before spawning on the next pass. Finish the seek with the visible
        // objects ready so a press exactly at A can hit, even with no loop lead-in.
        // This also advances past any skipped objects, without generating input or results.
        self.lifetime_phase(m, time);
    }

    fn update(&mut self, m: &PlayableBeatmap, time: f64, cursor: Vec2, left: bool, right: bool, out: &mut Vec<Judgement>) {
        let previous = self.now;

        if time > self.now {
            self.now = time;
        }

        // lazer: `Clock.ElapsedFrameTime` of the frame-stable clock (Spun Out's rotation).
        self.elapsed = if previous.is_finite() { self.now - previous } else { 0.0 };

        // The health processor is a frame-stable component, updated before the playfield's input and objects.
        // lazer: DrainingHealthProcessor.Update.
        self.health.drain(previous, self.now);

        // 1. Input phase.
        self.apply_input(m, cursor, left, right, out);

        // 1b. The mods that update with the playfield (`IUpdatableByPlayfield`: `Playfield.Update`, before the hit objects' lifetimes).
        self.mod_updates(m, previous, out);

        // 2. Lifetime phase.
        self.lifetime_phase(m, previous);

        // 3. Update phase: latest start time first.
        let mut pos = self.alive.len();
        while pos > 0 {
            pos -= 1;
            let i = self.alive[pos];
            if self.objs[i].phase != Phase::Alive {
                continue;
            }

            match &m.objects[i].kind {
                HitObjectKind::Circle => self.check_circle(m, i, out),
                HitObjectKind::Slider(s) => self.update_slider(m, i, s, out),
                HitObjectKind::Spinner(_) => self.update_spinner(m, i, out),
            }
        }

        // Classic checks the head's presence on the preceding update, even
        // when no top-level result changed and there is nothing to retire.
        self.last_update = self.now;

        // Skipped objects never enter this list. Without a top-level judgement
        // since the last cleanup, every entry would stay alive.
        if !self.retire_pending {
            return;
        }
        self.retire_pending = false;
        // Keep judged objects only while a mod or nested object still observes them. Note lock
        // checks the separate expiry time even after removal from this update list.
        let relax = self.relax_presses(m);
        let objs = &self.objs;
        self.alive.retain(|&i| {
            let o = &objs[i];
            if o.phase != Phase::Alive {
                return false;
            }
            let Some(result) = o.res else { return true };
            // lazer: OsuModRelax.Update skips hits, but a forced miss can still trigger
            // a hover press. DrawableHitCircle.UpdateHitStateTransforms fades misses over
            // 100 ms. Hover on the next pass uses the previous drawable's presence.
            if relax && !result.ty.is_hit() && matches!(m.objects[i].kind, HitObjectKind::Circle) {
                let visible = self.now - result.raw <= MISS_FADE_MS && self.now - m.objects[i].start_time <= Self::windows(&m.objects[i]).meh;
                self.retire_pending |= visible;
                return visible;
            }
            // (Strict Tracking can judge a slider before its head: the missed tail ends it, and the head still gets its own result
            // once its window is over, so such a slider stays until every nested object has one.)
            // lazer: SliderInputManager.updateTracking clears the hold on the first pass after both
            // the end and the final judgement. Retiring it at judgement leaves Tracking true forever.
            let keep = o.slider.as_ref().is_some_and(|s| s.tracking || s.nested.iter().any(|r| r.is_none()));
            self.retire_pending |= keep;
            keep
        });
    }

    // ---------------------------------------------------------------------------------------------
    // Input phase
    // ---------------------------------------------------------------------------------------------

    /// Whether Relax presses the keys: lazer's `OsuModRelax.Update` does nothing when a replay of lazer's own holds the keys.
    fn relax_presses(&self, m: &PlayableBeatmap) -> bool {
        m.mods.assist.relax && self.src != InputSource::Replay
    }

    fn apply_input(&mut self, m: &PlayableBeatmap, cursor: Vec2, left: bool, right: bool, out: &mut Vec<Judgement>) {
        // lazer: OsuModAutopilot sets `AllowUserCursorMovement = false`: only the mod moves the user's cursor.
        let cursor = if m.mods.assist.autopilot && self.src == InputSource::User {
            if self.have_cursor { self.cursor } else { Vec2::ZERO }
        } else {
            cursor
        };
        let moved = !self.have_cursor || cursor != self.cursor;
        self.cursor = cursor;
        self.have_cursor = true;

        // lazer: the mouse move reaches SliderInputManager (IRequireHighFrequencyMousePosition: every frame) and
        // SpinnerRotationTracker (only when the cursor moved) of the alive objects before the keys are handled.
        // lazer: OsuModSpunOut sets `HandleUserInput = false`, which stops positional input reaching the spinner.
        let spun_out = m.mods.assist.spun_out;
        for &i in &self.alive {
            let o = &mut self.objs[i];

            if let Some(s) = &mut o.slider {
                s.mouse = Some(self.cursor);
            }

            if moved && !spun_out && let Some(s) = &mut o.spinner {
                s.mouse = Some(self.cursor);
            }
        }

        let relax = self.relax_presses(m);
        let new = [left, right];

        // lazer: OsuModRelax.ApplyToPlayer: without a replay `AllowGameplayInputs = false`, the player's keys do nothing.
        if relax && self.src == InputSource::User {
            return;
        }

        // The keys that changed: against what is pressed, or with Relax on, against the keys the input source held (Relax's own
        // presses are not the source's to release).
        let before = if relax { self.input_keys } else { self.pressed };
        self.input_keys = new;

        // lazer: ReplayState.Apply: releases first, then presses (left before right).
        for b in [Btn::Left, Btn::Right] {
            if before[b.index()] && !new[b.index()] {
                self.pressed[b.index()] = false;
            }
        }

        for b in [Btn::Left, Btn::Right] {
            if !before[b.index()] && new[b.index()] {
                self.pressed[b.index()] = true;
                self.press_through_blocking(m, b, out);
            }
        }
    }

    /// A press of the player's key. lazer: `InputBlockingMod.InputInterceptor.OnPressed` is first in line and swallows a press the mod
    /// does not accept: it never reaches the hit receptors (the key still counts as held, for sliders and spinners).
    fn press_through_blocking(&mut self, m: &PlayableBeatmap, btn: Btn, out: &mut Vec<Judgement>) {
        if let Some(block) = &mut self.block
            && !block.accepts(btn.index(), self.now)
        {
            // the app flashes the cursor red from `blocked_presses` (`LazerField::flash_cursor`; lazer: `ruleset.Cursor.FlashColour(Red, 1000, OutQuint)`)
            self.blocked.push(self.now);
            return;
        }

        self.press(m, btn, out);
    }

    // ---------------------------------------------------------------------------------------------
    // Mods that update with the playfield
    // ---------------------------------------------------------------------------------------------

    fn mod_updates(&mut self, m: &PlayableBeatmap, previous: f64, out: &mut Vec<Judgement>) {
        if self.relax_presses(m) {
            self.relax_update(m, previous, out);
        }

        if m.mods.assist.autopilot {
            self.autopilot_update();
        }

        let now = self.now;

        if let Some(block) = &mut self.block {
            block.update(now);
        }
    }

    /// lazer: OsuModRelax.Update.
    fn relax_update(&mut self, m: &PlayableBeatmap, previous: f64, out: &mut Vec<Judgement>) {
        let time = self.now;
        let mut requires_hold = false;
        let mut requires_hit = false;

        // The alive objects, earliest first. A missed object may still be in its window.
        for k in 0..self.alive.len() {
            let i = self.alive[k];
            let o = &m.objects[i];

            // we are not yet close enough to the object.
            if time < o.start_time - RELAX_LENIENCY {
                break;
            }

            let has_duration = !matches!(o.kind, HitObjectKind::Circle);

            // already hit or beyond the hittable end time.
            if self.objs[i].res.is_some_and(|r| r.ty.is_hit()) || (has_duration && time > o.end_time) {
                continue;
            }

            match &o.kind {
                HitObjectKind::Circle => requires_hit |= self.relax_hovers_and_can_be_hit(o, m),
                HitObjectKind::Slider(s) => {
                    // Handles cases like "2B" beatmaps, where sliders may be overlapping and simply holding is not enough.
                    // The parent slider can remain alive after a missed head has faded.
                    // Only the still-hoverable head can request another alternating press.
                    let head = self.objs[i].slider.as_ref().expect("slider").nested[0];
                    if head.is_none_or(|r| !r.ty.is_hit() && previous - r.raw <= MISS_FADE_MS) {
                        requires_hit |= self.relax_hovers_and_can_be_hit(o, m);
                    }

                    // lazer: OsuModRelax.Update reads DrawableSlider.Tracking.Value, which
                    // the parent copied before the previous SliderInputManager.Update.
                    let tracking = self.objs[i].slider.as_ref().expect("slider").bound_tracking;
                    requires_hold |= self.is_mouse_in_follow_area(m, i, s, tracking);
                }
                HitObjectKind::Spinner(sp) => requires_hold |= sp.spins_required > 0,
            }
        }

        if requires_hit {
            self.relax_change_state(m, false, out);
            self.relax_change_state(m, true, out);
        }

        if requires_hold {
            self.relax_change_state(m, true, out);
        } else if self.relax.down && time - self.relax.last_change > KEY_UP_DELAY {
            self.relax_change_state(m, false, out);
        }
    }

    /// lazer: OsuModRelax.handleHitCircle: `circle.HitArea.IsHovered` and `HitWindows.CanBeHit(time - StartTime)`.
    fn relax_hovers_and_can_be_hit(&self, o: &HitObject, m: &PlayableBeatmap) -> bool {
        hit_test(self.cursor, o.stacked_position(), receptor_radius(o, m.mods.target_practice.is_some(), self.now)) && self.now - o.start_time <= Self::windows(o).meh
    }

    /// lazer: OsuModRelax.changeState. The key alternates: the first press is the right button (`wasLeft` starts false and the press
    /// is `wasLeft ? Left : Right`).
    fn relax_change_state(&mut self, m: &PlayableBeatmap, down: bool, out: &mut Vec<Judgement>) {
        if self.relax.down == down {
            return;
        }

        self.relax.down = down;
        self.relax.last_change = self.now;

        if down {
            let b = if self.relax.was_left { Btn::Left } else { Btn::Right };
            self.relax.was_left = !self.relax.was_left;
            self.pressed[b.index()] = true;
            self.press(m, b, out);
        } else {
            // lazer: HandleRelease: `wasLeft` was flipped at the press, so this is the key that was pressed.
            let b = if self.relax.was_left { Btn::Right } else { Btn::Left };
            self.pressed[b.index()] = false;
        }
    }

    /// lazer: OsuModAutopilot.Update: one step of the generated frames per pass, to the one nearest to the time.
    fn autopilot_update(&mut self) {
        let frames = Arc::clone(
            self.autopilot
                .frames
                .as_ref()
                .expect("Autopilot needs the frames of lazer's OsuAutoGenerator: call Judge::set_autopilot_frames before the first update"),
        );

        if self.autopilot.current == frames.len() as isize - 1 {
            return;
        }

        let time = self.now;
        let current = self.autopilot.current;

        // Very naive implementation of autopilot based on proximity to replay frames.
        // Special case for the first frame is required to ensure the mouse is in a sane position until the actual time of the first frame is hit.
        if current < 0 || (frames[(current + 1) as usize].0 - time).abs() <= (frames[current as usize].0 - time).abs() {
            self.autopilot.current += 1;
            let pos = frames[self.autopilot.current as usize].1;
            let moved = pos != self.cursor;
            self.cursor = pos;

            // The mouse move reaches the alive objects' input handlers at once.
            for &i in &self.alive {
                let o = &mut self.objs[i];

                if let Some(s) = &mut o.slider {
                    s.mouse = Some(pos);
                }

                if moved && let Some(s) = &mut o.spinner {
                    s.mouse = Some(pos);
                }
            }
        }
    }

    /// A press reaches the hit receptors of the alive hit circles and slider heads, earliest first, and the first
    /// one that can be hit and is under the cursor takes it.
    ///
    /// lazer: DrawableHitCircle.HitReceptor.OnPressed.
    fn press(&mut self, m: &PlayableBeatmap, btn: Btn, out: &mut Vec<Judgement>) {
        let mut pos = 0;
        while pos < self.alive.len() {
            let i = self.alive[pos];
            pos += 1;

            if self.objs[i].phase != Phase::Alive {
                continue;
            }

            let o = &m.objects[i];

            let target = match &o.kind {
                HitObjectKind::Circle => Tgt::Top(i),
                HitObjectKind::Slider(_) => Tgt::Nest(i, 0),
                HitObjectKind::Spinner(_) => continue,
            };

            // CanBeHit: !AllJudged. A head or circle has no nested objects, so this is "not judged".
            // lazer: OsuModClassic.blockInputToObjectsUnderSliderHead keeps a judged head clickable
            // until its slider is judged, but only while the head is still in the input queue.
            let can_be_hit = match target {
                Tgt::Nest(i, _) if classic_note_lock(m) => {
                    // Input observes the drawable's presence at the last completed update.
                    self.objs[i].res.is_none() && self.last_update < self.objs[i].slider.as_ref().expect("slider").head_expire
                }
                _ => self.result_of(target).is_none(),
            };

            if !can_be_hit {
                continue;
            }

            // lazer: HitReceptor.OnPressed records the press nearest the centre before it asks whether the receptor is hovered.
            let centre = o.stacked_position();
            let slot = &mut self.objs[i].closest_press;
            if slot.is_none_or(|old| (self.cursor - centre).length_squared() < (old - centre).length_squared()) {
                *slot = Some(self.cursor);
            }

            if !hit_test(self.cursor, o.stacked_position(), receptor_radius(o, m.mods.target_practice.is_some(), self.now)) {
                continue;
            }

            // lazer: Hit(); HitAction ??= e.Action; return true.
            self.hit_circle(m, target, true, out);

            match target {
                Tgt::Top(i) => self.objs[i].hit_action = self.objs[i].hit_action.or(Some(btn)),
                Tgt::Nest(i, _) => {
                    let s = self.objs[i].slider.as_mut().expect("slider");
                    s.head_action = s.head_action.or(Some(btn));
                }
                Tgt::Tick(..) => unreachable!(),
            }

            return;
        }
    }

    // ---------------------------------------------------------------------------------------------
    // Lifetime phase
    // ---------------------------------------------------------------------------------------------

    /// lazer: OsuPlayfield.OsuHitObjectLifetimeEntry: `LifetimeStart = StartTime - TimePreempt` and
    /// `LifetimeEnd = GetEndTime() + HitWindows.WindowFor(Miss)` (zero for sliders and spinners, whose windows are empty).
    fn lifetime(o: &HitObject) -> (f64, f64) {
        let end = match &o.kind {
            HitObjectKind::Circle => o.end_time + MISS_WINDOW,
            _ => o.end_time,
        };
        (o.start_time - o.time_preempt, end)
    }

    fn lifetime_phase(&mut self, m: &PlayableBeatmap, previous: f64) {
        // lazer: an object that is alive is NOT killed by time. `OsuHitObjectLifetimeEntry` sets
        // `LifetimeEnd = end + miss window`, but applying the entry to a drawable runs
        // `DrawableHitObject.UpdateState(Idle)`, which sets `LifetimeEnd = double.MaxValue` and leaves it there
        // while the object is idle (it has hit windows). It dies only after it is judged, when its fade-out
        // ends. So an unjudged object keeps being updated, and every pass sees the input of that pass.

        // Spawn.
        let old = self.alive.len();
        while self.next_spawn < self.objs.len() {
            let i = self.next_spawn;

            if self.objs[i].phase != Phase::Waiting {
                self.next_spawn += 1;
                continue;
            }

            let (ls, le) = Self::lifetime(&m.objects[i]);

            if ls > self.now {
                break;
            }

            self.next_spawn += 1;

            if le <= self.now && previous == f64::NEG_INFINITY {
                // The first frame, and its time is already past this object's whole lifetime: lazer's lifetime manager
                // never makes it alive, so it is never judged. Nothing was played of it, like an object skipped by a seek.
                self.mark_skipped(i);
                continue;
            }

            // Otherwise the object is made alive, even when time has already run past its window (a long gap
            // between two frames): lazer never jumps (see `Judge::update_stepped`), so an object is alive from
            // `StartTime - TimePreempt` and is judged by the update phase when its window has passed.
            self.objs[i].phase = Phase::Alive;
            self.alive.push(i);
        }
        if let Some(order) = &mut self.policy {
            order.update(m, &self.objs, &self.alive[old..], self.now);
        }
    }

    // ---------------------------------------------------------------------------------------------
    // Hit circles and slider heads
    // ---------------------------------------------------------------------------------------------

    /// lazer: OsuHitWindows via HitObject.HitWindows. Slider heads use the slider's windows.
    fn windows(o: &HitObject) -> osu_core::HitWindows {
        o.hit_windows.expect("circle or slider head has hit windows")
    }

    /// lazer: HitWindows.ResultFor. `None` when the offset is outside even the miss window.
    fn result_for(o: &HitObject, offset: f64) -> Option<HitResult> {
        let w = Self::windows(o);
        let t = offset.abs();

        if t <= w.great {
            Some(HitResult::Great)
        } else if t <= w.ok {
            Some(HitResult::Ok)
        } else if t <= w.meh {
            Some(HitResult::Meh)
        } else if t <= w.miss {
            Some(HitResult::Miss)
        } else {
            None
        }
    }

    /// An unjudged circle in the update phase or when it is killed. lazer: DrawableHitCircle.CheckForResult(false).
    fn check_circle(&mut self, m: &PlayableBeatmap, i: usize, out: &mut Vec<Judgement>) {
        self.hit_circle(m, Tgt::Top(i), false, out);
    }

    /// lazer: DrawableHitCircle.CheckForResult, plus DrawableSliderHead.CheckForResult for a head.
    fn hit_circle(&mut self, m: &PlayableBeatmap, target: Tgt, user_triggered: bool, out: &mut Vec<Judgement>) {
        if self.result_of(target).is_some() {
            return;
        }

        let (i, is_head) = match target {
            Tgt::Top(i) => (i, false),
            Tgt::Nest(i, 0) => (i, true),
            _ => unreachable!("not a hit circle"),
        };

        let o = &m.objects[i];
        let offset = self.now - o.start_time;

        if !user_triggered {
            // lazer: HitWindows.CanBeHit: `timeOffset <= WindowFor(LowestSuccessfulHitResult())`, the meh window.
            if offset > Self::windows(o).meh {
                // lazer: r.Judgement.MinResult (Miss, or LargeTickMiss for a classic slider head).
                let ty = self.info(m, target).max_result.min_result();
                self.checking = true;
                self.apply_result(m, target, ty, out);
                self.checking = false;
            }
        } else {
            let mut result = Self::result_for(o, offset);

            // lazer: DrawableSliderHead.ResultFor with ClassicSliderBehaviour: a head in the largest window is a LargeTickHit,
            // anything else (even no result at all) a LargeTickMiss.
            if is_head && classic_sliders(m) {
                result = Some(if result.is_some_and(|r| r.is_hit()) { HitResult::LargeTickHit } else { HitResult::LargeTickMiss });
            }

            let action = self.check_hittable(m, i, is_head, o.start_time, self.now, result);
            // lazer: DrawableHitCircle.CheckForResult: `if (clickAction == ClickAction.Shake) Shake();`
            if action == ClickAction::Shake {
                self.shakes.push((i, is_head));
            }

            // A shaken click, or one outside every window, does not judge anything.
            if let (Some(result), ClickAction::Hit) = (result, action) {
                self.checking = true;
                self.apply_result(m, target, result, out);
                self.checking = false;
            }
        }

        if is_head && let HitObjectKind::Slider(s) = &o.kind {
            self.post_process_head(m, i, s, out);
        }
    }

    /// The hit policy of the playfield: lazer's `LegacyHitPolicy` with the Classic mod's note lock, else `StartTimeOrderedHitPolicy`.
    /// `index` is the object (a slider head is judged as part of its slider, `is_head`).
    fn check_hittable(&self, m: &PlayableBeatmap, index: usize, is_head: bool, target_start: f64, time: f64, result: Option<HitResult>) -> ClickAction {
        if classic_note_lock(m) {
            self.check_hittable_legacy(m, index, is_head, target_start, time, result)
        } else {
            self.check_hittable_start_time_ordered(m, target_start, time, result)
        }
    }

    /// Whether lazer's `DrawableHitObject.AllJudged` is true for object `i`: its own result is in (a slider gets its own
    /// result last, after every nested object).
    fn all_judged(&self, i: usize) -> bool {
        self.objs[i].res.is_some()
    }

    fn policy_objects(&self) -> &[usize] {
        self.policy.as_ref().map_or(&self.alive, |order| &order.ordered)
    }

    /// lazer: LegacyHitPolicy.CheckHittable includes judged objects that are still fading.
    fn previous_alive_object(&self, i: usize) -> Option<usize> {
        if let Some(order) = &self.policy {
            let at = order.ordered.iter().position(|&j| j == i)?;
            return at.checked_sub(1).map(|j| order.ordered[j]);
        }
        (0..i).rev().find(|&j| {
            let o = &self.objs[j];
            // Input runs before lifetime changes. Match the explicit list on maps with ties.
            o.phase == Phase::Alive && (o.res.is_none() || self.last_update < o.expire)
        })
    }

    /// lazer: LegacyHitPolicy.CheckHittable (the Classic mod's note lock), with `hittableRange` from
    /// `OsuModClassic.ApplyToDrawableRuleset`: `OsuHitWindows.MISS_WINDOW` minus 200 ms with Autopilot.
    fn check_hittable_legacy(&self, m: &PlayableBeatmap, index: usize, is_head: bool, target_start: f64, time: f64, result: Option<HitResult>) -> ClickAction {
        // A slider head is not in the container's list (only its slider is), so `IndexOf` finds nothing for it.
        if !is_head
            && let Some(p) = self.previous_alive_object(index)
            && m.objects[p].stack_height > 0
            && !self.all_judged(p)
        {
            return ClickAction::Ignore;
        }

        if result.is_none() {
            return ClickAction::Shake;
        }

        for &j in self.policy_objects() {
            if self.all_judged(j) {
                continue;
            }

            // if we found the object being checked, we can move on to the final timing test.
            if !is_head && j == index {
                break;
            }

            // for all other objects, we check for validity and block the hit if any are still valid.
            // 3ms of extra leniency to account for slightly unsnapped objects.
            if m.objects[j].end_time + 3.0 < target_start {
                return ClickAction::Shake;
            }
        }

        // lazer: OsuModClassic.ApplyToDrawableRuleset: hittableRange = MISS_WINDOW - (Autopilot ? 200 : 0).
        let hittable_range = MISS_WINDOW - if m.mods.assist.autopilot { 200.0 } else { 0.0 };
        if (target_start - time).abs() < hittable_range {
            ClickAction::Hit
        } else {
            ClickAction::Shake
        }
    }

    /// lazer: StartTimeOrderedHitPolicy.CheckHittable.
    fn check_hittable_start_time_ordered(&self, m: &PlayableBeatmap, target_start: f64, time: f64, result: Option<HitResult>) -> ClickAction {
        // The last hit circle (or slider head) that starts before the target blocks it until its start time.
        let mut blocking = None;

        for &i in self.policy_objects() {
            let o = &m.objects[i];

            if o.start_time >= target_start {
                break;
            }

            match &o.kind {
                HitObjectKind::Circle => blocking = Some((self.objs[i].res.is_some(), o.start_time)),
                HitObjectKind::Slider(s) => {
                    // The head starts with the slider, so it is always before the target here.
                    if s.nested[0].start_time < target_start {
                        let judged = self.objs[i].slider.as_ref().is_some_and(|d| d.nested[0].is_some());
                        blocking = Some((judged, s.nested[0].start_time));
                    }
                }
                HitObjectKind::Spinner(_) => {}
            }
        }

        if let Some((false, start)) = blocking
            && time < start
        {
            return ClickAction::Shake;
        }

        // Generally when the user has hit way too early.
        if result.is_none() {
            return ClickAction::Shake;
        }

        ClickAction::Hit
    }

    /// lazer: StartTimeOrderedHitPolicy.HandleHit. A judged hit circle or head misses every earlier one that is still
    /// unjudged.
    fn handle_hit(&mut self, m: &PlayableBeatmap, target: Tgt, out: &mut Vec<Judgement>) {
        // lazer: `MissForcefully` has no `CursorPositionAtHit`: the forced misses are not results of `CheckForResult`
        let checking = std::mem::replace(&mut self.checking, false);

        let target_start = self.info(m, target).start;

        let mut pos = 0;
        while let Some(&i) = self.policy_objects().get(pos) {
            pos += 1;
            let o = &m.objects[i];

            if o.start_time >= target_start {
                break;
            }

            match &o.kind {
                HitObjectKind::Circle => {
                    if self.objs[i].res.is_none() {
                        self.apply_result(m, Tgt::Top(i), HitResult::Miss, out);
                    }
                }
                HitObjectKind::Slider(s) => {
                    if s.nested[0].start_time < target_start && self.result_of(Tgt::Nest(i, 0)).is_none() {
                        // lazer: DrawableOsuHitObject.MissForcefully applies the judgement's MinResult.
                        let ty = self.info(m, Tgt::Nest(i, 0)).max_result.min_result();
                        self.apply_result(m, Tgt::Nest(i, 0), ty, out);
                    }
                }
                HitObjectKind::Spinner(_) => {}
            }
        }

        self.checking = checking;
    }

    /// Whether the target is a hit circle or a slider head (lazer: `hitObject is DrawableHitCircle`).
    fn is_blocker(m: &PlayableBeatmap, target: Tgt) -> bool {
        match target {
            Tgt::Top(i) => matches!(m.objects[i].kind, HitObjectKind::Circle),
            Tgt::Nest(_, k) => k == 0,
            Tgt::Tick(..) => false,
        }
    }

    // ---------------------------------------------------------------------------------------------
    // Results
    // ---------------------------------------------------------------------------------------------

    fn result_of(&self, target: Tgt) -> Option<Res> {
        match target {
            Tgt::Top(i) => self.objs[i].res,
            Tgt::Nest(i, k) => self.objs[i].slider.as_ref().and_then(|s| s.nested[k]),
            Tgt::Tick(i, k) => self.objs[i].spinner.as_ref().and_then(|s| s.ticks[k]),
        }
    }

    fn set_result(&mut self, target: Tgt, res: Res) {
        match target {
            Tgt::Top(i) => {
                let obj = &mut self.objs[i];
                // Only the object's own result stops it counting against `all_judged`; a result on
                // an object that already counted as done (judged -- `apply_result` asserts a result
                // is applied once -- or skipped) changes nothing. This runs before any enforced
                // failure freezes the score, so results after a failure count here too.
                let was_unjudged = obj.res.is_none() && !obj.skipped;
                obj.res = Some(res);
                self.retire_pending = true;

                if was_unjudged {
                    self.unjudged -= 1;
                }
            }
            // Nested results (slider head, ticks, repeats, tail; spinner ticks) never move the
            // counter: the scan this replaced looked at the object's own result only.
            Tgt::Nest(i, k) => self.objs[i].slider.as_mut().expect("slider").nested[k] = Some(res),
            Tgt::Tick(i, k) => self.objs[i].spinner.as_mut().expect("spinner").ticks[k] = Some(res),
        }
    }

    fn info(&self, m: &PlayableBeatmap, target: Tgt) -> TgtInfo {
        match target {
            Tgt::Top(i) => {
                let o = &m.objects[i];
                let (max_result, max_offset, health_class) = match &o.kind {
                    HitObjectKind::Circle => (HitResult::Great, Self::windows(o).miss, HealthClass::Circle),
                    // lazer: Slider.CreateHitWindows is HitWindows.Empty, so MaximumJudgementOffset is 0.
                    // lazer: Slider.CreateJudgement: OsuJudgement (Great) with ClassicSliderBehaviour, else OsuIgnoreJudgement.
                    HitObjectKind::Slider(_) => (if classic_sliders(m) { HitResult::Great } else { HitResult::IgnoreHit }, 0.0, HealthClass::Slider),
                    HitObjectKind::Spinner(_) => (HitResult::Great, 0.0, HealthClass::Spinner),
                };
                TgtInfo {
                    index: i,
                    nested: None,
                    nested_index: None,
                    health_class,
                    new_combo: o.new_combo,
                    last_in_combo: o.last_in_combo,
                    start: o.start_time,
                    end: o.end_time,
                    max_result,
                    max_offset,
                }
            }
            Tgt::Nest(i, k) => {
                let HitObjectKind::Slider(s) = &m.objects[i].kind else { unreachable!() };
                let n = &s.nested[k];
                let classic = classic_sliders(m);
                let (max_result, max_offset) = match n.kind {
                    // lazer: SliderHeadCircle.CreateJudgement: SliderTickJudgement (LargeTickHit) with ClassicSliderBehaviour.
                    osu_core::NestedKind::Head => (if classic { HitResult::LargeTickHit } else { HitResult::Great }, Self::windows(&m.objects[i]).miss),
                    osu_core::NestedKind::Tick | osu_core::NestedKind::Repeat => (HitResult::LargeTickHit, 0.0),
                    // lazer: SliderTailCircle.CreateJudgement: LegacyTailJudgement (SmallTickHit) with ClassicSliderBehaviour.
                    osu_core::NestedKind::Tail => (if classic { HitResult::SmallTickHit } else { HitResult::SliderTailHit }, 0.0),
                };
                TgtInfo {
                    index: i,
                    nested: Some(n.kind.into()),
                    nested_index: Some(k),
                    health_class: HealthClass::of_nested(n.kind),
                    new_combo: false,
                    last_in_combo: false,
                    start: n.start_time,
                    end: n.start_time,
                    max_result,
                    max_offset,
                }
            }
            Tgt::Tick(i, k) => {
                let o = &m.objects[i];
                let HitObjectKind::Spinner(s) = &o.kind else { unreachable!() };
                let t = &s.ticks[k];
                TgtInfo {
                    index: i,
                    nested: Some(NestedKind::SpinnerTick),
                    nested_index: Some(k),
                    health_class: HealthClass::SpinnerTick,
                    new_combo: false,
                    last_in_combo: false,
                    start: t.start_time,
                    end: t.start_time,
                    max_result: if t.bonus { HitResult::LargeBonus } else { HitResult::SmallBonus },
                    // lazer: SpinnerTick.MaximumJudgementOffset => SpinnerDuration.
                    max_offset: s.duration,
                }
            }
        }
    }

    /// lazer: DrawableHitCircle.UpdateHitStateTransforms and Drawable.Expire.
    /// A miss or a hit with animations off replaces the delayed fade. LifetimeEnd
    /// is one millisecond past the last transform, exclusive even on fractional frames.
    fn circle_expiry(&self, at: f64, ty: HitResult) -> f64 {
        let fade = if !ty.is_hit() { MISS_FADE_MS } else if self.hit_animations { HIT_FADE_MS } else { 60.0 };
        at + fade + 1.0
    }

    /// lazer: DrawableHitObject.ApplyResult. The result is applied at `Time.Current`; the hit policy sees it first
    /// (lazer: OsuPlayfield subscribes to the result event before the score processor does), so forced misses of
    /// earlier objects come before this result in the output.
    fn apply_result(&mut self, m: &PlayableBeatmap, target: Tgt, ty: HitResult, out: &mut Vec<Judgement>) {
        debug_assert!(self.result_of(target).is_none());

        self.set_result(target, Res { ty, raw: self.now });

        // lazer: LegacyHitPolicy.HandleHit does nothing; StartTimeOrderedHitPolicy.HandleHit misses the earlier objects.
        if Self::is_blocker(m, target) && !classic_note_lock(m) {
            self.handle_hit(m, target, out);
        }

        let info = self.info(m, target);
        let time_offset = (self.now - info.end).min(info.max_offset);

        // lazer: `DrawableHitObject.UpdateState` on the result: a hit circle or slider leaves the list of alive objects
        // when its fade-out ends, counted from `HitStateUpdateTime = EndTime + TimeOffset`.
        if let Tgt::Top(i) = target {
            self.objs[i].expire = match &m.objects[i].kind {
                HitObjectKind::Circle => self.circle_expiry(info.end + time_offset, ty),
                HitObjectKind::Slider(_) | HitObjectKind::Spinner(_) => info.end + time_offset + FADE_ALIVE_AFTER_RESULT,
            };
            if let Some(order) = &mut self.policy {
                order.next_expiry = order.next_expiry.min(self.objs[i].expire);
            }
        } else if let Tgt::Nest(i, 0) = target {
            self.objs[i].slider.as_mut().expect("slider").head_expire = self.circle_expiry(info.end + time_offset, ty);
        }

        // lazer: Player wires `HealthProcessor.ApplyResult` before `ScoreProcessor.ApplyResult`. A result that comes after
        // an enforced failure changes neither (`FailedAtJudgement`).
        let failed_before = self.health.is_failed();
        let (health_before, health_change, health) = self.health.apply(ty, info.max_result, info.health_class, info.new_combo, info.last_in_combo, self.now);

        if !failed_before {
            self.score.apply(ty, info.max_result);

            // lazer: ModAccuracyChallenge.ApplyToScoreProcessor: the score processor's accuracy changed to below the minimum, which
            // triggers a failure on the health processor (after the health processor handled this result).
            if let Some(ac) = m.mods.assist.accuracy_challenge {
                let accuracy = match ac.mode {
                    osu_core::AccuracyMode::Standard => self.score.accuracy(),
                    osu_core::AccuracyMode::MaximumAchievable => self.score.maximum_accuracy(),
                };

                if accuracy < ac.minimum_accuracy {
                    self.health.trigger_failure(self.now);
                }
            }
        }

        out.push(Judgement {
            index: info.index,
            nested: info.nested,
            nested_index: info.nested_index,
            time: info.start,
            end_time: info.end,
            time_offset,
            result: ty,
            max_result: info.max_result,
            total_score: self.score.total_score(),
            combo: self.score.combo,
            health_before,
            health_change,
            health,
            gameplay_rate: self.rate,
            position: match target {
                // lazer: OsuHitCircleJudgementResult.CursorPositionAtHit (DrawableHitCircle.computeHitPosition)
                Tgt::Top(i) if self.checking && matches!(m.objects[i].kind, HitObjectKind::Circle) => self.objs[i].closest_press,
                Tgt::Nest(i, 0) if self.checking => self.objs[i].closest_press,
                _ => None,
            },
            score: self.score.snapshot(),
        });
    }

    // ---------------------------------------------------------------------------------------------
    // Sliders
    // ---------------------------------------------------------------------------------------------

    /// One update pass over a slider, in the order lazer updates its drawable children:
    /// `SliderInputManager` (tracking), then ticks, repeats, tail, then the head, then the slider itself.
    fn update_slider(&mut self, m: &PlayableBeatmap, i: usize, s: &Slider, out: &mut Vec<Judgement>) {
        // lazer: DrawableSlider.Update copies `SliderInputManager.Tracking` into `Tracking`, before its children update.
        self.sync_tracking(m, i, s, out);

        // lazer: SliderInputManager.Update.
        let expanded = self.objs[i].slider.as_ref().expect("slider").tracking;
        // A released key cannot track, but update_tracking still needs the button history.
        let valid = (self.pressed[0] || self.pressed[1]) && self.is_mouse_in_follow_area(m, i, s, expanded);
        self.update_tracking(m, i, s, valid);

        // lazer: DrawableSlider children: ticks, then repeats, then the tail are in separate containers,
        // in that order, and the head is in its own container after them.
        use osu_core::NestedKind::{Repeat, Tail, Tick};
        let d = self.objs[i].slider.as_mut().expect("slider");
        let from = d.next_part;
        let tail = s.nested.len() - 1;
        let to = if from == 0 {
            s.nested.len()
        } else {
            // SliderInputManager.TryJudgeNestedObject cannot judge a tick/repeat before
            // the head has a result. Once it does, every due one is hit or missed this
            // pass. A late head may already have awarded some in PostProcessHeadJudgement.
            if d.nested[0].is_some() {
                while d.next_part < tail && s.nested[d.next_part].start_time <= self.now {
                    d.next_part += 1;
                }
            }
            d.next_part
        };
        if from < to {
            for kind in [Tick, Repeat, Tail] {
                for k in from..to {
                    if s.nested[k].kind == kind {
                        self.check_nested(m, i, s, k, out);
                    }
                }
            }
        }
        if from != 0 {
            // The tail has its own early-hit window and can still be pending after it opens.
            self.check_nested(m, i, s, tail, out);
        }

        // The head: DrawableSliderHead.CheckForResult.
        self.hit_circle(m, Tgt::Nest(i, 0), false, out);

        // lazer: DrawableSlider.UpdateAfterChildren -> UpdateResult(false).
        self.check_slider_result(m, i, s, out);
    }

    /// lazer: `DrawableSlider.Tracking.Value = SliderInputManager.Tracking`. With Strict Tracking, a change to "not tracking" after the
    /// slider started misses its tail at once.
    ///
    /// lazer: OsuModStrictTracking.ApplyToDrawableHitObject (the `Tracking.ValueChanged` handler).
    fn sync_tracking(&mut self, m: &PlayableBeatmap, i: usize, s: &Slider, out: &mut Vec<Judgement>) {
        let d = self.objs[i].slider.as_mut().expect("slider");
        let tracking = d.tracking;

        if d.bound_tracking == tracking {
            return;
        }

        d.bound_tracking = tracking;

        if !m.mods.assist.strict_tracking || tracking || self.objs[i].res.is_some() || self.now < s.start_time {
            return;
        }

        // lazer: `if (!tail.Judged) tail.MissForcefully();`
        let tail = Tgt::Nest(i, s.nested.len() - 1);

        if self.result_of(tail).is_none() {
            let max = self.info(m, tail).max_result;
            self.apply_result(m, tail, Self::min_result_of(m, tail, max), out);
        }
    }

    /// lazer: `Judgement.MinResult` of the judgement of `target`, whose best result is `max`. Strict Tracking's tail judgement
    /// (`StrictTrackingTailJudgement`) misses with a `LargeTickMiss`.
    fn min_result_of(m: &PlayableBeatmap, target: Tgt, max: HitResult) -> HitResult {
        if m.mods.assist.strict_tracking
            && let Tgt::Nest(i, k) = target
            && let HitObjectKind::Slider(s) = &m.objects[i].kind
            && s.nested[k].kind == osu_core::NestedKind::Tail
        {
            return HitResult::LargeTickMiss;
        }

        max.min_result()
    }

    /// lazer: SliderInputManager.TryJudgeNestedObject, called from `CheckForResult` of the nested drawable.
    /// Also covers the head when called from `kill`.
    fn check_nested(&mut self, m: &PlayableBeatmap, i: usize, s: &Slider, k: usize, out: &mut Vec<Judgement>) {
        let target = Tgt::Nest(i, k);

        if self.result_of(target).is_some() {
            return;
        }

        let n = &s.nested[k];
        let time_offset = self.now - n.start_time;

        match n.kind {
            osu_core::NestedKind::Head => {
                self.hit_circle(m, target, false, out);
                return;
            }
            osu_core::NestedKind::Repeat | osu_core::NestedKind::Tick => {
                if time_offset < 0.0 {
                    return;
                }
            }
            osu_core::NestedKind::Tail => {
                if time_offset < TAIL_LENIENCY {
                    return;
                }

                // Ensure the tail can only activate after all previous ticks/repeats already have.
                let last = s.nested.iter().rposition(|n| matches!(n.kind, osu_core::NestedKind::Tick | osu_core::NestedKind::Repeat));
                if let Some(last) = last
                    && self.result_of(Tgt::Nest(i, last)).is_none()
                {
                    return;
                }
            }
        }

        if self.result_of(Tgt::Nest(i, 0)).is_none() {
            return;
        }

        let tracking = self.objs[i].slider.as_ref().expect("slider").tracking;
        let max = self.info(m, target).max_result;

        if tracking {
            self.apply_result(m, target, max, out);
        } else if time_offset >= 0.0 {
            self.apply_result(m, target, Self::min_result_of(m, target, max), out);
        }
    }

    /// lazer: DrawableSlider.CheckForResult.
    fn check_slider_result(&mut self, m: &PlayableBeatmap, i: usize, s: &Slider, out: &mut Vec<Judgement>) {
        if self.objs[i].res.is_some() {
            return;
        }

        let tail = s.nested.len() - 1;

        if self.result_of(Tgt::Nest(i, tail)).is_none() || self.now < s.end_time {
            return;
        }

        let d = self.objs[i].slider.as_ref().expect("slider");

        let ty = if classic_sliders(m) {
            // Classic behaviour means a slider is judged proportionally to the number of nested hitobjects hit.
            let total = d.nested.len();
            let hit = d.nested.iter().filter(|r| r.is_some_and(|r| r.ty.is_hit())).count();

            if hit == total {
                HitResult::Great
            } else if hit == 0 {
                HitResult::Miss
            } else if hit as f64 / total as f64 >= 0.5 {
                HitResult::Ok
            } else {
                HitResult::Meh
            }
        } else {
            let any_hit = d.nested.iter().any(|r| r.is_some_and(|r| r.ty.is_hit()));
            if any_hit { HitResult::IgnoreHit } else { HitResult::IgnoreMiss }
        };

        self.apply_result(m, Tgt::Top(i), ty, out);
    }

    /// lazer: SliderInputManager.IsMouseInFollowArea.
    fn is_mouse_in_follow_area(&self, m: &PlayableBeatmap, i: usize, s: &Slider, expanded: bool) -> bool {
        let d = self.objs[i].slider.as_ref().expect("slider");
        let Some(mouse) = d.mouse else { return false };
        let o = &m.objects[i];
        let radius = follow_radius(o, expanded);

        let follow_progress = ((self.now - s.start_time) / s.duration()).clamp(0.0, 1.0);
        let follow_pos = if follow_progress.to_bits() == 0 { d.at_start } else { s.curve_position_at(follow_progress) };
        let mouse_in_slider = mouse - o.stacked_position();

        (mouse_in_slider - follow_pos).length_squared() <= radius * radius
    }

    /// lazer: SliderInputManager.updateTracking.
    fn update_tracking(&mut self, m: &PlayableBeatmap, i: usize, s: &Slider, is_valid_tracking_position: bool) {
        let now = self.now;
        let pressed = self.pressed;
        let all_judged = {
            let o = &self.objs[i];
            o.res.is_some() && o.slider.as_ref().expect("slider").nested.iter().all(|r| r.is_some())
        };
        let end_time = m.objects[i].end_time;
        let _ = s;

        let d = self.objs[i].slider.as_mut().expect("slider");
        let was_tracking = d.tracking;
        let head_action = d.head_action;

        // from the point at which the head circle is hit, this will be non-null.
        if head_action.is_none() {
            d.accept_any_after = None;
        }

        // if the head circle was hit with a specific key, tracking should only occur while that key is pressed.
        // we can start accepting any key once all other keys have been released in the previous frame.
        if let Some(action) = head_action
            && d.accept_any_after.is_none()
            && !d.last_pressed[action.other().index()]
        {
            d.accept_any_after = Some(now);
        }

        d.last_pressed = pressed;
        let mut valid_action = false;

        for b in [Btn::Left, Btn::Right] {
            if !pressed[b.index()] {
                continue;
            }

            // lazer: isValidTrackingAction.
            let valid = match head_action {
                Some(hit) if d.accept_any_after.is_none_or(|t| now <= t) => b == hit,
                _ => true,
            };

            if valid {
                valid_action = true;
            }
        }

        d.tracking = (!all_judged || now <= end_time) && is_valid_tracking_position && valid_action;
        let _ = was_tracking;
    }

    /// lazer: SliderInputManager.PostProcessHeadJudgement.
    fn post_process_head(&mut self, m: &PlayableBeatmap, i: usize, s: &Slider, out: &mut Vec<Judgement>) {
        let head = Tgt::Nest(i, 0);

        let Some(head_res) = self.result_of(head) else { return };

        if !head_res.ty.is_hit() {
            return;
        }

        if !self.is_mouse_in_follow_area(m, i, s, true) {
            return;
        }

        let o = &m.objects[i];
        let mouse_in_slider = self.objs[i].slider.as_ref().expect("slider").mouse.expect("mouse seen by the follow area test") - o.stacked_position();

        // When the head is hit late: if the cursor has at all times been within range of the expanded follow
        // area, hit all nested objects that have been passed through. Otherwise miss those instead.
        let mut all_ticks_in_range = true;

        for k in 0..s.nested.len() {
            if self.result_of(Tgt::Nest(i, k)).is_some() {
                continue;
            }

            if s.nested[k].start_time > self.now {
                break;
            }

            let radius = follow_radius(o, true);
            let object_progress = ((s.nested[k].start_time - s.start_time) / s.duration()).clamp(0.0, 1.0);
            let object_position = s.curve_position_at(object_progress);

            if (object_position - mouse_in_slider).length_squared() > radius * radius {
                all_ticks_in_range = false;
                break;
            }
        }

        for (k, nested) in s.nested.iter().enumerate() {
            let target = Tgt::Nest(i, k);

            if self.result_of(target).is_some() {
                continue;
            }

            if nested.start_time > self.now {
                break;
            }

            let max = self.info(m, target).max_result;
            let ty = if all_ticks_in_range { max } else { Self::min_result_of(m, target, max) };
            self.apply_result(m, target, ty, out);
        }

        // If all ticks were hit so far, enable tracking the full extent. If any ticks were missed, assume
        // tracking would've broken at some point, and should only activate if the cursor is within the slider ball.
        let valid = all_ticks_in_range || self.is_mouse_in_follow_area(m, i, s, false);
        self.update_tracking(m, i, s, valid);
    }

    // ---------------------------------------------------------------------------------------------
    // Spinners
    // ---------------------------------------------------------------------------------------------

    /// lazer: DrawableSpinner.Update, SpinnerRotationTracker.Update, DrawableSpinner.UpdateAfterChildren.
    fn update_spinner(&mut self, m: &PlayableBeatmap, i: usize, out: &mut Vec<Judgement>) {
        let o = &m.objects[i];
        let now = self.now;
        let rate = self.rate;
        let pressed = self.pressed[0] || self.pressed[1];
        let judged = self.objs[i].res.is_some();
        let spinnable = o.start_time <= now && o.end_time > now;

        let d = self.objs[i].spinner.as_mut().expect("spinner");

        // DrawableSpinner.Update (`if (HandleUserInput)`: Spun Out switches the player's input off)
        let spun_out = m.mods.assist.spun_out;

        if !spun_out {
            d.tracking = spinnable && !judged && pressed;
        }

        // lazer: OsuModSpunOut.onSpinnerUpdate (`spinner.OnUpdate`, after the spinner's Update and before the rotation tracker's):
        // the spinner tracks during its whole spinnable time and turns by itself, fast enough to complete.
        if spun_out {
            d.tracking = spinnable;

            // early-return if we were paused to avoid division-by-zero in the subsequent calculations.
            if rate.abs() > 1e-7 {
                let HitObjectKind::Spinner(sp) = &o.kind else { unreachable!() };
                // because the spinner is under the gameplay clock, it is affected by rate adjustments on the track;
                // for spinners we want the real (wall clock) elapsed time; to achieve that, unapply the clock rate locally here.
                let rate_independent_elapsed_time = self.elapsed / rate;
                // multiply the SPM by 1.01 to ensure that the spinner is completed.
                let rotation_speed = (1.01 * f64::from(sp.spins_required) / sp.duration) as f32;
                let delta = radians_to_degrees(rate_independent_elapsed_time as f32 * rotation_speed * std::f32::consts::PI * 2.0);

                // lazer: SpinnerRotationTracker.AddRotation: a no-op outside the spinnable time, scaled by the true gameplay rate.
                if spinnable {
                    d.history.report_delta((f64::from(delta) * rate.abs()) as f32);
                }
            }
        }

        // SpinnerRotationTracker.Update
        if let Some(pos) = d.mouse {
            // The tracker's parent is centred on the spinner; only the direction matters.
            let c = o.position;
            let this_angle = -radians_to_degrees((pos.x - c.x).atan2(pos.y - c.y));
            let mut delta = match d.last_angle {
                None => 0.0,
                Some(last) => this_angle - last,
            };

            // Normalise the delta to -180 .. 180
            if delta > 180.0 {
                delta -= 360.0;
            }
            if delta < -180.0 {
                delta += 360.0;
            }

            if d.tracking && spinnable {
                // lazer: AddRotation: delta is scaled by the true gameplay rate (the speed mods).
                let scaled = (delta as f64 * rate.abs()) as f32;
                d.history.report_delta(scaled);
            }

            d.last_angle = Some(this_angle);
        }

        // DrawableHitObject.UpdateAfterChildren, then DrawableSpinner.UpdateAfterChildren.
        self.check_spinner_result(m, i, out);
        self.update_bonus_score(m, i, out);
    }

    /// lazer: DrawableSpinner.CheckForResult(false).
    fn check_spinner_result(&mut self, m: &PlayableBeatmap, i: usize, out: &mut Vec<Judgement>) {
        let o = &m.objects[i];
        let HitObjectKind::Spinner(sp) = &o.kind else { unreachable!() };

        if self.objs[i].res.is_some() || self.now < o.start_time || self.now < o.end_time {
            return;
        }

        // Trigger a miss result for remaining ticks to avoid infinite gameplay.
        for k in 0..sp.ticks.len() {
            if self.result_of(Tgt::Tick(i, k)).is_none() {
                let ty = self.info(m, Tgt::Tick(i, k)).max_result.min_result();
                self.apply_result(m, Tgt::Tick(i, k), ty, out);
            }
        }

        let d = self.objs[i].spinner.as_ref().expect("spinner");
        let progress = spinner_progress(d.history.total_rotation(), sp.spins_required);

        let ty = if progress >= 1.0 {
            HitResult::Great
        } else if progress > 0.9 {
            HitResult::Ok
        } else if progress > 0.75 {
            HitResult::Meh
        } else {
            HitResult::Miss
        };

        self.apply_result(m, Tgt::Top(i), ty, out);
    }

    /// lazer: DrawableSpinner.updateBonusScore: each completed full spin hits the next tick.
    fn update_bonus_score(&mut self, m: &PlayableBeatmap, i: usize, out: &mut Vec<Judgement>) {
        let HitObjectKind::Spinner(sp) = &m.objects[i].kind else { unreachable!() };

        if sp.ticks.is_empty() {
            return;
        }

        let d = self.objs[i].spinner.as_ref().expect("spinner");
        let spins = (d.history.total_rotation() / 360.0) as i32;
        let mut completed = d.completed_full_spins;

        if spins < completed {
            // rewinding, silently handle
            self.objs[i].spinner.as_mut().expect("spinner").completed_full_spins = spins;
            return;
        }

        while completed != spins {
            let next = self.objs[i].spinner.as_ref().expect("spinner").ticks.iter().position(|t| t.is_none());

            // tick may be none if we've hit the spin limit.
            if let Some(k) = next {
                let ty = self.info(m, Tgt::Tick(i, k)).max_result;
                self.apply_result(m, Tgt::Tick(i, k), ty, out);
            }

            completed += 1;
        }

        self.objs[i].spinner.as_mut().expect("spinner").completed_full_spins = completed;
    }
}

/// lazer: DrawableSpinner.progressUnclamped. `total_rotation / 360 / spins_required` in float.
fn spinner_progress_unclamped(total_rotation: f32, spins_required: i32) -> f32 {
    if spins_required == 0 {
        // some spinners are so short they can't require an integer spin count. these become implicitly hit.
        return 1.0;
    }

    total_rotation / 360.0 / spins_required as f32
}

/// lazer: DrawableSpinner.Progress: `progressUnclamped` clamped to 0..1.
fn spinner_progress(total_rotation: f32, spins_required: i32) -> f32 {
    spinner_progress_unclamped(total_rotation, spins_required).clamp(0.0, 1.0)
}

/// float.RadiansToDegrees.
fn radians_to_degrees(radians: f32) -> f32 {
    (radians * 180.0) / std::f32::consts::PI
}

/// The radius of a hit receptor on the playfield. lazer: the receptor is 128 wide with a corner radius of 64,
/// scaled by the object's scale.
///
/// lazer: OsuModTargetPractice.ApplyNormalVisibilityState: from `StartTime - TimePreempt` a circle scales from 0.5 to 1 linearly
/// over its preempt, and the receptor scales with it, so an early press has to be nearer the centre. PROVEN: the 12 Target Practice
/// judge goldens with the mixed profile (their aimed-at-the-edge presses) match only with this; an absolute 64 radius does not.
fn receptor_radius(o: &HitObject, target_practice: bool, now: f64) -> f32 {
    if target_practice && matches!(o.kind, HitObjectKind::Circle) {
        let t = ((now - (o.start_time - o.time_preempt)) / o.time_preempt).clamp(0.0, 1.0);
        let scale = (0.5 + 0.5 * t) as f32;
        return o.radius() as f32 * scale;
    }
    o.radius() as f32
}

/// lazer: HitReceptor.Contains: a circle of `radius` around the (stacked) centre, edge included.
fn hit_test(cursor: Vec2, centre: Vec2, radius: f32) -> bool {
    (cursor - centre).length_squared() <= radius * radius
}

/// lazer: SliderInputManager.getFollowRadius.
fn follow_radius(o: &HitObject, expanded: bool) -> f32 {
    let mut radius = o.radius() as f32;

    if expanded {
        radius *= FOLLOW_AREA;
    }

    radius
}
