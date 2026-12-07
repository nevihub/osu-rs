//! F12 (stable's `keyScreenshot`, lazer's `GlobalAction.TakeScreenshot`): saves the frame on screen.
//!
//! The lazer presentation saves as `ScreenshotManager` does: `%APPDATA%\osu-rs\screenshots\osu_yyyy-MM-dd_HH-mm-ss[-n].jpg` (osu-rs's own
//! data folder, lazer's `screenshots` sub folder and file names), JPEG at quality 92 or PNG as the setting says, and the notification
//! text `NotificationsStrings.ScreenshotSaved`. The stable presentation keeps stable's `%USERPROFILE%\Pictures\osu-rs\screenshot<NNN>.png`.
//!
//! The copy runs on the GPU inside the frame after the key (`Renderer::request_capture`); the window thread only
//! queues it. A worker thread waits for the GPU, encodes the PNG and writes it, then leaves a message for the notice.

use osu_render::Renderer;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

static WANTED: AtomicBool = AtomicBool::new(false);
static MESSAGES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The key was pressed: the next frame is saved.
pub fn request() {
    WANTED.store(true, Ordering::Relaxed);
}

/// Consumes a pending screenshot request (`true` once after F12 was pressed).
pub fn take_wanted() -> bool {
    WANTED.swap(false, Ordering::Relaxed)
}

/// Reports that the current surface cannot be copied from.
pub fn report_unsupported() {
    say("screenshot: this display cannot be copied from".into());
}

/// Call right before drawing a frame.
pub fn before_frame(r: &mut Renderer) {
    if take_wanted() && !r.request_capture() {
        report_unsupported();
    }
}

/// Hands a finished GPU capture to a worker thread to encode and save as PNG.
pub fn spawn_save(cap: osu_render::Capture) {
    let spawned = std::thread::Builder::new().name("screenshot".into()).spawn(move || {
        let lazer = crate::settings::current().presentation == crate::settings::Presentation::Lazer;
        let msg = match cap.finish().map_err(|e| e.to_string()).and_then(|img| if lazer { save_lazer(&img) } else { save(&img) }) {
            Ok(path) if lazer => saved_text(&path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()),
            Ok(path) => format!("screenshot saved: {}", path.display()),
            Err(e) => format!("screenshot failed: {e}"),
        };
        say(msg);
    });
    if spawned.is_err() {
        say("screenshot failed: could not start a thread".into());
    }
}

/// Call right after drawing a frame: hands a finished copy to a worker thread.
pub fn after_frame(r: &mut Renderer) {
    let Some(cap) = r.take_capture() else { return };
    spawn_save(cap);
}

/// A message to show (a saved file name or an error), if one is waiting.
pub fn take_message() -> Option<String> {
    let mut m = MESSAGES.lock().ok()?;
    if m.is_empty() { None } else { Some(m.remove(0)) }
}

fn say(msg: String) {
    crate::diag_warn!("osu-app: {msg}");
    if let Ok(mut m) = MESSAGES.lock() {
        m.push(msg);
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
    fn lazer_names_and_text() {
        let taken = ["osu_2026-12-07_10-00-00.jpg", "osu_2026-12-07_10-00-00-1.jpg"];
        let exists = |n: &str| taken.contains(&n);
        assert_eq!(lazer_name("2026-12-07_10-00-00", "jpg", exists), "osu_2026-12-07_10-00-00-2.jpg");
        assert_eq!(lazer_name("2026-12-07_10-00-00", "png", exists), "osu_2026-12-07_10-00-00.png");
        assert_eq!(saved_text("a.jpg"), "Screenshot saved! Click to view.\na.jpg");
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
