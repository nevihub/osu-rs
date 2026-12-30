//! The player's input as of the latest frame, and the place where judging plugs in.

use crate::anim::FollowEvent;
use std::sync::Arc;
use crate::skin::Judgement;
use crate::sounds::TimedSound;
use osu_core::{HitObjectKind, NestedKind, PlayableBeatmap};
use osu_lazer::playfield::{SpinnerStep, TrackingRestore};

/// Everything the judge needs from the player for one frame. Collected by the window loop.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InputFrame {
    /// Latest mouse position in playfield coordinates (osu! pixels). Meaningful when `mouse_seen`.
    pub cursor: [f32; 2],
    /// True once the mouse has moved over the window; until then only the watch/offscreen paths show the auto cursor (a live play seeds it: `seed_pointer`).
    pub mouse_seen: bool,
    pub z: bool,
    pub x: bool,
    pub mouse_left: bool,
    pub mouse_right: bool,
}

impl InputFrame {
    /// A live play starts with the cursor where the player's pointer already is (`at`, playfield coordinates), so it never falls back to
    /// the auto cursor that glides along the objects. Does nothing once a mouse move arrived.
    /// lazer: the gameplay cursor is the OS cursor (`GameplayCursorContainer`); only Auto, Autopilot or a replay move it by themselves.
    pub fn seed_pointer(&mut self, at: [f32; 2]) {
        if !self.mouse_seen {
            self.cursor = at;
            self.mouse_seen = true;
        }
    }

}

/// The result of one hit object: the mark and the map time it was given.
///
/// What counts as "the result" of each kind: a circle's own result, a slider's HEAD result (lazer shows no
/// result for the slider itself; ticks, repeats and tail are in [`Judging::nested`]), a spinner's result.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObjectResult {
    pub kind: Judgement,
    /// Map time of the result: the object's time plus the timing error (a miss: the end of the miss window).
    pub time_ms: f64,
    /// The object was jumped over by a seek and never played: draw it as passed, with no mark.
    pub skipped: bool,
}

/// The result of one slider part (tick, repeat or tail), for its animation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NestedMark {
    pub hit: bool,
    pub time_ms: f64,
}

/// What the follow circle of a slider does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Follow {
    /// Everybody tracks perfectly from start to end (watch mode): the painter animates it from the map.
    Ideal,
    /// The judge's tracking decides: current scale (relative to the ball) and alpha.
    Anim { scale: f32, alpha: f32 },
}

/// A spinner as the player spins it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpinnerLook {
    /// Disc rotation in radians.
    pub rotation: f32,
    /// 0..1 towards the required spins.
    pub progress: f32,
    /// 0 idle .. 1 being spun.
    pub tracking: f32,
    /// lazer: `DrawableSpinner.SpinsPerMinute` (see `osu_lazer::spm::SpmCalculator`).
    pub spm: f64,
    /// lazer: `DrawableSpinner.completedFullSpins`.
    pub completed_spins: i32,
    /// The latest time `completed_spins` changed to a state that shows a bonus (`CurrentBonusScore > 0`), if ever.
    pub bonus: Option<SpinnerBonus>,
    /// The pass at which the body first saw the spinner complete (`LegacySpinner.completed`), if it has.
    pub completed_at: Option<f64>,
    /// The latest hit spinner tick and the alpha the legacy `spin` picture had then: each hit starts a `FadeOut(300)` from
    /// where the picture stood, so a run of ticks keeps stretching the fade. `None` before the first.
    pub spin_fade: Option<(f64, f32)>,
    /// When the latest bonus tick was hit (the legacy glow flashes white), if any.
    pub flash: Option<f64>,
    /// `HitStateUpdateTime`: when the spinner got its result, if it has.
    pub result_at: Option<f64>,
}

/// One update of the spinner's bonus counter: `completedFullSpins` changed and `CurrentBonusScore` was above 0
/// (lazer: LegacySpinner's `completedSpins.BindValueChanged`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpinnerBonus {
    /// Map time of the change.
    pub time_ms: f64,
    /// `DrawableSpinner.CurrentBonusScore` then (the number shown).
    pub score: i32,
    /// `CurrentBonusScore == MaximumBonusScore`.
    pub max: bool,
}

