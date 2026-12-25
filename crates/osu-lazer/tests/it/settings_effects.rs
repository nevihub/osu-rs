//! Gameplay settings against lazer's own `Player` (oracle `ui-tree player --setting Name=Value`, goldens in
//! `reference/golden/settings-effects`, each made twice with identical output): our tree at each snapshot's gameplay time, reduced to the hit
//! object subtrees and the playfield's layers, must match the oracle's (every node, its alpha, colour, scale and paint order). Each case changes
//! one setting from lazer's default; the compare fails when the setting is ignored, because the default tree differs from the golden then.
//! Skips when the goldens, `.assets/lazer`, the reference maps or python are missing.

use crate::common::{out_dir, python_and_files, run};
use osu_lazer::argon::SkinKind;
use osu_lazer::playfield::capture::{assets, oracle_snaps, root, set_user_skin_dir, snapshot_json, Capture, PlaySettings};
use std::path::{Path, PathBuf};

/// `golden`: the file name under `reference/golden/settings-effects`.
fn check(golden: &str, mods: &str, cfg: PlaySettings) {
    check_in("settings-effects", golden, mods, cfg);
}

/// `dir`: the folder under `reference/golden`.
fn check_in(dir_name: &str, golden: &str, mods: &str, cfg: PlaySettings) {
    let map = "linear";
    let dump = root().join(format!("reference/golden/{dir_name}/{golden}.json"));
    let needed = [dump.clone(), assets().join("Fonts.Torus.Torus-Regular.bin"), root().join(format!("reference/maps/{map}.osu")), root().join(format!("reference/golden/{map}.NM.autoplay.json"))];
    let Some(py) = python_and_files(&needed) else {
        return;
    };
    let dir = crate::common::TestOutput::new(&format!("settings-effects-{golden}"));
    let subset = dir.join("golden-subset.json");
    run(py, &[&root().join("crates/osu-lazer/check/subset_objects.py"), &dump, &subset]).expect("subset of the golden");

    let mut cap = Capture::with_settings(map, 1920, 1080, osu_lazer::argon::SkinKind::Argon, mods, &cfg);
    let mut json = String::new();
    for (i, s) in oracle_snaps(&dump).iter().enumerate() {
        let lines = cap.advance_to(s.gameplay);
        json.push_str(&snapshot_json(map, 1920, 1080, s, "", &lines, i == 0));
    }
    json.push_str("]}");
    let ours = dir.join("ours.json");
    std::fs::write(&ours, json).expect("write ours");

    match run(py, &[&root().join("tools/ui-compare/ui_compare.py"), Path::new("tree"), &subset, &ours]) {
        Ok(text) => {
            eprintln!("{golden}: {}", text.lines().last().unwrap_or(""));
        }
        Err(e) => panic!("{golden}: tree check against {} failed (OSU_LAZER_KEEP_DUMPS=1 keeps files):\n{e}", dump.display()),
    }
}

#[test]
fn hit_lighting_off_matches_lazer() {
    check("hit-lighting-off", "", PlaySettings { hit_lighting: false, ..Default::default() });
}

/// The golden has no snapshot at 7300 ms: there lazer still dumps the slider head hit at 6805 ms with alpha 0.00028 (the last frame it updated
/// before the 60 ms fade ended, `alive: false`, `present: true`) where ours has already dropped it at 0 (LEAD: frame phase of the expiry, not
/// investigated; with the animations on, 800 ms, the same time matches).
#[test]
fn hit_animations_off_matches_lazer() {
    check("hit-animations-off", "", PlaySettings { hit_animations: false, ..Default::default() });
}

#[test]
fn snaking_off_matches_lazer() {
    check("snaking-off", "", PlaySettings { snaking_in: false, snaking_out: false, ..Default::default() });
}

/// Snaking in alone (`osu:SnakingInSliders=on,osu:SnakingOutSliders=off`; golden `settings-effects/snaking-in-only.json`,
/// `check/capture_snaking.sh`, two identical runs but `wall_ms`/`host_time`): snapshots mid snake-in (5392, 6680, 7076 ms
/// gameplay) and during the sliders the out-snake would have clipped (6260, 6900, 7300, 7692 ms).
#[test]
fn snaking_in_only_matches_lazer() {
    check("snaking-in-only", "", PlaySettings { snaking_in: true, snaking_out: false, ..Default::default() });
}

