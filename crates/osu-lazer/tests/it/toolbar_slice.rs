//! The toolbar (`osu_lazer::toolbar`, ported on `osu-ui`) against the oracle's `ui-tree toolbar` target: lazer's Toolbar placed as `OsuGame` places it, over
//! the main menu with the settings panel, at 1920x1080. The script (`tools/lazer-oracle/scripts/toolbar.json`) leaves the pointer at the oracle's
//! start position (0, 0: over the settings button), hovers the rankings button, hovers and clicks the settings button (the panel opens, the screen behind it
//! moves and dims) and moves into the panel.
//!
//! The golden is `reference/golden/ui/toolbar/toolbar.json` (made twice, the two runs equal outside the main menu's own random tip and ticker). Two checks:
//! - the toolbar's subtree (`0.2.0` of the dump, renumbered from `0`) against `osu_lazer::toolbar_slice` with `ui_compare.py tree`;
//! - the screen behind the settings panel: `ScreenOffsetContainer`'s x (`0.0`) and `ScreenContainer`'s colour (`0.0.0`) against `ScreenFx`.
//!
//! Skips (and says so) without the golden, `.assets/lazer` or python.

use osu_lazer::toolbar_slice::{SliceConfig, ToolbarSlice};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

const TIMES: [f64; 7] = [0.0, 700.0, 1500.0, 2300.0, 3000.0, 4500.0, 6000.0];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn python() -> Option<&'static str> {
    ["python", "python3"].into_iter().find(|p| Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success()))
}

/// The dump cut to the subtree at `0.2.0`, renumbered from `0` (its depth from `0`).
fn reduce(golden: &Path, out: &Path) {
    let mut doc: Value = serde_json::from_str(&std::fs::read_to_string(golden).expect("golden")).expect("golden json");
    for snap in doc["snapshots"].as_array_mut().expect("snapshots") {
        let nodes: Vec<Value> = snap["nodes"]
            .as_array()
            .expect("nodes")
            .iter()
            .filter_map(|n| {
                let path = n["path"].as_str().expect("path");
                let rest = if path == "0.2.0" { "" } else { path.strip_prefix("0.2.0.")? };
                let mut n = n.clone();
                n["path"] = Value::from(if rest.is_empty() { "0".to_string() } else { format!("0.{rest}") });
                n["depth"] = Value::from(n["depth"].as_i64().expect("depth") - 2);
                Some(n)
            })
            .collect();
        snap["node_count"] = Value::from(nodes.len());
        snap["nodes"] = Value::from(nodes);
    }
    std::fs::write(out, serde_json::to_string(&doc).expect("json")).expect("write reduced golden");
}

fn slice(golden_doc: &Value) -> Option<ToolbarSlice> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    let script: Value = serde_json::from_str(&std::fs::read_to_string(root().join("tools/lazer-oracle/scripts/toolbar.json")).expect("script")).expect("script json");
    // the oracle's host clock at t = 0 is the whole seconds of the toolbar clock's "running" text at t = 0
    let first = golden_doc["snapshots"][0]["nodes"].as_array().expect("nodes");
    let running = first.iter().filter_map(|n| n["text"].as_str()).find(|t| t.starts_with("00:00:")).expect("the running time text");
    let clock_at_zero = running[6..].parse::<f64>().expect("seconds") * 1000.0;
    let mut s = ToolbarSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: TIMES.to_vec(), assets, script, clock_at_zero, grey_offline: false });
    s.run(6000.0);
    Some(s)
}

fn golden() -> Option<(PathBuf, Value)> {
    let path = root().join("reference/golden/ui/toolbar/toolbar.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        skipped!("{} is missing", path.display());
        return None;
    };
    Some((path, serde_json::from_str(&text).expect("golden json")))
}

#[test]
fn toolbar_tree_matches_the_oracle() {
    let Some(py) = python() else {
        skipped!("python is missing");
        return;
    };
    let Some((path, doc)) = golden() else { return };
    let Some(s) = slice(&doc) else { return };
    let pid = std::process::id();
    let reduced = std::env::temp_dir().join(format!("osu-lazer-toolbar-golden-{pid}.json"));
    let ours = std::env::temp_dir().join(format!("osu-lazer-toolbar-{pid}.json"));
    reduce(&path, &reduced);
    s.write_document(&ours, "toolbar").expect("write the dump");
    let out = Command::new(py).arg("-I").arg(root().join("tools/ui-compare/ui_compare.py")).arg("tree").arg(&reduced).arg(&ours).output().expect("python runs");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    if std::env::var_os("OSU_LAZER_KEEP_DUMPS").is_some() {
        eprintln!("dumps kept at {} and {}", reduced.display(), ours.display());
    } else {
        std::fs::remove_file(&reduced).ok();
        std::fs::remove_file(&ours).ok();
    }
    assert!(out.status.code().is_some_and(|c| c <= 1) && !text.contains("Traceback"), "ui_compare.py failed ({}):\n{text}", out.status);
    let mut checked = 0;
    for line in text.lines() {
        if !line.starts_with("tree t=") {
            continue;
        }
        assert!(!line.contains("FAIL"), "{line}\n{text}");
        checked += 1;
    }
    assert_eq!(checked, TIMES.len(), "every snapshot is compared:\n{text}");
}

/// `ScreenOffsetContainer.X` and `ScreenContainer`'s colour: lazer's `OsuGame` offset and dim of the screen behind an open settings panel.
#[test]
fn screen_behind_the_settings_panel_matches_the_oracle() {
    let Some((_, doc)) = golden() else { return };
    let Some(s) = slice(&doc) else { return };
    let node = |snap: &Value, path: &str| snap["nodes"].as_array().expect("nodes").iter().find(|n| n["path"] == path).cloned().unwrap_or_else(|| panic!("no node {path}"));
    for (snap, ours) in doc["snapshots"].as_array().expect("snapshots").iter().zip(&s.snapshots) {
        let t = ours.time;
        let x = node(snap, "0.0")["quad"][0].as_f64().expect("x") as f32;
        let grey = node(snap, "0.0.0")["draw_colour"][0].as_f64().expect("grey") as f32;
        assert!((x - ours.screen.0).abs() <= 0.5, "t={t}: the screen is {x} px from the left in lazer, {} in osu-rs", ours.screen.0);
        assert!((grey - ours.screen.1).abs() <= 1.0 / 255.0 + 1e-6, "t={t}: the screen's grey level is {grey} in lazer, {} in osu-rs", ours.screen.1);
    }
    // the screens start below the toolbar (`toolbarOffset`)
    let y = node(&doc["snapshots"][0], "0.0.0")["quad"][1].as_f64().expect("y") as f32;
    let off = s.toolbar.offset(&s.tree) * 1920.0 / 1365.3334;
    assert!((y - off).abs() <= 0.5, "the screen starts {y} px from the top in lazer, the toolbar's offset is {off}");
}
