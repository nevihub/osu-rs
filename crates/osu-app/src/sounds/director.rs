//! Decides which sounds to start and stop, and when. No audio device in here: it turns what the judge says into
//! [`SoundEvent`]s, and whoever owns the audio engine (or a test) carries them out.
//!
//! Ported from lazer's drawables (STRONG: read in the source, not an oracle output):
//! - A circle, slider head, tick or repeat plays its samples when it is judged a hit, at the moment of the
//!   judgement (`DrawableHitObject.UpdateState` -> `PlaySamples` on `ArmedState.Hit`). A miss plays nothing.
//! - A slider plays its tail samples when the slider itself ends as a hit and its tail was hit
//!   (`DrawableSlider.PlaySamples`; the tail circle plays nothing). That is at the end time, not the tail's time.
//! - A spinner plays its samples when it ends as a hit. Each bonus tick plays the bonus sound when it is hit; every
//!   full spin after the ticks run out plays the max bonus sound (`DrawableSpinner.updateBonusScore`).
//! - A slider loops its sliding samples from its start for as long as it is tracked, the balance following the
//!   ball (`DrawableSlider.Update`).
//! - A spinner loops its spinning sample from the first time `SpinnerRotationTracker.IsSpinning` is true; the volume
//!   goes to 1 over 300 ms when spinning starts and to 0 over 240 ms when it stops, the volume snaps to 0 when the
//!   spinner is judged (the hit state clears the children's transforms) and the loop stops 240 ms after, and the frequency follows the spin progress (`DrawableSpinner.Update`).
//! - The combo break sound plays when the combo drops to 0 from more than 20, or the first time it drops at all
//!   when `AlwaysPlayFirstComboBreak` is on (`ComboEffects`); while the judge catches up (samples disabled) the
//!   break is noted but not played, and rewinding before the first break's time (or a seek) makes the next one first again.
//! - While play is paused, loops are stopped (`PausableSkinnableSound.SamplePlaybackDisabledChanged`); one-shots
//!   already started play out.

use super::plan::{playback_balance, SoundPlan, Span};
use osu_core::{HitObjectKind, PlayableBeatmap};
use osu_judge::{Judge, Judgement, NestedKind};
use std::sync::Arc;

/// lazer: `DrawableSpinner.spinning_sample_modulated_base_frequency` (a float constant).
const SPIN_BASE: f32 = 20_000.0 / 44_100.0;
/// lazer: `spinning_sample_modulaton_ratio`.
const SPIN_RATIO: f32 = 40_000.0 / 44_100.0;
/// lazer: `spinning_sample_modulated_max_frequency`.
const SPIN_MAX: f32 = 100_000.0 / 44_100.0;
/// lazer: `SpinnerRotationTracker`: `IsSpinning` while the disc is more than this many degrees from where the cursor is.
const SPINNING_DEGREES: f32 = 10.0;
/// lazer: the damping base of the disc rotation (`Interpolation.Damp(Rotation, currentRotation, 0.99, elapsed)`).
const DISC_DAMP: f64 = 0.99;
/// lazer: `spinningSample.VolumeTo(1, 300)`.
const SPIN_FADE_IN_MS: f64 = 300.0;
/// lazer: `fade_out_duration`: the volume fade and the time the loop outlives the judged spinner.
const SPIN_FADE_OUT_MS: f64 = 240.0;
/// lazer: `ComboEffects`: the combo has to be above this for its break to sound.
const COMBO_BREAK_ABOVE: u32 = 20;

/// Names a loop: the object and which of its looping samples (a slider has up to two).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LoopKey {
    pub object: u32,
    pub part: u8,
}

/// What to do with the audio engine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SoundEvent {
    /// Play the cue once.
    Shot { cue: u32 },
    LoopStart { key: LoopKey, cue: u32, volume: f32, balance: f32, ratio: f32 },
    LoopSet { key: LoopKey, volume: f32, balance: f32, ratio: f32 },
    LoopStop { key: LoopKey },
}

/// A [`SoundEvent`] and the map time of the update that raised it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimedSound {
    pub time: f64,
    pub event: SoundEvent,
}

#[derive(Clone, Copy, Default)]
struct Slide {
    running: bool,
    /// lazer: `slidingSample.Balance` of the slider's pooled `DrawableSlider`: what was last set on it, which can be
    /// from another slider that used the drawable before.
    balance: f32,
    /// Whether the slider is alive, i.e. holds a pooled drawable.
    alive: bool,
    /// What the slider's `SliderInputManager` held after the last pass (`DrawableSlider.Update` reads it one pass later).
    seen_tracking: bool,
}

