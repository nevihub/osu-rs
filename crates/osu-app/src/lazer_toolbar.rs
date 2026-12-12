//! Presentation=Lazer: lazer's top toolbar (ported in `osu_lazer::toolbar`) over the main menu, song select and the results screen, and what the
//! game does to the screens around it (`OsuGame`): they sit below the toolbar, and while the settings are open they move sideways and dim.
//!
//! Like the settings overlay it has its own tree and input manager above every screen. The window's pointer events reach it first (`route`);
//! it takes a press only over its own bar, so the screens below keep every other event. Each frame it writes the screens' layout
//! ([`osu_lazer::screen_fx::set_layout`], read by every screen tree before it updates), draws after the settings overlay, and queues what
//! the player clicked ([`take_actions`]) for the window's owner.
//!
//! Hidden: during a play and the player loader (lazer: `OsuScreen.ShowToolbar`/`HideOverlaysOnEnter`), and when the presentation is Stable.
//! Greyed out and unclickable: the buttons that lead to something online (news, wiki, rankings, beatmap listing, chat, the social
//! overlay and the user button), because osu-rs has no online side; the changelog and notification buttons are osu-rs's own (the
//! releases panel and the notification panel), and the music button is shown too, as its overlay does not exist here (shortcut: it
//! does nothing).

use crate::settings;
use osu_lazer::hover::LastHoverPlayback;
use osu_lazer::screen_fx::{self, ScreenFx, ScreenLayout};
use osu_lazer::song_select::host::{scaling_content, set_scaling, ui_scale, HostSample};
use osu_lazer::toolbar::{ClockDisplayMode, TimeOfDay, Toolbar, ToolbarEvent, ToolbarGlyphs, ToolbarOptions};
use osu_render::{FontStore, Scene};
use osu_ui::*;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;
use winit::event::{ElementState, MouseButton as WinMouseButton, WindowEvent};

/// `SettingsPanel.WIDTH` (the panel plus its sidebar): the screens move by 5 % of it.
const SETTINGS_WIDTH: f32 = 570.0;

/// What a click on the toolbar asks the window's owner to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ToolbarAction {
    /// the settings button (the same as Ctrl+O)
    ToggleSettings,
    /// the home button: back to the main menu
    Home,
    /// the beatmap listing button (the same as Ctrl+B)
    ToggleBeatmapListing,
    /// the notification button (the same as Ctrl+N)
    ToggleNotifications,
    /// the changelog button: osu-rs's releases panel
    ToggleChangelog,
}

pub struct LazerToolbar {
    tree: Tree,
    input: InputManager,
    toolbar: Toolbar,
    fx: ScreenFx,
    emitter: Emitter,
    size: Vec2,
    started: Instant,
    last_ms: Option<f64>,
    inputs: Vec<Input>,
    samples: Rc<RefCell<Vec<HostSample>>>,
    bank: crate::lazer_select::SampleBank,
    /// the screen wants the toolbar (lazer's own screens only; not during a play)
    wanted: bool,
    settings_open: bool,
    changelog_open: bool,
    actions: Vec<ToolbarAction>,
    /// the `settings::generation()` the clock's setting values were read at
    seen_generation: u64,
}

impl LazerToolbar {
    fn new(fonts: FontStore, assets: &Path, size: [f32; 2]) -> LazerToolbar {
        let size = v2(size[0], size[1]);
        let mut tree = Tree::new();
        tree.set_fonts(fonts);
        let mut input = InputManager::new();
        let samples: Rc<RefCell<Vec<HostSample>>> = Rc::default();
        {
            let samples = samples.clone();
            input.set_sink(move |t| {
                if t.kind == "sample" {
                    let get = |k: &str| t.details.iter().find(|(n, _)| n == k).and_then(|(_, v)| v.parse::<f64>().ok());
                    samples.borrow_mut().push(HostSample { name: t.event.clone(), frequency: get("frequency").unwrap_or(1.0), volume: get("volume").unwrap_or(1.0), balance: get("balance").unwrap_or(0.0) });
                }
            });
        }
        let root = tree.root();
        tree.set_size(root, size);
        let content = scaling_content(&mut tree, root);
        set_scaling(&mut tree, content, size);
        let s = settings::current();
        let toolbar = Toolbar::new(
            &mut tree,
            &mut input,
            content,
            ToolbarOptions {
                glyphs: ToolbarGlyphs::load(assets),
                playback: LastHoverPlayback::default(),
                grey_offline: true,
                prefer_24_hour: s.prefer_24_hour,
                display_mode: ClockDisplayMode::from_name(&s.clock_mode).unwrap_or(ClockDisplayMode::Full),
                show_hotkeys: true,
            },
        );
        LazerToolbar {
            tree,
            input,
            toolbar,
            fx: ScreenFx::default(),
            emitter: Emitter::new(),
            size,
            started: Instant::now(),
            last_ms: None,
            inputs: Vec::new(),
            samples,
            bank: crate::lazer_select::SampleBank::new(Some(assets.to_path_buf())),
            wanted: false,
            settings_open: false,
            changelog_open: false,
            actions: Vec::new(),
            seen_generation: settings::generation(),
        }
    }

