//! The stable Songs scanner, its cache, the incremental refresh and the md5 de-duplication, on temp folders only.

use osu_library::{refresh_stable_cache, Library, Source};
use std::fs;
use std::path::Path;

/// `[Difficulty]` of `osu()`: none of the four settings (lazer's default 5 for each).
fn osu(title: &str, version: &str, mode: i32, last_ms: i32) -> String {
    format!(
        "osu file format v14\n\n[General]\nAudioFilename: a.mp3\nPreviewTime: 1000\nMode: {mode}\n\n[Metadata]\nTitle:{title}\nArtist:Art\nCreator:Cre\nVersion:{version}\nBeatmapSetID:77\n\n[Difficulty]\nSliderMultiplier:1.4\n\n[Events]\n0,0,\"bg.jpg\",0,0\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0\n256,192,{last_ms},1,0\n"
    )
}

fn set(songs: &Path, folder: &str, files: &[(&str, String)]) {
    let d = songs.join(folder);
    fs::create_dir_all(&d).unwrap();
    for (n, c) in files {
        fs::write(d.join(n), c).unwrap();
    }
    fs::write(d.join("a.mp3"), b"audio").unwrap();
    fs::write(d.join("BG.jpg"), b"pic").unwrap();
}

fn md5_hex(s: &str) -> String {
    format!("{:x}", md5::compute(s.as_bytes()))
}

#[test]
fn scanner_filters_mode_and_reads_md5_and_length() {
    let tmp = tempfile::tempdir().unwrap();
    let (songs, cache) = (tmp.path().join("Songs"), tmp.path().join("cache"));
    let std_map = osu("Song", "Easy", 0, 3000);
    set(&songs, "1 Art - Song", &[("a [Easy].osu", std_map.clone()), ("a [Taiko].osu", osu("Song", "Taiko", 1, 3000))]);
    set(&songs, "2 Only Taiko", &[("t.osu", osu("T", "x", 1, 3000))]);
    fs::create_dir_all(songs.join("3 empty")).unwrap();
    let s = refresh_stable_cache(&songs, &cache).unwrap();
    assert_eq!((s.folders, s.rescanned, s.removed, s.written), (3, 3, 0, true));
    let lib = Library::open_with_stable(None, &tmp.path().join("own"), Some(&cache), Some(&songs)).unwrap();
    assert_eq!(lib.stable_set_count(), 1);
    let set = &lib.sets()[0];
    assert_eq!((set.source, set.title.as_str(), set.online_id), (Source::Stable, "Song", Some(77)));
    assert_eq!(set.difficulties.len(), 1);
    let d = &set.difficulties[0];
    assert_eq!(d.name, "Easy");
    assert_eq!(d.md5, Some(md5_hex(&std_map).into()));
    assert_eq!((d.length_ms, d.bpm, d.preview_time_ms, d.star_rating), (2000.0, 120.0, Some(1000), None));
    assert_eq!((d.audio_file.as_str(), d.background_file.as_str()), ("a.mp3", "bg.jpg"));
    // `osu()` has no AR/CS/OD/HP lines: lazer's default of 5 for each, through the stable cache file
    assert_eq!((d.approach_rate, d.circle_size, d.overall_difficulty, d.drain_rate), (5.0, 5.0, 5.0, 5.0));
    // Files resolve inside the set folder, any case, and cannot escape it.
    let r = lib.search("easy")[0];
    assert_eq!(lib.read_osu(r).unwrap(), std_map.as_bytes());
    assert_eq!(lib.read_file(r.set, "A.MP3").unwrap(), b"audio");
    assert_eq!(lib.read_file(r.set, "bg.jpg").unwrap(), b"pic");
    assert!(lib.read_file(r.set, "../2 Only Taiko/t.osu").is_err());
    assert!(lib.read_file(r.set, "nope.png").is_err());
}

