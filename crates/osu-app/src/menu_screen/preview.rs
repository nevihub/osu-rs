//! The song preview's decode job, run on the preview worker.

use super::*;

/// Reads the song and the preview point of difficulty `d` and decodes the preview stretch. Runs on the worker.
pub(super) fn prepare_preview(job: &Job, cancel: &dyn Fn() -> bool) -> Result<(DecodedMusic, f64), String> {
    let started = Instant::now();
    let (_, diff) = job.lib.difficulty(job.d).ok_or("bad library id")?;
    // lazer: the preview starts at `PreviewTime` of the map, or 40 % into the song when it has none. The library knows
    // the preview point of imported sets and (when its index has it) of lazer's; the `.osu` file is read only without it.
    let preview = diff
        .preview_time_ms
        .filter(|t| *t >= 0)
        .map(|t| t as f64)
        .or_else(|| job.lib.read_osu(job.d).ok().and_then(|b| preview_time(&b)));
    let preview_ms = preview.unwrap_or(if diff.length_ms > 0.0 { diff.length_ms * 0.4 } else { 0.0 });
    let start_ms = match job.start {
        TrackStart::Preview(offset) => (preview_ms + offset).max(0.0),
        TrackStart::Zero => 0.0,
    };
    let read_ms = started.elapsed().as_secs_f64() * 1000.0;
    // lazer: WorkingBeatmapCache.cs BeatmapManagerWorkingBeatmap.GetBeatmapTrack returns null for an empty
    // AudioFilename, for `virtual` and for a file that is not there, and WorkingBeatmap.LoadTrack falls
    // back to a virtual (silent) track: the preview is that silence from the preview point, not an error.
    // shortcut: the silent length here is the library's stored length only (1000 ms when it is unknown);
    // compute the playable length from the .osu file when a silent preview must loop at the map's length.
    let silent = || AudioEngine::decode_virtual_music(crate::loader::virtual_track_length_ms(diff.length_ms, 0.0), start_ms, Some(job.max_ms));
    let music = if crate::loader::audio_file_is_virtual(&diff.audio_file) {
        silent()
    } else {
        match job.lib.read_file(job.d.set, &diff.audio_file) {
            Ok(bytes) if !bytes.is_empty() => AudioEngine::decode_music_preview(bytes, true, start_ms, PREVIEW_HEAD_MS, job.max_ms, cancel).map_err(|e| e.to_string())?,
            _ => silent(),
        }
    };
    Ok((music, read_ms))
}

impl MenuApp<'_, '_> {
    /// The music preview's volumes. (Frame limit and the rest are the window owner's.)
    pub(crate) fn apply_settings(&mut self, s: &crate::settings::Settings) {
        if let Some(r) = &mut self.renderer {
            r.set_present_mode(self.args.present_for(s.frame_limit));
        }
        if !self.args.mute {
            self.preview.settings.update_volumes(s);
            self.preview.apply_volumes();
        }
        if let Some(m) = &mut self.lazer_menu {
            m.set_menu_tips(s.menu_tips);
        }
    }

    /// Whether the menu's preview holds the sound engine (it does not between `release_audio` and the menu's return).
    pub(crate) fn audio_held(&self) -> bool {
        self.preview.engine.is_some()
    }

    /// The play did not start: the preview takes the engine again and plays the selection.
    pub(crate) fn resume_audio(&mut self, kit: &Kit) {
        self.preview.resume(kit.audio.clone());
        if let Some(d) = self.list.menu.selection() {
            self.preview.selected(d, true);
        }
    }

    /// Lets go of the sound engine (a play is about to replace it; an exclusive device cannot be opened twice).
    pub(crate) fn release_audio(&mut self) {
        self.preview.suspend();
    }
}

pub(super) struct Job {
    pub(super) id: u64,
    pub(super) lib: Arc<Library>,
    pub(super) d: DifficultyRef,
    pub(super) max_ms: f64,
    /// Where the track starts: from this far ahead of the preview point (negative: before it), or from 0 (the next track of the menu).
    pub(super) start: TrackStart,
}

