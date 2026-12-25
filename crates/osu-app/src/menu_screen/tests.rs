use super::*;

#[test]
fn a_saved_score_suspends_song_select_and_back_fades_it_in() {
    // The score store is process-wide (see `scores::test_lock`): hold it so a sibling test's import or clear
    // cannot land between the import below and `watch_score`'s read (that race left `results_md5` empty).
    let _lock = crate::scores::test_lock();
    let dir = tempfile::tempdir().unwrap();
    let map = include_bytes!("../../../../reference/maps/long_hard.osu");
    let mut edited_map = map.to_vec();
    edited_map.extend_from_slice(b"\n// edited\n");
    let md5 = osu_core::golden::md5_hex(map);
    let edited_md5 = osu_core::golden::md5_hex(&edited_map);
    for (hash, bytes) in [("aa", map.as_slice()), ("bb", edited_map.as_slice())] {
        let folder = dir.path().join(&hash[..1]).join(hash);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(hash), bytes).unwrap();
    }
    let index = dir.path().join("index.json");
    let library = serde_json::json!({
        "schema": 1, "files_root": dir.path(), "sets": [{
            "title": "Transition test", "artist": "Tester", "creator": "Tester", "files": {},
            "difficulties": [{"difficulty_name": "Normal", "md5": md5, "osu_sha256": "aa",
                "audio_file": "audio.mp3", "background_file": "", "length_ms": 20000.0, "bpm": 120.0},
                {"difficulty_name": "Edited", "md5": edited_md5, "osu_sha256": "bb",
                "audio_file": "audio.mp3", "background_file": "", "length_ms": 20000.0, "bpm": 120.0}]
        }]
    });
    std::fs::write(&index, library.to_string()).unwrap();
    let lib = Arc::new(Library::open_with_cache(Some(&index), dir.path(), None).unwrap());
    let (args, mut list) = menu_inputs(&lib);
    let mut menu = MenuApp::new(&lib, &mut list, args.mods, &args, None, None, None);
    let assets = crate::skin::asset_dir().unwrap();
    menu.lazer = Some(lazer_select::LazerSelect::new(Arc::clone(&lib), osu_render::FontStore::new(100.0), assets, [1280.0, 720.0]));
    let renderer = pollster::block_on(osu_render::Renderer::new_offscreen(1280, 720, Default::default())).unwrap();
    menu.renderer = Some(renderer);
    menu.screens.song_select_ready().unwrap();
    let score = crate::scores::tests::sample(&md5, 1_000_000, 1, true);
    let edited = crate::scores::tests::sample(&edited_md5, 500_000, 1, true);
    crate::scores::import_lazer(vec![score, edited]);

    let edited = osu_library::DifficultyRef { set: osu_library::SetId(0), index: 1 };
    menu.list.menu.select(edited);
    assert_eq!(menu.list.menu.selection(), Some(edited));
    let id = ScoreId { md5: md5.as_str().into(), date_ms: 1 };
    menu.watch_score(&id);
    let loaded = menu.opening_score.take().unwrap().result.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    menu.finish_saved_score(loaded);
    assert!(menu.last_play.is_none());
    assert_eq!(menu.results_md5, md5);
    assert_eq!(menu.screens.launch().unwrap().difficulty.index, 0);
    assert_eq!(menu.screens.screen(), Shown::Results);
    assert!(menu.select_leaving.is_some());
    assert!(menu.flow.results.is_some());
    let host = &mut menu.lazer.as_mut().unwrap().host;
    let root = host.screen.root;
    let transition_start = host.tree.clock_time(osu_ui::ClockId(0));
    host.tick_suspended(transition_start + 1000.0);
    assert_eq!(host.tree.node(root).alpha, 0.0);

    menu.results_action(ResultsAction::Back);
    assert_eq!(menu.screens.screen(), Shown::SongSelect);
    assert!(menu.select_leaving.is_none());
    let host = &mut menu.lazer.as_mut().unwrap().host;
    assert_eq!(host.tree.node(root).alpha, 0.0);
    let transition_start = host.tree.clock_time(osu_ui::ClockId(0));
    host.tick_suspended(transition_start + 1000.0);
    assert_eq!(host.tree.node(root).alpha, 1.0);

    // The score names Normal while Edited is highlighted. Changing to Normal after
    // clicking must cancel the pending result, even though its own hash now matches.
    menu.list.menu.select(edited);
    menu.watch_score(&id);
    assert!(menu.opening_score.is_some());
    menu.lazer_event(HostEvent::Screen(ScreenEvent::BeatmapChanged(Some((0, 0)))));
    menu.open_clicked_scores();
    assert!(menu.opening_score.is_none(), "the old request survived a beatmap change");
    assert_eq!(menu.screens.screen(), Shown::SongSelect);
    assert!(menu.flow.results.is_none() && menu.screens.notice.is_none());

    // Stale library metadata still names revision A, but neither file now contains it.
    std::fs::write(dir.path().join("a/aa/aa"), &edited_map).unwrap();
    menu.watch_score(&id);
    let loaded = menu.opening_score.take().unwrap().result.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
    menu.finish_saved_score(loaded);
    assert_eq!(menu.screens.screen(), Shown::SongSelect);
    assert!(menu.screens.notice.is_some());

    // The stable list moves the shared selection directly. A stale error stays silent too.
    menu.screens.notice = None;
    menu.watch_score(&id);
    menu.list.menu.select(edited);
    menu.open_clicked_scores();
    assert!(menu.opening_score.is_none() && menu.screens.notice.is_none());
    crate::scores::import_lazer(Vec::new());
}

/// lazer: WorkingBeatmapCache.GetBeatmapTrack returns null for the `virtual` filename, and
/// WorkingBeatmap.LoadTrack falls back to a virtual (silent) track, so the song select preview of such a
/// map is silence of the map's length instead of a failed decode.
#[test]
fn a_virtual_audio_preview_is_silent_music_not_an_error() {
    let (_dir, lib, _) = track_library("virtual", 400_000.0);
    let job = Job {
        id: 1,
        lib: Arc::clone(&lib),
        d: osu_library::DifficultyRef { set: osu_library::SetId(0), index: 0 },
        max_ms: FULL_TRACK_MS,
        start: TrackStart::Preview(0.0),
    };
    let (music, _) = prepare_preview(&job, &|| false).expect("a virtual preview is silent music, not an error");
    assert!(music.is_complete(), "the silent track knows its length at once");
    // The test map's PreviewTime is 288695 ms; the silent track is the stored length (400000) + 1000 ms excess.
    assert!((music.starts_at_ms() - 288_695.0).abs() < 1.0, "starts at the preview point, got {}", music.starts_at_ms());
    assert!((music.duration_ms() - (401_000.0 - 288_695.0)).abs() < 1.0, "the rest of the silent track, got {}", music.duration_ms());
}

#[test]
fn quitting_continues_the_play_track_and_loops_at_the_preview_point() {
    let (_dir, lib, _) = track_library("virtual", 400_000.0);
    let (args, _) = menu_inputs(&lib);
    let (engine, mut device) = osu_audio::AudioEngine::new_fake(Default::default(), Default::default());
    let engine = Rc::new(engine);
    let d = osu_library::DifficultyRef { set: osu_library::SetId(0), index: 0 };
    let mut preview = Preview::new(Arc::clone(&lib), &args, None);
    engine.install_music(osu_audio::AudioEngine::decode_virtual_music(401_000.0, 0.0, None)).unwrap();
    engine.seek(8561.0);
    preview.resume(Some(Rc::clone(&engine)));
    preview.selected(d, true);
    preview.continue_player(d, 288_695.0);
    device.pull_into(&mut [0.0; 256]);
    assert!(preview.still_playing());
    assert!(engine.is_playing());
    assert!((preview.position_ms() - 8561.0).abs() < 0.01);
    engine.seek(400_990.0);
    preview.tick(Shown::SongSelect);
    assert!((preview.position_ms() - 288_695.0).abs() < 0.01);
}

#[test]
fn results_let_the_song_end_and_only_song_select_restarts_it() {
    let (_dir, lib, _) = track_library("virtual", 400_000.0);
    let (args, _) = menu_inputs(&lib);
    let d = DifficultyRef { set: osu_library::SetId(0), index: 0 };
    for position in [398_000.0, 401_010.0] {
        let (engine, mut device) = AudioEngine::new_fake(Default::default(), Default::default());
        let engine = Rc::new(engine);
        let mut preview = Preview::new(Arc::clone(&lib), &args, None);
        engine.install_music(AudioEngine::decode_virtual_music(401_000.0, 0.0, None)).unwrap();
        engine.seek(position);
        preview.resume(Some(Rc::clone(&engine)));
        preview.selected_lazer(d, true);
        preview.continue_player(d, 288_695.0);
        device.pull_into(&mut [0.0; 256]);
        let has_outro = position < 401_000.0;
        preview.tick(Shown::Results);
        if has_outro {
            assert!(engine.is_playing(), "keep the natural outro under the rank animation");
            engine.seek(401_010.0);
        }
        for _ in 0..4 {
            preview.tick(Shown::Results);
            assert!(engine.clock().now_ms() > 400_900.0, "no preview over the results sound");
            assert!(!preview.take_ended(), "do not advance the playlist behind results");
        }
        preview.tick(Shown::SongSelect);
        if has_outro {
            assert!((preview.position_ms() - 288_695.0).abs() < 0.01, "loop from the preview point on Back");
        } else {
            let until = Instant::now() + Duration::from_secs(3);
            while !preview.still_playing() && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(1));
                preview.tick(Shown::SongSelect);
            }
            assert!(preview.still_playing(), "resume the pending preview on Back");
            // 288695 ms falls on frame 12731449.5 of a 44.1 kHz virtual track.
            assert_eq!(preview.position_ms(), 12_731_450.0 * 1000.0 / 44_100.0);
        }
    }
}

