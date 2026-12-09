//! Finds the chosen difficulty in the library and loads it.

use crate::args::Args;
use osu_core::{load_playable, PlayableBeatmap};
use osu_library::{DifficultyRef, Library, ScanProgress, SetId};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};

pub struct Loaded {
    pub map: PlayableBeatmap,
    /// The `.osu` file the map was built from, to build it again with other difficulty values.
    pub osu_bytes: Vec<u8>,
    /// "Artist - Title [Difficulty]"
    pub title: String,
    pub audio: Option<Vec<u8>>,
    /// Reads a file of the map's own folder by name (for the map's own hit sounds); `None` for `--osu`.
    pub set_files: Option<SetFiles>,
    /// The names of the files of the map's folder (for its own skin pictures); empty for `--osu`.
    pub set_names: Vec<String>,
    /// The map's creator and its background picture file (for the results screen).
    pub creator: String,
    /// The difficulty name and the set's online id (for the saved score).
    pub difficulty: String,
    pub set_id: Option<u64>,
    pub background: Option<Vec<u8>>,
}

/// See [`Loaded::set_files`].
pub type SetFiles = Box<dyn Fn(&str) -> Option<Vec<u8>>>;

/// This client's own songs folder (unpacked `.osz` sets): `%APPDATA%\osu-rs\songs`; `OSU_RS_SONGS` names another one (tests and trials).
pub fn songs_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("OSU_RS_SONGS") {
        return PathBuf::from(p);
    }
    std::env::var_os("APPDATA")
        .map(|a| PathBuf::from(a).join("osu-rs").join("songs"))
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
    let stable = stable_songs_dir(args);
    let cache = osu_library::default_cache_dir();
    // The player's own lazer database (read from a temp copy), unless an index file was named.
    let realm_err = match (&args.index, osu_library::find_lazer_data_dir()) {
        (None, Some(dir)) => match Library::open_lazer_data(&dir, &songs_dir(), cache.as_deref(), stable.as_deref()) {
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
                    eprintln!("{e}");
                }
                return Library::open_with_stable(None, &songs_dir(), cache.as_deref(), stable.as_deref())
                    .map_err(|e| format!("cannot open the songs folder: {e}"));
            }
        },
    };
    Library::open_with_stable(Some(&index), &songs_dir(), cache.as_deref(), stable.as_deref())
        .map_err(|e| format!("cannot open library ({}): {e}", index.display()))
}

/// How long a start-up scan or rater waits for the first menu frame before it starts anyway.
const START_WAIT: std::time::Duration = std::time::Duration::from_secs(20);

/// The background scan of the stable Songs folder: its progress handle and the library opened once it has found
/// something new (opened on the scan thread, so the window thread only swaps it in).
struct StableScan {
    progress: Arc<ScanProgress>,
    /// The reopened library with the menu's model of it, built on the scan thread (no menu freeze at the swap).
    fresh: Mutex<Option<(Library, osu_menu::PreparedModel)>>,
}

static SCAN: OnceLock<StableScan> = OnceLock::new();

/// Brings the stable cache file up to date on a background thread (read-only on the Songs folder). While it runs,
/// [`scan_line`] says how far it is and [`set_scan_paused`] stops it (a play is no place for disk reads). When it
/// found new or changed folders the thread opens the library again; [`take_fresh_library`] hands it over.
pub fn refresh_stable_in_background(args: &Args) {
    let (Some(songs), Some(cache)) = (stable_songs_dir(args), osu_library::default_cache_dir()) else { return };
    let progress = Arc::new(ScanProgress::new());
    if SCAN.set(StableScan { progress: Arc::clone(&progress), fresh: Mutex::new(None) }).is_err() {
        return;
    }
    let args = args.clone();
    let _ = std::thread::Builder::new().name("stable-scan".into()).spawn(move || {
        // after the first menu frame: the scan reads thousands of folders, and the window's first frame is waiting for the same disk
        crate::hub::wait_first_frame(START_WAIT);
        let t = std::time::Instant::now();
        match osu_library::refresh_stable_cache_with(&songs, &cache, &progress) {
            Ok(s) => {
                println!("stable songs: {} folders, {} read again, {} dropped, in {:.1} s", s.folders, s.rescanned, s.removed, t.elapsed().as_secs_f64());
                if s.written {
                    match open_library(&args) {
                        Ok(lib) => {
                            let model = osu_menu::PreparedModel::new(&lib);
                            if let Some(scan) = SCAN.get() {
                                *scan.fresh.lock().unwrap_or_else(|e| e.into_inner()) = Some((lib, model));
                            }
                        }
                        Err(e) => println!("stable songs: library not reopened: {e}"),
                    }
                }
            }
            Err(e) => println!("stable songs: not scanned: {e}"),
        }
    });
}

