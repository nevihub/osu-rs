//! "Browse skins" (an osu-rs extra, settings > Skin): the skin site opens in a WebView2 window of its own, owned by the game
//! window (so it stays above it) while the game keeps running. Downloads land in `%LOCALAPPDATA%\osu-rs\downloads`; when the
//! browser says a download completed, the game queues that file for the normal import ([`crate::dropped`]: the same path as a
//! dropped file). Imported downloads stay in the downloads folder; the game never deletes them.
//!
//! This file holds the pure rules (tested in `tests/it/skin_browser.rs`); the window is [`webview`] (Windows only), the game's
//! side is `game/skin_panel.rs`. Without WebView2, off Windows, with the setting off, or under exclusive fullscreen (which hides
//! other windows) the system browser opens instead, and [`watch`] imports the new `.osk` / `.osz` files that appear in the player's Downloads folder (the
//! `.osk` file association often belongs to another program, so the player is never asked to open the file).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(windows)]
pub mod webview;
pub mod watch;

/// The skin listing the button opens.
pub const SKINS_URL: &str = "https://skins.osuck.net/";
/// Pages stay on the skin site and its subdomains, its bot check, the file hosts skins are uploaded to, and the captcha frames
/// those hosts show before a download.
// shortcut: file hosts listed by hand from where skin pages link (MediaFire was refused on 2026-12-08); add a host when a real
// download from it is refused
const SITE_HOSTS: [&str; 20] = [
    "osuck.net",
    "challenges.cloudflare.com",
    "mediafire.com",
    "drive.google.com",
    "drive.usercontent.google.com",
    "docs.google.com",
    "mega.nz",
    "mega.io",
    "dropbox.com",
    "dropboxusercontent.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "onedrive.live.com",
    "1drv.ms",
    "sharepoint.com",
    "catbox.moe",
    "pixeldrain.com",
    "recaptcha.net",
    "hcaptcha.com",
];

static REQUEST: AtomicBool = AtomicBool::new(false);

/// The settings panel's "Browse skins" button was pressed; the window thread opens the window at its next event.
pub fn request() {
    REQUEST.store(true, Ordering::SeqCst);
}

/// True once per [`request`].
pub fn take_request() -> bool {
    REQUEST.swap(false, Ordering::SeqCst)
}

static CLEAR: AtomicBool = AtomicBool::new(false);
static CLEARED: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// The settings panel's "Clear downloaded skins" button was pressed.
pub fn request_clear() {
    CLEAR.store(true, Ordering::SeqCst);
}

/// True once per [`request_clear`].
pub fn take_clear_request() -> bool {
    CLEAR.swap(false, Ordering::SeqCst)
}

fn is_link(m: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    return std::os::windows::fs::MetadataExt::file_attributes(m) & 0x400 != 0; // FILE_ATTRIBUTE_REPARSE_POINT
    #[cfg(not(windows))]
    m.file_type().is_symlink()
}

/// Deletes the `.osk` / `.osz` files directly inside `dir` (no subfolders; links and junctions are skipped, never followed, and
/// `dir` or its parent being one refuses the whole clear: `None`). Files waiting in the import queue are kept. Returns how many
/// files went and how many bytes they held.
pub fn clear_downloads(dir: &Path) -> Option<(usize, u64)> {
    let plain = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| !is_link(&m));
    if !plain(dir) || !dir.parent().is_none_or(plain) {
        return None;
    }
    let (mut n, mut bytes) = (0, 0);
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
        if m.is_file() && !is_link(&m) && crate::dropped::kind_of(&p) != crate::dropped::Kind::Other && !crate::dropped::is_queued(&p) && std::fs::remove_file(&p).is_ok() {
            n += 1;
            bytes += m.len();
        }
    }
    Some((n, bytes))
}

/// The line after a clear: the count and the size freed.
pub fn cleared_line((n, bytes): (usize, u64)) -> String {
    format!("Cleared {n} downloaded skin{} ({:.0} MB)", if n == 1 { "" } else { "s" }, bytes as f64 / 1e6)
}