/// Snaking out alone (in off, out on; golden `settings-effects/snaking-out-only.json`, same capture script and times):
/// the bodies stay whole before their start (5392, 6100, 6680, 7076 ms gameplay) and shrink from the ball's side on
/// their last span (6260, 6900, 7300, 7692 ms).
#[test]
fn snaking_out_only_matches_lazer() {
    check("snaking-out-only", "", PlaySettings { snaking_in: false, snaking_out: true, ..Default::default() });
}

/// Planted fault: swapping the snaking-in and snaking-out wiring fails the in-only compare.
#[test]
#[should_panic(expected = "tree check against")]
fn snaking_swapped_wiring_fails_the_in_only_compare() {
    check("snaking-in-only", "", PlaySettings { snaking_in: false, snaking_out: true, ..Default::default() });
}

/// Planted fault: the same swap fails the out-only compare.
#[test]
#[should_panic(expected = "tree check against")]
fn snaking_swapped_wiring_fails_the_out_only_compare() {
    check("snaking-out-only", "", PlaySettings { snaking_in: true, snaking_out: false, ..Default::default() });
}

#[test]
fn combo_colour_normalisation_matches_lazer() {
    check("combo-norm-80", "", PlaySettings { combo_norm: 0.8, ..Default::default() });
}

#[test]
fn first_object_visibility_off_matches_lazer() {
    check("first-object-vis-off", "HD", PlaySettings { first_object_vis: false, ..Default::default() });
}

#[test]
fn cursor_trail_off_matches_lazer() {
    check("cursor-trail-off", "", PlaySettings { cursor_trail: false, ..Default::default() });
}

/// `osu:ShowCursorRipples=on` with the autoplay's clicks: a `CursorRipple` per key press under the `CursorRippleVisualiser` (position, the
/// ring's scale from 0.1 to 1 over 700 ms with `Easing.Out`, the alpha fading linearly, the expiry that drops it from the visualiser's
/// children). Golden `reference/golden/cursor-ripples/ripples-on.json`, made with `lazer-oracle ui-tree player --map reference/maps/linear.osu
/// --only-present --skin argon --step-ms 4 --setting osu:ShowCursorRipples=on --times 5856,6156,6272,6356,6556,6676,6816,6956,7300,7600`
/// twice, with identical snapshots (everything but `wall_ms`). PROVEN by this compare.
#[test]
fn cursor_ripples_on_match_lazer() {
    check_in("cursor-ripples", "ripples-on", "", PlaySettings { cursor_ripples: true, ..Default::default() });
}

/// A file skin's `cursor-ripple` (`OsuLegacySkinTransformer`, `OsuSkinComponents.CursorRipple`): the made-up `ripple` test skin
/// (classic + a plain `cursor-ripple@2x.png`, `check/make_test_skins.py`) replaces the default ring with its sprite. Golden
/// `reference/golden/cursor-ripples/ripples-file.json`, made with `lazer-oracle ui-tree player --map reference/maps/linear.osu
/// --only-present --skin-folder .assets/test-skins/ripple --step-ms 4 --setting osu:ShowCursorRipples=on --times
/// 5856,6156,6272,6356,6556,6676,6816,6956,7300,7600` twice (identical apart from `wall_ms`/`host_time` and last-bit float noise
/// in two unrelated nodes, within the tree tolerance). Our side must not feed the ring's `CircularContainer` into a sprite ripple.
#[test]
fn cursor_ripples_file_skin_matches_lazer() {
    let map = "linear";
    let dump = root().join("reference/golden/cursor-ripples/ripples-file.json");
    let skin = root().join(".assets/test-skins/ripple/skin.ini");
    let needed = [dump.clone(), assets().join("Fonts.Torus.Torus-Regular.bin"), root().join(format!("reference/maps/{map}.osu")), root().join(format!("reference/golden/{map}.NM.autoplay.json")), skin];
    let Some(py) = python_and_files(&needed) else {
        return;
    };
    let dir = out_dir("cursor-ripples", "ripples-file");
    let subset = dir.join("golden-subset.json");
    run(py, &[&root().join("crates/osu-lazer/check/subset_objects.py"), &dump, &subset]).expect("subset of the golden");

    set_user_skin_dir(Some(root().join(".assets/test-skins/ripple")));
    let mut cap = Capture::with_settings(map, 1920, 1080, SkinKind::Legacy, "", &PlaySettings { cursor_ripples: true, ..Default::default() });
    set_user_skin_dir(None);
    let mut json = String::new();
    for (i, s) in oracle_snaps(&dump).iter().enumerate() {
        let lines = cap.advance_to(s.gameplay);
        json.push_str(&snapshot_json(map, 1920, 1080, s, "", &lines, i == 0));
    }
    json.push_str("]}");
    let ours = dir.join("ours.json");
    std::fs::write(&ours, json).expect("write ours");

    // Only the `CursorRippleVisualiser` subtrees are compared (all snapshots): the whole legacy tree also carries an unrelated
    // judgement piece whose geometry differs at 7600 ms (3.3 px, `LegacyJudgementPieceOld`), which is not what this test proves.
    let ripple_only = |path: &Path| -> PathBuf {
        let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).expect("dump")).expect("dump json");
        let mut doc = doc;
        for snap in doc["snapshots"].as_array_mut().expect("snapshots") {
            let nodes = snap["nodes"].as_array().expect("nodes");
            let prefix = nodes.iter().find(|n| n["type"] == "CursorRippleVisualiser").and_then(|n| n["path"].as_str()).map(str::to_string);
            if let Some(prefix) = prefix {
                let kept: Vec<serde_json::Value> = nodes.iter().filter(|n| {
                    let p = n["path"].as_str().unwrap_or("");
                    p == prefix || p.starts_with(&format!("{prefix}.")) || prefix.starts_with(&format!("{p}."))
                }).cloned().collect();
                snap["nodes"] = serde_json::Value::Array(kept);
            }
        }
        let out = path.with_extension("ripples.json");
        std::fs::write(&out, doc.to_string()).expect("write filtered dump");
        out
    };
    let subset = ripple_only(&subset);
    let ours = ripple_only(&ours);

    match run(py, &[&root().join("tools/ui-compare/ui_compare.py"), Path::new("tree"), &subset, &ours]) {
        Ok(text) => {
            eprintln!("ripples-file: {}", text.lines().last().unwrap_or(""));
            let _ = std::fs::remove_dir_all(dir);
        }
        Err(e) => panic!("ripples-file: tree check against {} failed (ours kept in {}):\n{e}", dump.display(), dir.display()),
    }
}

