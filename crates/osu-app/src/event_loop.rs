//! The process's one winit event loop. winit allows a single `EventLoop` per process, so the first-launch screen
//! ([`crate::firstrun`]) and the game that follows it take turns with the same one: whoever is done gives it back.

use std::cell::RefCell;
use winit::event_loop::EventLoop;

thread_local! {
    static SPARE: RefCell<Option<EventLoop<()>>> = const { RefCell::new(None) };
}

/// Linux/X11: winit panics while making the event loop when `libxkbcommon-x11` or `libxcb-xkb` is missing; name it
/// first. shortcut: a file search (LD_LIBRARY_PATH, multiarch and usual folders, /etc/ld.so.conf.d), not the loader's;
/// a dlopen probe here segfaulted at exit when the library was missing (T480s, 2026-12-11).
#[cfg(target_os = "linux")]
fn missing_x11_keyboard_library() -> Option<&'static str> {
    let set = |k| std::env::var_os(k).is_some_and(|v| !v.is_empty());
    if set("WAYLAND_DISPLAY") || !set("DISPLAY") {
        return None;
    }
    let arch = format!("{}-linux-gnu", std::env::consts::ARCH);
    let mut dirs: Vec<String> = std::env::var("LD_LIBRARY_PATH").unwrap_or_default().split(':').map(String::from).collect();
    dirs.extend([format!("/usr/lib/{arch}"), format!("/lib/{arch}")]);
    dirs.extend(["/usr/lib64", "/lib64", "/usr/lib", "/lib", "/usr/local/lib", "/run/current-system/sw/lib"].map(String::from));
    for conf in std::fs::read_dir("/etc/ld.so.conf.d").into_iter().flatten().flatten() {
        let text = std::fs::read_to_string(conf.path()).unwrap_or_default();
        dirs.extend(text.lines().map(str::trim).filter(|l| l.starts_with('/')).map(String::from));
    }
    ["libxkbcommon-x11.so.0", "libxcb-xkb.so.1"].into_iter().find(|so| !dirs.iter().any(|d| std::path::Path::new(d).join(so).exists()))
}

/// The event loop: the one an earlier screen gave back, else a new one. Call on the main thread only.
pub fn take() -> Result<EventLoop<()>, String> {
    if let Some(el) = SPARE.with(|s| s.borrow_mut().take()) {
        return Ok(el);
    }
    #[cfg(target_os = "linux")]
    if let Some(soname) = missing_x11_keyboard_library() {
        return Err(format!("the X11 keyboard library {soname} is missing, so no window can open. Install it (on \
            Debian/Ubuntu: sudo apt install libxkbcommon-x11-0 libxcb-xkb1) and try again."));
    }
    EventLoop::new().map_err(|e| e.to_string())
}

/// Hands the event loop back for the next screen.
pub fn give_back(el: EventLoop<()>) {
    SPARE.with(|s| *s.borrow_mut() = Some(el));
}
