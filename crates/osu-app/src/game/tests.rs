#[cfg(all(test, windows))]
mod prepare_play_tests {
    use super::super::*;
    use osu_library::{DifficultyRef, SetId};
    use std::rc::Rc;
    use winit::platform::windows::EventLoopBuilderExtWindows;

    #[test]
    fn prepare_play_blocks_until_the_map_and_audio_are_ready() {
        let dir = tempfile::tempdir().unwrap();
        let files = dir.path().join("files");
        let maps: [(&str, &[u8]); 2] = [
            ("linear", include_bytes!("../../../../reference/maps/linear.osu")),
            ("long_hard", include_bytes!("../../../../reference/maps/long_hard.osu")),
        ];
        let mut difficulties = Vec::new();
        let audio_hash = "a".repeat(64);
        let write_file = |hash: &str, bytes: &[u8]| {
            let folder = files.join(&hash[..1]).join(&hash[..2]);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(hash), bytes).unwrap();
        };
        write_file(&audio_hash, include_bytes!("../../../../reference/maps/audio-samples/sample.mp3"));
        for (i, (name, bytes)) in maps.iter().enumerate() {
            let hash = (i + 1).to_string().repeat(64);
            write_file(&hash, bytes);
            difficulties.push(serde_json::json!({
                "difficulty_name": name, "md5": osu_core::golden::md5_hex(bytes), "osu_sha256": hash,
                "audio_file": "audio.mp3", "background_file": "", "length_ms": 60000.0, "bpm": 180.0, "star_rating": 3.0
            }));
        }
        let index = serde_json::json!({"schema": 1, "files_root": files, "set_count": 1, "difficulty_count": 2, "sets": [{
            "online_id": 1, "title": "Fixture", "artist": "Tester", "creator": "Tester",
            "files": {"audio.mp3": audio_hash}, "difficulties": difficulties
        }]});
        let index_path = dir.path().join("index.json");
        std::fs::write(&index_path, index.to_string()).unwrap();
        let lib = Arc::new(Library::open(Some(&index_path), &dir.path().join("songs")).unwrap());
        let el = winit::event_loop::EventLoop::builder().with_any_thread(true).build().unwrap();
        let args = crate::args::parse(["--mute", "--no-raw-input"].map(str::to_owned).into_iter()).unwrap();
        let (engine, _device) = osu_audio::AudioEngine::new_fake(osu_audio::AudioConfig::default(), osu_audio::FakeDeviceConfig::default());
        let audio = Rc::new(engine);
        let mut kit = Kit::default();
        kit.audio = Some(Rc::clone(&audio));
        let mut game = Game {
            #[cfg(target_os = "macos")]
            opening: None,
            menu: None, lib: Some(lib), play: None, first_play: None, kit, args: args.clone(),
            proxy: el.create_proxy(), window: None, started: false, failed: None,
            applied: settings::current(), watcher: settings::Watcher::new(), base_args: args,
            mods: ModifiersState::empty(),
            cursor_taps: Default::default(),
            solo_flow: ScreenFlow::standalone(), listing_wanted: false, skin_panel: Default::default(),
            scan_seen: None, scan_paused: false, stars: None, stars_taken: 0, pending: None, loading: None,
            loader_pick: None, focus: FocusGuard::default(), win_key: crate::input_modes::WinKeyBlocker::new(), cursor_confiner: crate::input_modes::CursorConfiner::new(), focused: true,
        visibility: crate::pacing::Visibility::default(),
            replay_watch: None,
            replay_lib: None,
            play_housekeeping: None,
            window_size: None,
        };
        for (index, (name, _)) in maps.iter().enumerate() {
            let launch = Launch { difficulty: DifficultyRef { set: SetId(0), index }, mods: Default::default(), extras: Default::default(), rate: 1.0, auto: false, replay: None, practice: None, quick_restart: false };
            let started = Instant::now();
            let mut play = game.prepare_play(launch, started, false).unwrap();
            let elapsed = started.elapsed();
            assert!(audio.music_progress().is_some());
            println!("prepare_play {name}: {:.3} ms, same synchronous path as baseline", elapsed.as_secs_f64() * 1e3);
            play.abandon(&mut game.kit);
        }
    }

    /// The loader rule (lazer: `PlayerLoader.contentIn` filters the preview track, `OnSuspending` stops it):
    /// preparing the play for the loader must leave the song-select preview playing on the shared engine,
    /// with the loader's low-pass on it, and the play's own music installs only when the play starts.
    #[test]
    fn a_loader_prepared_play_leaves_the_preview_playing() {
        let dir = tempfile::tempdir().unwrap();
        let files = dir.path().join("files");
        let bytes = include_bytes!("../../../../reference/maps/linear.osu").as_slice();
        let audio_hash = "a".repeat(64);
        let hash = "1".repeat(64);
        let write_file = |hash: &str, bytes: &[u8]| {
            let folder = files.join(&hash[..1]).join(&hash[..2]);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(hash), bytes).unwrap();
        };
        write_file(&audio_hash, include_bytes!("../../../../reference/maps/audio-samples/sample.mp3"));
        write_file(&hash, bytes);
        let index = serde_json::json!({"schema": 1, "files_root": files, "set_count": 1, "difficulty_count": 1, "sets": [{
            "online_id": 1, "title": "Fixture", "artist": "Tester", "creator": "Tester",
            "files": {"audio.mp3": audio_hash}, "difficulties": [{"difficulty_name": "linear", "md5": osu_core::golden::md5_hex(bytes), "osu_sha256": hash,
                "audio_file": "audio.mp3", "background_file": "", "length_ms": 60000.0, "bpm": 180.0, "star_rating": 3.0}]
        }]});
        let index_path = dir.path().join("index.json");
        std::fs::write(&index_path, index.to_string()).unwrap();
        let lib = Arc::new(Library::open(Some(&index_path), &dir.path().join("songs")).unwrap());
        let el = winit::event_loop::EventLoop::builder().with_any_thread(true).build().unwrap();
        let args = crate::args::parse(["--mute", "--no-raw-input"].map(str::to_owned).into_iter()).unwrap();
        let (engine, _device) = osu_audio::AudioEngine::new_fake(osu_audio::AudioConfig::default(), osu_audio::FakeDeviceConfig::default());
        let audio = Rc::new(engine);
        // The preview is playing on the shared engine, as song select left it.
        audio.load_music(include_bytes!("../../../../reference/maps/audio-samples/sample.mp3").to_vec()).unwrap();
        audio.play();
        let preview_ms = audio.music_progress().expect("preview installed").duration_ms;
        assert!(audio.is_playing(), "the preview is playing");
        // The loader's low-pass (lazer: PlayerLoader.contentIn `lowPassFilter.CutoffTo(1000, 650, OutQuint)`).
        crate::track_fx::loader_filter(osu_lazer::track_audio::LoaderFilter::LowPass { cutoff: 1000, duration: 0.0, easing: osu_ui::Easing::None });
        crate::track_fx::apply(&audio);
        let mut list = StableMenu::new(Arc::clone(&lib));
        let menu_args = args.clone();
        let menu = MenuApp::new(&lib, &mut list, args.mods, &menu_args, None, Some(Rc::clone(&audio)), None);
        let mut kit = Kit::default();
        kit.audio = Some(Rc::clone(&audio));
        let mut game = Game {
            #[cfg(target_os = "macos")]
            opening: None,
            menu: Some(menu), lib: Some(Arc::clone(&lib)), play: None, first_play: None, kit, args: args.clone(),
            proxy: el.create_proxy(), window: None, started: false, failed: None,
            applied: settings::current(), watcher: settings::Watcher::new(), base_args: args,
            mods: ModifiersState::empty(),
            cursor_taps: Default::default(),
            solo_flow: ScreenFlow::standalone(), listing_wanted: false, skin_panel: Default::default(),
            scan_seen: None, scan_paused: false, stars: None, stars_taken: 0, pending: None, loading: None,
            loader_pick: None, focus: FocusGuard::default(), win_key: crate::input_modes::WinKeyBlocker::new(), cursor_confiner: crate::input_modes::CursorConfiner::new(), focused: true,
        visibility: crate::pacing::Visibility::default(),
            replay_watch: None,
            replay_lib: None,
            play_housekeeping: None,
            window_size: None,
        };
        let launch = Launch { difficulty: DifficultyRef { set: SetId(0), index: 0 }, mods: Default::default(), extras: Default::default(), rate: 1.0, auto: false, replay: None, practice: None, quick_restart: false };
        let mut play = game.prepare_play(launch, Instant::now(), true).expect("the play prepares");
        assert!(audio.is_playing(), "preparing the play must not stop the preview the loader is filtering");
        let now_ms = audio.music_progress().expect("music still installed").duration_ms;
        assert!((now_ms - preview_ms).abs() < 1.0, "the preview is still the installed music ({now_ms} ms, preview {preview_ms} ms)");
        // Back from the loader: the prepared play is dropped beside the still-playing preview.
        play.abandon(&mut game.kit);
        assert!(audio.is_playing(), "dropping the prepared play leaves the preview playing");
        crate::track_fx::loader_filter(osu_lazer::track_audio::LoaderFilter::Remove);
        crate::track_fx::apply(&audio);
    }

    /// Three seconds of 440 Hz as a WAV: the preview stand-in (its length is unmistakably not the map's).
    fn sine_wav_3s() -> Vec<u8> {
        let rate = 44_100u32;
        let frames = 3 * rate as usize;
        let mut data = Vec::with_capacity(frames * 4);
        for i in 0..frames {
            let s = ((2.0 * std::f64::consts::PI * 440.0 * i as f64 / f64::from(rate)).sin() * 8000.0) as i16;
            data.extend_from_slice(&s.to_le_bytes());
            data.extend_from_slice(&s.to_le_bytes());
        }
        crate::wav_bytes(2, rate, 16, &data)
    }

    /// The other half of the loader rule: when the prepared play is pushed (`Build::Start`), the preview
    /// track stops and the play's music — decoded beside it — installs and plays from the play's start.
    // lazer: PlayerLoader.OnSuspending (Track.Stop before the filters come off; the Player takes over).
    // `#[allow(deprecated)]`: a test's event loop never runs, so `ActiveEventLoop` is not available for
    // the one window this needs; `EventLoop::create_window` is only deprecated in its favour.
    #[allow(deprecated)]
    #[test]
    fn a_loader_prepared_play_installs_its_music_at_attach() {
        let dir = tempfile::tempdir().unwrap();
        let files = dir.path().join("files");
        let bytes = include_bytes!("../../../../reference/maps/linear.osu").as_slice();
        let audio_hash = "a".repeat(64);
        let hash = "1".repeat(64);
        let write_file = |hash: &str, bytes: &[u8]| {
            let folder = files.join(&hash[..1]).join(&hash[..2]);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join(hash), bytes).unwrap();
        };
        write_file(&audio_hash, include_bytes!("../../../../reference/maps/audio-samples/sample.mp3"));
        write_file(&hash, bytes);
        let index = serde_json::json!({"schema": 1, "files_root": files, "set_count": 1, "difficulty_count": 1, "sets": [{
            "online_id": 1, "title": "Fixture", "artist": "Tester", "creator": "Tester",
            "files": {"audio.mp3": audio_hash}, "difficulties": [{"difficulty_name": "linear", "md5": osu_core::golden::md5_hex(bytes), "osu_sha256": hash,
                "audio_file": "audio.mp3", "background_file": "", "length_ms": 60000.0, "bpm": 180.0, "star_rating": 3.0}]
        }]});
        let index_path = dir.path().join("index.json");
        std::fs::write(&index_path, index.to_string()).unwrap();
        let lib = Arc::new(Library::open(Some(&index_path), &dir.path().join("songs")).unwrap());
        let el = winit::event_loop::EventLoop::builder().with_any_thread(true).build().unwrap();
        let args = crate::args::parse(["--mute", "--no-raw-input"].map(str::to_owned).into_iter()).unwrap();
        let (engine, _device) = osu_audio::AudioEngine::new_fake(osu_audio::AudioConfig::default(), osu_audio::FakeDeviceConfig::default());
        let audio = Rc::new(engine);
        audio.load_music(sine_wav_3s()).unwrap();
        audio.play();
        assert!((audio.music_progress().unwrap().duration_ms - 3_000.0).abs() < 1.0, "the 3 s preview is installed");
        let mut list = StableMenu::new(Arc::clone(&lib));
        let menu_args = args.clone();
        let menu = MenuApp::new(&lib, &mut list, args.mods, &menu_args, None, Some(Rc::clone(&audio)), None);
        let mut kit = Kit::default();
        kit.audio = Some(Rc::clone(&audio));
        let mut game = Game {
            #[cfg(target_os = "macos")]
            opening: None,
            menu: Some(menu), lib: Some(Arc::clone(&lib)), play: None, first_play: None, kit, args: args.clone(),
            proxy: el.create_proxy(), window: None, started: false, failed: None,
            applied: settings::current(), watcher: settings::Watcher::new(), base_args: args,
            mods: ModifiersState::empty(),
            cursor_taps: Default::default(),
            solo_flow: ScreenFlow::standalone(), listing_wanted: false, skin_panel: Default::default(),
            scan_seen: None, scan_paused: false, stars: None, stars_taken: 0, pending: None, loading: None,
            loader_pick: None, focus: FocusGuard::default(), win_key: crate::input_modes::WinKeyBlocker::new(), cursor_confiner: crate::input_modes::CursorConfiner::new(), focused: true,
        visibility: crate::pacing::Visibility::default(),
            replay_watch: None,
            replay_lib: None,
            play_housekeeping: None,
            window_size: None,
        };
        let launch = Launch { difficulty: DifficultyRef { set: SetId(0), index: 0 }, mods: Default::default(), extras: Default::default(), rate: 1.0, auto: false, replay: None, practice: None, quick_restart: false };
        let mut play = game.prepare_play(launch, Instant::now(), true).expect("the play prepares");
        assert!(audio.is_playing(), "the preview is still playing behind the loader");
        // The loader suspends (`Build::Start`): the menu stops the preview track, the play attaches.
        let _ = game.menu.as_mut().unwrap().loader_started();
        assert!(!audio.is_playing(), "the preview stopped as the loader suspended");
        let window = Arc::new(el.create_window(Window::default_attributes().with_visible(false).with_title("osu-rs test")).expect("a window"));
        let renderer = pollster::block_on(osu_render::Renderer::new_offscreen(1280, 720, Default::default())).expect("an offscreen renderer");
        play.attach(window, renderer, &mut game.kit).expect("the play attaches");
        let progress = audio.music_progress().expect("the play's music is installed");
        assert!(progress.duration_ms > 60_000.0, "the map's track (not the 3 s preview) is installed: {} ms", progress.duration_ms);
        // lazer: Player.OnEntering and GameplayClockContainer.Start hold the new track
        // until SchedulerAfterChildren runs on the first visible player frame.
        if crate::lazer_select::wanted() && !crate::settings::fast_mode() {
            assert!(!audio.is_playing(), "a hidden player cannot advance the newly installed track");
            for (elapsed, playing) in [(250.0, false), (254.0, true)] {
                let (scale, alpha) = crate::frame::player_entry(elapsed);
                play.finish_player_entry(crate::frame::PlayerTransform { scale, alpha });
                assert_eq!(audio.is_playing(), playing, "player at {elapsed} ms");
            }
        }
        assert!(audio.is_playing(), "the play's music is playing from its start");
        let _ = play.detach(&mut game.kit, None);
    }
}
