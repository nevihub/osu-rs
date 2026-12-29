//! Rules that can be worked out by hand from lazer's source, on tiny maps written inline:
//! hit windows to results, note lock, the slider follow circle, spinner rotation.

use std::sync::Arc;

use osu_core::{load_playable, Mods, Vec2};
use osu_judge::{HitResult, Judge, Judgement, NestedKind};

/// OD 5: lazer's windows are floor(50 / 100 / 150) - 0.5 = 49.5 / 99.5 / 149.5 ms; miss 400 ms. AR 9: preempt 600 ms.
fn map_text(objects: &str) -> String {
    format!(
        "osu file format v14\n\n[General]\nMode: 0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:9\n\
         SliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,600,4,2,0,100,1,0\n\n[HitObjects]\n{objects}\n"
    )
}

fn judge_for(objects: &str) -> Judge {
    let map = load_playable(map_text(objects).as_bytes(), &Mods::default()).expect("test map loads");
    Judge::new(Arc::new(map))
}

fn step(j: &mut Judge, time: f64, cursor: Vec2, left: bool) -> Vec<Judgement> {
    let mut out = Vec::new();
    j.update(time, cursor, left, false, &mut out);
    out
}

// lazer: OsuModRelax.Update skips hits, but keeps testing a forced miss while it still hovers.
// Captured by the trace campaign with generated seed 7, mixed, RX.
#[test]
fn relax_can_press_over_a_circle_after_a_forced_miss_without_scoring_it_again() {
    let mut mods = Mods::none();
    mods.assist.relax = true;
    let map = load_playable(map_text("245,141,6000,1,0\n282,88,6000,1,0\n354,112,6075,1,0").as_bytes(), &mods).unwrap();
    let mut j = Judge::new(Arc::new(map));
    let c = Vec2::new(282.0, 88.0);
    assert!(step(&mut j, 5800.0, c, false).is_empty());
    assert_eq!(step(&mut j, 6000.0, c, false)[0].index, 1);
    let out = step(&mut j, 6064.0, Vec2::new(352.0, 111.0), false);
    assert_eq!((out[0].index, out[0].result), (0, HitResult::Miss));
    assert_eq!(j.pressed_buttons(), [true, false]);
    let back = Vec2::new(265.8, 133.96);
    assert!(step(&mut j, 6125.0, back, false).is_empty());
    assert_eq!(j.pressed_buttons(), [false, true]);
    assert!(step(&mut j, 6128.0, back, false).is_empty());
    assert_eq!(j.pressed_buttons(), [true, false]);
    assert!(step(&mut j, 6180.0, back, false).is_empty());
    assert_eq!(j.pressed_buttons(), [false, false]);
}

#[test]
fn relax_stops_hovering_a_forced_miss_when_its_fade_has_finished() {
    let mut mods = Mods::none();
    mods.assist.relax = true;
    let map = load_playable(map_text("245,141,6000,1,0\n282,88,6000,1,0\n354,112,6038,1,0").as_bytes(), &mods).unwrap();
    let mut j = Judge::new(Arc::new(map));
    let c = Vec2::new(282.0, 88.0);
    step(&mut j, 5800.0, c, false);
    step(&mut j, 5988.0, c, false);
    let out = step(&mut j, 6026.0, Vec2::new(354.0, 112.0), false);
    assert_eq!((out[0].index, out[0].result), (0, HitResult::Miss));
    let back = Vec2::new(245.0, 141.0);
    for t in 6037..=6127 {
        let before = j.pressed_buttons();
        assert!(step(&mut j, t as f64, back, false).is_empty());
        assert_ne!(j.pressed_buttons(), before);
    }
    let last = j.pressed_buttons();
    step(&mut j, 6128.0, back, false);
    assert_eq!(j.pressed_buttons(), last);
    step(&mut j, 6178.0, back, false);
    assert_eq!(j.pressed_buttons(), [false, false]);
}

