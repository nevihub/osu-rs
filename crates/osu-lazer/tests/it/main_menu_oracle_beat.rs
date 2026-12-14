//! The menu's side flashes against the oracle's `menu-beat` target (`tools/lazer-oracle/MainMenuBeatTarget.cs`):
//! lazer's `MenuSideFlashes` hosted under a fixed beat provider (500 ms beats in 3/4,
//! effect points kiai at 2000-2200, 2400-4000, 6000-7400, channel amplitudes left 0.85 / right 0.05), stepped at
//! 4 ms. Golden `reference/golden/ui/menu-beat/menu-beat.json` (two fresh oracle runs identical apart from
//! `wall_ms`/`host_time`).
//!
//! Compared: the side flashes' box alphas at every snapshot (when they fire, the fade-in/fade-out timing and the
//! amplitude-to-alpha rule, kiai and non-kiai multipliers, the 0.1 floor).

use osu_lazer::main_menu::beat::{Amplitudes, BeatSource, EffectPoint, TimingPoint};
use osu_lazer::main_menu::misc::SideFlashes;
use osu_ui::Tree;
use crate::common::{golden_json_silent, root};

fn source(t: f64) -> BeatSource {
    BeatSource {
        clock_running: true,
        clock_time: t,
        clock_rate: 1.0,
        timing_points: Some(vec![TimingPoint { id: 1, time: 0.0, beat_length: 500.0, numerator: 3, omit_first_bar_line: false }]),
        effect_points: Some(vec![
            EffectPoint { time: 0.0, kiai: false },
            EffectPoint { time: 2000.0, kiai: true },
            EffectPoint { time: 2200.0, kiai: false },
            EffectPoint { time: 2400.0, kiai: true },
            EffectPoint { time: 4000.0, kiai: false },
            EffectPoint { time: 6000.0, kiai: true },
            EffectPoint { time: 7400.0, kiai: false },
        ]),
        amplitudes: Amplitudes { maximum: 0.85, left: 0.85, right: 0.05 },
        frequency_amplitudes: Vec::new(),
    }
}

/// One stepped run of the side flashes under the oracle's fixed provider; returns per-snapshot
/// (left flash alpha, right flash alpha).
type Snap = (f64, f32, f32);

fn run(times: &[f64]) -> Vec<Snap> {
    let mut tree = Tree::new();
    let root_node = tree.root();
    tree.set_size(root_node, osu_ui::v2(1366.0, 768.0));
    let flashes = SideFlashes::new(&mut tree, root_node);
    let boxes = tree.node(flashes.node()).children.clone();
    assert_eq!(boxes.len(), 2, "the two flash boxes");
    let mut snaps = Vec::new();
    let end = times.iter().cloned().fold(0.0, f64::max);
    let mut t = 0.0;
    while t <= end {
        tree.set_clock_time(osu_ui::ClockId(0), t);
        let src = source(t);
        flashes.update(&mut tree, &src, t, 1.0);
        tree.update();
        if times.contains(&t) {
            snaps.push((t, tree.node(boxes[0]).alpha, tree.node(boxes[1]).alpha));
        }
        t += 4.0;
    }
    snaps
}

/// The flashes' alphas, snapshot by snapshot.
#[test]
fn side_flashes_match_the_oracle() {
    let Some(gold) = golden_json_silent(&root().join("reference/golden/ui/menu-beat/menu-beat.json")) else {
        skipped!("no golden reference/golden/ui/menu-beat/menu-beat.json");
        return;
    };
    let snaps = gold["snapshots"].as_array().expect("snapshots");
    assert!(snaps.len() >= 30, "{} snapshots", snaps.len());
    let times: Vec<f64> = snaps.iter().map(|s| s["time"].as_f64().expect("time")).collect();
    let ours = run(&times);
    assert_eq!(ours.len(), times.len());
    let mut worst_alpha = 0.0_f32;
    for (snap, o) in snaps.iter().zip(&ours) {
        let t = snap["time"].as_f64().expect("time");
        let nodes = snap["nodes"].as_array().expect("nodes");
        let flashes = nodes.iter().find(|n| n["type"] == "MenuSideFlashes").expect("flashes node");
        let base = flashes["path"].as_str().expect("path").to_string();
        let alpha = |i: usize| -> f32 {
            nodes
                .iter()
                .find(|n| n["path"] == format!("{base}.{i}"))
                .unwrap_or_else(|| panic!("box {i} at {t}"))
                .get("alpha")
                .and_then(|a| a.as_f64())
                .unwrap_or(0.0) as f32
        };
        for (have, want, side) in [(o.1, alpha(0), "left"), (o.2, alpha(1), "right")] {
            worst_alpha = worst_alpha.max((have - want).abs());
            assert!((have - want).abs() <= 1.0 / 255.0, "{side} flash alpha at {t} ms: ours {have}, lazer {want}");
        }
    }
    eprintln!("side flashes: {} snapshots, worst alpha difference {worst_alpha:e}", times.len());
}
