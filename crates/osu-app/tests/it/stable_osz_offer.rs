use osu_app::stable_osz::*;
use osu_library::Library;
use std::io::Write;
use std::path::Path;

fn osu_text() -> Vec<u8> {
    b"osu file format v14\n\n[General]\nAudioFilename: Song.MP3\nMode: 0\n\n[Metadata]\nTitle:Offered\nArtist:Some Artist\nCreator:Mapper\nVersion:Easy\nBeatmapSetID:777\n\n[TimingPoints]\n0,500,4,2,0,60,1,0\n\n[HitObjects]\n256,192,1000,1,0\n".to_vec()
}

fn zip_file(path: &Path, entries: &[(&str, Vec<u8>)]) {
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let opts = zip::write::SimpleFileOptions::default();
    for (n, d) in entries {
        z.start_file(*n, opts).unwrap();
        z.write_all(d).unwrap();
    }
    z.finish().unwrap();
}

/// Through the same helper the start-up path uses (`offer_new`), with the real library
/// import as the importer: a file whose import fails (a locked or broken `.osz`) is not
/// recorded, so it is offered again next start; a file that imports is recorded at once.
#[test]
fn only_a_successful_import_is_recorded_in_the_ledger() {
    let tmp = tempfile::tempdir().unwrap();
    let stable_songs = tmp.path().join("StableSongs");
    let own_songs = tmp.path().join("OwnSongs");
    std::fs::create_dir_all(&stable_songs).unwrap();
    // Sorts first, so it is imported (and recorded) before the broken one is reached.
    zip_file(&stable_songs.join("1 Good.osz"), &[("a.osu", osu_text())]);
    std::fs::write(stable_songs.join("2 Broken.osz"), b"not a zip").unwrap();
    let ledger = tmp.path().join("cfg").join("stable-osz-seen.txt");

    let mut lib = Library::open_with_stable(None, &own_songs, None, None).unwrap();
    let imported = offer_new_with(&stable_songs, &ledger, |p| lib.import_osz(p).map(|_| ()).map_err(|e| e.to_string()));
    assert_eq!(imported, 1, "only the good .osz imported");

    // The good set really is in our own songs folder now.
    let reopened = Library::open_with_stable(None, &own_songs, None, None).unwrap();
    assert_eq!(reopened.sets().len(), 1);
    assert_eq!(reopened.sets()[0].title, "Offered");

    // The broken file was not recorded: it is still pending for the next start.
    let still = pending(&stable_songs, &ledger);
    let names: Vec<_> = still.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
    assert_eq!(names, ["2 Broken.osz"]);
    let ledger_text = std::fs::read_to_string(&ledger).unwrap();
    assert!(ledger_text.contains("1 good.osz"), "{ledger_text}");
    assert!(!ledger_text.to_lowercase().contains("broken"), "{ledger_text}");

    // Once the file is fixed, the next offer imports and records it.
    zip_file(&stable_songs.join("2 Broken.osz"), &[("b.osu", osu_text())]);
    let mut lib = Library::open_with_stable(None, &own_songs, None, None).unwrap();
    let imported = offer_new_with(&stable_songs, &ledger, |p| lib.import_osz(p).map(|_| ()).map_err(|e| e.to_string()));
    assert_eq!(imported, 1);
    assert!(pending(&stable_songs, &ledger).is_empty());
}
