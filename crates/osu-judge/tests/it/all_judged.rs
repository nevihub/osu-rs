//! `Judge::all_judged` against the scan it replaced, `objs.iter().all(|o| o.skipped || o.res.is_some())`,
//! rebuilt here from the public per-object answers (`is_skipped`, `object_result`). The counter behind
//! `all_judged` must agree with that scan after every observable step: updates in which objects are hit
//! or missed (a miss forced by hitting a later circle included), slider and spinner nested results,
//! seeks, resets, objects never made alive on a first frame, an enforced failure, and every
//! frame-stability pass of a catch-up. `step` checks right after the update it ran, so a counter that
//! moves on the wrong result (a nested one, say) or misses one (a skip, say) shows up at that update.

use std::sync::Arc;

use osu_core::{load_playable, Mods, Vec2};
use osu_judge::{HitResult, Judge, Judgement, NestedKind};

fn map_text(hp: f32, objects: &str) -> String {
    format!(
        "osu file format v14\n\n[General]\nMode: 0\n\n[Difficulty]\nHPDrainRate:{hp}\nCircleSize:4\nOverallDifficulty:5\nApproachRate:9\n\
         SliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,600,4,2,0,100,1,0\n\n[HitObjects]\n{objects}\n"
    )
}

fn judge_for(objects: &str) -> Judge {
    judge_with_mods(5.0, objects, &Mods::default())
}

fn judge_with_mods(hp: f32, objects: &str, mods: &Mods) -> Judge {
    Judge::new(Arc::new(load_playable(map_text(hp, objects).as_bytes(), mods).expect("test map loads")))
}

/// The old scan, from the public per-object answers: an object counted when it was skipped or its
/// own result was in. Nested results never counted.
fn old_scan(j: &Judge) -> bool {
    (0..j.map().objects.len()).all(|i| j.is_skipped(i) || j.object_result(i).is_some())
}

fn check(j: &Judge, label: &str) {
    assert_eq!(j.all_judged(), old_scan(j), "all_judged disagrees with the old scan {label} (now {})", j.now());
}

fn step(j: &mut Judge, time: f64, cursor: Vec2, left: bool) -> Vec<Judgement> {
    let mut out = Vec::new();
    j.update(time, cursor, left, false, &mut out);
    check(j, &format!("after the update to {time}"));
    out
}

const MIXED: &str = "256,192,1000,1,0\n100,192,2000,2,0,L|240:192,1,140\n256,192,4000,12,0,6000\n256,192,7000,1,0";

#[test]
fn all_judged_matches_the_old_scan_through_a_mixed_map_with_no_input() {
    let mut j = judge_for(MIXED);
    let c = Vec2::new(256.0, 192.0);

    check(&j, "on a fresh judge");
    assert!(!j.all_judged());

    let mut t: f64 = 0.0;
    while t < 8000.0 {
        t += 16.0;
        step(&mut j, t, c, false);
    }

    assert!(j.all_judged(), "every object of the mixed map is judged by 8000 ms");
}

#[test]
fn all_judged_matches_the_old_scan_when_a_click_force_misses_the_earlier_circle() {
    // The note-lock pattern of `rules`: clicking B at 1090 ms judges B and force-misses A first.
    let mut j = judge_for("100,192,1000,1,0\n400,192,1100,1,0");
    let b = Vec2::new(400.0, 192.0);

    check(&j, "on a fresh judge");
    assert!(step(&mut j, 500.0, b, false).is_empty());
    assert!(step(&mut j, 800.0, b, false).is_empty());
    assert!(step(&mut j, 900.0, b, true).is_empty(), "the locked click raises no judgement");
    assert!(step(&mut j, 910.0, b, false).is_empty());

    let out = step(&mut j, 1090.0, b, true);
    assert_eq!(out.len(), 2, "{out:?}");
    assert_eq!((out[0].index, out[0].result), (0, HitResult::Miss));
    assert_eq!((out[1].index, out[1].result), (1, HitResult::Great));
    assert!(j.all_judged());

    // Updates after the last result change nothing, and must not move the counter again.
    step(&mut j, 2000.0, b, false);
    assert!(j.all_judged());
}

