//! The player's input as of the latest frame, and the place where judging plugs in.

use crate::anim::FollowEvent;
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
    /// Total score. // shortcut: osu-judge has no total score yet, so this is 0 until it gives one (proposal in the report).
    pub score: u64,
}

/// A sound a hit asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HitSound {
    /// lazer: `normal-hitnormal` (circles, slider heads, repeats and tails).
    Normal,
    /// lazer: `normal-slidertick`.
    SliderTick,
}

/// The numbers of the result screen.
#[derive(Clone, Copy, Debug, PartialEq)]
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
    /// Mean timing error of the hits in ms (negative: early). `None` without hits.
    pub mean_error_ms: Option<f64>,
    /// lazer: 10 x the standard deviation of the hit errors divided by the play rate. `None` without hits.
    pub unstable_rate: Option<f64>,
}

impl Summary {
    /// The result block for the console.
    pub fn print(&self, title: &str) {
        println!("--- result: {title} ---");
        println!("accuracy {:.2}%   max combo {}x", self.accuracy * 100.0, self.max_combo);
        println!("great {}   ok {}   meh {}   miss {}", self.great, self.ok, self.meh, self.miss);
        println!(
            "slider ticks/repeats {} hit {} missed   slider ends {} hit {} missed",
            self.tick_hit, self.tick_miss, self.tail_hit, self.tail_miss
        );
        match (self.mean_error_ms, self.unstable_rate) {
            (Some(m), Some(u)) => println!("mean hit error {m:+.2} ms   unstable rate {u:.2}"),
            _ => println!("no hits: no hit error"),
        }
    }
}

/// The place where judging plugs in. The app asks it for what to show; the judge decides what happened.
pub trait Judging {
    /// Called once per frame with the map time and the latest input.
    fn frame(&mut self, time_ms: f64, input: &InputFrame);

    /// Called for every input event (a mouse move, a button going down or up), with the map time the event
    /// was received and the input as it is after the event. Events come in order.
    fn input(&mut self, time_ms: f64, input: &InputFrame) {
        self.frame(time_ms, input);
    }

    /// Instant restart: forget everything that happened.
    fn reset(&mut self) {}

    /// Practice jump to map time `time_ms`: forget everything; objects before it are not played.
    fn seek(&mut self, _time_ms: f64) {}

    /// While paused no input is judged.
    fn set_paused(&mut self, _paused: bool) {}

    /// The speed of play (1.0 normal), for results measured in real time.
    fn set_rate(&mut self, _rate: f64) {}

    /// Appends the hit sounds asked for since the last call.
    fn take_hit_sounds(&mut self, _out: &mut Vec<HitSound>) {}

    /// Result of hit object `index` (see [`ObjectResult`]). `None` while it has none. The caller compares
    /// `time_ms` with the clock, so a seek back hides later results.
    fn result(&self, index: usize) -> Option<ObjectResult>;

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

    /// Combo and accuracy as they stood at map time `time_ms`.
    fn stats(&self, time_ms: f64) -> HudStats;

    /// Appends the hits made in the `window_ms` before `time_ms`, oldest first.
    fn hit_errors(&self, time_ms: f64, window_ms: f64, out: &mut Vec<HitErrorMark>);

    /// The result screen numbers once every object is judged; `None` before.
    fn summary(&self) -> Option<Summary> {
        None
    }
}

/// Watch mode: the game plays itself and every object counts as hit exactly on time with the best result,
/// so the HUD shows what an all-perfect play shows. Built from the map; no judging happens.
pub struct WatchMode {
    /// Result time of each object (a slider: its head).
    result_times: Vec<f64>,
    /// Times of the hits that add to combo, sorted.
    events: Vec<f64>,
    /// Times of the hits that have a timing error (circles and slider heads), sorted.
    errors: Vec<f64>,
}

impl WatchMode {
    pub fn new(map: &PlayableBeatmap) -> Self {
        let mut events: Vec<f64> = Vec::new();
        let mut errors = Vec::new();
        let mut result_times = Vec::with_capacity(map.objects.len());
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
        Self { result_times, events, errors }
    }
}

impl Judging for WatchMode {
    fn frame(&mut self, _time_ms: f64, _input: &InputFrame) {}

    fn result(&self, index: usize) -> Option<ObjectResult> {
        self.result_times.get(index).map(|&t| ObjectResult { kind: Judgement::Great, time_ms: t, skipped: false })
    }

    fn nested(&self, _index: usize, _k: usize, planned_ms: f64) -> Option<NestedMark> {
        Some(NestedMark { hit: true, time_ms: planned_ms })
    }

    fn stats(&self, time_ms: f64) -> HudStats {
        let n = self.events.partition_point(|&e| e <= time_ms);
        HudStats { combo: n as u32, max_combo: n as u32, accuracy: 1.0, score: 0 }
    }

    fn hit_errors(&self, time_ms: f64, window_ms: f64, out: &mut Vec<HitErrorMark>) {
        out.clear();
        let lo = self.errors.partition_point(|&t| t < time_ms - window_ms);
        let hi = self.errors.partition_point(|&t| t <= time_ms);
        out.extend(self.errors[lo..hi].iter().map(|&t| HitErrorMark { time_ms: t, error_ms: 0.0, kind: Judgement::Great }));
    }
}