#[test]
fn a_preview_restarts_when_the_audio_file_changes_inside_a_set() {
    let a: PreviewKey = (3, "a.mp3".into());
    let b: PreviewKey = (3, "b.mp3".into());
    assert!(!preview_needs_restart(Some(&a), &a, false));
    assert!(preview_needs_restart(Some(&a), &b, false), "same set, other song");
    assert!(preview_needs_restart(None, &a, false));
    assert!(preview_needs_restart(Some(&a), &a, true), "set changed");
}

/// lazer: SongSelect.cs `updateDebounce` (150 ms, 300 ms with a key held) then `Beatmap.Value = ...` -> MusicController.cs `changeBeatmap`
/// (read in source): the lazer path adds no rest of its own; the stable menu keeps its delay.
#[test]
fn lazer_preview_starts_without_a_second_rest() {
    assert_eq!(preview_rest(true, PREVIEW_DELAY), Duration::ZERO);
    assert_eq!(preview_rest(false, PREVIEW_DELAY), Duration::from_millis(150));
    assert_eq!(osu_lazer::song_select::screen::SELECTION_DEBOUNCE, 150.0);
}

/// A library of one map, a saved score for it, and the menu on song select.
pub(super) struct Fixture {
    _dir: tempfile::TempDir,
    pub(super) lib: Arc<Library>,
    md5: String,
    // Held for the fixture's life: the score store and the live settings are process-wide, so tests using a
    // fixture must not run beside a sibling that imports/clears scores or switches the presentation.
    _lock: std::sync::MutexGuard<'static, ()>,
}

fn track_library(audio: &str, length_ms: f64) -> (tempfile::TempDir, Arc<Library>, String) {
    let dir = tempfile::tempdir().unwrap();
    let map = include_bytes!("../../../../reference/maps/long_hard.osu");
    let md5 = osu_core::golden::md5_hex(map);
    let folder = dir.path().join("a").join("aa");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("aa"), map).unwrap();
    let index = dir.path().join("index.json");
    let library = serde_json::json!({
        "schema": 1, "files_root": dir.path(), "sets": [{
            "title": "Esc test", "artist": "Tester", "creator": "Tester", "files": {},
            "difficulties": [{"difficulty_name": "Normal", "md5": md5, "osu_sha256": "aa",
                "audio_file": audio, "background_file": "", "length_ms": length_ms, "bpm": 120.0}]
        }]
    });
    std::fs::write(&index, library.to_string()).unwrap();
    let lib = Arc::new(Library::open_with_cache(Some(&index), dir.path(), None).unwrap());
    (dir, lib, md5)
}

/// A library of sets with the given online ids (the beatmap listing presents a set by its online id):
/// set `i` is titled "Set i" with difficulties Normal/Insane.
pub(super) fn present_library(online_ids: &[Option<u64>]) -> (tempfile::TempDir, Arc<Library>) {
    let dir = tempfile::tempdir().unwrap();
    let hash = "a".repeat(64);
    let diff = |name: &str, md5: &str| {
        serde_json::json!({
            "difficulty_name": name, "md5": md5, "osu_sha256": hash, "audio_file": "a.mp3", "background_file": "",
            "length_ms": 90000.0, "bpm": 180.0, "star_rating": 5.0,
            "approach_rate": 9.0, "circle_size": 4.0, "overall_difficulty": 8.0, "drain_rate": 5.0,
        })
    };
    let sets: Vec<_> = online_ids.iter().enumerate().map(|(i, id)| {
        serde_json::json!({
            "online_id": id, "title": format!("Set {i}"), "artist": "A", "creator": "C", "files": {},
            "difficulties": [diff("Normal", &format!("md5-{i}-a")), diff("Insane", &format!("md5-{i}-b"))],
        })
    }).collect();
    let index = serde_json::json!({ "schema": 1, "files_root": dir.path(), "collections": [], "sets": sets });
    let path = dir.path().join("index.json");
    std::fs::write(&path, index.to_string()).unwrap();
    let lib = Library::open_with_cache(Some(&path), dir.path(), None).unwrap();
    (dir, Arc::new(lib))
}

pub(super) fn menu_inputs(lib: &Arc<Library>) -> (Args, StableMenu) {
    (crate::args::parse(std::iter::empty()).unwrap(), StableMenu::new(Arc::clone(lib)))
}

pub(super) fn fixture() -> Fixture {
    let lock = crate::scores::test_lock();
    let (dir, lib, md5) = track_library("audio.mp3", 20000.0);
    crate::scores::import_lazer(vec![crate::scores::tests::sample(&md5, 1_000_000, 1, true)]);
    Fixture { _dir: dir, lib, md5, _lock: lock }
}

#[test]
fn the_intro_keeps_its_own_track_until_the_first_visible_frame() {
    use osu_lazer::main_menu::intro_any::IntroKind;
    let _lock = crate::scores::test_lock();
    let old = crate::settings::current();
    let (dir, lib, _) = track_library("virtual", 400_000.0);
    let osz = dir.path().join("theme.osz");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&osz).unwrap());
    z.start_file("theme.osu", zip::write::SimpleFileOptions::default()).unwrap();
    std::io::Write::write_all(&mut z, include_bytes!("../../../../reference/maps/linear.osu")).unwrap();
    z.finish().unwrap();
    let theme = lib.themed_from_osz(IntroKind::Triangles.beatmap_hash(), &osz, &dir.path().join("theme")).unwrap();
    let (_empty_dir, empty) = present_library(&[]);
    let fallback = empty.themed_from_osz(IntroKind::Triangles.beatmap_hash(), &osz, &dir.path().join("empty")).unwrap();
    let normal = DifficultyRef { set: osu_library::SetId(0), index: 0 };
    for (lib, fast, use_theme, mut expected) in [(&lib, false, true, theme), (&lib, true, true, theme),
                                            (&empty, false, false, fallback), (&lib, false, false, normal)] {
        crate::settings::update_live(|s| {
            s.presentation = crate::settings::Presentation::Lazer;
            // Welcome starts non-themed previews immediately, 2.6 seconds before PreviewTime.
            s.intro_sequence = if expected == normal { 1 } else { 2 };
            s.menu_voice = false;
            s.menu_music = use_theme;
            s.fast_mode = fast;
        });
        let (mut args, mut list) = menu_inputs(lib);
        args.preview_delay = Some(Duration::ZERO);
        let (audio, mut device) = AudioEngine::new_fake(Default::default(), Default::default());
        let audio = Rc::new(audio);
        let mut kit = Kit::default();
        kit.audio = Some(audio.clone());
        let mut menu = MenuApp::new(lib, &mut list, args.mods, &args, None, Some(audio.clone()), None);
        let r = pollster::block_on(Renderer::new_offscreen(640, 360, Default::default())).unwrap();
        menu.attach_headless(r, &mut kit);
        assert_ne!(menu.list.menu.selection(), Some(theme));
        assert_eq!(menu.preview.requested, Some(expected), "wrong intro track (fast={fast})");
        menu.set_occluded(true);
        menu.frame();
        menu.frame();
        assert!(!menu.first_frame_noted && !audio.is_playing());
        if fast {
            let (_tmp, refreshed) = present_library(&[]);
            let other = refreshed.themed_from_osz(IntroKind::Welcome.beatmap_hash(), &osz, &dir.path().join("other")).unwrap();
            menu.swap_library(Arc::clone(&refreshed), osu_menu::PreparedModel::new(&refreshed));
            expected = menu.preview.requested.unwrap();
            assert_ne!(expected, other, "the scan must keep the chosen theme, not its old slot");
        }
        menu.set_occluded(false);
        menu.frame();
        assert!(menu.first_frame_noted);
        let deadline = Instant::now() + Duration::from_secs(10);
        while menu.preview.playing.is_none() {
            menu.frame();
            assert!(Instant::now() < deadline, "intro music never started");
            std::thread::yield_now();
        }
        assert_eq!(menu.preview.playing, Some(menu.preview.key_of(expected)));
        let start = if expected == normal { 288_695.0 - INTRO_TRACK_LEAD_MS } else { 0.0 };
        assert!((menu.preview.position_ms() - start).abs() < 0.025, "wrong preview point");
        assert_eq!(menu.beat_of, Some(expected));
        device.step();
        assert!(audio.is_playing());
    }
    crate::settings::update_live(|s| *s = old);
}

