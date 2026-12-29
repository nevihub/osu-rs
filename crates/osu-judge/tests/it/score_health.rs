//! Score and health rules that can be worked out by hand from lazer's source, on tiny maps written inline.
//! (The comparison with lazer's own numbers is in `golden_judge.rs`.)

use std::sync::Arc;

use osu_core::{load_playable, Difficulty, Mods, Vec2};
use osu_judge::{score_multiplier, HitResult, Judge, Judgement};

fn map_text(hp: f32, objects: &str) -> String {
    format!(
        "osu file format v14\n\n[General]\nMode: 0\n\n[Difficulty]\nHPDrainRate:{hp}\nCircleSize:4\nOverallDifficulty:5\nApproachRate:9\n\
         SliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,600,4,2,0,100,1,0\n\n[HitObjects]\n{objects}\n"
    )
}

fn judge_for(hp: f32, objects: &str) -> Judge {
    Judge::new(Arc::new(load_playable(map_text(hp, objects).as_bytes(), &Mods::default()).expect("test map loads")))
}

fn judge_with_mods(hp: f32, objects: &str, codes: &str) -> Judge {
    Judge::new(Arc::new(load_playable(map_text(hp, objects).as_bytes(), &Mods::from_codes(codes).expect("mods parse")).expect("test map loads")))
}

fn step(j: &mut Judge, time: f64, left: bool) -> Vec<Judgement> {
    let mut out = Vec::new();
    j.update(time, Vec2::new(256.0, 192.0), left, false, &mut out);
    out
}

/// Frames of 16 ms from `from` (exclusive) up to `to` (inclusive), nothing pressed; every judgement raised on the way.
fn advance(j: &mut Judge, from: f64, to: f64) -> Vec<Judgement> {
    let mut out = Vec::new();
    let mut t = from;
    while t < to {
        t = (t + 16.0).min(to);
        j.update(t, Vec2::new(256.0, 192.0), false, false, &mut out);
    }
    out
}

/// `n` circles at 1000, 2000, ... all at the centre, each starting a new combo.
fn circles(n: usize) -> String {
    (1..=n).map(|i| format!("256,192,{},5,0", i * 1000)).collect::<Vec<_>>().join("\n")
}

#[test]
fn a_single_perfect_circle_scores_a_million() {
    // lazer: ComputeTotalScore(1, 1, 0) = 500000 * 1 + 500000 * 1 with accuracy 1 and both progresses 1.
    let mut j = judge_for(5.0, "256,192,1000,1,0");
    assert_eq!(j.score().total_score(), 0, "nothing judged yet");
    assert_eq!(j.score_setup().maximum_total_score, 1_000_000);
    assert_eq!(j.score_setup().maximum_combo, 1);

    step(&mut j, 500.0, false);
    let out = step(&mut j, 1000.0, true);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].result, HitResult::Great);
    assert_eq!(out[0].total_score, 1_000_000);
    assert_eq!(out[0].combo, 1);
    assert_eq!(j.score().total_score(), 1_000_000);
    // a lone object has no drain and a Great adds 0.03 to a full bar
    assert_eq!(j.health_setup().drain_rate, 0.0);
    assert_eq!(out[0].health, 1.0);
    assert_eq!(out[0].health_change, 0.03);
}

#[test]
fn half_the_combo_and_all_the_accuracy() {
    // Two circles, the first hit Great, the second missed: accuracy 300 / 600.
    // combo portion: 300 * sqrt(1) of a maximum 300 * sqrt(1) + 300 * sqrt(2); the miss adds 0 to the combo portion
    // (a miss is scorable: base score of its MAX result times sqrt(combo after = 0) = 0).
    let mut j = judge_for(5.0, &circles(2));
    step(&mut j, 500.0, false);
    let first = step(&mut j, 1000.0, true);
    assert_eq!(first[0].result, HitResult::Great);
    let out = advance(&mut j, 1000.0, 2450.0);
    assert_eq!(out[0].result, HitResult::Miss);

    let max_combo_portion = 300.0 + 300.0 * 2.0_f64.sqrt();
    let combo_progress = 300.0 / max_combo_portion;
    // both objects have been judged, so the accuracy progress is 2 / 2
    let accuracy = 300.0 / 600.0;
    let expected = (500000.0 * accuracy * combo_progress + 500000.0 * f64::powf(accuracy, 5.0) * 1.0).round_ties_even() as i64;
    assert_eq!(out[0].total_score, expected);
    assert_eq!(j.score().accuracy(), 0.5);
    assert_eq!(out[0].combo, 0);
}

