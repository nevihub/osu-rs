//! The one shared holder of the current watched replay's [`ReplayAnalysis`] and its difficulty
//! graph (the pure practice choices over them are osu-practice's `replay_stats`, re-exported
//! below). The analysis and the graph are built once at prepare, off the frame path, on one
//! worker thread; the HUD's timeline marks and the mistake keys/readout all read this holder.
//! An unanalysable replay (Autopilot, a different beatmap) leaves it empty: keys do nothing,
//! no readout, the reason logged once.
//! (Idea from the "Rewind" replay analyzer, MIT — ideas only.)

use crate::replay_analysis::ReplayAnalysis;
use osu_render::{Align, Scene};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Instant;
use winit::keyboard::KeyCode;

pub use osu_practice::replay_stats::{is_mistake, mistake_seek_target, practice_section_for, readout_text, SEEK_LEAD_MS};

/// Previous/next mistake and "practice this" keys. Free in a play (the replay keys are
/// Space, Comma/Period, arrows, Shift; the practice keys I/O/P, T, U, M, brackets, F1, F7).
pub const PREV_MISTAKE_KEY: KeyCode = KeyCode::F8;
pub const NEXT_MISTAKE_KEY: KeyCode = KeyCode::F9;
pub const PRACTICE_THIS_KEY: KeyCode = KeyCode::F6;

/// How often the readout's numbers are rebuilt (the text itself is redrawn every frame).
const READOUT_REFRESH_MS: u64 = 250;

/// The worker's one finished analysis and graph (or the reason it failed).
type AnalysisResult = Result<(Arc<ReplayAnalysis>, Vec<(f64, f64)>), String>;

/// The shared holder for the current replay's analysis and difficulty graph (see the module
/// doc). They arrive from the worker thread the first time [`analysis`](Self::analysis) is
/// asked after it finishes; until then (and forever, when it failed) the holder is empty.
#[derive(Default)]
pub struct ReplayStatsHolder {
    analysis: Option<Arc<ReplayAnalysis>>,
    graph: Vec<(f64, f64)>,
    pending: Option<Receiver<AnalysisResult>>,
    /// Analyses started for this replay (one per `spawn` that got its thread): the timeline
    /// marks, the keys and the readout all share that one run.
    analyses: u32,
    /// The readout line as last built, and when (rebuilt at most every
    /// [`READOUT_REFRESH_MS`], never per frame).
    text: String,
    text_at: Option<Instant>,
}

impl ReplayStatsHolder {
    pub fn empty() -> Self {
        Self::default()
    }

    pub fn from_analysis(a: ReplayAnalysis) -> Self {
        Self { analysis: Some(Arc::new(a)), ..Self::default() }
    }

