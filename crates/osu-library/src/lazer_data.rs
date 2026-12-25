//! lazer's data folder: finding it, and reading its `client.realm` through a temporary copy.
//!
//! SAFETY: the user's lazer data is read-only. `client.realm` is opened for reading only (sharing with a running
//! lazer), copied into a fresh folder under the system temp folder, and that copy is what [`crate::realm`] reads.
//! The copy and its folder are removed afterwards; nothing under the data folder is created, changed or locked.

use crate::lazer::Loaded;
use crate::{realm, LibraryError};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const REALM_FILE: &str = "client.realm";
const TEMP_PREFIX: &str = "osu-rs-realm-";

/// Removes temporary copies abandoned by an earlier Windows process.
#[cfg(windows)]
pub fn clean_abandoned_realm_copies() {
    clean_temp_copies(&std::env::temp_dir(), crate::import::pid_exited);
}

#[cfg(any(windows, test))]
fn clean_temp_copies(temp: &Path, owner_exited: impl Fn(u32) -> bool) {
    let Ok(entries) = std::fs::read_dir(temp) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some((pid, stamp)) = name.to_str().and_then(|s| s.strip_prefix(TEMP_PREFIX)).and_then(|s| s.split_once('-')) else { continue };
        if !pid.bytes().all(|b| b.is_ascii_digit()) || !stamp.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let (Ok(pid), Ok(_)) = (pid.parse::<u32>(), u128::from_str_radix(stamp, 16)) else { continue };
        if pid == 0 || !owner_exited(pid) {
            continue;
        }
        let Ok(kind) = entry.file_type() else { continue };
        if !kind.is_dir() {
            continue;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            // A directory junction can be reported as a directory. Never follow a reparse point.
            if entry.metadata().map_or(true, |m| m.file_attributes() & 0x400 != 0) {
                continue;
            }
        }
        let dir = entry.path();
        let Ok(mut files) = std::fs::read_dir(&dir) else { continue };
        match (files.next(), files.next()) {
            (Some(Ok(file)), None) if file.file_name() == REALM_FILE && file.file_type().is_ok_and(|kind| kind.is_file()) => {
                let _ = std::fs::remove_file(file.path());
            }
            (None, None) => {}
            _ => continue,
        }
        let _ = std::fs::remove_dir(dir);
    }
}


/// A copy of `client.realm` in its own temporary folder, removed when dropped. Only the file and the folder this
/// value created are removed, never recursively.
struct TempCopy {
    dir: PathBuf,
    file: PathBuf,
}

impl TempCopy {
    fn make(src: &Path) -> std::io::Result<Self> {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!("{TEMP_PREFIX}{}-{nanos:x}", std::process::id()));
        // `create_dir` (not `_all`) fails when the folder exists, so a copy never lands in someone else's folder.
        std::fs::create_dir(&dir)?;
        let file = dir.join(REALM_FILE);
        let copy = TempCopy { dir, file };
        // Rust opens files on Windows with all share modes, so a running lazer is not disturbed.
        let mut from = std::fs::File::open(src)?;
        let mut to = std::fs::File::create(&copy.file)?;
        // A big buffer: `io::copy` moves 8 KiB at a time here, which is slow for a database of tens of MB.
        let mut buf = vec![0u8; 4 << 20];
        loop {
            let n = from.read(&mut buf)?;
            if n == 0 {
                break;
            }
            to.write_all(&buf[..n])?;
        }
        Ok(copy)
    }
}

impl Drop for TempCopy {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
        let _ = std::fs::remove_dir(&self.dir);
    }
}

/// How often the copy is made again when it does not parse (lazer may have committed while the file was copied).
const ATTEMPTS: usize = 3;

/// The bytes of `dir/client.realm`, read from a temporary copy (the copy is removed before this returns).
pub(crate) fn snapshot(dir: &Path) -> Result<Vec<u8>, LibraryError> {
    let src = dir.join(REALM_FILE);
    let copy = TempCopy::make(&src).map_err(|e| LibraryError::io(&src, e))?;
    let mut bytes = Vec::new();
    std::fs::File::open(&copy.file).and_then(|mut f| f.read_to_end(&mut bytes)).map_err(|e| LibraryError::io(&copy.file, e))?;
    Ok(bytes)
}

/// Reads the library of the lazer data folder `dir`.
pub(crate) fn load(dir: &Path) -> Result<Loaded, LibraryError> {
    let lib = read_with(dir, realm::read)?;
    Ok(Loaded { root: dir.join("files"), sets: lib.sets, collections: lib.collections, themed: lib.themed })
}

/// The copy of `client.realm` the readers that start together share: whoever asks while another read still holds the bytes
/// gets those (the start of the game opens the library, the skins, the offsets and the scores at once, and each used to
/// copy and read the whole file on its own). Weak: nothing is kept once the last reader is done, and a reader that starts
/// later makes a fresh copy, so a file lazer changed in between is read as it is.
/// The file's version a snapshot was copied from: its size and modified time, taken before the copy.
type Version = (u64, Option<std::time::SystemTime>);

/// Keyed by the folder and the file's version: a reader that comes in after lazer wrote the file (a skin imported while
/// another reader still holds the old bytes) makes a fresh copy instead of taking the old one.
#[allow(clippy::type_complexity)]
static SHARED_SNAPSHOT: std::sync::Mutex<(PathBuf, Option<Version>, std::sync::Weak<Vec<u8>>)> =
    std::sync::Mutex::new((PathBuf::new(), None, std::sync::Weak::new()));

fn version_of(file: &Path) -> Option<Version> {
    let m = std::fs::metadata(file).ok()?;
    Some((m.len(), m.modified().ok()))
}

