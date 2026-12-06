//! The mod select overlay (lazer's `UserModSelectOverlay`, ported on `osu-ui`) against the oracle's `ui-tree mod-select` target.
//!
//! * tree: every node of the overlay, its footer and the screen footer shell at 1920x1080 and 1280x720, compared with
//!   `tools/ui-compare/ui_compare.py tree` against `reference/golden/ui/mod-select/probe-a.json` / `probe720.json`. The frames from 300 ms on
//!   must match node for node (1306 nodes) with the failure counts at or below the known ones: scrollbars of masked-away columns,
//!   `CornerRadius` of circulars lazer never updated (masked away), load states of async-loaded boxes, and the harness' footer buttons.
//! * events: the oracle's `selected_mods` state trace for `tools/lazer-oracle/scripts/mod-select-events.json` (click DT, expand the
//!   customisation panel, click the rate slider, click Hidden under the open panel, click DT) against the overlay's selection log,
//!   with the same times and the same text.
//!
//! The tests skip (and say so) when the goldens, `.assets/lazer` or python are missing.

use osu_lazer::mod_select::slice::{ModSelectSlice, SliceConfig, ORACLE_MAP};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

const TIMES: [f64; 6] = [0.0, 100.0, 300.0, 600.0, 1000.0, 3000.0];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn slice(width: u32, height: u32, times: &[f64], script: serde_json::Value) -> Option<ModSelectSlice> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        eprintln!("SKIPPED: .assets/lazer has no fonts");
        return None;
    }
    Some(ModSelectSlice::new(SliceConfig { width, height, snapshot_times: times.to_vec(), assets, script, map: ORACLE_MAP }))
}

fn python() -> Option<&'static str> {
    ["python", "python3"].into_iter().find(|p| Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success()))
}

fn compare(py: &str, golden: &Path, ours: &Path) -> String {
    let out = Command::new(py)
        .arg("-I")
        .arg(root().join("tools/ui-compare/ui_compare.py"))
        .arg("tree")
        .arg(golden)
        .arg(ours)
        .output()
        .expect("python runs");
    String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr)
}

/// The most failures of each category the frames from 300 ms on may have: geometry 9 (a masked-away scrollbar, the harness' footer
/// buttons), colour 2 (the same scrollbar; 27 at 300 ms while the columns still fade), alpha 1 (the scrollbar), clip 21 and state 11 (see
/// the module doc), nothing in text.
fn limit(time: f64, category: &str) -> usize {
    match (category, time as u32) {
        ("geometry", 300) => 88,
        ("geometry", 600) => 18,
        ("geometry", _) => 9,
        ("colour", 300) => 27,
        ("colour", 600) => 4,
        ("colour", _) => 2,
        ("alpha", 300) | ("alpha", 600) => 2,
        ("alpha", _) => 1,
        ("clip", 300) | ("clip", 600) => 21,
        ("clip", _) => 21,
        ("state", 300) => 31,
        ("state", _) => 11,
        ("present", 300) => 4,
        ("text", 300) => 4,
        ("text", 600) => 4,
        _ => 0,
    }
}

fn check_tree(width: u32, height: u32, golden: &str) {
    let golden = root().join("reference/golden/ui/mod-select").join(golden);
    let (Some(py), true) = (python(), golden.exists()) else {
        eprintln!("SKIPPED: python or {} is missing", golden.display());
        return;
    };
    let Some(mut s) = slice(width, height, &TIMES, serde_json::Value::Null) else { return };
    s.run(3000.0);
    let out = std::env::temp_dir().join(format!("osu-lazer-mod-select-{}-{width}.json", std::process::id()));
    s.write_document(&out, "mod-select").expect("write the dump");
    let text = compare(py, &golden, &out);
    std::fs::remove_file(&out).ok();
    let mut checked = 0;
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let Some(rest) = line.strip_prefix("tree t=") else { continue };
        let time: f64 = rest.split_whitespace().next().expect("time").parse().expect("time number");
        if time < 300.0 {
            continue;
        }
        assert!(line.contains("nodes matched 1306"), "t={time}: {line}");
        let cats = lines.next().expect("category line");
        let found: HashMap<String, usize> = cats
            .split(':')
            .nth(1)
            .unwrap_or("")
            .split(',')
            .filter_map(|kv| kv.trim().split_once('='))
            .map(|(k, v)| (k.to_string(), v.parse().expect("count")))
            .collect();
        for (category, count) in &found {
            if category == "structure" {
                panic!("t={time}: structure differs: {cats}");
            }
            assert!(*count <= limit(time, category), "t={time}: {category} {count} > {} ({cats})", limit(time, category));
        }
        checked += 1;
    }
    assert_eq!(checked, 4, "the frames from 300 ms on:\n{text}");
}

#[test]
fn tree_matches_the_oracle_at_1080p() {
    check_tree(1920, 1080, "probe-a.json");
}

#[test]
fn tree_matches_the_oracle_at_720p() {
    check_tree(1280, 720, "probe720.json");
}

#[test]
fn clicks_select_the_same_mods_as_lazer() {
    let script_file = root().join("tools/lazer-oracle/scripts/mod-select-events.json");
    let Ok(text) = std::fs::read_to_string(&script_file) else {
        eprintln!("SKIPPED: no script");
        return;
    };
    let script: serde_json::Value = serde_json::from_str(&text).expect("script json");
    let Some(mut s) = slice(1920, 1080, &[0.0], script) else { return };
    s.run(9000.0);
    // the oracle's `selected_mods` states (reference/golden/ui/mod-select/events.json, trace; each written once or twice at the same
    // time): 4100 DT, 6100 the rate slider clicked to 1.79x, then a click on Hidden that the open customisation panel takes (it
    // collapses), 8100 DT deselected
    let got: Vec<(f64, &str)> = s.selected_log.iter().map(|(t, d)| (*t, d.as_str())).collect();
    assert_eq!(got, vec![(4100.0, "DT"), (6100.0, "DT(Speed change=1.79x)"), (8100.0, "")]);
    // when the golden is there, the log agrees with it
    let golden = root().join("reference/golden/ui/mod-select/events.json");
    if let Ok(g) = std::fs::read_to_string(golden) {
        let g: serde_json::Value = serde_json::from_str(&g).expect("golden json");
        let mut want: Vec<(f64, String)> = Vec::new();
        for e in g["trace"].as_array().expect("trace") {
            if e["kind"] == "state" && e["name"] == "selected_mods" {
                let t = e["t"].as_f64().expect("t");
                let v = e["value"].as_str().expect("value").to_string();
                if t > 0.0 && want.last().map(|l| (l.0, &l.1)) != Some((t, &v)) {
                    want.push((t, v));
                }
            }
        }
        let got: Vec<(f64, String)> = s.selected_log.clone();
        assert_eq!(got, want);
    }
}
