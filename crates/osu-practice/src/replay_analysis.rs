//! Headless data behind an in-game replay analyzer: what went wrong, and when.
//!
//! One replay on one map, rejudged from its recorded frames with the real judge (the same
//! `run_recording` the practice report uses; see [`analyze`](ReplayAnalysis::analyze)), reduced to
//! plain data with no window, sound or GPU: a sorted timeline of misses, slider breaks, Meh (50)
//! and Ok (100) judgements, hit-error statistics (global and last-second) at any map time, and a
//! practice section around an event. A later helper draws this; nothing here draws.
//!
//! Hit errors are divided by the gameplay (playback) rate, as lazer divides them in
//! `HitEventExtensions.CalculateUnstableRate` (`TimeOffset / GameplayRate`): a hit 45 ms late at
//! 1.5x counts as 30 ms. The division applies to the mean error too, so both numbers are in real
//! milliseconds at any rate.

use osu_core::PlayableBeatmap;
use osu_judge::{FailConditions, HitResult, InputSource, Judgement, NestedKind, ReplayFrame};
use osu_replay::Osr;
use std::sync::Arc;

/// What went wrong (or nearly) at one moment of the map.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EventKind {
    /// A plain miss: a hit circle missed (or, with Classic slider accuracy, a slider judged a miss).
    Miss,
    /// A combo break inside a slider: its head, a tick or a repeat was missed. A dropped slider
    /// tail is not one: it costs accuracy but keeps the combo.
    SliderBreak,
    /// A Meh (50).
    Meh,
    /// An Ok (100).
    Ok,
}

/// One timeline event: the map time of the judgement and what kind it was.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TimelineEvent {
    /// Map time (ms) of the judged thing: the object's (or nested object's) own start time.
    pub time: f64,
    pub kind: EventKind,
    /// Index of the top-level hit object in the map's object list.
    pub object_index: usize,
}

/// Hit-error statistics over a set of timed hits: count, mean error and unstable rate (UR).
/// `None` mean/UR only when `count` is 0; with one hit the UR is 0 (no spread).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct HitErrorStats {
    pub count: u32,
    /// Mean hit error in ms (positive is late), errors already divided by the playback rate.
    pub mean_ms: Option<f64>,
    /// Unstable rate: 10 x the population standard deviation of the hit errors in ms.
    pub unstable_rate: Option<f64>,
}

/// The analysis of one replay on one map. Build it with [`analyze`](Self::analyze) (a replay file,
/// rejudged) or [`from_judgements`](Self::from_judgements) (judgements already made).
#[derive(Clone, Debug)]
pub struct ReplayAnalysis {
    events: Vec<TimelineEvent>,
    /// (map time, rate-divided hit error in ms) of every timed hit, sorted by time.
    errors: Vec<(f64, f64)>,
    first_time: f64,
    last_end_time: f64,
}

impl ReplayAnalysis {
    /// The analysis of the judgements of one play on `map`, in the order the judge raised them.
    pub fn from_judgements(map: &PlayableBeatmap, judgements: Vec<Judgement>) -> Self {
        let mut events = Vec::new();
        let mut errors = Vec::new();
        for j in &judgements {
            if let Some(kind) = event_kind(j) {
                events.push(TimelineEvent { time: j.time, kind, object_index: j.index });
            }
            // lazer: HitEventExtensions.AffectsUnstableRate: a hit on a thing with hit windows
            // (a circle or a slider head), its offset divided by the gameplay rate.
            if j.result.is_hit() && j.has_hit_windows(map) {
                errors.push((j.time, j.time_offset / j.gameplay_rate));
            }
        }
        events.sort_by(|a, b| a.time.total_cmp(&b.time));
        errors.sort_by(|a, b| a.0.total_cmp(&b.0));
        let first_time = map.objects.iter().map(|o| o.start_time).fold(f64::INFINITY, f64::min);
        let last_end_time = map.objects.iter().map(|o| o.end_time).fold(f64::NEG_INFINITY, f64::max);
        Self {
            events,
            errors,
            first_time: if first_time.is_finite() { first_time } else { 0.0 },
            last_end_time: if last_end_time.is_finite() { last_end_time } else { 0.0 },
        }
    }

    /// Rejudge the replay's recorded frames on the map in `osu_bytes` (the same rejudge the
    /// practice report runs) and analyse the judgements it raises, dropping no mod as unavailable
    /// (see [`analyze_with`](Self::analyze_with)). Judgements after the play would have failed are
    /// dropped, as the practice report drops them. An Autopilot replay is refused: its recorded
    /// input cannot reproduce its hit chart.
    pub fn analyze(osr: &Osr, osu_bytes: &[u8]) -> Result<Self, String> {
        Self::analyze_with(osr, osu_bytes, &|_| false)
    }

