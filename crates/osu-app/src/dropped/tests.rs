use super::*;

#[test]
fn a_replay_file_is_a_drop_kind() {
    assert_eq!(kind_of(Path::new("replays/play.OSR")), Kind::Replay);
}

#[test]
fn an_olz_file_is_a_beatmap_drop_kind() {
    assert_eq!(kind_of(Path::new("sets/map.OLZ")), Kind::Beatmap);
}

fn osu_text() -> Vec<u8> {
    b"osu file format v14\n\n[General]\nAudioFilename: Song.MP3\nMode: 0\n\n[Metadata]\nTitle:Test Title\nArtist:Some Artist\nCreator:Mapper\nVersion:Normal\nBeatmapSetID:777\n\n[TimingPoints]\n0,500,4,2,0,60,1,0\n\n[HitObjects]\n256,192,1000,1,0\n".to_vec()
}

fn zip_file(path: &Path, entries: &[(&str, Vec<u8>)]) {
    use std::io::Write;
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let opts = zip::write::SimpleFileOptions::default();
    for (n, d) in entries {
        z.start_file(*n, opts).unwrap();
        z.write_all(d).unwrap();
    }
    z.finish().unwrap();
}

/// An `.olz` is an `.osz` under lazer's other extension: it imports into the songs folder and lists there.
#[test]
fn an_olz_imports_like_an_osz() {
    let tmp = tempfile::tempdir().unwrap();
    let songs = tmp.path().join("songs");
    let olz = tmp.path().join("1 Some Artist - Test Title.olz");
    zip_file(&olz, &[("a.osu", osu_text()), ("Song.MP3", b"mp3".to_vec())]);
    let open_songs = songs.clone();
    let out = import_all_in(&[olz], move || Library::open_with_stable(None, &open_songs, None, None).map_err(|e| e.to_string()), None, None);
    let (lib, _model) = out.library.expect("the .olz was imported");
    assert_eq!(lib.sets().len(), 1);
    assert!(out.message.contains("Imported 1 beatmap set"), "{}", out.message);
}

/// The library lookup behind an imported replay's names: the fields a normal play's score carries.
#[test]
fn a_replay_import_fills_its_names_from_the_library() {
    let tmp = tempfile::tempdir().unwrap();
    let songs = tmp.path().join("songs");
    let osz = tmp.path().join("set.osz");
    zip_file(&osz, &[("a.osu", osu_text()), ("Song.MP3", b"mp3".to_vec())]);
    let mut lib = Library::open_with_stable(None, &songs, None, None).unwrap();
    lib.import_osz(&osz).unwrap();
    let md5 = lib.sets()[0].difficulties[0].md5.as_ref().unwrap().to_string();

    let src = osr_file(tmp.path(), &md5, |_| {});
    let rec = import_osr_with_library(&src, &tmp.path().join("replays"), Some(&lib)).unwrap();
    assert_eq!(rec.title, "Some Artist - Test Title [Normal]");
    assert_eq!(rec.difficulty, "Normal");
    assert_eq!(rec.set_id, Some(777));
}

/// A set and its replay dropped in one batch: the replay's names are looked up in the library after the set
/// is imported, so they are filled whichever order the files arrived in.
#[test]
fn a_replay_dropped_with_its_set_gets_its_names() {
    let tmp = tempfile::tempdir().unwrap();
    let songs = tmp.path().join("songs");
    let osz = tmp.path().join("set.osz");
    zip_file(&osz, &[("a.osu", osu_text()), ("Song.MP3", b"mp3".to_vec())]);
    // The replay must name the map's MD5, learned by importing the set once beside the probe.
    let md5 = {
        let mut probe = Library::open_with_stable(None, &tmp.path().join("probe-songs"), None, None).unwrap();
        probe.import_osz(&osz).unwrap();
        probe.sets()[0].difficulties[0].md5.as_ref().unwrap().to_string()
    };
    let src = osr_file(tmp.path(), &md5, |o| o.health_graph = "0|100,100|50,".into());
    let open_songs = songs.clone();
    // The replay is listed first, as a drop may order them.
    let out = import_all_in(&[src, osz], move || Library::open_with_stable(None, &open_songs, None, None).map_err(|e| e.to_string()), None, Some(&tmp.path().join("replays")));
    assert!(out.message.contains("Imported 1 beatmap set"), "{}", out.message);
    assert!(out.message.contains("Imported 1 replay"), "{}", out.message);
    let recs = crate::scores::records_for(&md5);
    assert_eq!(recs.len(), 1, "the replay was recorded once");
    assert_eq!(recs[0].title, "Some Artist - Test Title [Normal]");
    assert_eq!(recs[0].difficulty, "Normal");
    assert_eq!(recs[0].set_id, Some(777));
}

