//! lazer's intro sequence (`osu_lazer::main_menu::intro`, `IntroTriangles.TrianglesIntroSequence`) against the oracle: the tree of the
//! sequence over time at 1920x1080 and 1280x720, `tools/ui-compare/ui_compare.py tree` (geometry 0.5 px, colour 1/255, text and order).
//!
//! Goldens: `reference/golden/ui/intro/intro-a.json` (1080p) and `intro-720-a.json`, made by
//! `lazer-oracle ui-tree intro --size WxH --times 0,252,452,752,952,1100,1300,1500,1700,1900,2100,2500,2900,3052,3500`.
//! The checks skip (and say so) when the goldens, `.assets/lazer` or python are missing.

use osu_lazer::main_menu::intro_any::IntroKind;
use osu_lazer::main_menu::intro_slice::{IntroSlice, IntroSliceConfig};
use serde_json::Value;
use std::process::Command;
use crate::common::{root};

fn python(args: &[&str]) -> Option<(bool, String)> {
    // no python is a failure, never a pass
    let py = ["python", "python3"].into_iter().find(|p| Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success())).expect("python is needed for the compare scripts");
    let out = Command::new(py).arg("-I").args(args).current_dir(root()).output().expect("python runs");
    Some((out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))))
}

/// `reference/golden/ui/intro/<name>`; `OSU_RS_INTRO_GOLDEN_DIR` names another folder (goldens not yet in the shared golden folder).
fn golden_path(name: &str) -> std::path::PathBuf {
    match std::env::var_os("OSU_RS_INTRO_GOLDEN_DIR") {
        Some(d) if std::path::Path::new(&d).join(name).exists() => std::path::Path::new(&d).join(name),
        _ => root().join("reference/golden/ui/intro").join(name),
    }
}

fn check(golden: &str, width: u32, height: u32) {
    check_kind(golden, width, height, IntroKind::Triangles);
}

fn check_kind(golden: &str, width: u32, height: u32, kind: IntroKind) {
    let golden = golden_path(golden);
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
    let mut slice = IntroSlice::new(IntroSliceConfig { width, height, snapshot_times: times, assets, ruleset_icons: vec!["RulesetOsu".to_string()], kind });
    slice.run(end);
    let ours = std::env::temp_dir().join(format!("osu-rs-intro-{kind:?}-{width}.json"));
    slice.write_document(&ours).expect("write the dump");
    let mut golden = golden;
    if kind == IntroKind::Circles {
        // LEAD: in the first 200 ms the oracle has not settled the sizes of the logo's hidden disc (its sizes and quads read 0 for a few frames,
        // the framework computes an auto size when it is read); the logo itself is checked from 252 ms on and by the main menu's tests
        let pruned = |from: &std::path::Path, to: &std::path::Path| {
            let mut doc: Value = serde_json::from_str(&std::fs::read_to_string(from).expect("dump")).expect("json");
            for s in doc["snapshots"].as_array_mut().expect("snapshots") {
                if s["time"].as_f64().expect("time") < 200.0 {
                    let nodes = s["nodes"].as_array_mut().expect("nodes");
                    nodes.retain(|n| !n["path"].as_str().expect("path").starts_with("0.1"));
                    s["node_count"] = nodes.len().into();
                }
            }
            std::fs::write(to, serde_json::to_string(&doc).expect("serialise")).expect("write");
        };
        let (g2, o2) = (std::env::temp_dir().join("osu-rs-intro-circles-gold.json"), std::env::temp_dir().join("osu-rs-intro-circles-ours.json"));
        pruned(&golden, &g2);
        pruned(&ours, &o2);
        golden = g2;
        std::fs::rename(&o2, &ours).expect("replace");
    }
    let Some((ok, text)) = python(&["tools/ui-compare/ui_compare.py", "tree", golden.to_str().expect("path"), ours.to_str().expect("path")]) else {
        skipped!("no python");
        return;
    };
    assert!(ok, "intro at {width}x{height}:\n{text}");
    std::fs::remove_file(&ours).ok();
}

#[test]
fn intro_tree_matches_the_oracle_1080p() {
    check("intro-a.json", 1920, 1080);
}

#[test]
fn intro_tree_matches_the_oracle_720p() {
    check("intro-720-a.json", 1280, 720);
}

#[test]
fn intro_circles_tree_matches_the_oracle_1080p() {
    check_kind("intro-circles-a.json", 1920, 1080, IntroKind::Circles);
}

