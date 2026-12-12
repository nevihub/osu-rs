//! HUD visibility mode and the gameplay leaderboard's collapse, against lazer's live play (oracle `ui-tree fail`: a `TestPlayer`
//! with no input, so `LocalUserPlayingState` runs Break (the intro, before gameplay start 4016 ms) -> Playing -> NotPlaying (the
//! fail); goldens in `reference/golden/hud-visibility`, each captured twice with identical dumps but for `wall_ms`/`host_time`):
//! - `hide.json`: `--setting HUDVisibilityMode=HideDuringGameplay`, snapshots at gameplay 744 (intro break), 4144 (128 ms into the
//!   fade-out and the leaderboard's collapse), 4744 (active play) and 8349 (after the fail),
//! - `always.json` / `never.json`: the two other modes at gameplay 744 and 4744,
//! - `hold.json`: the default mode with `scripts/hud-control-hold.json` (Control down at host 4800, up at 5600), snapshots at
//!   gameplay 4144 (collapsing), 5144 (held: expanded) and 6144 (released: collapsed again).
//!
//! Ours is a full Argon HUD driven on the gameplay clock with the same play-state sequence (`playing` from 4016 ms, the fail at
//! 7200 ms: settled at every snapshot after it either way). Compared per snapshot: the two `HUDComponentsContainer`s' alphas (the
//! hide targets), the leaderboard panel's right-layer width and text-components alpha, and how many nodes of the leaderboard are
//! present. Tolerances: alpha 1/255, width 0.5 px (the `ui_compare.py` contract). Pause maps to the same `Break` state as the
//! intro break (`Player.updateGameplayState`: `inBreak = IsBreakTime || IsPaused`), so the intro snapshot is the pause case's
//! oracle; the transitions run on the gameplay clock in both. Skips without the goldens or the assets.

use crate::common::{present_nodes, root};
use osu_lazer::hud::counter_text::CounterStores;
use osu_lazer::hud::fonts::CounterFonts;
use osu_lazer::hud::overlay::HudConfig;
use osu_lazer::hud::textures::HudTextures;
use osu_lazer::hud::{Hud, HudFrame, HudSetup, HudSkin, HudState, HudVisibilityMode};
use osu_ui::*;
use serde_json::Value;

struct GoldenSnap {
    gameplay: f64,
    main_alpha: f64,
    ruleset_alpha: f64,
    right_width: f64,
    components_alpha: f64,
    present: usize,
    present_types: Vec<String>,
    /// the scroll container's `OsuScrollbar` in the golden dump: (quad in window px, alpha, size, draw_colour, present, blending, corner_radius)
    scrollbar: (Vec<f64>, f64, [f64; 2], [f64; 4], bool, String, f64),
    /// its Box child: (present, alpha)
    scrollbar_box: (bool, f64),
}

