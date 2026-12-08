//! Skins this program keeps itself: `.osk` files dropped on the window are unpacked into
//! `%APPDATA%\osu-rs\skins\<name>\`, one folder per skin, and the skin picker lists those folders next to lazer's own.
//! A folder is read like stable's `Skins\<name>` folder (see [`crate::legacy::load::pick`]). Nothing here reads or
//! writes lazer's data.

use std::io::Read;
use std::path::{Path, PathBuf};

/// The most a skin may unpack to; a bigger archive is refused (a zip bomb, or not a skin).
const MAX_BYTES: u64 = 1 << 30;
const MAX_FILES: usize = 20_000;

/// `%APPDATA%\osu-rs\skins`, or the folder `OSU_RS_SKINS_DIR` names.
pub fn dir() -> Option<PathBuf> {
    if let Some(d) = std::env::var_os("OSU_RS_SKINS_DIR").filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(d));
    }
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("osu-rs").join("skins"))
}

/// The names of the imported skins, then those of the stable install's `Skins` folder (read in place; an imported skin
/// of the same name wins). Each part is sorted without regard to case.
pub fn names() -> Vec<String> {
    let mut v = names_in(dir().as_deref());
    for n in names_in(crate::stable::skins_dir().as_deref()) {
        if !v.iter().any(|o| o.eq_ignore_ascii_case(&n)) {
            v.push(n);
        }
    }
    v
}

pub fn names_in(dir: Option<&Path>) -> Vec<String> {
    let Some(rd) = dir.and_then(|d| std::fs::read_dir(d).ok()) else { return Vec::new() };
    let mut v: Vec<String> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.'))
        .collect();
    v.sort_by_key(|n| n.to_lowercase());
    v
}

/// The folder of the imported skin `name` (any letter case), else of the stable skin of that name. Only the imported
/// folders are ever written or replaced; stable's are read only.
pub fn path_of(name: &str) -> Option<PathBuf> {
    path_in(dir().as_deref(), name).or_else(|| path_in(crate::stable::skins_dir().as_deref(), name))
}

pub fn path_in(dir: Option<&Path>, name: &str) -> Option<PathBuf> {
    let dir = dir?;
    names_in(Some(dir)).into_iter().find(|n| n.eq_ignore_ascii_case(name.trim())).map(|n| dir.join(n))
}

/// A zip entry's path relative to the skin, or `None` when it would leave the folder.
fn safe_name(name: &str) -> Option<String> {
    if name.contains('\0') {
        return None;
    }
    let n = name.replace('\\', "/");
    if n.starts_with('/') {
        return None;
    }
    let mut parts = Vec::new();
    for p in n.split('/') {
        match p {
            "" | "." => {}
            ".." => return None,
            p if p.contains(':') => return None,
            p => parts.push(p),
        }
    }
    Some(parts.join("/"))
}

/// A folder name from a skin's name: letters, digits and a few marks; the rest becomes `_`.
fn folder_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || " ._-()[]!,'&+".contains(c) { c } else { '_' }).collect();
    let clean: String = clean.trim_matches(|c| c == '.' || c == ' ').chars().take(80).collect();
    if clean.is_empty() { "skin".to_string() } else { clean }
}

/// The `Name:` of `[General]` in a `skin.ini`, when it has one.
fn ini_name(ini: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(ini);
    let text = text.trim_start_matches('\u{feff}');
    let mut general = false;
    for line in text.lines() {
        let line = line.trim();
        if let Some(sec) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            general = sec.eq_ignore_ascii_case("General");
        } else if general && let Some((k, v)) = line.split_once(':') && k.trim().eq_ignore_ascii_case("Name") {
            let v = v.trim();
            return (!v.is_empty()).then(|| v.to_string());
        }
    }
    None
}

