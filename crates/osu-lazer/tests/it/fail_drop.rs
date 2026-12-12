//! The fail animation of the hit objects (lazer: `FailAnimationContainer.applyToPlayfield`, `dropOffScreen`,
//! `HitObjectContainer.FadeOut(duration / 2)`): from the fail time on the gameplay clock every object turns, shrinks to half and drops
//! 400 px over 2500 ms (linear), and the hit object container fades out over 1250 ms.
//!
//! The oracle test below captures lazer's live failing play (`ui-tree fail`, golden `fail-drop/fail-drop.json`,
//! `check/capture_fail_drop.sh`, two runs identical but `wall_ms`/`host_time`): the track slows with the fail, so host
//! times mean little, but every snapshot records its gameplay clock time and the drop transforms run on that clock
//! (`BeginAbsoluteSequence(failTime)` with `failTime = playfield.Time.Current` at `Start`). The fail time is read from
//! the golden's container fade (the same 7352.0 ms from every mid-fade snapshot), ours is started at that gameplay
//! time, and the container alpha plus the position and scale of the objects that were on screen at the fail are
//! compared at each snapshot's gameplay time. Rotation is not compared: the random draw per object depends on every
//! RNG draw before the fail, which differs between the oracle's no-input play and this autoplay capture. Objects that
//! only appear after the fail (on the slowed clock) are not compared: lazers pooled drawables give them the drop from
//! inconsistent starts (the 8384 slider from its appearance, the 8779 slider and 9173 circle from the fail time).

use osu_lazer::playfield::capture::{assets, root, Capture};
use serde_json::Value;

#[test]
fn objects_drop_shrink_and_fade_on_the_gameplay_clock() {
    if !assets().join("Fonts.Torus.Torus-Regular.bin").exists() || !root().join("reference/maps/linear.osu").exists() {
        skipped!("the lazer assets or reference/maps/linear.osu are missing");
        return;
    }
    let mut cap = Capture::new("linear", 1920, 1080);
    cap.advance_to(5900.0);
    let container = cap.playfield.stage.hit_object_container;
    // objects alive and not judged for the next 700 ms
    let alive: Vec<_> = cap
        .tree
        .node(container)
        .children
        .iter()
        .copied()
        .filter(|&c| cap.tree.node(c).hit_object.as_ref().is_some_and(|h| h.start_time > 6560.0 && h.state == "Idle"))
        .map(|c| (c, cap.tree.node(c).position, cap.tree.node(c).scale))
        .collect();
    assert!(!alive.is_empty(), "no object is alive and waiting at 5900 ms");
    cap.playfield.start_fail(&mut cap.tree, 5900.0);
    cap.advance_to(6525.0);
    assert!((cap.tree.node(container).alpha - 0.5).abs() < 0.02, "container alpha {}", cap.tree.node(container).alpha);
    for (c, pos, scale) in alive {
        let n = cap.tree.node(c);
        // 625 / 2500 of the way: 100 px down, scale 1 - 0.5 * 0.25, a turn of a quarter of the random rotation (within +-90 degrees)
        assert!((n.position.y - (pos.y + 100.0)).abs() < 1.0, "y {} from {}", n.position.y, pos.y);
        assert!((n.position.x - pos.x).abs() < 1e-3);
        assert!((n.scale.x - scale.x * 0.875).abs() < 1e-3, "scale {} from {}", n.scale.x, scale.x);
        assert!(n.rotation.abs() <= 90.0 * 0.25 + 1e-3, "rotation {}", n.rotation);
    }
}

