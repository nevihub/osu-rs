//! Practice timing against hand-worked numbers, on one tiny synthetic map (no golden, no second load as oracle).
//!
//! The map: OD 5, AR 5, CS 4, 500 ms beats, `SliderMultiplier` 1.4.
//! - Circles at 1000, 2000, 4500, 5500, 6500 ms, all at (256, 192).
//! - One slider at 3000 ms, (100, 100) to (240, 100): lazer's velocity is
//!   100 * 1.4 / 500 = 0.28 px/ms, so its 140 px last 500 ms (3000-3500).
//!
//! Hand values used below (lazer: `OsuHitWindows.SetDifficulty`, `OsuHitObject.PREEMPT_RANGE`,
//! `LegacyRulesetExtensions.CalculateScaleFromCircleSize`):
//! - OD 5 windows: great 50 -> 49.5, ok 100 -> 99.5, meh 150 -> 149.5 (floor, then -0.5).
//! - AR 5 preempt: 1200 ms (fade-in 400). AR 5.1: 1200 - 750 * (0.1 / 5) = 1185.
//! - CS 4 radius: 64 * ((1 - 0.7 * -0.2) / 2) * 1.00041 = 36.4950 px.
//!   CS 4.1 radius: 64 * ((1 - 0.7 * -0.18) / 2) * 1.00041 = 36.0468 px.

use osu_app::input::{InputFrame, Judging};
use osu_app::offsets::{beatmap_offset, LazerOffsets, OffsetStore, Offsets};
use osu_app::play::PlayMode;
use osu_app::practice::{self, Knob};
use osu_app::sounds::plan::{self, PlanSettings, SkinLayers};
use osu_app::sounds::{SoundEvent, SoundPlan, TimedSound};
use osu_app::timed::{Button, Feeder, InputKind, TimedInput};
use osu_core::golden::md5_hex;
use osu_core::{load_playable, HitObjectKind, Mods};
use osu_judge::HitResult;
use osu_skin::{FileSet, Skin, SkinOptions};
use std::sync::Arc;

const SYNTHETIC: &str = "osu file format v14\n\n\
[General]\nMode:0\n\n\
[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n\
[TimingPoints]\n0,500,4,1,0,100,1,0\n\n\
[HitObjects]\n\
256,192,1000,1,0\n\
256,192,2000,1,0\n\
100,100,3000,2,0,L|240:100,1,140\n\
256,192,4500,1,0\n\
256,192,5500,1,0\n\
256,192,6500,1,0\n";

const CIRCLES: [f32; 2] = [256.0, 192.0];
const SLIDER_HEAD: [f32; 2] = [100.0, 100.0];

fn load() -> Arc<osu_core::PlayableBeatmap> {
    Arc::new(load_playable(SYNTHETIC.as_bytes(), &Mods::none()).unwrap())
}

fn sound_plan(map: &osu_core::PlayableBeatmap) -> Arc<SoundPlan> {
    let mut files = FileSet::new();
    files.insert_memory("hitnormal.wav", b"not audio".to_vec());
    files.insert_memory("combobreak.wav", b"not audio".to_vec());
    let skin = Skin::from_files("test", files, SkinOptions::default()).unwrap();
    let layers = SkinLayers { user: Some(skin), ..Default::default() };
    Arc::new(plan::build(map, &layers, PlanSettings { hitsound: 0.8, effect: 0.9, positional: 0.2, always_play_first_combo_break: false }).unwrap())
}

/// One tap at map time `at_ms`: a frame 100 ms earlier with no button, then Z down at `at_ms`
/// and up 1 ms later, through the real `Feeder` (the same path stamped input reaches the judge by).
fn tap(feeder: &mut Feeder, play: &mut PlayMode, input: &mut InputFrame, at_ms: f64, cursor: [f32; 2]) {
    input.cursor = cursor;
    input.mouse_seen = true;
    feeder.frame(play, input, at_ms - 100.0);
    feeder.event(play, input, &TimedInput { time_ms: at_ms, kind: InputKind::Button { button: Button::Z, down: true }, stamp_qpc: 0 }, true);
    feeder.event(play, input, &TimedInput { time_ms: at_ms + 1.0, kind: InputKind::Button { button: Button::Z, down: false }, stamp_qpc: 0 }, true);
}

