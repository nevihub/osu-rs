//! The practice tools without a window: the section loop, the difficulty nudge and watch mode's sounds.

use osu_app::autoplay;
use osu_app::input::{InputFrame, Judging};
use osu_app::play::PlayMode;
use osu_app::practice::{self, Knob, SectionLoop};
use osu_app::sounds::plan::{self, PlanSettings, SkinLayers};
use osu_app::sounds::{SoundEvent, TimedSound};
use osu_core::{load_playable, Mods};
use osu_judge::golden::parse_frames;
use osu_judge::{replay_inputs_at, run_replay};
use osu_skin::{FileSet, Skin, SkinOptions};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use crate::common::{root, read_json, map_bytes};

fn input_of(f: &osu_judge::ReplayFrame) -> InputFrame {
    InputFrame { cursor: [f.x, f.y], mouse_seen: true, z: f.left, x: f.right, mouse_left: false, mouse_right: false }
}

#[test]
fn points_keep_a_before_b() {
    let mut s = SectionLoop::new();
    s.set_a(10_000.0);
    assert!(!s.set_b(9000.0));
    assert!(s.set_b(20_000.0));
    assert_eq!(s.range(), Some((10_000.0, 20_000.0)));
    s.set_a(25_000.0);
    assert_eq!(s.range(), None);
    assert_eq!(s.target(10_000.0, 0.0), 8500.0);
    assert_eq!(s.target(1000.0, -500.0), -500.0);
}

#[test]
fn replay_holds_at_the_loop_start_preserve_the_later_slider_hit() {
    let golden = root().join("reference/golden");
    let frames = parse_frames(&read_json(&golden.join("catmull.NM.timing.frames.json"))).unwrap().frames;
    let oracle = osu_judge::golden::parse_judge(&read_json(&golden.join("catmull.NM.timing.judge.json"))).unwrap();
    // At 9596 X is already held. Only Z at 9662 should score the slider head.
    let head = oracle.judgements.iter().find(|j| j.time == 9596.0 && j.nested == Some(osu_judge::NestedKind::Head)).unwrap();
    let map = Arc::new(load_playable(&map_bytes("catmull"), &Mods::none()).unwrap());
    let mut replay = osu_app::offscreen::Replay::from_frames(&map, &frames);
    let mut play = PlayMode::new(map);
    play.set_field_feed(true);
    for live in [false, true, false] {
        replay.seek_play(head.time, &mut play);
        let until = head.time + head.time_offset + 1.0;
        if live {
            replay.advance(until, |f| play.replay_frame(f.time, &input_of(f), until));
        } else {
            while let Some(f) = replay.take_until(until) {
                play.frame(f.time, &input_of(&f));
            }
        }
        let mut results = Vec::new();
        play.take_field_judgements(&mut results);
        let hit = results.iter().find(|j| j.index == head.index && j.nested == head.nested).unwrap();
        assert_eq!((hit.result, hit.time_offset), (head.result, head.time_offset));
    }
}

