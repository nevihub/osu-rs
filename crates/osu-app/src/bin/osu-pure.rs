#![windows_subsystem = "windows"]

#[path = "../launch.rs"]
mod shared;

fn main() -> std::process::ExitCode {
    osu_app::edition::start_pure();
    shared::start()
}

#[cfg(test)]
mod tests {
    use osu_app::{args, edition, paths, settings::{self, Controls, DisplayMode, FrameLimit, Presentation, Settings}};

    fn select_pure() {
        static START: std::sync::Once = std::sync::Once::new();
        START.call_once(edition::start_pure);
    }

    #[test]
    fn high_polling_aim_and_hit_sounds_survive_a_stalled_frame() {
        use osu_app::input::{InputFrame, Judging};
        use osu_app::play::PlayMode;
        use osu_app::sounds::{SoundEvent, plan::{self, PlanSettings, SkinLayers}};
        use osu_app::timed::{Button, Feeder, InputKind, TimedInput};
        use std::sync::Arc;

        select_pure();
        let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../reference/maps/catmull.osu")).unwrap();
        let map = Arc::new(osu_core::load_playable(&bytes, &osu_core::Mods::none()).unwrap());
        let mut events = Vec::new();
        let mut presses = Vec::new();
        for (i, button, offset) in [(2, Button::Z, -23.5), (3, Button::X, 17.25)] {
            let obj = &map.objects[i];
            let t = obj.start_time + offset;
            presses.push(t);
            for n in (0..8).rev() {
                let cursor = [obj.position.x - n as f32, obj.position.y];
                events.push(TimedInput { time_ms: t - n as f64 * 0.125, kind: InputKind::Move { cursor }, stamp_qpc: 0 });
            }
            for down in [true, false] {
                events.push(TimedInput { time_ms: if down { t } else { t + 25.0 }, kind: InputKind::Button { button, down }, stamp_qpc: 0 });
            }
        }
        let skins = std::env::var_os("OSU_RS_TEST_SKINS");
        let folders = skins.iter().flat_map(std::env::split_paths).map(Some);
        for folder in std::iter::once(None).chain(folders) {
            let user = folder.as_ref().map(|p| osu_skin::Skin::from_folder(p, Default::default()).unwrap());
            let layers = SkinLayers { user, ..Default::default() };
            let settings = PlanSettings { hitsound: 1.0, effect: 1.0, positional: 0.2, always_play_first_combo_break: true };
            let plan = Arc::new(plan::build(&map, &layers, settings).unwrap());
            let mut onset = None;
            for step in [1.0, 1000.0 / 240.0, 1000.0 / 60.0, 400.0] {
                let mut play = PlayMode::new(map.clone()).with_sounds(plan.clone());
                let (mut feeder, mut input) = (Feeder::new(), InputFrame::default());
                let (mut seen, mut sounds) = (Vec::new(), Vec::new());
                let mut pending = events.as_slice();
                let mut frame = 7098.0;
                feeder.frame(&mut play, &input, frame);
                while !pending.is_empty() {
                    frame += step;
                    let count = pending.partition_point(|e| e.time_ms <= frame);
                    feeder.run(&mut play, &mut input, &pending[..count], true, |judge, state, ev, t| {
                        seen.push((t, ev.kind));
                        if let InputKind::Move { cursor } = ev.kind {
                            assert_eq!(state.cursor, cursor);
                        }
                        judge.take_sounds(&mut sounds);
                    });
                    pending = &pending[count..];
                    feeder.frame(&mut play, &input, frame);
                    play.take_sounds(&mut sounds);
                }
                assert_eq!(seen, events.iter().map(|e| (e.time_ms, e.kind)).collect::<Vec<_>>());
                for (i, &t) in presses.iter().enumerate() {
                    let result = play.result(i + 2).unwrap();
                    assert!(matches!(result.kind, osu_app::skin::Judgement::Great));
                    assert_eq!(result.time_ms, t);
                    assert!(sounds.iter().any(|s| s.time == t && matches!(s.event, SoundEvent::Shot { cue }
                        if folder.is_none() || plan.cues[cue as usize].file.is_some())), "{folder:?} at {t}");
                    if folder.is_some() {
                        // Isolate each tap so a preceding sample's tail cannot mask a missing shot.
                        let (audio, mut device) = osu_audio::AudioEngine::new_fake(Default::default(), Default::default());
                        let (mut player, report) = osu_app::sounds::SoundPlayer::load(&audio, plan.clone()).unwrap();
                        assert!(report.undecodable.is_empty() && report.left_out == 0, "{report:?}");
                        let shots: Vec<_> = sounds.iter().copied().filter(|s| s.time == t && matches!(s.event, SoundEvent::Shot { .. })).collect();
                        player.apply(&audio, &shots);
                        assert_eq!(player.stats.dropped, 0);
                        let start = device.pull_frames(4800).as_chunks::<2>().0.iter()
                            .position(|pair| pair.iter().any(|x| x.abs() > 0.001)).expect("silent tap");
                        let baseline = onset.get_or_insert([None; 2]);
                        assert_eq!(*baseline[i].get_or_insert(start), start);
                    }
                }
            }
            println!("verified {folder:?} across four frame schedules, onset in 48 kHz frames {onset:?}");
        }
    }

