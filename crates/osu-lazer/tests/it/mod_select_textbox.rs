//! The text editing of the mod search box (framework `TextBox`) against the oracle's
//! `reference/golden/mod-select-textbox/textbox.json` (`tools/lazer-oracle/scripts/mod-select-textbox.json`, run twice, identical): typed text,
//! caret keys, shift selection, Home and End, Ctrl word jumps, Ctrl+A / C / V / X, Delete and BackSpace; the nodes of the search box (text,
//! caret and selection positions) at every snapshot, and the samples of the keys.

use crate::common::root;
use osu_lazer::mod_select::slice::{ModSelectSlice, SliceConfig, ORACLE_MAP};
use std::collections::HashMap;

const TIMES: [f64; 17] = [3300.0, 3800.0, 4300.0, 4700.0, 5300.0, 5800.0, 6300.0, 7300.0, 7800.0, 8300.0, 9300.0, 9800.0, 10300.0, 11300.0, 11800.0, 12300.0, 13000.0];
const SEARCH_BOX: &str = "0.0.0.1.0.0.0.0.1.0.1.0.0";

fn f(v: &serde_json::Value) -> Vec<f64> {
    v.as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect()).unwrap_or_default()
}

fn near(a: &[f64], b: &[f64], tol: f64) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() <= tol)
}

#[test]
fn text_editing_matches_the_oracle() {
    let golden = root().join("reference/golden/mod-select-textbox/textbox.json");
    let script_file = root().join("tools/lazer-oracle/scripts/mod-select-textbox.json");
    let assets = root().join(".assets/lazer");
    let (Ok(g), Ok(sc)) = (std::fs::read_to_string(&golden), std::fs::read_to_string(&script_file)) else {
        skipped!("no golden or script");
        return;
    };
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return;
    }
    let g: serde_json::Value = serde_json::from_str(&g).expect("golden json");
    let script: serde_json::Value = serde_json::from_str(&sc).expect("script json");
    let _lock = crate::common::pixel_lock();
    osu_lazer::clipboard::set_clipboard_text("");
    let mut s = ModSelectSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: TIMES.to_vec(), assets, script, map: ORACLE_MAP });
    let mut got_samples: Vec<String> = Vec::new();
    let mut n = 0i64;
    while n as f64 * osu_lazer::mod_select::slice::STEP_MS <= 13100.0 {
        s.step(n as f64 * osu_lazer::mod_select::slice::STEP_MS);
        for p in s.pending.0.drain(..) {
            got_samples.push(p.event);
        }
        n += 1;
    }
    let ours = s.document("mod-select");
    let mut problems: Vec<String> = Vec::new();
    for (want, got) in g["snapshots"].as_array().expect("snapshots").iter().zip(ours["snapshots"].as_array().expect("snapshots")) {
        let t = want["time"].as_f64().expect("time");
        let (wn, gn) = (want["nodes"].as_array().expect("nodes"), got["nodes"].as_array().expect("nodes"));
        let by_path: HashMap<&str, &serde_json::Value> = gn.iter().map(|n| (n["path"].as_str().expect("path"), n)).collect();
        for w in wn {
            let path = w["path"].as_str().expect("path");
            if !path.starts_with(SEARCH_BOX) {
                continue;
            }
            let ty = w["type"].as_str().expect("type");
            let label = format!("t={t}: {ty} {path}");
            let Some(o) = by_path.get(path) else {
                problems.push(format!("{label} missing"));
                continue;
            };
            if w["present"] != o["present"] {
                problems.push(format!("{label}: present {} vs {}", w["present"], o["present"]));
                continue;
            }
            if w["present"] == false {
                continue;
            }
            for field in ["position", "size", "draw_size"] {
                if !near(&f(&w[field]), &f(&o[field]), 0.6) {
                    problems.push(format!("{label}: {field} {} vs {}", w[field], o[field]));
                }
            }
            // the caret's beat is the oracle's own grid
            if ty != "CaretBeatSyncedContainer" && (w["alpha"].as_f64().unwrap_or(0.0) - o["alpha"].as_f64().unwrap_or(0.0)).abs() > 0.02 {
                problems.push(format!("{label}: alpha {} vs {}", w["alpha"], o["alpha"]));
            }
            if w["text"] != o["text"] {
                problems.push(format!("{label}: text {} vs {}", w["text"], o["text"]));
            }
        }
    }
    assert!(problems.is_empty(), "{} differences:\n{}", problems.len(), problems.iter().take(40).cloned().collect::<Vec<_>>().join("\n"));
    // the samples of the keys, in order (a character's `key-press-N` is compared without its number: it is picked at random)
    let want: Vec<String> = g["trace"].as_array().expect("trace").iter().filter(|e| e["kind"] == "sample").filter_map(|e| e["name"].as_str()).filter(|n| n.starts_with("Keyboard/")).map(str::to_string).collect();
    let got: Vec<String> = got_samples.into_iter().filter(|n| n.starts_with("Keyboard/")).collect();
    let kinds = |v: Vec<String>| v.into_iter().map(|n| n.trim_end_matches(|c: char| c.is_ascii_digit()).to_string()).collect::<Vec<_>>();
    assert_eq!(kinds(got), kinds(want));
}
