//! The pure practice choices over a replay's [`ReplayAnalysis`]: mistake seeks, "practice
//! this", and the hit-error readout figures. The holder that owns the analysis on its thread and
//! paints the readout is the app's (`osu_app::replay_stats`); everything here is plain
//! functions over the analysis.

use crate::replay_analysis::{EventKind, HitErrorStats, ReplayAnalysis};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
/// Next analysis generation (`0`: none); every holder that starts an analysis takes a fresh one.
static NEXT_ANALYSIS_GEN: AtomicU64 = AtomicU64::new(1);
fn next_analysis_gen() -> u64 { NEXT_ANALYSIS_GEN.fetch_add(1, Ordering::Relaxed) }

/// How far before a mistake the seek lands, so the approach is seen.
pub const SEEK_LEAD_MS: f64 = 1000.0;

/// Whether `kind` is a mistake the seek keys stop at without Shift.
pub fn is_mistake(kind: EventKind) -> bool {
    matches!(kind, EventKind::Miss | EventKind::SliderBreak)
}

/// The map time the next/previous-mistake key seeks to: 1000 ms before the next (strictly
/// after `t`) or previous (strictly before `t`) mistake, including Meh and Ok when
/// `include_small` (Shift held), never below `earliest` (the caller passes the play's
/// lead-in, the bound the practice seek already uses). `None` at the last/first mistake.
pub fn mistake_seek_target(a: &ReplayAnalysis, t: f64, forward: bool, include_small: bool, earliest: f64) -> Option<f64> {
    const MISTAKES: [EventKind; 2] = [EventKind::Miss, EventKind::SliderBreak];
    const ALL: [EventKind; 4] = [EventKind::Miss, EventKind::SliderBreak, EventKind::Meh, EventKind::Ok];
    let kinds: &[EventKind] = if include_small { &ALL } else { &MISTAKES };
    let event = if forward { a.next_event_after(t, kinds) } else { a.prev_event_before(t, kinds) }?;
    Some((event.time - SEEK_LEAD_MS).max(earliest))
}

/// The practice section of the mistake nearest `t`: the last mistake at or before `t`, else
/// the next one after it. `None` when the play has no mistake.
pub fn practice_section_for(a: &ReplayAnalysis, t: f64) -> Option<(f64, f64)> {
    let event = a.events().iter().rev().find(|e| e.time <= t && is_mistake(e.kind)).or_else(|| a.events().iter().find(|e| e.time > t && is_mistake(e.kind)))?;
    Some(a.practice_section(event.time))
}

/// The readout line: global UR and mean over every hit up to now, and the UR of the last
/// second. A missing number (no hit yet, or no hit inside the last second) is a dash.
pub fn readout_text(global: &HitErrorStats, local: &HitErrorStats) -> String {
    let ur = |s: &HitErrorStats| s.unstable_rate.map_or_else(|| "-".to_string(), |u| format!("{u:.1}"));
    let mean = global.mean_ms.map_or_else(|| "-".to_string(), |m| format!("{m:+.1} ms"));
    format!("UR {} (last 1 s {}) · mean {mean}", ur(global), ur(local))
}

