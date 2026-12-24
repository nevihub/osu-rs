//! The data under the local profile page: every play on this PC (osu-rs's own, lazer's and stable's, each
//! once, see [`crate::scores::all_plays`]) with its pp, and the totals a profile page shows: total pp,
//! weighted accuracy, play count, the best-performance list with its weights, total pp over time, plays
//! per month and the recent plays. No drawing types live here; a screen reads [`cached`] (or calls
//! [`refresh`]) and draws the [`Profile`].
//!
//! Only passed plays earn pp, and only the best play (highest pp) per map enters the weighted list.
//! Total pp uses osu!'s weighting, no bonus pp: the best play i (from 0) counts `pp * 0.95^i`.
//! The 0.95 weight is the one lazers profile ranks use: `Math.Pow(0.95, index)` in
//! `PaginatedScoreContainer.cs`, shown as `PP * weight` by `DrawableProfileWeightedScore`.
//!
//! pp is worked out off the window thread ([`start`]/[`refresh`], pattern of `stable_collections`): each
//! map is parsed once per (map, mods) group and the difficulty work is reused for the plays of that
//! group, through the same calculators the results screen uses
//! ([`crate::lazer_flow::performance_breakdown`]'s `pp_inputs` + `osu_pp`), so a play shows the same pp
//! in both places; a test pins that equality. Results are kept in a disk cache beside the scores file
//! ([`default_cache_path`], never in the lazer or stable folders), keyed on the play's pp inputs and
//! dropped whole when [`PP_CACHE_VERSION`] changes, so a second start recomputes nothing.

use crate::scores::{PlaySource, ScoreRecord};
use osu_library::{DifficultyRef, Library, SetId};
use serde_json::json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The pp cache format/version: entries written under another version are dropped whole on load. Bump
/// when the pp calculation (osu-pp) or the cache key's fields change.
pub const PP_CACHE_VERSION: u64 = 1;

/// How many newest plays [`Profile::build`] keeps as recent plays.
pub const RECENT_LIMIT: usize = 50;

/// One play with its pp (`None` for a failed play, a play whose map is not in the library, or a play
/// whose pp could not be calculated).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayWithPp {
    pub record: ScoreRecord,
    pub source: PlaySource,
    pub pp: Option<f64>,
}

/// A best-performance row: the best passed play of one map, its index weight and weighted pp.
#[derive(Clone, Debug, PartialEq)]
pub struct BestPerformance {
    pub record: ScoreRecord,
    pub source: PlaySource,
    /// The play's pp.
    pub pp: f64,
    /// `0.95^i` for this row's index i in the best list.
    pub weight: f64,
    /// `pp * weight`.
    pub weighted_pp: f64,
}

/// Total pp as it stood at one month's end (UTC).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonthPoint {
    pub year: i32,
    /// 1..=12.
    pub month: u32,
    /// The last millisecond of the month, ms since 1970 UTC.
    pub end_ms: i64,
    pub total_pp: f64,
}

/// Plays (failed included) in one calendar month (UTC).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonthPlays {
    pub year: i32,
    /// 1..=12.
    pub month: u32,
    pub plays: u32,
}

/// A recent play: the newest plays first, failed included, each with its source and pp if it earned any.
#[derive(Clone, Debug, PartialEq)]
pub struct RecentPlay {
    pub record: ScoreRecord,
    pub source: PlaySource,
    pub pp: Option<f64>,
}

