//! A plain-text tooltip against lazer's own `OsuTooltipContainer` (oracle command `overlays-tooltip`,
//! `tools/lazer-oracle/OverlaysVolumeCommand.cs`): one 300x200 target at UI (200,150) with the text "Oracle tooltip text",
//! no cursor (as the oracle's mod-select tooltip rig), the pointer resting on it from 8 ms and leaving at 1100 ms.
//!
//! Golden: `reference/golden/overlays/tooltip.json`, made twice with identical output. Compared: the time the tooltip
//! appears (the golden's fade-in alphas at 300/400 ms imply it to within a frame), and the `OsuTooltip` subtree (position
//! next to the pointer, size, background, text) from 600 ms, when the fade-in has settled, through the delayed fade-out.

use crate::common::{python, root};
use osu_lazer::main_menu::events::load_fonts;
use osu_lazer::song_select::host::{scaling_content, set_scaling};
use osu_lazer::tooltip::OsuTooltipContainer;
use osu_ui::*;
use serde_json::{json, Value};
use std::process::Command;

const STEP: f64 = 4.0;
/// the target's centre in window pixels (UI (350,250) at the 1.40625 scale of 1920x1080), as the oracle scripted it
const CENTRE: Vec2 = Vec2 { x: 492.1875, y: 351.5625 };

struct Rig {
    tree: Tree,
    input: InputManager,
    tooltips: OsuTooltipContainer,
    shown_at: Option<f64>,
}

fn rig() -> Option<Rig> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    let mut tree = Tree::new();
    tree.set_fonts(load_fonts(&assets));
    let root_id = tree.root();
    tree.set_size(root_id, v2(1920.0, 1080.0));
    let content = scaling_content(&mut tree, root_id);
    set_scaling(&mut tree, content, v2(1920.0, 1080.0));
    let target = tree.add(content, Kind::Container);
    tree.set_position(target, v2(200.0, 150.0));
    tree.set_size(target, v2(300.0, 200.0));
    tree.set_input(target, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    tree.set_tooltip_text(target, "Oracle tooltip text");
    let tooltips = OsuTooltipContainer::new(&mut tree, content, None);
    Some(Rig { tree, input: InputManager::new(), tooltips, shown_at: None })
}

impl Rig {
    fn frame(&mut self, t: f64, inputs: Vec<Input>) {
        self.tree.set_clock_time(ClockId(0), t);
        self.input.update(&mut self.tree, t, &inputs);
        self.tooltips.update(&mut self.tree, &self.input, t);
        self.tree.update();
        if self.shown_at.is_none() && self.tooltips.displayed().is_some() {
            self.shown_at = Some(t);
        }
    }

    fn dump(&self) -> Vec<Value> {
        let mut lines = Vec::new();
        let node = self.tooltips.current_node();
        osu_ui::dump::dump_node(&self.tree, node, &|id| ("Loaded", self.tree.node(id).is_alive), &mut lines);
        lines.iter().map(|l| serde_json::from_str(l).expect("dump line")).collect()
    }
}

/// The golden's `OsuTooltip` subtree of a snapshot, re-rooted at `0`.
fn tooltip_nodes(snap: &Value) -> Vec<Value> {
    let nodes = snap["nodes"].as_array().expect("nodes");
    let Some(start) = nodes.iter().position(|n| n["type"] == "OsuTooltip") else { return Vec::new() };
    let head = nodes[start]["path"].as_str().expect("path").to_string();
    nodes[start..]
        .iter()
        .take_while(|n| {
            let p = n["path"].as_str().expect("path");
            p == head || p.starts_with(&format!("{head}."))
        })
        .map(|n| {
            let mut n = n.clone();
            n["path"] = Value::String(format!("0{}", &n["path"].as_str().expect("path")[head.len()..]));
            n
        })
        .collect()
}

