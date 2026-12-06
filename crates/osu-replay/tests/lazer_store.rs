//! The scores in the user's own lazer database (read through a temporary copy: nothing in `%APPDATA%\osu` is written) and their replay files in
//! lazer's file store decode with the reader the app uses to watch them.
//!
//! The test skips with a message when there is no lazer data or no score that has a replay.

use osu_library::{find_lazer_data_dir, read_lazer_scores};
use osu_replay::Osr;

#[test]
fn every_replay_in_lazers_store_decodes_and_agrees_with_its_score_row() {
    let Some(dir) = find_lazer_data_dir() else {
        eprintln!("skipped: no lazer data folder");
        return;
    };
    let scores = read_lazer_scores(&dir).expect("lazer's scores can be read");
    let with_replay: Vec<_> = scores.iter().filter(|s| s.replay_path.is_some() && s.ruleset == 0).collect();
    println!("{} scores in lazer's database, {} osu!standard ones with a replay file", scores.len(), with_replay.len());
    if with_replay.is_empty() {
        eprintln!("skipped: no score with a replay");
        return;
    }
    for s in &with_replay {
        let path = s.replay_path.as_ref().unwrap();
        let osr = Osr::decode(&std::fs::read(path).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert_eq!(osr.beatmap_md5, s.beatmap_md5, "{}: the replay's beatmap", path.display());
        assert!(!osr.frames.is_empty(), "{}: no frames", path.display());
        // the database keeps the mods as the JSON list the file's own `APIMod`s hold
        let db: serde_json::Value = serde_json::from_str(&s.mods_json).unwrap_or(serde_json::Value::Array(vec![]));
        let db_mods: Vec<&str> = db.as_array().map(|a| a.iter().filter_map(|m| m["acronym"].as_str()).collect()).unwrap_or_default();
        if let Some(info) = &osr.info {
            let file_mods: Vec<&str> = info.mods.iter().map(|m| m.acronym.as_str()).collect();
            assert_eq!(file_mods, db_mods, "{}: mods", path.display());
        }
    }
}
