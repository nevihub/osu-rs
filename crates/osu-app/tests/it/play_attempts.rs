//! A quick retry starts a new attempt: its replay holds only that attempt, and the results' life graph reads the health as it moved.

use crate::common::map_bytes;
use osu_app::input::{InputFrame, Judging};
use osu_app::play::PlayMode;
use osu_core::{load_playable, Mods};
use std::sync::Arc;

fn play() -> PlayMode {
    let map = Arc::new(load_playable(&map_bytes("linear"), &Mods::default()).unwrap());
    PlayMode::new(map)
}

fn at(x: f32) -> InputFrame {
    InputFrame { cursor: [x, 100.0], mouse_seen: true, z: false, x: false, mouse_left: false, mouse_right: false }
}

fn feed(play: &mut PlayMode, from: f64, to: f64, x: f32) {
    let mut t = from;
    while t <= to {
        play.frame(t, &at(x));
        t += 8.0;
    }
}

#[test]
fn an_instant_restart_records_only_the_new_attempt() {
    let mut p = play();
    feed(&mut p, 0.0, 60_000.0, 100.0);
    let first = p.recorded_frames().unwrap();
    assert!(first.iter().any(|f| f.time > 20_000.0), "attempt 1 reached 60 s");
    p.reset();
    feed(&mut p, 0.0, 20_000.0, 300.0);
    let second = p.recorded_frames().unwrap();
    assert!(second.len() > 100, "attempt 2 was recorded from its start: {} frames", second.len());
    assert!(second[0].time <= 8.0, "starts at attempt 2's start, not {}", second[0].time);
    assert!(second.iter().all(|f| f.x == 300.0 && f.time <= 20_000.0), "no frame of attempt 1 is left");
}

#[test]
fn the_life_graph_reads_the_health_as_it_moved() {
    let mut p = play();
    let end = {
        // play without touching anything: every object is missed, so the health only goes down
        feed(&mut p, 0.0, 60_000.0, 100.0);
        p.snapshot().unwrap().span_ms.1
    };
    let curve: Vec<f64> = (0..200).map(|i| p.stats(end * f64::from(i) / 199.0).health).collect();
    assert!(curve[0] > 0.99, "starts full: {curve:?}");
    assert!(curve.windows(2).all(|w| w[1] <= w[0] + 1e-9), "never rises without a hit");
    assert!(curve[199] < 0.01, "every object missed, so the health ran out");
    let steps = curve.windows(2).filter(|w| (w[0] - w[1]).abs() > 1e-6).count();
    assert!(steps >= 2, "the curve falls over time, not in one jump to the final value: {curve:?}");
    // a restart forgets it
    p.reset();
    feed(&mut p, 0.0, 1_000.0, 100.0);
    assert!(p.stats(500.0).health > 0.99);
}
