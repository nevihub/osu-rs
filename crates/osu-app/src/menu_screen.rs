//! The menu in a window: turns window events into menu events, draws the menu, plays the music preview.

mod keys;
mod results_comparisons;

pub use keys::{map_key, script_key};

use crate::app::Kit;
use crate::args::Args;
use crate::menu_images::{self, MenuImages};
use crate::lazer_menu::{self, LazerMenu, MenuAction};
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
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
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

/// A decode for the worker thread.
struct Job {
    id: u64,
    lib: Arc<Library>,
    d: DifficultyRef,
    max_ms: f64,
    /// Where the track starts: from this far ahead of the preview point (negative: before it), or from 0 (the next track of the menu).
    start: TrackStart,
}

/// Where in the song a music job starts (lazer: `WorkingBeatmap.PrepareTrackForPreview` with an offset; `MusicController.NextTrack`).
#[derive(Clone, Copy, Debug, PartialEq)]
enum TrackStart {
    /// the preview point plus this many ms
    Preview(f64),
    /// the start of the song
    Zero,
}

/// lazer: `IntroScreen.StartTrack`: the track starts 2.6 s ahead of its preview point and fades in over the same time (`InCubic`), 600 ms
/// after the welcome sample (`IntroCircles.TRACK_START_DELAY`).
const INTRO_TRACK_LEAD_MS: f64 = 2600.0;
const INTRO_TRACK_DELAY_MS: u64 = 600;
/// lazer: `MusicController.NextTrack` (`changeBeatmap`): the next track starts from 0 after 30 ms and fades in over 220 ms.
const NEXT_TRACK_DELAY_MS: u64 = 30;
const NEXT_TRACK_FADE_MS: f64 = 220.0;

/// How long a track the menu decodes: the whole song (lazer's `MusicController` plays tracks to their end).
const FULL_TRACK_MS: f64 = 3_600_000.0;

struct Done {
    id: u64,
    music: Result<DecodedMusic, String>,
    read_ms: f64,
    decode_ms: f64,
}

/// Reads the song and the preview point of difficulty `d` and decodes the preview stretch. Runs on the worker.
fn prepare_preview(job: &Job, cancel: &dyn Fn() -> bool) -> Result<(DecodedMusic, f64), String> {
    let started = Instant::now();
    let (_, diff) = job.lib.difficulty(job.d).ok_or("bad library id")?;
    // lazer: the preview starts at `PreviewTime` of the map, or 40 % into the song when it has none. The library knows
    // the preview point of imported sets and (when its index has it) of lazer's; the `.osu` file is read only without it.
    let preview = diff
        .preview_time_ms
        .filter(|t| *t >= 0)
        .map(|t| t as f64)
        .or_else(|| job.lib.read_osu(job.d).ok().and_then(|b| preview_time(&b)));
    let preview_ms = preview.unwrap_or(if diff.length_ms > 0.0 { diff.length_ms * 0.4 } else { 0.0 });
    let start_ms = match job.start {
        TrackStart::Preview(offset) => (preview_ms + offset).max(0.0),
        TrackStart::Zero => 0.0,
    };
    let read_ms = started.elapsed().as_secs_f64() * 1000.0;
    // lazer: WorkingBeatmapCache.cs BeatmapManagerWorkingBeatmap.GetBeatmapTrack returns null for an empty
    // AudioFilename, for `virtual` and for a file that is not there, and WorkingBeatmap.LoadTrack falls
    // back to a virtual (silent) track: the preview is that silence from the preview point, not an error.
    // shortcut: the silent length here is the library's stored length only (1000 ms when it is unknown);
    // compute the playable length from the .osu file when a silent preview must loop at the map's length.
    let silent = || AudioEngine::decode_virtual_music(crate::loader::virtual_track_length_ms(diff.length_ms, 0.0), start_ms, Some(job.max_ms));
    let music = if crate::loader::audio_file_is_virtual(&diff.audio_file) {
        silent()
    } else {
        match job.lib.read_file(job.d.set, &diff.audio_file) {
            Ok(bytes) if !bytes.is_empty() => AudioEngine::decode_music_preview(bytes, true, start_ms, PREVIEW_HEAD_MS, job.max_ms, cancel).map_err(|e| e.to_string())?,
            _ => silent(),
        }
    };
    Ok((music, read_ms))
}

/// What a preview plays: the set and its audio file (difficulties of one set can use different songs).
type PreviewKey = (usize, String);

/// A new preview is needed when the set changed or the selection's (set, audio file) is not what plays.
fn preview_needs_restart(playing: Option<&PreviewKey>, want: &PreviewKey, set_changed: bool) -> bool {
    set_changed || playing != Some(want)
}

/// How long a selection must rest before its preview starts. lazer's song select has debounced it already (`SongSelect.SELECTION_DEBOUNCE`,
/// then `MusicController` changes the track in the same frame): none. The stable menu waits `stable_delay`.
fn preview_rest(lazer: bool, stable_delay: Duration) -> Duration {
    if lazer { Duration::ZERO } else { stable_delay }
}

/// What was asked for last, to say how long it took.
struct Asked {
    id: u64,
    key: PreviewKey,
    changed_at: Instant,
    rest_ms: f64,
}

/// The music preview of the selected set. `engine` is `None` when no sound device opens (a muted run still opens
/// one, at volume 0, so the sound path can be measured).
///
/// The file is read on the window thread (a few ms), then a worker thread seeks into it and decodes
/// [`PREVIEW_MS`] from the preview point; a newer selection cancels an older decode. The window thread installs the
/// result and starts it.
struct Preview {
    engine: Option<Rc<AudioEngine>>,
    settings: AudioSettings,
    want: Option<(DifficultyRef, Instant)>,
    /// How long the selection must rest before `want` starts (the stable menu's `delay`, nothing for lazer's song select)
    want_rest: Duration,
    playing: Option<PreviewKey>,
    jobs: Option<Sender<Job>>,
    done: Receiver<Done>,
    latest: Arc<AtomicU64>,
    next_id: u64,
    asked: Option<Asked>,
    /// The segment's length in ms while it plays (for the loop): an estimate until the decode has finished.
    segment_ms: f64,
    /// `segment_ms` is exact (the decode behind the preview's head has finished).
    segment_done: bool,
    /// Where in the song the preview segment starts (ms): the clock of the playing engine is relative to it.
    from_ms: f64,
    delay: Duration,
    lib: Arc<Library>,
    /// Where the next track starts (the intro starts 2.6 s ahead of the preview point; a next track starts at 0).
    start: TrackStart,
    /// The track plays round (song select: from the restart point) or ends and the menu picks the next one (`Track.Looping`).
    looping: bool,
    /// The wanted track is not handed to the worker before this time (the intro starts it 600 ms in).
    not_before: Option<Instant>,
    /// A fade-in the next installed track gets: its length (ms) and whether it is `InCubic` (the intro's) or linear.
    pending_fade: Option<(f64, bool)>,
    /// The running fade-in: the start of the track, length and shape.
    fade_in: Option<(Instant, f64, bool)>,
    /// The goodbye: the time it started (the track dims to 3 % in 200 ms, then to 0 over the rest of 3 s, `Easing.In`).
    outro: Option<Instant>,
    /// the goodbye has its voice (`MenuVoice`): the track dims to 3 % then fades over 3 s; without it a plain 500 ms `Out` fade
    outro_voice: bool,
    /// The volume factor the hold-to-exit overlay asks for.
    hold: f64,
    /// The factor last given to the engine.
    applied: f64,
    /// The track reached its end (looping off): the app starts the next one.
    ended: bool,
}

impl Preview {
    /// The product of every volume factor now (hold-to-exit overlay, the track's fade-in, the goodbye's fade).
    fn factor(&self) -> f64 {
        let mut f = self.hold;
        if let Some((at, ms, cubic)) = self.fade_in {
            let t = (at.elapsed().as_secs_f64() * 1000.0 / ms).clamp(0.0, 1.0);
            f *= if cubic { osu_ui::Easing::InCubic.apply(t) } else { t };
        }
        if let Some(at) = self.outro {
            let ms = at.elapsed().as_secs_f64() * 1000.0;
            // lazer: IntroScreen.cs IntroScreen.OnResuming: `track.VolumeTo(0, 500, Easing.Out)` without the voice
            f *= if !self.outro_voice {
                1.0 - osu_ui::Easing::Out.apply((ms / 500.0).clamp(0.0, 1.0))
            } else if ms < 200.0 {
                1.0 + (0.03 - 1.0) * ms / 200.0
            } else {
                let u = ((ms - 200.0) / 2800.0).clamp(0.0, 1.0);
                0.03 * (1.0 - u * u)
            };
        }
        f
    }

    /// Gives the engine the volumes (the one place that sets them while the menu plays): the settings times [`Preview::factor`].
    fn apply_volumes(&mut self) {
        let f = self.factor();
        self.applied = f;
        if let Some(e) = &self.engine {
            e.set_volumes(self.settings.master * f as f32, self.settings.music, crate::track_fx::effects_gain());
        }
    }

    /// Whether the next track decoded by the worker is wanted from `at`, in this shape.
    fn plan_next(&mut self, start: TrackStart, not_before: Option<Instant>, fade: Option<(f64, bool)>) {
        self.start = start;
        self.not_before = not_before;
        self.pending_fade = fade;
    }

    /// The track ended (looping is off) since the last call.
    fn take_ended(&mut self) -> bool {
        std::mem::take(&mut self.ended)
    }

    fn new(lib: Arc<Library>, args: &Args, engine: Option<Rc<AudioEngine>>) -> Self {
        let s = AudioSettings::load().with_volumes(args.volume, args.music_volume, args.effects_volume).with_hitsound(args.hitsound_volume);
        let settings = if args.mute { s.muted() } else { s };
        if let Some(e) = &engine {
            e.set_volumes(settings.master, settings.music, crate::track_fx::effects_gain());
        }
        let (jtx, jrx) = channel::<Job>();
        let (dtx, drx) = channel::<Done>();
        let latest = Arc::new(AtomicU64::new(0));
        let worker_latest = Arc::clone(&latest);
        std::thread::Builder::new()
            .name("osu-rs preview decode".into())
            .spawn(move || {
                while let Ok(mut job) = jrx.recv() {
                    // Only the newest request is worth decoding.
                    while let Ok(newer) = jrx.try_recv() {
                        job = newer;
                    }
                    if worker_latest.load(Ordering::Acquire) != job.id {
                        continue;
                    }
                    let started = Instant::now();
                    let cancel = || worker_latest.load(Ordering::Acquire) != job.id;
                    let result = prepare_preview(&job, &cancel);
                    if cancel() {
                        continue;
                    }
                    let total_ms = started.elapsed().as_secs_f64() * 1000.0;
                    let (music, read_ms) = match result {
                        Ok((m, r)) => (Ok(m), r),
                        Err(e) => (Err(e), 0.0),
                    };
                    if dtx.send(Done { id: job.id, music, read_ms, decode_ms: total_ms - read_ms }).is_err() {
                        return;
                    }
                }
            })
            .ok();
        Preview {
            engine,
            settings,
            want: None,
            want_rest: Duration::ZERO,
            playing: None,
            jobs: Some(jtx),
            done: drx,
            latest,
            next_id: 0,
            asked: None,
            segment_ms: 0.0,
            segment_done: true,
            from_ms: 0.0,
            delay: args.preview_delay.unwrap_or(PREVIEW_DELAY),
            lib,
            start: TrackStart::Preview(0.0),
            looping: true,
            not_before: None,
            pending_fade: None,
            fade_in: None,
            outro: None,
            outro_voice: true,
            hold: 1.0,
            applied: 1.0,
            ended: false,
        }
    }

