//! "Show converted beatmaps" against lazer's own song-select matching: the oracle
//! (`lazer-oracle converted-filter`) runs the real `BeatmapCarouselFilterMatching.CheckCriteriaMatch` over the
//! maps in `reference/maps` (decoded by lazer, each osu!standard) plus one synthetic entry per other ruleset,
//! for every selected ruleset and both `AllowConvertedBeatmaps` values, and records the visible ids.
//! osu-rs's `check_criteria_match` must give the same visible set in every case, unmasked and exact.

use crate::common::{golden_json, root};
use osu_lazer::song_select::criteria::FilterCriteria;
use osu_lazer::song_select::data::{DifficultyInfo, SetInfo};
use osu_lazer::song_select::filter::{check_criteria_match, SearchIndex};

/// PROVEN: all 8 cases of `reference/golden/converted-filter/converted-filter.json` (two fresh oracle runs
/// byte-identical), including osu!standard selected where the setting changes nothing.
#[test]
fn converted_beatmaps_filter_matches_lazer() {
    let Some(g) = golden_json(&root().join("reference/golden/converted-filter/converted-filter.json")) else { return };
    let entries = g["entries"].as_array().expect("entries");

    // The file entries are exactly the maps in reference/maps, in the same sorted order.
    let mut files: Vec<String> = std::fs::read_dir(root().join("reference/maps"))
        .expect("reference/maps")
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".osu"))
        .collect();
    files.sort();
    let file_ids: Vec<&str> = entries.iter().filter(|e| e["kind"] == "file").map(|e| e["id"].as_str().unwrap()).collect();
    assert_eq!(file_ids, files.iter().map(String::as_str).collect::<Vec<_>>(), "the golden's file entries are reference/maps");

    let mut sets: Vec<SetInfo> = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        let mut s = SetInfo::new(i as u64 + 1, e["id"].as_str().unwrap(), "", "");
        s.push(DifficultyInfo {
            name: e["difficulty_name"].as_str().unwrap_or("").into(),
            md5: e["md5"].as_str().map(Into::into),
            rare: Some(Box::new(osu_core::Rare { ruleset: e["online_id"].as_i64().expect("online_id") as i32, ..Default::default() })),
            ..Default::default()
        });
        sets.push(s);
    }
    let index = SearchIndex::new(&sets);

    let cases = g["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), 8, "4 selected rulesets x allow on/off");
    for c in cases {
        let selected = c["selected_online_id"].as_i64().expect("selected_online_id") as i32;
        let allow = c["allow_converted_beatmaps"].as_bool().expect("allow_converted_beatmaps");
        let mut criteria = FilterCriteria::new();
        criteria.allow_converted_beatmaps = allow;
        let visible: Vec<String> = entries
            .iter()
            .enumerate()
            .filter(|(i, _)| check_criteria_match(&index, &sets, *i, 0, 0.0, &criteria, selected, false))
            .map(|(_, e)| e["id"].as_str().unwrap().to_string())
            .collect();
        let want: Vec<String> = c["visible"].as_array().expect("visible").iter().map(|v| v.as_str().unwrap().to_string()).collect();
        assert_eq!(visible, want, "selected ruleset {} allow {allow}", c["selected_ruleset"]);
    }
}
