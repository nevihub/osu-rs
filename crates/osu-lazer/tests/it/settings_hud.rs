//! HUD settings against lazer's own live `Player` (oracle `ui-tree fail`: a play with no input, so no replay: lazer's key counters follow
//! `OsuSetting.KeyOverlay` only without a replay, `AlwaysVisible` is `HasReplayLoaded`). Goldens in `reference/golden/fail-layer`, 17 frames at
//! 7104..7168 ms each, made with `ui-tree fail --only-present --step-ms 4 --skin argon --size 1920x1080 --map reference/maps/linear.osu --times
//! 7104,7108,...,7168`, plus `--setting` as named; the two runs of each new file are identical but for `wall_ms` (the command's trace lists one event
//! more in one of them in a few cases: `same_dump.py` says SAME for the snapshots):
//! - `fail.json`: the defaults (`KeyOverlay` off, `GameplayLeaderboard` on),
//! - `fail-key-overlay-on.json`: `--setting KeyOverlay=on`,
//! - `fail-leaderboard-off.json`: `--setting GameplayLeaderboard=off`.
//!
//! What is compared is the setting's effect on the tree: how many nodes of the key counter display's or the leaderboard's subtree are present,
//! and the display's size (`--only-present` leaves out a node whose alpha is 0 with everything under it). Skips without the goldens or the assets.

use crate::common::{present_nodes, root};
use osu_lazer::hud::feed::{HudSetup, KeyState};
use osu_lazer::hud::keys::KeyCounterDisplay;
use osu_lazer::hud::leaderboard::GameplayLeaderboard;
use osu_lazer::hud::textures::HudTextures;
use osu_lazer::hud::util::Uprights;
use osu_ui::*;
use serde_json::Value;

/// (present nodes in the subtree, its size) of the first node of `ty` in every snapshot of a golden. `skip_box`: not counting the `Box` that
/// lazer's `Circle` of a key counter's indicator holds (ours draws the circle without it: 3 nodes fewer, not what the setting changes).
fn golden_subtrees(file: &str, ty: &str, skip_box: bool) -> Option<Vec<(usize, [f64; 2])>> {
    let path = root().join("reference/golden/fail-layer").join(file);
    if !path.exists() || !root().join(".assets/lazer/Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!("{} or .assets/lazer is missing", path.display());
        return None;
    }
    let g: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("golden")).expect("golden json");
    let mut out = Vec::new();
    for snap in g["snapshots"].as_array().expect("snapshots") {
        let nodes = snap["nodes"].as_array().expect("nodes");
        let i = nodes.iter().position(|n| n["type"] == ty).unwrap_or_else(|| panic!("{file}: no {ty}"));
        let head = nodes[i]["path"].as_str().expect("path");
        let count = nodes[i..].iter().filter(|n| n["path"].as_str().is_some_and(|p| p == head || p.starts_with(&format!("{head}."))) && !(skip_box && n["type"] == "Box")).count();
        let size = &nodes[i]["size"];
        out.push((count, [size[0].as_f64().expect("w"), size[1].as_f64().expect("h")]));
    }
    Some(out)
}

fn host(tree: &mut Tree) -> NodeId {
    tree.set_fonts(osu_lazer::results::slice::load_results_fonts(&root().join(".assets/lazer")));
    let root_id = tree.root();
    tree.set_size(root_id, v2(1366.0, 768.0));
    tree.add(root_id, Kind::Container)
}

