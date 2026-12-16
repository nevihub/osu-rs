//! Replay files (`.osr`, lazer's `LegacyScoreEncoder` format) of osu-rs's own plays.
//!
//! A scored play saves its input next to the score: `%APPDATA%\osu-rs\replays\<md5>-<date_ms>.osr` (never anything under `%APPDATA%\osu`,
//! which is lazer's and read-only). The file holds what lazer's own files hold (frames, the mods as `APIMod`s, the statistics), so lazer's
//! decoder reads it; osu-rs reads lazer's files the same way, see [`crate::lazer_db`] for where lazer keeps its own.
//!
//! lazer: `LegacyScoreEncoder`, `LegacyScoreDecoder`, `ScoreInfo.Mods`, `OsuRuleset.ConvertToLegacyMods`.

use crate::mod_extras::ModExtras;
use crate::scores::ScoreRecord;
use osu_core::Mods;
use osu_judge::ReplayFrame;
use osu_replay::{early_version_offset, legacy_mod_bits, Osr, SoloScoreInfo};
use std::collections::BTreeMap;
use std::path::PathBuf;
pub use osu_practice::api_mods::api_mods;

/// `%APPDATA%\osu-rs\replays`; `None` in test builds (they never touch the player's files) or without `APPDATA`.
pub fn dir() -> Option<PathBuf> {
    if crate::settings::built_for_tests() {
        return None;
    }
    crate::paths::app_data_dir().map(|d| d.join("replays"))
}

/// Where the replay of the play of `md5` that ended at `date_ms` lives (whether or not it exists).
pub fn path_for(md5: &str, date_ms: i64) -> Option<PathBuf> {
    dir().map(|d| d.join(format!("{md5}-{date_ms}.osr")))
}

/// The replay files of the player's lazer scores by (difficulty md5, date ms), found in its database (see `lazer_scores.rs`).
static LAZER: std::sync::Mutex<Option<std::collections::HashMap<(String, i64), PathBuf>>> = std::sync::Mutex::new(None);

pub fn register_lazer(files: std::collections::HashMap<(String, i64), PathBuf>) {
    if let Ok(mut g) = LAZER.lock() {
        *g = Some(files);
    }
}

/// The replay files of the player's stable scores by (difficulty md5, date ms), kept where they are in `<install>\Data\r`
/// (see `stable_scores.rs`): a table of its own, so registering either source never replaces the other.
static STABLE: std::sync::Mutex<Option<std::collections::HashMap<(String, i64), PathBuf>>> = std::sync::Mutex::new(None);

pub fn register_stable(files: std::collections::HashMap<(String, i64), PathBuf>) {
    if let Ok(mut g) = STABLE.lock() {
        *g = Some(files);
    }
}

/// The replay file of a saved score, when one was kept: osu-rs's own, or the one lazer or stable holds for the score.
pub fn path_of(rec: &ScoreRecord) -> Option<PathBuf> {
    if let Some(p) = path_for(&rec.md5, rec.date_ms).filter(|p| pending(p) || p.is_file()) {
        return Some(p);
    }
    let key = (rec.md5.clone(), rec.date_ms);
    let lazer = LAZER.lock().ok().and_then(|g| g.as_ref().and_then(|m| m.get(&key)).cloned());
    lazer.or_else(|| STABLE.lock().ok().and_then(|g| g.as_ref().and_then(|m| m.get(&key)).cloned()))
}

