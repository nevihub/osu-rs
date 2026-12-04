//! `reference/library/skins.json` (shape: tools/lazer-oracle/README.md, "skin-index shape") and the lazer file store.

use crate::files::FileSet;
use crate::skin::{Skin, SkinOptions};
use crate::SkinError;
use serde::de::{MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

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
    pub files: Vec<(String, String)>,
}

impl SkinEntry {
    /// True for the classes that are image files plus a `skin.ini`.
    pub fn is_file_skin(&self) -> bool {
        let c = self.class.rsplit('.').next().unwrap_or("");
        matches!(c, "" | "LegacySkin" | "DefaultLegacySkin" | "RetroSkin")
    }
}

/// The skin index: every skin, the selected one, and lazer's gameplay settings.
#[derive(Debug)]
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

impl SkinIndex {
    /// The index file in the repository, `reference/library/skins.json`, found from this crate's folder.
    pub fn default_path() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/library/skins.json")
    }

    /// Loads `skins.json`.
    pub fn load(path: &Path) -> Result<SkinIndex, SkinError> {
        let bytes = std::fs::read(path).map_err(|e| SkinError::io(path, e))?;
        let raw: RawIndex =
            serde_json::from_slice(&bytes).map_err(|e| SkinError::Json { path: path.to_path_buf(), source: e })?;
        if raw.schema != 1 {
            return Err(SkinError::IndexSchema(raw.schema));
        }
        Ok(SkinIndex {
            lazer_version: raw.lazer_version,
            files_root: raw.files_root,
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
                    files: s.files.0,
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

    pub fn open_entry(&self, entry: &SkinEntry) -> Result<Skin, SkinError> {
        if !entry.is_file_skin() {
            return Err(SkinError::NotAFileSkin { name: entry.name.clone(), class: entry.class.clone() });
        }
        let mut files = FileSet::new();
        for (name, hash) in &entry.files {
            files.insert_path(name, hash_path(&self.files_root, hash)?);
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
    /// A text setting such as `ScoreDisplayMode`.
    pub fn setting_str(&self, key: &str) -> Option<&str> {
        self.settings.get(key)?.as_str()
    }
}

/// lazer stores a file with sha256 `h` at `<root>/<h[0]>/<h[0..2]>/<h>`.
pub(crate) fn hash_path(root: &Path, h: &str) -> Result<PathBuf, SkinError> {
    if h.len() < 2 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(SkinError::BadHash(h.to_string()));
    }
    Ok(root.join(&h[0..1]).join(&h[0..2]).join(h))
}
