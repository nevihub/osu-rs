//! The skin browser's rules (pure) and, by hand with `--ignored`, the real WebView2 window.

use osu_app::skin_browser::*;
use std::path::Path;

#[test]
fn pages_and_frames_stay_on_the_skin_site() {
    for ok in ["https://skins.osuck.net/", "HTTPS://osuck.net/a?b=c", "https://a.b.osuck.net:443/x", "blob:https://skins.osuck.net/0f3a", "https://challenges.cloudflare.com/cdn-cgi/x", "https://www.mediafire.com/file/abc/skin.osk/file", "https://download2391.mediafire.com/x/skin.osk", "https://drive.usercontent.google.com/download?id=1", "https://www.google.com/recaptcha/api2/anchor?k=1"] {
        assert!(navigation_allowed(ok), "{ok}");
    }
    for bad in [
        "http://skins.osuck.net/", "https://evilosuck.net/", "https://osuck.net.evil.com/", "https://skins.osuck.net@evil.com/", "https://evil.com/?u=skins.osuck.net",
        "https://skins.osuck.net:8443/", "file:///C:/x", "data:text/html,hi", "javascript:alert(1)", "about:blank", "blob:http://osuck.net/x", "", "https://", "https://a b/", "https://www.google.com/search?q=x", "https://mediafire.com.evil.com/", "https://evilmediafire.com/", "https:/\u{e9}\u{e9}\u{e9}",
    ] {
        assert!(!navigation_allowed(bad), "{bad}");
    }
}

#[test]
fn clearing_deletes_only_skin_files_directly_in_the_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path();
    std::fs::create_dir(d.join("sub")).unwrap();
    for f in ["a.osk", "b.OSZ", "notes.txt", "sub/c.osk"] {
        std::fs::write(d.join(f), vec![0u8; 1000]).unwrap();
    }
    assert_eq!(clear_downloads(d), Some((2, 2000)));
    assert!(!d.join("a.osk").exists() && !d.join("b.OSZ").exists());
    assert!(d.join("notes.txt").exists() && d.join("sub/c.osk").exists());
    assert_eq!(cleared_line((3, 42_000_000)), "Cleared 3 downloaded skins (42 MB)");
    assert_eq!(clear_downloads(&d.join("missing")), None);
}

/// A junction at the downloads folder (or above it) is never followed: nothing is deleted through it.
#[cfg(windows)]
#[test]
fn clearing_refuses_a_junction() {
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("target");
    std::fs::create_dir(&target).unwrap();
    std::fs::write(target.join("a.osk"), "x").unwrap();
    let link = tmp.path().join("downloads");
    let made = std::process::Command::new("cmd").args(["/C", "mklink", "/J"]).arg(&link).arg(&target).output().unwrap();
    assert!(made.status.success(), "mklink failed");
    assert_eq!(clear_downloads(&link), None);
    assert_eq!(clear_downloads(&link.join("sub")), None);
    assert!(target.join("a.osk").exists());
    std::fs::remove_dir(&link).unwrap(); // the junction only
}

#[test]
fn a_failure_the_player_caused_launches_nothing() {
    assert_eq!(fallback(true, true, true), Fallback::SystemBrowser);
    assert_eq!(fallback(true, true, false), Fallback::SayLater, "never a system browser off the menus");
    assert_eq!(fallback(true, false, true), Fallback::Nothing, "the player closed the window");
    assert_eq!(fallback(false, true, true), Fallback::Nothing);
}

#[test]
fn the_window_opens_over_the_menus_only() {
    use osu_app::screen_flow::Screen;
    assert!(open_on(Screen::MainMenu) && open_on(Screen::SongSelect));
    for s in [Screen::Intro, Screen::Loader, Screen::Player, Screen::Results] {
        assert!(!open_on(s), "{s:?}");
    }
}

