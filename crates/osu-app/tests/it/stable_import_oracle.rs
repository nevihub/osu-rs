//! `stable_scores::load` against lazers own stable score import: oracle command `stable-score-import`, golden
//! `reference/golden/stable-import/score-import.json` (`tools/lazer-oracle/StableScoreImportCommand.cs`).
//!
//! The golden's `files` (base64) are written into a fake `Data/r`; the library stand-in knows the golden's
//! `map_md5` (`reference/maps/linear.osu`) and not `unknown_md5`. Inputs come from the golden's file fields,
//! expected values from its `stable_paths` and `scores`. No masks and no tolerances: integers and strings exact,
//! `accuracy` compared with `==` on the parsed `f64`, the date as the exact instant (epoch ms) lazer read back
//! from the file.
//!
//! Two differences are kept on purpose and asserted explicitly, not skipped:
//! (a) lazer imported the three byte-identical copies (`seeded.osr`, `seeded-copy.osr`, `seeded-upper.OSR`) as
//!     three scores (its import keys scores by file hash); osu-rs lists one play once (duplicate rule: map MD5 +
//!     date, `scores::deduped`). Ours must list exactly one, equal to each of lazers three.
//! (b) `taiko.osr`: the oracle build has no taiko ruleset, so its refusal there proves nothing about real lazer;
//!     ours refuses other rulesets by design. Ours must refuse it; that refusal is not claimed as proven.
//!
//! Fields the golden holds that `ScoreRecord` does not hold are not compared (listed here so the omission is
//! explicit): `total_score_without_mods`, `legacy_total_score` and `is_legacy_score` (the `ruleset` field is
//! implied: ours lists osu!standard only). `total_score` is compared against `ScoreRecord::score` (lazers
//! converted total, which is what a listed stable score shows).

use osu_app::scores::ScoreRecord;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

static LOCK: Mutex<()> = Mutex::new(());

/// The standard-alphabet base64 decoder (the test crates have no base64 dependency to offer).
fn b64_decode(s: &str) -> Vec<u8> {
    fn val(c: u8) -> u8 {
        match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => panic!("bad base64 byte {c}"),
        }
    }
    let bytes: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    for quad in bytes.chunks(4) {
        let pad = quad.iter().filter(|&&b| b == b'=').count();
        let mut n: u32 = 0;
        for (i, &b) in quad.iter().enumerate() {
            n |= u32::from(if b == b'=' { 0 } else { val(b) }) << (18 - 6 * i);
        }
        out.extend_from_slice(&n.to_be_bytes()[1..4 - pad]);
    }
    out
}