fn shared_snapshot(dir: &Path) -> Result<std::sync::Arc<Vec<u8>>, LibraryError> {
    // held while the copy is made: a reader that comes in meanwhile waits for it, and takes it
    let mut slot = SHARED_SNAPSHOT.lock().unwrap_or_else(|e| e.into_inner());
    let src = dir.join(REALM_FILE);
    let before = version_of(&src);
    if slot.0 == dir && before.is_some() && slot.1 == before && let Some(bytes) = slot.2.upgrade() {
        return Ok(bytes);
    }
    let bytes = std::sync::Arc::new(snapshot(dir)?);
    // shared only when the file did not change while it was copied; otherwise this reader keeps its copy to itself
    let after = version_of(&src);
    *slot = if before.is_some() && before == after {
        (dir.to_path_buf(), before, std::sync::Arc::downgrade(&bytes))
    } else {
        (PathBuf::new(), None, std::sync::Weak::new())
    };
    Ok(bytes)
}

/// Runs `read` on a temporary copy of `dir/client.realm` (shared with the readers running at the same time), again on
/// a new copy of its own (up to [`ATTEMPTS`] times) when it does not parse.
fn read_with<T>(dir: &Path, read: impl Fn(&[u8]) -> Result<T, realm::RealmError>) -> Result<T, LibraryError> {
    let src = dir.join(REALM_FILE);
    let mut last = None;
    for attempt in 0..ATTEMPTS {
        let bytes = if attempt == 0 { shared_snapshot(dir)? } else { std::sync::Arc::new(snapshot(dir)?) };
        match read(&bytes) {
            Ok(v) => return Ok(v),
            Err(e) => {
                last = Some(e);
                if attempt + 1 < ATTEMPTS {
                    std::thread::sleep(std::time::Duration::from_millis(150));
                }
            }
        }
    }
    let reason = last.map_or_else(|| "unknown error".to_string(), |e| e.to_string());
    Err(LibraryError::Realm { path: src, reason })
}

// ---- skins and offsets -------------------------------------------------------------------------------------------

/// The `game.ini` keys that change how gameplay looks or sounds, and nothing else is ever taken from that file
/// except the selected skin (`Skin`).
///
/// lazer: SkinIndexCommand.cs `settingKeys`.
const SKIN_SETTING_KEYS: [&str; 23] = [
    "GameplayCursorSize", "AutoCursorSize", "CursorRotation", "GameplayCursorDuringTouch",
    "BeatmapSkins", "BeatmapColours", "BeatmapHitsounds",
    "ComboColourNormalisationAmount",
    "DimLevel", "BlurLevel", "LightenDuringBreaks", "ShowStoryboard",
    "HitLighting", "StarFountains",
    "HUDVisibilityMode", "ShowHealthDisplayWhenCantFail", "FadePlayfieldWhenHealthLow", "KeyOverlay",
    "ScoreDisplayMode", "IncreaseFirstObjectVisibility", "PositionalHitsoundsLevel",
    "UIScale", "Scaling",
];

/// Reads an ini file (shared with a running lazer) and keeps ONLY the values of `keys`. `game.ini` holds a login
/// token: every other line is dropped as soon as it is read, and nothing is logged. A missing file is no values.
///
/// lazer: SkinIndexCommand.cs / OffsetsCommand.cs `readIni`: `key=value` per line, both sides trimmed, a line whose `=`
/// is its first character is skipped, the last of two equal keys wins.
fn read_ini_keys(path: &Path, keys: &[&str]) -> Result<std::collections::BTreeMap<String, String>, LibraryError> {
    use std::io::BufRead;
    let mut out = std::collections::BTreeMap::new();
    let file = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(out),
        Err(e) => return Err(LibraryError::io(path, e)),
    };
    let mut reader = std::io::BufReader::new(file);
    let mut raw = Vec::new();
    let mut first = true;
    loop {
        raw.clear();
        if reader.read_until(b'\n', &mut raw).map_err(|e| LibraryError::io(path, e))? == 0 {
            break;
        }
        let line = String::from_utf8_lossy(&raw);
        let line = if std::mem::take(&mut first) { line.trim_start_matches('\u{feff}') } else { &line };
        let line = line.trim_end_matches(['\n', '\r']);
        let Some(eq) = line.find('=').filter(|&eq| eq > 0) else { continue };
        let key = line[..eq].trim();
        if keys.contains(&key) {
            out.insert(key.to_string(), line[eq + 1..].trim().to_string());
        }
    }
    Ok(out)
}

/// The text of the ini file at `path` reduced to the lines of `keys` (`Key = value`, in key order). For callers that parse the
/// values themselves: `game.ini` holds a login token, so the file is streamed line by line and only the wanted keys ever enter
/// memory (see `read_ini_keys`); a missing or unreadable file is no text. Nothing is logged.
pub fn read_ini_allowlisted(path: &Path, keys: &[&str]) -> String {
    use std::fmt::Write;
    let mut text = String::new();
    if let Ok(values) = read_ini_keys(path, keys) {
        for (k, v) in values {
            let _ = writeln!(text, "{k} = {v}");
        }
    }
    text
}

/// One skin of lazer's database.
#[derive(Debug, Clone, PartialEq)]
pub struct LazerSkin {
    /// The skin's id as lazer writes it (lowercase, 8-4-4-4-12).
    pub id: String,
    pub name: String,
    pub creator: String,
    /// lazer's built-in skins.
    pub protected: bool,
    pub delete_pending: bool,
    /// This is the skin `game.ini` selects.
    pub selected: bool,
    /// The type name lazer builds the skin from (`InstantiationInfo`); empty for a skin imported before the field existed.
    pub instantiation: String,
    /// The class part of `instantiation`: `osu.Game.Skinning.LegacySkin` when it is empty.
    pub class: String,
    /// File name in the skin (may contain `/`) and the file's sha256, in list order.
    pub files: Vec<(String, String)>,
}

/// Every skin of lazer's database and the gameplay settings of `game.ini`: what `reference/library/skins.json` holds.
#[derive(Debug, Clone, PartialEq)]
pub struct LazerSkins {
    /// lazer's file store: a file with hash `h` is at `<files_root>/<h[0]>/<h[0..2]>/<h>`.
    pub files_root: PathBuf,
    /// The `Skin` value of `game.ini`.
    pub selected_skin_id: Option<String>,
    /// Whether that id is a skin of the database (a built-in skin that lazer builds without files is not).
    pub selected_skin_found: bool,
    /// The whitelisted `game.ini` values, typed as the oracle writes them: `true`/`false`, a number, or text.
    pub settings: std::collections::BTreeMap<String, serde_json::Value>,
    pub skins: Vec<LazerSkin>,
}

