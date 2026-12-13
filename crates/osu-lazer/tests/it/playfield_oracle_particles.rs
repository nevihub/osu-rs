//! Replay the oracle's actual 4 ms scripts into both Classic star spewers.
//! The movement script and active phases are inputs. The seeded particle slots,
//! local-space motion, scale, rotation and alpha are independently compared.

use osu_lazer::legacy::skin::STABLE_MAGIC_SCALE_FACTOR;
use osu_lazer::playfield::particles::{CursorParticles, Spewer};
use osu_lazer::rng;
use osu_ui::{v2, Color4, Texture, Tree};

use crate::common::{golden_json_silent, root};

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
    check("cursor-particles");
}

#[test]
fn cursor_particles_follow_bursts_and_stationary_positions() {
    check("bursts");
}

fn check(name: &str) {
    let Some(gold) = golden_json_silent(&root().join(format!("reference/golden/cursor-particles/{name}.json"))) else {
        skipped!("capture_port.py --only particles required for {name}");
        return;
    };
    let mut script = gold["script"].as_array().unwrap().iter().peekable();
    let snaps = gold["snapshots"].as_array().expect("snapshots");
    assert_eq!(snaps.len(), 33);
    let times: Vec<f64> = snaps.iter().map(|s| s["time"].as_f64().expect("time")).collect();

    rng::reseed(rng::ORACLE_SEED);
    let mut tree = Tree::new();
    let root_node = tree.root();
    let scale = 1080.0 / 768.0;
    tree.set_size(root_node, v2(1920.0 / scale, 768.0));
    tree.set_scale(root_node, v2(scale, scale));
    // Classic star2@2x.png is 66 x 68. Its adjusted sprite size sets the local origin.
    let tex = Texture::from_rgba("star2", "resources", vec![255; 4 * 66 * 68], 66, 68, 2.0 * STABLE_MAGIC_SCALE_FACTOR).unwrap();
    // lazer: `StarBreakAdditive`, (255, 182, 193) when the skin sets none (the classic skin sets none).
    let colour = Color4::new(1.0, 182.0 / 255.0, 193.0 / 255.0, 1.0);
    let mut particles = CursorParticles::add(&mut tree, root_node, tex, colour);

    let end = *times.last().expect("times");
    let mut t = 0.0;
    while t <= end {
        particles.begin_input(t);
        while script.peek().is_some_and(|m| m["t"].as_f64().unwrap() <= t) {
            let m = script.next().unwrap();
            assert_eq!(m["type"], "move");
            particles.on_mouse_move(v2(m["x"].as_f64().unwrap() as f32, m["y"].as_f64().unwrap() as f32));
        }
        particles.finish_input();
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
            for (label, spewer) in [("break", &particles.break_spewer), ("kiai", &particles.kiai_spewer)] {
                check_slots(name, label, t, &snap[label], spewer);
            }
        }
        t += 4.0;
    }
    assert!(script.next().is_none());
}

fn check_slots(name: &str, label: &str, t: f64, snap: &serde_json::Value, spewer: &Spewer) {
    let slots = snap["slots"].as_array().expect("run capture_port.py --only particles");
    let mut have = spewer.particles().iter().filter(|p| p.duration != 0.0);
    for (i, slot) in slots.iter().enumerate() {
        let p = have.next().expect("missing particle");
        let age = t as f32 - p.start_time;
        let pos = p.position_at_time(age, 240.0, 1000.0);
        let values = [p.start_time, p.duration, p.end_scale, p.velocity.x, p.velocity.y,
            p.start_position.x, p.start_position.y, p.start_angle, p.end_angle, pos.x, pos.y,
            p.alpha_at_time(age), p.scale_at_time(age), p.angle_at_time(age)];
        assert_eq!(slot.as_array().unwrap().len(), values.len());
        for (field, got) in values.into_iter().enumerate() {
            let want = slot[field].as_f64().unwrap() as f32;
            let epsilon = if matches!(field, 5 | 6 | 9 | 10) { 0.00025 } else { 0.0 };
            assert!((want - got).abs() <= epsilon, "{name} {label} t={t} slot={i} field={field} got {got} expected {want}");
        }
    }
    assert!(have.next().is_none(), "{name} {label} t={t} extra particle");
}

#[test]
fn gameplay_kiai_stars_match_the_player_through_replay_subframes() {
    use osu_lazer::argon::SkinKind;
    use osu_lazer::playfield::capture::{assets, Capture, PlaySettings};
    let Some(gold) = golden_json_silent(&root().join("reference/golden/cursor-particles/kiai-gameplay.json")) else {
        skipped!("capture_port.py --only particles required for player kiai");
        return;
    };
    if !assets().join("Fonts.Torus.Torus-Regular.bin").is_file() || !root().join(".assets/lazer-classic/hitcircle@2x.png").is_file()
        || !root().join("reference/maps/linear.osu").is_file() || !root().join("reference/golden/linear.NM.autoplay.json").is_file() {
        skipped!("linear and classic player assets required");
        return;
    }
    let snaps = gold["snapshots"].as_array().expect("snapshots");
    assert_eq!(snaps.len(), 21);
    let cfg = PlaySettings { platform_offset: snaps[0]["platform_offset_ms"].as_f64().unwrap(), ..Default::default() };
    let mut cap = Capture::with_settings("linear", 1920, 1080, SkinKind::Legacy, "", &cfg);
    for s in snaps {
        let t = s["gameplay_time"].as_f64().unwrap();
        cap.advance_to(t);
        let (spewer, active) = cap.kiai_spewer().expect("Classic stars");
        let snap = &s["player_kiai_particles"];
        assert_eq!(snap["active"].as_bool(), Some(active), "active at {t}");
        assert_eq!(alive(spewer, t), snap["alive"].as_u64().unwrap() as usize, "alive at {t}");
        check_slots("linear", "kiai", t, snap, spewer);
    }
    assert_eq!(snaps.last().unwrap()["player_kiai_particles"]["slots"].as_array().unwrap().len(), 38);
}
