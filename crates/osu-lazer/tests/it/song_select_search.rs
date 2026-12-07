//! The song select's search text box (`SongSelectSearchTextBox`, an `OsuTextBox` that holds the focus) against lazer's own answer:
//! `reference/golden/ui/events/song-select-search.json`, made by the oracle from `tools/lazer-oracle/scripts/song-select-search.json`
//! (`ui-tree song-select --times 2400,3400,3900,4800,5400,6000,6300,7000,7500,8000,8600,9400 --import-maps ...`, two fresh runs: the same
//! texts, carets and samples; only the random pitch of a sample differs).
//!
//! The script types 'hello world', jumps words with Ctrl+Left, presses Shift+Right (the box refuses `SelectForwardChar`: nothing is
//! selected), types 'X' at the caret, selects all with Ctrl+A, removes it with Backspace, types 'abc', Backspace, and clears it with Escape.
//! What is compared: the characters in the box and the caret's place and width at each snapshot, and the key samples in order with their time.
//!
//! The oracle's harness does not make Home, End and Delete reach a text box (the mod select golden shows the same: they change nothing there
//! either), so those keys are not in the script; `text_edit.rs` ports them from the framework source.
//!
//! lazer: osu-framework TextBox.cs (`OnPressed`, `HandleLeftRightArrows`), osu.Game FilterControl.cs `InnerTextBox`, OsuTextBox.cs.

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
fn the_search_box_edits_and_sounds_like_lazers() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let assets = root.join(".assets/lazer");
    let golden_path = root.join("reference/golden/ui/events/song-select-search.json");
    if !assets.exists() || !golden_path.exists() {
        skipped!("no .assets/lazer or no song-select-search golden");
        return;
    }
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).unwrap()).unwrap();
    let script: Value = serde_json::from_str(&std::fs::read_to_string(root.join("tools/lazer-oracle/scripts/song-select-search.json")).unwrap()).unwrap();
    let times: Vec<f64> = golden["snapshots"].as_array().unwrap().iter().map(|s| s["time"].as_f64().unwrap()).collect();
    let mut sets = check::oracle_sets();
    sets[0].difficulties[0].length_ms = 93_000.0;
    sets[0].difficulties[0].bpm = 152.0;
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: times.clone(), assets, sets, select: Some((0, 0)), script };
    let mut slice = SongSelectSlice::new(cfg);
    slice.screen.object_counts = Box::new(|_, _| (111, 133, 1));
    slice.screen.set_global_beatmap(&mut slice.tree, Some((0, 0)));
    slice.run(times.iter().cloned().fold(0.0, f64::max));
    let ours = slice.document("song-select-search");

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
    assert_eq!(want.len(), 9, "the oracle's samples: {want:?}");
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