#[test]
fn music_keys_restart_at_song_zero_and_a_pending_pause_survives_install() {
    use winit::keyboard::KeyCode::*;
    let (_dir, lib, _) = track_library("virtual", 400_000.0);
    let (args, mut list) = menu_inputs(&lib);
    let (audio, mut device) = AudioEngine::new_fake(Default::default(), Default::default());
    let audio = Rc::new(audio);
    let mut menu = MenuApp::new(&lib, &mut list, args.mods, &args, None, Some(audio.clone()), None);
    let d = DifficultyRef { set: osu_library::SetId(0), index: 0 };
    let install = |m: &mut MenuApp, expected: f64| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while (m.preview.segment_ms - expected).abs() > 0.1 {
            m.preview.start_wanted();
            m.preview.install_finished();
            assert!(Instant::now() < deadline, "preview did not load");
            std::thread::yield_now();
        }
    };
    assert!(!menu.music_shortcut(F1, false) && !menu.music_shortcut(F3, false));
    menu.preview.selected_lazer(d, true);
    assert!(menu.music_shortcut(F3, true));
    install(&mut menu, 401_000.0 - 288_695.0);
    assert!(!audio.is_playing());
    // 288695 ms at 44.1 kHz is frame 12731449.5. The virtual track rounds up.
    assert_eq!((menu.preview.position_ms() * 44.1).round() as u64, 12_731_450);
    assert!(menu.music_shortcut(MediaTrackPrevious, false));
    install(&mut menu, 401_000.0);
    assert_eq!(menu.preview.position_ms(), 0.0);
    assert!(!audio.is_playing());
    assert!(menu.music_shortcut(MediaPlayPause, false));
    device.step();
    assert!(audio.is_playing());
    audio.seek(8000.0);
    assert!(menu.music_shortcut(F1, true));
    assert!(menu.preview.position_ms() < 5000.0);
    assert!(menu.music_shortcut(F5, true));
    assert_eq!(menu.list.menu.selection(), Some(d));
}

pub(super) fn menu_on_song_select<'a>(lib: &'a Arc<Library>, list: &'a mut StableMenu, args: &'a crate::args::Args) -> MenuApp<'a, 'a> {
    let mut menu = MenuApp::new(lib, list, args.mods, args, None, None, None);
    let assets = crate::skin::asset_dir().unwrap();
    menu.lazer = Some(lazer_select::LazerSelect::new(Arc::clone(lib), osu_render::FontStore::new(100.0), assets, [1280.0, 720.0]));
    let renderer = pollster::block_on(osu_render::Renderer::new_offscreen(1280, 720, Default::default())).unwrap();
    menu.renderer = Some(renderer);
    menu.screens.song_select_ready().unwrap();
    menu
}

/// What the window owner does with a play that ends: the flow decides, and a `Results` build shows the score.
/// `Some(end)` ends the play so; the returned build is what `Game::settle` would act on.
pub(super) fn play_ends(menu: &mut MenuApp, fx: &Fixture, end: crate::app::PlayEnd, launch: &Launch) -> Build {
    let results = end == crate::app::PlayEnd::Results;
    let built = menu.screens.play_ended(crate::screen_flow::PlayEnded { end, results, failure: None }).unwrap();
    if let Build::Results(l) = &built {
        let rec = crate::scores::records_for(&fx.md5).remove(0);
        let handoff = ResultsHandoff { misses: Default::default(), recording: None, record: rec, map_bytes: Some(include_bytes!("../../../../reference/maps/long_hard.osu").to_vec().into()), hits: Vec::new(), events: Vec::new(), od: 5.0, auto: launch.auto };
        assert!(menu.show_results(handoff, l.clone()));
    }
    built
}

/// Song select picks the map with the given mods and the loader pushes the play, as `Game` does.
pub(super) fn start_play(menu: &mut MenuApp, fx: &Fixture, auto: bool) -> Launch {
    let difficulty = osu_library::DifficultyRef { set: osu_library::SetId(0), index: 0 };
    let mut options = *menu.list.menu.options();
    options.auto = auto;
    let Ok(Build::Loader(loading)) = menu.screens.play(&osu_menu::PlayRequest { difficulty, options }) else { panic!("a pick asks for the loader") };
    let launch = loading.launch().clone();
    assert_eq!(launch.auto, auto);
    assert!(matches!(menu.screens.loader_ready(loading), Ok(Build::Start)));
    assert_eq!(menu.screens.screen(), Shown::Player);
    let _ = &fx.md5;
    launch
}

#[test]
fn results_applause_uses_the_active_skin_for_b_and_up_and_stops_on_back() {
    use osu_lazer::results::data::ScoreRank;
    let fx = fixture();
    let dir = fx._dir.path();
    let wav = crate::wav_bytes(1, 44100, 16, &[0, 32].repeat(44100));
    std::fs::write(dir.join("applause.wav"), wav).unwrap();
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    let launch = start_play(&mut menu, &fx, false);
    let (audio, mut dev) = AudioEngine::new_fake(Default::default(), Default::default());
    let audio = Rc::new(audio);
    audio.set_volumes(1.0, 1.0, 1.0);
    menu.preview.engine = Some(Rc::clone(&audio));
    menu.skin_override = dir.to_str();
    assert!(matches!(play_ends(&mut menu, &fx, crate::app::PlayEnd::Results, &launch), Build::Results(_)));
    let prep = menu.applause_prep.as_mut().unwrap();
    let prepared = prep.ready.recv_timeout(Duration::from_secs(5)).unwrap().unwrap().unwrap();
    let (tx, rx) = channel();
    tx.send(Some(Some(prepared))).unwrap();
    prep.ready = rx;
    menu.results_action(ResultsAction::Applause(ScoreRank::A));
    let preloaded = menu.applause.as_ref().unwrap().1;
    assert!(menu.applause_prep.is_none());
    let skin = osu_skin::Skin::from_folder(dir, Default::default()).unwrap();
    let custom = crate::beat_sounds::skin_sample_id(&audio, "applause", &[&skin]).unwrap().unwrap();
    assert_eq!(preloaded, custom);
    menu.results_action(ResultsAction::Applause(ScoreRank::C));
    let bundled = menu.lazer.as_mut().unwrap().samples.id_of(&audio, "Results/applause-c").unwrap();
    assert_eq!(menu.applause.as_ref().unwrap().1, bundled);
    assert_ne!(bundled, custom);
    for rank in [ScoreRank::B, ScoreRank::A, ScoreRank::SH, ScoreRank::XH] {
        menu.results_action(ResultsAction::Applause(rank));
        assert_eq!(menu.applause.as_ref().unwrap().1, custom);
    }
    assert!(dev.step().iter().any(|v| *v > 0.1));
    menu.results_action(ResultsAction::Back);
    assert!(menu.applause.is_none());
    assert!(dev.step().iter().all(|v| *v == 0.0));
    menu.results_action(ResultsAction::Applause(ScoreRank::A));
    assert!(menu.applause.is_none(), "an event from the outgoing screen cannot restart it");
    crate::scores::import_lazer(Vec::new());
}

fn frames(menu: &mut MenuApp, n: usize) {
    for _ in 0..n {
        menu.update_flow();
    }
}

/// `run` with a menu whose play is on the screen (for the tests of `app` that need the loader around a play).
pub(crate) fn with_play_on_screen(run: impl FnOnce(&mut MenuApp)) {
    let fx = fixture();
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    start_play(&mut menu, &fx, false);
    run(&mut menu);
    crate::scores::import_lazer(Vec::new());
}

/// Retry on the pause or fail overlay, as `Game::settle` acts on it: the loader comes up while `outgoing` fades out.
pub(crate) fn retry_from_overlay(menu: &mut MenuApp, r: Renderer, kit: &mut Kit, outgoing: crate::frame::OutgoingPlayer) {
    let ended = crate::screen_flow::PlayEnded { end: crate::app::PlayEnd::Retry, results: false, failure: None };
    let Ok(Build::Loader(loading)) = menu.screens.play_ended(ended) else { panic!("retry needs a loader") };
    menu.attach_headless(r, kit);
    menu.start_overlay_exit(Some(outgoing));
    assert!(menu.begin_loader(loading).is_ok(), "the loader builds");
}

/// The loader pushes the play (`Build::Start`), or is left by Back.
pub(crate) fn loader_ends(menu: &mut MenuApp, kit: &mut Kit, push: bool) {
    let ticket = menu.loader.take().expect("the loader is up");
    if push {
        assert!(matches!(menu.screens.loader_ready(ticket), Ok(Build::Start)));
        menu.loader_started();
    } else {
        assert!(matches!(menu.screens.loader_back(ticket), Ok(Build::Cancel)));
        menu.loader_cancelled(kit);
    }
}

/// Song select picks the map again: its loader is up.
pub(crate) fn pick_again(menu: &mut MenuApp) {
    let request = osu_menu::PlayRequest { difficulty: osu_library::DifficultyRef { set: osu_library::SetId(0), index: 0 }, options: *menu.list.menu.options() };
    let Ok(Build::Loader(loading)) = menu.screens.play(&request) else { panic!("a pick asks for the loader") };
    assert!(menu.begin_loader(loading).is_ok(), "the loader builds");
}

