//! The song select's search box keys against lazer's own answer: `reference/golden/text-box-keys/events/song-select-search-keys.json`, made by
//! the oracle from `tools/lazer-oracle/scripts/song-select-search-keys.json` (`ui-tree song-select --map reference/maps/linear.osu --times
//! 2400,3400,3900,4500,5100,5700,6300,6900,7500,8100,8700,9300,9900,10500,11100 --import-maps ...`, two fresh runs: the same texts, carets and
//! samples; only the random pick among `key-press-1..4` differs).
//!
//! PROVEN by the oracle: plain Home, End and Delete do not reach the box (the oracle's `PlatformActionContainer` takes the key down and the
//! box plays no sample; Home and End are also `MoveToListStart/End`, which a `DropdownHeader` answers), while Ctrl+Left, Ctrl+Delete,
//! Ctrl+BackSpace, Shift+Home, Shift+End and typing over a selection edit as `TextBox` does.
//!
//! lazer: osu-framework TextBox.cs (`OnPressed`), GameHost.cs `PlatformKeyBindings`, KeyBindingContainer.cs.

use osu_lazer::song_select::slice::{SliceConfig, SongSelectSlice};
use serde_json::Value;
use std::path::PathBuf;

use super::song_select_drag::check;

/// The characters in the search box and its caret `(x, width)`.
fn search_box(nodes: &Value) -> (String, Option<(f64, f64)>) {
    let all = nodes.as_array().unwrap();
    let Some(path) = all.iter().find(|n| n["type"] == "InnerTextBox").and_then(|n| n["path"].as_str()) else { return (String::new(), None) };
    let prefix = format!("{path}.");
    let under = || all.iter().filter(|n| n["path"].as_str().is_some_and(|p| p.starts_with(&prefix)));
    let text = under().filter(|n| n["type"] == "OsuSpriteText").filter_map(|n| n["text"].as_str()).filter(|t| t.chars().count() == 1).collect::<String>();
    let caret = under().find(|n| n["type"] == "OsuCaret").map(|c| (c["position"][0].as_f64().unwrap(), c["draw_size"][0].as_f64().unwrap()));
    (text, caret)
}

#[test]
fn the_search_box_keys_act_like_lazers() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let assets = root.join(".assets/lazer");
    let golden_path = root.join("reference/golden/text-box-keys/events/song-select-search-keys.json");
    if !assets.exists() || !golden_path.exists() {
        skipped!("no .assets/lazer or no song-select-search-keys golden");
        return;
    }
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).unwrap()).unwrap();
    let script: Value = serde_json::from_str(&std::fs::read_to_string(root.join("tools/lazer-oracle/scripts/song-select-search-keys.json")).unwrap()).unwrap();
    let times: Vec<f64> = golden["snapshots"].as_array().unwrap().iter().map(|s| s["time"].as_f64().unwrap()).collect();
    let mut sets = check::oracle_sets();
    sets[0].difficulties[0].length_ms = 93_000.0;
    sets[0].difficulties[0].bpm = 152.0;
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: times.clone(), assets, sets, select: Some((0, 0)), script };
    let mut slice = SongSelectSlice::new(cfg);
    slice.screen.object_counts = Box::new(|_, _| (111, 133, 1));
    slice.screen.set_global_beatmap(&mut slice.tree, Some((0, 0)));
    slice.run(times.iter().cloned().fold(0.0, f64::max));
    let ours = slice.document("song-select-search-keys");

    let mut report = Vec::new();
    for (g, o) in golden["snapshots"].as_array().unwrap().iter().zip(ours["snapshots"].as_array().unwrap()) {
        let t = g["time"].as_f64().unwrap();
        let (want, got) = (search_box(&g["nodes"]), search_box(&o["nodes"]));
        if want.0 != got.0 {
            report.push(format!("t={t}: text {:?} vs {:?}", want.0, got.0));
        }
        if let (Some(a), Some(b)) = (want.1, got.1)
            && ((a.0 - b.0).abs() > 1.0 || (a.1 - b.1).abs() > 1.0)
        {
            report.push(format!("t={t}: caret {a:?} vs {b:?}"));
        }
    }
    // the key samples (`key-press-1..4` is a random pick: the names compared are normalised)
    let interesting = |e: &&Value| e["kind"] == "sample" && e["name"].as_str().is_some_and(|n| n.starts_with("Keyboard/"));
    let names = |trace: &Value| -> Vec<(i64, String)> {
        trace
            .as_array()
            .unwrap()
            .iter()
            .filter(interesting)
            .map(|e| {
                let n = e["name"].as_str().unwrap();
                let n = if n.starts_with("Keyboard/key-press") { "Keyboard/key-press" } else { n };
                (e["t"].as_f64().unwrap().round() as i64, n.to_string())
            })
            .collect()
    };
    let want = names(&golden["trace"]);
    let got = names(&Value::Array(slice.trace.clone()));
    assert_eq!(want.len(), 10, "the oracle's samples: {want:?}");
    if want.iter().map(|w| &w.1).ne(got.iter().map(|g| &g.1)) {
        report.push(format!("samples {got:?} vs {want:?}"));
    } else {
        for ((tg, n), (tw, _)) in got.iter().zip(&want) {
            if (tg - tw).abs() > 16 {
                report.push(format!("{n}: at {tg} vs {tw}"));
            }
        }
    }
    assert!(report.is_empty(), "{}", report.join("\n"));
}
