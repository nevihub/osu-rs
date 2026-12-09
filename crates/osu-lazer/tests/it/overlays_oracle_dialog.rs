//! The dialog overlay against lazer's own `DialogOverlay` (oracle target `dialog`, `ConfirmExitDialog` pushed at t=0):
//! the whole tree at 6 times and the samples at their times, for a hovered-and-clicked Ok button and for Escape.
//!
//! Goldens: `reference/golden/dialog-events/click.json` and `escape.json`, made by
//! `ui-tree dialog --size 1280x720 --times 0,300,800,1600,2400,3000 --script tools/lazer-oracle/scripts/dialog-{click,escape}.json`,
//! each twice with identical output but `wall_ms`/`host_time`. The click script's `move` is resolved through the golden's own
//! trace (the pointer position lazer was given), so our slice is fed the same positions.
//!
//! Found by these goldens: hovering the Ok button plays `UI/default-hover`, not `UI/dialog-ok-hover` (lazer has no such file in
//! its resources and `HoverSounds` falls back; `hover.rs` now does too). The oracle trace's two `UI/cursor-tap` samples at the
//! click come from the cursor container of the oracle's game, which this slice has no equivalent of, so they are left out.
//!
//! Pinned difference (docs/DECISIONS.md, 2026-12-09): keys never press a dangerous dialog button. Lazer would press it at once
//! on Enter, Space or 1-9 (`PopupDialog.OnKeyDown`, `DialogOverlay.OnPressed`); here only the mouse hold deletes. The last test
//! pins that difference against our own deletion dialog (the oracle has no deletion-dialog target).

use crate::common::{python, root};
use osu_lazer::dialog_slice::{Answer, DialogSlice, SliceConfig};
use osu_ui::icons::IconStore;
use osu_ui::{Input, Key, MouseButton};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;

const W: u32 = 1280;
const H: u32 = 720;
const TIMES: [f64; 6] = [0.0, 300.0, 800.0, 1600.0, 2400.0, 3000.0];

fn assets() -> Option<PathBuf> {
    let a = root().join(".assets/lazer");
    if !a.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        None
    } else {
        Some(a)
    }
}

/// The golden dump (`reference/golden/dialog-events/<name>.json`) or `None` (skipped).
fn golden(name: &str) -> Option<Value> {
    let p = root().join(format!("reference/golden/dialog-events/{name}.json"));
    if !p.exists() {
        skipped!("{} is missing", p.display());
        return None;
    }
    Some(serde_json::from_str(&std::fs::read_to_string(p).expect("golden")).expect("golden json"))
}

/// The input script our slice can eat, rebuilt from the golden's trace: a `move` at the position the trace resolved, a
/// `click` or `key` as scripted.
fn slice_script(g: &Value) -> Value {
    let mut events = Vec::new();
    for e in g["script"].as_array().expect("script") {
        let t = e["t"].as_f64().expect("t");
        match e["type"].as_str().expect("type") {
            "move" => {
                let input = g["trace"]
                    .as_array()
                    .expect("trace")
                    .iter()
                    .find(|x| x["kind"] == "input" && x["input"] == "move" && x["t"].as_f64() == Some(t))
                    .expect("the resolved move in the trace");
                events.push(json!({ "t": t, "type": "move", "x": input["x"], "y": input["y"] }));
            }
            "click" | "mouse_down" | "mouse_up" => events.push(json!({ "t": t, "type": e["type"], "button": e["button"] })),
            "key" => events.push(json!({ "t": t, "type": "key", "key": e["key"] })),
            other => panic!("script event {other}"),
        }
    }
    json!({ "events": events })
}

fn run_slice(g: &Value, assets: &Path) -> DialogSlice {
    let icon = IconStore::load(assets).expect("icon fonts").solid('\u{f071}');
    let mut s = DialogSlice::new(SliceConfig {
        width: W,
        height: H,
        snapshot_times: TIMES.to_vec(),
        assets: assets.to_path_buf(),
        script: slice_script(g),
        push_at: Some(0.0),
    });
    s.run(TIMES[TIMES.len() - 1], icon);
    s
}

/// The samples lazer played (`trace` `sample` entries, without the oracle cursor container's taps) as `(time, name)`.
fn golden_samples(g: &Value) -> Vec<(f64, String)> {
    g["trace"]
        .as_array()
        .expect("trace")
        .iter()
        .filter(|e| e["kind"] == "sample" && e["name"].as_str() != Some("UI/cursor-tap"))
        .map(|e| (e["t"].as_f64().expect("t"), e["name"].as_str().expect("name").to_string()))
        .collect()
}

