//! High-rate input flood: the same scripted play fed at 1, 4 and 8 moves per ms, in the two shapes the app
//! feeds it — batched per frame (Windows raw drain) and one event at a time (winit `CursorMoved` route).
//! Assertions: button order/times delivered intact, circle/head judging identical across rates, an absolute
//! jump straight onto a note still hits. Per-frame feeder times are printed (`--nocapture`) for the report.

use osu_app::input::{InputFrame, Judging};
use osu_app::play::PlayMode;
use osu_app::timed::{Button, Feeder, InputKind, TimedInput};
use osu_core::{load_playable, HitObjectKind, Mods, PlayableBeatmap};
use std::sync::Arc;
use std::time::Instant;

fn load(name: &str) -> Arc<PlayableBeatmap> {
    let p = crate::common::root().join("reference/maps").join(format!("{name}.osu"));
    Arc::new(load_playable(&std::fs::read(p).unwrap(), &Mods::none()).unwrap())
}

fn arr(v: osu_core::Vec2) -> [f32; 2] { [v.x, v.y] }

fn ev(t: f64, kind: InputKind) -> TimedInput {
    TimedInput { time_ms: t, kind, stamp_qpc: 0 }
}

/// Cursor on the polyline through the objects' stacked positions at their start times.
fn pos_at(map: &PlayableBeatmap, t: f64) -> [f32; 2] {
    let objs = &map.objects;
    if t <= objs[0].start_time {
        return arr(objs[0].stacked_position());
    }
    let i = objs.partition_point(|o| o.start_time <= t);
    if i >= objs.len() {
        return arr(objs[objs.len() - 1].stacked_position());
    }
    if i == 0 {
        return arr(objs[0].stacked_position());
    }
    let (a, b) = (&objs[i - 1], &objs[i]);
    let span = b.start_time - a.start_time;
    let k = if span > 0.0 { ((t - a.start_time) / span) as f32 } else { 0.0 };
    let (pa, pb) = (arr(a.stacked_position()), arr(b.stacked_position()));
    [pa[0] + (pb[0] - pa[0]) * k, pa[1] + (pb[1] - pa[1]) * k]
}

/// Moves every `step_ms` over `[t0, t1]` plus a press/release pair (alternating Z/X) on every circle/head
/// in the window, a move at the note's own position first. Zero-order-hold of the 1 kHz path would coincide;
/// here `pos_at` of the same `t` is exact at every rate's shared instants.
fn script(map: &PlayableBeatmap, t0: f64, t1: f64, step_ms: f64) -> Vec<TimedInput> {
    let mut out = Vec::new();
    let mut t = t0;
    while t <= t1 {
        out.push(ev(t, InputKind::Move { cursor: pos_at(map, t) }));
        t += step_ms;
    }
    let clicks: Vec<usize> = map.objects.iter().enumerate()
        .filter(|(_, o)| o.start_time >= t0 && o.start_time <= t1 && matches!(o.kind, HitObjectKind::Circle | HitObjectKind::Slider(_)))
        .map(|(i, _)| i).collect();
    for (n, &i) in clicks.iter().enumerate() {
        let o = &map.objects[i];
        let btn = if n % 2 == 0 { Button::Z } else { Button::X };
        out.push(ev(o.start_time, InputKind::Move { cursor: arr(o.stacked_position()) }));
        out.push(ev(o.start_time, InputKind::Button { button: btn, down: true }));
        out.push(ev(o.start_time + 20.0, InputKind::Button { button: btn, down: false }));
    }
    out.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms).then_with(|| rank(a).cmp(&rank(b))));
    out
}

fn rank(e: &TimedInput) -> u8 {
    if matches!(e.kind, InputKind::Move { .. }) { 0 } else { 1 }
}

struct Outcome {
    frame_ms: Vec<f64>,
    buttons: Vec<(f64, Button, bool)>,
    moves_delivered: usize,
    clicks: Vec<(usize, String, u64)>,
}

fn run(map: &Arc<PlayableBeatmap>, events: &[TimedInput], t0: f64, t1: f64, single: bool) -> Outcome {
    let mut play = PlayMode::new(Arc::clone(map));
    let (mut feeder, mut input) = (Feeder::new(), InputFrame::default());
    let (mut frame_ms, mut buttons) = (Vec::new(), Vec::new());
    let mut moves_delivered = 0usize;
    let mut next = 0usize;
    let mut ft = t0 - 500.0;
    while ft <= t1 + 1500.0 {
        let upto = events[next..].partition_point(|e| e.time_ms <= ft) + next;
        let batch = &events[next..upto];
        let start = Instant::now();
        if single {
            for e in batch {
                feeder.run(&mut play, &mut input, std::slice::from_ref(e), true, |_, _, ev, _| note(ev, &mut buttons, &mut moves_delivered));
            }
        } else {
            feeder.run(&mut play, &mut input, batch, true, |_, _, ev, _| note(ev, &mut buttons, &mut moves_delivered));
        }
        frame_ms.push(start.elapsed().as_secs_f64() * 1000.0);
        next = upto;
        feeder.frame(&mut play, &input, ft);
        ft += 1000.0 / 60.0;
    }
    let clicks: Vec<(usize, String, u64)> = map.objects.iter().enumerate()
        .filter(|(_, o)| matches!(o.kind, HitObjectKind::Circle | HitObjectKind::Slider(_)))
        .filter_map(|(i, _)| play.result(i).map(|r| (i, format!("{:?}", r.kind), r.time_ms.to_bits())))
        .collect();
    Outcome { frame_ms, buttons, moves_delivered, clicks }
}

