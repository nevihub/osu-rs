//! The pure practice choices over a replay analysis (mistake seeks, "practice this", the
//! hit-error readout line), checked against values worked out by hand (osu-rs's own tools, no
//! lazer oracle). The app-side holder tests stay in `osu-app`'s `replay_stats.rs`.
//!
//! The map is the hand-encoded one from `replay_analysis.rs` (beat 500 ms, OD 5): a circle at
//! 1000, a slider at 2000 (head 2000, tick 2500, tail 3000), then circles at 4000, 4500, 5000,
//! 6000 and 7000. First object 1000, last end 7000; AR 5 preempt 1200 ms, so the play's lead-in
//! (first object − max(2000, preempt), never past 0) is -1000 ms.
//!
//! The hand-encoded play: slider tick missed at 2500 (a slider break), Ok (+60 at 2×, i.e. +30)
//! at 4000, Meh (-10) at 5000, circle missed at 7000; timed hits at -40 (1000), +20 (2000 head),
//! +30 (4000), +10 (4500), -10 (5000), +50 (6000). Mistakes are therefore 2500 and 7000 only.

use osu_practice::replay_analysis::{HitErrorStats, ReplayAnalysis};
use osu_practice::replay_stats::{mistake_seek_target, practice_section_for, readout_text};
use osu_core::{load_playable, Mods};
use osu_judge::{HitResult, Judgement, JudgementScore, NestedKind};

const MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n100,100,1000,1,0\n100,200,2000,2,0,L|380:200,1,280\n480,100,4000,1,0\n480,100,4500,1,0\n480,100,5000,1,0\n480,100,6000,1,0\n480,100,7000,1,0\n";

fn judgement(index: usize, nested: Option<NestedKind>, time: f64, result: HitResult, max_result: HitResult, offset: f64, rate: f64) -> Judgement {
    Judgement {
        index,
        nested,
        nested_index: None,
        time,
        end_time: time,
        time_offset: offset,
        result,
        max_result,
        total_score: 0,
        combo: 0,
        health_before: 0.0,
        health_change: 0.0,
        health: 0.0,
        gameplay_rate: rate,
        position: None,
        score: JudgementScore::default(),
    }
}

fn hand_analysis() -> ReplayAnalysis {
    let map = load_playable(MAP.as_bytes(), &Mods::none()).unwrap();
    let judgements = vec![
        judgement(0, None, 1000.0, HitResult::Great, HitResult::Great, -40.0, 1.0),
        judgement(1, Some(NestedKind::Head), 2000.0, HitResult::Great, HitResult::Great, 20.0, 1.0),
        judgement(1, Some(NestedKind::Tick), 2500.0, HitResult::LargeTickMiss, HitResult::LargeTickHit, 0.0, 1.0),
        judgement(1, Some(NestedKind::Tail), 3000.0, HitResult::IgnoreMiss, HitResult::SliderTailHit, 0.0, 1.0),
        judgement(1, None, 2000.0, HitResult::IgnoreHit, HitResult::IgnoreHit, 0.0, 1.0),
        judgement(2, None, 4000.0, HitResult::Ok, HitResult::Great, 60.0, 2.0),
        judgement(3, None, 4500.0, HitResult::Great, HitResult::Great, 10.0, 1.0),
        judgement(4, None, 5000.0, HitResult::Meh, HitResult::Great, -10.0, 1.0),
        judgement(5, None, 6000.0, HitResult::Great, HitResult::Great, 50.0, 1.0),
        judgement(6, None, 7000.0, HitResult::Miss, HitResult::Great, 180.0, 1.0),
    ];
    ReplayAnalysis::from_judgements(&map, judgements)
}

/// The hand map's lead-in (first object 1000 minus max(2000, preempt 1200), capped at 0 from
/// below), as the app's `Playfield::lead_in_ms` computes it (checked app-side).
const LEAD_IN: f64 = -1000.0;

