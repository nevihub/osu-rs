//! The gameplay star fountains against lazer's own `Player` tree (`reference/golden/fountains/linear-argon-1080.json`, from
//! `ui-tree player --only-present --map reference/maps/linear.osu --skin argon --times 58760,58790,58900,59050,59300,59800 --size 1920x1080`
//! run twice with the same result): whether each spewer is in the tree (present) at those times, and where it sits and how big it is.
//!
//! `linear.osu` has one kiai section from 58516 ms (`58516,-100,4,2,1,90,0,1`); the golden's `gameplay_time` is the clock of the fountains.
//! The particles themselves are not compared (they draw from the process's random numbers, whose state differs from the oracle's at that time).

use osu_lazer::star_fountain::{FountainKind, KiaiFountains};
use osu_ui::*;
use serde_json::Value;

use crate::common::root;

/// 1920x1080 over lazer's 1365.333 x 768 scaled `Player` space
const SCALE: f32 = 1080.0 / 768.0;
const KIAI_START: f64 = 58516.0;

#[test]
fn gameplay_spewers_are_present_and_placed_as_in_lazer() {
    check("linear-argon-1080", true);
}

/// Row "Setting: Star fountains", PROVEN with the setting off: `KiaiGameplayFountains.Update` returns at once without `OsuSetting.StarFountains`,
/// so lazer's tree has no spewer at any of the same six times (golden `fountains/linear-argon-1080-off.json`, the command above plus `--setting
/// StarFountains=off`, run twice with the same result); the default golden has two from 58536 ms on. Ours is fed the setting as `enabled`.
#[test]
fn no_spewers_with_star_fountains_off_as_in_lazer() {
    check("linear-argon-1080-off", false);
}

/// Planted fault, kept as a test: fountains that ignore the setting still show spewers and fail the setting-off compare.
#[test]
#[should_panic(expected = "spewers present")]
fn fountains_that_ignore_the_setting_fail_the_off_compare() {
    check("linear-argon-1080-off", true);
}

fn check(name: &str, enabled: bool) {
    let golden = root().join(format!("reference/golden/fountains/{name}.json"));
    let assets = root().join(".assets/lazer");
    if !golden.exists() || !assets.exists() {
        skipped!("no golden {} or no .assets/lazer", golden.display());
        return;
    }
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&golden).expect("golden")).expect("golden json");
    let texture = TextureStore::new(&assets, "resources", 2.0).get("Menu/fountain-star").expect("Menu/fountain-star");
    let mut tree = Tree::new();
    let root_id = tree.root();
    tree.set_size(root_id, v2(1920.0 / SCALE, 1080.0 / SCALE));
    osu_lazer::rng::reseed(osu_lazer::rng::ORACLE_SEED);
    let mut f = KiaiFountains::add(&mut tree, root_id, FountainKind::Gameplay, texture);
    let mut now = 57_000.0;
    let mut checked = 0;
    for snap in doc["snapshots"].as_array().expect("snapshots") {
        let target = snap["gameplay_time"].as_f64().expect("gameplay_time");
        // 60 fps frames, the last one at the snapshot's time
        while now < target {
            now = (now + 1000.0 / 60.0).min(target);
            f.update(&mut tree, now, now >= KIAI_START, KIAI_START, now, enabled, true);
            tree.update();
        }
        let spewers: Vec<&Value> = snap["nodes"].as_array().expect("nodes").iter().filter(|n| n["type"] == "GameplayStarFountainSpewer").collect();
        let ours: Vec<NodeId> = {
            let mut v = Vec::new();
            collect(&tree, tree.root(), &mut v);
            v
        };
        let present: Vec<NodeId> = ours.into_iter().filter(|&n| tree.node(n).is_present()).collect();
        assert_eq!(present.len(), spewers.len(), "spewers present at gameplay time {target} (ours at {now})");
        for (n, g) in present.iter().zip(&spewers) {
            let q = &g["quad"];
            let tl = tree.to_screen_space(*n, Vec2::ZERO);
            let (x, y) = (tl.x * SCALE, tl.y * SCALE);
            assert!((x as f64 - q[0].as_f64().unwrap()).abs() < 0.01 && (y as f64 - q[1].as_f64().unwrap()).abs() < 0.01, "top-left ({x}, {y}) against {q}");
            let size = tree.node(*n).size;
            assert_eq!((size.x, size.y), (g["size"][0].as_f64().unwrap() as f32, g["size"][1].as_f64().unwrap() as f32));
            checked += spewers.len();
        }
    }
    assert!(checked > 0 || !enabled, "the golden has no present spewer to compare");
}

fn collect(tree: &Tree, node: NodeId, out: &mut Vec<NodeId>) {
    if tree.node(node).type_name == Some("GameplayStarFountainSpewer") {
        out.push(node);
    }
    for c in tree.node(node).children.clone() {
        collect(tree, c, out);
    }
}
