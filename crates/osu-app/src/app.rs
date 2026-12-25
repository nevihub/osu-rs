//! The window: joins rules, sound and drawing.

use crate::args::{Args, MAX_RATE, MIN_RATE};
use crate::cursor::Trail;
use crate::frame::compose_with_loader;
use crate::screens::{results_open_delay, since_end_ms, RESULTS_OPEN_MS};
use crate::hud::{HudInfo, PracticeView};
use crate::input::{InputFrame, Judging};
use crate::loader::{Loaded, LoadedAudio};
use crate::offsets::{self, LazerOffsets, OffsetStore, Offsets};
use crate::play::PlayMode;
use crate::probe;
use crate::rawinput::{self, QpcBase, RawInput, DRAIN_BATCH};
use crate::playfield::{DrawCtx, Playfield};
use crate::practice::{self, Knob, SectionLoop};
use crate::skin::Assets;
use crate::ui_assets::UiAssets;
use crate::offscreen::{load_replay_checked, Replay};
use crate::timed::{Button, Feeder, InputKind, TimedInput};
use crate::sounds::{make_plan, AudioSettings, SoundPlan, SoundPlayer, TimedSound};
use crate::music_gate::{MusicGate, Poll};
use osu_audio::{AudioEngine, Clock, SpeedMode};
use osu_core::{Mods, PlayableBeatmap};
use osu_render::{Renderer, Scene};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::Window;

/// The user's lazer plays at 100 % background dim: the screen behind the playfield is black.
pub const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// Hands freed heap pages back to the OS (no new dependency: the C library / Win32 entry points directly).
/// Called after the big one-off allocations — a skin load, the library open, a play's teardown — whose freed
/// blocks glibc's allocator otherwise keeps in its arenas for the rest of the run. A no-op where the platform
/// offers none (macOS, musl).
pub(crate) fn trim_heap() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> std::ffi::c_int;
        }
        // SAFETY: `malloc_trim` is a plain glibc call; 0 asks it to release every fully-free top-of-heap page.
        let _ = unsafe { malloc_trim(0) };
    }
    #[cfg(windows)]
    {
        unsafe extern "system" {
            fn GetProcessHeap() -> *mut std::ffi::c_void;
            fn HeapCompact(heap: *mut std::ffi::c_void, flags: u32) -> usize;
        }
        // SAFETY: both are the documented process-heap entry points; the handle is only read back for compaction.
        let heap = unsafe { GetProcessHeap() };
        if !heap.is_null() {
            let _ = unsafe { HeapCompact(heap, 0) };
        }
    }
    #[cfg(not(any(all(target_os = "linux", target_env = "gnu"), windows)))]
    {
        // No trim entry point: freed pages stay with the allocator (the caches above still bound what is live).
    }
}

const SEEK_MS: f64 = 5000.0;
/// The name on the results screen's "Played by" line (this client has no accounts).
const PLAYER_NAME: &str = "osu-rs";

/// How a play ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayEnd {
    /// The window was closed.
    Closed,
    /// Esc was pressed.
    Esc,
    /// Back was chosen on the results screen.
    Finished,
    /// The map ended under Presentation=Lazer: lazer's results screen (the window's owner shows it) takes the play's score, see
    /// [`App::take_results`].
    Results,
    /// `--exit-after` ran out.
    ExitAfter,
    /// Retry on lazer's pause or fail overlay: the same map again, through the player loader (the window's owner starts it).
    Retry,
    /// The hotkey starts a new player through the loader without showing the normal intro.
    QuickRetry,
}

const RATE_STEP: f64 = 0.05;
/// How much one press of an AR or CS key moves the value.
const DIFFICULTY_STEP: f32 = 0.1;

#[derive(Default)]
struct Stats {
    frames: u64,
    sum_frame: Duration,
    worst_frame: Duration,
    backwards: u64,
    last_clock: f64,
    /// Set after a seek or restart: the next clock reading may legitimately jump.
    expect_jump: bool,
    ema_frame_ms: f32,
    /// Largest step back of the raw clock outside a seek, and the raw clock when it first happened.
    worst_back_ms: f64,
    first_back_at: Option<f64>,
    /// Times the audio output was re-opened after a loss.
    audio_reopens: u32,
    /// Jumps of the section loop (the clock steps back there on purpose).
    loop_jumps: u32,
    /// Clock steps back outside every seek, restart and loop jump (the number `backwards` already counts).
    /// Times the pitch mode was switched (T).
    pitch_switches: u32,
    /// Raw input thread: button events judged, and the time from their stamp to the judge (ms).
    raw_buttons: u64,
    raw_delay_sum_ms: f64,
    raw_delay_max_ms: f64,
    /// Button events: the time from the raw stamp to the return of `render_to` (the frame holding it was handed to the
    /// swap chain), per frame that judged a button. Sum, worst and count.
    present_delay_sum_ms: f64,
    present_delay_max_ms: f64,
    present_frames: u64,
    /// The oldest button stamp (QPC) not yet followed by a presented frame.
    pending_stamp: Option<i64>,
    /// Raw stamp of the oldest cursor report no presented frame has shown yet.
    pending_motion: Option<i64>,
    /// The numbers the diagnostics log keeps (see [`crate::diag`]).
    d: crate::diag::PlayDiag,
}

/// Which screen is up: the play itself, or one of the menus over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlayPhase {
    Play,
    Pause,
    Fail,
    Results,
}

/// The slider meshes of a play, tessellated ahead: the ones of lazer's playfield when the play draws it (the same choice as
/// `attach_lazer_field`), else the legacy painter's. Lazer's sliders are numbered from the map's own id base, so a map built again
/// (another difficulty) never finds the meshes of the one before under its ids.
fn start_prewarm(pf: &Playfield, args: &Args) -> crate::prewarm::Prewarm {
    // the skin is not loaded yet: a skin that is no built-in one is a file skin, as the attach has it from `legacy`
    if crate::lazer_field::choose(crate::settings::presentation(), crate::legacy::builtin_hud(args.skin.as_deref()).is_none(), args.skin.as_deref()) {
        crate::prewarm::Prewarm::start_lazer(osu_lazer::playfield::slider_mesh_jobs(&pf.map.objects, pf.slider_id_base()))
    } else {
        crate::prewarm::Prewarm::start(pf.slider_jobs())
    }
}

/// The QPC stamps of a key press for the audio latency breakdown. With winit's events (raw input not started) the stamp is made in the
/// event handler, a moment before the game takes the event, so it is no reading of when the key went down: the input and game parts and
/// the total are unavailable (zero stamps, "not known") on that path.
fn hit_stamps(path: probe::Path, input_qpc: i64, seen_qpc: i64) -> osu_audio::HitStamps {
    if path == probe::Path::Raw {
        osu_audio::HitStamps { input_qpc, seen_qpc }
    } else {
        osu_audio::HitStamps::default()
    }
}

/// The mods the HUD lists: Auto first, then the play's own.
fn hud_mod_list(auto: bool, mods: &Mods, extras: &crate::mod_extras::ModExtras) -> crate::legacy::overlay::ModList {
    let mut list = crate::legacy::overlay::ModList::default();
    if auto {
        list.push("AT");
    }
    for c in extras.play_codes(mods) {
        list.push(c);
    }
    list
}

/// A play prepared behind the player loader: its music is decoded off the shared engine (the menu preview
/// keeps playing under the loader's filters, as lazer's `PlayerLoader.prepareNewPlayer` loads the player
/// beside the preview track) and installed, with the rate, pitch mode and first seek, when the play attaches
/// and the loader suspends (`PlayerLoader.OnSuspending` stops the preview track).
struct PendingMusic {
    music: osu_audio::DecodedMusic,
    audio_first: f64,
    rate: f64,
    mode: SpeedMode,
    switch_exclusive: bool,
}

/// The play's high-precision mouse state (see [`crate::input_modes::SensitivityCursor`]). Ownership is split:
/// the raw thread, when it runs, always owns the keyboard hit buttons' stamps; the mouse is owned by the raw
/// thread's relative deltas while `relative` is in force (high precision mouse on) and by winit's
/// window-routed moves and buttons while it is not — an absolute (tablet) raw report keeps its raw route in
/// high-precision mode.
#[derive(Clone, Copy, Debug)]
struct SensState {
    cursor: crate::input_modes::SensitivityCursor,
    /// High precision mouse (lazer's relative mode) in force for this play, synced from the retained setting
    /// by `sync_raw_mode` (both toggle directions, at once).
    relative: bool,
    /// Whether the raw thread runs for this play (not `--no-raw-input`, not a replay, not a failed start).
    raw_thread_active: bool,
    /// High precision off: what the raw thread knows about the window's mouse buttons.
    clicks: sensitivity::WindowClicks,
    os: sensitivity::OsCursor,
    /// Whether the game window held the focus at the last `Focused` event (a focus loss never warps the host
    /// cursor, and the raw thread goes quiet then because it only samples while our window is foreground).
    focused: bool,
}

