//! Stable's `Data\r` replays listed on the local leaderboard (`stable_scores::load`), beside the lazer-imported and saved plays.
//!
//! The folder and the library are fakes in a temp dir (the names map handed to `load` is the library stand-in), and the global
//! score and replay tables are driven under a lock: under `cargo test` this module's tests share one process.

use osu_app::scores::ScoreRecord;
use osu_replay::Osr;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

static LOCK: Mutex<()> = Mutex::new(());
const DATE: i64 = 1_700_000_000_123;

fn uniq_md5() -> String {
    static CTR: AtomicU64 = AtomicU64::new(0);
    let n = CTR.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("{:032x}", nanos ^ (u128::from(std::process::id()) << 64) ^ u128::from(n).wrapping_mul(0x9e37_79b9_7f4a_7c15))
}

/// A stable-format `.osr` (version 20140721, legacy mod bits, a health graph ending above zero: a pass).
fn stable_osr(md5: &str, date_ms: i64, score: i32) -> Vec<u8> {
    let mut o = Osr::new(md5, "tester");
    o.version = 20140721;
    o.n300 = 90;
    o.n100 = 5;
    o.n50 = 3;
    o.miss = 2;
    o.max_combo = 42;
    o.total_score = score;
    o.health_graph = "0|100,100|50,".into();
    o.legacy_mods = osu_replay::legacy_mod_bits(&["HD"]);
    o.set_date_ms(date_ms);
    o.encode().unwrap()
}

fn names_for(md5s: &[&str]) -> HashMap<String, osu_app::stable_scores::Names> {
    md5s.iter().map(|m| ((*m).to_string(), ("Artist - Title [Normal]".to_string(), "Normal".to_string(), Some(777)))).collect()
}

/// The bytes of a real reference map: the fake library maps of these tests are this map (its MD5 is the provider's
/// stand-in key, the replay's own MD5 is `uniq_md5`).
fn map_bytes() -> Vec<u8> {
    std::fs::read(crate::common::manifest_dir().join("../../reference/maps/linear.osu")).expect("reference map")
}

/// Lazer's converted total of [`stable_osr`]'s play on `osu`: the exact number the listing must show.
fn converted_of(osu: &[u8], legacy_total: i32) -> u64 {
    let input = osu_pp::LegacyScoreInput {
        legacy_total_score: i64::from(legacy_total),
        legacy_mods: osu_replay::legacy_mod_bits(&["HD"]) as u32,
        n300: 90,
        n100: 5,
        n50: 3,
        miss: 2,
        max_combo: 42,
    };
    osu_pp::standardised_from_legacy(osu, &input).expect("the reference map converts").total_score as u64
}

fn record(md5: &str, score: u64, date_ms: i64, great: u32) -> ScoreRecord {
    ScoreRecord {
        md5: md5.into(),
        set_id: Some(777),
        title: "Artist - Title [Normal]".into(),
        difficulty: "Normal".into(),
        date_ms,
        score,
        accuracy: 0.92,
        max_combo: 42,
        great,
        ok: 5,
        meh: 3,
        miss: 2,
        tick_hit: 0,
        tick_miss: 0,
        tail_hit: 0,
        tail_miss: 0,
        max_basic: 0,
        max_tick: 0,
        max_tail: 0,
        mods: vec!["HD".into()],
        mod_specs: Vec::new(),
        rate: 1.0,
        offset_fixed_ms: 0.0,
        offset_beatmap_ms: 0.0,
        offset_extra_ms: 0.0,
        passed: true,
        rank: "A".into(),
        unstable_rate: None,
        hit_errors: Vec::new(),
        hit_results: Vec::new(),
        spinner: Default::default(),
    }
}

fn clear_globals() {
    osu_app::scores::import_lazer(Vec::new());
    osu_app::scores::import_stable(Vec::new());
    osu_app::replays::register_lazer(HashMap::new());
    osu_app::replays::register_stable(HashMap::new());
}