#[test]
fn retry_loader_keeps_the_preview_silent_until_back() {
    let fx = fixture();
    crate::settings::update_live(|s| s.presentation = crate::settings::Presentation::Lazer);
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    let launch = start_play(&mut menu, &fx, false);
    let Build::Loader(ticket) = play_ends(&mut menu, &fx, crate::app::PlayEnd::Retry, &launch) else { panic!("retry needs a loader") };
    let (engine, _device) = AudioEngine::new_fake(Default::default(), Default::default());
    let mut kit = Kit::default();
    kit.audio = Some(Rc::new(engine));
    let renderer = menu.renderer.take().unwrap();
    menu.attach_headless(renderer, &mut kit);
    assert!(menu.audio_held(), "the loader still needs UI sounds");
    assert_eq!(menu.preview.requested, None, "Retry must not start the song preview");
    assert_eq!(menu.screens.loader_back(ticket).unwrap(), Build::Cancel);
    menu.loader_cancelled(&mut kit);
    assert_eq!(menu.preview.requested, Some(launch.difficulty), "Back returns to the selected song");
    crate::scores::import_lazer(Vec::new());
}

#[test]
fn retry_offset_control_keeps_timed_hits_across_a_failed_opening() {
    let fx = fixture();
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    let hits = |n| crate::lazer_flow::hit_events(&vec![(1000.0, 5.0); n], &[], 5.0, 1.0);
    let count = |m: &MenuApp| m.last_play.as_ref().map(|(_, _, events)| events.len());
    menu.remember_attempt(&fx.md5, hits(8), true);
    menu.remember_attempt(&fx.md5, Vec::new(), true);
    assert_eq!(count(&menu), Some(8), "the short-play notice remains after missing every object");
    menu.remember_attempt(&fx.md5, hits(50), true);
    menu.remember_attempt(&fx.md5, hits(49), true);
    assert_eq!(count(&menu), Some(50), "an existing calibration graph survives short retries");
    menu.remember_attempt(&fx.md5, hits(55), true);
    assert_eq!(count(&menu), Some(55));
    menu.remember_attempt(&fx.md5, hits(3), false);
    assert_eq!(count(&menu), Some(3), "leaving the loader publishes the latest attempt");
    menu.remember_attempt("other", Vec::new(), true);
    assert_eq!(count(&menu), Some(0), "another map starts without a calibration");
}

#[test]
fn esc_on_results_returns_to_song_select_and_starts_nothing() {
    let fx = fixture();
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    // Autoplay -> the play finishes -> results -> Esc
    let launch = start_play(&mut menu, &fx, true);
    assert!(matches!(play_ends(&mut menu, &fx, crate::app::PlayEnd::Results, &launch), Build::Results(_)));
    assert_eq!(menu.screens.screen(), Shown::Results);
    frames(&mut menu, 3);
    menu.flow_script_word("esc");
    frames(&mut menu, 3);
    assert_eq!(menu.screens.screen(), Shown::SongSelect);
    assert!(menu.exit.is_none(), "Esc on the results asked for {:?}", menu.exit);
    crate::scores::import_lazer(Vec::new());
}

// lazer: SoloSongSelect.cs SoloSongSelect.OnStart, revertMods
#[test]
fn autoplay_shortcut_applies_only_to_the_requested_play_and_keeps_selected_mods() {
    let fx = fixture();
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = MenuApp::new(&fx.lib, &mut list, args.mods, &args, None, None, None);
    menu.screens.song_select_ready().unwrap();
    let mut selected = *menu.list.menu.options();
    selected.hidden = true;
    for (shortcut, auto_mod) in [(true, false), (false, false), (false, true), (false, false)] {
        selected.auto = auto_mod;
        menu.list.menu.set_options(selected);
        menu.lazer_event(HostEvent::Screen(ScreenEvent::Play(0, 0, shortcut)));
        let Some(Build::Loader(loading)) = menu.exit.take() else { panic!("expected loader") };
        let launch = loading.launch().clone();
        assert_eq!(launch.auto, shortcut || auto_mod);
        assert!(launch.mods.hidden);
        assert!(matches!(menu.screens.loader_ready(loading), Ok(Build::Start)));
        assert_eq!(play_ends(&mut menu, &fx, crate::app::PlayEnd::Esc, &launch), Build::Menu);
        assert_eq!(menu.list.menu.options().auto, auto_mod);
        assert!(menu.list.menu.options().hidden);
    }
    crate::scores::import_lazer(Vec::new());
}

#[test]
fn quitting_an_autoplay_play_returns_to_song_select_and_starts_nothing() {
    let fx = fixture();
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    let launch = start_play(&mut menu, &fx, true);
    assert_eq!(play_ends(&mut menu, &fx, crate::app::PlayEnd::Esc, &launch), Build::Menu);
    assert_eq!(menu.screens.screen(), Shown::SongSelect);
    frames(&mut menu, 3);
    assert!(menu.exit.is_none(), "quitting asked for {:?}", menu.exit);
    crate::scores::import_lazer(Vec::new());
}

/// The stable look's main menu: Options asks for the options panel, Play swaps to the Solo row (not song
/// select), Esc there returns to the first row, Solo reaches song select, Esc there goes back to this menu
/// (no Alt+F4), and Exit quits.
#[test]
fn stable_main_menu_buttons_and_esc() {
    let fx = fixture();
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    menu.screens.stable_main_ready().unwrap();
    menu.lazer_menu = None;
    menu.stable_main.open_now(std::time::Instant::now());
    assert!(menu.stable_main_on());
    let v = crate::screens::View::new(1280.0, 720.0);
    let centre = |b: crate::stable_main::MainButton| {
        let r = crate::stable_main::button_rect_at(&v, b, 1.0, false);
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    };
    let sub_centre = |b: crate::stable_main::SubButton| {
        let r = crate::stable_main::sub_button_rect_at(&v, b, 1.0, false);
        (r.x + r.w / 2.0, r.y + r.h / 2.0)
    };
    let (x, y) = centre(crate::stable_main::MainButton::Options);
    menu.stable_main_click_at(x, y);
    assert!(matches!(menu.want_options, Some(OptionsTarget::Default)), "Options asks for the options panel");
    // Play swaps the rows; song select is Solo's click, after the swap has settled.
    let (x, y) = centre(crate::stable_main::MainButton::Play);
    menu.stable_main_click_at(x, y);
    assert_eq!(menu.screens.screen(), Shown::MainMenu, "Play stays on the main menu (the Solo row)");
    assert_eq!(menu.stable_main.row(), crate::stable_main::MenuRow::Play, "Play opens the Solo row");
    // Esc returns to the first row, as Back does.
    menu.stable_main_escape_key();
    assert_eq!(menu.stable_main.row(), crate::stable_main::MenuRow::Main, "Esc goes back to the first row");
    assert_eq!(menu.screens.screen(), Shown::MainMenu, "still on the main menu");
    // Play again, let the measured 170 ms swap settle, then the greyed Multi does nothing and Solo selects.
    let (x, y) = centre(crate::stable_main::MainButton::Play);
    menu.stable_main_click_at(x, y);
    std::thread::sleep(std::time::Duration::from_millis(crate::stable_main::ROW_SWAP_MS as u64 + 50));
    let (x, y) = sub_centre(crate::stable_main::SubButton::Multi);
    menu.stable_main_click_at(x, y);
    assert_eq!(menu.screens.screen(), Shown::MainMenu, "the greyed Multi does nothing");
    assert_eq!(menu.stable_main.row(), crate::stable_main::MenuRow::Play, "still on the Solo row");
    let (x, y) = sub_centre(crate::stable_main::SubButton::Solo);
    menu.stable_main_click_at(x, y);
    assert_eq!(menu.screens.screen(), Shown::SongSelect, "Solo reaches song select");
    assert_eq!(menu.stable_main.row(), crate::stable_main::MenuRow::Main, "Solo leaves the first row up for the return");
    menu.dispatch(osu_menu::Event::Key(osu_menu::Key::Escape));
    assert_eq!(menu.screens.screen(), Shown::MainMenu, "Esc goes back to the stable main menu");
    assert_eq!(menu.exit, Some(Build::MainMenu));
    assert!(menu.screens.notice.is_none(), "no Alt+F4 hint, got {:?}", menu.screens.notice.map(|n| n.text));
    menu.exit = None;
    // Solo started the swap back to the first row; in the game song select has long settled it by the return.
    std::thread::sleep(std::time::Duration::from_millis(crate::stable_main::ROW_SWAP_MS as u64 + 50));
    let (x, y) = centre(crate::stable_main::MainButton::Exit);
    menu.stable_main_click_at(x, y);
    assert_eq!(menu.exit, Some(Build::Quit), "Exit quits");
    crate::scores::import_lazer(Vec::new());
}

// lazer: BeatmapLeaderboardWedge.cs BeatmapLeaderboardWedge.RefetchScores
#[test]
fn leaderboard_rows_first_appear_when_entering_song_select() {
    let fx = fixture();
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    let assets = crate::skin::asset_dir().unwrap();
    menu.lazer_menu = Some(lazer_menu::LazerMenu::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0]));
    menu.screens.main_menu_ready().unwrap();
    let selected = menu.list.menu.selection().unwrap();
    menu.sync_scores();
    assert_eq!(menu.scores_seen.0, None, "the preloaded screen cannot consume the row fade");
    menu.enter_select();
    menu.sync_scores();
    assert_eq!(menu.scores_seen.0, Some(selected));
}