/// A replay whose map is not in the open library keeps the empty names it had.
#[test]
fn a_replay_whose_map_is_not_in_the_library_keeps_empty_names() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = Library::open_with_stable(None, &tmp.path().join("songs"), None, None).unwrap();
    let src = osr_file(tmp.path(), &"d".repeat(32), |_| {});
    let rec = import_osr_with_library(&src, &tmp.path().join("replays"), Some(&lib)).unwrap();
    assert_eq!((rec.title.as_str(), rec.difficulty.as_str(), rec.set_id), ("", "", None));
}

/// A stable-written replay dropped with its map in the library is recorded with lazers converted score, not
/// stable's raw total; without the library (no map bytes to convert with) it is refused before anything is copied.
#[test]
fn a_stable_replay_imports_with_its_converted_score_or_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    let songs = tmp.path().join("songs");
    let osz = tmp.path().join("set.osz");
    zip_file(&osz, &[("a.osu", osu_text()), ("Song.MP3", b"mp3".to_vec())]);
    let mut lib = Library::open_with_stable(None, &songs, None, None).unwrap();
    lib.import_osz(&osz).unwrap();
    let md5 = lib.sets()[0].difficulties[0].md5.as_ref().unwrap().to_string();

    let stable = |o: &mut osu_replay::Osr| {
        o.version = 20140721;
        o.total_score = 12_345;
        o.max_combo = 42;
        o.legacy_mods = osu_replay::legacy_mod_bits(&["HD"]);
        o.health_graph = "0|100,100|50,".into();
    };
    let src = osr_file(tmp.path(), &md5, stable);
    let rec = import_osr_with_library(&src, &tmp.path().join("replays"), Some(&lib)).unwrap();
    let input = osu_pp::LegacyScoreInput {
        legacy_total_score: 12_345,
        legacy_mods: osu_replay::legacy_mod_bits(&["HD"]) as u32,
        n300: 90,
        n100: 5,
        n50: 3,
        miss: 2,
        max_combo: 42,
    };
    let converted = osu_pp::standardised_from_legacy(&osu_text(), &input).unwrap().total_score as u64;
    assert_eq!(rec.score, converted, "lazers converted score");
    assert_ne!(rec.score, 12_345, "not stable's raw total");

    let src = osr_file(tmp.path(), &md5, stable);
    assert!(import_osr(&src, &tmp.path().join("replays2")).is_err(), "no library, no conversion, no import");
    assert!(!tmp.path().join("replays2").exists(), "nothing was copied");
}

#[test]
fn an_osr_is_copied_under_its_score_name_and_read_back_as_a_score() {
    let tmp = tempfile::tempdir().unwrap();
    let mut osr = osu_replay::Osr::new(&"a".repeat(32), "tester");
    osr.n300 = 90;
    osr.n100 = 5;
    osr.n50 = 5;
    osr.miss = 0;
    osr.max_combo = 42;
    osr.total_score = 12_345;
    osr.health_graph = "0|100,100|50,".into();
    osr.set_date_ms(1_700_000_000_000);
    let src = tmp.path().join("play.osr");
    std::fs::write(&src, osr.encode().unwrap()).unwrap();

    let rec = import_osr(&src, &tmp.path().join("replays")).unwrap();
    let dest = tmp.path().join("replays").join(format!("{}-1700000000000.osr", "a".repeat(32)));
    assert!(dest.is_file(), "copied under the own-replays name");
    assert_eq!(rec.md5, "a".repeat(32));
    assert_eq!((rec.great, rec.ok, rec.meh, rec.miss, rec.max_combo), (90, 5, 5, 0, 42));
    assert!((rec.accuracy - 0.925).abs() < 1e-12, "{}", rec.accuracy);
    assert_eq!(rec.score, 12_345);
    assert!(rec.passed, "the health graph ends above zero");
    assert_eq!(rec.rank, "A");
}

#[test]
fn a_file_that_is_not_a_replay_is_refused_before_any_copy() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("not-a-replay.osr");
    std::fs::write(&src, b"x").unwrap();
    assert!(import_osr(&src, &tmp.path().join("replays")).is_err());
    assert!(!tmp.path().join("replays").exists(), "nothing was copied");
}

/// A file waiting in the import queue is not deleted by the downloads clear.
#[test]
fn the_clear_keeps_files_waiting_for_the_import() {
    let tmp = tempfile::tempdir().unwrap();
    let (queued, other) = (tmp.path().join("queued.osk"), tmp.path().join("other.osk"));
    std::fs::write(&queued, b"x").unwrap();
    std::fs::write(&other, b"x").unwrap();
    QUEUE.lock().unwrap().push(queued.clone());
    let cleared = crate::skin_browser::clear_downloads(tmp.path());
    QUEUE.lock().unwrap().clear();
    assert_eq!(cleared.map(|c| c.0), Some(1));
    assert!(queued.exists() && !other.exists());
}