/// One fake `Data\r`: a library standard replay and an upper-case `.OSR` are taken; an unknown map's, another ruleset's and a
/// torn file are refused (counted, never fatal); a non-`.osr` file is ignored entirely. The taken files are read, not touched.
#[test]
fn stable_folder_listing_takes_library_standard_replays_and_refuses_the_rest() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("stable").join("Data").join("r");
    std::fs::create_dir_all(&dir).unwrap();
    let (known_a, known_b, unknown) = (uniq_md5(), uniq_md5(), uniq_md5());
    let good = stable_osr(&known_a, DATE, 12_345);
    let upper = stable_osr(&known_b, DATE + 1, 54_321);
    let mut other_ruleset = stable_osr(&known_a, DATE + 2, 1);
    other_ruleset[0] = 1;
    let unknown_bytes = stable_osr(&unknown, DATE, 1);
    let torn = stable_osr(&known_a, DATE + 3, 1);
    for (name, bytes) in [
        ("good.osr", good.as_slice()),
        ("upper.OSR", upper.as_slice()),
        ("unknown.osr", unknown_bytes.as_slice()),
        ("taiko.osr", other_ruleset.as_slice()),
        ("torn.osr", &torn[..12]),
        ("notes.txt", good.as_slice()),
    ] {
        std::fs::write(dir.join(name), bytes).unwrap();
    }

    let osu = map_bytes();
    let loaded = osu_app::stable_scores::load(&dir, &names_for(&[&known_a, &known_b]), &|_: &str| Some(osu.clone()));

    assert_eq!(std::fs::read(dir.join("good.osr")).unwrap(), good, "the stable folder is read only");
    assert_eq!(loaded.records.len(), 2, "the library replay and the upper-case .OSR");
    assert_eq!((loaded.skipped, loaded.unknown_map, loaded.other_ruleset), (1, 1, 1), "torn, unknown map, other ruleset");
    assert_eq!(loaded.conversion_failed, 0);
    assert_eq!(loaded.replays.len(), 2);
    let mut md5s: Vec<&str> = loaded.records.iter().map(|r| r.md5.as_str()).collect();
    md5s.sort();
    let mut want = vec![known_a.as_str(), known_b.as_str()];
    want.sort();
    assert_eq!(md5s, want);
    let rec = loaded.records.iter().find(|r| r.md5 == known_a).unwrap();
    assert_eq!((rec.title.as_str(), rec.difficulty.as_str(), rec.set_id, rec.great), ("Artist - Title [Normal]", "Normal", Some(777), 90));
    // A stable-written replay lists lazers converted score, not stable's raw total.
    assert_eq!(rec.score, converted_of(&osu, 12_345), "the converted score");
    assert_ne!(rec.score, 12_345, "not the raw stable total");
    assert!(rec.mods.iter().any(|m| m == "HD"), "the legacy mods come through: {:?}", rec.mods);
    assert!(rec.passed && rec.rank == "A");
    assert_eq!(loaded.replays.get(&(known_a.clone(), DATE)), Some(&dir.join("good.osr")));
}

/// A replay with a valid header but corrupt compressed data is listed (the listing reads the header only) and
/// fails with an error, not a panic, when it is read in full to be watched.
#[test]
fn a_replay_with_corrupt_compressed_data_is_listed_but_cannot_be_watched() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Data").join("r");
    std::fs::create_dir_all(&dir).unwrap();
    let md5 = uniq_md5();
    let mut bytes = stable_osr(&md5, DATE, 12_345);
    // the header ends where a prefix first decodes; the compressed replay's length field follows it
    let header_len = (0..=bytes.len()).find(|&n| Osr::decode_header(&bytes[..n]).is_ok()).expect("the file has a header");
    for b in &mut bytes[header_len + 4..header_len + 20] {
        *b = 0xFF;
    }
    assert!(Osr::decode_header(&bytes).is_ok(), "the header is untouched");
    assert!(Osr::decode(&bytes).is_err(), "the compressed data no longer decodes");
    let file = dir.join("corrupt.osr");
    std::fs::write(&file, &bytes).unwrap();

    let loaded = osu_app::stable_scores::load(&dir, &names_for(&[&md5]), &|_: &str| Some(map_bytes()));

    assert_eq!(loaded.records.len(), 1, "listed from its header alone");
    assert_eq!(loaded.skipped, 0);
    assert_eq!(loaded.replays.get(&(md5.clone(), DATE)), Some(&file));
    assert!(osu_app::replays::read(&file).is_err(), "watching it fails with an error");
}

