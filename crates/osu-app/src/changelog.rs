//! The osu-rs changelog panel, opened by the toolbar's changelog button: the releases from GitHub, fetched in the background
//! when the panel opens (the same request, TLS setup and user agent as the update checker; no auth, as there), cached for the
//! session, and drawn by `osu_lazer::changelog` in its own tree above every screen, under the toolbar.
//!
//! lazer: osu.Game/Overlays/ChangelogOverlay.cs (`PopIn` fetches once, `OnPressed` Back hides) and
//! osu.Game/Overlays/Notifications/NotificationSection.cs's panel behaviour, as `updater::panel_input` ports it for the
//! notification panel: a press outside the panel begins a close on the release, the wheel never reaches the screen, and
//! Escape hides.
//!
//! This is an osu-rs feature with no lazer oracle (lazer's changelog is online), so it is proven by the unit tests here and
//! in `osu_lazer::changelog` / `osu_update`, with canned releases JSON, never the network.

use osu_lazer::changelog::{ChangelogGlyphs, ChangelogOverlay, ChangelogRelease};
use osu_lazer::screen_fx;
use osu_lazer::song_select::host::{scaling_content, set_scaling};
use osu_render::Scene;
use osu_ui::*;
use osu_update::{NotesStatus, ReleaseNote, ReleaseNotesFetch, RELEASES_URL};
use std::cell::RefCell;
use std::sync::Arc;
use std::time::Instant;
use winit::event::{ElementState, MouseButton as WinMouseButton, WindowEvent};

/// Shown when the releases could not be loaded (offline is the usual reason). The detail stays in the log.
pub const TEXT_ERROR: &str = "Could not load releases. Check your connection and try again.";

/// The slide in and out, with room for the fade (as the notification panel's).
const PANEL_SLIDE_MS: f64 = 800.0;

/// A release plus its notes, as the panel shows them (`version` always, `name` when GitHub titled it).
pub fn releases_view(notes: &[ReleaseNote]) -> Vec<ChangelogRelease> {
    notes
        .iter()
        .map(|n| ChangelogRelease { version: n.version.to_string(), name: n.name.clone(), date: n.date.clone(), body: n.body.clone() })
        .collect()
}

/// What the panel is asked: the window's events, reduced to what it reacts to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PanelEvent {
    /// The toolbar's changelog button.
    Toggle,
    /// Escape.
    Back,
    /// Enter: used up while shown.
    Select,
    /// The pointer moved to this window position.
    Move([f32; 2]),
    /// The left button went down at this window position.
    Down([f32; 2]),
    /// The left button went up at this window position.
    Up([f32; 2]),
    /// The wheel turned over this window position.
    Scroll([f32; 2], f32),
}

struct Ui {
    tree: Tree,
    input: InputManager,
    overlay: ChangelogOverlay,
    emitter: Emitter,
    content: NodeId,
    panel_area: NodeId,
    size: Vec2,
    started: Instant,
    inputs: Vec<Input>,
    /// the panel's slide-out runs until this time (ms): it is drawn until then
    panel_until: f64,
    /// a press began outside the shown panel: it closes on the release outside too
    close_on_up: bool,
}

impl Ui {
    fn build(size: [f32; 2]) -> Option<Ui> {
        let assets = crate::skin::asset_dir()?;
        let fonts = match crate::lazer_select::read_fonts(&assets) {
            Ok(f) => f,
            Err(e) => {
                crate::diag_warn!("changelog unavailable: {e}");
                return None;
            }
        };
        let size = v2(size[0], size[1]);
        let mut tree = Tree::new();
        tree.set_fonts(fonts);
        let root = tree.root();
        tree.set_size(root, size);
        let content = scaling_content(&mut tree, root);
        set_scaling(&mut tree, content, size);
        // the panel sits below the toolbar (its area is padded by the inset in `paint`)
        let panel_area = tree.add(content, Kind::Container);
        tree.set_relative_size_axes(panel_area, Axes::BOTH);
        tree.set_width(panel_area, 1.0);
        tree.set_height(panel_area, 1.0);
        let overlay = ChangelogOverlay::new(&mut tree, panel_area, ChangelogGlyphs::load(&assets));
        Some(Ui {
            tree,
            input: InputManager::new(),
            overlay,
            panel_area,
            panel_until: 0.0,
            close_on_up: false,
            emitter: Emitter::new(),
            content,
            size,
            started: Instant::now(),
            inputs: Vec::new(),
        })
    }

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
    }

    fn hide_panel(&mut self) {
        let t = self.now();
        self.tree.set_clock_time(ClockId(0), t);
        if self.overlay.is_visible() {
            self.overlay.hide(&mut self.tree, t);
            self.panel_until = t + PANEL_SLIDE_MS;
        }
        self.close_on_up = false;
    }
}

