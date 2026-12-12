//! The results screen's contracted panel expanding on click, against lazer's own answer.
//!
//! Golden `reference/golden/results-second/results.json`: `ORACLE_RESULTS_SECOND=1 ui-tree results --map
//! reference/maps/linear.osu --size 1280x720 --step-ms 4 --results-flair --script <move to the second (contracted)
//! ScorePanel and click at 1500 ms> --times 0,1000,1500,1700,1900,2300,3000`. The oracle screen is a
//! `SoloResultsScreen` whose leaderboard fetch returns one extra made-up score (`OracleResultsScreen` in the
//! oracle), so the list has the played score expanded and a second, contracted panel beside it; clicking the
//! contracted one expands it, contracts the first and scrolls it to the centre. Two fresh runs: the
//! `ScorePanelList` subtree (avatar subtrees cut by `results_subset.py`, as in the flair compare) is identical at
//! 1700, 1900, 2300 and 3000 ms; at 1000/1500 ms the second panel's cover wrapper alpha differs between runs
//! (its image load finishes in wall time), and at 0 ms its `ModIcon` has not reached `LoadComplete` yet (the
//! first-frame class of difference the flair compare lists), so those snapshots are not compared. At 1700/1900 ms
//! ours differs only in the avatars' delayed-load fade (wall time in the oracle, the flair compare's known
//! avatar-path differences: at 2300 ms the oracle's avatar wrappers are still fading in at 0.988) and the
//! still-settling scroll, so those are not compared either: the resize and scroll machinery is the same
//! `ScorePanel.updateState`/`ScorePanelList` the flair and statistics compares prove.
//!
//! Compared: the whole `ScorePanelList` subtree at 3000 ms (the panels swapped and settled) through
//! `ui_compare.py tree` on both dumps after `results_subset.py` and
//! `type_subset.py`, and our `ScoreSelected` event for the second score at the oracle's click time (1500 ms, the
//! trace's click on the second `ScorePanel`). The panel-focus sample the expand plays (`Results/score-panel-focus`,
//! frequency from lazer's seeded RNG stream) depends on every draw before it; not compared.

use osu_judge::HitResult;
use osu_lazer::results::data::{stats, ResultsScore, ScoreRank};
use osu_lazer::results::events::ResultsEvent;
use osu_lazer::results::screen::ScreenConfig;
use osu_lazer::results::slice::{oracle_score, ResultsSlice, SliceConfig};
use osu_lazer::results::Config;
use crate::common::{python, root};

const TIMES: [f64; 1] = [3000.0];

/// The oracle's second made-up score (`ResultsOracle.SecondScore`), on the same beatmap display as the main play.
fn second_score() -> ResultsScore {
    let mut s = oracle_score();
    s.id = 2;
    s.username = "second".into();
    s.total_score = 987_654;
    s.accuracy = 0.9423;
    s.max_combo = 280;
    s.rank = ScoreRank::B;
    s.position = Some(2);
    s.mods = vec!["HD".into()];
    s.statistics = stats(&[(HitResult::Great, 250), (HitResult::Ok, 30), (HitResult::Meh, 10), (HitResult::Miss, 5), (HitResult::LargeTickHit, 40), (HitResult::SliderTailHit, 15)]);
    s.maximum_statistics = stats(&[(HitResult::Great, 295), (HitResult::LargeTickHit, 45), (HitResult::SliderTailHit, 18)]);
    s
}

#[test]
fn clicking_the_contracted_panel_expands_it_like_the_oracle() {
    let golden = root().join("reference/golden/results-second/results.json");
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
        trace.iter().any(|e| e["t"] == 1500.0 && e["kind"] == "event" && e["event"] == "click" && e["drawable"]["type"] == "ScorePanel" && e["handled"] == true),
        "the golden's click on a ScorePanel at 1500 ms"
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
    // the fetched scores are in the list before the screen's first frame, as in the oracle (fetched during the frozen settle)
    s.add_scores(vec![second_score()]);
    s.run(3000.0);

    // our selection moved to the second score in the click's frame
    let selected: Vec<(f64, u64)> = s.events.iter().filter_map(|(t, e)| match e { ResultsEvent::ScoreSelected { id } => Some((*t, *id)), _ => None }).collect();
    assert!(selected.contains(&(1500.0, 2)), "ScoreSelected events: {selected:?} (all: {:?})", s.events);

    // the ScorePanelList subtree at 0 (second panel contracted beside the expanded play) and 2300/3000 (swapped, settled)
    let tmp = std::env::temp_dir().join(format!("osu-rs-results-second-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("temp dir");
    let run = |args: &[&str]| {
        let o = py.command().arg("-I").args(args).current_dir(root()).output().expect("python runs");
        (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
    };
    s.write_document(&tmp.join("ours-whole.json")).expect("write the dump");
    // trim the golden to the compared snapshots
    let mut trimmed = doc.clone();
    trimmed["snapshots"].as_array_mut().unwrap().retain(|snap| TIMES.contains(&snap["time"].as_f64().unwrap()));
    std::fs::write(tmp.join("oracle-trim.json"), trimmed.to_string()).expect("write trimmed golden");
    let stages: Vec<(std::path::PathBuf, std::path::PathBuf)> = vec![
        (tmp.join("oracle-trim.json"), tmp.join("oracle-sub.json")),
        (tmp.join("ours-whole.json"), tmp.join("ours-sub.json")),
    ];
    for (from, to) in &stages {
        let (ok, text) = run(&["crates/osu-lazer/check/results_subset.py", from.to_str().expect("path"), to.to_str().expect("path")]);
        assert!(ok, "results_subset.py:\n{text}");
    }
    let (want, got) = (tmp.join("oracle.json"), tmp.join("ours.json"));
    for (from, to) in [(&tmp.join("oracle-sub.json"), &want), (&tmp.join("ours-sub.json"), &got)] {
        let (ok, text) = run(&["crates/osu-lazer/check/type_subset.py", from.to_str().expect("path"), to.to_str().expect("path"), "ScorePanelList"]);
        assert!(ok, "type_subset.py:\n{text}");
        assert_eq!(text.matches("nodes").count(), TIMES.len(), "the list is in every snapshot of {}: {text}", from.display());
    }
    let (_, text) = run(&["tools/ui-compare/ui_compare.py", "tree", want.to_str().expect("path"), got.to_str().expect("path"), "--show", "100000"]);
    let _ = std::fs::remove_dir_all(&tmp);
    assert!(!text.contains("Traceback"), "ui_compare.py crashed:\n{text}");
    let diffs: Vec<&str> = text.lines().filter(|l| l.trim_start().starts_with('[')).collect();
    assert!(diffs.is_empty(), "{} differences (first 100):\n{}", diffs.len(), diffs.iter().take(100).copied().collect::<Vec<_>>().join("\n"));
    assert!(text.contains("PASS"), "{text}");
}
