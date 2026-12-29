//! Files dropped on the window: `.osz` and `.olz` beatmap sets go into this program's songs folder and show up in the
//! song list without a restart; `.osk` skins go into this program's skins folder and show up in the skin picker; `.osr`
//! replays go into the replays folder with a saved score made from them (lazer's handled extensions:
//! `BeatmapImporter.HandledExtensions` is `.osz` and `.olz`, `ArchiveImportIPCChannel` imports `.osz`, `.osk` and `.osr`).
//!
//! The work runs on a thread so the window never stops: a short wait gathers the files of one drop (winit sends one
//! event per file), the songs folder gets the sets, and the library is opened again with them (the same way the
//! stable scan hands over a new library, see [`crate::loader::take_fresh_library`]). [`take`] hands the result to the
//! window thread once, with the line to show the player.

use crate::args::Args;
use osu_library::{DifficultyRef, Library, SetId};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// What one batch of dropped files did.
pub struct Outcome {
    /// The library with the new sets and the song menu's model of it; `None` when no set was added.
    pub library: Option<(Library, osu_menu::PreparedModel)>,
    /// What to tell the player.
    pub message: String,
    /// A skin was added: the skin names for the settings overlay's list, read on the worker.
    pub skin_names: Option<Vec<String>>,
}

/// Files waiting for the worker: dropped files and the skin browser's finished downloads, paths only (nothing is opened here).
static QUEUE: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
/// Held by the import worker for a whole round (its batching wait included) and by the downloads clear for its whole scan, so a
/// file is never deleted between being queued and being read.
pub static IO: Mutex<()> = Mutex::new(());
static RUNNING: AtomicBool = AtomicBool::new(false);
static DONE: Mutex<Vec<Outcome>> = Mutex::new(Vec::new());

/// True while files wait for the worker or a batch is being imported.
pub fn busy() -> bool {
    RUNNING.load(Ordering::SeqCst) || !QUEUE.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
}

/// True while `p` waits in the import queue.
pub fn is_queued(p: &Path) -> bool {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|q| q == p)
}

/// What a dropped file is, by its extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Beatmap,
    Skin,
    Replay,
    Other,
}

pub fn kind_of(p: &Path) -> Kind {
    match p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        // lazer: BeatmapImporter.HandledExtensions (`.osz`, `.olz`): one road, the same zip layout.
        Some("osz") | Some("olz") => Kind::Beatmap,
        Some("osk") => Kind::Skin,
        Some("osr") => Kind::Replay,
        _ => Kind::Other,
    }
}

/// A file was dropped on the window, or the skin browser finished a download. Starts the import thread when none runs.
pub fn drop_file(path: PathBuf, args: &Args) {
    QUEUE.lock().unwrap_or_else(|e| e.into_inner()).push(path);
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    let args = args.clone();
    let spawned = std::thread::Builder::new().name("drop-import".into()).spawn(move || {
        loop {
            let _io = IO.lock().unwrap_or_else(|e| e.into_inner());
            // The other files of the same drop arrive within a few milliseconds.
            std::thread::sleep(Duration::from_millis(250));
            let batch = std::mem::take(&mut *QUEUE.lock().unwrap_or_else(|e| e.into_inner()));
            if batch.is_empty() {
                RUNNING.store(false, Ordering::SeqCst);
                // A file that came in between the last look and the flag going down starts the next round.
                let more = !QUEUE.lock().unwrap_or_else(|e| e.into_inner()).is_empty();
                if more && RUNNING.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
                    continue;
                }
                return;
            }
            let outcome = import_batch(batch, &args);
            DONE.lock().unwrap_or_else(|e| e.into_inner()).push(outcome);
        }
    });
    if spawned.is_err() {
        RUNNING.store(false, Ordering::SeqCst);
        DONE.lock().unwrap_or_else(|e| e.into_inner()).push(Outcome { library: None, message: "Cannot import: no thread could be started".into(), skin_names: None });
    }
}

/// One round of the worker: a file queued twice (the same path, any letter case) is imported once.
fn import_batch(mut batch: Vec<PathBuf>, args: &Args) -> Outcome {
    let mut seen = std::collections::HashSet::new();
    batch.retain(|p| seen.insert(p.to_string_lossy().replace('/', "\\").to_lowercase()));
    import_all(&batch, || crate::loader::open_library(args), crate::own_skins::dir().as_deref())
}

