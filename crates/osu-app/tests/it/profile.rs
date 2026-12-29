//! The local profile page's data (`profile`): the weighted totals over every play on this PC, the pp
//! background pass and its disk cache. The global score store is driven under a lock with unique map
//! MD5s: under `cargo test` this module's tests share one process. No game window is opened.

use osu_app::profile::{compute_pp, play_cache_key, pp_for_play, PlayWithPp, PpCache, Profile, PP_CACHE_VERSION};
use osu_app::scores::{PlaySource, ScoreRecord, SpinnerCounts};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

static LOCK: Mutex<()> = Mutex::new(());

/// 2024-01-15T00:00:00Z.
const JAN_15_2024: i64 = 1_705_276_800_000;
/// 2024-02-10T00:00:00Z.
const FEB_10_2024: i64 = 1_707_523_200_000;
/// 2024-03-05T00:00:00Z.
const MAR_05_2024: i64 = 1_709_596_800_000;
/// 2024-06-02T00:00:00Z.
const JUN_02_2024: i64 = 1_717_286_400_000;

fn uniq_md5() -> String {
    static CTR: AtomicU64 = AtomicU64::new(0);
    let n = CTR.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("{:032x}", nanos ^ (u128::from(std::process::id()) << 64) ^ u128::from(n).wrapping_mul(0x9e37_79b9_7f4a_7c15))
}

fn rec(md5: &str, date_ms: i64, passed: bool, accuracy: f64) -> ScoreRecord {
    ScoreRecord {
        md5: md5.into(),
        set_id: Some(777),
        title: "Artist - Title [Insane]".into(),
        difficulty: "Insane".into(),
        date_ms,
        score: 1_000_000,
        accuracy,
        max_combo: 345,
        great: 300,
        ok: 12,
        meh: 3,
        miss: 1,
        tick_hit: 40,
        tick_miss: 2,
        tail_hit: 20,
        tail_miss: 1,
        max_basic: 316,
        max_tick: 42,
        max_tail: 21,
        mods: Vec::new(),
        mod_specs: Vec::new(),
        rate: 1.0,
        offset_fixed_ms: 0.0,
        offset_beatmap_ms: 0.0,
        offset_extra_ms: 0.0,
        passed,
        rank: if passed { "S".into() } else { "F".into() },
        unstable_rate: None,
        hit_errors: Vec::new(),
        hit_results: Vec::new(),
        spinner: SpinnerCounts::default(),
    }
}

fn play(record: ScoreRecord, source: PlaySource, pp: Option<f64>) -> PlayWithPp {
    PlayWithPp { record, source, pp }
}

fn close(got: f64, want: f64) -> bool {
    (got - want).abs() <= 1e-9 * want.abs().max(1.0)
}

/// Hand-computed weighted total and accuracy: bests 1000 (acc .90), 500 (acc .80), 200 (acc 1.0) with
/// weights 1, .95, .9025 give 1000 + 475 + 180.5 = 1655.5 and
/// (0.90 + 0.80*.95 + 1.0*.9025) / (1 + .95 + .9025) = 2.5625 / 2.8525.
#[test]
fn weighted_total_and_accuracy_are_hand_computable() {
    let (a, b, c) = (uniq_md5(), uniq_md5(), uniq_md5());
    let plays = vec![
        play(rec(&a, JAN_15_2024, true, 0.90), PlaySource::Own, Some(1000.0)),
        play(rec(&b, JAN_15_2024 + 1, true, 0.80), PlaySource::Lazer, Some(500.0)),
        play(rec(&c, JAN_15_2024 + 2, true, 1.00), PlaySource::Stable, Some(200.0)),
    ];
    let profile = Profile::build(&plays);
    assert!(close(profile.total_pp, 1655.5), "total_pp {}", profile.total_pp);
    assert!(close(profile.accuracy, 2.5625 / 2.8525), "accuracy {}", profile.accuracy);
    let rows: Vec<(f64, f64, f64)> = profile.best_performance.iter().map(|r| (r.pp, r.weight, r.weighted_pp)).collect();
    assert_eq!(rows.len(), 3);
    assert!(close(rows[0].0, 1000.0) && close(rows[0].1, 1.0) && close(rows[0].2, 1000.0), "{rows:?}");
    assert!(close(rows[1].0, 500.0) && close(rows[1].1, 0.95) && close(rows[1].2, 475.0), "{rows:?}");
    assert!(close(rows[2].0, 200.0) && close(rows[2].1, 0.9025) && close(rows[2].2, 180.5), "{rows:?}");
    assert_eq!(profile.best_performance[1].source, PlaySource::Lazer);
    assert_eq!((profile.play_count, profile.maps_played), (3, 3));
}

