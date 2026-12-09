//! The HUD's hold-for-menu button against lazer's own `HoldForMenuButton`: its tree (positions, sizes, alpha, text, order; `ui_compare.py tree`)
//! and the fill of its progress ring (pixels) over a pointer approach, a hover, a hold and the confirm animation.
//!
//! Golden: `reference/golden/hold-button/hold.json` and `hold.t<time>.png`, `script.json` next to them (two oracle runs agreed on the button's subtree
//! and on every pixel; the gameplay clock after the pause is not repeatable and is not used):
//!
//! ```text
//! export DOTNET_ROOT=<repo>/.tools/dotnet
//! lazer-oracle ui-tree player --only-present --pixels --map reference/maps/linear.osu --skin argon --size 1280x720 --hold-button \
//!   --times 1900,2000,2200,2400,2600,2800,2820,2840,2860,2880,2900,2940,2980,3000,3020,3052,3100,3200,3300 \
//!   --script reference/golden/hold-button/script.json -o reference/golden/hold-button/hold.json
//! ```
//!
//! The script moves the pointer towards the button (t 1950, 2100, 2300: `AlwaysShowHoldForMenuButton` is on, so the button fades in by the
//! pointer's distance and shows its text on hover) and presses at 2800; `UIHoldActivationDelay` is 200 ms, so the hold completes at 3000 and
//! `HoldButton.Confirm` plays. The host's part is simulated here as the app does it: the progress of `HoldToConfirmContainer.BeginConfirm`
//! (`Easing.Out` over the delay), one `confirm` frame when it completes. The oracle's HUD sits in the game's 0.9375 scale at 1280x720.

use osu_lazer::hud::hold::{HoldForMenuButton, HoldFrame};
use osu_render::{RenderConfig, Renderer, Scene};
use osu_ui::*;
use serde_json::Value;
use std::process::Command;
use std::time::{Duration, Instant};

use crate::common::{python, root};

const W: f32 = 1280.0;
const H: f32 = 720.0;
/// `DrawSizePreservingFillContainer` of the game at 1280x720 (target 1024 x 768, `Minimum`)
const SCALE: f32 = 0.9375;
/// the pointer's moves in the script: (time, x, y)
const MOVES: [(f64, f32, f32); 3] = [(1950.0, 1100.0, 569.0), (2100.0, 1180.0, 569.0), (2300.0, 1233.0, 569.0)];
const PRESS_AT: f64 = 2800.0;
const HOLD_MS: f64 = 200.0;
const STEP_MS: f64 = 4.0;

fn dir() -> std::path::PathBuf {
    root().join("reference/golden/hold-button")
}

struct Rig {
    tree: Tree,
    hold: HoldForMenuButton,
    t0: Instant,
    /// the host's state: the pointer, and whether the confirm was raised
    confirmed: Option<f64>,
    time: f64,
    /// the game's scaled content, whose alpha the pause fades
    content: NodeId,
    /// the host time a pause overlay starts to take the pointer, if any
    block_at: f64,
    press_at: f64,
    /// `OsuSetting.UIHoldActivationDelay`
    hold_ms: f64,
    /// `OsuSetting.AlwaysShowHoldForMenuButton`
    always_show: bool,
    /// whether the press at `press_at` landed on the button
    pressed: Option<bool>,
}

impl Rig {
    fn new() -> Rig {
        Rig::with_always_show(true)
    }