/// The finished import, once. Poll it from the window thread.
pub fn take() -> Option<Outcome> {
    let mut d = DONE.lock().unwrap_or_else(|e| e.into_inner());
    if d.is_empty() { None } else { Some(d.remove(0)) }
}

/// Imports `files`: skins into `skins_dir`, sets into the songs folder through a freshly opened library,
/// replays into this program's replays folder (with a saved score made from each).
pub fn import_all(files: &[PathBuf], open_library: impl FnOnce() -> Result<Library, String>, skins_dir: Option<&Path>) -> Outcome {
    import_all_in(files, open_library, skins_dir, crate::replays::dir().as_deref())
}

fn import_all_in(files: &[PathBuf], open_library: impl FnOnce() -> Result<Library, String>, skins_dir: Option<&Path>, replays_dir: Option<&Path>) -> Outcome {
    let mut notes: Vec<String> = Vec::new();
    let mut skins = Vec::new();
    let mut replays = 0usize;
    // The library is opened once, here, when a replay needs its map's names or a set needs importing into it; a failed
    // open only stops the sets (the error is noted with them, below), never a replay.
    let sets: Vec<&PathBuf> = files.iter().filter(|f| kind_of(f) == Kind::Beatmap).collect();
    let needs_library = !sets.is_empty() || (replays_dir.is_some() && files.iter().any(|f| kind_of(f) == Kind::Replay));
    let mut open_library = Some(open_library);
    let mut opened: Option<Library> = None;
    let mut open_err: Option<String> = None;
    if needs_library {
        match open_library.take().expect("the library is opened once")() {
            Ok(lib) => opened = Some(lib),
            Err(e) => open_err = Some(e),
        }
    }
    for f in files.iter().filter(|f| kind_of(f) == Kind::Skin) {
        match skins_dir {
            Some(dir) => match crate::own_skins::import_osk(f, dir) {
                Ok(name) => skins.push(name),
                Err(e) => notes.push(e),
            },
            None => notes.push("cannot import a skin: no app-data folder is set".into()),
        }
    }
    // Sets first, so a replay dropped with its set finds the map in the open library for its names.
    let mut added = 0usize;
    if !sets.is_empty() {
        match opened.as_mut() {
            Some(lib) => {
                for s in &sets {
                    match lib.import_osz(s) {
                        Ok(_) => added += 1,
                        Err(e) => notes.push(format!("{}: {e}", s.file_name().map_or_else(|| s.display().to_string(), |n| n.to_string_lossy().into_owned()))),
                    }
                }
            }
            None => {
                if let Some(e) = open_err.take() {
                    notes.push(e);
                }
            }
        }
    }
    // One prepared converter per map for the batch: a drop of several stable replays of one map parses it once.
    let mut converters: HashMap<String, osu_pp::LegacyScoreConverter> = HashMap::new();
    for f in files.iter().filter(|f| kind_of(f) == Kind::Replay) {
        let name = f.file_name().map_or_else(|| f.display().to_string(), |n| n.to_string_lossy().into_owned());
        match replays_dir {
            Some(dir) => match import_osr_cached(f, dir, opened.as_ref(), &mut converters) {
                Ok(rec) => {
                    if crate::scores::records_for(&rec.md5).iter().any(|r| r.date_ms == rec.date_ms) {
                        notes.push(format!("{name}: already imported"));
                    } else {
                        match crate::scores::record(rec) {
                            Ok(()) => replays += 1,
                            Err(e) => notes.push(format!("{name}: {e}")),
                        }
                    }
                }
                Err(e) => notes.push(format!("{name}: {e}")),
            },
            None => notes.push("cannot import a replay: no replays folder is set".into()),
        }
    }
    let mut library = None;
    if added > 0
        && let Some(lib) = opened.take()
    {
        let model = crate::loader::prepared_model(&lib);
        library = Some((lib, model));
    }
    let others = files.iter().filter(|f| kind_of(f) == Kind::Other).count();
    if others > 0 {
        notes.push(format!("{others} dropped file{} ignored: only .osz, .olz, .osk and .osr files are imported", if others == 1 { " was" } else { "s were" }));
    }
    let mut parts = Vec::new();
    if added > 0 {
        parts.push(format!("Imported {added} beatmap set{}", if added == 1 { "" } else { "s" }));
    }
    if !skins.is_empty() {
        parts.push(format!("Imported skin{} {}", if skins.len() == 1 { "" } else { "s" }, skins.join(", ")));
    }
    if replays > 0 {
        parts.push(format!("Imported {replays} replay{}", if replays == 1 { "" } else { "s" }));
    }
    parts.extend(notes);
    let message = if parts.is_empty() { "Nothing to import".to_string() } else { parts.join(". ") };
    Outcome { library, message, skin_names: (!skins.is_empty()).then(crate::settings::skin_names) }
}

