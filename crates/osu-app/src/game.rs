//! One window and one renderer for the whole run: the song menu, the play, the pause screen and the results all
//! share them. A screen that is up owns the window and renderer; switching screens hands them over, so nothing is
//! closed or opened and nothing flickers. What a play uploads (pictures, skin) stays on the renderer in a
//! [`Kit`](crate::app::Kit) and is used again by the next play.

use crate::app::{self, App, Kit, PlayEnd, BLACK};
use crate::args::Args;
use crate::loader::{self, Loaded};
use crate::menu_screen::MenuApp;
use crate::screen_flow::{Build, Launch, Loading, PlayEnded, ScreenFlow, StableMenu};
use crate::diag;
use crate::hub;
use crate::settings::{self, DisplayMode, Settings};
use osu_library::Library;
use osu_render::{RenderConfig, Renderer};

use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
#[cfg(not(windows))]
use winit::event::{DeviceEvent, DeviceId};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};
use winit::platform::run_on_demand::EventLoopExtRunOnDemand;
use winit::window::{Fullscreen, Window, WindowId};
#[cfg(not(windows))]
use winit::window::CursorGrabMode;

mod skin_panel;
#[cfg(target_os = "macos")]
mod fullscreen_start;

/// The menu's clear colour is the renderer's (it is fixed when the renderer is made); the play covers it with black.
pub(crate) const MENU_BACKGROUND: [f32; 4] = [0.055, 0.055, 0.075, 1.0];

/// A play on its way to the loader (`Build::Load`).
struct PlayLoad {
    done: std::sync::mpsc::Receiver<Result<app::Ahead, String>>,
    /// [`settings::generation`] when it was asked for: settings changed since are applied to the finished play.
    generation: u64,
}

struct Game<'r, 's> {
    /// The song menu (`None` when a single map was named on the command line).
    menu: Option<MenuApp<'r, 's>>,
    lib: Option<Arc<Library>>,
    play: Option<Box<App>>,
    /// A play to start as soon as the window exists (the single-map start).
    first_play: Option<(Args, Loaded)>,
    #[cfg(target_os = "macos")]
    opening: Option<(Renderer, fullscreen_start::Transition)>,
    kit: Kit,
    args: Args,
    proxy: EventLoopProxy<()>,
    window: Option<Arc<Window>>,
    started: bool,
    failed: Option<String>,
    /// The settings the window and the screens have been given (the panel changes the live copy in [`settings`]).
    applied: Settings,
    /// Tells `sync_settings` cheaply whether `settings` changed at all (it runs on every event).
    watcher: settings::Watcher,
    /// The command line as typed; each play starts from it with the settings under it.
    base_args: Args,
    mods: ModifiersState,
    cursor_taps: crate::menu_cursor::Taps,
    /// The screen flow of a run with no menus (the one map named on the command line); with menus it is the menu screen's.
    solo_flow: ScreenFlow,
    /// the main menu's browse button was pressed: open the beatmap listing at the next settle
    listing_wanted: bool,
    /// The "Browse skins" window and the folder it downloads to (see [`skin_panel`]).
    skin_panel: skin_panel::State,
    /// The stable scan as last shown on the menu (done, total, finished), and whether it was last told to pause.
    scan_seen: Option<(usize, usize, bool)>,
    scan_paused: bool,
    /// Rates the stable (and unrated lazer) maps in the background; the menu takes its results.
    stars: Option<loader::StarFeed>,
    /// Star ratings the menu has taken (for the progress line).
    stars_taken: usize,
    /// The play the loader asked for: loaded, waiting for the loader to push it.
    pending: Option<Box<App>>,
    /// The same play while a worker still reads it. Dropped when the loader is left: the worker's play then goes nowhere.
    loading: Option<PlayLoad>,
    /// When the pick that the loader is for happened.
    loader_pick: Option<Instant>,
    /// Exclusive fullscreen lost and regained with the focus; the window size the frame was last given.
    focus: FocusGuard,
    /// The Windows-key hook (installed only while a play blocks the key; removed otherwise and on exit).
    win_key: crate::input_modes::WinKeyBlocker,
    /// The cursor confinement (our own `ClipCursor` on Windows; see `input_modes::CursorConfiner`).
    cursor_confiner: crate::input_modes::CursorConfiner,
    /// Whether the window has the focus, as last reported (winit 0.30 has no query for it).
    focused: bool,
    /// Whether the window can be seen (not minimised): while it cannot, the screens draw
    /// nothing and only tick their updates (see `crate::pacing::Visibility`).
    visibility: crate::pacing::Visibility,
    /// The replay folder watcher (`crate::replay_watch`), started on the menu
    /// when a folder is set; `None` when off.
    replay_watch: Option<crate::replay_watch::Handle>,
    /// The library last handed to the watcher, so a swapped library replaces it once.
    replay_lib: Option<Arc<Library>>,
    /// Last time slow gameplay housekeeping (visibility poll, updater tick) ran.
    play_housekeeping: Option<Instant>,
    /// Cached window inner size (updated on resize and window creation) to avoid per-frame GetClientRect.
    window_size: Option<[f32; 2]>,
}

/// What to do with the window when its focus changes.
#[derive(Debug, PartialEq, Eq)]
pub enum FocusAction {
    None,
    /// Leave exclusive fullscreen and minimise.
    Minimise,
    /// Come back out of the minimised state and into exclusive fullscreen.
    Restore,
}

/// Exclusive fullscreen across focus changes, and the window size across missed resizes.
///
/// lazer: osu-framework `SDL3Window.setupWindowing` binds `FrameworkSetting.MinimiseOnFocusLossInFullscreen` (default
/// true on desktop) to `SDL_HINT_VIDEO_MINIMIZE_ON_FOCUS_LOSS = "auto"`, so SDL minimises an exclusive-fullscreen window
/// when another window takes the focus and puts it back in fullscreen on `SDL_EVENT_WINDOW_FOCUS_GAINED` (STRONG).
/// winit does nothing on a focus change, so the window used to stay "exclusive" while Windows had already taken the
/// display mode away, and came back as a decorated window of another size.
#[derive(Default)]
pub struct FocusGuard {
    left_exclusive: bool,
    restored_at: Option<Instant>,
    size: Option<PhysicalSize<u32>>,
    /// The mode to go back to.
    mode: Option<Fullscreen>,
}

impl FocusGuard {
    /// A focus change while the window is (`exclusive`) in exclusive fullscreen or not.
    pub fn on_focus(&mut self, focused: bool, exclusive: bool, now: Instant) -> FocusAction {
        if !focused {
            // A flicker right after coming back is not another app taking the focus.
            let flicker = self.restored_at.is_some_and(|t| now.duration_since(t).as_millis() < 300);
            if exclusive && !flicker {
                self.left_exclusive = true;
                return FocusAction::Minimise;
            }
            return FocusAction::None;
        }
        if std::mem::take(&mut self.left_exclusive) {
            self.restored_at = Some(now);
            return FocusAction::Restore;
        }
        FocusAction::None
    }

    /// The size the window has now (`actual`) when the last `Resized` event does not say so: the event was missed or
    /// came before the window finished changing, and the frame must follow the window, not the event.
    pub fn missed_resize(&mut self, event: Option<PhysicalSize<u32>>, actual: PhysicalSize<u32>) -> Option<PhysicalSize<u32>> {
        if let Some(s) = event {
            self.size = Some(s);
            return None;
        }
        (self.size != Some(actual) && actual.width > 0 && actual.height > 0).then(|| {
            self.size = Some(actual);
            actual
        })
    }
}

/// Whether the system cursor shows once the options panel has closed: a play decides for itself; the menu draws its
/// own cursor (hidden); with neither on screen it shows.
pub fn cursor_after_options(play_wants: Option<bool>, menu_present: bool) -> bool {
    match play_wants {
        Some(w) => w,
        None => !menu_present,
    }
}

/// The command line with the player's settings filled in where it said nothing.
fn with_settings(base: &Args) -> Args {
    let mut a = base.clone();
    settings::current().apply_to_args(&mut a);
    add_stable_rules(&mut a.mods);
    a
}

/// Adds the Classic mod to a play under Presentation=Stable with "Stable rules" on (see [`settings::with_stable_rules`]).
fn add_stable_rules(mods: &mut osu_core::Mods) {
    settings::with_stable_rules(mods, settings::stable_rules());
}

/// The size the window is created with, in physical pixels: the saved windowed size in Windowed mode (its
/// minimum is 640x480), an explicit `--size` over that, and the fixed starts otherwise.
pub fn opening_window_size(mode: DisplayMode, windowed: [u32; 2], cli_size: Option<(u32, u32)>, first_play: bool) -> PhysicalSize<u32> {
    if mode == DisplayMode::Windowed {
        let (w, h) = cli_size.unwrap_or((windowed[0], windowed[1]));
        PhysicalSize::new(w.max(640), h.max(480))
    } else if first_play {
        PhysicalSize::new(1280, 960)
    } else {
        PhysicalSize::new(1280, 720)
    }
}

fn fullscreen_of(mode: DisplayMode, window: &Window, fullscreen_size: [u32; 2]) -> Option<Fullscreen> {
    fullscreen_on_size(mode, window.current_monitor(), fullscreen_size)
}

/// `mode` as a winit fullscreen request on `monitor` (the window's own, or at creation the primary one),
/// with no picked resolution (`SizeFullscreen`'s "Default").
pub fn fullscreen_on(mode: DisplayMode, monitor: Option<winit::monitor::MonitorHandle>) -> Option<Fullscreen> {
    fullscreen_on_size(mode, monitor, [9999, 9999])
}

/// As [`fullscreen_on`] with the picked fullscreen size: the exclusive mode the framework picks for it,
/// or borderless when the display offers no mode at all.
/// lazer: `LayoutSettings`' fullscreen resolution dropdown writes `FrameworkSetting.SizeFullscreen`
/// (`SDL3Window.getBestFullscreenDisplayMode`), and the framework window switches the display to the
/// closest mode; with no exclusive mode to use the window stays borderless.
fn fullscreen_on_size(mode: DisplayMode, monitor: Option<winit::monitor::MonitorHandle>, size: [u32; 2]) -> Option<Fullscreen> {
    match mode {
        DisplayMode::Windowed => None,
        DisplayMode::Borderless => Some(Fullscreen::Borderless(None)),
        DisplayMode::Fullscreen => {
            let video_modes: Vec<winit::monitor::VideoModeHandle> = monitor.clone().map(|m| m.video_modes().collect()).unwrap_or_default();
            let modes: Vec<([u32; 2], u32, u16)> = video_modes.iter().map(|v| ([v.size().width, v.size().height], v.refresh_rate_millihertz(), v.bit_depth())).collect();
            let bounds = monitor.as_ref().map_or([0, 0], |m| [m.size().width, m.size().height]);
            let current_hz = monitor.and_then(|m| m.refresh_rate_millihertz()).unwrap_or(0);
            let picked = pick_exclusive(&modes, size, bounds, current_hz, current_hz).map(|i| video_modes.into_iter().nth(i).expect("picked mode"));
            Some(picked.map_or(Fullscreen::Borderless(None), Fullscreen::Exclusive))
        }
    }
}

/// SDL modes sorted as SDL's `cmpmodes`: width, height, bits per pixel, then refresh rate (all descending;
/// SDL compares refresh as `(int)(hz * 100)`), pixel layout and density descending where the platform
/// reports them (winit reports neither, so they tie).
fn sdl_mode_order(modes: &[([u32; 2], u32, u16)]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..modes.len()).collect();
    order.sort_by_key(|&i| {
        let (s, hz, b) = modes[i];
        std::cmp::Reverse((s[0], s[1], b, hz / 10))
    });
    order
}

/// SDL's `SDL_GetClosestFullscreenDisplayMode` over `order`: scan from the largest width down, skipping
/// modes narrower than the target stops the scan and shorter modes are skipped; among the rest the mode
/// whose aspect ratio is closest to the target wins, and at the same size the refresh rate closest to
/// `refresh_hz` (then the highest bit depth) wins. A `refresh_hz` of 0 means the desktop rate.
fn sdl_closest(modes: &[([u32; 2], u32, u16)], order: &[usize], target: [u32; 2], refresh_hz: f32, desktop_hz: f32) -> Option<usize> {
    let refresh = if refresh_hz == 0.0 { desktop_hz } else { refresh_hz };
    let target_ar = if target[1] > 0 { target[0] as f32 / target[1] as f32 } else { 1.0 };
    let mut closest: Option<usize> = None;
    for &i in order {
        let (size, hz, bpp) = modes[i];
        if target[0] > size[0] {
            break;
        }
        if target[1] > size[1] {
            continue;
        }
        if let Some(c) = closest {
            let (csize, chz, cbpp) = modes[c];
            let ar_mode = size[0] as f32 / size[1] as f32;
            let ar_closest = csize[0] as f32 / csize[1] as f32;
            if (target_ar - ar_closest).abs() < (target_ar - ar_mode).abs() {
                continue;
            }
            if size == csize {
                if (chz as f32 / 1000.0 - refresh).abs() < (hz as f32 / 1000.0 - refresh).abs() {
                    continue;
                }
                if cbpp > bpp {
                    continue;
                }
            }
        }
        closest = Some(i);
    }
    closest
}