/// Of two passed plays on one map the higher pp is its best performance; the other earns nothing.
#[test]
fn best_performance_picks_the_higher_pp_per_map() {
    let (a, b) = (uniq_md5(), uniq_md5());
    let plays = vec![
        play(rec(&a, JAN_15_2024, true, 0.90), PlaySource::Own, Some(100.0)),
        play(rec(&a, JAN_15_2024 + 1, true, 0.95), PlaySource::Own, Some(300.0)),
        play(rec(&b, JAN_15_2024 + 2, true, 0.85), PlaySource::Stable, Some(200.0)),
    ];
    let profile = Profile::build(&plays);
    assert_eq!(profile.best_performance.len(), 2);
    assert_eq!(profile.best_performance[0].record.md5, a);
    assert!(close(profile.best_performance[0].pp, 300.0));
    assert!(close(profile.total_pp, 300.0 + 200.0 * 0.95), "total {}", profile.total_pp);
    assert_eq!(profile.play_count, 3);
}

/// A failed play counts as a play (and a recent play, with its source) but earns no pp, not even its
/// best-per-map slot.
#[test]
fn failed_plays_count_but_earn_nothing() {
    let (a, b) = (uniq_md5(), uniq_md5());
    // The failed play even carries a (stale) pp: the model must ignore it.
    let plays = vec![
        play(rec(&a, JAN_15_2024, false, 0.50), PlaySource::Stable, Some(5000.0)),
        play(rec(&a, JAN_15_2024 + 1, true, 0.90), PlaySource::Own, Some(100.0)),
        play(rec(&b, JAN_15_2024 + 2, false, 0.40), PlaySource::Lazer, None),
    ];
    let profile = Profile::build(&plays);
    assert_eq!((profile.play_count, profile.maps_played), (3, 2));
    assert_eq!(profile.best_performance.len(), 1, "only the passed play is a best performance");
    assert!(close(profile.total_pp, 100.0), "total {}", profile.total_pp);
    assert_eq!(profile.recent.len(), 3, "failed plays are recent plays");
    assert_eq!((profile.recent[0].source, profile.recent[0].record.passed, profile.recent[0].pp), (PlaySource::Lazer, false, None));
    assert_eq!(profile.recent[2].source, PlaySource::Stable);
    assert_eq!(profile.recent[2].pp, None, "a failed play shows no pp");
    assert!(close(profile.accuracy, 0.90), "accuracy {}", profile.accuracy);
}

/// The same play held by two sources is every-play-once, the saved copy over the lazer copy over the
/// stable copy, through the one process-wide store.
#[test]
fn the_same_play_from_two_sources_counts_once() {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let md5 = uniq_md5();
    let mut lazer = rec(&md5, JAN_15_2024, true, 0.92);
    lazer.great = 111;
    let mut stable = rec(&md5, JAN_15_2024, true, 0.92);
    stable.great = 222;
    osu_app::scores::import_lazer(vec![lazer]);
    osu_app::scores::import_stable(vec![stable]);
    let listed: Vec<(u32, PlaySource)> = osu_app::scores::all_plays().into_iter().filter(|(r, _)| r.md5 == md5).map(|(r, s)| (r.great, s)).collect();
    assert_eq!(listed, vec![(111, PlaySource::Lazer)], "lazer copy kept over stable, once");

    let mut own = rec(&md5, JAN_15_2024, true, 0.92);
    own.great = 333;
    osu_app::scores::record(own).unwrap();
    let listed: Vec<(u32, PlaySource)> = osu_app::scores::all_plays().into_iter().filter(|(r, _)| r.md5 == md5).map(|(r, s)| (r.great, s)).collect();
    assert_eq!(listed, vec![(333, PlaySource::Own)], "the saved copy wins, still once");

    osu_app::scores::import_lazer(Vec::new());
    osu_app::scores::import_stable(Vec::new());
}

