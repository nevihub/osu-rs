//! The replay overlay against the numbers of lazer's source (`ReplayOverlay`, `ReplaySettingsOverlay`, `ScrollingMessage`,
//! `PlaybackSettings`, `RepeatingButtonBehaviour`). STRONG (read in the source): no oracle golden has a `ReplayPlayer` tree yet
//! (needs oracle golden).

use osu_lazer::replay_overlay::*;
use osu_ui::*;

const W: f32 = 1366.0;
const H: f32 = 768.0;

fn build() -> (Tree, InputManager, ReplayOverlay) {
    let mut tree = Tree::new();
    let mut input = InputManager::new();
    let root = tree.root();
    tree.set_size(root, v2(W, H));
    let msg = ReplayMessage { username: "autoplay".into(), title: "Artist - Title [Insane]".into(), date: played_on_text(2026, 12, 7, 20, 5, false) };
    let ov = ReplayOverlay::new(&mut tree, &mut input, root, &ReplayGlyphs::default(), &msg, true);
    (tree, input, ov)
}

fn frame(tree: &mut Tree, input: &mut InputManager, ov: &mut ReplayOverlay, t: f64, inputs: &[Input]) {
    tree.set_clock_time(ClockId(0), t);
    input.update(tree, t, inputs);
    ov.update(tree, input, t, Some(60.0));
    tree.update();
    ov.update_after_children(tree);
    tree.update();
}

#[test]
fn constants_are_lazers() {
    assert_eq!(EXPANDED_WIDTH, 290.0);
    assert_eq!(BASE_SEEK_AMOUNT, 1000.0);
    assert_eq!((RATE_MIN, RATE_MAX, RATE_PRECISION), (0.05, 2.0, 0.01));
    assert_eq!(MESSAGE_Y, 96.0);
}

#[test]
fn seek_clamps_to_the_map() {
    assert_eq!(seek_target(10_000.0, -10.0, 90_000.0), 0.0);
    assert_eq!(seek_target(10_000.0, 1.0, 90_000.0), 11_000.0);
    assert_eq!(seek_target(89_500.0, 10.0, 90_000.0), 90_000.0);
}

#[test]
fn message_scrolls_left_at_50_px_per_second_and_wraps() {
    // 16 ms at 0.05 px/ms
    assert!((scrolling_message_x(100.0, 300.0, 1000.0, 16.0) - 99.2).abs() < 1e-4);
    // fully left of the container: back to the right edge + 10
    assert_eq!(scrolling_message_x(-300.0, 300.0, 1000.0, 16.0), 1010.0);
    assert_eq!(scrolling_message_x(-299.9, 300.0, 1000.0, 0.0), -299.9);
}

/// The scrolling message's screen X: it resets to the container's right edge + 10 and moves left at
/// `ScrollingMessage`'s 0.05 px/ms in scaling units (lazer: `reference/golden/ui/hud/linear-argon-1080.json`,
/// the flow at x=1881.5 at t=1000 of a 1920x1080 window, moving 70.3 px in the next 1000 ms).
#[test]
fn the_scrolling_message_starts_off_the_right_edge_and_scrolls_left() {
    let assets = crate::common::root().join(".assets/lazer");
    if !assets.exists() {
        skipped!("{} is missing", assets.display());
        return;
    }
    let (w, h) = (1920.0f32, 1128.0f32);
    let mut tree = Tree::new();
    tree.set_fonts(osu_lazer::results::slice::load_results_fonts(&assets));
    let mut input = InputManager::new();
    let root = tree.root();
    tree.set_size(root, v2(w, h));
    let content = osu_lazer::song_select::host::scaling_content(&mut tree, root);
    let msg = ReplayMessage { username: "autoplay".into(), title: "Chroma - sink to the deep sea world [helloisuck's Sunken EX]".into(), date: "9 December 2026 3:00 PM".into() };
    let mut ov = ReplayOverlay::new(&mut tree, &mut input, content, &ReplayGlyphs::default(), &msg, true);
    let scale = osu_lazer::song_select::host::ui_scale(v2(w, h));
    let flow_left = |tree: &Tree, ov: &ReplayOverlay| -> f64 {
        let nodes = crate::common::present_nodes(tree, ov.root);
        let i = nodes.iter().position(|n| n["type"] == "ScrollingMessage").expect("the message");
        let q = nodes[i + 1]["quad"].as_array().expect("quad");
        q[0].as_f64().expect("quad x")
    };
    let frame = |tree: &mut Tree, input: &mut InputManager, ov: &mut ReplayOverlay, t: f64| {
        tree.set_clock_time(ClockId(0), t);
        input.update(tree, t, &[]);
        ov.update(tree, input, t, Some(60.0));
        tree.update();
        ov.update_after_children(tree);
        tree.update();
    };
    frame(&mut tree, &mut input, &mut ov, 0.0);
    frame(&mut tree, &mut input, &mut ov, 250.0);
    let x250 = flow_left(&tree, &ov);
    assert!(x250 > (w - 80.0) as f64, "at 250 ms the message is just entering from the right edge, got x={x250}");
    frame(&mut tree, &mut input, &mut ov, 5250.0);
    let x5250 = flow_left(&tree, &ov);
    let travelled = 5000.0 * f64::from(MESSAGE_SPEED) * f64::from(scale);
    assert!((x250 - x5250 - travelled).abs() < 30.0, "in 5000 ms the message travelled {} px, expected {travelled} (x250={x250}, x5250={x5250})", x250 - x5250);
    // and it wraps: within 60 s it is back at the right edge at least once
    let mut wrapped = false;
    let mut t = 5500.0;
    while t <= 60_000.0 {
        frame(&mut tree, &mut input, &mut ov, t);
        let x = flow_left(&tree, &ov);
        if x > (w - 80.0) as f64 {
            wrapped = true;
            break;
        }
        t += 250.0;
    }
    assert!(wrapped, "the message never wrapped back to the right edge within 60 s");
}

