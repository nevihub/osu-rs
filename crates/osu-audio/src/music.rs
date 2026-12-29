//! Loading and installing music: whole, streamed, preview, segment and virtual loads, progress reporting,
//! installing the decoded buffer, and unloading. Split out of `lib.rs`.
use super::*;

impl AudioEngine {
    /// Decodes an MP3, OGG Vorbis, or WAV track fully into memory and installs it
    /// as the active music buffer (paused at `0.0` ms).
    pub fn load_music(&self, bytes: Vec<u8>) -> Result<MusicInfo, AudioError> {
        let bytes_len = bytes.len();
        let plan = Plan { gapless: self.cfg.gapless, start_ms: None, max_ms: None, shift: CHUNK_SHIFT, window: None };
        let loaded = load_whole(&Bytes::new(bytes), plan, &|| false)?;
        self.install_loaded(loaded, None, bytes_len)
    }

    /// Like [`load_music`](Self::load_music), but returns as soon as the music from `start_ms` on has been
    /// decoded for [`STREAM_HEAD_MS`]; a worker thread then keeps the decoded window around the playhead filled
    /// (when the container proves the exact length, the first decode stops at the window's end instead of decoding
    /// the whole track nobody keeps), in the same coordinates (frame 0 of the track is 0 ms) and with exactly the
    /// same samples as a full decode makes. The track can be played, paused and sought at once: a part the worker
    /// has not reached yet is silent. While it works, `MusicInfo::duration_ms` is an estimate;
    /// [`music_progress`](Self::music_progress) tells when it is exact. The worker ends when the music is replaced.
    ///
    /// Only a window of the decoded music is kept in memory: 10 s behind the playhead and 8 s ahead of it, the place
    /// the load started at and the last few jumps. The compressed file is in memory or read as needed ([`Bytes`]); a seek out of the window
    /// decodes from there (a few ms: [`seek`](Self::seek) waits for it), and the samples are the same as a full
    /// decode's. Like osu!lazer's `TrackBass`, which streams from the file and holds no decoded music.
    pub fn load_music_streaming(&self, bytes: impl Into<Bytes>, start_ms: f64) -> Result<MusicInfo, AudioError> {
        let music = Self::decode_music_streaming(bytes, self.cfg.gapless, start_ms)?;
        self.install_music(music)
    }

    /// Like [`load_music_streaming`](Self::load_music_streaming) but decodes without installing: the engine's
    /// current music (the menu preview under the player loader) keeps playing untouched, and the caller
    /// installs the result later with [`install_music`](Self::install_music). The head from `start_ms` is
    /// decoded before this returns ([`STREAM_HEAD_MS`]); the rest fills in behind it, exactly as a streamed
    /// load's does, whether or not it is installed yet (the decode worker ends when the result is dropped).
    /// Needs no engine, so any thread can call it.
    // lazer: PlayerLoader.prepareNewPlayer loads the Player (its track decoded) while the preview track keeps
    // playing under the loader's filters; the player's track takes over when the loader suspends.
    pub fn decode_music_streaming(bytes: impl Into<Bytes>, gapless: bool, start_ms: f64) -> Result<DecodedMusic, AudioError> {
        let bytes = bytes.into();
        let bytes_len = bytes.len();
        let plan = Plan { gapless, start_ms: Some(start_ms.max(0.0)), max_ms: None, shift: WINDOW_SHIFT, window: Some(WindowCfg::PLAY) };
        let loaded = load_streaming(&bytes, plan, false, STREAM_HEAD_MS, &|| false)?;
        Ok(DecodedMusic { buffer: loaded.buffer, info: loaded.info, max_ms: None, bytes_len })
    }