/// Hand-made month case (2024, UTC): A earns 100 in Jan; in Feb B earns 50 and A only 80 more; in Mar
/// A earns 300. Month-end totals: Jan 100, Feb 100 + 50*.95 = 147.5, Mar 300 + 50*.95 = 347.5, and
/// the series never goes down. A June fail extends the plays-per-month series (zero-filled), not pp.
#[test]
fn pp_over_time_is_correct_and_never_falls_on_a_hand_made_case() {
    let (a, b) = (uniq_md5(), uniq_md5());
    let plays = vec![
        play(rec(&a, JAN_15_2024, true, 0.9), PlaySource::Own, Some(100.0)),
        play(rec(&b, FEB_10_2024, true, 0.9), PlaySource::Lazer, Some(50.0)),
        play(rec(&a, FEB_10_2024 + 1, true, 0.9), PlaySource::Own, Some(80.0)),
        play(rec(&a, MAR_05_2024, true, 0.9), PlaySource::Own, Some(300.0)),
        play(rec(&b, JUN_02_2024, false, 0.3), PlaySource::Stable, None),
    ];
    let profile = Profile::build(&plays);
    assert_eq!(profile.pp_over_time.len(), 3, "Jan..Mar 2024: {:?}", profile.pp_over_time);
    assert!(close(profile.pp_over_time[0].total_pp, 100.0), "{:?}", profile.pp_over_time);
    assert!(close(profile.pp_over_time[1].total_pp, 147.5), "{:?}", profile.pp_over_time);
    assert!(close(profile.pp_over_time[2].total_pp, 347.5), "{:?}", profile.pp_over_time);
    assert!(profile.pp_over_time.windows(2).all(|w| w[1].total_pp >= w[0].total_pp), "monotone: {:?}", profile.pp_over_time);
    assert_eq!((profile.pp_over_time[0].year, profile.pp_over_time[0].month), (2024, 1));
    assert_eq!(profile.pp_over_time[0].end_ms, 1_706_745_599_999, "2024-01-31T23:59:59.999Z");
    assert_eq!(
        profile.plays_per_month.iter().map(|m| (m.year, m.month, m.plays)).collect::<Vec<_>>(),
        vec![(2024, 1, 1), (2024, 2, 2), (2024, 3, 1), (2024, 4, 0), (2024, 5, 0), (2024, 6, 1)],
        "zero-filled to the last play: {:?}",
        profile.plays_per_month
    );
}

/// The pp disk cache round-trips, a version change drops it whole, a missing file is empty, and a
/// changed play (one pp-read field) gets a different key.
#[test]
fn the_pp_cache_round_trips_and_a_version_change_drops_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(format!("pp-cache-{}.json", std::process::id()));
    assert!(PpCache::load(&path).is_empty(), "a missing cache file is empty");

    let md5 = uniq_md5();
    let r = rec(&md5, JAN_15_2024, true, 0.92);
    let mut changed = r.clone();
    changed.great += 1;
    let (key, changed_key) = (play_cache_key(&r), play_cache_key(&changed));
    assert_eq!(key, play_cache_key(&r));
    assert_ne!(key, changed_key, "a changed judgement invalidates the entry");

    let mut cache = PpCache::new();
    cache.insert(key.clone(), 123.5);
    cache.insert(changed_key.clone(), 0.0);
    cache.save(&path).unwrap();
    let back = PpCache::load(&path);
    assert_eq!(back.version(), PP_CACHE_VERSION);
    assert_eq!(back.len(), 2);
    assert_eq!((back.get(&key), back.get(&changed_key)), (Some(123.5), Some(0.0)));

    let text = std::fs::read_to_string(&path).unwrap().replace(&format!("\"version\":{PP_CACHE_VERSION}"), "\"version\":999999");
    std::fs::write(&path, text).unwrap();
    let dropped = PpCache::load(&path);
    assert!(dropped.is_empty(), "another pp version drops the cache whole");
    assert_eq!(dropped.version(), PP_CACHE_VERSION);
}