fn check(name: &str, want_answer: Answer) {
    let Some(assets) = assets() else { return };
    let Some(g) = golden(name) else { return };
    let Some(py) = python() else { panic!("python is missing") };
    let s = run_slice(&g, &assets);

    // the answer: the oracle's callbacks are no-ops, so it is read from its trace instead: the clicked button's select
    // sample (click) or the `click` event on the cancel button that PopOut's TriggerClick raises (escape).
    assert_eq!(
        s.answers.borrow().iter().map(|a| a.1).collect::<Vec<_>>(),
        vec![want_answer],
        "{name}: answers {:?}",
        s.answers.borrow()
    );

    // the samples at their times (names from the golden trace; the slice records the same clock)
    let theirs = golden_samples(&g);
    let ours: Vec<(f64, String)> = s.samples.iter().filter(|(_, n)| n != "UI/cursor-tap").cloned().collect();
    assert_eq!(ours.len(), theirs.len(), "{name}: ours {ours:?} vs theirs {theirs:?}");
    for ((ot, on), (tt, tn)) in ours.iter().zip(&theirs) {
        assert_eq!(on, tn, "{name}: sample name ours {ours:?} vs theirs {theirs:?}");
        assert!((ot - tt).abs() <= 4.0, "{name}: {tn} at {ot} vs {tt}");
    }

    // the tree at the golden's times from 300 ms on: at t=0 lazer's snapshot is the push frame, before the dialog's text
    // flows have laid out (their heights are 0 and 10 px there, ours are laid out at once); from 300 ms the trees agree
    // node by node. (The same one-update layout lag as the mod select footer tooltip's creation frame.)
    let out = std::env::temp_dir().join(format!("osu-lazer-dialog-oracle-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&out).expect("temp dir");
    let ours_path = out.join("ours.json");
    let mut ours_doc = s.document("dialog");
    ours_doc["snapshots"] = Value::Array(
        ours_doc["snapshots"].as_array().expect("snapshots").iter().filter(|x| x["time"].as_f64().is_some_and(|t| t >= 300.0)).cloned().collect(),
    );
    std::fs::write(&ours_path, ours_doc.to_string()).expect("write ours");
    let golden_path = out.join("golden.json");
    let mut golden_doc = g.clone();
    golden_doc["snapshots"] = Value::Array(
        golden_doc["snapshots"].as_array().expect("snapshots").iter().filter(|x| x["time"].as_f64().is_some_and(|t| t >= 300.0)).cloned().collect(),
    );
    std::fs::write(&golden_path, golden_doc.to_string()).expect("write golden");
    let o = Command::new(py)
        .arg("-I")
        .arg(root().join("tools/ui-compare/ui_compare.py"))
        .arg("tree")
        .arg("--show")
        .arg("40")
        .arg(&golden_path)
        .arg(&ours_path)
        .output()
        .expect("python runs");
    let text = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "{name}: tree differs from lazer's (ours kept in {}):\n{text}", out.display());
    let _ = std::fs::remove_dir_all(out);
}

/// PROVEN against the oracle: hover + click the Ok button (pop-in, the default hover fallback, the ok select, pop-out, the
/// fade-out tree). Planted fault that fails it: playing `UI/dialog-ok-hover` (the pre-fix hover) differs in the sample list.
#[test]
fn dialog_click_matches_lazer() {
    check("click", Answer::Confirmed);
}

/// PROVEN against the oracle: `ORACLE_DIALOG=clear-scores` pushes a `BeatmapClearScoresDialog` over a fixed beatmap
/// (golden `dialog-events/clear-scores.json`, `ui-tree dialog --size 1280x720 --times 0,300,800,1100,1600,2400
/// --script tools/lazer-oracle/scripts/dialog-clear.json`, two identical runs but `wall_ms`/`host_time`): hover the
/// dangerous button, hold it 250 ms (the progress bar rises, ticks play) and release (abort: the progress holds, then
/// falls). No button is confirmed, so no answer is recorded. The tree from 300 ms and the samples are compared as above.
#[test]
fn clear_scores_dialog_matches_lazer() {
    let Some(assets) = assets() else { return };
    let Some(g) = golden("clear-scores") else { return };
    let Some(py) = python() else { panic!("python is missing") };
    let times: Vec<f64> = g["snapshots"].as_array().expect("snapshots").iter().map(|s| s["time"].as_f64().expect("time")).collect();
    let icon = IconStore::load(&assets).expect("icon fonts").solid('\u{f1f8}');
    let mut s = DialogSlice::new(SliceConfig { width: W, height: H, snapshot_times: times.clone(), assets, script: slice_script(&g), push_at: None });
    s.step(0.0, None);
    s.push_clear_scores(icon.clone());
    let mut t = 0.0;
    while t < *times.last().unwrap() {
        t += 4.0;
        s.step(t, icon.clone());
    }
    assert!(s.answers.borrow().is_empty(), "the aborted hold confirms nothing: {:?}", s.answers.borrow());

    let theirs = golden_samples(&g);
    let ours: Vec<(f64, String)> = s.samples.iter().filter(|(_, n)| n != "UI/cursor-tap").cloned().collect();
    assert_eq!(ours.len(), theirs.len(), "clear-scores: ours {ours:?} vs theirs {theirs:?}");
    for ((ot, on), (tt, tn)) in ours.iter().zip(&theirs) {
        assert_eq!(on, tn, "clear-scores: sample name ours {ours:?} vs theirs {theirs:?}");
        assert!((ot - tt).abs() <= 4.0, "clear-scores: {tn} at {ot} vs {tt}");
    }

    let out = std::env::temp_dir().join(format!("osu-lazer-dialog-clear-oracle-{}", std::process::id()));
    std::fs::create_dir_all(&out).expect("temp dir");
    let ours_path = out.join("ours.json");
    let mut ours_doc = s.document("dialog");
    ours_doc["snapshots"] = Value::Array(ours_doc["snapshots"].as_array().expect("snapshots").iter().filter(|x| x["time"].as_f64().is_some_and(|t| t >= 300.0)).cloned().collect());
    std::fs::write(&ours_path, ours_doc.to_string()).expect("write ours");
    let golden_path = out.join("golden.json");
    let mut golden_doc = g.clone();
    golden_doc["snapshots"] = Value::Array(golden_doc["snapshots"].as_array().expect("snapshots").iter().filter(|x| x["time"].as_f64().is_some_and(|t| t >= 300.0)).cloned().collect());
    std::fs::write(&golden_path, golden_doc.to_string()).expect("write golden");
    let o = Command::new(py).arg("-I").arg(root().join("tools/ui-compare/ui_compare.py")).arg("tree").arg("--show").arg("40").arg(&golden_path).arg(&ours_path).output().expect("python runs");
    let text = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "clear-scores: tree differs from lazer's (ours kept in {}):\n{text}", out.display());
    let _ = std::fs::remove_dir_all(out);
}

