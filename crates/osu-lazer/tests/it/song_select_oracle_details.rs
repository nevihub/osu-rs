//! Offline answers of the details area and the no-results placeholder against the oracle's
//! `ui-tree song-select` dumps, extracted the way `song_select_dropdown.rs` extracts its rows:
//!
//! * `reference/golden/song-select-placeholder/placeholder.json` (script
//!   `song-select-placeholder.json`: type a text nothing matches, sleep for the background
//!   filter): the placeholder's words and settled alpha. Two fresh oracle runs agree on the
//!   words and the alpha; they differ in the ghost icon's loop phase and in the overlay-show
//!   trace time (the filter lands in wall time), which are not compared.
//! * `reference/golden/song-select-scope/scope.json` (script `song-select-scope.json`: open the
//!   leaderboard scope dropdown offline; two fresh runs identical apart from `wall_ms` /
//!   `host_time`): the open menu's rows and quad, and the empty leaderboard's placeholder text.
//! * `reference/golden/ui/events/song-select-details.json` (the Details tab): the Genre and
//!   Language contents offline (`-`, no loading spinner showing).
//! * `reference/golden/ui/events/song-select-scores.json` (three local scores): the personal
//!   best bar stays hidden (alpha 0, height 112) and the rows it is absent from are settled.
//! * `reference/golden/ui/score-refresh/scores.json` (the same three scores reloaded): both
//!   the old row exits and the new row entrances, including their stagger and lifetime.
//!
//! The tests skip (and say so) when a golden or `.assets/lazer` is missing.

use crate::common::{library, root, scores};
use osu_lazer::song_select::humanize::set_now_override;
use osu_lazer::song_select::slice::{SliceConfig, SongSelectSlice};
use serde_json::Value;

const NOW: i64 = 1_800_000_000_000;

fn snapshot(doc: &Value, time: f64) -> &Vec<Value> {
    doc["snapshots"].as_array().expect("snapshots").iter().find(|s| (s["time"].as_f64().expect("time") - time).abs() < 4.0).unwrap_or_else(|| panic!("no snapshot at {time}"))["nodes"].as_array().expect("nodes")
}

/// Runs our slice on `script` with `library()` selected; the caller compares the documents.
fn run(golden_rel: &str, script_rel: &str, with_scores: bool) -> Option<(Value, Value)> {
    let golden_path = root().join(golden_rel);
    let assets = root().join(".assets/lazer");
    if !golden_path.exists() || !assets.exists() {
        skipped!("{} or .assets/lazer is missing", golden_path.display());
        return None;
    }
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).expect("golden")).expect("golden json");
    let script: Value = serde_json::from_str(&std::fs::read_to_string(root().join(script_rel)).expect("script")).expect("script json");
    let times: Vec<f64> = golden["snapshots"].as_array().expect("snapshots").iter().map(|s| s["time"].as_f64().expect("time")).collect();
    let _guard = crate::common::pixel_lock();
    if with_scores {
        set_now_override(Some(NOW));
    }
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: times.clone(), assets, sets: library(), select: Some((0, 0)), script };
    let mut slice = SongSelectSlice::new(cfg);
    slice.screen.object_counts = Box::new(|_, _| (111, 133, 1));
    slice.screen.set_global_beatmap(&mut slice.tree, Some((0, 0)));
    if with_scores {
        slice.screen.details.set_scores(&mut slice.tree, &mut slice.input, &scores());
    }
    slice.run(times.iter().cloned().fold(0.0, f64::max));
    let ours = slice.document("song-select-oracle-details");
    set_now_override(None);
    Some((golden, ours))
}

fn under<'a>(nodes: &'a [Value], root_path: &'a str) -> impl Iterator<Item = &'a Value> + 'a {
    nodes.iter().filter(move |n| n["path"].as_str().is_some_and(|p| p.starts_with(&format!("{root_path}."))))
}

/// The placeholder's words (bullet icons removed, fragments joined) and its root alpha/present.
fn placeholder(doc: &Value, time: f64) -> (Vec<String>, f64, bool) {
    let nodes = snapshot(doc, time);
    let root = nodes.iter().find(|n| n["type"] == "NoResultsPlaceholder").expect("placeholder");
    let joined: String = under(nodes, root["path"].as_str().expect("path")).filter_map(|n| n["text"].as_str()).collect();
    let words = joined.replace(['\u{2022}', '\u{f111}'], " ").split_whitespace().map(str::to_string).collect();
    (words, root["alpha"].as_f64().expect("alpha"), root["present"].as_bool().expect("present"))
}

#[test]
fn no_results_placeholder_matches_the_oracle() {
    let Some((golden, ours)) = run("reference/golden/song-select-placeholder/placeholder.json", "tools/lazer-oracle/scripts/song-select-placeholder.json", false) else { return };
    assert_eq!(placeholder(&golden, 0.0).1, 0.0, "oracle: hidden before the filter");
    assert_eq!(placeholder(&ours, 0.0).1, 0.0, "ours: hidden before the filter");
    assert!(!placeholder(&ours, 0.0).2);
    for t in [3000.0, 4500.0] {
        let (gw, ga, gp) = placeholder(&golden, t);
        let (ow, oa, op) = placeholder(&ours, t);
        assert_eq!((ga, gp), (1.0, true), "oracle t={t}: shown");
        assert!((oa - ga).abs() < 0.01 && op == gp, "t={t}: alpha {oa} present {op}");
        assert_eq!(ow, gw, "t={t}: the placeholder's words");
    }
}

