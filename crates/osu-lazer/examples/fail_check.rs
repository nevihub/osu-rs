//! Runs lazer's `FailOverlay` (ported on `osu-ui`) shown at t = 0 in the game's scaling container and writes its tree dump in the oracle's
//! JSON shape, to compare with the `fail` ui-tree target's overlay subtree.
//!
//! ```text
//! cargo run --release -p osu-lazer --example fail_check -- <out.json> <width> <height> [--times 12000,16000]
//! python -I crates/osu-lazer/check/fail_subset.py reference/golden/ui/fail.json <subset.json>
//! python -I tools/ui-compare/ui_compare.py tree <subset.json> <out.json>
//! ```

use osu_lazer::actions::global_action_bindings;
use osu_lazer::hover::LastHoverPlayback;
use osu_lazer::main_menu::events::load_fonts;
use osu_lazer::overlay::{add_fail_overlay, MenuActions, PlayInfo};
use osu_lazer::report::Pending;
use osu_lazer::rng;
use osu_lazer::slice::STEP_MS;
use osu_lazer::song_select::host::{scaling_content, set_scaling};
use osu_ui::icons::IconStore;
use osu_ui::*;
use serde_json::json;
use std::path::PathBuf;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: fail_check <out.json> <width> <height> [--times a,b,c]");
        std::process::exit(2);
    }
    let out = PathBuf::from(&args[1]);
    let width: u32 = args[2].parse().expect("width");
    let height: u32 = args[3].parse().expect("height");
    let times: Vec<f64> = match args.iter().position(|a| a == "--times") {
        Some(i) => args[i + 1].split(',').map(|t| t.parse().expect("time")).collect(),
        None => vec![0.0, 400.0, 1000.0, 3000.0],
    };
    let assets = PathBuf::from(".assets/lazer");
    let size = v2(width as f32, height as f32);
    rng::reseed(rng::ORACLE_SEED);
    let mut tree = Tree::new();
    tree.set_fonts(load_fonts(&assets));
    let mut input = InputManager::new();
    let root = tree.root();
    tree.set_size(root, size);
    let content = scaling_content(&mut tree, root);
    set_scaling(&mut tree, content, size);
    let global = tree.add(content, Kind::Container);
    tree.set_type_name(global, "GlobalActionContainer");
    tree.set_relative_size_axes(global, Axes::BOTH);
    tree.set_width(global, 1.0);
    tree.set_height(global, 1.0);
    tree.set_key_bindings(global, Some(global_action_bindings()));
    let icon = IconStore::load(&assets).expect("icon fonts").solid('\u{f019}');
    let actions = MenuActions { on_resume: None, on_retry: Some(Box::new(|_, _| {})), on_quit: Some(Box::new(|_, _| {})), footer_icon: icon };
    let overlay = add_fail_overlay(&mut tree, &mut input, global, actions, LastHoverPlayback::default(), || PlayInfo { progress: Some(2), accuracy: Some(0.0) });
    let mut pending = Pending::default();
    overlay.show(&mut tree, &mut pending);
    let end = times.iter().cloned().fold(0.0, f64::max);
    let mut snapshots = Vec::new();
    let mut t = 0.0;
    let mut loaded = false;
    while t <= end {
        tree.set_clock_time(ClockId(0), t);
        if !loaded {
            loaded = true;
            tree.update();
            overlay.load_complete(&mut tree, &mut pending);
        }
        input.update(&mut tree, t, &[]);
        tree.update();
        if times.contains(&t) {
            tree.read_all();
            let state = |id: NodeId| (tree.node(id).load_state.name(), tree.node(id).is_alive);
            let mut lines = Vec::new();
            osu_ui::dump::dump_node(&tree, overlay.node(), &state, &mut lines);
            let mut hidden: Vec<String> = Vec::new();
            // the oracle's `--only-present`: a node that is not present leaves out its whole subtree
            let nodes: Vec<serde_json::Value> = lines
                .iter()
                .map(|l| serde_json::from_str::<serde_json::Value>(l).expect("dump line"))
                .filter(|n| {
                    let path = n["path"].as_str().unwrap_or("").to_string();
                    if hidden.iter().any(|h| path.starts_with(&format!("{h}."))) {
                        return false;
                    }
                    if n["present"] == false {
                        hidden.push(path);
                        return false;
                    }
                    true
                })
                .collect();
            snapshots.push(json!({ "time": t, "host_time": t, "node_count": nodes.len(), "nodes": nodes }));
        }
        t += STEP_MS;
    }
    let doc = json!({ "schema": 1, "lazer_version": "2026.1203.0", "target": "fail", "size": [width, height], "step_ms": STEP_MS, "skin": "argon", "root": "FailOverlay on osu-ui", "snapshots": snapshots });
    std::fs::write(&out, serde_json::to_string(&doc).expect("serialise")).expect("write");
    println!("{}: {} snapshots", out.display(), snapshots.len());
}
