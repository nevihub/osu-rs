//! "High precision mouse" against lazer's real framework mouse handler: the oracle (`lazer-oracle high-precision-mouse`)
//! initialises the real `MouseHandler` on a fake window and drives the toggle live - relative mode on (raw deltas
//! scaled by the sensitivity, at 1.00x too, accumulating from the last position), an unconfined exit (relative mode
//! drops, the scaled outside candidate is handed to the host cursor), and relative mode off (absolute reports move
//! the cursor unscaled whatever the sensitivity). osu-rs's `SensitivityCursor`/`scaled_delta` must reproduce every
//! position, scaled delta and window relative-mode state at the move steps, unmasked and exact. The probe's
//! toggle-off host warp is its last feedback position (the probe feeds back only at scripted points), so only the
//! exit warp - the scaled candidate itself - is compared.

use crate::common::golden;
use osu_app::input_modes::{relative_lock_wanted, scaled_delta, SensitivityCursor};

fn vec2(v: &serde_json::Value, prefix: &str) -> [f32; 2] {
    [v[&format!("{prefix}_x")].as_f64().unwrap() as f32, v[&format!("{prefix}_y")].as_f64().unwrap() as f32]
}

/// PROVEN: the move steps of `reference/golden/high-precision-mouse/high-precision-mouse.json` (two fresh oracle
/// runs byte-identical).
#[test]
fn high_precision_mouse_matches_lazers_mouse_handler() {
    let Some(g) = golden("reference/golden/high-precision-mouse/high-precision-mouse.json") else { return };
    let bounds = Some([g["width"].as_f64().unwrap() as f32, g["height"].as_f64().unwrap() as f32]);
    let steps = g["steps"].as_array().expect("steps");
    let step = |name: &str| {
        steps.iter().find(|s| s["action"] == name).unwrap_or_else(|| panic!("no step {name}"))
    };
    let mut cursor = SensitivityCursor::default();
    let lock = |c: &SensitivityCursor| relative_lock_wanted(true, true, true, c.exited_window(), c.last_was_relative());

    // Each entry: the oracle step, and whether lazer's window is in relative mode right after the move
    // (the exit move's own snapshot still shows it on - the following feedback step is what drops it).
    let check_lock = |c: &SensitivityCursor, s: &serde_json::Value, want: bool| {
        assert_eq!(lock(c), want, "{}: window relative mode", s["action"]);
        assert_eq!(s["window_relative_mouse_mode"].as_bool().unwrap(), want, "{}: golden window relative mode", s["action"]);
    };

    // Absolute seed (relative mode cannot engage before an absolute report), then the relative steps at
    // 1.00x / 2.00x / 0.50x accumulate scaled raw deltas; the OS sample is deliberately far off.
    for name in ["mouse_move_absolute_seed", "relative_at_sensitivity_1", "relative_at_sensitivity_2_scaled", "relative_at_sensitivity_0.5_scaled"] {
        let s = step(name);
        let sens = s["sensitivity"].as_f64().unwrap();
        let input = &s["inputs"][0];
        let got = if input["kind"] == "absolute" {
            cursor.apply(vec2(input, "input"), None, sens, true, bounds, false)
        } else {
            assert_eq!(input["kind"], "relative", "{name}");
            assert_eq!(scaled_delta(vec2(s, "raw_delta"), sens, true), vec2(input, "input_delta"), "{name}: scaled delta");
            cursor.apply([999.0, 999.0], Some(vec2(s, "raw_delta")), sens, true, bounds, false)
        };
        assert_eq!(got, vec2(s, "pos"), "{name}");
        check_lock(&cursor, s, name != "mouse_move_absolute_seed");
    }

    // Unconfined exit: the scaled candidate outside the window is retained once and handed to the host
    // cursor; feedback then drops lazer's window relative mode, and ours drops the lock with the exit.
    let exit = step("relative_exit_candidate_outside");
    let got = cursor.apply([999.0, 999.0], Some(vec2(exit, "raw_delta")), exit["sensitivity"].as_f64().unwrap(), true, bounds, false);
    assert_eq!(got, vec2(exit, "pos"), "exit candidate");
    assert!(cursor.exited_window(), "exit latches");
    assert!(!lock(&cursor), "lock released on exit");
    let feedback = step("feedback_exit_drops_relative_and_warps_host_cursor");
    assert!(!feedback["window_relative_mouse_mode"].as_bool().unwrap(), "lazer drops relative mode on exit feedback");
    assert_eq!(vec2(&feedback["host_cursor_warps_since_previous_step"][0], "warp"), got, "the host handoff is the scaled candidate");

    // Absolute tracking outside and on re-entry, then relative accumulation resumes from the reseed.
    for name in ["absolute_outside_unscaled", "absolute_reseed_inside"] {
        let s = step(name);
        let input = &s["inputs"][0];
        assert_eq!(input["kind"], "absolute", "{name}");
        let got = cursor.apply(vec2(input, "input"), None, s["sensitivity"].as_f64().unwrap(), true, bounds, false);
        assert_eq!(got, vec2(s, "pos"), "{name}");
        check_lock(&cursor, s, false);
    }
    let s = step("relative_after_reentry");
    assert_eq!(scaled_delta(vec2(s, "raw_delta"), s["sensitivity"].as_f64().unwrap(), true), vec2(&s["inputs"][0], "input_delta"), "reentry scaled delta");
    let got = cursor.apply([999.0, 999.0], Some(vec2(s, "raw_delta")), s["sensitivity"].as_f64().unwrap(), true, bounds, false);
    assert_eq!(got, vec2(s, "pos"), "relative_after_reentry");
    check_lock(&cursor, s, true);

    // High precision off: absolute reports stand exactly (at sensitivity 0.5 too), no scaling, no lock,
    // and a raw delta handed in anyway is ignored.
    assert!(step("set_use_relative_mode_false_live")["window_mouse_auto_capture"].as_bool().unwrap(), "auto-capture takes over");
    for name in ["absolute_while_relative_off_1", "absolute_while_relative_off_2"] {
        let s = step(name);
        let input = &s["inputs"][0];
        assert_eq!(input["kind"], "absolute", "{name}");
        let got = cursor.apply(vec2(input, "input"), Some([999.0, 999.0]), s["sensitivity"].as_f64().unwrap(), false, bounds, false);
        assert_eq!(got, vec2(s, "pos"), "{name}");
        check_lock(&cursor, s, false);
    }

    // Back on: an absolute reseed (the toggle-on feedback point), then 1.00x still travels the relative
    // path, and a zero delta moves nothing.
    let seed = step("absolute_while_relative_off_2");
    let got = cursor.apply(vec2(&seed["inputs"][0], "input"), None, 1.0, true, bounds, false);
    assert_eq!(got, vec2(seed, "pos"), "reseed on toggle back on");
    for name in ["relative_at_sensitivity_1_after_toggle", "relative_zero_delta"] {
        let s = step(name);
        let input = &s["inputs"][0];
        assert_eq!(input["kind"], "relative", "{name}");
        assert_eq!(scaled_delta(vec2(s, "raw_delta"), s["sensitivity"].as_f64().unwrap(), true), vec2(input, "input_delta"), "{name}: scaled delta");
        let got = cursor.apply([999.0, 999.0], Some(vec2(s, "raw_delta")), s["sensitivity"].as_f64().unwrap(), true, bounds, false);
        assert_eq!(got, vec2(s, "pos"), "{name}");
        check_lock(&cursor, s, true);
    }
}