/// The replay file of `rec` made from the `frames` (map time) of the play. `format_version`: the map's, for lazer's early-version offset.
pub fn osr_of(rec: &ScoreRecord, frames: &[ReplayFrame], format_version: i32) -> Osr {
    let mut osr = Osr::new(&rec.md5, crate::scores::PLAYER);
    let shift = early_version_offset(format_version);
    osr.frames = frames.iter().map(|f| ReplayFrame { time: f.time - shift, ..*f }).collect();
    osr.set_date_ms(rec.date_ms);
    osr.n300 = rec.great.min(u32::from(u16::MAX)) as u16;
    osr.n100 = rec.ok.min(u32::from(u16::MAX)) as u16;
    osr.n50 = rec.meh.min(u32::from(u16::MAX)) as u16;
    osr.miss = rec.miss.min(u32::from(u16::MAX)) as u16;
    osr.max_combo = rec.max_combo.min(u32::from(u16::MAX)) as u16;
    osr.total_score = rec.score.min(i32::MAX as u64) as i32;
    osr.perfect = rec.miss == 0;
    let mods = api_mods(&rec.mods, rec.rate, &rec.mod_specs);
    // a Relax play's frames hold the buttons the judge pressed, not the player's: mark the file so playback never
    // mistakes it for one of the older recordings that hold the raw buttons (`crate::replay_source`)
    crate::replay_source::mark(&mut osr, mods.iter().any(|m| m.acronym == "RX"));
    osr.legacy_mods = legacy_mod_bits(&mods.iter().map(|m| m.acronym.as_str()).collect::<Vec<_>>());
    let statistics = BTreeMap::from([
        ("great".to_string(), rec.great as i32),
        ("ok".to_string(), rec.ok as i32),
        ("meh".to_string(), rec.meh as i32),
        ("miss".to_string(), rec.miss as i32),
        ("large_tick_hit".to_string(), rec.tick_hit as i32),
        ("large_tick_miss".to_string(), rec.tick_miss as i32),
        ("slider_tail_hit".to_string(), rec.tail_hit as i32),
    ]);
    osr.info = Some(SoloScoreInfo { mods, statistics, client_version: "osu-rs".to_string(), rank: Some(rec.rank.clone()), ..SoloScoreInfo::default() });
    osr
}

/// Writes the replay of a saved score. A file that exists is left alone (the name holds the play's own date).
pub fn save(rec: &ScoreRecord, frames: &[ReplayFrame], format_version: i32) -> Result<PathBuf, String> {
    let path = path_for(&rec.md5, rec.date_ms).ok_or("no replay folder in this build")?;
    write_file(path, rec, frames, format_version)
}

fn write_file(path: PathBuf, rec: &ScoreRecord, frames: &[ReplayFrame], format_version: i32) -> Result<PathBuf, String> {
    if path.is_file() {
        return Ok(path);
    }
    let bytes = osr_of(rec, frames, format_version).encode().map_err(|e| format!("replay: {e}"))?;
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("replay folder {}: {e}", d.display()))?;
    }
    // written beside, then moved: a crash leaves no torn `.osr` that a later watch would take for a replay
    let tmp = path.with_extension("osr.tmp");
    std::fs::write(&tmp, bytes).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

// Publish a pending path immediately so Results can offer Watch Replay. Only an
// explicit read of that file (or process shutdown) waits for the atomic rename.
use std::sync::{Condvar, LazyLock, Mutex, mpsc};

struct Save {
    path: PathBuf,
    record: ScoreRecord,
    frames: Vec<ReplayFrame>,
    version: i32,
}

static PENDING: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static FINISHED: Condvar = Condvar::new();
static WRITER: LazyLock<Option<mpsc::SyncSender<Save>>> = LazyLock::new(|| {
    let (tx, rx) = mpsc::sync_channel::<Save>(4);
    match std::thread::Builder::new().name("replay-writer".into()).spawn(move || {
        for job in rx {
            job.finish();
        }
    }) {
        Ok(_) => Some(tx),
        Err(e) => {
            crate::diag_warn!("osu-app: cannot start replay writer, saving inline: {e}");
            None
        }
    }
});

fn pending(path: &std::path::Path) -> bool {
    PENDING.lock().unwrap().iter().any(|p| p == path)
}

impl Save {
    fn submit(self) {
        let mut paths = PENDING.lock().unwrap();
        if paths.contains(&self.path) {
            return;
        }
        paths.push(self.path.clone());
        drop(paths);
        // Bound queued memory on a stalled disk. Never discard a score's replay.
        if let Some(tx) = &*WRITER {
            if let Err(e) = tx.send(self) {
                e.0.finish();
            }
        } else {
            self.finish();
        }
    }

    fn finish(self) {
        match write_file(self.path.clone(), &self.record, &self.frames, self.version) {
            Ok(p) => crate::say!("replay saved: {} ({} frames)", p.display(), self.frames.len()),
            Err(e) => crate::diag_warn!("osu-app: {e}"),
        }
        PENDING.lock().unwrap().retain(|p| *p != self.path);
        FINISHED.notify_all();
    }
}

