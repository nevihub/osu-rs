//! The parts of a running play ([`App`]), grouped by job.
use super::*;

/// The map being played: its file, names and own skin.
pub(super) struct MapInfo {
    /// The `.osu` file and mods the map was built from: a difficulty change builds it again.
    pub(super) osu_bytes: Arc<[u8]>,
    /// MD5 of the map's `.osu` file: the key of the saved beatmap offset.
    pub(super) md5: String,
    pub(super) title: String,
    /// Name of the difficulty and the set's online id, for the saved score.
    pub(super) diff_name: String,
    pub(super) set_id: Option<u64>,
    pub(super) creator: String,
    /// The map's own skin files (lazer: `LegacyBeatmapSkin`), when `BeatmapSkins` or `BeatmapColours` is on and the user's skin is a file skin.
    pub(super) skin: Option<Arc<crate::legacy::beatmap::MapSkin>>,
}

/// Hit sounds: the settings, the plan and the player.
pub(super) struct PlaySounds {
    pub(super) settings: AudioSettings,
    pub(super) plan: Option<Arc<SoundPlan>>,
    /// The hit sounds (`None`: none in this run).
    pub(super) player: Option<SoundPlayer>,
    /// Their files being decoded behind the loader (see `install_sounds`).
    pub(super) ahead: Option<crate::sounds::SoundsAhead>,
    /// Nightcore's drum pattern and Target Practice's metronome
    pub(super) beats: Option<crate::beat_sounds::BeatSounds>,
    pub(super) buf: Vec<TimedSound>,
    pub(super) blocked_buf: Vec<f64>,
    /// The sound of a fail; `None` plays nothing.
    pub(super) fail: Option<Arc<crate::sounds::FailSound>>,
}

/// The music load and its pitch mode.
pub(super) struct PlayMusic {
    /// The streamed music load and the clock's wait for it (a seek into a part not decoded yet).
    pub(super) gate: MusicGate,
    /// When the music load started, for the line printed when the rest is decoded.
    pub(super) load_started: Instant,
    /// The music decoded off the engine for the loader, installed at [`App::attach`] (`None` for a play
    /// started without the loader, whose music is already in the engine).
    pub(super) pending: Option<PendingMusic>,
    /// Length of the music in ms: an estimate until `music_complete`.
    pub(super) length_ms: f64,
    /// Music speed keeps the pitch (osu-audio's `SpeedMode::PreservePitch`) or changes it with the speed.
    pub(super) pitch_kept: bool,
    /// T was pressed in this play: the mods no longer choose the pitch mode.
    pub(super) pitch_manual: bool,
    /// Stable fail: the pitch mode to give back when the slowdown sweep ends (the sweep resamples so the pitch falls with the speed).
    pub(super) fail_pitch_restore: Option<SpeedMode>,
}

/// Startup lines already printed for this play.
pub(super) struct StartMarks {
    /// The menu pick (or process start) this play began from, for the first-frame line.
    pub(super) pick_at: Option<Instant>,
    pub(super) first_frame_noted: bool,
    /// The "first music sample" line was printed for the pick (once).
    pub(super) first_music_noted: bool,
}

/// Keys and buttons that act when held: quick retry and hold-to-pause.
pub(super) struct HeldActions {
    /// The held quick-retry key (stable's `keyQuickRetry`) and its black fade.
    pub(super) retry: crate::play_keys::RetryHold,
    /// `HoldForMenuButton.HoldButton` with `AlwaysRequireHoldingForPause`: Esc held to pause
    pub(super) pause: crate::play_keys::RetryHold,
    /// The mouse button that started a hold on the HUD's hold-for-menu button (its press and release do not reach the judge).
    pub(super) mouse: Option<Button>,
    /// `HoldButton.Confirm` ran (the pause fired from the hold or from a press): the HUD button plays its confirm animation once. The value is
    /// the progress then (1 after a hold, 0 for a press), taken by the next frame of the HUD.
    pub(super) confirm: Option<f64>,
}

