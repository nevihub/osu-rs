//! The wheel over the player loader's settings pane (`ScrollContainer.OnScroll`) against lazer's own answer:
//! `reference/golden/loader-scroll/player-loader.json`, made by
//! `ui-tree player-loader --map reference/maps/linear.osu --size 1920x1080 --times <below> --script tools/lazer-oracle/scripts/player-loader-scroll.json`
//! (two runs agree on every node). The settings are shorter than the pane, so the wheel pulls the content past its end (`ClampExtension`) and
//! it springs back: the content's top edge is compared at every snapshot until the pane slides away (3000 ms).

use osu_lazer::player_loader::slice::PlayerLoaderSlice;
use osu_lazer::player_loader::LoaderConfig;
use osu_ui::{v2, Input};
use serde_json::Value;

use super::player_loader_slice::{linear, slice_with};
use crate::common::root;

/// The top edge of the settings pane's scrolled content in a snapshot's nodes.
fn content_top(nodes: &Value) -> Option<f64> {
    let nodes = nodes.as_array().unwrap();
    let scroll = nodes.iter().find(|n| n["type"] == "OsuScrollContainer")?["path"].as_str().unwrap().to_string();
    let content = nodes.iter().find(|n| n["path"].as_str() == Some(&format!("{scroll}.0")))?;
    content["quad"][1].as_f64()
}

#[test]
fn the_wheel_scrolls_the_settings_pane_as_in_lazer() {
    let golden_path = root().join("reference/golden/loader-scroll/player-loader.json");
    let script_path = root().join("tools/lazer-oracle/scripts/player-loader-scroll.json");
    if !golden_path.exists() {
        skipped!("no golden {}", golden_path.display());
        return;
    }
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).unwrap()).unwrap();
    let script: Value = serde_json::from_str(&std::fs::read_to_string(&script_path).unwrap()).unwrap();
    let times: Vec<f64> = golden["snapshots"].as_array().unwrap().iter().map(|s| s["time"].as_f64().unwrap()).collect();
    // a player that is never ready, so nothing leaves the screen while it is compared
    let Some(mut s): Option<PlayerLoaderSlice> = slice_with(1920, 1080, &times, &linear(), 1.0e9, LoaderConfig::default()) else { return };
    let events = script["events"].as_array().unwrap();
    let mut next = 0;
    let end = times.iter().cloned().fold(0.0, f64::max);
    let mut t = 0.0;
    while t <= end {
        // the oracle's script of time `t` is applied in the frame at `t`
        while next < events.len() && events[next]["t"].as_f64().unwrap() <= t {
            let e = &events[next];
            next += 1;
            match e["type"].as_str().unwrap() {
                "move" => s.pending_inputs.push(Input::MouseMove(v2(e["x"].as_f64().unwrap() as f32, e["y"].as_f64().unwrap() as f32))),
                "scroll" => s.pending_inputs.push(Input::Scroll { delta: v2(0.0, e["dy"].as_f64().unwrap() as f32), precise: false }),
                other => panic!("script event {other}"),
            }
        }
        s.step(t);
        t += osu_lazer::slice::STEP_MS;
    }
    let ours = s.document("player-loader-scroll");

    let mut checked = 0;
    let mut moved = 0;
    for (g, o) in golden["snapshots"].as_array().unwrap().iter().zip(ours["snapshots"].as_array().unwrap()) {
        let time = g["time"].as_f64().unwrap();
        if !(1400.0..=2500.0).contains(&time) {
            continue;
        }
        let (want, got) = (content_top(&g["nodes"]).expect("oracle pane"), content_top(&o["nodes"]).expect("our pane"));
        if want.abs() > 1.0 {
            moved += 1;
        }
        assert!((want - got).abs() <= 1.0, "t={time}: content top {got} vs {want}");
        checked += 1;
    }
    assert!(checked >= 8 && moved >= 4, "checked {checked}, moved {moved}");
}