    fn with_always_show(always_show: bool) -> Rig {
        let mut tree = Tree::new();
        tree.set_fonts(osu_lazer::results::slice::load_results_fonts(&root().join(".assets/lazer")));
        let root_id = tree.root();
        tree.set_size(root_id, v2(W, H));
        // the game's scaled content: 1024 x 768 units over the window
        let content = tree.add(root_id, Kind::Container);
        tree.set_size(content, v2(W / SCALE, H / SCALE));
        tree.set_scale(content, v2(SCALE, SCALE));
        // the HUD's bottom right elements: the button's right edge 1345.33 and bottom edge 637 units from the content's corner (the oracle's quad
        // of the HoldForMenuButton ends at 1261.25, 597.19 px)
        let flow = tree.add(content, Kind::FillFlow);
        tree.set_anchor(flow, Anchor::TOP_LEFT);
        tree.set_origin(flow, Anchor::BOTTOM_RIGHT);
        tree.set_position(flow, v2(1261.25 / SCALE + 10.0, 597.1875 / SCALE + 10.0));
        tree.set_auto_size_axes(flow, Axes::BOTH);
        let mut circulars = Vec::new();
        let hold = HoldForMenuButton::add(&mut tree, flow, &mut circulars);
        osu_lazer::hud::util::update_circulars(&mut tree, &circulars);
        tree.update();
        Rig { tree, hold, t0: Instant::now(), confirmed: None, time: 0.0, content, block_at: f64::INFINITY, press_at: PRESS_AT, hold_ms: HOLD_MS, always_show, pressed: None }
    }

    /// One 4 ms frame of the host at `time`.
    fn frame(&mut self, time: f64) {
        let mut pointer = None;
        for (t, x, y) in MOVES {
            if time >= t {
                pointer = Some(v2(x, y));
            }
        }
        // the press only begins a hold when it lands on the button (`HoldForMenuButton.hit`: the app's own test of its pointer press)
        let on_button = pointer.is_some_and(|p| self.hold.hit(&self.tree, p, self.always_show));
        if time >= self.press_at && self.pressed.is_none() {
            self.pressed = Some(on_button);
        }
        let held = if self.pressed == Some(true) { time - self.press_at } else { -1.0 };
        let progress = if held < 0.0 {
            0.0
        } else {
            let x = (held / self.hold_ms).min(1.0);
            1.0 - (1.0 - x) * (1.0 - x)
        };
        // BeginConfirm's transform completes: Confirm runs once, the host's progress is gone with it
        let confirm = (held >= self.hold_ms && self.confirmed.is_none()).then(|| {
            self.confirmed = Some(time);
            1.0
        });
        // The oracle's play is a replay, which cannot be paused: the completed hold exits the player, whose `Player.fadeOut` fades the whole screen
        // over 250 ms linear (`this.FadeOut(250)`; what the oracle's draw colours show above the button), and the button gets no more pointer.
        let since = self.confirmed.map(|c| time - c);
        let pointer = pointer.filter(|_| since.is_none_or(|s| s <= 0.0));
        let fade = since.map_or(1.0, |s| (1.0 - s / 250.0).clamp(0.0, 1.0) as f32);
        self.tree.set_alpha(self.content, fade);
        let frame = HoldFrame { progress: if self.confirmed.is_some() { 0.0 } else { progress }, pointer, always_show: self.always_show, hold_delay: self.hold_ms, confirm, blocked: time >= self.block_at };
        self.hold.update(&mut self.tree, &frame, self.t0 + Duration::from_secs_f64(time / 1000.0));
        self.tree.update();
        self.time = time;
    }

    fn advance_to(&mut self, time: f64) {
        while self.time + STEP_MS <= time + 1e-9 {
            self.frame(self.time + STEP_MS);
        }
    }
}

fn golden() -> Option<Value> {
    golden_named("hold")
}

fn golden_named(name: &str) -> Option<Value> {
    golden_in(&dir(), name)
}

fn golden_in(dir: &std::path::Path, name: &str) -> Option<Value> {
    let path = dir.join(format!("{name}.json"));
    if !path.exists() || !dir.join("script.json").exists() || !root().join(".assets/lazer/Fonts.Torus.Torus-Bold.bin").exists() {
        skipped!("{} or .assets/lazer is missing (see this file's header)", path.display());
        return None;
    }
    Some(serde_json::from_str(&std::fs::read_to_string(path).expect("golden")).expect("golden json"))
}

