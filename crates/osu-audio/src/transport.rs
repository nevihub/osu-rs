//! Transport and speed control: play, pause, seek, rate (including the fail effect), speed mode, exclusive
//! mode, sample count/clearing, dropped commands and the lock-free clock handle. Split out of `lib.rs`.
use super::*;
use crate::resample::{MapMs, PlaybackRate};

impl AudioEngine {
    /// Starts or resumes playback from the current clock position.
    ///
    /// Returns [`AudioError::CommandQueueFull`] without modifying playback state if
    /// the audio command queue is full.
    pub fn try_play(&self) -> Result<(), AudioError> {
        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        if ctrl.playing {
            return Ok(());
        }
        if !ctrl.has_room(0) {
            self.shared
                .stats
                .dropped_commands
                .fetch_add(1, Ordering::Relaxed);
            return Err(AudioError::CommandQueueFull);
        }

        let (pos_ms, now_ns) = self.shared.clock.now_ms_and_time_ns();
        let epoch = next_epoch(ctrl.epoch);
        let seek_epoch = ctrl.seek_epoch;
        let rate = PlaybackRate::new(ctrl.rate);
        let pos = MapMs::new(pos_ms);

        ctrl.push_cmd(Cmd::Play {
            epoch,
            at_time_ns: now_ns,
            map_ms: pos.get(),
        })?;

        ctrl.epoch = epoch;
        ctrl.playing = true;
        ctrl.control_noncontinuous = true;
        self.playing_flag.store(true, Ordering::Release);
        self.shared.clock.ctrl_slot.write(ClockSnapshot {
            epoch,
            seek_epoch,
            anchor_map_ms: pos.get(),
            anchor_time_ns: now_ns,
            effective_rate: rate.get(),
            next_rate: None,
            playing: true,
        });
        Ok(())
    }

    /// Starts or resumes playback from the current clock position.
    ///
    /// If the command queue is full, state is left unchanged and
    /// [`dropped_commands`](Self::dropped_commands) is incremented.
    pub fn play(&self) {
        let _ = self.try_play();
    }

    /// Pauses playback and holds the clock at the current position.
    ///
    /// Returns [`AudioError::CommandQueueFull`] without modifying playback state if
    /// the audio command queue is full.
    pub fn try_pause(&self) -> Result<(), AudioError> {
        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        if !ctrl.playing {
            return Ok(());
        }
        if !ctrl.has_room(0) {
            self.shared
                .stats
                .dropped_commands
                .fetch_add(1, Ordering::Relaxed);
            return Err(AudioError::CommandQueueFull);
        }

        let (pos_ms, now_ns) = self.shared.clock.now_ms_and_time_ns();
        let epoch = next_epoch(ctrl.epoch);
        let seek_epoch = ctrl.seek_epoch;
        let pos = MapMs::new(pos_ms);

        ctrl.push_cmd(Cmd::Pause {
            epoch,
            map_ms: pos.get(),
        })?;

        ctrl.epoch = epoch;
        ctrl.playing = false;
        ctrl.control_noncontinuous = false;
        self.playing_flag.store(false, Ordering::Release);
        self.shared.clock.ctrl_slot.write(ClockSnapshot::paused_at(
            pos.get(),
            now_ns,
            epoch,
            seek_epoch,
        ));
        Ok(())
    }

    /// Pauses playback and holds the clock at the current position.
    ///
    /// If the command queue is full, state is left unchanged and
    /// [`dropped_commands`](Self::dropped_commands) is incremented.
    pub fn pause(&self) {
        let _ = self.try_pause();
    }

    /// Returns `true` if music playback is currently running.
    pub fn is_playing(&self) -> bool {
        self.playing_flag.load(Ordering::Acquire)
    }

    /// Seeks to `map_ms` milliseconds. Negative values produce a silent lead-in
    /// until `0.0` ms.
    ///
    /// Returns [`AudioError::CommandQueueFull`] without modifying playback state if
    /// the audio command queue is full.
    pub fn try_seek(&self, map_ms: f64) -> Result<(), AudioError> {
        self.try_seek_with_playback(map_ms, None)
    }