    /// As [`analyze`](Self::analyze), with `unavailable` naming the replay mod acronyms this game
    /// does not play (the Fun mods): those are dropped from the rejudge, so a replay carrying one
    /// still analyses, as the app's own replay setup has always read it.
    pub fn analyze_with(osr: &Osr, osu_bytes: &[u8], unavailable: &dyn Fn(&str) -> bool) -> Result<Self, String> {
        let setup = crate::replay_setup::setup_of_with(osr, unavailable)?;
        if setup.mods.assist.autopilot {
            return Err("an Autopilot replay cannot be rejudged from its recorded frames".into());
        }
        let md5 = osu_core::golden::md5_hex(osu_bytes);
        if !osr.beatmap_md5.eq_ignore_ascii_case(&md5) {
            return Err(format!("the replay is for a different beatmap ({} vs {md5})", osr.beatmap_md5));
        }
        let map = Arc::new(osu_core::load_playable(osu_bytes, &setup.mods).map_err(|e| format!("cannot load osu!standard beatmap: {e}"))?);
        let frames = osr.frames(osu_replay::early_version_offset(map.format_version));
        Self::analyze_frames(map, &frames, setup.extras.fail_conditions(), crate::replay_source::source_of(osr))
    }

    /// Rejudge `frames` on `map` and analyse the judgements: the one core every source takes
    /// (a `.osr`'s decoded frames via [`analyze_with`](Self::analyze_with), an own play's
    /// recording being rewatched, autoplay's generated input). Judgements after the play would
    /// have failed are dropped (unless No Fail), as the practice report drops them. An
    /// Autopilot map is refused: its recorded input cannot reproduce its hit chart.
    pub fn analyze_frames(map: Arc<PlayableBeatmap>, frames: &[ReplayFrame], conditions: FailConditions, source: Option<InputSource>) -> Result<Self, String> {
        if map.mods.assist.autopilot {
            return Err("an Autopilot replay cannot be rejudged from its recorded frames".into());
        }
        if frames.is_empty() {
            return Err("the replay has no recorded frames".into());
        }
        if map.objects.is_empty() {
            return Err("beatmap has no hit objects".into());
        }
        let mut run = osu_judge::run_recording(Arc::clone(&map), frames, conditions, source);
        if let Some(f) = run.would_fail.filter(|_| !map.mods.no_fail) {
            run.judgements.truncate(f.judgement + 1);
        }
        Ok(Self::from_judgements(&map, run.judgements))
    }

    /// Every miss, slider break, Meh and Ok of the play, sorted by map time.
    pub fn events(&self) -> &[TimelineEvent] {
        &self.events
    }

    /// The first event of one of `kinds` strictly after `t` (an event at exactly `t` is skipped),
    /// for a "jump to next miss" key. `None` when there is none (or `kinds` is empty).
    pub fn next_event_after(&self, t: f64, kinds: &[EventKind]) -> Option<&TimelineEvent> {
        self.events.iter().find(|e| e.time > t && kinds.contains(&e.kind))
    }

    /// The last event of one of `kinds` strictly before `t` (an event at exactly `t` is skipped),
    /// for a "jump to previous miss" key. `None` when there is none (or `kinds` is empty).
    pub fn prev_event_before(&self, t: f64, kinds: &[EventKind]) -> Option<&TimelineEvent> {
        self.events.iter().rev().find(|e| e.time < t && kinds.contains(&e.kind))
    }

    /// Hit-error statistics over every timed hit up to and including map time `t`.
    pub fn global_hit_errors_at(&self, t: f64) -> HitErrorStats {
        let end = self.errors.partition_point(|(time, _)| *time <= t);
        hit_error_stats(&self.errors[..end])
    }

    /// Hit-error statistics over only the timed hits in the last 1000 ms of map time before `t`:
    /// the window `(t - 1000, t]` (a hit at exactly `t - 1000` is out, one at `t` is in).
    pub fn local_hit_errors_at(&self, t: f64) -> HitErrorStats {
        let start = self.errors.partition_point(|(time, _)| *time <= t - 1000.0);
        let end = self.errors.partition_point(|(time, _)| *time <= t);
        hit_error_stats(&self.errors[start..end])
    }

    /// The practice section around map time `t` (an event's time): from 2000 ms before it, clamped
    /// to the first object, to 1000 ms after it, clamped to the last object's end. Map times.
    pub fn practice_section(&self, t: f64) -> (f64, f64) {
        ((t - 2000.0).max(self.first_time), (t + 1000.0).min(self.last_end_time))
    }

    /// Map time of the first object and the end time of the last one (the clamps above).
    pub fn first_time(&self) -> f64 {
        self.first_time
    }

    pub fn last_end_time(&self) -> f64 {
        self.last_end_time
    }
}

