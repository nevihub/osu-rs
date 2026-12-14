//! "Disable Windows key during gameplay" against lazer's own blocker: the oracle (`lazer-oracle win-key-blocker`)
//! drives the real `GameplayWinKeyBlocker.updateBlocking` (compiled verbatim from the pinned upstream source; the
//! Windows hook itself is stubbed and never installed) through a scripted sequence of playing state, window focus
//! and the setting, and records the blocked state after each step. osu-rs's `win_key_should_block` over
//! `local_user_playing_state_of` must agree at every step, unmasked and exact.

use crate::common::golden;
use osu_app::input_modes::{local_user_playing_state_of, win_key_should_block, LocalUserPlayingState};

/// PROVEN: all 20 steps of `reference/golden/win-key-blocker/win-key-blocker.json` (two fresh oracle runs
/// byte-identical), including break/pause, results/menus and focus loss releasing the key.
#[test]
fn windows_key_blocking_matches_lazers_blocker() {
    let Some(g) = golden("reference/golden/win-key-blocker/win-key-blocker.json") else { return };
    let steps = g["steps"].as_array().expect("steps");
    assert_eq!(steps.len(), 20);
    for s in steps {
        let label = s["label"].as_str().unwrap();
        let state = local_user_playing_state_of(s["in_gameplay"].as_bool().unwrap(), s["in_break"].as_bool().unwrap());
        let state_name = match state {
            LocalUserPlayingState::NotPlaying => "NotPlaying",
            LocalUserPlayingState::Break => "Break",
            LocalUserPlayingState::Playing => "Playing",
        };
        assert_eq!(s["playing_state"].as_str().unwrap(), state_name, "{label}: playing state");
        let got = win_key_should_block(s["disable_win_key_setting"].as_bool().unwrap(), s["window_active"].as_bool().unwrap(), state);
        assert_eq!(got, s["blocked"].as_bool().unwrap(), "{label}: blocked");
        // The recording hook's last action is the same fact from lazer's side.
        assert_eq!(s["last_action"].as_str().unwrap(), if got { "disable" } else { "enable" }, "{label}: last hook action");
    }
}
