//! The results screen's performance breakdown chart with real numbers, against lazer's own answer.
//!
//! Golden `reference/golden/results-pp/results.json`: `ORACLE_RESULTS_IMPORT=1 ui-tree results --map
//! reference/maps/linear.osu --size 1920x1080 --step-ms 4 --hit-events --script <Enter at 1500 ms>
//! --times 1900,2400,5000`. The oracle imports the map into its scratch realm first (as the mod-select target does
//! under `ORACLE_MOD_IMPORT=1`), so `BeatmapDifficultyCache` computes real difficulty attributes for the made-up
//! score and `PerformanceBreakdownChart.computePerformance` lands a real breakdown (Aim 62%, Speed 36%, Accuracy
//! 28%, Reading 73%; Achieved PP 23 of Maximum 49). Two fresh runs: the `pp_chart` probe (the chart's texts and
//! `Bar.Length` values, `ResultsOracle.PpChartExtra`) and the chart subtree are identical.
//!
//! Compared: the whole `PerformanceBreakdownChart` subtree at every snapshot through `ui_compare.py tree`
//! (`type_subset.py` cuts it, spinner children included in the cut). Our breakdown is the oracle's own numbers from
//! the probe (totals as shown, each row's value and perfect scaled so the ratio is the oracle's `Bar.Length`): the
//! pp values themselves are PROVEN by `pp_mods_golden.rs` / the `perf` goldens; this test proves the chart lazer
//! builds from them (rows, bars, texts, spinner-to-content fade) is the tree ours builds.

use osu_lazer::results::data::PerformanceBreakdown;
use osu_lazer::results::screen::ScreenConfig;
use osu_lazer::results::slice::{oracle_score, synthetic_hit_events, ResultsSlice, SliceConfig};
use osu_lazer::results::Config;
use crate::common::{python, root};

const TIMES: [f64; 3] = [1900.0, 2400.0, 5000.0];

#[test]
fn the_pp_chart_with_real_numbers_matches_the_oracle() {
    let golden = root().join("reference/golden/results-pp/results.json");
    let assets = root().join(".assets/lazer");
    let Some(py) = python() else {
        skipped!("no python (tried python3, python, py -3)");
        return;
    };
    if !golden.exists() || !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!("no golden {} or no .assets/lazer fonts", golden.display());
        return;
    }
    let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&golden).expect("golden")).expect("json");
    let probe = &doc["snapshots"][0]["pp_chart"];
    let texts: Vec<&str> = probe["texts"].as_array().expect("pp_chart texts").iter().map(|t| t.as_str().unwrap()).collect();
    let bars: Vec<f64> = probe["bars"].as_array().expect("pp_chart bars").iter().map(|b| b.as_f64().unwrap()).collect();
    assert!(texts.len() >= 4 && texts.len().is_multiple_of(2), "chart texts: {texts:?}");
    let (labels, values) = texts.split_at(texts.len() - 4);
    assert_eq!(labels.len(), bars.len() * 2, "row name/percent pairs against the bars: {texts:?} {bars:?}");
    assert_eq!(&values[..2], ["Achieved PP", texts[texts.len() - 3]], "achieved label: {texts:?}");
    assert_eq!(&values[2..], ["Maximum", texts[texts.len() - 1]], "maximum label: {texts:?}");
    let mut attributes = Vec::new();
    for (i, &bar) in bars.iter().enumerate() {
        let name = labels[2 * i];
        let pct = labels[2 * i + 1];
        assert_eq!(pct, format!("{}%", (bar * 100.0).round()), "{name}: percent text against its bar");
        attributes.push((name.to_string(), bar * 100.0, 100.0));
    }
    let breakdown = PerformanceBreakdown {
        total: texts[texts.len() - 3].parse().expect("achieved pp"),
        perfect_total: texts[texts.len() - 1].parse().expect("maximum pp"),
        attributes,
    };

    let osu = std::fs::read(root().join("reference/maps/linear.osu")).expect("reference map");
    let mut score = oracle_score();
    score.hit_events = synthetic_hit_events(&osu);
    score.circle_size = osu_core::load_playable(&osu, &osu_core::Mods::none()).expect("map").difficulty.cs;
    score.pp_calculated = Some(breakdown.total);
    score.breakdown = Some(breakdown);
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
    s.run(5000.0);

    let tmp = std::env::temp_dir().join(format!("osu-rs-results-pp-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("temp dir");
    let run = |args: &[&str]| {
        let o = py.command().arg("-I").args(args).current_dir(root()).output().expect("python runs");
        (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
    };
    let (want, got, whole) = (tmp.join("oracle.json"), tmp.join("ours.json"), tmp.join("ours-whole.json"));
    s.write_document(&whole).expect("write the dump");
    for (from, to) in [(golden.as_path(), &want), (whole.as_path(), &got)] {
        let (ok, text) = run(&["crates/osu-lazer/check/type_subset.py", from.to_str().expect("path"), to.to_str().expect("path"), "PerformanceBreakdownChart"]);
        assert!(ok, "type_subset.py:\n{text}");
        assert_eq!(text.matches("nodes").count(), TIMES.len(), "the chart is in every snapshot of {}: {text}", from.display());
    }
    let (_, text) = run(&["tools/ui-compare/ui_compare.py", "tree", want.to_str().expect("path"), got.to_str().expect("path"), "--show", "100000"]);
    let _ = std::fs::remove_dir_all(&tmp);
    assert!(!text.contains("Traceback"), "ui_compare.py crashed:\n{text}");
    let diffs: Vec<&str> = text.lines().filter(|l| l.trim_start().starts_with('[')).collect();
    assert!(diffs.is_empty(), "{} differences (first 100):\n{}", diffs.len(), diffs.iter().take(100).copied().collect::<Vec<_>>().join("\n"));
    assert!(text.contains("PASS"), "{text}");
}