#[test]
fn the_gap_crossing_a_break_costs_no_drain_but_keeps_absolute_setup_times() {
    let text = map_text(5.0, "256,192,1000,1,0\n256,192,2000,1,0\n256,192,7000,1,0\n256,192,8000,1,0");
    let mut map = load_playable(text.as_bytes(), &Mods::default()).unwrap();
    map.breaks.push(osu_core::BreakPeriod { start_time: 2500.0, end_time: 6500.0 });
    let with_break = Judge::new(Arc::new(map));
    let compressed = judge_for(5.0, "256,192,1000,1,0\n256,192,2000,1,0\n256,192,2000,1,0\n256,192,3000,1,0");
    let setup = with_break.health_setup();
    assert_eq!(setup.first_increase_time, 1000.0);
    assert_eq!(setup.last_increase_time, 8000.0);
    assert_eq!(setup.drain_rate, compressed.health_setup().drain_rate);
}

#[test]
fn drain_runs_between_the_first_and_the_last_object_only() {
    let mut j = judge_for(5.0, &circles(3));
    let rate = j.health_setup().drain_rate;
    assert!(rate > 0.0);
    assert_eq!(j.health_setup().drain_start_time, 1000.0);

    step(&mut j, 0.0, false);
    assert_eq!(j.health(), 1.0, "no drain before the first object");
    // (inside the first circle's meh window: a later time would also miss it)
    step(&mut j, 1100.0, false);
    assert!((j.health() - (1.0 - rate * 100.0)).abs() < 1e-15);
    // time never goes backwards: the same time again drains nothing more
    let before = j.health();
    step(&mut j, 1100.0, false);
    assert_eq!(j.health(), before);
}

#[test]
fn a_miss_costs_the_difficulty_range_of_hp() {
    // lazer: OsuHealthProcessor.getHealthIncreaseFor: Miss at HP 5 is -0.125, at HP 10 -0.2, at HP 0 -0.03.
    for (hp, expected) in [(5.0, -0.125), (10.0, -0.2), (0.0, -0.03)] {
        let mut j = judge_for(hp, &circles(2));
        step(&mut j, 0.0, false);
        let out = advance(&mut j, 0.0, 1450.0);
        assert_eq!(out[0].result, HitResult::Miss);
        assert_eq!(out[0].health_change, expected, "hp {hp}");
        assert!((out[0].health - (out[0].health_before + expected).max(0.0)).abs() < 1e-15);
    }
}

#[test]
fn failing_is_reported_and_only_enforced_when_asked() {
    for enforce in [false, true] {
        let mut j = judge_for(10.0, &circles(10));
        j.set_enforce_fail(enforce);
        assert!(j.would_have_failed().is_none());

        step(&mut j, 0.0, false);
        let mut all = Vec::new();
        all.extend(advance(&mut j, 0.0, 10_450.0));

        assert_eq!(all.len(), 10);
        assert!(all.iter().all(|x| x.result == HitResult::Miss));

        // 1 - 0.2 each (plus drain): the bar is gone after the fifth miss at the latest
        let fail = j.would_have_failed().expect("the play would have failed");
        assert!(fail.judgement <= 4, "{fail:?}");
        assert!(all[fail.judgement].health < 1e-7);
        assert!(all[..fail.judgement].iter().all(|x| x.health > 1e-7));
        // a miss is raised once the pass is beyond the Meh window of the circle (149.5 ms at OD 5)
        let circle_time = all[fail.judgement].time;
        assert!(fail.time > circle_time + 149.5 && fail.time < circle_time + 400.0, "{fail:?}");
        assert_eq!(j.is_failed(), enforce);

        if enforce {
            // results after the failure change neither health nor score
            let frozen = &all[fail.judgement];
            for later in &all[fail.judgement + 1..] {
                assert_eq!(later.health, frozen.health);
                assert_eq!(later.health_change, 0.0);
                assert_eq!(later.total_score, frozen.total_score);
            }
            assert_eq!(j.score().count(HitResult::Miss) as usize, fail.judgement + 1);
        } else {
            assert_eq!(j.score().count(HitResult::Miss), 10);
        }

        j.reset();
        assert!(j.would_have_failed().is_none());
        assert!(!j.is_failed());
        assert_eq!(j.health(), 1.0);
        assert_eq!(j.score().total_score(), 0);
    }
}

#[test]
fn the_last_result_of_a_combo_gives_a_bonus() {
    // lazer: OsuHealthProcessor: the last object of a combo (the one before a new combo) adds 0.07 after a perfect
    // combo. The first circle starts a combo, the second starts the next one, so the first is last in its combo.
    let mut j = judge_for(5.0, "256,192,1000,5,0\n256,192,2000,5,0");
    step(&mut j, 500.0, false);
    let a = step(&mut j, 1000.0, true);
    assert!((a[0].health_change - (0.03 + 0.07)).abs() < 1e-15, "{}", a[0].health_change);
}

