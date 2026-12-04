//! The player's input as of the latest frame, and the place where judging plugs in.

use crate::skin::Judgement;
use osu_core::{HitObjectKind, NestedKind, PlayableBeatmap};

/// Everything the judge needs from the player for one frame. Collected by the window loop.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct InputFrame {
    /// Latest mouse position in playfield coordinates (osu! pixels). Meaningful when `mouse_seen`.
    pub cursor: [f32; 2],
    /// True once the mouse has moved over the window; until then the auto cursor is shown.
    pub mouse_seen: bool,
    pub z: bool,
    pub x: bool,
    pub mouse_left: bool,
    pub mouse_right: bool,
}

impl InputFrame {
    /// True while any of the four hit buttons is down.
    pub fn any_button(&self) -> bool {
        self.z || self.x || self.mouse_left || self.mouse_right
    }
}

/// The result of one hit object: the mark and the map time it was given.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObjectResult {
    pub kind: Judgement,
    pub time_ms: f64,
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
    /// Standardised score, 0..1,000,000.
    pub score: u64,
    /// 0..1.
    pub health: f32,
}

/// The place where judging plugs in. The app asks it for what to show; the judge decides what happened.
pub trait Judging {
    /// Called once per frame with the audio time and the latest input.
    fn frame(&mut self, time_ms: f64, input: &InputFrame);

    /// Result of hit object `index` (the whole object: for a slider the result its tail gives). `None` while
    /// it has none. The caller compares `time_ms` with the clock, so a seek back hides later results.
    fn result(&self, index: usize) -> Option<ObjectResult>;

    /// Combo, accuracy, score and health as they stood at map time `time_ms`.
    fn stats(&self, time_ms: f64) -> HudStats;

    /// Appends the hits made in the `window_ms` before `time_ms`, oldest first.
    fn hit_errors(&self, time_ms: f64, window_ms: f64, out: &mut Vec<HitErrorMark>);
}

/// Watch mode: the game plays itself and every object counts as hit exactly on time with the best result,
/// so the HUD shows what an all-perfect play shows. Built from the map; no judging happens.
pub struct WatchMode {
    /// Result time of each object.
    result_times: Vec<f64>,
    /// Times of the hits that add to combo, with the base score each is worth, sorted by time.
    events: Vec<(f64, f64)>,
    /// `combo_cum[i]` is the combo portion after the first `i` events (lazer: base score times
    /// combo ^ COMBO_EXPONENT), `combo_cum.last()` the maximum.
    combo_cum: Vec<f64>,
    /// Times of the hits that have a timing error (circles and slider heads), sorted.
    errors: Vec<f64>,
}

/// lazer: ScoreProcessor.COMBO_EXPONENT.
const COMBO_EXPONENT: f64 = 0.5;

impl WatchMode {
    /// `// shortcut:` the base scores follow lazer's non-classic scoring (circle and head 300, tick and
    /// repeat 30, slider tail 150, spinner 300) but spinner bonus and slider tail leniency are left out.
    pub fn new(map: &PlayableBeatmap) -> Self {
        let mut events: Vec<(f64, f64)> = Vec::new();
        let mut errors = Vec::new();
        let mut result_times = Vec::with_capacity(map.objects.len());
        for o in &map.objects {
            result_times.push(o.end_time);
            match &o.kind {
                HitObjectKind::Circle => {
                    events.push((o.start_time, 300.0));
                    errors.push(o.start_time);
                }
                HitObjectKind::Slider(s) => {
                    events.push((o.start_time, 300.0));
                    errors.push(o.start_time);
                    for n in &s.nested {
                        match n.kind {
                            NestedKind::Tick | NestedKind::Repeat => events.push((n.start_time, 30.0)),
                            NestedKind::Tail => events.push((n.start_time, 150.0)),
                            NestedKind::Head => {}
                        }
                    }
                }
                HitObjectKind::Spinner(_) => events.push((o.end_time, 300.0)),
            }
        }
        events.sort_by(|a, b| a.0.total_cmp(&b.0));
        errors.sort_by(f64::total_cmp);
        let mut combo_cum = Vec::with_capacity(events.len() + 1);
        combo_cum.push(0.0);
        let mut acc = 0.0;
        for (i, e) in events.iter().enumerate() {
            acc += e.1 * ((i + 1) as f64).powf(COMBO_EXPONENT);
            combo_cum.push(acc);
        }
        Self { result_times, events, combo_cum, errors }
    }
}

impl Judging for WatchMode {
    fn frame(&mut self, _time_ms: f64, _input: &InputFrame) {}

    fn result(&self, index: usize) -> Option<ObjectResult> {
        self.result_times.get(index).map(|&t| ObjectResult { kind: Judgement::Great, time_ms: t })
    }

    fn stats(&self, time_ms: f64) -> HudStats {
        let n = self.events.partition_point(|e| e.0 <= time_ms);
        let total = self.events.len();
        let max = *self.combo_cum.last().unwrap_or(&0.0);
        let combo_progress = if max > 0.0 { self.combo_cum[n] / max } else { 1.0 };
        let acc_progress = if total > 0 { n as f64 / total as f64 } else { 1.0 };
        HudStats {
            combo: n as u32,
            max_combo: n as u32,
            accuracy: 1.0,
            score: (500_000.0 * combo_progress + 500_000.0 * acc_progress).round() as u64,
            health: 1.0,
        }
    }

    fn hit_errors(&self, time_ms: f64, window_ms: f64, out: &mut Vec<HitErrorMark>) {
        out.clear();
        let lo = self.errors.partition_point(|&t| t < time_ms - window_ms);
        let hi = self.errors.partition_point(|&t| t <= time_ms);
        out.extend(self.errors[lo..hi].iter().map(|&t| HitErrorMark { time_ms: t, error_ms: 0.0, kind: Judgement::Great }));
    }
}