/// The index of the exclusive mode to use for `size`, following the framework's
/// `getBestFullscreenDisplayMode`: the `[9999, 9999]` "Default" targets the display's native bounds
/// size; the closest mode to the target at the current refresh rate wins, then the closest to the
/// bounds size at the desktop rate, then the desktop mode itself. `modes` are
/// `(size, refresh millihertz, bit depth)`; rates are millihertz. Pixel layout and density (which SDL
/// breaks ties on) are not reported by winit and tie here.
// lazer: SDL3Window.Windowing.cs getBestFullscreenDisplayMode + SDL_video.c SDL_GetClosestFullscreenDisplayMode/cmpmodes
pub fn pick_exclusive(modes: &[([u32; 2], u32, u16)], size: [u32; 2], bounds: [u32; 2], requested_millihz: u32, desktop_millihz: u32) -> Option<usize> {
    if modes.is_empty() {
        return None;
    }
    let order = sdl_mode_order(modes);
    let desktop_hz = desktop_millihz as f32 / 1000.0;
    let requested_hz = requested_millihz as f32 / 1000.0;
    let target = if size == [9999, 9999] { bounds } else { size };
    if let Some(p) = sdl_closest(modes, &order, target, requested_hz, desktop_hz) {
        return Some(p);
    }
    if let Some(p) = sdl_closest(modes, &order, bounds, 0.0, desktop_hz) {
        return Some(p);
    }
    order.into_iter().find(|&i| modes[i].0 == bounds && modes[i].1 == desktop_millihz)
}

/// The window-pixel origin a focused box's IME rectangle gains: the view rectangle's corner while the box is
/// drawn inside the view (the menu screens always; the listing, settings and options while they are not drawn
/// over the whole window under `ExcludeOverlays`), and `(0, 0)` while it is drawn in window pixels or no view
/// rect is set. `sync_ime`'s rectangles are view-local in the first case and window pixels in the second
/// (`hub::paint` draws the overlays into the view-sized main scene unless `ExcludeOverlays` splits them out).
pub fn ime_view_origin(menu: bool, unscaled: bool, view: Option<[f32; 4]>) -> (f32, f32) {
    if menu || !unscaled {
        view.map_or((0.0, 0.0), |v| (v[0], v[1]))
    } else {
        (0.0, 0.0)
    }
}

/// One winit IME event in this app's words (framework: `SDLWindowTextInput`'s platform callbacks).
pub(crate) fn ime_event_of(ime: &winit::event::Ime) -> osu_ui::ImeEvent {
    use winit::event::Ime;
    match ime {
        Ime::Enabled => osu_ui::ImeEvent::Enabled,
        Ime::Disabled => osu_ui::ImeEvent::Disabled,
        Ime::Preedit(text, cursor) => osu_ui::ImeEvent::Preedit { text: text.clone(), cursor: *cursor },
        Ime::Commit(text) => osu_ui::ImeEvent::Commit(text.clone()),
    }
}

/// Whether the panel's change from `old` to `new` needs the window to switch mode.
pub fn display_changed(old: &Settings, new: &Settings) -> bool {
    old.display != new.display || old.fullscreen_size != new.fullscreen_size
}

/// Feeds the settings panel the current monitor's mode sizes and usable bounds (winit `MonitorHandle`).
/// Enumerated on its own thread: the panel reads the modes at its first open, long after this lands.
fn feed_display_modes(window: &Window) {
    if let Some(m) = window.current_monitor() {
        // `LayoutSettings`' windowed clamp subtracts the top border (`BorderSize.Top`, the titlebar);
        // winit exposes it as the outer/inner position gap.
        let top_bar = (window.outer_position().map_or(0, |p| p.y) - window.inner_position().map_or(0, |p| p.y)).max(0) as u32;
        let _ = std::thread::Builder::new().name("display-modes".into()).spawn(move || {
            let modes = m.video_modes().map(|v| [v.size().width, v.size().height]).collect();
            let s = m.size();
            crate::lazer_settings::set_display_modes(modes, [s.width, s.height], top_bar);
        });
    }
}

/// Makes the window class paint black wherever nothing is drawn yet (winit registers it with no background brush,
/// so Windows showed white there, for example while the window left fullscreen on exit).
fn black_background(window: &Window) {
    #[cfg(windows)]
    if let Some(id) = crate::rawinput::window_id(window) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Gdi::{BLACK_BRUSH, GetStockObject};
        use windows::Win32::UI::WindowsAndMessaging::{GCLP_HBRBACKGROUND, SetClassLongPtrW};
        // SAFETY: `id` is this window's live handle; the stock brush is owned by the system and never freed.
        unsafe {
            let brush = GetStockObject(BLACK_BRUSH);
            SetClassLongPtrW(HWND(id as *mut _), GCLP_HBRBACKGROUND, brush.0 as isize);
        }
    }
    #[cfg(not(windows))]
    let _ = window;
}

/// Hides the window at once (Win32 `ShowWindow`, not winit's `set_visible`, which posts the change to an event
/// loop that is already ending).
fn hide_now(window: &Window) {
    #[cfg(windows)]
    if let Some(id) = crate::rawinput::window_id(window) {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, ShowWindow};
        // SAFETY: `id` is this window's live handle, called on the thread that owns it.
        unsafe {
            let _ = ShowWindow(HWND(id as *mut _), SW_HIDE);
        }
        return;
    }
    window.set_visible(false);
}

/// Takes the window off the screen before the slow teardown (sound engine, library): leaves exclusive
/// fullscreen first, so the display's mode switch back starts at once instead of when the window is destroyed, and then
/// hides the window.
fn vanish(window: &Window) {
    if matches!(window.fullscreen(), Some(Fullscreen::Exclusive(_))) {
        window.set_fullscreen(None);
    }
    hide_now(window);
}

/// Plays the one map the command line named, in a window of its own.
pub fn run_play(args: Args, loaded: Loaded) -> Result<(), String> {
    crate::ui_assets::warm_up_direct(args.backend);
    crate::lazer_db::warm_offsets();
    let mut el = crate::event_loop::take()?;
    el.set_control_flow(ControlFlow::Poll);
    let mut game: Game = Game {
        menu: None,
        lib: None,
        play: None,
        #[cfg(target_os = "macos")]
        opening: None,
        first_play: Some((with_settings(&args), loaded)),
        kit: Kit::default(),
        args: with_settings(&args),
        proxy: el.create_proxy(),
        window: None,
        started: false,
        failed: None,
        applied: settings::current(),
        watcher: settings::Watcher::new(),
        base_args: args,
        mods: ModifiersState::empty(),
        cursor_taps: Default::default(),
        solo_flow: ScreenFlow::standalone(),
        listing_wanted: false,
        skin_panel: Default::default(),
        scan_seen: None,
        scan_paused: false,
        stars: None,
        stars_taken: 0,
        pending: None,
        loading: None,
        loader_pick: None,
        focus: FocusGuard::default(),
        win_key: crate::input_modes::WinKeyBlocker::new(),
        cursor_confiner: crate::input_modes::CursorConfiner::new(),
        focused: true,
        visibility: crate::pacing::Visibility::default(),
        replay_watch: None,
        replay_lib: None,
        play_housekeeping: None,
        window_size: None,
    };
    crate::clipboard::install();
    let _win_timer = crate::pacing::WindowsTimerGuard::acquire();
    crate::pacing::set_game_priority(true);
    let ran = osu_lazer::hover::with_hover_session(|| el.run_app_on_demand(&mut game)).map_err(|e| e.to_string());
    crate::pacing::set_game_priority(false);
    diag::flush();
    ran?;
    game.failed.take().map_or(Ok(()), Err)
}

/// What the menu run needs from the sound device: the run's arguments and the kit with the engine opened. Made by
/// [`prepare_run`], so that it can happen while the library opens on another thread.
pub struct RunPrep {
    with: &'static Args,
    kit: Kit,
    /// lazer's song select fonts and main menu, built while the library opens.
    early: Option<(osu_render::FontStore, crate::lazer_menu::LazerMenu)>,
    /// The sound engine being opened on a helper thread; [`run_menu`] takes it before the menu app is built.
    /// Kept here, not on [`Kit`], so it exists only between the two calls on this path.
    audio_pending: Option<std::thread::JoinHandle<Result<osu_audio::AudioEngine, osu_audio::AudioError>>>,
    /// The first library's song-select data, prepared on the library-open thread beside its stable model
    /// (`None` when it was not prepared: under Presentation=Stable, or `prepare_run`'s own value); [`run_menu`]
    /// hands it to the menu app, whose first lazer build takes it instead of cloning the sets on the window thread.
    prepared_select: Option<crate::lazer_select::PreparedSelect>,
}

/// Reads lazer's skin index on a thread of its own: the first menu frame asks for it (`menu_bg` resolves the skin class), and
/// read there it made the window thread copy and parse the whole database. Whoever asks while the thread still reads
/// waits for it (`lazer_db`'s cache holds its lock), so nothing is read twice. Test builds read nothing.
fn warm_skin_index() {
    if settings::built_for_tests() {
        return;
    }
    let started = std::thread::Builder::new().name("skin-index".into()).spawn(|| {
        let t = Instant::now();
        let _ = crate::lazer_db::skin_index();
        crate::say!("startup: skin index read on its thread in {:.0} ms (at {:.0} ms)", t.elapsed().as_secs_f64() * 1000.0, hub::since_start_ms());
    });
    drop(started);
}

/// Installs an opened engine in the kit, or warns that the music preview is off.
fn set_audio(kit: &mut Kit, with: &Args, engine: Result<osu_audio::AudioEngine, osu_audio::AudioError>) {
    match engine {
        Ok(e) => {
            kit.audio_exclusive = with.exclusive;
            kit.audio = Some(std::rc::Rc::new(e));
        }
        Err(e) => crate::diag_warn!("music preview off: {e}"),
    }
}

/// Opens the sound engine of the whole run (and starts the reads of the lazer HUD and playfield pictures).
pub fn prepare_run(args: &Args) -> RunPrep {
    crate::ui_assets::warm_up_menu(args.backend);
    crate::lazer_db::warm_offsets();
    crate::lazer_scores::start();
    crate::stable_collections::start(args);
    // Stable's scores are started by `run` once its library has opened, reusing that library (see
    // `stable_scores::start`); no library exists yet here.
    warm_skin_index();
    // The menu keeps a reference to its arguments for the whole run: one small value, leaked once per run.
    let with: &'static Args = Box::leak(Box::new(with_settings(args)));
    // The sound engine of the whole run: the preview uses it here, and every play after it. Opened once.
    let mut kit = Kit::default();
    kit.preload_lazer_hud();
    kit.preload_lazer_field();
    let fonts = crate::lazer_select::wanted().then(crate::skin::asset_dir).flatten().and_then(|dir| {
        let read_dir = dir.clone();
        std::thread::Builder::new().name("lazer-select-fonts".into()).spawn(move || Ok::<_, String>((crate::lazer_select::read_fonts(&read_dir)?, crate::lazer_select::read_fonts(&read_dir)?))).ok().map(|h| (h, dir))
    });
    // The sound device opens on its own thread, beside the library open; `run_menu` takes it before the
    // menu app is built. A thread that cannot start falls back to opening it here, synchronously.
    let mut audio_pending = None;
    match std::thread::Builder::new().name("audio-open".into()).spawn(move || crate::session::open_engine_value(with)) {
        Ok(h) => audio_pending = Some(h),
        Err(_) => set_audio(&mut kit, with, crate::session::open_engine_value(with)),
    }
    // The main menu needs the fonts only (not the library or the window): it is built now, while the library opens on
    // its thread. Its size is the default window's; the first frame sets the real one.
    let early = fonts.and_then(|(job, dir)| {
        let (sel, menu_fonts) = job.join().ok()?.ok()?;
        Some((sel, crate::lazer_menu::LazerMenu::new(menu_fonts, &dir, [1280.0, 720.0])))
    });
    crate::say!("startup: main menu built at {:.0} ms", crate::hub::since_start_ms());
    RunPrep { with, kit, early, audio_pending, prepared_select: None }
}