/// One hit with its timing error, for the hit error bar. `error_ms` is early (negative) or late (positive).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitErrorMark {
    pub time_ms: f64,
    pub error_ms: f64,
    /// The result the hit got; colours its line.
    pub kind: Judgement,
}

/// What the HUD shows at one moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HudStats {
    pub combo: u32,
    pub max_combo: u32,
    /// 0..1.
    pub accuracy: f64,
    /// lazer: `ScoreProcessor.TotalScore` (standardised score).
    pub score: u64,
    /// lazer: `ScoreProcessor.GetDisplayScore` for the score display setting in force
    /// (`settings::classic_score`): the classic (stable-style) score when that is on, else `score`.
    pub display_score: u64,
    /// lazer: `HealthProcessor.Health`, 0..1.
    pub health: f64,
    /// Map time of the latest pass that raised a hit (the health display flashes), and the health then.
    /// `NEG_INFINITY` before the first.
    pub last_hit_ms: f64,
    pub last_hit_health: f64,
    /// Map time of the latest result that took health away (`NEG_INFINITY` before the first).
    pub last_miss_ms: f64,
    /// Live read-outs over the hits so far (`None` without a hit).
    pub unstable_rate: Option<f64>,
    pub mean_error_ms: Option<f64>,
}

impl HudStats {
    /// Nothing happened yet: full health, no score.
    pub const fn start() -> Self {
        Self {
            combo: 0,
            max_combo: 0,
            accuracy: 1.0,
            score: 0,
            display_score: 0,
            health: 1.0,
            last_hit_ms: f64::NEG_INFINITY,
            last_hit_health: 1.0,
            last_miss_ms: f64::NEG_INFINITY,
            unstable_rate: None,
            mean_error_ms: None,
        }
    }
}

/// Timing and accuracy of the objects inside the practice section, for one attempt.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SectionStats {
    /// lazer's accuracy formula over the section's judgements (1 when nothing was judged).
    pub accuracy: f64,
    pub misses: u32,
    /// Judgements counted.
    pub judged: u32,
    /// lazer: unstable rate over the section's hits (`None` without a hit).
    pub unstable_rate: Option<f64>,
    /// Signed error in real milliseconds, adjusted by the playback rate at each hit.
    pub mean_error_ms: Option<f64>,
}

impl SectionStats {
    /// True if `self` is a better attempt than `other`: higher accuracy, then fewer misses.
    pub fn beats(&self, other: &SectionStats) -> bool {
        self.accuracy > other.accuracy || (self.accuracy == other.accuracy && self.misses < other.misses)
    }
}

/// One hit's timing: when its object was due and how far off the hit was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitSample {
    /// The object's own time, in map ms.
    pub time_ms: f64,
    /// Hit time minus object time in ms (negative: early).
    pub error_ms: f64,
    /// The result the judge gave this hit (lazer: `HitEvent.Result`).
    pub result: osu_judge::HitResult,
}

/// The numbers of the result screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    /// 0..1.
    pub accuracy: f64,
    pub max_combo: u32,
    pub great: u32,
    pub ok: u32,
    pub meh: u32,
    pub miss: u32,
    pub tick_hit: u32,
    pub tick_miss: u32,
    pub tail_hit: u32,
    pub tail_miss: u32,
    /// lazer: the spinner results (`SmallBonus` / `LargeBonus`) and what a perfect play has.
    pub spinner: crate::scores::SpinnerCounts,
    /// lazer: the number of basic results of a perfect play (`MaximumStatistics`), what the classic score needs; 0: not known.
    pub max_basic: u32,
    /// lazer: the map's full tick total (`MaximumStatistics["large_tick_hit"]`); 0: not known.
    pub max_tick: u32,
    /// lazer: the map's full slider-tail total (`MaximumStatistics["slider_tail_hit"]` / `["small_tick_hit"]`); 0: not known.
    pub max_tail: u32,
    /// Mean timing error of the hits in ms (negative: early). `None` without hits.
    pub mean_error_ms: Option<f64>,
    /// lazer: 10 x the standard deviation of the hit errors divided by the play rate. `None` without hits.
    pub unstable_rate: Option<f64>,
    /// lazer: `ScoreProcessor.TotalScore` at the end.
    pub total_score: u64,
    /// The first moment lazer's health reached the fail condition (map ms), if it did. With `--fail` the play stopped
    /// there; without it the play went on.
    pub would_fail_ms: Option<f64>,
    /// Every hit with a timing error, in the order they were judged (the performance graph's curve).
    pub hit_errors: Arc<[HitSample]>,
    /// lazer: `ScoreInfo.HitEvents` of the play (offsets, results and cursor positions; the results statistics read them).
    pub hit_events: Arc<[osu_judge::HitEvent]>,
    /// stable: the mean of the negative hit errors (`None` when there were none).
    pub early_ms: Option<f64>,
    /// stable: the mean of the positive hit errors (`None` when there were none).
    pub late_ms: Option<f64>,
    /// Map time range the performance graph spans: the first object's start and the last object's end.
    pub span_ms: (f64, f64),
}

