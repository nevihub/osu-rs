//! Finds maps: the lazer library list and imported .osz files. See AGENTS.md.
//!
//! Two sources are merged into one [`Library`]:
//! - the user's lazer library, listed by `reference/library/index.json` and read in place
//!   (files are only ever opened for reading);
//! - `.osz` files unpacked into this client's own songs folder, one sub-folder per set.
//!
//! The crate never parses hit objects. It reads only the header fields of a `.osu` file
//! that are needed to list a difficulty.

mod error;
mod import;
mod lazer;
mod osu_header;

pub use error::LibraryError;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Index of a set inside [`Library::sets`]. Stable while the library lives
/// (re-importing a set keeps its id).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SetId(pub usize);

/// One difficulty of one set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DifficultyRef {
    pub set: SetId,
    pub index: usize,
}

/// Where a set came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Lazer,
    Imported,
}

#[derive(Debug, Clone)]
pub struct Difficulty {
    pub name: String,
    pub audio_file: String,
    /// Empty when the map has no background.
    pub background_file: String,
    /// Song length as stored by lazer; `0.0` when unknown (old lazer imports, all imported sets).
    pub length_ms: f64,
    /// Lazer: stored value. Imported: from the first uncommented timing point; `0.0` when unknown.
    pub bpm: f64,
    /// Lazer's stored star rating; `None` for imported sets and when lazer has none.
    pub star_rating: Option<f64>,
    /// Known for lazer sets only.
    pub md5: Option<String>,
    /// Lazer's `BeatmapInfo.LastPlayed` as milliseconds since 1970; `None` when never played or unknown.
    pub last_played_ms: Option<i64>,
    /// Lazer: sha256 of the .osu file. Imported: the .osu file name inside the set folder.
    pub(crate) osu_ref: String,
}

#[derive(Debug, Clone)]
pub struct BeatmapSet {
    pub title: String,
    pub artist: String,
    pub creator: String,
    pub online_id: Option<u64>,
    /// Lazer's `BeatmapSetInfo.DateAdded` as milliseconds since 1970; `None` for imported sets and older indexes.
    pub date_added_ms: Option<i64>,
    pub source: Source,
    pub difficulties: Vec<Difficulty>,
    pub(crate) files: SetFiles,
}

#[derive(Debug, Clone)]
pub(crate) enum SetFiles {
    /// file name in set -> sha256
    Lazer(HashMap<String, String>),
    /// Folder under the songs dir, and the names (relative, `/` separated) of its files.
    Dir { dir: PathBuf, names: Vec<String> },
}

/// A lazer collection: a name and the md5 of each difficulty in it (`Difficulty::md5`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collection {
    pub name: String,
    pub md5s: Vec<String>,
}

/// Both sources merged.
pub struct Library {
    lazer_root: Option<PathBuf>,
    songs_dir: PathBuf,
    sets: Vec<BeatmapSet>,
    collections: Vec<Collection>,
    /// Lowercased "title artist creator difficulty" text per difficulty, for `search`.
    haystacks: Vec<(DifficultyRef, String)>,
}

fn norm_name(s: &str) -> String {
    s.replace('\\', "/").to_lowercase()
}

impl Library {
    /// Loads the lazer index (if given) and scans `songs_dir` for imported sets.
    /// A missing `songs_dir` counts as empty; it is created on the first import.
    pub fn open(lazer_index: Option<&Path>, songs_dir: &Path) -> Result<Self, LibraryError> {
        let mut sets = Vec::new();
        let mut lazer_root = None;
        let mut collections = Vec::new();
        if let Some(index) = lazer_index {
            let (root, lazer_sets, colls) = lazer::load_index(index)?;
            lazer_root = Some(root);
            sets = lazer_sets;
            collections = colls;
        }
        sets.extend(import::scan_songs_dir(songs_dir)?);
        let mut lib = Library {
            lazer_root,
            songs_dir: songs_dir.to_path_buf(),
            sets,
            collections,
            haystacks: Vec::new(),
        };
        lib.rebuild_search();
        Ok(lib)
    }

