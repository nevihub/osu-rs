//! Finds maps: the lazer library list and imported .osz files. See AGENTS.md.
//!
//! Two sources are merged into one [`Library`]:
//! - the user's lazer library, listed by `reference/library/index.json` and read in place
//!   (files are only ever opened for reading);
//! - `.osz` files unpacked into this client's own songs folder, one sub-folder per set.
//!
//! The crate never parses hit objects. It reads only the header fields of a `.osu` file
//! that are needed to list a difficulty.
#[cfg(test)]
pub(crate) fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}


mod cache;
mod error;
mod import;
pub use import::sweep_stale_import_dirs;
pub mod safe_path;
mod lazer;
mod lazer_data;
mod osu_header;
mod realm;
mod stable;
mod stable_collections;
mod mod_stars;
mod stars;

pub use cache::default_cache_dir;
pub use error::LibraryError;
#[cfg(windows)]
pub use lazer_data::clean_abandoned_realm_copies;
pub use lazer_data::{
    find_lazer_data_dir, lazer_data_dir_in, read_ini_allowlisted, read_lazer_mod_presets, read_lazer_offsets, read_lazer_scores, read_lazer_skin_names, read_lazer_skins, LazerModPreset, LazerOffsets, LazerScore,
    LazerSkin, LazerSkins,
};
pub use mod_stars::{ModStarCache, ModsKey, Rated, Wanted, DIFFICULTY_CALCULATION_DEBOUNCE};
pub use stars::{star_cache_file, StarUpdate, StarWorker};
pub use safe_path::{enclosed_agrees, is_windows_invalid_component, safe_relative_parts};
pub use stable::{refresh_stable_cache, refresh_stable_cache_with, stable_cache_file, ScanProgress, StableRefresh};
pub use stable_collections::{merge_stable_collections, parse_stable_collections, read_stable_collections, StableCollection};

pub use osu_core::SongRow as Difficulty;
use osu_core::{Md5, SongSet};
use std::sync::{Arc, OnceLock};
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
    /// The user's osu! stable `Songs` folder, read in place.
    Stable,
}

/// A listed set. What it shows is [`SongSet`], read through this as if it were its own fields.
#[derive(Debug, Clone, PartialEq)]
pub struct BeatmapSet {
    /// Shared with song select.
    pub info: Arc<SongSet>,
    pub source: Source,
    pub(crate) files: SetFiles,
    pub(crate) osu_files: OsuFiles,
}

impl BeatmapSet {
    /// The *other* difficulties that share this offset. The caller has the MD5
    /// of the selected file itself, which may have changed since it was indexed.
    // lazer: BeatmapOffsetControl.cs writeOffsetToBeatmap, BeatmapInfo.cs AudioEquals.
    pub fn audio_siblings(&self, index: usize) -> Vec<osu_core::Md5> {
        let Some(selected) = self.difficulties.get(index) else { return Vec::new() };
        if self.difficulties.len() < 2 {
            return Vec::new();
        }
        let key = |name: &str| match &self.files {
            // Two names may point to the same file. AudioEquals also treats
            // two absent hashes as equal (including virtual tracks).
            SetFiles::Lazer(files) => files.hash_for(name),
            // Folder sources have no hash index. Use the same name matching
            // as open_file without reading entire tracks on the menu thread.
            SetFiles::Dir(_) | SetFiles::Folder { .. } => Some(norm_name(name)),
        };
        let audio = key(&selected.audio_file);
        self.difficulties.iter().enumerate()
            .filter(|(i, d)| *i != index && (d.audio_file == selected.audio_file || key(&d.audio_file) == audio))
            .filter_map(|(_, d)| d.md5.as_ref().filter(|m| !m.is_empty()).cloned())
            .collect()
    }
}

impl std::ops::Deref for BeatmapSet {
    type Target = SongSet;
    fn deref(&self) -> &SongSet {
        &self.info
    }
}

