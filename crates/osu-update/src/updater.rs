//! The check and the download, on a worker thread, with the state the UI reads each frame.
//!
//! lazer: osu.Game/Updater/UpdateManager.cs (`CheckForUpdateAsync`: a new check cancels the last), osu.Desktop/Updater/
//! VelopackUpdateManager.cs (`PerformUpdateCheck`, `downloadUpdate`: the download starts at once and the progress notification
//! follows it; a failure is only logged)
//!
//! Every failure is quiet: a 404 (the repository is private until it goes public), no network, a bad answer, a digest that does not
//! match. The state goes to [`Status::Failed`] and the UI shows nothing, as lazer's does.

use crate::http::{Http, HttpError};
use crate::release::{parse_release_notes, parse_releases, pick_update, InstallKind, ReleaseNote, Stream, Update};
use crate::version::Version;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// The releases list of the project's repository.
pub const RELEASES_URL: &str = "https://api.github.com/repos/nevihub/osu-rs/releases?per_page=15";
const RELEASES_LIMIT: u64 = 4 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct Config {
    pub current: Version,
    pub stream: Stream,
    pub kind: InstallKind,
    /// Where downloads go: `<temp>/osu-rs-update`.
    pub work_dir: PathBuf,
    pub releases_url: String,
}

impl Config {
    pub fn new(current: Version, stream: Stream, kind: InstallKind) -> Config {
        Config { current, stream, kind, work_dir: std::env::temp_dir().join("osu-rs-update"), releases_url: RELEASES_URL.to_string() }
    }
}

/// A downloaded, verified update, waiting to be applied.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ready {
    pub version: Version,
    pub file: PathBuf,
    pub kind: InstallKind,
    /// The SHA-256 (lowercase hex) the file was verified against at download; checked again right before it runs.
    pub sha256: String,
}

impl Ready {
    /// Hashes the file now and compares with the digest it was downloaded against, so a file changed on disk since the
    /// download is never run.
    pub fn verify(&self) -> Result<(), UpdateError> {
        self.check(hash_file(&self.file)?)
    }

