//! One game per data folder: a second windowed launch hands its `.osz` / `.osk` / `.osr` files (a browser's
//! "open" after a download, a double-click in Explorer) to the running game and exits instead of opening a
//! second window that would overwrite the first one's settings and scores; a bare second launch (no files)
//! brings nothing and exits too.
//!
//! The running game owns a named pipe on Windows, or a Unix socket on Unix; creating it is also the "is
//! another copy running" test (on Unix a stale socket file whose owner is gone is taken over, and on Windows
//! a crashed owner's pipe is gone with the process). The name carries the user and a hash of the data folder
//! (the folder of the settings file, [`crate::settings::file_path`]'s parent): two copies only block each
//! other when they would share that folder, so a trial copy run against a temp settings file
//! (`OSU_RS_SETTINGS`, as the tests do) runs next to the installed game, and two users each get their own
//! game. A launch that finds the name taken connects and writes one length-prefixed frame of absolute paths (none for a
//! bare launch); the listener passes the paths to a callback; the game's callback is
//! [`crate::dropped::drop_file`], the same road as a file dropped on the window. When the name cannot be
//! taken and nobody answers there either (a busy pipe whose owner just died), the launch goes on without
//! the lock instead of refusing to start.
//!
//! lazer: `osu.Desktop/Program.cs Program.Main` (the `IsPrimaryInstance` check: send the IPC message when
//! files were named, otherwise log that multiple instances are unsupported and return) and
//! `Program.trySendIPCMessage` (each file sent with a 3 s wait); `osu.Game/IPC/ArchiveImportIPCChannel.cs
//! ArchiveImportIPCChannel.ImportAsync` (only the handled extensions `.osz`/`.olz`, `.osk`, `.osr` are
//! imported); `osu.Framework/Platform/DesktopGameHost.cs DesktopGameHost.ensureIPCReady` with
//! `NamedPipeIpcProvider.Bind` (a named pipe that only the primary instance binds). Lazer sends no
//! "focus the window" message for a bare second launch, and neither does this: the first window is left
//! exactly as the player left it.

use crate::dropped::{Kind, kind_of};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

fn sanitize_user(user: &str) -> String {
    let user: String = user.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
    if user.is_empty() { "user".into() } else { user }
}

#[cfg(windows)]
fn user_name() -> String {
    std::env::var("USERNAME").unwrap_or_default()
}

#[cfg(unix)]
fn user_name() -> String {
    std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_default()
}

/// The folder whose copies share one instance: the settings file's folder (`OSU_RS_SETTINGS` in tests and
/// trials, else `%APPDATA%\osu-rs`), else the app-data folder itself.
pub fn data_dir() -> Option<PathBuf> {
    if let Some(p) = crate::settings::file_path() {
        return p.parent().filter(|p| !p.as_os_str().is_empty()).map(|p| p.to_path_buf()).or(Some(p));
    }
    crate::paths::app_data_dir()
}

/// A stable short key for a data folder (FNV-1a; [`std::collections::hash_map::DefaultHasher`] is not
/// guaranteed stable between processes on all toolchains, and both launches must agree on the name).
fn key_for(dir: Option<&Path>) -> String {
    let raw = match dir {
        Some(d) => std::path::absolute(d).unwrap_or_else(|_| d.to_path_buf()).to_string_lossy().into_owned(),
        None => "osu-rs".to_string(),
    };
    let raw = if cfg!(windows) { raw.to_lowercase().replace('/', "\\") } else { raw };
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in raw.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// The pipe name for `user` and data folder `dir`.
#[cfg(windows)]
pub fn pipe_name_for(dir: Option<&Path>, user: &str) -> String {
    format!(r"\\.\pipe\osu-rs-open-{}-{}", sanitize_user(user), key_for(dir))
}

/// The pipe name for this user and this data folder.
#[cfg(windows)]
pub fn pipe_name() -> String {
    pipe_name_for(data_dir().as_deref(), &user_name())
}

/// The socket file name for `user` and data folder `dir`, under `base`.
#[cfg(unix)]
fn socket_file(base: &Path, dir: Option<&Path>, user: &str) -> PathBuf {
    base.join(format!("osu-rs-open-{}-{}", sanitize_user(user), key_for(dir)))
}

/// The socket path for this user and this data folder: `$XDG_RUNTIME_DIR`, else the temp folder.
#[cfg(unix)]
pub fn socket_path() -> PathBuf {
    let base = std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()).map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    socket_file(&base, data_dir().as_deref(), &user_name())
}

