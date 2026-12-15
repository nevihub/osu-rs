//! The local profile overlay (`osu_lazer::profile_overlay`) against lazer's own `UserProfileOverlay`: the golden
//! `reference/golden/profile/overlay.json`, made by the oracle target `profile` (`tools/lazer-oracle/ProfileTarget.cs`:
//! `ShowUser` at t=0 for the fixed fake user 424242 "Test Player", `ProfileOrder = ["top_ranks", "historical"]`, API
//! answered from fixed data; snapshots at 300 and 6000 ms). Capture commands are in `tools/lazer-oracle/README.md`
//! beside the other targets.
//!
//! Compared, each as its own subtree through `ui_compare.py tree` at the sibling tolerances (geometry 0.5 px at
//! 1200 px wide, colour and alpha 1/255, text and paint order exact): the whole profile header (`ProfileHeader`,
//! unmasked - its rank badges, join date and rank-graph path are compared like everything else), the section tab
//! control, the Best Performance subsection (its rows and show-more button) and the Play history chart. Quads are
//! translated so each subtree's root sits at the origin on both sides: placement within the page legitimately
//! differs where the port omits online-only subsections, and what is compared is each subtree's own layout.
//!
//! Cuts (dropped from both sides, paths re-indexed mm_subset-style; every cut is a thing the port leaves out on
//! purpose - see the module docs of `profile_overlay.rs`):
//! - everything outside the four subtrees: the card shells (their heights differ where omitted subsections take
//!   space) and the loading layer;
//! - the Pinned and Firsts subsections and, inside Historical, most-played beatmaps, the recent-plays subsection
//!   and the replays-watched chart (online-only or no local data; `ProfileOrder` still loads them in lazer);
//! - the port's extra "Recent" tab and recent-plays section (osu-rs only), and the score rows' source label
//!   (osu-rs only);
//! - the rank pill: lazer wraps `DrawableRank` in `UpdateableRank` (with its delayed-load wrapper), the port
//!   draws `DrawableRank` directly in a 50x20 slot; an emptied slot container is collapsed with it;
//! - each row's `DrawableDate`: its text humanises against the wall clock in lazer (`DateTimeOffset.Now`, not
//!   the stepped clock), so it is not stable between captures on different days; the port pins its clock to the
//!   capture day (2026-12-14, "11 months ago") so the parents' widths still compare, and only the node is cut;
//! - the history graph's `SmoothPath` node: lazer's node is the whole graph rectangle, ours sits at the vertex
//!   bounds (osu-ui's slider-mesh path route, `Graph::layout`); the vertices themselves are covered by the unit
//!   tests of `line_graph_vertices` (`shortcut:` in `profile_overlay.rs`, proposal: osu-ui `Path` dump rect);
//! - not compared on purpose: the Recent section (ours only, no lazer twin) and its tab.
//!
//! The fake data mirrors the oracle's exactly (see `oracle_data`). The compare logic itself is proven here the way
//! `hold_oracle.rs` proves its planted faults: two identical rigs pass the same pipeline, and a rig with one wrong
//! row title fails it.
//!
//! lazer: osu.Game/Overlays/UserProfileOverlay.cs (ShowUser, userLoadComplete),
//! osu.Game/Overlays/Profile/ProfileHeader.cs and Header/*.cs with Header/Components/* (the header subtree),
//! osu.Game/Overlays/Profile/Sections/PaginatedProfileSubsection.cs, Sections/Ranks/PaginatedScoreContainer.cs,
//! Sections/Historical/PlayHistorySubsection.cs, osu.Game/Graphics/UserInterface/ShowMoreButton.cs.

use crate::common::{golden_json, present_nodes, python, root};
use osu_lazer::main_menu::events::load_fonts;
use osu_lazer::profile_overlay::{ProfileData, ProfileOverlay, ProfileScoreRow};
use osu_lazer::results::data::ScoreRank;
use osu_lazer::results::textures::ResultsTextures;
use osu_lazer::song_select::humanize;
use osu_ui::*;
use serde_json::Value;
use std::collections::HashMap;

