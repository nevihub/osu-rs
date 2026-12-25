//! Loading a play on a worker while the loader shows (`Game::load_play`, `Game::take_loaded`).

use super::*;
use crate::screen_flow::Screen;
use osu_library::{DifficultyRef, SetId};
use std::rc::Rc;
use winit::platform::windows::EventLoopBuilderExtWindows;

const LINEAR: usize = 0;
const LONG: usize = 1;
const CORRUPT: usize = 2;
const MISSING: usize = 3;

struct Rig {
    game: Game<'static, 'static>,
    audio: Rc<osu_audio::AudioEngine>,
    index: std::path::PathBuf,
    _device: osu_audio::FakeAudioDevice,
    _el: winit::event_loop::EventLoop<()>,
    _dir: tempfile::TempDir,
}

/// A game on its loader, the song-select preview playing, over two good maps, one that is no map and one whose file is gone.
fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    settings::set_file_for_tests(dir.path().join("settings.json"));
    let files = dir.path().join("files");
    let audio_file = include_bytes!("../../../../reference/maps/audio-samples/sample.mp3").as_slice();
    let write = |hash: &str, bytes: &[u8]| {
        let folder = files.join(&hash[..1]).join(&hash[..2]);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(hash), bytes).unwrap();
    };
    write(&"a".repeat(64), audio_file);
    let maps: [(&str, Option<&[u8]>); 4] = [
        ("linear", Some(include_bytes!("../../../../reference/maps/linear.osu"))),
        ("long_hard", Some(include_bytes!("../../../../reference/maps/long_hard.osu"))),
        ("corrupt", Some(b" \r\n\r\n")),
        ("missing", None),
    ];
    let difficulties: Vec<_> = maps.iter().enumerate().map(|(i, (name, bytes))| {
        let hash = (i + 1).to_string().repeat(64);
        if let Some(bytes) = bytes { write(&hash, bytes) }
        serde_json::json!({"difficulty_name": name, "md5": osu_core::golden::md5_hex(bytes.unwrap_or_default()), "osu_sha256": hash,
            "audio_file": "audio.mp3", "background_file": "", "length_ms": 60000.0, "bpm": 180.0, "star_rating": 3.0})
    }).collect();
    let index = dir.path().join("index.json");
    std::fs::write(&index, serde_json::json!({"schema": 1, "files_root": files, "set_count": 1, "difficulty_count": 4, "sets": [{
        "online_id": 1, "title": "Fixture", "artist": "Tester", "creator": "Tester",
        "files": {"audio.mp3": "a".repeat(64)}, "difficulties": difficulties}]}).to_string()).unwrap();
    let lib = Arc::new(Library::open(Some(&index), &dir.path().join("songs")).unwrap());
    let el = winit::event_loop::EventLoop::builder().with_any_thread(true).build().unwrap();
    let args = crate::args::parse(["--mute", "--no-raw-input"].map(str::to_owned).into_iter()).unwrap();
    let (engine, device) = osu_audio::AudioEngine::new_fake(osu_audio::AudioConfig::default(), osu_audio::FakeDeviceConfig::default());
    let audio = Rc::new(engine);
    audio.load_music(crate::wav_bytes(2, 44_100, 16, &vec![0; 3 * 44_100 * 4])).unwrap();
    audio.play();
    let list = Box::leak(Box::new(StableMenu::new(Arc::clone(&lib))));
    let menu = MenuApp::new(&lib, list, args.mods, Box::leak(Box::new(args.clone())), None, Some(Rc::clone(&audio)), None);
    let mut kit = Kit::default();
    kit.audio = Some(Rc::clone(&audio));
    let game = Game {
        menu: Some(menu), lib: Some(lib), play: None, first_play: None, kit, args: args.clone(),
        proxy: el.create_proxy(), window: None, started: false, failed: None,
        applied: settings::current(), watcher: settings::Watcher::new(), base_args: args,
        mods: ModifiersState::empty(), cursor_taps: Default::default(),
        solo_flow: ScreenFlow::standalone(), listing_wanted: false, skin_panel: Default::default(),
        scan_seen: None, scan_paused: false, stars: None, stars_taken: 0, pending: None, loading: None,
        loader_pick: None, focus: FocusGuard::default(), win_key: crate::input_modes::WinKeyBlocker::new(), cursor_confiner: crate::input_modes::CursorConfiner::new(), focused: true,
        visibility: crate::pacing::Visibility::default(),
        replay_watch: None, replay_lib: None, play_housekeeping: None, window_size: None,
    };
    Rig { game, audio, index, _device: device, _el: el, _dir: dir }
}

