//! Reads `reference/library/index.json` (shape: tools/lazer-oracle/README.md).

use crate::{BeatmapSet, Collection, Difficulty, LibraryError, SetFiles, Source};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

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
    name: String,
    #[serde(default)]
    md5s: Vec<String>,
}

#[derive(Deserialize)]
struct RawSet {
    online_id: Option<u64>,
    title: String,
    artist: String,
    creator: String,
    #[serde(default)]
    date_added_ms: Option<i64>,
    files: HashMap<String, String>,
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
}

pub(crate) fn load_index(path: &Path) -> Result<(PathBuf, Vec<BeatmapSet>, Vec<Collection>), LibraryError> {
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
            title: s.title,
            artist: s.artist,
            creator: s.creator,
            online_id: s.online_id,
            date_added_ms: s.date_added_ms,
            source: Source::Lazer,
            difficulties: s
                .difficulties
                .into_iter()
                .map(|d| Difficulty {
                    name: d.difficulty_name,
                    audio_file: d.audio_file,
                    background_file: d.background_file,
                    length_ms: d.length_ms,
                    bpm: d.bpm,
                    star_rating: d.star_rating,
                    md5: Some(d.md5),
                    last_played_ms: d.last_played_ms,
                    osu_ref: d.osu_sha256,
                })
                .collect(),
            files: SetFiles::Lazer(s.files),
        })
        .collect();
    let collections = index.collections.into_iter().map(|c| Collection { name: c.name, md5s: c.md5s }).collect();
    Ok((index.files_root, sets, collections))
}

/// Lazer stores a file with sha256 `h` at `<root>/<h[0]>/<h[0..2]>/<h>`.
pub(crate) fn hash_path(root: &Path, h: &str) -> Result<PathBuf, LibraryError> {
    if h.len() < 2 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(LibraryError::BadHash(h.to_string()));
    }
    Ok(root.join(&h[0..1]).join(&h[0..2]).join(h))
}
