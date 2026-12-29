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
use crate::sounds::{AudioSettings, SoundPlan, SoundPlayer, TimedSound};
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
            // SAFETY: `heap` is the non-null process-heap handle just returned above; `HeapCompact` only reads and compacts it.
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

/// Which screen is up: the play itself, or one of the menus over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlayPhase {
    Play,
    Pause,
    Fail,
    Results,
}

pub(crate) struct App {
    args: Args,
    pf: Playfield,
    audio: Rc<AudioEngine>,
    clock: Clock,
    judge: Box<dyn Judging>,
    /// Play mode (the player's input is judged) as opposed to watch mode.
    play: bool,
    map_info: MapInfo,
    mods: Mods,
    /// The mod codes the HUD shows (Auto first), made when `mods` is set, not every frame.
    mod_list: crate::legacy::overlay::ModList,
    section: SectionLoop,
    notice: Option<(std::sync::Arc<str>, Instant)>,
    /// Dropped-file import lines a direct play has taken but lazer would not show yet (see `poll_dropped_imports` in play_control.rs).
    pending_import_notices: Vec<String>,
    music: PlayMusic,
    marks: StartMarks,
    show_ur: bool,
    /// The map time failing stopped the play at (`--fail`).
    fail_at: Option<f64>,
    holds: HeldActions,
    sound: PlaySounds,
    built: BuiltWith,
    watch: ReplayWatch,
    /// The debug read-out and key hints (F1).
    debug: bool,
    checks: consistency::Consistency,
    misses: crate::miss_picker::MissPicker,
    trail: Trail,
    /// The legacy HUD's key overlay: presses of K1, K2, M1, M2 this play.
    key_overlay: crate::legacy::overlay::KeyOverlay,
    board: Scoreboard,
    timing: PlayOffsets,
    modifiers: ModifierKeys,
    /// Slider meshes being tessellated on worker threads for this map (see [`crate::prewarm`]).
    prewarm: Option<crate::prewarm::Prewarm>,
    /// The skin failed to load at `attach`: it must not be remembered as chosen.
    skin_failed: bool,
    results: ResultsState,
    entry: LoaderExit,
    score: ScoreState,
    assets: Assets,
    legacy: Option<crate::legacy::Legacy>,
    /// lazer's HUD, when this play draws it (Presentation=Lazer with an Argon or Triangles skin); its fonts live in the `Kit`.
    lazer_hud: Option<crate::lazer_hud::LazerHud>,
    /// lazer's playfield, when this play draws it (Presentation=Lazer with the Argon skin); its fonts live in the `Kit`.
    lazer_field: Option<crate::lazer_field::LazerField>,
    overlays: PlayOverlays,
    /// The fail animation of a Presentation=Lazer play started at this moment (`FailAnimationContainer.Start`).
    fail_started: Option<Instant>,
    resume: ResumeState,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    scene: Scene,
    input: InputFrame,
    rate: f64,
    pause: PauseState,
    lead_in: f64,
    start: Instant,
    pace: FramePace,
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
    backdrop: Backdrop,
    /// The play is over (see `end`); the owner of the window takes it from here.
    over: bool,
    feed: InputFeed,
}

/// Plays one map in a window of its own, as `main` does for song words.
pub fn run(args: Args, loaded: Loaded) -> Result<(), String> {
    crate::game::run_play(args, loaded)
}

#[cfg(test)]
mod loader_atlas_tests;

pub(crate) mod stable_transition;
#[cfg(test)]
mod restart_tests;

mod consistency;
mod input_state;
mod input_trace;
#[cfg(test)]
mod live_input_tests;
mod live_updates;
mod state;
use state::*;
mod kit;
pub use kit::*;
mod frame_loop;
pub use frame_loop::*;
mod report;
mod attach;
use attach::*;
mod window_events;
use window_events::*;
mod outcome;
use outcome::*;
mod pacing_impl;
mod sensitivity;
#[cfg(test)]
#[path = "../tests/it/resume_tests.rs"]
mod resume_tests;
#[cfg(test)]
#[path = "../tests/it/skin_ahead_tests.rs"]
mod skin_ahead_tests;
#[cfg(test)]
#[path = "../tests/it/pure_tests.rs"]
mod pure_tests;
#[cfg(test)]
mod input_timing_tests;
#[cfg(test)]
mod retry_sync_tests;
#[cfg(test)]
#[path = "../tests/it/offset_tests.rs"]
mod offset_tests;
mod stable_fail;
mod new_play;
mod skin_ahead;
pub(crate) use new_play::{new_play, Ahead};
mod play_control;
mod keys_overlays;
mod pause_flow;
use pause_flow::*;
mod pause_practice;