    /// The menu is left (a play starts): the preview stops and the engine is handed over (it is the run's one engine;
    /// nothing is closed), and any decode in flight is dropped.
    fn suspend(&mut self) {
        if let Some(e) = self.engine.take() {
            e.pause();
            // The decoded track (60 to 100 MB) goes now, so the play's own decode does not start beside it.
            let _ = e.unload_music();
        }
        self.segment_ms = 0.0;
        self.want = None;
        self.playing = None;
        self.asked = None;
        self.next_id += 1;
        self.latest.store(self.next_id, Ordering::Release);
    }

    /// The menu is back: the run's engine is used for the preview again, in the state of a fresh one.
    fn resume(&mut self, engine: Option<Rc<AudioEngine>>) {
        if let Some(e) = &engine {
            crate::session::reset_engine(e, &self.settings);
        }
        self.engine = engine;
    }

    /// The preview track is still installed and wanted: a loader that kept it playing (its music was decoded
    /// off the engine) hands it straight back to song select on Back, filters reopening, no restart.
    fn still_playing(&self) -> bool {
        self.engine.is_some() && self.playing.is_some()
    }

    /// Where the music is in the song (ms) while the preview plays: the beat of the carousel follows it.
    fn track_time_ms(&self) -> Option<f64> {
        let e = self.engine.as_ref()?;
        (self.segment_ms > 0.0 && e.is_playing()).then(|| self.from_ms + e.clock().now_ms())
    }

    fn key_of(&self, d: DifficultyRef) -> PreviewKey {
        (d.set.0, self.lib.difficulty(d).map(|(_, diff)| diff.audio_file.clone()).unwrap_or_default())
    }

    fn selected(&mut self, d: DifficultyRef, set_changed: bool) {
        self.selected_with(d, set_changed, preview_rest(false, self.delay));
    }

    /// lazer's song select: `Beatmap.Value` changes once its own `SELECTION_DEBOUNCE` has run, and `MusicController.changeBeatmap`
    /// restarts the track at once, so the preview starts without another rest.
    fn selected_lazer(&mut self, d: DifficultyRef, set_changed: bool) {
        self.selected_with(d, set_changed, preview_rest(true, self.delay));
    }

    fn selected_with(&mut self, d: DifficultyRef, set_changed: bool, rest: Duration) {
        let key = self.key_of(d);
        if self.engine.is_some() && preview_needs_restart(self.playing.as_ref(), &key, set_changed) {
            self.want = Some((d, Instant::now()));
            self.want_rest = rest;
            // Whatever is being decoded for an earlier selection is stale.
            self.next_id += 1;
            self.latest.store(self.next_id, Ordering::Release);
            self.asked = None;
        }
    }

    /// Once per frame: hands the wanted preview to the worker when the selection has rested, installs a finished
    /// one, and keeps the playing segment looping.
    fn tick(&mut self) {
        // The output device may have changed (headphones unplugged): re-open it so the preview keeps playing.
        if let Some(e) = self.engine.as_ref()
            && let Some(Ok(())) = e.recover()
        {
            println!("audio output re-opened (menu)");
            crate::diag::info("audio_recover", "audio output re-opened on the menu");
        }
        self.start_wanted();
        self.install_finished();
        if let Some(e) = self.engine.as_ref()
            && self.segment_ms > 0.0
        {
            if !self.segment_done
                && let Some(p) = e.music_progress()
                && (p.complete || p.error.is_some())
            {
                self.segment_done = true;
                self.segment_ms = p.duration_ms;
                println!("preview: the whole track is decoded, {:.1} s of music from {:.1} s", p.duration_ms / 1000.0, self.from_ms / 1000.0);
            }
            if e.clock().now_ms() >= self.segment_ms - 50.0 {
                if self.looping {
                    e.seek(0.0);
                } else if self.segment_done && !self.ended {
                    // lazer: `MusicController` plays the next track when the current one ends (`Track.HasCompleted`)
                    self.ended = true;
                    self.segment_ms = 0.0;
                }
            }
        }
        // volume factors that move with time (the fades); only a changed factor is sent
        if self.fade_in.is_some() || self.outro.is_some() || (self.factor() - self.applied).abs() > 1e-6 {
            self.apply_volumes();
        }
        if let Some((at, ms, _)) = self.fade_in
            && at.elapsed().as_secs_f64() * 1000.0 >= ms
        {
            self.fade_in = None;
        }
    }

    fn start_wanted(&mut self) {
        let Some((d, at)) = self.want else { return };
        if at.elapsed() < self.want_rest || self.engine.is_none() || self.not_before.is_some_and(|t| Instant::now() < t) {
            return;
        }
        self.not_before = None;
        self.want = None;
        // `selected` already made a new id the latest; the job carries it.
        let id = self.next_id;
        let key = self.key_of(d);
        self.asked = Some(Asked { id, key, changed_at: at, rest_ms: at.elapsed().as_secs_f64() * 1000.0 });
        if let Some(tx) = &self.jobs {
            let _ = tx.send(Job { id, lib: Arc::clone(&self.lib), d, max_ms: FULL_TRACK_MS, start: std::mem::replace(&mut self.start, TrackStart::Preview(0.0)) });
        }
    }

    fn install_finished(&mut self) {
        while let Ok(done) = self.done.try_recv() {
            let Some((key, changed_at, rest_ms)) = self.asked.as_ref().filter(|a| a.id == done.id).map(|a| (a.key.clone(), a.changed_at, a.rest_ms)) else { continue };
            let Some(engine) = self.engine.clone() else { continue };
            let installed = Instant::now();
            let music = match done.music {
                Ok(m) => m,
                Err(e) => {
                    crate::diag_warn!("music preview: {e}");
                    continue;
                }
            };
            let (from_ms, len_ms, complete) = (music.starts_at_ms(), music.duration_ms(), music.is_complete());
            if engine.install_music(music).is_err() {
                continue;
            }
            // the track's own fade-in (the intro's `VolumeTo(1, 2600, InCubic)`, a next track's) starts with the track
            self.fade_in = self.pending_fade.take().map(|(ms, cubic)| (Instant::now(), ms, cubic));
            engine.seek(0.0);
            self.ended = false;
            self.apply_volumes();
            engine.play();
            self.playing = Some(key);
            self.segment_ms = len_ms;
            self.segment_done = complete;
            self.from_ms = from_ms;
            println!(
                "preview: music playing {:.0} ms after the selection changed (rest {:.0}, read {:.1}, decode of the head {:.1}, {:.1} s of music from {:.1} s, install {:.1} ms)",
                changed_at.elapsed().as_secs_f64() * 1000.0,
                rest_ms,
                done.read_ms,
                done.decode_ms,
                len_ms / 1000.0,
                from_ms / 1000.0,
                installed.elapsed().as_secs_f64() * 1000.0
            );
        }
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        // Closing the job channel ends the worker.
        self.jobs.take();
    }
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

pub(crate) struct MenuApp<'r, 's, 'a> {
    /// The stable song list (it holds the practice options and the mods overlay).
    pub(crate) list: &'s mut StableMenu<'a>,
    /// Which screen is showing, and every move between screens.
    pub(crate) screens: ScreenFlow,
    /// Solo was chosen at this time: the main menu fades out (a fade of the main menu, not a screen of its own).
    leaving: Option<Instant>,
    select_leaving: Option<Instant>,
    pub(crate) outgoing_player: Option<crate::frame::OutgoingPlayer>,
    /// The ticket of the loader on show.
    loader: Option<Loading>,
    args: &'r Args,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    scene: Scene,
    last: Instant,
    start: Instant,
    /// lazer: `HotkeyRetryOverlay` of the results screen: the held quick-retry key and its black fill.
    retry_hold: crate::play_keys::RetryHold,
    /// lazer: `player.Restart(true)` from the results screen's `HotkeyRetryOverlay`: the next loader is a quick restart
    /// (`PlayerLoader.QuickRestart`) and the results screen leaves without its exit fade (`skipExitTransition`).
    quick_restart: bool,
    /// Set when the menu is done: a play was chosen or the player quit. The window's owner takes it.
    pub(crate) exit: Option<Build>,
    script: Vec<String>,
    script_next: Instant,
    script_at: usize,
    preview: Preview,
    cursor: [f32; 2],
    images: MenuImages,
    first_frame_noted: bool,
    /// The frame-rate cap (the frame limit setting) and when the next frame is due.
    fps_cap: Option<f64>,
    /// Cached refresh rate (Hz) of the window's current monitor, updated on attach, move, resize and scale-factor change.
    monitor_hz: f64,
    next_frame: Instant,
    /// Frames drawn, the time frame() took in total and at worst (ms), and the worst gap between two frames.
    frame_stats: (u32, f64, f64, f64),
    /// The difficulty, loaded revision and score-file version last shown in the local ranking.
    scores_seen: (Option<DifficultyRef>, Option<Rc<str>>, u64),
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
    /// What the menu music's beat reads: the clock of the preview and the control points of the selected map.
    beat: BeatSource,
    /// The preview music's output levels, read once per frame into `beat`.
    levels: osu_audio::MusicLevels,
    /// The welcome intro's piano voice (`AudioEngine::sample_levels`)
    sample_levels: osu_audio::MusicLevels,
    /// The star fountains' samples (`KiaiMenuFountains`)
    fountain_audio: crate::fountain_audio::FountainAudio,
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
    /// "Clear all local scores" was chosen once for this difficulty (md5) at this time; the second choice clears.
    /// Why the lazer screen could not be built (told once).
    lazer_failed: bool,
    /// The set of the lazer screen's selection (a new set restarts the preview).
    lazer_set: Option<u32>,
    /// lazer's player loader and results screen (see [`crate::lazer_flow`]).
    flow: Flow,
    /// The md5 of the difficulty the results screen shows (its scores are looked up by it).
    results_md5: String,
    comparisons: Option<results_comparisons::Comparisons>,
    /// the played score's performance chart, being calculated (`results_comparisons::spawn_played_breakdown`)
    played_breakdown: Option<std::sync::mpsc::Receiver<Option<osu_lazer::results::data::PerformanceBreakdown>>>,
    comparison_worker: results_comparisons::Worker,
    /// lazer's `SessionStatics.LastLocalUserScore` as the offset control reads it: the beatmap's md5 and the hit events of the last play
    last_play: Option<(String, Vec<osu_lazer::results::data::HitEvent>)>,
    /// The beatmap offset the loader's slider was left at (ms), applied by the window's owner when the play starts.
    pub(crate) pending_offset: Option<f64>,
    /// Our own per-map offsets, kept for the run: the loader's slider writes here the moment it moves
    /// (lazer writes `BeatmapInfo.UserSettings.Offset` at once), so Back keeps the change.
    offset_store: crate::offsets::OffsetStore,
    /// The md5 of the difficulty on the loader now (the key its offset is saved under); empty with no loader.
    loader_md5: String,
    /// Whether the window has the focus (the loader waits for it before the play starts).
    window_active: bool,
    /// The sound engine the flow screens' samples play on after the preview let go of it.
    flow_engine: Option<Rc<AudioEngine>>,
    /// The sets the menu music played, oldest first (the random permutation).
    track_history: Vec<usize>,
    /// Test only: the names of the screen sounds that were played, in order.
    #[cfg(test)]
    cues: Vec<String>,
}