const W: f32 = 1200.0;
const H: f32 = 2400.0;
/// `ScalingContainer(Everything)` at 1200x2400: min(1200/1024, 2400/768) = 1.171875.
const SCALE: f32 = 1200.0 / 1024.0;
/// The Best request is answered at exactly 2000 ms of game time (the clock then stands still until the rows exist).
const ROWS_AT_MS: f64 = 2000.0;
/// The user request is answered at 112 ms (measured from the history graph's reveal in the golden).
const USER_AT_MS: f64 = 112.0;
/// The header's data lands at 12 ms (measured from the rank graph's reveal in the golden: its width at
/// 300 ms is the 1500ms OutQuint reveal started 288 ms earlier; the history chart's data lands at 112 ms).
const HEADER_AT_MS: f64 = 12.0;
const STEP_MS: f64 = 4.0;
/// The oracle's first fake best score ended 2026-01-05T12:00Z, each next three days later.
const FIRST_END_MS: i64 = 1_767_614_400_000;
/// The pinned date clock (2026-06-01T12:00Z; the date texts themselves are cut, see the header).
const NOW_MS: i64 = 1_797_249_600_000;

/// The oracle target's fake data (`ProfileTarget.cs`): best list of 60, of which the first five are specified;
/// the rest follow the same formulas and are never drawn in the capture (the container discards the probe item).
fn oracle_data() -> ProfileData {
    let ranks = [ScoreRank::X, ScoreRank::X, ScoreRank::S, ScoreRank::S, ScoreRank::A];
    let mod_sets: [&[&str]; 3] = [&["HD", "DT"], &["HR"], &[]];
    let best: Vec<ProfileScoreRow> = (0..60)
        .map(|i| ProfileScoreRow {
            title: format!("Best Song {i}"),
            artist: "Some Artist".into(),
            difficulty: "Insane".into(),
            date_ms: FIRST_END_MS + i as i64 * 3 * 86_400_000,
            rank: ranks[i % 5],
            mods: mod_sets[i % 3].iter().map(|m| m.to_string()).collect(),
            accuracy: 0.99 - i as f64 * 0.001,
            pp: Some(1000.0 - i as f64 * 10.0),
            weight: None,
            source_label: String::new(),
            passed: true,
        })
        .collect();
    ProfileData {
        name: "Test Player".into(),
        total_pp: 12346.0,
        accuracy: 0.987654,
        play_count: 123_456,
        maps_played: 0,
        best,
        best_total: None,
        recent: Vec::new(),
        pp_over_time: Vec::new(),
        plays_per_month: vec![(2026, 1, 10), (2026, 3, 30), (2026, 4, 5)],
        // the header's fake-user figures (`ProfileTarget.cs` FakeProfileUser): Statistics carries only PP,
        // Accuracy, PlayCount and the 88 rank points, so every other header number is lazers zero default
        ranked_score: 0,
        total_score: 0,
        total_hits: 0,
        max_combo: 0,
        play_time_seconds: 0,
        grade_counts: [0; 5],
        global_rank: None,
        country_rank: None,
        medal_count: 0,
        replays_watched: 0,
        rank_history: (0..88).map(|i| 1000 + i * 7).collect(),
        join_date_ms: Some(1_577_836_800_000),
        follower_count: 0,
        mapping_follower_count: 0,
        level: 0,
        level_progress: 0,
        is_other_user: true,
    }
}

struct Rig {
    tree: Tree,
    input: InputManager,
    overlay: ProfileOverlay,
    t: f64,
    /// Data given to the overlay when the clock reaches its time: the user at `USER_AT_MS`, the Best rows at `ROWS_AT_MS`.
    pending: Vec<(f64, ProfileData)>,
}

