use super::*;
use crate::timed::{Button, InputKind, TimedInput};
use winit::event::MouseButton;

pub(super) fn test_app_with_map(osu_text: &[u8]) -> (App, Box<dyn std::any::Any>) {
    test_app_with_mods(osu_text, Mods::none())
}

pub(super) fn test_app_with_mods(osu_text: &[u8], mods: Mods) -> (App, Box<dyn std::any::Any>) {
    let map = Arc::new(osu_core::load_playable(osu_text, &mods).unwrap());
    let pf = Playfield::new(Arc::clone(&map));
    let (audio, dev) = osu_audio::AudioEngine::new_fake(osu_audio::AudioConfig::default(), osu_audio::FakeDeviceConfig::default());
    let audio = Rc::new(audio);
    let clock = audio.clock();
    let judge: Box<dyn Judging> = Box::new(PlayMode::new(Arc::clone(&map)));
    let mut args = crate::args::parse(std::iter::empty()).unwrap();
    args.mods = mods;
    let now = Instant::now();
    let first = pf.first_hit_ms();
    let lead_in = pf.lead_in_ms();
    let app = App {
        args,
        pf,
        audio,
        clock,
        judge,
        play: true,
        map_info: MapInfo {
            osu_bytes: Arc::from(osu_text),
            md5: String::new(),
            title: String::new(),
            diff_name: String::new(),
            set_id: None,
            creator: String::new(),
            skin: None,
        },
        mod_list: crate::legacy::overlay::ModList::default(),
        mods,
        sound: PlaySounds {
            settings: crate::sounds::AudioSettings::default(),
            plan: None,
            player: None,
            ahead: None,
            beats: None,
            buf: Vec::new(),
            blocked_buf: Vec::new(),
            fail: None,
        },
        section: SectionLoop::new(),
        notice: None,
        pending_import_notices: Vec::new(),
        music: PlayMusic {
            gate: MusicGate::new(true, 0.0),
            load_started: now,
            pending: None,
            length_ms: 60_000.0,
            pitch_kept: true,
            pitch_manual: false,
            fail_pitch_restore: None,
        },
        marks: StartMarks {
            pick_at: None,
            first_frame_noted: false,
            first_music_noted: false,
        },
        feed: InputFeed {
            mouse_buttons: true,
            raw_dropped_base: 0,
            raw: None,
            sens: SensState::default(),
            qpc: QpcBase::new(),
            feeder: Feeder::new(),
            frame_mouse: Vec::new(),
            events: Vec::with_capacity(DRAIN_BATCH),
        },
        show_ur: false,
        fail_at: None,
        holds: HeldActions {
            retry: crate::play_keys::RetryHold::default(),
            pause: crate::play_keys::RetryHold::default(),
            mouse: None,
            confirm: None,
        },
        built: BuiltWith {
            warmed_for: None,
            skins: true,
            colours: true,
            hitsounds: true,
        },
        watch: ReplayWatch {
            replay: None,
            user_rate: 1.0,
            before_fast_forward: None,
            passes: Vec::new(),
            menus: None,
            ahead: None,
            message: None,
            stats: crate::replay_stats::ReplayStatsHolder::empty(),
        },
        checks: Default::default(),
        misses: Default::default(),
        debug: false,
        trail: Trail::new(),
        timing: PlayOffsets {
            offsets: Offsets::default(),
            platform_ms: 0.0,
            changed_at: None,
            store: OffsetStore::default(),
            siblings: Vec::new(),
        },
        key_overlay: crate::legacy::overlay::KeyOverlay::new(),
        board: Scoreboard {
            show: false,
            scores: Arc::from(Vec::new()),
            version: 0,
        },
        modifiers: ModifierKeys {
            alt: false,
            ctrl: false,
            shift: false,
        },
        prewarm: None,
        skin_failed: false,
        results: ResultsState {
            shown: false,
            completed_at: None,
            handoff: None,
            summary: None,
            life: Vec::new(),
            geki_katu: (0, 0),
            played: String::new(),
        },
        entry: LoaderExit {
            outgoing: None,
            unused: None,
            practice: crate::frame::PracticeEntry::new(first, lead_in),
        },
        score: ScoreState {
            scorable: true,
            scorable_base: true,
            start_rate: 1.0,
            saved: false,
            new_best: false,
        },
        assets: Assets::default(),
        legacy: None,
        lazer_hud: None,
        lazer_field: None,
        window: None,
        renderer: None,
        scene: Scene::new(),
        input: InputFrame::default(),
        rate: 1.0,
        pause: PauseState {
            flow: PauseFlow::Playing,
            last_at: None,
        },
        lead_in,
        start: now,
        pace: FramePace {
            #[cfg(windows)]
            frame_waiter: Default::default(),
            last_frame: now,
            next_frame: now,
            input: Default::default(),
            early_redraw: crate::motion_early_redraw::EarlyRedraw::default(),
            occluded: false,
            occluded_tick: now,
        },
        stats: Stats { last_clock: f64::NEG_INFINITY, ..Stats::default() },
        done: false,
        failed: None,
        from_menu: false,
        end: PlayEnd::Closed,
        screen: PlayPhase::Play,
        ui: None,
        sel: None,
        overlays: PlayOverlays {
            menus: None,
            ahead: None,
            events: Vec::new(),
        },
        fail_started: None,
        resume: ResumeState {
            cursor: None,
            left_down_balance: 0,
            left_down_at: None,
            hud_button: None,
        },
        pointer: [0.0, 0.0],
        backdrop: Backdrop {
            bytes: None,
            decoding: None,
            slot: None,
            image: None,
        },
        over: false,
    };
    (app, Box::new(dev))
}

/// One circle at 10 s for the resume, seek and held-key tests.
const ONE_CIRCLE_AT_10S: &[u8] = b"osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Metadata]\nTitle:Test\nArtist:Test\nCreator:Test\nVersion:Normal\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[HitObjects]\n256,192,10000,1,0,0:0:0:0:\n";

fn test_app() -> (App, Box<dyn std::any::Any>) {
    let p = crate::manifest_dir().join("../../reference/maps/catmull.osu");
    test_app_with_map(&std::fs::read(p).unwrap())
}

#[test]
fn refused_transport_keeps_the_attempt_and_speed_in_sync() {
    let (mut app, _dev) = test_app();
    app.pause.flow = PauseFlow::Playing;
    app.audio.play();
    // No callbacks run on this fake device. Fill the queue, then try each player action.
    fill_audio_queue(&app);
    let before = (app.rate, app.score.scorable, app.stats.d.restarts, app.stats.expect_jump);
    app.set_rate(1.5);
    app.toggle_pause();
    app.seek_to(2000.0);
    app.restart(true);
    assert!(app.audio.is_playing() && !app.pause.flow.paused());
    assert_eq!((app.rate, app.score.scorable, app.stats.d.restarts, app.stats.expect_jump), before);
    assert!(app.notice.is_some());
}

#[test]
fn disabling_clicks_by_hotkey_preserves_a_held_hit_key_and_mouse_button() {
    let (mut app, _dev) = test_app();
    let saved = crate::settings::current().disable_mouse_buttons;
    let press = |button| TimedInput { time_ms: 100.0, kind: InputKind::Button { button, down: true }, stamp_qpc: 0 };
    app.feed_events(&[press(Button::Z), press(Button::MouseRight)]);
    app.key(KeyCode::F10, true, false);
    app.feed.feeder.frame(app.judge.as_mut(), &app.input, 200.0);
    let frames = app.judge.recorded_frames().unwrap();
    crate::settings::update_live(|s| s.disable_mouse_buttons = saved);
    assert!(!app.feed.mouse_buttons);
    assert!(frames.last().is_some_and(|f| f.time == 200.0 && f.left && f.right));
}

#[test]
fn pause_uses_exactly_one_pointer_even_during_a_screenshot() {
    let (mut app, _dev) = test_app();
    app.screen = PlayPhase::Pause;
    assert!(app.want_cursor(), "use the system pointer without a menu sprite");
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    menus.show_pause(0, osu_lazer::overlay::PlayInfo { progress: None, accuracy: None });
    app.overlays.menus = Some(menus);
    assert!(app.draws_menu_cursor() && !app.want_cursor());
    crate::screenshot::request_with_settings(&crate::settings::Settings {
        presentation: crate::settings::Presentation::Lazer, screenshot_cursor: false, ..Default::default()
    });
    assert!(!crate::screenshot::cursor_visible() && !app.want_cursor());
    assert!(crate::screenshot::take_wanted().is_some());
    assert!(crate::screenshot::cursor_visible() && !app.want_cursor());
    app.pause.flow = PauseFlow::Resuming;
    assert!(!app.draws_menu_cursor() && !app.want_cursor(), "the local resume cursor takes over");
}

#[test]
fn blocker_2_quick_continue_click_with_raw_input_does_not_leave_phantom_mouse_hold() {
    let (mut app, _dev) = test_app();
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    menus.show_pause(0, osu_lazer::overlay::PlayInfo { progress: None, accuracy: None });
    app.overlays.menus = Some(menus);
    app.open_pause();

    // Raw Input drained MouseLeft down + up before winit handled the Continue click.
    app.feed_events(&[
        TimedInput { time_ms: 100.0, kind: InputKind::Button { button: Button::MouseLeft, down: true }, stamp_qpc: 0 },
        TimedInput { time_ms: 101.0, kind: InputKind::Button { button: Button::MouseLeft, down: false }, stamp_qpc: 0 },
    ]);
    app.handle_winit_mouse_input(MouseButton::Left, true, true);
    app.handle_winit_mouse_input(MouseButton::Left, false, true);

    assert!(!app.input.mouse_left, "winit Continue click must not leave phantom mouse_left=true under Raw Input");

    // Now open resume overlay at target and click it once: first click must confirm.
    let target = [640.0, 360.0];
    let held = [app.input.z, app.input.x, app.feed.mouse_buttons && app.input.mouse_left, app.feed.mouse_buttons && app.input.mouse_right];
    app.pause.flow = PauseFlow::Resuming;
    app.overlays.menus.as_mut().unwrap().show_resume(target, target, 1.0, held);
    app.feed_events(&[TimedInput { time_ms: 110.0, kind: InputKind::Button { button: Button::MouseLeft, down: true }, stamp_qpc: 0 }]);
    assert!(!app.pause.flow.waiting(), "first click on resume target must not be dropped");
}

#[test]
fn blocker_3_cancelling_resume_keeps_gameplay_cursor_at_pause_pos() {
    let (mut app, _dev) = test_app();
    let pos_a = [100.0_f32, 120.0];
    let pos_b = [350.0_f32, 280.0];
    app.input.cursor = pos_a;
    app.input.mouse_seen = true;
    app.open_pause();
    app.pause.flow = PauseFlow::Resuming;

    // Move pointer to B while resume overlay is up.
    app.feed_events(&[TimedInput { time_ms: 100.0, kind: InputKind::Move { cursor: pos_b }, stamp_qpc: 0 }]);
    assert_eq!(app.input.cursor, pos_a, "overlay move must not overwrite gameplay cursor A");

    // Cancel back to pause: gameplay cursor is still A for the next Continue.
    app.open_pause();
    assert_eq!(app.input.cursor, pos_a, "next Continue must reopen target at A, not B");
}

#[test]
fn blocker_4_focus_loss_releases_held_keys_in_resume_overlay() {
    let (mut app, _dev) = test_app();
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    let target = [640.0_f32, 360.0];
    let off_target = [40.0_f32, 40.0];
    menus.show_resume(target, off_target, 1.0, [false; 4]);
    app.overlays.menus = Some(menus);
    app.pause.flow = PauseFlow::Paused;
    app.screen = PlayPhase::Pause;
    app.pause.flow = PauseFlow::Resuming;

    // Hold Z off-target while target is up, then alt-tab (Focused(false)), release Z elsewhere, return, move onto target, tap Z.
    app.feed_events(&[TimedInput { time_ms: 10.0, kind: InputKind::Button { button: Button::Z, down: true }, stamp_qpc: 0 }]);
    assert!(app.pause.flow.waiting(), "off-target Z hold must leave resume overlay open");
    app.window_event(WindowEvent::Focused(false));
    // lazer: Player.Pause while IsResuming cancels the resume and shows the PauseOverlay again
    assert!(!app.pause.flow.waiting(), "focus loss during resume must cancel it");
    assert!(app.pause.flow.paused() && app.screen == PlayPhase::Pause, "focus loss during resume must bring the pause menu back");
    assert!(!app.input.z, "Z held before alt-tab must count as released");
}

#[test]
fn opening_settings_over_the_resume_target_brings_the_pause_menu_back() {
    let (mut app, _dev) = test_app();
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    menus.show_resume([640.0, 360.0], [640.0, 360.0], 1.0, [false; 4]);
    app.overlays.menus = Some(menus);
    app.pause.flow = PauseFlow::Paused;
    app.screen = PlayPhase::Pause;
    app.pause.flow = PauseFlow::Resuming;
    app.pause_for_options();
    assert!(!app.pause.flow.waiting(), "a click on the settings panel must not reach the resume target");
    assert!(app.pause.flow.paused() && app.screen == PlayPhase::Pause);
    // a press on the target position now does not resume
    app.feed_events(&[TimedInput { time_ms: 10.0, kind: InputKind::Button { button: Button::Z, down: true }, stamp_qpc: 0 }]);
    assert!(app.pause.flow.paused(), "the play stays paused under the settings panel");
}

fn update_test_hud(app: &mut App, hud: &mut crate::lazer_hud::LazerHud) {
    let view = crate::lazer_hud::PlayView {
        pf: &app.pf,
        t: 0.0,
        input: &app.input,
        keys: &app.key_overlay,
        window: [1280.0, 720.0],
        mods: &app.mods,
        rate: 1.0,
        auto: false,
        hold: osu_lazer::hud::hold::HoldFrame::default(),
    };
    hud.update(app.judge.as_mut(), &view);
}

fn attach_skip_hud(app: &mut App, assets: &std::path::Path) -> [f32; 2] {
    let mut hud = crate::lazer_hud::LazerHud::from_parts(crate::lazer_hud::Parts::read(assets).unwrap());
    update_test_hud(app, &mut hud);
    let skip_pos = [640.0, 504.0];
    assert!(hud.skip_button_hit(skip_pos), "expected {skip_pos:?} to hit SkipOverlay");
    app.lazer_hud = Some(hud);
    skip_pos
}

#[test]
fn consistency_keeps_a_complete_attempt_when_only_the_intro_was_skipped() {
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    app.pause.flow = PauseFlow::Playing;
    app.checks.valid = true;
    app.stats.expect_jump = false;
    app.skip_intro();
    assert!(app.stats.expect_jump);
    assert!(app.checks.valid);
    assert!(app.seek_to(10_000.0));
    assert!(!app.checks.valid);
}

#[test]
fn blocker_5_confirming_click_over_skip_does_not_skip_intro() {
    // Minimal map with a skippable 10s intro.
    for raw_active in [true, false] {
        let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
        let assets = crate::skin::asset_dir().expect("lazer assets");
        let skip_pos = attach_skip_hud(&mut app, &assets);

        let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
        menus.show_resume(skip_pos, skip_pos, 1.0, [false; 4]);
        app.overlays.menus = Some(menus);
        app.pointer = skip_pos;
        app.pause.flow = PauseFlow::Paused;
        app.screen = PlayPhase::Pause;
        app.pause.flow = PauseFlow::Resuming;

        if raw_active {
            app.feed_events(&[TimedInput { time_ms: 0.0, kind: InputKind::Button { button: Button::MouseLeft, down: true }, stamp_qpc: 0 }]);
            app.handle_winit_mouse_input(MouseButton::Left, true, true);
        } else {
            app.handle_winit_mouse_input(MouseButton::Left, true, false);
        }
        assert!(!app.pause.flow.waiting(), "click on target must confirm resume (raw={raw_active})");
        assert_eq!(app.screen, PlayPhase::Play);
        assert!(
            app.map_time() < 1000.0,
            "confirming click over Skip must not trigger skip_intro (raw={raw_active}, map_time={})",
            app.map_time()
        );
    }
}

#[test]
fn review_blocker_1_confirm_with_x_moves_gameplay_cursor_to_b_without_extra_move() {
    let osu_text = b"osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Metadata]\nTitle:Test\nArtist:Test\nCreator:Test\nVersion:Normal\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[HitObjects]\n350,280,1000,1,0,0:0:0:0:\n";
    let (mut app, _dev) = test_app_with_map(osu_text);
    app.entry.practice.holding = false;
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);

    let pos_a = [100.0_f32, 120.0];
    let pos_b = [350.0_f32, 280.0];
    let target_screen = [640.0_f32, 360.0];
    let off_screen = [100.0_f32, 100.0];

    app.feed_events(&[TimedInput { time_ms: 900.0, kind: InputKind::Move { cursor: pos_a }, stamp_qpc: 0 }]);
    app.open_pause();
    menus.show_resume(target_screen, off_screen, 1.0, [false; 4]);
    app.overlays.menus = Some(menus);
    app.pause.flow = PauseFlow::Resuming;

    // Move to B on the target while resume overlay is open, then confirm with X.
    app.feed_events(&[TimedInput { time_ms: 910.0, kind: InputKind::Move { cursor: pos_b }, stamp_qpc: 0 }]);
    assert_eq!(app.input.cursor, pos_a, "gameplay cursor must remain at A while overlay is open");
    app.overlays.menus.as_mut().unwrap().resume_move(target_screen);
    app.feed_events(&[TimedInput { time_ms: 920.0, kind: InputKind::Button { button: Button::X, down: true }, stamp_qpc: 0 }]);
    assert!(!app.pause.flow.waiting(), "X on target must confirm resume");
    assert_eq!(app.input.cursor, pos_b, "confirming resume must sync gameplay cursor to B");

    // Hit the circle at B with Z at t=1000 without any extra move.
    app.feed_events(&[TimedInput { time_ms: 1000.0, kind: InputKind::Button { button: Button::Z, down: true }, stamp_qpc: 0 }]);
    let snap = app.judge.snapshot().expect("judge snapshot");
    assert_eq!(snap.max_combo, 1, "circle at B must be hit without moving after resume");
}

fn open_pause_and_find_retry(app: &mut App) -> [f32; 2] {
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let retry_pos = find_retry_pos(&app.audio, &assets);

    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    menus.show_pause(0, osu_lazer::overlay::PlayInfo { progress: None, accuracy: None });
    std::thread::sleep(std::time::Duration::from_millis(5));
    let _ = menus.frame(&app.audio);
    app.overlays.menus = Some(menus);
    app.pause.flow = PauseFlow::Paused;
    app.screen = PlayPhase::Pause;
    retry_pos
}

