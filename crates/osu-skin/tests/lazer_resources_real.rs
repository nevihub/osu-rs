//! Extracts from a real lazer install into a temp folder and compares every file byte for byte with the folders
//! `.assets/lazer` and `.assets/lazer-classic` of a development checkout (extracted earlier from the
//! `ppy.osu.Game.Resources` NuGet package). Opt in (`#[ignore]`): it fails when run without an install or without `.assets`.
//!
//! Uses the game's normal install discovery, including macOS Applications folders.
//! Run: `cargo test -p osu-skin --release --test lazer_resources_real -- --ignored --nocapture`

use osu_skin::lazer_resources as lr;

/// Files `.assets/lazer` holds that the extraction does not write: classic cursor pictures an old extraction
/// (filter `Cursor`) put there under the name `Skins.Legacy.<file>`. They are in `lazer-classic` and nothing reads
/// them from `lazer`.
const OLD_DEV_LEFTOVERS: [&str; 4] = ["Skins.Legacy.cursor-smoke@2x.png", "Skins.Legacy.cursor@2x.png", "Skins.Legacy.cursormiddle@2x.png", "Skins.Legacy.cursortrail@2x.png"];

// Opt in: `cargo test -p osu-skin --test lazer_resources_real -- --ignored` (it reports as ignored in a normal run, never as passed).
#[test]
#[ignore = "needs a lazer install (OSU_RS_LAZER_DIR) and .assets/lazer; run with --ignored"]
fn extraction_matches_the_dev_assets_byte_for_byte() {
    let install = lr::find_lazer_install().expect("no lazer install (set OSU_RS_LAZER_DIR)");
    let assets = manifest_dir().join("../../.assets");
    assert!(assets.join("lazer").is_dir() && assets.join("lazer-classic").is_dir(), "no .assets/lazer and .assets/lazer-classic");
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
    // The development snapshot also includes a flag (excluded along with all national flags)
    // and three icons absent in some releases. A missing icon which *is* in this DLL is a failure.
    let resources = lr::list_resources(&mut std::fs::File::open(install.game_dll()).unwrap()).unwrap();
    let unexplained: Vec<_> = main.missing.iter().filter(|n| match n.as_str() {
        "Textures.Flags.__.png" => lr::game_destination(&format!("{}{n}", lr::GAME_PREFIX)).is_some(),
        "Textures.Icons.Mods.mod-rotten-fruits.png" | "Textures.Icons.multi.png" | "Textures.Icons.solo.png" =>
            resources.iter().any(|r| r.name.strip_prefix(lr::GAME_PREFIX) == Some(n.as_str())),
        _ => !OLD_DEV_LEFTOVERS.contains(&n.as_str()),
    }).collect();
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

fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}
