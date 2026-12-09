use super::*;
use crate::timed::{Button, InputKind, TimedInput};

fn test_app_with_map(osu_text: &[u8]) -> (App, Box<dyn std::any::Any>) {
    let map = Arc::new(osu_core::load_playable(osu_text, &Mods::none()).unwrap());
    let pf = Playfield::new(Arc::clone(&map));
    let (audio, dev) = osu_audio::AudioEngine::new_fake(osu_audio::AudioConfig::default(), osu_audio::FakeDeviceConfig::default());
    let audio = Rc::new(audio);
    let clock = audio.clock();
    let judge: Box<dyn Judging> = Box::new(PlayMode::new(Arc::clone(&map)));
    let args = crate::args::parse(std::iter::empty()).unwrap();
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
        osu_bytes: Arc::from(osu_text),
        mod_list: crate::legacy::overlay::ModList::default(),
        mods: Mods::none(),
        settings: crate::sounds::AudioSettings::default(),
        plan: None,
        section: SectionLoop::new(),
        notice: None,
        pitch_kept: true,
        pitch_manual: false,
        gate: MusicGate::new(true, 0.0),
        music_load_started: now,
        pending_music: None,
        pick_at: None,
        first_frame_noted: false,
        first_music_noted: false,
        raw_dropped_base: 0,
        show_ur: false,
        fail_at: None,
        mouse_buttons: true,
        retry_hold: crate::play_keys::RetryHold::default(),
        pause_hold: crate::play_keys::RetryHold::default(),
        hold_mouse: None,
        hold_confirm: None,
        sounds: None,
        hitsound_seen: 1.0,
        beats: None,
        sound_buf: Vec::new(),
        blocked_buf: Vec::new(),
        replay: None,
        before_fast_forward: None,
        replay_passes: Vec::new(),
        debug: false,
        trail: Trail::new(),
        offsets: Offsets::default(),
        platform_offset_ms: 0.0,
        offset_changed: None,
        md5: String::new(),
        key_overlay: crate::legacy::overlay::KeyOverlay::new(),
        show_board: false,
        board_scores: Arc::from(Vec::new()),
        board_ver: 0,
        offset_store: OffsetStore::default(),
        alt: false,
        ctrl: false,
        replay_menus: None,
        replay_message: None,
        music_ms: 60_000.0,
        prewarm: None,
        skin_failed: false,
        result_shown: false,
        results_handoff: None,
        outgoing_loader: None,
        practice_entry: crate::frame::PracticeEntry::new(first, lead_in),
        diff_name: String::new(),
        set_id: None,
        scorable: true,
        scorable_base: true,
        start_rate: 1.0,
        score_saved: false,
        new_best: false,
        title: String::new(),
        assets: Assets::default(),
        legacy: None,
        map_skin: None,
        map_fail_sound: Vec::new(),
        built_skins: true,
        built_colours: true,
        built_hitsounds: true,
        lazer_hud: None,
        lazer_field: None,
        fountain_audio: Default::default(),
        window: None,
        renderer: None,
        scene: Scene::new(),
        input: InputFrame::default(),
        rate: 1.0,
        paused: false,
        last_pause_at: None,
        focus_pause_pending: false,
        lead_in,
        start: now,
        last_frame: now,
        next_frame: now,
        stats: Stats { last_clock: f64::NEG_INFINITY, ..Stats::default() },
        done: false,
        failed: None,
        from_menu: false,
        end: PlayEnd::Closed,
        screen: PlayPhase::Play,
        ui: None,
        sel: 0,
        lazer_play: None,
        play_menu_events: Vec::new(),
        fail_started: None,
        resume_wait: false,
        resume_cursor: None,
        resume_left_down_balance: 0,
        resume_left_down_at: None,
        pointer: [0.0, 0.0],
        result: None,
        result_life: Vec::new(),
        result_gk: (0, 0),
        result_played: String::new(),
        creator: String::new(),
        background_bytes: None,
        background_rx: None,
        background_slot: None,
        background: None,
        key_next: 0,
        over: false,
        qpc: QpcBase::new(),
        raw: None,
        feeder: Feeder::new(),
        events: Vec::with_capacity(DRAIN_BATCH),
    };
    (app, Box::new(dev))
}