#[derive(Clone, Copy)]
struct Spin {
    /// lazer: `spinningSample.RequestedPlaying`.
    requested: bool,
    running: bool,
    /// lazer: `RotationTracker.IsSpinning`.
    spinning: bool,
    /// lazer: `SpinnerRotationTracker.Rotation`, the damped disc, in degrees.
    disc: f32,
    /// The volume transform: from, to, start time, duration.
    from: f32,
    to: f32,
    t0: f64,
    dur: f64,
    /// Judged: the loop stops at this time (NaN until then).
    stop_at: f64,
    done: bool,
    completed: i32,
    last_volume: f32,
    last_ratio: f32,
    /// lazer: `DrawableSpinner.progressUnclamped` as the previous pass left it. `DrawableSpinner.Update` sets the sample's
    /// frequency before the rotation tracker (a child) moves the rotation in the same pass.
    prev_progress: f32,
}

impl Default for Spin {
    fn default() -> Self {
        Spin {
            requested: false,
            running: false,
            spinning: false,
            disc: 0.0,
            from: 0.0,
            to: 0.0,
            t0: 0.0,
            dur: 1.0,
            stop_at: f64::NAN,
            done: false,
            completed: 0,
            last_volume: -1.0,
            last_ratio: -1.0,
            prev_progress: 0.0,
        }
    }
}

impl Spin {
    /// The value of lazer's volume transform at `t` (linear from where it was when it was set).
    fn vol(&self, t: f64) -> f32 {
        let k = ((t - self.t0) / self.dur).clamp(0.0, 1.0) as f32;
        self.from + (self.to - self.from) * k
    }

    fn ramp(&mut self, t: f64, to: f32, dur: f64) {
        self.from = self.vol(t);
        self.to = to;
        self.t0 = t;
        self.dur = dur;
    }
}

/// See the module docs.
pub struct Director {
    plan: Arc<SoundPlan>,
    map: Arc<PlayableBeatmap>,
    sliders: crate::object_window::ObjectWindow,
    /// Start-ordered prefix whose drawables and delayed tracking are both gone.
    first_slider: usize,
    spinners: crate::object_window::ObjectWindow,
    longest_slider: f64,
    longest_spinner: f64,
    slides: Vec<Slide>,
    /// lazer: the `Balance` of each free `DrawableSlider` in its pool (`DrawablePool` is a stack: the drawable freed last
    /// is rented first; a drawable that was never used has 0).
    free_balances: Vec<f32>,
    longest_preempt: f64,
    spins: Vec<Spin>,
    /// Objects whose `slides`/`spins` entry may be non-default since the last `reset`, each at most once
    /// (kept in sync with `touch_flags`): `reset` restores only these, so a short practice loop does not
    /// pay for the whole map. Every writer of a slide/spin marks its object first (see `mark_touched`).
    /// An object is a slider xor a spinner, so resetting both entries of a touched object is a no-op for
    /// the kind it is not.
    touched: Vec<u32>,
    touch_flags: Vec<bool>,
    /// Objects with a running loop.
    running: Vec<u32>,
    combo: u32,
    /// lazer: `ComboEffects.firstBreakTime`.
    first_break_time: Option<f64>,
    last_time: f64,
    /// Judgements that named a part the map does not have (a bug if not 0).
    pub unmatched: u32,
}

/// Records object `i` in `touched` (once, via `flags`) for the next `reset`: the caller is about to write
/// the slide/spin of `i`, and `reset` restores exactly the recorded objects. Taking the two fields rather
/// than `&mut Director` lets callers mark while another field is borrowed. Invariant: a non-default
/// slide/spin is always recorded, so untouched entries still hold the defaults `Director::new` gave them.
fn mark_touched(touched: &mut Vec<u32>, flags: &mut [bool], i: usize) {
    if let Some(f) = flags.get_mut(i)
        && !*f
    {
        *f = true;
        touched.push(i as u32);
    }
}

impl Director {
    pub fn new(map: Arc<PlayableBeatmap>, plan: Arc<SoundPlan>) -> Self {
        let mut sliders = Vec::new();
        let mut spinners = Vec::new();
        let (mut longest_slider, mut longest_spinner) = (0.0f64, 0.0f64);
        for (i, o) in map.objects.iter().enumerate() {
            match &o.kind {
                HitObjectKind::Slider(_) => {
                    sliders.push(i as u32);
                    longest_slider = longest_slider.max(o.end_time - o.start_time);
                }
                HitObjectKind::Spinner(_) => {
                    spinners.push(i as u32);
                    longest_spinner = longest_spinner.max(o.end_time - o.start_time);
                }
                HitObjectKind::Circle => {}
            }
        }
        let n = map.objects.len();
        let sliders_n = sliders.len();
        let longest_preempt = map.objects.iter().map(|o| o.time_preempt).fold(0.0, f64::max);
        Self {
            plan,
            sliders: crate::object_window::ObjectWindow::new(&map, sliders),
            first_slider: 0,
            spinners: crate::object_window::ObjectWindow::new(&map, spinners),
            map,
            longest_slider,
            longest_spinner,
            slides: vec![Slide::default(); n],
            free_balances: Vec::with_capacity(sliders_n),
            longest_preempt,
            spins: vec![Spin::default(); n],
            touched: Vec::with_capacity(n),
            touch_flags: vec![false; n],
            running: Vec::with_capacity(8),
            combo: 0,
            first_break_time: None,
            last_time: f64::NEG_INFINITY,
            unmatched: 0,
        }
    }

