//! The skip button's click against lazer's own play: the oracle's `ui-tree player` (autoplay of `linear.osu`) with a script that moves onto the
//! overlay's strip and clicks at host 700 ms, then clicks again at 1500 ms (`check/capture_skip_click.sh` in osu-lazer, golden
//! `reference/golden/ui/events/skip-click.json`, two runs identical apart from `wall_ms`).
//!
//! lazer: SkipOverlay.Button.OnClick -> `RequestSkip` -> Player.RequestIntroSkip -> `GameplayClockContainer.Skip`
//! (`MasterGameplayClockContainer.Skip`: seek to `GameplayStartTime - MINIMUM_SKIP_TIME`). What the golden shows: the play's clock is at
//! 440.098 ms at host 696 and at 3016 ms at host 700 (the jump), and runs on from there; the second click has no `mouse_down` on the
//! `Button` (it is not in the skip period any more). Ours: the strip takes the first click and not the second (`SkipOverlay::hit`), and the
//! target of the skip is the clock the oracle landed on (`play_keys::skip_target`).

use osu_app::play_keys::skip_target;
use osu_core::{load_playable, Mods};
use osu_lazer::hud::skip::SkipOverlay;
use osu_ui::*;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `gameplay_time` of the snapshot at host time `host`.
fn gameplay_at(golden: &serde_json::Value, host: f64) -> f64 {
    golden["snapshots"]
        .as_array()
        .expect("snapshots")
        .iter()
        .find(|s| s["host_time"].as_f64() == Some(host))
        .unwrap_or_else(|| panic!("no snapshot at host {host}"))["gameplay_time"]
        .as_f64()
        .expect("gameplay_time")
}

/// Whether a click at `p` presses the button when the play's clock reads `now` (the overlay loaded at clock 0, as `Player` creates it).
fn hit_at(start_time: f64, now: f64, p: Vec2) -> bool {
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(1920.0, 1080.0));
    let clock = tree.add_clock(0.0);
    let mut circulars = Vec::new();
    let mut skip = SkipOverlay::add(&mut tree, root, start_time, 0.0, 0.0, clock, &mut circulars).expect("there is time to skip");
    // frames of 4 ms with the pointer resting where the script put it, as the oracle steps
    let mut t = 0.0;
    while t < now {
        t = (t + 4.0).min(now);
        tree.set_clock_time(clock, t);
        skip.pre_update(&mut tree, t, 4.0, p);
        tree.update();
        skip.post_update(&mut tree);
        tree.update();
    }
    skip.hit(&tree, p)
}

#[test]
fn the_click_skips_to_the_second_before_the_gameplay_start_and_only_once() {
    let path = root().join("reference/golden/ui/events/skip-click.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        skipped!("{} is missing (osu-lazer/check/capture_skip_click.sh)", path.display());
        return;
    };
    let golden: serde_json::Value = serde_json::from_str(&text).expect("golden json");
    let bytes = std::fs::read(root().join("reference/maps/linear.osu")).expect("reference map");
    let map = load_playable(&bytes, &Mods::none()).expect("map");
    let first = map.objects.first().map(|o| (o.start_time, o.time_preempt));

    let before = gameplay_at(&golden, 696.0);
    let after = gameplay_at(&golden, 700.0);
    assert!((after - before).abs() > 1000.0, "the oracle's click jumped the play: {before} -> {after}");
    assert_eq!(skip_target(first, before), Some(after), "the skip lands where lazer's clock did");

    // the clock then runs on in 4 ms steps, and the click at host 1500 changes nothing
    let (a, b) = (gameplay_at(&golden, 1496.0), gameplay_at(&golden, 1504.0));
    assert!((b - a - 8.0).abs() < 1e-6, "no second jump: {a} -> {b}");
    assert_eq!(skip_target(first, a), None, "nothing is left to skip at {a}");

    // the click lands on the strip at the oracle's pointer (the overlay's centre) in the skip period, not after it
    let pointer = v2(960.0, 754.481_93);
    let start = first.map(|(s, p)| s - p.max(2000.0)).expect("an object");
    assert!(hit_at(start, before, pointer), "the strip takes the click at {before}");
    assert!(!hit_at(start, a, pointer), "the strip does not take it at {a}");
}
