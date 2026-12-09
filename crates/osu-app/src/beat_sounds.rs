//! The sounds that play on the beat: Nightcore's drum pattern and Target Practice's metronome.
//!
//! Each update observes the beat at the current track time (STRONG: lazer's `BeatSyncedContainer`).

use crate::lazer_select::SampleBank;
use osu_audio::{AudioEngine, SampleId};
use osu_core::{BeatSample, ControlPoints, PlayableBeatmap, TimingPoint};
use osu_lazer::song_select::host::HostSample;
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Default)]
struct BeatClock {
    last_beat: Option<(TimingPoint, i64)>,
}

impl BeatClock {
    // lazer: osu.Game/Graphics/Containers/BeatSyncedContainer.cs BeatSyncedContainer.Update
    fn observe(&mut self, timing: TimingPoint, time: f64, divisor: f64) -> Option<(i64, f64)> {
        let mut beat_length = timing.beat_length / divisor;
        while beat_length < 50.0 {
            beat_length *= 2.0;
        }
        let elapsed = time - timing.time;
        let index = (elapsed / beat_length) as i64 - i64::from(elapsed < 0.0) - i64::from(timing.omit_first_bar_line);
        let previous = self.last_beat.replace((timing, index));
        if previous == self.last_beat {
            return None;
        }
        Some((index, elapsed.rem_euclid(beat_length)))
    }
}

struct Nightcore {
    clock: BeatClock,
    last_index: i64,
    slider_tick_rate: f64,
}

impl Nightcore {
    // lazer: osu.Game/Rulesets/Mods/ModNightcore.cs NightcoreBeatContainer.OnNewBeat / playBeatFor
    fn observe(&mut self, timing: TimingPoint, time: f64) -> impl Iterator<Item = BeatSample> {
        let samples = self.clock.observe(timing, time, 2.0).and_then(|(index, _)| {
            if index < 0 || index == self.last_index {
                return None;
            }
            self.last_index = index;
            Some(osu_core::nightcore_beat_samples(index, timing, self.slider_tick_rate))
        });
        samples.into_iter().flatten()
    }
}

struct Metronome {
    clock: BeatClock,
    first_hit: f64,
}

impl Metronome {
    // lazer: osu.Game/Rulesets/Mods/MetronomeBeat.cs MetronomeBeat.OnNewBeat
    fn observe(&mut self, timing: TimingPoint, time: f64) -> Option<BeatSample> {
        let (index, elapsed) = self.clock.observe(timing, time, 1.0)?;
        if elapsed < 16.0 && time >= self.first_hit - timing.beat_length * f64::from(timing.time_signature) {
            Some(BeatSample::Metronome { accent: index % i64::from(timing.time_signature) == 0 })
        } else {
            None
        }
    }
}

pub struct BeatSounds {
    control_points: ControlPoints,
    nightcore: Option<Nightcore>,
    metronome: Option<Metronome>,
    bank: SampleBank,
    /// The player's skin layers, asked first (lazer: `PausableSkinnableSound`): the user's skin, then the classic skin behind it.
    user_skin: Option<osu_skin::Skin>,
    fallback_skin: Option<osu_skin::Skin>,
    /// Samples a skin layer answered for, by lazer's name (`None` id: the skin silences it, so neither layer nor resources play).
    skin_ids: HashMap<String, Option<SampleId>>,
}

impl BeatSounds {
    /// `None` when neither mod is on. Samples come from lazer's resources only; see [`BeatSounds::new_with_skin`].
    pub fn new(map: &PlayableBeatmap, nightcore: bool, metronome: bool) -> Option<BeatSounds> {
        Self::with_skins(map, nightcore, metronome, None, None, crate::skin::asset_dir())
    }

    /// As [`BeatSounds::new`], but the samples are looked up in the player's skin `skin` first (the user's skin, then
    /// lazer's classic skin behind a folder skin), as lazer's `PausableSkinnableSound`s do (ModNightcore.cs, MetronomeBeat.cs).
    /// A built-in skin has no layers: its samples are lazer's resources, as before.
    pub fn new_with_skin(map: &PlayableBeatmap, nightcore: bool, metronome: bool, skin: Option<&str>) -> Option<BeatSounds> {
        let picked = crate::legacy::pick(skin).ok().flatten();
        let (user, fallback) = match picked {
            Some(p) => (Some(p.user), p.fallback),
            None => (None, None),
        };
        Self::with_skins(map, nightcore, metronome, user, fallback, crate::skin::asset_dir())
    }

