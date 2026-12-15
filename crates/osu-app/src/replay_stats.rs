//! The one shared holder of the current watched replay's [`ReplayAnalysis`] and its difficulty
//! graph (the pure practice choices over them are osu-practice's `replay_stats`, re-exported
//! below). The analysis and the graph are built once at prepare, off the frame path, on one
//! worker thread; the HUD's timeline marks and the mistake keys/readout all read this holder.
//! An unanalysable replay (Autopilot, a different beatmap) leaves it empty: keys do nothing,
//! no readout, the reason logged once.
//! (Idea from the "Rewind" replay analyzer, MIT — ideas only.)

use crate::replay_analysis::ReplayAnalysis;
use osu_render::{Align, Corners, FontStore, Scene, UiQuad, UiTexture};
use std::sync::Arc;
use std::time::Instant;
use winit::keyboard::KeyCode;

pub use osu_practice::replay_stats::{AnalysisHolder, AnalysisResult, is_mistake, mistake_seek_target, practice_section_for, readout_text, SEEK_LEAD_MS};

/// Previous/next mistake and "practice this" keys. Free in a play (the replay keys are
/// Space, Comma/Period, arrows, Shift; the practice keys I/O/P, T, U, M, brackets, F1, F7).
pub const PREV_MISTAKE_KEY: KeyCode = KeyCode::F8;
pub const NEXT_MISTAKE_KEY: KeyCode = KeyCode::F9;
pub const PRACTICE_THIS_KEY: KeyCode = KeyCode::F6;

/// How often the readout's numbers are rebuilt (the text itself is redrawn every frame).
const READOUT_REFRESH_MS: u64 = 250;

/// The app's holder for the current replay: osu-practice's [`AnalysisHolder`] (the analysis,
/// its graph and the worker thread; reached through `Deref`) plus the readout line as last
/// built, and when (rebuilt at most every [`READOUT_REFRESH_MS`], never per frame).
#[derive(Default)]
pub struct ReplayStatsHolder {
    core: AnalysisHolder,
    text: String,
    text_at: Option<Instant>,
    /// Torus-Regular BMFont (shared process-wide with lazer HUD/playfield) so the readout never forces
    /// the 20+ MB `DejaVuSans-Bold` fallback font or an 8 MiB glyph atlas allocation on frame 1.
    font: Option<Option<FontStore>>,
}
impl std::ops::Deref for ReplayStatsHolder {
    type Target = AnalysisHolder;
    fn deref(&self) -> &AnalysisHolder {
        &self.core
    }
}
impl std::ops::DerefMut for ReplayStatsHolder {
    fn deref_mut(&mut self) -> &mut AnalysisHolder {
        &mut self.core
    }
}
impl ReplayStatsHolder {
    pub fn empty() -> Self {
        Self::default()
    }
    pub fn from_analysis(a: ReplayAnalysis) -> Self {
        Self { core: AnalysisHolder::from_analysis(a), ..Self::default() }
    }
    /// Runs `work` (one analysis and its graph) on the holder's worker thread; failures go
    /// to the app's log once.
    pub fn start(work: impl FnOnce() -> AnalysisResult + Send + 'static) -> Self {
        Self { core: AnalysisHolder::start(work, |m| crate::diag_warn!("{}", m)), ..Self::default() }
    }
    /// Starts the one analysis of the replay the player is playing (`replay` on `map`, at
    /// `mods`/`extras`): the same frames and map the player uses, for a watched `.osr`, an
    /// own play being rewatched from the results, or autoplay — rejudged by the same
    /// [`ReplayAnalysis::analyze_frames`] a `.osr` takes (through `analyze_with`). A replay
    /// without frames leaves the holder empty, with no thread started.
    pub fn for_player(replay: &crate::offscreen::Replay, map: &Arc<osu_core::PlayableBeatmap>, mods: &osu_core::Mods, extras: &crate::mod_extras::ModExtras, osu_bytes: Arc<[u8]>) -> Self {
        if replay.analysis_frames().is_empty() {
            return Self::empty();
        }
        let frames = replay.analysis_frames().to_vec();
        let map = Arc::clone(map);
        let (conditions, source, graph_mods) = (extras.fail_conditions(), replay.source(), crate::lazer_hud::pp_mods(mods, extras, mods.rate));
        Self::start(move || {
            let analysis = ReplayAnalysis::analyze_frames(map, &frames, conditions, source)?;
            let graph = osu_practice::replay_analysis::difficulty_graph(&osu_bytes, &graph_mods).inspect_err(|e| crate::diag_warn!("osu-app: replay timeline difficulty graph off: {e}")).unwrap_or_default();
            Ok((Arc::new(analysis), graph))
        })
    }

    /// Forgets the current replay (the play left it, by "practice this" or any other road).
    pub fn clear(&mut self) {
        *self = Self::default();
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
        let font = self.font.get_or_insert_with(|| {
            let dir = crate::skin::asset_dir()?;
            let mut f = FontStore::new(100.0);
            f.add_font_files(&dir, "Fonts.Torus.Torus-Regular").ok()?;
            Some(f)
        });
        if let Some(f) = font.as_mut() {
            let bg = UiQuad::new(
                UiTexture::White,
                Corners { tl: [x, y], tr: [x + w, y], bl: [x, y + h], br: [x + w, y + h] },
                Corners::splat([0.0, 0.0, 0.0, 0.72]),
            );
            scene.ui_quad(&bg);
            draw_torus_line(scene, f, [x + 8.0 * k, y + 6.0 * k], 17.0 * k, [1.0, 1.0, 1.0, 0.95], &self.text);
        } else {
            scene.set_window_space(true);
            scene.rect([x, y], [w, h], [0.0, 0.0, 0.0, 0.72]);
            scene.text([x + 8.0 * k, y + 8.0 * k], 15.0 * k, [1.0, 1.0, 1.0, 0.95], Align::Left, &self.text);
            scene.set_window_space(false);
        }
    }
}

fn draw_torus_line(scene: &mut Scene, fonts: &mut FontStore, pos: [f32; 2], size: f32, color: [f32; 4], text: &str) {
    let mut pen = pos[0];
    let mut prev: Option<char> = None;
    for ch in text.chars() {
        let Some(g) = fonts.get("Torus-Regular", ch) else {
            prev = None;
            continue;
        };
        if let Some(p) = prev {
            pen += fonts.kerning(&g, p) * size;
        }
        if let Some(img) = g.texture {
            let x0 = pen + g.x_offset * size;
            let y0 = pos[1] + g.y_offset * size;
            let x1 = x0 + g.width * size;
            let y1 = y0 + g.height * size;
            let q = UiQuad::new(
                UiTexture::Image(img),
                Corners { tl: [x0, y0], tr: [x1, y0], bl: [x0, y1], br: [x1, y1] },
                Corners::splat(color),
            );
            scene.ui_quad(&q);
        }
        pen += g.x_advance * size;
        prev = Some(ch);
    }
}
