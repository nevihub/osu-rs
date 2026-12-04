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

use crate::health::{FailInfo, HealthClass, HealthSetup, HealthState};
use crate::result::{HitResult, Judgement, NestedKind, ScoreSetup, ScoreState};

/// lazer: DrawableSliderBall.FOLLOW_AREA.
pub const FOLLOW_AREA: f32 = 2.4;

/// lazer: HitWindows.CanBeHit and OsuHitWindows.MISS_WINDOW. The miss window of the osu! ruleset.
const MISS_WINDOW: f64 = 400.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Btn {
    Left,
    Right,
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
    /// lazer: DrawableSliderHead.HitAction (set by the first press that reached the head, hit or not).
    head_action: Option<Btn>,
    /// lazer: SliderInputManager.Tracking.
    tracking: bool,
    /// lazer: SliderInputManager.timeToAcceptAnyKeyAfter.
    accept_any_after: Option<f64>,
    /// lazer: SliderInputManager.lastPressedActions.
    last_pressed: [bool; 2],
    /// lazer: SliderInputManager.screenSpaceMousePosition (in playfield units here).
    mouse: Option<Vec2>,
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
    /// Skipped by `seek`: never played, never counted.
    skipped: bool,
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
    /// lazer: `DrawableSpinner.completedFullSpins`.
    pub completed_spins: i32,
    /// Whether the spinner is being spun right now.
    pub spinning: bool,
    /// Signed rotation of the cursor around the spinner centre since the start, in degrees (positive is
    /// clockwise on screen), scaled by the speed mods like the judged rotation. For drawing the disc.
    pub rotation: f32,
}

/// The judge. See the module docs.
pub struct Judge {
    map: Arc<PlayableBeatmap>,
    objs: Vec<Obj>,
    /// Alive objects, ascending by (start time, index).
    alive: Vec<usize>,
    /// Next object that has not been made alive yet.
    next_spawn: usize,
    /// `Time.Current` of the frame being processed (negative infinity before the first frame).
    now: f64,
    cursor: Vec2,
    have_cursor: bool,
    pressed: [bool; 2],
    score: ScoreState,
    health: HealthState,
}

