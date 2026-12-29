//! Hit sounds, loops and levels: loading samples (files, UI samples, concurrency), playing them (timed,
//! pitched), loops, music/sample levels, volumes and track filters. Split out of `lib.rs`.
use super::*;
use crate::voices::TriggerKind;

/// An immutable UI sample decoded away from the frame thread. Keep the original
/// PCM for a later audio device change and the ready-to-play device buffer.
pub struct PreparedUiSample {
    source: SampleSource,
    rate: u32,
    buffer: Arc<SampleBuffer>,
}

/// A short sound decoded and at the device's rate, not yet in the engine (see [`AudioEngine::sample_decoder`]).
pub struct DecodedSample {
    source: SampleSource,
    /// The device rate `source` was converted to, and the result.
    ready: (u32, Arc<SampleBuffer>),
}

fn decode_source(bytes: impl Into<Arc<Vec<u8>>>, gapless: bool, concurrency: usize) -> Result<SampleSource, AudioError> {
    let decoded = decode_sample_bytes(bytes, gapless)?;
    Ok(SampleSource { samples: crate::decode::freeze_samples(decoded.samples), rate: decoded.sample_rate, concurrency: concurrency.clamp(1, MAX_VOICES) })
}

impl AudioEngine {
    /// Decodes a short sound (hit sound, skin sound) into memory and converts it to
    /// the device rate (pitch and length are kept). WAV (8/16/24/32-bit PCM and float,
    /// mono or stereo), GSM 6.10 and Microsoft ADPCM WAV (bit-exact with BASS), MP3 and OGG Vorbis load. An empty file and a WAV that has a
    /// header and no audio load as a silent sample: playing it does nothing. Any other
    /// file that does not decode is an error.
    ///
    /// The sample sounds up to [`SAMPLE_CONCURRENCY`] times at once, as lazer sets it for every sample store it has.
    pub fn load_sample(&self, bytes: impl Into<Arc<Vec<u8>>>) -> Result<SampleId, AudioError> {
        self.load_sample_with_concurrency(bytes, SAMPLE_CONCURRENCY)
    }

    /// Like [`load_sample`](Self::load_sample) with the number of copies of the sample that sound at once
    /// (`Sample.PlaybackConcurrency`; [`DEFAULT_CONCURRENCY`] is the framework's own default, [`SAMPLE_CONCURRENCY`] lazer's). A play
    /// beyond it silences the copy that has played longest (BASS's `SampleOverrideLongestPlaying`). Clamped to `1..=MAX_VOICES`.
    pub fn load_sample_with_concurrency(&self, bytes: impl Into<Arc<Vec<u8>>>, concurrency: usize) -> Result<SampleId, AudioError> {
        self.load_source(decode_source(bytes, self.cfg.gapless, concurrency)?, None)
    }

    /// The decoding half of [`load_sample`](Self::load_sample), for another thread; [`load_decoded_sample`](Self::load_decoded_sample)
    /// is the rest.
    pub fn sample_decoder<B: Into<Arc<Vec<u8>>>>(&self) -> impl Fn(B) -> Result<DecodedSample, AudioError> + Send + use<B> {
        let (gapless, device_rate) = (self.cfg.gapless, self.lock().info.sample_rate);
        move |bytes| {
            let source = decode_source(bytes, gapless, SAMPLE_CONCURRENCY)?;
            Ok(DecodedSample { ready: (device_rate, source.for_device(device_rate)), source })
        }
    }

    pub fn load_decoded_sample(&self, sample: DecodedSample) -> Result<SampleId, AudioError> {
        self.load_source(sample.source, Some(sample.ready))
    }

    fn load_source(&self, source: SampleSource, ready: Option<(u32, Arc<SampleBuffer>)>) -> Result<SampleId, AudioError> {
        let mut ctrl = self.lock();
        let slot = ctrl.sources.len();
        if slot == MAX_SAMPLES {
            return Err(AudioError::SampleBankFull);
        }
        let id = self.register_sample(&mut ctrl, slot, &source, ready)?;
        ctrl.sources.push((id, source));
        self.sample_count.store(ctrl.sources.len() as u32, Ordering::Release);
        Ok(id)
    }