#[test]
fn the_loop_jumps_at_b_resets_the_judge_and_counts_attempts() {
    let map = Arc::new(load_playable(&map_bytes("catmull"), &Mods::none()).unwrap());
    let mut replay = autoplay::replay(&map);
    let lead_in = (map.objects[0].start_time - 2000.0).min(0.0);
    let (a, b) = (map.objects[20].start_time - 10.0, map.objects[40].start_time + 10.0);
    let mut section = SectionLoop::from_points(a, b);
    let mut play = PlayMode::new(Arc::clone(&map));
    play.set_section(section.range());
    let target = section.target(a, lead_in);
    assert_eq!(target, (a - 1500.0).max(lead_in));
    replay.seek_practice(target, &mut play);

    let mut jumps = Vec::new();
    let mut t = target;
    let mut frames = 0;
    while jumps.len() < 3 {
        t += 4.0;
        frames += 1;
        assert!(frames < 100_000, "the loop never ended");
        while let Some(f) = replay.take_until(t) {
            play.frame(f.time, &input_of(&f));
        }
        let before_combo = play.stats(t).combo;
        if let Some(to) = section.check(t, &play, lead_in) {
            assert!(t >= b && t < b + 8.0, "the jump comes when the play reaches B, not {t} (b {b})");
            assert_eq!(to, target);
            assert!(before_combo > 0, "there was a play to throw away");
            replay.seek_practice(to, &mut play);
            t = to;
            // The judge starts over.
            let st = play.stats(t);
            assert_eq!((st.combo, st.score), (0, 0));
            assert_eq!(play.judge().score().max_combo, 0);
            assert_eq!(play.judge().now(), to);
            assert_eq!(section.attempts as usize, jumps.len() + 1);
            jumps.push(t);
        }
    }
    let (last, best) = (section.last.unwrap(), section.best.unwrap());
    assert!(last.judged > 20, "judged {}", last.judged);
    assert_eq!(last.misses, 0, "a perfect play misses nothing");
    assert!(last.accuracy > 0.99);
    assert!(last.unstable_rate.is_some());
    assert!(!last.beats(&best) || last == best);
    println!("loop: 3 jumps to {target} ms, last attempt {last:?}");
}

#[test]
fn a_difficulty_change_keeps_the_song_position_and_builds_the_same_objects() {
    let bytes = map_bytes("stacks");
    let mods = Mods::none();
    let map = Arc::new(load_playable(&bytes, &mods).unwrap());
    let mut replay = autoplay::replay(&map);
    let mut play = PlayMode::new(Arc::clone(&map));
    let at = map.objects[60].start_time + 100.0;
    while let Some(f) = replay.take_until(at) {
        play.frame(f.time, &input_of(&f));
    }
    assert!(play.stats(at).combo > 0);

    // The key's rule: AR + 0.1 and CS + 0.1.
    let ar = practice::nudged(&mods, &map, Knob::Ar, 0.1).unwrap();
    let now_ar = map.difficulty.ar;
    assert_eq!(ar.overrides.ar, Some(((now_ar + 0.1) * 10.0).round() / 10.0));
    let both = practice::nudged(&ar, &map, Knob::Cs, 0.1).unwrap();
    let rebuilt = Arc::new(practice::build_map(&bytes, &both).unwrap());
    let fresh = practice::fresh_play(Arc::clone(&rebuilt), None, at, 1.0, (false, Default::default()), None, None);

    // Same song position: the new judge goes on at `at`, with every object before it counted as not played.
    assert_eq!(fresh.judge().now(), at);
    let passed = rebuilt.objects.iter().take_while(|o| o.start_time < at).count();
    assert!(passed >= 60);
    assert!((0..passed).all(|i| fresh.judge().is_skipped(i)));
    assert!(!fresh.judge().is_skipped(passed));
    assert_eq!(fresh.stats(at).score, 0);

    // The same objects as loading with those values from the start.
    let direct_mods = Mods { overrides: osu_core::DifficultyOverrides { ar: both.overrides.ar, cs: both.overrides.cs, ..Default::default() }, ..Mods::none() };
    let direct = load_playable(&bytes, &direct_mods).unwrap();
    assert_eq!(format!("{:?}", rebuilt.objects), format!("{:?}", direct.objects));
    assert_eq!(rebuilt.difficulty, direct.difficulty);
    assert_ne!(format!("{:?}", rebuilt.objects), format!("{:?}", map.objects), "the values did change something");
    println!("AR {} -> {}, CS {} -> {}; {} objects before {at} ms skipped", map.difficulty.ar, rebuilt.difficulty.ar, map.difficulty.cs, rebuilt.difficulty.cs, passed);

    // HR cannot take an override.
    let hr = Mods::from_codes("HR").unwrap();
    assert!(practice::nudged(&hr, &map, Knob::Ar, 0.1).is_err());
}

fn skin_names(samples: &Value) -> BTreeSet<String> {
    let base = |n: &str| n.strip_prefix("Gameplay/").unwrap_or(n).to_string();
    let mut names = BTreeSet::new();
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
    names.retain(|n| !n.starts_with("soft-") && n != "drum-sliderwhistle");
    names
}