/// What a poll of the running fetch found (each finish is reported once, then the fetch is dropped).
enum Poll {
    Idle,
    Loading,
    BecameReady,
    BecameFailed,
}

struct State {
    ui: Option<Ui>,
    ui_failed: bool,
    fetch: Option<ReleaseNotesFetch>,
    /// The releases of this session, once a fetch has succeeded.
    cache: Option<Vec<ReleaseNote>>,
    activation_disabled: bool,
    size: [f32; 2],
}

thread_local! {
    static STATE: RefCell<State> = const { RefCell::new(State { ui: None, ui_failed: false, fetch: None, cache: None, activation_disabled: false, size: [1920.0, 1080.0] }) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

impl State {
    fn ensure_ui(&mut self, size: [f32; 2]) -> Option<&mut Ui> {
        if self.ui.is_none() && !self.ui_failed {
            self.ui = Ui::build(size);
            self.ui_failed = self.ui.is_none();
        }
        self.ui.as_mut()
    }

    /// Moves a finished fetch into the cache (or drops it, failed). The panel is only touched when it is shown.
    fn poll(&mut self) -> Poll {
        let Some(fetch) = &self.fetch else { return Poll::Idle };
        match fetch.status() {
            NotesStatus::Loading => Poll::Loading,
            NotesStatus::Ready(notes) => {
                self.cache = Some(notes);
                self.fetch = None;
                let shown = self.ui.as_ref().is_some_and(|u| u.overlay.is_visible());
                if shown {
                    let releases = releases_view(self.cache.as_ref().expect("cached"));
                    if let Some(ui) = self.ui.as_mut() {
                        ui.overlay.set_releases(&mut ui.tree, &releases);
                    }
                }
                Poll::BecameReady
            }
            NotesStatus::Failed(e) => {
                crate::diag_warn!("changelog: could not load releases: {e}");
                self.fetch = None;
                if let Some(ui) = self.ui.as_mut()
                    && ui.overlay.is_visible()
                {
                    ui.overlay.set_error(&mut ui.tree, TEXT_ERROR);
                }
                Poll::BecameFailed
            }
        }
    }

    fn start_fetch(&mut self) {
        // the update checker's client: same TLS setup and `osu-rs/<version>` user agent (`updater::make_http`), and no auth
        let http: Arc<dyn osu_update::Http> = Arc::new(osu_update::UreqHttp::new(&osu_update::user_agent()));
        self.fetch = Some(ReleaseNotesFetch::start(http, RELEASES_URL.to_string()));
    }

    /// The panel has just opened: cached releases at once, a running fetch as "loading", a fetch that just failed as the error
    /// line (no immediate retry), and otherwise a new fetch in the background.
    fn on_open(&mut self) {
        match self.poll() {
            Poll::BecameFailed => {} // `poll` already put the error line up
            _ => {
                let cached = self.cache.as_ref().map(|notes| releases_view(notes));
                let busy = self.fetch.as_ref().is_some_and(ReleaseNotesFetch::busy);
                if !busy && cached.is_none() {
                    self.start_fetch();
                }
                if let Some(ui) = self.ui.as_mut() {
                    match &cached {
                        Some(releases) => ui.overlay.set_releases(&mut ui.tree, releases),
                        None => ui.overlay.set_loading(&mut ui.tree),
                    }
                }
            }
        }
    }
}

/// Whether the panel is shown (the toolbar's changelog button is lit while it is).
pub fn is_open() -> bool {
    with(|st| st.ui.as_ref().is_some_and(|u| u.overlay.is_visible()))
}

/// How far the panel's content is scrolled, in pixels (for the tests).
pub fn panel_scroll() -> f32 {
    with(|st| st.ui.as_ref().map_or(0.0, |u| u.overlay.scroll_offset()))
}

/// A play that is running turns the panel off, as it does the notification panel's. Toggling is refused while it runs.
pub fn set_activation_disabled(disabled: bool) {
    with(|st| {
        st.activation_disabled = disabled;
        if disabled && let Some(ui) = st.ui.as_mut() {
            ui.hide_panel();
        }
    });
}

/// The panel's reaction to `ev`. Returns true when it is used up. While the panel shows it blocks the keys and the mouse
/// below the toolbar (the toolbar is above it and is asked first, so its changelog button still toggles the panel).
pub fn panel_input(ev: PanelEvent) -> bool {
    with(|st| {
        let size = st.size;
        if ev == PanelEvent::Toggle && st.activation_disabled {
            return true;
        }
        let shown = st.ui.as_ref().is_some_and(|u| u.overlay.is_visible());
        if !shown && ev != PanelEvent::Toggle {
            return false;
        }
        if ev == PanelEvent::Toggle {
            let Some(ui) = st.ensure_ui(size) else { return false };
            let was_shown = ui.overlay.is_visible();
            let t = ui.now();
            ui.tree.set_clock_time(ClockId(0), t);
            ui.overlay.toggle(&mut ui.tree, t);
            ui.panel_until = t + PANEL_SLIDE_MS;
            ui.close_on_up = false;
            if !was_shown {
                st.on_open();
            }
            return true;
        }
        let Some(ui) = st.ensure_ui(size) else { return false };
        let over = |ui: &Ui, p: [f32; 2]| ui.overlay.panel_contains(&ui.tree, v2(p[0], p[1]));
        match ev {
            PanelEvent::Toggle => true, // handled above
            PanelEvent::Back => {
                ui.hide_panel();
                true
            }
            PanelEvent::Select => true,
            PanelEvent::Move(p) => {
                ui.inputs.push(Input::MouseMove(v2(p[0], p[1])));
                false
            }
            PanelEvent::Down(p) => {
                // a press outside begins a close (`closeOnMouseUp`)
                ui.close_on_up = !over(ui, p);
                if !ui.close_on_up {
                    ui.inputs.push(Input::MouseMove(v2(p[0], p[1])));
                    ui.inputs.push(Input::MouseButton(MouseButton::Left, true));
                }
                true
            }
            PanelEvent::Up(p) => {
                if std::mem::take(&mut ui.close_on_up) && !over(ui, p) {
                    ui.hide_panel();
                } else {
                    ui.inputs.push(Input::MouseButton(MouseButton::Left, false));
                }
                true
            }
            PanelEvent::Scroll(p, notches) => {
                if over(ui, p) {
                    ui.overlay.scroll(&mut ui.tree, notches);
                }
                true
            }
        }
    })
}

/// The window's events for the panel (see `panel_input`). Call after the toolbar and the notification panel, before the screens.
pub fn route_panel(event: &WindowEvent, _mods: winit::keyboard::ModifiersState) -> bool {
    use winit::keyboard::{KeyCode, PhysicalKey};
    let pointer = crate::hub::pointer();
    match event {
        WindowEvent::KeyboardInput { event: ke, .. } => {
            let shown = is_open();
            // a release always passes on: a key pressed before the panel opened (Ctrl held in song select) must not
            // stay held below it (a release of a key that is not held is ignored there)
            if ke.state != ElementState::Pressed {
                return false;
            }
            let PhysicalKey::Code(code) = ke.physical_key else { return shown };
            let ev = match code {
                KeyCode::Escape => PanelEvent::Back,
                KeyCode::Enter | KeyCode::NumpadEnter => PanelEvent::Select,
                // `BlockNonPositionalInput`: no other key reaches the screen below while shown
                _ => return shown,
            };
            if ke.repeat {
                return shown;
            }
            panel_input(ev)
        }
        WindowEvent::CursorMoved { position, .. } => panel_input(PanelEvent::Move([position.x as f32, position.y as f32])),
        WindowEvent::MouseInput { state, button, .. } => {
            if *button != WinMouseButton::Left {
                return is_open();
            }
            panel_input(if *state == ElementState::Pressed { PanelEvent::Down(pointer) } else { PanelEvent::Up(pointer) })
        }
        WindowEvent::MouseWheel { delta, .. } => {
            let (delta, _) = crate::scroll_input::from_winit(delta);
            panel_input(PanelEvent::Scroll(pointer, delta.y))
        }
        // resizes, focus and the rest still reach the window (as the notification panel's route leaves them)
        _ => false,
    }
}

/// Draws the panel over `scene` (after the toolbar). A frame costs nothing while none was ever opened; a finished fetch is
/// taken into the cache even while the panel is closed.
pub fn paint(scene: &mut Scene, window: (u32, u32)) {
    with(|st| {
        st.size = [window.0 as f32, window.1 as f32];
        st.poll();
        let Some(ui) = st.ui.as_mut() else { return };
        let size = v2(window.0 as f32, window.1 as f32);
        if size != ui.size {
            ui.size = size;
            let root = ui.tree.root();
            ui.tree.set_size(root, size);
            set_scaling(&mut ui.tree, ui.content, size);
        }
        let t = ui.now();
        if !ui.overlay.is_visible() && ui.inputs.is_empty() && t >= ui.panel_until {
            return;
        }
        ui.tree.set_clock_time(ClockId(0), t);
        let y = screen_fx::layout().top_inset;
        ui.tree.set_padding(ui.panel_area, MarginPadding { top: y, ..MarginPadding::ZERO });
        let inputs = std::mem::take(&mut ui.inputs);
        ui.input.update(&mut ui.tree, t, &inputs);
        ui.tree.update();
        scene.set_window_space(true);
        ui.emitter.emit(&ui.tree, scene, EmitOptions::default());
        scene.set_window_space(false);
    });
}

/// The listing's texts, top to bottom (for the tests).
#[cfg(test)]
pub fn test_texts() -> Vec<String> {
    with(|st| st.ui.as_ref().map_or_else(Vec::new, |ui| ui.overlay.texts(&ui.tree)))
}

/// Seeds the session cache (tests; no network anywhere near them).
#[cfg(test)]
pub fn test_seed_cache(notes: Vec<ReleaseNote>) {
    with(|st| st.cache = Some(notes));
}

/// Seeds a running fetch over `http` (tests feed canned JSON through it).
#[cfg(test)]
pub fn test_start_fetch(http: Arc<dyn osu_update::Http>) {
    with(|st| {
        st.cache = None;
        st.fetch = Some(ReleaseNotesFetch::start(http, RELEASES_URL.to_string()));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use osu_update::HttpError;
    use std::io::Write;

    fn note(tag: &str, name: &str, date: &str, body: &str) -> ReleaseNote {
        ReleaseNote { version: osu_update::Version::parse(tag).unwrap(), tag: tag.to_string(), name: name.to_string(), date: date.to_string(), body: body.to_string(), prerelease: true }
    }

    fn assets_ready() -> bool {
        crate::skin::asset_dir().is_some_and(|a| crate::lazer_select::read_fonts(&a).is_ok())
    }

    /// The listing's word fragments as one readable line (a text flow adds spacer nodes between words).
    fn flat() -> String {
        test_texts().join(" ").split_whitespace().collect::<Vec<_>>().join(" ")
    }

    struct CannedWeb(Result<String, u16>);

    impl osu_update::Http for CannedWeb {
        fn get_text(&self, _: &str, _: u64) -> Result<String, HttpError> {
            self.0.clone().map_err(HttpError::Status)
        }
        fn download(&self, _: &str, _: &mut dyn Write, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<(), HttpError> {
            Err(HttpError::Status(404))
        }
    }

    const CANNED: &str = r#"[
        {"tag_name":"2026.1208.0-beta","name":"Second","published_at":"2026-12-08T00:00:00Z","body":"Fixes\n\n- a fix","prerelease":true,"assets":[]},
        {"tag_name":"2026.1210.0-beta","name":"Winter update","published_at":"2026-12-10T00:00:00Z","body":"New\n\n- **fast** select","prerelease":true,"assets":[]}
    ]"#;

    #[test]
    fn opening_shows_the_cached_releases_newest_first() {
        if !assets_ready() {
            return;
        }
        test_seed_cache(vec![note("2026.1210.0-beta", "Winter update", "2026-12-10", "New\n\n- fast select"), note("2026.1208.0-beta", "", "2026-12-08", "a fix")]);
        assert!(panel_input(PanelEvent::Toggle));
        assert!(is_open());
        let texts = test_texts();
        let joined = flat();
        assert!(joined.contains("Winter update"), "{joined}");
        assert!(joined.contains("10 December 2026"), "{joined}");
        assert!(joined.contains("2026.1210.0-beta"), "{joined}");
        assert!(joined.contains("fast select"), "{joined}");
        assert!(texts.iter().position(|t| t == "Winter update") < texts.iter().position(|t| t == "2026.1208.0-beta"), "newest first: {joined}");
        assert!(panel_input(PanelEvent::Toggle), "the button again closes");
        assert!(!is_open());
    }

    #[test]
    fn escape_and_an_outside_click_close_and_the_wheel_scrolls() {
        if !assets_ready() {
            return;
        }
        test_seed_cache(vec![note("2026.1210.0-beta", "", "2026-12-10", &"line of notes\n".repeat(60))]);
        assert!(panel_input(PanelEvent::Toggle));
        // let the slide-in finish and the layout settle, as a running game would
        for _ in 0..40 {
            paint(&mut Scene::new(), (1920, 1080));
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(panel_input(PanelEvent::Scroll([1900.0, 100.0], -3.0)), "the wheel is the panel's while shown");
        assert!(panel_scroll() > 0.0, "scrolled");
        assert!(panel_input(PanelEvent::Back));
        assert!(!is_open(), "Escape closes");
        assert!(!panel_input(PanelEvent::Back), "Escape when closed is not the panel's");

        assert!(panel_input(PanelEvent::Toggle));
        assert!(panel_input(PanelEvent::Down([10.0, 100.0])), "a press outside is taken");
        assert!(panel_input(PanelEvent::Up([10.0, 100.0])));
        assert!(!is_open(), "a click outside closes on the release");
    }

    #[test]
    fn a_background_fetch_fills_the_panel_and_is_then_cached() {
        if !assets_ready() {
            return;
        }
        test_start_fetch(Arc::new(CannedWeb(Ok(CANNED.to_string()))));
        assert!(panel_input(PanelEvent::Toggle));
        assert!(is_open());
        let t = Instant::now();
        while test_texts().iter().all(|x| x != "Winter update") && t.elapsed().as_secs() < 10 {
            paint(&mut Scene::new(), (1920, 1080));
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let joined = flat();
        assert!(joined.contains("Winter update") && joined.contains("10 December 2026"), "{joined}");
        assert!(joined.contains("- a fix"), "{joined}");
        // closed and reopened: the cache shows at once, with no new fetch
        assert!(panel_input(PanelEvent::Toggle));
        assert!(panel_input(PanelEvent::Toggle));
        assert!(test_texts().iter().any(|x| x == "Winter update"));
    }

    #[test]
    fn a_failed_fetch_shows_the_error_line() {
        if !assets_ready() {
            return;
        }
        test_start_fetch(Arc::new(CannedWeb(Err(404))));
        assert!(panel_input(PanelEvent::Toggle));
        let t = Instant::now();
        while !flat().contains(TEXT_ERROR) && t.elapsed().as_secs() < 10 {
            paint(&mut Scene::new(), (1920, 1080));
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(flat().contains(TEXT_ERROR), "{}", flat());
    }

    #[test]
    fn toggling_is_refused_while_a_play_runs() {
        set_activation_disabled(true);
        assert!(panel_input(PanelEvent::Toggle), "the key is the panel's");
        assert!(!is_open());
        set_activation_disabled(false);
    }
}