#[test]
fn intro_welcome_tree_matches_the_oracle_1080p() {
    check_kind("intro-welcome-a.json", 1920, 1080, IntroKind::Welcome);
}

/// The welcome visualiser's 200 bar amplitudes (`LogoVisualisation.frequencyAmplitudes`) against the oracle's `intro-welcome-vis`, fed a fixed
/// spectrum through `AddAmplitudeSource` as the piano sample's channel is. Golden: `reference/golden/intro-vis/welcome-vis/welcome-vis.json`.
#[test]
fn welcome_visualiser_amplitudes_match_the_oracle() {
    let golden = root().join("reference/golden/intro-vis/welcome-vis/welcome-vis.json");
    let assets = root().join(".assets/lazer");
    let Ok(text) = std::fs::read_to_string(&golden) else {
        skipped!("no golden {}", golden.display());
        return;
    };
    if !assets.join("Fonts.Torus.Torus-Light.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return;
    }
    let gold: Value = serde_json::from_str(&text).expect("golden json");
    let times: Vec<f64> = gold["snapshots"].as_array().expect("snapshots").iter().map(|s| s["time"].as_f64().expect("time")).collect();
    let mut slice = IntroSlice::new(IntroSliceConfig { width: 1920, height: 1080, snapshot_times: times.clone(), assets, ruleset_icons: vec!["RulesetOsu".to_string()], kind: IntroKind::Welcome }).with_fixed_spectrum();
    slice.run(times.iter().cloned().fold(0.0, f64::max));
    assert_eq!(slice.snapshots.len(), times.len());
    let mut worst = 0.0_f32;
    let mut lit = 0;
    for (ours, theirs) in slice.snapshots.iter().zip(gold["snapshots"].as_array().expect("snapshots")) {
        let want: Vec<f32> = theirs["visualiser"].as_array().expect("visualiser").iter().map(|v| v.as_f64().expect("number") as f32).collect();
        assert_eq!(ours.visualiser.len(), want.len(), "bar count at t={}", ours.time);
        for (i, (a, b)) in ours.visualiser.iter().zip(&want).enumerate() {
            worst = worst.max((a - b).abs());
            assert!((a - b).abs() < 1e-5, "bar {i} at t={}: ours {a}, lazer {b}", ours.time);
        }
        lit += usize::from(want.iter().any(|v| *v > 0.0));
    }
    assert!(lit > 10, "the golden has bars in only {lit} snapshots");
    eprintln!("welcome visualiser: {} snapshots x 200 bars, worst difference {worst:e}", times.len());
}

/// Row "Setting: Intro sequence", PROVEN: lazer's own `Loader.getIntroSequence` (oracle `intro-pick`, `reference/golden/intro-pick/intro-pick.json`, two runs
/// byte-identical) builds IntroCircles for Circles, IntroWelcome for Welcome and IntroTriangles for Triangles; Random draws `RNG.Next(0, 3)` from the
/// framework generator seeded with 20261204: 12 consecutive draws give the same intros as `IntroKind::from_setting(3)` on our port of that generator.
#[test]
fn the_intro_sequence_setting_picks_the_same_intro_as_lazer() {
    let path = root().join("reference/golden/intro-pick/intro-pick.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        skipped!("{} is missing (oracle command intro-pick)", path.display());
        return;
    };
    let g: Value = serde_json::from_str(&text).expect("golden json");
    let name = |k: IntroKind| match k {
        IntroKind::Circles => "IntroCircles",
        IntroKind::Welcome => "IntroWelcome",
        IntroKind::Triangles => "IntroTriangles",
    };
    let picks = g["picks"].as_array().expect("picks");
    assert_eq!(picks.len(), 4);
    for p in &picks[..3] {
        let index = p["index"].as_u64().expect("index") as u8;
        assert_eq!(name(IntroKind::from_setting(index)), p["intro"].as_str().expect("intro"), "setting {}", p["setting"]);
    }
    osu_lazer::rng::reseed(p_seed(&picks[3]));
    let draws: Vec<&str> = picks[3]["draws"].as_array().expect("draws").iter().map(|d| d.as_str().expect("draw")).collect();
    assert_eq!(draws.len(), 12);
    for (i, want) in draws.iter().enumerate() {
        assert_eq!(name(IntroKind::from_setting(3)), *want, "Random draw {i}");
    }
}

fn p_seed(p: &Value) -> i32 {
    p["seed"].as_i64().expect("seed") as i32
}