/// Shows the song menu and the plays it starts, until the player quits.
/// Runs the menu and the plays it starts, in one window, until the player quits.
pub fn run(args: Args) -> Result<(), String> {
    // The library (~82k difficulties), the stable menu's compact model of it and (when lazer's song select is
    // wanted) that select's sets open on a helper thread while this one prepares the sound device and the menu,
    // so the window thread pays none of them first.
    let opening = {
        let args = args.clone();
        std::thread::Builder::new().name("library-open".into()).spawn(move || loader::open_library(&args).map(|lib| {
            crate::say!("startup: library read at {:.0} ms", hub::since_start_ms());
            let lib = Arc::new(lib);
            // Two passes over every set that share nothing: side by side.
            let (model, prepared) = std::thread::scope(|s| {
                let model = s.spawn(|| loader::prepared_model(&lib));
                let prepared = loader::prepared_select(&lib);
                (model.join().expect("prepare the stable menu's model"), prepared)
            });
            (model, prepared, lib)
        })).map_err(|e| e.to_string())?
    };
    let mut prep = prepare_run(&args);
    crate::lazer_settings::prepare_panel_until(|| opening.is_finished());
    let (model, prepared, lib) = opening.join().map_err(|_| "the library thread stopped".to_string())??;
    // The open's transients (index parsing, the prepared model) are freed by now; hand their pages back.
    crate::app::trim_heap();
    prep.prepared_select = prepared;
    crate::say!("startup: library open at {:.0} ms", hub::since_start_ms());
    crate::stable_scores::start(Arc::clone(&lib), args.index.is_some());
    crate::profile::start(Arc::clone(&lib), args.index.is_some());
    loader::refresh_stable_in_background(&args);
    // lazer imports from stable only when the player asks for it. Pure still lists the Songs folder, read only.
    if !crate::edition::pure() && let (Some(songs), Some(ledger)) = (loader::stable_songs_dir(&args), crate::stable_osz::ledger_path()) {
        // listing the top of a big Songs folder is a disk read the window does not wait for: after the first menu frame, on a thread
        let args = args.clone();
        let _ = std::thread::Builder::new().name("stable-osz".into()).spawn(move || {
            hub::wait_first_frame(Duration::from_secs(20));
            let n = crate::stable_osz::offer_new(&songs, &ledger, &args);
            if n > 0 {
                crate::say!("stable songs: {n} .osz file(s) stable has not extracted yet, importing a copy");
            }
        });
    }
    let mut list = StableMenu::new_prepared(Arc::clone(&lib), model);
    run_menu(&lib, &mut list, &args, prep)
}

/// Shows the song menu and the plays it starts, until the player quits.
pub fn run_menu(lib: &Arc<Library>, list: &mut StableMenu, args: &Args, prep: RunPrep) -> Result<(), String> {
    let RunPrep { with, mut kit, early, audio_pending, prepared_select } = prep;
    if let Some(h) = audio_pending {
        match h.join() {
            Ok(engine) => set_audio(&mut kit, with, engine),
            Err(_) => crate::diag_warn!("music preview off: the audio thread stopped"),
        }
    }
    let mut el = crate::event_loop::take()?;
    el.set_control_flow(ControlFlow::Poll);
    let mut menu = MenuApp::new(lib, list, args.mods, with, args.menu_script.clone(), kit.audio.clone(), early);
    // Keep the command-line skin override separate from changes made in Settings.
    menu.skin_override = args.skin.as_deref();
    menu.set_prepared_select(prepared_select);
    let mut game = Game {
        menu: Some(menu),
        lib: Some(Arc::clone(lib)),
        play: None,
        #[cfg(target_os = "macos")]
        opening: None,
        first_play: None,
        kit,
        args: with.clone(),
        proxy: el.create_proxy(),
        window: None,
        started: false,
        failed: None,
        applied: settings::current(),
        watcher: settings::Watcher::new(),
        base_args: args.clone(),
        mods: ModifiersState::empty(),
        cursor_taps: Default::default(),
        solo_flow: ScreenFlow::standalone(),
        listing_wanted: false,
        skin_panel: Default::default(),
        scan_seen: None,
        scan_paused: false,
        stars: loader::StarFeed::start(Arc::clone(lib)),
        stars_taken: 0,
        pending: None,
        loading: None,
        loader_pick: None,
        focus: FocusGuard::default(),
        win_key: crate::input_modes::WinKeyBlocker::new(),
        cursor_confiner: crate::input_modes::CursorConfiner::new(),
        focused: true,
        visibility: crate::pacing::Visibility::default(),
        replay_watch: None,
        replay_lib: None,
        play_housekeeping: None,
        window_size: None,
    };
    crate::clipboard::install();
    let _win_timer = crate::pacing::WindowsTimerGuard::acquire();
    crate::pacing::set_game_priority(true);
    let ran = osu_lazer::hover::with_hover_session(|| el.run_app_on_demand(&mut game)).map_err(|e| e.to_string());
    crate::pacing::set_game_priority(false);
    crate::say!("timing: event loop returned at {:.0} ms of the run", hub::since_start_ms());
    diag::flush();
    ran?;
    let failed = game.failed.take();
    // the window and renderer go first (the display is back at once); the sound engine and the rest after
    game.play = None;
    game.menu = None;
    game.window = None;
    drop(game);
    crate::say!("timing: window and sound released at {:.0} ms of the run", hub::since_start_ms());
    // lazer applies a downloaded update when the game exits; a click on the ready notification also starts the new version
    crate::updater::finish();
    failed.map_or(Ok(()), Err)
}

impl Game<'_, '_> {
    /// Draws a frame of the play that the cursor's own messages hold back (see `App::frame_overdue`).
    fn draw_overdue(&mut self, el: &ActiveEventLoop, id: WindowId) {
        if cfg!(windows) && self.play.as_ref().is_some_and(|p| p.frame_overdue()) {
            self.window_event(el, id, WindowEvent::RedrawRequested);
        }
    }

    /// The stable Songs scan, once per loop turn: stopped while a play is on (and from the pick on), shown as a line
    /// on the menu while it reads folders, and its new library swapped into the open menu when it is ready.
    fn tick_scan(&mut self) {
        let playing = self.play.is_some() || self.preparing();
        if playing != self.scan_paused {
            self.scan_paused = playing;
            loader::set_scan_paused(playing);
        }
        if let Some(feed) = self.stars.as_mut() {
            feed.set_paused(playing);
        }
        if playing {
            return;
        }
        let Some(menu) = self.menu.as_mut() else { return };
        if let Some(feed) = self.stars.as_mut() {
            let got = feed.poll();
            if !got.is_empty() {
                let before = self.stars_taken;
                self.stars_taken += menu.apply_stars(&got);
                if before == 0 || before / 10_000 != self.stars_taken / 10_000 {
                    crate::say!("stars: the menu has {} star ratings from the background rater (at {:.0} ms of the run)", self.stars_taken, hub::since_start_ms());
                }
            }
        }
        let seen = loader::scan_counts();
        if seen != self.scan_seen {
            self.scan_seen = seen;
            menu.list.menu.set_scan_note(seen.and_then(|(d, t, f)| osu_menu::scan_line(d, t, f)));
        }
        if std::mem::take(&mut menu.want_listing) {
            self.listing_wanted = true;
        }
        if crate::lazer_listing::take_imported() {
            loader::reopen_in_background(&self.base_args);
        }
        if let Some((lib, model, prepared)) = loader::take_fresh_library() {
            menu.swap_library_prepared(Arc::clone(&lib), model, prepared);
            // Maps this library knows that the first stable-scores listing refused as unknown now
            // list their plays, without a restart (off the window thread, replacing the first list).
            crate::stable_scores::relist(Arc::clone(&lib), self.base_args.index.is_some());
            crate::profile::refresh(Arc::clone(&lib), self.base_args.index.is_some());
            // The old worker stops when it is dropped; the new library gets its own.
            self.stars = loader::StarFeed::start(Arc::clone(&lib));
            crate::say!("stable songs: menu now lists {} sets", lib.sets().len());
            self.lib = Some(lib);
        }
        // The listing's "go to the beatmap", after a fresh library swap so a set its import just brought is
        // found at once; while the reopen is still running the menu keeps it pending for that swap.
        if let Some(online_id) = crate::lazer_listing::take_present() {
            menu.present_set(online_id);
        }
        // Dropped `.osz` files are in the songs folder now: the menu lists them without a restart. Dropped `.osk`
        // files are skins; the line says what happened either way.
        if let Some(done) = crate::dropped::take() {
            if let Some((lib, model)) = done.library {
                let lib = Arc::new(lib);
                menu.swap_library(Arc::clone(&lib), model);
                crate::stable_scores::relist(Arc::clone(&lib), self.base_args.index.is_some());
                crate::profile::refresh(Arc::clone(&lib), self.base_args.index.is_some());
                self.stars = loader::StarFeed::start(Arc::clone(&lib));
                self.lib = Some(lib);
            }
            // Keep the imported names for the Skin menu, even if Settings is still warming up.
            if let Some(names) = done.skin_names {
                hub::with(|h| {
                    if let Some(panel) = &mut h.lazer_options {
                        panel.refresh_skins(names);
                    } else {
                        h.pending_skin_names = Some(names);
                    }
                });
            }
            crate::say!("import: {}", done.message);
            menu.screens.notice = Some(crate::notice::Notice::new(done.message));
        }
    }

    /// Ctrl+F11 (the stats overlay) and Ctrl+O (the options panel), and the options panel's own input while it is
    /// open. Returns true when the event is used up and the screens must not see it.
    /// Keeps the window and the frame together: exclusive fullscreen is left on focus loss and re-entered on focus gain
    /// (see [`FocusGuard`]), and a frame is never drawn for a size the window no longer has.
    fn follow_window(&mut self, event: &WindowEvent) {
        let Some(w) = self.window.clone() else { return };
        if matches!(event, WindowEvent::Resized(_) | WindowEvent::Moved(_) | WindowEvent::ScaleFactorChanged { .. }) {
            crate::fps_view::refresh_monitor(&w);
            self.cursor_confiner.invalidate();
        }
        match event {
            WindowEvent::Focused(focused) => {
                if self.focused != *focused {
                    crate::track_fx::active_changed(*focused, settings::current().inactive_volume);
                }
                self.focused = *focused;
                crate::fps_view::set_window_active(*focused);
                crate::pacing::set_game_priority(*focused);
                self.cursor_confiner.invalidate();
                if !focused {
                    self.cursor_taps.clear();
                    // Off at once, not at the next settle: the clip and the hook belong to the focused window.
                    self.release_input_blocking();
                }
                // recorded before any overlay is offered the event: a hold in a dialog in another tree
                // aborts on focus loss even when its release then happens outside the window
                hub::with(|h| h.window_focused = *focused);
                let current = w.fullscreen().filter(|f| matches!(f, Fullscreen::Exclusive(_)));
                match self.focus.on_focus(*focused, current.is_some(), Instant::now()) {
                    FocusAction::Minimise => {
                        self.focus.mode = current;
                        w.set_fullscreen(None);
                        w.set_minimized(true);
                    }
                    FocusAction::Restore => {
                        w.set_minimized(false);
                        if let Some(m) = self.focus.mode.take() {
                            w.set_fullscreen(Some(m));
                        }
                    }
                    FocusAction::None => {}
                }
            }
            WindowEvent::Resized(s) => {
                self.window_size = Some([s.width as f32, s.height as f32]);
                self.focus.missed_resize(Some(*s), *s);
            }
            WindowEvent::RedrawRequested => {
                // During active gameplay, poll missed resizes at ~20 Hz instead of calling GetClientRect every frame.
                if self.play.is_some() && self.window_size.is_some() && self.play_housekeeping.is_some_and(|t| t.elapsed() < Duration::from_millis(50)) {
                    return;
                }
                let actual = w.inner_size();
                self.window_size = Some([actual.width as f32, actual.height as f32]);
                let Some(s) = self.focus.missed_resize(None, actual) else { return };
                crate::diag_warn!("the window is {}x{} but no resize said so: the frame follows the window", s.width, s.height);
                if let Some(p) = self.play.as_mut() {
                    p.window_event(WindowEvent::Resized(s));
                } else if let Some(m) = self.menu.as_mut() {
                    m.window_event(WindowEvent::Resized(s));
                }
            }
            _ => {}
        }
    }

    /// The one pointer every overlay sees. While relative play owns the pointer that is the play's drawn
    /// cursor, not the clipped physical one: its position is recorded on the hub and each change of it is
    /// routed to the overlays as a pointer move (see `hub::set_drawn_pointer`). Called before every window
    /// event is routed and at every settle, so a click hit-tests at the cursor as drawn at that click.
    fn feed_drawn_pointer(&mut self) {
        let drawn = self.play.as_mut().and_then(|p| p.drawn_pointer_now());
        if let Some(moved) = hub::set_drawn_pointer(drawn) {
            self.hub_event(&moved);
        }
    }

    /// Keeps the window's IME allowed exactly while a text box has the focus (framework: `TextInputSource` activation
    /// on focus, deactivation on focus loss), with the candidate window at the box's caret/selection rectangle
    /// (`updateImeWindowPosition`). A rectangle drawn inside the view gains the view's origin (see
    /// [`ime_view_origin`]). Called once per redraw; winit is only told again when something actually changed.
    fn sync_ime(&self) {
        type ImeSyncKey = (bool, i32, i32, u32, u32);
        thread_local! {
            static LAST: std::cell::Cell<Option<ImeSyncKey>> = const { std::cell::Cell::new(None) };
        }
        let Some(w) = &self.window else { return };
        let mut rect: Option<(osu_ui::Vec2, osu_ui::Vec2)> = None;
        let mut from_menu = false;
        if crate::lazer_listing::is_open() {
            rect = crate::lazer_listing::ime_rect();
        } else if crate::lazer_settings::is_open() {
            rect = crate::lazer_settings::ime_rect();
        } else if hub::with(|h| h.options.is_open()) {
            rect = hub::with(|h| h.options.ime_rect());
        } else if let Some(m) = &self.menu {
            rect = m.ime_rect();
            from_menu = rect.is_some();
        }
        let allowed = rect.is_some();
        let (mut px, mut py, mut pw, mut ph) = (0i32, 0i32, 0u32, 0u32);
        if let Some((pos, size)) = rect {
            let (ox, oy) = ime_view_origin(from_menu, crate::scaling::overlays_unscaled(), osu_render::view_state().view);
            px = (pos.x + ox).round() as i32;
            py = (pos.y + oy).round() as i32;
            pw = size.x.max(0.0).round() as u32;
            ph = size.y.max(0.0).round() as u32;
        }
        let key = (allowed, px, py, pw, ph);
        if LAST.with(|l| l.get()) == Some(key) {
            return;
        }
        LAST.with(|l| l.set(Some(key)));
        w.set_ime_allowed(allowed);
        if allowed {
            w.set_ime_purpose(winit::window::ImePurpose::Normal);
            w.set_ime_cursor_area(winit::dpi::PhysicalPosition::new(px, py), winit::dpi::PhysicalSize::new(pw, ph));
        }
    }

