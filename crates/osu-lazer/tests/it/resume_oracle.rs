//! `OsuResumeOverlay` (click the orange cursor to resume) against lazer's own overlay: its whole subtree (message, the orange `OsuClickToResumeCursor`
//! with its `Appear` animation and hover colour, the `OsuCursorContainer` that follows the pointer, the fade-in and the fade-out) at 12 times.
//!
//! Golden: `reference/golden/resume/resume.json` (`check/capture_resume.sh`, script `tools/lazer-oracle/scripts/resume-events.json`; two oracle runs
//! identical but for `wall_ms`): a live play of `linear.osu` paused at 4500 ms with the pointer at (700, 420) in the playfield, Continue clicked at
//! 5000 ms (lazer's `Player.Resume` -> `DrawableRuleset.RequestResume` -> `OsuResumeOverlay.Show`), the pointer moved onto the orange cursor at 6400 and
//! clicked at 6800. The overlay lives in the playfield adjustment container of the ruleset (512 x 384 units, scale 2.25 at 1920 x 1080, at 384, 126),
//! so the message is 2.25 times its size and the cursor 63 px wide; the rig puts the overlay there as lazer does.
//!
//! The host's part is played here as the app does it: `show` at the click's frame with the gameplay cursor's place in the overlay's space, the pointer
//! in the local cursor every frame, the pointer and the click through the input manager.

use osu_lazer::report::Pending;
use osu_lazer::resume::{add_resume_overlay, ResumeOverlay};
use osu_ui::*;
use serde_json::Value;
use std::cell::Cell;
use std::rc::Rc;

use crate::common::{compare_trees, present_nodes, python, root};

/// the playfield adjustment container of the ruleset at 1920 x 1080
const ADJ_POS: (f32, f32) = (384.0, 126.0);
const ADJ_SCALE: f32 = 2.25;
/// where the gameplay cursor stood when the play was paused, and the script's pointer moves (window pixels)
const GAMEPLAY_CURSOR: (f32, f32) = (700.0, 420.0);
const STEP: f64 = 4.0;

fn nodes_of(snap: &Value) -> Vec<Value> {
    snap["nodes"].as_array().expect("nodes").clone()
}

/// The pointer's place for the Continue button: the centre of the local cursor's first picture once it has followed the pointer (the second
/// snapshot, 100 ms in; at the first the new cursor is still at the origin).
fn continue_button(g: &Value) -> (f32, f32) {
    let n = g["snapshots"][1]["nodes"].as_array().expect("nodes").iter().find(|n| n["type"] == "OsuCursor").expect("the local cursor");
    let q: Vec<f64> = n["quad"].as_array().expect("quad").iter().map(|v| v.as_f64().expect("number")).collect();
    (((q[0] + q[4]) / 2.0) as f32, ((q[1] + q[5]) / 2.0) as f32)
}

struct Rig {
    tree: Tree,
    input: InputManager,
    overlay: ResumeOverlay,
    resumed: Rc<Cell<u32>>,
    pointer: Vec2,
}

impl Rig {
    fn new(pointer: (f32, f32)) -> Rig {
        let mut tree = Tree::new();
        let mut input = InputManager::new();
        let root_id = tree.root();
        tree.set_size(root_id, v2(1920.0, 1080.0));
        let adj = tree.add(root_id, Kind::Container);
        tree.set_size(adj, v2(512.0, 384.0));
        tree.set_position(adj, v2(ADJ_POS.0, ADJ_POS.1));
        tree.set_scale(adj, v2(ADJ_SCALE, ADJ_SCALE));
        let resumed = Rc::new(Cell::new(0u32));
        let r = resumed.clone();
        let overlay = add_resume_overlay(&mut tree, &mut input, adj, Box::new(move |_, _| r.set(r.get() + 1)));
        Rig { tree, input, overlay, resumed, pointer: v2(pointer.0, pointer.1) }
    }

    fn local(&self, p: Vec2) -> Vec2 {
        self.tree.to_local_space(self.overlay.node(), p)
    }

    /// One 4 ms frame at `t` with the pointer at `pointer` and the buttons of `inputs`.
    fn frame(&mut self, t: f64, pointer: Vec2, mut inputs: Vec<Input>) {
        self.tree.set_clock_time(ClockId(0), t);
        if pointer != self.pointer {
            inputs.insert(0, Input::MouseMove(pointer));
            self.pointer = pointer;
        }
        self.input.update(&mut self.tree, t, &inputs);
        let local = self.local(self.pointer);
        self.overlay.set_local_cursor_input(&mut self.tree, local, false, false);
        self.overlay.pre_update(&mut self.tree, t);
        self.tree.update();
        self.overlay.update_circulars(&mut self.tree);
        self.tree.update();
    }
}