    /// Compares an already computed digest with the expected one.
    pub fn check(&self, got: String) -> Result<(), UpdateError> {
        if got == self.sha256 {
            Ok(())
        } else {
            Err(UpdateError::DigestMismatch { want: self.sha256.clone(), got })
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Checking,
    /// The check found nothing newer (or the user switched the stream to one with nothing).
    UpToDate,
    Downloading { version: Version, received: u64, total: Option<u64> },
    Ready(Ready),
    /// Any failure, or a cancel. Nothing is shown for it.
    Failed,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A running (or finished) check. Dropping it does not stop the thread; [`Updater::cancel`] does.
#[derive(Clone)]
pub struct Updater {
    status: Arc<Mutex<Status>>,
    cancel: Arc<AtomicBool>,
}

impl Updater {
    /// Starts the check on a worker thread. `enabled` false returns `None` and makes no request at all: this is the one gate for the
    /// automatic check (the setting). The "Check for updates" button passes `true`.
    pub fn start(enabled: bool, http: Arc<dyn Http>, cfg: Config) -> Option<Updater> {
        if !enabled {
            return None;
        }
        let u = Updater { status: Arc::new(Mutex::new(Status::Checking)), cancel: Arc::new(AtomicBool::new(false)) };
        let (status, cancel) = (u.status.clone(), u.cancel.clone());
        let spawned = std::thread::Builder::new().name("osu-rs-update".into()).spawn(move || run(http.as_ref(), &cfg, &status, &cancel));
        if spawned.is_err() {
            *lock(&u.status) = Status::Failed;
        }
        Some(u)
    }

    pub fn status(&self) -> Status {
        lock(&self.status).clone()
    }

    /// Stops a check or download (a click on the progress notification's close button).
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// The finished download, if there is one.
    pub fn ready(&self) -> Option<Ready> {
        match self.status() {
            Status::Ready(r) => Some(r),
            _ => None,
        }
    }

    /// Whether a check or a download is still going.
    pub fn busy(&self) -> bool {
        matches!(self.status(), Status::Checking | Status::Downloading { .. })
    }
}

/// The whole job, on the calling thread: check, pick, download, verify. Tests call this with a fake [`Http`].
pub fn run(http: &dyn Http, cfg: &Config, status: &Mutex<Status>, cancel: &AtomicBool) {
    let set = |s: Status| *lock(status) = s;
    let outcome = check(http, cfg);
    let update = match outcome {
        Ok(Some(u)) => u,
        Ok(None) => return set(Status::UpToDate),
        Err(_) => return set(Status::Failed),
    };
    if cancel.load(Ordering::Relaxed) {
        return set(Status::Failed);
    }
    set(Status::Downloading { version: update.version.clone(), received: 0, total: update.asset.size });
    match download(http, cfg, &update, cancel, &mut |received, total| {
        *lock(status) = Status::Downloading { version: update.version.clone(), received, total };
    }) {
        Ok(file) => set(Status::Ready(Ready { version: update.version, file, kind: update.kind, sha256: update.asset.sha256.clone().unwrap_or_default() })),
        Err(_) => set(Status::Failed),
    }
}

/// Why a check or a download failed. Nothing shows it; the tests read it.
#[derive(Debug, thiserror::Error)]
pub enum UpdateError {
    #[error(transparent)]
    Http(#[from] HttpError),
    #[error(transparent)]
    Parse(#[from] crate::release::ParseError),
    #[error("io: {0}")]
    Io(#[from] io::Error),
    #[error("the download's SHA-256 is {got}, the release says {want}")]
    DigestMismatch { want: String, got: String },
    #[error("the download is {got} bytes, the release says {want}")]
    SizeMismatch { want: u64, got: u64 },
    /// GitHub gave no `digest` for the asset: nothing to check the file against, so it is not installed.
    #[error("the release gives no SHA-256 for {0}")]
    NoDigest(String),
}

/// `GET /releases`, as the changelog panel lists it: every release (drafts aside), newest first, with plain-text notes.
/// The same request and TLS setup as [`check`]; the caller runs it on a worker thread (see [`ReleaseNotesFetch`]).
pub fn fetch_release_notes(http: &dyn Http, releases_url: &str) -> Result<Vec<ReleaseNote>, UpdateError> {
    let body = http.get_text(releases_url, RELEASES_LIMIT)?;
    Ok(parse_release_notes(&body)?)
}

/// What a background release-notes fetch reports.
#[derive(Clone, Debug, PartialEq)]
pub enum NotesStatus {
    Loading,
    Ready(Vec<ReleaseNote>),
    /// The request or the answer failed; the message is for the log, the panel shows its own line.
    Failed(String),
}

/// A running (or finished) release-notes fetch. Dropping it does not stop the thread; the result is simply never read.
#[derive(Clone)]
pub struct ReleaseNotesFetch {
    status: Arc<Mutex<NotesStatus>>,
}

impl ReleaseNotesFetch {
    /// Starts the fetch on a worker thread, so opening the changelog never blocks a frame. The host polls [`Self::status`]
    /// and keeps the `Ready` list for the session.
    pub fn start(http: Arc<dyn Http>, releases_url: String) -> ReleaseNotesFetch {
        let f = ReleaseNotesFetch { status: Arc::new(Mutex::new(NotesStatus::Loading)) };
        let status = f.status.clone();
        let spawned = std::thread::Builder::new().name("osu-rs-changelog".into()).spawn(move || {
            let result = fetch_release_notes(http.as_ref(), &releases_url);
            *lock(&status) = match result {
                Ok(notes) => NotesStatus::Ready(notes),
                Err(e) => NotesStatus::Failed(e.to_string()),
            };
        });
        if let Err(e) = spawned {
            *lock(&f.status) = NotesStatus::Failed(e.to_string());
        }
        f
    }

    pub fn status(&self) -> NotesStatus {
        lock(&self.status).clone()
    }

    /// Whether the fetch is still going.
    pub fn busy(&self) -> bool {
        matches!(self.status(), NotesStatus::Loading)
    }
}

/// `GET /releases`, and the update in it, if any.
pub fn check(http: &dyn Http, cfg: &Config) -> Result<Option<Update>, UpdateError> {
    let body = http.get_text(&cfg.releases_url, RELEASES_LIMIT)?;
    let releases = parse_releases(&body)?;
    Ok(pick_update(&cfg.current, cfg.stream, &releases, cfg.kind))
}

/// Downloads the asset into `cfg.work_dir/<version>/`, checks its size and SHA-256 against the release's `digest`, and returns the
/// path. A file already there that matches is reused. A mismatch deletes the file and fails.
///
/// The `digest` of the GitHub API is the integrity check: GitHub computes it at upload, and the API answer comes over TLS from
/// api.github.com while the file comes from another host. No digest, no install.
pub fn download(http: &dyn Http, cfg: &Config, update: &Update, cancel: &AtomicBool, progress: &mut dyn FnMut(u64, Option<u64>)) -> Result<PathBuf, UpdateError> {
    let want = update.asset.sha256.clone().ok_or_else(|| UpdateError::NoDigest(update.asset.name.clone()))?;
    let dir = cfg.work_dir.join(update.version.to_string());
    fs::create_dir_all(&dir)?;
    let file = dir.join(&update.asset.name);
    if file.is_file() && hash_file(&file).is_ok_and(|h| h == want) {
        return Ok(file);
    }
    let part = dir.join(format!("{}.part", update.asset.name));
    let result = (|| -> Result<(), UpdateError> {
        let mut out = HashingWriter { inner: io::BufWriter::new(fs::File::create(&part)?), hasher: Sha256::new(), written: 0 };
        http.download(&update.asset.url, &mut out, &mut |received, total| {
            progress(received, total.or(update.asset.size));
            !cancel.load(Ordering::Relaxed)
        })?;
        out.inner.flush()?;
        let (got, written) = (hex(&out.hasher.finalize()), out.written);
        if let Some(size) = update.asset.size
            && size != written
        {
            return Err(UpdateError::SizeMismatch { want: size, got: written });
        }
        if got != want {
            return Err(UpdateError::DigestMismatch { want, got });
        }
        Ok(())
    })();
    match result {
        Ok(()) => {
            let _ = fs::remove_file(&file);
            fs::rename(&part, &file)?;
            Ok(file)
        }
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(e)
        }
    }
}

struct HashingWriter<W: Write> {
    inner: W,
    hasher: Sha256,
    written: u64,
}

impl<W: Write> Write for HashingWriter<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hasher.update(&buf[..n]);
        self.written += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::with_capacity(bytes.len() * 2), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Opens `p` for reading so that nobody else can write, rename or delete it while the handle lives (Windows share mode:
/// read only). Hashing through this handle and keeping it open until the file is used closes the gap between check and use.
pub fn open_locked(p: &Path) -> io::Result<fs::File> {
    let mut o = fs::OpenOptions::new();
    o.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.share_mode(0x0000_0001); // FILE_SHARE_READ: others may read (and execute) it, not write, rename or delete it
    }
    o.open(p)
}

pub fn hash_file(p: &Path) -> io::Result<String> {
    hash_reader(&mut fs::File::open(p)?)
}

/// SHA-256 (lowercase hex) of everything `r` yields from its current position.
pub fn hash_reader(r: &mut impl io::Read) -> io::Result<String> {
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = r.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

/// Deletes downloads of versions that are not newer than the running one (left by an update that has since been installed).
pub fn clean_work_dir(work_dir: &Path, current: &Version) {
    let Ok(rd) = fs::read_dir(work_dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() && e.file_name().to_str().and_then(Version::parse).is_some_and(|v| v <= *current) {
            let _ = fs::remove_dir_all(&p);
        }
    }
}

#[cfg(all(test, windows))]
mod lock_tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn a_locked_file_cannot_be_written_renamed_or_deleted_but_can_be_read() {
        let dir = std::env::temp_dir().join(format!("osu-rs-open-locked-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let p = dir.join("setup.exe");
        fs::write(&p, b"setup").unwrap();
        let held = open_locked(&p).unwrap();
        assert!(fs::OpenOptions::new().write(true).open(&p).is_err(), "write refused");
        assert!(fs::rename(&p, dir.join("other.exe")).is_err(), "rename refused");
        assert!(fs::remove_file(&p).is_err(), "delete refused");
        assert_eq!(fs::read(&p).unwrap(), b"setup", "others may still read");
        drop(held);
        fs::remove_file(&p).unwrap();
        let _ = fs::remove_dir(&dir);
    }
}