#[test]
fn cache_round_trip_and_wrong_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let (songs, cache) = (tmp.path().join("Songs"), tmp.path().join("cache"));
    set(&songs, "a", &[("a.osu", osu("A", "E", 0, 2000))]);
    set(&songs, "b", &[("b.osu", osu("B", "E", 0, 2500))]);
    refresh_stable_cache(&songs, &cache).unwrap();
    let open = |s: &Path| Library::open_with_stable(None, &tmp.path().join("own"), Some(&cache), Some(s)).unwrap();
    let l = open(&songs);
    assert_eq!(l.stable_set_count(), 2);
    assert_eq!(l.sets().iter().map(|s| s.title.as_str()).collect::<Vec<_>>(), ["A", "B"]);
    // Nothing changed: nothing is read again or written.
    let s = refresh_stable_cache(&songs, &cache).unwrap();
    assert_eq!((s.rescanned, s.removed, s.written), (0, 0, false));
    // A cache made for another folder is not used; a damaged one is not used.
    assert_eq!(open(&tmp.path().join("Elsewhere")).stable_set_count(), 0);
    let file = osu_library::stable_cache_file(&cache);
    let mut bytes = fs::read(&file).unwrap();
    bytes[40] ^= 0xFF;
    fs::write(&file, bytes).unwrap();
    assert_eq!(open(&songs).stable_set_count(), 0);
    // No cache folder given: no stable sets.
    assert_eq!(Library::open_with_stable(None, &tmp.path().join("own"), None, Some(&songs)).unwrap().stable_set_count(), 0);
}

#[test]
fn refresh_reads_only_changed_new_and_drops_deleted() {
    let tmp = tempfile::tempdir().unwrap();
    let (songs, cache) = (tmp.path().join("Songs"), tmp.path().join("cache"));
    set(&songs, "keep", &[("k.osu", osu("Keep", "E", 0, 2000))]);
    set(&songs, "change", &[("c.osu", osu("Change", "E", 0, 2000))]);
    set(&songs, "gone", &[("g.osu", osu("Gone", "E", 0, 2000))]);
    refresh_stable_cache(&songs, &cache).unwrap();
    // changed: a difficulty added; new: a folder; deleted: a folder.
    fs::write(songs.join("change").join("c2.osu"), osu("Change", "Hard", 0, 4000)).unwrap();
    set(&songs, "fresh", &[("f.osu", osu("Fresh", "E", 0, 2000))]);
    fs::remove_dir_all(songs.join("gone")).unwrap();
    let s = refresh_stable_cache(&songs, &cache).unwrap();
    assert_eq!((s.folders, s.rescanned, s.removed, s.written), (3, 2, 1, true));
    let lib = Library::open_with_stable(None, &tmp.path().join("own"), Some(&cache), Some(&songs)).unwrap();
    let mut got: Vec<(String, usize)> = lib.sets().iter().map(|s| (s.title.to_string(), s.difficulties.len())).collect();
    got.sort();
    assert_eq!(got, [("Change".into(), 2), ("Fresh".into(), 1), ("Keep".into(), 1)]);
    assert_eq!(refresh_stable_cache(&songs, &cache).unwrap().rescanned, 0);
}