/// Imports one `.osr` into `dir` (lazer's `ScoreImporter` road): the file is copied under the name this
/// program's own replays use (`<md5>-<date_ms>.osr`, [`crate::replays::path_for`]) and the score it holds
/// is returned for [`crate::scores::record`]. A file that is not a readable replay is refused here, before
/// anything is copied.
///
/// A lazer-written replay's tick, tail and maximum counts come from its `LegacyReplaySoloScoreInfo` (see
/// [`record_of_replay`]); a stable-written `.osr` carries none (kept 0). A stable-written replay's total is converted
/// to lazer's standardised score from its map, and refused when that fails or the map is not in the library; a
/// lazer-written one keeps the score the file holds. The title, difficulty and set id are not in the file either:
/// [`import_osr_with_library`] fills them from the open library by MD5 when the map is there, and they stay empty
/// when it is not. A batch import runs the sets first ([`import_all_in`]), so a set dropped with its replay is found.
pub fn import_osr(path: &Path, dir: &Path) -> Result<crate::scores::ScoreRecord, String> {
    import_osr_with_library(path, dir, None)
}

/// The difficulty with `md5` in `lib` (the same search [`names_for_md5`] makes): the route `lib.read_osu` takes
/// to the map's `.osu` bytes, as the play loader takes it (`loader::load_difficulty`).
fn difficulty_ref_for_md5(lib: &Library, md5: &str) -> Option<DifficultyRef> {
    for (set, s) in lib.sets().iter().enumerate() {
        if let Some(index) = s.difficulties.iter().position(|d| d.md5.as_ref().is_some_and(|m| m.with_str(|m| m.eq_ignore_ascii_case(md5)))) {
            return Some(DifficultyRef { set: SetId(set), index });
        }
    }
    None
}

/// The prepared converter of `md5`'s map from `cache`, built from the library's bytes on first use: one map parse
/// (per Easy/Hard Rock variant) however many stable replays of it a batch holds. `None` when the replay is
/// lazer-written (its stored score stands, no map is read), when there is no library, or when the map is not in it
/// or its bytes cannot be read - the caller then refuses a stable replay's score rather than showing its raw total.
fn converter_for<'a>(
    cache: &'a mut HashMap<String, osu_pp::LegacyScoreConverter>,
    library: Option<&Library>,
    md5: &str,
    version: i32,
) -> Option<&'a mut osu_pp::LegacyScoreConverter> {
    if version >= osu_replay::FIRST_LAZER_VERSION {
        return None;
    }
    if !cache.contains_key(md5) {
        let lib = library?;
        let bytes = lib.read_osu(difficulty_ref_for_md5(lib, md5)?).ok()?;
        cache.insert(md5.to_string(), osu_pp::LegacyScoreConverter::new(&bytes));
    }
    cache.get_mut(md5)
}

/// The score's title, difficulty and set id for the map with `md5` in `lib`, found the way a normal play's score
/// fills them (`loader::load_difficulty`: the set's artist and title with the difficulty in brackets, the
/// difficulty's name, the set's online id). `None` when no difficulty in the library has that MD5.
fn names_for_md5(lib: &Library, md5: &str) -> Option<(String, String, Option<u64>)> {
    let (set, d) = lib.difficulty(difficulty_ref_for_md5(lib, md5)?)?;
    Some((format!("{} - {} [{}]", set.artist, set.title, d.name), d.name.to_string(), set.online_id))
}