/// Switching the presentation Lazer -> Stable -> Lazer in Settings: Stable shows its main menu, and switching
/// back restores lazer's main menu exactly (the flow's MainMenu is lazer's again, `stable_main` is cleared, and
/// a pick goes through lazer's loader path, not the stable one).
#[test]
fn switching_lazer_stable_lazer_restores_lazers_main_menu() {
    let fx = fixture();
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    let assets = crate::skin::asset_dir().unwrap();
    menu.lazer_menu = Some(lazer_menu::LazerMenu::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0]));
    menu.screens.main_menu_ready().unwrap();
    assert!(menu.main_active(), "lazer's main menu is on show");
    crate::settings::update_live(|s| s.presentation = crate::settings::Presentation::Stable);
    menu.ensure_lazer();
    assert!(menu.screens.stable_main(), "the stable main menu exists under Stable");
    assert!(menu.stable_main_on(), "the stable main menu shows under Stable");
    crate::settings::update_live(|s| s.presentation = crate::settings::Presentation::Lazer);
    menu.ensure_lazer();
    assert!(!menu.screens.stable_main(), "switching back clears stable_main");
    assert_eq!(menu.screens.screen(), Shown::MainMenu);
    assert!(menu.lazer_menu.as_ref().unwrap().allows_track_control());
    assert!(menu.main_active(), "lazer's main menu is restored, not the song select under a MainMenu flow");
    menu.screens.enter_song_select().unwrap();
    let difficulty = osu_library::DifficultyRef { set: osu_library::SetId(0), index: 0 };
    let req = osu_menu::PlayRequest { difficulty, options: *menu.list.menu.options() };
    if let Ok(Build::Loader(loading)) = menu.screens.play(&req) {
        let _ = menu.begin_loader(loading);
    }
    assert!(menu.stable_loader.is_none(), "no stable loader under Lazer");
    crate::scores::import_lazer(Vec::new());
}

/// Switching to Stable from lazer's song select: the stable main menu becomes reachable (the flag is set
/// without leaving song select), so Esc goes back to it instead of the quit hint.
#[test]
fn switching_to_stable_from_song_select_makes_its_main_menu_reachable() {
    let fx = fixture();
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    assert_eq!(menu.screens.screen(), Shown::SongSelect);
    crate::settings::update_live(|s| s.presentation = crate::settings::Presentation::Stable);
    menu.ensure_lazer();
    assert!(menu.screens.stable_main(), "stable_main is created whenever Stable becomes active");
    assert_eq!(menu.screens.screen(), Shown::SongSelect, "the player stays on the song select they switched from");
    menu.dispatch(osu_menu::Event::Key(osu_menu::Key::Escape));
    assert_eq!(menu.screens.screen(), Shown::MainMenu, "Esc goes back to the stable main menu");
    assert_eq!(menu.exit, Some(Build::MainMenu));
    assert!(menu.screens.notice.is_none(), "no quit hint, got {:?}", menu.screens.notice.map(|n| n.text));
    crate::settings::update_live(|s| s.presentation = crate::settings::Presentation::Lazer);
    crate::scores::import_lazer(Vec::new());
}

#[test]
fn stable_loader_asks_for_the_load_then_hands_over() {
    let fx = fixture();
    let previous = crate::settings::fast_mode();
    for fast in [false, true] {
        let (args, mut list) = menu_inputs(&fx.lib);
        crate::settings::update_live(|s| s.fast_mode = fast);
        let mut menu = MenuApp::new(&fx.lib, &mut list, args.mods, &args, None, None, None);
        menu.screens.stable_main_ready().unwrap();
        if !fast { menu.stable_main.open_now(Instant::now()); }
        menu.stable_main_enter_key();
        menu.stable_main_enter_key();
        assert_eq!(menu.screens.screen(), Shown::SongSelect);
        let difficulty = osu_library::DifficultyRef { set: osu_library::SetId(0), index: 0 };
        let req = osu_menu::PlayRequest { difficulty, options: *menu.list.menu.options() };
        let Ok(Build::Loader(loading)) = menu.screens.play(&req) else { panic!("a pick asks for the loader") };
        assert!(menu.begin_loader(loading).is_ok(), "the stable loader builds");
        assert!(menu.stable_loader.is_some());
        menu.update_flow();
        assert!(matches!(menu.exit.take(), Some(Build::Load(_))), "the first loader frame asks for the load");
        menu.update_flow();
        assert!(menu.exit.is_none(), "the load is asked for once, got {:?}", menu.exit);
        if !fast {
            menu.stable_loader = Some(crate::stable_main::StableLoader::new(Instant::now() - std::time::Duration::from_secs(5), "Title".into(), false));
        }
        menu.player_loaded();
        menu.update_flow();
        assert_eq!(menu.exit, Some(Build::Start), "the loaded loader pushes the play");
        assert_eq!(menu.screens.screen(), Shown::Player);
    }
    crate::settings::update_live(|s| s.fast_mode = previous);
    crate::scores::import_lazer(Vec::new());
}

/// Stable's screen fade: when the fade-in begins the panels' wipe-in begins with them (offset a full
/// wipe distance out, decaying as the list ticks), and the fade drops itself when it is done.
#[test]
fn the_stable_fade_begins_the_wipe_in_at_the_fade_in() {
    let fx = fixture();
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    crate::settings::update_live(|s| s.presentation = crate::settings::Presentation::Stable);
    let now = Instant::now();
    // Half-way through a menu -> song select fade: still the black hold, no wipe yet.
    menu.stable_fade = Some(crate::app::stable_transition::StableFade::to_select(now - Duration::from_millis(300)));
    menu.tick_stable_fade();
    assert_eq!(menu.list.menu.wipe.offset(), 0.0, "no wipe during the black hold");
    // At the fade-in the wipe begins, a full measured wipe distance out.
    menu.stable_fade = Some(crate::app::stable_transition::StableFade::to_select(now - Duration::from_millis(500)));
    menu.tick_stable_fade();
    assert!((menu.list.menu.wipe.offset() - 900.0).abs() < 1.0, "got {}", menu.list.menu.wipe.offset());
    // One wipe time constant (300 ms) of list ticks: 900 / e design px out (two steps: `update` clamps dt).
    menu.list.menu.update(0.15);
    menu.list.menu.update(0.15);
    let v = menu.list.menu.wipe.offset();
    assert!((v - 900.0 / std::f32::consts::E).abs() < 2.0, "after 300 ms: {v}");
    // A fade past its end clears itself on the next tick.
    menu.stable_fade = Some(crate::app::stable_transition::StableFade::to_select(now - Duration::from_millis(2_000)));
    menu.tick_stable_fade();
    assert!(menu.stable_fade.is_none(), "the finished fade drops itself");
    crate::settings::update_live(|s| s.presentation = crate::settings::Presentation::Lazer);
    crate::scores::import_lazer(Vec::new());
}

#[test]
fn scripted_pointers_use_client_pixels_and_ignore_invalid_positions() {
    let size = (1280, 720);
    assert_eq!(script_position("0.25;0.75", size), Some(winit::dpi::PhysicalPosition::new(320.0, 540.0)));
    for malformed in ["", "0.5", "0;bad", "NaN;1", "0;inf"] {
        assert_eq!(script_position(malformed, size), None);
    }
}

#[test]
fn watch_replay_in_the_score_menu_opens_the_loader_directly() {
    use osu_lazer::song_select::details::{DetailsEvent, LeaderboardScore, ScoreMenuAction};
    let fx = fixture();
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = MenuApp::new(&fx.lib, &mut list, args.mods, &args, None, None, None);
    menu.screens.song_select_ready().unwrap();
    let rec = crate::scores::tests::sample(&fx.md5, 1_000_000, 1, true);
    let path = fx._dir.path().join("local.osr");
    std::fs::write(&path, crate::replays::osr_of(&rec, &[], 14).encode().unwrap()).unwrap();
    crate::replays::register_lazer([((fx.md5.clone(), rec.date_ms), path.clone())].into());
    let row = LeaderboardScore {
        id: ScoreId { md5: fx.md5.as_str().into(), date_ms: rec.date_ms },
        rank: rec.rank, name: "Guest".into(), score: rec.score, combo: rec.max_combo,
        accuracy: rec.accuracy, mods: rec.mods.concat(), misses: rec.miss, has_replay: true,
    };
    menu.lazer_event(HostEvent::Details(DetailsEvent::ScoreMenu(ScoreMenuAction::WatchReplay, row)));
    crate::replays::register_lazer(Default::default());
    crate::scores::import_lazer(Vec::new());
    let Some(Build::Loader(ticket)) = menu.exit else { panic!("expected replay loader") };
    assert_eq!(ticket.launch().replay.as_deref(), Some(path.as_path()));
    assert_eq!(ticket.launch().rate, 1.5);
    assert!(!ticket.launch().auto);
    assert!(menu.flow.results.is_none());
}