fn test_app() -> (App, Box<dyn std::any::Any>) {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/maps/catmull.osu");
    test_app_with_map(&std::fs::read(p).unwrap())
}

#[test]
fn blocker_2_quick_continue_click_with_raw_input_does_not_leave_phantom_mouse_hold() {
    let (mut app, _dev) = test_app();
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    menus.show_pause(0, osu_lazer::overlay::PlayInfo { progress: None, accuracy: None });
    app.lazer_play = Some(menus);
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
    let held = [app.input.z, app.input.x, app.mouse_buttons && app.input.mouse_left, app.mouse_buttons && app.input.mouse_right];
    app.resume_wait = true;
    app.lazer_play.as_mut().unwrap().show_resume(target, target, 1.0, held);
    app.feed_events(&[TimedInput { time_ms: 110.0, kind: InputKind::Button { button: Button::MouseLeft, down: true }, stamp_qpc: 0 }]);
    assert!(!app.resume_wait, "first click on resume target must not be dropped");
}

#[test]
fn blocker_3_cancelling_resume_keeps_gameplay_cursor_at_pause_pos() {
    let (mut app, _dev) = test_app();
    let pos_a = [100.0_f32, 120.0];
    let pos_b = [350.0_f32, 280.0];
    app.input.cursor = pos_a;
    app.input.mouse_seen = true;
    app.open_pause();
    app.resume_wait = true;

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
    app.lazer_play = Some(menus);
    app.paused = true;
    app.screen = PlayPhase::Pause;
    app.resume_wait = true;

    // Hold Z off-target while target is up, then alt-tab (Focused(false)), release Z elsewhere, return, move onto target, tap Z.
    app.feed_events(&[TimedInput { time_ms: 10.0, kind: InputKind::Button { button: Button::Z, down: true }, stamp_qpc: 0 }]);
    assert!(app.resume_wait, "off-target Z hold must leave resume overlay open");
    app.window_event(WindowEvent::Focused(false));
    // lazer: Player.Pause while IsResuming cancels the resume and shows the PauseOverlay again
    assert!(!app.resume_wait, "focus loss during resume must cancel it");
    assert!(app.paused && app.screen == PlayPhase::Pause, "focus loss during resume must bring the pause menu back");
    assert!(!app.input.z, "Z held before alt-tab must count as released");
}

#[test]
fn opening_settings_over_the_resume_target_brings_the_pause_menu_back() {
    let (mut app, _dev) = test_app();
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    menus.show_resume([640.0, 360.0], [640.0, 360.0], 1.0, [false; 4]);
    app.lazer_play = Some(menus);
    app.paused = true;
    app.screen = PlayPhase::Pause;
    app.resume_wait = true;
    app.pause_for_options();
    assert!(!app.resume_wait, "a click on the settings panel must not reach the resume target");
    assert!(app.paused && app.screen == PlayPhase::Pause);
    // a press on the target position now does not resume
    app.feed_events(&[TimedInput { time_ms: 10.0, kind: InputKind::Button { button: Button::Z, down: true }, stamp_qpc: 0 }]);
    assert!(app.paused, "the play stays paused under the settings panel");
}

