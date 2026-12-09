//! The window: joins rules, sound and drawing.

use crate::args::{Args, MAX_RATE, MIN_RATE};
use crate::cursor::Trail;
use crate::frame::compose_with_loader;
use crate::screens::{black_after_end, since_end_ms, RESULTS_OPEN_MS};
use crate::hud::{HudInfo, PracticeView};
use crate::input::{InputFrame, Judging};
use crate::loader::Loaded;
use crate::offsets::{self, LazerOffsets, OffsetStore, Offsets};
use crate::play::PlayMode;
use crate::probe;
use crate::rawinput::{self, QpcBase, RawInput, RawKind, DRAIN_BATCH};
use crate::playfield::{DrawCtx, Playfield};
use crate::practice::{self, Knob, SectionLoop};
use crate::skin::Assets;
use crate::ui_assets::UiAssets;
use crate::offscreen::{load_replay_checked, Replay};
use crate::timed::{Button, Feeder, InputKind, TimedInput};
use crate::sounds::{make_plan, AudioSettings, SoundPlan, SoundPlayer, TimedSound};
use crate::music_gate::{MusicGate, Poll};
use crate::render_thread::RenderHost;
use osu_audio::{AudioEngine, Clock, SpeedMode};
use osu_core::{Mods, PlayableBeatmap};
use osu_render::Scene;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::Window;

/// The user's lazer plays at 100 % background dim: the screen behind the playfield is black.
pub const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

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
    /// The `HitsoundVolume` the sounds were last scaled to.
    hitsound_seen: f32,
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
    /// lazer's replay overlay (see [`crate::lazer_replay`]), built when a replay is watched under Presentation=Lazer.
    replay_menus: Option<crate::lazer_replay::ReplayMenus>,
    replay_message: Option<osu_lazer::replay_overlay::ReplayMessage>,
    /// Length of the music in ms: an estimate until `music_complete`.
    music_ms: f64,
    /// Slider meshes being tessellated on worker threads for this map (see [`crate::prewarm`]).
    prewarm: Option<crate::prewarm::Prewarm>,
    /// The skin failed to load at `attach`: it must not be remembered as chosen.
    skin_failed: bool,
    result_shown: bool,
    /// The finished play's score for lazer's results screen, until the window's owner takes it.
    results_handoff: Option<crate::lazer_flow::ResultsHandoff>,
    outgoing_loader: Option<(crate::lazer_flow::LoaderRun, f64)>,
    /// A practice start that skipped the lead-in waits for the first fully visible Player frame.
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
    /// The star fountains' samples (`KiaiGameplayFountains`)
    fountain_audio: crate::fountain_audio::FountainAudio,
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
    window: Option<Arc<Window>>,
    renderer: Option<RenderHost>,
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
    sel: usize,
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
    /// The map's picture being decoded on a thread (started at attach), taken when it is done.
    background_rx: Option<std::sync::mpsc::Receiver<Option<Vec<u8>>>>,
    /// The slot the background is uploaded into once the dim shows it.
    background_slot: Option<osu_menu::Img>,
    background: Option<osu_menu::Img>,
    /// `--play-keys`: the next one to press.
    key_next: usize,
    /// The play is over (see `end`); the owner of the window takes it from here.
    over: bool,
    /// The raw input thread (`None`: Z, X, the mouse buttons and the cursor are stamped by winit's handler).
    raw: Option<RawInput>,
    qpc: QpcBase,
    /// Gives input events and frames to the judge in time order.
    feeder: Feeder,
    /// Scratch for the events of one look at the input queue.
    events: Vec<TimedInput>,
}

/// Final spin of the frame-rate cap: the event loop sleeps until this long before the frame is due. winit's
/// `WaitUntil` on Windows waits on a high-resolution waitable timer, so a short margin is enough; a margin longer than
/// a frame (1.5 ms used to be, against 1 ms at a 1000 fps cap) spins the whole time and keeps a core at 100 %.
const SPIN: Duration = Duration::from_micros(300);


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
    /// Skins no longer selected; their pictures are freed at the next `attach` (a renderer is needed).
    pub(crate) skin_stale: Vec<crate::legacy::Legacy>,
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
    pub(crate) fn prewarm_loader_atlas(&mut self, host: &mut RenderHost) {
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
        host.with_renderer(|r| {
            let started = Instant::now();
            for _ in 0..12 {
                if let Some(&image) = hud.get(self.hud_uploaded) {
                    r.prewarm_ui_images(&[image]);
                    self.hud_uploaded += 1;
                } else if let Some(&image) = field.get(self.field_uploaded) {
                    r.prewarm_ui_images(&[image]);
                    self.field_uploaded += 1;
                } else if let Some(text) = self.text_upload.as_mut() {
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
        });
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
                println!("startup: lazer HUD fonts and textures {ms:.1} ms ({})", if ahead { "read ahead on a thread" } else { "read now" });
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
                println!("startup: lazer playfield fonts and textures {ms:.1} ms ({})", if ahead { "read ahead on a thread" } else { "read now" });
                crate::diag::load_stage("lazer_field_load_ms", ms);
                self.lazer_field = Some(f);
            }
            Err(e) => {
                self.lazer_field_failed = true;
                crate::diag_warn!("osu-app: lazer's playfield is not available ({e}); the legacy painter draws");
            }
        }
    }

    /// The selected skin changed: the cached skin goes to the to-free list.
    pub(crate) fn discard_skin(&mut self) {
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

/// Makes a play ready to attach to the window. With `from_menu` the end of the map also ends the play (see [`PlayEnd`]).
/// The sound engine, the skin's hit sounds and the raw input thread come from `kit` (they live for the whole run).
/// With `defer_music` (the player loader prepared this play) the engine is left exactly as the menu left it:
/// the preview keeps playing under the loader's filters and the play's music, rate, pitch mode and exclusive
/// switch wait for [`App::attach`], when the loader suspends.
/// lazer: PlayerLoader.cs prepareNewPlayer (loads the player beside the still-playing preview track), OnSuspending.
pub(crate) fn new_play(proxy: EventLoopProxy<()>, args: Args, loaded: Loaded, from_menu: bool, kit: &mut Kit, defer_music: bool) -> Result<Box<App>, String> {
    let started = Instant::now();
    let audio_bytes = loaded.audio.ok_or("no audio loaded")?;
    // lazer's own volume settings, read only; the flags replace single values; `--mute` silences everything.
    let settings = {
        let own = crate::settings::current();
        let s = AudioSettings::load().with_overrides(own.positional, own.beatmap_hitsounds, own.first_combo_break).with_volumes(args.volume, args.music_volume, args.effects_volume).with_hitsound(args.hitsound_volume);
        if args.mute { s.muted() } else { s }
    };
    // One engine for the run (the menu's preview used it, the device stays open); back to a fresh one's state.
    // Behind the loader none of that may touch the engine yet (reset pauses it): it all happens at attach.
    let audio = kit.engine(&args)?;
    let switch_exclusive = args.exclusive_in_play && !args.exclusive;
    if !defer_music {
        crate::session::reset_engine(&audio, &settings);
        // "Exclusive audio output" is for play only: the device switches now (the menus stay shared).
        if switch_exclusive {
            let t = Instant::now();
            match audio.set_exclusive(true) {
                Ok(_) => println!("audio: exclusive for the play ({:.0} ms to switch)", t.elapsed().as_secs_f64() * 1000.0),
                Err(e) => crate::session::post_notice(crate::session::exclusive_refused_notice(&e.to_string())),
            }
        }
    }
    // Watch mode is a perfect play through the real judge: the same score, health and sounds as a flawless player.
    let play = true;
    let map = Arc::new(loaded.map);
    let mut play_mode = PlayMode::new(Arc::clone(&map));
    let section = args.loop_points.map_or_else(SectionLoop::new, |(a, b)| SectionLoop::from_points(a, b));
    let pf = Playfield::new(Arc::clone(&map));
    // The rate played is the mods' rate: the one the score multiplier and the labels read too.
    let rate = args.mods.rate.clamp(MIN_RATE, MAX_RATE);
    let lead_in = pf.lead_in_ms();
    let (lazer_offsets, why_none) = LazerOffsets::load_cached();
    if let Some(why) = why_none {
        println!("offsets: none from lazer ({why})");
    }
    let offset_store = OffsetStore::open(OffsetStore::default_path());
    let md5 = osu_core::golden::md5_hex(&loaded.osu_bytes);
    let global_ms = args.global_offset.unwrap_or(lazer_offsets.global_ms);
    // lazer: FramedBeatmapClock adds the set's online offset (negated) to the platform and global ones
    let platform_offset_ms = lazer_offsets.platform_ms + lazer_offsets.online_clock_offset(&md5);
    let offsets = Offsets { fixed_ms: platform_offset_ms + global_ms, beatmap_ms: offsets::beatmap_offset(&md5, &lazer_offsets, &offset_store), extra_ms: args.offset };
    println!(
        "offsets: platform and online {:+.1} ms and global {:+.1} ms (times the rate), beatmap {:+.1} ms, --offset {:+.1} ms; gameplay time is audio time {:+.2} ms at {rate:.2}x",
        platform_offset_ms,
        global_ms,
        offsets.beatmap_ms,
        offsets.extra_ms,
        offsets.total(rate)
    );
    // With a loop and no start time, the play starts where the loop does.
    let first = args.start_at.or_else(|| section.a().map(|a| SectionLoop::target(a, lead_in))).map_or(lead_in, |t| t.max(lead_in));
    let audio_first = offsets.audio_time(first, rate);
    // The track is decoded from where the play starts: the first seconds are there when this returns, the rest is
    // decoded behind them on a worker (a seek to a part not decoded yet waits for it, see `App::audio_seek`).
    // Behind the loader the decode stays off the engine (the preview keeps playing); attach installs it.
    let music_load_started = Instant::now();
    let mut pending_music: Option<PendingMusic> = None;
    let (music_complete, music_ms) = if defer_music {
        let music = audio.decode_music_streaming(audio_bytes, audio_first.max(0.0)).map_err(|e| format!("the map's audio cannot be played: {e}"))?;
        let (complete, duration_ms) = (music.is_complete(), music.duration_ms());
        pending_music = Some(PendingMusic { music, audio_first: audio_first.max(0.0), rate, mode: args.extras.speed_mode(rate), switch_exclusive });
        (complete, duration_ms)
    } else {
        let info = audio.load_music_streaming(audio_bytes, audio_first.max(0.0)).map_err(|e| format!("the map's audio cannot be played: {e}"))?;
        (info.complete, info.duration_ms)
    };
    println!(
        "music: streamed load from {:.1} s, head ready in {:.1} ms ({}; length {}{:.1} s){}",
        audio_first.max(0.0) / 1000.0,
        music_load_started.elapsed().as_secs_f64() * 1000.0,
        if music_complete { "complete" } else { "rest decoding" },
        if music_complete { "" } else { "about " },
        music_ms / 1000.0,
        if defer_music { " (decoded beside the preview, installed when the play starts)" } else { "" }
    );
    // The effects bus stays at 1: the hit sound volume (and lazer's effect volume for the combo break) is in each cue.
    if !defer_music {
        audio.set_volumes(settings.master, settings.music, crate::track_fx::effects_gain());
    }
    println!(
        "volumes: master {:.2}, music {:.2}, hit sounds {:.2}, effects {:.2}, positional {:.2}, map's own hit sounds {}{}",
        settings.master,
        settings.music,
        settings.hitsound,
        settings.effect,
        settings.positional,
        if settings.beatmap_hitsounds { "on" } else { "off" },
        if args.mute { " (muted)" } else { "" }
    );
    print_audio_output(&audio, "audio output");
    let mut sounds = None;
    let mut plan_used = None;
    let mut startup_notice = None;
    let mut beats = if args.mute { None } else { crate::beat_sounds::BeatSounds::new_with_skin(&pf.map, args.extras.nightcore, args.extras.metronome, args.skin.as_deref()) };
    if let Some(b) = beats.as_mut() {
        b.preload(&audio);
    }
    let map_skin = loaded
        .set_files
        .as_deref()
        .and_then(|read| crate::legacy::beatmap::for_play(args.skin.as_deref(), &loaded.osu_bytes, &loaded.set_names, read))
        .map(Arc::new);
    let map_fail_sound = match loaded.set_files.as_deref() {
        Some(read) if settings.beatmap_hitsounds => crate::sounds::map_fail_sound_files(read),
        _ => Vec::new(),
    };
    if let Some(m) = &map_skin {
        println!("map skin: {} pictures of the map's own (skins {}, colours {})", m.pictures(), if m.skins { "on" } else { "off" }, if m.colours { "on" } else { "off" });
    }
    if !args.no_hitsounds {
        let started = Instant::now();
        let plan = Arc::new(make_plan(&pf.map, args.skin.as_deref(), &settings, &loaded.osu_bytes, loaded.set_files.as_deref(), map_skin.as_deref().is_some_and(|m| m.classic))?);
        let plan_ms = started.elapsed().as_secs_f64() * 1000.0;
        let (player, rep, reused) = SoundPlayer::load_cached(&audio, Arc::clone(&plan), &mut kit.samples, args.skin.as_deref())?;
        let st = &plan.stats;
        println!(
            "hit sounds: {} distinct files ({} KiB; {reused} of the skin's were already loaded) loaded in {:.1} ms (lookup {:.1} ms); lookups: map {}, skin {}, fall-back {}, silent on purpose {}, found nothing {}",
            rep.files,
            rep.bytes / 1024,
            rep.ms,
            plan_ms,
            st.in_beatmap,
            st.in_skin,
            st.in_fallback,
            st.silent,
            st.not_found
        );
        if !st.missing_names.is_empty() {
            println!("hit sounds without a file (lazer plays nothing for them): {}", st.missing_names.join(", "));
        }
        for u in &rep.undecodable {
            crate::diag_warn!("hit sound file that does not decode (plays as silence): {u}");
        }
        if rep.left_out > 0 {
            let msg = format!("this map has {} hit sound files; the audio engine holds fewer, so {} of them play as silence", rep.files, rep.left_out);
            crate::diag_warn!("osu-app: {msg}");
            startup_notice = Some(msg);
        }
        play_mode = play_mode.with_sounds(Arc::clone(&plan));
        plan_used = Some(plan);
        sounds = Some(player);
    }
    let mut replay = match &args.replay {
        _ if args.auto => Some(crate::autoplay::replay(&map)),
        Some(p) => Some(load_replay_checked(p, &map, from_menu.then_some(md5.as_str()))?),
        None => None,
    };
    play_mode.set_replaying(replay.is_some());
    // lazer: ReplayPlayer.load: `ReplayOverlay.SetMessage(new ScrollingMessage(...))`, "Watching <user> play <title> on <date>" (Auto mod: the
    // `ModCreatedUser` "autoplay", played now). The lazer presentation scrolls it (`lazer_replay`); the stable one shows it as a notice.
    // shortcut: the date uses the current local offset (see `lazer_flow::local_date`)
    let replay_message = {
        let who_when = if args.auto {
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
            Some(("autoplay".to_string(), now))
        } else {
            args.replay
                .as_ref()
                .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("osr")))
                .and_then(|p| crate::replays::read(p).ok())
                .map(|osr| (osr.username.clone(), osr.date_ms()))
        };
        who_when.map(|(username, date_ms)| {
            let date = crate::lazer_flow::local_date(date_ms)
                .map(|d| osu_lazer::replay_overlay::played_on_text(d.year, d.month, d.day, d.hour, d.minute, crate::settings::prefer_24_hour()))
                .unwrap_or_default();
            osu_lazer::replay_overlay::ReplayMessage { username, title: loaded.title.clone(), date }
        })
    };
    if let Some(m) = replay_message.as_ref().filter(|_| !crate::lazer_select::wanted() && !args.auto) {
        startup_notice = Some(format!("Watching {} play {}{}", m.username, m.title, if m.date.is_empty() { String::new() } else { format!(" on {}", m.date) }));
    }
    play_mode.set_enforce_fail(args.enforce_fail());
    play_mode.set_fail_conditions(args.extras.fail_conditions());
    play_mode.set_section(section.range());
    let scorable = !args.auto && replay.is_none() && first <= lead_in && section.range().is_none();
    // --no-mouse-buttons, or lazer's "Disable mouse buttons during gameplay" setting (F10 flips and saves it)
    let (mods, mouse_buttons) = (args.mods, !(args.no_mouse_buttons || crate::settings::current().disable_mouse_buttons));
    let mod_list = hud_mod_list(args.auto, &mods, &args.extras);
    let mut judge: Box<dyn Judging> = Box::new(play_mode);
    // Behind the loader the preview keeps the engine's rate and position: the play's rate, pitch
    // mode and first seek happen at attach with its music.
    if !defer_music {
        audio.set_rate(rate);
    }
    // lazer: Nightcore and Daycore change the pitch, Double Time and Half Time with "Adjust pitch" follow the speed
    let music_mode = args.extras.speed_mode(rate);
    let pitch_kept = if defer_music {
        // Provisional: `install_pending_music` sets it for real when the mode is applied at attach.
        music_mode == SpeedMode::PreservePitch
    } else {
        match audio.set_speed_mode(music_mode) {
            Ok(()) => music_mode == SpeedMode::PreservePitch,
            Err(e) => {
                crate::diag_warn!("osu-app: the music pitch mode {music_mode:?} was not set: {e}");
                audio.speed_mode() == SpeedMode::PreservePitch
            }
        }
    };
    judge.set_rate(rate);
    if !defer_music {
        audio.seek(audio_first);
    }
    if first > lead_in {
        judge.seek(first);
    }
    if let Some(r) = replay.as_mut() {
        r.seek_to(first);
    }
    let clock = audio.clock();
    let now = Instant::now();
    // Raw input: stamps each press when Windows reports it (replays take no input). The thread of an earlier play is
    // used again; it was pointed at no window and its queue holds nothing that matters.
    let raw = if args.no_raw_input || replay.is_some() {
        None
    } else if let Some(mut r) = kit.raw.take() {
        while r.pop().is_some() {}
        println!("input: raw input thread (kept from the earlier play)");
        Some(r)
    } else {
        match RawInput::start(move || {
            let _ = proxy.send_event(());
        }) {
            Ok(r) => {
                println!("input: raw input thread (stamps Z, X, mouse buttons and the cursor when Windows reports them)");
                Some(r)
            }
            Err(e) => {
                println!("input: raw input unavailable ({e}); events are stamped when the window handles them");
                None
            }
        }
    };
    let prewarm = Some(start_prewarm(&pf, &args));
    println!("startup: play prepared in {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
    crate::diag::load_stage("prepare_ms", started.elapsed().as_secs_f64() * 1000.0);
    crate::diag::load_stage("music_head_ms", music_load_started.elapsed().as_secs_f64() * 1000.0);
    // The beatmap toggles this play is made with, for the loader's `Start` rebuild check (see `built_skins`).
    let (built_skins, built_colours, built_hitsounds) = (crate::settings::beatmap_skins(), crate::settings::beatmap_colours(), settings.beatmap_hitsounds);
    let app = App {
        args,
        pf,
        audio,
        clock,
        judge,
        play,
        osu_bytes: loaded.osu_bytes.into(),
        mod_list,
        mods,
        settings,
        plan: plan_used,
        section,
        notice: startup_notice.map(|t: String| (t.into(), Instant::now())),
        pitch_kept,
        pitch_manual: false,
        gate: MusicGate::new(music_complete, audio_first.max(0.0)),
        music_load_started,
        pending_music,
        pick_at: kit.pick_at.take(),
        first_frame_noted: false,
        first_music_noted: false,
        raw_dropped_base: raw.as_ref().map_or(0, RawInput::dropped),
        // lazer's HUD has no unstable rate read-out (the practice line is a stable-presentation extra; the U key shows it)
        show_ur: crate::settings::presentation() != crate::settings::Presentation::Lazer,
        fail_at: None,
        mouse_buttons,
        retry_hold: crate::play_keys::RetryHold::default(),
        pause_hold: crate::play_keys::RetryHold::default(),
        hold_mouse: None,
        hold_confirm: None,
        sounds,
        hitsound_seen: crate::settings::hitsound_volume(),
        beats,
        sound_buf: Vec::with_capacity(64),
        blocked_buf: Vec::with_capacity(8),
        replay,
        before_fast_forward: None,
        replay_passes: Vec::with_capacity(64),
        debug: false,
        trail: Trail::new(),
        offsets,
        platform_offset_ms,
        offset_changed: None,
        md5,
        key_overlay: crate::legacy::overlay::KeyOverlay::new(),
        show_board: true,
        board_scores: Arc::from(Vec::new()),
        board_ver: 0,
        offset_store,
        alt: false,
        ctrl: false,
        replay_menus: None,
        replay_message,
        music_ms,
        prewarm,
        skin_failed: false,
        result_shown: false,
        results_handoff: None,
        outgoing_loader: None,
        practice_entry: crate::frame::PracticeEntry::new(first, lead_in),
        diff_name: loaded.difficulty,
        set_id: loaded.set_id,
        scorable,
        scorable_base: scorable,
        start_rate: rate,
        score_saved: false,
        new_best: false,
        title: loaded.title,
        assets: Assets::default(),
        legacy: None,
        map_skin,
        map_fail_sound,
        built_skins,
        built_colours,
        built_hitsounds,
        lazer_hud: None,
        lazer_field: None,
        fountain_audio: Default::default(),
        window: None,
        renderer: None,
        scene: Scene::new(),
        input: InputFrame::default(),
        rate,
        paused: false,
        last_pause_at: None,
        focus_pause_pending: false,
        lead_in,
        start: now,
        last_frame: now,
        next_frame: now,
        // No clock reading yet. (Starting at 0.0 flagged every map whose lead-in is negative as a clock that
        // went backwards: the first frame reads, say, -785 ms.)
        stats: Stats { last_clock: f64::NEG_INFINITY, ..Stats::default() },
        done: false,
        failed: None,
        from_menu,
        end: PlayEnd::Closed,
        screen: PlayPhase::Play,
        ui: None,
        sel: 0,
        lazer_play: None,
        play_menu_events: Vec::new(),
        fail_started: None,
        resume_wait: false,
        resume_cursor: None,
        resume_left_down_balance: 0,
        resume_left_down_at: None,
        pointer: [0.0, 0.0],
        result: None,
        result_life: Vec::new(),
        result_gk: (0, 0),
        result_played: String::new(),
        creator: loaded.creator,
        background_bytes: loaded.background,
        background_rx: None,
        background_slot: None,
        background: None,
        key_next: 0,
        over: false,
        qpc: raw.as_ref().map_or_else(QpcBase::new, |r| *r.base()),
        raw,
        feeder: Feeder::new(),
        events: Vec::with_capacity(DRAIN_BATCH),
    };
    Ok(Box::new(app))
}

