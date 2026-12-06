//! Fixes from the review: one speed for play, score and label; held buttons through a restart; the section loop waits
//! for the notes before B; offsets as lazer does them; the sound director after a stall; watch mode as lazer's
//! own autoplay.

use osu_app::autoplay;
use osu_app::input::{HitErrorMark, HudStats, InputFrame, Judging, NestedMark, ObjectResult};
use osu_app::offsets::{LazerOffsets, OffsetStore, Offsets};
use osu_app::play::PlayMode;
use osu_app::practice::SectionLoop;
use osu_app::shell::launch_of;
use osu_app::sounds::plan::{self, PlanSettings, SkinLayers};
use osu_app::sounds::{SoundEvent, TimedSound};
use osu_app::timed::{Button, Feeder, InputKind, TimedInput};
use osu_core::{load_playable, HitObjectKind, Mods};
use osu_judge::golden::parse_frames;
use osu_judge::{run_replay, score_multiplier, HitResult};
use osu_library::{DifficultyRef, SetId};
use osu_menu::{PlayOptions, PlayRequest};
use osu_skin::{FileSet, Skin, SkinOptions};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("repo root")
}

fn map_bytes(name: &str) -> Vec<u8> {
    std::fs::read(root().join("reference/maps").join(format!("{name}.osu"))).unwrap()
}