/// How the orange cursor is pressed at 6800 ms: the mouse click of `resume.json`, or the hit key of `resume-keys.json` (X on the cursor,
/// after a Z pressed off it at 6000 ms); the key press is played as the app plays it (`PlayMenus::resume_button` calls `press`).
#[derive(Clone, Copy, PartialEq)]
enum PressMode {
    Mouse,
    Keys,
}

/// The compare's report for our overlay played through the script, over the nodes whose paths `keep` accepts (`None`: a piece is missing, said
/// with `skipped!`).
fn compare(keep: impl Fn(&str) -> bool, golden_file: &str, mode: PressMode) -> Option<(bool, String)> {
    let path = root().join("reference/golden/resume").join(golden_file);
    let Some(py) = python() else {
        skipped!("no python (tried python3, python, py -3)");
        return None;
    };
    if !path.exists() || !root().join(".assets/lazer/Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!("{} or .assets/lazer is missing (check/capture_resume.sh)", path.display());
        return None;
    }
    let g: Value = serde_json::from_str(&std::fs::read_to_string(&path).expect("golden")).expect("golden json");
    let button = continue_button(&g);
    let mut rig = Rig::new(button);
    rig.tree.set_fonts(osu_lazer::results::slice::load_results_fonts(&root().join(".assets/lazer")));
    // the orange cursor's centre: where the script's second move goes
    let orange = {
        let snap = g["snapshots"].as_array().expect("snapshots").iter().find(|s| s["time"] == 6000).expect("6000 ms");
        let n = snap["nodes"].as_array().expect("nodes").iter().find(|n| n["type"] == "OsuClickToResumeCursor").expect("the orange cursor");
        let q: Vec<f64> = n["quad"].as_array().expect("quad").iter().map(|v| v.as_f64().expect("number")).collect();
        v2(((q[0] + q[4]) / 2.0) as f32, ((q[1] + q[5]) / 2.0) as f32)
    };

    let (mut theirs, mut ours) = (Vec::new(), Vec::new());
    let mut t = 5000.0;
    for snap in g["snapshots"].as_array().expect("snapshots") {
        let at = snap["time"].as_f64().expect("time");
        while t <= at + 1e-9 {
            let mut pointer = v2(button.0, button.1);
            if t >= 6400.0 {
                pointer = orange;
            }
            let mut inputs = Vec::new();
            if t == 5000.0 {
                // Player.Resume: the overlay shows where the gameplay cursor stood (in the overlay's space)
                let local = rig.local(v2(GAMEPLAY_CURSOR.0, GAMEPLAY_CURSOR.1));
                rig.tree.set_clock_time(ClockId(0), t);
                rig.overlay.set_cursor_scale(&mut rig.tree, 1.0);
                rig.overlay.show(&mut rig.tree, local);
            }
            if mode == PressMode::Mouse && t == 6800.0 {
                inputs = vec![Input::MouseButton(MouseButton::Left, true), Input::MouseButton(MouseButton::Left, false)];
            }
            if mode == PressMode::Keys && (t == 6000.0 || t == 6800.0) {
                // a hit-key press reaches `OsuClickToResumeCursor.OnPressed` (the app's `resume_button` calls `press` the same way):
                // off the cursor at 6000 it does nothing, on it at 6800 it resumes
                rig.tree.set_clock_time(ClockId(0), t);
                let mut p = Pending::default();
                let confirmed = rig.overlay.press(&mut rig.tree, &mut p);
                assert_eq!(confirmed, t == 6800.0, "the hit-key press at {t} ms must {}resume", if t == 6800.0 { "" } else { "not " });
                assert_eq!(rig.resumed.get(), u32::from(t == 6800.0), "resume count after the press at {t} ms");
            }
            rig.frame(t, pointer, inputs);
                t += STEP;
        }
        let doc = |nodes: Vec<Value>| serde_json::json!({ "time": snap["time"], "gameplay_time": snap["gameplay_time"], "node_count": nodes.len(), "nodes": nodes });
        theirs.push(doc(nodes_of(snap).into_iter().filter(|n| keep(n["path"].as_str().expect("path"))).collect()));
        // the dump's root is always listed (the oracle dumps it at alpha 0 too); what is under it is present by its own alpha
        let mut nodes = present_nodes(&rig.tree, rig.overlay.node());
        if nodes.is_empty() {
            tree_root_only(&rig, &mut nodes);
        }
        ours.push(doc(nodes.into_iter().filter(|n| keep(n["path"].as_str().expect("path"))).collect()));
    }
    let (ok, text) = compare_trees(py, theirs, ours, [1920, 1080], "resume-overlay");
    // the click on the orange cursor resumed the play once
    assert_eq!(rig.resumed.get(), 1, "the click on the orange cursor resumes once\n{text}");
    let _ = Pending::default();
    Some((ok, text))
}