/// The appear time the golden's fade-in alpha implies: `FadeIn(300, OutQuint)`, so `alpha = 1 - (1 - f)^5` with
/// `f = (t - shown) / 300`.
fn implied_shown(snap: &Value) -> f64 {
    let t = snap["time"].as_f64().expect("time");
    let alpha = tooltip_nodes(snap)[0]["alpha"].as_f64().expect("alpha");
    t - 300.0 * (1.0 - (1.0 - alpha).powf(1.0 / 5.0))
}

#[test]
fn plain_text_tooltip_matches_lazer() {
    let Some(mut rig) = rig() else { return };
    let path = root().join("reference/golden/overlays/tooltip.json");
    if !path.exists() {
        skipped!("{} is missing", path.display());
        return;
    }
    let Some(py) = python() else { panic!("python is missing") };
    let g: Value = serde_json::from_str(&std::fs::read_to_string(&path).expect("golden")).expect("golden json");

    let mut ours_snaps = Vec::new();
    let mut checked = 0;
    let mut t = 0.0;
    for snap in g["snapshots"].as_array().expect("snapshots") {
        let want_time = snap["time"].as_f64().expect("time");
        while t + STEP <= want_time + 1e-9 {
            t += STEP;
            let mut inputs = Vec::new();
            if t == 8.0 {
                inputs.push(Input::MouseMove(CENTRE));
            }
            if t == 1100.0 {
                inputs.push(Input::MouseMove(v2(1500.0, 900.0)));
            }
            rig.frame(t, inputs);
        }
        let nodes = rig.dump();
        ours_snaps.push(json!({ "time": snap["time"], "node_count": nodes.len(), "nodes": nodes }));
        checked += 1;
    }
    assert!(checked >= 10, "checked {checked}");

    // the appear time: implied 240 ms by the golden's alphas at 300 and 400 ms (both fit FadeIn(300, OutQuint) from 240)
    let snaps = g["snapshots"].as_array().expect("snapshots");
    let implied = snaps.iter().filter(|s| matches!(s["time"].as_f64(), Some(300.0) | Some(400.0))).map(implied_shown).collect::<Vec<_>>();
    assert_eq!(implied.len(), 2, "{implied:?}");
    assert!((implied[0] - implied[1]).abs() < 4.0, "golden implies one appear time: {implied:?}");
    let shown = rig.shown_at.expect("our tooltip appeared");
    assert!((shown - implied[0]).abs() <= 8.0, "ours appears at {shown}, lazer at {}", implied[0]);

    // the tree from 600 ms (fade-in settled; at 300/400 the alpha is mid-fade and depends on the exact appear frame)
    let keep = |s: &Value| s["time"].as_f64().is_some_and(|t| t >= 600.0);
    let theirs: Vec<Value> = snaps
        .iter()
        .filter(|s| keep(s))
        .map(|s| json!({ "time": s["time"], "node_count": tooltip_nodes(s).len(), "nodes": tooltip_nodes(s) }))
        .collect();
    let ours: Vec<Value> = ours_snaps.into_iter().filter(|s| keep(s)).collect();
    let out = std::env::temp_dir().join(format!("osu-lazer-tooltip-oracle-{}", std::process::id()));
    std::fs::create_dir_all(&out).expect("temp dir");
    let wrap = |snaps: Vec<Value>| json!({ "schema": 1, "target": "overlays-tooltip", "size": [1920, 1080], "snapshots": snaps });
    let (a, b) = (out.join("golden.json"), out.join("ours.json"));
    std::fs::write(&a, wrap(theirs).to_string()).expect("write golden");
    std::fs::write(&b, wrap(ours).to_string()).expect("write ours");
    let o = Command::new(py)
        .arg("-I")
        .arg(root().join("tools/ui-compare/ui_compare.py"))
        .arg("tree")
        .arg("--show")
        .arg("40")
        .arg(&a)
        .arg(&b)
        .output()
        .expect("python runs");
    let text = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "tooltip tree differs from lazer's (ours kept in {}):\n{text}", out.display());
    let _ = std::fs::remove_dir_all(out);
}