    /// The cursor left the window: hover clears (framework: `UserInputManager.HandleHoverEvents` with `CursorInWindow` false).
    pub fn mouse_leave(&mut self) {
        self.inputs.push(Input::CursorLeft);
    }

    fn resize(&mut self, w: f32, h: f32) {
        let size = v2(w, h);
        if size == self.size {
            return;
        }
        self.size = size;
        let root = self.tree.root();
        self.tree.set_size(root, size);
        // the scaling content is the root's first descendant chain: find it again by its size property
        let content = self.content();
        set_scaling(&mut self.tree, content, size);
    }

    fn content(&self) -> NodeId {
        // root > SizeableAlwaysInputContainer > ScalingDrawSizePreservingFillContainer > Container (see `scaling_content`)
        let mut n = self.tree.root();
        for _ in 0..3 {
            n = self.tree.node(n).children[0];
        }
        n
    }

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
    }

    /// The sounds the toolbar made since the last call (hover and click), played on `engine`.
    pub fn play_samples(&mut self, engine: &osu_audio::AudioEngine) {
        let pending = std::mem::take(&mut *self.samples.borrow_mut());
        for s in &pending {
            self.bank.play(engine, s);
        }
    }

    /// One frame: input, the clock, the layout the screens get.
    fn frame(&mut self, open: bool) {
        let t = self.now();
        let dt = self.last_ms.map_or(0.0, |l| (t - l).max(0.0));
        self.last_ms = Some(t);
        self.tree.set_clock_time(ClockId(0), t);
        // lazer: `Toolbar.PopIn` / `PopOut` follow the screen
        if self.wanted {
            self.toolbar.show(&mut self.tree);
        } else {
            self.toolbar.hide(&mut self.tree);
        }
        if open != self.settings_open {
            self.settings_open = open;
            self.toolbar.set_settings_open(&mut self.tree, open);
            self.fx.set_open(t, open);
        }
        let changelog_open = crate::changelog::is_open();
        if changelog_open != self.changelog_open {
            self.changelog_open = changelog_open;
            self.toolbar.set_changelog_open(&mut self.tree, changelog_open);
        }
        let g = settings::generation();
        if g != self.seen_generation {
            self.seen_generation = g;
            let s = settings::current();
            self.toolbar.set_prefer_24_hour(&mut self.tree, s.prefer_24_hour, local_time());
            self.toolbar.set_clock_mode(&mut self.tree, ClockDisplayMode::from_name(&s.clock_mode).unwrap_or(ClockDisplayMode::Full));
            self.toolbar.set_volume(s.master);
        }
        self.toolbar.set_listing_enabled(&mut self.tree, settings::online_downloads());
        let inputs = std::mem::take(&mut self.inputs);
        self.input.update(&mut self.tree, t, &inputs);
        for e in self.toolbar.take_events() {
            match e {
                ToolbarEvent::ToggleSettings => self.actions.push(ToolbarAction::ToggleSettings),
                ToolbarEvent::Home => self.actions.push(ToolbarAction::Home),
                ToolbarEvent::ToggleNotifications => self.actions.push(ToolbarAction::ToggleNotifications),
                ToolbarEvent::ToggleChangelog => self.actions.push(ToolbarAction::ToggleChangelog),
                ToolbarEvent::ToggleBeatmapListing => self.actions.push(ToolbarAction::ToggleBeatmapListing),
                ToolbarEvent::ClockMode(m) => {
                    settings::update(|s| s.clock_mode = m.name().to_string());
                }
            }
        }
        self.toolbar.update(&mut self.tree, local_time(), t);
        let content = self.content();
        osu_lazer::ui_scale::refresh(&mut self.tree, content);
        self.tree.update();
        let (shift, grey) = self.fx.update(t, dt, SETTINGS_WIDTH);
        screen_fx::set_layout(ScreenLayout { top_inset: self.toolbar.offset(&self.tree), shift_px: shift * ui_scale(self.size), grey });
    }

    fn visible(&self) -> bool {
        self.toolbar.is_shown() || self.toolbar.offset(&self.tree) > 0.0 || self.wanted
    }

    fn draw(&mut self, scene: &mut Scene) {
        scene.set_window_space(true);
        self.emitter.emit(&self.tree, scene, EmitOptions::default());
        scene.set_window_space(false);
    }
}

