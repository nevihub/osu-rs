//! Carries out [`SoundEvent`]s on the audio engine. Everything it needs is looked up in tables made at load time,
//! so handing it events does not allocate.

use super::director::{LoopKey, SoundEvent, TimedSound};
use super::plan::{CueKind, Layer, SoundPlan};
use crate::session::SampleCache;
use osu_audio::{AudioEngine, HitStamps, LoopHandle, SampleId, MAX_LOOPS};
use std::sync::Arc;
use std::time::Instant;

/// What the player did, for the run summary.
#[derive(Clone, Debug, Default)]
pub struct PlayStats {
    /// One-shots handed to the engine, by cue kind (`CueKind::index`).
    pub shots: [u64; CueKind::COUNT],
    /// One-shots of a sound that is silent on purpose or was not found: nothing to play.
    pub silent: u64,
    /// One-shots the engine refused (its trigger queue was full).
    pub dropped: u64,
    pub loops_started: u64,
    /// Loops the engine could not start (all slots busy).
    pub loops_refused: u64,
}

impl PlayStats {
    pub fn total_shots(&self) -> u64 {
        self.shots.iter().sum()
    }
}

/// What loading the sound files took.
#[derive(Clone, Debug)]
pub struct LoadReport {
    pub files: usize,
    pub bytes: usize,
    pub ms: f64,
    /// Files the engine could not decode (they play as silence; each is named here and printed at start).
    pub undecodable: Vec<String>,
    /// Files left out because the engine holds a fixed number of samples (`SampleBankFull`): they play as silence.
    pub left_out: usize,
}

/// lazer lets each sample sound up to 6 times at once and silences the longest-playing one beyond that
/// (`OsuGameBase.SAMPLE_CONCURRENCY`, BASS `SampleOverrideLongestPlaying`): every sample here is loaded with
/// `osu_audio::SAMPLE_CONCURRENCY`.
pub struct SoundPlayer {
    plan: Arc<SoundPlan>,
    ids: Vec<Option<SampleId>>,
    loops: Vec<(LoopKey, LoopHandle)>,
    /// The live hitsound volume over the one the plan was built with.
    scale: f32,
    pub stats: PlayStats,
}

impl SoundPlayer {
    /// Loads every distinct file of `plan` into the engine once.
    pub fn load(audio: &AudioEngine, plan: Arc<SoundPlan>) -> Result<(Self, LoadReport), String> {
        let started = Instant::now();
        let mut ids = Vec::with_capacity(plan.files.len());
        let mut report = LoadReport { files: plan.files.len(), bytes: 0, ms: 0.0, undecodable: Vec::new(), left_out: 0 };
        let mut full = false;
        for f in &plan.files {
            report.bytes += f.bytes.len();
            if full {
                // The bank is full: the rest play as silence instead of the play being refused.
                report.left_out += 1;
                ids.push(None);
                continue;
            }
            match audio.load_sample_with_concurrency(f.bytes.clone(), osu_audio::SAMPLE_CONCURRENCY) {
                Ok(id) => ids.push(Some(id)),
                Err(osu_audio::AudioError::SampleBankFull) => {
                    full = true;
                    report.left_out += 1;
                    ids.push(None);
                }
                Err(e) => {
                    report.undecodable.push(format!("{} ({}): {e}", f.name, f.layer.name()));
                    ids.push(None);
                }
            }
        }
        report.ms = started.elapsed().as_secs_f64() * 1000.0;
        Ok((Self { plan, ids, loops: Vec::with_capacity(MAX_LOOPS * 2), scale: 1.0, stats: PlayStats::default() }, report))
    }

