//! lazer's background screen stack (`BackgroundStack`): the `ParallaxContainer` content's scale and the `BackgroundScreen`'s own
//! scale against the oracle's `main-menu-bg` tree (1920 x 1080 window, the stack 1365.33 units wide). The script moves the mouse to
//! the middle at 1000 ms, so the parallax stays centred.
//!
//! Skips when the golden is missing.

use crate::common::root;
use osu_lazer::song_select::background::{BackgroundStack, DEFAULT_PARALLAX_AMOUNT};
use serde_json::Value;

#[test]
fn the_background_stack_matches_the_oracles_scales() {
    let path = root().join("reference/golden/ui/main-menu-bg/main-menu-bg.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        skipped!("no golden reference/golden/ui/main-menu-bg/main-menu-bg.json");
        return;
    };
    let gold: Value = serde_json::from_str(&text).unwrap();
    let window = [1920.0f32, 1080.0];
    let mut stack = BackgroundStack::default();
    let mut t = 0.0;
    for snap in gold["snapshots"].as_array().unwrap() {
        let at = snap["time"].as_f64().unwrap();
        while t < at {
            stack.update(DEFAULT_PARALLAX_AMOUNT, Some([960.0, 540.0]), window, 4.0);
            t += 4.0;
        }
        let node = |p: &str| snap["nodes"].as_array().unwrap().iter().find(|n| n["path"] == p).cloned().unwrap();
        let scale_of = |n: &Value| n["scale"].as_array().map_or(1.0, |s| s[0].as_f64().unwrap() as f32);
        let parallax = scale_of(&node("0.0.0"));
        let screen = scale_of(&node("0.0.0.0.0"));
        if at >= 1000.0 {
            assert!((stack.scale() - parallax).abs() < 1e-4, "parallax at {at}: {} against {parallax}", stack.scale());
        }
        let [x, y, w, h] = stack.rect(window);
        let want = stack.scale() * screen;
        assert!((w / window[0] - want).abs() < 1e-5 && (h / window[1] - want).abs() < 1e-5, "scale at {at}: {} against {want}", w / window[0]);
        assert!((x + w / 2.0 - 960.0).abs() < 1e-3 && (y + h / 2.0 - 540.0).abs() < 1e-3, "centred at {at}");
    }
}
