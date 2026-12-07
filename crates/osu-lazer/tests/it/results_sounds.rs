//! The accuracy circle's samples (`--results-flair`, `--trace`, `reference/golden/results-sounds/results-flair-trace.json`, 1280x720): the
//! swoosh, the badge dinks, the score ticks with their volume and frequency ramps and the rank impact, each with its time, name, volume and
//! frequency. Two oracle runs agree on all of these; the applause sample's time differs between them (it loads on a wall-clock thread), so it
//! is not compared, and `score-panel-top-appear` belongs to the score panel.

use crate::common::root;
use osu_lazer::results::events::ResultsEvent;
use osu_lazer::results::screen::ScreenConfig;
use osu_lazer::results::slice::{oracle_score, ResultsSlice, SliceConfig};
use osu_lazer::results::Config;

fn kept(name: &str) -> bool {
    name.starts_with("Results/") && !name.contains("applause") && name != "Results/score-panel-top-appear"
}

#[test]
fn accuracy_circle_samples_match_the_oracle_trace() {
    let golden = root().join("reference/golden/results-sounds/results-flair-trace.json");
    let assets = root().join(".assets/lazer");
    if !golden.exists() || !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!("no golden or no .assets/lazer fonts");
        return;
    }
    let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&golden).expect("golden")).expect("json");
    let want: Vec<(f64, String, f64, f64)> = doc["trace"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "sample" && kept(e["name"].as_str().unwrap()))
        .map(|e| (e["t"].as_f64().unwrap(), e["name"].as_str().unwrap().to_string(), e["volume"].as_f64().unwrap(), e["frequency"].as_f64().unwrap()))
        .collect();
    assert!(want.len() > 15, "{} samples in the golden", want.len());
    let mut s = ResultsSlice::new(SliceConfig {
        width: 1280,
        height: 720,
        snapshot_times: vec![],
        assets,
        script: serde_json::Value::Null,
        score: oracle_score(),
        screen: ScreenConfig { has_player: true, allow_retry: true, ..ScreenConfig::default() },
        config: Config { prefer_unicode: false, prefer_24_hour: true },
    });
    s.run(4500.0);
    let got: Vec<(f64, String, f64, f64)> = s
        .events
        .iter()
        .filter_map(|(t, e)| match e {
            ResultsEvent::Sound(p) if kept(&p.name) => Some((*t, p.name.clone(), p.volume, p.frequency)),
            _ => None,
        })
        .collect();
    assert_eq!(got.len(), want.len(), "samples played:\n{got:?}\nwant:\n{want:?}");
    for (g, w) in got.iter().zip(&want) {
        assert!(g.0 == w.0 && g.1 == w.1 && (g.2 - w.2).abs() < 1e-9 && (g.3 - w.3).abs() < 1e-9, "got {g:?}, want {w:?}");
    }
}