fn shot_times(sounds: &[TimedSound]) -> Vec<f64> {
    sounds.iter().filter(|s| matches!(s.event, SoundEvent::Shot { .. })).map(|s| s.time).collect()
}

fn take_shots(play: &mut PlayMode, into: &mut Vec<f64>) {
    let mut out = Vec::new();
    play.take_sounds(&mut out);
    into.extend(shot_times(&out));
}

/// Presses `index` at `at_ms` and checks the judgement and the queued hit sound by hand:
/// result, judged-at time (so offset = that minus the note's written start), and a shot stamped
/// at the press time itself.
fn expect_hit(play: &mut PlayMode, index: usize, start_ms: f64, at_ms: f64, want: HitResult, shots: &mut Vec<f64>) {
    let (result, judged_at) = play.judge().object_result(index).unwrap_or_else(|| panic!("object {index} not judged"));
    assert_eq!(result, want, "object {index}");
    assert_eq!(judged_at, at_ms, "object {index} judged at its press time");
    assert_eq!(judged_at - start_ms, at_ms - start_ms, "object {index} offset");
    take_shots(play, shots);
    assert_eq!(shots.last(), Some(&at_ms), "object {index}: the hit sound is queued at the press time");
}

#[test]
fn rate_changed_mid_play_keeps_map_ms_windows_and_sound_times() {
    // Windows are in map ms (OD 5: 49.5 / 99.5 / 149.5); the rate only stamps each result
    // (`GameplayRate`, lazer: DrawableHitObject / HitEventExtensions, which divides offsets by
    // that stamp only for the unstable rate). So +60 ms is Ok at 1.5x (not Great: 60 / 1.5 = 40
    // would be inside 49.5 if the window were real-time), -60 ms is Ok at 0.5x, and +120 ms is
    // Meh at 0.5x (not Ok: 120 * 0.5 = 60 would be inside 99.5).
    let map = load();
    let mut play = PlayMode::new(Arc::clone(&map)).with_sounds(sound_plan(&map));
    let (mut feeder, mut input) = (Feeder::new(), InputFrame::default());
    let mut shots = Vec::new();

    tap(&mut feeder, &mut play, &mut input, 1020.0, CIRCLES);
    expect_hit(&mut play, 0, 1000.0, 1020.0, HitResult::Great, &mut shots);

    // The speed keys, mid-play, between objects.
    play.set_rate(1.5);
    play.set_section(Some((2000.0, 5500.0)));
    tap(&mut feeder, &mut play, &mut input, 2060.0, CIRCLES);
    expect_hit(&mut play, 1, 2000.0, 2060.0, HitResult::Ok, &mut shots);

    play.set_rate(0.5);
    // The slider at 3000 is never pressed; it misses between these two circles.
    tap(&mut feeder, &mut play, &mut input, 4440.0, CIRCLES);
    expect_hit(&mut play, 3, 4500.0, 4440.0, HitResult::Ok, &mut shots);

    tap(&mut feeder, &mut play, &mut input, 5620.0, CIRCLES);
    expect_hit(&mut play, 4, 5500.0, 5620.0, HitResult::Meh, &mut shots);

    // [A,B) includes the +60 ms and -60 ms hits but excludes the note starting exactly at B.
    // At their own rates they were +40 and -120 ms, so mean = -40 and population SD = 80.
    let section = play.section_stats();
    assert_eq!(section.mean_error_ms, Some(-40.0));
    assert_eq!(section.unstable_rate, Some(800.0));

    assert_eq!(shots, vec![1020.0, 2060.0, 4440.0, 5620.0], "every queued hit sound at its press's map time, whatever the rate");
    assert_eq!(play.judge().rate(), 0.5);

    // The stamps on the hit events are the rates in force at each press.
    let events: Vec<(f64, f64, HitResult)> = play.snapshot().expect("the play so far").hit_events.iter()
        .filter(|ev| ev.windows && ev.result.is_hit())
        .map(|ev| (ev.time_offset, ev.gameplay_rate, ev.result))
        .collect();
    assert_eq!(events, vec![(20.0, 1.0, HitResult::Great), (60.0, 1.5, HitResult::Ok), (-60.0, 0.5, HitResult::Ok), (120.0, 0.5, HitResult::Meh)]);
}