pub(crate) struct App {
    args: Args,
    pf: Playfield,
    audio: Rc<AudioEngine>,
    clock: Clock,
    judge: Box<dyn Judging>,
    /// Play mode (the player's input is judged) as opposed to watch mode.
    play: bool,
    /// The `.osu` file and mods the map was built from: a difficulty change builds it again.
    osu_bytes: Arc<[u8]>,
    mods: Mods,
    /// The mod codes the HUD shows (Auto first), made when `mods` is set, not every frame.
    mod_list: crate::legacy::overlay::ModList,
    settings: AudioSettings,
    plan: Option<Arc<SoundPlan>>,
    section: SectionLoop,
    notice: Option<(std::sync::Arc<str>, Instant)>,
    /// Dropped-file import lines a direct play has taken but lazer would not show yet (see `poll_dropped_imports` in play_control.rs).
    pending_import_notices: Vec<String>,
    /// Music speed keeps the pitch (osu-audio's `SpeedMode::PreservePitch`) or changes it with the speed.
    pitch_kept: bool,
    /// T was pressed in this play: the mods no longer choose the pitch mode.
    pitch_manual: bool,
    /// The streamed music load and the clock's wait for it (a seek into a part not decoded yet).
    gate: MusicGate,
    /// When the music load started, for the line printed when the rest is decoded.
    music_load_started: Instant,
    /// The music decoded off the engine for the loader, installed at [`App::attach`] (`None` for a play
    /// started without the loader, whose music is already in the engine).
    pending_music: Option<PendingMusic>,
    /// The menu pick (or process start) this play began from, for the first-frame line.
    pick_at: Option<Instant>,
    first_frame_noted: bool,
    /// The "first music sample" line was printed for the pick (once).
    first_music_noted: bool,
    /// The raw input thread's drop count when this play took it (it is cumulative over the run).
    raw_dropped_base: u64,
    show_ur: bool,
    /// The map time failing stopped the play at (`--fail`).
    fail_at: Option<f64>,
    mouse_buttons: bool,
    /// The held quick-retry key (stable's `keyQuickRetry`) and its black fade.
    retry_hold: crate::play_keys::RetryHold,
    /// `HoldForMenuButton.HoldButton` with `AlwaysRequireHoldingForPause`: Esc held to pause
    pause_hold: crate::play_keys::RetryHold,
    /// The mouse button that started a hold on the HUD's hold-for-menu button (its press and release do not reach the judge).
    hold_mouse: Option<Button>,
    /// `HoldButton.Confirm` ran (the pause fired from the hold or from a press): the HUD button plays its confirm animation once. The value is
    /// the progress then (1 after a hold, 0 for a press), taken by the next frame of the HUD.
    hold_confirm: Option<f64>,
    /// The hit sounds (`None`: none in this run).
    sounds: Option<SoundPlayer>,
    /// Their files being decoded behind the loader (see `install_sounds`).
    sounds_ahead: Option<crate::sounds::SoundsAhead>,
    /// The kit's HUD and playfield are built for this play, under these settings and window size (see `warm_first_frame`).
    warmed_for: Option<(crate::settings::Settings, (u32, u32))>,
    /// Nightcore's drum pattern and Target Practice's metronome
    beats: Option<crate::beat_sounds::BeatSounds>,
    sound_buf: Vec<TimedSound>,
    blocked_buf: Vec<f64>,
    /// A recorded replay drives the judge instead of the mouse and keys.
    replay: Option<Replay>,
    /// The speed to give back when the fast-forward key (`Shift`, held) is released.
    before_fast_forward: Option<f64>,
    /// The passes one host frame of the replay ran (kept to avoid allocating every frame).
    replay_passes: Vec<osu_judge::ReplayFrame>,
    /// The debug read-out and key hints (F1).
    debug: bool,
    checks: consistency::Consistency,
    misses: crate::miss_picker::MissPicker,
    trail: Trail,
    /// The offsets between the audio and gameplay time (see [`crate::offsets`]).
    offsets: Offsets,
    /// lazer's platform offset plus the set's negated online offset (kept so a new global offset from the options panel can be applied live).
    platform_offset_ms: f64,
    offset_changed: Option<Instant>,
    /// MD5 of the map's `.osu` file: the key of the saved beatmap offset.
    md5: String,
    /// The legacy HUD's key overlay: presses of K1, K2, M1, M2 this play.
    key_overlay: crate::legacy::overlay::KeyOverlay,
    /// Tab: the scoreboard of the map's saved scores (on by default, as in stable).
    show_board: bool,
    /// The saved scores of this map for the scoreboard, and the score store version they were read at.
    board_scores: Arc<[(u64, u32)]>,
    board_ver: u64,
    offset_store: OffsetStore,
    /// Alt is down (Alt and Plus or Minus change the beatmap offset).
    alt: bool,
    /// Control is held (lazer's `ToggleReplaySettings` is Ctrl+H).
    ctrl: bool,
    /// Shift is held (with a watched replay it also widens the mistake keys to Meh/Ok).
    shift: bool,
    /// lazer's replay overlay (see [`crate::lazer_replay`]), built when a replay is watched under Presentation=Lazer.
    replay_menus: Option<crate::lazer_replay::ReplayMenus>,
    /// The overlay of the play to come, loaded behind the loader.
    replay_ahead: Option<crate::lazer_replay::ReplayMenus>,
    replay_message: Option<osu_lazer::replay_overlay::ReplayMessage>,
    /// The watched replay's shared analysis (see [`crate::replay_stats`]); empty when there
    /// is no replay with an analysis.
    replay_stats: crate::replay_stats::ReplayStatsHolder,
    /// Length of the music in ms: an estimate until `music_complete`.
    music_ms: f64,
    /// Slider meshes being tessellated on worker threads for this map (see [`crate::prewarm`]).
    prewarm: Option<crate::prewarm::Prewarm>,
    /// The skin failed to load at `attach`: it must not be remembered as chosen.
    skin_failed: bool,
    result_shown: bool,
    score_completed_at: Option<Instant>,
    /// The finished play's score for lazer's results screen, until the window's owner takes it.
    results_handoff: Option<crate::lazer_flow::ResultsHandoff>,
    outgoing_loader: Option<(crate::lazer_flow::LoaderRun, f64)>,
    /// The loader once it is no longer drawn, freed over the next frames.
    loader_unused: Option<crate::lazer_flow::LoaderRun>,
    /// Keep the clock and inputs at the start until the player appears.
    practice_entry: crate::frame::PracticeEntry,
    /// Name of the difficulty and the set's online id, for the saved score.
    diff_name: String,
    set_id: Option<u64>,
    /// This play counts as a score: a full play from the start with no autoplay, replay, seek, loop or changed difficulty.
    scorable: bool,
    /// What `scorable` is after an instant restart.
    scorable_base: bool,
    /// The rate the play started with; a restart at another rate (practice speed change) is not scorable.
    start_rate: f64,
    /// The score of this play is saved already.
    score_saved: bool,
    /// The finished play beat the best score saved before it (shown on the results screen).
    new_best: bool,
    title: String,
    assets: Assets,
    legacy: Option<crate::legacy::Legacy>,
    /// The map's own skin files (lazer: `LegacyBeatmapSkin`), when `BeatmapSkins` or `BeatmapColours` is on and the user's skin is a file skin.
    map_skin: Option<Arc<crate::legacy::beatmap::MapSkin>>,
    /// The map's own `failsound` files (`BeatmapHitsounds` on).
    map_fail_sound: Vec<(String, Vec<u8>)>,
    /// The three beatmap toggles this play was made with (`BeatmapSkins`, `BeatmapColours`, effective `BeatmapHitsounds`):
    /// lazer binds them live to the play's skin container, so the window owner rebuilds a prepared play when they moved
    /// after `Prepare` (see [`App::loader_toggles_changed`]).
    built_skins: bool,
    built_colours: bool,
    built_hitsounds: bool,
    /// lazer's HUD, when this play draws it (Presentation=Lazer with an Argon or Triangles skin); its fonts live in the `Kit`.
    lazer_hud: Option<crate::lazer_hud::LazerHud>,
    /// lazer's playfield, when this play draws it (Presentation=Lazer with the Argon skin); its fonts live in the `Kit`.
    lazer_field: Option<crate::lazer_field::LazerField>,
    /// lazer's pause, fail and click-to-resume overlays, built when the first one is wanted (see [`crate::lazer_play`]).
    lazer_play: Option<crate::lazer_play::PlayMenus>,
    play_menu_events: Vec<crate::lazer_play::PlayMenuEvent>,
    /// The fail animation of a Presentation=Lazer play started at this moment (`FailAnimationContainer.Start`).
    fail_started: Option<Instant>,
    /// The pause overlay was left with Continue and the orange cursor waits for its click (`OsuResumeOverlay`).
    resume_wait: bool,
    /// Latest playfield cursor seen while `resume_wait` is true; synced into `input.cursor` on confirmation.
    resume_cursor: Option<[f32; 2]>,
    /// Net unmatched `MouseLeft` down edges between raw input (+) and winit (-) during resume, so delayed winit
    /// presses after raw confirmation are swallowed one-for-one in order without letting a confirming click hit Skip.
    resume_left_down_balance: i32,
    resume_left_down_at: Option<Instant>,
    /// Stable fail: the pitch mode to give back when the slowdown sweep ends (the sweep resamples so the pitch falls with the speed).
    fail_pitch_restore: Option<SpeedMode>,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    scene: Scene,
    input: InputFrame,
    rate: f64,
    paused: bool,
    /// Gameplay time (ms) of the last successful pause (`Player.lastPauseActionTime`): a further pause
    /// inside the 1 s cooldown after it is ignored while the play is actually playing.
    last_pause_at: Option<f64>,
    /// The window lost the focus while a pause was not yet allowed (a break, or the pause cooldown):
    /// lazer reschedules the focus-loss pause until it can happen (`Player.updatePauseOnFocusLostState`).
    focus_pause_pending: bool,
    lead_in: f64,
    start: Instant,
    last_frame: Instant,
    next_frame: Instant,
    /// Draws a capped play's frames when input comes (see [`crate::input_pacing`]).
    pacing: crate::input_pacing::InputPacing,
    /// Experimental opt-in Windows early redraw state for fresh raw motion at 1000 FPS.
    early_redraw: crate::motion_early_redraw::EarlyRedraw,
    /// The window cannot be seen (minimised or fully covered): no image is acquired and nothing is presented.
    occluded: bool,
    /// When the next occluded update tick is due.
    occluded_tick: Instant,
    stats: Stats,
    done: bool,
    /// Why the window had to close at start (a skin that cannot be drawn).
    failed: Option<String>,
    /// Started from the menu: the map's end and Esc go back to it.
    from_menu: bool,
    end: PlayEnd,
    screen: PlayPhase,
    ui: Option<UiAssets>,
    /// The highlighted button of the pause or fail screen.
    sel: Option<usize>,
    /// The pointer in window pixels.
    pointer: [f32; 2],
    result: Option<crate::input::Summary>,
    /// What the results screen shows besides the summary, made once when it opens: the health curve, stable's geki and
    /// katu counts and the header line with the date.
    result_life: Vec<f32>,
    result_gk: (u32, u32),
    result_played: String,
    creator: String,
    background_bytes: Option<Vec<u8>>,
    /// The map's picture being decoded on a thread (started behind the loader, or at attach), taken when it is done.
    background_rx: Option<std::sync::mpsc::Receiver<Option<Vec<u8>>>>,
    /// The slot the background is uploaded into once the dim shows it.
    background_slot: Option<osu_menu::Img>,
    background: Option<osu_menu::Img>,
    /// The play is over (see `end`); the owner of the window takes it from here.
    over: bool,
    /// The raw input thread (`None`: Z, X, the mouse buttons and the cursor come through winit).
    raw: Option<RawInput>,
    /// The play's virtual cursor under high precision mouse, and which source owns the mouse (see `SensState`).
    sens: SensState,
    qpc: QpcBase,
    /// Gives input events and frames to the judge in time order.
    feeder: Feeder,
    /// In frame timing mode, mouse events follow the keyboard events for this update.
    frame_mouse: Vec<TimedInput>,
    /// A press on the orange target is shown by the HUD, but cannot hit the object behind it.
    resume_hud_button: Option<Button>,
    /// Scratch for the events of one look at the input queue.
    events: Vec<TimedInput>,
}

/// Plays one map in a window of its own, as `main` does for song words.
pub fn run(args: Args, loaded: Loaded) -> Result<(), String> {
    crate::game::run_play(args, loaded)
}

/// What the plays of one run share, so a play does not upload its pictures again: the pictures of the game and the
/// menus, the skin, and the slot the map's background is drawn from. Lives as long as the window and its renderer.
#[derive(Default)]
pub struct Kit {
    pub(crate) assets: Option<Assets>,
    pub(crate) ui: Option<UiAssets>,
    /// The skin once chosen: `Some(None)` is the Argon look.
    pub(crate) skin: Option<Option<crate::legacy::Legacy>>,
    /// The skin setting `skin` was loaded for.
    pub(crate) skin_for: Option<String>,
    /// The skin opened for this attach, shared by its legacy load, HUD and playfield (dropped at the end
    /// of the attach, when those readers are done; see `attach`).
    pub(crate) skin_opened: Option<crate::legacy::OpenedSkin>,
    /// Skins no longer selected; their pictures are freed at the next `attach` (a renderer is needed).
    pub(crate) skin_stale: Vec<crate::legacy::Legacy>,
    /// The skin of the play the loader holds, being read and uploaded ahead of its `attach`.
    skin_ahead: Option<skin_ahead::SkinAhead>,
    /// Loads of it that were dropped halfway; freed like `skin_stale`.
    loads_stale: Vec<crate::legacy::LegacyLoad>,
    /// The picture of a play that never started, freed like `skin_stale`.
    background_stale: Option<crate::lazer_select::PlayBackground>,
    pub(crate) play_bg: Option<osu_menu::Img>,
    /// The sound engine, opened once: the menu's preview and every play use it, so a play start never opens a device.
    pub(crate) audio: Option<Rc<AudioEngine>>,
    /// Whether `audio` was opened in exclusive mode (a changed setting opens it again).
    pub(crate) audio_exclusive: bool,
    /// The skin's hit sounds that stay loaded in `audio` between plays.
    pub(crate) samples: crate::session::SampleCache,
    /// The raw input thread, kept between plays; it is pointed at no window while the menu is up.
    pub(crate) raw: Option<RawInput>,
    /// When the menu pick that starts the next play was made (for the first-frame timing line).
    pub(crate) pick_at: Option<Instant>,
    /// lazer's HUD fonts, textures and node tree, loaded on the first play that draws it.
    pub(crate) lazer_hud: Option<crate::lazer_hud::LazerHud>,
    /// Loading it failed (the files are missing): the plays keep the legacy HUD.
    pub(crate) lazer_hud_failed: bool,
    /// The thread reading lazer's HUD files while the menu is up (see [`Kit::preload_lazer_hud`]).
    lazer_hud_parts: Option<std::thread::JoinHandle<HudPreload>>,
    /// lazer's playfield, fonts and textures loaded, and its tree.
    pub(crate) lazer_field: Option<crate::lazer_field::LazerField>,
    pub(crate) lazer_field_failed: bool,
    pub(crate) lazer_field_parts: Option<std::thread::JoinHandle<Result<crate::lazer_field::Parts, String>>>,
    hud_uploaded: usize,
    field_uploaded: usize,
    text_upload: Option<crate::skin::BitmapUpload>,
}

struct HudPreload {
    hud: Result<crate::lazer_hud::Parts, String>,
    text: Option<crate::skin::BitmapUpload>,
}

impl Kit {
    /// Only global assets are warmed here. The skin and settings are resolved by attach.
    pub(crate) fn prewarm_loader_atlas(&mut self, host: &mut Renderer) {
        if crate::settings::presentation() != crate::settings::Presentation::Lazer {
            return;
        }
        self.preload_lazer_hud();
        self.preload_lazer_field();
        if self.lazer_hud_parts.as_ref().is_some_and(|thread| thread.is_finished()) {
            self.load_lazer_hud();
        }
        if self.lazer_field_parts.as_ref().is_some_and(|thread| thread.is_finished()) {
            self.load_lazer_field();
        }
        let assets = self.assets.get_or_insert_with(Assets::default);
        let hud = self.lazer_hud.as_ref().map_or(&[][..], |h| h.prewarm_images());
        let field = self.lazer_field.as_ref().map_or(&[][..], |f| f.prewarm_images());
        if self.hud_uploaded >= hud.len() && self.field_uploaded >= field.len() && self.text_upload.is_none() {
            return;
        }
        {
            let r = &mut *host;
            let started = Instant::now();
            // Batch the prewarm: up to 12 pictures per loader call as before, but submitted in small contiguous
            // slices (HUD first, then field, then the text-font steps) so each call flushes the atlas once per
            // slice instead of once per picture. The existing 2 ms allowance is checked between slices.
            let mut remaining = 12;
            while remaining > 0 {
                if self.hud_uploaded < hud.len() {
                    let n = (hud.len() - self.hud_uploaded).min(remaining).min(4);
                    r.prewarm_ui_images(&hud[self.hud_uploaded..self.hud_uploaded + n]);
                    self.hud_uploaded += n;
                    remaining -= n;
                } else if self.field_uploaded < field.len() {
                    let n = (field.len() - self.field_uploaded).min(remaining).min(4);
                    r.prewarm_ui_images(&field[self.field_uploaded..self.field_uploaded + n]);
                    self.field_uploaded += n;
                    remaining -= n;
                } else if let Some(text) = self.text_upload.as_mut() {
                    remaining -= 1;
                    match text.step(r) {
                        Some(true) => {}
                        Some(false) => assets.set_text(self.text_upload.take()),
                        None => {
                            self.text_upload = None;
                            assets.set_text(None);
                        }
                    }
                } else {
                    break;
                }
                if started.elapsed() >= Duration::from_millis(2) {
                    break;
                }
            }
        }
    }
    /// [`Kit::preload_lazer_hud`] for lazer's playfield (the Torus fonts and the FontAwesome pages take about as long to read).
    pub(crate) fn preload_lazer_field(&mut self) {
        if self.lazer_field.is_some() || self.lazer_field_parts.is_some() || self.lazer_field_failed || crate::settings::presentation() != crate::settings::Presentation::Lazer {
            return;
        }
        let Some(dir) = crate::skin::asset_dir() else { return };
        self.lazer_field_parts = std::thread::Builder::new().name("lazer-field-load".into()).spawn(move || crate::lazer_field::Parts::read(&dir)).ok();
    }

    /// Reads lazer's HUD fonts and textures on a thread, so the first play that draws that HUD finds them ready (they take about
    /// 75 ms to read, which a pick to first frame under 100 ms cannot spare). Under Presentation=Stable nothing is read.
    pub(crate) fn preload_lazer_hud(&mut self) {
        if self.lazer_hud.is_some() || self.lazer_hud_parts.is_some() || self.lazer_hud_failed || crate::settings::presentation() != crate::settings::Presentation::Lazer {
            return;
        }
        let Some(dir) = crate::skin::asset_dir() else { return };
        self.lazer_hud_parts = std::thread::Builder::new().name("lazer-hud-load".into()).spawn(move || HudPreload {
            hud: crate::lazer_hud::Parts::read(&dir),
            text: crate::skin::BitmapFont::read(&dir, "Fonts.Torus.Torus-Bold", crate::skin::BitmapFont::CHARSET),
        }).ok();
    }
    fn load_lazer_hud(&mut self) {
        if self.lazer_hud.is_some() || self.lazer_hud_failed {
            return;
        }
        let started = Instant::now();
        let ahead = self.lazer_hud_parts.is_some();
        let parts = match self.lazer_hud_parts.take() {
            Some(t) => match t.join() {
                Ok(preload) => {
                    if !self.assets.as_ref().is_some_and(Assets::text_loaded) {
                        self.text_upload = preload.text;
                    }
                    preload.hud
                }
                Err(_) => Err("the loading thread stopped".to_string()),
            },
            None => crate::skin::asset_dir().ok_or_else(|| "the folder .assets/lazer is missing".to_string()).and_then(|d| crate::lazer_hud::Parts::read(&d)),
        };
        match parts.map(crate::lazer_hud::LazerHud::from_parts) {
            Ok(h) => {
                let ms = started.elapsed().as_secs_f64() * 1000.0;
                crate::say!("startup: lazer HUD fonts and textures {ms:.1} ms ({})", if ahead { "read ahead on a thread" } else { "read now" });
                crate::diag::load_stage("lazer_hud_load_ms", ms);
                self.lazer_hud = Some(h);
            }
            Err(e) => {
                self.lazer_hud_failed = true;
                crate::diag_warn!("osu-app: lazer's HUD is not available ({e}); the legacy HUD is drawn");
            }
        }
    }