    fn hub_event(&mut self, event: &WindowEvent) -> bool {
        // the real left-button state, recorded before any overlay can capture the press or the release:
        // a dialog hold in another tree (Maintenance's, song select's) aborts against this, because its
        // own tree may never be told the button came up (the notification panel captures `MouseUp`s)
        if let WindowEvent::MouseInput { state, button, .. } = event {
            let down = *state == ElementState::Pressed;
            if *button == MouseButton::Left {
                hub::with(|h| h.mouse_left_down = down);
            }
            let visible = self.play.as_ref().map_or(self.menu.is_some(), |p| p.draws_menu_cursor()) && crate::lazer_select::wanted();
            self.cursor_taps.button(*button, down, visible, self.kit.audio.as_deref());
        }
        // lazer: `GlobalAction.TakeScreenshot` (F12 by default) works on every screen and overlay (settings, mod select, the notification panel,
        // dialogs, the toasts), so it is taken before any of them can swallow it.
        if let WindowEvent::KeyboardInput { event: ke, .. } = event
            && let Some(take) = screenshot_key(ke.physical_key, crate::keys::active().screenshot, self.mods.control_key(), crate::lazer_settings::is_listening_for_key(), ke.state == ElementState::Pressed, ke.repeat)
        {
            if take {
                crate::screenshot::request();
            }
            return true;
        }
        // Before the overlays too: the framework's bindings work on every screen.
        if let WindowEvent::KeyboardInput { event: ke, .. } = event
            && crate::edition::pure()
            && crate::play_keys::cycles_frame_sync(ke.physical_key, self.mods, crate::lazer_settings::is_listening_for_key())
        {
            if ke.state == ElementState::Pressed && !ke.repeat {
                settings::update(|s| s.frame_limit = crate::play_keys::next_frame_limit(s.frame_limit));
            }
            return true;
        }
        // the update notifications sit above everything: a press on a toast is theirs
        if crate::updater::route(event) {
            return true;
        }
        // lazer's volume overlay (above the toolbar): Alt+scroll, the volume keys, and the pointer over it while it shows
        if crate::lazer_volume::route_ready(event, self.mods, self.menu.is_some() || self.play.is_some()) {
            return true;
        }
        // lazer's toolbar sits above the settings overlay: its bar takes the presses over it
        if crate::lazer_toolbar::route(event) {
            return true;
        }
        // the stable options overlay's search box: IME is allowed while it is open (sync_ime); the composition is
        // drawn in the box, a commit enters its text and a closed input method drops the composition
        if let WindowEvent::Ime(ime) = event
            && hub::with(|h| h.options.is_open())
        {
            use winit::event::Ime;
            match ime {
                Ime::Preedit(text, cursor) => hub::with(|h| h.options.ime_preedit(text, *cursor)),
                Ime::Commit(text) => hub::with(|h| h.options.ime_commit(text)),
                Ime::Disabled => hub::with(|h| h.options.ime_disabled()),
                Ime::Enabled => {}
            }
            return true;
        }
        // lazer's notification panel (Ctrl+N): shown, it blocks the keys and the mouse below the toolbar, and a click outside closes it
        if crate::updater::route_panel(event, self.mods) {
            return true;
        }
        // osu-rs's changelog panel: shown, the same (the toolbar above it was already asked, so its button toggles it shut)
        if crate::changelog::route_panel(event, self.mods) {
            return true;
        }
        // Presentation=Lazer: lazer's settings overlay, while it is open, takes the pointer and the keys
        // the beatmap listing is an overlay of its own; it takes the pointer and keys while it is open
        let before = hub::with(|h| h.pointer);
        let moved = |event: &WindowEvent| {
            if let WindowEvent::CursorMoved { position, .. } = event {
                crate::menu_cursor::overlay_moved(before, [position.x as f32, position.y as f32]);
            }
        };
        // osu-rs's local profile page: the same, nothing under it hears the pointer or the keys
        if crate::lazer_profile::route(event, self.mods) || crate::lazer_listing::route(event, self.mods) {
            moved(event);
            self.sync_options_cursor();
            return true;
        }
        if crate::lazer_settings::route(event, self.mods) {
            moved(event);
            self.sync_settings();
            self.sync_options_cursor();
            return true;
        }
        let used = match event {
            WindowEvent::ModifiersChanged(m) => {
                self.mods = m.state();
                false
            }
            WindowEvent::CursorMoved { position, .. } => hub::with(|h| {
                h.pointer = [position.x as f32, position.y as f32];
                if h.options.is_open() {
                    crate::menu_cursor::overlay_moved(before, h.pointer);
                } else {
                    crate::menu_cursor::screen_moved();
                }
                h.options.pointer_moved(h.pointer);
                h.options.is_open()
            }),
            WindowEvent::MouseInput { state, button, .. } => hub::with(|h| {
                if !h.options.is_open() {
                    return false;
                }
                if *button == MouseButton::Left {
                    if *state == ElementState::Pressed {
                        let p = h.pointer;
                        h.options.click(p);
                    } else {
                        h.options.release();
                    }
                }
                true
            }),
            WindowEvent::MouseWheel { delta, .. } => hub::with(|h| {
                let (delta, _) = crate::scroll_input::from_winit(delta);
                h.options.wheel(delta.y);
                h.options.is_open()
            }),
            WindowEvent::KeyboardInput { event: ke, .. } => {
                let pressed = ke.state == ElementState::Pressed;
                match ke.physical_key {
                    PhysicalKey::Code(KeyCode::Enter) if self.mods.alt_key() => {
                    // Alt+Enter: windowed and fullscreen, as in stable.
                    if pressed && !ke.repeat {
                        let full = self.window.as_ref().is_some_and(|w| w.fullscreen().is_some());
                        let next = if full { DisplayMode::Windowed } else { DisplayMode::Fullscreen };
                        if let Some(w) = &self.window {
                            w.set_fullscreen(fullscreen_of(next, w, self.applied.fullscreen_size));
                        }
                        self.applied.display = next;
                        settings::update(|s| s.display = next);
                    }
                    true
                }
                    PhysicalKey::Code(KeyCode::F11) if self.mods.control_key() && !crate::edition::pure() => {
                        if pressed && !ke.repeat {
                            let full = hub::with(|h| {
                                let full = h.overlay.visible();
                                h.overlay.set_visible(false); // release a --stats override
                                full
                            });
                            settings::update(|s| s.set_fps_display(if full { 0 } else { s.fps_display() + 1 }));
                        }
                        true
                    }
                    // Ctrl+Shift+D: write the diagnostics log and show where it is (menu, pause, results).
                    PhysicalKey::Code(KeyCode::KeyD) if self.mods.control_key() && self.mods.shift_key() && !crate::edition::pure() => {
                        if pressed && !ke.repeat {
                            self.export_diagnostics();
                        }
                        true
                    }
                    // Alt+Home: the toolbar's home button (`GlobalAction.Home`)
                    PhysicalKey::Code(KeyCode::Home) if self.mods.alt_key() => {
                        if pressed && !ke.repeat {
                            crate::lazer_toolbar::home_pressed();
                        }
                        true
                    }
                    PhysicalKey::Code(KeyCode::KeyB) if self.mods.control_key() => {
                        if pressed && !ke.repeat {
                            self.toggle_listing();
                        }
                        true
                    }
                    PhysicalKey::Code(KeyCode::KeyO) if self.mods.control_key() => {
                        if pressed && !ke.repeat {
                            self.toggle_options();
                        }
                        true
                    }
                    PhysicalKey::Code(code) => hub::with(|h| {
                        let ctrl = self.mods.control_key();
                        if !h.options.is_open() {
                            return false;
                        }
                        if pressed {
                            let text = ke.text.as_ref().map(|t| t.as_str());
                            h.options.key_event(code, text, ctrl);
                        }
                        true
                    }),
                    _ => false,
                }
            }
            _ => false,
        };
        self.sync_settings();
        self.sync_options_cursor();
        used
    }

    /// Ctrl+Shift+D: exports the diagnostics log and says where it went. During gameplay itself nothing happens (the
    /// file write would be a hitch); pause first.
    fn export_diagnostics(&mut self) {
        if self.play.as_ref().is_some_and(|p| !p.can_export()) {
            return;
        }
        let mut shown = None;
        diag::export_and_reveal(|m| shown = Some(m));
        let Some(text) = shown else { return };
        if let Some(p) = self.play.as_mut() {
            p.notify(text);
        } else if let Some(menu) = self.menu.as_mut() {
            menu.screens.notice = Some(crate::notice::Notice::new(text));
        }
    }

    fn window_size(&self) -> [f32; 2] {
        self.window.as_ref().map_or([1920.0, 1080.0], |w| {
            let s = w.inner_size();
            [s.width as f32, s.height as f32]
        })
    }

    fn finish_options_open(&mut self, lazer: bool, open: bool) {
        if open {
            // lazer's settings over a menu screen: the drawn menu cursor follows the pointer over it (`menu_cursor`), the system one stays hidden
            if let Some(w) = &self.window
                && !self.play.as_ref().map_or(self.menu.as_ref().is_some_and(|m| lazer || m.has_skin_cursor()), |p| lazer && p.draws_menu_cursor())
            {
                w.set_cursor_visible(true);
            }
            // every opening pauses a running play, also when another overlay (the beatmap listing) is up already
            self.overlay_opened();
        }
        self.sync_options_cursor();
    }

    // lazer: Player.cs Player.updateGameplayState
    fn options_blocked(&mut self) -> bool {
        crate::edition::pure() && self.play.as_mut().is_some_and(|p| {
            p.local_user_playing_state() == crate::input_modes::LocalUserPlayingState::Playing
        })
    }

    fn toggle_options(&mut self) {
        if self.options_blocked() {
            return;
        }
        // Presentation=Lazer: lazer's settings overlay; the old panel stays for Stable (and when the overlay cannot be built)
        let lazer = settings::presentation() == settings::Presentation::Lazer && !hub::with(|h| h.options.is_open()) && crate::lazer_settings::toggle(self.window_size());
        let open = if lazer {
            crate::lazer_settings::is_open()
        } else if crate::edition::pure() {
            return;
        } else {
            let open = !hub::with(|h| h.options.is_open());
            hub::with(|h| h.options.set_open(open));
            open
        };
        self.finish_options_open(lazer, open);
    }

    fn open_options_at_offset(&mut self) {
        if self.options_blocked() {
            return;
        }
        let lazer = settings::presentation() == settings::Presentation::Lazer && !hub::with(|h| h.options.is_open()) && crate::lazer_settings::open_at_offset(self.window_size());
        let open = if lazer {
            crate::lazer_settings::is_open()
        } else if crate::edition::pure() {
            return;
        } else {
            hub::with(|h| h.options.set_open(true));
            true
        };
        self.finish_options_open(lazer, open);
    }

    /// An overlay opened: the flow notes it, and a running play waits behind it through its own pause path, as the pause key does.
    fn overlay_opened(&mut self) {
        let flow = match self.menu.as_mut() {
            Some(m) => &mut m.screens,
            None => &mut self.solo_flow,
        };
        if flow.open_options() == Build::Pause
            && let Some(p) = self.play.as_mut()
        {
            p.pause_for_options();
        }
    }

    /// lazer's beatmap listing (Ctrl+B, the toolbar button, the main menu's browse button): only in the Lazer presentation,
    /// with the downloads setting on, and not over a play.
    fn toggle_listing(&mut self) {
        if crate::edition::pure() {
            return;
        }
        if settings::presentation() != settings::Presentation::Lazer || self.play.is_some() || self.preparing() {
            return;
        }
        if !settings::online_downloads() {
            // Browse is greyed while the downloads setting is off: say why (lazer's toast)
            let why = "Browse is off: turn on \"Online beatmap downloads\" in settings (Ctrl+O) to search and download maps.";
            let _ = crate::updater::post_simple(why, None, self.window_size());
            return;
        }
        let known = self.lib.as_ref().map(|l| l.sets().iter().filter_map(|s| s.online_id).collect()).unwrap_or_default();
        // the listing opens only over menus: the drawn menu cursor follows the pointer over it, the system one stays hidden
        // lazer's fullscreen overlays close each other (`OsuGame`): the listing takes the profile page's place
        crate::lazer_profile::close();
        let _ = crate::lazer_listing::toggle(self.window_size(), || known);
        self.sync_options_cursor();
    }