/// A `game.ini` value as a JSON value: a boolean, else a number, else text.
fn setting_value(text: &str) -> serde_json::Value {
    use serde_json::Value;
    let t = text.trim();
    if t.eq_ignore_ascii_case("true") {
        return Value::Bool(true);
    }
    if t.eq_ignore_ascii_case("false") {
        return Value::Bool(false);
    }
    if let Ok(d) = t.parse::<f64>()
        && d.is_finite()
    {
        // The oracle writes 1.0 as `1`, which reads back as an integer.
        return if d.fract() == 0.0 && d.abs() < 9.0e15 { Value::from(d as i64) } else { Value::from(d) };
    }
    Value::String(text.to_string())
}

/// Reads only the names for the settings dropdown, from a temporary copy of `client.realm`.
pub fn read_lazer_skin_names(dir: &Path) -> Result<Vec<String>, LibraryError> {
    let names = read_with(dir, realm::read_skin_names)?;
    if names.is_empty() {
        return Err(LibraryError::Realm { path: dir.join(REALM_FILE), reason: "the database has no skins".into() });
    }
    Ok(names)
}

/// Reads the skins of the lazer data folder `dir` (its `client.realm`, from a temporary copy, and `game.ini`).
///
/// lazer: SkinIndexCommand.cs. Only the keys in the oracle's list are taken from `game.ini`, plus `Skin`.
pub fn read_lazer_skins(dir: &Path) -> Result<LazerSkins, LibraryError> {
    let src = dir.join(REALM_FILE);
    let rows = read_with(dir, realm::read_skins)?;
    let mut keys = SKIN_SETTING_KEYS.to_vec();
    keys.push("Skin");
    let mut ini = read_ini_keys(&dir.join("game.ini"), &keys)?;
    let selected = ini.remove("Skin").filter(|s| !s.is_empty());
    let settings = SKIN_SETTING_KEYS.iter().filter_map(|k| ini.get(*k).map(|v| ((*k).to_string(), setting_value(v)))).collect();
    let mut found = false;
    let mut skins = Vec::with_capacity(rows.len());
    for r in rows {
        let is_selected = selected.as_deref().is_some_and(|s| s.eq_ignore_ascii_case(&r.id));
        found |= is_selected;
        let class = r.instantiation.split(',').next().map_or("", str::trim);
        let class = if class.is_empty() { "osu.Game.Skinning.LegacySkin".to_string() } else { class.to_string() };
        skins.push(LazerSkin {
            id: r.id,
            name: r.name,
            creator: r.creator,
            protected: r.protected,
            delete_pending: r.delete_pending,
            selected: is_selected,
            instantiation: r.instantiation,
            class,
            files: r.files,
        });
    }
    if skins.is_empty() {
        return Err(LibraryError::Realm { path: src, reason: "the database has no skins".into() });
    }
    Ok(LazerSkins { files_root: dir.join("files"), selected_skin_id: selected, selected_skin_found: found, settings, skins })
}

/// One score lazer saved, with the path of its replay file when it has one.
#[derive(Debug, Clone, PartialEq)]
pub struct LazerScore {
    /// MD5 of the difficulty (`BeatmapInfo.MD5Hash`).
    pub beatmap_md5: String,
    /// `Ruleset.OnlineID`: 0 is osu!standard.
    pub ruleset: i64,
    pub total_score: i64,
    pub max_combo: i64,
    /// 0..1
    pub accuracy: f64,
    /// `ScoreInfo.Date`, ms since 1970 UTC.
    pub date_ms: Option<i64>,
    pub username: String,
    /// `ScoreInfo.Mods` as the database keeps it: a JSON list of `{"acronym":..,"settings":{..}}`.
    pub mods_json: String,
    pub statistics_json: String,
    pub maximum_statistics_json: String,
    /// `ScoreRank` as lazer's enum number (0 D, 1 C, 2 B, 3 A, 4 S, 5 SH, 6 X, 7 XH)
    pub rank_int: i64,
    /// The `.osr` replay in lazer's file store (`files/<h[0]>/<h[0..2]>/<hash>`), when the score has one and the file is there.
    pub replay_path: Option<PathBuf>,
}

/// The scores of the lazer data folder `dir` (its `client.realm` from a temporary copy, nothing written), without the ones lazer marked
/// deleted. lazer: `ScoreInfo`, `Score.Files` (the `.osr` is the one named `*.osr`).
pub fn read_lazer_scores(dir: &Path) -> Result<Vec<LazerScore>, LibraryError> {
    let rows = read_with(dir, realm::read_scores)?;
    let root = dir.join("files");
    Ok(rows
        .into_iter()
        .filter(|r| !r.delete_pending)
        .map(|r| {
            let replay_path = r
                .files
                .iter()
                .find(|(n, _)| n.to_ascii_lowercase().ends_with(".osr"))
                .and_then(|(_, h)| crate::lazer::hash_path(&root, h).ok())
                .filter(|p| p.is_file());
            LazerScore {
                beatmap_md5: r.beatmap_md5,
                ruleset: r.ruleset,
                total_score: r.total_score,
                max_combo: r.max_combo,
                accuracy: r.accuracy,
                date_ms: r.date_ms,
                username: r.username,
                mods_json: r.mods_json,
                statistics_json: r.statistics_json,
                maximum_statistics_json: r.maximum_statistics_json,
                rank_int: r.rank_int,
                replay_path,
            }
        })
        .collect())
}

/// One of the user's mod presets in lazer (`ModPreset`).
#[derive(Debug, Clone, PartialEq)]
pub struct LazerModPreset {
    pub name: String,
    pub description: String,
    /// `ModsJson`: a JSON list of `APIMod` (`{"acronym": "DT", "settings": {...}}`)
    pub mods_json: String,
}

