//! The results statistics panel (breakdown chart, hit error distribution graph, accuracy heatmap, average hit error, unstable rate)
//! against lazer's own `StatisticsPanel` over the oracle's made-up score: the synthetic hit events of `ui-tree results --hit-events` on
//! `catmull.osu`, panel opened by Enter at 1500 ms.
//!
//! Golden `reference/golden/results-stats/catmull.json` (`check/capture_results_stats.sh`; the whole file differs between two oracle runs
//! in the avatar's alpha and the spinner's trace times, the `StatisticsPanel` subtree of its four snapshots does not: `check/type_subset.py`
//! makes the same bytes twice). The compare is `ui_compare.py tree`: every node's geometry, alpha, colour, text and paint order, at 1900,
//! 2000, 2400 and 5000 ms (the panel's own fade-in before 1900 ms follows wall time in the oracle, so it is not captured).

use osu_lazer::results::screen::ScreenConfig;
use osu_lazer::results::slice::{oracle_score, synthetic_hit_events, ResultsSlice, SliceConfig};
use osu_lazer::results::Config;
use crate::common::{python, root};

const TIMES: [f64; 4] = [1900.0, 2000.0, 2400.0, 5000.0];

/// The compare's report (empty when every node of the subtree agrees) of our `StatisticsPanel` against the oracle's. `None` when a
/// piece is missing (said with `skipped!`).
fn compare(ours_hook: impl FnOnce(&mut ResultsSlice)) -> Option<String> {
    let golden = root().join("reference/golden/results-stats/catmull.json");
    let assets = root().join(".assets/lazer");
    let py = python().or_else(|| {
        skipped!("no python (tried python3, python, py -3)");
        None
    })?;
    if !golden.exists() || !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!("no golden {} or no .assets/lazer fonts", golden.display());
        return None;
    }
    let osu = std::fs::read(root().join("reference/maps/catmull.osu")).expect("reference map");
    let mut score = oracle_score();
    score.hit_events = synthetic_hit_events(&osu);
    score.circle_size = osu_core::load_playable(&osu, &osu_core::Mods::none()).expect("map").difficulty.cs;
    let mut s = ResultsSlice::new(SliceConfig {
        width: 1920,
        height: 1080,
        snapshot_times: TIMES.to_vec(),
        assets,
        script: serde_json::json!({ "events": [{ "t": 1500, "type": "key", "key": "Enter" }] }),
        score,
        screen: ScreenConfig::default(),
        config: Config { prefer_unicode: false, prefer_24_hour: true },
    });
    ours_hook(&mut s);
    s.run(5000.0);
    let tmp = std::env::temp_dir().join(format!("osu-rs-results-stats-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("temp dir");
    let run = |args: &[&str]| {
        let o = py.command().arg("-I").args(args).current_dir(root()).output().expect("python runs");
        (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
    };
    let (want, got, whole) = (tmp.join("oracle.json"), tmp.join("ours.json"), tmp.join("ours-whole.json"));
    s.write_document(&whole).expect("write the dump");
    for (from, to) in [(golden.as_path(), &want), (whole.as_path(), &got)] {
        let (ok, text) = run(&["crates/osu-lazer/check/type_subset.py", from.to_str().expect("path"), to.to_str().expect("path"), "StatisticsPanel"]);
        assert!(ok, "type_subset.py:\n{text}");
        assert!(text.matches("nodes").count() == TIMES.len(), "the panel is in every snapshot of {}: {text}", from.display());
    }
    let (_, text) = run(&["tools/ui-compare/ui_compare.py", "tree", want.to_str().expect("path"), got.to_str().expect("path"), "--show", "100000"]);
    let _ = std::fs::remove_dir_all(&tmp);
    assert!(!text.contains("Traceback"), "ui_compare.py crashed:\n{text}");
    assert_eq!(text.matches("\ntree t=").count() + usize::from(text.starts_with("tree t=")), TIMES.len(), "snapshots compared:\n{text}");
    Some(text)
}

/// Rows "Results: statistics panel" and "hit error distribution graph": every node of the panel (items, headers, the distribution
/// graph's 101 bars and their heights, the average hit error, the table, the heatmap, the chart) at four times.
#[test]
fn the_statistics_panel_and_the_timing_graph_match_the_oracle() {
    let Some(text) = compare(|_| {}) else { return };
    let diffs: Vec<&str> = text.lines().filter(|l| l.trim_start().starts_with('[')).collect();
    assert!(diffs.is_empty(), "{} differences (first 400):\n{}\n{}", diffs.len(), diffs.iter().take(400).copied().collect::<Vec<_>>().join("\n"), text.lines().next().unwrap_or(""));
    assert!(text.contains("PASS"), "{text}");
}
