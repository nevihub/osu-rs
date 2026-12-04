//! One window and one renderer for the whole run: the song menu, the play, the pause screen and the results all
//! share them. A screen that is up owns the window and renderer; switching screens hands them over, so nothing is
//! closed or opened and nothing flickers. What a play uploads (pictures, skin) stays on the renderer in a
//! [`Kit`](crate::app::Kit) and is used again by the next play.

use crate::app::{self, App, Kit, BLACK};
use crate::args::Args;
use crate::loader::{self, Loaded};
use crate::menu_screen::{MenuApp, MenuExit};
use crate::shell::Shell;
use crate::ui_assets::UiAssets;
use osu_library::Library;
use osu_render::{PresentPreference, RenderConfig, Renderer};

use std::sync::Arc;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::platform::run_on_demand::EventLoopExtRunOnDemand;
use winit::window::{Window, WindowId};

/// The menu's clear colour is the renderer's (it is fixed when the renderer is made); the play covers it with black.
const MENU_BACKGROUND: [f32; 4] = [0.055, 0.055, 0.075, 1.0];

struct Game<'r, 's, 'a> {
    /// The song menu (`None` when a single map was named on the command line).
    menu: Option<MenuApp<'r, 's, 'a>>,
    lib: Option<Arc<Library>>,
    play: Option<Box<App>>,
    /// A play to start as soon as the window exists (the single-map start).
    first_play: Option<(Args, Loaded)>,
    kit: Kit,
    args: Args,
    proxy: EventLoopProxy<()>,
    window: Option<Arc<Window>>,
    started: bool,
    failed: Option<String>,
}

/// Plays the one map the command line named, in a window of its own.
pub fn run_play(args: Args, loaded: Loaded) -> Result<(), String> {
    let mut el = EventLoop::new().map_err(|e| e.to_string())?;
    el.set_control_flow(ControlFlow::Poll);
    let mut game: Game = Game {
        menu: None,
        lib: None,
        play: None,
        first_play: Some((args.clone(), loaded)),
        kit: Kit::default(),
        args,
        proxy: el.create_proxy(),
        window: None,
        started: false,
        failed: None,
    };
    el.run_app_on_demand(&mut game).map_err(|e| e.to_string())?;
    game.failed.take().map_or(Ok(()), Err)
}

/// Shows the song menu and the plays it starts, until the player quits.
pub fn run_menu(lib: &Arc<Library>, shell: &mut Shell, args: &Args) -> Result<(), String> {
    let mut el = EventLoop::new().map_err(|e| e.to_string())?;
    el.set_control_flow(ControlFlow::Poll);
    let menu = MenuApp::new(lib, shell, args, args.menu_script.clone());
    let mut game = Game {
        menu: Some(menu),
        lib: Some(Arc::clone(lib)),
        play: None,
        first_play: None,
        kit: Kit::default(),
        args: args.clone(),
        proxy: el.create_proxy(),
        window: None,
        started: false,
        failed: None,
    };
    el.run_app_on_demand(&mut game).map_err(|e| e.to_string())?;
    game.failed.take().map_or(Ok(()), Err)
}