/// The line a finished background clear left, once.
pub fn take_cleared() -> Option<String> {
    CLEARED.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Clears `dir` on a thread of its own; the line is left for [`take_cleared`].
pub fn clear_in_background(dir: PathBuf) {
    let done = |line: String| *CLEARED.lock().unwrap_or_else(|e| e.into_inner()) = Some(line);
    if std::thread::Builder::new().name("skin-downloads-clear".into()).spawn(move || {
        let _io = crate::dropped::IO.lock().unwrap_or_else(|e| e.into_inner());
        done(clear_downloads(&dir).map_or_else(|| "Cannot clear: the downloads folder is a link".into(), cleared_line));
    }).is_err() {
        *CLEARED.lock().unwrap_or_else(|e| e.into_inner()) = Some("Cannot clear: no thread could be started".into());
    }
}

/// The host of an https (or `blob:https`) address, lower case; `None` for anything else, odd authorities included.
fn https_host(uri: &str) -> Option<String> {
    let u = uri.trim();
    let u = u.get(..5).filter(|b| b.eq_ignore_ascii_case("blob:")).map_or(u, |_| &u[5..]);
    let rest = u.get(8..).filter(|_| u.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://")))?;
    let auth = rest.split(['/', '?', '#']).next()?;
    let host = auth.strip_suffix(":443").unwrap_or(auth).to_ascii_lowercase();
    let ok = !host.is_empty() && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    ok.then_some(host)
}

/// Top-level pages and frames: https on the skin site, its bot check, the skin file hosts and their captchas only. Google's
/// captcha lives on www.google.com, which is allowed for its `/recaptcha/` path alone.
pub fn navigation_allowed(uri: &str) -> bool {
    let Some(h) = https_host(uri) else { return false };
    if h == "www.google.com" {
        let u = uri.trim();
        let path = u.get(8..).and_then(|r| r.find('/').map(|i| &r[i..])).unwrap_or("");
        return path.starts_with("/recaptcha/");
    }
    SITE_HOSTS.iter().any(|s| h == *s || h.strip_suffix(s).is_some_and(|p| p.ends_with('.')))
}

/// The browser window's size on a monitor `width` x `height`: most of the screen (85 % by 88 %), never under 1280 x 800
/// ([`centred`] still shrinks it to fit a smaller monitor).
pub fn window_size(width: u32, height: u32) -> (u32, u32) {
    ((width as u64 * 85 / 100).max(1280) as u32, (height as u64 * 88 / 100).max(800) as u32)
}

/// Why "Browse skins" opens the system browser instead of the window, or `None` when the window can open. `exclusive`: the game
/// is in exclusive fullscreen, which hides other windows. `runtime` (a registry probe) is asked only when the window is in use.
pub fn system_reason(in_game: bool, runtime: impl FnOnce() -> bool, exclusive: bool) -> Option<&'static str> {
    if !in_game {
        Some("Skin site opened in your browser.")
    } else if !runtime() {
        Some("WebView2 is not installed: the skin site opened in your browser.")
    } else if exclusive {
        Some("Exclusive fullscreen hides other windows: the skin site opened in your browser.")
    } else {
        None
    }
}

/// What a browser failure leads to: the system browser only for a real failure the player did not cause, on a screen the window
/// may be open over; a failure on another screen is said later; a window the player closed leaves nothing behind.
#[derive(Debug, PartialEq, Eq)]
pub enum Fallback {
    Nothing,
    SystemBrowser,
    SayLater,
}

pub fn fallback(failed: bool, window_open: bool, screen_ok: bool) -> Fallback {
    match (failed && window_open, screen_ok) {
        (false, _) => Fallback::Nothing,
        (true, true) => Fallback::SystemBrowser,
        (true, false) => Fallback::SayLater,
    }
}

/// The browser window (`want` wide and high, shrunk to fit) centred on the monitor `(x, y, width, height)`.
pub fn centred(monitor: (i32, i32, u32, u32), want: (u32, u32)) -> (i32, i32, u32, u32) {
    let (w, h) = (want.0.min(monitor.2), want.1.min(monitor.3));
    (monitor.0 + ((monitor.2 - w) / 2) as i32, monitor.1 + ((monitor.3 - h) / 2) as i32, w, h)
}

/// The browser window's title while a download runs: the file, MB received of the total (when the site sends one) and the speed.
pub fn progress_title(name: &str, received: i64, total: i64, seconds: f64) -> String {
    let mb = |b: i64| b.max(0) as f64 / 1e6;
    let speed = if seconds > 0.05 { mb(received) / seconds } else { 0.0 };
    if total > 0 {
        let pct = (received as f64 / total as f64 * 100.0).clamp(0.0, 100.0);
        format!("Browse skins - Downloading {name}: {pct:.0}% ({:.1} of {:.1} MB, {speed:.1} MB/s)", mb(received), mb(total))
    } else {
        format!("Browse skins - Downloading {name}: {:.1} MB ({speed:.1} MB/s)", mb(received))
    }
}

/// The browser profile (cookies, cache): next to the game's other caches, never in the settings folder.
pub fn user_data_dir(local_appdata: Option<&Path>) -> Option<PathBuf> {
    Some(local_appdata?.join("osu-rs").join("webview"))
}

/// Where the browser window saves downloads.
pub fn downloads_dir(local_appdata: Option<&Path>) -> Option<PathBuf> {
    Some(local_appdata?.join("osu-rs").join("downloads"))
}

/// Only the main menu and song select open the browser window (never the player loader, a play or the results).
pub fn open_on(screen: crate::screen_flow::Screen) -> bool {
    use crate::screen_flow::Screen;
    matches!(screen, Screen::MainMenu | Screen::SongSelect)
}

/// What follows the "opened in your browser" line: the game picks the download up by itself, or (no Downloads folder to watch)
/// the player drops the file on the game window.
pub fn after_browser(watching: bool) -> &'static str {
    if watching {
        "Downloaded .osk and .osz files are imported by the game itself."
    } else {
        "Drop the downloaded .osk file on the game window to import it."
    }
}

/// Opens `url` in the system browser.
pub fn open_in_browser(url: &str) -> Result<(), String> {
    let program = if cfg!(windows) {
        "explorer" // hands an address to the default browser
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program).arg(url).spawn().map(|_| ()).map_err(|e| format!("cannot open the browser: {e}"))
}

/// True when the WebView2 runtime is installed.
pub fn runtime_installed() -> bool {
    #[cfg(windows)]
    return webview::runtime_installed();
    #[cfg(not(windows))]
    false
}