/// Watching the saved replay from the results: Esc on the replay's results and Quit from its pause both land on song select.
// lazer: ReplayPlayer exits to the PlayerLoader (ValidForResume false), which exits to song select; ResultsScreen.OnBackButton exits to song select
#[test]
fn watching_a_replay_from_results_returns_to_song_select_both_ways() {
    let fx = fixture();
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    for end in [crate::app::PlayEnd::Results, crate::app::PlayEnd::Esc] {
        let launch = start_play(&mut menu, &fx, false);
        assert!(matches!(play_ends(&mut menu, &fx, crate::app::PlayEnd::Results, &launch), Build::Results(_)));
        frames(&mut menu, 3);
        // the replay button: the same map through the loader with the file as the input
        let replay = Launch { replay: Some(std::path::PathBuf::from("score.osr")), ..launch.clone() };
        let Ok(Build::Loader(loading)) = menu.screens.watch_replay(replay.clone()) else { panic!("watching a replay asks for the loader") };
        assert!(matches!(menu.screens.loader_ready(loading), Ok(Build::Start)));
        let built = play_ends(&mut menu, &fx, end, &replay);
        if end == crate::app::PlayEnd::Results {
            assert!(matches!(built, Build::Results(_)));
            frames(&mut menu, 3);
            menu.flow_script_word("esc");
            frames(&mut menu, 3);
        } else {
            assert_eq!(built, Build::Menu);
        }
        assert_eq!(menu.screens.screen(), Shown::SongSelect, "after {end:?}");
        assert!(menu.exit.is_none(), "after {end:?} the menu asked for {:?}", menu.exit);
    }
    crate::scores::import_lazer(Vec::new());
}



/// The settings panel and the toolbar are once-only builds (tens of ms): they must be built at attach,
/// before the first frame, never on a presented frame (an idle Lazer main menu showed one 68-110 ms frame
/// from the settings build landing in `paint_host`). Guard: after `attach`, with no frame run yet, both exist.
#[test]
fn attach_builds_the_settings_panel_and_toolbar_before_the_first_frame() {
    let fx = fixture();
    // The Lazer presentation is this check's precondition (the toolbar is not wanted under Stable, and
    // `ensure_lazer` then builds no lazer menu for it to hang on). Pin it instead of inheriting whatever a
    // sibling test or an `OSU_RS_SETTINGS` file left live; `fixture`'s lock keeps it pinned for the test.
    crate::settings::update_live(|s| s.presentation = crate::settings::Presentation::Lazer);
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = MenuApp::new(&fx.lib, &mut list, args.mods, &args, None, None, None);
    crate::lazer_settings::warm_up();
    // Wait on the warmed-assets thread's own completion (the ready signal `assets_ready` reads), not on a
    // wall-clock budget: the old 10 s deadline failed on a loaded CI machine while the thread was still
    // legitimately loading. The 120 s outer limit only guards a hang (a thread that never finishes).
    let deadline = Instant::now() + Duration::from_secs(120);
    while !crate::lazer_settings::assets_ready() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(crate::lazer_settings::assets_ready(), "the warmed settings assets never became ready");
    menu.prebuild_lazer([1280.0, 720.0]);
    let renderer = pollster::block_on(osu_render::Renderer::new_offscreen(1280, 720, Default::default())).unwrap();
    let mut kit = Kit::default();
    menu.attach_headless(renderer, &mut kit);
    assert!(
        crate::hub::with(|h| h.lazer_options.is_some()),
        "the settings panel must be built at attach, before any frame"
    );
    assert!(
        crate::hub::with(|h| h.lazer_toolbar.is_some()),
        "the toolbar must be built at attach, before any frame (presentation Lazer: {}, lazer screens built: {}, main menu built: {}, screen MainMenu: {})",
        crate::settings::presentation() == crate::settings::Presentation::Lazer,
        menu.lazer.is_some(),
        menu.lazer_menu.is_some(),
        menu.screens.screen() == Shown::MainMenu
    );
}


fn plays(menu: &MenuApp, name: &str) -> usize {
    menu.cues.iter().filter(|c| c.as_str() == name).count()
}

/// lazer: OsuScreen.OnExiting (`UI/screen-back`) for song select left by Back, the results screen left by Back, and a play left by Back;
/// SoloSongSelect.OnStart (`SongSelect/confirm-selection`) for a map started from song select. No oracle trace has these screens' exits,
/// so the test checks the count and the moment: STRONG, not PROVEN.
#[test]
fn leaving_by_back_and_starting_a_map_play_lazers_sounds_once() {
    use osu_lazer::report::{CONFIRM_SELECTION, SCREEN_BACK};
    let fx = fixture();
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    let assets = crate::skin::asset_dir().unwrap();
    menu.lazer_menu = Some(LazerMenu::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0]));

    // Enter on the selected map: the confirm sound, and the loader is asked for
    menu.lazer_event(HostEvent::Screen(ScreenEvent::Play(0, 0, false)));
    assert_eq!(plays(&menu, CONFIRM_SELECTION), 1, "{:?}", menu.cues);
    let Some(Build::Loader(loading)) = menu.exit.take() else { panic!("the pick asks for the loader") };
    assert_eq!(plays(&menu, SCREEN_BACK), 0, "starting a map is not a Back");
    let _ = menu.screens.loader_back(loading).unwrap();

    // the play ends into the results: no exit sound (`ValidForResume = false`)
    let launch = start_play(&mut menu, &fx, true);
    assert!(matches!(play_ends(&mut menu, &fx, crate::app::PlayEnd::Results, &launch), Build::Results(_)));
    frames(&mut menu, 3);
    assert_eq!(plays(&menu, SCREEN_BACK), 0, "a play that ends into the results is not a Back");

    // Esc on the results: one exit sound
    menu.flow_script_word("esc");
    frames(&mut menu, 3);
    assert_eq!(menu.screens.screen(), Shown::SongSelect);
    assert_eq!(plays(&menu, SCREEN_BACK), 1, "{:?}", menu.cues);

    // Back on song select: one more, and the main menu returns
    menu.lazer_event(HostEvent::Footer(FooterEvent::Back));
    assert_eq!(plays(&menu, SCREEN_BACK), 2, "{:?}", menu.cues);
    assert_eq!(menu.screens.screen(), Shown::MainMenu);
    assert_eq!(plays(&menu, CONFIRM_SELECTION), 1);

    // a play left by Back (the window owner calls this for `PlayEnd::Esc` without a failure)
    menu.play_left_by_back();
    assert_eq!(plays(&menu, SCREEN_BACK), 3);
    crate::scores::import_lazer(Vec::new());
}

/// Item 2: closing the window (X / Alt+F4) in the Lazer presentation on song select does not
/// quit at once: it goes back to the main menu and asks for exit confirmation there; a second
/// close request while the dialog is up presses its Ok button and the goodbye ends in a quit.
// lazer: OsuGame.AttemptExit (`PerformFromScreen(menu => menu.Exit(), MainMenu)`),
// MainMenu.OnExiting (the confirm dialog, or its Ok button when it is already open)
#[test]
fn closing_the_window_on_song_select_asks_for_exit_confirmation_instead_of_quitting() {
    crate::settings::update_live(|s| {
        s.presentation = crate::settings::Presentation::Lazer;
        s.menu_voice = false;
    });
    let fx = fixture();
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    let assets = crate::skin::asset_dir().unwrap();
    menu.lazer_menu = Some(LazerMenu::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0]));
    menu.lazer_menu.as_mut().unwrap().skip_intro();
    menu.lazer_menu.as_mut().unwrap().set_manual_clock(0.0);
    assert_eq!(menu.screens.screen(), Shown::SongSelect);

    menu.window_event(WindowEvent::CloseRequested);
    assert!(menu.exit.is_none(), "the first close must not quit at once: {:?}", menu.exit);
    assert_eq!(menu.screens.screen(), Shown::MainMenu, "closing on song select returns to the main menu first");

    for _ in 0..5 {
        menu.update_main();
    }
    assert!(menu.exit.is_none(), "the open confirm dialog must not quit yet: {:?}", menu.exit);

    menu.window_event(WindowEvent::CloseRequested);
    assert!(menu.exit.is_none(), "the second close presses Ok; the goodbye still runs: {:?}", menu.exit);

    let mut t = 0.0;
    for _ in 0..100 {
        if menu.exit.is_some() {
            break;
        }
        t += 100.0;
        if let Some(m) = menu.lazer_menu.as_mut() {
            m.set_manual_clock(t);
        }
        menu.update_main();
    }
    assert_eq!(menu.exit, Some(Build::Quit), "after the goodbye the confirmed exit quits");
    crate::scores::import_lazer(Vec::new());
}

/// Item 2, the other side: without the lazer main menu (the stable presentation) a window
/// close still quits at once, as today.
#[test]
fn closing_the_window_without_the_lazer_main_menu_still_quits_at_once() {
    let fx = fixture();
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    assert!(menu.lazer_menu.is_none());
    menu.window_event(WindowEvent::CloseRequested);
    assert_eq!(menu.exit, Some(Build::Quit));
    crate::scores::import_lazer(Vec::new());
}

