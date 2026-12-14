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
use osu_replay::{early_version_offset, legacy_mod_bits, legacy_mod_codes, ApiMod, Osr, SoloScoreInfo};
use std::collections::BTreeMap;
use std::path::PathBuf;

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
    if let Some(p) = path_for(&rec.md5, rec.date_ms).filter(|p| p.is_file()) {
        return Some(p);
    }
    let key = (rec.md5.clone(), rec.date_ms);
    let lazer = LAZER.lock().ok().and_then(|g| g.as_ref().and_then(|m| m.get(&key)).cloned());
    lazer.or_else(|| STABLE.lock().ok().and_then(|g| g.as_ref().and_then(|m| m.get(&key)).cloned()))
}

/// Whether a mod code is a difficulty override (`AR9.5`): a Difficulty Adjust prefix and then a number, signed when extended
/// limits let it go below zero (`AR-5.0`).
fn is_override(code: &str) -> bool {
    let Some(rest) = ["CS", "AR", "OD", "HP"].iter().find_map(|&p| code.strip_prefix(p)) else {
        return false;
    };
    let mut chars = rest.chars();
    match chars.next() {
        Some(c) if c.is_ascii_digit() => true,
        Some('-' | '+') => chars.next().is_some_and(|c| c.is_ascii_digit()),
        _ => false,
    }
}

/// Whether a Difficulty Adjust settings map holds a value outside the plain 0 to 10 ranges: only extended limits let such a
/// value be played (Approach Rate below 0, any of them above 10), so the flag is implied by the value itself.
fn da_settings_need_extended(settings: &BTreeMap<String, serde_json::Value>) -> bool {
    settings.iter().any(|(k, v)| {
        let Some(v) = v.as_f64() else { return false };
        matches!(k.as_str(), "circle_size" | "approach_rate" | "overall_difficulty" | "drain_rate") && !(0.0..=10.0).contains(&v)
    })
}

/// `AngleSharpness` -> `angle_sharpness`.
fn snake_case(name: &str) -> String {
    let mut out = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                out.push('_');
            }
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}

/// The JSON value of a setting written as text: a boolean, a whole number or a number when it reads as one, else the text.
fn setting_value(v: &str) -> serde_json::Value {
    if let Ok(b) = v.parse::<bool>() {
        serde_json::json!(b)
    } else if let Ok(n) = v.parse::<i64>() {
        serde_json::json!(n)
    } else if let Some(n) = v.parse::<f64>().ok().filter(|n| n.is_finite()) {
        serde_json::json!(n)
    } else {
        serde_json::json!(v)
    }
}

