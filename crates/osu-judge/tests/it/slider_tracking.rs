use std::sync::Arc;

use osu_core::{load_playable, HitObject, HitObjectKind, Mods, Vec2};
use osu_judge::{HitResult, Judge, Judgement, NestedKind};

fn map_text(objects: &str) -> String {
    format!(
        "osu file format v14\n\n[General]\nMode: 0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:9\n\
         SliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,600,4,2,0,100,1,0\n\n[HitObjects]\n{objects}\n"
    )
}

fn judge_for(objects: &str, codes: &str) -> Judge {
    let mods = Mods::from_codes(codes).expect("mods parse");
    let map = load_playable(map_text(objects).as_bytes(), &mods).expect("test map loads");
    Judge::new(Arc::new(map))
}

fn step_full(j: &mut Judge, time: f64, cursor: Vec2, left: bool, right: bool) -> Vec<Judgement> {
    let mut out = Vec::new();
    j.update(time, cursor, left, right, &mut out);
    out
}

fn step(j: &mut Judge, time: f64, cursor: Vec2, left: bool) -> Vec<Judgement> {
    step_full(j, time, cursor, left, false)
}

fn live(j: &mut Judge, cursor: Vec2, left: bool, right: bool) -> Vec<Judgement> {
    let mut out = Vec::new();
    j.apply_live_input(cursor, left, right, &mut out);
    out
}

fn ball_pos(o: &HitObject, time: f64) -> Vec2 {
    let HitObjectKind::Slider(s) = &o.kind else { panic!("not a slider") };
    o.stacked_position() + s.position_at_time(time)
}

fn nested_time(j: &Judge, kind: NestedKind) -> f64 {
    let HitObjectKind::Slider(s) = &j.map().objects[0].kind else { panic!("not a slider") };
    s.nested.iter().find(|n| NestedKind::from(n.kind) == kind).map(|n| n.start_time).expect("nested kind")
}

#[test]
fn strict_tracking_misses_the_tail_one_pass_after_tracking_is_copied_out() {
    let mut j = judge_for("100,192,1000,2,0,L|240:192,1,140", "ST");
    let head = Vec2::new(100.0, 192.0);
    step(&mut j, 500.0, head, false);
    step(&mut j, 1000.0, head, true);
    assert_eq!(j.slider_tracking(0), Some(true));

    let t1 = 1100.0;
    let ball1 = ball_pos(&j.map().objects[0], t1);
    step(&mut j, t1, ball1, true);
    assert_eq!(j.slider_tracking(0), Some(true));

    let ball2 = ball_pos(&j.map().objects[0], 1116.0);
    step(&mut j, 1116.0, ball2, false);
    assert_eq!(j.slider_tracking(0), Some(false));
    assert_eq!(j.slider_nested_result(0, 1), None);

    let at1132 = ball_pos(&j.map().objects[0], 1132.0);
    step(&mut j, 1132.0, at1132, false);
    let tail = j.slider_nested_result(0, 1).expect("strict miss on the next pass");
    assert_eq!(tail.0, HitResult::LargeTickMiss);
    assert_eq!(tail.1, 1132.0);
}

#[test]
fn strict_tracking_key_handoff_within_one_update_keeps_the_hold() {
    for order in 0..3 {
        let mut j = judge_for("100,192,1000,2,0,L|240:192,1,140", "ST");
        let head = Vec2::new(100.0, 192.0);
        step(&mut j, 500.0, head, false);
        step(&mut j, 1000.0, head, true);
        let t0 = 1016.0;
        let at_t0 = ball_pos(&j.map().objects[0], t0);
        step(&mut j, t0, at_t0, true);
        assert_eq!(j.slider_tracking(0), Some(true));

        let cursor = ball_pos(&j.map().objects[0], t0);
        match order {
            0 => { live(&mut j, cursor, false, true); }
            1 => {
                live(&mut j, cursor, false, false);
                live(&mut j, cursor, false, true);
            }
            _ => {
                live(&mut j, cursor, true, true);
                live(&mut j, cursor, false, true);
            }
        }
        let deltas = [0.375, 1.7, 0.125, 13.0, 3.3, 0.5, 7.9, 0.25, 5.1, 0.75, 11.0];
        let mut t = t0;
        let mut n = 0;
        while t < 1600.0 {
            t = (t + deltas[n % deltas.len()]).min(1600.0);
            n += 1;
            assert!(n < 1000);
            let c = ball_pos(&j.map().objects[0], t);
            let mut out = Vec::new();
            j.update_stepped(t, c, false, true, &mut out);
            assert_eq!(j.slider_tracking(0), Some(true), "order {order} at {t}");
        }
        assert_eq!(j.slider_nested_result(0, 1).map(|r| r.0), Some(HitResult::SliderTailHit));
        assert!(j.all_judged());
    }
}