/// The pipe/socket name for this user and this data folder.
#[cfg(unix)]
pub fn pipe_name() -> String {
    socket_path().to_string_lossy().into_owned()
}

/// The hand-over frame: a version byte, a path count, then each absolute path as a length-prefixed run of the
/// OS string's own units — raw bytes on Unix (a name may hold arbitrary bytes), UTF-16 code units (little-endian,
/// unpaired surrogates included) on Windows. Length-prefixed, so a name holding a line break travels intact, and
/// bounded throughout: the pipe's data is untrusted (any program can write to it), so [`decode_paths`] rejects a
/// malformed frame whole instead of guessing at it.
const FRAME_VERSION: u8 = 1;
/// At most this many paths in one frame, and this many units-bytes in one path (any real path fits; the rest is junk).
const MAX_FRAME_PATHS: u32 = 64;
const MAX_PATH_BYTES: u32 = 1 << 16;

fn os_bytes(path: &Path) -> Vec<u8> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        path.as_os_str().as_bytes().to_vec()
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        path.as_os_str().encode_wide().flat_map(u16::to_le_bytes).collect()
    }
    #[cfg(not(any(unix, windows)))]
    {
        path.to_string_lossy().into_owned().into_bytes()
    }
}

#[cfg(any(windows, test))]
fn decode_wide(bytes: &[u8]) -> Option<Vec<u16>> {
    let (pairs, []) = bytes.as_chunks::<2>() else { return None };
    let units: Vec<_> = pairs.iter().copied().map(u16::from_le_bytes).collect();
    (!units.contains(&0)).then_some(units)
}

fn path_from_bytes(bytes: &[u8]) -> Option<PathBuf> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        if bytes.contains(&0) {
            return None;
        }
        Some(PathBuf::from(std::ffi::OsString::from_vec(bytes.to_vec())))
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        let units = decode_wide(bytes)?;
        // `from_wide` keeps unpaired surrogates (the std `OsString` on Windows is WTF-8 backed)
        Some(PathBuf::from(std::ffi::OsString::from_wide(&units)))
    }
    #[cfg(not(any(unix, windows)))]
    {
        Some(PathBuf::from(String::from_utf8(bytes.to_vec()).ok()?))
    }
}

/// The frame for `files`: their absolute paths, at most [`MAX_FRAME_PATHS`] of them, none overlong.
pub fn encode(files: &[PathBuf]) -> Vec<u8> {
    let encoded: Vec<Vec<u8>> = files
        .iter()
        .take(MAX_FRAME_PATHS as usize)
        .map(|f| os_bytes(&std::path::absolute(f).unwrap_or_else(|_| f.clone())))
        .filter(|b| b.len() <= MAX_PATH_BYTES as usize)
        .collect();
    let mut out = vec![FRAME_VERSION];
    out.extend((encoded.len() as u32).to_le_bytes());
    for bytes in &encoded {
        out.extend((bytes.len() as u32).to_le_bytes());
        out.extend(bytes);
    }
    out
}

