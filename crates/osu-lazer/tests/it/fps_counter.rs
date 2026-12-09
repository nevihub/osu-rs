//! `FPSCounter` and `FPSCounterTooltip` on osu-ui: the numbers it shows, the box around them and the rows of the tooltip.
//!
//! lazer: FPSCounter.Update / updateFpsDisplay / updateFrameTimeDisplay, FPSCounterTooltip.load
//! shortcut: no oracle compare (see `osu_lazer::fps_counter`); the layout numbers are checked against the source's constants.

use osu_lazer::fps_counter::{get_colour, FpsCounter, FpsFrame, FpsTooltip};
use osu_lazer::main_menu::events::load_fonts;
use osu_ui::*;
use std::path::PathBuf;

fn tree() -> Option<Tree> {
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    let mut tree = Tree::new();
    tree.set_fonts(load_fonts(&assets));
    let root = tree.root();
    tree.set_size(root, v2(1366.0, 768.0));
    Some(tree)
}

fn frame(time: f64, update_ms: f64, fps: f64, aim: f64) -> FpsFrame {
    FpsFrame { time, elapsed: update_ms, update_elapsed: update_ms, draw_elapsed: 1000.0 / fps, draw_fps: fps, aim_draw_fps: aim, aim_update_fps: aim, hovered: false }
}

#[test]
fn counter_shows_frame_time_over_fps_in_lazers_box() {
    let Some(mut tree) = tree() else { return };
    let root = tree.root();
    let mut counter = FpsCounter::build(&mut tree, root);
    let mut t = 0.0;
    for _ in 0..2000 {
        t += 1.6;
        tree.set_clock_time(ClockId(0), t);
        counter.update(&mut tree, &frame(t, 1.6, 812.0, 1000.0));
        tree.update();
    }
    assert_eq!(counter.texts(&tree), ("1.6 ms".to_string(), "812 fps".to_string()));
    // `mainContent.Height = 26`, the background idles at 0.4
    let main = tree.node(counter.root).children[0];
    assert_eq!(tree.node(main).size.y, 26.0);
    assert!((counter.background_alpha(&tree) - 0.4).abs() < 1e-6);
    // 812 of 1000 is 0.812: between orange and lime
    let c = get_colour(0.812);
    assert!(c.r < 0.92 && c.r > 0.79 && c.g > 0.75, "{c:?}");
}

#[test]
fn counter_fades_to_seventy_percent_when_nothing_is_wrong() {
    let Some(mut tree) = tree() else { return };
    let root = tree.root();
    let mut counter = FpsCounter::build(&mut tree, root);
    let mut t = 0.0;
    // the first frames find the rate changed and keep the box up; a steady two seconds later it fades (`FadeTo(0.7f, 300, OutQuint)`)
    for _ in 0..6000 {
        t += 1.0;
        tree.set_clock_time(ClockId(0), t);
        counter.update(&mut tree, &frame(t, 1.0, 1000.0, 1000.0));
        tree.update();
    }
    let main = tree.node(counter.root).children[0];
    assert!((tree.node(main).alpha - 0.7).abs() < 0.01, "alpha {}", tree.node(main).alpha);
    // a spike (a 40 ms frame) brings it back
    for _ in 0..400 {
        t += 1.0;
        tree.set_clock_time(ClockId(0), t);
        counter.update(&mut tree, &frame(t, 40.0, 25.0, 1000.0));
        tree.update();
    }
    assert!(tree.node(main).alpha > 0.99, "alpha {}", tree.node(main).alpha);
}