#[test]
fn review_blocker_2_alt_tab_while_holding_retry_cancels_click() {
    let (mut app, _dev) = test_app();
    let retry_pos = open_pause_and_find_retry(&mut app);

    // Hold left mouse on Retry without releasing, then alt-tab (Focused(false)).
    app.overlays.menus.as_mut().unwrap().mouse_move(retry_pos[0], retry_pos[1]);
    app.overlays.menus.as_mut().unwrap().mouse_button(osu_ui::MouseButton::Left, true);
    let _ = app.overlays.menus.as_mut().unwrap().frame(&app.audio);

    app.window_event(WindowEvent::Focused(false));
    let events = app.overlays.menus.as_mut().unwrap().frame(&app.audio);
    assert!(
        !events.contains(&crate::lazer_play::PlayMenuEvent::Retry) && !events.contains(&crate::lazer_play::PlayMenuEvent::Quit),
        "focus loss while holding Retry must cancel the click, got {events:?}"
    );
}

#[test]
fn review_blocker_3_out_of_step_raw_and_winit_clicks_do_not_press_skip() {
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    app.entry.practice.holding = false;
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let skip_pos = attach_skip_hud(&mut app, &assets);
    let off_pos = [40.0_f32, 40.0];

    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    menus.show_resume(skip_pos, off_pos, 1.0, [false; 4]);
    app.overlays.menus = Some(menus);
    app.pointer = off_pos;
    app.pause.flow = PauseFlow::Paused;
    app.screen = PlayPhase::Pause;
    app.pause.flow = PauseFlow::Resuming;

    // 1. Click off target: winit sees the down first.
    app.handle_winit_mouse_input(MouseButton::Left, true, true);
    // 2. Raw input drains the off-target down, off-target up, and a second on-target click before winit handles the release.
    app.feed_events(&[
        TimedInput { time_ms: 0.0, kind: InputKind::Button { button: Button::MouseLeft, down: true }, stamp_qpc: 0 },
        TimedInput { time_ms: 1.0, kind: InputKind::Button { button: Button::MouseLeft, down: false }, stamp_qpc: 0 },
    ]);
    assert!(app.pause.flow.waiting(), "off-target click must leave resume overlay open");

    app.pointer = skip_pos;
    app.overlays.menus.as_mut().unwrap().resume_move(skip_pos);
    app.feed_events(&[TimedInput { time_ms: 2.0, kind: InputKind::Button { button: Button::MouseLeft, down: true }, stamp_qpc: 0 }]);
    assert!(!app.pause.flow.waiting(), "second on-target click must confirm resume");
    assert_eq!(app.screen, PlayPhase::Play);

    // 3. Winit now handles the first release and the second (confirming) press.
    app.handle_winit_mouse_input(MouseButton::Left, false, true);
    app.handle_winit_mouse_input(MouseButton::Left, true, true);

    assert!(
        app.map_time() < 1000.0,
        "confirming click's delayed winit down must not press Skip (map_time={})",
        app.map_time()
    );
}

#[test]
fn review_blocker_4_confirming_key_held_through_move_does_not_light_hud_key_counter() {
    let osu_text = b"osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Metadata]\nTitle:Test\nArtist:Test\nCreator:Test\nVersion:Normal\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n";
    let (mut app, _dev) = test_app_with_map(osu_text);
    app.entry.practice.holding = false;
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    let target = [640.0_f32, 360.0];
    menus.show_resume(target, target, 1.0, [false; 4]);
    app.overlays.menus = Some(menus);
    app.pause.flow = PauseFlow::Paused;
    app.screen = PlayPhase::Pause;
    app.pause.flow = PauseFlow::Resuming;

    // Confirm with Z and keep holding Z while moving the mouse during active gameplay.
    app.feed_events(&[
        TimedInput { time_ms: 1100.0, kind: InputKind::Button { button: Button::Z, down: true }, stamp_qpc: 0 },
        TimedInput { time_ms: 1110.0, kind: InputKind::Move { cursor: [300.0, 200.0] }, stamp_qpc: 0 },
    ]);
    assert!(!app.pause.flow.waiting(), "Z on target must confirm resume");
    assert_eq!(app.key_overlay.scale(0, 1120.0), 1.0, "confirming Z held through move must not light HUD key counter");
    assert_eq!(app.key_overlay.count_alpha(0, 1120.0), 0.0, "confirming Z held through move must not count in HUD key counter");
}

fn find_retry_pos(audio: &osu_audio::AudioEngine, assets: &std::path::Path) -> [f32; 2] {
    for y in (200..=560).step_by(10) {
        let mut m = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), assets, [1280.0, 720.0], None, None);
        m.show_pause(0, osu_lazer::overlay::PlayInfo { progress: None, accuracy: None });
        std::thread::sleep(std::time::Duration::from_millis(5));
        let _ = m.frame(audio);
        let p = [640.0_f32, y as f32];
        m.mouse_move(p[0], p[1]);
        m.mouse_button(osu_ui::MouseButton::Left, true);
        let _ = m.frame(audio);
        m.mouse_button(osu_ui::MouseButton::Left, false);
        let events = m.frame(audio);
        if events.contains(&crate::lazer_play::PlayMenuEvent::Retry) {
            return p;
        }
    }
    panic!("expected to locate Retry button on PauseOverlay");
}

#[test]
fn finding_1_hud_key_counter_syncs_released_key_on_resume() {
    let osu_text = b"osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Metadata]\nTitle:Test\nArtist:Test\nCreator:Test\nVersion:Normal\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n";
    let (mut app, _dev) = test_app_with_map(osu_text);
    app.entry.practice.holding = false;
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    app.overlays.menus = Some(menus);

    // 1. Hold Z during gameplay (Raw Input off -> same TimedInput path).
    app.feed_events(&[TimedInput { time_ms: 100.0, kind: InputKind::Button { button: Button::Z, down: true }, stamp_qpc: 0 }]);
    assert_eq!(app.key_overlay.count[0], 1);
    assert!(app.key_overlay.down[0]);

    // 2. Pause, then release Z while paused.
    app.open_pause();
    app.feed_events(&[TimedInput { time_ms: 100.0, kind: InputKind::Button { button: Button::Z, down: false }, stamp_qpc: 0 }]);

    // 3. Resume target appears; confirm with X while pointer is still.
    let target = [640.0_f32, 360.0];
    let held = [app.input.z, app.input.x, app.feed.mouse_buttons && app.input.mouse_left, app.feed.mouse_buttons && app.input.mouse_right];
    app.pause.flow = PauseFlow::Resuming;
    app.overlays.menus.as_mut().unwrap().show_resume(target, target, 1.0, held);
    app.feed_events(&[TimedInput { time_ms: 100.0, kind: InputKind::Button { button: Button::X, down: true }, stamp_qpc: 0 }]);
    assert!(!app.pause.flow.waiting(), "X on target must confirm resume");
    assert!(!app.pause.flow.paused());

    // HUD must reflect that Z was released while paused.
    assert!(!app.key_overlay.down[0], "HUD key counter must release Z on resume");

    // 4. Press Z again with pointer still: HUD must count it just like the judge does.
    app.feed_events(&[TimedInput { time_ms: 120.0, kind: InputKind::Button { button: Button::Z, down: true }, stamp_qpc: 0 }]);
    assert_eq!(app.key_overlay.count[0], 2, "HUD key counter must count Z press after resume");
}

#[test]
fn pause_menu_releases_held_and_queued_keys_on_focus_loss_and_restart() {
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    let assets = crate::skin::asset_dir().expect("lazer assets");
    app.overlays.menus = Some(crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None));
    app.pause.flow = PauseFlow::Paused;
    app.screen = PlayPhase::Pause;
    app.overlays.menus.as_mut().unwrap().show_pause(0, osu_lazer::overlay::PlayInfo { progress: None, accuracy: None });
    for restarting in [false, true] {
        app.key(KeyCode::ArrowDown, true, false);
        let m = app.overlays.menus.as_mut().unwrap();
        let _ = m.frame(&app.audio);
        assert!(m.has_any_key_down());
        m.key(KeyCode::ArrowUp, true);
        if restarting {
            m.hide_all();
        } else {
            app.window_event(WindowEvent::Focused(false));
            app.window_event(WindowEvent::Focused(true));
        }
        let m = app.overlays.menus.as_mut().unwrap();
        assert!(m.frame(&app.audio).is_empty());
        assert!(!m.has_any_key_down(), "a menu key can still repeat after restart={restarting}");
    }
}

#[test]
fn finding_2_alt_tab_drops_queued_mouse_down_over_retry() {
    let (mut app, _dev) = test_app();
    let retry_pos = open_pause_and_find_retry(&mut app);

    // Press Retry and alt-tab BEFORE the next redraw drains the menu's input queue.
    let m = app.overlays.menus.as_mut().unwrap();
    m.mouse_move(retry_pos[0], retry_pos[1]);
    m.mouse_button(osu_ui::MouseButton::Left, true);

    app.window_event(WindowEvent::Focused(false));
    let events_after_focus_loss = app.overlays.menus.as_mut().unwrap().frame(&app.audio);
    assert!(events_after_focus_loss.is_empty(), "queued press must not fire after focus loss: {events_after_focus_loss:?}");

    // Return holding the button and release over Retry.
    let m = app.overlays.menus.as_mut().unwrap();
    m.mouse_button(osu_ui::MouseButton::Left, false);
    let events_after_release = m.frame(&app.audio);
    assert!(
        !events_after_release.contains(&crate::lazer_play::PlayMenuEvent::Retry),
        "releasing over Retry after alt-tab before redraw must not click Retry: {events_after_release:?}"
    );
}

#[test]
fn finding_3_confirming_click_then_immediate_escape_swallows_delayed_winit_down() {
    check_delayed_resume_click(|app| app.open_pause());
}
#[test]
fn resume_click_survives_focus_loss_without_triggering_retry() {
    check_delayed_resume_click(|app| {
        app.pause.last_at = None;
        app.window_event(WindowEvent::Focused(false));
    });
}
fn check_delayed_resume_click(reopen: impl FnOnce(&mut App)) {
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    app.entry.practice.holding = false;
    app.from_menu = true;
    app.seek_to(9500.0);
    assert!(!app.in_break());
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let retry_pos = find_retry_pos(&app.audio, &assets);

    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    menus.show_resume(retry_pos, retry_pos, 1.0, [false; 4]);
    std::thread::sleep(std::time::Duration::from_millis(5));
    let _ = menus.frame(&app.audio);
    app.overlays.menus = Some(menus);
    app.pointer = retry_pos;
    app.pause.flow = PauseFlow::Paused;
    app.screen = PlayPhase::Pause;
    app.pause.flow = PauseFlow::Resuming;

    // 1. Raw down confirms resume over Retry's position.
    app.feed_events(&[TimedInput { time_ms: 100.0, kind: InputKind::Button { button: Button::MouseLeft, down: true }, stamp_qpc: 0 }]);
    assert!(!app.pause.flow.waiting());
    assert_eq!(app.screen, PlayPhase::Play);

    // Reopen pause before the window delivers its copy of the confirming click.
    reopen(&mut app);
    assert_eq!(app.screen, PlayPhase::Pause);
    let m = app.overlays.menus.as_mut().unwrap();
    m.show_pause(0, osu_lazer::overlay::PlayInfo { progress: None, accuracy: None });
    m.mouse_move(retry_pos[0], retry_pos[1]);
    std::thread::sleep(std::time::Duration::from_millis(5));
    let _ = m.frame(&app.audio);

    // 3. Delayed winit down/up arrive while the new pause menu is up.
    app.handle_winit_mouse_input(MouseButton::Left, true, true);
    let _ = app.overlays.menus.as_mut().unwrap().frame(&app.audio);
    app.handle_winit_mouse_input(MouseButton::Left, false, true);
    let events = app.overlays.menus.as_mut().unwrap().frame(&app.audio);
    assert!(
        !events.contains(&crate::lazer_play::PlayMenuEvent::Retry),
        "delayed winit down/up from confirming click must not click Retry on reopened pause menu: {events:?}"
    );
}

#[test]
fn finding_4_title_bar_click_does_not_swallow_next_skip_click() {
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let skip_pos = attach_skip_hud(&mut app, &assets);

    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    let target = [640.0_f32, 360.0];
    menus.show_resume(target, [640.0, -15.0], 1.0, [false; 4]);
    app.overlays.menus = Some(menus);
    app.pointer = [640.0, -15.0];
    app.pause.flow = PauseFlow::Paused;
    app.screen = PlayPhase::Pause;
    app.pause.flow = PauseFlow::Resuming;

    // 1. Title-bar click while resume target is up: raw sees down/up, winit sends nothing.
    app.feed_events(&[
        TimedInput { time_ms: 0.0, kind: InputKind::Button { button: Button::MouseLeft, down: true }, stamp_qpc: 0 },
        TimedInput { time_ms: 1.0, kind: InputKind::Button { button: Button::MouseLeft, down: false }, stamp_qpc: 0 },
    ]);
    assert!(app.pause.flow.waiting(), "title-bar click must not confirm resume");

    // 2. Move onto target and confirm with X.
    app.pointer = target;
    app.overlays.menus.as_mut().unwrap().resume_move(target);
    app.feed_events(&[TimedInput { time_ms: 2.0, kind: InputKind::Button { button: Button::X, down: true }, stamp_qpc: 0 }]);
    assert!(!app.pause.flow.waiting());
    assert_eq!(app.screen, PlayPhase::Play);

    // 3. Click Skip via winit: must NOT be swallowed by the earlier title-bar raw down.
    app.pointer = skip_pos;
    app.handle_winit_mouse_input(MouseButton::Left, true, true);
    assert!(
        app.map_time() >= 1000.0,
        "Skip click after title-bar click + X confirm must not be swallowed (map_time={})",
        app.map_time()
    );
}

/// A hit key rebound while its button is held (the settings opened during play): the release comes from the old key, which no longer
/// maps to the button, so on resume both buttons start released and neither is held, masked or pressed.
#[test]
fn a_hit_key_rebound_while_held_leaves_nothing_stuck_on_resume() {
    let (mut app, _dev) = test_app();
    app.input.z = true;
    app.input.x = true;
    app.feed.feeder.pause(&app.input);
    app.pause.flow = PauseFlow::Paused;
    app.release_hit_buttons();
    assert!(!app.input.z && !app.input.x, "both buttons are released");
    app.pause.flow = PauseFlow::Playing;
    let synced = app.feed.feeder.resume_from_pause(app.judge.as_mut(), &app.input);
    assert!(!synced.z && !synced.x, "nothing is held on resume");
    // a later press of the new key is a plain press
    let ev = TimedInput { time_ms: 10.0, kind: InputKind::Button { button: Button::Z, down: true }, stamp_qpc: 0 };
    app.feed_events(&[ev]);
    assert!(app.input.z);
}

/// The mouse buttons are not touched by a rebind.
#[test]
fn a_rebind_keeps_the_mouse_buttons_held() {
    let (mut app, _dev) = test_app();
    app.input.mouse_left = true;
    app.input.z = true;
    app.release_hit_buttons();
    assert!(app.input.mouse_left && !app.input.z);
}

// ---- the six fixes: quick retry in the fail sweep, focus loss, breaks, repeats, cooldown, cursor sync ----

/// Item 1, through the real key path (`App::key` -> `lazer_overlay_key` -> `route_overlay_key`):
/// during lazer's 2.5 s fail animation the overlay routing must let the quick-retry press and
/// release reach the retry hold, while Escape still brings the fail overlay up at once.
// lazer: Player.cs onFailComplete (the gameplay clock stops only when the animation completes),
// HotkeyRetryOverlay.cs OnPressed/OnReleased (a child of that clock, so it stays live until then)
#[test]
fn quick_retry_reaches_the_hold_during_the_fail_sweep_through_the_lazer_overlay() {
    let (mut app, _dev) = test_app();
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    assert!(!menus.is_active(), "no overlay is up yet: the fail animation is running");
    app.overlays.menus = Some(menus);
    app.screen = PlayPhase::Fail;
    app.fail_started = Some(Instant::now());
    assert!(app.lazer_overlay_up(), "the fail sweep counts as the overlay being up");
    assert!(app.fail_sweep_live());

    let retry = crate::keys::active().quick_retry;
    // a repeat first: it must not start the hold (HotkeyRetryOverlay ignores repeats)
    app.key(retry, true, true);
    assert!(!matches!(app.holds.retry, crate::play_keys::RetryHold::Holding { .. }), "a repeat must not start the hold");
    app.key(retry, true, false);
    assert!(matches!(app.holds.retry, crate::play_keys::RetryHold::Holding { .. }), "press during the fail sweep must start the retry hold");
    app.key(retry, false, false);
    assert!(matches!(app.holds.retry, crate::play_keys::RetryHold::Released { .. }), "release during the fail sweep must abort the hold, got {:?}", app.holds.retry);

    // Escape still completes the animation at once (the existing ShowFailNow path)
    app.key(KeyCode::Escape, true, false);
    assert!(app.fail_started.is_some_and(|s| s.elapsed() >= Duration::from_millis(2500)), "Escape during the sweep shows the fail overlay at once");
}

/// Item 3 (holds): focus loss counts every held key as released, including the retry and pause
/// holds, Ctrl, and a replay's Shift fast-forward (its doubled rate is given back).
#[test]
fn focus_loss_releases_holds_ctrl_and_the_replay_fast_forward() {
    let (mut app, _dev) = test_app();
    app.holds.retry.press(0.0, crate::settings::hold_delay());
    app.holds.pause.press(0.0, crate::settings::hold_delay());
    app.modifiers.ctrl = true;
    app.modifiers.alt = true;
    app.watch.before_fast_forward = Some(1.25);
    app.rate = 2.5;
    app.window_event(WindowEvent::Focused(false));
    assert!(!matches!(app.holds.retry, crate::play_keys::RetryHold::Holding { .. }), "retry hold must not stay held: {:?}", app.holds.retry);
    assert!(!matches!(app.holds.pause, crate::play_keys::RetryHold::Holding { .. }), "pause hold must not stay held: {:?}", app.holds.pause);
    assert!(!app.modifiers.ctrl && !app.modifiers.alt, "Ctrl and Alt must count as released");
    assert_eq!(app.watch.before_fast_forward, None, "the fast-forward must be given back");
    assert_eq!(app.rate, 1.25, "the rate before the fast-forward is restored");
}