    /// Like [`load`](Self::load) for an engine that lives for the whole run: the files of the user's skin stay loaded
    /// between plays (`cache` knows them; only files it lacks are loaded), the map's own files are loaded after
    /// them and unloaded again by [`SampleCache::end_play`]. `skin` names the skin the plan was made with.
    pub fn load_cached(audio: &AudioEngine, plan: Arc<SoundPlan>, cache: &mut SampleCache, skin: Option<&str>) -> Result<(Self, LoadReport, usize), String> {
        let started = Instant::now();
        cache.use_skin(audio, skin);
        // The previous play's own files go; the skin's stay.
        cache.end_play(audio);
        let mut ids: Vec<Option<SampleId>> = vec![None; plan.files.len()];
        let mut report = LoadReport { files: plan.files.len(), bytes: 0, ms: 0.0, undecodable: Vec::new(), left_out: 0 };
        let mut reused = 0;
        let mut full = false;
        // The skin's files first (so they stay a block at the start of the engine's list), then the map's.
        for beatmap_pass in [false, true] {
            for (i, f) in plan.files.iter().enumerate() {
                if (f.layer == Layer::Beatmap) != beatmap_pass {
                    continue;
                }
                report.bytes += f.bytes.len();
                if !beatmap_pass && let Some(id) = cache.find(f.layer, &f.name, &f.bytes) {
                    ids[i] = Some(id);
                    reused += 1;
                    continue;
                }
                if full {
                    report.left_out += 1;
                    continue;
                }
                match audio.load_sample(f.bytes.clone()) {
                    Ok(id) => {
                        ids[i] = Some(id);
                        if !beatmap_pass {
                            cache.keep(f.layer, &f.name, &f.bytes, id);
                        }
                    }
                    Err(osu_audio::AudioError::SampleBankFull) => {
                        full = true;
                        report.left_out += 1;
                    }
                    Err(e) => report.undecodable.push(format!("{} ({}): {e}", f.name, f.layer.name())),
                }
            }
        }
        report.ms = started.elapsed().as_secs_f64() * 1000.0;
        Ok((Self { plan, ids, loops: Vec::with_capacity(MAX_LOOPS * 2), scale: 1.0, stats: PlayStats::default() }, report, reused))
    }

    fn sample(&self, cue: u32) -> Option<SampleId> {
        let file = self.plan.cues[cue as usize].file?;
        self.ids[file as usize]
    }

    /// lazer: `DrawableRuleset`'s `gameplayMixer.Volume.BindTo(HitsoundVolume)`: the hit sounds of the rest of the play follow the setting.
    /// The combo break sound is not on that mixer.
    pub fn set_hitsound(&mut self, live: f32) {
        self.scale = if self.plan.hitsound > 0.0 { live.max(0.0) / self.plan.hitsound } else { 1.0 };
    }

    fn gain(&self, kind: CueKind) -> f32 {
        if matches!(kind, CueKind::ComboBreak) { 1.0 } else { self.scale }
    }

    pub fn apply(&mut self, audio: &AudioEngine, events: &[TimedSound]) {
        self.apply_timed(audio, events, HitStamps::default());
    }

    /// Like [`apply`](Self::apply) for the sounds a key press caused: each one-shot carries the press's `stamps`, so
    /// the audio latency breakdown covers it (`osu_audio::HitLatency`).
    pub fn apply_timed(&mut self, audio: &AudioEngine, events: &[TimedSound], stamps: HitStamps) {
        for e in events {
            match e.event {
                SoundEvent::Shot { cue } => {
                    let c = &self.plan.cues[cue as usize];
                    match self.sample(cue) {
                        Some(id) => {
                            if audio.play_sample_timed(id, c.volume * self.gain(c.kind), c.balance, stamps) {
                                self.stats.shots[c.kind.index()] += 1;
                            } else {
                                self.stats.dropped += 1;
                            }
                        }
                        None => self.stats.silent += 1,
                    }
                }
                SoundEvent::LoopStart { key, cue, volume, balance, ratio } => {
                    if let Some(id) = self.sample(cue) {
                        match audio.start_loop(id, volume * self.scale, balance, ratio) {
                            Some(h) => {
                                self.stats.loops_started += 1;
                                self.loops.push((key, h));
                            }
                            None => self.stats.loops_refused += 1,
                        }
                    }
                }
                SoundEvent::LoopSet { key, volume, balance, ratio } => {
                    if let Some((_, h)) = self.loops.iter().find(|(k, _)| *k == key) {
                        audio.set_loop_volume(*h, volume * self.scale);
                        audio.set_loop_balance(*h, balance);
                        audio.set_loop_ratio(*h, ratio);
                    }
                }
                SoundEvent::LoopStop { key } => {
                    if let Some(at) = self.loops.iter().position(|(k, _)| *k == key) {
                        let (_, h) = self.loops.swap_remove(at);
                        audio.stop_loop(h);
                    }
                }
            }
        }
    }

    /// Stops every loop (the window closes, or play ends).
    pub fn stop_all(&mut self, audio: &AudioEngine) {
        for (_, h) in self.loops.drain(..) {
            audio.stop_loop(h);
        }
    }