fn golden(file: &str) -> Option<Vec<GoldenSnap>> {
    let path = root().join("reference/golden/hud-visibility").join(file);
    if !path.exists() {
        skipped!("{} is missing", path.display());
        return None;
    }
    let g: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("golden")).expect("golden json");
    let alpha = |n: &Value| n["alpha"].as_f64().unwrap_or(1.0);
    let mut out = Vec::new();
    for snap in g["snapshots"].as_array().expect("snapshots") {
        let nodes = snap["nodes"].as_array().expect("nodes");
        let find = |ty: &str| nodes.iter().find(|n| n["type"] == ty).unwrap_or_else(|| panic!("{file}: no {ty}"));
        let hud = find("HUDOverlay")["path"].as_str().expect("hud path").to_string();
        let at = |suffix: &str| {
            let p = format!("{hud}.{suffix}");
            nodes.iter().find(|n| n["path"] == p).unwrap_or_else(|| panic!("{file}: no node {p}"))
        };
        let board = find("DrawableGameplayLeaderboard")["path"].as_str().expect("board path").to_string();
        let in_board = |n: &Value| n["path"].as_str().is_some_and(|p| p == board || p.starts_with(&format!("{board}.")));
        // the scroll container's scrollbar subtree (hidden: alpha 0, its Box present on its own under it) is compared
        // field by field below, like every other node of the leaderboard
        let scrollbar_path = format!("{board}.0.1");
        let sb = nodes.iter().find(|n| n["path"] == scrollbar_path).unwrap_or_else(|| panic!("{file}: no OsuScrollbar at {scrollbar_path}"));
        let sb_box = nodes.iter().find(|n| n["path"] == format!("{scrollbar_path}.0")).unwrap_or_else(|| panic!("{file}: no scrollbar Box"));
        let nums = |v: &Value, k: &str, n: usize| -> Vec<f64> { (0..n).map(|i| v[k][i].as_f64().unwrap_or(0.0)).collect() };
        let score = find("DrawableGameplayLeaderboardScore")["path"].as_str().expect("score path").to_string();
        // `present_nodes` (ours) keeps a node only when its whole chain is present (the `--only-present` pruning); the full dump
        // marks each node by its own alpha, so prune the golden the same way by walking each node's path from the board.
        let present_of = |p: &str| nodes.iter().find(|n| n["path"] == p).map(|n| n["present"] == true).unwrap_or(false);
        let chain_present = |p: &str| {
            let mut cur = board.clone();
            if !present_of(&cur) {
                return false;
            }
            for seg in p[board.len()..].trim_start_matches('.').split('.').filter(|s| !s.is_empty()) {
                cur = format!("{cur}.{seg}");
                if !present_of(&cur) {
                    return false;
                }
            }
            true
        };
        let right = nodes.iter().find(|n| n["path"] == format!("{score}.0.2")).expect("right layer");
        let components = nodes.iter().find(|n| n["path"] == format!("{score}.0.2.1")).expect("components");
        out.push(GoldenSnap {
            gameplay: snap["gameplay_time"].as_f64().expect("gameplay_time"),
            main_alpha: alpha(at("4")),
            ruleset_alpha: alpha(at("5")),
            right_width: right["size"][0].as_f64().expect("right width"),
            components_alpha: alpha(components),
            present: nodes.iter().filter(|n| in_board(n) && chain_present(n["path"].as_str().expect("path"))).count(),
            present_types: nodes.iter().filter(|n| in_board(n) && chain_present(n["path"].as_str().expect("path"))).map(|n| n["type"].as_str().expect("type").to_string()).collect(),
            scrollbar: (
                nums(sb, "quad", 8),
                alpha(sb),
                [sb["size"][0].as_f64().expect("scrollbar width"), sb["size"][1].as_f64().expect("scrollbar height")],
                [nums(sb, "draw_colour", 4)[0], nums(sb, "draw_colour", 4)[1], nums(sb, "draw_colour", 4)[2], nums(sb, "draw_colour", 4)[3]],
                sb["present"] == true,
                sb["blending"].as_str().expect("scrollbar blending").to_string(),
                sb["corner_radius"].as_f64().expect("scrollbar corner radius"),
            ),
            scrollbar_box: (sb_box["present"] == true, alpha(sb_box)),
        });
    }
    Some(out)
}

/// Ours at one snapshot: `(main alpha, ruleset alpha, right width, components alpha, present nodes, their types,
/// scrollbar (quad scaled to 1920-wide window px, alpha, size, draw_colour, present, blending, corner_radius),
/// scrollbar Box (present, alpha))`.
type OursSnap = (f64, f64, f64, f64, usize, Vec<String>, (Vec<f64>, f64, [f64; 2], [f64; 4], bool, String, f64), (bool, f64));

