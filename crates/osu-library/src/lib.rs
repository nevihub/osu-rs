//! Finds maps: the lazer library list and imported .osz files. See AGENTS.md.
//!
//! Two sources are merged into one [`Library`]:
//! - the user's lazer library, listed by `reference/library/index.json` and read in place
//!   (files are only ever opened for reading);
//! - `.osz` files unpacked into this client's own songs folder, one sub-folder per set.
//!
//! The crate never parses hit objects. It reads only the header fields of a `.osu` file
//! that are needed to list a difficulty.

mod cache;
mod error;
mod import;
mod lazer;
mod osu_header;

pub use cache::default_cache_dir;
pub use error::LibraryError;

use std::sync::OnceLock;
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

#[derive(Debug, Clone, PartialEq)]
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
    /// The map's preview point (`PreviewTime`) in ms, when known without reading the `.osu` file: lazer's stored value
    /// when the index has one (`preview_time_ms`), the file's own value (format offset applied) for imported sets.
    /// `None` when unknown or when the map has no preview point.
    pub preview_time_ms: Option<i64>,
    /// Lazer: sha256 of the .osu file. Imported: the .osu file name inside the set folder.
    pub(crate) osu_ref: String,
}

#[derive(Debug, Clone, PartialEq)]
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

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SetFiles {
    /// (file name in set, sha256), in the index's order
    Lazer(LazerFiles),
    /// Folder under the songs dir, and the names (relative, `/` separated) of its files.
    Dir { dir: PathBuf, names: Vec<String> },
}

/// The (file name, sha256) pairs of a lazer set in one allocation: `name\0hash\0name\0hash\0`. A set has a dozen
/// files and they are only looked at when one is read, so they are not worth a string each.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct LazerFiles(Box<str>);

impl LazerFiles {
    pub(crate) fn from_blob(blob: String) -> Self {
        Self(blob.into_boxed_str())
    }

    pub(crate) fn blob(&self) -> &str {
        &self.0
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        let mut parts = self.0.split_terminator('\0');
        std::iter::from_fn(move || Some((parts.next()?, parts.next()?)))
    }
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
    /// Lowercased "title artist creator difficulty" text per difficulty, for `search`; built by the first search.
    haystacks: OnceLock<Vec<(DifficultyRef, String)>>,
    index_source: IndexSource,
}

/// [`Library::open`] keeps no cache for an index smaller than this.
const CACHE_MIN_INDEX_BYTES: u64 = 256 * 1024;

/// Where the lazer part of a [`Library`] came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexSource {
    /// No lazer index was given.
    None,
    /// Parsed from `index.json`.
    Json,
    /// Read from the binary cache (see [`default_cache_dir`]).
    Cache,
}

fn norm_name(s: &str) -> String {
    s.replace('\\', "/").to_lowercase()
}

impl Library {
    /// Loads the lazer index (if given) and scans `songs_dir` for imported sets.
    /// A missing `songs_dir` counts as empty; it is created on the first import.
    ///
    /// The parsed lazer index is kept in a binary cache under [`default_cache_dir`] (`%APPDATA%\osu-rs\cache`), made
    /// again whenever the index file's size or modified time changes. See [`Library::open_with_cache`].
    pub fn open(lazer_index: Option<&Path>, songs_dir: &Path) -> Result<Self, LibraryError> {
        // A small index parses in well under a millisecond: no cache file for it (tests and fakes make those).
        let big = lazer_index.and_then(cache::Stamp::of).is_some_and(|s| s.len >= CACHE_MIN_INDEX_BYTES);
        let dir = if big { cache::default_cache_dir() } else { None };
        Self::open_with_cache(lazer_index, songs_dir, dir.as_deref())
    }

    /// [`Library::open`] with the cache folder given: `None` parses the JSON every time and writes nothing. A missing,
    /// stale or damaged cache file is ignored and replaced after the JSON load; a folder that cannot be written only
    /// costs the speed-up.
    pub fn open_with_cache(lazer_index: Option<&Path>, songs_dir: &Path, cache_dir: Option<&Path>) -> Result<Self, LibraryError> {
        let mut sets = Vec::new();
        let mut lazer_root = None;
        let mut collections = Vec::new();
        let mut index_source = IndexSource::None;
        if let Some(index) = lazer_index {
            let stamp = cache::Stamp::of(index);
            let cached = match (cache_dir, stamp) {
                (Some(dir), Some(stamp)) => cache::read(dir, index, stamp),
                _ => None,
            };
            let loaded = match cached {
                Some(l) => {
                    index_source = IndexSource::Cache;
                    l
                }
                None => {
                    let l = lazer::load_index(index)?;
                    index_source = IndexSource::Json;
                    if let (Some(dir), Some(stamp)) = (cache_dir, stamp) {
                        cache::write(dir, index, stamp, &l);
                    }
                    l
                }
            };
            lazer_root = Some(loaded.root);
            sets = loaded.sets;
            collections = loaded.collections;
        }
        sets.extend(import::scan_songs_dir(songs_dir)?);
        Ok(Library {
            lazer_root,
            songs_dir: songs_dir.to_path_buf(),
            sets,
            collections,
            haystacks: OnceLock::new(),
            index_source,
        })
    }

    /// Whether the lazer index came from the binary cache or from `index.json`.
    pub fn index_source(&self) -> IndexSource {
        self.index_source
    }

    fn haystacks(&self) -> &[(DifficultyRef, String)] {
        self.haystacks.get_or_init(|| {
            let mut h = Vec::with_capacity(self.sets.iter().map(|s| s.difficulties.len()).sum());
            for (si, set) in self.sets.iter().enumerate() {
                let head = format!("{}\n{}\n{}\n", set.title, set.artist, set.creator).to_lowercase();
                for (di, d) in set.difficulties.iter().enumerate() {
                    let mut s = head.clone();
                    s.push_str(&d.name.to_lowercase());
                    h.push((DifficultyRef { set: SetId(si), index: di }, s));
                }
            }
            h
        })
    }

    /// Unpacks an `.osz` into the songs folder and lists its osu!standard difficulties.
    /// Importing the same set again keeps its [`SetId`]; a different set with the same file name
    /// goes to a new folder (`name (2)`) and never replaces the existing one.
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
        self.haystacks = OnceLock::new();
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
        self.haystacks()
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
                    .iter()
                    .find(|(k, _)| *k == name)
                    .or_else(|| map.iter().find(|(k, _)| norm_name(k) == want))
                    .map(|(_, v)| v)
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