/// The beatmap offset changed on the loader is saved at once (lazer:
/// `BeatmapOffsetControl.currentChanged` writes `BeatmapInfo.UserSettings.Offset` through
/// `writeOffsetToBeatmap`), so leaving the loader by Back keeps it.
#[test]
fn an_offset_changed_on_the_loader_survives_back() {
    let fx = fixture();
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    let store_path = fx._dir.path().join("osu-rs").join("beatmap-offsets.json");
    menu.offset_store = crate::offsets::OffsetStore::open(Some(store_path.clone()));
    let difficulty = osu_library::DifficultyRef { set: osu_library::SetId(0), index: 0 };
    let options = *menu.list.menu.options();
    let Ok(Build::Loader(loading)) = menu.screens.play(&osu_menu::PlayRequest { difficulty, options }) else { panic!("a pick asks for the loader") };
    menu.loader = Some(loading);
    menu.loader_md5 = fx.md5.clone();
    menu.loader_action(LoaderAction::Offset(7.5));
    menu.loader_cancelled(&mut crate::app::Kit::default());
    assert_eq!(crate::offsets::OffsetStore::open(Some(store_path)).get(&fx.md5), Some(7.5), "Back kept the offset changed on the loader");
    crate::scores::import_lazer(Vec::new());
}

/// The bytes read at the pick are handed to that difficulty's load once, and never to another difficulty
/// (nor twice): a stale hand-over would load the wrong map.
#[test]
fn loader_bytes_are_taken_once_for_their_own_difficulty() {
    let (_dir, lib) = lazer_select::tests::two_difficulty_library();
    let (args, mut list) = menu_inputs(&lib);
    let mut menu = MenuApp::new(&lib, &mut list, args.mods, &args, None, None, None);
    let n = DifficultyRef { set: osu_library::SetId(0), index: 0 };
    let h = DifficultyRef { set: osu_library::SetId(0), index: 1 };
    menu.loader_osu = Some((n, vec![1, 2, 3]));
    assert_eq!(menu.take_loader_osu(h), None, "another difficulty's bytes are not served");
    assert_eq!(menu.take_loader_osu(n), None, "and they were dropped with that ask, not kept");
    menu.loader_osu = Some((n, vec![4, 5]));
    assert_eq!(menu.take_loader_osu(n), Some(vec![4, 5]));
    assert_eq!(menu.take_loader_osu(n), None, "taken once");
}

/// A library swap without a preparation clears the one stored for the old library (it must never be paired
/// with the new one); a swap bringing one stores it for the first build while no lazer screen exists yet.
#[test]
fn a_swap_replaces_or_clears_the_stored_preparation() {
    let (_dir, lib) = lazer_select::tests::two_difficulty_library();
    let (args, mut list) = menu_inputs(&lib);
    let mut menu = MenuApp::new(&lib, &mut list, args.mods, &args, None, None, None);
    let prep = crate::lazer_select::PreparedSelect::prepare(&lib);
    menu.set_prepared_select(Some(prep));
    assert!(menu.prepared_select.is_some());
    menu.swap_library(Arc::clone(&lib), osu_menu::PreparedModel::new(&lib));
    assert!(menu.prepared_select.is_none(), "the unprepared swap clears the old library's preparation");
    let prep = crate::lazer_select::PreparedSelect::prepare(&lib);
    menu.swap_library_prepared(Arc::clone(&lib), osu_menu::PreparedModel::new(&lib), Some(prep));
    assert!(menu.prepared_select.is_some(), "the prepared swap stores its preparation for the first build");
}

/// The beatmap listing's "go to the beatmap" from the main menu (the listing also opens there): song
/// select opens with the presented set's first difficulty selected, on both lists.
#[test]
fn presenting_a_set_from_the_main_menu_opens_song_select_on_it() {
    let _fx = fixture();
    crate::settings::update_live(|s| s.presentation = crate::settings::Presentation::Lazer);
    let (_dir, lib) = present_library(&[Some(111), Some(4242)]);
    let (args, mut list) = menu_inputs(&lib);
    let mut menu = menu_on_song_select(&lib, &mut list, &args);
    let assets = crate::skin::asset_dir().unwrap();
    menu.lazer_menu = Some(LazerMenu::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0]));
    menu.screens.main_menu_ready().unwrap();
    assert_eq!(menu.screens.screen(), Shown::MainMenu);
    menu.present_set(4242);
    let target = DifficultyRef { set: osu_library::SetId(1), index: 0 };
    assert_eq!(menu.screens.screen(), Shown::SongSelect, "presenting lands on song select");
    assert_eq!(menu.list.menu.selection(), Some(target));
    assert_eq!(menu.lazer.as_ref().unwrap().host.screen.selected, Some((1, 0)));
    assert_eq!(menu.pending_present, None);
    crate::scores::import_lazer(Vec::new());
}

/// Presenting a set the library does not have yet (the reopen its import started is still running): the
/// request waits instead of being lost, and the swap that brings the set applies it.
#[test]
fn presenting_a_set_a_pending_library_refresh_brings_selects_it_on_the_swap() {
    let _fx = fixture();
    crate::settings::update_live(|s| s.presentation = crate::settings::Presentation::Lazer);
    let (_dir, lib) = present_library(&[Some(111)]);
    let (args, mut list) = menu_inputs(&lib);
    let mut menu = menu_on_song_select(&lib, &mut list, &args);
    menu.present_set(4242);
    assert_eq!(menu.pending_present, Some(4242), "the set is not in this library yet");
    assert_eq!(menu.screens.screen(), Shown::SongSelect);
    let (_dir2, lib2) = present_library(&[Some(111), Some(4242)]);
    menu.swap_library_prepared(Arc::clone(&lib2), osu_menu::PreparedModel::new(&lib2), None);
    let target = DifficultyRef { set: osu_library::SetId(1), index: 0 };
    assert_eq!(menu.pending_present, None, "the swap applied the present");
    assert_eq!(menu.list.menu.selection(), Some(target));
    assert_eq!(menu.lazer.as_ref().unwrap().host.screen.selected, Some((1, 0)));
    crate::scores::import_lazer(Vec::new());
}

#[test]
fn stable_start_switches_to_lazer_without_an_intro_track_change_or_losing_song_select() {
    let fx = fixture();
    let old = crate::settings::current();
    let skin = tempfile::tempdir().unwrap();
    image::RgbaImage::from_pixel(24, 18, image::Rgba([4, 220, 45, 255])).save(skin.path().join("cursor.png")).unwrap();
    crate::settings::update_live(|s| {
        s.presentation = crate::settings::Presentation::Stable;
        s.fast_mode = false;
        s.skin = Some(skin.path().to_string_lossy().into_owned());
    });
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = MenuApp::new(&fx.lib, &mut list, args.mods, &args, None, None, None);
    let r = pollster::block_on(Renderer::new_offscreen(1280, 720, Default::default())).unwrap();
    menu.attach_headless(r, &mut Kit::default());
    let pics = menu.stable_cursor.as_ref().unwrap();
    assert_eq!(pics.cursor.1, [24., 18.]);
    assert!(pics.middle.is_none(), "a one-piece cursor must not inherit another centre");
    let track = menu.preview.requested;
    menu.cursor = [300., 200.];
    menu.frame();
    let pixels = menu.renderer.as_mut().unwrap().read_pixels().unwrap();
    let c = pixels.get_pixel(300, 200).0;
    assert!(c[1] > 180 && c[0] < 60, "selected skin cursor in main menu: {c:?}");
    assert!(menu.stable_bg.is_some(), "a cursor-only skin uses the local background");
    menu.stable_main.open_now(Instant::now());
    crate::menu_cursor::overlay_moved(menu.cursor, [1100., 530.]);
    menu.frame();
    let pixels = menu.renderer.as_mut().unwrap().read_pixels().unwrap();
    let c = pixels.get_pixel(1100, 530).0;
    assert!(c[1] > 180 && c[0] < 60, "skin cursor follows the options pointer");
    assert_ne!(pixels.get_pixel(300, 200).0, c, "no second cursor left behind");
    crate::menu_cursor::screen_moved();
    if let Some(out) = std::env::var_os("OSU_RS_STABLE_MAIN_OUT") {
        std::fs::create_dir_all(&out).unwrap();
        pixels.save(std::path::PathBuf::from(out).join("stable-fallback.png")).unwrap();
    }
    menu.screens.enter_song_select().unwrap();
    menu.cursor = [300., 200.];
    menu.frame();
    let pixels = menu.renderer.as_mut().unwrap().read_pixels().unwrap();
    let c = pixels.get_pixel(300, 200).0;
    assert!(c[1] > 180 && c[0] < 60, "selected skin cursor in song select: {c:?}");
    let other = tempfile::tempdir().unwrap();
    image::RgbaImage::from_pixel(24, 18, image::Rgba([14, 14, 205, 255])).save(other.path().join("cursor.png")).unwrap();
    image::RgbaImage::from_pixel(6, 6, image::Rgba([250, 240, 70, 255])).save(other.path().join("cursormiddle.png")).unwrap();
    image::RgbaImage::from_pixel(32, 16, image::Rgba([50u8, 80, 90, 255])).save(other.path().join("menu-background.png")).unwrap();
    crate::settings::update_live(|s| s.skin = Some(other.path().to_string_lossy().into_owned()));
    menu.frame();
    let pixels = menu.renderer.as_mut().unwrap().read_pixels().unwrap();
    assert_eq!(menu.stable_bg.unwrap().size, [32., 16.], "skin background takes priority");
    assert!(pixels.get_pixel(306, 200).0[2] > 180, "skin changed without restart");
    assert!(pixels.get_pixel(300, 200).0[0] > 200, "the centre draws above the cursor");
    crate::settings::update_live(|s| s.presentation = crate::settings::Presentation::Lazer);
    menu.ensure_lazer();
    assert_eq!(menu.screens.screen(), Shown::SongSelect);
    assert_eq!(menu.preview.requested, track);
    assert!(menu.lazer_menu.as_ref().unwrap().allows_track_control());
    menu.back_to_main();
    menu.update_main();
    assert!(menu.main_active());
    assert_eq!(menu.preview.requested, track);
    crate::settings::update_live(|s| s.presentation = crate::settings::Presentation::Stable);
    menu.ensure_lazer();
    menu.screens.enter_song_select().unwrap();
    menu.frame();
    assert!(menu.lazer.is_some(), "drawing Stable must retain the suspended lazer screen");
    menu.back_to_main();
    crate::settings::update_live(|s| s.presentation = crate::settings::Presentation::Lazer);
    menu.frame();
    assert!(menu.main_active());
    if let Some(out) = std::env::var_os("OSU_RS_STABLE_MAIN_OUT") {
        menu.renderer.as_mut().unwrap().read_pixels().unwrap().save(std::path::PathBuf::from(out).join("return.png")).unwrap();
    }
    assert!(menu.select_leaving.is_none(), "no outgoing song select over the restored menu");
    assert!(menu.lazer.as_ref().unwrap().menu_bg.active_target().is_some(), "first frame already has a background");
    assert!(menu.lazer_menu.as_ref().unwrap().menu_cursor_quad().is_some());
    assert_eq!(menu.preview.requested, track);
    crate::settings::update_live(|s| *s = old);
}