    fn rebuild_search(&mut self) {
        let mut h = Vec::with_capacity(self.haystacks.len().max(1024));
        for (si, set) in self.sets.iter().enumerate() {
            let head = format!("{}\n{}\n{}\n", set.title, set.artist, set.creator).to_lowercase();
            for (di, d) in set.difficulties.iter().enumerate() {
                let mut s = head.clone();
                s.push_str(&d.name.to_lowercase());
                h.push((DifficultyRef { set: SetId(si), index: di }, s));
            }
        }
        self.haystacks = h;
    }

    /// Unpacks an `.osz` into the songs folder and lists its osu!standard difficulties.
    /// Importing the same file name again replaces that set in place (same [`SetId`]).
    pub fn import_osz(&mut self, osz: &Path) -> Result<SetId, LibraryError> {
        let set = import::import_osz(&self.songs_dir, osz)?;
        let dir = match &set.files {
            SetFiles::Dir { dir, .. } => dir.clone(),
            SetFiles::Lazer(_) => unreachable!("import produces folder sets"),
        };
        let existing = self.sets.iter().position(|s| {
            matches!(&s.files, SetFiles::Dir { dir: d, .. } if *d == dir)
        });
        let id = match existing {
            Some(i) => {
                self.sets[i] = set;
                i
            }
            None => {
                self.sets.push(set);
                self.sets.len() - 1
            }
        };
        self.rebuild_search();
        Ok(SetId(id))
    }

    /// The collections of the lazer index (empty when there are none or the index is older).
    pub fn collections(&self) -> &[Collection] {
        &self.collections
    }

    pub fn sets(&self) -> &[BeatmapSet] {
        &self.sets
    }

    pub fn difficulty(&self, d: DifficultyRef) -> Option<(&BeatmapSet, &Difficulty)> {
        let set = self.sets.get(d.set.0)?;
        Some((set, set.difficulties.get(d.index)?))
    }

    /// Words (split on whitespace) matched without case against title, artist, creator and
    /// difficulty name. All words must match. An empty query returns everything.
    pub fn search(&self, query: &str) -> Vec<DifficultyRef> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        self.haystacks
            .iter()
            .filter(|(_, h)| words.iter().all(|w| h.contains(w.as_str())))
            .map(|(r, _)| *r)
            .collect()
    }

    /// The bytes of the difficulty's `.osu` file.
    pub fn read_osu(&self, d: DifficultyRef) -> Result<Vec<u8>, LibraryError> {
        let (set, diff) = self.difficulty(d).ok_or(LibraryError::BadId)?;
        match &set.files {
            SetFiles::Lazer(_) => self.read_lazer_hash(&diff.osu_ref),
            SetFiles::Dir { dir, .. } => read_path(&dir.join(&diff.osu_ref)),
        }
    }

    /// A file of the set (audio, background, hit sounds). `name` is matched without case and
    /// `\` equals `/`.
    pub fn read_file(&self, set: SetId, name: &str) -> Result<Vec<u8>, LibraryError> {
        let s = self.sets.get(set.0).ok_or(LibraryError::BadId)?;
        let want = norm_name(name);
        let missing = || LibraryError::FileNotFound { name: name.to_string() };
        match &s.files {
            SetFiles::Lazer(map) => {
                let hash = map
                    .get(name)
                    .or_else(|| map.iter().find(|(k, _)| norm_name(k) == want).map(|(_, v)| v))
                    .ok_or_else(missing)?;
                self.read_lazer_hash(hash)
            }
            SetFiles::Dir { dir, names } => {
                let rel = names.iter().find(|n| norm_name(n) == want).ok_or_else(missing)?;
                read_path(&dir.join(rel))
            }
        }
    }

    fn read_lazer_hash(&self, hash: &str) -> Result<Vec<u8>, LibraryError> {
        let root = self.lazer_root.as_ref().ok_or(LibraryError::BadId)?;
        read_path(&lazer::hash_path(root, hash)?)
    }
}

fn read_path(p: &Path) -> Result<Vec<u8>, LibraryError> {
    std::fs::read(p).map_err(|e| LibraryError::io(p, e))
}