/// The mod presets of the lazer data folder `dir` for the ruleset with `ruleset_short_name` (`osu`), by name, soft-deleted ones left out.
/// Read-only: from a temporary copy of `client.realm`.
///
/// lazer: osu.Game/Overlays/Mods/ModPresetColumn.cs (`rulesetChanged`: `Ruleset.ShortName == $0 && DeletePending == false`, `OrderBy(Name)`)
pub fn read_lazer_mod_presets(dir: &Path, ruleset_short_name: &str) -> Result<Vec<LazerModPreset>, LibraryError> {
    let rows = read_with(dir, realm::read_mod_presets)?;
    let mut out: Vec<LazerModPreset> = rows
        .into_iter()
        .filter(|r| !r.delete_pending && r.ruleset == ruleset_short_name)
        .map(|r| LazerModPreset { name: r.name, description: r.description, mods_json: r.mods_json })
        .collect();
    out.sort_by_cached_key(|p| p.name.to_lowercase());
    Ok(out)
}

/// Every setting of lazer that shifts timing: what `reference/library/offsets.json` holds.
#[derive(Debug, Clone, PartialEq)]
pub struct LazerOffsets {
    /// `AudioOffset` of `game.ini` (0 when the key is missing).
    pub global_audio_offset_ms: f64,
    pub global_audio_offset_in_game_ini: bool,
    pub adjust_beatmap_offset_automatically: bool,
    /// `AudioUseExperimentalWasapi` of `framework.ini`; lazer turns it on unless the file says otherwise.
    pub audio_use_experimental_wasapi: bool,
    /// lazer: FramedBeatmapClock.updatePlatformOffset: Windows 15, minus 25 with experimental WASAPI.
    pub platform_offset_ms_windows: f64,
    pub beatmap_count: usize,
    pub beatmaps_with_user_settings: usize,
    pub online_offset_available: bool,
    /// Difficulty md5 to `BeatmapInfo.UserSettings.Offset`, non-zero only.
    pub beatmap_user_offsets_ms: std::collections::BTreeMap<String, f64>,
    /// Difficulty md5 to the set's online offset, non-zero only.
    pub set_online_offsets_ms: std::collections::BTreeMap<String, f64>,
}

/// Reads the offsets of the lazer data folder `dir` (`client.realm` from a temporary copy, `game.ini`, `framework.ini`).
///
/// lazer: OffsetsCommand.cs. Only `AudioOffset` and `AutomaticallyAdjustBeatmapOffset` are taken from `game.ini` and
/// only `AudioUseExperimentalWasapi` from `framework.ini`. A value that does not parse is an error (as in the oracle).
pub fn read_lazer_offsets(dir: &Path) -> Result<LazerOffsets, LibraryError> {
    let src = dir.join(REALM_FILE);
    let rows = read_with(dir, realm::read_offsets)?;
    let game = read_ini_keys(&dir.join("game.ini"), &["AudioOffset", "AutomaticallyAdjustBeatmapOffset"])?;
    let framework = read_ini_keys(&dir.join("framework.ini"), &["AudioUseExperimentalWasapi"])?;
    let bad = |what: &str| LibraryError::Realm { path: src.clone(), reason: format!("{what} in game.ini or framework.ini does not parse") };
    let parse_bool = |t: &str| match t.trim().to_ascii_lowercase().as_str() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    };
    let global = match game.get("AudioOffset") {
        Some(g) => g.trim().parse::<f64>().map_err(|_| bad("AudioOffset"))?,
        None => 0.0,
    };
    let auto = match game.get("AutomaticallyAdjustBeatmapOffset") {
        Some(a) => parse_bool(a).ok_or_else(|| bad("AutomaticallyAdjustBeatmapOffset"))?,
        None => false,
    };
    let experimental = match framework.get("AudioUseExperimentalWasapi") {
        Some(e) => parse_bool(e).ok_or_else(|| bad("AudioUseExperimentalWasapi"))?,
        None => true,
    };
    Ok(LazerOffsets {
        global_audio_offset_ms: global,
        global_audio_offset_in_game_ini: game.contains_key("AudioOffset"),
        adjust_beatmap_offset_automatically: auto,
        audio_use_experimental_wasapi: experimental,
        platform_offset_ms_windows: 15.0 + if experimental { -25.0 } else { 0.0 },
        beatmap_count: rows.beatmap_count,
        beatmaps_with_user_settings: rows.with_user_settings,
        online_offset_available: rows.online_available,
        beatmap_user_offsets_ms: rows.user,
        set_online_offsets_ms: rows.online,
    })
}

/// lazer's default data folder: `%APPDATA%\osu` on Windows, `~/Library/Application Support/osu` on macOS,
/// `$XDG_DATA_HOME/osu` or `~/.local/share/osu` elsewhere.
fn default_data_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        return std::env::var_os("APPDATA").filter(|a| !a.is_empty()).map(|a| PathBuf::from(a).join("osu"));
    }
    if cfg!(target_os = "macos") {
        return std::env::var_os("HOME").filter(|h| !h.is_empty()).map(|h| PathBuf::from(h).join("Library").join("Application Support").join("osu"));
    }
    // XDG: an empty or relative value is invalid and ignored (the XDG basedir spec).
    if let Some(x) = std::env::var_os("XDG_DATA_HOME").filter(|x| !x.is_empty()).map(PathBuf::from).filter(|x| x.is_absolute()) {
        return Some(x.join("osu"));
    }
    std::env::var_os("HOME").filter(|h| !h.is_empty()).map(|h| PathBuf::from(h).join(".local").join("share").join("osu"))
}

/// The custom data folder lazer was told to use: `FullPath = <folder>` in `storage.ini` of the default folder
/// (lazer: osu.Game/Configuration/StorageConfigManager.cs, osu.Game/IO/OsuStorage.cs).
fn custom_path(default_dir: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(default_dir.join("storage.ini")).ok()?;
    text.lines().find_map(|line| {
        let (k, v) = line.split_once('=')?;
        let v = v.trim();
        // Separators normalised: a `storage.ini` written on Windows names its folder with backslashes.
        (k.trim() == "FullPath" && !v.is_empty()).then(|| PathBuf::from(v.replace('\\', "/")))
    })
}