#[test]
fn ar_cs_nudge_mid_play_keeps_on_screen_slider_at_hand_values() {
    // At 2500 ms the slider (3000 ms, AR 5 preempt 1200) has been on screen since 1800 ms.
    // One ArrowUp step (AR 5 -> 5.1) and one PageUp step (CS 4 -> 4.1), the way
    // `App::nudge_difficulty` rebuilds and reinstalls the map at the same song position.
    let map = load();
    let slider = &map.objects[2];
    assert_eq!(slider.time_preempt, 1200.0, "AR 5 by hand");
    assert!((slider.radius() - 36.4950).abs() < 0.001, "CS 4 radius by hand, got {}", slider.radius());

    let mut before = PlayMode::new(Arc::clone(&map));
    before.frame(2500.0, &InputFrame { cursor: SLIDER_HEAD, mouse_seen: true, ..Default::default() });
    assert!(before.judge().holds_drawable(2), "the slider is on screen at 2500 ms under AR 5");
    assert!(!before.judge().is_skipped(2));

    // A menu launch with the same two values must hit those hand targets too.
    let request = osu_menu::PlayRequest {
        difficulty: osu_library::DifficultyRef { set: osu_library::SetId(0), index: 0 },
        options: osu_menu::PlayOptions { ar: Some(5.1), cs: Some(4.1), ..Default::default() },
    };
    let launch = osu_app::screen_flow::launch_of(&request, &Mods::none());
    let from_menu = load_playable(SYNTHETIC.as_bytes(), &launch.mods).unwrap();
    assert_eq!(from_menu.objects[2].time_preempt, 1185.0);
    assert!((from_menu.objects[2].radius() - 36.0468).abs() < 0.001);

    let mods_ar = practice::nudged(&Mods::none(), &map, Knob::Ar, 0.1).unwrap();
    assert!(mods_ar.overrides.ar.is_some_and(|v| (v - 5.1).abs() < 1e-6), "one AR step: {:?}", mods_ar.overrides.ar);
    let map_ar = Arc::new(practice::build_map(SYNTHETIC.as_bytes(), &mods_ar).unwrap());
    let mods = practice::nudged(&mods_ar, &map_ar, Knob::Cs, 0.1).unwrap();
    assert!(mods.overrides.cs.is_some_and(|v| (v - 4.1).abs() < 1e-6), "one CS step: {:?}", mods.overrides.cs);
    let rebuilt = Arc::new(practice::build_map(SYNTHETIC.as_bytes(), &mods).unwrap());

    let slider = &rebuilt.objects[2];
    assert!((rebuilt.difficulty.ar - 5.1).abs() < 1e-6 && (rebuilt.difficulty.cs - 4.1).abs() < 1e-6);
    assert!((slider.end_time - 3500.0).abs() < 0.001, "140 px at 0.28 px/ms after 3000 ms, by hand; got {}", slider.end_time);
    assert_eq!(slider.time_preempt, 1185.0, "AR 5.1 preempt by hand: 1200 - 750 * 0.02");
    assert_eq!(slider.time_fade_in, 400.0, "preempt 1185 is still over the 450 ms floor, so the fade-in stays 400");
    assert!((slider.radius() - 36.0468).abs() < 0.001, "CS 4.1 radius by hand, got {}", slider.radius());
    let HitObjectKind::Slider(s) = &slider.kind else { panic!("object 2 is the slider") };
    let head = s.nested.iter().find(|n| n.kind == osu_core::NestedKind::Head).expect("the slider head");
    assert_eq!(head.time_preempt, 1185.0, "the head nested in the slider gets the same preempt");

    // Reinstalled at the same song position, as `install_map` does: the two circles are behind
    // the seek, the slider is not skipped, judged or hidden - it is still on screen at 2500 ms
    // (its new appearance time is 3000 - 1185 = 1815 ms).
    let mut play = practice::fresh_play(rebuilt, Some(sound_plan(&map)), 2500.0, 1.0, (false, Default::default()), None, None);
    assert_eq!(play.judge().now(), 2500.0);
    assert!(play.judge().is_skipped(0) && play.judge().is_skipped(1), "objects before 2500 ms are skipped by the reinstall");
    play.frame(2500.0, &InputFrame { cursor: SLIDER_HEAD, mouse_seen: true, ..Default::default() });
    assert!(!play.judge().is_skipped(2) && play.judge().object_result(2).is_none(), "the slider itself was not consumed by the rebuild");
    assert!(play.judge().holds_drawable(2), "the slider is still on screen at 2500 ms under AR 5.1");
}

