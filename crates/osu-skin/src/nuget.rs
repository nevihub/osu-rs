//! lazer's resources for a PC without osu!lazer: downloaded once from ppy's public NuGet packages.
//!
//! [`crate::lazer_resources`] reads the fonts, pictures and sounds out of the player's lazer install. Without one,
//! the same dlls come out of two NuGet packages ppy publishes (`ppy.osu.Game.Resources` and `ppy.osu.Framework`,
//! the versions this client is checked against), and the very same extraction runs on them, so the cache folder is
//! byte for byte what an install would have produced. Nothing of ppy's is bundled in this repository or in the
//! release package: the player's PC downloads it.
//!
//! The network sits behind [`Downloader`]; this crate has no HTTP client. Every package is checked against a
//! pinned SHA-256 before a single byte of it is used.

use crate::lazer_resources::{self as lr, ExtractReport, Extracted, LazerInstall, ResourceError};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::path::Path;

/// The NuGet "flat container" the packages are fetched from.
pub const NUGET_BASE: &str = "https://api.nuget.org/v3-flatcontainer";

/// One NuGet package the extraction needs, pinned by version and SHA-256 of the `.nupkg`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Package {
    pub id: &'static str,
    pub version: &'static str,
    /// Lower-case hex SHA-256 of the whole `.nupkg` file.
    pub sha256: &'static str,
    /// The dll inside the zip, by its path there.
    pub entry: &'static str,
    /// The file name the extraction expects the dll to have ([`lr::GAME_DLL`] or [`lr::FRAMEWORK_DLL`]).
    pub dll: &'static str,
    /// Size of the `.nupkg` for the progress bar, when the server does not say.
    pub approx_bytes: u64,
}

// lazer: osu.Game.Resources.csproj / osu.Game.csproj reference ppy.osu.Game.Resources and ppy.osu.Framework by version.
// Pinned in reference/upstream.lock (resources 2026.1126.0) and by the oracle's restore (framework 2026.1124.0).
pub const GAME_PACKAGE: Package = Package {
    id: "ppy.osu.Game.Resources",
    version: "2026.1126.0",
    sha256: "e65bdc9d79ed5a6a63aafb0a8dcbcf648362e1845430c3bc97565f5561676be9",
    entry: "lib/net8.0/osu.Game.Resources.dll",
    dll: lr::GAME_DLL,
    approx_bytes: 118_207_218,
};

pub const FRAMEWORK_PACKAGE: Package = Package {
    id: "ppy.osu.Framework",
    version: "2026.1124.0",
    sha256: "a4993d733cdc39952aa989d4bd46cd8fb2c5cb0445aa6591ef98530c64c7e7c1",
    entry: "lib/net10.0/osu.Framework.dll",
    dll: lr::FRAMEWORK_DLL,
    approx_bytes: 2_700_000,
};

/// The packages [`ensure_from_nuget`] needs, in download order.
pub const PACKAGES: [Package; 2] = [GAME_PACKAGE, FRAMEWORK_PACKAGE];

impl Package {
    /// `<base>/<id lower case>/<version>/<id lower case>.<version>.nupkg`
    pub fn url(&self, base: &str) -> String {
        let id = self.id.to_ascii_lowercase();
        format!("{}/{id}/{}/{id}.{}.nupkg", base.trim_end_matches('/'), self.version, self.version)
    }
}

/// What a download needs from the network. `progress(done, total)` is called as bytes arrive; `total` is `None`
/// when the server does not say how long the file is.
pub trait Downloader {
    fn download(&self, url: &str, out: &mut dyn Write, progress: &mut dyn FnMut(u64, Option<u64>)) -> Result<(), String>;
}

#[derive(Debug, thiserror::Error)]
pub enum NugetError {
    #[error("cannot download {url}: {detail}")]
    Download { url: String, detail: String },
    #[error("the download of {package} is damaged: its SHA-256 is {got}, expected {expected}. Nothing of it was used.")]
    Hash { package: String, expected: String, got: String },
    #[error("{package} is not the package that was expected: {detail}")]
    Package { package: String, detail: String },
    #[error("{path}: {source}")]
    Io { path: std::path::PathBuf, source: std::io::Error },
    #[error(transparent)]
    Resources(#[from] ResourceError),
}

impl NugetError {
    fn io(path: &Path, source: std::io::Error) -> Self {
        NugetError::Io { path: path.to_path_buf(), source }
    }

    /// What the player can do about it, in one sentence.
    pub fn advice(&self) -> &'static str {
        match self {
            NugetError::Download { .. } => "Check the internet connection and try again, or install osu!lazer on this PC (it is read, never changed).",
            NugetError::Hash { .. } => "Try again; if it keeps failing, a proxy or antivirus may be altering the download.",
            NugetError::Io { .. } => "Free some disk space or check that %LOCALAPPDATA%\\osu-rs is writable, then try again.",
            NugetError::Package { .. } | NugetError::Resources(_) => "Delete %LOCALAPPDATA%\\osu-rs\\lazer-resources and try again.",
        }
    }
}

/// What [`ensure_from_nuget`] is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Downloading,
    Verifying,
    Unpacking,
    Extracting,
}

impl Stage {
    pub fn label(self) -> &'static str {
        match self {
            Stage::Downloading => "Downloading",
            Stage::Verifying => "Verifying",
            Stage::Unpacking => "Unpacking",
            Stage::Extracting => "Preparing",
        }
    }
}

/// A progress report: package `index` of `count` (from 0) is in `stage`, `done` of `total` bytes through it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Progress {
    pub stage: Stage,
    pub package: &'static str,
    pub index: usize,
    pub count: usize,
    pub done: u64,
    pub total: Option<u64>,
}

