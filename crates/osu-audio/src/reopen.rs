//! Re-opening the device after a loss (and the fake-device variant for tests), restoring the carried-over
//! state, and the first-music-callback stamps. Split out of `lib.rs`.
use super::*;

impl AudioEngine {
    /// Opens the current default output device again and carries on where the music
    /// was: music, position, speed, play/pause state, volumes and loaded samples are
    /// kept (samples are converted again if the new device's rate differs); running
    /// loops start again from their beginning; one-shot sounds in flight are lost.
    ///
    /// The clock keeps running while the device is gone (at the playback rate, from
    /// real time), so on re-open the music resumes where it would have been and the
    /// clock never jumps backwards. Clears [`stream_error`](Self::stream_error) on
    /// success; on failure the error stays set and the call can be repeated. Opens a
    /// device, so call it from the game thread, not from a sound callback. Fake
    /// engines use [`reopen_fake`](Self::reopen_fake) instead.
    pub fn reopen(&self) -> Result<(), AudioError> {
        if self.silent_stop.is_some() {
            return Ok(());
        }
        if self.fake_time.is_some() {
            return Err(AudioError::Device(
                "this is a fake engine: use reopen_fake".into(),
            ));
        }
        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        self.anchor_ctrl_for_reopen(&mut ctrl);

        // Stop the old stream first: only one mixer may read the trigger queue, and
        // exclusive mode needs the device back before a new stream can open it.
        drop(std::mem::replace(&mut ctrl.backend, OutputBackend::Fake));
        let previous_error = self.shared.error_slot.take();
        let cfg = AudioConfig { speed_mode: ctrl.speed_mode, exclusive: ctrl.exclusive, device_id: ctrl.device_id.clone(), ..self.cfg.clone() };
        // A chosen device that is gone (unplugged, or held by another program) falls back to Default, as the first open
        // does: the sound comes back on the device that works.
        let opened = match open_stream(&cfg, &self.shared) {
            Err(_) if cfg.device_id.is_some() => open_stream(&AudioConfig { device_id: None, ..cfg }, &self.shared),
            other => other,
        };
        match opened {
            Ok((backend, info, cmd_tx, garbage_rx)) => {
                self.install(&mut ctrl, backend, info, cmd_tx, garbage_rx)
            }
            Err(e) => {
                self.shared.error_slot.set(previous_error.unwrap_or_else(|| {
                    StreamError::Other(format!("re-open failed: {e}"))
                }));
                Err(e)
            }
        }
    }

    /// Call once per frame: does nothing (one atomic load) while the stream is
    /// healthy; after a stream error it calls [`reopen`](Self::reopen), at most once
    /// per second. Returns the result of an attempt that was made, or `None` when
    /// nothing was tried. [`reopen`](Self::reopen) is there for a "retry" button; this
    /// is for the main loop, so a pulled-out headset only costs the sound for a
    /// moment. Not for fake engines (returns `None`; use `reopen_fake`).
    pub fn recover(&self) -> Option<Result<(), AudioError>> {
        if self.fake_time.is_some() || self.silent_stop.is_some() || !self.shared.error_slot.has_error() {
            return None;
        }
        {
            let mut ctrl = self.lock();
            if ctrl
                .last_recover
                .is_some_and(|t| t.elapsed() < RECOVER_BACKOFF)
            {
                return None;
            }
            ctrl.last_recover = Some(Instant::now());
        }
        Some(self.reopen())
    }

    /// [`reopen`](Self::reopen) for a fake engine: builds a new [`FakeAudioDevice`]
    /// (with `device_cfg`, possibly another rate or channel count) on the same virtual
    /// clock and carries everything over as `reopen` does. The old fake device is
    /// dead from now on and should be dropped.
    pub fn reopen_fake(&self, device_cfg: FakeDeviceConfig) -> Result<FakeAudioDevice, AudioError> {
        self.reopen_fake_with(device_cfg, |_| {})
    }

    /// Shared implementation for `reopen_fake`; tests can pass a hook that runs while
    /// the device is re-opening (after anchoring the clock and creating the new stream,
    /// before `install` restores state) to simulate a slow `open_stream` and early callbacks.
    pub(crate) fn reopen_fake_with(
        &self,
        device_cfg: FakeDeviceConfig,
        during_open: impl FnOnce(&mut FakeAudioDevice),
    ) -> Result<FakeAudioDevice, AudioError> {
        let Some(time_ns) = self.fake_time.as_ref() else {
            return Err(AudioError::Device("this is a real engine: use reopen".into()));
        };
        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        self.anchor_ctrl_for_reopen(&mut ctrl);
        self.shared.error_slot.take();
        let (mut device, info, cmd_tx, garbage_rx) =
            Self::fake_stream(&AudioConfig { speed_mode: ctrl.speed_mode, exclusive: ctrl.exclusive, device_id: ctrl.device_id.clone(), ..self.cfg.clone() }, &self.shared, time_ns, &device_cfg);
        during_open(&mut device);
        self.install(&mut ctrl, OutputBackend::Fake, info, cmd_tx, garbage_rx)?;
        Ok(device)
    }

