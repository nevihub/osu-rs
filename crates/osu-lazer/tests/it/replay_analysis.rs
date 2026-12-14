//! The replay analysis overlay against the oracle golden `replay-analysis/on.json`
//! (`ui-tree player --only-present --step-ms 4 --skin argon --size 1920x1080 --map reference/maps/linear.osu
//! --times 6000,10000 --setting ReplaySettingsOverlay=on,osu:ReplayClickMarkersEnabled=on,osu:ReplayFrameMarkersEnabled=on,
//! osu:ReplayCursorPathEnabled=on`, captured twice, identical but for `wall_ms`; gameplay times 5744 and 9744),
//! `replay-analysis/on-length-400.json` (the same capture with `osu:ReplayAnalysisDisplayLength=400` added, also twice
//! identical but for `wall_ms`; gameplay times 5744 and 9744), and
//! `replay-analysis/hide-cursor.json` (the same with `osu:ReplayCursorHideEnabled=on`, also twice identical).
//! The input frames are the oracle's own autoplay for the map (`linear.NM.autoplay.json`, the generator the capture played).
//! Compares are exact (f32 bit patterns, type sequences, texts): no tolerance, nothing masked.

use osu_judge::ReplayFrame;
use osu_lazer::playfield::{Playfield, PlayfieldAssets};
use osu_lazer::replay_analysis::{AnalysisBindables, ReplayAnalysisOverlay, DISPLAY_LENGTH_DEFAULT};
use osu_lazer::replay_overlay::{played_on_text, ReplayGlyphs, ReplayMessage, ReplayOverlay};
use osu_render::FontStore;
use osu_ui::*;
use std::sync::Arc;

/// One marker subtree row: relative path suffix, type, and the size / colour / position as f32 bit patterns.
type Row = (String, String, Vec<u32>, Option<Vec<u32>>, Vec<u32>);

fn bits(v: &serde_json::Value) -> Vec<u32> {
    v.as_array().map(|a| a.iter().map(|x| (x.as_f64().expect("number") as f32).to_bits()).collect()).unwrap_or_default()
}

fn golden(file: &str) -> Option<Vec<serde_json::Value>> {
    let path = crate::common::root().join("reference/golden/replay-analysis").join(file);
    if !path.exists() {
        skipped!("{} is missing", path.display());
        return None;
    }
    let g: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).expect("golden")).expect("golden json");
    Some(g["snapshots"].as_array().expect("snapshots").clone())
}

/// The golden snapshot's `ReplayAnalysisOverlay` subtree (relative suffixes from its path head).
fn golden_rows(snap: &serde_json::Value, marker: &str) -> Vec<Row> {
    let nodes = snap["nodes"].as_array().expect("nodes");
    let head = nodes.iter().find(|n| n["type"] == "ReplayAnalysisOverlay").expect("overlay")["path"].as_str().expect("path").to_string();
    rows(nodes, &head, marker)
}

/// Ours under the overlay root (relative suffixes from the dump root `0`).
fn our_rows(tree: &Tree, ov: &ReplayAnalysisOverlay, marker: &str) -> Vec<Row> {
    let nodes = crate::common::present_nodes(tree, ov.root);
    rows(&nodes, "0", marker)
}

fn rows(nodes: &[serde_json::Value], head: &str, marker: &str) -> Vec<Row> {
    let mut out = Vec::new();
    let mut current: Option<String> = None;
    for n in nodes {
        let path = n["path"].as_str().expect("path");
        let suffix = if path == head { String::new() } else { path.strip_prefix(&format!("{head}.")).unwrap_or(path).to_string() };
        let typ = n["type"].as_str().expect("type");
        if typ == marker {
            current = Some(suffix.clone());
        }
        let inside = current.as_ref().is_some_and(|c| suffix == *c || suffix.starts_with(&format!("{c}.")));
        if !inside {
            current = None;
            continue;
        }
        out.push((suffix, typ.to_string(), bits(&n["size"]), n.get("colour").map(bits), bits(&n["position"])));
    }
    out
}

fn autoplay_frames() -> Option<Vec<ReplayFrame>> {
    let path = crate::common::root().join("reference/golden/linear.NM.autoplay.json");
    if !path.exists() {
        skipped!("{} is missing", path.display());
        return None;
    }
    let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).expect("autoplay")).expect("json");
    let frames = doc["frames"].as_array().expect("frames");
    Some(
        frames
            .iter()
            .map(|f| ReplayFrame { time: f["time"].as_f64().expect("time"), x: f["x"].as_f64().expect("x") as f32, y: f["y"].as_f64().expect("y") as f32, left: f["left"].as_bool().expect("left"), right: f["right"].as_bool().expect("right") })
            .collect(),
    )
}

