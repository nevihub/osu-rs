use super::*;
use std::io::Cursor;

fn put32(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn put16(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn pad4(v: &mut Vec<u8>) {
    while !v.len().is_multiple_of(4) {
        v.push(0);
    }
}

/// A tiny .NET assembly: one section holding the CLI header, the resources and metadata with a TypeDef table
/// (so the reader must skip it) followed by the ManifestResource table.
pub(crate) fn fake_assembly(resources: &[(&str, &[u8])]) -> Vec<u8> {
    // Resources section: u32 length + data each, 4-byte aligned.
    let mut res = Vec::new();
    let mut offsets = Vec::new();
    for (_, d) in resources {
        offsets.push(res.len() as u32);
        put32(&mut res, d.len() as u32);
        res.extend_from_slice(d);
        pad4(&mut res);
    }
    // #Strings heap.
    let mut strings = vec![0u8];
    let mut name_idx = Vec::new();
    for (n, _) in resources {
        name_idx.push(strings.len() as u16);
        strings.extend_from_slice(n.as_bytes());
        strings.push(0);
    }
    pad4(&mut strings);
    // #~ stream: TypeDef (3 rows of 14 bytes) and ManifestResource.
    let mut t = Vec::new();
    put32(&mut t, 0);
    t.extend_from_slice(&[2, 0, 0, 1]);
    t.extend_from_slice(&((1u64 << 2) | (1u64 << 0x28)).to_le_bytes());
    t.extend_from_slice(&0u64.to_le_bytes());
    put32(&mut t, 3);
    put32(&mut t, resources.len() as u32);
    t.extend_from_slice(&[0xAA; 3 * 14]);
    for (i, off) in offsets.iter().enumerate() {
        put32(&mut t, *off);
        put32(&mut t, 1);
        put16(&mut t, name_idx[i]);
        put16(&mut t, 0);
    }
    pad4(&mut t);
    // Metadata root.
    let mut meta = Vec::new();
    put32(&mut meta, 0x424A_5342);
    put16(&mut meta, 1);
    put16(&mut meta, 1);
    put32(&mut meta, 0);
    put32(&mut meta, 12);
    meta.extend_from_slice(b"v4.0.30319\0\0");
    put16(&mut meta, 0);
    put16(&mut meta, 2);
    let hdr_len = 2 * 8 + 4 + 12; // two stream headers: "#~\0\0" and "#Strings\0\0\0\0"
    let (t_off, s_off) = ((meta.len() + hdr_len) as u32, (meta.len() + hdr_len + t.len()) as u32);
    put32(&mut meta, t_off);
    put32(&mut meta, t.len() as u32);
    meta.extend_from_slice(b"#~\0\0");
    put32(&mut meta, s_off);
    put32(&mut meta, strings.len() as u32);
    meta.extend_from_slice(b"#Strings\0\0\0\0");
    assert_eq!(meta.len() as u32, t_off);
    meta.extend_from_slice(&t);
    meta.extend_from_slice(&strings);
    // Section: CLI header at +0, resources at +0x100, metadata after them.
    let res_rva = 0x2000 + 0x100;
    let meta_rva = res_rva + res.len() as u32;
    let mut sect = vec![0u8; 0x100];
    sect[0..4].copy_from_slice(&72u32.to_le_bytes());
    sect[8..12].copy_from_slice(&meta_rva.to_le_bytes());
    sect[12..16].copy_from_slice(&(meta.len() as u32).to_le_bytes());
    sect[24..28].copy_from_slice(&res_rva.to_le_bytes());
    sect[28..32].copy_from_slice(&(res.len() as u32).to_le_bytes());
    sect.extend_from_slice(&res);
    sect.extend_from_slice(&meta);
    // Headers.
    let mut f = vec![0u8; 0x40];
    f[0..2].copy_from_slice(b"MZ");
    f[0x3C..0x40].copy_from_slice(&0x40u32.to_le_bytes());
    f.extend_from_slice(b"PE\0\0");
    put16(&mut f, 0x14C);
    put16(&mut f, 1); // sections
    f.extend_from_slice(&[0; 12]);
    put16(&mut f, 224); // optional header size
    put16(&mut f, 0x2102);
    let mut opt = vec![0u8; 224];
    opt[0..2].copy_from_slice(&0x10Bu16.to_le_bytes());
    opt[96 + 14 * 8..96 + 14 * 8 + 4].copy_from_slice(&0x2000u32.to_le_bytes());
    opt[96 + 14 * 8 + 4..96 + 14 * 8 + 8].copy_from_slice(&72u32.to_le_bytes());
    f.extend_from_slice(&opt);
    let mut sh = vec![0u8; 40];
    sh[0..6].copy_from_slice(b".text\0");
    sh[8..12].copy_from_slice(&(sect.len() as u32).to_le_bytes());
    sh[12..16].copy_from_slice(&0x2000u32.to_le_bytes());
    sh[16..20].copy_from_slice(&(sect.len() as u32).to_le_bytes());
    sh[20..24].copy_from_slice(&0x400u32.to_le_bytes());
    f.extend_from_slice(&sh);
    f.resize(0x400, 0);
    f.extend_from_slice(&sect);
    f
}

fn sample() -> Vec<u8> {
    fake_assembly(&[
        ("osu.Game.Resources.Textures.Menu.logo.png", b"PNGDATA"),
        ("osu.Game.Resources.Fonts.Torus_Alternate.Torus-Alternate-Bold.fnt", b"BMF\x03rest"),
        ("osu.Game.Resources.Fonts.Torus.Torus-Bold.bin", b"BMF\x03bold"),
        ("osu.Game.Resources.Skins.Legacy.cursor@2x.png", b"CURSOR"),
        ("osu.Game.Resources.Samples.Multiplayer.ping.wav", b"WAV"),
        ("osu.Game.Resources.Localisation.Foo.resources", b"RES"),
        ("osu.Game.Resources.Textures.Empty.png", b""),
    ])
}

#[test]
fn lists_and_reads_resources() {
    let bytes = sample();
    let mut c = Cursor::new(&bytes);
    let list = list_resources(&mut c).unwrap();
    assert_eq!(list.len(), 7);
    assert_eq!(list[0].name, "osu.Game.Resources.Textures.Menu.logo.png");
    assert_eq!(read_resource(&mut c, &list[0]).unwrap(), b"PNGDATA");
    assert_eq!(read_resource(&mut c, &list[3]).unwrap(), b"CURSOR");
    assert_eq!(read_resource(&mut c, &list[6]).unwrap(), b"");
}

#[test]
fn rejects_files_that_are_not_assemblies() {
    assert!(matches!(list_resources(&mut Cursor::new(vec![0u8; 2000])), Err(ResourceError::Format(_))));
    let mut bytes = sample();
    bytes.truncate(0x300);
    assert!(list_resources(&mut Cursor::new(bytes)).is_err());
    // A PE file with no CLI header.
    let mut native = sample();
    let at = 0x58 + 96 + 14 * 8;
    native[at..at + 4].copy_from_slice(&0u32.to_le_bytes());
    assert!(matches!(list_resources(&mut Cursor::new(native)), Err(ResourceError::Format(m)) if m.contains("native")));
}

#[test]
fn destinations() {
    assert_eq!(game_destination("osu.Game.Resources.Textures.Menu.logo.png"), Some((Dest::Lazer, "Textures.Menu.logo.png".into())));
    assert_eq!(game_destination("osu.Game.Resources.Skins.Legacy.cursor@2x.png"), Some((Dest::Classic, "cursor@2x.png".into())));
    assert_eq!(game_destination("osu.Game.Resources.Samples.Multiplayer.ping.wav"), None);
    assert_eq!(game_destination("osu.Game.Resources.Textures.Flags.__.png"), Some((Dest::Lazer, "Textures.Flags.__.png".into())));
    assert_eq!(game_destination("osu.Game.Resources.Textures.Flags.de.png"), None);
    assert_eq!(game_destination("osu.Game.Resources.Localisation.Foo.resources"), None);
    assert_eq!(game_destination("something.else"), None);
    assert_eq!(framework_destination("osu.Framework.Resources.Shaders.sh_Blur.fs"), Some((Dest::Lazer, "osu.Framework.Resources.Shaders.sh_Blur.fs".into())));
    assert_eq!(framework_destination("osu.Framework.Resources.Textures.Checkerboard.png"), None);
}

fn install_with(dir: &Path, game: &[u8]) -> LazerInstall {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join(GAME_DLL), game).unwrap();
    LazerInstall { dir: dir.to_path_buf() }
}

#[test]
fn extracts_once_per_lazer_build() {
    let tmp = tempfile::tempdir().unwrap();
    let install = install_with(&tmp.path().join("lazer-app"), &sample());
    let root = tmp.path().join("cache/lazer-resources");
    let first = ensure_extracted(&install, &root).unwrap();
    let rep = first.report.expect("first call extracts");
    assert_eq!((rep.lazer_files, rep.classic_files), (4, 1));
    assert_eq!(std::fs::read(first.lazer_dir.join("Textures.Menu.logo.png")).unwrap(), b"PNGDATA");
    // A binary BMFont stored as .fnt is written as .bin; one already .bin stays.
    assert_eq!(std::fs::read(first.lazer_dir.join("Fonts.Torus_Alternate.Torus-Alternate-Bold.bin")).unwrap(), b"BMF\x03rest");
    assert!(!first.lazer_dir.join("Fonts.Torus_Alternate.Torus-Alternate-Bold.fnt").exists());
    assert_eq!(std::fs::read(first.lazer_dir.join("Fonts.Torus.Torus-Bold.bin")).unwrap(), b"BMF\x03bold");
    assert_eq!(std::fs::read(first.classic_dir.join("cursor@2x.png")).unwrap(), b"CURSOR");
    assert!(!first.lazer_dir.join("Samples.Multiplayer.ping.wav").exists());
    assert_eq!(std::fs::read(first.lazer_dir.join("Textures.Empty.png")).unwrap(), b"");
    // Nothing is left beside the cache folder.
    let left: Vec<_> = std::fs::read_dir(root.parent().unwrap()).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left.len(), 1, "scratch folder removed: {left:?}");

    // Same install: nothing is done.
    assert_eq!(ensure_extracted(&install, &root).unwrap().report, None);

    // A lazer update (different dll) extracts again and drops the files the new build no longer has.
    let newer = fake_assembly(&[("osu.Game.Resources.Textures.New.png", b"NEW!!")]);
    install_with(&install.dir, &newer);
    let again = ensure_extracted(&install, &root).unwrap();
    assert_eq!(again.report.map(|r| r.lazer_files), Some(1));
    assert!(again.lazer_dir.join("Textures.New.png").is_file());
    assert!(!again.lazer_dir.join("Textures.Menu.logo.png").exists());
    assert!(again.classic_dir.is_dir());
}