    fn load_lazer_field(&mut self) {
        if self.lazer_field.is_some() || self.lazer_field_failed {
            return;
        }
        let started = Instant::now();
        let ahead = self.lazer_field_parts.is_some();
        let parts = match self.lazer_field_parts.take() {
            Some(t) => t.join().unwrap_or_else(|_| Err("the loading thread stopped".to_string())),
            None => crate::skin::asset_dir().ok_or_else(|| "the folder .assets/lazer is missing".to_string()).and_then(|d| crate::lazer_field::Parts::read(&d)),
        };
        match parts.map(crate::lazer_field::LazerField::from_parts) {
            Ok(f) => {
                let ms = started.elapsed().as_secs_f64() * 1000.0;
                crate::say!("startup: lazer playfield fonts and textures {ms:.1} ms ({})", if ahead { "read ahead on a thread" } else { "read now" });
                crate::diag::load_stage("lazer_field_load_ms", ms);
                self.lazer_field = Some(f);
            }
            Err(e) => {
                self.lazer_field_failed = true;
                crate::diag_warn!("osu-app: lazer's playfield is not available ({e}); the legacy painter draws");
            }
        }
    }

    /// The opened skin for `choice` and `map`: the one opened earlier in this attach when it was opened
    /// for the same setting, else a fresh open. `attach` drops it when the play's readers are done.
    pub(crate) fn skin_opened_for(&mut self, choice: Option<&str>, map: Option<&crate::legacy::beatmap::MapSkin>) -> Result<Option<crate::legacy::OpenedSkin>, String> {
        let want = crate::legacy::skin_key(choice, map);
        if self.skin_opened.as_ref().is_some_and(|o| o.skin_key == want) {
            return Ok(self.skin_opened.clone());
        }
        let opened = crate::legacy::open_skin(choice, map)?;
        self.skin_opened = opened.clone();
        Ok(opened)
    }

    /// The selected skin changed: the cached skin goes to the to-free list.
    pub(crate) fn discard_skin(&mut self) {
        self.drop_skin_ahead();
        self.skin_opened = None;
        if let Some(Some(l)) = self.skin.take() {
            self.skin_stale.push(l);
        }
        self.skin = None;
    }

    /// Puts the sound engine of the run in place: the one open already, or a new one when there is none or the
    /// exclusive setting changed.
    pub(crate) fn engine(&mut self, args: &Args) -> Result<Rc<AudioEngine>, String> {
        if let Some(a) = &self.audio
            && self.audio_exclusive == args.exclusive
        {
            return Ok(Rc::clone(a));
        }
        // The old one (and its samples) goes first: an exclusive device cannot be opened twice.
        self.audio = None;
        self.samples = crate::session::SampleCache::default();
        let a = crate::session::open_engine(args).map_err(|e| format!("audio: {e}"))?;
        self.audio_exclusive = args.exclusive;
        self.audio = Some(Rc::clone(&a));
        Ok(a)
    }

    /// Whether the open engine must be replaced to honour `args` (the menu then lets go of its copy first).
    pub(crate) fn engine_stale(&self, args: &Args) -> bool {
        self.audio.is_some() && self.audio_exclusive != args.exclusive
    }
}

/// Prints where the sound goes: the output path, the callback period and the delay the clock allows for.
fn print_audio_output(audio: &AudioEngine, what: &str) {
    let a = audio.stats();
    crate::say!(
        "{what}: {} on {:?}, {} Hz, {} ch, period {:.2} ms ({} frames), output delay {:.2} ms{}",
        a.output_path,
        a.device_name,
        a.sample_rate,
        a.channels,
        a.period_ms,
        a.period_frames,
        a.output_delay_ms,
        a.fallback_reason.as_ref().map_or(String::new(), |r| format!(" (fall-back: {r})"))
    );
}


/// Per-frame quick-retry hold check (lock-free, no allocation). Returns `true` when the hold fires a restart.
pub fn tick_retry_hold(retry_hold: &mut crate::play_keys::RetryHold, holdable: bool, hold_now: f64) -> bool {
    if !holdable {
        *retry_hold = crate::play_keys::RetryHold::default();
        false
    } else {
        retry_hold.fired_with(hold_now, crate::settings::hold_delay())
    }
}

/// Whether the loader's beatmap toggles now (`skins`, `colours`, effective `hitsounds`) differ from the triple a
/// prepared play was made with: any one moved means the window owner makes the play again at `Start`.
fn beatmap_toggles_differ(built: (bool, bool, bool), now: (bool, bool, bool)) -> bool {
    built != now
}

/// lazer: `Player.PauseCooldownDuration`: the amount of gameplay time after a pause in which a second pause is refused.
const PAUSE_COOLDOWN_MS: f64 = 1000.0;

/// Whether a pause at gameplay time `now` falls inside the cooldown after the pause at `last_pause_at`.
/// Only an actually playing play has a cooldown (lazer's `PlayingState`); the time is gameplay time, so the
/// pause itself (which stops the clock) does not count towards it.
// lazer: Player.PauseCooldownActive
fn pause_cooldown_active_at(playing: bool, last_pause_at: Option<f64>, now: f64) -> bool {
    playing && last_pause_at.is_some_and(|t| now < t + PAUSE_COOLDOWN_MS)
}

/// Whether lazer's fail animation is still running: the fail screen, less than 2.5 s after it started.
fn fail_sweep_live_at(screen: PlayPhase, since_fail: Option<Duration>) -> bool {
    screen == PlayPhase::Fail && since_fail.is_some_and(|s| s < Duration::from_millis(2500))
}

/// The HUD's hold-for-menu button takes a mouse press on it while `AlwaysShowHoldForMenuButton` is on: the press begins the hold (the same
/// `Progress` the pause key moves) and neither it nor its release reaches the judge, as `HoldButton.OnMouseDown` returns true. A press needs
/// no other button held (`Buttons.Count() == 1`). Returns whether the event was taken.
// lazer: osu.Game/Screens/Play/HUD/HoldForMenuButton.cs HoldButton.OnMouseDown, OnMouseUp
#[allow(clippy::too_many_arguments)]
fn hold_mouse_event(hud: Option<&crate::lazer_hud::LazerHud>, playing: bool, pointer: [f32; 2], hold: &mut crate::play_keys::RetryHold, started: &mut Option<Button>, held: (bool, bool), now_ms: f64, button: Button, down: bool) -> bool {
    if !matches!(button, Button::MouseLeft | Button::MouseRight) {
        return false;
    }
    if !down {
        if *started == Some(button) {
            // AbortConfirm (`!e.HasAnyButtonPressed`)
            *started = None;
            hold.release_with(now_ms, crate::settings::hold_delay());
            return true;
        }
        return false;
    }
    if !playing || !crate::settings::show_hold_button() || !hud.is_some_and(|h| h.hold_button_hit(pointer, true)) {
        return false;
    }
    if started.is_none() && !held.0 && !held.1 {
        *started = Some(button);
        hold.press(now_ms, crate::settings::hold_delay());
    }
    true
}

/// Per-frame quick-retry black fade alpha (lock-free, no allocation).
pub fn retry_hold_fade(retry_hold: &crate::play_keys::RetryHold, hold_now: f64) -> f32 {
    retry_hold.progress_with(hold_now, crate::settings::hold_delay()) as f32
}

impl App {
    fn frame(&mut self) {
        self.frame_at(None);
    }