#[test]
fn blocker_5_confirming_click_over_skip_does_not_skip_intro() {
    // Minimal map with a skippable 10s intro.
    let osu_text = b"osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Metadata]\nTitle:Test\nArtist:Test\nCreator:Test\nVersion:Normal\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[HitObjects]\n256,192,10000,1,0,0:0:0:0:\n";
    for raw_active in [true, false] {
        let (mut app, _dev) = test_app_with_map(osu_text);
        let assets = crate::skin::asset_dir().expect("lazer assets");
        let mut hud = crate::lazer_hud::LazerHud::from_parts(crate::lazer_hud::Parts::read(&assets).unwrap());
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
        // Find a point on the SkipOverlay button.
        let skip_pos = [640.0_f32, 504.0];
        assert!(hud.skip_button_hit(skip_pos), "expected {skip_pos:?} to hit SkipOverlay");
        app.lazer_hud = Some(hud);

        let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
        menus.show_resume(skip_pos, skip_pos, 1.0, [false; 4]);
        app.lazer_play = Some(menus);
        app.pointer = skip_pos;
        app.paused = true;
        app.screen = PlayPhase::Pause;
        app.resume_wait = true;

        if raw_active {
            app.feed_events(&[TimedInput { time_ms: 0.0, kind: InputKind::Button { button: Button::MouseLeft, down: true }, stamp_qpc: 0 }]);
            app.handle_winit_mouse_input(MouseButton::Left, true, true);
        } else {
            app.handle_winit_mouse_input(MouseButton::Left, true, false);
        }
        assert!(!app.resume_wait, "click on target must confirm resume (raw={raw_active})");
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
    app.practice_entry.holding = false;
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);

    let pos_a = [100.0_f32, 120.0];
    let pos_b = [350.0_f32, 280.0];
    let target_screen = [640.0_f32, 360.0];
    let off_screen = [100.0_f32, 100.0];

    app.feed_events(&[TimedInput { time_ms: 900.0, kind: InputKind::Move { cursor: pos_a }, stamp_qpc: 0 }]);
    app.open_pause();
    menus.show_resume(target_screen, off_screen, 1.0, [false; 4]);
    app.lazer_play = Some(menus);
    app.resume_wait = true;

    // Move to B on the target while resume overlay is open, then confirm with X.
    app.feed_events(&[TimedInput { time_ms: 910.0, kind: InputKind::Move { cursor: pos_b }, stamp_qpc: 0 }]);
    assert_eq!(app.input.cursor, pos_a, "gameplay cursor must remain at A while overlay is open");
    app.lazer_play.as_mut().unwrap().resume_move(target_screen);
    app.feed_events(&[TimedInput { time_ms: 920.0, kind: InputKind::Button { button: Button::X, down: true }, stamp_qpc: 0 }]);
    assert!(!app.resume_wait, "X on target must confirm resume");
    assert_eq!(app.input.cursor, pos_b, "confirming resume must sync gameplay cursor to B");

    // Hit the circle at B with Z at t=1000 without any extra move.
    app.feed_events(&[TimedInput { time_ms: 1000.0, kind: InputKind::Button { button: Button::Z, down: true }, stamp_qpc: 0 }]);
    let snap = app.judge.snapshot().expect("judge snapshot");
    assert_eq!(snap.max_combo, 1, "circle at B must be hit without moving after resume");
}