/// PROVEN: the counter and its tooltip against the oracle's `fps-counter` dump (`ui/fps-counter/fps-counter.json`,
/// lazer's `FPSCounter` as `OsuGame` places it with `ShowFpsDisplay` on, `FPSCounterTooltip` above it, 1920x1080,
/// snapshots at 0/1000/3000 ms): same nodes (path and type), texts, alphas, colours, corner radius and masking, and
/// quads within 0.6 px. The oracle's numbers read its host threads' real clocks (run-varying, see
/// `reference/golden/SCHEMA.md` "fps-counter"), so this feeds the counter the kept run's numbers: an update frame of
/// 42 ms settling to 26 ms at 64 fps against a 60 Hz draw aim (the headless update aim is 0, which the ratio reads
/// as lime), and the tooltip rows the kept run shows at each snapshot.
#[test]
fn counter_and_tooltip_tree_match_the_oracle() {
    let golden_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reference/golden/ui/fps-counter/fps-counter.json");
    let Ok(text) = std::fs::read_to_string(&golden_path) else {
        skipped!("no golden {}", golden_path.display());
        return;
    };
    let golden: serde_json::Value = serde_json::from_str(&text).expect("golden json");
    let Some(mut tree) = tree() else { return };
    let root = tree.root();
    tree.set_size(root, v2(1920.0, 1080.0));
    // lazer: OsuGame's scaling container (1024x768 design scaled to the window), which the oracle host also uses
    let content = osu_lazer::song_select::host::scaling_content(&mut tree, root);
    osu_lazer::song_select::host::set_scaling(&mut tree, content, v2(1920.0, 1080.0));
    let root = {
        let h = osu_ui::Tree::add(&mut tree, content, osu_ui::Kind::Container);
        tree.set_relative_size_axes(h, Axes::BOTH);
        tree.set_width(h, 1.0);
        tree.set_height(h, 1.0);
        h
    };
    // lazer: OsuGame.cs `fpsCounter` (Anchor and Origin BottomRight, Margin 5); the tooltip above it as the cursor container places it
    let mut counter = FpsCounter::build(&mut tree, root);
    tree.set_anchor(counter.root, Anchor::BOTTOM_RIGHT);
    tree.set_origin(counter.root, Anchor::BOTTOM_RIGHT);
    tree.set_margin(counter.root, MarginPadding::all(5.0));
    let mut tip = FpsTooltip::build(&mut tree, root);
    tree.set_anchor(tip.root, Anchor::BOTTOM_RIGHT);
    tree.set_origin(tip.root, Anchor::BOTTOM_RIGHT);
    tree.set_margin(tip.root, MarginPadding { left: 0.0, top: 0.0, right: 5.0, bottom: 36.0 });
    let names: Vec<String> = ["Input", "Audio", "Update", "Draw"].iter().map(|s| s.to_string()).collect();
    let rows_at = |t: f64| -> Vec<(String, String)> {
        let values: Vec<String> = if t < 100.0 {
            vec![String::new(); 4]
        } else if t < 2000.0 {
            ["1001/1000 fps (0.00 ms)", "1001/1000 fps (0.01 ms)", "2664/   ∞ fps (0.10 ms)", "64/  60 fps (0.01 ms)"].iter().map(|s| s.to_string()).collect()
        } else {
            ["1001/1000 fps (0.00 ms)", "1000/1000 fps (0.01 ms)", "3467/   ∞ fps (0.06 ms)", "64/  60 fps (0.01 ms)"].iter().map(|s| s.to_string()).collect()
        };
        names.iter().cloned().zip(values).collect()
    };
    let dump_at = |tree: &Tree| -> Vec<serde_json::Value> {
        // the oracle dump is not `--only-present`: alpha-0 nodes (the counter at t=0) are in it, so none are dropped here
        let state = |id: NodeId| (tree.node(id).load_state.name(), tree.node(id).is_alive);
        let mut lines = Vec::new();
        osu_ui::dump::dump_node(tree, root, &state, &mut lines);
        lines.iter().map(|l| serde_json::from_str(l).expect("dump line")).collect()
    };
    let mut ours: Vec<Vec<serde_json::Value>> = Vec::new();
    let mut t = 0.0;
    while t <= 3000.0 {
        tree.set_clock_time(ClockId(0), t);
        counter.update(
            &mut tree,
            &FpsFrame { time: t, elapsed: 4.0, update_elapsed: if t <= 1000.0 { 42.0 } else { 26.0 }, draw_elapsed: 1000.0 / 64.0, draw_fps: 64.0, aim_draw_fps: 60.0, aim_update_fps: 0.0, hovered: false },
        );
        tip.set_rows(&mut tree, &rows_at(t));
        tree.update();
        if [0.0, 1000.0, 3000.0].contains(&t) {
            tree.read_all();
            ours.push(dump_at(&tree));
        }
        t += 4.0;
    }
    let snaps = golden["snapshots"].as_array().expect("snapshots");
    assert_eq!(ours.len(), snaps.len(), "snapshot count");
    let mut diffs: Vec<String> = Vec::new();
    for (si, (oracle, rust)) in snaps.iter().zip(&ours).enumerate() {
        let on = oracle["nodes"].as_array().expect("nodes");
        let by_path: std::collections::HashMap<&str, &serde_json::Value> = rust.iter().map(|n| (n["path"].as_str().unwrap_or(""), n)).collect();
        if on.len() != rust.len() {
            diffs.push(format!("snap {si}: {} oracle nodes, {} ours", on.len(), rust.len()));
        }
        for o in on {
            let path = o["path"].as_str().unwrap_or("");
            let Some(r) = by_path.get(path) else {
                diffs.push(format!("snap {si} {path}: only the oracle has it ({} {})", o["type"], o["text"]));
                continue;
            };
            if o["type"] != r["type"] {
                diffs.push(format!("snap {si} {path}: type {} vs ours {}", o["type"], r["type"]));
            }
            let ot = o["text"].as_str().unwrap_or("");
            let rt = r["text"].as_str().unwrap_or("");
            if ot != rt {
                diffs.push(format!("snap {si} {path}: text {ot:?} vs ours {rt:?}"));
            }
            for field in ["alpha", "corner_radius"] {
                let (a, b) = (o[field].as_f64(), r[field].as_f64());
                if let (Some(a), Some(b)) = (a, b)
                    && (a - b).abs() > 1e-4
                {
                    diffs.push(format!("snap {si} {path}: {field} {a} vs ours {b}"));
                }
            }
            if o["masking"] != r["masking"] {
                diffs.push(format!("snap {si} {path}: masking {} vs ours {}", o["masking"], r["masking"]));
            }
            for field in ["colour", "draw_colour"] {
                if let (Some(a), Some(b)) = (o[field].as_array(), r[field].as_array()) {
                    for (i, (x, y)) in a.iter().zip(b.iter()).enumerate() {
                        if let (Some(x), Some(y)) = (x.as_f64(), y.as_f64())
                            && (x - y).abs() > 1.0 / 255.0 + 1e-6
                        {
                            diffs.push(format!("snap {si} {path}: {field}[{i}] {x} vs ours {y}"));
                        }
                    }
                }
            }
            if let (Some(a), Some(b)) = (o["quad"].as_array(), r["quad"].as_array()) {
                for (ci, (x, y)) in a.iter().zip(b.iter()).enumerate() {
                    // the counter's width only ever grows (`mainContent.Width = Math.Max(...)`) and the oracle's
                    // widest text came from its real clocks (run-varying, see SCHEMA): its left edge is not compared
                    if path.starts_with("0.0") && (ci == 0 || ci == 6) {
                        continue;
                    }
                    if let (Some(x), Some(y)) = (x.as_f64(), y.as_f64())
                        && (x - y).abs() > 0.6
                    {
                        diffs.push(format!("snap {si} {path}: quad {:?} vs ours {:?}", o["quad"], r["quad"]));
                        break;
                    }
                }
            }
        }
        for r in rust {
            let path = r["path"].as_str().unwrap_or("");
            if !on.iter().any(|o| o["path"].as_str() == Some(path)) {
                diffs.push(format!("snap {si} {path}: only ours has it ({} {:?})", r["type"], r["text"]));
            }
        }
        let _ = &mut diffs;
    }
    assert!(diffs.is_empty(), "{} differences:\n{}", diffs.len(), diffs.iter().take(25).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn tooltip_is_a_gray1_box_of_two_columns() {
    let Some(mut tree) = tree() else { return };
    let root = tree.root();
    let mut tip = FpsTooltip::build(&mut tree, root);
    tip.set_rows(&mut tree, &[("Main".into(), "812/1000 fps (1.60 ms)".into()), ("Audio".into(), "250 fps (4.00 ms)".into())]);
    tree.update();
    tip.fit_columns(&mut tree);
    tree.update();
    let node = tree.node(tip.root);
    assert_eq!(node.corner_radius, 15.0);
    assert!(node.masking);
    let size = tree.draw_size(tip.root);
    // margins: left 5 + names + the gap + 190 + right 10 wide, two lines and 10 above and below tall
    assert!(size.x > 5.0 + 190.0 + 10.0 && size.y > 20.0, "{size:?}");
}
