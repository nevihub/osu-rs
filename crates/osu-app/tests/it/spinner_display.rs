//! The spinner's bonus counter and rpm number follow the judge: the bonus shown is what the judge's own bonus
//! ticks earned, and the rate is the one lazer's `SpinnerSpmCalculator` reads from the judged rotation.

use osu_app::autoplay;
use osu_app::input::{Judging, SpinnerLook};
use osu_app::offscreen::Replay;
use osu_app::play::PlayMode;
use osu_core::{load_playable, HitObjectKind, Mods};
use osu_judge::HitResult;
use std::sync::Arc;

fn map(name: &str, mods: &str) -> Arc<osu_core::PlayableBeatmap> {
    let p = crate::common::manifest_dir().join("../../reference/maps").join(name);
    let bytes = std::fs::read(&p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()));
    Arc::new(load_playable(&bytes, &Mods::from_codes(mods).unwrap()).unwrap())
}

/// The bonus score the judge's bonus ticks of spinner `i` have earned so far, and how many bonus ticks there are.
fn judged_bonus(play: &PlayMode, m: &osu_core::PlayableBeatmap, i: usize) -> (i32, usize) {
    let HitObjectKind::Spinner(sp) = &m.objects[i].kind else { unreachable!() };
    let mut score = 0;
    let mut total = 0;
    for (k, t) in sp.ticks.iter().enumerate() {
        if !t.bonus {
            continue;
        }
        total += 1;
        if let Some((HitResult::LargeBonus, _)) = play.judge().spinner_tick_result(i, k) {
            score += HitResult::LargeBonus.base_score() as i32;
        }
    }
    (score, total)
}

/// Plays lazer's auto player through `PlayMode` and checks, at every frame, the display numbers against the judge.
fn check(name: &str, mods: &str) {
    let m = map(name, mods);
    let spinners: Vec<usize> = (0..m.objects.len()).filter(|&i| m.objects[i].is_spinner()).collect();
    assert!(!spinners.is_empty());
    let mut play = PlayMode::new(Arc::clone(&m));
    let mut replay: Replay = autoplay::replay(&m);
    let end = m.objects.iter().map(|o| o.end_time).fold(0.0, f64::max) + 500.0;
    let mut max_seen = vec![0; m.objects.len()];
    let mut frames = 0;
    let mut spm_mid = Vec::new();
    let mut t = m.objects[spinners[0]].start_time - 1000.0;
    // Feed every pass the replay makes, then look at each frame time (the look is what the painter reads).
    while t <= end {
        while let Some(f) = replay.take_until(t) {
            play.frame(f.time, &Replay::input_of(&f));
        }
        for &i in &spinners {
            let look: SpinnerLook = play.spinner(i).expect("a spinner look");
            let (judged, _) = judged_bonus(&play, &m, i);
            let shown = look.bonus.map_or(0, |b| b.score);
            assert_eq!(shown, judged, "{name} spinner {i} at {t}: the counter shows the judge's bonus ticks");
            if let Some(b) = look.bonus {
                assert!(b.time_ms >= m.objects[i].start_time && b.time_ms <= m.objects[i].end_time + 20.0, "{name}: bonus time {}", b.time_ms);
            }
            max_seen[i] = max_seen[i].max(shown);
            let o = &m.objects[i];
            if t > o.start_time + 700.0 && t < o.end_time - 100.0 {
                spm_mid.push(look.spm);
            }
        }
        frames += 1;
        t += 1000.0 / 60.0;
    }
    assert!(frames > 100);
    // Some spinner of the map went past the bonus spin count and showed it, and a maxed one says so.
    assert!(spinners.iter().any(|&i| max_seen[i] > 0), "{name}: no bonus was shown at all");
    for &i in &spinners {
        let (judged, total) = judged_bonus(&play, &m, i);
        let look = play.spinner(i).unwrap();
        let HitObjectKind::Spinner(sp) = &m.objects[i].kind else { unreachable!() };
        let max_score = 50 * sp.maximum_bonus_spins;
        assert_eq!(judged, max_seen[i]);
        assert!(total as i32 <= sp.maximum_bonus_spins, "bonus ticks {total} vs maximum bonus spins");
        if let Some(b) = look.bonus {
            assert_eq!(b.max, b.score == max_score, "{name} spinner {i}");
        }
        println!("{name} spinner {i}: bonus ticks {total}, shown {judged}, maximum {max_score}, completed {}", look.completed_spins);
    }
    // lazer's auto player spins 0.05 rad/ms: 0.05 / tau * 60000 = 477.5 spins a minute (times the rate).
    let rate: f64 = if mods == "DT" { 1.5 } else { 1.0 };
    let want = 0.05 / std::f64::consts::TAU * 60_000.0 * rate;
    assert!(!spm_mid.is_empty());
    let lo = spm_mid.iter().cloned().fold(f64::MAX, f64::min);
    let hi = spm_mid.iter().cloned().fold(0.0, f64::max);
    println!("{name} {mods}: {frames} frames, rate mid-spin {lo:.1}..{hi:.1} (auto player: {want:.1})");
    assert!(lo > want * 0.85 && hi < want * 1.15, "{name}: rate {lo}..{hi} vs {want}");
}

#[test]
fn bonus_counter_follows_the_judges_bonus_ticks_spinner_heavy() {
    check("spinner_heavy.osu", "NM");
}

#[test]
fn bonus_counter_follows_the_judges_bonus_ticks_snd_spin() {
    check("snd_spin.osu", "NM");
}