#[test]
fn review_blocker_2_alt_tab_while_holding_retry_cancels_click() {
    let (mut app, _dev) = test_app();
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let mut probe = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    probe.show_pause(0, osu_lazer::overlay::PlayInfo { progress: None, accuracy: None });
    std::thread::sleep(std::time::Duration::from_millis(5));
    let _ = probe.frame(&app.audio);

    // Find the Retry button's screen Y coordinate.
    let mut retry_pos = None;
    for y in (200..=560).step_by(10) {
        let mut m = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
        m.show_pause(0, osu_lazer::overlay::PlayInfo { progress: None, accuracy: None });
        std::thread::sleep(std::time::Duration::from_millis(5));
        let _ = m.frame(&app.audio);
        let p = [640.0_f32, y as f32];
        m.mouse_move(p[0], p[1]);
        m.mouse_button(osu_ui::MouseButton::Left, true);
        let _ = m.frame(&app.audio);
        m.mouse_button(osu_ui::MouseButton::Left, false);
        let events = m.frame(&app.audio);
        if events.contains(&crate::lazer_play::PlayMenuEvent::Retry) {
            retry_pos = Some(p);
            break;
        }
    }
    let retry_pos = retry_pos.expect("expected to locate Retry button on PauseOverlay");

    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    menus.show_pause(0, osu_lazer::overlay::PlayInfo { progress: None, accuracy: None });
    std::thread::sleep(std::time::Duration::from_millis(5));
    let _ = menus.frame(&app.audio);
    app.lazer_play = Some(menus);
    app.paused = true;
    app.screen = PlayPhase::Pause;

    // Hold left mouse on Retry without releasing, then alt-tab (Focused(false)).
    app.lazer_play.as_mut().unwrap().mouse_move(retry_pos[0], retry_pos[1]);
    app.lazer_play.as_mut().unwrap().mouse_button(osu_ui::MouseButton::Left, true);
    let _ = app.lazer_play.as_mut().unwrap().frame(&app.audio);

    app.window_event(WindowEvent::Focused(false));
    let events = app.lazer_play.as_mut().unwrap().frame(&app.audio);
    assert!(
        !events.contains(&crate::lazer_play::PlayMenuEvent::Retry) && !events.contains(&crate::lazer_play::PlayMenuEvent::Quit),
        "focus loss while holding Retry must cancel the click, got {events:?}"
    );
}

#[test]
fn review_blocker_3_out_of_step_raw_and_winit_clicks_do_not_press_skip() {
    let osu_text = b"osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Metadata]\nTitle:Test\nArtist:Test\nCreator:Test\nVersion:Normal\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[HitObjects]\n256,192,10000,1,0,0:0:0:0:\n";
    let (mut app, _dev) = test_app_with_map(osu_text);
    app.practice_entry.holding = false;
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let mut hud = crate::lazer_hud::LazerHud::from_parts(crate::lazer_hud::Parts::read(&assets).unwrap());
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
    let skip_pos = [640.0_f32, 504.0];
    let off_pos = [40.0_f32, 40.0];
    assert!(hud.skip_button_hit(skip_pos), "expected {skip_pos:?} to hit SkipOverlay");
    app.lazer_hud = Some(hud);

    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    menus.show_resume(skip_pos, off_pos, 1.0, [false; 4]);
    app.lazer_play = Some(menus);
    app.pointer = off_pos;
    app.paused = true;
    app.screen = PlayPhase::Pause;
    app.resume_wait = true;

    // 1. Click off target: winit sees the down first.
    app.handle_winit_mouse_input(MouseButton::Left, true, true);
    // 2. Raw input drains the off-target down, off-target up, and a second on-target click before winit handles the release.
    app.feed_events(&[
        TimedInput { time_ms: 0.0, kind: InputKind::Button { button: Button::MouseLeft, down: true }, stamp_qpc: 0 },
        TimedInput { time_ms: 1.0, kind: InputKind::Button { button: Button::MouseLeft, down: false }, stamp_qpc: 0 },
    ]);
    assert!(app.resume_wait, "off-target click must leave resume overlay open");

    app.pointer = skip_pos;
    app.lazer_play.as_mut().unwrap().resume_move(skip_pos);
    app.feed_events(&[TimedInput { time_ms: 2.0, kind: InputKind::Button { button: Button::MouseLeft, down: true }, stamp_qpc: 0 }]);
    assert!(!app.resume_wait, "second on-target click must confirm resume");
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
    app.practice_entry.holding = false;
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    let target = [640.0_f32, 360.0];
    menus.show_resume(target, target, 1.0, [false; 4]);
    app.lazer_play = Some(menus);
    app.paused = true;
    app.screen = PlayPhase::Pause;
    app.resume_wait = true;

    // Confirm with Z and keep holding Z while moving the mouse during active gameplay.
    app.feed_events(&[
        TimedInput { time_ms: 1100.0, kind: InputKind::Button { button: Button::Z, down: true }, stamp_qpc: 0 },
        TimedInput { time_ms: 1110.0, kind: InputKind::Move { cursor: [300.0, 200.0] }, stamp_qpc: 0 },
    ]);
    assert!(!app.resume_wait, "Z on target must confirm resume");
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
    app.practice_entry.holding = false;
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    app.lazer_play = Some(menus);

    // 1. Hold Z during gameplay (Raw Input off -> same TimedInput path).
    app.feed_events(&[TimedInput { time_ms: 100.0, kind: InputKind::Button { button: Button::Z, down: true }, stamp_qpc: 0 }]);
    assert_eq!(app.key_overlay.count[0], 1);
    assert!(app.key_overlay.down[0]);

    // 2. Pause, then release Z while paused.
    app.open_pause();
    app.feed_events(&[TimedInput { time_ms: 100.0, kind: InputKind::Button { button: Button::Z, down: false }, stamp_qpc: 0 }]);

    // 3. Resume target appears; confirm with X while pointer is still.
    let target = [640.0_f32, 360.0];
    let held = [app.input.z, app.input.x, app.mouse_buttons && app.input.mouse_left, app.mouse_buttons && app.input.mouse_right];
    app.resume_wait = true;
    app.lazer_play.as_mut().unwrap().show_resume(target, target, 1.0, held);
    app.feed_events(&[TimedInput { time_ms: 100.0, kind: InputKind::Button { button: Button::X, down: true }, stamp_qpc: 0 }]);
    assert!(!app.resume_wait, "X on target must confirm resume");
    assert!(!app.paused);

    // HUD must reflect that Z was released while paused.
    assert!(!app.key_overlay.down[0], "HUD key counter must release Z on resume");

    // 4. Press Z again with pointer still: HUD must count it just like the judge does.
    app.feed_events(&[TimedInput { time_ms: 120.0, kind: InputKind::Button { button: Button::Z, down: true }, stamp_qpc: 0 }]);
    assert_eq!(app.key_overlay.count[0], 2, "HUD key counter must count Z press after resume");
}

