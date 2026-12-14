//! Local scores, like stable's "Local Ranking": every finished play is saved, the song select lists the best ones.
//!
//! File: `%APPDATA%\osu-rs\scores\scores-v1.log` (never anything under `%APPDATA%\osu`, which is lazer's and read-only).
//! It is append-only text, one play per line: `<crc32 of the JSON, 8 hex digits> <JSON>\n`. A play is one `write`
//! of a whole line, so a crash leaves at most a torn last line, which fails its checksum and is skipped when the file
//! is read; the next save starts on a fresh line even then. Each JSON has `"v": 1`; a line with another version, a bad
//! checksum or bad JSON is skipped and counted, never fatal. Hit errors are one flat array `[time_ms, error_in_tenths_of_ms, ...]`.
//!
//! lazer saves a score on a pass and on a fail; stable's local ranking lists only passes. Both are stored here
//! (`passed`), the song select shows the passes.

use osu_menu::ScoreRow;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

/// The name shown on every row: a fixed word, nothing is read from the PC.
pub const PLAYER: &str = "Player";
const FORMAT: u64 = 1;

/// One saved play.
#[derive(Clone, Debug, PartialEq)]
pub struct ScoreRecord {
    /// MD5 of the `.osu` file (lowercase hex): the key of a difficulty.
    pub md5: String,
    /// The online set id, when the library knows it (display only).
    pub set_id: Option<u64>,
    /// "Artist - Title [Difficulty]".
    pub title: String,
    pub difficulty: String,
    /// When the play ended, ms since 1970 UTC.
    pub date_ms: i64,
    /// lazer's standardised score (`ScoreProcessor.TotalScore`, mods multiplier applied).
    pub score: u64,
    /// 0..1.
    pub accuracy: f64,
    pub max_combo: u32,
    pub great: u32,
    pub ok: u32,
    pub meh: u32,
    pub miss: u32,
    pub tick_hit: u32,
    pub tick_miss: u32,
    pub tail_hit: u32,
    pub tail_miss: u32,
    /// lazer: the number of basic results of a perfect play (`MaximumStatistics` summed over the basic results): what the classic score
    /// conversion needs. 0: not recorded (a line written before this field existed), see [`ScoreRecord::max_basic_judgements`].
    pub max_basic: u32,
    /// Mod codes (`HD`, `DT`...), the speed mods included.
    pub mods: Vec<String>,
    /// The settings of the mods whose settings change the map or its rating, one entry per mod in the form osu-core reads
    /// (`RD:Seed=5;AngleSharpness=9`, `MR:Reflection=Vertical`, `TP:Seed=3;Metronome=true`, `HD:OnlyFadeApproachCircles=true`,
    /// `CL:NoSliderHeadAccuracy=false`, `MG:AttractionStrength=0.9`: lazer's property names). A mod with no entry has lazer's defaults.
    /// Empty: not recorded (a line written before this field existed), or no such mod.
    pub mod_specs: Vec<String>,
    /// The play speed.
    pub rate: f64,
    /// Offsets in force (see `offsets.rs`): platform + global (x rate), the map's own, and the run's extra.
    pub offset_fixed_ms: f64,
    pub offset_beatmap_ms: f64,
    pub offset_extra_ms: f64,
    /// lazer's health did not reach the fail condition.
    pub passed: bool,
    /// `X`, `XH`, `S`, `SH`, `A`, `B`, `C`, `D`, or `F` for a fail.
    pub rank: String,
    pub unstable_rate: Option<f64>,
    /// (object time ms, hit error ms) in the order judged. Saved to 0.1 ms.
    pub hit_errors: Vec<(i64, f64)>,
    /// lazer: the result the judge gave each hit of `hit_errors` (`HitResult::index`), same order. Empty: not recorded (an older line).
    pub hit_results: Vec<u8>,
    /// lazer: the spinner rows of the results statistics (`SmallBonus` / `LargeBonus` of `Statistics` and `MaximumStatistics`).
    pub spinner: SpinnerCounts,
}

/// The spinner results of a play: spins (`SmallBonus`, a spinner tick) and bonus (`LargeBonus`, a bonus tick), hit and in a perfect play.
/// All zero: not recorded, or the map has no spinner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpinnerCounts {
    pub small_hit: u32,
    pub small_max: u32,
    pub large_hit: u32,
    pub large_max: u32,
}

/// The grade of a play.
///
/// lazer: ScoreProcessor.RankFromScore (cutoffs 1 / .95 / .9 / .8 / .7), OsuScoreProcessor.RankFromScore (a miss caps S at A)
/// and the `AdjustRank` of the mods (`silver`, see [`silver_mods`]: silver X and S); a failed play is `ScoreProcessor.FailScore`'s F.
pub fn grade(accuracy: f64, misses: u32, silver: bool, failed: bool) -> &'static str {
    if failed {
        return "F";
    }
    crate::screens::rank_of(accuracy, misses, silver)
}

/// Whether a mod of `codes` turns X and S into XH and SH. lazer: ScoreProcessor.rank calls `Mod.AdjustRank` of every mod; the ones that
/// change the rank are `ModHidden` and `ModFlashlight` (X to XH, S to SH), and the mods that implement it with `=> rank` (Blinds,
/// Bloom, Bubbles, Muted, NoScope, AccuracyChallenge) keep it. Traceable derives from neither.
// lazer: ModHidden.cs AdjustRank, ModFlashlight.cs AdjustRank
pub fn silver_mods<S: AsRef<str>>(codes: &[S]) -> bool {
    codes.iter().any(|c| matches!(c.as_ref(), "HD" | "FL"))
}

