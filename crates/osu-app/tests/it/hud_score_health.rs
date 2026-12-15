//! The score and the health the HUD shows are the judge's, and so lazer's.
//!
//! Four golden replays are driven through `PlayMode` pass by pass. After every pass the numbers the HUD reads
//! (`PlayMode::stats`) must equal lazer's: the total score after the last judgement raised so far and the health after
//! the pass, both from the oracle's judge file. At the end and at three moments in between the animated parts (the
//! rolling score counter, the health fill of both looks) are run to their rest and must show the same numbers.
//! A last case turns failing on and checks the moment the play stops against the file's `would_fail`.

use osu_app::hud_anim::{format_score, HealthAnim, Roll};
use osu_app::input::{InputFrame, Judging};
use osu_app::play::PlayMode;
use osu_core::{load_playable, Mods};
use osu_judge::golden::{parse_frames, parse_judge};
use osu_judge::replay_inputs_at;
use std::sync::Arc;
use crate::common::{root, read_json};

struct Case {
    inputs: Vec<osu_judge::ReplayFrame>,
    judge: osu_judge::golden::JudgeFile,
    map: Arc<osu_core::PlayableBeatmap>,
}

fn load(map_name: &str, mods: &str, profile: &str) -> Case {
    let golden = root().join("reference/golden");
    let judge = parse_judge(&read_json(&golden.join(format!("{map_name}.{mods}.{profile}.judge.json")))).unwrap();
    let frames_path = if profile == "auto" {
        golden.join(format!("{map_name}.{mods}.autoplay.json"))
    } else {
        golden.join(format!("{map_name}.{mods}.{profile}.frames.json"))
    };
    let frames = parse_frames(&read_json(&frames_path)).unwrap().frames;
    let passes = judge.passes.clone().expect("the judge file records its passes");
    let bytes = std::fs::read(root().join("reference/maps").join(format!("{map_name}.osu"))).unwrap();
    let map = Arc::new(load_playable(&bytes, &Mods::from_codes(&judge.mods).unwrap()).unwrap());
    Case { inputs: replay_inputs_at(&frames, &passes), judge, map }
}

fn input_of(f: &osu_judge::ReplayFrame) -> InputFrame {
    InputFrame { cursor: [f.x, f.y], mouse_seen: true, z: f.left, x: f.right, mouse_left: false, mouse_right: false }
}

fn check(map_name: &str, mods: &str, profile: &str) {
    let case = load(map_name, mods, profile);
    let sh = case.judge.score_health.as_ref().expect("the judge file has score and health");
    let n = case.inputs.len();
    assert_eq!(sh.pass_health.len(), n, "one health value per pass");
    let marks = [n / 4, n / 2, 3 * n / 4, n - 1];
    let name = format!("{map_name}.{mods}.{profile}");
    let mut play = PlayMode::new(Arc::clone(&case.map));
    let (mut rec, mut expect_score, mut checked) = (0usize, 0i64, 0);
    for (k, f) in case.inputs.iter().enumerate() {
        play.frame(f.time, &input_of(f));
        while rec < sh.records.len() && sh.records[rec].pass <= k {
            expect_score = sh.records[rec].total_score;
            rec += 1;
        }
        let st = play.stats(f.time);
        assert_eq!(st.score as i64, expect_score, "{name}: score after pass {k}");
        assert!((st.health - sh.pass_health[k]).abs() < 1e-12, "{name}: health after pass {k}: {} vs {}", st.health, sh.pass_health[k]);
        if marks.contains(&k) {
            checked += 1;
            // The score counters: a change rolls over time and rests on the judge's number.
            let roll = Roll::default();
            roll.shown(f.time, 0, 1000.0);
            let mid = roll.shown(f.time + 1.0, st.score as i64, 1000.0);
            assert!(mid <= st.score as i64, "{name}: the roll does not overshoot");
            let rest = roll.shown(f.time + 1100.0, st.score as i64, 1000.0);
            assert_eq!(rest, expect_score, "{name}: rolling counter at rest, pass {k}");
            let mut text = String::new();
            format_score(rest, 6, &mut text);
            assert_eq!(text, format!("{expect_score:0>6}"), "{name}: the digits");
            // The health fills: the legacy one lands on the number within 200 ms, the Argon one gets there.
            let legacy = HealthAnim::default();
            legacy.legacy_fill(f.time, 1.0);
            let fill = legacy.legacy_fill(f.time + 200.0, st.health);
            assert!((fill - sh.pass_health[k]).abs() < 1e-12, "{name}: legacy fill {fill} vs {}", sh.pass_health[k]);
            let argon = HealthAnim::default();
            argon.argon(f.time, 1.0, f64::NEG_INFINITY);
            let a = argon.argon(f.time + 3000.0, st.health, f64::NEG_INFINITY);
            assert!((a.main - sh.pass_health[k]).abs() < 1e-6, "{name}: argon bar {} vs {}", a.main, sh.pass_health[k]);
            println!("{name}: pass {k}/{n}: score {} health {:.4} shown {} / fill {:.4}", st.score, st.health, text, fill);
        }
    }
    assert_eq!(checked, 4);
    assert_eq!(play.stats(f64::INFINITY).score as i64, case.judge.total_score, "{name}: final score");
    let s = play.summary().expect("the play ended");
    assert_eq!(s.total_score as i64, case.judge.total_score);
    assert_eq!(s.would_fail_ms, sh.would_fail.map(|w| w.time), "{name}: the result panel's failing moment");
}