/// The profile page's data, built by [`Profile::build`] from the plays and their pp.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Profile {
    /// Sum of the best list's weighted pp (`0.95^i`, no bonus pp).
    pub total_pp: f64,
    /// Weighted accuracy over the best list; 0 with no best plays. See the shortcut note at its calculation.
    pub accuracy: f64,
    /// Every play, failed included.
    pub play_count: usize,
    /// Distinct map MD5s over every play, failed included.
    pub maps_played: usize,
    /// Best passed play per map, pp descending, each with its weight.
    pub best_performance: Vec<BestPerformance>,
    /// One point per month end from the first pp-earning play's month to the last one's, inclusive
    /// (months without a play carry the total forward).
    pub pp_over_time: Vec<MonthPoint>,
    /// One entry per month from the first play's month to the last one's, inclusive (zero-filled).
    pub plays_per_month: Vec<MonthPlays>,
    /// Newest [`RECENT_LIMIT`] plays by date, failed included.
    pub recent: Vec<RecentPlay>,
    /// Sum of the passed plays' scores (lazer's `RankedScore` as far as local plays know it).
    pub ranked_score: u64,
    /// Sum of every play's score (lazer's `TotalScore`).
    pub total_score: u64,
    /// Hit objects hit over every play (lazer's `TotalHits`): 300s, 100s, 50s, large ticks and slider ends.
    pub total_hits: u64,
    /// The largest combo of any play (lazer's `MaxCombo`).
    pub max_combo: u64,
    /// Passed plays per grade [XH, X, SH, S, A] (lazer's `GradesCount`).
    pub grade_counts: [u64; 5],
    /// Seconds spent playing (lazer's `PlayTime`): each play's map length at its rate, for maps the library
    /// knows a length for; filled by the pp pass ([`run_pass`]), 0 from [`Profile::build`] alone.
    pub play_time_seconds: u64,
    /// The earliest play's date (ms since 1970 UTC), for the header's "Joined" line; `None` with no plays.
    pub first_play_ms: Option<i64>,
}

// lazer: osu.Game/Overlays/Profile/Sections/Ranks/PaginatedScoreContainer.cs (Math.Pow(0.95, index))
fn weight_at(index: usize) -> f64 {
    0.95f64.powf(index as f64)
}

/// The weighted total of a set of best pps, highest first (no bonus pp).
fn weighted_total(pp_of_bests: &mut [f64]) -> f64 {
    pp_of_bests.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    pp_of_bests.iter().enumerate().map(|(i, pp)| pp * weight_at(i)).sum()
}

impl Profile {
    /// Builds the profile from the plays and their pp. A play with no pp (failed, map missing, or not
    /// calculated yet) counts as a play but earns nothing and stays out of every pp figure; a
    /// non-finite pp is treated as no pp.
    pub fn build(plays: &[PlayWithPp]) -> Profile {
        let earned = |p: &PlayWithPp| p.record.passed && p.pp.is_some_and(|v| v.is_finite());

        // Best passed play per map (highest pp; the earlier play wins a tie), then pp descending.
        let mut best_of: HashMap<String, &PlayWithPp> = HashMap::new();
        for play in plays.iter().filter(|p| earned(p)) {
            let key = play.record.md5.to_ascii_lowercase();
            let replace = match best_of.get(&key) {
                None => true,
                Some(cur) => {
                    let (pp, cur_pp) = (play.pp.unwrap_or(0.0), cur.pp.unwrap_or(0.0));
                    pp > cur_pp || (pp == cur_pp && play.record.date_ms < cur.record.date_ms)
                }
            };
            if replace {
                best_of.insert(key, play);
            }
        }
        let mut bests: Vec<&PlayWithPp> = best_of.into_values().collect();
        bests.sort_by(|a, b| {
            b.pp.unwrap_or(0.0)
                .partial_cmp(&a.pp.unwrap_or(0.0))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(a.record.date_ms.cmp(&b.record.date_ms))
                .then_with(|| a.record.md5.cmp(&b.record.md5))
        });

        let mut total_pp = 0.0;
        let mut weighted_accuracy = 0.0;
        let mut weight_sum = 0.0;
        let best_performance: Vec<BestPerformance> = bests
            .iter()
            .enumerate()
            .map(|(i, play)| {
                let pp = play.pp.unwrap_or(0.0);
                let weight = weight_at(i);
                total_pp += pp * weight;
                // shortcut: the server's accuracy weighting is not in lazer's source, so the best list's
                // weighted mean stands in, upgrade when that formula is available to port.
                weighted_accuracy += play.record.accuracy * weight;
                weight_sum += weight;
                BestPerformance { record: play.record.clone(), source: play.source, pp, weight, weighted_pp: pp * weight }
            })
            .collect();
        let accuracy = if weight_sum > 0.0 { weighted_accuracy / weight_sum } else { 0.0 };

        let mut grade_counts = [0u64; 5];
        for play in plays.iter().filter(|p| p.record.passed) {
            let slot = match crate::lazer_flow::rank_of(&play.record.rank) {
                osu_lazer::results::data::ScoreRank::XH => 0,
                osu_lazer::results::data::ScoreRank::X => 1,
                osu_lazer::results::data::ScoreRank::SH => 2,
                osu_lazer::results::data::ScoreRank::S => 3,
                osu_lazer::results::data::ScoreRank::A => 4,
                _ => continue,
            };
            grade_counts[slot] += 1;
        }
        Profile {
            total_pp,
            accuracy,
            play_count: plays.len(),
            maps_played: plays.iter().map(|p| p.record.md5.to_ascii_lowercase()).collect::<std::collections::HashSet<_>>().len(),
            best_performance,
            pp_over_time: pp_over_time(plays),
            plays_per_month: plays_per_month(plays),
            recent: recent_plays(plays),
            ranked_score: plays.iter().filter(|p| p.record.passed).map(|p| p.record.score).sum(),
            total_score: plays.iter().map(|p| p.record.score).sum(),
            total_hits: plays.iter().map(|p| u64::from(p.record.great) + u64::from(p.record.ok) + u64::from(p.record.meh) + u64::from(p.record.tick_hit) + u64::from(p.record.tail_hit)).sum(),
            max_combo: plays.iter().map(|p| u64::from(p.record.max_combo)).max().unwrap_or(0),
            grade_counts,
            play_time_seconds: 0,
            first_play_ms: plays.iter().map(|p| p.record.date_ms).min(),
        }
    }
}