/// The pp of a real play is the results screen's pp (same code path), the grouped pass reuses one
/// difficulty calculation per (map, mods), a play whose map is missing is skipped (no pp, out of the
/// totals, still a play), and a second pass from the saved cache computes nothing.
#[test]
fn pp_pass_matches_the_results_screen_and_skips_missing_maps() {
    let bytes = crate::common::map_bytes("linear");
    let md5 = osu_core::golden::md5_hex(&bytes);
    let missing = uniq_md5();

    let mut p1 = rec(&md5, JAN_15_2024, true, 0.92);
    p1.great = 90;
    p1.ok = 5;
    p1.meh = 3;
    p1.miss = 2;
    let mut p2 = p1.clone();
    p2.date_ms += 1;
    p2.great = 80;
    p2.accuracy = 0.85;
    let mut p3 = p1.clone();
    p3.date_ms += 2;
    p3.mods = vec!["HD".into(), "DT".into()];
    p3.rate = 1.5;
    let p4 = rec(&missing, JAN_15_2024, true, 0.92);

    // The results screen's own number for the same plays (its code path, `performance_breakdown`).
    for r in [&p1, &p3] {
        let want = osu_app::lazer_flow::performance_breakdown(r, &bytes).expect("the results screen rates it").0.total;
        let got = pp_for_play(r, &bytes).expect("the profile pass rates it");
        // `LivePp` serves some terms from its Taylor path within a 1e-13 relative bound (osu-pp, commit 58fb2436),
        // so its last value may sit a few units in the last place off the results screen's full calculation
        assert!((got - want).abs() <= want.abs() * 1e-12, "pp {got} vs results-screen {want} for mods {:?}", r.mods);
    }
    assert_eq!(pp_for_play(&rec(&md5, JAN_15_2024, false, 0.9), &bytes), None, "a failed play earns no pp");

    let mut plays = vec![
        play(p1.clone(), PlaySource::Own, None),
        play(p2, PlaySource::Lazer, None),
        play(p3.clone(), PlaySource::Stable, None),
        play(p4, PlaySource::Own, None),
    ];
    let by_md5: HashMap<String, Vec<u8>> = [(md5.clone(), bytes.clone())].into_iter().collect();
    let mut cache = PpCache::new();
    let stats = compute_pp(&mut plays, &mut cache, &|m: &str| by_md5.get(m).cloned());
    assert_eq!((stats.passed, stats.computed, stats.missing_map, stats.uncalculable), (4, 3, 1, 0), "{stats:?}");
    for found in &plays[..3] {
        assert!(found.pp.is_some(), "every found play gets pp: {:?}", found.record.md5);
    }
    assert_eq!(plays[3].pp, None, "the missing map's play gets no pp");
    assert_eq!(plays[0].pp, pp_for_play(&p1, &bytes), "the grouped pass scores like the single one");
    assert_eq!(plays[2].pp, pp_for_play(&p3, &bytes));

    let profile = Profile::build(&plays);
    assert_eq!(profile.play_count, 4, "the missing play still counts as a play");
    assert_eq!(profile.best_performance.len(), 1, "one map's best, the missing map out of the totals");

    // Saved and reloaded, a second pass recomputes nothing and changes nothing.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pp-cache.json");
    cache.save(&path).unwrap();
    let mut again: Vec<PlayWithPp> = plays.iter().map(|p| PlayWithPp { pp: None, ..p.clone() }).collect();
    let mut cache = PpCache::load(&path);
    let stats = compute_pp(&mut again, &mut cache, &|m: &str| by_md5.get(m).cloned());
    assert_eq!((stats.computed, stats.from_cache, stats.missing_map), (0, 3, 1), "{stats:?}");
    assert_eq!(again.iter().map(|p| p.pp).collect::<Vec<_>>(), plays.iter().map(|p| p.pp).collect::<Vec<_>>());
}

