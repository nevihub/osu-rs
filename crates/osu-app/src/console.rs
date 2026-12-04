//! Output for a GUI-subsystem exe (`#![windows_subsystem = "windows"]`, so a double-click opens no console window).
//!
//! Rust's std looks up `GetStdHandle` at every write and drops the bytes silently when the handle is null. A GUI exe
//! started from a terminal gets null handles (the console is not inherited), so [`init`] attaches to the parent's
//! console and points the missing standard handles at it. Handles that are already valid (pipes, redirected files,
//! as tests and scripts use) are left alone.

#[cfg(windows)]
mod imp {
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE};
    use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};
    use windows::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    use windows::core::{PCWSTR, w};

    /// Whether anything shows what the process prints (a valid stdout or stderr handle, or an attached console).
    static HAS_OUTPUT: AtomicBool = AtomicBool::new(true);

    fn valid(h: STD_HANDLE) -> bool {
        // `GetStdHandle` is an error for INVALID_HANDLE_VALUE and gives a null handle when none was passed in.
        unsafe { GetStdHandle(h) }.is_ok_and(|h| !h.is_invalid())
    }

    pub fn init() {
        let (out, err) = (valid(STD_OUTPUT_HANDLE), valid(STD_ERROR_HANDLE));
        if out && err {
            return;
        }
        // No console of our own: use the parent's (a terminal). Fails for a double-click, where there is none.
        if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_err() {
            HAS_OUTPUT.store(out || err, Ordering::Relaxed);
            return;
        }
        let conout = || {
            unsafe {
                CreateFileW(w!("CONOUT$"), (GENERIC_READ | GENERIC_WRITE).0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None::<HANDLE>)
            }
            .ok()
        };
        let mut ok = out || err;
        for (set, which) in [(out, STD_OUTPUT_HANDLE), (err, STD_ERROR_HANDLE)] {
            if !set && let Some(h) = conout() && unsafe { SetStdHandle(which, h) }.is_ok() {
                ok = true;
            }
        }
        HAS_OUTPUT.store(ok, Ordering::Relaxed);
    }

    pub fn report_failure(text: &str) {
        if HAS_OUTPUT.load(Ordering::Relaxed) {
            return;
        }
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe { MessageBoxW(None, PCWSTR(wide.as_ptr()), w!("osu-rs"), MB_OK | MB_ICONERROR) };
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn init() {}
    pub fn report_failure(_: &str) {}
}

/// Call first in `main`: makes `println!` and `eprintln!` show in the terminal the exe was started from.
pub fn init() {
    imp::init();
}

/// Shows `text` in a message box when nothing else would show it (a double-click has no console). Call after
/// printing the same text to stderr.
pub fn report_failure(text: &str) {
    imp::report_failure(text);
}