/// [`import_osr_cached`] with a converter cache of its own (one replay: no two replays share a parse).
fn import_osr_with_library(path: &Path, dir: &Path, library: Option<&Library>) -> Result<crate::scores::ScoreRecord, String> {
    import_osr_cached(path, dir, library, &mut HashMap::new())
}

/// [`import_osr`] with the open library for the title lookup and the map bytes of a stable replay's conversion:
/// `None` leaves the names empty (and refuses a stable-written replay, whose score cannot be converted without its map).
fn import_osr_cached(
    path: &Path,
    dir: &Path,
    library: Option<&Library>,
    converters: &mut HashMap<String, osu_pp::LegacyScoreConverter>,
) -> Result<crate::scores::ScoreRecord, String> {
    let osr = crate::replays::read(path)?;
    let md5 = osr.beatmap_md5.to_ascii_lowercase();
    // The validated MD5 only keys this in-memory lookup; nothing from the file becomes a path here.
    let (title, difficulty, set_id) = library.and_then(|lib| names_for_md5(lib, &md5)).unwrap_or_default();
    let converter = converter_for(converters, library, &md5, osr.version);
    // The record is made (and a replay this game cannot set up, or whose stable score cannot be converted, refused)
    // before anything is copied.
    let rec = record_of_replay(&osr, title, difficulty, set_id, converter).map_err(|e| e.to_string())?;
    let date_ms = rec.date_ms;
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let dest = dir.join(format!("{md5}-{date_ms}.osr"));
    // The copy under this name is this program's own replays folder spelling; if it is already there (an
    // earlier drop copied it but recording the score then failed, or this game saved the play itself), the
    // record below is still returned: the caller records the score unless one with this date is already
    // saved, so a second drop retries a failed save instead of reporting "already imported" forever.
    if !dest.is_file() {
        // Beside, then moved, as in `replays::save`: a crash leaves no torn `.osr`.
        let tmp = dest.with_extension("osr.tmp");
        std::fs::copy(path, &tmp).map_err(|e| format!("{}: {e}", path.display()))?;
        std::fs::rename(&tmp, &dest).map_err(|e| format!("{}: {e}", dest.display()))?;
    }
    Ok(rec)
}

/// Why a replay file made no listed score: an ordinary refusal ([`RecordError::Message`]), or a stable-written
/// replay whose score could not be converted to lazer's standardised score ([`RecordError::Conversion`], counted
/// apart in stable's listing summary).
#[derive(Debug)]
pub(crate) enum RecordError {
    Message(String),
    Conversion(String),
}

impl std::fmt::Display for RecordError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Message(m) | Self::Conversion(m) => f.write_str(m),
        }
    }
}

/// The listed total of a replay: for a stable-written file (version below lazer's first, the files lazer marks
/// `IsLegacyScore`) the standardised score of [`osu_pp::standardised_from_legacy`] for its map, counts, combo and
/// legacy mod bits; for a lazer-written one the total the file holds. `converter` is the prepared converter of the
/// map (built by the caller on its background thread from the library's bytes): `None` refuses a stable-written
/// replay instead of showing its raw score v1 total.
fn converted_score(osr: &osu_replay::Osr, converter: Option<&mut osu_pp::LegacyScoreConverter>) -> Result<u64, String> {
    if osr.version >= osu_replay::FIRST_LAZER_VERSION {
        return Ok(u64::try_from(osr.total_score).unwrap_or(0));
    }
    let converter = converter.ok_or_else(|| "cannot convert this stable replay's score: its map is not in the library".to_string())?;
    let input = osu_pp::LegacyScoreInput {
        legacy_total_score: i64::from(osr.total_score),
        legacy_mods: osr.legacy_mods as u32,
        n300: u32::from(osr.n300),
        n100: u32::from(osr.n100),
        n50: u32::from(osr.n50),
        miss: u32::from(osr.miss),
        max_combo: u32::from(osr.max_combo),
    };
    converter
        .convert(&input)
        .map(|s| u64::try_from(s.total_score).unwrap_or(0))
        .map_err(|e| format!("cannot convert this stable replay's score to lazer's: {e}"))
}

