//! The results screen's bottom-bar retry button (and the Back key) against lazer's own answer.
//!
//! Golden `reference/golden/results-buttons/results.json`: `ui-tree results --map reference/maps/linear.osu
//! --size 1280x720 --step-ms 4 --results-flair --script tools/lazer-oracle/scripts/results-buttons.json
//! --times 0,500,1000,1250,1500,1700,2000,2300,2500`. The script hovers the `RetryButton` at 1000 ms (its
//! hover layer fades in over 500 ms OutQuint), clicks it at 1500 ms (the click flash over 800 ms OutQuint,
//! the content pressing to 0.75 and back), then presses Escape at 2500 ms. Two fresh runs: the trace and
//! the `RetryButton` subtree are byte-identical; the whole file differs only in the avatar subtree
//! (its load finishes in wall time between 1252 and 1504 ms), as in the `results-stats` capture.
//!
//! Compared: the whole `RetryButton` subtree at every snapshot through `ui_compare.py tree`
//! (`type_subset.py` cuts it), our `Retry` event at the oracle's click time, and our Back at the oracle's
//! Escape time. The click's action in the oracle (the cached `SoloPlayer`'s `Restart`) is not run there —
//! the player is never loaded in that host — so the restart itself (`ResultsEvent::Retry` to the app) is
//! STRONG from the source, and Escape's exit is `OsuGame`'s glue (its trace shows the Back action
//! unhandled in the oracle host, which provides no `OsuGame`); ours plays `UI/screen-back` and leaves,
//! as lazer's `OsuScreen.OnExiting` does.

use osu_lazer::results::events::ResultsEvent;
use osu_lazer::results::screen::ScreenConfig;
use osu_lazer::results::slice::{oracle_score, ResultsSlice, SliceConfig};
use osu_lazer::results::Config;
use crate::common::{python, root};

#[test]
fn retry_button_hover_and_click_and_back_match_the_oracle() {
    let golden = root().join("reference/golden/results-buttons/results.json");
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
    let trace = doc["trace"].as_array().expect("trace");
    // the golden is the hover/click/back capture: the move lands on the RetryButton, the click is on it at
    // 1500 ms, and Escape resolves to the Back action at 2500 ms (unhandled in the oracle host: no OsuGame)
    let move_input = trace.iter().find(|e| e["kind"] == "input" && e["input"] == "move").expect("move input");
    let (mx, my) = (move_input["x"].as_f64().unwrap(), move_input["y"].as_f64().unwrap());
    assert!(
        trace.iter().any(|e| e["t"] == 1500.0 && e["kind"] == "event" && e["event"] == "click" && e["drawable"]["type"] == "RetryButton"),
        "the golden's click on the RetryButton at 1500 ms"
    );
    let back = trace.iter().find(|e| e["kind"] == "action" && e["action"] == "Back" && e["phase"] == "pressed").expect("the Back action");
    assert_eq!(back["t"], 2500.0, "Escape at 2500 ms: {back}");

    let times: Vec<f64> = doc["snapshots"].as_array().unwrap().iter().map(|s| s["time"].as_f64().unwrap()).collect();
    let script = serde_json::json!({ "events": [
        { "t": 1000, "type": "move", "x": mx, "y": my },
        { "t": 1500, "type": "click", "button": "left" },
        { "t": 2500, "type": "key", "key": "Escape" },
    ] });
    let mut s = ResultsSlice::new(SliceConfig {
        width: 1280,
        height: 720,
        snapshot_times: times.clone(),
        assets,
        script,
        score: oracle_score(),
        screen: ScreenConfig { has_player: true, allow_retry: true, ..ScreenConfig::default() },
        config: Config { prefer_unicode: false, prefer_24_hour: true },
    });
    s.run(*times.last().unwrap());

    // our Retry at the oracle's click time, and our Back (with its exit sound first) at its Escape time
    let retry_at: Vec<f64> = s.events.iter().filter(|(_, e)| matches!(e, ResultsEvent::Retry)).map(|(t, _)| *t).collect();
    assert_eq!(retry_at, vec![1500.0], "Retry events: {:?}", s.events);
    let backs: Vec<(f64, &str)> = s.events.iter().filter_map(|(t, e)| match e {
        ResultsEvent::Sound(p) if p.name == "UI/screen-back" => Some((*t, "sound")),
        ResultsEvent::Back => Some((*t, "back")),
        _ => None,
    }).collect();
    assert_eq!(backs, vec![(2500.0, "sound"), (2500.0, "back")], "{backs:?}");

    // the RetryButton subtree at every snapshot, through the same compare the statistics panel uses
    let tmp = std::env::temp_dir().join(format!("osu-rs-results-buttons-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("temp dir");
    let run = |args: &[&str]| {
        let o = py.command().arg("-I").args(args).current_dir(root()).output().expect("python runs");
        (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
    };
    let (want, got, whole) = (tmp.join("oracle.json"), tmp.join("ours.json"), tmp.join("ours-whole.json"));
    s.write_document(&whole).expect("write the dump");
    for (from, to) in [(golden.as_path(), &want), (whole.as_path(), &got)] {
        let (ok, text) = run(&["crates/osu-lazer/check/type_subset.py", from.to_str().expect("path"), to.to_str().expect("path"), "RetryButton"]);
        assert!(ok, "type_subset.py:\n{text}");
        assert_eq!(text.matches("nodes").count(), times.len(), "the button is in every snapshot of {}: {text}", from.display());
    }
    let (_, text) = run(&["tools/ui-compare/ui_compare.py", "tree", want.to_str().expect("path"), got.to_str().expect("path"), "--show", "100000"]);
    let _ = std::fs::remove_dir_all(&tmp);
    assert!(!text.contains("Traceback"), "ui_compare.py crashed:\n{text}");
    let diffs: Vec<&str> = text.lines().filter(|l| l.trim_start().starts_with('[')).collect();
    assert!(diffs.is_empty(), "{} differences (first 100):\n{}", diffs.len(), diffs.iter().take(100).copied().collect::<Vec<_>>().join("\n"));
    assert!(text.contains("PASS"), "{text}");
}
