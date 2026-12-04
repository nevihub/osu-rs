//! The app's judging wrapper (`PlayMode`) must not change what `osu_judge::Judge` decides.
//!
//! Each case replays a golden frames file the way `osu-judge`'s own golden test does (updating at the recorded
//! `passes`), but through `PlayMode` and the app's `InputFrame`, and checks the final combo, maximum combo and
//! accuracy against the oracle's judge file. It also checks what the wrapper records for the screen: the counts
//! of the results it handed out, and the hit error list.

use osu_app::input::{HitErrorMark, HitSound, InputFrame, Judging};
use osu_app::play::PlayMode;
use osu_core::{load_playable, HitObjectKind, Mods};
use osu_judge::golden::{parse_frames, parse_judge};
use osu_judge::{replay_inputs_at, HitResult};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("repo root")
}

fn read_json(p: &Path) -> serde_json::Value {
    let text = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// Replays `<map>.<mods>.<profile>` through `PlayMode`; returns the number of cases checked (1).
fn check(map_name: &str, mods: &str, profile: &str) {
    let golden = root().join("reference/golden");
    let judge_file = parse_judge(&read_json(&golden.join(format!("{map_name}.{mods}.{profile}.judge.json")))).unwrap();
    let frames_path = if profile == "auto" {
        golden.join(format!("{map_name}.{mods}.autoplay.json"))
    } else {
        golden.join(format!("{map_name}.{mods}.{profile}.frames.json"))
    };
    let frames = parse_frames(&read_json(&frames_path)).unwrap().frames;
    let passes = judge_file.passes.clone().expect("the judge file records its passes");
    let bytes = std::fs::read(root().join("reference/maps").join(format!("{map_name}.osu"))).unwrap();
    let map = Arc::new(load_playable(&bytes, &Mods::from_codes(&judge_file.mods).unwrap()).unwrap());

    let mut play = PlayMode::new(Arc::clone(&map));
    let mut sounds: Vec<HitSound> = Vec::new();
    for f in replay_inputs_at(&frames, &passes) {
        // The replay's left and right buttons are Z and X.
        let input = InputFrame { cursor: [f.x, f.y], mouse_seen: true, z: f.left, x: f.right, mouse_left: false, mouse_right: false };
        play.frame(f.time, &input);
        play.take_hit_sounds(&mut sounds);
    }

    let case = format!("{map_name}.{mods}.{profile}");

    // One sound per hit: slider ticks make the tick sound; circles, heads, repeats and tails the normal one.
    let (mut want_normal, mut want_tick) = (0, 0);
    for j in judge_file.judgements.iter().filter(|j| j.result.is_hit()) {
        match (j.nested, &map.objects[j.index].kind) {
            (None, HitObjectKind::Circle) => want_normal += 1,
            (Some(osu_judge::NestedKind::Head | osu_judge::NestedKind::Repeat | osu_judge::NestedKind::Tail), _) => want_normal += 1,
            (Some(osu_judge::NestedKind::Tick), _) => want_tick += 1,
            _ => {}
        }
    }
    let got_normal = sounds.iter().filter(|s| **s == HitSound::Normal).count();
    let got_tick = sounds.iter().filter(|s| **s == HitSound::SliderTick).count();
    assert_eq!((got_normal, got_tick), (want_normal, want_tick), "{case}: hit sounds (normal, tick)");
    let stats = play.stats(f64::INFINITY);
    assert_eq!(stats.combo, judge_file.combo, "{case}: final combo");
    assert_eq!(stats.max_combo, judge_file.max_combo, "{case}: max combo");
    assert!((stats.accuracy - judge_file.accuracy).abs() < 1e-9, "{case}: accuracy {} vs {}", stats.accuracy, judge_file.accuracy);

    // What the screen is given: one result per circle, slider head and spinner, with the oracle's verdict.
    let mut by_result = [0u32; 4];
    for j in judge_file.judgements.iter().filter(|j| j.nested.is_none() || j.nested == Some(osu_judge::NestedKind::Head)) {
        if matches!(map.objects[j.index].kind, HitObjectKind::Slider(_)) && j.nested.is_none() {
            continue;
        }
        by_result[match j.result {
            HitResult::Great => 0,
            HitResult::Ok => 1,
            HitResult::Meh => 2,
            _ => 3,
        }] += 1;
    }
    let mut ours = [0u32; 4];
    for (i, o) in map.objects.iter().enumerate() {
        let r = play.result(i).unwrap_or_else(|| panic!("{case}: object {i} ({:?}) has no result", o.start_time));
        assert!(!r.skipped);
        ours[match r.kind {
            osu_app::skin::Judgement::Great => 0,
            osu_app::skin::Judgement::Ok => 1,
            osu_app::skin::Judgement::Meh => 2,
            osu_app::skin::Judgement::Miss => 3,
        }] += 1;
    }
    assert_eq!(ours, by_result, "{case}: results shown per kind (great, ok, meh, miss)");

    let summary = play.summary().unwrap_or_else(|| panic!("{case}: no summary after the last pass"));
    assert_eq!(summary.max_combo, judge_file.max_combo);
    // Spinners have no timing error; every other hit (circle, slider head) puts a mark on the error bar.
    let hits = judge_file
        .judgements
        .iter()
        .filter(|j| (j.nested.is_none() && matches!(map.objects[j.index].kind, HitObjectKind::Circle)) || j.nested == Some(osu_judge::NestedKind::Head))
        .filter(|j| j.result.is_hit())
        .count();
    let mut marks: Vec<HitErrorMark> = Vec::new();
    play.hit_errors(f64::INFINITY.min(1e12), 1e12, &mut marks);
    assert_eq!(marks.len(), hits, "{case}: one hit error mark per hit");
    println!("{case}: combo {} max {} accuracy {:.6} ({} objects, {} marks) matches the oracle", stats.combo, stats.max_combo, stats.accuracy, map.objects.len(), marks.len());
}

#[test]
fn stacks_timing() {
    check("stacks", "NM", "timing");
}

#[test]
fn catmull_aim() {
    check("catmull", "NM", "aim");
}

#[test]
fn catmull_sliders() {
    check("catmull", "NM", "sliders");
}

#[test]
fn catmull_spinners() {
    check("catmull", "NM", "spinners");
}

#[test]
fn catmull_mixed() {
    check("catmull", "NM", "mixed");
}

#[test]
fn long_hard_autoplay() {
    check("long_hard", "NM", "auto");
}
