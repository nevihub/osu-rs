//! `reference/library/skins.json` (shape: tools/lazer-oracle/README.md, "skin-index shape") and the lazer file store.

use crate::files::FileSet;
use crate::skin::{Skin, SkinOptions};
use crate::SkinError;
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A skin's files: file name (may contain `/`) -> sha256, in file order. A list made from the JSON owns its strings;
/// one read from the binary cache points into the cache's bytes and makes no string until it is walked (the index has
/// 100 000 files and only the skins that are opened need theirs).
#[derive(Debug, Clone)]
pub enum SkinFiles {
    Owned(Vec<(String, String)>),
    /// `count` items of (u32 length, name bytes, u32 length, hash bytes) in `blob[start..end]`.
    Packed { blob: Arc<Vec<u8>>, start: usize, end: usize, count: usize },
    /// `count` items of (u32 length, name bytes, the 32 bytes of the sha256), see [`SkinFiles::compact`].
    Compact { blob: Box<[u8]>, count: usize },
    /// Let go by [`SkinIndex::release_files`]: the skin has files, and the index must be read again to open it.
    Released,
}

impl Default for SkinFiles {
    fn default() -> Self {
        SkinFiles::Owned(Vec::new())
    }
}

impl SkinFiles {
    /// The list in one block, about 60 bytes a file where two strings take 160: a database with a few hundred skins has about
    /// 100 000 files, and the index stays for the whole session. A list with a hash that is not 64 lowercase hex digits
    /// stays as it is.
    pub fn compact(files: Vec<(String, String)>) -> SkinFiles {
        let mut blob = Vec::with_capacity(files.iter().map(|(name, _)| name.len() + 36).sum());
        for (name, hash) in &files {
            blob.extend_from_slice(&(name.len() as u32).to_le_bytes());
            blob.extend_from_slice(name.as_bytes());
            let digit = |c: u8| match c {
                b'0'..=b'9' => Some(c - b'0'),
                b'a'..=b'f' => Some(c - b'a' + 10),
                _ => None,
            };
            let (pairs, rest) = hash.as_bytes().as_chunks::<2>();
            if pairs.len() != 32 || !rest.is_empty() {
                return SkinFiles::Owned(files);
            }
            for &[a, b] in pairs {
                let (Some(a), Some(b)) = (digit(a), digit(b)) else { return SkinFiles::Owned(files) };
                blob.push(a << 4 | b);
            }
        }
        SkinFiles::Compact { blob: blob.into_boxed_slice(), count: files.len() }
    }

    pub fn len(&self) -> usize {
        match self {
            SkinFiles::Owned(v) => v.len(),
            SkinFiles::Packed { count, .. } | SkinFiles::Compact { count, .. } => *count,
            SkinFiles::Released => 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn iter(&self) -> SkinFilesIter<'_> {
        match self {
            SkinFiles::Owned(v) => SkinFilesIter::Owned(v.iter()),
            SkinFiles::Packed { blob, start, end, count } => SkinFilesIter::Packed { rest: &blob[*start..*end], left: *count },
            SkinFiles::Compact { blob, count } => SkinFilesIter::Compact { rest: blob, left: *count },
            SkinFiles::Released => SkinFilesIter::Owned([].iter()),
        }
    }
}

impl<'a> IntoIterator for &'a SkinFiles {
    type Item = (&'a str, Cow<'a, str>);
    type IntoIter = SkinFilesIter<'a>;
    fn into_iter(self) -> SkinFilesIter<'a> {
        self.iter()
    }
}

