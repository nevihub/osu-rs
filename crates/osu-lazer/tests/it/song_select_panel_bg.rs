//! Song select panel background pictures (`PanelSetBackground`) against lazer's own captures with a real picture file:
//! `reference/golden/ui/panel-bg/set.json` and `standalone.json` (two fresh runs byte-identical, trees and PNGs;
//! `ui_compare.py dirs` PASS), made by
//!
//! ```sh
//! ORACLE_PANEL_BG=<repo>/reference/test-sets/panel-bg/panel-bg.png
//! ui-tree song-select --map reference/test-sets/panel-bg/normal.osu --times 0,20,40,60,80,100,120,160,200,300,400,500,600,1000 --pixels -o set.json
//! ui-tree song-select --map reference/maps/snd_vol.osu --import-maps "reference/test-sets/panel-bg/normal.osu+reference/test-sets/panel-bg/hard.osu" \
//!   --setting SongSelectSortingMode=Difficulty --times 0,20,40,60,80,100,120,160,200,300,400,500,600,1000 --pixels -o standalone.json
//! ```
//!
//! (the oracle built from `tools/lazer-oracle`; the test set is in `reference/test-sets/panel-bg/`: two copies of
//! `linear.osu` naming the generated gradient `panel-bg.png`, plus a no-picture set (`snd_vol`) for the standalone run).
//! Times cover before the 50 ms assignment, the centre-out load delay, the 400 ms fade-in and settled, for a set panel
//! and for standalone (difficulty-sorted) panels.
//!
//! This test replays the slice on the same sets, hands each requested picture the band-cropped test-set texture (the
//! centre crop of `BeatmapPanelBackgroundTextureLoaderStore.limitTextureUploadSize`, a texture made in code: name "",
//! scale_adjust 1), and compares every `PanelBeatmapBackground` sprite with the golden's: presence at each time, alpha
//! over time, and at the settled frame depth, anchor, origin, fill mode, relative size axes, texture, texture rect,
//! draw size and quad.
//!
//! Proven by these captures (a fix was needed): two standalone panels of one set share a picture file but each loads it
//! at its own centre-out trigger, so they fade in 16 ms apart (56 ms and 72 ms); a finished picture therefore reaches
//! only the panels that asked for it (`view.rs` `set_panel_picture`, was: every panel holding the key).
//!
//! lazer: osu.Game/Screens/Select/PanelSetBackground.cs (`Beatmap`, `loadContentIfRequired`, `PanelBeatmapBackground`),
//! PanelBeatmapSet.cs / PanelBeatmapStandalone.cs `PrepareForUse` (50 ms), BeatmapPanelBackgroundTextureLoaderStore.cs.

use crate::common::root;
use osu_lazer::song_select::criteria::SortMode;
use osu_lazer::song_select::data::{DifficultyInfo, SetInfo};
use osu_lazer::song_select::slice::{SliceConfig, SongSelectSlice};
use osu_ui::*;
use serde_json::Value;
use std::collections::BTreeMap;

const TIMES: [f64; 14] = [0.0, 20.0, 40.0, 60.0, 80.0, 100.0, 120.0, 160.0, 200.0, 300.0, 400.0, 500.0, 600.0, 1000.0];

fn diff(name: &str, stars: f64, bg: &str, online: i32) -> DifficultyInfo {
    DifficultyInfo { name: name.into(), star_rating: Some(stars), length_ms: 93_000.0, bpm: 152.0, background_file: bg.into(), rare: Some(Box::new(osu_core::Rare { online_id: online, ..Default::default() })), ..DifficultyInfo::default() }
}

fn panel_bg_set(two: bool) -> SetInfo {
    let mut s = SetInfo::new(2, "Panel Bg Test", "Oracle Artist", "osu-rs");
    s.online_id = Some(999001);
    s.difficulties = vec![diff("Normal", 3.40, "panel-bg.png", 999001)].into();
    if two {
        s.push(diff("Hard", 3.53, "panel-bg.png", 999002));
    }
    s
}

