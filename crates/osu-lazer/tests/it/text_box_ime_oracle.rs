//! The search text box's IME composition against lazer's own answer:
//! `reference/golden/text-box-ime/events/text-box-ime.json`, made by the oracle from
//! `tools/lazer-oracle/scripts/text-box-ime.json`:
//!
//! ```sh
//! ui-tree song-select --map reference/maps/linear.osu \
//!   --times 1000,1500,1900,2300,2700,3500,3900,4300,4700,5700,6000,6400,6800,7900,8300,8700,9400,9800,10152,10400,11000,11400,11752,12700,13300,13800,15200,16500,17200,17800 \
//!   --script tools/lazer-oracle/scripts/text-box-ime.json -o text-box-ime.json
//! ```
//!
//! Two fresh runs are identical in everything compared here (every snapshot's text-box text, caret, character
//! positions and effective alphas, and the `Keyboard/` samples with the random `key-press-1..4` pick normalised).
//!
//! The script's `ime_composition`/`ime_result` steps are driven through the oracle's `TextInputSource`
//! (`TriggerImeComposition`/`TriggerImeResult`, the framework's own test hook); here the same steps are replayed
//! as winit IME events (`Preedit` with byte cursor ranges, `Commit`, and `Disabled` after a cancelling empty
//! preedit) through the screen's `ImeTranslator` and text box, while the slice's own script handling drives the
//! keys and clicks. The box node is made focus-accepting and focused in the input manager (as lazer's
//! `FocusedTextBox` is) so a click outside reaches it as a focus loss; the production wiring of that in
//! `FilterControl` is a proposal in the report, not this test.
//!
//! Stages (text, caret, selection): S1 にほんご built kana by kana, the IME selection over the last two, then a
//! result converting to 日本語; S2 a candidate changing only the middle (にほん -> に日本ん); S3 a composition
//! starting over a select-all; S4 cancel by an empty composition; S5 Left/BackSpace/Ctrl+A while composing (no
//! change, no sample) and the same keys after the result; S6 a click inside the box mid-composition (finalizes,
//! caret at the click); S7 a click outside mid-composition (focus loss: text kept, no sample); S8 a result with
//! no composition before it; S9 a composition at the 1000 length limit (998 `a` + にほ, the rest truncated with
//! an input error). Composing characters sit at alpha 0.6, finalized ones at 1.

use osu_lazer::song_select::slice::{SliceConfig, SongSelectSlice};
use osu_ui::{ImeEvent, InputProps, NodeId, Tree};
use serde_json::Value;

use super::song_select_drag::check;

/// One character of the box: `(char, x, width, effective alpha)`.
type CharInfo = (char, f64, f64, f64);

/// The search box's text, caret `(x, width)`, and per-character info.
fn search_box(nodes: &Value) -> (String, Option<(f64, f64)>, Vec<CharInfo>) {
    let all = nodes.as_array().unwrap();
    let Some(path) = all.iter().find(|n| n["type"] == "InnerTextBox").and_then(|n| n["path"].as_str()) else {
        return (String::new(), None, Vec::new());
    };
    let prefix = format!("{path}.");
    let under: Vec<&Value> = all.iter().filter(|n| n["path"].as_str().is_some_and(|p| p.starts_with(&prefix))).collect();
    let text: String = under
        .iter()
        .filter(|n| n["type"] == "OsuSpriteText")
        .filter_map(|n| n["text"].as_str())
        .filter(|t| t.chars().count() == 1)
        .collect();
    let caret = under.iter().find(|n| n["type"] == "OsuCaret").map(|c| (c["position"][0].as_f64().unwrap(), c["draw_size"][0].as_f64().unwrap()));
    let mut chars = Vec::new();
    for n in &under {
        if n["type"] != "FallingDownContainer" {
            continue;
        }
        let p = format!("{}.", n["path"].as_str().unwrap());
        let Some(ch) = under
            .iter()
            .find(|x| x["type"] == "OsuSpriteText" && x["path"].as_str().is_some_and(|xp| xp.starts_with(&p)))
            .and_then(|x| x["text"].as_str())
            .and_then(|t| t.chars().next())
        else {
            continue;
        };
        let colour_alpha = n["colour"].as_array().and_then(|c| c.get(3)).and_then(|a| a.as_f64()).unwrap_or(1.0);
        let alpha = n["alpha"].as_f64().unwrap_or(1.0) * colour_alpha;
        chars.push((ch, n["position"][0].as_f64().unwrap(), n["draw_size"][0].as_f64().unwrap(), alpha));
    }
    (text, caret, chars)
}