#[test]
fn nested_objects_carry_their_index() {
    // a slider with a tick and a repeat: head 0, tick 1, repeat 2, tail 3 (sorted by time)
    let mut j = judge_for(5.0, "256,192,1000,2,0,L|356:192,2,140");
    step(&mut j, 500.0, false);
    let mut all = Vec::new();
    all.extend(step(&mut j, 1000.0, true));
    for t in (1016..=2200).step_by(16) {
        all.extend(step(&mut j, t as f64, true));
    }
    let nested: Vec<(Option<usize>, Option<osu_judge::NestedKind>)> = all.iter().map(|x| (x.nested_index, x.nested)).collect();
    assert!(nested.iter().any(|(i, k)| *i == Some(0) && *k == Some(osu_judge::NestedKind::Head)), "{nested:?}");
    assert!(all.iter().filter(|x| x.nested.is_none()).all(|x| x.nested_index.is_none()));
    assert!(all.iter().filter(|x| x.nested.is_some()).all(|x| x.nested_index.is_some()));
}

#[test]
fn score_multipliers_of_the_mods() {
    // lazer: OsuScoreMultiplierCalculatorV2
    let d = Difficulty::default();
    let m = |codes: &str| score_multiplier(&Mods::from_codes(codes).unwrap(), &d);
    assert_eq!(m("NM"), 1.0);
    assert_eq!(m("HR"), 1.09);
    assert_eq!(m("EZ"), 0.8);
    assert_eq!(m("HD"), 1.04);
    assert_eq!(m("DT"), 1.23);
    assert!((m("HT") - 0.55).abs() < 1e-12);
    assert_eq!(m("HR+DT"), 1.09 * 1.23);
    // lazer: OsuScoreMultiplierCalculatorV2.hiddenMultiplier: Hidden with OnlyFadeApproachCircles is 1.02, not 1.04
    assert!((m("HD:OnlyFadeApproachCircles=true") - 1.02).abs() < 1e-12, "HD only-fade: {}", m("HD:OnlyFadeApproachCircles=true"));
    assert_eq!(m("HD:OnlyFadeApproachCircles=false"), 1.04);
    // lazer: OsuScoreMultiplierCalculatorV2.flashlightMultiplier: 1.2 at defaults, less for a bigger flashlight or without combo-based size.
    // No FL golden exists in reference/golden, so these numbers are lazer's formula read in the source (see the report).
    assert!((m("FL") - 1.2).abs() < 1e-12, "FL default: {}", m("FL"));
    assert!((m("FL:ComboBasedSize=false") - 1.04).abs() < 1e-12, "FL no combo size: {}", m("FL:ComboBasedSize=false"));
    assert!((m("FL:SizeMultiplier=1.5") - 1.1).abs() < 1e-12, "FL size 1.5: {}", m("FL:SizeMultiplier=1.5"));
    assert!((m("FL:SizeMultiplier=1.5;ComboBasedSize=false") - 1.02).abs() < 1e-12, "FL size 1.5 no combo: {}", m("FL:SizeMultiplier=1.5;ComboBasedSize=false"));
    assert!((m("FL:SizeMultiplier=2") - 1.02).abs() < 1e-12, "FL size 2 clamps: {}", m("FL:SizeMultiplier=2"));
    assert!((m("FL:SizeMultiplier=0.5") - 1.2).abs() < 1e-12, "FL size 0.5 clamps: {}", m("FL:SizeMultiplier=0.5"));
    assert!((m("FL:SizeMultiplier=0.5;ComboBasedSize=false") - 1.04).abs() < 1e-12);
    // Blinds still wins over Hidden (lazer: Combination<Hidden, Blinds> 1.24)
    assert_eq!(m("HD:OnlyFadeApproachCircles=true+BL"), 1.24);
    // lazer: OsuScoreMultiplierCalculatorV2 Single<OsuModTraceable> 1.02; Combination<Traceable, Blinds> is Blinds' 1.24 alone
    assert!((m("TC") - 1.02).abs() < 1e-12, "TC: {}", m("TC"));
    assert_eq!(m("TC+BL"), 1.24);
}

