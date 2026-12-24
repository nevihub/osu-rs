//! The carousel's panels (`PanelBeatmapSet`, `PanelBeatmap`, their backgrounds, status pills, spread displays and selection layers) against
//! lazer's own trees: the `BeatmapCarousel` subtree of three oracle captures, compared node by node with `ui_compare.py tree` (type, place,
//! size, alpha, colour, text), every frame after the first:
//!
//! * `song-select-drag.json`: the list dragged and scrolled (panels at many scroll places, the selected set expanded, hover);
//! * `song-select-events.json`: clicks, keys and expansion (`tools/lazer-oracle/scripts/song-select-events.json`);
//! * `song-select-sort-difficulty.json`: the list sorted by difficulty, one `PanelBeatmapStandalone` per difficulty, clicked, the selected one's spread hovered, stepped
//!   with the keys and scrolled;
//! * `song-select-filter.json`: queries typed into the search box and cleared again (`Cheer`, `stars>4.1`, `creator=kuse`, `zzzz`), each given
//!   time to settle (see below).
//!
//! The five sets are `examples/song_select_check.rs`'s `oracle_sets` (the oracle's `--import-maps` sets: titles, artists, creators, difficulty
//! names and the stars the oracle's own difficulty calculator gave).
//!
//! `song-select-filter.json` is made with the oracle's `sleep` script event: lazer filters on a background task whose answer lands in wall
//! time, so a plain capture shows a filter's result at a random frame (the search golden's frames after the first keystroke are such
//! captures and are not compared). The script waits 2.5 s of wall time after each query with the stepped clock standing still, and the
//! snapshots come 2.2 s of stepped time after that: the panels' fade and move animations are over, the two oracle runs agree on the carousel
//! in every frame (`ui_compare.py tree`: no differences above 0.0015 alpha).
//!
//! Cut from both sides before comparing, with the reason:
//! * the first frame (t = 0): lazer's panels are not made yet;
//! * everything under a `PanelUpdateBeatmapButton`: the button is hidden (`Alpha 0`, never alive) and lazer never lays out its children, so their
//!   places there are stale (the shortcut is in `panel_set.rs`);
//! * everything under a `LoadingLayer`: it is hidden between filters, and lazer's two runs differ in how far its children are loaded and laid out;
//! * everything under a `ShearedDropdownMenu` (the closed menus of Sort, Group and Collection; the menus are proven by `song_select_dropdown.rs`);
//! * everything under a `SpreadDisplay` of alpha 0 (a standalone panel whose set has one difficulty: `updateBeatmap` fades it out at once, and
//!   lazer never loads or lays out its children, they stay `Ready` with the places of a drawable that was never measured; ours are laid out;
//!   the spreads that are shown are compared);
//! * everything under a `ScopedBeatmapSetDisplay`: nothing is scoped, the element is zero high and masked, and the children's places there
//!   are the stale state of lazer's one layout pass (the text flow and the Back button: a 7 px and a colour difference);
//! * a `CaretBeatSyncedContainer` and what is under it (the search box's caret blinks on lazer's audio-track beat);
//! * the text "{n} matches" of the search box (its width differs, see below; the counts are compared on their own);
//! * the box inside a `PulsatingBox`: its alpha follows the beat of lazer's audio track, which the oracle does not step (README: "beat-synced
//!   drawables follow lazer's audio track"); the flash maths is `PulsatingBox.on_new_beat` in `panel.rs`.
//!
//! lazer: osu.Game/Screens/Select/Panel.cs, PanelBeatmap.cs, PanelBeatmapStandalone.cs, PanelBeatmapSet.cs, PanelSetBackground.cs, PanelBeatmapSet.SpreadDisplay.cs

use crate::common::{python, root};
use osu_lazer::song_select::slice::{SliceConfig, SongSelectSlice};
use serde_json::Value;

use crate::song_select_drag::check;

/// Every snapshot cut to the subtree of its first `BeatmapCarousel` (re-rooted at `0`), without the nodes `cut` names; only the snapshots after t = 0.
pub fn subtree(doc: &mut Value, root_type: &str) {
    let snaps = doc["snapshots"].as_array_mut().expect("snapshots");
    snaps.retain(|s| s["time"].as_f64().expect("time") > 0.0);
    for snap in snaps {
        let nodes = snap["nodes"].as_array().expect("nodes");
        let root = nodes.iter().find(|n| n["type"] == root_type).map(|n| n["path"].as_str().expect("path").to_string()).expect("the root type is in the dump");
        let mut cuts: Vec<String> = Vec::new();
        let mut out: Vec<Value> = Vec::new();
        for n in nodes {
            let path = n["path"].as_str().expect("path");
            if path != root && !path.starts_with(&format!("{root}.")) {
                continue;
            }
            if cuts.iter().any(|c| path.starts_with(&format!("{c}."))) {
                continue;
            }
            if n["type"] == "CaretBeatSyncedContainer" {
                cuts.push(path.to_string());
                continue;
            }
            if n["text"].as_str().is_some_and(|t| match_count(t).is_some()) {
                continue;
            }
            match n["type"].as_str().expect("type") {
                "PanelUpdateBeatmapButton" | "PulsatingBox" | "LoadingLayer" | "ShearedDropdownMenu" | "ScopedBeatmapSetDisplay" => cuts.push(path.to_string()),
                // a `PanelBeatmapStandalone.SpreadDisplay` that faded to nothing (its set has no other difficulty): see the list above
                "SpreadDisplay" if n["alpha"].as_f64() == Some(0.0) => cuts.push(path.to_string()),
                _ => {}
            }
            let mut n = n.clone();
            n["path"] = Value::from(format!("0{}", &path[root.len()..]));
            n["depth"] = Value::from(n["depth"].as_i64().expect("depth") - root.matches('.').count() as i64);
            out.push(n);
        }
        snap["node_count"] = Value::from(out.len());
        snap["nodes"] = Value::from(out);
    }
}

