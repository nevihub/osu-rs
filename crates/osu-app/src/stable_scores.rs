//! The scores of the player's osu! stable, listed beside the plays osu-rs saved and the player's lazer scores.
//!
//! Read once per run on a thread of its own, from `<stable install>\Data\r\*.osr` in place (read only; nothing there is
//! written, moved or locked): the records are kept in memory only ([`crate::scores::import_stable`], a slot of its own so
//! neither imported source replaces the other) and their replay paths are registered for "watch replay"
//! ([`crate::replays::register_stable`]).
//!
//! lazer: `LegacyScoreImporter.GetStableImportPaths` - the files of `Data\r` whose extension matches a handled extension
//! case-insensitively (`ScoreImporter.HandledExtensions` is `.osr` only); it does not read stable's `scores.db`.
//! STRONG (read in `reference/upstream/osu/osu.Game/Database/LegacyScoreImporter.cs` lines 15-25 and
//! `osu.Game/Scoring/ScoreImporter.cs` line 27; no oracle run proves it here).
//!
//! Refusals follow `ScoreImporter.CreateModel` + `LegacyScoreDecoder.Parse`:
//! - a replay whose beatmap hash is not in the library: the decoder throws `BeatmapNotFoundException` when
//!   `GetBeatmap` returns a `DummyWorkingBeatmap` (`LegacyScoreDecoder.Parse` lines 66-69), and `CreateModel` catches
//!   it and returns null (lines 54-67 there). Here the library is the one this program opened.
//! - a file that does not parse: `CreateModel` catches any other exception and returns null (lines 68-72 there).
//!   Here it is skipped and counted, with one summary line to the log, never one line per file.
//! - another ruleset: lazer imports those too (the decoder takes any ruleset byte, line 50), but this program plays
//!   osu!standard only and `osu_replay::Osr::decode` refuses the rest, so they are refused (and counted) here.
//!
//! Duplicates across the saved plays, the lazer-imported and the stable-imported copies are listed once by
//! [`crate::scores`] (see the `shortcut:` there): lazer keys a score by the SHA-256 of its `.osr` file
//! (`ScoreImporter.HashableFileTypes`, `RealmArchiveModelImporter.ComputeHash`/`CheckForExisting`), which a stable
//! file and another program's copy of the same play do not share.
//!
//! Listing reads the header only ([`Osr::decode_header`] on a bounded prefix of the file): for a stable-written file every field a listed
//! score needs - map, counts, score, combo, mods, health text, date - is before the compressed data, so a file with damaged compressed
//! data still lists and fails only when it is watched in full. A lazer-written file (version >= `FIRST_LAZER_VERSION`) is the exception: its
//! mods with settings and its rank live in the compressed `LegacyReplaySoloScoreInfo` after the frames, and a listed
//! score here takes those too (its `mods`, `mod_specs`, `rate` and `rank`), so those files - not expected in `Data\r` - take the full decode
//! for listing. The tick counts are not in an `.osr` either (kept 0, as in the dropped-replay import in `dropped.rs`).
//!
//! A stable-written replay's listed score is lazers converted standardised score, not stable's score v1: lazer marks such a file
//! `IsLegacyScore` (version < `FIRST_LAZER_VERSION`, `LegacyScoreDecoder.cs:57`) and converts it on import
//! (`osu_pp::standardised_from_legacy`). The conversion runs on this listing's background thread ([`start`]), one prepared
//! [`osu_pp::LegacyScoreConverter`] per map, parsing and simulating each map once per Easy/Hard Rock variant. A replay whose
//! conversion fails - its map's bytes unreadable, empty, Target Practice, a negative result - is refused and counted, never
//! listed with its raw total (lazer throws in `StandardisedScoreMigrationTools.UpdateFromLegacy` and the import refuses it).

use crate::dropped::RecordError;
use crate::scores::ScoreRecord;
use osu_library::{DifficultyRef, Library, SetId};
use osu_replay::{Osr, OsrError, OsrHeader};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The names of one difficulty for a listed score: "Artist - Title [Difficulty]", the difficulty's name, the set id.
pub type Names = (String, String, Option<u64>);