/// 20,000 synthetic plays build a profile (2024 maps x 10 plays, some failed): the counts and best
/// list are exact, and the build time is printed (rough: while other tests run beside it).
#[test]
fn the_model_builds_20_000_plays() {
    let mut plays = Vec::with_capacity(20_000);
    for i in 0..20_000i64 {
        let md5 = format!("{:032x}", i % 2000 + 1);
        let passed = i % 7 != 0;
        let pp = passed.then_some((i % 977) as f64 * 1.25);
        plays.push(play(rec(&md5, JAN_15_2024 + i * 86_400, passed, 0.9), PlaySource::Own, pp));
    }
    let t = std::time::Instant::now();
    let profile = Profile::build(&plays);
    eprintln!("profile model build: 20000 plays in {:.0} ms (rough)", t.elapsed().as_secs_f64() * 1000.0);
    assert_eq!(profile.play_count, 20_000);
    assert_eq!(profile.maps_played, 2000);
    assert_eq!(profile.best_performance.len(), 2000);
    assert!(profile.total_pp.is_finite() && profile.total_pp > 0.0);
    assert_eq!(profile.recent.len(), 50);
}

/// The pp pass over every map in `reference/maps` (two plays per map, one mod set): cold (empty
/// cache) and from the saved cache, with both rates printed. Rough numbers: hard maps dominate and
/// other tests run beside it. A map the calculator refuses is skipped in both passes alike.
#[test]
fn pp_pass_over_the_reference_maps() {
    let dir = crate::common::root().join("reference/maps");
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "osu"))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "reference maps in {}", dir.display());

    let mut bytes_of: HashMap<String, Vec<u8>> = HashMap::new();
    let mut base: Vec<PlayWithPp> = Vec::new();
    for file in &files {
        let bytes = std::fs::read(file).unwrap();
        let md5 = osu_core::golden::md5_hex(&bytes);
        for k in 0..2 {
            let mut r = rec(&md5, JAN_15_2024 + k * 1000, true, 0.9);
            r.great = 100;
            r.ok = 10;
            r.meh = 5;
            r.miss = 2 + k as u32;
            base.push(play(r, PlaySource::Own, None));
        }
        bytes_of.insert(md5, bytes);
    }

    let mut cold_plays = base.clone();
    let mut cache = PpCache::new();
    let t = std::time::Instant::now();
    let cold = compute_pp(&mut cold_plays, &mut cache, &|m: &str| bytes_of.get(m).cloned());
    let cold_ms = t.elapsed().as_secs_f64() * 1000.0;
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("pp-cache.json");
    cache.save(&path).unwrap();

    let mut warm_plays = base;
    let mut cache = PpCache::load(&path);
    let t = std::time::Instant::now();
    let warm = compute_pp(&mut warm_plays, &mut cache, &|m: &str| bytes_of.get(m).cloned());
    let warm_ms = t.elapsed().as_secs_f64() * 1000.0;

    eprintln!(
        "pp pass over reference/maps (rough): {} plays ({} maps) cold {:.0} ms ({:.0} plays/s, {} computed, {} uncalculable), warm {:.0} ms ({:.0} cache reads/s, {} from cache)",
        cold.passed,
        files.len(),
        cold_ms,
        cold.passed as f64 / (cold_ms / 1000.0).max(1e-9),
        cold.computed,
        cold.uncalculable,
        warm_ms,
        warm.from_cache as f64 / (warm_ms / 1000.0).max(1e-9),
        warm.from_cache
    );
    assert_eq!(cold.passed, cold.computed + cold.uncalculable, "every reference map byte is found: {cold:?}");
    assert_eq!((warm.computed, warm.from_cache), (0, cold.computed), "the second start recomputes nothing: {warm:?}");
    assert_eq!(warm_plays.iter().map(|p| p.pp).collect::<Vec<_>>(), cold_plays.iter().map(|p| p.pp).collect::<Vec<_>>());
}