/// The `HitResult` a `LegacyReplaySoloScoreInfo` statistics key names (lazer's `HitResult` `[EnumMember]` value).
fn hit_result_of_key(key: &str) -> Option<osu_judge::HitResult> {
    use osu_judge::HitResult as R;
    Some(match key {
        "miss" => R::Miss,
        "meh" => R::Meh,
        "ok" => R::Ok,
        "good" => R::Good,
        "great" => R::Great,
        "perfect" => R::Perfect,
        "small_tick_miss" => R::SmallTickMiss,
        "small_tick_hit" => R::SmallTickHit,
        "large_tick_miss" => R::LargeTickMiss,
        "large_tick_hit" => R::LargeTickHit,
        "small_bonus" => R::SmallBonus,
        "large_bonus" => R::LargeBonus,
        "ignore_miss" => R::IgnoreMiss,
        "ignore_hit" => R::IgnoreHit,
        "combo_break" => R::ComboBreak,
        "slider_tail_hit" => R::SliderTailHit,
        _ => return None,
    })
}

fn replay_stat(map: &BTreeMap<String, i32>, key: &str) -> u32 {
    map.get(key).copied().unwrap_or(0).clamp(0, i32::MAX) as u32
}

/// lazer: `StandardisedScoreMigrationTools.ComputeAccuracy`: the accuracy-affecting results' base scores over the
/// maximum statistics' base scores (1 while nothing counts).
fn replay_accuracy(statistics: &BTreeMap<String, i32>, maximum_statistics: &BTreeMap<String, i32>) -> f64 {
    let base_score = |map: &BTreeMap<String, i32>| -> i64 {
        map.iter()
            .filter_map(|(key, &count)| {
                let result = hit_result_of_key(key)?;
                result.affects_accuracy().then(|| result.base_score() * i64::from(count.max(0)))
            })
            .sum()
    };
    let base = base_score(statistics);
    let max = base_score(maximum_statistics);
    if max == 0 { 1.0 } else { base as f64 / max as f64 }
}

/// lazer: `LegacyScoreDecoder.PopulateMaximumStatistics` for a lazer (non-legacy) score whose file has no maximum
/// statistics: basic results and unrecognised results fold into Great (the ruleset's maximum basic result), large and
/// small ticks into their hit result, and ignored and bonus results are skipped. (`LegacyComboIncrease` is only for
/// legacy scores and does not affect accuracy.)
fn populate_maximum_statistics(statistics: &BTreeMap<String, i32>) -> BTreeMap<String, i32> {
    let mut maximum = BTreeMap::new();
    for (key, &count) in statistics {
        let target = match key.as_str() {
            "large_tick_hit" | "large_tick_miss" => Some("large_tick_hit"),
            "small_tick_hit" | "small_tick_miss" => Some("small_tick_hit"),
            "ignore_hit" | "ignore_miss" | "small_bonus" | "large_bonus" => None,
            _ => Some("great"),
        };
        if let Some(target) = target {
            let v = maximum.entry(target.to_string()).or_insert(0i32);
            *v = v.saturating_add(count.max(0));
        }
    }
    maximum
}

