//! The screen flow: every transition between the screens, with no window and no sound device.

use crate::menu_flow::fake_library;
use osu_app::app::PlayEnd;
use osu_app::screen_flow::{Build, PlayEnded, Refused, Screen, ScreenFlow, StableMenu, Loading};
use osu_core::Mods;
use osu_menu::{Event, Key, PlayRequest};

/// A flow on song select with a play request for the first difficulty of a two-map library.
fn on_song_select(dir: &std::path::Path) -> (ScreenFlow, PlayRequest) {
    let list = StableMenu::new(std::sync::Arc::new(fake_library(dir)));
    let req = PlayRequest { difficulty: list.menu.selection().expect("a selection"), options: *list.menu.options() };
    let mut flow = ScreenFlow::new(Mods::none());
    flow.main_menu_ready().unwrap();
    flow.enter_song_select().unwrap();
    (flow, req)
}

fn loader(b: Result<Build, Refused>) -> Loading {
    match b {
        Ok(Build::Loader(l)) => l,
        other => panic!("the loader was asked for, got {other:?}"),
    }
}

fn ended(end: PlayEnd, results: bool) -> PlayEnded {
    PlayEnded { end, results, failure: None }
}

/// song select -> loader -> play -> results -> song select, in lazer's order.
// lazer: SongSelect.startRequested pushes PlayerLoader (Screens/Select/SongSelect.cs); PlayerLoader.prepareNewPlayer loads the Player, then
// PlayerLoader.scheduleLoad pushes it (Screens/Play/PlayerLoader.cs); Player.progressToResults pushes the ResultsScreen (Screens/Play/Player.cs);
// ResultsScreen exits back to song select (Screens/Ranking/ResultsScreen.cs)
#[test]
fn menu_loader_play_results_back() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut flow, req) = on_song_select(tmp.path());
    assert_eq!(flow.screen(), Screen::SongSelect);

    let ticket = loader(flow.play(&req));
    assert_eq!(flow.screen(), Screen::Loader);
    assert_eq!(flow.launch().map(|l| l.difficulty), Some(req.difficulty));
    let Ok(Build::Load(load)) = flow.loader_prepare(&ticket) else { panic!("the loader asks for the play to be loaded") };
    assert_eq!(load.difficulty, req.difficulty);
    assert_eq!(flow.screen(), Screen::Loader, "loading the play does not leave the loader");

    assert_eq!(flow.loader_ready(ticket), Ok(Build::Start));
    assert_eq!(flow.screen(), Screen::Player);

    let Ok(Build::Results(shown)) = flow.play_ended(ended(PlayEnd::Results, true)) else { panic!("a finished play shows its results") };
    assert_eq!(shown.difficulty, req.difficulty);
    assert_eq!(flow.screen(), Screen::Results);
    assert!(flow.back().is_ok());
    assert_eq!(flow.screen(), Screen::SongSelect);
    assert!(flow.launch().is_none(), "song select carries no play");
}

/// The loader can refuse to be built: the play starts straight away, and the ticket is spent.
#[test]
fn loader_unavailable_plays_directly() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut flow, req) = on_song_select(tmp.path());
    let ticket = loader(flow.play(&req));
    let Ok(Build::PlayNow(l)) = flow.loader_unavailable(ticket) else { panic!("a play with no loader starts at once") };
    assert_eq!(l.difficulty, req.difficulty);
    assert_eq!(flow.screen(), Screen::Player);
}

/// Retry on the results screen goes through the loader again, for the same map.
// lazer: ResultsScreen's RetryButton and HotkeyRetryOverlay call `player.Restart(true)`; Player.Restart hands back to PlayerLoader
// (Screens/Ranking/ResultsScreen.cs, Screens/Play/Player.cs Restart, PrepareLoaderForRestart)
#[test]
fn retry_from_results_goes_through_the_loader() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut flow, req) = on_song_select(tmp.path());
    let t = loader(flow.play(&req));
    assert_eq!(flow.loader_ready(t), Ok(Build::Start));
    let Ok(Build::Results(_)) = flow.play_ended(ended(PlayEnd::Results, true)) else { panic!() };
    let again = loader(flow.retry(false));
    assert_eq!(flow.screen(), Screen::Loader);
    assert_eq!(again.launch().difficulty, req.difficulty);
    assert_eq!(flow.loader_back(again), Ok(Build::Cancel));
    assert_eq!(flow.screen(), Screen::SongSelect);
}

