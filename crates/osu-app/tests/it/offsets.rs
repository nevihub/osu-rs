//! Clock offsets and the independent, per-map settings store through the public API.
use osu_app::offsets::*;

fn lazer() -> LazerOffsets {
    let doc = serde_json::json!({
        "global_audio_offset_ms": 0,
        "platform_offset_ms_windows": -10,
        "beatmap_user_offsets_ms": { "22E758C998DFD69050B54E4BBEFCBDCA": 12.1 }
    });
    LazerOffsets::from_json(&doc).unwrap()
}

#[test]
fn the_platform_and_global_offsets_scale_with_the_rate_and_the_beatmap_offset_does_not() {
    let o = Offsets { fixed_ms: -10.0, beatmap_ms: 12.1, extra_ms: 0.0 };
    assert!((o.total(1.0) - 2.1).abs() < 1e-12);
    assert!((o.total(1.5) - (-15.0 + 12.1)).abs() < 1e-12);
    // Seek: the audio goes to target - total; reading the clock back gives the target.
    for rate in [0.75, 1.0, 1.5] {
        let audio = o.audio_time(5000.0, rate);
        assert!((o.map_time(audio, rate) - 5000.0).abs() < 1e-9);
    }
}

#[test]
fn the_sets_online_offset_is_applied_with_lazers_minus_sign() {
    let mut l = lazer();
    let md5 = "22e758c998dfd69050b54e4bbefcbdca";
    assert_eq!(l.online_clock_offset(md5), 0.0);
    l.online.insert(md5.to_string(), 7.0);
    assert_eq!(l.online_clock_offset(md5), -7.0);
    assert_eq!(l.online_clock_offset("22E758C998DFD69050B54E4BBEFCBDCA"), -7.0);
    assert_eq!(l.online_clock_offset("0000"), 0.0);
    let doc = serde_json::json!({ "global_audio_offset_ms": 0, "platform_offset_ms_windows": -10, "set_online_offsets_ms": { "AB": 12 } });
    assert_eq!(LazerOffsets::from_json(&doc).unwrap().online_clock_offset("ab"), -12.0);
    // gameplay time = audio + (platform + global + online clock offset) * rate + beatmap offset
    let o = Offsets { fixed_ms: l.windows_platform_ms + l.global_ms + l.online_clock_offset(md5), beatmap_ms: 0.0, extra_ms: 0.0 };
    assert_eq!(o.map_time(1000.0, 1.0), 1000.0 - 10.0 - 7.0);
    assert_eq!(o.map_time(1000.0, 1.5), 1000.0 + 1.5 * -17.0);
}

#[test]
fn lazers_offsets_are_read_by_md5_and_ours_win() {
    let l = lazer();
    assert_eq!(l.windows_platform_ms, -10.0);
    assert_eq!(l.fixed_ms(), if cfg!(windows) { -10.0 } else { 0.0 });
    let md5 = "22e758c998dfd69050b54e4bbefcbdca";
    assert_eq!(beatmap_offset(md5, &l, &OffsetStore::default()), 12.1);
    assert_eq!(beatmap_offset("0000", &l, &OffsetStore::default()), 0.0);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("osu-rs").join("beatmap-offsets.json");
    let mut store = OffsetStore::open(Some(path.clone()));
    store.set(md5, 17.1).unwrap();
    assert_eq!(beatmap_offset(md5, &l, &store), 17.1);
    // Saved, and read again by a new store.
    let again = OffsetStore::open(Some(path));
    assert_eq!(again.get(md5), Some(17.1));
    assert_eq!(beatmap_offset(md5, &l, &again), 17.1);
}

#[test]
fn a_damaged_file_is_moved_aside_not_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("beatmap-offsets.json");
    std::fs::write(&path, "{ not json").unwrap();
    let mut store = OffsetStore::open(Some(path.clone()));
    assert_eq!(store.get("aa"), None);
    assert_eq!(std::fs::read_to_string(dir.path().join("beatmap-offsets.json.bad")).unwrap(), "{ not json");
    store.set("aa", 5.0).unwrap();
    assert_eq!(OffsetStore::open(Some(path.clone())).get("aa"), Some(5.0));
    // A second damaged file does not replace the first copy.
    std::fs::write(&path, "[]").unwrap();
    let _ = OffsetStore::open(Some(path));
    assert!(dir.path().join("beatmap-offsets.json.bad-2").exists());
    assert_eq!(std::fs::read_to_string(dir.path().join("beatmap-offsets.json.bad")).unwrap(), "{ not json");
}