/// Ours with the setting as given: (present nodes, size) of the key counter display once its 100 ms fade is over.
fn ours_keys(key_overlay: bool) -> (usize, [f64; 2]) {
    let mut tree = Tree::new();
    let clock = tree.add_clock(0.0);
    let parent = host(&mut tree);
    tree.set_clock(parent, Some(clock));
    let (mut uprights, mut circulars) = (Uprights::default(), Vec::new());
    // `HudSetup { replay_loaded: false, key_overlay }`: lazer's `AlwaysVisible || ConfigVisibility`
    let setup = HudSetup { key_overlay, ..HudSetup::default() };
    let mut keys = KeyCounterDisplay::add(&mut tree, parent, &mut uprights, &mut circulars, setup.replay_loaded || setup.key_overlay);
    // the feed's first frame: no key pressed yet (the counts' texts "0")
    keys.update(&mut tree, &[KeyState::default(); 3]);
    tree.set_clock_time(clock, 1000.0);
    tree.update();
    let size = tree.node(keys.root).size;
    (present_nodes(&tree, keys.root).iter().filter(|n| n["type"] != "Box").count(), [f64::from(size.x), f64::from(size.y)])
}

/// Ours with the setting as given: the present nodes of the leaderboard's subtree after its 100 ms fade.
fn ours_leaderboard(configured: bool) -> usize {
    let mut tree = Tree::new();
    let clock = tree.add_clock(0.0);
    let parent = host(&mut tree);
    tree.set_clock(parent, Some(clock));
    let textures = HudTextures::load(&root().join(".assets/lazer"));
    let mut board = GameplayLeaderboard::add(&mut tree, parent, &HudSetup::default(), &textures);
    board.set_visibility(&mut tree, configured, true, false);
    tree.set_clock_time(clock, 1000.0);
    tree.update();
    present_nodes(&tree, board.root).len()
}

fn check_keys(golden: &str, key_overlay: bool) {
    let Some(want) = golden_subtrees(golden, "ArgonKeyCounterDisplay", true) else { return };
    let (count, size) = ours_keys(key_overlay);
    for (i, (n, s)) in want.iter().enumerate() {
        assert_eq!(count, *n, "{golden} frame {i}: present nodes of the key counter display (KeyOverlay={key_overlay})");
        assert!((size[0] - s[0]).abs() < 0.01 && (size[1] - s[1]).abs() < 0.01, "{golden} frame {i}: size {size:?} against lazer's {s:?}");
    }
}

fn check_leaderboard(golden: &str, configured: bool) {
    let Some(want) = golden_subtrees(golden, "DrawableGameplayLeaderboard", false) else { return };
    let count = ours_leaderboard(configured);
    for (i, (n, _)) in want.iter().enumerate() {
        assert_eq!(count, *n, "{golden} frame {i}: present nodes of the gameplay leaderboard (GameplayLeaderboard={configured})");
    }
}

/// Row "Setting: Always show key overlay": off, lazer's live play has no visible counters (the display has size 0); on, the three counters and
/// their texts (21 present nodes without the circles' boxes, 161.5 x 45).
#[test]
fn key_overlay_off_hides_the_counters_as_in_lazer() {
    check_keys("fail.json", false);
}

#[test]
fn key_overlay_on_shows_the_counters_as_in_lazer() {
    check_keys("fail-key-overlay-on.json", true);
}

/// Planted fault, kept as a test: a display that ignores the setting fails the on compare.
#[test]
#[should_panic(expected = "present nodes of the key counter display")]
fn a_key_display_that_ignores_the_setting_fails_the_on_compare() {
    check_keys("fail-key-overlay-on.json", false);
}

/// Row "Setting: Always show gameplay leaderboard": on (lazer's default), the tracked score's panel is in the tree (16 present nodes); off, the
/// flow fades out and only the container nodes stay (3).
#[test]
fn leaderboard_on_shows_the_score_as_in_lazer() {
    check_leaderboard("fail.json", true);
}

#[test]
fn leaderboard_off_hides_the_score_as_in_lazer() {
    check_leaderboard("fail-leaderboard-off.json", false);
}

/// Planted fault, kept as a test: a leaderboard that ignores the setting fails the off compare.
#[test]
#[should_panic(expected = "present nodes of the gameplay leaderboard")]
fn a_leaderboard_that_ignores_the_setting_fails_the_off_compare() {
    check_leaderboard("fail-leaderboard-off.json", true);
}
