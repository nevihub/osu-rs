//! The volume overlay and the mouse wheel against lazer's own `VolumeOverlay` (oracle commands `overlays-volume` and
//! `overlays-wheel`, `tools/lazer-oracle/OverlaysVolumeCommand.cs`): the bound volume values, mute and visibility at every
//! sample, and the whole overlay tree.
//!
//! Goldens: `reference/golden/overlays/volume.json` and `wheel.json`, each made twice with identical output. Initial volumes
//! in both: master 0.8, music 0.6, effect 0.4, hitsound 0.2 (the schedule is in the oracle file's header).
//! The wheel golden drives the same `VolumeOverlay.Adjust(IncreaseVolume, delta, precise)` a scroll makes through lazer's
//! `ScrollAdjustsVolume`; ours forwards the scroll through our `ScrollAdjustsVolume` node the same way the app does.
//! The tick sounds of a changing display are not recorded by the oracle command (their pitch is random in lazer), so the
//! samples are not compared; the values, the mute, the visibility and the tree are.

use crate::common::{python, root};
use osu_lazer::main_menu::events::{MainMenuEvent, Outbox};
use osu_lazer::main_menu::misc::add_scroll_adjusts_volume;
use osu_lazer::main_menu::events::load_fonts;
use osu_lazer::song_select::host::{scaling_content, set_scaling};
use osu_lazer::volume::{MeterKind, VolumeAction, VolumeGlyphs, VolumeOverlay};
use osu_ui::*;
use serde_json::{json, Value};
use std::process::Command;

const STEP: f64 = 4.0;

struct Rig {
    tree: Tree,
    input: InputManager,
    ov: VolumeOverlay,
    out: Outbox,
    t: f64,
}

fn rig(with_scroll: bool) -> Option<Rig> {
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
    let mut input = InputManager::new();
    // built 400 ms before the run: in lazer the meters' initial DisplayVolume transform (400 ms OutQuint from load)
    // has completed by the time the oracle's samples start (its load finishes before its clock starts)
    let ov = VolumeOverlay::new(&mut tree, &mut input, content, VolumeGlyphs::load(&assets), [0.8, 0.6, 0.4, 0.2], -400.0);
    let out = Outbox::default();
    if with_scroll {
        add_scroll_adjusts_volume(&mut tree, &mut input, content, &out);
    }
    Some(Rig { tree, input, ov, out, t: -400.0 })
}

impl Rig {
    /// One 4 ms frame: the pointer/scrolls of `inputs`, then the scroll node's AdjustVolume forwarded to the overlay
    /// (as the app does), then the overlay's own update.
    fn frame(&mut self, inputs: Vec<Input>) {
        self.t += STEP;
        self.tree.set_clock_time(ClockId(0), self.t);
        self.input.update(&mut self.tree, self.t, &inputs);
        let events: Vec<MainMenuEvent> = self.out.take();
        for e in events {
            if let MainMenuEvent::AdjustVolume { delta, precise } = e {
                self.ov.adjust(VolumeAction::IncreaseVolume, f64::from(delta), precise, self.t);
            }
        }
        self.ov.update(&mut self.tree, &mut self.input, self.t);
        self.tree.update();
        let _ = self.ov.take_events();
    }

    fn probe(&self) -> Value {
        json!({
            "master": self.ov.value(MeterKind::Master),
            "music": self.ov.value(MeterKind::Music),
            "effect": self.ov.value(MeterKind::Effect),
            "hitsound": self.ov.value(MeterKind::Hitsound),
            "muted": self.ov.is_muted(),
            "visible": self.ov.is_visible(),
        })
    }

    fn dump(&self) -> Vec<Value> {
        let mut lines = Vec::new();
        osu_ui::dump::dump_node(&self.tree, self.ov.root(), &|id| ("Loaded", self.tree.node(id).is_alive), &mut lines);
        lines.iter().map(|l| serde_json::from_str(l).expect("dump line")).collect()
    }
}