    /// For a song preview: decodes the track from `start_ms` on a worker thread and returns once `head_ms` of
    /// it (from the preview point) is ready, which takes a few milliseconds; the worker carries on for `max_ms` in
    /// all (or the end of the track). Install the result with [`install_music`](Self::install_music): it can be
    /// played at once, 0 ms of it is [`DecodedMusic::starts_at_ms`] of the track. Needs no engine, so any thread can
    /// call it. `cancel` is asked between packets and ends the decode with an error; the worker stops by itself
    /// when the result is dropped or replaced.
    pub fn decode_music_preview(
        bytes: Vec<u8>,
        gapless: bool,
        start_ms: f64,
        head_ms: f64,
        max_ms: f64,
        cancel: &dyn Fn() -> bool,
    ) -> Result<DecodedMusic, AudioError> {
        let bytes_len = bytes.len();
        let plan = Plan { gapless, start_ms: Some(start_ms.max(0.0)), max_ms: Some(max_ms), shift: PREVIEW_CHUNK_SHIFT, window: Some(WindowCfg::PLAY) };
        let loaded = load_streaming(&Bytes::new(bytes), plan, true, head_ms, cancel)?;
        Ok(DecodedMusic { buffer: loaded.buffer, info: loaded.info, max_ms: Some(max_ms), bytes_len })
    }

    /// Lets go of the file the current music is streamed from ([`Bytes::stream`]): its worker reads the rest into memory soon after. An
    /// open file keeps other programs, and the game's own map deletion, from moving the song's folder.
    pub fn close_music_file(&self) {
        if let Some(m) = &self.lock().music {
            m.close_file();
        }
    }

    /// How far the background decode of the current music is (`None` with no music loaded).
    pub fn music_progress(&self) -> Option<MusicProgress> {
        let ctrl = self.lock();
        let m = ctrl.music.as_ref()?;
        let (info, max_ms, bytes_len) = ctrl.music_meta?;
        let (frames, duration_ms) = music_length(m, &info, max_ms, bytes_len);
        Some(MusicProgress { complete: m.is_complete(), frames, duration_ms, error: m.state.error() })
    }

    /// Decodes a stretch of a track without an engine, on any thread: from `start_ms` (the container is seeked
    /// first, so the part before it is not decoded) for at most `max_ms`. `cancel` is asked between packets; when it
    /// says true the decode stops with an error. Install the result with [`AudioEngine::install_music`].
    pub fn decode_music_segment(
        bytes: Vec<u8>,
        gapless: bool,
        start_ms: f64,
        max_ms: f64,
        cancel: &dyn Fn() -> bool,
    ) -> Result<DecodedMusic, AudioError> {
        let bytes_len = bytes.len();
        let plan = Plan { gapless, start_ms: Some(start_ms), max_ms: Some(max_ms), shift: CHUNK_SHIFT, window: None };
        let loaded = load_whole(&Bytes::new(bytes), plan, cancel)?;
        Ok(DecodedMusic { buffer: loaded.buffer, info: loaded.info, max_ms: Some(max_ms), bytes_len })
    }

    /// A virtual track: the silent clock of a beatmap with no usable audio file.
    // lazer: WorkingBeatmapCache.cs BeatmapManagerWorkingBeatmap.GetBeatmapTrack returns null for the
    // `virtual` filename, an empty name and a file that is not there; WorkingBeatmap.LoadTrack
    // (WorkingBeatmap.cs) then falls back to GetVirtualTrack(1000), a silent track of
    // BeatmapInfo.Length + 1000 ms. Nothing is decoded and no samples are held: the stretch from
    // `start_ms`, bounded by `max_ms` when given, reads as silence while the clock runs over it.
    // With `start_ms` 0 it is the whole track, so an absolute seek lands as usual.
    pub fn decode_virtual_music(length_ms: f64, start_ms: f64, max_ms: Option<f64>) -> DecodedMusic {
        let loaded = load_virtual(length_ms, start_ms, max_ms, CHUNK_SHIFT);
        DecodedMusic { buffer: loaded.buffer, info: loaded.info, max_ms, bytes_len: 0 }
    }

    /// Installs a decoded segment as the active music buffer (paused at `0.0` ms, which is the segment's first
    /// frame: [`DecodedMusic::starts_at_ms`] says where in the track that is).
    pub fn install_music(&self, music: DecodedMusic) -> Result<MusicInfo, AudioError> {
        self.install_buffer(music.buffer, music.info, music.max_ms, music.bytes_len)
    }