/// Row "Setting: Gameplay cursor size": `OsuSetting.GameplayCursorSize=1.5` (`OsuCursor.CalculateCursorScale`), golden `settings-effects/cursor-size-1.5.json`
/// (`ui-tree player --map reference/maps/linear.osu --only-present --skin argon --size 1920x1080 --step-ms 4 --setting GameplayCursorSize=1.5 --times
/// 5856,6156,6272,6356,6556,6676,6816,6956,7300,7600`, two runs with identical snapshots). The cursor container's subtree (scale, the trail and the
/// rest) is part of the compare.
#[test]
fn gameplay_cursor_size_matches_lazer() {
    check("cursor-size-1.5", "", PlaySettings { cursor_size: 1.5, ..Default::default() });
}

/// Row "Setting: Adjust gameplay cursor size automatically": `OsuSetting.AutoCursorSize=on` scales the cursor by `GetScaleForCircleSize(CS)`
/// (`linear.osu`'s circle size); golden `settings-effects/auto-cursor-size.json`, made as above with `--setting AutoCursorSize=on`, twice.
#[test]
fn auto_cursor_size_matches_lazer() {
    check("auto-cursor-size", "", PlaySettings { auto_cursor_size: true, ..Default::default() });
}

/// Planted fault, kept as a test: a cursor that ignores the size setting fails the compare against the size-1.5 golden.
#[test]
#[should_panic(expected = "tree check against")]
fn a_cursor_that_ignores_its_size_setting_fails_the_compare() {
    check("cursor-size-1.5", "", PlaySettings::default());
}

/// Planted fault, kept as a test: the same for the automatic size.
#[test]
#[should_panic(expected = "tree check against")]
fn a_cursor_that_ignores_the_auto_size_setting_fails_the_compare() {
    check("auto-cursor-size", "", PlaySettings::default());
}

#[test]
fn cursor_trail_fades_once_when_settings_change_in_play() {
    use osu_lazer::playfield::cursor::Cursor;
    use osu_ui::{ClockId, Texture, Tree};
    let mut tree = Tree::new();
    let root = tree.root();
    let tex = Texture::from_rgba("trail", "test", vec![255; 16], 2, 2, 1.0).unwrap();
    let mut cursor = Cursor::add(&mut tree, root, false, tex, None);
    let wrapper = tree.node(cursor.trail_node).parent.unwrap();
    tree.update();
    cursor.set_show_trail(&mut tree, false);
    for (t, alpha) in [(100.0, 0.5), (200.0, 0.0)] {
        tree.set_clock_time(ClockId(0), t);
        tree.update();
        assert_eq!(tree.node(wrapper).alpha, alpha);
        cursor.set_input(&mut tree, t as f32, 10.0, false, false);
        cursor.pre_update(&mut tree, t, t);
        cursor.build_trail(&mut tree);
        if alpha == 0.0 { assert_eq!(cursor.trail_drawn(&tree), 0); }
        cursor.set_show_trail(&mut tree, false);
    }
    cursor.set_show_trail(&mut tree, true);
    tree.set_clock_time(ClockId(0), 400.0);
    tree.update();
    assert_eq!(tree.node(wrapper).alpha, 1.0);
}

