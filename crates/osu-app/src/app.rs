//! The window: joins rules, sound and drawing.

use crate::args::Args;
use crate::cursor::Trail;
use crate::frame::{compose, RESULT_DELAY_MS};
use crate::hud::{HudInfo, PracticeView};
use crate::input::{InputFrame, Judging};
use crate::loader::Loaded;
use crate::play::PlayMode;
use crate::playfield::{DrawCtx, Playfield};
use crate::practice::{self, Knob, SectionLoop};
use crate::skin::Assets;
use crate::ui_assets::UiAssets;
use crate::offscreen::{load_replay, Replay};
use crate::sounds::{make_plan, AudioSettings, SoundPlan, SoundPlayer, TimedSound};
use osu_audio::{AudioConfig, AudioEngine, Clock, SpeedMode};
use osu_core::{Mods, PlayableBeatmap};
use osu_render::{PresentPreference, RenderConfig, Renderer, Scene};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::platform::run_on_demand::EventLoopExtRunOnDemand;
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

/// The user's lazer plays at 100 % background dim: the screen behind the playfield is black.
pub const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

const SEEK_MS: f64 = 5000.0;

/// How a play ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayEnd {
    /// The window was closed.
    Closed,
    /// Esc was pressed.
    Esc,
    /// Back was chosen on the results screen.
    Finished,
    /// `--exit-after` ran out.
    ExitAfter,
}

const RATE_STEP: f64 = 0.05;
const MIN_RATE: f64 = 0.25;
const MAX_RATE: f64 = 3.0;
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
    /// Times the music engine was rebuilt to change the pitch mode.
    pitch_switches: u32,
}

/// Which screen is up: the play itself, or one of the menus over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Play,
    Pause,
    Fail,
    Results,
}

struct App {
    args: Args,
    pf: Playfield,
    audio: AudioEngine,
    clock: Clock,
    judge: Box<dyn Judging>,
    /// Play mode (the player's input is judged) as opposed to watch mode.
    play: bool,
    /// The `.osu` file and mods the map was built from: a difficulty change builds it again.
    osu_bytes: Vec<u8>,
    mods: Mods,
    audio_bytes: Arc<Vec<u8>>,
    settings: AudioSettings,
    plan: Option<Arc<SoundPlan>>,
    section: SectionLoop,
    notice: Option<(String, Instant)>,
    /// Music speed keeps the pitch (osu-audio's `SpeedMode::PreservePitch`) or changes it with the speed.
    pitch_kept: bool,
    show_ur: bool,
    /// The map time failing stopped the play at (`--fail`).
    fail_at: Option<f64>,
    mouse_buttons: bool,
    /// The hit sounds (`None`: none in this run).
    sounds: Option<SoundPlayer>,
    sound_buf: Vec<TimedSound>,
    /// A recorded replay drives the judge instead of the mouse and keys.
    replay: Option<Replay>,
    /// The debug read-out and key hints (F1).
    debug: bool,
    trail: Trail,
    /// Notes are this many ms later than the music.
    offset: f64,
    offset_changed: Option<Instant>,
    result_shown: bool,
    title: String,
    assets: Assets,
    legacy: Option<crate::legacy::Legacy>,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    scene: Scene,
    input: InputFrame,
    rate: f64,
    paused: bool,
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
    screen: Screen,
    ui: Option<UiAssets>,
    /// The highlighted button of the pause or fail screen.
    sel: usize,
    /// The pointer in window pixels.
    pointer: [f32; 2],
    result: Option<crate::input::Summary>,
    creator: String,
    background_bytes: Option<Vec<u8>>,
    background: Option<osu_menu::Img>,
    /// `--play-keys`: the next one to press.
    key_next: usize,
}

/// Plays one map in a window of its own, as `main` does for song words.
pub fn run(args: Args, loaded: Loaded) -> Result<(), String> {
    let mut el = EventLoop::new().map_err(|e| e.to_string())?;
    run_on(&mut el, args, loaded, false).map(|_| ())
}