// lazer: OsuModRelax.Update and DrawableSliderHead's inherited hit-circle fade.
#[test]
fn relax_can_hold_a_slider_without_repressing_its_faded_missed_head() {
    let mut mods = Mods::none();
    mods.assist.relax = true;
    let map = load_playable(map_text("100,192,6000,2,0,L|240:192,1,140\n235,192,6650,2,0,L|375:192,1,140").as_bytes(), &mods).unwrap();
    let mut j = Judge::new(Arc::new(map));
    let outside = Vec2::new(40.0, 40.0);
    let head = Vec2::new(235.0, 192.0);
    for t in 5400..6480 {
        step(&mut j, t as f64, outside, false);
    }
    // Returning to slider 0 presses over slider 1 too early, forcing a miss on the second head.
    let out = step(&mut j, 6480.0, Vec2::new(218.0, 192.0), false);
    assert_eq!((out[0].index, out[0].nested, out[0].result), (1, Some(NestedKind::Head), HitResult::Miss));
    for t in 6481..6638 {
        step(&mut j, t as f64, if t <= 6530 { head } else { outside }, false);
    }
    for t in 6638..=6660 {
        step(&mut j, t as f64, head, false);
        assert_eq!(j.pressed_buttons(), [true, false], "at {t}");
        assert_eq!(j.slider_tracking(1), Some(true));
    }
}

// lazer: OsuModRelax.Update uses the slider parent's follow area, before the next child update.
#[test]
fn relax_holds_through_the_last_expanded_follow_area_of_a_slider() {
    let mut mods = Mods::none();
    mods.assist.relax = true;
    let map = load_playable(map_text("100,192,1000,2,0,L|240:192,1,140").as_bytes(), &mods).unwrap();
    let mut j = Judge::new(Arc::new(map));
    let start = Vec2::new(100.0, 192.0);
    step(&mut j, 500.0, start, false);
    step(&mut j, 1000.0, start, false);
    step(&mut j, 1001.0, start, false);
    step(&mut j, 1048.0, Vec2::new(10.0, 5.0), false);
    assert_eq!(j.slider_tracking(0), Some(false));
    let outer = Vec2::new(112.0, 264.0);
    step(&mut j, 1051.0, outer, false);
    assert_eq!(j.pressed_buttons(), [false, true]);
    step(&mut j, 1052.0, outer, false);
    assert_eq!(j.pressed_buttons(), [false, false]);
}

/// The result of a single circle at 1000 ms clicked `offset` ms after its time (negative: early).
fn click_result(offset: f64) -> Option<(HitResult, f64)> {
    let mut j = judge_for("256,192,1000,1,0");
    let c = Vec2::new(256.0, 192.0);

    assert!(step(&mut j, 500.0, c, false).is_empty());
    let out = step(&mut j, 1000.0 + offset, c, true);

    out.first().map(|x| (x.result, x.time_offset))
}

#[test]
fn hit_windows_give_the_result_of_the_narrowest_window() {
    // lazer: HitWindows.ResultFor on the absolute offset; OD 5 gives 49.5 / 99.5 / 149.5.
    for (offset, expected) in [
        (0.0, HitResult::Great),
        (49.5, HitResult::Great),
        (-49.5, HitResult::Great),
        (49.75, HitResult::Ok),
        (-99.5, HitResult::Ok),
        (99.75, HitResult::Meh),
        (-149.5, HitResult::Meh),
        // beyond the meh window but inside the miss window: a click that misses
        (-149.75, HitResult::Miss),
        (-390.0, HitResult::Miss),
    ] {
        let (result, time_offset) = click_result(offset).unwrap_or_else(|| panic!("click at {offset} raised nothing"));
        assert_eq!(result, expected, "click at {offset}");
        assert!((time_offset - offset).abs() < 1e-9, "offset {time_offset} for click at {offset}");
    }

    // earlier than the miss window nothing happens at all
    assert!(click_result(-410.0).is_none());
}

#[test]
fn an_unclicked_circle_is_missed_when_its_meh_window_has_passed() {
    let mut j = judge_for("256,192,1000,1,0");
    let c = Vec2::new(500.0, 300.0);

    assert!(step(&mut j, 500.0, c, false).is_empty());
    assert!(step(&mut j, 1149.5, c, false).is_empty(), "still inside the meh window");

    let out = step(&mut j, 1149.75, c, false);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].result, HitResult::Miss);
    assert_eq!(out[0].max_result, HitResult::Great);
    assert_eq!(j.score().combo, 0);
}

#[test]
fn note_lock_blocks_a_later_circle_until_the_earlier_one_can_no_longer_be_hit() {
    // A at 1000 on the left, B at 1100 on the right, both alive together.
    let mut j = judge_for("100,192,1000,1,0\n400,192,1100,1,0");
    let b = Vec2::new(400.0, 192.0);

    assert!(step(&mut j, 500.0, b, false).is_empty());
    assert!(step(&mut j, 800.0, b, false).is_empty());

    // Clicking B at 900 ms: A (earlier, unjudged, its time still ahead) locks B, so the click only shakes it.
    assert!(step(&mut j, 900.0, b, true).is_empty(), "the locked click raises no judgement");
    assert!(step(&mut j, 910.0, b, false).is_empty());

    // Clicking B at 1090 ms: A's time has passed, so the lock is gone, A is missed first, then B is hit.
    let out = step(&mut j, 1090.0, b, true);
    assert_eq!(out.len(), 2, "{out:?}");
    assert_eq!((out[0].index, out[0].result), (0, HitResult::Miss));
    assert_eq!((out[1].index, out[1].result), (1, HitResult::Great));
    assert!((out[1].time_offset + 10.0).abs() < 1e-9);
    assert_eq!(j.score().combo, 1);
}

