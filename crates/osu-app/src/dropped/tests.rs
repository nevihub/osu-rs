use super::*;

#[test]
fn a_replay_file_is_a_drop_kind() {
    assert_eq!(kind_of(Path::new("replays/play.OSR")), Kind::Replay);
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

/// The same replay twice, passed or failed, is one import.
#[test]
fn a_replay_already_in_the_folder_is_not_imported_again() {
    let tmp = tempfile::tempdir().unwrap();
    let src = osr_file(tmp.path(), &"b".repeat(32), |o| o.health_graph = "0|100,100|0,".into());
    let first = import_osr(&src, &tmp.path().join("replays")).unwrap();
    assert!(!first.passed, "the health graph ends at zero");
    assert_eq!(import_osr(&src, &tmp.path().join("replays")).unwrap_err(), "already imported");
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