fn ours(mode: HudVisibilityMode, want: &[GoldenSnap], state: &dyn Fn(f64) -> (bool, bool)) -> Option<Vec<OursSnap>> {
    let assets = root().join(".assets/lazer");
    let (Ok(fonts), Ok(counter_fonts)) = (osu_lazer::results::slice::try_load_results_fonts(&assets), CounterFonts::load(&assets)) else {
        skipped!(".assets/lazer has no fonts or counter textures");
        return None;
    };
    let textures = HudTextures::load(&assets);
    let mut tree = Tree::new();
    tree.set_fonts(fonts);
    let stores = CounterStores { text: tree.add_font_store(counter_fonts.text), wireframes: tree.add_font_store(counter_fonts.wireframes) };
    let r = tree.root();
    tree.set_size(r, v2(1366.0, 768.0));
    let content = tree.add(r, Kind::Container);
    let clock = tree.add_clock(0.0);
    let setup = HudSetup {
        replay_loaded: false,
        first_hit_time: 6016.0,
        last_hit_time: 99371.0,
        clock_start_time: 0.0,
        objects: vec![(6016.0, 99371.0)],
        username: "Guest".to_string(),
        ..HudSetup::default()
    };
    let mut hud = Hud::new(&mut tree, content, HudConfig { skin: HudSkin::Argon, setup, counter_stores: stores, textures, clock, playfield_skin_layer: (v2(0.0, 0.0), v2(1366.0, 768.0)), legacy: None });
    let mut out = Vec::new();
    let mut next = 0;
    let mut t = 0.0;
    while next < want.len() {
        assert!(t <= 20000.0, "the drive ran past the last snapshot");
        let (playing, holding) = state(t);
        // the clock leads: lazer's transforms start at the current frame's gameplay time, not the last frame's
        tree.set_clock_time(clock, t);
        hud.set_visibility(&mut tree, mode, playing, holding);
        hud.gameplay_leaderboard.set_play_state(&mut tree, playing, holding);
        hud.frame(&mut tree, &HudFrame { time: t, state: HudState::default(), cursor: Vec2::ZERO, judgements: &[] });
        if t >= want[next].gameplay - 1e-6 {
            let board = &hud.gameplay_leaderboard;
            let dump = present_nodes(&tree, board.root);
            let mut types: Vec<String> = dump.iter().map(|n| n["type"].as_str().unwrap_or("?").to_string()).collect();
            types.sort();
            // the full dump (not present-pruned) for the scrollbar subtree: it is hidden (alpha 0) under the board
            let mut lines = Vec::new();
            osu_ui::dump::dump_node(&tree, board.root, &|id| ("Loaded", tree.node(id).is_alive), &mut lines);
            let full: Vec<Value> = lines.iter().map(|l| serde_json::from_str(l).expect("dump line")).collect();
            let sb = full.iter().find(|n| n["type"] == "OsuScrollbar").expect("our OsuScrollbar");
            let sb_box = full.iter().find(|n| n["type"] == "Box" && n["path"].as_str().is_some_and(|p| p.ends_with(&format!("{}.0", sb["path"].as_str().expect("scrollbar path"))))).expect("our scrollbar Box");
            // our rig is 1366 UI units wide; the golden's quads are window px at 1920 wide
            let scale = 1920.0 / 1366.0;
            let sb_nums = |v: &Value, k: &str, n: usize| -> Vec<f64> { (0..n).map(|i| v[k][i].as_f64().unwrap_or(0.0)).collect() };
            let sb_colour = sb_nums(sb, "draw_colour", 4);
            let sb_box_colour = sb_nums(sb_box, "draw_colour", 4);
            let _ = sb_box_colour;
            out.push((
                f64::from(tree.node(hud.main_components).alpha),
                f64::from(tree.node(hud.ruleset_components).alpha),
                f64::from(tree.node(board.right_layer()).size.x),
                f64::from(tree.node(board.score_components()).alpha),
                dump.len(),
                types,
                (
                    sb_nums(sb, "quad", 8).iter().map(|v| v * scale).collect(),
                    sb["alpha"].as_f64().unwrap_or(1.0),
                    [sb["size"][0].as_f64().expect("scrollbar width"), sb["size"][1].as_f64().expect("scrollbar height")],
                    [sb_colour[0], sb_colour[1], sb_colour[2], sb_colour[3]],
                    sb["present"] == true,
                    sb["blending"].as_str().expect("scrollbar blending").to_string(),
                    sb["corner_radius"].as_f64().expect("scrollbar corner radius"),
                ),
                (sb_box["present"] == true, sb_box["alpha"].as_f64().unwrap_or(1.0)),
            ));
            next += 1;
        }
        t += 4.0;
    }
    Some(out)
}