/// A replay the folder watcher found while a menu is up is watched through the loader, the
/// same ticket as the results screen's watch: the loader prepares the `.osr` play.
#[test]
fn a_replay_found_in_the_menu_goes_through_the_loader() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut flow, req) = on_song_select(tmp.path());
    let launch = osu_app::screen_flow::Launch {
        difficulty: req.difficulty,
        mods: Mods::none(),
        extras: osu_app::mod_extras::ModExtras::default(),
        rate: 1.0,
        auto: false,
        replay: Some(std::path::PathBuf::from("/replays/found.osr")),
        practice: None,
        quick_restart: false,
    };
    let ticket = loader(flow.watch_replay(launch));
    assert_eq!(flow.screen(), Screen::Loader, "song select asks for the loader, not a straight play");
    let Ok(Build::Load(load)) = flow.loader_prepare(&ticket) else { panic!("the loader asks for the play to be loaded") };
    assert_eq!(load.replay.as_deref(), Some(std::path::Path::new("/replays/found.osr")), "the found file is the play's input");
    assert_eq!(load.difficulty, req.difficulty);

    // From the main menu (the watcher posts there too) the same ticket is asked for.
    let mut flow = ScreenFlow::new(Mods::none());
    flow.main_menu_ready().unwrap();
    assert!(matches!(flow.watch_replay(load), Ok(Build::Loader(_))), "the main menu asks for the loader too");
    assert_eq!(flow.screen(), Screen::Loader);
}

/// Retry on the pause or fail overlay ends the play and goes through the loader, not to the menu.
// lazer: Player.Restart: `PrepareLoaderForRestart` makes the PlayerLoader prepare a new Player, then the old one exits (Screens/Play/Player.cs)
#[test]
fn a_play_ended_by_retry_goes_through_the_loader() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut flow, req) = on_song_select(tmp.path());
    let t = loader(flow.play(&req));
    assert_eq!(flow.loader_ready(t), Ok(Build::Start));
    let again = loader(flow.play_ended(ended(PlayEnd::Retry, false)));
    assert_eq!(again.launch().difficulty, req.difficulty);
    assert_eq!(flow.screen(), Screen::Loader);
}

/// A play that ended by a fail goes back to song select with the reason; a closed window quits.
// lazer: Player.Exit from the FailOverlay (`OnQuit`) returns to the previous screen (Screens/Play/Player.cs OnExiting)
#[test]
fn a_play_ended_by_a_fail_shows_song_select_and_says_why() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut flow, req) = on_song_select(tmp.path());
    let t = loader(flow.play(&req));
    assert_eq!(flow.loader_ready(t), Ok(Build::Start));
    let r = flow.play_ended(PlayEnded { end: PlayEnd::Esc, results: false, failure: Some("the map would not load".into()) });
    assert_eq!(r, Ok(Build::Menu));
    assert_eq!(flow.screen(), Screen::SongSelect);
    assert!(flow.notice.as_ref().is_some_and(|n| n.text.contains("would not load")));

    let t = loader(flow.play(&req));
    assert_eq!(flow.loader_ready(t), Ok(Build::Start));
    assert_eq!(flow.play_ended(ended(PlayEnd::Closed, false)), Ok(Build::Quit));
}

/// Opening options mid-play pauses the play; closing leaves it paused for the player to resume.
// lazer: Player.Pause shows the PauseOverlay and the gameplay clock stops; hiding the settings does not resume (Screens/Play/Player.cs Pause)
#[test]
fn options_opened_mid_play_pause_it() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut flow, req) = on_song_select(tmp.path());
    assert_eq!(flow.open_options(), Build::Nothing, "over song select nothing pauses");
    assert!(flow.options_open());
    assert_eq!(flow.close_options(), Build::Nothing);
    assert!(!flow.options_open());

    let t = loader(flow.play(&req));
    assert_eq!(flow.loader_ready(t), Ok(Build::Start));
    assert_eq!(flow.open_options(), Build::Pause);
    assert!(flow.options_open());
    assert_eq!(flow.open_options(), Build::Pause, "options opened over another open overlay (the listing) pause too");
    assert_eq!(flow.close_options(), Build::Nothing);
    assert!(!flow.options_open());
    assert_eq!(flow.screen(), Screen::Player, "the play is still the screen on show");
}

/// A ticket of a loader that was left cannot start a play.
// lazer: PlayerLoader.OnExiting cancels its scheduled load and drops the prepared player (Screens/Play/PlayerLoader.cs)
#[test]
fn a_stale_loader_ticket_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut flow, req) = on_song_select(tmp.path());
    let old = loader(flow.play(&req));
    // the play failed to load: song select again, the old loader's ticket was not handed back
    assert_eq!(flow.play_failed("no map"), Build::Menu);
    let new = loader(flow.play(&req));
    assert!(flow.loader_prepare(&old).is_err());
    assert!(flow.loader_ready(old).is_err(), "a stale loader cannot push a play");
    assert_eq!(flow.screen(), Screen::Loader, "the refusal changed nothing");
    assert_eq!(flow.loader_ready(new), Ok(Build::Start));
}

