//! The results screen's replay download button in its locally available state, against lazer's own answer.
//!
//! Golden `reference/golden/results-local/results.json`: `ORACLE_RESULTS_LOCAL=1 ui-tree results --map
//! reference/maps/linear.osu --size 1280x720 --step-ms 4 --results-flair --script <move to the DownloadButton and
//! click at 1500 ms> --times 500,1000,1500,1700,2000,3000`. The oracle imports the map and writes a realm
//! `ScoreInfo` sharing the made-up score's `Hash` (`ResultsOracle.AddLocalScore`), so `ScoreDownloadTracker`
//! reports `LocallyAvailable`: the button turns green, its icon moves 8 px left and the check mark grows. Two
//! fresh runs: the `DownloadButton` subtree is byte-identical at every snapshot.
//!
//! Compared: the whole `DownloadButton` subtree at 1000 ms and later (the 500 ms state change, the hover fade and
//! the click flash) through `ui_compare.py tree` (`type_subset.py` cuts it), our `WatchReplay` event at the
//! oracle's click time (1500 ms, the trace's click on the `DownloadButton`), and our tooltip text. The tooltip
//! ("watch replay") is not in the oracle's dump: it is `ReplayDownloadButton.updateState` read in the source
//! (STRONG), asserted here through our own tree exactly as the unavailable one is at every other snapshot.
//! The click's action in the oracle (`game.PresentScore`) is not run there (the host has no `OsuGame`), so the
//! watch itself is STRONG from the source; ours is `ResultsEvent::WatchReplay` to the app.

use osu_lazer::results::events::ResultsEvent;
use osu_lazer::results::screen::ScreenConfig;
use osu_lazer::results::slice::{oracle_score, ResultsSlice, SliceConfig};
use osu_lazer::results::Config;
use crate::common::{python, root};

const TIMES: [f64; 5] = [1000.0, 1500.0, 1700.0, 2000.0, 3000.0];

#[test]
fn the_locally_available_replay_button_matches_the_oracle() {
    let golden = root().join("reference/golden/results-local/results.json");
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
    let move_input = trace.iter().find(|e| e["kind"] == "input" && e["input"] == "move").expect("move input");
    let (mx, my) = (move_input["x"].as_f64().unwrap(), move_input["y"].as_f64().unwrap());
    assert!(
        trace.iter().any(|e| e["t"] == 1500.0 && e["kind"] == "event" && e["event"] == "click" && e["drawable"]["type"] == "DownloadButton" && e["handled"] == true),
        "the golden's click on the DownloadButton at 1500 ms"
    );

    let script = serde_json::json!({ "events": [
        { "t": 1500, "type": "move", "x": mx, "y": my },
        { "t": 1500, "type": "click", "button": "left" },
    ] });
    let mut s = ResultsSlice::new(SliceConfig {
        width: 1280,
        height: 720,
        snapshot_times: TIMES.to_vec(),
        assets,
        script,
        score: oracle_score(),
        screen: ScreenConfig { has_player: true, allow_retry: true, ..ScreenConfig::default() },
        config: Config { prefer_unicode: false, prefer_24_hour: true },
    });
    // the realm twin exists before the screen loads (ScoreDownloadTracker reports it during the frozen settle)
    s.screen.set_replay_available(&mut s.tree, true);
    s.run(3000.0);

    // our WatchReplay at the oracle's click time, and the tooltip the source says the state carries
    let watch_at: Vec<f64> = s.events.iter().filter(|(_, e)| matches!(e, ResultsEvent::WatchReplay)).map(|(t, _)| *t).collect();
    assert_eq!(watch_at, vec![1500.0], "WatchReplay events: {:?}", s.events);
    fn below(tree: &osu_ui::Tree, id: osu_ui::NodeId, out: &mut Vec<osu_ui::NodeId>) {
        for &c in &tree.node(id).children {
            out.push(c);
            below(tree, c, out);
        }
    }
    let mut all = Vec::new();
    below(&s.tree, s.screen.node(), &mut all);
    let button_id = *all.iter().find(|&&n| s.tree.node(n).type_name == Some("DownloadButton")).expect("the replay button");
    assert_eq!(format!("{:?}", s.tree.valid_tooltip_content(button_id)), "Some(Text(\"watch replay\"))", "the button's tooltip");
    let nodes: Vec<serde_json::Value> = s.dump().iter().map(|l| serde_json::from_str(l).unwrap()).collect();
    let button = nodes.iter().find(|n| n["type"] == "DownloadButton").expect("our DownloadButton");
    let green = nodes.iter().find(|n| {
        n["type"] == "Box"
            && n["path"].as_str().unwrap().starts_with(button["path"].as_str().unwrap())
            && n["draw_colour"].as_array().is_some_and(|c| (c[0].as_f64().unwrap() - 0x88 as f64 / 255.0).abs() < 1e-6 && (c[1].as_f64().unwrap() - 0xb3 as f64 / 255.0).abs() < 1e-6 && c[2].as_f64().unwrap().abs() < 1e-6)
    }).expect("the green background");
    let _ = green;

    // the DownloadButton subtree from 1000 ms on, through the same compare the retry button uses
    let tmp = std::env::temp_dir().join(format!("osu-rs-results-local-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("temp dir");
    let run = |args: &[&str]| {
        let o = py.command().arg("-I").args(args).current_dir(root()).output().expect("python runs");
        (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
    };
    let (want, got, whole) = (tmp.join("oracle.json"), tmp.join("ours.json"), tmp.join("ours-whole.json"));
    s.write_document(&whole).expect("write the dump");
    for (from, to, snaps) in [(golden.as_path(), &want, 6usize), (whole.as_path(), &got, TIMES.len())] {
        let (ok, text) = run(&["crates/osu-lazer/check/type_subset.py", from.to_str().expect("path"), to.to_str().expect("path"), "DownloadButton"]);
        assert!(ok, "type_subset.py:\n{text}");
        assert_eq!(text.matches("nodes").count(), snaps, "the button is in every snapshot of {}: {text}", from.display());
    }
    // keep only the snapshots from 1000 ms on (the 500 ms one is mid state-change in both, kept out of the compare)
    for f in [&want, &got] {
        let mut d: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(f).expect("subset")).expect("json");
        d["snapshots"].as_array_mut().unwrap().retain(|snap| TIMES.contains(&snap["time"].as_f64().unwrap()));
        std::fs::write(f, d.to_string()).expect("write trimmed");
    }
    let (_, text) = run(&["tools/ui-compare/ui_compare.py", "tree", want.to_str().expect("path"), got.to_str().expect("path"), "--show", "100000"]);
    let _ = std::fs::remove_dir_all(&tmp);
    assert!(!text.contains("Traceback"), "ui_compare.py crashed:\n{text}");
    let diffs: Vec<&str> = text.lines().filter(|l| l.trim_start().starts_with('[')).collect();
    assert!(diffs.is_empty(), "{} differences (first 100):\n{}", diffs.len(), diffs.iter().take(100).copied().collect::<Vec<_>>().join("\n"));
    assert!(text.contains("PASS"), "{text}");
}