/// The settings this play was built with.
pub(super) struct BuiltWith {
    /// The kit's HUD and playfield are built for this play, under these settings and window size (see `warm_first_frame`).
    pub(super) warmed_for: Option<(crate::settings::Settings, (u32, u32))>,
    /// The three beatmap toggles this play was made with (`BeatmapSkins`, `BeatmapColours`, effective `BeatmapHitsounds`):
    /// lazer binds them live to the play's skin container, so the window owner rebuilds a prepared play when they moved
    /// after `Prepare` (see [`App::loader_toggles_changed`]).
    pub(super) skins: bool,
    pub(super) colours: bool,
    pub(super) hitsounds: bool,
}

/// A watched replay and its overlay.
pub(super) struct ReplayWatch {
    /// A recorded replay drives the judge instead of the mouse and keys.
    pub(super) replay: Option<Replay>,
    /// lazer: `PlaybackSettings.UserPlaybackRate` (lazer's `MasterGameplayClockContainer.UserPlaybackRate`):
    /// the user's playback speed, applied as Frequency on top of the mods' own speed.
    pub(super) user_rate: f64,
    /// The user playback rate to give back when the fast-forward key (`Shift`, held) is released.
    pub(super) before_fast_forward: Option<f64>,
    /// The passes one host frame of the replay ran (kept to avoid allocating every frame).
    pub(super) passes: Vec<osu_judge::ReplayFrame>,
    /// lazer's replay overlay (see [`crate::lazer_replay`]), built when a replay is watched under Presentation=Lazer.
    pub(super) menus: Option<crate::lazer_replay::ReplayMenus>,
    /// The overlay of the play to come, loaded behind the loader.
    pub(super) ahead: Option<crate::lazer_replay::ReplayMenus>,
    pub(super) message: Option<osu_lazer::replay_overlay::ReplayMessage>,
    /// The watched replay's shared analysis (see [`crate::replay_stats`]); empty when there
    /// is no replay with an analysis.
    pub(super) stats: crate::replay_stats::ReplayStatsHolder,
}

/// The offsets between audio and gameplay time.
pub(super) struct PlayOffsets {
    /// The offsets between the audio and gameplay time (see [`crate::offsets`]).
    pub(super) offsets: Offsets,
    /// lazer's platform offset plus the set's negated online offset (kept so a new global offset from the options panel can be applied live).
    pub(super) platform_ms: f64,
    pub(super) changed_at: Option<Instant>,
    pub(super) store: OffsetStore,
}

/// The scoreboard of saved scores (Tab).
pub(super) struct Scoreboard {
    /// Tab: the scoreboard of the map's saved scores (on by default, as in stable).
    pub(super) show: bool,
    /// The saved scores of this map for the scoreboard, and the score store version they were read at.
    pub(super) scores: Arc<[(u64, u32)]>,
    pub(super) version: u64,
}

/// Modifier keys held now.
pub(super) struct ModifierKeys {
    /// Alt is down (Alt and Plus or Minus change the beatmap offset).
    pub(super) alt: bool,
    /// Control is held (lazer's `ToggleReplaySettings` is Ctrl+H).
    pub(super) ctrl: bool,
    /// Shift is held (with a watched replay it also widens the mistake keys to Meh/Ok).
    pub(super) shift: bool,
}

/// Whether and how this play is saved as a score.
pub(super) struct ScoreState {
    /// This play counts as a score: a full play from the start with no autoplay, replay, seek, loop or changed difficulty.
    pub(super) scorable: bool,
    /// What `scorable` is after an instant restart.
    pub(super) scorable_base: bool,
    /// The rate the play started with; a restart at another rate (practice speed change) is not scorable.
    pub(super) start_rate: f64,
    /// The score of this play is saved already.
    pub(super) saved: bool,
    /// The finished play beat the best score saved before it (shown on the results screen).
    pub(super) new_best: bool,
}

/// The finished play and what its results screen shows.
pub(super) struct ResultsState {
    pub(super) shown: bool,
    pub(super) completed_at: Option<Instant>,
    /// The finished play's score for lazer's results screen, until the window's owner takes it.
    pub(super) handoff: Option<crate::lazer_flow::ResultsHandoff>,
    pub(super) summary: Option<crate::input::Summary>,
    /// What the results screen shows besides the summary, made once when it opens: the health curve, stable's geki and
    /// katu counts and the header line with the date.
    pub(super) life: Vec<f32>,
    pub(super) geki_katu: (u32, u32),
    pub(super) played: String,
}

