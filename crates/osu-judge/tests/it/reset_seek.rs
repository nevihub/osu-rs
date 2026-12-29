//! A reused judge should look like a fresh one even when a seek or retry
//! only visits the prefix of the map that has spawned.

use osu_core::{load_playable, HitObjectKind, Mods, PlayableBeatmap, Vec2};
use osu_judge::Judge;
use std::sync::Arc;

const MIXED: &str = "100,192,1000,1,0\n100,192,2000,2,0,L|240:192,1,140\n400,192,2300,1,0\n256,192,4000,12,0,6000\n256,192,6500,1,0\n400,192,7000,1,0\n100,192,7000,1,0";

fn mixed_map() -> PlayableBeatmap {
    let text = format!("osu file format v14\n[Difficulty]\nApproachRate:9\nSliderMultiplier:1.4\nSliderTickRate:1\n\
        [TimingPoints]\n0,600,4,2,0,100,1,0\n[HitObjects]\n{MIXED}\n");
    load_playable(text.as_bytes(), &Mods::default()).unwrap()
}

fn assert_same_state(a: &Judge, b: &Judge, time: f64) {
    assert_eq!(a.now(), b.now(), "{time}: now");
    assert_eq!(a.rate(), b.rate(), "{time}: rate");
    assert_eq!(a.cursor(), b.cursor(), "{time}: cursor");
    assert_eq!(a.pressed_buttons(), b.pressed_buttons(), "{time}: pressed");
    assert_eq!(a.blocked_presses(), b.blocked_presses(), "{time}: blocked presses");
    assert_eq!(a.all_judged(), b.all_judged(), "{time}: all_judged");
    assert_eq!(a.health(), b.health(), "{time}: health");
    assert_eq!(a.score(), b.score(), "{time}: score");
    assert_eq!(a.would_have_failed(), b.would_have_failed(), "{time}: would_have_failed");
    assert_eq!(a.is_failed(), b.is_failed(), "{time}: failed");
    assert_eq!(a.extra_lives_left(), b.extra_lives_left(), "{time}: extra lives");

    for (i, o) in a.map().objects.iter().enumerate() {
        let (nested, ticks) = match &o.kind {
            HitObjectKind::Slider(s) => (s.nested.len(), 0),
            HitObjectKind::Spinner(s) => (0, s.ticks.len()),
            HitObjectKind::Circle => (0, 0),
        };
        assert_eq!(a.object_result(i), b.object_result(i), "{time}: object {i} result");
        assert_eq!(a.is_skipped(i), b.is_skipped(i), "{time}: object {i} skipped");
        assert_eq!(a.is_alive(i), b.is_alive(i), "{time}: object {i} alive");
        assert_eq!(a.holds_drawable(i), b.holds_drawable(i), "{time}: object {i} holds drawable");
        assert_eq!(a.slider_tracking(i), b.slider_tracking(i), "{time}: object {i} tracking");
        assert_eq!(a.spinner_view(i), b.spinner_view(i), "{time}: object {i} spinner view");
        for k in 0..nested {
            assert_eq!(a.slider_nested_result(i, k), b.slider_nested_result(i, k), "{time}: object {i} nested {k}");
        }
        for k in 0..ticks {
            assert_eq!(a.spinner_tick_result(i, k), b.spinner_tick_result(i, k), "{time}: object {i} tick {k}");
        }
    }
}

#[test]
fn a_partial_play_and_repeated_seeks_leave_no_stale_results() {
    let map = Arc::new(mixed_map());
    let mut reused = Judge::new(Arc::clone(&map));
    // Stop on an active slider, in a spinner, and after the last object.
    for stop in [2200, 5100, 8000] {
        let mut fresh = Judge::new(Arc::clone(&map));
        reused.reset();
        assert_same_state(&reused, &fresh, 0.0);
        for t in (0..=stop).step_by(20) {
            let cursor = Vec2::new(if t < 4000 { 100.0 } else { 256.0 }, 192.0);
            let down = t == 1000 || (2000..=2580).contains(&t) || (4000..=6000).contains(&t);
            let (mut got, mut want) = (Vec::new(), Vec::new());
            reused.update(t as f64, cursor, down, false, &mut got);
            fresh.update(t as f64, cursor, down, false, &mut want);
            assert_eq!(got, want, "judgements at {t}");
            assert_same_state(&reused, &fresh, t as f64);
        }
        if stop == 2200 {
            assert!(reused.slider_nested_result(1, 0).is_some());
        }
        for target in [1000.0, 1000.1, 2300.0, 3999.9, 4000.0, 6000.0, 7000.0, 70_000.0, 0.0, 1000.0] {
            reused.seek(target);
            let mut fresh = Judge::new(Arc::clone(&map));
            fresh.seek(target);
            assert_same_state(&reused, &fresh, target);
            for (i, o) in map.objects.iter().enumerate() {
                assert_eq!(reused.is_skipped(i), o.start_time < target, "seek {target} object {i}");
            }
        }
    }
}

#[test]
fn unsorted_skips_outside_the_spawned_prefix_are_reset_too() {
    let mut map = mixed_map();
    map.objects.reverse();
    let mut judge = Judge::new(Arc::new(map));
    for t in [1500.0, 2300.0, 7000.0, 1000.1, f64::INFINITY, f64::NAN] {
        judge.seek(t);
        for (i, o) in judge.map().objects.iter().enumerate() {
            assert_eq!(judge.is_skipped(i), o.start_time < t, "seek {t} object {i}");
        }
        judge.reset();
        assert!((0..judge.map().objects.len()).all(|i| !judge.is_skipped(i) && !judge.is_alive(i)));
    }
}