impl Judge {
    pub fn new(map: Arc<PlayableBeatmap>) -> Self {
        let mut objs = Vec::with_capacity(map.objects.len());

        for o in &map.objects {
            objs.push(Obj {
                phase: Phase::Waiting,
                res: None,
                hit_action: None,
                skipped: false,
                slider: match &o.kind {
                    HitObjectKind::Slider(s) => Some(SliderDyn {
                        nested: vec![None; s.nested.len()],
                        head_action: None,
                        tracking: false,
                        accept_any_after: None,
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

        let alive = Vec::with_capacity(objs.len().min(256));
        let score = ScoreState::with_setup(ScoreSetup::simulate(&map));
        let health = HealthState::new(&map);

        Judge { map, objs, alive, next_spawn: 0, now: f64::NEG_INFINITY, cursor: Vec2::ZERO, have_cursor: false, pressed: [false; 2], score, health }
    }

    pub fn map(&self) -> &Arc<PlayableBeatmap> {
        &self.map
    }

    pub fn score(&self) -> &ScoreState {
        &self.score
    }

    /// What the score processor worked out before the first note: the score multiplier of the mods and the
    /// totals of a perfect play.
    pub fn score_setup(&self) -> &ScoreSetup {
        self.score.setup()
    }

    /// lazer: `HealthProcessor.Health` now (0..=1): full at the start, draining with time, changed by every result.
    pub fn health(&self) -> f64 {
        self.health.value()
    }

    /// What the health processor worked out before the first note: the drain rate, the no-drain periods, ...
    pub fn health_setup(&self) -> &HealthSetup {
        self.health.setup()
    }

    /// The first moment health reached lazer's fail condition (checked at every result except bonus results and
    /// `IgnoreHit`), if it has: the judgement that did it and the time of its pass. Failing is not enforced unless
    /// [`Judge::set_enforce_fail`] says so; the play goes on and this keeps the first moment.
    pub fn would_have_failed(&self) -> Option<FailInfo> {
        self.health.would_fail()
    }

    /// Whether the play has failed because failing is enforced (see [`Judge::set_enforce_fail`]).
    pub fn is_failed(&self) -> bool {
        self.health.is_failed()
    }

    /// With `true`, reaching the fail condition freezes score and health: later results are still raised but change
    /// neither (lazer: `HasFailed`, `FailedAtJudgement`). Off by default. Survives `reset` and `seek`.
    /// Not modelled: Easy's extra lives, which lazer spends instead of failing.
    pub fn set_enforce_fail(&mut self, enforce: bool) {
        self.health.set_enforce_fail(enforce);
    }

    /// `Time.Current` of the last frame, in map ms (negative infinity before the first frame).
    pub fn now(&self) -> f64 {
        self.now
    }

    /// Instant restart: the state of a fresh judge.
    pub fn reset(&mut self) {
        for o in self.objs.iter_mut() {
            o.phase = Phase::Waiting;
            o.res = None;
            o.hit_action = None;
            o.skipped = false;

            if let Some(s) = &mut o.slider {
                s.nested.iter_mut().for_each(|r| *r = None);
                s.head_action = None;
                s.tracking = false;
                s.accept_any_after = None;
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

        self.alive.clear();
        self.next_spawn = 0;
        self.now = f64::NEG_INFINITY;
        self.cursor = Vec2::ZERO;
        self.have_cursor = false;
        self.pressed = [false; 2];
        self.score = ScoreState::with_setup(*self.score.setup());
        self.health.reset();
    }

    /// Practice: jump to `time`. Objects that start before `time` count as not played: they raise no
    /// judgements and are not counted. Everything else starts fresh.
    pub fn seek(&mut self, time: f64) {
        self.reset();

        for (i, o) in self.map.objects.iter().enumerate() {
            if o.start_time < time {
                self.objs[i].phase = Phase::Done;
                self.objs[i].skipped = true;
            }
        }

        // Skipped objects are a prefix when objects are sorted by start time.
        while self.next_spawn < self.objs.len() && self.objs[self.next_spawn].skipped {
            self.next_spawn += 1;
        }

        self.now = time;
    }

    /// Whether every object has been judged or skipped.
    pub fn all_judged(&self) -> bool {
        self.objs.iter().all(|o| o.skipped || o.res.is_some())
    }

    /// Result of the object itself, with `Time.Current` when it was applied.
    pub fn object_result(&self, index: usize) -> Option<(HitResult, f64)> {
        self.objs[index].res.map(|r| (r.ty, r.raw))
    }

    /// Result of nested object `k` of a slider (index into `Slider::nested`).
    pub fn slider_nested_result(&self, index: usize, k: usize) -> Option<(HitResult, f64)> {
        self.objs[index].slider.as_ref()?.nested.get(k).copied().flatten().map(|r| (r.ty, r.raw))
    }

    /// Result of tick `k` of a spinner (index into `Spinner::ticks`).
    pub fn spinner_tick_result(&self, index: usize, k: usize) -> Option<(HitResult, f64)> {
        self.objs[index].spinner.as_ref()?.ticks.get(k).copied().flatten().map(|r| (r.ty, r.raw))
    }

    pub fn is_alive(&self, index: usize) -> bool {
        self.objs[index].phase == Phase::Alive
    }

    pub fn is_skipped(&self, index: usize) -> bool {
        self.objs[index].skipped
    }

    /// Whether a slider is being tracked (lazer: `SliderInputManager.Tracking`). `None` for other objects.
    pub fn slider_tracking(&self, index: usize) -> Option<bool> {
        self.objs[index].slider.as_ref().map(|s| s.tracking)
    }

    /// Rotation and progress of a spinner. `None` for other objects.
    pub fn spinner_view(&self, index: usize) -> Option<SpinnerView> {
        let o = &self.objs[index];
        let s = o.spinner.as_ref()?;
        let HitObjectKind::Spinner(sp) = &self.map.objects[index].kind else { return None };
        Some(SpinnerView {
            total_rotation: s.history.total_rotation(),
            progress: spinner_progress(s.history.total_rotation(), sp.spins_required),
            completed_spins: s.completed_full_spins,
            spinning: s.tracking,
            rotation: s.history.total_accumulated_rotation,
        })
    }

    /// Advances to `time` (map ms) with this input state and appends the judgements raised to `out`.
    ///
    /// One call is one lazer frame. A time earlier than the previous call is treated as the previous time.
    /// Does not allocate once `out` has room and the first frames have run.
    pub fn update(&mut self, time: f64, cursor: Vec2, left: bool, right: bool, out: &mut Vec<Judgement>) {
        let map = Arc::clone(&self.map);
        let m: &PlayableBeatmap = &map;

        let previous = self.now;

        if time > self.now {
            self.now = time;
        }

        // The health processor is a frame-stable component, updated before the playfield's input and objects.
        // lazer: DrainingHealthProcessor.Update.
        self.health.drain(previous, self.now);

        let moved = !self.have_cursor || cursor != self.cursor;
        self.cursor = cursor;
        self.have_cursor = true;

        // 1. Input phase.
        self.input_phase(m, moved, left, right, out);

        // 2. Lifetime phase.
        self.lifetime_phase(m);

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

        // Clean up: dead objects and judged circles can no longer matter (judged circles ignore input and
        // never block).
        let objs = &mut self.objs;
        self.alive.retain(|&i| {
            let o = &objs[i];
            // A judged circle, slider or spinner (a slider or spinner is judged last) takes no more part.
            o.phase == Phase::Alive && o.res.is_none()
        });
    }

    // ---------------------------------------------------------------------------------------------
    // Input phase
    // ---------------------------------------------------------------------------------------------

    fn input_phase(&mut self, m: &PlayableBeatmap, moved: bool, left: bool, right: bool, out: &mut Vec<Judgement>) {
        // lazer: the mouse move reaches SliderInputManager (IRequireHighFrequencyMousePosition: every frame) and
        // SpinnerRotationTracker (only when the cursor moved) of the alive objects before the keys are handled.
        for &i in &self.alive {
            let o = &mut self.objs[i];

            if let Some(s) = &mut o.slider {
                s.mouse = Some(self.cursor);
            }

            if moved && let Some(s) = &mut o.spinner {
                s.mouse = Some(self.cursor);
            }
        }

        // lazer: ReplayState.Apply: releases first, then presses (left before right).
        let new = [left, right];
        for b in [Btn::Left, Btn::Right] {
            if self.pressed[b.index()] && !new[b.index()] {
                self.pressed[b.index()] = false;
            }
        }

        for b in [Btn::Left, Btn::Right] {
            if !self.pressed[b.index()] && new[b.index()] {
                self.pressed[b.index()] = true;
                self.press(m, b, out);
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
            if self.result_of(target).is_some() {
                continue;
            }

            if !hit_test(self.cursor, o.stacked_position(), receptor_radius(o)) {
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

    fn lifetime_phase(&mut self, m: &PlayableBeatmap) {
        // lazer: an object that is alive is NOT killed by time. `OsuHitObjectLifetimeEntry` sets
        // `LifetimeEnd = end + miss window`, but applying the entry to a drawable runs
        // `DrawableHitObject.UpdateState(Idle)`, which sets `LifetimeEnd = double.MaxValue` and leaves it there
        // while the object is idle (it has hit windows). It dies only after it is judged, when its fade-out
        // ends. So an unjudged object keeps being updated, and every pass sees the input of that pass.

        // Spawn.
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

            if le <= self.now {
                // The whole lifetime is in the past: lazer never makes the object alive.
                self.objs[i].phase = Phase::Done;
                continue;
            }

            self.objs[i].phase = Phase::Alive;
            self.alive.push(i);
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
                self.apply_result(m, target, HitResult::Miss, out);
            }
        } else {
            let result = Self::result_for(o, offset);
            let action = self.check_hittable(m, o.start_time, self.now, result);

            // A shaken click, or one outside every window, does not judge anything.
            if let (Some(result), ClickAction::Hit) = (result, action) {
                self.apply_result(m, target, result, out);
            }
        }

        if is_head && let HitObjectKind::Slider(s) = &o.kind {
            self.post_process_head(m, i, s, out);
        }
    }

    /// lazer: StartTimeOrderedHitPolicy.CheckHittable.
    fn check_hittable(&self, m: &PlayableBeatmap, target_start: f64, time: f64, result: Option<HitResult>) -> ClickAction {
        // The last hit circle (or slider head) that starts before the target blocks it until its start time.
        let mut blocking: Option<(bool, f64)> = None;

        for &i in &self.alive {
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

        if let Some((judged, start)) = blocking {
            // lazer: `!blockingObject.Judged && time < blockingObject.HitObject.StartTime`.
            if !judged && time < start {
                return ClickAction::Shake;
            }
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
        let target_start = self.info(m, target).start;

        let mut pos = 0;
        while pos < self.alive.len() {
            let i = self.alive[pos];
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
                        self.apply_result(m, Tgt::Nest(i, 0), HitResult::Miss, out);
                    }
                }
                HitObjectKind::Spinner(_) => {}
            }
        }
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
            Tgt::Top(i) => self.objs[i].res = Some(res),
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
                    HitObjectKind::Slider(_) => (HitResult::IgnoreHit, 0.0, HealthClass::Slider),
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
                let (max_result, max_offset) = match n.kind {
                    osu_core::NestedKind::Head => (HitResult::Great, Self::windows(&m.objects[i]).miss),
                    osu_core::NestedKind::Tick | osu_core::NestedKind::Repeat => (HitResult::LargeTickHit, 0.0),
                    osu_core::NestedKind::Tail => (HitResult::SliderTailHit, 0.0),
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

    /// lazer: DrawableHitObject.ApplyResult. The result is applied at `Time.Current`; the hit policy sees it first
    /// (lazer: OsuPlayfield subscribes to the result event before the score processor does), so forced misses of
    /// earlier objects come before this result in the output.
    fn apply_result(&mut self, m: &PlayableBeatmap, target: Tgt, ty: HitResult, out: &mut Vec<Judgement>) {
        debug_assert!(self.result_of(target).is_none());

        self.set_result(target, Res { ty, raw: self.now });

        if Self::is_blocker(m, target) {
            self.handle_hit(m, target, out);
        }

        let info = self.info(m, target);
        let time_offset = (self.now - info.end).min(info.max_offset);

        // lazer: Player wires `HealthProcessor.ApplyResult` before `ScoreProcessor.ApplyResult`. A result that comes after
        // an enforced failure changes neither (`FailedAtJudgement`).
        let failed_before = self.health.is_failed();
        let (health_before, health_change, health) = self.health.apply(ty, info.max_result, info.health_class, info.new_combo, info.last_in_combo, self.now);

        if !failed_before {
            self.score.apply(ty, info.max_result);
        }

        out.push(Judgement {
            index: info.index,
            nested: info.nested,
            nested_index: info.nested_index,
            time: info.start,
            time_offset,
            result: ty,
            max_result: info.max_result,
            total_score: self.score.total_score(),
            combo: self.score.combo,
            health_before,
            health_change,
            health,
        });
    }

    // ---------------------------------------------------------------------------------------------
    // Sliders
    // ---------------------------------------------------------------------------------------------

    /// One update pass over a slider, in the order lazer updates its drawable children:
    /// `SliderInputManager` (tracking), then ticks, repeats, tail, then the head, then the slider itself.
    fn update_slider(&mut self, m: &PlayableBeatmap, i: usize, s: &Slider, out: &mut Vec<Judgement>) {
        // lazer: SliderInputManager.Update.
        let expanded = self.objs[i].slider.as_ref().expect("slider").tracking;
        let valid = self.is_mouse_in_follow_area(m, i, s, expanded);
        self.update_tracking(m, i, s, valid);

        // lazer: DrawableSlider children: ticks, then repeats, then the tail are in separate containers,
        // in that order, and the head is in its own container after them.
        for kind in [osu_core::NestedKind::Tick, osu_core::NestedKind::Repeat, osu_core::NestedKind::Tail] {
            for k in 0..s.nested.len() {
                if s.nested[k].kind == kind {
                    self.check_nested(m, i, s, k, out);
                }
            }
        }

        // The head: DrawableSliderHead.CheckForResult.
        self.hit_circle(m, Tgt::Nest(i, 0), false, out);

        // lazer: DrawableSlider.UpdateAfterChildren -> UpdateResult(false).
        self.check_slider_result(m, i, s, out);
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
            self.apply_result(m, target, max.min_result(), out);
        }
    }

    /// lazer: DrawableSlider.CheckForResult (non-classic behaviour).
    fn check_slider_result(&mut self, m: &PlayableBeatmap, i: usize, s: &Slider, out: &mut Vec<Judgement>) {
        if self.objs[i].res.is_some() {
            return;
        }

        let tail = s.nested.len() - 1;

        if self.result_of(Tgt::Nest(i, tail)).is_none() || self.now < s.end_time {
            return;
        }

        let d = self.objs[i].slider.as_ref().expect("slider");
        let any_hit = d.nested.iter().any(|r| r.is_some_and(|r| r.ty.is_hit()));
        let ty = if any_hit { HitResult::IgnoreHit } else { HitResult::IgnoreMiss };

        self.apply_result(m, Tgt::Top(i), ty, out);
    }

    /// lazer: SliderInputManager.IsMouseInFollowArea.
    fn is_mouse_in_follow_area(&self, m: &PlayableBeatmap, i: usize, s: &Slider, expanded: bool) -> bool {
        let d = self.objs[i].slider.as_ref().expect("slider");
        let Some(mouse) = d.mouse else { return false };
        let o = &m.objects[i];
        let radius = follow_radius(o, expanded);

        let follow_progress = ((self.now - s.start_time) / s.duration()).clamp(0.0, 1.0);
        let follow_pos = s.curve_position_at(follow_progress);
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

        for k in 0..s.nested.len() {
            let target = Tgt::Nest(i, k);

            if self.result_of(target).is_some() {
                continue;
            }

            if s.nested[k].start_time > self.now {
                break;
            }

            let max = self.info(m, target).max_result;
            let ty = if all_ticks_in_range { max } else { max.min_result() };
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
        let rate = m.mods.rate;
        let pressed = self.pressed[0] || self.pressed[1];
        let judged = self.objs[i].res.is_some();
        let spinnable = o.start_time <= now && o.end_time > now;

        let d = self.objs[i].spinner.as_mut().expect("spinner");

        // DrawableSpinner.Update
        d.tracking = spinnable && !judged && pressed;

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

/// lazer: DrawableSpinner.progressUnclamped, clamped. `total_rotation / 360 / spins_required` in float.
fn spinner_progress(total_rotation: f32, spins_required: i32) -> f32 {
    if spins_required == 0 {
        // some spinners are so short they can't require an integer spin count. these become implicitly hit.
        return 1.0;
    }

    (total_rotation / 360.0 / spins_required as f32).clamp(0.0, 1.0)
}

/// float.RadiansToDegrees.
fn radians_to_degrees(radians: f32) -> f32 {
    (radians * 180.0) / std::f32::consts::PI
}

/// The radius of a hit receptor on the playfield. lazer: the receptor is 128 wide with a corner radius of 64,
/// scaled by the object's scale.
fn receptor_radius(o: &HitObject) -> f32 {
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
