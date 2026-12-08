//! Presses made during a stall are judged at the moment they happened.
//!
//! The raw input thread stamps each event; the game thread turns the stamps into map time and gives the events to
//! `Feeder` between its frame passes. Here the events are made up (no real input) and the frame loop stalls for
//! 400 ms with two presses inside it: each must be judged at its own time, so its offset is the press time minus
//! the note time. The same presses stamped at the end of the stall (what the app did before) all miss.

use osu_app::input::{InputFrame, Judging};
use osu_app::play::PlayMode;
use osu_app::skin::Judgement as Mark;
use osu_app::timed::{Button, Feeder, InputKind, TimedInput};
use osu_core::{load_playable, Mods};
use std::path::Path;
use std::sync::Arc;

fn map() -> Arc<osu_core::PlayableBeatmap> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/maps/catmull.osu");
    Arc::new(load_playable(&std::fs::read(p).unwrap(), &Mods::none()).unwrap())
}

fn ev(time_ms: f64, kind: InputKind) -> TimedInput {
    TimedInput { time_ms, kind, stamp_qpc: 0 }
}

fn btn(time_ms: f64, button: Button, down: bool) -> TimedInput {
    ev(time_ms, InputKind::Button { button, down })
}

fn mv(time_ms: f64, x: f32, y: f32) -> TimedInput {
    ev(time_ms, InputKind::Move { cursor: [x, y] })
}

/// Frames 16 ms apart from `from` to `to` (inclusive of the last step that stays <= `to`).
fn frames(feeder: &mut Feeder, play: &mut PlayMode, input: &InputFrame, from: f64, to: f64) {
    let mut t = from;
    while t <= to {
        feeder.frame(play, input, t);
        t += 16.0;
    }
}

#[test]
fn presses_in_a_stall_are_judged_at_their_own_times() {
    let map = map();
    // Circles 2 and 3 of catmull: (384, 160) at 7198 ms and (384, 224) at 7398 ms.
    let (a, b) = (&map.objects[2], &map.objects[3]);
    assert_eq!((a.start_time, b.start_time), (7198.0, 7398.0));
    let (off_a, off_b) = (-23.5, 17.25);
    let events = [
        mv(7100.0, a.position.x, a.position.y),
        btn(a.start_time + off_a, Button::Z, true),
        btn(a.start_time + off_a + 25.0, Button::Z, false),
        mv(7300.0, b.position.x, b.position.y),
        btn(b.start_time + off_b, Button::X, true),
        btn(b.start_time + off_b + 25.0, Button::X, false),
    ];

    let mut play = PlayMode::new(Arc::clone(&map));
    let mut feeder = Feeder::new();
    let mut input = InputFrame::default();
    // Frames up to 7098 ms, then nothing for 400 ms (the stall), then frames go on.
    frames(&mut feeder, &mut play, &input, 5000.0, 7098.0);
    let mut applied = Vec::new();
    feeder.run(&mut play, &mut input, &events, true, |_, _, e, t| applied.push((e.time_ms, t)));
    assert!(applied.iter().all(|(want, used)| want == used), "no event is judged at another time: {applied:?}");
    assert!(feeder.fed_to() > 7430.0);
    frames(&mut feeder, &mut play, &input, 7498.0, 8200.0);

    for (i, off) in [(2usize, off_a), (3usize, off_b)] {
        let r = play.result(i).unwrap_or_else(|| panic!("object {i} has no result"));
        assert!(matches!(r.kind, Mark::Great | Mark::Ok), "object {i} was {:?}", r.kind);
        let got = r.time_ms - map.objects[i].start_time;
        assert!((got - off).abs() < 1e-9, "object {i}: offset {got} ms, press was {off} ms from the note");
    }
    println!("stall 400 ms: offsets -23.5 and +17.25 ms judged exactly");
}

#[test]
fn the_old_way_loses_presses_made_in_a_stall() {
    let map = map();
    let (a, b) = (&map.objects[2], &map.objects[3]);
    let mut play = PlayMode::new(Arc::clone(&map));
    let mut feeder = Feeder::new();
    let mut input = InputFrame::default();
    frames(&mut feeder, &mut play, &input, 5000.0, 7098.0);
    // Before: both presses were stamped when the frame after the stall handled them, and the input state had
    // already moved on (the first press had come and gone).
    input.cursor = [b.position.x, b.position.y];
    input.mouse_seen = true;
    input.x = true;
    let _ = a;
    frames(&mut feeder, &mut play, &input, 7498.0, 8200.0);
    for i in [2usize, 3] {
        let r = play.result(i).expect("a result");
        assert!(matches!(r.kind, Mark::Miss), "object {i} should be a miss, was {:?}", r.kind);
    }
}

#[test]
fn a_burst_of_moves_keeps_the_first_and_the_last_position() {
    let map = map();
    let mut play = PlayMode::new(Arc::clone(&map));
    let mut feeder = Feeder::new();
    let mut input = InputFrame::default();
    // 1000 moves 0.125 ms apart: about 125 ms of an 8 kHz mouse.
    let events: Vec<TimedInput> = (0..1000).map(|k| mv(5000.0 + k as f64 * 0.125, k as f32 * 0.1, 50.0)).collect();
    let mut n = 0;
    feeder.run(&mut play, &mut input, &events, true, |_, _, _, _| n += 1);
    assert!(n > 100 && n < 400, "merged to about one per 0.5 ms, got {n}");
    assert_eq!(input.cursor, [99.9, 50.0], "the last position is kept");
}

#[test]
fn a_live_play_without_input_keeps_the_cursor_still_and_misses() {
    let map = map();
    let mut play = PlayMode::new(Arc::clone(&map));
    let mut feeder = Feeder::new();
    let mut input = InputFrame::default();
    assert!(!input.mouse_seen);
    // The app seeds the pointer's position before the first pass of a live play.
    input.seed_pointer([100.0, 120.0]);
    frames(&mut feeder, &mut play, &input, 0.0, 12_000.0);
    assert_eq!((input.cursor, input.mouse_seen), ([100.0, 120.0], true), "no input: the cursor stays at the pointer");
    // A later seed never moves it; the objects are missed, none hit.
    input.seed_pointer([5.0, 5.0]);
    assert_eq!(input.cursor, [100.0, 120.0]);
    let judged: Vec<_> = (0..map.objects.len()).filter(|&i| map.objects[i].start_time < 11_000.0).filter_map(|i| play.result(i)).collect();
    assert!(judged.len() >= 3, "objects were judged");
    assert!(judged.iter().all(|r| matches!(r.kind, Mark::Miss)), "all misses");
}

#[test]
fn an_event_that_arrives_late_is_judged_at_the_time_the_judge_reached() {
    let map = map();
    let mut play = PlayMode::new(Arc::clone(&map));
    let mut feeder = Feeder::new();
    let mut input = InputFrame::default();
    feeder.frame(&mut play, &input, 6000.0);
    let t = feeder.event(&mut play, &mut input, &btn(5999.9, Button::Z, true), true).unwrap();
    assert_eq!(t, 6000.0);
    // Mouse buttons are ignored when they are switched off.
    assert!(feeder.event(&mut play, &mut input, &btn(6001.0, Button::MouseLeft, true), false).is_none());
    assert!(!input.mouse_left);
}
