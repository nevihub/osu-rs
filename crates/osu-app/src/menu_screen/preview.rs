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

/// Identifies a preview request locally: its decode job, the finished result and the newest-id atomic.
/// A remap keeps the id of an unchanged pending decode and renews it to cancel a stale one; it is not a
/// library or beatmap id. Zero-cost wrapper around the `u64` at the job/atomic boundaries.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RequestId(u64);

impl RequestId {
    const fn new(raw: u64) -> Self {
        Self(raw)
    }

    const fn raw(self) -> u64 {
        self.0
    }

    fn publish_next(&mut self, latest: &AtomicU64) {
        *self = self.next();
        latest.store(self.raw(), Ordering::Release);
    }

    const fn next(self) -> Self {
        Self(self.0 + 1)
    }
}

pub(super) struct Job {
    /// The local [`RequestId`] as its raw `u64` on the worker queue (tests construct this literal directly).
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
    id: RequestId,
    music: Result<DecodedMusic, String>,
    read_ms: f64,
    decode_ms: f64,
}

/// What a preview plays: the set and its audio file (difficulties of one set can use different songs).
pub(super) type PreviewKey = (usize, String);

/// What a track is decoded from besides its map: its audio file, preview point and stored length.
/// A library refresh that changes one of these makes an already decoded track stale.
#[derive(Clone, Debug)]
struct PlaybackSpec {
    audio_file: String,
    preview_time_ms: Option<i64>,
    length_bits: u64,
}

impl PlaybackSpec {
    fn audio_differs(&self, other: &Self) -> bool {
        self.audio_file != other.audio_file
    }

    fn preview_differs(&self, other: &Self) -> bool {
        match (self.preview_time_ms, other.preview_time_ms) {
            (Some(a), Some(b)) => a != b,
            _ => self.preview_time_ms != other.preview_time_ms || self.length_bits != other.length_bits,
        }
    }
}

fn specs_differ(old: &Option<PlaybackSpec>, new: &Option<PlaybackSpec>) -> bool {
    match (old, new) {
        (Some(old), Some(new)) => old.audio_differs(new) || old.preview_differs(new),
        (None, None) => false,
        _ => true,
    }
}

fn spec_in(lib: &Library, d: DifficultyRef) -> Option<PlaybackSpec> {
    let (_, diff) = lib.difficulty(d)?;
    Some(PlaybackSpec {
        audio_file: diff.audio_file.to_string(),
        preview_time_ms: diff.preview_time_ms.filter(|t| *t >= 0),
        length_bits: diff.length_ms.to_bits(),
    })
}

fn key_in(lib: &Library, d: DifficultyRef) -> PreviewKey {
    (d.set.0, lib.difficulty(d).map(|(_, diff)| diff.audio_file.to_string()).unwrap_or_default())
}