    /// One place for the cursor when the options panel goes from open to closed, however it closed (Ctrl+O, Escape,
    /// the Back button, a click outside): the play's own wish, or hidden under the menu's drawn cursor.
    fn sync_options_cursor(&mut self) {
        // the one place that asks the overlays (the old panel, lazer's settings, the beatmap listing, the profile page) whether one is up
        let open = hub::with(|h| h.options.is_open()) || crate::lazer_settings::is_open() || crate::lazer_listing::is_open() || crate::lazer_profile::is_open();
        let flow = match self.menu.as_mut() {
            Some(m) => &mut m.screens,
            None => &mut self.solo_flow,
        };
        if open == flow.options_open() {
            return;
        }
        if open {
            self.overlay_opened();
        } else {
            let _ = flow.close_options();
            if let Some(w) = &self.window {
                w.set_cursor_visible(cursor_after_options(self.play.as_ref().map(|p| p.want_cursor()), self.menu.is_some()));
            }
        }
    }

    /// Whether the stable art is wanted: the stable screens draw it (Presentation=Stable).
    fn stable_ui_wanted(&self) -> bool {
        settings::presentation() == settings::Presentation::Stable
    }

    /// The player switched to Presentation=Stable while the menu is up: the stable art the lazer run skipped is loaded now
    /// and the menu is given it. (A play loads its own when it starts.)
    fn load_stable_ui_if_wanted(&mut self) {
        if !self.stable_ui_wanted() || self.kit.ui.is_some() {
            return;
        }
        if let Some(menu) = self.menu.as_mut() {
            menu.load_stable_ui(&mut self.kit);
        }
    }

    /// Gives what the panel changed to the window and the screens.
    fn sync_settings(&mut self) {
        let Some(now) = self.watcher.poll() else { return };
        if now == self.applied {
            return;
        }
        if display_changed(&self.applied, &now)
            && let Some(w) = &self.window
        {
            // lazer: FrameworkSetting.WindowMode's change handler moves the window to the new mode at once, and
            // `SizeFullscreen`'s change switches the display mode it offers.
            w.set_fullscreen(fullscreen_of(now.display, w, now.fullscreen_size));
            feed_display_modes(w);
        }
        if now.output_device != self.applied.output_device {
            // lazer: the `AudioDevice` bindable re-initialises the device on every change; ours reopens
            // the one engine for the run, carrying music/clock/samples over (`set_output_device`).
            if let Some(a) = &self.kit.audio {
                let picked = now.output_device.clone().unwrap_or_else(|| "Default".into());
                match a.set_output_device(now.output_device.clone()) {
                    Ok(true) => crate::say!("audio: output device switched live to {picked}"),
                    Ok(false) => {}
                    Err(e) => crate::diag_warn!("audio: cannot switch output device to {picked}: {e}"),
                }
            }
        }
        if now.display == DisplayMode::Windowed
            && now.windowed_size != self.applied.windowed_size
            && let Some(w) = &self.window
        {
            // lazer: `LayoutSettings`' windowed resolution moves and resizes the window (`WindowedSize`).
            let _ = w.request_inner_size(PhysicalSize::new(now.windowed_size[0], now.windowed_size[1]));
        }
        if now.skin != self.applied.skin {
            // The next play loads the skin again; the old one's pictures are freed then.
            self.kit.discard_skin();
        }
        if let Some(p) = self.play.as_mut().or(self.pending.as_mut()) {
            p.apply_settings(&now);
        }
        if let Some(menu) = self.menu.as_mut() {
            menu.apply_settings(&now);
        }
        self.applied = now;
        self.load_stable_ui_if_wanted();
    }


    /// Back in the menus the sound device returns to shared mode (exclusive is for play only, unless `--exclusive`
    /// asked for the whole run).
    fn shared_audio_for_menu(&mut self) {
        if self.args.exclusive {
            return;
        }
        if let Some(a) = &self.kit.audio {
            let t = Instant::now();
            match a.set_exclusive(false) {
                Ok(true) => crate::say!("audio: shared again for the menu ({:.0} ms to switch)", t.elapsed().as_secs_f64() * 1000.0),
                Ok(false) => {}
                Err(e) => crate::diag_warn!("audio: cannot switch back to shared mode: {e}"),
            }
        }
    }

    fn attach_first_screen(&mut self, el: &ActiveEventLoop, window: Arc<Window>, host: Renderer) {
        if let Some((args, loaded)) = self.first_play.take() {
            match app::Ahead::read(args, loaded, false).and_then(|ahead| app::new_play(self.proxy.clone(), ahead, false, &mut self.kit, false)) {
                Ok(play) => self.start_play(el, play, (window, host)),
                Err(e) => self.fail(el, e),
            }
        } else if let Some(menu) = self.menu.as_mut() {
            let _scope = hub::startup_scope(|| "resumed: menu.attach (whole)".into());
            menu.attach(window, host, &mut self.kit);
        }
    }

    fn fail(&mut self, el: &ActiveEventLoop, msg: String) {
        crate::diag_warn!("osu-app: {msg}");
        self.failed = Some(msg);
        self.quit(el);
    }

    /// Ends the run: the window goes first, the teardown after.
    fn quit(&mut self, el: &ActiveEventLoop) {
        // a clean end (also an error shown to the player) is not a driver crash
        crate::gpu_guard::clean_exit();
        // Before the window hides: `exiting` runs only after the loop winds down, and a clip left on until then
        // would trap the desktop pointer behind a hidden window.
        self.release_input_blocking();
        if let Some(w) = &self.window {
            vanish(w);
        }
        el.exit();
    }

    /// Starts `play` on the window and renderer that were taken out.
    fn start_play(&mut self, el: &ActiveEventLoop, mut play: Box<App>, gfx: (Arc<Window>, Renderer)) {
        self.close_skin_browser();
        match play.attach(gfx.0, gfx.1, &mut self.kit) {
            Ok(()) => {
                hub::set_background(play.background());
                self.play = Some(play);
                if let Some(menu) = self.menu.as_mut() { menu.release_search_index() }
            }
            Err(e) => {
                // Back to the menu with the reason (the play kept the window and renderer for this).
                let gfx = play.detach(&mut self.kit, None);
                play.release(&mut self.kit);
                match (gfx, self.menu.as_mut()) {
                    (Some(g), Some(menu)) => {
                        let _ = menu.screens.play_failed(e);
                        menu.attach(g.0, g.1, &mut self.kit);
                    }
                    _ => self.fail(el, e),
                }
            }
        }
    }

    /// lazer's toolbar: whether the screen on the window wants it, and what the player clicked on it.
    fn sync_toolbar(&mut self) {
        let wanted = settings::presentation() == settings::Presentation::Lazer && self.play.is_none() && !self.preparing() && self.menu.as_ref().is_some_and(|m| m.toolbar_wanted());
        if wanted || crate::hub::with(|h| h.lazer_toolbar.is_some()) {
            // lazer: PlayerLoader and Results lock the current ruleset until returning to song select.
            use crate::screen_flow::Screen;
            let locked = self.play.is_some() || self.menu.as_ref().is_some_and(|m| matches!(m.screens.screen(), Screen::Loader | Screen::Results));
            crate::lazer_toolbar::set_wanted(wanted, locked, self.window_size());
        }
        for a in crate::lazer_toolbar::take_actions() {
            match a {
                crate::lazer_toolbar::ToolbarAction::ToggleSettings => self.toggle_options(),
                crate::lazer_toolbar::ToolbarAction::ToggleBeatmapListing => self.toggle_listing(),
                // Pure has neither page: lazer's are online.
                crate::lazer_toolbar::ToolbarAction::ToggleProfile | crate::lazer_toolbar::ToolbarAction::ToggleChangelog if crate::edition::pure() => {}
                // osu-rs's local profile page (lazer opens its login popover there): not over a play
                crate::lazer_toolbar::ToolbarAction::ToggleProfile if self.play.is_none() && !self.preparing() => {
                    let _ = crate::lazer_profile::toggle(self.window_size(), self.lib.clone());
                    self.sync_options_cursor();
                }
                crate::lazer_toolbar::ToolbarAction::ToggleProfile => {}
                // lazer: `ToolbarNotificationButton` -> `NotificationOverlay.ToggleVisibility`
                crate::lazer_toolbar::ToolbarAction::ToggleNotifications => {
                    crate::updater::panel_input(crate::updater::PanelEvent::Toggle);
                }
                crate::lazer_toolbar::ToolbarAction::ToggleChangelog => {
                    crate::changelog::panel_input(crate::changelog::PanelEvent::Toggle);
                }
                crate::lazer_toolbar::ToolbarAction::Home => {
                    if let Some(m) = self.menu.as_mut().filter(|m| m.toolbar_wanted()) {
                        m.go_home();
                    }
                }
            }
        }
    }

    /// Updates: the check starts once the menu is up; the notifications follow the worker (not during a play); a click on "Update ready
    /// to install" quits through the normal path, and `updater::finish` puts the update in place after the window is gone.
    fn sync_updater(&mut self, el: &ActiveEventLoop, size: [f32; 2]) {
        // a few seconds in: the start-up animations and the library are done, and the worker thread competes with nothing
        if self.menu.is_some() && self.started && hub::since_start_ms() > 3000.0 {
            crate::updater::maybe_start();
        }
        let in_gameplay = self.play.is_some() || self.preparing();
        // lazer: `Player` turns the overlays off while the play runs (not paused, failed or over)
        let disabled = self.play.as_ref().is_some_and(|p| !p.can_export());
        crate::updater::set_activation_disabled(disabled);
        crate::changelog::set_activation_disabled(disabled);
        if crate::updater::frame(in_gameplay, size) {
            self.quit(el);
        }
    }

    /// The replay folder watcher (`crate::replay_watch`): started once the menu is
    /// up when a folder is set (`--watch-replays`, else the settings folder); the
    /// polling itself runs on its thread and is paused while a play runs. Its
    /// finished events become notifications here, and a clicked one starts the
    /// replay on its map. Returns true when that just started a play (the caller
    /// stops the settle there, as a pick does).
    fn sync_replay_watch(&mut self, el: &ActiveEventLoop) -> bool {
        if self.play.is_some() || self.preparing() {
            if let Some(w) = &self.replay_watch {
                w.set_paused(true);
            }
            return false;
        }
        if self.menu.is_none() {
            return false;
        }
        if self.replay_watch.is_none() {
            let Some(folder) = self.args.watch_replays.clone() else { return false };
            match crate::replay_watch::Handle::start(folder.clone(), self.lib.clone()) {
                Some(w) => {
                    crate::say!("replay-watch: watching {}", folder.display());
                    self.replay_watch = Some(w);
                    self.replay_lib = self.lib.clone();
                }
                None => {
                    // Once, loudly: clearing the folder keeps this from retrying every settle.
                    crate::diag_warn!("replay-watch: no thread could be started to watch {}", folder.display());
                    self.args.watch_replays = None;
                    return false;
                }
            }
        }
        if let Some(lib) = self.lib.clone()
            && !self.replay_lib.as_ref().is_some_and(|seen| Arc::ptr_eq(seen, &lib))
        {
            self.replay_watch.as_ref().expect("just started").set_lib(lib.clone());
            self.replay_lib = Some(lib);
        }
        let events = self.replay_watch.as_ref().expect("just started").take();
        let size = self.window.as_ref().map(|w| {
            let s = w.inner_size();
            [s.width as f32, s.height as f32]
        });
        let tell = |text: String, m: &mut MenuApp| {
            let posted = size.is_some_and(|sz| crate::updater::post_simple(&text, None, sz));
            if !posted {
                m.screens.notice = Some(crate::notice::Notice::new(text));
            }
        };
        for event in events {
            match event {
                crate::replay_watch::Event::Found(f) => {
                    let text = f.notification_text();
                    let posted = f.title.is_some() && size.is_some_and(|sz| crate::updater::post_replay(&text, f.path.clone(), sz));
                    if posted {
                        continue;
                    }
                    // No map (or no toast): the plain line, nothing to click.
                    if let Some(m) = self.menu.as_mut() {
                        tell(text, m);
                    }
                }
                crate::replay_watch::Event::Error(text) => {
                    if let Some(m) = self.menu.as_mut() {
                        tell(text, m);
                    }
                }
            }
        }
        for path in crate::updater::take_replay_clicks() {
            let Some(lib) = self.lib.clone() else { continue };
            match crate::replay_watch::launch_for(&lib, &path) {
                Ok(launch) => {
                    // The results screen's road (`menu_screen::watch_replay`): a loader ticket
                    // in, and `pick` builds the loader (or plays at once when it cannot be built).
                    let built = self.menu.as_mut().and_then(|m| m.screens.watch_replay(launch).ok());
                    if let Some(Build::Loader(loading)) = built { self.pick(el, loading); return true; }
                    crate::diag_warn!("replay-watch: the screen flow refused the found replay {}", path.display());
                }
                Err(e) => {
                    if let Some(m) = self.menu.as_mut() {
                        tell(e, m);
                    }
                }
            }
        }
        false
    }