/// Item 3 (break): no pause on focus loss during a break.
// lazer: Player.updatePauseOnFocusLostState (`breakTracker.IsBreakTime.Value` returns early)
#[test]
fn focus_loss_during_a_break_does_not_pause() {
    // One object at 10 s: at map time 0 the play is before its gameplay start, i.e. in a break.
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    assert!(app.pf.is_break_time(app.map_time()), "the test moment must be a break (map_time={})", app.map_time());
    app.window_event(WindowEvent::Focused(false));
    assert!(!app.pause.flow.paused(), "focus loss during a break must not pause");
    assert_eq!(app.screen, PlayPhase::Play);
}

#[test]
fn cancelled_focus_pause_releases_the_hud_keys_without_changing_the_counts() {
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    app.entry.practice.holding = false;
    app.feed.mouse_buttons = true;
    let press = |button| TimedInput { time_ms: 100.0, kind: InputKind::Button { button, down: true }, stamp_qpc: 0 };
    app.feed_events(&[press(Button::Z), press(Button::MouseRight)]);
    app.flush_frame_mouse();
    assert_eq!(app.key_overlay.down, [true, false, false, true]);
    let counts = app.key_overlay.count;
    app.window_event(WindowEvent::Focused(false));
    assert!(app.pause.flow.focus_pending());
    app.window_event(WindowEvent::Focused(true));
    assert!(!app.pause.flow.paused());
    assert_eq!(app.key_overlay.down, [false; 4]);
    assert_eq!(app.key_overlay.count, counts);
    app.feed_events(&[press(Button::Z)]);
    assert!(app.key_overlay.down[0]);
}

#[test]
fn focus_loss_on_the_results_screen_does_not_pause() {
    let (mut app, _dev) = test_app();
    app.screen = PlayPhase::Results;
    app.window_event(WindowEvent::Focused(false));
    assert!(!app.pause.flow.paused());
}

#[test]
fn only_timed_muted_autoplay_ignores_focus_pause() {
    for (auto, mute, limit) in [(true, true, Some(30.0)), (false, true, Some(30.0)), (true, false, Some(30.0)), (true, true, None)] {
        let (mut app, _dev) = test_app();
        (app.args.auto, app.args.mute, app.args.exit_after) = (auto, mute, limit);
        app.window_event(WindowEvent::Focused(false));
        assert_eq!(app.pause.flow.paused() || app.pause.flow.focus_pending(), !(auto && mute && limit.is_some()));
    }
}

/// Item 4 (cooldown): a pause within 1 s of gameplay time after the last pause is ignored, in
/// both presentations (the shared pause-key path); after the cooldown a pause works again.
// lazer: Player.PauseCooldownActive (`CurrentTime < lastPauseActionTime + 1000`, set by `Pause`)
#[test]
fn a_pause_inside_the_cooldown_is_ignored_and_a_later_one_works() {
    crate::settings::update_live(|s| s.require_hold = false);
    // one early circle: its gameplay start is before 0, so map time 0 is already Playing (no cooldown
    // would apply in the lead-in break, and the test would prove nothing)
    let osu_text = b"osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Metadata]\nTitle:Test\nArtist:Test\nCreator:Test\nVersion:Normal\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
    for with_menus in [false, true] {
        let (mut app, _dev) = test_app_with_map(osu_text);
        assert!(!app.in_break(), "the test must start in gameplay, not in a break");
        if with_menus {
            let assets = crate::skin::asset_dir().expect("lazer assets");
            app.overlays.menus = Some(crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None));
        }
        app.open_pause();
        assert!(app.pause.flow.paused(), "menus={with_menus}");
        app.close_menu();
        assert!(!app.pause.flow.paused() && app.screen == PlayPhase::Play, "resumed at once (menus={with_menus})");
        app.key(KeyCode::Escape, true, false);
        assert!(!app.pause.flow.paused(), "a pause <1 s of gameplay after the last pause must be ignored (menus={with_menus})");
        assert_eq!(app.screen, PlayPhase::Play, "menus={with_menus}");
        app.seek_to(10_000.0);
        app.key(KeyCode::Escape, true, false);
        assert!(app.pause.flow.paused(), "a pause after the cooldown must work (menus={with_menus})");
    }
}

/// Item 4 (repeats): a held Escape repeating into the stable pause menu must not flicker it
/// closed and open again; a real press still continues.
#[test]
fn held_escape_repeats_do_not_close_the_stable_pause_menu() {
    let (mut app, _dev) = test_app();
    app.open_pause();
    assert!(app.pause.flow.paused() && app.screen == PlayPhase::Pause);
    app.key(KeyCode::Escape, true, true);
    assert!(app.pause.flow.paused() && app.screen == PlayPhase::Pause, "a repeat of the held Escape must be ignored");
    app.key(KeyCode::Escape, true, false);
    assert!(!app.pause.flow.paused() && app.screen == PlayPhase::Play, "a fresh press still continues");
}

/// Item 3 (deferred): a focus-loss pause refused during a break is rescheduled, not dropped, and
/// happens when the break ends while the window is still unfocused; regaining focus cancels it.
// lazer: Player.updatePauseOnFocusLostState (`Scheduler.AddOnce` until the pause can be achieved;
// onBreakTimeChanged re-runs it when the break ends)
#[test]
fn a_focus_loss_pause_during_a_break_is_deferred_until_the_break_ends() {
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    app.window_event(WindowEvent::Focused(false));
    assert!(!app.pause.flow.paused() && app.pause.flow.focus_pending(), "the pause waits out the break");
    app.tick_focus_pause();
    assert!(!app.pause.flow.paused(), "still in the break: no pause yet");
    app.seek_to(9_000.0);
    assert!(!app.in_break(), "9000 ms is gameplay for this map");
    app.tick_focus_pause();
    assert!(app.pause.flow.paused(), "the deferred focus-loss pause happens once the break is over");
    assert!(!app.pause.flow.focus_pending());

    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    app.window_event(WindowEvent::Focused(false));
    assert!(app.pause.flow.focus_pending());
    app.window_event(WindowEvent::Focused(true));
    assert!(!app.pause.flow.focus_pending(), "regaining focus cancels the deferred pause");
    app.seek_to(9_000.0);
    app.tick_focus_pause();
    assert!(!app.pause.flow.paused());
}

/// Item 5: Continue without the resume cursor (no orange cursor was shown) syncs the gameplay
/// cursor to the real pointer, as the resume-cursor path does.
#[test]
fn continue_without_a_resume_cursor_syncs_the_gameplay_cursor_to_the_pointer() {
    let (mut app, _dev) = test_app();
    let renderer = pollster::block_on(osu_render::Renderer::new_offscreen(1280, 720, Default::default())).unwrap();
    app.renderer = Some(renderer);
    app.input.cursor = [100.0, 120.0];
    app.input.mouse_seen = true;
    app.open_pause();
    // the pointer moves over the pause menu; the gameplay cursor must not follow until Continue
    let pointer_b = [900.0_f32, 500.0];
    app.pointer = pointer_b;
    assert_eq!(app.input.cursor, [100.0, 120.0]);
    let expected = app.renderer.as_ref().unwrap().screen_to_playfield(pointer_b);
    app.key(KeyCode::Escape, true, false);
    assert!(!app.pause.flow.paused() && app.screen == PlayPhase::Play);
    assert_eq!(app.input.cursor, expected, "Continue must sync the gameplay cursor to the real pointer");
}

/// Exercise the windowed, unconfined path with raw input available and a known surface size.
fn pointer_app(high_precision: bool, sensitivity: f64) -> (App, Box<dyn std::any::Any>) {
    let (mut app, dev) = test_app();
    configure_pointer(&mut app, high_precision, sensitivity);
    (app, dev)
}

fn configure_pointer(app: &mut App, high_precision: bool, sensitivity: f64) {
    app.renderer = Some(pollster::block_on(osu_render::Renderer::new_offscreen(800, 600, Default::default())).unwrap());
    app.feed.sens.raw_thread_active = true;
    crate::settings::update_live(|s| {
        s.raw_input = high_precision;
        s.sensitivity = sensitivity;
        s.confine_mouse = 0;
        s.display = crate::settings::DisplayMode::Windowed;
    });
}

/// High precision mouse at the `App` level: relative deltas accumulate scaled at every sensitivity (1.00x
/// included, the far-off OS sample never pulling the virtual cursor back), `pointer` follows the virtual
/// cursor, and a stationary tap judges at the virtual position — across a resize, where the virtual
/// position rebases onto the drawn cursor at the new geometry instead of judging at the hidden physical
/// cursor's sample.
#[test]
fn high_precision_accumulates_through_the_play_and_a_resize_rebases_a_stationary_tap() {
    let saved = crate::settings::current();
    let (mut app, _dev) = test_app();
    let renderer = pollster::block_on(osu_render::Renderer::new_offscreen(800, 600, Default::default())).unwrap();
    app.renderer = Some(renderer);
    app.feed.sens.raw_thread_active = true;
    crate::settings::update_live(|s| {
        s.raw_input = true;
        s.sensitivity = 1.0;
        s.confine_mouse = 0; // Never: unconfined, fractional positions stand
    });
    // Seed, then accumulate at 1.00x from the raw deltas alone (OS sample parked far away).
    assert_eq!(app.sens_move([100.0, 100.0], Some([0.0, 0.0])), [100.0, 100.0], "seeded from the OS sample");
    assert!(app.feed.sens.relative, "relative mode engaged from the setting");
    assert_eq!(app.sens_move([999.0, 999.0], Some([5.0, -2.0])), [105.0, 98.0], "1.00x still accumulates raw deltas");
    assert_eq!(app.pointer, osu_render::window_to_view([105.0, 98.0]), "pointer follows the virtual cursor");
    // A stationary tap (a keyboard press carries only the far-off OS sample) judges at the virtual position.
    assert_eq!(app.sens_current([999.0, 999.0]), [105.0, 98.0]);
    // At 0.5x, repeated 1px reports step 0.5px each and are never stranded at an edge pixel.
    crate::settings::update_live(|s| s.sensitivity = 0.5);
    for want in [105.5, 106.0, 106.5] {
        assert_eq!(app.sens_move([999.0, 999.0], Some([1.0, 0.0])), [want, 98.0]);
    }
    // The drawn cursor is where the moves fed the play (the drain's Move events set `input.cursor`); a
    // resize must judge a stationary tap there, at the new geometry — never at the far-off OS sample a
    // keyboard press carries, and never at the pre-resize pixels.
    let drawn = [256.0, 192.0];
    app.input.cursor = drawn;
    app.input.mouse_seen = true;
    app.window_event(WindowEvent::Resized(winit::dpi::PhysicalSize::new(400, 300)));
    let view_want = app.renderer.as_ref().unwrap().playfield_to_screen(drawn);
    let origin = osu_render::view_state().view.map(|v| [v[0], v[1]]).unwrap_or([0.0, 0.0]);
    let want = [view_want[0] + origin[0], view_want[1] + origin[1]];
    assert_eq!(app.pointer, osu_render::window_to_view(want), "pointer rebased onto the drawn cursor at the resize");
    assert_eq!(app.sens_current([999.0, 999.0]), want, "a stationary tap after the resize judges at the drawn cursor, not its OS sample");
    assert_eq!(app.sens_move([999.0, 999.0], Some([4.0, 0.0])), [want[0] + 2.0, want[1]], "the next movement accumulates scaled from the rebased drawn place");
    crate::settings::update_live(|s| *s = saved);
}

/// Linux high precision mouse: winit's `MouseMotion` deltas (standing in for the raw thread) seed from
/// the last absolute sample and accumulate through the same cursor at the same scale as the Windows
/// raw route above — including the confined lock, the `Never` exit (deltas dropped until a fresh
/// absolute sample re-enters) and the fractional steps at 0.5x. No raw thread is involved.
#[cfg(not(windows))]
#[test]
fn linux_relative_motion_from_winit_deltas_matches_the_raw_route() {
    let saved = crate::settings::current();
    let (mut app, _dev) = test_app();
    let renderer = pollster::block_on(osu_render::Renderer::new_offscreen(800, 600, Default::default())).unwrap();
    app.renderer = Some(renderer);
    app.feed.sens.os.relative_motion = true;
    crate::settings::update_live(|s| {
        s.raw_input = true;
        s.sensitivity = 2.0;
        s.confine_mouse = 0; // Never: unconfined below, lock still engages while inside
        s.display = crate::settings::DisplayMode::Windowed;
    });
    // The last absolute sample (what `CursorMoved` recorded) seeds the first relative report.
    app.feed.sens.os.position = [100.0, 100.0];
    app.feed.sens.os.seen = true;
    app.winit_relative_motion((0.0, 0.0));
    assert!(app.feed.sens.relative, "relative mode engaged from winit motion, no raw thread");
    assert_eq!(app.feed.sens.cursor.virtual_position(), Some([100.0, 100.0]), "seeded from the absolute sample");
    assert!(app.relative_cursor_lock_wanted(true), "seeded in play: the physical cursor locks to the window, as on Windows");
    app.winit_relative_motion((5.0, -2.0));
    assert_eq!(app.feed.sens.cursor.virtual_position(), Some([110.0, 96.0]), "2x scaled delta, like a raw report");
    assert_eq!(app.pointer, osu_render::window_to_view([110.0, 96.0]), "pointer follows the virtual cursor");
    assert_eq!(app.sens_current([999.0, 999.0]), [110.0, 96.0], "a stationary tap judges at the virtual position");
    // Half sensitivity: fractional steps through the same feed.
    crate::settings::update_live(|s| s.sensitivity = 0.5);
    app.winit_relative_motion((1.0, 0.0));
    assert_eq!(app.feed.sens.cursor.virtual_position(), Some([110.5, 96.0]));
    // The `Never` exit retains the scaled outside candidate and releases the lock; deltas with no
    // fresh absolute sample since are dropped (they cannot accumulate or fake a re-entry).
    app.winit_relative_motion((2000.0, 0.0));
    assert!(app.feed.sens.cursor.exited_window(), "the exit latches");
    assert!(!app.relative_cursor_lock_wanted(true), "the lock releases on exit");
    let exited_pointer = app.pointer;
    app.winit_relative_motion((10.0, 0.0));
    assert_eq!(app.pointer, exited_pointer, "a delta with no fresh absolute sample does not move the exited cursor");
    // A fresh absolute sample outside stands absolutely; one back inside reseeds and re-locks.
    app.feed.sens.os.generation += 1;
    app.winit_absolute_while_exited([850.0, 300.0]);
    assert!(app.feed.sens.cursor.exited_window());
    app.winit_absolute_while_exited([790.0, 300.0]);
    assert!(!app.feed.sens.cursor.exited_window() && app.relative_cursor_lock_wanted(true), "re-entry reseeds and re-locks");
    app.winit_relative_motion((4.0, 0.0));
    assert_eq!(app.feed.sens.cursor.virtual_position(), Some([792.0, 300.0]), "then accumulates scaled from the reseed");
    crate::settings::update_live(|s| *s = saved);
}

/// Off Windows the window's scale factor multiplies the winit relative delta before the sensitivity, as
/// lazer's SDL3Window.handleMouseMotionEvent does (`evtMotion.xrel * Scale`). A 2x Retina window or a
/// 1.5x scaled Wayland window therefore moves the drawn cursor as far as lazer for the same device delta;
/// without the factor the cursor moves 1/scale as far.
#[cfg(not(windows))]
#[test]
fn winit_relative_motion_applies_the_window_scale_before_sensitivity() {
    let saved = crate::settings::current();
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    let renderer = pollster::block_on(osu_render::Renderer::new_offscreen(800, 600, Default::default())).unwrap();
    app.renderer = Some(renderer);
    app.feed.sens.os.relative_motion = true;
    crate::settings::update_live(|s| {
        s.raw_input = true;
        s.sensitivity = 1.0;
        s.confine_mouse = 0;
        s.display = crate::settings::DisplayMode::Windowed;
    });
    app.feed.sens.os.position = [100.0, 100.0];
    app.feed.sens.os.seen = true;
    app.winit_relative_motion_scaled((0.0, 0.0), 1.5);
    assert_eq!(app.feed.sens.cursor.virtual_position(), Some([100.0, 100.0]), "seeded from the absolute sample");
    app.winit_relative_motion_scaled((5.0, -2.0), 1.5);
    assert_eq!(app.feed.sens.cursor.virtual_position(), Some([107.5, 97.0]), "(5, -2) points at scale 1.5 is (7.5, -3) pixels at 1.00x");
    crate::settings::update_live(|s| s.sensitivity = 0.5);
    app.winit_relative_motion_scaled((4.0, 0.0), 1.5);
    assert_eq!(app.feed.sens.cursor.virtual_position(), Some([110.5, 97.0]), "(4 points * 1.5) pixels * 0.5 sensitivity = 3 pixels");
    crate::settings::update_live(|s| *s = saved);
}

/// Puts lazer's screen scaling rectangle in force for one test, and takes it off again however the test ends.
pub(super) struct ScaledView;

impl ScaledView {
    pub(super) fn set(view: [f32; 4]) -> ScaledView {
        osu_render::set_view_state(osu_render::ViewState { view: Some(view), ..Default::default() });
        ScaledView
    }
}

impl Drop for ScaledView {
    fn drop(&mut self) {
        osu_render::set_view_state(osu_render::ViewState::default());
    }
}

/// A `CursorMoved` at surface pixel `at`, through the same remap as the window owner's (`Game::window_event`).
pub(super) fn window_move(app: &mut App, at: [f64; 2]) {
    let position = winit::dpi::PhysicalPosition::new(at[0], at[1]);
    app.window_event(crate::scaling::remap(WindowEvent::CursorMoved { device_id: winit::event::DeviceId::dummy(), position }));
}

/// The window's moves reach the play relative to the scaled frame, but the relative route seeds and judges its exit in
/// surface pixels: a scaled frame must neither shift the cursor at the seed nor misjudge where the window ends.
// lazer: MouseHandler.HandleMouseMove (window pixels), ScalingContainer (scales the content, not the mouse)
#[cfg(not(windows))]
#[test]
fn winit_relative_motion_seeds_and_reenters_in_surface_pixels_under_screen_scaling() {
    let saved = crate::settings::current();
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    configure_pointer(&mut app, true, 1.0);
    app.feed.sens.raw_thread_active = false;
    app.feed.sens.os.relative_motion = true;
    let _view = ScaledView::set([102.4, 76.8, 595.2, 446.4]);
    window_move(&mut app, [300.0, 200.0]);
    app.winit_relative_motion_scaled((0.0, 0.0), 1.0);
    assert_eq!(app.feed.sens.cursor.virtual_position(), Some([300.0, 200.0]), "seeded where the OS cursor is");
    assert_eq!(app.pointer, osu_render::window_to_view([300.0, 200.0]));
    app.winit_relative_motion_scaled((2000.0, 0.0), 1.0);
    assert!(app.feed.sens.cursor.exited_window());
    // 850 is past the 800 px surface, though 747.6 in the frame's own pixels would not be.
    window_move(&mut app, [850.0, 300.0]);
    assert!(app.feed.sens.cursor.exited_window(), "still outside the window");
    window_move(&mut app, [700.0, 300.0]);
    assert_eq!(app.feed.sens.cursor.virtual_position(), Some([700.0, 300.0]), "re-entered where the OS cursor is");
    crate::settings::update_live(|s| *s = saved);
}

