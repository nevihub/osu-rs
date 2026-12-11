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

use std::fmt;

/// Writes `args` plus a newline to `w`, ignoring a failed write. `println!` panics on one ("failed printing to
/// stdout") — how a benchmark harness closing the pipe it reads milestone lines from killed a clean exit.
fn write_line(w: &mut impl std::io::Write, args: fmt::Arguments<'_>) {
    let _ = writeln!(w, "{args}");
}

/// Writes `args` with no newline, ignoring a failed write (see [`write_line`]).
fn write_text(w: &mut impl std::io::Write, args: fmt::Arguments<'_>) {
    let _ = write!(w, "{args}");
}

/// One stdout line (the [`say!`] macro), or nothing if stdout is closed or broken.
pub fn out_line(args: fmt::Arguments<'_>) {
    write_line(&mut std::io::stdout(), args);
}

/// One stderr line (the [`errsay!`] macro), or nothing if stderr is closed or broken.
pub fn err_line(args: fmt::Arguments<'_>) {
    write_line(&mut std::io::stderr(), args);
}

/// A stderr fragment with no newline (the [`errsay_raw!`] macro), or nothing if stderr is closed or broken.
pub fn err_text(args: fmt::Arguments<'_>) {
    write_text(&mut std::io::stderr(), args);
}

/// `println!` that a closed stdout cannot panic on: the write error is dropped (see [`out_line`]).
#[macro_export]
macro_rules! say {
    ($($arg:tt)*) => { $crate::console::out_line(format_args!($($arg)*)) };
}

/// `eprintln!` likewise, for stderr: a harness that closes both streams must not panic the exit path either.
#[macro_export]
macro_rules! errsay {
    ($($arg:tt)*) => { $crate::console::err_line(format_args!($($arg)*)) };
}

/// `eprint!` likewise, for stderr (see [`err_text`]).
#[macro_export]
macro_rules! errsay_raw {
    ($($arg:tt)*) => { $crate::console::err_text(format_args!($($arg)*)) };
}

/// After the default panic output (stderr), shows the first panic of the process in a message box when nothing else would
/// show it: a crash on an odd graphics driver, or an unfinished part (`todo!`), then names the panic and where it came from
/// instead of the window closing without a word.
pub fn install_panic_box() {
    static SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        previous(info);
        // The dialog below pumps messages of its own: the Windows-key hook and any cursor clip must come off
        // first, or the dialog's owner cannot use the key or move the pointer freely.
        crate::input_modes::disable_win_key_blocking_now();
        crate::input_modes::release_cursor_clip_now();
        if SHOWN.swap(true, std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let what = info.payload().downcast_ref::<&str>().map(|s| (*s).to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_else(|| "unknown error".into());
        let at = info.location().map_or(String::new(), |l| format!("

Where: {}:{}", l.file(), l.line()));
        report_failure(&format!("osu-rs stopped because of an error.

{what}{at}

Ctrl+Shift+D in the game writes a diagnostics log; please include this text when you report it."));
    }));
}

/// The text for a start-up that could not get a graphics device: what failed (each backend tried and why) and what
/// the player can do. It goes to the terminal and the log (`diag_warn!`), and `report_failure` shows it in a message
/// box when nothing else would (a double-click).
pub fn gpu_failure_text(err: &osu_render::RenderError) -> String {
    let what = match err {
        osu_render::RenderError::NoAdapter(_) => "No graphics adapter was found.",
        osu_render::RenderError::Device(_) => "The graphics adapter would not give a device.",
        osu_render::RenderError::Surface(_) => "The window could not be given a drawing surface.",
        _ => "The renderer could not start.",
    };
    format!(
        "osu-rs could not start its graphics.

{what}
Details: {err}

osu-rs needs a graphics card with Vulkan or DirectX 12 (a driver from 2016 or later). Update the graphics driver, or start with --backend dx12 or --backend vulkan to try the other one. Setting OSU_RENDER_ADAPTER=warp uses Windows' software renderer (slow)."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_graphics_gives_a_message_naming_the_backends_tried() {
        let err = match pollster::block_on(osu_render::Renderer::new_offscreen_on(8, 8, osu_render::RenderConfig::default(), "none")) {
            Ok(_) => panic!("no backend must not give a renderer"),
            Err(e) => e,
        };
        let text = gpu_failure_text(&err);
        assert!(text.contains("No graphics adapter was found"), "{text}");
        assert!(text.contains("Backends("), "names what was tried: {text}");
        assert!(text.contains("Vulkan or DirectX 12"), "{text}");
        // Reachable on every path that ends the run: the box is skipped here only because the test has a console.
        report_failure(&text);
    }

    /// A writer that fails exactly like a closed pipe.
    struct Broken;

    impl std::io::Write for Broken {
        fn write(&mut self, _buf: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe, "the reader is gone"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_closed_stream_is_ignored_instead_of_panicking_like_println() {
        // The harness closed osu-rs's stdout pipe as it ended the run and the next milestone line panicked
        // ("failed printing to stdout: The pipe is being closed"); these writes must simply drop the line.
        // (No exe-level closed-pipe test: it needs a pipe with no reader, which std cannot make portably.)
        write_line(&mut Broken, format_args!("milestone {}", 1));
        write_text(&mut Broken, format_args!("fragment"));
        let mut buf: Vec<u8> = Vec::new();
        write_line(&mut buf, format_args!("milestone {}", 1));
        assert_eq!(buf, b"milestone 1\n");
        let mut buf: Vec<u8> = Vec::new();
        write_text(&mut buf, format_args!("fragment {}", 2));
        assert_eq!(buf, b"fragment 2");
    }

    #[test]
    fn device_and_surface_failures_have_their_own_headline() {
        assert!(gpu_failure_text(&osu_render::RenderError::Device("Dx12 x".into())).contains("would not give a device"));
        assert!(gpu_failure_text(&osu_render::RenderError::Surface("Vulkan: y".into())).contains("drawing surface"));
    }
}