/// One point per month end, built incrementally: the pp-earning plays are walked once in date order,
/// each map's best pp so far is kept (never re-derived per month), and at each month end the weighted
/// total of the bests standing then is taken.
fn pp_over_time(plays: &[PlayWithPp]) -> Vec<MonthPoint> {
    let mut earned: Vec<&PlayWithPp> = plays.iter().filter(|p| p.record.passed && p.pp.is_some_and(|v| v.is_finite())).collect();
    if earned.is_empty() {
        return Vec::new();
    }
    earned.sort_by_key(|p| p.record.date_ms);
    let first = month_index_of_ms(earned[0].record.date_ms);
    let last = month_index_of_ms(earned[earned.len() - 1].record.date_ms);
    let mut best_of: HashMap<String, f64> = HashMap::new();
    let mut at = 0;
    let mut out = Vec::with_capacity((last - first + 1) as usize);
    for month in first..=last {
        while at < earned.len() && month_index_of_ms(earned[at].record.date_ms) <= month {
            let play = earned[at];
            let key = play.record.md5.to_ascii_lowercase();
            let pp = play.pp.unwrap_or(0.0);
            let slot = best_of.entry(key).or_insert(pp);
            if pp > *slot {
                *slot = pp;
            }
            at += 1;
        }
        let mut standing: Vec<f64> = best_of.values().copied().collect();
        let (year, month_no) = year_month_of_index(month);
        out.push(MonthPoint { year, month: month_no, end_ms: month_end_ms(month), total_pp: weighted_total(&mut standing) });
    }
    out
}

/// Every month from the first play's to the last play's, inclusive, zero-filled.
fn plays_per_month(plays: &[PlayWithPp]) -> Vec<MonthPlays> {
    if plays.is_empty() {
        return Vec::new();
    }
    let (mut first, mut last) = (i64::MAX, i64::MIN);
    let mut counts: HashMap<i64, u32> = HashMap::new();
    for play in plays {
        let month = month_index_of_ms(play.record.date_ms);
        first = first.min(month);
        last = last.max(month);
        *counts.entry(month).or_default() += 1;
    }
    (first..=last)
        .map(|month| {
            let (year, month_no) = year_month_of_index(month);
            MonthPlays { year, month: month_no, plays: counts.get(&month).copied().unwrap_or(0) }
        })
        .collect()
}

/// The newest plays by date (the later play first; equal dates by map MD5, then source order kept by
/// the stable sort), failed included, capped at [`RECENT_LIMIT`].
fn recent_plays(plays: &[PlayWithPp]) -> Vec<RecentPlay> {
    let mut ordered: Vec<&PlayWithPp> = plays.iter().collect();
    ordered.sort_by(|a, b| b.record.date_ms.cmp(&a.record.date_ms).then_with(|| a.record.md5.cmp(&b.record.md5)));
    ordered
        .into_iter()
        .take(RECENT_LIMIT)
        .map(|p| RecentPlay { record: p.record.clone(), source: p.source, pp: p.pp.filter(|v| v.is_finite() && p.record.passed) })
        .collect()
}