    /// Commit a jump and its play/pause state in one queue slot. None preserves the current state.
    pub fn try_seek_with_playback(&self, map_ms: f64, playback: Option<bool>) -> Result<(), AudioError> {
        assert!(map_ms.is_finite(), "seek position must be finite");
        let map = MapMs::new(map_ms);
        // A windowed music buffer decodes the target first (and waits a moment for it), so the seek plays real audio.
        let music = self.lock().music.clone();
        if let Some(m) = music {
            m.prepare_seek(map.minus_ms(self.cfg.music_offset_ms).get());
        }
        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        if !ctrl.has_room(0) {
            self.shared
                .stats
                .dropped_commands
                .fetch_add(1, Ordering::Relaxed);
            return Err(AudioError::CommandQueueFull);
        }

        let now_ns = self.shared.clock.time.now_ns();
        let epoch = next_epoch(ctrl.epoch);
        let seek_epoch = ctrl.seek_epoch.wrapping_add(1);
        let playing = playback.unwrap_or(ctrl.playing);
        let rate = PlaybackRate::new(ctrl.rate);

        ctrl.push_cmd(Cmd::Seek {
            playing,
            epoch,
            seek_epoch,
            at_time_ns: now_ns,
            map_ms: map.get(),
        })?;

        ctrl.epoch = epoch;
        ctrl.playing = playing;
        ctrl.control_noncontinuous = playing;
        self.playing_flag.store(playing, Ordering::Release);
        ctrl.seek_epoch = seek_epoch;
        self.shared.clock.reset_floor_for_seek(seek_epoch);
        self.shared.clock.ctrl_slot.write(ClockSnapshot {
            epoch,
            seek_epoch,
            anchor_map_ms: map.get(),
            anchor_time_ns: now_ns,
            effective_rate: if playing { rate.get() } else { 0.0 },
            next_rate: None,
            playing,
        });
        Ok(())
    }

    /// Seeks to `map_ms` milliseconds. Negative values produce a silent lead-in
    /// until `0.0` ms.
    ///
    /// If the command queue is full, state is left unchanged and
    /// [`dropped_commands`](Self::dropped_commands) is incremented.
    pub fn seek(&self, map_ms: f64) {
        let _ = self.try_seek(map_ms);
    }

    /// Sets playback speed (`MIN_RATE..=MAX_RATE`, clamped to range).
    ///
    /// Returns [`AudioError::CommandQueueFull`] without modifying playback state if
    /// the audio command queue is full.
    pub fn try_set_rate(&self, rate: f64) -> Result<(), AudioError> {
        assert!(rate.is_finite(), "playback rate must be finite");
        let rate = PlaybackRate::clamped(rate);

        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        if !ctrl.has_room(0) {
            self.shared
                .stats
                .dropped_commands
                .fetch_add(1, Ordering::Relaxed);
            return Err(AudioError::CommandQueueFull);
        }

        // A pending non-continuous transport (seek/play/restore) has a control
        // line that the mixer applies from its issue time; clear a stale flag
        // once the callback has applied the epoch it belonged to.
        if self.shared.clock.audio_slot.read().epoch == ctrl.epoch {
            ctrl.control_noncontinuous = false;
        }
        let noncontinuous = ctrl.control_noncontinuous;
        let (pos_ms, now_ns) = self.shared.clock.now_ms_and_time_ns();
        let epoch = next_epoch(ctrl.epoch);
        let audible = self.shared.clock.active_snapshot();
        let pos = MapMs::new(pos_ms);

        ctrl.push_cmd(Cmd::SetRate {
            epoch,
            at_time_ns: now_ns,
            map_ms: pos.get(),
            rate: rate.get(),
        })?;

        ctrl.epoch = epoch;
        ctrl.rate = rate.get();
        if noncontinuous {
            // The mixer's non-continuous branch extrapolates the new rate from
            // this command's issue time, so the control line switches slope here.
            self.shared.clock.ctrl_slot.write(ClockSnapshot {
                epoch,
                seek_epoch: ctrl.seek_epoch,
                anchor_map_ms: pos.get(),
                anchor_time_ns: now_ns,
                effective_rate: rate.get(),
                next_rate: None,
                playing: true,
            });
        } else {
            // A previous speed request can still be buffered. Keep the audible
            // clock until the mixer publishes the timing of this change.
            self.shared.clock.ctrl_slot.write(ClockSnapshot { epoch, ..audible });
        }
        Ok(())
    }