/// The worker's one finished analysis (or the reason it failed).
pub type AnalysisResult = Result<Arc<ReplayAnalysis>, String>;
/// The shared holder for the current replay's analysis, built once on one
/// worker thread. It arrives the first time [`analysis`](Self::analysis) is asked after the
/// worker finishes; until then (and forever, when it failed) the holder is empty.
#[derive(Default)]
pub struct AnalysisHolder {
    analysis: Option<Arc<ReplayAnalysis>>,
    pending: Option<Receiver<AnalysisResult>>,
    /// Analyses started for this replay (one per `start` that got its thread): the timeline
    /// marks, the keys and the readout all share that one run.
    analyses: u32,
    generation: u64,
    /// Where a failure is reported, once (the app's log).
    warn: Option<fn(&str)>,
    /// `(global UR, mean hit error ms)` as last built for the HUD counters, and when.
    values: Option<(Option<f64>, Option<f64>)>,
    values_at: Option<std::time::Instant>,
}
impl AnalysisHolder {
    pub fn from_analysis(a: ReplayAnalysis) -> Self {
        Self { analysis: Some(Arc::new(a)), generation: next_analysis_gen(), ..Self::default() }
    }
    /// Runs `work` (one analysis) on its own thread. A thread that cannot start
    /// leaves the holder empty (reported once, here).
    pub fn start(work: impl FnOnce() -> AnalysisResult + Send + 'static, warn: fn(&str)) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let started = std::thread::Builder::new().name("replay-analysis".into()).spawn(move || {
            let _ = tx.send(work());
        });
        match started {
            Ok(_) => Self { pending: Some(rx), analyses: 1, generation: next_analysis_gen(), warn: Some(warn), ..Self::default() },
            Err(e) => {
                warn(&format!("replay analysis: cannot start its thread ({e}); mistake keys and the hit-error readout are off for this replay"));
                Self::default()
            }
        }
    }
    fn warn(&self, message: String) {
        if let Some(warn) = self.warn {
            warn(&message);
        }
    }
    /// How many analyses were started for this replay (one per watched replay taken up).
    pub fn analyses(&self) -> u32 {
        self.analyses
    }

    /// This holder's generation (`0`: no run); a host handing marks over once per analysis compares it with the handed-over one.
    pub fn generation(&self) -> u64 { self.generation }

    /// The analysis, once its thread has finished it; `None` while it runs or when it failed
    /// (the failure logged once, on the call that learns of it).
    pub fn analysis(&mut self) -> Option<Arc<ReplayAnalysis>> {
        if self.analysis.is_none()
            && let Some(rx) = self.pending.as_ref()
        {
            match rx.try_recv() {
                Ok(Ok(a)) => {
                    self.analysis = Some(a);
                    self.pending = None;
                }
                Ok(Err(e)) => {
                    self.warn(format!("replay analysis: {e}; mistake keys and the hit-error readout are off for this replay"));
                    self.pending = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.warn("replay analysis: its thread stopped; mistake keys and the hit-error readout are off for this replay".into());
                    self.pending = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        self.analysis.clone()
    }

    /// The next/previous-mistake seek target over the held analysis (see
    /// [`mistake_seek_target`]).
    pub fn mistake_seek(&mut self, t: f64, forward: bool, include_small: bool, earliest: f64) -> Option<f64> {
        let a = self.analysis()?;
        mistake_seek_target(&a, t, forward, include_small, earliest)
    }

    /// The practice section for "practice this" at `t` (see [`practice_section_for`]).
    pub fn practice_section_at(&mut self, t: f64) -> Option<(f64, f64)> {
        let a = self.analysis()?;
        practice_section_for(&a, t)
    }

    /// The hit-error figures at map time `t` for the HUD's UR/MEAN counters: `(global unstable
    /// rate, mean hit error ms)`, each `None` before the first hit; `None` while there is no
    /// analysis. Rebuilt at most every `refresh_ms` (the frame path asks every frame).
    pub fn hit_error_values(&mut self, t: f64, refresh_ms: u64) -> Option<(Option<f64>, Option<f64>)> {
        let a = self.analysis()?;
        let now = std::time::Instant::now();
        if self.values_at.is_none_or(|at| now.duration_since(at).as_millis() >= u128::from(refresh_ms)) {
            let g = a.global_hit_errors_at(t);
            self.values = Some((g.unstable_rate, g.mean_ms));
            self.values_at = Some(now);
        }
        self.values
    }

    /// The readout line at map time `t`, rebuilt now (the frame path uses the throttled
    /// cache in [`paint`](Self::paint) instead).
    pub fn readout_text_at(&mut self, t: f64) -> Option<String> {
        let a = self.analysis()?;
        Some(readout_text(&a.global_hit_errors_at(t), &a.local_hit_errors_at(t)))
    }

}