#[test]
fn deferred_sets_write_once_when_idle_and_on_drop() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("o.json");
    let mut store = OffsetStore::open(Some(path.clone()));
    store.set_deferred("aa", 1.0);
    store.set_deferred("aa", 2.0);
    assert!(!path.exists(), "nothing is written while the value is still changing");
    store.flush_if_idle(std::time::Duration::from_secs(3600));
    assert!(!path.exists());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while store.unsaved() && std::time::Instant::now() < deadline {
        store.flush_if_idle(std::time::Duration::ZERO);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(!store.unsaved());
    assert_eq!(OffsetStore::open(Some(path.clone())).get("aa"), Some(2.0));
    store.set_deferred("bb", 3.0);
    drop(store);
    assert_eq!(OffsetStore::open(Some(path)).get("bb"), Some(3.0));
}

#[test]
fn two_stores_never_write_back_each_others_old_values() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("o.json");
    // the menu's store and a play's store, both opened before either saves
    let mut menu = OffsetStore::open(Some(path.clone()));
    let mut play = OffsetStore::open(Some(path.clone()));
    play.set_deferred("aa", 5.0);
    play.flush();
    menu.set_deferred("bb", 7.0);
    menu.flush();
    let file = OffsetStore::open(Some(path.clone()));
    assert_eq!((file.get("aa"), file.get("bb")), (Some(5.0), Some(7.0)), "the menu's save kept the play's value");
    // and the other way: the play saves after the menu changed a sibling difficulty
    play.set_deferred("aa", 6.0);
    play.flush();
    let file = OffsetStore::open(Some(path.clone()));
    assert_eq!((file.get("aa"), file.get("bb")), (Some(6.0), Some(7.0)), "the play's save kept the menu's value");
    // a refresh sees the other store's saves
    assert_eq!(menu.get("aa"), Some(5.0));
    menu.refresh();
    assert_eq!(menu.get("aa"), Some(6.0));
}

/// Maintenance's reset: our saved offsets go from the file; lazer's value for the same map (read separately)
/// then applies again, untouched.
#[test]
fn clearing_all_offsets_removes_only_ours() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("osu-rs").join("beatmap-offsets.json");
    let mut store = OffsetStore::open(Some(path.clone()));
    store.set("aa", 5.0).unwrap();
    store.set("bb", -3.0).unwrap();
    assert_eq!(store.clear_all(), Ok(2));
    assert_eq!(store.clear_all(), Ok(0));
    let again = OffsetStore::open(Some(path));
    assert_eq!(again.get("aa"), None);
    assert_eq!(again.get("bb"), None);
    // the value lazer holds for a map is in a different store (lazer's, read-only): it still reads
    let l = lazer();
    assert_eq!(beatmap_offset("22e758c998dfd69050b54e4bbefcbdca", &l, &again), 12.1);
}

// The values checked are the Windows PC's own lazer data (3 beatmap offsets of 12.1 ms); another machine's
// lazer data legitimately differs, as the lazer_db tests above already say for the same data folder.
#[cfg_attr(not(windows), ignore = "checks this Windows PC's lazer values; another machine's data differs")]
#[test]
fn the_real_offsets_file_has_the_values_of_this_pc() {
    let (l, why) = LazerOffsets::load();
    if let Some(why) = why {
        // The file is local data; without it there is nothing to check.
        assert!(why.contains("offsets.json"), "{why}");
        return;
    }
    assert_eq!(l.global_ms, 0.0);
    assert_eq!(l.windows_platform_ms, -10.0);
    assert_eq!(l.beatmaps.len(), 3);
    assert!(l.beatmaps.values().all(|v| (*v - 12.1).abs() < 1e-9));
}
