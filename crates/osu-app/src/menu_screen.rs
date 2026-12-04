//! The menu in a window: turns window events into menu events, draws the menu, plays the music preview.

use crate::args::Args;
use crate::menu_images::{self, MenuImages};
use crate::ui_assets::UiAssets;
use crate::shell::{Launch, Next, Shell};
use crate::sounds::AudioSettings;
use osu_audio::{AudioConfig, AudioEngine, SpeedMode};
use osu_library::{DifficultyRef, Library};
use osu_menu::{Event, Key};
use osu_render::{PresentPreference, RenderConfig, Renderer, Scene};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::platform::run_on_demand::EventLoopExtRunOnDemand;
use winit::window::{Window, WindowId};

/// How the menu screen ended.
#[derive(Debug)]
pub enum MenuExit {
    Quit,
    Play(Launch),
}

/// A step of `--menu-script` is taken this often.
const SCRIPT_STEP: Duration = Duration::from_millis(400);
/// The preview starts when the selection has rested this long.
const PREVIEW_DELAY: Duration = Duration::from_millis(350);

/// The key a script word stands for, or `None` for text to type.
pub fn script_key(word: &str) -> Option<Key> {
    Some(match word.to_ascii_lowercase().as_str() {
        "enter" => Key::Enter,
        "esc" | "escape" => Key::Escape,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "pgup" => Key::PageUp,
        "pgdn" => Key::PageDown,
        "home" => Key::Home,
        "end" => Key::End,
        "tab" => Key::Tab,
        "backspace" => Key::Backspace,
        w => {
            let n: u8 = w.strip_prefix('f')?.parse().ok()?;
            if !(1..=10).contains(&n) {
                return None;
            }
            Key::F(n)
        }
    })
}

/// The menu key for a window key, if it is one the menu uses.
pub fn map_key(code: KeyCode) -> Option<Key> {
    Some(match code {
        KeyCode::ArrowUp => Key::Up,
        KeyCode::ArrowDown => Key::Down,
        KeyCode::ArrowLeft => Key::Left,
        KeyCode::ArrowRight => Key::Right,
        KeyCode::PageUp => Key::PageUp,
        KeyCode::PageDown => Key::PageDown,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::Enter | KeyCode::NumpadEnter => Key::Enter,
        KeyCode::Escape => Key::Escape,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Delete => Key::Delete,
        KeyCode::Tab => Key::Tab,
        KeyCode::F1 => Key::F(1),
        KeyCode::F2 => Key::F(2),
        KeyCode::F3 => Key::F(3),
        KeyCode::F4 => Key::F(4),
        KeyCode::F5 => Key::F(5),
        KeyCode::F6 => Key::F(6),
        KeyCode::F7 => Key::F(7),
        KeyCode::F8 => Key::F(8),
        KeyCode::F9 => Key::F(9),
        KeyCode::F10 => Key::F(10),
        KeyCode::F11 => Key::F(11),
        _ => return None,
    })
}

/// The music preview of the selected set. `engine` is `None` when muted or when no sound device opens.
struct Preview {
    engine: Option<AudioEngine>,
    settings: AudioSettings,
    want: Option<(DifficultyRef, Instant)>,
    playing_set: Option<usize>,
}

impl Preview {
    fn new(args: &Args) -> Self {
        let settings = AudioSettings::load().with_volumes(args.volume, args.music_volume, args.effects_volume);
        let engine = if args.mute {
            None
        } else {
            match AudioEngine::new(AudioConfig { speed_mode: SpeedMode::PreservePitch, exclusive: args.exclusive, ..AudioConfig::default() }) {
                Ok(e) => {
                    e.set_volumes(settings.master, settings.music, 1.0);
                    Some(e)
                }
                Err(e) => {
                    eprintln!("music preview off: {e}");
                    None
                }
            }
        };
        Preview { engine, settings, want: None, playing_set: None }
    }