/// Where in the song a music job starts (lazer: `WorkingBeatmap.PrepareTrackForPreview` with an offset; `MusicController.NextTrack`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum TrackStart {
    /// the preview point plus this many ms
    Preview(f64),
    /// the start of the song
    Zero,
}

struct Done {
    id: u64,
    music: Result<DecodedMusic, String>,
    read_ms: f64,
    decode_ms: f64,
}

/// What a preview plays: the set and its audio file (difficulties of one set can use different songs).
pub(super) type PreviewKey = (usize, String);

/// A new preview is needed when the set changed or the selection's (set, audio file) is not what plays.
pub(super) fn preview_needs_restart(playing: Option<&PreviewKey>, want: &PreviewKey, set_changed: bool) -> bool {
    set_changed || playing != Some(want)
}

/// How long a selection must rest before its preview starts. lazer's song select has debounced it already (`SongSelect.SELECTION_DEBOUNCE`,
/// then `MusicController` changes the track in the same frame): none. The stable menu waits `stable_delay`.
pub(super) fn preview_rest(lazer: bool, stable_delay: Duration) -> Duration {
    if lazer { Duration::ZERO } else { stable_delay }
}

/// What was asked for last, to say how long it took.
struct Asked {
    id: u64,
    key: PreviewKey,
    changed_at: Instant,
    rest_ms: f64,
}

/// The music preview of the selected set. `engine` is `None` when no sound device opens (a muted run still opens
/// one, at volume 0, so the sound path can be measured).
///
/// The file is read on the window thread (a few ms), then a worker thread seeks into it and decodes
/// [`PREVIEW_MS`] from the preview point; a newer selection cancels an older decode. The window thread installs the
/// result and starts it.
pub(super) struct Preview {
    pub(super) engine: Option<Rc<AudioEngine>>,
    settings: AudioSettings,
    want: Option<(DifficultyRef, Instant)>,
    /// How long the selection must rest before `want` starts (the stable menu's `delay`, nothing for lazer's song select)
    want_rest: Duration,
    pub(super) playing: Option<PreviewKey>,
    pub(super) requested: Option<DifficultyRef>,
    paused: bool,
    jobs: Option<Sender<Job>>,
    done: Receiver<Done>,
    latest: Arc<AtomicU64>,
    next_id: u64,
    asked: Option<Asked>,
    /// The segment's length in ms while it plays (for the loop): an estimate until the decode has finished.
    pub(super) segment_ms: f64,
    /// `segment_ms` is exact (the decode behind the preview's head has finished).
    pub(super) segment_done: bool,
    /// Where in the song the preview segment starts (ms): the clock of the playing engine is relative to it.
    from_ms: f64,
    /// Loop target within the installed song. Preview segments begin here already.
    loop_ms: f64,
    delay: Duration,
    pub(super) lib: Arc<Library>,
    /// Where the next track starts (the intro starts 2.6 s ahead of the preview point; a next track starts at 0).
    start: TrackStart,
    /// The track plays round (song select: from the restart point) or ends and the menu picks the next one (`Track.Looping`).
    pub(super) looping: bool,
    /// The wanted track is not handed to the worker before this time (the intro starts it 600 ms in).
    not_before: Option<Instant>,
    /// A fade-in the next installed track gets: its length (ms) and whether it is `InCubic` (the intro's) or linear.
    pending_fade: Option<(f64, bool)>,
    /// The running fade-in: the start of the track, length and shape.
    fade_in: Option<(Instant, f64, bool)>,
    /// The goodbye: the time it started (the track dims to 3 % in 200 ms, then to 0 over the rest of 3 s, `Easing.In`).
    pub(super) outro: Option<Instant>,
    /// the goodbye has its voice (`MenuVoice`): the track dims to 3 % then fades over 3 s; without it a plain 500 ms `Out` fade
    pub(super) outro_voice: bool,
    /// The volume factor the hold-to-exit overlay asks for.
    pub(super) hold: f64,
    /// The factor last given to the engine.
    applied: f64,
    /// The track reached its end (looping off): the app starts the next one.
    pub(super) ended: bool,
}