/// `SpinnerRotationTracker.Rotation` and `SpinnerSpmCalculator` against the oracle: `ui-tree player` on `spinner_heavy.osu` with the auto
/// player (reference/golden/ui/spinner-argon.json, 4 ms steps). At each of its three snapshots (spinning at 119 spm while the rate climbs,
/// then 477) the golden has the tracker's `Rotation`, the Argon disc's tick ring (which reads the tracker before the tracker's own update of that
/// pass, so it shows the previous pass's value) and the SPM text (`Math.Truncate(SpinsPerMinute)`).
#[test]
fn spinner_rotation_and_spm_match_lazer() {
    let golden = crate::common::manifest_dir().join("../../reference/golden/ui/spinner-argon.json");
    if !golden.exists() {
        skipped!("reference/golden/ui/spinner-argon.json is missing");
        return;
    }
    let dump: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&golden).unwrap()).unwrap();
    let m = map("spinner_heavy.osu", "NM");
    let spinner = (0..m.objects.len()).find(|&i| m.objects[i].is_spinner() && (m.objects[i].start_time - 43497.0).abs() < 1.0).expect("the spinner at 43497");
    let mut play = PlayMode::new(Arc::clone(&m));
    let mut replay: Replay = autoplay::replay(&m);
    let mut t = 43000.0;
    for s in dump["snapshots"].as_array().unwrap() {
        let nodes = s["nodes"].as_array().unwrap();
        let at = s["gameplay_time"].as_f64().unwrap().round();
        let rotation_of = |ty: &str| nodes.iter().find(|n| n["type"] == ty).unwrap_or_else(|| panic!("no {ty} node"))["rotation"].as_f64().unwrap();
        let (ticks, tracker) = (rotation_of("ArgonSpinnerTicks"), rotation_of("SpinnerRotationTracker"));
        // the number above "SPINS PER MINUTE": its sibling in the same container
        let label = nodes.iter().find(|n| n["text"] == "SPINS PER MINUTE").expect("the spm label")["path"].as_str().unwrap().to_string();
        let number_path = format!("{}0", &label[..label.len() - 1]);
        let spm_text: f64 = nodes.iter().find(|n| n["path"] == number_path.as_str()).unwrap()["text"].as_str().unwrap().parse().unwrap();
        // the passes of the oracle's 4 ms host steps (the stepper adds one at each replay frame it meets)
        while t <= at {
            replay.advance(t, |f| {
                play.frame(f.time, &Replay::input_of(f));
            });
            t += 4.0;
        }
        let look = play.spinner(spinner).expect("look");
        let shown = f64::from(look.rotation).to_degrees();
        // the next pass shows the tracker's value of this one
        let mut next = None;
        while next.is_none() {
            replay.advance(t, |f| {
                play.frame(f.time, &Replay::input_of(f));
                next.get_or_insert(f64::from(play.spinner(spinner).unwrap().rotation).to_degrees());
            });
            t += 4.0;
        }
        println!("at {at}: ticks {shown:.3} want {ticks:.3}; tracker {:.3} want {tracker:.3}; spm {:.2} want text {spm_text}", next.unwrap(), look.spm);
        assert!((shown - ticks).abs() < 0.01, "at {at}: the disc's tick ring {shown} want {ticks}");
        assert!((next.unwrap() - tracker).abs() < 0.01, "at {at}: the tracker's rotation {} want {tracker}", next.unwrap());
        assert_eq!(look.spm.trunc(), spm_text, "at {at}: spins per minute {}", look.spm);
    }
}

/// A frame stall still updates the body and the rate sampler at each pass of FrameStabilityContainer.
/// Compare the whole look, including the one-pass delay and the frozen rate after the end.
#[test]
fn a_stalled_spinner_frame_matches_drawing_each_judge_pass() {
    use osu_app::input::InputFrame;
    use osu_core::Vec2;
    use osu_judge::Judge;

    let bytes = b"osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,8,0,3000\n";
    for mods in ["SO", "NM"] {
        let map = Arc::new(load_playable(bytes, &Mods::from_codes(mods).unwrap()).unwrap());
        let mut stalled = PlayMode::new(Arc::clone(&map));
        let mut stepped = PlayMode::new(Arc::clone(&map));
        let mut clock = Judge::new(map);
        let mut results = Vec::new();
        for time in [500.0, 997.0, 1050.0, 1180.0, 1180.0, 1190.0, 1410.0, 2110.0, 2988.0, 3090.0] {
            let (s, c) = (time as f32 * 0.01).sin_cos();
            let cursor = Vec2::new(256.0 + c * 80.0, 192.0 + s * 80.0);
            let input = InputFrame { cursor: [cursor.x, cursor.y], z: true, ..InputFrame::default() };
            clock.update_stepped_with(time, cursor, true, false, &mut results, |_, at, _| stepped.frame(at, &input));
            stalled.frame(time, &input);
            assert_eq!(stalled.spinner(0).unwrap(), stepped.spinner(0).unwrap(), "{mods} at {time}");
        }
    }
}

/// DrawableSpinner.CheckForResult waits for the start even when no turns are required.
#[test]
fn a_short_spinner_cannot_light_up_as_complete_during_preempt() {
    let bytes = b"osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nOverallDifficulty:5\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,8,0,1100\n";
    let map = Arc::new(load_playable(bytes, &Mods::none()).unwrap());
    let HitObjectKind::Spinner(s) = &map.objects[0].kind else { panic!("spinner") };
    assert_eq!(s.spins_required, 0);
    let mut play = PlayMode::new(map);
    for t in [500.0, 900.0, 999.0, 1000.0] {
        play.frame(t, &Default::default());
        assert_eq!(play.spinner(0).unwrap().completed_at, None, "body at {t}");
    }
    play.frame(1016.0, &Default::default());
    assert_eq!(play.spinner(0).unwrap().completed_at, Some(1016.0));
}