    pub fn plan(&self) -> &Arc<SoundPlan> {
        &self.plan
    }
}

#[cfg(test)]
mod tests {
    use super::super::plan::{Layer, PlanFile, PlanStats};
    use super::*;
    use osu_audio::{AudioConfig, FakeDeviceConfig};

    fn wav() -> Vec<u8> {
        let frames = 64usize;
        let data = frames * 8;
        let mut o = Vec::new();
        o.extend_from_slice(b"RIFF");
        o.extend_from_slice(&(36 + data as u32).to_le_bytes());
        o.extend_from_slice(b"WAVEfmt ");
        o.extend_from_slice(&16u32.to_le_bytes());
        o.extend_from_slice(&3u16.to_le_bytes());
        o.extend_from_slice(&2u16.to_le_bytes());
        o.extend_from_slice(&44_100u32.to_le_bytes());
        o.extend_from_slice(&(44_100u32 * 8).to_le_bytes());
        o.extend_from_slice(&8u16.to_le_bytes());
        o.extend_from_slice(&32u16.to_le_bytes());
        o.extend_from_slice(b"data");
        o.extend_from_slice(&(data as u32).to_le_bytes());
        for i in 0..frames {
            let v = (i as f32 * 0.05).sin() * 0.2;
            o.extend_from_slice(&v.to_le_bytes());
            o.extend_from_slice(&v.to_le_bytes());
        }
        o
    }

    /// More sound files than the engine can hold: the play goes on without the extra ones.
    #[test]
    fn a_full_sample_bank_leaves_the_extra_files_silent() {
        let (audio, _device) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
        let files: Vec<PlanFile> = (0..300).map(|i| PlanFile { layer: Layer::Beatmap, name: format!("s{i}.wav"), bytes: wav() }).collect();
        let plan = Arc::new(SoundPlan {
            cues: Vec::new(),
            files,
            objects: Vec::new(),
            combo_break: None,
            positional: 0.0,
            hitsound: 0.6,
            always_play_first_combo_break: false,
            spinner_frequency_modulate: false,
            stats: PlanStats::default(),
        });
        let (player, rep) = SoundPlayer::load(&audio, plan).expect("loads what fits instead of failing");
        assert_eq!(rep.files, 300);
        assert!(rep.left_out > 0 && rep.left_out < 300, "left out {}", rep.left_out);
        assert_eq!(player.ids.iter().filter(|i| i.is_some()).count() + rep.left_out, 300);
        assert!(rep.undecodable.is_empty());
    }

    /// A skin file replaced by one of the same length but different bytes must reload (not reuse the old sound),
    /// while unchanged bytes keep reusing the loaded sample.
    #[test]
    fn a_changed_same_length_skin_file_reloads_and_an_unchanged_one_is_kept() {
        let (audio, _device) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
        let plan_with = |bytes: Vec<u8>| {
            Arc::new(SoundPlan {
                cues: Vec::new(),
                files: vec![PlanFile { layer: Layer::Skin, name: "hitnormal.wav".to_string(), bytes }],
                objects: Vec::new(),
                combo_break: None,
                positional: 0.0,
                hitsound: 0.6,
                always_play_first_combo_break: false,
                spinner_frequency_modulate: false,
                stats: PlanStats::default(),
            })
        };
        let mut cache = SampleCache::default();
        let (first, _, reused) = SoundPlayer::load_cached(&audio, plan_with(wav()), &mut cache, Some("test")).expect("loads");
        assert_eq!(reused, 0);
        let (again, _, reused) = SoundPlayer::load_cached(&audio, plan_with(wav()), &mut cache, Some("test")).expect("loads");
        assert_eq!(reused, 1, "unchanged bytes reuse the loaded sample");
        assert_eq!(again.ids, first.ids);
        let mut changed = wav();
        let last = changed.len() - 1;
        changed[last] ^= 0xff;
        let (reloaded, _, reused) = SoundPlayer::load_cached(&audio, plan_with(changed), &mut cache, Some("test")).expect("loads");
        assert_eq!(reused, 0, "same length, different bytes: not the cached sound");
        assert_ne!(reloaded.ids, first.ids, "the changed file loads as a new sample");
        assert_eq!(cache.kept(), 2, "the old entry stays loaded (the skin block is a prefix); the new one is kept after it");
    }
}