/// The loader leaving as the player appears.
pub(super) struct LoaderExit {
    pub(super) outgoing: Option<(crate::lazer_flow::LoaderRun, f64)>,
    /// The loader once it is no longer drawn, freed over the next frames.
    pub(super) unused: Option<crate::lazer_flow::LoaderRun>,
    /// Keep the clock and inputs at the start until the player appears.
    pub(super) practice: crate::frame::PracticeEntry,
}

/// lazer's overlays over the play.
pub(super) struct PlayOverlays {
    /// lazer's pause, fail and click-to-resume overlays, built when the first one is wanted (see [`crate::lazer_play`]).
    pub(super) menus: Option<crate::lazer_play::PlayMenus>,
    /// The same overlays built behind the loader, until the first one is wanted.
    pub(super) ahead: Option<crate::lazer_play::PlayMenus>,
    pub(super) events: Vec<crate::lazer_play::PlayMenuEvent>,
}

/// Click-to-resume after a pause.
pub(super) struct ResumeState {
    /// The pause overlay was left with Continue and the orange cursor waits for its click (`OsuResumeOverlay`).
    pub(super) waiting: bool,
    /// Latest playfield cursor seen while `resume_wait` is true; synced into `input.cursor` on confirmation.
    pub(super) cursor: Option<[f32; 2]>,
    /// Net unmatched `MouseLeft` down edges between raw input (+) and winit (-) during resume, so delayed winit
    /// presses after raw confirmation are swallowed one-for-one in order without letting a confirming click hit Skip.
    pub(super) left_down_balance: i32,
    pub(super) left_down_at: Option<Instant>,
    /// A press on the orange target is shown by the HUD, but cannot hit the object behind it.
    pub(super) hud_button: Option<Button>,
}

/// The pause and its cooldown.
pub(super) struct PauseState {
    pub(super) paused: bool,
    /// Gameplay time (ms) of the last successful pause (`Player.lastPauseActionTime`): a further pause
    /// inside the 1 s cooldown after it is ignored while the play is actually playing.
    pub(super) last_at: Option<f64>,
    /// The window lost the focus while a pause was not yet allowed (a break, or the pause cooldown):
    /// lazer reschedules the focus-loss pause until it can happen (`Player.updatePauseOnFocusLostState`).
    pub(super) focus_pending: bool,
}

/// When frames run, and whether anyone can see them.
pub(super) struct FramePace {
    #[cfg(windows)]
    pub(super) frame_waiter: osu_render::FrameWaiter,
    pub(super) last_frame: Instant,
    pub(super) next_frame: Instant,
    /// Draws a capped play's frames when input comes (see [`crate::input_pacing`]).
    pub(super) input: crate::input_pacing::InputPacing,
    /// Experimental opt-in Windows early redraw state for fresh raw motion at 1000 FPS.
    pub(super) early_redraw: crate::motion_early_redraw::EarlyRedraw,
    /// The window cannot be seen (minimised or fully covered): no image is acquired and nothing is presented.
    pub(super) occluded: bool,
    /// When the next occluded update tick is due.
    pub(super) occluded_tick: Instant,
}

/// The map's picture, from file bytes to the slot it is drawn from.
pub(super) struct Backdrop {
    pub(super) bytes: Option<Vec<u8>>,
    /// The map's picture being decoded on a thread (started behind the loader, or at attach), taken when it is done.
    pub(super) decoding: Option<std::sync::mpsc::Receiver<Option<Vec<u8>>>>,
    /// The slot the background is uploaded into once the dim shows it.
    pub(super) slot: Option<osu_menu::Img>,
    pub(super) image: Option<osu_menu::Img>,
}

pub(super) struct PendingPointer {
    pub(super) event: TimedInput,
    pub(super) path: probe::Path,
    /// A position paired with a key or click is not a new movement report.
    pub(super) press_position: bool,
}

/// Input on its way to the judge.
pub(super) struct InputFeed {
    pub(super) mouse_buttons: bool,
    /// The raw input thread's drop count when this play took it (it is cumulative over the run).
    pub(super) raw_dropped_base: u64,
    /// The raw input thread (`None`: Z, X, the mouse buttons and the cursor come through winit).
    pub(super) raw: Option<RawInput>,
    /// The play's virtual cursor under high precision mouse, and which source owns the mouse (see `SensState`).
    pub(super) sens: SensState,
    pub(super) qpc: QpcBase,
    /// Gives input events and frames to the judge in time order.
    pub(super) feeder: Feeder,
    /// In frame timing mode, mouse events follow the keyboard events for this update.
    pub(super) frame_mouse: Vec<PendingPointer>,
    /// Scratch for the events of one look at the input queue.
    pub(super) events: Vec<TimedInput>,
}

