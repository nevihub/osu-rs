//! Making a play ready to attach to the window (see `new_play`).

use super::*;

/// The half of [`new_play`] that needs neither the window nor the sound engine: all its reading and decoding. Behind the player
/// loader a worker makes it, so the loader keeps drawing.
pub(crate) struct Ahead {
    pub(crate) args: Args,
    osu_bytes: Vec<u8>,
    title: String,
    difficulty: String,
    set_id: Option<u64>,
    creator: String,
    background: Option<Vec<u8>>,
    settings: AudioSettings,
    play_mode: PlayMode,
    section: SectionLoop,
    map: Arc<PlayableBeatmap>,
    lead_in: f64,
    offset_store: OffsetStore,
    offset_siblings: Vec<osu_core::Md5>,
    md5: String,
    replay: Option<Replay>,
    offsets: Offsets,
    platform_offset_ms: f64,
    first: f64,
    audio_first: f64,
    music: osu_audio::DecodedMusic,
    music_load_started: Instant,
    map_skin: Option<Arc<crate::legacy::beatmap::MapSkin>>,
    fail_sound: Option<Arc<crate::sounds::FailSound>>,
    plan: Option<Arc<SoundPlan>>,
    /// The beatmap toggles it was made with, for the loader's `Start` rebuild check (see `App::built_skins`).
    built: (bool, bool, bool),
}