impl<'r, 's, 'a> MenuApp<'r, 's, 'a> {
    pub(crate) fn new(lib: &'r Arc<Library>, list: &'s mut StableMenu<'a>, base_mods: osu_core::Mods, args: &'r Args, script: Option<Vec<String>>, engine: Option<Rc<AudioEngine>>, early: Option<(osu_render::FontStore, LazerMenu)>) -> Self {
        let early_none = early.is_none();
        let now = Instant::now();
        let mut app = MenuApp {
            list,
            screens: ScreenFlow::new(base_mods),
            leaving: None,
            select_leaving: None,
            outgoing_player: None,
            loader: None,
            args,
            window: None,
            renderer: None,
            scene: Scene::new(),
            last: now,
            start: now,
            retry_hold: crate::play_keys::RetryHold::default(),
            quick_restart: false,
            exit: None,
            script: script.unwrap_or_default(),
            script_next: now,
            script_at: 0,
            preview: Preview::new(Arc::clone(lib), args, engine),
            cursor: [0.0, 0.0],
            images: MenuImages::new(Arc::clone(lib)),
            first_frame_noted: false,
            fps_cap: args.fps_cap.filter(|c| *c > 0.0),
            monitor_hz: 120.0,
            next_frame: now,
            frame_stats: (0, 0.0, 0.0, 0.0),
            scores_seen: (None, None, 0),
            lib: Arc::clone(lib),
            lazer: None,
            stars_seen: Vec::new(),
            lazer_fonts: early_none.then_some(()).and(lazer_select::wanted().then(crate::skin::asset_dir).flatten()).and_then(|dir| std::thread::Builder::new().name("lazer-select-fonts".into()).spawn(move || Ok((lazer_select::read_fonts(&dir)?, lazer_select::read_fonts(&dir)?))).ok()),
            prebuilt: None,
            early,
            lazer_menu: None,
            beat: BeatSource::default(),
            levels: osu_audio::MusicLevels::default(),
            sample_levels: osu_audio::MusicLevels::default(),
            fountain_audio: Default::default(),
            beat_of: None,
            hold_volume: 1.0,
            script_release: None,
            overlay_seen: false,
            want_options: None,
            want_listing: false,
            lazer_failed: false,
            lazer_set: None,
            flow: Flow::new(lazer_select::wanted().then(crate::skin::asset_dir).flatten()),
            results_md5: String::new(),
            comparisons: None,
            played_breakdown: None,
            comparison_worker: results_comparisons::Worker::default(),
            last_play: None,
            pending_offset: None,
            offset_store: crate::offsets::OffsetStore::open(crate::offsets::OffsetStore::default_path()),
            loader_md5: String::new(),
            window_active: true,
            flow_engine: None,
            track_history: Vec::new(),
            #[cfg(test)]
            cues: Vec::new(),
        };
        if let Some(e) = &app.preview.engine {
            let skin = crate::settings::current().skin;
            app.fountain_audio.load_for_skin(e, skin.as_deref());
        }
        app
    }

    /// Whether the window shows lazer's song select now (Presentation=Lazer and the screen is built).
    fn lazer_on(&self) -> bool {
        self.lazer.is_some() && lazer_select::wanted()
    }

    /// Whether the main menu is the current screen.
    fn main_active(&self) -> bool {
        self.lazer_menu.is_some() && self.lazer_on() && self.screens.screen() == Shown::MainMenu
    }

    /// The main menu receives input while it is current.
    fn main_idle(&self) -> bool {
        self.screens.screen() == Shown::MainMenu
    }

    /// A move of the screen flow that needs no building. A refusal is a bug of the caller: it is logged, the screen stays.
    fn moved(r: Result<(), Refused>) {
        if let Err(e) = r {
            crate::diag_warn!("osu-app: the screen flow refused {} on {:?}", e.call, e.screen);
        }
    }

    /// What the flow asked for goes to the window's owner (`exit`); a refusal is logged.
    fn ask(&mut self, built: Result<Build, Refused>) {
        match built {
            Ok(Build::Nothing) => {}
            Ok(b) => self.exit = Some(b),
            Err(e) => crate::diag_warn!("osu-app: the screen flow refused {} on {:?}", e.call, e.screen),
        }
    }

    /// lazer's toolbar shows on the main menu, song select and the results screen (not on the player loader, which hides the overlays).
    pub(crate) fn toolbar_wanted(&self) -> bool {
        self.lazer_on() && self.lazer_menu.is_some() && matches!(self.screens.screen(), Shown::MainMenu | Shown::SongSelect | Shown::Results)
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
        Self::moved(self.screens.enter_song_select());
        self.leaving = Some(Instant::now());
        self.select_arrives(false);
        if std::env::var_os("OSU_RS_FLOW_TRACE").is_some() {
            println!("flow: song select entered while main menu suspends");
        }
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
        if let Some(l) = self.lazer.as_mut() {
            l.transition(true, resuming, false);
        }
    }

    fn select_leaves(&mut self, focus_selected: bool) {
        self.select_leaving = Some(Instant::now());
        if let Some(l) = self.lazer.as_mut() {
            l.transition(false, false, focus_selected);
        }
    }

    /// Back from the song select (Esc or the footer's Back): the main menu returns (`MainMenu.OnResuming`).
    fn back_to_main(&mut self) {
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

    /// lazer's `PlayerLoader` for `launch` replaces song select (the screen after a pick). `false`: it could not be built and the play
    /// starts straight away, as under the stable presentation.
    pub(crate) fn begin_loader(&mut self, loading: Loading) -> Result<(), Loading> {
        if self.screens.screen() != Shown::Loader {
            return Err(loading);
        }
        if self.build_loader(loading.launch().clone()) {
            self.loader = Some(loading);
            Ok(())
        } else {
            self.quick_restart = false;
            Err(loading)
        }
    }

    /// The loader's screen for `launch`; `false` when it cannot be built.
    fn build_loader(&mut self, launch: Launch) -> bool {
        if !self.lazer_on() {
            return false;
        }
        let Some(r) = self.renderer.as_ref() else { return false };
        let (w, h) = r.size();
        let settings = crate::settings::current();
        let skip = !settings.show_loader;
        let osu = self.lib.read_osu(launch.difficulty).ok();
        let Some((set, diff)) = self.lib.difficulty(launch.difficulty) else { return false };
        let md5 = diff.md5.clone().or_else(|| osu.as_deref().map(osu_core::golden::md5_hex)).unwrap_or_default();
        let epilepsy = osu.as_deref().is_some_and(|b| String::from_utf8_lossy(&b[..b.len().min(16_384)]).lines().any(|l| l.trim() == "EpilepsyWarning: 1"));
        // the loader's `ModDisplay` icons, with each mod's extended information and marker (as in the play's HUD)
        let mods = crate::lazer_hud::hud_mods(&launch.mods, &launch.extras, launch.auto);
        let beatmap = osu_lazer::player_loader::LoaderBeatmap {
            title: set.title.clone(),
            artist: set.artist.clone(),
            difficulty_name: diff.name.clone(),
            source: set.song_source.clone(),
            mapper: set.creator.clone(),
            stars: 0.0,
            epilepsy_warning: epilepsy,
            status: Default::default(),
            mods,
        };
        let stars = diff.star_rating.or_else(|| self.stars_seen.iter().rev().find(|u| u.at == launch.difficulty).map(|u| u.stars));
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
            hitsound_volume: f64::from(settings.hitsound),
            disable_clicks: settings.disable_mouse_buttons,
            beatmap_colours: settings.beatmap_colours,
            beatmap_skins: settings.beatmap_skins,
            // lazer: PlayerSettings/AudioSettings.cs binds the checkbox to `OsuSetting.BeatmapHitsounds` (ours: the setting, else lazer's game.ini)
            beatmap_hitsounds: settings.beatmap_hitsounds.unwrap_or_else(|| crate::lazer_settings::lazer_audio().beatmap_hitsounds),
            offset,
            ..Default::default()
        };
        // a scripted run has no focused window to wait for
        // lazer: ResultsScreen.cs (HotkeyRetryOverlay.Action) `player?.Restart(true)` -> PlayerLoader `QuickRestart`
        let quick = std::mem::take(&mut self.quick_restart);
        let config = osu_lazer::player_loader::LoaderConfig { skip_waiting: skip, require_active_window: self.args.menu_script.is_none(), quick_restart: quick, ..Default::default() };
        if let Err(e) = self.flow.begin_loader([w as f32, h as f32], &beatmap, &values, config, cover, settings.dim) {
            crate::diag_warn!("lazer's player loader is unavailable, the play starts without it: {e}");
            return false;
        }
        if let Some(run) = self.flow.loader.as_mut() {
            if let Some(v) = stars {
                run.set_stars(v);
            }
            run.set_window_active(self.window_active);
            run.mouse_move(self.cursor[0], self.cursor[1]);
            // `BeatmapOffsetControl.ReferenceScore`: the last play of this beatmap in this session
            if let Some((_, events)) = self.last_play.as_ref().filter(|(m, _)| *m == md5) {
                run.set_reference_score(osu_lazer::player_loader::settings::ReferenceScore::from_events(events));
            }
        }
        if self.flow.results.is_some() {
            // lazer: ResultsScreen.OnExiting: `if (!skipExitTransition) this.FadeOut(100)`
            if quick {
                self.comparisons = None;
                self.played_breakdown = None;
                self.flow.drop_results();
            } else {
                self.retire_results();
            }
        } else if self.select_leaving.is_none() {
            self.select_leaves(true);
        }
        self.flow_engine = self.preview.engine.clone();
        self.pending_offset = None;
        self.loader_md5 = md5;
        true
    }

