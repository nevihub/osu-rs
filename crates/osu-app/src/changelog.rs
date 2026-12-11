//! The osu-rs changelog panel, opened by the toolbar's changelog button: the releases from GitHub, fetched in the background
//! when the panel opens (the same request, TLS setup and user agent as the update checker; no auth, as there), cached for the
//! session, and drawn by `osu_lazer::changelog` in its own tree above every screen, under the toolbar.
//!
//! The panel host (scaled tree, slide, outside-press latch, key and wheel routing) is shared with the notification panel:
//! `updater::panel_host`. This module is only what is changelog's own: the fetch and its session cache, and the gating
//! (toggling refused while a play runs; key releases always pass through so a held Ctrl is never stuck below the panel).
//!
//! lazer: osu.Game/Overlays/ChangelogOverlay.cs (`PopIn` fetches once, `OnPressed` Back hides)
//!
//! This is an osu-rs feature with no lazer oracle (lazer's changelog is online), so it is proven by the unit tests in
//! `tests/it/changelog_tests.rs` (included below by `#[path]`) and in `osu_lazer::changelog` / `osu_update`, with canned
//! releases JSON, never the network.

use crate::updater::panel_host::{self, Panel};
use osu_lazer::changelog::{ChangelogGlyphs, ChangelogOverlay, ChangelogRelease};
use osu_render::Scene;
use osu_update::{NotesStatus, ReleaseNote, ReleaseNotesFetch, RELEASES_URL};
use std::cell::RefCell;
use std::sync::Arc;
use winit::event::WindowEvent;

pub use crate::updater::PanelEvent;

/// Shown when the releases could not be loaded (offline is the usual reason). The detail stays in the log.
pub const TEXT_ERROR: &str = "Could not load releases. Check your connection and try again.";

/// A release plus its notes, as the panel shows them (`version` always, `name` when GitHub titled it).
pub fn releases_view(notes: &[ReleaseNote]) -> Vec<ChangelogRelease> {
    notes.iter().map(|n| ChangelogRelease { version: n.version.to_string(), name: n.name.clone(), date: n.date.clone(), body: n.body.clone() }).collect()
}

fn build_ui(size: [f32; 2]) -> Option<Panel<ChangelogOverlay>> {
    let (mut parts, assets) = Panel::<ChangelogOverlay>::start(size, "changelog unavailable")?;
    // the panel sits below the toolbar (its area is padded by the inset in `paint`)
    let area = parts.panel_area();
    let overlay = ChangelogOverlay::new(&mut parts.tree, area, ChangelogGlyphs::load(&assets));
    Some(Panel::finish(parts, area, overlay))
}

struct State {
    ui: Option<Panel<ChangelogOverlay>>,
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
    fn ensure_ui(&mut self, size: [f32; 2]) -> Option<&mut Panel<ChangelogOverlay>> {
        panel_host::ensure_ui(&mut self.ui, &mut self.ui_failed, || build_ui(size))
    }

    /// Puts the current display on the shown panel: the cached releases, or "loading" while there are none.
    fn show(&mut self) {
        let releases = self.cache.as_ref().map(|notes| releases_view(notes));
        if let Some(ui) = self.ui.as_mut()
            && ui.overlay.is_visible()
        {
            match &releases {
                Some(releases) => ui.overlay.set_releases(&mut ui.tree, releases),
                None => ui.overlay.set_loading(&mut ui.tree),
            }
        }
    }

    /// Takes a finished fetch into the cache (or drops it, failed); while the panel is shown the result goes straight up.
    /// Returns true when a fetch just failed (its error line is then already up, and no retry follows in this open).
    fn poll(&mut self) -> bool {
        let Some(fetch) = &self.fetch else { return false };
        match fetch.status() {
            NotesStatus::Loading => false,
            NotesStatus::Ready(notes) => {
                self.cache = Some(notes);
                self.fetch = None;
                self.show();
                false
            }
            NotesStatus::Failed(e) => {
                crate::diag_warn!("changelog: could not load releases: {e}");
                self.fetch = None;
                if let Some(ui) = self.ui.as_mut()
                    && ui.overlay.is_visible()
                {
                    ui.overlay.set_error(&mut ui.tree, TEXT_ERROR);
                }
                true
            }
        }
    }

    fn start_fetch(&mut self) {
        // the update checker's client: same TLS setup and `osu-rs/<version>` user agent (`updater::make_http`), and no auth
        let http: Arc<dyn osu_update::Http> = Arc::new(osu_update::UreqHttp::new(&osu_update::user_agent()));
        self.fetch = Some(ReleaseNotesFetch::start(http, RELEASES_URL.to_string()));
    }

    /// The panel has just opened: a just-failed fetch stays an error, cached releases show at once, a running fetch reads as
    /// "loading", and otherwise a new fetch starts in the background (the retry after an earlier failure).
    fn on_open(&mut self) {
        if self.poll() {
            return;
        }
        if self.cache.is_none() && self.fetch.is_none() {
            self.start_fetch();
        }
        self.show();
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
    with(|st| panel_host::set_activation_disabled(&mut st.activation_disabled, &mut st.ui, disabled, |ui| ui.hide_panel()));
}

/// The panel's reaction to `ev`. Returns true when it is used up. While the panel shows it blocks the keys and the mouse
/// below the toolbar (the toolbar is above it and is asked first, so its changelog button still toggles the panel). Opening
/// runs the fetch display above; the shared reaction (including the slide deadline) is `panel_host::panel_input`.
pub fn panel_input(ev: PanelEvent) -> bool {
    with(|st| {
        let size = st.size;
        if ev == PanelEvent::Toggle && st.activation_disabled {
            return true;
        }
        if !st.ui.as_ref().is_some_and(|u| u.overlay.is_visible()) && ev != PanelEvent::Toggle {
            return false;
        }
        let Some(ui) = st.ensure_ui(size) else { return false };
        let (handled, opened) = panel_host::panel_input(ui, ev, true, true);
        if opened {
            st.on_open();
        }
        handled
    })
}

/// The window's events for the panel (see `panel_input`). Call after the toolbar and the notification panel, before the screens.
pub fn route_panel(event: &WindowEvent, mods: winit::keyboard::ModifiersState) -> bool {
    use winit::keyboard::KeyCode;
    panel_host::route_panel(event, mods, is_open(), true, true, |code, _mods| match code {
        KeyCode::Escape => Some(PanelEvent::Back),
        KeyCode::Enter | KeyCode::NumpadEnter => Some(PanelEvent::Select),
        // `BlockNonPositionalInput`: no other key reaches the screen below while shown
        _ => None,
    }, panel_input)
}

/// Draws the panel over `scene` (after the toolbar, before the update toasts, which sit on top). A frame costs nothing while
/// none was ever opened; a finished fetch is taken into the cache even while the panel is closed.
pub fn paint(scene: &mut Scene, window: (u32, u32)) {
    with(|st| {
        st.size = [window.0 as f32, window.1 as f32];
        st.poll();
        if let Some(ui) = st.ui.as_mut() {
            ui.paint(scene, window, |p, t| !p.overlay.is_visible() && p.inputs.is_empty() && t >= p.panel_until, |_, _| {}, |_, _| {});
        }
    })
}

#[cfg(test)]
#[path = "../tests/it/changelog_tests.rs"]
mod tests;