    /// Loads an immutable UI resource once per path and keeps it across gameplay sample clears
    /// and audio device changes.
    pub fn load_ui_sample(&self, path: &Path) -> Result<SampleId, AudioError> {
        if let Some((id, _)) = self.lock().ui_sources.get(path) {
            return Ok(*id);
        }
        let bytes = std::fs::read(path)?;
        self.load_ui_sample_bytes(path, bytes)
    }

    /// Loads an immutable UI sample from encoded bytes, cached by `key`.
    pub fn load_ui_sample_bytes(&self, key: &Path, bytes: Vec<u8>) -> Result<SampleId, AudioError> {
        if let Some((id, _)) = self.lock().ui_sources.get(key) {
            return Ok(*id);
        }
        self.register_ui_sample(key, self.ui_sample_decoder()(bytes)?)
    }

    /// Capture just the audio settings. The returned decoder can run on a worker
    /// without moving the engine or holding the device lock during resampling.
    pub fn ui_sample_decoder(&self) -> impl Fn(Vec<u8>) -> Result<PreparedUiSample, AudioError> + use<> {
        let (gapless, rate) = (self.cfg.gapless, self.lock().info.sample_rate);
        move |bytes| {
            let source = decode_source(bytes, gapless, SAMPLE_CONCURRENCY)?;
            let buffer = source.for_device(rate);
            Ok(PreparedUiSample { source, rate, buffer })
        }
    }

    /// Publish the result once. A device change during decode requires a new buffer.
    pub fn register_ui_sample(&self, key: &Path, prepared: PreparedUiSample) -> Result<SampleId, AudioError> {
        let PreparedUiSample { source, rate, buffer } = prepared;
        let mut ctrl = self.lock();
        if let Some((id, _)) = ctrl.ui_sources.get(key) {
            return Ok(*id);
        }
        let slot = MAX_SAMPLES + ctrl.ui_sources.len();
        let id = self.register_sample(&mut ctrl, slot, &source, Some((rate, buffer)))?;
        ctrl.ui_sources.insert(key.to_owned(), (id, source));
        Ok(id)
    }

    fn register_sample(&self, ctrl: &mut ControlState, slot: usize, source: &SampleSource, ready: Option<(u32, Arc<SampleBuffer>)>) -> Result<SampleId, AudioError> {
        ctrl.drain_garbage();
        if slot >= SAMPLE_SLOTS {
            return Err(AudioError::SampleBankFull);
        }
        if !ctrl.has_room(0) {
            self.shared.stats.dropped_commands.fetch_add(1, Ordering::Relaxed);
            return Err(AudioError::CommandQueueFull);
        }
        let raw = ctrl.sample_generation.checked_mul(SAMPLE_SLOTS as u32)
            .and_then(|base| base.checked_add(slot as u32))
            .filter(|&raw| raw != mixer::NOT_WATCHED)
            .ok_or(AudioError::SampleIdsExhausted)?;
        let id = SampleId(raw);
        // (the device may have changed since the sample was made ready for it)
        let sample = ready.filter(|(rate, _)| *rate == ctrl.info.sample_rate).map_or_else(|| source.for_device(ctrl.info.sample_rate), |(_, s)| s);
        ctrl.push_cmd(Cmd::RegisterSample { id, sample })?;
        ctrl.sample_generation += 1;
        self.shared.sample_ids[slot].store(raw, Ordering::Release);
        Ok(id)
    }

    /// The length in ms of a short sound as [`load_sample`](Self::load_sample) decodes it (lazer: `DrawableSample.Length`,
    /// `Bass.ChannelBytes2Seconds(SampleId, Bass.ChannelGetLength(SampleId))`). No engine is needed.
    pub fn sample_duration_ms(bytes: Vec<u8>) -> Result<f64, AudioError> {
        let d = decode_sample_bytes(bytes, AudioConfig::default().gapless)?;
        Ok(d.samples.len() as f64 / 2.0 * 1000.0 / f64::from(d.sample_rate.max(1)))
    }

    /// The original file's duration for hit object lifetimes. Control thread only.
    pub fn loaded_sample_duration_ms(&self, id: SampleId) -> Option<f64> {
        let ctrl = self.lock();
        let (current, s) = ctrl.sources.get(id.slot())?;
        (*current == id).then(|| s.samples.len() as f64 * 500.0 / f64::from(s.rate.max(1)))
    }

