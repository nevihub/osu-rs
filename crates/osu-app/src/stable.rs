//! Finds the player's osu! stable install, so its maps and skins show up with no import step (both are read in place,
//! read only).
//!
//! Lookup order of [`install`]: `OSU_RS_STABLE_DIR` (used as is), else the first of these folders that holds
//! `osu!.exe`: the folder of the registry's `osu` URL-protocol handler, of the `osustable.File.osz` and `osu!`
//! associations (lazer's own order), then `%LOCALAPPDATA%\osu!` (stable's default), then `C:\Games\osu!`.
//! `OSU_RS_STABLE_SONGS` set to an empty value turns stable off (tests and fakes); set to a folder it names the Songs
//! folder only.
//!
//! SAFETY: stable's config files also hold the account's login. [`cfg_value`] reads one named key, line by line;
//! every other line is dropped from the buffer at once, never kept, printed or logged. Nothing here writes to stable.

use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The folder of the stable install, or `None` when there is none (stable moved or uninstalled is normal).
pub fn install() -> Option<&'static Path> {
    static INSTALL: OnceLock<Option<PathBuf>> = OnceLock::new();
    INSTALL.get_or_init(find_install).as_deref()
}

fn find_install() -> Option<PathBuf> {
    if std::env::var_os("OSU_RS_STABLE_SONGS").is_some_and(|v| v.is_empty()) {
        return None;
    }
    if let Some(d) = std::env::var_os("OSU_RS_STABLE_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    let local = crate::paths::local_base();
    install_in(&candidate_roots(registry_roots(), local.as_deref()))
}

/// The folders to try, in order: the registry's, `<local app data>\osu!`, `C:\Games\osu!`.
// lazer: osu.Desktop/OsuGameDesktop.cs OsuGameDesktop.getStableInstallPath (registry progIds, then LocalApplicationData\osu!)
pub fn candidate_roots(registry: Vec<PathBuf>, local_app_data: Option<&Path>) -> Vec<PathBuf> {
    let mut v = registry;
    v.extend(local_app_data.map(|l| l.join("osu!")));
    v.push(PathBuf::from(r"C:\Games\osu!"));
    v
}

/// The first candidate that holds `osu!.exe`.
pub fn install_in(candidates: &[PathBuf]) -> Option<PathBuf> {
    candidates.iter().find(|c| c.join("osu!.exe").is_file()).cloned()
}

/// The folder of the exe in a shell-open command such as `"C:\osu!\osu!.exe" "%1"`.
// lazer: osu.Desktop/OsuGameDesktop.cs OsuGameDesktop.getStableInstallPathFromRegistry (the first quoted part)
pub fn exe_dir_from_command(command: &str) -> Option<PathBuf> {
    let command = command.trim();
    let exe = match command.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => command.split(" \"").next()?.split(" %").next()?,
    };
    // The command names a Windows path whatever host parses it, so take the folder at the last separator
    // (`\` or `/`) instead of the host's `Path::parent` (on Unix a backslash is a plain character there).
    let cut = exe.rfind(['\\', '/'])?;
    let dir = &exe[..cut];
    // A drive-root exe (`D:\osu!.exe`) keeps its separator: `D:` alone is the current folder on that drive.
    let dir = if dir.len() == 2 && dir.ends_with(':') { &exe[..=cut] } else { dir };
    (!dir.is_empty()).then(|| PathBuf::from(dir))
}

#[cfg(windows)]
fn registry_roots() -> Vec<PathBuf> {
    ["osu", "osustable.File.osz", "osu!"]
        .iter()
        .filter_map(|prog| reg_string(windows::Win32::System::Registry::HKEY_CLASSES_ROOT, &format!(r"{prog}\shell\open\command"), None))
        .filter_map(|cmd| exe_dir_from_command(&cmd))
        .collect()
}

#[cfg(not(windows))]
fn registry_roots() -> Vec<PathBuf> {
    Vec::new()
}