/// A header longer than the listing's prefix (a long health graph) falls back to reading the whole file - still
/// header only - and lists the same.
#[test]
fn a_replay_whose_header_outlasts_the_prefix_still_lists() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Data").join("r");
    std::fs::create_dir_all(&dir).unwrap();
    let md5 = uniq_md5();
    let mut o = Osr::new(&md5, "tester");
    o.version = 20140721;
    o.n300 = 90;
    o.total_score = 12_345;
    o.health_graph = "0|100,".repeat(20_000);
    o.set_date_ms(DATE);
    let file = dir.join("long-header.osr");
    std::fs::write(&file, o.encode().unwrap()).unwrap();

    let loaded = osu_app::stable_scores::load(&dir, &names_for(&[&md5]), &|_: &str| Some(map_bytes()));

    assert_eq!(loaded.records.len(), 1);
    assert!(loaded.records[0].passed, "the health graph's last value still stands");
}

/// A listed stable score's replay is watched from the file in place.
#[test]
fn a_listed_stable_score_watches_its_file_in_place() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Data").join("r");
    std::fs::create_dir_all(&dir).unwrap();
    let md5 = uniq_md5();
    let file = dir.join("play.osr");
    std::fs::write(&file, stable_osr(&md5, DATE, 12_345)).unwrap();

    let loaded = osu_app::stable_scores::load(&dir, &names_for(&[&md5]), &|_: &str| Some(map_bytes()));
    osu_app::replays::register_stable(loaded.replays);
    osu_app::scores::import_stable(loaded.records);
    let listed = osu_app::scores::records_for(&md5);
    let watched = listed.first().and_then(osu_app::replays::path_of);
    let count = listed.len();
    clear_globals();

    assert_eq!(count, 1);
    assert_eq!(watched, Some(file));
}

/// A play held as a lazer score, a stable score and a saved score is listed once, the saved copy kept.
#[test]
fn a_stable_copy_of_a_lazer_or_saved_play_is_listed_once() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Data").join("r");
    std::fs::create_dir_all(&dir).unwrap();
    let md5 = uniq_md5();
    std::fs::write(dir.join("play.osr"), stable_osr(&md5, DATE, 12_345)).unwrap();
    let loaded = osu_app::stable_scores::load(&dir, &names_for(&[&md5]), &|_: &str| Some(map_bytes()));
    assert_eq!(loaded.records.len(), 1);
    let stable_rec = loaded.records[0].clone();
    assert_eq!(stable_rec.great, 90);

    let mut lazer_rec = stable_rec.clone();
    lazer_rec.great = 111;
    osu_app::scores::import_lazer(vec![lazer_rec]);
    osu_app::scores::import_stable(vec![stable_rec]);
    let after_imports = osu_app::scores::records_for(&md5);

    let mut saved_rec = after_imports.first().cloned().unwrap_or_else(|| record(&md5, 12_345, DATE, 222));
    saved_rec.great = 222;
    osu_app::scores::record(saved_rec).unwrap();
    let after_save = osu_app::scores::records_for(&md5);

    // players cannot delete scores (user decision 2026-12-14): clearing the imports leaves the saved copy
    clear_globals();
    let after_cleanup = osu_app::scores::records_for(&md5);

    assert_eq!(after_imports.len(), 1, "the lazer and stable copies of one play list once");
    assert_eq!(after_imports[0].great, 111, "the lazer copy is kept over the stable one");
    assert_eq!(after_save.len(), 1, "the saved copy of the same play lists once too");
    assert_eq!(after_save[0].great, 222, "the saved copy is kept");
    assert_eq!(after_cleanup.len(), 1, "with the imports cleared only the saved copy is listed");
    assert_eq!(after_cleanup[0].great, 222);
}