impl Rig {
    fn new() -> Rig {
        let assets = root().join(".assets/lazer");
        if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
            skipped!(".assets/lazer has no fonts");
        }
        humanize::set_now_override(Some(NOW_MS));
        let mut tree = Tree::new();
        tree.set_fonts(load_fonts(&assets));
        let root_id = tree.root();
        tree.set_size(root_id, v2(W, H));
        let content = tree.add(root_id, Kind::Container);
        tree.set_size(content, v2(W / SCALE, H / SCALE));
        tree.set_scale(content, v2(SCALE, SCALE));
        let mut input = InputManager::new();
        let overlay = ProfileOverlay::new(&mut tree, &mut input, content, ResultsTextures::load(&assets));
        Rig { tree, input, overlay, t: 0.0, pending: Vec::new() }
    }

    /// `ShowUser` at t=0 shows the loading overlay; the header's user lands at 12 ms (`HEADER_AT_MS`), the history
    /// and the Best count at 112 ms (PROVEN: the history graph's reveal is 188 ms into its OutQuint at the 300 ms
    /// snapshot) and the Best rows at 2000 ms.
    fn start(&mut self, data: ProfileData) {
        self.overlay.set_data(&mut self.tree, &mut self.input, None);
        self.overlay.show(&mut self.tree);
        let mut header_first = data.clone();
        header_first.best = Vec::new();
        header_first.best_total = Some(data.best.len());
        header_first.plays_per_month = Vec::new();
        let mut first = data.clone();
        first.best = Vec::new();
        first.best_total = Some(data.best.len());
        self.pending = vec![(HEADER_AT_MS, header_first), (USER_AT_MS, first), (ROWS_AT_MS, data)];
    }

    fn step(&mut self) {
        self.t += STEP_MS;
        self.tree.set_clock_time(ClockId(0), self.t);
        while self.pending.first().is_some_and(|(at, _)| self.t >= *at) {
            let (_, d) = self.pending.remove(0);
            self.overlay.set_data(&mut self.tree, &mut self.input, Some(d));
        }
        self.input.update(&mut self.tree, self.t, &[]);
        self.overlay.update(&mut self.tree, &mut self.input, self.t);
        self.tree.update();
        self.overlay.update_after_children(&mut self.tree, STEP_MS);
        self.tree.update();
    }

    fn advance_to(&mut self, target: f64) {
        while self.t + STEP_MS <= target + 1e-9 {
            self.step();
        }
    }
}

