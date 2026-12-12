//! `DelayedResumeOverlay` (the 3-2-1 countdown that resumes an Autopilot or Touch Device play) against lazer's own overlay:
//! its whole subtree (the outer and inner circles with their PopIn scales, the fading-in components, the ring's progress and
//! inner radius, the number's scale pops, the background flashes, the root alpha stepping 1 -> 0.7333 -> 0.4667 -> 0.2 and the
//! PopOut with the ring doubling and fading over 300 ms) at 17 times, the `Gameplay/resume-countdown` samples it plays, and
//! the gameplay clock staying stopped until the count reaches zero.
//!
//! Golden: `reference/golden/resume/resume-delayed.json` (`check/capture_resume_delayed.sh`, script
//! `tools/lazer-oracle/scripts/resume-delayed-events.json`; two oracle runs identical apart from `wall_ms`): a live play of
//! `linear.osu` with Autopilot paused at 4500 ms, Continue clicked at 5000 ms (lazer's `Player.Resume` ->
//! `DrawableRuleset.RequestResume` -> `DelayedResumeOverlay.Show`, scaled 0.65 by `DrawableOsuRuleset.CreateResumeOverlay`),
//! a click at the centre at 6200 ms that changes nothing. The overlay lives in the playfield adjustment container of the
//! ruleset (512 x 384 units, scale 2.25 at 1920 x 1080, at 384, 126), so the rig puts it there as lazer does.
//!
//! The host's part is played here as the app does it: `show` at the click's frame, `update` every 4 ms frame (the samples it
//! reports are the sounds), the pointer and the click through the input manager.

use osu_lazer::delayed_resume::{add_delayed_resume_overlay, DelayedResumeOverlay};
use osu_lazer::report::{Pending, SamplePlay};
use osu_ui::*;
use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;

use crate::common::{compare_trees, present_nodes, python, root};

/// the playfield adjustment container of the ruleset at 1920 x 1080
const ADJ_POS: (f32, f32) = (384.0, 126.0);
const ADJ_SCALE: f32 = 2.25;
const STEP: f64 = 4.0;
/// Continue is clicked (and the overlay shows) at this time, in the golden and here
const SHOW_AT: f64 = 5000.0;
/// the click at the centre during the countdown (the golden's script): it must not reschedule anything
const CLICK_AT: f64 = 6200.0;

fn nodes_of(snap: &Value) -> Vec<Value> {
    snap["nodes"].as_array().expect("nodes").clone()
}

struct Rig {
    tree: Tree,
    input: InputManager,
    overlay: DelayedResumeOverlay,
    /// the time `ResumeAction` fired at (the frame's time when the callback ran)
    now: Rc<Cell<f64>>,
    resumed_at: Rc<Cell<Option<f64>>>,
    /// `(t, name, frequency)` of every sample the overlay reported, in order
    samples: Vec<(f64, String, f64)>,
}

impl Rig {
    fn new() -> Rig {
        let mut tree = Tree::new();
        let mut input = InputManager::new();
        let root_id = tree.root();
        tree.set_size(root_id, v2(1920.0, 1080.0));
        let adj = tree.add(root_id, Kind::Container);
        tree.set_size(adj, v2(512.0, 384.0));
        tree.set_position(adj, v2(ADJ_POS.0, ADJ_POS.1));
        tree.set_scale(adj, v2(ADJ_SCALE, ADJ_SCALE));
        let now = Rc::new(Cell::new(0.0));
        let resumed_at = Rc::new(Cell::new(None));
        let (n, r) = (now.clone(), resumed_at.clone());
        let overlay = add_delayed_resume_overlay(&mut tree, &mut input, adj, Box::new(move |_, _| r.set(Some(n.get()))));
        Rig { tree, input, overlay, now, resumed_at, samples: Vec::new() }
    }

    /// One 4 ms frame at `t`: the overlay's `Update` (with its samples), then the tree, then the circles' corner radii.
    fn frame(&mut self, t: f64, inputs: &[Input]) {
        self.now.set(t);
        self.tree.set_clock_time(ClockId(0), t);
        self.input.update(&mut self.tree, t, inputs);
        let mut pending = Pending::default();
        self.overlay.update(&mut self.tree, t, &mut pending);
        for e in pending.0.iter().filter(|e| e.kind == "sample") {
            let p = SamplePlay::new(&e.event);
            let freq = e.details.iter().find(|(k, _)| k == "frequency").and_then(|(_, v)| v.parse().ok()).unwrap_or(p.frequency);
            self.samples.push((t, e.event.clone(), freq));
        }
        self.tree.update();
        self.overlay.update_circulars(&mut self.tree);
        self.tree.update();
    }
}

/// The overlay's root and its children as the oracle lists them when the root's alpha is 0 (after the fade-out): every node
/// that is present on its own under it, which `present_nodes` drops with the root.
fn tree_root_only(rig: &Rig, out: &mut Vec<Value>) {
    let mut lines = Vec::new();
    osu_ui::dump::dump_node(&rig.tree, rig.overlay.node(), &|id| ("Loaded", rig.tree.node(id).is_alive), &mut lines);
    let mut skip: Option<String> = None;
    for (i, line) in lines.iter().enumerate() {
        let v: Value = serde_json::from_str(line).expect("dump line");
        let path = v["path"].as_str().expect("path").to_string();
        if let Some(s) = &skip {
            if path.starts_with(s.as_str()) {
                continue;
            }
            skip = None;
        }
        if i > 0 && v["present"] != true {
            skip = Some(format!("{path}."));
            continue;
        }
        out.push(v);
    }
}