#[test]
fn mistake_seeks_land_a_second_before_the_mistake() {
    let a = hand_analysis();
    let earliest = LEAD_IN;
    let next = |t, small| mistake_seek_target(&a, t, true, small, earliest);
    let prev = |t, small| mistake_seek_target(&a, t, false, small, earliest);
    // Mistakes at 2500 (slider break) and 7000 (miss); the seek lands 1000 ms before.
    assert_eq!(next(0.0, false), Some(1500.0), "next from 0: the 2500 break, a second early");
    assert_eq!(next(2500.0, false), Some(6000.0), "the break at exactly t is skipped; next is the 7000 miss");
    assert_eq!(next(7000.0, false), None, "at the last mistake: nothing");
    assert_eq!(prev(7000.0, false), Some(1500.0), "previous from 7000: the 2500 break");
    assert_eq!(prev(2500.0, false), None, "the break at exactly t is skipped going back too");
    assert_eq!(prev(0.0, false), None);
    // Shift widens to the 100 at 4000 and the 50 at 5000.
    assert_eq!(next(2500.0, true), Some(3000.0), "Shift from 2500: the 100 at 4000, a second early");
    assert_eq!(prev(5000.0, true), Some(3000.0), "Shift back from 5000: the 100 at 4000 (the 50 at t is skipped)");
    assert_eq!(next(4000.0, true), Some(4000.0), "Shift from the 100: the 50 at 5000, a second early");
}

#[test]
fn a_seek_target_never_goes_below_the_lead_in() {
    // A play whose only event is a miss on the very first circle (1000): the raw target is
    // 1000 - 1000 = 0, which is above the lead-in (-1000) and must stay there.
    let map = load_playable(MAP.as_bytes(), &Mods::none()).unwrap();
    let a = ReplayAnalysis::from_judgements(&map, vec![judgement(0, None, 1000.0, HitResult::Miss, HitResult::Great, 180.0, 1.0)]);
    assert_eq!(mistake_seek_target(&a, 0.0, true, false, LEAD_IN), Some(0.0));
    // The clamp itself, with a later bound passed in place of the lead-in: 0 is raised to it.
    assert_eq!(mistake_seek_target(&a, 0.0, true, false, 500.0), Some(500.0));
}

#[test]
fn practice_this_takes_the_nearest_mistake_section_clamped_to_the_map() {
    let a = hand_analysis();
    // Section around a mistake at t is (t - 2000 clamped to the first object 1000,
    // t + 1000 clamped to the last end 7000).
    assert_eq!(practice_section_for(&a, 6500.0), Some((1000.0, 3500.0)), "last mistake at or before 6500 is the 2500 break: 500 clamped to 1000, 3500");
    assert_eq!(practice_section_for(&a, 7200.0), Some((5000.0, 7000.0)), "at 7200 the 7000 miss: 8000 clamped to the last end 7000");
    assert_eq!(practice_section_for(&a, 2500.0), Some((1000.0, 3500.0)), "exactly on the break counts as at-or-before");
    assert_eq!(practice_section_for(&a, 0.0), Some((1000.0, 3500.0)), "before every mistake: the next one");
    // No mistake in the play: nothing to practise.
    let clean = ReplayAnalysis::from_judgements(&load_playable(MAP.as_bytes(), &Mods::none()).unwrap(), vec![judgement(0, None, 1000.0, HitResult::Great, HitResult::Great, 0.0, 1.0)]);
    assert_eq!(practice_section_for(&clean, 5000.0), None);
}

#[test]
fn the_readout_text_matches_the_hand_worked_numbers() {
    // The line's own shape, with the brief's example numbers.
    let global = HitErrorStats { count: 9, mean_ms: Some(2.1), unstable_rate: Some(123.4) };
    let local = HitErrorStats { count: 3, mean_ms: Some(-4.2), unstable_rate: Some(98.7) };
    assert_eq!(readout_text(&global, &local), "UR 123.4 (last 1 s 98.7) · mean +2.1 ms");
    // From the hand-encoded play at 5000 (see the file doc): global errors -40, +20, +30, +10,
    // -10 -> mean 2, variance 616, UR 10*sqrt(616) = 248.2 (rounded); the last second holds
    // only +10/-10 -> UR 100.
    let a = hand_analysis();
    assert_eq!(readout_text(&a.global_hit_errors_at(5000.0), &a.local_hit_errors_at(5000.0)), "UR 248.2 (last 1 s 100.0) · mean +2.0 ms");
    // Before the first hit (1000): dashes everywhere.
    assert_eq!(readout_text(&a.global_hit_errors_at(999.0), &a.local_hit_errors_at(999.0)), "UR - (last 1 s -) · mean -");
}