/// The `mod_specs` of a play: the settings of Hidden, Classic, Mirror, Random and Target Practice (the mods whose settings change the map or
/// its rating), in lazer's property names. `only_fade_approach_circles` is Hidden's setting, which osu-core's `Mods` does not hold.
pub fn mod_specs_of(mods: &osu_core::Mods, only_fade_approach_circles: bool) -> Vec<String> {
    let mut v = Vec::new();
    if mods.hidden {
        v.push(format!("HD:OnlyFadeApproachCircles={only_fade_approach_circles}"));
    }
    if let Some(c) = mods.classic {
        v.push(format!(
            "CL:NoSliderHeadAccuracy={};ClassicNoteLock={};AlwaysPlayTailSample={};FadeHitCircleEarly={};ClassicHealth={}",
            c.no_slider_head_accuracy, c.classic_note_lock, c.always_play_tail_sample, c.fade_hit_circle_early, c.classic_health
        ));
    }
    if let Some(f) = mods.flashlight {
        // lazer: the replay keeps the mod's settings (`LegacyReplaySoloScoreInfo.FromScore`), so a watched replay scores with the same multiplier
        v.push(format!("FL:SizeMultiplier={};ComboBasedSize={};FollowDelay={}", f.size_multiplier, f.combo_based_size, f.follow_delay));
    }
    if let Some(m) = mods.mirror {
        let name = match m.reflection {
            osu_core::MirrorType::Horizontal => "Horizontal",
            osu_core::MirrorType::Vertical => "Vertical",
            osu_core::MirrorType::Both => "Both",
        };
        v.push(format!("MR:Reflection={name}"));
    }
    if let Some(r) = mods.random {
        v.push(format!("RD:Seed={};AngleSharpness={}", r.seed, r.angle_sharpness));
    }
    if let Some(t) = mods.target_practice {
        v.push(format!("TP:Seed={};Metronome={}", t.seed, t.metronome));
    }
    v
}

/// The settings `specs` hold for the mod `acronym`, as (name, value) pairs; `None` when no entry names that mod.
pub fn spec_settings<'a>(specs: &'a [String], acronym: &str) -> Option<Vec<(&'a str, &'a str)>> {
    let spec = specs.iter().find(|s| s.split(':').next() == Some(acronym))?;
    Some(spec.split_once(':').map_or("", |(_, rest)| rest).split(';').filter_map(|a| a.split_once('=')).collect())
}

/// CRC-32 (the zip one) of `data`.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

impl ScoreRecord {
    /// The line that goes in the file (no trailing newline).
    pub fn to_line(&self) -> String {
        let mut hits = Vec::with_capacity(self.hit_errors.len() * 2);
        for (t, e) in &self.hit_errors {
            hits.push(*t);
            hits.push((e * 10.0).round() as i64);
        }
        let doc = json!({
            "v": FORMAT,
            "md5": self.md5,
            "set_id": self.set_id,
            "title": self.title,
            "difficulty": self.difficulty,
            "date_ms": self.date_ms,
            "score": self.score,
            "accuracy": self.accuracy,
            "max_combo": self.max_combo,
            "great": self.great, "ok": self.ok, "meh": self.meh, "miss": self.miss,
            "tick_hit": self.tick_hit, "tick_miss": self.tick_miss,
            "tail_hit": self.tail_hit, "tail_miss": self.tail_miss,
            "max_basic": self.max_basic,
            "mods": self.mods,
            "mod_specs": self.mod_specs,
            "rate": self.rate,
            "offset_fixed_ms": self.offset_fixed_ms,
            "offset_beatmap_ms": self.offset_beatmap_ms,
            "offset_extra_ms": self.offset_extra_ms,
            "passed": self.passed,
            "rank": self.rank,
            "unstable_rate": self.unstable_rate,
            "hits": hits,
            "hit_results": self.hit_results,
            "spinner": [self.spinner.small_hit, self.spinner.small_max, self.spinner.large_hit, self.spinner.large_max],
        });
        let text = doc.to_string();
        format!("{:08x} {text}", crc32(text.as_bytes()))
    }

    /// The play a line holds; `None` for a line that is torn, has a wrong checksum or version, or lacks a field.
    pub fn from_line(line: &str) -> Option<ScoreRecord> {
        let line = line.trim_end_matches(['\r', '\n']);
        let (sum, text) = line.split_once(' ')?;
        if sum.len() != 8 || u32::from_str_radix(sum, 16).ok()? != crc32(text.as_bytes()) {
            return None;
        }
        let d: Value = serde_json::from_str(text).ok()?;
        if d.get("v")?.as_u64()? != FORMAT {
            return None;
        }
        let s = |k: &str| d.get(k)?.as_str().map(str::to_string);
        let f = |k: &str| d.get(k)?.as_f64().filter(|v| v.is_finite());
        let n = |k: &str| d.get(k)?.as_u64().and_then(|v| u32::try_from(v).ok());
        let flat = d.get("hits")?.as_array()?;
        if flat.len() % 2 != 0 {
            return None;
        }
        let mut hit_errors = Vec::with_capacity(flat.len() / 2);
        for p in flat.as_chunks::<2>().0.iter() {
            hit_errors.push((p[0].as_i64()?, p[1].as_i64()? as f64 / 10.0));
        }
        // optional fields of a later version of the line: absent in an older one
        let hit_results: Vec<u8> = d.get("hit_results").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_u64().and_then(|v| u8::try_from(v).ok())).collect()).filter(|v: &Vec<u8>| v.len() == hit_errors.len()).unwrap_or_default();
        let spinner = match d.get("spinner").and_then(Value::as_array).map(|a| a.iter().map(|v| v.as_u64().and_then(|v| u32::try_from(v).ok())).collect::<Vec<_>>()) {
            Some(v) if v.len() == 4 && v.iter().all(Option::is_some) => SpinnerCounts { small_hit: v[0].unwrap_or(0), small_max: v[1].unwrap_or(0), large_hit: v[2].unwrap_or(0), large_max: v[3].unwrap_or(0) },
            _ => SpinnerCounts::default(),
        };
        let mod_specs: Vec<String> = d.get("mod_specs").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default();
        Some(ScoreRecord {
            md5: s("md5")?.to_ascii_lowercase(),
            set_id: d.get("set_id").and_then(Value::as_u64),
            title: s("title")?,
            difficulty: s("difficulty")?,
            date_ms: d.get("date_ms")?.as_i64()?,
            score: d.get("score")?.as_u64()?,
            accuracy: f("accuracy")?,
            max_combo: n("max_combo")?,
            great: n("great")?,
            ok: n("ok")?,
            meh: n("meh")?,
            miss: n("miss")?,
            tick_hit: n("tick_hit")?,
            tick_miss: n("tick_miss")?,
            tail_hit: n("tail_hit")?,
            tail_miss: n("tail_miss")?,
            max_basic: n("max_basic").unwrap_or(0),
            mods: d.get("mods")?.as_array()?.iter().map(|m| m.as_str().map(str::to_string)).collect::<Option<_>>()?,
            mod_specs,
            rate: f("rate")?,
            offset_fixed_ms: f("offset_fixed_ms")?,
            offset_beatmap_ms: f("offset_beatmap_ms")?,
            offset_extra_ms: f("offset_extra_ms")?,
            passed: d.get("passed")?.as_bool()?,
            rank: s("rank")?,
            unstable_rate: d.get("unstable_rate").and_then(Value::as_f64),
            hit_errors,
            hit_results,
            spinner,
        })
    }

    /// Mod codes joined without spaces, the speed rate included when it is not a plain DT or HT.
    fn mods_label(&self) -> String {
        self.mods.concat()
    }

    /// The basic results of a perfect play on the map.
    // shortcut: a play saved before `max_basic` existed (or a failed one) falls back to the judged count (great + ok + meh + miss), which
    // is the map's count only for a play that ran to the end; upgrade by re-reading the map's object counts when a screen needs them exact.
    pub fn max_basic_judgements(&self) -> u32 {
        if self.max_basic > 0 {
            self.max_basic
        } else {
            self.great + self.ok + self.meh + self.miss
        }
    }

    /// lazer: `ScoreInfoExtensions.GetDisplayScore(mode)`: the standardised score, or the classic conversion of it.
    pub fn display_score(&self, classic: bool) -> u64 {
        if classic {
            osu_judge::classic_score(self.score as i64, self.max_basic_judgements()).max(0) as u64
        } else {
            self.score
        }
    }

    /// The row the song select shows for this play (its score in the display mode of the settings).
    pub fn row(&self) -> ScoreRow {
        ScoreRow {
            rank: self.rank.clone(),
            name: PLAYER.to_string(),
            score: self.display_score(crate::settings::classic_score()),
            combo: self.max_combo,
            accuracy: self.accuracy,
            mods: self.mods_label(),
            date_ms: self.date_ms,
        }
    }
}