#[test]
fn a_map_in_both_libraries_shows_once_and_lazer_wins() {
    let tmp = tempfile::tempdir().unwrap();
    let (songs, cache, own) = (tmp.path().join("Songs"), tmp.path().join("cache"), tmp.path().join("own"));
    let shared = osu("Both", "Shared", 0, 3000);
    set(&songs, "both", &[("s.osu", shared.clone()), ("o.osu", osu("Both", "StableOnly", 0, 3500))]);
    set(&songs, "dup-only", &[("s.osu", shared.clone())]);
    set(&songs, "other", &[("x.osu", osu("Other", "E", 0, 2000))]);
    refresh_stable_cache(&songs, &cache).unwrap();

    // A lazer index holding the shared map (same md5) with a star rating.
    let md5 = md5_hex(&shared);
    let index = serde_json::json!({
        "schema": 1, "files_root": tmp.path().join("files"), "set_count": 1, "difficulty_count": 1,
        "sets": [{
            "online_id": 77, "title": "Both", "artist": "Art", "creator": "Cre",
            "files": { "a.mp3": "ab".repeat(32) },
            "difficulties": [
                {"difficulty_name":"Shared","md5":md5,"osu_sha256":"ab".repeat(32),"audio_file":"a.mp3","background_file":"","length_ms":1000.0,"bpm":120.0,"star_rating":5.5}
            ]
        }]
    });
    let index_path = tmp.path().join("index.json");
    fs::write(&index_path, index.to_string()).unwrap();
    let lib = Library::open_with_stable(Some(&index_path), &own, Some(&cache), Some(&songs)).unwrap();
    let all = lib.search("");
    let shared_hits: Vec<_> = all.iter().filter(|r| lib.difficulty(**r).unwrap().1.md5 == Some(md5.as_str().into())).collect();
    assert_eq!(shared_hits.len(), 1, "the shared map is listed once");
    let (set, d) = lib.difficulty(*shared_hits[0]).unwrap();
    assert_eq!((set.source, d.star_rating), (Source::Lazer, Some(5.5)), "lazer's entry wins");
    // Stable keeps its own difficulty of that set; the set that was only a duplicate is gone; the other set stays.
    let names: Vec<String> = all.iter().map(|r| lib.difficulty(*r).unwrap().1.name.to_string()).collect();
    assert!(names.contains(&"StableOnly".to_string()) && names.contains(&"E".to_string()));
    assert_eq!(lib.stable_set_count(), 2);
    assert_eq!(all.len(), 3);
}

#[test]
fn edited_in_place_osu_is_reread_even_when_the_folder_time_stays() {
    let tmp = tempfile::tempdir().unwrap();
    let (songs, cache) = (tmp.path().join("Songs"), tmp.path().join("cache"));
    set(&songs, "editme", &[("a.osu", osu("Before", "Easy", 0, 2000))]);
    let s = refresh_stable_cache(&songs, &cache).unwrap();
    assert_eq!((s.rescanned, s.written), (1, true));
    // Edited in place (same file, longer): the folder's modified time does not change on NTFS,
    // but the file's size and modified time do.
    let edited = osu("After A Much Longer Title", "Hard", 0, 9000);
    fs::write(songs.join("editme").join("a.osu"), &edited).unwrap();
    let s = refresh_stable_cache(&songs, &cache).unwrap();
    assert_eq!((s.rescanned, s.written), (1, true), "the edited .osu is read again");
    let lib = Library::open_with_stable(None, &tmp.path().join("own"), Some(&cache), Some(&songs)).unwrap();
    assert_eq!(lib.sets().len(), 1);
    assert_eq!(lib.sets()[0].title, "After A Much Longer Title");
    assert_eq!(lib.sets()[0].difficulties[0].name, "Hard");
    assert_eq!(lib.sets()[0].difficulties[0].length_ms, 8000.0);
    assert_eq!(lib.sets()[0].difficulties[0].md5, Some(md5_hex(&edited).into()));
    assert_eq!(refresh_stable_cache(&songs, &cache).unwrap().rescanned, 0, "unchanged again");
}

#[test]
fn stable_read_file_refuses_windows_invalid_names_that_would_escape_or_alias() {
    let tmp = tempfile::tempdir().unwrap();
    let (songs, cache) = (tmp.path().join("Songs"), tmp.path().join("cache"));
    set(&songs, "setfolder", &[("a.osu", osu("Song", "Easy", 0, 2000))]);
    fs::write(songs.join("outside.txt"), b"secret").unwrap();
    refresh_stable_cache(&songs, &cache).unwrap();
    let lib = Library::open_with_stable(None, &tmp.path().join("own"), Some(&cache), Some(&songs)).unwrap();
    let set = lib.sets()[0].clone();
    let id = lib.search("easy")[0].set;
    // Legitimate reads still work.
    assert_eq!(lib.read_file(id, "a.mp3").unwrap(), b"audio");
    assert_eq!(lib.read_file(id, "BG.jpg").unwrap(), b"pic");
    for bad in [".. /outside.txt", ".. ./outside.txt", ".../outside.txt", "../outside.txt", "bg.jpg.", "BG.JPG ", "CON.txt", "a/NUL", "file:stream"] {
        assert!(lib.read_file(id, bad).is_err(), "{bad:?} must not be read (set title {})", set.title);
    }
}