    fn with_skins(map: &PlayableBeatmap, nightcore: bool, metronome: bool, user_skin: Option<osu_skin::Skin>, fallback_skin: Option<osu_skin::Skin>, dir: Option<PathBuf>) -> Option<BeatSounds> {
        if !nightcore && !metronome {
            return None;
        }
        Some(BeatSounds {
            control_points: map.control_points.clone(),
            nightcore: nightcore.then(|| Nightcore { clock: BeatClock::default(), last_index: -1, slider_tick_rate: map.difficulty.slider_tick_rate }),
            metronome: map.objects.first().filter(|_| metronome).map(|first| Metronome { clock: BeatClock::default(), first_hit: first.start_time }),
            bank: SampleBank::new(dir),
            user_skin,
            fallback_skin,
            skin_ids: HashMap::new(),
        })
    }

    /// The sample `name` resolved through the skin layers, if a layer answers for it (`Some(None)`: silenced on purpose).
    fn skin_id(&self, audio: &AudioEngine, name: &str) -> Option<Option<SampleId>> {
        let mut layers: Vec<&osu_skin::Skin> = Vec::new();
        if let Some(s) = &self.user_skin {
            layers.push(s);
        }
        if let Some(s) = &self.fallback_skin {
            layers.push(s);
        }
        skin_sample_id(audio, name, &layers)
    }

    /// Reads the samples now so the first beat costs nothing: a skin layer's file first, lazer's resources after.
    pub fn preload(&mut self, audio: &AudioEngine) {
        let mut names: Vec<&'static str> = Vec::new();
        if self.nightcore.is_some() {
            names.extend(["Gameplay/nightcore-hat", "Gameplay/nightcore-clap", "Gameplay/nightcore-kick", "Gameplay/nightcore-finish"]);
        }
        if self.metronome.is_some() {
            names.push("Gameplay/catch-banana");
        }
        for name in names {
            match self.skin_id(audio, name) {
                Some(id) => {
                    self.skin_ids.insert(name.to_string(), id);
                }
                None => self.bank.preload(audio, name),
            }
        }
    }

    pub(crate) fn restart(&mut self) {
        if let Some(nightcore) = self.nightcore.as_mut() {
            nightcore.clock = BeatClock::default();
            nightcore.last_index = -1;
        }
        if let Some(metronome) = self.metronome.as_mut() {
            metronome.clock = BeatClock::default();
        }
    }

    /// Observes the current beat of each enabled mod.
    pub fn tick(&mut self, audio: &AudioEngine, t: f64, paused: bool) {
        self.tick_with_sample_state(audio, t, paused, false);
    }

    pub(crate) fn tick_with_sample_state(&mut self, audio: &AudioEngine, t: f64, paused: bool, samples_disabled: bool) {
        if paused || !t.is_finite() {
            return;
        }
        let timing = self.control_points.timing_point_at(t);
        let nightcore = self.nightcore.iter_mut().flat_map(|nightcore| nightcore.observe(timing, t));
        let metronome = self.metronome.as_mut().and_then(|metronome| metronome.observe(timing, t));
        for sample in nightcore.chain(metronome) {
            if !samples_disabled {
                let (name, frequency) = name_of(sample);
                // preloaded from a skin layer: the skin's file (or its silence) stands, the resources are not asked
                match self.skin_ids.get(name) {
                    Some(Some(id)) => {
                        audio.play_sample_pitched(*id, 1.0, 0.0, frequency as f32);
                    }
                    Some(None) => {}
                    None => self.bank.play(audio, &HostSample { name: name.to_string(), frequency, volume: 1.0, balance: 0.0 }),
                }
            }
        }
    }
}

/// The engine key of a skin sample file (the same key `fountain_audio` gives the same file and name).
fn sample_cache_key(name: &str, bytes: &[u8]) -> PathBuf {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    PathBuf::from(format!("skin/{hash:016x}-{}/{name}", bytes.len()))
}

/// lazer: `PausableSkinnableSound`'s lookup through the skin layers: the first layer that has `name` answers with its
/// file (`Some(None)` when the layer silences it); `None` when no layer has it and lazer's resources answer instead.
fn skin_sample_id(audio: &AudioEngine, name: &str, layers: &[&osu_skin::Skin]) -> Option<Option<SampleId>> {
    for layer in layers {
        if let Ok(Some(sample)) = layer.sample(&[name]) {
            if sample.silent {
                return Some(None);
            }
            let key = sample_cache_key(sample.file.as_deref().unwrap_or(name), &sample.bytes);
            if let Ok(id) = audio.load_ui_sample_bytes(&key, sample.bytes) {
                return Some(Some(id));
            }
        }
    }
    None
}