    // This binary has its own test process. The regular app's settings tests stay in extended mode.
    #[test]
    fn pure_profile_rejects_extras_and_keeps_lazer_choices() {
        select_pure();
        assert_eq!(osu_app::offsets::key_step_ms(false), 1.0);
        assert_eq!(osu_app::offsets::key_step_ms(true), 1.0);
        assert!(paths::app_data_dir().unwrap().ends_with("osu-rs-pure"));
        let defaults = Settings::default();
        assert_eq!((defaults.frame_limit, defaults.display), (FrameLimit::Limit2x, DisplayMode::Windowed));
        assert!(defaults.hit_lighting && !defaults.key_overlay);
        assert_eq!(defaults.dim, 0.7);
        let dir = tempfile::tempdir().unwrap();
        let profile = dir.path().join("pure.json");
        std::fs::write(dir.path().join("game.ini"), concat!(
            "MouseDisableButtons = True\nBeatmapSkins = False\nBeatmapColours = False\n",
            "FadePlayfieldWhenHealthLow = False\nKeyOverlay = True\nHitLighting = False\n",
            "GameplayCursorSize = 0.69\nMenuCursorSize = 1.2\nUIHoldActivationDelay = 300\n",
            "MouseDisableWheel = invalid\nToken = SECRET\n"
        )).unwrap();
        std::fs::write(dir.path().join("input.json"), r#"{"InputHandlers":[
            {"Description":"Pen","Sensitivity":3.0},
            {"Description":"Mouse","UseRelativeMode":false,"Sensitivity":1.45}
        ]}"#).unwrap();
        let mut seeded = settings::load_from(&profile, Some(dir.path()), None);
        assert!(seeded.disable_mouse_buttons && seeded.key_overlay);
        assert!(!seeded.beatmap_skins && !seeded.beatmap_colours && !seeded.fade_playfield);
        assert!(!seeded.hit_lighting && !seeded.mouse_disable_wheel && !seeded.raw_input);
        assert_eq!((seeded.cursor_size, seeded.menu_cursor_size, seeded.hold_delay, seeded.sensitivity), (0.69, 1.2, 300.0, 1.45));
        assert!(!std::fs::read_to_string(&profile).unwrap().contains("SECRET"));
        seeded.disable_mouse_buttons = false;
        settings::save_to(&profile, &seeded).unwrap();
        assert!(!settings::load_from(&profile, Some(dir.path()), None).disable_mouse_buttons);
        let enable_extras = |s: &mut Settings| {
            s.presentation = Presentation::Stable;
            s.controls = Controls::Stable;
            s.stable_rules = true;
            s.online_downloads = true;
            s.check_updates = true;
            s.slider_dev = true;
            s.replay_timeline_marks = true;
            s.replay_hit_error_readout = true;
            s.full_stats = true;
            s.frame_limit = FrameLimit::Fps(1440);
            s.watch_replays = Some("extended".into());
            s.display = DisplayMode::Borderless;
        };
        let mut copied = defaults.clone();
        enable_extras(&mut copied);
        for s in [Settings::from_json(&copied.to_json(), &defaults), settings::update_live(enable_extras)] {
            assert_eq!((s.presentation, s.controls), (Presentation::Lazer, Controls::Lazer));
            assert!(!s.stable_rules && !s.online_downloads && !s.check_updates);
            assert!(!s.slider_dev && !s.replay_timeline_marks && s.watch_replays.is_none());
            assert_eq!(s.display, DisplayMode::Borderless);
            assert!(!s.replay_hit_error_readout && !s.full_stats);
            assert_eq!(s.frame_limit, FrameLimit::Unlimited);
        }
        // "Basically unlimited" is the framework's 1000 Hz, through the real cap and present mode of a play.
        assert_eq!(settings::frame_limit(), FrameLimit::Unlimited);
        let play = args::parse(["--auto".to_owned()].into_iter()).unwrap();
        assert_eq!(play.active_cap(), Some(1000.0));
        let mut bench = args::parse(["--benchmark-uncapped".to_owned()].into_iter()).unwrap();
        defaults.apply_to_args(&mut bench);
        assert_eq!(bench.active_cap(), None);
        if std::env::var_os("OSU_RS_SHORT_QUEUE").is_none() {
            assert_eq!(bench.present_for(FrameLimit::Unlimited), osu_render::PresentPreference::Uncapped);
        }
        assert_eq!(settings::frame_limit(), FrameLimit::Unlimited);
        assert_eq!(play.present_for(FrameLimit::Unlimited), FrameLimit::Limit8x.present());
        assert_eq!(settings::update_live(|s| s.frame_limit = FrameLimit::Fps(240)).frame_limit, FrameLimit::Limit2x);
        use winit::keyboard::KeyCode;
        assert!(osu_app::menu_screen::map_key(KeyCode::F1).is_some());
        for key in [KeyCode::F4, KeyCode::F8, KeyCode::F12] {
            assert!(osu_app::menu_screen::map_key(key).is_none());
        }
        for flag in ["--osu", "--rate", "--loop", "--ar", "--practice-report", "--stats", "--watch-replays"] {
            assert!(args::parse([flag.to_owned()].into_iter()).unwrap_err().contains("unavailable"));
        }
        let timing = args::parse(["--lazer-input-timing".to_owned()].into_iter()).unwrap();
        assert!(timing.lazer_input_timing && !timing.no_raw_input && !timing.auto);
        assert!(args::parse(["--mute", "--auto", "--mods", "HD"].into_iter().map(String::from)).unwrap().auto);
    }
}