/// The overlay's root and its children as the oracle lists them when the root's alpha is 0 (after the fade-out): every node that has its own
/// alpha above 0 under it, which `present_nodes` drops with the root.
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

/// PROVEN against the oracle: the overlay's root (fade-in over 500 ms, fade-out over 500 ms, both OutQuint, geometry in the playfield container) and
/// its message "Click the orange cursor to resume" (position, size, colour, shadow, font) match at the 12 times.
#[test]
fn the_resume_overlay_fades_and_its_message_match_lazer() {
    let Some((ok, text)) = compare(|p| p == "0" || p == "0.0", "resume.json", PressMode::Mouse) else { return };
    assert!(ok, "the resume overlay's root or message differs from lazer's:\n{text}");
    assert!(text.contains("PASS"), "{text}");
}

/// PROVEN against the oracle: everything under the overlay at the 12 times. The orange cursor is a bare `OsuCursor` (`OsuClickToResumeCursor` >
/// `scaleTransitionContainer` > `cursorScaleContainer` > skinnable cursor) whose `Appear` is a `Schedule` (runs one update late), the local cursor is an
/// `OsuCursorContainer` that stays at the origin for its first updates, and the overlay is hosted in the playfield container (scale 2.25 at 1080p).
/// Planted fault that fails it: `Appear` run one update early (`appear_in` 1 instead of 2: scale 4 and colour a frame early,
/// geometry off by 576 px at 5004 ms).
#[test]
fn the_whole_resume_overlay_matches_lazer() {
    let Some((ok, text)) = compare(|_| true, "resume.json", PressMode::Mouse) else { return };
    assert!(ok, "the resume overlay differs from lazer's:\n{text}");
}

/// PROVEN against the oracle: resuming with a hit key instead of the mouse. Golden `reference/golden/resume/resume-keys.json`
/// (`check/capture_resume_keys.sh`, script `tools/lazer-oracle/scripts/resume-keys.json`; two oracle runs byte-identical apart from
/// `wall_ms`): the same play, Z pressed at 6000 ms away from the orange cursor (`OsuAction.LeftButton`, handled by nobody, the overlay
/// stays up) and X pressed on it at 6800 ms (`OsuAction.RightButton`, handled by `OsuClickToResumeCursor` and by the input blocker, the
/// overlay hides and the clock runs). Our `press` (what the app's `resume_button` calls, `osu-app/src/lazer_play.rs`) refuses the first
/// and takes the second, and the whole subtree matches at the 12 times.
#[test]
fn hit_keys_resume_the_orange_cursor_like_lazer() {
    let path = root().join("reference/golden/resume/resume-keys.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        skipped!("no golden {}", path.display());
        return;
    };
    let g: Value = serde_json::from_str(&text).expect("golden json");
    let trace = g["trace"].as_array().expect("trace");
    let handled: Vec<(f64, &str)> = trace
        .iter()
        .filter(|e| e["kind"] == "action" && e["container"] == "OsuAction" && e["phase"] == "pressed" && e["handled_by"]["type"] == "OsuClickToResumeCursor")
        .map(|e| (e["t"].as_f64().expect("t"), e["action"].as_str().expect("action")))
        .collect();
    assert_eq!(handled, vec![(6800.0, "RightButton")], "only the X press on the orange cursor is handled by it");
    assert!(
        trace.iter().any(|e| e["kind"] == "action" && e["container"] == "OsuAction" && e["phase"] == "pressed" && e["action"] == "LeftButton" && e["t"] == 6000 && e["handled_by"].is_null()),
        "the off-cursor Z press at 6000 ms is handled by nobody"
    );
    let Some((ok, text)) = compare(|_| true, "resume-keys.json", PressMode::Keys) else { return };
    assert!(ok, "the hit-key resume differs from lazer's:\n{text}");
}