    /// Acts on what the screen that just handled an event decided: a play ended, or the menu chose.
    /// The Windows-key block and the cursor confinement for the state the game is in now: re-derived every settle
    /// (after every window event and frame), so a pause, a break, the results, the settings panel, a focus loss or
    /// the end of the play releases both at once, and the settings apply mid-play. The hook and the grab are only
    /// touched when the answer changes.
    fn sync_input_modes(&mut self) {
        let state = self
            .play
            .as_mut()
            .map_or(crate::input_modes::LocalUserPlayingState::NotPlaying, |p| p.local_user_playing_state());
        // The hook's foreground check needs the window's handle before it installs.
        let hwnd = self.window.as_ref().and_then(|w| crate::rawinput::window_id(w));
        crate::input_modes::note_game_window(hwnd);
        self.win_key.set_blocked(crate::input_modes::win_key_should_block(settings::disable_win_key(), self.focused, state));
        let want_grab = crate::input_modes::confine_grab_wanted(
            crate::input_modes::OsuConfineMouseMode::from_index(settings::confine_mouse_mode()),
            state,
            self.applied.display,
            self.focused,
        );
        // Lazer's relative mode on top of the user's confine setting (without overriding `Never`): SDL's
        // RelativeMouseMode locks the mouse to the window while the virtual cursor is inside, and
        // MouseHandler exits it the moment a scaled delta pushes the virtual cursor out (unless the user
        // confined, which already grabs above). Below 1x the physical cursor otherwise escapes long before
        // the drawn one and a click lands on another window; at 1.00x the lock keeps the hidden OS cursor on
        // the raw path the virtual cursor accumulates from. Recomputed here every settle, so a pause, an
        // overlay, the end of the play or a focus loss drops it; with high precision off (or no raw thread),
        // and for absolute tablet reports, it never engages.
        let relative_lock = self.play.as_ref().is_some_and(|p| p.relative_cursor_lock_wanted(self.focused));
        // The sensitivity slider follows the mode in force while a play is up (live in both toggle
        // directions; the retained setting in the menus), so `lazer_settings` learns it here, every settle.
        crate::lazer_settings::set_sensitivity_active(self.play.as_ref().map(|p| p.raw_mode_active()));
        self.feed_drawn_pointer();
        let want_grab = want_grab || relative_lock;
        #[cfg(windows)]
        {
            // Our own clip to the client rect, not winit's grab: winit's Confined clips a hidden cursor to one
            // pixel at the centre (freezing the absolute position the play reads), and never clears a clip it set
            // once the window lost the focus. `set_confined` re-checks the clip every settle and removes it at once
            // when it is not wanted (a break, the menus, or no focus).
            if !self.cursor_confiner.set_confined(want_grab, hwnd) {
                crate::diag_warn!("input: clipping the cursor to the window failed");
            }
        }
        #[cfg(not(windows))]
        {
            if want_grab != self.cursor_confiner.is_confined()
                && self.cursor_confiner.grab_failed_for != Some(want_grab)
                && let Some(w) = &self.window
            {
                // winit confirms no grab on some platforms in Confined form: fall back to Locked, as winit's own example does.
                let result = if want_grab {
                    w.set_cursor_grab(CursorGrabMode::Confined).or_else(|_| w.set_cursor_grab(CursorGrabMode::Locked))
                } else {
                    w.set_cursor_grab(CursorGrabMode::None)
                };
                match result {
                    Ok(()) => self.cursor_confiner.note_confined(want_grab),
                    Err(e) => {
                        self.cursor_confiner.grab_failed_for = Some(want_grab);
                        crate::diag_warn!("input: setting the cursor grab ({want_grab}) failed: {e}");
                    }
                }
            }
        }
    }

    /// Takes the Windows-key block and the cursor confinement off at once (a focus loss, the window hiding on the
    /// way out): neither may outlive the focused, visible window it belongs to.
    fn release_input_blocking(&mut self) {
        self.win_key.set_blocked(false);
        #[cfg(not(windows))]
        if self.cursor_confiner.is_confined()
            && let Some(w) = &self.window
        {
            let _ = w.set_cursor_grab(CursorGrabMode::None);
        }
        self.cursor_confiner.release();
    }

    fn settle(&mut self, el: &ActiveEventLoop) {
        self.sync_input_modes();
        let size = self.window_size.or_else(|| self.window.as_ref().map(|w| w.inner_size()).map(|s| [s.width as f32, s.height as f32]));
        if self.window_size.is_none() {
            self.window_size = size;
        }
        self.sync_toolbar();
        let housekeeping_due = self.play.is_none() || self.play_housekeeping.is_none_or(|t| t.elapsed() >= Duration::from_millis(50));
        if housekeeping_due && let Some(size) = size { self.sync_updater(el, size); }
        if self.sync_replay_watch(el) {
            return;
        }
        if self.menu.as_mut().is_some_and(|m| std::mem::take(&mut m.want_listing)) || std::mem::take(&mut self.listing_wanted) {
            self.toggle_listing();
        }
        if let Some(outgoing) = self.menu.as_mut().and_then(MenuApp::take_finished_player) {
            self.kit.reuse_player(outgoing);
        }
        if let Some(end) = self.play.as_ref().and_then(|p| p.over()) {
            let pointer = self.play.as_deref().and_then(App::overlay_pointer);
            let mut outgoing = self.play.as_deref_mut()
                .filter(|p| end == PlayEnd::Results || p.exits_with_overlay())
                .map(App::take_outgoing_player);
            let mut play = self.play.take().expect("a play that just ended");
            let Some(gfx) = play.detach(&mut self.kit, outgoing.as_ref()) else { return self.quit(el) };
            hub::set_background(None);
            play.record_diag();
            play.report();
            let handoff = play.take_results();
            play.release(&mut self.kit);
            self.shared_audio_for_menu();
            let failure = play.take_failure();
            // lazer: a play that failed to start is left with `ValidForResume = false`: no exit sound
            let by_back = end == PlayEnd::Esc && failure.is_none();
            let ended = PlayEnded { end, results: handoff.is_some(), failure };
            let Some(menu) = self.menu.as_mut() else { return self.quit(el) };
            if let Some(pos) = pointer {
                menu.inherit_overlay_pointer(pos);
            }
            if matches!(end, PlayEnd::Esc | PlayEnd::Retry | PlayEnd::QuickRetry) && ended.failure.is_none()
                && let Some((md5, events)) = play.unfinished_attempt()
            {
                menu.remember_attempt(md5, events, end != PlayEnd::Esc);
            }
            let track = menu.screens.launch().map(|l| l.difficulty).zip(play.preview_restart());
            let built = match menu.screens.play_ended(ended) {
                Ok(b) => b,
                Err(e) => {
                    crate::diag_warn!("osu-app: the screen flow refused {} on {:?}", e.call, e.screen);
                    Build::Quit
                }
            };
            match built {
                Build::Quit => self.quit(el),
                Build::Menu => {
                    menu.attach(gfx.0, gfx.1, &mut self.kit);
                    if by_back {
                        menu.resume_play_track(track);
                        menu.play_left_by_back();
                        menu.start_overlay_exit(outgoing.take());
                    }
                }
                // Retry on lazer's pause or fail overlay: the same map again through the loader (the menu is attached first)
                Build::Loader(loading) => {
                    let since = Instant::now();
                    let dim = play.background_level_at(since);
                    menu.attach(gfx.0, gfx.1, &mut self.kit);
                    menu.start_overlay_exit(outgoing.take());
                    self.pick(el, loading);
                    if let Some(menu) = self.menu.as_mut() {
                        menu.inherit_retry_background(dim, since);
                    }
                }
                // Presentation=Lazer: the map ended, lazer's results screen shows the score
                Build::Results(launch) => {
                    menu.attach(gfx.0, gfx.1, &mut self.kit);
                    menu.resume_play_track(track);
                    if let Some(h) = handoff {
                        let t = Instant::now();
                        if menu.show_results(h, launch) {
                            if let Some(player) = outgoing.take() {
                                menu.start_results_transition(player);
                            }
                            crate::say!("timing: results screen built {:.1} ms after the play ended", t.elapsed().as_secs_f64() * 1000.0);
                        } else if menu.screens.screen() == crate::screen_flow::Screen::Results {
                            menu.results_unavailable();
                        }
                    }
                }
                other => {
                    crate::diag_warn!("osu-app: a play that ended asked for {other:?}");
                    menu.attach(gfx.0, gfx.1, &mut self.kit);
                }
            }
            // no screen fades it out: its HUD and playfield go straight back
            if let Some(player) = outgoing && let Some(menu) = self.menu.as_mut() {
                menu.start_overlay_exit(Some(player));
                if let Some(player) = menu.reclaim_player() { self.kit.reuse_player(player) }
            }
            return;
        }
        // lazer's song select asked for the options panel (F3 or its footer button), or the player loader's "adjust the global offset" link
        if let Some(target) = self.menu.as_mut().and_then(|m| m.want_options.take())
            && !hub::with(|h| h.options.is_open())
        {
            match target {
                crate::menu_screen::OptionsTarget::Default => {
                    if !crate::lazer_settings::is_open() {
                        self.toggle_options();
                    }
                }
                crate::menu_screen::OptionsTarget::AudioOffset => {
                    self.open_options_at_offset();
                }
            }
        }
        self.take_loaded();
        let exit = match self.menu.as_mut() {
            Some(menu) => menu.exit.take(),
            None => return,
        };
        match exit {
            None => {}
            Some(Build::Quit) => {
                // hidden at once: winit only calls `exiting` after the loop has wound down, and the window showed its bare frame
                // until then
                crate::say!("timing: quit asked at {:.0} ms of the run", hub::since_start_ms());
                self.quit(el);
                crate::say!("timing: window hidden at {:.0} ms of the run", hub::since_start_ms());
            }
            // Presentation=Lazer: lazer's player loader comes between song select and the play; it asks for the play to be loaded
            // (`Build::Load`) and pushes it (`Build::Start`).
            Some(Build::Loader(loading)) => self.pick(el, loading),
            // The loader wants the play loaded now: a worker reads the map, the sounds and the music head while it shows.
            // lazer: PlayerLoader.prepareNewPlayer loads the player beside the preview track, which keeps
            // playing under the loader's low-pass filter; it stops only when the loader suspends (the play is
            // pushed), so the preview is not released here.
            Some(Build::Load(launch)) => {
                let t = Instant::now();
                self.load_play(launch);
                crate::say!("timing: play asked for in {:.1} ms on the window thread", t.elapsed().as_secs_f64() * 1000.0);
            }
            // The loader pushed the play: the window goes to it.
            Some(Build::Start) => {
                let Some(mut play) = self.pending.take() else { return };
                // lazer: Player binds BeatmapSkins / BeatmapColours / BeatmapHitsounds live, so a toggle on the loader
                // after `Prepare` still reaches the play; ours was made at `Prepare`, so make it again with the values
                // now (the prepared play is kept if making it again fails).
                if play.loader_toggles_changed() {
                    let launch = self.menu.as_ref().and_then(|m| m.screens.launch().cloned());
                    if let Some(launch) = launch {
                        let picked = self.loader_pick.unwrap_or_else(Instant::now);
                        match self.prepare_play(launch, picked, true) {
                            Ok(mut fresh) => {
                                crate::say!("timing: play remade at the loader's push for its beatmap toggles");
                                // the fresh play's map samples were loaded after the old one's: unloading the old play's
                                // would unload them too, so the old play only stops (its samples go with the fresh play's)
                                play.abandon_keeping_samples(&mut self.kit, &mut fresh);
                                play = fresh;
                            }
                            Err(e) => crate::diag_warn!("osu-app: the play could not be remade for the loader's beatmap toggles, keeping the prepared play: {e}"),
                        }
                    }
                }
                let Some(menu) = self.menu.as_mut() else { return };
                if let Some(ms) = menu.pending_offset.take() {
                    play.set_beatmap_offset(ms);
                }
                let loader = menu.loader_started();
                play.retain_loader(loader, menu.screens.retries());
                let t = Instant::now();
                menu.rest_for_play();
                if let Some(player) = menu.reclaim_player() { self.kit.reuse_player(player) }
                let Some(gfx) = menu.detach() else { return };
                if let Some(picked) = self.loader_pick.take() {
                    crate::say!("timing: player loader pushed the play {:.0} ms after the pick", picked.elapsed().as_secs_f64() * 1000.0);
                }
                self.start_play(el, play, gfx);
                crate::say!("timing: play attached {:.1} ms after the loader pushed it", t.elapsed().as_secs_f64() * 1000.0);
            }
            // Esc on the stable song list: its main menu is already the screen on show, nothing to build.
            Some(Build::MainMenu) => {}
            // Back on the loader: the prepared play is dropped and song select shows again.
            Some(Build::Cancel) => self.cancel_load(),
            Some(other) => crate::diag_warn!("osu-app: the menu screen asked for {other:?}, which it cannot ask for"),
        }
    }