/// Off Windows no raw thread reports the buttons, so with high precision on (the default) the window's clicks are the only
/// ones: they must reach the judge, once, at the drawn cursor.
// lazer: MouseHandler binds MouseDown/MouseUp whatever UseRelativeMode is.
#[cfg(not(windows))]
#[test]
fn window_clicks_count_under_winit_relative_motion() {
    let saved = crate::settings::current();
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    configure_pointer(&mut app, true, 1.0);
    app.entry.practice.holding = false;
    app.feed.sens.raw_thread_active = false;
    app.feed.sens.os.relative_motion = true;
    window_move(&mut app, [300.0, 200.0]);
    app.winit_relative_motion_scaled((0.0, 0.0), 1.0);
    app.winit_relative_motion_scaled((20.0, 10.0), 1.0);
    assert!(app.feed.sens.relative);
    let aim = app.input.cursor;
    let click = |app: &mut App, button, state| app.window_event(WindowEvent::MouseInput { device_id: winit::event::DeviceId::dummy(), state, button });
    for button in [MouseButton::Left, MouseButton::Right] {
        click(&mut app, button, ElementState::Pressed);
        assert_eq!((app.input.mouse_left, app.input.mouse_right), (button == MouseButton::Left, button == MouseButton::Right));
        click(&mut app, button, ElementState::Released);
        assert!(!app.input.mouse_left && !app.input.mouse_right);
    }
    assert_eq!(app.input.cursor, aim, "a click moves nothing");
    let presses = app.judge.recorded_frames().unwrap().windows(2).filter(|w| (w[1].left && !w[0].left) || (w[1].right && !w[0].right)).count();
    assert_eq!(presses, 2, "each click is recorded once");
    crate::settings::update_live(|s| *s = saved);
}

/// Toggling high precision mouse off mid-play (the settings overlay over a paused play, synced at the next
/// drain): the virtual cursor is handed off and forgotten, a button held across the toggle stays held, and
/// its real release lands from winit — the new mouse owner — so nothing sticks. The handoff itself is owed
/// only on the focused relative route: an unfocused window never warps.
#[test]
fn toggling_high_precision_off_hands_off_and_a_held_button_releases_through_winit() {
    let saved = crate::settings::current();
    let (mut app, _dev) = test_app();
    app.feed.sens.raw_thread_active = true;
    crate::settings::update_live(|s| {
        s.raw_input = true;
        s.sensitivity = 2.0;
        s.confine_mouse = 0;
    });
    assert_eq!(app.sens_move([100.0, 100.0], Some([0.0, 0.0])), [100.0, 100.0]);
    assert_eq!(app.sens_move([999.0, 999.0], Some([5.0, -2.0])), [110.0, 96.0]);
    assert_eq!(app.relative_handoff_pending(), Some([110.0, 96.0]), "focused relative play owes the handoff");
    app.feed.sens.focused = false;
    assert_eq!(app.relative_handoff_pending(), None, "a focus loss never warps");
    app.feed.sens.focused = true;

    // Hold the mouse button across the toggle: no synthetic press or release is fed.
    app.input.mouse_left = true;
    crate::settings::update_live(|s| s.raw_input = false);
    app.sync_raw_mode();
    assert!(!app.feed.sens.relative, "the toggle took effect at once");
    assert_eq!(app.feed.sens.cursor.virtual_position(), None, "the virtual cursor is forgotten after the handoff");
    assert!(app.input.mouse_left, "the held button is untouched by the toggle");

    // With high precision off, winit owns the mouse buttons: its release lands (and judges as a release).
    app.handle_winit_mouse_input(MouseButton::Left, false, app.feed.sens.relative);
    assert!(!app.input.mouse_left, "the winit release clears the held button");
    crate::settings::update_live(|s| *s = saved);
}

/// Confine `Never` in a window at `< 1x`: the physical cursor is locked to the window while the virtual
/// cursor is inside (so it cannot escape to another window ahead of the drawn cursor), the scaled exit
/// retains its fractional outside candidate and releases the lock (its host warp needs a window; this app
/// has none attached, so the decision is observed on the returned position), outside movement then follows
/// the OS absolutely, and re-entry reseeds and re-locks. An absolute (tablet) report ends the lock without
/// warping, and the lock waits for a seeding relative report at every sensitivity.
#[test]
fn confine_never_relative_lock_exits_and_reenters_through_the_play() {
    let saved = crate::settings::current();
    let (mut app, _dev) = pointer_app(true, 0.5);
    assert!(!app.relative_cursor_lock_wanted(true), "no seeding report yet: no lock");
    assert_eq!(app.sens_move([500.0, 300.0], Some([0.0, 0.0])), [500.0, 300.0], "seeded");
    assert!(app.relative_cursor_lock_wanted(true), "engaged in play: the physical cursor is locked to the window");
    assert!(!app.relative_cursor_lock_wanted(false), "focus loss drops it");
    // The virtual cursor would leave (500 + 1000*0.5) while the OS sample is still inside at 700: the
    // `Never` exit retains this report's scaled outside position and releases the lock.
    assert_eq!(app.sens_move([700.0, 300.0], Some([1000.0, 0.0])), [1000.0, 300.0], "the exit keeps the scaled outside candidate");
    assert!(app.feed.sens.cursor.exited_window());
    assert!(!app.relative_cursor_lock_wanted(true), "virtual outside: released, the OS cursor may leave");
    assert_eq!(app.relative_handoff_pending(), None, "the exit warp already handed the position off");
    // Outside, the cursor follows the OS sample absolutely; deltas accumulate nothing.
    assert_eq!(app.sens_move([950.0, 300.0], Some([10.0, 0.0])), [950.0, 300.0]);
    assert!(app.feed.sens.cursor.exited_window() && !app.relative_cursor_lock_wanted(true));
    // Re-entry reseeds from the actual OS position and re-locks.
    assert_eq!(app.sens_move([790.0, 300.0], Some([10.0, 0.0])), [790.0, 300.0], "re-entry reseeds, not an accumulation of outside deltas");
    assert!(!app.feed.sens.cursor.exited_window() && app.relative_cursor_lock_wanted(true), "re-entry reseeds and re-locks");
    assert_eq!(app.sens_move([999.0, 999.0], Some([4.0, 0.0])), [792.0, 300.0], "then accumulates scaled from the reseed");
    // A tablet absolute report hands the cursor to the tablet route: unscaled, no lock, never a warp.
    assert_eq!(app.sens_move([100.0, 120.0], None), [100.0, 120.0]);
    assert!(!app.relative_cursor_lock_wanted(true), "absolute tablet: no lock");
    assert_eq!(app.sens_move([100.0, 120.0], Some([10.0, 0.0])), [105.0, 120.0], "a relative report after it scales from the resync");
    assert!(app.relative_cursor_lock_wanted(true));
    // The pause menu is OS-driven: no lock there.
    app.screen = PlayPhase::Pause;
    assert!(!app.relative_cursor_lock_wanted(true), "the pause menu is OS-driven");
    app.screen = PlayPhase::Play;
    crate::settings::update_live(|s| *s = saved);
}

/// Outside raw presses on the high-precision route: a press whose physical cursor is outside the client
/// area (past an edge, in the title bar) is refused; a press inside passes, a release anywhere passes (a
/// held button's release cannot be lost), and Z/X keep their independent stamped route. High precision
/// off keeps winit's window-routed buttons (covered by the toggle test above): the drain drops raw mouse
/// copies there before this gate, so nothing here changes that route.
#[test]
fn outside_raw_presses_are_refused_on_the_relative_route_but_releases_and_zx_pass() {
    let saved = crate::settings::current();
    let (mut app, _dev) = pointer_app(true, 2.0);
    assert_eq!(app.sens_move([100.0, 100.0], Some([0.0, 0.0])), [100.0, 100.0], "seeded on the relative route");
    assert!(!app.raw_mouse_scope_accepted(Button::MouseLeft, true, [900.0, 300.0]), "a press past the edge is refused");
    assert!(!app.raw_mouse_scope_accepted(Button::MouseRight, true, [400.0, -12.0]), "a title-bar press is refused");
    assert!(app.raw_mouse_scope_accepted(Button::MouseLeft, true, [400.0, 300.0]), "an inside press passes");
    assert!(app.raw_mouse_scope_accepted(Button::MouseLeft, false, [900.0, 300.0]), "its release outside still lands");
    assert!(app.raw_mouse_scope_accepted(Button::MouseRight, false, [400.0, -12.0]), "a release in the title bar lands too");
    assert!(app.raw_mouse_scope_accepted(Button::Z, true, [900.0, 300.0]), "Z keeps its route whatever the cursor's place");
    assert!(app.raw_mouse_scope_accepted(Button::X, false, [900.0, 300.0]), "X too");
    crate::settings::update_live(|s| *s = saved);
}

/// Bug a (fast taps): a key press drained in the same round as raw motion judges at the cursor after
/// that motion. High precision off: the window owns the cursor, so a Z press moves nothing and judges at
/// the last window-routed cursor, as on main (review round 3, finding 3).
/// High precision on: the same press judges at the virtual cursor the queued deltas accumulated to.
#[test]
fn drain_key_press_in_the_same_round_as_motion_judges_at_the_moved_cursor() {
    use crate::rawinput::{RawEvent, RawKind};
    let saved = crate::settings::current();
    for hp_on in [false, true] {
        let (mut app, _dev) = pointer_app(hp_on, 1.0);
        let r = app.renderer.as_ref().unwrap();
        let origin = osu_render::view_state().view.map(|v| [v[0], v[1]]).unwrap_or([0.0, 0.0]);
        let surface = |pf: [f32; 2]| { let v = r.playfield_to_screen(pf); [v[0] + origin[0], v[1] + origin[1]] };
        let a_pf = [100.0_f32, 120.0];
        let b_pf = [350.0_f32, 280.0];
        app.input.cursor = a_pf;
        app.input.mouse_seen = true;
        let (seed, target) = (surface(a_pf), surface(b_pf));
        let qpc = crate::rawinput::qpc_now();
        let mut events = Vec::new();
        let mut shown_surface = [target[0] as i32 as f32, target[1] as i32 as f32];
        if hp_on {
            // Seed at A, then accumulate a scaled delta to B inside the same drain round. The raw
            // reports carry integer pixels, so the accumulated surface point is the seeded sample
            // plus the integer delta — compute the expectation the same way.
            let d = [(target[0] - seed[0]) as i32, (target[1] - seed[1]) as i32];
            shown_surface = [seed[0] as i32 as f32 + d[0] as f32, seed[1] as i32 as f32 + d[1] as f32];
            events.push(RawEvent { qpc, kind: RawKind::Move { client: seed.map(f32::trunc), delta: Some([0, 0]) } });
            events.push(RawEvent { qpc, kind: RawKind::Move { client: [999.0, 999.0], delta: Some(d) } });
        }
        let os = [target[0] as i32, target[1] as i32];
        events.push(RawEvent { qpc, kind: RawKind::Button { button: Button::Z, down: true, client: os } });
        let want = if hp_on { r.screen_to_playfield(osu_render::window_to_view(shown_surface)) } else { a_pf };
        app.feed.raw = Some(crate::rawinput::RawInput::test_queue(events));
        app.drain_input();
        assert!(app.input.z, "hp_on={hp_on}: the press lands");
        assert_eq!(app.input.cursor, want, "hp_on={hp_on}: the press judges at the cursor after the motion, which is where the cursor is drawn");
    }
    crate::settings::update_live(|s| *s = saved);
}

/// A pen's reports keep their fractions of a pixel up to the judge, and a tap in the same round lands on the last one, not on
/// the OS cursor's whole pixel.
#[test]
fn drain_keeps_a_pens_sub_pixel_position_for_the_tap_behind_it() {
    use crate::rawinput::{RawEvent, RawKind};
    let saved = crate::settings::current();
    let (mut app, _dev) = pointer_app(true, 1.0);
    let qpc = crate::rawinput::qpc_now();
    let at = [300.37_f32, 200.62];
    app.feed.raw = Some(crate::rawinput::RawInput::test_queue(vec![
        RawEvent { qpc, kind: RawKind::Move { client: [280.0, 190.0], delta: None } },
        RawEvent { qpc, kind: RawKind::Move { client: at, delta: None } },
        RawEvent { qpc, kind: RawKind::Button { button: Button::Z, down: true, client: [280, 190] } },
    ]));
    app.drain_input();
    let want = app.renderer.as_ref().unwrap().screen_to_playfield(osu_render::window_to_view(at));
    crate::settings::update_live(|s| *s = saved);
    assert!(app.input.z);
    assert_eq!(app.input.cursor, want);
}

/// Raw mouse buttons are physical: Windows swaps window messages, not raw input, for a left-handed mouse
/// (`SM_SWAPBUTTON`). Both the high-precision raw route and the high-precision-off waiting click use the
/// logical button; the raw left press becomes logical right on both.
#[test]
fn swapped_mouse_buttons_are_logical_on_the_high_precision_and_window_routes() {
    use crate::rawinput::{RawEvent, RawKind};
    let saved = crate::settings::current();
    struct ClearSwap;
    impl Drop for ClearSwap {
        fn drop(&mut self) {
            crate::rawinput::set_swapped_buttons_for_test(None);
        }
    }
    let _clear = ClearSwap;
    crate::rawinput::set_swapped_buttons_for_test(Some(true));
    for hp_on in [false, true] {
        let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
        configure_pointer(&mut app, hp_on, 1.0);
        app.entry.practice.holding = false;
        let qpc = crate::rawinput::qpc_now();
        app.feed.raw = Some(crate::rawinput::RawInput::test_queue(vec![
            RawEvent { qpc, kind: RawKind::Button { button: Button::MouseLeft, down: true, client: [400, 300] } },
        ]));
        app.user_event();
        if !hp_on {
            app.window_event(WindowEvent::MouseInput { device_id: winit::event::DeviceId::dummy(), state: ElementState::Pressed, button: MouseButton::Right });
        }
        assert!(app.input.mouse_right, "hp_on={hp_on}: physical left is logical right");
        assert!(!app.input.mouse_left, "hp_on={hp_on}: physical left must not press logical left");
    }
    crate::settings::update_live(|s| *s = saved);
}

