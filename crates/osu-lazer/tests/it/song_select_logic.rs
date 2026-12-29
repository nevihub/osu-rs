//! Song select's carousel model against lazer's rules (`reference/upstream/osu/osu.Game/Screens/Select`): item order, expansion,
//! Y positions, keyboard traversal, search, and the virtualised range.

use osu_lazer::song_select::carousel::*;
use osu_lazer::song_select::criteria::*;
use osu_lazer::song_select::data::*;
use osu_lazer::song_select::synthetic::synthetic_library;
use osu_lazer::song_select::grouping::NO_GROUP;

fn set(id: u64, title: &str, artist: &str, creator: &str, diffs: &[(&str, f64)]) -> SetInfo {
    let mut s = SetInfo::new(id, title, artist, creator);
    for (n, stars) in diffs {
        s.push(DifficultyInfo { name: (*n).into(), star_rating: Some(*stars), ..DifficultyInfo::default() });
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

/// lazer: `BeatmapCarousel.NextRandom` with `RandomSelectAlgorithm.RandomPermutation` never repeats the current beatmap (with one beatmap there
/// is nothing to pick); `Random` picks any beatmap again.
#[test]
fn true_random_may_pick_the_beatmap_already_selected() {
    let mut c = carousel(vec![set(1, "only", "Zed", "bob", &[("Hard", 4.0)])]);
    c.set_current_beatmap(Some((0, 0)));
    c.update(4.0); // resolve CurrentSelectionItem
    c.take_events();
    assert!(!c.next_random(), "never repeat: nothing else to pick");
    assert!(!c.take_events().iter().any(|e| matches!(e, Event::RequestSelection(..))));
    c.true_random = true;
    assert!(c.next_random(), "true random picks the same beatmap again");
    assert!(c.take_events().iter().any(|e| matches!(e, Event::RequestSelection(0, 0, _))));
}

/// lazer: BeatmapCarousel.NextRandom: the spin sample plays only when a beatmap was selected before the pick.
#[test]
fn random_spin_stays_silent_without_a_prior_selection() {
    let sets = || vec![set(1, "a", "Zed", "bob", &[("Hard", 4.0)]), set(2, "b", "Zed", "bob", &[("Hard", 4.0)])];
    let spins = |c: &mut Carousel| c.take_events().iter().filter(|e| matches!(e, Event::Sound(Sound::RandomSpin(_) | Sound::RandomSelect))).count();
    let mut c = carousel(sets());
    c.take_events();
    assert!(c.next_random());
    assert_eq!(spins(&mut c), 0);
    let mut c = carousel(sets());
    c.set_current_beatmap(Some((0, 0)));
    c.update(4.0);
    c.take_events();
    assert!(c.next_random());
    assert_eq!(spins(&mut c), 2, "spin then select-random");
}

fn titles(c: &Carousel) -> Vec<String> {
    c.items.iter().filter_map(|i| if let Model::Set(s, _) = i.model { Some(c.sets[s as usize].title.to_string()) } else { None }).collect()
}

#[test]
fn title_sort_puts_lowercase_first_on_equal_titles_and_difficulties_by_stars() {
    let mut c = carousel(sample());
    // "alpha" < "Alpha" (case tiebreak: lowercase first), then beta, Gamma
    assert_eq!(titles(&c), ["alpha", "Alpha", "beta", "Gamma"]);
    assert_eq!(c.matched_beatmaps, 7);
    // beta's difficulties: Easy (1.5), Hard (4.0), Insane (5.5)
    c.set_current_beatmap(Some((0, 1)));
    let beta = c.items.iter().position(|i| i.model == Model::Set(0, NO_GROUP)).unwrap();
    let order: Vec<u16> = c.items[beta + 1..beta + 4].iter().map(|i| if let Model::Beatmap(_, d, _) = i.model { d } else { 99 }).collect();
    assert_eq!(order, [1, 0, 2]);
}

#[test]
fn only_the_selected_set_shows_its_difficulties() {
    let mut c = carousel(sample());
    assert!(c.items.iter().all(|i| matches!(i.model, Model::Set(..))));
    c.set_current_beatmap(Some((0, 1)));
    c.update(16.0);
    let beta = c.items.iter().position(|i| i.model == Model::Set(0, NO_GROUP)).unwrap();
    assert!(c.items[beta].expanded);
    assert_eq!(c.items.len(), 4 + 3);
    // spacing: an expanded set has room above it; a set after beatmaps gets 2x; beatmaps 1x; collapsed sets overlap by 1x
    let y = |i: usize| c.items[i].y;
    assert_eq!(y(beta + 1) - y(beta), (SET_HEIGHT + SPACING) as f64);
    assert_eq!(y(beta + 2) - y(beta + 1), (BEATMAP_HEIGHT + SPACING) as f64);
    assert_eq!(y(beta + 4) - y(beta + 3), (BEATMAP_HEIGHT + SPACING * 2.0) as f64);
    let alpha = c.items.iter().position(|i| i.model == Model::Set(1, NO_GROUP)).unwrap();
    assert_eq!(y(beta) - y(alpha), (SET_HEIGHT + SPACING * 2.0) as f64, "the expanded set has room above it");
    assert_eq!(y(alpha) - y(0), (SET_HEIGHT - SPACING) as f64, "collapsed sets overlap");
    // another set takes over
    c.set_current_beatmap(Some((3, 0)));
    c.update(16.0);
    assert_eq!(c.items.len(), 4 + 1);
    assert!(!c.items.iter().any(|i| matches!(i.model, Model::Beatmap(0, _, _))));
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
    assert!(ev.contains(&Event::RequestSelection(0, 1, NO_GROUP)), "{ev:?}");
    c.apply_request_selection(0, 1, NO_GROUP);
    c.update(16.0);
    // Down: next difficulty of beta is activated
    c.on_action(Action::SelectNext);
    assert!(c.take_events().contains(&Event::RequestSelection(0, 0, NO_GROUP)));
    c.apply_request_selection(0, 0, NO_GROUP);
    c.update(16.0);
    // Left goes back to the previous set (not the expanded one): Alpha, first difficulty
    c.on_action(Action::ActivatePreviousSet);
    assert!(c.take_events().contains(&Event::RequestSelection(1, 0, NO_GROUP)));
    // Enter on the selected beatmap presents it
    c.apply_request_selection(1, 0, NO_GROUP);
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

/// lazer: `BeatmapCarouselFilterMatching` (a plain term is looked up in the metadata's author, artist, title, source and tags; `UserTags`
/// have their own `tag=` filter): the library's tags, source and user tags reach the search.
#[test]
fn search_matches_the_tags_the_source_and_the_user_tags() {
    let mut sets = sample();
    sets[0].tags = "vocaloid jpop".into();
    sets[1].song_source = "Rhythm Game Two".into();
    sets[2].user_tags = vec!["speed".into(), "farm".into()];
    let mut c = carousel(sets);
    let mut f = |text: &str| {
        let mut cr = FilterCriteria::new();
        cr.apply_queries(text);
        c.filter(cr);
        titles(&c)
    };
    assert_eq!(f("vocaloid"), ["beta"]);
    assert_eq!(f("JPOP"), ["beta"], "ignoring case");
    assert_eq!(f("rhythm two"), ["Alpha"], "every word, in the source");
    assert_eq!(f("source=\"rhythm game\""), ["Alpha"]);
    assert_eq!(f("tag=speed"), ["alpha"], "a user tag");
    assert!(f("tag=vocaloid").is_empty(), "the mapper's tags are not user tags");
    assert!(f("speed").is_empty(), "a plain term does not look in the user tags");
}

#[test]
fn a_single_matching_set_selects_its_first_difficulty() {
    let mut c = carousel(sample());
    c.take_events();
    let mut cr = FilterCriteria::new();
    cr.apply_queries("Wu");
    c.filter(cr);
    let ev = c.take_events();
    assert!(ev.contains(&Event::RequestSelection(3, 0, NO_GROUP)), "{ev:?}");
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

/// The view's displayed items for a range are its visible items in order, found without scanning the
/// range: in grouped mode a range spans the invisible set items of collapsed groups (thousands here),
/// which the old `(a..=b).filter(visible)` walked on every range change while scrolling.
#[test]
fn visible_in_range_matches_the_brute_force_filter_in_grouped_mode() {
    let mut c = carousel(synthetic_library(20_000, 4));
    let mut cr = FilterCriteria::new();
    cr.group = GroupMode::Artist;
    c.filter(cr);
    c.update(16.0);
    assert!(c.items.iter().any(|i| !i.visible), "collapsed groups' set items are invisible");
    for target in [0.0, 300.0, 600.0, 1000.0, 100_000.0] {
        c.scroll.current = target;
        c.scroll.target = target;
        let (a, b) = c.display_range().unwrap();
        let brute: Vec<usize> = (a..=b).filter(|&i| c.items[i].visible).collect();
        let fast: Vec<usize> = c.visible_in_range(a, b).iter().map(|&i| i as usize).collect();
        assert_eq!(fast, brute, "scroll {target}: range {a}..{b}");
    }
    // back at the top the range really is library-sized (collapsed groups between the headers on show)
    c.scroll.current = 0.0;
    c.scroll.target = 0.0;
    let (a, b) = c.display_range().unwrap();
    assert!(b - a > 1_000, "range {a}..{b} spans collapsed groups");
    assert!(c.visible_in_range(a, b).len() < 30, "only the headers on show are visible");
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
    let stars: Vec<f64> = c.items.iter().map(|i| if let Model::Beatmap(s, d, _) = i.model { c.stars_of(s)[d as usize] } else { f64::NAN }).collect();
    assert!(stars.windows(2).all(|w| w[0] <= w[1]), "{stars:?}");
}

// ---- grouping (BeatmapCarouselFilterGrouping) ----

fn grouped(c: &mut Carousel, mode: GroupMode) {
    let mut cr = FilterCriteria::new();
    cr.group = mode;
    c.filter(cr);
    c.take_events();
    c.update(16.0);
}

/// `(title, nested, expanded)` of the group items.
fn group_headers(c: &Carousel) -> Vec<(String, u32, bool)> {
    c.items.iter().filter_map(|i| if let Model::Group(g) = i.model { Some((c.group_def(g).title.clone(), i.nested, i.expanded)) } else { None }).collect()
}

#[test]
fn artist_groups_are_ordered_by_letter_and_start_collapsed() {
    let mut c = carousel(sample());
    grouped(&mut c, GroupMode::Artist);
    // artists Zed, Yan, Xi, Wu: groups W, X, Y, Z in order; all collapsed, one set each
    assert_eq!(group_headers(&c), [("W".into(), 1, false), ("X".into(), 1, false), ("Y".into(), 1, false), ("Z".into(), 1, false)]);
    // the set items of collapsed groups exist but are hidden
    assert_eq!(c.items.len(), 8);
    assert!(c.items.iter().all(|i| matches!(i.model, Model::Group(_)) || !i.visible));
    assert_eq!(c.matched_beatmaps, 7);
    assert!(c.grouped());
}

#[test]
fn selecting_a_beatmap_expands_its_group_and_set_and_activating_a_group_toggles_it() {
    let mut c = carousel(sample());
    grouped(&mut c, GroupMode::Artist);
    // beta (set 0) is by Zed
    c.set_current_beatmap(Some((0, 1)));
    c.update(16.0);
    let g = c.current_group().unwrap();
    assert_eq!(c.group_def(g).title, "Z");
    assert_eq!(group_headers(&c).iter().filter(|h| h.2).count(), 1);
    // Z group: 4 headers, beta set (expanded) and its three difficulties are visible; the other groups' sets are hidden
    assert_eq!(c.visible_items().count(), 4 + 1 + 3);
    // activating the expanded group's header collapses it
    let gi = c.item_of(Model::Group(g)).unwrap();
    c.activate(gi);
    c.update(16.0);
    assert!(c.visible_items().all(|(_, i)| matches!(i.model, Model::Group(_))));
    assert!(c.take_events().contains(&Event::Sound(Sound::ToggleGroup)));
    // and activating it again expands it and asks to select the selection again, so the keyboard moves to it
    let gi = c.item_of(Model::Group(g)).unwrap();
    c.activate(gi);
    let ev = c.take_events();
    assert!(ev.contains(&Event::RequestSelection(0, 1, g)), "{ev:?}");
    c.update(16.0);
    assert_eq!(c.visible_items().count(), 4 + 1 + 3);
}

#[test]
fn group_traversal_and_toggle_current_group() {
    let mut c = carousel(sample());
    grouped(&mut c, GroupMode::Artist);
    c.set_current_beatmap(Some((3, 0))); // Gamma, by Wu: group W
    c.update(16.0);
    // ExpandNextGroup activates the next group header that is not expanded: X
    c.on_action(Action::ExpandNextGroup);
    c.update(16.0);
    let expanded: Vec<String> = group_headers(&c).into_iter().filter(|h| h.2).map(|h| h.0).collect();
    assert_eq!(expanded, ["X"]);
    // ToggleCurrentGroup from the keyboard selection (now the group header) collapses it again
    c.on_action(Action::ToggleCurrentGroup);
    c.update(16.0);
    assert!(group_headers(&c).iter().all(|h| !h.2));
}

#[test]
fn difficulty_groups_split_the_sets_into_single_beatmaps() {
    let mut c = carousel(sample());
    grouped(&mut c, GroupMode::Difficulty);
    // stars truncated: 1 (1.5), 2 (2.0), 3 (3.0 x2), 4 (4.0, 4.2), 5 (5.5)
    let titles: Vec<String> = group_headers(&c).into_iter().map(|h| h.0).collect();
    assert_eq!(titles, ["1 star", "2 stars", "3 stars", "4 stars", "5 stars"]);
    assert!(!c.beatmaps_grouped_together());
    let counts: Vec<u32> = group_headers(&c).into_iter().map(|h| h.1).collect();
    assert_eq!(counts, [1, 1, 2, 2, 1]);
}

#[test]
fn a_set_can_be_in_several_groups() {
    // BPM groups: one set with difficulties at 100 and 200 BPM is in two groups (the sets are grouped together)
    let mut a = set(1, "alpha", "A", "m", &[("Easy", 1.0), ("Hard", 3.0)]);
    std::sync::Arc::make_mut(&mut a.difficulties)[0].bpm = 100.0;
    std::sync::Arc::make_mut(&mut a.difficulties)[1].bpm = 200.0;
    let mut b = set(2, "beta", "B", "m", &[("Only", 2.0)]);
    std::sync::Arc::make_mut(&mut b.difficulties)[0].bpm = 100.0;
    let mut c = carousel(vec![a, b]);
    grouped(&mut c, GroupMode::Bpm);
    let titles: Vec<String> = group_headers(&c).into_iter().map(|h| h.0).collect();
    assert_eq!(titles, ["100 - 110 BPM", "200 - 210 BPM"]);
    // both sets are under 110 BPM, only set 0 under 210
    let counts: Vec<u32> = group_headers(&c).into_iter().map(|h| h.1).collect();
    assert_eq!(counts, [2, 1]);
    assert_eq!(c.matched_beatmaps, 3);
    // the selection of the beatmap in the second group keeps that group
    c.set_current_beatmap(Some((0, 1)));
    c.update(16.0);
    assert_eq!(c.group_def(c.current_group().unwrap()).title, "200 - 210 BPM");
    grouped(&mut c, GroupMode::Bpm);
    assert_eq!(c.group_def(c.current_group().unwrap()).title, "200 - 210 BPM");
}

#[test]
fn switching_to_no_group_moves_the_selection_to_the_ungrouped_beatmap() {
    let mut c = carousel(sample());
    grouped(&mut c, GroupMode::Title);
    c.set_current_beatmap(Some((3, 0)));
    c.update(16.0);
    assert_ne!(c.current_group(), Some(NO_GROUP));
    grouped(&mut c, GroupMode::None);
    assert_eq!(c.current_group(), Some(NO_GROUP));
    assert!(!c.grouped());
    assert!(c.items.iter().any(|i| i.model == Model::Beatmap(3, 0, NO_GROUP)));
}

#[test]
fn every_group_mode_builds_without_stopping() {
    let sets = synthetic_library(300, 4);
    let mut c = carousel(sets);
    for mode in [
        GroupMode::None, GroupMode::Artist, GroupMode::Author, GroupMode::Bpm, GroupMode::Collections, GroupMode::DateAdded, GroupMode::DateRanked,
        GroupMode::Difficulty, GroupMode::Favourites, GroupMode::LastPlayed, GroupMode::Length, GroupMode::MyMaps, GroupMode::RankAchieved,
        GroupMode::RankedStatus, GroupMode::Source, GroupMode::Title, GroupMode::Variant,
    ] {
        c.now_ms = Some(1_700_000_000_000);
        grouped(&mut c, mode);
        assert!(c.matched_beatmaps <= 1200, "{mode:?}");
        c.set_current_beatmap(Some((5, 0)));
        c.update(16.0);
        c.on_action(Action::SelectNext);
        c.on_action(Action::ExpandNextGroup);
        c.on_action(Action::ToggleCurrentGroup);
        c.take_events();
    }
}
