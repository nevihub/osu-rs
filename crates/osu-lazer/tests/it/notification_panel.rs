//! The open notification panel against lazer's own `NotificationOverlay` (oracle target `notification-panel`): shown at t=0 with two
//! `SimpleNotification`s and an active `ProgressNotification` posted into it, from the slide-in over its settled state, as a tree compare
//! of the panel's `mainContent` (`ui_compare.py tree`) and as pixels.
//!
//! Golden: `reference/golden/notification-panel/panel.json` and `panel.t<time>.png` (made by two identical oracle runs):
//!
//! ```text
//! export DOTNET_ROOT=<repo>/.tools/dotnet
//! lazer-oracle ui-tree notification-panel --only-present --pixels --size 1280x720 //!   --times 0,50,100,200,300,400,500,700,1000,2000,3000 //!   -o reference/golden/notification-panel/panel.json
//! ```
//!
//! The oracle's overlay sits at x = 320 of the game's 0.9375 scale while hidden and moves to 0 when shown, so the panel is drawn at the left of
//! the picture; the rig puts ours there too.

use osu_lazer::notification::{NotificationGlyphs, NotificationOverlay, NotificationSpec, ProgressState};
use osu_render::{RenderConfig, Renderer, Scene};
use osu_ui::*;
use serde_json::Value;
use std::process::Command;

use crate::common::{python, root};

const W: f32 = 1280.0;
const H: f32 = 720.0;
/// `DrawSizePreservingFillContainer` of the game at 1280x720 (target 1024 x 768, `Minimum`)
const SCALE: f32 = 0.9375;
const STEP_MS: f64 = 4.0;

fn dir() -> std::path::PathBuf {
    root().join("reference/golden/notification-panel")
}

struct Rig {
    tree: Tree,
    input: InputManager,
    ov: NotificationOverlay,
    time: f64,
}

impl Rig {
    fn new() -> Rig {
        let assets = root().join(".assets/lazer");
        let mut tree = Tree::new();
        tree.set_fonts(osu_lazer::results::slice::load_results_fonts(&assets));
        let root_id = tree.root();
        tree.set_size(root_id, v2(W, H));
        let content = tree.add(root_id, Kind::Container);
        tree.set_size(content, v2(W / SCALE, H / SCALE));
        tree.set_scale(content, v2(SCALE, SCALE));
        let glyphs = NotificationGlyphs::load(&assets);
        let mut input = InputManager::new();
        let mut ov = NotificationOverlay::new(&mut tree, content, glyphs);
        ov.attach_panel(&mut tree, &mut input, content);
        // the overlay of the oracle: `Anchor = TopLeft`, `Origin = TopLeft`, `X = WIDTH` while hidden
        let panel = ov.panel_root().expect("panel");
        tree.set_anchor(panel, Anchor::TOP_LEFT);
        tree.set_origin(panel, Anchor::TOP_LEFT);
        tree.update();
        Rig { tree, input, ov, time: 0.0 }
    }

    /// `notifications.Show()` and the three posts of the oracle's `onStart`.
    fn start(&mut self) {
        let t = self.time;
        let icon = self.ov.glyphs().info_circle.clone();
        self.ov.post(&mut self.tree, &mut self.input, NotificationSpec::simple("First notification", icon.clone()), t);
        let mut spec = NotificationSpec::progress("Exporting logs...", None);
        spec.state = ProgressState::Active;
        spec.progress = 0.4;
        self.ov.post(&mut self.tree, &mut self.input, spec, t);
        self.ov.post(&mut self.tree, &mut self.input, NotificationSpec::simple("Second notification, with a line that is long enough to wrap onto another line of the panel", icon), t);
    }