/// The nodes of the subtree whose root satisfies `is_root`, in dump order, paths re-rooted at `0`.
fn subtree(nodes: &[Value], is_root: impl Fn(&Value) -> bool) -> Vec<Value> {
    let Some(start) = nodes.iter().position(is_root) else { return Vec::new() };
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

fn subtree_has_text(nodes: &[Value], root_path: &str, text: &str) -> bool {
    nodes.iter().any(|n| {
        let p = n["path"].as_str().expect("path");
        (p == root_path || p.starts_with(&format!("{root_path}."))) && n["text"].as_str() == Some(text)
    })
}

/// Applies the cuts to one extracted subtree: drops the cut subtrees, collapses containers emptied by
/// them, re-indexes paths contiguously (mm_subset-style) and translates quads so the subtree root's top-left
/// is the origin. Both sides go through the same function. The header subtree (`header`) keeps its rank
/// badges, its join date and its graph path: the port draws those exactly as lazer does there.
fn prune(nodes: Vec<Value>) -> Vec<Value> {
    prune_mode(nodes, false)
}

fn prune_mode(nodes: Vec<Value>, header: bool) -> Vec<Value> {
    if nodes.is_empty() {
        return nodes;
    }
    let root_quad = nodes[0]["quad"].as_array().expect("quad").clone();
    let (ox, oy) = (root_quad[0].as_f64().expect("quad"), root_quad[1].as_f64().expect("quad"));
    let paths: Vec<String> = nodes.iter().map(|n| n["path"].as_str().expect("path").to_string()).collect();
    let under = |p: &str, root: &str| p == root || p.starts_with(&format!("{root}."));

    let mut cuts: Vec<String> = Vec::new();
    for (i, n) in nodes.iter().enumerate() {
        let ty = n["type"].as_str().expect("type");
        let text = n["text"].as_str();
        let cut = (ty == "DrawableDate" && !header)
            || ty == "UpdateableRank"
            || (ty == "DrawableRank" && !header)
            || (ty == "SmoothPath" && !header)
            || matches!(text, Some("osu-rs" | "lazer" | "stable"))
            || (ty == "ProfileSectionTabItem" && subtree_has_text(&nodes, &paths[i], "Recent"));
        if cut {
            cuts.push(paths[i].clone());
        }
    }
    let mut kept: Vec<usize> = (0..nodes.len()).filter(|&i| !cuts.iter().any(|c| under(&paths[i], c))).collect();
    // collapse containers emptied by a cut (the port's 50x20 rank slot), to a fixpoint
    loop {
        let kept_paths: Vec<&str> = kept.iter().map(|&i| paths[i].as_str()).collect();
        let empty: Vec<usize> = kept
            .iter()
            .copied()
            .filter(|&i| {
                nodes[i]["type"].as_str() == Some("Container")
                    && kept_paths.iter().all(|&p| p == paths[i] || !under(p, &paths[i]))
            })
            .collect();
        if empty.is_empty() {
            break;
        }
        kept.retain(|i| !empty.contains(i));
    }

    let mut counters: HashMap<String, usize> = HashMap::new();
    let mut new_of: HashMap<String, String> = HashMap::new();
    let mut out = Vec::with_capacity(kept.len());
    for &i in &kept {
        let old = &paths[i];
        let new_path = match old.rfind('.') {
            None => "0".to_string(),
            Some(dot) => {
                let parent_old = &old[..dot];
                let parent_new = new_of.get(parent_old).expect("parent kept before child (dump order)");
                let next = counters.entry(parent_new.clone()).or_insert(0);
                let p = format!("{parent_new}.{next}");
                *next += 1;
                p
            }
        };
        new_of.insert(old.clone(), new_path.clone());
        let mut n = nodes[i].clone();
        n["path"] = Value::String(new_path.clone());
        n["depth"] = Value::from(new_path.matches('.').count());
        if let Some(q) = n["quad"].as_array_mut() {
            for k in (0..q.len()).step_by(2) {
                q[k] = Value::from(q[k].as_f64().expect("quad") - ox);
                q[k + 1] = Value::from(q[k + 1].as_f64().expect("quad") - oy);
            }
        }
        out.push(n);
    }
    out
}

/// The three compared subtrees of one node's list, pruned.
fn subtrees(nodes: &[Value]) -> HashMap<&'static str, Vec<Value>> {
    let best_root = |ns: &[Value]| {
        ns.iter()
            .find(|n| n["type"].as_str() == Some("PaginatedScoreContainer") && subtree_has_text(ns, n["path"].as_str().expect("path"), "Best Performance"))
            .map(|n| n["path"].as_str().expect("path").to_string())
    };
    let get = |ns: &[Value], ty: &str| subtree(ns, |n| n["type"].as_str() == Some(ty));
    let mut out: HashMap<&'static str, Vec<Value>> = HashMap::new();
    out.insert("header", prune_mode(get(nodes, "ProfileHeader"), true));
    out.insert("tabs", prune(get(nodes, "ProfileSectionTabControl")));
    let best = match best_root(nodes) {
        Some(head) => subtree(nodes, |n| n["path"].as_str() == Some(&head)),
        None => Vec::new(),
    };
    out.insert("best", prune(best));
    out.insert("history", prune(get(nodes, "PlayHistorySubsection")));
    out
}

fn snapshot_doc(time: f64, nodes: Vec<Value>) -> Value {
    serde_json::json!({ "time": time, "gameplay_time": null, "node_count": nodes.len(), "nodes": nodes })
}

/// One rig run: the pruned subtrees at each of `times`.
fn collect(data: ProfileData, times: &[f64]) -> HashMap<&'static str, Vec<Value>> {
    let mut rig = Rig::new();
    rig.start(data);
    let mut out: HashMap<&'static str, Vec<Value>> = HashMap::new();
    for &time in times {
        rig.advance_to(time);
        let nodes = present_nodes(&rig.tree, rig.overlay.root);
        for (name, sub) in subtrees(&nodes) {
            out.entry(name).or_default().push(snapshot_doc(time, sub));
        }
    }
    out
}

/// The golden's pruned subtrees at its snapshot times.
fn collect_golden(g: &Value) -> (Vec<f64>, HashMap<&'static str, Vec<Value>>) {
    let mut times = Vec::new();
    let mut out: HashMap<&'static str, Vec<Value>> = HashMap::new();
    for snap in g["snapshots"].as_array().expect("snapshots") {
        let time = snap["time"].as_f64().expect("time");
        times.push(time);
        for (name, sub) in subtrees(snap["nodes"].as_array().expect("nodes")) {
            out.entry(name).or_default().push(snapshot_doc(time, sub));
        }
    }
    (times, out)
}