    fn shot(&self, span: Span, time: f64, out: &mut Vec<TimedSound>) {
        for c in span.range() {
            out.push(TimedSound { time, event: SoundEvent::Shot { cue: c as u32 } });
        }
    }

    /// Stops the loops of object `i` and forgets that it runs them.
    fn stop_loops(&mut self, i: usize, time: f64, out: &mut Vec<TimedSound>) {
        mark_touched(&mut self.touched, &mut self.touch_flags, i);
        let n = self.plan.objects[i].looping.len;
        for part in 0..n {
            out.push(TimedSound { time, event: SoundEvent::LoopStop { key: LoopKey { object: i as u32, part: part as u8 } } });
        }
        self.running.retain(|&r| r as usize != i);
        self.slides[i].running = false;
        self.spins[i].running = false;
    }

    /// Play is paused: every loop stops (a spinner's resumes, as lazer's does). Nothing else changes.
    pub fn pause(&mut self, time: f64, out: &mut Vec<TimedSound>) {
        while let Some(&i) = self.running.last() {
            self.stop_loops(i as usize, time, out);
        }
    }

    /// Restart or seek. `time` timestamps loop stops, which can be later than the next attempt’s first pass.
    pub fn reset(&mut self, time: f64, out: &mut Vec<TimedSound>) {
        // `pause` stops the running loops (marking them touched), so they are restored below too.
        self.pause(time, out);
        // Only objects touched since the last reset can hold a non-default slide/spin (see
        // `mark_touched`), so a short practice loop restores the handful it played, not the
        // whole map. Untouched entries still hold the defaults `new` gave them.
        for k in 0..self.touched.len() {
            let i = self.touched[k] as usize;
            self.slides[i] = Slide::default();
            self.spins[i] = Spin::default();
            self.touch_flags[i] = false;
        }
        self.touched.clear();
        self.first_slider = 0;
        self.free_balances.clear();
        self.combo = 0;
        self.first_break_time = None;
        self.last_time = f64::NEG_INFINITY;
    }

    /// One update of the judge at `time` has raised `raised`: what sounds follow.
    pub fn on_update(&mut self, time: f64, judge: &Judge, raised: &[Judgement], out: &mut Vec<TimedSound>) {
        self.on_pass(time, judge, raised, out, false);
    }

    // lazer: osu.Game/Skinning/PausableSkinnableSound.cs PausableSkinnableSound.Play
    pub(crate) fn on_pass(&mut self, time: f64, judge: &Judge, raised: &[Judgement], out: &mut Vec<TimedSound>, samples_disabled: bool) {
        let dt = if self.last_time.is_finite() { (time - self.last_time).max(0.0) } else { 0.0 };
        self.on_judgements(time, judge, raised, out, samples_disabled);
        self.update_spinners(time, dt, judge, raised, out, samples_disabled);
        self.update_sliders(time, judge, raised, out, samples_disabled);
        self.last_time = self.last_time.max(time);
    }

    /// Play the press now, without advancing the continuous slider and spinner samples.
    pub(crate) fn on_input(&mut self, time: f64, judge: &Judge, raised: &[Judgement], out: &mut Vec<TimedSound>) {
        self.on_judgements(time, judge, raised, out, false);
        for j in raised {
            if j.nested == Some(NestedKind::Head) && j.result.is_hit() {
                mark_touched(&mut self.touched, &mut self.touch_flags, j.index);
                self.slides[j.index].seen_tracking = judge.slider_tracking(j.index).unwrap_or(false);
            }
        }
    }

    fn on_judgements(&mut self, time: f64, judge: &Judge, raised: &[Judgement], out: &mut Vec<TimedSound>, samples_disabled: bool) {
        for j in raised {
            if !samples_disabled {
                self.judged(time, j, judge, out);
            }
            // lazer: ComboEffects uses SkinnableSound for combo breaks.
            self.combo_result(time, j.combo, samples_disabled, out);
        }
    }