/// Best first: higher score, then the earlier play (stable lists by score; the older of two equal scores stays on top).
fn better(a: &ScoreRecord, b: &ScoreRecord) -> std::cmp::Ordering {
    b.score.cmp(&a.score).then(a.date_ms.cmp(&b.date_ms))
}

/// The plays with a play held by two sources listed once: the first copy in the order given wins (callers pass the saved plays, then the
/// lazer-imported, then the stable-imported, so the richest copy is the one kept).
/// shortcut: duplicates are keyed on (difficulty MD5, date) - not the score, because a stable file holds stable's score and lazer's copy of
/// the same play holds lazer's converted score - and the player is not in the key, an upgrade when `ScoreRecord` carries
/// the username. lazer keys a score by the SHA-256 of its `.osr` file (`ScoreImporter.HashableFileTypes` is `.osr`,
/// `RealmArchiveModelImporter.ComputeHash`/`CheckForExisting`): a stable file and lazer's stored copy of the same play - or a replay this
/// program saved itself - do not hash alike, and no record here keeps a file hash or a username (the lazer/stable importers drop both),
/// so the file-hash rule cannot be applied across the three sources.
fn deduped(v: Vec<&ScoreRecord>) -> Vec<&ScoreRecord> {
    let mut seen = std::collections::HashSet::with_capacity(v.len());
    let mut out = Vec::with_capacity(v.len());
    for r in v {
        if seen.insert((r.md5.clone(), r.date_ms)) {
            out.push(r);
        }
    }
    out
}

/// All saved plays, read from the file once and kept in memory.
#[derive(Debug, Default)]
pub struct ScoreStore {
    path: Option<PathBuf>,
    records: Vec<ScoreRecord>,
    /// Lines of the file that could not be read (a torn write, another version).
    pub skipped: usize,
    /// The scores of the player's lazer (read-only, never written to the file): listed with the saved plays.
    imported: Vec<ScoreRecord>,
    /// The scores of the player's osu! stable, read from its `Data\r` replays in place (`stable_scores.rs`):
    /// kept apart from the lazer ones, so importing either never replaces the other. Listed with the saved plays.
    stable_imported: Vec<ScoreRecord>,
}

impl ScoreStore {
    /// `%APPDATA%\osu-rs\scores\scores-v1.log`.
    pub fn default_path() -> Option<PathBuf> {
        // Test and example builds never touch the player's file.
        if crate::settings::built_for_tests() {
            return None;
        }
        crate::paths::app_data_dir().map(|d| d.join("scores").join("scores-v1.log"))
    }

    /// Reads the file at `path` (none yet: an empty store that will create it). Lines that cannot be read are skipped.
    pub fn open(path: Option<PathBuf>) -> Self {
        let mut records = Vec::new();
        let mut skipped = 0;
        if let Some(p) = &path
            && let Ok(bytes) = std::fs::read(p)
        {
            // Bytes, not a string: a torn write may cut a character in half.
            for raw in bytes.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
                match std::str::from_utf8(raw).ok().and_then(ScoreRecord::from_line) {
                    Some(r) => records.push(r),
                    None => skipped += 1,
                }
            }
        }
        if skipped > 0 {
            crate::diag_warn!("scores: {skipped} unreadable line(s) in the score file were skipped");
        }
        Self { path, records, skipped, imported: Vec::new(), stable_imported: Vec::new() }
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// Saves one play: appended to the file as a single write, then kept in memory.
    pub fn add(&mut self, rec: ScoreRecord) -> Result<(), String> {
        if let Some(path) = &self.path {
            append_line(path, &rec.to_line())?;
        }
        self.records.push(rec);
        Ok(())
    }

