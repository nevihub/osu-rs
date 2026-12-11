//! The rig every `*slice` oracle check shares: the stepped clock (`STEP_MS`, `run_steps`), the
//! script drain and input core, the snapshot/document/write shape of the oracle's `ui-tree` dumps,
//! and the standard tree dump states. Each slice keeps its own screen, `step` extras and document
//! fields; only the boilerplate lives here so a change lands once.

use osu_ui::{Input, Key, MouseButton, NodeId, Tree, v2};
use serde_json::{json, Value};
use std::path::Path;

/// The frame step of the captures (`step_ms`).
pub const STEP_MS: f64 = 4.0;

/// The tree dump of a slice at one time.
pub struct Snapshot {
    pub time: f64,
    pub lines: Vec<String>,
}

/// Runs frames `0, step, 2 * step ... end` (inclusive), calling `step(t)` per frame.
pub fn run_steps(end: f64, step: impl FnMut(f64)) {
    run_steps_from(end, 0, step);
}

/// Runs frames from index `start` (negative: frames before time 0) to `end` inclusive.
pub fn run_steps_from(end: f64, start: i64, mut step: impl FnMut(f64)) {
    let mut i = start;
    loop {
        let t = i as f64 * STEP_MS;
        if t > end {
            break;
        }
        step(t);
        i += 1;
    }
}

/// The script events due at `t`, consumed from `script` at `*done`. With `positive_only` the
/// events at t = 0 are held back (the oracle's first frame carries no input).
pub fn drain_script(script: &[Value], done: &mut usize, t: f64, positive_only: bool) -> Vec<Value> {
    let mut due = Vec::new();
    while *done < script.len() && script[*done]["t"].as_f64().unwrap_or(f64::MAX) <= t && (!positive_only || t > 0.0) {
        due.push(script[*done].clone());
        *done += 1;
    }
    due
}

/// An input event of an oracle script as the framework's input.
pub fn script_input(e: &Value, inputs: &mut Vec<Input>) {
    match e["type"].as_str().unwrap_or("") {
        "move" => inputs.push(Input::MouseMove(v2(e["x"].as_f64().unwrap_or(0.0) as f32, e["y"].as_f64().unwrap_or(0.0) as f32))),
        "key" | "key_down" | "key_up" => {
            let kind = e["type"].as_str().unwrap_or("key");
            let key = Key::parse(e["key"].as_str().expect("key name"));
            if kind != "key_up" {
                inputs.push(Input::Key(key, true));
            }
            if kind != "key_down" {
                inputs.push(Input::Key(key, false));
            }
        }
        "click" | "mouse_down" | "mouse_up" => {
            let name = e["button"].as_str().unwrap_or("left");
            let mut chars = name.chars();
            let capitalised: String = chars.next().map(|c| c.to_ascii_uppercase().to_string() + chars.as_str()).unwrap_or_default();
            let b = MouseButton::parse(&capitalised);
            if e["type"].as_str() != Some("mouse_up") {
                inputs.push(Input::MouseButton(b, true));
            }
            if e["type"].as_str() != Some("mouse_down") {
                inputs.push(Input::MouseButton(b, false));
            }
        }
        "scroll" => inputs.push(Input::Scroll {
            delta: v2(e["dx"].as_f64().unwrap_or(0.0) as f32, e["dy"].as_f64().unwrap_or(0.0) as f32),
            precise: e["precise"].as_bool().unwrap_or(false),
        }),
        other => panic!("unknown script event type {other}"),
    }
}

/// One snapshot in the oracle's `ui-tree` shape, parsed from its dump lines.
pub fn snapshot_json(time: f64, lines: &[String], png_stem: Option<&str>) -> Value {
    let nodes: Vec<Value> = lines.iter().map(|l| serde_json::from_str(l).expect("dump line")).collect();
    match png_stem {
        Some(stem) => json!({ "time": time, "host_time": time, "png": format!("{stem}.t{time}.png"), "node_count": nodes.len(), "nodes": nodes }),
        None => json!({ "time": time, "host_time": time, "node_count": nodes.len(), "nodes": nodes }),
    }
}

/// The snapshots of a plain-[`Snapshot`] slice in the oracle's shape.
pub fn snapshots_json(snapshots: &[Snapshot], png_stem: Option<&str>) -> Vec<Value> {
    snapshots.iter().map(|s| snapshot_json(s.time, &s.lines, png_stem)).collect()
}

/// The output document in the oracle's `ui-tree` shape (`reference/golden/SCHEMA.md`), without the
/// slice-specific fields (`renderer`, `trace`, ...), which the caller adds.
pub fn document(target: &str, width: u32, height: u32, root: &str, snapshots: Vec<Value>) -> Value {
    json!({
        "schema": 1,
        "lazer_version": "2026.1203.0",
        "target": target,
        "size": [width, height],
        "step_ms": STEP_MS,
        "skin": "argon",
        "root": root,
        "snapshots": snapshots,
    })
}

/// Writes `document` to `out` (JSON).
pub fn write_document(out: &Path, document: Value) -> std::io::Result<()> {
    std::fs::write(out, serde_json::to_string(&document).expect("serialise"))
}

/// The file stem of `out`, or `fallback` when it has none.
pub fn png_stem(out: &Path, fallback: &str) -> String {
    out.file_stem().and_then(|s| s.to_str()).unwrap_or(fallback).to_string()
}

/// The tree under `root` as dump lines, with the standard load state/aliveness.
pub fn dump(tree: &Tree, root: NodeId) -> Vec<String> {
    let state = |id: NodeId| (tree.node(id).load_state.name(), tree.node(id).is_alive);
    let mut lines = Vec::new();
    osu_ui::dump::dump_node(tree, root, &state, &mut lines);
    lines
}

/// [`dump`] with the cached dump walk.
pub fn dump_cached(tree: &Tree, root: NodeId) -> Vec<String> {
    let state = |id: NodeId| (tree.node(id).load_state.name(), tree.node(id).is_alive);
    let mut lines = Vec::new();
    osu_ui::dump::dump_node_cached(tree, root, &state, &mut lines);
    lines
}

/// The tree under `root` as dump lines, with load state from a per-node `loaded` table (the slices
/// that model `UpdateSubTree` loading themselves).
pub fn dump_loaded(tree: &Tree, root: NodeId, loaded: &[bool]) -> Vec<String> {
    let state = |id: NodeId| {
        let loaded = loaded.get(id.0 as usize).copied().unwrap_or(false);
        (if loaded { "Loaded" } else { "Ready" }, tree.node(id).is_alive)
    };
    let mut lines = Vec::new();
    osu_ui::dump::dump_node(tree, root, &state, &mut lines);
    lines
}
