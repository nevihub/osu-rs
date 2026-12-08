//! The star fountains' sounds: `StarFountainSounds`' `SkinnableSound`s (`Gameplay/fountain-shoot` once, `Gameplay/fountain-loop` looping) played
//! on the audio engine, from the calls `osu_lazer::star_fountain::KiaiFountains::take_sounds` hands out.
//!
//! lazer: osu.Game/Screens/Menu/StarFountainSounds.cs
//!
//! shortcut: a folder skin's own `fountain-shoot` / `fountain-loop` files are not asked (only lazer's resources, through the built-in skin's
//! lookup names: Argon has its own files); upgrade when a skin that ships them matters.

use crate::sounds::plan::Builtin;
use osu_audio::{AudioEngine, LoopHandle, SampleId};
use osu_lazer::star_fountain::FountainSound;

#[derive(Default)]
pub struct FountainAudio {
    /// `(shoot, loop)`, read on the first call
    samples: Option<(Option<SampleId>, Option<SampleId>)>,
    handle: Option<LoopHandle>,
}

impl FountainAudio {
    fn load(audio: &AudioEngine, skin: Option<&str>) -> (Option<SampleId>, Option<SampleId>) {
        let Some(dir) = crate::skin::asset_dir() else { return (None, None) };
        let builtin = crate::legacy::chosen_class(skin).as_deref().and_then(Builtin::of_class);
        let read = |lookup: &str| {
            let names = builtin.map_or_else(|| vec![lookup.to_string()], |b| b.resource_names(lookup));
            names.iter().find_map(|name| {
                let flat = name.replace('/', ".");
                ["wav", "mp3"].iter().find_map(|ext| {
                    audio.load_ui_sample(&dir.join(format!("Samples.{flat}.{ext}"))).ok()
                })
            })
        };
        (read("Gameplay/fountain-shoot"), read("Gameplay/fountain-loop"))
    }

    /// Plays `events` (`skin`: the `--skin` choice, for the lookup names).
    pub fn apply(&mut self, audio: &AudioEngine, skin: Option<&str>, events: &[FountainSound]) {
        if events.is_empty() {
            return;
        }
        let (shoot, looped) = *self.samples.get_or_insert_with(|| Self::load(audio, skin));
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

    pub(crate) fn stop_loop(&mut self, audio: &AudioEngine) {
        if let Some(handle) = self.handle.take() {
            audio.stop_loop(handle);
        }
    }
}
