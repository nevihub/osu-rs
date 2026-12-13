//! The results statistics panel (breakdown chart, hit error distribution graph, accuracy heatmap, average hit error, unstable rate)
//! against lazer's own `StatisticsPanel` over the oracle's made-up score: the synthetic hit events of `ui-tree results --hit-events` on
//! `catmull.osu`, panel opened by Enter at 1500 ms.
//!
//! Capture with `tools/lazer-oracle/capture_port.py --only statistics`. The clock is
//! paused for asynchronous work. The first visible panel is dumped before callbacks.
//! All descendants (including both spinners) and all frames are compared.

use crate::common::{python_and_files, root};
use osu_lazer::results::events::ResultsEvent;
use osu_lazer::results::screen::ScreenConfig;
use osu_lazer::results::slice::{oracle_score, synthetic_hit_events, ResultsSlice, SliceConfig};
use osu_lazer::results::Config;
use serde_json::{Value, json};

#[test]
fn the_statistics_panel_and_the_timing_graph_match_the_oracle() {
    let golden = root().join("reference/golden/results-statistics/catmull.json");
    let assets = root().join(".assets/lazer");
    let Some(py) = python_and_files(&[golden.clone(), assets.join("Fonts.Torus.Torus-Regular.bin")]) else { return };
    let mut capture: Value = serde_json::from_slice(&std::fs::read(&golden).unwrap()).unwrap();
    let script = json!({"events": capture["script"].take()});
    let trace = capture["trace"].take();
    let times: Vec<_> = capture["snapshots"].as_array().unwrap().iter().map(|s| s["time"].as_f64().unwrap()).collect();
    assert_eq!(times.len(), 16);
    assert!(times.contains(&1504.0) && times.contains(&1508.0));
    drop(capture);
    let osu = std::fs::read(root().join("reference/maps/catmull.osu")).expect("reference map");
    let map = osu_core::load_playable(&osu, &osu_core::Mods::none()).expect("map");
    let mut score = oracle_score();
    score.hit_events = synthetic_hit_events(&osu);
    score.circle_size = map.difficulty.cs;
    score.beatmap.title = map.metadata.title;
    score.beatmap.title_unicode = map.metadata.title_unicode;
    score.beatmap.artist = map.metadata.artist;
    score.beatmap.artist_unicode = map.metadata.artist_unicode;
    score.beatmap.creator = map.metadata.creator;
    score.beatmap.difficulty_name = map.metadata.version;
    score.beatmap.online_id = map.metadata.beatmap_id;
    score.beatmap.set_online_id = map.metadata.beatmap_set_id;
    let mut s = ResultsSlice::new(SliceConfig {
        width: 1920,
        height: 1080,
        snapshot_times: times,
        assets,
        script,
        score,
        screen: ScreenConfig::default(),
        config: Config { prefer_unicode: false, prefer_24_hour: true },
    });
    s.run(5000.0);

    let events = trace.as_array().expect("trace");
    assert!(events.iter().any(|e| e["t"] == 1500 && e["kind"] == "input" && e["key"] == "Enter"));
    let toggles: Vec<_> = events.iter().filter(|e| e["kind"] == "overlay" && e["drawable"]["type"] == "StatisticsPanel")
        .map(|e| (e["t"].as_f64().unwrap(), e["state"] == "visible")).collect();
    assert_eq!(toggles, [(1500.0, true)]);
    let actual: Vec<_> = s.events.iter().filter_map(|(t, e)| match e {
        ResultsEvent::StatisticsToggled { shown } => Some((*t, *shown)),
        _ => None,
    }).collect();
    assert_eq!(actual, toggles);
    let sounds: Vec<_> = events.iter().filter(|e| e["kind"] == "sample")
        .map(|e| (e["t"].as_f64().unwrap(), e["name"].as_str().unwrap().to_owned())).collect();
    // ResultsScreen.OnEntering precedes the oracle's ready()/beginTrace().
    let (enter, after_enter) = s.samples.split_first().unwrap();
    assert_eq!(enter, &(0.0, "UI/overlay-pop-in".into()));
    assert_eq!(after_enter, sounds);

    let dump = std::env::temp_dir().join(format!("osu-rs-results-stats-{}.json", std::process::id()));
    s.write_document(&dump).expect("write the dump");
    let output = py.command().args(["-I", "tools/ui-compare/ui_compare.py", "tree"])
        .arg(&golden).arg(&dump).current_dir(root()).output().expect("ui_compare.py");
    let _ = std::fs::remove_file(&dump);
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success() && report.contains("RESULT: PASS"), "{report}\n{}", String::from_utf8_lossy(&output.stderr));
}
