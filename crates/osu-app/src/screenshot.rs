//! F12 (stable's `keyScreenshot`, lazer's `GlobalAction.TakeScreenshot`): saves the frame on screen.
//!
//! The lazer presentation saves as `ScreenshotManager` does: `%APPDATA%\osu-rs\screenshots\osu_yyyy-MM-dd_HH-mm-ss[-n].jpg` (osu-rs's own
//! data folder, lazer's `screenshots` sub folder and file names), JPEG at quality 92 or PNG as the setting says, and the notification
//! text `NotificationsStrings.ScreenshotSaved`. The stable presentation keeps stable's `%USERPROFILE%\Pictures\osu-rs\screenshot<NNN>.png`.
//!
//! In the lazer presentation F12 also does what `ScreenshotManager.OnPressed` does: the shutter sample plays at the key ([`play_samples`]),
//! the menu cursor follows the capture setting (`cursorVisibility`, [`cursor_visible`]; lazer waits 3 frames, here the capture is of the frame
//! built after the key), and the toast `NotificationsStrings.ScreenshotSaved` is posted with an `Activated` that shows the file in the
//! file explorer (`Storage.PresentFileExternally`, [`present_file`]).
//!
//! The copy runs on the GPU inside the frame after the key (`Renderer::request_capture`); the window thread only
//! queues it. A worker thread waits for the GPU, encodes the image and writes it, then leaves a message for the notice.

use osu_render::Renderer;
use std::cell::Cell;
use std::io::{BufWriter, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Snapshot the format at F12. A settings change while the GPU copy finishes
/// must not change either the format or the destination of the pending shot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shot {
    Stable,
    Jpg,
    Png,
}

thread_local! {
    // Request, draw and capture all run on the event thread. Only the saved
    // messages and shutter cross thread boundaries.
    static WANTED: Cell<Option<(Shot, Option<Instant>)>> = const { Cell::new(None) };
}
static MESSAGES: Mutex<Vec<Message>> = Mutex::new(Vec::new());
static SHUTTER: AtomicBool = AtomicBool::new(false);
/// lazer waits at most 1 s for the frames of a shot (`framesWaitedEvent.Wait(1000)`); a shot that never comes must not keep the cursor hidden.
const CURSOR_HIDE_LIMIT: Duration = Duration::from_secs(1);

/// What a finished shot reports: the toast's text, and the file the toast's click shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub text: String,
    /// The saved file (lazer's `Activated` shows it); `None` for an error.
    pub file: Option<PathBuf>,
}

/// The key was pressed: the next frame is saved.
pub fn request() {
    request_with_settings(&crate::settings::current());
}

// lazer: ScreenshotManager.cs ScreenshotManager.TakeScreenshotAsync
pub fn request_with_settings(settings: &crate::settings::Settings) {
    let (shot, hide) = if settings.presentation == crate::settings::Presentation::Lazer {
        SHUTTER.store(true, Ordering::Relaxed);
        (if settings.screenshot_png { Shot::Png } else { Shot::Jpg }, !settings.screenshot_cursor)
    } else {
        (Shot::Stable, false)
    };
    WANTED.set(Some((shot, hide.then(Instant::now))));
}

/// Whether the menu cursor is drawn (lazer: `ScreenshotManager.CursorVisibility`, which `MenuCursorContainer.IsPresent` follows).
pub fn cursor_visible() -> bool {
    WANTED.get().and_then(|(_, start)| start).is_none_or(|t| t.elapsed() > CURSOR_HIDE_LIMIT)
}

/// The shutter sample, once per press, from the frame that reads audio.
pub fn play_samples(engine: &osu_audio::AudioEngine) {
    if !SHUTTER.swap(false, Ordering::Relaxed) {
        return;
    }
    thread_local! {
        static BANK: std::cell::RefCell<Option<crate::lazer_select::SampleBank>> = const { std::cell::RefCell::new(None) };
    }
    BANK.with(|b| {
        let mut b = b.borrow_mut();
        let bank = b.get_or_insert_with(|| crate::lazer_select::SampleBank::new(crate::skin::asset_dir()));
        bank.play(engine, &osu_lazer::song_select::host::HostSample { name: "UI/shutter".to_string(), frequency: 1.0, volume: 1.0, balance: 0.0 });
    });
}

