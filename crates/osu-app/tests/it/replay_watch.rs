//! Hand-worked tests for the replay folder watcher (`osu_app::replay_watch`):
//! a fake clock and a hand-made lookup (and, where the library itself is the
//! thing under test, a one-set fake library), so every expected line below
//! is written out by hand, not read back from the code under test. Each test
//! polls its own unique temp folder and changes no environment variable.

use osu_app::replay_watch::{difficulty_for_md5, launch_for, title_for_md5, Event, Found, Watcher, POLL_INTERVAL_MS};
use osu_library::Library;
use std::path::{Path, PathBuf};

/// The map the hand lookup knows, by its (lowercase) MD5.
const KNOWN_MD5: &str = "0123456789abcdef0123456789abcdef";
/// The title the hand lookup gives that map.
const KNOWN_TITLE: &str = "Tester - Fixture [Insane]";

fn lookup(md5: &str) -> Option<String> {
    // The library stores MD5s in either case; matching ignores case.
    md5.eq_ignore_ascii_case(KNOWN_MD5).then(|| KNOWN_TITLE.to_string())
}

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

/// Polls at `now_ms` with the hand lookup.
fn poll(w: &mut Watcher, now_ms: u64) -> Vec<Event> {
    w.poll(now_ms, &lookup)
}

/// The one `Found` in `events` (asserting there is exactly one event).
fn one_found(events: &[Event]) -> &Found {
    assert_eq!(events.len(), 1, "expected one event, got {events:?}");
    match &events[0] {
        Event::Found(f) => f,
        Event::Error(e) => panic!("expected a found replay, got error {e:?}"),
    }
}

#[test]
fn files_present_at_start_are_not_reported() {
    let dir = tempfile::tempdir().unwrap();
    let old = write_osr(dir.path(), "old.osr", KNOWN_MD5, "alice");
    let mut w = Watcher::new(dir.path());
    for now in [0, 1000, 2000] {
        assert_eq!(poll(&mut w, now), vec![], "poll at {now} ms reported a pre-existing file");
    }
    assert!(w.seen().contains(&old), "the pre-existing file was seeded as seen");
}

#[test]
fn a_new_file_is_reported_once_and_only_after_two_equal_size_polls() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = Watcher::new(dir.path());
    assert_eq!(poll(&mut w, 0), vec![], "the seeding poll");
    let path = write_osr(dir.path(), "alice-play.osr", KNOWN_MD5, "alice");
    // First sighting: remembered, not yet reported.
    assert_eq!(poll(&mut w, POLL_INTERVAL_MS), vec![], "first sighting must not report");
    // A poll inside the interval is gated by the clock and reports nothing.
    assert_eq!(poll(&mut w, POLL_INTERVAL_MS + 500), vec![], "a poll inside the interval must not report");
    // The second poll at the same size reports it, once.
    let events = poll(&mut w, 2 * POLL_INTERVAL_MS);
    let f = one_found(&events);
    assert_eq!(f.path, path);
    assert_eq!(f.username, "alice");
    assert_eq!(f.beatmap_md5, KNOWN_MD5);
    assert_eq!(f.title.as_deref(), Some(KNOWN_TITLE));
    assert_eq!(f.notification_text(), "New replay: alice on Tester - Fixture [Insane] - click to watch");
    assert_eq!(poll(&mut w, 3 * POLL_INTERVAL_MS), vec![], "reported only once");
}

#[test]
fn a_file_still_growing_is_not_reported_until_its_size_stabilises() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = Watcher::new(dir.path());
    assert_eq!(poll(&mut w, 0), vec![]);
    let full = osr_bytes(KNOWN_MD5, "alice");
    let path = dir.path().join("growing.osr");
    // Written in three pieces, a poll after each: never two equal sizes.
    std::fs::write(&path, &full[..full.len() / 3]).unwrap();
    assert_eq!(poll(&mut w, 1000), vec![]);
    std::fs::write(&path, &full[..2 * full.len() / 3]).unwrap();
    assert_eq!(poll(&mut w, 2000), vec![], "the size changed, so no report");
    std::fs::write(&path, &full).unwrap();
    assert_eq!(poll(&mut w, 3000), vec![], "first poll at the final size");
    let events = poll(&mut w, 4000);
    assert_eq!(one_found(&events).path, path, "reported once the size held still");
}

