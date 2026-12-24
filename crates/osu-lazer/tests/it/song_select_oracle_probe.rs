//! Pure answers of lazer's song select code against the oracle's `song-select-probe` command
//! (`reference/golden/song-select-probe/probe.json`, two fresh runs byte-identical):
//! `Panel.PulsatingBox.getFlashInterval` by depth layer and time signature, the leaderboard
//! wedge's `personal_best_height`, `SongSelect.SELECTION_DEBOUNCE`, and the leaderboard scope
//! names in dropdown order (compared with the items our scope dropdown builds).

use crate::common::root;
use osu_lazer::song_select::data::{DifficultyInfo, OnlineStatus, SetInfo};
use osu_lazer::song_select::details::PERSONAL_BEST_HEIGHT;
use osu_lazer::song_select::panel::flash_interval;
use osu_lazer::song_select::screen::SELECTION_DEBOUNCE;
use osu_lazer::song_select::slice::{SliceConfig, SongSelectSlice};
use serde_json::Value;

fn probe() -> Option<Value> {
    let path = root().join("reference/golden/song-select-probe/probe.json");
    if !path.exists() {
        skipped!("{} is missing", path.display());
        return None;
    }
    Some(serde_json::from_str(&std::fs::read_to_string(path).expect("probe golden")).expect("probe json"))
}

#[test]
fn pulse_flash_intervals_match_lazers_get_flash_interval() {
    let Some(golden) = probe() else { return };
    let mut checked = 0;
    for p in golden["probes"].as_array().expect("probes") {
        if p["name"] != "pulse_flash_interval" {
            continue;
        }
        let (depth, beats) = (p["depth_layer"].as_i64().expect("depth") as i32, p["beats_per_bar"].as_i64().expect("beats") as i32);
        assert_eq!(flash_interval(depth, beats), p["interval"].as_i64().expect("interval"), "depth {depth}, {beats} beats per bar");
        checked += 1;
    }
    assert_eq!(checked, 50, "every probed depth layer and time signature");
}

/// The preview-music rest: the global beatmap (and with it the music) follows the carousel's
/// selection only after `SongSelect.SELECTION_DEBOUNCE` (twice as long while a key is held,
/// `screen.rs`); the constant is lazer's own answer here.
#[test]
fn selection_debounce_matches_lazer() {
    let Some(golden) = probe() else { return };
    let p = golden["probes"].as_array().expect("probes").iter().find(|p| p["name"] == "selection_debounce_ms").expect("debounce probe");
    assert_eq!(SELECTION_DEBOUNCE, p["value"].as_f64().expect("value"));
}

#[test]
fn personal_best_height_matches_lazer() {
    let Some(golden) = probe() else { return };
    let p = golden["probes"].as_array().expect("probes").iter().find(|p| p["name"] == "personal_best_height").expect("height probe");
    assert_eq!(PERSONAL_BEST_HEIGHT, p["value"].as_f64().expect("value") as f32);
}

/// The scope dropdown's items, in the order our tree builds them: the menu whose items end with
/// the last scope's text.
fn scope_items(doc: &Value) -> Vec<String> {
    let nodes = doc["snapshots"].as_array().expect("snapshots")[0]["nodes"].as_array().expect("nodes");
    let want: Vec<String> = nodes.iter().filter(|n| n["type"] == "ShearedMenuItem").filter_map(|item| {
        let path = item["path"].as_str().expect("path");
        nodes.iter().find(|n| n["path"].as_str().is_some_and(|q| q.starts_with(path)) && n["path"].as_str() != Some(path) && n["text"].is_string()).map(|n| n["text"].as_str().expect("text").to_string())
    }).collect();
    // the filter control's Sort and Group menus come first in the tree; the scope menu is the
    // last run of items that starts with the probe's first scope (checked by the caller)
    want
}

#[test]
fn leaderboard_scope_items_match_lazers_enum() {
    let Some(golden) = probe() else { return };
    let assets = root().join(".assets/lazer");
    if !assets.exists() {
        skipped!(".assets/lazer is missing");
        return;
    }
    let texts: Vec<String> = golden["probes"].as_array().expect("probes").iter().filter(|p| p["name"] == "leaderboard_scope").map(|p| p["text"].as_str().expect("text").to_string()).collect();
    assert_eq!(texts.len(), 5);

    let mut s = SetInfo::new(1, "Ichiban no Takaramono ~Yui final ver.~", "Girls Dead Monster STARRING LiSA", "Yumerios");
    s.status = OnlineStatus::None;
    s.difficulties = vec![DifficultyInfo { name: "kiai only".into(), star_rating: Some(3.0), circle_size: 3.8, approach_rate: 8.0, overall_difficulty: 6.5, drain_rate: 5.5, length_ms: 60_000.0, bpm: 120.0, ..Default::default() }].into();
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: vec![0.0], assets, sets: vec![s], select: Some((0, 0)), script: Value::Null };
    let mut slice = SongSelectSlice::new(cfg);
    slice.screen.set_global_beatmap(&mut slice.tree, Some((0, 0)));
    slice.run(0.0);
    let ours = slice.document("song-select-scope-items");
    let items = scope_items(&ours);
    let at = items.windows(texts.len()).position(|w| w == texts.as_slice()).unwrap_or_else(|| panic!("scope items {texts:?} not built, got {items:?}"));
    assert_eq!(at + texts.len(), items.len(), "the scope menu is the last menu of the tree");
}
