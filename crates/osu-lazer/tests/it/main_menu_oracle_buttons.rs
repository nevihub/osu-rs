//! The online buttons' offline look against the oracle: in lazer's Play state (no daily-challenge info, the
//! dummy API offline for rooms) `multi` and `playlists` are present and coloured, `solo` is present, and the
//! `daily challenge` button stays contracted (hidden), exactly as `DailyChallengeButton.UpdateState` does with
//! no room. Golden `reference/golden/ui/mm-a/main-menu-play.json` (target `main-menu-play`, two identical runs),
//! compared button by button (present, alpha, quad) with our slice in lazer's own mode (`grey_unavailable: false`).
//!
//! The app instead greys out `multi`/`playlists` (osu-rs's offline look, a `shortcut:` in `button.rs`); that look
//! is checked here too, as our own behaviour on top of the proven lazer look.
//!
//! Skips when the golden or `.assets/lazer` are missing.

use osu_lazer::main_menu::slice::{MainMenuSlice, SliceConfig, Target};
use serde_json::Value;
use std::collections::HashMap;
use crate::common::root;

#[derive(Debug, Clone)]
struct ButtonLook {
    kind: String,
    present: bool,
    alpha: f64,
    quad: Vec<f64>,
}

/// The look of the button carrying `label`'s text node: the nearest ancestor that is a menu button.
fn button_look(nodes: &[Value], label: &str) -> Option<ButtonLook> {
    let by_path: HashMap<&str, &Value> = nodes.iter().map(|n| (n["path"].as_str().expect("path"), n)).collect();
    let text = nodes.iter().find(|n| n.get("text").and_then(|t| t.as_str()) == Some(label))?;
    let mut path = text["path"].as_str().expect("path").to_string();
    loop {
        let node = by_path.get(path.as_str())?;
        let kind = node["type"].as_str().unwrap_or("");
        if kind == "MainMenuButton" || kind == "DailyChallengeButton" {
            return Some(ButtonLook {
                kind: kind.to_string(),
                present: node["present"].as_bool().unwrap_or(false),
                alpha: node["alpha"].as_f64().unwrap_or(0.0),
                quad: node["quad"].as_array().map(|q| q.iter().map(|v| v.as_f64().unwrap_or(0.0)).collect()).unwrap_or_default(),
            });
        }
        path = path.rsplit_once('.').map(|(p, _)| p.to_string())?;
    }
}

fn slice_nodes(grey: bool) -> Option<Vec<Value>> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    let mut slice = MainMenuSlice::new(SliceConfig { width: 1920, height: 1080, target: Target::MenuPlay, snapshot_times: vec![3000.0], assets, script: Value::Null, grey_unavailable: grey, menu_tips: true });
    slice.run(3000.0);
    let snap = slice.snapshots.iter().find(|s| s.time == 3000.0).expect("3000 ms snapshot");
    Some(snap.lines.iter().map(|l| serde_json::from_str(l).expect("dump line")).collect())
}

/// Lazer offline: `multi`/`playlists` present, `daily challenge` contracted away, in the Play state.
#[test]
fn online_buttons_offline_look_matches_the_oracle() {
    let golden_path = root().join("reference/golden/ui/mm-a/main-menu-play.json");
    let Ok(text) = std::fs::read_to_string(&golden_path) else {
        skipped!("no golden {}", golden_path.display());
        return;
    };
    let gold: Value = serde_json::from_str(&text).expect("golden json");
    let snap = gold["snapshots"].as_array().expect("snapshots").last().expect("last snapshot");
    assert_eq!(snap["time"].as_f64(), Some(3000.0));
    let theirs = snap["nodes"].as_array().expect("nodes");
    let Some(ours) = slice_nodes(false) else { return };
    for label in ["solo", "multi", "playlists", "daily challenge"] {
        let want = button_look(theirs, label).unwrap_or_else(|| panic!("{label} in the golden"));
        let have = button_look(&ours, label).unwrap_or_else(|| panic!("{label} in our dump"));
        assert_eq!(have.kind, want.kind, "{label} button type");
        assert_eq!(have.present, want.present, "{label} present");
        assert!((have.alpha - want.alpha).abs() <= 1.0 / 255.0, "{label} alpha: ours {}, lazer {}", have.alpha, want.alpha);
        if want.present {
            assert_eq!(have.quad.len(), want.quad.len(), "{label} quad");
            for (h, w) in have.quad.iter().zip(&want.quad) {
                assert!((h - w).abs() <= 0.5, "{label} quad {h} vs {w} (ours {have:?}, lazer {want:?})");
            }
        }
    }
    // daily challenge is its own class and stays contracted (present nowhere) offline
    let daily = button_look(theirs, "daily challenge").expect("daily in golden");
    assert_eq!(daily.kind, "DailyChallengeButton");
    assert!(!daily.present, "lazer keeps the daily challenge button contracted with no room");
}

/// Our app's own greyed look on top of the proven one: `multi`/`playlists` at half alpha, daily still contracted.
#[test]
fn greyed_online_buttons_stay_contracted_and_greyed() {
    let Some(ours) = slice_nodes(true) else { return };
    let by_path: HashMap<&str, &Value> = ours.iter().map(|n| (n["path"].as_str().expect("path"), n)).collect();
    for label in ["multi", "playlists"] {
        let look = button_look(&ours, label).unwrap_or_else(|| panic!("{label} in our dump"));
        assert!(look.present, "{label} is shown (greyed) in the Play state");
        // the button's background carries the half-transparent white of the disabled look
        let text = ours.iter().find(|n| n.get("text").and_then(|t| t.as_str()) == Some(label)).expect("text");
        let mut path = text["path"].as_str().expect("path").to_string();
        let mut found = false;
        while let Some((parent, _)) = path.rsplit_once('.') {
            path = parent.to_string();
            let node = by_path[path.as_str()];
            if node["type"] == "MainMenuButton" {
                let bg = format!("{path}.0");
                let a = by_path[bg.as_str()]["colour"].as_array().expect("background colour");
                assert_eq!(a[3].as_f64(), Some(0.5), "{label} background alpha (greyed): {a:?}");
                found = true;
                break;
            }
        }
        assert!(found, "{label} button ancestor");
    }
    let daily = button_look(&ours, "daily challenge").expect("daily in our dump");
    assert!(!daily.present, "daily challenge stays contracted offline");
}
