//! Updates like lazer's: a check when the game has started, a download in the background with lazer's progress notification, a
//! notification that says the update is ready, and a click on it restarts into the new version.
//!
//! lazer: osu.Game/Updater/UpdateManager.cs, osu.Desktop/Updater/VelopackUpdateManager.cs (`PerformUpdateCheck`, `downloadUpdate`,
//! `runOutsideOfGameplay`, `restartToApplyUpdate`), osu.Game/Overlays/Settings/Sections/General/UpdateSettings.cs (`checkForUpdates`)
//!
//! The work is `osu_update` (version rules, GitHub's releases, the download and its SHA-256 check, the installer and the file swap). The
//! toasts are `osu_lazer::notification`. This module is the glue: a small state machine ([`Flow`]) that turns what the worker thread
//! reports into notification commands, the view that draws them above every screen (its own tree and input manager, like the toolbar),
//! and the three moments the window's owner calls: the frame, the exit, and a click on the ready notification.
//!
//! What differs from lazer, on purpose: osu-rs has no notification panel, so the "update ready" notification stays on screen until it is
//! clicked or closed (see `osu_lazer::notification`); the check runs once per launch (lazer repeats it every 30 minutes); a check can be
//! switched off in the settings, and then no web request is made; a local build (no `OSU_RS_VERSION` stamp) never checks.

use crate::settings;
use osu_lazer::notification::{NotificationEvent, NotificationGlyphs, NotificationId, NotificationOverlay, NotificationSpec, ProgressState};
use osu_lazer::song_select::host::HostSample;
use osu_render::Scene;
use osu_ui::*;
use osu_update::updater::Ready;
use osu_update::{Config, Http, InstallKind, Status, Stream, Updater, UreqHttp, Version};
use std::cell::RefCell;
use std::sync::Arc;
use winit::event::{ElementState, WindowEvent};

/// lazer: `NotificationsStrings.DownloadingUpdate`
pub const TEXT_DOWNLOADING: &str = "Downloading update...";
/// lazer: `NotificationsStrings.UpdateReadyToInstall`
pub const TEXT_READY: &str = "Update ready to install. Click to restart!";
/// lazer: `GeneralSettingsStrings.CheckingForUpdates`
pub const TEXT_CHECKING: &str = "Checking for updates";
/// osu-rs's own: the button on a local build, which has no release to compare with.
pub const TEXT_DEV_BUILD: &str = "This is a development build. It does not check for updates.";

/// lazer: `GeneralSettingsStrings.RunningLatestRelease`
pub fn text_latest(version: &str) -> String {
    format!("You are running the latest release ({version})")
}

// ---- the flow ----

/// What the notifications should do next.
#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    /// the "Checking for updates" progress notification of the settings button
    PostChecking,
    /// `checkingNotification.CompleteSilently()`
    CloseChecking,
    /// `RunningLatestRelease`
    PostLatest(String),
    /// `new UpdateDownloadProgressNotification` with `StartDownload()`
    PostDownloading,
    /// `progressNotification.Progress = p`
    Progress(f32),
    /// `State = Completed`: the progress notification closes and the ready notification takes its place
    CompleteDownloading,
    /// `FailDownload()`: cancelled and closed, without a word
    FailDownloading,
    /// `UpdateReadyNotification`
    PostReady,
}

/// What a check reports, turned into notification commands. One per check.
pub struct Flow {
    manual: bool,
    current: String,
    checking: bool,
    downloading: bool,
    done: bool,
    last_progress: f32,
}

impl Flow {
    /// `manual`: the "Check for updates" button started it (it posts the checking notification and the "latest release" note).
    pub fn new(manual: bool, current: &str) -> Flow {
        Flow { manual, current: current.to_string(), checking: false, downloading: false, done: false, last_progress: -1.0 }
    }

    /// The commands for the start of the check.
    pub fn begin(&mut self) -> Vec<Cmd> {
        if self.manual {
            self.checking = true;
            vec![Cmd::PostChecking]
        } else {
            vec![]
        }
    }

    /// The commands for what the worker reports now (call with every poll; a repeated report gives nothing).
    pub fn observe(&mut self, status: &Status) -> Vec<Cmd> {
        let mut out = Vec::new();
        if self.done {
            return out;
        }
        let close_checking = |s: &mut Flow, out: &mut Vec<Cmd>| {
            if std::mem::take(&mut s.checking) {
                out.push(Cmd::CloseChecking);
            }
        };
        match status {
            Status::Checking => {}
            Status::UpToDate => {
                close_checking(self, &mut out);
                if self.manual {
                    out.push(Cmd::PostLatest(self.current.clone()));
                }
                self.done = true;
            }
            Status::Downloading { received, total, .. } => {
                // the check is over once the download has begun (lazer's `PerformUpdateCheck` returns true there)
                close_checking(self, &mut out);
                if !self.downloading {
                    self.downloading = true;
                    out.push(Cmd::PostDownloading);
                }
                if let Some(t) = total.filter(|t| *t > 0) {
                    let p = (*received as f64 / t as f64) as f32;
                    // the notification's bar moves in whole percents
                    if ((p * 100.0).floor() - (self.last_progress * 100.0).floor()).abs() >= 1.0 {
                        self.last_progress = p;
                        out.push(Cmd::Progress(p));
                    }
                }
            }
            Status::Ready(_) => {
                close_checking(self, &mut out);
                if self.downloading {
                    out.push(Cmd::Progress(1.0));
                    out.push(Cmd::CompleteDownloading);
                }
                out.push(Cmd::PostReady);
                self.done = true;
            }
            // every failure is quiet: the log has it, the screen does not
            Status::Failed => {
                close_checking(self, &mut out);
                if self.downloading {
                    out.push(Cmd::FailDownloading);
                }
                self.done = true;
            }
        }
        out
    }
}

/// Whether the check starts at all: not on a local build, not with the setting off. Returns the worker, which has made no request yet
/// when this returns `None`.
pub fn start_updater(current: Option<Version>, enabled: bool, http: Arc<dyn Http>, kind: InstallKind, stream: Stream) -> Option<Updater> {
    let current = current?;
    Updater::start(enabled, http, Config::new(current, stream, kind))
}