/// The wall clock's time of day (Windows: the local time).
fn local_time() -> TimeOfDay {
    #[cfg(windows)]
    {
        // SAFETY: GetLocalTime only reads the clock.
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        TimeOfDay { hour: u32::from(t.wHour), minute: u32::from(t.wMinute), second: u32::from(t.wSecond) }
    }
    #[cfg(not(windows))]
    {
        TimeOfDay { hour: 0, minute: 0, second: 0 }
    }
}

// ---- the hub's copy and the window's events ----

fn ensure(size: [f32; 2]) -> bool {
    if crate::hub::with(|h| h.lazer_toolbar.is_some()) {
        return true;
    }
    let Some(assets) = crate::skin::asset_dir() else {
        // Not silent: a wanted toolbar that cannot be built says so once (the fonts failure below already
        // warns per attempt; this one is only reached again when a frame asks, so warn once per process).
        static WARNED: std::sync::Once = std::sync::Once::new();
        WARNED.call_once(|| crate::diag_warn!("lazer toolbar unavailable: no .assets/lazer folder"));
        return false;
    };
    let fonts = match crate::lazer_select::read_fonts(&assets) {
        Ok(f) => f,
        Err(e) => {
            crate::diag_warn!("lazer toolbar unavailable: {e}");
            return false;
        }
    };
    let t = Instant::now();
    let built = LazerToolbar::new(fonts, &assets, size);
    crate::say!("startup: lazer toolbar built in {:.0} ms (at {:.0} ms)", t.elapsed().as_secs_f64() * 1000.0, crate::hub::since_start_ms());
    crate::hub::with(|h| h.lazer_toolbar = Some(built));
    true
}

/// The screen on the window now wants the toolbar (or not). Builds it the first time it is wanted (`size` is the window size).
pub fn set_wanted(wanted: bool, size: [f32; 2]) {
    if wanted && !ensure(size) {
        return;
    }
    crate::hub::with(|h| {
        if let Some(t) = h.lazer_toolbar.as_mut() {
            t.wanted = wanted;
        }
    });
}

/// What the player clicked since the last call.
pub fn take_actions() -> Vec<ToolbarAction> {
    crate::hub::with(|h| h.lazer_toolbar.as_mut().map(|t| std::mem::take(&mut t.actions)).unwrap_or_default())
}

/// Draws the toolbar over `scene` (after the settings overlay) and writes the screens' layout for their next frame. A frame costs
/// nothing while the toolbar is not built, and little while it is hidden.
pub fn paint(scene: &mut Scene, window: (u32, u32)) {
    // read before the hub is borrowed (the settings overlay lives in it too)
    let open = crate::lazer_settings::is_open();
    crate::hub::with(|h| {
        let Some(t) = h.lazer_toolbar.as_mut() else { return };
        t.resize(window.0 as f32, window.1 as f32);
        if t.visible() || screen_fx::layout() != ScreenLayout::default() {
            t.frame(open);
            if t.toolbar.offset(&t.tree) > 0.0 || t.toolbar.is_shown() {
                t.draw(scene);
            }
        }
    });
}

/// The window's events: hover follows every pointer move; a press or release over the toolbar's bar is used up. Returns true when it is.
pub fn route(event: &WindowEvent) -> bool {
    crate::hub::with(|h| {
        let pointer = h.seen_pointer();
        let Some(t) = h.lazer_toolbar.as_mut() else { return false };
        if !t.visible() {
            return false;
        }
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                t.inputs.push(Input::MouseMove(v2(position.x as f32, position.y as f32)));
                false
            }
            WindowEvent::CursorLeft { .. } => {
                t.mouse_leave();
                false
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let b = match button {
                    WinMouseButton::Left => MouseButton::Left,
                    WinMouseButton::Right => MouseButton::Right,
                    WinMouseButton::Middle => MouseButton::Middle,
                    _ => return false,
                };
                let down = *state == ElementState::Pressed;
                // a release is always passed on (a press that began on the bar ends on it); only presses over the bar are used up
                let over = t.toolbar.contains(&t.tree, v2(pointer[0], pointer[1]));
                if down && !over {
                    return false;
                }
                t.inputs.push(Input::MouseButton(b, down));
                over
            }
            _ => false,
        }
    })
}

/// `Alt+Home`, the home button's key.
pub fn home_pressed() {
    crate::hub::with(|h| {
        if let Some(t) = h.lazer_toolbar.as_mut() {
            t.actions.push(ToolbarAction::Home);
        }
    });
}

/// The toolbar's hover sounds, from the frame that reads audio.
pub fn play_samples(engine: &osu_audio::AudioEngine) {
    crate::hub::with(|h| {
        if let Some(t) = h.lazer_toolbar.as_mut() {
            t.play_samples(engine);
        }
    });
}
