//! A long frame (a 2 s stall in the middle of a replay) must not skip notes, and the play speed must reach the judge.

use osu_app::input::{InputFrame, Judging};
use osu_app::play::PlayMode;
use osu_app::practice;
use osu_core::{load_playable, Mods};
use osu_judge::golden::{parse_frames, parse_judge};
use osu_judge::replay_inputs_at;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("repo root")
}

fn read_json(p: &Path) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

fn load() -> (Arc<osu_core::PlayableBeatmap>, Vec<osu_judge::ReplayFrame>) {
    let g = root().join("reference/golden");
    let judge_file = parse_judge(&read_json(&g.join("catmull.NM.mixed.judge.json"))).unwrap();
    let frames = parse_frames(&read_json(&g.join("catmull.NM.mixed.frames.json"))).unwrap().frames;
    let bytes = std::fs::read(root().join("reference/maps/catmull.osu")).unwrap();
    let map = Arc::new(load_playable(&bytes, &Mods::from_codes(&judge_file.mods).unwrap()).unwrap());
    (map, frames)
}

/// Frame times 16 ms apart from `from` to `to`, except one jump of 2 s after `stall_at`.
fn times(from: f64, to: f64, stall_at: f64) -> Vec<f64> {
    let mut t = from;
    let mut v = Vec::new();
    let mut stalled = false;
    while t < to {
        v.push(t);
        t += if !stalled && t >= stall_at { stalled = true; 2000.0 } else { 16.0 };
    }
    v.push(to);
    v
}

fn feed(play: &mut PlayMode, passes: &[f64], frames: &[osu_judge::ReplayFrame]) {
    for f in replay_inputs_at(frames, passes) {
        let input = InputFrame { cursor: [f.x, f.y], mouse_seen: true, z: f.left, x: f.right, mouse_left: false, mouse_right: false };
        play.frame(f.time, &input);
    }
}

#[test]
fn a_two_second_stall_skips_no_object() {
    let (map, frames) = load();
    let end = map.objects.iter().map(|o| o.end_time).fold(0.0, f64::max);
    let first = map.objects[0].start_time;
    let mid = (first + end) / 2.0;
    let passes = times(first - 3000.0, end + 1000.0, mid);
    assert!(passes.windows(2).any(|w| w[1] - w[0] > 1999.0), "the stall is in the frame list");
    let mut play = PlayMode::new(Arc::clone(&map));
    feed(&mut play, &passes, &frames);
    for (i, o) in map.objects.iter().enumerate() {
        assert!(play.result(i).is_some(), "object {i} at {} ms has no result", o.start_time);
    }
    assert!(play.judge().all_judged(), "the judge says all judged");
    assert!(play.summary().is_some(), "the run ends with the result panel");
    println!("{} objects, all with one result, stall at {mid:.0} ms", map.objects.len());
}

#[test]
fn speed_reaches_the_judge_and_the_unstable_rate() {
    let (map, frames) = load();
    let end = map.objects.iter().map(|o| o.end_time).fold(0.0, f64::max);
    let passes = times(map.objects[0].start_time - 3000.0, end + 1000.0, f64::INFINITY);

    let mut a = PlayMode::new(Arc::clone(&map));
    a.set_rate(1.0);
    feed(&mut a, &passes, &frames);
    let mut b = PlayMode::new(Arc::clone(&map));
    b.set_rate(1.5);
    assert_eq!(b.judge().rate(), 1.5, "set_rate reaches the judge");
    feed(&mut b, &passes, &frames);
    // The same input gives the same offsets in map time; lazer divides each by its own gameplay rate.
    let (ua, ub) = (a.summary().unwrap().unstable_rate.unwrap(), b.summary().unwrap().unstable_rate.unwrap());
    assert!((ua / 1.5 - ub).abs() < 1e-9, "UR {ua} / 1.5 vs {ub}");
    assert_eq!(a.summary().unwrap().mean_error_ms, b.summary().unwrap().mean_error_ms, "the mean error is not divided");

    // The rate survives a reset, a change mid-play reaches the judge, and a rebuilt play takes it too.
    b.reset();
    assert_eq!(b.judge().rate(), 1.5);
    b.set_rate(0.75);
    assert_eq!(b.judge().rate(), 0.75);
    let p = practice::fresh_play(Arc::clone(&map), None, 0.0, 0.8, false, Default::default(), None);
    assert_eq!(p.judge().rate(), 0.8);
}
