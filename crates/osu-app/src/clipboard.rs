//! The Windows clipboard for lazer's text boxes (`osu_lazer::clipboard`).
//!
//! framework: osu.Framework/Platform/Clipboard.cs (`GetText` / `SetText`); on Windows the text is the `CF_UNICODETEXT` format.

use osu_lazer::clipboard::Clipboard;

/// The system clipboard. Failing to open it (another program holds it) reads as no text and drops a write, as the framework's does.
pub struct SystemClipboard;

/// Installs [`SystemClipboard`] as the clipboard of the text boxes on this thread (the window's).
pub fn install() {
    osu_lazer::clipboard::set_clipboard(std::rc::Rc::new(SystemClipboard));
}

#[cfg(windows)]
mod imp {
    use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
    use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData};
    use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

    const CF_UNICODETEXT: u32 = 13;

    /// Closes the clipboard when dropped.
    struct Open;

    impl Open {
        fn new() -> Option<Open> {
            // the clipboard may be held by another program for a moment: retry a few times
            for _ in 0..5 {
                // SAFETY: no window handle is needed; the guard closes it again
                if unsafe { OpenClipboard(None) }.is_ok() {
                    return Some(Open);
                }
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
            None
        }
    }

    impl Drop for Open {
        fn drop(&mut self) {
            // SAFETY: opened by `Open::new`
            let _ = unsafe { CloseClipboard() };
        }
    }

    pub fn get_text() -> Option<String> {
        let _open = Open::new()?;
        // SAFETY: the clipboard is open; the handle is a global memory block of UTF-16 text that stays valid until it is closed
        unsafe {
            let h = GetClipboardData(CF_UNICODETEXT).ok()?;
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() {
                return None;
            }
            let max = global_size_u16(g);
            let mut len = 0;
            while len < max && *p.add(len) != 0 {
                len += 1;
            }
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
            let _ = GlobalUnlock(g);
            Some(text)
        }
    }

    /// The block's size in UTF-16 units.
    unsafe fn global_size_u16(g: HGLOBAL) -> usize {
        // SAFETY: `g` is a valid global handle
        unsafe { windows::Win32::System::Memory::GlobalSize(g) / 2 }
    }

    pub fn set_text(text: &str) {
        let Some(_open) = Open::new() else { return };
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: the block is filled before the clipboard takes it; on failure it is freed here
        unsafe {
            let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2) else { return };
            let p = GlobalLock(g) as *mut u16;
            if p.is_null() {
                let _ = GlobalFree(Some(g));
                return;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
            let _ = GlobalUnlock(g);
            let _ = EmptyClipboard();
            if SetClipboardData(CF_UNICODETEXT, Some(HANDLE(g.0))).is_err() {
                let _ = GlobalFree(Some(g));
            }
        }
    }
}

#[cfg(windows)]
impl Clipboard for SystemClipboard {
    fn get_text(&self) -> Option<String> {
        imp::get_text()
    }

    fn set_text(&self, text: &str) {
        imp::set_text(text);
    }
}

// shortcut: on Linux there is no system clipboard here yet (no Wayland/X11 clipboard crate is depended on); other targets keep lazer's in-memory clipboard. Upgrade: wl-copy/xclip via a clipboard crate, when one is added.
#[cfg(not(windows))]
impl Clipboard for SystemClipboard {
    fn get_text(&self) -> Option<String> {
        None
    }

    fn set_text(&self, _text: &str) {}
}