/// PROVEN against the oracle: Escape hides the overlay and presses the last (Cancel) button with no select sample.
#[test]
fn dialog_escape_matches_lazer() {
    check("escape", Answer::Cancelled);
}

/// The pinned difference (user decision 2026-12-09): on the deletion dialog, Enter, Space and 1 never press the dangerous
/// button (lazer would at once); only the 500 ms mouse hold deletes.
#[test]
fn keys_never_press_the_dangerous_button() {
    let Some(assets) = assets() else { return };
    let mut s = DialogSlice::new(SliceConfig {
        width: W,
        height: H,
        snapshot_times: vec![],
        assets,
        script: json!({ "events": [] }),
        push_at: None,
    });
    s.step(0.0, None);
    s.push_local_score_delete();
    let mut t = 0.0;
    let run_to = |s: &mut DialogSlice, t: &mut f64, end: f64| {
        while *t < end {
            *t += 4.0;
            s.step(*t, None);
        }
    };
    run_to(&mut s, &mut t, 1000.0);
    for key in ["Enter", "Space", "Number1"] {
        s.extra_inputs.push(Input::Key(Key::parse(key), true));
        s.extra_inputs.push(Input::Key(Key::parse(key), false));
        s.step(t + 4.0, None);
        t += 4.0;
        let until = t + 100.0;
        run_to(&mut s, &mut t, until);
        assert!(s.answers.borrow().is_empty(), "{key} must not press the dangerous button (pinned difference)");
        assert!(s.overlay.is_visible(), "{key} leaves the dialog up");
    }
    // the mouse hold still deletes, 500 ms after the press
    let b = s.overlay.current_dialog().unwrap().buttons()[0].node();
    let size = s.tree.node(b).size;
    let p = s.tree.to_screen_space(b, osu_ui::v2(size.x / 2.0, size.y / 2.0));
    s.extra_inputs.push(Input::MouseMove(p));
    s.extra_inputs.push(Input::MouseButton(MouseButton::Left, true));
    s.step(t + 4.0, None);
    t += 4.0;
    let down = t;
    run_to(&mut s, &mut t, down + 700.0);
    let answers = s.answers.borrow().clone();
    assert_eq!(answers.len(), 1, "the hold deletes once: {answers:?}");
    assert!((answers[0].0 - down - 500.0).abs() < 20.0, "hold confirm at {} after the press", answers[0].0 - down);
}