    fn install_loaded(&self, loaded: Loaded, max_ms: Option<f64>, bytes_len: usize) -> Result<MusicInfo, AudioError> {
        self.install_buffer(loaded.buffer, loaded.info, max_ms, bytes_len)
    }

    fn install_buffer(&self, music: Arc<MusicBuffer>, probe: ProbeInfo, max_ms: Option<f64>, bytes_len: usize) -> Result<MusicInfo, AudioError> {
        let (frames, duration_ms) = music_length(&music, &probe, max_ms, bytes_len);
        let info = MusicInfo {
            sample_rate: music.sample_rate(),
            channels: probe.channels.max(1),
            frames,
            duration_ms,
            encoder_delay_frames: probe.delay,
            complete: music.is_complete(),
        };

        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        let garbage_needed = usize::from(ctrl.music.is_some());
        if !ctrl.has_room(garbage_needed) {
            self.shared
                .stats
                .dropped_commands
                .fetch_add(1, Ordering::Relaxed);
            return Err(AudioError::CommandQueueFull);
        }

        let now_ns = self.shared.clock.time.now_ns();
        let epoch = next_epoch(ctrl.epoch);
        let seek_epoch = ctrl.seek_epoch.wrapping_add(1);
        self.shared.stats.first_music_ns.store(u64::MAX, Ordering::Release);
        // Bind the buffer to the engine's missing-read counter before the callback can read it (the command
        // below is what hands it over); from here its misses count on the engine directly, no harvest needed.
        music.bind_missing_counter(Arc::clone(&self.shared.stats.missing_source_reads));
        ctrl.push_cmd(Cmd::SetMusic {
            music: Arc::clone(&music),
            epoch,
            seek_epoch,
            at_time_ns: now_ns,
        })?;

        ctrl.in_flight_garbage += garbage_needed;
        ctrl.music = Some(music);
        ctrl.music_meta = Some((probe, max_ms, bytes_len));
        ctrl.epoch = epoch;
        ctrl.seek_epoch = seek_epoch;
        ctrl.playing = false;
        ctrl.control_noncontinuous = false;
        self.playing_flag.store(false, Ordering::Release);

        self.shared.clock.reset_floor_for_seek(seek_epoch);
        self.shared
            .clock
            .ctrl_slot
            .write(ClockSnapshot::paused_at(0.0, now_ns, epoch, seek_epoch));

        Ok(info)
    }

    /// Lets go of the music: the decoded track is freed (once the audio thread has handed its copy back, at the next call
    /// of this engine) and the engine is paused at 0 with no music, as before the first
    /// [`install_music`](Self::install_music). The menu does this when a play starts, so that the menu's whole track and
    /// the play's are never in memory together.
    pub fn unload_music(&self) -> Result<(), AudioError> {
        let mut ctrl = self.lock();
        ctrl.drain_garbage();
        let Some(old) = ctrl.music.take() else { return Ok(()) };
        if !ctrl.has_room(1) {
            self.shared.stats.dropped_commands.fetch_add(1, Ordering::Relaxed);
            ctrl.music = Some(old);
            return Err(AudioError::CommandQueueFull);
        }
        let now_ns = self.shared.clock.time.now_ns();
        let epoch = next_epoch(ctrl.epoch);
        let seek_epoch = ctrl.seek_epoch.wrapping_add(1);
        let rate = ctrl.rate;
        if let Err(e) = ctrl.push_cmd(Cmd::Restore { music: None, epoch, seek_epoch, at_time_ns: now_ns, map_ms: 0.0, rate, playing: false }) {
            ctrl.music = Some(old);
            return Err(e);
        }
        // the audio thread's copy comes back as garbage; ours goes now
        ctrl.in_flight_garbage += 1;
        drop(old);
        ctrl.music_meta = None;
        ctrl.epoch = epoch;
        ctrl.seek_epoch = seek_epoch;
        ctrl.playing = false;
        ctrl.control_noncontinuous = false;
        self.playing_flag.store(false, Ordering::Release);
        self.shared.clock.reset_floor_for_seek(seek_epoch);
        self.shared.clock.ctrl_slot.write(ClockSnapshot::paused_at(0.0, now_ns, epoch, seek_epoch));
        Ok(())
    }
}
