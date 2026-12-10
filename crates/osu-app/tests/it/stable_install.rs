use osu_app::stable::*;
use std::path::{Path, PathBuf};

const SECRET: &str = "hunter2-never-printed";

/// A fake stable install in `root`: `osu!.exe`, a cfg with a login line, Songs with one reference map, Skins with one skin.
fn fake_install(root: &Path, beatmap_dir: &str) -> PathBuf {
    let install = root.join("osu!");
    std::fs::create_dir_all(install.join("Skins/Cool Skin")).unwrap();
    std::fs::write(install.join("osu!.exe"), b"stub").unwrap();
    std::fs::write(install.join("Skins/Cool Skin/skin.ini"), b"[General]\r\nName: Cool Skin\r\n").unwrap();
    std::fs::write(
        install.join("osu!.tester.cfg"),
        format!("Username = tester\r\nPassword = {SECRET}\r\nbeatmapdirectory   =   {beatmap_dir}\r\nSkin = Cool Skin\r\n"),
    )
    .unwrap();
    let set = if Path::new(beatmap_dir).is_absolute() { PathBuf::from(beatmap_dir) } else { install.join(beatmap_dir) }.join("1 Artist - Title");
    std::fs::create_dir_all(&set).unwrap();
    std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/maps/linear.osu"), set.join("a.osu")).unwrap();
    install
}

#[test]
fn default_install_is_found_in_local_app_data() {
    let tmp = tempfile::tempdir().unwrap();
    let local = tmp.path().join("Local");
    let install = fake_install(&local, "Songs");
    let roots = candidate_roots(Vec::new(), Some(&local));
    assert_eq!(install_in(&roots), Some(install));
}

#[test]
fn the_registry_folder_comes_first_and_a_folder_without_the_exe_does_not_count() {
    let tmp = tempfile::tempdir().unwrap();
    let local = tmp.path().join("Local");
    let _default = fake_install(&local, "Songs");
    let other = tmp.path().join("Other");
    let moved = fake_install(&other, "Songs");
    let empty = tmp.path().join("gone");
    std::fs::create_dir_all(&empty).unwrap();
    // A stale registry entry (folder without osu!.exe) is skipped; a good one beats the default.
    assert_eq!(install_in(&candidate_roots(vec![empty.clone(), moved.clone()], Some(&local))), Some(moved));
    // Nothing installed: no install and no error.
    // (`C:\Games\osu!` is always the last candidate and may exist on this PC, so only the temp candidates are checked.)
    let mut roots = candidate_roots(vec![empty], Some(&tmp.path().join("nowhere")));
    roots.pop();
    assert_eq!(install_in(&roots), None);
}

#[test]
fn registry_command_gives_the_exe_folder() {
    assert_eq!(exe_dir_from_command(r#""C:\Users\me\AppData\Local\osu!\osu!.exe" "%1""#), Some(PathBuf::from(r"C:\Users\me\AppData\Local\osu!")));
    assert_eq!(exe_dir_from_command(r#"C:\osu!\osu!.exe "%1""#), Some(PathBuf::from(r"C:\osu!")));
    assert_eq!(exe_dir_from_command(r#""D:\osu!.exe" "%1""#), Some(PathBuf::from(r"D:\")), "a drive-root install keeps its root");
    assert_eq!(exe_dir_from_command(""), None);
}

#[test]
fn beatmap_directory_is_honoured_relative_absolute_and_by_default() {
    let tmp = tempfile::tempdir().unwrap();
    let install = fake_install(tmp.path(), "Maps");
    assert_eq!(songs_dir_of(&install, Some("tester")), install.join("Maps"));
    // The first osu!.<name>.cfg is used when the user name matches none.
    assert_eq!(songs_dir_of(&install, Some("someone-else")), install.join("Maps"));
    let abs = tmp.path().join("Elsewhere");
    let install2 = fake_install(&tmp.path().join("two"), abs.to_str().unwrap());
    assert_eq!(songs_dir_of(&install2, Some("tester")), abs);
    // No cfg (or no BeatmapDirectory line): Songs.
    std::fs::remove_file(install.join("osu!.tester.cfg")).unwrap();
    assert_eq!(songs_dir_of(&install, Some("tester")), install.join("Songs"));
}

#[test]
fn only_the_asked_key_is_read_from_the_cfg() {
    let tmp = tempfile::tempdir().unwrap();
    let install = fake_install(tmp.path(), "Songs");
    let cfg = install.join("osu!.tester.cfg");
    assert_eq!(cfg_value(&cfg, "BeatmapDirectory").as_deref(), Some("Songs"));
    assert_eq!(cfg_value(&cfg, "Skin").as_deref(), Some("Cool Skin"));
    assert_eq!(cfg_value(&cfg, "NoSuchKey"), None);
    // `Pass` is a prefix of the password key but not the key.
    assert_eq!(cfg_value(&cfg, "Pass"), None);
    // No function of this module puts the login line into anything it returns.
    let everything = format!("{:?} {:?} {:?}", songs_dir_of(&install, Some("tester")), skins_dir_of(&install), cfg_value(&cfg, "BeatmapDirectory"));
    assert!(!everything.contains(SECRET));
}

#[test]
fn stable_skins_are_listed_and_found_in_place() {
    let tmp = tempfile::tempdir().unwrap();
    let install = fake_install(tmp.path(), "Songs");
    let skins = skins_dir_of(&install);
    assert_eq!(osu_app::own_skins::names_in(Some(&skins)), ["Cool Skin"]);
    assert_eq!(osu_app::own_skins::path_in(Some(&skins), "cool skin"), Some(skins.join("Cool Skin")));
}

#[test]
fn the_fake_songs_folder_is_read_by_the_library_scan() {
    let tmp = tempfile::tempdir().unwrap();
    let install = fake_install(tmp.path(), "Maps");
    let songs = songs_dir_of(&install, Some("tester"));
    let cache = tmp.path().join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    let r = osu_library::refresh_stable_cache(&songs, &cache).unwrap();
    assert_eq!(r.folders, 1);
}

#[test]
fn a_moved_install_is_no_error() {
    let tmp = tempfile::tempdir().unwrap();
    let install = fake_install(tmp.path(), "Songs");
    std::fs::remove_dir_all(&install).unwrap();
    assert_eq!(install_in(&candidate_roots(vec![install.clone()], None)).filter(|p| p.starts_with(tmp.path())), None);
    assert_eq!(songs_dir_of(&install, Some("tester")), install.join("Songs"));
    assert!(osu_app::own_skins::names_in(Some(&skins_dir_of(&install))).is_empty());
}
