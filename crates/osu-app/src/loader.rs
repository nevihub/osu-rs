//! Finds the chosen difficulty in the library and loads it.

use crate::args::Args;
use osu_core::{load_playable, PlayableBeatmap};
use osu_library::{DifficultyRef, Library, ScanProgress, SetId};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};

/// The audio of a play: the map's own file, or silence of the map's length when it has none.
#[derive(Debug)]
pub enum LoadedAudio {
    File(osu_audio::Bytes),
    /// A virtual track's length in ms (see [`virtual_track_length_ms`]).
    Virtual(f64),
}

/// lazer: WorkingBeatmapCache.cs (`virtual_track_filename`): a beatmap file may specify this filename to
/// denote that it does not have an audio track.
pub(crate) const VIRTUAL_TRACK_FILENAME: &str = "virtual";

/// How much longer than the map a virtual track is.
// lazer: WorkingBeatmap.cs WorkingBeatmap.GetVirtualTrack: `excess_length = 1000`.
const VIRTUAL_TRACK_EXCESS_MS: f64 = 1000.0;

/// True when the filename alone says there is no audio file to look for: empty, or `virtual`.
// lazer: WorkingBeatmapCache.cs BeatmapManagerWorkingBeatmap.GetBeatmapTrack returns null for both
// (a missing file returns null there too, so callers fall back the same way).
pub(crate) fn audio_file_is_virtual(name: &str) -> bool {
    name.is_empty() || name == VIRTUAL_TRACK_FILENAME
}

/// The length of the virtual (silent) track of a difficulty, in ms.
// lazer: WorkingBeatmap.cs WorkingBeatmap.LoadTrack passes 1000 to GetVirtualTrack, which makes a track of
// BeatmapInfo.Length + 1000 ms. The library's stored length is that Length; where it is unknown (0 for old
// lazer imports), the length of the loaded map is the same value by definition
// (lazer: IBeatmap.cs IBeatmapExtensions.CalculatePlayableLength).
pub(crate) fn virtual_track_length_ms(stored_length_ms: f64, playable_length_ms: f64) -> f64 {
    let base = if stored_length_ms.is_finite() && stored_length_ms > 0.0 {
        stored_length_ms
    } else if playable_length_ms.is_finite() && playable_length_ms > 0.0 {
        playable_length_ms
    } else {
        0.0
    };
    base + VIRTUAL_TRACK_EXCESS_MS
}

/// lazer: IBeatmap.cs IBeatmapExtensions.CalculatePlayableLength: the last object end minus the first
/// object start, 0 with no objects.
fn playable_length_ms(map: &PlayableBeatmap) -> f64 {
    let Some(first) = map.objects.first() else { return 0.0 };
    let last = map.objects.iter().map(|o| o.end_time).fold(first.end_time, f64::max);
    (last - first.start_time).max(0.0)
}

pub struct Loaded {
    pub map: PlayableBeatmap,
    /// The `.osu` file the map was built from, to build it again with other difficulty values.
    pub osu_bytes: Vec<u8>,
    /// "Artist - Title [Difficulty]"
    pub title: String,
    pub audio: Option<LoadedAudio>,
    /// Reads a file of the map's own folder by name (for the map's own hit sounds); `None` for `--osu`.
    pub set_files: Option<SetFiles>,
    /// The names of the files of the map's folder (for its own skin pictures); empty for `--osu`.
    pub set_names: Vec<String>,
    /// The other difficulties in this set that share the beatmap offset.
    pub offset_siblings: Vec<osu_core::Md5>,
    /// The map's creator and its background picture file (for the results screen).
    pub creator: String,
    /// The difficulty name and the set's online id (for the saved score).
    pub difficulty: String,
    pub set_id: Option<u64>,
    pub background: Option<Vec<u8>>,
}

/// See [`Loaded::set_files`].
pub type SetFiles = Box<dyn Fn(&str) -> Option<Vec<u8>>>;