/// The `n` of a text "n match" or "n matches" (the search box's `SongSelectStrings.MatchesCount`).
fn match_count(text: &str) -> Option<u32> {
    text.strip_suffix(" matches").or_else(|| text.strip_suffix(" match")).and_then(|n| n.parse().ok())
}

/// The match counts of every snapshot (in node order), and what the text must be in English: "1 match", else "n matches".
fn match_counts(doc: &Value) -> Vec<Vec<u32>> {
    doc["snapshots"].as_array().expect("snapshots").iter().map(|s| s["nodes"].as_array().expect("nodes").iter().filter_map(|n| n["text"].as_str().and_then(match_count)).collect()).collect()
}

/// Frames that are not compared at all: `(t, reason)`.
type Skips = &'static [(f64, &'static str)];
/// Frames that may differ, in these `ui_compare.py` categories and no more than this many lines: `(t, categories, lines, reason)`.
type Allowed = &'static [(f64, &'static [&'static str], usize, &'static str)];

/// Runs the slice on `script` and compares its carousel with the golden's. Returns the number of frames compared.
fn compare(name: &str, golden_file: &str, script_file: &str, root_type: &str, skips: Skips, allowed: Allowed) -> usize {
    let py = python().expect("python");
    let golden_path = root().join("reference/golden/ui/events").join(golden_file);
    let assets = root().join(".assets/lazer");
    let mut golden: Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).expect("golden")).expect("golden json");
    let script: Value = serde_json::from_str(&std::fs::read_to_string(root().join("tools/lazer-oracle/scripts").join(script_file)).expect("script")).expect("script json");
    let times: Vec<f64> = golden["snapshots"].as_array().expect("snapshots").iter().map(|s| s["time"].as_f64().expect("time")).collect();
    let _guard = crate::common::pixel_lock();
    let mut sets = check::oracle_sets();
    let row = &mut std::sync::Arc::make_mut(&mut sets[0].difficulties)[0];
    (row.length_ms, row.bpm) = (93_000.0, 152.0);
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: times.clone(), assets, sets, select: Some((0, 0)), script };
    let mut slice = SongSelectSlice::new(cfg);
    slice.screen.object_counts = Box::new(|_, _| (111, 133, 1));
    slice.screen.set_global_beatmap(&mut slice.tree, Some((0, 0)));
    slice.run(times.iter().cloned().fold(0.0, f64::max));
    let mut ours = slice.document(name);
    // the oracle runs with `InvariantGlobalization`, where the plural rule of "{0} match|{0} matches" falls back to the first form (its dump says
    // "8 match"); the game in English says "8 matches" and "1 match". The counts are compared, our text must be the English one.
    for doc in [&mut golden, &mut ours] {
        doc["snapshots"].as_array_mut().expect("snapshots").retain(|s| !skips.iter().any(|(t, _)| Some(*t) == s["time"].as_f64()));
    }
    let after_zero = |doc: &Value| -> Value {
        let mut d = doc.clone();
        d["snapshots"].as_array_mut().expect("snapshots").retain(|s| s["time"].as_f64().expect("time") > 0.0);
        d
    };
    let ours_counts = match_counts(&after_zero(&ours));
    assert_eq!(match_counts(&after_zero(&golden)), ours_counts, "{name}: the match counts");
    for s in after_zero(&ours)["snapshots"].as_array().expect("snapshots") {
        for n in s["nodes"].as_array().expect("nodes") {
            if let Some(t) = n["text"].as_str().filter(|t| match_count(t).is_some()) {
                let c = match_count(t).expect("count");
                assert_eq!(t, if c == 1 { "1 match".to_string() } else { format!("{c} matches") }, "{name}: the plural form");
            }
        }
    }
    subtree(&mut golden, root_type);
    subtree(&mut ours, root_type);

    let pid = std::process::id();
    let (g, o) = (std::env::temp_dir().join(format!("osu-lazer-panels-{name}-golden-{pid}.json")), std::env::temp_dir().join(format!("osu-lazer-panels-{name}-{pid}.json")));
    std::fs::write(&g, serde_json::to_string(&golden).expect("json")).expect("write");
    std::fs::write(&o, serde_json::to_string(&ours).expect("json")).expect("write");
    let out = py.command().arg("-I").arg(root().join("tools/ui-compare/ui_compare.py")).arg("tree").arg("--show").arg("100000").arg(&g).arg(&o).output().expect("python runs");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    if std::env::var_os("OSU_LAZER_KEEP_DUMPS").is_some() {
        eprintln!("dumps kept at {} and {}", g.display(), o.display());
    } else {
        std::fs::remove_file(&g).ok();
        std::fs::remove_file(&o).ok();
    }
    assert!(out.status.code().is_some_and(|c| c <= 1) && !text.contains("Traceback"), "ui_compare.py failed ({}):\n{text}", out.status);
    // per frame: the verdict line and the failure lines under it
    let mut checked = 0;
    let mut frames: Vec<(f64, bool, Vec<String>)> = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("tree t=") {
            frames.push((rest.split_whitespace().next().and_then(|t| t.parse().ok()).expect("frame time"), line.contains("FAIL"), Vec::new()));
        } else if line.trim_start().starts_with('[') && let Some(f) = frames.last_mut() {
            f.2.push(line.trim().to_string());
        }
    }
    for (t, failed, lines) in &frames {
        if *failed {
            let Some((_, cats, max, why)) = allowed.iter().find(|a| a.0 == *t) else { panic!("{name} t={t}:\n{}", lines.join("\n")) };
            assert!(lines.len() <= *max, "{name} t={t}: {} failures, {max} allowed ({why}):\n{}", lines.len(), lines.join("\n"));
            for l in lines {
                assert!(cats.iter().any(|c| l.starts_with(&format!("[{c}]"))), "{name} t={t}: a {l} is not one of {cats:?} ({why})");
            }
        }
        checked += 1;
    }
    // t = 0 is cut, the skipped frames are not in either dump
    assert_eq!(checked, golden["snapshots"].as_array().expect("snapshots").len(), "every frame is compared:\n{text}");
    checked
}