    fn frame_at(&mut self, wait_until: Option<Instant>) {
        self.poll_dropped_imports();
        if !self.shift && self.before_fast_forward.is_some() { self.end_fast_forward(); }
        if let Some(limit) = self.args.exit_after
            && self.start.elapsed().as_secs_f64() >= limit
        {
            self.done = true;
            self.finish(PlayEnd::ExitAfter);
            return;
        }
        let started = Instant::now();
        self.disarm_motion_wake();
        // The swap chain's wait (frame latency, vsync) happens here, before input and the
        // clock are read: the frame is then drawn from data as fresh as it can be and presented as soon as it is
        // composed. Occluded no image is taken (a dropped acquired frame stalls the next acquire); the update
        // below still runs, so judging by audio time, sounds and the clock go on exactly as they did when a
        // minimised window's acquire first came back undrawable (which still skips the scene build below).
        let image = match self.renderer.as_ref().filter(|_| !self.occluded) {
            Some(r) => match r.acquire() {
                Ok(f) => Some(f),
                Err(e) => {
                    crate::diag_warn!("render error: {e}");
                    self.finish(PlayEnd::Closed);
                    return;
                }
            },
            None => None,
        };
        let acquired = Instant::now();
        // Keep a prepared image on the stack for this frame only. The cap
        // follows the update, even if we acquired during the preceding wait.
        let (entered, after_acquire) = if let Some(target) = wait_until {
            self.wait_after_acquire(target);
            let now = Instant::now();
            (now, now)
        } else {
            (started, acquired)
        };
        self.early_redraw.on_frame_enter(entered);
        self.schedule_next_frame(entered);
        self.pacing.frame_entered(entered);
        self.checks.frame(entered, !self.paused && !self.occluded && self.screen == PlayPhase::Play);
        self.tick_lazer_overlays();
        self.tick_replay_overlay();
        // Hold to retry: the restart comes once the key has been held for lazer's hold time.
        let hold_now = self.clock_ms();
        // The results screen of the stable look takes the hold too (lazer: `HotkeyRetryOverlay` of the results screen).
        let on_results = self.screen == PlayPhase::Results && !self.lazer_results();
        let retry_holdable = self.screen == PlayPhase::Play || on_results || self.fail_sweep_live();
        if tick_retry_hold(&mut self.retry_hold, retry_holdable, hold_now) {
            if self.quick_retry() {
                return;
            }
            if on_results {
                self.close_menu();
            }
        }
        // lazer: HoldToConfirmOverlay.audioVolume = 1 - progress on the tracks and on the samples; the track mixer's filters and volume
        // adjustments (dialog, loader) move with this frame's clock
        if tick_retry_hold(&mut self.pause_hold, self.screen == PlayPhase::Play, hold_now) {
            self.pause_hold = crate::play_keys::RetryHold::default();
            // lazer: Player.Pause (`PauseCooldownActive` refuses a completed hold's pause too)
            if !self.pause_cooldown_active() {
                self.hold_confirm = Some(1.0);
                self.open_pause();
            }
        }
        self.tick_focus_pause();
        crate::track_fx::set_hold_progress(Some(f64::from(retry_hold_fade(&self.retry_hold, hold_now))).filter(|p| *p > 0.0));
        crate::track_fx::apply(&self.audio);
        crate::track_fx::set_volumes(&self.audio, &self.settings);
        // Drain both input sources before the frame's gameplay clock advances.
        self.drain_input();
        self.flush_frame_mouse();
        self.pacing.input_taken();
        self.early_redraw.on_frame_input_consumed();
        // The pen reports this frame's input took (the stats overlay's pen timing).
        crate::hub::feed_tablet(rawinput::qpc_now());
        let now = Instant::now();
        let dt = now - self.last_frame;
        self.last_frame = now;
        let s = &mut self.stats;
        if s.frames > 0 {
            s.sum_frame += dt;
            s.worst_frame = s.worst_frame.max(dt);
            s.ema_frame_ms += (dt.as_secs_f32() * 1000.0 - s.ema_frame_ms) * 0.05;
            s.d.frame_interval(dt);
        }
        s.d.tick_mem(now);

        let raw = self.clock.now_ms();
        if raw < s.last_clock && !s.expect_jump {
            s.backwards += 1;
            s.worst_back_ms = s.worst_back_ms.max(s.last_clock - raw);
            s.d.clock_back(s.last_clock - raw);
            s.first_back_at.get_or_insert(raw);
        }
        s.last_clock = raw;
        s.expect_jump = false;
        s.frames += 1;
        let mut t = self.offsets.map_time(raw, self.rate);
        // hook (options/overlay): the stats overlay's audio and clock numbers
        crate::hub::feed_audio(&self.audio, raw, self.rate, !self.paused);

        self.poll_music();
        self.offset_store.flush_if_idle(offsets::SAVE_IDLE);
        if let Some(Ok(())) = self.audio.recover() {
            self.stats.audio_reopens += 1;
            crate::diag::info("audio_recover", "audio output re-opened during a play");
            print_audio_output(&self.audio, "audio output re-opened");
        }
        self.replay_passes.clear();
        if self.replay.is_some() {
            // A replay is fed pass by pass, the way lazer's frame stability runs it: a pass for each replay frame met on
            // the way and a last one at `t`, the cursor interpolated between the frames around each. Nothing while paused.
            // Past the last frame the cursor stays where it was and the passes go on to `t`, so the objects after it are
            // judged (missed) and the result comes.
            if !self.paused && !self.practice_entry.holding {
                let mut passes = std::mem::take(&mut self.replay_passes);
                let mut mouse = false;
                if let Some(r) = self.replay.as_mut() {
                    mouse = r.drives_mouse();
                    r.advance(t, |f| passes.push(*f));
                }
                for f in &passes {
                    self.input = Replay::input_as(f, mouse);
                    let counting = self.pf.keys_counting(f.time, self.judge.score_completed());
                    self.key_overlay.observe_counting(&self.input, f.time, counting);
                    self.judge.replay_frame(f.time, &self.input, t);
                    self.trail.push(f.time, self.input.cursor, self.key_overlay.cursor.scale(f.time));
                    self.play_sounds();
                }
                self.replay_passes = passes;
            }
        } else {
            // A live play's cursor starts where the pointer is (carried over from song select) and moves only with input; the auto
            // cursor along the objects is for Auto and the offscreen paths.
            self.seed_live_cursor();
            if !self.practice_entry.holding {
                // A click the window has not delivered yet keeps the judge at its time, so it can still be judged there.
                let judge_t = self.waiting_click_time().map_or(t, |click| t.min(click.max(self.feeder.fed_to())));
                self.feeder.frame(self.judge.as_mut(), &self.input, judge_t);
            }
            // lazer: Autopilot moves the cursor; the player's mouse does not.
            if let Some(c) = self.judge.cursor_override() {
                self.input.cursor = c;
                self.input.mouse_seen = true;
            }
        }
        self.play_sounds();
        if let Some(b) = self.beats.as_mut() {
            b.tick_with_sample_state(&self.audio, t, self.paused || self.practice_entry.holding, self.judge.beat_samples_disabled(t));
        }
        // lazer: Player.onFail restarts at once when a fail condition mod has "Restart on fail" (`ModFailCondition.RestartOnFail`).
        if (self.args.mods.assist.accuracy_challenge.is_some_and(|a| a.restart) || self.args.extras.restart_on_fail)
            && self.fail_at.is_none() && self.judge.is_failed() && self.quick_retry()
        {
            return;
        }
        // `--fail`: the play stops where lazer's health runs out.
        if self.args.enforce_fail() && self.fail_at.is_none() && self.judge.is_failed() {
            let at = self.judge.would_fail().map_or(t, |f| f.time);
            self.fail_at = Some(at);
            if self.lazer_results() {
                // lazer: FailAnimationContainer.Start: the track keeps playing while its frequency runs down (the clock follows it
                // and stops at the end), through the low-pass and high-pass filters at half volume.
                self.audio.start_fail_effect();
            }
            // Stable keeps the music running and runs it down first (`stable_fail.rs`).
            self.paused = true;
            self.judge.set_paused(true);
            self.play_sounds();
            crate::diag::set_live(Some(self.diag_record("failed")));
            crate::say!("failed at {:.1} s (judgement {}); R restarts", at / 1000.0, self.judge.would_fail().map_or(0, |f| f.judgement));
            if let Some(sm) = self.judge.snapshot() {
                self.save_score(&sm, true);
            }
            if !self.lazer_results() {
                self.start_stable_fail_sweep();
            }
            // Leaving focused relative play for the fail screen: hand the virtual position to the host
            // cursor (the fail overlay's pointer stands where the drawn cursor was), then forget it — a
            // retry from here reseeds from the handed-off OS cursor.
            if self.lazer_results() {
                self.hand_off_relative_cursor();
                self.sens.cursor.reset();
                self.screen = PlayPhase::Fail;
                self.sel = None;
            }
            if self.lazer_overlays() {
                // lazer: FailAnimationContainer.Start (2.5 s of effects and the fail sound), then the FailOverlay
                self.fail_started = Some(Instant::now());
                // lazer: `SampleInfo("Gameplay/failsound")` through the skin chain: Argon has its own (`Gameplay/Argon/failsound`).
                // A folder skin's own `failsound` file answers first (`Skin.GetSample`); the built-in skins play lazer's resource by name.
                let file = crate::sounds::fail_sound_file(self.args.skin.as_deref(), &self.map_fail_sound, self.map_skin.as_deref().is_some_and(|m| m.classic)).and_then(|b| self.audio.load_sample(b).ok());
                if let Some(id) = file {
                    self.audio.play_sample_pitched(id, 1.0, 0.0, 1.0);
                } else {
                    let name = crate::skin::asset_dir()
                        .map(crate::sounds::plan::Resources::Dir)
                        .and_then(|res| {
                            let b = crate::legacy::chosen_class(self.args.skin.as_deref()).as_deref().and_then(crate::sounds::plan::Builtin::of_class)?;
                            b.resource_names("Gameplay/failsound").into_iter().find(|n| res.get(n).is_some())
                        })
                        .unwrap_or_else(|| "Gameplay/failsound".to_string());
                    if let Some(m) = self.lazer_play.as_mut() {
                        m.play_sample(&self.audio, &name);
                    }
                }
            }
            if self.lazer_results()
                && let Some(w) = &self.window
            {
                w.set_cursor_visible(true);
            }
        }
        self.tick_stable_fail_sweep();
        // The section loop: at point B the play goes back to a little before point A.
        if self.fail_at.is_none()
            && !self.paused
            && !self.practice_entry.holding
            && self.section.range().is_some_and(|(_, b)| t >= b)
        {
            // Stage the attempt only at B. A busy audio queue can delay the jump by
            // several frames, but those frames still belong to the same attempt.
            let mut section = self.section.clone();
            let valid = self.checks.valid;
            if let Some(target) = section.check_settled(t, self.judge.as_ref(), self.lead_in, &self.pf.map) {
                let finished = self.judge.section_stats();
                if self.seek_to(target) {
                    let comparison = self.record_attempt(finished, valid);
                    self.checks.begin(&self.audio);
                    self.stats.loop_jumps += 1;
                    t = target;
                    self.notify(comparison.unwrap_or_else(|| format!("attempt {}", section.attempts)));
                    self.section = section;
                }
            }
        }
        if self.play && self.replay.is_none() && self.input.mouse_seen {
            self.trail.push(t, self.input.cursor, self.key_overlay.cursor.scale(t));
        }
        let lazer_results = self.lazer_results();
        // A section spanning the final note can outlast the results delay (zero in fast mode).
        // Finish its attempt before offering results or fading out the field.
        let looping = self.section.range().is_some();
        let open_ms = results_open_delay(crate::settings::fast_mode(), lazer_results);
        let art_ready = !looping && crate::play_ui::preload_results_art(&mut self.ui, &mut self.renderer, t, self.pf.end_ms(), self.rate);
        let due = if lazer_results {
            !looping && self.lazer_results_due(now, open_ms)
        } else {
            results_due_after(self.play, self.result_shown, self.fail_at.is_some(), t, self.pf.end_ms(), self.rate, open_ms)
        };
        if due && art_ready
            && let Some(s) = self.judge.summary()
        {
            self.result_shown = true;
            self.record_complete_map(&s);
            self.misses = crate::miss_picker::MissPicker::from_play(&self.pf.map, self.judge.as_ref());
            let mut played_mods = self.mods;
            played_mods.rate = self.rate;
            self.misses.setup = Some((played_mods, self.args.extras));
            if lazer_results {
                // lazer: Player.cs Player.progressToResults queues Results once the delay and score preparation finish.
                s.print(&self.title);
                let mut rec = self.save_score(&s, false);
                // lazer: ReplayPlayer uses the watched ScoreInfo's identity for the local replay button
                // and score list, while retaining the statistics from this playback.
                if let Some((_, date, _)) = self.replay.as_ref().and_then(|r| r.recording.as_ref()) {
                    rec.date_ms = *date;
                }
                self.results_handoff = Some(crate::lazer_flow::ResultsHandoff {
                    misses: std::mem::take(&mut self.misses),
                    recording: self.replay.as_ref().and_then(|r| r.recording.as_ref()).map(|(name, date, _)| (name.clone(), *date)),
                    record: rec,
                    map_bytes: Some(Arc::clone(&self.osu_bytes)),
                    hits: s.hit_errors.iter().map(|h| (h.time_ms, h.error_ms)).collect(),
                    events: s.hit_events.to_vec(),
                    od: f64::from(self.pf.map.difficulty.od),
                    auto: self.args.auto,
                });
                self.result = Some(s);
                // Leaving focused relative play for lazer's results screen: hand the virtual position to
                // the host cursor, then forget it (the next play is a new `App` anyway).
                self.hand_off_relative_cursor();
                self.sens.cursor.reset();
                // (the frame goes on: its swap chain image is drawn and presented, never dropped)
                self.finish(PlayEnd::Results);
            } else {
                self.result_life = self.life_curve(s.span_ms);
                self.result_gk = self.geki_katu_counts();
                self.result_played = format!("Played by {PLAYER_NAME} on {}.", crate::screens::played_on_now());
                s.print(&self.title);
                // Without `--fail` a play cannot fail, like stable's NoFail: a play whose health would have run out is kept as a
                // pass marked NF (stable lists NoFail plays in its local ranking).
                self.save_score(&s, false);
                self.result = Some(s);
                // Leaving focused relative play for the results screen: hand the virtual position to the
                // host cursor, then forget it — a retry from here reseeds from the handed-off OS cursor.
                self.hand_off_relative_cursor();
                self.sens.cursor.reset();
                self.screen = PlayPhase::Results;
                crate::diag::set_live(Some(self.diag_record("results")));
                if let Some(w) = &self.window {
                    w.set_cursor_visible(self.want_cursor());
                }
            }
        }
        if self.background_rx.is_some()
            && let Some(mut r) = self.renderer.take()
        {
            self.upload_background(&mut r);
            self.begin_background(&mut r);
            self.renderer = Some(r);
        }
        self.poll_prewarm();
        let mut practice = self.practice_view();
        // Both menus present failure themselves. The practice HUD's full-screen FAILED
        // banner would otherwise put 55% black over the entire stable run-down.
        let lazer_menus = self.lazer_play.is_some() && self.lazer_results();
        if lazer_menus || self.ui.is_some() {
            practice.failed = None;
        }
        if self.board_ver != crate::scores::version() {
            self.board_ver = crate::scores::version();
            self.board_scores = crate::scores::board_for(&self.md5).into();
        }
        let mod_list = self.mod_list;
        let kind_now = self.menu_kind();
        let controls = self.pause_controls();
        // Minimised or hidden: nothing is drawn (the play went on above).
        if !image.as_ref().is_some_and(osu_render::Frame::is_drawable) {
            self.stats.d.skip_present();
            self.stats.pending_stamp = None;
            self.stats.pending_motion = None;
            return;
        }
        self.sync_replay_timeline(crate::settings::replay_timeline_marks());
        self.refresh_checks(entered);
        let Some((w, h)) = self.renderer.as_ref().map(Renderer::size) else { return };
        let ms = self.stats.ema_frame_ms;
        let info = HudInfo {
            fail_ms: self.fail_started.filter(|_| self.screen == PlayPhase::Fail).map(|s| s.elapsed().as_secs_f64() * 1000.0),
            time_ms: t,
            rate: self.rate,
            paused: self.paused && !lazer_menus,
            fps: if ms > 0.0 { 1000.0 / ms } else { 0.0 },
            frame_ms: ms,
            window: [w as f32, h as f32],
            offset_ms: self.offsets.user_ms(),
            offset_age_ms: self.offset_changed.map(|c| c.elapsed().as_secs_f64() * 1000.0),
            auto: self.args.auto,
            debug: self.debug,
            practice,
            keys: self.key_overlay,
            mods: mod_list,
            board: self.show_board.then(|| Arc::clone(&self.board_scores)),
        };
        // lazer: a press Alternate or Single Tap blocked flashes the cursor red (`InputBlockingMod`): the legacy cursor reads it from the trail
        let mut blocked = std::mem::take(&mut self.blocked_buf);
        self.judge.take_blocked(&mut blocked);
        for &at in &blocked {
            self.trail.flash(at);
            if let Some(f) = self.lazer_field.as_mut() {
                f.flash_cursor();
            }
        }
        blocked.clear();
        self.blocked_buf = blocked;
        // lazer: Player.cs Player.OnEntering. The entry animation and the HUD see the same
        // host frame as the gameplay clock, including on frames that spend time catching up.
        let elapsed = now.saturating_duration_since(self.start).as_secs_f64() * 1000.0;
        let (scale, alpha) = if lazer_results && !crate::settings::fast_mode() { crate::frame::player_entry(elapsed) } else { (1.0, 1.0) };
        let player = crate::frame::PlayerTransform { scale, alpha };
        // Apply the entry transform before the normal cache refresh and trail/particle geometry generation.
        let drawable_player = player.for_tree_update();
        let hud_ms = self.practice_entry.hud_time(player, elapsed);
        self.update_pieces(t, info.window, drawable_player, (lazer_results && alpha > 0.0).then_some(hud_ms), Some(hud_ms));
        let Some(host) = self.renderer.as_mut() else { return };
        if elapsed >= if crate::settings::fast_mode() { 0.0 } else { 2.0 * osu_lazer::player_loader::screen::CONTENT_OUT_DURATION } {
            if let Some((run, _)) = self.outgoing_loader.take() {
                crate::menu_bg::MenuBackground::evict_menu_logo(host);
                self.loader_unused = Some(run);
            } else if self.loader_unused.as_mut().is_some_and(|run| !run.free_some()) {
                self.loader_unused = None; // a part a frame until here: with the logo's texture all at once cost up to 1 ms
            }
        }
        let loader = self.outgoing_loader.as_mut().map(|(run, time_at_push)| {
            run.set_transition_time(*time_at_push + elapsed);
            run
        });
        let ctx = DrawCtx { assets: &self.assets, judge: self.judge.as_ref(), legacy: self.legacy.as_ref() };
        let started = Instant::now();
        compose_with_loader(&mut self.scene, &mut self.pf, t, &self.input, &self.trail, &info, &ctx, self.lazer_hud.as_mut(), self.lazer_field.as_mut(), loader, player, Some(elapsed));
        self.stats.d.compose_us(started.elapsed().as_micros() as u64);
        if let Some(background) = self.pf.background.as_mut() { background.end_reserve(host) }
        // Keep horizontal replay readings just above the meter. Vertical HUDs own their counters.
        let lazer_counters = self.lazer_hud.as_ref().is_some_and(|h| h.skin() != osu_lazer::hud::HudSkin::Legacy);
        if self.replay.is_some() && self.screen == PlayPhase::Play && !lazer_counters {
            self.replay_stats.paint(&mut self.scene, [w as f32, h as f32], self.pointer, t);
        }
        if self.screen != PlayPhase::Play
            && !(lazer_menus && kind_now.is_some())
            && let Some(ui) = self.ui.as_mut()
        {
            let v = crate::screens::View::new(w as f32, h as f32);
            let [px, py] = self.pointer;
            if self.resume_wait {
                let target = host.playfield_to_screen(self.input.cursor);
                let elapsed = self.pf.screen_opened.map_or(0.0, |stamp| stamp.elapsed().as_secs_f64() * 1000.0);
                crate::screens::draw_resume(&mut self.scene, ui, &v, target, self.pointer, elapsed);
            } else if let Some(kind) = kind_now {
                let hover = self.sel.or_else(|| crate::screens::hit_choice(&v, kind, px, py));
                let text = (kind == crate::screens::PauseKind::Fail).then(|| format!("Failed at {:.1} s", self.fail_at.unwrap_or(t) / 1000.0));
                crate::screens::draw_pause_faded(&mut self.scene, ui, &v, kind, hover, text.as_deref(), stable_fail::screen_fade(&self.pf, kind));
            } else if let Some(sm) = &self.result {
                let codes = self.args.extras.play_codes(&self.mods);
                let rank = crate::screens::rank_of(sm.accuracy, sm.miss, crate::scores::silver_mods(&codes));
                // Autoplay and the NoFail a play gets without `--fail` (see `score_record`) show as stable shows them.
                let has = |name: &str| match name {
                    "easy" => codes.contains(&"EZ"),
                    "halftime" => codes.contains(&"HT") || codes.contains(&"DC"),
                    "hardrock" => codes.contains(&"HR"),
                    "doubletime" => codes.contains(&"DT") || codes.contains(&"NC"),
                    "hidden" => codes.contains(&"HD"),
                    "nofail" => self.args.extras.no_fail || (!self.args.enforce_fail() && sm.would_fail_ms.is_some()),
                    "autoplay" => self.args.auto,
                    _ => false,
                };
                let mods: Vec<&'static str> = crate::screens::mod_icon_order().iter().copied().filter(|m| has(m)).collect();
                let since_open_ms = if crate::settings::fast_mode() { crate::screens::LIFE_REVEALED_MS } else { since_end_ms(t, self.pf.end_ms(), self.rate) - RESULTS_OPEN_MS };
                let rv = crate::screens::ResultView {
                    title: &self.title,
                    creator: &self.creator,
                    played: &self.result_played,
                    summary: sm,
                    rank,
                    mods,
                    life: &self.result_life,
                    geki_katu: self.result_gk,
                    watched: self.args.auto || self.replay.is_some(),
                    since_open_ms,
                    attempts: (self.section.attempts > 0).then_some((self.section.attempts, self.section.best.map(|b| b.accuracy))),
                    background: self.background,
                    new_best: self.new_best,
                    pointer: self.pointer,
                };
                // The shown rank's one letter and the back button's current frame go up now (the results art
                // itself was pumped before this screen was allowed to open).
                ui.ensure_rank(host, rank);
                ui.sync_back_frame(host, since_open_ms);
                let back = crate::screens::back_hit(ui, &v).contains(px, py);
                crate::screens::draw_results(&mut self.scene, ui, &v, &rv, back);
                self.misses.paint(&mut self.scene, (w, h), self.pointer, crate::miss_picker::View::Stable);
            }
            if let Some(c) = controls {
                c.paint(&mut self.scene, (w, h), self.pointer);
            }
            if !self.resume_wait && ui.tex.contains_key("cursor") && crate::screenshot::cursor_visible() {
                crate::screens::draw_screen_cursor(&mut self.scene, ui, &v, self.pointer);
            }
        }
        if self.screen == PlayPhase::Play || self.screen == PlayPhase::Pause {
            // lazer: the replay overlay is a child of the gameplay clock container, under the pause overlay
            if let Some(m) = self.replay_menus.as_mut() {
                m.resize(w as f32, h as f32);
                m.player_transform(player);
                m.draw(&mut self.scene, self.screen == PlayPhase::Play);
            }
        }
        if let Some(m) = self.lazer_play.as_mut() {
            m.resize(w as f32, h as f32);
            m.draw(&mut self.scene);
        }
        if lazer_menus && let Some(c) = controls {
            c.paint(&mut self.scene, (w, h), self.pointer);
        }
        // stable: after the last object the picture fades to black, the results open from black.
        if self.play && !looping && self.fail_at.is_none() && self.pf.end_ms().is_finite() {
            let black = crate::screens::black_after_end_fast(since_end_ms(t, self.pf.end_ms(), self.rate), crate::settings::fast_mode());
            if black > 0.0 {
                self.scene.set_window_space(true);
                self.scene.rect([0.0, 0.0], [w as f32, h as f32], [0.0, 0.0, 0.0, black]);
                self.scene.set_window_space(false);
            }
        }
        // lazer: HotkeyRetryOverlay fades the screen to black while the quick-retry key is held (the music and hit sounds fade with it, see above).
        let fade = retry_hold_fade(&self.retry_hold, hold_now);
        if fade > 0.0 {
            self.scene.rect([0.0, 0.0], [w as f32, h as f32], [0.0, 0.0, 0.0, fade]);
        }
        // hook (options/overlay): the stats overlay and the options panel go on top
        self.checks.paint(&mut self.scene, w, h);
        crate::hub::paint_host(&mut self.scene, host);
        {
            let r = host;
            let image = image.expect("acquired frame");
            crate::screenshot::before_frame(r);
            let render_started = Instant::now();
            let rendered = r.render_to(image, &self.scene);
            let returned = Instant::now();
            let presented = rawinput::qpc_now();
            self.stats.d.render_us((returned - render_started).as_micros() as u64);
            crate::screenshot::after_frame(r);
            if let Ok(s) = &rendered {
                crate::hub::frame_rendered(s, r);
                self.stats.d.render_phases(s);
                self.stats.d.render_return(entered, after_acquire, returned, s);
            }
            let stamp = self.stats.pending_stamp.take();
            if let Some(moved) = self.stats.pending_motion.take()
                && rendered.as_ref().is_ok_and(|s| s.presented)
            {
                self.stats.d.motion.record_ms(self.qpc.ms_between(moved, presented));
            }
            if rendered.as_ref().is_ok_and(|s| s.presented) && let Some(stamp) = stamp {
                let d = self.qpc.ms_between(stamp, presented);
                self.stats.present_frames += 1;
                self.stats.present_delay_sum_ms += d;
                self.stats.present_delay_max_ms = self.stats.present_delay_max_ms.max(d);
                self.stats.d.present.record_ms(d);
            }
            if let Err(e) = rendered {
                crate::diag_warn!("render error: {e}");
                self.finish(PlayEnd::Closed);
            }
        }
        self.finish_player_entry(player);
        self.stats.d.frame_work(now.elapsed());
        if !self.first_music_noted
            && let Some(at) = self.pick_at
            && let Some(d) = self.audio.first_music_after(at)
        {
            self.first_music_noted = true;
            crate::say!("timing: first music sample {:.1} ms after the menu pick (written to the device buffer; the device plays it about {:.1} ms later)", d.as_secs_f64() * 1000.0, self.audio.stats().output_delay_ms);
        }
        if !self.first_frame_noted {
            self.first_frame_noted = true;
            // The startup affinity can be reset during graphics and MMCSS setup.
            #[cfg(windows)]
            crate::qos::apply_window_cpu();
            crate::hub::first_frame_done(); // a play without the menu (search words, `--osz`) ends the start-up laps here
            if let Some(at) = self.pick_at { crate::diag::load_stage("first_frame_ms", at.elapsed().as_secs_f64() * 1000.0); }
            match self.pick_at {
                Some(at) => crate::say!("timing: first gameplay frame {:.1} ms after the menu pick (at {:.0} ms of the run)", at.elapsed().as_secs_f64() * 1000.0, crate::hub::since_start_ms()),
                None => crate::say!("timing: first gameplay frame at {:.0} ms of the run", crate::hub::since_start_ms()),
            }
        }
    }