/// The old difficulty of a playing key when the key is all that survived: the first difficulty of that
/// set with the same audio file (preferring one with a hash to restore it by).
fn difficulty_for_key(lib: &Library, key: &PreviewKey) -> Option<DifficultyRef> {
    let set = lib.sets().get(key.0)?;
    let by_audio = |require_md5: bool| {
        set.difficulties
            .iter()
            .enumerate()
            .find(|(_, d)| d.audio_file.as_str() == key.1.as_str() && (!require_md5 || d.md5.is_some()))
            .map(|(index, _)| DifficultyRef { set: osu_library::SetId(key.0), index })
    };
    by_audio(true).or_else(|| by_audio(false)).or_else(|| {
        set.difficulties
            .iter()
            .enumerate()
            .find(|(_, d)| d.md5.is_some())
            .map(|(index, _)| DifficultyRef { set: osu_library::SetId(key.0), index })
    })
}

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
    id: RequestId,
    key: PreviewKey,
    d: DifficultyRef,
    start: TrackStart,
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
    /// The difficulty the installed track belongs to in `lib`, what it was decoded from, and where it started.
    /// Kept so a library refresh can preserve an unchanged track and invalidate only a stale one.
    playing_at: Option<DifficultyRef>,
    playing_spec: Option<PlaybackSpec>,
    playing_start: Option<TrackStart>,
    pub(super) requested: Option<DifficultyRef>,
    paused: bool,
    jobs: Option<Sender<Job>>,
    done: Receiver<Done>,
    latest: Arc<AtomicU64>,
    next_id: RequestId,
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
                    let id = RequestId::new(job.id);
                    if worker_latest.load(Ordering::Acquire) != id.raw() {
                        continue;
                    }
                    let started = Instant::now();
                    let cancel = || worker_latest.load(Ordering::Acquire) != id.raw();
                    let result = prepare_preview(&job, &cancel);
                    if cancel() {
                        continue;
                    }
                    let total_ms = started.elapsed().as_secs_f64() * 1000.0;
                    let (music, read_ms) = match result {
                        Ok((m, r)) => (Ok(m), r),
                        Err(e) => (Err(e), 0.0),
                    };
                    if dtx.send(Done { id, music, read_ms, decode_ms: total_ms - read_ms }).is_err() {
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
            playing_at: None,
            playing_spec: None,
            playing_start: None,
            requested: None,
            paused: false,
            jobs: Some(jtx),
            done: drx,
            latest,
            next_id: RequestId::new(0),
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
        self.playing_at = None;
        self.playing_spec = None;
        self.playing_start = None;
        self.requested = None;
        self.paused = false;
        self.asked = None;
        self.next_id.publish_next(&self.latest);
    }

    /// Drops the installed track without touching the selection, a pending decode or its debounce.
    fn stop_playing(&mut self) {
        if let Some(e) = &self.engine {
            e.pause();
            let _ = e.unload_music();
        }
        self.segment_ms = 0.0;
        self.segment_done = true;
        self.from_ms = 0.0;
        self.loop_ms = 0.0;
        self.fade_in = None;
        self.playing = None;
        self.playing_at = None;
        self.playing_spec = None;
        self.playing_start = None;
    }

    /// Keep queued and playing indices paired with the same map across a library refresh.
    pub(super) fn replace_library(&mut self, lib: Arc<Library>) {
        let old = std::mem::replace(&mut self.lib, lib);
        let old_requested = self.requested;
        let old_want = self.want.take();
        let old_asked = self.asked.take();
        let old_playing = self.playing.clone();
        let old_playing_at = self.playing_at;
        let old_playing_start = self.playing_start;
        let Some(d) = old_requested else {
            if old_playing.is_some() || old_asked.is_some() || old_want.is_some() {
                self.clear_track();
            }
            return;
        };
        let Some(now) = self.lib.restore_difficulty(&old, d) else {
            self.clear_track();
            return;
        };
        self.requested = Some(now);
        if let Some((wd, at)) = old_want
            && let Some(now_want) = self.lib.restore_difficulty(&old, wd)
        {
            self.want = Some((now_want, at));
        }
        if let Some(Asked { id, key, d: asked_d, start, changed_at, rest_ms }) = old_asked {
            if let Some(now_asked) = self.lib.restore_difficulty(&old, asked_d) {
                let old_spec = spec_in(&old, asked_d);
                let new_spec = spec_in(&self.lib, now_asked);
                let new_key = key_in(&self.lib, now_asked);
                if specs_differ(&old_spec, &new_spec) || key.1 != new_key.1 {
                    // The old job decodes from the old library's index/preview point: cancel it and ask the new
                    // one without adding a debounce the selection has already waited through.
                    self.next_id.publish_next(&self.latest);
                    self.dispatch(now_asked, start, changed_at, rest_ms);
                } else {
                    self.asked = Some(Asked { id, key: new_key, d: now_asked, start, changed_at, rest_ms });
                }
            } else {
                // The pending decode's map is gone: its result is stale.
                self.next_id.publish_next(&self.latest);
            }
        }
        let mut stale_playing = false;
        let was_requested;
        if let Some(old_key) = old_playing {
            let old_d = old_playing_at
                .filter(|pd| pd.set.0 == old_key.0 && old.difficulty(*pd).is_some())
                .or_else(|| difficulty_for_key(&old, &old_key));
            was_requested = old_d == Some(d) || old_key == key_in(&old, d);
            match old_d.and_then(|od| self.lib.restore_difficulty(&old, od).map(|nd| (od, nd))) {
                Some((od, nd)) => {
                    let old_spec = spec_in(&old, od);
                    let new_spec = spec_in(&self.lib, nd);
                    let new_key = key_in(&self.lib, nd);
                    let audio_changed = old_key.1 != new_key.1
                        || matches!((&old_spec, &new_spec), (Some(a), Some(b)) if a.audio_differs(b));
                    let preview_dependent = !matches!(old_playing_start, Some(TrackStart::Zero));
                    let preview_changed = match (&old_spec, &new_spec) {
                        (Some(a), Some(b)) => a.preview_differs(b),
                        (None, None) => false,
                        _ => true,
                    };
                    if audio_changed || (preview_dependent && preview_changed) {
                        stale_playing = true;
                    } else {
                        self.playing = Some(new_key);
                        self.playing_at = Some(nd);
                        self.playing_spec = new_spec;
                        self.playing_start = old_playing_start;
                    }
                }
                None => stale_playing = true,
            }
        } else {
            was_requested = false;
        }
        if stale_playing {
            self.stop_playing();
            if was_requested && self.want.is_none() && self.asked.is_none() && self.engine.is_some() {
                let start = old_playing_start.unwrap_or(TrackStart::Preview(0.0));
                self.next_id.publish_next(&self.latest);
                self.dispatch(now, start, Instant::now(), 0.0);
            }
        }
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
        self.next_id.publish_next(&self.latest);
        self.asked = None;
        self.want = None;
        let key = key_in(&self.lib, d);
        let spec = spec_in(&self.lib, d);
        self.playing = Some(key);
        self.playing_at = Some(d);
        self.playing_spec = spec;
        self.playing_start = Some(TrackStart::Zero);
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
        key_in(&self.lib, d)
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
        // lazer: WorkingBeatmap.TransferTo keeps the track across difficulties sharing the audio file.
        // A changed preview point invalidates a library replacement, not an ordinary selection.
        if self.engine.is_some() && preview_needs_restart(self.playing.as_ref(), &key, set_changed) {
            // A new selection also cancels the previous track's start point, delay and fade.
            self.plan_next(TrackStart::Preview(0.0), None, None);
            self.paused = false;
            self.requested = Some(d);
            self.want = Some((d, Instant::now()));
            self.want_rest = rest;
            // Whatever is being decoded for an earlier selection is stale.
            self.next_id.publish_next(&self.latest);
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

    /// Sends the decode job with the current id and records it as asked.
    fn dispatch(&mut self, d: DifficultyRef, start: TrackStart, changed_at: Instant, rest_ms: f64) {
        let id = self.next_id;
        let key = key_in(&self.lib, d);
        self.asked = Some(Asked { id, key, d, start, changed_at, rest_ms });
        if let Some(tx) = &self.jobs {
            let _ = tx.send(Job { id: id.raw(), lib: Arc::clone(&self.lib), d, max_ms: FULL_TRACK_MS, start });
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
        let start = std::mem::replace(&mut self.start, TrackStart::Preview(0.0));
        let rest_ms = at.elapsed().as_secs_f64() * 1000.0;
        self.dispatch(d, start, at, rest_ms);
    }

    pub(super) fn install_finished(&mut self) {
        while let Ok(done) = self.done.try_recv() {
            let Some(Asked { key, d, start, changed_at, rest_ms, .. }) = self.asked.take_if(|a| a.id == done.id) else { continue };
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
            let spec = spec_in(&self.lib, d);
            self.playing = Some(key);
            self.playing_at = Some(d);
            self.playing_spec = spec;
            self.playing_start = Some(start);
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

#[cfg(test)]
mod preview_tests {
    use super::*;
    use osu_audio::AudioEngine;
    use osu_library::{DifficultyRef, Library};
    use std::rc::Rc;
    use std::sync::atomic::Ordering;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    const MD5_A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const MD5_B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    /// A library whose sets are `(title, md5, audio_file, length_ms, preview_time_ms)` in order.
    fn preview_lib(sets: &[(&str, &str, &str, f64, Option<i64>)]) -> (tempfile::TempDir, Arc<Library>) {
        let dir = tempfile::tempdir().unwrap();
        let sets: Vec<_> = sets
            .iter()
            .enumerate()
            .map(|(i, (title, md5, audio, length, preview))| {
                let mut diff = serde_json::json!({
                    "difficulty_name": "Normal",
                    "md5": md5,
                    "osu_sha256": format!("{:064x}", i + 1),
                    "audio_file": audio,
                    "background_file": "",
                    "length_ms": length,
                    "bpm": 120.0,
                });
                if let Some(preview) = preview {
                    diff["preview_time_ms"] = serde_json::json!(preview);
                }
                serde_json::json!({
                    "title": title,
                    "artist": "Tester",
                    "creator": "Tester",
                    "files": {},
                    "difficulties": [diff],
                })
            })
            .collect();
        let index = serde_json::json!({ "schema": 1, "files_root": dir.path(), "sets": sets });
        let path = dir.path().join("index.json");
        std::fs::write(&path, index.to_string()).unwrap();
        let lib = Arc::new(Library::open_with_cache(Some(&path), dir.path(), None).unwrap());
        (dir, lib)
    }

    fn preview_args(delay: Duration) -> crate::args::Args {
        let mut args = crate::args::parse(std::iter::empty()).unwrap();
        args.preview_delay = Some(delay);
        args
    }

    fn wait_for_playing(preview: &mut Preview, expected: &PreviewKey) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            preview.start_wanted();
            preview.install_finished();
            if preview.playing.as_ref() == Some(expected) {
                return;
            }
            assert!(Instant::now() < deadline, "preview did not install {expected:?}; playing is {:?}", preview.playing);
            std::thread::yield_now();
        }
    }

    #[test]
    fn selecting_shared_audio_keeps_the_track_when_preview_metadata_differs() {
        for point in [Some(1000), None] {
            let (_dir, lib) = preview_lib(&[("A", MD5_A, "same.mp3", 20_000.0, point)]);
            let (engine, _device) = AudioEngine::new_fake(Default::default(), Default::default());
            let mut preview = Preview::new(lib, &preview_args(Duration::ZERO), Some(Rc::new(engine)));
            let selected = DifficultyRef { set: osu_library::SetId(0), index: 0 };
            preview.playing = Some(preview.key_of(selected));
            preview.playing_spec = Some(PlaybackSpec {
                audio_file: "same.mp3".into(),
                preview_time_ms: point.map(|_| 5000),
                length_bits: 30_000.0_f64.to_bits(),
            });
            preview.selected_lazer(selected, false);
            assert!(preview.want.is_none(), "the playing track must not restart");
        }
    }

    #[test]
    fn replace_library_remaps_playing_when_its_set_differs_from_requested() {
        let (_old_dir, old) = preview_lib(&[
            ("A", MD5_A, "a.mp3", 20_000.0, Some(1_000)),
            ("B", MD5_B, "b.mp3", 30_000.0, Some(2_000)),
        ]);
        let (_new_dir, new) = preview_lib(&[
            ("B", MD5_B, "b.mp3", 30_000.0, Some(2_000)),
            ("A", MD5_A, "a.mp3", 20_000.0, Some(1_000)),
        ]);
        let (engine, _device) = AudioEngine::new_fake(Default::default(), Default::default());
        let engine = Rc::new(engine);
        let mut preview = Preview::new(Arc::clone(&old), &preview_args(Duration::ZERO), Some(Rc::clone(&engine)));
        let (a_old, b_old) = (DifficultyRef { set: osu_library::SetId(0), index: 0 }, DifficultyRef { set: osu_library::SetId(1), index: 0 });
        preview.selected(a_old, true);
        let a_old_key = preview.key_of(a_old);
        wait_for_playing(&mut preview, &a_old_key);
        assert!(engine.is_playing());
        let segment_before = preview.segment_ms;

        // The playing track (A) is not the requested one (B) when the library is refreshed and reorders its sets.
        preview.selected(b_old, true);
        assert_eq!(preview.requested, Some(b_old));
        assert_eq!(preview.playing, Some(a_old_key));
        preview.replace_library(Arc::clone(&new));
        let a_new = DifficultyRef { set: osu_library::SetId(1), index: 0 };
        let b_new = DifficultyRef { set: osu_library::SetId(0), index: 0 };
        assert_eq!(preview.requested, Some(b_new));
        let a_new_key = preview.key_of(a_new);
        assert_eq!(a_new_key, (1, "a.mp3".to_string()));
        assert_eq!(preview.playing, Some(a_new_key), "the playing set follows its own map, not the request");
        assert_eq!(preview.segment_ms, segment_before, "unchanged playback is not restarted");
        assert!(engine.is_playing(), "unchanged playback keeps playing");
        assert!(preview.still_playing());

        let b_new_key = preview.key_of(b_new);
        wait_for_playing(&mut preview, &b_new_key);
        assert_eq!(preview.playing, Some((0, "b.mp3".to_string())));
    }

    #[test]
    fn replace_library_restarts_stale_playing_when_the_audio_file_changes() {
        let (_old_dir, old) = preview_lib(&[
            ("A", MD5_A, "a.mp3", 20_000.0, Some(1_000)),
            ("B", MD5_B, "b.mp3", 30_000.0, Some(2_000)),
        ]);
        let (_new_dir, new) = preview_lib(&[
            ("B", MD5_B, "b.mp3", 30_000.0, Some(2_000)),
            ("A", MD5_A, "c.mp3", 20_000.0, Some(1_000)),
        ]);
        let (engine, _device) = AudioEngine::new_fake(Default::default(), Default::default());
        let engine = Rc::new(engine);
        let mut preview = Preview::new(Arc::clone(&old), &preview_args(Duration::ZERO), Some(Rc::clone(&engine)));
        let a_old = DifficultyRef { set: osu_library::SetId(0), index: 0 };
        preview.selected(a_old, true);
        let a_old_key = preview.key_of(a_old);
        wait_for_playing(&mut preview, &a_old_key);
        assert!(engine.is_playing());

        preview.replace_library(Arc::clone(&new));
        let a_new = DifficultyRef { set: osu_library::SetId(1), index: 0 };
        assert_eq!(preview.requested, Some(a_new));
        assert_eq!(preview.playing, None, "old audio must not keep playing");
        assert!(!engine.is_playing());
        assert!(!preview.still_playing());

        let a_new_key = preview.key_of(a_new);
        assert_eq!(a_new_key, (1, "c.mp3".to_string()));
        wait_for_playing(&mut preview, &a_new_key);
        assert_eq!(preview.playing, Some((1, "c.mp3".to_string())));
        assert!(engine.is_playing());
    }

    #[test]
    fn replace_library_restarts_stale_playing_when_the_preview_time_changes() {
        let (_old_dir, old) = preview_lib(&[
            ("A", MD5_A, "a.mp3", 20_000.0, Some(1_000)),
            ("B", MD5_B, "b.mp3", 30_000.0, Some(2_000)),
        ]);
        let (_new_dir, new) = preview_lib(&[
            ("B", MD5_B, "b.mp3", 30_000.0, Some(2_000)),
            ("A", MD5_A, "a.mp3", 20_000.0, Some(5_000)),
        ]);
        let (engine, _device) = AudioEngine::new_fake(Default::default(), Default::default());
        let engine = Rc::new(engine);
        let mut preview = Preview::new(Arc::clone(&old), &preview_args(Duration::ZERO), Some(Rc::clone(&engine)));
        let a_old = DifficultyRef { set: osu_library::SetId(0), index: 0 };
        preview.selected(a_old, true);
        let a_old_key = preview.key_of(a_old);
        wait_for_playing(&mut preview, &a_old_key);
        assert!((preview.from_ms - 1_000.0).abs() < 1.0);
        assert!(engine.is_playing());

        preview.replace_library(Arc::clone(&new));
        let a_new = DifficultyRef { set: osu_library::SetId(1), index: 0 };
        assert_eq!(preview.requested, Some(a_new));
        assert_eq!(preview.playing, None, "the old preview point must not keep playing");
        assert!(!engine.is_playing());
        assert!(!preview.still_playing());

        let a_new_key = preview.key_of(a_new);
        assert_eq!(a_new_key, (1, "a.mp3".to_string()));
        wait_for_playing(&mut preview, &a_new_key);
        assert_eq!(preview.playing, Some(a_new_key));
        assert!((preview.from_ms - 5_000.0).abs() < 1.0, "restarted at the new preview point, got {}", preview.from_ms);
        assert!(engine.is_playing());
    }

    #[test]
    fn replace_library_cancels_a_stale_pending_decode_without_adding_debounce() {
        let (_old_dir, old) = preview_lib(&[
            ("A", MD5_A, "a.mp3", 20_000.0, Some(1_000)),
            ("B", MD5_B, "b.mp3", 30_000.0, Some(2_000)),
        ]);
        let (_new_dir, new) = preview_lib(&[
            ("B", MD5_B, "b.mp3", 30_000.0, Some(2_000)),
            ("A", MD5_A, "a.mp3", 20_000.0, Some(5_000)),
        ]);
        let mut preview = Preview::new(Arc::clone(&old), &preview_args(Duration::from_millis(150)), None);
        let a_old = DifficultyRef { set: osu_library::SetId(0), index: 0 };
        let at = Instant::now() - Duration::from_millis(25);
        preview.requested = Some(a_old);
        preview.next_id = RequestId::new(7);
        preview.latest.store(preview.next_id.raw(), Ordering::Release);
        preview.asked = Some(Asked {
            id: RequestId::new(7),
            key: (0, "a.mp3".to_string()),
            d: a_old,
            start: TrackStart::Preview(0.0),
            changed_at: at,
            rest_ms: 42.0,
        });

        preview.replace_library(Arc::clone(&new));
        let a_new = DifficultyRef { set: osu_library::SetId(1), index: 0 };
        let asked = preview.asked.as_ref().expect("a fresh decode is asked for");
        assert_eq!(asked.id, RequestId::new(8), "the old job id is cancelled");
        assert_eq!(preview.latest.load(Ordering::Acquire), RequestId::new(8).raw());
        assert_eq!(asked.key, (1, "a.mp3".to_string()));
        assert_eq!(asked.d, a_new);
        assert_eq!(asked.start, TrackStart::Preview(0.0));
        assert_eq!(asked.changed_at, at, "the rest time is not restarted");
        assert_eq!(asked.rest_ms, 42.0);
        assert_eq!(preview.requested, Some(a_new));
    }

    #[test]
    fn replace_library_keeps_an_unchanged_pending_decode() {
        let (_old_dir, old) = preview_lib(&[
            ("A", MD5_A, "a.mp3", 20_000.0, Some(1_000)),
            ("B", MD5_B, "b.mp3", 30_000.0, Some(2_000)),
        ]);
        let (_new_dir, new) = preview_lib(&[
            ("B", MD5_B, "b.mp3", 30_000.0, Some(2_000)),
            ("A", MD5_A, "a.mp3", 20_000.0, Some(1_000)),
        ]);
        let mut preview = Preview::new(Arc::clone(&old), &preview_args(Duration::from_millis(150)), None);
        let a_old = DifficultyRef { set: osu_library::SetId(0), index: 0 };
        let at = Instant::now() - Duration::from_millis(25);
        preview.requested = Some(a_old);
        preview.next_id = RequestId::new(7);
        preview.latest.store(preview.next_id.raw(), Ordering::Release);
        preview.asked = Some(Asked {
            id: RequestId::new(7),
            key: (0, "a.mp3".to_string()),
            d: a_old,
            start: TrackStart::Preview(-2_600.0),
            changed_at: at,
            rest_ms: 42.0,
        });

        preview.replace_library(Arc::clone(&new));
        let a_new = DifficultyRef { set: osu_library::SetId(1), index: 0 };
        let asked = preview.asked.as_ref().expect("the pending decode is kept");
        assert_eq!(asked.id, RequestId::new(7));
        assert_eq!(preview.latest.load(Ordering::Acquire), RequestId::new(7).raw(), "the unchanged job is not cancelled");
        assert_eq!(asked.key, (1, "a.mp3".to_string()));
        assert_eq!(asked.d, a_new);
        assert_eq!(asked.start, TrackStart::Preview(-2_600.0));
        assert_eq!(asked.changed_at, at);
        assert_eq!(asked.rest_ms, 42.0);
        assert_eq!(preview.requested, Some(a_new));
    }

    #[test]
    fn replace_library_remaps_pending_want_without_restarting_its_debounce() {
        let (_old_dir, old) = preview_lib(&[
            ("A", MD5_A, "a.mp3", 20_000.0, Some(1_000)),
            ("B", MD5_B, "b.mp3", 30_000.0, Some(2_000)),
        ]);
        let (_new_dir, new) = preview_lib(&[
            ("B", MD5_B, "b.mp3", 30_000.0, Some(2_000)),
            ("A", MD5_A, "c.mp3", 20_000.0, Some(5_000)),
        ]);
        let mut preview = Preview::new(Arc::clone(&old), &preview_args(Duration::from_millis(150)), None);
        let a_old = DifficultyRef { set: osu_library::SetId(0), index: 0 };
        let at = Instant::now() - Duration::from_millis(25);
        preview.requested = Some(a_old);
        preview.want = Some((a_old, at));
        preview.want_rest = Duration::from_millis(150);
        preview.next_id = RequestId::new(7);
        preview.latest.store(preview.next_id.raw(), Ordering::Release);

        preview.replace_library(Arc::clone(&new));
        let a_new = DifficultyRef { set: osu_library::SetId(1), index: 0 };
        assert_eq!(preview.requested, Some(a_new));
        let (wd, wat) = preview.want.expect("the pending selection is kept");
        assert_eq!(wd, a_new);
        assert_eq!(wat, at, "the debounce start time is preserved");
        assert_eq!(preview.want_rest, Duration::from_millis(150));
        assert!(preview.asked.is_none());
        assert_eq!(preview.latest.load(Ordering::Acquire), RequestId::new(7).raw());
    }

    #[test]
    fn local_request_ids_are_zero_cost_and_published_as_raw_u64() {
        use std::mem::size_of;
        assert_eq!(size_of::<RequestId>(), size_of::<u64>());
        assert_eq!(size_of::<Option<RequestId>>(), size_of::<Option<u64>>());
        assert_eq!(RequestId::new(7).raw(), 7);
        assert_eq!(RequestId::new(7).next(), RequestId::new(8));

        let (_dir, lib) = preview_lib(&[("A", MD5_A, "a.mp3", 20_000.0, Some(1_000))]);
        let mut preview = Preview::new(lib, &preview_args(Duration::from_millis(150)), None);
        assert_eq!(preview.next_id, RequestId::new(0));
        assert_eq!(preview.latest.load(Ordering::Acquire), RequestId::new(0).raw());
        preview.next_id.publish_next(&preview.latest);
        assert_eq!(preview.next_id, RequestId::new(1));
        assert_eq!(preview.latest.load(Ordering::Acquire), RequestId::new(1).raw());
    }
}