pub use panel_host::PanelEvent;

// ---- the shared panel host ----

pub(crate) mod panel_host {
    //! The host both slide-in side panels share in this app: the notification panel (in `updater`, Ctrl+N) and osu-rs's changelog
    //! panel (`changelog`). One scaled tree, input manager and emitter per panel, built lazily on first use; the slide deadline,
    //! the outside-press latch, the wheel and key routing are here, the overlays are `osu_lazer`'s (`drawer::SlidePanel`).
    //!
    //! lazer: osu.Game/Overlays/Notifications/NotificationSection.cs's panel behaviour, as `OsuFocusedOverlayContainer` ports it
    //! (`OnPressed`: Back hides, Select is used up; `closeOnMouseUp`: a press outside begins a close) and
    //! `OverlayContainer.ToggleVisibility`; the toast tray and toolbar above a panel are asked first by the window's owner.

    use osu_lazer::drawer::SlidePanel;
    use osu_lazer::screen_fx;
    use osu_lazer::song_select::host::{scaling_content, set_scaling};
    use osu_render::Scene;
    use osu_ui::*;
    use std::path::PathBuf;
    use std::time::Instant;
    use winit::event::{ElementState, MouseButton as WinMouseButton, WindowEvent};
    use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};

    /// The slide in and out, with room for the fade (`NotificationOverlay.TRANSITION_LENGTH`, with room for the fade)
    const PANEL_SLIDE_MS: f64 = 800.0;

    /// What a side panel is asked: the window's events, reduced to what it reacts to.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum PanelEvent {
        /// The panel's toggle (Ctrl+N, the toolbar's button): `ToggleVisibility`.
        Toggle,
        /// Escape (`GlobalAction.Back`): hides.
        Back,
        /// Enter (`GlobalAction.Select`): used up while shown.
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

    /// The scaled tree both panels start from, before their overlay exists: fonts, the root at the window size, and the scaling
    /// content. The caller adds its `panel_area` and builds its overlay in its own order (the notification overlay's tray comes
    /// before its panel area, the changelog's panel area before its overlay), then [`Panel::finish`] joins them.
    pub struct Parts {
        pub tree: Tree,
        pub input: InputManager,
        pub emitter: Emitter,
        pub content: NodeId,
        pub size: Vec2,
        pub started: Instant,
        pub inputs: Vec<Input>,
        /// the panel's slide-out runs until this time (ms): it is drawn until then
        pub panel_until: f64,
        /// a press began outside the shown panel: it closes on the release outside too
        pub close_on_up: bool,
    }

    impl Parts {
        /// The full-window area the panel sits in, padded below the toolbar by `paint`.
        pub fn panel_area(&mut self) -> NodeId {
            let area = self.tree.add(self.content, Kind::Container);
            self.tree.set_relative_size_axes(area, Axes::BOTH);
            self.tree.set_width(area, 1.0);
            self.tree.set_height(area, 1.0);
            area
        }
    }

    /// One panel's host: its scaled tree and input, its overlay, and the slide bookkeeping.
    pub struct Panel<O> {
        pub tree: Tree,
        pub input: InputManager,
        pub overlay: O,
        pub emitter: Emitter,
        pub content: NodeId,
        /// the full-window area the panel sits in, padded below the toolbar (lazer's overlays start under it)
        pub panel_area: NodeId,
        pub size: Vec2,
        pub started: Instant,
        pub inputs: Vec<Input>,
        /// the panel's slide-out runs until this time (ms): it is drawn until then even with nothing showing
        pub panel_until: f64,
        /// a press began outside the shown panel: `OsuFocusedOverlayContainer.closeOnMouseUp`
        pub close_on_up: bool,
    }

    impl<O: SlidePanel> Panel<O> {
        /// Fonts and the scaled tree at `size`; `None` (logged as "`unavailable`: …") with no lazer assets. The caller builds
        /// its overlay from the returned assets path, in its own node order, then calls [`Panel::finish`].
        pub fn start(size: [f32; 2], unavailable: &str) -> Option<(Parts, PathBuf)> {
            let assets = crate::skin::asset_dir()?;
            let fonts = match crate::lazer_select::read_fonts(&assets) {
                Ok(f) => f,
                Err(e) => {
                    crate::diag_warn!("{unavailable}: {e}");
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
            Some((Parts { tree, input: InputManager::new(), emitter: Emitter::new(), content, size, started: Instant::now(), inputs: Vec::new(), panel_until: 0.0, close_on_up: false }, assets))
        }

        /// Joins the started parts, the caller's panel area and its overlay into the panel.
        pub fn finish(parts: Parts, panel_area: NodeId, overlay: O) -> Panel<O> {
            Panel { tree: parts.tree, input: parts.input, overlay, emitter: parts.emitter, content: parts.content, panel_area, size: parts.size, started: parts.started, inputs: parts.inputs, panel_until: parts.panel_until, close_on_up: parts.close_on_up }
        }

        pub fn now(&self) -> f64 {
            self.started.elapsed().as_secs_f64() * 1000.0
        }

        /// Hides the panel (its slide-out keeps it drawn until the deadline) and drops any outside-press latch.
        pub fn hide_panel(&mut self) {
            let t = self.now();
            self.tree.set_clock_time(ClockId(0), t);
            if self.overlay.is_visible() {
                self.overlay.hide(&mut self.tree, t);
                self.panel_until = t + PANEL_SLIDE_MS;
            }
            self.close_on_up = false;
        }

        /// Draws the panel over `scene` in window space, below the toolbar: resizes its tree to the window, skips the frame
        /// while `skip` says there is nothing to draw, runs `before` (the tray's placement) and `after` (the overlay's own
        /// per-frame update) around the queued inputs. A frame costs nothing while `skip` holds.
        pub fn paint(&mut self, scene: &mut Scene, window: (u32, u32), skip: impl FnOnce(&Panel<O>, f64) -> bool, before: impl FnOnce(&mut Panel<O>, f32), after: impl FnOnce(&mut Panel<O>, f64)) {
            let size = v2(window.0 as f32, window.1 as f32);
            if size != self.size {
                self.size = size;
                let root = self.tree.root();
                self.tree.set_size(root, size);
                set_scaling(&mut self.tree, self.content, size);
            }
            let t = self.now();
            if skip(self, t) {
                return;
            }
            self.tree.set_clock_time(ClockId(0), t);
            // the panel sits below the toolbar (lazer's overlays start under it)
            let y = screen_fx::layout().top_inset;
            before(self, y);
            self.tree.set_padding(self.panel_area, MarginPadding { top: y, ..MarginPadding::ZERO });
            let inputs = std::mem::take(&mut self.inputs);
            self.input.update(&mut self.tree, t, &inputs);
            after(self, t);
            self.tree.update();
            scene.set_window_space(true);
            self.emitter.emit(&self.tree, scene, EmitOptions::default());
            scene.set_window_space(false);
        }
    }

    /// Builds `slot` once, until it fails once: the lazy first use both panels share. Returns the built value.
    pub fn ensure_ui<'a, T>(slot: &'a mut Option<T>, failed: &'a mut bool, build: impl FnOnce() -> Option<T>) -> Option<&'a mut T> {
        if slot.is_none() && !*failed {
            *slot = build();
            *failed = slot.is_none();
        }
        slot.as_mut()
    }

    /// `OverlayActivation.Disabled` (a play that is running): stores the flag, and a built panel hides at once.
    pub fn set_activation_disabled<T>(flag: &mut bool, ui: &mut Option<T>, disabled: bool, hide: impl FnOnce(&mut T)) {
        *flag = disabled;
        if disabled && let Some(u) = ui.as_mut() {
            hide(u);
        }
    }

    /// The panel's reaction to `ev`, once the caller has gated it (a toggle while disabled, and anything but a toggle while
    /// hidden, are the caller's: building the panel belongs to it). Returns whether the event is used up, and whether this
    /// toggle opened the panel (the changelog's fetch-on-open hooks there). `live_inputs` is whether pointer input should be
    /// queued into the tree (the notification panel queues none while its toasts are up: their own route feeds them);
    /// `reset_latch_on_toggle` is the changelog's: its toggle clears a pending outside-press close, the notification panel's
    /// leaves it as lazer's does.
    pub fn panel_input<O: SlidePanel>(panel: &mut Panel<O>, ev: PanelEvent, live_inputs: bool, reset_latch_on_toggle: bool) -> (bool, bool) {
        let over = |p: &Panel<O>, at: [f32; 2]| p.overlay.panel_contains(&p.tree, v2(at[0], at[1]));
        match ev {
            // lazer: `OverlayContainer.ToggleVisibility`
            PanelEvent::Toggle => {
                let was_shown = panel.overlay.is_visible();
                let t = panel.now();
                panel.tree.set_clock_time(ClockId(0), t);
                panel.overlay.toggle(&mut panel.tree, t);
                panel.panel_until = t + PANEL_SLIDE_MS;
                if reset_latch_on_toggle {
                    panel.close_on_up = false;
                }
                (true, !was_shown)
            }
            // lazer: `OsuFocusedOverlayContainer.OnPressed`: Back hides, Select is used up
            PanelEvent::Back => {
                panel.hide_panel();
                (true, false)
            }
            PanelEvent::Select => (true, false),
            PanelEvent::Move(p) => {
                if live_inputs {
                    panel.inputs.push(Input::MouseMove(v2(p[0], p[1])));
                }
                (false, false)
            }
            PanelEvent::Down(p) => {
                // lazer: `closeOnMouseUp = !base.ReceivePositionalInputAt(...)`: a press outside begins a close
                panel.close_on_up = !over(panel, p);
                if !panel.close_on_up && live_inputs {
                    panel.inputs.push(Input::MouseMove(v2(p[0], p[1])));
                    panel.inputs.push(Input::MouseButton(MouseButton::Left, true));
                }
                (true, false)
            }
            PanelEvent::Up(p) => {
                // lazer: `OnMouseUp`: `if (closeOnMouseUp && !contains) Hide()`
                if std::mem::take(&mut panel.close_on_up) && !over(panel, p) {
                    panel.hide_panel();
                } else if live_inputs {
                    panel.inputs.push(Input::MouseButton(MouseButton::Left, false));
                }
                (true, false)
            }
            PanelEvent::Scroll(p, notches) => {
                if over(panel, p) {
                    panel.overlay.scroll(&mut panel.tree, notches);
                }
                // `BlockScrollInput`: the wheel never reaches the screen
                (true, false)
            }
        }
    }

    /// The window's events for a panel, reduced to `PanelEvent`s for `feed`. `shown` is whether the panel is up (the caller
    /// reads it, so no state is borrowed across the call). `map_key` turns a key code into a toggle/back/select (the
    /// notification panel's Ctrl+N lives there); an unmapped key returns `shown` (`BlockNonPositionalInput`). A key release
    /// of a mapped key is used up with its press — except when `releases_pass` (the changelog: a release always passes on,
    /// so a key pressed before the panel opened, Ctrl held in song select, cannot stay held below it). A non-positional key
    /// returns `nonphysical_shown`.
    pub fn route_panel(event: &WindowEvent, mods: ModifiersState, shown: bool, releases_pass: bool, nonphysical_shown: bool, map_key: impl Fn(KeyCode, ModifiersState) -> Option<PanelEvent>, mut feed: impl FnMut(PanelEvent) -> bool) -> bool {
        let pointer = crate::hub::pointer();
        match event {
            WindowEvent::KeyboardInput { event: ke, .. } => {
                if releases_pass && ke.state != ElementState::Pressed {
                    return false;
                }
                let PhysicalKey::Code(code) = ke.physical_key else { return nonphysical_shown };
                let Some(ev) = map_key(code, mods) else { return shown };
                // the actions do not repeat; a release is used up with its press
                if ke.state != ElementState::Pressed || ke.repeat {
                    return shown || ev == PanelEvent::Toggle;
                }
                feed(ev)
            }
            WindowEvent::CursorMoved { position, .. } => feed(PanelEvent::Move([position.x as f32, position.y as f32])),
            WindowEvent::MouseInput { state, button, .. } => {
                if *button != WinMouseButton::Left {
                    return shown;
                }
                feed(if *state == ElementState::Pressed { PanelEvent::Down(pointer) } else { PanelEvent::Up(pointer) })
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (delta, _) = crate::scroll_input::from_winit(delta);
                feed(PanelEvent::Scroll(pointer, delta.y))
            }
            _ => false,
        }
    }
}

// ---- the view ----

struct Ui {
    /// the shared panel host: the scaled tree, input, emitter, the notification overlay and its panel
    panel: panel_host::Panel<NotificationOverlay>,
    bank: crate::lazer_select::SampleBank,
    checking: Option<NotificationId>,
    downloading: Option<NotificationId>,
    ready: Option<NotificationId>,
    /// Retain the ID after dismissal, since the loader only warns once per session.
    mute_warning: Option<NotificationId>,
    /// the toasts whose click shows a file (a saved screenshot): `Notification.Activated`
    files: Vec<(NotificationId, std::path::PathBuf)>,
    /// the toasts whose click watches a newly appeared replay (`replay_watch`)
    replays: Vec<(NotificationId, std::path::PathBuf)>,
    /// the toasts whose click opens a Windows settings page (a startup tip)
    links: Vec<(NotificationId, &'static str)>,
}

fn build_ui(size: [f32; 2]) -> Option<Ui> {
    let (mut parts, assets) = panel_host::Panel::<NotificationOverlay>::start(size, "notifications unavailable")?;
    let mut overlay = NotificationOverlay::new(&mut parts.tree, parts.content, NotificationGlyphs::load(&assets));
    // lazer: the `NotificationOverlay` is a child of the overlay layer, which starts below the toolbar
    let panel_area = parts.panel_area();
    overlay.attach_panel(&mut parts.tree, &mut parts.input, panel_area);
    Some(Ui { panel: panel_host::Panel::finish(parts, panel_area, overlay), bank: crate::lazer_select::SampleBank::new(Some(assets)), checking: None, downloading: None, ready: None, mute_warning: None, files: Vec::new(), replays: Vec::new(), links: Vec::new() })
}

impl Ui {
    fn post(&mut self, spec: NotificationSpec) -> NotificationId {
        let t = self.panel.now();
        self.panel.tree.set_clock_time(ClockId(0), t);
        self.panel.overlay.post(&mut self.panel.tree, &mut self.panel.input, spec, t)
    }

    fn close(&mut self, id: Option<NotificationId>) {
        if let Some(id) = id {
            let t = self.panel.now();
            self.panel.overlay.close(&mut self.panel.tree, id, t);
        }
    }

    fn apply(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::PostChecking => self.checking = Some(self.post(NotificationSpec::progress(TEXT_CHECKING, None))),
            Cmd::CloseChecking => {
                if let Some(id) = self.checking.take() {
                    // `CompleteSilently`
                    self.panel.overlay.set_state(&mut self.panel.tree, id, ProgressState::Completed);
                    self.close(Some(id));
                }
            }
            Cmd::PostLatest(v) => {
                let icon = self.panel.overlay.glyphs().check_circle.clone();
                self.post(NotificationSpec::simple(&text_latest(&v), icon));
            }
            Cmd::PostDownloading => {
                // `UpdateDownloadProgressNotification`: the download arrow in the icon, `StartDownload` (Active, progress 0)
                let id = self.post(NotificationSpec::progress(TEXT_DOWNLOADING, self.panel.overlay.glyphs().download.clone()));
                self.panel.overlay.set_state(&mut self.panel.tree, id, ProgressState::Active);
                self.downloading = Some(id);
            }
            Cmd::Progress(p) => {
                if let Some(id) = self.downloading {
                    self.panel.overlay.set_progress(&mut self.panel.tree, id, p);
                }
            }
            Cmd::CompleteDownloading => {
                if let Some(id) = self.downloading.take() {
                    self.panel.overlay.set_state(&mut self.panel.tree, id, ProgressState::Completed);
                    self.close(Some(id));
                }
            }
            Cmd::FailDownloading => {
                if let Some(id) = self.downloading.take() {
                    self.panel.overlay.set_state(&mut self.panel.tree, id, ProgressState::Cancelled);
                    self.close(Some(id));
                }
            }
            Cmd::PostReady => {
                #[cfg(target_os = "macos")]
                if !exe_path().as_deref().is_some_and(osu_update::install::can_stage_update) {
                    self.post(NotificationSpec::simple("To update, move osu-rs.app to a writable folder such as ~/Applications and reopen it.", None));
                    return;
                }
                let mut spec = NotificationSpec::completion(TEXT_READY, self.panel.overlay.glyphs());
                // no notification panel to wait in: it stays until clicked or closed
                spec.sticky = true;
                self.ready = Some(self.post(spec));
            }
        }
    }
}

struct State {
    ui: Option<Ui>,
    ui_failed: bool,
    updater: Option<Updater>,
    flow: Option<Flow>,
    auto_started: bool,
    restart: bool,
    quit_wanted: bool,
    /// `OverlayActivation.Disabled` (a play that is running): the panel cannot open and hides
    activation_disabled: bool,
    /// the window's size at the last frame (for a notification the settings button posts)
    size: [f32; 2],
    /// replay files whose notification was clicked, for the window owner to open
    replay_clicks: Vec<std::path::PathBuf>,
}

thread_local! {
    static STATE: RefCell<State> = const { RefCell::new(State { ui: None, ui_failed: false, updater: None, flow: None, auto_started: false, restart: false, quit_wanted: false, activation_disabled: false, size: [1920.0, 1080.0], replay_clicks: Vec::new() }) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

impl State {
    fn ensure_ui(&mut self, size: [f32; 2]) -> Option<&mut Ui> {
        panel_host::ensure_ui(&mut self.ui, &mut self.ui_failed, || build_ui(size))
    }

    fn run(&mut self, cmds: Vec<Cmd>, size: [f32; 2]) {
        if cmds.is_empty() {
            return;
        }
        if let Some(ui) = self.ensure_ui(size) {
            for c in cmds {
                ui.apply(c);
            }
        }
    }
}

fn make_http(version: &Version) -> Arc<dyn Http> {
    // a generic client name and the version: nothing about the user or the PC
    Arc::new(UreqHttp::new(&format!("osu-rs/{version}")))
}

fn exe_path() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    // Linux names a binary another window's update moved aside by its new name (`osu-rs.osu-rs-old`), which the next
    // start deletes: swap and restart the install's own path instead.
    Some(exe.to_str().and_then(|s| s.strip_suffix(osu_update::install::OLD_SUFFIX)).map_or(exe.clone(), Into::into))
}

fn kind_of_this_exe() -> InstallKind {
    exe_path().map_or(InstallKind::Portable, |e| osu_update::install::install_kind(&e))
}

fn stream_of(s: &settings::Settings) -> Stream {
    if s.release_beta { Stream::Beta } else { Stream::Release }
}

/// Once per launch, when the menu is up: tidies what an earlier update left, and starts the check on a worker thread if the setting is
/// on and this is a stamped build.
pub fn maybe_start() {
    if crate::edition::pure() {
        return;
    }
    with(|st| {
        if st.auto_started {
            return;
        }
        st.auto_started = true;
        let Some(version) = Version::current() else { return };
        if let Some(exe) = exe_path() {
            if let Some(d) = exe.parent() {
                osu_update::install::remove_leftovers(d);
            }
            osu_update::updater::clean_work_dir(&osu_update::default_work_dir(), &version);
        }
        let s = settings::current();
        // the one gate: with the switch off the worker is never made and no request is sent
        if let Some(u) = start_updater(Some(version.clone()), s.check_updates, make_http(&version), kind_of_this_exe(), stream_of(&s)) {
            let mut flow = Flow::new(false, &version.to_string());
            flow.begin();
            st.updater = Some(u);
            st.flow = Some(flow);
        }
    });
}

/// The "Check for updates" button (lazer: `UpdateSettings.checkForUpdates`): checks now, whatever the setting says, and says what it found.
pub fn check_now() {
    if crate::edition::pure() {
        return;
    }
    with(|st| {
        let size = st.size;
        let Some(version) = Version::current() else {
            if let Some(ui) = st.ensure_ui(size) {
                ui.post(NotificationSpec::simple(TEXT_DEV_BUILD, None));
            }
            return;
        };
        if st.updater.as_ref().is_some_and(Updater::busy) {
            return;
        }
        // an update that is already downloaded: show it again
        if st.updater.as_ref().is_some_and(|u| u.ready().is_some()) {
            st.run(vec![Cmd::PostReady], size);
            return;
        }
        let s = settings::current();
        let Some(u) = start_updater(Some(version.clone()), true, make_http(&version), kind_of_this_exe(), stream_of(&s)) else { return };
        let mut flow = Flow::new(true, &version.to_string());
        let cmds = flow.begin();
        st.updater = Some(u);
        st.flow = Some(flow);
        st.run(cmds, size);
    });
}

/// Posts a `SimpleNotification` with `text`: lazer's toast for a saved screenshot. A click shows `file` in the file explorer
/// (`Activated = () => { storage.PresentFileExternally(filename); return true; }`, and the toast closes). Returns false when the
/// notifications could not be set up (no lazer assets), so the caller can show its own notice.
pub fn post_simple(text: &str, file: Option<std::path::PathBuf>, size: [f32; 2]) -> bool {
    with(|st| {
        let Some(ui) = st.ensure_ui(size) else { return false };
        let icon = ui.panel.overlay.glyphs().info_circle.clone();
        let id = ui.post(NotificationSpec::simple(text, icon));
        if let Some(f) = file {
            ui.files.push((id, f));
        }
        true
    })
}

/// Posts a new-replay `SimpleNotification` (`replay_watch`): a click is handed to
/// the window owner ([`take_replay_clicks`]) to watch the replay. Returns false
/// when the notifications could not be set up (no lazer assets).
pub fn post_replay(text: &str, file: std::path::PathBuf, size: [f32; 2]) -> bool {
    with(|st| {
        let Some(ui) = st.ensure_ui(size) else { return false };
        let icon = ui.panel.overlay.glyphs().info_circle.clone();
        let id = ui.post(NotificationSpec::simple(text, icon));
        ui.replays.push((id, file));
        true
    })
}

/// The replay files whose notification was clicked since the last call.
pub fn take_replay_clicks() -> Vec<std::path::PathBuf> {
    with(|st| std::mem::take(&mut st.replay_clicks))
}

// lazer: PlayerLoader.cs PlayerLoader.showMuteWarningIfNeeded and Precision.AlmostBigger(double, double).
fn needs_mute_warning(master: f32, music: f32, muted: bool) -> bool {
    muted || 0.01 > f64::from(master) * f64::from(music) - 1e-7
}

pub(crate) fn warn_if_muted(size: [f32; 2]) {
    let s = settings::current();
    if !needs_mute_warning(s.master, s.music, crate::lazer_volume::is_muted()) {
        return;
    }
    with(|st| {
        if let Some(ui) = st.ensure_ui(size)
            && ui.mute_warning.is_none()
        {
            ui.mute_warning = Some(ui.post(NotificationSpec::muted(ui.panel.overlay.glyphs())));
        }
    });
}

/// Posts a startup tip as its own `SimpleNotification`. A click opens `link` (an `ms-settings:` page) and closes the toast
/// (lazer: `Activated = () => { ...; return true; }`). Returns false when the notifications could not be set up.
pub fn post_tip(text: &str, link: Option<&'static str>, size: [f32; 2]) -> bool {
    with(|st| {
        let Some(ui) = st.ensure_ui(size) else { return false };
        let icon = ui.panel.overlay.glyphs().info_circle.clone();
        let id = ui.post(NotificationSpec::simple(text, icon));
        if let Some(l) = link {
            ui.links.push((id, l));
        }
        true
    })
}

/// The window's owner calls this every frame. Turns what the worker reported into notifications (not during a play: lazer's
/// `runOutsideOfGameplay`) and what the player did with them into actions. Returns true when the player clicked "Update ready to install"
/// and the game should quit now.
pub fn frame(in_gameplay: bool, size: [f32; 2]) -> bool {
    with(|st| {
        st.size = size;
        if !in_gameplay {
            let status = st.updater.as_ref().map(Updater::status);
            if let (Some(status), Some(flow)) = (status, st.flow.as_mut()) {
                let cmds = flow.observe(&status);
                st.run(cmds, size);
            }
        }
        let events = st.ui.as_mut().map(|u| u.panel.overlay.take_events()).unwrap_or_default();
        for e in events {
            let Some(ui) = st.ui.as_mut() else { break };
            match e {
                // the click on "Update ready to install. Click to restart!": `restartToApplyUpdate`
                NotificationEvent::Activated(id) if Some(id) == ui.ready => {
                    st.restart = true;
                    st.quit_wanted = true;
                }
                NotificationEvent::Activated(id) if Some(id) == ui.mute_warning => {
                    ui.panel.hide_panel();
                    crate::lazer_volume::restore_volume();
                }
                // the click on a screenshot's toast: the file in the file explorer
                NotificationEvent::Activated(id) => {
                    if let Some(at) = ui.links.iter().position(|(i, _)| *i == id) {
                        let (_, link) = ui.links.remove(at);
                        crate::startup_tips::open_settings_page(link);
                    }
                    if let Some(at) = ui.files.iter().position(|(i, _)| *i == id) {
                        let (_, file) = ui.files.remove(at);
                        crate::screenshot::present_file(&file);
                    }
                    if let Some(at) = ui.replays.iter().position(|(i, _)| *i == id) {
                        let (_, file) = ui.replays.remove(at);
                        st.replay_clicks.push(file);
                    }
                }
                // the close button of the download: `FailDownload`, the worker stops
                NotificationEvent::CancelRequested(id) => {
                    if Some(id) == ui.downloading {
                        ui.downloading = None;
                        if let Some(u) = &st.updater {
                            u.cancel();
                        }
                        let t = ui.panel.now();
                        ui.panel.overlay.close(&mut ui.panel.tree, id, t);
                    } else if Some(id) == ui.checking {
                        ui.checking = None;
                        if let Some(u) = &st.updater {
                            u.cancel();
                        }
                        let t = ui.panel.now();
                        ui.panel.overlay.close(&mut ui.panel.tree, id, t);
                    }
                }
                NotificationEvent::Closed(id) => {
                    ui.files.retain(|(i, _)| *i != id);
                    ui.replays.retain(|(i, _)| *i != id);
                    ui.links.retain(|(i, _)| *i != id);
                    if Some(id) == ui.ready {
                        ui.ready = None;
                    }
                }
            }
        }
        std::mem::take(&mut st.quit_wanted)
    })
}

/// Draws the notifications over `scene` (after the toolbar). A frame costs nothing while none was ever posted.
pub fn paint(scene: &mut Scene, window: (u32, u32)) {
    with(|st| {
        if let Some(ui) = st.ui.as_mut() {
            ui.panel.paint(
                scene,
                window,
                |p, t| p.overlay.is_empty() && p.inputs.is_empty() && !p.overlay.is_visible() && t >= p.panel_until,
                // the tray sits below the toolbar (lazer: the overlays start under it)
                |p, y| p.tree.set_y(p.overlay.root, y),
                |p, t| p.overlay.update(&mut p.tree, &mut p.input, t),
            );
        }
    });
}

// lazer: NotificationOverlay.cs NotificationOverlay.ReceivePositionalInputAt
pub(crate) fn tray_contains(screen: Vec2) -> bool {
    with(|st| st.ui.as_ref().is_some_and(|ui| ui.panel.overlay.tray_contains(&ui.panel.tree, screen)))
}

/// The window's events: hover follows every pointer move; a press or release over a notification is used up. Returns true when it is.
pub fn route(event: &WindowEvent) -> bool {
    let pointer = crate::hub::pointer();
    with(|st| {
        let Some(ui) = st.ui.as_mut() else { return false };
        if ui.panel.overlay.is_empty() {
            return false;
        }
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                ui.panel.inputs.push(Input::MouseMove(v2(position.x as f32, position.y as f32)));
                false
            }
            // framework: `CursorInWindow` false clears hover, so a toast the cursor left the window from dismisses on time
            // (`NotificationOverlayToastTray.scheduleDismissal` waits while one is hovered)
            WindowEvent::CursorLeft { .. } => {
                ui.panel.inputs.push(Input::CursorLeft);
                false
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let Some(b) = crate::input_modes::ui_button(*button) else { return false };
                let down = *state == ElementState::Pressed;
                let over = ui.panel.overlay.contains(&ui.panel.tree, v2(pointer[0], pointer[1]));
                // a release is always passed on (a press that began on a toast ends on it); only presses over a toast are used up
                if down && !over {
                    return false;
                }
                ui.panel.inputs.push(Input::MouseButton(b, down));
                over
            }
            _ => false,
        }
    })
}

