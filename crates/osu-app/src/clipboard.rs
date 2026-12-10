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

#[cfg(not(windows))]
mod imp {
    use std::io::Write;
    use std::process::{Command, Stdio};
    use std::sync::mpsc;
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{ConnectionExt, CreateWindowAux, EventMask, PropMode, SelectionNotifyEvent, WindowClass};
    use x11rb::protocol::Event;
    use x11rb::protocol::xproto::Atom;
    use x11rb::rust_connection::RustConnection;
    use x11rb::CURRENT_TIME;

    /// The text the owner thread serves for our selection (shared with `set_text`).
    fn served_text() -> &'static Mutex<String> {
        static TEXT: OnceLock<Mutex<String>> = OnceLock::new();
        TEXT.get_or_init(|| Mutex::new(String::new()))
    }

    /// The channel that tells the owner thread to claim the selection with new text.
    fn owner_tx() -> &'static Mutex<Option<mpsc::Sender<String>>> {
        static TX: OnceLock<Mutex<Option<mpsc::Sender<String>>>> = OnceLock::new();
        TX.get_or_init(|| Mutex::new(None))
    }

    /// One X11 client connection plus the atoms and dummy window a selection needs.
    struct X11 {
        conn: RustConnection,
        window: Atom,
        clipboard: Atom,
        utf8_string: Atom,
        string: Atom,
        targets: Atom,
        atom_atom: Atom,
        property: Atom,
    }

    fn intern(conn: &RustConnection, name: &[u8]) -> Option<Atom> {
        Some(conn.intern_atom(false, name).ok()?.reply().ok()?.atom)
    }

    fn connect() -> Option<X11> {
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        let window = conn.generate_id().ok()?;
        conn.create_window(x11rb::COPY_DEPTH_FROM_PARENT, window, root, 0, 0, 1, 1, 0, WindowClass::INPUT_OUTPUT, x11rb::COPY_FROM_PARENT, &CreateWindowAux::new())
            .ok()?
            .check()
            .ok()?;
        Some(X11 {
            clipboard: intern(&conn, b"CLIPBOARD")?,
            utf8_string: intern(&conn, b"UTF8_STRING")?,
            targets: intern(&conn, b"TARGETS")?,
            atom_atom: intern(&conn, b"ATOM")?,
            property: intern(&conn, b"OSU_RS_CLIPBOARD")?,
            string: intern(&conn, b"STRING")?,
            conn,
            window,
        })
    }

    /// Claims (or re-claims) the CLIPBOARD selection for `text` on its own connection, which a small
    /// thread then serves from for the rest of the run: X11 selections live only while their owner
    /// answers requests. The thread also takes each new text over a channel and re-claims, so a copy
    /// after another program took the selection works again. Failures are silent, as the framework's.
    fn x11_set_text(text: &str) {
        let Ok(mut slot) = owner_tx().lock() else { return };
        if slot.is_none() {
            let (tx, rx) = mpsc::channel::<String>();
            let spawned = std::thread::Builder::new().name("osu-rs clipboard owner".into()).spawn(move || owner_loop(rx));
            if spawned.is_err() {
                return;
            }
            *slot = Some(tx);
        }
        if let Some(tx) = slot.as_ref() {
            let _ = tx.send(text.to_owned());
        }
    }

    fn owner_loop(rx: mpsc::Receiver<String>) {
        let Some(x) = connect() else { return };
        let conn = &x.conn;
        loop {
            // New text: serve it and take the selection (again).
            match rx.try_recv() {
                Ok(text) => {
                    if let Ok(mut served) = served_text().lock() {
                        *served = text;
                    }
                    let _ = conn.set_selection_owner(x.window, x.clipboard, CURRENT_TIME).map(|c| c.check());
                }
                Err(mpsc::TryRecvError::Disconnected) => return,
                Err(mpsc::TryRecvError::Empty) => {}
            }
            match conn.poll_for_event() {
                Ok(Some(Event::SelectionRequest(req))) => serve_request(&x, req),
                Ok(Some(_)) => {}
                Ok(None) => std::thread::sleep(Duration::from_millis(5)),
                Err(_) => return,
            }
        }
    }

    fn serve_request(x: &X11, req: x11rb::protocol::xproto::SelectionRequestEvent) {
        let text = served_text().lock().map(|t| t.clone()).unwrap_or_default();
        // (property type, format, bytes, element count for format 32)
        let offered: Option<(Atom, u8, Vec<u8>, u32)> = if req.target == x.targets {
            let atoms: Vec<u8> = [x.targets, x.utf8_string, x.string].iter().flat_map(|a| a.to_le_bytes()).collect();
            Some((x.atom_atom, 32, atoms, 3))
        } else if req.target == x.utf8_string {
            Some((x.utf8_string, 8, text.into_bytes(), 0))
        } else if req.target == x.string {
            // STRING is Latin-1 by the protocol; UTF8_STRING above is the accurate offer.
            Some((x.string, 8, text.into_bytes(), 0))
        } else {
            None
        };
        let property = if req.property == 0 {
            // A null property in the request asks for the target as the property (legacy clients).
            req.target
        } else {
            req.property
        };
        let granted = match &offered {
            Some((ty, format, bytes, elems)) if property != 0 => {
                let count = if *format == 32 { *elems } else { bytes.len() as u32 };
                x.conn.change_property(PropMode::REPLACE, req.requestor, property, *ty, *format, count, bytes).map(|c| c.check()).is_ok()
            }
            _ => false,
        };
        let notify = SelectionNotifyEvent {
            response_type: x11rb::protocol::xproto::SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: req.time,
            requestor: req.requestor,
            selection: req.selection,
            target: req.target,
            property: if granted { property } else { 0 },
        };
        let _ = x.conn.send_event(false, req.requestor, EventMask::NO_EVENT, notify).map(|c| c.check());
    }

    /// Reads the selection on a fresh connection: convert to UTF8_STRING (then STRING), wait briefly
    /// for the owner's notify, and lift the property. No owner, no reply within the deadline: no text.
    fn x11_get_text() -> Option<String> {
        let x = connect()?;
        for target in [x.utf8_string, x.string] {
            x.conn.convert_selection(x.window, x.clipboard, target, x.property, CURRENT_TIME).ok()?.check().ok()?;
            let deadline = Instant::now() + Duration::from_millis(250);
            loop {
                match x.conn.poll_for_event() {
                    Ok(Some(Event::SelectionNotify(n))) => {
                        if n.property == 0 {
                            break; // refused this target: try the next
                        }
                        if n.property != x.property {
                            continue;
                        }
                        let reply = x.conn.get_property(true, x.window, x.property, 0u32, 0, 1_000_000).ok()?.reply().ok()?;
                        return Some(String::from_utf8_lossy(&reply.value).into_owned());
                    }
                    Ok(Some(_)) => {}
                    Ok(None) => {
                        if Instant::now() >= deadline {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(2));
                    }
                    Err(_) => return None,
                }
            }
        }
        None
    }

    /// On a Wayland session the native clipboard is `wl-paste`/`wl-copy` (wl-clipboard): there is no
    /// in-process Wayland clipboard crate in Cargo.lock, and a native client needs a seat serial this
    /// process has no source for. Absent tools fall through to X11, which reaches the same clipboard
    /// through XWayland where that is how the session runs X11 clients.
    fn wayland_session() -> bool {
        std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
    }

    fn wayland_get_text() -> Option<String> {
        let out = Command::new("wl-paste").arg("--no-newline").output().ok()?;
        if out.status.success() {
            Some(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            None
        }
    }

    fn wayland_set_text(text: &str) -> bool {
        let Ok(mut child) = Command::new("wl-copy").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return false };
        let Some(mut stdin) = child.stdin.take() else { return false };
        if stdin.write_all(text.as_bytes()).is_err() {
            return false;
        }
        drop(stdin);
        // wl-copy serves the selection from a process of its own; reap it on a side thread so a
        // long-serving copy neither blocks the UI thread nor leaves a zombie.
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        true
    }

    pub fn get_text() -> Option<String> {
        if wayland_session()
            && let Some(text) = wayland_get_text()
        {
            return Some(text);
        }
        x11_get_text()
    }

    pub fn set_text(text: &str) {
        if wayland_session() && wayland_set_text(text) {
            return;
        }
        x11_set_text(text);
    }
}

#[cfg(not(windows))]
impl Clipboard for SystemClipboard {
    fn get_text(&self) -> Option<String> {
        imp::get_text()
    }

    fn set_text(&self, text: &str) {
        imp::set_text(text);
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    /// X11 round trip on its own connections: set from the owner thread, read back from a fresh
    /// client (the way another program would). Needs a server (`DISPLAY`, e.g. under Xvfb); without
    /// one the test says so and passes, as the missing-prerequisite tests do.
    #[test]
    fn x11_clipboard_round_trips_through_the_owner_thread() {
        if std::env::var_os("DISPLAY").is_none_or(|d| d.is_empty()) || std::env::var_os("WAYLAND_DISPLAY").is_some_and(|d| !d.is_empty()) {
            return;
        }
        let clip = SystemClipboard;
        let want = format!("osu-rs clipboard round trip {}", std::process::id());
        clip.set_text(&want);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            if clip.get_text().as_deref() == Some(want.as_str()) {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "the X11 clipboard never served {want:?}");
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
    }
}
