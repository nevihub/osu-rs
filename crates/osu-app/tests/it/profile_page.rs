//! osu-rs's local profile page in the game (`lazer_profile`): the mapping from the app's `Profile` to the overlay's `ProfileData`, the toolbar's user
//! button opening and closing it, Back, the loading state replaced once when data lands, the page taking every click, and the tooltip host that
//! lets the graphs' hover readouts show. Drives the hub's copy the way the window does; skips (and says so) without `.assets/lazer`.

use osu_app::lazer_profile::{self, MapNames};
use osu_app::lazer_toolbar::{self, ToolbarAction};
use osu_render::Scene;
use std::sync::Arc;
use std::time::Duration;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::keyboard::{KeyCode, ModifiersState};

const WINDOW: (u32, u32) = (1920, 1080);
const SIZE: [f32; 2] = [WINDOW.0 as f32, WINDOW.1 as f32];

fn assets() -> bool {
    if osu_app::skin::asset_dir().is_none() {
        skipped!("lazer's extracted resources");
        return false;
    }
    true
}

use lazer_profile::demo_profile as sample_profile;
const FEB: i64 = 1_707_523_200_000;

fn names_of(md5: &str) -> Option<MapNames> {
    match md5 {
        "aaaa" => Some(MapNames { title: "Ghoul".into(), artist: "Camellia".into(), difficulty: "Extreme".into() }),
        "bbbb" => Some(MapNames { title: "Gone (library)".into(), artist: "Artist (library)".into(), difficulty: "Easy+".into() }),
        _ => None,
    }
}

#[test]
fn the_mapping_carries_names_weights_labels_and_a_missing_map() {
    let p = sample_profile(620.5);
    let d = lazer_profile::profile_data(&p, lazer_profile::PLAYER_NAME, &names_of);
    assert_eq!(d.name, "osu-rs");
    assert_eq!((d.total_pp, d.accuracy, d.play_count, d.maps_played), (620.5, 0.9712, 41, 12));
    assert_eq!(d.best.len(), 3);
    // a map the library has: the library's names, by the play's md5
    assert_eq!((d.best[0].title.as_str(), d.best[0].artist.as_str(), d.best[0].difficulty.as_str()), ("Ghoul", "Camellia", "Extreme"));
    assert_eq!((d.best[1].title.as_str(), d.best[1].artist.as_str(), d.best[1].difficulty.as_str()), ("Gone (library)", "Artist (library)", "Easy+"));
    // a map that is gone: the record's "Artist - Title [Difficulty]" split back; with no " - " everything is the title
    let gone = &d.recent[1];
    assert_eq!((gone.title.as_str(), gone.artist.as_str(), gone.difficulty.as_str()), ("Gone Title", "Gone Artist", "Hard"));
    assert_eq!((d.best[2].title.as_str(), d.best[2].artist.as_str(), d.best[2].difficulty.as_str()), ("no dash here", "", "Normal"));
    // weights are the profile's own, per row; recent rows have none
    assert_eq!(d.best.iter().map(|r| r.weight).collect::<Vec<_>>(), vec![Some(1.0), Some(0.95), Some(0.95f64.powi(2))]);
    assert!(d.recent.iter().all(|r| r.weight.is_none()));
    assert_eq!(d.best.iter().map(|r| r.source_label.as_str()).collect::<Vec<_>>(), ["osu-rs", "lazer", "stable"]);
    assert_eq!(d.best.iter().map(|r| r.pp).collect::<Vec<_>>(), vec![Some(412.0), Some(120.5), Some(88.0)]);
    // a failed recent play: no pp, not passed, rank F; the mods are the acronyms
    assert_eq!((gone.pp, gone.passed), (None, false));
    assert_eq!(gone.mods, vec!["HD".to_string(), "DT".to_string()]);
    assert_eq!(d.recent[0].pp, Some(412.0));
    assert_eq!(d.pp_over_time, vec![(FEB - 1, 300.0), (FEB + 2_000_000_000, 620.5)]);
    assert_eq!(d.plays_per_month, vec![(2024, 1, 30), (2024, 2, 11)]);
}