    fn judged(&mut self, time: f64, j: &Judgement, judge: &Judge, out: &mut Vec<TimedSound>) {
        let map = Arc::clone(&self.map);
        let plan = Arc::clone(&self.plan);
        let o = &map.objects[j.index];
        let cues = &plan.objects[j.index];
        let hit = j.result.is_hit();
        match (&o.kind, j.nested) {
            (HitObjectKind::Circle | HitObjectKind::Spinner(_), None) if hit => self.shot(cues.hit, time, out),
            (HitObjectKind::Slider(_), Some(NestedKind::Head | NestedKind::Tick | NestedKind::Repeat)) if hit => {
                match j.nested_index.and_then(|k| cues.parts.get(k)) {
                    Some(&span) => self.shot(span, time, out),
                    None => self.unmatched += 1,
                }
            }
            (HitObjectKind::Slider(s), None) if hit => {
                // lazer: DrawableSlider.PlaySamples: `!TailCircle.SamplePlaysOnlyOnHit || TailCircle.IsHit`. The tail plays only on a hit,
                // unless the Classic mod's AlwaysPlayTailSample is on (OsuModClassic: `tail.SamplePlaysOnlyOnHit = !AlwaysPlayTailSample`).
                let tail_hit = judge.slider_nested_result(j.index, s.nested.len() - 1).is_some_and(|(r, _)| r.is_hit());
                let always = self.map.mods.classic.is_some_and(|c| c.always_play_tail_sample);
                if tail_hit || always {
                    self.shot(cues.tail, time, out);
                }
            }
            (HitObjectKind::Spinner(sp), Some(NestedKind::SpinnerTick)) if hit => match j.nested_index.and_then(|k| sp.ticks.get(k)) {
                Some(t) if t.bonus => self.shot(cues.bonus, time, out),
                Some(_) => {}
                None => self.unmatched += 1,
            },
            _ => {}
        }
    }

    /// lazer: `ComboEffects.onComboChange`, fed with the combo the score processor holds after each result.
    /// `samples_disabled` is the judge catching up (or a seek's passes): the break is noted as the first one
    /// but not played, as lazer's `onComboChange` under `SamplePlaybackDisabled` does. A seek resets the flag
    /// outright ([`Director::reset`]); rewinding before the first break's time clears it here.
    fn combo_result(&mut self, time: f64, new: u32, samples_disabled: bool, out: &mut Vec<TimedSound>) {
        // lazer: ComboEffects.onComboChange: `if (gameplayClock.CurrentTime < firstBreakTime) firstBreakTime = null;`
        if self.first_break_time.is_some_and(|t| time < t) {
            self.first_break_time = None;
        }
        let old = self.combo;
        self.combo = new;
        if old != new && new == 0 && (old > COMBO_BREAK_ABOVE || (self.plan.always_play_first_combo_break && self.first_break_time.is_none())) {
            self.first_break_time = Some(time);
            // lazer: ComboEffects.onComboChange: `if (samplePlaybackDisabler?.SamplePlaybackDisabled.Value == true) return;`
            if !samples_disabled
                && let Some(c) = self.plan.combo_break
            {
                out.push(TimedSound { time, event: SoundEvent::Shot { cue: c } });
            }
        }
    }