pub enum SkinFilesIter<'a> {
    Owned(std::slice::Iter<'a, (String, String)>),
    Packed { rest: &'a [u8], left: usize },
    Compact { rest: &'a [u8], left: usize },
}

impl<'a> Iterator for SkinFilesIter<'a> {
    type Item = (&'a str, Cow<'a, str>);
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            SkinFilesIter::Owned(it) => it.next().map(|(a, b)| (a.as_str(), Cow::Borrowed(b.as_str()))),
            SkinFilesIter::Packed { rest, left } => {
                if *left == 0 {
                    return None;
                }
                *left -= 1;
                // The cache was checked (checksum and a walk of the lengths) before it was handed out.
                let mut take = || -> Option<&'a str> {
                    let n = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?) as usize;
                    let s = std::str::from_utf8(rest.get(4..4 + n)?).ok()?;
                    *rest = &rest[4 + n..];
                    Some(s)
                };
                let name = take()?;
                let hash = take()?;
                Some((name, Cow::Borrowed(hash)))
            }
            SkinFilesIter::Compact { rest, left } => {
                *left = left.checked_sub(1)?;
                let (n, tail) = rest.split_first_chunk::<4>()?;
                let (name, tail) = tail.split_at_checked(u32::from_le_bytes(*n) as usize)?;
                let (sha, tail) = tail.split_first_chunk::<32>()?;
                *rest = tail;
                let digit = |d: u8| char::from(b"0123456789abcdef"[usize::from(d)]);
                let hash: String = sha.iter().flat_map(|b| [digit(b >> 4), digit(b & 15)]).collect();
                Some((std::str::from_utf8(name).ok()?, Cow::Owned(hash)))
            }
        }
    }
}

/// The skin list kept in the order the file has it (the last of two names that differ only in case wins).
#[derive(Debug, Clone, Default)]
struct OrderedFiles(Vec<(String, String)>);

impl<'de> Deserialize<'de> for OrderedFiles {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = OrderedFiles;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a map of file name to sha256")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut m: A) -> Result<Self::Value, A::Error> {
                let mut v = Vec::with_capacity(m.size_hint().unwrap_or(0));
                while let Some((k, h)) = m.next_entry::<String, String>()? {
                    v.push((k, h));
                }
                Ok(OrderedFiles(v))
            }
        }
        d.deserialize_map(V)
    }
}

#[derive(Debug, Clone, Deserialize)]
struct RawSkin {
    id: String,
    name: String,
    #[serde(default)]
    creator: String,
    #[serde(default)]
    protected: bool,
    #[serde(default)]
    delete_pending: bool,
    #[serde(default)]
    selected: bool,
    #[serde(default)]
    class: String,
    #[serde(default)]
    files: OrderedFiles,
}

#[derive(Debug, Deserialize)]
struct RawIndex {
    schema: u32,
    #[serde(default)]
    lazer_version: String,
    files_root: PathBuf,
    selected_skin_id: Option<String>,
    #[serde(default)]
    selected_skin_found: bool,
    #[serde(default)]
    settings: BTreeMap<String, serde_json::Value>,
    skins: Vec<RawSkin>,
}

/// One skin of the index.
#[derive(Debug, Clone)]
pub struct SkinEntry {
    pub id: String,
    pub name: String,
    pub creator: String,
    /// lazer's built-in skins (no files).
    pub protected: bool,
    pub delete_pending: bool,
    pub selected: bool,
    /// The class lazer builds: `osu.Game.Skinning.LegacySkin` (image files), `DefaultLegacySkin`, `RetroSkin`,
    /// `ArgonSkin`, `TrianglesSkin`, ... Empty text means `LegacySkin`.
    pub class: String,
    /// File name in the skin (may contain `/`) -> sha256, in file order.
    pub files: SkinFiles,
}

impl SkinEntry {
    /// True for the classes that are image files plus a `skin.ini`.
    pub fn is_file_skin(&self) -> bool {
        let c = self.class.rsplit('.').next().unwrap_or("");
        matches!(c, "" | "LegacySkin" | "DefaultLegacySkin" | "RetroSkin")
    }
}

