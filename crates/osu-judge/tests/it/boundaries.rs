//! Non-slider judgement boundaries and spinner scoring, checked against lazer's source:
//! fractional OD hit windows, spinner ticks and scoring at fractional OD, Spun Out across a
//! frame gap with a rate mod, and start-time ordering of simultaneous and close hit circles.
//!
//! lazer: `OsuHitWindows.SetDifficulty`/`ResultFor`, `HitWindows.ResultFor`/`CanBeHit`,
//! `Spinner.ApplyDefaultsToSelf`, `DrawableSpinner.CheckForResult`/`updateBonusScore`,
//! `OsuModSpunOut.onSpinnerUpdate`, `StartTimeOrderedHitPolicy.CheckHittable`/`HandleHit`.

use std::sync::Arc;

use osu_core::{load_playable, HitObjectKind, Mods, Vec2};
use osu_judge::{HitResult, Judge, Judgement, NestedKind, SIXTY_FRAME_TIME};

fn map_text(od: &str, objects: &str) -> String {
    format!(
        "osu file format v14\n\n[General]\nMode: 0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:{od}\nApproachRate:9\n\
         SliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,600,4,2,0,100,1,0\n\n[HitObjects]\n{objects}\n"
    )
}

fn judge_for(od: &str, objects: &str) -> Judge {
    let map = load_playable(map_text(od, objects).as_bytes(), &Mods::none()).expect("test map loads");
    Judge::new(Arc::new(map))
}

fn step(j: &mut Judge, time: f64, cursor: Vec2, left: bool) -> Vec<Judgement> {
    let mut out = Vec::new();
    j.update(time, cursor, left, false, &mut out);
    out
}

/// A click on a lone circle at 1000 ms, `offset` ms after its start time (negative: early).
fn click_circle(od: &str, offset: f64) -> Option<(HitResult, f64)> {
    let mut j = judge_for(od, "256,192,1000,1,0");
    let c = Vec2::new(256.0, 192.0);
    assert!(step(&mut j, 500.0, c, false).is_empty());
    let out = step(&mut j, 1000.0 + offset, c, true);
    out.first().map(|j| (j.result, j.time_offset))
}

#[test]
fn fractional_od_hit_windows_bound_each_result() {
    // lazer: OsuHitWindows.SetDifficulty = Math.Floor(DifficultyRange(od, range)) - 0.5.
    // OD 5.5: great floor(50 - 30 * 0.1) - 0.5 = 46.5, ok 95.5, meh 144.5.
    let map = load_playable(map_text("5.5", "256,192,1000,1,0").as_bytes(), &Mods::none()).unwrap();
    let w = map.objects[0].hit_windows.expect("circle hit windows");
    assert_eq!((w.great, w.ok, w.meh, w.miss), (46.5, 95.5, 144.5, 400.0));

    for (offset, expected) in [
        (46.5, HitResult::Great),
        (46.501, HitResult::Ok),
        (95.5, HitResult::Ok),
        (95.501, HitResult::Meh),
        (144.5, HitResult::Meh),
        (144.501, HitResult::Miss),
        (-46.5, HitResult::Great),
        (-46.501, HitResult::Ok),
        (-95.5, HitResult::Ok),
        (-95.501, HitResult::Meh),
        (-144.5, HitResult::Meh),
        (-144.501, HitResult::Miss),
        (400.0, HitResult::Miss),
        (-400.0, HitResult::Miss),
    ] {
        let (result, time_offset) = click_circle("5.5", offset).unwrap_or_else(|| panic!("click at {offset} ms raised no judgement"));
        assert_eq!(result, expected, "OD 5.5 click at {offset} ms");
        assert!((time_offset - offset).abs() < 1e-6, "OD 5.5 click at {offset} ms: offset {time_offset}");
    }

    // A click before the miss window is only a shake; no judgement is applied.
    assert!(click_circle("5.5", -400.001).is_none(), "a click 400.001 ms early is outside every window");

    // Without a click, a circle is missed only once its meh window has strictly passed.
    let mut j = judge_for("5.5", "256,192,1000,1,0");
    let away = Vec2::new(0.0, 0.0);
    assert!(step(&mut j, 400.0, away, false).is_empty());
    assert!(step(&mut j, 1144.5, away, false).is_empty(), "144.5 ms after the start is still inside the meh window");
    let out = step(&mut j, 1144.501, away, false);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].result, HitResult::Miss);
    assert!((out[0].time_offset - 144.501).abs() < 1e-6, "miss offset {}", out[0].time_offset);

    // OD 7.3 is stored as f32 (7.300000190734863), which pushes DifficultyRange(OD, 100/150/200) just
    // below 82 and 127; Math.Floor gives ok 80.5 and meh 125.5 (great 35.5), not 81.5/126.5.
    let map = load_playable(map_text("7.3", "256,192,1000,1,0").as_bytes(), &Mods::none()).unwrap();
    let w = map.objects[0].hit_windows.expect("circle hit windows");
    assert_eq!((w.great, w.ok, w.meh), (35.5, 80.5, 125.5));
    for (offset, expected) in [
        (35.5, HitResult::Great),
        (35.501, HitResult::Ok),
        (80.5, HitResult::Ok),
        (80.501, HitResult::Meh),
        (125.5, HitResult::Meh),
        (125.501, HitResult::Miss),
    ] {
        let (result, _) = click_circle("7.3", offset).unwrap_or_else(|| panic!("OD 7.3 click at {offset} ms raised no judgement"));
        assert_eq!(result, expected, "OD 7.3 click at {offset} ms");
    }
}