fn launch(index: usize) -> Launch {
    Launch { difficulty: DifficultyRef { set: SetId(0), index }, mods: Default::default(), extras: Default::default(), rate: 1.0, auto: false, replay: None, practice: None, quick_restart: false }
}

impl Rig {
    /// The loader comes up for `launch` and asks for its play.
    fn ask(&mut self, launch: Launch) {
        let menu = self.game.menu.as_mut().unwrap();
        if menu.screens.screen() != Screen::Loader {
            assert!(matches!(menu.screens.watch_replay(launch.clone()), Ok(Build::Loader(_))));
        }
        self.game.load_play(launch);
        assert!(self.game.preparing() && self.game.pending.is_none(), "the worker has it, not the window thread");
    }

    /// Loop turns until the worker's play is in, or its error dealt with.
    fn wait(&mut self) {
        let until = Instant::now() + Duration::from_secs(20);
        while self.game.loading.is_some() {
            assert!(Instant::now() < until, "the worker never answered");
            self.game.take_loaded();
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// The three-second preview is still the engine's music.
    fn has_preview(&self) -> bool {
        (self.audio.music_progress().unwrap().duration_ms - 3_000.0).abs() < 1.0
    }

    fn prepared(&self) -> String {
        self.game.pending.as_ref().expect("a prepared play").prepared()
    }

    fn failed_back_to_song_select(&mut self, index: usize) {
        self.ask(launch(index));
        self.wait();
        let screens = &self.game.menu.as_ref().unwrap().screens;
        assert!(self.game.pending.is_none() && !self.game.preparing());
        assert_eq!(screens.screen(), Screen::SongSelect);
        assert!(screens.notice.is_some(), "the player is told why");
        assert!(self.has_preview(), "the map's music never got in");
    }
}

#[test]
fn the_worker_prepares_the_same_play_as_the_window_thread() {
    let mut rig = rig();
    for index in [LINEAR, LONG] {
        for (rate, mods) in [(1.0, "HR"), (1.5, "DT+HD")] {
            let mods = osu_core::Mods { rate, hard_rock: mods == "HR", hidden: mods != "HR", ..Default::default() };
            let launch = Launch { mods, rate, auto: index == LONG, ..launch(index) };
            let mut here = rig.game.prepare_play(launch.clone(), Instant::now(), true).unwrap();
            rig.ask(launch);
            rig.wait();
            assert_eq!(rig.prepared(), here.prepared());
            assert!(!rig.game.pending.as_ref().unwrap().loader_toggles_changed());
            assert!(rig.audio.is_playing(), "the preview plays on under the loader");
            here.abandon(&mut rig.game.kit);
            rig.game.pending.take().unwrap().abandon(&mut rig.game.kit);
        }
    }
}

#[test]
fn leaving_the_loader_while_the_worker_reads_drops_its_play() {
    let mut rig = rig();
    for pause_ms in [0, 1, 5, 200] {
        let was_playing = rig.audio.is_playing();
        rig.ask(launch(LONG));
        std::thread::sleep(Duration::from_millis(pause_ms));
        assert_eq!(rig.audio.is_playing(), was_playing, "reading beside the preview leaves it alone");
        rig.game.cancel_load();
        assert!(!rig.game.preparing());
        std::thread::sleep(Duration::from_millis(60));
        rig.game.take_loaded();
        assert!(rig.game.pending.is_none(), "a late answer goes nowhere");
        assert!(rig.has_preview());
    }
    // and the next pick loads as ever
    rig.ask(launch(LINEAR));
    rig.wait();
    assert!(rig.prepared().contains("[linear]"));
}

#[test]
fn a_quick_retry_replaces_a_read_that_still_runs() {
    let mut rig = rig();
    for _ in 0..5 {
        rig.ask(launch(LONG));
        rig.ask(launch(LINEAR));
        rig.ask(Launch { quick_restart: true, rate: 1.25, mods: osu_core::Mods { rate: 1.25, ..Default::default() }, ..launch(LINEAR) });
        rig.wait();
        let made = rig.prepared();
        assert!(made.contains("[linear]") && made.contains("rate 1.25") && made.contains("intro skip true"), "the last one asked for: {made}");
        rig.game.pending.take().unwrap().abandon(&mut rig.game.kit);
    }
}

#[test]
fn settings_changed_while_the_worker_reads_reach_the_play() {
    let mut rig = rig();
    rig.ask(launch(LINEAR));
    rig.wait();
    let before = rig.prepared();
    rig.game.pending.take().unwrap().abandon(&mut rig.game.kit);
    rig.ask(launch(LINEAR));
    let toggled = !settings::beatmap_skins();
    settings::update_live(|s| {
        s.offset_ms += 37.0;
        s.beatmap_skins = toggled;
    });
    rig.wait();
    assert_ne!(rig.prepared(), before, "the new global offset is in the play");
    // the toggle is either in the play or makes `Start` build it again, never lost
    let play = rig.game.pending.as_ref().unwrap();
    assert!(play.loader_toggles_changed() || play.built_with_skins(toggled));
    // speed and mods come with the launch: another one is another load
    rig.ask_again(Launch { rate: 0.75, mods: osu_core::Mods { rate: 0.75, easy: true, ..Default::default() }, ..launch(LINEAR) });
    rig.wait();
    assert!(rig.prepared().contains("rate 0.75"));
}

impl Rig {
    fn ask_again(&mut self, launch: Launch) {
        self.game.cancel_load();
        self.ask(launch);
    }
}

#[test]
fn a_missing_or_corrupt_map_goes_back_to_song_select_with_the_reason() {
    let mut rig = rig();
    rig.failed_back_to_song_select(MISSING);
    rig.failed_back_to_song_select(CORRUPT);
    // a worker that dies answers too
    rig.ask(launch(LINEAR));
    rig.game.loading.as_mut().unwrap().done = std::sync::mpsc::channel().1;
    rig.wait();
    assert!(rig.game.pending.is_none() && rig.game.menu.as_ref().unwrap().screens.notice.is_some());
    // and a good map still loads after them
    rig.ask(launch(LINEAR));
    rig.wait();
    assert!(rig.game.pending.is_some());
}

/// `osu-app <words>`: no menu, no loader; the play is made whole before the window shows it.
#[test]
fn a_map_named_on_the_command_line_is_prepared_at_once() {
    let mut rig = rig();
    let words = ["--mute", "--no-raw-input", "--rate", "1.5", "--index", rig.index.to_str().unwrap(), "linear"];
    let args = crate::args::parse(words.map(str::to_owned).into_iter()).unwrap();
    let loaded = loader::load(&args, true).unwrap().expect("a map");
    let ahead = app::Ahead::read(with_settings(&args), loaded, false).unwrap();
    let play = app::new_play(rig.game.proxy.clone(), ahead, false, &mut rig.game.kit, false).unwrap();
    let made = play.prepared();
    assert!(made.contains("[linear]") && made.contains("rate 1.5") && made.contains("None sounds true"), "{made}");
    assert!(rig.audio.music_progress().unwrap().duration_ms > 60_000.0 && !rig.audio.is_playing(), "the map's music is in the engine, waiting for the start");
}