/// The `.osu` file of each difficulty of a set in one allocation ([`cache::Out::file`]): they are only looked at when a map is read.
/// Lazer: the sha256 of the file. Imported and stable: its name inside the set folder, as a `0` when it is the [`usual_name`] and as a
/// [`CUT`] when it is that without what a Windows file name cannot have (95 % of a real library). Nothing is kept for the last `0`s.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct OsuFiles(Box<[u8]>);

const CUT: u8 = 3;

impl<S: AsRef<str>> FromIterator<S> for OsuFiles {
    fn from_iter<I: IntoIterator<Item = S>>(files: I) -> Self {
        let mut block = cache::Out(Vec::new());
        files.into_iter().for_each(|f| block.file(f.as_ref()));
        Self(block.0.into())
    }
}

impl OsuFiles {
    /// `names`: one for each difficulty of `set`.
    pub(crate) fn of<S: AsRef<str>>(set: &SongSet, names: impl IntoIterator<Item = S>) -> Self {
        fn made_of<'a>(name: &str, mut parts: impl Iterator<Item = &'a str>) -> bool {
            parts.try_fold(name, |rest, part| rest.strip_prefix(part)) == Some("")
        }
        let (mut block, mut end) = (cache::Out(Vec::new()), 0);
        for (d, name) in set.difficulties.iter().zip(names) {
            let (parts, name) = (usual_name(set, d), name.as_ref());
            if made_of(name, parts.into_iter()) {
                block.u8(0);
                continue;
            }
            if made_of(name, parts.iter().flat_map(|part| part.split(cut))) { block.u8(CUT) } else { block.file(name) }
            end = block.0.len();
        }
        block.0.truncate(end);
        Self(block.0.into())
    }

    /// The file of difficulty `index` of `set`, the set these were made for.
    pub(crate) fn get(&self, set: &SongSet, index: usize) -> Option<String> {
        let (d, mut block) = (set.difficulties.get(index)?, cache::In::new(&self.0));
        for _ in 0..index {
            let _ = block.file();
        }
        let is_cut = self.0.get(block.at) == Some(&CUT);
        Some(block.file().map(cache::FileRef::into_string).unwrap_or_else(|| usual_name(set, d).iter().flat_map(|part| part.split(|c| is_cut && cut(c))).collect()))
    }
}

/// The parts of the file name osu! gives a map.
fn usual_name<'a>(set: &'a SongSet, d: &'a Difficulty) -> [&'a str; 8] {
    [&set.artist, " - ", &set.title, " (", &set.creator, ") [", &d.name, "].osu"]
}

/// What a Windows file name cannot have.
fn cut(c: char) -> bool {
    matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
}

