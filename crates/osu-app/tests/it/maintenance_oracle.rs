//! Maintenance delete/restore effects against lazer's own managers: the oracle (`lazer-oracle maintenance`,
//! golden `reference/golden/maintenance/maintenance.json`, two byte-identical fresh runs) seeds a scratch realm
//! with the same fixed set this test builds as osu-rs's own files (two imported sets - the first with two video
//! files - one skin, two scores, two collections, two mod presets, two non-zero offsets), runs lazers
//! BeatmapManager/SkinManager/ScoreManager calls and the collections/mod-presets settings methods in a fixed
//! order, and records the seeded items' state after each action. This test runs osu-rs's shipped maintenance
//! functions over its copy of the set in the same order and compares the canonical state (visible/pending sets
//! with difficulties, hidden flags and offsets, video files left, skins, scores, collections, presets) and the
//! changed count after every shipped action, exactly (numbers compared as exact f64, no tolerance).
//!
//! Deliberate divergences, recorded in the golden but not compared as equal (see SCHEMA.md, "maintenance"):
//! lazers notification and dialog texts without osu-rs's own-data scope lines/counts (the dialog bodies' first
//! line and the presets/video notification outcomes do match; the bodies are checked line by line below), the
//! hidden-restore count (osu-rs's own sets carry no hidden marker, so its restore returns 0 where lazer cleared
//! 1; the state after matches), and the skins/scores bulk deletes, which osu-rs ships disabled by user decision
//! 2026-12-09: the golden shows lazer soft-deleting them, this test asserts `run_delete` refuses both and
//! leaves everything unchanged. "Import files..." and "Run latency certifier..." stay disabled (shortcut in
//! `settings/sections.rs`).

use crate::common::{golden, map_bytes};
use osu_app::maintenance::{
    delete_all_beatmaps, delete_all_collections, delete_all_mod_presets, delete_beatmap_videos, reset_offsets, restore_beatmaps,
    restore_hidden_difficulties, restore_mod_presets, run_delete,
};
use osu_app::scores::{ScoreRecord, ScoreStore, SpinnerCounts};
use osu_lazer::mod_select::model::{Mod, ModDef};
use osu_lazer::mod_select::presets::{ModPreset, PresetSource};
use osu_lazer::settings::panel::MaintenanceKind;
use osu_lazer::song_select::data::CollectionInfo;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const DATE_A_MS: i64 = 1704164645000; // 2024-01-02T03:04:05Z, the oracle's first seeded score
const DATE_B_MS: i64 = 1704251045000; // one day later, its second

fn md5_of(bytes: &[u8]) -> String {
    osu_core::golden::md5_hex(bytes)
}

fn write(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn score(md5: &str, date_ms: i64, score: u64) -> ScoreRecord {
    ScoreRecord {
        md5: md5.into(),
        set_id: Some(9001),
        title: "Artist - Title [Insane]".into(),
        difficulty: "Insane".into(),
        date_ms,
        score,
        accuracy: 0.98,
        max_combo: 300,
        great: 300,
        ok: 0,
        meh: 0,
        miss: 0,
        tick_hit: 0,
        tick_miss: 0,
        tail_hit: 0,
        tail_miss: 0,
        max_basic: 300,
        max_tick: 0,
        max_tail: 0,
        mods: Vec::new(),
        mod_specs: Vec::new(),
        rate: 1.0,
        offset_fixed_ms: 0.0,
        offset_beatmap_ms: 0.0,
        offset_extra_ms: 0.0,
        passed: true,
        rank: "S".into(),
        unstable_rate: None,
        hit_errors: Vec::new(),
        hit_results: Vec::new(),
        spinner: SpinnerCounts::default(),
    }
}

/// Exact compare of two canonical JSON values: object key sets identical, arrays elementwise, numbers equal as
/// f64 (exact, no tolerance), everything else equal. `path` names the first difference.
fn assert_exact(want: &Value, got: &Value, path: &str) {
    match (want, got) {
        (Value::Number(a), Value::Number(b)) => {
            assert_eq!(a.as_f64(), b.as_f64(), "number differs at {path}: want {a}, got {b}");
        }
        (Value::Object(a), Value::Object(b)) => {
            assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>(), "object keys differ at {path}");
            for (k, v) in a {
                assert_exact(v, &b[k], &format!("{path}.{k}"));
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "array length differs at {path}: want {a:?}, got {b:?}");
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                assert_exact(x, y, &format!("{path}[{i}]"));
            }
        }
        _ => assert_eq!(want, got, "value differs at {path}"),
    }
}