impl Preview {
    /// The product of every volume factor now (hold-to-exit overlay, the track's fade-in, the goodbye's fade).
    pub(super) fn factor(&self) -> f64 {
        let mut f = self.hold * crate::track_fx::master_factor();
        if let Some((at, ms, cubic)) = self.fade_in {
            let t = (at.elapsed().as_secs_f64() * 1000.0 / ms).clamp(0.0, 1.0);
            f *= if cubic { osu_ui::Easing::InCubic.apply(t) } else { t };
        }
        if let Some(at) = self.outro {
            f *= crate::lazer_menu::outro_volume(self.outro_voice, at.elapsed().as_secs_f64() * 1000.0);
        }
        f
    }

    /// Gives the engine the volumes (the one place that sets them while the menu plays): the settings times [`Preview::factor`].
    pub(super) fn apply_volumes(&mut self) {
        let f = self.factor();
        self.applied = f;
        if let Some(e) = &self.engine {
            e.set_mix_volumes(self.settings.master * f as f32, self.settings.music, self.settings.effect, self.settings.hitsound);
        }
    }

    /// Whether the next track decoded by the worker is wanted from `at`, in this shape.
    pub(super) fn plan_next(&mut self, start: TrackStart, not_before: Option<Instant>, fade: Option<(f64, bool)>) {
        self.start = start;
        self.not_before = not_before;
        self.pending_fade = fade;
    }

    /// The track ended (looping is off) since the last call.
    pub(super) fn take_ended(&mut self) -> bool {
        std::mem::take(&mut self.ended)
    }

    pub(super) fn new(lib: Arc<Library>, args: &Args, engine: Option<Rc<AudioEngine>>) -> Self {
        let s = AudioSettings::load().with_volumes(args.volume, args.music_volume, args.effects_volume).with_hitsound(args.hitsound_volume);
        let settings = if args.mute { s.muted() } else { s };
        if let Some(e) = &engine {
            crate::track_fx::set_volumes(e, &settings);
        }
        let (jtx, jrx) = channel::<Job>();
        let (dtx, drx) = channel::<Done>();
        let latest = Arc::new(AtomicU64::new(0));
        let worker_latest = Arc::clone(&latest);
        std::thread::Builder::new()
            .name("osu-rs preview decode".into())
            .spawn(move || {
                while let Ok(mut job) = jrx.recv() {
                    // Only the newest request is worth decoding.
                    while let Ok(newer) = jrx.try_recv() {
                        job = newer;
                    }
                    if worker_latest.load(Ordering::Acquire) != job.id {
                        continue;
                    }
                    let started = Instant::now();
                    let cancel = || worker_latest.load(Ordering::Acquire) != job.id;
                    let result = prepare_preview(&job, &cancel);
                    if cancel() {
                        continue;
                    }
                    let total_ms = started.elapsed().as_secs_f64() * 1000.0;
                    let (music, read_ms) = match result {
                        Ok((m, r)) => (Ok(m), r),
                        Err(e) => (Err(e), 0.0),
                    };
                    if dtx.send(Done { id: job.id, music, read_ms, decode_ms: total_ms - read_ms }).is_err() {
                        return;
                    }
                }
            })
            .ok();
        Preview {
            engine,
            settings,
            want: None,
            want_rest: Duration::ZERO,
            playing: None,
            requested: None,
            paused: false,
            jobs: Some(jtx),
            done: drx,
            latest,
            next_id: 0,
            asked: None,
            segment_ms: 0.0,
            segment_done: true,
            from_ms: 0.0,
            loop_ms: 0.0,
            delay: args.preview_delay.unwrap_or(PREVIEW_DELAY),
            lib,
            start: TrackStart::Preview(0.0),
            looping: true,
            not_before: None,
            pending_fade: None,
            fade_in: None,
            outro: None,
            outro_voice: true,
            hold: 1.0,
            applied: 1.0,
            ended: false,
        }
    }

