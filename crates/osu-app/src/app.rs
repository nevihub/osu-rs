//! The window: joins rules, sound and drawing.

use crate::args::Args;
use crate::frame::compose;
use crate::hud::HudInfo;
use crate::input::{InputFrame, Judging, WatchMode};
use crate::loader::Loaded;
use crate::playfield::{DrawCtx, Playfield};
use crate::skin::Assets;
use osu_audio::{AudioConfig, AudioEngine, Clock};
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
}

struct App {
    args: Args,
    pf: Playfield,
    audio: AudioEngine,
    clock: Clock,
    judge: Box<dyn Judging>,
    assets: Assets,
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
}

pub fn run(args: Args, loaded: Loaded) -> Result<(), String> {
    let audio_bytes = loaded.audio.ok_or("no audio loaded")?;
    let audio = AudioEngine::new(AudioConfig::default()).map_err(|e| format!("audio: {e}"))?;
    audio.load_music(audio_bytes).map_err(|e| format!("audio: {e}"))?;
    let judge = WatchMode::new(&loaded.map);
    let pf = Playfield::new(loaded.map);
    let rate = args.rate.unwrap_or(args.mods.rate).clamp(MIN_RATE, MAX_RATE);
    let lead_in = pf.lead_in_ms();
    audio.set_rate(rate);
    audio.seek(lead_in);
    let clock = audio.clock();
    let now = Instant::now();
    let mut app = App {
        args,
        pf,
        audio,
        clock,
        judge: Box::new(judge),
        assets: Assets::default(),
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
        stats: Stats::default(),
        done: false,
    };
    let event_loop = EventLoop::new().map_err(|e| e.to_string())?;
    event_loop.set_control_flow(ControlFlow::Poll);
    event_loop.run_app(&mut app).map_err(|e| e.to_string())?;
    app.report();
    Ok(())
}

impl App {
    fn restart(&mut self) {
        self.audio.seek(self.lead_in);
        self.stats.expect_jump = true;
        if self.paused {
            self.paused = false;
        }
        self.audio.play();
    }

    fn seek_by(&mut self, delta: f64) {
        let t = (self.clock.now_ms() + delta).max(self.lead_in);
        self.audio.seek(t);
        self.stats.expect_jump = true;
    }

    fn set_rate(&mut self, rate: f64) {
        self.rate = rate.clamp(MIN_RATE, MAX_RATE);
        // Rounds away the drift of repeated 0.05 additions.
        self.rate = (self.rate * 100.0).round() / 100.0;
        self.audio.set_rate(self.rate);
    }

    fn toggle_pause(&mut self) {
        if self.paused {
            self.audio.play();
        } else {
            self.audio.pause();
        }
        self.paused = !self.paused;
    }

    fn key(&mut self, el: &ActiveEventLoop, code: KeyCode, pressed: bool, repeat: bool) {
        match code {
            KeyCode::KeyZ => self.input.z = pressed,
            KeyCode::KeyX => self.input.x = pressed,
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

        let t = self.clock.now_ms();
        if t < s.last_clock && !s.expect_jump {
            s.backwards += 1;
        }
        s.last_clock = t;
        s.expect_jump = false;
        s.frames += 1;

        self.judge.frame(t, &self.input);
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
        };
        let ctx = DrawCtx { assets: &self.assets, judge: self.judge.as_ref() };
        compose(&mut self.scene, &mut self.pf, t, &self.input, &info, &ctx);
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
        println!("clock went backwards: {} ({} times outside seeks)", if s.backwards > 0 { "yes" } else { "no" }, s.backwards);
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
                if let Some(r) = self.renderer.as_ref() {
                    self.input.cursor = r.screen_to_playfield([position.x as f32, position.y as f32]);
                    self.input.mouse_seen = true;
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let down = state == ElementState::Pressed;
                match button {
                    MouseButton::Left => self.input.mouse_left = down,
                    MouseButton::Right => self.input.mouse_right = down,
                    _ => {}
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