/// The timeline kind of one judgement, if it is one of the events the analyzer marks. A slider
/// tail is never an event: dropping it (IgnoreMiss, or SmallTickMiss with Classic) keeps the combo.
fn event_kind(j: &Judgement) -> Option<EventKind> {
    match (j.result, j.nested) {
        (_, Some(NestedKind::Tail) | Some(NestedKind::SpinnerTick)) => None,
        (HitResult::Meh, _) => Some(EventKind::Meh),
        (HitResult::Ok, _) => Some(EventKind::Ok),
        (HitResult::Miss, Some(NestedKind::Head | NestedKind::Tick | NestedKind::Repeat)) => Some(EventKind::SliderBreak),
        (HitResult::Miss, _) => Some(EventKind::Miss),
        (HitResult::LargeTickMiss, Some(NestedKind::Head | NestedKind::Tick | NestedKind::Repeat)) => Some(EventKind::SliderBreak),
        _ => None,
    }
}

/// Mean and unstable rate of rate-divided hit errors, Welford's online algorithm (population
/// variance, divided by the count, as lazer's `UnstableRateCalculationResult.Result`).
// lazer: osu.Game/Rulesets/Scoring/HitEventExtensions.cs CalculateUnstableRate, UnstableRateCalculationResult.Result
fn hit_error_stats(errors: &[(f64, f64)]) -> HitErrorStats {
    let (mut count, mut mean, mut sum_squares) = (0u32, 0.0f64, 0.0f64);
    for &(_, error) in errors {
        count += 1;
        let next_mean = mean + (error - mean) / f64::from(count);
        sum_squares += (error - mean) * (error - next_mean);
        mean = next_mean;
    }
    HitErrorStats {
        count,
        mean_ms: (count > 0).then_some(mean),
        unstable_rate: (count > 0).then(|| 10.0 * (sum_squares / f64::from(count)).sqrt()),
    }
}

/// The difficulty graph data of a map: `(map time, value 0..1)` points over the whole map, one per
/// 400 ms section of rate-adjusted time starting at the map's first difficulty object (the second hit
/// object), at the section's start in map time, so with Double Time the points are 600 map-ms apart
/// and with Half Time 300. A section's raw value is its aim peak plus its speed peak (the highest
/// speed object strain in the section) from [`osu_pp::strain_peaks`], normalised by the map's tallest
/// section so the tallest point is 1.0 (every point stays 0 when every peak is 0). An empty map gives
/// an empty graph.
///
/// LEAD: lazer has no difficulty graph of its own on the seek bar; summing the aim and speed peaks of
/// a section is an osu-rs choice built from lazer's values (lazer's aim peaks are its
/// `VariableLengthStrainSkill.GetCurrentStrainPeaks`; its speed skill is harmonic, so a section's
/// speed peak here is the maximum of its per-object strains).
pub fn difficulty_graph(osu_bytes: &[u8], mods: &osu_pp::Mods) -> Result<Vec<(f64, f64)>, String> {
    let peaks = osu_pp::strain_peaks(osu_bytes, mods).map_err(|e| e.to_string())?;
    if peaks.aim.is_empty() && peaks.speed.is_empty() {
        return Ok(Vec::new());
    }
    let rate = mods.clock_rate.unwrap_or(if mods.bits & (64 | 512) != 0 {
        1.5
    } else if mods.bits & 256 != 0 {
        0.75
    } else {
        1.0
    });
    let width = 400.0 * rate;
    let first = [peaks.aim.first().map(|p| p.0), peaks.speed.first().map(|p| p.0)].into_iter().flatten().fold(f64::INFINITY, f64::min);
    let last = [peaks.aim.last().map(|p| p.0), peaks.speed.last().map(|p| p.0)].into_iter().flatten().fold(f64::NEG_INFINITY, f64::max);
    let mut points = Vec::new();
    let (mut aim_at, mut speed_at) = (0usize, 0usize);
    let mut start = first;
    while start <= last {
        let end = start + width;
        let (mut aim_peak, mut speed_peak) = (0.0f64, 0.0f64);
        while aim_at < peaks.aim.len() && peaks.aim[aim_at].0 < end {
            aim_peak = aim_peak.max(peaks.aim[aim_at].1);
            aim_at += 1;
        }
        while speed_at < peaks.speed.len() && peaks.speed[speed_at].0 < end {
            speed_peak = speed_peak.max(peaks.speed[speed_at].1);
            speed_at += 1;
        }
        points.push((start, aim_peak + speed_peak));
        start += width;
    }
    let tallest = points.iter().map(|p| p.1).fold(0.0, f64::max);
    if tallest > 0.0 {
        for point in &mut points {
            point.1 /= tallest;
        }
    }
    Ok(points)
}