    /// lazer: `BeatmapManager.ClearAllScores` (`ScoreManager.Delete(beatmap)`): every play of one difficulty goes, passed or not. The file is
    /// written again without them (a temp file, then a rename), so a failure leaves the old file whole. Returns how many plays went.
    pub fn clear_map(&mut self, md5: &str) -> Result<usize, String> {
        let md5 = md5.to_ascii_lowercase();
        // as `delete` hides an imported play of the player's lazer (read-only, this session only): clearing a
        // difficulty leaves nothing of it listed, imported plays included. The imported plays are hidden only
        // after the file write succeeded: a failed write leaves them (and the saved plays) listed as before.
        let imported_removed = self.imported.iter().filter(|r| r.md5.eq_ignore_ascii_case(&md5)).count() + self.stable_imported.iter().filter(|r| r.md5.eq_ignore_ascii_case(&md5)).count();
        let kept: Vec<&ScoreRecord> = self.records.iter().filter(|r| r.md5 != md5).collect();
        let removed = self.records.len() - kept.len();
        if removed == 0 {
            self.imported.retain(|r| !r.md5.eq_ignore_ascii_case(&md5));
            self.stable_imported.retain(|r| !r.md5.eq_ignore_ascii_case(&md5));
            return Ok(imported_removed);
        }
        if let Some(path) = &self.path {
            let mut text = String::new();
            for r in &kept {
                text.push_str(&r.to_line());
                text.push('\n');
            }
            let tmp = path.with_extension("log.tmp");
            std::fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
            if let Err(e) = std::fs::rename(&tmp, path) {
                let _ = std::fs::remove_file(&tmp);
                return Err(format!("cannot replace {}: {e}", path.display()));
            }
        }
        self.imported.retain(|r| !r.md5.eq_ignore_ascii_case(&md5));
        self.stable_imported.retain(|r| !r.md5.eq_ignore_ascii_case(&md5));
        self.records.retain(|r| r.md5 != md5);
        Ok(removed + imported_removed)
    }

    /// Maintenance's "Delete ALL scores": every play osu-rs saved goes from memory and from the file (written
    /// again empty, through a temp file, so a failure leaves the old file whole). The imported lazer and stable plays are
    /// read-only copies held for this session only: they stay listed, exactly as lazer's library data survives
    /// (unlike `clear_map`, which hides one difficulty's imported plays so its list is empty). Returns how many
    /// saved plays went.
    pub fn clear_all(&mut self) -> Result<usize, String> {
        let removed = self.records.len();
        if removed == 0 {
            return Ok(0);
        }
        if let Some(path) = &self.path {
            let tmp = path.with_extension("log.tmp");
            std::fs::write(&tmp, "").map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
            std::fs::rename(&tmp, path).map_err(|e| format!("cannot replace {}: {e}", path.display()))?;
        }
        self.records.clear();
        Ok(removed)
    }

    /// Each difficulty's top rank, by lazer's rule (`BeatmapCarousel.GetBeatmapInfoGuidToTopRankMapping`): the
    /// highest score's rank wins (ties: the earlier play), fails included, imported lazer plays included.
    /// Keys are the difficulties' MD5s (lowercase).
    pub fn top_ranks(&self) -> std::collections::HashMap<String, String> {
        let mut v: Vec<&ScoreRecord> = deduped(self.records.iter().chain(&self.imported).chain(&self.stable_imported).collect());
        v.sort_by(|a, b| better(a, b));
        let mut out = std::collections::HashMap::new();
        for r in v {
            out.entry(r.md5.to_ascii_lowercase()).or_insert_with(|| r.rank.clone());
        }
        out
    }

    /// lazer: `ScoreManager.Delete(score)` from the leaderboard's context menu: the play of this difficulty made at `date_ms` goes. A
    /// play of the player's lazer (`imported`, read-only) is hidden for this session only. The file is written again without the play (a
    /// temp file, then a rename). Returns whether a play went.
    pub fn delete(&mut self, md5: &str, date_ms: i64) -> Result<bool, String> {
        let md5 = md5.to_ascii_lowercase();
        let hit = |r: &ScoreRecord| r.md5 == md5 && r.date_ms == date_ms;
        let hid_imported = self.imported.iter().any(&hit) || self.stable_imported.iter().any(&hit);
        if !self.records.iter().any(hit) {
            self.imported.retain(|r| !hit(r));
            self.stable_imported.retain(|r| !hit(r));
            return Ok(hid_imported);
        }
        // the file first: only after the write succeeded is the play hidden in memory (imported one included),
        // so a failed write leaves everything listed as before
        if let Some(path) = &self.path {
            let mut text = String::new();
            for r in self.records.iter().filter(|r| !hit(r)) {
                text.push_str(&r.to_line());
                text.push('\n');
            }
            let tmp = path.with_extension("log.tmp");
            std::fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
            if let Err(e) = std::fs::rename(&tmp, path) {
                let _ = std::fs::remove_file(&tmp);
                return Err(format!("cannot replace {}: {e}", path.display()));
            }
        }
        self.imported.retain(|r| !hit(r));
        self.stable_imported.retain(|r| !hit(r));
        self.records.retain(|r| !hit(r));
        Ok(true)
    }

    /// The plays of one difficulty, best first. `passed_only` leaves out fails (what stable lists).
    pub fn for_map(&self, md5: &str, passed_only: bool) -> Vec<&ScoreRecord> {
        let md5 = md5.to_ascii_lowercase();
        let mut v: Vec<&ScoreRecord> = deduped(
            self.records.iter().chain(&self.imported).chain(&self.stable_imported).filter(|r| r.md5 == md5 && (!passed_only || r.passed)).collect(),
        );
        v.sort_by(|a, b| better(a, b));
        v
    }

    /// The best passed play of a difficulty.
    pub fn best(&self, md5: &str) -> Option<&ScoreRecord> {
        self.for_map(md5, true).into_iter().next()
    }
}

/// The file exists, is not empty and does not end in a newline. Reads the last byte only.
fn last_byte_is_torn(path: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else { return false };
    let mut b = [0u8; 1];
    f.seek(SeekFrom::End(-1)).and_then(|_| f.read_exact(&mut b)).is_ok() && b[0] != b'\n'
}