#[test]
fn a_record_line_is_split_into_artist_title_and_difficulty() {
    let n = lazer_profile::names_from_record("A - B - C [Insane]", "Insane");
    assert_eq!((n.artist.as_str(), n.title.as_str(), n.difficulty.as_str()), ("A", "B - C", "Insane"));
    let n = lazer_profile::names_from_record("Just a title", "Hard");
    assert_eq!((n.artist.as_str(), n.title.as_str()), ("", "Just a title"));
    let n = lazer_profile::names_from_record("X - Y [Other]", "Insane");
    assert_eq!(n.title, "Y [Other]", "a suffix that is not this difficulty stays in the title");
}

// ---- the window's side ----

fn id() -> winit::event::DeviceId {
    winit::event::DeviceId::dummy()
}

fn moved(p: [f32; 2]) -> WindowEvent {
    WindowEvent::CursorMoved { device_id: id(), position: winit::dpi::PhysicalPosition::new(p[0] as f64, p[1] as f64) }
}

fn button(state: ElementState) -> WindowEvent {
    WindowEvent::MouseInput { device_id: id(), state, button: MouseButton::Left }
}

/// The window owner's work for a pointer event: the hub's pointer follows it, then the profile page and the toolbar are asked in `Game::hub_event`'s order.
fn deliver(e: &WindowEvent) -> bool {
    if let WindowEvent::CursorMoved { position, .. } = e {
        osu_app::hub::with(|h| h.pointer = [position.x as f32, position.y as f32]);
    }
    let mods = ModifiersState::empty();
    // the toolbar is asked before the page (it sits above it), as in the game
    lazer_toolbar::route(e) || lazer_profile::route(e, mods)
}

fn frames(n: usize) {
    for _ in 0..n {
        let mut scene = Scene::new();
        lazer_profile::paint(&mut scene, WINDOW);
        lazer_toolbar::paint(&mut scene, WINDOW);
        std::thread::sleep(Duration::from_millis(16));
    }
}

fn toolbar_up() {
    lazer_toolbar::set_wanted(true, false, SIZE);
    // the toolbar's slide in (500 ms) and the first layout
    std::thread::sleep(Duration::from_millis(600));
    frames(40);
}

fn click(at: [f32; 2]) -> bool {
    deliver(&moved(at));
    frames(3);
    let down = deliver(&button(ElementState::Pressed));
    frames(2);
    deliver(&button(ElementState::Released));
    frames(2);
    down
}

/// The game's reaction to the user button, minus the window: the profile page toggles.
fn apply_toolbar_actions() -> usize {
    let mut n = 0;
    for a in lazer_toolbar::take_actions() {
        if a == ToolbarAction::ToggleProfile {
            n += 1;
            assert!(lazer_profile::toggle(SIZE, None));
        }
    }
    n
}

#[test]
fn the_user_button_opens_the_page_and_a_second_click_closes_it() {
    if !assets() {
        return;
    }
    toolbar_up();
    let at = lazer_toolbar::user_button_centre().expect("the user button");
    assert!(!lazer_profile::is_open());
    assert!(click(at), "the bar takes the press");
    assert_eq!(apply_toolbar_actions(), 1, "one click, one profile toggle");
    assert!(lazer_profile::is_open(), "the first click opens it");
    frames(10);
    assert!(click(at), "the toolbar is above the page: its button takes the press");
    assert_eq!(apply_toolbar_actions(), 1);
    assert!(!lazer_profile::is_open(), "the second click closes it");
}

#[test]
fn back_closes_the_page_and_is_used_up_only_while_it_shows() {
    if !assets() {
        return;
    }
    assert!(lazer_profile::toggle(SIZE, None));
    assert!(lazer_profile::is_open());
    assert!(lazer_profile::key_pressed(KeyCode::Escape, ModifiersState::empty()), "Back is used up");
    assert!(!lazer_profile::is_open());
    assert!(!lazer_profile::key_pressed(KeyCode::Escape, ModifiersState::empty()), "closed: the screen below gets Escape");
}

#[test]
fn data_landing_after_opening_replaces_the_loading_state_once() {
    if !assets() {
        return;
    }
    // a pass may have published before (another test in this process): the page starts in the loading state anyway
    assert!(lazer_profile::toggle(SIZE, None));
    assert!(lazer_profile::shown_data().is_none(), "opening shows the loading state, not an old profile");
    osu_app::profile::publish(sample_profile(620.5));
    frames(30);
    let first = lazer_profile::shown_data().expect("the data landed");
    assert_eq!(first.best.len(), 3);
    let shown = lazer_profile::shown_profile().expect("the profile shown");
    // the same profile again, and an equal one from a pass that found nothing new: the page is not rebuilt
    frames(30);
    assert!(Arc::ptr_eq(&shown, &lazer_profile::shown_profile().unwrap()));
    osu_app::profile::publish(sample_profile(620.5));
    frames(30);
    assert_eq!(lazer_profile::shown_data().unwrap(), first);
    // a different profile does replace it
    osu_app::profile::publish(sample_profile(777.0));
    frames(30);
    assert_eq!(lazer_profile::shown_data().unwrap().total_pp, 777.0);
}

