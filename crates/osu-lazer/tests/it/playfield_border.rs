//! `OsuRulesetSetting.PlayfieldBorderStyle` against lazer's own `PlayfieldBorder` (oracle `ui-tree player --setting osu:PlayfieldBorderStyle=<style>`).
//! Goldens in `reference/golden/playfield-border`, made with `ui-tree player --map reference/maps/linear.osu --only-present --skin argon --size 1920x1080
//! --step-ms 4 --setting osu:PlayfieldBorderStyle=<Full|Corners|None> --times 5856,6156,6556,7300` (Full and Corners twice: the border's subtree is
//! identical in both runs; None once, the border is not present at alpha 0 so it is absent from every snapshot).
//!
//! Compared: the border node's alpha and, for each of the eight lines, its (relative) size and alpha, in the order lazer adds them (two horizontal
//! corners pairs, then the vertical ones: top-left, top-right, bottom-left, bottom-right of each direction). Skips without the goldens.

use crate::common::root;
use osu_lazer::playfield::border::{PlayfieldBorder, PlayfieldBorderStyle};
use osu_ui::*;
use serde_json::Value;

/// (alpha, [(size, alpha) of the eight lines]) of the golden's border at each snapshot; `None` when the border is not in the dump.
/// A border: its alpha and each line's (size, alpha).
type Border = (f64, Vec<([f64; 2], f64)>);

fn golden(style: &str) -> Option<Vec<Option<Border>>> {
    let path = root().join(format!("reference/golden/playfield-border/{style}.json"));
    let Ok(text) = std::fs::read_to_string(&path) else {
        skipped!("{} is missing (see this file's header)", path.display());
        return None;
    };
    let g: Value = serde_json::from_str(&text).expect("golden json");
    let mut out = Vec::new();
    for s in g["snapshots"].as_array().expect("snapshots") {
        let nodes = s["nodes"].as_array().expect("nodes");
        let Some(i) = nodes.iter().position(|n| n["type"] == "PlayfieldBorder") else {
            out.push(None);
            continue;
        };
        let head = nodes[i]["path"].as_str().expect("path").to_string();
        let lines = nodes[i + 1..]
            .iter()
            .take_while(|n| n["path"].as_str().is_some_and(|p| p.starts_with(&format!("{head}."))))
            .map(|n| ([n["size"][0].as_f64().expect("w"), n["size"][1].as_f64().expect("h")], n["alpha"].as_f64().expect("alpha")))
            .collect();
        out.push(Some((nodes[i]["alpha"].as_f64().expect("alpha"), lines)));
    }
    Some(out)
}

/// Ours with the style set at 0 ms and read 2000 ms later (the 500 ms fade is over, as it is at the goldens' times).
fn ours(style: PlayfieldBorderStyle) -> Option<Border> {
    let mut tree = Tree::new();
    let clock = tree.add_clock(0.0);
    let root_id = tree.root();
    tree.set_size(root_id, v2(512.0, 384.0));
    let host = tree.add(root_id, Kind::Container);
    tree.set_clock(host, Some(clock));
    tree.set_relative_size_axes(host, Axes::BOTH);
    let mut border = PlayfieldBorder::add(&mut tree, host, 4.0);
    border.set_style(&mut tree, style);
    tree.set_clock_time(clock, 2000.0);
    tree.update();
    let n = tree.node(border.root);
    if n.alpha <= 0.0 {
        return None;
    }
    let lines = n.children.iter().map(|&c| ([f64::from(tree.node(c).size.x), f64::from(tree.node(c).size.y)], f64::from(tree.node(c).alpha))).collect();
    Some((f64::from(n.alpha), lines))
}

fn check(file: &str, style: PlayfieldBorderStyle) {
    let Some(want) = golden(file) else { return };
    let got = ours(style);
    for (i, w) in want.iter().enumerate() {
        match (w, &got) {
            (None, None) => {}
            (Some((wa, wl)), Some((ga, gl))) => {
                assert!((wa - ga).abs() < 1e-3, "{file} snapshot {i}: border alpha {ga} against lazer's {wa}");
                assert_eq!(wl.len(), gl.len(), "{file} snapshot {i}: line count");
                for (k, ((ws, wal), (gs, gal))) in wl.iter().zip(gl).enumerate() {
                    assert!((ws[0] - gs[0]).abs() < 1e-4 && (ws[1] - gs[1]).abs() < 1e-4 && (wal - gal).abs() < 1e-3, "{file} snapshot {i} line {k}: ours {gs:?} alpha {gal}, lazer {ws:?} alpha {wal}");
                }
            }
            _ => panic!("{file} snapshot {i}: the border is {} in lazer and {} here", if w.is_some() { "shown" } else { "absent" }, if got.is_some() { "shown" } else { "absent" }),
        }
    }
}

/// Row "Setting: Playfield border style", PROVEN for all three styles: Full (lines of half the side), Corners (a twentieth) and None (the border is at alpha 0 and not present).
#[test]
fn full_border_matches_lazer() {
    check("Full", PlayfieldBorderStyle::Full);
}

#[test]
fn corner_border_matches_lazer() {
    check("Corners", PlayfieldBorderStyle::Corners);
}

#[test]
fn no_border_matches_lazer() {
    check("None", PlayfieldBorderStyle::None);
}

/// Planted fault, kept as a test: a border that ignores the setting (Corners where lazer draws Full) fails the compare.
#[test]
#[should_panic(expected = "ours")]
fn a_border_that_ignores_the_style_fails_the_full_compare() {
    check("Full", PlayfieldBorderStyle::Corners);
}
