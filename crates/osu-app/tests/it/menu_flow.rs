//! The menu -> play -> menu cycle through the app's state machine, with no window and no sound device.

use osu_app::app::PlayEnd;
use osu_app::args;
use osu_app::loader;
use osu_app::screen_flow::{Build, Launch, PlayEnded, Screen, ScreenFlow, StableMenu};
use osu_library::Library;
use osu_menu::{Event, Key};
use std::path::Path;
use std::sync::Arc;
use crate::common::{root};

/// A lazer-style store in `dir` holding two reference maps as two sets.
pub(crate) fn fake_library(dir: &Path) -> Library {
    let mut sets = Vec::new();
    for (i, (name, title)) in [("catmull", "Alpha Song"), ("linear", "Beta Song")].iter().enumerate() {
        let bytes = std::fs::read(root().join("reference/maps").join(format!("{name}.osu"))).expect("reference map");
        let h = format!("{:064x}", i + 1);
        let p = dir.join("files").join(&h[0..1]).join(&h[0..2]);
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join(&h), &bytes).unwrap();
        sets.push(serde_json::json!({
            "online_id": i + 1, "title": title, "artist": "Tester", "creator": "me", "files": {},
            "difficulties": [{"difficulty_name": "Only", "md5": "m", "osu_sha256": h, "audio_file": "a.mp3",
                "background_file": "", "length_ms": 60000.0, "bpm": 180.0, "star_rating": 3.0}]
        }));
    }
    let index = serde_json::json!({"schema": 1, "files_root": dir.join("files"), "set_count": 2, "difficulty_count": 2, "sets": sets});
    let ip = dir.join("index.json");
    std::fs::write(&ip, index.to_string()).unwrap();
    Library::open(Some(&ip), &dir.join("songs")).unwrap()
}

fn key(list: &mut StableMenu, flow: &mut ScreenFlow, k: Key) -> Build {
    list.handle(flow, Event::Key(k))
}

/// Enter on a difficulty: the flow asks for the loader; this run has none, so the play starts straight away (the stable look).
fn enter(list: &mut StableMenu, flow: &mut ScreenFlow) -> Launch {
    let Build::Loader(loading) = key(list, flow, Key::Enter) else { panic!("Enter on a difficulty plays") };
    assert_eq!(flow.screen(), Screen::Loader);
    let Ok(Build::PlayNow(launch)) = flow.loader_unavailable(loading) else { panic!("a play with no loader starts at once") };
    launch
}

fn ended(flow: &mut ScreenFlow, end: PlayEnd) -> Build {
    flow.play_ended(PlayEnded { end, results: false, failure: None }).expect("the play was on")
}