type ClickOutcome = (Vec<Judgement>, Vec<(usize, bool)>, Option<(HitResult, f64)>);

/// Clicks a circle at 1000 ms `offset` ms after its start (negative: early) with the given mod codes.
/// A warm-up pass lets Autopilot place its cursor on the circle before the click.
fn click_with_mods(codes: &str, offset: f64) -> ClickOutcome {
    let mods = Mods::from_codes(codes).expect("mods parse");
    let map = Arc::new(load_playable(map_text("256,192,1000,1,0").as_bytes(), &mods).expect("test map loads"));
    let autopilot = map.mods.assist.autopilot;
    let mut j = Judge::new(map);
    let c = Vec2::new(256.0, 192.0);
    if autopilot {
        j.set_autopilot_frames(vec![(0.0, c)]);
    }

    assert!(step(&mut j, 500.0, c, false).is_empty());
    let out = step(&mut j, 1000.0 + offset, c, true);
    (out, j.shakes().to_vec(), j.object_result(0))
}

#[test]
fn classic_note_lock_with_autopilot_uses_a_200_ms_hittable_range() {
    // 250 ms early is inside Classic's 400 ms range but outside Autopilot's 200 ms one: the click only shakes.
    let (out, shakes, result) = click_with_mods("CL+AP", -250.0);
    assert!(out.is_empty(), "{out:?}");
    assert_eq!(shakes, vec![(0, false)]);
    assert_eq!(result, None);

    // Exact boundary: LegacyHitPolicy checks `< hittableRange`, so 200 ms early is not hittable.
    let (out, shakes, result) = click_with_mods("CL+AP", -200.0);
    assert!(out.is_empty(), "{out:?}");
    assert_eq!(shakes, vec![(0, false)]);
    assert_eq!(result, None);

    // Just inside the reduced range is judged (a Miss, because 199.75 ms is outside OD 5's 149.5 ms meh window).
    let (out, shakes, result) = click_with_mods("CL+AP", -199.75);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].result, HitResult::Miss);
    assert!(shakes.is_empty());
    assert_eq!(result.map(|r| r.0), Some(HitResult::Miss));
}

#[test]
fn classic_note_lock_without_autopilot_keeps_the_full_miss_window() {
    // Plain Classic keeps the 400 ms hittable range: a click 250 ms early is judged (Miss), not shaken.
    let (out, shakes, result) = click_with_mods("CL", -250.0);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!(out[0].result, HitResult::Miss);
    assert!((out[0].time_offset + 250.0).abs() < 1e-9);
    assert!(shakes.is_empty());
    assert_eq!(result.map(|r| r.0), Some(HitResult::Miss));
}

#[test]
fn a_click_goes_to_the_earliest_circle_under_the_cursor() {
    // Two circles on the same spot, 200 ms apart: the first press hits the earlier one, not the later one.
    let mut j = judge_for("256,192,1000,1,0\n256,192,1200,1,0");
    let c = Vec2::new(256.0, 192.0);

    step(&mut j, 500.0, c, false);
    let out = step(&mut j, 1010.0, c, true);

    assert_eq!(out.len(), 1);
    assert_eq!(out[0].index, 0);
}

/// A 140 px horizontal slider from (100, 192) at 1000 ms. SliderMultiplier 1.4 at 600 ms per beat: 600 ms long.
fn slider_judge() -> Judge {
    judge_for("100,192,1000,2,0,L|240:192,1,140")
}

#[test]
fn slider_hold_expires_after_the_final_judgement_without_releasing_the_key() {
    let pos = Vec2::new(100.0, 192.0);
    let tail = Vec2::new(240.0, 192.0);
    // Two 240 Hz live captures straddled the slider end by less than 0.000001 ms.
    // Keep the exact comparison and the extra pass in both cases.
    for offset in [-0.00000005, 0.0, 0.00000010] {
        let mut j = slider_judge();
        step(&mut j, 500.0, pos, false);
        step(&mut j, 1000.0, pos, true);
        let at = 1600.0 + offset;
        step(&mut j, at, tail, true);
        assert_eq!(j.all_judged(), offset >= 0.0);
        assert_eq!(j.slider_tracking(0), Some(true));
        let tick = 1000.0 / 240.0;
        let next = step(&mut j, at + tick, tail, true);
        assert_eq!(next.len(), usize::from(offset < 0.0));
        assert!(j.all_judged());
        assert_eq!(j.slider_tracking(0), Some(offset < 0.0));
        assert!(step(&mut j, at + 2.0 * tick, tail, true).is_empty());
        assert_eq!(j.slider_tracking(0), Some(false));
    }
}