/// The skin index: every skin, the selected one, and lazer's gameplay settings.
#[derive(Debug, Clone)]
pub struct SkinIndex {
    pub lazer_version: String,
    /// lazer's file store root: a file with hash `h` is at `<files_root>/<h[0]>/<h[0..2]>/<h>`.
    pub files_root: PathBuf,
    pub selected_skin_id: Option<String>,
    pub selected_skin_found: bool,
    /// The game settings that change how gameplay looks (`GameplayCursorSize`, `BeatmapSkins`, ...), as lazer stores them.
    pub settings: BTreeMap<String, serde_json::Value>,
    pub skins: Vec<SkinEntry>,
}

fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}

impl SkinIndex {
    /// The index file in the repository, `reference/library/skins.json`, found from this crate's folder.
    pub fn default_path() -> PathBuf {
        manifest_dir().join("../../reference/library/skins.json")
    }

    /// Loads `skins.json`, from the binary copy in the default cache folder (`%APPDATA%\osu-rs\cache`) when it
    /// matches the file's size and modified time, else from the JSON (and the copy is written again, best effort).
    pub fn load(path: &Path) -> Result<SkinIndex, SkinError> {
        Self::load_with_cache(path, crate::cache::default_cache_dir().as_deref())
    }

    /// Like [`load`](Self::load) with the cache folder given; `None` reads the JSON and writes nothing.
    pub fn load_with_cache(path: &Path, cache_dir: Option<&Path>) -> Result<SkinIndex, SkinError> {
        let stamp = cache_dir.and(crate::cache::Stamp::of(path));
        if let (Some(dir), Some(stamp)) = (cache_dir, stamp)
            && let Some(ix) = crate::cache::read(dir, path, stamp)
        {
            return Ok(ix);
        }
        let ix = Self::load_json(path)?;
        if let (Some(dir), Some(stamp)) = (cache_dir, stamp) {
            crate::cache::write(dir, path, stamp, &ix);
        }
        Ok(ix)
    }

    /// Parses `skins.json`.
    pub fn load_json(path: &Path) -> Result<SkinIndex, SkinError> {
        let bytes = std::fs::read(path).map_err(|e| SkinError::io(path, e))?;
        let raw: RawIndex =
            serde_json::from_slice(&bytes).map_err(|e| SkinError::Json { path: path.to_path_buf(), source: e })?;
        if raw.schema != 1 {
            return Err(SkinError::IndexSchema(raw.schema));
        }
        Ok(SkinIndex {
            lazer_version: raw.lazer_version,
            // A relative root (a portable pack) is relative to the index file's folder. Stored paths come from the
            // oracle tool on Windows, so separators are normalised first (`files\sub` is one name on Linux).
            files_root: {
                let stored = PathBuf::from(raw.files_root.to_string_lossy().replace('\\', "/"));
                if stored.is_relative() {
                    path.parent().unwrap_or(Path::new(".")).join(&stored)
                } else {
                    stored
                }
            },
            selected_skin_id: raw.selected_skin_id,
            selected_skin_found: raw.selected_skin_found,
            settings: raw.settings,
            skins: raw
                .skins
                .into_iter()
                .map(|s| SkinEntry {
                    id: s.id,
                    name: s.name,
                    creator: s.creator,
                    protected: s.protected,
                    delete_pending: s.delete_pending,
                    selected: s.selected,
                    class: s.class,
                    files: SkinFiles::Owned(s.files.0),
                })
                .collect(),
        })
    }

    pub fn find(&self, id: &str) -> Option<&SkinEntry> {
        self.skins.iter().find(|s| s.id.eq_ignore_ascii_case(id))
    }

    /// The skin `game.ini` selects. `None` when none is selected or the id is not in the database
    /// (lazer then plays a built-in skin that has no files here).
    pub fn selected(&self) -> Option<&SkinEntry> {
        let id = self.selected_skin_id.as_deref()?;
        self.find(id)
    }

