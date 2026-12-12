//! The search text box's mouse handling against lazer's own answer:
//! `reference/golden/text-box-mouse/events/text-box-mouse.json`, made by the oracle from
//! `tools/lazer-oracle/scripts/text-box-mouse.json`:
//!
//! ```sh
//! ui-tree song-select --map reference/maps/linear.osu --times 4000,4900,5500,6300,7000,8000,8800 \
//!   --script tools/lazer-oracle/scripts/text-box-mouse.json -o text-box-mouse.json
//! ```
//!
//! Two fresh runs: the text box's texts, carets (hence selections) and `Keyboard/` samples are identical (the
//! `key-press-1..4` pick is random and normalised here); the whole dump is not byte-identical — typing filters the
//! carousel on a background task, so the `NoResultsPlaceholder`/`LoadingLayer` animations land at wall-dependent
//! stepped times and leave the loading spinner at a different phase (the same known limit as the
//! `song-select-search-keys` capture). The script's `sleep` after typing lets that filter land before the measured
//! stages; the compared fields are the text box's own.
//!
//! Stages (text "hello world", caret/selection read from the dump's caret node: its x is the selection's left edge
//! or the caret position, its width the selection width or the caret width):
//! typed (caret 11); click in the right half of 'r' (caret 9, no sample); Shift-click in the left half of the first
//! 'l' (selection 2..9, `select-word`); drag from 'h' to 'w' (selection 0..6, `deselect` then `select-char` per
//! move); double-click 'world' (selection 6..11, `select-word`); double-click then drag to 'e' (word-wise to
//! 0..11, `select-char`); triple-click (select all, `select-all`).
//!
//! lazer: osu-framework TextBox.cs (`OnMouseDown`, `OnDragStart`, `OnDrag`, `OnDoubleClick`, `OnMouseUp`,
//! `getCharacterClosestTo`, `findSeparatorIndex`), MouseButtonEventManager.cs (`DoubleClickTime` 250).

use osu_lazer::song_select::slice::{SliceConfig, SongSelectSlice};
use serde_json::Value;
use std::path::PathBuf;

use super::song_select_drag::check;

/// The search box's text, caret `(x, width)` and character edges (local x of each character's left edge, plus the end).
fn search_box(nodes: &Value) -> (String, Option<(f64, f64)>, Vec<f64>) {
    let all = nodes.as_array().unwrap();
    let Some(path) = all.iter().find(|n| n["type"] == "InnerTextBox").and_then(|n| n["path"].as_str()) else { return (String::new(), None, Vec::new()) };
    let prefix = format!("{path}.");
    let under = || all.iter().filter(|n| n["path"].as_str().is_some_and(|p| p.starts_with(&prefix)));
    let text = under().filter(|n| n["type"] == "OsuSpriteText").filter_map(|n| n["text"].as_str()).filter(|t| t.chars().count() == 1).collect::<String>();
    let caret = under().find(|n| n["type"] == "OsuCaret").map(|c| (c["position"][0].as_f64().unwrap(), c["draw_size"][0].as_f64().unwrap()));
    let mut edges: Vec<f64> = under().filter(|n| n["type"] == "FallingDownContainer").map(|n| n["position"][0].as_f64().unwrap()).collect();
    if let Some(last) = under().rfind(|n| n["type"] == "FallingDownContainer") {
        edges.push(last["position"][0].as_f64().unwrap() + last["draw_size"][0].as_f64().unwrap());
    }
    (text, caret, edges)
}

/// The caret index and selection `(left, right)` the dump's caret node shows, from the character edges beside it.
fn caret_and_selection(caret: (f64, f64), edges: &[f64]) -> (usize, Option<(usize, usize)>) {
    let (x, w) = caret;
    let at = |pos: f64| edges.iter().position(|e| (e - pos).abs() < 0.6).unwrap_or_else(|| panic!("no character edge at {pos} in {edges:?}"));
    if w <= 3.5 {
        // OsuCaret.DisplayAt with no selection: the caret centre sits on the caret index's edge
        (at(x + w / 2.0), None)
    } else {
        // with a selection: the caret's left edge is the selection's left edge, its width the selection width + CARET_WIDTH/2
        let left = at(x);
        let right = at(x + w - 1.5);
        (left, Some((left, right)))
    }
}

