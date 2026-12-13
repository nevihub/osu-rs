//! Standalone `OsuFlashlight` damping against lazer's own drawable alone (oracle `ui-tree flashlight`, golden
//! `reference/golden/ui/flashlight/flashlight.json`, script `tools/lazer-oracle/scripts/flashlight.json` embedded in the golden):
//! a mouse script through the real root input manager on 4 ms stepped frames, covering a burst of three moves at one time, long
//! stationary stretches, a backward seek and a forward seek, at the default follow delay of 120 ms.
//!
//! The driver below only steps frames and hands each frame the script's moves (screen coordinates, converted to the drawable's
//! local units by the snapshot's draw size over the window size); every expected position comes from the golden's snapshots.
//! Planted fault: without the framework's one high-frequency `OnMouseMove` per frame, a stationary light stops dead instead of
//! damping on, and a moved frame follows only as far as its moves alone take it.

use osu_lazer::playfield::capture::root;
use osu_lazer::playfield::flashlight::{Flashlight, FlashlightSettings};
use serde_json::Value;

/// Compares the next golden snapshot when the stepped frame reaches its time (snapshots are taken in order, so the times after
/// the backward seek match on the second pass through them).
fn check_snapshot(snaps: &[Value], next: &mut usize, light: &Flashlight, now: f64, errors: &mut Vec<String>) {
    if *next >= snaps.len() || snaps[*next]["time"].as_f64() != Some(now) {
        return;
    }
    let state = &snaps[*next]["flashlight"];
    assert_eq!(state["size"][1].as_f64(), Some(f64::from(light.size())), "size at {now}");
    assert_eq!(state["dim"].as_f64(), Some(f64::from(light.dim())), "dim at {now}");
    let want = &state["position"];
    let (wx, wy) = (want[0].as_f64().expect("x"), want[1].as_f64().expect("y"));
    let got = light.position();
    if (f64::from(got[0]) - wx).abs() > 0.001 || (f64::from(got[1]) - wy).abs() > 0.001 {
        errors.push(format!("{now}: light at {got:?} but lazer [{wx}, {wy}]"));
    }
    *next += 1;
}

/// PROVEN against the oracle: every snapshot of the standalone flashlight run, burst, stationary damping and both seeks included.
#[test]
fn flashlight_damping_matches_lazer_standalone() {
    let dump = root().join("reference/golden/ui/flashlight/flashlight.json");
    if !dump.exists() {
        skipped!("{} is missing", dump.display());
        return;
    }
    let doc: Value = serde_json::from_slice(&std::fs::read(&dump).expect("golden")).expect("golden json");
    let snaps = doc["snapshots"].as_array().expect("snapshots");
    assert_eq!(snaps.len(), 37, "capture all phases of the input script");
    // this capture is the default follow delay and size; anything else is a different run and not this test's subject
    for s in snaps {
        assert_eq!(s["flashlight"]["follow_delay_ms"].as_f64(), Some(120.0), "golden follow delay");
        assert_eq!(s["flashlight"]["size_multiplier"].as_f64(), Some(1.0), "golden size multiplier");
    }
    let window = doc["size"].as_array().expect("window size");
    let draw = snaps[0]["nodes"][0]["draw_size"].as_array().expect("draw size");
    let scale = [draw[0].as_f64().expect("draw width") as f32 / window[0].as_f64().expect("width") as f32, draw[1].as_f64().expect("draw height") as f32 / window[1].as_f64().expect("height") as f32];
    let script = doc["script"].as_array().expect("input script");

    let mut light = Flashlight::new(FlashlightSettings::default());
    let mut errors = Vec::new();
    let mut next_snap = 0;
    let mut next_event = 0;
    // the t=0 frame: snapshot only, the script's first move lands on the next frame (elapsed frame time 0 moves nothing)
    light.update_with_moves(0.0, Vec::<[f32; 2]>::new(), 0, false, &[]);
    check_snapshot(snaps, &mut next_snap, &light, 0.0, &mut errors);
    let mut t = 0.0;
    while next_snap < snaps.len() {
        t += 4.0;
        assert!(t < 10_000.0, "snapshots not reached by t={t} ({next_snap} of {})", snaps.len());
        let mut moves = Vec::new();
        while next_event < script.len() && script[next_event]["type"] == "move" && script[next_event]["t"].as_f64().expect("event time") <= t {
            let e = &script[next_event];
            moves.push([e["x"].as_f64().expect("x") as f32 * scale[0], e["y"].as_f64().expect("y") as f32 * scale[1]]);
            next_event += 1;
        }
        light.update_with_moves(t, moves, 0, false, &[]);
        check_snapshot(snaps, &mut next_snap, &light, t, &mut errors);
        // a seek takes effect after its frame: the next frame's elapsed time spans the jump (capped by the follow delay)
        if next_event < script.len() && script[next_event]["type"] == "seek" && script[next_event]["t"].as_f64() == Some(t) {
            t = script[next_event]["seek_to"].as_f64().expect("seek_to");
            next_event += 1;
        }
    }
    assert_eq!(next_snap, snaps.len(), "every snapshot checked");
    assert!(errors.is_empty(), "the standalone flashlight differs from lazer:\n{}", errors.join("\n"));
}

/// Multiple replay updates can share one redraw. Check the whole group's final position against
/// lazer's Player, including passes where the replay cursor stays in the same place.
#[test]
fn batched_autoplay_passes_follow_the_player_golden() {
    use osu_lazer::playfield::{Playfield, capture::{Capture, assets, oracle_snaps}};
    let dump = root().join("reference/golden/ui/break-fl/spinner_heavy.json");
    if !dump.exists() || !root().join("reference/golden/spinner_heavy.NM.autoplay.json").exists()
        || !assets().join("Fonts.Torus.Torus-Regular.bin").exists()
    {
        skipped!("missing spinner_heavy autoplay, flashlight capture or fonts");
        return;
    }
    let doc: Value = serde_json::from_slice(&std::fs::read(&dump).unwrap()).unwrap();
    let mut passes = Capture::with_mods("spinner_heavy", 1920, 1080, osu_lazer::argon::SkinKind::Argon, "FL").driver;
    let mut light = Flashlight::new(FlashlightSettings::default());
    let mut batch = Vec::new();
    let snapshots = oracle_snaps(&dump);
    assert_eq!(snapshots.len(), 17);
    for (i, snap) in snapshots.iter().enumerate() {
        loop {
            let p = passes.next().unwrap();
            batch.push((p.time, Playfield::to_window([1920.0, 1080.0], p.input.x, p.input.y)));
            let reached = p.time >= snap.gameplay;
            if reached || batch.len() == 7 {
                light.update_with_passes(p.reference, batch.drain(..), 0, false, &[]);
            }
            if reached {
                break;
            }
        }
        let want = &doc["snapshots"][i]["player"]["flashlight"]["position"];
        for (axis, value) in light.position().into_iter().enumerate() {
            let pixel = want[axis].as_f64().unwrap() * 1080.0 / 768.0;
            assert!((f64::from(value) - pixel).abs() < 0.5, "{} axis {axis}: {value} vs {pixel}", snap.gameplay);
        }
    }
}
