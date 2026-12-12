//! Row "Setting: Hitsound stereo separation" against the oracle's `positional-balance` command
//! (`tools/lazer-oracle/PositionalBalanceCommand.cs`): lazer's own
//! `DrawableHitObject.CalculateSamplePlaybackBalance` (float `level * 2 * (position - 0.5)`,
//! `Math.Round(_, 2)`) over levels 0, 0.2, 0.7, 1 and playback positions across the playfield.
//! Golden `reference/golden/positional-balance/positional-balance.json` (two fresh oracle runs
//! byte-identical). Ours is `sounds::plan::playback_balance`, fed the same level and the position as
//! an osu!-pixel x (`position * 512`, as the sound director feeds a hit object's stacked x).
//!
//! Skips when the golden is missing.

use crate::common::root;
use osu_app::sounds::plan::playback_balance;
use serde_json::Value;

fn golden_cases() -> Option<Vec<(f32, f32, f64)>> {
    let path = root().join("reference/golden/positional-balance/positional-balance.json");
    let text = std::fs::read_to_string(path).ok()?;
    let gold: Value = serde_json::from_str(&text).ok()?;
    let mut out = Vec::new();
    for c in gold["cases"].as_array()? {
        out.push((
            c["level"].as_f64()? as f32,
            c["position"].as_f64()? as f32,
            c["balance"].as_f64()?,
        ));
    }
    Some(out)
}

fn check(invert: bool) {
    let Some(cases) = golden_cases() else {
        skipped!("no golden reference/golden/positional-balance/positional-balance.json");
        return;
    };
    assert!(cases.len() >= 100, "{} cases", cases.len());
    let mut worst = 0.0_f64;
    for &(level, position, balance) in &cases {
        let pos = if invert { 1.0 - position } else { position };
        let ours = f64::from(playback_balance(level, pos * 512.0));
        worst = worst.max((ours - balance).abs());
        assert!(
            (ours * 100.0).round() == (balance * 100.0).round() && (ours - balance).abs() <= 1e-6,
            "balance at level {level}, position {position}: ours {ours}, lazer {balance}"
        );
    }
    eprintln!("positional balance: {} cases, worst difference {worst:.3e}", cases.len());
}

/// Row "Setting: Hitsound stereo separation": the balance a hit sound pans to at each level and x.
#[test]
fn hitsound_balance_matches_lazer() {
    check(false);
}

/// Planted fault, kept as a test: panning to the mirrored position fails the compare.
#[test]
#[should_panic(expected = "balance at level")]
fn mirrored_balance_fails_the_compare() {
    check(true);
}