    /// Moves lazer's playfield and HUD to gameplay time `t` (built at the first call), in a window of `window` pixels.
    fn update_pieces(&mut self, t: f64, window: [f32; 2], player: crate::frame::PlayerTransform, entry_ms: Option<f64>, hud_ms: Option<f64>) {
        let fail_ms = self.fail_started.filter(|_| self.screen == PlayPhase::Fail).map(|s| s.elapsed().as_secs_f64() * 1000.0);
        if let Some(f) = self.lazer_field.as_mut() {
            let started = Instant::now();
            let (cursor, left, right) = crate::lazer_field::FieldView::input_of(&self.pf, t, &self.input);
            let break_time = self.pf.break_for_score(t, self.judge.score_completed());
            // lazer: ScalingMode.Gameplay places the playfield in the user's rectangle (the HUD stays on the window)
            let field_area = crate::scaling::field_area(window);
            f.update_for_player(self.judge.as_mut(), &crate::lazer_field::FieldView { map: &self.pf.map, mesh_id_base: self.pf.slider_id_base(), t, window: field_area.0, origin: field_area.1, cursor, left, right, in_break: break_time }, window, player, &self.replay_passes);
            f.set_cursor_visible(!self.resume_wait);
            f.set_fail_progress(fail_ms, t);
            self.stats.d.field_us(started.elapsed().as_micros() as u64);
        }
        if let Some(h) = self.lazer_hud.as_mut() {
            // lazer: Player.updateGameplayState (`LocalUserPlayingState.Playing`) and HoldForHUD (Control)
            // a watched replay is never `Playing` (lazer: ReplayPlayer keeps LocalUserPlayingState.NotPlaying)
            let playing = !self.args.auto && self.replay.is_none() && !self.paused && self.fail_at.is_none() && !self.pf.break_for_score(t, self.judge.score_completed());
            h.set_leaderboard_state(playing, self.ctrl);
            let view = crate::lazer_hud::PlayView { pf: &self.pf, t, input: &self.input, keys: &self.key_overlay, window, mods: &self.mods, rate: self.rate, auto: self.args.auto, hold: osu_lazer::hud::hold::HoldFrame { progress: self.pause_hold.progress_with(self.start.elapsed().as_secs_f64() * 1000.0, crate::settings::hold_delay()), pointer: (self.pointer != [0.0, 0.0]).then(|| osu_ui::v2(self.pointer[0], self.pointer[1])), always_show: crate::settings::show_hold_button(), hold_delay: crate::settings::hold_delay(), confirm: self.hold_confirm.take(), blocked: self.paused || self.screen == PlayPhase::Pause } };
            // The replay hit-error UR/MEAN counters (the legacy skin keeps the line drawn below).
            if h.skin() != osu_lazer::hud::HudSkin::Legacy {
                let values = (self.replay.is_some() && self.screen == PlayPhase::Play && crate::settings::replay_hit_error_readout()).then(|| self.replay_stats.hit_error_values(t, crate::replay_stats::READOUT_REFRESH_MS)).flatten();
                h.set_hit_error_readout(values);
            }
            let started = Instant::now();
            h.update_for_player(self.judge.as_mut(), &view, player, entry_ms, hud_ms);
            h.set_fail_progress(fail_ms);
            self.stats.d.hud_us(started.elapsed().as_micros() as u64);
        }
    }

    pub(crate) fn report(&self) {
        let s = &self.stats;
        let n = s.frames.saturating_sub(1).max(1) as f64;
        crate::say!("--- run summary ---");
        crate::say!("frames drawn: {}", s.frames);
        crate::say!(
            "frame time: average {:.3} ms ({:.0} fps), worst {:.3} ms",
            s.sum_frame.as_secs_f64() * 1000.0 / n,
            n / s.sum_frame.as_secs_f64().max(1e-9),
            s.worst_frame.as_secs_f64() * 1000.0
        );
        crate::say!("clock at exit: {:.1} ms (rate {:.2}x, lead-in start {:.0} ms)", self.clock.now_ms(), self.rate, self.lead_in);
        crate::say!(
            "clock went backwards: {} ({} times outside seeks, worst step {:.3} ms{})",
            if s.backwards > 0 { "yes" } else { "no" },
            s.backwards,
            s.worst_back_ms,
            s.first_back_at.map_or(String::new(), |t| format!(", first at clock {t:.1} ms"))
        );
        if let Some(p) = &self.sounds {
            let st = &p.stats;
            let kinds: Vec<String> = crate::sounds::CueKind::all().iter().filter(|k| st.shots[k.index()] > 0).map(|k| format!("{} {}", k.name(), st.shots[k.index()])).collect();
            crate::say!(
                "hit sounds: {} one-shots played ({}), {} silent or missing, {} dropped by the engine; loops started {}, refused {}",
                st.total_shots(),
                kinds.join(", "),
                st.silent,
                st.dropped,
                st.loops_started,
                st.loops_refused
            );
        }
        match &self.raw {
            Some(r) => crate::say!(
                "input: raw input thread; {} button events judged {}, stamp to judge: average {:.3} ms, worst {:.3} ms; {} events dropped",
                s.raw_buttons,
                if self.args.lazer_input_timing { "on the gameplay clock" } else { "at their own stamps" },
                s.raw_delay_sum_ms / s.raw_buttons.max(1) as f64,
                s.raw_delay_max_ms,
                r.dropped().saturating_sub(self.raw_dropped_base)
            ),
            None => crate::say!("input: stamped by winit when the window handled it (no raw input)"),
        }
        if s.present_frames > 0 {
            crate::say!(
                "input to screen: {} frames with a button, raw stamp to the return of the present call: average {:.3} ms, worst {:.3} ms (scan-out comes after this; it is not measured here)",
                s.present_frames,
                s.present_delay_sum_ms / s.present_frames as f64,
                s.present_delay_max_ms
            );
        }
        print_audio_output(&self.audio, "audio output");
        let a = self.audio.stats();
        crate::latency_view::print_summary(&a, &self.audio.hit_latency(), s.audio_reopens);
        crate::say!(
            "practice: {} loop jumps, {} section attempts, {} pitch mode switches, failed {}",
            s.loop_jumps,
            self.section.attempts,
            s.pitch_switches,
            self.fail_at.map_or("no".to_string(), |t| format!("at {:.1} s", t / 1000.0))
        );
        crate::say!(
            "exit reason: {}",
            match self.end {
                PlayEnd::ExitAfter => "--exit-after",
                PlayEnd::Finished => "map finished, back to the menu",
                PlayEnd::Esc if self.from_menu => "Esc, back to the menu",
                PlayEnd::Esc => "Esc",
                PlayEnd::Retry => "retry, through the player loader",
                PlayEnd::QuickRetry => "quick retry, through the player loader",
                PlayEnd::Results => "map finished, results screen",
                PlayEnd::Closed => "window closed",
            }
        );
    }
}

