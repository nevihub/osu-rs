//! `FailingLayer` (the playfield's red edges at low health; rows "Playfield: fade to red at low health" and "Failing health state") against
//! lazer's own layer: 17 consecutive 4 ms frames of a play with no input (`ui-tree fail`, `check/capture_failing_layer.sh`,
//! golden `reference/golden/fail-layer/fail.json`, two oracle runs identical but for `wall_ms`) around the moment health falls under 0.2.
//!
//! Each frame the layer is fed what lazer's own layer read: its `Current` (the health) and its `Clock.ElapsedFrameTime` (both in the
//! snapshot's `player.failing_layer`). Every node of the layer's subtree is then compared by `ui_compare.py tree`: the container's alpha
//! (the lerp `boxes.Alpha = Lerp(boxes.Alpha, target, ElapsedFrameTime * 0.01f)` one frame at a time), the colour `Red`, the additive blending,
//! the two gradient boxes (width 0.2, anchors, colours) and the quads on screen.

use osu_lazer::hud::failing::FailingLayer;
use osu_ui::*;
use serde_json::Value;

use crate::common::{compare_trees, present_nodes, python, root};

/// the golden layer's size in lazer's scaled units (the 1920x1080 window at UI scale 1.40625)
const SCALED: (f32, f32) = (1_365.333_4, 768.0);
const SCALE: f32 = 1.40625;

/// The nodes of the golden snapshot in the `FailingLayer` subtree, re-rooted at `0` as `dump_node` roots ours.
fn layer_nodes(snap: &Value) -> Vec<Value> {
    let nodes = snap["nodes"].as_array().expect("nodes");
    let start = nodes.iter().position(|n| n["type"] == "FailingLayer").expect("the snapshot has a FailingLayer");
    let head = nodes[start]["path"].as_str().expect("path").to_string();
    let mut out = Vec::new();
    for n in &nodes[start..] {
        let p = n["path"].as_str().expect("path");
        if p != head && !p.starts_with(&format!("{head}.")) {
            break;
        }
        let mut n = n.clone();
        n["path"] = Value::String(format!("0{}", &p[head.len()..]));
        out.push(n);
    }
    out
}

/// The compare's report for our layer fed the golden's frames (`None`: the golden is missing, said with `skipped!`). `health_of` may
/// change what the layer is given, to plant a fault.
fn compare(health_of: impl Fn(f64) -> f64) -> Option<(bool, String)> {
    let path = root().join("reference/golden/fail-layer/fail.json");
    let Some(py) = python() else {
        skipped!("no python");
        return None;
    };
    if !path.exists() {
        skipped!("{} is missing (check/capture_failing_layer.sh)", path.display());
        return None;
    }
    let g: Value = serde_json::from_str(&std::fs::read_to_string(&path).expect("golden")).expect("golden json");

    let mut tree = Tree::new();
    let clock = tree.add_clock(0.0);
    let root_id = tree.root();
    tree.set_size(root_id, v2(1920.0, 1080.0));
    let host = tree.add(root_id, Kind::Container);
    tree.set_size(host, v2(SCALED.0, SCALED.1));
    tree.set_scale(host, v2(SCALE, SCALE));
    tree.set_clock(host, Some(clock));
    let mut layer = FailingLayer::add(&mut tree, host);
    // the layer has been loaded for seconds: its 400 ms fade-in (`updateState`) is over
    tree.set_clock_time(clock, 1000.0);

    let (mut theirs, mut ours) = (Vec::new(), Vec::new());
    for snap in g["snapshots"].as_array().expect("snapshots") {
        let probe = &snap["player"]["failing_layer"];
        layer.update(&mut tree, health_of(probe["current"].as_f64().expect("current")), probe["elapsed_frame_time"].as_f64().expect("elapsed"));
        tree.update();
        let doc = |nodes: Vec<Value>| serde_json::json!({ "time": snap["time"], "gameplay_time": snap["gameplay_time"], "node_count": nodes.len(), "nodes": nodes });
        theirs.push(doc(layer_nodes(snap)));
        ours.push(doc(present_nodes(&tree, layer.root)));
    }
    Some(compare_trees(py, theirs, ours, [1920, 1080], "failing-layer"))
}

/// PROVEN against the oracle: the layer's subtree matches at all 17 frames (alpha 0 until health falls under 0.2, then the lerp step by step).
#[test]
fn the_failing_layer_matches_lazer_frame_by_frame() {
    let Some((ok, text)) = compare(|h| h) else { return };
    assert!(ok, "the failing layer differs from lazer's:\n{text}");
    assert!(text.contains("tree t=7112") && text.contains("PASS"), "{text}");
}

/// Planted fault, kept as a test: a layer that reads the health a little too high (the threshold 0.2 comes late) fails the compare.
#[test]
fn a_layer_fed_the_wrong_health_fails_the_compare() {
    let Some((ok, text)) = compare(|h| h + 0.01) else { return };
    assert!(!ok, "a layer given 0.01 more health still matched:\n{text}");
}