#[test]
fn fractional_od_spinner_ticks_score_and_miss_at_its_end() {
    // OD 6.5, 1500 ms: clear RPM 150 + (225 - 150) * 0.3 = 172.5 -> 2.875 rps * 1.5 s = 4.3125 -> 4 spins required;
    // complete RPM 380 + (430 - 380) * 0.3 = 395 -> 6.58333 rps * 1.5 s = 9.875 -> 9, so 3 bonus spins.
    // total ticks = 3 + 4 + 2 = 9; the first SpinsRequiredForBonus = 6 are plain ticks, the last 3 bonus ticks.
    let map = Arc::new(load_playable(map_text("6.5", "256,192,1000,12,0,2500").as_bytes(), &Mods::none()).unwrap());
    let HitObjectKind::Spinner(sp) = &map.objects[0].kind else { panic!("expected a spinner"); };
    assert_eq!((sp.spins_required, sp.maximum_bonus_spins, sp.spins_required_for_bonus()), (4, 3, 6));
    assert_eq!(sp.ticks.len(), 9);
    assert!(sp.ticks[..6].iter().all(|t| !t.bonus));
    assert!(sp.ticks[6..].iter().all(|t| t.bonus));

    let centre = Vec2::new(256.0, 192.0);
    let at = |degrees: f32| {
        let a = degrees.to_radians();
        Vec2::new(centre.x + 100.0 * a.cos(), centre.y + 100.0 * a.sin())
    };

    // Seven full spins (2760 degrees): plain ticks 0..=5 are SmallBonus, the first bonus tick 6 is LargeBonus.
    let mut j = Judge::new(map.clone());
    assert!(step(&mut j, 500.0, at(0.0), false).is_empty());
    let mut all = Vec::new();
    let mut angle = 0.0f32;
    let mut t = 1000.0;
    for _ in 0..23 {
        angle += 120.0;
        t += 10.0;
        all.extend(step(&mut j, t, at(angle), true));
    }
    assert_eq!(all.len(), 7, "ticks confirmed by seven full spins: {all:?}");
    for (k, judged) in all.iter().enumerate() {
        assert_eq!((judged.index, judged.nested, judged.nested_index), (0, Some(NestedKind::SpinnerTick), Some(k)));
        assert_eq!(judged.result, if k < 6 { HitResult::SmallBonus } else { HitResult::LargeBonus });
        assert_eq!(judged.max_result, judged.result);
    }
    let view = j.spinner_view(0).expect("spinner view");
    assert_eq!(view.completed_spins, 7);
    assert!(view.progress_unclamped > 1.0);
    assert_eq!(view.progress, 1.0);
    assert_eq!((view.bonus_score, view.max_bonus_score), (50, 150));
    assert!(view.spinning);

    // The frame that reaches the end triggers the remaining two bonus ticks as IgnoreMiss, then the
    // spinner itself: Great at 0 offset (MaximumJudgementOffset is 0 for a spinner).
    while t < 2500.0 {
        t = (t + 16.0).min(2500.0);
        all.extend(step(&mut j, t, at(angle), true));
    }
    assert_eq!(all.len(), 10);
    for (k, judged) in all.iter().enumerate().take(7) {
        assert_eq!((judged.nested_index, judged.result, judged.max_result), (Some(k), if k < 6 { HitResult::SmallBonus } else { HitResult::LargeBonus }, if k < 6 { HitResult::SmallBonus } else { HitResult::LargeBonus }));
    }
    for (judged, k) in all[7..9].iter().zip(7..9) {
        assert_eq!((judged.nested, judged.nested_index), (Some(NestedKind::SpinnerTick), Some(k)));
        assert_eq!((judged.result, judged.max_result), (HitResult::IgnoreMiss, HitResult::LargeBonus));
    }
    let spinner = &all[9];
    assert_eq!((spinner.index, spinner.nested, spinner.nested_index), (0, None, None));
    assert_eq!((spinner.result, spinner.max_result, spinner.time_offset), (HitResult::Great, HitResult::Great, 0.0));

    let score = j.score();
    assert_eq!(score.count(HitResult::Great), 1);
    assert_eq!(score.count(HitResult::SmallBonus), 6);
    assert_eq!(score.count(HitResult::LargeBonus), 1);
    assert_eq!(score.count(HitResult::IgnoreMiss), 2);
    assert_eq!((score.combo, score.max_combo), (1, 1));
    assert!((score.accuracy() - 1.0).abs() < 1e-12, "accuracy {}", score.accuracy());
    // Spinner ticks are bonus score only: 6 * 10 + 1 * 50 = 110 on top of the standardised million.
    assert_eq!(score.total_score_without_mods(), 1_000_110);
    assert_eq!(score.total_score(), 1_000_110);

    // With no spin, all 9 ticks are IgnoreMiss (plain ticks max SmallBonus, bonus ticks max LargeBonus)
    // and the spinner is a Miss at offset 0 with no accuracy or bonus score.
    let mut idle = Judge::new(map);
    assert!(step(&mut idle, 500.0, at(0.0), false).is_empty());
    let mut quiet = Vec::new();
    let mut t: f64 = 500.0;
    while t < 2500.0 {
        t = (t + 16.0).min(2500.0);
        quiet.extend(step(&mut idle, t, at(0.0), false));
    }
    assert_eq!(quiet.len(), 10);
    for (k, judged) in quiet[..9].iter().enumerate() {
        assert_eq!((judged.nested, judged.nested_index), (Some(NestedKind::SpinnerTick), Some(k)));
        assert_eq!(judged.result, HitResult::IgnoreMiss);
        assert_eq!(judged.max_result, if k < 6 { HitResult::SmallBonus } else { HitResult::LargeBonus });
    }
    assert_eq!((quiet[9].result, quiet[9].max_result, quiet[9].time_offset), (HitResult::Miss, HitResult::Great, 0.0));
    assert_eq!(idle.score().count(HitResult::IgnoreMiss), 9);
    assert_eq!(idle.score().count(HitResult::Miss), 1);
    assert_eq!(idle.score().accuracy(), 0.0);
    assert_eq!(idle.score().total_score_without_mods(), 0);
}