/// What one pass over a `Data\r` folder found.
#[derive(Debug, Default)]
pub struct Loaded {
    /// The osu!standard scores whose map is in the library, in file order.
    pub records: Vec<ScoreRecord>,
    /// Their replay files by (difficulty md5, date ms): the files stay where they are.
    pub replays: HashMap<(String, i64), PathBuf>,
    /// Files that could not be read as a replay (torn, damaged, or mods this game cannot set up).
    pub skipped: usize,
    /// Stable-written replays refused because their score could not be converted to lazers standardised score
    /// (the map's bytes unreadable or empty, Target Practice, a negative result): never listed with the raw total.
    pub conversion_failed: usize,
    /// Replays of maps that are not in the library.
    pub unknown_map: usize,
    /// Replays of another ruleset.
    pub other_ruleset: usize,
    /// Map parses/simulations the conversions of this pass needed: one per distinct map and Easy/Hard Rock variant.
    pub map_parses: usize,
}

/// The folder stable keeps its replays in: `<install>\Data\r`.
// lazer: LegacyScoreImporter.ImportFromStablePath
pub fn replay_dir_of(install: &Path) -> PathBuf {
    install.join("Data").join("r")
}

/// Starts reading stable's scores in the background. Test builds read nothing. `args` is the run's own, so the library
/// whose difficulties count as known is the library the menu opens (a named `--index` included).
pub fn start(args: &crate::args::Args) {
    if crate::settings::built_for_tests() {
        return;
    }
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let args = args.clone();
        let _ = std::thread::Builder::new().name("stable-scores".into()).spawn(move || {
            let Some(install) = crate::stable::install() else { return };
            let dir = replay_dir_of(install);
            if !dir.is_dir() {
                return;
            }
            let lib = match crate::loader::open_library(&args) {
                Ok(lib) => lib,
                Err(e) => {
                    crate::diag_warn!("osu-app: stable's scores cannot be listed, the library cannot be opened: {e}");
                    return;
                }
            };
            let names = names_by_md5(&lib);
            let refs = refs_by_md5(&lib);
            // The map bytes of a conversion, read only for maps a stable replay actually names, by the same route as
            // the play loader (`Library::read_osu` of the difficulty with that MD5; the library is read-only here).
            let osu_bytes_of = move |md5: &str| refs.get(&md5.to_ascii_lowercase()).and_then(|r| lib.read_osu(*r).ok());
            let t = std::time::Instant::now();
            let loaded = load(&dir, &names, &osu_bytes_of);
            crate::say!(
                "stable scores: {} osu!standard score(s), {} with a replay, {} unreadable, {} whose score could not be converted, {} for maps not in the library, {} of another ruleset, read in {:.0} ms",
                loaded.records.len(),
                loaded.replays.len(),
                loaded.skipped,
                loaded.conversion_failed,
                loaded.unknown_map,
                loaded.other_ruleset,
                t.elapsed().as_secs_f64() * 1000.0
            );
            crate::replays::register_stable(loaded.replays);
            crate::scores::import_stable(loaded.records);
        });
    });
}

/// Every difficulty of `lib` by its MD5 (lowercase): the names a listed stable score carries.
fn names_by_md5(lib: &Library) -> HashMap<String, Names> {
    let mut out = HashMap::new();
    for set in lib.sets() {
        for d in &set.difficulties {
            let Some(md5) = d.md5.as_deref() else { continue };
            out.entry(md5.to_ascii_lowercase())
                .or_insert_with(|| (format!("{} - {} [{}]", set.artist, set.title, d.name), d.name.clone(), set.online_id));
        }
    }
    out
}

/// Every difficulty of `lib` by its MD5 (lowercase): [`Library::read_osu`] route of a stable replay's conversion.
fn refs_by_md5(lib: &Library) -> HashMap<String, DifficultyRef> {
    let mut out = HashMap::new();
    for (set, s) in lib.sets().iter().enumerate() {
        for (index, d) in s.difficulties.iter().enumerate() {
            let Some(md5) = d.md5.as_deref() else { continue };
            out.entry(md5.to_ascii_lowercase()).or_insert(DifficultyRef { set: SetId(set), index });
        }
    }
    out
}