#[test]
fn catmull_mixed() {
    check("catmull", "NM", "mixed");
}

#[test]
fn catmull_sliders() {
    check("catmull", "NM", "sliders");
}

#[test]
fn stacks_timing_which_fails() {
    check("stacks", "NM", "timing");
}

#[test]
fn spinner_heavy_mixed_which_fails() {
    check("spinner_heavy", "NM", "mixed");
}

/// lazer: Player.cs Player.CheckModsAllowFailure and ModNoFail.cs ModNoFail.PerformFail.
/// Unlike the replay judge, the no-input live player actually stops and shows its fail overlay.
#[test]
fn relax_fails_at_zero_health_unless_no_fail_is_active() {
    let bytes = crate::common::map_bytes("linear");
    for mods in ["RX", "RX+NF"] {
        let Some(capture) = crate::common::golden(&format!("reference/golden/relax-fail/{mods}.json")) else { return };
        assert_eq!(capture["root"], format!("Player screen, no input (mods: {mods})"));
        let args = osu_app::args::parse(["--mods", mods].into_iter().map(String::from)).unwrap();
        assert!(args.mods.assist.relax);
        let mut play = PlayMode::new(Arc::new(load_playable(&bytes, &args.mods).unwrap()));
        play.set_enforce_fail(args.enforce_fail());
        let input = InputFrame { cursor: [-100.0, -100.0], ..Default::default() };
        let snapshots = capture["snapshots"].as_array().unwrap();
        assert_eq!(snapshots.len(), 2);
        assert_eq!(capture["step_ms"].as_f64(), Some(4.0));
        assert!(snapshots[0]["player"]["health"].as_f64().unwrap() > 0.0);
        let mut time = 0.0;
        for snap in snapshots {
            let until = snap["gameplay_time"].as_f64().unwrap();
            while time <= until && !play.is_failed() {
                play.frame(time, &input);
                time += 4.0;
            }
            let failed = snap["nodes"].as_array().unwrap().iter().any(|n| n["type"] == "FailOverlay" && n["present"] == true);
            assert_eq!(play.is_failed(), failed, "{mods} at {until} ms");
        }
        assert_eq!(snapshots[1]["player"]["health"].as_f64(), Some(0.0));
        assert_eq!(play.stats(time).health, 0.0);
        assert_eq!(play.is_failed(), mods == "RX");
    }
}

/// `--fail`: the play stops at the pass `would_fail` names, and not earlier; without it nothing stops.
fn fail_case(map_name: &str, mods: &str, profile: &str) {
    let case = load(map_name, mods, profile);
    let want = case.judge.score_health.as_ref().unwrap().would_fail.expect("this case fails");
    let mut play = PlayMode::new(Arc::clone(&case.map));
    play.set_enforce_fail(true);
    let mut stopped = None;
    for f in &case.inputs {
        play.frame(f.time, &input_of(f));
        // The window's rule: stop as soon as the play has failed.
        if play.is_failed() {
            stopped = Some(f.time);
            break;
        }
    }
    let at = stopped.expect("the play failed");
    let info = play.would_fail().expect("the failing moment is kept");
    assert_eq!(info.time, want.time, "failing moment");
    assert_eq!(info.judgement, want.judgement, "failing judgement");
    assert_eq!(at, want.time, "the play stopped at the pass of the failing judgement");

    // Without --fail the same play goes on to the end and only notes the moment.
    let mut free = PlayMode::new(Arc::clone(&case.map));
    for f in &case.inputs {
        free.frame(f.time, &input_of(f));
        assert!(!free.is_failed());
    }
    assert_eq!(free.would_fail().map(|i| i.time), Some(want.time));
    println!("{map_name}.{mods}.{profile}: --fail stops at {at} ms (judgement {}), lazer says {} ms", info.judgement, want.time);
}

#[test]
fn fail_stops_where_lazer_would_have_failed_old_v5() {
    fail_case("old_v5", "NM", "timing");
}

#[test]
fn fail_stops_where_lazer_would_have_failed_stacks_hr() {
    fail_case("stacks", "HR", "mixed");
}