#[test]
fn finding_2_alt_tab_drops_queued_mouse_down_over_retry() {
    let (mut app, _dev) = test_app();
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let retry_pos = find_retry_pos(&app.audio, &assets);

    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    menus.show_pause(0, osu_lazer::overlay::PlayInfo { progress: None, accuracy: None });
    std::thread::sleep(std::time::Duration::from_millis(5));
    let _ = menus.frame(&app.audio);
    app.lazer_play = Some(menus);
    app.paused = true;
    app.screen = PlayPhase::Pause;

    // Press Retry and alt-tab BEFORE the next redraw drains the menu's input queue.
    let m = app.lazer_play.as_mut().unwrap();
    m.mouse_move(retry_pos[0], retry_pos[1]);
    m.mouse_button(osu_ui::MouseButton::Left, true);

    app.window_event(WindowEvent::Focused(false));
    let events_after_focus_loss = app.lazer_play.as_mut().unwrap().frame(&app.audio);
    assert!(events_after_focus_loss.is_empty(), "queued press must not fire after focus loss: {events_after_focus_loss:?}");

    // Return holding the button and release over Retry.
    let m = app.lazer_play.as_mut().unwrap();
    m.mouse_button(osu_ui::MouseButton::Left, false);
    let events_after_release = m.frame(&app.audio);
    assert!(
        !events_after_release.contains(&crate::lazer_play::PlayMenuEvent::Retry),
        "releasing over Retry after alt-tab before redraw must not click Retry: {events_after_release:?}"
    );
}

