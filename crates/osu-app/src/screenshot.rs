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
//! queues it. A worker thread waits for the GPU, encodes the PNG and writes it, then leaves a message for the notice.

use osu_render::Renderer;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

static WANTED: AtomicBool = AtomicBool::new(false);
static MESSAGES: Mutex<Vec<Message>> = Mutex::new(Vec::new());
/// The shutter sample is due (`shutter?.Play()`).
static SHUTTER: AtomicBool = AtomicBool::new(false);
/// When the menu cursor was hidden for a shot (`cursorVisibility.Value = false`).
static CURSOR_HIDDEN_SINCE: Mutex<Option<Instant>> = Mutex::new(None);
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

fn request_with_settings(settings: &crate::settings::Settings) {
    if settings.presentation == crate::settings::Presentation::Lazer {
        SHUTTER.store(true, Ordering::Relaxed);
        // lazer: ScreenshotManager.cs ScreenshotManager.TakeScreenshotAsync
        if !settings.screenshot_cursor
            && let Ok(mut hidden) = CURSOR_HIDDEN_SINCE.lock()
        {
            *hidden = Some(Instant::now());
        }
    }
    WANTED.store(true, Ordering::Relaxed);
}

/// Whether the menu cursor is drawn (lazer: `ScreenshotManager.CursorVisibility`, which `MenuCursorContainer.IsPresent` follows).
pub fn cursor_visible() -> bool {
    CURSOR_HIDDEN_SINCE.lock().map_or(true, |h| h.is_none_or(|t| t.elapsed() > CURSOR_HIDE_LIMIT))
}

/// The cursor is back: the shot was taken.
fn show_cursor() {
    if let Ok(mut h) = CURSOR_HIDDEN_SINCE.lock() {
        *h = None;
    }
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
    } else {
        ("xdg-open", vec![file.parent().unwrap_or(file).as_os_str().to_owned()])
    }
}

/// Consumes a pending screenshot request (`true` once after F12 was pressed).
pub fn take_wanted() -> bool {
    WANTED.swap(false, Ordering::Relaxed)
}

/// Reports that the current surface cannot be copied from, as a visible failure (the message queue reaches the
/// toast under Presentation=Lazer and the notice under Stable, see `game.rs`), not only the log line `say` writes.
pub fn report_unsupported() {
    show_cursor();
    say("Screenshot failed: this display cannot be copied from. Try the DX12 backend (in Options > Graphics or --backend dx12).".into(), None);
}

/// Call right before drawing a frame.
pub fn before_frame(r: &mut Renderer) {
    if take_wanted() && !r.request_capture() {
        report_unsupported();
    }
}

/// Hands a finished GPU capture to a worker thread to encode and save as PNG.
pub fn spawn_save(cap: osu_render::Capture) {
    // the frame is copied: the cursor may come back (lazer: after the file is written; the picture is already taken)
    show_cursor();
    let spawned = std::thread::Builder::new().name("screenshot".into()).spawn(move || {
        let lazer = crate::settings::current().presentation == crate::settings::Presentation::Lazer;
        match cap.finish().map_err(|e| e.to_string()).and_then(|img| if lazer { save_lazer(&img) } else { save(&img) }) {
            Ok(path) if lazer => say(saved_text(&path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()), Some(path)),
            Ok(path) => say(format!("screenshot saved: {}", path.display()), None),
            Err(e) => say(format!("screenshot failed: {e}"), None),
        }
    });
    if spawned.is_err() {
        say("screenshot failed: could not start a thread".into(), None);
    }
}

/// Call right after drawing a frame: hands a finished copy to a worker thread.
pub fn after_frame(r: &mut Renderer) {
    let Some(cap) = r.take_capture() else { return };
    spawn_save(cap);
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

/// `%USERPROFILE%\Pictures\osu-rs`.
pub fn folder() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join("Pictures").join("osu-rs"))
}

/// The next free name: one above the highest `screenshot<digits>.png` in `existing`, at least three digits (stable
/// numbers its files the same way).
pub fn next_name<'a>(existing: impl IntoIterator<Item = &'a str>) -> String {
    let top = existing
        .into_iter()
        .filter_map(|n| n.strip_prefix("screenshot")?.strip_suffix(".png")?.parse::<u32>().ok())
        .max()
        .unwrap_or(0);
    format!("screenshot{:03}.png", top + 1)
}

fn save(img: &image::RgbaImage) -> Result<PathBuf, String> {
    let dir = folder().ok_or("no user profile folder")?;
    save_in(&dir, img)
}

fn save_in(dir: &Path, img: &image::RgbaImage) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let names: Vec<String> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .collect();
    let path = dir.join(next_name(names.iter().map(String::as_str)));
    image::DynamicImage::ImageRgba8(img.clone())
        .to_rgb8()
        .save_with_format(&path, image::ImageFormat::Png)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// lazer: `NotificationsStrings.ScreenshotSaved`.
pub fn saved_text(filename: &str) -> String {
    format!("Screenshot saved! Click to view.\n{filename}")
}

/// lazer: `ScreenshotManager`'s `jpeg_quality`.
const JPEG_QUALITY: u8 = 92;

/// lazer: `storage.GetStorageForDirectory("screenshots")` in osu-rs's own data folder (next to its settings file).
pub fn lazer_folder() -> Option<PathBuf> {
    Some(crate::settings::file_path()?.parent()?.join("screenshots"))
}