/// Adds the set's own storyboard file to the difficulty's storyboard start.
/// lazer: WorkingBeatmapCache.cs `GetStoryboard` decodes the difficulty and then `getMainStoryboardFilename`'s `.osb` with one
/// decoder; `Storyboard.EarliestEventTime` feeds `MasterGameplayClockContainer.findEarliestStartTime`. This is the same whether
/// the player shows storyboards or not: the clock reads the loaded storyboard, not the setting.
/// A missing or unreadable `.osb` leaves the start the `.osu` alone gave (lazer logs it and uses the difficulty's storyboard).
fn add_set_storyboard(map: &mut PlayableBeatmap, osu: &[u8], set_names: &[String], read: &dyn Fn(&str) -> Option<Vec<u8>>) {
    let m = &map.metadata;
    let want = osu_core::storyboard_start::main_storyboard_file_name(&m.artist, &m.title, &m.creator, &m.audio_file).to_lowercase();
    let Some(name) = set_names.iter().find(|n| n.to_lowercase() == want) else { return };
    let Some(osb) = read(name) else { return };
    map.metadata.storyboard_start = osu_core::storyboard_start::earliest_event_time(osu, Some(&osb));
}

/// This client's own songs folder (unpacked `.osz` sets): `%APPDATA%\osu-rs\songs`; `OSU_RS_SONGS` names another one (tests and trials).
pub fn songs_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("OSU_RS_SONGS") {
        return PathBuf::from(p);
    }
    crate::paths::app_data_dir()
        .map(|d| d.join("songs"))
        .unwrap_or_else(|| PathBuf::from("songs"))
}

/// Where the beatmap listing keeps the `.osz` files it downloads: a `maps` folder next to the settings file
/// (`%APPDATA%\osu-rs\maps`; `OSU_RS_MAPS` names another one).
pub fn maps_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("OSU_RS_MAPS") {
        return PathBuf::from(p);
    }
    if let Some(dir) = crate::settings::file_path().and_then(|f| f.parent().map(std::path::Path::to_path_buf)) {
        return dir.join("maps");
    }
    PathBuf::from("maps")
}

/// The user's osu! stable `Songs` folder (read-only), when there is one: found through [`crate::stable`] (the install
/// from the registry, `%LOCALAPPDATA%\osu!` or `C:\Games\osu!`, then its `BeatmapDirectory`); `OSU_RS_STABLE_SONGS`
/// names the folder itself (an empty value turns stable off). None with `--index` (tests and fakes).
pub fn stable_songs_dir(args: &Args) -> Option<PathBuf> {
    if args.index.is_some() {
        return None;
    }
    crate::stable::songs_dir()
}

/// Opens the library: lazer's, this program's own songs folder and, from the cache file only, stable's Songs folder
/// (so none before the first background scan has finished).
pub fn open_library(args: &Args) -> Result<Library, String> {
    let roots = stable_caches(args);
    let mut lib = open_primary(args, roots.first().map(|(p, _)| p))?;
    if let Some((_, primary)) = roots.first() {
        for (songs, dir) in roots.iter().skip(1) {
            lib.add_stable_cache(songs, dir, primary);
        }
    }
    Ok(lib)
}

fn stable_caches(args: &Args) -> Vec<(PathBuf, PathBuf)> {
    if args.index.is_some() { return Vec::new(); }
    let Some(cache) = osu_library::default_cache_dir() else { return Vec::new() };
    crate::stable::song_roots().into_iter().enumerate().map(|(i, songs)| {
        let dir = if i == 0 { cache.clone() } else {
            cache.join(format!("stable-{:x}", md5::compute(songs.to_string_lossy().as_bytes())))
        };
        (songs, dir)
    }).collect()
}

fn open_primary(args: &Args, stable: Option<&PathBuf>) -> Result<Library, String> {
    let cache = osu_library::default_cache_dir();
    // The player's own lazer database (read from a temp copy), unless an index file was named.
    let realm_err = match (&args.index, osu_library::find_lazer_data_dir()) {
        (None, Some(dir)) => match Library::open_lazer_data(&dir, &songs_dir(), cache.as_deref(), stable.map(PathBuf::as_path)) {
            Ok(lib) => return Ok(lib),
            Err(e) => Some(format!("cannot read lazer's database in {}: {e}", dir.display())),
        },
        _ => None,
    };
    let index = match &args.index {
        Some(p) => p.clone(),
        None => match crate::paths::library_index() {
            Ok(p) => p,
            // No lazer index (a PC without lazer): only the songs folder, filled by dropped `.osz` files.
            Err(_) => {
                if let Some(e) = &realm_err {
                    crate::errsay!("{e}");
                }
                return Library::open_with_stable(None, &songs_dir(), cache.as_deref(), stable.map(PathBuf::as_path))
                    .map_err(|e| format!("cannot open the songs folder: {e}"));
            }
        },
    };
    Library::open_with_stable(Some(&index), &songs_dir(), cache.as_deref(), stable.map(PathBuf::as_path))
        .map_err(|e| format!("cannot open library ({}): {e}", index.display()))
}