/// Days from civil date (Howard Hinnant's algorithm), for turning the golden's ISO date into epoch ms.
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (i64::from(m) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

/// The instant of a golden date (`2024-01-02T09:04:05.0000000+00:00`) as epoch milliseconds, exactly.
fn epoch_ms(date: &str) -> i64 {
    let (date_part, rest) = date.split_once('T').expect("date with T");
    let mut ymd = date_part.split('-');
    let year: i64 = ymd.next().unwrap().parse().unwrap();
    let month: u32 = ymd.next().unwrap().parse().unwrap();
    let day: u32 = ymd.next().unwrap().parse().unwrap();
    // rest: HH:MM:SS[.fraction](+|-)HH:MM
    let sign_at = rest.rfind(['+', '-']).expect("utc offset");
    let (hms, offset) = rest.split_at(sign_at);
    let mut parts = hms.split(':');
    let (h, min, sec_frac) = (parts.next().unwrap(), parts.next().unwrap(), parts.next().unwrap());
    let (sec, frac) = sec_frac.split_once('.').map_or((sec_frac, ""), |(s, f)| (s, f));
    assert!(frac.bytes().skip(3).all(|b| b == b'0'), "the golden date {date} is not exact to the ms");
    let frac_ms: i64 = format!("{frac}000").chars().take(3).collect::<String>().parse().unwrap_or(0);
    let mut off_parts = offset[1..].split(':');
    let off_h: i64 = off_parts.next().unwrap().parse().unwrap();
    let off_m: i64 = off_parts.next().unwrap().parse().unwrap();
    let offset_ms = (off_h * 3600 + off_m * 60) * 1000 * if offset.starts_with('-') { -1 } else { 1 };
    let local_ms = (((days_from_civil(year, month, day) * 24 + h.parse::<i64>().unwrap()) * 60 + min.parse::<i64>().unwrap()) * 60
        + sec.parse::<i64>().unwrap())
        * 1000
        + frac_ms;
    local_ms - offset_ms
}

fn clear_globals() {
    osu_app::scores::import_lazer(Vec::new());
    osu_app::scores::import_stable(Vec::new());
    osu_app::replays::register_lazer(HashMap::new());
    osu_app::replays::register_stable(HashMap::new());
}

/// Writes `files` into a fresh `Data/r` under `tmp` and runs `stable_scores::load` on it with a library that
/// knows only `map_md5` (whose bytes are `linear.osu`).
fn load_files(tmp: &tempfile::TempDir, files: &[(String, Vec<u8>)], map_md5: &str, linear: &[u8]) -> osu_app::stable_scores::Loaded {
    let dir: PathBuf = tmp.path().join("Data").join("r");
    std::fs::create_dir_all(&dir).unwrap();
    for (name, bytes) in files {
        std::fs::write(dir.join(name), bytes).unwrap();
    }
    let names: HashMap<String, osu_app::stable_scores::Names> =
        HashMap::from([(map_md5.to_string(), ("Artist - Title [Normal]".to_string(), "Normal".to_string(), Some(777)))]);
    let linear = linear.to_vec();
    let map_md5 = map_md5.to_string();
    osu_app::stable_scores::load(&dir, &names, &move |md5: &str| if md5 == map_md5 { Some(linear.clone()) } else { None })
}

/// Compares one listed record with one golden score row, field by field, exactly.
fn assert_matches_golden(rec: &ScoreRecord, golden_score: &Value) {
    assert_eq!(rec.md5, golden_score["beatmap_md5"].as_str().unwrap(), "beatmap_md5");
    assert_eq!(i64::try_from(rec.score).unwrap(), golden_score["total_score"].as_i64().unwrap(), "total_score");
    assert_eq!(i64::from(rec.max_combo), golden_score["max_combo"].as_i64().unwrap(), "max_combo");
    assert_eq!(i64::from(rec.great), golden_score["great"].as_i64().unwrap(), "great");
    assert_eq!(i64::from(rec.ok), golden_score["ok"].as_i64().unwrap(), "ok");
    assert_eq!(i64::from(rec.meh), golden_score["meh"].as_i64().unwrap(), "meh");
    assert_eq!(i64::from(rec.miss), golden_score["miss"].as_i64().unwrap(), "miss");
    assert_eq!(rec.date_ms, epoch_ms(golden_score["date"].as_str().unwrap()), "date (same instant)");
    let mut want_mods: Vec<&str> = golden_score["mods"].as_array().unwrap().iter().map(|m| m.as_str().unwrap()).collect();
    want_mods.sort_unstable();
    let mut got_mods: Vec<&str> = rec.mods.iter().map(String::as_str).collect();
    got_mods.sort_unstable();
    assert_eq!(got_mods, want_mods, "mods (as a set, Classic included for a stable-written file)");
    assert_eq!(rec.rank, golden_score["rank"].as_str().unwrap(), "rank");
    assert_eq!(rec.accuracy, golden_score["accuracy"].as_f64().unwrap(), "accuracy (exact f64)");
    // Held by the golden, not by `ScoreRecord`; asserted present so a schema change is noticed, and named in the
    // module docs as not compared.
    for field in ["total_score_without_mods", "legacy_total_score", "is_legacy_score", "ruleset"] {
        assert!(golden_score.get(field).is_some(), "golden field {field} missing");
    }
}

#[test]
fn stable_score_import_matches_the_lazer_oracle_golden() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let golden = crate::common::read_json(&crate::common::root().join("reference/golden/stable-import/score-import.json"));
    let map_md5 = golden["map_md5"].as_str().unwrap().to_string();
    let unknown_md5 = golden["unknown_md5"].as_str().unwrap().to_string();

    let linear = crate::common::map_bytes("linear");
    assert_eq!(osu_core::golden::md5_hex(&linear), map_md5, "linear.osu is the golden's seeded map");
    assert_ne!(unknown_md5, map_md5);

    let files: Vec<(String, Vec<u8>)> = golden["files"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, b64)| (name.clone(), b64_decode(b64.as_str().unwrap())))
        .collect();
    let golden_scores = golden["scores"].as_array().unwrap();
    assert_eq!(golden_scores.len(), 3, "lazer imported the three byte-identical copies as three scores");

    // Per file: exactly which files ours takes as candidates, and the disposition of each. A file taken as a
    // candidate accounts for exactly one outcome (listed / unknown map / other ruleset / skipped / conversion
    // failed); a file that is not a candidate (wrong extension) accounts for none.
    let mut candidates: Vec<String> = Vec::new();
    for (name, bytes) in &files {
        let tmp = tempfile::tempdir().unwrap();
        let loaded = load_files(&tmp, std::slice::from_ref(&(name.clone(), bytes.clone())), &map_md5, &linear);
        let outcomes = loaded.records.len() + loaded.unknown_map + loaded.other_ruleset + loaded.skipped + loaded.conversion_failed;
        match name.as_str() {
            // Kept difference (a): each byte-identical copy lists the same one play on its own.
            "seeded.osr" | "seeded-copy.osr" | "seeded-upper.OSR" => {
                assert_eq!(outcomes, 1, "{name}: one candidate, one outcome");
                assert_eq!(loaded.records.len(), 1, "{name}: listed");
                assert_matches_golden(&loaded.records[0], &golden_scores[0]);
                candidates.push(name.clone());
            }
            "unknown.osr" => {
                assert_eq!((outcomes, loaded.unknown_map, loaded.records.len()), (1, 1, 0), "{name}: taken, refused (map not in library)");
                candidates.push(name.clone());
            }
            // Kept difference (b): refused as another ruleset; the oracle build has no taiko ruleset, so this
            // proves nothing about real lazer and is not claimed as proven.
            "taiko.osr" => {
                assert_eq!((outcomes, loaded.other_ruleset, loaded.records.len()), (1, 1, 0), "{name}: taken, refused (other ruleset)");
                candidates.push(name.clone());
            }
            "truncated.osr" => {
                assert_eq!((outcomes, loaded.skipped, loaded.records.len()), (1, 1, 0), "{name}: taken, refused (torn)");
                candidates.push(name.clone());
            }
            // The `.txt` copy of the seeded play is not a candidate at all.
            "seeded.txt" => assert_eq!(outcomes, 0, "{name}: not a candidate, no outcome"),
            other => panic!("unexpected file in the golden: {other}"),
        }
    }
    candidates.sort();
    let mut want_paths: Vec<&str> = golden["stable_paths"].as_array().unwrap().iter().map(|p| p.as_str().unwrap()).collect();
    want_paths.sort_unstable();
    assert_eq!(candidates.iter().map(String::as_str).collect::<Vec<_>>(), want_paths, "candidates are exactly lazers stable_paths");

    // All files together: the three copies load as three records with the same (md5, date), so the listing
    // duplicate rule (map MD5 + date) lists the play once, equal to each of lazers three scores.
    clear_globals();
    let tmp = tempfile::tempdir().unwrap();
    let loaded = load_files(&tmp, &files, &map_md5, &linear);
    assert_eq!(loaded.records.len(), 3, "the three .osr copies each load");
    assert_eq!((loaded.unknown_map, loaded.other_ruleset, loaded.skipped, loaded.conversion_failed), (1, 1, 1, 0));
    assert_eq!(loaded.replays.len(), 1, "one (md5, date) replay path");

    osu_app::scores::import_stable(loaded.records);
    let listed = osu_app::scores::records_for(&map_md5);
    assert_eq!(listed.len(), 1, "one play listed once (kept difference (a))");
    for golden_score in golden_scores {
        assert_matches_golden(&listed[0], golden_score);
    }
    assert!(osu_app::scores::records_for(&unknown_md5).is_empty(), "the unknown map lists nothing");
    clear_globals();
}