struct Fixture {
    songs: PathBuf,
    skins: PathBuf,
    scores_path: PathBuf,
    collections_path: PathBuf,
    presets_path: PathBuf,
    offsets_path: PathBuf,
    md5_a: String,
    md5_b: String,
}

impl Fixture {
    fn key_of(&self, md5s: &[String]) -> &'static str {
        if md5s.iter().any(|m| m == &self.md5_a) {
            "a"
        } else if md5s.iter().any(|m| m == &self.md5_b) {
            "b"
        } else {
            panic!("a set folder holding only foreign difficulties: {md5s:?}")
        }
    }

    /// One set folder's canonical form: difficulties by md5, video file names sorted.
    fn set_state(&self, dir: &Path, offsets: &osu_app::offsets::OffsetStore) -> (Vec<String>, Value) {
        let mut md5s: Vec<String> = Vec::new();
        let mut videos: Vec<String> = Vec::new();
        for e in std::fs::read_dir(dir).unwrap().filter_map(Result::ok) {
            let p = e.path();
            if !p.is_file() {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_string();
            let lower = name.to_ascii_lowercase();
            if lower.ends_with(".osu") {
                md5s.push(md5_of(&std::fs::read(&p).unwrap()));
            } else if [".mp4", ".mov", ".avi", ".flv", ".mpg", ".wmv", ".m4v"].iter().any(|x| lower.ends_with(x)) {
                videos.push(name);
            }
        }
        md5s.sort();
        videos.sort();
        let difficulties: Vec<Value> = md5s
            .iter()
            .map(|m| json!({"md5": m, "hidden": false, "offset_ms": offsets.get(m).unwrap_or(0.0)}))
            .collect();
        let key = self.key_of(&md5s);
        (md5s, json!({"key": key, "difficulties": difficulties, "videos": videos}))
    }

    fn scan_sets(&self, root: &Path, offsets: &osu_app::offsets::OffsetStore) -> Vec<Value> {
        let mut sets = Vec::new();
        let Ok(rd) = std::fs::read_dir(root) else { return sets };
        for e in rd.filter_map(Result::ok) {
            let p = e.path();
            if !p.is_dir() || e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            // A set is a folder holding a `.osu` file directly (maintenance.rs's own-import test).
            let has_osu = std::fs::read_dir(&p).unwrap().filter_map(Result::ok).any(|f| f.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("osu")));
            if has_osu {
                sets.push(self.set_state(&p, offsets).1);
            }
        }
        sets.sort_by_key(|v| v["key"].as_str().unwrap().to_string());
        sets
    }

    fn snapshot(&self) -> Value {
        let offsets = osu_app::offsets::OffsetStore::open(Some(self.offsets_path.clone()));
        let visible = self.scan_sets(&self.songs, &offsets);
        let pending_root = self.songs.join(".maintenance-deleted");
        let pending_sets: Vec<Value> = self
            .scan_sets(&pending_root, &offsets)
            .iter()
            .map(|v| json!(v["key"].as_str().unwrap()))
            .collect();

        let mut skins_visible: Vec<String> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&self.skins) {
            for e in rd.filter_map(Result::ok) {
                let p = e.path();
                if p.is_dir() && p.join("skin.ini").is_file() {
                    skins_visible.push(e.file_name().to_string_lossy().to_string());
                }
            }
        }
        skins_visible.sort();

        let store = ScoreStore::open(Some(self.scores_path.clone()));
        let mut scores_visible: Vec<String> = store
            .for_map(&self.md5_a, false)
            .iter()
            .map(|r| format!("{}:{}:{}", self.md5_a, r.date_ms, r.score))
            .collect();
        scores_visible.sort();

        let mut collections: Vec<Value> = osu_app::own_collections::load_own_from(&self.collections_path)
            .iter()
            .map(|c| {
                let mut md5s = c.md5s.clone();
                md5s.sort();
                json!({"name": c.name, "md5s": md5s})
            })
            .collect();
        collections.sort_by_key(|v| v["name"].as_str().unwrap().to_string());

        let preset_items = |path: &Path| -> Vec<Value> {
            let mut items: Vec<Value> = osu_app::mod_presets::load_own_from(path)
                .iter()
                .map(|p| json!({"name": p.name, "mods": p.mods.iter().map(|m| m.acronym()).collect::<Vec<_>>()}))
                .collect();
            items.sort_by_key(|v| v["name"].as_str().unwrap().to_string());
            items
        };
        let deleted_presets = self.presets_path.with_file_name("mod-presets.deleted.json");

        json!({
            "sets_visible": visible,
            "sets_pending": pending_sets,
            "skins_visible": skins_visible,
            "skins_pending": [],
            "scores_visible": scores_visible,
            "scores_pending": [],
            "collections": collections,
            "presets_visible": preset_items(&self.presets_path),
            "presets_pending": preset_items(&deleted_presets),
        })
    }
}

