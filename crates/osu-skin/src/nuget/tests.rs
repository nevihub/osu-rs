use super::*;
use crate::lazer_resources::tests::fake_assembly;
use std::cell::{Cell, RefCell};

/// A `.nupkg`: a zip with `entry` holding `data`, and a file that must be ignored.
fn nupkg(entry: &str, data: &[u8]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    z.start_file("lib/net8.0/osu.Game.Resources.xml", opts).unwrap();
    z.write_all(b"<doc/>").unwrap();
    z.start_file(entry, opts).unwrap();
    z.write_all(data).unwrap();
    z.finish().unwrap().into_inner()
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

fn sha_of(bytes: &[u8]) -> &'static str {
    let mut h = Sha256::new();
    h.update(bytes);
    leak(hex(&h.finalize()))
}

/// Two synthetic packages with the real shape (entry paths, dll names) and the right hash of their bytes.
fn fake_packages() -> (Vec<Package>, Vec<(String, Vec<u8>)>) {
    let game = fake_assembly(&[
        ("osu.Game.Resources.Textures.Menu.logo.png", b"LOGO"),
        ("osu.Game.Resources.Fonts.Torus.Torus-Regular.fnt", b"BMF\x03...."),
        ("osu.Game.Resources.Skins.Legacy.hitcircle.png", b"CIRCLE"),
        ("osu.Game.Resources.Beatmaps.skipped.osz", b"NOPE"),
    ]);
    let fw = fake_assembly(&[("osu.Framework.Resources.Shaders.sh_Blur.fs", b"void main(){}"), ("osu.Framework.Resources.Localisation.x.resources", b"x")]);
    let mut pkgs = Vec::new();
    let mut files = Vec::new();
    for (p, dll) in [(GAME_PACKAGE, game), (FRAMEWORK_PACKAGE, fw)] {
        let bytes = nupkg(p.entry, &dll);
        pkgs.push(Package { sha256: sha_of(&bytes), ..p });
        files.push((pkgs.last().unwrap().url(BASE), bytes));
    }
    (pkgs, files)
}

struct Fake {
    files: Vec<(String, Vec<u8>)>,
    calls: RefCell<Vec<String>>,
    fail: Cell<bool>,
    /// Flip one byte of every body.
    corrupt: Cell<bool>,
}

impl Fake {
    fn new(files: Vec<(String, Vec<u8>)>) -> Self {
        Fake { files, calls: RefCell::default(), fail: Cell::new(false), corrupt: Cell::new(false) }
    }
}

impl Downloader for Fake {
    fn download(&self, url: &str, out: &mut dyn Write, progress: &mut dyn FnMut(u64, Option<u64>)) -> Result<(), String> {
        self.calls.borrow_mut().push(url.to_string());
        if self.fail.get() {
            return Err("no route to host".into());
        }
        let (_, body) = self.files.iter().find(|(u, _)| u == url).ok_or_else(|| format!("404 {url}"))?;
        let mut body = body.clone();
        if self.corrupt.get() {
            let mid = body.len() / 2;
            body[mid] ^= 0xFF;
        }
        let mut done = 0u64;
        for chunk in body.chunks(50) {
            out.write_all(chunk).map_err(|e| e.to_string())?;
            done += chunk.len() as u64;
            progress(done, Some(body.len() as u64));
        }
        Ok(())
    }
}

const BASE: &str = "https://nuget.test/flat";

#[test]
fn the_url_is_the_flat_container_one_in_lower_case() {
    assert_eq!(GAME_PACKAGE.url(NUGET_BASE), "https://api.nuget.org/v3-flatcontainer/ppy.osu.game.resources/2026.1126.0/ppy.osu.game.resources.2026.1126.0.nupkg");
    assert_eq!(FRAMEWORK_PACKAGE.url("https://x/"), "https://x/ppy.osu.framework/2026.1124.0/ppy.osu.framework.2026.1124.0.nupkg");
    assert_eq!(GAME_PACKAGE.sha256.len(), 64);
    assert_eq!(FRAMEWORK_PACKAGE.sha256.len(), 64);
}

