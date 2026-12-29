//! Carries out [`SoundEvent`]s on the audio engine. Everything it needs is looked up in tables made at load time,
//! so handing it events does not allocate.

use super::director::{LoopKey, SoundEvent, TimedSound};
use super::plan::{CueKind, Layer, SoundPlan};
use crate::session::SampleCache;
use osu_audio::{AudioEngine, AudioError, DecodedSample, HitStamps, LoopHandle, SampleId, MAX_LOOPS, MAX_SAMPLES};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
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

/// The files of a [`SoundPlan`] decoded so far, by their place in it.
pub type Decoded = Vec<Option<Result<DecodedSample, AudioError>>>;

/// The thread of [`SoundPlayer::decode_ahead`]. Dropped before it is joined (the play is not coming), it stops after the file it is at.
pub struct SoundsAhead {
    cancel: Arc<AtomicBool>,
    thread: Option<JoinHandle<Decoded>>,
}

impl SoundsAhead {
    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Waits for the files (none when the thread failed: they are then decoded as they are loaded).
    pub fn join(mut self) -> Decoded {
        self.thread.take().and_then(|t| t.join().ok()).unwrap_or_default()
    }
}

impl Drop for SoundsAhead {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// The places in `plan` in the order they are loaded: the skin's files first (so they stay a block at the start of the engine's list),
/// then the map's.
fn load_order(plan: &SoundPlan) -> impl Iterator<Item = usize> + '_ {
    [false, true].into_iter().flat_map(move |map| (0..plan.files.len()).filter(move |&i| (plan.files[i].layer == Layer::Beatmap) == map))
}