#[test]
fn progress_counts_and_result() {
    use osu_library::{refresh_stable_cache_with, ScanProgress};
    let tmp = tempfile::tempdir().unwrap();
    let (songs, cache) = (tmp.path().join("Songs"), tmp.path().join("cache"));
    for i in 0..5 {
        set(&songs, &format!("s{i}"), &[("a.osu", osu(&format!("T{i}"), "E", 0, 2000))]);
    }
    let p = ScanProgress::new();
    assert_eq!((p.counts(), p.is_finished()), ((0, 0), false));
    let s = refresh_stable_cache_with(&songs, &cache, &p).unwrap();
    assert_eq!(p.counts(), (5, 5));
    assert!(p.is_finished());
    assert_eq!(p.take_result().unwrap().unwrap(), s);
    assert!(p.take_result().is_none());
    // An up-to-date cache reads nothing: total 0, still finished.
    let p = ScanProgress::new();
    refresh_stable_cache_with(&songs, &cache, &p).unwrap();
    assert_eq!((p.counts(), p.is_finished()), ((0, 0), true));
    // A missing Songs folder ends the run with an error.
    let p = ScanProgress::new();
    assert!(refresh_stable_cache_with(&tmp.path().join("nope"), &cache, &p).is_err());
    assert!(p.is_finished() && p.take_result().unwrap().is_err());
}

#[test]
fn pause_holds_the_scan_and_resume_lets_it_finish() {
    use osu_library::{refresh_stable_cache_with, ScanProgress};
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    let tmp = tempfile::tempdir().unwrap();
    let (songs, cache) = (tmp.path().join("Songs"), tmp.path().join("cache"));
    for i in 0..40 {
        set(&songs, &format!("s{i}"), &[("a.osu", osu(&format!("T{i}"), "E", 0, 2000))]);
    }
    let p = Arc::new(ScanProgress::new());
    p.set_paused(true);
    let h = {
        let (p, songs, cache) = (Arc::clone(&p), songs.clone(), cache.clone());
        std::thread::spawn(move || refresh_stable_cache_with(&songs, &cache, &p).unwrap())
    };
    // Paused before the start: the total is known but nothing is read.
    let t = Instant::now();
    while p.counts().1 == 0 && t.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(p.counts(), (0, 40));
    assert!(!p.is_finished());
    p.set_paused(false);
    let s = h.join().unwrap();
    assert_eq!(p.counts(), (40, 40));
    assert_eq!((s.rescanned, p.is_finished()), (40, true));
}

#[test]
fn stable_difficulty_has_the_settings_of_its_header_through_the_cache() {
    let tmp = tempfile::tempdir().unwrap();
    let (songs, cache) = (tmp.path().join("Songs"), tmp.path().join("cache"));
    let text = osu("Song", "Hard", 0, 3000).replace("[Difficulty]\n", "[Difficulty]\nHPDrainRate:7\nCircleSize:3.5\nOverallDifficulty:9.2\nApproachRate:10\n");
    set(&songs, "1 Art - Song", &[("a.osu", text)]);
    refresh_stable_cache(&songs, &cache).unwrap();
    let lib = Library::open_with_stable(None, &tmp.path().join("own"), Some(&cache), Some(&songs)).unwrap();
    let d = &lib.sets()[0].difficulties[0];
    assert_eq!((d.approach_rate, d.circle_size, d.overall_difficulty, d.drain_rate), (10.0, 3.5, 9.2, 7.0));
}

