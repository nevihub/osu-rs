//! The one shared holder of the current watched replay's [`ReplayAnalysis`] (the pure practice
//! choices over it are osu-practice's `replay_stats`, re-exported below). The analysis is built
//! once at prepare, off the frame path, on one worker thread; the HUD's timeline marks and the
//! mistake keys/readout all read this holder. An unanalysable replay (Autopilot, a different
//! beatmap) leaves it empty: keys do nothing, no readout, the reason logged once.
//! (Idea from the "Rewind" replay analyzer, MIT — ideas only.)

use crate::replay_analysis::ReplayAnalysis;
use osu_render::{Align, Scene};
use std::sync::Arc;
use std::time::Instant;
use winit::keyboard::KeyCode;

pub use osu_practice::replay_stats::{
    AnalysisHolder, AnalysisResult, SEEK_LEAD_MS, is_mistake, mistake_seek_target, practice_section_for, readout_text,
};

/// Previous/next mistake and "practice this" keys. Free in a play (the replay keys are
/// Space, Comma/Period, arrows, Shift; the practice keys I/O/P, T, U, M, brackets, F1, F7).
pub const PREV_MISTAKE_KEY: KeyCode = KeyCode::F8;
pub const NEXT_MISTAKE_KEY: KeyCode = KeyCode::F9;
pub const PRACTICE_THIS_KEY: KeyCode = KeyCode::F6;

/// How often the readout's numbers are rebuilt (the text itself is redrawn every frame).
pub const READOUT_REFRESH_MS: u64 = 250;

/// osu-practice's [`AnalysisHolder`] (through `Deref`) plus the readout line as last built,
/// and when (rebuilt at most every [`READOUT_REFRESH_MS`], never per frame).
#[derive(Default)]
pub struct ReplayStatsHolder {
    core: AnalysisHolder,
    text: [String; 3],
    text_at: Option<Instant>,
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
    /// Runs `work` (one analysis) on the holder's worker thread; failures go
    /// to the app's log once.
    pub fn start(work: impl FnOnce() -> AnalysisResult + Send + 'static) -> Self {
        Self { core: AnalysisHolder::start(work, |m| crate::diag_warn!("{}", m)), ..Self::default() }
    }
    /// Starts the one analysis of the replay the player is playing (`replay` on `map`, at
    /// `extras`): the same frames and map the player uses, for a watched `.osr`, an
    /// own play being rewatched from the results, or autoplay — rejudged by the same
    /// [`ReplayAnalysis::analyze_frames_with_hit_animations`] with the current settings. A replay
    /// without frames leaves the holder empty, with no thread started. Pure's built-in
    /// ReplayAnalysisOverlay reads the replay frames directly in App::bind_replay_source.
    pub fn for_player(replay: &crate::offscreen::Replay, map: &Arc<osu_core::PlayableBeatmap>, extras: &crate::mod_extras::ModExtras) -> Self {
        let frames = replay.analysis_frames();
        if crate::edition::pure() || frames.is_empty() {
            return Self::empty();
        }
        let map = Arc::clone(map);
        let (conditions, source) = (extras.fail_conditions(), replay.source());
        // Snapshot the setting here, before the analysis worker can be delayed.
        let animations = crate::settings::hit_animations();
        Self::start(move || ReplayAnalysis::analyze_frames_with_hit_animations(map, &frames, conditions, source, animations).map(Arc::new))
    }

    /// Forgets the current replay (the play left it, by "practice this" or any other road).
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The horizontal meter lives at the bottom centre. Vertical meters own their counters.
    pub fn paint(&mut self, scene: &mut Scene, window: [f32; 2], _pointer: [f32; 2], t: f64) {
        if !crate::settings::replay_hit_error_readout() {
            return;
        }
        let Some(a) = self.analysis() else { return };
        let now = Instant::now();
        if self.text_at.is_none_or(|at| now.duration_since(at).as_millis() >= u128::from(READOUT_REFRESH_MS)) {
            let global = a.global_hit_errors_at(t);
            let ur = |v: Option<f64>| v.map_or_else(|| "-".into(), |n| format!("{n:.1}"));
            self.text = [
                ur(global.unstable_rate),
                ur(a.local_hit_errors_at(t).unstable_rate),
                global.mean_ms.map_or_else(|| "-".into(), |n| format!("{n:+.1} ms")),
            ];
            self.text_at = Some(now);
        }
        paint_values(scene, window, &self.text);
    }
}

fn paint_values(scene: &mut Scene, [w, h]: [f32; 2], values: &[String; 3]) {
    use crate::practice_ui::*;
    let scale = crate::legacy::hud::hud_scale(w, h);
    let top = h - (crate::legacy::hud::METER_HEIGHT + 5. + 24.) * scale;
    scene.set_window_space(true);
    let mut ui = Panel { scene, origin: [w / 2. - 142. * scale, top], scale };
    ui.rounded([0., 0., 284., 24.], 12., [0.055, 0.042, 0.085, 0.83]);
    for ((x, dx, width, key), value) in [(12., 24., 46., "UR"), (90., 21., 46., "1s"), (166., 41., 68., "Mean")].into_iter().zip(values) {
        ui.label([x, 12., dx - 3.], Align::Left, HEAD, 15., LILAC, key);
        ui.label([x + dx, 12., width], Align::Left, BODY, 16., WHITE, value);
    }
    scene.set_window_space(false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizontal_meter_readout_stays_centred_and_clear_of_the_bar() {
        for (w, h) in [(640, 480), (1280, 720), (1920, 1080)] {
            let mut scene = Scene::new();
            paint_values(&mut scene, [w as f32, h as f32], &["102.3".into(), "88.1".into(), "-13.5 ms".into()]);
            let mut r = pollster::block_on(osu_render::Renderer::new_offscreen(w, h, Default::default())).unwrap();
            r.render(&scene).unwrap();
            let image = r.read_pixels().unwrap();
            let meter_top = h as f32 - crate::legacy::hud::METER_HEIGHT * crate::legacy::hud::hud_scale(w as f32, h as f32);
            let mut bounds = [w, 0];
            for (x, y, pixel) in image.enumerate_pixels() {
                if pixel[0] > 110 {
                    assert!((y as f32) < meter_top);
                    bounds = [bounds[0].min(x), bounds[1].max(x)];
                }
            }
            assert!(bounds[0] < w / 2 && bounds[1] > w / 2);
            assert!((bounds[0] + bounds[1]).abs_diff(w) < w / 20);
        }
    }
}