    /// A play was picked: the loader comes first when it can be built, else the play starts straight away.
    fn pick(&mut self, el: &ActiveEventLoop, loading: Loading) {
        self.close_skin_browser();
        let picked = Instant::now();
        // No disk reads of the scan while the map loads and plays (`tick_scan` resumes it back in the menu).
        loader::set_scan_paused(true);
        self.scan_paused = true;
        diag::load_begin();
        crate::say!("timing: menu pick at {:.0} ms of the run", hub::since_start_ms());
        let Some(menu) = self.menu.as_mut() else { return };
        match menu.begin_loader(loading) {
            Ok(()) => {
                self.loader_pick = Some(picked);
                crate::say!("timing: player loader built {:.1} ms after the pick", picked.elapsed().as_secs_f64() * 1000.0);
            }
            // the loader cannot be built (no GPU room, no assets): the play starts without it
            Err(loading) => match menu.screens.loader_unavailable(loading) {
                Ok(Build::PlayNow(launch)) => self.play_now(el, launch, picked),
                other => crate::diag_warn!("osu-app: the screen flow refused a play without the loader: {other:?}"),
            },
        }
    }

    /// Loads the map and starts the play on the window at once.
    fn play_now(&mut self, el: &ActiveEventLoop, launch: Launch, picked: Instant) {
        let play = match self.prepare_play(launch, picked, false) {
            Ok(p) => p,
            Err(e) => {
                if let Some(menu) = self.menu.as_mut() {
                    let _ = menu.screens.play_failed(e);
                }
                return;
            }
        };
        let Some(menu) = self.menu.as_mut() else { return };
        menu.rest_for_play();
        // without a loader the play can start while the one before it still fades out
        if let Some(player) = menu.reclaim_player() { self.kit.reuse_player(player) }
        let Some(gfx) = menu.detach() else { return };
        crate::say!("timing: play prepared {:.1} ms after the pick", picked.elapsed().as_secs_f64() * 1000.0);
        diag::load_stage("prepared_ms", picked.elapsed().as_secs_f64() * 1000.0);
        self.start_play(el, play, gfx);
        crate::say!("timing: play attached {:.1} ms after the pick", picked.elapsed().as_secs_f64() * 1000.0);
        diag::load_stage("attached_ms", picked.elapsed().as_secs_f64() * 1000.0);
    }

    /// The loader was left by Back: its play goes, read or not.
    fn cancel_load(&mut self) {
        self.loading = None;
        if let Some(mut p) = self.pending.take() {
            p.abandon(&mut self.kit);
        }
        self.loader_pick = None;
        self.leave_loader();
    }

    fn leave_loader(&mut self) {
        self.shared_audio_for_menu();
        if let Some(menu) = self.menu.as_mut() {
            menu.loader_cancelled(&mut self.kit);
        }
    }

    /// Whether the loader has a play, or waits for one.
    fn preparing(&self) -> bool {
        self.pending.is_some() || self.loading.is_some()
    }

    /// Reads the play of `launch` on a worker; [`Self::take_loaded`] gives it to the loader. A read still running for an earlier
    /// loader is dropped.
    fn load_play(&mut self, launch: Launch) {
        let (tx, done) = std::sync::mpsc::sync_channel(1);
        let picked = self.loader_pick.unwrap_or_else(Instant::now);
        self.loading = Some(PlayLoad { done, generation: settings::generation() });
        match self.play_reader(launch, picked) {
            Ok(read) => {
                let proxy = self.proxy.clone();
                // a thread that cannot start drops `tx`, which `take_loaded` reports
                let _ = std::thread::Builder::new().name("play-load".into()).spawn(move || {
                    let _ = tx.send(read());
                    let _ = proxy.send_event(());
                });
            }
            Err(e) => drop(tx.send(Err(e))),
        }
    }

    /// Hands the play its worker has read to the loader, or goes back with the reason it cannot be played.
    fn take_loaded(&mut self) {
        let Some(load) = &self.loading else { return };
        let read = match load.done.try_recv() {
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            read => read.unwrap_or_else(|_| Err("the map's loading thread stopped".into())),
        };
        let changed = load.generation != settings::generation();
        self.loading = None;
        let t = Instant::now();
        let picked = self.loader_pick.unwrap_or(t);
        match read.and_then(|ahead| self.finish_play(ahead, picked, true)) {
            Ok(mut p) => {
                if changed {
                    p.apply_settings(&settings::current());
                }
                p.start_skin_ahead(&mut self.kit);
                self.pending = Some(p); // (`load_behind_loader` tells the loader once its picture is up too)
                crate::say!("timing: play loaded {:.1} ms after the pick ({:.1} ms of it on the window thread)", picked.elapsed().as_secs_f64() * 1000.0, t.elapsed().as_secs_f64() * 1000.0);
            }
            Err(e) => {
                self.leave_loader();
                if let Some(menu) = self.menu.as_mut() {
                    let _ = menu.screens.play_failed(e);
                }
            }
        }
    }

    /// Loads the map of `launch` and makes the play ready to attach, all at once (the menu's pick without a loader).
    /// With `defer_music` (the loader asked) the menu preview keeps playing on the shared engine while the
    /// play's music is decoded beside it; without a loader the preview lets go first, as before.
    // lazer: PlayerLoader.cs prepareNewPlayer (the preview track still playing, filtered), OnSuspending (it stops).
    fn prepare_play(&mut self, launch: Launch, picked: Instant, defer_music: bool) -> Result<Box<App>, String> {
        let ahead = self.play_reader(launch, picked)?()?;
        self.finish_play(ahead, picked, defer_music)
    }

    /// The reading and decoding of `launch`'s play, for a worker to run.
    // lazer: PlayerLoader.cs prepareNewPlayer
    fn play_reader(&mut self, launch: Launch, picked: Instant) -> Result<impl FnOnce() -> Result<app::Ahead, String> + Send + use<>, String> {
        // The command line with the settings as they are now (the panel may have changed them since the start).
        let mut a = with_settings(&self.base_args);
        a.mods = launch.mods;
        add_stable_rules(&mut a.mods);
        a.extras = launch.extras;
        a.extras.apply_score_flags(&mut a.mods);
        a.rate = Some(launch.rate);
        // The Auto mod picked in the mods overlay starts watch mode (`--auto` stays on for the whole run).
        a.auto |= launch.auto;
        a.replay = launch.replay.clone();
        // lazer: PlayerLoader.prepareNewPlayer sets `AutomaticallySkipIntro` on a quick restart's new player.
        a.quick_restart = launch.quick_restart;
        if let Some(range) = launch.practice.filter(|_| !crate::edition::pure()) {
            a.auto = false;
            a.replay = None;
            a.start_at = None;
            a.loop_points = Some(range);
        }
        let lib = self.lib.clone().ok_or("no library")?;
        // The loader already read this difficulty's file for its md5/epilepsy line: reuse those bytes for the
        // play instead of reading the file again (`None` on the paths with no loader, or after its bytes were
        // taken or its read failed, where the load reads and errors exactly as it always did).
        let pre_read_osu = self.menu.as_mut().and_then(|menu| menu.take_loader_osu(launch.difficulty));
        Ok(move || {
            let loaded = loader::load_difficulty_with_osu(lib, launch.difficulty, &a, true, pre_read_osu)?;
            crate::say!("timing: map loaded {:.1} ms after the pick", picked.elapsed().as_secs_f64() * 1000.0);
            diag::load_stage("map_loaded_ms", picked.elapsed().as_secs_f64() * 1000.0);
            app::Ahead::read(a, loaded, true)
        })
    }

    /// The window thread's half of loading a play: the sound engine, the input and the play itself.
    fn finish_play(&mut self, ahead: app::Ahead, picked: Instant, defer_music: bool) -> Result<Box<App>, String> {
        // A changed exclusive setting needs a new engine: the menu lets go of its copy of the old one first
        // (the one case where even a loader pick's preview stops during the load: its engine is replaced).
        if self.kit.engine_stale(&ahead.args)
            && let Some(menu) = self.menu.as_mut()
        {
            menu.release_audio();
        }
        self.kit.pick_at = Some(picked);
        // Without the loader the menu's track is freed before the play decodes its own. Behind the loader it
        // stays: the play's decode runs off the engine and its music installs when the play starts.
        let held = self.menu.as_mut().is_some_and(|menu| {
            let held = menu.audio_held();
            if held && !defer_music {
                menu.release_audio();
            }
            held
        });
        let made = app::new_play(self.proxy.clone(), ahead, true, &mut self.kit, defer_music);
        if made.is_err() {
            self.shared_audio_for_menu();
            // Only a preview that was actually let go needs taking back; a deferred one never stopped.
            if held && !defer_music && let Some(menu) = self.menu.as_mut() {
                menu.resume_audio(&self.kit);
            }
        }
        made
    }
}