    /// Anchors `ctrl_slot` at the live clock position with a fresh non-zero epoch so
    /// the clock keeps advancing smoothly while the old stream shuts down and the new
    /// device opens (even if the new mixer begins firing callbacks at `applied_epoch == 0`).
    fn anchor_ctrl_for_reopen(&self, ctrl: &mut ControlState) {
        let (pos_ms, now_ns) = self.shared.clock.now_ms_and_time_ns();
        let epoch = next_epoch(ctrl.epoch);
        let was_playing = ctrl.playing;
        ctrl.epoch = epoch;
        ctrl.control_noncontinuous = false;
        self.shared.clock.ctrl_slot.write(ClockSnapshot {
            epoch,
            seek_epoch: ctrl.seek_epoch,
            anchor_map_ms: pos_ms,
            anchor_time_ns: now_ns,
            effective_rate: if was_playing { ctrl.rate } else { 0.0 },
            next_rate: None,
            playing: was_playing,
        });
    }

    /// Wires a freshly opened stream into the engine: samples converted for the new
    /// rate, and music + transport restored atomically at the live clock position.
    fn install(
        &self,
        ctrl: &mut ControlState,
        backend: OutputBackend,
        info: OpenedDeviceInfo,
        cmd_tx: Producer<Cmd>,
        garbage_rx: Consumer<Garbage>,
    ) -> Result<(), AudioError> {
        let stats = &self.shared.stats;
        stats
            .buffer_frames
            .store(u64::from(info.buffer_frames), Ordering::Relaxed);
        stats
            .period_frames
            .store(u64::from(info.period_frames), Ordering::Relaxed);
        let device_rate = info.sample_rate;
        ctrl.backend = backend;
        ctrl.info = info;
        ctrl.cmd_tx = cmd_tx;
        ctrl.garbage_rx = garbage_rx;
        ctrl.in_flight_garbage = 0;
        ctrl.reopen_count += 1;

        for (id, source) in ctrl.sources.iter().chain(ctrl.ui_sources.values()) {
            let sample = source.for_device(device_rate);
            ctrl.cmd_tx.push(Cmd::RegisterSample { id: *id, sample }).map_err(|_| AudioError::CommandQueueFull)?;
        }

        // Sample the live clock AFTER device open and sample resampling so time elapsed
        // during re-open is preserved, and push ONE atomic `Cmd::Restore` command so a
        // callback can never publish an intermediate `playing=false, anchor=0` state.
        let (pos_ms, now_ns) = self.shared.clock.now_ms_and_time_ns();
        let epoch = next_epoch(ctrl.epoch);
        let seek_epoch = ctrl.seek_epoch;
        let rate = ctrl.rate;
        let was_playing = ctrl.playing;

        ctrl.push_cmd(Cmd::Restore {
            music: ctrl.music.clone(),
            epoch,
            seek_epoch,
            at_time_ns: now_ns,
            map_ms: pos_ms,
            rate,
            playing: was_playing,
        })?;

        ctrl.epoch = epoch;
        ctrl.control_noncontinuous = was_playing;
        self.shared.clock.ctrl_slot.write(ClockSnapshot {
            epoch,
            seek_epoch,
            anchor_map_ms: pos_ms,
            anchor_time_ns: now_ns,
            effective_rate: if was_playing { rate } else { 0.0 },
            next_rate: None,
            playing: was_playing,
        });
        Ok(())
    }

    /// How long after `since` the first callback rendered the music installed last (the music is written into the
    /// device buffer then; the device plays it [`AudioStats::output_delay_ms`] later). `None` until that callback ran,
    /// and on the fake clock, which has no `Instant`s. A play that starts at once reads this after the pick.
    pub fn first_music_after(&self, since: Instant) -> Option<Duration> {
        let at = self.shared.stats.first_music_ns.load(Ordering::Acquire);
        if at == u64::MAX {
            return None;
        }
        let from = self.shared.clock.time.ns_at(since)?;
        Some(Duration::from_nanos((at as i128 - from).max(0) as u64))
    }

    /// The engine's clock now, ns (the time base of [`first_music_ns`](Self::first_music_ns)).
    pub fn now_ns(&self) -> u64 {
        self.shared.clock.time.now_ns()
    }

    /// The engine clock time of the first callback that rendered the music installed last (see
    /// [`first_music_after`](Self::first_music_after)); `None` until then.
    pub fn first_music_ns(&self) -> Option<u64> {
        let at = self.shared.stats.first_music_ns.load(Ordering::Acquire);
        (at != u64::MAX).then_some(at)
    }
}