/// Importing one source never replaces the other, in either order.
#[test]
fn importing_stable_scores_leaves_lazers_and_the_reverse() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (md5_lazer, md5_stable) = (uniq_md5(), uniq_md5());
    osu_app::scores::import_lazer(vec![record(&md5_lazer, 100, DATE, 10)]);
    osu_app::scores::import_stable(vec![record(&md5_stable, 200, DATE, 20)]);
    let both = (osu_app::scores::records_for(&md5_lazer).len(), osu_app::scores::records_for(&md5_stable).len());

    osu_app::scores::import_lazer(Vec::new());
    let stable_survives_lazer_clear = (osu_app::scores::records_for(&md5_lazer).len(), osu_app::scores::records_for(&md5_stable).len());

    osu_app::scores::import_lazer(vec![record(&md5_lazer, 100, DATE, 10)]);
    osu_app::scores::import_stable(Vec::new());
    let lazer_survives_stable_clear = (osu_app::scores::records_for(&md5_lazer).len(), osu_app::scores::records_for(&md5_stable).len());
    clear_globals();

    assert_eq!(both, (1, 1));
    assert_eq!(stable_survives_lazer_clear, (0, 1), "clearing lazer's import leaves stable's listed");
    assert_eq!(lazer_survives_stable_clear, (1, 0), "clearing stable's import leaves lazer's listed");
}

/// A lazer-written replay (version >= `FIRST_LAZER_VERSION`) in `Data\r` keeps the score its file holds: no
/// conversion, no map parse, even though its map's bytes are available.
#[test]
fn a_lazer_version_replay_keeps_its_stored_score() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Data").join("r");
    std::fs::create_dir_all(&dir).unwrap();
    let md5 = uniq_md5();
    let mut o = Osr::new(&md5, "tester");
    o.n300 = 90;
    o.n100 = 5;
    o.n50 = 3;
    o.miss = 2;
    o.max_combo = 42;
    o.total_score = 777_777;
    o.health_graph = "0|100,100|50,".into();
    o.set_date_ms(DATE);
    std::fs::write(dir.join("lazer.osr"), o.encode().unwrap()).unwrap();

    let loaded = osu_app::stable_scores::load(&dir, &names_for(&[&md5]), &|_: &str| Some(map_bytes()));

    assert_eq!(loaded.records.len(), 1);
    assert_eq!(loaded.records[0].score, 777_777, "the stored score stands");
    assert_eq!((loaded.conversion_failed, loaded.map_parses), (0, 0), "a lazer-written replay is never converted");
}

/// A stable-written replay whose conversion fails (here: its map's bytes do not decode to a map with objects) is
/// refused and counted as a conversion failure, never listed with its raw total.
#[test]
fn a_replay_whose_conversion_fails_is_refused_and_counted() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Data").join("r");
    std::fs::create_dir_all(&dir).unwrap();
    let md5 = uniq_md5();
    std::fs::write(dir.join("play.osr"), stable_osr(&md5, DATE, 12_345)).unwrap();

    let loaded = osu_app::stable_scores::load(&dir, &names_for(&[&md5]), &|_: &str| Some(Vec::new()));

    assert!(loaded.records.is_empty(), "the raw stable total is never shown");
    assert_eq!((loaded.conversion_failed, loaded.skipped), (1, 0));
    assert!(loaded.replays.is_empty());
}

/// Two stable replays of one map convert with one map parse (both plays use the same Easy/Hard Rock variant).
#[test]
fn two_stable_replays_of_one_map_convert_with_one_map_parse() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Data").join("r");
    std::fs::create_dir_all(&dir).unwrap();
    let md5 = uniq_md5();
    std::fs::write(dir.join("a.osr"), stable_osr(&md5, DATE, 12_345)).unwrap();
    std::fs::write(dir.join("b.osr"), stable_osr(&md5, DATE + 1000, 54_321)).unwrap();

    let loaded = osu_app::stable_scores::load(&dir, &names_for(&[&md5]), &|_: &str| Some(map_bytes()));

    assert_eq!(loaded.records.len(), 2);
    assert_eq!(loaded.map_parses, 1, "one map, one variant: one parse");
    assert_eq!(loaded.conversion_failed, 0);
}