    /// The menu is left (a play starts): the preview stops and the engine is handed over (it is the run's one engine;
    /// nothing is closed), and any decode in flight is dropped.
    pub(super) fn suspend(&mut self) {
        self.clear_track();
        self.engine = None;
    }

    fn clear_track(&mut self) {
        if let Some(e) = &self.engine {
            e.pause();
            // The decoded track (60 to 100 MB) goes now, so the play's own decode does not start beside it.
            let _ = e.unload_music();
        }
        self.segment_ms = 0.0;
        self.want = None;
        self.playing = None;
        self.requested = None;
        self.paused = false;
        self.asked = None;
        self.next_id += 1;
        self.latest.store(self.next_id, Ordering::Release);
    }

    /// Keep queued and playing indices paired with the same map across a library refresh.
    pub(super) fn replace_library(&mut self, lib: Arc<Library>) {
        let old = std::mem::replace(&mut self.lib, lib);
        let Some(d) = self.requested else { return };
        let Some(now) = self.lib.restore_difficulty(&old, d) else {
            self.clear_track();
            return;
        };
        self.requested = Some(now);
        if let Some((id, _)) = &mut self.want { *id = now }
        if let Some(a) = &mut self.asked { a.key.0 = now.set.0 }
        if let Some((set, _)) = &mut self.playing
            && *set == d.set.0 { *set = now.set.0 }
    }

    /// The menu is back: the run's engine is used for the preview again, in the state of a fresh one.
    pub(super) fn resume(&mut self, engine: Option<Rc<AudioEngine>>) {
        if let Some(e) = &engine {
            crate::session::reset_engine(e, &self.settings);
        }
        self.engine = engine;
    }

    // lazer: SongSelect.cs SongSelect.OnResuming resets adjustments and resumes the existing track.
    // The play installed a full track with an absolute clock. Do not replace it with
    // a preview segment until the selection actually changes.
    pub(super) fn continue_player(&mut self, d: DifficultyRef, restart_ms: f64) {
        let Some(engine) = &self.engine else { return };
        let Some(progress) = engine.music_progress() else { return };
        let pos = engine.clock().now_ms();
        if progress.error.is_some() || pos < 0.0 || pos >= progress.duration_ms - 50.0 {
            return;
        }
        self.next_id += 1;
        self.latest.store(self.next_id, Ordering::Release);
        self.asked = None;
        self.want = None;
        self.playing = Some(self.key_of(d));
        self.requested = Some(d);
        self.from_ms = 0.0;
        self.segment_ms = progress.duration_ms;
        self.segment_done = progress.complete;
        self.loop_ms = if (0.0..progress.duration_ms).contains(&restart_ms) { restart_ms } else { 0.0 };
        self.paused = false;
        self.ended = false;
        self.fade_in = None;
        engine.play();
        self.apply_volumes();
    }

    /// The preview track is still installed and wanted: a loader that kept it playing (its music was decoded
    /// off the engine) hands it straight back to song select on Back, filters reopening, no restart.
    pub(super) fn still_playing(&self) -> bool {
        self.engine.is_some() && self.playing.is_some()
    }

    /// Where the music is in the song (ms) while the preview plays: the beat of the carousel follows it.
    pub(super) fn track_time_ms(&self) -> Option<f64> {
        let e = self.engine.as_ref()?;
        (self.segment_ms > 0.0 && e.is_playing()).then(|| self.from_ms + e.clock().now_ms())
    }