/// The nodes of the golden snapshot that lie in the `HoldForMenuButton` subtree, re-rooted at `0` as `dump_node` roots ours.
fn button_nodes(snap: &Value) -> Vec<Value> {
    let nodes = snap["nodes"].as_array().expect("nodes");
    let Some(start) = nodes.iter().position(|n| n["type"] == "HoldForMenuButton") else { return Vec::new() };
    let head = nodes[start]["path"].as_str().expect("path").to_string();
    let mut out = Vec::new();
    for n in &nodes[start..] {
        let p = n["path"].as_str().expect("path");
        if p != head && !p.starts_with(&format!("{head}.")) {
            break;
        }
        let mut n = n.clone();
        n["path"] = Value::String(format!("0{}", &p[head.len()..]));
        out.push(n);
    }
    out
}

/// The nodes of ours that `--only-present` would keep: a node that is not present is left out with everything under it.
fn present_nodes(rig: &Rig) -> Vec<Value> {
    let mut lines = Vec::new();
    osu_ui::dump::dump_node(&rig.tree, rig.hold.root, &|id| ("Loaded", rig.tree.node(id).is_alive), &mut lines);
    let mut out = Vec::new();
    let mut skip: Option<String> = None;
    for line in lines {
        let v: Value = serde_json::from_str(&line).expect("dump line");
        let path = v["path"].as_str().expect("path").to_string();
        if let Some(s) = &skip {
            if path.starts_with(s.as_str()) {
                continue;
            }
            skip = None;
        }
        if v["present"] != true {
            skip = Some(format!("{path}."));
            continue;
        }
        out.push(v);
    }
    out
}

/// The snapshots up to 3200 ms with their host times. The last one (3300) is left out: once the player has exited, its gameplay clock runs on wall
/// time in the oracle (the clock is pinned to the host's steps only while the player is the current screen), so the animations that follow it
/// advance at a different rate (its overlay circle's fade-in is at 0.296, not 0.4) and the gameplay time is not repeatable between oracle runs.
fn snapshots(g: &Value) -> Vec<(&Value, f64)> {
    snapshots_to(g, 3200.0)
}

fn snapshots_to(g: &Value, last: f64) -> Vec<(&Value, f64)> {
    g["snapshots"].as_array().expect("snapshots").iter().map(|s| (s, s["host_time"].as_f64().expect("host_time"))).filter(|(_, t)| *t <= last).collect()
}

/// PROVEN against the oracle: every node of the button's subtree matches at the 18 snapshots up to 3200 ms (`ui_compare.py tree`: geometry 0.5 px at 1920 px,
/// alpha and colour 1/255, type, text, order).
#[test]
fn button_tree_matches_lazer_over_a_hold() {
    check_tree("hold", true);
}

/// Row "Setting: Always show hold for menu button", PROVEN with the setting off: the same script (pointer moves, the press at 2800) against
/// `ui-tree player` without `--hold-button` (`hold-off.json`, tree only, 18 snapshots, two runs with identical snapshots): the button never fades
/// in or shows its text, and the press does nothing (its `HoldButton` is not hovered at alpha 0). The on case above is the other half.
#[test]
fn button_stays_hidden_with_always_show_off_as_in_lazer() {
    check_tree("hold-off", false);
}

/// Planted fault, kept as a test: a button that shows itself regardless of the setting fails the setting-off compare.
#[test]
#[should_panic(expected = "the button's tree differs")]
fn a_button_that_ignores_the_setting_fails_the_off_compare() {
    check_tree("hold-off", true);
}

fn check_tree(name: &str, always_show: bool) {
    let Some(g) = golden_named(name) else { panic!("{name}.json is missing") };
    check_tree_of(&g, always_show, HOLD_MS, 3200.0);
}

/// Row "Setting: Hold-to-confirm activation time", PROVEN: the same script (pointer moves, the press at 2800) against `ui-tree player --hold-button
/// --setting UIHoldActivationDelay=400` (`reference/golden/hold-delay/hold.json`, tree only, 17 snapshots, two runs with identical button subtrees): the
/// hold completes at 3200 ms, not 3000, and the button's tree matches lazer's at every snapshot up to 3252 (the confirm and 52 ms after; the later
/// snapshots are after the player's exit, whose clock is not repeatable, see `snapshots`). Made with: `ui-tree player --only-present --map
/// reference/maps/linear.osu --skin argon --size 1280x720 --hold-button --setting UIHoldActivationDelay=400 --times
/// 1900,2000,2200,2400,2600,2800,2820,2840,2880,2940,3000,3100,3200,3220,3252,3300,3400 --script reference/golden/hold-delay/script.json`.
#[test]
fn a_400_ms_hold_confirms_at_3200_as_in_lazer() {
    let Some(g) = golden_in(&root().join("reference/golden/hold-delay"), "hold") else { panic!("hold-delay/hold.json is missing") };
    check_tree_of(&g, true, 400.0, 3252.0);
}

