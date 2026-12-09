//! "Require holding key to pause gameplay" (`OsuSetting.AlwaysRequireHoldingForPause`) against lazer's `HoldForMenuButton.HoldButton`, which reads it on
//! a key press: the oracle's `ui-tree player` with a script that presses Escape at 2800 ms and lets go at 3150 (`--setting
//! AlwaysRequireHoldingForPause=on|off`, goldens `reference/golden/require-hold/{on,off}.json`, `script.json` next to them, two oracle runs agreed on
//! the compared part: the alpha of the play screen over time). Lazer's confirmed hold ends the play, and `Player.fadeOut` fades the screen over 250 ms
//! linear from that moment, so the fade's start is when the key's hold completed: at the press with the setting off (`Confirm`), 200 ms
//! (`UIHoldActivationDelay`) after it with the setting on (`BeginConfirm`).
//! Ours: `pause_key_action` is what `App::key` asks of the pause key; with `BeginHold` it presses the same `RetryHold` the HUD button's progress
//! comes from, which fires after the hold delay.
//! Capture: `ui-tree player --only-present --max-depth 2 --step-ms 4 --skin argon --size 1280x720 --map reference/maps/linear.osu --times
//! 2796,2800,2812,2900,3000,3004,3008,3016,3040,3100,3200 --script reference/golden/require-hold/script.json --setting AlwaysRequireHoldingForPause=on`.

use osu_app::play_keys::{pause_key_action, PauseKeyAction, RetryHold};
use std::path::Path;

const PRESS_AT: f64 = 2800.0;
const HOLD_MS: f64 = 200.0;
const FADE_MS: f64 = 250.0;

/// When the play screen's fade began in the golden: from the first snapshot whose alpha is below 1 (`alpha = 1 - (t - start) / 250`).
fn golden_fade_start(name: &str) -> Option<f64> {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../reference/golden/require-hold/{name}.json"));
    let Ok(text) = std::fs::read_to_string(&p) else {
        skipped!("{} is missing (see this file's header)", p.display());
        return None;
    };
    let g: serde_json::Value = serde_json::from_str(&text).expect("golden json");
    let snaps = g["snapshots"].as_array().expect("snapshots");
    let s = snaps.iter().find(|s| s["nodes"][0]["alpha"].as_f64().expect("alpha") < 1.0).expect("the play fades");
    Some(s["host_time"].as_f64().expect("host_time") - (1.0 - s["nodes"][0]["alpha"].as_f64().expect("alpha")) * FADE_MS)
}

/// When ours would pause (the hold's completion, or the press itself) for a key pressed at `PRESS_AT` with the setting as given, stepping the host
/// every 4 ms.
fn ours_pause_at(require_hold: bool) -> f64 {
    let mut hold = RetryHold::default();
    match pause_key_action(require_hold) {
        PauseKeyAction::Immediate => PRESS_AT,
        PauseKeyAction::BeginHold => {
            hold.press(PRESS_AT, HOLD_MS);
            let mut t = PRESS_AT;
            while !hold.fired_with(t, HOLD_MS) {
                t += 4.0;
                assert!(t < PRESS_AT + 1000.0, "the hold never completes");
            }
            t
        }
    }
}

#[test]
fn the_pause_key_waits_for_the_hold_only_with_the_setting_on_as_in_lazer() {
    let (Some(on), Some(off)) = (golden_fade_start("on"), golden_fade_start("off")) else { return };
    assert!((off - PRESS_AT).abs() < 0.01, "lazer with the setting off confirms at the press: {off}");
    assert!((on - (PRESS_AT + HOLD_MS)).abs() < 0.01, "lazer with the setting on confirms when the hold completes: {on}");
    assert!((ours_pause_at(false) - off).abs() < 4.0, "ours with the setting off: {} against lazer's {off}", ours_pause_at(false));
    assert!((ours_pause_at(true) - on).abs() < 4.0, "ours with the setting on: {} against lazer's {on}", ours_pause_at(true));
}

/// Planted fault, kept as a test: a pause key that ignores the setting (always at once) fails the on compare.
#[test]
#[should_panic(expected = "ours with the setting on")]
fn a_pause_key_that_ignores_the_setting_fails_the_on_compare() {
    let Some(on) = golden_fade_start("on") else { return };
    // the fault: the action is chosen as if the setting were off
    let ours = if pause_key_action(false) == PauseKeyAction::BeginHold { ours_pause_at(true) } else { PRESS_AT };
    assert!((ours - on).abs() < 4.0, "ours with the setting on: {ours} against lazer's {on}");
}
