//! The menu in a window: turns window events into menu events, draws the menu, plays the music preview.

mod occluded;
mod keys;
mod preview;
mod results_comparisons;
mod stable_impl;
mod frame;

use self::preview::{Preview, TrackStart};
#[cfg(test)]
use self::preview::{prepare_preview, preview_needs_restart, preview_rest, Job, PreviewKey};

pub use keys::{map_key, script_key};

use crate::app::{stable_transition::StableFade, Kit};
use crate::args::Args;
use crate::menu_images::{self, MenuImages};
use crate::lazer_menu::{self, intro_welcome_samples, LazerMenu, MenuAction, INTRO_TRACK_DELAY_MS, INTRO_TRACK_LEAD_MS};
use crate::lazer_flow::{Flow, LoaderAction, ResultsAction, ResultsHandoff};
use crate::lazer_select::{self, LazerSelect};
use crate::screen_flow::{Build, Launch, Loading, Refused, Screen as Shown, ScreenFlow, StableMenu};
use crate::sounds::AudioSettings;
use osu_audio::{AudioEngine, DecodedMusic};
use osu_library::{DifficultyRef, Library};
use osu_lazer::main_menu::BeatSource;
use osu_lazer::song_select::footer::FooterEvent;
use osu_lazer::song_select::details::ScoreId;
use osu_lazer::song_select::host::{HostEvent, HostKey};
use osu_lazer::song_select::options_popover::OptionsAction;
use osu_lazer::song_select::screen::ScreenEvent;
use osu_menu::{Event, Key};
use osu_render::{Renderer, Scene};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::keyboard::PhysicalKey;
use winit::window::Window;

/// A step of `--menu-script` is taken this often.
const SCRIPT_STEP: Duration = Duration::from_millis(400);

/// The time between menu script steps: `OSU_RS_MENU_SCRIPT_MS` (test only, for a fast scroll) or 0.4 s.
fn script_step() -> Duration {
    std::env::var("OSU_RS_MENU_SCRIPT_MS").ok().and_then(|v| v.parse().ok()).map_or(SCRIPT_STEP, Duration::from_millis)
}
/// The stable menu's preview starts when the selection has rested this long. // shortcut: stable's own rest time was not measured; 150 ms
/// is a guess that keeps fast scrolling quiet, change it with `--preview-delay` once measured. Lazer's song select does not use it:
/// its own 150 ms selection debounce (doubled while a key is held, `SongSelect.updateDebounce`) is the rest (see `preview_rest`).
pub const PREVIEW_DELAY: Duration = Duration::from_millis(150);
/// How much of the song is decoded for the preview, from the preview point. It plays on a loop.
pub const PREVIEW_MS: f64 = 30_000.0;
/// How much of the preview is decoded before it starts playing; the rest is decoded behind it while it plays.
pub const PREVIEW_HEAD_MS: f64 = 2000.0;

/// lazer: `MusicController.NextTrack` (`changeBeatmap`): the next track starts from 0 after 30 ms and fades in over 220 ms.
const NEXT_TRACK_DELAY_MS: u64 = 30;
const NEXT_TRACK_FADE_MS: f64 = 220.0;

/// How long a track the menu decodes: the whole song (lazer's `MusicController` plays tracks to their end).
const FULL_TRACK_MS: f64 = 3_600_000.0;

// lazer: MusicController.getBeatmapSets. Only sets with an osu!standard difficulty are playable here.
fn playable_sets(lib: &Library) -> impl Iterator<Item = usize> + Clone + '_ {
    lib.sets().iter().enumerate().filter_map(|(s, set)| (!set.difficulties.is_empty()).then_some(s))
}

/// The first difficulty of the set with this online id: the beatmap listing presents a set, not a
/// difficulty, so its first difficulty is the selection.
// shortcut: lazer preselects a difficulty by ruleset and mods; upgrade when that choice is ported.
fn present_difficulty(lib: &Library, online_id: u64) -> Option<DifficultyRef> {
    lib.sets().iter().enumerate().find_map(|(set, s)| {
        (s.online_id == Some(online_id) && !s.difficulties.is_empty()).then_some(DifficultyRef { set: osu_library::SetId(set), index: 0 })
    })
}

/// `PreviewTime` of a `.osu` file's `[General]` section; `None` when absent or negative.
///
/// lazer: LegacyBeatmapDecoder moves every time of a file older than format version 5 by 24 ms (osu-core does the same
/// for the hit objects), so the preview point moves with them.
pub fn preview_time(osu: &[u8]) -> Option<f64> {
    let text = String::from_utf8_lossy(&osu[..osu.len().min(8192)]);
    let v = text.lines().find_map(|l| l.strip_prefix("PreviewTime:"))?;
    let t = v.trim().parse::<f64>().ok().filter(|t| *t >= 0.0)?;
    Some(if format_version(&text) < 5 { t + 24.0 } else { t })
}

/// The `osu file format vN` of the first line (a missing or odd line counts as the newest format).
fn format_version(text: &str) -> u32 {
    let first = text.trim_start_matches('\u{feff}').lines().next().unwrap_or("").trim();
    first.strip_prefix("osu file format v").and_then(|n| n.trim().parse().ok()).unwrap_or(14)
}

/// `MainMenu.FADE_OUT_DURATION`
const MAIN_FADE_OUT: Duration = Duration::from_millis(400);
const SELECT_EXIT: Duration = Duration::from_millis(600);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OptionsTarget {
    Default,
    AudioOffset,
}

// The results animation gives the skin reader time to decode applause off the frame thread.
type SkinApplause = Option<Option<(std::path::PathBuf, osu_audio::PreparedUiSample)>>;

struct ApplausePrep {
    skin: Option<String>,
    ready: Receiver<SkinApplause>,
}

pub(crate) struct MenuApp<'r, 's> {
    /// The stable song list (it holds the practice options and the mods overlay).
    pub(crate) list: &'s mut StableMenu,
    /// Which screen is showing, and every move between screens.
    pub(crate) screens: ScreenFlow,
    /// Solo was chosen at this time: the main menu fades out (a fade of the main menu, not a screen of its own).
    leaving: Option<Instant>,
    select_leaving: Option<Instant>,
    /// Stable's screen-change fade (fade to black, hold, fade in), while it runs.
    stable_fade: Option<StableFade>,
    pub(crate) outgoing_player: Option<crate::frame::OutgoingPlayer>,
    /// The ticket of the loader on show.
    loader: Option<Loading>,
    /// The stable look's loading screen, while it shows (Presentation=Stable; lazer's loader is the flow's).
    pub(crate) stable_loader: Option<crate::stable_main::StableLoader>,
    args: &'r Args,
    window: Option<Arc<Window>>,
    pub(crate) renderer: Option<Renderer>,
    scene: Scene,
    last: Instant,
    start: Instant,
    /// lazer: `HotkeyRetryOverlay` of the results screen: the held quick-retry key and its black fill.
    retry_hold: crate::play_keys::RetryHold,
    /// Set when the menu is done: a play was chosen or the player quit. The window's owner takes it.
    pub(crate) exit: Option<Build>,
    script: Vec<String>,
    script_next: Instant,
    script_at: usize,
    preview: Preview,
    cursor: [f32; 2],
    images: MenuImages,
    first_frame_noted: bool,
    next_frame: Instant,
    /// The window cannot be seen: no image is acquired, only the update ticks (see `occluded`).
    occluded: bool,
    occluded_tick: Instant,
    /// Frames drawn, the time frame() took in total and at worst (ms), and the worst gap between two frames.
    frame_stats: (u32, f64, f64, f64),
    /// The difficulty, loaded revision and score-file version last shown in the local ranking.
    scores_seen: (Option<DifficultyRef>, Option<Rc<str>>, u64),
    /// The version of the saved scores the stable list's ranks come from (0: none yet).
    ranks_seen: u64,
    lib: Arc<Library>,
    /// lazer's song select, built when Presentation=Lazer (the stable `Menu` stays: it holds the practice options and the mods overlay).
    lazer: Option<LazerSelect>,
    /// Every star rating the background rater sent for this library, so a lazer screen built later starts with them.
    stars_seen: Vec<osu_library::StarUpdate>,
    /// The Torus fonts of the lazer screen, read on a thread while the window opens.
    lazer_fonts: Option<std::thread::JoinHandle<Result<(osu_render::FontStore, osu_render::FontStore), String>>>,
    /// lazer's song select and main menu built while the GPU driver started (see `prebuild_lazer`).
    prebuilt: Option<(LazerSelect, LazerMenu)>,
    /// The song select's fonts and the main menu, built before the library was open (see `game::prepare_run`).
    early: Option<(osu_render::FontStore, LazerMenu)>,
    /// lazer's main menu (built with the song select; the game opens on it).
    lazer_menu: Option<LazerMenu>,
    /// The stable look's main menu: its intro clock and beat pulse (the game opens on it under Presentation=Stable).
    stable_main: crate::stable_main::StableMain,
    /// The last pulse the cookie was drawn with (for its hit area).
    stable_pulse: f32,
    /// The stable screens' fonts and pictures, cloned from the window's kit when the stable look first shows
    /// (a play borrows the kit's copy during a play; the menu is not drawn then).
    stable_ui: Option<crate::ui_assets::UiAssets>,
    /// The skin's `menu-background` picture for the stable main menu, uploaded to this renderer; the choice it was
    /// loaded for, and whether loading was tried for it.
    stable_bg: Option<osu_menu::Img>,
    stable_bg_choice: Option<String>,
    stable_bg_tried: bool,
    /// The skin's cursor pictures for the stable main menu and loader, uploaded with the background above.
    stable_cursor: Option<crate::stable_main::CursorPics>,
    /// What the menu music's beat reads: the clock of the preview and the control points of the selected map.
    beat: BeatSource,
    /// The preview music's output levels, read once per frame into `beat`.
    levels: osu_audio::MusicLevels,
    /// The welcome intro's piano voice (`AudioEngine::sample_levels`)
    sample_levels: osu_audio::MusicLevels,
    /// The difficulty `beat` has the control points of.
    beat_of: Option<DifficultyRef>,
    /// The hold-to-exit overlay's volume factor (`HoldToConfirmOverlay`).
    hold_volume: f64,
    /// A script key held down until the time (`hold` word).
    script_release: Option<(Instant, osu_ui::Key)>,
    /// The stable mods overlay was open when last looked at (the lazer screen sleeps while it is).
    overlay_seen: bool,
    /// The lazer screen asked for the options panel (F3, the footer's button, or the loader's global offset link); the window's owner opens it.
    pub(crate) want_options: Option<OptionsTarget>,
    /// The lazer main menu's browse button was pressed: the window's owner opens the beatmap listing.
    pub(crate) want_listing: bool,
    /// The beatmap listing asked to open this online id in song select (`ListingEvent::Present`), and the
    /// library does not have it yet (the reopen its import started is still running): applied by the next
    /// library swap that brings the set (see `present_set`).
    pending_present: Option<u64>,
    /// "Clear all local scores" was chosen once for this difficulty (md5) at this time; the second choice clears.
    /// Why the lazer screen could not be built (told once).
    lazer_failed: bool,
    /// The set of the lazer screen's selection (a new set restarts the preview).
    lazer_set: Option<u32>,
    /// lazer's player loader and results screen (see [`crate::lazer_flow`]).
    flow: Flow,
    /// The md5 of the difficulty the results screen shows (its scores are looked up by it).
    results_md5: String,
    result_misses: (u64, crate::miss_picker::MissPicker),
    comparisons: Option<results_comparisons::Comparisons>,
    /// the played score's performance chart and modded star rating, being calculated in the background (`results_comparisons::spawn_played_breakdown` / `spawn_played_stars`)
    played_breakdown: Option<std::sync::mpsc::Receiver<Option<osu_lazer::results::data::PerformanceBreakdown>>>, played_stars: Option<std::sync::mpsc::Receiver<f64>>,
    comparison_worker: results_comparisons::Worker,
    /// lazer's `SessionStatics.LastLocalUserScore` as the offset control reads it: the beatmap's md5,
    /// the play's date (its score id, for `LastAppliedOffsetScore`) and the hit events of the last play
    last_play: Option<(String, i64, Vec<osu_lazer::results::data::HitEvent>)>,
    /// lazer's `SessionStatics.LastAppliedOffsetScore` as the set of plays whose suggested offset was
    /// already applied this session (shared with every loader built here)
    applied_offset_scores: std::rc::Rc<std::cell::RefCell<std::collections::HashSet<u64>>>,
    opening_score: Option<results_comparisons::PendingScore>,
    /// The beatmap offset the loader's slider was left at (ms), applied by the window's owner when the play starts.
    pub(crate) pending_offset: Option<f64>,
    /// Our own per-map offsets, kept for the run: the loader's slider writes here the moment it moves
    /// (lazer writes `BeatmapInfo.UserSettings.Offset` at once), so Back keeps the change.
    offset_store: crate::offsets::OffsetStore,
    /// The md5 of the difficulty on the loader now (the key its offset is saved under); empty with no loader.
    loader_md5: String,
    loader_siblings: Vec<osu_core::Md5>,
    /// The `.osu` bytes `build_loader` read for the loader's md5 and epilepsy line, for the difficulty it was
    /// built for: the play's load takes them instead of reading the file a second time. Cleared when a loader is
    /// built (fresh), taken by the load, and dropped when the loader ends (`loader_started` / `loader_cancelled`),
    /// so bytes from an older pick are never served for a newer one.
    loader_osu: Option<(DifficultyRef, Vec<u8>)>,
    /// The song-select data prepared beside the library open (for `self.lib`), taken by the first `build_lazer`;
    /// a library swap replaces or clears it, so it is never paired with a library it was not made from.
    prepared_select: Option<crate::lazer_select::PreparedSelect>,
    /// Whether the window has the focus (the loader waits for it before the play starts).
    window_active: bool,
    /// The sound engine the flow screens' samples play on after the preview let go of it.
    flow_engine: Option<Rc<AudioEngine>>,
    pub(crate) skin_override: Option<&'r str>,
    applause: Option<(Rc<AudioEngine>, osu_audio::SampleId)>,
    applause_prep: Option<ApplausePrep>,
    playlist: osu_lazer::music::Playlist,
    /// Test only: the names of the screen sounds that were played, in order.
    #[cfg(test)]
    cues: Vec<String>,
}

