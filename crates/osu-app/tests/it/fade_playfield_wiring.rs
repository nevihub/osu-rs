//! Row "Setting: Fade playfield to red at low health", the app's own wiring: the live setting
//! (`settings::fade_playfield`, the panel's check box) fed every frame through `LazerHud.update`
//! into the HUD's `FailingLayer`, against the oracle's `ui-tree fail` goldens
//! (`reference/golden/fail-layer/fail.json` with `FadePlayfieldWhenHealthLow` on, `fail-off.json`
//! with it off; the same no-input play of `linear.osu`, 4 ms frames at gameplay 7104..7168 ms as
//! health falls under 0.2 — the layer's own frame-by-frame fade is proven in `failing_layer.rs`
//! in osu-lazer). Compared: the present-node count of the `FailingLayer` subtree at each golden
//! frame (off: absent, 0; on: lazer's count). Skips without the goldens or `.assets/lazer`.

use crate::common::root;
use osu_app::input::{InputFrame, Judging};
use osu_app::lazer_hud::{LazerHud, PlayView};
use osu_app::legacy::overlay::KeyOverlay;
use osu_app::play::PlayMode;
use osu_core::{load_playable, Mods};
use osu_lazer::hud::HudSkin;
use serde_json::Value;
use std::sync::Arc;

/// Present nodes in the `FailingLayer` subtree of each golden snapshot, keyed by gameplay time.
fn golden_counts(file: &str) -> Option<Vec<(f64, usize)>> {
    let path = root().join("reference/golden/fail-layer").join(file);
    let text = std::fs::read_to_string(path).ok()?;
    let gold: Value = serde_json::from_str(&text).ok()?;
    let mut out = Vec::new();
    for snap in gold["snapshots"].as_array()? {
        let t = snap["gameplay_time"].as_f64()?;
        let nodes = snap["nodes"].as_array()?;
        let count = match nodes.iter().position(|n| n["type"] == "FailingLayer") {
            None => 0,
            Some(i) => {
                let head = nodes[i]["path"].as_str()?.to_string();
                nodes[i..].iter().take_while(|n| n["path"].as_str().is_some_and(|p| p == head.as_str() || p.starts_with(&format!("{head}.")))).count()
            }
        };
        out.push((t, count));
    }
    Some(out)
}

/// Present nodes in our `FailingLayer` subtree now, counted as the oracle's `--only-present` dump counts them:
/// a node that is not present takes its whole subtree with it (the draw alpha is the parents' product).
fn ours_count(hud: &LazerHud) -> usize {
    let tree = hud.tree();
    let mut lines = Vec::new();
    osu_ui::dump::dump_node(tree, tree.root(), &|id| ("Loaded", tree.node(id).is_alive), &mut lines);
    let (mut inside, mut count) = (false, 0);
    let mut head = String::new();
    let mut skip: Option<String> = None;
    for line in &lines {
        let v: Value = serde_json::from_str(line).expect("dump line");
        let path = v["path"].as_str().expect("path").to_string();
        if !inside {
            if v["type"] == "FailingLayer" {
                inside = true;
                head = path.clone();
                if v["present"] == true {
                    count += 1;
                } else {
                    skip = Some(format!("{head}."));
                }
            }
            continue;
        }
        if path != head && !path.starts_with(&format!("{head}.")) {
            break;
        }
        if let Some(s) = &skip {
            if path.starts_with(s.as_str()) {
                continue;
            }
            skip = None;
        }
        if v["present"] == true {
            count += 1;
        } else {
            skip = Some(format!("{path}."));
        }
    }
    count
}

fn check(golden: &str, fade_playfield: bool) {
    let Some(want) = golden_counts(golden) else {
        skipped!("no golden reference/golden/fail-layer/{golden}.json");
        return;
    };
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer is missing");
        return;
    }
    assert!(want.len() >= 10, "{} snapshots in {golden}", want.len());
    let bytes = std::fs::read(root().join("reference/maps/linear.osu")).expect("linear.osu");
    let map = Arc::new(load_playable(&bytes, &Mods::none()).expect("linear playable"));
    osu_app::settings::update_live(|s| s.fade_playfield = fade_playfield);
    let mut hud = LazerHud::load(&assets).expect("lazer's HUD fonts and textures");
    hud.begin_play(HudSkin::Argon);
    let mut play = PlayMode::new(Arc::clone(&map));
    let pf = osu_app::playfield::Playfield::new((*map).clone());
    let keys = KeyOverlay::new();
    let mods = Mods::none();
    let input = InputFrame { cursor: [256.0, 192.0], mouse_seen: true, ..InputFrame::default() };
    let first = want[0].0;
    let build_from = first - 1000.0;
    let mut captures: Vec<(f64, usize)> = Vec::new();
    let mut t = map.objects[0].start_time - 2000.0;
    let end = want.last().expect("a snapshot").0;
    while t <= end + 1e-9 {
        play.frame(t, &InputFrame::default());
        if t >= build_from - 1e-9 {
            hud.update(&mut play, &PlayView { pf: &pf, t, input: &input, keys: &keys, window: [1920.0, 1080.0], mods: &mods, rate: 1.0, auto: false, hold: Default::default() });
            if want.iter().any(|&(gt, _)| (gt - t).abs() < 1e-9) {
                captures.push((t, ours_count(&hud)));
            }
        }
        t += 4.0;
    }
    assert_eq!(captures.len(), want.len(), "{golden}: captures at the golden gameplay times");
    for ((t, got), (_, w)) in captures.iter().zip(&want) {
        assert_eq!(got, w, "{golden} at gameplay {t} ms: present nodes of the FailingLayer subtree (FadePlayfieldWhenHealthLow={fade_playfield})");
    }
}

/// With the setting on (lazer's default), the app-wired HUD shows lazer's red-edge layer as health falls.
#[test]
fn fade_playfield_to_red_on_matches_lazer() {
    check("fail.json", true);
}

/// With the setting off, the app-wired HUD shows no layer at all, as in lazer's setting-off golden.
#[test]
fn fade_playfield_to_red_off_matches_lazer() {
    check("fail-off.json", false);
}

/// Planted fault, kept as a test: a HUD whose wiring ignores the setting off fails the off golden.
#[test]
#[should_panic(expected = "present nodes of the FailingLayer subtree")]
fn fade_playfield_wiring_that_ignores_the_setting_off_fails() {
    check("fail-off.json", true);
}

/// Planted fault, kept as a test: a HUD whose wiring ignores the setting on fails the on golden.
#[test]
#[should_panic(expected = "present nodes of the FailingLayer subtree")]
fn fade_playfield_wiring_that_ignores_the_setting_on_fails() {
    check("fail.json", false);
}