#[test]
fn window_fallback_and_places() {
    assert_eq!(system_reason(true, || true, false), None);
    assert!(system_reason(false, || true, false).is_some_and(|m| m.contains(".osk")));
    assert!(system_reason(true, || false, false).is_some_and(|m| m.contains("WebView2")));
    assert!(system_reason(true, || true, true).is_some_and(|m| m.contains("fullscreen")));
    // the runtime probe runs only when the window is in use
    assert!(system_reason(false, || panic!("probed"), false).is_some());
    assert_eq!(centred((0, 0, 1920, 1080), (1280, 800)), (320, 140, 1280, 800));
    assert_eq!(window_size(2560, 1440), (2176, 1267), "most of a big screen");
    assert_eq!(window_size(1366, 768), (1280, 800), "never under 1280 x 800 (centred then shrinks it to fit)");
    assert_eq!(centred((-1920, 0, 1600, 900), (1280, 800)), (-1760, 50, 1280, 800));
    assert_eq!(centred((100, 50, 1000, 600), (1280, 800)), (100, 50, 1000, 600), "shrunk to fit a small monitor");
    let l = Path::new("C:/Users/x/AppData/Local");
    assert!(user_data_dir(Some(l)).unwrap().ends_with(Path::new("osu-rs").join("webview")));
    assert!(downloads_dir(Some(l)).unwrap().ends_with(Path::new("osu-rs").join("downloads")));
    assert_eq!((user_data_dir(None), downloads_dir(None)), (None, None));
    request();
    assert!(take_request() && !take_request());
}

/// The real window, off screen, with a temporary profile and no network (`about:blank` is cancelled by the navigation guard).
/// Checks that it starts, that closing the window is seen, that its browser processes are gone after it is dropped, and that a
/// window dropped during start leaves no browser behind. Starts WebView2 processes, so run it by hand with `--ignored`.
#[cfg(windows)]
#[test]
#[ignore = "starts WebView2 processes"]
fn window_opens_closes_and_its_processes_exit() {
    use osu_app::skin_browser::webview::Panel;
    use std::time::{Duration, Instant};
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage, WINDOW_EX_STYLE, WS_POPUP};
    use windows::core::w;

    fn pump() {
        let mut msg = MSG::default();
        // SAFETY: a message loop step on this thread.
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    fn processes_using(dir: &str) -> usize {
        let script = format!("@(Get-CimInstance Win32_Process -Filter \"Name='msedgewebview2.exe'\" | Where-Object {{ $_.CommandLine -like '*{}*' }}).Count", dir.replace('\'', "''"));
        let out = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &script]).output().unwrap();
        String::from_utf8_lossy(&out.stdout).trim().parse().unwrap_or(0)
    }
    fn wait(what: &str, secs: u64, mut done: impl FnMut() -> bool) {
        let start = Instant::now();
        while !done() {
            pump();
            assert!(start.elapsed() < Duration::from_secs(secs), "timed out: {what}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    // SAFETY: COM on this thread; a hidden pop-up window of a system class, destroyed at the end.
    let owner = unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WS_POPUP, 0, 0, 800, 600, None, None, None, None).unwrap()
    };
    assert!(runtime_installed(), "WebView2 runtime missing on this PC");
    let tmp = tempfile::tempdir().unwrap();
    let (profile, downloads) = (tmp.path().join("profile"), tmp.path().join("downloads"));
    let open = |profile: &Path| Panel::open(owner.0 as isize, (-32000, -32000, 800, 600), profile, &downloads, "about:blank").unwrap();

    let panel = open(&profile);
    assert!(panel.is_open() && panel.failed().is_none());
    let key = profile.to_string_lossy().into_owned();
    wait("no browser process uses the profile", 30, || {
        panel.resize();
        processes_using(&key) > 0
    });
    assert!(panel.failed().is_none());
    let down = Instant::now();
    drop(panel);
    wait("browser processes still use the profile after close", 30, || processes_using(&key) == 0);
    println!("browser processes gone {:.1} s after close", down.elapsed().as_secs_f32());

    // Closed at once, before the browser finished starting: it must never appear.
    let profile2 = tmp.path().join("profile2");
    drop(open(&profile2));
    let key2 = profile2.to_string_lossy().into_owned();
    let until = Instant::now() + Duration::from_secs(8);
    while Instant::now() < until {
        pump();
        std::thread::sleep(Duration::from_millis(100));
    }
    wait("a window closed during start left browser processes", 30, || processes_using(&key2) == 0);
    // SAFETY: the window made above.
    unsafe {
        let _ = DestroyWindow(owner);
    }
}