impl ApplicationHandler for Game<'_, '_> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.started {
            return;
        }
        let _scope = hub::startup_scope(|| "resumed (whole)".into());
        let games = crate::qos::join_games_class();
        let q = crate::qos::report();
        crate::say!("qos: power throttling off {}, high priority class {}, window thread in MMCSS Games {games}", q.power_throttling_off, q.high_priority);
        let mut set = settings::current();
        crate::track_fx::active_changed(self.focused, set.inactive_volume);
        // Test runs (and --windowed) stay in a window so they never take over the screen.
        let a = &self.args;
        if a.windowed || a.menu_script.is_some() || a.exit_after.is_some() {
            set.display = DisplayMode::Windowed;
        }
        if let Some(d) = a.display {
            set.display = d;
        }
        // lazer: the window opens at `WindowedSize` in Windowed mode (its minimum is 640x480); an explicit
        // `--size` (physical pixels, on every platform) wins over the saved size for this run.
        let size = opening_window_size(set.display, set.windowed_size, a.size_cli.then_some(a.size), self.first_play.is_some());
        if a.stats {
            crate::hub::with(|h| h.overlay.set_visible(true));
        }
        crate::say!("startup: event loop resumed at {:.0} ms", crate::hub::since_start_ms());
        // Hidden until the first frame is on it: a new window is white until something is presented.
        let attrs = Window::default_attributes().with_title(crate::edition::title()).with_window_icon(crate::icon::window_icon()).with_inner_size(size).with_visible(false);
        // On macOS request exclusive fullscreen directly. Otherwise winit queues a second
        // display switch after AppKit's transition, stalling the main thread during play.
        // DXGI refuses to create a swap chain for a window already in exclusive fullscreen
        // (`CreateSwapChainForHwnd` returns DXGI_ERROR_INVALID_CALL for every swap effect, format and flag
        // on the T480s's Intel driver), while a swap chain made borderless resizes into the mode switch.
        // Other platforms keep the borderless start and switch once the swap chain exists.
        let enter_exclusive_after = !cfg!(target_os = "macos") && set.display == DisplayMode::Fullscreen;
        let monitor = el.primary_monitor().or_else(|| el.available_monitors().next());
        let create_fullscreen = if enter_exclusive_after { Some(Fullscreen::Borderless(None)) } else { fullscreen_on_size(set.display, monitor, set.fullscreen_size) };
        #[cfg(target_os = "macos")]
        let transition = (self.first_play.is_some() && create_fullscreen.is_some()).then(fullscreen_start::Transition::observe);
        let attrs = attrs.with_fullscreen(create_fullscreen);
        let window = match el.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => return self.fail(el, format!("cannot create window: {e}")),
        };
        crate::say!("startup: window made at {:.0} ms", crate::hub::since_start_ms());
        feed_display_modes(&window);
        crate::fps_view::refresh_monitor(&window);
        // The renderer waits for the GPU driver (started in `warm_up`); the lazer screens are built meanwhile.
        if self.first_play.is_none() && let Some(menu) = self.menu.as_mut() {
            let s = window.inner_size();
            menu.prebuild_lazer([s.width.max(1) as f32, s.height.max(1) as f32]);
            crate::say!("startup: lazer screens built at {:.0} ms", crate::hub::since_start_ms());
        }
        let background = if self.first_play.is_some() { BLACK } else { MENU_BACKGROUND };
        let present = self.args.present_for(set.frame_limit);
        let cfg = RenderConfig { backend: self.args.backend, present, background, ..Default::default() };
        let mut fell_back_to_borderless = false;
        let mut r = match pollster::block_on(Renderer::new_for_window(window.clone(), cfg.clone())) {
            Ok(r) => r,
            // The swap chain can still refuse (DX12 "Invalid surface"): the same window goes borderless and
            // the renderer is made again, so the player gets a picture instead of an error.
            Err(e) if set.display == DisplayMode::Fullscreen => {
                fell_back_to_borderless = true;
                crate::say!("gfx: exclusive fullscreen failed ({e}); falling back to borderless");
                set.display = DisplayMode::Borderless;
                window.set_fullscreen(Some(Fullscreen::Borderless(None)));
                match pollster::block_on(Renderer::new_for_window(window.clone(), cfg)) {
                    Ok(r) => r,
                    Err(e) => return self.fail(el, crate::console::gpu_failure_text(&e)),
                }
            }
            Err(e) => return self.fail(el, crate::console::gpu_failure_text(&e)),
        };
        // one renderer in this process: its atlas keeps the pictures, so the registry's pixel copies can go once uploaded
        osu_render::release_ui_pixels_after_upload(true);
        // the overdraw numbers of the diagnostics: a walk over the frame's instances on every 32nd frame only
        r.set_fill_sampling(32);
        crate::say!("startup: renderer ready at {:.0} ms", crate::hub::since_start_ms());
        crate::say!("adapter: {} ({:?}), present mode: {:?}, frame latency: {}", r.adapter_name(), r.backend(), r.present_mode(), r.desired_frame_latency().unwrap_or_default());
        crate::startup_tips::adapter_ready(r.adapter_name());
        diag::session_set(
            "gfx",
            serde_json::json!({
                "adapter": r.adapter_name(),
                "backend": format!("{:?}", r.backend()),
                "driver": r.adapter_driver(),
                "present_mode": r.present_mode().map(|m| format!("{m:?}")),
                "surface_format": format!("{:?}", r.surface_format()),
                "frame_latency": r.desired_frame_latency(),
                "gpu_timestamps_supported": r.gpu_timing_supported(),
                "renderer_ready_ms": hub::since_start_ms(),
            }),
        );
        // The deferred exclusive switch (see the window creation above): the swap chain exists now, so the
        // mode switch resizes it. Skipped when the borderless retry above already ran.
        if (enter_exclusive_after && !fell_back_to_borderless) || (set.display != DisplayMode::Windowed && window.fullscreen().is_none()) {
            window.set_fullscreen(fullscreen_of(set.display, &window, set.fullscreen_size));
        }
        // The first frame (the screen's own background colour) is presented before the window is shown, so the
        // window never appears white.
        // The marker goes only once a frame really presented.
        if let Ok(s) = r.render(&osu_render::Scene::new()) {
            crate::gpu_guard::startup_frame(s.presented, r.adapter_name(), r.adapter_driver());
        }
        black_background(&window);
        window.set_visible(true);
        self.started = true;
        diag::session_set(
            "window",
            serde_json::json!({
                "width": r.size().0,
                "height": r.size().1,
                "mode": set.display.label(),
                // Asked for above; the size the window really gets comes with the next resize (`diag::window_resized`).
                "fullscreen_requested": set.display != DisplayMode::Windowed,
                "covers_monitor": false,
                "monitor_width": window.current_monitor().map(|m| m.size().width),
                "monitor_height": window.current_monitor().map(|m| m.size().height),
                "monitor_refresh_hz": window.current_monitor().and_then(|m| m.refresh_rate_millihertz()).map(|mhz| f64::from(mhz) / 1000.0),
            }),
        );
        let ui_started = Instant::now();
        // The stable art (pages, skin pictures, fonts): a menu Lazer play never draws it; a direct Lazer play
        // loads only its pause/fail fonts now (results at the end, see `play_ui`); Stable loads it all.
        if self.first_play.is_some() || self.stable_ui_wanted() {
            self.kit.ui = Some(crate::play_ui::load_for_play(&mut r, self.stable_ui_wanted()));
        }
        crate::say!("startup: ui assets {:.0} ms (done at {:.0} ms)", ui_started.elapsed().as_secs_f64() * 1000.0, crate::hub::since_start_ms());
        let host = r;
        self.window = Some(Arc::clone(&window));
        #[cfg(target_os = "macos")]
        if let Some(transition) = transition {
            self.opening = Some((host, transition));
            return;
        }
        self.attach_first_screen(el, window, host);
    }

    /// Hides the window before the renderer and the window are dropped: without it, leaving fullscreen showed the
    /// window's empty (white) client area for a moment on the way out.
    fn exiting(&mut self, _el: &ActiveEventLoop) {
        // Never leave the hook (or the clip) behind: the key works again from here.
        self.release_input_blocking();
        crate::say!("timing: event loop exiting at {:.0} ms of the run", hub::since_start_ms());
        if let Some(w) = &self.window {
            vanish(w);
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, mut event: WindowEvent) {
        #[cfg(target_os = "macos")]
        if self.opening.is_some() && matches!(event, WindowEvent::CloseRequested) {
            return self.quit(el);
        }
        if let WindowEvent::MouseWheel { delta, .. } = &mut event {
            crate::scroll_input::apply_shift(delta, self.mods.shift_key());
        }
        let _scope = hub::startup_scope(|| format!("window_event {}", format!("{event:?}").chars().take(40).collect::<String>()));
        // before any overlay can take the event: song select follows the real Ctrl/Shift state, so a release an overlay
        // swallowed (Ctrl+O into settings) does not leave Ctrl held and turn the next start into autoplay
        if let WindowEvent::ModifiersChanged(m) = &event
            && let Some(menu) = self.menu.as_mut()
        {
            menu.sync_modifiers(m.state());
        }
        if let Some(msg) = crate::screenshot::take_message() {
            // lazer's toast (`INotificationOverlay.Post(new SimpleNotification ...)`); the stable presentation keeps its own notice
            let toast = crate::settings::current().presentation == crate::settings::Presentation::Lazer
                && self.window.as_ref().is_some_and(|w| {
                    let s = w.inner_size();
                    crate::updater::post_simple(&msg.text, msg.file.clone(), [s.width as f32, s.height as f32])
                });
            if !toast {
                if let Some(p) = self.play.as_mut() {
                    p.notify(msg.text);
                } else if let Some(menu) = self.menu.as_mut() {
                    menu.screens.notice = Some(crate::notice::Notice::new(msg.text));
                }
            }
        }
        // A startup tip shows on the menu only; during a play it waits. Lazer's presentation posts each as its own
        // notification (a click opens the Windows settings page); the stable one shows the one-line notice.
        if self.play.is_none() && self.menu.is_some() {
            let size = self.window.as_ref().map(|w| w.inner_size());
            let toast = size.is_some() && crate::settings::current().presentation == crate::settings::Presentation::Lazer;
            let free = self.menu.as_ref().is_some_and(|m| m.screens.notice.is_none());
            if (toast || free)
                && let Some((text, link)) = crate::session::take_menu_notice()
            {
                let posted = toast && size.is_some_and(|s| crate::updater::post_tip(&text, link, [s.width as f32, s.height as f32]));
                if !posted && let Some(menu) = self.menu.as_mut() {
                    menu.screens.notice = Some(crate::notice::Notice::new(text));
                }
            }
        }
        // A sound-device message (no device, exclusive refused) waits until there is a screen to show it on.
        if (self.play.is_some() || self.menu.is_some())
            && let Some(text) = crate::session::take_notice()
        {
            if let Some(p) = self.play.as_mut() {
                p.notify(text);
            } else if let Some(menu) = self.menu.as_mut() {
                menu.screens.notice = Some(crate::notice::Notice::new(text));
            }
        }
        // Files dropped on the window: beatmap sets and skins are imported in the background (see `crate::dropped`).
        if let WindowEvent::DroppedFile(path) = &event {
            crate::dropped::drop_file(path.clone(), &self.args);
            return;
        }
        self.follow_window(&event);
        // Whether the window can be seen at all: the screens draw nothing while it cannot (their updates still
        // tick). Shown again draws at once.
        if self.visibility.on_event(&event) {
            let occluded = self.visibility.occluded();
            if let Some(p) = self.play.as_mut() {
                p.set_occluded(occluded);
            }
            if let Some(m) = self.menu.as_mut() {
                m.set_occluded(occluded);
            }
            if !occluded && let Some(w) = &self.window {
                w.request_redraw();
            }
        }
        // lazer's screen scaling: this frame's rectangles, and the pointer as the (scaled) screens see it
        if matches!(event, WindowEvent::RedrawRequested)
            && let Some(w) = &self.window
        {
            let s = w.inner_size();
            crate::scaling::update((s.width, s.height));
            self.sync_ime();
        }
        // `ExcludeOverlays`: the overlays see the pointer in window pixels, the screens in their rectangle
        let raw = if crate::scaling::overlays_unscaled() { crate::scaling::copy_pointer(&event) } else { None };
        let event = crate::scaling::remap(event);
        // Focus events take the play's focus state and deferred pause before draining queued raw
        // reports (the play's window_event drains them itself after that state change).
        if !matches!(event, WindowEvent::Focused(_)) {
            self.feed_drawn_pointer();
        }
        let for_hub = raw.as_ref().unwrap_or(&event);
        let seen = hub::overlay_event(for_hub);
        let consumed = self.hub_event(seen.as_ref().unwrap_or(for_hub));
        // lazer: PassThroughInputManager.cs PassThroughInputManager.syncReleasedInputs
        // A global overlay may have taken Ctrl-up. Never let that turn the next pick into Autoplay.
        if self.play.is_none() && let Some(menu) = &mut self.menu {
            menu.sync_select_modifiers(&event, consumed);
        }
        if consumed {
            if let WindowEvent::MouseInput { state, button, .. } = event
                && let Some(p) = self.play.as_mut()
            {
                p.window_click_consumed(button, state == ElementState::Pressed);
            }
            if matches!(event, WindowEvent::CursorMoved { .. }) {
                self.draw_overdue(el, id);
            }
            return;
        }
        let redraw = matches!(event, WindowEvent::RedrawRequested);
        let moved = matches!(event, WindowEvent::CursorMoved { .. });
        let t0 = Instant::now();
        if let Some(p) = self.play.as_mut() {
            let watching = p.watching_replay();
            p.window_event(event);
            if watching && !p.watching_replay() { p.resume_live_input(&mut self.kit, &self.proxy); }
        } else if let Some(m) = self.menu.as_mut() {
            if redraw {
                m.load_behind_loader(&mut self.kit, self.pending.as_deref_mut());
            }
            m.window_event(event);
        }
        if redraw {
            let t1 = Instant::now();
            hub::with(|h| h.overlay.record(t0, t1));
        }
        self.settle(el);
        // After the move, so a press this frame takes in is judged at the cursor's new position.
        if moved {
            self.draw_overdue(el, id);
        }
    }

    /// Linux high precision mouse: winit's relative device motion (XI2 raw on X11, the relative
    /// pointer protocol on Wayland) is the raw thread's stand-in — each delta accumulates through
    /// the shared sensitivity cursor in the play, then a settle re-derives the cursor lock/confine
    /// for the state it left (the `Never` exit releases the lock at once). Off Windows this is the
    /// only caller; Windows keeps its raw thread and never sees this body.
    #[cfg(not(windows))]
    fn device_event(&mut self, el: &ActiveEventLoop, _device_id: DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = event
            && let Some(p) = self.play.as_mut()
        {
            p.winit_relative_motion(delta);
        }
        self.settle(el);
    }

    fn user_event(&mut self, el: &ActiveEventLoop, _event: ()) {
        let _scope = hub::startup_scope(|| "user_event".into());
        if let Some(p) = self.play.as_mut() {
            p.user_event();
        }
        self.settle(el);
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let _scope = hub::startup_scope(|| "about_to_wait".into());
        #[cfg(target_os = "macos")]
        if let Some((mut host, transition)) = self.opening.take() {
            if transition.waiting(el) {
                self.opening = Some((host, transition));
                return;
            }
            let window = self.window.clone().expect("opening window");
            let size = window.inner_size();
            host.resize(size.width, size.height);
            self.attach_first_screen(el, window, host);
        }
        let in_play = self.play.is_some();
        let housekeeping_due = !in_play || self.play_housekeeping.is_none_or(|t| t.elapsed() >= Duration::from_millis(50));
        if housekeeping_due {
            if in_play {
                self.play_housekeeping = Some(Instant::now());
            } else {
                self.play_housekeeping = None;
            }
            self.tick_scan();
            self.skin_panel_tick();
            // The minimised state can change without an event reaching us (no Resized on every platform
            // path): refresh it here, and hand it to the screen that draws. During active gameplay this
            // polls at 20 Hz while Resized/Occluded events still update visibility immediately.
            if let Some(w) = self.window.clone() {
                let changed = self.visibility.refresh(&w);
                let occluded = self.visibility.occluded();
                if let Some(p) = self.play.as_mut() {
                    p.set_occluded(occluded);
                }
                if let Some(m) = self.menu.as_mut() {
                    m.set_occluded(occluded);
                }
                if changed && !occluded {
                    w.request_redraw();
                }
            }
        }
        if let Some(p) = self.play.as_mut() {
            match p.about_to_wait(el) {
                crate::pacing::PlayWait::Sleep => return,
                crate::pacing::PlayWait::DrawNow => {
                    #[cfg(windows)]
                    if let Some(id) = self.window.as_ref().map(|w| w.id()) {
                        return self.window_event(el, id, WindowEvent::RedrawRequested);
                    }
                }
                crate::pacing::PlayWait::Drawn => {}
            }
        } else if let Some(m) = self.menu.as_mut() {
            el.set_control_flow(ControlFlow::Poll);
            m.about_to_wait(el);
        }
        self.settle(el);
    }
}

/// The screenshot key (`GlobalAction.TakeScreenshot`): `None` when the event is not it (or a key binding row waits for its key, which takes every
/// key), `Some(true)` for the press that takes a picture, `Some(false)` for the release and the repeats, which are swallowed.
pub fn screenshot_key(key: PhysicalKey, screenshot: KeyCode, ctrl: bool, listening: bool, pressed: bool, repeat: bool) -> Option<bool> {
    (key == PhysicalKey::Code(screenshot) && !ctrl && !listening).then_some(pressed && !repeat)
}

#[cfg(test)]
mod tests;
#[cfg(all(test, windows))]
#[path = "../tests/it/worker_load_tests.rs"]
mod worker_load_tests;