/// Planted fault, kept as a test: a hold that ignores the setting (200 ms) confirms 200 ms early and fails the 400 ms compare.
#[test]
#[should_panic(expected = "the button's tree differs")]
fn a_hold_that_ignores_the_delay_fails_the_400_ms_compare() {
    let Some(g) = golden_in(&root().join("reference/golden/hold-delay"), "hold") else { panic!("hold-delay/hold.json is missing") };
    check_tree_of(&g, true, 200.0, 3252.0);
}

fn check_tree_of(g: &Value, always_show: bool, hold_ms: f64, last: f64) {
    let Some(py) = python() else { panic!("python is missing") };
    let mut rig = Rig::with_always_show(always_show);
    rig.hold_ms = hold_ms;
    let out = std::env::temp_dir().join(format!("osu-lazer-hold-oracle-{}", std::process::id()));
    std::fs::create_dir_all(&out).expect("temp dir");
    let (mut theirs, mut ours) = (Vec::new(), Vec::new());
    for (snap, time) in snapshots_to(g, last) {
        rig.advance_to(time);
        let doc = |nodes: Vec<Value>| serde_json::json!({ "time": snap["time"], "gameplay_time": snap["gameplay_time"], "node_count": nodes.len(), "nodes": nodes });
        theirs.push(doc(button_nodes(snap)));
        ours.push(doc(present_nodes(&rig)));
    }
    let wrap = |snaps: Vec<Value>, what: &str| serde_json::json!({ "schema": 1, "target": "player", "size": [W as u32, H as u32], "root": what, "snapshots": snaps });
    let (a, b) = (out.join("golden.json"), out.join("ours.json"));
    std::fs::write(&a, wrap(theirs, "oracle HoldForMenuButton").to_string()).expect("write");
    std::fs::write(&b, wrap(ours, "osu-lazer HoldForMenuButton").to_string()).expect("write");
    let o = Command::new(py).arg("-I").arg(root().join("tools/ui-compare/ui_compare.py")).arg("tree").arg("--show").arg("40").arg(&a).arg(&b).output().expect("python runs");
    let text = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "the button's tree differs from lazer's (files kept in {}):\n{text}", out.display());
    let _ = std::fs::remove_dir_all(out);
}

/// The fraction of the ring's rim (a circle through the middle of the 5 % wide band) that is lit, over 120 angles.
fn lit_fraction(img: &image::RgbaImage, centre: (f32, f32), radius: f32, threshold: u32) -> f32 {
    let mut lit = 0;
    for k in 0..120 {
        // clockwise from 12 o'clock, at the middle of each 3 degree step
        let a = (k as f32 + 0.5) * std::f32::consts::TAU / 120.0;
        let (x, y) = (centre.0 + a.sin() * radius, centre.1 - a.cos() * radius);
        let p = img.get_pixel(x.round() as u32, y.round() as u32).0;
        lit += u32::from(u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]) > threshold);
    }
    lit as f32 / 120.0
}