impl<'r, 's> MenuApp<'r, 's> {
    pub(crate) fn new(lib: &Arc<Library>, list: &'s mut StableMenu, base_mods: osu_core::Mods, args: &'r Args, script: Option<Vec<String>>, engine: Option<Rc<AudioEngine>>, early: Option<(osu_render::FontStore, LazerMenu)>) -> Self {
        let early_none = early.is_none();
        let now = Instant::now();
        let mut stable_main = crate::stable_main::StableMain::new(now);
        if crate::settings::fast_mode() {
            stable_main.open_now(now);
        }
        MenuApp {
            list,
            screens: ScreenFlow::new(base_mods),
            leaving: None,
            select_leaving: None,
            stable_fade: None,
            outgoing_player: None,
            loader: None,
            stable_loader: None,
            args,
            window: None,
            renderer: None,
            scene: Scene::new(),
            last: now,
            start: now,
            retry_hold: crate::play_keys::RetryHold::default(),
            exit: None,
            script: script.unwrap_or_default(),
            script_next: now,
            script_at: 0,
            preview: Preview::new(Arc::clone(lib), args, engine),
            cursor: [0.0, 0.0],
            images: MenuImages::new(Arc::clone(lib)),
            first_frame_noted: false,
            next_frame: now,
            occluded: false,
            occluded_tick: now,
            frame_stats: (0, 0.0, 0.0, 0.0),
            scores_seen: (None, None, 0),
            ranks_seen: 0,
            lib: Arc::clone(lib),
            lazer: None,
            stars_seen: Vec::new(),
            lazer_fonts: early_none.then_some(()).and(lazer_select::wanted().then(crate::skin::asset_dir).flatten()).and_then(|dir| std::thread::Builder::new().name("lazer-select-fonts".into()).spawn(move || Ok((lazer_select::read_fonts(&dir)?, lazer_select::read_fonts(&dir)?))).ok()),
            prebuilt: None,
            early,
            lazer_menu: None,
            stable_main,
            stable_pulse: 1.0,
            stable_ui: None,
            stable_bg: None,
            stable_bg_choice: None,
            stable_bg_tried: false,
            stable_cursor: None,
            beat: BeatSource::default(),
            levels: osu_audio::MusicLevels::default(),
            sample_levels: osu_audio::MusicLevels::default(),
            beat_of: None,
            hold_volume: 1.0,
            script_release: None,
            overlay_seen: false,
            want_options: None,
            want_listing: false,
            pending_present: None,
            lazer_failed: false,
            lazer_set: None,
            flow: Flow::new(lazer_select::wanted().then(crate::skin::asset_dir).flatten()),
            results_md5: String::new(),
            result_misses: Default::default(),
            comparisons: None,
            played_breakdown: None, played_stars: None,
            comparison_worker: results_comparisons::Worker::default(),
            opening_score: None,
            last_play: None,
            applied_offset_scores: std::rc::Rc::new(std::cell::RefCell::new(std::collections::HashSet::new())),
            pending_offset: None,
            offset_store: crate::offsets::OffsetStore::open(crate::offsets::OffsetStore::default_path()),
            loader_md5: String::new(),
            loader_siblings: Vec::new(),
            loader_osu: None,
            prepared_select: None,
            window_active: true,
            flow_engine: None,
            skin_override: None,
            applause: None,
            applause_prep: None,
            playlist: osu_lazer::music::Playlist::new(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as i32)),
            #[cfg(test)]
            cues: Vec::new(),
        }
    }

    /// The song-select data prepared beside `self.lib`'s open (`None` under Presentation=Stable, or after a swap
    /// that brought none): the first `build_lazer` takes it; any library swap replaces or clears it.
    pub(crate) fn set_prepared_select(&mut self, prepared: Option<crate::lazer_select::PreparedSelect>) {
        self.prepared_select = prepared;
    }

    /// The `.osu` bytes `build_loader` already read for `d`, once (see `loader_osu`).
    pub(crate) fn take_loader_osu(&mut self, d: DifficultyRef) -> Option<Vec<u8>> {
        match self.loader_osu.take() {
            Some((at, bytes)) if at == d => Some(bytes),
            _ => None,
        }
    }

    /// Whether the window shows lazer's song select now (Presentation=Lazer and the screen is built).
    fn lazer_on(&self) -> bool {
        self.lazer.is_some() && lazer_select::wanted()
    }

    /// The play has the window: the song list's search index is not needed until the menu is back.
    pub(crate) fn release_search_index(&mut self) {
        if let Some(l) = self.lazer.as_mut() { l.host.screen.model.release_index() }
    }

    /// A play is about to take the window: what only the menus draw is let go.
    pub(crate) fn rest_for_play(&mut self) {
        if let (Some(l), Some(host)) = (self.lazer.as_mut(), self.renderer.as_mut()) { l.rest(host) }
        crate::lazer_settings::rest();
    }

    /// Makes a released search index again on a thread, once a screen that leads to the song list shows (not on a retry's way to the next play).
    fn wake_search_index(&mut self) {
        if self.lazer_on() && !matches!(self.screens.screen(), Shown::Loader | Shown::Player) && let Some(l) = self.lazer.as_mut() {
            l.host.screen.model.rebuild_index();
            l.wake();
        }
    }

    /// Whether the main menu is the current screen.
    fn main_active(&self) -> bool {
        self.lazer_menu.is_some() && self.lazer_on() && self.screens.screen() == Shown::MainMenu
    }

    /// The main menu receives input while it is current.
    fn main_idle(&self) -> bool {
        self.screens.screen() == Shown::MainMenu
    }








    // lazer: OsuGame.cs OsuGame.ScreenChanged and PlayerLoader.cs PlayerLoader.prepareForRestart
    pub(crate) fn toolbar_wanted(&self) -> bool {
        self.lazer_on() && self.lazer_menu.as_ref().is_some_and(|m| match self.screens.screen() {
            Shown::MainMenu => m.toolbar_visible(),
            Shown::SongSelect | Shown::Results => true,
            Shown::Loader => self.screens.retries() == 0,
            _ => false,
        })
    }

    /// The toolbar's home button (`OsuGame.Home`): back to the main menu from song select or the results screen.
    pub(crate) fn go_home(&mut self) {
        match self.screens.screen() {
            Shown::Results => {
                self.retire_results();
                self.back_to_main();
            }
            Shown::SongSelect => self.back_to_main(),
            _ => {}
        }
    }

    // lazer: MainMenu.cs MainMenu.loadSongSelect / OnSuspending
    fn enter_select(&mut self) {
        self.start_stable_fade(StableFade::to_select);
        Self::moved(self.screens.enter_song_select());
        self.leaving = (!crate::settings::fast_mode()).then(Instant::now);
        self.select_arrives(false);
        // lazer: SongSelect.OnEntering `if (!music.IsPlaying) music.DuckMomentarily(0, silent at once, restored over 800 ms OutQuint)`: no abrupt start at the preview point
        if self.preview.playing.is_none() {
            crate::track_fx::duck_momentarily(0.0, osu_lazer::track_audio::song_select_enter_duck());
        }
        // song select loops its track from the restart point (`PrepareTrackForPreview(looping: true)`)
        self.preview.looping = true;
        if let Some(l) = self.lazer.as_mut() {
            l.host.mouse_move(self.cursor[0], self.cursor[1]);
        }
    }

    fn select_arrives(&mut self, resuming: bool) {
        self.select_leaving = None;
        self.stable_select_arrives();
        if let Some(l) = self.lazer.as_mut() {
            l.transition(true, resuming, false);
        }
    }

    fn select_leaves(&mut self, focus_selected: bool) {
        self.select_leaving = (!crate::settings::fast_mode()).then(Instant::now);
        if let Some(l) = self.lazer.as_mut() {
            l.transition(false, false, focus_selected);
        }
    }

    /// The beatmap listing's "go to the beatmap" (the check button of a downloaded card) for the set with
    /// this online id: song select opens (from the main menu, or the results screen) with that set's first
    /// difficulty selected. A set the library does not have yet waits in `pending_present` for the library
    /// reopen its import started (see `swap_library_prepared`).
    pub(crate) fn present_set(&mut self, online_id: u64) {
        self.opening_score = None;
        self.pending_present = Some(online_id);
        self.present_pending();
    }

    /// Applies a pending `present_set` request whose set this library has; a set it has not yet keeps the
    /// request (and still lands on song select), for the next library swap to apply.
    fn present_pending(&mut self) {
        let Some(online_id) = self.pending_present else { return };
        match present_difficulty(&self.lib, online_id) {
            Some(d) => {
                self.pending_present = None;
                self.go_to_select_for_present();
                self.select_presented(d);
            }
            None => self.go_to_select_for_present(),
        }
    }

    /// Song select for a present: from the main menu as Solo's click does, from the results screen as its
    /// Back does; already there (or on a screen a present cannot leave: the loader, a play) it stays.
    fn go_to_select_for_present(&mut self) {
        match self.screens.screen() {
            Shown::MainMenu => self.enter_select(),
            Shown::Results => {
                self.retire_results();
                Self::moved(self.screens.back());
                self.select_arrives(true);
            }
            _ => {}
        }
    }

    /// Makes the presented difficulty the selection on both lists (the stable menu's query gives way to
    /// it, as for every starting selection) and starts its preview, as a `BeatmapChanged` does.
    fn select_presented(&mut self, d: DifficultyRef) {
        let set_changed = self.lazer_set != Some(d.set.0 as u32);
        self.lazer_set = Some(d.set.0 as u32);
        self.scores_seen = (None, None, 0);
        self.list.menu.select(d);
        if let Some(l) = self.lazer.as_mut() {
            l.select(d.set.0 as u32, d.index as u16);
            l.beatmap_changed(Some((d.set.0 as u32, d.index as u16)));
        }
        if self.lazer.is_some() {
            self.preview.selected_lazer(d, set_changed);
        } else {
            self.preview.selected(d, set_changed);
        }
    }

    /// Back from the song select (Esc or the footer's Back): the main menu returns (`MainMenu.OnResuming`).
    fn back_to_main(&mut self) {
        self.pending_present = None;
        if self.screens.stable_main() && !self.lazer_on() {
            // The stable look's main menu: Esc from song select lands here (stable's Esc path).
            self.start_stable_fade(StableFade::to_main_menu);
            Self::moved(self.screens.home());
            return;
        }
        // lazer: OsuScreen.cs OsuScreen.OnExiting: song select plays the exit sound when it is the last screen before the main menu
        // (the results screen's own exit is not "arriving at the final destination" when Home purges the stack from there)
        if self.lazer_on() && self.lazer_menu.is_some() && matches!(self.screens.screen(), Shown::SongSelect | Shown::Results) {
            self.cue(osu_lazer::report::SCREEN_BACK);
        }
        if self.screens.screen() == Shown::SongSelect {
            self.select_leaves(false);
        }
        let Some(m) = self.lazer_menu.as_mut() else { return };
        self.leaving = None;
        Self::moved(self.screens.home());
        self.preview.looping = false;
        m.resume();
        m.mouse_move(self.cursor[0], self.cursor[1]);
        if let Some(l) = self.lazer.as_mut() {
            l.menu_bg_next();
        }
    }

    // ---- lazer's player loader and results screen (see `crate::lazer_flow`) ----

    /// Whether lazer's loader or results screen is on the window now.
    fn flow_active(&self) -> bool {
        // what is drawn follows the loader and results screens that are built (the flow's screen changes a frame earlier: it is the
        // incoming one while the window owner still has to attach the play or build the next loader)
        self.lazer_on() && self.flow.active()
    }

    /// The sound engine of the run, for the samples of the flow screens (the preview lets go of it when the play is prepared).
    fn flow_engine(&self) -> Option<Rc<AudioEngine>> {
        self.preview.engine.clone().or_else(|| self.flow_engine.clone())
    }

    // lazer: BeatmapOffsetControl.cs BeatmapOffsetControl.scoreChanged. A retry reuses
    // the loader, so misses alone leave its current reference alone, and a short play
    // never displaces an existing calibration graph. A new loader sees the last play.
    pub(crate) fn remember_attempt(&mut self, md5: &str, events: Vec<osu_lazer::results::data::HitEvent>, retry: bool) {
        use osu_lazer::results::stat_items::count_affecting_unstable_rate;
        if retry && let Some((_, _, previous)) = self.last_play.as_ref().filter(|(m, _, _)| m == md5) {
            let count = count_affecting_unstable_rate(&events);
            if count == 0 || (count < 50 && count_affecting_unstable_rate(previous) >= 50) {
                return;
            }
        }
        self.last_play = Some((md5.to_owned(), crate::scores::now_ms(), events));
    }

    /// lazer's `PlayerLoader` for `launch` replaces song select (the screen after a pick). `false`: it could not be built and the play
    /// starts straight away, as under the stable presentation.
    pub(crate) fn begin_loader(&mut self, loading: Loading) -> Result<(), Loading> {
        self.pending_present = None;
        if self.screens.screen() != Shown::Loader {
            return Err(loading);
        }
        if self.build_loader(loading.launch().clone()) {
            self.loader = Some(loading);
            Ok(())
        } else {
            Err(loading)
        }
    }

    /// The loader's screen for `launch`; `false` when it cannot be built.
    fn build_loader(&mut self, launch: Launch) -> bool {
        // A loader built for an earlier pick must not hand its bytes to this one.
        self.loader_osu = None;
        // The stable look's loading screen (the flow's Load/Start run behind it exactly as behind lazer's).
        if self.screens.stable_main() || crate::settings::presentation() == crate::settings::Presentation::Stable {
            let title = self.lib.difficulty(launch.difficulty).map(|(s, d)| format!("{} - {} [{}]", s.artist, s.title, d.name)).unwrap_or_default();
            let fast = crate::settings::fast_mode();
            self.stable_loader = Some(crate::stable_main::StableLoader::new(Instant::now(), title, fast));
            // Stable shows no loading screen for a ready map: the panels wipe off (the loader shows only if the load outlasts it).
            if !fast { self.list.menu.wipe.begin_out(); }
            self.flow_engine = self.preview.engine.clone();
            self.pending_offset = None;
            self.loader_md5.clear();
            self.loader_siblings.clear();
            return true;
        }
        if !self.lazer_on() {
            return false;
        }
        let Some(r) = self.renderer.as_ref() else { return false };
        let (w, h) = r.size();
        let settings = crate::settings::current();
        let skip = !settings.show_loader;
        let osu = self.lib.read_osu(launch.difficulty).ok();
        let Some((set, diff)) = self.lib.difficulty(launch.difficulty) else { return false };
        // Lazer files are content addressed. For a folder source the .osu
        // might have changed since the index was built, so use the bytes the play gets.
        let indexed = || diff.md5.as_ref().map(ToString::to_string);
        let md5 = indexed().filter(|_| set.source == osu_library::Source::Lazer)
            .or_else(|| osu.as_deref().map(osu_core::golden::md5_hex)).or_else(indexed).unwrap_or_default();
        let siblings = set.audio_siblings(launch.difficulty.index);
        let epilepsy = osu.as_deref().is_some_and(|b| String::from_utf8_lossy(&b[..b.len().min(16_384)]).lines().any(|l| l.trim() == "EpilepsyWarning: 1"));
        // The play's load reuses these bytes (see `take_loader_osu`) instead of reading the file again.
        self.loader_osu = osu.map(|b| (launch.difficulty, b));
        // the loader's `ModDisplay` icons, with each mod's extended information and marker (as in the play's HUD)
        let mods = crate::lazer_hud::hud_mods(&launch.mods, &launch.extras, launch.auto);
        let beatmap = osu_lazer::player_loader::LoaderBeatmap {
            title: set.title.to_string(),
            artist: set.artist.to_string(),
            difficulty_name: diff.name.to_string(),
            source: set.song_source.to_string(),
            mapper: set.creator.to_string(),
            stars: 0.0,
            epilepsy_warning: epilepsy,
            status: Default::default(),
            mods,
        };
        // lazer: PlayerLoader uses the selected difficulty with the active mods.
        let stars = self.lazer.as_ref().and_then(|l| l.cached_stars(&launch))
            .or(diff.star_rating).or_else(|| self.stars_seen.iter().rev().find(|u| u.at == launch.difficulty).map(|u| u.stars));
        // the cover of the metadata display: the set's picture, cut to the display's 300 x 60 at twice the size
        let file = if diff.background_file.is_empty() { set.difficulties.iter().map(|x| x.background_file.as_str()).find(|f| !f.is_empty()).unwrap_or("") } else { diff.background_file.as_str() };
        let cover = if skip || file.is_empty() {
            None
        } else {
            self.lib.read_file(launch.difficulty.set, file).ok()
                .and_then(|bytes| self.lazer.as_ref().and_then(|l| l.loader_cover(launch.difficulty.set, file, &bytes))
                    .or_else(|| crate::menu_images::prepare(&bytes, 600, 120)))
                .and_then(|px| osu_ui::Texture::from_rgba_large("cover", "beatmap", px, 600, 120, 2.0))
        };
        // The slider starts from the offset in force for the map: ours if saved, else lazer's own per-map
        // offset (`BeatmapInfo.UserSettings.Offset`, read-only from its library), else 0.
        let (lazer_offsets, _) = crate::offsets::LazerOffsets::load_cached();
        // a play may have saved offsets since the menu opened the file
        self.offset_store.refresh();
        let offset = crate::offsets::beatmap_offset(&md5, &lazer_offsets, &self.offset_store);
        let values = osu_lazer::player_loader::LoaderSettings {
            dim: f64::from(settings.dim),
            blur: f64::from(settings.blur),
            // lazer: AudioSettings.cs uses a double-valued volume slider with precision 0.01.
            // Widening 0.6f32 directly makes the default look like an override.
            hitsound_volume: (f64::from(settings.hitsound) * 100.0).round() / 100.0,
            // The practice client doesn't play storyboard or video tracks.
            show_storyboard: false,
            disable_clicks: settings.disable_mouse_buttons,
            beatmap_colours: settings.beatmap_colours,
            beatmap_skins: settings.beatmap_skins,
            // lazer: PlayerSettings/AudioSettings.cs binds the checkbox to `OsuSetting.BeatmapHitsounds` (ours: the setting, else lazer's game.ini)
            beatmap_hitsounds: settings.beatmap_hitsounds.unwrap_or_else(|| crate::lazer_settings::lazer_audio().beatmap_hitsounds),
            // lazer: BeatmapOffsetControl binds `OsuSetting.AutomaticallyAdjustBeatmapOffset` (ours: the setting, else lazer's game.ini)
            auto_adjust_offset: settings.auto_adjust_beatmap_offset.unwrap_or_else(|| crate::lazer_settings::lazer_audio().automatically_adjust_beatmap_offset),
            applied_offset_scores: self.applied_offset_scores.clone(),
            offset,
            ..Default::default()
        };
        // a scripted run has no focused window to wait for
        // lazer: PlayerLoader.cs PlayerLoader.OnResuming. The launch carries the current request.
        let quick = launch.quick_restart;
        let resuming = self.screens.retries() > 0;
        let config = osu_lazer::player_loader::LoaderConfig { skip_waiting: skip, fast: settings.fast_mode, require_active_window: self.args.menu_script.is_none(), quick_restart: quick, resuming, replay: launch.replay.is_some(), allow_offset_adjust: launch.replay.is_none(), ..Default::default() };
        if let Err(e) = self.flow.begin_loader([w as f32, h as f32], &beatmap, &values, config, cover, settings.dim) {
            crate::diag_warn!("lazer's player loader is unavailable, the play starts without it: {e}");
            return false;
        }
        if let Some(run) = self.flow.loader.as_mut() {
            // lazer: SongSelect.cs SongSelect.LogoSuspending releases the footer before the loader moves the logo.
            if !resuming && self.flow.results.is_none() && !config.fast && let Some(select) = self.lazer.as_ref() {
                run.arrive_from_select(select.host.logo_pose());
            }
            // lazer: PlayerLoader.cs PlayerLoader.LogoArriving retains the playing beatmap's beat sync provider.
            if !quick && !skip && let Some((_, bytes)) = &self.loader_osu {
                lazer_menu::set_points(&mut run.beat, Some(lazer_menu::parse_control_points(bytes)));
            }
            if let Some(v) = stars {
                run.set_stars(v);
            }
            run.set_window_active(self.window_active);
            run.mouse_move(self.cursor[0], self.cursor[1]);
            // `BeatmapOffsetControl.ReferenceScore`: the last play of this beatmap in this session
            if let Some((_, date_ms, events)) = self.last_play.as_ref().filter(|(m, _, _)| *m == md5) {
                run.set_reference_score(osu_lazer::player_loader::settings::ReferenceScore::from_events_with_id(events, (*date_ms).max(0) as u64));
            }
        }
        if self.flow.results.is_some() {
            // lazer: ResultsScreen.OnExiting: `if (!skipExitTransition) this.FadeOut(100)`
            if quick {
                self.comparisons = None;
                self.played_breakdown = None; self.played_stars = None;
                self.stop_applause();
                self.flow.drop_results();
            } else {
                self.retire_results();
            }
        } else if !resuming && self.select_leaving.is_none() {
            self.select_leaves(true);
        }
        self.flow_engine = self.preview.engine.clone();
        self.pending_offset = None;
        self.loader_md5 = md5;
        self.loader_siblings = siblings;
        true
    }

    pub(crate) fn inherit_retry_background(&mut self, level: f32, since: Instant) {
        if let Some(loader) = self.flow.loader.as_mut() {
            loader.inherit_player_dim(level, since.elapsed().as_secs_f64() * 1000.0);
        }
    }

    /// The loader pushed the play: the loader is done and the window goes to the play.
    pub(crate) fn loader_started(&mut self) -> Option<(crate::lazer_flow::LoaderRun, f64)> {
        // lazer: `PlayerLoader.OnSuspending` stops the track before removing its volume adjustment and its
        // filters, "to avoid a volume spike": the preview the loader filtered stops first, here.
        self.preview.suspend();
        crate::track_fx::loader_suspended();
        self.stable_loader = None;
        self.loader = None;
        self.loader_md5.clear();
        self.loader_siblings.clear();
        self.loader_osu = None;
        crate::settings::save_now();
        self.flow.take_loader()
    }

    /// The loader was left by Back: song select shows again and the preview music comes back.
    pub(crate) fn loader_cancelled(&mut self, kit: &mut Kit) {
        if let Some(host) = self.renderer.as_mut() { kit.loader_left(host) }
        self.stable_loader = None;
        self.flow.retire_loader();
        self.select_arrives(true);
        self.loader = None;
        self.loader_md5.clear();
        self.loader_siblings.clear();
        self.loader_osu = None;
        crate::settings::save_now();
        // lazer: `PlayerLoader.OnExiting`/`ContentOut` — the track never stopped, only its filters reopen
        // (their events reached `track_fx` with the leaving frame): a preview still installed here simply
        // carries on under song select. One that was let go (no loader, or a replaced engine) restarts.
        if !self.preview.still_playing() {
            self.preview.resume(kit.audio.clone());
            if let Some(d) = self.list.menu.selection() {
                self.preview.selected(d, true);
            }
        }
    }

    /// The prepared play is loaded: the loader may push it. (Again changes nothing.)
    pub(crate) fn player_loaded(&mut self) {
        if let Some(run) = self.flow.loader.as_mut() {
            run.player_loaded();
        }
        if let Some(l) = self.stable_loader.as_mut() {
            l.mark_loaded();
        }
    }

    /// The loader's share of loading the play behind it (`play`: once it is prepared), a little per frame.
    ///
    /// It waits while the play before still fades out (250 ms after a menu Retry): that play has lazer's HUD and playfield, and a kit
    /// without them would read both again, whose pictures stay for the run. The loader is not told the play is loaded either, so it
    /// cannot push it before they are back.
    pub(crate) fn load_behind_loader(&mut self, kit: &mut Kit, play: Option<&mut crate::app::App>) {
        if self.outgoing_player.is_some() { return }
        if (self.flow.loader.is_some() || self.stable_loader.is_some()) && let Some(host) = self.renderer.as_mut() {
            let until = Instant::now() + Duration::from_millis(2);
            kit.prewarm_loader_atlas(host);
            kit.step_skin_ahead(host, Some(until));
            if let Some(play) = play {
                play.warm_first_frame(kit, host);
                if play.loaded_behind_loader() { self.player_loaded() }
            }
        }
    }

    /// The results screen for a finished play (`new SoloResultsScreen(score)` pushed on the player's exit), with the map's other local
    /// scores as contracted panels.
    pub(crate) fn show_results(&mut self, handoff: ResultsHandoff, launch: Launch) -> bool {
        self.present_results(handoff, launch, None)
    }

    fn present_results(&mut self, handoff: ResultsHandoff, launch: Launch, saved: Option<Vec<osu_lazer::results::data::HitEvent>>) -> bool {
        self.comparisons = None;
        self.played_breakdown = None; self.played_stars = None;
        let Some(r) = self.renderer.as_ref() else { return false };
        let (w, h) = r.size();
        if !self.lazer_on() {
            return false;
        }
        let Some((set, diff)) = self.lib.difficulty(launch.difficulty) else { return false };
        let base = self.lazer.as_ref().and_then(|l| l.cached_base_stars(&handoff.record.md5));
        let stars = base.or(diff.star_rating).or_else(|| self.stars_seen.iter().rev().find(|u| u.at == launch.difficulty).map(|u| u.stars)).unwrap_or(0.0);
        let beatmap = osu_lazer::results::data::BeatmapDisplay {
            title: set.title.to_string(),
            title_unicode: set.title_unicode.to_string(),
            artist: set.artist.to_string(),
            artist_unicode: set.artist_unicode.to_string(),
            creator: set.creator.to_string(),
            difficulty_name: diff.name.to_string(),
            base_stars: stars,
            stars,
            online_id: 0,
            set_online_id: set.online_id.map_or(0, |o| o as i32),
            // lazer: BeatmapOnlineStatus.GrantsPerformancePoints (ranked or approved).
            // shortcut: osu-library keeps no online status, so a set with an online ID counts as ranked and one without (local only, as
            // lazer's `LocalOnly`) as unranked; a loved or graveyard map shows an undimmed pp row. Upgrade when the library reads
            // `BeatmapSetInfo.Status`.
            grants_performance_points: set.online_id.is_some_and(|o| o > 0),
        };
        let rec = &handoff.record;
        let classic = crate::settings::classic_score();
        let map = results_comparisons::MapSnapshot::new(handoff.map_bytes.clone());
        let played_path = crate::replays::path_of(rec);
        let chart_input = map.shared_bytes_for(rec);
        let mut played = results_comparisons::played_score(&handoff, &beatmap, &map, classic, saved, launch.replay.is_some(), &mut self.last_play);
        let (position, comparisons) = results_comparisons::ranked(crate::scores::records_for(&rec.md5), rec);
        played.position = Some(position);
        let mut replays = std::collections::HashSet::new();
        if played_path.is_some() {
            replays.insert(rec.date_ms.max(0) as u64);
        }
        let comparisons: Vec<_> = comparisons.take(20).map(|(position, record)| {
            let path = crate::replays::path_of(&record);
            if path.is_some() {
                replays.insert(record.date_ms.max(0) as u64);
            }
            results_comparisons::Input::read(record, position, path)
        }).collect();
        self.results_md5 = rec.md5.clone();
        self.result_misses = (played.id, handoff.misses);
        let rank = played.rank;
        if let Err(e) = self.flow.begin_results([w as f32, h as f32], played, Vec::new(), replays, launch.replay.is_some() || launch.auto, launch.auto) {
            crate::diag_warn!("lazer's results screen is unavailable: {e}");
            return false;
        }
        self.comparisons = self.comparison_worker.start(map, beatmap.clone(), handoff.od, comparisons);
        // lazer: the performance chart's and the played score's star rating calculations run in the background (the chart's spinner shows, the panel shows the stored rating, meanwhile)
        if base.is_none() || !rec.mods.is_empty() || (rec.rate - 1.0).abs() >= 1e-9 {
            self.played_stars = chart_input.as_ref().and_then(|bytes| results_comparisons::spawn_played_stars(rec.clone(), Arc::clone(bytes), beatmap.stars));
        }
        self.played_breakdown = chart_input.and_then(|bytes| results_comparisons::spawn_played_breakdown(rec.clone(), bytes));
        if let Some(run) = self.flow.results.as_mut() {
            run.track_primary_total(crate::lazer_flow::results_totals(rec), classic);
            run.set_collections(&self.results_md5, &lazer_select::current_collections(&self.lib));
            run.mouse_move(self.cursor[0], self.cursor[1]);
        }
        self.flow_engine = self.preview.engine.clone();
        self.prepare_applause(rank);
        true
    }

    fn applause_skin(&self) -> Option<String> {
        self.skin_override.map(str::to_owned).or_else(|| crate::settings::current().skin)
    }

    fn prepare_applause(&mut self, rank: osu_lazer::results::data::ScoreRank) {
        self.applause_prep = None;
        if rank < osu_lazer::results::data::ScoreRank::B { return }
        let Some(engine) = self.flow_engine() else { return };
        let skin = self.applause_skin();
        if skin.as_deref().is_some_and(|s| s.trim().eq_ignore_ascii_case("argon")) { return }
        let decode = engine.ui_sample_decoder();
        let (tx, ready) = channel();
        let choice = skin.clone();
        let work = move || {
            let result = crate::legacy::pick(choice.as_deref()).ok().flatten().and_then(|p| {
                let layers: Vec<_> = std::iter::once(&p.user).chain(p.fallback.as_ref()).collect();
                crate::beat_sounds::skin_sample("applause", &layers, |key, bytes| {
                    decode(bytes).map(|s| (key.to_owned(), s))
                })
            });
            let _ = tx.send(result);
        };
        if std::thread::Builder::new().name("results-applause".into()).spawn(work).is_ok() {
            self.applause_prep = Some(ApplausePrep { skin, ready });
        }
    }

    pub(crate) fn results_unavailable(&mut self) {
        self.comparisons = None;
        self.played_breakdown = None; self.played_stars = None;
        Self::moved(self.screens.results_unavailable());
        self.select_arrives(true);
    }

    // lazer: ResultsScreen.cs ResultsScreen.OnExiting and PlayApplause
    fn stop_applause(&mut self) {
        if let Some((audio, id)) = self.applause.take() {
            audio.stop_sample(id);
        }
    }

    fn play_applause(&mut self, rank: osu_lazer::results::data::ScoreRank) {
        use osu_lazer::results::data::ScoreRank;
        if self.screens.screen() != Shown::Results { return }
        self.stop_applause();
        let Some(engine) = self.flow_engine() else { return };
        let prep = self.applause_prep.take();
        let from_skin = if rank >= ScoreRank::B {
            let skin = self.applause_skin();
            match prep.filter(|p| p.skin == skin).and_then(|p| p.ready.try_recv().ok()) {
                Some(Some(sound)) => sound.map(|(key, sample)| engine.register_ui_sample(&key, sample)).transpose().ok(),
                Some(None) => None,
                // A skin change or an early skip can precede the worker. Preserve the skin's choice.
                None => crate::legacy::pick(skin.as_deref()).ok().flatten().and_then(|p| {
                    let layers: Vec<_> = std::iter::once(&p.user).chain(p.fallback.as_ref()).collect();
                    crate::beat_sounds::skin_sample_id(&engine, "applause", &layers)
                }),
            }
        } else { None };
        let id = from_skin.unwrap_or_else(|| self.lazer.as_mut()?.samples.id_of(&engine, rank.applause_sample()));
        if let Some(id) = id {
            engine.play_sample(id, 0.8);
            self.applause = Some((engine, id));
        }
    }

    fn retire_results(&mut self) {
        self.applause_prep = None;
        self.stop_applause();
        self.comparisons = None; self.played_breakdown = None; self.played_stars = None;
        self.flow.retire_results();
    }

    // lazer: Player.cs Player.OnSuspending and ResultsScreen.cs ResultsScreen.OnEntering
    pub(crate) fn start_results_transition(&mut self, mut player: crate::frame::OutgoingPlayer) {
        if !player.fast {
            if let Some(select) = self.lazer.as_mut() {
                select.inherit_player_blur(player.background_blur);
            }
            if let Some(results) = self.flow.results.as_mut() {
                results.inherit_player_dim(player.background_level);
            }
        }
        player.since = Instant::now();
        self.outgoing_player = Some(player);
    }

    pub(crate) fn inherit_overlay_pointer(&mut self, pos: [f32; 2]) {
        self.cursor = pos;
    }

    // lazer: SongSelect.cs SongSelect.OnResuming, MusicController.cs MusicController.Play
    pub(crate) fn resume_play_track(&mut self, track: Option<(DifficultyRef, f64)>) {
        if let Some((d, restart)) = track && self.list.menu.selection() == Some(d) {
            self.preview.continue_player(d, restart);
        }
        if self.screens.screen() == Shown::SongSelect && let Some(l) = self.lazer.as_mut() {
            l.host.mouse_move(self.cursor[0], self.cursor[1]);
        }
    }

    pub(crate) fn start_overlay_exit(&mut self, outgoing: Option<crate::frame::OutgoingPlayer>) {
        if let Some(mut player) = outgoing {
            player.since = Instant::now();
            self.outgoing_player = Some(player);
        }
    }

    pub(crate) fn take_finished_player(&mut self) -> Option<crate::frame::OutgoingPlayer> {
        if self.outgoing_player.as_ref().is_some_and(crate::frame::OutgoingPlayer::finished) { self.reclaim_player() } else { None }
    }

    /// The play that fades out, faded or not: a new play wants its drawables, or nothing shows it.
    pub(crate) fn reclaim_player(&mut self) -> Option<crate::frame::OutgoingPlayer> {
        let player = self.outgoing_player.take()?;
        if let Some(host) = &mut self.renderer {
            host.clear_slider_meshes();
        }
        Some(player)
    }

    /// One frame of the loader or the results screen, and what it asks for.
    fn update_flow(&mut self) {
        // The stable look's loading screen: ask for the play once, hand over when it is loaded (and shown long
        // enough). The flow's Load/Start then run exactly as behind lazer's loader.
        if self.stable_loader.is_some() {
            let now = Instant::now();
            let (ask, ready) = {
                let l = self.stable_loader.as_ref().expect("checked above");
                (!l.asked(), l.ready(now, self.window_active || self.args.menu_script.is_some()))
            };
            if ready {
                self.loader_action(crate::lazer_flow::LoaderAction::Ready);
            } else if ask {
                let _ = self.stable_loader.as_mut().expect("checked above").take_prepare();
                self.loader_action(crate::lazer_flow::LoaderAction::Prepare);
            }
            return;
        }
        let Some(r) = self.renderer.as_mut() else { return };
        let (w, h) = r.size();
        if let (Shown::Results, Some(run)) = (self.screens.screen(), self.flow.results.as_mut()) {
            run.set_classic_score(crate::settings::classic_score());
            if let Some(load) = self.comparisons.as_ref()
                && !load.update(|row| run.add_comparison(row.score, row.totals))
            {
                self.comparisons = None;
            }
            if let Some(stars) = results_comparisons::poll_played_stars(&mut self.played_stars) { run.set_stars(stars); }
            // `computePerformance`'s continuation: `setPerformance` (a failed calculation leaves the spinner, as lazer's)
            if let Some(rx) = self.played_breakdown.as_ref() {
                match rx.try_recv() {
                    Ok(Some(breakdown)) => {
                        run.set_performance(breakdown);
                        self.played_breakdown = None;
                    }
                    Ok(None) | Err(std::sync::mpsc::TryRecvError::Disconnected) => self.played_breakdown = None,
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                }
            }
        } else {
            self.comparisons = None;
            self.played_breakdown = None; self.played_stars = None;
        }
        if let Some(l) = self.lazer.as_mut() {
            // lazer: `PlayerLoader.BACKGROUND_BLUR` and `ResultsScreen.BACKGROUND_BLUR`
            let blur = match (self.flow.results.as_ref(), self.screens.screen()) {
                (Some(r), _) => r.blur(),
                (None, Shown::Results) => osu_lazer::song_select::background::RESULTS_BLUR,
                _ => self.flow.loader.as_ref().map_or(osu_lazer::song_select::background::LOADER_BLUR, |l| l.blur()),
            };
            l.set_flow_blur(blur);
            l.pump_picture(r);
        }
        let loader = self.flow.loader.as_mut().map(|run| {
            self.preview.update_beat(&mut run.beat, &mut self.levels);
            run.resize(w as f32, h as f32);
            run.frame()
        });
        // lazer: `HotkeyRetryOverlay`'s black box follows the hold's `Progress` (`HoldToConfirmOverlay`)
        let fill = self.retry_hold.progress_with(self.start.elapsed().as_secs_f64() * 1000.0, crate::settings::hold_delay());
        let results = self.flow.results.as_mut().map(|run| {
            run.resize(w as f32, h as f32);
            run.set_hotkey_retry_progress(fill);
            run.frame()
        });
        for a in loader.into_iter().flatten() {
            self.loader_action(a);
        }
        for a in results.into_iter().flatten() {
            self.results_action(a);
        }
        // lazer: `HoldToConfirmOverlay` fires `Action` once the hold is full (`player.Restart(true)`: the same map again), and fades the
        // sound with its progress
        let now = self.start.elapsed().as_secs_f64() * 1000.0;
        if self.screens.screen() != Shown::Results || !self.flow.results.as_ref().is_some_and(|r| r.has_hotkey_retry()) {
            self.retry_hold = crate::play_keys::RetryHold::default();
        } else if self.retry_hold.fired_with(now, crate::settings::hold_delay()) {
            let built = self.screens.retry(true);
            self.ask(built);
        }
        crate::track_fx::set_hold_progress(Some(self.retry_hold.progress_with(now, crate::settings::hold_delay())).filter(|p| *p > 0.0));
    }

    /// A screen's own sound (`OsuScreen`'s exit sound, song select's confirm sound) on the sample path of the lazer screens.
    fn cue(&mut self, name: &str) {
        self.flow_sample(&osu_lazer::song_select::host::HostSample { name: name.to_string(), frequency: 1.0, volume: 1.0, balance: 0.0 });
    }

    /// lazer: OsuScreen.cs OsuScreen.OnExiting: a play left by Back (the pause or fail overlay's Quit, the hold-to-exit button, Esc)
    /// plays the exit sound. A play that ended into the results (`ValidForResume = false`), a retry (`PlayExitSound => !isRestarting`)
    /// and a play that failed to start do not come here.
    pub(crate) fn play_left_by_back(&mut self) {
        if self.lazer_on() {
            self.cue(osu_lazer::report::SCREEN_BACK);
        }
    }

    fn flow_sample(&mut self, s: &osu_lazer::song_select::host::HostSample) {
        #[cfg(test)]
        self.cues.push(s.name.clone());
        let engine = self.flow_engine();
        if let (Some(l), Some(e)) = (self.lazer.as_mut(), engine) {
            l.samples.play(&e, s);
        }
    }

    /// Saves the loader's beatmap offset the moment it changes, to our own per-map store: lazer's
    /// `BeatmapOffsetControl.currentChanged` writes the beatmap's user settings at once (Back cannot lose it).
    // lazer: BeatmapOffsetControl.cs currentChanged -> writeOffsetToBeatmap (every difficulty of the set
    // sharing the audio: `AudioEquals` compares the audio file).
    fn save_loader_offset(&mut self, ms: f64) {
        if self.loader_md5.is_empty() {
            return;
        }
        self.offset_store.set_for_audio(&self.loader_md5, &self.loader_siblings, ms);
        // Written now (one write for the whole set), not when the menu next idles: Back may come at once.
        self.offset_store.flush();
    }

    fn loader_action(&mut self, a: LoaderAction) {
        match a {
            LoaderAction::Prepare => {
                if let Some(t) = self.loader.as_ref() {
                    let built = self.screens.loader_prepare(t);
                    self.ask(built);
                }
            }
            LoaderAction::Ready => {
                if let Some(t) = self.loader.take() {
                    let built = self.screens.loader_ready(t);
                    self.ask(built);
                }
            }
            LoaderAction::Back => {
                if let Some(t) = self.loader.take() {
                    let built = self.screens.loader_back(t);
                    self.ask(built);
                }
            }
            LoaderAction::Sound(s) => self.flow_sample(&s),
            LoaderAction::Offset(ms) => {
                self.pending_offset = Some(ms);
                self.save_loader_offset(ms);
            }
            LoaderAction::OpenGlobalOffset => self.want_options = Some(OptionsTarget::AudioOffset),
            // lazer: PlayerLoader's `volumeAdjustment` on the track and its `lowPassFilter` / `highPassFilter` on the track mixer
            LoaderAction::TrackVolume { value, duration, easing } => crate::track_fx::loader_volume(value, duration, easing),
            LoaderAction::TrackFilter(request) => crate::track_fx::loader_filter(request),
            LoaderAction::Blur(v) => {
                crate::settings::update_live(|s| s.blur = v as f32);
            }
            LoaderAction::Dim(v) => {
                crate::settings::update_live(|s| s.dim = v as f32);
                if let Some(run) = self.flow.loader.as_mut() {
                    run.set_user_dim(v as f32);
                }
            }
            // lazer: DrawableRuleset binds its gameplay mixer to HitsoundVolume; the play reads the setting live (`App::play_sounds`)
            LoaderAction::HitsoundVolume(v) => {
                crate::settings::update_live(|s| s.hitsound = v as f32);
            }
            LoaderAction::BeatmapSkins(b) => {
                crate::settings::update_live(|s| s.beatmap_skins = b);
            }
            LoaderAction::BeatmapColours(b) => {
                crate::settings::update_live(|s| s.beatmap_colours = b);
            }
            LoaderAction::BeatmapHitsounds(b) => {
                crate::settings::update_live(|s| s.beatmap_hitsounds = Some(b));
            }
            LoaderAction::DisableClicks(b) => {
                crate::settings::update_live(|s| s.disable_mouse_buttons = b);
            }
            LoaderAction::AdjustVolume { delta, precise } => self.main_action(MenuAction::AdjustVolume { delta, precise }),
        }
    }

    // Only osu-rs's own overlay file is writable. A failed save restores the state on disk.
    fn save_collection(&mut self, change: osu_lazer::song_select::collections::CollectionChange, results: bool) {
        if let Err(e) = crate::own_collections::apply_change(change) {
            self.screens.notice = Some(crate::notice::Notice::new(format!("Could not save the collections: {e}")));
            if let Some(run) = self.flow.results.as_mut() {
                run.set_collections(&self.results_md5, &lazer_select::current_collections(&self.lib));
            }
        } else if !results {
            return;
        }
        if let Some(l) = self.lazer.as_mut() {
            l.refresh_collections();
        }
    }

    fn results_action(&mut self, a: ResultsAction) {
        match a {
            ResultsAction::CollectionsChanged(change) => self.save_collection(change, true),
            ResultsAction::Sound(s) => self.flow_sample(&s),
            ResultsAction::Applause(rank) => self.play_applause(rank),
            ResultsAction::Back => {
                self.retire_results();
                Self::moved(self.screens.back());
                self.select_arrives(true);
            }
            // `ReplayDownloadButton`'s action for a local replay: the replay player for that score
            ResultsAction::WatchReplay(id) => self.watch_replay(id as i64),
            // `ResultsScreen.OnRetry`: the same map again through the loader (the results stay up until the loader replaces them)
            ResultsAction::Retry => {
                let built = self.screens.retry(false);
                self.ask(built);
            }
        }
    }

    /// lazer: `OsuGame.PresentScore(score, ScorePresentType.Gameplay)`: the replay of the score saved at `date_ms` for the difficulty of the
    /// results on show, played back through the loader.
    fn watch_replay(&mut self, date_ms: i64) {
        let Some(base) = self.screens.launch().cloned() else { return };
        let Some(rec) = crate::scores::records_for(&self.results_md5).into_iter().find(|r| r.date_ms == date_ms) else { return };
        self.start_saved_replay(&rec, base.difficulty);
    }

    /// What starts the replay of `rec` on `difficulty`: the file's mods and speed, the file as the input.
    fn replay_launch(&self, rec: &crate::scores::ScoreRecord, difficulty: osu_library::DifficultyRef) -> Result<Launch, String> {
        let path = crate::replays::path_of(rec).ok_or("this score has no replay file")?;
        let replay = crate::replays::read(&path)?;
        if !replay.beatmap_md5.eq_ignore_ascii_case(&rec.md5) {
            return Err("The replay belongs to a different beatmap revision.".into());
        }
        let setup = crate::replays::setup_of(&replay)?;
        Ok(Launch { difficulty, rate: setup.mods.rate, mods: setup.mods, extras: setup.extras, auto: false, replay: Some(path), practice: None, quick_restart: false })
    }

    /// A click on a row of song select's local ranking: lazer presents that score's results (`SoloResultsScreen`), whose replay button
    /// watches the replay.
    fn open_clicked_scores(&mut self) {
        if self.screens.screen() != Shown::SongSelect {
            self.opening_score = None;
            return;
        }
        let scores = self.lazer.as_mut().map(|l| l.take_score_clicks()).unwrap_or_default();
        if let Some(id) = scores.last() {
            self.watch_score(id);
        }
        let Some(pending) = &self.opening_score else { return };
        if self.list.menu.selection() != pending.selected {
            self.opening_score = None;
            return;
        }
        match pending.result.try_recv() {
            Ok(score) => self.finish_saved_score(score),
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.opening_score = None;
                self.screens.tell("Could not load the saved score.");
            }
        }
    }

    /// Both paths out of the local ranking require the exact revision that was played. Opening the results
    /// checks it on the `saved-score` worker (`results_comparisons::load_saved`), watching the replay here.
    fn selected_score(&mut self, id: &ScoreId) -> Option<(crate::scores::ScoreRecord, DifficultyRef)> {
        if self.screens.screen() != Shown::SongSelect {
            return None;
        }
        let rec = crate::scores::records_for(&id.md5).into_iter().find(|r| r.date_ms == id.date_ms)?;
        let read_revision = |d| {
            let bytes = self.lib.read_osu(d).ok()?;
            (osu_core::golden::md5_hex(&bytes) == id.md5.as_ref()).then_some(d)
        };
        let revision = self.list.menu.selection().and_then(read_revision).or_else(|| {
            let (set, index) = lazer_select::find_md5(&self.lib, &id.md5)?;
            read_revision(osu_library::DifficultyRef { set: osu_library::SetId(set as usize), index: index as usize })
        });
        let Some(d) = revision else {
            self.screens.tell("The beatmap revision for this score is unavailable.");
            return None;
        };
        Some((rec, d))
    }

    /// lazer: BeatmapLeaderboardWedge.cs ShowReplay -> SongSelect.cs ISongSelect.PresentScore (Gameplay).
    fn watch_score_replay(&mut self, id: &ScoreId) {
        self.opening_score = None;
        let Some((rec, difficulty)) = self.selected_score(id) else { return };
        self.start_saved_replay(&rec, difficulty);
    }

    fn start_saved_replay(&mut self, rec: &crate::scores::ScoreRecord, difficulty: DifficultyRef) {
        match self.replay_launch(rec, difficulty) {
            Ok(launch) => {
                let built = self.screens.watch_replay(launch);
                self.ask(built);
            }
            Err(e) => self.screens.tell(e),
        }
    }

    /// Opens the results of the saved play identified by the clicked row, once its worker has read and judged it.
    fn watch_score(&mut self, id: &ScoreId) {
        if self.screens.screen() != Shown::SongSelect {
            return;
        }
        self.opening_score = None;
        let Some(rec) = crate::scores::records_for(&id.md5).into_iter().find(|r| r.date_ms == id.date_ms) else { return };
        match results_comparisons::load_saved(Arc::clone(&self.lib), self.list.menu.selection(), rec) {
            Ok(pending) => self.opening_score = Some(pending),
            Err(e) => self.screens.tell(format!("Could not open the saved score: {e}")),
        }
    }

    fn finish_saved_score(&mut self, score: Option<results_comparisons::SavedScore>) {
        self.opening_score = None;
        let Some(results_comparisons::SavedScore { difficulty, handoff, events }) = score else {
            self.screens.tell("The beatmap revision for this score is unavailable.");
            return;
        };
        if self.screens.screen() != Shown::SongSelect || !crate::scores::records_for(&handoff.record.md5).iter().any(|r| r.date_ms == handoff.record.date_ms) {
            return;
        }
        let launch = Launch { difficulty, mods: osu_core::Mods::none(), extras: crate::mod_extras::ModExtras::default(), rate: 1.0, auto: false, replay: None, practice: None, quick_restart: false };
        if let Ok(Build::Results(l)) = self.screens.show_score(launch) {
            // lazer: ISongSelect.PresentScore pushes SoloResultsScreen and suspends song select.
            if self.present_results(handoff, l, Some(events)) {
                self.select_leaves(true);
            } else if self.screens.screen() == Shown::Results {
                self.results_unavailable();
            }
        }
    }



    /// Reads the control points of the selected map's file when the selection changed (the menu music's beat). Returns the new map's title
    /// and artist for the song ticker.
    fn sync_beat(&mut self) -> Option<(String, String)> {
        let sel = self.preview.requested.or_else(|| self.list.menu.selection());
        if sel == self.beat_of {
            return None;
        }
        self.beat_of = sel;
        let points = sel.and_then(|d| self.lib.read_osu(d).ok()).map(|b| lazer_menu::parse_control_points(&b));
        lazer_menu::set_points(&mut self.beat, points);
        sel.and_then(|d| self.lib.difficulty(d)).map(|(set, _)| (set.title.to_string(), set.artist.to_string()))
    }

    /// One frame of lazer's main menu: the beat of the preview music, the screen, and what it asks for.
    fn update_main(&mut self) {
        let Some(mut m) = self.lazer_menu.take() else { return };
        if let Some((at, key)) = self.script_release
            && Instant::now() >= at
        {
            self.script_release = None;
            m.key(key, false);
        }
        if let Some((title, artist)) = self.sync_beat() {
            m.set_song(&title, &artist);
        }
        self.preview.update_beat(&mut self.beat, &mut self.levels);
        // the welcome piano's own levels, at the voice's real mixer position; the watch ends with the intro
        match self.preview.engine.as_ref() {
            Some(e) if m.wants_sample_levels() => {
                e.sample_levels(&mut self.sample_levels);
                m.set_sample_levels(&self.sample_levels);
            }
            Some(e) if self.sample_levels.active => {
                e.watch_sample(None);
                self.sample_levels = osu_audio::MusicLevels::default();
                m.set_sample_levels(&self.sample_levels);
            }
            _ => {}
        }
        let Some(r) = self.renderer.as_mut() else {
            self.lazer_menu = Some(m);
            return;
        };
        let (w, h) = r.size();
        let mut t = Instant::now();
        m.resize(w as f32, h as f32);
        crate::hub::startup_lap("update_main: menu resize", &mut t);
        if let Some(l) = self.lazer.as_mut() {
            l.pump_menu_picture(r);
        }
        crate::hub::startup_lap("update_main: pump_menu_picture", &mut t);
        let actions = m.frame_with_activity(&self.beat, self.window_active || self.args.menu_script.is_some());
        crate::hub::startup_lap("update_main: menu frame", &mut t);
        self.lazer_menu = Some(m);
        for a in actions {
            self.main_action(a);
        }
    }

    fn main_action(&mut self, a: MenuAction) {
        match a {
            MenuAction::Solo => {
                if self.main_idle() {
                    self.enter_select();
                }
            }
            MenuAction::Settings => self.want_options = Some(OptionsTarget::Default),
            MenuAction::BeatmapListing => self.want_listing = true,
            // lazer: `IntroScreen.OnResuming`: the track no longer loops or changes, and fades out over the goodbye
            MenuAction::ExitStarted => {
                self.preview.looping = false;
                self.preview.ended = false;
                self.preview.outro = Some(Instant::now());
                self.preview.outro_voice = crate::settings::menu_voice();
                self.preview.apply_volumes();
            }
            MenuAction::Exit => self.exit = Some(self.screens.quit()),
            MenuAction::Sound(s) => {
                if let (Some(m), Some(e)) = (self.lazer_menu.as_mut(), self.preview.engine.as_ref()) {
                    m.samples.play(e, &s);
                }
            }

            // lazer: `ScrollAdjustsVolume` -> `VolumeOverlay.Adjust(IncreaseVolume, delta, precise)`
            MenuAction::AdjustVolume { delta, precise } => {
                let window = self.renderer.as_ref().map_or([1280.0, 720.0], |r| {
                    let (w, h) = r.size();
                    [w as f32, h as f32]
                });
                crate::lazer_volume::adjust(osu_lazer::volume::VolumeAction::IncreaseVolume, delta, precise, window);
            }
            MenuAction::HoldVolume(v) => {
                self.hold_volume = v;
                self.preview.hold = v;
                self.preview.apply_volumes();
            }
            // lazer: `IntroScreen` plays "Intro/welcome" and starts the track 600 ms later, 2.6 s ahead of its preview point, fading it in
            MenuAction::IntroStarted(kind) => {
                use osu_lazer::main_menu::intro_any::IntroKind;
                // lazer: IntroScreen.StartTrack uses the track actually picked at load, including the empty-library fallback.
                let themed = self.preview.requested.is_some_and(|d| d.set.0 >= self.lib.sets().len());
                // lazer: IntroCircles / IntroWelcome / IntroTriangles `MenuVoice` samples (the themed triangles have none)
                let voices = intro_welcome_samples(kind, themed, crate::settings::menu_voice());
                if let (Some(m), Some(e)) = (self.lazer_menu.as_mut(), self.preview.engine.clone()) {
                    for name in voices {
                        m.samples.play(&e, &osu_lazer::song_select::host::HostSample { name: (*name).into(), frequency: 1.0, volume: 1.0, balance: 0.0 });
                    }
                    // lazer: `IntroWelcome.LogoArriving` adds the piano channel's amplitudes to the logo visualiser
                    if kind == IntroKind::Welcome {
                        e.watch_sample(m.samples.id_of(&e, "Intro/Welcome/welcome_piano"));
                    }
                }
                // when `StartTrack` runs: IntroCircles / non-themed triangles after `TRACK_START_DELAY`, the themed welcome with the menu load
                let delay = match (kind, themed) {
                    (IntroKind::Circles, _) | (IntroKind::Triangles, false) => INTRO_TRACK_DELAY_MS,
                    (IntroKind::Welcome, true) => osu_lazer::main_menu::intro_welcome::STEP_TWO_MS as u64,
                    _ => 0,
                };
                let when = (delay > 0).then(|| Instant::now() + Duration::from_millis(delay));
                if themed {
                    // `StartTrack`: `Track.Restart()`
                    self.preview.plan_next(TrackStart::Zero, when, None);
                } else {
                    self.preview.plan_next(TrackStart::Preview(-INTRO_TRACK_LEAD_MS), when, Some((INTRO_TRACK_LEAD_MS, true)));
                }
                // `IntroWelcome`: the track loops for as long as the intro's screen is below (`Track.Looping = true`)
                self.preview.looping = kind == IntroKind::Welcome;
            }
            MenuAction::IntroFinished => {
                crate::say!("startup: interactive main menu {:.0} ms after process start", crate::hub::since_start_ms());
                crate::diag::session_set("interactive_menu_ms", serde_json::json!(crate::hub::since_start_ms().round()));
                // lazer: `MusicController` plays the track to its end; the next one then starts from 0 (`IntroWelcome` loops forever)
                let kind = self.lazer_menu.as_ref().map(|m| m.intro_kind());
                self.preview.looping = kind == Some(osu_lazer::main_menu::intro_any::IntroKind::Welcome);
                // the goodbye's sample is read now, so the exit does not stall on it
                if let (Some(m), Some(e), Some(kind)) = (self.lazer_menu.as_mut(), self.preview.engine.clone(), kind) {
                    m.samples.preload(&e, kind.seeya_sample());
                }
            }
        }
    }



    /// Makes lazer's song select and main menu (the slow part of the first screen: ~250 ms of trees and pictures).
    fn build_lazer(&mut self, size: [f32; 2]) -> Result<(LazerSelect, LazerMenu), String> {
        let assets = crate::skin::asset_dir().ok_or("no .assets/lazer folder")?;
        let (fonts, menu) = match self.early.take() {
            Some(e) => e,
            None => {
                let (fonts, menu_fonts) = match self.lazer_fonts.take() {
                    Some(h) => h.join().map_err(|_| "the font thread stopped".to_string())??,
                    None => (lazer_select::read_fonts(&assets)?, lazer_select::read_fonts(&assets)?),
                };
                (fonts, LazerMenu::new(menu_fonts, &assets, size))
            }
        };
        Ok((LazerSelect::new_prepared(Arc::clone(&self.lib), fonts, assets, size, self.prepared_select.take()), menu))
    }

    /// Builds the lazer screens at the window's size before the renderer exists: the window thread would otherwise wait
    /// ~300 ms for the GPU driver doing nothing. `ensure_lazer` takes the result at `attach`. A failure is left for
    /// `ensure_lazer` to report.
    pub(crate) fn prebuild_lazer(&mut self, size: [f32; 2]) {
        if self.lazer.is_some() || self.lazer_failed || self.prebuilt.is_some() || !lazer_select::wanted() {
            return;
        }
        self.prebuilt = self.build_lazer(size).ok();
    }

    /// Builds lazer's song select the first time it is wanted and the renderer is there.
    pub(crate) fn has_skin_cursor(&self) -> bool {
        self.stable_cursor.is_some()
    }

    fn ensure_lazer(&mut self) {
        // The presentation switch, both ways. To Stable: the stable main menu becomes the one under the current
        // screen (from Intro or a main menu it is also the screen on show; from song select the player stays there
        // and Esc now has somewhere to go). Lazer's screens are kept suspended, not dropped. Back to Lazer:
        // `stable_main` clears at once, so the kept lazer screens are simply current again (and a lazer main menu
        // that was never built joins the current screen without replaying startup).
        if crate::settings::presentation() == crate::settings::Presentation::Stable {
            if !self.screens.stable_main() {
                if self.screens.screen() != Shown::Intro {
                    self.stable_main.open_now(Instant::now());
                    self.stable_main.take_welcome();
                }
                match self.screens.screen() {
                    Shown::Intro | Shown::MainMenu => Self::moved(self.screens.stable_main_ready()),
                    _ => self.screens.set_stable_main(true),
                }
            }
            if self.screens.stable_main() {
                self.ensure_stable_main_art();
                return;
            }
        } else if self.screens.stable_main() {
            self.screens.set_stable_main(false);
            self.stable_fade = None;
            self.leaving = None;
            self.select_leaving = None;
            if self.screens.screen() == Shown::MainMenu
                && let Some(l) = self.lazer.as_mut()
                && l.menu_bg.active_target().is_none()
            {
                // No startup intro to cover an in-flight decode on this path.
                l.menu_bg.reset();
                l.menu_bg.set_first_load_async(false);
            }
            if let Some(m) = self.lazer_menu.as_mut() {
                m.skip_intro();
                if self.screens.screen() == Shown::MainMenu {
                    m.restore_presentation(&self.beat, self.cursor);
                }
            }
            if self.screens.screen() == Shown::SongSelect && let Some(l) = self.lazer.as_mut() {
                if let Some(d) = self.list.menu.selection() { l.select(d.set.0 as u32, d.index as u16); }
                l.transition(true, true, false);
            }
        }
        // the stable list is the song select when no lazer screen is wanted or they could not be built
        if self.screens.screen() == Shown::Intro && (self.lazer_failed || !lazer_select::wanted()) {
            Self::moved(self.screens.song_select_ready());
        }
        if self.lazer.is_some() || self.lazer_failed || !lazer_select::wanted() {
            return;
        }
        let Some(r) = self.renderer.as_ref() else { return };
        let (w, h) = r.size();
        let mut t = Instant::now();
        let built = match self.prebuilt.take() {
            Some(p) => Ok(p),
            None => self.build_lazer([w as f32, h as f32]),
        };
        lap("ensure_lazer: screens (prebuilt taken or built)", &mut t);
        match built {
            Ok((mut l, mut menu)) => {
                let startup = self.screens.screen() == Shown::Intro;
                if !startup {
                    menu.skip_intro();
                    if self.screens.screen() == Shown::MainMenu {
                        l.menu_bg.set_first_load_async(false);
                        menu.restore_presentation(&self.beat, self.cursor);
                    }
                    self.flow = Flow::new(crate::skin::asset_dir());
                }
                self.scores_seen = (None, None, 0);
                // the ratings that came before this screen existed
                l.apply_stars(&self.stars_seen);
                let kind = menu.intro_kind();
                l.set_menu_intro_welcome(kind == osu_lazer::main_menu::intro_any::IntroKind::Welcome);
                self.lazer_menu = Some(menu);
                self.leaving = None;
                if startup {
                    Self::moved(self.screens.main_menu_ready());
                    self.preview.looping = false;
                    self.select_random_start();
                } else if self.screens.screen() == Shown::SongSelect {
                    l.transition(true, true, false);
                }
                lap("ensure_lazer: stars, random start", &mut t);
                let highlight = self.list.menu.selection();
                if let Some(d) = highlight {
                    l.select(d.set.0 as u32, d.index as u16);
                }
                lap("ensure_lazer: select", &mut t);
                if startup && (crate::settings::menu_music() || highlight.is_none()) && let Some(track) = self.themed_track(kind) {
                    self.preview.selected_lazer(track, true);
                    // Fast mode skips IntroStarted. The theme still starts at the beginning.
                    self.preview.plan_next(TrackStart::Zero, None, None);
                } else if startup && let Some(d) = highlight {
                    self.preview.selected_lazer(d, true);
                }
                lap("ensure_lazer: initial track", &mut t);
                // the practice options of an earlier run are the selected mods the footer shows
                let options = *self.list.menu.options();
                l.mods_changed(&options);
                lap("ensure_lazer: mods_changed", &mut t);
                self.lazer = Some(l);
            }
            Err(e) => {
                self.lazer_failed = true;
                crate::diag_warn!("lazer song select unavailable, the stable list is shown: {e}");
                // Switched back to Lazer from the stable main menu with no lazer menu kept: the stable list is
                // the song select, as it is from Intro when lazer's screens cannot be built.
                if self.screens.screen() == Shown::MainMenu {
                    Self::moved(self.screens.enter_song_select());
                }
            }
        }
    }

    /// lazer: `IntroScreen.load` `loadThemedIntro`: the intro's themed set (`Protected`, by hash) of the lazer library, or imported again from the
    /// game's resources (`Tracks.<file>` in the extracted assets) into a folder of this program's own (the lazer data is read-only here).
    fn themed_track(&self, kind: osu_lazer::main_menu::intro_any::IntroKind) -> Option<DifficultyRef> {
        if let Some(d) = self.lib.themed_difficulty(kind.beatmap_hash()) {
            return Some(d);
        }
        let assets = crate::skin::asset_dir()?;
        let osz = assets.join(format!("Tracks.{}", kind.beatmap_file()));
        match self.lib.themed_from_osz(kind.beatmap_hash(), &osz, &assets.join("themed")) {
            Ok(d) => Some(d),
            Err(e) => {
                crate::diag_warn!("the themed intro track {} is unavailable, a library track plays: {e}", kind.beatmap_file());
                None
            }
        }
    }

    /// lazer: IntroScreen.load. Unlike song-select random, the initial
    /// selection is not recorded in the controller's previous/next list.
    fn select_random_start(&mut self) {
        if let Some(set) = self.playlist.initial(playable_sets(&self.lib), crate::settings::menu_music()) {
            self.list.menu.select(DifficultyRef { set: osu_library::SetId(set), index: 0 });
        }
    }

    /// lazer: MusicKeyBindingHandler.OnPressed, GlobalActionContainer.DefaultKeyBindings.
    /// Song select owns F1 and F3. Its media keys still reach the track controller.
    fn music_key(&mut self, event: &winit::event::KeyEvent) -> bool {
        if event.state != ElementState::Pressed || event.repeat || !self.lazer_on() || self.preview.outro.is_some() {
            return false;
        }
        let main = self.main_active();
        if main {
            if !self.lazer_menu.as_ref().is_some_and(|m| m.allows_track_control()) {
                return false;
            }
        } else if self.screens.screen() != Shown::SongSelect || self.list.menu.overlay_open()
            || self.lazer.as_ref().is_some_and(|l| l.host.mods_open() || l.host.dialogs.is_visible() || l.host.collections_open())
        {
            return false;
        }
        let PhysicalKey::Code(code) = event.physical_key else { return false };
        self.music_shortcut(code, main)
    }

    /// lazer: MusicKeyBindingHandler.OnPressed.
    fn music_shortcut(&mut self, code: winit::keyboard::KeyCode, main: bool) -> bool {
        use winit::keyboard::KeyCode as K;
        match code {
            K::F1 | K::F3 if !main => return false,
            K::MediaPlayPause | K::F3 => self.preview.toggle_pause(),
            K::MediaTrackNext | K::F5 => self.change_track(false),
            K::MediaTrackPrevious | K::F1 => self.change_track(true),
            _ => return false,
        }
        true
    }

    /// lazer: MusicController.prev/next, SeekTo and changeTrack.
    fn change_track(&mut self, previous: bool) {
        use osu_lazer::music::{Request, TrackChange};
        let current = self.preview.requested.or_else(|| self.list.menu.selection());
        let request = if previous {
            Request::Previous { track_ms: self.preview.position_ms() }
        } else {
            Request::Next
        };
        let change = self.playlist.navigate(playable_sets(&self.lib), current.map(|d| d.set.0), request,
                                            crate::settings::true_random(), self.preview.engine.is_some());
        let TrackChange::Play(set) = change else {
            if change == TrackChange::Restart {
                self.preview.restart();
            }
            return;
        };
        let d = DifficultyRef { set: osu_library::SetId(set), index: 0 };
        if !self.list.menu.select(d) {
            return;
        }
        crate::say!("menu music: {} set {}", if previous { "previous" } else { "next" }, set);
        if let Some(l) = self.lazer.as_mut() {
            l.select(set as u32, 0);
        }
        self.lazer_set = Some(set as u32);
        self.preview.selected_lazer(d, true);
        self.preview.plan_next(TrackStart::Zero, Some(Instant::now() + Duration::from_millis(NEXT_TRACK_DELAY_MS)), Some((NEXT_TRACK_FADE_MS, false)));
    }

    /// Swaps in a library reopened after the stable scan: the menu keeps its search, options and selection (by md5);
    /// the preview and the picture workers read from the new one.
    pub(crate) fn swap_library(&mut self, lib: Arc<Library>, model: osu_menu::PreparedModel) {
        self.swap_library_prepared(lib, model, None);
    }

    /// `swap_library` with the new library's song-select data prepared beside its reopen (see `prepared_select`):
    /// the built lazer screen takes it as its sets, or, before it is built, it is kept for its first build. `None`
    /// clears any preparation made for the old library, so it is never paired with this one.
    pub(crate) fn swap_library_prepared(&mut self, lib: Arc<Library>, model: osu_menu::PreparedModel, prepared: Option<crate::lazer_select::PreparedSelect>) {
        self.loader_osu = None;
        self.list.menu.replace_library_with(Arc::clone(&lib), model);
        // The prepared model may carry only the library's own collections (or a list read before
        // stable's landed): lay the merged list over it, as the lazer screen's swap re-reads its own.
        self.list.refresh_collections_now();
        self.playlist.reset();
        self.preview.replace_library(Arc::clone(&lib));
        let reserved = self.images.slots_reserved;
        self.images = MenuImages::new(Arc::clone(&lib));
        self.images.slots_reserved = reserved;
        // the new model has no ranks
        (self.scores_seen, self.ranks_seen) = ((None, None, 0), 0);
        // The new library's indices differ: its ratings come again from the rater started for it.
        self.stars_seen.clear();
        if let Some(l) = self.lazer.as_mut() {
            l.replace_library_prepared(Arc::clone(&lib), prepared);
            self.prepared_select = None;
        } else {
            self.prepared_select = prepared;
        }
        self.opening_score = None;
        self.lib = lib;
        // A "go to the beatmap" filed before this swap (its import's reopen brought this library) lands now.
        self.present_pending();
    }

    /// Takes over the window and its renderer. The fonts and pictures of the menu are put on the renderer the first
    /// time (`kit.ui` is made by the owner of the window) and stay there while a play uses the window.
    pub(crate) fn attach(&mut self, window: Arc<Window>, host: Renderer, kit: &mut Kit) {
        // The cursor is hidden: the menu draws the skin's cursor itself.
        window.set_cursor_visible(false);
        self.attach_inner(Some(window), host, kit);
    }

    /// `attach` without a window, for the start-up probe test (the same steps, the same `startup:` laps).
    #[cfg(test)]
    pub(crate) fn attach_headless(&mut self, host: Renderer, kit: &mut Kit) {
        self.attach_inner(None, host, kit);
    }

    fn attach_inner(&mut self, window: Option<Arc<Window>>, mut host: Renderer, kit: &mut Kit) {
        self.wake_search_index();
        let mut t = Instant::now();
        let stable = crate::settings::presentation() == crate::settings::Presentation::Stable;
        if stable && kit.ui.is_none() {
            kit.ui = Some(crate::ui_assets::UiAssets::load(&mut host));
        }
        // The stable menu's fonts, thumbnail and background slots and skin pictures are what the stable menu draws; under
        // Presentation=Lazer lazer's screens draw instead and none of it is made (a 64 MB image page and the skin's art).
        if stable {
            self.set_up_stable_menu(&mut host, kit);
            if self.stable_ui.is_none() {
                self.stable_ui = kit.ui.clone();
            }
        }
        lap("attach: stable menu art", &mut t);
        self.list.menu.draw_cursor = true;
        let (w, h) = host.size();
        self.renderer = Some(host);
        self.window = window;
        self.exit = None;
        // The window may have been resized during a play.
        self.dispatch(Event::Resized { width: w, height: h });
        let now = Instant::now();
        self.last = now;
        self.start = now;
        self.script_next = now + script_step();
        self.preview.resume(kit.audio.clone());
        lap("attach: resize, preview resume", &mut t);
        self.ensure_lazer();
        lap("attach: ensure_lazer (whole)", &mut t);
        if self.screens.screen() == Shown::SongSelect {
            self.select_arrives(true);
        }
        lap("attach: select_arrives", &mut t);
        // A fresh lazer menu already chose its intro track. Resume the list on return from play.
        // lazer: PlayerLoader.cs PlayerLoader.prepareForRestart resumes the loader directly.
        // Keep its UI samples, but leave the song stopped until the new player starts or Back returns to song select.
        if self.screens.screen() != Shown::Loader && self.preview.requested.is_none() && let Some(d) = self.list.menu.selection() {
            self.preview.selected(d, true);
        }
        lap("attach: preview.selected", &mut t);
        let (toolbar, menu, host) = (self.toolbar_wanted(), self.lazer_menu.as_ref(), self.renderer.as_mut());
        crate::hub::prebuild_overlays((w, h), toolbar, menu, host);
    }

    /// Gives the window and renderer to the play: the music preview stops and lets go of the sound device.
    pub(crate) fn detach(&mut self) -> Option<(Arc<Window>, Renderer)> {
        self.applause_prep = None;
        self.stop_applause();
        self.comparisons = None;
        self.preview.suspend();
        debug_assert!(self.outgoing_player.is_none(), "the window's owner reclaims the play that fades out first");
        Some((self.window.take()?, self.renderer.take()?))
    }

    /// New star ratings from the background rater: both lists take them.
    pub(crate) fn apply_stars(&mut self, got: &[osu_library::StarUpdate]) -> usize {
        if let Some(l) = self.lazer.as_mut() {
            l.apply_stars(got);
        }
        self.stars_seen.extend_from_slice(got);
        self.list.menu.apply_stars(got)
    }

    /// Sleeps the lazer screen while the stable mods overlay is open, runs its frame and acts on what it asks for.
    fn update_lazer(&mut self) {
        let Some(mut l) = self.lazer.take() else { return };
        // The stable mods overlay opens and closes at once (a lazer screen has no fade of its own to match).
        let open = self.list.menu.overlay_open();
        if open != self.overlay_seen {
            self.overlay_seen = open;
            for _ in 0..2 {
                let next = self.list.update(&mut self.screens, 0.25);
                self.after(next);
            }
            l.host.cursor_visible = !open;
        }
        let track = self.preview.update_beat(&mut l.host.logo_beat, &mut self.levels);
        let events = match self.renderer.as_mut() {
            Some(r) => {
                let (w, h) = r.size();
                l.host.resize(w as f32, h as f32);
                l.frame(track, r)
            }
            None => Vec::new(),
        };
        self.lazer = Some(l);
        for e in events {
            self.lazer_event(e);
        }
    }

    /// What lazer's song select asked for.
    fn lazer_event(&mut self, ev: HostEvent) {
        match ev {
            HostEvent::Screen(ScreenEvent::BeatmapChanged(sel)) => {
                self.scores_seen = (None, None, 0);
                if let Some((s, d)) = sel {
                    let d_ref = DifficultyRef { set: osu_library::SetId(s as usize), index: d as usize };
                    if self.list.menu.selection() != Some(d_ref) {
                        self.pending_present = None;
                    }
                    let set_changed = self.lazer_set != Some(s);
                    self.lazer_set = Some(s);
                    // the stable menu follows, for the overlay's base values and the practice options' map
                    self.list.menu.select(d_ref);
                    self.preview.selected_lazer(d_ref, set_changed);
                }
                if let Some(l) = self.lazer.as_mut() {
                    l.beatmap_changed(sel);
                    if l.host.mods_open() {
                        let map = l.mods_map();
                        l.host.set_mods_map(map);
                    }
                }
            }
            // Enter, a click on the selected panel, a double activation: the same start as the stable menu's Enter
            HostEvent::Screen(ScreenEvent::Play(s, d, autoplay)) => {
                let difficulty = DifficultyRef { set: osu_library::SetId(s as usize), index: d as usize };
                let mut options = *self.list.menu.options();
                // lazer: SoloSongSelect.OnStart (Ctrl+Enter): this play starts with autoplay added (the selection
                // itself is unchanged, as lazer's `revertMods` restores it on the way back)
                if autoplay {
                    options = crate::lazer_mods::autoplay_options(&options);
                }
                let next = self.screens.play(&osu_menu::PlayRequest { difficulty, options }).unwrap_or(Build::Nothing);
                // lazer: SoloSongSelect.cs SoloSongSelect.OnStart: `sampleConfirmSelection?.Play()` right before `this.Push(playerLoader)`
                if matches!(next, Build::Loader(_)) {
                    // Record the choice, without logging keystrokes. A shortcut applies only to this play.
                    if autoplay {
                        crate::diag::info("autoplay", "Ctrl shortcut at song select");
                    } else if options.auto || options.cinema {
                        crate::diag::info("autoplay", if options.cinema { "Cinema mod selected" } else { "Autoplay mod selected" });
                    }
                    self.cue(osu_lazer::report::CONFIRM_SELECTION);
                }
                self.after(next);
            }
            // lazer's mod select (the stable overlay is kept for Presentation=Stable); its mods become the practice options
            HostEvent::Screen(ScreenEvent::OpenMods) | HostEvent::Footer(FooterEvent::Mods) => {
                let options = *self.list.menu.options();
                if let Some(l) = self.lazer.as_mut() {
                    l.open_mods(&options);
                }
            }
            HostEvent::ModsChanged(mods) => {
                // osu-rs: a Fun mod never reaches a play (mod select does not let one be switched on); say so if one comes in anyway
                let refused = crate::lazer_mods::unavailable(&mods);
                if !refused.is_empty() {
                    self.screens.notice = Some(crate::notice::Notice::new(format!("Not available in this game: {}", refused.join(", "))));
                }
                let mods: Vec<_> = mods.into_iter().filter(|m| !m.def.is_unavailable()).collect();
                let mut selected = crate::lazer_mods::options_from_mods(&mods);
                // Keep the rating, map and replay on the same draw until the selection changes.
                if let Some(r) = &mut selected.map_mods.random { r.seed.get_or_insert_with(osu_core::fresh_seed); }
                if let Some(t) = &mut selected.map_mods.target_practice { t.seed.get_or_insert_with(osu_core::fresh_seed); }
                self.list.menu.set_options(selected);
                let options = *self.list.menu.options();
                if let Some(l) = self.lazer.as_mut() {
                    l.mods_changed(&options);
                }
                let ignored = crate::lazer_mods::unwired(&mods);
                if !ignored.is_empty() {
                    self.screens.notice = Some(crate::notice::Notice::new(format!("Not applied in this game: {}", ignored.join(", "))));
                }
            }
            // right click on the footer's Mods button: `RequestDeselectAllMods`
            HostEvent::Footer(FooterEvent::DeselectMods) => {
                self.list.menu.set_options(osu_menu::PlayOptions::default());
                let options = *self.list.menu.options();
                if let Some(l) = self.lazer.as_mut() {
                    l.mods_changed(&options);
                }
            }
            HostEvent::ModsClosed => {}
            // the preset column added or deleted one of osu-rs's own presets (applied to the file as a
            // delta, so presets Maintenance restored or deleted under the open column are kept)
            HostEvent::PresetsChanged(own) => {
                if let Err(e) = crate::mod_presets::save_own(&own) {
                    self.screens.notice = Some(crate::notice::Notice::new(format!("Could not save the mod presets: {e}")));
                }
            }
            // the collection dropdown's selection changed or a missing saved collection fell back to "All beatmaps"
            HostEvent::CollectionFilterChanged(id) => {
                crate::settings::update(|s| s.song_select_collection_filter = id);
            }
            HostEvent::CollectionToggled(c) => self.save_collection(osu_lazer::song_select::collections::CollectionChange::Toggled(c), false),
            HostEvent::CollectionsChanged(change) => self.save_collection(change, false),
            // the star difficulty range slider's bounds changed
            HostEvent::StarBoundsChanged(min, max) => {
                crate::settings::update(|s| {
                    s.display_stars_minimum = min;
                    s.display_stars_maximum = max;
                });
            }
            // a local score's context menu: "Use these mods" sets the play's mods to the score's (`SelectedMods.Value = copyableMods`).
            // The row keeps only the mod codes joined (no settings, no rate), so the score is resolved by its id and rebuilt with its
            // recorded rate, Difficulty Adjust values and mod settings; a score that no longer resolves changes nothing.
            HostEvent::Details(osu_lazer::song_select::details::DetailsEvent::ScoreMenu(action, score)) => {
                if action == osu_lazer::song_select::details::ScoreMenuAction::WatchReplay {
                    self.watch_score_replay(&score.id);
                } else if action == osu_lazer::song_select::details::ScoreMenuAction::UseTheseMods {
                    match crate::lazer_mods::mods_of_score(&score.id) {
                        Some(mods) => self.lazer_event(HostEvent::ModsChanged(mods)),
                        None => self.screens.tell("That score is no longer available."),
                    }
                }
            }
            HostEvent::DeleteSet(index) => {
                let Some(set) = self.lib.sets().get(index as usize) else { return };
                let text = match crate::maintenance::delete_import(set) {
                    Ok(()) => {
                        crate::loader::reopen_in_background(self.args);
                        "Deleted beatmap set. You can restore it in Maintenance.".into()
                    }
                    Err(e) => format!("Could not delete the beatmap set: {e}"),
                };
                self.screens.notice = Some(crate::notice::Notice::new(text));
            }
            // the song select host opens the Options popover itself; an item that was clicked comes back here
            HostEvent::Options(action) => self.options_action(action),
            HostEvent::Screen(ScreenEvent::Exit) | HostEvent::Footer(FooterEvent::Back) => {
                if self.lazer_menu.is_some() {
                    // lazer's back: the main menu
                    self.back_to_main();
                } else {
                    self.screens.notice = Some(crate::notice::Notice::new(crate::screen_flow::back_notice(crate::settings::controls())));
                }
            }
            HostEvent::Sample(sample) => {
                if let (Some(l), Some(e)) = (self.lazer.as_mut(), self.preview.engine.as_ref()) {
                    l.samples.play(e, &sample);
                }
            }
            // `AddToSearch` is handled inside the song select host (it fills the search box); a creator's profile page is online
            HostEvent::Details(osu_lazer::song_select::details::DetailsEvent::AddToSearch(_) | osu_lazer::song_select::details::DetailsEvent::OpenUserProfile(_)) => {}
            // lazer: `ScrollAdjustsVolume` -> `VolumeOverlay.Adjust(IncreaseVolume, delta, precise)`
            HostEvent::Screen(ScreenEvent::AdjustVolume { delta, precise }) => {
                let window = self.renderer.as_ref().map_or([1280.0, 720.0], |r| {
                    let (w, h) = r.size();
                    [w as f32, h as f32]
                });
                crate::lazer_volume::adjust(osu_lazer::volume::VolumeAction::IncreaseVolume, delta, precise, window);
            }
            HostEvent::Screen(_) | HostEvent::Footer(_) => {}
        }
    }

    /// An item of lazer's Options popover (`FooterButtonOptions.Popover`) that has an action in this client (`OPTIONS_CAPS`).
    fn options_action(&mut self, action: OptionsAction) {
        // `ISongSelect.ManageCollections`: shows lazers manage dialog (no beatmap needed)
        if action == OptionsAction::ManageCollections {
            if let Some(l) = self.lazer.as_mut() {
                l.host.open_collections();
            }
            return;
        }
        let Some(sel) = self.lazer.as_ref().and_then(|l| l.host.screen.selected) else { return };
        match action {
            // lazer: `SelectAndRun(beatmap, OnStart)`: the same start as Enter
            OptionsAction::Play => self.lazer_event(HostEvent::Screen(ScreenEvent::Play(sel.0, sel.1, false))),
            // not offered by this client: the popover shows them disabled, so no click reaches here
            other => crate::diag_warn!("options popover: {other:?} has no action here"),
        }
    }

    fn dispatch(&mut self, ev: Event) {
        let next = self.list.handle(&mut self.screens, ev);
        self.after(next);
    }

    fn after(&mut self, next: Build) {
        for c in std::mem::take(&mut self.list.changes) {
            self.preview.selected(c.difficulty, c.set_changed);
        }
        // Esc/Back on the stable list already flipped the flow to its main menu: fade the change.
        if next == Build::MainMenu { self.start_stable_fade(StableFade::to_main_menu); }
        match next {
            Build::Nothing => {}
            other => self.exit = Some(other),
        }
    }

    /// A `--menu-script` word on lazer's screen: a key, or text for the search box.
    fn lazer_script_word(&mut self, word: &str) {
        // Drive the real replay loader from song select in a scripted session, including Stable's Classic rules.
        if let Some(file) = word.strip_prefix("watch:") {
            match crate::replay_watch::launch_for(&self.lib, std::path::Path::new(file)) {
                Ok(launch) => {
                    if let Ok(next) = self.screens.watch_replay(launch) {
                        self.cue(osu_lazer::report::CONFIRM_SELECTION);
                        self.after(next);
                    }
                }
                Err(e) => crate::diag_warn!("Cannot watch replay: {e}"),
            }
            return;
        }
        if word == "wait" { return; }
        let Some(k) = script_key(word) else {
            if let Some(l) = self.lazer.as_mut() {
                l.host.type_text(word);
            }
            return;
        };
        let hk = match k {
            Key::Up => Some(HostKey::Up),
            Key::Down => Some(HostKey::Down),
            Key::Left => Some(HostKey::Left),
            Key::Right => Some(HostKey::Right),
            Key::PageUp => Some(HostKey::PageUp),
            Key::PageDown => Some(HostKey::PageDown),
            Key::Home => Some(HostKey::Home),
            Key::End => Some(HostKey::End),
            Key::Enter => Some(HostKey::Enter),
            Key::Escape => Some(HostKey::Escape),
            Key::Tab if self.lazer.as_ref().is_some_and(|l| l.host.mods_open()) => Some(HostKey::Tab),
            Key::F(n @ 1..=3) => Some(HostKey::F(n)),
            _ => None,
        };
        match (hk, k) {
            (Some(hk), _) => {
                if let Some(l) = self.lazer.as_mut() {
                    l.host.key(hk, true);
                    l.host.key(hk, false);
                }
            }
            (None, Key::Backspace) => {
                if let Some(l) = self.lazer.as_mut() {
                    if l.host.mods_open() {
                        l.host.key(HostKey::Backspace, true);
                    } else {
                        l.host.backspace();
                    }
                }
            }
            // the practice keys (F4 to F12) are the stable menu's
            _ => self.dispatch(Event::Key(k)),
        }
    }

    fn script_step(&mut self) {
        if self.script_at >= self.script.len() || Instant::now() < self.script_next {
            return;
        }
        let word = self.script[self.script_at].clone();
        self.script_at += 1;
        self.script_next = Instant::now() + script_step();
        // test only: `shot` saves the frame on screen (F12's screenshot)
        if word == "shot" {
            crate::screenshot::request();
            return;
        }
        // Test input must follow the current screen, including the loader and results.
        // Moving just the song-select cursor left the loader waiting for its idle timeout.
        if let Some(xy) = word.strip_prefix("move:") {
            if let Some(renderer) = &self.renderer
                && let Some(position) = script_position(xy, renderer.size())
            {
                self.window_event(WindowEvent::CursorMoved { device_id: winit::event::DeviceId::dummy(), position });
            }
            return;
        }
        if matches!(word.as_str(), "click" | "rightclick") {
            let button = if word == "click" { MouseButton::Left } else { MouseButton::Right };
            for state in [ElementState::Pressed, ElementState::Released] {
                self.window_event(WindowEvent::MouseInput { device_id: winit::event::DeviceId::dummy(), state, button });
            }
            return;
        }
        if self.main_active() {
            self.main_script_word(&word);
            return;
        }
        if self.stable_main_on() {
            // test only: `play` (opens the Solo row), `solo` (song select), `back` (first row), `options`, `exit`.
            match word.as_str() {
                "play" => { self.stable_main.open_play_row(Instant::now()); }
                "solo" | "back" => {
                    self.stable_main.back_to_main_row(Instant::now());
                    if word == "solo" { self.enter_select(); }
                }
                "options" => self.want_options = Some(OptionsTarget::Default),
                "exit" => self.exit = Some(self.screens.quit()),
                _ => {}
            }
            return;
        }
        if self.flow_active() || self.stable_loader.is_some() {
            self.flow_script_word(&word);
            return;
        }
        if self.lazer_on() && !self.list.menu.overlay_open() {
            self.lazer_script_word(&word);
            return;
        }
        let ev = match script_key(&word) {
            Some(k) => Event::Key(k),
            None => Event::Text(word),
        };
        self.dispatch(ev);
    }
}

/// `--menu-script move:fx;fy` positions are fractions of the client area.
fn script_position(xy: &str, (width, height): (u32, u32)) -> Option<winit::dpi::PhysicalPosition<f64>> {
    let (x, y) = xy.split_once(';')?;
    let x = x.parse::<f32>().ok()? * width as f32;
    let y = y.parse::<f32>().ok()? * height as f32;
    (x.is_finite() && y.is_finite()).then(|| winit::dpi::PhysicalPosition::new(x as f64, y as f64))
}

/// One `startup:` line for a step of the span between the toolbar and the first frame; restarts the lap timer.
fn lap(what: &str, t: &mut Instant) {
    crate::say!("startup: {what} {:.1} ms (at {:.0} ms)", t.elapsed().as_secs_f64() * 1000.0, crate::hub::since_start_ms());
    *t = Instant::now();
}

#[cfg(test)]
pub(crate) mod tests;
#[cfg(test)]
#[path = "../tests/it/search_index_release_tests.rs"]
mod search_index_release_tests;
#[cfg(test)]
#[path = "../tests/it/menu_rest_tests.rs"]
mod menu_rest_tests;