/// Runs every subtree compare; `(passed, report)`.
fn run_compare(py: crate::common::Py, theirs: &HashMap<&'static str, Vec<Value>>, ours: &HashMap<&'static str, Vec<Value>>) -> (bool, String) {
    let mut ok = true;
    let mut report = String::new();
    for name in ["header", "tabs", "best", "history"] {
        let (t, o) = (theirs.get(name).expect("golden subtree"), ours.get(name).expect("our subtree"));
        assert!(!t.is_empty() && !o.is_empty(), "subtree {name} missing on one side");
        if let Ok(dir) = std::env::var("PROFILE_ORACLE_DUMP") {
            let wrap = |snaps: &Vec<Value>| serde_json::json!({ "schema": 1, "target": "player", "size": [W as u32, H as u32], "root": "x", "snapshots": snaps });
            std::fs::write(format!("{dir}/{name}-golden.json"), wrap(t).to_string()).expect("dump");
            std::fs::write(format!("{dir}/{name}-ours.json"), wrap(o).to_string()).expect("dump");
        }
        let (good, text) = crate::common::compare_trees(py, t.clone(), o.clone(), [W as u32, H as u32], &format!("profile-{name}"));
        ok &= good;
        report.push_str(&format!("== {name} ==\n{text}\n"));
    }
    (ok, report)
}

/// PROVEN against the oracle once the golden exists: the tab control, the Best performance subsection and the
/// Play history chart match lazer's tree at 300 and 6000 ms (cuts in the file header). Until the oracle has
/// been run on Windows this fails with "golden missing" (`reference/golden/profile/overlay.json`).
#[test]
fn profile_overlay_matches_the_oracle() {
    let path = root().join("reference/golden/profile/overlay.json");
    let Some(g) = golden_json(&path) else { return };
    let Some(py) = python() else { panic!("no python (tried python3, python, py -3)") };
    let (times, theirs) = collect_golden(&g);
    assert_eq!(times, [300.0, 6000.0], "the golden's snapshot times");
    let ours = collect(oracle_data(), &times);
    let (ok, text) = run_compare(py, &theirs, &ours);
    assert!(ok, "the profile overlay's subtrees differ from lazer's:\n{text}");
}

/// The compare logic itself: two identical rigs pass the whole pipeline.
#[test]
fn identical_rigs_pass_the_compare_pipeline() {
    let Some(py) = python() else { panic!("no python (tried python3, python, py -3)") };
    let times = [300.0, 6000.0];
    let theirs = collect(oracle_data(), &times);
    let ours = collect(oracle_data(), &times);
    let (ok, text) = run_compare(py, &theirs, &ours);
    assert!(ok, "identical rigs must pass:\n{text}");
}

/// Planted fault, kept as a test: one wrong best-row title fails the Best subsection compare.
#[test]
fn a_wrong_row_title_fails_the_compare_pipeline() {
    let Some(py) = python() else { panic!("no python (tried python3, python, py -3)") };
    let times = [300.0, 6000.0];
    let theirs = collect(oracle_data(), &times);
    let mut wrong = oracle_data();
    wrong.best[0].title = "Wrong Song 0".into();
    let ours = collect(wrong, &times);
    let (ok, text) = run_compare(py, &theirs, &ours);
    assert!(!ok, "a wrong row title must fail the compare:\n{text}");
    assert!(text.contains("Wrong Song 0") || text.contains("Best Song 0"), "the failure names the row:\n{text}");
    // only the Best subsection may fail: tabs and history are untouched by the fault
    let segment = |name: &str| {
        text.split(&format!("== {name} ==\n"))
            .nth(1)
            .expect("segment")
            .split("\n== ")
            .next()
            .expect("segment end")
            .to_string()
    };
    assert!(!segment("tabs").contains("FAIL"), "tabs still pass:\n{text}");
    assert!(segment("best").contains("FAIL"), "best fails:\n{text}");
    assert!(!segment("history").contains("FAIL"), "history still passes:\n{text}");
}