/// The paths in a frame, exactly as sent. `None` for anything malformed: wrong version, a count or length over
/// the bounds, a truncated or overlong path, an odd UTF-16 length, a NUL unit, or trailing bytes.
pub fn decode_paths(frame: &[u8]) -> Option<Vec<PathBuf>> {
    let mut at = 1usize;
    let take = |at: &mut usize| -> Option<u32> {
        let b = frame.get(*at..*at + 4)?;
        *at += 4;
        Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    if frame.first() != Some(&FRAME_VERSION) {
        return None;
    }
    let count = take(&mut at)?;
    if count > MAX_FRAME_PATHS {
        return None;
    }
    let mut out = Vec::with_capacity(count as usize);
    for _ in 0..count {
        let len = take(&mut at)? as usize;
        if len > MAX_PATH_BYTES as usize {
            return None;
        }
        let bytes = frame.get(at..at + len)?;
        at += len;
        out.push(path_from_bytes(bytes)?);
    }
    if at != frame.len() {
        return None;
    }
    Some(out)
}

/// The importable files in a frame: existing `.osz` / `.osk` / `.osr` files by absolute path. Anything else —
/// including a malformed frame — is dropped, so a stray program writing to the pipe can only make the game import
/// a map or skin file already on this PC.
pub fn parse(frame: &[u8]) -> Vec<PathBuf> {
    decode_paths(frame)
        .unwrap_or_default()
        .into_iter()
        .filter(|p| p.is_absolute() && kind_of(p) != Kind::Other && p.is_file())
        .collect()
}

/// True when every word names an existing importable file (the launch is "open these files").
pub fn all_importable(words: &[std::ffi::OsString]) -> bool {
    !words.is_empty()
        && words.iter().all(|w| {
            let p = Path::new(w);
            kind_of(p) != Kind::Other && p.is_file()
        })
}

/// The listener thread of a running game; it lives as long as the process. Dropping it stops the thread
/// (a wake-up connection ends its blocking wait; the thread is detached rather than joined, so a client
/// stuck mid-read cannot hang the exit) and frees the name for the next launch.
pub struct Listener {
    #[cfg(any(windows, unix))]
    thread: Option<std::thread::JoinHandle<()>>,
    #[cfg(any(windows, unix))]
    stop: Arc<AtomicBool>,
    #[cfg(any(windows, unix))]
    name: String,
    #[cfg(unix)]
    socket: PathBuf,
}

#[cfg(any(windows, unix))]
impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the blocking connect/accept with one empty connection (best effort: it may already have gone).
        let _ = send_to(&self.name, &[]);
        self.thread.take();
        #[cfg(unix)]
        let _ = std::fs::remove_file(&self.socket);
    }
}

/// Hands `words` to the running game. `true` when one took them and this launch should exit.
pub fn hand_over(words: &[std::ffi::OsString]) -> bool {
    #[cfg(any(windows, unix))]
    {
        all_importable(words) && imp::send_to(&pipe_name(), &words.iter().map(PathBuf::from).collect::<Vec<_>>()).is_ok()
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = words;
        false
    }
}

/// Starts the listener for this game: the callback gets the files of each launch that was handed over. `None` when
/// another copy already owns the pipe (or the pipe cannot be made): the game runs without hand-over then.
pub fn listen(on_files: impl Fn(Vec<PathBuf>) + Send + 'static) -> Option<Listener> {
    #[cfg(any(windows, unix))]
    {
        imp::start_on(&pipe_name(), on_files).ok()
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = on_files;
        None
    }
}

/// What a launch decided about the one instance (lazer: `Program.Main`'s `IsPrimaryInstance` branch).
pub enum Claim {
    /// This launch owns the name: keep the listener alive for the whole run.
    Primary(Listener),
    /// Another copy owns the name and took the files (or, for a bare launch, the empty message): exit.
    HandedOver,
    /// The name could not be taken and nobody answered there: go on without the lock (a busy or just-died
    /// pipe must not refuse the launch).
    Unavailable,
}

/// Takes the instance name, or hands `files` to whoever holds it.
///
/// Tries to become the primary instance; when the name is taken, sends `files` (one frame, nothing for a
/// bare launch) and reports [`Claim::HandedOver`]. When the send also fails — the
/// owner died between the two, or its pipe stays busy — it retries becoming primary a few times (lazer
/// waits 3 s per file for the answer) and then gives up as [`Claim::Unavailable`], so the launch goes on.
pub fn claim_or_handover(files: &[PathBuf], on_files: impl Fn(Vec<PathBuf>) + Send + 'static) -> Claim {
    #[cfg(any(windows, unix))]
    {
        claim_on(&pipe_name(), files, on_files)
    }
    #[cfg(not(any(windows, unix)))]
    {
        let _ = (files, on_files);
        Claim::Unavailable
    }
}

