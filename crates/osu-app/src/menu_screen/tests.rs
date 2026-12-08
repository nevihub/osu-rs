use super::*;

#[test]
fn a_saved_score_suspends_song_select_and_back_fades_it_in() {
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
    let args = crate::args::parse(std::iter::empty()).unwrap();
    let mut list = StableMenu::new(&lib);
    let mut menu = MenuApp::new(&lib, &mut list, args.mods, &args, None, None, None);
    let assets = crate::skin::asset_dir().unwrap();
    menu.lazer = Some(lazer_select::LazerSelect::new(Arc::clone(&lib), osu_render::FontStore::new(100.0), assets, [1280.0, 720.0]));
    let renderer = pollster::block_on(osu_render::Renderer::new_offscreen(1280, 720, Default::default())).unwrap();
    menu.renderer = Some(RenderHost::new(renderer, false));
    menu.screens.song_select_ready().unwrap();
    let score = crate::scores::tests::sample(&md5, 1_000_000, 1, true);
    let edited = crate::scores::tests::sample(&edited_md5, 500_000, 1, true);
    crate::scores::import_lazer(vec![score, edited]);

    let edited = osu_library::DifficultyRef { set: osu_library::SetId(0), index: 1 };
    menu.list.menu.select(edited);
    assert_eq!(menu.list.menu.selection(), Some(edited));
    let id = ScoreId { md5: md5.as_str().into(), date_ms: 1 };
    menu.watch_score(&id);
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

    // Stale library metadata still names revision A, but neither file now contains it.
    std::fs::write(dir.path().join("a/aa/aa"), &edited_map).unwrap();
    menu.watch_score(&id);
    assert_eq!(menu.screens.screen(), Shown::SongSelect);
    crate::scores::import_lazer(Vec::new());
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
struct Fixture {
    _dir: tempfile::TempDir,
    lib: Arc<Library>,
    md5: String,
}

fn fixture() -> Fixture {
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
                "audio_file": "audio.mp3", "background_file": "", "length_ms": 20000.0, "bpm": 120.0}]
        }]
    });
    std::fs::write(&index, library.to_string()).unwrap();
    let lib = Arc::new(Library::open_with_cache(Some(&index), dir.path(), None).unwrap());
    crate::scores::import_lazer(vec![crate::scores::tests::sample(&md5, 1_000_000, 1, true)]);
    Fixture { _dir: dir, lib, md5 }
}

fn menu_on_song_select<'a>(lib: &'a Arc<Library>, list: &'a mut StableMenu<'a>, args: &'a crate::args::Args) -> MenuApp<'a, 'a, 'a> {
    let mut menu = MenuApp::new(lib, list, args.mods, args, None, None, None);
    let assets = crate::skin::asset_dir().unwrap();
    menu.lazer = Some(lazer_select::LazerSelect::new(Arc::clone(lib), osu_render::FontStore::new(100.0), assets, [1280.0, 720.0]));
    let renderer = pollster::block_on(osu_render::Renderer::new_offscreen(1280, 720, Default::default())).unwrap();
    menu.renderer = Some(RenderHost::new(renderer, false));
    menu.screens.song_select_ready().unwrap();
    menu
}

/// What the window owner does with a play that ends: the flow decides, and a `Results` build shows the score.
/// `Some(end)` ends the play so; the returned build is what `Game::settle` would act on.
fn play_ends(menu: &mut MenuApp, fx: &Fixture, end: crate::app::PlayEnd, launch: &Launch) -> Build {
    let results = end == crate::app::PlayEnd::Results;
    let built = menu.screens.play_ended(crate::screen_flow::PlayEnded { end, results, failure: None }).unwrap();
    if let Build::Results(l) = &built {
        let rec = crate::scores::records_for(&fx.md5).remove(0);
        let handoff = ResultsHandoff { record: rec, map_bytes: Some(include_bytes!("../../../../reference/maps/long_hard.osu").to_vec().into()), hits: Vec::new(), events: Vec::new(), od: 5.0, auto: launch.auto };
        assert!(menu.show_results(handoff, l.clone()));
    }
    built
}

/// Song select picks the map with the given mods and the loader pushes the play, as `Game` does.
fn start_play(menu: &mut MenuApp, fx: &Fixture, auto: bool) -> Launch {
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

fn frames(menu: &mut MenuApp, n: usize) {
    for _ in 0..n {
        menu.update_flow();
    }
}

#[test]
fn esc_on_results_returns_to_song_select_and_starts_nothing() {
    let fx = fixture();
    let args = crate::args::parse(std::iter::empty()).unwrap();
    let mut list = StableMenu::new(&fx.lib);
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

#[test]
fn quitting_an_autoplay_play_returns_to_song_select_and_starts_nothing() {
    let fx = fixture();
    let args = crate::args::parse(std::iter::empty()).unwrap();
    let mut list = StableMenu::new(&fx.lib);
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    let launch = start_play(&mut menu, &fx, true);
    assert_eq!(play_ends(&mut menu, &fx, crate::app::PlayEnd::Esc, &launch), Build::Menu);
    assert_eq!(menu.screens.screen(), Shown::SongSelect);
    frames(&mut menu, 3);
    assert!(menu.exit.is_none(), "quitting asked for {:?}", menu.exit);
    crate::scores::import_lazer(Vec::new());
}

/// Watching the saved replay from the results: Esc on the replay's results and Quit from its pause both land on song select.
// lazer: ReplayPlayer exits to the PlayerLoader (ValidForResume false), which exits to song select; ResultsScreen.OnBackButton exits to song select
#[test]
fn watching_a_replay_from_results_returns_to_song_select_both_ways() {
    let fx = fixture();
    let args = crate::args::parse(std::iter::empty()).unwrap();
    let mut list = StableMenu::new(&fx.lib);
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