    /// Starts the one analysis of the `.osr` at `path` on `osu_bytes` on its own thread (the
    /// caller is preparing the play, off the frame path): the rejudge and the difficulty graph
    /// at the replay's mods, together. Any other path, or a thread that cannot start, leaves
    /// the holder empty (the failure is logged once, here).
    pub fn spawn(path: Option<&std::path::Path>, osu_bytes: Arc<[u8]>) -> Self {
        let Some(path) = path.filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("osr"))) else {
            return Self::empty();
        };
        let path: PathBuf = path.to_path_buf();
        let (tx, rx) = std::sync::mpsc::channel();
        let started = std::thread::Builder::new().name("replay-analysis".into()).spawn(move || {
            let result = (|| {
                let osr = osu_practice::replay_setup::read(&path)?;
                // a Fun mod in the file is dropped from the rejudge, as the app's replay setup reads it
                let unavailable = |a: &str| osu_lazer::mod_select::model::ModDef::find(a).is_some_and(|d| d.is_unavailable());
                let analysis = ReplayAnalysis::analyze_with(&osr, &osu_bytes, &unavailable)?;
                // The difficulty graph at the replay's own mods (a failed graph leaves the ticks, as before).
                let graph = crate::replays::setup_of(&osr)
                    .ok()
                    .and_then(|s| osu_practice::replay_analysis::difficulty_graph(&osu_bytes, &crate::lazer_hud::pp_mods(&s.mods, &s.extras, s.mods.rate)).inspect_err(|e| crate::diag_warn!("osu-app: replay timeline difficulty graph off: {e}")).ok())
                    .unwrap_or_default();
                Ok((Arc::new(analysis), graph))
            })();
            let _ = tx.send(result);
        });
        match started {
            Ok(_) => Self { pending: Some(rx), analyses: 1, ..Self::default() },
            Err(e) => {
                crate::diag_warn!("replay analysis: cannot start its thread ({e}); mistake keys and the hit-error readout are off for this replay");
                Self::empty()
            }
        }
    }

    /// Forgets the current replay (the play left it, by "practice this" or any other road).
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// How many analyses were started for this replay (one per watched replay taken up).
    pub fn analyses(&self) -> u32 {
        self.analyses
    }

    /// The difficulty graph `(map time, 0..1)` the worker computed with the analysis; empty
    /// until it lands (and when the graph failed).
    pub fn graph(&self) -> &[(f64, f64)] {
        &self.graph
    }

    /// The analysis, once its thread has finished it; `None` while it runs or when it failed
    /// (the failure logged once, on the call that learns of it).
    pub fn analysis(&mut self) -> Option<Arc<ReplayAnalysis>> {
        if self.analysis.is_none()
            && let Some(rx) = self.pending.as_ref()
        {
            match rx.try_recv() {
                Ok(Ok((a, graph))) => {
                    self.analysis = Some(a);
                    self.graph = graph;
                    self.pending = None;
                }
                Ok(Err(e)) => {
                    crate::diag_warn!("replay analysis: {e}; mistake keys and the hit-error readout are off for this replay");
                    self.pending = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    crate::diag_warn!("replay analysis: its thread stopped; mistake keys and the hit-error readout are off for this replay");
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

    /// The readout line at map time `t`, rebuilt now (the frame path uses the throttled
    /// cache in [`paint`](Self::paint) instead).
    pub fn readout_text_at(&mut self, t: f64) -> Option<String> {
        let a = self.analysis()?;
        Some(readout_text(&a.global_hit_errors_at(t), &a.local_hit_errors_at(t)))
    }

    /// Draws the hit-error readout beside the playfield (where the stats overlay's box
    /// goes; not drawn at all when no room beside the field). Rebuilt at most every
    /// [`READOUT_REFRESH_MS`].
    pub fn paint(&mut self, scene: &mut Scene, window: [f32; 2], pointer: [f32; 2], t: f64) {
        if !crate::settings::replay_hit_error_readout() {
            return;
        }
        let Some(a) = self.analysis() else { return };
        let now = Instant::now();
        if self.text_at.is_none_or(|at| now.duration_since(at).as_millis() >= u128::from(READOUT_REFRESH_MS)) {
            self.text = readout_text(&a.global_hit_errors_at(t), &a.local_hit_errors_at(t));
            self.text_at = Some(now);
        }
        if self.text.is_empty() {
            return;
        }
        let layout = crate::scaling::layout(window);
        let field = [layout.offset[0], layout.offset[1], 512.0 * layout.scale, 384.0 * layout.scale];
        let u = crate::legacy::hud::hud_scale(window[0], window[1]);
        let place = crate::overlay::place_beside(window, field, [0.0, 0.0], u, self.text.chars().count() as f32, 1, 0, pointer);
        let [x, y, w, h] = place.rect;
        let overlaps = x < field[0] + field[2] && x + w > field[0] && y < field[1] + field[3] && y + h > field[1];
        if overlaps && w > 0.0 && h > 0.0 {
            // No room beside the field (the stats overlay's corner fallback would cover it).
            return;
        }
        let k = place.k;
        scene.set_window_space(true);
        scene.rect([x, y], [w, h], [0.0, 0.0, 0.0, 0.72]);
        scene.text([x + 8.0 * k, y + 8.0 * k], 15.0 * k, [1.0, 1.0, 1.0, 0.95], Align::Left, &self.text);
        scene.set_window_space(false);
    }
}
