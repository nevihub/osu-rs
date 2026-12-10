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
    let mut list = StableMenu::new(Arc::clone(&lib));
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

/// lazer: WorkingBeatmapCache.GetBeatmapTrack returns null for the `virtual` filename, and
/// WorkingBeatmap.LoadTrack falls back to a virtual (silent) track, so the song select preview of such a
/// map is silence of the map's length instead of a failed decode.
#[test]
fn a_virtual_audio_preview_is_silent_music_not_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let map = include_bytes!("../../../../reference/maps/long_hard.osu");
    let folder = dir.path().join("a").join("aa");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("aa"), map).unwrap();
    let index = dir.path().join("index.json");
    let library = serde_json::json!({
        "schema": 1, "files_root": dir.path(), "sets": [{
            "title": "Silent preview", "artist": "Tester", "creator": "Tester", "files": {},
            "difficulties": [{"difficulty_name": "Virtual", "md5": "m", "osu_sha256": "aa",
                "audio_file": "virtual", "background_file": "", "length_ms": 400000.0, "bpm": 120.0}]
        }]
    });
    std::fs::write(&index, library.to_string()).unwrap();
    let lib = Arc::new(Library::open_with_cache(Some(&index), dir.path(), None).unwrap());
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

fn menu_on_song_select<'a>(lib: &'a Arc<Library>, list: &'a mut StableMenu, args: &'a crate::args::Args) -> MenuApp<'a, 'a> {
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
    let mut list = StableMenu::new(Arc::clone(&fx.lib));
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
    let mut list = StableMenu::new(Arc::clone(&fx.lib));
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    let launch = start_play(&mut menu, &fx, true);
    assert_eq!(play_ends(&mut menu, &fx, crate::app::PlayEnd::Esc, &launch), Build::Menu);
    assert_eq!(menu.screens.screen(), Shown::SongSelect);
    frames(&mut menu, 3);
    assert!(menu.exit.is_none(), "quitting asked for {:?}", menu.exit);
    crate::scores::import_lazer(Vec::new());
}

/// The stable look's main menu: Options asks for the options panel, Play reaches song select, Esc there goes
/// back to this menu (no Alt+F4), and Exit quits.
#[test]
fn stable_main_menu_buttons_and_esc() {
    let fx = fixture();
    let args = crate::args::parse(std::iter::empty()).unwrap();
    let mut list = StableMenu::new(Arc::clone(&fx.lib));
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
    let (x, y) = centre(crate::stable_main::MainButton::Options);
    menu.stable_main_click_at(x, y);
    assert!(matches!(menu.want_options, Some(OptionsTarget::Default)), "Options asks for the options panel");
    let (x, y) = centre(crate::stable_main::MainButton::Play);
    menu.stable_main_click_at(x, y);
    assert_eq!(menu.screens.screen(), Shown::SongSelect, "Play reaches song select");
    menu.dispatch(osu_menu::Event::Key(osu_menu::Key::Escape));
    assert_eq!(menu.screens.screen(), Shown::MainMenu, "Esc goes back to the stable main menu");
    assert_eq!(menu.exit, Some(Build::MainMenu));
    assert!(menu.screens.notice.is_none(), "no Alt+F4 hint, got {:?}", menu.screens.notice.map(|n| n.text));
    menu.exit = None;
    let (x, y) = centre(crate::stable_main::MainButton::Exit);
    menu.stable_main_click_at(x, y);
    assert_eq!(menu.exit, Some(Build::Quit), "Exit quits");
    crate::scores::import_lazer(Vec::new());
}