    fn selected(&mut self, d: DifficultyRef, set_changed: bool) {
        if self.engine.is_some() && (set_changed || self.playing_set != Some(d.set.0)) {
            self.want = Some((d, Instant::now()));
        }
    }

    /// Starts the wanted preview once the selection has rested.
    // shortcut: the file is read and decoded on the window thread after the selection rests 350 ms, so a frame
    // can take long once per set; load it on a worker thread if that stutters.
    fn tick(&mut self, lib: &Library) {
        let Some((d, at)) = self.want else { return };
        if at.elapsed() < PREVIEW_DELAY {
            return;
        }
        self.want = None;
        let Some(engine) = self.engine.as_ref() else { return };
        let Some((_, diff)) = lib.difficulty(d) else { return };
        let Ok(bytes) = lib.read_file(d.set, &diff.audio_file) else { return };
        if engine.load_music(bytes).is_err() {
            return;
        }
        // lazer: the preview starts at `PreviewTime` of the map, or 40 % into the song when it has none.
        let preview = lib.read_osu(d).ok().and_then(|b| preview_time(&b));
        let start = preview.unwrap_or(if diff.length_ms > 0.0 { diff.length_ms * 0.4 } else { 0.0 });
        engine.set_volumes(self.settings.master, self.settings.music, 1.0);
        engine.seek(start);
        engine.play();
        self.playing_set = Some(d.set.0);
    }
}

/// `PreviewTime` of a `.osu` file's `[General]` section; `None` when absent or negative.
pub fn preview_time(osu: &[u8]) -> Option<f64> {
    let text = String::from_utf8_lossy(&osu[..osu.len().min(8192)]);
    let v = text.lines().find_map(|l| l.strip_prefix("PreviewTime:"))?;
    v.trim().parse::<f64>().ok().filter(|t| *t >= 0.0)
}

struct MenuApp<'r, 's, 'a> {
    lib: &'r Library,
    shell: &'s mut Shell<'a>,
    args: &'r Args,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    scene: Scene,
    last: Instant,
    start: Instant,
    exit: Option<MenuExit>,
    failed: Option<String>,
    script: Vec<String>,
    script_next: Instant,
    script_at: usize,
    preview: Preview,
    cursor: [f32; 2],
    images: MenuImages,
}

impl MenuApp<'_, '_, '_> {
    fn dispatch(&mut self, el: &ActiveEventLoop, ev: Event) {
        let next = self.shell.handle(ev);
        self.after(el, next);
    }

    fn after(&mut self, el: &ActiveEventLoop, next: Next) {
        for c in std::mem::take(&mut self.shell.changes) {
            self.preview.selected(c.difficulty, c.set_changed);
        }
        match next {
            Next::Nothing => {}
            Next::Play(l) => {
                self.exit = Some(MenuExit::Play(l));
                el.exit();
            }
            Next::Quit => {
                self.exit = Some(MenuExit::Quit);
                el.exit();
            }
        }
    }

    fn script_step(&mut self, el: &ActiveEventLoop) {
        if self.script_at >= self.script.len() || Instant::now() < self.script_next {
            return;
        }
        let word = self.script[self.script_at].clone();
        self.script_at += 1;
        self.script_next = Instant::now() + SCRIPT_STEP;
        let ev = match script_key(&word) {
            Some(k) => Event::Key(k),
            None => Event::Text(word),
        };
        self.dispatch(el, ev);
    }

    fn frame(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32();
        self.last = now;
        let script_done = self.script_at >= self.script.len();
        if let Some(limit) = self.args.exit_after
            && (self.script.is_empty() || script_done)
            && self.start.elapsed().as_secs_f64() >= limit
        {
            self.exit = Some(MenuExit::Quit);
            el.exit();
            return;
        }
        self.script_step(el);
        if self.exit.is_some() {
            return;
        }
        let next = self.shell.update(dt);
        self.after(el, next);
        self.preview.tick(self.lib);
        let Some(r) = self.renderer.as_mut() else { return };
        let (w, h) = r.size();
        self.scene.clear();
        self.shell.menu.build(&mut self.scene, w, h);
        self.images.pump(&mut self.shell.menu, self.lib, r);
        if let Err(e) = r.render(&self.scene) {
            eprintln!("render error: {e}");
            el.exit();
        }
    }
}

