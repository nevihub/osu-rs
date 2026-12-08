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
