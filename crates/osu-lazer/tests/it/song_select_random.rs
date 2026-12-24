//! The actual carousel's requests against BeatmapCarousel.NextRandom and PreviousRandom.
//! The seed and input actions are shared. Every result is read from lazer's selection.
use crate::common::root;
use osu_lazer::song_select::carousel::{Carousel, Event};
use osu_lazer::song_select::criteria::{FilterCriteria, SortMode};
use osu_lazer::song_select::data::{DifficultyInfo, SetInfo};
use serde_json::Value;

#[test]
fn both_algorithms_and_rewind_pick_the_same_maps_as_lazer() {
    let path = root().join("reference/golden/song-select-probe/random-selection.json");
    if !path.exists() {
        skipped!("{} is missing", path.display());
        return;
    }
    let doc: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let cases = doc["cases"].as_array().unwrap();
    assert_eq!(cases.len(), 18);
    let mut checked = 0;
    for (index, case) in cases.iter().enumerate() {
        let grouped = case["grouped"].as_bool().unwrap();
        let mut sets = vec![];
        for (s, ids) in case["sets"].as_array().unwrap().iter().enumerate() {
            let title = if s == 0 { "First".to_string() } else { format!("Visible {s}") };
            let mut set = SetInfo::new(s as u64 + 1, &title, "Artist", "Mapper");
            for id in ids.as_array().unwrap() {
                let online_id = id.as_i64().unwrap() as i32;
                set.push(DifficultyInfo {
                    name: format!("Level {online_id}").into(),
                    star_rating: Some(f64::from(online_id)),
                    rare: Some(Box::new(osu_core::Rare { online_id, ..Default::default() })),
                    ..Default::default()
                });
            }
            sets.push(set);
        }
        let mut model = Carousel::with_seed(sets, case["seed"].as_i64().unwrap() as i32);
        let mut criteria = FilterCriteria::new();
        criteria.sort = if grouped { SortMode::Title } else { SortMode::Difficulty };
        model.filter(criteria.clone());
        assert_eq!(model.beatmaps_grouped_together(), grouped);
        model.set_current_beatmap(Some((0, 0)));
        assert_eq!(case["initial"], model.sets[0].difficulties[0].rare().online_id);
        model.take_events();

        let mut filtered = false;
        for (step, action) in case["actions"].as_array().unwrap().iter().enumerate() {
            if filtered != action["hide_first"].as_bool().unwrap() {
                filtered = !filtered;
                criteria.set_search_text(if filtered { "visible" } else { "" });
                model.filter(criteria.clone());
            }
            if action["layout"].as_bool().unwrap() {
                model.update(4.0);
            }
            assert_eq!(action["current_item"], model.current_selection_item().is_some(), "case {index} step {step}");
            model.true_random = match action["algorithm"].as_str().unwrap() {
                "Random" => true,
                "RandomPermutation" => false,
                other => panic!("unrecognised algorithm {other}"),
            };
            let ok = if action["previous"].as_bool().unwrap() { model.previous_random() } else { model.next_random() };
            assert_eq!(action["success"], ok, "case {index} step {step}");
            let mut requests = 0;
            for event in model.take_events() {
                if let Event::RequestSelection(s, d, group) = event {
                    model.apply_request_selection(s, d, group);
                    requests += 1;
                }
            }
            assert_eq!(requests, usize::from(ok), "case {index} step {step}");
            let (s, d) = model.current_beatmap().expect("current selection");
            let selected = model.sets[s as usize].difficulties[d as usize].rare().online_id;
            assert_eq!(action["selected"], selected, "case {index} step {step}");
            checked += 1;
        }
    }
    assert_eq!(checked, 236);
}