/// Unpacks the `.osk` into `<into>/<name>/` and returns `<name>`: the skin.ini's `Name:`, else the file's name. A
/// skin with the same name is replaced (a newer copy of the same skin), but only after the new one unpacked fine.
// lazer: SkinImporter (an .osk is a zip of the skin's files; the name comes from skin.ini or the archive's name)
pub fn import_osk(osk: &Path, into: &Path) -> Result<String, String> {
    let file = std::fs::File::open(osk).map_err(|e| format!("cannot open {}: {e}", osk.display()))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("{} is not a skin archive (.osk is a zip file): {e}", osk.display()))?;
    // Every entry is checked before anything is written.
    let mut entries: Vec<(usize, String)> = Vec::new();
    let mut total = 0u64;
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(|e| format!("{}: {e}", osk.display()))?;
        let raw = f.name().map_err(|e| format!("{}: {e}", osk.display()))?.into_owned();
        let rel = safe_name(&raw).ok_or_else(|| format!("{}: the entry {raw:?} would leave the skin's folder", osk.display()))?;
        if f.is_dir() || rel.is_empty() {
            continue;
        }
        total += f.size();
        entries.push((i, rel));
        if total > MAX_BYTES || entries.len() > MAX_FILES {
            return Err(format!("{} is too big to be a skin", osk.display()));
        }
    }
    if entries.is_empty() {
        return Err(format!("{} holds no files", osk.display()));
    }
    // Many skins wrap everything in one folder: it is dropped, so skin.ini ends at the top.
    let has_ini_at_top = entries.iter().any(|(_, n)| n.eq_ignore_ascii_case("skin.ini"));
    let wrapper = (!has_ini_at_top)
        .then(|| entries[0].1.split_once('/').map(|(first, _)| first.to_string()))
        .flatten()
        .filter(|first| entries.iter().all(|(_, n)| n.split_once('/').is_some_and(|(f, _)| f == first)));
    if let Some(w) = &wrapper {
        for (_, n) in &mut entries {
            *n = n[w.len() + 1..].to_string();
        }
    }
    let ini_index = entries.iter().find(|(_, n)| n.eq_ignore_ascii_case("skin.ini")).map(|(i, _)| *i);
    let ini_name = ini_index.and_then(|i| {
        let mut buf = Vec::new();
        zip.by_index(i).ok()?.take(1 << 20).read_to_end(&mut buf).ok()?;
        ini_name(&buf)
    });
    let name = folder_name(&ini_name.unwrap_or_else(|| osk.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()));

    std::fs::create_dir_all(into).map_err(|e| format!("cannot create {}: {e}", into.display()))?;
    let tmp = into.join(format!(".import-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let unpacked = (|| -> Result<(), String> {
        for (i, rel) in &entries {
            let path = tmp.join(rel);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
            }
            let mut f = zip.by_index(*i).map_err(|e| format!("{}: {e}", osk.display()))?;
            let mut out = std::fs::File::create(&path).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
            std::io::copy(&mut f.by_ref().take(MAX_BYTES), &mut out).map_err(|e| format!("{}: {rel}: {e}", osk.display()))?;
        }
        Ok(())
    })();
    if let Err(e) = unpacked {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(e);
    }
    let dest = into.join(&name);
    swap_in(&tmp, &dest, &|a, b| std::fs::rename(a, b))?;
    Ok(name)
}

/// Puts the unpacked skin `tmp` at `dest`. An old skin there is renamed aside first and deleted only once the new one is in place; if
/// the move fails the old one is put back, so a failed import never loses the skin it was replacing.
fn swap_in(tmp: &Path, dest: &Path, rename: &dyn Fn(&Path, &Path) -> std::io::Result<()>) -> Result<(), String> {
    let mut aside = None;
    if dest.exists() {
        let mut name = dest.file_name().unwrap_or_default().to_os_string();
        name.push(format!(".old-{}", std::process::id()));
        let old = dest.with_file_name(name);
        let _ = std::fs::remove_dir_all(&old);
        rename(dest, &old).map_err(|e| {
            let _ = std::fs::remove_dir_all(tmp);
            format!("cannot replace {}: {e}", dest.display())
        })?;
        aside = Some(old);
    }
    if let Err(e) = rename(tmp, dest) {
        if let Some(old) = &aside {
            let _ = std::fs::rename(old, dest);
        }
        let _ = std::fs::remove_dir_all(tmp);
        return Err(format!("cannot move the skin into {}: {e}", dest.display()));
    }
    if let Some(old) = aside {
        let _ = std::fs::remove_dir_all(old);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
