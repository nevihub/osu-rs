//! The scores of the player's osu! stable, listed beside the plays osu-rs saved and the player's lazer scores.
//!
//! Read once per run on a thread of its own, from `<stable install>\Data\r\*.osr` in place (read only; nothing there is
//! written, moved or locked): the records are kept in memory only ([`crate::scores::import_stable`], a slot of its own so
//! neither imported source replaces the other) and their replay paths are registered for "watch replay"
//! ([`crate::replays::register_stable`]). When the background Songs scan swaps in a library that knows maps
//! this listing refused as unknown, [`relist`] lists the folder again against the new library (the result
//! replaces this one); the two listings never run at once.
//!
//! lazer: `LegacyScoreImporter.GetStableImportPaths` - the files of `Data\r` whose extension matches a handled extension
//! case-insensitively (`ScoreImporter.HandledExtensions` is `.osr` only); it does not read stable's `scores.db`.
//! PROVEN against the oracle command `stable-score-import` (golden `reference/golden/stable-import/score-import.json`,
//! test `tests/it/stable_import_oracle.rs`): the candidates taken (`.OSR` yes, `.txt` no) and the listed score
//! (converted total, combo, counts, date, mods incl. Classic, rank, accuracy) match lazers import exactly, apart
//! from the two kept differences named there (byte-identical copies listed once here; other rulesets refused here).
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
//! for listing. A lazer-written file's tick, tail and maximum counts are in its `LegacyReplaySoloScoreInfo` (read by
//! `dropped::record_of_replay`); a stable-written `.osr` carries none, so those stay 0.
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
use std::sync::Mutex;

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

/// Starts reading stable's scores in the background, against `lib` (the library the menu opened, reused
/// as it is: no second open on this thread). Test builds and runs on a named index (`--index`: tests and
/// fakes) read nothing. The run calls this once, after its library has opened; later library swaps call
/// [`relist`] with the new library.
pub fn start(lib: std::sync::Arc<Library>, named_index: bool) {
    if crate::settings::built_for_tests() || named_index || crate::edition::pure() {
        return;
    }
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| kick(lib));
}

/// Lists stable's scores again against a library swapped in after the background Songs scan (or a
/// dropped `.osz` import) found maps the first listing did not know, so plays on those maps appear
/// without a restart. Off the window thread, and never two listings at once: while one runs, `lib`
/// waits as the pending one (a newer swap replaces it) and the running worker lists it next, its
/// result replacing the first through [`crate::scores::import_stable`] /
/// [`crate::replays::register_stable`]. Test builds and named-index runs list nothing; tests call
/// [`load_for_library`] with paths passed in, as they call [`load`].
pub fn relist(lib: std::sync::Arc<Library>, named_index: bool) {
    if crate::settings::built_for_tests() || named_index || crate::edition::pure() {
        return;
    }
    kick(lib);
}

/// The one listing worker's state: whether it runs, and the newest library it has yet to list.
struct Listing {
    running: bool,
    pending: Option<std::sync::Arc<Library>>,
}

static LISTING: Mutex<Listing> = Mutex::new(Listing { running: false, pending: None });

/// Hands `lib` to the listing worker, starting it if none runs (see [`relist`]).
fn kick(lib: std::sync::Arc<Library>) {
    let spawn = {
        let mut g = LISTING.lock().unwrap_or_else(|e| e.into_inner());
        g.pending = Some(lib);
        if g.running {
            false
        } else {
            g.running = true;
            true
        }
    };
    if !spawn {
        return;
    }
    if let Err(e) = std::thread::Builder::new().name("stable-scores".into()).spawn(worker) {
        LISTING.lock().unwrap_or_else(|e| e.into_inner()).running = false;
        crate::diag_warn!("osu-app: stable's scores cannot be listed, the listing thread could not start: {e}");
    }
}

/// Lists pending libraries one after another until none is left (see [`kick`]).
fn worker() {
    loop {
        let lib = {
            let mut g = LISTING.lock().unwrap_or_else(|e| e.into_inner());
            let lib = g.pending.take();
            if lib.is_none() {
                g.running = false;
            }
            lib
        };
        let Some(lib) = lib else { return };
        list_and_publish(&lib);
    }
}

/// One listing of stable's `Data\r` against `lib`, published through the scores' and replays' stable
/// slots (each replacing the listing before it). No stable install or no `Data\r` lists nothing.
fn list_and_publish(lib: &Library) {
    let Some(install) = crate::stable::install() else { return };
    let dir = replay_dir_of(install);
    if !dir.is_dir() {
        return;
    }
    let t = std::time::Instant::now();
    let loaded = load_for_library(&dir, lib);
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
}

/// Lists `r_dir` against the difficulties of `lib`: a replay counts as known only when its map is in
/// this library, so a relist against a library that has since gained maps finds their plays too.
/// The map bytes of a conversion are read only for maps a stable replay actually names, by the same
/// route as the play loader (`Library::read_osu` of the difficulty with that MD5; read-only here).
pub fn load_for_library(r_dir: &Path, lib: &Library) -> Loaded {
    let refs = refs_by_md5(lib);
    let osu_bytes_of = |md5: &str| refs.get(&md5.to_ascii_lowercase().into()).and_then(|r| lib.read_osu(*r).ok());
    let names_of = |md5: &str| {
        let (set, d) = lib.difficulty(*refs.get(&md5.into())?)?;
        Some((format!("{} - {} [{}]", set.artist, set.title, d.name), d.name.to_string(), set.online_id))
    };
    load_named(r_dir, &names_of, &osu_bytes_of)
}

/// Every difficulty of `lib` by its MD5 (lowercase).
fn refs_by_md5(lib: &Library) -> HashMap<osu_core::Md5, DifficultyRef> {
    let mut out = HashMap::new();
    for (set, s) in lib.sets().iter().enumerate() {
        for (index, d) in s.difficulties.iter().enumerate() {
            let Some(md5) = d.md5.as_ref() else { continue };
            let key = md5.with_str(str::to_ascii_lowercase).into();
            out.entry(key).or_insert(DifficultyRef { set: SetId(set), index });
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
    load_named(r_dir, &|md5| names.get(md5).cloned(), osu_bytes_of)
}

/// [`load`] with the names of a map (lowercase md5) made when a replay asks for them: a library has far more maps than replays.
fn load_named(r_dir: &Path, names_of: &dyn Fn(&str) -> Option<Names>, osu_bytes_of: &dyn Fn(&str) -> Option<Vec<u8>>) -> Loaded {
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
        let Some((title, difficulty, set_id)) = names_of(&header.beatmap_md5.to_ascii_lowercase()) else {
            loaded.unknown_map += 1;
            continue;
        };
        match record_for(&path, header, title, difficulty, set_id, &mut converters, osu_bytes_of) {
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
