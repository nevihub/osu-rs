//! The footer random button's Shift "Rewind" text and the mod display's contracted hover
//! against the oracle's `ui-tree song-select-footer` dump with the script
//! `tools/lazer-oracle/scripts/song-select-footer-random.json` (mods HD+DT; two fresh runs
//! identical apart from `wall_ms` / `host_time`): hold Shift, click (a falling "Rewind" copy
//! fades over 500 ms), release Shift, hover the mod display.
//!
//! The oracle drives the events through its scripted input; this test drives the same footer
//! through the slice's own calls at the same stepped times (`flash_random_text` is what the
//! host calls on a Shift key event, `rewind_action` what a rewind click calls), then compares
//! the "Random"/"Rewind" texts (alpha and quad) and the mod display's quad per snapshot.

use crate::common::root;
use osu_lazer::song_select::footer_slice::{FooterSlice, SliceConfig, ORACLE_MAP};
use osu_ui::{v2, Input};
use serde_json::Value;

const TIMES: [f64; 8] = [0.0, 1200.0, 1700.0, 2100.0, 2300.0, 2600.0, 3200.0, 4000.0];

/// `(text, own alpha, quad top, quad bottom)` of every Random/Rewind text under the random
/// button, in dump order.
fn random_texts(nodes: &[Value]) -> Vec<(String, f64, f64, f64)> {
    let Some(button) = nodes.iter().find(|n| n["type"] == "FooterButtonRandom") else { return Vec::new() };
    let path = button["path"].as_str().expect("path");
    nodes
        .iter()
        .filter(|n| n["path"].as_str().is_some_and(|p| p.starts_with(&format!("{path}."))) && matches!(n["text"].as_str(), Some("Random" | "Rewind")))
        .map(|n| (n["text"].as_str().expect("text").to_string(), n["alpha"].as_f64().expect("alpha"), n["quad"][1].as_f64().expect("top"), n["quad"][5].as_f64().expect("bottom")))
        .collect()
}

/// The mod display's quad and draw size.
fn mod_display(nodes: &[Value]) -> ([f64; 8], [f64; 2]) {
    let n = nodes.iter().find(|n| n["type"] == "ModDisplay").expect("mod display");
    let quad: [f64; 8] = std::array::from_fn(|i| n["quad"][i].as_f64().expect("quad"));
    let size: [f64; 2] = std::array::from_fn(|i| n["draw_size"][i].as_f64().expect("size"));
    (quad, size)
}

fn doc_nodes(doc: &Value, time: f64) -> Vec<Value> {
    doc["snapshots"].as_array().expect("snapshots").iter().find(|s| s["time"].as_f64() == Some(time)).unwrap_or_else(|| panic!("no snapshot {time}"))["nodes"].as_array().expect("nodes").clone()
}

#[test]
fn shift_rewind_text_and_contracted_mod_display_match_the_oracle() {
    let golden_path = root().join("reference/golden/song-select-footer-random/footer-random.json");
    let assets = root().join(".assets/lazer");
    if !golden_path.exists() || !assets.exists() {
        skipped!("{} or .assets/lazer is missing", golden_path.display());
        return;
    }
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).expect("golden")).expect("golden json");
    let _guard = crate::common::pixel_lock();
    let mut s = FooterSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: TIMES.to_vec(), assets, mods: "HD+DT".to_string(), map: ORACLE_MAP });
    let mut t = 0.0;
    while t <= 4000.0 {
        match t as i64 {
            1500 => s.footer.flash_random_text(&mut s.tree, true),
            2000 => s.footer.rewind_action(&mut s.tree),
            3000 => s.footer.flash_random_text(&mut s.tree, false),
            3500 => {
                // hover the mod display: the centre of its quad
                let nodes: Vec<Value> = s.dump().iter().map(|l| serde_json::from_str(l).expect("dump line")).collect();
                let (q, _) = mod_display(&nodes);
                s.input.update(&mut s.tree, t, &[Input::MouseMove(v2(((q[0] + q[4]) / 2.0) as f32, ((q[1] + q[5]) / 2.0) as f32))]);
            }
            _ => {}
        }
        s.step(t);
        t += osu_lazer::song_select::footer_slice::STEP_MS;
    }
    assert_eq!(s.snapshots.len(), TIMES.len(), "every snapshot taken");

    // the random button's texts, frame by frame (t=0 is the footer's slide-in first frame,
    // not compared, as in `song_select_footer.rs`)
    for (snap, gt) in s.snapshots.iter().zip(TIMES) {
        if gt == 0.0 {
            continue;
        }
        let ours: Vec<Value> = snap.lines.iter().map(|l| serde_json::from_str(l).expect("dump line")).collect();
        let (want, got) = (random_texts(&doc_nodes(&golden, gt)), random_texts(&ours));
        assert_eq!(got.len(), want.len(), "t={gt}: text count {got:?} vs {want:?}");
        for (g, o) in want.iter().zip(&got) {
            assert_eq!(o.0, g.0, "t={gt}");
            assert!((o.1 - g.1).abs() < 0.01, "t={gt} {}: alpha {} vs oracle {}", o.0, o.1, g.1);
            assert!((o.2 - g.2).abs() < 1.0 && (o.3 - g.3).abs() < 1.0, "t={gt} {}: quad y {}..{} vs oracle {}..{}", o.0, o.2, o.3, g.2, g.3);
        }
    }

    // the mod display does not expand on hover: same quad and size at 1200 (before) and 4000 (hovered)
    let at = |time: f64| {
        let snap = s.snapshots.iter().find(|s| s.time == time).unwrap_or_else(|| panic!("no ours snapshot {time}"));
        let nodes: Vec<Value> = snap.lines.iter().map(|l| serde_json::from_str(l).expect("dump line")).collect();
        mod_display(&nodes)
    };
    let (g_before, g_size) = mod_display(&doc_nodes(&golden, 1200.0));
    let (g_after, _) = mod_display(&doc_nodes(&golden, 4000.0));
    assert_eq!(g_after, g_before, "oracle: hovering the mod display changes nothing");
    for (time, gq) in [(1200.0, g_before), (4000.0, g_after)] {
        let (oq, osize) = at(time);
        for k in 0..8 {
            assert!((oq[k] - gq[k]).abs() < 1.0, "t={time} quad[{k}]: {} vs oracle {}", oq[k], gq[k]);
        }
        for k in 0..2 {
            assert!((osize[k] - g_size[k]).abs() < 1.0, "t={time} draw_size[{k}]: {} vs oracle {}", osize[k], g_size[k]);
        }
    }
}
