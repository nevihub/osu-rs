//! The legacy progress pie (`LegacySongProgress`) against lazer's classic HUD (`reference/golden/ui/hud/linear-classic-1080.json`,
//! oracle `ui-tree hud --skin classic`, each capture twice identical but for `wall_ms`/`host_time`; the same golden as
//! `hud_pixels.rs`' classic tree and pixel compares, which already cover the pie's pixels in region `progress` at every snapshot).
//! Per snapshot this reads lazer's `CircularProgress` node (colour, scale, anchor) out of the dump and compares ours driven at the
//! snapshot's gameplay time: in the intro (gameplay 744 and 1744 ms: green `Colour4(199,255,47,153)`, scale (-1, 1), anchor
//! TopRight, the pie running backwards from full) and in gameplay (white `Colour4(255,255,255,153)`, anchor TopLeft, filling).
//! The dump carries no progress value, so the fill amount is the formula's (`SongProgress.Update`: intro progress over
//! `GameplayClock.StartTime`..`FirstHitTime`, pie = 1 - that; then over the objects) checked against ours at the same times; the
//! pixels of the fill are `hud_pixels.rs`' region compare. `linear.osu`: first hit 6016 ms, last end 99371 ms, the clock's start
//! 0 in the captures' gameplay times. Skips without the golden.

use crate::common::root;
use osu_lazer::hud::feed::HudSetup;
use osu_lazer::hud::legacy::progress::LegacySongProgress;
use osu_ui::*;
use serde_json::Value;

const FIRST_HIT: f64 = 6016.0;
const LAST_HIT: f64 = 99371.0;

struct GoldenPie {
    gameplay: f64,
    colour: [f64; 4],
    scale: [f64; 2],
    anchor: String,
}

fn golden() -> Option<Vec<GoldenPie>> {
    let path = root().join("reference/golden/ui/hud/linear-classic-1080.json");
    if !path.exists() {
        skipped!("{} is missing (check/capture_hud_only.sh)", path.display());
        return None;
    }
    let g: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("golden")).expect("golden json");
    let mut out = Vec::new();
    for snap in g["snapshots"].as_array().expect("snapshots") {
        let nodes = snap["nodes"].as_array().expect("nodes");
        let lp = nodes.iter().find(|n| n["type"] == "LegacySongProgress").expect("LegacySongProgress")["path"].as_str().expect("path").to_string();
        let pie = nodes.iter().find(|n| n["path"] == format!("{lp}.0.0")).expect("the CircularProgress");
        let colour = |i: usize, dflt: f64| pie["colour"].get(i).and_then(Value::as_f64).unwrap_or(dflt);
        let scale = |i: usize, dflt: f64| pie["scale"].get(i).and_then(Value::as_f64).unwrap_or(dflt);
        out.push(GoldenPie {
            gameplay: snap["gameplay_time"].as_f64().expect("gameplay_time"),
            colour: [colour(0, 1.0), colour(1, 1.0), colour(2, 1.0), colour(3, 1.0)],
            scale: [scale(0, 1.0), scale(1, 1.0)],
            anchor: pie["anchor"].as_str().expect("anchor").to_string(),
        });
    }
    Some(out)
}

fn ours_at(pie: &mut LegacySongProgress, tree: &mut Tree, t: f64) -> ([f64; 4], [f64; 2], String, f64) {
    pie.update(tree, t);
    tree.update();
    let n = tree.node(pie.progress);
    let v = n.colour.tl.to_vector();
    let anchor = if n.anchor == Anchor::TOP_RIGHT {
        "TopRight"
    } else if n.anchor == Anchor::TOP_LEFT {
        "TopLeft"
    } else {
        panic!("unexpected pie anchor {:?}", n.anchor);
    };
    ([f64::from(v[0]), f64::from(v[1]), f64::from(v[2]), f64::from(v[3])], [f64::from(n.scale.x), f64::from(n.scale.y)], anchor.to_string(), n.circular.as_deref().expect("CircularProgress").progress)
}

fn build(tree: &mut Tree) -> LegacySongProgress {
    tree.set_size(tree.root(), v2(1366.0, 768.0));
    let parent = tree.add(tree.root(), Kind::Container);
    let setup = HudSetup { first_hit_time: FIRST_HIT, last_hit_time: LAST_HIT, clock_start_time: 0.0, objects: vec![(FIRST_HIT, LAST_HIT)], ..HudSetup::default() };
    let mut circulars = Vec::new();
    LegacySongProgress::add(tree, parent, &mut circulars, &setup)
}

/// lazer's fill at gameplay `t` (`SongProgress.Update` + `LegacySongProgress.UpdateProgress`).
fn lazer_progress(t: f64) -> f64 {
    if t < FIRST_HIT {
        1.0 - t / FIRST_HIT
    } else {
        (t - FIRST_HIT) / (LAST_HIT - FIRST_HIT)
    }
}

fn check_colour(t: f64, got: [f64; 4], want: [f64; 4]) {
    for i in 0..4 {
        assert!((got[i] - want[i]).abs() <= 1.0 / 255.0, "t={t}: pie colour channel {i} {} vs lazer {}", got[i], want[i]);
    }
}

/// Row "Legacy progress pie": the pie at lazer's eight snapshots — green and backwards through the intro, white and filling after.
#[test]
fn legacy_progress_pie_matches_oracle() {
    let Some(want) = golden() else { return };
    assert_eq!(want.len(), 8, "eight snapshots");
    let mut tree = Tree::new();
    let mut pie = build(&mut tree);
    for w in &want {
        let (colour, scale, anchor, progress) = ours_at(&mut pie, &mut tree, w.gameplay);
        check_colour(w.gameplay, colour, w.colour);
        assert!((scale[0] - w.scale[0]).abs() < 1e-6 && (scale[1] - w.scale[1]).abs() < 1e-6, "t={}: pie scale {scale:?} vs lazer {:?}", w.gameplay, w.scale);
        assert_eq!(anchor, w.anchor, "t={}: pie anchor", w.gameplay);
        assert!((progress - lazer_progress(w.gameplay)).abs() < 1e-9, "t={}: pie progress {progress} vs {}", w.gameplay, lazer_progress(w.gameplay));
    }
    // the two regimes the row names, spelled out from the dump (intro green/backwards at 744 ms, gameplay white at 6044 ms)
    let intro = &want[0];
    assert!(intro.gameplay < FIRST_HIT && intro.scale[0] < 0.0 && (intro.colour[1] - 1.0).abs() < 1e-6, "the 744 ms snapshot is the green intro");
    let play = &want[2];
    assert!(play.gameplay >= FIRST_HIT && play.scale[0] > 0.0 && (play.colour[0] - 1.0).abs() < 1e-6, "the 6044 ms snapshot is white gameplay");
}

/// Planted fault: the gameplay-time pie read against the intro's green colour fails.
#[test]
#[should_panic(expected = "pie colour")]
fn a_white_pie_read_as_intro_green_fails_the_compare() {
    let Some(want) = golden() else { return };
    let intro = &want[0];
    let mut tree = Tree::new();
    let mut pie = build(&mut tree);
    let (colour, _, _, _) = ours_at(&mut pie, &mut tree, want[2].gameplay);
    check_colour(want[2].gameplay, colour, intro.colour);
}
