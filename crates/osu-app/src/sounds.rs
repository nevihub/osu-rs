//! Hit sounds from the user's selected lazer skin.
//!
//! `reference/library/skins.json` (written by `lazer-oracle skin-index`) names the selected skin and maps its
//! file names to sha256; the files live in lazer's content store at `<files_root>/<h[0]>/<h[0..2]>/<h>`. The
//! store is only ever read.

use crate::input::HitSound;
use osu_audio::{AudioEngine, SampleId};
use std::path::{Path, PathBuf};

/// // shortcut: one fixed sample set (`soft`); real per-note sample choice arrives when osu-core exposes samples.
const SAMPLE_SET: &str = "soft";

/// A sound file of this size or less has no audio in it (a bare WAV header): silent on purpose.
const HEADER_ONLY_BYTES: usize = 44;

pub fn default_skins_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reference/library/skins.json")
}

/// The loaded samples. A `None` is silent (missing, or silent on purpose).
#[derive(Default)]
pub struct HitSounds {
    normal: Option<SampleId>,
    tick: Option<SampleId>,
    pub volume: f32,
}

impl HitSounds {
    /// No hit sounds at all.
    pub fn none() -> Self {
        Self::default()
    }

    /// Plays the sound of a hit.
    pub fn play(&self, audio: &AudioEngine, sound: HitSound) {
        let id = match sound {
            HitSound::Normal => self.normal,
            HitSound::SliderTick => self.tick,
        };
        if let Some(id) = id {
            audio.play_sample(id, self.volume);
        }
    }

    /// One line for the console.
    pub fn describe(&self) -> String {
        let f = |s: Option<SampleId>| if s.is_some() { "loaded" } else { "silent" };
        format!("hit sounds: {SAMPLE_SET}-hitnormal {}, {SAMPLE_SET}-slidertick {}", f(self.normal), f(self.tick))
    }
}

/// Loads the two samples from the skin selected in `skins_json`. Errors say what is missing.
pub fn load(audio: &AudioEngine, skins_json: &Path, volume: f32) -> Result<HitSounds, String> {
    let text = std::fs::read_to_string(skins_json).map_err(|e| format!("cannot read {}: {e}", skins_json.display()))?;
    let doc: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", skins_json.display()))?;
    let root = doc.get("files_root").and_then(|v| v.as_str()).ok_or("skins.json has no files_root")?;
    let selected = doc.get("selected_skin_id").and_then(|v| v.as_str()).ok_or("skins.json names no selected skin")?;
    let skin = doc
        .get("skins")
        .and_then(|v| v.as_array())
        .and_then(|a| a.iter().find(|s| s.get("id").and_then(|v| v.as_str()) == Some(selected)))
        .ok_or("the selected skin is not in skins.json")?;
    let files = skin.get("files").and_then(|v| v.as_object()).filter(|f| !f.is_empty()).ok_or("the selected skin has no files (a built-in skin)")?;
    let name = skin.get("name").and_then(|v| v.as_str()).unwrap_or("?");

    let sample = |stem: &str| -> Result<Option<SampleId>, String> {
        for ext in ["wav", "ogg", "mp3"] {
            let file = format!("{SAMPLE_SET}-{stem}.{ext}");
            let Some(hash) = files.get(&file).and_then(|v| v.as_str()) else { continue };
            if hash.len() < 2 {
                return Err(format!("bad hash for {file}"));
            }
            let path = Path::new(root).join(&hash[..1]).join(&hash[..2]).join(hash);
            let bytes = std::fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
            if bytes.len() <= HEADER_ONLY_BYTES {
                return Ok(None);
            }
            return audio.load_sample(bytes).map(Some).map_err(|e| format!("{file}: {e}"));
        }
        Ok(None)
    };
    let sounds = HitSounds { normal: sample("hitnormal")?, tick: sample("slidertick")?, volume };
    println!("skin {name:?}: {}", sounds.describe());
    Ok(sounds)
}
