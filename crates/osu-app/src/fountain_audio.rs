//! The star fountains' sounds: `StarFountainSounds`' `SkinnableSound`s (`Gameplay/fountain-shoot` once, `Gameplay/fountain-loop` looping) played
//! on the audio engine, from the calls `osu_lazer::star_fountain::KiaiFountains::take_sounds` hands out.
//!
//! lazer: osu.Game/Screens/Menu/StarFountainSounds.cs

use crate::sounds::plan::{Builtin, Layer};
use osu_audio::{AudioEngine, LoopHandle, SampleId};
use osu_lazer::star_fountain::FountainSound;
use std::path::{Path, PathBuf};

fn sample_cache_key(name: &str, bytes: &[u8]) -> PathBuf {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    PathBuf::from(format!("skin/{hash:016x}-{}/{name}", bytes.len()))
}

/// One place a fountain sound may come from (see [`FountainAudio::candidates`]).
#[derive(Clone, Debug)]
pub struct FountainCandidate {
    /// The skin layer, or lazer's resources.
    pub layer: Layer,
    /// The file as listed in the skin, or the flat resource file name (`Samples.Gameplay.…`).
    pub file: String,
    /// The lookup name that matched (the skin piece, or the resource spelling).
    pub lookup: String,
    /// The skin file's bytes (`None` for a resource file).
    pub bytes: Option<Vec<u8>>,
    /// The resource file's path (`None` for a skin file).
    pub path: Option<PathBuf>,
    /// A skin file with no sound in it: lazer stops looking and plays nothing.
    pub silent: bool,
}

#[derive(Default)]
pub struct FountainAudio {
    /// `(shoot, loop)`, loaded at skin load time (never in `apply`).
    samples: Option<(Option<SampleId>, Option<SampleId>)>,
    /// The skin name `samples` was loaded for (`None` = not loaded yet).
    loaded_skin: Option<Option<String>>,
    handle: Option<LoopHandle>,
}

impl FountainAudio {
    fn load(audio: &AudioEngine, skin: Option<&str>) -> (Option<SampleId>, Option<SampleId>) {
        let picked = crate::legacy::pick(skin).ok().flatten();
        let builtin = crate::legacy::chosen_class(skin).as_deref().and_then(Builtin::of_class);
        let dir = crate::skin::asset_dir();
        Self::load_with(audio, picked.as_ref().map(|p| &p.user), picked.as_ref().and_then(|p| p.fallback.as_ref()), builtin, dir.as_deref())
    }

    /// Every place `lookup` may come from, in the order [`load_with`](Self::load_with) tries them: the user
    /// skin, then the fallback skin (each at most one file: the first lookup name it has), then lazer's
    /// resources (every existing `wav`/`mp3` for each resource spelling, in order). A silent skin file is
    /// still listed (`silent` set): lazer stops looking there. PROVEN against the oracle's `sound-skin`
    /// target (`tests/it/sound_oracle_skin.rs`): the first candidate is the file lazer's
    /// `SkinManager.GetSample(SampleInfo)` chain resolves to. One difference remains: a file that exists
    /// but does not decode is skipped here by the load, while lazer's store still hands it out (and plays
    /// nothing); no test skin has such a file.
    pub fn candidates(
        user_skin: Option<&osu_skin::Skin>,
        fallback_skin: Option<&osu_skin::Skin>,
        builtin: Option<Builtin>,
        asset_dir: Option<&Path>,
        lookup: &str,
    ) -> Vec<FountainCandidate> {
        let mut out = Vec::new();
        for (layer, skin) in [(Layer::Skin, user_skin), (Layer::Fallback, fallback_skin)] {
            let Some(skin) = skin else { continue };
            if let Ok(Some(sample)) = skin.sample(&[lookup]) {
                out.push(FountainCandidate {
                    layer,
                    file: sample.file.clone().unwrap_or_else(|| lookup.to_string()),
                    lookup: sample.lookup.clone(),
                    bytes: Some(sample.bytes),
                    path: None,
                    silent: sample.silent,
                });
            }
        }
        if let Some(dir) = asset_dir {
            let names = builtin.map_or_else(|| vec![lookup.to_string()], |b| b.resource_names(lookup));
            for name in names {
                let flat = name.replace('/', ".");
                for ext in ["wav", "mp3"] {
                    let file = format!("Samples.{flat}.{ext}");
                    let path = dir.join(&file);
                    if path.is_file() {
                        out.push(FountainCandidate {
                            layer: Layer::Resources,
                            file,
                            lookup: name.clone(),
                            bytes: None,
                            path: Some(path),
                            silent: false,
                        });
                    }
                }
            }
        }
        out
    }

    /// Resolves `Gameplay/fountain-shoot` and `Gameplay/fountain-loop`: user skin first, then fallback skin, then lazer resources.
    fn load_with(
        audio: &AudioEngine,
        user_skin: Option<&osu_skin::Skin>,
        fallback_skin: Option<&osu_skin::Skin>,
        builtin: Option<Builtin>,
        asset_dir: Option<&Path>,
    ) -> (Option<SampleId>, Option<SampleId>) {
        let read = |lookup: &str| {
            for c in Self::candidates(user_skin, fallback_skin, builtin, asset_dir, lookup) {
                if c.silent {
                    return None;
                }
                if let Some(bytes) = &c.bytes {
                    let key = sample_cache_key(&c.file, bytes);
                    if let Ok(id) = audio.load_ui_sample_bytes(&key, bytes.clone()) {
                        return Some(id);
                    }
                } else if let Some(path) = &c.path
                    && let Ok(id) = audio.load_ui_sample(path)
                {
                    return Some(id);
                }
            }
            None
        };
        (read("Gameplay/fountain-shoot"), read("Gameplay/fountain-loop"))
    }

