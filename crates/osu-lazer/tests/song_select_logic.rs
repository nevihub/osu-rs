//! Song select's carousel model against lazer's rules (`reference/upstream/osu/osu.Game/Screens/Select`): item order, expansion,
//! Y positions, keyboard traversal, search, and the virtualised range.

use osu_lazer::song_select::carousel::*;
use osu_lazer::song_select::criteria::*;
use osu_lazer::song_select::data::*;
use osu_lazer::song_select::synthetic::synthetic_library;

fn set(id: u64, title: &str, artist: &str, creator: &str, diffs: &[(&str, f64)]) -> SetInfo {
    let mut s = SetInfo::new(id, title, artist, creator);
    for (n, stars) in diffs {
        s.difficulties.push(DifficultyInfo { name: n.to_string(), star_rating: *stars, ..DifficultyInfo::default() });
    }
    s
}

fn sample() -> Vec<SetInfo> {
    vec![
        set(1, "beta", "Zed", "bob", &[("Hard", 4.0), ("Easy", 1.5), ("Insane", 5.5)]),
        set(2, "Alpha", "Yan", "amy", &[("Normal", 2.0)]),
        set(3, "alpha", "Xi", "cat", &[("Solo", 3.0), ("Duo", 3.0)]),
        set(4, "Gamma", "Wu", "bob", &[("Hard", 4.2)]),
    ]
}

fn carousel(sets: Vec<SetInfo>) -> Carousel {
    let mut c = Carousel::new(sets);
    c.set_geometry(800.0, 190.0, 60.0);
    c.filter(FilterCriteria::new());
    c.update(16.0);
    c
}

fn titles(c: &Carousel) -> Vec<String> {
    c.items.iter().filter_map(|i| if let Model::Set(s) = i.model { Some(c.sets[s as usize].title.clone()) } else { None }).collect()
}

#[test]
fn title_sort_puts_lowercase_first_on_equal_titles_and_difficulties_by_stars() {
    let mut c = carousel(sample());
    // "alpha" < "Alpha" (case tiebreak: lowercase first), then beta, Gamma
    assert_eq!(titles(&c), ["alpha", "Alpha", "beta", "Gamma"]);
    assert_eq!(c.matched_beatmaps, 7);
    // beta's difficulties: Easy (1.5), Hard (4.0), Insane (5.5)
    c.set_current_beatmap(Some((0, 1)));
    let beta = c.items.iter().position(|i| i.model == Model::Set(0)).unwrap();
    let order: Vec<u16> = c.items[beta + 1..beta + 4].iter().map(|i| if let Model::Beatmap(_, d) = i.model { d } else { 99 }).collect();
    assert_eq!(order, [1, 0, 2]);
}

#[test]
fn only_the_selected_set_shows_its_difficulties() {
    let mut c = carousel(sample());
    assert!(c.items.iter().all(|i| matches!(i.model, Model::Set(_))));
    c.set_current_beatmap(Some((0, 1)));
    c.update(16.0);
    let beta = c.items.iter().position(|i| i.model == Model::Set(0)).unwrap();
    assert!(c.items[beta].expanded);
    assert_eq!(c.items.len(), 4 + 3);
    // spacing: an expanded set has room above it; a set after beatmaps gets 2x; beatmaps 1x; collapsed sets overlap by 1x
    let y = |i: usize| c.items[i].y;
    assert_eq!(y(beta + 1) - y(beta), (SET_HEIGHT + SPACING) as f64);
    assert_eq!(y(beta + 2) - y(beta + 1), (BEATMAP_HEIGHT + SPACING) as f64);
    assert_eq!(y(beta + 4) - y(beta + 3), (BEATMAP_HEIGHT + SPACING * 2.0) as f64);
    let alpha = c.items.iter().position(|i| i.model == Model::Set(1)).unwrap();
    assert_eq!(y(beta) - y(alpha), (SET_HEIGHT + SPACING * 2.0) as f64, "the expanded set has room above it");
    assert_eq!(y(alpha) - y(0), (SET_HEIGHT - SPACING) as f64, "collapsed sets overlap");
    // another set takes over
    c.set_current_beatmap(Some((3, 0)));
    c.update(16.0);
    assert_eq!(c.items.len(), 4 + 1);
    assert!(!c.items.iter().any(|i| matches!(i.model, Model::Beatmap(0, _))));
}