    /// The loader pushed the play: the loader is done and the window goes to the play.
    pub(crate) fn loader_started(&mut self) -> Option<(crate::lazer_flow::LoaderRun, f64)> {
        // lazer: `PlayerLoader.OnSuspending` stops the track before removing its volume adjustment and its
        // filters, "to avoid a volume spike": the preview the loader filtered stops first, here.
        self.preview.suspend();
        crate::track_fx::loader_suspended();
        self.loader = None;
        self.loader_md5.clear();
        crate::settings::save_now();
        self.flow.take_loader()
    }

    /// The loader was left by Back: song select shows again and the preview music comes back.
    pub(crate) fn loader_cancelled(&mut self, kit: &Kit) {
        self.flow.retire_loader();
        self.select_arrives(true);
        if std::env::var_os("OSU_RS_FLOW_TRACE").is_some() {
            println!("flow: loader exiting while song select resumes");
        }
        self.loader = None;
        self.loader_md5.clear();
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

    /// The prepared play is loaded: the loader may push it.
    pub(crate) fn player_loaded(&mut self) {
        if let Some(run) = self.flow.loader.as_mut() {
            run.player_loaded();
        }
    }

    pub(crate) fn prewarm_loader_atlas(&mut self, kit: &mut Kit) {
        if self.flow.loader.is_some() && let Some(host) = self.renderer.as_mut() {
            kit.prewarm_loader_atlas(host);
        }
    }

    /// The results screen for a finished play (`new SoloResultsScreen(score)` pushed on the player's exit), with the map's other local
    /// scores as contracted panels.
    pub(crate) fn show_results(&mut self, handoff: ResultsHandoff, launch: Launch) -> bool {
        self.comparisons = None;
        self.played_breakdown = None;
        let Some(r) = self.renderer.as_ref() else { return false };
        let (w, h) = r.size();
        if !self.lazer_on() {
            return false;
        }
        let Some((set, diff)) = self.lib.difficulty(launch.difficulty) else { return false };
        let stars = diff.star_rating.or_else(|| self.stars_seen.iter().rev().find(|u| u.at == launch.difficulty).map(|u| u.stars)).unwrap_or(0.0);
        let beatmap = osu_lazer::results::data::BeatmapDisplay {
            title: set.title.clone(),
            title_unicode: set.title.clone(),
            artist: set.artist.clone(),
            artist_unicode: set.artist.clone(),
            creator: set.creator.clone(),
            difficulty_name: diff.name.clone(),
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
        let played = results_comparisons::played_score(&handoff, &beatmap, &map, classic, played_path.as_deref(), launch.replay.is_some(), &mut self.last_play);
        let records = crate::scores::records_for(&rec.md5);
        let mut replays = std::collections::HashSet::new();
        if played_path.is_some() {
            replays.insert(rec.date_ms.max(0) as u64);
        }
        let comparisons: Vec<_> = records.into_iter().filter(|r| r.date_ms != rec.date_ms).take(20).map(|record| {
            let path = crate::replays::path_of(&record);
            if path.is_some() {
                replays.insert(record.date_ms.max(0) as u64);
            }
            results_comparisons::Input::read(record, path)
        }).collect();
        self.results_md5 = rec.md5.clone();
        if let Err(e) = self.flow.begin_results([w as f32, h as f32], played, Vec::new(), replays, launch.replay.is_some() || launch.auto, launch.auto) {
            crate::diag_warn!("lazer's results screen is unavailable: {e}");
            return false;
        }
        self.comparisons = self.comparison_worker.start(map, beatmap, handoff.od, comparisons);
        // lazer: the performance chart's calculation runs in the background while its spinner shows
        self.played_breakdown = chart_input.and_then(|bytes| results_comparisons::spawn_played_breakdown(rec.clone(), bytes));
        if let Some(run) = self.flow.results.as_mut() {
            run.track_primary_total(crate::lazer_flow::results_totals(rec), classic);
            run.mouse_move(self.cursor[0], self.cursor[1]);
        }
        self.flow_engine = self.preview.engine.clone();
        true
    }

    pub(crate) fn results_unavailable(&mut self) {
        self.comparisons = None;
        self.played_breakdown = None;
        Self::moved(self.screens.results_unavailable());
        self.select_arrives(true);
    }

    fn retire_results(&mut self) {
        self.comparisons = None;
        self.played_breakdown = None;
        self.flow.retire_results();
    }

    pub(crate) fn take_finished_player(&mut self) -> Option<crate::frame::OutgoingPlayer> {
        if self.outgoing_player.as_ref().is_some_and(crate::frame::OutgoingPlayer::finished) {
            self.outgoing_player.take()
        } else {
            None
        }
    }

    /// One frame of the loader or the results screen, and what it asks for.
    fn update_flow(&mut self) {
        let Some(r) = self.renderer.as_mut() else { return };
        let (w, h) = r.size();
        if let (Shown::Results, Some(run)) = (self.screens.screen(), self.flow.results.as_mut()) {
            run.set_classic_score(crate::settings::classic_score());
            if let Some(load) = self.comparisons.as_ref()
                && !load.update(|row| run.add_comparison(row.score, row.totals))
            {
                self.comparisons = None;
            }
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
            self.played_breakdown = None;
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
        let t0 = Instant::now();
        let loader = self.flow.loader.as_mut().map(|run| {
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
        if std::env::var_os("OSU_RS_FLOW_TRACE").is_some() && t0.elapsed().as_millis() > 20 {
            println!("flow frame took {:.1} ms (loader {}, results {})", t0.elapsed().as_secs_f64() * 1000.0, loader.is_some(), results.is_some());
        }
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
            self.quick_restart = true;
            self.results_action(ResultsAction::Retry);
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
        let mut targets = vec![self.loader_md5.clone()];
        if let Some(loading) = self.loader.as_ref()
            && let Some((set, diff)) = self.lib.difficulty(loading.launch().difficulty)
        {
            for d in &set.difficulties {
                if d.audio_file == diff.audio_file
                    && let Some(m) = d.md5.as_ref()
                    && !targets.iter().any(|t| t == m)
                {
                    targets.push(m.clone());
                }
            }
        }
        for md5 in targets {
            self.offset_store.set_deferred(&md5, ms);
        }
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

    fn results_action(&mut self, a: ResultsAction) {
        match a {
            ResultsAction::Sound(s) => self.flow_sample(&s),
            ResultsAction::Back => {
                self.retire_results();
                Self::moved(self.screens.back());
                if std::env::var_os("OSU_RS_FLOW_TRACE").is_some() {
                    println!("flow: results exiting while song select resumes");
                }
                self.select_arrives(true);
            }
            // `ReplayDownloadButton`'s action for a local replay: the replay player for that score
            ResultsAction::WatchReplay(id) => self.watch_replay(id as i64),
            // `ResultsScreen.OnRetry`: the same map again through the loader (the results stay up until the loader replaces them)
            ResultsAction::Retry => {
                let built = self.screens.retry();
                self.ask(built);
            }
        }
    }

    /// lazer: `OsuGame.PresentScore(score, ScorePresentType.Gameplay)`: the replay of the score saved at `date_ms` for the difficulty of the
    /// results on show, played back through the loader.
    fn watch_replay(&mut self, date_ms: i64) {
        let Some(base) = self.screens.launch().cloned() else { return };
        let Some(rec) = crate::scores::records_for(&self.results_md5).into_iter().find(|r| r.date_ms == date_ms) else { return };
        match self.replay_launch(&rec, base.difficulty) {
            Ok(l) => {
                let built = self.screens.watch_replay(l);
                self.ask(built);
            }
            Err(e) => self.screens.tell(e),
        }
    }

    /// What starts the replay of `rec` on `difficulty`: the file's mods and speed, the file as the input.
    fn replay_launch(&self, rec: &crate::scores::ScoreRecord, difficulty: osu_library::DifficultyRef) -> Result<Launch, String> {
        let path = crate::replays::path_of(rec).ok_or("this score has no replay file")?;
        let replay = crate::replays::read(&path)?;
        if !replay.beatmap_md5.eq_ignore_ascii_case(&rec.md5) {
            return Err("The replay belongs to a different beatmap revision.".into());
        }
        let setup = crate::replays::setup_of(&replay)?;
        Ok(Launch { difficulty, rate: setup.mods.rate, mods: setup.mods, extras: setup.extras, auto: false, replay: Some(path) })
    }

    /// A click on a row of song select's local ranking: lazer presents that score's results (`SoloResultsScreen`), whose replay button
    /// watches the replay.
    fn open_clicked_scores(&mut self) {
        if self.screens.screen() != Shown::SongSelect {
            return;
        }
        let scores = self.lazer.as_mut().map(|l| l.take_score_clicks()).unwrap_or_default();
        let Some(id) = scores.last() else { return };
        self.watch_score(id);
    }

    /// Opens the results of the saved play identified by the clicked row.
    fn watch_score(&mut self, id: &ScoreId) {
        if self.screens.screen() != Shown::SongSelect {
            return;
        }
        let Some(rec) = crate::scores::records_for(&id.md5).into_iter().find(|r| r.date_ms == id.date_ms) else { return };
        let read_revision = |d| {
            let bytes = self.lib.read_osu(d).ok()?;
            (osu_core::golden::md5_hex(&bytes) == id.md5.as_ref()).then_some((d, bytes))
        };
        let revision = self.list.menu.selection().and_then(read_revision).or_else(|| {
            let (set, index) = lazer_select::find_md5(&self.lib, &id.md5)?;
            read_revision(osu_library::DifficultyRef { set: osu_library::SetId(set as usize), index: index as usize })
        });
        let Some((d, bytes)) = revision else {
            self.screens.tell("The beatmap revision for this score is unavailable.");
            return;
        };
        let od = osu_core::load_playable(&bytes, &osu_core::Mods::none()).map_or(5.0, |m| f64::from(m.difficulty.od));
        let launch = Launch { difficulty: d, mods: osu_core::Mods::none(), extras: crate::mod_extras::ModExtras::default(), rate: 1.0, auto: false, replay: None };
        let handoff = ResultsHandoff { record: rec, map_bytes: Some(bytes.into()), hits: Vec::new(), events: Vec::new(), od, auto: false };
        if let Ok(Build::Results(l)) = self.screens.show_score(launch) {
            // lazer: ISongSelect.PresentScore pushes SoloResultsScreen and suspends song select.
            if self.show_results(handoff, l) {
                self.select_leaves(true);
            } else if self.screens.screen() == Shown::Results {
                self.results_unavailable();
            }
        }
    }

    /// A key on the loader or the results screen (repeats are not sent).
    fn flow_key(&mut self, event: &winit::event::KeyEvent) {
        if event.repeat {
            return;
        }
        let PhysicalKey::Code(code) = event.physical_key else { return };
        // lazer: `ResultsScreen` adds a `HotkeyRetryOverlay` for a play's results: `BeginConfirm` on the QuickRetry key, `AbortConfirm` on its release
        if code == crate::keys::active().quick_retry && self.screens.screen() == Shown::Results && self.flow.results.as_ref().is_some_and(|r| r.has_hotkey_retry()) {
            let now = self.start.elapsed().as_secs_f64() * 1000.0;
            if event.state == ElementState::Pressed {
                self.retry_hold.press(now, crate::settings::hold_delay());
            } else {
                self.retry_hold.release_with(now, crate::settings::hold_delay());
            }
        }
        let Some(k) = crate::lazer_flow::key_of(code) else { return };
        let down = event.state == ElementState::Pressed;
        if let Some(run) = self.flow.loader.as_mut() {
            run.key(k, down);
        }
        if let Some(run) = self.flow.results.as_mut() {
            run.key(k, down);
        }
    }

    /// A `--menu-script` word on the loader or the results screen: a key (`esc`, `enter`, a letter).
    fn flow_script_word(&mut self, word: &str) {
        if let Some(k) = lazer_menu::script_ui_key(word) {
            if let Some(run) = self.flow.loader.as_mut() {
                run.key(k, true);
                run.key(k, false);
            }
            if let Some(run) = self.flow.results.as_mut() {
                run.key(k, true);
                run.key(k, false);
            }
        }
    }

    /// Reads the control points of the selected map's file when the selection changed (the menu music's beat). Returns the new map's title
    /// and artist for the song ticker.
    fn sync_beat(&mut self) -> Option<(String, String)> {
        let sel = self.list.menu.selection();
        if sel == self.beat_of {
            return None;
        }
        self.beat_of = sel;
        let points = sel.and_then(|d| self.lib.read_osu(d).ok()).map(|b| lazer_menu::parse_control_points(&b));
        lazer_menu::set_points(&mut self.beat, points);
        sel.and_then(|d| self.lib.difficulty(d)).map(|(set, _)| (set.title.clone(), set.artist.clone()))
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
        lazer_menu::set_clock(&mut self.beat, self.preview.track_time_ms());
        match self.preview.engine.as_ref() {
            Some(e) => e.music_levels(&mut self.levels),
            None => self.levels = osu_audio::MusicLevels::default(),
        }
        lazer_menu::set_levels(&mut self.beat, &self.levels);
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
        let actions = m.frame(&self.beat);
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
            MenuAction::Fountain(f) => {
                // lazer: KiaiMenuFountains.Shoot plays the sounds only `if (host.IsActive.Value)` (background windows stay quiet)
                let starts = matches!(f, osu_lazer::star_fountain::FountainSound::Shoot | osu_lazer::star_fountain::FountainSound::LoopStart);
                if let Some(e) = self.preview.engine.as_ref()
                    && (self.window_active || !starts)
                {
                    self.fountain_audio.apply(e, &[f]);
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
                // `UsingThemedIntro`: `MenuMusic` on and the intro's own beatmap set found (or imported from the resources)
                let themed = crate::settings::menu_music() && self.themed_track(kind).is_some();
                // lazer: IntroCircles / IntroWelcome / IntroTriangles `MenuVoice` samples (the themed triangles have none)
                let voices: &[&str] = match kind {
                    IntroKind::Circles => &["Intro/welcome"],
                    IntroKind::Welcome => &["Intro/Welcome/welcome", "Intro/Welcome/welcome_piano"],
                    IntroKind::Triangles if !themed => &["Intro/welcome"],
                    IntroKind::Triangles => &[],
                };
                if let (Some(m), Some(e)) = (self.lazer_menu.as_mut(), self.preview.engine.clone()) {
                    for name in voices {
                        // `MenuVoice` off: no welcome voice (and no goodbye); the welcome piano is not a voice
                        if crate::settings::menu_voice() || name.ends_with("piano") {
                            m.samples.play(&e, &osu_lazer::song_select::host::HostSample { name: (*name).into(), frequency: 1.0, volume: 1.0, balance: 0.0 });
                        }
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
                println!("startup: interactive main menu {:.0} ms after process start", crate::hub::since_start_ms());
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

    /// A key on lazer's main menu. Repeats are not sent (nothing in the menu uses them; the hold of Esc is timed by the screen).
    fn main_key(&mut self, event: &winit::event::KeyEvent) {
        if event.repeat || !self.main_idle() {
            return;
        }
        let PhysicalKey::Code(code) = event.physical_key else { return };
        if let (Some(k), Some(m)) = (lazer_menu::ui_key(code), self.lazer_menu.as_mut()) {
            m.key(k, event.state == ElementState::Pressed);
        }
    }

    /// A `--menu-script` word on lazer's main menu: a key (a letter, `enter`, `esc`), `hold` (Esc held for 600 ms), `solo` (straight to
    /// the song select).
    fn main_script_word(&mut self, word: &str) {
        match word.to_ascii_lowercase().as_str() {
            "solo" => {
                if let Some(m) = self.lazer_menu.as_mut() {
                    m.suspend();
                }
                self.enter_select();
            }
            // test only: the music jumps to 1 s before its end (the menu then plays the next track)
            "end" => {
                if let Some(e) = self.preview.engine.as_ref()
                    && self.preview.segment_done
                {
                    e.seek((self.preview.segment_ms - 1000.0).max(0.0));
                }
            }
            "hold" => {
                if let Some(m) = self.lazer_menu.as_mut() {
                    m.key(osu_ui::Key::ESCAPE, true);
                    self.script_release = Some((Instant::now() + Duration::from_millis(600), osu_ui::Key::ESCAPE));
                }
            }
            w => {
                if let (Some(k), Some(m)) = (lazer_menu::script_ui_key(w), self.lazer_menu.as_mut()) {
                    m.key(k, true);
                    m.key(k, false);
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
        Ok((LazerSelect::new(Arc::clone(&self.lib), fonts, assets, size), menu))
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
    fn ensure_lazer(&mut self) {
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
            Ok((mut l, menu)) => {
                self.scores_seen = (None, None, 0);
                // the window's first menu picture is read on the worker (the intro hides it for seconds); the first frame does not wait
                l.menu_bg.set_first_load_async(true);
                // the ratings that came before this screen existed
                l.apply_stars(&self.stars_seen);
                // the game opens on lazer's main menu (no intro sequence yet)
                l.set_menu_intro_welcome(menu.intro_kind() == osu_lazer::main_menu::intro_any::IntroKind::Welcome);
                self.lazer_menu = Some(menu);
                self.leaving = None;
                Self::moved(self.screens.main_menu_ready());
                self.preview.looping = false;
                // lazer: IntroScreen.LoadComplete with MenuMusic on: a random usable set (`RNG.Next`) is the first beatmap, its
                // picture behind the main menu (background source Beatmap)
                self.select_random_start();
                lap("ensure_lazer: select_random_set", &mut t);
                if let Some(d) = self.list.menu.selection() {
                    l.select(d.set.0 as u32, d.index as u16);
                    lap("ensure_lazer: lazer select", &mut t);
                    self.preview.selected(d, true);
                    lap("ensure_lazer: preview.selected (random set)", &mut t);
                }
                // lazer: `IntroScreen.load` with `MenuMusic` on: the themed beatmap of the intro is the first track (its set is hidden from the lists)
                if crate::settings::menu_music()
                    && let Some(kind) = self.lazer_menu.as_ref().map(|m| m.intro_kind())
                    && let Some(track) = self.themed_track(kind)
                {
                    lap("ensure_lazer: themed_track", &mut t);
                    self.preview.selected(track, true);
                    lap("ensure_lazer: preview.selected (themed)", &mut t);
                }
                // the practice options of an earlier run are the selected mods the footer shows
                let options = *self.list.menu.options();
                l.mods_changed(&options);
                lap("ensure_lazer: mods_changed", &mut t);
                self.lazer = Some(l);
            }
            Err(e) => {
                self.lazer_failed = true;
                crate::diag_warn!("lazer song select unavailable, the stable list is shown: {e}");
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

    /// Moves the old menu's cursor to a random set's first difficulty (a different one each session); the lazer screens follow it.
    fn select_random_start(&mut self) {
        self.select_random_set();
    }

    /// lazer: `MusicController.NextTrack` with `RandomPermutation` (`MenuMusic` on): another random set than the ones played lately.
    /// The menu's cursor moves to it and the lazer screens, the picture and the music follow. `false`: no usable set.
    fn next_track(&mut self) -> bool {
        if !self.select_random_set() {
            return false;
        }
        let Some(d) = self.list.menu.selection() else { return false };
        println!("menu music: the track ended, next set {}", d.set.0);
        if let Some(l) = self.lazer.as_mut() {
            l.select(d.set.0 as u32, d.index as u16);
        }
        self.lazer_set = Some(d.set.0 as u32);
        self.preview.plan_next(TrackStart::Zero, Some(Instant::now() + Duration::from_millis(NEXT_TRACK_DELAY_MS)), Some((NEXT_TRACK_FADE_MS, false)));
        self.preview.selected(d, true);
        true
    }

    /// Moves the old menu's cursor to a random set that was not played lately (and the history to it). `false`: none found.
    fn select_random_set(&mut self) -> bool {
        let n = self.lib.sets().len();
        if n == 0 {
            return false;
        }
        let mut x = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64) | 1;
        for round in 0..2 {
            // a few tries: a set the menu's list hides (no osu!standard difficulty) or without a picture is skipped
            for _ in 0..64 {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                let d = DifficultyRef { set: osu_library::SetId((x % n as u64) as usize), index: 0 };
                if self.track_history.contains(&d.set.0) {
                    continue;
                }
                // a set with a picture: the menu shows it (lazer would also take one without, and show its default picture)
                let has_picture = self.lib.sets().get(d.set.0).is_some_and(|s| s.difficulties.iter().any(|x| !x.background_file.is_empty()));
                if has_picture && self.list.menu.select(d) {
                    self.track_history.push(d.set.0);
                    return true;
                }
            }
            // every usable set was played: the permutation starts again
            if round == 0 {
                let last = self.track_history.last().copied();
                self.track_history.clear();
                self.track_history.extend(last);
            }
        }
        false
    }

    /// Swaps in a library reopened after the stable scan: the menu keeps its search, options and selection (by md5);
    /// the preview and the picture workers read from the new one. `shared` is the same library as `lib`, kept for the
    /// rest of the run (the menu borrows it for as long as the shell lives).
    pub(crate) fn swap_library(&mut self, lib: Arc<Library>, shared: &'static Library, model: osu_menu::PreparedModel) {
        self.list.menu.replace_library_with(shared, model);
        self.preview.lib = Arc::clone(&lib);
        let reserved = self.images.slots_reserved;
        self.images = MenuImages::new(Arc::clone(&lib));
        self.images.slots_reserved = reserved;
        self.scores_seen = (None, None, 0);
        // The new library's indices differ: its ratings come again from the rater started for it.
        self.stars_seen.clear();
        if let Some(l) = self.lazer.as_mut() {
            l.replace_library(Arc::clone(&lib));
        }
        self.lib = lib;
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
        let mut t = Instant::now();
        let stable = crate::settings::presentation() == crate::settings::Presentation::Stable;
        if stable && kit.ui.is_none() {
            kit.ui = Some(crate::ui_assets::UiAssets::load(&mut host));
        }
        // The stable menu's fonts, thumbnail and background slots and skin pictures are what the stable menu draws; under
        // Presentation=Lazer lazer's screens draw instead and none of it is made (a 64 MB image page and the skin's art).
        if stable {
            self.set_up_stable_menu(&mut host, kit);
        }
        lap("attach: stable menu art", &mut t);
        self.list.menu.draw_cursor = true;
        let (w, h) = host.size();
        self.renderer = Some(host);
        self.window = window;
        self.refresh_monitor_hz();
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
        if let Some(d) = self.list.menu.selection() {
            self.preview.selected(d, true);
        }
        lap("attach: preview.selected", &mut t);
        crate::hub::prebuild_overlays((w, h), self.toolbar_wanted());
        // The Triangles intro logo's two standalone pictures (1295x1295) upload here, not on the frame the logo first draws
        // (`LOGO_1`, about 2.09 s in), where their upload cost a 20-30 ms render submit in the idle probe. Their PNG decode
        // happened on the warm-up thread (`Assets::warm_intro_logos`); only the GPU upload (with its CPU mip levels) is here.
        // The lap restarts so it measures this upload alone, not the settings build above it.
        t = Instant::now();
        let intro_images = self.lazer_menu.as_ref().map_or_else(Vec::new, |menu| menu.intro_prewarm_images());
        if !intro_images.is_empty()
            && let Some(host) = self.renderer.as_mut()
        {
            host.prewarm_ui_images(&intro_images);
            lap("attach: intro logo pictures uploaded", &mut t);
        }
    }

    /// Gives the stable menu its fonts, pictures and image slots (once per renderer).
    fn set_up_stable_menu(&mut self, host: &mut Renderer, kit: &Kit) {
        if !self.images.slots_reserved {
            self.list.menu.clear_ui();
            if let Some(u) = kit.ui.as_ref().and_then(|u| u.menu_ui()) {
                self.list.menu.set_ui(u);
            }
            menu_images::reserve_slots(host, &mut self.list.menu);
            self.images.slots_reserved = true;
        }
        crate::ui_assets::install_menu_pictures();
    }

    /// The player switched to Presentation=Stable with the menu up: loads the stable art and gives the menu its use.
    pub(crate) fn load_stable_ui(&mut self, kit: &mut Kit) {
        let Some(mut host) = self.renderer.take() else { return };
        kit.ui = Some(crate::ui_assets::UiAssets::load(&mut host));
        self.set_up_stable_menu(&mut host, kit);
        self.renderer = Some(host);
    }

    /// Whether the menu's preview holds the sound engine (it does not between `release_audio` and the menu's return).
    pub(crate) fn audio_held(&self) -> bool {
        self.preview.engine.is_some()
    }

    /// The play did not start: the preview takes the engine again and plays the selection.
    pub(crate) fn resume_audio(&mut self, kit: &Kit) {
        self.preview.resume(kit.audio.clone());
        if let Some(d) = self.list.menu.selection() {
            self.preview.selected(d, true);
        }
    }

    /// Lets go of the sound engine (a play is about to replace it; an exclusive device cannot be opened twice).
    pub(crate) fn release_audio(&mut self) {
        self.preview.suspend();
    }

    /// Gives the window and renderer to the play: the music preview stops and lets go of the sound device.
    pub(crate) fn detach(&mut self) -> Option<(Arc<Window>, Renderer)> {
        self.comparisons = None;
        self.preview.suspend();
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
        let track = self.preview.track_time_ms();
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
                self.list.menu.set_options(crate::lazer_mods::options_from_mods(&mods));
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
            // the preset column added or deleted one of osu-rs's own presets
            HostEvent::PresetsChanged(own) => crate::mod_presets::save_own(&own),
            // the collection dropdown's selection changed or a missing saved collection fell back to "All beatmaps"
            HostEvent::CollectionFilterChanged(id) => {
                crate::settings::update(|s| s.song_select_collection_filter = id);
            }
            // the collection dropdown's +/- button changed a membership: save it as osu-rs's own (lazer's realm
            // write in `addOrRemove` stays offline; its collections are read-only here)
            HostEvent::CollectionToggled(collection) => {
                crate::own_collections::upsert_and_save(&collection);
            }
            // the star difficulty range slider's bounds changed
            HostEvent::StarBoundsChanged(min, max) => {
                crate::settings::update(|s| {
                    s.display_stars_minimum = min;
                    s.display_stars_maximum = max;
                });
            }
            // a local score's context menu: "Use these mods" sets the play's mods to the score's (`SelectedMods.Value = copyableMods`)
            // shortcut: the row keeps only the mod codes joined (no settings, no rate), cut into two letters each; the mods come with their
            // defaults, a code that is not a lazer mod is dropped. Upgrade by keeping the score's `Mod` list on the row.
            HostEvent::Details(osu_lazer::song_select::details::DetailsEvent::ScoreMenu(action, score)) => {
                if action == osu_lazer::song_select::details::ScoreMenuAction::WatchReplay {
                    // the menu's "Watch replay": the same as a click on the row (lazer presents the results, whose replay button watches it)
                    self.watch_score(&score.id);
                } else if action == osu_lazer::song_select::details::ScoreMenuAction::UseTheseMods {
                    let mods: Vec<osu_lazer::mod_select::model::Mod> = score
                        .mods
                        .as_bytes()
                        .chunks(2)
                        .filter_map(|c| std::str::from_utf8(c).ok())
                        .filter_map(osu_lazer::mod_select::model::ModDef::find)
                        .map(osu_lazer::mod_select::model::Mod::new)
                        .collect();
                    self.lazer_event(HostEvent::ModsChanged(mods));
                }
            }
            // the hold on `LocalScoreDeleteDialog`'s button completed
            HostEvent::DeleteScore(id) => {
                let text = match crate::scores::delete_score(&id.md5, id.date_ms) {
                    Ok(true) => "Deleted the score".to_string(),
                    Ok(false) => "That score is already gone".to_string(),
                    Err(e) => format!("Could not delete the score: {e}"),
                };
                self.screens.notice = Some(crate::notice::Notice::new(text));
            }
            // the hold on `BeatmapClearScoresDialog`'s button completed (`BeatmapManager.ClearAllScores`)
            HostEvent::ClearScores(md5) => {
                let text = match crate::scores::clear_map(&md5) {
                    Ok(0) => "No local scores on this difficulty".to_string(),
                    Ok(n) => format!("Cleared {n} local score{}", if n == 1 { "" } else { "s" }),
                    Err(e) => format!("Could not clear the scores: {e}"),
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
        let Some(sel) = self.lazer.as_ref().and_then(|l| l.host.screen.selected) else { return };
        match action {
            // lazer: `SelectAndRun(beatmap, OnStart)`: the same start as Enter
            OptionsAction::Play => self.lazer_event(HostEvent::Screen(ScreenEvent::Play(sel.0, sel.1, false))),
            // `Clear all local scores` is asked by the host's dialog overlay (`HostEvent::ClearScores` when confirmed)
            OptionsAction::ClearScores => {}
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
        match next {
            Build::Nothing => {}
            other => self.exit = Some(other),
        }
    }

    /// A `--menu-script` word on lazer's screen: a key, or text for the search box.
    fn lazer_script_word(&mut self, word: &str) {
        // test only: `move:fx;fy` puts the pointer at that fraction of the window, `click` presses and releases the left button
        if word == "click" || word.starts_with("move:") {
            let at = word.strip_prefix("move:").and_then(|xy| xy.split_once(';')).and_then(|(x, y)| Some((x.parse::<f32>().ok()?, y.parse::<f32>().ok()?)));
            let size = self.renderer.as_ref().map(|r| r.size());
            if let (Some(l), Some((w, h))) = (self.lazer.as_mut(), size) {
                if let Some((fx, fy)) = at {
                    self.cursor = [fx * w as f32, fy * h as f32];
                    l.host.mouse = Some(osu_ui::v2(self.cursor[0], self.cursor[1]));
                    l.host.mouse_move(self.cursor[0], self.cursor[1]);
                } else {
                    l.host.mouse_button(osu_ui::MouseButton::Left, true);
                    l.host.mouse_button(osu_ui::MouseButton::Left, false);
                }
            }
            return;
        }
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
        if std::env::var_os("OSU_RS_FLOW_TRACE").is_some() {
            println!("script word {:?} at {:.0} ms of the run (screen {:?})", word, crate::hub::since_start_ms(), self.screens.screen());
        }
        self.script_next = Instant::now() + script_step();
        // test only: `shot` saves the frame on screen (F12's screenshot)
        if word == "shot" {
            crate::screenshot::request();
            return;
        }
        if self.main_active() {
            self.main_script_word(&word);
            return;
        }
        if self.flow_active() {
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

    fn refresh_monitor_hz(&mut self) {
        self.monitor_hz = self
            .window
            .as_ref()
            .and_then(|w| w.current_monitor())
            .and_then(|m| m.refresh_rate_millihertz())
            .map_or(120.0, |mhz| f64::from(mhz) / 1000.0);
        crate::fps_view::set_monitor_hz(self.monitor_hz);
    }

    /// The rate the menu is drawn at: the user's frame cap, else (limit Unlimited) twice the monitor's refresh, as an
    /// idle menu gains nothing from 1000 fps and burns a core; input still wakes the loop at once (`WaitUntil`).
    /// VSync paces itself in the swap chain, so it gets no extra cap.
    fn pace_cap(&self) -> Option<f64> {
        pace_cap_of(self.fps_cap, self.monitor_hz)
    }
}

/// The menu's per-frame pace cap from an explicit FPS cap and the cached monitor refresh rate (lock-free).
pub fn pace_cap_of(fps_cap: Option<f64>, monitor_hz: f64) -> Option<f64> {
    if fps_cap.is_some() {
        return fps_cap;
    }
    if crate::settings::frame_limit() == crate::settings::FrameLimit::VSync {
        return None;
    }
    Some((monitor_hz * 2.0).clamp(120.0, 600.0))
}

/// One `startup:` line for a step of the span between the toolbar and the first frame; restarts the lap timer.
fn lap(what: &str, t: &mut Instant) {
    println!("startup: {what} {:.1} ms (at {:.0} ms)", t.elapsed().as_secs_f64() * 1000.0, crate::hub::since_start_ms());
    *t = Instant::now();
}

impl<'r, 's, 'a> MenuApp<'r, 's, 'a> {

    fn frame(&mut self) {
        let t0 = Instant::now();
        let gap = (t0 - self.last).as_secs_f64() * 1000.0;
        // The next frame is one period after this one's due time (so the average rate holds), never in the past.
        if let Some(cap) = self.pace_cap() {
            self.next_frame = (self.next_frame + Duration::from_secs_f64(1.0 / cap)).max(t0);
        }
        self.frame_inner();
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        let st = &mut self.frame_stats;
        if st.0 == 0 {
            println!("startup: first frame() (update, draw, present) {ms:.1} ms (at {:.0} ms)", crate::hub::since_start_ms());
        }
        st.0 += 1;
        st.1 += ms;
        // The first frames pay for start-up (pipelines, first upload); they are not the scroll.
        if st.0 > 120 {
            st.2 = st.2.max(ms);
        }
        if st.0 > 120 {
            st.3 = st.3.max(gap);
        }
    }

    /// Fills the local ranking panel when the selection or the saved scores changed.
    fn sync_scores(&mut self) {
        let Some(d) = self.list.menu.selection() else { return };
        let ver = crate::scores::version();
        let moved = self.scores_seen.0 != Some(d);
        if moved && let Some(l) = self.lazer.as_mut() {
            // a new difficulty: the footer's map numbers and the mod-adjusted stars follow it
            let options = *self.list.menu.options();
            l.mods_changed(&options);
        }
        if !moved && self.scores_seen.2 != ver && let Some(l) = self.lazer.as_mut() {
            // a score was saved (back from a play): the played file may be a newer revision than the one selected
            l.reread_selection();
        }
        let (md5, max_combo) = if self.lazer_on() && let Some(l) = self.lazer.as_ref() {
            l.selection_score_details(d)
        } else {
            (None, None)
        };
        let key = (Some(d), md5, ver);
        if self.scores_seen == key {
            return;
        }
        self.scores_seen = key;
        let rows = if self.lazer_on() && let Some(l) = self.lazer.as_mut() {
            let md5 = self.scores_seen.1.clone();
            let records = md5.as_deref().map(crate::scores::records_for).unwrap_or_default();
            let rows: Vec<_> = records.iter().map(crate::scores::ScoreRecord::row).collect();
            let misses: Vec<_> = records.iter().map(|r| r.miss).collect();
            let replays: Vec<_> = records.iter().map(|r| crate::replays::path_of(r).is_some()).collect();
            l.set_map_max_combo(max_combo);
            l.set_scores(md5, &rows, &misses, &replays);
            rows
        } else {
            let md5 = self.lib.difficulty(d).and_then(|(_, diff)| diff.md5.clone())
                .or_else(|| self.lib.read_osu(d).ok().map(|b| osu_core::golden::md5_hex(&b)));
            md5.as_deref().map(crate::scores::rows_for).unwrap_or_default()
        };
        self.list.menu.set_scores(d, rows);
    }

    fn frame_inner(&mut self) {
        // the first frame is timed in steps (`startup:` laps); later frames are not
        let mut ft = (!self.first_frame_noted).then(Instant::now);
        macro_rules! fl {
            ($what:expr) => {
                if let Some(t) = ft.as_mut() {
                    lap(concat!("first frame: ", $what), t);
                }
            };
        }
        let script_done = self.script_at >= self.script.len();
        if let Some(limit) = self.args.exit_after
            && (self.script.is_empty() || script_done)
            && self.start.elapsed().as_secs_f64() >= limit
        {
            let (n, sum, worst, gap) = self.frame_stats;
            println!("menu: {n} frames, frame() average {:.3} ms, worst {worst:.2} ms, worst gap between frames {gap:.1} ms", sum / f64::from(n.max(1)));
            self.exit = Some(self.screens.quit());
            return;
        }
        self.ensure_lazer();
        fl!("ensure_lazer");
        self.script_step();
        if self.exit.is_some() {
            return;
        }
        // The swap chain's wait (frame latency, vsync) comes first; what the frame shows
        // is worked out after it.
        let image = match self.renderer.as_ref() {
            Some(r) => match r.acquire() {
                Ok(f) => Some(f),
                Err(e) => {
                    crate::diag_warn!("render error: {e}");
                    self.exit = Some(self.screens.quit());
                    return;
                }
            },
            None => None,
        };
        fl!("swap chain acquire");
        // The time step is read after the wait, so the motion it drives matches the moment the frame is shown.
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32();
        self.last = now;
        if self.main_active() {
            self.update_main();
        } else if self.flow_active() {
            self.update_flow();
        } else if self.lazer_on() {
            self.update_lazer();
        } else {
            let next = self.list.update(&mut self.screens, dt);
            self.after(next);
        }
        fl!("update (menu, lazer, flow)");
        self.preview.tick();
        fl!("preview.tick");
        // lazer: the track mixer's filters and volume adjustments (a dialog's duck, the loader's fade), moved by this frame's clock
        if let Some(e) = self.flow_engine() {
            crate::track_fx::apply(&e);
        }
        if self.preview.take_ended() && self.main_idle() && self.preview.outro.is_none() {
            self.next_track();
        }
        self.sync_scores();
        self.open_clicked_scores();
        fl!("sync_scores, open_clicked_scores");
        if self.leaving.is_some_and(|at| at.elapsed() >= MAIN_FADE_OUT) {
            if let Some(m) = self.lazer_menu.as_mut() {
                m.tick_outgoing();
            }
            self.leaving = None;
        }
        if self.select_leaving.is_some_and(|at| at.elapsed() >= SELECT_EXIT) {
            if let Some(l) = self.lazer.as_mut() {
                l.finish_outgoing();
            }
            self.select_leaving = None;
        }
        let main_on = self.main_active();
        let flow_on = self.flow_active();
        let Some(host) = self.renderer.as_mut() else { return };
        // Minimised or hidden: nothing can be drawn.
        if !image.as_ref().is_some_and(osu_render::Frame::is_drawable) {
            return;
        }
        let (w, h) = host.size();
        self.scene.clear();
        let lazer_on = self.lazer.is_some() && lazer_select::wanted();
        if flow_on {
            // the loader or the results screen over the beatmap's picture
            let level = self.flow.loader.as_ref().map(|r| r.level()).or_else(|| self.flow.results.as_ref().map(|r| r.level())).unwrap_or(1.0);
            if let Some(mut l) = self.lazer.take() {
                l.draw_picture(&mut self.scene, w as f32, h as f32, level);
                self.lazer = Some(l);
            }
            if self.select_leaving.is_some() && let Some(l) = self.lazer.as_mut() {
                l.draw_outgoing(&mut self.scene, w as f32, h as f32);
            }
            self.flow.draw_outgoing(&mut self.scene, [w as f32, h as f32]);
            let t0 = Instant::now();
            if let Some(run) = self.flow.loader.as_mut() {
                run.draw(&mut self.scene);
            }
            if let Some(outgoing) = self.outgoing_player.as_mut() {
                outgoing.draw(&mut self.scene, [w as f32, h as f32]);
            }
            if let Some(run) = self.flow.results.as_mut() {
                run.draw(&mut self.scene);
            }
            if std::env::var_os("OSU_RS_FLOW_TRACE").is_some() && t0.elapsed().as_millis() > 20 {
                println!("flow draw took {:.1} ms", t0.elapsed().as_secs_f64() * 1000.0);
            }
        } else if main_on {
            // lazer's main menu over the beatmap's picture
            if let (Some(mut l), Some(mut m)) = (self.lazer.take(), self.lazer_menu.take()) {
                l.draw_menu_picture(&mut self.scene, w as f32, h as f32, m.background_level());
                m.draw(&mut self.scene);
                if self.select_leaving.is_some() {
                    l.draw_outgoing(&mut self.scene, w as f32, h as f32);
                }
                // lazer: `Game.FadeTo(0.01, exit_delay)` after the goodbye started: everything dims to 1 %
                let black = m.exit_black();
                if black > 0.0 {
                    self.scene.rect([0.0, 0.0], [w as f32, h as f32], [0.0, 0.0, 0.0, black]);
                }
                self.lazer = Some(l);
                self.lazer_menu = Some(m);
            }
        } else if let Some(mut l) = self.lazer.take().filter(|_| lazer_on) {
            // lazer's screen; the stable mods overlay (and its cursor) goes over it while it is open
            if self.leaving.is_some() && let Some(m) = self.lazer_menu.as_mut() {
                m.resize(w as f32, h as f32);
                m.tick_outgoing();
                l.draw_picture(&mut self.scene, w as f32, h as f32, osu_lazer::song_select::background::brightness());
                m.draw_content(&mut self.scene);
                l.draw_content(&mut self.scene, w as f32, h as f32);
            } else {
                l.draw(&mut self.scene, w as f32, h as f32);
            }
            if self.list.menu.overlay_open() {
                self.list.menu.draw_backdrop = false;
                self.list.menu.build(&mut self.scene, w, h);
            }
            if let Some(line) = lazer_select::practice_line(self.list.menu.options()).filter(|_| !l.host.mods_open()) {
                lazer_select::draw_practice_line(&mut self.scene, &line, w as f32, h as f32);
            }
            self.lazer = Some(l);
        } else {
            self.list.menu.draw_backdrop = true;
            self.list.menu.build(&mut self.scene, w, h);
            self.images.pump_host(&mut self.list.menu, host);
        }
        fl!("build the scene");
        if lazer_on && !flow_on {
            self.flow.draw_outgoing(&mut self.scene, [w as f32, h as f32]);
        }
        if let Some(n) = self.screens.notice.as_ref() {
            n.draw(&mut self.scene, w as f32, h as f32);
        }
        // hook (options/overlay): the stats overlay's audio numbers (the preview), then the overlay and the options panel
        if let Some(e) = self.preview.engine.as_ref() {
            crate::hub::feed_audio(e, e.clock().now_ms(), 1.0, e.is_playing());
        }
        crate::hub::paint_host(&mut self.scene, host);
        fl!("overlay paint");
        {
            let r = host;
            let image = image.expect("acquired frame");
            crate::screenshot::before_frame(r);
            let rendered = r.render_to(image, &self.scene);
            crate::screenshot::after_frame(r);
            if let Ok(s) = &rendered {
                crate::hub::frame_rendered(s, r);
            }
            if let Err(e) = rendered {
                crate::diag_warn!("render error: {e}");
                self.exit = Some(self.screens.quit());
            }
        }
        fl!("render (scene to GPU, present)");
        if !self.first_frame_noted {
            self.first_frame_noted = true;
            crate::hub::first_frame_done();
            let mb = crate::overlay::working_set_mb().unwrap_or(0.0);
            println!("startup: first menu frame {:.0} ms after process start, working set {mb:.0} MB", crate::hub::since_start_ms());
            crate::diag::session_set("first_menu_frame_ms", serde_json::json!(crate::hub::since_start_ms().round()));
        }
    }

    /// A key press for the stable menu: its keys go as keys, anything typed goes to the search box.
    fn stable_key(&mut self, event: &winit::event::KeyEvent) {
        let code = match event.physical_key {
            PhysicalKey::Code(c) => Some(c),
            _ => None,
        };
        let hotkey = code.filter(|_| self.list.menu.overlay_open()).and_then(|c| crate::keys::active().mod_of(c));
        if let Some(m) = hotkey {
            // stable's mod select hotkeys (the user's own bindings): the same toggles as the icons.
            if !event.repeat {
                let mut o = *self.list.menu.options();
                if crate::play_keys::toggle_mod(&mut o, m) {
                    self.list.menu.set_options(o);
                }
                // shortcut: a mod this client cannot play with does nothing (its icon is dimmed in the panel).
            }
        } else if let Some(k) = code.and_then(map_key) {
            self.dispatch(Event::Key(k));
        } else if let Some(t) = event.text.as_ref() {
            self.dispatch(Event::Text(t.to_string()));
        }
    }

    /// A key on lazer's screen: navigation, Enter, Esc, F1 to F3 and Shift go to the screen; F4 to F12 are the practice keys (the stable
    /// menu's: speed, Hard Rock, Hidden, AR/CS/OD/HP); anything typed goes to the search box.
    fn lazer_key(&mut self, event: &winit::event::KeyEvent) {
        let pressed = event.state == ElementState::Pressed;
        let code = match event.physical_key {
            PhysicalKey::Code(c) => Some(c),
            _ => None,
        };
        // the open mod select: Tab, Backspace and the letters are its keys (the typed text follows below)
        if let Some(l) = self.lazer.as_mut()
            && l.host.mods_open()
            && let Some(hk) = code.and_then(lazer_select::mods_host_key)
        {
            if hk == HostKey::Ctrl {
                // the modifier of the text boxes (word jumps, Ctrl+A/C/V/X): pressed and released, a held key repeats nothing
                if !event.repeat {
                    l.host.key(hk, pressed);
                }
            } else if pressed && (!event.repeat || matches!(hk, HostKey::Backspace | HostKey::Delete)) {
                l.host.key(hk, true);
            }
        }
        // the open Options popover: the number row presses its items (`Popover.OnPressed`)
        if let Some(l) = self.lazer.as_mut()
            && l.host.options_open()
            && let Some(hk) = code.and_then(lazer_select::popover_host_key)
        {
            if !event.repeat {
                l.host.key(hk, pressed);
            }
            return;
        }
        if let Some(hk) = code.and_then(lazer_select::host_key) {
            // a held F key or Esc acts once; the navigation keys repeat (the framework repeats key bindings)
            let once = matches!(hk, HostKey::F(_) | HostKey::Escape | HostKey::Shift | HostKey::Enter);
            if pressed && event.repeat && once {
                return;
            }
            if let Some(l) = self.lazer.as_mut() {
                l.host.key(hk, pressed);
            }
            return;
        }
        if !pressed {
            return;
        }
        if let Some(k) = code.and_then(map_key) {
            match k {
                Key::Backspace => {
                    if let Some(l) = self.lazer.as_mut() {
                        l.host.backspace();
                    }
                }
                Key::F(n) if n != 10 => self.dispatch(Event::Key(k)),
                _ => {}
            }
            return;
        }
        if let Some(t) = event.text.as_ref() {
            let t: String = t.chars().filter(|c| !c.is_control()).collect();
            if !t.is_empty()
                && let Some(l) = self.lazer.as_mut()
            {
                l.host.type_text(&t);
            }
        }
    }

    pub(crate) fn window_event(&mut self, event: WindowEvent) {
        match event {
            // lazer: OsuGame.AttemptExit -> MainMenu.OnExiting: in the Lazer presentation the close asks for
            // confirmation on the main menu (from song select the menu first becomes current again, as
            // PerformFromMenuRunner makes it current); a second close with the dialog up presses its Ok button.
            WindowEvent::CloseRequested => {
                if self.lazer_on() && self.lazer_menu.is_some() && matches!(self.screens.screen(), Shown::MainMenu | Shown::SongSelect) {
                    if self.screens.screen() == Shown::SongSelect {
                        self.back_to_main();
                    }
                    if let Some(m) = self.lazer_menu.as_mut() {
                        m.request_exit();
                    }
                } else {
                    self.exit = Some(self.screens.quit());
                }
            }
            WindowEvent::Resized(s) => {
                self.refresh_monitor_hz();
                crate::diag::window_resized(s.width, s.height);
                if let Some(r) = self.renderer.as_mut() {
                    r.resize(s.width, s.height);
                }
                self.dispatch(Event::Resized { width: s.width, height: s.height });
            }
            WindowEvent::Moved(_) | WindowEvent::ScaleFactorChanged { .. } => {
                self.refresh_monitor_hz();
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = [position.x as f32, position.y as f32];
                self.dispatch(Event::MouseMove { x: self.cursor[0], y: self.cursor[1] });
                let open = self.list.menu.overlay_open();
                let on_select = matches!(self.screens.screen(), Shown::SongSelect | Shown::Intro);
                if let Some(m) = self.lazer_menu.as_mut().filter(|_| !on_select) {
                    m.mouse_move(self.cursor[0], self.cursor[1]);
                }
                if let Some(run) = self.flow.loader.as_mut() {
                    run.mouse_move(self.cursor[0], self.cursor[1]);
                }
                if let Some(run) = self.flow.results.as_mut() {
                    run.mouse_move(self.cursor[0], self.cursor[1]);
                }
                if let Some(l) = self.lazer.as_mut() {
                    l.host.mouse = Some(osu_ui::v2(self.cursor[0], self.cursor[1]));
                    if !open && on_select {
                        l.host.mouse_move(self.cursor[0], self.cursor[1]);
                    }
                }
            }
            // framework: `CursorInWindow` going false clears hover in every tree the window feeds, as the
            // CursorMoved arm above feeds them (the loader's and results' own screens included)
            WindowEvent::CursorLeft { .. } => {
                let on_select = matches!(self.screens.screen(), Shown::SongSelect | Shown::Intro);
                if let Some(m) = self.lazer_menu.as_mut().filter(|_| !on_select) {
                    m.mouse_leave();
                }
                if let Some(run) = self.flow.loader.as_mut() {
                    run.mouse_leave();
                }
                if let Some(run) = self.flow.results.as_mut() {
                    run.mouse_leave();
                }
                if on_select
                    && let Some(l) = self.lazer.as_mut()
                {
                    l.host.mouse_leave();
                }
            }
            WindowEvent::Focused(active) => {
                self.window_active = active;
                // lazer: osu-framework releases every held key when the window loses focus; a Ctrl held over alt-tab would stay down
                if !active
                    && let Some(l) = self.lazer.as_mut()
                    && l.host.mods_open()
                {
                    l.host.key(HostKey::Ctrl, false);
                }
                if let Some(run) = self.flow.loader.as_mut() {
                    run.set_window_active(active);
                }
                if let Some(m) = self.lazer_menu.as_mut() {
                    m.set_window_active(active);
                }
            }
            WindowEvent::MouseInput { state, button, .. } if self.flow_active() => {
                let b = match button {
                    MouseButton::Left => Some(osu_ui::MouseButton::Left),
                    MouseButton::Right => Some(osu_ui::MouseButton::Right),
                    MouseButton::Middle => Some(osu_ui::MouseButton::Middle),
                    _ => None,
                };
                if let Some(b) = b {
                    let down = state == ElementState::Pressed;
                    if let Some(run) = self.flow.loader.as_mut() {
                        run.mouse_button(b, down);
                    }
                    if let Some(run) = self.flow.results.as_mut() {
                        run.mouse_button(b, down);
                    }
                }
            }
            WindowEvent::MouseWheel { delta, .. } if self.flow_active() => {
                let n = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                if let Some(run) = self.flow.loader.as_mut() {
                    run.scroll(n);
                }
                if let Some(run) = self.flow.results.as_mut() {
                    run.scroll(n);
                }
            }
            WindowEvent::KeyboardInput { event, .. } if self.flow_active() => self.flow_key(&event),
            WindowEvent::MouseInput { state, button, .. } if self.main_active() => {
                let b = match button {
                    MouseButton::Left => Some(osu_ui::MouseButton::Left),
                    MouseButton::Right => Some(osu_ui::MouseButton::Right),
                    MouseButton::Middle => Some(osu_ui::MouseButton::Middle),
                    _ => None,
                };
                if let (Some(b), true) = (b, self.main_idle())
                    && let Some(m) = self.lazer_menu.as_mut()
                {
                    m.mouse_button(b, state == ElementState::Pressed);
                }
            }
            WindowEvent::MouseWheel { delta, .. } if self.main_active() => {
                let n = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                if self.main_idle()
                    && let Some(m) = self.lazer_menu.as_mut()
                {
                    m.scroll(n);
                }
            }
            WindowEvent::KeyboardInput { event, .. } if self.main_active() => self.main_key(&event),
            WindowEvent::MouseInput { state, button, .. } if self.lazer_on() => {
                let down = state == ElementState::Pressed;
                if self.list.menu.overlay_open() {
                    // the stable mods overlay takes the clicks
                    if down && button == MouseButton::Left {
                        self.dispatch(Event::Click { x: self.cursor[0], y: self.cursor[1] });
                    }
                } else if let Some(l) = self.lazer.as_mut() {
                    let b = match button {
                        MouseButton::Left => Some(osu_ui::MouseButton::Left),
                        MouseButton::Right => Some(osu_ui::MouseButton::Right),
                        MouseButton::Middle => Some(osu_ui::MouseButton::Middle),
                        _ => None,
                    };
                    if let Some(b) = b {
                        l.host.mouse_button(b, down);
                    }
                } else if down && button == MouseButton::Left {
                    self.dispatch(Event::Click { x: self.cursor[0], y: self.cursor[1] });
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                self.dispatch(Event::Click { x: self.cursor[0], y: self.cursor[1] });
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let n = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                match self.lazer.as_mut().filter(|_| lazer_select::wanted() && !self.list.menu.overlay_open()) {
                    Some(l) => l.host.scroll(n),
                    None => self.dispatch(Event::Wheel(n)),
                }
            }
            WindowEvent::KeyboardInput { event, .. } if self.lazer_on() && !self.list.menu.overlay_open() => self.lazer_key(&event),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => self.stable_key(&event),
            WindowEvent::RedrawRequested => self.frame(),
            _ => {}
        }
    }

    pub(crate) fn about_to_wait(&mut self, el: &winit::event_loop::ActiveEventLoop) {
        // With a frame cap the loop sleeps until the next frame is due instead of drawing as fast as it can.
        if self.pace_cap().is_some() && Instant::now() < self.next_frame {
            el.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(self.next_frame));
            return;
        }
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
}

// hook (options/overlay): what the options panel changes while the menu is up.
impl MenuApp<'_, '_, '_> {
    /// The music preview's volumes. (Frame limit and the rest are the window owner's.)
    pub(crate) fn apply_settings(&mut self, s: &crate::settings::Settings) {
        self.fps_cap = self.args.cap_after_settings(s.fps_cap()).filter(|c| *c > 0.0);
        if !self.args.mute {
            self.preview.set_volumes(s.master, s.music);
        }
        if let Some(e) = &self.preview.engine {
            self.fountain_audio.load_for_skin(e, s.skin.as_deref());
        }
    }
}

impl Preview {
    fn set_volumes(&mut self, master: f32, music: f32) {
        self.settings.master = master;
        self.settings.music = music;
        self.apply_volumes();
    }
}

#[cfg(test)]
mod tests;