/// Switching the presentation Lazer -> Stable -> Lazer in Settings: Stable shows its main menu, and switching
/// back restores lazer's main menu exactly (the flow's MainMenu is lazer's again, `stable_main` is cleared, and
/// a pick goes through lazer's loader path, not the stable one).
#[test]
fn switching_lazer_stable_lazer_restores_lazers_main_menu() {
    let fx = fixture();
    let args = crate::args::parse(std::iter::empty()).unwrap();
    let mut list = StableMenu::new(Arc::clone(&fx.lib));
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
    let args = crate::args::parse(std::iter::empty()).unwrap();
    let mut list = StableMenu::new(Arc::clone(&fx.lib));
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

/// The stable look's loader: a pick builds it, its first frame asks for the load, and once the play is loaded
/// (and the screen has shown long enough) it hands over to the play.
#[test]
fn stable_loader_asks_for_the_load_then_hands_over() {
    let fx = fixture();
    let args = crate::args::parse(std::iter::empty()).unwrap();
    let mut list = StableMenu::new(Arc::clone(&fx.lib));
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    menu.screens.stable_main_ready().unwrap();
    menu.lazer_menu = None;
    menu.screens.enter_song_select().unwrap();
    let difficulty = osu_library::DifficultyRef { set: osu_library::SetId(0), index: 0 };
    let req = osu_menu::PlayRequest { difficulty, options: *menu.list.menu.options() };
    let Ok(Build::Loader(loading)) = menu.screens.play(&req) else { panic!("a pick asks for the loader") };
    assert!(menu.begin_loader(loading).is_ok(), "the stable loader builds");
    assert!(menu.stable_loader.is_some());
    menu.update_flow();
    assert!(matches!(menu.exit, Some(Build::Load(_))), "the first loader frame asks for the load, got {:?}", menu.exit);
    menu.exit = None;
    menu.update_flow();
    assert!(menu.exit.is_none(), "the load is asked for once, got {:?}", menu.exit);
    // The play is loaded; age the loader past its minimum showing time and it hands over.
    menu.player_loaded();
    menu.stable_loader = Some(crate::stable_main::StableLoader::new(std::time::Instant::now() - std::time::Duration::from_secs(5), "Title".into()));
    menu.stable_loader.as_mut().unwrap().mark_loaded();
    menu.update_flow();
    assert_eq!(menu.exit, Some(Build::Start), "the loaded loader pushes the play");
    assert_eq!(menu.screens.screen(), Shown::Player);
    crate::scores::import_lazer(Vec::new());
}

/// Watching the saved replay from the results: Esc on the replay's results and Quit from its pause both land on song select.
// lazer: ReplayPlayer exits to the PlayerLoader (ValidForResume false), which exits to song select; ResultsScreen.OnBackButton exits to song select
#[test]
fn watching_a_replay_from_results_returns_to_song_select_both_ways() {
    let fx = fixture();
    let args = crate::args::parse(std::iter::empty()).unwrap();
    let mut list = StableMenu::new(Arc::clone(&fx.lib));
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

/// The start-up probe: the span between the toolbar and the first frame at a library of `OSU_PROBE_DIFFS` difficulties
/// (default 1000), with no window. Prints the `startup:` laps of `attach` and the first frame.
/// `OSU_PROBE_DIFFS=80000 cargo nextest run --cargo-profile fasttest -p osu-app --run-ignored only startup_probe --no-capture`
#[test]
#[ignore = "a timing probe, run by hand"]
fn startup_probe() {
    // the run's own early threads: the skin index is read while the library opens and the screens are built (`game::warm_skin_index`)
    let warm = (std::env::var_os("OSU_PROBE_NO_WARM").is_none()).then(|| std::thread::spawn(|| drop(crate::lazer_db::skin_index())));
    let n: usize = std::env::var("OSU_PROBE_DIFFS").ok().and_then(|v| v.parse().ok()).unwrap_or(1000);
    let dir = tempfile::tempdir().unwrap();
    let per_set = 4;
    // one real-size picture (1920x1080 JPEG, noisy like a photo) every set's background points at
    let bg_hash = format!("ab{}", "0".repeat(62));
    {
        let mut x = 12345u32;
        let img = image::RgbImage::from_fn(1920, 1080, |px, py| {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            let n = (x >> 24) as u8 / 8;
            image::Rgb([((px / 8) as u8).wrapping_add(n), ((py / 5) as u8).wrapping_add(n), (((px + py) / 11) as u8).wrapping_add(n)])
        });
        let folder = dir.path().join("a").join("ab");
        std::fs::create_dir_all(&folder).unwrap();
        img.save_with_format(folder.join(&bg_hash), image::ImageFormat::Jpeg).unwrap();
    }
    let sets: Vec<_> = (0..n.div_ceil(per_set))
        .map(|i| {
            let diffs: Vec<_> = (0..per_set)
                .map(|j| {
                    serde_json::json!({"difficulty_name": format!("Diff {j}"), "md5": format!("{:032x}", i * 8 + j), "osu_sha256": format!("{:064x}", i * 8 + j),
                        "audio_file": "audio.mp3", "background_file": "bg.jpg", "length_ms": 120000.0, "bpm": 180.0, "star_rating": 1.0 + j as f64})
                })
                .collect();
            serde_json::json!({"title": format!("Song number {i}"), "artist": format!("Artist {}", i % 977), "creator": format!("Mapper {}", i % 331),
                "online_id": i + 1, "files": {"bg.jpg": bg_hash}, "difficulties": diffs, "date_added_ms": 1_700_000_000_000i64 + i as i64 * 1000})
        })
        .collect();
    let index = dir.path().join("index.json");
    std::fs::write(&index, serde_json::json!({"schema": 1, "files_root": dir.path(), "sets": sets}).to_string()).unwrap();
    let t = Instant::now();
    let lib = Arc::new(Library::open_with_cache(Some(&index), dir.path(), None).unwrap());
    println!("probe: library of {} sets / {} difficulties open in {:.0} ms", lib.sets().len(), lib.sets().iter().map(|s| s.difficulties.len()).sum::<usize>(), t.elapsed().as_secs_f64() * 1000.0);
    let args = crate::args::parse(std::iter::empty()).unwrap();
    let t = Instant::now();
    let mut list = StableMenu::new(Arc::clone(&lib));
    println!("probe: StableMenu::new {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    let mut menu = MenuApp::new(&lib, &mut list, args.mods, &args, None, None, None);
    let renderer = pollster::block_on(osu_render::Renderer::new_offscreen(1280, 720, Default::default())).unwrap();
    let host = renderer;
    let t = Instant::now();
    menu.prebuild_lazer([1280.0, 720.0]);
    println!("probe: prebuild_lazer {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    let mut kit = Kit::default();
    // the window is created and the renderer built before `attach`: a few hundred ms on a PC, more on a laptop
    if let Some(w) = warm {
        w.join().unwrap();
    }
    // main.rs starts the settings overlay's assets on a thread; they are ready long before the first frame
    crate::lazer_settings::warm_up();
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let t = Instant::now();
    menu.attach_headless(host, &mut kit);
    println!("probe: attach (whole) {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    menu.frame();
    menu.frame();
}

/// Idle main-menu frame probe: drives the windowed main-menu frame steps (toolbar sync, `update_main` with the
/// picture pump, scene build, `paint_host`, render + GPU idle) headless for `IDLE_PROBE_SECS` seconds (default 20)
/// at a 60 fps pace and prints the worst frames by total work with their phase split, and the frame each once-only
/// build (settings panel, toolbar) landed on. Run one test per process (nextest does):
/// `cargo nextest run --cargo-profile fasttest -p osu-app --run-ignored only idle_main_menu_probe --no-capture`
#[test]
#[ignore = "a timing probe, run by hand"]
fn idle_main_menu_probe() {
    let fx = fixture();
    let args = crate::args::parse(std::iter::empty()).unwrap();
    let mut list = StableMenu::new(Arc::clone(&fx.lib));
    let mut menu = MenuApp::new(&fx.lib, &mut list, args.mods, &args, None, None, None);
    // like `main.rs` under Presentation=Lazer, and the skin index thread of `startup_probe`
    crate::lazer_settings::warm_up();
    if let Some(dir) = crate::skin::asset_dir() {
        osu_lazer::main_menu::events::Assets::warm_intro_logos(&dir);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !osu_lazer::main_menu::events::Assets::intro_logos_ready(&dir) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    let warm = std::thread::spawn(|| drop(crate::lazer_db::skin_index()));
    menu.prebuild_lazer([1920.0, 1080.0]);
    let _ = warm.join();
    let renderer = pollster::block_on(osu_render::Renderer::new_offscreen(1920, 1080, Default::default())).unwrap();
    let mut kit = Kit::default();
    menu.attach_headless(renderer, &mut kit);
    println!(
        "idle-probe: attached, main_active={}, settings built={}, toolbar built={}",
        menu.main_active(),
        crate::hub::with(|h| h.lazer_options.is_some()),
        crate::hub::with(|h| h.lazer_toolbar.is_some())
    );
    let secs: f64 = std::env::var("IDLE_PROBE_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(20.0);
    let began = Instant::now();
    let deadline = began + Duration::from_secs_f64(secs);
    // (total, toolbar sync, update, paint_host, render submit, render cpu, seconds since attach)
    let mut frames: Vec<(f64, f64, f64, f64, f64, f64, f64)> = Vec::new();
    let (mut settings_at, mut toolbar_at) = (None::<usize>, None::<usize>);
    let mut i = 0usize;
    while Instant::now() < deadline {
        let period_start = Instant::now();
        let t0 = Instant::now();
        crate::lazer_toolbar::set_wanted(menu.toolbar_wanted(), [1920.0, 1080.0]);
        let toolbar_ms = t0.elapsed().as_secs_f64() * 1e3;
        let t1 = Instant::now();
        if menu.main_active() {
            menu.update_main();
        }
        menu.preview.tick();
        let update_ms = t1.elapsed().as_secs_f64() * 1e3;
        menu.scene.clear();
        let mut host = menu.renderer.take().expect("the renderer");
        let (w, h) = host.size();
        if let (Some(mut l), Some(mut m)) = (menu.lazer.take(), menu.lazer_menu.take()) {
            l.draw_menu_picture(&mut menu.scene, w as f32, h as f32, m.background_level());
            m.draw(&mut menu.scene);
            menu.lazer = Some(l);
            menu.lazer_menu = Some(m);
        }
        let t2 = Instant::now();
        crate::hub::paint_host(&mut menu.scene, &mut host);
        let paint_ms = t2.elapsed().as_secs_f64() * 1e3;
        let t3 = Instant::now();
        let stats = host.render(&menu.scene).unwrap();
        let render_ms = t3.elapsed().as_secs_f64() * 1e3;
        let render_cpu_ms = stats.cpu_time.as_secs_f64() * 1e3;
        menu.renderer = Some(host);
        menu.first_frame_noted = true;
        if settings_at.is_none() && crate::hub::with(|h| h.lazer_options.is_some()) {
            settings_at = Some(i);
        }
        if toolbar_at.is_none() && crate::hub::with(|h| h.lazer_toolbar.is_some()) {
            toolbar_at = Some(i);
        }
        frames.push((t0.elapsed().as_secs_f64() * 1e3, toolbar_ms, update_ms, paint_ms, render_ms, render_cpu_ms, period_start.duration_since(began).as_secs_f64()));
        i += 1;
        if let Some(left) = (period_start + Duration::from_secs_f64(1.0 / 60.0)).checked_duration_since(Instant::now()) {
            std::thread::sleep(left);
        }
    }
    let mut by_total: Vec<f64> = frames.iter().map(|f| f.0).collect();
    by_total.sort_by(f64::total_cmp);
    let median = by_total.get(by_total.len() / 2).copied().unwrap_or(0.0);
    println!(
        "idle-probe: {} frames over {:.1} s, median work {:.3} ms, settings panel built at frame {:?}, toolbar built at frame {:?}",
        frames.len(),
        secs,
        median,
        settings_at,
        toolbar_at
    );
    let mut worst: Vec<&(f64, f64, f64, f64, f64, f64, f64)> = frames.iter().collect();
    worst.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (rank, f) in worst.iter().take(5).enumerate() {
        println!(
            "idle-probe: worst{} frame total {:.3} ms (toolbar sync {:.3}, update {:.3}, paint_host {:.3}, render submit {:.3}, render cpu {:.3}) at {:.2} s",
            rank + 1,
            f.0,
            f.1,
            f.2,
            f.3,
            f.4,
            f.5,
            f.6
        );
    }
}

/// The settings panel and the toolbar are once-only builds (tens of ms): they must be built at attach,
/// before the first frame, never on a presented frame (an idle Lazer main menu showed one 68-110 ms frame
/// from the settings build landing in `paint_host`). Guard: after `attach`, with no frame run yet, both exist.
#[test]
fn attach_builds_the_settings_panel_and_toolbar_before_the_first_frame() {
    let fx = fixture();
    let args = crate::args::parse(std::iter::empty()).unwrap();
    let mut list = StableMenu::new(Arc::clone(&fx.lib));
    let mut menu = MenuApp::new(&fx.lib, &mut list, args.mods, &args, None, None, None);
    crate::lazer_settings::warm_up();
    let deadline = Instant::now() + Duration::from_secs(10);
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
        "the toolbar must be built at attach, before any frame"
    );
}

/// How long each read of lazer's `client.realm` takes on this PC (each makes its own copy of the file and parses it).
#[test]
#[ignore = "a timing probe, run by hand"]
fn realm_reads_probe() {
    let Some(dir) = osu_library::find_lazer_data_dir() else { return };
    let size = std::fs::metadata(dir.join("client.realm")).map_or(0, |m| m.len());
    println!("probe: client.realm is {:.1} MB", size as f64 / 1e6);
    let songs = tempfile::tempdir().unwrap();
    for round in 0..2 {
        let t = Instant::now();
        let lib = Library::open_lazer_data(&dir, songs.path(), None, None).unwrap();
        println!("probe[{round}]: library ({} sets) {:.0} ms", lib.sets().len(), t.elapsed().as_secs_f64() * 1000.0);
        let t = Instant::now();
        let _ = osu_library::read_lazer_skins(&dir);
        println!("probe[{round}]: read_lazer_skins {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
        let t = Instant::now();
        let _ = osu_library::read_lazer_offsets(&dir);
        println!("probe[{round}]: read_lazer_offsets {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
        let t = Instant::now();
        let _ = osu_library::read_lazer_scores(&dir);
        println!("probe[{round}]: read_lazer_scores {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
    }
    // the start of the game: the four readers at once
    for round in 0..2 {
        let t = Instant::now();
        std::thread::scope(|sc| {
            sc.spawn(|| {
                let _ = Library::open_lazer_data(&dir, songs.path(), None, None);
            });
            sc.spawn(|| {
                let _ = osu_library::read_lazer_skins(&dir);
            });
            sc.spawn(|| {
                let _ = osu_library::read_lazer_offsets(&dir);
            });
            sc.spawn(|| {
                let _ = osu_library::read_lazer_scores(&dir);
            });
        });
        println!("probe[{round}]: library, skins, offsets and scores read at once, wall {:.0} ms", t.elapsed().as_secs_f64() * 1000.0);
    }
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
    let args = crate::args::parse(std::iter::empty()).unwrap();
    let mut list = StableMenu::new(Arc::clone(&fx.lib));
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
    let args = crate::args::parse(std::iter::empty()).unwrap();
    let mut list = StableMenu::new(Arc::clone(&fx.lib));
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
    let args = crate::args::parse(std::iter::empty()).unwrap();
    let mut list = StableMenu::new(Arc::clone(&fx.lib));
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
    let args = crate::args::parse(std::iter::empty()).unwrap();
    let mut list = StableMenu::new(Arc::clone(&fx.lib));
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    let store_path = fx._dir.path().join("osu-rs").join("beatmap-offsets.json");
    menu.offset_store = crate::offsets::OffsetStore::open(Some(store_path.clone()));
    let difficulty = osu_library::DifficultyRef { set: osu_library::SetId(0), index: 0 };
    let options = *menu.list.menu.options();
    let Ok(Build::Loader(loading)) = menu.screens.play(&osu_menu::PlayRequest { difficulty, options }) else { panic!("a pick asks for the loader") };
    menu.loader = Some(loading);
    menu.loader_md5 = fx.md5.clone();
    menu.loader_action(LoaderAction::Offset(7.5));
    menu.loader_cancelled(&crate::app::Kit::default());
    assert_eq!(crate::offsets::OffsetStore::open(Some(store_path)).get(&fx.md5), Some(7.5), "Back kept the offset changed on the loader");
    crate::scores::import_lazer(Vec::new());
}
