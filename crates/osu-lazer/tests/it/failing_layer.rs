//! `FailingLayer` (the playfield's red edges at low health; rows "Playfield: fade to red at low health" and "Failing health state") against
//! lazer's own layer: 17 consecutive 4 ms frames of a play with no input (`ui-tree fail`, `check/capture_failing_layer.sh`,
//! golden `reference/golden/fail-layer/fail.json`, two oracle runs identical but for `wall_ms`) around the moment health falls under 0.2.
//!
//! The layer is fed our own judge's health: `osu-judge` plays `linear.osu` with no input in the oracle host's 4 ms steps (its health at the
//! golden frames is asserted against the golden's `player.health`), and the layer loads 1000 ms before the first golden frame on the
//! stepped clock, so its own 400 ms `updateState` fade runs through instead of being skipped. Every node of the layer's subtree is then
//! compared by `ui_compare.py tree`: the container's alpha (the lerp `boxes.Alpha = Lerp(boxes.Alpha, target, ElapsedFrameTime * 0.01f)`
//! one frame at a time), the colour `Red`, the additive blending, the two gradient boxes (width 0.2, anchors, colours) and the quads.

use osu_lazer::hud::failing::FailingLayer;
use osu_ui::*;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

use crate::common::{compare_trees, present_nodes, python, root};

/// the golden layer's size in lazer's scaled units (the 1920x1080 window at UI scale 1.40625)
const SCALED: (f32, f32) = (1_365.333_4, 768.0);
const SCALE: f32 = 1.40625;