    /// Preloads `Gameplay/fountain-shoot` and `Gameplay/fountain-loop` for `skin` at skin load time.
    /// Stops any active loop and reloads if `skin` changed since the last load.
    pub fn load_for_skin(&mut self, audio: &AudioEngine, skin: Option<&str>) {
        if self.loaded_skin.as_ref().is_some_and(|s| s.as_deref() == skin) {
            return;
        }
        self.stop_loop(audio);
        self.samples = Some(Self::load(audio, skin));
        self.loaded_skin = Some(skin.map(str::to_string));
    }

    /// Plays `events` using the preloaded samples; never reads or decodes files on the frame path.
    pub fn apply(&mut self, audio: &AudioEngine, events: &[FountainSound]) {
        if events.is_empty() {
            return;
        }
        let Some((shoot, looped)) = self.samples else {
            return;
        };
        for e in events {
            match *e {
                FountainSound::Shoot => {
                    if let Some(id) = shoot {
                        audio.play_sample_pitched(id, 1.0, 0.0, 1.0);
                    }
                }
                FountainSound::LoopStart => {
                    if let (Some(id), None) = (looped, self.handle) {
                        self.handle = audio.start_loop(id, 1.0, 0.0, 1.0);
                    }
                }
                FountainSound::LoopVolume(v) => {
                    if let Some(h) = self.handle {
                        audio.set_loop_volume(h, v);
                    }
                }
                FountainSound::LoopStop => self.stop_loop(audio),
            }
        }
    }

    /// Whether the loop sample is sounding (for tests).
    #[cfg(test)]
    pub(crate) fn loop_playing(&self) -> bool {
        self.handle.is_some()
    }

    pub(crate) fn stop_loop(&mut self, audio: &AudioEngine) {
        if let Some(handle) = self.handle.take() {
            audio.stop_loop(handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osu_audio::{AudioConfig, AudioEngine, FakeDeviceConfig};
    use osu_skin::{Skin, SkinOptions};

    fn minimal_wav(sample_byte: u8) -> Vec<u8> {
        let mut out = Vec::with_capacity(48);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(40u32).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&(16u32).to_le_bytes());
        out.extend_from_slice(&(1u16).to_le_bytes());
        out.extend_from_slice(&(1u16).to_le_bytes());
        out.extend_from_slice(&(44100u32).to_le_bytes());
        out.extend_from_slice(&(88200u32).to_le_bytes());
        out.extend_from_slice(&(2u16).to_le_bytes());
        out.extend_from_slice(&(16u16).to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(4u32).to_le_bytes());
        out.extend_from_slice(&[sample_byte, 0, sample_byte, 0]);
        out
    }

    #[test]
    fn folder_skin_fountain_sounds_are_asked_before_resources() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("fountain-shoot.wav"), minimal_wav(100)).unwrap();
        let skin = Skin::from_folder(dir.path(), SkinOptions::default()).unwrap();
        let (audio, _dev) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
        let (shoot, looped) = FountainAudio::load_with(&audio, Some(&skin), None, None, None);
        assert!(shoot.is_some(), "folder skin fountain-shoot.wav should be loaded");
        assert!(looped.is_none());
    }

    #[test]
    fn two_skins_with_different_fountain_shoot_bytes_give_different_samples() {
        let dir_a = tempfile::tempdir().unwrap();
        let dir_b = tempfile::tempdir().unwrap();
        std::fs::write(dir_a.path().join("fountain-shoot.wav"), minimal_wav(100)).unwrap();
        std::fs::write(dir_b.path().join("fountain-shoot.wav"), minimal_wav(200)).unwrap();
        let skin_a = Skin::from_folder(dir_a.path(), SkinOptions::default()).unwrap();
        let skin_b = Skin::from_folder(dir_b.path(), SkinOptions::default()).unwrap();
        let (audio, _dev) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
        let (shoot_a, _) = FountainAudio::load_with(&audio, Some(&skin_a), None, None, None);
        let (shoot_b, _) = FountainAudio::load_with(&audio, Some(&skin_b), None, None, None);
        assert!(shoot_a.is_some());
        assert!(shoot_b.is_some());
        assert_ne!(shoot_a, shoot_b, "different fountain-shoot.wav bytes must not share a cache key");
    }

    #[test]
    fn fountain_audio_reloads_on_skin_change_and_never_loads_in_apply() {
        let (audio, _dev) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
        let mut fountain = FountainAudio::default();
        // Calling apply before load_for_skin must not load anything in the frame path.
        fountain.apply(&audio, &[FountainSound::Shoot, FountainSound::LoopStart]);
        assert!(fountain.samples.is_none());
        assert!(fountain.loaded_skin.is_none());

        fountain.load_for_skin(&audio, Some("Argon"));
        assert_eq!(fountain.loaded_skin, Some(Some("Argon".to_string())));
        fountain.apply(&audio, &[FountainSound::LoopStart]);
        assert!(fountain.handle.is_some());

        // Switching skin stops the active loop and reloads for the new skin.
        fountain.load_for_skin(&audio, Some("OtherSkin"));
        assert_eq!(fountain.loaded_skin, Some(Some("OtherSkin".to_string())));
        assert!(fountain.handle.is_none());
    }
}