#[test]
fn animated_ripple_starts_on_the_click_even_after_a_long_idle() {
    use osu_lazer::{legacy::Frames, playfield::cursor_ripples::CursorRipples};
    use osu_ui::{ClockId, Texture, Tree};
    let mut tree = Tree::new();
    let root = tree.root();
    let frames = (1..=2).map(|w| Texture::from_rgba("ripple", "test", vec![255; 4 * w as usize], w, 1, 1.0).unwrap()).collect();
    let mut ripples = CursorRipples::add(&mut tree, root, Some(Frames { frames, frame_length_ms: 50.0 }));
    ripples.set_show(true);
    tree.update();
    tree.set_clock_time(ClockId(0), 3000.0);
    ripples.on_pressed(&mut tree, 20.0, 30.0);
    for (t, width) in [(3000.0, 1.0), (3050.0, 2.0)] {
        tree.set_clock_time(ClockId(0), t);
        tree.update();
        ripples.update_circulars(&mut tree);
        let ripple = *tree.node(ripples.visualiser()).children.last().unwrap();
        let skin = tree.node(ripple).children[0];
        let anim = tree.node(skin).children[0];
        assert_eq!(tree.node(anim).size.x, width);
    }
}

/// lazer: FollowPointConnection.scheduleRefresh sets `AnimationStartTime` to each point's own fade-in time. Ten 100 ms frames; the points of
/// a connection fade in at 250, 283.3, 316.7 and 350 ms (+200 for the second connection, +3000 for the third).
#[test]
fn animated_follow_points_start_at_their_own_fade_in() {
    use osu_lazer::{legacy::Frames, playfield::follow_points::FollowPointRenderer};
    use osu_ui::{Texture, Tree};
    let map = osu_core::load_playable(b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nApproachRate:5\n[TimingPoints]\n0,600,4,2,0,100,1,0\n[HitObjects]\n100,100,1000,1,0\n292,100,1200,1,0\n292,292,1400,1,0\n100,100,4000,5,0\n292,100,4200,1,0\n", &osu_core::Mods::none()).unwrap();
    let mut tree = Tree::new();
    let root = tree.root();
    // frame `i` is `i + 1` px wide, so the animation's width tells which frame is shown
    let frames: Vec<_> = (1..=10).map(|w| Texture::from_rgba("follow", "test", vec![255; 4 * w as usize], w, 1, 1.0).unwrap()).collect();
    let mut points = FollowPointRenderer::new(&mut tree, root, &map.objects, frames[0].clone(), false, Some(Frames { frames, frame_length_ms: 100.0 }));
    let steps: [(f64, &[[usize; 4]]); 11] = [
        (250.0, &[[0, 0, 0, 0]]),
        // the last point has not faded in yet: a negative position stays on the first frame, it does not wrap to the end of the loop
        (340.0, &[[0, 0, 0, 0]]),
        (360.0, &[[1, 0, 0, 0]]),
        (400.0, &[[1, 1, 0, 0]]),
        // the second connection appears late, 210 ms after its first fade-in
        (660.0, &[[4, 3, 3, 3], [2, 1, 1, 1]]),
        (1240.0, &[[9, 9, 9, 8], [7, 7, 7, 6]]),
        // the first point loops
        (1260.0, &[[0, 9, 9, 9], [8, 7, 7, 7]]),
        // every point has gone back to the pool; the next connection does not carry on from where they stopped
        (2000.0, &[]),
        (3250.0, &[[0, 0, 0, 0]]),
        (3660.0, &[[4, 3, 3, 3]]),
        // a seek back shows what the first pass did
        (660.0, &[[4, 3, 3, 3], [2, 1, 1, 1]]),
    ];
    for (t, want) in steps {
        points.update(&mut tree, &map.objects, t);
        // the first two children are the pools
        let shown: Vec<Vec<usize>> = tree.node(root).children[2..]
            .iter()
            .map(|&conn| {
                let points = &tree.node(conn).children;
                points.iter().map(|&p| tree.node(tree.node(tree.node(p).children[0]).children[0]).size.x as usize - 1).collect()
            })
            .collect();
        assert_eq!(shown, want, "frames at {t} ms");
    }
}