/// A play that is running turns the overlays off (`Player`: `OverlayActivationMode = Disabled` while `LocalUserPlayingState.Playing`; a
/// pause, a fail and the results turn them on again). A shown panel hides (`OsuFocusedOverlayContainer.LoadComplete`).
pub fn set_activation_disabled(disabled: bool) {
    with(|st| panel_host::set_activation_disabled(&mut st.activation_disabled, &mut st.ui, disabled, |ui| ui.panel.hide_panel()));
}

/// Whether the panel is shown (it takes the pointer and the keys while it is).
pub fn panel_visible() -> bool {
    with(|st| st.ui.as_ref().is_some_and(|u| u.panel.overlay.is_visible()))
}

/// How far the panel's content is scrolled, in pixels (for the tests).
pub fn panel_scroll() -> f32 {
    with(|st| st.ui.as_ref().map_or(0.0, |u| u.panel.overlay.scroll_offset()))
}

/// How many notifications are unread (`NotificationOverlay.UnreadCount`, the toolbar button's count).
pub fn unread_count() -> usize {
    with(|st| st.ui.as_ref().map_or(0, |u| u.panel.overlay.unread_count()))
}

/// The panel's reaction to `ev`. Returns true when it is used up. While the panel shows, lazer's overlay blocks the keys and the whole
/// screen's mouse (`BlockNonPositionalInput`, `BlockPositionalInput`, `BlockScreenWideMouse`); the toolbar is above it and is asked first.
/// (The shared reaction is `panel_host::panel_input`; the gating here is this panel's own: refused while a play runs, and queued
/// pointer input only while no toasts are up, since the toasts' own route feeds those.)
pub fn panel_input(ev: PanelEvent) -> bool {
    with(|st| {
        let size = st.size;
        // lazer: `PopIn` is refused while the activation is disabled, but the key itself is the overlay's
        if ev == PanelEvent::Toggle && st.activation_disabled {
            return true;
        }
        if !st.ui.as_ref().is_some_and(|u| u.panel.overlay.is_visible()) && ev != PanelEvent::Toggle {
            return false;
        }
        let Some(ui) = st.ensure_ui(size) else { return false };
        let live_inputs = ui.panel.overlay.is_empty();
        panel_host::panel_input(&mut ui.panel, ev, live_inputs, false).0
    })
}

