//! The song preview's decode job, run on the preview worker.

use super::*;

/// Reads the song and the preview point of difficulty `d` and decodes the preview stretch. Runs on the worker.
pub(super) fn prepare_preview(job: &Job, cancel: &dyn Fn() -> bool) -> Result<(DecodedMusic, f64), String> {
    let started = Instant::now();
    let (_, diff) = job.lib.difficulty(job.d).ok_or("bad library id")?;
    // lazer: the preview starts at `PreviewTime` of the map, or 40 % into the song when it has none. The library knows
    // the preview point of imported sets and (when its index has it) of lazer's; the `.osu` file is read only without it.
    let preview = diff
        .preview_time_ms
        .filter(|t| *t >= 0)
        .map(|t| t as f64)
        .or_else(|| job.lib.read_osu(job.d).ok().and_then(|b| preview_time(&b)));
    let preview_ms = preview.unwrap_or(if diff.length_ms > 0.0 { diff.length_ms * 0.4 } else { 0.0 });
    let start_ms = match job.start {
        TrackStart::Preview(offset) => (preview_ms + offset).max(0.0),
        TrackStart::Zero => 0.0,
    };
    let read_ms = started.elapsed().as_secs_f64() * 1000.0;
    // lazer: WorkingBeatmapCache.cs BeatmapManagerWorkingBeatmap.GetBeatmapTrack returns null for an empty
    // AudioFilename, for `virtual` and for a file that is not there, and WorkingBeatmap.LoadTrack falls
    // back to a virtual (silent) track: the preview is that silence from the preview point, not an error.
    // shortcut: the silent length here is the library's stored length only (1000 ms when it is unknown);
    // compute the playable length from the .osu file when a silent preview must loop at the map's length.
    let silent = || AudioEngine::decode_virtual_music(crate::loader::virtual_track_length_ms(diff.length_ms, 0.0), start_ms, Some(job.max_ms));
    let music = if crate::loader::audio_file_is_virtual(&diff.audio_file) {
        silent()
    } else {
        match job.lib.read_file(job.d.set, &diff.audio_file) {
            Ok(bytes) if !bytes.is_empty() => AudioEngine::decode_music_preview(bytes, true, start_ms, PREVIEW_HEAD_MS, job.max_ms, cancel).map_err(|e| e.to_string())?,
            _ => silent(),
        }
    };
    Ok((music, read_ms))
}

impl MenuApp<'_, '_> {
    /// The music preview's volumes. (Frame limit and the rest are the window owner's.)
    pub(crate) fn apply_settings(&mut self, s: &crate::settings::Settings) {
        self.fps_cap = self.args.cap_after_settings(s.fps_cap()).filter(|c| *c > 0.0);
        if !self.args.mute {
            self.preview.set_volumes(s.master, s.music);
        }
        if let Some(e) = &self.preview.engine {
            self.fountain_audio.load_for_skin(e, s.skin.as_deref());
        }
    }

    /// Whether the menu's preview holds the sound engine (it does not between `release_audio` and the menu's return).
    pub(crate) fn audio_held(&self) -> bool {
        self.preview.engine.is_some()
    }

    /// The play did not start: the preview takes the engine again and plays the selection.
    pub(crate) fn resume_audio(&mut self, kit: &Kit) {
        self.preview.resume(kit.audio.clone());
        if let Some(d) = self.list.menu.selection() {
            self.preview.selected(d, true);
        }
    }

    /// Lets go of the sound engine (a play is about to replace it; an exclusive device cannot be opened twice).
    pub(crate) fn release_audio(&mut self) {
        self.preview.suspend();
    }
}

impl Preview {
    pub(super) fn set_volumes(&mut self, master: f32, music: f32) {
        self.settings.master = master;
        self.settings.music = music;
        self.apply_volumes();
    }
}