/// Ours at gameplay time `t` in a 512x384 playfield tree (the oracle's playfield coordinates).
fn build_at(frames: Vec<ReplayFrame>, t: f64) -> (Tree, ReplayAnalysisOverlay) {
    build_at_with_length(frames, t, DISPLAY_LENGTH_DEFAULT)
}

/// As [`build_at`], with the display length set before the overlay is built
/// (`OsuRulesetSetting.ReplayAnalysisDisplayLength` in lazer: entries live `[time, time+length)`).
fn build_at_with_length(frames: Vec<ReplayFrame>, t: f64, length: f64) -> (Tree, ReplayAnalysisOverlay) {
    let mut tree = Tree::new();
    let root = tree.root();
    tree.set_size(root, v2(512.0, 384.0));
    let bind = AnalysisBindables::new();
    bind.click_markers.set_silent(true);
    bind.frame_markers.set_silent(true);
    bind.cursor_path.set_silent(true);
    bind.display_length.set_silent(length);
    let mut ov = ReplayAnalysisOverlay::new(&mut tree, root, frames, bind, 1_000_000);
    ov.update(&mut tree, t);
    tree.update();
    (tree, ov)
}

/// Click markers: the rising-edge markers alive at the snapshot times, with their centre dot, ring and pressed-side arc.
#[test]
fn click_markers_match_the_oracle() {
    let (Some(snaps), Some(frames)) = (golden("on.json"), autoplay_frames()) else { return };
    for (snap, t) in snaps.iter().zip([5744.0, 9744.0]) {
        let (tree, ov) = build_at(frames.clone(), t);
        assert_eq!(our_rows(&tree, &ov, "ClickMarker"), golden_rows(snap, "ClickMarker"), "click markers at gameplay {t}");
    }
}

/// Frame markers: one per recorded frame alive at the snapshot times (pressed frames bigger and grey with a yellow arc).
#[test]
fn frame_markers_match_the_oracle() {
    let (Some(snaps), Some(frames)) = (golden("on.json"), autoplay_frames()) else { return };
    for (snap, t) in snaps.iter().zip([5744.0, 9744.0]) {
        let (tree, ov) = build_at(frames.clone(), t);
        assert_eq!(our_rows(&tree, &ov, "FrameMarker"), golden_rows(snap, "FrameMarker"), "frame markers at gameplay {t}");
    }
}

/// The cursor path: the alive frames' positions in time order, radius 1, Pink2.
#[test]
fn cursor_path_matches_the_oracle() {
    let (Some(snaps), Some(frames)) = (golden("on.json"), autoplay_frames()) else { return };
    for (snap, t) in snaps.iter().zip([5744.0, 9744.0]) {
        let (tree, ov) = build_at(frames.clone(), t);
        let nodes = crate::common::present_nodes(&tree, ov.root);
        let ours = nodes.iter().find(|n| n["type"] == "CursorPathContainer").expect("our path");
        let theirs = snap["nodes"].as_array().expect("nodes").iter().find(|n| n["type"] == "CursorPathContainer").expect("oracle path");
        assert_eq!(bits(&ours["path_vertices"]), bits(&theirs["path_vertices"]), "path vertices at gameplay {t}");
        assert_eq!(bits(&ours["colour"]), bits(&theirs["colour"]), "path colour at gameplay {t}");
        assert_eq!(ours["path_radius"], theirs["path_radius"], "path radius at gameplay {t}");
        assert_eq!(ours["type"], theirs["type"]);
    }
}