/// How long a start-up scan or rater waits for the first menu frame before it starts anyway.
const START_WAIT: std::time::Duration = std::time::Duration::from_secs(20);

type PreparedLibrary = (Arc<Library>, osu_menu::PreparedModel, Option<crate::lazer_select::PreparedSelect>);

/// The stable-look menu's model of `lib`, with the merged collection list the lazer look shows
/// (lazer's collections with stable's merged in by name, osu-rs's own over them): the stable look's
/// Collections grouping then matches the lazer look's. Made on the thread that opens the library;
/// a later external change (stable's read landing, an edit) still reaches the open menu through
/// [`crate::screen_flow::StableMenu`]'s version watch, which re-reads the same list.
/// Under Presentation=Lazer no list is built: `MenuApp::ensure_stable_list` does when the player switches.
pub(crate) fn prepared_model(lib: &Library) -> osu_menu::PreparedModel {
    if crate::lazer_select::wanted() {
        return osu_menu::PreparedModel::unlisted(lib);
    }
    osu_menu::PreparedModel::new_with_collections(lib, &crate::lazer_select::library_collections(lib))
}

/// The background scan of the stable Songs folder: its progress handle and the library opened once it has found
/// something new (opened on the scan thread, so the window thread only swaps it in).
struct StableScan {
    progress: Vec<Arc<ScanProgress>>,
    /// The reopened library with the menu's model of it and its prepared song-select data, built on the scan
    /// thread (no menu freeze at the swap).
    fresh: Mutex<Option<PreparedLibrary>>,
}

static SCAN: OnceLock<StableScan> = OnceLock::new();

/// Brings the stable cache file up to date on a background thread (read-only on the Songs folder). While it runs,
/// [`scan_line`] says how far it is and [`set_scan_paused`] stops it (a play is no place for disk reads). When it
/// found new or changed folders the thread opens the library again; [`take_fresh_library`] hands it over.
pub fn refresh_stable_in_background(args: &Args) {
    let roots = stable_caches(args);
    if roots.is_empty() { return; }
    let progress: Vec<_> = roots.iter().map(|_| Arc::new(ScanProgress::new())).collect();
    if SCAN.set(StableScan { progress: progress.clone(), fresh: Mutex::new(None) }).is_err() {
        return;
    }
    let args = args.clone();
    let _ = std::thread::Builder::new().name("stable-scan".into()).spawn(move || {
        // after the first menu frame: the scan reads thousands of folders, and the window's first frame is waiting for the same disk
        crate::hub::wait_first_frame(START_WAIT);
        let mut changed = false;
        for ((songs, cache), p) in roots.into_iter().zip(progress) {
            let t = std::time::Instant::now();
            match osu_library::refresh_stable_cache_with(&songs, &cache, &p) {
                Ok(s) => {
                    crate::say!("stable songs: {} folders, {} read again, {} dropped, in {:.1} s", s.folders, s.rescanned, s.removed, t.elapsed().as_secs_f64());
                    changed |= s.written;
                }
                Err(e) => crate::say!("stable songs: not scanned: {e}"),
            }
        }
        if changed {
            match open_library(&args).map(Arc::new) {
                Ok(lib) => {
                    let model = prepared_model(&lib);
                    let prepared = prepared_select(&lib);
                    if let Some(scan) = SCAN.get() {
                        *scan.fresh.lock().unwrap_or_else(|e| e.into_inner()) = Some((lib, model, prepared));
                    }
                }
                Err(e) => crate::say!("stable songs: library not reopened: {e}"),
            }
        }
    });
}

/// The menu's status line for the running scan, `None` when there is none to show (see `osu_menu::scan_line`).
pub fn scan_counts() -> Option<(usize, usize, bool)> {
    let p = &SCAN.get()?.progress;
    Some(p.iter().fold((0, 0, true), |(a, b, done), scan| {
        let (read, total) = scan.counts();
        (a + read, b + total, done && scan.is_finished())
    }))
}

/// Pauses (`true`) or resumes the scan; no-op without one.
pub fn set_scan_paused(paused: bool) {
    if let Some(s) = SCAN.get() {
        for p in &s.progress { p.set_paused(paused); }
    }
}