#[test]
fn unicode_fields_survive_the_stable_cache_and_empty_when_absent() {
    let tmp = tempfile::tempdir().unwrap();
    let (songs, cache) = (tmp.path().join("Songs"), tmp.path().join("cache"));
    let with_unicode = osu("Song", "Easy", 0, 3000).replace("Title:Song\n", "Title:Song\nTitleUnicode:\u{6b4c}Song\n").replace("Artist:Art\n", "Artist:Art\nArtistUnicode:\u{6b4c}\u{624b}\n");
    set(&songs, "with unicode", &[("a.osu", with_unicode)]);
    set(&songs, "without unicode", &[("b.osu", osu("Plain", "Easy", 0, 3000))]);
    refresh_stable_cache(&songs, &cache).unwrap();
    let lib = Library::open_with_stable(None, &tmp.path().join("own"), Some(&cache), Some(&songs)).unwrap();
    let by_title = |t: &str| lib.sets().iter().find(|s| s.title == t).expect("the set");
    let s = by_title("Song");
    assert_eq!((s.title_unicode.as_str(), s.artist_unicode.as_str()), ("\u{6b4c}Song", "\u{6b4c}\u{624b}"), "through the stable cache file");
    assert_eq!(s.artist, "Art", "the romanised artist is unchanged");
    let p = by_title("Plain");
    assert!(p.title_unicode.is_empty() && p.artist_unicode.is_empty(), "no unicode lines: empty");
    assert_eq!(lib.search("\u{6b4c}\u{624b}").len(), 1, "the original artist searches");
    assert_eq!(lib.search("song").len(), 1, "the romanised search still works");
    assert_eq!(lib.search("plain").len(), 1);
}

#[test]
fn a_giant_osu_file_is_skipped_not_read_whole() {
    use std::time::Instant;
    let tmp = tempfile::tempdir().unwrap();
    let (songs, cache) = (tmp.path().join("Songs"), tmp.path().join("cache"));
    set(&songs, "set", &[("a [Easy].osu", osu("Song", "Easy", 0, 2000))]);
    // A sparse 100 MB `x.osu`: reading it whole (and hashing it) is the wedge; skipping it is instant.
    let giant = songs.join("set").join("x.osu");
    let f = fs::File::create(&giant).unwrap();
    f.set_len(100 << 20).unwrap();
    drop(f);
    let t = Instant::now();
    let s = refresh_stable_cache(&songs, &cache).unwrap();
    assert_eq!((s.folders, s.rescanned), (1, 1));
    assert!(t.elapsed() < std::time::Duration::from_secs(30), "the scan took {:?}", t.elapsed());
    let lib = Library::open_with_stable(None, &tmp.path().join("own"), Some(&cache), Some(&songs)).unwrap();
    assert_eq!(lib.sets().len(), 1);
    assert_eq!(lib.sets()[0].difficulties.len(), 1, "only the real difficulty lists; the giant file is skipped");
    assert_eq!(lib.sets()[0].difficulties[0].name, "Easy");
    assert_eq!(refresh_stable_cache(&songs, &cache).unwrap().rescanned, 0, "the giant file's stamp is cached, so it is not rescanned");
}

#[test]
fn nested_sets_and_a_second_install_merge_by_hash() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let (songs, other) = (root.join("Songs"), root.join("Other"));
    let (cache, extra) = (root.join("cache"), root.join("extra"));
    let map = osu("Short", "Extreme", 0, 42000);
    set(&songs, "Pack/Disc/Set", &[("a.osu", map.clone())]);
    set(&other, "Copy", &[("b.osu", map.clone()), ("c.osu", osu("Unique", "Hard", 0, 4000))]);
    #[cfg(unix)]
    std::os::unix::fs::symlink(&songs, songs.join("Pack/cycle")).unwrap();
    refresh_stable_cache(&songs, &cache).unwrap();
    refresh_stable_cache(&other, &extra).unwrap();
    assert!(!refresh_stable_cache(&songs, &cache).unwrap().written);
    let mut lib = Library::open_with_stable(None, &root.join("own"), Some(&cache), Some(&songs)).unwrap();
    assert_eq!(lib.search("hard").len(), 0);
    lib.add_stable_cache(&other, &extra, &cache);
    assert_eq!(lib.search("hard").len(), 1);
    let found = lib.search("extreme");
    assert_eq!(found.len(), 1);
    assert_eq!(lib.read_osu(found[0]).unwrap(), map.as_bytes());
    fs::remove_dir_all(songs.join("Pack/Disc")).unwrap();
    assert_eq!(refresh_stable_cache(&songs, &cache).unwrap().removed, 1);
}