/// The caret index and selection `(left, right)` the dump's caret node shows, from the character edges beside it.
fn caret_and_selection(caret: (f64, f64), chars: &[CharInfo]) -> (usize, Option<(usize, usize)>) {
    let mut edges: Vec<f64> = chars.iter().map(|c| c.1).collect();
    if let Some(last) = chars.last() {
        edges.push(last.1 + last.2);
    } else {
        edges.push(0.0);
    }
    let (x, w) = caret;
    let at = |pos: f64| edges.iter().position(|e| (e - pos).abs() < 0.6).unwrap_or_else(|| panic!("no character edge at {pos} in {edges:?}"));
    if w <= 3.5 {
        (at(x + w / 2.0), None)
    } else {
        let left = at(x);
        let right = at(x + w - 1.5);
        (left, Some((left, right)))
    }
}

fn find_inner(tree: &Tree, id: NodeId) -> Option<NodeId> {
    let n = tree.node(id);
    if n.type_name == Some("InnerTextBox") {
        return Some(id);
    }
    n.children.iter().find_map(|&c| find_inner(tree, c))
}

/// The byte index of character `index` in `text` (winit cursor ranges are byte-indexed).
fn byte_at(text: &str, index: usize) -> usize {
    text.char_indices().nth(index).map_or(text.len(), |(b, _)| b)
}