/// The open scope menu: its rows in order and its quad.
fn scope_menu(doc: &Value, time: f64) -> (Vec<String>, [f64; 4]) {
    let nodes = snapshot(doc, time);
    for menu in nodes.iter().filter(|n| n["type"] == "ShearedDropdownMenu" && n["present"].as_bool() == Some(true)) {
        let path = menu["path"].as_str().expect("path");
        let rows: Vec<String> = under(nodes, path)
            .filter(|n| n["type"] == "ShearedMenuItem")
            .map(|item| {
                let ip = item["path"].as_str().expect("path");
                under(nodes, ip).find_map(|n| n["text"].as_str()).expect("row text").to_string()
            })
            .collect();
        if rows.iter().any(|r| r == "Team") {
            let q = menu["quad"].as_array().expect("quad");
            return (rows, [q[0].as_f64().unwrap(), q[1].as_f64().unwrap(), q[4].as_f64().unwrap(), q[5].as_f64().unwrap()]);
        }
    }
    panic!("no open scope menu at {time}");
}

#[test]
fn scope_dropdown_offline_matches_the_oracle() {
    let Some((golden, ours)) = run("reference/golden/song-select-scope/scope.json", "tools/lazer-oracle/scripts/song-select-scope.json", false) else { return };
    for t in [2000.0, 3200.0] {
        let (grows, gq) = scope_menu(&golden, t);
        let (orows, oq) = scope_menu(&ours, t);
        assert_eq!(orows, grows, "t={t}: the listed scopes");
        for k in 0..4 {
            assert!((oq[k] - gq[k]).abs() < 2.0, "t={t}: menu edge {k} ours {} oracle {}", oq[k], gq[k]);
        }
    }
    // offline the leaderboard itself is empty: the "No records yet!" placeholder text
    let joined = |doc: &Value, time: f64| -> String {
        let nodes = snapshot(doc, time);
        let wedge = nodes.iter().find(|n| n["type"] == "BeatmapLeaderboardWedge").expect("wedge");
        under(nodes, wedge["path"].as_str().expect("path")).filter_map(|n| n["text"].as_str()).collect()
    };
    for doc in [&golden, &ours] {
        let text = joined(doc, 2000.0);
        assert!(text.contains("No records yet!"), "empty leaderboard text: {text:?}");
    }
}

/// The genre and language contents under the Details tab, and whether any loading spinner shows.
fn genre_language(doc: &Value, time: f64) -> (String, String, Vec<f64>) {
    let nodes = snapshot(doc, time);
    let wedge = nodes.iter().find(|n| n["type"] == "BeatmapMetadataWedge").expect("metadata wedge");
    let path = wedge["path"].as_str().expect("path");
    let texts: Vec<String> = under(nodes, path).filter_map(|n| n["text"].as_str()).map(str::to_string).collect();
    let after = |label: &str| texts.windows(2).find(|w| w[0] == label).map(|w| w[1].clone()).unwrap_or_else(|| panic!("no {label} row in {texts:?}"));
    let spinners: Vec<f64> = under(nodes, path).filter(|n| n["type"] == "LoadingSpinner").map(|n| n["alpha"].as_f64().expect("alpha")).collect();
    (after("Genre"), after("Language"), spinners)
}

#[test]
fn genre_and_language_offline_match_the_oracle() {
    let Some((golden, ours)) = run("reference/golden/ui/events/song-select-details.json", "tools/lazer-oracle/scripts/song-select-details.json", false) else { return };
    for t in [1500.0, 2500.0, 3100.0] {
        let (g_genre, g_lang, g_spin) = genre_language(&golden, t);
        let (o_genre, o_lang, o_spin) = genre_language(&ours, t);
        assert_eq!((o_genre.as_str(), o_lang.as_str()), (g_genre.as_str(), g_lang.as_str()), "t={t}: genre and language contents");
        assert!(!g_spin.is_empty() && g_spin.iter().all(|a| *a == 0.0), "oracle t={t}: no spinner shows");
        assert!(!o_spin.is_empty() && o_spin.iter().all(|a| *a == 0.0), "ours t={t}: no spinner shows");
    }
}

/// The hidden personal-best container: alpha 0 under the leaderboard wedge with a
/// `WedgeBackground` child; returns `(alpha, height)` of the first such container.
fn personal_best(doc: &Value, time: f64) -> (f64, f64) {
    let nodes = snapshot(doc, time);
    let wedge = nodes.iter().find(|n| n["type"] == "BeatmapLeaderboardWedge").expect("wedge");
    let path = wedge["path"].as_str().expect("path");
    for n in under(nodes, path) {
        if n["type"] != "Container" || n["alpha"].as_f64() != Some(0.0) {
            continue;
        }
        let np = n["path"].as_str().expect("path");
        if under(nodes, np).any(|c| c["type"] == "WedgeBackground") {
            return (0.0, n["draw_size"][1].as_f64().expect("height"));
        }
    }
    panic!("no hidden personal-best container at {time}");
}