    /// lazer: BeatSyncedContainer.cs BeatSyncedContainer.Update and LogoVisualisation.cs LogoVisualisation.Update
    /// use the current music clock and amplitudes, including while the logo is on the loader.
    pub(super) fn update_beat(&self, beat: &mut BeatSource, levels: &mut osu_audio::MusicLevels) -> Option<f64> {
        let track = self.track_time_ms();
        lazer_menu::set_clock(beat, track);
        match self.engine.as_ref() {
            Some(e) => e.music_levels(levels),
            None => *levels = osu_audio::MusicLevels::default(),
        }
        lazer_menu::set_levels(beat, levels);
        track
    }

    /// lazer: MusicController.prev checks the absolute song time even when paused.
    pub(super) fn position_ms(&self) -> f64 {
        if self.segment_ms <= 0.0 || self.want.is_some() || self.asked.is_some() {
            return 0.0;
        }
        self.engine.as_ref().map_or(0.0, |e| self.from_ms + e.clock().now_ms())
    }

    /// lazer: MusicController.TogglePause. A pending decode must honour a pause
    /// pressed after navigation and before the new track reaches the mixer.
    pub(super) fn toggle_pause(&mut self) {
        let Some(e) = &self.engine else { return };
        if self.requested.is_none() { return }
        self.paused = !self.paused;
        if self.paused {
            e.pause();
        } else if self.segment_ms > 0.0 {
            e.play();
        }
    }

    /// lazer: MusicController.prev -> SeekTo(0). The engine's time zero for
    /// a preview segment is the preview point, so reload from the file start.
    pub(super) fn restart(&mut self) {
        if self.from_ms == 0.0 {
            if let Some(e) = &self.engine { e.seek(0.0) }
        } else if let Some(d) = self.requested {
            let paused = self.paused;
            self.selected_lazer(d, true);
            self.plan_next(TrackStart::Zero, None, None);
            self.paused = paused;
        }
    }

    pub(super) fn key_of(&self, d: DifficultyRef) -> PreviewKey {
        (d.set.0, self.lib.difficulty(d).map(|(_, diff)| diff.audio_file.to_string()).unwrap_or_default())
    }

    pub(super) fn selected(&mut self, d: DifficultyRef, set_changed: bool) {
        self.selected_with(d, set_changed, preview_rest(false, self.delay));
    }

    /// lazer's song select: `Beatmap.Value` changes once its own `SELECTION_DEBOUNCE` has run, and `MusicController.changeBeatmap`
    /// restarts the track at once, so the preview starts without another rest.
    pub(super) fn selected_lazer(&mut self, d: DifficultyRef, set_changed: bool) {
        self.selected_with(d, set_changed, preview_rest(true, self.delay));
    }

    pub(super) fn selected_with(&mut self, d: DifficultyRef, set_changed: bool, rest: Duration) {
        let key = self.key_of(d);
        if self.engine.is_some() && preview_needs_restart(self.playing.as_ref(), &key, set_changed) {
            // A new selection also cancels the previous track's start point, delay and fade.
            self.plan_next(TrackStart::Preview(0.0), None, None);
            self.paused = false;
            self.requested = Some(d);
            self.want = Some((d, Instant::now()));
            self.want_rest = rest;
            // Whatever is being decoded for an earlier selection is stale.
            self.next_id += 1;
            self.latest.store(self.next_id, Ordering::Release);
            self.asked = None;
        }
    }