#[test]
fn keyboard_down_activates_difficulties_and_right_steps_sets() {
    let mut c = carousel(sample());
    c.set_current_beatmap(Some((1, 0))); // Alpha
    c.update(16.0);
    c.take_events();
    // Right: next set (beta) is activated: its first difficulty is requested
    c.on_action(Action::ActivateNextSet);
    let ev = c.take_events();
    assert!(ev.contains(&Event::RequestSelection(0, 1)), "{ev:?}");
    c.apply_request_selection(0, 1);
    c.update(16.0);
    // Down: next difficulty of beta is activated
    c.on_action(Action::SelectNext);
    assert!(c.take_events().contains(&Event::RequestSelection(0, 0)));
    c.apply_request_selection(0, 0);
    c.update(16.0);
    // Left goes back to the previous set (not the expanded one): Alpha, first difficulty
    c.on_action(Action::ActivatePreviousSet);
    assert!(c.take_events().contains(&Event::RequestSelection(1, 0)));
    // Enter on the selected beatmap presents it
    c.apply_request_selection(1, 0);
    c.update(16.0);
    c.on_action(Action::Select);
    assert!(c.take_events().contains(&Event::RequestPresent(1, 0)));
}

#[test]
fn search_matches_difficulty_names_metadata_and_tags() {
    let mut c = carousel(sample());
    let mut f = |text: &str| {
        let mut cr = FilterCriteria::new();
        cr.apply_queries(text);
        c.filter(cr);
        (c.matched_beatmaps, titles(&c))
    };
    assert_eq!(f("bob"), (4, vec!["beta".into(), "Gamma".into()])); // creator
    assert_eq!(f("hard"), (2, vec!["beta".into(), "Gamma".into()])); // difficulty name
    assert_eq!(f("hard bob").0, 2);
    assert_eq!(f("[solo]"), (1, vec!["alpha".into()]));
    assert_eq!(f("stars>4.1").0, 2);
    assert_eq!(f("zzz").0, 0);
    assert_eq!(f("").0, 7);
}

#[test]
fn a_single_matching_set_selects_its_first_difficulty() {
    let mut c = carousel(sample());
    c.take_events();
    let mut cr = FilterCriteria::new();
    cr.apply_queries("Wu");
    c.filter(cr);
    let ev = c.take_events();
    assert!(ev.contains(&Event::RequestSelection(3, 0)), "{ev:?}");
}

#[test]
fn virtualised_range_is_small_for_a_long_list() {
    let mut c = carousel(synthetic_library(20_000, 4));
    c.set_current_beatmap(Some((10_000, 0)));
    c.update(16.0);
    assert_eq!(c.items.len(), 20_000 + 4, "20k set items and the selected set's four beatmaps (not 80k)");
    for _ in 0..200 {
        c.update(16.0);
    }
    let (a, b) = c.display_range().unwrap();
    assert!(b - a < 30, "{} drawables for {a}..{b}", b - a + 1);
    // the selected item is inside the range after the scroll settled
    let sel = c.current_selection_item().unwrap();
    assert!(a <= sel && sel <= b, "{a} {sel} {b}");
}

#[test]
fn difficulty_sort_lists_beatmaps_alone() {
    let mut c = Carousel::new(sample());
    c.set_geometry(800.0, 190.0, 60.0);
    let mut cr = FilterCriteria::new();
    cr.sort = SortMode::Difficulty;
    c.filter(cr);
    assert!(!c.beatmaps_grouped_together());
    assert_eq!(c.items.len(), 7);
    let stars: Vec<f64> = c.items.iter().map(|i| if let Model::Beatmap(s, d) = i.model { c.sets[s as usize].difficulties[d as usize].star_rating } else { f64::NAN }).collect();
    assert!(stars.windows(2).all(|w| w[0] <= w[1]), "{stars:?}");
}
