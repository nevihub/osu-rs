use super::*;

/// A play keeps its own skin's files only. The list, the settings and the selected skin stay, the play's skin opens again without
/// a read (a quick restart), and another skin (or the settings panel) brings the whole index back.
#[test]
fn a_play_keeps_only_its_skins_files() {
    let temp = tempfile::tempdir().unwrap();
    let hash = |c: char| c.to_string().repeat(64);
    for c in ['a', 'b'] {
        let dir = temp.path().join(format!("{c}/{c}{c}"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(hash(c)), format!("[General]\nName: file {c}\n")).unwrap();
    }
    let json = temp.path().join("skins.json");
    let skin = |c: char| serde_json::json!({ "id": c, "name": format!("Skin {c}"), "files": { "skin.ini": hash(c) } });
    std::fs::write(&json, serde_json::json!({ "schema": 1, "files_root": temp.path(), "selected_skin_id": "a", "selected_skin_found": true,
        "settings": { "GameplayCursorSize": 1.5 }, "skins": [skin('a'), skin('b'), { "id": "c", "name": "Built in", "class": "osu.Game.Skinning.ArgonSkin" }] }).to_string()).unwrap();
    let cache = SkinCache(Mutex::new(None));
    let reads = std::cell::Cell::new(0);
    let get = || cache.get(&json, || {
        reads.set(reads.get() + 1);
        SkinIndex::load_with_cache(&json, None).map_err(|e| e.to_string())
    });
    let open = |id: &str| {
        let index = get().unwrap();
        open_with(&index, index.find(id).unwrap(), || {
            cache.forget_released();
            get()
        })
    };
    let list = |i: &SkinIndex| i.skins.iter().map(|s| (s.id.clone(), s.name.clone(), s.class.clone())).collect::<Vec<_>>();
    let files = |i: &SkinIndex| i.skins.iter().map(|s| s.files.iter().map(|(n, h)| (n.to_string(), h.into_owned())).collect::<Vec<_>>()).collect::<Vec<_>>();

    let whole = get().unwrap();
    cache.release(|i| i.selected().map(|s| s.id.clone()));
    let slim = get().unwrap();
    assert!(slim.has_released_files() && !whole.has_released_files(), "an index in use elsewhere is left as it is");
    assert_eq!((list(&slim), slim.selected().unwrap().name.as_str(), slim.setting_f64("GameplayCursorSize")), (list(&whole), "Skin a", Some(1.5)));
    assert!(matches!(slim.open("b"), Err(SkinError::FilesReleased(_))), "never opened as a skin without files");
    assert_eq!(files(&slim)[0], files(&whole)[0]);
    cache.release(|_| Some("a".into()));
    assert_eq!(open("a").unwrap().name(), "Skin a");
    assert_eq!(reads.get(), 1, "a retry of the same skin reads nothing");

    assert_eq!(open("b").unwrap().name(), "Skin b");
    assert_eq!(reads.get(), 2);
    assert_eq!(files(&get().unwrap()), files(&whole), "the whole index is back");
    assert!(!cache.forget_released(), "and stays");

    cache.release(|_| None);
    assert!(cache.forget_released(), "the settings panel opens");
    assert_eq!(files(&get().unwrap()), files(&whole));
    assert_eq!(reads.get(), 3);
}