/// Appends `line` and a newline in one write. A file that does not end in a newline (a torn last line) gets one first,
/// so the new play never glues onto the torn one.
fn append_line(path: &Path, line: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    let torn = last_byte_is_torn(path);
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    let mut data = String::with_capacity(line.len() + 2);
    if torn {
        data.push('\n');
    }
    data.push_str(line);
    data.push('\n');
    f.write_all(data.as_bytes()).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    f.sync_all().map_err(|e| format!("cannot flush {}: {e}", path.display()))
}

// ---- the store of this process ----

static STORE: OnceLock<Mutex<ScoreStore>> = OnceLock::new();
static VERSION: AtomicU64 = AtomicU64::new(1);

fn store() -> &'static Mutex<ScoreStore> {
    STORE.get_or_init(|| Mutex::new(ScoreStore::open(ScoreStore::default_path())))
}

/// Changes whenever a play is saved or the score display mode changes: a screen showing scores reloads them when it differs from what
/// it has.
pub fn version() -> u64 {
    VERSION.load(Ordering::Acquire) * 2 + u64::from(crate::settings::classic_score())
}

/// Saves a play. An error is returned for the caller to tell the player; the play stays in memory either way.
pub fn record(rec: ScoreRecord) -> Result<(), String> {
    let mut g = store().lock().map_err(|_| "score store is poisoned".to_string())?;
    let r = g.add(rec);
    VERSION.fetch_add(1, Ordering::Release);
    r
}

/// Test builds only: serializes the tests that drive the one process-wide score store (and, through it, the
/// live settings) through [`import_lazer`]/[`records_for`]. Under `cargo test` one binary's tests are threads
/// of one process, so a sibling's `import_lazer(Vec::new())` at its end (or its own import) can land between
/// another test's import and its read and make the score vanish mid-test. Hold the guard for the whole test.
/// Under nextest each test is its own process and the lock is uncontended.
#[cfg(test)]
pub(crate) fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(())).lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Lists the scores of the player's lazer with the saved plays (see `lazer_scores.rs`); they replace the ones imported before.
pub fn import_lazer(records: Vec<ScoreRecord>) {
    if let Ok(mut g) = store().lock() {
        g.imported = records;
        VERSION.fetch_add(1, Ordering::Release);
    }
}

/// Lists the scores of the player's osu! stable with the saved plays (see `stable_scores.rs`); they replace the stable ones imported
/// before and leave the lazer-imported ones (and the reverse, [`import_lazer`]) untouched.
pub fn import_stable(records: Vec<ScoreRecord>) {
    if let Ok(mut g) = store().lock() {
        g.stable_imported = records;
        VERSION.fetch_add(1, Ordering::Release);
    }
}

/// Removes every saved play of a difficulty (the Options popover's "Clear all local scores"). Returns how many went.
pub fn clear_map(md5: &str) -> Result<usize, String> {
    let mut g = store().lock().map_err(|_| "score store is poisoned".to_string())?;
    let r = g.clear_map(md5);
    if r.is_ok() {
        VERSION.fetch_add(1, Ordering::Release);
    }
    r
}

/// Maintenance's "Delete ALL scores": removes every play osu-rs saved (the imported lazer plays stay listed).
/// Returns how many saved plays went.
pub fn delete_all_saved() -> Result<usize, String> {
    let mut g = store().lock().map_err(|_| "score store is poisoned".to_string())?;
    let r = g.clear_all();
    VERSION.fetch_add(1, Ordering::Release);
    r
}

/// Removes one play (the leaderboard menu's "Delete", after its hold-to-confirm dialog). Returns whether a play went.
pub fn delete_score(md5: &str, date_ms: i64) -> Result<bool, String> {
    let mut g = store().lock().map_err(|_| "score store is poisoned".to_string())?;
    let r = g.delete(md5, date_ms);
    if r.is_ok() {
        VERSION.fetch_add(1, Ordering::Release);
    }
    r
}

/// The best passed score of a difficulty so far.
pub fn best_score(md5: &str) -> Option<u64> {
    store().lock().ok()?.best(md5).map(|r| r.score)
}

/// The rows the song select lists for a difficulty (passes only), best first.
pub fn rows_for(md5: &str) -> Vec<ScoreRow> {
    store().lock().map(|g| g.for_map(md5, true).into_iter().map(ScoreRecord::row).collect()).unwrap_or_default()
}

/// Each difficulty's top rank over all local plays (saved and imported), for song select's Rank Achieved grouping.
pub fn top_ranks() -> std::collections::HashMap<String, String> {
    store().lock().map(|g| g.top_ranks()).unwrap_or_default()
}

/// The saved scores of a difficulty as the in-play scoreboard compares them: `(standardised score, combo)`, best first. The scoreboard
/// ranks the play's own standardised score against them, whatever the display mode.
pub fn board_for(md5: &str) -> Vec<(u64, u32)> {
    store().lock().map(|g| g.for_map(md5, true).into_iter().map(|r| (r.score, r.max_combo)).collect()).unwrap_or_default()
}

/// The passed plays of a difficulty, best first (the results screen's other panels).
pub fn records_for(md5: &str) -> Vec<ScoreRecord> {
    store().lock().map(|g| g.for_map(md5, true).into_iter().cloned().collect()).unwrap_or_default()
}