    /// Once per frame: hands the wanted preview to the worker when the selection has rested, installs a finished
    /// one, and keeps the playing segment looping.
    pub(super) fn tick(&mut self, screen: Shown) {
        // The output device may have changed (headphones unplugged): re-open it so the preview keeps playing.
        if let Some(e) = self.engine.as_ref()
            && let Some(Ok(())) = e.recover()
        {
            crate::say!("audio output re-opened (menu)");
            crate::diag::info("audio_recover", "audio output re-opened on the menu");
        }
        // lazer: SongSelect.cs SongSelect.onLeavingScreen / beginLooping.
        // The player's outro can finish behind results. Keep its restart point (or
        // the pending preview if the track already ended) until song select resumes.
        let suspended = matches!(screen, Shown::Loader | Shown::Results);
        if !suspended {
            self.start_wanted();
            self.install_finished();
        }
        if let Some(e) = self.engine.as_ref()
            && self.segment_ms > 0.0
        {
            if !self.segment_done
                && let Some(p) = e.music_progress()
                && (p.complete || p.error.is_some())
            {
                self.segment_done = true;
                self.segment_ms = p.duration_ms;
                crate::say!("preview: the whole track is decoded, {:.1} s of music from {:.1} s", p.duration_ms / 1000.0, self.from_ms / 1000.0);
            }
            if !suspended && !self.paused && e.clock().now_ms() >= self.segment_ms - 50.0 {
                if self.looping {
                    e.seek(self.loop_ms);
                } else if self.segment_done && !self.ended {
                    // lazer: `MusicController` plays the next track when the current one ends (`Track.HasCompleted`)
                    self.ended = true;
                    self.segment_ms = 0.0;
                }
            }
        }
        // volume factors that move with time (the fades); only a changed factor is sent
        if self.fade_in.is_some() || self.outro.is_some() || (self.factor() - self.applied).abs() > 1e-6 {
            self.apply_volumes();
        }
        if let Some((at, ms, _)) = self.fade_in
            && at.elapsed().as_secs_f64() * 1000.0 >= ms
        {
            self.fade_in = None;
        }
    }

    pub(super) fn start_wanted(&mut self) {
        let Some((d, at)) = self.want else { return };
        if at.elapsed() < self.want_rest || self.engine.is_none() || self.not_before.is_some_and(|t| Instant::now() < t) {
            return;
        }
        self.not_before = None;
        self.want = None;
        // `selected` already made a new id the latest; the job carries it.
        let id = self.next_id;
        let key = self.key_of(d);
        self.asked = Some(Asked { id, key, changed_at: at, rest_ms: at.elapsed().as_secs_f64() * 1000.0 });
        if let Some(tx) = &self.jobs {
            let _ = tx.send(Job { id, lib: Arc::clone(&self.lib), d, max_ms: FULL_TRACK_MS, start: std::mem::replace(&mut self.start, TrackStart::Preview(0.0)) });
        }
    }

    pub(super) fn install_finished(&mut self) {
        while let Ok(done) = self.done.try_recv() {
            let Some(Asked { key, changed_at, rest_ms, .. }) = self.asked.take_if(|a| a.id == done.id) else { continue };
            let Some(engine) = self.engine.clone() else { continue };
            let installed = Instant::now();
            let music = match done.music {
                Ok(m) => m,
                Err(e) => {
                    crate::diag_warn!("music preview: {e}");
                    continue;
                }
            };
            let (from_ms, len_ms, complete) = (music.starts_at_ms(), music.duration_ms(), music.is_complete());
            if engine.install_music(music).is_err() {
                continue;
            }
            // the track's own fade-in (the intro's `VolumeTo(1, 2600, InCubic)`, a next track's) starts with the track
            self.fade_in = self.pending_fade.take().map(|(ms, cubic)| (Instant::now(), ms, cubic));
            engine.seek(0.0);
            self.ended = false;
            self.apply_volumes();
            if !self.paused { engine.play() }
            self.playing = Some(key);
            self.segment_ms = len_ms;
            self.segment_done = complete;
            self.from_ms = from_ms;
            self.loop_ms = 0.0;
            crate::say!(
                "preview: music playing {:.0} ms after the selection changed (rest {:.0}, read {:.1}, decode of the head {:.1}, {:.1} s of music from {:.1} s, install {:.1} ms)",
                changed_at.elapsed().as_secs_f64() * 1000.0,
                rest_ms,
                done.read_ms,
                done.decode_ms,
                len_ms / 1000.0,
                from_ms / 1000.0,
                installed.elapsed().as_secs_f64() * 1000.0
            );
        }
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        // Closing the job channel ends the worker.
        self.jobs.take();
    }
}
