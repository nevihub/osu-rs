//! Extracts from a real lazer install into a temp folder and compares every file byte for byte with the folders
//! `.assets/lazer` and `.assets/lazer-classic` of a development checkout (extracted earlier from the
//! `ppy.osu.Game.Resources` NuGet package). Skipped (with a note) when there is no install or no `.assets`.
//!
//! The install is found as the game finds it: `OSU_RS_LAZER_DIR`, `%LOCALAPPDATA%\osulazer\current`, `app-*`.
//! Run: `OSU_RS_LAZER_DIR=<folder with osu.Game.Resources.dll> cargo test -p osu-skin --release --test lazer_resources_real -- --nocapture`

use osu_skin::lazer_resources as lr;
use std::path::PathBuf;

/// Files `.assets/lazer` holds that the extraction does not write: classic cursor pictures an old extraction
/// (filter `Cursor`) put there under the name `Skins.Legacy.<file>`. They are in `lazer-classic` and nothing reads
/// them from `lazer`.
const OLD_DEV_LEFTOVERS: [&str; 4] = ["Skins.Legacy.cursor-smoke@2x.png", "Skins.Legacy.cursor@2x.png", "Skins.Legacy.cursormiddle@2x.png", "Skins.Legacy.cursortrail@2x.png"];

#[test]
fn extraction_matches_the_dev_assets_byte_for_byte() {
    let Ok(install) = lr::find_lazer_install() else {
        eprintln!("skipped: no lazer install (set OSU_RS_LAZER_DIR)");
        return;
    };
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.assets");
    if !assets.join("lazer").is_dir() || !assets.join("lazer-classic").is_dir() {
        eprintln!("skipped: no .assets/lazer and .assets/lazer-classic");
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("lazer-resources");
    let t = std::time::Instant::now();
    let ex = lr::ensure_extracted(&install, &root).unwrap();
    let took = t.elapsed();
    let rep = ex.report.expect("a fresh folder is extracted");
    eprintln!("install {} extracted {} + {} classic files, {:.1} MB, in {:?}", install.dir.display(), rep.lazer_files, rep.classic_files, rep.bytes as f64 / 1e6, took);

    let main = lr::compare_dirs(&ex.lazer_dir, &assets.join("lazer")).unwrap();
    eprintln!("lazer:         matched {} missing {} extra {} differing {}", main.matched, main.missing.len(), main.extra.len(), main.differing.len());
    let classic = lr::compare_dirs(&ex.classic_dir, &assets.join("lazer-classic")).unwrap();
    eprintln!("lazer-classic: matched {} missing {} extra {} differing {}", classic.matched, classic.missing.len(), classic.extra.len(), classic.differing.len());

    assert!(main.differing.is_empty(), "differing: {:?}", main.differing);
    let unexplained: Vec<_> = main.missing.iter().filter(|n| !OLD_DEV_LEFTOVERS.contains(&n.as_str())).collect();
    assert!(unexplained.is_empty(), "missing from the extraction: {unexplained:?}");
    assert!(main.matched >= 417, "only {} files matched", main.matched);
    assert!(classic.missing.is_empty() && classic.extra.is_empty() && classic.differing.is_empty(), "{classic:?}");
    assert_eq!(classic.matched, 299);
    // The leftovers are the classic skin's own files.
    for n in OLD_DEV_LEFTOVERS {
        let classic_name = n.strip_prefix("Skins.Legacy.").unwrap();
        assert_eq!(std::fs::read(assets.join("lazer").join(n)).unwrap(), std::fs::read(ex.classic_dir.join(classic_name)).unwrap(), "{n}");
    }
}
