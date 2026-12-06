//! lazer's intro sequence (`osu_lazer::main_menu::intro`, `IntroTriangles.TrianglesIntroSequence`) against the oracle: the tree of the
//! sequence over time at 1920x1080 and 1280x720, `tools/ui-compare/ui_compare.py tree` (geometry 0.5 px, colour 1/255, text and order).
//!
//! Goldens: `reference/golden/ui/intro/intro-a.json` (1080p) and `intro-720-a.json`, made by
//! `lazer-oracle ui-tree intro --size WxH --times 0,252,452,752,952,1100,1300,1500,1700,1900,2100,2500,2900,3052,3500`.
//! The checks skip (and say so) when the goldens, `.assets/lazer` or python are missing.

use osu_lazer::main_menu::intro_slice::{IntroSlice, IntroSliceConfig};
use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn python(args: &[&str]) -> Option<(bool, String)> {
    // no python is a failure, never a pass
    let py = ["python", "python3"].into_iter().find(|p| Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success())).expect("python is needed for the compare scripts");
    let out = Command::new(py).arg("-I").args(args).current_dir(root()).output().expect("python runs");
    Some((out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))))
}

fn check(golden: &str, width: u32, height: u32) {
    let golden = root().join(golden);
    let assets = root().join(".assets/lazer");
    let Ok(text) = std::fs::read_to_string(&golden) else {
        skipped!("no golden {}", golden.display());
        return;
    };
    if !assets.join("Fonts.Torus.Torus-Light.bin").exists() || !assets.join("Textures.Intro.Triangles.logo-highlight.png").exists() {
        skipped!(".assets/lazer has no intro files");
        return;
    }
    let gold: Value = serde_json::from_str(&text).expect("golden json");
    let times: Vec<f64> = gold["snapshots"].as_array().expect("snapshots").iter().map(|s| s["time"].as_f64().expect("time")).collect();
    let end = times.iter().cloned().fold(0.0, f64::max);
    let mut slice = IntroSlice::new(IntroSliceConfig { width, height, snapshot_times: times, assets, ruleset_icons: vec!["RulesetOsu".to_string()] });
    slice.run(end);
    let ours = std::env::temp_dir().join(format!("osu-rs-intro-{width}.json"));
    slice.write_document(&ours).expect("write the dump");
    let Some((ok, text)) = python(&["tools/ui-compare/ui_compare.py", "tree", golden.to_str().expect("path"), ours.to_str().expect("path")]) else {
        skipped!("no python");
        return;
    };
    assert!(ok, "intro at {width}x{height}:\n{text}");
    std::fs::remove_file(&ours).ok();
}

#[test]
fn intro_tree_matches_the_oracle_1080p() {
    check("reference/golden/ui/intro/intro-a.json", 1920, 1080);
}

#[test]
fn intro_tree_matches_the_oracle_720p() {
    check("reference/golden/ui/intro/intro-720-a.json", 1280, 720);
}