#[test]
fn a_click_on_a_lazer_results_miss_uses_the_active_difficulty_and_returns_to_live_play() {
    let fx = fixture();
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    let launch = start_play(&mut menu, &fx, false);
    assert!(matches!(play_ends(&mut menu, &fx, crate::app::PlayEnd::Results, &launch), Build::Results(_)));
    let bytes = include_bytes!("../../../../reference/maps/catmull.osu");
    let map = Arc::new(osu_core::load_playable(bytes, &osu_core::Mods::none()).unwrap());
    let outcome = osu_judge::run_replay(map.clone(), &[]);
    menu.result_misses.1 = crate::miss_picker::MissPicker::from_judgements(&map, &outcome.judgements);
    let mut mods = launch.mods;
    mods.rate = 1.2;
    menu.result_misses.1.setup = Some((mods, launch.extras));
    menu.cursor = [100., 102.];
    let click = || WindowEvent::MouseInput {
        device_id: winit::event::DeviceId::dummy(), state: ElementState::Pressed, button: MouseButton::Left
    };
    let painted = |menu: &MenuApp| {
        let mut scene = osu_render::Scene::new();
        menu.result_misses.1.paint(&mut scene, (1280, 720), [0.0; 2], crate::miss_picker::View::Lazer);
        scene.len()
    };
    {
        let _pure = crate::edition::TestPure::start();
        assert_eq!(painted(&menu), 0, "Pure has lazer's results screen, with no miss list");
        menu.window_event(click());
        assert!(menu.exit.is_none() && menu.screens.practise_miss((0.0, 1000.0), None).is_err());
    }
    assert!(painted(&menu) > 0);
    menu.window_event(click());
    let Some(Build::Loader(loading)) = menu.exit else {panic!("expected live practice loader")};
    let play = loading.launch();
    assert_eq!(play.difficulty, launch.difficulty);
    assert!(play.practice.is_some() && play.replay.is_none() && !play.auto);
    assert_eq!(play.rate, 1.2);
    crate::scores::import_lazer(Vec::new());
}

/// An import under the stable look swaps the library while no score changes: the new list still gets the local ranks.
#[test]
fn a_library_swap_under_stable_keeps_the_local_ranks() {
    let _fx = fixture();
    let old = crate::settings::current();
    crate::settings::update_live(|s| s.presentation = crate::settings::Presentation::Stable);
    crate::scores::import_lazer(vec![crate::scores::tests::sample("md5-0-a", 900_000, 1, true)]);
    let (_dir, lib) = present_library(&[Some(1), Some(2)]);
    let (args, mut list) = menu_inputs(&lib);
    let mut menu = menu_on_song_select(&lib, &mut list, &args);
    menu.list.menu.set_group(osu_menu::GroupMode::Rank);
    let headers = |menu: &MenuApp| menu.list.menu.list_rows().iter().filter(|r| r.header).count();
    menu.sync_scores();
    assert_eq!(headers(&menu), 2, "the played rank and Unplayed");
    let version = crate::scores::version();
    let (_dir2, lib2) = present_library(&[Some(1), Some(2), Some(3)]);
    menu.swap_library(Arc::clone(&lib2), osu_menu::PreparedModel::new(&lib2));
    menu.sync_scores();
    assert_eq!(crate::scores::version(), version, "no score was saved");
    assert_eq!(headers(&menu), 2, "the ranks are in the new list");
    crate::scores::import_lazer(Vec::new());
    crate::settings::update_live(|s| *s = old);
}

/// A run in the lazer look makes no stable list. The first switch to Stable builds it with the selection, options, star ratings,
/// ranks and collections of the moment; back in Lazer everything is as it was, and a score saved there reaches the list.
#[test]
fn the_stable_list_is_built_on_the_switch_and_keeps_every_state_both_ways() {
    use osu_menu::GroupMode;
    let _fx = fixture();
    let old = crate::settings::current();
    let look = |p| crate::settings::update_live(|s| { s.presentation = p; s.fast_mode = true; });
    look(crate::settings::Presentation::Lazer);
    let (dir, _) = present_library(&[Some(1), Some(2), Some(3)]);
    let path = dir.path().join("index.json");
    let mut index: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    index["collections"] = serde_json::json!([{"name": "Streams", "md5s": ["md5-2-b"]}]);
    std::fs::write(&path, index.to_string()).unwrap();
    let lib = Arc::new(Library::open_with_cache(Some(&path), dir.path(), None).unwrap());
    let score = |md5: &str, date| crate::scores::tests::sample(md5, 900_000, date, true);
    crate::scores::import_lazer(vec![score("md5-0-a", 1)]);
    let args = crate::args::parse(std::iter::empty()).unwrap();
    let mut list = StableMenu::new_prepared(Arc::clone(&lib), crate::loader::prepared_model(&lib));
    let mut menu = menu_on_song_select(&lib, &mut list, &args);
    let (picked, rated) = (DifficultyRef { set: osu_library::SetId(1), index: 1 }, DifficultyRef { set: osu_library::SetId(2), index: 0 });
    menu.lazer.as_mut().unwrap().select(1, 1);
    menu.lazer_event(HostEvent::Screen(ScreenEvent::BeatmapChanged(Some((1, 1)))));
    let options = osu_menu::PlayOptions { hidden: true, ..Default::default() };
    menu.list.menu.set_options(options);
    menu.apply_stars(&[osu_library::StarUpdate { at: rated, md5: "md5-2-a".into(), stars: 2.25 }]);
    menu.frame();
    assert!(menu.list.menu.list_rows().is_empty(), "the lazer look needs no list");
    let headers = |menu: &mut MenuApp, group| -> Vec<String> {
        menu.list.menu.set_group(group);
        let titles = menu.list.menu.list_rows().into_iter().filter(|r| r.header).map(|r| r.title).collect();
        menu.list.menu.set_sort(osu_menu::SortMode::Title, false);
        titles
    };
    for (round, ranks) in [(0, 1), (1, 2)] {
        look(crate::settings::Presentation::Stable);
        menu.frame();
        assert_eq!(menu.list.menu.list_rows().len(), 3, "round {round}");
        assert_eq!((menu.list.menu.selection(), *menu.list.menu.options()), (Some(picked), options));
        assert_eq!(headers(&mut menu, GroupMode::Difficulty), ["2 Stars", "5 Stars"]);
        assert_eq!(headers(&mut menu, GroupMode::Collections), ["Streams", "Not in collection"]);
        assert_eq!(headers(&mut menu, GroupMode::Rank).len(), ranks + 1, "round {round}: ranks and Unplayed");
        look(crate::settings::Presentation::Lazer);
        menu.frame();
        assert!(menu.lazer_on());
        assert_eq!(menu.lazer.as_ref().unwrap().host.screen.selected, Some((1, 1)));
        assert_eq!((menu.list.menu.selection(), *menu.list.menu.options()), (Some(picked), options));
        let mut better = score("md5-1-a", 2);
        better.rank = "SH".into();
        crate::scores::import_lazer(vec![score("md5-0-a", 1), better]);
        menu.frame();
    }
    crate::scores::import_lazer(Vec::new());
    crate::settings::update_live(|s| *s = old);
}
