use osu_app::stable_osz::*;

#[test]
fn each_osz_is_offered_once_and_stable_is_left_alone() {
    let tmp = tempfile::tempdir().unwrap();
    let songs = tmp.path().join("Songs");
    std::fs::create_dir_all(songs.join("1 Extracted Set")).unwrap();
    std::fs::write(songs.join("1 Extracted Set").join("inner.osz"), b"x").unwrap();
    std::fs::write(songs.join("2 New Set.osz"), b"aaa").unwrap();
    std::fs::write(songs.join("3 Other.OSZ"), b"bb").unwrap();
    std::fs::write(songs.join("notes.txt"), b"c").unwrap();
    let ledger = tmp.path().join("cfg").join("stable-osz-seen.txt");
    let first = pending(&songs, &ledger);
    let names: Vec<_> = first.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!(names, ["2 New Set.osz", "3 Other.OSZ"], "top level .osz only");
    mark(&ledger, &first);
    assert!(pending(&songs, &ledger).is_empty(), "not offered again");
    // a new file, and a file whose size changed, are offered
    std::fs::write(songs.join("4 Later.osz"), b"d").unwrap();
    std::fs::write(songs.join("2 New Set.osz"), b"aaaa").unwrap();
    assert_eq!(pending(&songs, &ledger).len(), 2);
    // stable's files are untouched
    assert_eq!(std::fs::read(songs.join("3 Other.OSZ")).unwrap(), b"bb");
}
