//! The window: joins rules, sound and drawing.

use crate::args::Args;
use crate::cursor::Trail;
use crate::frame::{compose, RESULT_DELAY_MS};
use crate::hud::HudInfo;
use crate::input::{HitSound, InputFrame, Judging, WatchMode};
use crate::loader::Loaded;
use crate::play::PlayMode;
use crate::playfield::{DrawCtx, Playfield};
use crate::skin::Assets;
use crate::sounds::{self, HitSounds};
use osu_audio::{AudioConfig, AudioEngine, Clock, SpeedMode};
use osu_render::{PresentPreference, RenderConfig, Renderer, Scene};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

/// The user's lazer plays at 100 % background dim: the screen behind the playfield is black.
pub const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

const SEEK_MS: f64 = 5000.0;
const RATE_STEP: f64 = 0.05;
const MIN_RATE: f64 = 0.25;
const MAX_RATE: f64 = 3.0;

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
    hit_sounds_played: u64,
}

struct App {
    args: Args,
    pf: Playfield,
    audio: AudioEngine,
    clock: Clock,
    judge: Box<dyn Judging>,
    /// Play mode (the player's input is judged) as opposed to watch mode.
    play: bool,
    hit_sounds: HitSounds,
    sound_buf: Vec<HitSound>,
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
}

pub fn run(args: Args, loaded: Loaded) -> Result<(), String> {
    let audio_bytes = loaded.audio.ok_or("no audio loaded")?;
    // `PreservePitch` keeps the pitch when the speed changes (the osu-audio default, asked for by name here).
    let audio = AudioEngine::new(AudioConfig { speed_mode: SpeedMode::PreservePitch, ..AudioConfig::default() })
        .map_err(|e| format!("audio: {e}"))?;
    audio.load_music(audio_bytes).map_err(|e| format!("audio: {e}"))?;
    let volume = if args.mute { 0.0 } else { 1.0 };
    audio.set_volumes(1.0, volume, volume);
    let play = !args.auto;
    let judge: Box<dyn Judging> = if play { Box::new(PlayMode::new(Arc::new(loaded.map.clone()))) } else { Box::new(WatchMode::new(&loaded.map)) };
    let hit_sounds = if play && !args.no_hitsounds {
        match sounds::load(&audio, &sounds::default_skins_path(), volume) {
            Ok(h) => h,
            Err(e) => {
                println!("no hit sounds: {e}");
                HitSounds::none()
            }
        }
    } else {
        HitSounds::none()
    };
    let pf = Playfield::new(loaded.map);
    let rate = args.rate.unwrap_or(args.mods.rate).clamp(MIN_RATE, MAX_RATE);
    let lead_in = pf.lead_in_ms();
    let offset = args.offset;
    audio.set_rate(rate);
    let mut judge = judge;
    judge.set_rate(rate);
    let first = args.start_at.map_or(lead_in, |t| t.max(lead_in));
    audio.seek(first + offset);
    if args.start_at.is_some() {
        judge.seek(first);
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
        hit_sounds,
        sound_buf: Vec::with_capacity(16),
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
    };
    let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
    event_loop.set_control_flow(ControlFlow::Poll);
    event_loop.run_app(&mut app).map_err(|e| e.to_string())?;
    if let Some(e) = app.failed.take() {
        return Err(e);
    }
    app.report();
    Ok(())
}

impl App {
    /// Map time now: the music clock, moved by the offset (a positive offset puts the notes later).
    fn map_time(&self) -> f64 {
        self.clock.now_ms() - self.offset
    }

    /// Plays the hit sounds the judge asked for.
    fn play_sounds(&mut self) {
        self.judge.take_hit_sounds(&mut self.sound_buf);
        for s in self.sound_buf.drain(..) {
            self.hit_sounds.play(&self.audio, s);
            self.stats.hit_sounds_played += 1;
        }
    }

    /// A mouse move, key or button changed `self.input`: the judge hears it with the time it arrived.
    fn input_event(&mut self) {
        if !self.play {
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
        self.trail.clear();
        self.result_shown = false;
        self.stats.expect_jump = true;
        if self.paused {
            self.paused = false;
            self.judge.set_paused(false);
        }
        self.audio.play();
    }

    fn seek_by(&mut self, delta: f64) {
        let t = (self.map_time() + delta).max(self.lead_in);
        self.audio.seek(t + self.offset);
        self.judge.seek(t);
        self.trail.clear();
        self.result_shown = false;
        self.stats.expect_jump = true;
    }

    fn set_rate(&mut self, rate: f64) {
        self.rate = rate.clamp(MIN_RATE, MAX_RATE);
        // Rounds away the drift of repeated 0.05 additions.
        self.rate = (self.rate * 100.0).round() / 100.0;
        self.audio.set_rate(self.rate);
        self.judge.set_rate(self.rate);
    }

    fn nudge_offset(&mut self, delta: f64) {
        self.offset += delta;
        self.offset_changed = Some(Instant::now());
    }

    fn toggle_pause(&mut self) {
        if self.paused {
            self.audio.play();
        } else {
            self.audio.pause();
        }
        self.paused = !self.paused;
        self.judge.set_paused(self.paused);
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
        match code {
            KeyCode::Escape => el.exit(),
            KeyCode::Space if !repeat => self.toggle_pause(),
            KeyCode::ArrowLeft => self.seek_by(-SEEK_MS),
            KeyCode::ArrowRight => self.seek_by(SEEK_MS),
            KeyCode::BracketLeft => self.set_rate(self.rate - RATE_STEP),
            KeyCode::BracketRight => self.set_rate(self.rate + RATE_STEP),
            KeyCode::KeyR if !repeat => self.restart(),
            KeyCode::Comma => self.nudge_offset(-1.0),
            KeyCode::Period => self.nudge_offset(1.0),
            _ => {}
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
            el.exit();
            return;
        }
        self.pace();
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
        let t = raw - self.offset;

        self.judge.frame(t, &self.input);
        self.play_sounds();
        if self.play && self.input.mouse_seen {
            self.trail.push(t, self.input.cursor);
        }
        if self.play
            && !self.result_shown
            && t >= self.pf.end_ms() + RESULT_DELAY_MS
            && let Some(s) = self.judge.summary()
        {
            self.result_shown = true;
            s.print(&self.title);
        }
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
            auto: !self.play,
        };
        let ctx = DrawCtx { assets: &self.assets, judge: self.judge.as_ref(), legacy: self.legacy.as_ref() };
        compose(&mut self.scene, &mut self.pf, t, &self.input, &self.trail, &info, &ctx);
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
        println!("hit sounds played: {}", s.hit_sounds_played);
        let a = self.audio.stats();
        println!(
            "audio: device {:?}, {} Hz, {} ch, buffer {} frames, output delay {:.2} ms, callbacks {}, max callback gap {:.2} ms",
            a.device_name, a.sample_rate, a.channels, a.buffer_frames, a.output_delay_ms, a.callback_count, a.max_callback_gap_ms
        );
        println!("exit reason: {}", if self.done { "--exit-after" } else { "window closed or Esc" });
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
                if let Some(r) = self.renderer.as_ref()
                    && self.play
                {
                    self.input.cursor = r.screen_to_playfield([position.x as f32, position.y as f32]);
                    self.input.mouse_seen = true;
                    self.input_event();
                }
            }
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
