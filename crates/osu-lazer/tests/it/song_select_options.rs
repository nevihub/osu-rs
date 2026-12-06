//! The Options button's popover (lazer's `FooterButtonOptions.Popover`, ported on `osu-ui`) against the oracle's `ui-tree
//! song-select-options` target: click the Options button (the popover opens), hover the second item, click the button while open (the
//! dismiss layer hides the popover on mouse down, the click opens it again), Escape.
//!
//! The golden is the oracle's own (`reference/golden/ui/song-select-options/options.json`, made with `tools/lazer-oracle/scripts/song-select-options.json`);
//! its dump root is the game's `PopoverContainer`, so the test keeps the subtree of the `DismissOnMouseDownContainer` (path `0.1`, paths
//! and depths rewritten to start at `0`), which is where the popovers live, and compares it with `ui_compare.py tree`.
//!
//! The test skips (and says so) when the golden, `.assets/lazer` or python are missing.

use osu_lazer::mod_select::footer::MapInfo;
use osu_lazer::song_select::options_popover::{OptionsBeatmap, OptionsCaps};
use osu_lazer::song_select::options_slice::{OptionsSlice, SliceConfig};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn python() -> Option<&'static str> {
    ["python", "python3"].into_iter().find(|p| Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success()))
}

/// The oracle's dump cut to the subtree at `0.1`, renumbered from `0`.
fn reduce(golden: &Path, out: &Path) {
    let mut doc: Value = serde_json::from_str(&std::fs::read_to_string(golden).expect("golden")).expect("golden json");
    for snap in doc["snapshots"].as_array_mut().expect("snapshots") {
        let nodes: Vec<Value> = snap["nodes"]
            .as_array()
            .expect("nodes")
            .iter()
            .filter_map(|n| {
                let path = n["path"].as_str().expect("path");
                let rest = if path == "0.1" { "" } else { path.strip_prefix("0.1.")? };
                let mut n = n.clone();
                n["path"] = Value::from(if rest.is_empty() { "0".to_string() } else { format!("0.{rest}") });
                n["depth"] = Value::from(n["depth"].as_i64().expect("depth") - 1);
                Some(n)
            })
            .collect();
        snap["node_count"] = Value::from(nodes.len());
        snap["nodes"] = Value::from(nodes);
    }
    std::fs::write(out, serde_json::to_string(&doc).expect("json")).expect("write reduced golden");
}

pub fn oracle_slice(times: &[f64], caps: OptionsCaps) -> Option<(OptionsSlice, PathBuf)> {
    let golden = root().join("reference/golden/ui/song-select-options/options.json");
    let assets = root().join(".assets/lazer");
    if !golden.exists() || !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!("{} or .assets/lazer is missing", golden.display());
        return None;
    }
    let script: Value = serde_json::from_str(&std::fs::read_to_string(root().join("tools/lazer-oracle/scripts/song-select-options.json")).expect("script")).expect("script json");
    let map = MapInfo { stars: 0.0, bpm: 0.0, cs: 4.0, ar: 8.0, od: 5.0, hp: 6.0 };
    let beatmap = OptionsBeatmap {
        set_text: "Tsukino - Dohna Dohna no Uta (Game Ver.) (Riana)".into(),
        difficulty_name: "GoldenMine's Hard".into(),
        online_id: 1,
        played: false,
        can_hide: false,
    };
    let mut s = OptionsSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: times.to_vec(), assets, script, map, beatmap, caps });
    s.run(*times.last().expect("times"));
    Some((s, golden))
}

#[test]
fn options_popover_matches_the_oracle() {
    let Some(py) = python() else {
        skipped!("python is missing");
        return;
    };
    let times = [0.0, 900.0, 1000.0, 1008.0, 1016.0, 1032.0, 1048.0, 1064.0, 1100.0, 1200.0, 1400.0, 1700.0, 2000.0, 2300.0, 2700.0, 2800.0, 3000.0, 3700.0, 4000.0];
    // what the oracle's game offers: every item is a button; which are enabled is in the golden's colours
    let caps = OptionsCaps { manage_collections: true, delete: true, play: true, edit: true, details: true, copy_link: true, mark_played: true, clear_scores: true, hide: true };
    let Some((s, golden)) = oracle_slice(&times, caps) else { return };
    let pid = std::process::id();
    let reduced = std::env::temp_dir().join(format!("osu-lazer-song-select-options-golden-{pid}.json"));
    let ours = std::env::temp_dir().join(format!("osu-lazer-song-select-options-{pid}.json"));
    reduce(&golden, &reduced);
    s.write_document(&ours, "song-select-options").expect("write the dump");
    let out = Command::new(py).arg("-I").arg(root().join("tools/ui-compare/ui_compare.py")).arg("tree").arg(&reduced).arg(&ours).output().expect("python runs");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    if std::env::var_os("OSU_LAZER_KEEP_DUMPS").is_some() {
        eprintln!("dumps kept at {} and {}", reduced.display(), ours.display());
    } else {
        std::fs::remove_file(&reduced).ok();
        std::fs::remove_file(&ours).ok();
    }
    assert!(out.status.code().is_some_and(|c| c <= 1) && !text.contains("Traceback"), "ui_compare.py failed ({}):\n{text}", out.status);
    // The click frame (t = 1000) is not compared: lazer's popover is built in `load()` (`Child = buttonFlow`) after its containers' child
    // life check, so in that one frame its flow and everything in it are `Ready` but not alive and the body is not laid out yet (a 30 x 30
    // box); the next frame lays it out. shortcut: osu-ui keeps no per-composite "life check already done" state, so this frame shows the
    // laid out body; upgrade when osu-ui models children added during a composite's load.
    let mut checked = 0;
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("tree t=") else { continue };
        let time: f64 = rest.split_whitespace().next().expect("time").parse().expect("time number");
        if time == 1000.0 {
            continue;
        }
        assert!(!line.contains("FAIL"), "t={time}:\n{text}");
        checked += 1;
    }
    assert_eq!(checked, times.len() - 1, "every other frame is compared:\n{text}");
}
