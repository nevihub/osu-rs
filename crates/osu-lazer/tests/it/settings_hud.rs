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

// ---- Score display mode ----------------------------------------------------------------------------------------------------------------

/// The score counter in each snapshot of `reference/golden/score-display/{standardised,classic}.json`: (time, current, text, wireframe). Made with
/// `ui-tree player --only-present --max-depth 1 --step-ms 4 --skin argon --size 1920x1080 --map reference/maps/linear.osu --times
/// 3000,12000,16000,20000,30000 --setting ScoreDisplayMode=Standardised|Classic` (the probe's `score_counter`; each captured twice, identical but
/// for `wall_ms`). `current` is the display score the counter was given by `ScoreProcessor.GetDisplayScore(mode)`; the counter rolls to it, so
/// the text equals it only where it has settled (30000 ms). The scores fed to our counter are not the golden's `current`: they are
/// `HudState::from_judge` of our own judge playing the oracle's autoplay frames of the same map to the snapshot's gameplay time
/// (host 30000 ms = gameplay 29744 ms), asserted against the judge golden's judgements at that pass
/// (`linear.NM.auto.judge.json`) first, so the classic conversion is ours and is golden-checked on the way.
fn golden_score_counter(file: &str) -> Option<Vec<(f64, i64, String, usize)>> {
    let path = root().join("reference/golden/score-display").join(file);
    if !path.exists() {
        skipped!("{} is missing", path.display());
        return None;
    }
    let g: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("golden")).expect("golden json");
    Some(
        g["snapshots"]
            .as_array()
            .expect("snapshots")
            .iter()
            .map(|s| {
                let c = &s["player"]["score_counter"];
                assert_eq!(c["type"], "ArgonScoreCounter");
                (s["time"].as_f64().expect("time"), c["current"].as_i64().expect("current"), c["text"].as_str().expect("text").to_string(), c["wireframe"].as_str().expect("wireframe").len())
            })
            .collect(),
    )
}

/// Ours: an Argon HUD in the given mode, fed a standardised and a classic score (as `HudState` carries both), run for 2 s; what its counter
/// shows. `None` without `.assets/lazer`.
fn ours_score_counter(classic: bool, total: i64, classic_score: i64) -> Option<(String, usize)> {
    use osu_lazer::hud::fonts::CounterFonts;
    use osu_lazer::hud::{overlay, Hud, HudFrame, HudSetup, HudSkin, HudState};
    let assets = root().join(".assets/lazer");
    let (Ok(fonts), Ok(counter_fonts)) = (osu_lazer::results::slice::try_load_results_fonts(&assets), CounterFonts::load(&assets)) else {
        skipped!(".assets/lazer has no fonts or counter textures");
        return None;
    };
    let mut tree = Tree::new();
    tree.set_fonts(fonts);
    let stores = osu_lazer::hud::counter_text::CounterStores { text: tree.add_font_store(counter_fonts.text), wireframes: tree.add_font_store(counter_fonts.wireframes) };
    let r = tree.root();
    tree.set_size(r, v2(1366.0, 768.0));
    let content = tree.add(r, Kind::Container);
    let clock = tree.add_clock(0.0);
    let textures = HudTextures::load(&assets);
    let mut hud = Hud::new(&mut tree, content, overlay::HudConfig { skin: HudSkin::Argon, setup: HudSetup::default(), counter_stores: stores, textures, clock, playfield_skin_layer: (v2(0.0, 0.0), v2(1366.0, 768.0)), legacy: None });
    hud.set_score_display_classic(&mut tree, classic);
    let state = HudState { total_score: total, classic_score, ..HudState::default() };
    let mut t = -4.0;
    while t < 2000.0 {
        t += 4.0;
        tree.set_clock_time(clock, t);
        hud.frame(&mut tree, &HudFrame { time: t, state, cursor: Vec2::ZERO, judgements: &[] });
    }
    hud.argon_score_text(&tree)
}