    /// Starts lazer's fail animation on the music: the track's frequency runs down to zero over 2.5 s, a low-pass filter
    /// closes while a high-pass filter sits at 300 Hz, and the music is half as loud (see [`fail`]). The clock follows the
    /// slowing music and stops where it stops. Hit sounds are not touched. Does nothing unless music is playing; pausing,
    /// seeking, a new rate or a new track ends the animation.
    ///
    /// If the command queue is full, [`dropped_commands`](Self::dropped_commands) is incremented.
    pub fn start_fail_effect(&self) {
        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        if ctrl.push_cmd(Cmd::FailStart).is_err() {
            self.shared.stats.dropped_commands.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Sets playback speed (`MIN_RATE..=MAX_RATE`, clamped to range).
    ///
    /// If the command queue is full, state is left unchanged and
    /// [`dropped_commands`](Self::dropped_commands) is incremented.
    pub fn set_rate(&self, rate: f64) {
        let _ = self.try_set_rate(rate);
    }

    /// Switches between keeping the pitch and changing it with the speed, without opening the device again. The
    /// music carries on from the clock position (the stream restarts there, so there can be a click at the
    /// switch); the clock does not jump. The new processor is built here, on the calling thread; the sound thread
    /// only swaps it in and hands the old one back, so it never allocates or frees.
    ///
    /// Returns [`AudioError::CommandQueueFull`] without changing anything if the command or garbage ring is full.
    pub fn set_speed_mode(&self, mode: SpeedMode) -> Result<(), AudioError> {
        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        if ctrl.speed_mode == mode {
            return Ok(());
        }
        if !ctrl.has_room(1) {
            self.shared.stats.dropped_commands.fetch_add(1, Ordering::Relaxed);
            return Err(AudioError::CommandQueueFull);
        }
        if self.shared.clock.audio_slot.read().epoch == ctrl.epoch {
            ctrl.control_noncontinuous = false;
        }
        let processor = make_speed_processor(mode, ctrl.info.sample_rate.max(1));
        let (pos_ms, now_ns) = self.shared.clock.now_ms_and_time_ns();
        let pos = MapMs::new(pos_ms);
        let epoch = next_epoch(ctrl.epoch);
        let audible = self.shared.clock.active_snapshot();
        ctrl.push_cmd(Cmd::SetSpeedProcessor { epoch, at_time_ns: now_ns, map_ms: pos.get(), processor })?;
        ctrl.in_flight_garbage += 1;
        ctrl.epoch = epoch;
        ctrl.speed_mode = mode;
        self.shared.clock.ctrl_slot.write(ClockSnapshot { epoch, ..audible });
        Ok(())
    }

    /// The speed mode in use.
    pub fn speed_mode(&self) -> SpeedMode {
        self.lock().speed_mode
    }

    /// Switches the output between exclusive and shared mode by reopening the device (see [`reopen`](Self::reopen):
    /// music, position, clock and samples carry over). Returns `Ok(true)` when the device was reopened and
    /// `Ok(false)` when it already was in that mode. When exclusive mode cannot be opened, the engine goes back to
    /// shared mode (so sound keeps working) and the error is returned. A fake engine only records the mode.
    pub fn set_exclusive(&self, on: bool) -> Result<bool, AudioError> {
        {
            let mut ctrl = self.lock();
            if ctrl.exclusive == on {
                return Ok(false);
            }
            ctrl.exclusive = on;
            if self.fake_time.is_some() || self.silent_stop.is_some() {
                return Ok(false);
            }
        }
        #[cfg(not(windows))]
        if let Some(e) = backend::no_exclusive_here(on) {
            self.lock().exclusive = false;
            return Err(e);
        }
        match self.reopen() {
            Ok(()) => Ok(true),
            Err(e) => {
                if on {
                    self.lock().exclusive = false;
                    // Back to shared so sound keeps working; its own failure leaves the error slot set for `recover`.
                    let _ = self.reopen();
                }
                Err(e)
            }
        }
    }

    /// Whether the device is (asked to be) in exclusive mode.
    pub fn exclusive(&self) -> bool {
        self.lock().exclusive
    }

    /// Switches the output device live by reopening it (see [`reopen`](Self::reopen): music, position,
    /// clock and samples carry over), as lazers `AudioDevice` bindable does (`AudioManager.initCurrentDevice`
    /// on every change). `id` is the device endpoint id, or `None` for the system Default.
    /// Returns `Ok(true)` when the device was reopened and `Ok(false)` when the same device was already
    /// requested. A requested device that cannot be opened falls back to Default for that open (the request
    /// stands, as in lazer). A fake or silent engine only records the request.
    // lazer: osu.Framework/Audio/AudioManager.cs AudioManager.initCurrentDevice
    pub fn set_output_device(&self, id: Option<String>) -> Result<bool, AudioError> {
        {
            let mut ctrl = self.lock();
            if ctrl.device_id == id {
                return Ok(false);
            }
            ctrl.device_id = id;
            if self.fake_time.is_some() || self.silent_stop.is_some() {
                return Ok(false);
            }
        }
        self.reopen()?;
        Ok(true)
    }

    /// The requested output device endpoint id (`None` = Default).
    pub fn output_device(&self) -> Option<String> {
        self.lock().device_id.clone()
    }

    /// Number of hit-sound samples loaded (the next [`load_sample`](Self::load_sample) gets this index).
    pub fn sample_count(&self) -> usize {
        self.sample_count.load(Ordering::Acquire) as usize
    }

    /// Unloads the samples loaded from number `from` on (in loading order; `sample_count()` before a map's samples
    /// were loaded is the `from` that removes exactly those), and keeps the ones before: load the skin's sounds
    /// first, then a map's, and clear the map's when it ends. UI samples are kept. Cleared IDs expire
    /// permanently and any voices or loops using them are cut. The sound thread returns their buffers
    /// to the control thread for disposal.
    ///
    /// Returns [`AudioError::CommandQueueFull`] without changing anything if the command or garbage ring is full.
    pub fn clear_samples_from(&self, from: usize) -> Result<(), AudioError> {
        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        let count = ctrl.sources.len();
        if from >= count {
            return Ok(());
        }
        if !ctrl.has_room(1) {
            self.shared.stats.dropped_commands.fetch_add(1, Ordering::Relaxed);
            return Err(AudioError::CommandQueueFull);
        }
        let bin = Vec::with_capacity(count - from);
        ctrl.push_cmd(Cmd::ClearSamplesFrom { from, bin })?;
        ctrl.in_flight_garbage += 1;
        for id in &self.shared.sample_ids[from..count] {
            id.store(mixer::NOT_WATCHED, Ordering::Release);
        }
        ctrl.sources.truncate(from);
        self.sample_count.store(from as u32, Ordering::Release);
        Ok(())
    }

    /// Number of control commands rejected because the command or garbage ring was full.
    pub fn dropped_commands(&self) -> u64 {
        self.shared.stats.dropped_commands.load(Ordering::Relaxed)
    }

    /// Returns a cheap, lock-free [`Clock`] handle (`Send + Sync + Clone`).
    pub fn clock(&self) -> Clock {
        Clock::new(Arc::clone(&self.shared.clock))
    }
}