#[test]
fn menu_play_menu_keeps_selection_and_options() {
    // No song words: the menu opens (this parse used to fail).
    let a = args::parse(std::iter::empty()).expect("no words is the menu");
    assert!(a.words.is_empty());
    let tmp = tempfile::tempdir().unwrap();
    let lib = Arc::new(fake_library(tmp.path()));
    let mut list = StableMenu::new(Arc::clone(&lib));
    let mut flow = ScreenFlow::new(a.mods);
    flow.song_select_ready().unwrap();
    assert_eq!(flow.screen(), Screen::SongSelect);

    // Pick the second set, speed 1.25, Hidden, AR 9.5.
    assert_eq!(key(&mut list, &mut flow, Key::Down), Build::Nothing);
    for _ in 0..5 {
        let _ = key(&mut list, &mut flow, Key::F(12));
    }
    let _ = key(&mut list, &mut flow, Key::F(5)); // HD
    for _ in 0..45 {
        let _ = key(&mut list, &mut flow, Key::F(8));
    }
    let chosen = list.menu.selection().unwrap();
    assert_eq!(lib.difficulty(chosen).unwrap().0.title, "Beta Song");
    assert_eq!(list.changes.len(), 1, "the selection change reached the stable list");

    let launch = enter(&mut list, &mut flow);
    assert_eq!(flow.screen(), Screen::Player);
    assert_eq!(flow.launch().map(|l| l.difficulty), Some(chosen));
    assert_eq!(launch.difficulty, chosen);
    assert_eq!(launch.rate, 1.25);
    assert!(launch.mods.hidden && !launch.mods.easy && !launch.mods.hard_rock);
    assert_eq!(launch.mods.overrides.ar, Some(9.5));
    // Events during the play go nowhere.
    assert_eq!(key(&mut list, &mut flow, Key::Enter), Build::Nothing);

    // The play loads with the chosen mods through the app's own load path.
    let mut play_args = a.clone();
    play_args.mods = launch.mods;
    play_args.rate = Some(launch.rate);
    let loaded = loader::load_difficulty(Arc::clone(&lib), launch.difficulty, &play_args, false).expect("loads");
    assert_eq!(loaded.map.difficulty.ar, 9.5);
    assert!(loaded.map.mods.hidden);
    assert!(!loaded.map.objects.is_empty());

    // Esc during play: back to the menu with the same selection and options.
    assert_eq!(ended(&mut flow, PlayEnd::Esc), Build::Menu);
    assert_eq!(flow.screen(), Screen::SongSelect);
    assert_eq!(list.menu.selection(), Some(chosen));
    assert_eq!(list.menu.options().speed, 1.25);
    assert_eq!(list.menu.options().ar, Some(9.5));
    let again = enter(&mut list, &mut flow);
    assert_eq!(again, launch);

    // The end of the map: the same way back.
    assert_eq!(ended(&mut flow, PlayEnd::Finished), Build::Menu);
    assert_eq!(list.menu.selection(), Some(chosen));
    // A closed window or --exit-after ends the program.
    enter(&mut list, &mut flow);
    assert_eq!(ended(&mut flow, PlayEnd::Closed), Build::Quit);
    flow = ScreenFlow::new(a.mods);
    enter(&mut list, &mut flow);
    assert_eq!(ended(&mut flow, PlayEnd::ExitAfter), Build::Quit);

    // Esc in the menu (search empty) never leaves the game, as in osu!: it only says how to quit.
    flow = ScreenFlow::new(a.mods);
    assert_eq!(key(&mut list, &mut flow, Key::Escape), Build::Nothing);
    assert!(flow.notice.is_some());
}

#[test]
fn command_line_mods_stay_and_the_menu_adds_to_them() {
    let a = args::parse(["--mods".to_string(), "HD".to_string(), "--ar".to_string(), "8".to_string()].into_iter()).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let lib = Arc::new(fake_library(tmp.path()));
    let mut list = StableMenu::new(Arc::clone(&lib));
    let mut flow = ScreenFlow::new(a.mods);
    let _ = key(&mut list, &mut flow, Key::F(5)); // HD again: the menu's own toggle, on top of the command line's
    let l = enter(&mut list, &mut flow);
    assert!(l.mods.hidden);
    assert_eq!(l.mods.overrides.ar, Some(8.0));
    assert_eq!(l.rate, 1.0);
}

#[test]
fn song_words_and_script_parse() {
    let a = args::parse(["freedom".to_string(), "dive".to_string()].into_iter()).unwrap();
    assert_eq!(a.words, ["freedom", "dive"]);
    let a = args::parse(["--menu-script".to_string(), "freedom dive,enter".to_string()].into_iter()).unwrap();
    assert_eq!(a.menu_script.unwrap(), ["freedom dive", "enter"]);
    // Listing and pictures still need a map to name.
    assert!(args::parse(["--list".to_string()].into_iter()).is_err());
    assert!(args::parse(["--png".to_string(), "x.png".to_string()].into_iter()).is_err());
}

#[test]
fn script_words_and_preview_time() {
    use osu_app::menu_screen::{preview_time, script_key};
    assert_eq!(script_key("Enter"), Some(Key::Enter));
    assert_eq!(script_key("f7"), Some(Key::F(7)));
    assert_eq!(script_key("f11"), None);
    assert_eq!(script_key("freedom dive"), None);
    assert_eq!(preview_time(b"[General]\nAudioFilename: a.mp3\nPreviewTime: 12345\n"), Some(12345.0));
    assert_eq!(preview_time(b"[General]\nPreviewTime: -1\n"), None);
    assert_eq!(preview_time(b"[General]\n"), None);
    // lazer: LegacyBeatmapDecoder moves the times of a format older than 5 by 24 ms.
    assert_eq!(preview_time(b"osu file format v4\n[General]\nPreviewTime: 1000\n"), Some(1024.0));
    assert_eq!(preview_time(b"osu file format v14\n[General]\nPreviewTime: 1000\n"), Some(1000.0));
}