impl ApplicationHandler for MenuApp<'_, '_, '_> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes().with_title("osu-rs").with_inner_size(PhysicalSize::new(1280, 720));
        let window = match el.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                self.failed = Some(format!("cannot create window: {e}"));
                el.exit();
                return;
            }
        };
        let cfg = RenderConfig { present: PresentPreference::LowestLatency, background: [0.055, 0.055, 0.075, 1.0], ..Default::default() };
        match pollster::block_on(Renderer::new_for_window(window.clone(), cfg)) {
            Ok(mut r) => {
                println!("menu: adapter {}, present mode {:?}", r.adapter_name(), r.present_mode());
                // Fonts and pictures belong to this renderer: give the menu new ones.
                self.shell.menu.clear_ui();
                let ui = UiAssets::load(&mut r);
                if let Some(u) = ui.menu_ui() {
                    self.shell.menu.set_ui(u);
                }
                menu_images::reserve_slots(&mut r, &mut self.shell.menu);
                self.renderer = Some(r);
            }
            Err(e) => {
                self.failed = Some(format!("cannot start renderer: {e}"));
                el.exit();
                return;
            }
        }
        self.window = Some(window);
        let now = Instant::now();
        self.last = now;
        self.start = now;
        self.script_next = now + SCRIPT_STEP;
        if let Some(d) = self.shell.menu.selection() {
            self.preview.selected(d, true);
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                self.exit = Some(MenuExit::Quit);
                el.exit();
            }
            WindowEvent::Resized(s) => {
                if let Some(r) = self.renderer.as_mut() {
                    r.resize(s.width, s.height);
                }
                self.dispatch(el, Event::Resized { width: s.width, height: s.height });
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = [position.x as f32, position.y as f32];
                self.dispatch(el, Event::MouseMove { x: self.cursor[0], y: self.cursor[1] });
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => {
                self.dispatch(el, Event::Click { x: self.cursor[0], y: self.cursor[1] });
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let n = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y,
                    MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                };
                self.dispatch(el, Event::Wheel(n));
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                // Keys the menu navigates with go as keys; anything typed goes to the search box.
                if let PhysicalKey::Code(code) = event.physical_key
                    && let Some(k) = map_key(code)
                {
                    self.dispatch(el, Event::Key(k));
                } else if let Some(t) = event.text.as_ref() {
                    self.dispatch(el, Event::Text(t.to_string()));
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

/// Shows the menu until the player plays a map or quits. `script` is the test-only `--menu-script`.
pub fn run(el: &mut EventLoop<()>, lib: &Library, shell: &mut Shell, args: &Args, script: Option<Vec<String>>) -> Result<MenuExit, String> {
    el.set_control_flow(ControlFlow::Poll);
    let now = Instant::now();
    let mut app = MenuApp {
        lib,
        shell,
        args,
        window: None,
        renderer: None,
        scene: Scene::new(),
        last: now,
        start: now,
        exit: None,
        failed: None,
        script: script.unwrap_or_default(),
        script_next: now,
        script_at: 0,
        preview: Preview::new(args),
        cursor: [0.0, 0.0],
        images: MenuImages::new(),
    };
    el.run_app_on_demand(&mut app).map_err(|e| e.to_string())?;
    if let Some(e) = app.failed.take() {
        return Err(e);
    }
    // The preview's engine closes here, before a play opens its own.
    Ok(app.exit.take().unwrap_or(MenuExit::Quit))
}