/// PROVEN against the oracle: the hit object container's fade and the drop (position) and shrink (scale) of the
/// objects on screen at the fail, at the golden snapshots' gameplay times (host 7800..10000 ms, gameplay
/// 7535.653..8587.253 ms on the slowed clock). The fail time (7352.0 ms gameplay) is read from the golden's own
/// container alpha at each mid-fade snapshot (all agree), and ours starts its drop there.
/// Planted fault that fails it: a drop of 300 px for 400 (the positions are ~7..48 px off at these times).
#[test]
fn fail_drop_matches_lazer_at_gameplay_times() {
    let path = root().join("reference/golden/fail-drop/fail-drop.json");
    if !path.exists() || !assets().join("Fonts.Torus.Torus-Regular.bin").exists() || !root().join("reference/maps/linear.osu").exists() {
        skipped!("{} or the lazer assets or reference/maps/linear.osu are missing", path.display());
        return;
    }
    let g: Value = serde_json::from_str(&std::fs::read_to_string(&path).expect("golden")).expect("golden json");
    let snaps = g["snapshots"].as_array().expect("snapshots");
    let container_alpha = |s: &Value| -> f64 {
        s["nodes"].as_array().expect("nodes").iter().find(|n| n["type"] == "HitObjectContainer").expect("HitObjectContainer")["alpha"].as_f64().expect("container alpha")
    };
    // the fail time from the container fade (1250 ms linear): every mid-fade snapshot must give the same time
    let mut fail_time: Option<f64> = None;
    for s in snaps {
        let (at, a) = (s["gameplay_time"].as_f64().expect("gameplay_time"), container_alpha(s));
        if (0.0..1.0).contains(&a) {
            let est = at - 1250.0 * (1.0 - a);
            match fail_time {
                None => fail_time = Some(est),
                Some(f) => assert!((est - f).abs() < 0.05, "container fade gives fail time {est} at gameplay {at}, first gave {f}"),
            }
        }
    }
    let fail_time = fail_time.expect("a mid-fade snapshot");
    assert!((fail_time - 7352.0).abs() < 0.05, "the fail time is {fail_time} ms gameplay");

    // the objects on screen at the fail: the top-level hit objects of the first mid-fade snapshot with a drop scale
    let top = |s: &Value| -> Vec<(String, f64, Vec<f64>, Vec<f64>)> {
        s["nodes"]
            .as_array()
            .expect("nodes")
            .iter()
            .filter(|n| matches!(n["hit_object"]["type"].as_str(), Some("HitCircle" | "Slider" | "Spinner")))
            .map(|n| {
                (
                    n["hit_object"]["type"].as_str().expect("object type").to_string(),
                    n["hit_object"]["start_time"].as_f64().expect("start time"),
                    (0..2).map(|i| n["position"][i].as_f64().expect("position")).collect(),
                    (0..2).map(|i| n["scale"][i].as_f64().unwrap_or(1.0)).collect(),
                )
            })
            .collect()
    };
    let mid: Vec<&Value> = snaps.iter().filter(|s| (0.0..1.0).contains(&container_alpha(s))).collect();
    assert!(mid.len() >= 5, "mid-fade snapshots: {}", mid.len());
    let on_screen: Vec<(String, f64)> = top(mid[0]).into_iter().filter(|(_, _, _, sc)| (sc[0] - 1.0).abs() > 0.001).map(|(t, s, _, _)| (t, s)).collect();
    assert!(!on_screen.is_empty(), "objects on screen at the fail");

    let mut cap = Capture::new("linear", 1920, 1080);
    cap.advance_to(fail_time);
    cap.playfield.start_fail(&mut cap.tree, fail_time);
    let container = cap.playfield.stage.hit_object_container;

    for s in &mid {
        let at = s["gameplay_time"].as_f64().expect("gameplay_time");
        cap.advance_to(at);
        let want_alpha = container_alpha(s);
        let got_alpha = f64::from(cap.tree.node(container).alpha);
        assert!((got_alpha - want_alpha).abs() <= 0.004, "gameplay {at}: container alpha {got_alpha} vs lazer {want_alpha}");
        for (ty, start) in &on_screen {
            let Some(gold) = top(s).into_iter().find(|(t, st, _, _)| t == ty && (st - start).abs() < 0.01) else { continue };
            let ours = cap
                .tree
                .node(container)
                .children
                .iter()
                .copied()
                .find_map(|c| {
                    let n = cap.tree.node(c);
                    let h = n.hit_object.as_ref()?;
                    let kind_ok = match ty.as_str() {
                        "HitCircle" => h.kind == "HitCircle" || h.kind == "Circle",
                        _ => h.kind == ty.as_str(),
                    };
                    kind_ok.then_some(c).filter(|_| (h.start_time - start).abs() < 0.01)
                })
                .unwrap_or_else(|| panic!("gameplay {at}: our {ty} at {start} is not alive any more"));
            let n = cap.tree.node(ours);
            assert!((f64::from(n.position.x) - gold.2[0]).abs() <= 0.5, "gameplay {at}: {ty}@{start} x {} vs lazer {}", n.position.x, gold.2[0]);
            // y tolerance 1.0 px (not the usual 0.5): our passes land up to one 4 ms host step past the golden's
            // gameplay time (the capture prints the overshoot), which is 0.64 px of drop at these times
            assert!((f64::from(n.position.y) - gold.2[1]).abs() <= 1.0, "gameplay {at}: {ty}@{start} y {} vs lazer {} (drop)", n.position.y, gold.2[1]);
            assert!((f64::from(n.scale.x) - gold.3[0]).abs() <= 0.01, "gameplay {at}: {ty}@{start} scale {} vs lazer {} (shrink)", n.scale.x, gold.3[0]);
            assert!((f64::from(n.scale.y) - gold.3[1]).abs() <= 0.01, "gameplay {at}: {ty}@{start} scale y {} vs lazer {}", n.scale.y, gold.3[1]);
        }
    }
}