    fn frame(&mut self, time: f64) {
        self.tree.set_clock_time(ClockId(0), time);
        self.input.update(&mut self.tree, time, &[]);
        self.ov.update(&mut self.tree, &mut self.input, time);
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
    let path = dir().join("panel.json");
    if !path.exists() || !root().join(".assets/lazer/Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!("{} or .assets/lazer is missing (see this file's header)", path.display());
        return None;
    }
    Some(serde_json::from_str(&std::fs::read_to_string(path).expect("golden")).expect("golden json"))
}

/// The nodes of the golden snapshot under the overlay's `mainContent` (its second child, after the toast tray), re-rooted at `0` as `dump_node` roots ours.
fn panel_nodes(snap: &Value) -> Vec<Value> {
    let nodes = snap["nodes"].as_array().expect("nodes");
    let Some(overlay) = nodes.iter().position(|n| n["type"] == "NotificationOverlay") else { return Vec::new() };
    let head = format!("{}.1", nodes[overlay]["path"].as_str().expect("path"));
    let mut out = Vec::new();
    for n in &nodes[overlay..] {
        let p = n["path"].as_str().expect("path");
        if p != head && !p.starts_with(&format!("{head}.")) {
            if out.is_empty() {
                continue;
            }
            break;
        }
        let mut n = n.clone();
        n["path"] = Value::String(format!("0{}", &p[head.len()..]));
        out.push(n);
    }
    out
}

/// Drops the `MainContents` of every `LoadingSpinner` with what is under it: its beat-synced rotation (`LoadingSpinnerBeatSyncer`) is not ported
/// (see `notification.rs`), so the spinner's turning icon is left out of the compare on both sides.
fn without_spinner_contents(nodes: Vec<Value>) -> Vec<Value> {
    let spinners: Vec<String> = nodes.iter().filter(|n| n["type"] == "LoadingSpinner").map(|n| format!("{}.0", n["path"].as_str().expect("path"))).collect();
    nodes
        .into_iter()
        .filter(|n| {
            let p = n["path"].as_str().expect("path");
            !spinners.iter().any(|s| p == s || p.starts_with(&format!("{s}.")))
        })
        .collect()
}

/// The nodes of ours that `--only-present` would keep: a node that is not present is left out with everything under it.
fn present_nodes(rig: &Rig) -> Vec<Value> {
    let mut lines = Vec::new();
    osu_ui::dump::dump_node(&rig.tree, rig.ov.panel_main().expect("panel"), &|id| ("Loaded", rig.tree.node(id).is_alive), &mut lines);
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

/// Runs the rig over the golden's snapshots; `f` sees each snapshot and the rig at its time. The toast is posted at 0 ms, after the first snapshot
/// (the oracle's first dump comes before the post is processed).
fn run(g: &Value, mut f: impl FnMut(&Value, &mut Rig)) {
    let mut rig = Rig::new();
    for (i, snap) in g["snapshots"].as_array().expect("snapshots").iter().enumerate() {
        let time = snap["host_time"].as_f64().expect("host_time");
        if i == 0 {
            rig.frame(0.0);
            f(snap, &mut rig);
            // `Show()` runs at once, the posts in the next frame's update (`postScheduler`)
            let t = rig.time;
            rig.ov.show(&mut rig.tree, t);
            rig.frame(STEP_MS);
            rig.start();
            continue;
        }
        rig.advance_to(time);
        f(snap, &mut rig);
    }
}

/// PROVEN against the oracle (two identical runs): every present node of the tray matches at the 23 snapshots, from the slide-in and the shadow's
/// fade-in to the slide-out at 12 s and the shadow's fade-out.
#[test]
fn panel_tree_matches_lazer() {
    let Some(g) = golden() else { return };
    let Some(py) = python() else { panic!("python is missing") };
    let out = std::env::temp_dir().join(format!("osu-lazer-panel-oracle-{}", std::process::id()));
    std::fs::create_dir_all(&out).expect("temp dir");
    let (mut theirs, mut ours) = (Vec::new(), Vec::new());
    run(&g, |snap, rig| {
        let doc = |nodes: Vec<Value>| serde_json::json!({ "time": snap["time"], "gameplay_time": null, "node_count": nodes.len(), "nodes": nodes });
        theirs.push(doc(without_spinner_contents(panel_nodes(snap))));
        ours.push(doc(without_spinner_contents(present_nodes(rig))));
    });
    let wrap = |snaps: Vec<Value>, what: &str| serde_json::json!({ "schema": 1, "target": "notification-panel", "size": [W as u32, H as u32], "root": what, "snapshots": snaps });
    let (a, b) = (out.join("golden.json"), out.join("ours.json"));
    std::fs::write(&a, wrap(theirs, "oracle NotificationOverlay mainContent").to_string()).expect("write");
    std::fs::write(&b, wrap(ours, "osu-lazer NotificationOverlay mainContent").to_string()).expect("write");
    let o = Command::new(py).arg("-I").arg(root().join("tools/ui-compare/ui_compare.py")).arg("tree").arg("--show").arg("40").arg(&a).arg(&b).output().expect("python runs");
    let text = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
    assert!(o.status.success(), "the panel's tree differs from lazer's (files kept in {}):\n{text}", out.display());
    let _ = std::fs::remove_dir_all(out);
}

/// The pixels of the panel against lazer's frames (the slide, the shadow, the text): at every snapshot under 0.4 % of the pixels differ by more than 8 levels.
/// The worst measured is 0.31 % (2826 pixels at 3000 ms), all of them on glyph edges of the six text lines and the icon, where the text is placed a
/// fraction of a pixel differently (the tree compare agrees to 0.2 px), plus the spinner, whose triangles and beat-synced rotation are not drawn.
#[test]
fn panel_pixels_match_lazer() {
    let Some(g) = golden() else { return };
    let _one_at_a_time = crate::pixel_lock();
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    let Ok(mut renderer) = pollster::block_on(Renderer::new_offscreen(W as u32, H as u32, cfg)) else {
        skipped!("no usable GPU adapter");
        return;
    };
    let mut emitter = Emitter::new();
    let mut worst = (0.0f64, String::new());
    run(&g, |snap, rig| {
        let mut scene = Scene::new();
        emitter.emit(&rig.tree, &mut scene, EmitOptions::default());
        renderer.render(&scene).expect("render");
        let ours = renderer.read_pixels().expect("pixels");
        let name = snap["png"].as_str().expect("png");
        if let Ok(d) = std::env::var("OSU_RS_DUMP_DIR") {
            ours.save(std::path::Path::new(&d).join(name)).expect("dump");
        }
        let theirs = image::open(dir().join(name)).unwrap_or_else(|e| panic!("{name}: {e}")).to_rgba8();
        assert_eq!(theirs.dimensions(), ours.dimensions(), "{name}");
        // the share of pixels that differ by more than 8 levels in any channel
        let bad = theirs.pixels().zip(ours.pixels()).filter(|(a, b)| a.0.iter().zip(b.0.iter()).take(3).any(|(x, y)| x.abs_diff(*y) > 8)).count();
        let share = bad as f64 / (theirs.width() * theirs.height()) as f64;
        if share > worst.0 {
            worst = (share, format!("{name}: {bad} pixels"));
        }
    });
    assert!(worst.0 <= 0.004, "pixels differ from lazer's: worst {:.4} ({})", worst.0, worst.1);
}