/// The counter is driven with the target that lazer's ScoreProcessor supplied on *each* update.
/// This isolates its timing and rounding from the judge and from how often a recorder sampled the screen.
/// lazer: LegacyScoreCounter.cs LegacyScoreCounter, RollingCounter.cs RollingCounter.TransformCount
#[test]
fn legacy_hddt_score_roll_matches_every_oracle_frame() {
    use osu_lazer::hud::fonts::CounterFonts;
    use osu_lazer::hud::{legacy, overlay, Hud, HudFrame, HudSkin, HudState};
    let path = root().join("reference/golden/score-display/legacy-hddt.json");
    let assets = root().join(".assets/lazer");
    let dir = root().join(".assets/lazer-classic");
    if !path.exists() || !dir.exists() || !assets.exists() {
        skipped!("legacy-hddt.json or the extracted HUD assets are missing");
        return;
    }
    let g: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let frames = g["snapshots"].as_array().unwrap();
    assert_eq!(frames.len(), 1501);
    let mut tree = Tree::new();
    tree.set_fonts(osu_lazer::results::slice::try_load_results_fonts(&assets).unwrap());
    let fonts = CounterFonts::load(&assets).unwrap();
    let stores = osu_lazer::hud::counter_text::CounterStores { text: tree.add_font_store(fonts.text), wireframes: tree.add_font_store(fonts.wireframes) };
    let r = tree.root();
    tree.set_size(r, v2(1366.0, 768.0));
    let clock = tree.add_clock(0.0);
    let legacy = legacy::LegacyHudSkin::load(&mut tree, &legacy::FolderSkin::new(dir), "classic").unwrap();
    let mut hud = Hud::new(&mut tree, r, overlay::HudConfig {
        skin: HudSkin::Legacy, setup: HudSetup::default(), counter_stores: stores, textures: HudTextures::load(&assets),
        clock, playfield_skin_layer: (Vec2::ZERO, v2(1366.0, 768.0)), legacy: Some(legacy),
    });
    hud.set_playback_rate(1.5);
    let score = (0..tree.node_count() as u32).map(NodeId).find(|&id| tree.node(id).type_name == Some("LegacyScoreCounter")).unwrap();
    let digits = tree.node(score).children[0];
    for (i, snapshot) in frames.iter().enumerate() {
        let counter = &snapshot["player"]["score_counter"];
        let host = snapshot["host_time"].as_f64().unwrap();
        assert_eq!(host, 4000.0 + i as f64 * 4.0);
        let time = snapshot["gameplay_time"].as_f64().unwrap();
        let state = HudState { total_score: counter["current"].as_i64().unwrap(), ..HudState::default() };
        tree.set_clock_time(clock, time);
        hud.frame_with_host_time(&mut tree, &HudFrame { time, state, cursor: Vec2::ZERO, judgements: &[] }, Some(host));
        assert_eq!(tree.time_of(score), host);
        let expected = counter["displayed"].as_i64().unwrap();
        assert_eq!(tree.node(digits).text.as_ref().unwrap().text, format!("{expected:06}"), "host {host}, map {time}");
    }
}

/// The gameplay time of the score-display goldens' last snapshot: host 30000 ms minus the player load offset
/// (the probe's host-to-gameplay shift; at gameplay 29744 the judge golden's last applied judgement is the one
/// whose total/classic are the counter's settled 189168/388743).
const SETTLED_GAMEPLAY_MS: f64 = 29744.0;