pub(crate) fn save_background(record: &ScoreRecord, frames: Vec<ReplayFrame>, version: i32) {
    if let Some(path) = path_for(&record.md5, record.date_ms) {
        Save { path, record: record.clone(), frames, version }.submit();
    }
}

pub fn flush_saves() {
    drop(FINISHED.wait_while(PENDING.lock().unwrap(), |paths| !paths.is_empty()).unwrap());
}

pub(crate) fn wait_for(path: &std::path::Path) {
    drop(FINISHED.wait_while(PENDING.lock().unwrap(), |paths| paths.iter().any(|p| p == path)).unwrap());
}

pub fn read(path: &std::path::Path) -> Result<Osr, String> {
    wait_for(path);
    osu_practice::replay_setup::read(path)
}

/// What a replay's mods set up for the play that shows it.
pub struct Setup {
    pub mods: Mods,
    pub extras: ModExtras,
}

/// The mods of a replay file: osu-core's and the extras', with the speed the file's speed mod names (a Double Time or Half Time without
/// a `speed_change` is lazer's default 1.5 or 0.75; Nightcore and Daycore are the same speeds with the sound of the mod).
/// The reading is osu-practice's (`replay_setup::setup_of_with`, the app's Fun-mod table passed in); the extras come
/// back in this game's playfield shape (`ModExtras::from_replay`).
pub fn setup_of(osr: &Osr) -> Result<Setup, String> {
    let unavailable = |a: &str| osu_lazer::mod_select::model::ModDef::find(a).is_some_and(|d| d.is_unavailable());
    let setup = osu_practice::replay_setup::setup_of_with(osr, &unavailable)?;
    Ok(Setup { mods: setup.mods, extras: ModExtras::from_replay(&setup.extras) })
}

/// lazer: `ScoreInfo.HitEvents` of a replay: the replay judged by the real judge (a score loaded from the database has no events until its
/// replay is played; osu-rs judges the file at once, which lazer's `ReplayPlayer` does while it plays). `osu_bytes`: the map's `.osu` file.
pub fn hit_events_of(osr: &Osr, osu_bytes: &[u8]) -> Result<Vec<osu_judge::HitEvent>, String> {
    events_with_misses(osr, osu_bytes, None)
}

/// Reuse the saved score's rejudgement for practice timestamps. Comparison rows need only the chart.
pub(crate) fn events_with_misses(osr: &Osr, osu_bytes: &[u8], misses: Option<&mut crate::miss_picker::MissPicker>) -> Result<Vec<osu_judge::HitEvent>, String> {
    let setup = setup_of(osr)?;
    // Autopilot's recorded input cannot reproduce its hit chart. The score supplies its saved results.
    if setup.mods.assist.autopilot {
        return Ok(Vec::new());
    }
    let map = std::sync::Arc::new(osu_core::load_playable(osu_bytes, &setup.mods).map_err(|e| format!("cannot load map: {e}"))?);
    let frames = osr.frames(early_version_offset(map.format_version));
    // A marked recording's frames hold the pressed keys, played back as recorded; an unmarked file keeps the
    // source `run_replay` has always derived for it (Relax synthesizes over its frames), never reinterpreted.
    let outcome = match crate::replay_source::source_of(osr) {
        Some(source) => osu_judge::run_replay_with_source(std::sync::Arc::clone(&map), &frames, None, source),
        None => osu_judge::run_replay(std::sync::Arc::clone(&map), &frames),
    };
    if let Some(picker) = misses {
        *picker = crate::miss_picker::MissPicker::from_judgements(&map, &outcome.judgements);
        picker.setup = Some((setup.mods, setup.extras));
    }
    Ok(osu_judge::hit_events(&map, &outcome.judgements))
}

#[cfg(test)]
mod tests {
    use super::*;
    use osu_replay::ApiMod;

