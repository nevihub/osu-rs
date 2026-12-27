//! Host pacing, practice resets and replay scrubbing against independent reference paths.
use super::*;
use osu_core::Vec2;
use osu_judge::{Judge, ReplayStepper};

/// lazer: OsuFramedReplayInputHandler.CollectReplayInputs, SliderInputManager.Update.
/// The oracle captures the unscaled f32 cursor, the two gameplay actions and sorted tracked slider indices.
pub(super) fn input_difference(
    row: &serde_json::Value, f: &osu_judge::ReplayFrame, tracked: impl Iterator<Item = usize> + Clone,
) -> Option<String> {
    let Some(row) = row.as_array().filter(|v| v.len() >= 3) else {
        return Some("invalid input sample".into());
    };
    let cursor = [row[0].as_f64().map(|v| v as f32), row[1].as_f64().map(|v| v as f32)];
    if cursor != [Some(f.x), Some(f.y)] {
        return Some(format!("cursor: lazer [{}, {}], ours [{}, {}]", row[0], row[1], f.x, f.y));
    }
    let buttons = u64::from(f.left) | (u64::from(f.right) << 1);
    if row[2].as_u64() != Some(buttons) {
        return Some(format!("buttons: lazer {}, ours {buttons}", row[2]));
    }
    if !row[3..].iter().map(|v| v.as_u64()).eq(tracked.clone().map(|i| Some(i as u64))) {
        let actual: Vec<_> = tracked.collect();
        return Some(format!("slider tracking: lazer {:?}, ours {actual:?}", &row[3..]));
    }
    None
}

#[test]
fn input_probe_rejects_missing_samples_and_identifies_the_first_difference() {
    use serde_json::json;
    let frame = osu_judge::ReplayFrame { time: 1100.0, x: 123.5, y: 192.0, left: false, right: true };
    let difference = |row| input_difference(&row, &frame, [1, 4].into_iter());
    assert_eq!(difference(json!([123.5, 192, 2, 1, 4])), None);
    for (sample, expected) in [
        (json!(null), "invalid"),
        (json!([123.5, 192]), "invalid"),
        (json!([123.50001, 192, 1, 1]), "cursor"),
        (json!([123.5, 192, 1, 1]), "buttons"),
        (json!([123.5, 192, 2, 1]), "slider tracking"),
        (json!([123.5, 192, 2, 1, 4, 5]), "slider tracking"),
    ] {
        assert!(difference(sample).unwrap().starts_with(expected));
    }
}

#[test]
fn timestamped_taps_survive_host_stalls_and_batched_releases() {
    let mut text = String::from("osu file format v14\n[General]\nMode:0\n[Difficulty]\nOverallDifficulty:5\nCircleSize:4\nApproachRate:9\nHPDrainRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,500,4,2,0,100,1,0\n[HitObjects]\n");
    let mut events = Vec::new();
    for i in 0..32 {
        let time = 2000 + 500 * i;
        writeln!(text, "256,192,{time},1,0").unwrap();
        let edge = [49.5_f64, 99.5, 149.5][i % 3];
        let at = time as f64 + if i % 2 == 0 { edge } else { -edge };
        let press = [at.next_down(), at, at.next_up(), time as f64][i % 4];
        events.extend([(press, true), (press + 0.125, false)]);
    }
    let map = Arc::new(load_playable(text.as_bytes(), &Mods::default()).unwrap());
    let run = |fps: usize| {
        let mut judge = Judge::new(map.clone());
        let mut out = Vec::new();
        let mut pending = events.iter().copied().peekable();
        let mut held = false;
        let mut now = 0.0;
        let mut tick = 0;
        let pos = Vec2::new(256.0, 192.0);
        while now < 18500.0 {
            now += match fps {
                0 => 18500.0,
                1 => [1.7, 50.0, 200.0, 9.1, 100.0, 3.0][tick % 6],
                _ => 1000.0 / fps as f64,
            };
            tick += 1;
            while let Some((t, down)) = pending.next_if(|e| e.0 <= now) {
                // Mirror TimedInput's pre-press catch-up using the previous buttons.
                judge.update_stepped(t, pos, held, false, &mut out);
                judge.update(t, pos, down, false, &mut out);
                held = down;
            }
            judge.update_stepped(now, pos, held, false, &mut out);
        }
        assert_eq!(out.len(), 32);
        out.into_iter().map(|j| (j.index, j.result, j.time_offset, j.total_score)).collect::<Vec<_>>()
    };
    let event_only = run(0);
    for fps in [30, 60, 144, 240, 360, 1000, 1] {
        assert_eq!(run(fps), event_only, "host schedule {fps}");
    }
}

#[test]
fn looping_scrubbing_and_restart_match_fresh_state() {
    let root = repo_root();
    let cases = find_cases(&root.join("reference/golden"));
    for name in ["repeat_sliders.NM.sliders.judge.json", "catmull.NM.mixed.judge.json", "spinner_heavy.NM.mixed.judge.json"] {
        let case = cases.iter().find(|c| c.name == name).unwrap();
        let Loaded { map, frames, .. } = load_case(&root, case).unwrap();
        let first = map.objects[0].start_time;
        let start = first - 2000.0;
        let mut reused = Judge::new(map.clone());
        let mut cursor = ReplayStepper::new(&frames, start);
        for (index, rate) in [(0, 1.0), (3, 1.5), (3, 1.5), (1, 0.75), (0, 1.0)] {
            let mut fresh = Judge::new(map.clone());
            let mut reference = ReplayStepper::new(&frames, start);
            let a = if index == 0 { start } else { map.objects[index].start_time };
            reused.set_rate(rate);
            fresh.set_rate(rate);
            if index == 0 {
                reused.reset();
                cursor = ReplayStepper::new(&frames, start);
            } else {
                reused.seek(a);
                fresh.seek(a);
                cursor.seek(a);
                reference.seek(a);
            }
            let mut actual = Vec::new();
            let mut expected = Vec::new();
            for tick in 0..500 {
                let time = a + tick as f64 * 16.0 * rate;
                cursor.step(time, |f| reused.update(f.time, Vec2::new(f.x, f.y), f.left, f.right, &mut actual));
                reference.step(time, |f| fresh.update(f.time, Vec2::new(f.x, f.y), f.left, f.right, &mut expected));
                assert_eq!(actual, expected, "{name} {a} {time}");
                assert_eq!(reused.health(), fresh.health());
                assert_eq!(reused.score(), fresh.score());
                assert_eq!(reused.all_judged(), fresh.all_judged());
            }
            assert!(!actual.is_empty(), "{name} at {a}");
        }
    }
}
