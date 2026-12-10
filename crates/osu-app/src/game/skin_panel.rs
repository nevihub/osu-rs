//! The game's side of "Browse skins": opens the browser window (or the system browser), and hands the skins it finished downloading
//! to the import. The rules are in [`crate::skin_browser`].

use super::Game;
use crate::settings;
use crate::skin_browser as sb;
use winit::window::Fullscreen;

#[derive(Default)]
pub struct State {
    #[cfg(windows)]
    panel: Option<sb::webview::Panel>,
    /// A failure that happened during a play: said when the menu is back.
    owed: Option<String>,
    /// The exclusive fullscreen the window left so the browser window could show above it; put back when it closes.
    #[cfg(windows)]
    left_exclusive: Option<Fullscreen>,
    /// Watches the Downloads folder while the system browser is in use (see [`sb::watch`]).
    watcher: Option<sb::watch::Watcher>,
}

impl Game<'_, '_> {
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
            let local = crate::paths::local_base();
            match sb::downloads_dir(local.as_deref()) {
                _ if open || crate::dropped::busy() => self.say("Close the skin browser and wait for imports first".into()),
                Some(dir) => sb::clear_in_background(dir),
                None => self.say("Cannot clear: no local app-data folder is set".into()),
            }
        }
        if let Some(line) = sb::take_cleared() {
            self.say(line);
        }
        if let Some(w) = &self.skin_panel.watcher {
            let running = w.is_running();
            for f in w.take_ready() {
                crate::dropped::drop_file(f, &self.args);
            }
            if !running {
                self.skin_panel.watcher = None;
            }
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
                    sb::Fallback::SystemBrowser => self.system_browser(&format!("{why}: the skin site opened in your browser.")),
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
        let name = |f: &std::path::Path| f.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let Some(panel) = &self.skin_panel.panel else { return };
        let crate::skin_browser::webview::Downloads { started, interrupted, completed } = panel.take_downloads();
        // The browser's own download list is hidden, so the game says what it does with each file.
        for f in started {
            self.say(format!("Downloading {}", name(&f)));
        }
        for f in interrupted {
            self.say(format!("Download of {} did not finish", name(&f)));
        }
        let mut imported = false;
        for f in completed {
            if crate::dropped::kind_of(&f) == crate::dropped::Kind::Other {
                self.say(format!("Downloaded {}: only .osk and .osz files are imported", name(&f)));
            } else {
                self.say(format!("Downloaded {}: importing", name(&f)));
                crate::dropped::drop_file(f, &self.args);
                imported = true;
            }
        }
        // A skin or map came in and nothing else is downloading: the browser closes, so the game (and its "Imported" line)
        // is in view again. "Browse skins" opens it where it was.
        if imported && self.skin_panel.panel.as_ref().is_some_and(|p| !p.downloading()) {
            self.close_skin_browser();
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

    /// Opens the skin site in the system browser and watches Downloads, so the finished file is imported without the player opening
    /// it (its owner may be osu! stable). `said`: the first half of the line (why the browser opened).
    fn system_browser(&mut self, said: &str) {
        // Watching starts first, so its look at the folder is before any download the browser can make.
        if let Some(w) = &self.skin_panel.watcher
            && w.is_running()
        {
            w.extend();
        } else {
            self.skin_panel.watcher = sb::watch::downloads_folder().and_then(sb::watch::Watcher::start);
        }
        let watching = self.skin_panel.watcher.is_some();
        let line = sb::open_in_browser(sb::SKINS_URL).map_or_else(|e| e, |()| format!("{said} {}", sb::after_browser(watching)));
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
        #[cfg(windows)]
        let mut exclusive = w.as_ref().is_some_and(|w| matches!(w.fullscreen(), Some(Fullscreen::Exclusive(_))));
        #[cfg(not(windows))]
        let exclusive = w.as_ref().is_some_and(|w| matches!(w.fullscreen(), Some(Fullscreen::Exclusive(_))));
        // Exclusive fullscreen hides every other window: the game goes borderless while the browser window is open, and back
        // to exclusive when it closes, instead of sending the player to the system browser unasked.
        #[cfg(windows)]
        if exclusive && settings::current().skin_browser && sb::runtime_installed() && let Some(w) = &w {
            self.skin_panel.left_exclusive = w.fullscreen();
            w.set_fullscreen(Some(Fullscreen::Borderless(None)));
            exclusive = false;
        }
        if let Some(said) = sb::system_reason(settings::current().skin_browser && cfg!(windows), sb::runtime_installed, exclusive) {
            self.system_browser(said);
        } else {
        #[cfg(windows)]
        {
            let local = crate::paths::local_base();
            let (Some(w), Some(profile), Some(downloads)) = (w, sb::user_data_dir(local.as_deref()), sb::downloads_dir(local.as_deref())) else {
                return self.system_browser("The skin site opened in your browser.");
            };
            let Some(hwnd) = crate::rawinput::window_id(&w) else {
                if let Some(fs) = self.skin_panel.left_exclusive.take() {
                    w.set_fullscreen(Some(fs));
                }
                return self.system_browser("The skin site opened in your browser.");
            };
            let monitor = w.current_monitor().map_or((0, 0, 1920, 1080), |m| (m.position().x, m.position().y, m.size().width, m.size().height));
            match sb::webview::Panel::open(hwnd, sb::centred(monitor, sb::window_size(monitor.2, monitor.3)), &profile, &downloads, sb::SKINS_URL) {
                Ok(panel) => self.skin_panel.panel = Some(panel),
                Err(e) => {
                    crate::diag_warn!("skin browser: {e}");
                    if let Some(fs) = self.skin_panel.left_exclusive.take() {
                        w.set_fullscreen(Some(fs));
                    }
                    self.system_browser("The in-game browser did not start: the skin site opened in your browser.");
                }
            }
        }
        }
    }
}