fn note(ev: &TimedInput, buttons: &mut Vec<(f64, Button, bool)>, moves: &mut usize) {
    match ev.kind {
        InputKind::Button { button, down } => buttons.push((ev.time_ms, button, down)),
        InputKind::Move { .. } => *moves += 1,
    }
}

fn pct(mut v: Vec<f64>, p: f64) -> f64 {
    if v.is_empty() { return 0.0; }
    v.sort_by(f64::total_cmp);
    v[((p * (v.len() - 1) as f64).round() as usize).min(v.len() - 1)]
}

#[test]
fn flood_at_1_4_8_per_ms_judges_clicks_identically() {
    let map = load("bezier_heavy");
    let t0 = map.objects[0].start_time;
    let t1 = t0 + 10_000.0;
    let scripted_buttons = |evs: &[TimedInput]| -> Vec<(f64, Button, bool)> {
        evs.iter().filter_map(|e| match e.kind {
            InputKind::Button { button, down } => Some((e.time_ms, button, down)),
            _ => None,
        }).collect()
    };
    let mut reference: Option<Vec<(usize, String, u64)>> = None;
    for (rate, step) in [(1.0, 1.0), (4.0, 0.25), (8.0, 0.125)] {
        let events = script(&map, t0, t1, step);
        for single in [false, true] {
            let out = run(&map, &events, t0, t1, single);
            let mode = if single { "single" } else { "batched" };
            println!(
                "rate {rate}/ms {mode}: events {} moves_delivered {} buttons {} frame-input ms p50 {:.3} p99 {:.3} max {:.3} total {:.1}",
                events.len(), out.moves_delivered, out.buttons.len(),
                pct(out.frame_ms.clone(), 0.50), pct(out.frame_ms.clone(), 0.99),
                out.frame_ms.iter().cloned().fold(0.0, f64::max),
                out.frame_ms.iter().sum::<f64>(),
            );
            assert_eq!(out.buttons, scripted_buttons(&events), "{mode} {rate}/ms: every press/release delivered in order, none dropped");
            match &reference {
                None => reference = Some(out.clicks.clone()),
                Some(r) => assert_eq!(&out.clicks, r, "{mode} {rate}/ms: circle/head judging identical to 1 kHz batched"),
            }
        }
    }
}

#[test]
fn absolute_jump_onto_the_note_still_hits() {
    let map = load("catmull");
    let (a, b) = (&map.objects[2], &map.objects[3]);
    assert_eq!((a.start_time, b.start_time), (7198.0, 7398.0));
    // 8 moves/ms wandering far away, one giant jump onto the note 0.125 ms before the press, then away again.
    let mut events = Vec::new();
    let mut t = 7000.0;
    while t < a.start_time {
        events.push(ev(t, InputKind::Move { cursor: [8.0, 376.0] }));
        t += 0.125;
    }
    events.push(ev(a.start_time - 0.125, InputKind::Move { cursor: arr(a.position) }));
    events.push(ev(a.start_time, InputKind::Button { button: Button::Z, down: true }));
    events.push(ev(a.start_time + 25.0, InputKind::Button { button: Button::Z, down: false }));
    // second note: the jump lands far away, the press must miss.
    let mut t = a.start_time + 25.0;
    while t < b.start_time {
        events.push(ev(t, InputKind::Move { cursor: arr(b.position) }));
        t += 0.125;
    }
    events.push(ev(b.start_time - 0.125, InputKind::Move { cursor: [8.0, 376.0] }));
    events.push(ev(b.start_time, InputKind::Button { button: Button::X, down: true }));
    events.push(ev(b.start_time + 25.0, InputKind::Button { button: Button::X, down: false }));
    for single in [false, true] {
        let mut play = PlayMode::new(Arc::clone(&map));
        let (mut feeder, mut input) = (Feeder::new(), InputFrame::default());
        let mut next = 0;
        let mut ft = 6900.0;
        while ft <= 8200.0 {
            let upto = events[next..].partition_point(|e| e.time_ms <= ft) + next;
            if single {
                for e in &events[next..upto] {
                    feeder.run(&mut play, &mut input, std::slice::from_ref(e), true, |_, _, _, _| {});
                }
            } else {
                feeder.run(&mut play, &mut input, &events[next..upto], true, |_, _, _, _| {});
            }
            next = upto;
            feeder.frame(&mut play, &input, ft);
            ft += 1000.0 / 60.0;
        }
        let r = play.result(2).expect("note a judged");
        assert!(!format!("{:?}", r.kind).contains("Miss"), "jump onto note a hits (single={single}): {:?}", r.kind);
        assert!((r.time_ms - a.start_time).abs() < 1e-9, "press judged at its own time: {}", r.time_ms - a.start_time);
        let r = play.result(3).expect("note b judged");
        assert!(format!("{:?}", r.kind).contains("Miss"), "press after jump away misses (single={single}): {:?}", r.kind);
    }
}

#[test]
fn flashlight_cursor_move_flood_one_frame() {
    use osu_app::lazer_field::LazerField;
    use osu_app::mod_extras::ModExtras;
    use osu_lazer::playfield::flashlight::FlashlightSettings;
    let Some(dir) = osu_app::skin::asset_dir() else { return };
    let mut f = LazerField::load(&dir).expect("playfield assets");
    f.set_mods(false, ModExtras { flashlight: Some(FlashlightSettings::default()), ..ModExtras::default() });
    // One 60 Hz frame of an 8 kHz mouse: 133k distinct positions.
    let n = 133_333u32;
    let start = Instant::now();
    for i in 0..n {
        f.push_live_move([(i % 512) as f32, (i % 384) as f32]);
    }
    let ms = start.elapsed().as_secs_f64() * 1000.0;
    println!("push_live_move flood: {n} pushes in {ms:.1} ms ({:.0} ns/push)", ms * 1e6 / n as f64);
}