    /// Triggers a previously loaded hit-sound sample at `volume` (`0.0..=1.0+`), centred.
    /// Same as [`play_sample_with`](Self::play_sample_with) with balance 0.
    pub fn play_sample(&self, id: SampleId, volume: f32) {
        self.play_sample_with(id, volume, 0.0);
    }

    /// Plays a sample once with its own `volume` (`0.0..=1.0`, higher is allowed and
    /// can clip) and left-right `balance` (`-1.0` left, `0.0` centre, `1.0` right; the
    /// far channel is turned down linearly, the near one stays at full level).
    ///
    /// Never allocates, locks or waits; callable from any thread. Returns `false` if
    /// the trigger was dropped because the queue (512 triggers per callback) was full.
    ///
    /// Voices: at most [`MAX_VOICES`] sound at once. When all are busy, the new sound
    /// replaces the oldest voice of the *same* sample; if that sample has no voice
    /// running, the oldest voice of any sample is replaced.
    ///
    /// Latency: the sound starts with the first frame of the next callback (triggers
    /// are taken at the top of a callback), so it waits for at most one device period
    /// (plus the time the current callback needs to finish) before it is mixed, and
    /// then the device's output delay before it is heard.
    pub fn play_sample_with(&self, id: SampleId, volume: f32, balance: f32) -> bool {
        self.play_sample_full(id, volume, balance, 1.0, HitStamps::default(), false)
    }

    /// Like [`play_sample_with`](Self::play_sample_with), for a gameplay hit sound: the one path the game's
    /// sound player uses for every hit sound a play makes (a key press's, and autoplay's with zero stamps), so
    /// these plays are the ones the latency breakdown counts (attempted, recorded, dropped). `stamps` are the
    /// QPC readings of the press (see [`HitStamps`]), so the breakdown can cover it. Costs one QPC read more;
    /// allocates nothing.
    pub fn play_sample_timed(&self, id: SampleId, volume: f32, balance: f32, stamps: HitStamps) -> bool {
        self.play_sample_full(id, volume, balance, 1.0, stamps, true)
    }

    /// Plays a sample once at a playback frequency `ratio` (1.0 is the file's own pitch; clamped to [`LOOP_MIN_RATIO`]..=
    /// [`LOOP_MAX_RATIO`], anything not finite plays at 1.0). The voice is resampled, so pitch and speed change together and a
    /// ratio of 2.0 sounds an octave up and ends in half the time: what lazer's `SampleChannel.Frequency` does to a UI sound
    /// (the hover and select pitch variations of song select, the menu buttons). Otherwise the same as
    /// [`play_sample_with`](Self::play_sample_with): never allocates, locks or waits, callable from any thread.
    pub fn play_sample_pitched(&self, id: SampleId, volume: f32, balance: f32, ratio: f32) -> bool {
        self.play_sample_full(id, volume, balance, ratio, HitStamps::default(), false)
    }

    /// `gameplay` marks a gameplay hit sound (see [`play_sample_timed`](Self::play_sample_timed)): only those
    /// count as attempted/recorded/dropped in the latency breakdown. Attempted counts loaded plays only (an
    /// unloaded id is a caller bug, visible as `false` to the caller); a full queue is the drop counted here,
    /// a voice the callback cannot start is counted there.
    fn play_sample_full(&self, id: SampleId, volume: f32, balance: f32, ratio: f32, stamps: HitStamps, gameplay: bool) -> bool {
        if !sample_is_loaded(&self.shared.sample_ids, id) {
            return false;
        }
        if gameplay {
            self.shared.stats.hits.note_attempt();
        }
        let queued = self.shared.triggers.push(Trigger {
            seek_epoch: self.shared.clock.ctrl_slot.read().seek_epoch,
            sample: id.0,
            volume: clean_volume(volume),
            balance: clean_balance(balance),
            ratio: clean_ratio(ratio),
            stamps,
            queued_qpc: qpc_now(),
            kind: if gameplay { TriggerKind::Hit } else { TriggerKind::Effect },
        });
        if !queued && gameplay {
            self.shared.stats.hits.note_queue_drop();
        }
        queued
    }