fn build_fixture(dir: &Path) -> Fixture {
    let songs = dir.join("osu-rs").join("songs");
    let skins = dir.join("osu-rs").join("skins");
    let root = dir.join("osu-rs");
    let md5_a = md5_of(&map_bytes("linear"));
    let md5_b = md5_of(&map_bytes("catmull"));

    write(&songs.join("Oracle Set A").join("a.osu"), &map_bytes("linear"));
    write(&songs.join("Oracle Set A").join("a-first.mp4"), b"first video");
    write(&songs.join("Oracle Set A").join("b-second.mp4"), b"second video");
    write(&songs.join("Oracle Set B").join("b.osu"), &map_bytes("catmull"));
    write(&skins.join("Oracle Skin").join("skin.ini"), b"[General]\nName: Oracle Skin\nAuthor: oracle\n");

    let scores_path = root.join("scores.log");
    let mut store = ScoreStore::open(Some(scores_path.clone()));
    store.add(score(&md5_a, DATE_A_MS, 1234567)).unwrap();
    store.add(score(&md5_a, DATE_B_MS, 987654)).unwrap();

    let collections_path = root.join("collections.json");
    osu_app::own_collections::save_own_to(
        &collections_path,
        &[
            CollectionInfo { id: "00000000-0000-0000-0000-000000000001".into(), name: "Fav".into(), md5s: vec![md5_a.clone()] },
            CollectionInfo { id: "00000000-0000-0000-0000-000000000002".into(), name: "Practice".into(), md5s: Vec::new() },
        ],
    );

    let presets_path = root.join("mod-presets.json");
    let preset = |name: &str, codes: &[&str]| ModPreset {
        name: name.into(),
        description: String::new(),
        mods: codes.iter().map(|c| Mod::new(ModDef::find(c).unwrap())).collect(),
        source: PresetSource::Own,
    };
    osu_app::mod_presets::save_own_to(&presets_path, &[preset("HR farm", &["HR"]), preset("HD play", &["HD", "DT"])]);

    let offsets_path = root.join("beatmap-offsets.json");
    let mut offsets = osu_app::offsets::OffsetStore::open(Some(offsets_path.clone()));
    offsets.set(&md5_a, 12.5).unwrap();
    offsets.set(&md5_b, -3.0).unwrap();

    Fixture { songs, skins, scores_path, collections_path, presets_path, offsets_path, md5_a, md5_b }
}