/// Runs `rig` over the golden's samples: `at` gives the oracle action/inputs of a time, applied in that time's frame
/// (the oracle fires them in its Update of that frame, before the subtree updates).
fn check(name: &str, with_scroll: bool, at: impl Fn(f64) -> (Vec<Input>, Option<(VolumeAction, f64, bool)>)) {
    let Some(mut rig) = rig(with_scroll) else { return };
    let path = root().join(format!("reference/golden/overlays/{name}.json"));
    if !path.exists() {
        skipped!("{} is missing", path.display());
        return;
    }
    let Some(py) = python() else { panic!("python is missing") };
    let g: Value = serde_json::from_str(&std::fs::read_to_string(&path).expect("golden")).expect("golden json");

    let mut ours_snaps = Vec::new();
    let mut checked = 0;
    for snap in g["snapshots"].as_array().expect("snapshots") {
        let want_time = snap["time"].as_f64().expect("time");
        while rig.t + STEP <= want_time + 1e-9 {
            let t = rig.t + STEP;
            let (mut inputs, action) = at(t);
            if t == STEP - 400.0 {
                inputs.insert(0, Input::MouseMove(v2(1700.0, 100.0)));
            }
            if let Some((a, amount, precise)) = action {
                // fired before the frame's update, as the oracle's Update does
                rig.ov.adjust(a, amount, precise, t);
            }
            rig.frame(inputs);
        }
        let ours = rig.probe();
        let theirs = &snap["probe"];
        for k in ["master", "music", "effect", "hitsound"] {
            let (a, b) = (ours[k].as_f64().expect("ours"), theirs[k].as_f64().expect("theirs"));
            assert!((a - b).abs() < 1e-9, "{name} t={want_time}: {k} ours {a} vs lazer {b}");
        }
        assert_eq!(ours["muted"], theirs["muted"], "{name} t={want_time}: muted");
        assert_eq!(ours["visible"], theirs["visible"], "{name} t={want_time}: visible (ours {ours}, theirs {theirs})");
        ours_snaps.push(json!({ "time": snap["time"], "node_count": rig.dump().len(), "nodes": rig.dump() }));
        checked += 1;
    }
    assert!(checked >= 10, "checked {checked}");

    let out = std::env::temp_dir().join(format!("osu-lazer-overlays-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&out).expect("temp dir");
    let wrap = |snaps: Vec<Value>| json!({ "schema": 1, "target": format!("overlays-{name}"), "size": [1920, 1080], "snapshots": snaps });
    let a = out.join("golden.json");
    let b = out.join("ours.json");
    // Three boxes inside the meters' BufferedContainers are still `Ready` in lazer at dump time (the framework's blur copy
    // loads on first draw); our tree has them Loaded. Only that state is normalised; everything else is compared as-is.
    // The tree is compared from 200 ms: at 0 and 100 ms lazer has the meters' sizes with the flow not yet laid out
    // (every meter at one y, an artifact of its load finishing just before the samples), where ours has not laid out
    // the hidden overlay at all yet; by 200 ms both are laid out identically. The probe above covers 0 and 100 ms.
    let golden_snaps: Vec<Value> = g["snapshots"].as_array().expect("snapshots").iter().filter(|s| s["time"].as_f64().is_some_and(|t| t >= 200.0)).cloned().collect();
    let ours_snaps: Vec<Value> = ours_snaps.into_iter().filter(|s| s["time"].as_f64().is_some_and(|t| t >= 200.0)).collect();
    let mut golden_snaps = golden_snaps;
    for s in golden_snaps.iter_mut() {
        for n in s["nodes"].as_array_mut().expect("nodes").iter_mut() {
            if n["load_state"] == "Ready" {
                n["load_state"] = Value::String("Loaded".into());
            }
        }
    }
    std::fs::write(&a, wrap(golden_snaps).to_string()).expect("write golden");
    std::fs::write(&b, wrap(ours_snaps).to_string()).expect("write ours");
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
    assert!(o.status.success(), "{name}: tree differs from lazer's (ours kept in {}):\n{text}", out.display());
    let _ = std::fs::remove_dir_all(out);
}

/// PROVEN against the oracle (`overlays-volume`): show on the first key, adjust the selected meter with acceleration,
/// next/previous meter, mute toggle, and the pop-out 1000 ms after the last change (with the 100 ms fade in the tree).
#[test]
fn volume_overlay_matches_lazer() {
    use VolumeAction::*;
    check("volume", false, |t| match t as i64 {
        100 => (vec![], Some((IncreaseVolume, 1.0, false))),
        200 => (vec![], Some((IncreaseVolume, 1.0, false))),
        400 => (vec![], Some((NextVolumeMeter, 1.0, false))),
        500 => (vec![], Some((DecreaseVolume, 1.0, false))),
        520 => (vec![], Some((DecreaseVolume, 1.0, false))),
        700 => (vec![], Some((PreviousVolumeMeter, 1.0, false))),
        800 => (vec![], Some((IncreaseVolume, 1.0, false))),
        1000 => (vec![], Some((ToggleMute, 1.0, false))),
        1200 => (vec![], Some((ToggleMute, 1.0, false))),
        _ => (vec![], None),
    });
}

/// PROVEN against the oracle (`overlays-wheel`): a wheel scroll through `ScrollAdjustsVolume` shows the overlay on the
/// first notch (no value change), then adjusts the master meter by a hundredth a notch (with acceleration), a precise
/// pair of half-notches collects into one hundredth, and it pops out 1000 ms after the last scroll.
#[test]
fn mouse_wheel_volume_matches_lazer() {
    let scroll = |dy: f32, precise: bool| vec![Input::Scroll { delta: v2(0.0, dy), precise }];
    check("wheel", true, |t| match t as i64 {
        100 => (scroll(1.0, false), None),
        200 => (scroll(1.0, false), None),
        500 => (scroll(-1.0, false), None),
        900 => (scroll(0.5, true), None),
        1000 => (scroll(0.5, true), None),
        _ => (vec![], None),
    });
}