#[test]
fn played_on_text_formats() {
    assert_eq!(played_on_text(2026, 12, 7, 20, 5, false), "7 December 2026 8:05 PM");
    assert_eq!(played_on_text(2026, 1, 31, 0, 30, false), "31 January 2026 12:30 AM");
    assert_eq!(played_on_text(2026, 12, 7, 20, 5, true), "7 December 2026 20:05");
}

#[test]
fn repeat_starts_at_once_and_speeds_up() {
    let mut r = RepeatState::default();
    assert_eq!(r.update(0.0, false, true), 0);
    assert_eq!(r.update(10.0, true, true), 1, "the press clicks at once");
    assert_eq!(r.update(10.0 + 269.0, true, true), 0, "the next after 300 * 0.9 ms");
    assert_eq!(r.update(10.0 + 270.0, true, true), 1);
    // 243 ms later (270 * 0.9)
    assert_eq!(r.update(10.0 + 270.0 + 243.0, true, true), 1);
    // released: stops, a new press starts over
    assert_eq!(r.update(2000.0, false, true), 0);
    assert_eq!(r.update(2001.0, true, true), 1);
    // the delay never drops below 80 ms
    let mut r = RepeatState::default();
    let mut t = 0.0;
    let mut clicks = 0;
    while t < 20_000.0 {
        clicks += r.update(t, true, true);
        t += 1.0;
    }
    assert!(clicks > 100 && clicks < 20_000 / 79, "{clicks}");
}

#[test]
fn drawer_is_contracted_and_opens_with_the_pointer_over_the_button() {
    let (mut tree, mut input, mut ov) = build();
    frame(&mut tree, &mut input, &mut ov, 0.0, &[]);
    frame(&mut tree, &mut input, &mut ov, 16.0, &[]);
    assert!(!ov.settings.expanded());
    assert_eq!(tree.draw_size(ov.settings.root).x, 0.0);
    // the cog hangs left of the drawer, 5 below the HUD's top right elements
    let cog = tree.screen_space_draw_quad(ov.settings.cog_button()).aabb_float();
    let c = v2((cog.top_left().x + cog.bottom_right().x) / 2.0, (cog.top_left().y + cog.bottom_right().y) / 2.0);
    assert!((cog.top_left().y - 65.0).abs() < 1.0, "Y = 60 + Margin 5, got {}", cog.top_left().y);
    assert!((cog.bottom_right().x - (W - 5.0)).abs() < 1.0, "origin TopRight at the drawer's left edge (the screen's right edge) less Margin 5, got {}", cog.bottom_right().x);
    // the pointer moves onto the cog: expanded, the width grows to 290 over 500 ms
    frame(&mut tree, &mut input, &mut ov, 32.0, &[Input::MouseMove(c)]);
    frame(&mut tree, &mut input, &mut ov, 48.0, &[Input::MouseMove(c + v2(1.0, 0.0))]);
    assert!(ov.settings.expanded());
    for i in 0..40 {
        frame(&mut tree, &mut input, &mut ov, 64.0 + i as f64 * 16.0, &[]);
    }
    assert!((tree.draw_size(ov.settings.root).x - EXPANDED_WIDTH).abs() < 0.5, "{}", tree.draw_size(ov.settings.root).x);
    // the pointer leaves to the left: contracted again
    frame(&mut tree, &mut input, &mut ov, 900.0, &[Input::MouseMove(v2(100.0, 400.0))]);
    assert!(!ov.settings.expanded());
}

#[test]
fn toggle_setting_fades_the_overlay() {
    let (mut tree, mut input, mut ov) = build();
    frame(&mut tree, &mut input, &mut ov, 0.0, &[]);
    for i in 1..20 {
        frame(&mut tree, &mut input, &mut ov, i as f64 * 16.0, &[]);
    }
    assert!(ov.is_visible(&tree));
    assert_eq!(tree.node(ov.content()).alpha, 1.0);
    ov.toggle_settings();
    for i in 20..40 {
        frame(&mut tree, &mut input, &mut ov, i as f64 * 16.0, &[]);
    }
    assert_eq!(tree.node(ov.content()).alpha, 0.0);
    assert!(!ov.is_visible(&tree));
}