/// The score a replay file holds, with the names `title`/`difficulty`/`set_id` for its map (empty when the caller has none).
/// A replay whose mods this game cannot set up at all is refused (Fun mods are dropped inside `setup_of`, with a line), and so is
/// one whose beatmap hash is not an MD5. A stable-written replay's score is converted as [`converted_score`] says;
/// a conversion that fails (or has no map) refuses it as [`RecordError::Conversion`] - lazers import refuses it too
/// (`StandardisedScoreMigrationTools.UpdateFromLegacy` throws, `ScoreImporter.CreateModel` catches it).
/// For a lazer-written replay (version at or above `FIRST_LAZER_VERSION`), the tick, tail and maximum counts come from
/// `LegacyReplaySoloScoreInfo` and accuracy is lazer's `StandardisedScoreMigrationTools.ComputeAccuracy` over its
/// statistics and maximum statistics (filling the maximum statistics from the statistics as `LegacyScoreDecoder` does
/// when they are absent); a stable-written one keeps the legacy basic-only accuracy and zero tick/tail/maximum counts.
/// Shared by the dropped-replay import above and stable's `Data\r` listing
/// (`crate::stable_scores`), which keeps the file where it is instead of copying it.
pub(crate) fn record_of_replay(
    osr: &osu_replay::Osr,
    title: String,
    difficulty: String,
    set_id: Option<u64>,
    converter: Option<&mut osu_pp::LegacyScoreConverter>,
) -> Result<crate::scores::ScoreRecord, RecordError> {
    let setup = crate::replays::setup_of(osr).map_err(RecordError::Message)?;
    let md5 = osr.beatmap_md5.to_ascii_lowercase();
    // The hash becomes part of a file name for a dropped replay: anything but 32 hex digits (a path, a drive, `..`) is refused.
    if md5.len() != 32 || !md5.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(RecordError::Message("not a replay this game can import: its beatmap hash is not an MD5".to_string()));
    }
    let score = converted_score(osr, converter).map_err(RecordError::Conversion)?;
    let date_ms = osr.date_ms();
    let codes: Vec<String> = osr.mod_codes().split('+').filter(|c| !c.is_empty()).map(str::to_string).collect();
    let (great, ok, meh, miss, tick_hit, tick_miss, tail_hit, tail_miss, max_basic, max_tick, max_tail, spinner, accuracy) = if osr.version >= osu_replay::FIRST_LAZER_VERSION {
        // lazer: LegacyScoreDecoder.Parse reads Statistics and MaximumStatistics from LegacyReplaySoloScoreInfo when the
        // file carries one; a modern file with no statistics keeps the header's basic counts (an older osu-rs/synthetic file).
        let statistics: BTreeMap<String, i32> = osr
            .info
            .as_ref()
            .map(|i| i.statistics.clone())
            .filter(|m| !m.is_empty())
            .unwrap_or_else(|| {
                let mut m = BTreeMap::new();
                for (key, value) in [("great", osr.n300), ("ok", osr.n100), ("meh", osr.n50), ("miss", osr.miss)] {
                    if value != 0 {
                        m.insert(key.to_string(), i32::from(value));
                    }
                }
                m
            });
        // lazer: LegacyScoreDecoder.PopulateMaximumStatistics (the non-legacy branch: no LegacyComboIncrease padding).
        let maximum_statistics = osr
            .info
            .as_ref()
            .map(|i| i.maximum_statistics.clone())
            .filter(|m| m.values().map(|&v| i64::from(v)).sum::<i64>() > 0)
            .unwrap_or_else(|| populate_maximum_statistics(&statistics));
        let max_basic = maximum_statistics.iter().fold(0u32, |sum, (key, &value)| {
            if hit_result_of_key(key).is_some_and(|r| r.is_basic()) {
                sum.saturating_add(value.max(0) as u32)
            } else {
                sum
            }
        });
        // A Classic play's slider tails are SmallTickHit/SmallTickMiss (SliderTailCircle.LegacyTailJudgement), a plain
        // play's SliderTailHit, missed as IgnoreMiss. An osu-rs-written replay keeps its judged tail misses in the
        // statistics; a lazer file's plain tails have no miss count of their own (IgnoreMiss also covers other ignored
        // misses), so they come from the maximum minus the hits, as in lazer_scores::record_of; a complete play's
        // counts are the same either way.
        let tail_hit = replay_stat(&statistics, "slider_tail_hit").saturating_add(replay_stat(&statistics, "small_tick_hit"));
        let max_tail = replay_stat(&maximum_statistics, "slider_tail_hit").saturating_add(replay_stat(&maximum_statistics, "small_tick_hit"));
        let max_tick = replay_stat(&maximum_statistics, "large_tick_hit");
        let classic_tails = setup.mods.classic.is_some_and(|c| c.no_slider_head_accuracy);
        let ours = osr.info.as_ref().is_some_and(|i| i.client_version == "osu-rs");
        let tail_miss = if ours {
            replay_stat(&statistics, if classic_tails { "small_tick_miss" } else { "ignore_miss" })
        } else if classic_tails && statistics.contains_key("small_tick_miss") {
            replay_stat(&statistics, "small_tick_miss")
        } else {
            max_tail.saturating_sub(tail_hit)
        };
        let spinner = crate::scores::SpinnerCounts {
            small_hit: replay_stat(&statistics, "small_bonus"),
            small_max: replay_stat(&maximum_statistics, "small_bonus"),
            large_hit: replay_stat(&statistics, "large_bonus"),
            large_max: replay_stat(&maximum_statistics, "large_bonus"),
        };
        (
            replay_stat(&statistics, "great"),
            replay_stat(&statistics, "ok"),
            replay_stat(&statistics, "meh"),
            replay_stat(&statistics, "miss"),
            replay_stat(&statistics, "large_tick_hit"),
            replay_stat(&statistics, "large_tick_miss"),
            tail_hit,
            tail_miss,
            max_basic,
            max_tick,
            max_tail,
            spinner,
            replay_accuracy(&statistics, &maximum_statistics),
        )
    } else {
        // A stable-written replay stores only large/ok/meh/miss: no tick, tail or maximum counts, and its legacy
        // accuracy is the basic 300/100/50 formula (lazer: ComputeAccuracy over the decoder's stats and derived
        // maximum statistics, which come to the same thing).
        let judged = u32::from(osr.n300) + u32::from(osr.n100) + u32::from(osr.n50) + u32::from(osr.miss);
        let accuracy = if judged > 0 {
            (300.0 * f64::from(osr.n300) + 100.0 * f64::from(osr.n100) + 50.0 * f64::from(osr.n50)) / (300.0 * f64::from(judged))
        } else {
            0.0
        };
        (u32::from(osr.n300), u32::from(osr.n100), u32::from(osr.n50), u32::from(osr.miss), 0, 0, 0, 0, 0, 0, 0, Default::default(), accuracy)
    };
    // Passed is not in the file either: the health graph's last value decides, as a fail leaves it at 0. With no
    // health graph at all there is no fail evidence: lazer's decoder discards the file's perfect boolean
    // (`LegacyScoreDecoder.cs:90`) and `ScoreInfo.Passed` defaults to true (`ScoreInfo.cs:260`), and its imported
    // rank is `ComputeRank`'s, with no fail override. (The perfect boolean is not a pass flag: a pass with
    // misses has it false.)
    let passed = match osr.health_graph.rsplit(',').find(|s| !s.is_empty()).and_then(|s| s.rsplit('|').next()).and_then(|v| v.parse::<f64>().ok()) {
        Some(last) => last > 0.0,
        None => true,
    };
    // A lazer or osu-rs replay names its rank itself (`SoloScoreInfo.rank`): that decides, and only "F" is a fail.
    let named = osr.info.as_ref().and_then(|i| i.rank.clone()).filter(|r| !r.is_empty());
    let passed = named.as_ref().map_or(passed, |r| r != "F");
    let rank = named.unwrap_or_else(|| crate::scores::grade(accuracy, miss, crate::scores::silver_mods(&codes), !passed).to_string());
    Ok(crate::scores::ScoreRecord {
        md5,
        set_id,
        title,
        difficulty,
        date_ms,
        score,
        accuracy,
        max_combo: u32::from(osr.max_combo),
        great,
        ok,
        meh,
        miss,
        tick_hit,
        tick_miss,
        tail_hit,
        tail_miss,
        max_basic,
        max_tick,
        max_tail,
        mods: codes,
        mod_specs: crate::scores::mod_specs_of(&setup.mods, setup.extras.only_fade_approach_circles, setup.extras.adjust_pitch),
        rate: setup.mods.rate,
        offset_fixed_ms: 0.0,
        offset_beatmap_ms: 0.0,
        offset_extra_ms: 0.0,
        passed,
        rank: rank.to_string(),
        unstable_rate: None,
        hit_errors: Vec::new(),
        hit_results: Vec::new(),
        spinner,
    })
}

/// [`record_of_replay`] for a header-only read: the score a stable replay lists from its header alone, with no
/// frames and no score info (a stable file's mods are the legacy bits, its rank is made as above, and what a
/// lazer-written file alone adds is not in a header). A caller with a lazer-written file decodes it in full.
/// `converter` is the prepared converter of the map (from [`converted_score`]'s caller-side cache); a stable
/// replay without one is refused as [`RecordError::Conversion`].
pub(crate) fn record_of_header(
    header: osu_replay::OsrHeader,
    title: String,
    difficulty: String,
    set_id: Option<u64>,
    converter: Option<&mut osu_pp::LegacyScoreConverter>,
) -> Result<crate::scores::ScoreRecord, RecordError> {
    record_of_replay(&osu_replay::Osr::from(header), title, difficulty, set_id, converter)
}

#[cfg(test)]
mod tests;