/// Prints where the sound goes: the output path, the callback period and the delay the clock allows for.
fn print_audio_output(audio: &AudioEngine, what: &str) {
    let a = audio.stats();
    println!(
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

impl App {
    /// Map time now: the music clock plus the offsets (a positive offset puts gameplay time later than the audio, so
    /// the notes come earlier; see [`crate::offsets`]).
    fn map_time(&self) -> f64 {
        self.offsets.map_time(self.clock.now_ms(), self.rate)
    }

    /// Starts and stops the sounds the judge asked for.
    fn play_sounds(&mut self) {
        let Some(p) = self.sounds.as_mut() else { return };
        // lazer: DrawableRuleset binds the gameplay mixer's volume to `HitsoundVolume`: a change in play is heard at once
        let live = crate::settings::hitsound_volume();
        if live != self.hitsound_seen {
            self.hitsound_seen = live;
            p.set_hitsound(live);
        }
        self.judge.take_sounds(&mut self.sound_buf);
        p.apply(&self.audio, &self.sound_buf);
        self.sound_buf.clear();
    }

    /// Input events (oldest first) go to the judge, each at its own map time (see [`Feeder`]).
    fn feed_events(&mut self, events: &[TimedInput]) {
        if events.is_empty() || !self.play || self.replay.is_some() {
            return;
        }
        let mut start = 0;
        if self.resume_wait {
            while start < events.len() && self.resume_wait {
                let ev = events[start];
                start += 1;
                match ev.kind {
                    InputKind::Move { cursor } => {
                        // lazer: DrawableRuleset.cs IsPaused (`UseParentInput = !paused`): overlay moves update only the local cursor,
                        // keeping the gameplay cursor at the pause position if resume is cancelled.
                        self.resume_cursor = Some(cursor);
                        if let Some(pos) = self.renderer.as_ref().map(|r| r.playfield_to_screen(cursor)) {
                            self.pointer = pos;
                            if let Some(m) = self.lazer_play.as_mut() {
                                m.resume_move(pos);
                            }
                        }
                    }
                    InputKind::Button { button, down } => {
                        let confirmed = self
                            .lazer_play
                            .as_mut()
                            .is_some_and(|m| m.resume_button(button, down, self.mouse_buttons));
                        if button == Button::MouseLeft && down && (confirmed || self.pointer_in_client_area()) {
                            self.resume_left_down_balance += 1;
                            self.resume_left_down_at = (self.resume_left_down_balance > 0).then(Instant::now);
                        }
                        self.feeder.track_input(&mut self.input, ev.kind, self.mouse_buttons);
                        if confirmed {
                            self.close_menu();
                        }
                    }
                }
            }
            if start >= events.len() {
                return;
            }
        }
        if self.practice_entry.holding || self.paused {
            for ev in &events[start..] {
                self.feeder.track_input(&mut self.input, ev.kind, self.mouse_buttons);
            }
            return;
        }
        let events = &events[start..];
        // lazer: the Flashlight's `OnMouseMove` runs for every mouse event, not for the merged ones the judge gets (`MOVE_MERGE_MS`)
        // Autopilot moves the cursor itself (lazer: OsuModAutopilot disables the mouse's position input), so the light follows that.
        if !self.mods.assist.autopilot
            && let Some(f) = self.lazer_field.as_mut().filter(|f| f.wants_cursor_moves())
        {
            for ev in events {
                if let InputKind::Move { cursor } = ev.kind {
                    f.push_live_move(cursor);
                }
            }
        }
        let (qpc, path, probing) = (self.qpc, self.input_path(), probe::enabled());
        let (audio, stats, trail) = (&self.audio, &mut self.stats, &mut self.trail);
        let (sounds, sound_buf) = (&mut self.sounds, &mut self.sound_buf);
        let key_overlay = &mut self.key_overlay;
        let pf = &mut self.pf;
        self.feeder.run(self.judge.as_mut(), &mut self.input, events, self.mouse_buttons, |judge, input, ev, t| {
            key_overlay.observe_counting(input, t, pf.keys_counting(t));
            // The stamps of a key press, for the audio latency breakdown: the raw-input thread's reading and ours now.
            let mut stamps = osu_audio::HitStamps::default();
            if let InputKind::Button { button, down } = ev.kind {
                let seen = rawinput::qpc_now();
                if down {
                    stamps = hit_stamps(path, ev.stamp_qpc, seen);
                }
                if path == probe::Path::Raw {
                    let d = qpc.ms_between(ev.stamp_qpc, seen);
                    stats.raw_buttons += 1;
                    stats.raw_delay_sum_ms += d;
                    stats.raw_delay_max_ms = stats.raw_delay_max_ms.max(d);
                    stats.d.input.record_ms(d);
                    // hook (options/overlay): the stats overlay's input delay
                    crate::hub::feed_input_delay(d);
                }
                // the end-to-end latency (input to presented frame) is known only from the raw-input thread's own stamp
                if path == probe::Path::Raw {
                    stats.pending_stamp.get_or_insert(ev.stamp_qpc);
                }
                if probing {
                    probe::record(probe::Record { path, button, down, stamp_qpc: ev.stamp_qpc, seen_qpc: seen, map_ms: t });
                }
            }
            if let Some(p) = sounds.as_mut() {
                judge.take_sounds(sound_buf);
                p.apply_timed(audio, sound_buf, stamps);
                sound_buf.clear();
            }
            if input.mouse_seen {
                trail.push(t, input.cursor);
            }
        });
    }

    fn input_path(&self) -> probe::Path {
        if self.raw.is_some() { probe::Path::Raw } else { probe::Path::Winit }
    }

    /// An event winit reported: stamped with the clock now (winit gives no time).
    fn winit_event(&mut self, kind: InputKind) {
        if matches!(kind, InputKind::Move { .. }) && self.screen != PlayPhase::Play && !self.resume_wait {
            return;
        }
        let ev = TimedInput { time_ms: self.map_time(), kind, stamp_qpc: rawinput::qpc_now() };
        self.feed_events(&[ev]);
    }

    /// A hit key was rebound (the settings opened during play): the button that was held on the old key never gets its release, so both
    /// hit buttons start released, also across a resume. A key held on the new binding is pressed again to count.
    pub(crate) fn release_hit_buttons(&mut self) {
        let t = if self.feeder.fed_to().is_finite() { self.feeder.fed_to() } else { self.map_time() };
        let running = !self.paused && self.play && self.replay.is_none();
        let was = if running { self.feeder.release_hit_buttons(Some(self.judge.as_mut()), &mut self.input) } else { self.feeder.release_hit_buttons(None, &mut self.input) };
        if was {
            let counting = self.pf.keys_counting(t);
            // one change of the counter at a time: one call per hit button
            self.key_overlay.observe_counting(&self.input, t, counting);
            self.key_overlay.observe_counting(&self.input, t, counting);
        }
    }

    /// Takes every event the raw input thread has queued and judges it at its own time, in order.
    fn drain_input(&mut self) {
        if crate::settings::take_hit_keys_rebound() {
            self.release_hit_buttons();
        }
        let Some(raw) = self.raw.as_mut() else { return };
        if raw.is_empty() {
            return;
        }
        let mut events = std::mem::take(&mut self.events);
        // At most DRAIN_BATCH entries per round, and a button can add two (its position, then itself), so the buffer
        // never grows; a longer queue is fed in several rounds, in order.
        let mut done = false;
        while !done {
            events.clear();
            while events.len() + 2 <= DRAIN_BATCH {
                let Some(e) = self.raw.as_mut().and_then(RawInput::pop) else {
                    done = true;
                    break;
                };
                let time_ms = self.offsets.map_time(self.clock.now_ms_at(self.qpc.instant_of(e.qpc)), self.rate);
                let in_play_or_resume = self.screen == PlayPhase::Play || self.resume_wait;
                let kind = match e.kind {
                    RawKind::Button { button, down, client } => {
                        if hold_mouse_event(self.lazer_hud.as_ref(), self.screen == PlayPhase::Play, self.pointer, &mut self.pause_hold, &mut self.hold_mouse, (self.input.mouse_left, self.input.mouse_right), self.start.elapsed().as_secs_f64() * 1000.0, button, down) {
                            continue;
                        }
                        // The press carries its own cursor, so it is judged there whatever happened to the moves.
                        if in_play_or_resume && let Some(r) = self.renderer.as_ref() {
                            let cursor = r.screen_to_playfield(osu_render::window_to_view([client[0] as f32, client[1] as f32]));
                            events.push(TimedInput { time_ms, kind: InputKind::Move { cursor }, stamp_qpc: e.qpc });
                        }
                        InputKind::Button { button, down }
                    }
                    // The menus use winit's pointer; only the play and resume overlay judge the cursor from here.
                    RawKind::Move { .. } if !in_play_or_resume => continue,
                    RawKind::Move { client } => {
                        let Some(r) = self.renderer.as_ref() else { continue };
                        InputKind::Move { cursor: r.screen_to_playfield(osu_render::window_to_view([client[0] as f32, client[1] as f32])) }
                    }
                };
                events.push(TimedInput { time_ms, kind, stamp_qpc: e.qpc });
            }
            self.feed_events(&events);
        }
        self.events = events;
    }

    fn restart(&mut self) {
        self.drain_input();
        // a retry from the pause menu leaves its loop behind otherwise
        stop_overlay_loops(&self.audio, self.lazer_play.as_mut(), &mut self.fountain_audio);
        self.audio_seek(self.offsets.audio_time(self.lead_in, self.rate));
        self.judge.reset();
        if let Some(beats) = self.beats.as_mut() {
            beats.restart();
        }
        self.feeder.reset();
        // A button still down from before is held, not a new press.
        self.feeder.hold_through(&self.input);
        self.key_overlay.reset(&self.input);
        if let Some(r) = self.replay.as_mut() {
            r.seek_to(self.lead_in);
        }
        self.trail.clear();
        self.result_shown = false;
        self.result = None;
        self.scorable = scorable_after_restart(self.scorable_base, self.rate, self.start_rate);
        self.score_saved = false;
        self.new_best = false;
        self.screen = PlayPhase::Play;
        self.fail_at = None;
        // lazer: a retry makes a new `Player`, whose pause cooldown starts unset
        self.last_pause_at = None;
        self.fail_started = None;
        self.resume_wait = false;
        self.resume_cursor = None;
        self.resume_left_down_balance = 0;
        self.resume_left_down_at = None;
        if let Some(f) = self.lazer_field.as_mut() {
            f.restart();
        }
        // lazer: a restart is a new `Player`, so the light starts again at 0, 0
        if let Some(fl) = self.pf.flashlight.as_mut() {
            *fl = crate::legacy_flashlight::LegacyFlashlight::new(fl.light().settings());
        }
        if let Some(m) = self.lazer_play.as_mut() {
            m.hide_all();
        }
        self.stats.expect_jump = true;
        self.stats.d.restarts += 1;
        crate::diag::set_live(None);
        if self.paused {
            self.paused = false;
            self.judge.set_paused(false);
        }
        self.play_sounds();
        if !self.practice_entry.holding && !self.gate.waiting() {
            self.audio.play();
        }
    }

    /// Moves the music to audio time `a`. Music that is not decoded there yet would play as silence, so the clock
    /// waits instead (see [`MusicGate`]) until the decode has caught up (see [`App::poll_music`]).
    fn audio_seek(&mut self, a: f64) {
        let may_play = !self.paused && !self.practice_entry.holding;
        if self.gate.seek(&*self.audio, a, may_play) {
            self.notify("loading the music ...");
        }
    }

    /// Once per frame while the streamed music load is not complete: notes the end of it, and lets a clock that waited
    /// for it go on.
    fn poll_music(&mut self) {
        let may_play = !self.paused && !self.practice_entry.holding && self.fail_at.is_none();
        match self.gate.poll(&*self.audio, may_play) {
            Poll::Idle => {}
            Poll::Finished { duration_ms, error } => {
                self.music_ms = duration_ms;
                match error {
                    Some(e) => {
                        crate::diag_warn!("osu-app: the music stopped decoding ({e}); the rest of it is silent");
                        self.notify("the music could not be decoded to its end");
                    }
                    None => println!("music: fully decoded {:.0} ms after the start of the load (length {:.1} s)", self.music_load_started.elapsed().as_secs_f64() * 1000.0, duration_ms / 1000.0),
                }
            }
        }
    }

    /// Jumps the play to map time `t`: the music, the judge (objects before `t` are not played), the sounds, the replay.
    fn seek_to(&mut self, t: f64) {
        let t = t.max(self.lead_in);
        self.drain_input();
        self.audio_seek(self.offsets.audio_time(t, self.rate));
        self.judge.seek(t);
        // Objects before `t` were skipped: what follows is practice, not a score.
        self.scorable = false;
        self.feeder.reset();
        self.feeder.hold_through(&self.input);
        if let Some(r) = self.replay.as_mut() {
            r.seek_to(t);
        }
        self.play_sounds();
        self.trail.clear();
        self.result_shown = false;
        self.stats.expect_jump = true;
    }

    /// A replay (not the auto player) drives this play: lazer's `ReplayPlayer`.
    fn watching_replay(&self) -> bool {
        self.replay.is_some() && !self.args.auto
    }

    fn seek_by(&mut self, delta: f64) {
        self.seek_to(self.map_time() + delta);
    }

    /// The health at `LIFE_SAMPLES` even steps over the play's span, for the results graph.
    fn life_curve(&self, span: (f64, f64)) -> Vec<f32> {
        const LIFE_SAMPLES: usize = 200;
        let (t0, t1) = span;
        if t1.partial_cmp(&t0) != Some(std::cmp::Ordering::Greater) {
            return Vec::new();
        }
        (0..LIFE_SAMPLES)
            .map(|i| {
                let at = t0 + (t1 - t0) * i as f64 / (LIFE_SAMPLES - 1) as f64;
                self.judge.stats(at).health as f32
            })
            .collect()
    }

    /// stable's geki and katu counts over the objects' results (see [`crate::screens::geki_katu`]).
    fn geki_katu_counts(&self) -> (u32, u32) {
        let objects = &self.pf.map.objects;
        let kinds: Vec<crate::skin::Judgement> =
            (0..objects.len()).map(|i| self.judge.result(i).map_or(crate::skin::Judgement::Miss, |r| r.kind)).collect();
        let new_combo: Vec<bool> = objects.iter().map(|o| o.new_combo).collect();
        crate::screens::geki_katu(&kinds, &new_combo)
    }

    /// Saves this play to the local scores (see [`crate::scores`]), once, if it counts as a score. A play that beat the
    /// best saved before it sets `new_best`. A failed save is told to the player.
    fn save_score(&mut self, sm: &crate::input::Summary, failed: bool) -> crate::scores::ScoreRecord {
        let rec = self.score_record(sm, failed);
        if !self.scorable || self.score_saved || self.args.exit_after.is_some() || !self.args.play_keys.is_empty() {
            // Scripted test runs leave no scores.
            return rec;
        }
        self.score_saved = true;
        let previous = crate::scores::best_score(&rec.md5);
        self.new_best = !failed && previous.is_some_and(|p| rec.score > p);
        // lazer keeps the replay of every score it saves: the input of this play goes beside it (`replays.rs`)
        if let Some(frames) = self.judge.recorded_frames() {
            match crate::replays::save(&rec, &frames, self.pf.map.format_version) {
                Ok(p) => println!("replay saved: {} ({} frames)", p.display(), frames.len()),
                Err(e) if e.contains("no replay folder") => {}
                Err(e) => crate::diag_warn!("osu-app: {e}"),
            }
        }
        match crate::scores::record(rec.clone()) {
            Ok(()) => println!("score saved{}", if self.new_best { " (new personal best)" } else { "" }),
            Err(e) => {
                crate::diag_warn!("osu-app: {e}");
                self.notify(format!("score not saved: {e}"));
            }
        }
        rec
    }

    fn score_record(&self, sm: &crate::input::Summary, failed: bool) -> crate::scores::ScoreRecord {
        let mut mods: Vec<String> = self.args.extras.play_codes(&self.mods).into_iter().map(str::to_string).collect();
        for (name, v) in [("CS", self.mods.overrides.cs), ("AR", self.mods.overrides.ar), ("OD", self.mods.overrides.od), ("HP", self.mods.overrides.hp)] {
            if let Some(v) = v {
                mods.push(format!("{name}{v:.1}"));
            }
        }
        if !failed && sm.would_fail_ms.is_some() {
            mods.push("NF".to_string());
        }
        let silver = crate::scores::silver_mods(&mods);
        crate::scores::ScoreRecord {
            md5: self.md5.clone(),
            set_id: self.set_id,
            title: self.title.clone(),
            difficulty: self.diff_name.clone(),
            date_ms: crate::scores::now_ms(),
            score: sm.total_score,
            accuracy: sm.accuracy,
            max_combo: sm.max_combo,
            great: sm.great,
            ok: sm.ok,
            meh: sm.meh,
            miss: sm.miss,
            tick_hit: sm.tick_hit,
            tick_miss: sm.tick_miss,
            tail_hit: sm.tail_hit,
            tail_miss: sm.tail_miss,
            max_basic: sm.max_basic,
            mods,
            mod_specs: crate::scores::mod_specs_of(&self.mods, self.args.extras.only_fade_approach_circles),
            rate: self.rate,
            offset_fixed_ms: self.offsets.fixed_ms,
            offset_beatmap_ms: self.offsets.beatmap_ms,
            offset_extra_ms: self.offsets.extra_ms,
            passed: !failed,
            rank: crate::scores::grade(sm.accuracy, sm.miss, silver, failed).to_string(),
            unstable_rate: sm.unstable_rate,
            hit_errors: sm.hit_errors.iter().map(|h| (h.time_ms.round() as i64, h.error_ms)).collect(),
            hit_results: sm.hit_errors.iter().map(|h| h.result.index() as u8).collect(),
            spinner: sm.spinner,
        }
    }

    pub(crate) fn notify(&mut self, text: impl Into<String>) {
        self.notice = Some((std::sync::Arc::<str>::from(text.into()), Instant::now()));
    }

    fn set_rate(&mut self, rate: f64) {
        self.rate = rate.clamp(MIN_RATE, MAX_RATE);
        // Rounds away the drift of repeated 0.05 additions.
        self.rate = (self.rate * 100.0).round() / 100.0;
        self.scorable = false;
        self.audio.set_rate(self.rate);
        if !self.pitch_manual {
            let mode = self.args.extras.speed_mode(self.rate);
            if self.audio.set_speed_mode(mode).is_ok() {
                self.pitch_kept = mode == SpeedMode::PreservePitch;
            }
        }
        self.judge.set_rate(self.rate);
        self.stats.expect_jump = true;
        self.notify(format!("rate {:.2}x   pitch {}", self.rate, if self.pitch_kept { "kept" } else { "follows speed" }));
    }

    /// Switches the music between keeping its pitch and changing it with the speed. The engine changes its speed
    /// processor in place (no new engine, no device reopen; the music goes on from the clock position, so there can be a
    /// click at the switch).
    fn toggle_pitch(&mut self) {
        let keep = !self.pitch_kept;
        let mode = if keep { SpeedMode::PreservePitch } else { SpeedMode::Resample };
        match self.audio.set_speed_mode(mode) {
            Ok(()) => {
                self.pitch_kept = keep;
                self.pitch_manual = true;
                self.stats.pitch_switches += 1;
                self.stats.expect_jump = true;
                self.notify(format!("pitch {}   rate {:.2}x", if keep { "kept" } else { "follows speed" }, self.rate));
            }
            Err(e) => self.notify(format!("cannot change the pitch mode: {e}")),
        }
    }

    fn nudge_offset(&mut self, delta: f64) {
        self.offsets.extra_ms += delta;
        self.offset_changed = Some(Instant::now());
    }

    /// Plus or Minus (Alt: finer): the beatmap's own offset moves by `delta` ms, shows for a moment and is saved by MD5 in
    /// our own file (lazer's data is never written).
    fn nudge_beatmap_offset(&mut self, delta: f64) {
        let ms = ((self.offsets.beatmap_ms + delta) * 10.0).round() / 10.0;
        self.offsets.beatmap_ms = ms;
        // The file is written once the value rests (or when the play ends), not on every key repeat.
        self.offset_store.set_deferred(&self.md5, ms);
        self.notify(format!("beatmap offset {ms:+.1} ms"));
    }

    fn toggle_pause(&mut self) {
        if self.fail_at.is_some() {
            return;
        }
        if self.paused {
            if !self.practice_entry.holding && !self.gate.waiting() {
                self.audio.play();
            }
        } else {
            self.audio.pause();
        }
        self.paused = !self.paused;
        if self.paused {
            // lazer: Player.Pause (`lastPauseActionTime = GameplayClockContainer.CurrentTime`)
            self.last_pause_at = Some(self.map_time());
        }
        self.judge.set_paused(self.paused);
        // A paused play is what an export made now should show; resuming takes it back.
        crate::diag::set_live(self.paused.then(|| self.diag_record("paused")));
        if self.paused {
            self.feeder.pause(&self.input);
        } else {
            // lazer: PassThroughInputManager.syncWithParent / syncReleasedInputs: a button held before pausing stays held
            // if never released; any button pressed while paused is masked until released.
            let synced = self.feeder.resume_from_pause(self.judge.as_mut(), &self.input);
            let t = if self.feeder.fed_to().is_finite() { self.feeder.fed_to() } else { self.map_time() };
            self.key_overlay.observe_counting(&synced, t, self.pf.keys_counting(t));
        }
        self.play_sounds();
    }

    /// Point A or point B of the practice section at the current time.
    fn set_loop_point(&mut self, b: bool) {
        let t = self.map_time();
        if b {
            if !self.section.set_b(t) {
                return self.notify("point B must be after point A");
            }
            self.notify(format!("loop point B at {:.1} s", t / 1000.0));
        } else {
            self.section.set_a(t);
            self.notify(format!("loop point A at {:.1} s", t / 1000.0));
        }
        self.judge.set_section(self.section.range());
    }

    fn clear_loop(&mut self) {
        self.section.clear();
        self.judge.set_section(None);
        self.notify("loop cleared");
    }

    /// Changes AR or CS by one step: the map is built again with the new value, the judge starts over, and the play
    /// goes on at the same time of the song.
    fn nudge_difficulty(&mut self, knob: Knob, delta: f32) {
        let mods = match practice::nudged(&self.mods, &self.pf.map, knob, delta) {
            Ok(m) => m,
            Err(e) => return self.notify(e),
        };
        let map = match practice::build_map(&self.osu_bytes, &mods) {
            Ok(m) => m,
            Err(e) => return self.notify(e),
        };
        self.install_map(mods, map);
        self.notify(practice::difficulty_text(&self.pf.map));
    }

    /// Puts a rebuilt map in place of the playing one, keeping the song position.
    fn install_map(&mut self, mods: Mods, map: PlayableBeatmap) {
        let t = self.map_time().max(self.lead_in);
        self.scorable = false;
        // The old judge's loops stop first.
        self.judge.set_paused(true);
        self.play_sounds();
        let map = Arc::new(map);
        let mut pf = Playfield::new(Arc::clone(&map));
        if let Some(l) = &self.legacy {
            pf.recolour(l);
        }
        let play = practice::fresh_play(Arc::clone(&map), self.plan.clone(), t, self.rate, self.args.enforce_fail(), self.args.extras.fail_conditions(), self.section.range());
        self.drain_input();
        self.judge = Box::new(play);
        self.feeder.reset();
        self.feeder.hold_through(&self.input);
        self.judge.set_paused(self.paused);
        if self.args.auto {
            self.replay = Some(crate::autoplay::replay(&map));
        }
        if let Some(r) = self.replay.as_mut() {
            r.seek_to(t);
        }
        self.prewarm = Some(start_prewarm(&pf, &self.args));
        self.pf = pf;
        self.mod_list = hud_mod_list(self.args.auto, &mods, &self.args.extras);
        self.mods = mods;
        self.trail.clear();
        self.result_shown = false;
        self.fail_at = None;
    }

    fn practice_view(&self) -> PracticeView {
        PracticeView {
            loop_a: self.section.a(),
            loop_b: self.section.b(),
            attempts: self.section.attempts,
            last: self.section.last,
            best: self.section.best,
            notice: self.notice.as_ref().map(|(t, at)| (std::sync::Arc::clone(t), at.elapsed().as_secs_f64() * 1000.0)),
            pitch_kept: self.pitch_kept,
            show_ur: self.show_ur,
            failed: self.fail_at,
            fail_on: self.args.enforce_fail(),
            mouse_buttons: self.mouse_buttons,
        }
    }

    fn key(&mut self, code: KeyCode, pressed: bool, repeat: bool) {
        if matches!(code, KeyCode::AltLeft | KeyCode::AltRight) {
            self.alt = pressed;
        }
        if matches!(code, KeyCode::ControlLeft | KeyCode::ControlRight) {
            self.ctrl = pressed;
        }
        // lazer: ReplayOverlay.OnPressed(GlobalAction.ToggleReplaySettings): Ctrl+H
        if pressed && !repeat && code == KeyCode::KeyH && self.ctrl && self.screen == PlayPhase::Play && let Some(m) = self.replay_menus.as_mut() {
            m.toggle_settings();
            return;
        }
        // With the raw input thread, Z and X come from it (stamped when Windows reported them), not from here.
        if self.raw.is_none() {
            // hook (options/overlay): the two keys are the ones in the settings (Z and X unless rebound)
            match crate::settings::button_of_key(code) {
                Some(false) => self.winit_event(InputKind::Button { button: Button::Z, down: pressed }),
                Some(true) => self.winit_event(InputKind::Button { button: Button::X, down: pressed }),
                None => {}
            }
        }
        if self.lazer_overlay_key(code, pressed, repeat) {
            return;
        }
        let keys = crate::keys::active();
        // lazer: `ReplayPlayer`'s `FastForwardReplay` doubles the playback speed while the key is held and gives it back on release.
        if (code == KeyCode::ShiftLeft || code == KeyCode::ShiftRight) && self.watching_replay() && self.screen == PlayPhase::Play {
            if pressed && !repeat && self.before_fast_forward.is_none() {
                self.before_fast_forward = Some(self.rate);
                self.set_rate(self.rate * 2.0);
            } else if !pressed && let Some(r) = self.before_fast_forward.take() {
                self.set_rate(r);
            }
            return;
        }
        if !pressed {
            if code == keys.quick_retry {
                self.retry_hold.release_with(self.clock_ms(), crate::settings::hold_delay());
            }
            // lazer: HoldButton.OnReleased(Back / PauseGameplay): AbortConfirm
            if code == keys.pause {
                self.pause_hold.release_with(self.clock_ms(), crate::settings::hold_delay());
            }
            return;
        }
        // lazer: `HotkeyRetryOverlay` is a child of the gameplay clock and stays live while the fail animation runs (`Player.onFailComplete`
        // stops the clock only after its 2.5 s), so the quick-retry key starts its hold there too.
        if code == keys.quick_retry && self.fail_sweep_live() {
            if !repeat {
                self.retry_hold.press(self.clock_ms(), crate::settings::hold_delay());
            }
            return;
        }
        if self.screen != PlayPhase::Play {
            return self.menu_key(code, repeat);
        }
        // The two hit keys are not hotkeys, whatever they are bound to.
        if crate::settings::button_of_key(code).is_some() {
            return;
        }
        let live = self.fail_at.is_none();
        // lazer: ReplayPlayer.OnPressed (the default bindings of `GlobalAction.TogglePauseReplay`, `StepReplayBackward` / `Forward` and
        // `SeekReplayBackward` / `Forward`); they replace the practice keys of the same name while a replay is watched
        if self.watching_replay() {
            match code {
                KeyCode::Space if !repeat => {
                    self.toggle_pause();
                    return;
                }
                KeyCode::Comma | KeyCode::Period => {
                    // lazer: `StepFrame` stops the clock, then seeks to the neighbouring frame
                    if !self.paused {
                        self.toggle_pause();
                    }
                    let t = self.map_time();
                    if let Some(to) = self.replay.as_ref().and_then(|r| r.step_frame_time(t, if code == KeyCode::Comma { -1 } else { 1 })) {
                        self.seek_to(to);
                    }
                    return;
                }
                KeyCode::ArrowLeft | KeyCode::ArrowRight if live => {
                    // lazer: `SeekInDirection(+-5 * UserPlaybackRate)` seconds, within the map's last object
                    let to = (self.map_time() + if code == KeyCode::ArrowLeft { -1.0 } else { 1.0 } * 5.0 * self.rate * 1000.0).clamp(0.0, self.pf.end_ms());
                    self.seek_to(to);
                    return;
                }
                _ => {}
            }
        }
        // The keys stable binds (the user's own bindings, see [`crate::keys`]).
        if code == keys.pause {
            // lazer: HoldButton.OnPressed: with `AlwaysRequireHoldingForPause` the pause waits for `UIHoldActivationDelay` (BeginConfirm), else it is
            // at once (Confirm). Held down, a repeat does not start over.
            if live && crate::play_keys::pause_key_action(crate::settings::require_hold()) == crate::play_keys::PauseKeyAction::BeginHold {
                if !repeat {
                    self.pause_hold.press(self.clock_ms(), crate::settings::hold_delay());
                }
                return;
            }
            // stable: opens the pause menu (Continue, Retry, Back); leaving is from there.
            if live {
                // lazer: Player.Pause (`!IsResuming && PauseCooldownActive` refuses the pause)
                if self.pause_cooldown_active() {
                    return;
                }
                self.hold_confirm = Some(0.0);
            }
            return self.open_pause();
        }
        if code == keys.skip {
            if !repeat {
                self.skip_intro();
            }
            return;
        }
        if code == keys.quick_retry {
            if !repeat && live {
                self.retry_hold.press(self.clock_ms(), crate::settings::hold_delay());
            }
            return;
        }
        if code == keys.frame_limiter {
            if !repeat {
                let next = crate::play_keys::next_frame_limit(crate::settings::frame_limit());
                crate::settings::update(|s| s.frame_limit = next);
                self.notify(format!("frame limiter: {}{}", next.label(), if next == crate::settings::FrameLimit::VSync { " (after a restart)" } else { "" }));
            }
            return;
        }
        if code == keys.disable_mouse {
            if !repeat {
                self.toggle_mouse_buttons();
            }
            return;
        }
        if code == keys.toggle_scoreboard {
            if !repeat {
                self.show_board = !self.show_board;
            }
            return;
        }
        // shortcut: stable's keyScreenshot (F12) has nothing to act on here (no screenshot);
        // keyVolumeIncrease / keyVolumeDecrease (Up, Down) stay the practice AR keys below.
        match code {
            _ if code == keys.increase_offset => self.nudge_beatmap_offset(if self.alt { offsets::FINE_STEP_MS } else { offsets::STEP_MS }),
            _ if code == keys.decrease_offset => self.nudge_beatmap_offset(-(if self.alt { offsets::FINE_STEP_MS } else { offsets::STEP_MS })),
            KeyCode::NumpadAdd => self.nudge_beatmap_offset(if self.alt { offsets::FINE_STEP_MS } else { offsets::STEP_MS }),
            KeyCode::NumpadSubtract => self.nudge_beatmap_offset(-(if self.alt { offsets::FINE_STEP_MS } else { offsets::STEP_MS })),
            KeyCode::ArrowLeft if live => self.seek_by(-SEEK_MS),
            KeyCode::ArrowRight if live => self.seek_by(SEEK_MS),
            KeyCode::BracketLeft => self.set_rate(self.rate - RATE_STEP),
            KeyCode::BracketRight => self.set_rate(self.rate + RATE_STEP),
            KeyCode::F1 if !repeat => self.debug = !self.debug,
            KeyCode::Comma => self.nudge_offset(-1.0),
            KeyCode::Period => self.nudge_offset(1.0),
            KeyCode::KeyI if !repeat => self.set_loop_point(false),
            KeyCode::KeyO if !repeat => self.set_loop_point(true),
            KeyCode::KeyP if !repeat => self.clear_loop(),
            // Each step builds the whole map again, so a held key does not repeat.
            KeyCode::ArrowUp if live && !repeat => self.nudge_difficulty(Knob::Ar, DIFFICULTY_STEP),
            KeyCode::ArrowDown if live && !repeat => self.nudge_difficulty(Knob::Ar, -DIFFICULTY_STEP),
            KeyCode::PageUp if live && !repeat => self.nudge_difficulty(Knob::Cs, DIFFICULTY_STEP),
            KeyCode::PageDown if live && !repeat => self.nudge_difficulty(Knob::Cs, -DIFFICULTY_STEP),
            KeyCode::KeyT if !repeat => self.toggle_pitch(),
            KeyCode::KeyU if !repeat => self.show_ur = !self.show_ur,
            KeyCode::KeyM if !repeat => self.toggle_mouse_buttons(),
            _ => {}
        }
    }

    /// Milliseconds on a steady clock, for the quick-retry hold.
    /// True while lazer's fail animation runs (the gameplay clock has not stopped yet).
    // lazer: Player.cs onFailComplete (`GameplayClockContainer.Stop()` ends the sweep, 2.5 s after `FailAnimationContainer.Start`)
    fn fail_sweep_live(&self) -> bool {
        fail_sweep_live_at(self.screen, self.fail_started.map(|s| s.elapsed()))
    }

    fn clock_ms(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1000.0
    }

    /// Mouse buttons hit or do not hit (stable: `keyDisableMouseButtons`; here also M).
    fn toggle_mouse_buttons(&mut self) {
        self.mouse_buttons = !self.mouse_buttons;
        // lazer: OsuGame / GlobalAction.ToggleGameplayMouseButtons flips the saved OsuSetting.MouseDisableButtons
        let disabled = !self.mouse_buttons;
        crate::settings::update(|s| s.disable_mouse_buttons = disabled);
        // The mouse buttons are where the hardware has them; ones already down are held, not pressed.
        let hw = self.feeder.mouse_hardware();
        self.input.mouse_left = self.mouse_buttons && hw[0];
        self.input.mouse_right = self.mouse_buttons && hw[1];
        self.feeder.hold_through(&self.input);
        self.notify(format!("mouse buttons {}", if self.mouse_buttons { "hit" } else { "do not hit" }));
    }

    /// The skip key: during the intro, to a second before the gameplay start (see [`crate::play_keys::skip_target`]).
    /// Nothing is skipped over, so the play stays a score (`seek_to` would clear that).
    fn skip_intro(&mut self) {
        if self.paused || self.fail_at.is_some() {
            return;
        }
        let first = self.pf.map.objects.first().map(|o| (o.start_time, o.time_preempt));
        if let Some(target) = crate::play_keys::skip_target(first, self.map_time()) {
            let scorable = self.scorable;
            self.seek_to(target);
            self.scorable = scorable;
        }
    }

    /// Z, X, the mouse buttons, Alt and Ctrl count as released (the window lost the focus, or an overlay took the keys);
    /// the quick-retry and pause holds abort, and a replay's Shift fast-forward gives its rate back.
    // lazer: Player.updatePauseOnFocusLostState's focus loss: the framework releases every held key, so the hold
    // overlays abort their confirm (`HoldToConfirmContainer.AbortConfirm`) and no key stays down over the alt-tab.
    fn forget_held_keys(&mut self) {
        self.input.z = false;
        self.input.x = false;
        self.input.mouse_left = false;
        self.input.mouse_right = false;
        self.alt = false;
        self.ctrl = false;
        self.hold_mouse = None;
        if let Some(r) = self.before_fast_forward.take() {
            self.set_rate(r);
        }
        let now = self.clock_ms();
        self.retry_hold.release_with(now, crate::settings::hold_delay());
        self.pause_hold.release_with(now, crate::settings::hold_delay());
        self.resume_cursor = None;
        self.resume_left_down_balance = 0;
        self.resume_left_down_at = None;
        self.feeder.clear_held_before_pause();
        if let Some(m) = self.lazer_play.as_mut() {
            m.release_held_inputs();
        }
    }

    /// An overlay (options, settings) opened over the play: the play pauses through the pause key's own path (`open_pause`), and
    /// the keys held for it count as released, as they do when the window loses the focus.
    pub(crate) fn pause_for_options(&mut self) {
        self.forget_held_keys();
        if (!self.paused && self.screen == PlayPhase::Play) || self.resume_wait {
            // shortcut: lazer keeps the resume target under the settings panel and the panel takes the clicks over it; here the
            // pause menu comes back instead, so a click on the panel never resumes the play behind it. Upgrade when overlays share
            // one input order with the resume target.
            self.open_pause();
        }
    }

    /// Esc during a play: the pause menu.
    fn open_pause(&mut self) {
        if !self.paused {
            self.toggle_pause();
        }
        self.screen = PlayPhase::Pause;
        self.sel = 0;
        self.resume_wait = false;
        self.resume_cursor = None;
        if self.lazer_overlays() {
            // lazer: Player.Pause shows the PauseOverlay (CancelResume hides the resume overlay)
            let (retries, info) = (self.lazer_retries(), self.lazer_play_info());
            if let Some(m) = self.lazer_play.as_mut() {
                m.show_pause(retries, info);
            }
        }
        if let Some(w) = &self.window {
            w.set_cursor_visible(true);
        }
    }

    /// Whether the play is in a break at its current time.
    // lazer: BreakTracker.IsBreakTime (`Player.IsBreakTime`)
    fn in_break(&mut self) -> bool {
        let t = self.map_time();
        self.pf.is_break_time(t)
    }

    /// Whether a pause now would fall inside the cooldown after the last pause.
    // lazer: Player.PauseCooldownActive (the `Playing` state excludes breaks, replays and a failed or passed play)
    fn pause_cooldown_active(&mut self) -> bool {
        let t = self.map_time();
        let playing = self.screen == PlayPhase::Play && self.replay.is_none() && self.fail_at.is_none() && !self.pf.is_break_time(t);
        pause_cooldown_active_at(playing, self.last_pause_at, t)
    }

    /// A focus-loss pause that had to wait (a break, or the pause cooldown) happens as soon as it may.
    // lazer: Player.updatePauseOnFocusLostState (`if (!paused) Scheduler.AddOnce(updatePauseOnFocusLostState)`)
    fn tick_focus_pause(&mut self) {
        if !self.focus_pause_pending {
            return;
        }
        if self.paused || self.screen != PlayPhase::Play {
            self.focus_pause_pending = false;
            return;
        }
        if self.in_break() || self.pause_cooldown_active() {
            return;
        }
        self.focus_pause_pending = false;
        if self.lazer_overlays() {
            self.open_pause();
        } else {
            self.toggle_pause();
            self.notify("paused: the window lost the focus");
        }
    }

    /// Presentation=Lazer with the menu's lazer screens: the pause, fail and resume overlays are lazer's (built on first use).
    fn lazer_overlays(&mut self) -> bool {
        if !self.lazer_results() {
            return false;
        }
        if self.lazer_play.is_none() {
            let (Some(assets), Some(r)) = (crate::skin::asset_dir(), self.renderer.as_ref()) else { return false };
            let (w, h) = r.size();
            let started = Instant::now();
            let fonts = match crate::lazer_select::read_fonts(&assets) {
                Ok(f) => f,
                Err(e) => {
                    crate::diag_warn!("lazer overlays: {e}");
                    return false;
                }
            };
            // FontAwesome.Solid.Download: the glyph of the fail overlay's save button
            let icon = osu_ui::icons::IconStore::load(&assets).ok().and_then(|mut s| s.solid('\u{f019}'));
            let cursor_skin = self.lazer_field.as_ref().map(|f| (f.skin_is_triangles(), f.legacy_skin()));
            self.lazer_play = Some(crate::lazer_play::PlayMenus::new(fonts, &assets, [w as f32, h as f32], icon, cursor_skin));
            println!("timing: lazer pause and fail overlays built in {:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
        }
        true
    }

    /// A lazer overlay owns the keys and the pointer now (the pause, fail or resume overlay, or the fail animation before the overlay).
    fn lazer_overlay_up(&self) -> bool {
        self.screen != PlayPhase::Play && self.lazer_play.as_ref().is_some_and(|m| m.is_active() || (self.screen == PlayPhase::Fail && self.fail_started.is_some()))
    }

    /// lazer: `Player.RestartCount`.
    fn lazer_retries(&self) -> i32 {
        self.stats.d.restarts as i32
    }

    /// lazer: GameplayMenuOverlay.updateInfoText's inputs (`getSongProgress`, the score processor's accuracy).
    fn lazer_play_info(&self) -> osu_lazer::overlay::PlayInfo {
        let first = self.pf.first_hit_ms();
        let length = self.pf.end_ms() - first;
        let progress = if length == 0.0 { 0 } else { ((self.map_time() - first) / length * 100.0).clamp(0.0, 100.0) as i32 };
        osu_lazer::overlay::PlayInfo { progress: Some(progress), accuracy: Some(self.judge.snapshot().map_or(0.0, |s| s.accuracy)) }
    }

    /// Continue on the pause overlay: `Player.Resume` -> `DrawableRuleset.RequestResume`. The orange cursor asks for a click where the gameplay
    /// cursor was; without a mouse cursor in the window (autoplay, a replay, the pointer outside) the play goes on at once.
    fn begin_resume(&mut self) {
        let size = self.renderer.as_ref().map(RenderHost::size);
        let at = self.renderer.as_ref().map(|r| r.playfield_to_screen(self.input.cursor));
        // lazer: Player.Resume: a break resumes at once (`breakTracker.IsBreakTime` -> completeResume), without the orange cursor
        let in_break = self.pf.is_break_time(self.map_time());
        if let (Some((w, h)), Some(at), true) = (size, at, self.play && self.replay.is_none() && !self.args.auto && self.input.mouse_seen && !in_break) {
            let inside = at[0] >= 0.0 && at[1] >= 0.0 && at[0] <= w as f32 && at[1] <= h as f32;
            if inside && self.lazer_play.is_some() {
                let scale = self.gameplay_cursor_scale();
                let held = [
                    self.input.z,
                    self.input.x,
                    self.mouse_buttons && self.input.mouse_left,
                    self.mouse_buttons && self.input.mouse_right,
                ];
                self.resume_wait = true;
                self.resume_cursor = None;
                if let Some(m) = self.lazer_play.as_mut() {
                    m.show_resume(at, self.pointer, scale, held);
                }
                if let Some(w) = &self.window {
                    w.set_cursor_visible(false);
                }
                return;
            }
        }
        self.close_menu();
    }

    /// One frame of lazer's overlays: the fail overlay after the fail animation, the buttons' answers.
    fn tick_lazer_overlays(&mut self) {
        let Some(mut m) = self.lazer_play.take() else { return };
        if self.screen == PlayPhase::Fail
            && !m.fail_visible()
            && self.fail_started.is_some_and(|s| s.elapsed() >= Duration::from_millis(2500))
        {
            // FailAnimationContainer.OnComplete -> Player.onFailComplete: failOverlay.Show()
            m.show_fail(self.lazer_retries(), self.lazer_play_info());
        }
        let mut events = std::mem::take(&mut self.play_menu_events);
        events.clear();
        if m.needs_frame() {
            m.frame_into(&self.audio, &mut events);
        }
        self.play_menu_events = events;
        self.lazer_play = Some(m);
        for i in 0..self.play_menu_events.len() {
            use crate::lazer_play::PlayMenuEvent;
            match self.play_menu_events[i] {
                PlayMenuEvent::Resume => self.begin_resume(),
                PlayMenuEvent::ResumeConfirmed(_btn) => {
                    self.close_menu();
                }
                // `Player.Restart` through the loader (lazer: a new `PlayerLoader` with the same beatmap)
                PlayMenuEvent::Retry => self.finish(PlayEnd::Retry),
                // `PerformExit`
                PlayMenuEvent::Quit => self.finish(PlayEnd::Esc),
            }
        }
    }

    /// One frame of lazer's replay overlay (built on first use) and what its buttons chose.
    fn tick_replay_overlay(&mut self) {
        use osu_lazer::replay_overlay::{seek_target, ReplayOverlayEvent};
        if self.replay.is_none() || !self.play || !matches!(self.screen, PlayPhase::Play | PlayPhase::Pause) || !crate::lazer_select::wanted() {
            return;
        }
        if self.replay_menus.is_none() {
            let (Some(assets), Some(r), Some(message)) = (crate::skin::asset_dir(), self.renderer.as_ref(), self.replay_message.as_ref()) else { return };
            let (w, h) = r.size();
            let fonts = match crate::lazer_select::read_fonts(&assets) {
                Ok(f) => f,
                Err(e) => {
                    crate::diag_warn!("replay overlay: {e}");
                    self.replay_message = None;
                    return;
                }
            };
            // lazer: OsuSetting.ReplaySettingsOverlay
            self.replay_menus = Some(crate::lazer_replay::ReplayMenus::new(fonts, &assets, [w as f32, h as f32], message, crate::settings::replay_overlay()));
        }
        let Some(mut m) = self.replay_menus.take() else { return };
        m.sync(self.rate, self.paused);
        m.set_settings_visible(crate::settings::replay_overlay());
        let events = m.frame(self.lazer_hud.as_ref().and_then(|h| h.top_right_bottom()));
        self.replay_menus = Some(m);
        if self.screen != PlayPhase::Play {
            return;
        }
        for e in events {
            match e {
                // lazer: ReplayPlayer.SeekInDirection
                ReplayOverlayEvent::Seek(a) => {
                    let to = seek_target(self.map_time(), a, self.pf.end_ms());
                    self.seek_to(to);
                }
                // lazer: ReplayPlayer.StepFrame: stops the clock, then seeks to the neighbouring frame
                ReplayOverlayEvent::Step(d) => {
                    if !self.paused {
                        self.toggle_pause();
                    }
                    let t = self.map_time();
                    if let Some(to) = self.replay.as_ref().and_then(|r| r.step_frame_time(t, d)) {
                        self.seek_to(to);
                    }
                }
                ReplayOverlayEvent::TogglePause => self.toggle_pause(),
                // `UserPlaybackRate`: the practice speed path
                ReplayOverlayEvent::Rate(r) => self.set_rate(r),
            }
        }
    }

    /// A key while a lazer overlay is up. True when the overlay took it.
    fn lazer_overlay_key(&mut self, code: KeyCode, pressed: bool, repeat: bool) -> bool {
        use crate::lazer_play::{route_overlay_key, OverlayKeyAction, OverlayKeyState};
        // lazer: HotkeyRetryOverlay.OnPressed/OnReleased is a child of the gameplay clock and stays live while the fail
        // animation runs (`Player.onFailComplete` stops the clock only after its 2.5 s); `route_overlay_key` would
        // consume the quick-retry key here because the sweep counts as the overlay being up. Let the press and the
        // release through to the retry hold instead (Escape and the pause key keep their ShowFailNow path).
        let keys = crate::keys::active();
        if self.fail_sweep_live()
            && code == keys.quick_retry
            && code != KeyCode::Escape
            && code != keys.pause
            && self.lazer_play.as_ref().is_some_and(|m| !m.is_active())
        {
            if !pressed && let Some(m) = self.lazer_play.as_mut() {
                m.key(code, false);
            }
            return false;
        }
        let state = OverlayKeyState {
            overlay_up: self.lazer_overlay_up(),
            resume_wait: self.resume_wait,
            in_pause_phase: self.screen == PlayPhase::Pause,
            pause_key: crate::keys::active().pause,
            fail_animating: self.screen == PlayPhase::Fail && self.fail_started.is_some() && !self.lazer_play.as_ref().is_some_and(|m| m.fail_visible()),
        };
        match route_overlay_key(self.lazer_play.as_mut(), state, code, pressed, repeat) {
            OverlayKeyAction::PassThrough => false,
            OverlayKeyAction::Consumed => true,
            OverlayKeyAction::CancelResumeToPause => {
                self.open_pause();
                true
            }
            OverlayKeyAction::ShowFailNow => {
                // Player.OnExiting: the fail animation completes and the overlay shows (`tick_lazer_overlays` waits 2500 ms)
                self.fail_started = Some(Instant::now() - Duration::from_millis(2500));
                true
            }
        }
    }

    fn close_menu(&mut self) {
        if let Some(m) = self.lazer_play.as_mut() {
            m.hide_all();
        }
        self.resume_wait = false;
        if self.resume_left_down_balance < 0 {
            self.resume_left_down_balance = 0;
            self.resume_left_down_at = None;
        }
        // With an orange-cursor resume the cursor synced while it was up; a plain Continue (no resume cursor)
        // syncs to the real pointer here instead, so the first hit after resuming is where the mouse is.
        let synced_cursor = self.resume_cursor.take().or_else(|| {
            self.input.mouse_seen.then(|| self.renderer.as_ref().map(|r| r.screen_to_playfield(self.pointer))).flatten()
        });
        if self.screen == PlayPhase::Pause && self.paused {
            if let Some(c) = synced_cursor {
                // lazer: osu-framework PassThroughInputManager.syncMousePosition
                self.input.cursor = c;
                self.input.mouse_seen = true;
            }
            self.toggle_pause();
        }
        self.screen = PlayPhase::Play;
        if let Some(w) = &self.window {
            w.set_cursor_visible(!self.hides_cursor());
        }
    }

    fn choose(&mut self, c: crate::screens::Choice) {
        use crate::screens::Choice;
        match c {
            Choice::Continue => self.close_menu(),
            Choice::Retry => {
                self.restart();
                self.close_menu();
            }
            Choice::Back => {
                self.finish(PlayEnd::Esc);
            }
        }
    }

    fn menu_kind(&self) -> Option<crate::screens::PauseKind> {
        match self.screen {
            PlayPhase::Pause => Some(crate::screens::PauseKind::Pause),
            PlayPhase::Fail => Some(crate::screens::PauseKind::Fail),
            _ => None,
        }
    }

    /// Keys while the pause, fail or results screen is up. A repeat of the held Escape or pause key is
    /// ignored: it would close the pause menu and a further repeat open it again, flickering it.
    fn menu_key(&mut self, code: KeyCode, repeat: bool) {
        let Some(kind) = self.menu_kind() else {
            // Results.
            match results_key(crate::settings::controls(), code, crate::keys::active().quick_retry) {
                Some(ResultsKey::Back) => {
                    self.finish(PlayEnd::Finished);
                }
                Some(ResultsKey::Retry) => {
                    self.restart();
                    self.close_menu();
                }
                Some(ResultsKey::RetryHold) => self.retry_hold.press(self.clock_ms(), crate::settings::hold_delay()),
                None => {}
            }
            return;
        };
        let n = kind.choices().len();
        match code {
            KeyCode::ArrowUp => self.sel = (self.sel + n - 1) % n,
            KeyCode::ArrowDown => self.sel = (self.sel + 1) % n,
            KeyCode::Enter => self.choose(kind.choices()[self.sel]),
            KeyCode::KeyR if overlay_retry_key(crate::settings::controls()) => self.choose(crate::screens::Choice::Retry),
            code if !repeat && (code == KeyCode::Escape || code == crate::keys::active().pause) => {
                if kind == crate::screens::PauseKind::Pause {
                    self.close_menu();
                } else {
                    self.choose(crate::screens::Choice::Back);
                }
            }
            _ => {}
        }
    }

    fn menu_click(&mut self) {
        let Some(r) = self.renderer.as_ref() else { return };
        let (w, h) = r.size();
        let v = crate::screens::View::new(w as f32, h as f32);
        let [px, py] = self.pointer;
        match self.menu_kind() {
            Some(kind) => {
                if let Some(i) = crate::screens::hit_choice(&v, kind, px, py) {
                    self.choose(kind.choices()[i]);
                }
            }
            None => {
                if self.ui.as_ref().is_some_and(|ui| ui.skin_results) && !self.args.auto && crate::screens::retry_rect(&v).contains(px, py) {
                    self.restart();
                    self.close_menu();
                } else if self.ui.as_ref().map_or_else(|| crate::screens::back_rect(&v), |ui| crate::screens::back_hit(ui, &v)).contains(px, py) {
                    self.finish(PlayEnd::Finished);
                }
            }
        }
    }

    /// Presses the `--play-keys` that are due.
    fn scripted_keys(&mut self) {
        let elapsed = self.start.elapsed().as_secs_f64();
        while let Some((t, name)) = self.args.play_keys.get(self.key_next).cloned() {
            if elapsed < t {
                break;
            }
            self.key_next += 1;
            let code = match name.as_str() {
                "esc" | "escape" => KeyCode::Escape,
                "enter" => KeyCode::Enter,
                "up" => KeyCode::ArrowUp,
                "down" => KeyCode::ArrowDown,
                "r" => KeyCode::KeyR,
                // test only: the frame on screen is saved (F12's screenshot)
                "shot" => {
                    crate::screenshot::request();
                    continue;
                }
                "space" => KeyCode::Space,
                "t" => KeyCode::KeyT,
                "i" => KeyCode::KeyI,
                "o" => KeyCode::KeyO,
                "p" => KeyCode::KeyP,
                "left" => KeyCode::ArrowLeft,
                "right" => KeyCode::ArrowRight,
                "pageup" => KeyCode::PageUp,
                "pagedown" => KeyCode::PageDown,
                // Alt and Plus or Minus: the beatmap offset.
                "altplus" | "altminus" => {
                    println!("play-keys: {name} at {elapsed:.1} s");
                    self.alt = true;
                    self.key(if name == "altplus" { KeyCode::Equal } else { KeyCode::Minus }, true, false);
                    self.alt = false;
                    continue;
                }
                other => {
                    crate::diag_warn!("--play-keys: unknown key {other:?}");
                    continue;
                }
            };
            println!("play-keys: {name} at {elapsed:.1} s");
            self.key(code, true, false);
            if let Some(m) = self.lazer_play.as_mut() {
                // the script has no release: the overlays get one
                m.key(code, false);
            }
        }
    }

    /// The frame-rate cap: when the frame just started was due, the one after it is due a period later.
    fn schedule_next_frame(&mut self) {
        if let Some(cap) = self.args.fps_cap.filter(|c| *c > 0.0) {
            let period = Duration::from_secs_f64(1.0 / cap);
            if self.args.blocking_pace {
                // The old pacing, for comparison: sleep, then spin, inside the handler.
                let target = self.next_frame;
                let left = target.saturating_duration_since(Instant::now());
                if left > Duration::from_millis(2) {
                    std::thread::sleep(left - Duration::from_millis(1));
                }
                while Instant::now() < target {
                    std::hint::spin_loop();
                }
                self.next_frame = (target + period).max(Instant::now());
                return;
            }
            self.next_frame = (self.next_frame + period).max(Instant::now());
        }
    }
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
        if let Some(limit) = self.args.exit_after
            && self.start.elapsed().as_secs_f64() >= limit
        {
            self.done = true;
            self.finish(PlayEnd::ExitAfter);
            return;
        }
        self.schedule_next_frame();
        // On the single-thread path, the swap chain's wait (frame latency, vsync) happens here, before input and the
        // clock are read: the frame is then drawn from data as fresh as it can be and presented as soon as it is
        // composed. On the render-thread path, the render thread calls acquire() itself while we build the next frame.
        let image = match self.renderer.as_ref() {
            Some(RenderHost::Direct(r)) => match r.acquire() {
                Ok(f) => Some(f),
                Err(e) => {
                    crate::diag_warn!("render error: {e}");
                    self.finish(PlayEnd::Closed);
                    return;
                }
            },
            Some(RenderHost::Threaded(_)) | None => None,
        };
        self.scripted_keys();
        self.tick_lazer_overlays();
        self.tick_replay_overlay();
        // Hold to retry: the restart comes once the key has been held for lazer's hold time.
        let hold_now = self.clock_ms();
        // The results screen of the stable look takes the hold too (lazer: `HotkeyRetryOverlay` of the results screen).
        let on_results = self.screen == PlayPhase::Results && !self.lazer_results();
        let retry_holdable = self.screen == PlayPhase::Play || on_results || self.fail_sweep_live();
        if tick_retry_hold(&mut self.retry_hold, retry_holdable, hold_now) {
            self.restart();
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
        self.audio.set_volumes(self.settings.master, self.settings.music, crate::track_fx::effects_gain());
        // Presses that Windows reported since the last look are judged at their own times before the frame's pass.
        self.drain_input();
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
        if self.replay.is_some() {
            // A replay is fed pass by pass, the way lazer's frame stability runs it: a pass for each replay frame met on
            // the way and a last one at `t`, the cursor interpolated between the frames around each. Nothing while paused.
            // Past the last frame the cursor stays where it was and the passes go on to `t`, so the objects after it are
            // judged (missed) and the result comes.
            if !self.paused && !self.practice_entry.holding {
                let mut passes = std::mem::take(&mut self.replay_passes);
                passes.clear();
                if let Some(r) = self.replay.as_mut() {
                    r.advance(t, |f| passes.push(*f));
                }
                for f in &passes {
                    self.input = Replay::input_of(f);
                    // lazer: the replay's input handler moves the mouse for every replay frame it passes; the Flashlight sees
                    // `FLASHLIGHT_EVENTS_PER_PASS` events for each (PROVEN by fit against `ui-tree player --mods FL`, see the capture)
                    // framework: MousePositionAbsoluteInput makes a move only when the position changes, so a parked replay cursor makes none
                    // shortcut: the passes of one redraw reach the light in one update over the whole redraw's elapsed time (lazer advances its
                    // clock per pass), so with many passes a frame the light trails a little less; upgrade by updating the light per pass
                    if let Some(lf) = self.lazer_field.as_mut()
                        && lf.replay_cursor_moved(self.input.cursor)
                    {
                        for _ in 0..osu_lazer::playfield::capture::FLASHLIGHT_EVENTS_PER_PASS {
                            lf.push_cursor_move(self.input.cursor);
                        }
                    }
                    let counting = self.pf.keys_counting(f.time);
                    self.key_overlay.observe_counting(&self.input, f.time, counting);
                    self.judge.replay_frame(f.time, &self.input, t);
                    self.trail.push(f.time, self.input.cursor);
                    self.play_sounds();
                }
                self.replay_passes = passes;
            }
        } else {
            // A live play's cursor starts where the pointer is (carried over from song select) and moves only with input; the auto
            // cursor along the objects is for Auto and the offscreen paths.
            if !self.input.mouse_seen && self.play && !self.args.auto && self.screen == PlayPhase::Play {
                let at = match self.renderer.as_ref() {
                    Some(r) if self.pointer != [0.0, 0.0] => r.screen_to_playfield(self.pointer),
                    _ => crate::cursor::CENTRE,
                };
                self.input.seed_pointer(at);
            }
            if !self.practice_entry.holding {
                self.feeder.frame(self.judge.as_mut(), &self.input, t);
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
        if (self.args.mods.assist.accuracy_challenge.is_some_and(|a| a.restart) || self.args.extras.restart_on_fail) && self.fail_at.is_none() && self.judge.is_failed() {
            self.restart();
        }
        // `--fail`: the play stops where lazer's health runs out.
        if self.args.enforce_fail() && self.fail_at.is_none() && self.judge.is_failed() {
            let at = self.judge.would_fail().map_or(t, |f| f.time);
            self.fail_at = Some(at);
            if self.lazer_results() {
                // lazer: FailAnimationContainer.Start: the track keeps playing while its frequency runs down (the clock follows it
                // and stops at the end), through the low-pass and high-pass filters at half volume.
                self.audio.start_fail_effect();
            } else {
                self.audio.pause();
            }
            self.paused = true;
            self.judge.set_paused(true);
            self.play_sounds();
            crate::diag::set_live(Some(self.diag_record("failed")));
            println!("failed at {:.1} s (judgement {}); R restarts", at / 1000.0, self.judge.would_fail().map_or(0, |f| f.judgement));
            if let Some(sm) = self.judge.snapshot() {
                self.save_score(&sm, true);
            }
            self.screen = PlayPhase::Fail;
            self.sel = 0;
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
            if let Some(w) = &self.window {
                w.set_cursor_visible(true);
            }
        }
        // The section loop: at point B the play goes back to a little before point A.
        if self.fail_at.is_none()
            && !self.paused
            && !self.practice_entry.holding
            && let Some(target) = self.section.check_settled(t, self.judge.as_ref(), self.lead_in, &self.pf.map)
        {
            self.stats.loop_jumps += 1;
            self.seek_to(target);
            t = target;
            let n = self.section.attempts;
            self.notify(format!("attempt {n}"));
        }
        if self.play && self.replay.is_none() && self.input.mouse_seen {
            self.trail.push(t, self.input.cursor);
        }
        let lazer_results = self.lazer_results();
        let open_ms = if lazer_results { LAZER_RESULTS_DELAY_MS } else { RESULTS_OPEN_MS };
        if results_due_after(self.play, self.result_shown, self.fail_at.is_some(), t, self.pf.end_ms(), self.rate, open_ms)
            && let Some(s) = self.judge.summary()
        {
            self.result_shown = true;
            if lazer_results {
                // lazer: Player.cs Player.progressToResults queues Results once the delay and score preparation finish.
                s.print(&self.title);
                let rec = self.save_score(&s, false);
                self.results_handoff = Some(crate::lazer_flow::ResultsHandoff {
                    record: rec,
                    map_bytes: Some(Arc::clone(&self.osu_bytes)),
                    hits: s.hit_errors.iter().map(|h| (h.time_ms, h.error_ms)).collect(),
                    events: s.hit_events.to_vec(),
                    od: f64::from(self.pf.map.difficulty.od),
                    auto: self.args.auto,
                });
                self.result = Some(s);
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
                self.screen = PlayPhase::Results;
                crate::diag::set_live(Some(self.diag_record("results")));
                if let Some(w) = &self.window {
                    w.set_cursor_visible(true);
                }
            }
        }
        if self.background_rx.is_some()
            && let Some(mut r) = self.renderer.take()
        {
            self.upload_background(&mut r);
            self.renderer = Some(r);
        }
        self.poll_prewarm();
        let mut practice = self.practice_view();
        // lazer's overlays say paused and failed themselves
        let lazer_menus = self.lazer_play.is_some() && self.lazer_results();
        if lazer_menus {
            practice.failed = None;
        }
        if self.board_ver != crate::scores::version() {
            self.board_ver = crate::scores::version();
            self.board_scores = crate::scores::board_for(&self.md5).into();
        }
        let mod_list = self.mod_list;
        let kind_now = self.menu_kind();
        let Some(host) = self.renderer.as_mut() else { return };
        // Minimised or hidden on the single-thread path: nothing can be drawn (the play itself went on above).
        if !host.is_threaded() && !image.as_ref().is_some_and(osu_render::Frame::is_drawable) {
            return;
        }
        let (w, h) = host.size();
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
        let elapsed = self.start.elapsed().as_secs_f64() * 1000.0;
        let (scale, alpha) = if lazer_results { crate::frame::player_entry(elapsed) } else { (1.0, 1.0) };
        let player = crate::frame::PlayerTransform { scale, alpha };
        // Apply the entry transform before the normal cache refresh and trail/particle geometry generation.
        let drawable_player = player.for_tree_update();
        if let Some(f) = self.lazer_field.as_mut() {
            let started = Instant::now();
            let (cursor, left, right) = crate::lazer_field::FieldView::input_of(&self.pf, t, &self.input);
            let break_time = self.pf.is_break_time(t);
            // lazer: ScalingMode.Gameplay places the playfield in the user's rectangle (the HUD stays on the window)
            let field_area = crate::scaling::field_area(info.window);
            f.update_for_player(self.judge.as_mut(), &crate::lazer_field::FieldView { map: &self.pf.map, mesh_id_base: self.pf.slider_id_base(), t, window: field_area.0, origin: field_area.1, cursor, left, right, in_break: break_time }, info.window, drawable_player);
            f.set_cursor_visible(!self.resume_wait);
            f.set_fail_progress(self.fail_started.filter(|_| self.screen == PlayPhase::Fail).map(|s| s.elapsed().as_secs_f64() * 1000.0), t);
            if self.paused {
                f.stop_fountain_sounds();
            }
            let sounds = f.take_fountain_sounds();
            if !sounds.is_empty() && !self.args.mute {
                self.fountain_audio.apply(&self.audio, &sounds);
            }
            self.stats.d.field_us(started.elapsed().as_micros() as u64);
        }
        if let Some(h) = self.lazer_hud.as_mut() {
            // lazer: Player.updateGameplayState (`LocalUserPlayingState.Playing`) and HoldForHUD (Control)
            // a watched replay is never `Playing` (lazer: ReplayPlayer keeps LocalUserPlayingState.NotPlaying)
            let playing = !self.args.auto && self.replay.is_none() && !self.paused && self.fail_at.is_none() && !self.pf.is_break_time(t);
            h.set_leaderboard_state(playing, self.ctrl);
            let view = crate::lazer_hud::PlayView { pf: &self.pf, t, input: &self.input, keys: &self.key_overlay, window: info.window, mods: &self.mods, rate: self.rate, auto: self.args.auto, hold: osu_lazer::hud::hold::HoldFrame { progress: self.pause_hold.progress_with(self.start.elapsed().as_secs_f64() * 1000.0, crate::settings::hold_delay()), pointer: (self.pointer != [0.0, 0.0]).then(|| osu_ui::v2(self.pointer[0], self.pointer[1])), always_show: crate::settings::show_hold_button(), hold_delay: crate::settings::hold_delay(), confirm: self.hold_confirm.take(), blocked: self.paused || self.screen == PlayPhase::Pause } };
            let started = Instant::now();
            h.update_for_player(self.judge.as_mut(), &view, drawable_player, (lazer_results && alpha > 0.0).then_some(elapsed));
            self.stats.d.hud_us(started.elapsed().as_micros() as u64);
        }
        if elapsed >= 2.0 * osu_lazer::player_loader::screen::CONTENT_OUT_DURATION {
            self.outgoing_loader = None;
        }
        let loader = self.outgoing_loader.as_mut().map(|(run, time_at_push)| {
            run.set_transition_time(*time_at_push + elapsed);
            run
        });
        let ctx = DrawCtx { assets: &self.assets, judge: self.judge.as_ref(), legacy: self.legacy.as_ref() };
        let started = Instant::now();
        compose_with_loader(&mut self.scene, &mut self.pf, t, &self.input, &self.trail, &info, &ctx, self.lazer_hud.as_mut(), self.lazer_field.as_mut(), loader, player);
        self.stats.d.compose_us(started.elapsed().as_micros() as u64);
        if self.screen != PlayPhase::Play
            && !(lazer_menus && kind_now.is_some())
            && let Some(ui) = self.ui.as_ref()
        {
            let v = crate::screens::View::new(w as f32, h as f32);
            let [px, py] = self.pointer;
            if let Some(kind) = kind_now {
                let hover = crate::screens::hit_choice(&v, kind, px, py).or(Some(self.sel));
                let text = (kind == crate::screens::PauseKind::Fail).then(|| format!("Failed at {:.1} s", self.fail_at.unwrap_or(t) / 1000.0));
                crate::screens::draw_pause(&mut self.scene, ui, &v, kind, hover, text.as_deref());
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
                let since_open_ms = since_end_ms(t, self.pf.end_ms(), self.rate) - RESULTS_OPEN_MS;
                let rv = crate::screens::ResultView {
                    title: &self.title,
                    creator: &self.creator,
                    played: &self.result_played,
                    summary: sm,
                    rank,
                    mods,
                    life: &self.result_life,
                    geki_katu: self.result_gk,
                    watched: self.args.auto,
                    since_open_ms,
                    attempts: (self.section.attempts > 0).then_some((self.section.attempts, self.section.best.map(|b| b.accuracy))),
                    background: self.background,
                    new_best: self.new_best,
                };
                let back = crate::screens::back_hit(ui, &v).contains(px, py);
                crate::screens::draw_results(&mut self.scene, ui, &v, &rv, back);
            }
        }
        if self.screen == PlayPhase::Play || self.screen == PlayPhase::Pause {
            // lazer: the replay overlay is a child of the gameplay clock container, under the pause overlay
            if let Some(m) = self.replay_menus.as_mut() {
                m.resize(w as f32, h as f32);
                m.draw(&mut self.scene);
            }
        }
        if let Some(m) = self.lazer_play.as_mut() {
            m.resize(w as f32, h as f32);
            m.draw(&mut self.scene);
        }
        // stable: after the last object the picture fades to black, the results open from black.
        if self.play && self.fail_at.is_none() && self.pf.end_ms().is_finite() {
            let black = black_after_end(since_end_ms(t, self.pf.end_ms(), self.rate));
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
        crate::hub::paint_host(&mut self.scene, host, self.screen == PlayPhase::Results);
        match host {
            RenderHost::Direct(r) => {
                let image = image.expect("acquired frame on direct path");
                crate::screenshot::before_frame(r);
                let render_started = Instant::now();
                let rendered = r.render_to(image, &self.scene);
                self.stats.d.render_us(render_started.elapsed().as_micros() as u64);
                crate::screenshot::after_frame(r);
                let presented = rawinput::qpc_now();
                if let Ok(s) = &rendered {
                    crate::hub::feed_gpu(s.gpu_time);
                    self.stats.d.render_phases(s);
                }
                if let Err(e) = rendered {
                    crate::diag_warn!("render error: {e}");
                    self.finish(PlayEnd::Closed);
                }
                if let Some(stamp) = self.stats.pending_stamp.take() {
                    let d = self.qpc.ms_between(stamp, presented);
                    self.stats.present_frames += 1;
                    self.stats.present_delay_sum_ms += d;
                    self.stats.present_delay_max_ms = self.stats.present_delay_max_ms.max(d);
                    self.stats.d.present.record_ms(d);
                }
            }
            RenderHost::Threaded(t) => {
                let capture = crate::screenshot::take_wanted();
                let pending_stamp = self.stats.pending_stamp.take();
                let handover_started = Instant::now();
                let outcome = t.submit(&mut self.scene, pending_stamp, capture);
                self.stats.d.render_us(handover_started.elapsed().as_micros() as u64);
                if let Some(out) = outcome {
                    if out.capture_unsupported {
                        crate::screenshot::report_unsupported();
                    }
                    if let Some(cap) = out.capture {
                        crate::screenshot::spawn_save(cap);
                    }
                    match out.stats {
                        Ok(s) => {
                            crate::hub::feed_gpu(s.gpu_time);
                            self.stats.d.render_phases(&s);
                        }
                        Err(e) => {
                            crate::diag_warn!("render error: {e}");
                            self.finish(PlayEnd::Closed);
                        }
                    }
                    if let Some(stamp) = out.pending_stamp {
                        let d = self.qpc.ms_between(stamp, out.presented_qpc);
                        self.stats.present_frames += 1;
                        self.stats.present_delay_sum_ms += d;
                        self.stats.present_delay_max_ms = self.stats.present_delay_max_ms.max(d);
                        self.stats.d.present.record_ms(d);
                    }
                }
            }
        }
        if self.practice_entry.ready(player) && !self.over {
            self.drain_input();
            self.feeder.hold_through(&self.input);
            self.practice_entry.holding = false;
            if !self.paused && !self.gate.waiting() {
                self.audio.play();
            }
        }
        self.stats.d.frame_work(now.elapsed());
        if !self.first_music_noted
            && let Some(at) = self.pick_at
            && let Some(d) = self.audio.first_music_after(at)
        {
            self.first_music_noted = true;
            println!("timing: first music sample {:.1} ms after the menu pick (written to the device buffer; the device plays it about {:.1} ms later)", d.as_secs_f64() * 1000.0, self.audio.stats().output_delay_ms);
        }
        if !self.first_frame_noted {
            self.first_frame_noted = true;
            if let Some(at) = self.pick_at {
                crate::diag::load_stage("first_frame_ms", at.elapsed().as_secs_f64() * 1000.0);
            }
            match self.pick_at {
                Some(at) => println!("timing: first gameplay frame {:.1} ms after the menu pick (at {:.0} ms of the run)", at.elapsed().as_secs_f64() * 1000.0, crate::hub::since_start_ms()),
                None => println!("timing: first gameplay frame at {:.0} ms of the run", crate::hub::since_start_ms()),
            }
        }
    }

    pub(crate) fn report(&self) {
        let s = &self.stats;
        let n = s.frames.saturating_sub(1).max(1) as f64;
        println!("--- run summary ---");
        println!("frames drawn: {}", s.frames);
        println!(
            "frame time: average {:.3} ms ({:.0} fps), worst {:.3} ms",
            s.sum_frame.as_secs_f64() * 1000.0 / n,
            n / s.sum_frame.as_secs_f64().max(1e-9),
            s.worst_frame.as_secs_f64() * 1000.0
        );
        println!("clock at exit: {:.1} ms (rate {:.2}x, lead-in start {:.0} ms)", self.clock.now_ms(), self.rate, self.lead_in);
        println!(
            "clock went backwards: {} ({} times outside seeks, worst step {:.3} ms{})",
            if s.backwards > 0 { "yes" } else { "no" },
            s.backwards,
            s.worst_back_ms,
            s.first_back_at.map_or(String::new(), |t| format!(", first at clock {t:.1} ms"))
        );
        if let Some(p) = &self.sounds {
            let st = &p.stats;
            let kinds: Vec<String> = crate::sounds::CueKind::all().iter().filter(|k| st.shots[k.index()] > 0).map(|k| format!("{} {}", k.name(), st.shots[k.index()])).collect();
            println!(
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
            Some(r) => println!(
                "input: raw input thread; {} button events judged at their own stamps, stamp to judge: average {:.3} ms, worst {:.3} ms; {} events dropped",
                s.raw_buttons,
                s.raw_delay_sum_ms / s.raw_buttons.max(1) as f64,
                s.raw_delay_max_ms,
                r.dropped().saturating_sub(self.raw_dropped_base)
            ),
            None => println!("input: stamped by winit when the window handled it (no raw input)"),
        }
        if s.present_frames > 0 {
            println!(
                "input to screen: {} frames with a button, raw stamp to the return of the present call: average {:.3} ms, worst {:.3} ms (scan-out comes after this; it is not measured here)",
                s.present_frames,
                s.present_delay_sum_ms / s.present_frames as f64,
                s.present_delay_max_ms
            );
        }
        print_audio_output(&self.audio, "audio output");
        let a = self.audio.stats();
        println!(
            "audio: callbacks {}, max callback gap {:.2} ms, buffer {} frames, re-opened {} times",
            a.callback_count, a.max_callback_gap_ms, a.buffer_frames, s.audio_reopens
        );
        println!("audio: underruns {} (source: {})", a.underruns, a.underrun_source);
        let hl = self.audio.hit_latency();
        if hl.keyed > 0 {
            for (label, value) in crate::latency_view::overlay_rows(&hl) {
                println!("{label}: {value}");
            }
            println!("  (device = Windows-reported; speakers/headphones not included)");
            println!(
                "  device: Windows stream latency {} ms, period {:.2} ms, buffer {:.2} ms",
                a.windows_stream_latency_ms.map_or("n/a".to_string(), |v| format!("{v:.2}")),
                a.period_ms,
                f64::from(a.buffer_frames) / f64::from(a.sample_rate.max(1)) * 1000.0
            );
        }
        println!(
            "practice: {} loop jumps, {} section attempts, {} pitch mode switches, failed {}",
            s.loop_jumps,
            self.section.attempts,
            s.pitch_switches,
            self.fail_at.map_or("no".to_string(), |t| format!("at {:.1} s", t / 1000.0))
        );
        println!(
            "exit reason: {}",
            match self.end {
                PlayEnd::ExitAfter => "--exit-after",
                PlayEnd::Finished => "map finished, back to the menu",
                PlayEnd::Esc if self.from_menu => "Esc, back to the menu",
                PlayEnd::Esc => "Esc",
                PlayEnd::Retry => "retry, through the player loader",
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
        m.insert("skin".into(), json!({ "name": self.stats.d.skin_name, "load_ms": self.stats.d.skin_load_ms }));
        m.insert("load".into(), crate::diag::load_stages());
        m.insert("raw_input".into(), json!(self.raw.is_some()));
        m.insert("music_gate_waits".into(), json!({ "count": waits.saturating_sub(self.stats.d.gate_base.0), "total_ms": ((wait_ms - self.stats.d.gate_base.1) * 1000.0).round() / 1000.0 }));
        m.insert(
            "audio".into(),
            json!({
                "device": a.device_name,
                "path": a.output_path.to_string(),
                "callbacks": a.callback_count,
                "underruns": a.underruns,
                "underrun_source": a.underrun_source,
                "max_callback_gap_ms": (a.max_callback_gap_ms * 1000.0).round() / 1000.0,
                "output_delay_ms": a.output_delay_ms,
                "device_reopens_in_run": a.reopen_count,
                "reopens_in_play": self.stats.audio_reopens,
                "stream_error": a.stream_error.as_ref().map(|e| format!("{e:?}")),
                "sound_one_shots_dropped": self.sounds.as_ref().map(|p| p.stats.dropped),
            }),
        );
        m.insert("audio_latency".into(), crate::latency_view::to_json(&self.audio.hit_latency(), &a));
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
    fn upload_background(&mut self, host: &mut RenderHost) {
        let Some(rx) = self.background_rx.as_ref() else { return };
        let px = match rx.try_recv() {
            Ok(px) => px,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(_) => None,
        };
        self.background_rx = None;
        if let Some(px) = px {
            self.background = self.background_slot.filter(|s| host.with_renderer(|r| r.update_image(s.id, &px, 1280, 720)));
            crate::hub::set_background(self.background);
        }
    }

    /// The play is over for this reason; whoever owns the window takes it from here.
    fn finish(&mut self, end: PlayEnd) {
        self.end = end;
        self.over = true;
    }

    /// Whether the end of the map opens lazer's results screen instead of the legacy one (a play started from the menu under
    /// Presentation=Lazer, with the lazer screens built).
    fn lazer_results(&self) -> bool {
        self.from_menu && self.play && crate::lazer_select::wanted()
    }

    pub(crate) fn retain_loader(&mut self, loader: Option<(crate::lazer_flow::LoaderRun, f64)>) {
        self.outgoing_loader = loader;
    }

    pub(crate) fn take_outgoing_player(&mut self) -> crate::frame::OutgoingPlayer {
        crate::frame::OutgoingPlayer { field: self.lazer_field.take(), hud: self.lazer_hud.take(), since: Instant::now(), cinema: self.pf.cinema }
    }

    /// The score of a play that ended with [`PlayEnd::Results`], for lazer's results screen.
    pub(crate) fn take_results(&mut self) -> Option<crate::lazer_flow::ResultsHandoff> {
        self.results_handoff.take()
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
        if let Some(p) = self.sounds.as_mut() {
            p.stop_all(&self.audio);
        }
        stop_overlay_loops(&self.audio, self.lazer_play.as_mut(), &mut self.fountain_audio);
        // A loader-prepared play that never installed its music never touched the engine's music: what is
        // playing is the menu preview, which Back hands straight back to song select (lazer: `ContentOut`
        // only reopens the loader's filters). An installed play pauses as before.
        if self.pending_music.is_none() {
            self.audio.pause();
        }
        self.release(kit);
    }

    /// [`App::abandon`] for a play replaced by one prepared after it (the loader's toggles changed): the map samples
    /// stay loaded, because the replacement's were loaded after them and `end_play` unloads everything past the skin's.
    pub(crate) fn abandon_keeping_samples(&mut self, kit: &mut Kit) {
        if let Some(p) = self.sounds.as_mut() {
            p.stop_all(&self.audio);
        }
        stop_overlay_loops(&self.audio, self.lazer_play.as_mut(), &mut self.fountain_audio);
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
                Ok(_) => println!("audio: exclusive for the play ({:.0} ms to switch)", t.elapsed().as_secs_f64() * 1000.0),
                Err(e) => crate::session::post_notice(crate::session::exclusive_refused_notice(&e.to_string())),
            }
        }
        crate::session::reset_engine(&self.audio, &self.settings);
        self.audio.install_music(pending.music).map_err(|e| format!("the map's audio cannot be played: {e}"))?;
        self.audio.set_rate(pending.rate);
        self.pitch_kept = match self.audio.set_speed_mode(pending.mode) {
            Ok(()) => pending.mode == SpeedMode::PreservePitch,
            Err(e) => {
                crate::diag_warn!("osu-app: the music pitch mode {:?} was not set: {e}", pending.mode);
                self.audio.speed_mode() == SpeedMode::PreservePitch
            }
        };
        self.audio.seek(pending.audio_first);
        self.clock = self.audio.clock();
        Ok(())
    }

    /// Takes over the window and its renderer and starts the play. The pictures in `kit` are used if they are there
    /// and uploaded (into `kit`) if not. Fails when the skin cannot be drawn.
    pub(crate) fn attach(&mut self, window: Arc<Window>, mut host: RenderHost, kit: &mut Kit) -> Result<(), String> {
        let assets_started = Instant::now();
        self.assets = kit.assets.take().unwrap_or_default();
        let attach_res: Result<(), String> = host.with_renderer(|r| {
            // Under lazer's screens the stable pause, fail and results art is never drawn (see `lazer_menus` in the frame):
            // its pictures (a 64 MB image page and the skin's art) are not loaded then.
            self.ui = kit.ui.take().or_else(|| (!self.lazer_results()).then(|| UiAssets::load(r)));
            if self.background_bytes.is_some() {
                if kit.play_bg.is_none() {
                    kit.play_bg = r.reserve_image(1280, 720).map(|id| osu_menu::Img { id, size: [1280.0, 720.0] });
                }
                self.background_slot = kit.play_bg;
                // Decoded on a thread: the intro fades the picture out even at 100 % dim (stable's look).
                if let Some(bytes) = self.background_bytes.take() {
                    let (tx, rx) = std::sync::mpsc::channel();
                    self.background_rx = Some(rx);
                    let spawned = std::thread::Builder::new().name("bg-decode".into()).spawn(move || {
                        let _ = tx.send(crate::menu_images::prepare(&bytes, 1280, 720));
                    });
                    if spawned.is_err() {
                        self.background_rx = None;
                    }
                }
            }
            for l in kit.skin_stale.drain(..) {
                l.free(r);
            }
            // A map with its own skin gets its own chain (the map's pictures before the user's, `BeatmapSkinProvidingContainer`): the pictures
            // are loaded for that map and dropped with the next play.
            let skin_want = skin_key(self.args.skin.as_deref(), self.map_skin.as_deref());
            if !skin_reusable(kit.skin_for.as_deref(), skin_want.as_deref()) {
                kit.discard_skin();
                for l in kit.skin_stale.drain(..) {
                    l.free(r);
                }
            }
            if kit.skin.is_none() {
                kit.skin_for = skin_want;
                match crate::legacy::load_with_map(r, self.args.skin.as_deref(), self.map_skin.as_deref()) {
                    Ok(crate::legacy::Selection::Legacy(l)) => {
                        println!("skin: {} ({} pictures uploaded, loaded in {:.0} ms)", l.name, l.uploaded, l.load_ms);
                        crate::diag::info("skin_load", format!("{} loaded in {:.0} ms", l.name, l.load_ms));
                        self.stats.d.skin_load_ms = Some(l.load_ms);
                        kit.skin = Some(Some(*l));
                    }
                    Ok(crate::legacy::Selection::Argon) => {
                        println!("skin: Argon");
                        self.stats.d.skin_load_ms = Some(0.0);
                        kit.skin = Some(None);
                    }
                    Err(e) => {
                        crate::diag_warn!("osu-app: {e}");
                        self.skin_failed = true;
                        return Err(e);
                    }
                }
            }
            self.legacy = kit.skin.as_mut().and_then(Option::take);
            self.fountain_audio.load_for_skin(&self.audio, self.args.skin.as_deref());
            self.stats.d.skin_name = Some(self.legacy.as_ref().map_or_else(|| "argon".to_string(), |l| l.name.clone()));
            // The skin is cached across plays: the player's settings, not the skin file's or an earlier play's, rule these.
            if let Some(l) = self.legacy.as_mut() {
                let s = crate::settings::current();
                l.cursor_size = s.cursor_size;
                l.auto_cursor_size = s.auto_cursor_size;
                l.hit_lighting = s.hit_lighting;
            }
            match &self.legacy {
                Some(l) => {
                    let (mode, life) = l.trail_mode();
                    self.trail.set_mode(mode, life);
                }
                None => self.trail.set_mode(crate::cursor::TrailMode::Spaced { interval: crate::cursor::argon_interval(self.gameplay_cursor_scale()), avoid_near_cursor: false }, 300.0),
            }
            let argon_started = Instant::now();
            r.prewarm_new_ui_images(|r| {
                self.attach_lazer_hud(kit, r);
                self.attach_lazer_field(kit, r);
            });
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
            println!("startup: play attach: pictures of the play {assets_ms:.1} ms, whole attach {:.1} ms", assets_started.elapsed().as_secs_f64() * 1000.0);
            crate::diag::load_stage("attach_ms", assets_started.elapsed().as_secs_f64() * 1000.0);
            // The play's own colour behind everything (100 % dim: black), so the frame needs no full-screen quad.
            r.set_clear_color(BLACK);
            let settle_started = Instant::now();
            r.settle();
            println!("startup: play attach: settled the renderer in {:.1} ms", settle_started.elapsed().as_secs_f64() * 1000.0);
            Ok(())
        });
        if let Err(e) = attach_res {
            // The owner takes the window and renderer back with `detach` and shows the menu again.
            self.renderer = Some(host);
            self.window = Some(window);
            return Err(e);
        }
        if let Some(l) = &self.legacy {
            self.pf.recolour(l);
        }
        if self.hides_cursor() {
            // The system cursor is replaced by the game's own.
            window.set_cursor_visible(false);
        }
        if let (Some(raw), Some(id)) = (self.raw.as_ref(), rawinput::window_id(&window)) {
            raw.set_window(id);
        }
        self.renderer = Some(host);
        self.window = Some(window);
        self.poll_prewarm();
        // lazer: Player.StartGameplay starts at MasterGameplayClockContainer.StartTime, with its normal lead-in.
        // A forced practice start skips that lead-in. Hold its clock and inputs until a visible frame is submitted.
        self.practice_entry.holding &= self.lazer_results();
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

    /// Presentation=Lazer: this play draws lazer's HUD (the layout of the Argon or Triangles skin, or `LegacySkin`'s for a file skin).
    /// Its fonts and textures are loaded on the first such play of the run and kept in `kit`; each play builds only its node tree.
    fn attach_lazer_hud(&mut self, kit: &mut Kit, r: &mut osu_render::Renderer) {
        self.lazer_hud = None;
        let Some(skin) = crate::lazer_hud::choose(crate::settings::presentation(), self.legacy.is_some(), self.args.skin.as_deref()) else { return };
        kit.load_lazer_hud();
        let Some(mut hud) = kit.lazer_hud.take() else { return };
        if skin == osu_lazer::hud::HudSkin::Legacy {
            let name = self.legacy.as_ref().map_or("", |l| l.name.as_str());
            if let Err(e) = hud.load_file_skin(self.args.skin.as_deref(), name, self.map_skin.as_deref()) {
                crate::diag_warn!("osu-app: lazer's HUD for the skin {name} is not available ({e}); the legacy HUD is drawn");
                kit.lazer_hud = Some(hud);
                return;
            }
        } else {
            // the cached HUD still holds the last file skin's pictures; this play does not use them
            hud.clear_file_skin();
        }
        hud.begin_play(skin);
        hud.set_extra_mods(self.args.extras);
        hud.set_map_bytes(Arc::clone(&self.osu_bytes));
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
        // lazer: OsuModBlinds.ApplyToDrawableRuleset (an overlay of the ruleset: above the playfield, under the HUD)
        self.pf.blinds = self.args.extras.blinds.then(|| {
            let first = self.pf.map.objects.first().map(|o| (o.start_time, o.time_preempt));
            osu_lazer::playfield::blinds::Blinds::new(first, self.pf.map.breaks.iter().map(|b| (b.start_time, b.end_time)))
        });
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
    fn attach_lazer_field(&mut self, kit: &mut Kit, r: &mut osu_render::Renderer) {
        self.lazer_field = None;
        if !crate::lazer_field::choose(crate::settings::presentation(), self.legacy.is_some(), self.args.skin.as_deref()) {
            return;
        }
        kit.load_lazer_field();
        let Some(mut field) = kit.lazer_field.take() else { return };
        if let Some(l) = &self.legacy
            && let Err(e) = field.load_file_skin(self.args.skin.as_deref(), &l.name, self.map_skin.as_deref())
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
        // Argon's two spinner samples are known to the field; the other skins' files are measured
        let measured = kind != osu_lazer::argon::SkinKind::Argon;
        field.set_sample_lengths(self.plan.as_deref().filter(|_| measured).map(|p| Arc::new(crate::sounds::spinner_sample_lengths(&self.pf.map, p))));
        field.set_mods(self.pf.map.mods.hidden, self.args.extras);
        field.begin_play();
        r.prewarm_ui_images(field.prewarm_images());
        kit.field_uploaded = field.prewarm_images().len();
        self.lazer_field = Some(field);
    }

    /// Gives the window and renderer back (the play has ended) and puts what was uploaded into `kit`.
    pub(crate) fn detach(&mut self, kit: &mut Kit) -> Option<(Arc<Window>, RenderHost)> {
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
        // The music and the loops stop, the pause menu's and the fountains' too; the engine goes on for the menu (nothing is closed).
        if let Some(p) = self.sounds.as_mut() {
            p.stop_all(&self.audio);
        }
        stop_overlay_loops(&self.audio, self.lazer_play.as_mut(), &mut self.fountain_audio);
        self.audio.pause();
        let (w, mut host) = (self.window.take()?, self.renderer.take()?);
        // The map's slider meshes are not wanted in the menu.
        host.with_renderer(|r| {
            r.clear_slider_meshes();
            r.set_clear_color(crate::game::MENU_BACKGROUND);
        });
        w.set_cursor_visible(true);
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
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.pointer = [position.x as f32, position.y as f32];
                if let Some(m) = self.replay_menus.as_mut() {
                    m.mouse_move(position.x as f32, position.y as f32);
                }
                if self.screen != PlayPhase::Play && !self.resume_wait {
                    if self.lazer_overlay_up()
                        && let Some(m) = self.lazer_play.as_mut()
                    {
                        m.mouse_move(position.x as f32, position.y as f32);
                    }
                    return;
                }
                if self.raw.is_none()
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
                let (n, precise) = match delta {
                    MouseScrollDelta::LineDelta(_, y) => (y, false),
                    MouseScrollDelta::PixelDelta(p) => (p.y as f32 / 40.0, true),
                };
                let paused = self.screen != PlayPhase::Play;
                if n != 0.0 && (paused || !crate::settings::mouse_disable_wheel()) {
                    let window = self.renderer.as_ref().map_or([1280.0, 720.0], |r| {
                        let (w, h) = r.size();
                        [w as f32, h as f32]
                    });
                    crate::lazer_volume::adjust(osu_lazer::volume::VolumeAction::IncreaseVolume, n, precise, window);
                }
            }
            WindowEvent::Focused(false) => {
                // The play waits while another window has the focus; held keys cannot be released from here.
                self.forget_held_keys();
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
                } else if !self.paused {
                    self.toggle_pause();
                    self.notify("paused: the window lost the focus");
                }
            }
            WindowEvent::Focused(true) => {
                self.focus_pause_pending = false;
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.handle_winit_mouse_input(button, state == ElementState::Pressed, self.raw.is_some());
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

    fn pointer_in_client_area(&self) -> bool {
        let [x, y] = self.pointer;
        if x < 0.0 || y < 0.0 {
            return false;
        }
        self.renderer.as_ref().is_none_or(|r| {
            let (w, h) = r.size();
            x < w as f32 && y < h as f32
        })
    }

    fn handle_winit_mouse_input(&mut self, button: MouseButton, down: bool, raw_active: bool) {
        let which = match button {
            MouseButton::Left => Button::MouseLeft,
            MouseButton::Right => Button::MouseRight,
            _ => return,
        };
        if which == Button::MouseLeft && down {
            if self.resume_left_down_balance > 0
                && self.resume_left_down_at.is_some_and(|at| at.elapsed() > std::time::Duration::from_millis(250))
            {
                self.resume_left_down_balance = 0;
                self.resume_left_down_at = None;
            }
            if raw_active && self.resume_wait {
                self.resume_left_down_balance -= 1;
                if self.resume_left_down_balance <= 0 {
                    self.resume_left_down_at = None;
                }
            } else if self.resume_left_down_balance > 0 {
                self.resume_left_down_balance -= 1;
                if self.resume_left_down_balance <= 0 {
                    self.resume_left_down_at = None;
                }
                return;
            }
        }
        if let Some(m) = self.replay_menus.as_mut() {
            m.mouse_button(
                match button {
                    MouseButton::Left => osu_ui::MouseButton::Left,
                    MouseButton::Right => osu_ui::MouseButton::Right,
                    _ => osu_ui::MouseButton::Middle,
                },
                down,
            );
        }
        let lazer_up = self.lazer_overlay_up();
        if lazer_up && !self.resume_wait && let Some(m) = self.lazer_play.as_mut() {
            m.mouse_button(
                match button {
                    MouseButton::Left => osu_ui::MouseButton::Left,
                    MouseButton::Right => osu_ui::MouseButton::Right,
                    _ => osu_ui::MouseButton::Middle,
                },
                down,
            );
        }
        // The button state follows the hardware on every screen (a release while a menu is up must not be
        // lost). With the raw input thread that thread reports the buttons.
        if !raw_active
            && !hold_mouse_event(self.lazer_hud.as_ref(), self.screen == PlayPhase::Play, self.pointer, &mut self.pause_hold, &mut self.hold_mouse, (self.input.mouse_left, self.input.mouse_right), self.start.elapsed().as_secs_f64() * 1000.0, which, down)
        {
            self.winit_event(InputKind::Button { button: which, down });
            if which == Button::MouseLeft && down && self.resume_left_down_balance > 0 {
                self.resume_left_down_balance -= 1;
                if self.resume_left_down_balance <= 0 {
                    self.resume_left_down_at = None;
                }
                return;
            }
        }
        // lazer: `SkipOverlay`'s button: a click on it skips the intro (the same skip as the skip key)
        if down && which == Button::MouseLeft && self.screen == PlayPhase::Play && self.lazer_hud.as_ref().is_some_and(|h| h.skip_button_hit(self.pointer)) {
            self.skip_intro();
        }
        if down && which == Button::MouseLeft && self.screen != PlayPhase::Play && !self.resume_wait && !lazer_up {
            self.menu_click();
        }
    }

    /// The input thread has something: it is judged now, not at the next frame.
    pub(crate) fn user_event(&mut self) {
        self.drain_input();
    }

    /// Decides when the next frame is drawn. The event thread never sleeps inside a handler: with a frame-rate cap it
    /// waits in the event loop (`WaitUntil`, which any event cuts short) until just before the frame is due, spins the
    /// last 0.3 ms (taking in input the whole time) and then asks for the redraw.
    pub(crate) fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.drain_input();
        let Some(w) = self.window.clone() else { return };
        if self.args.fps_cap.is_some_and(|c| c > 0.0) && !self.args.blocking_pace {
            let now = Instant::now();
            if self.next_frame > now + SPIN {
                el.set_control_flow(ControlFlow::WaitUntil(self.next_frame - SPIN));
                return;
            }
            while Instant::now() < self.next_frame {
                self.drain_input();
                std::hint::spin_loop();
            }
        }
        el.set_control_flow(ControlFlow::Poll);
        w.request_redraw();
    }
}

#[cfg(test)]
mod loader_atlas_tests {
    use super::*;

    #[test]
    fn loader_atlas_prewarms_in_slices_and_skips_unused_fallback_pictures() {
        let dir = crate::skin::asset_dir().expect("lazer assets");
        let hud = crate::lazer_hud::LazerHud::from_parts(crate::lazer_hud::Parts::read(&dir).unwrap());
        let field = crate::lazer_field::LazerField::from_parts(crate::lazer_field::Parts::read(&dir).unwrap());
        let renderer = || pollster::block_on(osu_render::Renderer::new_offscreen(320, 180, osu_render::RenderConfig::default())).unwrap();
        let mut before = renderer();
        let image = hud.prewarm_images()[0];
        before.prewarm_ui_images(&[image]);
        let started = Instant::now();
        let old = Assets::load(&mut before);
        before.prewarm_ui_images(hud.prewarm_images());
        before.prewarm_ui_images(field.prewarm_images());
        let baseline = started.elapsed();
        drop(before);

        let total = hud.prewarm_images().len() + field.prewarm_images().len();
        let mut kit = Kit {
            text_upload: crate::skin::BitmapFont::read(&dir, "Fonts.Torus.Torus-Bold", crate::skin::BitmapFont::CHARSET),
            lazer_hud: Some(hud),
            lazer_field: Some(field),
            ..Kit::default()
        };
        assert!(kit.text_upload.is_some());
        let mut host = RenderHost::new(renderer(), false);
        // Song select has already used the UI pipelines by the time the loader appears.
        host.with_renderer(|r| r.prewarm_ui_images(&[image]));
        let mut frames = 0;
        let mut worst = Duration::ZERO;
        while kit.hud_uploaded + kit.field_uploaded < total || kit.text_upload.is_some() {
            let previous = kit.hud_uploaded + kit.field_uploaded;
            let started = Instant::now();
            kit.prewarm_loader_atlas(&mut host);
            worst = worst.max(started.elapsed());
            frames += 1;
            assert!(frames < 100);
            assert!(kit.hud_uploaded + kit.field_uploaded - previous <= 12);
        }

        let started = Instant::now();
        let mut actual = kit.assets.take().unwrap();
        host.with_renderer(|r| actual.ensure(r, false, false, false));
        let attach = started.elapsed();
        assert!(frames > 1);
        let width = |assets: &Assets| assets.torus_bold.as_ref().unwrap().width("LOOP 1.0s", 16.0, 0.0);
        assert_eq!(width(&actual), width(&old));
        assert!(actual.approach.is_none() && actual.repeat_edge.is_none() && actual.counter.is_none() && actual.blinds_panel.is_none());
        let available = |assets: &Assets| [assets.approach.is_some(), assets.repeat_edge.is_some(), assets.counter.is_some(), assets.blinds_panel.is_some()];
        assert!(available(&old).into_iter().any(|v| v));
        host.with_renderer(|r| actual.ensure(r, true, true, true));
        assert_eq!(available(&actual), available(&old));
        println!("attach pictures and uploads: old {:.3} ms, new remaining {:.3} ms, {frames} loader slices, largest slice {:.3} ms", baseline.as_secs_f64() * 1e3, attach.as_secs_f64() * 1e3, worst.as_secs_f64() * 1e3);
    }
}

// hook (options/overlay): what the options panel changes while a play is up.
impl App {
    /// Gives the play the settings the options panel changed: offset, master and music volume, the frame-rate cap and
    /// the cursor size. (Effect volume, exclusive audio, raw input and the skin start with the next play.)
    pub(crate) fn apply_settings(&mut self, s: &crate::settings::Settings) {
        self.offsets.fixed_ms = self.platform_offset_ms + s.offset_ms;
        if !self.args.mute {
            self.settings.master = s.master;
            self.settings.music = s.music;
            self.audio.set_volumes(self.settings.master, self.settings.music, crate::track_fx::effects_gain());
        }
        self.args.fps_cap = self.args.cap_after_settings(s.fps_cap());
        self.mouse_buttons = !(self.args.no_mouse_buttons || s.disable_mouse_buttons);
        if let Some(l) = self.legacy.as_mut() {
            l.cursor_size = s.cursor_size;
            l.auto_cursor_size = s.auto_cursor_size;
            l.hit_lighting = s.hit_lighting;
            // The smooth trail's spacing depends on the cursor size.
            let (mode, life) = l.trail_mode();
            self.trail.set_mode(mode, life);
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

    /// Whether the system cursor is wanted now (the game draws its own during the play itself and while click-to-resume shows its local cursor).
    pub(crate) fn want_cursor(&self) -> bool {
        !self.hides_cursor() || (self.screen != PlayPhase::Play && !self.resume_wait)
    }

    /// Whether the play takes the place of the pointer. lazer: `DrawableRuleset.ProvidingUserCursor` is false once a replay is loaded
    /// (Auto is one too), so the player's own cursor stays usable while watching.
    /// shortcut: the system cursor shows while watching, not lazer's drawn menu cursor; upgrade with the replay overlay.
    fn hides_cursor(&self) -> bool {
        self.play && self.replay.is_none() && !self.args.auto
    }
}

fn stop_overlay_loops(
    audio: &AudioEngine,
    menus: Option<&mut crate::lazer_play::PlayMenus>,
    fountain: &mut crate::fountain_audio::FountainAudio,
) {
    if let Some(menus) = menus {
        menus.stop_pause_loop(audio);
    }
    fountain.stop_loop(audio);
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
/// is [`black_after_end`].
#[cfg(test)]
fn results_due(play: bool, result_shown: bool, failed: bool, t: f64, end_ms: f64, rate: f64) -> bool {
    results_due_after(play, result_shown, failed, t, end_ms, rate, RESULTS_OPEN_MS)
}

/// lazer: Player.RESULTS_DISPLAY_DELAY, the pause between the last object and the results screen.
const LAZER_RESULTS_DELAY_MS: f64 = 1000.0;

/// [`results_due`] with the delay as a parameter (lazer's is shorter than stable's).
fn results_due_after(play: bool, result_shown: bool, failed: bool, t: f64, end_ms: f64, rate: f64, open_ms: f64) -> bool {
    play && !result_shown && !failed && since_end_ms(t, end_ms, rate) >= open_ms
}

/// A cached skin loaded for `loaded_for` still serves a play that wants `want`.
/// What a loaded skin chain is for: the skin setting, and the map when its own skin is part of the chain.
fn skin_key(skin: Option<&str>, map: Option<&crate::legacy::beatmap::MapSkin>) -> Option<String> {
    match map {
        Some(m) => Some(format!("{} + {}", skin.unwrap_or(""), m.key())),
        None => skin.map(str::to_string),
    }
}

fn skin_reusable(loaded_for: Option<&str>, want: Option<&str>) -> bool {
    loaded_for == want
}

/// Whether a play is scorable after an instant restart: the play must have been scorable at the start and still
/// run at the rate it started with (a practice speed change makes it practice, as `set_rate` does).
fn scorable_after_restart(base: bool, rate: f64, start_rate: f64) -> bool {
    base && rate == start_rate
}

#[cfg(test)]
mod restart_tests {
    use super::{beatmap_toggles_differ, fail_sweep_live_at, overlay_retry_key, pause_cooldown_active_at, results_due, results_key, scorable_after_restart, skin_reusable, tick_retry_hold, PlayPhase, ResultsKey, RESULTS_OPEN_MS};
    use std::time::Duration;
    use crate::settings::Controls;
    use winit::keyboard::KeyCode;

    #[test]
    fn detach_audio_cleanup_stops_pause_and_fountain_loops() {
        use osu_audio::{AudioConfig, AudioEngine, FakeDeviceConfig};
        use osu_lazer::{overlay::PlayInfo, star_fountain::FountainSound};
        use osu_render::FontStore;

        let assets = crate::skin::asset_dir().expect("lazer assets");
        let (audio, mut dev) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
        let mut menus = crate::lazer_play::PlayMenus::new(FontStore::new(100.0), &assets, [1366.0, 768.0], None, None);
        let mut fountain = crate::fountain_audio::FountainAudio::default();
        fountain.load_for_skin(&audio, Some("Argon"));
        menus.show_pause(0, PlayInfo { progress: None, accuracy: None });
        menus.frame(&audio);
        fountain.apply(&audio, &[FountainSound::LoopStart]);
        dev.step();
        assert_eq!(audio.stats().active_loops, 2);

        super::stop_overlay_loops(&audio, Some(&mut menus), &mut fountain);
        // Let the normal 8 ms loop fade finish before inspecting the mix.
        dev.step();
        assert_eq!(audio.stats().active_loops, 0);
    }

    #[test]
    fn winit_stamps_are_no_input_reading_so_the_latency_parts_are_unavailable() {
        use crate::probe::Path;
        use osu_audio::HitStamps;
        assert_eq!(super::hit_stamps(Path::Raw, 1_000, 2_000), HitStamps { input_qpc: 1_000, seen_qpc: 2_000 });
        let w = super::hit_stamps(Path::Winit, 1_000, 2_000);
        // zero stamps are "not known" to the recorder (osu-audio: a_hit_without_stamps_has_no_input_game_or_total)
        assert_eq!(w, HitStamps::default());
    }

    #[test]
    fn stable_controls_keep_todays_results_and_overlay_keys() {
        let q = KeyCode::Backquote;
        assert_eq!(results_key(Controls::Stable, KeyCode::Escape, q), Some(ResultsKey::Back));
        assert_eq!(results_key(Controls::Stable, KeyCode::Enter, q), Some(ResultsKey::Back));
        assert_eq!(results_key(Controls::Stable, KeyCode::KeyR, q), Some(ResultsKey::Retry));
        assert_eq!(results_key(Controls::Stable, q, q), None);
        assert!(overlay_retry_key(Controls::Stable));
    }

    #[test]
    fn lazer_controls_follow_lazers_results_and_overlay_keys() {
        let q = KeyCode::Backquote;
        assert_eq!(results_key(Controls::Lazer, KeyCode::Escape, q), Some(ResultsKey::Back));
        assert_eq!(results_key(Controls::Lazer, KeyCode::Enter, q), None);
        assert_eq!(results_key(Controls::Lazer, KeyCode::KeyR, q), None);
        assert_eq!(results_key(Controls::Lazer, q, q), Some(ResultsKey::RetryHold));
        assert!(!overlay_retry_key(Controls::Lazer));
    }

    #[test]
    fn a_failed_play_never_opens_the_results() {
        let end = 10_000.0;
        let t = end + RESULTS_OPEN_MS;
        assert!(results_due(true, false, false, t, end, 1.0));
        assert!(!results_due(true, false, true, t, end, 1.0), "failed on the last object: fail screen only");
        assert!(!results_due(true, true, false, t, end, 1.0));
        assert!(!results_due(true, false, false, t - 1.0, end, 1.0));
        assert!(!results_due(false, false, false, t, end, 1.0));
        // At 1.5x the same real time is 1.5 times the map time.
        assert!(!results_due(true, false, false, t, end, 1.5));
        assert!(results_due(true, false, false, end + RESULTS_OPEN_MS * 1.5, end, 1.5));
    }

    #[test]
    fn cached_skin_is_dropped_when_the_setting_changed() {
        assert!(skin_reusable(Some("a"), Some("a")));
        assert!(skin_reusable(None, None));
        assert!(!skin_reusable(Some("a"), Some("b")));
        assert!(!skin_reusable(Some("a"), None));
    }

    #[test]
    fn quick_retry_stays_live_during_the_fail_sweep_only() {
        let ms = Duration::from_millis;
        assert!(fail_sweep_live_at(PlayPhase::Fail, Some(ms(0))));
        assert!(fail_sweep_live_at(PlayPhase::Fail, Some(ms(2499))));
        assert!(!fail_sweep_live_at(PlayPhase::Fail, Some(ms(2500))), "the clock has stopped, the fail overlay is up");
        assert!(!fail_sweep_live_at(PlayPhase::Fail, None), "the stable look has no sweep");
        assert!(!fail_sweep_live_at(PlayPhase::Play, Some(ms(10))));
        // the hold fires through `tick_retry_hold` while the sweep is live, and is dropped when it is not
        let mut hold = crate::play_keys::RetryHold::default();
        hold.press(0.0, crate::settings::hold_delay());
        assert!(tick_retry_hold(&mut hold, true, crate::settings::hold_delay() + 1.0));
        hold.press(0.0, crate::settings::hold_delay());
        assert!(!tick_retry_hold(&mut hold, false, 10_000.0));
        assert!(!hold.active());
    }

    /// lazer: Player binds `BeatmapSkins` / `BeatmapColours` / `BeatmapHitsounds` live to the play's skin container:
    /// a play prepared at `Prepare` with any of them different from now is made again at `Start`.
    #[test]
    fn any_moved_beatmap_toggle_remakes_the_prepared_play() {
        let built = (true, true, true);
        assert!(!beatmap_toggles_differ(built, built), "nothing moved: the prepared play stands");
        assert!(beatmap_toggles_differ(built, (false, true, true)), "BeatmapSkins moved");
        assert!(beatmap_toggles_differ(built, (true, false, true)), "BeatmapColours moved");
        assert!(beatmap_toggles_differ(built, (true, true, false)), "BeatmapHitsounds moved");
        assert!(beatmap_toggles_differ((false, false, false), built), "toggles turned on after Prepare count too");
    }

    #[test]
    fn the_pause_cooldown_lasts_1s_of_gameplay_and_only_while_playing() {
        // lazer: Player.PauseCooldownActive in gameplay time: paused time does not count, because the
        // clock stands still while paused, so `now` here is the gameplay time after resuming.
        assert!(!pause_cooldown_active_at(true, None, 0.0));
        assert!(pause_cooldown_active_at(true, Some(5000.0), 5000.0));
        assert!(pause_cooldown_active_at(true, Some(5000.0), 5999.0));
        assert!(!pause_cooldown_active_at(true, Some(5000.0), 6000.0), "exactly 1 s later the pause is allowed again");
        assert!(!pause_cooldown_active_at(false, Some(5000.0), 5000.0), "no cooldown outside the Playing state (break, replay, failed)");
    }

    #[test]
    fn restart_after_speed_change_is_not_scorable() {
        assert!(scorable_after_restart(true, 1.0, 1.0));
        assert!(!scorable_after_restart(true, 1.25, 1.0));
        assert!(scorable_after_restart(true, 1.5, 1.5));
        assert!(!scorable_after_restart(false, 1.0, 1.0));
    }
}

#[cfg(test)]
mod resume_tests;