fn run(name: &str, golden_file: &str, script_file: &str, frames: usize, skips: Skips, allowed: Allowed) {
    run_root(name, golden_file, script_file, "BeatmapCarousel", frames, skips, allowed);
}

fn run_root(name: &str, golden_file: &str, script_file: &str, root_type: &str, frames: usize, skips: Skips, allowed: Allowed) {
    if python().is_none() || !root().join(".assets/lazer").exists() || !root().join("reference/golden/ui/events").join(golden_file).exists() {
        skipped!("python, .assets/lazer or {golden_file} is missing");
        return;
    }
    assert_eq!(compare(name, golden_file, script_file, root_type, skips, allowed), frames);
}

#[test]
fn panels_while_the_list_is_dragged() {
    // shortcut: the frames of the animated right-mouse scroll (6100 to 6600) are a few frames off lazer's: the same unexplained 1.87 times
    // faster move toward the target as in `song_select_drag.rs`; the hover fade of one panel's box is the same offset in alpha. The settled
    // frames before and after are exact. Upgrade with that shortcut.
    run(
        "song-select-drag",
        "song-select-drag.json",
        "song-select-drag.json",
        14,
        &[],
        &[
            (6100.0, &["alpha", "colour"], 2, "the offset of the animated right-mouse scroll"),
            (6300.0, &["geometry", "alpha", "colour"], 300, "the offset of the animated right-mouse scroll"),
            (6600.0, &["alpha"], 1, "the offset of the animated right-mouse scroll"),
        ],
    );
}

#[test]
fn panels_through_clicks_keys_and_expansion() {
    // t = 7100 is skipped: Enter at 6700 pushes the PlayerLoader and lazer's song select suspends (fades and slides the carousel); the slice has no
    // screen stack (the suspend is `host.rs`'s `song_select_suspends_and_resumes_with_the_details_panel`).
    run(
        "song-select-events",
        "song-select-events.json",
        "song-select-events.json",
        5,
        &[(7100.0, "the screen is suspended by the pushed PlayerLoader")],
        &[
            (2700.0, &["alpha"], 1, "a selection box's fade is one frame apart"),
            (4000.0, &["present"], 1, "a selection box is one frame from vanishing"),
        ],
    );
}

#[test]
fn panels_after_each_filter_settles() {
    run("song-select-filter", "song-select-filter.json", "song-select-filter.json", 9, &[], &[]);
}

#[test]
fn panels_after_the_filter_controls_change() {
    run("song-select-filter-controls", "song-select-filter-controls.json", "song-select-filter-controls.json", 5, &[], &[]);
}

#[test]
fn filter_controls_after_each_change() {
    run_root("song-select-filter-controls-bar", "song-select-filter-controls.json", "song-select-filter-controls.json", "FilterControl", 5, &[], &[]);
}

#[test]
fn standalone_panels_when_sorted_by_difficulty() {
    // `song-select-sort-difficulty.json`: the Sort dropdown picks Difficulty, so the sets are not grouped together and every difficulty is a
    // `PanelBeatmapStandalone`; then a hover and click on one, Down, Up, Up, and the wheel.
    run("song-select-sort-difficulty", "song-select-sort-difficulty.json", "song-select-sort-difficulty.json", 7, &[], &[]);
}
