//! The legacy cursor particles against the oracle's `cursor-particles` target
//! (`tools/lazer-oracle/SoundParticlesTarget.cs`): lazer's `LegacyCursorParticles` (the classic skin's
//! `star2` spewers) hosted alone, driven by a scripted mouse (every 4 ms step,
//! `tools/lazer-oracle/scripts/cursor-particles.json`) and a driver schedule (break spewer active
//! 400-2000 ms with Direction None/Left/Right/Omni in 400 ms phases, kiai spewer active 1200-2800 ms).
//! Golden `reference/golden/cursor-particles/cursor-particles.json` (two fresh runs identical apart
//! from `wall_ms`/`host_time`).
//!
//! Compared: each spewer's `Active` and alive particle count at every snapshot (when particles spawn
//! and how long they live), the spewers' colour, and at the last snapshot every filled slot's start
//! time, duration and end scale (the seeded random stream is drawn in the same order, so these are
//! exact). Not compared: particle positions and velocities (random, and the cursor velocity depends
//! on how the framework coalesces scripted mouse moves — the oracle's kiai particles carry velocity
//! (5, 0) where a move per 4 ms step would give (10, 0); counts and lifetimes do not depend on it).
//!
//! Frame order here mirrors the oracle's: the mouse move for a step is fed first, then the spewers
//! update, then the driver applies that step's schedule (in the oracle the driver drawable follows
//! the spewers in the tree, so a change at time t first spawns at t+4 — the golden's first spawns
//! are at 404/1204 ms).

use osu_lazer::playfield::particles::{CursorParticles, Spewer};
use osu_lazer::rng;
use osu_ui::{v2, Color4, Texture, Tree};
use serde_json::Value;

use crate::common::root;

fn golden() -> Option<Value> {
    let path = root().join("reference/golden/cursor-particles/cursor-particles.json");
    let text = std::fs::read_to_string(&path).ok()?;
    Some(serde_json::from_str(&text).expect("golden json"))
}

fn alive(spewer: &Spewer, t: f64) -> usize {
    let t = t as f32;
    spewer.particles().iter().filter(|p| p.duration != 0.0 && p.start_time <= t && t < p.start_time + p.duration).count()
}

/// The driver's schedule at host time `t`: (break active, kiai active, break keys (left, right)).
fn schedule(t: f64) -> (bool, bool, (bool, bool)) {
    let keys = if t < 800.0 {
        (false, false)
    } else if t < 1200.0 {
        (true, false)
    } else if t < 1600.0 {
        (false, true)
    } else {
        (true, true)
    };
    ((400.0..2000.0).contains(&t), (1200.0..2800.0).contains(&t), keys)
}

#[test]
fn cursor_particles_match_the_oracle_rules() {
    let Some(gold) = golden() else {
        skipped!("no golden reference/golden/cursor-particles/cursor-particles.json");
        return;
    };
    let snaps = gold["snapshots"].as_array().expect("snapshots");
    assert!(snaps.len() >= 30, "{} snapshots", snaps.len());
    let times: Vec<f64> = snaps.iter().map(|s| s["time"].as_f64().expect("time")).collect();

    rng::reseed(rng::ORACLE_SEED);
    let mut tree = Tree::new();
    let root_node = tree.root();
    tree.set_size(root_node, v2(1366.0, 768.0));
    let tex = Texture::from_rgba("t", "resources", vec![255; 4 * 4], 2, 2, 2.0).expect("texture");
    // lazer: `StarBreakAdditive`, (255, 182, 193) when the skin sets none (the classic skin sets none).
    let colour = Color4::new(1.0, 182.0 / 255.0, 193.0 / 255.0, 1.0);
    let mut particles = CursorParticles::add(&mut tree, root_node, tex, colour);

    let end = *times.last().expect("times");
    let mut t = 0.0;
    while t <= end {
        // The script's move at this step: x = 960 + t/4 window pixels, y = 540.
        particles.on_mouse_move(v2(960.0 + (t / 4.0) as f32, 540.0));
        particles.update(&mut tree, t);
        let (break_active, kiai_active, keys) = schedule(t);
        particles.set_break_time(break_active);
        particles.set_kiai_tracked(kiai_active);
        particles.set_keys(keys.0, keys.1);
        tree.update();

        if times.contains(&t) {
            let snap = snaps[times.iter().position(|x| *x == t).expect("snapshot")]["cursor_particles"].clone();
            let want_colour = snap["colour"].as_array().expect("colour");
            assert_eq!(want_colour.len(), 4);
            if t == 0.0 {
                for (have, want) in [colour.r, colour.g, colour.b, colour.a].iter().zip(want_colour) {
                    let d = (f64::from(*have) - want.as_f64().expect("colour component")).abs();
                    assert!(d <= 1e-6, "spewer colour {have} vs lazer {want}");
                }
            }
            let (want_break_active, want_kiai_active, _) = schedule(t);
            assert_eq!(snap["break"]["active"].as_bool(), Some(want_break_active), "break active at {t}");
            assert_eq!(snap["kiai"]["active"].as_bool(), Some(want_kiai_active), "kiai active at {t}");
            assert_eq!(alive(&particles.break_spewer, t), snap["break"]["alive"].as_u64().expect("alive") as usize, "break alive at {t} ms");
            assert_eq!(alive(&particles.kiai_spewer, t), snap["kiai"]["alive"].as_u64().expect("alive") as usize, "kiai alive at {t} ms");
        }
        t += 4.0;
    }

    // The final slots: start time, duration and end scale, slot by slot (exact: the seeded stream
    // is drawn in the same order when the spawn sequence matches).
    let last = &snaps[snaps.len() - 1]["cursor_particles"];
    for (label, spewer, want) in [
        ("break", &particles.break_spewer, last["break"]["slots"].as_array().expect("break slots")),
        ("kiai", &particles.kiai_spewer, last["kiai"]["slots"].as_array().expect("kiai slots")),
    ] {
        let have: Vec<(f32, f32, f32)> = spewer.particles().iter().filter(|p| p.duration != 0.0).map(|p| (p.start_time, p.duration, p.end_scale)).collect();
        assert_eq!(have.len(), want.len(), "{label}: filled slots (ours {} vs lazer {})", have.len(), want.len());
        for (i, ((start, duration, end_scale), w)) in have.iter().zip(want).enumerate() {
            let w: Vec<f64> = w.as_array().expect("slot").iter().map(|x| x.as_f64().expect("slot value")).collect();
            assert_eq!(*start, w[0] as f32, "{label} slot {i} start time");
            assert_eq!(*duration, w[1] as f32, "{label} slot {i} duration");
            assert_eq!(*end_scale, w[2] as f32, "{label} slot {i} end scale");
        }
        eprintln!("cursor-particles {label}: {} slots match", want.len());
    }
}