/// The lazer data folder that holds a `client.realm`, given lazer's default folder `default_dir`: the custom folder
/// named by its `storage.ini` when that has a `client.realm`, else `default_dir` itself when it has one.
pub fn lazer_data_dir_in(default_dir: &Path) -> Option<PathBuf> {
    if let Some(c) = custom_path(default_dir)
        && c.join(REALM_FILE).is_file()
    {
        return Some(c);
    }
    default_dir.join(REALM_FILE).is_file().then(|| default_dir.to_path_buf())
}

/// The folder of this PC's lazer data (`client.realm` and `files/`): a custom location from `storage.ini` or the
/// default one. `None` when lazer has not been run here. Nothing is opened but `storage.ini` and the folder listing.
pub fn find_lazer_data_dir() -> Option<PathBuf> {
    // `OSU_RS_NO_LAZER=1`: act as on a PC that never had lazer (tests, trying the first launch).
    if std::env::var_os("OSU_RS_NO_LAZER").is_some_and(|v| !v.is_empty() && v != "0") {
        return None;
    }
    lazer_data_dir_in(&default_data_dir()?)
}

#[cfg(test)]
mod tests {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/test-support/skip.rs"));
    use super::*;
    use crate::lazer::load_index;

    fn copies_here() -> usize {
        let prefix = format!("osu-rs-realm-{}-", std::process::id());
        std::fs::read_dir(std::env::temp_dir())
            .unwrap()
            .filter(|e| e.as_ref().is_ok_and(|e| e.file_name().to_string_lossy().starts_with(&prefix)))
            .count()
    }

    #[test]
    fn storage_ini_names_a_custom_folder_only_when_it_holds_a_database() {
        let tmp = tempfile::tempdir().unwrap();
        let default = tmp.path().join("osu");
        let custom = tmp.path().join("elsewhere");
        std::fs::create_dir_all(&default).unwrap();
        std::fs::create_dir_all(&custom).unwrap();
        assert_eq!(lazer_data_dir_in(&default), None, "no database anywhere");
        std::fs::write(default.join("client.realm"), b"x").unwrap();
        assert_eq!(lazer_data_dir_in(&default), Some(default.clone()));
        std::fs::write(default.join("storage.ini"), format!("FullPath = {}\r\n", custom.display())).unwrap();
        assert_eq!(lazer_data_dir_in(&default), Some(default.clone()), "the custom folder has no database yet");
        std::fs::write(custom.join("client.realm"), b"y").unwrap();
        assert_eq!(lazer_data_dir_in(&default), Some(custom.clone()));
        std::fs::write(default.join("storage.ini"), "FullPath = \n").unwrap();
        assert_eq!(lazer_data_dir_in(&default), Some(default), "an empty FullPath means the default folder");
    }

    #[test]
    fn temp_cleanup_only_removes_abandoned_realm_copies() {
        let temp = tempfile::tempdir().unwrap();
        let copy = |name: &str| {
            let dir = temp.path().join(name);
            std::fs::create_dir(&dir).unwrap();
            let file = dir.join(REALM_FILE);
            std::fs::write(&file, b"sample").unwrap();
            file
        };
        let old = copy("osu-rs-realm-42-abc");
        let lone = copy("osu-rs-realm-42-def");
        let live = copy("osu-rs-realm-43-abc");
        let other = copy("other-42-abc");
        let malformed = copy("osu-rs-realm-42-not-a-copy");
        let extra = old.with_file_name("keep");
        std::fs::write(&extra, b"keep").unwrap();

        clean_temp_copies(temp.path(), |pid| pid == 42);
        assert!(old.exists());
        assert!(!lone.parent().unwrap().exists());
        assert!(extra.exists());
        for file in [live, other, malformed] {
            assert!(file.exists());
        }
    }