#[test]
fn all_judged_matches_the_old_scan_after_seeks_and_resets() {
    let c = Vec2::new(256.0, 192.0);
    let mut j = judge_for("256,192,1000,1,0\n256,192,2000,1,0\n256,192,3000,1,0");

    check(&j, "on a fresh judge");
    assert!(!j.all_judged());

    j.seek(500.0);
    check(&j, "after a seek to before the first object");
    assert!(!j.all_judged() && !j.is_skipped(0));

    j.seek(1000.0);
    check(&j, "after a seek to exactly the first object's start");
    assert!(!j.is_skipped(0), "an object starting at the seek time is not skipped");
    assert!(!j.all_judged());

    j.seek(1001.0);
    check(&j, "after a seek just past the first object");
    assert!(j.is_skipped(0) && !j.is_skipped(1) && !j.all_judged());

    j.seek(3000.0);
    check(&j, "after a seek to exactly the last object's start");
    assert!(j.is_skipped(0) && j.is_skipped(1) && !j.is_skipped(2) && !j.all_judged());

    j.seek(3001.0);
    check(&j, "after a seek past the last object");
    assert!(j.all_judged(), "past the last object every object is skipped");

    j.seek(500.0);
    check(&j, "after seeking back to the start");
    assert!(!j.all_judged() && !j.is_skipped(0), "seeking back un-skips everything");

    // Play the first circle, then seek past it: the seek's reset clears its result and the seek
    // skips it instead, so it must count once (as skipped), not twice and not zero times.
    assert!(step(&mut j, 500.0, c, false).is_empty());
    let out = step(&mut j, 1000.0, c, true);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].result, HitResult::Great);
    assert!(!j.all_judged());

    j.seek(2500.0);
    check(&j, "after seeking past a judged object");
    assert!(j.is_skipped(0) && j.is_skipped(1) && !j.is_skipped(2));
    assert!(j.object_result(0).is_none(), "the seek cleared the result it had");
    assert!(!j.all_judged());

    step(&mut j, 3200.0, c, false);
    assert!(j.all_judged(), "the last circle is missed by the jump to 3200 ms");

    j.reset();
    check(&j, "after a reset");
    assert!(!j.all_judged());
    assert!((0..3).all(|i| j.object_result(i).is_none() && !j.is_skipped(i)));

    j.reset_holding(true, false);
    check(&j, "after reset_holding");
    assert!(!j.all_judged());

    j.seek_holding(3500.0, true, false);
    check(&j, "after seek_holding past the end");
    assert!(j.all_judged());

    j.reset_holding(false, true);
    check(&j, "after reset_holding again");
    assert!(!j.all_judged());

    step(&mut j, 500.0, c, false);
    step(&mut j, 1000.0, c, true);
    assert!(!j.all_judged());
    step(&mut j, 3200.0, c, false);
    assert!(j.all_judged());
}

#[test]
fn objects_never_made_alive_on_the_first_frame_stop_counting_as_unjudged() {
    // lazer's lifetime manager never makes an object alive whose whole lifetime is past at the
    // first frame, so it is never judged; like a seek skip it must not keep `all_judged` false.
    let mut j = judge_for("256,192,1000,1,0\n256,192,2000,1,0\n256,192,9000,1,0");
    let far = Vec2::new(0.0, 0.0);

    check(&j, "on a fresh judge");
    assert!(!j.all_judged());

    let out = step(&mut j, 8000.0, far, false);
    assert!(out.is_empty());
    assert!(j.is_skipped(0) && j.is_skipped(1) && !j.is_skipped(2));
    assert!(!j.all_judged(), "the third circle is still to come");

    let out = step(&mut j, 9500.0, far, false);
    assert_eq!(out.len(), 1);
    assert!(j.all_judged());

    // The same again as the first frame after a reset: reset made everything count again, and
    // the first frame then skips all three without judging any of them.
    j.reset();
    check(&j, "after a reset");
    assert!(!j.all_judged());

    let out = step(&mut j, 9500.0, far, false);
    assert!(out.is_empty());
    assert!(j.is_skipped(0) && j.is_skipped(1) && j.is_skipped(2));
    assert!(j.all_judged());
}

#[test]
fn all_judged_waits_for_a_sliders_own_result_not_just_its_head() {
    let mut j = judge_for("100,192,1000,2,0,L|240:192,1,140");
    let head = Vec2::new(100.0, 192.0);

    step(&mut j, 500.0, head, false);
    let out = step(&mut j, 1000.0, head, true);
    assert_eq!(out[0].nested, Some(NestedKind::Head));
    assert_eq!(out[0].result, HitResult::Great);
    assert!(j.slider_nested_result(0, 0).is_some(), "the head is judged");
    assert!(j.object_result(0).is_none(), "the slider itself is not judged yet");
    assert!(!j.all_judged(), "the head alone does not finish the slider");

    // Follow the ball to the end of the slider, holding the key.
    for t in (1016..=1800).step_by(16) {
        let travelled = (t - 1000).min(600) as f32 / 600.0;
        step(&mut j, t as f64, Vec2::new(100.0 + 140.0 * travelled, 192.0), true);
    }

    assert!(j.object_result(0).is_some());
    assert!(j.all_judged());
}