/// The calendar month of `date_ms` as a single increasing index (year * 12 + month - 1), UTC.
fn month_index_of_ms(date_ms: i64) -> i64 {
    let (year, month, _) = civil_from_days(date_ms.div_euclid(86_400_000));
    year * 12 + (month as i64 - 1)
}

fn year_month_of_index(index: i64) -> (i32, u32) {
    (index.div_euclid(12) as i32, (index.rem_euclid(12) + 1) as u32)
}

/// The last millisecond of the month `index`, UTC.
fn month_end_ms(index: i64) -> i64 {
    let (year, month) = year_month_of_index(index);
    let (next_year, next_month) = if month == 12 { (i64::from(year) + 1, 1) } else { (i64::from(year), month + 1) };
    days_from_civil(next_year, next_month, 1) * 86_400_000 - 1
}

/// (year, month, day) of `z` days since 1970-01-01. Howard Hinnant's `civil_from_days`.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { year + 1 } else { year }, month, day)
}

/// Days since 1970-01-01 of a civil date. Howard Hinnant's `days_from_civil`.
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let mp = if month > 2 { i64::from(month - 3) } else { i64::from(month + 9) };
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The mods and score of a play as `osu_pp::Judged`, for the shared calculator (see [`pp_for_play`]):
/// the same fields [`crate::lazer_flow::pp_inputs`] puts in its `PerfScore`, over the same mods.
fn judged_of(rec: &ScoreRecord) -> osu_pp::Judged {
    osu_pp::Judged {
        max_combo: rec.max_combo,
        n300: rec.great,
        n100: rec.ok,
        n50: rec.meh,
        misses: rec.miss,
        slider_end_hits: rec.tail_hit,
        large_tick_hits: rec.tick_hit,
        large_tick_misses: rec.tick_miss,
        accuracy: Some(rec.accuracy),
        legacy_total_score: None,
    }
}

/// The pp of one passed play on the map `osu` (the bytes of its `.osu`), through the results screen's
/// code path ([`crate::lazer_flow::pp_inputs`] + `osu_pp`), so the two screens agree to the last digit.
/// `None` for a failed play or a map that cannot be calculated.
pub fn pp_for_play(rec: &ScoreRecord, osu: &[u8]) -> Option<f64> {
    if !rec.passed {
        return None;
    }
    let (mods, _) = crate::lazer_flow::pp_inputs(rec);
    let mut live = osu_pp::LivePp::new(osu, &mods).ok()?;
    live.last(judged_of(rec)).filter(|v| v.is_finite())
}

/// The disk-cache key of a play: every field its pp reads (map, date, judgements, accuracy, mods with
/// their settings, and the rate), so a changed play misses and is recomputed. The pp version is the
/// cache file's, not the key's (see [`PpCache::load`]).
pub fn play_cache_key(rec: &ScoreRecord) -> String {
    format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|mods={}|specs={}",
        rec.md5.to_ascii_lowercase(),
        rec.date_ms,
        rec.accuracy.to_bits(),
        rec.max_combo,
        rec.great,
        rec.ok,
        rec.meh,
        rec.miss,
        rec.tail_hit,
        rec.tick_miss,
        rec.rate.to_bits(),
        rec.mods.join(","),
        rec.mod_specs.join(","),
    )
}

/// The pp disk cache: play key to pp, under a [`PP_CACHE_VERSION`] (see [`PpCache::load`]).
#[derive(Clone, Debug, PartialEq)]
pub struct PpCache {
    version: u64,
    entries: HashMap<String, f64>,
}

impl Default for PpCache {
    fn default() -> Self {
        Self::new()
    }
}

impl PpCache {
    /// An empty cache at the current [`PP_CACHE_VERSION`].
    pub fn new() -> PpCache {
        PpCache { version: PP_CACHE_VERSION, entries: HashMap::new() }
    }