#[test]
fn a_press_at_known_audio_time_judges_at_hand_total_offset() {
    // lazer: FramedBeatmapClock.TotalAppliedOffset - the platform, online (negated) and global
    // offsets are rate-scaled (OffsetCorrectionClock), the per-beatmap offset is not. Ours adds
    // the run's own extra offset (`,`, `.` keys) unscaled, as `Offsets::total` does.
    //
    // By hand, with global +6, platform -10 (Windows experimental: 15 - 25), set online +4
    // (clock -4), beatmap +12, extra +3:
    //   fixed          = 6 - 10 - 4 = -8 ms (rate-scaled)
    //   total at 1.5x  = -8 * 1.5 + 12 + 3 = +3 ms
    //   total at 1.0x  = -8 + 15 = +7, at 0.5x = -4 + 15 = +11
    // A press made when the audio is at 4521 ms therefore stamps at map 4521 + 3 = 4524 ms,
    // which is +24 ms against the 4500 ms circle: a Great, 24 ms late.
    let bytes = SYNTHETIC.as_bytes();
    let md5 = md5_hex(bytes);
    let mut beatmaps = serde_json::Map::new();
    beatmaps.insert(md5.clone(), serde_json::Value::from(12.0));
    let mut online = serde_json::Map::new();
    online.insert(md5.clone(), serde_json::Value::from(4.0));
    let mut doc = serde_json::Map::new();
    doc.insert("global_audio_offset_ms".into(), serde_json::Value::from(6.0));
    doc.insert("platform_offset_ms_windows".into(), serde_json::Value::from(-10.0));
    doc.insert("beatmap_user_offsets_ms".into(), serde_json::Value::Object(beatmaps));
    doc.insert("set_online_offsets_ms".into(), serde_json::Value::Object(online));
    let lazer = LazerOffsets::from_json(&serde_json::Value::Object(doc)).unwrap();

    // First check the Windows experimental value in the same input on every host.
    let fixed_ms = lazer.windows_platform_ms + lazer.online_clock_offset(&md5) + lazer.global_ms;
    assert_eq!(lazer.online_clock_offset(&md5), -4.0, "the set's online offset enters negated");
    assert_eq!(fixed_ms, -8.0);
    let beatmap_ms = beatmap_offset(&md5, &lazer, &OffsetStore::default());
    assert_eq!(beatmap_ms, 12.0);
    let offsets = Offsets { fixed_ms, beatmap_ms, extra_ms: 3.0 };
    assert_eq!((offsets.total(1.0), offsets.total(1.5), offsets.total(0.5)), (7.0, 3.0, 11.0), "hand totals above");

    // Then feed the current platform's clock. On Linux and macOS the fixed part is +6 - 4 = +2,
    // giving +18 at 1.5x, so the same press arrives at 4539 ms, 39 ms late.
    let native = Offsets { fixed_ms: lazer.fixed_ms() + lazer.online_clock_offset(&md5), ..offsets };
    let native_stamp = if cfg!(windows) { 4524.0 } else { 4539.0 };
    for (clock, expected) in [(offsets, 4524.0), (native, native_stamp)] {
        let stamp_ms = clock.map_time(4521.0, 1.5);
        assert_eq!(stamp_ms, expected);
        let mut play = PlayMode::new(load());
        play.seek(3700.0);
        play.set_rate(1.5);
        let (mut feeder, mut input) = (Feeder::new(), InputFrame::default());
        tap(&mut feeder, &mut play, &mut input, stamp_ms, CIRCLES);
        let (result, judged_at) = play.judge().object_result(3).expect("the press judged the 4500 ms circle");
        assert_eq!(result, HitResult::Great, "both offsets are inside the OD5 49.5 ms window");
        assert_eq!(judged_at, expected);
        assert_eq!(judged_at - 4500.0, expected - 4500.0);
    }
}