#[test]
fn finding_3_confirming_click_then_immediate_escape_swallows_delayed_winit_down() {
    let (mut app, _dev) = test_app();
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let retry_pos = find_retry_pos(&app.audio, &assets);

    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    menus.show_resume(retry_pos, retry_pos, 1.0, [false; 4]);
    std::thread::sleep(std::time::Duration::from_millis(5));
    let _ = menus.frame(&app.audio);
    app.lazer_play = Some(menus);
    app.pointer = retry_pos;
    app.paused = true;
    app.screen = PlayPhase::Pause;
    app.resume_wait = true;

    // 1. Raw down confirms resume over Retry's position.
    app.feed_events(&[TimedInput { time_ms: 100.0, kind: InputKind::Button { button: Button::MouseLeft, down: true }, stamp_qpc: 0 }]);
    assert!(!app.resume_wait);
    assert_eq!(app.screen, PlayPhase::Play);

    // 2. Escape immediately reopens pause before winit delivers the down/up for that click.
    app.open_pause();
    assert_eq!(app.screen, PlayPhase::Pause);
    let m = app.lazer_play.as_mut().unwrap();
    m.show_pause(0, osu_lazer::overlay::PlayInfo { progress: None, accuracy: None });
    m.mouse_move(retry_pos[0], retry_pos[1]);
    std::thread::sleep(std::time::Duration::from_millis(5));
    let _ = m.frame(&app.audio);

    // 3. Delayed winit down/up arrive while the new pause menu is up.
    app.handle_winit_mouse_input(MouseButton::Left, true, true);
    let _ = app.lazer_play.as_mut().unwrap().frame(&app.audio);
    app.handle_winit_mouse_input(MouseButton::Left, false, true);
    let events = app.lazer_play.as_mut().unwrap().frame(&app.audio);
    assert!(
        !events.contains(&crate::lazer_play::PlayMenuEvent::Retry),
        "delayed winit down/up from confirming click must not click Retry on reopened pause menu: {events:?}"
    );
}

#[test]
fn finding_4_title_bar_click_does_not_swallow_next_skip_click() {
    let osu_text = b"osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Metadata]\nTitle:Test\nArtist:Test\nCreator:Test\nVersion:Normal\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[HitObjects]\n256,192,10000,1,0,0:0:0:0:\n";
    let (mut app, _dev) = test_app_with_map(osu_text);
    let assets = crate::skin::asset_dir().expect("lazer assets");
    let mut hud = crate::lazer_hud::LazerHud::from_parts(crate::lazer_hud::Parts::read(&assets).unwrap());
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
    let skip_pos = [640.0_f32, 504.0];
    assert!(hud.skip_button_hit(skip_pos), "expected {skip_pos:?} to hit SkipOverlay");
    app.lazer_hud = Some(hud);

    let mut menus = crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None);
    let target = [640.0_f32, 360.0];
    menus.show_resume(target, [640.0, -15.0], 1.0, [false; 4]);
    app.lazer_play = Some(menus);
    app.pointer = [640.0, -15.0];
    app.paused = true;
    app.screen = PlayPhase::Pause;
    app.resume_wait = true;

    // 1. Title-bar click while resume target is up: raw sees down/up, winit sends nothing.
    app.feed_events(&[
        TimedInput { time_ms: 0.0, kind: InputKind::Button { button: Button::MouseLeft, down: true }, stamp_qpc: 0 },
        TimedInput { time_ms: 1.0, kind: InputKind::Button { button: Button::MouseLeft, down: false }, stamp_qpc: 0 },
    ]);
    assert!(app.resume_wait, "title-bar click must not confirm resume");

    // 2. Move onto target and confirm with X.
    app.pointer = target;
    app.lazer_play.as_mut().unwrap().resume_move(target);
    app.feed_events(&[TimedInput { time_ms: 2.0, kind: InputKind::Button { button: Button::X, down: true }, stamp_qpc: 0 }]);
    assert!(!app.resume_wait);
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
    app.feeder.pause(&app.input);
    app.paused = true;
    app.release_hit_buttons();
    assert!(!app.input.z && !app.input.x, "both buttons are released");
    app.paused = false;
    let synced = app.feeder.resume_from_pause(app.judge.as_mut(), &app.input);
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
    app.lazer_play = Some(menus);
    app.screen = PlayPhase::Fail;
    app.fail_started = Some(Instant::now());
    assert!(app.lazer_overlay_up(), "the fail sweep counts as the overlay being up");
    assert!(app.fail_sweep_live());

    let retry = crate::keys::active().quick_retry;
    // a repeat first: it must not start the hold (HotkeyRetryOverlay ignores repeats)
    app.key(retry, true, true);
    assert!(!matches!(app.retry_hold, crate::play_keys::RetryHold::Holding { .. }), "a repeat must not start the hold");
    app.key(retry, true, false);
    assert!(matches!(app.retry_hold, crate::play_keys::RetryHold::Holding { .. }), "press during the fail sweep must start the retry hold");
    app.key(retry, false, false);
    assert!(matches!(app.retry_hold, crate::play_keys::RetryHold::Released { .. }), "release during the fail sweep must abort the hold, got {:?}", app.retry_hold);

    // Escape still completes the animation at once (the existing ShowFailNow path)
    app.key(KeyCode::Escape, true, false);
    assert!(app.fail_started.is_some_and(|s| s.elapsed() >= Duration::from_millis(2500)), "Escape during the sweep shows the fail overlay at once");
}