/// The song-select data of a freshly opened library when lazer's song select is wanted, made on the opening
/// thread beside the stable menu's model of it; `None` under Presentation=Stable, where it would be work nobody
/// reads until the player switches presentation (and that build then makes it on the spot, as it always did).
pub(crate) fn prepared_select(lib: &Arc<Library>) -> Option<crate::lazer_select::PreparedSelect> {
    prepared_select_if(lib, crate::lazer_select::wanted())
}

fn prepared_select_if(lib: &Arc<Library>, wanted: bool) -> Option<crate::lazer_select::PreparedSelect> {
    wanted.then(|| crate::lazer_select::PreparedSelect::prepare(lib))
}

/// The library reopened after a scan that found changes, or after the beatmap listing imported a set, once (then `None`),
/// with the song-select data prepared for it on the reopening thread.
pub fn take_fresh_library() -> Option<PreparedLibrary> {
    if let Some(scan) = SCAN.get()
        && let Some(f) = scan.fresh.lock().unwrap_or_else(|e| e.into_inner()).take()
    {
        return Some(f);
    }
    IMPORTED.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// The library reopened after the beatmap listing imported a set (see [`reopen_in_background`]).
static IMPORTED: Mutex<Option<PreparedLibrary>> = Mutex::new(None);
/// A reopen is running: a second request waits for it (and is then served by the same reopen when it started after the import).
static REOPENING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// An import finished while a reopen was running: the running one may have missed it, so another follows.
static REOPEN_AGAIN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Opens the library again on a thread of its own (a set was imported into the songs folder) and leaves it for
/// [`take_fresh_library`], so the song list shows the new map without a restart and without a freeze.
pub fn reopen_in_background(args: &Args) {
    use std::sync::atomic::Ordering;
    if REOPENING.swap(true, Ordering::SeqCst) {
        REOPEN_AGAIN.store(true, Ordering::SeqCst);
        return;
    }
    let args = args.clone();
    let spawned = std::thread::Builder::new().name("library-reopen".into()).spawn(move || {
        loop {
            REOPEN_AGAIN.store(false, Ordering::SeqCst);
            match open_library(&args).map(Arc::new) {
                Ok(lib) => {
                    let model = prepared_model(&lib);
                    let prepared = prepared_select(&lib);
                    *IMPORTED.lock().unwrap_or_else(|e| e.into_inner()) = Some((lib, model, prepared));
                }
                Err(e) => crate::say!("beatmap listing: library not reopened: {e}"),
            }
            if !REOPEN_AGAIN.load(Ordering::SeqCst) {
                break;
            }
        }
        REOPENING.store(false, Ordering::SeqCst);
    });
    if spawned.is_err() {
        REOPENING.store(false, Ordering::SeqCst);
    }
}

/// The background star-rating worker of one open library (see `osu_library::StarWorker`), started on a thread of its
/// own (listing what has to be rated reads the cache file and walks every set) and polled once per frame.
pub struct StarFeed {
    slot: Arc<Mutex<Option<osu_library::StarWorker>>>,
    paused: bool,
    seen: u64,
}

impl StarFeed {
    /// Starts rating the difficulties of `lib` that have no star rating. `None` when there is no cache folder.
    pub fn start(lib: Arc<Library>) -> Option<Self> {
        // `OSU_RS_NO_STAR_WORKER` (any value) turns the rater off, to measure a run without it.
        if std::env::var_os("OSU_RS_NO_STAR_WORKER").is_some() {
            return None;
        }
        let dir = osu_library::default_cache_dir()?;
        let slot = Arc::new(Mutex::new(None));
        let put = Arc::clone(&slot);
        std::thread::Builder::new()
            .name("star-start".into())
            .spawn(move || {
                crate::hub::wait_first_frame(START_WAIT);
                let w = osu_library::StarWorker::start(&lib, &dir);
                *put.lock().unwrap_or_else(|e| e.into_inner()) = Some(w);
            })
            .ok()?;
        Some(Self { slot, paused: false, seen: 0 })
    }

    /// No rating while a play runs (`true`).
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        self.apply_pause();
    }

    fn apply_pause(&self) {
        if let Ok(g) = self.slot.try_lock()
            && let Some(w) = g.as_ref()
        {
            w.set_paused(self.paused);
        }
    }

    /// The ratings that arrived since the last call. One atomic load when there are none.
    pub fn poll(&mut self) -> Vec<osu_library::StarUpdate> {
        let Ok(g) = self.slot.try_lock() else { return Vec::new() };
        let Some(w) = g.as_ref() else { return Vec::new() };
        w.set_paused(self.paused);
        let gen_now = w.generation();
        if gen_now == self.seen {
            return Vec::new();
        }
        self.seen = gen_now;
        w.drain()
    }
}