/// An original-language title/artist for storage on a set: empty when it is absent or the same text as the
/// romanised `plain`. lazer keeps the raw value and falls back when it is empty (STRONG, see `title_unicode`),
/// so an equal value stored as empty displays and searches identically while costing no extra copy.
pub(crate) fn distinct_unicode(unicode: String, plain: &str) -> String {
    if unicode == plain { String::new() } else { unicode }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DirFiles {
    pub(crate) dir: PathBuf,
    pub(crate) names: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SetFiles {
    /// (file name in set, sha256), in the index's order
    Lazer(LazerFiles),
    /// Folder under the songs dir, and the names (relative, `/` separated) of its files.
    Dir(Box<DirFiles>),
    /// A stable set folder under `Library::stable_roots[root]`, read in place (files are looked up when asked for).
    Folder { root: u16, name: Box<str> },
}

/// The (file name, sha256) pairs of a lazer set in one allocation ([`cache::Out::str`], [`cache::Out::file`]). A set has a dozen
/// files and they are only looked at when one is read, so they are not worth a string each.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct LazerFiles(Box<[u8]>);

impl LazerFiles {
    /// `blob`: `name\0hash\0name\0hash\0`, as the cache file has it.
    pub(crate) fn from_blob(blob: &str) -> Self {
        let (mut parts, mut block) = (blob.split_terminator('\0'), cache::Out(Vec::with_capacity(blob.len())));
        while let (Some(name), Some(hash)) = (parts.next(), parts.next()) {
            block.str(name);
            block.file(hash);
        }
        Self(block.0.as_slice().into())
    }

    pub(crate) fn blob(&self) -> String {
        let mut out = String::with_capacity(self.0.len());
        for (name, hash) in self.iter() {
            out.push_str(name);
            out.push('\0');
            hash.append_to(&mut out);
            out.push('\0');
        }
        out
    }

    fn hash_for(&self, name: &str) -> Option<String> {
        self.iter().find(|(k, _)| *k == name).or_else(|| {
            let want = norm_name(name);
            self.iter().find(|(k, _)| matches_normalized(k, &want))
        }).map(|(_, hash)| hash.into_string())
    }

    fn iter(&self) -> impl Iterator<Item = (&str, cache::FileRef<'_>)> {
        let mut block = cache::In::new(&self.0);
        std::iter::from_fn(move || Some((block.text()?, block.file()?)))
    }
}

/// A lazer collection: its GUID (`BeatmapCollection.ID`), name, and the md5 of each difficulty in it (`Difficulty::md5`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collection {
    pub id: String,
    pub name: String,
    pub md5s: Vec<String>,
}

/// A `Protected` beatmap set of lazer (the intro's tracks, `circles.osz`, `welcome.osz`, `triangles.osz`...) and its
/// `BeatmapSetInfo.Hash`. Kept out of [`Library::sets`] as lazer's `usableBeatmapSets` is `!DeletePending && !Protected`.
#[derive(Debug, Clone, PartialEq)]
pub struct ThemedSet {
    pub hash: String,
    pub set: BeatmapSet,
}

/// [`SetId`]s from here on address [`Library::themed`] sets (index = id - this); ordinary ids stay far below.
const THEMED_BASE: usize = usize::MAX / 2;
/// How many sets [`Library::themed_from_osz`] can add (the intros: circles, welcome, triangles).
const THEMED_EXTRA: usize = 4;

/// Both sources merged.
pub struct Library {
    lazer_root: Option<PathBuf>,
    songs_dir: PathBuf,
    /// Root `Songs` folders for [`SetFiles::Folder`] sets (deduplicated once per installation instead of per set).
    stable_roots: Vec<PathBuf>,
    sets: Vec<BeatmapSet>,
    /// lazer's `Protected` sets (the intro's themed tracks): not in [`Library::sets`], addressed by [`Library::themed_difficulty`].
    themed: Vec<ThemedSet>,
    /// Intro sets unpacked from lazer's resources by [`Library::themed_from_osz`] (lazer imports a missing one itself).
    themed_extra: [OnceLock<ThemedSet>; THEMED_EXTRA],
    collections: Vec<Collection>,
    /// Lowercased "title artist creator difficulty" text per difficulty, for `search`; built by the first search.
    haystacks: OnceLock<Vec<(DifficultyRef, String)>>,
    index_source: IndexSource,
    stable_sets: usize,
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
    /// Read straight from lazer's `client.realm` by [`Library::open_lazer_data`].
    Realm,
}

/// Where [`Library::open_from`] takes the lazer part from.
#[derive(Clone, Copy)]
enum LazerSource<'a> {
    None,
    Index(&'a Path),
    Data(&'a Path),
}

/// Unpacks `osz` into `songs_dir` the way [`Library::import_osz`] does, for a thread that has no library open (the beatmap
/// listing's download worker). The set is listed by the next [`Library::open`] of the same `songs_dir`.
pub fn import_osz_into(songs_dir: &Path, osz: &Path) -> Result<(), LibraryError> {
    import::import_osz(songs_dir, osz).map(|_| ())
}

/// Lazer's data folder, sets, collections and themed intro sets, and where they were read from.
type LazerParts = (Option<PathBuf>, Vec<BeatmapSet>, Vec<Collection>, Vec<ThemedSet>, IndexSource);

/// One start-up phase of [`Library::open_from`], printed only with `OSU_RS_STARTUP_TRACE` (the bench reads them).
fn trace_lap(what: &str, t: &mut std::time::Instant) {
    if std::env::var_os("OSU_RS_STARTUP_TRACE").is_some() {
        eprintln!("startup-lib: {what} {:.1} ms", t.elapsed().as_secs_f64() * 1000.0);
    }
    *t = std::time::Instant::now();
}

fn norm_name(s: &str) -> String {
    s.replace('\\', "/").to_lowercase()
}

/// The requested name has already been normalized. Avoid allocating a
/// lowercase copy of every candidate on a missing or case-mismatched lookup.
fn matches_normalized(name: &str, want: &str) -> bool {
    if name.is_ascii() && !name.contains('\\') {
        name.eq_ignore_ascii_case(want)
    } else {
        norm_name(name) == want
    }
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
        Self::open_with_stable(lazer_index, songs_dir, cache_dir, None)
    }

    /// [`Library::open_with_cache`] plus the sets of an osu! stable `Songs` folder, taken from the stable cache file in
    /// `cache_dir` (see [`refresh_stable_cache`]; no cache file or no `cache_dir` means no stable sets, and the
    /// stable folder itself is not touched here). A difficulty whose md5 is already in the lazer library or the
    /// imported sets is left out, so lazer's entry (with its star rating) wins; a set left with no difficulty is
    /// left out.
    pub fn open_with_stable(
        lazer_index: Option<&Path>,
        songs_dir: &Path,
        cache_dir: Option<&Path>,
        stable_songs: Option<&Path>,
    ) -> Result<Self, LibraryError> {
        Self::open_from(lazer_index.map_or(LazerSource::None, LazerSource::Index), songs_dir, cache_dir, stable_songs)
    }

    /// Opens the lazer library straight from lazer's data folder (the one with `client.realm` and `files/`; see
    /// [`find_lazer_data_dir`]), with no `index.json` and no .NET tool. Same result as the index path.
    ///
    /// `client.realm` is copied to a temporary folder first and only the copy is read, then the copy is deleted, so a
    /// running lazer is not disturbed and nothing under `data_dir` is ever written. The parsed library is kept in the
    /// binary cache under `cache_dir`, keyed by the realm's full stamp (size, modified time, header bytes): a changed
    /// stamp re-reads the file at the next open. `songs_dir` and `stable_songs` are as in [`Library::open_with_stable`].
    pub fn open_lazer_data(
        data_dir: &Path,
        songs_dir: &Path,
        cache_dir: Option<&Path>,
        stable_songs: Option<&Path>,
    ) -> Result<Self, LibraryError> {
        Self::open_from(LazerSource::Data(data_dir), songs_dir, cache_dir, stable_songs)
    }

    fn open_from(
        lazer: LazerSource<'_>,
        songs_dir: &Path,
        cache_dir: Option<&Path>,
        stable_songs: Option<&Path>,
    ) -> Result<Self, LibraryError> {
        let mut trace_t = std::time::Instant::now();
        // Three caches that know nothing of each other: read side by side.
        let (lazer, stable, ratings) = std::thread::scope(|scope| {
            let stable = stable_songs.zip(cache_dir).map(|(songs, dir)| (songs, scope.spawn(move || stable::load_cached(songs, dir))));
            let ratings = cache_dir.map(|dir| scope.spawn(move || stars::load_any(dir)));
            let lazer = Self::load_lazer(lazer, cache_dir);
            let stable = stable.map(|(songs, read)| (songs, read.join().expect("read the stable cache")));
            (lazer, stable, ratings.map(|read| read.join().expect("read the star ratings")))
        });
        let (lazer_root, mut sets, collections, themed, index_source) = lazer?;
        trace_lap("library: caches or realm parse", &mut trace_t);
        import::sweep_stale_import_dirs(songs_dir);
        sets.extend(import::scan_songs_dir_cached(songs_dir, cache_dir)?);
        trace_lap("library: own songs scan", &mut trace_t);
        let mut stable_roots = Vec::new();
        let stable_sets = stable.map_or(0, |(songs, recs)| Self::merge_stable(&mut sets, &mut stable_roots, songs, recs));
        trace_lap("library: stable sets merged", &mut trace_t);
        if let Some(ratings) = ratings {
            stars::fill(&mut sets, &ratings);
        }
        trace_lap("library: star ratings filled in", &mut trace_t);
        Ok(Library {
            stable_sets,
            lazer_root,
            songs_dir: songs_dir.to_path_buf(),
            stable_roots,
            sets,
            themed,
            themed_extra: Default::default(),
            collections,
            haystacks: OnceLock::new(),
            index_source,
        })
    }

    fn load_lazer(lazer: LazerSource<'_>, cache_dir: Option<&Path>) -> Result<LazerParts, LibraryError> {
        // A cache hit and a fresh parse must install the same sets, collections and
        // protected tracks together. The Realm source only caches large files.
        let file = match lazer {
            LazerSource::Index(p) => Some(p.to_path_buf()),
            LazerSource::Data(dir) => Some(dir.join("client.realm")),
            LazerSource::None => None,
        };
        let parts = if let Some(file) = file {
            let cache = cache_dir.zip(cache::Stamp::of(&file))
                .filter(|(_, s)| matches!(lazer, LazerSource::Index(_)) || s.len >= CACHE_MIN_INDEX_BYTES);
            let (loaded, source) = if let Some(hit) = cache.and_then(|(dir, stamp)| cache::read(dir, &file, stamp)) {
                (hit, IndexSource::Cache)
            } else {
                let parsed = match lazer {
                    LazerSource::Index(p) => (lazer::load_index(p)?, IndexSource::Json),
                    LazerSource::Data(dir) => (lazer_data::load(dir)?, IndexSource::Realm),
                    LazerSource::None => unreachable!(),
                };
                if let Some((dir, stamp)) = cache {
                    cache::write(dir, &file, stamp, &parsed.0);
                }
                parsed
            };
            (Some(loaded.root), loaded.sets, loaded.collections, loaded.themed, source)
        } else {
            (None, Vec::new(), Vec::new(), Vec::new(), IndexSource::None)
        };
        Ok(parts)
    }

    fn merge_stable(sets: &mut Vec<BeatmapSet>, roots: &mut Vec<PathBuf>, songs: &Path, recs: Option<Vec<stable::FolderRec>>) -> usize {
        let mut stable_sets = 0;
        if let Some(recs) = recs {
            let root = roots.iter().position(|r| r == songs).unwrap_or_else(|| {
                roots.push(songs.to_path_buf());
                roots.len() - 1
            }) as u16;
            // Dedupe by the parsed md5: cloning every lazer md5 string here cost tens of ms of the start.
            // A difficulty without an md5 (or with one that is not 32 hex digits) is always kept, as before.
            let mut seen: std::collections::HashSet<[u8; 16]> = sets
                .iter()
                .flat_map(|s| s.difficulties.iter())
                .filter_map(|d| d.md5.as_ref()?.key())
                .collect();
            for mut r in recs {
                r.retain(|d| d.md5.as_ref().and_then(Md5::key).is_none_or(|k| seen.insert(k)));
                if let Some(set) = stable::to_set(root, r) {
                    sets.push(set);
                    stable_sets += 1;
                }
            }
            sets.shrink_to_fit();
        }
        stable_sets
    }

    /// Add another installation before exposing the library to song select.
    pub fn add_stable_cache(&mut self, songs: &Path, dir: &Path, ratings: &Path) {
        let start = self.sets.len();
        let added = Self::merge_stable(&mut self.sets, &mut self.stable_roots, songs, stable::load_cached(songs, dir));
        if added != 0 {
            self.stable_sets += added;
            self.haystacks.take();
            stars::fill(&mut self.sets[start..], &stars::load_any(ratings));
        }
    }

    /// How many sets came from the stable Songs folder (after leaving out what lazer already has).
    pub fn stable_set_count(&self) -> usize {
        self.stable_sets
    }

    /// Whether the lazer index came from the binary cache or from `index.json`.
    pub fn index_source(&self) -> IndexSource {
        self.index_source
    }

    fn haystacks(&self) -> &[(DifficultyRef, String)] {
        self.haystacks.get_or_init(|| {
            let mut h = Vec::with_capacity(self.sets.iter().map(|s| s.difficulties.len()).sum());
            for (si, set) in self.sets.iter().enumerate() {
                // lazer: a search term matches the romanised and the original title/artist alike
                // (`BeatmapMetadataInfoExtensions.Match`; STRONG). The romanised text stays first, so the
                // default search behaves as before; `title_unicode`/`artist_unicode` are empty when there is
                // no distinct original, and then nothing is added.
                let mut head = format!("{}\n{}\n{}\n", set.title, set.artist, set.creator);
                for u in [&set.title_unicode, &set.artist_unicode] {
                    if !u.is_empty() {
                        head.push_str(u);
                        head.push('\n');
                    }
                }
                let head = head.to_lowercase();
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
        let SetFiles::Dir(dir) = &set.files else { unreachable!("import produces folder sets") };
        let existing = self.sets.iter().position(|s| matches!(&s.files, SetFiles::Dir(d) if d.dir == dir.dir));
        let id = if let Some(i) = existing {
            self.sets[i] = set;
            i
        } else {
            self.sets.push(set);
            self.sets.len() - 1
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
        let set = self.set_by_id(d.set)?;
        Some((set, set.difficulties.get(d.index)?))
    }

    /// Resolve a selection in a rebuilt library, preferring the same folder when maps share a hash.
    pub fn restore_difficulty(&self, old: &Library, selected: DifficultyRef) -> Option<DifficultyRef> {
        let (old_set, old_diff) = old.difficulty(selected)?;
        // A background scan can reorder protected songs. Resolve by the intro hash,
        // carrying over just the unpacked resource if the new index lacks it.
        if let Some(i) = selected.set.0.checked_sub(THEMED_BASE) {
            if let Some(theme) = old.themed.get(i) {
                return self.themed_difficulty(&theme.hash);
            }
            let theme = old.themed_extra.get(i - old.themed.len())?.get()?;
            return self.resolve_theme(&theme.hash, || Ok(theme.set.clone())).ok();
        }
        let md5 = old_diff.md5.as_ref()?;
        let matches = self.sets.iter().enumerate().filter_map(|(set, entry)| {
            let index = entry.difficulties.iter().position(|d| d.md5.as_ref() == Some(md5))?;
            Some((DifficultyRef { set: SetId(set), index }, entry))
        });
        matches.min_by_key(|(_, entry)| match (&old_set.files, &entry.files) {
            (SetFiles::Dir(a), SetFiles::Dir(b)) => a.dir != b.dir,
            (SetFiles::Folder { root: ra, name: a }, SetFiles::Folder { root: rb, name: b }) => {
                old.stable_roots.get(usize::from(*ra)) != self.stable_roots.get(usize::from(*rb)) || a != b
            }
            _ => true,
        }).map(|(id, _)| id)
    }

    fn set_by_id(&self, id: SetId) -> Option<&BeatmapSet> {
        match id.0.checked_sub(THEMED_BASE) {
            Some(i) if i < self.themed.len() => Some(&self.themed[i].set),
            Some(i) => self.themed_extra.get(i - self.themed.len())?.get().map(|t| &t.set),
            None => self.sets.get(id.0),
        }
    }

    /// lazer: `IntroScreen.load` `loadThemedIntro`: the first difficulty of the `Protected` set with this `Hash`, when every file of
    /// the set is on disk (`hasAllFiles`). Its [`SetId`] works with [`Library::difficulty`] and [`Library::read_file`] only.
    pub fn themed_difficulty(&self, hash: &str) -> Option<DifficultyRef> {
        let i = self.themed.iter().position(|t| t.hash == hash)?;
        let set = &self.themed[i].set;
        set.difficulties.first()?;
        if let SetFiles::Lazer(map) = &set.files {
            let root = self.lazer_root.as_ref()?;
            if !map.iter().all(|(_, h)| lazer::hash_path(root, &h.into_string()).is_ok_and(|p| p.is_file())) {
                return None;
            }
        }
        Some(DifficultyRef { set: SetId(THEMED_BASE + i), index: 0 })
    }

    /// lazer: `IntroScreen.load`: a missing intro set is imported again from the game's resources (`Tracks/<file>.osz`) as a
    /// `Protected` set. The lazer data is read-only here, so the `.osz` is unpacked into `dir` (a folder of this program's own) and
    /// kept apart as a themed set under `hash`. Returns it (again, when it was unpacked before).
    pub fn themed_from_osz(&self, hash: &str, osz: &Path, dir: &Path) -> Result<DifficultyRef, LibraryError> {
        self.resolve_theme(hash, || {
            let set = import::import_osz(dir, osz)?;
            if set.difficulties.is_empty() {
                return Err(LibraryError::NoStandardDifficulty(osz.to_path_buf()));
            }
            Ok(set)
        })
    }

    fn resolve_theme(&self, hash: &str, load: impl Fn() -> Result<BeatmapSet, LibraryError>) -> Result<DifficultyRef, LibraryError> {
        if let Some(d) = self.themed_difficulty(hash) {
            return Ok(d);
        }
        for (k, slot) in self.themed_extra.iter().enumerate() {
            if slot.get().is_none() {
                let _ = slot.set(ThemedSet { hash: hash.to_string(), set: load()? });
            }
            if slot.get().is_some_and(|theme| theme.hash == hash) {
                return Ok(DifficultyRef { set: SetId(THEMED_BASE + self.themed.len() + k), index: 0 });
            }
        }
        Err(LibraryError::BadId)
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
        read_path(&self.osu_path(d)?)
    }

    /// The backing file, for callers that also need to inspect its metadata.
    pub fn osu_path(&self, d: DifficultyRef) -> Result<PathBuf, LibraryError> {
        let (set, _) = self.difficulty(d).ok_or(LibraryError::BadId)?;
        let file = set.osu_files.get(set, d.index).ok_or(LibraryError::BadId)?;
        match &set.files {
            SetFiles::Lazer(_) => lazer::hash_path(self.lazer_root.as_deref().ok_or(LibraryError::BadId)?, &file),
            SetFiles::Dir(d) => Ok(d.dir.join(file)),
            SetFiles::Folder { root, name } => Ok(self.stable_dir(*root, name)?.join(file)),
        }
    }

    fn stable_dir(&self, root: u16, name: &str) -> Result<PathBuf, LibraryError> {
        Ok(self.stable_roots.get(usize::from(root)).ok_or(LibraryError::BadId)?.join(name))
    }

    /// A file of the set (audio, background, hit sounds). `name` is matched without case and
    /// `\` equals `/`.
    pub fn read_file(&self, set: SetId, name: &str) -> Result<Vec<u8>, LibraryError> {
        let (mut file, path) = self.open_file(set, name)?;
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut file, &mut bytes).map_err(|e| LibraryError::io(&path, e))?;
        Ok(bytes)
    }

    /// Like [`read_file`](Self::read_file), but only opens the file, read-only, and says where it is.
    pub fn open_file(&self, set: SetId, name: &str) -> Result<(std::fs::File, PathBuf), LibraryError> {
        let s = self.set_by_id(set).ok_or(LibraryError::BadId)?;
        let missing = || LibraryError::FileNotFound { name: name.to_string() };
        match &s.files {
            SetFiles::Lazer(map) => {
                let hash = map.hash_for(name).ok_or_else(missing)?;
                open_path(lazer::hash_path(self.lazer_root.as_ref().ok_or(LibraryError::BadId)?, &hash)?)
            }
            SetFiles::Folder { root, name: folder } => open_in_folder(&self.stable_dir(*root, folder)?, name),
            SetFiles::Dir(d) => {
                let want = norm_name(name);
                let rel = d.names.iter().find(|n| matches_normalized(n, &want)).ok_or_else(missing)?;
                open_path(d.dir.join(rel))
            }
        }
    }

    /// The names of the files of a set (`/` separated, as the set lists them), for lookups that do not know the name
    /// in advance (a beatmap skin's pictures).
    pub fn file_names(&self, set: SetId) -> Result<Vec<String>, LibraryError> {
        let s = self.sets.get(set.0).ok_or(LibraryError::BadId)?;
        Ok(match &s.files {
            SetFiles::Lazer(map) => map.iter().map(|(k, _)| k.to_string()).collect(),
            SetFiles::Dir(d) => d.names.clone(),
            SetFiles::Folder { root, name } => {
                let dir = self.stable_dir(*root, name)?;
                fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) {
                    let Ok(rd) = std::fs::read_dir(dir) else { return };
                    for e in rd.flatten() {
                        let name = format!("{prefix}{}", e.file_name().to_string_lossy());
                        match e.file_type() {
                            Ok(t) if t.is_dir() => walk(&e.path(), &format!("{name}/"), out),
                            Ok(_) => out.push(name),
                            Err(_) => {}
                        }
                    }
                }
                let mut out = Vec::new();
                walk(&dir, "", &mut out);
                out
            }
        })
    }
}

fn read_path(p: &Path) -> Result<Vec<u8>, LibraryError> {
    std::fs::read(p).map_err(|e| LibraryError::io(p, e))
}

fn open_path(p: PathBuf) -> Result<(std::fs::File, PathBuf), LibraryError> {
    match std::fs::File::open(&p) {
        Ok(f) => Ok((f, p)),
        Err(e) => Err(LibraryError::io(&p, e)),
    }
}

/// A file of a stable set folder by name (`\` or `/` separated, any case): tried as given first, then by a
/// case-insensitive walk. A name that would leave the folder is not found.
fn open_in_folder(dir: &Path, name: &str) -> Result<(std::fs::File, PathBuf), LibraryError> {
    let missing = || LibraryError::FileNotFound { name: name.to_string() };
    // The shared strict check: a `.. ` or `...`, a device name or a trailing dot would
    // be normalised by Windows into a different file, possibly outside `dir`.
    let parts = safe_relative_parts(name).ok_or_else(missing)?;
    if parts.is_empty() {
        return Err(missing());
    }
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    let direct = parts.iter().fold(dir.to_path_buf(), |p, part| p.join(part));
    if let Ok(f) = std::fs::File::open(&direct) {
        return Ok((f, direct));
    }
    let mut cur = dir.to_path_buf();
    for part in parts {
        // One listing of the folder, matched in place: ASCII names without allocating, others by lower-casing.
        let want = (!part.is_ascii()).then(|| part.to_lowercase());
        let found = std::fs::read_dir(&cur)
            .map_err(|_| missing())?
            .filter_map(Result::ok)
            .find(|e| {
                let n = e.file_name();
                let n = n.to_string_lossy();
                match &want {
                    None => n.eq_ignore_ascii_case(part),
                    Some(w) => n.to_lowercase() == *w,
                }
            })
            .ok_or_else(missing)?;
        cur = found.path();
    }
    open_path(cur)
}