/// Lists the `.osr` files of `r_dir` whose map is in `names`: one record each, and the file's path by (md5, date) so the
/// replay can be watched from where it is. A missing folder lists nothing. Everything is opened for reading only.
/// `osu_bytes_of(md5)` (lowercase) gives a map's `.osu` bytes for converting a stable-written replay's score; it is
/// called only for a known map's first stable replay (later ones reuse its prepared converter), and `None` refuses
/// that map's stable replays as conversions that failed. The caller is a background thread (see [`start`]):
/// the conversions parse and simulate maps, which must never run on the window thread.
pub fn load(r_dir: &Path, names: &HashMap<String, Names>, osu_bytes_of: &dyn Fn(&str) -> Option<Vec<u8>>) -> Loaded {
    let mut loaded = Loaded::default();
    let Ok(entries) = std::fs::read_dir(r_dir) else { return loaded };
    // lazer: LegacyScoreImporter.GetStableImportPaths: the extension compared case-insensitively.
    let mut paths: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("osr")))
        .collect();
    paths.sort();
    // One prepared converter per map for the whole pass: a map is parsed and simulated once per Easy/Hard Rock
    // variant, however many stable replays of it the folder holds.
    let mut converters: HashMap<String, osu_pp::LegacyScoreConverter> = HashMap::new();
    for path in paths {
        let header = match read_header(&path) {
            Ok(header) => header,
            Err(OsrError::Ruleset(_)) => {
                loaded.other_ruleset += 1;
                continue;
            }
            Err(_) => {
                loaded.skipped += 1;
                continue;
            }
        };
        // lazer: LegacyScoreDecoder.Parse throws BeatmapNotFoundException for a map not in the library;
        // ScoreImporter.CreateModel then refuses the score.
        let Some((title, difficulty, set_id)) = names.get(&header.beatmap_md5.to_ascii_lowercase()) else {
            loaded.unknown_map += 1;
            continue;
        };
        match record_for(&path, header, title.clone(), difficulty.clone(), *set_id, &mut converters, osu_bytes_of) {
            Ok(rec) => {
                loaded.replays.insert((rec.md5.clone(), rec.date_ms), path);
                loaded.records.push(rec);
            }
            Err(RecordError::Conversion(_)) => loaded.conversion_failed += 1,
            Err(RecordError::Message(_)) => loaded.skipped += 1,
        }
    }
    loaded.map_parses = converters.values().map(osu_pp::LegacyScoreConverter::prepared_variants).sum();
    loaded
}

/// How much of each file is read to find its header: a header is about 120 bytes plus the health text, so this
/// covers a real play's health graph; a longer header falls back to reading the whole file (still header only,
/// no decompression).
const HEADER_PREFIX: u64 = 64 * 1024;

/// The header of the replay at `path`, from a bounded prefix when the header fits in it.
fn read_header(path: &Path) -> Result<OsrHeader, OsrError> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).map_err(|e| OsrError::Truncated(format!("{}: {e}", path.display())))?;
    let mut prefix = Vec::new();
    file.by_ref().take(HEADER_PREFIX).read_to_end(&mut prefix).map_err(|e| OsrError::Truncated(format!("{}: {e}", path.display())))?;
    match Osr::decode_header(&prefix) {
        Ok(header) => Ok(header),
        Err(OsrError::Ruleset(ruleset)) => Err(OsrError::Ruleset(ruleset)),
        // fewer than HEADER_PREFIX bytes read means the whole file was read: the header is genuinely torn
        Err(e) if (prefix.len() as u64) < HEADER_PREFIX => Err(e),
        Err(_) => {
            let bytes = std::fs::read(path).map_err(|e| OsrError::Truncated(format!("{}: {e}", path.display())))?;
            Osr::decode_header(&bytes)
        }
    }
}

/// The listed score of one replay: from its header alone for a stable-written file, and from a full decode for a
/// lazer-written one, whose mods with settings and rank live in the compressed `LegacyReplaySoloScoreInfo` the
/// header does not have. Watching a replay always decodes it in full ([`crate::replays::read`]).
/// A stable-written file's score is lazers converted total (see the module docs): `converters` holds the prepared
/// converter of each map converted so far, built from `osu_bytes_of` on first use; a map whose bytes are not
/// available leaves no converter, and its replays are refused as conversions that failed.
fn record_for(
    path: &Path,
    header: OsrHeader,
    title: String,
    difficulty: String,
    set_id: Option<u64>,
    converters: &mut HashMap<String, osu_pp::LegacyScoreConverter>,
    osu_bytes_of: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<ScoreRecord, RecordError> {
    if header.version >= osu_replay::FIRST_LAZER_VERSION {
        let bytes = std::fs::read(path).map_err(|e| RecordError::Message(format!("{}: {e}", path.display())))?;
        let osr = Osr::decode(&bytes).map_err(|e| RecordError::Message(e.to_string()))?;
        crate::dropped::record_of_replay(&osr, title, difficulty, set_id, None)
    } else {
        let md5 = header.beatmap_md5.to_ascii_lowercase();
        if !converters.contains_key(&md5)
            && let Some(bytes) = osu_bytes_of(&md5)
        {
            converters.insert(md5.clone(), osu_pp::LegacyScoreConverter::new(&bytes));
        }
        let converter = converters.get_mut(&md5);
        crate::dropped::record_of_header(header, title, difficulty, set_id, converter)
    }
}