/// Plays one map on an existing event loop. With `from_menu` the end of the map also ends the play (see [`PlayEnd`]).
pub fn run_on(event_loop: &mut EventLoop<()>, args: Args, loaded: Loaded, from_menu: bool) -> Result<PlayEnd, String> {
    let audio_bytes = Arc::new(loaded.audio.ok_or("no audio loaded")?);
    // lazer's own volume settings, read only; the flags replace single values; `--mute` silences everything.
    let settings = {
        let s = AudioSettings::load().with_volumes(args.volume, args.music_volume, args.effects_volume);
        if args.mute { s.muted() } else { s }
    };
    // `PreservePitch` keeps the pitch when the speed changes (the osu-audio default, asked for by name here).
    let audio = AudioEngine::new(AudioConfig { speed_mode: SpeedMode::PreservePitch, exclusive: args.exclusive, ..AudioConfig::default() })
        .map_err(|e| format!("audio: {e}"))?;
    audio.load_music(audio_bytes.as_ref().clone()).map_err(|e| format!("audio: {e}"))?;
    // The effects bus stays at 1: the hit sound volume (and lazer's effect volume for the combo break) is in each cue.
    audio.set_volumes(settings.master, settings.music, 1.0);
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
    // Watch mode is a perfect play through the real judge: the same score, health and sounds as a flawless player.
    let play = true;
    let map = Arc::new(loaded.map.clone());
    let mut play_mode = PlayMode::new(Arc::clone(&map));
    let mut sounds = None;
    let mut plan_used = None;
    if !args.no_hitsounds {
        let started = Instant::now();
        let plan = Arc::new(make_plan(&loaded.map, args.skin.as_deref(), &settings, loaded.set_files.as_deref())?);
        let plan_ms = started.elapsed().as_secs_f64() * 1000.0;
        let (player, rep) = SoundPlayer::load(&audio, Arc::clone(&plan))?;
        let st = &plan.stats;
        println!(
            "hit sounds: {} distinct files ({} KiB) loaded in {:.1} ms (lookup {:.1} ms); lookups: map {}, skin {}, fall-back {}, silent on purpose {}, found nothing {}",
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
            eprintln!("hit sound file that does not decode (plays as silence): {u}");
        }
        play_mode = play_mode.with_sounds(Arc::clone(&plan));
        plan_used = Some(plan);
        sounds = Some(player);
    }
    let mut replay = match &args.replay {
        _ if args.auto => Some(crate::autoplay::replay(&map)),
        Some(p) => Some(load_replay(p, &map)?),
        None => None,
    };
    let section = args.loop_points.map_or_else(SectionLoop::new, |(a, b)| SectionLoop::from_points(a, b));
    play_mode.set_enforce_fail(args.fail);
    play_mode.set_section(section.range());
    let judge: Box<dyn Judging> = Box::new(play_mode);
    let pf = Playfield::new(loaded.map);
    let (mods, mouse_buttons) = (args.mods, !args.no_mouse_buttons);
    let rate = args.rate.unwrap_or(args.mods.rate).clamp(MIN_RATE, MAX_RATE);
    let lead_in = pf.lead_in_ms();
    let offset = args.offset;
    audio.set_rate(rate);
    let mut judge = judge;
    judge.set_rate(rate);
    // With a loop and no start time, the play starts where the loop does.
    let first = args.start_at.or_else(|| section.a().map(|a| SectionLoop::target(a, lead_in))).map_or(lead_in, |t| t.max(lead_in));
    audio.seek(first + offset);
    if first > lead_in {
        judge.seek(first);
    }
    if let Some(r) = replay.as_mut() {
        r.seek_to(first);
    }
    let clock = audio.clock();
    let now = Instant::now();
    let mut app = App {
        args,
        pf,
        audio,
        clock,
        judge,
        play,
        osu_bytes: loaded.osu_bytes,
        mods,
        audio_bytes,
        settings,
        plan: plan_used,
        section,
        notice: None,
        pitch_kept: true,
        show_ur: true,
        fail_at: None,
        mouse_buttons,
        sounds,
        sound_buf: Vec::with_capacity(64),
        replay,
        debug: false,
        trail: Trail::new(),
        offset,
        offset_changed: None,
        result_shown: false,
        title: loaded.title,
        assets: Assets::default(),
        legacy: None,
        window: None,
        renderer: None,
        scene: Scene::new(),
        input: InputFrame::default(),
        rate,
        paused: false,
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
        screen: Screen::Play,
        ui: None,
        sel: 0,
        pointer: [0.0, 0.0],
        result: None,
        creator: loaded.creator,
        background_bytes: loaded.background,
        background: None,
        key_next: 0,
    };
    event_loop.set_control_flow(ControlFlow::Poll);
    event_loop.run_app_on_demand(&mut app).map_err(|e| e.to_string())?;
    if let Some(e) = app.failed.take() {
        return Err(e);
    }
    app.report();
    Ok(app.end)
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
    /// Map time now: the music clock, moved by the offset (a positive offset puts the notes later).
    fn map_time(&self) -> f64 {
        self.clock.now_ms() - self.offset
    }

    /// Starts and stops the sounds the judge asked for.
    fn play_sounds(&mut self) {
        let Some(p) = self.sounds.as_mut() else { return };
        self.judge.take_sounds(&mut self.sound_buf);
        p.apply(&self.audio, &self.sound_buf);
        self.sound_buf.clear();
    }

    /// A mouse move, key or button changed `self.input`: the judge hears it with the time it arrived.
    fn input_event(&mut self) {
        if !self.play || self.replay.is_some() {
            return;
        }
        let t = self.map_time();
        self.judge.input(t, &self.input);
        self.play_sounds();
        if self.input.mouse_seen {
            self.trail.push(t, self.input.cursor);
        }
    }

    fn restart(&mut self) {
        self.audio.seek(self.lead_in + self.offset);
        self.judge.reset();
        if let Some(r) = self.replay.as_mut() {
            r.seek_to(self.lead_in);
        }
        self.trail.clear();
        self.result_shown = false;
        self.result = None;
        self.screen = Screen::Play;
        self.fail_at = None;
        self.stats.expect_jump = true;
        if self.paused {
            self.paused = false;
            self.judge.set_paused(false);
        }
        self.play_sounds();
        self.audio.play();
    }

    /// Jumps the play to map time `t`: the music, the judge (objects before `t` are not played), the sounds, the replay.
    fn seek_to(&mut self, t: f64) {
        let t = t.max(self.lead_in);
        self.audio.seek(t + self.offset);
        self.judge.seek(t);
        if let Some(r) = self.replay.as_mut() {
            r.seek_to(t);
        }
        self.play_sounds();
        self.trail.clear();
        self.result_shown = false;
        self.stats.expect_jump = true;
    }

    fn seek_by(&mut self, delta: f64) {
        self.seek_to(self.map_time() + delta);
    }

    fn notify(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), Instant::now()));
    }

    fn set_rate(&mut self, rate: f64) {
        self.rate = rate.clamp(MIN_RATE, MAX_RATE);
        // Rounds away the drift of repeated 0.05 additions.
        self.rate = (self.rate * 100.0).round() / 100.0;
        self.audio.set_rate(self.rate);
        self.judge.set_rate(self.rate);
        self.notify(format!("rate {:.2}x   pitch {}", self.rate, if self.pitch_kept { "kept" } else { "follows speed" }));
    }

    /// Switches the music between keeping its pitch and changing it with the speed. osu-audio takes the mode when
    /// the engine is made, so the engine is made again and the music goes on from where it was.
    fn toggle_pitch(&mut self) {
        let keep = !self.pitch_kept;
        let mode = if keep { SpeedMode::PreservePitch } else { SpeedMode::Resample };
        let cfg = AudioConfig { speed_mode: mode, exclusive: self.args.exclusive, ..AudioConfig::default() };
        let audio = match AudioEngine::new(cfg) {
            Ok(a) => a,
            Err(e) => return self.notify(format!("cannot change the pitch mode: {e}")),
        };
        if let Err(e) = audio.load_music(self.audio_bytes.as_ref().clone()) {
            return self.notify(format!("cannot change the pitch mode: {e}"));
        }
        let was_paused = self.paused;
        // The loops of the old engine stop with the judge's own stop events, then the sound files go to the new one.
        self.judge.set_paused(true);
        self.play_sounds();
        let pos = self.clock.now_ms();
        audio.set_volumes(self.settings.master, self.settings.music, 1.0);
        audio.set_rate(self.rate);
        audio.seek(pos);
        if let Some(plan) = &self.plan {
            match SoundPlayer::load(&audio, Arc::clone(plan)) {
                Ok((mut player, _)) => {
                    if let Some(old) = self.sounds.take() {
                        player.stats = old.stats.clone();
                    }
                    self.sounds = Some(player);
                }
                Err(e) => eprintln!("hit sounds after the pitch change: {e}"),
            }
        }
        if !was_paused {
            audio.play();
        }
        self.clock = audio.clock();
        self.audio = audio;
        self.judge.set_paused(was_paused);
        self.pitch_kept = keep;
        self.stats.expect_jump = true;
        self.stats.pitch_switches += 1;
        self.notify(format!("pitch {}   rate {:.2}x", if keep { "kept" } else { "follows speed" }, self.rate));
    }

    fn nudge_offset(&mut self, delta: f64) {
        self.offset += delta;
        self.offset_changed = Some(Instant::now());
    }

    fn toggle_pause(&mut self) {
        if self.fail_at.is_some() {
            return;
        }
        if self.paused {
            self.audio.play();
        } else {
            self.audio.pause();
        }
        self.paused = !self.paused;
        self.judge.set_paused(self.paused);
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
        // The old judge's loops stop first.
        self.judge.set_paused(true);
        self.play_sounds();
        let map = Arc::new(map);
        let mut pf = Playfield::new((*map).clone());
        if let Some(l) = &self.legacy {
            pf.recolour(l);
        }
        let play = practice::fresh_play(Arc::clone(&map), self.plan.clone(), t, self.rate, self.args.fail, self.section.range());
        self.judge = Box::new(play);
        self.judge.set_paused(self.paused);
        if self.args.auto {
            self.replay = Some(crate::autoplay::replay(&map));
        }
        if let Some(r) = self.replay.as_mut() {
            r.seek_to(t);
        }
        self.pf = pf;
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
            notice: self.notice.as_ref().map(|(t, at)| (t.clone(), at.elapsed().as_secs_f64() * 1000.0)),
            pitch_kept: self.pitch_kept,
            show_ur: self.show_ur,
            failed: self.fail_at,
            fail_on: self.args.fail,
            mouse_buttons: self.mouse_buttons,
        }
    }

    fn key(&mut self, el: &ActiveEventLoop, code: KeyCode, pressed: bool, repeat: bool) {
        match code {
            KeyCode::KeyZ if self.input.z != pressed => {
                self.input.z = pressed;
                self.input_event();
            }
            KeyCode::KeyX if self.input.x != pressed => {
                self.input.x = pressed;
                self.input_event();
            }
            _ => {}
        }
        if !pressed {
            return;
        }
        if self.screen != Screen::Play {
            return self.menu_key(el, code);
        }
        let live = self.fail_at.is_none();
        match code {
            KeyCode::Escape if self.play => {
                self.open_pause();
            }
            KeyCode::Escape => {
                self.end = PlayEnd::Esc;
                el.exit();
            }
            KeyCode::Space if !repeat => self.toggle_pause(),
            KeyCode::ArrowLeft if live => self.seek_by(-SEEK_MS),
            KeyCode::ArrowRight if live => self.seek_by(SEEK_MS),
            KeyCode::BracketLeft => self.set_rate(self.rate - RATE_STEP),
            KeyCode::BracketRight => self.set_rate(self.rate + RATE_STEP),
            KeyCode::KeyR if !repeat => self.restart(),
            KeyCode::F1 if !repeat => self.debug = !self.debug,
            KeyCode::Comma => self.nudge_offset(-1.0),
            KeyCode::Period => self.nudge_offset(1.0),
            KeyCode::KeyI if !repeat => self.set_loop_point(false),
            KeyCode::KeyO if !repeat => self.set_loop_point(true),
            KeyCode::KeyP if !repeat => self.clear_loop(),
            KeyCode::ArrowUp if live => self.nudge_difficulty(Knob::Ar, DIFFICULTY_STEP),
            KeyCode::ArrowDown if live => self.nudge_difficulty(Knob::Ar, -DIFFICULTY_STEP),
            KeyCode::PageUp if live => self.nudge_difficulty(Knob::Cs, DIFFICULTY_STEP),
            KeyCode::PageDown if live => self.nudge_difficulty(Knob::Cs, -DIFFICULTY_STEP),
            KeyCode::KeyT if !repeat => self.toggle_pitch(),
            KeyCode::KeyU if !repeat => self.show_ur = !self.show_ur,
            KeyCode::KeyM if !repeat => {
                self.mouse_buttons = !self.mouse_buttons;
                self.input.mouse_left = false;
                self.input.mouse_right = false;
                self.notify(format!("mouse buttons {}", if self.mouse_buttons { "hit" } else { "do not hit" }));
            }
            _ => {}
        }
    }

    /// Esc during a play: the pause menu.
    fn open_pause(&mut self) {
        if !self.paused {
            self.toggle_pause();
        }
        self.screen = Screen::Pause;
        self.sel = 0;
        if let Some(w) = &self.window {
            w.set_cursor_visible(true);
        }
    }

    fn close_menu(&mut self) {
        if self.screen == Screen::Pause && self.paused {
            self.toggle_pause();
        }
        self.screen = Screen::Play;
        if let Some(w) = &self.window {
            w.set_cursor_visible(!self.play);
        }
    }

    fn choose(&mut self, el: &ActiveEventLoop, c: crate::screens::Choice) {
        use crate::screens::Choice;
        match c {
            Choice::Continue => self.close_menu(),
            Choice::Retry => {
                self.restart();
                self.close_menu();
            }
            Choice::Back => {
                self.end = PlayEnd::Esc;
                el.exit();
            }
        }
    }

    fn menu_kind(&self) -> Option<crate::screens::PauseKind> {
        match self.screen {
            Screen::Pause => Some(crate::screens::PauseKind::Pause),
            Screen::Fail => Some(crate::screens::PauseKind::Fail),
            _ => None,
        }
    }

    /// Keys while the pause, fail or results screen is up.
    fn menu_key(&mut self, el: &ActiveEventLoop, code: KeyCode) {
        let Some(kind) = self.menu_kind() else {
            // Results: Esc or Enter go back, R plays again.
            match code {
                KeyCode::Escape | KeyCode::Enter => {
                    self.end = PlayEnd::Finished;
                    el.exit();
                }
                KeyCode::KeyR => {
                    self.restart();
                    self.close_menu();
                }
                _ => {}
            }
            return;
        };
        let n = kind.choices().len();
        match code {
            KeyCode::ArrowUp => self.sel = (self.sel + n - 1) % n,
            KeyCode::ArrowDown => self.sel = (self.sel + 1) % n,
            KeyCode::Enter => self.choose(el, kind.choices()[self.sel]),
            KeyCode::KeyR => self.choose(el, crate::screens::Choice::Retry),
            KeyCode::Escape => {
                if kind == crate::screens::PauseKind::Pause {
                    self.close_menu();
                } else {
                    self.choose(el, crate::screens::Choice::Back);
                }
            }
            _ => {}
        }
    }

    fn menu_click(&mut self, el: &ActiveEventLoop) {
        let Some(r) = self.renderer.as_ref() else { return };
        let (w, h) = r.size();
        let v = crate::screens::View::new(w as f32, h as f32);
        let [px, py] = self.pointer;
        match self.menu_kind() {
            Some(kind) => {
                if let Some(i) = crate::screens::hit_choice(&v, kind, px, py) {
                    self.choose(el, kind.choices()[i]);
                }
            }
            None => {
                if crate::screens::back_rect(&v).contains(px, py) {
                    self.end = PlayEnd::Finished;
                    el.exit();
                }
            }
        }
    }

    /// Presses the `--play-keys` that are due.
    fn scripted_keys(&mut self, el: &ActiveEventLoop) {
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
                "space" => KeyCode::Space,
                other => {
                    eprintln!("--play-keys: unknown key {other:?}");
                    continue;
                }
            };
            println!("play-keys: {name} at {elapsed:.1} s");
            self.key(el, code, true, false);
        }
    }

    fn pace(&mut self) {
        if let Some(cap) = self.args.fps_cap.filter(|c| *c > 0.0) {
            let period = Duration::from_secs_f64(1.0 / cap);
            let target = self.next_frame;
            let now = Instant::now();
            if now < target {
                let left = target - now;
                if left > Duration::from_millis(2) {
                    std::thread::sleep(left - Duration::from_millis(1));
                }
                while Instant::now() < target {
                    std::hint::spin_loop();
                }
            }
            self.next_frame = (target + period).max(Instant::now());
        }
    }

    fn frame(&mut self, el: &ActiveEventLoop) {
        if let Some(limit) = self.args.exit_after
            && self.start.elapsed().as_secs_f64() >= limit
        {
            self.done = true;
            self.end = PlayEnd::ExitAfter;
            el.exit();
            return;
        }
        self.pace();
        self.scripted_keys(el);
        let now = Instant::now();
        let dt = now - self.last_frame;
        self.last_frame = now;
        let s = &mut self.stats;
        if s.frames > 0 {
            s.sum_frame += dt;
            s.worst_frame = s.worst_frame.max(dt);
            s.ema_frame_ms += (dt.as_secs_f32() * 1000.0 - s.ema_frame_ms) * 0.05;
        }

        let raw = self.clock.now_ms();
        if raw < s.last_clock && !s.expect_jump {
            s.backwards += 1;
            s.worst_back_ms = s.worst_back_ms.max(s.last_clock - raw);
            s.first_back_at.get_or_insert(raw);
        }
        s.last_clock = raw;
        s.expect_jump = false;
        s.frames += 1;
        let mut t = raw - self.offset;

        if let Some(Ok(())) = self.audio.recover() {
            self.stats.audio_reopens += 1;
            print_audio_output(&self.audio, "audio output re-opened");
        }
        if self.replay.is_some() {
            // A replay is fed pass by pass, the way lazer's replay playback would; nothing while paused.
            while !self.paused
                && let Some(f) = self.replay.as_mut().and_then(|r| r.take_until(t))
            {
                self.input = Replay::input_of(&f);
                self.judge.frame(f.time, &self.input);
                self.trail.push(f.time, self.input.cursor);
                self.play_sounds();
            }
        } else {
            self.judge.frame(t, &self.input);
        }
        self.play_sounds();
        // `--fail`: the play stops where lazer's health runs out.
        if self.args.fail && self.fail_at.is_none() && self.judge.is_failed() {
            let at = self.judge.would_fail().map_or(t, |f| f.time);
            self.fail_at = Some(at);
            self.audio.pause();
            self.paused = true;
            self.judge.set_paused(true);
            self.play_sounds();
            println!("failed at {:.1} s (judgement {}); R restarts", at / 1000.0, self.judge.would_fail().map_or(0, |f| f.judgement));
            self.screen = Screen::Fail;
            self.sel = 0;
            if let Some(w) = &self.window {
                w.set_cursor_visible(true);
            }
        }
        // The section loop: at point B the play goes back to a little before point A.
        if self.fail_at.is_none()
            && !self.paused
            && let Some(target) = self.section.check(t, self.judge.as_ref(), self.lead_in)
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
        if self.play
            && !self.result_shown
            && t >= self.pf.end_ms() + RESULT_DELAY_MS
            && let Some(s) = self.judge.summary()
        {
            self.result_shown = true;
            s.print(&self.title);
            self.result = Some(s);
            self.screen = Screen::Results;
            if let Some(w) = &self.window {
                w.set_cursor_visible(true);
            }
        }
        let practice = self.practice_view();
        let kind_now = self.menu_kind();
        let Some(r) = self.renderer.as_mut() else { return };
        let (w, h) = r.size();
        let ms = self.stats.ema_frame_ms;
        let info = HudInfo {
            time_ms: t,
            rate: self.rate,
            paused: self.paused,
            fps: if ms > 0.0 { 1000.0 / ms } else { 0.0 },
            frame_ms: ms,
            window: [w as f32, h as f32],
            offset_ms: self.offset,
            offset_age_ms: self.offset_changed.map(|c| c.elapsed().as_secs_f64() * 1000.0),
            auto: self.args.auto,
            debug: self.debug,
            practice,
        };
        let ctx = DrawCtx { assets: &self.assets, judge: self.judge.as_ref(), legacy: self.legacy.as_ref() };
        compose(&mut self.scene, &mut self.pf, t, &self.input, &self.trail, &info, &ctx);
        if self.screen != Screen::Play
            && let Some(ui) = self.ui.as_ref()
        {
            let v = crate::screens::View::new(w as f32, h as f32);
            let [px, py] = self.pointer;
            if let Some(kind) = kind_now {
                let hover = crate::screens::hit_choice(&v, kind, px, py).or(Some(self.sel));
                let text = (kind == crate::screens::PauseKind::Fail).then(|| format!("Failed at {:.1} s", self.fail_at.unwrap_or(t) / 1000.0));
                crate::screens::draw_pause(&mut self.scene, ui, &v, kind, hover, text.as_deref());
            } else if let Some(sm) = &self.result {
                let hd = self.mods.codes().contains(&"HD");
                let rank = crate::screens::rank_of(sm.accuracy, sm.miss, hd);
                let mut mods = Vec::new();
                for (code, name) in [("EZ", "easy"), ("HR", "hardrock"), ("HD", "hidden")] {
                    if self.mods.codes().contains(&code) {
                        mods.push(name);
                    }
                }
                let played = format!("Played at {:.2}x   {}", self.rate, self.mods.codes().join(" "));
                let rv = crate::screens::ResultView {
                    title: &self.title,
                    creator: &self.creator,
                    played: &played,
                    summary: sm,
                    rank,
                    mods,
                    attempts: (self.section.attempts > 0).then_some((self.section.attempts, self.section.best.map(|b| b.accuracy))),
                    background: self.background,
                };
                let back = crate::screens::back_rect(&v).contains(px, py);
                crate::screens::draw_results(&mut self.scene, ui, &v, &rv, back);
            }
        }
        if let Err(e) = r.render(&self.scene) {
            eprintln!("render error: {e}");
            el.exit();
        }
    }

    fn report(&self) {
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
        print_audio_output(&self.audio, "audio output");
        let a = self.audio.stats();
        println!(
            "audio: callbacks {}, max callback gap {:.2} ms, buffer {} frames, re-opened {} times",
            a.callback_count, a.max_callback_gap_ms, a.buffer_frames, s.audio_reopens
        );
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
                _ => "window closed or Esc",
            }
        );
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes().with_title("osu-rs").with_inner_size(PhysicalSize::new(1280, 960));
        let window = match el.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("cannot create window: {e}");
                el.exit();
                return;
            }
        };
        let cfg = RenderConfig { present: PresentPreference::LowestLatency, background: BLACK, ..Default::default() };
        let r = match pollster::block_on(Renderer::new_for_window(window.clone(), cfg)) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("cannot start renderer: {e}");
                el.exit();
                return;
            }
        };
        println!("adapter: {}, present mode: {:?}", r.adapter_name(), r.present_mode());
        let mut r = r;
        self.assets = Assets::load(&mut r);
        let ui = UiAssets::load(&mut r);
        if let Some(bytes) = self.background_bytes.take()
            && let Some(px) = crate::menu_images::prepare(&bytes, 1280, 720)
        {
            self.background = r.add_image(&px, 1280, 720).map(|id| osu_menu::Img { id, size: [1280.0, 720.0] });
        }
        self.ui = Some(ui);
        match crate::legacy::load(&mut r, self.args.skin.as_deref()) {
            Ok(crate::legacy::Selection::Legacy(l)) => {
                println!("skin: {} ({} pictures uploaded, loaded in {:.0} ms)", l.name, l.uploaded, l.load_ms);
                self.pf.recolour(&l);
                self.legacy = Some(*l);
            }
            Ok(crate::legacy::Selection::Argon) => println!("skin: Argon"),
            Err(e) => {
                eprintln!("osu-app: {e}");
                self.failed = Some(e);
                el.exit();
                return;
            }
        }
        if self.play {
            // The system cursor is replaced by the game's own.
            window.set_cursor_visible(false);
        }
        self.renderer = Some(r);
        self.window = Some(window);
        self.audio.play();
        let now = Instant::now();
        self.start = now;
        self.last_frame = now;
        self.next_frame = now;
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(s) => {
                if let Some(r) = self.renderer.as_mut() {
                    r.resize(s.width, s.height);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.pointer = [position.x as f32, position.y as f32];
                if self.screen != Screen::Play {
                    return;
                }
                if let Some(r) = self.renderer.as_ref()
                    && self.play
                    && self.replay.is_none()
                {
                    self.input.cursor = r.screen_to_playfield([position.x as f32, position.y as f32]);
                    self.input.mouse_seen = true;
                    self.input_event();
                }
            }
            WindowEvent::Focused(false) => {
                // The play waits while another window has the focus; held keys cannot be released from here.
                self.input.z = false;
                self.input.x = false;
                self.input.mouse_left = false;
                self.input.mouse_right = false;
                if !self.paused {
                    self.toggle_pause();
                    self.notify("paused: the window lost the focus");
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } if self.screen != Screen::Play => self.menu_click(el),
            WindowEvent::MouseInput { .. } if self.screen != Screen::Play => {}
            WindowEvent::MouseInput { .. } if !self.mouse_buttons => {}
            WindowEvent::MouseInput { state, button, .. } => {
                let down = state == ElementState::Pressed;
                let slot = match button {
                    MouseButton::Left => &mut self.input.mouse_left,
                    MouseButton::Right => &mut self.input.mouse_right,
                    _ => return,
                };
                if *slot != down {
                    *slot = down;
                    self.input_event();
                }
            }
            WindowEvent::KeyboardInput { event, .. } => {
                if let PhysicalKey::Code(code) = event.physical_key {
                    self.key(el, code, event.state == ElementState::Pressed, event.repeat);
                }
            }
            WindowEvent::RedrawRequested => self.frame(el),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, _el: &ActiveEventLoop) {
        if let Some(w) = &self.window {
            w.request_redraw();
        }
    }
}