/// The window's events for the panel (see `panel_input`); Ctrl+N toggles it. Call after the toolbar and before the screens.
pub fn route_panel(event: &WindowEvent, mods: winit::keyboard::ModifiersState) -> bool {
    use winit::keyboard::KeyCode;
    panel_host::route_panel(event, mods, panel_visible(), false, false, |code, mods| match code {
        // lazer: `GlobalAction.ToggleNotifications` is Ctrl+N
        KeyCode::KeyN if mods.control_key() && !mods.alt_key() && !mods.shift_key() => Some(PanelEvent::Toggle),
        KeyCode::Escape => Some(PanelEvent::Back),
        KeyCode::Enter | KeyCode::NumpadEnter => Some(PanelEvent::Select),
        _ => None,
    }, panel_input)
}

/// The inputs waiting for the notifications' next update (tests read what a route fed the tree).
#[cfg(test)]
pub fn test_pending_inputs() -> Vec<Input> {
    with(|st| st.ui.as_ref().map(|ui| ui.panel.inputs.clone()).unwrap_or_default())
}

/// The pop-in and pop-out sounds, from the frame that reads audio.
pub fn play_samples(engine: &osu_audio::AudioEngine) {
    with(|st| {
        if let Some(ui) = st.ui.as_mut() {
            for name in ui.panel.overlay.take_samples() {
                ui.bank.play(engine, &HostSample { name: name.to_string(), frequency: 1.0, volume: 1.0, balance: 0.0 });
            }
        }
    });
}