    /// The cache at `path`; a missing, unreadable, malformed or other-version file is an empty cache
    /// (the version change drops every entry, and this start recomputes them).
    pub fn load(path: &Path) -> PpCache {
        let Ok(text) = std::fs::read_to_string(path) else { return PpCache::new() };
        let Ok(doc) = serde_json::from_str::<serde_json::Value>(&text) else { return PpCache::new() };
        if doc.get("version").and_then(serde_json::Value::as_u64) != Some(PP_CACHE_VERSION) {
            return PpCache::new();
        }
        let Some(entries) = doc.get("entries").and_then(serde_json::Value::as_object) else { return PpCache::new() };
        let parsed: HashMap<String, f64> = entries.iter().filter_map(|(k, v)| v.as_f64().filter(|x| x.is_finite()).map(|x| (k.clone(), x))).collect();
        PpCache { version: PP_CACHE_VERSION, entries: parsed }
    }

    /// Writes the whole cache to `path` (its folder is created; the write goes to a `.tmp` sibling and
    /// is renamed over, on this folder of osu-rs's own data only).
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        }
        let text = json!({ "version": self.version, "entries": self.entries }).to_string();
        let mut tmp = path.as_os_str().to_os_string();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        std::fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path).map_err(|e| format!("cannot store {}: {e}", path.display()))
    }

    /// The version this cache holds its entries under.
    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn get(&self, key: &str) -> Option<f64> {
        self.entries.get(key).copied()
    }

    pub fn insert(&mut self, key: String, pp: f64) {
        if pp.is_finite() {
            self.entries.insert(key, pp);
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// What one pp pass did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PpStats {
    /// Passed plays whose pp was calculated in this pass.
    pub computed: usize,
    /// Passed plays whose pp came from the disk cache.
    pub from_cache: usize,
    /// Passed plays skipped because their map is not in the library (`osu_bytes_of` gave none).
    pub missing_map: usize,
    /// Passed plays whose map could not be calculated with their mods.
    pub uncalculable: usize,
    /// Passed plays in total. Failed plays earn no pp and are in none of the other counts.
    pub passed: usize,
}

/// Greatest common divisor free pp pass: gives every passed play in `plays` its pp, in place (failed
/// plays and plays with a missing or uncalculable map keep `pp: None`). Plays still missing from
/// `cache` are grouped by (map MD5, mods): each group parses its map and runs the difficulty
/// calculation once ([`osu_pp::LivePp`] advanced to the last object), then scores each play of the
/// group against that work, so a map with many plays is parsed once per distinct mod set, not per
/// play. `osu_bytes_of(md5)` (lowercase) gives a map's `.osu` bytes; it is called at most once per
/// map. New results are put in `cache` (the caller saves it). Background work only: this parses maps
/// and must never run on the window thread.
pub fn compute_pp(plays: &mut [PlayWithPp], cache: &mut PpCache, osu_bytes_of: &dyn Fn(&str) -> Option<Vec<u8>>) -> PpStats {
    let mut stats = PpStats::default();
    let mut pending: Vec<usize> = Vec::new();
    for (i, play) in plays.iter_mut().enumerate() {
        play.pp = None;
        if !play.record.passed {
            continue;
        }
        stats.passed += 1;
        match cache.get(&play_cache_key(&play.record)) {
            Some(pp) => {
                play.pp = Some(pp);
                stats.from_cache += 1;
            }
            None => pending.push(i),
        }
    }
    if pending.is_empty() {
        return stats;
    }

    // One group per (map, mods): the mods of a play are the results screen's (`pp_inputs`), keyed whole
    // (`ModsKey` covers every field of `osu_pp::Mods`), so the difficulty work of a group is exactly
    // the work each of its plays would do alone.
    let mut groups: HashMap<(String, osu_library::ModsKey), Vec<usize>> = HashMap::new();
    let mut mods_of: HashMap<(String, osu_library::ModsKey), osu_pp::Mods> = HashMap::new();
    for &i in &pending {
        let (mods, _) = crate::lazer_flow::pp_inputs(&plays[i].record);
        let key = (plays[i].record.md5.to_ascii_lowercase(), osu_library::ModsKey::from(&mods));
        mods_of.entry(key.clone()).or_insert(mods);
        groups.entry(key).or_default().push(i);
    }

    let mut bytes_of: HashMap<String, Option<Vec<u8>>> = HashMap::new();
    for ((md5, mods_key), idxs) in &groups {
        let bytes = bytes_of.entry(md5.clone()).or_insert_with(|| osu_bytes_of(md5));
        let Some(bytes) = bytes else {
            stats.missing_map += idxs.len();
            continue;
        };
        let mods = mods_of[&(md5.clone(), *mods_key)];
        let Ok(mut live) = osu_pp::LivePp::new(bytes, &mods) else {
            stats.uncalculable += idxs.len();
            continue;
        };
        // Advance the shared calculator to the last object once; every play of the group is then scored
        // against those final difficulty attributes.
        if live.last(judged_of(&plays[idxs[0]].record)).is_none() {
            stats.uncalculable += idxs.len();
            continue;
        }
        for &i in idxs {
            match live.current_performance(judged_of(&plays[i].record)).map(|p| p.total).filter(|v| v.is_finite()) {
                Some(pp) => {
                    plays[i].pp = Some(pp);
                    cache.insert(play_cache_key(&plays[i].record), pp);
                    stats.computed += 1;
                }
                None => stats.uncalculable += 1,
            }
        }
    }
    stats
}

/// [`compute_pp`] against `lib`: a play's map bytes are its difficulty's in the library; a map that is
/// not in the library gives no pp and stays out of the totals.
pub fn compute_pp_with_library(plays: &mut [PlayWithPp], lib: &Library, cache: &mut PpCache) -> PpStats {
    let refs = refs_by_md5(lib);
    let osu_bytes_of = |md5: &str| refs.get(md5).and_then(|r| lib.read_osu(*r).ok());
    compute_pp(plays, cache, &osu_bytes_of)
}

/// Every difficulty of `lib` by its MD5 (lowercase), as in `stable_scores`.
fn refs_by_md5(lib: &Library) -> HashMap<String, DifficultyRef> {
    let mut out = HashMap::new();
    for (set, s) in lib.sets().iter().enumerate() {
        for (index, d) in s.difficulties.iter().enumerate() {
            let Some(md5) = d.md5.as_ref() else { continue };
            out.entry(md5.with_str(str::to_ascii_lowercase)).or_insert(DifficultyRef { set: SetId(set), index });
        }
    }
    out
}

/// Where the pp cache lives: beside the scores file, in osu-rs's own data folder
/// (`%APPDATA%\osu-rs\scores\profile-pp-v1.json` on Windows). `None` in a test build, which never
/// touches the player's files (as the scores file's default path).
pub fn default_cache_path() -> Option<PathBuf> {
    if crate::settings::built_for_tests() {
        return None;
    }
    crate::paths::app_data_dir().map(|d| d.join("scores").join("profile-pp-v1.json"))
}

/// The profile built so far this run (see [`start`]): `None` until the first background pass lands.
static CACHED: Mutex<Option<Arc<Profile>>> = Mutex::new(None);

/// The profile built so far this run; `None` until the first pass publishes one.
pub fn cached() -> Option<Arc<Profile>> {
    CACHED.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Replaces the cached profile (the pass's last step; integration tests use it to stand in for a pass).
#[doc(hidden)]
pub fn publish(profile: Profile) {
    *CACHED.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(profile));
}

/// The one pp worker's state: whether it runs, the newest library it has yet to pass against, and the
/// newest library handed in (kept for a re-pass when the scores change under a running pass).
struct PpWorker {
    running: bool,
    pending: Option<Arc<Library>>,
    last_lib: Option<Arc<Library>>,
}

static WORKER: Mutex<PpWorker> = Mutex::new(PpWorker { running: false, pending: None, last_lib: None });

/// Whether the profile page has been asked for this run (see [`request`]).
static WANTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Notes the library the menu opened. No pass runs yet: the first pass over thousands of plays costs
/// seconds of one core, so it waits until the player opens the profile page ([`request`]) and never
/// competes with start-up or play. Test builds and runs on a named index (`--index`) note nothing, as
/// `stable_scores::start` does; tests call [`compute_pp`] with paths passed in.
pub fn start(lib: Arc<Library>, named_index: bool) {
    refresh(lib, named_index);
}

/// Notes a newer library. Once the page has been asked for, this also runs a fresh pass: the worker
/// re-reads every play and the disk cache, computes only what the cache lacks, and republishes. Never
/// two passes at once; while one runs, the newest library waits as the pending one.
pub fn refresh(lib: Arc<Library>, named_index: bool) {
    if crate::settings::built_for_tests() || named_index {
        return;
    }
    if WANTED.load(std::sync::atomic::Ordering::Relaxed) {
        kick(lib);
    } else {
        WORKER.lock().unwrap_or_else(|e| e.into_inner()).last_lib = Some(lib);
    }
}

/// The profile page is opening: runs a pass against the newest library noted (off the window thread),
/// so plays saved since the last pass are in. The page draws [`cached`] and polls it until the pass
/// lands. Does nothing before a library was noted.
pub fn request() {
    WANTED.store(true, std::sync::atomic::Ordering::Relaxed);
    let lib = WORKER.lock().unwrap_or_else(|e| e.into_inner()).last_lib.clone();
    if let Some(lib) = lib {
        kick(lib);
    }
}

fn kick(lib: Arc<Library>) {
    let spawn = {
        let mut g = WORKER.lock().unwrap_or_else(|e| e.into_inner());
        g.last_lib = Some(Arc::clone(&lib));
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
    if let Err(e) = std::thread::Builder::new().name("profile-pp".into()).spawn(worker) {
        WORKER.lock().unwrap_or_else(|e| e.into_inner()).running = false;
        crate::diag_warn!("profile pp: the pp thread could not start: {e}");
    }
}

/// Passes one after another until no library is pending and no play was saved under the last pass
/// (a late stable/lazer listing landing mid-pass then still gets its plays into the profile).
fn worker() {
    let mut seen_version = crate::scores::version();
    loop {
        let lib = {
            let mut g = WORKER.lock().unwrap_or_else(|e| e.into_inner());
            let lib = g.pending.take().or_else(|| {
                if crate::scores::version() != seen_version {
                    g.last_lib.clone()
                } else {
                    None
                }
            });
            if lib.is_none() {
                g.running = false;
            }
            lib
        };
        let Some(lib) = lib else { return };
        seen_version = run_pass(&lib);
    }
}

/// One pass: every play (all three homes) against `lib`, the disk cache loaded, missing pp computed,
/// the cache saved back, and the profile published. Returns the scores version the pass read, so the
/// worker can tell a play saved under it. The cache file is only ever in osu-rs's own data folder.
fn run_pass(lib: &Library) -> u64 {
    let version = crate::scores::version();
    let t = std::time::Instant::now();
    let mut plays: Vec<PlayWithPp> = crate::scores::all_plays().into_iter().map(|(record, source)| PlayWithPp { record, source, pp: None }).collect();
    let path = default_cache_path();
    let mut cache = path.as_deref().map_or_else(PpCache::new, PpCache::load);
    let stats = compute_pp_with_library(&mut plays, lib, &mut cache);
    if let Some(path) = &path
        && let Err(e) = cache.save(path)
    {
        crate::diag_warn!("profile pp: cannot save {}: {e}", path.display());
    }
    let mut profile = Profile::build(&plays);
    // lazers `PlayTime`: the seconds spent playing, each play's map length at its rate (maps whose length
    // the library does not know contribute nothing)
    let lengths: HashMap<String, f64> = lib
        .sets()
        .iter()
        .flat_map(|s| s.difficulties.iter())
        .filter(|d| d.length_ms > 0.0)
        .filter_map(|d| d.md5.as_ref().map(|m| (m.with_str(str::to_ascii_lowercase), d.length_ms)))
        .collect();
    profile.play_time_seconds = plays
        .iter()
        .filter_map(|p| lengths.get(&p.record.md5.to_ascii_lowercase()).map(|&len| len / if p.record.rate > 0.0 { p.record.rate } else { 1.0 } / 1000.0))
        .sum::<f64>() as u64;
    publish(profile);
    crate::say!(
        "profile pp: {} computed, {} from cache, {} with a map not in the library, {} uncalculable, {} passed plays in {:.0} ms",
        stats.computed,
        stats.from_cache,
        stats.missing_map,
        stats.uncalculable,
        stats.passed,
        t.elapsed().as_secs_f64() * 1000.0
    );
    version
}