#[test]
fn easy_lives_are_spent_before_no_fail_suppresses_the_failure() {
    // lazer: Player.CheckModsAllowFailure calls IApplicableFailOverride.PerformFail in GameplayState.Mods order
    // with All(). SelectedMods keep OsuRuleset.GetModsFor(DifficultyReduction) order (OsuModEasy before
    // OsuModNoFail): ModSelectOverlay.updateFromExternalSelection rebuilds them in AllAvailableMods order, and
    // OsuRuleset.ConvertFromLegacyMods yields Easy before No Fail too. ModEasyWithExtraLives.PerformFail refills
    // health to 1, spends a retry and returns false while retries remain, short-circuiting All() before
    // ModNoFail.PerformFail (false). Once the retries are gone Easy returns true and No Fail's false still
    // stops the play from failing.
    let mut nf = judge_with_mods(5.0, &circles(30), "EZ+NF");
    let nf_results = advance(&mut nf, 0.0, 31_000.0);
    let fail = nf.would_have_failed().expect("EZ+NF records the fail condition once Easy's lives are gone");
    assert_eq!(nf.extra_lives_left(), 0, "EZ+NF should spend both Easy lives before No Fail runs, health {}", nf.health());
    assert_eq!(nf.health(), 0.0, "after both Easy lives are spent health stays drained");
    let refills: Vec<usize> = nf_results.iter().enumerate().filter(|(_, j)| j.health == 1.0 && j.health_change < 0.0 && j.health_before + j.health_change < 1e-7).map(|(i, _)| i).collect();
    assert_eq!(refills.len(), 2, "EZ+NF should refill health twice, at {refills:?}");
    assert!(refills.iter().all(|&i| i < fail.judgement), "the lives are spent before the recorded fail moment: {refills:?} vs {}", fail.judgement);
    assert!(nf_results[..fail.judgement].iter().all(|j| j.health > 0.0), "no earlier result is an unrefilled fail condition");
    assert!(nf_results[fail.judgement].health < 1e-7, "the fail condition after both lives drained health to zero: {}", nf_results[fail.judgement].health);

    // No Fail still stops enforcement from failing the play after Easy's lives are gone.
    let mut enforced = judge_with_mods(5.0, &circles(30), "EZ+NF");
    enforced.set_enforce_fail(true);
    let enforced_results = advance(&mut enforced, 0.0, 31_000.0);
    assert_eq!(enforced.extra_lives_left(), 0);
    assert_eq!(enforced.health(), 0.0);
    assert!(enforced.would_have_failed().is_some());
    assert!(!enforced.is_failed(), "No Fail prevents failing");
    assert_eq!(enforced_results.len(), nf_results.len());

    // control: Easy alone spends the same lives and then fails for real once failure is enforced
    let mut ez = judge_with_mods(5.0, &circles(30), "EZ");
    ez.set_enforce_fail(true);
    let ez_results = advance(&mut ez, 0.0, 31_000.0);
    assert_eq!(ez.extra_lives_left(), 0, "EZ alone should have spent both lives");
    let ez_fail = ez.would_have_failed().expect("EZ alone should record the fail moment once lives are gone");
    assert!(ez.is_failed(), "EZ alone fails once its lives are gone");
    assert_eq!((ez_fail.judgement, ez_fail.time), (fail.judgement, fail.time), "both plays fail at the same judgement");
    let ez_refills: Vec<usize> = ez_results.iter().enumerate().filter(|(_, j)| j.health == 1.0 && j.health_change < 0.0 && j.health_before + j.health_change < 1e-7).map(|(i, _)| i).collect();
    assert_eq!(ez_refills, refills, "Easy and Easy+No Fail spend the same lives at the same results");
}

#[test]
fn the_classic_score_comes_from_the_basic_judgement_count() {
    // lazer: ScoreInfoExtensions.convertStandardisedToClassic (ruleset 0): (count^2 * 32.57 + 100000) * score / 1e6, rounded half to even.
    // Two circles and a slider: the circles and the slider head are basic (Great), the tail and the slider itself are not.
    let mut j = judge_for(5.0, "256,192,1000,1,0\n256,192,2000,1,0\n256,192,3000,2,0,L|300:192,1,100");
    assert_eq!(j.score_setup().max_basic_judgements, 3);
    assert_eq!(j.score().classic_score(), 0);
    assert_eq!(osu_judge::classic_score(1_000_000, 3), 100_293); // 9 * 32.57 + 100000 = 100293.13
    assert_eq!(osu_judge::classic_score(0, 3), 0);
    // Math.Round rounds half to even: 100000 * 5 / 1e6 = 0.5 -> 0, 100000 * 15 / 1e6 = 1.5 -> 2
    assert_eq!(osu_judge::classic_score(5, 0), 0);
    assert_eq!(osu_judge::classic_score(15, 0), 2);
    step(&mut j, 500.0, false);
    step(&mut j, 1000.0, true);
    assert_eq!(j.score().classic_score(), osu_judge::classic_score(j.score().total_score(), 3));
    assert_eq!(j.score().display_score(false), j.score().total_score());
    assert_eq!(j.score().display_score(true), j.score().classic_score());
}