/// Bug c: a click fed to the resume target while the Notifications panel is shown must not resume —
/// the panel took it. Once the panel closes, the same click on the target resumes as before.
#[test]
fn a_click_through_the_notifications_panel_does_not_resume() {
    let (mut app, _dev) = test_app();
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    let target = [640.0_f32, 360.0];
    menus.show_resume(target, target, 1.0, [false; 4]);
    app.overlays.menus = Some(menus);
    app.pointer = target;
    app.pause.flow = PauseFlow::Paused;
    app.screen = PlayPhase::Pause;
    app.pause.flow = PauseFlow::Resuming;

    // Open the Notifications panel (Ctrl+N) and let its slide finish.
    assert!(crate::updater::panel_input(crate::updater::PanelEvent::Toggle));
    std::thread::sleep(std::time::Duration::from_millis(700));
    for _ in 0..10 {
        crate::updater::paint(&mut Scene::new(), (1920, 1080));
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let panel_shown = crate::updater::panel_visible();
    app.feed_events(&[TimedInput { time_ms: 0.0, kind: InputKind::Button { button: Button::MouseLeft, down: true }, stamp_qpc: 0 }]);
    let resumed_through_panel = !app.pause.flow.waiting();
    // Close the panel and click the target again: now it resumes.
    crate::updater::panel_input(crate::updater::PanelEvent::Toggle);
    app.feed_events(&[
        TimedInput { time_ms: 1.0, kind: InputKind::Button { button: Button::MouseLeft, down: false }, stamp_qpc: 0 },
        TimedInput { time_ms: 2.0, kind: InputKind::Button { button: Button::MouseLeft, down: true }, stamp_qpc: 0 },
    ]);
    let resumed_after_close = !app.pause.flow.waiting();
    assert!(panel_shown, "the panel must be shown for this test");
    assert!(!resumed_through_panel, "a click taken by the Notifications panel must not resume");
    assert!(resumed_after_close, "the same click resumes once the panel is closed");
}

/// Bug d (golden `window_exit_reentry` at the App seam): the unconfined exit returns the scaled outside
/// candidate (the warp target, [810, 280] in the golden trace), the lock releases at once, outside
/// motion follows the OS absolutely with no re-lock, and re-entry reseeds inside before re-locking.
#[test]
fn unconfined_exit_warps_to_the_scaled_candidate_and_relocks_only_on_reentry() {
    let saved = crate::settings::current();
    let (mut app, _dev) = pointer_app(true, 2.0);
    assert_eq!(app.sens_move([400.0, 300.0], Some([0.0, 0.0])), [400.0, 300.0], "seeded inside (golden step 2)");
    assert_eq!(app.sens_move([999.0, 999.0], Some([5.0, -10.0])), [410.0, 280.0], "scaled inside (golden step 6)");
    assert!(app.relative_cursor_lock_wanted(true), "locked while the virtual cursor is inside");
    assert_eq!(app.sens_move([999.0, 999.0], Some([200.0, 0.0])), [810.0, 280.0], "the exit candidate is the golden warp (steps 8-9)");
    assert!(app.feed.sens.cursor.exited_window() && !app.relative_cursor_lock_wanted(true), "the exit releases the lock at once");
    assert_eq!(app.relative_handoff_pending(), None, "the exit warp already handed the position off");
    assert_eq!(app.sens_move([820.0, 300.0], Some([10.0, 0.0])), [820.0, 300.0], "outside follows the OS absolutely (step 11)");
    assert!(!app.relative_cursor_lock_wanted(true), "no re-lock while outside");
    assert_eq!(app.sens_move([400.0, 300.0], Some([10.0, 0.0])), [400.0, 300.0], "re-entry reseeds from the OS position (step 14)");
    assert!(app.relative_cursor_lock_wanted(true), "re-locked only once inside again");
    crate::settings::update_live(|s| *s = saved);
}

/// Bug e: a resize with no intervening Resized-event rebase still rescales before the next tap — the
/// renderer resized under the play, so a stationary press must judge at the drawn cursor's place in
/// the new window, not at the pre-resize pixels or the hidden OS sample.
#[test]
fn a_resize_rebases_a_stationary_tap_before_the_next_input() {
    let saved = crate::settings::current();
    let (mut app, _dev) = pointer_app(true, 2.0);
    assert_eq!(app.sens_move([100.0, 100.0], Some([0.0, 0.0])), [100.0, 100.0]);
    let drawn = [256.0_f32, 192.0];
    app.input.cursor = drawn;
    app.input.mouse_seen = true;
    app.renderer.as_mut().unwrap().resize(400, 300);
    let v = app.renderer.as_ref().unwrap().playfield_to_screen(drawn);
    let origin = osu_render::view_state().view.map(|v| [v[0], v[1]]).unwrap_or([0.0, 0.0]);
    let want = [v[0] + origin[0], v[1] + origin[1]];
    assert_eq!(app.sens_current([999.0, 999.0]), want, "the tap rebases onto the drawn cursor at the new geometry");
    assert_eq!(app.pointer, osu_render::window_to_view(want), "pointer follows at once, before any movement");
    crate::settings::update_live(|s| *s = saved);
}

/// Bug b (drain half): with high precision on, a mouse press whose drawn (virtual) cursor sits over the
/// shown volume overlay is the overlay's — it must never reach the play's judge, exactly as the winit
/// route consumes it with high precision off.
#[test]
fn drain_click_over_the_volume_overlay_never_reaches_gameplay() {
    use crate::rawinput::{RawEvent, RawKind};
    let saved = crate::settings::current();
    let over = shown_volume_overlay_point([800.0, 600.0]);
    let (mut app, _dev) = pointer_app(true, 2.0);
    assert_eq!(app.sens_move(over, Some([0.0, 0.0])), over, "the drawn cursor is seeded over the overlay");
    let qpc = crate::rawinput::qpc_now();
    app.feed.raw = Some(crate::rawinput::RawInput::test_queue(vec![
        RawEvent { qpc, kind: RawKind::Move { client: over.map(f32::trunc), delta: Some([0, 0]) } },
        RawEvent { qpc, kind: RawKind::Button { button: Button::MouseLeft, down: true, client: [over[0] as i32, over[1] as i32] } },
    ]));
    app.drain_input();
    let reached = app.input.mouse_left;
    crate::settings::update_live(|s| *s = saved);
    assert!(!reached, "a click consumed by the volume overlay must never reach gameplay (drawn point {over:?})");
}

/// Bug b (winit half): with high precision on, the winit copy of a click whose drawn cursor sits over
/// the shown volume overlay is the overlay's too — it must not reach the play's own click consumers
/// (here: the legacy results back button under the overlay's left strip), even though the physical OS
/// pointer (the hub pointer the window route hit-tests) is parked far away, locked where relative
/// mode left it.
#[test]
fn winit_click_over_the_volume_overlay_at_the_drawn_cursor_is_consumed() {
    let saved = crate::settings::current();
    shown_volume_overlay_point([1280.0, 720.0]);
    let (mut app, _dev) = test_app();
    let renderer = pollster::block_on(osu_render::Renderer::new_offscreen(1280, 720, Default::default())).unwrap();
    app.renderer = Some(renderer);
    app.screen = PlayPhase::Results;
    let (w, h) = app.renderer.as_ref().unwrap().size();
    let v = crate::screens::View::new(w as f32, h as f32);
    let rect = crate::screens::back_rect(&v);
    let drawn = [rect.x + rect.w / 2.0, rect.y + rect.h / 2.0];
    assert!(crate::lazer_volume::press_over_present(drawn), "setup: the back button sits under the shown volume overlay at {drawn:?}");
    app.pointer = drawn;
    crate::hub::with(|hh| hh.pointer = [9999.0, 9999.0]);
    app.handle_winit_mouse_input(MouseButton::Left, true, true);
    let reached = app.over;
    crate::settings::update_live(|s| *s = saved);
    assert!(!reached, "a winit click over the volume overlay at the drawn cursor must be consumed, not reach the results back button");
}


/// Review finding 3: with high precision mouse off the window owns the mouse, as on main — a hit key
/// pressed while the OS pointer rests on the title bar (windowed, Confine Never) judges at the last
/// window-routed cursor, never at the key report's own OS sample outside the client area.
#[test]
fn hp_off_key_press_judges_at_the_last_window_routed_cursor() {
    use crate::rawinput::{RawEvent, RawKind};
    let saved = crate::settings::current();
    let (mut app, _dev) = pointer_app(false, 1.0);
    let last_window_routed = [100.0_f32, 120.0];
    app.input.cursor = last_window_routed;
    app.input.mouse_seen = true;
    let qpc = crate::rawinput::qpc_now();
    app.feed.raw = Some(crate::rawinput::RawInput::test_queue(vec![RawEvent { qpc, kind: RawKind::Button { button: Button::Z, down: true, client: [300, -20] } }]));
    app.drain_input();
    crate::settings::update_live(|s| *s = saved);
    assert!(app.input.z, "the key press still lands");
    assert_eq!(app.input.cursor, last_window_routed, "the press judges where the window last routed the cursor, not on the title bar");
}

/// Review finding 4: an absolute pen (tablet) under high precision mouse is never rebased onto the drawn
/// cursor by a resize (Alt+Enter) — the pen's position is the OS cursor's own, so a key tap before the pen
/// moves again judges at its fresh OS sample. Only a relative mouse rebases (its physical cursor is hidden
/// somewhere else).
#[test]
fn an_absolute_pen_tap_after_a_resize_judges_at_its_fresh_os_sample() {
    let saved = crate::settings::current();
    let (mut app, _dev) = pointer_app(true, 2.0);
    assert_eq!(app.sens_move([100.0, 100.0], None), [100.0, 100.0], "an absolute report passes through unscaled");
    app.input.cursor = [256.0, 192.0];
    app.input.mouse_seen = true;
    app.renderer.as_mut().unwrap().resize(400, 300);
    let after_resize = app.sens_current([50.0, 60.0]);
    let pointer = app.pointer;
    crate::settings::update_live(|s| *s = saved);
    assert_eq!(after_resize, [50.0, 60.0], "a pen tap after a resize judges at its own OS sample, not a rebased cached place");
    assert_eq!(pointer, osu_render::window_to_view([50.0, 60.0]), "pointer follows the pen's sample");
}

/// Shows lazer's volume overlay on this thread's hub and returns a window point over it.
fn shown_volume_overlay_point(size: [f32; 2]) -> [f32; 2] {
    assert!(crate::lazer_volume::adjust(osu_lazer::volume::VolumeAction::IncreaseVolume, 1.0, false, size));
    assert!(crate::lazer_volume::test_frames(&[0, 50, 100, 150, 200]));
    for y in (0..size[1] as u32).step_by(10) {
        for x in (0..size[0] as u32).step_by(10) {
            if crate::lazer_volume::press_over_present([x as f32, y as f32]) {
                return [x as f32, y as f32];
            }
        }
    }
    panic!("a shown volume overlay must cover some window point");
}

/// Review finding 1: with high precision on the physical cursor is clipped to the window and may never
/// move again (so winit sends no `CursorMoved`), while the drawn cursor keeps moving. The volume tree
/// must still get the drawn cursor: on every change of it, and with the press itself.
#[test]
fn the_volume_overlay_follows_the_drawn_cursor_with_no_window_cursor_event() {
    use osu_ui::{Input, Vec2};
    let over = shown_volume_overlay_point([800.0, 600.0]);
    let moves = || crate::lazer_volume::test_pending_inputs().into_iter().filter_map(|i| if let Input::MouseMove(p) = i { Some(p) } else { None }).collect::<Vec<Vec2>>();
    // The physical pointer is parked elsewhere and never moves.
    crate::hub::with(|h| h.pointer = [9999.0, 9999.0]);
    let fed = crate::hub::set_drawn_pointer(Some(over));
    if let Some(ev) = &fed {
        crate::lazer_volume::route(ev, Default::default());
    }
    let after_first = moves();
    // The drag: the drawn cursor moves on, the physical one is pinned at the clip edge.
    let to = [over[0], over[1] + 10.0];
    let fed_again = crate::hub::set_drawn_pointer(Some(to));
    if let Some(ev) = &fed_again {
        crate::lazer_volume::route(ev, Default::default());
    }
    let after_drag = moves();
    let unchanged = crate::hub::set_drawn_pointer(Some(to));
    crate::hub::set_drawn_pointer(None);
    assert_eq!(after_first.last().copied(), Some(osu_ui::v2(over[0], over[1])), "the tree learns the drawn cursor without any CursorMoved");
    assert_eq!(after_drag.last().copied(), Some(osu_ui::v2(to[0], to[1])), "a drag follows the drawn cursor while the physical one is pinned");
    assert!(unchanged.is_none(), "an unchanged drawn cursor feeds nothing");
}

/// Review finding 1 (the press): a press over the volume overlay carries its own position into the
/// tree, so it lands on the meter under the pointer even when no pointer move reached the tree first.
#[test]
fn a_volume_press_carries_the_pointer_position() {
    use osu_ui::Input;
    let over = shown_volume_overlay_point([800.0, 600.0]);
    crate::hub::with(|h| h.pointer = over);
    let press = WindowEvent::MouseInput { device_id: winit::event::DeviceId::dummy(), state: ElementState::Pressed, button: MouseButton::Left };
    let used = crate::lazer_volume::route(&press, Default::default());
    let inputs = crate::lazer_volume::test_pending_inputs();
    assert!(used, "a press over the overlay is the overlay's");
    let at = inputs.iter().position(|i| matches!(i, Input::MouseButton(_, true))).expect("the press reaches the tree");
    assert!(at > 0 && inputs[at - 1] == Input::MouseMove(osu_ui::v2(over[0], over[1])), "the press is placed at the pointer first: {inputs:?}");
}

/// Review finding 2: while relative play owns the pointer, every pointer move an overlay sees is the
/// drawn cursor — a physical `CursorMoved` between a Notifications panel press and its release must not
/// drag the panel tree's pointer off the pressed button (the click would be lost on release).
#[test]
fn overlays_never_see_physical_pointer_moves_while_the_drawn_cursor_owns_the_pointer() {
    use osu_ui::{Input, Vec2};
    assert!(crate::updater::panel_input(crate::updater::PanelEvent::Toggle));
    std::thread::sleep(std::time::Duration::from_millis(700));
    for _ in 0..10 {
        crate::updater::paint(&mut Scene::new(), (1920, 1080));
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(crate::updater::panel_visible(), "the panel must be shown for this test");
    let drawn = [1800.0_f32, 300.0];
    crate::hub::with(|h| h.pointer = [640.0, 360.0]);
    crate::hub::set_drawn_pointer(Some(drawn));
    let dev = winit::event::DeviceId::dummy();
    let route = |ev: &WindowEvent| {
        let seen = crate::hub::overlay_event(ev);
        crate::updater::route_panel(seen.as_ref().unwrap_or(ev), Default::default())
    };
    route(&WindowEvent::MouseInput { device_id: dev, state: ElementState::Pressed, button: MouseButton::Left });
    // the hand jitters: the physical cursor moves a pixel between the press and the release
    route(&WindowEvent::CursorMoved { device_id: dev, position: winit::dpi::PhysicalPosition::new(641.0, 360.0) });
    route(&WindowEvent::MouseInput { device_id: dev, state: ElementState::Released, button: MouseButton::Left });
    let moves: Vec<Vec2> = crate::updater::test_pending_inputs().into_iter().filter_map(|i| if let Input::MouseMove(p) = i { Some(p) } else { None }).collect();
    crate::hub::set_drawn_pointer(None);
    crate::updater::panel_input(crate::updater::PanelEvent::Toggle);
    assert!(!moves.is_empty(), "the panel tree is fed pointer moves");
    assert!(moves.iter().all(|p| *p == osu_ui::v2(drawn[0], drawn[1])), "every move the panel sees is the drawn cursor: {moves:?}");
}

/// A quick restart (`Restart(true)`: the held retry key, a restart-on-fail mod) auto-skips the intro;
/// a normal restart (the pause/fail menu Retry buttons) shows it from the lead-in.
/// lazer: PlayerLoader.prepareNewPlayer (`AutomaticallySkipIntro |= QuickRestart`), Player.StartGameplay
/// (`SkipWhenReady`), MasterGameplayClockContainer.Skip; PauseOverlay/FailOverlay OnRetry is `Restart()`.
#[test]
fn a_quick_restart_starts_at_the_skip_target_and_a_normal_restart_at_the_lead_in() {
    let osu_text = b"osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Metadata]\nTitle:Test\nArtist:Test\nCreator:Test\nVersion:Normal\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[HitObjects]\n256,192,20000,1,0,0:0:0:0:\n";
    let (mut app, _dev) = test_app_with_map(osu_text);
    let lead_in = app.lead_in;
    let first = app.pf.map.objects.first().map(|o| (o.start_time, o.time_preempt));
    let target = crate::play_keys::skip_target(first, lead_in).expect("a 20 s intro must be skippable");
    assert!(target > lead_in + 1000.0, "the test map needs a long intro (lead_in {lead_in}, target {target})");

    app.holds.retry.press(0.0, crate::play_keys::RETRY_HOLD_MS);
    app.holds.pause.press(0.0, crate::play_keys::RETRY_HOLD_MS);
    app.holds.mouse = Some(Button::MouseLeft);
    app.restart(true);
    assert!(!app.holds.retry.active() && !app.holds.pause.active() && app.holds.mouse.is_none());
    let at = app.map_time();
    assert!((at - target).abs() < 250.0, "a quick restart starts at the skip target {target} (map_time {at})");
    assert!(app.score.scorable, "skipping only the empty intro keeps the play a score");

    app.restart(false);
    let at = app.map_time();
    assert!((at - lead_in).abs() < 250.0, "a normal restart shows the intro from the lead-in {lead_in} (map_time {at})");

    // No skippable intro (the first object comes too early): a quick restart starts at the lead-in, as before.
    let osu_text = b"osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Metadata]\nTitle:Test\nArtist:Test\nCreator:Test\nVersion:Normal\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
    let (mut app, _dev) = test_app_with_map(osu_text);
    let lead_in = app.lead_in;
    let first = app.pf.map.objects.first().map(|o| (o.start_time, o.time_preempt));
    assert_eq!(crate::play_keys::skip_target(first, lead_in), None, "the test map must have nothing to skip");
    app.restart(true);
    let at = app.map_time();
    assert!((at - lead_in).abs() < 250.0, "with nothing to skip a quick restart starts at the lead-in {lead_in} (map_time {at})");
}

/// A play that starts (or seeks) past its last object judges nothing: the results must not show
/// the skipped objects as greats (geki), 100% accuracy or a full combo — every shown number comes
/// from the same (empty) statistics as the score.
#[test]
fn a_play_past_the_last_object_shows_no_greats_no_accuracy_no_full_combo() {
    let osu_text = b"osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Metadata]\nTitle:Test\nArtist:Test\nCreator:Test\nVersion:Normal\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0\n256,192,2000,1,0\n256,192,3000,5,0\n256,192,4000,1,0\n";
    let (mut app, _dev) = test_app_with_map(osu_text);
    app.judge.seek(60_000.0);
    let input = crate::input::InputFrame { cursor: [256.0, 192.0], mouse_seen: true, ..Default::default() };
    for t in [60_000.0, 60_100.0] {
        app.judge.frame(t, &input);
    }
    assert_eq!(app.geki_katu_counts(), (0, 0), "skipped sections are not geki");
    let sm = app.judge.snapshot().expect("the finished play's numbers");
    assert_eq!((sm.great, sm.ok, sm.meh, sm.miss, sm.max_combo, sm.total_score), (0, 0, 0, 0, 0, 0));
    assert_eq!(sm.accuracy, 0.0, "nothing judged: no accuracy to show, not a vacuous 100%");
    assert_eq!(crate::screens::rank_of(sm.accuracy, sm.miss, false), "D", "nothing judged: no S rank");
}

/// A new play must start with the cursor where the mouse already is, carried over from song select and the
/// loader — not at the playfield centre. The moves made while the menu and loader were up went to them (the
/// hub's pointer), and a fresh `App` has seen none of them: its own `pointer` is still `[0, 0]` and no move
/// event reaches the play before its first frame, so seeding from its own pointer alone leaves the drawn
/// cursor in the middle until the first move of the play lands and it jumps to the mouse.
/// lazer: the framework's `MouseHandler`/`UserInputManager` mouse position persists across screens, so the
/// gameplay cursor (`GameplayCursorContainer`) starts at the real pointer.
#[test]
fn a_new_play_seeds_its_cursor_at_the_carried_over_pointer_not_the_centre() {
    let (mut app, _dev) = test_app();
    let renderer = pollster::block_on(osu_render::Renderer::new_offscreen(800, 600, Default::default())).unwrap();
    app.renderer = Some(renderer);
    // The pointer the menu last saw, where the player left the mouse in song select / the loader.
    let saved = crate::hub::with(|h| h.pointer);
    crate::hub::with(|h| h.pointer = [700.0, 500.0]);
    assert_eq!(app.pointer, [0.0, 0.0], "a new play starts with no pointer of its own");
    assert!(!app.input.mouse_seen, "no move has reached this play yet");
    app.seed_live_cursor();
    crate::hub::with(|h| h.pointer = saved);
    let want = app.renderer.as_ref().unwrap().screen_to_playfield([700.0, 500.0]);
    assert_eq!(app.input.cursor, want, "the cursor starts where the mouse is, carried over from song select");
    assert!(app.input.mouse_seen);
}

/// Retrying while the stable fail run-down is sweeping must give the new attempt its rate and pitch
/// mode back, not the swept-down ones (the sweep switches both every frame while it runs).
#[test]
fn retry_during_the_stable_fail_sweep_restores_the_play_rate_and_pitch_mode() {
    let (mut app, dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    app.entry.practice.holding = false;
    app.rate = 1.25;
    app.music.pitch_kept = true;
    app.audio.set_rate(app.rate);
    assert_eq!(app.audio.speed_mode(), SpeedMode::PreservePitch);
    app.fail_at = Some(9_000.0);
    app.start_stable_fail_sweep();
    // Half-way through the run-down: the rate is swept down and pitch-keeping is off.
    app.audio.set_rate(app.rate * 0.5);
    assert_eq!(app.audio.speed_mode(), SpeedMode::Resample);
    app.restart(true);
    app.audio.play();
    assert_eq!(app.audio.speed_mode(), SpeedMode::PreservePitch, "the pitch mode the sweep took comes back at the retry");
    // The engine has no rate getter: the fake device steps 10 ms of fake time a step (480 frames at
    // 48 kHz), so the clock's advance per step is the rate in force.
    let mut dev = dev.downcast::<osu_audio::FakeAudioDevice>().expect("the harness device");
    let at_one = app.clock.now_ms();
    for _ in 0..20 {
        dev.step();
    }
    let streamed_rate = (app.clock.now_ms() - at_one) / 200.0;
    assert!((streamed_rate - app.rate).abs() < 0.05, "the rate the sweep ran down to ({streamed_rate}) comes back at the retry ({})", app.rate);
    assert_eq!(app.music.fail_pitch_restore, None);
}

#[test]
fn lazer_key_overlay_counts_the_finishing_press_even_when_late() {
    let saved = crate::settings::current();
    crate::settings::update_live(|s| s.presentation = crate::settings::Presentation::Lazer);
    for ms in [9970.0, 10032.0] {
        let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
        app.entry.practice.holding = false;
        let event = |time_ms, kind| TimedInput { time_ms, kind, stamp_qpc: 0 };
        app.feed_events(&[
            event(9300.0, InputKind::Move { cursor: [256.0, 192.0] }),
            event(ms, InputKind::Button { button: Button::Z, down: true }),
            event(ms + 12.0, InputKind::Button { button: Button::X, down: true }),
        ]);
        assert!(app.judge.score_completed());
        assert_eq!(app.key_overlay.count, [1, 0, 0, 0]);
        assert_eq!(app.key_overlay.down, [true, true, false, false]);
        assert!(app.pf.break_for_score(ms + 12.0, app.judge.score_completed()));
        app.seek_to(9000.0);
        assert!(!app.pf.break_for_score(9000.0, app.judge.score_completed()));
    }
    crate::settings::update_live(|s| *s = saved);
}

#[test]
fn lazer_results_wait_for_the_first_score_poll_after_the_actual_final_judgement() {
    let delay = results_open_delay(false, true);
    for (ms, hit) in [(9970, true), (10032, true), (10200, false)] {
        let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
        let start = Instant::now();
        let mut input = InputFrame { cursor: [256.0, 192.0], mouse_seen: true, ..Default::default() };
        for t in (9000..ms).step_by(5) {
            if !hit && t > 10000 { break; }
            app.judge.frame(t as f64, &input);
        }
        assert!(!app.lazer_results_due(start, delay));
        input.z = hit;
        app.judge.frame(ms as f64, &input);
        let completed = start + Duration::from_millis(200);
        assert!(!app.lazer_results_due(completed, delay));
        assert_eq!(app.results.completed_at, Some(completed));
        app.rate = 1.5;
        assert!(!app.lazer_results_due(completed + Duration::from_millis(999), delay));
        assert!(!app.lazer_results_due(completed + Duration::from_millis(1000), delay));
        assert!(!app.lazer_results_due(completed + Duration::from_millis(1049), delay));
        assert!(app.lazer_results_due(completed + Duration::from_millis(1050), delay));
        app.seek_to(9000.0);
        assert!(!app.lazer_results_due(completed + Duration::from_secs(2), delay));
        assert_eq!(app.results.completed_at, None);
    }
}

/// The practice seek-forward key near the end of a map must land at the end, not jump past the last
/// notes (the replay arrow-key path already clamps to the end; the practice path must too).
#[test]
fn practice_seek_forward_near_the_end_lands_at_the_end_not_past_it() {
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    let end = app.pf.end_ms();
    app.seek_to(end - 1000.0);
    app.seek_by(5_000.0);
    let landed = app.map_time();
    assert!(landed < end + 500.0 && landed > end - 500.0, "seek +5 s from end-1 s must land at the end ({end}), landed {landed}");
    assert_eq!(app.screen, PlayPhase::Play);
    assert!(!app.results.shown, "landing at the end must not finish the play at once");
    assert!(results_due_after(true, false, false, end + crate::screens::RESULTS_OPEN_MS, end, app.rate, crate::screens::RESULTS_OPEN_MS), "the normal finish opens after the results delay past the end");
}

#[test]
fn practice_bookmarks_skip_unplayable_points_and_allow_one_second_to_go_back_again() {
    let map = std::str::from_utf8(ONE_CIRCLE_AT_10S).unwrap().replace("[Metadata]",
        "[Editor]\nBookmarks: -99999, 1000, 5000, 8000, 99999\n\n[Metadata]");
    let (mut app, _dev) = test_app_with_map(map.as_bytes());
    app.entry.practice.holding = false;
    app.key(KeyCode::AltLeft, true, false);
    app.section = SectionLoop::from_points(1000.0, 4000.0);
    app.key(KeyCode::ArrowRight, true, false);
    assert!((app.map_time() - 1000.0).abs() < 20.0);
    assert!(app.section.range().is_some());
    assert!(!app.score.scorable);
    app.key(KeyCode::ArrowRight, true, false);
    assert!((app.map_time() - 5000.0).abs() < 20.0);
    assert!(app.section.range().is_none(), "a jump past B must stay there");
    app.rate = 1.5;
    app.seek_to(6250.0);
    app.key(KeyCode::ArrowLeft, true, false);
    assert!((app.map_time() - 1000.0).abs() < 20.0, "1250 map ms is less than a second at 1.5x");
    app.pause.flow = PauseFlow::Paused;
    app.seek_to(6250.0);
    app.key(KeyCode::ArrowLeft, true, false);
    assert!((app.map_time() - 5000.0).abs() < 20.0, "no lenience when paused");
    app.seek_to(9000.0);
    app.key(KeyCode::ArrowRight, true, false);
    assert_eq!(app.notice.as_ref().unwrap().0.as_ref(), "no later bookmark");
    assert!((app.map_time() - 9000.0).abs() < 20.0);
    app.section = SectionLoop::from_points(8500.0, 9500.0);
    fill_audio_queue(&app);
    app.key(KeyCode::ArrowLeft, true, false);
    assert_eq!(app.section.range(), Some((8500.0, 9500.0)));
    assert!(app.notice.as_ref().unwrap().0.contains("Audio busy"));
}

/// A hit key held through a seek must not hit what the seek lands on: lazer carries only releases over
/// a restart (`PassThroughInputManager.syncReleasedInputs`), and the press after a release hits again.
#[test]
fn a_key_held_through_a_seek_does_not_hit_and_a_fresh_press_does() {
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    app.entry.practice.holding = false;
    app.input.mouse_seen = true;
    app.input.cursor = [256.0, 192.0];
    app.input.z = true;
    app.feed.feeder.frame(app.judge.as_mut(), &app.input, 9_000.0);
    app.seek_to(10_000.0);
    app.feed.feeder.frame(app.judge.as_mut(), &app.input, 10_000.0);
    assert!(app.judge.result(0).is_none(), "a key held through the seek must not hit the circle under the cursor");
    app.feed_events(&[
        TimedInput { time_ms: 10_010.0, kind: InputKind::Button { button: Button::Z, down: false }, stamp_qpc: 0 },
        TimedInput { time_ms: 10_020.0, kind: InputKind::Button { button: Button::Z, down: true }, stamp_qpc: 0 },
    ]);
    let r = app.judge.result(0).expect("the fresh press hits the circle");
    assert!(!r.skipped && r.kind != crate::skin::Judgement::Miss, "a fresh press after the release hits, got {:?}", r.kind);
}

/// A dropped-file import finishing during a direct play: kept back while the play runs, shown on the pause —
/// lazer's `NotificationOverlay` holds its posts while `Player` has the overlays disabled (active gameplay).
#[test]
fn an_import_line_in_a_direct_play_waits_out_gameplay_then_shows() {
    use crate::input_modes::LocalUserPlayingState;
    assert!(super::play_control::import_poll_wanted(false), "a direct play polls its imports itself");
    assert!(!super::play_control::import_poll_wanted(true), "a menu play leaves its outcome to the menu loop");
    assert!(!super::play_control::import_notices_ready(LocalUserPlayingState::Playing));
    assert!(super::play_control::import_notices_ready(LocalUserPlayingState::Break));
    assert!(super::play_control::import_notices_ready(LocalUserPlayingState::NotPlaying));

    // Gameplay already under way at the fake clock's start (the first circle is inside the lead-in's reach, the
    // second far ahead), so the play is in active gameplay, not in the lead-in break.
    let osu_text = b"osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Metadata]\nTitle:Test\nArtist:Test\nCreator:Test\nVersion:Normal\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n256,192,60000,1,0,0:0:0:0:\n";
    let (mut app, _dev) = test_app_with_map(osu_text);
    assert_eq!(app.local_user_playing_state(), LocalUserPlayingState::Playing, "the test play is in active gameplay");
    app.note_import_outcome("Imported 1 beatmap set".into());
    assert_eq!(app.pending_import_notices, ["Imported 1 beatmap set"], "kept back during gameplay");
    assert!(app.notice.is_none(), "nothing shows mid-play");

    app.pause.flow = PauseFlow::Paused;
    app.flush_import_notices();
    assert!(app.pending_import_notices.is_empty(), "shown on the pause");
    assert_eq!(app.notice.as_ref().map(|(t, _)| t.as_ref()), Some("Imported 1 beatmap set"));
}

#[test]
fn autopilot_continue_shows_the_delayed_countdown_and_a_click_does_not_skip_it() {
    // lazer: DrawableOsuRuleset.CreateResumeOverlay gives an Autopilot play the DelayedResumeOverlay, not the
    // click-to-resume cursor: Continue shows the countdown, the clock stays stopped, a click confirms nothing, and
    // Escape cancels back to the pause menu (Player.Pause while resuming: CancelResume).
    let (mut app, _dev) = test_app();
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    menus.show_pause(0, osu_lazer::overlay::PlayInfo { progress: None, accuracy: None });
    app.overlays.menus = Some(menus);
    app.mods.assist.autopilot = true;
    app.from_menu = true;
    app.pause.flow = PauseFlow::Paused;
    app.screen = PlayPhase::Pause;

    // at map time 0 this map is in its opening break, where lazer resumes at once; play from inside the objects
    app.seek_to(10_000.0);
    app.pause.flow = PauseFlow::Paused;
    app.screen = PlayPhase::Pause;
    app.begin_resume();
    assert!(app.pause.flow.waiting(), "the countdown waits like the resume overlay does");
    assert!(app.pause.flow.paused(), "the gameplay clock must not restart when the countdown starts");
    assert!(app.overlays.menus.as_ref().unwrap().delayed_resume_visible(), "Continue shows the delayed countdown");

    // a click at the centre confirms nothing (the countdown is not skipped)
    app.feed_events(&[
        TimedInput { time_ms: 100.0, kind: InputKind::Move { cursor: [640.0, 360.0] }, stamp_qpc: 0 },
        TimedInput { time_ms: 100.0, kind: InputKind::Button { button: Button::MouseLeft, down: true }, stamp_qpc: 0 },
        TimedInput { time_ms: 101.0, kind: InputKind::Button { button: Button::MouseLeft, down: false }, stamp_qpc: 0 },
    ]);
    app.tick_lazer_overlays();
    assert!(app.pause.flow.waiting() && app.pause.flow.paused(), "a click during the countdown must not resume");

    // Escape cancels the countdown back to the pause menu
    app.key(KeyCode::Escape, true, false);
    assert!(!app.pause.flow.waiting(), "Escape cancels the countdown");
    assert!(app.pause.flow.paused() && app.screen == PlayPhase::Pause, "Escape brings the pause menu back");
    assert!(!app.overlays.menus.as_ref().unwrap().delayed_resume_visible(), "the countdown hid with the cancel");
}

/// With "hold to pause" on (`AlwaysRequireHoldingForPause`), Escape during the Autopilot countdown does
/// not cancel it at once: the press only begins the hold (`HoldButton.OnPressed` -> `BeginConfirm`), a
/// release aborts it (`OnReleased` -> `AbortConfirm`), and holding it to the delay cancels the resume
/// back to the pause menu (`Player.Pause` while resuming -> `CancelResume`) — the hold delay is zeroed
/// here so the completion is one frame tick, not a sleep.
/// lazer: HoldForMenuButton.cs HoldButton.OnPressed/OnReleased (320/346), Player.cs Pause (1079-1083)
#[test]
fn escape_during_the_countdown_begins_a_hold_when_holding_to_pause_is_on() {
    crate::settings::update_live(|s| {
        s.require_hold = true;
        s.hold_delay = 0.0;
    });
    let (mut app, _dev) = test_app();
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    menus.show_pause(0, osu_lazer::overlay::PlayInfo { progress: None, accuracy: None });
    app.overlays.menus = Some(menus);
    app.mods.assist.autopilot = true;
    app.from_menu = true;
    app.seek_to(10_000.0);
    app.pause.flow = PauseFlow::Paused;
    app.screen = PlayPhase::Pause;
    app.begin_resume();
    assert!(app.pause.flow.waiting(), "the countdown is up");

    app.key(KeyCode::Escape, true, false);
    assert!(app.pause.flow.waiting(), "the press only begins the hold: the countdown is not cancelled at once");
    app.key(KeyCode::Escape, false, false);
    assert!(app.pause.flow.waiting(), "releasing the key aborts the hold: the countdown is still up");

    app.key(KeyCode::Escape, true, false);
    app.tick_lazer_overlays();
    assert!(!app.pause.flow.waiting(), "holding Escape to the delay cancels the countdown");
    assert!(app.pause.flow.paused() && app.screen == PlayPhase::Pause, "the pause menu is back");
    assert!(!app.overlays.menus.as_ref().unwrap().delayed_resume_visible(), "the countdown hid with the cancel");
    crate::settings::update_live(|s| {
        s.require_hold = false;
        s.hold_delay = 200.0;
    });
}

#[test]
fn live_audio_offset_changes_match_the_lazer_clock_at_every_rate() {
    use osu_lazer::settings::model::SettingChange;

    let path = crate::manifest_dir().join("../../reference/golden/clock-offsets/clock-offsets.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        assert!(std::env::var_os("OSU_RS_ALLOW_SKIP").is_some_and(|v| v == "1"), "{} is missing", path.display());
        return;
    };
    let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
    let rows = doc["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 45);
    let (mut app, _device) = test_app();
    let mut settings = crate::settings::Settings::default();
    for row in rows {
        let ms = |key: &str| row[key].as_f64().unwrap();
        let read = crate::offsets::LazerOffsets::from_json(&serde_json::json!({
            "global_audio_offset_ms": 0,
            "platform_offset_ms_windows": if row["platform"] == "windows" { 15 } else { -10 },
            "set_online_offsets_ms": { "AB": ms("online_ms") }
        })).unwrap();
        let platform = ms("platform_ms");
        if cfg!(windows) == (row["platform"] != "non-windows") {
            assert_eq!(read.platform_clock_offset(), platform);
        }
        app.rate = ms("rate");
        app.timing.platform_ms = platform + read.online_clock_offset("ab");
        app.timing.offsets.beatmap_ms = ms("beatmap_ms");
        crate::lazer_settings::apply_change(&mut settings, &SettingChange::AudioOffset(ms("global_ms")), &[], &[]);
        app.apply_settings(&settings);
        // lazer's clock sums the offsets; the tempo stream's playback lead is its audio's, not its clock's, and comes on top
        let want = ms("total_ms") + crate::offsets::tempo_offset_ms(app.rate, app.music.pitch_kept) * app.rate;
        assert!((app.timing.offsets.total(app.rate) - want).abs() < 1e-9, "{row}: {}", app.timing.offsets.total(app.rate));
        assert!((app.map_time() - (app.clock.now_ms() + want)).abs() < 1e-9, "{row}");
    }
}

#[test]
fn half_time_music_lead_only_applies_while_stretching() {
    let (mut app, _dev) = test_app();
    let base = app.timing.offsets;
    app.set_rate(0.75);
    // `tempo_offset_ms(0.75)` is -18.5 wall ms, 13.875 map ms at 0.75x
    assert_eq!(app.timing.offsets.audio_time(1000.0, app.rate), base.audio_time(1000.0, app.rate) + 13.875);
    app.toggle_pitch();
    assert_eq!(app.timing.offsets, base);
    app.toggle_pitch();
    app.set_rate(1.0);
    assert_eq!(app.timing.offsets, base);
}

#[test]
fn practice_keys_change_real_rate_difficulty_loop_and_offset_state() {
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    app.entry.practice.holding = false;
    app.seek_to(8000.0);
    app.key(KeyCode::KeyI, true, false);
    app.key(KeyCode::BracketRight, true, false);
    assert_eq!(app.rate, 1.05);
    app.key(KeyCode::BracketLeft, true, false);
    assert_eq!(app.rate, 1.0);
    app.args.extras.cinema = true;
    app.key(KeyCode::ArrowUp, true, false);
    assert!(app.pf.cinema);
    app.key(KeyCode::ArrowUp, true, true);
    app.key(KeyCode::PageUp, true, false);
    assert_eq!(app.pf.map.difficulty.ar, 5.1);
    assert_eq!(app.pf.map.difficulty.cs, 4.1);
    assert_eq!(app.pf.map.objects[0].time_preempt, 1185.0);
    assert!((app.map_time() - 8000.0).abs() < 20.0);
    app.seek_to(9500.0);
    app.key(KeyCode::KeyO, true, false);
    let (a, b) = app.section.range().unwrap();
    assert!((a - 8000.0).abs() < 20.0 && (b - 9500.0).abs() < 20.0, "A={a}, B={b}");
    app.key(KeyCode::KeyP, true, false);
    assert!(app.section.range().is_none());
    app.key(KeyCode::Period, true, false);
    app.key(KeyCode::NumpadAdd, true, false);
    app.key(KeyCode::AltLeft, true, false);
    app.key(KeyCode::NumpadSubtract, true, false);
    assert_eq!((app.timing.offsets.extra_ms, app.timing.offsets.beatmap_ms), (1.0, 4.0));
    app.key(KeyCode::Comma, true, false);
    assert_eq!(app.timing.offsets.extra_ms, 0.0);
    assert!(!app.score.scorable);
    app.restart(true);
    assert!(!app.score.scorable, "the rebuilt difficulty persists across attempts");
}

#[test]
fn a_loop_stays_practice_until_cleared_and_restarted() {
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    app.section.set_a(-1000.0);
    app.set_loop_point(true);
    assert!(app.section.range().is_some() && !app.score.scorable);
    app.restart(true);
    assert!(!app.score.scorable);
    app.clear_loop();
    app.restart(true);
    assert!(app.score.scorable);
}

/// A play the player loader prepared starts at its negative lead-in, as one started without the loader does: the
/// map below has its first circle at 833 ms (AR 7), so lazer starts at 833 - max(2000, 900) = -1167 ms.
/// Guards the install step (a negative first seek is kept). The loader path once clamped that seek to 0 where it builds
/// the pending music in new_play.rs; that line is proved by the screen recording in the commit, not by this test.
// lazer: DrawableOsuRuleset.GameplayStartTime, MasterGameplayClockContainer.findEarliestStartTime
#[test]
fn a_loader_prepared_play_starts_at_its_negative_lead_in() {
    let osu_text = b"osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:7\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,2,0,60,1,0\n\n[HitObjects]\n256,192,833,1,0,0:0:0:0:\n256,192,2000,1,0,0:0:0:0:\n";
    let (mut app, _dev) = test_app_with_map(osu_text);
    let lead_in = app.lead_in;
    assert_eq!(lead_in, -1167.0);
    let music = osu_audio::AudioEngine::decode_virtual_music(10_000.0, 0.0, None);
    let pending = PendingMusic { music, map_first: lead_in, rate: 1.0, mode: SpeedMode::PreservePitch, switch_exclusive: false };
    app.install_pending_music(pending).unwrap();
    let t = app.map_time();
    assert!((t - lead_in).abs() < 50.0, "the play must start at its lead-in {lead_in} ms, not at {t} ms");
}

#[test]
fn stable_continue_waits_for_a_fresh_press_at_the_paused_cursor() {
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    let Ok(renderer) = pollster::block_on(Renderer::new_offscreen(1920, 1080, Default::default())) else {
        eprintln!("SKIPPED: no offscreen GPU");
        return;
    };
    let old = crate::settings::presentation();
    crate::settings::update_live(|s| s.presentation = crate::settings::Presentation::Stable);
    // The first eight seconds are an opening break, where Continue is immediate.
    app.seek_to(9500.0);
    let target = renderer.screen_to_playfield([650.0, 530.0]);
    let away = renderer.screen_to_playfield([1270.0, 713.0]);
    app.renderer = Some(renderer);
    app.input.cursor = target;
    app.input.mouse_seen = true;
    app.open_pause();
    app.pointer = [1120.0, 310.0];
    app.menu_click();
    assert!(app.pause.flow.paused() && app.pause.flow.waiting());
    let event = |kind| TimedInput { time_ms: 9500.0, kind, stamp_qpc: 0 };
    let press = |down| event(InputKind::Button { button: Button::MouseLeft, down });
    app.feed_events(&[event(InputKind::Move { cursor: away }), press(true)]);
    assert!(app.pause.flow.paused() && app.pause.flow.waiting());
    assert_eq!(app.input.cursor, target);
    app.feed_events(&[event(InputKind::Move { cursor: target }), press(true)]);
    assert!(app.pause.flow.paused() && app.pause.flow.waiting(), "holding a button while moving in cannot resume");
    app.feed_events(&[press(false), press(true)]);
    assert!(!app.pause.flow.paused() && !app.pause.flow.waiting() && app.screen == PlayPhase::Play);
    crate::settings::update_live(|s| s.presentation = old);
}

#[test]
fn stable_watch_result_replays_the_finished_attempt_without_scoring_again() {
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    app.entry.practice.holding = false;
    let mut input = InputFrame { cursor: [256.0, 192.0], mouse_seen: true, ..Default::default() };
    for ms in (9000..=10500).step_by(10) {
        input.z = ms == 10000;
        app.judge.frame(ms as f64, &input);
    }
    assert_eq!(app.judge.snapshot().unwrap().great, 1);
    for _ in 0..2 {
        app.screen = PlayPhase::Results;
        app.watch_result();
        assert!(app.watching_replay() && app.screen == PlayPhase::Play);
        assert!(!app.score.scorable && !app.score.scorable_base);
        assert!(app.judge.recorded_frames().is_none());
        let judge = &mut app.judge;
        app.watch.replay.as_mut().unwrap().advance(10500.0, |f| {
            judge.replay_frame(f.time, &Replay::input_of(f), 10500.0);
        });
        assert_eq!(app.judge.snapshot().unwrap().great, 1);
    }
}

/// The replay mistake keys (F8/F9, Shift for the 50s/100s) and "practice this" (F6), driven
/// through the real key handler over a hand-encoded analysis: a slider break at 2500, an Ok
/// at 4000 and a miss at 7000 on the `replay_analysis` map (first object 1000, last end 7000,
/// lead-in -1000). The next-mistake seek lands 1000 ms before the mistake; practice-this
/// leaves the replay for a live play looping the nearest mistake's section.
#[test]
fn replay_mistake_keys_seek_and_practice_this_starts_the_section_loop() {
    use osu_judge::{HitResult, Judgement, JudgementScore, NestedKind};
    const MAP: &[u8] = b"osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n100,100,1000,1,0\n100,200,2000,2,0,L|380:200,1,280\n480,100,4000,1,0\n480,100,4500,1,0\n480,100,5000,1,0\n480,100,6000,1,0\n480,100,7000,1,0\n";
    let judgement = |index: usize, nested: Option<NestedKind>, time: f64, result: HitResult, max_result: HitResult, offset: f64, rate: f64| Judgement {
        index,
        nested,
        nested_index: None,
        time,
        end_time: time,
        time_offset: offset,
        result,
        max_result,
        total_score: 0,
        combo: 0,
        health_before: 0.0,
        health_change: 0.0,
        health: 0.0,
        gameplay_rate: rate,
        position: None,
        score: JudgementScore::default(),
    };
    let (mut app, _dev) = test_app_with_map(MAP);
    app.entry.practice.holding = false;
    app.watch.replay = Some(Replay::from_frames(&app.pf.map, &[]));
    // No analysis yet (an Autopilot replay leaves the holder empty): the keys do nothing.
    app.seek_to(0.0);
    app.key(KeyCode::F9, true, false);
    assert!((app.map_time() - 0.0).abs() < 20.0, "no analysis, no seek: {}", app.map_time());
    let judgements = vec![
        judgement(1, Some(NestedKind::Head), 2000.0, HitResult::Great, HitResult::Great, 20.0, 1.0),
        judgement(1, Some(NestedKind::Tick), 2500.0, HitResult::LargeTickMiss, HitResult::LargeTickHit, 0.0, 1.0),
        judgement(2, None, 4000.0, HitResult::Ok, HitResult::Great, 60.0, 2.0),
        judgement(6, None, 7000.0, HitResult::Miss, HitResult::Great, 180.0, 1.0),
    ];
    app.watch.stats = crate::replay_stats::ReplayStatsHolder::from_analysis(crate::replay_analysis::ReplayAnalysis::from_judgements(&app.pf.map, judgements));
    // Next mistake from 0: the 2500 slider break, landed a second early.
    app.key(KeyCode::F9, true, false);
    assert!((app.map_time() - 1500.0).abs() < 20.0, "next mistake lands at 1500, at {}", app.map_time());
    // Previous from there: none before 1500.
    app.key(KeyCode::F8, true, false);
    assert!((app.map_time() - 1500.0).abs() < 20.0, "no earlier mistake: stays at {}", app.map_time());
    // Next at the last mistake (7000): nothing. Previous from 7000: the 2500 break.
    app.seek_to(7000.0);
    app.key(KeyCode::F9, true, false);
    assert!((app.map_time() - 7000.0).abs() < 20.0, "next at the last mistake does nothing, at {}", app.map_time());
    app.key(KeyCode::F8, true, false);
    assert!((app.map_time() - 1500.0).abs() < 20.0, "previous from 7000 lands at 1500, at {}", app.map_time());
    // With Shift held, next from 2500 stops at the 100 (4000), a second early.
    app.seek_to(2500.0);
    app.key(KeyCode::ShiftLeft, true, false);
    app.key(KeyCode::F9, true, false);
    assert!((app.map_time() - 3000.0).abs() < 50.0, "Shift next from 2500 lands at 3000, at {}", app.map_time());
    app.key(KeyCode::ShiftLeft, false, false);
    assert_eq!(app.rate, 1.0, "releasing Shift gives the fast-forward rate back");
    // Practice this at 6500: the section around the 2500 break is (1000, 3500) — 2500-2000
    // clamped to the first object 1000, 2500+1000. The play starts a loop lead-in (1500 ms,
    // the default) before A, clamped to the lead-in (-1000): max(1000-1500, -1000) = -500.
    app.seek_to(6500.0);
    app.key(crate::replay_stats::PRACTICE_THIS_KEY, true, false);
    assert!(app.watch.replay.is_none() && !app.watching_replay(), "the replay is left");
    assert_eq!(app.section.range(), Some((1000.0, 3500.0)), "the started play loops the break's section");
    assert!(!app.score.scorable, "a practice section is not a score");
    assert!(app.judge.recorded_frames().is_some(), "the new judge records live input (it is not playing the replay back)");
    assert!((app.map_time() - -500.0).abs() < 50.0, "the play starts at the section target -500, at {}", app.map_time());
    assert_eq!(app.notice.as_ref().map(|(t, _)| t.as_ref()), Some("practising 1.0 s to 3.5 s"));
    // The mistake keys now do nothing: this is a live play, not a watched replay.
    app.key(KeyCode::F9, true, false);
    assert!((app.map_time() - -500.0).abs() < 50.0, "no replay, no mistake seek");
}

/// Waits for `app`'s replay analysis thread (the one holder run) and returns its analysis.
fn waited_analysis(app: &mut App) -> Arc<crate::replay_analysis::ReplayAnalysis> {
    let deadline = Instant::now() + std::time::Duration::from_secs(30);
    loop {
        if let Some(a) = app.watch.stats.analysis() {
            return a;
        }
        assert!(Instant::now() < deadline, "the analysis thread never delivered");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn record_missed_circle() -> (App, Box<dyn std::any::Any>) {
    let (mut app, dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    app.entry.practice.holding = false;
    let input = InputFrame { cursor: [256.0, 192.0], mouse_seen: true, ..Default::default() };
    for ms in (9000..=10500).step_by(10) {
        app.judge.frame(ms as f64, &input);
    }
    assert_eq!(app.judge.snapshot().unwrap().miss, 1, "nothing was pressed");
    app.screen = PlayPhase::Results;
    (app, dev)
}

fn watch_missed_circle() -> (App, Box<dyn std::any::Any>) {
    let (mut app, dev) = record_missed_circle();
    app.watch_result();
    assert!(app.watching_replay() && app.screen == PlayPhase::Play);
    (app, dev)
}

#[test]
fn seeking_a_replay_preserves_the_held_key_and_only_counts_the_recorded_tap() {
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    let frame = |time, left, right| osu_judge::ReplayFrame { time, x: 256.0, y: 192.0, left, right };
    // Press off the circle, then move onto it while holding X. Even a press outside
    // the OD5 Meh window could otherwise judge a Miss within the 400 ms window.
    app.watch.replay = Some(Replay::from_frames(&app.pf.map, &[
        osu_judge::ReplayFrame { x: 0.0, ..frame(9900.0, false, true) },
        frame(10000.0, false, true),
        frame(10022.0, false, false),
        frame(10066.0, true, false),
        frame(10070.0, false, false),
    ]));
    // The player may have a different key down while watching.
    app.input.z = true;
    for (start, rebuild) in [(10000.0, false), (9999.0, false), (10000.0, true)] {
        assert!(app.seek_to(start));
        if rebuild {
            app.nudge_difficulty(crate::practice::Knob::Ar, 0.1);
            assert!(app.pf.map.difficulty.ar > 5.0);
        }
        let replay = app.watch.replay.as_mut().unwrap();
        replay.advance(10020.0, |f| app.judge.replay_frame(f.time, &Replay::input_of(f), 10020.0));
        assert!(app.judge.result(0).is_none(), "holding X across the jump produced a hit");
        replay.advance(10075.0, |f| app.judge.replay_frame(f.time, &Replay::input_of(f), 10075.0));
        assert_eq!(app.judge.result(0).unwrap().time_ms, 10066.0);
    }
}

#[test]
fn paused_seek_keeps_the_replay_press_down_on_resume() {
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    app.entry.practice.holding = false;
    let frame = |time, right| osu_judge::ReplayFrame { time, x: 0.0, y: 192.0, left: false, right };
    app.watch.replay = Some(Replay::from_frames(&app.pf.map, &[frame(9200.0, false), frame(9900.0, true), frame(10000.0, true), frame(10022.0, false)]));
    app.toggle_pause();
    assert!(app.seek_to(10000.0));
    let held = app.key_overlay.down;
    assert!(held.iter().any(|&d| d));
    assert_eq!(app.key_overlay.count.iter().sum::<u32>(), 1);
    app.toggle_pause();
    assert!(!app.pause.flow.paused());
    assert_eq!(app.key_overlay.down, held, "resuming must not release replay input");
    app.watch.replay.as_mut().unwrap().advance(10015.0, |f| {
        let input = Replay::input_of(f);
        app.key_overlay.observe_counting(&input, f.time, app.pf.keys_counting(f.time, app.judge.score_completed()));
        app.judge.replay_frame(f.time, &input, 10015.0);
    });
    assert_eq!(app.key_overlay.count.iter().sum::<u32>(), 1);
    assert!(app.judge.result(0).is_none());
}

#[test]
fn replay_seek_counts_the_final_hit_but_not_later_presses_in_lazer() {
    let saved = crate::settings::current();
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    let frame = |time, right| osu_judge::ReplayFrame { time, x: 256.0, y: 192.0, left: false, right };
    app.watch.replay = Some(Replay::from_frames(&app.pf.map, &[frame(9800.0, false), frame(9900.0, true), frame(9950.0, false), frame(9975.0, true)]));
    // Precomputed passes stop at completion. Rewind through real playback history, which includes later taps.
    let replay = app.watch.replay.as_mut().unwrap();
    replay.advance(9800.0, |_| {});
    replay.advance(10000.0, |_| {});
    for (mode, expected) in [(crate::settings::Presentation::Lazer, 1), (crate::settings::Presentation::Stable, 2)] {
        crate::settings::update_live(|s| s.presentation = mode);
        assert!(app.seek_to(10000.0));
        assert_eq!(app.judge.result(0).unwrap().time_ms, 9900.0);
        assert!(app.judge.score_completed());
        assert_eq!(app.key_overlay.count.iter().sum::<u32>(), expected);
        assert!(app.key_overlay.down.iter().any(|&d| d));
    }
    crate::settings::update_live(|s| *s = saved);
}

/// Paused, no later frame moves the cursor: the seek itself must show the replay's input at its target, not at the last
/// update pass before it, also past the end of the judged play.
// lazer: FrameStabilityContainer.updateClock runs on while paused with a replay attached, up to the reference time.
#[test]
fn a_paused_replay_seek_shows_the_cursor_at_the_target() {
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    app.entry.practice.holding = false;
    let frame = |time, x, right| osu_judge::ReplayFrame { time, x, y: 192.0, left: false, right };
    app.watch.replay = Some(Replay::from_frames(&app.pf.map, &[frame(9000.0, 0.0, false), frame(9400.0, 400.0, false), frame(10000.0, 256.0, true), frame(12000.0, 456.0, false)]));
    app.toggle_pause();
    assert!(app.pause.flow.paused());
    for (t, x) in [(9203.0, 203.0), (9101.0, 101.0), (9307.0, 307.0), (9400.0, 400.0)] {
        assert!(app.seek_to(t));
        assert!((app.input.cursor[0] - x).abs() < 1e-3, "at {t}: {:?}", app.input.cursor);
        assert!(!app.input.x);
    }
    let target = app.pf.end_ms();
    assert!(app.seek_to(target));
    let x = 256.0 + (target - 10000.0) as f32 / 10.0;
    assert!((app.input.cursor[0] - x).abs() < 1e-3 && app.input.x, "at {target}: {:?}", app.input);
}

#[test]
fn seeking_a_replay_keeps_an_earlier_on_circle_press() {
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    let frame = |time| osu_judge::ReplayFrame { time, x: 256.0, y: 192.0, left: false, right: true };
    app.watch.replay = Some(Replay::from_frames(&app.pf.map, &[frame(9900.0), frame(10000.0)]));
    assert!(app.seek_to(10000.0));
    assert_eq!(app.judge.result(0).unwrap().time_ms, 9900.0);
    let counts = app.key_overlay.count;
    assert_eq!(counts.iter().sum::<u32>(), 1);
    assert!(app.seek_to(9700.0));
    assert_eq!(app.key_overlay.count, [0; 4]);
    assert!(app.seek_to(10000.0));
    assert_eq!(app.key_overlay.count, counts);
}

#[test]
fn replay_speed_returns_after_shift_release_when_audio_is_busy() {
    let (mut app, dev) = watch_missed_circle();
    let mut dev = dev.downcast::<osu_audio::FakeAudioDevice>().unwrap();
    app.key(KeyCode::ShiftLeft, true, false);
    assert_eq!(app.rate, 2.0);
    fill_audio_queue(&app);
    app.key(KeyCode::ShiftLeft, false, false);
    dev.step();
    app.frame();
    assert_eq!(app.rate, 1.0, "release must survive a full audio queue");
    assert!(app.watch.before_fast_forward.is_none());
}

#[test]
fn f6_starts_live_input_without_the_replays_buttons_or_pause_cooldown() {
    let (mut app, _dev) = watch_missed_circle();
    waited_analysis(&mut app);
    app.input = InputFrame { cursor: [1.0, 1.0], z: true, mouse_seen: true, ..Default::default() };
    app.key_overlay.count = [12; 4];
    app.pause.last_at = Some(12_000.0);
    app.args.loop_lead_in = Some(400.0);
    app.key(KeyCode::F6, true, false);
    assert!(app.watch.replay.is_none() && !app.input.z);
    assert_eq!(app.input.cursor, crate::cursor::CENTRE);
    assert_eq!(app.pause.last_at, None);
    assert_eq!(app.key_overlay.count, [0; 4]);
    let (start, end) = app.section.range().unwrap();
    assert!(start <= 10_000.0 && 10_000.0 < end, "the last miss must be inside the half-open loop");
    assert_eq!(app.map_time(), (start - 400.0).max(app.lead_in));
    for ms in (app.map_time() as i32..10_000).step_by(10) {
        app.feed.feeder.frame(app.judge.as_mut(), &app.input, f64::from(ms));
    }
    app.feed_events(&[TimedInput { time_ms: 10_000.0, kind: InputKind::Button { button: Button::Z, down: true }, stamp_qpc: 0 }]);
    assert_eq!(app.judge.snapshot().unwrap().great, 1, "the first tap of the same key must count, got {:?}, input {:?}, paused {}", app.judge.result(0), app.input, app.pause.flow.paused());
    assert_eq!(app.judge.section_stats().judged, 1);
}

#[test]
fn stable_replay_reattaches_after_an_ar_change_and_leaves_no_marks_in_practice() {
    let (mut app, _dev) = watch_missed_circle();
    let mut previous = 0;
    for rebuild in [false, true] {
        if rebuild { app.key(KeyCode::ArrowUp, true, false); }
        waited_analysis(&mut app);
        let generation = app.watch.stats.generation();
        assert_ne!(generation, previous);
        previous = generation;
        assert_eq!(app.pf.stable_tools.as_ref().unwrap().cursor_alpha(true), 0.0);
        for enabled in [true, false, true] {
            app.sync_replay_timeline(enabled);
            assert_eq!(app.pf.stable_timeline_gen, if enabled { generation } else { 0 });
        }
    }
    app.key(KeyCode::F6, true, false);
    assert!(app.pf.stable_tools.is_none() && app.pf.stable_timeline_gen == 0);
    assert!(app.watch.stats.analysis().is_none());
}

#[test]
fn replay_marks_clear_from_the_lazer_hud_on_f6() {
    let (mut app, _dev) = watch_missed_circle();
    let assets = crate::skin::asset_dir().unwrap();
    let mut hud = crate::lazer_hud::LazerHud::from_parts(crate::lazer_hud::Parts::read(&assets).unwrap());
    hud.begin_play(osu_lazer::hud::HudSkin::Argon);
    app.lazer_hud = Some(hud);
    app.lazer_field = Some(crate::lazer_field::LazerField::from_parts(crate::lazer_field::Parts::read(&assets).unwrap()));
    app.bind_replay_source();
    waited_analysis(&mut app);
    app.sync_replay_timeline(true);
    assert_eq!(app.lazer_hud.as_ref().unwrap().replay_timeline_applied_on(), Some(true));
    app.key(KeyCode::F6, true, false);
    assert!(app.watch.replay.is_none());
    assert_eq!(app.lazer_hud.as_ref().unwrap().replay_timeline_applied_on(), Some(false));
    assert_eq!(app.lazer_hud.as_ref().unwrap().replay_timeline_gen(), 0);
}

#[test]
fn live_pp_restarts_with_the_nudged_difficulty() {
    fn frame(app: &mut App, t: f64) -> (u32, Option<f64>) {
        let view = crate::lazer_hud::PlayView {
            pf: &app.pf,
            t,
            input: &app.input,
            keys: &app.key_overlay,
            window: [1280.0, 720.0],
            mods: &app.mods,
            rate: app.rate,
            auto: false,
            hold: Default::default(),
        };
        let hud = app.lazer_hud.as_mut().unwrap();
        hud.update(app.judge.as_mut(), &view);
        (hud.pp_worker_spawns(), hud.performance_points())
    }

    let bytes = b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:8\n\
        [TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n80,100,1000,1,0\n400,150,1250,1,0\n70,260,1500,1,0\n430,120,1750,1,0\n260,220,2000,1,0\n";
    let (mut app, _dev) = test_app_with_map(bytes);
    let mut hud = crate::lazer_hud::LazerHud::load(&crate::skin::asset_dir().unwrap()).unwrap();
    hud.begin_play(osu_lazer::hud::HudSkin::Argon);
    hud.set_pp_sync(true);
    hud.set_map_bytes(Arc::from(bytes.as_slice()));
    app.lazer_hud = Some(hud);
    assert_eq!(frame(&mut app, 900.0), (1, None));
    let mut replay = crate::autoplay::replay(&app.pf.map);
    replay.advance(1270.0, |f| app.judge.frame(f.time, &Replay::input_of(f)));
    assert!(frame(&mut app, 1270.0).1.is_some_and(|pp| pp > 0.0));

    assert!(app.seek_to(1270.0));
    assert_eq!(frame(&mut app, 1270.0), (1, None), "a seek keeps the calculator");
    app.nudge_difficulty(crate::practice::Knob::Ar, 1.0);
    app.nudge_difficulty(crate::practice::Knob::Cs, -1.0);
    assert_eq!(frame(&mut app, 1270.0), (2, None), "one restart for the rebuilt map");

    let mut replay = crate::autoplay::replay(&app.pf.map);
    replay.advance(1770.0, |f| {
        if f.time >= 1270.0 {
            app.judge.frame(f.time, &Replay::input_of(f));
        }
    });
    let (spawns, got) = frame(&mut app, 1770.0);
    assert_eq!(spawns, 2);
    let judged = osu_pp::Judged { max_combo: 2, n300: 2, accuracy: Some(1.0), ..Default::default() };
    let mods = crate::lazer_hud::pp_mods(&app.mods, &app.args.extras, app.rate);
    let want = osu_pp::LivePp::new(bytes, &mods).unwrap().at(3, judged).unwrap();
    let stale = osu_pp::LivePp::new(bytes, &osu_pp::Mods::NOMOD).unwrap().at(3, judged).unwrap();
    assert!((want - stale).abs() > 1e-3);
    assert_eq!(got, Some(want));
}

fn fill_audio_queue(app: &App) {
    let pos = app.clock.now_ms();
    for _ in 0..4096 {
        if app.audio.try_seek(pos).is_err() { return }
    }
    panic!("fake audio queue did not fill");
}

#[test]
fn a_busy_loop_rewinds_once_and_pause_cooldown_does_not_restart_at_point_a() {
    let (mut app, dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    let mut dev = dev.downcast::<osu_audio::FakeAudioDevice>().unwrap();
    app.entry.practice.holding = false;
    app.judge.set_enforce_fail(false);
    app.section = SectionLoop::from_points(9700.0, 10001.0);
    app.judge.set_section(app.section.range());
    app.seek_to(8200.0);
    app.pause.last_at = Some(10_000.0);
    app.audio.seek(10_500.0);
    fill_audio_queue(&app);
    for _ in 0..3 { app.frame(); }
    assert_eq!((app.section.attempts, app.stats.loop_jumps), (0, 0));
    assert!(app.notice.as_ref().unwrap().0.contains("Audio busy"));
    dev.step();
    app.frame();
    assert_eq!((app.section.attempts, app.stats.loop_jumps), (1, 1));
    assert_eq!(app.section.last.unwrap().judged, 1);
    assert!((app.map_time() - 8200.0).abs() < 0.1);
    assert!(app.pause_cooldown_active(), "just over half a second has elapsed since pausing");
    for _ in 0..60 { dev.step(); }
    assert!(!app.pause_cooldown_active(), "a full second of play has now elapsed across the jump");
}

#[test]
fn watch_result_keeps_the_finished_attempt_on_a_rejected_seek() {
    let (mut app, _dev) = record_missed_circle();
    let frames = app.judge.recorded_frames().unwrap().len();
    fill_audio_queue(&app);
    app.watch_result();
    assert!(app.screen == PlayPhase::Results && app.watch.replay.is_none());
    assert!(app.score.scorable_base);
    assert_eq!(app.judge.snapshot().unwrap().miss, 1);
    assert_eq!(app.judge.recorded_frames().unwrap().len(), frames);
    assert_eq!(app.watch.stats.generation(), 0);
}

#[test]
fn f6_keeps_the_replay_on_a_rejected_seek() {
    let (mut app, _dev) = watch_missed_circle();
    waited_analysis(&mut app);
    let generation = app.watch.stats.generation();
    app.entry.practice.holding = true;
    fill_audio_queue(&app);
    app.key(KeyCode::F6, true, false);
    assert!(app.watching_replay() && app.entry.practice.holding);
    assert_eq!(app.section.range(), None);
    assert_eq!(app.watch.stats.generation(), generation);
    assert!(app.watch.stats.analysis().is_some());
}

/// Rewatching the finished attempt gets its one analysis from the recorded frames and the
/// map in the player: the unpressed circle at 10000 is its only mistake, so F9 lands a
/// second before it. (The public-API half — the same events as the `.osr` path for the
/// same frames — is `tests/it/replay_player_analysis.rs`.)
#[test]
fn watch_result_replays_the_attempt_with_its_analysis_and_mistake_keys() {
    let (mut app, _dev) = watch_missed_circle();
    let a = waited_analysis(&mut app);
    assert_eq!(app.watch.stats.analyses(), 1, "one rewatched attempt, one analysis");
    assert_eq!(a.events().iter().map(|e| (e.time, e.kind)).collect::<Vec<_>>(), [(10000.0, crate::replay_analysis::EventKind::Miss)], "the missed circle is the analysis's only event");
    app.seek_to(0.0);
    app.key(KeyCode::F9, true, false);
    assert!((app.map_time() - 9000.0).abs() < 50.0, "next mistake lands a second before 10000, at {}", app.map_time());
}

/// Autoplay keeps its perfect analysis: F9/F8/F6 reach the mistake tools, find no mistake
/// in them, and seek nowhere (the play stays autoplay, no section starts).
#[test]
fn autoplay_keeps_its_analysis_and_the_mistake_keys_seek_nowhere() {
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    app.entry.practice.holding = false;
    app.args.auto = true;
    let map = Arc::clone(&app.pf.map);
    app.watch.replay = Some(crate::autoplay::replay(&map));
    app.watch.stats = crate::replay_stats::ReplayStatsHolder::for_player(app.watch.replay.as_ref().unwrap(), &app.pf.map, &app.args.extras);
    let a = waited_analysis(&mut app);
    assert!(a.events().is_empty(), "the perfect play marks nothing: {:?}", a.events());
    assert_eq!(app.watch.stats.analyses(), 1, "one autoplay, one analysis");
    app.seek_to(8000.0);
    let at = app.map_time();
    app.key(KeyCode::F9, true, false);
    app.key(KeyCode::F8, true, false);
    app.key(crate::replay_stats::PRACTICE_THIS_KEY, true, false);
    assert!((app.map_time() - at).abs() < 20.0, "no mistake, no seek: still at {at}, now {}", app.map_time());
    assert!(app.args.auto && app.watch.replay.is_some() && app.screen == PlayPhase::Play, "still the autoplay, unharmed");
}

/// A click the replay settings drawer takes must not also seek the timeline: over the bar's
/// right end, where the opened drawer covers it, the click opens/uses the drawer only; the
/// same click clear of the drawer seeks as before.
#[test]
fn a_click_the_replay_drawer_takes_does_not_seek_the_timeline() {
    use osu_lazer::replay_overlay::ReplayMessage;
    use osu_lazer::replay_timeline::{ReplayTimelineData, TimelineKind};
    const MAP: &[u8] = b"osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n100,100,1000,1,0\n100,200,2000,2,0,L|380:200,1,280\n480,100,4000,1,0\n480,100,4500,1,0\n480,100,5000,1,0\n480,100,6000,1,0\n480,100,7000,1,0\n";
    let (mut app, _dev) = test_app_with_map(MAP);
    app.watch.replay = Some(Replay::from_frames(&app.pf.map, &[]));
    app.screen = PlayPhase::Play;
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let (first, last) = (app.pf.first_hit_ms(), app.pf.end_ms());
    let mid = (first + last) / 2.0;
    let mut hud = crate::lazer_hud::LazerHud::from_parts(crate::lazer_hud::Parts::read(&assets).unwrap());
    hud.begin_play(osu_lazer::hud::HudSkin::Argon);
    hud.set_replay_timeline(1, Some(ReplayTimelineData {
        events: vec![(first, TimelineKind::Miss), (mid, TimelineKind::Ok), (last, TimelineKind::Miss)],
    }));
    update_test_hud(&mut app, &mut hud);
    update_test_hud(&mut app, &mut hud);
    app.lazer_hud = Some(hud);

    // The drawer, opened the way a player opens it: hover the cog at the right edge, wait
    // out the 500 ms slide (as in `lazer_replay`'s own click test).
    let msg = ReplayMessage { username: "tester".into(), title: "Fixture".into(), date: "now".into() };
    let mut menus = crate::lazer_replay::ReplayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], &msg, true);
    menus.frame(Some(60.0));
    menus.mouse_move(1270.0, 80.0);
    menus.frame(Some(60.0));
    std::thread::sleep(std::time::Duration::from_millis(600));
    menus.frame(Some(60.0));
    app.watch.menus = Some(menus);

    // Every point where the bar seeks, split by whether the drawer takes it.
    let seek_at = |app: &App, p: [f32; 2]| app.lazer_hud.as_ref().and_then(|h| h.timeline_seek_time(p));
    let (mut contested, mut clear) = (None::<([f32; 2], f64)>, None::<([f32; 2], f64)>);
    for y in (0..720).step_by(3) {
        for x in (0..1280).step_by(3) {
            let p = [x as f32, y as f32];
            let Some(to) = seek_at(&app, p) else { continue };
            if app.drawer_takes_click(p) {
                if contested.is_none_or(|(_, t)| to > t) {
                    contested = Some((p, to));
                }
            } else if clear.is_none_or(|(_, t)| (to - mid).abs() < (t - mid).abs()) {
                clear = Some((p, to));
            }
        }
    }
    let (contested_p, contested_to) = contested.expect("the opened drawer covers part of the timeline bar");
    let (clear_p, clear_to) = clear.expect("the bar seeks clear of the drawer too");
    assert!(contested_to > last - 1500.0, "the contested point is the bar's right end (seek {contested_to})");

    app.seek_to(0.0);
    let before = app.map_time();
    app.pointer = contested_p;
    app.handle_winit_mouse_input(MouseButton::Left, true, false);
    assert!((app.map_time() - before).abs() < 50.0, "the drawer's click does not seek (at {}, seek would be {contested_to})", app.map_time());

    app.pointer = clear_p;
    app.handle_winit_mouse_input(MouseButton::Left, true, false);
    assert!((app.map_time() - clear_to).abs() < 50.0, "a click clear of the drawer seeks there (at {}, want {clear_to})", app.map_time());
}

#[test]
fn frame_deadlines_correct_jitter_without_bursting_after_stalls() {
    let (mut app, _dev) = test_app();
    app.args.fps_cap_cli = true;
    let start = app.pace.next_frame;
    // Wake jitter, recovery, a missed slot, then unlimited.
    for (limit, wake, due) in [(Some(1000.0), 80, 1000), (Some(1000.0), 1720, 2000), (Some(1000.0), 4200, 5200), (None, 8000, 5200)] {
        app.args.fps_cap = limit;
        app.schedule_next_frame(start + Duration::from_micros(wake));
        assert_eq!(app.pace.next_frame, start + Duration::from_micros(due));
    }
}

#[test]
fn clicking_the_last_miss_in_stable_results_starts_an_unscored_live_loop() {
    let (mut app, _dev) = record_missed_circle();
    app.renderer = Some(pollster::block_on(Renderer::new_offscreen(1280, 720, Default::default())).unwrap());
    app.misses = crate::miss_picker::MissPicker::from_play(&app.pf.map, app.judge.as_ref());
    app.pointer = [708., 682.];
    app.menu_click();
    assert_eq!(app.section.range(), Some((10000., 10001.)));
    assert!(app.screen == PlayPhase::Play && !app.pause.flow.paused() && !app.score.scorable && app.watch.replay.is_none());
    assert!(app.judge.result(0).is_none());
}

#[test]
fn paused_adjustments_keep_the_position_and_leave_navigation_alone() {
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    app.entry.practice.holding = false;
    app.seek_to(8000.);
    assert!(app.pause_controls().is_none());
    app.open_pause();
    let time = app.clock.now_ms();
    let ar = app.pf.map.difficulty.ar;
    let cs = app.pf.map.difficulty.cs;
    for y in [323., 369., 415.] {
        app.pointer = [276., y];
        assert!(app.click_adjustment((1280, 720)));
        assert!(app.pause.flow.paused() && app.screen == PlayPhase::Pause);
    }
    assert_eq!(app.rate, 1.05);
    assert!((app.pf.map.difficulty.ar - ar - 0.1).abs() < 0.001);
    assert!((app.pf.map.difficulty.cs - cs - 0.1).abs() < 0.001);
    assert!(!app.score.scorable);
    assert_eq!(app.clock.now_ms(), time);
    app.pointer = [267., 484.5];
    assert!(app.click_adjustment((1920, 1080)));
    assert_eq!(app.rate, 1.);
    app.pointer = [640., 360.];
    assert!(!app.click_adjustment((1280, 720)));
    app.key(KeyCode::ArrowDown, true, false);
    assert!((app.pf.map.difficulty.ar - ar - 0.1).abs() < 0.001);
    app.pause.flow = PauseFlow::Resuming;
    assert!(app.pause_controls().is_none());
}

/// lazer: Player.updatePauseOnFocusLostState -> Pause while IsResuming cancels the resume, and the framework's
/// key release aborts HoldForMenuButton's resume-cancel hold (`HoldButton.OnReleased` -> `AbortConfirm`). A fresh
/// resume overlay must not be cancelled by a hold left running across the focus loss.
#[test]
fn focus_loss_during_resume_overlay_aborts_the_held_pause_key_for_the_next_resume() {
    let saved = crate::settings::current();
    crate::settings::update_live(|s| {
        s.presentation = crate::settings::Presentation::Lazer;
        s.require_hold = true;
        s.hold_delay = 0.0;
    });
    let (mut app, _dev) = test_app_with_map(ONE_CIRCLE_AT_10S);
    app.from_menu = true;
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    menus.show_pause(0, osu_lazer::overlay::PlayInfo { progress: None, accuracy: None });
    let target = [640.0_f32, 360.0];
    menus.show_resume(target, target, 1.0, [false; 4]);
    app.overlays.menus = Some(menus);
    app.pause.flow = PauseFlow::Paused;
    app.screen = PlayPhase::Pause;
    app.pause.flow = PauseFlow::Resuming;

    // With hold-to-pause on, Escape starts the resume-cancel hold without confirming it yet.
    app.key(KeyCode::Escape, true, false);
    assert!(app.pause.flow.waiting(), "the pause key only starts its hold during the resume overlay");

    // Focus loss cancels the resume and returns to the pause menu.
    app.window_event(WindowEvent::Focused(false));
    assert!(!app.pause.flow.waiting() && app.pause.flow.paused() && app.screen == PlayPhase::Pause, "focus loss cancels the resume to the pause menu");
    app.window_event(WindowEvent::Focused(true));

    // Continue again after returning: the old held pause key must not complete and cancel this resume overlay.
    app.pause.flow = PauseFlow::Resuming;
    app.overlays.menus.as_mut().unwrap().show_resume(target, target, 1.0, [false; 4]);
    app.tick_lazer_overlays();
    let waiting = app.pause.flow.waiting() && app.pause.flow.paused();
    crate::settings::update_live(|s| *s = saved);
    assert!(waiting, "a pause hold from before the focus loss must not cancel the new resume overlay");
}

#[path = "resume_rates.rs"]
mod resume_rates;

#[path = "resume_focus.rs"]
mod resume_focus;