fn name_of(s: BeatSample) -> (&'static str, f64) {
    match s {
        BeatSample::NightcoreHat => ("Gameplay/nightcore-hat", 1.0),
        BeatSample::NightcoreClap => ("Gameplay/nightcore-clap", 1.0),
        BeatSample::NightcoreKick => ("Gameplay/nightcore-kick", 1.0),
        BeatSample::NightcoreFinish => ("Gameplay/nightcore-finish", 1.0),
        // lazer: MetronomeBeat plays the first beat of a bar at frequency 1 and the others at 0.5
        BeatSample::Metronome { accent } => ("Gameplay/catch-banana", if accent { 1.0 } else { 0.5 }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metronome_skips_late_beats_and_remembers_the_observed_index() {
        let timing = TimingPoint::DEFAULT;
        let mut beat = Metronome { clock: BeatClock::default(), first_hit: 1000.0 };
        assert_eq!(beat.observe(timing, 1016.0), None);
        assert_eq!(beat.observe(timing, 1005.0), None);
        assert_eq!(beat.observe(timing, 2015.0), Some(BeatSample::Metronome { accent: false }));
        assert_eq!(beat.observe(timing, 2016.0), None);
    }

    /// A mono 16-bit 44.1 kHz WAV of `frames` frames (non-silent sample data).
    fn wav(frames: u32) -> Vec<u8> {
        let data = frames * 2;
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + data).to_le_bytes());
        b.extend_from_slice(b"WAVE");
        b.extend_from_slice(b"fmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&44100u32.to_le_bytes());
        b.extend_from_slice(&88200u32.to_le_bytes());
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&16u16.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&data.to_le_bytes());
        b.resize(b.len() + data as usize, 1);
        b
    }

    #[test]
    fn nightcore_and_metronome_samples_come_from_the_skin_first() {
        use osu_audio::{AudioConfig, FakeDeviceConfig};
        use osu_skin::{Skin, SkinOptions};
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("nightcore-hat.wav"), wav(100)).unwrap();
        std::fs::write(dir.path().join("catch-banana.wav"), wav(101)).unwrap();
        let skin = Skin::from_folder(dir.path(), SkinOptions::default()).unwrap();
        let (audio, _dev) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());

        // lazer: `PausableSkinnableSound` asks the skin (ModNightcore.cs / MetronomeBeat.cs): the skin's file answers
        // before lazer's resources; a name the skin has no file for is left to the resources (`None` here).
        let hat = skin_sample_id(&audio, "Gameplay/nightcore-hat", &[&skin]);
        assert!(matches!(hat, Some(Some(_))), "the skin's nightcore-hat should answer, got {hat:?}");
        let banana = skin_sample_id(&audio, "Gameplay/catch-banana", &[&skin]);
        assert!(matches!(banana, Some(Some(_))), "the skin's catch-banana should answer, got {banana:?}");
        assert_ne!(hat, banana, "different skin files must not share a sample id");
        assert_eq!(skin_sample_id(&audio, "Gameplay/nightcore-kick", &[&skin]), None, "a name the skin lacks falls through to the resources");

        // through the player's path: a BeatSounds built with the skin resolves those names from it at preload
        let osu = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/maps/linear.osu")).expect("reference/maps/linear.osu");
        let map = osu_core::load_playable(&osu, &osu_core::Mods::none()).expect("linear.osu");
        let mut beats = BeatSounds::with_skins(&map, true, true, Some(skin), None, None).expect("nightcore and metronome on");
        beats.preload(&audio);
        assert!(beats.skin_ids.get("Gameplay/nightcore-hat").copied().flatten().is_some(), "nightcore-hat resolved from the skin");
        assert!(beats.skin_ids.get("Gameplay/catch-banana").copied().flatten().is_some(), "catch-banana resolved from the skin");
        assert!(!beats.skin_ids.contains_key("Gameplay/nightcore-kick"), "nightcore-kick is left to lazer's resources");
    }

    #[test]
    fn nightcore_plays_only_the_current_beat_after_a_stall() {
        let timing = TimingPoint { beat_length: 100.0, ..TimingPoint::DEFAULT };
        let mut beat = Nightcore { clock: BeatClock::default(), last_index: -1, slider_tick_rate: 2.0 };
        assert_eq!(beat.observe(timing, 0.0).collect::<Vec<_>>(), [BeatSample::NightcoreFinish, BeatSample::NightcoreKick]);
        assert_eq!(beat.observe(timing, 171.0).collect::<Vec<_>>(), [BeatSample::NightcoreHat]);
        assert_eq!(beat.observe(timing, 175.0).count(), 0);
        let next = TimingPoint { time: 176.0, ..timing };
        assert_eq!(beat.observe(next, 176.0).collect::<Vec<_>>(), [BeatSample::NightcoreFinish, BeatSample::NightcoreKick]);
        assert_eq!(beat.observe(TimingPoint { time: 177.0, ..next }, 177.0).count(), 0);
    }
}