#[test]
fn a_broken_dll_leaves_no_half_cache() {
    let tmp = tempfile::tempdir().unwrap();
    let install = install_with(&tmp.path().join("app"), b"not a dll at all");
    let root = tmp.path().join("cache/lazer-resources");
    assert!(ensure_extracted(&install, &root).is_err());
    assert!(!root.join("stamp.txt").exists());
    assert!(!root.join("lazer").exists());
    assert_eq!(std::fs::read_dir(tmp.path().join("cache")).unwrap().count(), 0);
}

#[test]
fn finds_the_install() {
    let tmp = tempfile::tempdir().unwrap();
    let local = tmp.path().join("local");
    let base = local.join("osulazer");
    // Nothing installed: the error says where it looked.
    let e = find_lazer_in(&install_candidates(None, Some(&local))).unwrap_err().to_string();
    assert!(e.contains("not found") && e.contains("osulazer"), "{e}");
    assert!(find_lazer_in(&[]).unwrap_err().to_string().contains(if cfg!(windows) { "LOCALAPPDATA" } else { "local data folder" }));
    // app-* folders: the highest version wins (numbers, not text).
    for v in ["app-2026.99.0", "app-2026.1204.0", "app-2026.1126.0"] {
        install_with(&base.join(v), b"x");
    }
    let found = find_lazer_in(&install_candidates(None, Some(&local))).unwrap();
    assert!(found.dir.ends_with("app-2026.1204.0"), "{:?}", found.dir);
    // `current` beats app-*.
    install_with(&base.join("current"), b"x");
    assert!(find_lazer_in(&install_candidates(None, Some(&local))).unwrap().dir.ends_with("current"));
    // The environment folder beats both, and a release folder one level up (`lib/app`) is understood.
    let env = tmp.path().join("unpacked");
    install_with(&env.join("lib/app"), b"x");
    let found = find_lazer_in(&install_candidates(Some(env.clone()), Some(&local))).unwrap();
    assert_eq!(found.dir, env.join("lib/app"));
    assert!(found.framework_dll().ends_with(FRAMEWORK_DLL));
}

#[test]
fn discovers_lazer_inside_an_app_bundle_without_overriding_an_explicit_install() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path().join("Applications/osu!.app");
    let mac = app.join("Contents/MacOS");
    install_with(&mac, b"x");
    assert_eq!(find_lazer_in(std::slice::from_ref(&app)).unwrap().dir, mac);
    let other = tmp.path().join("elsewhere");
    install_with(&other, b"y");
    assert_eq!(find_lazer_in(&[other.clone(), app]).unwrap().dir, other);
}

#[test]
fn compares_folders() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    for (d, n, c) in [(&a, "same", "1"), (&b, "same", "1"), (&a, "diff", "1"), (&b, "diff", "2"), (&a, "extra", "x"), (&b, "missing", "y")] {
        std::fs::write(d.join(n), c).unwrap();
    }
    let c = compare_dirs(&a, &b).unwrap();
    assert_eq!((c.matched, c.missing, c.extra, c.differing), (1, vec!["missing".to_string()], vec!["extra".to_string()], vec!["diff".to_string()]));
}