/// lazer: `APIMod`s of a saved play. The difficulty overrides become one Difficulty Adjust (`DA`), the speed a `speed_change` of the
/// speed mod (a speed other than the mod's own gets a Double Time or Half Time that carries it). `specs` (`ScoreRecord::mod_specs`) give the
/// other settings: Random's seed, Mirror's reflection, Hidden's `only_fade_approach_circles` ... so the replay plays the map it was played on.
pub fn api_mods(codes: &[String], rate: f64, specs: &[String]) -> Vec<ApiMod> {
    let mut out: Vec<ApiMod> = Vec::new();
    let mut da: BTreeMap<String, serde_json::Value> = BTreeMap::new();
    let mut da_extended = false;
    let mut has_speed = false;
    for c in codes {
        if is_override(c) {
            let (name, v) = c.split_at(2);
            if let Ok(v) = v.parse::<f64>() {
                da_extended |= !(0.0..=10.0).contains(&v);
                let key = match name {
                    "CS" => "circle_size",
                    "AR" => "approach_rate",
                    "OD" => "overall_difficulty",
                    _ => "drain_rate",
                };
                da.insert(key.to_string(), serde_json::json!(v));
            }
            continue;
        }
        let mut settings = BTreeMap::new();
        for (k, v) in crate::scores::spec_settings(specs, c).unwrap_or_default() {
            settings.insert(snake_case(k), setting_value(v));
        }
        if matches!(c.as_str(), "DT" | "NC" | "HT" | "DC") {
            has_speed = true;
            settings.insert("speed_change".to_string(), serde_json::json!(rate));
        }
        out.push(ApiMod { acronym: c.clone(), settings });
    }
    if !has_speed && (rate - 1.0).abs() > 1e-9 {
        out.push(ApiMod { acronym: if rate > 1.0 { "DT" } else { "HT" }.to_string(), settings: BTreeMap::from([("speed_change".to_string(), serde_json::json!(rate))]) });
    }
    if !da.is_empty() {
        // lazer: `OsuModDifficultyAdjust.ExtendedLimits` is one of its settings: without it the reader refuses the values
        // above 10 (or an Approach Rate below 0) that extended limits alone let a play carry, so persist it with them.
        if da_extended {
            da.insert("extended_limits".to_string(), serde_json::json!(true));
        }
        out.push(ApiMod { acronym: "DA".to_string(), settings: da });
    }
    out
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

pub fn read(path: &std::path::Path) -> Result<Osr, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    Osr::decode(&bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// What a replay's mods set up for the play that shows it.
pub struct Setup {
    pub mods: Mods,
    pub extras: ModExtras,
}

/// The mods of a replay file: osu-core's and the extras', with the speed the file's speed mod names (a Double Time or Half Time without
/// a `speed_change` is lazer's default 1.5 or 0.75; Nightcore and Daycore are the same speeds with the sound of the mod).
pub fn setup_of(osr: &Osr) -> Result<Setup, String> {
    let mut list: Vec<ApiMod> = match &osr.info {
        Some(i) if !i.mods.is_empty() || osr.legacy_mods == 0 => i.mods.clone(),
        _ => legacy_mod_codes(osr.legacy_mods).into_iter().map(|c| ApiMod { acronym: c.to_string(), settings: BTreeMap::new() }).collect(),
    };
    // lazer: LegacyScoreDecoder.Parse appends ModClassic to a stable replay's mods (as `Osr::mod_codes` does)
    if osr.version < osu_replay::FIRST_LAZER_VERSION && !list.iter().any(|m| m.acronym == "CL") {
        list.push(ApiMod { acronym: "CL".to_string(), settings: BTreeMap::new() });
    }
    // A Difficulty Adjust value outside the plain ranges could only have been played with extended limits on, so a file
    // that omits the flag (written before it was persisted) opens with it on rather than being refused by `Mods`.
    for m in &mut list {
        if m.acronym == "DA" && da_settings_need_extended(&m.settings) {
            m.settings.insert("extended_limits".to_string(), serde_json::json!(true));
        }
    }
    let mut codes: Vec<String> = Vec::new();
    let (mut rate, mut nightcore, mut only_fade) = (None, false, false);
    for m in &list {
        match m.acronym.as_str() {
            // lazer's Touch Device, Autoplay and ScoreV2 mods have no play in this game: drop them (the legacy-bits
            // path drops them in `legacy_mod_codes` already) so the replay still opens
            "TD" | "AT" | "SV2" => crate::errsay!("replay: dropping the {} mod, which this game does not play", m.acronym),
            // Hidden's only-fade setting is the playfield's (`ModExtras`); `apply_score_flags` below puts it in `Mods` too
            "HD" => {
                only_fade = m.settings.get("only_fade_approach_circles").and_then(serde_json::Value::as_bool).unwrap_or(false);
                codes.push("HD".to_string());
            }
            "DT" | "NC" | "HT" | "DC" => {
                let faster = matches!(m.acronym.as_str(), "DT" | "NC");
                nightcore |= matches!(m.acronym.as_str(), "NC" | "DC");
                rate = Some(m.settings.get("speed_change").and_then(serde_json::Value::as_f64).unwrap_or(if faster { 1.5 } else { 0.75 }));
                codes.push(if faster { "DT" } else { "HT" }.to_string());
            }
            // osu-rs: a lazer replay that carries a Fun mod still opens (docs/LAZER-PORT.md); the mod itself is not played.
            // `osr.info` keeps it, so results still show it. Picking one stays refused in `split_codes`.
            a if osu_lazer::mod_select::model::ModDef::find(a).is_some_and(|d| d.is_unavailable()) => {
                crate::errsay!("replay: dropping the {a} mod, which this game does not play");
            }
            _ => codes.push(m.to_code()),
        }
    }
    let (core, mut extras) = ModExtras::split_codes(&codes.join("+"))?;
    extras.nightcore = nightcore;
    extras.only_fade_approach_circles = only_fade;
    let mut mods = Mods::from_codes(&core).map_err(|e| format!("the replay's mods: {e}"))?;
    if let Some(r) = rate {
        mods.rate = r;
    }
    // No Fail, Blinds, Flashlight and only-fade Hidden reach the judge's mods (the score multiplier) from the extras
    extras.apply_score_flags(&mut mods);
    Ok(Setup { mods, extras })
}

/// lazer: `ScoreInfo.HitEvents` of a replay: the replay judged by the real judge (a score loaded from the database has no events until its
/// replay is played; osu-rs judges the file at once, which lazer's `ReplayPlayer` does while it plays). `osu_bytes`: the map's `.osu` file.
pub fn hit_events_of(osr: &Osr, osu_bytes: &[u8]) -> Result<Vec<osu_judge::HitEvent>, String> {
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
    Ok(osu_judge::hit_events(&map, &outcome.judgements))
}

#[cfg(test)]
mod tests {
    use super::*;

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