/// The window is gone and the game is about to end (a normal quit, or the click on the ready notification): puts a downloaded update in
/// place, as lazer does on exit. A click restarts into the new version; a normal quit only updates. A download that is still going is
/// stopped (its half file is deleted by the worker). Never prompts and never raises an error: a failure is logged and the old version stays.
pub fn finish() {
    let (ready, restart) = with(|st| {
        if let Some(u) = &st.updater {
            if u.busy() {
                u.cancel();
            }
            (u.ready(), st.restart)
        } else {
            (None, false)
        }
    });
    let Some(ready) = ready else { return };
    apply(&ready, restart, exe_path().as_deref());
}

/// Applies `ready`. `exe` is the running exe (for a portable copy: the file to swap, and what to start again).
/// Returns false when it refused because the file no longer matches its download digest.
pub fn apply(ready: &Ready, restart: bool, exe: Option<&std::path::Path>) -> bool {
    if ready.kind == InstallKind::Installed && cfg!(not(windows)) {
        // The Inno Setup installer is Windows-only. A Linux copy is always portable (it downloads the Linux zip,
        // see `InstallKind::asset_name_on`), so an Installed ready here would run a Windows setup over this
        // binary. Refuse loudly (after the digest check, so a tampered download is still refused as one)
        // and keep the running version.
        let _ = (restart, exe);
        if open_checked(ready).is_some() {
            crate::diag_warn!("update: cannot install {} here: the setup installer only runs on Windows", ready.version);
        }
        return false;
    }
    crate::say!("update: applying {} ({}){}", ready.version, ready.file.display(), if restart { ", restarting" } else { "" });
    match ready.kind {
        InstallKind::Installed => {
            // The setup starts by path, so the hashed handle stays open (others may not write, rename or delete the file)
            // until the setup has been started.
            let Some(_held) = open_checked(ready) else { return false };
            if let Err(e) = osu_update::install::run_installer(&ready.file, restart) {
                crate::diag_warn!("update: the installer did not start: {e}");
            }
        }
        InstallKind::Portable => {
            let Some(exe) = exe else { return true };
            // One locked handle: the zip that was hashed is the zip that is unpacked, and nobody can change it in between.
            let Some(file) = open_checked(ready) else { return false };
            // Swap the complete signed app bundle on macOS and the portable executable elsewhere.
            let swapped = osu_update::install::swap_portable_file(file, exe);
            match swapped {
                Ok(()) => {
                    if restart && let Err(e) = osu_update::install::relaunch(exe) {
                        crate::diag_warn!("update: could not start the new version: {e}");
                    }
                }
                Err(e) => crate::diag_warn!("update: the swap failed, the old version stays: {e}"),
            }
        }
    }
    true
}

