//! `FPSCounter` and `FPSCounterTooltip` on osu-ui: the numbers it shows, the box around them and the rows of the tooltip.
//!
//! lazer: FPSCounter.Update / updateFpsDisplay / updateFrameTimeDisplay, FPSCounterTooltip.load
//! shortcut: no oracle compare (see `osu_lazer::fps_counter`); the layout numbers are checked against the source's constants.

use osu_lazer::fps_counter::{get_colour, FpsCounter, FpsFrame, FpsTooltip};
use osu_lazer::main_menu::events::load_fonts;
use osu_ui::*;
use std::path::PathBuf;

fn tree() -> Option<Tree> {
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    let mut tree = Tree::new();
    tree.set_fonts(load_fonts(&assets));
    let root = tree.root();
    tree.set_size(root, v2(1366.0, 768.0));
    Some(tree)
}

fn frame(time: f64, update_ms: f64, fps: f64, aim: f64) -> FpsFrame {
    FpsFrame { time, elapsed: update_ms, update_elapsed: update_ms, draw_elapsed: 1000.0 / fps, draw_fps: fps, aim_draw_fps: aim, aim_update_fps: aim, hovered: false }
}

#[test]
fn counter_shows_frame_time_over_fps_in_lazers_box() {
    let Some(mut tree) = tree() else { return };
    let root = tree.root();
    let mut counter = FpsCounter::build(&mut tree, root);
    let mut t = 0.0;
    for _ in 0..2000 {
        t += 1.6;
        tree.set_clock_time(ClockId(0), t);
        counter.update(&mut tree, &frame(t, 1.6, 812.0, 1000.0));
        tree.update();
    }
    assert_eq!(counter.texts(&tree), ("1.6 ms".to_string(), "812 fps".to_string()));
    // `mainContent.Height = 26`, the background idles at 0.4
    let main = tree.node(counter.root).children[0];
    assert_eq!(tree.node(main).size.y, 26.0);
    assert!((counter.background_alpha(&tree) - 0.4).abs() < 1e-6);
    // 812 of 1000 is 0.812: between orange and lime
    let c = get_colour(0.812);
    assert!(c.r < 0.92 && c.r > 0.79 && c.g > 0.75, "{c:?}");
}

#[test]
fn counter_fades_to_seventy_percent_when_nothing_is_wrong() {
    let Some(mut tree) = tree() else { return };
    let root = tree.root();
    let mut counter = FpsCounter::build(&mut tree, root);
    let mut t = 0.0;
    // the first frames find the rate changed and keep the box up; a steady two seconds later it fades (`FadeTo(0.7f, 300, OutQuint)`)
    for _ in 0..6000 {
        t += 1.0;
        tree.set_clock_time(ClockId(0), t);
        counter.update(&mut tree, &frame(t, 1.0, 1000.0, 1000.0));
        tree.update();
    }
    let main = tree.node(counter.root).children[0];
    assert!((tree.node(main).alpha - 0.7).abs() < 0.01, "alpha {}", tree.node(main).alpha);
    // a spike (a 40 ms frame) brings it back
    for _ in 0..400 {
        t += 1.0;
        tree.set_clock_time(ClockId(0), t);
        counter.update(&mut tree, &frame(t, 40.0, 25.0, 1000.0));
        tree.update();
    }
    assert!(tree.node(main).alpha > 0.99, "alpha {}", tree.node(main).alpha);
}

#[test]
fn tooltip_is_a_gray1_box_of_two_columns() {
    let Some(mut tree) = tree() else { return };
    let root = tree.root();
    let mut tip = FpsTooltip::build(&mut tree, root);
    tip.set_rows(&mut tree, &[("Main".into(), "812/1000 fps (1.60 ms)".into()), ("Audio".into(), "250 fps (4.00 ms)".into())]);
    tree.update();
    tip.fit_columns(&mut tree);
    tree.update();
    let node = tree.node(tip.root);
    assert_eq!(node.corner_radius, 15.0);
    assert!(node.masking);
    let size = tree.draw_size(tip.root);
    // margins: left 5 + names + the gap + 190 + right 10 wide, two lines and 10 above and below tall
    assert!(size.x > 5.0 + 190.0 + 10.0 && size.y > 20.0, "{size:?}");
}