/// Item 3 (holds): focus loss counts every held key as released, including the retry and pause
/// holds, Ctrl, and a replay's Shift fast-forward (its doubled rate is given back).
#[test]
fn focus_loss_releases_holds_ctrl_and_the_replay_fast_forward() {
    let (mut app, _dev) = test_app();
    app.retry_hold.press(0.0, crate::settings::hold_delay());
    app.pause_hold.press(0.0, crate::settings::hold_delay());
    app.ctrl = true;
    app.alt = true;
    app.before_fast_forward = Some(1.25);
    app.rate = 2.5;
    app.window_event(WindowEvent::Focused(false));
    assert!(!matches!(app.retry_hold, crate::play_keys::RetryHold::Holding { .. }), "retry hold must not stay held: {:?}", app.retry_hold);
    assert!(!matches!(app.pause_hold, crate::play_keys::RetryHold::Holding { .. }), "pause hold must not stay held: {:?}", app.pause_hold);
    assert!(!app.ctrl && !app.alt, "Ctrl and Alt must count as released");
    assert_eq!(app.before_fast_forward, None, "the fast-forward must be given back");
    assert_eq!(app.rate, 1.25, "the rate before the fast-forward is restored");
}

/// Item 3 (break): no pause on focus loss during a break.
// lazer: Player.updatePauseOnFocusLostState (`breakTracker.IsBreakTime.Value` returns early)
#[test]
fn focus_loss_during_a_break_does_not_pause() {
    // One object at 10 s: at map time 0 the play is before its gameplay start, i.e. in a break.
    let osu_text = b"osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Metadata]\nTitle:Test\nArtist:Test\nCreator:Test\nVersion:Normal\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[HitObjects]\n256,192,10000,1,0,0:0:0:0:\n";
    let (mut app, _dev) = test_app_with_map(osu_text);
    assert!(app.pf.is_break_time(app.map_time()), "the test moment must be a break (map_time={})", app.map_time());
    app.window_event(WindowEvent::Focused(false));
    assert!(!app.paused, "focus loss during a break must not pause");
    assert_eq!(app.screen, PlayPhase::Play);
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
            app.lazer_play = Some(crate::lazer_play::PlayMenus::new(osu_render::FontStore::new(100.0), &assets, [1280.0, 720.0], None, None));
        }
        app.open_pause();
        assert!(app.paused, "menus={with_menus}");
        app.close_menu();
        assert!(!app.paused && app.screen == PlayPhase::Play, "resumed at once (menus={with_menus})");
        app.key(KeyCode::Escape, true, false);
        assert!(!app.paused, "a pause <1 s of gameplay after the last pause must be ignored (menus={with_menus})");
        assert_eq!(app.screen, PlayPhase::Play, "menus={with_menus}");
        app.seek_to(10_000.0);
        app.key(KeyCode::Escape, true, false);
        assert!(app.paused, "a pause after the cooldown must work (menus={with_menus})");
    }
}