/// PROVEN (effects): the shipped Maintenance actions over osu-rs's own copy of the oracle's fixed set leave
/// exactly the state lazers managers leave, counts included. The skins/scores steps and wording divergences
/// are asserted as divergences, not matches (see the module doc).
#[test]
fn maintenance_actions_match_the_lazer_managers() {
    let Some(g) = golden("reference/golden/maintenance/maintenance.json") else { return };
    let steps = g["steps"].as_array().expect("golden steps");
    let by_action: std::collections::HashMap<&str, &Value> = steps.iter().map(|s| (s["action"].as_str().unwrap(), s)).collect();

    // The seed maps are the maps this test copies.
    assert_eq!(g["maps"]["a_md5"].as_str().unwrap(), md5_of(&map_bytes("linear")));
    assert_eq!(g["maps"]["b_md5"].as_str().unwrap(), md5_of(&map_bytes("catmull")));

    // Dialog bodies: lazers wording is the first line of ours; the second line is osu-rs's own-data scope note.
    for (key, kind) in [
        ("beatmaps", MaintenanceKind::Beatmaps),
        ("beatmap_videos", MaintenanceKind::BeatmapVideos),
        ("offsets", MaintenanceKind::BeatmapOffsets),
        ("skins", MaintenanceKind::Skins),
        ("collections", MaintenanceKind::Collections),
        ("scores", MaintenanceKind::Scores),
        ("mod_presets", MaintenanceKind::ModPresets),
    ] {
        let lazer = g["dialog_bodies"][key].as_str().expect("dialog body");
        let ours = kind.delete_body();
        assert!(ours == lazer || ours.starts_with(&format!("{lazer}\n")), "{key}: our body must be lazers plus its scope line");
    }

    // Lazers skins/scores steps (recorded, deliberately not matched): both soft-delete everything seeded.
    assert_eq!(by_action["delete_skins"]["state"]["skins_pending"], json!(["Oracle Skin"]));
    assert_eq!(by_action["delete_scores"]["state"]["scores_pending"].as_array().unwrap().len(), 2);
    assert_eq!(by_action["seed"]["state"]["sets_visible"][1]["difficulties"][0]["hidden"], json!(true));

    let dir = tempfile::tempdir().unwrap();
    let f = build_fixture(dir.path());

    // (golden action, our changed count, compare the count?) - restore_hidden is state-only: lazer cleared 1
    // hidden flag, ours has none to clear and returns 0.
    let check = |action: &str, got_count: usize, compare_count: bool| {
        let want = by_action[action];
        if compare_count {
            assert_eq!(got_count as i64, want["count"].as_i64().unwrap(), "{action}: changed count");
        }
        assert_exact(&want["state"], &f.snapshot(), action);
    };

    check("restore_hidden_difficulties", restore_hidden_difficulties(&f.songs).unwrap(), false);
    assert_eq!(by_action["restore_hidden_difficulties"]["count"], json!(1), "lazer cleared the seeded hidden difficulty");
    check("delete_beatmap_videos", delete_beatmap_videos(&f.songs).unwrap(), true);
    check("reset_offsets", reset_offsets(&f.offsets_path).unwrap(), true);
    check("delete_beatmaps", delete_all_beatmaps(&f.songs).unwrap(), true);
    check("delete_beatmap_videos_pending", delete_beatmap_videos(&f.songs).unwrap(), true);
    check("restore_beatmaps", restore_beatmaps(&f.songs).unwrap(), true);
    check("delete_beatmap_videos_restored", delete_beatmap_videos(&f.songs).unwrap(), true);
    check("delete_collections", delete_all_collections(&f.collections_path).unwrap(), true);
    check("delete_mod_presets", delete_all_mod_presets(&f.presets_path).unwrap(), true);
    check("delete_mod_presets_again", delete_all_mod_presets(&f.presets_path).unwrap(), true);
    check("restore_mod_presets", restore_mod_presets(&f.presets_path).unwrap(), true);
    check("restore_mod_presets_again", restore_mod_presets(&f.presets_path).unwrap(), true);

    // The disabled bulk deletes refuse at the dispatch and change nothing (user decision 2026-12-09).
    for kind in [MaintenanceKind::Skins, MaintenanceKind::Scores] {
        let err = run_delete(kind).unwrap_err();
        assert!(err.contains("disabled"), "{kind:?}: {err}");
    }
    assert_exact(&by_action["restore_mod_presets_again"]["state"], &f.snapshot(), "after refused skins/scores deletes");
}