#[test]
fn follow_circle_is_the_circle_radius_to_start_tracking_and_2_4_times_it_to_keep_tracking() {
    let mut j = slider_judge();
    let r = j.map().objects[0].radius() as f32;
    let head = Vec2::new(100.0, 192.0);

    step(&mut j, 500.0, head, false);
    let out = step(&mut j, 1000.0, head, true);
    assert_eq!(out[0].nested, Some(NestedKind::Head));
    assert_eq!(out[0].result, HitResult::Great);

    // The ball at 100 ms is 140 * 100 / 600 px along the path.
    let ball_x = 100.0 + 140.0 * (100.0 / 600.0);

    // On the ball: tracking starts.
    step(&mut j, 1100.0, Vec2::new(ball_x, 192.0), true);
    assert_eq!(j.slider_tracking(0), Some(true));

    // 1.5 radii away: already tracking, so the expanded area (2.4 radii) keeps it.
    step(&mut j, 1100.0, Vec2::new(ball_x, 192.0 + 1.5 * r), true);
    assert_eq!(j.slider_tracking(0), Some(true));

    // 2.5 radii away: outside even the expanded area, tracking stops.
    step(&mut j, 1100.0, Vec2::new(ball_x, 192.0 + 2.5 * r), true);
    assert_eq!(j.slider_tracking(0), Some(false));

    // Not tracking any more: 1.5 radii is outside the plain radius, so it cannot start tracking again.
    step(&mut j, 1100.0, Vec2::new(ball_x, 192.0 + 1.5 * r), true);
    assert_eq!(j.slider_tracking(0), Some(false));

    // Back on the ball, tracking resumes.
    step(&mut j, 1100.0, Vec2::new(ball_x, 192.0 + 0.9 * r), true);
    assert_eq!(j.slider_tracking(0), Some(true));
}

#[test]
fn a_slider_does_not_track_with_no_button_held() {
    let mut j = slider_judge();
    let head = Vec2::new(100.0, 192.0);

    step(&mut j, 500.0, head, false);
    step(&mut j, 1000.0, head, true);

    let ball_x = 100.0 + 140.0 * (100.0 / 600.0);
    step(&mut j, 1100.0, Vec2::new(ball_x, 192.0), false);
    assert_eq!(j.slider_tracking(0), Some(false));
}

#[test]
fn spinner_counts_the_rotation_of_each_pass_while_a_button_is_held() {
    let mut j = judge_for("256,192,1000,12,0,3000");
    let centre = Vec2::new(256.0, 192.0);
    let at = |degrees: f32| {
        let a = degrees.to_radians();
        Vec2::new(centre.x + 100.0 * a.cos(), centre.y + 100.0 * a.sin())
    };

    step(&mut j, 500.0, at(0.0), false);

    // Not spinning before the spinner starts, and with the button up: nothing counts.
    step(&mut j, 900.0, at(40.0), true);
    step(&mut j, 1000.0, at(80.0), false);
    assert_eq!(j.spinner_view(0).unwrap().total_rotation, 0.0);

    // Turn 30 degrees per pass with the button held. The first pass has nothing to compare with.
    let mut angle = 80.0;
    let mut t = 1000.0;
    step(&mut j, t, at(angle), true);
    let passes = 36;

    for _ in 0..passes {
        angle += 30.0;
        t += 20.0;
        step(&mut j, t, at(angle), true);
    }

    let view = j.spinner_view(0).unwrap();
    assert!(view.spinning);
    assert!((view.total_rotation - 30.0 * passes as f32).abs() < 0.05, "total rotation {}", view.total_rotation);
    assert_eq!(view.completed_spins, 3, "1080 degrees is three full spins");

    // Releasing the button stops the counting.
    angle += 30.0;
    step(&mut j, t + 20.0, at(angle), false);
    assert!(!j.spinner_view(0).unwrap().spinning);
    assert!((j.spinner_view(0).unwrap().total_rotation - 30.0 * passes as f32).abs() < 0.05);
}