/// PROVEN against the oracle: the ring (`CircularProgress`) fills as lazer's does over the hold (the lit part of its rim within 5 % of a turn at
/// every snapshot), and is gone while the confirm animation fades it.
#[test]
fn ring_fill_matches_lazer_over_a_hold() {
    let Some(g) = golden() else { return };
    let _one_at_a_time = crate::pixel_lock();
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    let Ok(mut renderer) = pollster::block_on(Renderer::new_offscreen(W as u32, H as u32, cfg)) else {
        skipped!("no usable GPU adapter");
        return;
    };
    let mut rig = Rig::new();
    let mut emitter = Emitter::new();
    let mut worst = (0.0f32, String::new());
    let mut seen_partial = 0;
    for (snap, time) in snapshots(&g) {
        rig.advance_to(time);
        let mut scene = Scene::new();
        emitter.emit(&rig.tree, &mut scene, EmitOptions::default());
        renderer.render(&scene).expect("render");
        let ours = renderer.read_pixels().expect("pixels");
        let name = format!("hold.t{}.png", snap["time"].as_f64().expect("time") as i64);
        let theirs = image::open(dir().join(&name)).unwrap_or_else(|e| panic!("{name}: {e}")).to_rgba8();
        let r = rig.hold.rect(&rig.tree);
        let (c, ring) = ((r[0] + r[2] / 2.0, r[1] + r[3] / 2.0), 0.95 * r[2] / 2.0);
        // the pause fades the whole HUD, so a lit pixel is half as bright as the white ring at that alpha
        let fade = rig.confirmed.map_or(1.0, |c| (1.0 - (time - c) / 250.0).clamp(0.0, 1.0));
        let threshold = (450.0 * fade) as u32;
        let (a, b) = (lit_fraction(&theirs, c, ring, threshold), lit_fraction(&ours, c, ring, threshold));
        seen_partial += u32::from(a > 0.1 && a < 0.9);
        if (a - b).abs() > worst.0 {
            worst = ((a - b).abs(), format!("t={}: lazer {a:.3}, ours {b:.3}", snap["time"]));
        }
    }
    assert!(seen_partial >= 2, "the snapshots catch the ring part filled ({seen_partial} times)");
    assert!(worst.0 <= 0.05, "the ring's lit part differs from lazer's by {:.3}: {}", worst.0, worst.1);
}

/// PROVEN against the oracle `pause-hud` (two identical runs, `Player.Pause()` at 2800 ms of a play whose pointer rests on the button): the pause
/// overlay (`OverlayContainer.OnHover => true`) takes the pointer from the next frame, so the button's hint text starts its 500 ms `OutQuint`
/// fade-out at 2804 ms; the HUD's alpha does not change (`ShowHud` stays true: the pause only makes `IsPlaying` false).
#[test]
fn pause_takes_the_pointer_from_the_button_and_leaves_the_hud() {
    let path = root().join("reference/golden/pause-hud/pause.json");
    if !path.exists() || !root().join(".assets/lazer/Fonts.Torus.Torus-Bold.bin").exists() {
        skipped!("{} or .assets/lazer is missing (see reference/golden/pause-hud)", path.display());
        return;
    }
    let g: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("golden")).expect("golden json");
    let mut rig = Rig::new();
    rig.press_at = f64::INFINITY;
    // `Player.Pause()` runs in the frame at 2800 ms; the overlay is present (alpha > 0) in the frame after
    rig.block_at = 2804.0;
    let mut checked = 0;
    for snap in g["snapshots"].as_array().expect("snapshots") {
        let time = snap["host_time"].as_f64().expect("host_time");
        rig.advance_to(time);
        let nodes = snap["nodes"].as_array().unwrap();
        let head = nodes.iter().find(|n| n["type"] == "HoldForMenuButton").and_then(|n| n["path"].as_str()).expect("the button").to_string();
        // the hint text: the only sprite text under the button; absent (not present) once it has faded out
        let theirs = nodes.iter().find(|n| n["type"] == "OsuSpriteText" && n["path"].as_str().unwrap().starts_with(&head)).map_or(0.0, |n| n["alpha"].as_f64().unwrap());
        let ours = present_nodes(&rig).iter().find(|n| n["type"] == "OsuSpriteText").map_or(0.0, |n| n["alpha"].as_f64().unwrap());
        assert!((theirs - ours).abs() <= 0.01, "t={time}: the hint text's alpha is {ours} but lazer's is {theirs}");
        let hud = nodes.iter().find(|n| n["type"] == "HUDOverlay").map(|n| n["alpha"].as_f64().unwrap());
        assert_eq!(hud, Some(1.0), "t={time}: the HUD keeps its alpha on pause");
        checked += 1;
    }
    assert!(checked >= 15, "only {checked} snapshots");
}
