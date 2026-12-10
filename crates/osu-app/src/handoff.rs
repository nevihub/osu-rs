//! One game window per player: a second launch with `.osz` / `.osk` files (a browser's "open" after a download, a
//! double-click in Explorer) hands the files to the running game and exits instead of opening a second window.
//!
//! The running game owns a named pipe (`\\.\pipe\osu-rs-open-<user>`) on Windows, or a Unix socket
//! (`$XDG_RUNTIME_DIR/osu-rs-open-<user>`, else a temp folder) on Unix; creating it is also the "is another copy
//! running" test (on Unix a stale socket file whose owner is gone is taken over). A launch with files connects and
//! writes one absolute path per line. The listener passes the paths on to a callback; the game's callback is
//! [`crate::dropped::drop_file`], the same road as a file dropped on the window.

use crate::dropped::{Kind, kind_of};
use std::path::{Path, PathBuf};

/// The pipe name for this user (two users on one PC each get their own game).
#[cfg(windows)]
pub fn pipe_name() -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    let user: String = user.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
    format!(r"\\.\pipe\osu-rs-open-{user}")
}

/// The socket path for this user on Unix: `$XDG_RUNTIME_DIR/osu-rs-open-<user>`, else the temp folder.
#[cfg(unix)]
pub fn socket_path() -> PathBuf {
    let user = std::env::var("USER").or_else(|_| std::env::var("USERNAME")).unwrap_or_default();
    let user: String = user.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').collect();
    let name = format!("osu-rs-open-{user}");
    std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()).map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join(name)
}

/// The pipe/socket name for this user (two users on one PC each get their own game).
#[cfg(unix)]
pub fn pipe_name() -> String {
    socket_path().to_string_lossy().into_owned()
}

/// The message for `files`: one absolute path per line.
/// A name holding a line break cannot travel one per line, so it is left out (the running game would read it as two).
pub fn encode(files: &[PathBuf]) -> String {
    let mut s = String::new();
    for f in files.iter().filter(|f| !f.to_string_lossy().contains(['\n', '\r'])) {
        let abs = std::path::absolute(f).unwrap_or_else(|_| f.clone());
        s.push_str(&abs.to_string_lossy());
        s.push('\n');
    }
    s
}

/// The importable files in a message: lines naming an existing `.osz` / `.osk` file by absolute path. Anything else is
/// dropped, so a stray program writing to the pipe can only make the game import a map or skin file already on this PC.
pub fn parse(message: &str) -> Vec<PathBuf> {
    message
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && kind_of(p) != Kind::Other && p.is_file())
        .collect()
}

/// True when every word names an existing importable file (the launch is "open these files").
pub fn all_importable(words: &[String]) -> bool {
    !words.is_empty()
        && words.iter().all(|w| {
            let p = Path::new(w);
            kind_of(p) != Kind::Other && p.is_file()
        })
}

/// The listener thread of a running game; it lives as long as the process.
pub struct Listener {
    #[cfg(any(windows, unix))]
    _thread: std::thread::JoinHandle<()>,
    #[cfg(unix)]
    socket: PathBuf,
}

#[cfg(unix)]
impl Drop for Listener {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.socket);
    }
}

/// Hands `words` to the running game. `true` when one took them and this launch should exit.
pub fn hand_over(words: &[String]) -> bool {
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

#[cfg(any(windows, unix))]
pub use imp::{send_to, start_on};

#[cfg(windows)]
mod imp {
    use super::{Listener, parse};
    use std::io::{Read, Write};
    use std::os::windows::io::{FromRawHandle, RawHandle};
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
        let thread = std::thread::Builder::new().name("handoff".into()).spawn(move || {
            let mut cur = first;
            loop {
                let h = HANDLE(cur as *mut _);
                // SAFETY: `h` is a pipe instance this thread owns.
                // A client that wrote and closed before this call leaves ERROR_PIPE_CONNECTED or ERROR_NO_DATA ("being closed"):
                // its bytes are still there to read.
                let connected = match unsafe { ConnectNamedPipe(h, None) } {
                    Ok(()) => true,
                    Err(e) => [ERROR_PIPE_CONNECTED, ERROR_NO_DATA].iter().any(|c| e.code() == windows::core::HRESULT::from_win32(c.0)),
                };
                // The next instance exists before this one is closed, so a launch never finds the pipe missing.
                let next = create(&name, false);
                // SAFETY: the File takes over the handle and closes it on drop.
                let mut file = unsafe { std::fs::File::from_raw_handle(h.0 as RawHandle) };
                if connected {
                    let mut buf = Vec::new();
                    // A client that never closes cannot grow this past the cap.
                    if (&mut file).take(1 << 20).read_to_end(&mut buf).is_ok() {
                        let files = parse(&String::from_utf8_lossy(&buf));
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
        Ok(Listener { _thread: thread })
    }

    /// Writes `files` to the pipe `name`; an error means no copy is listening there.
    pub fn send_to(name: &str, files: &[PathBuf]) -> std::io::Result<()> {
        let msg = super::encode(files);
        for _ in 0..20 {
            match std::fs::OpenOptions::new().write(true).open(name) {
                Ok(mut f) => return f.write_all(msg.as_bytes()),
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
        let thread = std::thread::Builder::new().name("handoff".into()).spawn(move || {
            for conn in listener.incoming() {
                let Ok(stream) = conn else { continue };
                let mut buf = Vec::new();
                // A client that never closes cannot grow this past the cap.
                if stream.take(1 << 20).read_to_end(&mut buf).is_ok() {
                    let files = parse(&String::from_utf8_lossy(&buf));
                    if !files.is_empty() {
                        on_files(files);
                    }
                }
            }
        })?;
        Ok(Listener { _thread: thread, socket: path })
    }

    /// Writes `files` to the socket `name`; an error means no copy is listening there.
    pub fn send_to(name: &str, files: &[PathBuf]) -> std::io::Result<()> {
        let msg = super::encode(files);
        for _ in 0..20 {
            match std::os::unix::net::UnixStream::connect(name) {
                Ok(mut s) => return s.write_all(msg.as_bytes()),
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => std::thread::sleep(std::time::Duration::from_millis(50)),
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::other("the running game did not answer"))
    }
}

#[cfg(test)]
mod tests;
