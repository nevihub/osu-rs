//! The legacy HUD layout applied on a frame the whole player is hidden (the entry fade starts at alpha 0 on the
//! tree root): lazer reads `ScreenSpaceDrawQuad`, which settles the counters' sizes, so the accuracy counter still
//! lands under the score counter instead of on its row for the whole play.

use osu_lazer::hud::counter_text::CounterStores;
use osu_lazer::hud::legacy::{FolderSkin, LegacyHudSkin};
use osu_lazer::hud::overlay::{HudConfig, HudSkin};
use osu_lazer::hud::textures::HudTextures;
use osu_lazer::hud::{Hud, HudFrame, HudSetup, HudState};
use osu_render::FontStore;
use osu_ui::*;

// 1366 x 768 target, the scaling container's own units.
const W: f32 = 1366.0;
const H: f32 = 768.0;

fn quad_of(nodes: &[serde_json::Value], ty: &str) -> Vec<f64> {
    let n = nodes.iter().find(|n| n["type"] == ty).unwrap_or_else(|| panic!("a {ty} node"));
    n["quad"].as_array().expect("quad").iter().map(|v| v.as_f64().expect("quad number")).collect()
}

#[test]
fn the_legacy_layout_survives_a_hidden_first_frame() {
    let classic = crate::common::root().join(".assets/lazer-classic");
    if !classic.exists() {
        skipped!("{} is missing", classic.display());
        return;
    }
    let mut tree = Tree::new();
    tree.set_fonts(FontStore::new(100.0));
    let root = tree.root();
    tree.set_size(root, v2(W, H));
    let text = tree.add_font_store(FontStore::new(100.0));
    let wireframes = tree.add_font_store(FontStore::new(100.0));
    let clock = tree.add_clock(0.0);
    let folder = FolderSkin::new(classic);
    let legacy = LegacyHudSkin::load(&mut tree, &folder, "skin:test").expect("the classic skin's pictures");
    let mut hud = Hud::new(
        &mut tree,
        root,
        HudConfig {
            skin: HudSkin::Legacy,
            setup: HudSetup::default(),
            counter_stores: CounterStores { text, wireframes },
            textures: HudTextures::default(),
            clock,
            playfield_skin_layer: (Vec2::ZERO, v2(W, H)),
            legacy: Some(legacy),
        },
    );
    let frame = |tree: &mut Tree, hud: &mut Hud, t: f64| {
        tree.set_clock_time(clock, t);
        hud.frame(tree, &HudFrame { time: t, state: HudState { total_score: 12_345, accuracy: 0.98, combo: 7, ..HudState::default() }, cursor: Vec2::ZERO, judgements: &[] });
    };
    // the first frame of a play from the menu: the entry transform hides the player (alpha 0 on the root)
    tree.set_alpha(root, 0.0);
    frame(&mut tree, &mut hud, 0.0);
    tree.set_alpha(root, 1.0);
    frame(&mut tree, &mut hud, 16.0);
    frame(&mut tree, &mut hud, 32.0);

    let nodes = crate::common::present_nodes(&tree, hud.root);
    let score = quad_of(&nodes, "LegacyScoreCounter");
    let accuracy = quad_of(&nodes, "LegacyAccuracyCounter");
    let progress = quad_of(&nodes, "LegacySongProgress");
    // quad: [tlx, tly, trx, try, brx, bry, blx, bly]
    assert!(score[5] > score[1], "the score counter has height: {score:?}");
    assert!(accuracy[1] >= score[5] - 0.6, "accuracy top {} is under the score bottom {}: {accuracy:?}", accuracy[1], score[5]);
    // the pie is centred on the accuracy counter's height, left of it: not over the score row
    let pie_cy = (progress[1] + progress[5]) / 2.0;
    let acc_cy = (accuracy[1] + accuracy[5]) / 2.0;
    assert!((pie_cy - acc_cy).abs() < 1.0, "pie centre {pie_cy}, accuracy centre {acc_cy}");
    assert!(progress[2] < accuracy[0], "pie right {} is left of accuracy left {}: {progress:?}", progress[2], accuracy[0]);
}