/// Lists the matches (printing them) and returns the chosen one.
fn choose(lib: &mut Library, args: &Args) -> Result<(DifficultyRef, SetId), String> {
    let query = args.words.join(" ");
    let mut hits = lib.search(&query);
    if let Some(osz) = &args.osz {
        let set = lib.import_osz(osz).map_err(|e| format!("cannot import {}: {e}", osz.display()))?;
        hits = (0..lib.sets()[set.0].difficulties.len()).map(|index| DifficultyRef { set, index }).collect();
        if !args.words.is_empty() {
            let words = lib.search(&query);
            hits.retain(|h| words.contains(h));
        }
    }
    if hits.is_empty() {
        return Err(format!("no map matches {query:?}"));
    }
    for (n, r) in hits.iter().enumerate().take(30) {
        let (set, d) = lib.difficulty(*r).ok_or("bad library id")?;
        let stars = d.star_rating.map_or_else(|| "-".to_string(), |s| format!("{s:.2}*"));
        crate::say!("{:>3}. {} - {} [{}] {}", n + 1, set.artist, set.title, d.name, stars);
    }
    if hits.len() > 30 {
        crate::say!("... {} more", hits.len() - 30);
    }
    let r = *hits.get(args.pick - 1).ok_or_else(|| format!("--pick {} but only {} matches", args.pick, hits.len()))?;
    Ok((r, r.set))
}