    #[test]
    fn a_file_that_is_not_a_realm_is_an_error_and_the_copy_is_gone() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("client.realm"), vec![7u8; 4096]).unwrap();
        let e = load(tmp.path()).expect_err("not a realm file");
        assert!(matches!(e, LibraryError::Realm { .. }), "{e}");
        assert_eq!(copies_here(), 0, "the temporary copy is removed");
        assert_eq!(std::fs::read(tmp.path().join("client.realm")).unwrap(), vec![7u8; 4096], "the source is untouched");
    }

    /// A damaged file is an error or a different library, never a panic or a runaway allocation: the real file cut short
    /// at many lengths and with bytes overwritten at many places.
    #[test]
    #[cfg_attr(not(windows), ignore = "needs the user's lazer data folder (client.realm), which only exists on the Windows PC; without it the test's skipped! guard fails")]
    fn a_damaged_database_does_not_panic() {
        let Some(data) = std::env::var_os("OSU_REALM_ORACLE_DATA").map(PathBuf::from).or_else(find_lazer_data_dir) else {
            skipped!("no lazer data folder");
            return;
        };
        let good = snapshot(&data).expect("snapshot");
        assert!(realm::read(&good).is_ok());
        let mut failed = 0usize;
        for i in 0..32u64 {
            let cut = (good.len() as u64 * i / 32) as usize;
            failed += usize::from(realm::read(&good[..cut]).is_err());
        }
        // A tiny xorshift: the same damage on every run.
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = move || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let mut bad = good.clone();
        for round in 0..100 {
            let n = 1 + (next() % 8) as usize;
            let saved: Vec<(usize, u8)> = (0..n)
                .map(|_| {
                    // Half the damage lands in the first 8 MB (the structure), half anywhere.
                    let span = if next() % 2 == 0 { good.len().min(8 << 20) } else { good.len() };
                    let at = (next() % span as u64) as usize;
                    let old = bad[at];
                    bad[at] = (next() & 0xFF) as u8;
                    (at, old)
                })
                .collect();
            failed += usize::from(realm::read(&bad).is_err());
            for (at, old) in saved.into_iter().rev() {
                bad[at] = old;
            }
            assert_eq!(bad[..4096], good[..4096], "round {round}");
        }
        eprintln!("damaged reads that were errors: {failed} of 132");
        assert!(failed > 0, "the damage never mattered: the test proves nothing");
    }

    #[test]
    fn ini_reading_keeps_only_the_named_keys() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("game.ini");
        std::fs::write(&p, "\u{feff}Token = SECRET-VALUE\r\nAudioOffset = -3.5 \r\n=x\r\n  Skin=abc  \nAudioOffset=4\nnoequals\nToken2=SECRET\n").unwrap();
        let got = read_ini_keys(&p, &["AudioOffset", "Skin"]).unwrap();
        assert_eq!(got.len(), 2, "{:?}", got.keys().collect::<Vec<_>>());
        assert_eq!(got["AudioOffset"], "4", "the later of two equal keys wins");
        assert_eq!(got["Skin"], "abc");
        assert!(read_ini_keys(&tmp.path().join("none.ini"), &["Skin"]).unwrap().is_empty(), "a missing file is no values");
    }

    #[test]
    fn the_allowlisted_text_has_the_wanted_lines_and_never_the_token() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("game.ini");
        std::fs::write(&p, "Token = SECRET-VALUE\r\nHitsoundVolume = 0.5\r\nTokenExpiry=SECRET\nVersion=2026.1203.0-lazer\n").unwrap();
        let text = read_ini_allowlisted(&p, &["HitsoundVolume", "Version"]);
        assert_eq!(text, "HitsoundVolume = 0.5\nVersion = 2026.1203.0-lazer\n");
        assert!(!text.contains("SECRET"));
        assert_eq!(read_ini_allowlisted(&tmp.path().join("none.ini"), &["Skin"]), "");
    }

    #[test]
    fn setting_values_are_typed_as_the_oracle_writes_them() {
        use serde_json::Value;
        assert_eq!(setting_value("True"), Value::Bool(true));
        assert_eq!(setting_value("false"), Value::Bool(false));
        assert_eq!(setting_value("1"), Value::from(1));
        assert_eq!(setting_value("0.69"), Value::from(0.69));
        assert_eq!(setting_value("-2"), Value::from(-2));
        assert_eq!(setting_value("Always"), Value::String("Always".into()));
        assert_eq!(setting_value("NaN"), Value::String("NaN".into()), "JSON has no NaN");
    }

    /// `files` of a skin in file order, duplicates kept.
    #[derive(Debug, Default, PartialEq)]
    struct OrderedFiles(Vec<(String, String)>);

    impl<'de> serde::Deserialize<'de> for OrderedFiles {
        fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            struct V;
            impl<'de> serde::de::Visitor<'de> for V {
                type Value = OrderedFiles;
                fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    f.write_str("a map")
                }
                fn visit_map<A: serde::de::MapAccess<'de>>(self, mut m: A) -> Result<Self::Value, A::Error> {
                    let mut v = Vec::new();
                    while let Some(kv) = m.next_entry::<String, String>()? {
                        v.push(kv);
                    }
                    Ok(OrderedFiles(v))
                }
            }
            d.deserialize_map(V)
        }
    }

    #[derive(serde::Deserialize)]
    struct OracleSkin {
        id: String,
        name: String,
        creator: String,
        protected: bool,
        delete_pending: bool,
        selected: bool,
        instantiation: String,
        class: String,
        files: OrderedFiles,
    }

    #[derive(serde::Deserialize)]
    struct OracleSkins {
        files_root: PathBuf,
        selected_skin_id: Option<String>,
        selected_skin_found: bool,
        settings: std::collections::BTreeMap<String, serde_json::Value>,
        skins: Vec<OracleSkin>,
    }

    fn oracle_inputs(env_var: &str, rel: &str) -> Option<(PathBuf, PathBuf)> {
        let file = std::env::var_os(env_var).map_or_else(|| crate::manifest_dir().join("../..").join(rel), PathBuf::from);
        let data = std::env::var_os("OSU_REALM_ORACLE_DATA").map(PathBuf::from).or_else(find_lazer_data_dir);
        let data = data.filter(|_| file.is_file());
        if data.is_none() {
            skipped!("no lazer data folder or no {}", file.display());
        }
        data.map(|d| (d, file))
    }

    /// The user's own database (read through the temporary copy) opens and lists its osu!standard mod presets without an error. Not compared
    /// with the oracle: no oracle command lists presets, so what the reader returns is STRONG (the schema was read from lazer's source) only.
    #[test]
    #[cfg_attr(not(windows), ignore = "needs the user's lazer data folder (client.realm), which only exists on the Windows PC; without it the test's skipped! guard fails")]
    fn mod_presets_of_the_real_database_read() {
        let Some(data) = find_lazer_data_dir() else {
            skipped!("no lazer data folder");
            return;
        };
        let presets = read_lazer_mod_presets(&data, "osu").expect("the presets read");
        eprintln!("{} osu!standard mod presets: {:?}", presets.len(), presets.iter().map(|p| (&p.name, &p.mods_json)).collect::<Vec<_>>());
        for p in &presets {
            assert!(p.mods_json.is_empty() || p.mods_json.starts_with('['), "the mods are a JSON list: {}", p.mods_json);
        }
    }

    /// PROVEN against the oracle: the skins and `game.ini` settings read in Rust equal what the C# `skin-index` command
    /// wrote to `reference/library/skins.json` from the same database. `OSU_REALM_ORACLE_SKINS` names a freshly
    /// written file elsewhere.
    #[test]
    #[cfg_attr(not(windows), ignore = "needs the user's lazer data folder (client.realm), which only exists on the Windows PC; without it the test's skipped! guard fails")]
    fn skins_match_the_oracle_skin_index_field_by_field() {
        let Some((data, file)) = oracle_inputs("OSU_REALM_ORACLE_SKINS", "reference/library/skins.json") else { return };
        let want: OracleSkins = serde_json::from_slice(&std::fs::read(&file).unwrap()).expect("the oracle skin index parses");
        let t = std::time::Instant::now();
        let got = read_lazer_skins(&data).expect("the Rust reader reads the skins");
        eprintln!("skins read in {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(read_lazer_skin_names(&data).unwrap(), got.skins.iter().map(|s| s.name.clone()).collect::<Vec<_>>());

        let mut n = 0usize;
        let mut first: Vec<String> = Vec::new();
        let mut note = |s: String| {
            n += 1;
            if first.len() < 40 {
                first.push(s);
            }
        };
        if want.files_root != got.files_root {
            eprintln!("note: files root differs: oracle {:?} rust {:?}", want.files_root, got.files_root);
        }
        if want.selected_skin_id != got.selected_skin_id {
            note(format!("selected_skin_id: oracle {:?} rust {:?}", want.selected_skin_id, got.selected_skin_id));
        }
        if want.selected_skin_found != got.selected_skin_found {
            note(format!("selected_skin_found: oracle {} rust {}", want.selected_skin_found, got.selected_skin_found));
        }
        if want.settings != got.settings {
            note(format!("settings: oracle {:?} rust {:?}", want.settings, got.settings));
        }
        if want.skins.len() != got.skins.len() {
            note(format!("skin count: oracle {} rust {}", want.skins.len(), got.skins.len()));
        }
        let mut files = 0usize;
        for (i, (w, g)) in want.skins.iter().zip(&got.skins).enumerate() {
            macro_rules! cmp {
                ($f:ident) => {
                    if w.$f != g.$f {
                        note(format!("skin {i} ({:?}) {}: oracle {:?} rust {:?}", w.name, stringify!($f), w.$f, g.$f));
                    }
                };
            }
            cmp!(id);
            cmp!(name);
            cmp!(creator);
            cmp!(protected);
            cmp!(delete_pending);
            cmp!(selected);
            cmp!(instantiation);
            cmp!(class);
            files += g.files.len();
            if w.files.0 != g.files {
                note(format!("skin {i} ({:?}) files: oracle {} rust {} entries, or different ones", w.name, w.files.0.len(), g.files.len()));
            }
        }
        eprintln!("compared {} skins, {files} files, {} settings: {n} mismatches", got.skins.len(), got.settings.len());
        assert_eq!(n, 0, "{n} mismatches, first ones:\n{}", first.join("\n"));
        assert!(!got.skins.is_empty());
    }

    /// PROVEN against the oracle: the offsets read in Rust equal what the C# `offsets` command wrote to
    /// `reference/library/offsets.json`. `OSU_REALM_ORACLE_OFFSETS` names a freshly written file elsewhere.
    #[test]
    #[cfg_attr(not(windows), ignore = "needs the user's lazer data folder (client.realm), which only exists on the Windows PC; without it the test's skipped! guard fails")]
    fn offsets_match_the_oracle_offsets_field_by_field() {
        let Some((data, file)) = oracle_inputs("OSU_REALM_ORACLE_OFFSETS", "reference/library/offsets.json") else { return };
        let want: serde_json::Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).expect("the oracle offsets parse");
        let t = std::time::Instant::now();
        let got = read_lazer_offsets(&data).expect("the Rust reader reads the offsets");
        eprintln!("offsets read in {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);

        let mut n = 0usize;
        let mut first: Vec<String> = Vec::new();
        let mut note = |s: String| {
            n += 1;
            if first.len() < 40 {
                first.push(s);
            }
        };
        let num = |k: &str| want[k].as_f64().unwrap_or_else(|| panic!("no number {k}"));
        let flag = |k: &str| want[k].as_bool().unwrap_or_else(|| panic!("no bool {k}"));
        let count = |k: &str| want[k].as_u64().unwrap_or_else(|| panic!("no count {k}")) as usize;
        let mut check = |what: &str, w: String, g: String| {
            if w != g {
                note(format!("{what}: oracle {w} rust {g}"));
            }
        };
        check("global_audio_offset_ms", num("global_audio_offset_ms").to_string(), got.global_audio_offset_ms.to_string());
        let source = want["global_audio_offset_source"].as_str().unwrap();
        check("global_audio_offset_source", (source == "game.ini AudioOffset").to_string(), got.global_audio_offset_in_game_ini.to_string());
        check("adjust_beatmap_offset_automatically", flag("adjust_beatmap_offset_automatically").to_string(), got.adjust_beatmap_offset_automatically.to_string());
        check("audio_use_experimental_wasapi", flag("audio_use_experimental_wasapi").to_string(), got.audio_use_experimental_wasapi.to_string());
        check("platform_offset_ms_windows", num("platform_offset_ms_windows").to_string(), got.platform_offset_ms_windows.to_string());
        check("beatmap_count", count("beatmap_count").to_string(), got.beatmap_count.to_string());
        check("beatmaps_with_user_settings", count("beatmaps_with_user_settings").to_string(), got.beatmaps_with_user_settings.to_string());
        check("online_offset_available", flag("online_offset_available").to_string(), got.online_offset_available.to_string());
        for (key, have) in [("beatmap_user_offsets_ms", &got.beatmap_user_offsets_ms), ("set_online_offsets_ms", &got.set_online_offsets_ms)] {
            let w: std::collections::BTreeMap<String, f64> =
                want[key].as_object().unwrap().iter().map(|(k, v)| (k.clone(), v.as_f64().unwrap())).collect();
            // Compared as text: the doubles are bit-exact (shortest round-trip text).
            let a = format!("{w:?}");
            let b = format!("{have:?}");
            if a != b {
                let diff = w.iter().filter(|(k, v)| have.get(*k).map(|x| x.to_bits()) != Some(v.to_bits())).count() + have.keys().filter(|k| !w.contains_key(*k)).count();
                note(format!("{key}: oracle {} entries, rust {}, {diff} differ", w.len(), have.len()));
            }
        }
        eprintln!(
            "offsets: global {} ms, platform {} ms, {} difficulties, {} with user settings, {} user offsets, {} online offsets: {n} mismatches",
            got.global_audio_offset_ms,
            got.platform_offset_ms_windows,
            got.beatmap_count,
            got.beatmaps_with_user_settings,
            got.beatmap_user_offsets_ms.len(),
            got.set_online_offsets_ms.len()
        );
        assert_eq!(n, 0, "{n} mismatches, first ones:\n{}", first.join("\n"));
    }

    /// PROVEN against lazer's own stored values: for every 4th difficulty of this PC's library, the header parser (what imported and stable
    /// sets get their AR/CS/OD/HP from) gives the numbers `client.realm` stores for the same `.osu` file.
    #[test]
    #[cfg_attr(not(windows), ignore = "needs the user's lazer data folder (client.realm), which only exists on the Windows PC; without it the test's skipped! guard fails")]
    fn the_header_parser_gives_the_difficulty_settings_lazer_stored() {
        let Some(data) = find_lazer_data_dir() else {
            skipped!("no lazer data folder");
            return;
        };
        let loaded = load(&data).expect("the Rust reader loads client.realm");
        let (mut checked, mut bad) = (0usize, Vec::new());
        for (i, (d, file)) in loaded.sets.iter().flat_map(|s| s.difficulties.iter().enumerate().filter_map(|(n, d)| Some((d, s.osu_files.get(s, n)?)))).enumerate() {
            if i % 4 != 0 {
                continue;
            }
            let path = crate::lazer::hash_path(&loaded.root, &file).expect("hash path");
            let h = crate::osu_header::parse(&std::fs::read(&path).expect("the .osu file"));
            checked += 1;
            let (a, b) = ([h.approach_rate, h.circle_size, h.overall_difficulty, h.drain_rate], [d.approach_rate, d.circle_size, d.overall_difficulty, d.drain_rate]);
            if a != b && bad.len() < 20 {
                bad.push(format!("{} [{}]: header {a:?}, stored {b:?}", path.display(), d.name));
            }
        }
        eprintln!("header parser vs stored AR/CS/OD/HP: {checked} files, {} shown mismatches", bad.len());
        assert!(checked > 100 && bad.is_empty(), "{checked} files, mismatches:\n{}", bad.join("\n"));
    }

    /// PROVEN against the oracle: the pure-Rust reader of this PC's `client.realm` gives exactly what the C# tool wrote to
    /// `reference/library/index.json` from the same database. Skipped (with a message) when either is missing: both are
    /// local data. `OSU_REALM_ORACLE_INDEX` names a freshly written index elsewhere, `OSU_REALM_ORACLE_DATA` another
    /// data folder.
    #[test]
    #[cfg_attr(not(windows), ignore = "needs the user's lazer data folder (client.realm), which only exists on the Windows PC; without it the test's skipped! guard fails")]
    fn matches_the_oracle_index_field_by_field() {
        let Some((data, index)) = oracle_inputs("OSU_REALM_ORACLE_INDEX", "reference/library/index.json") else { return };
        let want = load_index(&index).expect("the oracle index loads");
        let t = std::time::Instant::now();
        let got = load(&data).expect("the Rust reader loads client.realm");
        eprintln!("realm read: {} sets in {:.1} ms", got.sets.len(), t.elapsed().as_secs_f64() * 1000.0);

        let mut mismatches: Vec<String> = Vec::new();
        let mut count = 0usize;
        let mut note = |s: String| {
            count += 1;
            if mismatches.len() < 50 {
                mismatches.push(s);
            }
        };
        if want.sets.len() != got.sets.len() {
            note(format!("set count: oracle {} rust {}", want.sets.len(), got.sets.len()));
        }
        for (i, (w, g)) in want.sets.iter().zip(&got.sets).enumerate() {
            macro_rules! cmp {
                ($f:ident) => {
                    if w.$f != g.$f {
                        note(format!("set {i} ({:?}) {}: oracle {:?} rust {:?}", w.title, stringify!($f), w.$f, g.$f));
                    }
                };
            }
            cmp!(title);
            cmp!(title_unicode);
            cmp!(artist);
            cmp!(artist_unicode);
            cmp!(creator);
            cmp!(online_id);
            cmp!(date_added_ms);
            cmp!(tags);
            cmp!(song_source);
            cmp!(user_tags);
            cmp!(files);
            cmp!(osu_files);
            if w.difficulties.len() != g.difficulties.len() {
                note(format!("set {i} difficulty count: oracle {} rust {}", w.difficulties.len(), g.difficulties.len()));
            }
            for (j, (wd, gd)) in w.difficulties.iter().zip(g.difficulties.iter()).enumerate() {
                macro_rules! dcmp {
                    ($f:ident) => {
                        // Compared as debug text: the doubles are bit-exact (shortest round-trip text) and NaN equals NaN.
                        if format!("{:?}", wd.$f) != format!("{:?}", gd.$f) {
                            note(format!("set {i} diff {j} ({:?}) {}: oracle {:?} rust {:?}", wd.name, stringify!($f), wd.$f, gd.$f));
                        }
                    };
                }
                dcmp!(name);
                dcmp!(audio_file);
                dcmp!(background_file);
                dcmp!(length_ms);
                dcmp!(bpm);
                dcmp!(star_rating);
                dcmp!(md5);
                dcmp!(last_played_ms);
                dcmp!(preview_time_ms);
                dcmp!(approach_rate);
                dcmp!(circle_size);
                dcmp!(overall_difficulty);
                dcmp!(drain_rate);
            }
        }
        if want.collections.len() != got.collections.len() {
            note(format!("collection count: oracle {} rust {}", want.collections.len(), got.collections.len()));
        }
        for (i, (w, g)) in want.collections.iter().zip(&got.collections).enumerate() {
            if w.name != g.name || w.md5s != g.md5s || (!w.id.is_empty() && w.id != g.id) {
                note(format!("collection {i}: oracle {:?} rust {:?}", w, g));
            }
        }
        if want.root != got.root {
            eprintln!("note: files root differs: oracle {:?} rust {:?}", want.root, got.root);
        }
        let diffs: usize = got.sets.iter().map(|s| s.difficulties.len()).sum();
        eprintln!("compared {} sets, {diffs} difficulties, {} collections: {count} mismatches", got.sets.len(), got.collections.len());
        if count != 0
            && let Ok(bytes) = std::fs::read(&index)
            && let Ok(raw) = serde_json::from_slice::<serde_json::Value>(&bytes)
            && let Some(sets) = raw["sets"].as_array()
            && sets.iter().any(|set| set.get("title_unicode").is_none() || set.get("artist_unicode").is_none())
        {
            eprintln!("{} is missing title_unicode or artist_unicode.", index.display());
            eprintln!("Rebuild lazer-oracle, run library-index on the same library and point OSU_REALM_ORACLE_INDEX at the new JSON.");
        }
        assert_eq!(count, 0, "{count} mismatches, first ones:\n{}", mismatches.join("\n"));
    }
}
