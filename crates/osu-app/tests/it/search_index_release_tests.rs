//! The song list's search index around a play: gone while it runs, back with the menu, never missing for a search.
use super::tests::{fixture, menu_inputs, menu_on_song_select, play_ends, present_library, start_play};
use super::*;
use crate::app::PlayEnd;

fn has_index(menu: &MenuApp) -> bool {
    menu.lazer.as_ref().unwrap().host.screen.model.has_index()
}

fn found(menu: &mut MenuApp, query: &str) -> usize {
    let mut f = osu_lazer::song_select::criteria::FilterCriteria::new();
    f.apply_queries(query);
    let model = &mut menu.lazer.as_mut().unwrap().host.screen.model;
    model.filter(f);
    model.matched_beatmaps
}

#[test]
fn the_index_is_gone_for_a_play_and_back_with_the_menu() {
    let fx = fixture();
    crate::settings::update_live(|s| s.presentation = crate::settings::Presentation::Lazer);
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    assert!(has_index(&menu));

    // the loader and a play that never attached leave it alone
    let _ = start_play(&mut menu, &fx, false);
    let _ = menu.screens.play_failed("the attach failed");
    assert!(has_index(&menu));

    let launch = start_play(&mut menu, &fx, false);
    menu.release_search_index();
    menu.wake_search_index();
    assert!(!has_index(&menu), "a running play keeps it away");

    // Retry goes through the loader to the next play, whose attach fails
    assert!(matches!(play_ends(&mut menu, &fx, PlayEnd::Retry, &launch), Build::Loader(_)));
    menu.wake_search_index();
    assert!(!has_index(&menu), "a retry does not make it for nothing");
    let _ = menu.screens.play_failed("the attach failed");
    menu.wake_search_index();
    assert!(has_index(&menu));
    assert_eq!((found(&mut menu, "esc te"), found(&mut menu, "nothing")), (1, 0));

    // left with Esc, and a search before anything started the rebuild
    let launch = start_play(&mut menu, &fx, false);
    menu.release_search_index();
    assert_eq!(play_ends(&mut menu, &fx, PlayEnd::Esc, &launch), Build::Menu);
    assert_eq!((found(&mut menu, "esc te"), found(&mut menu, "nothing")), (1, 0));
    crate::scores::import_lazer(Vec::new());
}

#[test]
fn a_library_swapped_in_during_the_rebuild_is_searched_with_its_own_index() {
    let fx = fixture();
    crate::settings::update_live(|s| s.presentation = crate::settings::Presentation::Lazer);
    let (args, mut list) = menu_inputs(&fx.lib);
    let mut menu = menu_on_song_select(&fx.lib, &mut list, &args);
    let (_dir, other) = present_library(&[Some(1), Some(2), Some(3)]);
    menu.release_search_index();
    menu.wake_search_index();
    let model = osu_menu::PreparedModel::new(&other);
    menu.swap_library_prepared(other, model, None);
    assert_eq!((found(&mut menu, "esc te"), found(&mut menu, "insane"), found(&mut menu, "\"set 1\"")), (0, 3, 2));
    crate::scores::import_lazer(Vec::new());
}