/// The analysis overlay itself: container order (path, clicks, frames) and the pools first in each marker container.
#[test]
fn overlay_containers_match_the_oracle() {
    let (Some(snaps), Some(frames)) = (golden("on.json"), autoplay_frames()) else { return };
    for (snap, t) in snaps.iter().zip([5744.0, 9744.0]) {
        let (tree, ov) = build_at(frames.clone(), t);
        let nodes = crate::common::present_nodes(&tree, ov.root);
        let ours: Vec<&str> = nodes.iter().filter(|n| n["path"].as_str().expect("path").matches('.').count() <= 1).map(|n| n["type"].as_str().expect("type")).collect();
        let theirs: Vec<&str> = {
            let all = snap["nodes"].as_array().expect("nodes");
            let head = all.iter().find(|n| n["type"] == "ReplayAnalysisOverlay").expect("overlay")["path"].as_str().expect("path");
            all.iter()
                .filter(|n| {
                    let p = n["path"].as_str().expect("path");
                    (p == head || p.starts_with(&format!("{head}."))) && p.matches('.').count() - head.matches('.').count() <= 1
                })
                .map(|n| n["type"].as_str().expect("type"))
                .collect()
        };
        assert_eq!(ours, theirs, "container order at gameplay {t}");
    }
}

/// The drawer's "Analysis Settings" group: its title, the four check boxes and the display-length slider, in lazer's order.
#[test]
fn analysis_settings_group_matches_the_oracle() {
    let Some(snaps) = golden("on.json") else { return };
    let mut tree = Tree::new();
    let mut input = InputManager::new();
    let root = tree.root();
    tree.set_size(root, v2(1366.0, 768.0));
    let msg = ReplayMessage { username: "autoplay".into(), title: "Artist - Title [Insane]".into(), date: played_on_text(2026, 12, 4, 12, 0, false) };
    let mut ov = ReplayOverlay::new(&mut tree, &mut input, root, &ReplayGlyphs::default(), &msg, true);
    // the capture's config: click, frame and path markers on, hide off, length 800
    ov.sync_analysis(true, true, true, false, DISPLAY_LENGTH_DEFAULT);
    for i in 0..60 {
        let t = i as f64 * 16.0;
        tree.set_clock_time(ClockId(0), t);
        input.update(&mut tree, t, &[]);
        ov.update(&mut tree, &input, t, Some(60.0));
        tree.update();
        ov.update_after_children(&mut tree);
        tree.update();
    }
    let ours = crate::common::present_nodes(&tree, ov.settings.analysis.group.root);
    let snap = &snaps[0];
    let all = snap["nodes"].as_array().expect("nodes");
    let head = all.iter().find(|n| n["type"] == "ReplayAnalysisSettings").expect("group")["path"].as_str().expect("path").to_string();
    let under = |p: &str| p == head || p.starts_with(&format!("{head}."));
    let theirs_texts: Vec<&str> = all.iter().filter(|n| under(n["path"].as_str().expect("path"))).filter_map(|n| n.get("text").and_then(|t| t.as_str())).collect();
    let our_texts: Vec<&str> = ours.iter().filter_map(|n| n.get("text").and_then(|t| t.as_str())).collect();
    assert_eq!(our_texts, theirs_texts, "the group's texts");
    fn items(nodes: &[serde_json::Value]) -> Vec<&str> {
        nodes.iter().filter(|n| matches!(n["type"].as_str().unwrap_or(""), "PlayerCheckbox" | "PlayerSliderBar")).map(|n| n["type"].as_str().expect("type")).collect()
    }
    let theirs_nodes: Vec<serde_json::Value> = all.iter().filter(|n| under(n["path"].as_str().expect("path"))).cloned().collect();
    let theirs_items = items(&theirs_nodes);
    assert_eq!(items(&ours), theirs_items, "the group's controls in order");
    assert_eq!(theirs_items, vec!["PlayerCheckbox", "PlayerCheckbox", "PlayerCheckbox", "PlayerCheckbox", "PlayerSliderBar"]);
}

