//! Carries out [`SoundEvent`]s on the audio engine. Everything it needs is looked up in tables made at load time,
//! so handing it events does not allocate.

use super::director::{LoopKey, SoundEvent, TimedSound};
use super::plan::{CueKind, SoundPlan};
use osu_audio::{AudioEngine, LoopHandle, SampleId, MAX_LOOPS};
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
}

/// lazer lets each sample sound up to 6 times at once and silences the longest-playing one beyond that
/// (`OsuGameBase.SAMPLE_CONCURRENCY`, BASS `SampleOverrideLongestPlaying`).
// shortcut: osu-audio only has a global limit of `MAX_VOICES` and replaces the oldest voice of the same sample when
// all are busy, so a very dense pile of one sound plays more than 6 copies at once; upgrade by a per-sample voice
// limit in osu-audio (proposal in the report).
pub struct SoundPlayer {
    plan: Arc<SoundPlan>,
    ids: Vec<Option<SampleId>>,
    loops: Vec<(LoopKey, LoopHandle)>,
    pub stats: PlayStats,
}

impl SoundPlayer {
    /// Loads every distinct file of `plan` into the engine once.
    pub fn load(audio: &AudioEngine, plan: Arc<SoundPlan>) -> Result<(Self, LoadReport), String> {
        let started = Instant::now();
        let mut ids = Vec::with_capacity(plan.files.len());
        let mut report = LoadReport { files: plan.files.len(), bytes: 0, ms: 0.0, undecodable: Vec::new() };
        for f in &plan.files {
            report.bytes += f.bytes.len();
            match audio.load_sample(f.bytes.clone()) {
                Ok(id) => ids.push(Some(id)),
                Err(osu_audio::AudioError::SampleBankFull) => return Err(format!("the audio engine cannot hold {} sound files", plan.files.len())),
                Err(e) => {
                    report.undecodable.push(format!("{} ({}): {e}", f.name, f.layer.name()));
                    ids.push(None);
                }
            }
        }
        report.ms = started.elapsed().as_secs_f64() * 1000.0;
        Ok((Self { plan, ids, loops: Vec::with_capacity(MAX_LOOPS * 2), stats: PlayStats::default() }, report))
    }

    fn sample(&self, cue: u32) -> Option<SampleId> {
        let file = self.plan.cues[cue as usize].file?;
        self.ids[file as usize]
    }

    pub fn apply(&mut self, audio: &AudioEngine, events: &[TimedSound]) {
        for e in events {
            match e.event {
                SoundEvent::Shot { cue } => {
                    let c = &self.plan.cues[cue as usize];
                    match self.sample(cue) {
                        Some(id) => {
                            if audio.play_sample_with(id, c.volume, c.balance) {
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
                        match audio.start_loop(id, volume, balance, ratio) {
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
                        audio.set_loop_volume(*h, volume);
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

    pub fn running_loops(&self) -> usize {
        self.loops.len()
    }

    pub fn plan(&self) -> &Arc<SoundPlan> {
        &self.plan
    }
}