/// Ordering: a converted stable play sorts below a higher lazer play of the same map (its raw score v1 would not).
#[test]
fn a_converted_stable_play_sorts_below_a_higher_lazer_play() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Data").join("r");
    std::fs::create_dir_all(&dir).unwrap();
    let md5 = uniq_md5();
    std::fs::write(dir.join("play.osr"), stable_osr(&md5, DATE, 12_345)).unwrap();
    let osu = map_bytes();
    let loaded = osu_app::stable_scores::load(&dir, &names_for(&[&md5]), &|_: &str| Some(osu.clone()));
    assert_eq!(loaded.records.len(), 1);
    let converted = converted_of(&osu, 12_345);

    let higher = converted + 1_000_000;
    osu_app::scores::import_lazer(vec![record(&md5, higher, DATE + 9999, 111)]);
    osu_app::scores::import_stable(loaded.records);
    let listed = osu_app::scores::records_for(&md5);
    let scores: Vec<u64> = listed.iter().map(|r| r.score).collect();
    clear_globals();

    assert_eq!(scores, vec![higher, converted], "the lazer play leads, the converted stable play follows");
}

/// The reference maps as (md5, bytes): every `.osu` of `reference/maps`, sorted by file name.
fn reference_maps() -> Vec<(String, Vec<u8>)> {
    let dir = crate::common::manifest_dir().join("../../reference/maps");
    let mut paths: Vec<_> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("osu")))
        .collect();
    paths.sort();
    paths
        .iter()
        .map(|p| {
            let bytes = std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            (osu_core::golden::md5_hex(&bytes), bytes)
        })
        .collect()
}

/// The listing cost over a folder of 2,000 replays of the reference maps (cycled: `reference/maps` holds fewer than
/// 50 maps), each with 8,000 pseudo-random frames, so the full decode is not trivial:
/// run with `cargo test --profile fasttest -p osu-app --test it stable_scores::listing_2000_stable_replays_cost -- --ignored --nocapture`.
#[test]
#[ignore = "listing-cost measurement, run on purpose"]
fn listing_2000_stable_replays_cost() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Data").join("r");
    std::fs::create_dir_all(&dir).unwrap();
    let maps = reference_maps();
    assert!(!maps.is_empty(), "no reference map was read");
    // Pseudo-random cursor positions: real replay text does not compress down to nothing.
    let mut seed = 0x2545_F491u32;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    let mut time = 0.0;
    let frames: Vec<_> = (0..8000)
        .map(|i| {
            time += f64::from(next() % 13 + 4);
            osu_judge::ReplayFrame { time, x: (next() % 51200) as f32 / 100.0, y: (next() % 38400) as f32 / 100.0, left: i % 7 < 3, right: i % 11 == 0 }
        })
        .collect();
    let mut templates = Vec::new();
    for (md5, _) in &maps {
        let mut o = Osr::new(md5, "tester");
        o.version = 20140721;
        o.n300 = 90;
        o.total_score = 12_345;
        o.health_graph = "0|100,100|50,".into();
        o.set_date_ms(DATE);
        o.frames = frames.clone();
        templates.push(o.encode().unwrap());
    }
    for i in 0..2000 {
        std::fs::write(dir.join(format!("play-{i:04}.osr")), &templates[i % templates.len()]).unwrap();
    }
    let md5s: Vec<&str> = maps.iter().map(|(m, _)| m.as_str()).collect();
    let names = names_for(&md5s);
    let by_md5: HashMap<String, Vec<u8>> = maps.into_iter().collect();
    let t = std::time::Instant::now();
    let loaded = osu_app::stable_scores::load(&dir, &names, &|md5| by_md5.get(&md5.to_ascii_lowercase()).cloned());
    let ms = t.elapsed().as_secs_f64() * 1000.0;
    eprintln!(
        "stable listing: 2000 files over {} maps ({} bytes each) in {ms:.0} ms ({:.3} ms/file), {} records, {} map parses",
        by_md5.len(),
        templates[0].len(),
        ms / 2000.0,
        loaded.records.len(),
        loaded.map_parses
    );
    assert_eq!(loaded.records.len(), 2000);
}