impl App {
    /// This play so far as a diagnostics record (see [`crate::diag`]): the map, the settings it ran with, the frame
    /// and input numbers, the audio device's counters and how it ended. Built at pause, results and the end.
    fn diag_record(&self, outcome: &str) -> serde_json::Value {
        use serde_json::json;
        let a = self.audio.stats();
        let (waits, wait_ms) = crate::diag::gate_waits();
        let mut m = self.stats.d.to_json();
        m.insert("outcome".into(), json!(outcome));
        m.insert("map".into(), json!({ "title": self.title, "difficulty": self.diff_name, "set_id": self.set_id, "md5": self.md5 }));
        m.insert("mods".into(), json!(self.args.extras.play_codes(&self.mods).join("+")));
        m.insert("rate".into(), json!(self.rate));
        m.insert("start_rate".into(), json!(self.start_rate));
        m.insert("scorable".into(), json!(self.scorable));
        m.insert("watch_mode".into(), json!(self.replay.is_some()));
        m.insert("scenario".into(), json!({
            "auto": self.args.auto, "mute": self.args.mute, "start_at_ms": self.args.start_at,
            "exit_after_s": self.args.exit_after, "loop_ms": self.args.loop_points, "loop_lead_in_ms": self.args.loop_lead_in,
        }));
        m.insert("skin".into(), json!({ "name": self.stats.d.skin_name, "load_ms": self.stats.d.skin_load_ms }));
        m.insert("load".into(), crate::diag::load_stages());
        m.insert("raw_input".into(), json!(self.raw.is_some()));
        m.insert("music_gate_waits".into(), json!({ "count": waits.saturating_sub(self.stats.d.gate_base.0), "total_ms": ((wait_ms - self.stats.d.gate_base.1) * 1000.0).round() / 1000.0 }));
        m.insert("audio".into(), crate::latency_view::audio_json(&a, self.stats.audio_reopens, self.sounds.as_ref().map(|p| p.stats.dropped)));
        m.insert("audio_latency".into(), crate::latency_view::to_json(&self.audio.hit_latency(), &self.audio.hit_latency_buckets(), &a));
        if let Some(r) = &self.result {
            m.insert("result".into(), json!({ "accuracy": r.accuracy, "score": r.total_score, "max_combo": r.max_combo, "miss": r.miss }));
        }
        serde_json::Value::Object(m)
    }

    /// The play is over: its record joins the run and the run file is written (the window is back on the menu or
    /// closing, so no frame is waiting for the disk).
    pub(crate) fn record_diag(&mut self) {
        let outcome = if self.fail_at.is_some() {
            "failed"
        } else if self.result_shown {
            "completed"
        } else {
            "quit"
        };
        let rec = self.diag_record(outcome);
        crate::diag::end_play(rec);
        crate::diag::flush();
    }

    /// An export is allowed now: the play is paused, failed, showing its results or over, never mid-frame gameplay
    /// (writing the file would be a hitch).
    pub(crate) fn can_export(&self) -> bool {
        self.paused || self.screen != PlayPhase::Play || self.over
    }

    /// Uploads the map's picture once its decode thread is done. The picture is always decoded (the intro shows it even
    /// at 100 % dim), off the frame path.
    fn upload_background(&mut self, host: &mut Renderer) {
        let Some(rx) = self.background_rx.as_ref() else { return };
        let px = match rx.try_recv() {
            Ok(px) => px,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(_) => None,
        };
        self.background_rx = None;
        if let Some(px) = px {
            if crate::lazer_select::wanted() {
                self.pf.background = crate::lazer_select::PlayBackground::upload(host, &px, [1280, 720], 0.0);
            }
            self.background = self.background_slot.filter(|s| host.update_image(s.id, &px, 1280, 720));
            crate::hub::set_background(self.background);
        }
    }

    // lazer: Player.cs Player.Restart, HotkeyRetryOverlay.Action and Player.onFail
    // Pure goes back through the suspended loader, including its sound and black layer.
    // The practice client keeps its instant in-place restart and the current section.
    fn quick_retry(&mut self) -> bool {
        if crate::edition::pure() && self.lazer_results() {
            crate::track_fx::set_hold_progress(None);
            self.finish(PlayEnd::QuickRetry);
            true
        } else {
            self.restart(true);
            false
        }
    }

    /// The play is over for this reason; whoever owns the window takes it from here.
    fn finish(&mut self, end: PlayEnd) {
        self.flush_frame_mouse();
        self.end = end;
        self.over = true;
    }

    // lazer: Player.cs Player.checkScoreCompleted / Player.progressToResults
    // The scheduler starts on the host frame of the last judgement. Playback rate, a late
    // miss and a stopped audio clock cannot move that deadline. A seek cancels it.
    fn lazer_results_due(&mut self, now: Instant, delay_ms: f64) -> bool {
        if !self.play || self.result_shown || self.fail_at.is_some() {
            return false;
        }
        if self.score_completed_at.is_none() && self.judge.score_completed() {
            self.score_completed_at = Some(now);
        }
        self.score_completed_at.is_some_and(|at| now.saturating_duration_since(at).as_secs_f64() * 1000.0 >= delay_ms)
    }

    /// Plays started from the lazer menu use its results screen.
    fn lazer_results(&self) -> bool {
        self.from_menu && self.play && crate::lazer_select::wanted()
    }

    // lazer: GameplayClockContainer.cs GameplayClockContainer.Start (SchedulerAfterChildren)
    pub(crate) fn finish_player_entry(&mut self, player: crate::frame::PlayerTransform) {
        if self.practice_entry.ready(player) && !self.over {
            self.drain_input();
            self.feeder.hold_through(&self.input);
            self.practice_entry.holding = false;
            if !self.paused && !self.gate.waiting() {
                self.audio.play();
            }
        }
    }

    pub(crate) fn retain_loader(&mut self, loader: Option<(crate::lazer_flow::LoaderRun, f64)>, retries: u32) {
        self.stats.d.restarts = retries;
        if let Some((run, at)) = &loader {
            self.pf.break_dim = run.player_dim(*at);
        }
        self.outgoing_loader = loader;
    }

    /// The menu reuses the player's decoded song, including the preview point for its next loop.
    pub(crate) fn preview_restart(&self) -> Option<f64> {
        if !self.lazer_results() || self.pending_music.is_some() {
            return None;
        }
        Some(crate::menu_screen::preview_time(&self.osu_bytes).unwrap_or(self.pf.end_ms() * 0.4).max(0.0))
    }

    pub(crate) fn overlay_pointer(&self) -> Option<[f32; 2]> {
        self.exits_with_overlay().then_some(self.pointer)
    }

    pub(crate) fn exits_with_overlay(&self) -> bool {
        self.lazer_results() && matches!(self.end, PlayEnd::Esc | PlayEnd::Retry)
            && matches!(self.screen, PlayPhase::Pause | PlayPhase::Fail) && self.lazer_play.is_some()
    }

    // lazer: Player.cs Player.fadeOut. The beatmap background survives the screen change.
    pub(crate) fn background_level_at(&self, now: Instant) -> f32 {
        let elapsed = now.saturating_duration_since(self.start).as_secs_f64() * 1000.0;
        if self.pf.cinema { 1.0 } else { self.pf.break_dim.content_at(elapsed) }
    }

    pub(crate) fn take_outgoing_player(&mut self) -> crate::frame::OutgoingPlayer {
        let since = Instant::now();
        let cinema = self.pf.cinema;
        let background_level = self.background_level_at(since);
        let background_blur = if cinema { 0.0 } else { self.pf.background.as_ref().map_or(0.0, |bg| bg.current_blur()) };
        let menus = if self.exits_with_overlay() {
            stop_overlay_loops(&self.audio, self.lazer_play.as_mut());
            self.lazer_play.take()
        } else {
            None
        };
        crate::frame::OutgoingPlayer {
            field: self.lazer_field.take(), hud: self.lazer_hud.take(), menus, since, background_level, background_blur, cinema, fast: crate::settings::fast_mode(),
        }
    }

    /// The score of a play that ended with [`PlayEnd::Results`], for lazer's results screen.
    pub(crate) fn take_results(&mut self) -> Option<crate::lazer_flow::ResultsHandoff> {
        self.results_handoff.take()
    }

    // lazer: SubmittingPlayer.cs SubmittingPlayer.OnExiting also publishes a partial play.
    // BeatmapOffsetControl.scoreChanged ignores replays, Autoplay and mods with no timed inputs.
    pub(crate) fn unfinished_attempt(&self) -> Option<(&str, Vec<osu_lazer::results::data::HitEvent>)> {
        if !self.lazer_results() || !self.scorable || self.args.auto || self.replay.is_some() || self.mods.assist.relax {
            return None;
        }
        let snapshot = self.judge.snapshot()?;
        Some((&self.md5, snapshot.hit_events.iter().map(Into::into).collect()))
    }

    /// Whether the loader's beatmap toggles (`BeatmapSkins`, `BeatmapColours`, `BeatmapHitsounds`) differ from the
    /// ones this prepared play was made with.
    // lazer: Player.load binds OsuSetting.BeatmapSkins / BeatmapColours / BeatmapHitsounds to the
    // `BeatmapSkinProvidingContainer` (`config.BindWith`), so a toggle on the loader reaches the play live; ours is
    // made once at `Prepare`, so the window owner makes it again at `Start` when this says they moved.
    pub(crate) fn loader_toggles_changed(&self) -> bool {
        let own = crate::settings::current();
        let hitsounds = AudioSettings::load().with_overrides(own.positional, own.beatmap_hitsounds, own.first_combo_break).beatmap_hitsounds;
        beatmap_toggles_differ((self.built_skins, self.built_colours, self.built_hitsounds), (crate::settings::beatmap_skins(), crate::settings::beatmap_colours(), hitsounds))
    }

    /// The beatmap offset the loader's slider chose (ms): applied to this play and kept for the map.
    pub(crate) fn set_beatmap_offset(&mut self, ms: f64) {
        let ms = (ms * 10.0).round() / 10.0;
        self.offsets.beatmap_ms = ms;
        self.offset_store.set_deferred(&self.md5, ms);
    }

    /// A prepared play that never started (the loader was left by Back): its sounds and input thread go back to the kit.
    pub(crate) fn abandon(&mut self, kit: &mut Kit) {
        kit.background_stale = self.pf.background.take();
        if let Some(p) = self.sounds.as_mut() {
            p.stop_all(&self.audio);
        }
        stop_overlay_loops(&self.audio, self.lazer_play.as_mut());
        // A loader-prepared play that never installed its music never touched the engine's music: what is
        // playing is the menu preview, which Back hands straight back to song select (lazer: `ContentOut`
        // only reopens the loader's filters). An installed play pauses as before.
        if self.pending_music.is_none() {
            self.audio.pause();
        }
        self.release(kit);
    }

    /// [`App::abandon`] for a play replaced by one prepared after it (the loader's toggles changed): the map samples
    /// stay loaded, because the replacement's were loaded after them and `end_play` unloads everything past the skin's. The map's picture
    /// goes on to the replacement.
    pub(crate) fn abandon_keeping_samples(&mut self, kit: &mut Kit, replacement: &mut App) {
        (replacement.pf.background, replacement.background_rx) = (self.pf.background.take(), self.background_rx.take());
        if let Some(p) = self.sounds.as_mut() {
            p.stop_all(&self.audio);
        }
        stop_overlay_loops(&self.audio, self.lazer_play.as_mut());
        self.sounds = None;
        if let Some(r) = self.raw.take() {
            r.set_window(0);
            kit.raw = Some(r);
        }
    }

    /// How the play ended, once it has.
    pub(crate) fn over(&self) -> Option<PlayEnd> {
        self.over.then_some(self.end)
    }

    /// The error that stopped the play at its start, if there was one.
    pub(crate) fn take_failure(&mut self) -> Option<String> {
        self.failed.take()
    }

    /// Puts the loader-decoded music into the engine with everything `new_play` deferred for it: the exclusive
    /// switch, a fresh engine's state, the play's rate and pitch mode, and the first seek. The preview track
    /// was already stopped by the menu (`PlayerLoader.OnSuspending` stops it before its filters come off).
    // lazer: PlayerLoader.cs OnSuspending (Track.Stop, filters removed) as the prepared Player takes over.
    fn install_pending_music(&mut self, pending: PendingMusic) -> Result<(), String> {
        if pending.switch_exclusive {
            let t = Instant::now();
            match self.audio.set_exclusive(true) {
                Ok(_) => crate::say!("audio: exclusive for the play ({:.0} ms to switch)", t.elapsed().as_secs_f64() * 1000.0),
                Err(e) => crate::session::post_notice(crate::session::exclusive_refused_notice(&e.to_string())),
            }
        }
        crate::session::reset_engine(&self.audio, &self.settings);
        self.audio.reset_hit_latency();
        self.audio.install_music(pending.music).map_err(|e| format!("the map's audio cannot be played: {e}"))?;
        self.audio.set_rate(pending.rate);
        self.pitch_kept = match self.audio.set_speed_mode(pending.mode) {
            Ok(()) => pending.mode == SpeedMode::PreservePitch,
            Err(e) => {
                crate::diag_warn!("osu-app: the music pitch mode {:?} was not set: {e}", pending.mode);
                self.audio.speed_mode() == SpeedMode::PreservePitch
            }
        };
        let delta = offsets::tempo_offset_ms(pending.rate, self.pitch_kept) - offsets::tempo_offset_ms(pending.rate, pending.mode == SpeedMode::PreservePitch);
        self.offsets.fixed_ms += delta;
        self.audio.seek(pending.audio_first - delta * pending.rate);
        self.clock = self.audio.clock();
        Ok(())
    }

