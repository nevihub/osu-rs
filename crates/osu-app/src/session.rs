//! What lives for the whole run: the sound engine (opened once, so a play start never reopens the device), the skin's
//! hit sounds (kept loaded between plays) and the raw input thread.

use crate::args::Args;
use crate::sounds::{AudioSettings, Layer};
use osu_audio::{AudioConfig, AudioEngine, AudioError, SampleId, SpeedMode};
use std::rc::Rc;

/// Opens the sound engine the way the whole run uses it: the pitch is kept when the speed changes, and the device is
/// exclusive when asked for. Meant to be called once per run (the log line says so: a second one is a reopen).
pub(crate) fn open_engine(args: &Args) -> Result<Rc<AudioEngine>, AudioError> {
    let engine = AudioEngine::new(AudioConfig { speed_mode: SpeedMode::PreservePitch, exclusive: args.exclusive, ..AudioConfig::default() })?;
    println!("audio: engine opened at {:.0} ms of the run (one for the whole run)", crate::hub::since_start_ms());
    let a = engine.stats();
    crate::diag::session_set(
        "audio",
        serde_json::json!({
            "device": a.device_name,
            "path": a.output_path.to_string(),
            "fallback_reason": a.fallback_reason,
            "sample_rate": a.sample_rate,
            "channels": a.channels,
            "period_ms": a.period_ms,
            "period_frames": a.period_frames,
            "buffer_frames": a.buffer_frames,
            "output_delay_ms": a.output_delay_ms,
            "raw_mode": a.raw_mode,
            "exclusive_requested": args.exclusive,
            "opened_ms": crate::hub::since_start_ms().round(),
        }),
    );
    Ok(Rc::new(engine))
}

/// Brings an engine that was used before back to the state of a fresh one: the speed (and its mode) of a play, the
/// volumes, nothing sounding. The music in it stays until the next one is installed.
pub(crate) fn reset_engine(audio: &AudioEngine, settings: &AudioSettings) {
    audio.pause();
    audio.set_rate(1.0);
    if let Err(e) = audio.set_speed_mode(SpeedMode::PreservePitch) {
        crate::diag_warn!("audio: cannot set the pitch mode: {e}");
    }
    audio.set_volumes(settings.master, settings.music, crate::track_fx::effects_gain());
}

/// The hit sound files of the user's skin that are loaded in the engine, in loading order (so the map's own files,
/// loaded after them, can be unloaded again with `clear_samples_from`).
#[derive(Default)]
pub struct SampleCache {
    /// Which skin the files belong to (`--skin` / the setting); `None` before anything was loaded.
    skin: Option<Option<String>>,
    /// (layer, file name, byte length, id) of each kept file; the id is the engine's sample number, so the index in
    /// this list is the sample number too.
    kept: Vec<(Layer, String, usize, SampleId)>,
}

impl SampleCache {
    /// How many files are kept (the samples before the map's own).
    pub fn kept(&self) -> usize {
        self.kept.len()
    }

    /// The map's own samples are done with: they are unloaded and the skin's stay.
    pub fn end_play(&self, audio: &AudioEngine) {
        if let Err(e) = audio.clear_samples_from(self.kept.len()) {
            crate::diag_warn!("audio: cannot unload the map's hit sounds: {e}");
        }
    }

    /// Starts the cache over for skin `skin` when it is not the one it holds (all samples go).
    pub(crate) fn use_skin(&mut self, audio: &AudioEngine, skin: Option<&str>) {
        let key = Some(skin.map(str::to_owned));
        if self.skin != key || audio.sample_count() < self.kept.len() {
            if let Err(e) = audio.clear_samples_from(0) {
                crate::diag_warn!("audio: cannot unload the hit sounds: {e}");
            }
            self.kept.clear();
            self.skin = key;
        }
    }

    pub(crate) fn find(&self, layer: Layer, name: &str, len: usize) -> Option<SampleId> {
        self.kept.iter().find(|(l, n, b, _)| *l == layer && n == name && *b == len).map(|k| k.3)
    }

    pub(crate) fn keep(&mut self, layer: Layer, name: &str, len: usize, id: SampleId) {
        self.kept.push((layer, name.to_owned(), len, id));
    }
}