#[test]
fn a_click_on_the_page_does_not_reach_the_menu_under_it() {
    if !assets() {
        return;
    }
    assert!(!lazer_profile::route(&button(ElementState::Pressed), ModifiersState::empty()), "closed: the menu hears it");
    assert!(lazer_profile::toggle(SIZE, None));
    frames(40);
    for p in [[960.0, 600.0], [30.0, 500.0], [1900.0, 900.0]] {
        assert!(lazer_profile::route(&moved(p), ModifiersState::empty()), "the pointer move at {p:?} is the page's");
        assert!(lazer_profile::route(&button(ElementState::Pressed), ModifiersState::empty()), "the press at {p:?} is the page's");
        assert!(lazer_profile::route(&button(ElementState::Released), ModifiersState::empty()));
    }
    let wheel = WindowEvent::MouseWheel { device_id: id(), delta: winit::event::MouseScrollDelta::LineDelta(0.0, -1.0), phase: winit::event::TouchPhase::Moved };
    assert!(lazer_profile::route(&wheel, ModifiersState::empty()));
    assert!(lazer_profile::is_open(), "clicks on the page leave it open");
}

#[test]
fn the_close_button_closes_the_page() {
    if !assets() {
        return;
    }
    assert!(lazer_profile::toggle(SIZE, None));
    osu_app::profile::publish(sample_profile(620.5));
    frames(80);
    let at = lazer_profile::close_button_centre().expect("the close button");
    click_page(at);
    assert!(!lazer_profile::is_open());
}

fn click_page(at: [f32; 2]) {
    deliver(&moved(at));
    frames(3);
    deliver(&button(ElementState::Pressed));
    frames(2);
    deliver(&button(ElementState::Released));
    frames(2);
}

/// The overlay's own hover readouts need an `OsuTooltipContainer` over the page: pointing at the pp graph shows one after the appear delay.
#[test]
fn the_graphs_hover_readout_shows_in_the_pages_tooltip_host() {
    if !assets() {
        return;
    }
    assert!(lazer_profile::toggle(SIZE, None));
    osu_app::profile::publish(sample_profile(620.5));
    // the slide in (800 ms) and the graph's reveal
    std::thread::sleep(Duration::from_millis(900));
    frames(120);
    let at = lazer_profile::pp_graph_centre().expect("the pp graph");
    deliver(&moved(at));
    frames(10);
    deliver(&moved([at[0] + 2.0, at[1]]));
    // the tooltip's appear delay is wall-clock
    std::thread::sleep(Duration::from_millis(700));
    deliver(&moved([at[0] + 3.0, at[1]]));
    frames(40);
    assert!(lazer_profile::pp_graph_readout().is_some(), "the graph knows the point under the pointer");
    assert!(lazer_profile::tooltip_target_shown(), "the tooltip host shows the readout");
}

// ---- a row click jumps to the map ----

use osu_lazer::profile_overlay::ProfileSectionKind;

/// A library with one set whose difficulty has a known md5, and a profile whose best row 0 and recent row 0 are plays of it (the other rows are of maps
/// the library does not have).
fn library_and_profile(test: &str) -> (Arc<osu_library::Library>, String, osu_app::profile::Profile) {
    let songs = std::env::temp_dir().join(format!("osu-rs-profile-jump-{test}-{}", std::process::id())).join("songs");
    let _ = std::fs::remove_dir_all(&songs);
    std::fs::create_dir_all(songs.join("a")).unwrap();
    std::fs::copy(crate::common::root().join("reference/maps/linear.osu"), songs.join("a/map.osu")).unwrap();
    let lib = Arc::new(osu_library::Library::open(None, &songs).unwrap());
    let md5 = lib.sets()[0].difficulties[0].md5.as_deref().expect("md5").to_string();
    let mut p = sample_profile(620.5);
    p.best_performance[0].record.md5 = md5.to_uppercase();
    p.recent[0].record.md5 = md5.clone();
    (lib, md5, p)
}

