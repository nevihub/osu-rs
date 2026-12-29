use super::*;

const MAP: &[u8] = b"osu file format v14\n[General]\nAudioFilename:a.mp3\n[Difficulty]\nOverallDifficulty:5\n[HitObjects]\n256,192,10000,1,0\n";

fn prepared(rate: f64) -> (App, Box<dyn std::any::Any>, PendingMusic) {
    let (mut play, device) = resume_tests::test_app_with_map(MAP);
    play.rate = rate;
    play.music.pitch_kept = false;
    play.music.gate = MusicGate::new(false, 10_000.0);
    let pending = PendingMusic {
        music: AudioEngine::decode_virtual_music(30_000.0, 0.0, None),
        map_first: 10_000.0,
        rate,
        mode: SpeedMode::Resample,
        switch_exclusive: false,
    };
    (play, device, pending)
}

#[test]
fn loader_offset_change_seeks_from_the_requested_map_start_and_waits_for_earlier_audio() {
    let (mut play, _device, pending) = prepared(1.0);
    play.set_beatmap_offset(20.0);
    play.install_pending_music(pending).unwrap();
    let start = play.map_time();
    assert!((start - 10_000.0).abs() < 0.03, "started at {start} ms");
    assert!(play.music.gate.waiting());
    assert!(!play.audio.is_playing());
    // The first opaque frame may arrive before a streaming decoder finishes.
    play.finish_player_entry(crate::frame::PlayerTransform::IDENTITY);
    assert!(!play.entry.practice.holding);
    assert!(!play.audio.is_playing());
    play.poll_music();
    assert!(!play.music.gate.waiting());
    assert!(play.audio.is_playing());
}

#[test]
fn global_offset_change_during_load_scales_with_rate_but_the_map_offset_does_not() {
    let (mut play, _device, pending) = prepared(1.5);
    let mut settings = crate::settings::current();
    settings.offset_ms = -38.0;
    play.apply_settings(&settings);
    play.set_beatmap_offset(20.0);
    play.install_pending_music(pending).unwrap();
    let audio = play.clock.now_ms();
    assert!((audio - 10_037.0).abs() < 0.03, "sought to {audio} ms");
    assert!(!play.music.gate.waiting());
}

#[test]
fn in_play_keys_save_for_audio_aliases_only_and_keep_the_selected_file_identity() {
    // Values here are synthetic. Two names share a hash, one points elsewhere,
    // and the two absent files both have null hashes in BeatmapInfo.AudioEquals.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("index.json");
    let difficulty = |md5: &str, name: &str| serde_json::json!({
        "difficulty_name": md5, "md5": md5, "osu_sha256": "d".repeat(64),
        "audio_file": name, "background_file": "", "length_ms": 10_000.0, "bpm": 120.0
    });
    let index = serde_json::json!({
        "schema": 1, "files_root": dir.path(),
        "sets": [{ "title": "T", "artist": "A", "creator": "C",
            "files": {"a.mp3": "a".repeat(64), "alias.mp3": "a".repeat(64), "b.mp3": "b".repeat(64)},
            "difficulties": [
                difficulty("indexed", "a.mp3"), difficulty("other", "b.mp3"),
                difficulty("shared", "ALIAS.mp3"), difficulty("missing", "gone.mp3"), difficulty("silent", "virtual")
            ]
        }]
    });
    std::fs::write(&path, serde_json::to_vec(&index).unwrap()).unwrap();
    let lib = Arc::new(osu_library::Library::open_with_cache(Some(&path), &dir.path().join("songs"), None).unwrap());
    let r = osu_library::DifficultyRef { set: osu_library::SetId(0), index: 0 };
    assert_eq!(lib.sets()[0].audio_siblings(3), [osu_core::Md5::from("silent")]);
    let (mut play, _device) = resume_tests::test_app_with_map(MAP);
    let loaded = crate::loader::load_difficulty_with_osu(lib, r, &play.args, false, Some(MAP.to_vec())).unwrap();
    play.map_info.md5 = osu_core::golden::md5_hex(&loaded.osu_bytes);
    play.timing.siblings = loaded.offset_siblings;
    let save = dir.path().join("offsets.json");
    play.timing.store = OffsetStore::open(Some(save.clone()));
    play.nudge_beatmap_offset(5.0);
    play.nudge_beatmap_offset(-0.1);
    assert_eq!(play.timing.offsets.beatmap_ms, 4.9);
    assert!(!save.exists());
    play.timing.store.flush();
    let saved = OffsetStore::open(Some(save));
    assert_eq!(saved.get(&play.map_info.md5), Some(4.9));
    assert_eq!(saved.get("shared"), Some(4.9));
    for other in ["indexed", "other", "missing", "silent"] {
        assert_eq!(saved.get(other), None, "changed offset for {other}");
    }
}