/// Hide gameplay cursor: with `ReplayCursorHideEnabled` on, lazer's cursor subtree is not present at all; ours fades the whole container.
#[test]
fn hide_gameplay_cursor_matches_the_oracle() {
    let (Some(on), Some(hide)) = (golden("on.json"), golden("hide-cursor.json")) else { return };
    let cursor_types = ["OsuCursorContainer", "OsuCursor", "ArgonCursor", "ArgonCursorTrail"];
    for snap in &on {
        let nodes = snap["nodes"].as_array().expect("nodes");
        for ty in cursor_types {
            assert!(nodes.iter().any(|n| n["type"] == ty), "oracle shows {ty} with the setting off");
        }
    }
    for snap in &hide {
        let nodes = snap["nodes"].as_array().expect("nodes");
        for ty in cursor_types {
            assert!(!nodes.iter().any(|n| n["type"] == ty), "oracle hides {ty} with the setting on");
        }
    }
    // ours: the container the bindable fades (`Playfield.Cursor.FadeTo`) goes fully not-present
    let assets = crate::common::root().join(".assets/lazer");
    let mut fonts = FontStore::new(100.0);
    for w in ["Regular", "Light", "SemiBold", "Bold"] {
        if fonts.add_font_files(&assets, &format!("Fonts.Torus.Torus-{w}")).is_err() {
            skipped!(".assets/lazer has no fonts");
            return;
        }
    }
    let mut textures = TextureStore::new(&assets, "resources", 2.0);
    let Some(approach) = textures.get("Gameplay/osu/approachcircle") else {
        skipped!(".assets/lazer has no approach circle");
        return;
    };
    let fa = crate::common::root().join("reference/upstream/osu-framework/osu.Framework/Resources/Fonts/FontAwesome5");
    let Ok(pf_assets) = PlayfieldAssets::load(&mut textures, &fa) else {
        skipped!("no FontAwesome or repeat-edge-piece");
        return;
    };
    let map = std::fs::read(crate::common::root().join("reference/maps/linear.osu")).expect("reference map");
    let playable = Arc::new(osu_core::load_playable(&map, &osu_core::Mods::none()).expect("map"));
    let mut tree = Tree::new();
    tree.set_fonts(fonts);
    let root = tree.root();
    tree.set_size(root, v2(1920.0, 1080.0));
    let playfield = Playfield::new(&mut tree, root, ClockId(0), playable, osu_lazer::argon::ArgonSkin::new(approach), pf_assets, 0);
    let cursor_root = playfield.cursor_node();
    assert_eq!(tree.node(cursor_root).alpha, 1.0);
    playfield.set_cursor_faded(&mut tree, true);
    assert_eq!(tree.node(cursor_root).alpha, 0.0);
    assert!(crate::common::present_nodes(&tree, cursor_root).is_empty(), "the faded cursor subtree is not present");
    playfield.set_cursor_faded(&mut tree, false);
    assert_eq!(tree.node(cursor_root).alpha, 1.0);
}

/// Alive click/frame marker counts and rows, and the cursor path vertices, at `length` ms against `file`.
/// The rows are the sibling tests' exact f32-bit compare (suffix, type, size, colour, position), so the
/// counts (the marker rows in each vec) are compared as part of them, with the counts asserted first for a
/// readable failure. No tolerance, nothing masked, as in `click_markers_match_the_oracle` and siblings.
fn assert_length_matches_the_oracle(file: &str, length: f64) {
    let (Some(snaps), Some(frames)) = (golden(file), autoplay_frames()) else { return };
    for (snap, t) in snaps.iter().zip([5744.0, 9744.0]) {
        let (tree, ov) = build_at_with_length(frames.clone(), t, length);
        for marker in ["ClickMarker", "FrameMarker"] {
            let ours = our_rows(&tree, &ov, marker);
            let theirs = golden_rows(snap, marker);
            assert_eq!(
                ours.iter().filter(|r| r.1 == marker).count(),
                theirs.iter().filter(|r| r.1 == marker).count(),
                "alive {marker} count at gameplay {t} with display length {length}"
            );
            assert_eq!(ours, theirs, "{marker} rows at gameplay {t} with display length {length}");
        }
        let nodes = crate::common::present_nodes(&tree, ov.root);
        let ours = nodes.iter().find(|n| n["type"] == "CursorPathContainer").expect("our path");
        let theirs = snap["nodes"].as_array().expect("nodes").iter().find(|n| n["type"] == "CursorPathContainer").expect("oracle path");
        assert_eq!(bits(&ours["path_vertices"]), bits(&theirs["path_vertices"]), "path vertices at gameplay {t} with display length {length}");
        assert_eq!(bits(&ours["colour"]), bits(&theirs["colour"]), "path colour at gameplay {t} with display length {length}");
        assert_eq!(ours["path_radius"], theirs["path_radius"], "path radius at gameplay {t} with display length {length}");
        assert_eq!(ours["type"], theirs["type"]);
    }
}

/// Display length 400: markers live `[time, time+400)` (`AnalysisFrameEntry`: `LifetimeEnd = time + displayLength`),
/// so fewer are alive and the cursor path is shorter than at the default 800. The golden is the `on.json` capture
/// with `osu:ReplayAnalysisDisplayLength=400` (see the module doc).
#[test]
fn display_length_400_matches_the_oracle() {
    assert_length_matches_the_oracle("on-length-400.json", 400.0);
}