/// lazer: `ScreenshotManager.getWritableStream`: `osu_{yyyy-MM-dd_HH-mm-ss}.{ext}`, then `-1`, `-2`, ... while the name exists.
// lazer: osu.Game/Graphics/ScreenshotManager.cs ScreenshotManager.getWritableStream
pub fn lazer_name(stamp: &str, ext: &str, exists: impl Fn(&str) -> bool) -> String {
    let plain = format!("osu_{stamp}.{ext}");
    if !exists(&plain) {
        return plain;
    }
    (1u64..).map(|i| format!("osu_{stamp}-{i}.{ext}")).find(|n| !exists(n)).expect("names run out")
}

fn stamp_now() -> String {
    #[cfg(windows)]
    {
        // SAFETY: GetLocalTime only reads the clock.
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        format!("{:04}-{:02}-{:02}_{:02}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
    }
    #[cfg(not(windows))]
    {
        "0000-00-00_00-00-00".to_string()
    }
}

fn save_lazer(img: &image::RgbaImage) -> Result<PathBuf, String> {
    let dir = lazer_folder().ok_or("no settings folder")?;
    save_lazer_in(&dir, img, crate::settings::current().screenshot_png, &stamp_now())
}

fn save_lazer_in(dir: &Path, img: &image::RgbaImage, png: bool, stamp: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let path = dir.join(lazer_name(stamp, if png { "png" } else { "jpg" }, |n| dir.join(n).exists()));
    let rgb = image::DynamicImage::ImageRgba8(img.clone()).to_rgb8();
    let file = std::fs::File::create(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut out = std::io::BufWriter::new(file);
    if png {
        rgb.write_to(&mut out, image::ImageFormat::Png).map_err(|e| format!("{}: {e}", path.display()))?;
    } else {
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY)
            .encode_image(&rgb)
            .map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_explorer_shows_the_file_selected() {
        let (program, args) = explorer_command(Path::new("C:\\data\\screenshots\\osu_a.jpg"));
        if cfg!(windows) {
            assert_eq!(program, "explorer.exe");
            assert_eq!(args, vec![std::ffi::OsString::from("/select,"), std::ffi::OsString::from("C:\\data\\screenshots\\osu_a.jpg")]);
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
            assert!(take_wanted());
            assert!(SHUTTER.swap(false, Ordering::Relaxed));
            assert_eq!(cursor_visible(), visible);
            show_cursor();
            assert!(cursor_visible());
        }
        // a shot that never comes: the cursor returns after lazer's 1 s limit
        *CURSOR_HIDDEN_SINCE.lock().unwrap() = Some(Instant::now() - Duration::from_millis(1500));
        assert!(cursor_visible());
        show_cursor();
    }

    #[test]
    fn lazer_names_and_text() {
        let taken = ["osu_2026-12-07_10-00-00.jpg", "osu_2026-12-07_10-00-00-1.jpg"];
        let exists = |n: &str| taken.contains(&n);
        assert_eq!(lazer_name("2026-12-07_10-00-00", "jpg", exists), "osu_2026-12-07_10-00-00-2.jpg");
        assert_eq!(lazer_name("2026-12-07_10-00-00", "png", exists), "osu_2026-12-07_10-00-00.png");
        assert_eq!(saved_text("a.jpg"), "Screenshot saved! Click to view.\na.jpg");
    }

    #[test]
    fn an_uncopyable_display_reports_a_visible_failure() {
        // Drain anything earlier tests left, then the failure must arrive as a queued message for the toast/notice.
        while take_message().is_some() {}
        report_unsupported();
        let msg = take_message().expect("the failure is queued for the player, not only logged");
        assert!(msg.text.starts_with("Screenshot failed:"), "{}", msg.text);
        assert!(msg.text.contains("cannot be copied from"), "{}", msg.text);
        assert_eq!(msg.file, None);
        assert!(cursor_visible(), "the cursor is not left hidden by the failed shot");
    }

    #[test]
    fn lazer_saves_jpg_and_png() {
        let dir = std::env::temp_dir().join(format!("osu-rs-shot-lazer-{}", std::process::id()));
        let img = image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 100, 50, 255]));
        let j = save_lazer_in(&dir, &img, false, "2026-12-07_10-00-00").unwrap();
        let p = save_lazer_in(&dir, &img, true, "2026-12-07_10-00-00").unwrap();
        assert_eq!(j.file_name().unwrap(), "osu_2026-12-07_10-00-00.jpg");
        assert_eq!(p.file_name().unwrap(), "osu_2026-12-07_10-00-00.png");
        let back = image::open(&j).unwrap().to_rgb8();
        assert!(back.get_pixel(3, 3).0[0].abs_diff(200) < 6);
        assert_eq!(image::open(&p).unwrap().to_rgb8().get_pixel(3, 3).0, [200, 100, 50]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_count_up_from_the_highest() {
        assert_eq!(next_name([]), "screenshot001.png");
        assert_eq!(next_name(["screenshot001.png", "screenshot007.png", "notes.txt", "screenshotx.png"]), "screenshot008.png");
        assert_eq!(next_name(["screenshot999.png"]), "screenshot1000.png");
        assert_eq!(next_name(["screenshot002.jpg"]), "screenshot001.png");
    }

    #[test]
    fn saves_a_png_with_the_next_number() {
        let dir = std::env::temp_dir().join(format!("osu-rs-shot-test-{}", std::process::id()));
        let img = image::RgbaImage::from_pixel(4, 3, image::Rgba([10, 20, 30, 255]));
        let a = save_in(&dir, &img).unwrap();
        let b = save_in(&dir, &img).unwrap();
        assert_eq!(a.file_name().unwrap(), "screenshot001.png");
        assert_eq!(b.file_name().unwrap(), "screenshot002.png");
        let back = image::open(&b).unwrap().to_rgb8();
        assert_eq!(back.dimensions(), (4, 3));
        assert_eq!(back.get_pixel(1, 1).0, [10, 20, 30]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
