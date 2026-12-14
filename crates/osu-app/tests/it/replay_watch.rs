//! Hand-worked tests for the app side of the replay folder watcher (`osu_app::replay_watch`):
//! what a found replay launches on, and the folder setting/flag. The watcher poll tests live
//! in `osu-practice`'s `tests/replay_watch.rs`. Each test uses its own unique temp folder and
//! changes no environment variable.

use osu_app::replay_watch::{difficulty_for_md5, launch_for};
use osu_library::Library;
use std::path::{Path, PathBuf};

/// The map the hand lookup knows, by its (lowercase) MD5.
const KNOWN_MD5: &str = "0123456789abcdef0123456789abcdef";
fn osr_bytes(md5: &str, username: &str) -> Vec<u8> {
    let mut osr = osu_replay::Osr::new(md5, username);
    osr.frames = vec![osu_judge::ReplayFrame { time: 100.0, x: 256.0, y: 192.0, left: true, right: false }];
    osr.encode().unwrap()
}

fn write_osr(dir: &Path, name: &str, md5: &str, username: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, osr_bytes(md5, username)).unwrap();
    path
}

/// A one-set library whose single difficulty's MD5 is `md5` (stored uppercase
/// here, to prove the matching ignores case), in a fresh folder under `dir`.
fn tiny_library(dir: &Path, md5: &str) -> Library {
    let index = dir.join("index.json");
    let json = serde_json::json!({
        "schema": 1, "files_root": dir, "sets": [{
            "title": "Fixture", "artist": "Tester", "creator": "Mapper",
            "files": {"a.osu": "aa"},
            "difficulties": [{
                "difficulty_name": "Insane", "md5": md5.to_uppercase(), "osu_sha256": "aa",
                "audio_file": "a.mp3", "background_file": "", "length_ms": 60_000.0, "bpm": 120.0
            }]
        }]
    });
    std::fs::write(&index, json.to_string()).unwrap();
    Library::open(Some(&index), &dir.join("songs")).unwrap()
}

#[test]
fn a_found_replay_launches_on_its_library_map_and_a_missing_map_opens_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let lib = tiny_library(dir.path(), KNOWN_MD5);
    let d = difficulty_for_md5(&lib, KNOWN_MD5).expect("the difficulty is found");
    // Clicking its notification would open it: a launch for that difficulty,
    // with the file as the replay and no mods of its own.
    let path = write_osr(dir.path(), "alice-play.osr", KNOWN_MD5, "alice");
    let launch = launch_for(&lib, &path).expect("the replay opens on its map");
    assert_eq!(launch.difficulty, d);
    assert_eq!(launch.replay.as_deref(), Some(path.as_path()));
    assert_eq!(launch.rate, 1.0);
    assert!(!launch.auto);
    // A replay of a map the library does not have opens nothing.
    let stray = write_osr(dir.path(), "bob-play.osr", &"f".repeat(32), "bob");
    let err = launch_for(&lib, &stray).expect_err("a missing map must not open");
    assert!(err.ends_with("its map is not in your library"), "the refusal says why: {err:?}");
}

#[test]
fn the_folder_setting_and_the_flag_round_trip_and_the_flag_wins() {
    // Off by default.
    assert_eq!(osu_app::settings::Settings::default().watch_replays, None);
    // The saved folder (what the player writes by hand in settings.json, until
    // a panel row exists) comes back, and is saved under its own key.
    let json = serde_json::json!({"schema": 2, "watch_replays_folder": "/home/player/Replays"});
    let s = osu_app::settings::Settings::from_json(&json, &osu_app::settings::Settings::default());
    assert_eq!(s.watch_replays.as_deref(), Some("/home/player/Replays"));
    assert_eq!(s.to_json()["watch_replays_folder"], serde_json::json!("/home/player/Replays"));
    // An explicit empty/null clears it.
    let cleared = osu_app::settings::Settings::from_json(&serde_json::json!({"watch_replays_folder": null}), &s);
    assert_eq!(cleared.watch_replays, None);
    // The flag is parsed, and fills args ahead of the setting.
    let mut a = osu_app::args::parse(["--watch-replays", "/tmp/from-flag"].iter().map(|s| s.to_string())).unwrap();
    assert_eq!(a.watch_replays.as_deref(), Some(Path::new("/tmp/from-flag")));
    s.apply_to_args(&mut a);
    assert_eq!(a.watch_replays.as_deref(), Some(Path::new("/tmp/from-flag")), "the command line wins");
    let mut b = osu_app::args::parse(std::iter::empty()).unwrap();
    assert_eq!(b.watch_replays, None);
    s.apply_to_args(&mut b);
    assert_eq!(b.watch_replays.as_deref(), Some(Path::new("/home/player/Replays")), "the setting fills in");
    // No flag and no setting: still off.
    let mut c = osu_app::args::parse(std::iter::empty()).unwrap();
    osu_app::settings::Settings::default().apply_to_args(&mut c);
    assert_eq!(c.watch_replays, None);
}