/// Ours, end to end: `osu-judge` plays `linear.osu` with the oracle's autoplay frames (`linear.NM.autoplay.json`) to
/// `SETTLED_GAMEPLAY_MS`; the resulting `HudState`'s standardised and classic scores, asserted equal to the judge
/// golden's last judgement applied by then (`linear.NM.auto.judge.json`: its `total_score`/`classic_score` at that
/// pass), so both the total and our classic conversion are golden-checked, not fed. `None` without the map, frames
/// or judge golden.
fn ours_scores_at_30000() -> Option<(i64, i64)> {
    use osu_lazer::hud::feed::HudState;
    use std::sync::Arc;
    let map_path = root().join("reference/maps/linear.osu");
    let frames_path = root().join("reference/golden/linear.NM.autoplay.json");
    let judge_golden_path = root().join("reference/golden/linear.NM.auto.judge.json");
    if !map_path.exists() || !frames_path.exists() || !judge_golden_path.exists() {
        skipped!("{} (or the map or the autoplay frames) is missing", judge_golden_path.display());
        return None;
    }
    let bytes = std::fs::read(&map_path).expect("linear.osu");
    let playable = Arc::new(osu_core::load_playable(&bytes, &osu_core::Mods::none()).expect("linear playable"));
    let frames: Value = serde_json::from_str(&std::fs::read_to_string(&frames_path).expect("autoplay frames")).expect("frames json");
    let mut judge = osu_judge::Judge::new(playable);
    let mut out = Vec::new();
    for f in frames["frames"].as_array().expect("frames") {
        let t = f["time"].as_f64().expect("frame time");
        if t > SETTLED_GAMEPLAY_MS {
            break;
        }
        judge.update(t, osu_core::Vec2::new(f["x"].as_f64().expect("frame x") as f32, f["y"].as_f64().expect("frame y") as f32), f["left"].as_bool().unwrap_or(false), f["right"].as_bool().unwrap_or(false), &mut out);
    }
    judge.update(SETTLED_GAMEPLAY_MS, osu_core::Vec2::new(256.0, 192.0), false, false, &mut out);
    let state = HudState::from_judge(&judge);
    let judge_golden: Value = serde_json::from_str(&std::fs::read_to_string(&judge_golden_path).expect("judge golden")).expect("judge golden json");
    let passes = judge_golden["passes"].as_array().expect("judge passes");
    let settled = judge_golden["judgements"]
        .as_array()
        .expect("judgements")
        .iter()
        .rfind(|j| passes[j["pass"].as_u64().expect("pass index") as usize].as_f64().expect("pass time") <= SETTLED_GAMEPLAY_MS)
        .expect("a judgement by the settled snapshot");
    assert_eq!(state.total_score, settled["total_score"].as_i64().expect("judgement total_score"), "our judge's standardised score at {SETTLED_GAMEPLAY_MS} ms against the judge golden at that pass");
    assert_eq!(state.classic_score, settled["classic_score"].as_i64().expect("judgement classic_score"), "our classic conversion at {SETTLED_GAMEPLAY_MS} ms against the judge golden at that pass");
    Some((state.total_score, state.classic_score))
}

/// Row "Setting: Score display mode": lazer's HUD shows `GetDisplayScore(mode)` in the counter and pads its wireframe to 6 digits (Standardised)
/// or 8 (Classic). Fed our own judge's scores for the same play (see `ours_scores_at_30000`), ours shows the same text and wireframe in each mode.
fn check_score_mode(classic: bool) {
    let (Some(std_g), Some(cl_g)) = (golden_score_counter("standardised.json"), golden_score_counter("classic.json")) else { return };
    let want = if classic { &cl_g } else { &std_g };
    // the last snapshot is the settled one; our scores at that moment come from our judge, not the golden
    let Some((std_now, cl_now)) = ours_scores_at_30000() else { return };
    assert_eq!(std_now, std_g.last().expect("a snapshot").1, "our judge's standardised score at 30000 ms against lazer's counter");
    assert_eq!(cl_now, cl_g.last().expect("a snapshot").1, "our judge's classic score at 30000 ms against lazer's counter");
    assert!(cl_now > std_now, "the classic score is the larger one at this point of the play");
    let (_, _, text, wire) = want.last().expect("a snapshot");
    let Some((ours_text, ours_wire)) = ours_score_counter(classic, std_now, cl_now) else { return };
    assert_eq!(&ours_text, text, "score text (classic={classic})");
    assert_eq!(ours_wire, *wire, "wireframe digits (classic={classic})");
    // before the first hit: "0" over a 6 or 8 digit wireframe
    let (_, _, text0, wire0) = &want[0];
    let Some((zero_text, zero_wire)) = ours_score_counter(classic, 0, 0) else { return };
    assert_eq!((&zero_text, zero_wire), (text0, *wire0), "score text and wireframe at 0 (classic={classic})");
}

#[test]
fn score_display_standardised_shows_the_standardised_score_as_in_lazer() {
    check_score_mode(false);
}

#[test]
fn score_display_classic_shows_the_classic_score_as_in_lazer() {
    check_score_mode(true);
}

/// Planted fault, kept as a test: a counter that ignores the mode fails the classic compare.
#[test]
#[should_panic(expected = "classic=true")]
fn a_counter_that_ignores_the_mode_fails_the_classic_compare() {
    let (Some(_std_g), Some(cl_g)) = (golden_score_counter("standardised.json"), golden_score_counter("classic.json")) else { return };
    let Some((std_now, cl_now)) = ours_scores_at_30000() else { return };
    let Some((text, wire)) = ours_score_counter(false, std_now, cl_now) else { return };
    let (_, _, want_text, want_wire) = cl_g.last().expect("a snapshot");
    assert_eq!((&text, wire), (want_text, *want_wire), "classic=true: the counter in Standardised mode against lazer's Classic");
}