/// stable's early and late averages: the mean of the negative errors and the mean of the positive ones. A hit exactly
/// on time is in neither. (lazer's own `HitEventExtensions.CalculateAverageHitError` is the mean over all of them, which
/// is `Summary::mean_error_ms`.)
pub fn early_late(errors: &[HitSample]) -> (Option<f64>, Option<f64>) {
    let mean = |f: fn(f64) -> bool| {
        let v: Vec<f64> = errors.iter().map(|h| h.error_ms).filter(|e| f(*e)).collect();
        (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
    };
    (mean(|e| e < 0.0), mean(|e| e > 0.0))
}

impl Summary {
    /// The result block for the console.
    pub fn print(&self, title: &str) {
        crate::say!("--- result: {title} ---");
        crate::say!("accuracy {:.2}%   max combo {}x", self.accuracy * 100.0, self.max_combo);
        crate::say!("great {}   ok {}   meh {}   miss {}", self.great, self.ok, self.meh, self.miss);
        crate::say!(
            "slider ticks/repeats {} hit {} missed   slider ends {} hit {} missed",
            self.tick_hit, self.tick_miss, self.tail_hit, self.tail_miss
        );
        crate::say!("score {}", self.total_score);
        match self.would_fail_ms {
            Some(t) => crate::say!("lazer would have failed this play at {:.0} ms", t),
            None => crate::say!("lazer would not have failed this play"),
        }
        match (self.mean_error_ms, self.unstable_rate) {
            (Some(m), Some(u)) => crate::say!("mean hit error {m:+.2} ms   unstable rate {u:.2}"),
            _ => crate::say!("no hits: no hit error"),
        }
    }
}

/// The place where judging plugs in. The app asks it for what to show; the judge decides what happened.
pub trait Judging {
    /// Called once per frame with the map time and the latest input.
    fn frame(&mut self, time_ms: f64, input: &InputFrame);

    /// Replay inputs may be applied before the current reference clock time.
    fn replay_frame(&mut self, time_ms: f64, input: &InputFrame, _reference_time: f64) {
        self.frame(time_ms, input);
    }

    /// Pausable beat samples see the reference clock even on the first catch-up pass.
    fn beat_samples_disabled(&self, _reference_time: f64) -> bool {
        false
    }

    /// Called for every input event (a mouse move, a button going down or up), with the map time the event
    /// was received and the input as it is after the event. Events come in order.
    fn input(&mut self, time_ms: f64, input: &InputFrame) {
        self.frame(time_ms, input);
    }

    /// Advance the held state up to, but excluding, a delayed report. Leave the
    /// recorder's next cursor sample for the report at its actual timestamp.
    fn catch_up_before(&mut self, time_ms: f64, held: &InputFrame) {
        self.input(time_ms.next_down(), held);
    }

    /// A live report delivered before the next update advances the gameplay clock.
    /// Preserve each press and release, but leave continuous tracking to the update.
    fn before_update(&mut self, time_ms: f64, input: &InputFrame) {
        self.input(time_ms, input);
    }

    /// Instant restart: forget everything that happened.
    fn reset(&mut self) {}

    /// Practice jump to map time `time_ms`: forget everything; objects before it are not played.
    fn seek(&mut self, _time_ms: f64) {}

    /// [`Judging::reset`] with the given buttons held: they stay held (no press) until released and pressed again.
    fn reset_holding(&mut self, _left: bool, _right: bool) {
        self.reset();
    }

    /// [`Judging::seek`] with the given buttons held, as in [`Judging::reset_holding`].
    fn seek_holding(&mut self, time_ms: f64, _left: bool, _right: bool) {
        self.seek(time_ms);
    }

    /// Rebuilds a replay's judge state from the passes before a seek target: forgets everything,
    /// then replays `passes` in order without skipping earlier objects. Judges that raise effects
    /// discard those from the replayed history instead of emitting them again.
    /// Returns the number of passes up to and including the one that completed the score,
    /// or the full length if play is still in progress.
    fn rebuild_replay(&mut self, passes: &[osu_judge::ReplayFrame]) -> usize {
        self.reset();
        let mut countable = 0;
        for f in passes {
            countable += usize::from(!self.score_completed());
            self.frame(f.time, &InputFrame { cursor: [f.x, f.y], mouse_seen: true, z: f.left, x: f.right, mouse_left: false, mouse_right: false });
        }
        countable
    }

    /// While paused no input is judged.
    fn set_paused(&mut self, _paused: bool) {}

    /// The speed of play (1.0 normal), for results measured in real time.
    fn set_rate(&mut self, _rate: f64) {}

    /// Appends the sounds to start or stop since the last call (play mode with a sound plan only).
    fn take_sounds(&mut self, _out: &mut Vec<TimedSound>) {}

    /// Appends the map times of the presses Alternate or Single Tap blocked since the last call (the cursor flashes red for each).
    fn take_blocked(&mut self, _out: &mut Vec<f64>) {}

    /// Result of hit object `index` (see [`ObjectResult`]). `None` while it has none. The caller compares
    /// `time_ms` with the clock, so a seek back hides later results.
    fn result(&self, index: usize) -> Option<ObjectResult>;

    /// The result of slider `index` itself (not its head): lazer shows it on the tail with the Classic mod's `NoSliderHeadAccuracy`
    /// (`ClassicSliderBehaviour`). `None` while it has none, and for judges that keep no such result.
    fn slider_result(&self, _index: usize) -> Option<ObjectResult> {
        None
    }

    /// Map time of the latest click that the Classic mod's note lock refused and so shook object `index` (a circle, or a slider
    /// through its head). `None`: no shake.
    fn shake_start(&self, _index: usize) -> Option<f64> {
        None
    }

    /// Result of slider part `k` (an index into `Slider::nested`), where `planned_ms` is the part's own time.
    fn nested(&self, index: usize, k: usize, planned_ms: f64) -> Option<NestedMark>;

    /// The follow circle of slider `index` at map time `t`.
    fn follow(&self, _index: usize, _t: f64) -> Follow {
        Follow::Ideal
    }

    /// What changed the follow circle of slider `index`, oldest first, for skins that animate it themselves.
    /// `None` (watch mode): every slider is tracked from its start to its end and every tick is hit on time.
    fn follow_events(&self, _index: usize) -> Option<&[FollowEvent]> {
        None
    }

    /// How spinner `index` is spun; `None` lets the painter spin it by itself (watch mode).
    fn spinner(&self, _index: usize) -> Option<SpinnerLook> {
        None
    }

    /// Blinds follow each health update between draws.
    fn blinds(&self) -> Option<&osu_lazer::playfield::blinds::Blinds> { None }

    /// Combo and accuracy as they stood at map time `time_ms`.
    fn stats(&self, time_ms: f64) -> HudStats;

    /// Changes whenever the judge forgets what happened (reset, seek) and differs between judges: lazer's HUD is built again then.
    fn hud_epoch(&self) -> u64 {
        0
    }

    /// Whether the judge keeps the judgements it raises for lazer's HUD ([`Judging::take_hud_judgements`]); off, it keeps none.
    fn set_hud_feed(&mut self, _on: bool) {}

    /// Appends the judgements raised since the last call, in order, each stamped with the map time of the update that applied it.
    fn take_hud_judgements(&mut self, _out: &mut Vec<osu_lazer::hud::HudJudgement>) {}

    /// Last new or reverted judgement's end time and current score for `PerformancePointsCounter`.
    fn last_hud_judgement_pp(&self) -> Option<(f64, osu_judge::JudgementScore)> {
        None
    }

    /// The judge itself, for lazer's playfield (`lazer_field`), which reads slider tracking and spinner state from it. `None`: the
    /// judge is no `osu_judge::Judge` (watch mode of the headless painter).
    fn field_judge(&self) -> Option<&osu_judge::Judge> {
        None
    }

    /// Whether the judge keeps the judgements it raises for lazer's playfield ([`Judging::take_field_judgements`]); off, it keeps none.
    fn set_field_feed(&mut self, _on: bool) {}

    /// Appends the judgements raised since the last call, in order (each pass of the judge, input events included).
    fn take_field_judgements(&mut self, _out: &mut Vec<osu_judge::Judgement>) {}

    /// Appends the nested judgements of objects still live at the target of a rebuilt replay
    /// ([`Judging::rebuild_replay`]): a newly built playfield restores those drawables from them without
    /// emitting the rebuilt history's transient effects or sounds.
    fn take_field_restore(&mut self, _out: &mut Vec<osu_judge::Judgement>) {}

    /// Appends slider tracking transitions from catch-up passes or a rebuilt replay.
    /// Use the original transition times for follow-circle animations without
    /// re-emitting past HUD or sound effects.
    fn take_field_restore_tracking(&mut self, _out: &mut Vec<TrackingRestore>) {}

    /// Drains spinner motion from the catch-up passes before a draw.
    fn take_field_spinner_steps(&mut self, _out: &mut Vec<SpinnerStep>) {}

    /// Non-consuming view for the optional input trace. Does not depend on HUD/skin feeds.
    fn played_judgements(&self) -> &[osu_judge::Judgement] {
        &[]
    }

    /// What lazer's HUD reads from the score and health processors at map time `time_ms` (keys and performance points are the
    /// host's). Health has drained to `time_ms`, as lazer's `DrainingHealthProcessor` does at every frame.
    fn hud_state(&self, time_ms: f64) -> osu_lazer::hud::HudState {
        let s = self.stats(time_ms);
        osu_lazer::hud::HudState { total_score: s.score as i64, accuracy: s.accuracy, combo: s.combo as i32, max_combo: s.max_combo as i32, health: s.health, ..Default::default() }
    }

    /// Appends the hits made in the `window_ms` before `time_ms`, oldest first.
    fn hit_errors(&self, time_ms: f64, window_ms: f64, out: &mut Vec<HitErrorMark>);

    /// Whether the final judgement has been applied. This is cheap to poll and does not
    /// construct a score snapshot. Watch-only mode has no score processor.
    fn score_completed(&self) -> bool {
        false
    }

    /// The result screen numbers once every object is judged; `None` before.
    fn summary(&self) -> Option<Summary> {
        None
    }

    /// The numbers as they stand now, even before every object is judged (a failed play's score); `None` in watch mode.
    fn snapshot(&self) -> Option<Summary> {
        None
    }

    /// With `true` the play fails for real when lazer's health reaches the fail condition (see
    /// [`Judging::is_failed`]); by default it only notes the moment ([`Judging::would_fail`]).
    fn set_enforce_fail(&mut self, _enforce: bool) {}

    /// The fail conditions of Sudden Death and Perfect (they count like an empty health bar).
    fn set_fail_conditions(&mut self, _c: osu_judge::FailConditions) {}

    /// Where the cursor is when a mod moves it (Autopilot): the position to draw and to take as the player's cursor.
    fn cursor_override(&self) -> Option<[f32; 2]> {
        None
    }

    /// The first moment lazer's health reached the fail condition, if it has.
    fn would_fail(&self) -> Option<osu_judge::FailInfo> {
        None
    }

    /// True once the play has failed with failing enforced.
    fn is_failed(&self) -> bool {
        false
    }

    /// The player's input of this play as replay frames (what a saved score keeps); `None` when a replay drove the play.
    fn recorded_frames(&self) -> Option<Vec<osu_judge::ReplayFrame>> {
        None
    }

    /// The practice section `[a, b]` (map ms) the section statistics are kept for; `None` stops keeping them.
    fn set_section(&mut self, _range: Option<(f64, f64)>) {}

    /// The statistics of the section so far (all judgements of objects that start inside it).
    fn section_stats(&self) -> SectionStats {
        SectionStats { accuracy: 1.0, ..SectionStats::default() }
    }
}

/// Watch mode: the game plays itself and every object counts as hit exactly on time with the best result,
/// so the HUD shows what an all-perfect play shows. Built from the map; no judging happens.
pub struct WatchMode {
    blinds: Option<osu_lazer::playfield::blinds::Blinds>,
    /// Result time of each object (a slider: its head).
    result_times: Vec<f64>,
    /// Times of the hits that add to combo, sorted.
    events: Vec<f64>,
    /// Times of the hits that have a timing error (circles and slider heads), sorted.
    errors: Vec<f64>,
    /// End time of each slider (`None` for the other objects): where its own result shows.
    slider_ends: Vec<Option<f64>>,
}

impl WatchMode {
    pub fn new(map: &PlayableBeatmap) -> Self {
        let mut events: Vec<f64> = Vec::new();
        let mut errors = Vec::new();
        let mut result_times = Vec::with_capacity(map.objects.len());
        let slider_ends = map.objects.iter().map(|o| matches!(o.kind, HitObjectKind::Slider(_)).then_some(o.end_time)).collect();
        for o in &map.objects {
            match &o.kind {
                HitObjectKind::Circle => {
                    result_times.push(o.start_time);
                    events.push(o.start_time);
                    errors.push(o.start_time);
                }
                HitObjectKind::Slider(s) => {
                    result_times.push(o.start_time);
                    events.push(o.start_time);
                    errors.push(o.start_time);
                    for n in &s.nested {
                        match n.kind {
                            NestedKind::Tick | NestedKind::Repeat | NestedKind::Tail => events.push(n.start_time),
                            NestedKind::Head => {}
                        }
                    }
                }
                HitObjectKind::Spinner(_) => {
                    result_times.push(o.end_time);
                    events.push(o.end_time);
                }
            }
        }
        events.sort_by(f64::total_cmp);
        errors.sort_by(f64::total_cmp);
        Self { result_times, events, errors, slider_ends, blinds: osu_lazer::playfield::blinds::Blinds::for_map(map) }
    }
}

impl Judging for WatchMode {
    fn blinds(&self) -> Option<&osu_lazer::playfield::blinds::Blinds> { self.blinds.as_ref() }

    fn frame(&mut self, _time_ms: f64, _input: &InputFrame) {}

    fn result(&self, index: usize) -> Option<ObjectResult> {
        self.result_times.get(index).map(|&t| ObjectResult { kind: Judgement::Great, time_ms: t, skipped: false })
    }

    fn nested(&self, _index: usize, _k: usize, planned_ms: f64) -> Option<NestedMark> {
        Some(NestedMark { hit: true, time_ms: planned_ms })
    }

    fn slider_result(&self, index: usize) -> Option<ObjectResult> {
        self.slider_ends.get(index).copied().flatten().map(|t| ObjectResult { kind: Judgement::Great, time_ms: t, skipped: false })
    }

    fn stats(&self, time_ms: f64) -> HudStats {
        let n = self.events.partition_point(|&e| e <= time_ms);
        HudStats { combo: n as u32, max_combo: n as u32, ..HudStats::start() }
    }

    fn hit_errors(&self, time_ms: f64, window_ms: f64, out: &mut Vec<HitErrorMark>) {
        out.clear();
        let lo = self.errors.partition_point(|&t| t < time_ms - window_ms);
        let hi = self.errors.partition_point(|&t| t <= time_ms);
        out.extend(self.errors[lo..hi].iter().map(|&t| HitErrorMark { time_ms: t, error_ms: 0.0, kind: Judgement::Great }));
    }
}

#[cfg(test)]
mod summary_tests {
    use super::*;

    fn h(e: f64) -> HitSample {
        HitSample { time_ms: 0.0, error_ms: e, result: osu_judge::HitResult::Great }
    }

    #[test]
    fn early_and_late_are_means_of_each_side() {
        let (early, late) = early_late(&[h(-10.0), h(-20.0), h(0.0), h(5.0), h(15.0)]);
        assert_eq!(early, Some(-15.0));
        assert_eq!(late, Some(10.0));
        assert_eq!(early_late(&[]), (None, None));
        assert_eq!(early_late(&[h(3.0)]), (None, Some(3.0)));
    }
}
