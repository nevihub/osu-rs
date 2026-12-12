//! The NuGet path against the real `ppy.osu.Game.Resources` and `ppy.osu.Framework` packages, without a network:
//! the "download" copies the `.nupkg` files from the project's NuGet cache (`.tools/dotnet-home/.nuget/packages`, put
//! there by the oracle's restore). Their real SHA-256 is checked on the way. The extraction from the packages must be
//! the extraction from the dlls inside them, file for file and byte for byte: that is what an install gives.
include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/test-support/skip.rs"));

use osu_skin::lazer_resources as lr;
use osu_skin::nuget::{self, Downloader, Package};
use std::io::Write;
use std::path::PathBuf;

fn package_file(p: &Package) -> PathBuf {
    let id = p.id.to_ascii_lowercase();
    let home = std::env::var_os("OSU_RS_NUGET_CACHE")
        .map_or_else(|| manifest_dir().join("../../.tools/dotnet-home/.nuget/packages"), PathBuf::from);
    home.join(&id).join(p.version).join(format!("{id}.{}.nupkg", p.version))
}

/// Serves each package URL from the local file.
struct FromDisk;

impl Downloader for FromDisk {
    fn download(&self, url: &str, out: &mut dyn Write, progress: &mut dyn FnMut(u64, Option<u64>)) -> Result<(), String> {
        let p = nuget::PACKAGES.iter().find(|p| p.url(nuget::NUGET_BASE) == url).ok_or_else(|| format!("unexpected url {url}"))?;
        let data = std::fs::read(package_file(p)).map_err(|e| e.to_string())?;
        let mut done = 0u64;
        for c in data.chunks(1 << 20) {
            out.write_all(c).map_err(|e| e.to_string())?;
            done += c.len() as u64;
            progress(done, Some(data.len() as u64));
        }
        Ok(())
    }
}

#[test]
#[cfg_attr(not(windows), ignore = "needs the ppy.osu.Game.Resources and ppy.osu.Framework packages in the local NuGet cache (.tools/dotnet-home), which only exists on the Windows PC; without it the test's skipped! guard fails")]
fn extraction_from_the_packages_equals_extraction_from_their_dlls() {
    for p in nuget::PACKAGES {
        if !package_file(&p).is_file() {
            skipped!("no {} {} in the NuGet cache ({})", p.id, p.version, package_file(&p).display());
            return;
        }
    }
    // The packages' own files are the pinned ones.
    for p in nuget::PACKAGES {
        assert_eq!(nuget::sha256_file(&package_file(&p)).unwrap(), p.sha256, "{}", p.id);
    }
    let tmp = tempfile::tempdir().unwrap();

    // Path A: the dlls as an install has them, in one folder.
    let install = tmp.path().join("install");
    std::fs::create_dir_all(&install).unwrap();
    let game_dll = package_file(&nuget::GAME_PACKAGE).parent().unwrap().join("lib/net8.0").join(lr::GAME_DLL);
    let fw_dll = package_file(&nuget::FRAMEWORK_PACKAGE).parent().unwrap().join("lib/net10.0").join(lr::FRAMEWORK_DLL);
    if !game_dll.is_file() || !fw_dll.is_file() {
        skipped!("the NuGet cache has no unpacked dlls ({}, {})", game_dll.display(), fw_dll.display());
        return;
    }
    std::fs::copy(&game_dll, install.join(lr::GAME_DLL)).unwrap();
    std::fs::copy(&fw_dll, install.join(lr::FRAMEWORK_DLL)).unwrap();
    let a = lr::ensure_extracted(&lr::LazerInstall { dir: install }, &tmp.path().join("from-dlls")).unwrap();

    // Path B: the packages, through the downloader.
    let mut stages = std::collections::BTreeSet::new();
    let b = nuget::ensure_from_nuget(&tmp.path().join("from-nupkg"), nuget::NUGET_BASE, &nuget::PACKAGES, &FromDisk, &mut |p| {
        stages.insert(p.stage.label());
    })
    .unwrap();
    assert_eq!(stages.len(), 4, "{stages:?}");

    let (ra, rb) = (a.report.unwrap(), b.report.unwrap());
    assert_eq!((ra.lazer_files, ra.classic_files, ra.bytes), (rb.lazer_files, rb.classic_files, rb.bytes));
    for (name, got, want) in [("lazer", &b.lazer_dir, &a.lazer_dir), ("lazer-classic", &b.classic_dir, &a.classic_dir)] {
        let c = lr::compare_dirs(got, want).unwrap();
        eprintln!("{name}: matched {} missing {} extra {} differing {}", c.matched, c.missing.len(), c.extra.len(), c.differing.len());
        assert!(c.missing.is_empty() && c.extra.is_empty() && c.differing.is_empty(), "{name}: {c:?}");
        assert!(c.matched >= 299, "{name}: only {} files", c.matched);
    }
    assert!(b.lazer_dir.join("Fonts.Torus.Torus-Regular.bin").is_file());
    assert!(b.lazer_dir.join("osu.Framework.Resources.Fonts.FontAwesome5.FontAwesome-Solid.fnt").is_file());
}

/// A package whose bytes are not the pinned ones is refused before anything is used.
#[test]
fn a_package_with_another_hash_is_refused() {
    struct Wrong;
    impl Downloader for Wrong {
        fn download(&self, _: &str, out: &mut dyn Write, _: &mut dyn FnMut(u64, Option<u64>)) -> Result<(), String> {
            out.write_all(b"PK not the package").map_err(|e| e.to_string())
        }
    }
    let tmp = tempfile::tempdir().unwrap();
    let err = nuget::ensure_from_nuget(&tmp.path().join("r"), nuget::NUGET_BASE, &nuget::PACKAGES, &Wrong, &mut |_| {}).unwrap_err();
    assert!(matches!(err, nuget::NugetError::Hash { .. }), "{err}");
}

fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}