/// A fake library (one set; the difficulties named by `md5s`, each backed by the reference map's bytes
/// in the files root) with the index at `index_name` in `dir`.
fn library_with(dir: &std::path::Path, index_name: &str, md5s: &[&str]) -> osu_library::Library {
    let bytes = map_bytes();
    for hash in ["aa", "bb"] {
        let folder = dir.join("files").join(&hash[..1]).join(hash);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(hash), &bytes).unwrap();
    }
    let difficulties: Vec<_> = md5s
        .iter()
        .enumerate()
        .map(|(i, md5)| {
            serde_json::json!({"difficulty_name": format!("Diff{i}"), "md5": md5, "osu_sha256": if i == 0 { "aa" } else { "bb" },
                "audio_file": "a.mp3", "background_file": "", "length_ms": 60000.0, "bpm": 120.0})
        })
        .collect();
    let index = serde_json::json!({
        "schema": 1, "files_root": dir.join("files"), "sets": [{
            "title": "Title", "artist": "Artist", "creator": "Creator",
            "files": {}, "difficulties": difficulties
        }]
    });
    let path = dir.join(index_name);
    std::fs::write(&path, index.to_string()).unwrap();
    osu_library::Library::open_with_cache(Some(&path), &dir.join("songs"), None).unwrap()
}

/// The background Songs scan finds map B after the first listing: listing again against the library
/// that has gained it lists B's play beside A's, and A's is not duplicated (the second listing
/// replaces the first in the scores' and replays' stable slots).
#[test]
fn a_relist_against_a_library_that_gained_a_map_lists_its_stable_plays() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Data").join("r");
    std::fs::create_dir_all(&dir).unwrap();
    let (md5_a, md5_b) = (uniq_md5(), uniq_md5());
    let file_a = dir.join("a.osr");
    let file_b = dir.join("b.osr");
    std::fs::write(&file_a, stable_osr(&md5_a, DATE, 12_345)).unwrap();
    std::fs::write(&file_b, stable_osr(&md5_b, DATE + 1000, 54_321)).unwrap();

    clear_globals();
    let lib1 = library_with(tmp.path(), "index-a.json", &[&md5_a]);
    let first = osu_app::stable_scores::load_for_library(&dir, &lib1);
    assert_eq!(first.records.len(), 1, "only the known map's play lists");
    assert_eq!(first.unknown_map, 1, "B's play is refused as an unknown map");
    osu_app::replays::register_stable(first.replays);
    osu_app::scores::import_stable(first.records);
    assert_eq!(osu_app::scores::records_for(&md5_a).len(), 1);
    assert!(osu_app::scores::records_for(&md5_b).is_empty(), "B is not listed yet");

    // The scan has found B: the library reopened with both difficulties, and the relist runs
    // against it (the background worker calls this same pair on its thread).
    let lib2 = library_with(tmp.path(), "index-ab.json", &[&md5_a, &md5_b]);
    let second = osu_app::stable_scores::load_for_library(&dir, &lib2);
    assert_eq!(second.records.len(), 2, "both plays list now");
    assert_eq!(second.unknown_map, 0);
    osu_app::replays::register_stable(second.replays);
    osu_app::scores::import_stable(second.records);
    let listed = osu_app::scores::records_for(&md5_a);
    let count_a = listed.len();
    let watched_a = listed.first().and_then(osu_app::replays::path_of);
    let count_b = osu_app::scores::records_for(&md5_b).len();
    clear_globals();

    assert_eq!(count_a, 1, "A's play is listed once, not duplicated by the relist");
    assert_eq!(count_b, 1, "B's play appears without a restart");
    assert_eq!(watched_a, Some(file_a), "A's replay still watches its file in place");
}