impl Game<'_, '_, '_> {
    fn fail(&mut self, el: &ActiveEventLoop, msg: String) {
        eprintln!("osu-app: {msg}");
        self.failed = Some(msg);
        el.exit();
    }

    /// The window and renderer of whichever screen is up have to move: takes them out.
    fn take_gfx(&mut self) -> Option<(Arc<Window>, Renderer)> {
        if let Some(p) = self.play.as_mut() {
            return p.detach(&mut self.kit);
        }
        self.menu.as_mut().and_then(MenuApp::detach)
    }

    /// Starts `play` on the window and renderer that were taken out.
    fn start_play(&mut self, el: &ActiveEventLoop, mut play: Box<App>, gfx: (Arc<Window>, Renderer)) {
        match play.attach(gfx.0, gfx.1, &mut self.kit) {
            Ok(()) => self.play = Some(play),
            Err(e) => {
                // Back to the menu with the reason (the play kept the window and renderer for this).
                match (play.detach(&mut self.kit), self.menu.as_mut()) {
                    (Some(g), Some(menu)) => {
                        menu.shell.play_failed(e);
                        menu.attach(g.0, g.1, &self.kit);
                    }
                    _ => self.fail(el, e),
                }
            }
        }
    }

    /// Acts on what the screen that just handled an event decided: a play ended, or the menu chose.
    fn settle(&mut self, el: &ActiveEventLoop) {
        if let Some(end) = self.play.as_ref().and_then(|p| p.over()) {
            let Some(gfx) = self.take_gfx() else { return el.exit() };
            let mut play = self.play.take().expect("a play that just ended");
            play.report();
            let failure = play.take_failure();
            match self.menu.as_mut() {
                Some(menu) => {
                    if menu.shell.play_ended(end) {
                        if let Some(e) = failure {
                            menu.shell.play_failed(e);
                        }
                        menu.attach(gfx.0, gfx.1, &self.kit);
                    } else {
                        el.exit();
                    }
                }
                None => el.exit(),
            }
            return;
        }
        let Some(menu) = self.menu.as_mut() else { return };
        match menu.exit.take() {
            None => {}
            Some(MenuExit::Quit) => el.exit(),
            Some(MenuExit::Play(launch)) => {
                let mut a = self.args.clone();
                a.mods = launch.mods;
                a.rate = Some(launch.rate);
                let Some(lib) = self.lib.clone() else { return };
                let loaded = match loader::load_difficulty(lib, launch.difficulty, &a, true) {
                    Ok(l) => l,
                    Err(e) => return menu.shell.play_failed(e),
                };
                let play = match app::new_play(self.proxy.clone(), a, loaded, true) {
                    Ok(p) => p,
                    Err(e) => {
                        if let Some(menu) = self.menu.as_mut() {
                            menu.shell.play_failed(e);
                        }
                        return;
                    }
                };
                let Some(menu) = self.menu.as_mut() else { return };
                let Some(gfx) = menu.detach() else { return };
                self.start_play(el, play, gfx);
            }
        }
    }
}

impl ApplicationHandler for Game<'_, '_, '_> {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.started {
            return;
        }
        let size = if self.first_play.is_some() { PhysicalSize::new(1280, 960) } else { PhysicalSize::new(1280, 720) };
        let window = match el.create_window(Window::default_attributes().with_title("osu-rs").with_inner_size(size)) {
            Ok(w) => Arc::new(w),
            Err(e) => return self.fail(el, format!("cannot create window: {e}")),
        };
        let background = if self.first_play.is_some() { BLACK } else { MENU_BACKGROUND };
        let cfg = RenderConfig { present: PresentPreference::LowestLatency, background, ..Default::default() };
        let mut r = match pollster::block_on(Renderer::new_for_window(window.clone(), cfg)) {
            Ok(r) => r,
            Err(e) => return self.fail(el, format!("cannot start renderer: {e}")),
        };
        println!("adapter: {}, present mode: {:?}", r.adapter_name(), r.present_mode());
        self.started = true;
        self.kit.ui = Some(UiAssets::load(&mut r));
        self.window = Some(Arc::clone(&window));
        if let Some((args, loaded)) = self.first_play.take() {
            match app::new_play(self.proxy.clone(), args, loaded, false) {
                Ok(play) => self.start_play(el, play, (window, r)),
                Err(e) => self.fail(el, e),
            }
        } else if let Some(menu) = self.menu.as_mut() {
            menu.attach(window, r, &self.kit);
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if let Some(p) = self.play.as_mut() {
            p.window_event(event);
        } else if let Some(m) = self.menu.as_mut() {
            m.window_event(event);
        }
        self.settle(el);
    }

    fn user_event(&mut self, el: &ActiveEventLoop, _event: ()) {
        if let Some(p) = self.play.as_mut() {
            p.user_event();
        }
        self.settle(el);
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if let Some(p) = self.play.as_mut() {
            p.about_to_wait(el);
        } else if let Some(m) = self.menu.as_mut() {
            el.set_control_flow(ControlFlow::Poll);
            m.about_to_wait();
        }
        self.settle(el);
    }
}