/// Decodes the `wanted` files of `plan` in the order they are loaded, until `room` of them did (a file that does not decode takes no
/// place in the engine) or `cancel` is set.
fn decode_files<T, E>(plan: &SoundPlan, wanted: &[bool], room: usize, cancel: &AtomicBool, decode: impl Fn(Arc<Vec<u8>>) -> Result<T, E>) -> Vec<Option<Result<T, E>>> {
    let mut out: Vec<_> = plan.files.iter().map(|_| None).collect();
    let mut left = room;
    for i in load_order(plan).filter(|&i| wanted[i]) {
        if left == 0 || cancel.load(Ordering::Relaxed) {
            break;
        }
        let decoded = decode(Arc::clone(&plan.files[i].bytes));
        left -= usize::from(decoded.is_ok());
        out[i] = Some(decoded);
    }
    out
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

/// A tracked layer can restart before the mixer has finished fading its previous voice.
struct PendingLoop {
    key: LoopKey,
    id: SampleId,
    volume: f32,
    balance: f32,
    ratio: f32,
}

/// lazer lets each sample sound up to 6 times at once and silences the longest-playing one beyond that
/// (`OsuGameBase.SAMPLE_CONCURRENCY`, BASS `SampleOverrideLongestPlaying`): every sample here is loaded with
/// `osu_audio::SAMPLE_CONCURRENCY`.
pub struct SoundPlayer {
    plan: Arc<SoundPlan>,
    ids: Vec<Option<SampleId>>,
    loops: Vec<(LoopKey, LoopHandle)>,
    pending: Vec<PendingLoop>,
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
            match audio.load_sample_with_concurrency(Arc::clone(&f.bytes), osu_audio::SAMPLE_CONCURRENCY) {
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
        Ok((Self { plan, ids, loops: Vec::with_capacity(MAX_LOOPS * 2), pending: Vec::with_capacity(MAX_LOOPS), stats: PlayStats::default() }, report))
    }

    /// Like [`load`](Self::load) for an engine that lives for the whole run: the files of the user's skin stay loaded
    /// between plays (`cache` knows them; only files it lacks are loaded), the map's own files are loaded after
    /// them and unloaded again by [`SampleCache::end_play`]. `skin` names the skin the plan was made with. `decoded` is what
    /// [`decode_ahead`](Self::decode_ahead) made of the plan (empty: every file is decoded here).
    pub fn load_cached(audio: &AudioEngine, plan: Arc<SoundPlan>, cache: &mut SampleCache, skin: Option<&str>, mut decoded: Decoded) -> Result<(Self, LoadReport, usize), String> {
        let started = Instant::now();
        cache.use_skin(audio, skin);
        // The previous play's own files go; the skin's stay.
        cache.end_play(audio);
        let mut ids: Vec<Option<SampleId>> = vec![None; plan.files.len()];
        let mut report = LoadReport { files: plan.files.len(), bytes: 0, ms: 0.0, undecodable: Vec::new(), left_out: 0 };
        let mut reused = 0;
        for i in load_order(&plan) {
            let f = &plan.files[i];
            let of_map = f.layer == Layer::Beatmap;
            report.bytes += f.bytes.len();
            if !of_map && let Some(id) = cache.find(f.layer, &f.name, &f.bytes) {
                ids[i] = Some(id);
                reused += 1;
                continue;
            }
            // (asked before the file is decoded: `decode_ahead` leaves out what does not fit)
            if audio.sample_count() >= MAX_SAMPLES {
                report.left_out += 1;
                continue;
            }
            let ahead = decoded.get_mut(i).and_then(Option::take);
            match ahead.map_or_else(|| audio.load_sample(Arc::clone(&f.bytes)), |d| audio.load_decoded_sample(d?)) {
                Ok(id) => {
                    ids[i] = Some(id);
                    if !of_map {
                        cache.keep(f.layer, &f.name, &f.bytes, id);
                    }
                }
                Err(e) => report.undecodable.push(format!("{} ({}): {e}", f.name, f.layer.name())),
            }
        }
        report.ms = started.elapsed().as_secs_f64() * 1000.0;
        Ok((Self { plan, ids, loops: Vec::with_capacity(MAX_LOOPS * 2), pending: Vec::with_capacity(MAX_LOOPS), stats: PlayStats::default() }, report, reused))
    }

    /// Decodes on a thread the files of `plan` that `cache` lacks and the engine has room for, for [`load_cached`](Self::load_cached).
    /// The engine is not touched.
    pub fn decode_ahead(audio: &AudioEngine, plan: Arc<SoundPlan>, cache: &SampleCache, skin: Option<&str>) -> std::io::Result<SoundsAhead> {
        let kept = cache.is_for(audio, skin);
        let wanted: Vec<bool> = plan.files.iter().map(|f| f.layer == Layer::Beatmap || !kept || cache.find(f.layer, &f.name, &f.bytes).is_none()).collect();
        let room = MAX_SAMPLES.saturating_sub(if kept { cache.kept() } else { 0 });
        let (decode, cancel) = (audio.sample_decoder(), Arc::new(AtomicBool::new(false)));
        let stop = Arc::clone(&cancel);
        let thread = std::thread::Builder::new().name("hit-sounds".into()).spawn(move || decode_files(&plan, &wanted, room, &stop, decode))?;
        Ok(SoundsAhead { cancel, thread: Some(thread) })
    }

    /// lazer: DrawableHitObject.UpdateState and SkinnableSound.Length. Measure each
    /// distinct nested sample once, from its decoded source (including cache hits).
    pub fn sample_lengths(&self, audio: &AudioEngine, map: &osu_core::PlayableBeatmap) -> osu_lazer::argon::SampleLengths {
        use osu_core::{HitObjectKind, NestedKind};
        let mut lengths = osu_lazer::argon::SampleLengths::new();
        let mut record = |samples: &[osu_core::HitSample], span: super::plan::Span| {
            for (sample, cue) in samples.iter().zip(span.range()) {
                if !lengths.contains_key(sample) {
                    let ms = self.sample(cue as u32).and_then(|id| audio.loaded_sample_duration_ms(id)).unwrap_or(0.0);
                    lengths.insert(sample.clone(), ms);
                }
            }
        };
        for (o, cues) in map.objects.iter().zip(&self.plan.objects) {
            match &o.kind {
                HitObjectKind::Slider(sl) => {
                    // Slider::nested_samples returns the same sample for every tick.
                    // Keep the first cue for it, even when that cue is silent.
                    let mut have_tick = false;
                    for (k, span) in cues.parts.iter().enumerate() {
                        match sl.nested[k].kind {
                            NestedKind::Tick if !have_tick && span.len > 0 => have_tick = true,
                            NestedKind::Repeat => {}
                            _ => continue,
                        }
                        record(sl.nested_samples(k), *span);
                    }
                }
                HitObjectKind::Spinner(sp) => {
                    record(std::slice::from_ref(&sp.bonus_sample), cues.bonus);
                    record(std::slice::from_ref(&sp.bonus_max_sample), cues.bonus_max);
                }
                HitObjectKind::Circle => {}
            }
        }
        lengths
    }

    fn sample(&self, cue: u32) -> Option<SampleId> {
        let file = self.plan.cues[cue as usize].file?;
        self.ids[file as usize]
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
                            // lazer: ComboEffects.cs plays a regular effect outside DrawableRuleset.Audio.
                            let played = if matches!(c.kind, CueKind::ComboBreak) {
                                audio.play_sample_with(id, c.volume, c.balance)
                            } else {
                                audio.play_sample_timed(id, c.volume, c.balance, stamps)
                            };
                            if played {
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
                        match audio.start_hit_loop(id, volume, balance, ratio) {
                            Some(h) => {
                                self.stats.loops_started += 1;
                                self.loops.push((key, h));
                            }
                            None => {
                                self.stats.loops_refused += 1;
                                if self.pending.len() < MAX_LOOPS {
                                    self.pending.push(PendingLoop { key, id, volume, balance, ratio });
                                }
                            }
                        }
                    }
                }
                SoundEvent::LoopSet { key, volume, balance, ratio } => {
                    if let Some((_, h)) = self.loops.iter().find(|(k, _)| *k == key) {
                        audio.set_loop_volume(*h, volume);
                        audio.set_loop_balance(*h, balance);
                        audio.set_loop_ratio(*h, ratio);
                    } else if let Some(p) = self.pending.iter_mut().find(|p| p.key == key) {
                        (p.volume, p.balance, p.ratio) = (volume, balance, ratio);
                    }
                }
                SoundEvent::LoopStop { key } => {
                    if let Some(at) = self.loops.iter().position(|(k, _)| *k == key) {
                        let (_, h) = self.loops.swap_remove(at);
                        audio.stop_loop(h);
                    } else {
                        self.pending.retain(|p| p.key != key);
                    }
                }
            }
        }

        // The director sends no new event for a loop whose parameters stay constant.
        // Retry even on an empty frame, but only after applying stops and parameter changes.
        self.pending.retain(|p| {
            let Some(h) = audio.start_hit_loop(p.id, p.volume, p.balance, p.ratio) else { return true };
            self.stats.loops_started += 1;
            self.loops.push((p.key, h));
            false
        });
    }

    /// Stops every loop (the window closes, or play ends).
    pub fn stop_all(&mut self, audio: &AudioEngine) {
        self.pending.clear();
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
        let mut data = Vec::with_capacity(64 * 8);
        for i in 0..64usize {
            let v = (i as f32 * 0.05).sin() * 0.2;
            data.extend_from_slice(&v.to_le_bytes());
            data.extend_from_slice(&v.to_le_bytes());
        }
        crate::wav_bytes(2, 44_100, 32, &data)
    }

    /// More sound files than the engine can hold: the play goes on without the extra ones.
    #[test]
    fn a_full_sample_bank_leaves_the_extra_files_silent() {
        let (audio, _device) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
        let files: Vec<PlanFile> = (0..300).map(|i| PlanFile { layer: Layer::Beatmap, name: format!("s{i}.wav"), bytes: Arc::new(wav()) }).collect();
        let plan = Arc::new(SoundPlan {
            cues: Vec::new(),
            files,
            objects: Vec::new(),
            combo_break: None,
            positional: 0.0,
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

    fn plan_of(files: Vec<PlanFile>) -> Arc<SoundPlan> {
        Arc::new(SoundPlan { cues: Vec::new(), files, objects: Vec::new(), combo_break: None, positional: 0.0, always_play_first_combo_break: false, spinner_frequency_modulate: false, stats: PlanStats::default() })
    }

    /// Only what fits beside the kept skin files is decoded ahead, in loading order, and the play loads the same as without it.
    #[test]
    fn decoding_ahead_stops_at_the_room_the_engine_has() {
        let file = |layer, i: usize, bytes| PlanFile { layer, name: format!("s{i}.wav"), bytes: Arc::new(bytes) };
        // the map's files come first in the plan and load last; two of them do not decode and take no place
        let map = (0..300).map(|i| file(Layer::Beatmap, i, if i == 3 || i == 7 { b"not a sound".to_vec() } else { wav() }));
        let plan = plan_of(map.chain((0..20).map(|i| file(Layer::Skin, i, wav()))).collect());
        let run = |ahead: bool| {
            let (audio, _device) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
            let mut cache = SampleCache::default();
            let mut out = Vec::new();
            for kept in [0, 20] {
                assert_eq!(cache.kept(), kept);
                let decoded = if ahead { SoundPlayer::decode_ahead(&audio, Arc::clone(&plan), &cache, Some("s")).unwrap().join() } else { Vec::new() };
                if ahead {
                    let is_ok = |d: &Option<Result<_, _>>| matches!(d, Some(Ok(_)));
                    assert_eq!(decoded.iter().filter(|d| is_ok(d)).count(), MAX_SAMPLES - kept);
                    assert_eq!(decoded[300..].iter().filter(|d| is_ok(d)).count(), 20 - kept, "the skin's come first");
                    assert!(decoded[237].is_some() && decoded[238..300].iter().all(Option::is_none), "236 of the map's fit, and two do not decode");
                }
                let (player, rep, reused) = SoundPlayer::load_cached(&audio, Arc::clone(&plan), &mut cache, Some("s"), decoded).unwrap();
                assert_eq!((audio.sample_count(), rep.left_out, rep.undecodable.len(), reused), (MAX_SAMPLES, 62, 2, kept));
                out.push((player.ids.iter().map(Option::is_some).collect::<Vec<_>>(), rep.undecodable));
            }
            out
        };
        assert_eq!(run(true), run(false));
    }

    /// Leaving the loader drops the play and its [`SoundsAhead`]: the thread ends after the file it is at.
    #[test]
    fn dropping_the_sounds_ahead_stops_the_decoding() {
        let plan = plan_of((0..100).map(|i| PlanFile { layer: Layer::Beatmap, name: format!("s{i}.wav"), bytes: Arc::new(Vec::new()) }).collect());
        let cancel = Arc::new(AtomicBool::new(false));
        let (stop, files) = (Arc::clone(&cancel), Arc::clone(&plan));
        let (at_file, reached) = std::sync::mpsc::channel();
        let (go_on, wait) = std::sync::mpsc::channel::<()>();
        let thread = std::thread::spawn(move || {
            decode_files(&files, &[true; 100], MAX_SAMPLES, &stop, |_| {
                at_file.send(()).unwrap();
                wait.recv().unwrap();
                Ok::<_, ()>(())
            }).iter().flatten().count()
        });
        for _ in 0..2 {
            reached.recv().unwrap();
            go_on.send(()).unwrap();
        }
        reached.recv().unwrap();
        drop(SoundsAhead { cancel, thread: None });
        go_on.send(()).unwrap();
        drop(go_on); // (a fourth file would fail, not wait)
        assert_eq!(thread.join().unwrap(), 3, "the third file was being decoded when the loader was left");
    }

    /// A skin file replaced by one of the same length but different bytes must reload (not reuse the old sound),
    /// while unchanged bytes keep reusing the loaded sample.
    #[test]
    fn a_changed_same_length_skin_file_reloads_and_an_unchanged_one_is_kept() {
        let (audio, _device) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
        let plan_with = |bytes: Vec<u8>| {
            Arc::new(SoundPlan {
                cues: Vec::new(),
                files: vec![PlanFile { layer: Layer::Skin, name: "hitnormal.wav".to_string(), bytes: Arc::new(bytes) }],
                objects: Vec::new(),
                combo_break: None,
                positional: 0.0,
                always_play_first_combo_break: false,
                spinner_frequency_modulate: false,
                stats: PlanStats::default(),
            })
        };
        let mut cache = SampleCache::default();
        let (first, _, reused) = SoundPlayer::load_cached(&audio, plan_with(wav()), &mut cache, Some("test"), Vec::new()).expect("loads");
        assert_eq!(reused, 0);
        let (again, _, reused) = SoundPlayer::load_cached(&audio, plan_with(wav()), &mut cache, Some("test"), Vec::new()).expect("loads");
        assert_eq!(reused, 1, "unchanged bytes reuse the loaded sample");
        assert_eq!(again.ids, first.ids);
        let mut changed = wav();
        let last = changed.len() - 1;
        changed[last] ^= 0xff;
        let (reloaded, _, reused) = SoundPlayer::load_cached(&audio, plan_with(changed), &mut cache, Some("test"), Vec::new()).expect("loads");
        assert_eq!(reused, 0, "same length, different bytes: not the cached sound");
        assert_ne!(reloaded.ids, first.ids, "the changed file loads as a new sample");
        assert_eq!(cache.kept(), 2, "the old entry stays loaded (the skin block is a prefix); the new one is kept after it");
    }
}
