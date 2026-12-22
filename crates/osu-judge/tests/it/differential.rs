//! Host pacing, practice resets and replay scrubbing against independent reference paths.
use super::*;
use osu_core::Vec2;
use osu_judge::{Judge, ReplayStepper};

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