/// Now, ms since 1970 UTC.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn sample(md5: &str, score: u64, date_ms: i64, passed: bool) -> ScoreRecord {
        ScoreRecord {
            md5: md5.into(),
            set_id: Some(123),
            title: "Artist - Title [Insane]".into(),
            difficulty: "Insane".into(),
            date_ms,
            score,
            accuracy: 0.9731,
            max_combo: 345,
            great: 300,
            ok: 12,
            meh: 3,
            miss: 1,
            tick_hit: 40,
            tick_miss: 2,
            tail_hit: 20,
            tail_miss: 1,
            max_basic: 357,
            mods: vec!["HD".into(), "DT".into()],
            mod_specs: Vec::new(),
            rate: 1.5,
            offset_fixed_ms: -10.0,
            offset_beatmap_ms: 12.1,
            offset_extra_ms: 0.0,
            passed,
            rank: grade(0.9731, 1, true, !passed).into(),
            unstable_rate: Some(95.25),
            hit_errors: vec![(1000, -3.5), (1200, 4.0), (1500, 0.0)],
            hit_results: vec![4, 4, 4],
            spinner: SpinnerCounts { small_hit: 20, small_max: 24, large_hit: 3, large_max: 5 },
        }
    }

    /// The settings of the map mods are in the line, and a line written before them (no `mod_specs`) still reads, with none.
    #[test]
    fn the_mod_settings_of_a_play_are_saved_and_old_lines_still_read() {
        let mods = osu_core::Mods::from_codes("HD+MR:Reflection=Vertical+RD:Seed=5;AngleSharpness=9.5").unwrap();
        let specs = mod_specs_of(&mods, true);
        assert_eq!(specs, ["HD:OnlyFadeApproachCircles=true", "MR:Reflection=Vertical", "RD:Seed=5;AngleSharpness=9.5"]);
        let mut rec = sample("aaaa", 5, 1, true);
        rec.mod_specs = specs;
        assert_eq!(ScoreRecord::from_line(&rec.to_line()), Some(rec.clone()));
        assert_eq!(spec_settings(&rec.mod_specs, "RD"), Some(vec![("Seed", "5"), ("AngleSharpness", "9.5")]));
        assert_eq!(spec_settings(&rec.mod_specs, "TP"), None);
        // an old line: the same JSON without the field (and its checksum)
        let line = rec.to_line();
        let text = line.split_once(' ').unwrap().1;
        let mut d: serde_json::Value = serde_json::from_str(text).unwrap();
        d.as_object_mut().unwrap().remove("mod_specs");
        let old = d.to_string();
        let old_line = format!("{:08x} {old}", crc32(old.as_bytes()));
        let back = ScoreRecord::from_line(&old_line).unwrap();
        assert!(back.mod_specs.is_empty());
        assert_eq!(back.mods, rec.mods);
        // Target Practice and Classic
        let more = osu_core::Mods::from_codes("TP:Seed=3;Metronome=false+CL:NoSliderHeadAccuracy=false").unwrap();
        let specs = mod_specs_of(&more, false);
        assert!(specs.contains(&"TP:Seed=3;Metronome=false".to_string()));
        assert!(specs.iter().any(|s| s.starts_with("CL:NoSliderHeadAccuracy=false;")));
    }

    fn temp_path(name: &str) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("scores").join(name);
        (dir, p)
    }

    /// The Options popover's "Clear all local scores": every play of one difficulty goes from memory and from the file, the rest stays.
    #[test]
    fn clearing_a_difficulty_removes_its_plays_from_the_file() {
        let (_dir, p) = temp_path("clear.log");
        let mut store = ScoreStore::open(Some(p.clone()));
        store.add(sample("aaaa", 100, 1, true)).unwrap();
        store.add(sample("bbbb", 200, 2, true)).unwrap();
        store.add(sample("aaaa", 50, 3, false)).unwrap();
        assert_eq!(store.clear_map("AAAA"), Ok(2));
        assert_eq!(store.len(), 1);
        assert_eq!(store.clear_map("aaaa"), Ok(0));
        let again = ScoreStore::open(Some(p));
        assert_eq!(again.len(), 1);
        assert_eq!(again.best("bbbb").map(|r| r.score), Some(200));
    }

    /// "Clear all local scores" also hides the imported lazer plays of the difficulty (as `delete` hides one), so the
    /// list is empty afterwards; other difficulties keep theirs.
    #[test]
    fn clearing_a_difficulty_hides_its_imported_lazer_plays() {
        let mut store = ScoreStore::default();
        store.add(sample("aaaa", 100, 1, true)).unwrap();
        store.imported = vec![sample("aaaa", 900, 2, true), sample("bbbb", 800, 3, true)];
        assert_eq!(store.for_map("aaaa", true).len(), 2);
        assert_eq!(store.clear_map("aaaa"), Ok(2), "the saved play and the imported one went");
        assert!(store.for_map("aaaa", true).is_empty(), "nothing of the difficulty is listed any more");
        assert_eq!(store.for_map("bbbb", true).len(), 1, "the other difficulty keeps its imported play");
        assert_eq!(store.clear_map("aaaa"), Ok(0));
    }

    /// The stable-imported plays list with the saved and lazer-imported ones, a play held by more than one source listed
    /// once (the saved copy, then the lazer one, wins), and clearing or deleting hides the stable copies too.
    #[test]
    fn stable_imported_plays_are_listed_with_the_others_and_once() {
        let mut stable_dup = sample("aaaa", 900, 2, true);
        stable_dup.great = 1;
        let mut s = ScoreStore { imported: vec![sample("aaaa", 900, 2, true)], stable_imported: vec![stable_dup, sample("bbbb", 800, 3, true)], ..ScoreStore::default() };
        let listed = s.for_map("aaaa", true);
        assert_eq!(listed.len(), 1, "the lazer and stable copies of one play are listed once");
        assert_eq!(listed[0].great, 300, "the lazer copy is kept over the stable one");
        assert_eq!(s.for_map("bbbb", true).len(), 1, "a stable-only play is listed");

        let mut saved = sample("aaaa", 900, 2, true);
        saved.great = 999;
        s.add(saved).unwrap();
        let listed = s.for_map("aaaa", true);
        assert_eq!(listed.len(), 1, "the saved copy of the same play is listed once too");
        assert_eq!(listed[0].great, 999, "the saved copy wins");

        assert_eq!(s.clear_map("bbbb"), Ok(1), "clearing hides the stable play of the difficulty");
        assert!(s.for_map("bbbb", true).is_empty());
        assert_eq!(s.delete("aaaa", 2), Ok(true));
        assert!(s.for_map("aaaa", true).is_empty(), "deleting hides every copy of the play");
    }

    /// A failed write (the temp file's path is a folder here) changes nothing in memory: the saved plays stay
    /// and the imported lazer plays are not hidden early — `delete` and `clear_map` hide them only after the
    /// file write succeeded. The old file is whole either way.
    #[test]
    fn a_failed_delete_and_clear_write_keep_saved_and_imported_plays() {
        let (_dir, p) = temp_path("failed-write.log");
        let mut store = ScoreStore::open(Some(p.clone()));
        store.add(sample("aaaa", 100, 1, true)).unwrap();
        store.add(sample("bbbb", 200, 2, true)).unwrap();
        // the imported plays are of other dates than the saved ones, so they list beside them: duplicates are
        // keyed on (difficulty MD5, date), and a copy of the same date would list once (the saved one).
        store.imported = vec![sample("aaaa", 900, 11, true), sample("bbbb", 800, 12, true)];
        std::fs::create_dir_all(p.with_extension("log.tmp")).unwrap();

        assert!(store.delete("aaaa", 1).is_err());
        assert_eq!(store.len(), 2, "the saved plays stay");
        assert_eq!(store.for_map("aaaa", true).len(), 2, "the imported play is not hidden either");
        assert!(store.clear_map("bbbb").is_err());
        assert_eq!(store.len(), 2);
        assert_eq!(store.for_map("bbbb", true).len(), 2, "clearing the difficulty hides nothing after a failed write");
        let again = ScoreStore::open(Some(p.clone()));
        assert_eq!(again.len(), 2, "the file is whole");

        std::fs::remove_dir(p.with_extension("log.tmp")).unwrap();
        assert_eq!(store.delete("aaaa", 1), Ok(true));
        assert_eq!(store.for_map("aaaa", true).len(), 1, "after a successful write the saved play is gone, the imported play of another date stays");
        assert_eq!(store.for_map("aaaa", true)[0].score, 900);
        assert_eq!(store.clear_map("bbbb"), Ok(2));
        assert!(store.for_map("bbbb", true).is_empty());
    }

    /// Maintenance's "Delete ALL scores": every saved play goes (memory and file), but the imported lazer plays
    /// stay listed (they are lazer's, read-only here): the opposite of `clear_map`'s imported hiding.
    #[test]
    fn deleting_all_scores_removes_only_the_saved_plays() {
        let (_dir, p) = temp_path("clear-all.log");
        let mut store = ScoreStore::open(Some(p.clone()));
        store.add(sample("aaaa", 100, 1, true)).unwrap();
        store.add(sample("bbbb", 200, 2, true)).unwrap();
        store.imported = vec![sample("aaaa", 900, 3, true), sample("cccc", 800, 4, true)];
        assert_eq!(store.clear_all(), Ok(2));
        assert!(store.records.is_empty(), "the saved plays went");
        assert_eq!(store.len(), 0);
        assert_eq!(store.clear_all(), Ok(0), "a second delete finds nothing saved");
        // the imported lazer plays survive, listed as before
        assert_eq!(store.for_map("aaaa", true).len(), 1);
        assert_eq!(store.for_map("aaaa", true)[0].score, 900);
        assert_eq!(store.for_map("cccc", true).len(), 1);
        let again = ScoreStore::open(Some(p));
        assert_eq!(again.len(), 0, "the file holds no saved play any more");
        assert_eq!(again.skipped, 0);
    }

    /// lazer: `GetBeatmapInfoGuidToTopRankMapping`: by total score (then date), the first play of each difficulty
    /// gives its rank - a lower score's better rank does not win, fails count, imported plays count.
    #[test]
    fn top_ranks_follow_the_highest_score() {
        let mut s = ScoreStore::default();
        let mut low = sample("aaaa", 500, 5, true);
        low.rank = "X".into();
        let mut high = sample("aaaa", 900, 9, true);
        high.rank = "S".into();
        let mut fail = sample("bbbb", 100, 1, false);
        fail.rank = "F".into();
        s.add(low).unwrap();
        s.add(high).unwrap();
        s.add(fail).unwrap();
        let mut imported = sample("cccc", 10, 1, true);
        imported.rank = "XH".into();
        s.imported = vec![imported];
        let ranks = s.top_ranks();
        assert_eq!(ranks.get("aaaa").map(String::as_str), Some("S"), "the highest score's rank, not the best rank");
        assert_eq!(ranks.get("bbbb").map(String::as_str), Some("F"));
        assert_eq!(ranks.get("cccc").map(String::as_str), Some("XH"), "imported plays count");
        assert!(!ranks.contains_key("dddd"));
    }

    #[test]
    fn deleting_one_play_leaves_the_others_and_the_file() {
        let (_d, p) = temp_path("scores-v1.log");
        let mut s = ScoreStore::open(Some(p.clone()));
        s.add(sample("aaaa", 900_000, 1_000, true)).unwrap();
        s.add(sample("aaaa", 800_000, 2_000, true)).unwrap();
        assert_eq!(s.delete("aaaa", 1_000), Ok(true));
        assert_eq!(s.delete("aaaa", 1_000), Ok(false));
        let again = ScoreStore::open(Some(p));
        assert_eq!(again.len(), 1);
        assert_eq!(again.for_map("aaaa", false)[0].date_ms, 2_000);
    }

    #[test]
    fn a_play_survives_save_and_load() {
        let (_d, p) = temp_path("scores-v1.log");
        let mut s = ScoreStore::open(Some(p.clone()));
        assert!(s.is_empty());
        let a = sample("aaaa", 900_000, 1_000, true);
        let mut b = sample("bbbb", 500_000, 2_000, false);
        b.set_id = None;
        b.unstable_rate = None;
        b.title = "Zażółć \"quotes\" and \\ and [brackets] \u{1F3B5}".into();
        s.add(a.clone()).unwrap();
        s.add(b.clone()).unwrap();
        let again = ScoreStore::open(Some(p));
        assert_eq!(again.skipped, 0);
        assert_eq!(again.records, vec![a, b]);
    }

    #[test]
    fn a_torn_last_line_is_skipped_and_the_next_save_starts_clean() {
        let (_d, p) = temp_path("scores-v1.log");
        let mut s = ScoreStore::open(Some(p.clone()));
        s.add(sample("aaaa", 100, 1, true)).unwrap();
        s.add(sample("aaaa", 200, 2, true)).unwrap();
        // Cut the file in the middle of the second line.
        let bytes = std::fs::read(&p).unwrap();
        let first_end = bytes.iter().position(|b| *b == b'\n').unwrap() + 1;
        std::fs::write(&p, &bytes[..first_end + 40]).unwrap();
        let mut s = ScoreStore::open(Some(p.clone()));
        assert_eq!((s.len(), s.skipped), (1, 1));
        s.add(sample("aaaa", 300, 3, true)).unwrap();
        let s = ScoreStore::open(Some(p));
        let scores: Vec<u64> = s.records.iter().map(|r| r.score).collect();
        assert_eq!(scores, vec![100, 300]);
        assert_eq!(s.skipped, 1, "the torn line is still there, the new play is not glued to it");
    }

    #[test]
    fn damage_in_the_middle_loses_only_that_play() {
        let (_d, p) = temp_path("scores-v1.log");
        let mut s = ScoreStore::open(Some(p.clone()));
        for (i, sc) in [10u64, 20, 30].iter().enumerate() {
            s.add(sample("aaaa", *sc, i as i64, true)).unwrap();
        }
        let mut text = std::fs::read_to_string(&p).unwrap();
        // Flip a digit of the second play's score: the checksum no longer fits.
        let at = text.match_indices("\"score\":20").next().unwrap().0 + "\"score\":2".len();
        text.replace_range(at..at + 1, "7");
        std::fs::write(&p, text).unwrap();
        let s = ScoreStore::open(Some(p));
        assert_eq!(s.records.iter().map(|r| r.score).collect::<Vec<_>>(), vec![10, 30]);
        assert_eq!(s.skipped, 1);
    }

    #[test]
    fn garbage_and_other_versions_are_not_fatal() {
        let (_d, p) = temp_path("scores-v1.log");
        let good = sample("aaaa", 5, 1, true).to_line();
        let future = {
            let text = r#"{"v":2,"md5":"aaaa"}"#;
            format!("{:08x} {text}", crc32(text.as_bytes()))
        };
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, format!("not a score\n\n{future}\n\u{0}\u{0}\n{good}\n12345678 {{}}\n")).unwrap();
        let s = ScoreStore::open(Some(p));
        assert_eq!(s.len(), 1);
        assert_eq!(s.skipped, 4);
    }

    #[test]
    fn best_first_by_score_then_the_older() {
        let mut s = ScoreStore::default();
        s.add(sample("aaaa", 500, 30, true)).unwrap();
        s.add(sample("aaaa", 900, 20, true)).unwrap();
        s.add(sample("aaaa", 500, 10, true)).unwrap();
        s.add(sample("aaaa", 999, 40, false)).unwrap();
        s.add(sample("bbbb", 1000, 50, true)).unwrap();
        let all: Vec<(u64, i64)> = s.for_map("AAAA", false).iter().map(|r| (r.score, r.date_ms)).collect();
        assert_eq!(all, vec![(999, 40), (900, 20), (500, 10), (500, 30)]);
        let passed: Vec<u64> = s.for_map("aaaa", true).iter().map(|r| r.score).collect();
        assert_eq!(passed, vec![900, 500, 500]);
        assert_eq!(s.best("aaaa").map(|r| r.score), Some(900), "a fail is never the best");
        assert!(s.best("cccc").is_none());
    }

    #[test]
    fn the_row_shows_what_stable_shows() {
        let r = sample("aaaa", 1_234_567, 7, true).row();
        assert_eq!((r.name.as_str(), r.score, r.combo, r.mods.as_str(), r.rank.as_str()), ("Player", 1_234_567, 345, "HDDT", "A"));
    }

    // lazer: ScoreProcessor.RankFromScore, OsuScoreProcessor.RankFromScore, ModHidden.AdjustRank, ScoreProcessor.FailScore.
    #[test]
    fn hidden_and_flashlight_turn_x_and_s_silver() {
        for (codes, silver) in [(vec!["HD"], true), (vec!["FL"], true), (vec!["NF", "FL", "DT"], true), (vec!["TC"], false), (vec!["DT", "NF"], false), (vec![], false)] {
            assert_eq!(silver_mods(&codes), silver, "{codes:?}");
        }
        assert_eq!(grade(1.0, 0, silver_mods(&["FL"]), false), "XH");
        assert_eq!(grade(0.97, 0, silver_mods(&["FL"]), false), "SH");
        assert_eq!(grade(0.97, 1, silver_mods(&["FL"]), false), "A");
        assert_eq!(grade(0.97, 0, silver_mods(&["TC"]), false), "S");
        assert_eq!(grade(1.0, 0, silver_mods(&["HD"]), true), "F");
    }

    #[test]
    fn grades_follow_lazers_cutoffs() {
        let g = |acc, miss, hd| grade(acc, miss, hd, false);
        // Cutoffs are inclusive from above: 1 is X (an exact comparison), .95 .9 .8 .7 the others.
        assert_eq!(g(1.0, 0, false), "X");
        assert_eq!(g(0.999_999, 0, false), "S");
        assert_eq!(g(0.95, 0, false), "S");
        assert_eq!(g(0.949_999, 0, false), "A");
        assert_eq!(g(0.9, 0, false), "A");
        assert_eq!(g(0.899_999, 0, false), "B");
        assert_eq!(g(0.8, 0, false), "B");
        assert_eq!(g(0.799_999, 0, false), "C");
        assert_eq!(g(0.7, 0, false), "C");
        assert_eq!(g(0.699_999, 0, false), "D");
        assert_eq!(g(0.0, 5, false), "D");
        // A miss caps S at A (OsuScoreProcessor); below S a miss changes nothing.
        assert_eq!(g(0.99, 1, false), "A");
        assert_eq!(g(0.92, 1, false), "A");
        assert_eq!(g(0.85, 4, false), "B");
        // Hidden turns X and S silver and nothing else.
        assert_eq!(g(1.0, 0, true), "XH");
        assert_eq!(g(0.97, 0, true), "SH");
        assert_eq!(g(0.97, 1, true), "A");
        assert_eq!(g(0.85, 0, true), "B");
        // A failed play is F whatever its accuracy.
        assert_eq!(grade(0.99, 0, false, true), "F");
    }

    #[test]
    fn crc32_matches_the_standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }
}
