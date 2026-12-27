//! Opt-in live diagnostics. Collect only gameplay actions and gamefield positions.
//! Keep the hot path bounded and build JSON only when the play's diagnostics are exported.

use super::*;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::ops::Range;

const MAX_BUTTONS: usize = 4096;
const MAX_MOVES: usize = 4096;
const MAX_RESULTS: usize = 4096;

struct Event {
    report: TimedInput,
    path: probe::Path,
    aim: [f32; 2],
    assigned: f64,
    judged: i64,
    results: Range<usize>,
    frame: Option<u64>,
    render: Option<i64>,
    present: Option<i64>,
}

pub(super) struct InputTrace {
    audio_from: u64,
    from_ms: f64,
    events: Vec<Event>,
    results: Vec<osu_judge::Judgement>,
    pending: usize,
    buttons: usize,
    moves: usize,
    lost_results: usize,
    live_updates: u64,
    coalesced_ticks: u64,
    last_step: Option<f64>,
}

impl InputTrace {
    pub(super) fn configured(audio: &AudioEngine) -> Option<Self> {
        if std::env::var_os("OSU_RS_INPUT_TRACE").as_deref() != Some(std::ffi::OsStr::new("1")) {
            return None;
        }
        let from = std::env::var("OSU_RS_TRACE_FROM_MS").ok().and_then(|s| s.parse::<f64>().ok())
            .filter(|t| t.is_finite()).unwrap_or(f64::NEG_INFINITY);
        Some(Self::new(audio, from))
    }

    pub(super) fn new(audio: &AudioEngine, from_ms: f64) -> Self {
        Self {
            audio_from: audio.start_hit_trace(), from_ms,
            events: Vec::with_capacity(MAX_BUTTONS + MAX_MOVES),
            results: Vec::with_capacity(MAX_RESULTS),
            pending: 0, buttons: 0, moves: 0, lost_results: 0,
            live_updates: 0, coalesced_ticks: 0, last_step: None,
        }
    }

    /// Store the clock actually used in play. By the time diagnostics are saved, the
    /// player may be paused or on results and there is no active update deadline.
    pub(super) fn updated(&mut self, step: f64, coalesced: u64) {
        self.last_step = Some(step);
        self.live_updates += 1;
        self.coalesced_ticks += coalesced;
    }

    pub(super) fn record(&mut self, ev: &TimedInput, path: probe::Path, aim: [f32; 2], assigned: f64, judged: i64, results: &[osu_judge::Judgement]) {
        if ev.time_ms < self.from_ms {
            return;
        }
        let (count, limit) = match ev.kind {
            InputKind::Button { .. } => (&mut self.buttons, MAX_BUTTONS),
            InputKind::Move { .. } => (&mut self.moves, MAX_MOVES),
        };
        *count += 1;
        if *count > limit {
            self.lost_results += results.len();
            return;
        }
        let start = self.results.len();
        let keep = results.len().min(MAX_RESULTS - start);
        self.results.extend_from_slice(&results[..keep]);
        self.lost_results += results.len() - keep;
        self.events.push(Event {
            report: *ev, path, aim, assigned, judged, results: start..start + keep,
            frame: None, render: None, present: None,
        });
    }

    /// The next frame submission after each report. A skipped frame has no present timestamp.
    pub(super) fn submitted(&mut self, frame: u64, render: Option<i64>, present: Option<i64>) {
        for e in &mut self.events[self.pending..] {
            e.frame = Some(frame);
            e.render = render;
            e.present = present;
        }
        self.pending = self.events.len();
    }

    pub(super) fn export(&self, audio: &AudioEngine, qpc: QpcBase) -> Value {
        let voices = audio.hit_trace_since(self.audio_from);
        let mut shots = HashMap::<_, Vec<_>>::new();
        for hit in voices.hits {
            let s = hit.stamps;
            shots.entry((s.input_qpc, s.seen_qpc)).or_default().push(json!({
                "queued_ms": qpc.ms_between(s.input_qpc, hit.queued_qpc),
                "mix_ms": qpc.ms_between(s.input_qpc, hit.rendered_qpc),
                "reported_device_delay_ms": hit.device_ns as f64 / 1e6,
            }));
        }
        let events = self.events.iter().map(|e| {
            let key = e.report.stamp_qpc;
            let elapsed = |t: i64| (key > 0 && t >= key).then(|| qpc.ms_between(key, t));
            let kind = match e.report.kind {
                InputKind::Move { .. } => "move".to_string(),
                InputKind::Button { button, down } => format!("{button:?}_{}", if down { "down" } else { "up" }),
            };
            let results = self.results[e.results.clone()].iter().map(|j| json!({
                "index": j.index, "part": j.nested_index, "grade": format!("{:?}", j.result), "offset_ms": j.time_offset,
            })).collect::<Vec<_>>();
            let sounds = if e.path == probe::Path::Raw && matches!(e.report.kind, InputKind::Button { down: true, .. }) {
                shots.remove(&(key, e.judged)).unwrap_or_default()
            } else { Vec::new() };
            json!({
                "source": format!("{:?}", e.path), "kind": kind, "aim": e.aim,
                "report_map_ms": e.report.time_ms, "assigned_map_ms": e.assigned,
                "judged_ms": elapsed(e.judged), "dispatch_results": results, "mixed_sounds": sounds,
                "next_frame": e.frame, "render_start_ms": e.render.and_then(elapsed),
                "present_return_ms": e.present.and_then(elapsed),
            })
        }).collect::<Vec<_>>();
        json!({
            "version": 1, "from_map_ms": self.from_ms.is_finite().then_some(self.from_ms), "events": events,
            "omitted_buttons": self.buttons.saturating_sub(MAX_BUTTONS), "omitted_moves": self.moves.saturating_sub(MAX_MOVES),
            "omitted_results": self.lost_results, "unavailable_sounds": voices.unavailable,
            "unmatched_sounds": shots.values().map(Vec::len).sum::<usize>(),
            "pending": self.events.len() - self.pending,
            "live_updates": self.live_updates, "coalesced_ticks": self.coalesced_ticks,
            "last_step_map_ms": self.last_step,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excess_motion_does_not_evict_button_edges_and_all_losses_are_counted() {
        let (audio, _device) = AudioEngine::new_fake(Default::default(), Default::default());
        let mut trace = InputTrace::new(&audio, 10.0);
        let aim = [32.0, 64.0];
        let mut ev = TimedInput { time_ms: 9.9, stamp_qpc: 0, kind: InputKind::Move { cursor: aim } };
        let add = |trace: &mut InputTrace, ev: &TimedInput| trace.record(ev, probe::Path::Winit, aim, 10.0, 0, &[]);
        add(&mut trace, &ev);
        assert!(trace.events.is_empty());
        ev.time_ms = 10.0;
        for _ in 0..MAX_MOVES + 2 { add(&mut trace, &ev); }
        ev.kind = InputKind::Button { button: Button::Z, down: true };
        for _ in 0..MAX_BUTTONS + 1 { add(&mut trace, &ev); }
        assert_eq!(trace.events.len(), MAX_MOVES + MAX_BUTTONS);
        let out = trace.export(&audio, QpcBase::new());
        assert_eq!(out["omitted_moves"], 2);
        assert_eq!(out["omitted_buttons"], 1);
        assert_eq!(out["events"][MAX_MOVES]["kind"], "Z_down");
        assert!(out["events"][MAX_MOVES]["judged_ms"].is_null());
    }
}