    pub(crate) fn update_sliders(&mut self, time: f64, judge: &Judge, raised: &[Judgement], out: &mut Vec<TimedSound>, samples_disabled: bool) {
        // A slide loop whose slider ended stops, even when the update that notices is far later (a stall): the window
        // below only looks at sliders that started lately, so a long gap would leave this one looping.
        let mut k = 0;
        while k < self.running.len() {
            let i = self.running[k] as usize;
            if self.slides[i].running && time > self.map.objects[i].end_time + 1000.0 {
                self.stop_loops(i, time, out);
            } else {
                k += 1;
            }
        }
        // A slider holds a pooled drawable from the moment it is alive (before its start) until it is dead.
        let window = self.sliders.range(&self.map, time - self.longest_slider - 1000.0, time + self.longest_preempt);
        // A restart or seek resets the cursor. Also honour a backward
        // on_update from a caller replaying an earlier judge state.
        self.first_slider = if time < self.last_time { window.start } else { self.first_slider.max(window.start) };
        for n in self.first_slider..window.end {
            let i = self.sliders.ids()[n] as usize;
            let objs = &self.map.objects;
            let plan = &self.plan;
            mark_touched(&mut self.touched, &mut self.touch_flags, i);
            let (HitObjectKind::Slider(s), looping) = (&objs[i].kind, plan.objects[i].looping) else { continue };
            let alive = judge.holds_drawable(i);
            if alive != self.slides[i].alive {
                self.slides[i].alive = alive;
                if alive {
                    self.slides[i].balance = self.free_balances.pop().unwrap_or(0.0);
                } else {
                    self.free_balances.push(self.slides[i].balance);
                }
            }
            // lazer: `DrawableSlider.Update` copies `SliderInputManager.Tracking` into `Tracking` before the manager (its child)
            // updates, so the sample sees what the manager held after the previous pass; a head hit in this pass's input updates the
            // manager at once (PostProcessHeadJudgement), before that copy.
            let manager = judge.slider_tracking(i).unwrap_or(false);
            if raised.iter().any(|j| j.index == i && j.nested == Some(NestedKind::Head) && j.result.is_hit()) {
                self.slides[i].seen_tracking = manager;
            }
            let tracking = std::mem::replace(&mut self.slides[i].seen_tracking, manager);
            // A result alone is too early: the loop sees the previous pass's
            // tracking and the pooled balance is returned only at fade-out.
            // Later sliders can finish first, so only drop a contiguous prefix.
            if n == self.first_slider && !alive && !tracking && !manager && !self.slides[i].running
                && time > objs[i].end_time && (judge.object_result(i).is_some() || judge.is_skipped(i))
            {
                self.first_slider += 1;
                continue;
            }
            if looping.len == 0 || judge.is_skipped(i) {
                continue;
            }
            let o = &objs[i];
            // lazer: `Tracking && Time.Current >= StartTime` (the manager's flag drops once the slider is judged and past its end:
            // SliderInputManager.updateTracking `!allJudged || Time.Current <= EndTime`, which the judge's flag follows).
            let want = !samples_disabled && tracking && time >= o.start_time;
            let st = self.slides[i];
            if want {
                // lazer: `DrawableSlider.Update` plays the sample, then sets the balance of the ball's position: the play
                // (and the trace of it) carries the balance the drawable had before.
                let balance = playback_balance(plan.positional, o.stacked_position().x + s.position_at_time(time).x);
                if !st.running {
                    for (part, c) in looping.range().enumerate() {
                        let volume = plan.cues[c].volume;
                        out.push(TimedSound {
                            time,
                            event: SoundEvent::LoopStart { key: LoopKey { object: i as u32, part: part as u8 }, cue: c as u32, volume, balance: st.balance, ratio: 1.0 },
                        });
                    }
                    self.running.push(i as u32);
                    self.slides[i].running = true;
                }
                if balance != st.balance {
                    for (part, c) in looping.range().enumerate() {
                        let volume = plan.cues[c].volume;
                        out.push(TimedSound { time, event: SoundEvent::LoopSet { key: LoopKey { object: i as u32, part: part as u8 }, volume, balance, ratio: 1.0 } });
                    }
                    self.slides[i].balance = balance;
                }
            } else if st.running {
                self.stop_loops(i, time, out);
            }
        }
    }