#[derive(Default)]
pub(super) struct Stats {
    pub(super) trace: Option<super::input_trace::InputTrace>,
    pub(super) frames: u64,
    pub(super) sum_frame: Duration,
    pub(super) worst_frame: Duration,
    pub(super) backwards: u64,
    pub(super) last_clock: f64,
    /// Set after a seek or restart: the next clock reading may legitimately jump.
    pub(super) expect_jump: bool,
    pub(super) ema_frame_ms: f32,
    /// Largest step back of the raw clock outside a seek, and the raw clock when it first happened.
    pub(super) worst_back_ms: f64,
    pub(super) first_back_at: Option<f64>,
    /// Times the audio output was re-opened after a loss.
    pub(super) audio_reopens: u32,
    /// Jumps of the section loop (the clock steps back there on purpose).
    pub(super) loop_jumps: u32,
    /// Clock steps back outside every seek, restart and loop jump (the number `backwards` already counts).
    /// Times the pitch mode was switched (T).
    pub(super) pitch_switches: u32,
    /// Raw input thread: button events judged, and the time from their stamp to the judge (ms).
    pub(super) raw_buttons: u64,
    pub(super) raw_delay_sum_ms: f64,
    pub(super) raw_delay_max_ms: f64,
    /// Button events: the time from the raw stamp to the return of `render_to` (the frame holding it was handed to the
    /// swap chain), per frame that judged a button. Sum, worst and count.
    pub(super) present_delay_sum_ms: f64,
    pub(super) present_delay_max_ms: f64,
    pub(super) present_frames: u64,
    /// The oldest button stamp (QPC) not yet followed by a presented frame.
    pub(super) pending_stamp: Option<i64>,
    /// Raw stamp of the oldest cursor report no presented frame has shown yet.
    pub(super) pending_motion: Option<i64>,
    /// The numbers the diagnostics log keeps (see [`crate::diag`]).
    pub(super) d: crate::diag::PlayDiag,
}

/// A play prepared behind the player loader: its music is decoded off the shared engine (the menu preview
/// keeps playing under the loader's filters, as lazer's `PlayerLoader.prepareNewPlayer` loads the player
/// beside the preview track) and installed, with the rate, pitch mode and first seek, when the play attaches
/// and the loader suspends (`PlayerLoader.OnSuspending` stops the preview track).
pub(super) struct PendingMusic {
    pub(super) music: osu_audio::DecodedMusic,
    pub(super) audio_first: f64,
    pub(super) rate: f64,
    pub(super) mode: SpeedMode,
    pub(super) switch_exclusive: bool,
}

/// The play's high-precision mouse state (see [`crate::input_modes::SensitivityCursor`]). Ownership is split:
/// the raw thread, when it runs, always owns the keyboard hit buttons' stamps; the mouse is owned by the raw
/// thread's relative deltas while `relative` is in force (high precision mouse on) and by winit's
/// window-routed moves and buttons while it is not — an absolute (tablet) raw report keeps its raw route in
/// high-precision mode.
#[derive(Clone, Copy, Debug)]
pub(super) struct SensState {
    pub(super) cursor: crate::input_modes::SensitivityCursor,
    /// High precision mouse (lazer's relative mode) in force for this play, synced from the retained setting
    /// by `sync_raw_mode` (both toggle directions, at once).
    pub(super) relative: bool,
    /// Whether the raw thread runs for this play (not `--no-raw-input`, not a replay, not a failed start).
    pub(super) raw_thread_active: bool,
    /// High precision off: what the raw thread knows about the window's mouse buttons.
    pub(super) clicks: sensitivity::WindowClicks,
    pub(super) os: sensitivity::OsCursor,
    /// Whether the game window held the focus at the last `Focused` event (a focus loss never warps the host
    /// cursor, and the raw thread goes quiet then because it only samples while our window is foreground).
    pub(super) focused: bool,
}