    /// Takes over the window and its renderer and starts the play. The pictures in `kit` are used if they are there
    /// and uploaded (into `kit`) if not. Fails when the skin cannot be drawn. (Tests attach
    /// without a window.)
    pub(crate) fn attach(&mut self, window: impl Into<Option<Arc<Window>>>, mut host: Renderer, kit: &mut Kit) -> Result<(), String> {
        let (window, assets_started) = (window.into(), Instant::now());
        self.install_sounds(kit, true);
        self.assets = kit.assets.take().unwrap_or_default();
        let attach_res: Result<(), String> = (|| {
            let r = &mut host;
            // Under lazer's screens the stable pause, fail and results art is never drawn (see `lazer_menus` in the frame):
            // its pictures (a 64 MB image page and the skin's art) are not loaded then.
            self.ui = kit.ui.take().or_else(|| (!self.lazer_results()).then(|| crate::play_ui::load_for_play(r, crate::settings::presentation() == crate::settings::Presentation::Stable)));
            // Entering gameplay: a fully loaded set (the menu's, taken above) leaves the GPU for the play's
            // length — just the pause art comes straight back; the results art pumps back before results open.
            if let Some(ui) = self.ui.as_mut()
                && ui.results_loaded
            {
                ui.free_pictures(r);
                ui.restore_pause_pictures(r);
            }
            // Entering gameplay: the menu's decoded skin-art pixels are uploaded (or unused under lazer) and
            // go now; a later screen re-decodes lazily. (`LazerHud::begin_play` does the same on its path.)
            crate::ui_assets::clear_skin_art_cache();
            self.decode_background();
            // Only the stable play or results painter needs an atlas sprite.
            if self.background_rx.is_some() && !self.lazer_results() {
                if kit.play_bg.is_none() {
                    kit.play_bg = r.reserve_image(1280, 720).map(|id| osu_menu::Img { id, size: [1280.0, 720.0] });
                }
                self.background_slot = kit.play_bg;
            }
            self.begin_background(r);
            // A map with its own skin gets its own chain (the map's pictures before the user's, `BeatmapSkinProvidingContainer`): the pictures
            // are loaded for that map and dropped with the next play. Only the parts the legacy painter draws in this play are uploaded.
            let scope = crate::legacy::LoadScope::for_play(crate::settings::presentation(), self.args.skin.as_deref(), true);
            let skin_want = crate::legacy::skin_key(self.args.skin.as_deref(), self.map_skin.as_deref());
            kit.finish_skin_ahead(r, skin_want.as_deref(), scope);
            if !crate::legacy::skin_reusable(kit.skin_for.as_deref(), skin_want.as_deref(), kit.skin.as_ref().and_then(Option::as_ref), scope) {
                kit.discard_skin();
            }
            kit.free_stale_skins(r);
            if kit.skin.is_none() {
                kit.skin_for = skin_want;
                // One opened skin for this play: the legacy load below, lazer's HUD and playfield and a
                // widen all read it, each dropping its decodes after uploading (and a retry reuses the kept copy).
                let skin_started = Instant::now();
                let opened = match kit.skin_opened_for(self.args.skin.as_deref(), self.map_skin.as_deref()) {
                    Ok(opened) => opened,
                    Err(e) => {
                        crate::diag_warn!("osu-app: {e}");
                        self.skin_failed = true;
                        return Err(e);
                    }
                };
                match opened {
                    Some(opened) => match crate::legacy::load_opened(r, &opened, scope) {
                        Ok(crate::legacy::Selection::Legacy(mut l)) => {
                            l.load_ms = skin_started.elapsed().as_secs_f64() * 1000.0;
                            crate::say!("skin: {} ({} pictures uploaded, loaded in {:.0} ms)", l.name, l.uploaded, l.load_ms);
                            crate::diag::info("skin_load", format!("{} loaded in {:.0} ms", l.name, l.load_ms));
                            self.stats.d.skin_load_ms = Some(l.load_ms);
                            kit.skin = Some(Some(*l));
                        }
                        Ok(crate::legacy::Selection::Argon) => {
                            crate::say!("skin: Argon");
                            self.stats.d.skin_load_ms = Some(0.0);
                            kit.skin = Some(None);
                        }
                        Err(e) => {
                            crate::diag_warn!("osu-app: {e}");
                            self.skin_failed = true;
                            kit.skin_opened = None;
                            return Err(e);
                        }
                    },
                    None => {
                        crate::say!("skin: Argon");
                        self.stats.d.skin_load_ms = Some(0.0);
                        kit.skin = Some(None);
                    }
                }
            }
            self.legacy = kit.skin.as_mut().and_then(Option::take);
            // The opened skin of this play: lazer's HUD and playfield read it below, and a widen reloads from it. A cached
            // skin whose files are no longer a skin (lazer switched to a built-in one) plays as Argon, as a fresh load would.
            let opened_for_play = if self.legacy.is_some() {
                match kit.skin_opened_for(self.args.skin.as_deref(), self.map_skin.as_deref()) {
                    Ok(Some(opened)) => Some(opened),
                    Ok(None) => {
                        if let Some(l) = self.legacy.take() { l.free(r); }
                        crate::say!("skin: Argon");
                        None
                    }
                    Err(e) => {
                        crate::diag_warn!("osu-app: {e}");
                        None
                    }
                }
            } else {
                None
            };
            self.stats.d.skin_name = Some(self.legacy.as_ref().map_or_else(|| "argon".to_string(), |l| l.name.clone()));
            // The skin is cached across plays: the player's settings, not the skin file's or an earlier play's, rule these.
            self.configure_cursor(&crate::settings::current());
            let argon_started = Instant::now();
            if self.warmed_for.take().is_some_and(|w| w == (crate::settings::current(), r.size())) {
                (self.lazer_hud, self.lazer_field) = (kit.lazer_hud.take(), kit.lazer_field.take());
            } else {
                self.replay_ahead = None;
                self.attach_pieces(kit, r, opened_for_play.as_ref());
            }
            crate::legacy::widen(r, &mut self.legacy, crate::legacy::LoadScope { field: self.lazer_field.is_none(), hud: self.lazer_hud.is_none() }, opened_for_play.as_ref());
            // The play's three readers are done: let the decoded pictures go before the rest of the
            // attach uploads (the legacy, HUD and playfield caches keep what they uploaded, so a plain
            // retry opens nothing again).
            drop(opened_for_play);
            kit.skin_opened = None;
            crate::legacy::release_other_skins(self.args.skin.as_deref());
            if let Some(mut text) = kit.text_upload.take() && !self.assets.text_loaded() {
                loop {
                    match text.step(r) {
                        Some(true) => {}
                        Some(false) => {
                            self.assets.set_text(Some(text));
                            break;
                        }
                        None => {
                            self.assets.set_text(None);
                            break;
                        }
                    }
                }
            }
            self.assets.ensure(
                r,
                self.legacy.is_none() && self.lazer_field.is_none(),
                self.legacy.is_none() && self.lazer_hud.is_none(),
                self.args.extras.blinds,
            );
            self.attach_legacy_mods();
            let assets_ms = argon_started.elapsed().as_secs_f64() * 1000.0;
            crate::say!("startup: play attach: pictures of the play {assets_ms:.1} ms, whole attach {:.1} ms", assets_started.elapsed().as_secs_f64() * 1000.0);
            crate::diag::load_stage("attach_ms", assets_started.elapsed().as_secs_f64() * 1000.0);
            // The play's own colour behind everything (100 % dim: black), so the frame needs no full-screen quad.
            r.set_clear_color(BLACK);
            let settle_started = Instant::now();
            r.settle();
            osu_lazer::lang::rest_font_pages();
            crate::say!("startup: play attach: settled the renderer in {:.1} ms", settle_started.elapsed().as_secs_f64() * 1000.0);
            Ok(())
        })();
        if let Err(e) = attach_res {
            // The owner takes the window and renderer back with `detach` and shows the menu again.
            self.renderer = Some(host);
            self.window = window;
            return Err(e);
        }
        if let Some(l) = &self.legacy {
            self.pf.recolour(l);
        }
        if self.hides_cursor() && let Some(window) = &window {
            // The system cursor is replaced by the game's own.
            window.set_cursor_visible(false);
        }
        if let (Some(raw), Some(id)) = (self.raw.as_ref(), window.as_ref().and_then(|w| rawinput::window_id(w))) {
            raw.set_window(id);
        }
        self.renderer = Some(host);
        self.window = window;
        self.init_consistency();
        self.poll_prewarm();
        self.practice_entry.attach(self.lazer_results(), crate::settings::fast_mode());
        // The loader is gone (the menu stopped the preview track as it suspended): the play's own music,
        // decoded beside it, takes the engine now.
        if let Some(pending) = self.pending_music.take()
            && let Err(e) = self.install_pending_music(pending)
        {
            // The window and renderer are already in `self`: the owner takes them back with `detach`, as for
            // a skin that cannot be drawn above.
            return Err(e);
        }
        if !self.practice_entry.holding && !self.gate.waiting() {
            self.audio.play();
        }
        let now = Instant::now();
        self.start = now;
        self.last_frame = now;
        self.next_frame = now;
        self.stats.d.begin();
        Ok(())
    }

    /// lazer's HUD and playfield for this play, with nothing built yet.
    fn attach_pieces(&mut self, kit: &mut Kit, r: &mut Renderer, opened: Option<&crate::legacy::OpenedSkin>) {
        r.prewarm_new_ui_images(|r| {
            self.attach_lazer_hud(kit, r, opened);
            self.attach_lazer_field(kit, r, opened);
            self.bind_replay_source();
        });
    }

    /// Presentation=Lazer: this play draws lazer's HUD (the layout of the Argon or Triangles skin, or `LegacySkin`'s for a file skin).
    /// Its fonts and textures are loaded on the first such play of the run and kept in `kit`; each play builds only its node tree.
    fn attach_lazer_hud(&mut self, kit: &mut Kit, r: &mut osu_render::Renderer, opened: Option<&crate::legacy::OpenedSkin>) {
        self.lazer_hud = None;
        let Some(skin) = crate::lazer_hud::choose(crate::settings::presentation(), self.legacy.is_some(), self.args.skin.as_deref()) else { return };
        kit.load_lazer_hud();
        let Some(mut hud) = kit.lazer_hud.take() else { return };
        if skin == osu_lazer::hud::HudSkin::Legacy {
            let name = self.legacy.as_ref().map_or("", |l| l.name.as_str());
            if let Err(e) = hud.load_file_skin(opened, name) {
                crate::diag_warn!("osu-app: lazer's HUD for the skin {name} is not available ({e}); the legacy HUD is drawn");
                kit.lazer_hud = Some(hud);
                return;
            }
        } else {
            // the cached HUD still holds the last file skin's pictures; this play does not use them
            hud.clear_file_skin();
        }
        hud.begin_play(skin);
        if self.replay.is_none() && !self.args.auto {
            hud.compare_local_scores(&self.md5);
        }
        hud.set_map_bytes(Arc::clone(&self.osu_bytes));
        // osu-rs practice tool: the watched replay's timeline marks are handed over below, once
        // the holder's one analysis lands (never analysed here, never per frame).
        r.prewarm_ui_images(hud.prewarm_images());
        kit.hud_uploaded = hud.prewarm_images().len();
        self.lazer_hud = Some(hud);
    }

    /// The light and visibility mods for a play that lazer's playfield does not draw (a file skin, Presentation Stable, or lazer's
    /// playfield not available): the Flashlight goes over the legacy painter, and Traceable hides the circle pieces the painter draws.
    fn attach_legacy_mods(&mut self) {
        self.pf.flashlight = None;
        self.pf.traceable = false;
        self.pf.cinema = self.args.extras.cinema;
        if self.lazer_field.is_some() {
            return;
        }
        if let Some(settings) = self.args.extras.flashlight {
            self.pf.flashlight = Some(crate::legacy_flashlight::LegacyFlashlight::new(settings));
        }
        self.pf.traceable = self.args.extras.traceable;
    }

    /// Presentation=Lazer with the Argon or Triangles skin: this play draws lazer's playfield. Its fonts and textures are loaded on
    /// the first such play of the run and kept in `kit`; each play builds only its playfield.
    fn attach_lazer_field(&mut self, kit: &mut Kit, r: &mut osu_render::Renderer, opened: Option<&crate::legacy::OpenedSkin>) {
        self.lazer_field = None;
        if !crate::lazer_field::choose(crate::settings::presentation(), self.legacy.is_some(), self.args.skin.as_deref()) {
            return;
        }
        kit.load_lazer_field();
        let Some(mut field) = kit.lazer_field.take() else { return };
        if let Some(l) = &self.legacy
            && let Err(e) = field.load_file_skin(opened, &l.name)
        {
            crate::diag_warn!("osu-app: lazer's playfield for the skin {} is not available ({e}); the legacy painter draws", l.name);
            kit.lazer_field = Some(field);
            return;
        }
        if self.legacy.is_none() {
            field.clear_file_skin();
        }
        let kind =crate::lazer_field::skin_kind(self.args.skin.as_deref(), self.legacy.is_some());
        field.set_skin(kind);
        field.set_classic_combo_colours(self.map_skin.as_deref().and_then(|m| m.classic_combo_colours()));
        field.set_sample_lengths(self.sounds.as_ref().map(|s| Arc::new(s.sample_lengths(&self.audio, &self.pf.map))));
        field.set_mods(self.pf.map.mods.hidden, self.args.extras);
        r.prewarm_ui_images(field.prewarm_images());
        kit.field_uploaded = field.prewarm_images().len();
        self.lazer_field = Some(field);
    }

    /// Gives the window and renderer back (the play has ended) and puts what was uploaded into `kit`.
    pub(crate) fn detach(&mut self, kit: &mut Kit, outgoing: Option<&crate::frame::OutgoingPlayer>) -> Option<(Arc<Window>, Renderer)> {
        // first, so that no way out of a play (a failed attach too) leaves the fonts resting
        osu_render::restore_font_pages();
        self.audio.close_music_file(); // the song goes on in the menu, where its folder may be deleted
        kit.assets = Some(std::mem::take(&mut self.assets));
        if let Some(mut h) = self.lazer_hud.take() {
            h.end_play();
            kit.lazer_hud = Some(h);
        }
        if let Some(mut f) = self.lazer_field.take() {
            f.end_play();
            kit.lazer_field = Some(f);
        }
        kit.ui = self.ui.take();
        if !self.skin_failed {
            // Tagged with the setting it was loaded for: `attach` drops it if the setting changed meanwhile.
            kit.skin = Some(self.legacy.take());
        }
        // The music and the loops stop, the pause menu's too; the engine goes on for the menu (nothing is closed).
        if let Some(p) = self.sounds.as_mut() {
            p.stop_all(&self.audio);
        }
        stop_overlay_loops(&self.audio, self.lazer_play.as_mut());
        self.audio.pause();
        let (w, mut host) = (self.window.take()?, self.renderer.take()?);
        if let Some(background) = self.pf.background.take() {
            background.release(&mut host);
        }
        // A suspended field still draws cached slider bodies until the fade completes.
        // MenuApp::take_finished_player releases those meshes with the outgoing field.
        if outgoing.is_none() {
            host.clear_slider_meshes();
        }
        host.set_clear_color(crate::game::MENU_BACKGROUND);
        w.set_cursor_visible(true);
        // The play's decodes and uploads above are freed; return their heap pages before the menu draws again.
        trim_heap();
        Some((w, host))
    }

    /// After the play's report: its map's hit sounds are unloaded from the engine (the skin's stay) and the raw input
    /// thread goes back to `kit`, pointed at no window.
    pub(crate) fn release(&mut self, kit: &mut Kit) {
        self.sounds = None;
        kit.samples.end_play(&self.audio);
        if let Some(r) = self.raw.take() {
            r.set_window(0);
            kit.raw = Some(r);
        }
    }