fn check(file: &str, mode: HudVisibilityMode, state: &dyn Fn(f64) -> (bool, bool)) {
    let Some(want) = golden(file) else { return };
    let Some(got) = ours(mode, &want, state) else { return };
    for (w, o) in want.iter().zip(&got) {
        let t = w.gameplay;
        assert!((w.main_alpha - o.0).abs() <= 0.004, "{file} t={t}: main alpha {} vs lazer {}", o.0, w.main_alpha);
        assert!((w.ruleset_alpha - o.1).abs() <= 0.004, "{file} t={t}: ruleset alpha {} vs lazer {}", o.1, w.ruleset_alpha);
        assert!((w.right_width - o.2).abs() <= 0.5, "{file} t={t}: right layer width {} vs lazer {}", o.2, w.right_width);
        assert!((w.components_alpha - o.3).abs() <= 0.004, "{file} t={t}: components alpha {} vs lazer {}", o.3, w.components_alpha);
        if o.4 != w.present {
            panic!("{file} t={t}: present nodes of the gameplay leaderboard {} vs lazer {}:\nours: {:?}\nlazer: {:?}", o.4, w.present, o.5, w.present_types);
        }
        // the scrollbar subtree (no exclusion): alpha, size, present flags, blending and corner radius at every
        // snapshot; quad and draw_colour where the golden's board is axis-aligned (before the fail, whose screen
        // rotation/greying is the FailAnimationContainer's, proven under "Fail: screen animation", not this rig's)
        let (wq, wa, ws, wc, wp, wb, wr) = &w.scrollbar;
        let (oq, oa, os_, oc, op, ob, or_) = &o.6;
        assert!((wa - oa).abs() <= 0.004, "{file} t={t}: scrollbar alpha {oa} vs lazer {wa}");
        assert!((ws[0] - os_[0]).abs() <= 0.5 && (ws[1] - os_[1]).abs() <= 0.5, "{file} t={t}: scrollbar size {os_:?} vs lazer {ws:?}");
        assert_eq!(*wp, *op, "{file} t={t}: scrollbar present");
        assert_eq!(wb, ob, "{file} t={t}: scrollbar blending");
        assert!((wr - or_).abs() <= 0.5, "{file} t={t}: scrollbar corner radius {or_} vs lazer {wr}");
        assert_eq!(w.scrollbar_box, o.7, "{file} t={t}: scrollbar Box (present, alpha) {} vs lazer {:?}", o.7.1, w.scrollbar_box);
        let axis_aligned = (wq[1] - wq[7]).abs() < 0.01 && (wq[0] - wq[6]).abs() < 0.01;
        if axis_aligned {
            for (i, (x, y)) in oq.iter().zip(wq.iter()).enumerate() {
                assert!((x - y).abs() <= 0.5, "{file} t={t}: scrollbar quad[{i}] {x} vs lazer {y}");
            }
            for i in 0..4 {
                assert!((oc[i] - wc[i]).abs() <= 0.004, "{file} t={t}: scrollbar draw_colour[{i}] {} vs lazer {}", oc[i], wc[i]);
            }
        }
    }
}

/// Break (intro) -> Playing at 4016 ms -> the fail at 7200 ms, as lazer's live play runs it.
fn play_state(t: f64) -> (bool, bool) {
    ((4016.0..7200.0).contains(&t), false)
}

/// Active play throughout after 4016 ms (the Always/Never snapshots end at 4744 ms).
fn playing_state(t: f64) -> (bool, bool) {
    (t >= 4016.0, false)
}

/// Row "HUD visibility mode" (HideDuringGameplay) and the rows it drives: the HUD fades out over 300 ms when active play starts,
/// the leaderboard collapses over 500 ms, and both come back in the fail (`NotPlaying`).
#[test]
fn hud_visibility_hide_during_gameplay_matches_oracle() {
    check("hide.json", HudVisibilityMode::HideDuringGameplay, &play_state);
}

#[test]
fn hud_visibility_always_matches_oracle() {
    check("always.json", HudVisibilityMode::Always, &playing_state);
}

#[test]
fn hud_visibility_never_matches_oracle() {
    check("never.json", HudVisibilityMode::Never, &playing_state);
}

/// Row "Gameplay leaderboard": holding Control (`HoldForHUD`, gameplay 4544 to 5344 ms in the capture) expands the panel during
/// active play, and releasing it collapses again.
#[test]
fn gameplay_leaderboard_expands_while_control_held_matches_oracle() {
    check("hold.json", HudVisibilityMode::Always, &|t: f64| (t >= 4016.0, (4544.0..5344.0).contains(&t)));
}

/// Planted fault: a HUD that shows in `Never` mode fails the Never compare.
#[test]
#[should_panic(expected = "main alpha")]
fn a_hud_that_ignores_never_fails_the_compare() {
    check("never.json", HudVisibilityMode::Always, &playing_state);
}

/// Planted fault: a leaderboard that stays collapsed while Control is held fails the hold compare.
#[test]
#[should_panic(expected = "right layer width")]
fn a_leaderboard_that_stays_collapsed_when_held_fails_the_compare() {
    check("hold.json", HudVisibilityMode::Always, &playing_state);
}