#[test]
fn the_search_box_mouse_acts_like_lazers() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let assets = root.join(".assets/lazer");
    let golden_path = root.join("reference/golden/text-box-mouse/events/text-box-mouse.json");
    if !assets.exists() || !golden_path.exists() {
        skipped!("no .assets/lazer or no text-box-mouse golden");
        return;
    }
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).unwrap()).unwrap();
    let script: Value = serde_json::from_str(&std::fs::read_to_string(root.join("tools/lazer-oracle/scripts/text-box-mouse.json")).unwrap()).unwrap();
    let times: Vec<f64> = golden["snapshots"].as_array().unwrap().iter().map(|s| s["time"].as_f64().unwrap()).collect();
    let mut sets = vec![check::oracle_sets().into_iter().next().expect("the linear set")];
    sets[0].difficulties[0].length_ms = 93_000.0;
    sets[0].difficulties[0].bpm = 152.0;
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: times.clone(), assets, sets, select: Some((0, 0)), script };
    let mut slice = SongSelectSlice::new(cfg);
    slice.screen.object_counts = Box::new(|_, _| (111, 133, 1));
    slice.screen.set_global_beatmap(&mut slice.tree, Some((0, 0)));
    slice.run(times.iter().cloned().fold(0.0, f64::max));
    let ours = slice.document("text-box-mouse");

    // (time, caret index, selection) the oracle shows after each stage; the caret of a selection reads its left edge
    type Stage = (f64, usize, Option<(usize, usize)>);
    let expected: [Stage; 7] = [
        (4000.0, 11, None),
        (4900.0, 9, None),
        (5500.0, 2, Some((2, 9))),
        (6300.0, 0, Some((0, 6))),
        (7000.0, 6, Some((6, 11))),
        (8000.0, 0, Some((0, 11))),
        (8800.0, 0, Some((0, 11))),
    ];
    let mut report = Vec::new();
    for (g, o) in golden["snapshots"].as_array().unwrap().iter().zip(ours["snapshots"].as_array().unwrap()) {
        let t = g["time"].as_f64().unwrap();
        let (want_text, want_caret, want_edges) = search_box(&g["nodes"]);
        let (got_text, got_caret, got_edges) = search_box(&o["nodes"]);
        if want_text != got_text {
            report.push(format!("t={t}: text {want_text:?} vs {got_text:?}"));
        }
        let (Some(wc), Some(gc)) = (want_caret, got_caret) else {
            report.push(format!("t={t}: caret missing (golden {want_caret:?}, ours {got_caret:?})"));
            continue;
        };
        if (wc.0 - gc.0).abs() > 1.0 || (wc.1 - gc.1).abs() > 1.0 {
            report.push(format!("t={t}: caret {wc:?} vs {gc:?}"));
        }
        let want_cs = caret_and_selection(wc, &want_edges);
        let got_cs = caret_and_selection(gc, &got_edges);
        if let Some((_, ec, es)) = expected.iter().find(|e| e.0 == t)
            && want_cs != (*ec, *es)
        {
            report.push(format!("t={t}: the golden's caret/selection {want_cs:?} is not the script's intent ({ec}, {es:?})"));
        }
        if want_cs != got_cs {
            report.push(format!("t={t}: caret/selection {want_cs:?} vs {got_cs:?}"));
        }
    }
    // the keyboard feedback samples, in order (`key-press-1..4` is a random pick: normalised), times within one frame sweep
    let names = |trace: &Value| -> Vec<(i64, String)> {
        trace
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["kind"] == "sample" && e["name"].as_str().is_some_and(|n| n.starts_with("Keyboard/")))
            .map(|e| {
                let n = e["name"].as_str().unwrap();
                let n = if n.starts_with("Keyboard/key-press") { "Keyboard/key-press" } else { n };
                (e["t"].as_f64().unwrap().round() as i64, n.to_string())
            })
            .collect()
    };
    let want = names(&golden["trace"]);
    let got = names(&Value::Array(slice.trace.clone()));
    assert_eq!(want.len(), 13, "the oracle's keyboard samples: {want:?}");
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