    /// Adds the slider meshes the workers have finished (see [`crate::prewarm`]); sizes the renderer's mesh budget for
    /// the map first.
    fn poll_prewarm(&mut self) {
        let (Some(pw), Some(r)) = (self.prewarm.as_mut(), self.renderer.as_mut()) else { return };
        if pw.poll_host(r) {
            self.prewarm = None;
        }
    }

    pub(crate) fn window_event(&mut self, event: WindowEvent) {
        // Anything the input thread stamped before this event is judged first, so a seek, pause or focus change
        // below never gets in front of a press that came earlier.
        self.drain_input();
        match event {
            // During a play the close still ends the program at once (as before). Lazer's AttemptExit instead
            // walks back to the main menu and confirms there (`PerformFromMenuRunner` + `MainMenu.OnExiting`);
            // that needs the window owner's play-ended handling, a proposal in the report.
            WindowEvent::CloseRequested => self.finish(PlayEnd::Closed),
            WindowEvent::Resized(s) => {
                crate::diag::window_resized(s.width, s.height);
                if let Some(r) = self.renderer.as_mut() {
                    r.resize(s.width, s.height);
                }
                // An actual geometry change (Alt+Enter, fullscreen to a smaller window) rebases the virtual
                // cursor onto the drawn cursor at the new geometry at once, before any stationary tap can
                // judge at the stale pre-resize place or at the hidden physical cursor's sample.
                let bounds = self.sens_bounds().or(Some([s.width as f32, s.height as f32]));
                if self.raw_mode_active() {
                    crate::scaling::update((s.width, s.height));
                }
                self.sens_rebase_for_resize(bounds);
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.sens.os.note([position.x as f32, position.y as f32]);
                // While relative mode owns the play (or the resume overlay), the raw drain sets `pointer` to
                // the virtual cursor, so window-space hit-tests judge where the cursor is drawn; winit's OS
                // position would only diverge from it. Everywhere else — high precision off, the menus, the
                // pause and settings overlays, a replay, the winit fallback — the OS pointer stands, as before.
                if !(self.sens.relative && (self.screen == PlayPhase::Play || self.resume_wait)) {
                    self.pointer = [position.x as f32, position.y as f32];
                }
                if let Some(m) = self.replay_menus.as_mut() {
                    m.mouse_move(position.x as f32, position.y as f32);
                }
                if self.screen != PlayPhase::Play && !self.resume_wait {
                    self.sel = None;
                    if self.lazer_overlay_up()
                        && let Some(m) = self.lazer_play.as_mut()
                    {
                        m.mouse_move(position.x as f32, position.y as f32);
                    }
                    return;
                }
                self.os_cursor_after_exit([position.x as f32, position.y as f32]);
                // Winit owns the mouse moves while high precision mouse is off (whether or not the raw thread
                // runs for the keyboard stamps), and when there is no raw thread at all.
                if !self.sens.relative
                    && let Some(r) = self.renderer.as_ref()
                    && self.play
                    && self.replay.is_none()
                {
                    let cursor = r.screen_to_playfield([position.x as f32, position.y as f32]);
                    self.winit_event(InputKind::Move { cursor });
                }
            }
            // framework: `CursorInWindow` going false clears hover in every tree the window feeds (the replay
            // overlay's always, the play menus' while an overlay is up, as their CursorMoved arms above)
            WindowEvent::CursorLeft { .. } => {
                if let Some(m) = self.replay_menus.as_mut() {
                    m.mouse_leave();
                }
                if self.screen != PlayPhase::Play
                    && !self.resume_wait
                    && self.lazer_overlay_up()
                    && let Some(m) = self.lazer_play.as_mut()
                {
                    m.mouse_leave();
                }
            }
            // lazer: Screens/Play/GameplayScrollWheelHandling. While the gameplay clock is paused the wheel adjusts the volume; while it runs it
            // does too, unless `MouseDisableWheel` is on (then the scroll is swallowed; Alt+scroll was taken by the global handler already).
            WindowEvent::MouseWheel { delta, .. } if matches!(self.screen, PlayPhase::Play | PlayPhase::Pause | PlayPhase::Fail) => {
                let (delta, precise) = crate::scroll_input::from_winit(&delta);
                let n = delta.y;
                let paused = self.paused || self.screen != PlayPhase::Play;
                if crate::scroll_input::gameplay_volume(n, paused, crate::settings::mouse_disable_wheel()) {
                    let window = self.renderer.as_ref().map_or([1280.0, 720.0], |r| {
                        let (w, h) = r.size();
                        [w as f32, h as f32]
                    });
                    crate::lazer_volume::adjust(osu_lazer::volume::VolumeAction::IncreaseVolume, n, precise, window);
                }
            }
            WindowEvent::Focused(false) => {
                // The play waits while another window has the focus; held keys cannot be released from here.
                // Clear the focus flag first, so the pause this opens never warps the host cursor (another
                // window owns the desktop pointer now).
                self.sens.focused = false;
                self.clear_early_redraw();
                self.forget_held_keys();
                // Timed, muted autoplay runs unattended. Window activation can briefly lose focus on startup.
                if self.args.auto && self.args.mute && self.args.exit_after.is_some() {
                    return;
                }
                if self.resume_wait {
                    // lazer: Player.Pause while IsResuming: CancelResume, then the PauseOverlay again
                    self.open_pause();
                } else if !self.paused && self.screen == PlayPhase::Play {
                    // lazer: Player.updatePauseOnFocusLostState: no pause during a break, and a pause the
                    // cooldown refuses is rescheduled until it can happen (see `tick_focus_pause`)
                    if self.in_break() || self.pause_cooldown_active() {
                        self.focus_pause_pending = true;
                    } else if self.lazer_overlays() {
                        // lazer: Player.OnDeactivated pauses and shows the PauseOverlay
                        self.open_pause();
                    } else {
                        self.toggle_pause();
                        self.notify("paused: the window lost the focus");
                    }
                }
            }
            WindowEvent::Focused(true) => {
                self.sens.focused = true;
                self.clear_early_redraw();
                self.focus_pause_pending = false;
            }
            WindowEvent::MouseInput { state, button, .. } => {
                // The raw thread owns the mouse buttons only while high precision mouse is in force; with it
                // off (or no raw thread) winit's buttons judge, at the raw thread's stamp when it has one.
                let down = state == ElementState::Pressed;
                self.sens.clicks.arrived = self.take_window_click(button, down);
                self.handle_winit_mouse_input(button, down, self.sens.relative);
                self.sens.clicks.arrived = None;
                self.drain_input(); // the keys that waited behind this click
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    self.key(code, event.state == ElementState::Pressed, event.repeat);
                }
            }
            WindowEvent::RedrawRequested => self.frame(),
            _ => {}
        }
    }

    /// The input thread has something: it is judged now, not at the next frame.
    pub(crate) fn user_event(&mut self) {
        self.drain_input();
    }
}

#[cfg(test)]
mod loader_atlas_tests;

// hook (options/overlay): what the options panel changes while a play is up.
impl App {
    /// Gives the play the settings the options panel changed: offset, all four volumes, the frame-rate cap,
    /// the cursor size and the high-precision mouse mode. (Exclusive audio and the skin start
    /// with the next play.) The mode syncs at once (`sync_raw_mode`); the sensitivity slider keeps following
    /// the retained setting as before (hidden greyed while high precision mouse is off).
    pub(crate) fn apply_settings(&mut self, s: &crate::settings::Settings) {
        self.sync_raw_mode();
        let fixed_ms = self.platform_offset_ms + s.offset_ms + offsets::tempo_offset_ms(self.rate, self.pitch_kept);
        if (fixed_ms - self.offsets.fixed_ms).abs() > 1e-6 {
            self.checks.valid = false;
        }
        self.offsets.fixed_ms = fixed_ms;
        if !self.args.mute {
            self.settings.update_volumes(s);
            crate::track_fx::set_volumes(&self.audio, &self.settings);
        }
        if let Some(r) = &mut self.renderer {
            r.set_present_mode(self.args.present_for(s.frame_limit));
        }
        self.flush_frame_mouse();
        self.mouse_buttons = !(self.args.no_mouse_buttons || s.disable_mouse_buttons);
        self.configure_cursor(s);
    }

    fn configure_cursor(&mut self, s: &crate::settings::Settings) {
        if let Some(l) = self.legacy.as_mut() {
            l.apply_play_settings(s, self.pf.map.difficulty.cs, &mut self.trail);
        } else {
            let mode = crate::cursor::TrailMode::Spaced { interval: crate::cursor::argon_interval(self.gameplay_cursor_scale()), avoid_near_cursor: false };
            self.trail.set_mode(mode, 300.0);
        }
    }

    /// lazer: OsuCursor.CalculateCursorScale for the play's map (`GameplayCursorSize`, `AutoCursorSize`).
    fn gameplay_cursor_scale(&self) -> f32 {
        let s = crate::settings::current();
        osu_lazer::playfield::Playfield::cursor_scale_for(s.cursor_size, s.auto_cursor_size, self.pf.map.difficulty.cs)
    }

    /// The map's picture (uploaded at the start of the play), for the background dim.
    pub(crate) fn background(&self) -> Option<osu_menu::Img> {
        self.background
    }

    pub(crate) fn draws_menu_cursor(&self) -> bool {
        if self.screen != PlayPhase::Play && !self.resume_wait && self.ui.as_ref().is_some_and(|ui| ui.tex.contains_key("cursor")) {
            return true;
        }
        match self.screen {
            PlayPhase::Play => self.replay_menus.as_ref().is_some_and(|m| m.draws_menu_cursor()),
            PlayPhase::Pause | PlayPhase::Fail if !self.resume_wait => self.lazer_play.as_ref().is_some_and(|m| m.draws_menu_cursor()),
            _ => false,
        }
    }

    /// Gameplay, click-to-resume and the lazer pause/fail menus supply their own cursors.
    pub(crate) fn want_cursor(&self) -> bool {
        !self.draws_menu_cursor() && (!self.hides_cursor() || (self.screen != PlayPhase::Play && !self.resume_wait))
    }

    /// Whether the play takes the place of the pointer. lazer: `DrawableRuleset.ProvidingUserCursor` is false once a replay is loaded
    /// (Auto is one too), so the player's own cursor stays usable while watching.
    /// In replay mode the menu cursor follows that pointer independently of the recorded playfield cursor.
    fn hides_cursor(&self) -> bool {
        self.play && self.replay.is_none() && !self.args.auto
    }
}

fn stop_overlay_loops(
    audio: &AudioEngine,
    menus: Option<&mut crate::lazer_play::PlayMenus>,
) {
    if let Some(menus) = menus {
        menus.stop_pause_loop(audio);
    }
}

/// Whether the results screen opens now. lazer: Player.checkScoreCompleted / the fail path: a failed play goes to the
/// fail screen only, it never completes (no results, no pass saved).
/// Whether R picks Retry on the pause and fail screens. Stable: yes. Lazer: no (`GameplayMenuOverlay.OnPressed` binds
/// only Back, Select and the previous/next arrows; retrying is the quick-retry key or the Retry button).
// lazer: GameplayMenuOverlay.OnPressed
fn overlay_retry_key(controls: crate::settings::Controls) -> bool {
    controls == crate::settings::Controls::Stable
}

/// What a key does on the results screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ResultsKey {
    Back,
    Retry,
    /// The quick-retry key went down: the hold begins.
    RetryHold,
}

/// Stable: Esc or Enter go back, R plays again. Lazer: Esc goes back (`GlobalAction.Back`), the quick-retry key plays
/// again, Enter (`GlobalAction.Select`) only toggles the statistics panel, and R is not bound.
// lazer: ResultsScreen.OnPressed (QuickExit, Select), HotkeyRetryOverlay (retry on the QuickRetry key)
// This is the stable-look results screen, which has no statistics panel (so Enter does nothing with the lazer keys); the quick-retry key
// starts the hold (`BeginConfirm`) and `tick_retry_hold` restarts when it is full. lazer's own results screen (Presentation=Lazer,
// `menu_screen.rs`) has the same hold and Enter toggling the statistics.
fn results_key(controls: crate::settings::Controls, code: KeyCode, quick_retry: KeyCode) -> Option<ResultsKey> {
    use crate::settings::Controls;
    match (controls, code) {
        (_, KeyCode::Escape) | (Controls::Stable, KeyCode::Enter) => Some(ResultsKey::Back),
        (Controls::Stable, KeyCode::KeyR) => Some(ResultsKey::Retry),
        (Controls::Lazer, c) if c == quick_retry => Some(ResultsKey::RetryHold),
        _ => None,
    }
}

/// The screen opens `RESULTS_OPEN_MS` (real time) after the last object, as stable's does; the fade to black before it
/// is `black_after_end` in `screens`.
#[cfg(test)]
fn results_due(play: bool, result_shown: bool, failed: bool, t: f64, end_ms: f64, rate: f64) -> bool {
    results_due_after(play, result_shown, failed, t, end_ms, rate, RESULTS_OPEN_MS)
}

/// [`results_due`] with the delay as a parameter (lazer's is shorter than stable's).
fn results_due_after(play: bool, result_shown: bool, failed: bool, t: f64, end_ms: f64, rate: f64, open_ms: f64) -> bool {
    play && !result_shown && !failed && since_end_ms(t, end_ms, rate) >= open_ms
}

/// Whether a play is scorable after an instant restart: the play must have been scorable at the start and still
/// run at the rate it started with (a practice speed change makes it practice, as `set_rate` does).
fn scorable_after_restart(base: bool, rate: f64, start_rate: f64) -> bool {
    base && rate == start_rate
}

pub(crate) mod stable_transition;
#[cfg(test)]
mod restart_tests;

mod consistency;
mod input_state;
mod pacing_impl;
mod sensitivity;
#[cfg(test)]
#[path = "../tests/it/resume_tests.rs"]
mod resume_tests;
#[cfg(test)]
#[path = "../tests/it/skin_ahead_tests.rs"]
mod skin_ahead_tests;
#[cfg(test)]
mod input_timing_tests;
#[cfg(test)]
mod retry_sync_tests;
mod stable_fail;
mod new_play;
mod skin_ahead;
pub(crate) use new_play::{new_play, Ahead};
mod play_control;
mod keys_overlays;
mod pause_practice;