/// [`claim_or_handover`] on a given name (the tests' unique names).
#[cfg(any(windows, unix))]
pub fn claim_on(name: &str, files: &[PathBuf], on_files: impl Fn(Vec<PathBuf>) + Send + 'static) -> Claim {
    let name = name.to_string();
    // Kept in an `Arc` so a failed attempt (whose closure is dropped inside `start_on`) can retry
    // with the same callback; a successful attempt's thread holds the `Arc` and calls through it.
    let shared = Arc::new(Mutex::new(Some(on_files)));
    for attempt in 0..3 {
        let s = Arc::clone(&shared);
        let cb = move |fs: Vec<PathBuf>| {
            let g = s.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(f) = g.as_ref() {
                f(fs);
            }
        };
        match imp::start_on(&name, cb) {
            Ok(listener) => return Claim::Primary(listener),
            Err(_) => {
                if imp::send_to(&name, files).is_ok() {
                    return Claim::HandedOver;
                }
                if attempt < 2 {
                    std::thread::sleep(std::time::Duration::from_millis(120));
                }
            }
        }
    }
    Claim::Unavailable
}

#[cfg(any(windows, unix))]
pub use imp::{send_to, start_on};

#[cfg(windows)]
mod imp {
    use super::{Listener, parse};
    use std::io::{Read, Write};
    use std::os::windows::io::{FromRawHandle, RawHandle};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::path::PathBuf;
    use windows::Win32::Foundation::{ERROR_PIPE_BUSY, ERROR_NO_DATA, ERROR_PIPE_CONNECTED, HANDLE, INVALID_HANDLE_VALUE};
    use windows::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
    use windows::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, NAMED_PIPE_MODE, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT};
    use windows::core::HSTRING;

    fn create(name: &str, first: bool) -> std::io::Result<HANDLE> {
        let flags = PIPE_ACCESS_INBOUND | if first { FILE_FLAG_FIRST_PIPE_INSTANCE } else { Default::default() };
        let mode: NAMED_PIPE_MODE = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
        // SAFETY: plain Win32 call with a NUL-terminated name from an HSTRING.
        let h = unsafe { CreateNamedPipeW(&HSTRING::from(name), flags, mode, PIPE_UNLIMITED_INSTANCES, 0, 64 * 1024, 0, None) };
        if h == INVALID_HANDLE_VALUE { Err(std::io::Error::last_os_error()) } else { Ok(h) }
    }

    /// Creates the pipe `name` (failing when a copy owns it) and serves it on a thread.
    pub fn start_on(name: &str, on_files: impl Fn(Vec<PathBuf>) + Send + 'static) -> std::io::Result<Listener> {
        let first = create(name, true)?.0 as isize;
        let name = name.to_string();
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let thread_name = name.clone();
        let thread = std::thread::Builder::new().name("handoff".into()).spawn(move || {
            let mut cur = first;
            loop {
                if thread_stop.load(Ordering::SeqCst) {
                    // SAFETY: `cur` is a pipe instance this thread owns; the File closes it on drop.
                    drop(unsafe { std::fs::File::from_raw_handle(cur as RawHandle) });
                    return;
                }
                let h = HANDLE(cur as *mut _);
                // SAFETY: `h` is a pipe instance this thread owns.
                // A client that wrote and closed before this call leaves ERROR_PIPE_CONNECTED or ERROR_NO_DATA ("being closed"):
                // its bytes are still there to read.
                let connected = match unsafe { ConnectNamedPipe(h, None) } {
                    Ok(()) => true,
                    Err(e) => [ERROR_PIPE_CONNECTED, ERROR_NO_DATA].iter().any(|c| e.code() == windows::core::HRESULT::from_win32(c.0)),
                };
                if thread_stop.load(Ordering::SeqCst) {
                    // The wake-up connection from `Listener`'s drop, or a stopped listener: close and go.
                    // SAFETY: `cur` is this thread's pipe handle, not yet wrapped in a `File`; the `File` takes ownership and closes it on drop.
                    drop(unsafe { std::fs::File::from_raw_handle(cur as RawHandle) });
                    return;
                }
                // The next instance exists before this one is closed, so a launch never finds the pipe missing.
                let next = create(&thread_name, false);
                // SAFETY: the File takes over the handle and closes it on drop.
                let mut file = unsafe { std::fs::File::from_raw_handle(h.0 as RawHandle) };
                if connected {
                    let mut buf = Vec::new();
                    // A client that never closes cannot grow this past the cap.
                    if (&mut file).take(1 << 20).read_to_end(&mut buf).is_ok() {
                        let files = parse(&buf);
                        if !files.is_empty() {
                            on_files(files);
                        }
                    }
                }
                drop(file);
                match next {
                    Ok(n) => cur = n.0 as isize,
                    Err(_) => return,
                }
            }
        })?;
        Ok(Listener { thread: Some(thread), stop, name })
    }

    /// Writes `files` to the pipe `name`; an error means no copy is listening there.
    pub fn send_to(name: &str, files: &[PathBuf]) -> std::io::Result<()> {
        let msg = super::encode(files);
        for _ in 0..20 {
            match std::fs::OpenOptions::new().write(true).open(name) {
                Ok(mut f) => return f.write_all(&msg),
                Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) => std::thread::sleep(std::time::Duration::from_millis(50)),
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::other("the running game did not answer"))
    }
}