#[test]
fn rate_slider_reports_a_change_once_and_host_writes_are_silent() {
    let (mut tree, mut input, mut ov) = build();
    frame(&mut tree, &mut input, &mut ov, 0.0, &[]);
    ov.set_rate(1.5);
    frame(&mut tree, &mut input, &mut ov, 16.0, &[]);
    assert!(ov.take_events().is_empty());
    ov.settings.playback.rate.set(0.75);
    frame(&mut tree, &mut input, &mut ov, 32.0, &[]);
    assert_eq!(ov.take_events(), vec![ReplayOverlayEvent::Rate(0.75)]);
    frame(&mut tree, &mut input, &mut ov, 48.0, &[]);
    assert!(ov.take_events().is_empty());
}

/// The types of the present nodes of lazer's `ReplayOverlay` subtree down to three levels (an alpha-0 node hides everything under it), per
/// snapshot of an oracle golden (`ui-tree player --only-present --step-ms 4 --skin argon --size 1920x1080 --map reference/maps/linear.osu
/// --times 1400,1600`, plus `--setting ReplaySettingsOverlay=on|off`: `reference/golden/replay-overlay/{on,off}.json`; each captured twice,
/// identical but for `wall_ms`). Deeper levels are the drawer's own widgets, compared elsewhere.
fn golden_overlay_types(file: &str) -> Option<Vec<Vec<String>>> {
    let path = crate::common::root().join("reference/golden/replay-overlay").join(file);
    if !path.exists() {
        skipped!("{} is missing", path.display());
        return None;
    }
    let g: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).expect("golden")).expect("golden json");
    Some(
        g["snapshots"]
            .as_array()
            .expect("snapshots")
            .iter()
            .map(|snap| {
                let nodes = snap["nodes"].as_array().expect("nodes");
                let head = nodes.iter().find(|n| n["type"] == "ReplayOverlay").expect("a ReplayOverlay")["path"].as_str().expect("path").to_string();
                let under = |p: &str| p == head || p.starts_with(&format!("{head}."));
                nodes
                    .iter()
                    .filter(|n| n["path"].as_str().is_some_and(|p| under(p) && p.matches('.').count() - head.matches('.').count() <= 3))
                    .map(|n| n["type"].as_str().expect("type").to_string())
                    .collect()
            })
            .collect(),
    )
}

/// Ours with `OsuSetting.ReplaySettingsOverlay` as given: the same list once the overlay's 200 ms fade is over.
fn ours_overlay_types(configured: bool) -> Vec<String> {
    let mut tree = Tree::new();
    let mut input = InputManager::new();
    let root = tree.root();
    tree.set_size(root, v2(W, H));
    let msg = ReplayMessage { username: "autoplay".into(), title: "Artist - Title [Insane]".into(), date: played_on_text(2026, 12, 4, 12, 0, false) };
    let mut ov = ReplayOverlay::new(&mut tree, &mut input, root, &ReplayGlyphs::default(), &msg, configured);
    for i in 0..60 {
        frame(&mut tree, &mut input, &mut ov, i as f64 * 16.0, &[]);
    }
    let head = crate::common::present_nodes(&tree, ov.root);
    head.iter().filter(|n| n["path"].as_str().expect("path").matches('.').count() <= 3).map(|n| n["type"].as_str().expect("type").to_string()).collect()
}

/// `ReplayOverlay.updateVisibility`: with the setting off the content (message and drawer) fades out and nothing under it is present.
#[test]
fn the_replay_settings_overlay_setting_matches_lazer_on_and_off() {
    let (Some(on), Some(off)) = (golden_overlay_types("on.json"), golden_overlay_types("off.json")) else { return };
    assert!(on.iter().all(|t| *t == on[0]) && off.iter().all(|t| *t == off[0]), "the golden changes between snapshots");
    assert_eq!(off[0], ["ReplayOverlay"]);
    assert_eq!(ours_overlay_types(false), off[0], "ours with the setting off");
    assert_eq!(on[0][..5], ["ReplayOverlay", "Container", "Container", "ScrollingMessage", "ReplaySettingsOverlay"]);
    assert_eq!(ours_overlay_types(true), on[0], "ours with the setting on");
}

/// Planted fault, kept as a test: an overlay that ignores the setting (built hidden for a lazer that shows it) fails the on compare.
#[test]
#[should_panic(expected = "ours with the setting on")]
fn an_overlay_that_ignores_the_setting_fails_the_on_compare() {
    let Some(on) = golden_overlay_types("on.json") else { return };
    assert_eq!(ours_overlay_types(false), on[0], "ours with the setting on");
}