#[test]
fn a_non_osr_file_is_ignored_and_a_broken_osr_gives_one_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = Watcher::new(dir.path());
    assert_eq!(poll(&mut w, 0), vec![]);
    // A text file that merely holds replay bytes is not a replay drop.
    std::fs::write(dir.path().join("notes.txt"), osr_bytes(KNOWN_MD5, "alice")).unwrap();
    std::fs::write(dir.path().join("broken.osr"), b"not a replay at all").unwrap();
    assert_eq!(poll(&mut w, 1000), vec![], "first sighting of the broken file");
    let events = poll(&mut w, 2000);
    assert_eq!(events.len(), 1, "exactly one event for the broken file, got {events:?}");
    match &events[0] {
        Event::Error(e) => assert!(e.starts_with("broken.osr:"), "the error names the file: {e:?}"),
        other => panic!("expected the one error, got {other:?}"),
    }
    assert_eq!(poll(&mut w, 3000), vec![], "the error is not repeated");
    assert!(!w.seen().iter().any(|p| p.extension().is_some_and(|e| e == "txt")), "the text file was never taken for a replay");
}

#[test]
fn a_deleted_folder_gives_one_error_and_recovers_when_it_returns() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("replays");
    std::fs::create_dir(&folder).unwrap();
    let mut w = Watcher::new(&folder);
    assert_eq!(poll(&mut w, 0), vec![], "seeding on the empty folder");
    std::fs::remove_dir_all(&folder).unwrap();
    let events = poll(&mut w, 1000);
    assert_eq!(events.len(), 1, "one error for the missing folder, got {events:?}");
    match &events[0] {
        Event::Error(e) => assert!(e.starts_with("Cannot watch replay folder "), "the error says what is wrong: {e:?}"),
        other => panic!("expected the folder error, got {other:?}"),
    }
    assert_eq!(poll(&mut w, 2000), vec![], "the folder error is not repeated while it stays gone");
    // The folder returns with a fresh replay in it: noticed after two polls.
    std::fs::create_dir(&folder).unwrap();
    let path = write_osr(&folder, "back.osr", KNOWN_MD5, "carol");
    assert_eq!(poll(&mut w, 3000), vec![]);
    let events = poll(&mut w, 4000);
    assert_eq!(one_found(&events).path, path);
}

#[test]
fn a_replay_whose_map_is_missing_gives_the_not_in_library_result() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = Watcher::new(dir.path());
    assert_eq!(poll(&mut w, 0), vec![]);
    write_osr(dir.path(), "bob-play.osr", &"f".repeat(32), "bob");
    assert_eq!(poll(&mut w, 1000), vec![]);
    let events = poll(&mut w, 2000);
    let f = one_found(&events);
    assert_eq!(f.username, "bob");
    assert_eq!(f.title, None, "no library difficulty has that MD5");
    assert_eq!(f.notification_text(), "New replay: bob - its map is not in your library");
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
fn matching_a_replay_to_the_library_by_its_md5() {
    let dir = tempfile::tempdir().unwrap();
    let lib = tiny_library(dir.path(), KNOWN_MD5);
    // The replay's lowercase MD5 finds the difficulty stored uppercase.
    assert_eq!(title_for_md5(&lib, KNOWN_MD5).as_deref(), Some(KNOWN_TITLE));
    let d = difficulty_for_md5(&lib, KNOWN_MD5).expect("the difficulty is found");
    assert_eq!((d.set.0, d.index), (0, 0));
    assert_eq!(difficulty_for_md5(&lib, &"f".repeat(32)), None);
    assert_eq!(title_for_md5(&lib, &"f".repeat(32)), None);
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
fn polling_leaves_the_folders_contents_and_times_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let old = write_osr(dir.path(), "old.osr", KNOWN_MD5, "alice");
    let note = dir.path().join("note.txt");
    std::fs::write(&note, b"hello").unwrap();
    let snapshot = |p: &Path| (std::fs::read(p).unwrap(), std::fs::metadata(p).unwrap().modified().unwrap());
    let (old_bytes, old_time) = snapshot(&old);
    let (note_bytes, note_time) = snapshot(&note);
    let mut w = Watcher::new(dir.path());
    assert_eq!(poll(&mut w, 0), vec![]);
    let new = write_osr(dir.path(), "new.osr", KNOWN_MD5, "alice");
    let (new_bytes, new_time) = snapshot(&new);
    for now in [1000, 2000, 3000] {
        let _ = poll(&mut w, now);
    }
    // Nothing the watcher touched: same names, same bytes, same modified times.
    let mut names: Vec<String> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    assert_eq!(names, ["new.osr", "note.txt", "old.osr"]);
    assert_eq!(snapshot(&old), (old_bytes, old_time));
    assert_eq!(snapshot(&note), (note_bytes, note_time));
    assert_eq!(snapshot(&new), (new_bytes, new_time));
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