    /// Stop this sample's one-shots, including earlier plays queued in the same buffer.
    /// Returns false for a stale id or a full trigger queue.
    pub fn stop_sample(&self, id: SampleId) -> bool {
        sample_is_loaded(&self.shared.sample_ids, id)
            && self.shared.triggers.push(Trigger { sample: id.0, kind: TriggerKind::Stop, ..Trigger::default() })
    }

    /// The delay from key press to hit sound, split into input, game, mix and device parts, over every hit sound
    /// since the engine was made (it survives a re-open of the device), or since [`reset_hit_latency`](Self::reset_hit_latency).
    /// Method and limits: see the `latency` module.
    pub fn hit_latency(&self) -> HitLatency {
        self.shared.stats.hits.snapshot()
    }

    /// Starts an effect loop (pause music, menu fountain) at `volume`, `balance`
    /// and playback frequency `ratio` (1.0 is the file's own pitch; clamped to
    /// [`LOOP_MIN_RATIO`]..=[`LOOP_MAX_RATIO`]; the sound is resampled, so its pitch
    /// and speed change together). It begins at the sample's first frame with a 2 ms
    /// fade-in at the next callback and loops without a gap until stopped.
    ///
    /// Returns `None` if all [`MAX_LOOPS`] loops are busy or `id` is not a loaded
    /// sample. A silent sample returns a handle and plays nothing. Never allocates,
    /// locks or waits.
    pub fn start_loop(&self, id: SampleId, volume: f32, balance: f32, ratio: f32) -> Option<LoopHandle> {
        self.start_loop_on(id, volume, balance, ratio, false)
    }

    /// A slider or spinner loop uses the gameplay gain, even when effects are muted.
    pub fn start_hit_loop(&self, id: SampleId, volume: f32, balance: f32, ratio: f32) -> Option<LoopHandle> {
        self.start_loop_on(id, volume, balance, ratio, true)
    }

    fn start_loop_on(&self, id: SampleId, volume: f32, balance: f32, ratio: f32, gameplay: bool) -> Option<LoopHandle> {
        if !sample_is_loaded(&self.shared.sample_ids, id) {
            return None;
        }
        let (slot, generation) = self.shared.loops.start(id.0, volume, balance, ratio, gameplay)?;
        Some(LoopHandle { slot, generation })
    }

    /// Stops a loop with a short fade-out ([`LOOP_FADE_OUT_MS`]) so there is no
    /// click, then frees its slot. The handle is stale from now on.
    pub fn stop_loop(&self, handle: LoopHandle) {
        self.shared.loops.stop(handle.slot, handle.generation);
    }

    /// Sets a running loop's volume (`0.0..=1.0`). Changes ramp over one callback.
    pub fn set_loop_volume(&self, handle: LoopHandle, volume: f32) {
        if let Some(s) = self.shared.loops.live(handle.slot, handle.generation) {
            s.set_volume(volume);
        }
    }

    /// Sets a running loop's balance (`-1.0..=1.0`). Changes ramp over one callback.
    pub fn set_loop_balance(&self, handle: LoopHandle, balance: f32) {
        if let Some(s) = self.shared.loops.live(handle.slot, handle.generation) {
            s.set_balance(balance);
        }
    }

    /// Sets a running loop's playback frequency ratio (0.25 to 4.0; 2.0 plays an
    /// octave up and twice as fast). Changes ramp over one callback.
    pub fn set_loop_ratio(&self, handle: LoopHandle, ratio: f32) {
        if let Some(s) = self.shared.loops.live(handle.slot, handle.generation) {
            s.set_ratio(ratio);
        }
    }

    /// The music's output levels now: left and right peak over the newest 1/60 s and 256 frequency bins of a 512-point FFT of the
    /// newest 512 frames (osu-framework's `Track.CurrentAmplitudes`; see the `levels` module for what is copied from BASS and how
    /// sure that is). Call it once per frame from the game thread; it reads the callback's ring, runs the FFT on the calling
    /// thread (about 10 microseconds) and allocates, locks and waits for nothing. `out.active` is false (and everything zero) while
    /// the music is paused, stopped or not loaded, like `ChannelAmplitudes.Empty`.
    pub fn music_levels(&self, out: &mut MusicLevels) {
        self.shared.stats.levels.read(self.shared.clock.time.now_ns(), out);
    }