#[test]
fn the_search_box_ime_composition_acts_like_lazers() {
    let root = crate::common::manifest_dir().join("../..");
    let assets = root.join(".assets/lazer");
    let golden_path = root.join("reference/golden/text-box-ime/events/text-box-ime.json");
    if !assets.exists() || !golden_path.exists() {
        skipped!("no .assets/lazer or no text-box-ime golden");
        return;
    }
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).unwrap()).unwrap();
    let script: Value = serde_json::from_str(&std::fs::read_to_string(root.join("tools/lazer-oracle/scripts/text-box-ime.json")).unwrap()).unwrap();
    let times: Vec<f64> = golden["snapshots"].as_array().unwrap().iter().map(|s| s["time"].as_f64().unwrap()).collect();
    // the slice's own script handling takes the keys and clicks; the IME steps are replayed below
    let ime_events: Vec<Value> = script["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| matches!(e["type"].as_str(), Some("ime_composition" | "ime_result")))
        .cloned()
        .collect();
    let mut slice_script = script.clone();
    slice_script["events"] = Value::Array(
        script["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| !matches!(e["type"].as_str(), Some("ime_composition" | "ime_result")))
            .cloned()
            .collect(),
    );

    let mut sets = vec![check::oracle_sets().into_iter().next().expect("the linear set")];
    sets[0].difficulties[0].length_ms = 93_000.0;
    sets[0].difficulties[0].bpm = 152.0;
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: times.clone(), assets, sets, select: Some((0, 0)), script: slice_script };
    let mut slice = SongSelectSlice::new(cfg);
    slice.screen.object_counts = Box::new(|_, _| (111, 133, 1));
    slice.screen.set_global_beatmap(&mut slice.tree, Some((0, 0)));

    let mut ime_done = 0usize;
    let run_until = |slice: &mut SongSelectSlice, ime_done: &mut usize, mut t: f64, to: f64| {
        while t <= to {
            while *ime_done < ime_events.len() && ime_events[*ime_done]["t"].as_f64().unwrap() <= t {
                let e = &ime_events[*ime_done];
                match e["type"].as_str().unwrap() {
                    // a framework composition step as winit reports it: preedit with the IME selection, and an
                    // empty preedit (a cancel) ends the session (`Disabled` flushes the held-back empty preedit)
                    "ime_composition" => {
                        let text = e["text"].as_str().unwrap().to_string();
                        let start = e["sel_start"].as_u64().unwrap_or(0) as usize;
                        let len = e["sel_length"].as_u64().unwrap_or(0) as usize;
                        let cursor = if text.is_empty() {
                            (0, 0)
                        } else {
                            (byte_at(&text, start.min(text.chars().count())), byte_at(&text, (start + len).min(text.chars().count())))
                        };
                        slice.screen.ime(&mut slice.tree, &ImeEvent::Preedit { text, cursor: Some(cursor) });
                        if ime_events[*ime_done]["text"].as_str().unwrap().is_empty() {
                            slice.screen.ime(&mut slice.tree, &ImeEvent::Disabled);
                        }
                    }
                    "ime_result" => {
                        slice.screen.ime(&mut slice.tree, &ImeEvent::Commit(e["text"].as_str().unwrap().to_string()));
                    }
                    other => unreachable!("{other}"),
                }
                *ime_done += 1;
            }
            slice.step(t);
            t += 4.0;
        }
        t
    };

    let mut t = run_until(&mut slice, &mut ime_done, 0.0, 400.0);
    // the box takes the input manager's focus (lazer: `FocusedTextBox`), so a click outside reaches it as a focus loss
    let tcell = find_inner(&slice.tree, slice.tree.root()).expect("the search box");
    let mut props: InputProps = slice.tree.node(tcell).input;
    props.accepts_focus = true;
    slice.tree.set_input(tcell, props);
    assert!(slice.input.change_focus(&mut slice.tree, Some(tcell)), "the search box takes the focus");
    t = run_until(&mut slice, &mut ime_done, t, *times.last().unwrap());
    let ours = slice.document("text-box-ime");

    // (time, text, caret index, selection) the oracle shows after each stage
    type Stage = (f64, String, usize, Option<(usize, usize)>);
    let a998: String = "a".repeat(998);
    let expected: Vec<Stage> = vec![
        (1000.0, String::new(), 0, None),
        (1500.0, "に".into(), 1, None),
        (1900.0, "にほ".into(), 2, None),
        (2300.0, "にほんご".into(), 2, Some((2, 4))),
        (2700.0, "日本語".into(), 3, None),
        (3500.0, String::new(), 0, None),
        (3900.0, "にほん".into(), 3, None),
        (4300.0, "に日本ん".into(), 4, None),
        (4700.0, "に日本ん".into(), 4, None),
        (5700.0, "default".into(), 7, None),
        (6000.0, "default".into(), 0, Some((0, 7))),
        (6400.0, "にほんご".into(), 4, None),
        (6800.0, "にほんご".into(), 4, None),
        (7900.0, "あい".into(), 2, None),
        (8300.0, String::new(), 0, None),
        (8700.0, "にほ".into(), 2, None),
        (9400.0, "にほ".into(), 2, None),
        (9800.0, "にほ".into(), 2, None),
        (10152.0, "に".into(), 1, None),
        (10400.0, "に".into(), 0, Some((0, 1))),
        (11000.0, "にほんご".into(), 4, None),
        (11400.0, "にほんご".into(), 2, None),
        (11752.0, "にんご".into(), 1, None),
        (12700.0, "にほ".into(), 2, None),
        (13300.0, "にほ".into(), 2, None),
        (13800.0, "に".into(), 1, None),
        (15200.0, "にほ".into(), 2, None),
        (16500.0, a998.clone(), 998, None),
        (17200.0, format!("{a998}にほ"), 1000, None),
        (17800.0, format!("{a998}にほ"), 1000, None),
    ];
    let mut report = Vec::new();
    for (g, o) in golden["snapshots"].as_array().unwrap().iter().zip(ours["snapshots"].as_array().unwrap()) {
        let t = g["time"].as_f64().unwrap();
        let (want_text, want_caret, want_chars) = search_box(&g["nodes"]);
        let (got_text, got_caret, got_chars) = search_box(&o["nodes"]);
        if want_text != got_text {
            report.push(format!("t={t}: text {want_text:?} vs {got_text:?}"));
        }
        if want_chars.len() != got_chars.len() {
            report.push(format!("t={t}: {} characters vs {}", want_chars.len(), got_chars.len()));
        }
        for (i, (w, c)) in want_chars.iter().zip(&got_chars).enumerate() {
            if w.0 != c.0 || (w.1 - c.1).abs() > 1.0 || (w.2 - c.2).abs() > 1.0 || (w.3 - c.3).abs() > 0.05 {
                report.push(format!("t={t}: character {i} {:?} vs {:?}", (w.0, w.1, w.2, w.3), (c.0, c.1, c.2, c.3)));
                break;
            }
        }
        let (Some(wc), Some(gc)) = (want_caret, got_caret) else {
            report.push(format!("t={t}: caret missing (golden {want_caret:?}, ours {got_caret:?})"));
            continue;
        };
        if (wc.0 - gc.0).abs() > 1.0 || (wc.1 - gc.1).abs() > 1.0 {
            report.push(format!("t={t}: caret {wc:?} vs {gc:?}"));
        }
        let want_cs = caret_and_selection(wc, &want_chars);
        let got_cs = caret_and_selection(gc, &got_chars);
        if let Some((_, et, ec, es)) = expected.iter().find(|e| e.0 == t)
            && (want_cs != (*ec, *es) || want_text != *et)
        {
            report.push(format!("t={t}: the golden's {want_text:?} {want_cs:?} is not the script's intent ({et:?}, {ec}, {es:?})"));
        }
        if want_cs != got_cs {
            report.push(format!("t={t}: caret/selection {want_cs:?} vs {got_cs:?}"));
        }
    }
    // the search text the filter holds at the end
    let want_final = expected.last().unwrap().1.clone();
    if slice.screen.filter.search_text() != want_final {
        report.push(format!("final search text {:?} vs {:?}", want_final, slice.screen.filter.search_text()));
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
    assert_eq!(want.len(), 39, "the oracle's keyboard samples: {want:?}");
    if want.iter().map(|w| &w.1).ne(got.iter().map(|g| &g.1)) {
        report.push(format!("samples {got:?} vs {want:?}"));
    } else {
        for ((tg, n), (tw, _)) in got.iter().zip(&want) {
            if (tg - tw).abs() > 16 {
                report.push(format!("{n}: at {tg} vs {tw}"));
            }
        }
    }
    let _ = t;
    assert!(report.is_empty(), "{}", report.join("\n"));
}
