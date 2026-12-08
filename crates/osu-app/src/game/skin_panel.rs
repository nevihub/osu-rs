//! The game's side of "Browse skins": opens the browser window (or the system browser), and hands the skins it finished downloading
//! to the import. The rules are in [`crate::skin_browser`].

use super::Game;
use crate::settings;
use crate::skin_browser as sb;
use std::path::PathBuf;
use winit::window::Fullscreen;

const OSK: &str = "Open the downloaded .osk file to import it.";

#[derive(Default)]
pub struct State {
    #[cfg(windows)]
    panel: Option<sb::webview::Panel>,
    /// A failure that happened during a play: said when the menu is back.
    owed: Option<String>,
    /// The exclusive fullscreen the window left so the browser window could show above it; put back when it closes.
    #[cfg(windows)]
    left_exclusive: Option<Fullscreen>,
}

impl Game<'_, '_, '_> {
    /// Whether the menu is on a screen the window may be open over (not the loader, a play or the results).
    fn skin_screen_ok(&self) -> bool {
        self.play.is_none() && self.pending.is_none() && self.menu.as_ref().is_some_and(|m| sb::open_on(m.screens.screen()))
    }

    /// Runs on every loop wake-up: starts a requested window, keeps it sized, passes on finished downloads, notices it closing.
    pub(super) fn skin_panel_tick(&mut self) {
        if sb::take_request() {
            self.open_skin_browser();
        }
        if sb::take_clear_request() {
            #[cfg(windows)]
            let open = self.skin_panel.panel.is_some();
            #[cfg(not(windows))]
            let open = false;
            let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
            match sb::downloads_dir(local.as_deref()) {
                _ if open || crate::dropped::busy() => self.say("Close the skin browser and wait for imports first".into()),
                Some(dir) => sb::clear_in_background(dir),
                None => self.say("Cannot clear: LOCALAPPDATA is not set".into()),
            }
        }
        if let Some(line) = sb::take_cleared() {
            self.say(line);
        }
        let ok = self.skin_screen_ok();
        #[cfg(windows)]
        if ok {
            sb::webview::close_late_controllers();
        }
        if ok && let Some(why) = self.skin_panel.owed.take() {
            self.say(why);
        }
        #[cfg(windows)]
        if let Some(panel) = &self.skin_panel.panel {
            panel.resize();
            let failed = panel.failed();
            let was_open = panel.is_open(); // false: the player closed the window, which also fails a start still pending
            self.import_downloads();
            if failed.is_some() || !ok || !was_open {
                self.close_skin_browser();
            }
            if let Some(why) = failed {
                crate::diag_warn!("skin browser: {why}");
                match sb::fallback(true, was_open, ok) {
                    sb::Fallback::SystemBrowser => self.system_browser(&format!("{why}: the skin site opened in your browser. {OSK}")),
                    sb::Fallback::SayLater => self.skin_panel.owed = Some(format!("{why}: use \"Browse skins\" again")),
                    sb::Fallback::Nothing => {}
                }
            }
        }
    }

    /// Closes the window (nothing is waited for) after handing over what it finished downloading.
    pub(super) fn close_skin_browser(&mut self) {
        #[cfg(windows)]
        {
            self.import_downloads();
            self.skin_panel.panel = None;
            if let (Some(fs), Some(w)) = (self.skin_panel.left_exclusive.take(), self.window.as_ref()) {
                w.set_fullscreen(Some(fs));
            }
        }
    }

    /// Queues the downloads the browser completed for the import worker, like dropped files.
    #[cfg(windows)]
    fn import_downloads(&mut self) {
        for f in self.skin_panel.panel.iter().flat_map(|p| p.take_completed()) {
            if crate::dropped::kind_of(&f) != crate::dropped::Kind::Other {
                crate::dropped::drop_file(f, &self.args);
            }
        }
    }

    /// A line for the player: lazer's toast with the lazer look, the menu notice otherwise (the way the screenshot does).
    pub(super) fn say(&mut self, text: String) {
        let toast = settings::current().presentation == settings::Presentation::Lazer
            && self.window.as_ref().is_some_and(|w| {
                let s = w.inner_size();
                crate::updater::post_simple(&text, None, [s.width as f32, s.height as f32])
            });
        if toast {
            return;
        }
        if let Some(p) = self.play.as_mut() {
            p.notify(text);
        } else if let Some(menu) = self.menu.as_mut() {
            menu.screens.notice = Some(crate::notice::Notice::new(text));
        }
    }

    fn system_browser(&mut self, said: &str) {
        let line = sb::open_in_browser(sb::SKINS_URL).map_or_else(|e| e, |()| said.to_string());
        self.say(line);
    }

    fn open_skin_browser(&mut self) {
        #[cfg(windows)]
        if self.skin_panel.panel.is_some() {
            return; // already open
        }
        if !self.skin_screen_ok() {
            return self.say("The skin browser opens from the main menu or song select".into());
        }
        let w = self.window.clone();
        let mut exclusive = w.as_ref().is_some_and(|w| matches!(w.fullscreen(), Some(Fullscreen::Exclusive(_))));
        // Exclusive fullscreen hides every other window: the game goes borderless while the browser window is open, and back
        // to exclusive when it closes, instead of sending the player to the system browser unasked.
        #[cfg(windows)]
        if exclusive && settings::current().skin_browser && sb::runtime_installed() && let Some(w) = &w {
            self.skin_panel.left_exclusive = w.fullscreen();
            w.set_fullscreen(Some(Fullscreen::Borderless(None)));
            exclusive = false;
        }
        if let Some(said) = sb::system_reason(settings::current().skin_browser && cfg!(windows), sb::runtime_installed, exclusive) {
            return self.system_browser(said);
        }
        #[cfg(windows)]
        {
            let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
            let (Some(w), Some(profile), Some(downloads)) = (w, sb::user_data_dir(local.as_deref()), sb::downloads_dir(local.as_deref())) else {
                return self.system_browser(&format!("The skin site opened in your browser. {OSK}"));
            };
            let Some(hwnd) = crate::rawinput::window_id(&w) else {
                if let Some(fs) = self.skin_panel.left_exclusive.take() {
                    w.set_fullscreen(Some(fs));
                }
                return self.system_browser(&format!("The skin site opened in your browser. {OSK}"));
            };
            let monitor = w.current_monitor().map_or((0, 0, 1920, 1080), |m| (m.position().x, m.position().y, m.size().width, m.size().height));
            match sb::webview::Panel::open(hwnd, sb::centred(monitor, sb::window_size(monitor.2, monitor.3)), &profile, &downloads, sb::SKINS_URL) {
                Ok(panel) => self.skin_panel.panel = Some(panel),
                Err(e) => {
                    crate::diag_warn!("skin browser: {e}");
                    if let Some(fs) = self.skin_panel.left_exclusive.take() {
                        w.set_fullscreen(Some(fs));
                    }
                    self.system_browser(&format!("The in-game browser did not start: the skin site opened in your browser. {OSK}"));
                }
            }
        }
    }
}