/// The string value `name` (`None`: the key's default value) of `hive\sub`; a missing key or value is `None`, not an error.
#[cfg(windows)]
pub(crate) fn reg_string(hive: windows::Win32::System::Registry::HKEY, sub: &str, name: Option<&str>) -> Option<String> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{RegGetValueW, RRF_RT_REG_SZ};
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let (sub, name) = (wide(sub), name.map(wide));
    let name = name.as_ref().map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr()));
    let mut len = 0u32;
    // SAFETY: `sub` and `name` are NUL-terminated UTF-16 (or null: the default value) that outlive both calls; `len`
    // receives the byte size first, then a buffer of that size receives the text.
    unsafe {
        if RegGetValueW(hive, PCWSTR(sub.as_ptr()), name, RRF_RT_REG_SZ, None, None, Some(&mut len)).0 != 0 || len == 0 {
            return None;
        }
        let mut buf = vec![0u16; (len as usize).div_ceil(2)];
        let mut len2 = (buf.len() * 2) as u32;
        if RegGetValueW(hive, PCWSTR(sub.as_ptr()), name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut len2)).0 != 0 {
            return None;
        }
        let chars = (len2 as usize / 2).min(buf.len());
        let end = buf[..chars].iter().position(|c| *c == 0).unwrap_or(chars);
        Some(String::from_utf16_lossy(&buf[..end]))
    }
}

/// The value of `key` (`Key = value`, any letter case) in the config file `path`, read line by line. Only the line of
/// that key is turned into text; all others are overwritten by the next read.
pub fn cfg_value(path: &Path, key: &str) -> Option<String> {
    let mut r = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let key = key.as_bytes();
    let mut line = Vec::new();
    loop {
        line.clear();
        if r.read_until(b'\n', &mut line).ok()? == 0 {
            return None;
        }
        let is_key = line.len() > key.len() && line[..key.len()].eq_ignore_ascii_case(key) && line[key.len()..].iter().find(|b| **b != b' ' && **b != b'\t') == Some(&b'=');
        if is_key {
            let text = String::from_utf8_lossy(&line);
            let v = text.split_once('=')?.1.trim();
            return (!v.is_empty()).then(|| v.to_string());
        }
    }
}

/// The Songs folder of the install: `BeatmapDirectory` of `osu!.<user>.cfg` (relative to the install when it is
/// relative), else `<install>\Songs`.
// lazer: osu.Game/IO/StableStorage.cs StableStorage.locateSongsDirectory (a relative value is also read against the install here)
pub fn songs_dir_of(install: &Path, user: Option<&str>) -> PathBuf {
    crate::keys::find_cfg(install, user)
        .and_then(|cfg| cfg_value(&cfg, "BeatmapDirectory"))
        .map_or_else(|| install.join("Songs"), |d| install.join(d))
}

/// The folder of stable's skins.
pub fn skins_dir_of(install: &Path) -> PathBuf {
    install.join("Skins")
}

fn user_name() -> Option<String> {
    std::env::var("USERNAME").ok()
}

/// Stable's Songs folder, when the install and the folder are there.
pub fn songs_dir() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("OSU_RS_STABLE_SONGS") {
        return Some(PathBuf::from(p)).filter(|p| p.is_dir());
    }
    Some(songs_dir_of(install()?, user_name().as_deref())).filter(|p| p.is_dir())
}

/// Keep explicit overrides exclusive. Otherwise include every distinct installed Songs
/// directory, in the same priority order as the primary skin and collection lookup.
pub fn song_roots() -> Vec<PathBuf> {
    if ["OSU_RS_STABLE_SONGS", "OSU_RS_STABLE_DIR"].iter().any(|key| std::env::var_os(key).is_some()) {
        return songs_dir().into_iter().collect();
    }
    let local = crate::paths::local_base();
    let user = user_name();
    distinct_songs(&candidate_roots(registry_roots(), local.as_deref()), user.as_deref())
}

fn distinct_songs(candidates: &[PathBuf], user: Option<&str>) -> Vec<PathBuf> {
    let mut seen = std::collections::HashSet::new();
    candidates.iter().filter(|p| p.join("osu!.exe").is_file())
        .map(|p| songs_dir_of(p, user))
        .filter(|p| p.is_dir() && seen.insert(p.canonicalize().unwrap_or_else(|_| p.clone())))
        .collect()
}

#[test]
fn secondary_songs_are_included_once_after_the_primary() {
    let tmp = tempfile::tempdir().unwrap();
    let [a, b] = ["a", "b"].map(|n| tmp.path().join(n));
    for p in [&a, &b] {
        std::fs::create_dir_all(p.join("Songs")).unwrap();
        std::fs::write(p.join("osu!.exe"), []).unwrap();
    }
    assert_eq!(distinct_songs(&[a.clone(), a.clone(), b.clone()], None), [a.join("Songs"), b.join("Songs")]);
}

/// Stable's Skins folder, when the install and the folder are there. Read only: nothing in this program deletes or
/// writes in it (the skin lists work on names and paths, and the imports go to `own_skins::dir`).
pub fn skins_dir() -> Option<PathBuf> {
    Some(skins_dir_of(install()?)).filter(|p| p.is_dir())
}