/// Item 4 (repeats): a held Escape repeating into the stable pause menu must not flicker it
/// closed and open again; a real press still continues.
#[test]
fn held_escape_repeats_do_not_close_the_stable_pause_menu() {
    let (mut app, _dev) = test_app();
    app.open_pause();
    assert!(app.paused && app.screen == PlayPhase::Pause);
    app.key(KeyCode::Escape, true, true);
    assert!(app.paused && app.screen == PlayPhase::Pause, "a repeat of the held Escape must be ignored");
    app.key(KeyCode::Escape, true, false);
    assert!(!app.paused && app.screen == PlayPhase::Play, "a fresh press still continues");
}

/// Item 3 (deferred): a focus-loss pause refused during a break is rescheduled, not dropped, and
/// happens when the break ends while the window is still unfocused; regaining focus cancels it.
// lazer: Player.updatePauseOnFocusLostState (`Scheduler.AddOnce` until the pause can be achieved;
// onBreakTimeChanged re-runs it when the break ends)
#[test]
fn a_focus_loss_pause_during_a_break_is_deferred_until_the_break_ends() {
    let osu_text = b"osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\n\n[Metadata]\nTitle:Test\nArtist:Test\nCreator:Test\nVersion:Normal\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[HitObjects]\n256,192,10000,1,0,0:0:0:0:\n";
    let (mut app, _dev) = test_app_with_map(osu_text);
    app.window_event(WindowEvent::Focused(false));
    assert!(!app.paused && app.focus_pause_pending, "the pause waits out the break");
    app.tick_focus_pause();
    assert!(!app.paused, "still in the break: no pause yet");
    app.seek_to(9_000.0);
    assert!(!app.in_break(), "9000 ms is gameplay for this map");
    app.tick_focus_pause();
    assert!(app.paused, "the deferred focus-loss pause happens once the break is over");
    assert!(!app.focus_pause_pending);

    let (mut app, _dev) = test_app_with_map(osu_text);
    app.window_event(WindowEvent::Focused(false));
    assert!(app.focus_pause_pending);
    app.window_event(WindowEvent::Focused(true));
    assert!(!app.focus_pause_pending, "regaining focus cancels the deferred pause");
    app.seek_to(9_000.0);
    app.tick_focus_pause();
    assert!(!app.paused);
}

/// Item 5: Continue without the resume cursor (no orange cursor was shown) syncs the gameplay
/// cursor to the real pointer, as the resume-cursor path does.
#[test]
fn continue_without_a_resume_cursor_syncs_the_gameplay_cursor_to_the_pointer() {
    let (mut app, _dev) = test_app();
    let renderer = pollster::block_on(osu_render::Renderer::new_offscreen(1280, 720, Default::default())).unwrap();
    app.renderer = Some(RenderHost::new(renderer, false));
    app.input.cursor = [100.0, 120.0];
    app.input.mouse_seen = true;
    app.open_pause();
    // the pointer moves over the pause menu; the gameplay cursor must not follow until Continue
    let pointer_b = [900.0_f32, 500.0];
    app.pointer = pointer_b;
    assert_eq!(app.input.cursor, [100.0, 120.0]);
    let expected = app.renderer.as_ref().unwrap().screen_to_playfield(pointer_b);
    app.key(KeyCode::Escape, true, false);
    assert!(!app.paused && app.screen == PlayPhase::Play);
    assert_eq!(app.input.cursor, expected, "Continue must sync the gameplay cursor to the real pointer");
}