    /// Picks the sample whose playing voice [`sample_levels`](Self::sample_levels) reads (`None`: no sample). Only the newest voice of that
    /// sample is tapped. lazer: the `ChannelAmplitudes` of one `SampleChannel` that `LogoVisualisation.AddAmplitudeSource` takes
    /// (`IntroWelcome`'s piano). Cheap; callable from any thread.
    pub fn watch_sample(&self, id: Option<SampleId>) {
        self.shared.stats.watched_sample.store(id.map_or(mixer::NOT_WATCHED, |i| i.0), Ordering::Relaxed);
    }

    /// The levels of the watched sample's newest voice at the position the mixer has played it to: peaks over the newest 1/60 s and the
    /// 256 bins of a 512-point FFT of its newest 512 frames, the same transform and scale as [`music_levels`](Self::music_levels), taken
    /// before the voice's volume and balance. `out.active` is false (all zero) while no voice of the watched sample sounds, as for a
    /// stopped `SampleChannel` (`ChannelAmplitudes.Empty`). Allocates, locks and waits for nothing; call it once per frame.
    ///
    /// shortcut: the position is the end of the last mixed callback, not what the speakers play now (output delay not subtracted, as
    /// for the music's levels), so the bars lead the sound by the device's output delay (ms); upgrade: read the ring that far back.
    pub fn sample_levels(&self, out: &mut MusicLevels) {
        self.shared.stats.sample_levels.read(self.shared.clock.time.now_ns(), out);
    }

    /// Sets linear gain multipliers (`>= 0.0`) for master, music, and effects buses.
    pub fn set_volumes(&self, master: f32, music: f32, effects: f32) {
        self.set_mix_volumes(master, music, effects, effects);
    }

    /// lazer: DrawableRuleset.cs DrawableRuleset.load binds the gameplay mixer to HitsoundVolume.
    /// Timed hit samples and hit loops use that gain, other samples use the effect gain.
    pub fn set_mix_volumes(&self, master: f32, music: f32, effects: f32, hitsound: f32) {
        for (slot, v) in self.shared.volumes.iter().zip([master, music, effects, hitsound]) {
            slot.store(clean_volume(v).to_bits(), Ordering::Relaxed);
        }
    }

    /// lazer: the `AudioFilter`s of `AudioManager.TrackMixer` (`MusicController`'s duck, `PlayerLoader`; `FailAnimationContainer`'s are
    /// part of [`start_fail_effect`](Self::start_fail_effect)): the low-pass cutoff of `slot` in Hz as an integer (`slot < FILTER_SLOTS`).
    /// At or above [`MAX_LOWPASS_CUTOFF`] the filter is off and costs nothing. Only the music passes through the filters; hit sounds do not.
    pub fn set_track_low_pass(&self, slot: usize, cutoff: i32) {
        self.shared.track_fx.set_low(slot, cutoff);
    }

    /// Like [`set_track_low_pass`](Self::set_track_low_pass) for a high-pass filter; at or below [`MIN_HIGHPASS_CUTOFF`] it is off.
    pub fn set_track_high_pass(&self, slot: usize, cutoff: i32) {
        self.shared.track_fx.set_high(slot, cutoff);
    }

    /// Both cutoffs of slot 0 (a convenience over the two calls above).
    pub fn set_track_filters(&self, low_pass_cutoff: i32, high_pass_cutoff: i32) {
        self.set_track_low_pass(0, low_pass_cutoff);
        self.set_track_high_pass(0, high_pass_cutoff);
    }

    /// lazer: `VolumeOverlay.IsMuted`: a `Volume` adjustment of 0 on the whole audio manager (the music and every sample).
    pub fn set_muted(&self, muted: bool) {
        self.shared.track_fx.set_muted(muted);
    }

    /// lazer: the product of the `Volume` adjustments on the track (the duck volume, the player loader's fade), `1.0` for none.
    pub fn set_track_volume(&self, volume: f32) {
        self.shared.track_fx.set_volume(volume);
    }

    /// Returns the fatal runtime stream error if the output stream has stopped
    /// unexpectedly (e.g. device unplugged or default device changed), or `None`
    /// while the stream is healthy.
    ///
    /// Lock-free on the healthy fast path.
    pub fn stream_error(&self) -> Option<StreamError> {
        self.shared.error_slot.get()
    }
}