// lazer: DrawableSpinner.Update uses progressUnclamped for the spinning sample's frequency; Progress is its clamp.
#[test]
fn spinner_view_gives_progress_before_the_clamp() {
    let mut j = judge_for("256,192,1000,12,0,3000");
    let centre = Vec2::new(256.0, 192.0);
    let at = |degrees: f32| {
        let a = degrees.to_radians();
        Vec2::new(centre.x + 100.0 * a.cos(), centre.y + 100.0 * a.sin())
    };

    step(&mut j, 500.0, at(0.0), false);
    let mut angle = 0.0;
    let mut t = 1000.0;
    step(&mut j, t, at(angle), true);

    // 100 passes of 30 degrees: 3000 degrees, far past what a 3 s spinner needs.
    for _ in 0..100 {
        angle += 30.0;
        t += 20.0;
        step(&mut j, t, at(angle), true);
    }

    let view = j.spinner_view(0).unwrap();
    assert_eq!(view.progress, 1.0);
    assert!(view.progress_unclamped > 1.0, "unclamped progress {}", view.progress_unclamped);
    assert_eq!(view.progress, view.progress_unclamped.clamp(0.0, 1.0));
}

#[test]
fn the_first_press_after_a_seek_can_hit_point_a_without_a_warmup_frame() {
    let c = Vec2::new(256.0, 192.0);
    let mut j = judge_for("128,192,900,1,0\n256,192,1000,1,0\n256,192,2000,2,0,L|396:192,1,140");

    for _ in 0..3 {
        j.seek(1000.0);
        assert!(j.is_skipped(0));
        assert!(!j.is_alive(2), "the slider is still outside its preempt time");
        let out = step(&mut j, 1000.0, c, true);
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].index, out[0].result), (1, HitResult::Great));
        assert!(step(&mut j, 1001.0, c, true).is_empty());

        j.seek(2000.0);
        let out = step(&mut j, 2000.0, c, true);
        assert_eq!(out.len(), 1);
        assert_eq!((out[0].index, out[0].nested, out[0].result), (2, Some(NestedKind::Head), HitResult::Great));
        assert_eq!(j.slider_tracking(2), Some(true));
    }
}

#[test]
fn a_seek_to_a_note_preserves_held_keys_but_accepts_a_new_tap() {
    let c = Vec2::new(256.0, 192.0);
    let mut j = judge_for("256,192,1000,1,0");
    j.seek_holding(1000.0, true, false);
    assert!(step(&mut j, 1000.0, c, true).is_empty());
    assert!(step(&mut j, 1001.0, c, false).is_empty());
    assert_eq!(step(&mut j, 1002.0, c, true)[0].result, HitResult::Great);

    j.seek_holding(1000.0, false, true);
    let mut out = Vec::new();
    j.update(1000.0, c, true, true, &mut out);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].result, HitResult::Great);
}

// lazer: PassThroughInputManager.syncReleasedInputs carries only releases over a restart: a key held through the reset is no press.
#[test]
fn a_key_held_through_a_reset_is_not_a_new_press() {
    let c = Vec2::new(256.0, 192.0);

    // Control: with no key held at the reset, the first frame with the key down is a press and hits.
    let mut j = judge_for("256,192,1000,1,0");
    step(&mut j, 900.0, c, false);
    j.reset();
    step(&mut j, 900.0, c, false);
    assert_eq!(step(&mut j, 1000.0, c, true).len(), 1);

    // Held at the reset: no press, whatever is under the cursor.
    let mut j = judge_for("256,192,1000,1,0");
    j.reset_holding(true, false);
    assert!(step(&mut j, 900.0, c, true).is_empty());
    assert!(step(&mut j, 1000.0, c, true).is_empty());

    // Released and pressed again: a press.
    assert!(step(&mut j, 1010.0, c, false).is_empty());
    let out = step(&mut j, 1020.0, c, true);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].result, HitResult::Great);

    // The same for a seek.
    let mut j = judge_for("256,192,1000,1,0");
    j.seek_holding(500.0, true, false);
    assert!(step(&mut j, 1000.0, c, true).is_empty());
    assert!(step(&mut j, 1010.0, c, false).is_empty());
    assert_eq!(step(&mut j, 1020.0, c, true).len(), 1);

    // A different key than the held one is a press.
    let mut j = judge_for("256,192,1000,1,0");
    j.reset_holding(false, true);
    let mut out = Vec::new();
    j.update(900.0, c, false, true, &mut out);
    assert!(out.is_empty());
    j.update(1000.0, c, true, true, &mut out);
    assert_eq!(out.len(), 1);
}