#[test]
fn packages_are_downloaded_checked_and_extracted_like_an_install() {
    let (pkgs, files) = fake_packages();
    let dl = Fake::new(files);
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("lazer-resources");
    let mut seen = Vec::new();
    let ex = ensure_from_nuget(&root, BASE, &pkgs, &dl, &mut |p| seen.push(*p)).unwrap();
    assert_eq!(dl.calls.borrow().len(), 2);
    let rep = ex.report.expect("a fresh folder is extracted");
    assert_eq!((rep.lazer_files, rep.classic_files), (3, 1));
    assert_eq!(std::fs::read(ex.lazer_dir.join("Textures.Menu.logo.png")).unwrap(), b"LOGO");
    // The binary BMFont is `.bin`, as for an install.
    assert_eq!(std::fs::read(ex.lazer_dir.join("Fonts.Torus.Torus-Regular.bin")).unwrap(), b"BMF\x03....");
    assert_eq!(std::fs::read(ex.lazer_dir.join("osu.Framework.Resources.Shaders.sh_Blur.fs")).unwrap(), b"void main(){}");
    assert_eq!(std::fs::read(ex.classic_dir.join("hitcircle.png")).unwrap(), b"CIRCLE");
    assert!(!ex.lazer_dir.join("Beatmaps.skipped.osz").exists());
    assert!(cache_is_from_nuget(&root) && cache_is_current(&root, &pkgs));
    // No package or scratch file is left behind.
    let left: Vec<_> = std::fs::read_dir(tmp.path()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(left, ["lazer-resources"]);
    // Progress: both packages, every stage, and a download that ends at its total.
    assert!(seen.iter().any(|p| p.stage == Stage::Downloading && p.index == 1));
    assert!(seen.iter().any(|p| p.stage == Stage::Verifying) && seen.iter().any(|p| p.stage == Stage::Unpacking) && seen.last().unwrap().stage == Stage::Extracting);
    let last_dl = seen.iter().rfind(|p| p.stage == Stage::Downloading && p.index == 0).unwrap();
    assert_eq!(Some(last_dl.done), last_dl.total);
}

#[test]
fn a_current_cache_downloads_nothing() {
    let (pkgs, files) = fake_packages();
    let dl = Fake::new(files);
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("lazer-resources");
    ensure_from_nuget(&root, BASE, &pkgs, &dl, &mut |_| {}).unwrap();
    dl.calls.borrow_mut().clear();
    let again = ensure_from_nuget(&root, BASE, &pkgs, &dl, &mut |_| {}).unwrap();
    assert!(again.report.is_none());
    assert!(dl.calls.borrow().is_empty());
}

#[test]
fn a_changed_byte_is_refused_and_leaves_no_cache() {
    let (pkgs, files) = fake_packages();
    let dl = Fake::new(files);
    dl.corrupt.set(true);
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("lazer-resources");
    let err = ensure_from_nuget(&root, BASE, &pkgs, &dl, &mut |_| {}).unwrap_err();
    assert!(matches!(err, NugetError::Hash { .. }), "{err}");
    assert!(err.to_string().contains(GAME_PACKAGE.id) && err.to_string().contains(pkgs[0].sha256));
    assert!(!root.join("stamp.txt").exists() && !root.join("lazer").exists());
    assert!(std::fs::read_dir(tmp.path()).unwrap().next().is_none(), "scratch files are removed");
}

#[test]
fn offline_says_so_keeps_the_old_cache_and_a_retry_works() {
    let (pkgs, files) = fake_packages();
    let dl = Fake::new(files);
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("lazer-resources");
    // An earlier, different cache (say from an older lazer): it must survive a failed download.
    std::fs::create_dir_all(root.join("lazer")).unwrap();
    std::fs::write(root.join("lazer").join("old.png"), b"OLD").unwrap();
    std::fs::write(root.join("stamp.txt"), "old\n").unwrap();
    dl.fail.set(true);
    let err = ensure_from_nuget(&root, BASE, &pkgs, &dl, &mut |_| {}).unwrap_err();
    assert!(matches!(err, NugetError::Download { .. }), "{err}");
    assert!(err.to_string().contains("no route to host") && err.advice().contains("internet"));
    assert_eq!(std::fs::read(root.join("lazer").join("old.png")).unwrap(), b"OLD");
    assert_eq!(std::fs::read_to_string(root.join("stamp.txt")).unwrap(), "old\n");
    dl.fail.set(false);
    ensure_from_nuget(&root, BASE, &pkgs, &dl, &mut |_| {}).unwrap();
    assert!(!root.join("lazer").join("old.png").exists());
    assert!(cache_is_current(&root, &pkgs));
}

#[test]
fn a_zip_without_the_dll_is_a_package_error() {
    let (mut pkgs, mut files) = fake_packages();
    let wrong = nupkg("lib/net8.0/other.dll", b"x");
    pkgs[0].sha256 = sha_of(&wrong);
    files[0] = (pkgs[0].url(BASE), wrong);
    let tmp = tempfile::tempdir().unwrap();
    let err = ensure_from_nuget(&tmp.path().join("r"), BASE, &pkgs, &Fake::new(files), &mut |_| {}).unwrap_err();
    assert!(matches!(err, NugetError::Package { .. }), "{err}");
}