/// The stamp a NuGet extraction leaves in `<root>/stamp.txt`: the extractor version and every package pinned.
pub fn stamp(packages: &[Package]) -> String {
    let mut s = format!("osu-rs lazer resources v{}\n", lr::EXTRACTOR_VERSION);
    for p in packages {
        s.push_str(&format!("nuget {} {} {}\n", p.id, p.version, p.sha256));
    }
    s
}

/// `true` when the stamp in `root` says its files came from [`ensure_from_nuget`].
pub fn cache_is_from_nuget(root: &Path) -> bool {
    std::fs::read_to_string(root.join("stamp.txt")).is_ok_and(|s| s.lines().any(|l| l.starts_with("nuget ")))
}

/// `true` when `<root>` already holds the extraction of exactly these packages.
pub fn cache_is_current(root: &Path, packages: &[Package]) -> bool {
    root.join("lazer").is_dir() && std::fs::read_to_string(root.join("stamp.txt")).is_ok_and(|s| s == stamp(packages))
}

/// A writer that hashes what passes through.
struct HashWriter<W> {
    inner: W,
    hash: Sha256,
}

impl<W: Write> Write for HashWriter<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.inner.write(buf)?;
        self.hash.update(&buf[..n]);
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// SHA-256 of a file, as lower-case hex.
pub fn sha256_file(path: &Path) -> Result<String, NugetError> {
    let mut f = std::fs::File::open(path).map_err(|e| NugetError::io(path, e))?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).map_err(|e| NugetError::io(path, e))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finalize()))
}

/// Downloads `p` to `file` and returns the SHA-256 of what arrived.
fn fetch(p: &Package, url: &str, file: &Path, dl: &dyn Downloader, report: &mut dyn FnMut(Stage, u64, Option<u64>)) -> Result<String, NugetError> {
    let f = std::fs::File::create(file).map_err(|e| NugetError::io(file, e))?;
    let mut w = HashWriter { inner: std::io::BufWriter::with_capacity(1 << 20, f), hash: Sha256::new() };
    dl.download(url, &mut w, &mut |done, total| report(Stage::Downloading, done, total.or(Some(p.approx_bytes)))).map_err(|detail| NugetError::Download { url: url.to_string(), detail })?;
    w.flush().map_err(|e| NugetError::io(file, e))?;
    Ok(hex(&w.hash.finalize()))
}

/// Copies one entry of the zip `nupkg` to `dest`, reporting the bytes written.
fn unpack(p: &Package, nupkg: &Path, dest: &Path, report: &mut dyn FnMut(Stage, u64, Option<u64>)) -> Result<(), NugetError> {
    let bad = |detail: String| NugetError::Package { package: format!("{} {}", p.id, p.version), detail };
    let f = std::fs::File::open(nupkg).map_err(|e| NugetError::io(nupkg, e))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|e| bad(format!("not a zip file: {e}")))?;
    let mut entry = zip.by_name(p.entry).map_err(|e| bad(format!("it has no {}: {e}", p.entry)))?;
    let total = entry.size();
    let mut out = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(dest).map_err(|e| NugetError::io(dest, e))?);
    let mut buf = vec![0u8; 1 << 20];
    let mut done = 0u64;
    loop {
        let n = entry.read(&mut buf).map_err(|e| bad(format!("{} is damaged: {e}", p.entry)))?;
        if n == 0 {
            break;
        }
        out.write_all(&buf[..n]).map_err(|e| NugetError::io(dest, e))?;
        done += n as u64;
        report(Stage::Unpacking, done, Some(total));
    }
    out.flush().map_err(|e| NugetError::io(dest, e))
}

/// Makes `<root>` hold lazer's resources from the NuGet packages: nothing when `<root>` is already the extraction
/// of these exact packages; otherwise each package is downloaded (from `base`, normally [`NUGET_BASE`]), its SHA-256
/// checked, its dll unpacked, and the same extraction as for an install runs on the dlls. The result replaces
/// `<root>/lazer` and `<root>/lazer-classic` in one step, so a failure at any point leaves the old cache as it was.
pub fn ensure_from_nuget(root: &Path, base: &str, packages: &[Package], dl: &dyn Downloader, progress: &mut dyn FnMut(&Progress)) -> Result<Extracted, NugetError> {
    lr::replace_cache(root, &stamp(packages), |scratch| {
        let work = scratch.join("pkg");
        let dlls = work.join("dll");
        std::fs::create_dir_all(&dlls).map_err(|e| NugetError::io(&dlls, e))?;
        let count = packages.len();
        for (index, p) in packages.iter().enumerate() {
            let mut say = |stage: Stage, done: u64, total: Option<u64>| progress(&Progress { stage, package: p.id, index, count, done, total });
            let url = p.url(base);
            let nupkg = work.join(format!("{}.nupkg", p.id));
            let got = fetch(p, &url, &nupkg, dl, &mut say)?;
            say(Stage::Verifying, 0, None);
            if got != p.sha256 {
                return Err(NugetError::Hash { package: format!("{} {}", p.id, p.version), expected: p.sha256.to_string(), got });
            }
            unpack(p, &nupkg, &dlls.join(p.dll), &mut say)?;
            // The package is not needed again: its disk space goes before the next one is downloaded.
            let _ = std::fs::remove_file(&nupkg);
        }
        progress(&Progress { stage: Stage::Extracting, package: "", index: count, count, done: 0, total: None });
        let rep: ExtractReport = lr::extract(&LazerInstall { dir: dlls }, scratch)?;
        Ok(rep)
    })
}

#[cfg(test)]
mod tests;