/// Opens the download locked against writes, hashes it through that handle and rewinds it; None (logged) when it cannot be
/// opened or no longer matches its digest.
fn open_checked(ready: &Ready) -> Option<std::fs::File> {
    let mut file = match osu_update::updater::open_locked(&ready.file) {
        Ok(f) => f,
        Err(e) => {
            crate::diag_warn!("update: cannot open {}: {e}", ready.file.display());
            return None;
        }
    };
    let got = osu_update::updater::hash_reader(&mut file).and_then(|h| std::io::Seek::rewind(&mut file).map(|()| h));
    let checked = match got {
        Ok(h) => ready.check(h),
        Err(e) => Err(e.into()),
    };
    verified(ready, checked).then_some(file)
}

/// Logs a failed digest check; true when the file may be used.
fn verified(ready: &Ready, r: Result<(), osu_update::updater::UpdateError>) -> bool {
    match r {
        Ok(()) => true,
        Err(e) => {
            crate::diag_warn!("update: refusing to apply {}: {e}", ready.file.display());
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osu_update::http::HttpError;
    use std::io::Write;
    use std::time::Instant;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn loader_warning_uses_the_combined_volume_and_overlay_mute() {
        assert!(!needs_mute_warning(0.6, 0.6, false));
        assert!(needs_mute_warning(1.0, 1.0, true));
        assert!(needs_mute_warning(1.0, 0.0, false));
        assert!(needs_mute_warning(0.0, 1.0, false));
        assert!(needs_mute_warning(0.1, 0.1, false));
        assert!(!needs_mute_warning(0.1, 0.101, false));
    }

    fn dl(received: u64, total: u64) -> Status {
        Status::Downloading { version: Version::parse("2026.1208.0-beta").unwrap(), received, total: Some(total) }
    }

    fn ready() -> Status {
        Status::Ready(Ready { version: Version::parse("2026.1208.0-beta").unwrap(), file: "x".into(), kind: InstallKind::Installed, sha256: String::new() })
    }

    #[test]
    fn apply_refuses_a_file_changed_after_the_download() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("setup.exe");
        std::fs::write(&file, b"the real installer").unwrap();
        let sha256 = osu_update::updater::hash_file(&file).unwrap();
        let ready = Ready { version: Version::parse("2026.1208.0-beta").unwrap(), file: file.clone(), kind: InstallKind::Portable, sha256 };
        assert!(ready.verify().is_ok());
        std::fs::write(&file, b"tampered").unwrap();
        let exe = dir.path().join("osu-rs.exe");
        assert!(!apply(&ready, false, Some(&exe)), "a tampered file is refused");
        assert!(!exe.exists(), "and nothing was swapped");
    }

    #[test]
    fn a_background_check_shows_the_download_then_the_ready_notification() {
        let mut f = Flow::new(false, "2026.1206.1-beta");
        assert_eq!(f.begin(), vec![]);
        assert_eq!(f.observe(&Status::Checking), vec![]);
        assert_eq!(f.observe(&dl(0, 1000)), vec![Cmd::PostDownloading, Cmd::Progress(0.0)]);
        assert_eq!(f.observe(&dl(5, 1000)), vec![], "less than a percent: nothing");
        assert_eq!(f.observe(&dl(500, 1000)), vec![Cmd::Progress(0.5)]);
        assert_eq!(f.observe(&ready()), vec![Cmd::Progress(1.0), Cmd::CompleteDownloading, Cmd::PostReady]);
        assert_eq!(f.observe(&ready()), vec![], "one ready notification");
    }

    #[test]
    fn a_background_check_that_finds_nothing_or_fails_says_nothing() {
        let mut f = Flow::new(false, "v");
        assert_eq!(f.observe(&Status::UpToDate), vec![]);
        let mut f = Flow::new(false, "v");
        assert_eq!(f.observe(&Status::Failed), vec![]);
        // a download that fails after it began closes its notification, quietly
        let mut f = Flow::new(false, "v");
        f.observe(&dl(1, 100));
        assert_eq!(f.observe(&Status::Failed), vec![Cmd::FailDownloading]);
    }

    #[test]
    fn the_button_checks_with_a_notification_and_says_what_it_found() {
        let mut f = Flow::new(true, "2026.1206.1-beta");
        assert_eq!(f.begin(), vec![Cmd::PostChecking]);
        assert_eq!(f.observe(&Status::UpToDate), vec![Cmd::CloseChecking, Cmd::PostLatest("2026.1206.1-beta".into())]);
        let mut f = Flow::new(true, "v");
        f.begin();
        assert_eq!(f.observe(&Status::Failed), vec![Cmd::CloseChecking], "a failed check is quiet, as lazer's");
        let mut f = Flow::new(true, "v");
        f.begin();
        assert_eq!(f.observe(&dl(0, 10))[0], Cmd::CloseChecking, "the check is over when the download starts");
    }

    struct CountingWeb(AtomicUsize);

    impl Http for CountingWeb {
        fn get_text(&self, _: &str, _: u64) -> Result<String, HttpError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(HttpError::Status(404))
        }
        fn download(&self, _: &str, _: &mut dyn Write, _: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<(), HttpError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(HttpError::Status(404))
        }
    }

    #[test]
    fn a_local_build_and_the_setting_off_make_no_request() {
        let web = Arc::new(CountingWeb(AtomicUsize::new(0)));
        let v = Version::parse("2026.1206.1-beta");
        assert!(start_updater(None, true, web.clone(), InstallKind::Installed, Stream::Beta).is_none(), "a dev build never checks");
        assert!(start_updater(v.clone(), false, web.clone(), InstallKind::Installed, Stream::Beta).is_none(), "the setting is off");
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert_eq!(web.0.load(Ordering::SeqCst), 0);
        // on: the worker asks once, gets a 404 (a private repository) and reports a quiet failure
        let u = start_updater(v, true, web.clone(), InstallKind::Installed, Stream::Beta).expect("started");
        let t = Instant::now();
        while u.busy() && t.elapsed().as_secs() < 10 {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(u.status(), Status::Failed);
        assert_eq!(web.0.load(Ordering::SeqCst), 1);
    }
}
