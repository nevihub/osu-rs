//! The menu's beat pieces against the oracle's `menu-beat` target (`tools/lazer-oracle/MainMenuBeatTarget.cs`):
//! lazer's `MenuSideFlashes` and `KiaiMenuFountains` hosted under a fixed beat provider (500 ms beats in 3/4,
//! effect points kiai at 2000-2200, 2400-4000, 6000-7400, channel amplitudes left 0.85 / right 0.05), stepped at
//! 4 ms. Golden `reference/golden/ui/menu-beat/menu-beat.json` (two fresh oracle runs identical apart from
//! `wall_ms`/`host_time`).
//!
//! Compared: the side flashes' box alphas at every snapshot (when they fire, the fade-in/fade-out timing and the
//! amplitude-to-alpha rule, kiai and non-kiai multipliers, the 0.1 floor), the fountains' spewer `Active` spans
//! and alive particle counts (when a shot fires, how long it lasts, how many particles: 240 a second for 800 ms),
//! and the fountain sounds played (which sample at what time, from the trace: `Gameplay/Argon/fountain-shoot`
//! and `.../fountain-loop`). Particle positions and random velocities are not compared.

use osu_lazer::main_menu::beat::{Amplitudes, BeatSource, BeatSynced, EffectPoint, TimingPoint};
use osu_lazer::main_menu::misc::SideFlashes;
use osu_lazer::star_fountain::{FountainKind, FountainSound, KiaiFountains};
use osu_lazer::rng;
use osu_ui::{Texture, Tree};
use serde_json::Value;
use crate::common::root;

fn golden() -> Option<Value> {
    let path = root().join("reference/golden/ui/menu-beat/menu-beat.json");
    let text = std::fs::read_to_string(&path).ok()?;
    Some(serde_json::from_str(&text).expect("golden json"))
}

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

fn alive(particles: &[osu_lazer::playfield::particles::FallingParticle], t: f64) -> usize {
    let t = t as f32;
    particles.iter().filter(|p| p.duration != 0.0 && p.start_time <= t && t < p.start_time + p.duration).count()
}

/// One stepped run of both beat pieces under the oracle's fixed provider; returns per-snapshot
/// (left flash alpha, right flash alpha, [left active, left alive, right active, right alive])
/// and the sound plays (time, sample name).
type Snap = (f64, f32, f32, [usize; 2], [bool; 2]);

fn run(times: &[f64]) -> (Vec<Snap>, Vec<(f64, &'static str)>) {
    rng::reseed(rng::ORACLE_SEED);
    let mut tree = Tree::new();
    let root_node = tree.root();
    tree.set_size(root_node, osu_ui::v2(1366.0, 768.0));
    let flashes = SideFlashes::new(&mut tree, root_node);
    let tex = Texture::from_rgba("t", "resources", vec![255; 4 * 4], 2, 2, 2.0).expect("texture");
    let mut fountains = KiaiFountains::add(&mut tree, root_node, FountainKind::Menu, tex);
    let boxes = tree.node(flashes.node()).children.clone();
    assert_eq!(boxes.len(), 2, "the two flash boxes");
    let mut beat = BeatSynced::new(0.0);
    let mut snaps = Vec::new();
    let mut sounds: Vec<(f64, &'static str)> = Vec::new();
    let end = times.iter().cloned().fold(0.0, f64::max);
    let mut t = 0.0;
    while t <= end {
        tree.set_clock_time(osu_ui::ClockId(0), t);
        let src = source(t);
        flashes.update(&mut tree, &src, t, 1.0);
        let _ = beat.update(&src, t, 1.0);
        let effect = beat.effect;
        fountains.update(&mut tree, t, effect.kiai, effect.time, t, true, true);
        for s in fountains.take_sounds() {
            match s {
                FountainSound::Shoot => sounds.push((t, "Gameplay/Argon/fountain-shoot")),
                FountainSound::LoopStart => sounds.push((t, "Gameplay/Argon/fountain-loop")),
                // volume changes and stops are not sample plays (the oracle trace has no entry for them)
                FountainSound::LoopVolume(_) | FountainSound::LoopStop => {}
            }
        }
        tree.update();
        if times.contains(&t) {
            snaps.push((
                t,
                tree.node(boxes[0]).alpha,
                tree.node(boxes[1]).alpha,
                [alive(fountains.left_particles(), t), alive(fountains.right_particles(), t)],
                [fountains.left_active(), fountains.right_active()],
            ));
        }
        t += 4.0;
    }
    (snaps, sounds)
}

/// The flashes' alphas, the fountains' active spans and alive counts, snapshot by snapshot.
#[test]
fn side_flashes_and_kiai_fountains_match_the_oracle() {
    let Some(gold) = golden() else {
        skipped!("no golden reference/golden/ui/menu-beat/menu-beat.json");
        return;
    };
    let snaps = gold["snapshots"].as_array().expect("snapshots");
    assert!(snaps.len() >= 30, "{} snapshots", snaps.len());
    let times: Vec<f64> = snaps.iter().map(|s| s["time"].as_f64().expect("time")).collect();
    let (ours, _) = run(&times);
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
        let theirs = snap["fountains"].as_array().expect("fountains extra");
        assert_eq!(theirs.len(), 2);
        for (i, (have_alive, have_active)) in [(o.3[0], o.4[0]), (o.3[1], o.4[1])].iter().enumerate() {
            assert_eq!(*have_active, theirs[i]["active"].as_bool().expect("active"), "fountain {i} active at {t} ms");
            assert_eq!(*have_alive, theirs[i]["alive"].as_u64().expect("alive") as usize, "fountain {i} alive particles at {t} ms");
        }
    }
    eprintln!("side flashes: {} snapshots, worst alpha difference {worst_alpha:e}", times.len());
}

/// Which fountain sample plays at what time (the trace's `sample` entries).
#[test]
fn fountain_sounds_match_the_oracle() {
    let Some(gold) = golden() else {
        skipped!("no golden reference/golden/ui/menu-beat/menu-beat.json");
        return;
    };
    let snaps = gold["snapshots"].as_array().expect("snapshots");
    let times: Vec<f64> = snaps.iter().map(|s| s["time"].as_f64().expect("time")).collect();
    let (_, ours) = run(&times);
    let theirs: Vec<(f64, String)> = gold["trace"]
        .as_array()
        .expect("trace")
        .iter()
        .filter(|e| e["kind"] == "sample")
        .map(|e| (e["t"].as_f64().expect("t"), e["name"].as_str().expect("name").to_string()))
        .collect();
    assert!(!theirs.is_empty(), "the golden has fountain samples");
    let ours: Vec<(f64, String)> = ours.into_iter().map(|(t, n)| (t, n.to_string())).collect();
    assert_eq!(ours, theirs, "fountain sample plays (time, name)");
}