/// PROVEN against the oracle: the whole `DelayedResumeOverlay` subtree at the 17 times, the countdown samples at their times
/// and pitches, and no resume before the count reaches zero at 7200 ms (the click at 6200 ms included).
/// Planted fault that fails it: showing at 5200 instead of 5000 (every boundary 200 ms late: the `3` still at 5864, the ring
/// empty at 5600).
#[test]
fn the_delayed_resume_countdown_matches_lazer() {
    let path = root().join("reference/golden/resume/resume-delayed.json");
    let Some(py) = python() else {
        skipped!("no python (tried python3, python, py -3)");
        return;
    };
    if !path.exists() || !root().join(".assets/lazer/Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!("{} or .assets/lazer is missing (check/capture_resume_delayed.sh)", path.display());
        return;
    }
    let g: Value = serde_json::from_str(&std::fs::read_to_string(&path).expect("golden")).expect("golden json");

    // the golden's own trace: the countdown samples, the overlay showing and hiding, the gameplay clock stopped between
    let theirs_samples: Vec<(f64, f64)> = g["trace"]
        .as_array()
        .expect("trace")
        .iter()
        .filter(|e| e["kind"] == "sample" && e["name"] == "Gameplay/resume-countdown")
        .map(|e| (e["t"].as_f64().expect("t"), e["frequency"].as_f64().expect("frequency")))
        .collect();
    assert_eq!(theirs_samples, vec![(5200.0, 1.0), (5868.0, 1.0), (6536.0, 1.0), (7200.0, 0.5)], "the golden's countdown samples");
    let paused: Vec<(f64, i64)> = g["trace"]
        .as_array()
        .expect("trace")
        .iter()
        .filter(|e| e["kind"] == "probe" && e["name"] == "gameplay_paused")
        .map(|e| (e["t"].as_f64().expect("t"), e["value"].as_i64().expect("value")))
        .collect();
    assert_eq!(paused, vec![(0.0, 0), (4500.0, 1), (7200.0, 0)], "the golden's gameplay clock runs again at 7200 ms");
    let overlay_trace: Vec<(f64, &str, &str)> = g["trace"]
        .as_array()
        .expect("trace")
        .iter()
        .filter(|e| e["kind"] == "overlay" && e["drawable"]["type"] == "DelayedResumeOverlay")
        .map(|e| (e["t"].as_f64().expect("t"), e["state"].as_str().expect("state"), ""))
        .collect();
    assert_eq!(overlay_trace.len(), 2, "the golden shows and hides the overlay once");
    assert_eq!((overlay_trace[0].0, overlay_trace[0].1), (5000.0, "visible"));
    assert_eq!((overlay_trace[1].0, overlay_trace[1].1), (7200.0, "hidden"));

    let mut rig = Rig::new();
    rig.tree.set_fonts(osu_lazer::results::slice::load_results_fonts(&root().join(".assets/lazer")));

    let (mut theirs, mut ours) = (Vec::new(), Vec::new());
    let mut t = SHOW_AT;
    for snap in g["snapshots"].as_array().expect("snapshots") {
        let at = snap["time"].as_f64().expect("time");
        while t <= at + 1e-9 {
            let mut inputs = Vec::new();
            if t == SHOW_AT {
                // Player.Resume: the overlay shows
                rig.tree.set_clock_time(ClockId(0), t);
                rig.overlay.show(&mut rig.tree, t);
            }
            if t == 6000.0 {
                inputs.push(Input::MouseMove(v2(960.0, 540.0)));
            }
            if t == CLICK_AT {
                // the golden's click at the centre: it must not skip or reschedule the countdown
                inputs = vec![Input::MouseButton(MouseButton::Left, true), Input::MouseButton(MouseButton::Left, false)];
                assert_eq!(rig.resumed_at.get(), None, "nothing has resumed before the click at {t} ms");
            }
            rig.frame(t, &inputs);
            if t < 7200.0 {
                assert_eq!(rig.resumed_at.get(), None, "the countdown must not resume before 7200 ms (t={t} ms)");
            }
            t += STEP;
        }
        let doc = |nodes: Vec<Value>| serde_json::json!({ "time": snap["time"], "gameplay_time": snap["gameplay_time"], "node_count": nodes.len(), "nodes": nodes });
        theirs.push(doc(nodes_of(snap)));
        let mut nodes = present_nodes(&rig.tree, rig.overlay.node());
        if nodes.is_empty() {
            tree_root_only(&rig, &mut nodes);
        }
        // after the root's fade-out the oracle still lists the nodes present on their own (the always-present number);
        // `present_nodes` dropped them with the root, so merge them back in dump order
        if nodes.iter().all(|n| n["path"] != "0.2.1.1") && snap["nodes"].as_array().expect("nodes").iter().any(|n| n["path"] == "0.2.1.1") {
            let mut all = Vec::new();
            tree_root_only(&rig, &mut all);
            nodes = all;
        }
        ours.push(doc(nodes));
    }
    let (ok, text) = compare_trees(py, theirs, ours, [1920, 1080], "delayed-resume-overlay");
    assert!(ok, "the delayed resume overlay differs from lazer's:\n{text}");

    // the ResumeAction fired exactly when the count reached zero, and the samples are the golden's four
    assert_eq!(rig.resumed_at.get(), Some(7200.0), "the countdown resumes at 7200 ms");
    let ours_samples: Vec<(f64, f64)> = rig.samples.iter().map(|(t, _, f)| (*t, *f)).collect();
    assert_eq!(ours_samples, theirs_samples, "our countdown samples (t, frequency)"); // checked against the golden above
    assert!(rig.samples.iter().all(|(_, name, _)| name == "Gameplay/resume-countdown"), "only the countdown sample plays");
    assert!(!rig.overlay.is_visible(), "the overlay hides when the countdown completes");
    assert!(rig.overlay.is_complete(), "the countdown completed");
}
