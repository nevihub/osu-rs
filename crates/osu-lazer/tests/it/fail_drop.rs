//! The fail animation of the hit objects (lazer: `FailAnimationContainer.applyToPlayfield`, `dropOffScreen`,
//! `HitObjectContainer.FadeOut(duration / 2)`): from the fail time on the gameplay clock every object turns, shrinks to half and drops
//! 400 px over 2500 ms (linear), and the hit object container fades out over 1250 ms. The numbers come from the source (STRONG): the
//! oracle's `fail` target ran with the track slowing, so a tree compare needs the audio clock too (see `docs/lazer-port-gameplay-diff.md`).

use osu_lazer::playfield::capture::{assets, root, Capture};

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