/// A call that does not fit the screen on show is refused and changes nothing.
// lazer: screens only accept what their stack position allows (ScreenStack.Push / Exit); OsuGame.PerformFromScreen waits for the right screen
#[test]
fn wrong_screen_calls_are_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut flow, req) = on_song_select(tmp.path());
    assert!(flow.retry(false).is_err(), "retry is for the results screen");
    assert!(flow.play_ended(ended(PlayEnd::Esc, false)).is_err(), "no play is running");
    assert!(flow.enter_song_select().is_err(), "song select is on already");
    assert_eq!(flow.screen(), Screen::SongSelect);

    let t = loader(flow.play(&req));
    assert!(flow.play(&req).is_err(), "a play cannot start under the loader");
    assert!(flow.back().is_err());
    assert_eq!(flow.screen(), Screen::Loader);
    assert_eq!(flow.loader_ready(t), Ok(Build::Start));
    assert!(flow.play(&req).is_err(), "a play cannot start over a play");
    let launch = flow.launch().unwrap().clone();
    assert!(flow.watch_replay(launch).is_err(), "a replay does not start over a play");
    assert_eq!(flow.screen(), Screen::Player);
}

/// Stable look: the run opens on the stable main menu, Play reaches song select, and Esc there goes back to the
/// stable main menu (never out of the game, no Alt+F4 line).
#[test]
fn stable_esc_goes_back_to_the_stable_main_menu() {
    let tmp = tempfile::tempdir().unwrap();
    let mut list = StableMenu::new(std::sync::Arc::new(fake_library(tmp.path())));
    let mut flow = ScreenFlow::new(Mods::none());
    flow.stable_main_ready().unwrap();
    assert_eq!(flow.screen(), Screen::MainMenu);
    assert!(flow.stable_main());
    flow.enter_song_select().unwrap();
    assert_eq!(flow.screen(), Screen::SongSelect);
    assert_eq!(list.handle(&mut flow, Event::Key(Key::Escape)), Build::MainMenu);
    assert_eq!(flow.screen(), Screen::MainMenu, "Esc landed on the stable main menu");
    assert!(flow.notice.is_none(), "no Alt+F4 hint under the stable look, got {:?}", flow.notice);
    assert_eq!(flow.quit(), Build::Quit, "the main menu's Exit quits");
}

/// Without a main menu under the list (lazer's screens failed to build) Esc still only says how to quit:
/// the Lazer presentation's plain-list fallback is unchanged.
#[test]
fn esc_without_a_main_menu_still_says_alt_f4() {
    let tmp = tempfile::tempdir().unwrap();
    let mut list = StableMenu::new(std::sync::Arc::new(fake_library(tmp.path())));
    let mut flow = ScreenFlow::new(Mods::none());
    flow.song_select_ready().unwrap();
    assert!(!flow.stable_main());
    assert_eq!(list.handle(&mut flow, Event::Key(Key::Escape)), Build::Nothing);
    assert_eq!(flow.screen(), Screen::SongSelect);
    assert_eq!(flow.notice.as_ref().map(|n| n.text.as_str()), Some("Alt+F4 to quit"));
}

/// The look is switched to lazer during a play: the menu that comes back builds lazer's main menu, and the results screen then cannot
/// be built, so the main menu stays (as before the flow).
// lazer: MainMenu is the screen under song select and the results (Screens/Menu/MainMenu.cs); a screen that cannot be built leaves the one below
#[test]
fn the_main_menu_built_after_a_play_stays_when_the_results_cannot_be_built() {
    let tmp = tempfile::tempdir().unwrap();
    let (mut flow, req) = on_song_select(tmp.path());
    let t = loader(flow.play(&req));
    assert_eq!(flow.loader_ready(t), Ok(Build::Start));
    let Ok(Build::Results(_)) = flow.play_ended(ended(PlayEnd::Results, true)) else { panic!() };
    assert!(flow.main_menu_ready().is_ok(), "the menu attached after the play builds the main menu while the results are asked for");
    assert_eq!(flow.screen(), Screen::MainMenu);
    assert!(flow.results_unavailable().is_err(), "the results are not on show, nothing moves");
    assert_eq!(flow.screen(), Screen::MainMenu);
}