fn osr_file(dir: &std::path::Path, md5: &str, edit: impl FnOnce(&mut osu_replay::Osr)) -> std::path::PathBuf {
    let mut osr = osu_replay::Osr::new(md5, "someone");
    osr.n300 = 90;
    osr.n100 = 5;
    osr.n50 = 3;
    osr.miss = 2;
    osr.set_date_ms(1_700_000_000_000);
    edit(&mut osr);
    let src = dir.join("in.osr");
    std::fs::write(&src, osr.encode().unwrap()).unwrap();
    src
}

/// The beatmap hash names the copy: a hash that is a path is refused before anything is written.
#[test]
fn a_replay_whose_hash_is_not_an_md5_is_refused() {
    let tmp = tempfile::tempdir().unwrap();
    for bad in ["..\\..\\evil", "C:\\evil", "../evil", "abc", &"g".repeat(32)] {
        let src = osr_file(tmp.path(), bad, |_| {});
        assert!(import_osr(&src, &tmp.path().join("replays")).is_err(), "{bad}");
    }
    assert!(!tmp.path().join("evil-1700000000000.osr").exists());
    assert!(std::fs::read_dir(tmp.path().join("replays")).map_or(true, |mut d| d.next().is_none()), "nothing was copied");
}

/// The same replay twice, passed or failed, is one import: the second call still returns the record (the
/// caller records it only if no score with its date is saved yet), and no second copy is made.
#[test]
fn a_replay_already_in_the_folder_is_not_imported_again() {
    let tmp = tempfile::tempdir().unwrap();
    let src = osr_file(tmp.path(), &"b".repeat(32), |o| o.health_graph = "0|100,100|0,".into());
    let first = import_osr(&src, &tmp.path().join("replays")).unwrap();
    assert!(!first.passed, "the health graph ends at zero");
    let second = import_osr(&src, &tmp.path().join("replays")).unwrap();
    assert_eq!((second.md5.clone(), second.date_ms, second.passed), (first.md5.clone(), first.date_ms, first.passed));
    let copies: Vec<_> = std::fs::read_dir(tmp.path().join("replays")).unwrap().filter_map(|e| e.ok()).collect();
    assert_eq!(copies.len(), 1, "still exactly one copy in the folder");
}

/// The `.osr` was copied on the first drop but recording its score failed there: dropping it again must retry
/// the score (the copy alone is not the import), and a third drop must not record it twice.
#[test]
fn a_replay_whose_score_save_failed_records_on_the_second_drop() {
    let tmp = tempfile::tempdir().unwrap();
    let uniq = {
        use std::sync::atomic::{AtomicU64, Ordering};
        static CTR: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        format!("{:032x}", nanos ^ ((std::process::id() as u128) << 64) ^ (CTR.fetch_add(1, Ordering::Relaxed) as u128))
    };
    let src = osr_file(tmp.path(), &uniq, |o| o.health_graph = "0|100,100|50,".into());
    let replays = tmp.path().join("replays");
    // First drop: the file is copied (as the import does before recording) but no score is recorded.
    let first = import_osr(&src, &replays).unwrap();
    assert!(crate::scores::records_for(&first.md5).is_empty(), "no score recorded yet");
    // Second drop of the same file: the score is recorded now.
    let out = import_all_in(std::slice::from_ref(&src), || Library::open_with_stable(None, &tmp.path().join("songs"), None, None).map_err(|e| e.to_string()), None, Some(&replays));
    assert!(out.message.contains("Imported 1 replay"), "{}", out.message);
    assert_eq!(crate::scores::records_for(&first.md5).len(), 1, "the retry recorded the score");
    // Third drop: already recorded, so nothing is added.
    let out = import_all_in(std::slice::from_ref(&src), || Library::open_with_stable(None, &tmp.path().join("songs"), None, None).map_err(|e| e.to_string()), None, Some(&replays));
    assert!(out.message.contains("already imported"), "{}", out.message);
    assert_eq!(crate::scores::records_for(&first.md5).len(), 1, "still one score");
}

/// A replay that names its rank (lazer's and this game's own do) keeps it: a pass with misses and an empty health
/// graph is not a fail.
#[test]
fn the_rank_a_replay_names_decides_pass_and_rank() {
    let tmp = tempfile::tempdir().unwrap();
    let src = osr_file(tmp.path(), &"c".repeat(32), |o| {
        o.perfect = false;
        o.info = Some(osu_replay::SoloScoreInfo { rank: Some("B".into()), ..Default::default() });
    });
    let rec = import_osr(&src, &tmp.path().join("replays")).unwrap();
    assert!(rec.passed);
    assert_eq!(rec.rank, "B");
}