fn snd_vol_set() -> SetInfo {
    let mut s = SetInfo::new(1, "bruh bruh bruh", "bruh", "mrekk");
    s.online_id = Some(1228843);
    s.difficulties = vec![DifficultyInfo { name: "pewdekz' EARPHONE WARNING (IM NOT JOKING)".into(), star_rating: Some(0.80), length_ms: 1_000.0, bpm: 10_000.0, rare: Some(Box::new(osu_core::Rare { online_id: 2556517, ..Default::default() })), ..DifficultyInfo::default() }].into();
    s
}

/// The picture as lazer's panel texture store serves it: the centre band (`ceil(width / (512/80))` tall), made in code.
fn panel_texture(root: &std::path::Path) -> Texture {
    let img = image::open(root.join("reference/test-sets/panel-bg/panel-bg.png")).expect("test-set picture").to_rgba8();
    let (w, h) = (img.width(), img.height());
    let usable = ((w as f64 / (512.0 / 80.0)).ceil() as u32).min(h);
    let y = (h - usable) / 2;
    let crop = image::imageops::crop_imm(&img, 0, y, w, usable).to_image();
    Texture::from_rgba("", "", crop.as_raw().clone(), w, usable, 1.0).expect("panel texture")
}

/// Runs the slice on these sets to t=1000, delivering each requested picture in the step its load was handed out.
fn run(standalone: bool) -> Value {
    let root = root();
    let assets = root.join(".assets/lazer");
    let tex = panel_texture(&root);
    let sets = if standalone { vec![snd_vol_set(), panel_bg_set(true)] } else { vec![panel_bg_set(false)] };
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: TIMES.to_vec(), assets, sets, select: Some((0, 0)), script: Value::Null };
    let mut slice = SongSelectSlice::new(cfg);
    slice.screen.object_counts = Box::new(|_, _| (111, 133, 1));
    if standalone {
        // the oracle capture presets the saved sort (SongSelectSortingMode=Difficulty): the same starting point here
        slice.screen.filter.set_sort(&mut slice.tree, SortMode::Difficulty);
        let mut criteria = slice.screen.filter.create_criteria();
        criteria.sort = SortMode::Difficulty;
        slice.screen.model.filter(criteria);
    }
    slice.screen.set_global_beatmap(&mut slice.tree, Some((0, 0)));
    let mut t = 0.0;
    while t <= 1000.0 {
        slice.step(t);
        for key in slice.screen.view.take_panel_picture_requests() {
            assert!(slice.screen.view.set_panel_picture(&mut slice.tree, &key, tex.clone()), "a panel is waiting for {key:?} at t={t}");
        }
        t += 4.0;
    }
    slice.document(if standalone { "panel-bg-standalone" } else { "panel-bg-set" })
}