/// lazer: `Storage.PresentFileExternally`: the file explorer opens on the file's folder with the file selected.
pub fn present_file(file: &Path) {
    let (program, args) = explorer_command(file);
    if let Err(e) = std::process::Command::new(program).args(args).spawn() {
        crate::diag_warn!("osu-app: could not open the file explorer: {e}");
    }
}

/// The program and arguments that show `file` in the platform's file explorer (a separate `/select,` argument, as explorer wants it).
fn explorer_command(file: &Path) -> (&'static str, Vec<std::ffi::OsString>) {
    if cfg!(windows) {
        ("explorer.exe", vec!["/select,".into(), file.as_os_str().to_owned()])
    } else if cfg!(target_os = "macos") {
        ("open", vec!["-R".into(), file.as_os_str().to_owned()])
    } else {
        ("xdg-open", vec![file.parent().unwrap_or(file).as_os_str().to_owned()])
    }
}

/// The frame has been copied or abandoned. Restore the cursor and consume the request once.
pub fn take_wanted() -> Option<Shot> {
    WANTED.take().map(|(shot, _)| shot)
}

/// Reports a visible failure through the same toast or notice as a completed screenshot.
pub fn report_unsupported() {
    take_wanted();
    let hint = if cfg!(windows) { " Try the DX12 backend (in Options > Graphics or --backend dx12)." } else { "" };
    say(format!("Screenshot failed: this display cannot be copied from.{hint}"), None);
}

/// Call right before drawing a frame.
pub fn before_frame(r: &mut Renderer) {
    if WANTED.get().is_some() && !r.request_capture() {
        report_unsupported();
    }
}

/// Hand the finished GPU copy to a worker. Never leave the cursor hidden after a failed frame.
pub fn after_frame(r: &mut Renderer) {
    let Some(shot) = take_wanted() else { return };
    let Some(cap) = r.take_capture() else {
        say("Screenshot failed: the frame could not be captured.".into(), None);
        return;
    };
    let spawned = std::thread::Builder::new().name("screenshot".into()).spawn(move || {
        let save = |img| {
            let dir = if shot == Shot::Stable { folder() } else { lazer_folder() }.ok_or("no screenshot folder")?;
            shot.save_in(&dir, &img, &stamp_now())
        };
        match cap.finish().map_err(|e| e.to_string()).and_then(save) {
            Ok(path) if shot != Shot::Stable => say(saved_text(&path.file_name().unwrap_or_default().to_string_lossy()), Some(path)),
            Ok(path) => say(format!("screenshot saved: {}", path.display()), None),
            Err(e) => say(format!("screenshot failed: {e}"), None),
        }
    });
    if spawned.is_err() {
        say("screenshot failed: could not start a thread".into(), None);
    }
}

/// A message to show (a saved file name or an error), if one is waiting.
pub fn take_message() -> Option<Message> {
    let mut m = MESSAGES.lock().ok()?;
    if m.is_empty() { None } else { Some(m.remove(0)) }
}

fn say(text: String, file: Option<PathBuf>) {
    crate::diag_warn!("osu-app: {text}");
    if let Ok(mut m) = MESSAGES.lock() {
        m.push(Message { text, file });
    }
}

/// The user's Pictures/osu-rs folder for the stable presentation.
pub fn folder() -> Option<PathBuf> {
    std::env::home_dir().map(|home| home.join("Pictures").join("osu-rs"))
}

/// Stable numbers its files one above the highest existing screenshot, with at least three digits.
fn stable_names(dir: &Path) -> std::io::Result<impl Iterator<Item = String>> {
    let top = std::fs::read_dir(dir)?.filter_map(|e| {
        e.ok()?.file_name().to_str()?.strip_prefix("screenshot")?.strip_suffix(".png")?.parse::<u64>().ok()
    }).max().unwrap_or(0);
    Ok((u128::from(top) + 1..).map(|i| format!("screenshot{i:03}.png")))
}

/// lazer: `NotificationsStrings.ScreenshotSaved`.
pub fn saved_text(filename: &str) -> String {
    format!("Screenshot saved! Click to view.\n{filename}")
}

/// lazer: `ScreenshotManager`'s `jpeg_quality`.
pub const JPEG_QUALITY: u8 = 92;

