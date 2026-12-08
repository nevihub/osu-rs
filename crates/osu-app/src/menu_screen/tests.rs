use super::*;

#[test]
fn a_saved_score_suspends_song_select_and_back_fades_it_in() {
    let dir = tempfile::tempdir().unwrap();
    let md5 = "transition-test-saved-score";
    let index = dir.path().join("index.json");
    let library = serde_json::json!({
        "schema": 1, "files_root": dir.path(), "sets": [{
            "title": "Transition test", "artist": "Tester", "creator": "Tester", "files": {},
            "difficulties": [{"difficulty_name": "Normal", "md5": md5, "osu_sha256": "test",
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
    crate::scores::import_lazer(vec![crate::scores::ScoreRecord {
        md5: md5.to_owned(), set_id: None, title: "Transition test".into(), difficulty: "Normal".into(),
        date_ms: 1, score: 1000000, accuracy: 1.0, max_combo: 1, great: 1, ok: 0, meh: 0, miss: 0,
        tick_hit: 0, tick_miss: 0, tail_hit: 0, tail_miss: 0, max_basic: 1, mods: Vec::new(), mod_specs: Vec::new(),
        rate: 1.0, offset_fixed_ms: 0.0, offset_beatmap_ms: 0.0, offset_extra_ms: 0.0, passed: true,
        rank: "X".into(), unstable_rate: None, hit_errors: Vec::new(), hit_results: Vec::new(), spinner: Default::default(),
    }]);

    menu.watch_score(1);
    assert_eq!(menu.screens.screen(), Shown::Results);
    assert!(menu.select_leaving.is_some());
    assert!(menu.flow.results.is_some());
    let host = &mut menu.lazer.as_mut().unwrap().host;
    let root = host.screen.root;
    host.tick_suspended(1000.0);
    assert_eq!(host.tree.node(root).alpha, 0.0);

    menu.results_action(ResultsAction::Back);
    assert_eq!(menu.screens.screen(), Shown::SongSelect);
    assert!(menu.select_leaving.is_none());
    let host = &mut menu.lazer.as_mut().unwrap().host;
    assert_eq!(host.tree.node(root).alpha, 0.0);
    host.tick_suspended(2000.0);
    assert_eq!(host.tree.node(root).alpha, 1.0);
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