    fn update_spinners(&mut self, time: f64, dt: f64, judge: &Judge, raised: &[Judgement], out: &mut Vec<TimedSound>, samples_disabled: bool) {
        for n in self.spinners.range(&self.map, time - self.longest_spinner - 2000.0, time) {
            let i = self.spinners.ids()[n] as usize;
            let objs = &self.map.objects;
            let plan = &self.plan;
            mark_touched(&mut self.touched, &mut self.touch_flags, i);
            if self.spins[i].done || judge.is_skipped(i) {
                continue;
            }
            let Some(view) = judge.spinner_view(i) else { continue };
            let o = &objs[i];
            let cues = &plan.objects[i];

            // Extra spins after the ticks ran out: `maxBonusSample.Play()` for each. The spins that found a tick left
            // are the hit tick judgements of this very update.
            let st = &mut self.spins[i];
            if !samples_disabled && view.completed_spins > st.completed {
                let used = raised.iter().filter(|j| j.index == i && j.nested == Some(NestedKind::SpinnerTick) && j.result.is_hit()).count() as i32;
                for _ in 0..(view.completed_spins - st.completed - used).max(0) {
                    for c in cues.bonus_max.range() {
                        out.push(TimedSound { time, event: SoundEvent::Shot { cue: c as u32 } });
                    }
                }
            }
            st.completed = view.completed_spins;

            let st = &mut self.spins[i];
            // lazer: `DrawableHitObject.updateState` (the spinner's hit state, in the parent's `Update` that judges it) rewinds and clears every
            // transform of the children (`ApplyTransformsAt(double.MinValue, true)` then `RemoveTransformsAfter`), which sets the spinning
            // sample's `Volume` back to its initial 0 at once; the `isSpinning?.TriggerChange()` that follows only starts a fade of a volume that
            // is already 0 (the rotation tracker, a child, flips `IsSpinning` to false later in this very pass). The loop is cut at the end, not faded.
            if st.stop_at.is_nan()
                && let Some((_, judged)) = judge.object_result(i)
            {
                st.from = 0.0;
                st.to = 0.0;
                st.t0 = time;
                st.dur = 1.0;
                st.stop_at = judged + SPIN_FADE_OUT_MS;
            }
            let progress_before = std::mem::replace(&mut st.prev_progress, view.progress_unclamped);
            // lazer: IsSpinning is set before the disc catches up with the cursor, so it sees last update's disc.
            let spinnable = o.start_time <= time && o.end_time > time;
            let spinning = spinnable && (view.rotation - st.disc).abs() > SPINNING_DEGREES;
            if spinning != st.spinning {
                st.spinning = spinning;
                if spinning {
                    st.requested = true;
                    st.ramp(time, 1.0, SPIN_FADE_IN_MS);
                } else {
                    st.ramp(time, 0.0, SPIN_FADE_OUT_MS);
                }
            }
            st.disc += ((f64::from(view.rotation) - f64::from(st.disc)) * (1.0 - DISC_DAMP.powf(dt))) as f32;

            // lazer: the judged spinner's `FadeOut(fade_out_duration).OnComplete` stops the loop (and `Expire` kills it then).
            if !st.stop_at.is_nan() && time >= st.stop_at {
                st.requested = false;
                st.done = true;
                let running = st.running;
                if running {
                    self.stop_loops(i, time, out);
                }
                continue;
            }

            if samples_disabled || !st.requested || cues.looping.len == 0 {
                continue;
            }
            // lazer: DrawableSpinner.Update.
            // lazer: DrawableSpinner.Update uses progressUnclamped for the spinning sample frequency, as the pass before left it.
            let progress = progress_before;
            let ratio = if plan.spinner_frequency_modulate { SPIN_MAX.min(SPIN_BASE + progress * SPIN_RATIO) } else { 1.0 };
            let vol = st.vol(time);
            let c = cues.looping.start as usize;
            let volume = plan.cues[c].volume * vol;
            let key = LoopKey { object: i as u32, part: 0 };
            if !st.running {
                st.running = true;
                st.last_volume = volume;
                st.last_ratio = ratio;
                out.push(TimedSound { time, event: SoundEvent::LoopStart { key, cue: c as u32, volume, balance: 0.0, ratio } });
                self.running.push(i as u32);
            } else if volume != st.last_volume || ratio != st.last_ratio {
                st.last_volume = volume;
                st.last_ratio = ratio;
                out.push(TimedSound { time, event: SoundEvent::LoopSet { key, volume, balance: 0.0, ratio } });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sounds::plan::{Cue, CueKind, ObjectCues, Outcome, PlanStats};
    use osu_judge::{HitResult, JudgementScore};

    /// A map of three circles and a plan whose only cue (0) is the combo break sound.
    fn director(always_first: bool) -> (Director, Judge) {
        let map = Arc::new(osu_core::load_playable(
            b"osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0\n256,192,2000,1,0\n256,192,3000,1,0\n",
            &osu_core::Mods::none(),
        ).unwrap());
        let mut plan = test_plan(map.objects.len(), CueKind::ComboBreak);
        plan.always_play_first_combo_break = always_first;
        let judge = Judge::new(Arc::clone(&map));
        (Director::new(map, Arc::new(plan)), judge)
    }

    fn test_plan(objects: usize, kind: CueKind) -> SoundPlan {
        SoundPlan {
            cues: vec![Cue { kind, outcome: Outcome::NotFound, file: None, lookup: "test".into(), volume: 1.0, balance: 0.0 }],
            files: Vec::new(),
            objects: vec![ObjectCues::default(); objects],
            combo_break: (kind == CueKind::ComboBreak).then_some(0),
            positional: 0.0,
            always_play_first_combo_break: false,
            spinner_frequency_modulate: false,
            stats: PlanStats::default(),
        }
    }

    fn overlapping_slides() -> (Director, Judge) {
        let map = Arc::new(osu_core::load_playable(
            b"osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n100,100,1000,2,0,L|380:100,2,280\n300,300,1200,2,0,L|328:300,1,28\n100,100,5000,2,0,L|380:100,1,280\n",
            &osu_core::Mods::none(),
        ).unwrap());
        let mut plan = test_plan(map.objects.len(), CueKind::Hit(osu_core::SampleName::SliderSlide));
        plan.positional = 1.0;
        for (obj, cues) in map.objects.iter().zip(&mut plan.objects) {
            let HitObjectKind::Slider(slider) = &obj.kind else { unreachable!() };
            cues.parts.resize(slider.nested.len(), Span::default());
            cues.looping = Span { start: 0, len: 1 };
        }
        let judge = Judge::new(Arc::clone(&map));
        (Director::new(map, Arc::new(plan)), judge)
    }

    fn slide_pass(d: &mut Director, judge: &mut Judge, t: f64, held: bool) -> Vec<TimedSound> {
        let mut raised = Vec::new();
        let mut out = Vec::new();
        judge.update(t, osu_core::Vec2::new(100.0, 100.0), held, false, &mut raised);
        d.on_update(t, judge, &raised, &mut out);
        out
    }

    #[test]
    fn a_finished_short_slider_does_not_retire_the_long_one_before_it() {
        let (mut d, mut judge) = overlapping_slides();
        slide_pass(&mut d, &mut judge, 990.0, false);
        let start = slide_pass(&mut d, &mut judge, 1000.0, true);
        assert!(matches!(start[0].event, SoundEvent::LoopStart { key: LoopKey { object: 0, .. }, .. }));
        let mut out = Vec::new();
        d.pause(1010.0, &mut out);
        assert!(matches!(out[0].event, SoundEvent::LoopStop { .. }));
        assert!(matches!(slide_pass(&mut d, &mut judge, 1020.0, true)[0].event, SoundEvent::LoopStart { .. }));
        for t in (1040..=2200).step_by(20) {
            slide_pass(&mut d, &mut judge, f64::from(t), false);
        }
        assert!(judge.holds_drawable(0) && !judge.holds_drawable(1));
        assert_eq!(d.first_slider, 0);
        for t in (2220..=3800).step_by(20) {
            slide_pass(&mut d, &mut judge, f64::from(t), false);
        }
        assert_eq!(d.first_slider, 2);
        assert!(d.running.is_empty());
        assert_eq!(d.free_balances.len() + usize::from(d.slides[2].alive), 2);
        d.reset(3800.0, &mut out);
        judge.reset();
        assert_eq!(d.first_slider, 0);
        slide_pass(&mut d, &mut judge, 990.0, false);
        assert_eq!(slide_pass(&mut d, &mut judge, 1000.0, true), start);
    }

    #[test]
    fn a_backward_pass_revisits_expired_slider_sounds() {
        let (mut d, mut judge) = overlapping_slides();
        slide_pass(&mut d, &mut judge, 990.0, false);
        let start = slide_pass(&mut d, &mut judge, 1000.0, true);
        assert!(matches!(start[0].event, SoundEvent::LoopStart { .. }));
        // A stall ends the old loop even when it falls entirely outside the window.
        let stop = slide_pass(&mut d, &mut judge, 4500.0, false);
        assert!(stop.iter().any(|s| matches!(s.event, SoundEvent::LoopStop { .. })));
        assert!(d.first_slider > 0);
        judge.reset();
        slide_pass(&mut d, &mut judge, 990.0, false);
        let restarted = slide_pass(&mut d, &mut judge, 1000.0, true);
        assert!(matches!(restarted.first().map(|s| s.event), Some(SoundEvent::LoopStart { .. })));
    }

    fn judgement(index: usize, result: HitResult, combo: u32) -> Judgement {
        Judgement {
            index,
            nested: None,
            nested_index: None,
            time: 0.0,
            end_time: 0.0,
            time_offset: 0.0,
            result,
            max_result: result,
            total_score: 0,
            combo,
            health_before: 0.0,
            health_change: 0.0,
            health: 0.0,
            gameplay_rate: 1.0,
            position: None,
            score: JudgementScore::default(),
        }
    }

    fn breaks(out: &[TimedSound]) -> usize {
        out.iter().filter(|s| s.event == SoundEvent::Shot { cue: 0 }).count()
    }

    /// lazer: ComboEffects.onComboChange does not play while sample playback is disabled (the judge catching up,
    /// Player.updateSampleDisabledState), but the break still counts as the first one.
    #[test]
    fn a_break_during_catchup_is_not_played_but_counts_as_first() {
        let (mut d, judge) = director(true);
        let mut out = Vec::new();
        // a live small combo builds, then breaks: the first break plays (AlwaysPlayFirstComboBreak)
        d.on_pass(100.0, &judge, &[judgement(0, HitResult::Great, 5)], &mut out, false);
        d.on_pass(200.0, &judge, &[judgement(1, HitResult::Miss, 0)], &mut out, false);
        assert_eq!(breaks(&out), 1, "the live first break plays");
        out.clear();
        // catch-up (samples disabled): a combo of 30 breaks without a sound
        d.on_pass(300.0, &judge, &[judgement(1, HitResult::Great, 30)], &mut out, true);
        d.on_pass(400.0, &judge, &[judgement(2, HitResult::Miss, 0)], &mut out, true);
        assert_eq!(breaks(&out), 0, "no combo-break sound while catching up: {out:?}");
        out.clear();
        // live again: a small combo breaks, but the first break is spent (even though it was silent)
        d.on_pass(500.0, &judge, &[judgement(2, HitResult::Great, 3)], &mut out, false);
        d.on_pass(600.0, &judge, &[judgement(2, HitResult::Miss, 0)], &mut out, false);
        assert_eq!(breaks(&out), 0, "the silent catch-up break was the first break");
        out.clear();
        // a big combo still breaks out loud
        d.on_pass(700.0, &judge, &[judgement(2, HitResult::Great, 25)], &mut out, false);
        d.on_pass(800.0, &judge, &[judgement(2, HitResult::Miss, 0)], &mut out, false);
        assert_eq!(breaks(&out), 1, "combo over 20 always breaks out loud");
    }

    /// lazer: ComboEffects.onComboChange clears `firstBreakTime` when the clock is before it (rewinding), and a
    /// seek (Director::reset) starts the first-break flag afresh.
    #[test]
    fn rewinding_before_the_first_break_and_seeking_reset_it() {
        let (mut d, judge) = director(true);
        let mut out = Vec::new();
        d.on_pass(900.0, &judge, &[judgement(0, HitResult::Great, 5)], &mut out, false);
        d.on_pass(1000.0, &judge, &[judgement(1, HitResult::Miss, 0)], &mut out, false);
        assert_eq!(breaks(&out), 1, "the first break at 1000 plays");
        out.clear();
        // rewound to before 1000: the next break is the first again
        d.on_pass(400.0, &judge, &[judgement(1, HitResult::Great, 4)], &mut out, false);
        d.on_pass(500.0, &judge, &[judgement(2, HitResult::Miss, 0)], &mut out, false);
        assert_eq!(breaks(&out), 1, "rewinding before the first break time makes the next break the first again");
        out.clear();
        // a seek resets it too
        d.reset(0.0, &mut out);
        d.on_pass(100.0, &judge, &[judgement(0, HitResult::Great, 2)], &mut out, false);
        d.on_pass(200.0, &judge, &[judgement(1, HitResult::Miss, 0)], &mut out, false);
        assert_eq!(breaks(&out), 1, "after a seek the next small break is the first again");
    }

    /// A seek/restart (`reset`) restores the slides/spins the attempt touched and nothing else is owed:
    /// pausing first (which stops the loops) must not consume the touched set, an untouched object's
    /// defaults are already right, and a second reset with nothing touched is a no-op.
    #[test]
    fn reset_restores_touched_slides_and_spins_after_a_pause() {
        let (mut d, _judge) = director(true);
        // Object 1 as an entry the updates left behind: a running, balanced slide and a spun-up spinner.
        d.slides[1] = Slide { running: true, balance: 0.5, alive: true, seen_tracking: true };
        d.spins[1] = Spin { requested: true, running: true, disc: 12.0, completed: 3, ..Spin::default() };
        mark_touched(&mut d.touched, &mut d.touch_flags, 1);
        d.running.push(1);
        d.free_balances.push(0.25);
        d.combo = 9;

        let mut out = Vec::new();
        d.pause(100.0, &mut out);
        assert!(d.running.is_empty(), "the pause stopped the loop");
        assert!(!d.slides[1].running && !d.spins[1].running, "pause clears the running flags");
        assert_eq!(d.slides[1].balance, 0.5, "pause alone does not reset the slide");
        assert_eq!(d.touched, [1], "pause must keep the touched set for the reset that follows");

        d.reset(0.0, &mut out);
        assert!(d.touched.is_empty() && d.touch_flags.iter().all(|f| !f), "the reset consumed the touched set");
        assert!(d.free_balances.is_empty() && d.combo == 0, "the pooled balances and combo are forgotten");
        let s = d.slides[1];
        assert!(!s.running && !s.alive && !s.seen_tracking && s.balance == 0.0, "the slide is back to its default");
        let p = d.spins[1];
        assert!(!p.requested && !p.running && !p.spinning && !p.done, "the spinner is back to its default");
        assert_eq!(p.disc, 0.0);
        assert_eq!(p.completed, 0);
        assert!(p.stop_at.is_nan(), "the default stop time is NaN (not yet judged)");

        // A second reset, with nothing touched since, changes nothing and emits nothing new.
        out.clear();
        d.reset(0.0, &mut out);
        assert!(!d.slides[1].alive && d.spins[1].completed == 0);
        assert!(out.is_empty(), "no loops were running, so nothing stops: {out:?}");
    }
}