#[test]
fn spun_out_spinner_across_a_frame_gap_matches_sixtieth_passes_with_a_rate_mod() {
    // OD 6.5 and 4000 ms: spins required 2.875 * 4 = 11.5 -> 11; max 6.58333 * 4 = 26.333 -> 26,
    // so 13 plain ticks (max SmallBonus) then 13 bonus ticks (max LargeBonus); 26 ticks in total.
    let map = Arc::new(load_playable(map_text("6.5", "256,192,1000,12,0,5000").as_bytes(), &Mods::from_codes("SO+DT").unwrap()).unwrap());
    let HitObjectKind::Spinner(sp) = &map.objects[0].kind else { panic!("expected a spinner"); };
    assert_eq!((sp.spins_required, sp.maximum_bonus_spins, sp.ticks.len()), (11, 13, 26));

    let c = Vec2::new(356.0, 192.0);
    let mut gap = Judge::new(map.clone());
    let mut gap_out = Vec::new();
    assert_eq!(gap.update_stepped(500.0, c, false, false, &mut gap_out), 1);
    let passes = gap.update_stepped(5200.0, c, false, false, &mut gap_out);

    // The same passes generated by hand with lazer's FrameStabilityContainer.applyFrameStability.
    let mut dense = Judge::new(map);
    let mut dense_out = step(&mut dense, 500.0, c, false);
    let mut t: f64 = 500.0;
    let threshold = SIXTY_FRAME_TIME * (1.2f32 as f64);
    let mut dense_passes = 0;
    while t < 5200.0 {
        let next = if (t - 5200.0).abs() > threshold { (t + SIXTY_FRAME_TIME).min(5200.0) } else { 5200.0 };
        dense_out.extend(step(&mut dense, next, c, false));
        t = next;
        dense_passes += 1;
    }
    assert_eq!(passes, dense_passes);
    assert_eq!(gap_out, dense_out, "stepped gap and 1/60 passes disagree on the spinner");
    assert_eq!(gap.now(), 5200.0);
    assert!(gap.all_judged());

    // Spun Out turns at 1.01 * 11 spins over the spinner duration in map time; half-open spinnable
    // passes leave it just over 11 completed spins, below 12 and below the bonus tick requirement (13).
    let view = gap.spinner_view(0).expect("spinner view");
    assert_eq!(view.completed_spins, 11);
    assert_eq!(view.progress, 1.0);
    assert_eq!((view.bonus_score, view.max_bonus_score), (0, 650));

    let score = gap.score();
    assert_eq!(score.count(HitResult::Great), 1);
    assert_eq!(score.count(HitResult::SmallBonus), 11);
    assert_eq!(score.count(HitResult::LargeBonus), 0);
    assert_eq!(score.count(HitResult::IgnoreMiss), 15);
    assert!((score.accuracy() - 1.0).abs() < 1e-12);
    assert_eq!(score.total_score_without_mods(), 1_000_110);
    assert!(gap.health().is_finite() && dense.health().is_finite());
    assert_eq!(gap.health(), dense.health());
    assert_eq!(gap.score(), dense.score());
}