impl Ahead {
    // lazer: PlayerLoader.prepareNewPlayer (`LoadTask = LoadComponentAsync(CurrentPlayer, ...)`: Player.load runs on a load thread).
    pub(crate) fn read(args: Args, loaded: Loaded, from_menu: bool) -> Result<Ahead, String> {
        let started = Instant::now();
        let Loaded { map, osu_bytes, title, audio, set_files, set_names, offset_siblings, creator, difficulty, set_id, background } = loaded;
        let loaded_audio = audio.ok_or("no audio loaded")?;
        // lazer's own volume settings, read only; the flags replace single values; `--mute` silences everything.
        let settings = {
            let own = crate::settings::current();
            let s = AudioSettings::load().with_overrides(own.positional, own.beatmap_hitsounds, own.first_combo_break).with_volumes(args.volume, args.music_volume, args.effects_volume).with_hitsound(args.hitsound_volume);
            if args.mute { s.muted() } else { s }
        };
        let built = (crate::settings::beatmap_skins(), crate::settings::beatmap_colours(), settings.beatmap_hitsounds);
        let map = Arc::new(map);
        let mut play_mode = PlayMode::new(Arc::clone(&map));
        let section = SectionLoop::from_args(&args);
        // The rate played is the mods' rate: the one the score multiplier and the labels read too.
        let rate = args.mods.rate.clamp(MIN_RATE, MAX_RATE);
        let lead_in = crate::playfield::lead_in_of(&map);
        let (lazer_offsets, why_none) = LazerOffsets::load_cached();
        if let Some(why) = why_none {
            crate::say!("offsets: none from lazer ({why})");
        }
        let offset_store = OffsetStore::open(OffsetStore::default_path());
        let md5 = osu_core::golden::md5_hex(&osu_bytes);
        let replay = match &args.replay {
            _ if args.auto => Some(crate::autoplay::replay(&map)),
            Some(p) => Some(load_replay_checked(p, &map, from_menu.then_some(md5.as_str()))?),
            None => None,
        };
        let global_ms = args.global_offset.unwrap_or(lazer_offsets.global_ms);
        // lazer: FramedBeatmapClock adds the set's online offset (negated) to the platform and global ones
        let platform_offset_ms = lazer_offsets.platform_clock_offset() + lazer_offsets.online_clock_offset(&md5);
        let tempo_ms = offsets::tempo_offset_ms(rate, args.extras.speed_mode(rate) == SpeedMode::PreservePitch);
        let offsets = Offsets { fixed_ms: platform_offset_ms + global_ms + tempo_ms, beatmap_ms: offsets::beatmap_offset(&md5, &lazer_offsets, &offset_store), extra_ms: args.offset };
        crate::say!(
            "offsets: platform and online {:+.1} ms and global {:+.1} ms and tempo {tempo_ms:+.1} ms (times the rate), beatmap {:+.1} ms, --offset {:+.1} ms; gameplay time is audio time {:+.2} ms at {rate:.2}x",
            platform_offset_ms,
            global_ms,
            offsets.beatmap_ms,
            offsets.extra_ms,
            offsets.total(rate)
        );
        let first = args.start_at.or_else(|| section.a().map(|a| section.target(a, lead_in))).map_or_else(|| crate::play_keys::restart_start_time(map.objects.first().map(|o| (o.start_time, o.time_preempt)), lead_in, args.quick_restart), |t| t.max(lead_in));
        let audio_first = offsets.audio_time(first, rate);
        // The track is decoded from where the play starts: the first seconds are there when this returns, the rest is
        // decoded behind them on a worker (a seek to a part not decoded yet waits for it, see `App::audio_seek`).
        let music_load_started = Instant::now();
        // lazer: WorkingBeatmap.cs WorkingBeatmap.LoadTrack: a map with no usable audio file plays on a
        // virtual (silent) track of its length, decoded here as what it is: no samples, the right length.
        let music = match loaded_audio {
            LoadedAudio::File(bytes) => AudioEngine::decode_music_streaming(bytes, osu_audio::AudioConfig::default().gapless, audio_first.max(0.0)).map_err(|e| format!("the map's audio cannot be played: {e}"))?,
            LoadedAudio::Virtual(length_ms) => AudioEngine::decode_virtual_music(length_ms, 0.0, None),
        };
        crate::diag::load_stage("music_head_ms", music_load_started.elapsed().as_secs_f64() * 1000.0);
        crate::say!(
            "music: streamed load from {:.1} s, head ready in {:.1} ms ({}; length {}{:.1} s)",
            audio_first.max(0.0) / 1000.0,
            music_load_started.elapsed().as_secs_f64() * 1000.0,
            if music.is_complete() { "complete" } else { "rest decoding" },
            if music.is_complete() { "" } else { "about " },
            music.duration_ms() / 1000.0
        );
        let map_skin_choice = set_files.as_deref().map(|read| crate::legacy::beatmap::for_play_all(args.skin.as_deref(), &osu_bytes, &set_names, read));
        let classic_fallback = map_skin_choice.as_ref().is_some_and(|m| m.classic_fallback);
        let map_skin = map_skin_choice.and_then(|m| m.skin).map(Arc::new);
        if let Some(m) = &map_skin {
            crate::say!("map skin: {} pictures of the map's own (skins {}, colours {})", m.pictures(), if m.skins { "on" } else { "off" }, if m.colours { "on" } else { "off" });
        }
        let (plan, fail_sound) = if args.no_hitsounds {
            let classic = crate::sounds::classic_fallback_for_samples(classic_fallback, &settings);
            (None, crate::sounds::fail_sound(args.skin.as_deref(), set_files.as_deref().filter(|_| settings.beatmap_hitsounds), classic))
        } else {
            let started = Instant::now();
            let (plan, fail_sound) = crate::sounds::make_plan_and_fail_sound(&map, args.skin.as_deref(), &settings.unscaled_samples(), &osu_bytes, set_files.as_deref(), classic_fallback)?;
            let plan = Arc::new(plan);
            crate::say!("hit sounds: looked up in {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
            play_mode = play_mode.with_sounds(Arc::clone(&plan));
            (Some(plan), fail_sound)
        };
        let fail_sound = fail_sound.map(Arc::new);
        crate::diag::load_stage("read_ms", started.elapsed().as_secs_f64() * 1000.0);
        Ok(Ahead { args, osu_bytes, title, difficulty, set_id, creator, background, settings, play_mode, section, map, lead_in, offset_store, offset_siblings, md5, replay, offsets, platform_offset_ms, first, audio_first, music, music_load_started, map_skin, fail_sound, plan, built })
    }
}

/// Makes a play ready to attach to the window. With `from_menu` the end of the map also ends the play (see [`PlayEnd`]).
/// The sound engine, the skin's hit sounds and the raw input thread come from `kit` (they live for the whole run).
/// With `defer_music` (the player loader prepared this play) the engine is left exactly as the menu left it:
/// the preview keeps playing under the loader's filters and the play's music, rate, pitch mode and exclusive
/// switch wait for [`App::attach`], when the loader suspends.
/// lazer: PlayerLoader.cs prepareNewPlayer (loads the player beside the still-playing preview track), OnSuspending.
pub(crate) fn new_play(proxy: EventLoopProxy<()>, ahead: Ahead, from_menu: bool, kit: &mut Kit, defer_music: bool) -> Result<Box<App>, String> {
    let started = Instant::now();
    let Ahead { args, osu_bytes, title, difficulty, set_id, creator, background, settings, mut play_mode, section, map, lead_in, offset_store, offset_siblings, md5, mut replay, mut offsets, platform_offset_ms, first, audio_first, music, music_load_started, map_skin, fail_sound, plan, built: (built_skins, built_colours, built_hitsounds) } = ahead;
    // One engine for the run (the menu's preview used it, the device stays open); back to a fresh one's state.
    // Behind the loader none of that may touch the engine yet (reset pauses it): it all happens at attach.
    let audio = kit.engine(&args)?;
    let switch_exclusive = args.exclusive_in_play && !args.exclusive;
    if !defer_music {
        crate::session::reset_engine(&audio, &settings);
        // The hit-latency breakdown and its attempt/drop counts cover this play only (the engine is shared with
        // the menu preview, whose hits would otherwise pool into the play's numbers).
        audio.reset_hit_latency();
        // "Exclusive audio output" is for play only: the device switches now (the menus stay shared).
        if switch_exclusive {
            let t = Instant::now();
            match audio.set_exclusive(true) {
                Ok(_) => crate::say!("audio: exclusive for the play ({:.0} ms to switch)", t.elapsed().as_secs_f64() * 1000.0),
                Err(e) => crate::session::post_notice(crate::session::exclusive_refused_notice(&e.to_string())),
            }
        }
    }
    // Watch mode is a perfect play through the real judge: the same score, health and sounds as a flawless player.
    let play = true;
    let rate = args.mods.rate.clamp(MIN_RATE, MAX_RATE);
    let pf = Playfield::new(map);
    let (music_complete, music_ms) = (music.is_complete(), music.duration_ms());
    let pending_music = if defer_music {
        // The first seek keeps a negative lead-in: the play starts before the song, like the path without the loader.
        // lazer: MasterGameplayClockContainer.findEarliestStartTime (the start is min(0, GameplayStartTime)).
        Some(PendingMusic { music, map_first: first, rate, mode: args.extras.speed_mode(rate), switch_exclusive })
    } else {
        audio.install_music(music).map_err(|e| format!("the map's audio cannot be played: {e}"))?;
        None
    };
    // The effects and gameplay gains stay live, including samples that are already playing.
    if !defer_music {
        crate::track_fx::set_volumes(&audio, &settings);
    }
    crate::say!(
        "volumes: master {:.2}, music {:.2}, hit sounds {:.2}, effects {:.2}, positional {:.2}, map's own hit sounds {}{}",
        settings.master,
        settings.music,
        settings.hitsound,
        settings.effect,
        settings.positional,
        if settings.beatmap_hitsounds { "on" } else { "off" },
        if args.mute { " (muted)" } else { "" }
    );
    print_audio_output(&audio, "audio output");
    let (mut sounds, mut sounds_ahead) = (None, None);
    let mut startup_notice = None;
    let mut beats = if args.mute { None } else { crate::beat_sounds::BeatSounds::new_with_skin(&pf.map, args.extras.nightcore, args.extras.metronome, args.skin.as_deref()) };
    if let Some(b) = beats.as_mut() {
        b.preload(&audio);
    }
    if let Some(plan) = &plan {
        // Behind the loader the files are decoded on a thread, and go into the engine once they are (`App::install_sounds`).
        let ahead = defer_music.then(|| SoundPlayer::decode_ahead(&audio, Arc::clone(plan), &kit.samples, args.skin.as_deref()).ok()).flatten();
        if ahead.is_none() {
            let (player, notice) = load_sounds(&audio, plan, &mut kit.samples, args.skin.as_deref(), Vec::new())?;
            (sounds, startup_notice) = (Some(player), notice);
        }
        sounds_ahead = ahead;
    }
    crate::replay_source::apply(&mut play_mode, replay.as_ref().and_then(|r| r.source()), replay.is_some());
    // lazer: ReplayPlayer.load: `ReplayOverlay.SetMessage(new ScrollingMessage(...))`, "Watching <user> play <title> on <date>" (Auto mod: the
    // `ModCreatedUser` "autoplay", played now). The lazer presentation scrolls it (`lazer_replay`); the stable one shows it as a notice.
    let replay_message = crate::lazer_replay::replay_message(args.auto, replay.as_ref(), &pf.map.metadata, crate::scores::now_ms());
    if let Some(m) = replay_message.as_ref().filter(|_| !crate::lazer_select::wanted() && !args.auto) {
        startup_notice = Some(format!("Watching {} play {}{}", m.username, m.title, if m.date.is_empty() { String::new() } else { format!(" on {}", m.date) }));
    }
    play_mode.set_enforce_fail(args.enforce_fail());
    play_mode.set_fail_conditions(args.extras.fail_conditions());
    play_mode.set_section(section.range());
    let scorable = !args.auto && replay.is_none() && (first <= lead_in || args.quick_restart && args.start_at.is_none() && section.a().is_none()) && section.range().is_none(); // a quick restart's intro skip lands before the first object, so it stays a score
    // --no-mouse-buttons, or lazer's "Disable mouse buttons during gameplay" setting (F10 flips and saves it)
    let (mods, mouse_buttons) = (args.mods, !(args.no_mouse_buttons || crate::settings::current().disable_mouse_buttons));
    let mod_list = hud_mod_list(args.auto, &mods, &args.extras);
    let mut judge: Box<dyn Judging> = Box::new(play_mode);
    // Behind the loader the preview keeps the engine's rate and position: the play's rate, pitch
    // mode and first seek happen at attach with its music.
    if !defer_music {
        audio.set_rate(rate);
    }
    // lazer: Nightcore and Daycore change the pitch, Double Time and Half Time with "Adjust pitch" follow the speed
    let music_mode = args.extras.speed_mode(rate);
    let pitch_kept = if defer_music {
        // Provisional: `install_pending_music` sets it for real when the mode is applied at attach.
        music_mode == SpeedMode::PreservePitch
    } else {
        match audio.set_speed_mode(music_mode) {
            Ok(()) => music_mode == SpeedMode::PreservePitch,
            Err(e) => {
                crate::diag_warn!("osu-app: the music pitch mode {music_mode:?} was not set: {e}");
                audio.speed_mode() == SpeedMode::PreservePitch
            }
        }
    };
    judge.set_rate(rate);
    if !defer_music {
        offsets.fixed_ms += offsets::tempo_offset_ms(rate, pitch_kept) - offsets::tempo_offset_ms(rate, music_mode == SpeedMode::PreservePitch);
        audio.seek(offsets.audio_time(first, rate));
    }
    match (replay.as_mut(), first > lead_in) {
        (Some(r), true) => r.seek_practice(first, judge.as_mut()),
        (None, true) => judge.seek(first),
        (Some(r), false) => r.seek_to(first),
        (None, false) => {}
    }
    let clock = audio.clock();
    let now = Instant::now();
    let raw = if replay.is_some() { None } else { live_input(&args, kit, &proxy) };
    let prewarm = Some(start_prewarm(&pf, &args));
    crate::say!("startup: play prepared in {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
    crate::diag::load_stage("prepare_ms", started.elapsed().as_secs_f64() * 1000.0);
    // The mouse ownership in force at the load boundary: raw relative mode only with the thread running and
    // the retained high-precision setting on; `sync_raw_mode` keeps it there as the setting toggles.
    let sens = SensState::for_play(raw.is_some(), !args.no_raw_input && replay.is_none());
    // Only Practice needs the background analysis for its mistake keys and timeline.
    let replay_stats = replay.as_ref().map_or_else(crate::replay_stats::ReplayStatsHolder::empty, |r| crate::replay_stats::ReplayStatsHolder::for_player(r, &pf.map, &args.extras));
    let frame_mouse = if args.lazer_input_timing && replay.is_none() {
        crate::diag::info("input_timing", "lazer update clock, keyboard before mouse");
        Vec::with_capacity(DRAIN_BATCH)
    } else {
        Vec::new()
    };
    let trace = if replay.is_none() && !args.auto { super::input_trace::InputTrace::configured(&audio) } else { None };
    let app = App {
        args,
        pf,
        audio,
        clock,
        judge,
        play,
        map_info: MapInfo {
            osu_bytes: osu_bytes.into(),
            md5,
            diff_name: difficulty,
            set_id,
            title,
            skin: map_skin,
            creator,
        },
        mod_list,
        mods,
        sound: PlaySounds {
            settings,
            plan,
            player: sounds,
            ahead: sounds_ahead,
            beats,
            buf: Vec::with_capacity(64),
            blocked_buf: Vec::with_capacity(8),
            fail: fail_sound,
        },
        section,
        notice: startup_notice.map(|t: String| (t.into(), Instant::now())),
        pending_import_notices: Vec::new(),
        music: PlayMusic {
            pitch_kept,
            pitch_manual: false,
            gate: MusicGate::new(music_complete, audio_first.max(0.0)),
            load_started: music_load_started,
            pending: pending_music,
            length_ms: music_ms,
            fail_pitch_restore: None,
        },
        marks: StartMarks {
            pick_at: kit.pick_at.take(),
            first_frame_noted: false,
            first_music_noted: false,
        },
        feed: InputFeed {
            raw_dropped_base: raw.as_ref().map_or(0, RawInput::dropped),
            mouse_buttons,
            qpc: raw.as_ref().map_or_else(QpcBase::new, |r| *r.base()),
            raw,
            sens,
            feeder: Feeder::new(),
            frame_mouse,
            events: Vec::with_capacity(DRAIN_BATCH),
        },
        // lazer's HUD has no unstable rate read-out (the practice line is a stable-presentation extra; the U key shows it)
        show_ur: crate::settings::presentation() != crate::settings::Presentation::Lazer,
        fail_at: None,
        holds: HeldActions {
            retry: crate::play_keys::RetryHold::default(),
            pause: crate::play_keys::RetryHold::default(),
            mouse: None,
            confirm: None,
        },
        built: BuiltWith {
            warmed_for: None,
            skins: built_skins,
            colours: built_colours,
            hitsounds: built_hitsounds,
        },
        watch: ReplayWatch {
            replay,
            user_rate: 1.0,
            before_fast_forward: None,
            passes: Vec::with_capacity(64),
            menus: None,
            ahead: None,
            message: replay_message,
            stats: replay_stats,
        },
        checks: Default::default(),
        misses: Default::default(),
        debug: false,
        trail: Trail::new(),
        timing: PlayOffsets {
            offsets,
            platform_ms: platform_offset_ms,
            changed_at: None,
            store: offset_store,
            siblings: offset_siblings,
        },
        key_overlay: crate::legacy::overlay::KeyOverlay::new(),
        board: Scoreboard {
            show: true,
            scores: Arc::from(Vec::new()),
            version: 0,
        },
        modifiers: ModifierKeys {
            alt: false,
            ctrl: false,
            shift: false,
        },
        prewarm,
        skin_failed: false,
        results: ResultsState {
            shown: false,
            completed_at: None,
            handoff: None,
            summary: None,
            life: Vec::new(),
            geki_katu: (0, 0),
            played: String::new(),
        },
        entry: LoaderExit {
            outgoing: None,
            unused: None,
            practice: crate::frame::PracticeEntry::new(first, lead_in),
        },
        score: ScoreState {
            scorable,
            scorable_base: scorable,
            start_rate: rate,
            saved: false,
            new_best: false,
        },
        assets: Assets::default(),
        legacy: None,
        lazer_hud: None,
        lazer_field: None,
        window: None,
        renderer: None,
        scene: Scene::new(),
        input: InputFrame::default(),
        rate,
        pause: PauseState {
            flow: PauseFlow::Playing,
            last_at: None,
        },
        lead_in,
        start: now,
        pace: FramePace {
            #[cfg(windows)]
            frame_waiter: Default::default(),
            last_frame: now,
            next_frame: now,
            input: Default::default(),
            early_redraw: crate::motion_early_redraw::EarlyRedraw::default(),
            occluded: false,
            occluded_tick: now,
        },
        // No clock reading yet. (Starting at 0.0 flagged every map whose lead-in is negative as a clock that
        // went backwards: the first frame reads, say, -785 ms.)
        stats: Stats { last_clock: f64::NEG_INFINITY, trace, ..Stats::default() },
        done: false,
        failed: None,
        from_menu,
        end: PlayEnd::Closed,
        screen: PlayPhase::Play,
        ui: None,
        sel: None,
        overlays: PlayOverlays {
            menus: None,
            ahead: None,
            events: Vec::new(),
        },
        fail_started: None,
        resume: ResumeState {
            cursor: None,
            left_down_balance: 0,
            left_down_at: None,
            hud_button: None,
        },
        pointer: [0.0, 0.0],
        backdrop: Backdrop {
            bytes: background,
            decoding: None,
            slot: None,
            image: None,
        },
        over: false,
    };
    Ok(Box::new(app))
}

/// Raw keyboard timestamps stay active independently of the high-precision mouse setting.
/// Reuse the previous play's detached thread, discarding any reports left in its queue.
fn live_input(args: &Args, kit: &mut Kit, proxy: &EventLoopProxy<()>) -> Option<RawInput> {
    if args.no_raw_input {
        None
    } else if let Some(mut r) = kit.raw.take() {
        while r.pop().is_some() {}
        crate::say!("input: raw input thread (kept from the earlier play)");
        Some(r)
    } else {
        let proxy = proxy.clone();
        match RawInput::start(move || {
            let _ = proxy.send_event(());
        }) {
            Ok(r) => {
                crate::say!("input: raw input thread (stamps Z, X, mouse buttons and the cursor when Windows reports them)");
                Some(r)
            }
            Err(e) => {
                crate::say!("input: raw input unavailable ({e}); events are stamped when the window handles them");
                None
            }
        }
    }
}

impl App {
    /// F6 can turn a file replay into a live play without running new_play again.
    pub(crate) fn resume_live_input(&mut self, kit: &mut Kit, proxy: &EventLoopProxy<()>) {
        if self.feed.raw.is_none() && !self.args.no_raw_input {
            self.feed.raw = live_input(&self.args, kit, proxy);
            if let Some(raw) = &self.feed.raw {
                self.feed.qpc = *raw.base();
                self.feed.raw_dropped_base = raw.dropped();
                if let Some(id) = self.window.as_deref().and_then(rawinput::window_id) { raw.set_window(id); }
            }
            self.feed.sens.raw_thread_active = self.feed.raw.is_some();
            self.feed.sens.os.relative_motion = cfg!(not(windows));
        }
        self.sync_raw_mode();
    }
}

/// Puts the plan's files into the engine and reports them; the second value is the notice for a map with too many.
fn load_sounds(audio: &AudioEngine, plan: &Arc<SoundPlan>, cache: &mut crate::session::SampleCache, skin: Option<&str>, decoded: crate::sounds::Decoded) -> Result<(SoundPlayer, Option<String>), String> {
    let (player, rep, reused) = SoundPlayer::load_cached(audio, Arc::clone(plan), cache, skin, decoded)?;
    let st = &plan.stats;
    crate::say!(
        "hit sounds: {} distinct files ({} KiB; {reused} of the skin's were already loaded) loaded in {:.1} ms; lookups: map {}, skin {}, fall-back {}, silent on purpose {}, found nothing {}",
        rep.files,
        rep.bytes / 1024,
        rep.ms,
        st.in_beatmap,
        st.in_skin,
        st.in_fallback,
        st.silent,
        st.not_found
    );
    if !st.missing_names.is_empty() {
        crate::say!("hit sounds without a file (lazer plays nothing for them): {}", st.missing_names.join(", "));
    }
    for u in &rep.undecodable {
        crate::diag_warn!("hit sound file that does not decode (plays as silence): {u}");
    }
    let notice = (rep.left_out > 0).then(|| {
        let msg = format!("this map has {} hit sound files; the audio engine holds fewer, so {} of them play as silence", rep.files, rep.left_out);
        crate::diag_warn!("osu-app: {msg}");
        msg
    });
    Ok((player, notice))
}

impl App {
    /// Puts the hit sounds decoded behind the loader into the engine, once they are decoded (`wait`: waits for them).
    pub(crate) fn install_sounds(&mut self, kit: &mut Kit, wait: bool) {
        let Some(thread) = self.sound.ahead.take_if(|t| wait || t.is_finished()) else { return };
        let Some(plan) = &self.sound.plan else { return };
        match load_sounds(&self.audio, plan, &mut kit.samples, self.args.skin.as_deref(), thread.join()) {
            Ok((player, notice)) => {
                self.sound.player = Some(player);
                self.notice = self.notice.take().or_else(|| notice.map(|t| (t.into(), Instant::now())));
            }
            Err(e) => crate::diag_warn!("osu-app: the hit sounds: {e}"),
        }
    }
}

#[cfg(all(test, windows))]
impl App {
    pub(crate) fn built_with_skins(&self, on: bool) -> bool {
        self.built.skins == on
    }

    /// What a prepared play was made of, for comparing two ways of making it.
    pub(crate) fn prepared(&self) -> String {
        let music = self.music.pending.as_ref().map(|m| (m.map_first, m.rate, m.mode, m.music.is_complete()));
        format!(
            "{} [{}] {} {:?} {} objects {:?} rate {} offsets {:?} music {} {music:?} sounds {} replay {} scorable {} intro skip {} start {}",
            self.map_info.title, self.map_info.diff_name, self.map_info.md5, self.mods, self.pf.map.objects.len(), self.pf.map.difficulty, self.rate, self.timing.offsets, self.music.length_ms,
            self.sound.plan.is_some(), self.watch.replay.is_some(), self.score.scorable, self.args.quick_restart, self.lead_in
        )
    }
}