/// The menu's status line for the running scan, `None` when there is none to show (see `osu_menu::scan_line`).
pub fn scan_counts() -> Option<(usize, usize, bool)> {
    let p = &SCAN.get()?.progress;
    let (done, total) = p.counts();
    Some((done, total, p.is_finished()))
}

/// Pauses (`true`) or resumes the scan; no-op without one.
pub fn set_scan_paused(paused: bool) {
    if let Some(s) = SCAN.get() {
        s.progress.set_paused(paused);
    }
}

/// The library reopened after a scan that found changes, or after the beatmap listing imported a set, once (then `None`).
pub fn take_fresh_library() -> Option<(Library, osu_menu::PreparedModel)> {
    if let Some(scan) = SCAN.get()
        && let Some(f) = scan.fresh.lock().unwrap_or_else(|e| e.into_inner()).take()
    {
        return Some(f);
    }
    IMPORTED.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// The library reopened after the beatmap listing imported a set (see [`reopen_in_background`]).
static IMPORTED: Mutex<Option<(Library, osu_menu::PreparedModel)>> = Mutex::new(None);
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
            match open_library(&args) {
                Ok(lib) => {
                    let model = osu_menu::PreparedModel::new(&lib);
                    *IMPORTED.lock().unwrap_or_else(|e| e.into_inner()) = Some((lib, model));
                }
                Err(e) => println!("beatmap listing: library not reopened: {e}"),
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
        println!("{:>3}. {} - {} [{}] {}", n + 1, set.artist, set.title, d.name, stars);
    }
    if hits.len() > 30 {
        println!("... {} more", hits.len() - 30);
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
        let map = load_playable(&bytes, &args.mods).map_err(|e| format!("cannot load map: {e}"))?;
        if with_audio {
            return Err("--osu has no audio; use it with --png or --png-dir".into());
        }
        let (set_files, set_names) = match &args.osu_set_dir {
            Some(dir) => folder_set(dir)?,
            None => (None, Vec::new()),
        };
        return Ok(Some(Loaded { map, osu_bytes: bytes, title: "file".into(), audio: None, set_files, set_names, creator: String::new(), difficulty: String::new(), set_id: None, background: None }));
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
    let set_id = r.set;
    let bytes = lib.read_osu(r).map_err(|e| e.to_string())?;
    let map = load_playable(&bytes, &args.mods).map_err(|e| format!("cannot load map: {e}"))?;
    let (set, d) = lib.difficulty(r).ok_or("bad library id")?;
    let title = format!("{} - {} [{}]", set.artist, set.title, d.name);
    let audio = if with_audio {
        Some(lib.read_file(set_id, &d.audio_file).map_err(|e| format!("cannot read audio {:?}: {e}", d.audio_file))?)
    } else {
        None
    };
    println!("playing: {title}  ({} objects, mods [{}])", map.objects.len(), args.mods.codes().join("+"));
    let creator = set.creator.clone();
    let (difficulty, online_id) = (d.name.clone(), set.online_id);
    let background = if d.background_file.is_empty() { None } else { lib.read_file(set_id, &d.background_file).ok() };
    let set_names = lib.file_names(set_id).unwrap_or_default();
    let set_files: SetFiles = Box::new(move |name| lib.read_file(set_id, name).ok());
    Ok(Loaded { map, osu_bytes: bytes, title, audio, set_files: Some(set_files), set_names, creator, difficulty, set_id: online_id, background })
}
