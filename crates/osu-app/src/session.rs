//! What lives for the whole run: the sound engine (opened once, so a play start never reopens the device), the skin's
//! hit sounds (kept loaded between plays) and the raw input thread.

use crate::args::Args;
use crate::sounds::{AudioSettings, Layer};
use osu_audio::{AudioConfig, AudioEngine, AudioError, SampleId, SpeedMode};
use std::rc::Rc;

/// Notices about the sound device that the player must see (no device, exclusive mode refused). The window shows them
/// once there is a menu or a play to show them in (see `take_notice`).
static NOTICES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Queues a message for the player about the sound device (also written to the log).
pub(crate) fn post_notice(text: String) {
    crate::diag_warn!("audio: {text}");
    if let Ok(mut n) = NOTICES.lock() {
        n.push(text);
    }
}

/// Messages meant for the menu only (the startup tips): they wait while a play runs, so a late one never shows mid-play.
static MENU_NOTICES: std::sync::Mutex<Vec<(String, Option<&'static str>)>> = std::sync::Mutex::new(Vec::new());

/// Queues a message for the menu that is not about the sound device (the startup tips); logged without the audio prefix.
pub(crate) fn post_plain_notice(text: String) {
    post_tip(text, None);
}

/// [`post_plain_notice`] with a Windows settings page (`ms-settings:...`) that a click on the notification opens.
pub(crate) fn post_tip(text: String, link: Option<&'static str>) {
    crate::diag_warn!("{text}");
    if let Ok(mut n) = MENU_NOTICES.lock() {
        n.push((text, link));
    }
}

/// The next waiting menu-only message, if any.
pub(crate) fn take_menu_notice() -> Option<(String, Option<&'static str>)> {
    let mut n = MENU_NOTICES.lock().ok()?;
    if n.is_empty() { None } else { Some(n.remove(0)) }
}

/// The next waiting sound-device message, if any.
pub(crate) fn take_notice() -> Option<String> {
    let mut n = NOTICES.lock().ok()?;
    if n.is_empty() { None } else { Some(n.remove(0)) }
}

/// The message for a run with no sound device.
pub(crate) fn no_device_notice() -> String {
    "No audio output device found, so the game runs with no sound. Connect or enable one and restart the game to hear it.".to_string()
}

/// The message for an exclusive device that Windows refused (`why` is the reason it gave).
pub(crate) fn exclusive_refused_notice(why: &str) -> String {
    format!("Exclusive audio output was refused ({why}). Playing with shared audio output instead.")
}

/// Opens the sound engine the way the whole run uses it: the pitch is kept when the speed changes, and the device is
/// exclusive when asked for. Meant to be called once per run (the log line says so: a second one is a reopen).
///
/// A PC that cannot give a sound device still plays: with no output device at all the engine is a silent one (lazer's
/// "No sound" device: the clock runs in real time, nothing is heard) and a notice says so; an exclusive device that
/// Windows refuses (switched off for the device, or held by another program) opens in shared mode with a notice.
pub(crate) fn open_engine(args: &Args) -> Result<Rc<AudioEngine>, AudioError> {
    // The device is read once per run: a choice made in settings applies at the next start, also when a failed first
    // open is retried later in this run.
    static STARTUP_DEVICE: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    let device_id = STARTUP_DEVICE.get_or_init(|| crate::settings::current().output_device).clone();
    open_engine_with_device(args, device_id, AudioEngine::new)
}

/// [`open_engine`] with the device opener given (tests make it fail).
#[cfg(test)]
fn open_engine_with(args: &Args, open: impl FnOnce(AudioConfig) -> Result<AudioEngine, AudioError>) -> Result<Rc<AudioEngine>, AudioError> {
    open_engine_with_device(args, None, open)
}

fn open_engine_with_device(
    args: &Args,
    device_id: Option<String>,
    open: impl FnOnce(AudioConfig) -> Result<AudioEngine, AudioError>,
) -> Result<Rc<AudioEngine>, AudioError> {
    let cfg = AudioConfig { speed_mode: SpeedMode::PreservePitch, exclusive: args.exclusive, device_id, ..AudioConfig::default() };
    let engine = match open(cfg.clone()) {
        Ok(e) => {
            if let Some(why) = e.exclusive_refused() {
                post_notice(exclusive_refused_notice(why));
            }
            e
        }
        // Only "there is no output device" gets the silent engine, which never looks for a device again. Any other
        // failure (the audio service restarting, a driver error) may pass: it stays an error, as before.
        Err(AudioError::NoOutputDevice) => {
            crate::diag_warn!("audio: no output device; running with no sound");
            let silent = AudioEngine::new_silent(cfg)?;
            post_notice(no_device_notice());
            silent
        }
        Err(e) => return Err(e),
    };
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

/// A file's content fingerprint: its byte length and the FNV-1a hash of its bytes, the same scheme
/// `beat_sounds::sample_cache_key` (and `fountain_audio`'s) keys its engine cache by. A file replaced by one of
/// the same length but different bytes gets a different fingerprint, so the cache reloads it instead of playing
/// the old sound; unchanged bytes keep the loaded sample.
fn content_fingerprint(bytes: &[u8]) -> (usize, u64) {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    (bytes.len(), hash)
}

/// The hit sound files of the user's skin that are loaded in the engine, in loading order (so the map's own files,
/// loaded after them, can be unloaded again with `clear_samples_from`).
#[derive(Default)]
pub struct SampleCache {
    /// Which skin the files belong to (`--skin` / the setting); `None` before anything was loaded.
    skin: Option<Option<String>>,
    /// (layer, file name, content fingerprint, id) of each kept file, in gameplay sample loading order.
    kept: Vec<(Layer, String, (usize, u64), SampleId)>,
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

    pub(crate) fn find(&self, layer: Layer, name: &str, bytes: &[u8]) -> Option<SampleId> {
        let fingerprint = content_fingerprint(bytes);
        self.kept.iter().find(|(l, n, b, _)| *l == layer && n == name && *b == fingerprint).map(|k| k.3)
    }

    pub(crate) fn keep(&mut self, layer: Layer, name: &str, bytes: &[u8], id: SampleId) {
        self.kept.push((layer, name.to_owned(), content_fingerprint(bytes), id));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A WAV of silence (stereo, 32-bit float, 48 kHz), long enough for the clock to run on.
    fn quiet_wav(frames: usize) -> Vec<u8> {
        let data = frames * 8;
        let mut o = Vec::new();
        o.extend_from_slice(b"RIFF");
        o.extend_from_slice(&(36 + data as u32).to_le_bytes());
        o.extend_from_slice(b"WAVEfmt ");
        o.extend_from_slice(&16u32.to_le_bytes());
        o.extend_from_slice(&3u16.to_le_bytes());
        o.extend_from_slice(&2u16.to_le_bytes());
        o.extend_from_slice(&48_000u32.to_le_bytes());
        o.extend_from_slice(&(48_000u32 * 8).to_le_bytes());
        o.extend_from_slice(&8u16.to_le_bytes());
        o.extend_from_slice(&32u16.to_le_bytes());
        o.extend_from_slice(b"data");
        o.extend_from_slice(&(data as u32).to_le_bytes());
        o.resize(o.len() + data, 0);
        o
    }

    fn args() -> Args {
        crate::args::parse(["--mute".to_string()].into_iter()).expect("args parse")
    }

    #[test]
    fn a_pc_with_no_output_device_still_gets_an_engine_whose_clock_runs() {
        let engine = open_engine_with(&args(), |_| Err(AudioError::NoOutputDevice)).expect("a silent engine, not an error");
        assert!(engine.is_silent());
        assert_eq!(engine.stats().device_name, "No sound");
        engine.load_music(quiet_wav(48_000 * 3)).expect("music loads");
        engine.play();
        let clock = engine.clock();
        std::thread::sleep(std::time::Duration::from_millis(100));
        let (a, t0) = (clock.now_ms(), std::time::Instant::now());
        std::thread::sleep(std::time::Duration::from_millis(300));
        let moved = clock.now_ms() - a;
        let real = t0.elapsed().as_secs_f64() * 1000.0;
        // The silent pump drops time it could not keep up with (it never jumps), so on a loaded PC the clock may run
        // behind real time; it must run, and never ahead of it.
        assert!(moved >= 100.0 && moved <= real + 150.0, "the clock moved {moved} ms in {real} ms of real time");
        // the player is told
        let mut notices = Vec::new();
        while let Some(n) = take_notice() {
            notices.push(n);
        }
        assert!(notices.contains(&no_device_notice()), "{notices:?}");
    }

    #[test]
    fn a_content_fingerprint_sees_same_length_changes() {
        assert_eq!(content_fingerprint(b"abc"), content_fingerprint(b"abc"), "unchanged bytes keep their fingerprint (the cache reuses them)");
        assert_ne!(content_fingerprint(b"abc"), content_fingerprint(b"abd"), "same length, different bytes: a different fingerprint (the cache reloads)");
        assert_ne!(content_fingerprint(b"abc"), content_fingerprint(b"abcd"));
    }

    #[test]
    fn any_other_audio_error_is_still_an_error() {
        let r = open_engine_with(&args(), |_| Err(AudioError::Device("audio service is restarting".into())));
        assert!(matches!(r, Err(AudioError::Device(_))));
    }
}
