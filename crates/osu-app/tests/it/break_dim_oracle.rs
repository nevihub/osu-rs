//! The background dim and its lightening in breaks (`UserDimContainer`) against lazer's own `BackgroundScreenBeatmap.DimmableBackground`
//! (oracle `ui-tree break-dim`: `OsuSetting.DimLevel` from `ORACLE_DIM`, `LightenDuringBreaks` from `ORACLE_LIGHTEN`, `IsBreakTime` set at 1500 ms;
//! goldens `reference/golden/break-dim/dim-05.json`, `dim-02.json`, `dim-off.json`, each made twice with identical snapshots (everything but
//! `wall_ms`)). The container holding the content carries the `FadeColour(Gray(1 - DimLevel), 800, OutQuint)`; its colour at each snapshot is
//! compared with `BreakDim::brightness_from_white` at 1e-4: the first fade from white, the lightening that retargets it from where it is, the
//! framework's mixing through linear space (an sRGB mix reads 0.756 at 100 ms where lazer reads 0.8078).
//!
//! Skips when the goldens are missing.

use crate::common::root;
use osu_app::break_dim::{dim_level, BreakDim};

/// (time, colour) of the dump's `Container` under the `DimmableBackground`; no colour at t=0 is white.
fn colours(name: &str) -> Option<Vec<(f64, f32)>> {
    let path = root().join(format!("reference/golden/break-dim/{name}.json"));
    let text = std::fs::read_to_string(path).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let mut out = Vec::new();
    for s in v["snapshots"].as_array()? {
        let c = s["nodes"].as_array()?.iter().find(|n| n["type"] == "Container")?;
        let grey = c["colour"][0].as_f64().map_or(1.0, |x| x as f32);
        out.push((s["time"].as_f64()?, grey));
    }
    Some(out)
}

fn check(name: &str, user_dim: f32, lighten: bool) {
    let Some(want) = colours(name) else {
        skipped!("reference/golden/break-dim/{name}.json is missing");
        return;
    };
    assert!(want.len() >= 10, "{name}: {} snapshots", want.len());
    let mut dim = BreakDim::new();
    for (t, grey) in want {
        // lazer: the break starts at host 1500 ms (the oracle's `--pause-at`)
        let level = dim_level(user_dim, lighten, t >= 1500.0);
        let ours = dim.brightness_from_white(t, level, 0.0);
        assert!((ours - grey).abs() < 1e-4, "{name} at {t} ms: ours {ours}, lazer {grey}");
    }
}

#[test]
fn break_lightening_matches_lazer_at_half_dim() {
    check("dim-05", 0.5, true);
}

/// A dim of 0.2 has only 0.2 to give: `Math.Max(UserDimLevel - 0.3, 0)`.
#[test]
fn break_lightening_matches_lazer_at_low_dim() {
    check("dim-02", 0.2, true);
}

#[test]
fn no_lightening_with_the_setting_off_matches_lazer() {
    check("dim-off", 0.5, false);
}
