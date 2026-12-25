//! Reads `reference/library/index.json` (shape: tools/lazer-oracle/README.md).

use crate::{BeatmapSet, Collection, Difficulty, LazerFiles, LibraryError, SetFiles, Source};
use osu_core::SongSet;
use serde::de::{Deserializer, MapAccess, Visitor};
use serde::Deserialize;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Deserialize)]
struct Index {
    schema: u32,
    files_root: PathBuf,
    #[serde(default)]
    collections: Vec<RawCollection>,
    sets: Vec<RawSet>,
}

#[derive(Deserialize)]
struct RawCollection {
    #[serde(default)]
    id: String,
    name: String,
    #[serde(default)]
    md5s: Vec<String>,
}

#[derive(Deserialize)]
struct RawSet {
    online_id: Option<u64>,
    title: String,
    /// `BeatmapMetadata.TitleUnicode`; absent in older indexes (empty, as when a set has no distinct original).
    #[serde(default)]
    title_unicode: String,
    artist: String,
    /// `BeatmapMetadata.ArtistUnicode`; absent in older indexes.
    #[serde(default)]
    artist_unicode: String,
    creator: String,
    /// `BeatmapMetadata.Tags`, `Source`, `UserTags`; absent in older indexes.
    #[serde(default)]
    tags: String,
    #[serde(default)]
    song_source: String,
    #[serde(default)]
    user_tags: Vec<String>,
    #[serde(default)]
    date_added_ms: Option<i64>,
    #[serde(deserialize_with = "pairs")]
    files: LazerFiles,
    difficulties: Vec<RawDiff>,
}

#[derive(Deserialize)]
struct RawDiff {
    difficulty_name: String,
    md5: String,
    osu_sha256: String,
    audio_file: String,
    background_file: String,
    length_ms: f64,
    bpm: f64,
    star_rating: Option<f64>,
    #[serde(default)]
    last_played_ms: Option<i64>,
    /// `BeatmapMetadata.PreviewTime` (lazer's own value, offsets applied); absent in older indexes.
    #[serde(default)]
    preview_time_ms: Option<i64>,
    /// `BeatmapInfo.Difficulty`; absent in older indexes (lazer's default, 5).
    #[serde(default = "five")]
    approach_rate: f32,
    #[serde(default = "five")]
    circle_size: f32,
    #[serde(default = "five")]
    overall_difficulty: f32,
    #[serde(default = "five")]
    drain_rate: f32,
}

fn five() -> f32 {
    5.0
}

/// A JSON object as a list of pairs in file order (no hash map to build: a set has a handful of files).
fn pairs<'de, D: Deserializer<'de>>(d: D) -> Result<LazerFiles, D::Error> {
    struct V;
    impl<'de> Visitor<'de> for V {
        type Value = LazerFiles;
        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("an object of file names to hashes")
        }
        fn visit_map<A: MapAccess<'de>>(self, mut m: A) -> Result<Self::Value, A::Error> {
            let mut blob = String::new();
            while let Some((k, v)) = m.next_entry::<String, String>()? {
                if k.contains('\0') || v.contains('\0') {
                    return Err(serde::de::Error::custom("a NUL in a file name or hash"));
                }
                blob.push_str(&k);
                blob.push('\0');
                blob.push_str(&v);
                blob.push('\0');
            }
            Ok(LazerFiles::from_blob(&blob))
        }
    }
    d.deserialize_map(V)
}

/// What an index holds.
#[derive(Debug, PartialEq)]
pub(crate) struct Loaded {
    pub root: PathBuf,
    pub sets: Vec<BeatmapSet>,
    pub collections: Vec<Collection>,
    /// lazer's `Protected` sets (the intro's themed tracks) with their `BeatmapSetInfo.Hash`; only the realm reader knows them.
    pub themed: Vec<crate::ThemedSet>,
}

pub(crate) fn load_index(path: &Path) -> Result<Loaded, LibraryError> {
    let bytes = std::fs::read(path).map_err(|e| LibraryError::io(path, e))?;
    let index: Index = serde_json::from_slice(&bytes)
        .map_err(|e| LibraryError::Json { path: path.to_path_buf(), source: e })?;
    if index.schema != 1 {
        return Err(LibraryError::IndexSchema(index.schema));
    }
    let sets = index
        .sets
        .into_iter()
        .map(|s| BeatmapSet {
            osu_files: s.difficulties.iter().map(|d| &d.osu_sha256).collect(),
            info: Arc::new(SongSet {
                title_unicode: crate::distinct_unicode(s.title_unicode, &s.title).into(),
                title: s.title.into(),
                artist_unicode: crate::distinct_unicode(s.artist_unicode, &s.artist).into(),
                artist: s.artist.into(),
                creator: s.creator.into(),
                online_id: s.online_id,
                date_added_ms: s.date_added_ms,
                tags: s.tags.into(),
                song_source: s.song_source.into(),
                user_tags: s.user_tags,
                difficulties: s
                    .difficulties
                    .into_iter()
                    .map(|d| Difficulty {
                        name: d.difficulty_name.into(),
                        audio_file: d.audio_file.into(),
                        background_file: d.background_file.into(),
                        length_ms: d.length_ms,
                        bpm: d.bpm,
                        star_rating: d.star_rating,
                        md5: Some(d.md5.into()),
                        last_played_ms: d.last_played_ms,
                        preview_time_ms: d.preview_time_ms,
                        approach_rate: d.approach_rate,
                        circle_size: d.circle_size,
                        overall_difficulty: d.overall_difficulty,
                        drain_rate: d.drain_rate,
                        rare: None,
                    })
                    .collect(),
            }),
            source: Source::Lazer,
            files: SetFiles::Lazer(s.files),
        })
        .collect();
    let collections = index.collections.into_iter().map(|c| Collection { id: c.id, name: c.name, md5s: c.md5s }).collect();
    // A relative root (a portable pack) is relative to the index file's folder. Stored paths come from the oracle
    // tool on Windows, so separators are normalised first: `files\sub` must not become one file name on Linux.
    let stored = PathBuf::from(index.files_root.to_string_lossy().replace('\\', "/"));
    let root = if stored.is_relative() { path.parent().unwrap_or(Path::new(".")).join(&stored) } else { stored };
    Ok(Loaded { root, sets, collections, themed: Vec::new() })
}

/// Lazer stores a file with sha256 `h` at `<root>/<h[0]>/<h[0..2]>/<h>`.
pub(crate) fn hash_path(root: &Path, h: &str) -> Result<PathBuf, LibraryError> {
    if h.len() < 2 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(LibraryError::BadHash(h.to_string()));
    }
    Ok(root.join(&h[0..1]).join(&h[0..2]).join(h))
}