/// `(panel key, snapshot time) -> the sprite node`, keyed by the panel the sprite hangs under: the set panel, or the
/// standalone panel of the named difficulty (its name text is under the panel).
fn sprites(doc: &Value) -> BTreeMap<(String, i64), Value> {
    let mut out = BTreeMap::new();
    for snap in doc["snapshots"].as_array().expect("snapshots") {
        let t = snap["time"].as_f64().expect("time") as i64;
        let nodes = snap["nodes"].as_array().expect("nodes");
        let by_path: BTreeMap<&str, &Value> = nodes.iter().map(|n| (n["path"].as_str().expect("path"), n)).collect();
        for n in nodes.iter().filter(|n| n["type"] == "PanelBeatmapBackground") {
            let path = n["path"].as_str().expect("path");
            // the nearest ancestor panel (`PanelBeatmapSet` / `PanelBeatmapStandalone`)
            let mut panel: Option<(&str, &Value)> = None;
            let mut p = path;
            while let Some(i) = p.rfind('.') {
                p = &p[..i];
                if let Some(a) = by_path.get(p)
                    && matches!(a["type"].as_str(), Some("PanelBeatmapSet" | "PanelBeatmapStandalone"))
                {
                    panel = Some((p, a));
                    break;
                }
            }
            let (panel_path, panel_node) = panel.unwrap_or_else(|| panic!("sprite at {path} has no panel ancestor"));
            let key = match panel_node["type"].as_str().expect("panel type") {
                "PanelBeatmapSet" => "set".to_string(),
                _ => {
                    let name = nodes
                        .iter()
                        .find(|x| {
                            x["path"].as_str().is_some_and(|xp| xp.starts_with(&format!("{panel_path}.")))
                                && matches!(x["text"].as_str(), Some("Normal" | "Hard"))
                        })
                        .and_then(|x| x["text"].as_str().map(|s| s.to_string()))
                        .unwrap_or_else(|| panic!("standalone panel at {panel_path} names no Normal/Hard difficulty"));
                    format!("standalone:{name}")
                }
            };
            assert!(out.insert((key, t), n.clone()).is_none(), "two sprites for one panel at t={t}");
        }
    }
    out
}

fn check(name: &str, golden_file: &str, standalone: bool) {
    let root = root();
    let golden_path = root.join("reference/golden/ui/panel-bg").join(golden_file);
    if !root.join(".assets/lazer").exists() || !golden_path.exists() {
        skipped!("no .assets or {golden_file}");
        return;
    }
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).expect("golden")).expect("golden json");
    let ours = run(standalone);
    let want = sprites(&golden);
    let got = sprites(&ours);
    // presence at every time (before the assignment, during the delay, fading, settled) and the panel identity
    let keys: Vec<&(String, i64)> = want.keys().chain(got.keys()).collect();
    for key in &keys {
        let (panel, t) = *key;
        assert_eq!(want.contains_key(*key), got.contains_key(*key), "{name}: sprite of {panel} at t={t} present in golden={} ours={}", want.contains_key(*key), got.contains_key(*key));
    }
    assert!(!want.is_empty(), "{name}: the golden has panel pictures");
    // alpha over time (the contract's 1/255)
    let mut max_alpha_diff = 0.0f64;
    for (key, g) in &want {
        let o = &got[key];
        let d = (g["alpha"].as_f64().expect("alpha") - o["alpha"].as_f64().expect("alpha")).abs();
        max_alpha_diff = max_alpha_diff.max(d);
        assert!(d <= 1.0 / 255.0, "{name}: alpha of {key:?}: golden {} ours {} (max diff {max_alpha_diff})", g["alpha"], o["alpha"]);
    }
    // the settled frame's sprite fields
    for (key, g) in want.range((String::new(), 1000i64)..) {
        if key.1 != 1000 {
            continue;
        }
        let o = &got[key];
        for field in ["depth", "anchor", "origin", "fill_mode", "relative_size_axes", "texture", "z"] {
            assert_eq!(g[field], o[field], "{name}: {field} of {key:?} at t=1000");
        }
        for field in ["draw_size", "texture_rect", "quad"] {
            let (a, b) = (g[field].as_array().expect("array"), o[field].as_array().expect("array"));
            assert_eq!(a.len(), b.len(), "{name}: {field} of {key:?}");
            for (x, y) in a.iter().zip(b) {
                let d = (x.as_f64().expect("num") - y.as_f64().expect("num")).abs();
                assert!(d <= 0.5, "{name}: {field} of {key:?} at t=1000 differs by {d} (golden {a:?} ours {b:?})");
            }
        }
    }
    eprintln!("{name}: {} sprite-times compared, max alpha diff {max_alpha_diff:.6}", want.len());
}

#[test]
fn set_panel_picture_matches_the_oracle() {
    check("set", "set.json", false);
}

#[test]
fn standalone_panel_pictures_match_the_oracle() {
    check("standalone", "standalone.json", true);
}