#[test]
fn personal_best_stays_hidden_offline_like_the_oracle() {
    let Some((golden, ours)) = run("reference/golden/ui/events/song-select-scores.json", "tools/lazer-oracle/scripts/song-select-scores.json", true) else { return };
    for t in [1700.0, 2200.0, 2800.0, 3600.0] {
        let (ga, gh) = personal_best(&golden, t);
        let (oa, oh) = personal_best(&ours, t);
        assert_eq!((oa, ga), (0.0, 0.0), "t={t}: the bar never shows offline");
        assert!((oh - gh).abs() < 1.0, "t={t}: bar height ours {oh} oracle {gh}");
        // the rows the bar is absent from have faded in and settled, as in the oracle
        let alphas = |doc: &Value| snapshot(doc, t).iter().filter(|n| n["type"] == "BeatmapLeaderboardScore").map(|n| n["alpha"].as_f64().expect("alpha")).collect::<Vec<_>>();
        assert_eq!(alphas(&ours), alphas(&golden), "t={t}: row alphas");
        assert!(alphas(&ours).iter().all(|a| *a == 1.0), "t={t}: rows settled");
    }
}

/// Refresh the Local scope exactly as the probe does. The clock is held during
/// the database read, so both batches of rows are present at 1500 ms.
#[test]
fn a_local_refetch_slides_old_scores_out_and_new_scores_in() {
    use osu_lazer::slice_rig::run_steps;
    use osu_ui::ClockId;

    let path = root().join("reference/golden/ui/score-refresh/scores.json");
    let assets = root().join(".assets/lazer");
    if !path.exists() || !assets.exists() {
        skipped!("{} or .assets/lazer missing", path.display());
        return;
    }
    let golden: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let captures = golden["snapshots"].as_array().unwrap();
    let times: Vec<_> = captures.iter().map(|s| s["time"].as_f64().unwrap()).collect();
    let _guard = crate::common::pixel_lock();
    set_now_override(Some(NOW));
    let mut slice = SongSelectSlice::new(SliceConfig {
        width: 1920, height: 1080, snapshot_times: times, assets,
        sets: library(), select: Some((0, 0)), script: serde_json::json!({"events":[]}),
    });
    slice.screen.object_counts = Box::new(|_, _| (111, 133, 1));
    slice.screen.set_global_beatmap(&mut slice.tree, Some((0, 0)));
    let scores = scores();
    run_steps(2100.0, |t| {
        if t == 0.0 || t == 1500.0 {
            slice.tree.set_clock_time(ClockId(0), t);
            slice.screen.details.set_scores(&mut slice.tree, &mut slice.input, &scores);
        }
        slice.step(t);
    });
    let ours = slice.document("score-refresh");
    set_now_override(None);
    let mut fading_in = false;
    let mut fading_out = false;
    assert_eq!(captures.len(), 34);
    for capture in captures {
        let t = capture["time"].as_f64().unwrap();
        let board = &capture["leaderboard"];
        let best = &board["personal_best"];
        assert_eq!(personal_best(&ours, t), (best["alpha"].as_f64().unwrap(), best["height"].as_f64().unwrap()));
        let want = board["rows"].as_array().unwrap();
        let nodes = snapshot(&ours, t);
        let got: Vec<_> = nodes.iter().filter(|n| n["type"] == "BeatmapLeaderboardScore").collect();
        assert_eq!(got.len(), want.len(), "score count at {t} ms");
        for (row, node) in want.iter().zip(got) {
            let rank = row["rank"].as_u64().unwrap() as usize;
            assert_eq!(row["score"], scores[rank - 1].score);
            let path = node["path"].as_str().unwrap();
            assert!(under(nodes, path).any(|n| n["text"] == row["user"]), "wrong user at t={t}, rank {rank}");
            assert!(under(nodes, path).any(|n| n["text"] == format!("#{rank}")), "wrong rank at t={t}, rank {rank}");
            assert_eq!(node["alive"], row["alive"], "rank {rank} at {t} ms");
            assert_eq!(node["present"], row["present"], "rank {rank} at {t} ms");
            for (key, ours) in [("x", &node["position"][0]), ("y", &node["position"][1]), ("alpha", &node["alpha"])] {
                let expected = row[key].as_f64().unwrap();
                assert!((ours.as_f64().unwrap() - expected).abs() < 0.0001, "t={t} rank={rank} {key}: {ours} vs {expected}");
            }
            let alpha = row["alpha"].as_f64().unwrap();
            if alpha > 0.0 && alpha < 1.0 {
                fading_out |= t < 1700.0;
                fading_in |= t > 1700.0;
            }
        }
    }
    assert!(fading_in && fading_out);
}