/// A folder as a map's set (`--osu-set-dir`): its files by relative name, the way an imported set's are.
fn folder_set(dir: &std::path::Path) -> Result<(Option<SetFiles>, Vec<String>), String> {
    fn walk(base: &std::path::Path, at: &std::path::Path, out: &mut Vec<String>) -> std::io::Result<()> {
        for e in std::fs::read_dir(at)? {
            let p = e?.path();
            if p.is_dir() {
                walk(base, &p, out)?;
            } else if let Ok(rel) = p.strip_prefix(base) {
                out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
        Ok(())
    }
    let mut names = Vec::new();
    walk(dir, dir, &mut names).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    names.sort();
    let dir = dir.to_path_buf();
    let read: SetFiles = Box::new(move |name| std::fs::read(dir.join(name)).ok());
    Ok((Some(read), names))
}

/// `None` when only listing was asked for.
pub fn load(args: &Args, with_audio: bool) -> Result<Option<Loaded>, String> {
    if let Some(p) = &args.osu {
        let bytes = std::fs::read(p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
        let mut map = load_playable(&bytes, &args.mods).map_err(|e| format!("cannot load map: {e}"))?;
        if with_audio {
            return Err("--osu has no audio; use it with --png or --png-dir".into());
        }
        let (set_files, set_names) = match &args.osu_set_dir {
            Some(dir) => folder_set(dir)?,
            None => (None, Vec::new()),
        };
        if let Some(read) = &set_files {
            add_set_storyboard(&mut map, &bytes, &set_names, read);
        }
        return Ok(Some(Loaded { map, osu_bytes: bytes, title: "file".into(), audio: None, set_files, set_names, offset_siblings: Vec::new(), creator: String::new(), difficulty: String::new(), set_id: None, background: None }));
    }
    let mut lib = open_library(args)?;
    let (r, _) = choose(&mut lib, args)?;
    if args.list_only {
        return Ok(None);
    }
    load_difficulty(Rc::new(lib), r, args, with_audio).map(Some)
}

/// Loads one difficulty of an open library with the mods in `args`.
pub fn load_difficulty<L: std::ops::Deref<Target = Library> + 'static>(lib: L, r: DifficultyRef, args: &Args, with_audio: bool) -> Result<Loaded, String> {
    load_difficulty_with_osu(lib, r, args, with_audio, None)
}

/// `load_difficulty` with the difficulty's `.osu` bytes already read by the caller (the player loader read them
/// for its md5 and epilepsy line at the pick: reading the file again made the pick pay for the same bytes twice).
/// `None` reads them here, exactly as `load_difficulty` always did, including its error when they cannot be read.
pub fn load_difficulty_with_osu<L: std::ops::Deref<Target = Library> + 'static>(lib: L, r: DifficultyRef, args: &Args, with_audio: bool, osu_bytes: Option<Vec<u8>>) -> Result<Loaded, String> {
    let set_id = r.set;
    let bytes = match osu_bytes {
        Some(bytes) => bytes,
        None => lib.read_osu(r).map_err(|e| e.to_string())?,
    };
    let mut map = load_playable(&bytes, &args.mods).map_err(|e| format!("cannot load map: {e}"))?;
    let (set, d) = lib.difficulty(r).ok_or("bad library id")?;
    let title = format!("{} - {} [{}]", set.artist, set.title, d.name);
    // lazer: WorkingBeatmapCache.cs BeatmapManagerWorkingBeatmap.GetBeatmapTrack returns null for an empty
    // AudioFilename, for `virtual` and for a file that is not there; WorkingBeatmap.LoadTrack then falls
    // back to a virtual (silent) track. So a map with no usable audio plays on silence instead of failing.
    let virtual_length = virtual_track_length_ms(d.length_ms, playable_length_ms(&map));
    let audio = if with_audio {
        if audio_file_is_virtual(&d.audio_file) {
            Some(LoadedAudio::Virtual(virtual_length))
        } else {
            // streamed, as lazer's TrackBass is; `App::detach` lets go of the file
            let song = lib.open_file(set_id, &d.audio_file).map_err(|e| e.to_string());
            match song.and_then(|(file, path)| osu_audio::Bytes::stream(file).map_err(|e| format!("{}: {e}", path.display()))) {
                Ok(bytes) if bytes.is_empty() => {
                    crate::say!("audio: {:?} is empty; playing on a silent track", d.audio_file);
                    Some(LoadedAudio::Virtual(virtual_length))
                }
                Ok(bytes) => Some(LoadedAudio::File(bytes)),
                Err(e) => {
                    crate::say!("audio: {:?} is not in the set ({e}); playing on a silent track", d.audio_file);
                    Some(LoadedAudio::Virtual(virtual_length))
                }
            }
        }
    } else {
        None
    };
    crate::say!("playing: {title}  ({} objects, mods [{}])", map.objects.len(), args.mods.codes().join("+"));
    let creator = set.creator.to_string();
    let (difficulty, online_id) = (d.name.to_string(), set.online_id);
    let background = if d.background_file.is_empty() { None } else { lib.read_file(set_id, &d.background_file).ok() };
    let set_names = lib.file_names(set_id).unwrap_or_default();
    add_set_storyboard(&mut map, &bytes, &set_names, &|name| lib.read_file(set_id, name).ok());
    let offset_siblings = set.audio_siblings(r.index);
    let set_files: SetFiles = Box::new(move |name| lib.read_file(set_id, name).ok());
    Ok(Loaded { map, osu_bytes: bytes, title, audio, set_files: Some(set_files), set_names, offset_siblings, creator, difficulty, set_id: online_id, background })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sets_main_osb_is_found_by_its_stable_name_without_case() {
        let osu = crate::reference_file("maps/long_hard.osu");
        let mut map = load_playable(osu, &osu_core::Mods::default()).unwrap();
        let m = &map.metadata;
        let name = osu_core::storyboard_start::main_storyboard_file_name(&m.artist, &m.title, &m.creator, &m.audio_file);
        let osb = b"[Events]\nSprite,Foreground,Centre,\"b.png\",0,0\n F,0,-4500,-4000,0,1\n".to_vec();
        let names = vec!["audio.mp3".to_string(), name.to_uppercase()];
        add_set_storyboard(&mut map, osu, &names, &|n| (n == names[1]).then(|| osb.clone()));
        assert_eq!(map.metadata.storyboard_start, Some(-4500.0));
        // no such file: the difficulty's own events stay
        let mut map = load_playable(osu, &osu_core::Mods::default()).unwrap();
        let before = map.metadata.storyboard_start;
        add_set_storyboard(&mut map, osu, &["audio.mp3".to_string()], &|_| Some(osb.clone()));
        assert_eq!(map.metadata.storyboard_start, before);
    }

    /// A one-set library whose difficulties name no usable audio file
    /// (`virtual`, empty, a file the set does not have, and a file that is empty).
    fn library_without_audio() -> (tempfile::TempDir, Rc<Library>) {
        let dir = tempfile::tempdir().unwrap();
        let map = crate::reference_file("maps/long_hard.osu");
        let folder = dir.path().join("a").join("aa");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("aa"), map).unwrap();
        // An audio file that is there but holds nothing.
        let empty_folder = dir.path().join("b").join("bb");
        std::fs::create_dir_all(&empty_folder).unwrap();
        std::fs::write(empty_folder.join("bb"), b"").unwrap();
        let difficulty = |name: &str, audio_file: &str| {
            serde_json::json!({"difficulty_name": name, "md5": "m", "osu_sha256": "aa",
                "audio_file": audio_file, "background_file": "", "length_ms": 20000.0, "bpm": 120.0})
        };
        let index = dir.path().join("index.json");
        let library = serde_json::json!({
            "schema": 1, "files_root": dir.path(), "sets": [{
                "title": "Silent test", "artist": "Tester", "creator": "Tester",
                "files": {"empty.mp3": "bb"},
                "difficulties": [
                    difficulty("Virtual", "virtual"),
                    difficulty("Empty", ""),
                    difficulty("Missing", "missing.mp3"),
                    difficulty("EmptyFile", "empty.mp3"),
                ]
            }]
        });
        std::fs::write(&index, library.to_string()).unwrap();
        let lib = Library::open_with_cache(Some(&index), dir.path(), None).unwrap();
        (dir, Rc::new(lib))
    }

    /// lazer: WorkingBeatmapCache.GetBeatmapTrack returns null for the `virtual` filename, an empty name and a
    /// file that is not there, and WorkingBeatmap.LoadTrack then falls back to a virtual (silent) track: the
    /// difficulty loads instead of failing with `cannot read audio "virtual"`.
    #[test]
    fn a_difficulty_without_usable_audio_loads_instead_of_failing() {
        let (_dir, lib) = library_without_audio();
        let args = crate::args::parse(std::iter::empty()).unwrap();
        for index in 0..4 {
            let r = DifficultyRef { set: SetId(0), index };
            let loaded = load_difficulty(Rc::clone(&lib), r, &args, true)
                .unwrap_or_else(|e| panic!("difficulty {index} must load on a silent track: {e}"));
            // lazer: WorkingBeatmap.GetVirtualTrack: the stored length (20000 ms) plus the 1000 ms excess.
            assert!(
                matches!(loaded.audio, Some(LoadedAudio::Virtual(ms)) if (ms - 21_000.0).abs() < 1e-9),
                "difficulty {index} carries a silent track of its length, got {:?}",
                loaded.audio
            );
        }
    }

    /// The song-select data is prepared beside a library open only when lazer's song select is wanted: under
    /// Presentation=Stable nobody reads it (the build after a presentation switch makes it on the spot, as
    /// before), so preparing it there would be background work for nothing.
    #[test]
    fn prepared_select_is_made_only_when_lazer_is_wanted() {
        let (_dir, lib) = library_without_audio();
        let lib = Arc::new(Rc::try_unwrap(lib).ok().unwrap());
        assert!(prepared_select_if(&lib, false).is_none(), "not wanted: nothing is prepared");
        assert!(prepared_select_if(&lib, true).is_some(), "wanted: the data is prepared beside the open");
    }

    /// The pick path: bytes the player loader already read for this difficulty load the play exactly as reading
    /// them in the load does (same map, same title, same silent track), and the no-bytes path is unchanged.
    #[test]
    fn a_difficulty_loads_from_bytes_read_at_the_pick() {
        let (_dir, lib) = library_without_audio();
        let args = crate::args::parse(std::iter::empty()).unwrap();
        let r = DifficultyRef { set: SetId(0), index: 0 };
        let bytes = lib.read_osu(r).unwrap();
        let loaded = load_difficulty_with_osu(Rc::clone(&lib), r, &args, true, Some(bytes)).unwrap();
        assert_eq!(loaded.title, "Tester - Silent test [Virtual]");
        assert!(matches!(loaded.audio, Some(LoadedAudio::Virtual(_))));
        let loaded = load_difficulty_with_osu(Rc::clone(&lib), r, &args, true, None).unwrap();
        assert_eq!(loaded.title, "Tester - Silent test [Virtual]");
        assert_eq!(loaded.osu_bytes, lib.read_osu(r).unwrap());
    }
}