/// Each kind of change is seen on its own, also when the scan is paused in its folder list, and the cache file ends as a scan of
/// everything writes it.
#[test]
fn every_kind_of_change_is_reread_after_a_pause() {
    use osu_library::{refresh_stable_cache_with, ScanProgress};
    use std::time::{Duration, SystemTime};
    let tmp = tempfile::tempdir().unwrap();
    let (songs, cache) = (tmp.path().join("Songs"), tmp.path().join("cache"));
    let stamp = |p: &Path, t: SystemTime| {
        let mut o = fs::OpenOptions::new();
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::custom_flags(&mut o, 0x0200_0000); // FILE_FLAG_BACKUP_SEMANTICS: opens a folder
        if cfg!(windows) { o.write(true) } else { o.read(true) };
        o.open(p).unwrap().set_modified(t).unwrap();
    };
    let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_500_000_000);
    let names = ["added", "removed", "renamed", "resized", "saved", "folder", "pack/nested", "same", "gone"];
    for n in names {
        set(&songs, n, &[("a.osu", osu(n, "A", 0, 2000)), ("b.osu", osu(n, "B", 0, 3000))]);
    }
    let settle = |n: &str| {
        let d = songs.join(n);
        for f in ["a.osu", "b.osu", "c.osu"].map(|f| d.join(f)).iter().filter(|f| f.exists()) { stamp(f, old) }
        stamp(&d, old);
    };
    names.iter().for_each(|n| settle(n));
    assert_eq!(refresh_stable_cache(&songs, &cache).unwrap().rescanned, 10, "nine sets and the pack folder");
    assert_eq!(refresh_stable_cache(&songs, &cache).unwrap().rescanned, 0);

    // The folder times are put back, so only the files tell (but for "folder", where only its own time does).
    let file = |n: &str, f: &str| songs.join(n).join(f);
    fs::write(file("added", "c.osu"), osu("added", "C", 0, 4000)).unwrap();
    fs::remove_file(file("removed", "b.osu")).unwrap();
    fs::rename(file("renamed", "b.osu"), file("renamed", "c.osu")).unwrap();
    fs::write(file("resized", "b.osu"), osu("resized", "Longer", 0, 3000)).unwrap();
    fs::write(file("pack/nested", "b.osu"), osu("pack/nested", "Longer", 0, 3000)).unwrap();
    ["added", "removed", "renamed", "resized", "pack/nested"].iter().for_each(|n| settle(n));
    stamp(&file("saved", "b.osu"), old + Duration::from_secs(1));
    stamp(&songs.join("folder"), old + Duration::from_secs(1));
    fs::remove_dir_all(songs.join("gone")).unwrap();
    fs::remove_dir_all(songs.join("same")).unwrap();
    set(&songs, "same", &[("a.osu", osu("same", "A", 0, 2000)), ("b.osu", osu("same", "B", 0, 3000))]);
    settle("same");
    stamp(&songs.join("pack"), old);
    refresh_stable_cache(&songs, &tmp.path().join("fresh")).unwrap();

    let p = ScanProgress::new();
    p.set_paused(true);
    let s = std::thread::scope(|t| {
        let run = t.spawn(|| refresh_stable_cache_with(&songs, &cache, &p).unwrap());
        while p.counts().1 == 0 { std::thread::sleep(Duration::from_millis(2)) }
        assert!(!p.is_finished());
        p.set_paused(false);
        run.join().unwrap()
    });
    // added, removed, renamed, resized, saved, folder, nested; and the pack folder's own time was set here
    assert_eq!((s.rescanned, s.removed, s.written), (8, 1, true));
    let bytes = |c: &str| fs::read(osu_library::stable_cache_file(&tmp.path().join(c))).unwrap();
    assert!(bytes("cache") == bytes("fresh"), "the refreshed cache is the one a cold scan writes");
    assert_eq!(refresh_stable_cache(&songs, &cache).unwrap().rescanned, 0);
}