/// The sounds a play makes, as `(what, cue or loop key, time)`.
fn sounds_of(map: &Arc<osu_core::PlayableBeatmap>, plan: &Arc<osu_app::sounds::SoundPlan>, inputs: &[osu_judge::ReplayFrame]) -> Vec<(String, f64)> {
    let mut play = PlayMode::new(Arc::clone(map)).with_sounds(Arc::clone(plan));
    let mut out: Vec<TimedSound> = Vec::new();
    for f in inputs {
        play.frame(f.time, &input_of(f));
        play.take_sounds(&mut out);
    }
    // A few more frames for the loops to end.
    let end = inputs.last().unwrap();
    for k in 1..200 {
        play.frame(end.time + 16.0 * f64::from(k), &input_of(end));
        play.take_sounds(&mut out);
    }
    out.iter()
        .map(|e| {
            let what = match e.event {
                SoundEvent::Shot { cue } => format!("shot {cue}"),
                SoundEvent::LoopStart { key, cue, .. } => format!("loop {} {} cue {cue}", key.object, key.part),
                SoundEvent::LoopStop { key } => format!("stop {} {}", key.object, key.part),
                SoundEvent::LoopSet { .. } => String::new(),
            };
            (what, e.time)
        })
        .filter(|(w, _)| !w.is_empty())
        .collect()
}

#[test]
fn watch_mode_makes_the_sounds_of_a_perfect_replay() {
    let golden = root().join("reference/golden");
    let name = "bezier_heavy";
    let map = Arc::new(load_playable(&map_bytes(name), &Mods::none()).unwrap());
    let samples = read_json(&golden.join(format!("{name}.NM.samples.json")));
    let mut files = FileSet::new();
    for n in skin_names(&samples) {
        files.insert_memory(&format!("{n}.wav"), n.clone().into_bytes());
    }
    let layers = SkinLayers { beatmap: None, user: Some(Skin::from_files("test", files, SkinOptions::default()).unwrap()), ..Default::default() };
    let plan = Arc::new(plan::build(&map, &layers, PlanSettings { hitsound: 0.8, effect: 0.9, positional: 0.2, always_play_first_combo_break: true }).unwrap());

    // What watch mode feeds the judge: the passes of the generated perfect input.
    let frames = autoplay::perfect_frames(&map);
    let watch = replay_inputs_at(&frames, &run_replay(Arc::clone(&map), &frames).passes);
    // A perfect replay made by lazer's own autoplay.
    let lazer_frames = parse_frames(&read_json(&golden.join(format!("{name}.NM.autoplay.json")))).unwrap().frames;
    let lazer = replay_inputs_at(&lazer_frames, &run_replay(Arc::clone(&map), &lazer_frames).passes);

    let (a, b) = (sounds_of(&map, &plan, &watch), sounds_of(&map, &plan, &lazer));
    let group = |v: &[(String, f64)]| {
        let mut m: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        for (w, t) in v {
            m.entry(w.clone()).or_default().push(*t);
        }
        m.values_mut().for_each(|t| t.sort_by(f64::total_cmp));
        m
    };
    let (ga, gb) = (group(&a), group(&b));
    assert_eq!(a.len(), b.len(), "the same number of sounds: watch {} vs lazer autoplay {}", a.len(), b.len());
    assert!(a.len() > 500, "{} sounds", a.len());
    let mut worst = 0.0f64;
    for (k, ta) in &ga {
        let tb = gb.get(k).unwrap_or_else(|| panic!("{k} is made by watch mode only"));
        assert_eq!(ta.len(), tb.len(), "{k}");
        for (x, y) in ta.iter().zip(tb) {
            worst = worst.max((x - y).abs());
        }
    }
    assert!(worst <= 12.0, "the sounds come at the same times: worst difference {worst} ms");
    println!("watch mode: {} sounds, the same list as lazer's autoplay replay (worst time difference {worst:.1} ms)", a.len());
}
