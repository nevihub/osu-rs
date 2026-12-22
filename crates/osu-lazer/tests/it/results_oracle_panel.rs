//! Click the second score in the real two-score results capture. Compare the complete
//! ScorePanelList at every captured step, including the outgoing panel and guest images.
//! Reproduce with tools/lazer-oracle/capture_port.py --only panels. The oracle pauses
//! game time while requested images load. The random pitch of the focus sound is separate.

use osu_judge::HitResult;
use osu_lazer::results::data::{stats, ResultsScore, ScoreRank};
use osu_lazer::results::events::ResultsEvent;
use osu_lazer::results::screen::ScreenConfig;
use osu_lazer::results::slice::{oracle_score, ResultsSlice, SliceConfig};
use osu_lazer::results::Config;
use crate::common::{python, root};

const TIMES: [f64; 21] = [1400.0, 1496.0, 1500.0, 1504.0, 1508.0, 1520.0, 1540.0, 1580.0, 1620.0, 1660.0, 1700.0, 1720.0, 1760.0, 1800.0, 1840.0, 1900.0, 2000.0, 2120.0, 2300.0, 2500.0, 3000.0];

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
    let golden = root().join("reference/golden/results-panels/results.json");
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

    let tmp = std::env::temp_dir().join(format!("osu-rs-results-second-{}", std::process::id()));
    std::fs::create_dir_all(&tmp).expect("temp dir");
    let run = |args: &[&str]| {
        let o = py.command().arg("-I").args(args).current_dir(root()).output().expect("python runs");
        (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
    };
    s.write_document(&tmp.join("ours-whole.json")).expect("write the dump");
    let (want, got) = (tmp.join("oracle.json"), tmp.join("ours.json"));
    for (from, to) in [(&golden, &want), (&tmp.join("ours-whole.json"), &got)] {
        let (ok, text) = run(&["crates/osu-lazer/check/type_subset.py", from.to_str().expect("path"), to.to_str().expect("path"), "ScorePanelList", "--complete"]);
        assert!(ok, "type_subset.py:\n{text}");
        assert_eq!(text.matches("nodes").count(), TIMES.len(), "the list is in every snapshot of {}: {text}", from.display());
    }
    let (ok, text) = run(&["tools/ui-compare/ui_compare.py", "tree", want.to_str().expect("path"), got.to_str().expect("path")]);
    let _ = std::fs::remove_dir_all(&tmp);
    assert!(ok && text.contains("RESULT: PASS"), "{text}");
}

#[test]
fn results_icon_shows_custom_speed_and_hides_default_settings() {
    use osu_lazer::mod_select::model::{Mod, ModDef, SettingValue};
    use osu_lazer::results::widgets::mod_icon;
    use osu_ui::Tree;

    let mut tree = Tree::new();
    let root = tree.root();
    let mut dt = Mod::new(ModDef::find("DT").unwrap());
    for (rate, label, alpha) in [(1.5, "", 0.0), (1.25, "1.25x", 1.0)] {
        assert!(dt.set_setting("SpeedChange", SettingValue::Double(rate)));
        let icon = mod_icon(&mut tree, root, &Default::default(), "DT", Some(&dt));
        let [extended, main] = tree.node(icon).children[..] else { panic!("expected two icon containers") };
        let text = tree.node(extended).children[1];
        let marker = *tree.node(main).children.last().unwrap();
        assert_eq!(tree.node(text).text.as_ref().unwrap().text, label);
        assert_eq!(tree.node(extended).alpha, alpha);
        assert_eq!(tree.node(marker).alpha, alpha);
    }
}