#[cfg(unix)]
mod imp {
    use super::{parse, Listener};
    use std::io::{Read, Write};
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Binds `name` (a socket path; failing when a live copy owns it, taking over a stale file whose owner is
    /// gone) and serves it on a thread.
    pub fn start_on(name: &str, on_files: impl Fn(Vec<PathBuf>) + Send + 'static) -> std::io::Result<Listener> {
        let path = PathBuf::from(name);
        let listener = match std::os::unix::net::UnixListener::bind(&path) {
            Ok(l) => l,
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
                // A live copy owns it if connecting works; if not, the file is a leftover of a closed game: take it over.
                if std::os::unix::net::UnixStream::connect(&path).is_ok() {
                    // A live listener answered: another copy owns it.
                    return Err(e);
                }
                // Only a leftover socket is removed: any other file there is not ours to delete.
                use std::os::unix::fs::FileTypeExt;
                if !std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_socket()) {
                    return Err(e);
                }
                let _ = std::fs::remove_file(&path);
                std::os::unix::net::UnixListener::bind(&path)?
            }
            Err(e) => return Err(e),
        };
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let thread = std::thread::Builder::new().name("handoff".into()).spawn(move || {
            for conn in listener.incoming() {
                if thread_stop.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = conn else { continue };
                let mut buf = Vec::new();
                // A client that never closes cannot grow this past the cap.
                if stream.take(1 << 20).read_to_end(&mut buf).is_ok() {
                    let files = parse(&buf);
                    if !files.is_empty() {
                        on_files(files);
                    }
                }
                if thread_stop.load(Ordering::SeqCst) {
                    break;
                }
            }
        })?;
        Ok(Listener { thread: Some(thread), stop, name: name.to_string(), socket: path })
    }

    /// Writes `files` to the socket `name`; an error means no copy is listening there.
    pub fn send_to(name: &str, files: &[PathBuf]) -> std::io::Result<()> {
        let msg = super::encode(files);
        for _ in 0..20 {
            match std::os::unix::net::UnixStream::connect(name) {
                Ok(mut s) => return s.write_all(&msg),
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => std::thread::sleep(std::time::Duration::from_millis(50)),
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::other("the running game did not answer"))
    }
}

#[cfg(test)]
mod tests;