#[test]
fn simultaneous_and_close_circles_follow_start_time_ordering() {
    // Upstream TestSceneStartTimeOrderedHitPolicy.TestClickSecondCircleAtFirstCircleTime:
    // C1 and C2 at 1500 and 1600; clicking C2 exactly at C1's start time is allowed, and
    // HandleHit misses C1 (start 1500 < 1600) in the same pass, before C2's result.
    let mut j = judge_for("5", "100,100,1500,1,0\n400,300,1600,1,0");
    let c2 = Vec2::new(400.0, 300.0);
    assert!(step(&mut j, 1400.0, c2, false).is_empty());
    let out = step(&mut j, 1500.0, c2, true);
    assert_eq!(out.len(), 2, "{out:?}");
    assert_eq!((out[0].index, out[0].result, out[0].time_offset), (0, HitResult::Miss, 0.0));
    assert_eq!((out[1].index, out[1].result), (1, HitResult::Meh));
    assert!((out[1].time_offset + 100.0).abs() < 1e-9, "{}", out[1].time_offset);

    // Objects 0.25 ms apart: a click at C2's start (which is after C1's) is not blocked, and
    // HandleHit still misses C1 even though only 0.25 ms has passed since it started.
    let mut j = judge_for("5", "100,100,2000,1,0\n400,300,2000.25,1,0");
    assert!(step(&mut j, 1700.0, c2, false).is_empty());
    let out = step(&mut j, 2000.0, c2, true);
    assert_eq!(out.len(), 2, "{out:?}");
    assert_eq!((out[0].index, out[0].result, out[0].time_offset), (0, HitResult::Miss, 0.0));
    assert_eq!((out[1].index, out[1].result), (1, HitResult::Great));
    assert!((out[1].time_offset + 0.25).abs() < 1e-9, "{}", out[1].time_offset);

    // Same start time: hitting C2 early must not miss C1 (HandleHit only misses objects with a
    // strictly earlier start time). C1 stays unjudged until its own meh window passes.
    let mut j = judge_for("5", "100,100,3000,1,0\n400,300,3000,1,0");
    assert!(step(&mut j, 2500.0, c2, false).is_empty());
    let out = step(&mut j, 2995.0, c2, true);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!((out[0].index, out[0].result), (1, HitResult::Great));
    assert!((out[0].time_offset + 5.0).abs() < 1e-9, "{}", out[0].time_offset);
    assert!(j.object_result(0).is_none(), "a simultaneous circle is not force-missed");
    assert!(step(&mut j, 2996.0, c2, false).is_empty());
    let out = step(&mut j, 3150.0, c2, false);
    assert_eq!(out.len(), 1, "{out:?}");
    assert_eq!((out[0].index, out[0].result), (0, HitResult::Miss));
    assert!((out[0].time_offset - 150.0).abs() < 1e-9, "{}", out[0].time_offset);
}