/// The nodes of the golden snapshot in the `FailingLayer` subtree, re-rooted at `0` as `dump_node` roots ours; none when the dump (made with
/// `--only-present`) has no layer, which is lazer's layer faded to alpha 0.
fn layer_nodes(snap: &Value) -> Vec<Value> {
    let nodes = snap["nodes"].as_array().expect("nodes");
    let Some(start) = nodes.iter().position(|n| n["type"] == "FailingLayer") else { return Vec::new() };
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

/// Our judge's health in a no-input play of `linear.osu`, stepped 4 ms at a time from `from` and then at each of `requested` (the
/// layer's frame times and the golden frames, which need not share a grid), keyed by millisecond. Also asserts the judge's health at
/// the golden frames is the golden's `player.health` (the feed the layer reads in lazer is its health processor's value).
fn judge_healths(from: f64, requested: &[f64], golden_health: &HashMap<i64, f64>) -> HashMap<i64, f64> {
    let bytes = std::fs::read(root().join("reference/maps/linear.osu")).expect("linear.osu");
    let playable = Arc::new(osu_core::load_playable(&bytes, &osu_core::Mods::none()).expect("linear playable"));
    let mut judge = osu_judge::Judge::new(playable);
    let mut out = Vec::new();
    let mut healths = HashMap::new();
    let mut t = from;
    while t < requested[0] - 1e-9 {
        judge.update(t, osu_core::Vec2::new(0.0, 0.0), false, false, &mut out);
        t += 4.0;
    }
    for &rt in requested {
        judge.update(rt, osu_core::Vec2::new(0.0, 0.0), false, false, &mut out);
        healths.insert((rt * 1000.0).round() as i64, judge.health());
    }
    for (ms, want) in golden_health {
        let got = (healths[ms] - *want).abs();
        assert!(got <= 1e-6, "our judge's health at {ms} ms is {} vs lazer's {want} (off by {got})", healths[ms]);
    }
    healths
}

/// The compare's report for our layer fed our judge's health (`None`: the golden is missing, said with `skipped!`). `health_offset` is
/// added to the fed health, to plant a fault.
fn compare(health_offset: f64) -> Option<(bool, String)> {
    compare_with("fail", true, health_offset, 1000.0)
}

/// `golden`: the file under `reference/golden/fail-layer`; `fade_playfield`: `OsuSetting.FadePlayfieldWhenHealthLow` as the golden was made with.
fn compare_with(golden: &str, fade_playfield: bool, health_offset: f64, load_before_first_ms: f64) -> Option<(bool, String)> {
    let path = root().join(format!("reference/golden/fail-layer/{golden}.json"));
    let Some(py) = python() else {
        skipped!("no python (tried python3, python, py -3)");
        return None;
    };
    if !path.exists() {
        skipped!("{} is missing (check/capture_failing_layer.sh)", path.display());
        return None;
    }
    if !root().join("reference/maps/linear.osu").exists() {
        skipped!("reference/maps/linear.osu is missing");
        return None;
    }
    let g: Value = serde_json::from_str(&std::fs::read_to_string(&path).expect("golden")).expect("golden json");
    let snaps = g["snapshots"].as_array().expect("snapshots");
    let gameplays: Vec<f64> = snaps.iter().map(|s| s["gameplay_time"].as_f64().expect("gameplay_time")).collect();
    let golden_health: HashMap<i64, f64> =
        snaps.iter().map(|s| ((s["gameplay_time"].as_f64().expect("gameplay_time") * 1000.0).round() as i64, s["player"]["health"].as_f64().expect("health"))).collect();
    let first = gameplays[0];
    // the exact frame times the layer loop below asks for (its grid re-anchors on each golden frame)
    let requested: Vec<f64> = {
        let mut v: Vec<f64> = Vec::new();
        let mut t = first - load_before_first_ms;
        for &g in &gameplays {
            while t < g - 1e-9 {
                v.push(t);
                t += 4.0;
            }
            v.push(g);
            t = g + 4.0;
        }
        v
    };
    let healths = judge_healths(first - 5000.0, &requested, &golden_health);
    let health_at = |t: f64| healths[&((t * 1000.0).round() as i64)];

    // the layer loads `load_before_first_ms` before the first golden frame: its 400 ms `updateState` fade runs through the stepped
    // frames below (for `fail-off-early` the first frame is 48 ms after the load, so the fade-out itself is compared)
    let load_t = first - load_before_first_ms;
    let mut tree = Tree::new();
    let clock = tree.add_clock(load_t);
    let root_id = tree.root();
    tree.set_size(root_id, v2(1920.0, 1080.0));
    let host = tree.add(root_id, Kind::Container);
    tree.set_size(host, v2(SCALED.0, SCALED.1));
    tree.set_scale(host, v2(SCALE, SCALE));
    tree.set_clock(host, Some(clock));
    let mut layer = FailingLayer::add(&mut tree, host);
    layer.set_enabled(&mut tree, fade_playfield);

    let (mut theirs, mut ours) = (Vec::new(), Vec::new());
    let mut t = load_t;
    for (snap, &g) in snaps.iter().zip(&gameplays) {
        while t < g - 1e-9 {
            layer.update(&mut tree, health_at(t) + health_offset, 4.0);
            tree.set_clock_time(clock, t);
            tree.update();
            t += 4.0;
        }
        layer.update(&mut tree, health_at(g) + health_offset, 4.0);
        tree.set_clock_time(clock, g);
        tree.update();
        t = g + 4.0;
        let doc = |nodes: Vec<Value>| serde_json::json!({ "time": snap["time"], "gameplay_time": snap["gameplay_time"], "node_count": nodes.len(), "nodes": nodes });
        theirs.push(doc(layer_nodes(snap)));
        ours.push(doc(present_nodes(&tree, layer.root)));
    }
    Some(compare_trees(py, theirs, ours, [1920, 1080], "failing-layer"))
}

/// PROVEN against the oracle: the layer's subtree matches at all 17 frames (alpha 0 until health falls under 0.2, then the lerp step by step).
#[test]
fn the_failing_layer_matches_lazer_frame_by_frame() {
    let Some((ok, text)) = compare(0.0) else { return };
    assert!(ok, "the failing layer differs from lazer's:\n{text}");
    assert!(text.contains("tree t=7112") && text.contains("PASS"), "{text}");
}

/// Planted fault, kept as a test: a layer that reads the health a little too high (the threshold 0.2 comes late) fails the compare.
#[test]
fn a_layer_fed_the_wrong_health_fails_the_compare() {
    let Some((ok, text)) = compare(0.01) else { return };
    assert!(!ok, "a layer given 0.01 more health still matched:\n{text}");
}

/// Row "Setting: Fade playfield to red at low health", PROVEN against the oracle with the setting off: `ui-tree fail --setting
/// FadePlayfieldWhenHealthLow=off` (golden `reference/golden/fail-layer/fail-off.json`, the same 17 frames and the same health as `fail.json`, two
/// runs equal but for `wall_ms`) has no `FailingLayer` in the tree at any frame (`FailingLayer.updateState` fades it to 0), where `fail.json`
/// has it faded in with the health under 0.2. Ours, switched off, must show nothing either.
#[test]
fn the_failing_layer_is_gone_with_the_setting_off_as_in_lazer() {
    let Some((ok, text)) = compare_with("fail-off", false, 0.0, 1000.0) else { return };
    assert!(ok, "the layer with the setting off differs from lazer's:
{text}");
}

/// The layer's own 400 ms `updateState` fade, compared while it runs: with the setting off the layer fades out from its load
/// (`ui-tree fail --setting FadePlayfieldWhenHealthLow=off`, host 300/404/552/652 ms, golden `fail-layer/fail-off-early.json`, two
/// oracle runs identical in the layer subtree): alpha 0.5277 at gameplay 47 ms, 0.0916 at 149 ms, 0.0010 at 296 ms, gone at 396 ms.
/// Ours loads 48 ms before the first frame (the load moment the golden's alphas give) and steps 4 ms frames to each snapshot.
#[test]
fn the_failing_layer_fades_out_over_400_ms_like_lazer() {
    let Some((_ok, text)) = compare_with("fail-off-early", false, 0.0, 48.0) else { return };
    // until gameplay ~300 ms the Player screen is still entering, which scales and rotates everything under it (the layer's quad
    // and draw colour carry that transition, as in the skip overlay compare); the layer's own alpha is compared at every snapshot
    let mut time = 0.0;
    let mut unexpected = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("tree t=") {
            time = rest.split_whitespace().next().expect("time").parse().expect("time number");
        }
        let screen_entry = (time == 300.0 || time == 404.0) && (line.contains("[geometry]") || line.contains("[colour]"));
        if line.contains("[p:") && !screen_entry {
            unexpected.push(format!("t={time}: {}", line.trim()));
        }
    }
    assert!(text.contains("tree t=300") && text.contains("tree t=652"), "the early snapshots were not compared:\n{text}");
    assert!(unexpected.is_empty(), "the 400 ms fade-out differs from lazer's:\n{}", unexpected.join("\n"));
}

/// Planted fault, kept as a test: a layer that ignores the setting (stays faded in) fails the fade-out compare at the early frames.
#[test]
fn a_layer_that_ignores_the_setting_fails_the_fade_out_compare() {
    let Some((ok, text)) = compare_with("fail-off-early", true, 0.0, 48.0) else { return };
    assert!(!ok, "a layer that stayed faded in still matched the fade-out golden:\n{text}");
}

/// Planted fault, kept as a test: a layer that ignores the setting still draws at low health and fails the compare against the setting-off golden.
#[test]
fn a_layer_that_ignores_the_setting_fails_the_off_compare() {
    let Some((ok, text)) = compare_with("fail-off", true, 0.0, 1000.0) else { return };
    assert!(!ok, "a layer that ignored the setting still matched the setting-off golden:
{text}");
}