#[test]
fn all_judged_counts_a_slider_from_its_own_result_even_before_its_head() {
    // Strict Tracking: letting go of a tracked short slider force-misses its tail, which ends the
    // slider (its own result) while the head is still inside its window and so still pending. The
    // old scan counted the slider from its own result alone, so `all_judged` is already true then,
    // and stays true when the head is judged after its window passes.
    let mods = Mods::from_codes("ST").expect("mods parse");
    let mut j = judge_with_mods(5.0, "100,192,1000,2,0,L|114:192,1,14", &mods);
    let head = Vec2::new(100.0, 192.0);
    let away = Vec2::new(400.0, 192.0);

    step(&mut j, 450.0, head, false); // makes the slider alive (its lifetime starts at 400 ms)

    // A press far too early only shakes the head and judges nothing, but with the cursor on the
    // head and the key held the slider is tracking.
    let out = step(&mut j, 500.0, head, true);
    assert!(out.is_empty(), "the early press shakes, it judges nothing");
    assert!(j.slider_nested_result(0, 0).is_none() && j.object_result(0).is_none());
    assert_eq!(j.slider_tracking(0), Some(true));

    // Let go after the slider's start, while the head is still inside the meh window (149.5 ms at
    // OD 5), with the cursor away: tracking stops, and the next pass force-misses the tail.
    step(&mut j, 1010.0, away, false);

    let mut top_before_head = false;
    for t in (1020..=1200).step_by(10) {
        step(&mut j, t as f64, away, false);
        if j.object_result(0).is_some() && j.slider_nested_result(0, 0).is_none() {
            top_before_head = true;
            assert!(j.all_judged(), "at {t} ms the old scan counts the slider from its own result alone");
        }
    }

    assert!(top_before_head, "the slider was never judged while its head was pending");
    assert!(j.slider_nested_result(0, 0).is_some(), "the head is judged once its window has passed");
    assert!(j.all_judged());
}

#[test]
fn all_judged_waits_for_a_spinners_own_result_not_just_its_ticks() {
    let mut j = judge_for("256,192,1000,12,0,3000");
    let centre = Vec2::new(256.0, 192.0);
    let at = |degrees: f32| {
        let a = degrees.to_radians();
        Vec2::new(centre.x + 100.0 * a.cos(), centre.y + 100.0 * a.sin())
    };

    step(&mut j, 500.0, at(0.0), false);

    // Turn 30 degrees per 20 ms pass with the button held: 1080 degrees over 36 passes.
    let mut angle = 80.0;
    let mut t = 1000.0;
    step(&mut j, t, at(angle), true);
    for _ in 0..36 {
        angle += 30.0;
        t += 20.0;
        step(&mut j, t, at(angle), true);
    }

    assert!(j.spinner_tick_result(0, 0).is_some(), "a completed spin judged a tick");
    assert!(j.object_result(0).is_none(), "the spinner itself is not judged yet");
    assert!(!j.all_judged(), "ticks alone do not finish the spinner");

    while t < 3120.0 {
        angle += 30.0;
        t += 20.0;
        step(&mut j, t, at(angle), true);
    }

    assert!(j.all_judged());
}

#[test]
fn all_judged_still_turns_true_after_an_enforced_failure() {
    // Results after an enforced failure change neither score nor health, but they are still
    // results: the old scan, and so `all_judged`, counts them.
    let objects = (1..=10).map(|i| format!("256,192,{},5,0", i * 1000)).collect::<Vec<_>>().join("\n");
    let mut j = judge_with_mods(10.0, &objects, &Mods::default());
    let c = Vec2::new(256.0, 192.0);

    j.set_enforce_fail(true);
    check(&j, "on a fresh judge");
    assert!(!j.all_judged());

    step(&mut j, 0.0, c, false);
    let mut t: f64 = 0.0;
    while t < 10_450.0 {
        t = (t + 16.0).min(10_450.0);
        step(&mut j, t, c, false);
    }

    assert!(j.would_have_failed().is_some());
    assert!(j.is_failed());
    assert!(j.all_judged(), "every object still gets its result after the failure");

    j.reset();
    check(&j, "after a reset following the failure");
    assert!(!j.all_judged() && !j.is_failed());
}

#[test]
fn all_judged_matches_the_old_scan_on_every_frame_stability_pass() {
    let mut j = judge_for(MIXED);
    let c = Vec2::new(256.0, 192.0);

    step(&mut j, 500.0, c, false);

    let mut out = Vec::new();
    let mut seen = 0_usize;
    let passes = j.update_stepped_with(9000.0, c, false, false, &mut out, |judge, _time, _raised| {
        check(judge, "on a frame-stability pass");
        seen += 1;
    });

    assert_eq!(passes, seen);
    assert!(passes > 100, "the catch-up ran only {passes} passes");
    assert!(!out.is_empty());
    check(&j, "after the catch-up");
    assert!(j.all_judged());
}

#[test]
fn spinner_keeps_its_place_during_the_fade_after_judgement() {
    let mut j = judge_for("256,192,1000,12,0,3000");
    let centre = Vec2::new(256.0, 192.0);
    for t in [500.0, 1000.0, 3000.0, 3240.0] {
        step(&mut j, t, centre, false);
    }
    assert!(j.all_judged());
    assert!(j.holds_drawable(0));
    step(&mut j, 3241.0, centre, false);
    assert!(!j.holds_drawable(0));
}