    /// Opens a skin by id. The files stay in lazer's store and are only ever opened for reading.
    pub fn open(&self, id: &str) -> Result<Skin, SkinError> {
        let entry = self.find(id).ok_or_else(|| SkinError::NoSuchSkin(id.to_string()))?;
        self.open_entry(entry)
    }

    /// Opens the selected skin.
    pub fn open_selected(&self) -> Result<Skin, SkinError> {
        let entry = self.selected().ok_or(SkinError::NoSelectedSkin)?;
        self.open_entry(entry)
    }

    /// Lets the file lists go of every skin but `keep`'s (an id): a few hundred skins have about 100 000 files, and a play needs one
    /// skin's. The skins stay listed; opening one without its list is [`SkinError::FilesReleased`].
    pub fn release_files(&mut self, keep: Option<&str>) {
        for s in &mut self.skins {
            if matches!(s.files, SkinFiles::Packed { count: 0, .. }) {
                // An empty packed entry still owns the shared cache blob's Arc.
                s.files = SkinFiles::default();
            } else if !s.files.is_empty() {
                s.files = if keep == Some(s.id.as_str()) {
                    // (a list that points into the cache's bytes would keep them all)
                    SkinFiles::compact(s.files.iter().map(|(name, hash)| (name.to_string(), hash.into_owned())).collect())
                } else {
                    SkinFiles::Released
                };
            }
        }
    }

    pub fn has_released_files(&self) -> bool {
        self.skins.iter().any(|s| matches!(s.files, SkinFiles::Released))
    }

    pub fn open_entry(&self, entry: &SkinEntry) -> Result<Skin, SkinError> {
        if matches!(entry.files, SkinFiles::Released) {
            return Err(SkinError::FilesReleased(entry.name.clone()));
        }
        if !entry.is_file_skin() {
            return Err(SkinError::NotAFileSkin { name: entry.name.clone(), class: entry.class.clone() });
        }
        let mut files = FileSet::new();
        for (name, hash) in &entry.files {
            files.insert_path(name, hash_path(&self.files_root, &hash)?);
        }
        let options = SkinOptions {
            is_classic_default: entry.class.ends_with("DefaultLegacySkin"),
            ..SkinOptions::default()
        };
        Skin::from_files(&entry.name, files, options)
    }

    // ---- settings ----------------------------------------------------------------------------------------

    /// A numeric setting such as `GameplayCursorSize`.
    pub fn setting_f64(&self, key: &str) -> Option<f64> {
        self.settings.get(key)?.as_f64()
    }
    /// A boolean setting such as `BeatmapSkins`.
    pub fn setting_bool(&self, key: &str) -> Option<bool> {
        self.settings.get(key)?.as_bool()
    }
}

/// lazer stores a file with sha256 `h` at `<root>/<h[0]>/<h[0..2]>/<h>`.
pub(crate) fn hash_path(root: &Path, h: &str) -> Result<PathBuf, SkinError> {
    if h.len() < 2 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(SkinError::BadHash(h.to_string()));
    }
    Ok(root.join(&h[0..1]).join(&h[0..2]).join(h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_compact_list_reads_back_the_same() {
        let sha = "00ff".repeat(16);
        let files = vec![("skin.ini".to_string(), sha.clone()), ("Sounds/é.wav".to_string(), "9a".repeat(32)), (String::new(), sha)];
        let packed = SkinFiles::compact(files.clone());
        assert!(matches!(packed, SkinFiles::Compact { .. }));
        assert_eq!(packed.len(), 3);
        assert!(packed.iter().eq(files.iter().map(|(name, hash)| (name.as_str(), Cow::Borrowed(hash.as_str())))));
        // a hash that would not read back letter for letter stays text
        for odd in ["22cc".to_string(), "AB".repeat(32), "0g".repeat(32)] {
            let files = vec![("a.png".to_string(), odd.clone())];
            assert!(SkinFiles::compact(files).iter().eq([("a.png", Cow::Owned(odd))]));
        }
    }
}