fn open_with(lib: Arc<osu_library::Library>, p: osu_app::profile::Profile) {
    assert!(lazer_profile::toggle(SIZE, Some(lib)));
    osu_app::profile::publish(p);
    // the slide in (800 ms) and the rows' reveal
    std::thread::sleep(Duration::from_millis(900));
    frames(120);
}

/// Brings the row on screen (the recent plays by their tab, whose click scrolls them under the tab bar; the
/// best rows by the wheel, lazers full header having pushed them below the fold), then clicks it.
fn click_row(section: ProfileSectionKind, index: usize) {
    if section == ProfileSectionKind::Recent {
        click_page(lazer_profile::tab_centre(2).expect("the recent tab"));
        // the tab's scroll animation
        std::thread::sleep(Duration::from_millis(1500));
        frames(120);
    } else {
        for _ in 0..40 {
            let at = lazer_profile::row_centre(section, index).expect("the row");
            if at[1] > 100.0 && at[1] < 1070.0 {
                break;
            }
            let wheel = WindowEvent::MouseWheel { device_id: id(), delta: winit::event::MouseScrollDelta::LineDelta(0.0, -1.0), phase: winit::event::TouchPhase::Moved };
            deliver(&moved([960.0, 540.0]));
            deliver(&wheel);
            frames(10);
        }
        std::thread::sleep(Duration::from_millis(900));
        frames(60);
    }
    let at = lazer_profile::row_centre(section, index).expect("the row");
    assert!(at[1] > 100.0 && at[1] < 1070.0, "row {index} is on screen at {at:?}");
    click_page(at);
}

#[test]
fn a_click_on_a_best_row_with_the_map_in_the_library_selects_it_and_closes_the_page() {
    if !assets() {
        return;
    }
    let (lib, _md5, p) = library_and_profile("best-present");
    let _ = lazer_profile::take_jump();
    open_with(lib, p);
    click_row(ProfileSectionKind::Ranks, 0);
    assert_eq!(lazer_profile::take_jump(), Some(osu_library::DifficultyRef { set: osu_library::SetId(0), index: 0 }));
    assert!(!lazer_profile::is_open(), "the page closed");
}

#[test]
fn a_click_on_a_recent_row_with_the_map_in_the_library_selects_it_and_closes_the_page() {
    if !assets() {
        return;
    }
    let (lib, _md5, p) = library_and_profile("recent-present");
    let _ = lazer_profile::take_jump();
    open_with(lib, p);
    click_row(ProfileSectionKind::Recent, 0);
    assert_eq!(lazer_profile::take_jump(), Some(osu_library::DifficultyRef { set: osu_library::SetId(0), index: 0 }));
    assert!(!lazer_profile::is_open(), "the page closed");
}

#[test]
fn a_click_on_a_best_row_whose_map_is_gone_keeps_the_page_and_posts_the_toast() {
    if !assets() {
        return;
    }
    let (lib, _md5, p) = library_and_profile("best-missing");
    let _ = lazer_profile::take_jump();
    open_with(lib, p);
    let before = osu_app::updater::unread_count();
    click_row(ProfileSectionKind::Ranks, 1);
    assert_eq!(lazer_profile::take_jump(), None, "no jump");
    assert!(lazer_profile::is_open(), "the page stays");
    assert_eq!(osu_app::updater::unread_count(), before + 1, "one toast posted");
}

#[test]
fn a_click_on_a_recent_row_whose_map_is_gone_keeps_the_page_and_posts_the_toast() {
    if !assets() {
        return;
    }
    let (lib, _md5, p) = library_and_profile("recent-missing");
    let _ = lazer_profile::take_jump();
    open_with(lib, p);
    let before = osu_app::updater::unread_count();
    click_row(ProfileSectionKind::Recent, 1);
    assert_eq!(lazer_profile::take_jump(), None, "no jump");
    assert!(lazer_profile::is_open(), "the page stays");
    assert_eq!(osu_app::updater::unread_count(), before + 1, "one toast posted");
}

#[test]
fn a_map_is_found_by_md5_in_any_letter_case() {
    let (lib, md5, _p) = library_and_profile("find");
    let want = Some(osu_library::DifficultyRef { set: osu_library::SetId(0), index: 0 });
    assert_eq!(lazer_profile::find_by_md5(&lib, &md5.to_uppercase()), want);
    assert_eq!(lazer_profile::find_by_md5(&lib, "nope"), None);
}
