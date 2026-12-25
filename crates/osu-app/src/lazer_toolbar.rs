//! Presentation=Lazer: lazer's top toolbar (ported in `osu_lazer::toolbar`) over the main menu, song select and the results screen, and what the
//! game does to the screens around it (`OsuGame`): they sit below the toolbar, and while the settings are open they move sideways and dim.
//!
//! Like the settings overlay it has its own tree and input manager above every screen. The window's pointer events reach it first (`route`);
//! it takes a press only over its own bar, so the screens below keep every other event. Each frame it writes the screens' layout
//! ([`osu_lazer::screen_fx::set_layout`], read by every screen tree before it updates), draws after the settings overlay, and queues what
//! the player clicked ([`take_actions`]) for the window's owner.
//!
//! Hidden: during a play and before opening the main menu (lazer: `OsuScreen.ShowToolbar`/`HideOverlaysOnEnter`), and when the presentation is Stable.
//! Unavailable offline: the buttons that lead to something online (news, wiki, rankings, beatmap listing, chat, the social
//! overlay), because osu-rs has no online side; the changelog, user and notification buttons are osu-rs's own (the
//! releases panel, the local profile page and the notification panel), and the music button is shown too, as its overlay does not exist here (shortcut: it
//! does nothing).

use crate::settings;
use osu_lazer::hover::LastHoverPlayback;
use osu_lazer::screen_fx::{self, ScreenFx, ScreenLayout};
use osu_lazer::song_select::host::{ScaledHost, set_scaling, ui_scale, HostSample};
use osu_lazer::toolbar::{ClockDisplayMode, TimeOfDay, Toolbar, ToolbarEvent, ToolbarGlyphs, ToolbarOptions};
use osu_render::{FontStore, Scene};
use osu_ui::*;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;
use winit::event::{ElementState, WindowEvent};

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
    /// the user button: osu-rs's local profile page (lazer opens its login popover there)
    ToggleProfile,
}

pub struct LazerToolbar {
    tree: Tree,
    content: NodeId,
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
    ruleset_locked: bool,
    settings_open: bool,
    changelog_open: bool,
    profile_open: bool,
    actions: Vec<ToolbarAction>,
    /// the `settings::generation()` the clock's setting values were read at
    seen_generation: u64,
}

impl LazerToolbar {
    fn new(fonts: FontStore, assets: &Path, size: [f32; 2]) -> LazerToolbar {
        let size = v2(size[0], size[1]);
        let ScaledHost { mut tree, mut input, content, samples } = ScaledHost::new(fonts, size);
        let s = settings::current();
        let badges: Vec<_> = osu_ui::icons::IconStore::load(assets).ok().map(|mut icons| {
            osu_lazer::toolbar::OTHER_RULESETS.iter().filter_map(|&(key, name)| icons.osu_icon(key).map(|glyph| (name, glyph))).collect()
        }).unwrap_or_default();
        let mut toolbar = Toolbar::with_badges(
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
                own_pages: !crate::edition::pure(),
            },
            &badges,
        );
        toolbar.set_volume(s.master);
        LazerToolbar {
            tree,
            content,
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
            ruleset_locked: false,
            settings_open: false,
            changelog_open: false,
            profile_open: false,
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
        set_scaling(&mut self.tree, self.content, size);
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
    fn frame(&mut self, open: bool, profile_open: bool) {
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
        if profile_open != self.profile_open {
            self.profile_open = profile_open;
            self.toolbar.set_profile_open(&mut self.tree, profile_open);
        }
        let g = settings::generation();
        if g != self.seen_generation {
            self.seen_generation = g;
            let s = settings::current();
            self.toolbar.set_prefer_24_hour(&mut self.tree, s.prefer_24_hour, local_time());
            self.toolbar.set_clock_mode(&mut self.tree, ClockDisplayMode::from_name(&s.clock_mode).unwrap_or(ClockDisplayMode::Full));
            self.toolbar.set_volume(s.master);
        }
        self.toolbar.set_ruleset_locked(&mut self.tree, self.ruleset_locked);
        self.toolbar.set_notifications_open(&mut self.tree, crate::updater::panel_visible());
        self.toolbar.set_unread_count(&mut self.tree, crate::updater::unread_count());
        self.toolbar.set_listing_enabled(&mut self.tree, settings::online_downloads());
        let inputs = std::mem::take(&mut self.inputs);
        self.input.update(&mut self.tree, t, &inputs);
        for e in self.toolbar.take_events() {
            match e {
                ToolbarEvent::ToggleSettings => self.actions.push(ToolbarAction::ToggleSettings),
                ToolbarEvent::Home => self.actions.push(ToolbarAction::Home),
                ToolbarEvent::ToggleNotifications => self.actions.push(ToolbarAction::ToggleNotifications),
                ToolbarEvent::ToggleChangelog => self.actions.push(ToolbarAction::ToggleChangelog),
                // osu-rs: opens the local profile, lazer opens the login popover
                ToolbarEvent::ToggleProfile => self.actions.push(ToolbarAction::ToggleProfile),
                ToolbarEvent::ToggleBeatmapListing => self.actions.push(ToolbarAction::ToggleBeatmapListing),
                ToolbarEvent::ClockMode(m) => {
                    settings::update(|s| s.clock_mode = m.name().to_string());
                }
            }
        }
        // ToolbarClock reports the whole game session, including the intro before the first toolbar.
        self.toolbar.update(&mut self.tree, local_time(), crate::hub::since_start_ms());
        osu_lazer::ui_scale::refresh(&mut self.tree, self.content);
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

fn local_time() -> TimeOfDay {
    let t = crate::local_time::now();
    TimeOfDay { hour: t.hour, minute: t.minute, second: t.second }
}

// ---- the hub's copy and the window's events ----

pub(crate) fn ensure(size: [f32; 2]) -> bool {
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
pub fn set_wanted(wanted: bool, ruleset_locked: bool, size: [f32; 2]) {
    if wanted && !ensure(size) {
        return;
    }
    crate::hub::with(|h| {
        if let Some(t) = h.lazer_toolbar.as_mut() {
            t.wanted = wanted;
            t.ruleset_locked = ruleset_locked;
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
    let profile_open = crate::lazer_profile::is_open();
    crate::hub::with(|h| {
        let Some(t) = h.lazer_toolbar.as_mut() else { return };
        t.resize(window.0 as f32, window.1 as f32);
        if t.visible() || screen_fx::layout() != ScreenLayout::default() {
            t.frame(open, profile_open);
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
                let Some(b) = crate::input_modes::ui_button(*button) else { return false };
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

/// The user button's centre in window pixels (integration tests click it).
#[doc(hidden)]
pub fn user_button_centre() -> Option<[f32; 2]> {
    crate::hub::with(|h| {
        let t = h.lazer_toolbar.as_ref()?;
        let mut stack = vec![t.tree.root()];
        while let Some(n) = stack.pop() {
            let node = t.tree.node(n);
            if node.type_name == Some("ToolbarUserButton") {
                let q = t.tree.screen_space_draw_quad(n);
                return Some([(q.tl.x + q.br.x) / 2.0, (q.tl.y + q.br.y) / 2.0]);
            }
            stack.extend(node.children.iter().copied());
        }
        None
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
