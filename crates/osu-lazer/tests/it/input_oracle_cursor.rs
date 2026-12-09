//! Cursor size in gameplay against lazer's own `Player`: the Argon cursor's drawn width at every snapshot of the two oracle
//! goldens (`reference/golden/settings-effects/cursor-size-1.5.json` with `GameplayCursorSize=1.5`, and `auto-cursor-size.json`
//! with `AutoCursorSize=on`, each made twice with identical snapshots; see `settings_effects.rs` for the capture commands).
//! The whole subtree is compared node by node in `settings_effects.rs` (`gameplay_cursor_size_matches_lazer`,
//! `auto_cursor_size_matches_lazer`); this file pins the size itself: the width the cursor is drawn at, which is what the
//! setting changes (`OsuCursor.CalculateCursorScale`: the setting, or `GetScaleForCircleSize(CS)` when auto).
//!
//! Planted fault: ignoring the size (the default 1.0) draws the cursor about 43 px wide where the 1.5 golden has 94.6 px.

use osu_lazer::playfield::capture::{assets, oracle_snaps, root, Capture, PlaySettings};
use serde_json::Value;
use std::path::Path;

/// The width of the `ArgonCursor` node in a snapshot's nodes (or our dump lines).
fn cursor_width(nodes: &[Value]) -> Option<f64> {
    let n = nodes.iter().find(|n| n["type"] == "ArgonCursor")?;
    let q = n["quad"].as_array()?;
    Some(q[2].as_f64()? - q[0].as_f64()?)
}

fn check(golden: &str, cfg: PlaySettings) {
    let dump = root().join(format!("reference/golden/settings-effects/{golden}.json"));
    let map = "linear";
    if !dump.exists()
        || !assets().join("Fonts.Torus.Torus-Regular.bin").exists()
        || !root().join(format!("reference/maps/{map}.osu")).exists()
        || !root().join(format!("reference/golden/{map}.NM.autoplay.json")).exists()
    {
        skipped!("{} or the assets/maps are missing", dump.display());
        return;
    }
    let golden_doc: Value = serde_json::from_str(&std::fs::read_to_string(&dump).expect("golden")).expect("golden json");
    let snaps = oracle_snaps(Path::new(&dump));
    let mut cap = Capture::with_settings(map, 1920, 1080, osu_lazer::argon::SkinKind::Argon, "", &cfg);
    let mut checked = 0;
    let mut widest = 0.0f64;
    for (snap, oracle_snap) in snaps.iter().zip(golden_doc["snapshots"].as_array().expect("snapshots")) {
        let lines = cap.advance_to(snap.gameplay);
        let ours: Vec<Value> = lines.iter().map(|l| serde_json::from_str(l).expect("dump line")).collect();
        let (want, got) = (
            cursor_width(oracle_snap["nodes"].as_array().expect("nodes")).expect("oracle cursor"),
            cursor_width(&ours).expect("our cursor"),
        );
        widest = widest.max(want);
        assert!((want - got).abs() <= 0.5, "{golden} at gameplay {}: cursor width {got} vs lazer {want}", snap.gameplay);
        checked += 1;
    }
    assert!(checked >= 8, "checked {checked} snapshots");
    // the size really is applied in the golden (the default-size cursor is far narrower than either golden)
    assert!(widest > 60.0, "{golden}: widest cursor {widest}");
}

/// PROVEN against the oracle: `GameplayCursorSize=1.5` draws the cursor 1.5x (94.6 px at 1920x1080 where the default is ~43 px).
#[test]
fn gameplay_cursor_size_matches_lazer() {
    check("cursor-size-1.5", PlaySettings { cursor_size: 1.5, ..Default::default() });
}

/// PROVEN against the oracle: `AutoCursorSize=on` scales the cursor by the map's circle size.
#[test]
fn auto_cursor_size_matches_lazer() {
    check("auto-cursor-size", PlaySettings { auto_cursor_size: true, ..Default::default() });
}
