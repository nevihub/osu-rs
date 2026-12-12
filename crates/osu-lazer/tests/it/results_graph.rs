//! Row "Results: hit error distribution graph": the graph's bars growing, against lazer's own graph hosted alone.
//!
//! Golden `reference/golden/results-graph/graph.json` (oracle target `results-graph`, `check/capture_results_graph.sh`):
//! lazer's `HitEventTimingDistributionGraph` (800x150 at 100,100) over `catmull.osu`'s synthetic hit events, snapshots at
//! 0, 100, 200, 300, 400 and 1000 ms on the stepped clock. In the full results screen the same growth starts when the
//! panel's async content lands (wall time there, so `results_stats.rs` only sees it settled); hosted alone the bars grow
//! from their load (`Bar.LoadComplete` schedules `updateMetrics`: `MoveToY`/`ResizeHeightTo` over 300 ms `OutQuint` from
//! height 0), which is what these snapshots prove: a fill of 250 ms reads 0.922 of full height at 100 ms where the golden
//! reads 0.868, far outside the 0.5 px tree tolerance. No node is cut: the whole graph subtree is compared at every
//! snapshot through `ui_compare.py tree` (via `common::compare_trees`).

use osu_lazer::main_menu::events::load_fonts;
use osu_lazer::results::slice::synthetic_hit_events;
use osu_lazer::results::stat_items::TimingGraph;
use osu_lazer::song_select::host::{scaling_content, set_scaling};
use osu_lazer::song_select::ui::Circulars;
use osu_ui::*;
use std::rc::Rc;
use crate::common::{compare_trees, python, root};

const TIMES: [f64; 6] = [0.0, 100.0, 200.0, 300.0, 400.0, 1000.0];

#[test]
fn bars_grow_over_300ms_like_the_oracle() {
    let golden_path = root().join("reference/golden/results-graph/graph.json");
    let assets = root().join(".assets/lazer");
    let Some(py) = python() else {
        skipped!("no python (tried python3, python, py -3)");
        return;
    };
    if !golden_path.exists() || !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!("no golden {} or no .assets/lazer fonts", golden_path.display());
        return;
    }
    let golden: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).expect("golden")).expect("golden json");
    let osu = std::fs::read(root().join("reference/maps/catmull.osu")).expect("reference map");
    let events = synthetic_hit_events(&osu);
    let timed: Vec<_> = events.iter().copied().filter(|e| e.timed).collect();

    let mut tree = Tree::new();
    tree.set_fonts(load_fonts(&assets));
    let win = tree.root();
    tree.set_size(win, v2(1920.0, 1080.0));
    // lazer: OsuGame's scaling container (1024x768 design scaled to the window), which the oracle host also uses
    let content = scaling_content(&mut tree, win);
    set_scaling(&mut tree, content, v2(1920.0, 1080.0));

    let circulars = Circulars::default();
    let circ = circulars.clone();
    let mut graph = TimingGraph::new(&mut tree, Rc::new(move |n| circ.add(n)), content, &timed, 150.0).expect("events count");
    // the oracle case's own placement: Size 800x150 at Position 100,100
    tree.set_relative_size_axes(graph.root, Axes::NONE);
    tree.set_size(graph.root, v2(800.0, 150.0));
    tree.set_position(graph.root, v2(100.0, 100.0));

    // one frame per 4 ms step, as the oracle host steps: layout/transforms, the graph's per-frame work (its bars start
    // their growth on the first frame they have a height, as `LoadComplete`'s scheduled task does in lazer), then the
    // transforms that work started, applied in the same frame
    let mut ours: Vec<serde_json::Value> = Vec::new();
    let mut t = 0.0;
    loop {
        tree.set_clock_time(ClockId(0), t);
        tree.update();
        graph.update(&mut tree);
        circulars.update(&mut tree);
        tree.update();
        circulars.update(&mut tree);
        if TIMES.contains(&t) {
            tree.read_all();
            let state = |id: NodeId| (tree.node(id).load_state.name(), tree.node(id).is_alive);
            let mut lines = Vec::new();
            osu_ui::dump::dump_node(&tree, graph.root, &state, &mut lines);
            let nodes: Vec<serde_json::Value> = lines.iter().map(|l| serde_json::from_str(l).expect("dump line")).collect();
            ours.push(serde_json::json!({ "time": t, "node_count": nodes.len(), "nodes": nodes }));
        }
        if t >= 1000.0 {
            break;
        }
        t += 4.0;
    }
    assert_eq!(ours.len(), TIMES.len(), "our snapshots");

    let theirs: Vec<serde_json::Value> = golden["snapshots"]
        .as_array()
        .expect("snapshots")
        .iter()
        .map(|s| serde_json::json!({ "time": s["time"], "node_count": s["node_count"], "nodes": s["nodes"] }))
        .collect();
    assert_eq!(theirs.len(), TIMES.len(), "the golden's snapshots (capture with --times 0,100,200,300,400,1000)");
    let (ok, text) = compare_trees(py, theirs, ours, [1920, 1080], "results-graph");
    assert!(ok && text.contains("PASS"), "the timing graph differs from lazer's:\n{text}");
}