fn read_json(p: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

fn request(speed: f64) -> PlayRequest {
    PlayRequest { difficulty: DifficultyRef { set: SetId(0), index: 0 }, options: PlayOptions { speed, ..PlayOptions::default() } }
}

// ---- 1. one source of truth for the speed ----

#[test]
fn the_menu_speed_is_the_mods_rate_and_so_the_score_multiplier() {
    let bytes = map_bytes("catmull");
    let l = launch_of(&request(1.25), &Mods::none());
    assert_eq!(l.rate, 1.25);
    assert_eq!(l.mods.rate, 1.25, "the rate played is the rate scored");
    let played = load_playable(&bytes, &l.mods).unwrap();
    let plain = load_playable(&bytes, &Mods::none()).unwrap();
    let m = |map: &osu_core::PlayableBeatmap| score_multiplier(&map.mods, &map.original_difficulty);
    assert!(m(&played) > m(&plain), "1.25x scores more than 1.0x: {} vs {}", m(&played), m(&plain));
    // A command line DT stays when the menu is left at 1.0; the menu's own speed replaces it.
    let dt = Mods::from_codes("DT").unwrap();
    assert_eq!(launch_of(&request(1.0), &dt).mods.rate, 1.5);
    assert_eq!(launch_of(&request(0.75), &dt).mods.rate, 0.75);
    assert_eq!(launch_of(&request(f64::NAN), &Mods::none()).mods.rate, 1.0);
}

// ---- 2. a held button is held, not pressed ----

#[derive(Default)]
struct Rec {
    seen: Vec<(f64, bool)>,
}

impl Judging for Rec {
    fn frame(&mut self, time_ms: f64, input: &InputFrame) {
        self.seen.push((time_ms, input.mouse_left));
    }
    fn result(&self, _: usize) -> Option<ObjectResult> {
        None
    }
    fn nested(&self, _: usize, _: usize, _: f64) -> Option<NestedMark> {
        None
    }
    fn stats(&self, _: f64) -> HudStats {
        HudStats::start()
    }
    fn hit_errors(&self, _: f64, _: f64, out: &mut Vec<HitErrorMark>) {
        out.clear();
    }
}

fn button(t: f64, button: Button, down: bool) -> TimedInput {
    TimedInput { time_ms: t, kind: InputKind::Button { button, down }, stamp_qpc: 0 }
}

#[test]
fn a_button_held_through_a_restart_is_held_and_the_next_press_counts() {
    let (mut feeder, mut judge, mut input) = (Feeder::new(), Rec::default(), InputFrame::default());
    // The player holds the left mouse button (the click that chose Retry) while the judge starts again.
    feeder.event(&mut judge, &mut input, &button(0.0, Button::MouseLeft, true), true);
    assert!(input.mouse_left);
    feeder.reset();
    feeder.hold_through(&input);
    feeder.frame(&mut judge, &input, 10.0);
    assert!(input.mouse_left, "the hardware state stays true");
    assert_eq!(judge.seen.last(), Some(&(10.0, false)), "the judge sees no press");
    feeder.event(&mut judge, &mut input, &button(20.0, Button::MouseLeft, false), true);
    assert!(!input.mouse_left);
    // The first click after that is a real press.
    feeder.event(&mut judge, &mut input, &button(30.0, Button::MouseLeft, true), true);
    assert_eq!(judge.seen.last(), Some(&(30.0, true)));
}

#[test]
fn mouse_buttons_are_tracked_for_the_hardware_also_while_they_do_not_hit() {
    let (mut feeder, mut judge, mut input) = (Feeder::new(), Rec::default(), InputFrame::default());
    feeder.event(&mut judge, &mut input, &button(0.0, Button::MouseLeft, true), false);
    assert!(!input.mouse_left, "switched off: it does not reach the judge");
    assert_eq!(feeder.mouse_hardware(), [true, false]);
    feeder.event(&mut judge, &mut input, &button(5.0, Button::MouseLeft, false), false);
    assert_eq!(feeder.mouse_hardware(), [false, false]);
}

// ---- 3. the section loop waits for the notes before B ----

#[test]
fn the_loop_records_only_after_the_notes_before_b_are_judged() {
    let map = Arc::new(load_playable(&map_bytes("catmull"), &Mods::none()).unwrap());
    let k = 30;
    let b = map.objects[k].start_time + 5.0;
    let a = map.objects[10].start_time;
    let lead_in = (map.objects[0].start_time - 2000.0).min(0.0);
    let mut section = SectionLoop::from_points(a, b);
    let mut play = PlayMode::new(Arc::clone(&map));
    play.set_section(section.range());
    play.seek(map.objects[k - 1].start_time - 800.0);
    // Everything up to object k-1 is hit by watch mode's input; object k (just before B) is left alone.
    let frames = autoplay::perfect_frames(&map);
    let mut jumped = None;
    let mut t = map.objects[k - 1].start_time - 800.0;
    let end_of_input = map.objects[k].start_time - 60.0;
    while t < b + 600.0 {
        t += 4.0;
        let f = frames.iter().rev().find(|f| f.time <= t.min(end_of_input)).unwrap();
        let input = InputFrame { cursor: [f.x, f.y], mouse_seen: true, z: f.left && t < end_of_input, x: f.right && t < end_of_input, ..InputFrame::default() };
        play.frame(t, &input);
        if let Some(to) = section.check_settled(t, &play, lead_in, &map) {
            jumped = Some((t, to));
            break;
        }
        assert!(play.result(k).is_none() || t >= b, "object {k} is judged only once its miss comes");
    }
    let (t_jump, _) = jumped.expect("the loop jumps once the pending note is judged");
    assert!(t_jump > b + 100.0, "the jump waited past B ({t_jump} vs {b}) for the note's miss window");
    assert!(play.result(k).is_some(), "the note before B had its result when the attempt was recorded");
    assert_eq!(section.attempts, 1);
    // The immediate check would have jumped at B, before that result.
    let mut eager = SectionLoop::from_points(a, b);
    assert!(eager.check(b + 1.0, &play, lead_in).is_some());
}

// ---- Part B: offsets ----

fn first_circle(map: &osu_core::PlayableBeatmap) -> usize {
    map.objects.iter().position(|o| matches!(o.kind, HitObjectKind::Circle)).expect("a circle")
}

#[test]
fn a_note_hit_at_the_right_audio_time_has_offset_zero_at_any_rate() {
    let map = Arc::new(load_playable(&map_bytes("catmull"), &Mods::none()).unwrap());
    let i = first_circle(&map);
    let start = map.objects[i].start_time;
    // This PC's numbers: platform -10 ms, global 0, a map with a beatmap offset of 12.1 ms.
    let lazer = LazerOffsets::from_json(&serde_json::json!({
        "global_audio_offset_ms": 0, "platform_offset_ms_windows": -10,
        "beatmap_user_offsets_ms": { "aaaa": 12.1 }
    }))
    .unwrap();
    let offsets = Offsets { fixed_ms: lazer.fixed_ms(), beatmap_ms: osu_app::offsets::beatmap_offset("aaaa", &lazer, &OffsetStore::default()), extra_ms: 0.0 };
    assert_eq!(offsets.beatmap_ms, 12.1);
    for rate in [1.0, 1.5] {
        let mut play = PlayMode::new(Arc::clone(&map));
        play.seek(start - 400.0);
        play.set_rate(rate);
        let (mut feeder, mut input) = (Feeder::new(), InputFrame { mouse_seen: true, cursor: [map.objects[i].stacked_position().x, map.objects[i].stacked_position().y], ..InputFrame::default() });
        // The audio is at `start - total` when the note should be hit: the player presses then.
        let audio_ms = offsets.audio_time(start, rate);
        let t_press = offsets.map_time(audio_ms, rate);
        feeder.frame(&mut play, &input, t_press - 100.0);
        let ev = TimedInput { time_ms: t_press, kind: InputKind::Button { button: Button::Z, down: true }, stamp_qpc: 0 };
        feeder.event(&mut play, &mut input, &ev, true);
        let (result, judged_at) = play.judge().object_result(i).expect("the press judged the note");
        let offset = judged_at - start;
        assert_eq!(result, HitResult::Great, "rate {rate}");
        assert!(offset.abs() < 1e-6, "rate {rate}: offset {offset}");
    }
    // Without the offsets in the stamp the same press would be off by the whole total.
    assert!(offsets.total(1.0).abs() > 1.0);
}

// ---- the sound director after a stall ----

fn skin_names(samples: &Value) -> std::collections::BTreeSet<String> {
    let base = |n: &str| n.strip_prefix("Gameplay/").unwrap_or(n).to_string();
    let mut names = std::collections::BTreeSet::new();
    let mut add = |s: &Value| {
        for n in s["lookup"].as_array().unwrap() {
            names.insert(base(n.as_str().unwrap()));
        }
        names.insert(s["name"].as_str().unwrap().to_string());
    };
    for o in samples["objects"].as_array().unwrap() {
        for s in o["samples"].as_array().unwrap() {
            add(s);
        }
        for list in o["node_samples"].as_array().into_iter().flatten() {
            list.as_array().unwrap().iter().for_each(&mut add);
        }
        for part in ["tail", "sliding", "spinning", "bonus_max"] {
            if let Some(p) = o.get(part) {
                p["samples"].as_array().unwrap().iter().for_each(&mut add);
            }
        }
        for n in o["nested"].as_array().into_iter().flatten() {
            n["samples"].as_array().unwrap().iter().for_each(&mut add);
        }
    }
    names.insert("combobreak".to_string());
    names
}

#[test]
fn a_slide_loop_stops_for_a_slider_that_ended_inside_a_stall() {
    let name = "repeat_sliders";
    let map = Arc::new(load_playable(&map_bytes(name), &Mods::none()).unwrap());
    let samples = read_json(&root().join(format!("reference/golden/{name}.NM.samples.json")));
    let mut files = FileSet::new();
    for n in skin_names(&samples) {
        files.insert_memory(&format!("{n}.wav"), n.clone().into_bytes());
    }
    let layers = SkinLayers { beatmap: None, user: Some(Skin::from_files("test", files, SkinOptions::default()).unwrap()), ..Default::default() };
    let plan = Arc::new(plan::build(&map, &layers, PlanSettings { hitsound: 0.8, effect: 0.9, positional: 0.2, always_play_first_combo_break: true }).unwrap());
    let frames = autoplay::perfect_frames(&map);
    let mut play = PlayMode::new(Arc::clone(&map)).with_sounds(plan);
    let mut out: Vec<TimedSound> = Vec::new();
    // The first slider with a loop: play watch mode's input into the middle of it, then stall far past its end.
    let si = map.objects.iter().position(|o| matches!(o.kind, HitObjectKind::Slider(_))).expect("a slider");
    let (s0, s1) = (map.objects[si].start_time, map.objects[si].end_time);
    let mut t = s0 - 500.0;
    let input_at = |t: f64| {
        let f = frames.iter().rev().find(|f| f.time <= t).unwrap_or(&frames[0]);
        InputFrame { cursor: [f.x, f.y], mouse_seen: true, z: f.left, x: f.right, ..InputFrame::default() }
    };
    while t < (s0 + s1) / 2.0 {
        t += 4.0;
        play.frame(t, &input_at(t));
        play.take_sounds(&mut out);
    }
    let started = out.iter().filter(|e| matches!(e.event, SoundEvent::LoopStart { key, .. } if key.object as usize == si)).count();
    assert!(started > 0, "the slide loop of slider {si} is running");
    out.clear();
    // A stall: the next frame is far later than the slider's end and the longest slider.
    let late = s1 + 20_000.0;
    play.frame(late, &input_at(s1));
    play.take_sounds(&mut out);
    let stopped = out.iter().filter(|e| matches!(e.event, SoundEvent::LoopStop { key } if key.object as usize == si)).count();
    assert!(stopped > 0, "the loop of the slider that ended inside the stall is stopped");
}

// ---- watch mode is lazer's autoplay ----

#[test]
fn watch_mode_frames_hit_everything_like_lazers_own_autoplay() {
    for name in ["bezier_heavy", "catmull", "linear", "long_hard", "multi_bpm", "spinner_heavy", "stacks", "repeat_sliders"] {
        let map = Arc::new(load_playable(&map_bytes(name), &Mods::none()).unwrap());
        let mine = autoplay::perfect_frames(&map);
        let theirs = parse_frames(&read_json(&root().join(format!("reference/golden/{name}.NM.autoplay.json")))).unwrap().frames;
        let (a, b) = (run_replay(Arc::clone(&map), &mine), run_replay(Arc::clone(&map), &theirs));
        assert!(a.finished, "{name}: every object is judged");
        for r in [HitResult::Meh, HitResult::Miss, HitResult::Ok, HitResult::LargeTickMiss] {
            assert_eq!(a.score.count(r), 0, "{name}: {r:?}");
        }
        assert_eq!(a.score.max_combo, b.score.max_combo, "{name}: the combo of lazer's autoplay");
        assert_eq!(a.score.count(HitResult::Great), b.score.count(HitResult::Great), "{name}");
        // The frames themselves: same count and nearly the same numbers as lazer's.
        let same_len = mine.len() == theirs.len();
        let worst = mine.iter().zip(&theirs).map(|(m, t)| (m.time - t.time).abs().max(f64::from((m.x - t.x).abs())).max(f64::from((m.y - t.y).abs()))).fold(0.0, f64::max);
        let buttons = mine.iter().zip(&theirs).filter(|(m, t)| m.left != t.left || m.right != t.right).count();
        println!("{name}: {} frames (lazer {}), worst difference {worst:.4}, {buttons} frames with other buttons", mine.len(), theirs.len());
        assert!(same_len, "{name}: {} frames, lazer's autoplay has {}", mine.len(), theirs.len());
        assert!(worst < 0.01, "{name}: worst difference {worst}");
        assert_eq!(buttons, 0, "{name}: the button of every frame");
    }
}