#[test]
fn a_key_held_before_the_slider_does_not_become_a_valid_transfer_after_its_release_and_recovery() {
    let mut j = judge_for("100,192,1000,2,0,L|240:192,1,140", "");
    let head = Vec2::new(100.0, 192.0);
    step(&mut j, 300.0, head, true);
    step(&mut j, 400.0, head, true);

    let mut t = 416.0;
    while t < 1000.0 {
        let c = ball_pos(&j.map().objects[0], t);
        step(&mut j, t, c, true);
        t += 16.0;
    }

    let out = step_full(&mut j, 1000.0, head, true, true);
    assert_eq!(out.len(), 1);
    assert_eq!((out[0].nested, out[0].result), (Some(NestedKind::Head), HitResult::Great));

    let c1016 = ball_pos(&j.map().objects[0], 1016.0);
    step_full(&mut j, 1016.0, c1016, true, true);
    assert_eq!(j.slider_tracking(0), Some(true));

    let c1032 = ball_pos(&j.map().objects[0], 1032.0);
    step_full(&mut j, 1032.0, c1032, true, false);
    assert_eq!(j.slider_tracking(0), Some(false));

    let c1048 = ball_pos(&j.map().objects[0], 1048.0);
    step_full(&mut j, 1048.0, c1048, false, false);
    let c1064 = ball_pos(&j.map().objects[0], 1064.0);
    step_full(&mut j, 1064.0, c1064, false, false);
    assert_eq!(j.slider_tracking(0), Some(false));

    let c1080 = ball_pos(&j.map().objects[0], 1080.0);
    step_full(&mut j, 1080.0, c1080, true, false);
    assert_eq!(j.slider_tracking(0), Some(true));

    let mut t: f64 = 1080.0;
    loop {
        t = (t + 16.0).min(1600.0);
        let at = t;
        let c = ball_pos(&j.map().objects[0], at);
        step_full(&mut j, at, c, true, false);
        if at == 1600.0 {
            break;
        }
    }
    assert_eq!(j.slider_nested_result(0, 1).map(|r| r.0), Some(HitResult::SliderTailHit));
    assert!(j.all_judged());
}

#[test]
fn tail_leniency_waits_for_the_last_tick_and_the_repeat_judges_at_its_own_time() {
    let mut j = judge_for("100,192,1000,2,0,L|245:192,1,145", "");
    let head = Vec2::new(100.0, 192.0);
    step(&mut j, 500.0, head, false);
    step(&mut j, 1000.0, head, true);

    let tick_t = nested_time(&j, NestedKind::Tick);
    let tail_t = nested_time(&j, NestedKind::Tail);
    assert!(tick_t > tail_t - 36.0, "tick {tick_t} must be inside the tail leniency window before {tail_t}");

    let before = tail_t - 36.0;
    let before_pos = ball_pos(&j.map().objects[0], before);
    step(&mut j, before, before_pos, true);
    assert_eq!(j.slider_nested_result(0, 1), None);
    assert_eq!(j.slider_nested_result(0, 2), None);

    let mut prev = before;
    while prev < tick_t - 0.5 {
        let at = (prev + 16.0).min(tick_t - 0.125);
        let cursor = ball_pos(&j.map().objects[0], at);
        step(&mut j, at, cursor, true);
        prev = at;
    }
    assert_eq!(j.slider_nested_result(0, 1), None);

    let tick_pos = ball_pos(&j.map().objects[0], tick_t);
    let out = step(&mut j, tick_t, tick_pos, true);
    assert!(out.iter().any(|r| r.nested == Some(NestedKind::Tick) && r.result == HitResult::LargeTickHit));
    assert!(out.iter().any(|r| r.nested == Some(NestedKind::Tail) && r.result == HitResult::SliderTailHit));
    assert!(j.object_result(0).is_none());

    let tail_pos = ball_pos(&j.map().objects[0], tail_t);
    let out = step(&mut j, tail_t, tail_pos, true);
    assert!(out.iter().any(|r| r.nested.is_none() && r.result == HitResult::IgnoreHit));
    assert_eq!(out.iter().find(|r| r.nested.is_none()).map(|r| r.time_offset), Some(0.0));
    assert!(j.all_judged());

    let mut r = judge_for("100,192,1000,2,0,L|240:192,2,140", "");
    step(&mut r, 500.0, head, false);
    step(&mut r, 1000.0, head, true);
    let repeat_t = nested_time(&r, NestedKind::Repeat);
    let repeat_miss = repeat_t - 0.125;
    let miss_pos = ball_pos(&r.map().objects[0], repeat_miss);
    step(&mut r, repeat_miss, miss_pos, true);
    assert_eq!(r.slider_nested_result(0, 1), None);
    let repeat_pos = ball_pos(&r.map().objects[0], repeat_t);
    let out = step(&mut r, repeat_t, repeat_pos, true);
    assert!(out.iter().any(|j| j.nested == Some(NestedKind::Repeat) && j.result == HitResult::LargeTickHit));
}