/// lazer: `storage.GetStorageForDirectory("screenshots")` in osu-rs's own data folder (next to its settings file).
pub fn lazer_folder() -> Option<PathBuf> {
    Some(crate::settings::file_path()?.parent()?.join("screenshots"))
}

// lazer: ScreenshotManager.cs ScreenshotManager.getWritableStream uses DateTime.Now.
fn stamp_now() -> String {
    let t = crate::local_time::now();
    format!("{:04}-{:02}-{:02}_{:02}-{:02}-{:02}", t.year, t.month, t.day, t.hour, t.minute, t.second)
}

impl Shot {
    /// lazer: ScreenshotManager.cs ScreenshotManager.getWritableStream and TakeScreenshotAsync.
    /// Create the file exclusively so concurrent saves cannot overwrite each other.
    pub fn save_in(self, dir: &Path, img: &image::RgbaImage, stamp: &str) -> Result<PathBuf, String> {
        let save = || {
            std::fs::create_dir_all(dir)?;
            let (path, file) = if self == Self::Stable {
                reserve(dir, stable_names(dir)?)?
            } else {
                let ext = if self == Self::Png { "png" } else { "jpg" };
                let first = format!("osu_{stamp}.{ext}");
                let rest = (1u64..).map(|i| format!("osu_{stamp}-{i}.{ext}"));
                reserve(dir, std::iter::once(first).chain(rest))?
            };
            let mut out = BufWriter::new(file);
            let encoded = if self == Self::Jpg {
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY).encode_image(img)
            } else {
                img.write_to(&mut out, image::ImageFormat::Png)
            };
            if let Err(e) = encoded.and_then(|()| Ok(out.flush()?)) {
                drop(out);
                let _ = std::fs::remove_file(&path);
                return Err(e);
            }
            Ok(path)
        };
        save().map_err(|e| format!("{}: {e}", dir.display()))
    }
}

fn reserve(dir: &Path, names: impl Iterator<Item = String>) -> std::io::Result<(PathBuf, std::fs::File)> {
    for name in names {
        let path = dir.join(name);
        match std::fs::File::create_new(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("no free screenshot name"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_explorer_shows_the_file_selected() {
        let file = Path::new("folder with spaces/osu shot.jpg");
        let (program, args) = explorer_command(file);
        let args: Vec<_> = args.iter().map(|s| s.to_str().unwrap()).collect();
        if cfg!(windows) {
            assert_eq!((program, args), ("explorer.exe", vec!["/select,", file.to_str().unwrap()]));
        } else if cfg!(target_os = "macos") {
            assert_eq!((program, args), ("open", vec!["-R", file.to_str().unwrap()]));
        } else {
            assert_eq!((program, args), ("xdg-open", vec!["folder with spaces"]));
        }
    }

    #[test]
    fn the_menu_cursor_follows_the_screenshot_setting() {
        use crate::settings::{Presentation, Settings};

        // This is the only test that queues a screenshot.
        let mut settings = Settings { presentation: Presentation::Lazer, ..Settings::default() };
        assert!(!settings.screenshot_cursor);
        for visible in [false, true] {
            settings.screenshot_cursor = visible;
            let saved = Settings::from_json(&settings.to_json(), &Settings::default());
            request_with_settings(&saved);
            assert!(SHUTTER.swap(false, Ordering::Relaxed));
            assert_eq!(cursor_visible(), visible);
            assert_eq!(take_wanted(), Some(Shot::Jpg));
            assert!(cursor_visible());
        }
        // a shot that never comes: the cursor returns after lazer's 1 s limit
        WANTED.set(Some((Shot::Jpg, Some(Instant::now() - Duration::from_millis(1500)))));
        assert!(cursor_visible());
        take_wanted();
    }

    #[test]
    fn an_uncopyable_display_reports_a_visible_failure() {
        // Drain anything earlier tests left, then the failure must arrive as a queued message for the toast/notice.
        while take_message().is_some() {}
        WANTED.set(Some((Shot::Png, Some(Instant::now()))));
        report_unsupported();
        assert!(take_wanted().is_none());
        let msg = take_message().expect("the failure is queued for the player, not only logged");
        assert!(msg.text.starts_with("Screenshot failed:"), "{}", msg.text);
        assert!(msg.text.contains("cannot be copied from"), "{}", msg.text);
        assert_eq!(msg.file, None);
        assert!(cursor_visible(), "the cursor is not left hidden by the failed shot");
    }
}