    #[test]
    fn pending_save_is_readable_on_immediate_watch_and_drained_on_exit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("watch.osr");
        let rec = record();
        let frames = vec![ReplayFrame { time: 1234.0, x: 100.0, y: 200.0, left: true, right: false }];
        Save { path: path.clone(), record: rec.clone(), frames: frames.clone(), version: 14 }.submit();
        assert!(pending(&path) || path.is_file());
        assert_eq!(read(&path).unwrap().frames, frames);
        let second = dir.path().join("quit.osr");
        Save { path: second.clone(), record: rec, frames, version: 14 }.submit();
        flush_saves();
        assert!(second.is_file() && !pending(&second));
        assert!(!second.with_extension("osr.tmp").exists());
    }

    fn record() -> ScoreRecord {
        ScoreRecord {
            md5: "a".repeat(32),
            set_id: None,
            title: "t".into(),
            difficulty: "d".into(),
            date_ms: 1_796_364_000_000,
            score: 900_000,
            accuracy: 0.97,
            max_combo: 300,
            great: 100,
            ok: 3,
            meh: 1,
            miss: 1,
            tick_hit: 40,
            tick_miss: 2,
            tail_hit: 20,
            tail_miss: 1,
            max_basic: 105,
            mods: vec![],
            mod_specs: Vec::new(),
            rate: 1.0,
            offset_fixed_ms: 0.0,
            offset_beatmap_ms: 0.0,
            offset_extra_ms: 0.0,
            passed: true,
            rank: "A".into(),
            unstable_rate: None,
            hit_errors: vec![],
            hit_results: vec![],
            spinner: Default::default(),
        }
    }

    #[test]
    fn a_saved_plays_mods_come_back_as_the_same_play_setup() {
        let codes: Vec<String> = ["HD", "DT", "AR9.5", "CS5.0"].iter().map(|s| s.to_string()).collect();
        let mut rec = record();
        rec.mods = codes.clone();
        rec.rate = 1.3;
        let osr = osr_of(&rec, &[ReplayFrame { time: 0.0, x: 1.0, y: 2.0, left: false, right: false }], 14);
        let again = Osr::decode(&osr.encode().unwrap()).unwrap();
        let s = setup_of(&again).unwrap();
        assert!(s.mods.hidden);
        assert_eq!(s.mods.rate, 1.3);
        assert_eq!(s.mods.overrides.ar, Some(9.5));
        assert_eq!(s.mods.overrides.cs, Some(5.0));
    }

    #[test]
    fn a_saved_plays_map_mod_settings_come_back_in_its_replay() {
        let mut rec = record();
        rec.mods = ["HD", "RD"].iter().map(|s| s.to_string()).collect();
        rec.mod_specs = vec!["HD:OnlyFadeApproachCircles=true".into(), "RD:Seed=77;AngleSharpness=9".into()];
        let again = Osr::decode(&osr_of(&rec, &[ReplayFrame { time: 0.0, x: 1.0, y: 2.0, left: false, right: false }], 14).encode().unwrap()).unwrap();
        let s = setup_of(&again).unwrap();
        assert_eq!(s.mods.random.map(|r| (r.seed, r.angle_sharpness)), Some((77, 9.0)));
        assert!(s.mods.hidden && s.extras.only_fade_approach_circles);
        let mut mirrored = record();
        mirrored.mods = vec!["MR".into()];
        mirrored.mod_specs = vec!["MR:Reflection=Vertical".into()];
        let again = Osr::decode(&osr_of(&mirrored, &[ReplayFrame { time: 0.0, x: 1.0, y: 2.0, left: false, right: false }], 14).encode().unwrap()).unwrap();
        assert_eq!(setup_of(&again).unwrap().mods.mirror.map(|m| m.reflection), Some(osu_core::MirrorType::Vertical));
    }

    #[test]
    fn a_replays_flashlight_and_only_fade_hidden_reach_the_judges_multiplier() {
        // lazer: OsuScoreMultiplierCalculatorV2 - FL defaults to 1.2x, HD with OnlyFadeApproachCircles to 1.02x.
        // This goes through setup_of, the path a watched replay really takes.
        let d = osu_core::Difficulty::default();

        let mut stable = Osr::new("a".repeat(32).as_str(), "tester");
        stable.version = 20140721;
        stable.legacy_mods = legacy_mod_bits(&["FL"]);
        let s = setup_of(&stable).expect("stable FL replay opens");
        let m = osu_judge::score_multiplier(&s.mods, &d);
        // a stable replay also gains Classic (LegacyScoreDecoder.Parse), 0.985x with its default ClassicNoteLock
        assert!((m - 1.2 * 0.985).abs() < 1e-12, "stable FL replay multiplier {m}, extras {:?}", s.extras.flashlight);

        let mut lazer = Osr::new("a".repeat(32).as_str(), "tester");
        lazer.info = Some(SoloScoreInfo {
            mods: vec![ApiMod { acronym: "HD".into(), settings: BTreeMap::from([("only_fade_approach_circles".to_string(), serde_json::json!(true))]) }],
            ..SoloScoreInfo::default()
        });
        let s = setup_of(&lazer).expect("lazer HD replay opens");
        assert!(s.extras.only_fade_approach_circles);
        let m = osu_judge::score_multiplier(&s.mods, &d);
        assert!((m - 1.02).abs() < 1e-12, "HD only-fade replay multiplier {m}");

        // an FL play with lazer's settings (size 1.5, no combo-based size): 1 + (1.1 - 1)/5 = 1.02
        let mut sized = Osr::new("a".repeat(32).as_str(), "tester");
        sized.info = Some(SoloScoreInfo {
            mods: vec![ApiMod {
                acronym: "FL".into(),
                settings: BTreeMap::from([("size_multiplier".to_string(), serde_json::json!(1.5)), ("combo_based_size".to_string(), serde_json::json!(false))]),
            }],
            ..SoloScoreInfo::default()
        });
        let s = setup_of(&sized).expect("sized FL replay opens");
        let m = osu_judge::score_multiplier(&s.mods, &d);
        assert!((m - 1.02).abs() < 1e-12, "sized FL replay multiplier {m}");
    }

    #[test]
    fn a_lazer_replay_with_a_fun_mod_still_opens() {
        let mut lazer = Osr::new("a".repeat(32).as_str(), "tester");
        lazer.version = osu_replay::FIRST_LAZER_VERSION;
        let api = |a: &str| ApiMod { acronym: a.to_string(), settings: BTreeMap::new() };
        lazer.info = Some(SoloScoreInfo { mods: vec![api("MG"), api("WU"), api("HD")], ..SoloScoreInfo::default() });
        let s = setup_of(&lazer).expect("a replay with Magnetised and Wind Up opens");
        assert!(s.mods.hidden, "the mods this game plays are kept");
        assert_eq!(lazer.info.as_ref().unwrap().mods.len(), 3, "the file's own list still names the Fun mods for results");
    }

    #[test]
    fn a_stable_replay_with_unsupported_mods_still_opens() {
        // TD + AT + SV2 (and EZ+HR together) must not make setup_of refuse the replay.
        let mut stable = Osr::new("a".repeat(32).as_str(), "tester");
        stable.version = 20140721;
        stable.legacy_mods = legacy_mod_bits(&["TD", "AT", "SV2", "EZ", "HR", "HD"]);
        let s = setup_of(&stable).expect("stable replay with TD/AT/SV2/EZ+HR opens");
        assert!(s.mods.hidden);
        assert!(!(s.mods.easy && s.mods.hard_rock));
        // lazer: LegacyScoreDecoder.Parse appends Classic to a stable replay's mods
        assert!(s.mods.classic.is_some(), "a stable replay plays with Classic");
        let mut lazer = Osr::new("a".repeat(32).as_str(), "tester");
        lazer.version = osu_replay::FIRST_LAZER_VERSION;
        assert!(setup_of(&lazer).unwrap().mods.classic.is_none(), "a lazer replay gets no Classic it did not have");
    }

    #[test]
    fn a_saved_replay_keeps_the_flashlight_settings() {
        let mods = osu_core::Mods { flashlight: Some(osu_core::FlashlightMod { size_multiplier: 1.5, combo_based_size: false, follow_delay: 120.0 }), ..osu_core::Mods::default() };
        let specs = crate::scores::mod_specs_of(&mods, false);
        let api = api_mods(&["FL".to_string()], 1.0, &specs);
        let fl = api.iter().find(|m| m.acronym == "FL").expect("FL in the replay's mods");
        assert_eq!(fl.settings.get("size_multiplier").and_then(serde_json::Value::as_f64), Some(1.5));
        assert_eq!(fl.settings.get("combo_based_size").and_then(serde_json::Value::as_bool), Some(false));
        let mut osr = Osr::new("a".repeat(32).as_str(), "tester");
        osr.version = osu_replay::FIRST_LAZER_VERSION;
        osr.info = Some(SoloScoreInfo { mods: api, ..SoloScoreInfo::default() });
        let s = setup_of(&osr).expect("the replay opens");
        let fl = s.mods.flashlight.expect("Flashlight restored");
        assert!((fl.size_multiplier - 1.5).abs() < 1e-6 && !fl.combo_based_size);
    }

    #[test]
    fn a_stables_replay_file_is_found_for_its_record_without_replacing_lazers() {
        let rec = record();
        let key = (rec.md5.clone(), rec.date_ms);
        register_stable(std::collections::HashMap::from([(key.clone(), PathBuf::from("stable-play.osr"))]));
        assert_eq!(path_of(&rec), Some(PathBuf::from("stable-play.osr")), "the stable file is found in place");

        register_lazer(std::collections::HashMap::from([(key.clone(), PathBuf::from("lazer-play.osr"))]));
        assert_eq!(path_of(&rec), Some(PathBuf::from("lazer-play.osr")), "registering lazer's files leaves stable's registered too, and lazer's is preferred");
        register_lazer(std::collections::HashMap::new());
        assert_eq!(path_of(&rec), Some(PathBuf::from("stable-play.osr")), "stable's file is still there");
        register_stable(std::collections::HashMap::new());
    }

    #[test]
    fn the_early_version_offset_is_taken_off_before_writing_and_added_back_when_read() {
        let rec = record();
        let frames = [ReplayFrame { time: 1000.0, x: 1.0, y: 2.0, left: true, right: false }];
        let osr = Osr::decode(&osr_of(&rec, &frames, 4).encode().unwrap()).unwrap();
        assert_eq!(osr.frames[0].time, 976.0);
        assert_eq!(osr.frames(early_version_offset(4))[0].time, 1000.0);
    }

    #[test]
    fn extended_difficulty_adjust_values_survive_the_osr_round_trip() {
        // AR above 10 and below 0 are only playable with extended limits on: the writer persists the flag, and a signed
        // override never becomes an acronym of its own in the file's mod list.
        for (code, ar) in [("AR10.5", 10.5f32), ("AR-5.0", -5.0)] {
            let mut rec = record();
            rec.mods = vec![code.to_string()];
            let osr = osr_of(&rec, &[ReplayFrame { time: 0.0, x: 1.0, y: 2.0, left: false, right: false }], 14);
            let mods = &osr.info.as_ref().expect("the file's info").mods;
            let da = mods.iter().find(|m| m.acronym == "DA").unwrap_or_else(|| panic!("{code}: no DA mod in {mods:?}"));
            assert_eq!(da.settings.get("extended_limits"), Some(&serde_json::json!(true)), "{code}");
            assert!(mods.iter().all(|m| !m.acronym.starts_with("AR")), "{code}: override leaked as an acronym: {mods:?}");
            let again = Osr::decode(&osr.encode().unwrap()).unwrap();
            assert_eq!(setup_of(&again).unwrap().mods.overrides.ar, Some(ar), "{code}");
        }
        // an in-range value carries no flag
        let api = api_mods(&["AR9.5".to_string()], 1.0, &[]);
        let da = api.iter().find(|m| m.acronym == "DA").expect("DA in the file's mods");
        assert!(!da.settings.contains_key("extended_limits"), "{da:?}");
        assert_eq!(da.settings.get("approach_rate").and_then(serde_json::Value::as_f64), Some(9.5));
    }

    #[test]
    fn a_difficulty_adjust_without_the_extended_flag_still_opens_when_a_value_needs_it() {
        // a file written before the flag was persisted: the value itself says extended limits were on
        for (v, ar) in [(10.5f64, 10.5f32), (-5.0f64, -5.0f32)] {
            let mut osr = Osr::new("a".repeat(32).as_str(), "tester");
            osr.version = osu_replay::FIRST_LAZER_VERSION;
            osr.info = Some(SoloScoreInfo {
                mods: vec![ApiMod { acronym: "DA".into(), settings: BTreeMap::from([("approach_rate".to_string(), serde_json::json!(v))]) }],
                ..SoloScoreInfo::default()
            });
            assert_eq!(setup_of(&osr).unwrap().mods.overrides.ar, Some(ar), "approach_rate {v}");
        }
    }
}
