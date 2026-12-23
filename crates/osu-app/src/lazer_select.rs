//! lazer's song select (`osu_lazer::song_select`) in the menu window: the host side of its feed.
//!
//! Under Presentation=Lazer the menu window shows lazer's `SoloSongSelect`; Presentation=Stable keeps `osu-menu`'s list. The stable `Menu`
//! stays alive in both modes: it holds the practice options (speed, Easy, Hard Rock, Hidden, AR/CS/OD/HP) and draws the mods overlay,
//! which lazer's mod select (`ModSelectOverlay`) is not ported for.
//!
//! The pieces here: the library as `SetInfo`s ([`sets_of`]), the numbers of a beatmap file (`parse_header` and the timing points), the
//! music beat for the carousel's pulsing ([`BeatTracker`]), the picture behind the screen ([`Background`]) and the UI samples
//! ([`SampleBank`]).

use osu_audio::{AudioEngine, SampleId};
use osu_core::Text;
use osu_library::{DifficultyRef, Library, SetId, Source};
use osu_lazer::song_select::background::{self, BlurAnimation, Crossfade};
use osu_lazer::song_select::data::{DifficultyInfo, OnlineStatus, SetInfo};
use osu_lazer::song_select::host::{HostEvent, HostKey, HostSample, SongSelectHost};
use osu_lazer::song_select::options_popover::{OptionsBeatmap, OptionsCaps};
use osu_lazer::song_select::screen::{MapNumbers, ScreenEvent};
use osu_render::{Blend, BufferedBegin, Corners, FontStore, PictureId, Renderer, Scene, UiQuad, UiTexture};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

/// Which items of the Options popover do something here. Play, clear scores and manage collections work offline (the dialog edits
/// osu-rs's own collections). Delete is limited to our own imports. Hide, edit (no editor), details and copy link (online), mark
/// as played (it writes lazer's database): disabled, as lazer shows an item that is not available.
const OPTIONS_CAPS: OptionsCaps = OptionsCaps { manage_collections: true, delete: false, play: true, edit: false, details: false, copy_link: false, mark_played: false, clear_scores: false, hide: false };

/// The number row's key, for the Options popover (`1` to `9` press its items).
pub fn popover_host_key(code: winit::keyboard::KeyCode) -> Option<HostKey> {
    use winit::keyboard::KeyCode as K;
    let n = match code {
        K::Digit1 | K::Numpad1 => 1,
        K::Digit2 | K::Numpad2 => 2,
        K::Digit3 | K::Numpad3 => 3,
        K::Digit4 | K::Numpad4 => 4,
        K::Digit5 | K::Numpad5 => 5,
        K::Digit6 | K::Numpad6 => 6,
        K::Digit7 | K::Numpad7 => 7,
        K::Digit8 | K::Numpad8 => 8,
        K::Digit9 | K::Numpad9 => 9,
        _ => return None,
    };
    Some(HostKey::Digit(n))
}

/// Whether the menu window shows lazer's song select.
pub fn wanted() -> bool {
    crate::settings::presentation() == crate::settings::Presentation::Lazer
}

/// Reads lazer's Torus fonts (what song select's text uses). Runs on a thread while the window opens.
pub fn read_fonts(assets: &Path) -> Result<FontStore, String> {
    osu_lazer::main_menu::events::try_load_fonts(assets)
}

/// The library as song select's sets: set `i` of the library is set `i` of the carousel and difficulty `j` is difficulty `j`, so a carousel
/// id is a library id.
// shortcut: the library has no ranked status or dates besides `date_added`; those read as their defaults.
// AR/CS/OD/HP come from the library for every difficulty (lazer's stored `BeatmapDifficulty`, or the `.osu` header for imported and stable sets), so filters on them
// (`ar>9`) see the real numbers before any difficulty is selected.
pub fn sets_of(lib: &Library) -> Vec<SetInfo> {
    let own = crate::maintenance::maintenance_songs_root().ok();
    lib.sets()
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let mut set = SetInfo::new(i as u64, s.title.clone(), s.artist.clone(), s.creator.clone());
            set.can_delete = s.imported_dir().and_then(Path::parent).is_some_and(|p| Some(p) == own.as_deref());
            // An original identical to the romanisation needs no second copy: `preferred_text` falls back to the
            // romanised side when the original is empty, and the search fields already carry the romanised text, so
            // display and `title=`/`artist=` filters read the same (the differing original is kept, as before).
            set.title_unicode = if s.title_unicode == s.title { Text::default() } else { s.title_unicode.clone() };
            set.artist_unicode = if s.artist_unicode == s.artist { Text::default() } else { s.artist_unicode.clone() };
            set.online_id = s.online_id.map_or(-1, |o| o as i32);
            set.date_added_ms = s.date_added_ms.unwrap_or(0);
            // lazer: BeatmapMetadata.Tags, Source and UserTags: what the search and `tag=` / `source=` filters read
            set.tags = s.tags.clone();
            set.source = s.song_source.clone();
            set.user_tags = s.user_tags.clone();
            set.status = match s.source {
                Source::Lazer | Source::Imported | Source::Stable => OnlineStatus::None,
            };
            set.difficulties = s
                .difficulties
                .iter()
                .map(|d| DifficultyInfo {
                    name: d.name.clone(),
                    star_rating: d.star_rating.unwrap_or(0.0),
                    length_ms: d.length_ms,
                    bpm: d.bpm,
                    approach_rate: d.approach_rate,
                    drain_rate: d.drain_rate,
                    circle_size: d.circle_size,
                    overall_difficulty: d.overall_difficulty,
                    md5: d.md5.clone().unwrap_or_default(),
                    last_played_ms: d.last_played_ms,
                    background_file: d.background_file.clone(),
                    ..DifficultyInfo::default()
                })
                .collect();
            set
        })
        .collect()
}

/// The library's collections as the song select dropdown lists them (read from lazer's index; the library is read-only here).
pub fn collections_of(lib: &Library) -> Vec<osu_lazer::song_select::data::CollectionInfo> {
    lib.collections().iter().map(|c| osu_lazer::song_select::data::CollectionInfo { id: c.id.clone(), name: c.name.clone(), md5s: c.md5s.clone() }).collect()
}

/// [`current_collections`] in the library's own collection type, for the stable-look song select
/// (`osu-menu` knows nothing of this app: the merged list is passed in, never read there).
pub(crate) fn library_collections(lib: &Library) -> Vec<osu_library::Collection> {
    current_collections(lib)
        .into_iter()
        .map(|c| osu_library::Collection { id: c.id, name: c.name, md5s: c.md5s })
        .collect()
}

pub(crate) fn current_collections(lib: &Library) -> Vec<osu_lazer::song_select::data::CollectionInfo> {
    use crate::own_collections::{applied, load_own, load_deleted};
    // lazers collections with stable's merged in by name (the stable collections read at startup; empty until
    // that read lands, and the version bump then makes an open screen re-read this list), then osu-rs own
    // creations, renames and deletions over them by ID. This is the one list the collection filter, the manage
    // dialog, the panel menu and the results screen's collection button all read.
    let base = crate::stable_collections::base_collections(&collections_of(lib), &crate::stable_collections::cached());
    applied(&base, &load_own(), &load_deleted())
}

/// The immutable, library-derived data of lazer's song select, made as a whole so a background thread can build it
/// beside the library open (which already builds the stable menu's model of the same library there) and the window
/// thread only hands it to the carousel: [`sets_of`] clones every set's and difficulty's strings (~82k difficulties
/// on the player's library), and making them at `prebuild_lazer` / a library swap put that clone walk back on the
/// window thread. Made only for the library it was prepared from; `for_library` refuses any other
/// (including a different library with the same number of sets), and the callers fall back to making it on the spot, exactly as before.
pub struct PreparedSelect {
    source: Arc<Library>,
    sets: Vec<SetInfo>,
    /// Lazer's collections with stable's merged in by name and osu-rs's own over them, its deletions left out
    /// (as `LazerSelect::new` fed them), read when this was made.
    collections: Vec<osu_lazer::song_select::data::CollectionInfo>,
    /// `own_collections::own_version` captured BEFORE the own/deleted files were read above: an external change
    /// (Maintenance's bulk delete) landing while they were read then still mismatches the screen's seen version,
    /// and its per-frame check re-reads the files, instead of the stale list being taken as current.
    collections_version: u64,
}

impl PreparedSelect {
    /// Makes the song-select data of `lib` (the sets and the applied collections). Run on the thread that opens
    /// the library, never on the window thread.
    pub fn prepare(lib: &Arc<Library>) -> PreparedSelect {
        let collections_version = crate::own_collections::own_version();
        let collections = current_collections(lib);
        PreparedSelect { source: Arc::clone(lib), sets: sets_of(lib), collections, collections_version }
    }

    fn for_library(self, lib: &Arc<Library>) -> Option<PreparedSelect> {
        Arc::ptr_eq(&self.source, lib).then_some(self)
    }
}

/// One uninherited timing point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    pub time: f64,
    pub beat_length: f64,
    pub meter: i32,
}

/// The `[TimingPoints]` of a `.osu` file that start a beat grid (uninherited points).
pub fn parse_timing(osu: &[u8]) -> Vec<Timing> {
    let mut out = Vec::new();
    crate::lazer_menu::read_menu_points(osu, |time, beat_length, meter, _| {
        out.push(Timing { time, beat_length, meter });
    }, |_| {});
    out.sort_by(|a, b| a.time.total_cmp(&b.time));
    out
}

/// Tells when the track enters a new beat, as `BeatSyncedContainer.Update` does.
///
/// lazer: osu.Game/Graphics/Containers/BeatSyncedContainer.cs BeatSyncedContainer.Update (`beatIndex = (int)Math.Floor((currentTrackTime -
/// timingPoint.Time) / beatLength)`, a new beat when the index or the timing point changed)
#[derive(Default, Debug)]
pub struct BeatTracker {
    last: Option<(usize, i64)>,
}

impl BeatTracker {
    pub fn reset(&mut self) {
        self.last = None;
    }

    /// `(beat index, beat length, beats per bar)` when `track_ms` is in a beat the tracker has not reported.
    pub fn update(&mut self, timing: &[Timing], track_ms: f64) -> Option<(i32, f64, i32)> {
        if timing.is_empty() {
            return None;
        }
        // the active point: the last one that started, else the first
        let i = timing.iter().rposition(|t| t.time <= track_ms).unwrap_or(0);
        let tp = timing[i];
        let beat = ((track_ms - tp.time) / tp.beat_length).floor() as i64;
        if self.last == Some((i, beat)) {
            return None;
        }
        self.last = Some((i, beat));
        Some((beat as i32, tp.beat_length, tp.meter))
    }
}

type MenuPoints = (Vec<osu_lazer::main_menu::TimingPoint>, Vec<osu_lazer::main_menu::EffectPoint>);

fn carousel_timing(points: &MenuPoints) -> Vec<Timing> {
    points.0.iter().map(|p| Timing { time: p.time, beat_length: p.beat_length, meter: p.numerator }).collect()
}

/// What the wedge reads from the file of the selected difficulty, and its timing points for the beat.
struct MapRead {
    timing: Vec<Timing>,
    logo_points: Option<MenuPoints>,
    of: Option<(u32, u16)>,
    /// AR, CS, OD and HP of `of`
    numbers: Option<MapNumbers>,
    max_combo: Option<u32>,
    md5: Option<Rc<str>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct MapFileStamp(u64, std::time::SystemTime);

impl MapFileStamp {
    fn read(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        Some(Self(meta.len(), meta.modified().ok()?))
    }
}

#[derive(Clone)]
struct SelectionDetails {
    numbers: MapNumbers,
    points: MenuPoints,
    max_combo: Option<u32>,
}

/// One computed selection revision, keyed in [`SelectionCache`] by the path it was read from and the
/// stamp of that read: a later selection of the same path at the same stamp is served from here only
/// after its bytes hash to the same md5 again (see `SelectionInner::load`), so an edit that keeps the
/// file's size and time still misses.
struct CachedSelection {
    md5: String,
    stamp: MapFileStamp,
    details: SelectionDetails,
}

/// Completed selection computations, by path. Bounded like the cache it replaces: at the cap the whole
/// cache is dropped (a miss then recomputes on the worker).
#[derive(Default)]
struct SelectionCache {
    by_path: HashMap<PathBuf, CachedSelection>,
}

impl SelectionCache {
    fn get(&self, path: &Path, stamp: MapFileStamp) -> Option<&CachedSelection> {
        self.by_path.get(path).filter(|c| c.stamp == stamp)
    }

    fn insert(&mut self, path: &Path, md5: String, stamp: MapFileStamp, details: SelectionDetails) {
        if self.by_path.len() >= 128 && !self.by_path.contains_key(path) {
            self.by_path.clear();
        }
        self.by_path.insert(path.to_path_buf(), CachedSelection { md5, stamp, details });
    }

    /// The selection details of `path`, computing them on the spot (the worker's `compute_selection`,
    /// then cached) or taking the cached revision after re-hashing the file at its stamp. Only the
    /// no-worker fallback and tests call this: the window thread never parses or simulates a map.
    fn read(&mut self, path: &Path) -> Option<(String, SelectionDetails)> {
        let stamp = MapFileStamp::read(path)?;
        if let Some(c) = self.get(path, stamp)
            && md5_at_stamp(path, stamp).as_deref() == Some(c.md5.as_str())
        {
            return Some((c.md5.clone(), c.details.clone()));
        }
        let (md5, stamp, details) = compute_selection(path)?;
        self.insert(path, md5.clone(), stamp, details.clone());
        Some((md5, details))
    }
}

/// The bytes of `path` and the stamp they were read at, unless the file changed during the read.
fn read_stable(path: &Path) -> Option<(MapFileStamp, Vec<u8>)> {
    let stamp = MapFileStamp::read(path)?;
    let bytes = std::fs::read(path).ok()?;
    (MapFileStamp::read(path) == Some(stamp)).then_some((stamp, bytes))
}

/// The md5 of `path`'s bytes, unless the file changed during the read or since `stamp`.
fn md5_at_stamp(path: &Path, stamp: MapFileStamp) -> Option<String> {
    let (at, bytes) = read_stable(path)?;
    (at == stamp).then(|| osu_core::golden::md5_hex(&bytes))
}

/// The heavy half of a selection: parse the map (`load_playable`, or the header alone when it does not
/// parse), count its objects, simulate it for the maximum combo and read its timing points. Runs on
/// the selection worker; the window thread only ever hashes the file to validate a cached revision.
fn compute_selection(path: &Path) -> Option<(String, MapFileStamp, SelectionDetails)> {
    let (stamp, bytes) = read_stable(path)?;
    let md5 = osu_core::golden::md5_hex(&bytes);
    let (numbers, max_combo) = match osu_core::load_playable(&bytes, &osu_core::Mods::default()) {
        Ok(map) => {
            use osu_core::HitObjectKind;
            let d = map.original_difficulty;
            let mut numbers = MapNumbers { approach_rate: d.ar, circle_size: d.cs, overall_difficulty: d.od, drain_rate: d.hp, circles: 0, sliders: 0, spinners: 0 };
            for obj in &map.objects {
                match obj.kind {
                    HitObjectKind::Circle => numbers.circles += 1,
                    HitObjectKind::Slider(_) => numbers.sliders += 1,
                    HitObjectKind::Spinner(_) => numbers.spinners += 1,
                }
            }
            (numbers, Some(osu_judge::ScoreSetup::simulate(&map).maximum_combo))
        }
        Err(_) => {
            let h = osu_menu::parse_header(&bytes, true);
            (MapNumbers { approach_rate: h.ar, circle_size: h.cs, overall_difficulty: h.od, drain_rate: h.hp, circles: h.circles, sliders: h.sliders, spinners: h.spinners }, None)
        }
    };
    Some((md5, stamp, SelectionDetails { numbers, points: crate::lazer_menu::parse_control_points(&bytes), max_combo }))
}

/// One selection computation wanted by the window thread.
struct SelectionJob {
    generation: u64,
    path: PathBuf,
}

struct SelectionDone {
    generation: u64,
    path: PathBuf,
    result: Option<(String, MapFileStamp, SelectionDetails)>,
}

/// The selection request in flight, if any.
struct SelectionPending {
    generation: u64,
    sel: (u32, u16),
    path: PathBuf,
    /// The revision asked for; `None`: whichever the worker finds.
    stamp: Option<MapFileStamp>,
}

/// The window-thread half of the selection loader: the cache, the request in flight and the channel
/// to the worker that parses and simulates maps (the `Background` pattern: one worker, its queue
/// drained to the newest job, a shared generation so work superseded while queued or running is
/// never applied). Shared with the host's `load_map` closure, which resolves the path through the
/// library held here (swapped with the screen's library in `replace_library_prepared`).
struct SelectionInner {
    cache: SelectionCache,
    pending: Option<SelectionPending>,
    generation: u64,
    latest: Arc<AtomicU64>,
    lib: Arc<Library>,
    map: Rc<RefCell<MapRead>>,
    tx: Sender<SelectionJob>,
    done_rx: Receiver<SelectionDone>,
    /// an applied revision whose wedge has not been refreshed with it yet (the next `pump_selection`)
    wedge_refresh: Option<(u32, u16)>,
    /// false only when the worker thread could not be spawned: `load` then computes on the spot
    worker_alive: bool,
}

impl SelectionInner {
    fn new(lib: Arc<Library>, map: Rc<RefCell<MapRead>>) -> Rc<RefCell<SelectionInner>> {
        let (tx, jobs) = channel::<SelectionJob>();
        let (done_tx, done_rx) = channel::<SelectionDone>();
        let latest = Arc::new(AtomicU64::new(0));
        let worker = {
            let latest = Arc::clone(&latest);
            std::thread::Builder::new()
                .name("osu-rs song select map".into())
                .spawn(move || {
                    while let Ok(mut job) = jobs.recv() {
                        // rapid selection changes coalesce to the newest request
                        while let Ok(newer) = jobs.try_recv() {
                            job = newer;
                        }
                        if latest.load(Ordering::Acquire) != job.generation {
                            continue;
                        }
                        let result = compute_selection(&job.path);
                        if done_tx.send(SelectionDone { generation: job.generation, path: job.path, result }).is_err() {
                            return;
                        }
                    }
                })
        };
        Rc::new(RefCell::new(SelectionInner { cache: SelectionCache::default(), pending: None, generation: 0, latest, lib, map, tx, done_rx, wedge_refresh: None, worker_alive: worker.is_ok() }))
    }

    /// A new generation: work asked for under the old one is stale whenever it finishes.
    fn invalidate(&mut self) {
        self.generation += 1;
        self.latest.store(self.generation, Ordering::Release);
        self.pending = None;
        self.wedge_refresh = None;
    }

    fn set_library(&mut self, lib: Arc<Library>) {
        self.lib = lib;
        self.invalidate();
    }

    fn schedule(&mut self, sel: (u32, u16), path: &Path, stamp: Option<MapFileStamp>) {
        self.generation += 1;
        self.latest.store(self.generation, Ordering::Release);
        self.pending = Some(SelectionPending { generation: self.generation, sel, path: path.to_path_buf(), stamp });
        let _ = self.tx.send(SelectionJob { generation: self.generation, path: path.to_path_buf() });
    }

    /// Takes finished computations off the channel: every one is cached under its path and revision
    /// (a superseded selection may be revisited), but only the request still in flight is applied to
    /// the map the wedge, beat and scores read, and only if the file still hashes to the revision
    /// the worker read (an edit in between asks for the new revision). Returns the applied selection.
    fn drain(&mut self) -> Option<(u32, u16)> {
        let mut applied = None;
        while let Ok(done) = self.done_rx.try_recv() {
            if let Some((md5, stamp, details)) = &done.result {
                self.cache.insert(&done.path, md5.clone(), *stamp, details.clone());
            }
            let Some(pending) = self.pending.as_ref() else { continue };
            if pending.generation != done.generation || pending.path != done.path {
                continue;
            }
            let (sel, path, asked) = (pending.sel, pending.path.clone(), pending.stamp);
            self.pending = None;
            let Some((md5, at, details)) = done.result else { continue };
            if self.map.borrow().of != Some(sel) {
                continue;
            }
            let stamp = asked.unwrap_or(at);
            let changed = at != stamp || md5_at_stamp(&path, stamp).as_deref() != Some(md5.as_str());
            if changed && let Some(now) = MapFileStamp::read(&path) {
                self.schedule(sel, &path, Some(now));
                continue;
            }
            if changed {
                continue;
            }
            {
                let mut m = self.map.borrow_mut();
                m.timing = carousel_timing(&details.points);
                m.logo_points = Some(details.points);
                m.numbers = Some(details.numbers);
                m.max_combo = details.max_combo;
                m.md5 = Some(md5.into());
            }
            self.wedge_refresh = Some(sel);
            applied = Some(sel);
        }
        applied
    }

    /// `screen.load_map`: the file of difficulty `(s, d)` gives the wedge its numbers. A cached
    /// revision whose bytes still hash to its md5 is applied at once (the selection revisits, the
    /// stars refresh and a reread of an unchanged file pay only a stat, a read and a hash, never a
    /// parse); anything else is asked of the worker and `None` is returned, so the wedge shows the
    /// library's numbers until `drain` applies the answer and `pump_selection` refreshes it.
    fn load(&mut self, s: u32, d: u16) -> Option<MapNumbers> {
        let sel = (s, d);
        // The worker result was revalidated immediately before this wedge refresh.
        if self.wedge_refresh.take() == Some(sel) && self.map.borrow().of == Some(sel) {
            return self.map.borrow().numbers;
        }
        {
            let mut m = self.map.borrow_mut();
            m.of = Some(sel);
            m.timing.clear();
            m.logo_points = Some(MenuPoints::default());
            m.numbers = None;
            m.max_combo = None;
            m.md5 = None;
        }
        self.wedge_refresh = None;
        let r = DifficultyRef { set: SetId(s as usize), index: d as usize };
        let Some(path) = self.lib.osu_path(r).ok() else {
            self.invalidate();
            return None;
        };
        // A map not read before goes to the worker without a look at its file here: on a hard disk that look alone took 40 ms, and
        // 480 ms at the first start after boot, with the window waiting.
        if self.worker_alive && !self.cache.by_path.contains_key(&path) {
            if self.pending.as_ref().is_none_or(|p| p.sel != sel || p.path != path) {
                self.schedule(sel, &path, None);
            }
            return None;
        }
        let Some(stamp) = MapFileStamp::read(&path) else {
            self.invalidate();
            return None;
        };
        let hit = self.cache.get(&path, stamp).and_then(|c| (md5_at_stamp(&path, stamp).as_deref() == Some(c.md5.as_str())).then(|| (c.md5.clone(), c.details.clone())));
        if let Some((md5, details)) = hit {
            self.invalidate();
            let mut m = self.map.borrow_mut();
            m.timing = carousel_timing(&details.points);
            m.logo_points = Some(details.points);
            m.numbers = Some(details.numbers);
            m.max_combo = details.max_combo;
            m.md5 = Some(md5.into());
            return m.numbers;
        }
        if self.pending.as_ref().is_some_and(|p| p.sel == sel && p.path == path && p.stamp == Some(stamp)) {
            return None;
        }
        if !self.worker_alive {
            // no worker could be spawned: the old synchronous read, cache included
            match self.cache.read(&path) {
                Some((md5, details)) => {
                    self.invalidate();
                    let mut m = self.map.borrow_mut();
                    m.timing = carousel_timing(&details.points);
                    m.logo_points = Some(details.points);
                    m.numbers = Some(details.numbers);
                    m.max_combo = details.max_combo;
                    m.md5 = Some(md5.into());
                    return m.numbers;
                }
                None => {
                    self.invalidate();
                    return None;
                }
            }
        }
        self.schedule(sel, &path, Some(stamp));
        None
    }
}

/// The ids of the buffered containers of the two backgrounds (two slots each).
const BG_BUFFER_ID: u64 = 0x4247_5345_4c00_0000;

struct BgJob {
    id: u64,
    lib: Arc<Library>,
    set: SetId,
    file: String,
}

/// A picture file decoded: straight RGBA at the file's own size (cut down only past `MAX_PICTURE_SIDE`).
struct Decoded {
    rgba: Vec<u8>,
    size: [u32; 2],
    cover: Cover,
}

struct Cover {
    md5: String,
    pixels: Vec<u8>,
}

struct BgDone {
    id: u64,
    picture: Option<Decoded>,
}

/// A picture on the GPU (`Renderer::create_picture`) and its size.
struct Picture {
    id: PictureId,
    size: [u32; 2],
}

impl Picture {
    /// lazer: Background.cs Background.BlurTo and Sprite.FillMode.Fill. Tint
    /// the cached result so the dim and fade do not invalidate the blur.
    /// `stack`: lazer's background screen stack around it; `None` fills the window (a lone `Background`).
    fn draw(&self, scene: &mut Scene, [w, h]: [f32; 2], colour: [f32; 4], sigma: f32, buffer_id: u64, stack: Option<&background::BackgroundStack>) {
        let (scale, fb_sigma) = background::frame_buffer_blur(sigma);
        let radius = osu_ui::tree::blur_kernel_size(fb_sigma);
        let [x, y, rw, rh] = stack.map_or([0.0, 0.0, w, h], |s| s.rect([w, h]));
        let rect = Corners { tl: [x, y], tr: [x + rw, y], bl: [x, y + rh], br: [x + rw, y + rh] };
        let [pw, ph] = self.size.map(|v| v as f32);
        // `FillMode.Fill`: the picture covers the window, cut at the sides that overflow
        let k = (w / pw).max(h / ph);
        let (vis_w, vis_h) = (w / k, h / k);
        let buffered = radius > 0;
        // inside the container the picture is drawn plain; the container's colour (the fade and the dim) is applied when it is drawn
        let mut q = UiQuad::new(UiTexture::Picture(self.id), rect, Corners::splat(if buffered { [1.0; 4] } else { colour }));
        q.texture_rect = Some([(pw - vis_w) / 2.0 / pw, (ph - vis_h) / 2.0 / ph, vis_w / pw, vis_h / ph]);
        q.blend = Blend::Alpha;
        if buffered {
            // lazer: Background.BlurTo's `BufferedContainer(cachedFrameBuffer: true)`, `FrameBufferScale = blurScale`,
            // `BlurSigma = sigma * blurScale`
            scene.buffered_begin(&BufferedBegin {
                id: buffer_id,
                rect: [x, y, rw, rh],
                background: [0.0; 4],
                frame_buffer_scale: [scale; 2],
                blur_sigma: [fb_sigma; 2],
                blur_radius: [radius; 2],
                blur_rotation: 0.0,
                grayscale: 0.0,
                draw_original: false,
                effect_in_front: false,
                colour: Corners::splat(colour),
                blend: Blend::Alpha,
                effect_colour: Corners::splat(colour),
                effect_blend: Blend::Alpha,
                cached: true,
            });
            scene.ui_quad(&q);
            scene.buffered_end();
        } else {
            scene.ui_quad(&q);
        }
    }
}

/// lazer: `OsuScreenStack.setParallax` under `Player`
const PLAY_PARALLAX: f32 = background::DEFAULT_PARALLAX_AMOUNT * background::PLAYER_PARALLAX;

/// The player uses the same GPU filter as song select. Its picture survives
/// practice restarts and is returned to the renderer when the play detaches.
pub(crate) struct PlayBackground {
    picture: Picture,
    blur: BlurAnimation,
    last: std::time::Instant,
    stack: background::BackgroundStack,
}

impl PlayBackground {
    pub(crate) fn upload(host: &mut Renderer, bytes: &[u8], size: [u32; 2], initial: f32) -> Option<Self> {
        let id = host.create_picture(bytes, size[0], size[1])?;
        let mut blur = BlurAnimation::default();
        blur.set_target(initial);
        Some(Self { picture: Picture { id, size }, blur, last: std::time::Instant::now(), stack: background::BackgroundStack::settled(PLAY_PARALLAX) })
    }

    // lazer: BackgroundScreenBeatmap.cs DimmableBackground.UpdateVisuals
    pub(crate) fn current_blur(&self) -> f32 {
        let mut blur = self.blur;
        blur.advance(self.last.elapsed().as_secs_f64() * 1000.0);
        blur.value()
    }

    pub(crate) fn release(self, host: &mut Renderer) {
        host.remove_picture(self.picture.id);
    }

    // lazer: BackgroundScreenBeatmap.DimmableBackground.UpdateVisuals
    // The background is on the screen clock. Pausing, seeking or changing the
    // track rate must not stop, restart or accelerate a settings transition.
    pub(crate) fn draw(&mut self, scene: &mut Scene, window: [f32; 2], bright: f32, user_blur: f32, cinema: bool) {
        const PLAY_BUFFER_ID: u64 = 0x4247_504c_4159_0000;
        let now = std::time::Instant::now();
        let elapsed = (now - self.last).as_secs_f64() * 1000.0;
        self.blur.advance(elapsed);
        if crate::settings::presentation() == crate::settings::Presentation::Lazer {
            let pointer = crate::hub::pointer();
            self.stack.update(PLAY_PARALLAX, (pointer != [-1.0; 2]).then_some(pointer), window, elapsed);
        }
        self.last = now;
        self.blur.set_target(background::blur_target(0.0, user_blur, cinema));
        let sigma = if cinema { 0.0 } else { self.blur.value() };
        self.picture.draw(scene, window, [bright, bright, bright, 1.0], sigma, PLAY_BUFFER_ID, Some(&self.stack));
    }
}

/// The picture behind the screen (lazer: `BackgroundScreenBeatmap` and its `Background`): read and decoded on a worker thread, kept in
/// renderer pictures at the size of the file, and drawn at the window's size with `FillMode.Fill`; blurred, it is drawn
/// through the `BufferedContainer` lazer puts it in (`Background.BlurTo`): a frame buffer scaled down by `calculateBlurDownscale` and
/// the two passes of `sh_Blur`, on the GPU.
struct Background {
    tx: Option<Sender<BgJob>>,
    rx: Receiver<BgDone>,
    latest: Arc<AtomicU64>,
    next_id: u64,
    slots: Vec<Option<Picture>>,
    fade: Crossfade,
    /// the request in flight and what was last shown, as `(set, file)`
    asked: Option<(usize, String)>,
    shown: Option<(usize, String)>,
    cover: Option<((usize, String), Cover)>,
    asked_id: u64,
    /// `Background.BlurTo`'s sigma, which moves to what the screen on top wants
    blur: BlurAnimation,
    /// the first ID of the pictures' buffered containers
    buffer_id: u64,
}

/// The longest side a picture is kept at: a bigger one is cut down while it is decoded (a window shows at most its own size, and the
/// GPU copy of a 16K picture would take a gigabyte).
///
/// shortcut: lazer keeps the file's size (`LargeTextureStore`, which also cuts down to the device's maximum); a window bigger than
/// this (4K and over) would show a softer picture. Upgrade by raising it when a bigger window is common.
const MAX_PICTURE_SIDE: u32 = 4096;

impl Background {
    fn new(buffer_id: u64) -> Background {
        let (tx, jobs) = channel::<BgJob>();
        let (done_tx, rx) = channel::<BgDone>();
        let latest = Arc::new(AtomicU64::new(0));
        let l = Arc::clone(&latest);
        std::thread::Builder::new()
            .name("osu-rs song select picture".into())
            .spawn(move || {
                while let Ok(mut job) = jobs.recv() {
                    while let Ok(newer) = jobs.try_recv() {
                        job = newer;
                    }
                    if l.load(Ordering::Acquire) != job.id {
                        continue;
                    }
                    let picture = job.lib.read_file(job.set, &job.file).ok().and_then(|b| decode_background(&b));
                    if done_tx.send(BgDone { id: job.id, picture }).is_err() {
                        return;
                    }
                }
            })
            .ok();
        Background { tx: Some(tx), rx, latest, next_id: 0, slots: vec![None, None], fade: Crossfade::default(), asked: None, shown: None, cover: None, asked_id: 0, blur: BlurAnimation::default(), buffer_id }
    }

    /// The screen on top wants the picture blurred by `sigma` (lazer: `BackgroundScreenBeatmap.BlurAmount`).
    fn set_blur(&mut self, sigma: f32) {
        self.blur.set_target(sigma);
    }

    fn cover_pixels(&self, set: SetId, file: &str, bytes: &[u8]) -> Option<Vec<u8>> {
        let ((cached_set, cached_file), cover) = self.cover.as_ref()?;
        (*cached_set == set.0 && cached_file == file && cover.md5 == osu_core::golden::md5_hex(bytes)).then(|| cover.pixels.clone())
    }

    /// The picture of the set's difficulty `d` is wanted (`BackgroundScreenBeatmap`).
    fn want(&mut self, lib: &Arc<Library>, s: u32, d: u16) {
        let Some((set, diff)) = lib.difficulty(DifficultyRef { set: SetId(s as usize), index: d as usize }) else { return };
        // the difficulty's picture, else the first picture of the set
        let file = if diff.background_file.is_empty() { set.difficulties.iter().map(|x| x.background_file.as_str()).find(|f| !f.is_empty()).unwrap_or("").to_string() } else { diff.background_file.to_string() };
        let key = (s as usize, file.clone());
        if self.shown.as_ref() == Some(&key) || self.asked.as_ref() == Some(&key) {
            return;
        }
        if file.is_empty() {
            self.next_id += 1;
            self.latest.store(self.next_id, Ordering::Release);
            self.asked_id = self.next_id;
            self.fade.fade_out();
            self.shown = Some(key);
            self.asked = None;
            return;
        }
        self.next_id += 1;
        self.latest.store(self.next_id, Ordering::Release);
        self.asked_id = self.next_id;
        self.asked = Some(key);
        if let Some(tx) = &self.tx {
            let _ = tx.send(BgJob { id: self.next_id, lib: Arc::clone(lib), set: SetId(s as usize), file });
        }
    }

    // lazer: BackgroundScreenBeatmap.cs switchBackground
    fn show_fading_in(&mut self, host: &mut Renderer, rgba: &[u8], size: [u32; 2]) {
        let Some(id) = host.create_picture(rgba, size[0], size[1]) else { return };
        let slot = self.fade.show_new();
        if let Some(old) = self.slots[slot].replace(Picture { id, size }) {
            host.remove_picture(old.id);
        }
        self.shown = Some((usize::MAX, String::new()));
    }

    /// Uploads a finished picture (one per frame) and advances the cross-fade and the blur.
    /// Only uploads when a finished picture has actually arrived.
    fn pump_host(&mut self, host: &mut Renderer, dt_ms: f64) {
        self.fade.advance(dt_ms);
        while let Ok(done) = self.rx.try_recv() {
            if done.id != self.asked_id {
                continue;
            }
            let key = self.asked.take();
            let Some(px) = done.picture else {
                self.shown = key;
                self.fade.fade_out();
                continue;
            };
            self.cover = key.clone().map(|key| (key, px.cover));
            let id = host.create_picture(&px.rgba, px.size[0], px.size[1]);
            let Some(id) = id else {
                self.shown = key;
                self.fade.fade_out();
                continue;
            };
            let slot = self.fade.show_new();
            if slot == self.slots.len() {
                self.slots.push(None);
            }
            if let Some(old) = self.slots[slot].replace(Picture { id, size: px.size }) {
                host.remove_picture(old.id);
            }
            self.shown = key;
            break;
        }
        self.blur.advance(dt_ms);
        // A picture no layer draws any more (the one the new one faded in over) is freed: its texture is a window-sized
        // 8 to 14 MB. The next upload goes to that slot, so nothing visible changes.
        for slot in 0..self.slots.len() {
            if self.fade.is_idle(slot)
                && let Some(old) = self.slots[slot].take()
            {
                host.remove_picture(old.id);
            }
        }
    }

    /// The picture under the screen, dimmed (`UserDimContainer`), covering a window of `w` x `h`.
    fn draw(&self, scene: &mut Scene, w: f32, h: f32, stack: Option<&background::BackgroundStack>) {
        self.draw_with(scene, w, h, background::brightness(), stack);
    }

    /// The picture at colour `b` (a grey level) instead of the song select's dim.
    fn draw_with(&self, scene: &mut Scene, w: f32, h: f32, b: f32, stack: Option<&background::BackgroundStack>) {
        scene.set_window_space(true);
        scene.rect([0.0, 0.0], [w, h], [0.0, 0.0, 0.0, 1.0]);
        let sigma = self.blur.value();
        for (slot, alpha) in self.fade.layers() {
            let Some(pic) = &self.slots[slot] else { continue };
            pic.draw(scene, [w, h], [b, b, b, alpha], sigma, self.buffer_id + slot as u64, stack);
        }
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        self.tx.take();
    }
}

/// A picture file as a texture wants it: straight RGBA, cut down to `MAX_PICTURE_SIDE` when it is bigger.
fn decode_background(bytes: &[u8]) -> Option<Decoded> {
    let img = image::load_from_memory(bytes).ok()?;
    let cover = Cover { md5: osu_core::golden::md5_hex(bytes), pixels: loader_cover_pixels(&img) };
    let (w, h) = (img.width(), img.height());
    let img = if w.max(h) > MAX_PICTURE_SIDE {
        let k = MAX_PICTURE_SIDE as f32 / w.max(h) as f32;
        img.resize_exact(((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1), image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    let size = [rgba.width(), rgba.height()];
    Some(Decoded { rgba: rgba.into_raw(), size, cover })
}

pub(crate) fn loader_cover_pixels(img: &image::DynamicImage) -> Vec<u8> {
    img.resize_to_fill(600, 120, image::imageops::FilterType::Triangle).to_rgba8().into_raw()
}

/// UI samples by lazer's name (`UI/cursor-tap`, `SongSelect/select-difficulty`), loaded from the extracted resources
/// (`Samples.<name with dots>.wav`, or `.mp3`) the first time they play; a name with no file is remembered and stays silent.
///
/// A sample's `frequency` is lazer's `SampleChannel.Frequency` (the hover and select pitch variations, the random spin's rising pitch):
/// the sound plays through the engine's pitched one-shot at that ratio, pitch and speed together as BASS's frequency does.
#[derive(Default)]
pub struct SampleBank {
    dir: Option<PathBuf>,
    loaded: HashMap<String, Option<SampleId>>,
}

impl SampleBank {
    pub fn new(dir: Option<PathBuf>) -> SampleBank {
        SampleBank { dir, loaded: HashMap::new() }
    }

    /// Reads and decodes sample `name` now (so its first play costs nothing); a loaded name is left alone.
    pub fn preload(&mut self, engine: &AudioEngine, name: &str) {
        let Some(dir) = self.dir.as_ref() else { return };
        if self.loaded.contains_key(name) {
            return;
        }
        let stem = format!("Samples.{}", name.replace('/', "."));
        let id = ["wav", "mp3"].iter()
            .find_map(|ext| engine.load_ui_sample(&dir.join(format!("{stem}.{ext}"))).ok());
        self.loaded.insert(name.to_string(), id);
    }

    /// The engine's id of sample `name`, loading it if need be; `None` when it has no file.
    pub fn id_of(&mut self, engine: &AudioEngine, name: &str) -> Option<SampleId> {
        self.preload(engine, name);
        self.loaded.get(name).copied().flatten()
    }

    pub fn play(&mut self, engine: &AudioEngine, s: &HostSample) {
        // a name that was seen costs no allocation (the lookup borrows it)
        if !self.loaded.contains_key(s.name.as_str()) {
            self.preload(engine, &s.name);
        }
        let id = self.loaded.get(s.name.as_str()).copied().flatten();
        if let Some(id) = id {
            engine.play_sample_pitched(id, s.volume as f32, s.balance as f32, s.frequency as f32);
        }
    }
}

/// lazer's song select with what the app feeds it.
pub struct LazerSelect {
    pub host: SongSelectHost,
    lib: Arc<Library>,
    bg: Background,
    stack: background::BackgroundStack,
    pointer: Option<[f32; 2]>,
    /// the panels' background pictures (`PanelSetBackground`'s loads), decoded off the frame thread
    panel_pics: crate::panel_pictures::PanelPictures,
    /// the main menu's picture: lazer's `BackgroundScreenDefault`
    pub menu_bg: crate::menu_bg::MenuBackground,
    menu_intro_welcome: bool,
    beat: BeatTracker,
    map: Rc<RefCell<MapRead>>,
    /// the async selection loader behind `map` (its worker, cache and request in flight)
    selection: Rc<RefCell<SelectionInner>>,
    /// the last mods handed to the footer's Mods button, re-sent with fresh numbers when an async
    /// selection revision lands (it was asked for while the numbers were still the fallback's)
    footer_mods: Option<Vec<osu_lazer::mod_select::model::Mod>>,
    pub samples: SampleBank,
    assets: PathBuf,
    last_frame: Option<std::time::Instant>,
    started: std::time::Instant,
    /// A stepped clock (ms) in place of the wall clock, and its value at the last frame: the offscreen pictures of `offscreen_screens.rs`.
    manual: Option<f64>,
    last_manual: Option<f64>,
    /// `BeatmapDifficultyCache`: star ratings of the difficulties on show for the selected mods, rated on a thread of their own
    mod_stars: osu_library::ModStarCache,
    /// the selected difficulty settings, including NoMod
    mods_now: osu_pp::Mods,
    /// difficulties with a local rating over the library estimate
    stars_shown: std::collections::HashSet<(u32, u16)>,
    /// what the last `tick_stars` looked at: the cache's generation, the mods, the difficulties on show and the selected one
    stars_seen: Option<StarsSeen>,
    /// Local edits to preserve until the background Realm read is available.
    own_presets_while_loading: Option<Vec<osu_lazer::mod_select::presets::ModPreset>>,
    /// the own presets file's external-change version (Maintenance) the column was last fed from
    presets_seen_version: u64,
    /// the own collections file's external-change version (Maintenance's bulk delete) the dropdown was last fed from
    collections_seen_version: u64,
    /// the score store's version the carousel's local ranks were last fed from
    ranks_seen: u64,
}

type StarsSeen = (u64, osu_library::ModsKey, Vec<(u32, u16)>, Option<(u32, u16)>);

/// The mods of the practice `options` as osu-pp takes them (the legacy bits that change difficulty, the clock rate and the overrides), and
/// whether any of them changes the difficulty calculation.
///
/// lazer's difficulty calculator reads EZ, HR, HD, FL, TC, RX and AP, the rate, difficulty adjust and the mods that rebuild the map (Mirror,
/// Random, Target Practice); No Fail, Spun Out, Blinds and the rest change the pp of a score, not the rating, so they are not passed.
// lazer: OsuModRandom.cs and OsuModTargetPractice.cs choose a seed for an unseeded calculation.
pub(crate) fn pp_mods(options: &osu_menu::PlayOptions) -> (osu_pp::Mods, bool) {
    let a = &options.assist;
    let m = &options.map_mods;
    let changes_difficulty = (options.speed - 1.0).abs() > 1e-9
        || options.easy
        || options.hard_rock
        || options.hidden
        || options.traceable
        || options.flashlight
        || options.ar.is_some()
        || options.cs.is_some()
        || options.od.is_some()
        || options.hp.is_some()
        || a.relax
        || a.autopilot
        || m.mirror.is_some()
        || m.random.is_some()
        || m.target_practice.is_some();
    let bits = if options.easy { 2 } else { 0 }
        | if options.hidden { 8 } else { 0 }
        | if options.hard_rock { 16 } else { 0 }
        | if options.flashlight { 1024 } else { 0 }
        | if a.relax { 128 } else { 0 }
        | if a.autopilot { 8192 } else { 0 };
    let mut mods = osu_pp::Mods { bits, clock_rate: ((options.speed - 1.0).abs() > 1e-9).then_some(options.speed), ar: options.ar, cs: options.cs, od: options.od, hp: options.hp, traceable: options.traceable, hd_only_fade_approach_circles: options.hidden && options.only_fade_approach_circles, ..osu_pp::Mods::NOMOD };
    mods.set_map_mods(
        m.mirror.map(|r| osu_core::MirrorMod { reflection: match r { 1 => osu_core::MirrorType::Vertical, 2 => osu_core::MirrorType::Both, _ => osu_core::MirrorType::Horizontal } }),
        m.random.map(|r| osu_core::RandomMod { seed: r.seed.unwrap_or_else(osu_core::fresh_seed), angle_sharpness: r.angle_sharpness }),
        m.target_practice.map(|t| osu_core::TargetPracticeMod { seed: t.seed.unwrap_or_else(osu_core::fresh_seed), metronome: t.metronome }),
    );
    (mods, changes_difficulty)
}

impl LazerSelect {
    pub fn new(lib: Arc<Library>, fonts: FontStore, assets: PathBuf, size: [f32; 2]) -> LazerSelect {
        Self::new_prepared(lib, fonts, assets, size, None)
    }

    /// [`LazerSelect::new`] with the library's song-select data prepared beside its open (see [`PreparedSelect`]):
    /// a preparation made from another library is refused and the data is made
    /// here, as `new` always did.
    pub fn new_prepared(lib: Arc<Library>, fonts: FontStore, assets: PathBuf, size: [f32; 2], prepared: Option<PreparedSelect>) -> LazerSelect {
        let mut lap = std::time::Instant::now();
        let (sets, prepared_collections) = match prepared.and_then(|p| p.for_library(&lib)) {
            Some(p) => (p.sets, Some((p.collections, p.collections_version))),
            None => (sets_of(&lib), None),
        };
        let mut host = SongSelectHost::new(fonts, &assets, size, sets);
        crate::hub::startup_lap("song select: host", &mut lap);
        host.take_cursor_out();
        host.set_collection_filter(&crate::settings::song_select_collection_filter());
        let (min_stars, max_stars) = crate::settings::display_stars_bounds();
        host.set_star_bounds(min_stars, max_stars);
        // lazer: FilterControl.load `config.BindWith(OsuSetting.SongSelectSortingMode, ...)` and
        // `config.BindWith(OsuSetting.SongSelectGroupMode, ...)`: the saved modes are the dropdowns' values at startup
        let sort = osu_lazer::song_select::criteria::SortMode::from_index(crate::settings::song_select_sorting_mode());
        host.screen.filter.set_sort(&mut host.tree, sort);
        let group = osu_lazer::song_select::criteria::GroupMode::from_index(crate::settings::song_select_group_mode());
        host.screen.filter.set_group(&mut host.tree, group);
        // lazer's collections from its (read-only) library, osu-rs's own over them by ID and its deletions left out:
        // the ones prepared beside the library open when there are any (their seen version is the preparation's, so
        // an external change since is re-read on the first frame), made here otherwise, as before
        let (collections, collections_version) = match prepared_collections {
            Some((c, v)) => (c, v),
            None => (current_collections(&lib), crate::own_collections::own_version()),
        };
        host.set_collections(&collections);
        let mod_stars = osu_library::ModStarCache::start(Arc::clone(&lib));
        let map = Rc::new(RefCell::new(MapRead { timing: Vec::new(), logo_points: None, of: None, numbers: None, max_combo: None, md5: None }));
        let selection = SelectionInner::new(Arc::clone(&lib), Rc::clone(&map));
        let mut s = LazerSelect {
            host,
            lib,
            bg: Background::new(BG_BUFFER_ID),
            stack: Default::default(),
            pointer: None,
            panel_pics: crate::panel_pictures::PanelPictures::new(),
            menu_bg: crate::menu_bg::MenuBackground::new(),
            menu_intro_welcome: false,
            beat: BeatTracker::default(),
            map,
            selection,
            footer_mods: None,
            samples: SampleBank::new(Some(assets.clone())),
            assets,
            last_frame: None,
            started: std::time::Instant::now(),
            manual: None,
            last_manual: None,
            mod_stars,
            mods_now: osu_pp::Mods::NOMOD,
            stars_shown: std::collections::HashSet::new(),
            stars_seen: None,
            own_presets_while_loading: Some(crate::mod_presets::without_fun_mods(crate::mod_presets::load_own())),
            presets_seen_version: crate::mod_presets::own_version(),
            collections_seen_version: collections_version,
            ranks_seen: 0,
        };
        s.refresh_local_ranks();
        s.follow_settings();
        s.install_loader();
        s.host.set_options_caps(OPTIONS_CAPS);
        s.refresh_lazer_presets();
        if let Some(own) = &s.own_presets_while_loading {
            s.host.set_presets(own.clone());
            crate::mod_presets::note_synced(own);
        }
        let map = s.mods_map();
        s.host.prepare_mods(map);
        s
    }

    /// lazer: `FooterButtonOptions.beatmapChanged`: the popover is about the selected beatmap.
    fn update_options_beatmap(&mut self, sel: Option<(u32, u16)>) {
        let beatmap = sel.and_then(|(s, d)| {
            let set = self.lib.sets().get(s as usize)?;
            let diff = set.difficulties.get(d as usize)?;
            Some(OptionsBeatmap {
                set_text: format!("{} - {} ({})", set.artist, set.title, set.creator),
                difficulty_name: diff.name.to_string(),
                online_id: set.online_id.map_or(-1, |i| i.min(i32::MAX as u64) as i32),
                played: diff.last_played_ms.is_some(),
                // lazer: `BeatmapManager.CanHide`; nothing hides here
                can_hide: false,
            })
        });
        let delete = sel.and_then(|(s, _)| self.host.screen.model.sets.get(s as usize)).is_some_and(|s| s.can_delete);
        self.host.set_options_caps(OptionsCaps { delete, ..OPTIONS_CAPS });
        self.host.set_options_beatmap(beatmap);
    }

    /// `screen.load_map`: the file of a difficulty gives the wedge its numbers, the beat its timing
    /// points. The closure only resolves and validates (a cache hit answers at once); a miss is
    /// parsed and simulated on the selection worker, never on this thread (see `SelectionInner`).
    /// Installed once: the loader resolves through the library the shared state holds, which
    /// `replace_library_prepared` swaps (with its in-flight work) instead of reinstalling this.
    fn install_loader(&mut self) {
        let selection = Rc::clone(&self.selection);
        self.host.screen.load_map = Some(Box::new(move |s, d| selection.borrow_mut().load(s, d)));
    }

    /// Takes the worker's finished revisions in (see `SelectionInner::drain`): the in-flight
    /// request's md5, numbers and timing land in the map the beat, the footer and the scores read.
    fn drain_selection(&self) -> Option<(u32, u16)> {
        self.selection.borrow_mut().drain()
    }

    /// `drain_selection`, then refreshes what the applied revision changed: the wedge (through
    /// `set_global_beatmap`, now a cache hit) and the mods footer's numbers. The scores follow on
    /// their own: `selection_score_details` reports the new md5, which is their refresh key. Called
    /// every frame before the host ticks, so an arrival is shown the frame it lands.
    pub(crate) fn pump_selection(&mut self) {
        self.drain_selection();
        let refresh = {
            let inner = self.selection.borrow();
            inner.wedge_refresh.filter(|sel| self.host.screen.selected == Some(*sel))
        };
        if let Some(sel) = refresh {
            self.host.screen.set_global_beatmap(&mut self.host.tree, Some(sel));
            self.selection.borrow_mut().wedge_refresh = None;
            let map = self.mods_map();
            self.host.set_mods_map(map);
            if let Some(mods) = self.footer_mods.clone() {
                self.host.set_footer_mods(&mods, map);
            }
        }
    }

    /// Waits until the selected difficulty's revision is applied (or its load has failed, or the
    /// timeout runs out): for the callers that must show it now, the offscreen captures and tests,
    /// whose stepped clocks do not wait for the worker on their own. The window never calls this.
    pub(crate) fn wait_for_selection(&mut self, timeout: std::time::Duration) -> bool {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            self.pump_selection();
            let ready = {
                let m = self.map.borrow();
                m.of.is_some() && m.of == self.host.screen.selected && m.numbers.is_some()
            };
            if ready {
                return true;
            }
            let pending = self.selection.borrow().pending.is_some();
            if !pending || std::time::Instant::now() >= deadline {
                return ready;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    /// Reads the selected difficulty's file again (through the path-and-stamp cache, so an unchanged
    /// file costs a stat, a read and a hash): after a play, an imported `.osu` edited in place gives
    /// the ranking its new revision without a reselect. A changed file is re-parsed on the worker and
    /// lands in `map` (timing, md5 and maximum combo together) by its next drain.
    pub(crate) fn reread_selection(&mut self) {
        if let Some((s, d)) = self.host.screen.selected
            && let Some(load) = self.host.screen.load_map.as_mut()
        {
            load(s, d);
        }
    }

    /// The revision loaded into the selection, updated together with its map details. Takes in a
    /// finished worker revision first, so a caller polling for the scores' key sees it the frame it
    /// lands (an uncached selection reports `(None, None)` until then: no stale map's scores).
    pub(crate) fn selection_score_details(&self, d: DifficultyRef) -> (Option<Rc<str>>, Option<u32>) {
        self.drain_selection();
        let m = self.map.borrow();
        if m.of == Some((d.set.0 as u32, d.index as u16)) {
            return (m.md5.clone(), m.max_combo);
        }
        (None, None)
    }

    pub(crate) fn loader_cover(&self, set: SetId, file: &str, bytes: &[u8]) -> Option<Vec<u8>> {
        self.bg.cover_pixels(set, file, bytes)
    }

    /// The numbers the mod select's footer shows for the selected difficulty (its star rating for the selected mods as the carousel shows
    /// it, and BPM from the library, AR, CS, OD and HP from its file).
    pub fn mods_map(&self) -> osu_lazer::mod_select::footer::MapInfo {
        // a revision that landed since the last pump already counts here (the wedge follows next frame)
        self.drain_selection();
        let mut info = osu_lazer::mod_select::footer::MapInfo { stars: 0.0, bpm: 0.0, cs: 5.0, ar: 5.0, od: 5.0, hp: 5.0 };
        if let Some((s, d)) = self.host.screen.selected {
            if let Some((_, diff)) = self.lib.difficulty(DifficultyRef { set: SetId(s as usize), index: d as usize }) {
                info.stars = self.host.screen.model.shown_stars(s, d);
                info.bpm = diff.bpm;
            }
            let m = self.map.borrow();
            if m.of == Some((s, d))
                && let Some(n) = m.numbers
            {
                (info.cs, info.ar, info.od, info.hp) = (n.circle_size, n.approach_rate, n.overall_difficulty, n.drain_rate);
            }
        }
        info
    }

    /// The selected mods changed (`BeatmapDifficultyCache`'s `currentMods.BindValueChanged`): the footer shows them and the difficulties on show are
    /// rated again for them, on the cache's thread (`tick_stars` takes the answers). Until a rating arrives a panel keeps what it showed, as a
    /// lazer panel's bindable does.
    pub fn mods_changed(&mut self, options: &osu_menu::PlayOptions) {
        // the footer's Mods button shows the selected mods (`FooterButtonMods.Current`)
        let footer_map = self.mods_map();
        let footer_mods = crate::lazer_mods::mods_from_options(options);
        self.host.set_footer_mods(&footer_mods, footer_map);
        self.footer_mods = Some(footer_mods);
        self.mods_now = pp_mods(options).0;
        self.stars_seen = None;
        self.tick_stars();
    }

    pub(crate) fn cached_base_stars(&self, md5: &str) -> Option<f64> {
        match self.mod_stars.get(md5, &osu_pp::Mods::NOMOD) {
            osu_library::Rated::Stars(v) => Some(v),
            _ => None,
        }
    }

    pub(crate) fn cached_stars(&self, launch: &crate::screen_flow::Launch) -> Option<f64> {
        let at = launch.difficulty;
        let (s, d) = (at.set.0 as u32, at.index as u16);
        if self.host.screen.selected != Some((s, d)) {
            return None;
        }
        // Watch can launch a score with other mods. Use its difficulty settings, dropping
        // score-only flags just as the song-select cache writer in pp_mods does.
        let mut mods = crate::lazer_hud::pp_mods(&launch.mods, &launch.extras, launch.rate);
        mods.bits &= !(1 | 4096);
        mods.classic = false;
        mods.plain_rate = false;
        mods.blinds = false;
        match self.mod_stars.get(&self.star_id(s, d), &mods) {
            osu_library::Rated::Stars(v) => Some(v),
            _ => None,
        }
    }

    /// What the cache calls the beatmap of `(set, difficulty)`: its md5 (the same beatmap keeps its ratings when the library is opened again).
    fn star_id(&self, s: u32, d: u16) -> String {
        self.lib.difficulty(DifficultyRef { set: SetId(s as usize), index: d as usize }).and_then(|(_, x)| x.md5.as_deref().map(str::to_string)).unwrap_or_else(|| format!("{s}:{d}"))
    }

    /// Once per frame: asks `BeatmapDifficultyCache` for the difficulties on show (the selected one first and at once, the others after
    /// `DIFFICULTY_CALCULATION_DEBOUNCE`) and shows the ratings that have arrived. Never waits for the rater: with nothing new it is a
    /// comparison, and the ratings are rated on the cache's own thread.
    pub fn tick_stars(&mut self) {
        let selected = self.host.screen.selected;
        let mut on_show = self.host.screen.visible_beatmaps();
        on_show.sort_unstable();
        let mods = self.mods_now;
        let seen: StarsSeen = (self.mod_stars.generation(), osu_library::ModsKey::from(&mods), on_show, selected);
        if self.stars_seen.as_ref() == Some(&seen) {
            return;
        }
        self.stars_seen = Some(seen.clone());
        let on_show = seen.2;
        let mut updates: Vec<(u32, u16, Option<f64>)> = Vec::new();
        // lazer: BeatmapDifficultyCache.cs GetDifficultyAsync, PanelBeatmap.cs computeStarRating
        // The library estimate may come from an older ruleset. Ask for the local rating even for NoMod.
        let keep: std::collections::HashSet<(u32, u16)> = on_show.iter().copied().chain(selected).collect();
        self.stars_shown.retain(|&at| {
            let stays = keep.contains(&at);
            if !stays {
                updates.push((at.0, at.1, None));
            }
            stays
        });
        // the selected difficulty first (urgent), then the rest of what is on show
        let order = selected.map(|at| (at, true)).into_iter().chain(on_show.iter().filter(|at| Some(**at) != selected).map(|&at| (at, false)));
        let wanted: Vec<osu_library::Wanted> = order.map(|((s, d), urgent)| osu_library::Wanted { at: DifficultyRef { set: SetId(s as usize), index: d as usize }, id: self.star_id(s, d), urgent }).collect();
        self.mod_stars.request(&mods, &wanted, osu_library::DIFFICULTY_CALCULATION_DEBOUNCE);
        for w in &wanted {
            if let osu_library::Rated::Stars(v) = self.mod_stars.get(&w.id, &mods) {
                let at = (w.at.set.0 as u32, w.at.index as u16);
                self.stars_shown.insert(at);
                updates.push((at.0, at.1, Some(v)));
            }
        }
        if !updates.is_empty() {
            self.host.screen.apply_shown_stars(&mut self.host.tree, &updates);
            // the mod select's footer shows the selected difficulty's rating
            let map = self.mods_map();
            self.host.set_mods_map(map);
        }
    }

    fn refresh_lazer_presets(&mut self) {
        if let Some(lazer) = crate::mod_presets::cached_lazer()
            && let Some(mut own) = self.own_presets_while_loading.take()
        {
            crate::mod_presets::note_synced(&own);
            own.extend_from_slice(lazer);
            self.host.set_presets(own);
        }
    }

    /// Maintenance deleted or restored osu-rs's own presets behind this screen: re-read the file and feed
    /// the column the fresh list (while the mod select is closed; while it is open the list stays and
    /// `mod_presets::save_own` applies the player's edits to the new file as a delta, so nothing is lost).
    fn refresh_own_presets(&mut self) {
        let version = crate::mod_presets::own_version();
        if version == self.presets_seen_version {
            return;
        }
        if self.host.mods_open() {
            return;
        }
        self.presets_seen_version = version;
        let own = crate::mod_presets::without_fun_mods(crate::mod_presets::load_own());
        if let Some(lazer) = crate::mod_presets::cached_lazer() {
            self.own_presets_while_loading = None;
            let mut merged = own.clone();
            merged.extend_from_slice(lazer);
            self.host.set_presets(merged);
        } else {
            self.own_presets_while_loading = Some(own.clone());
            self.host.set_presets(own.clone());
        }
        crate::mod_presets::note_synced(&own);
    }

    /// Re-reads osu-rs's own collections (and the tombstones) and lays them over lazers, as at startup:
    /// the dropdown and the manage dialog then show what is on disk. Used when a save failed (the host's
    /// tentative change goes back) and when Maintenance's bulk delete changed the file behind this screen.
    pub fn refresh_collections(&mut self) {
        self.host.set_collections(&current_collections(&self.lib));
        self.collections_seen_version = crate::own_collections::own_version();
    }

    /// Opens lazer's mod select with the mods the practice `options` stand for.
    pub fn open_mods(&mut self, options: &osu_menu::PlayOptions) {
        if self.host.mods_open() {
            return;
        }
        crate::mod_presets::warm_up();
        self.refresh_own_presets();
        self.refresh_lazer_presets();
        let mods = crate::lazer_mods::mods_from_options(options);
        let map = self.mods_map();
        self.host.open_mods(&mods, map);
    }

    pub fn assets(&self) -> &Path {
        &self.assets
    }

    /// The library was reopened: the carousel takes the new sets and finds the selection again by md5.
    pub fn replace_library(&mut self, lib: Arc<Library>) {
        self.replace_library_prepared(lib, None);
    }

    /// `replace_library` with the new library's sets prepared beside its reopen (see [`PreparedSelect`]): a
    /// preparation made from another library is refused and the sets are made here, as `replace_library` always
    /// did. The collections are re-read fresh either way (`refresh_collections` below), as before.
    pub fn replace_library_prepared(&mut self, lib: Arc<Library>, prepared: Option<PreparedSelect>) {
        let selection = self.host.screen.selected.and_then(|(s, d)| {
            lib.restore_difficulty(&self.lib, DifficultyRef { set: SetId(s as usize), index: d as usize })
        });
        self.lib = Arc::clone(&lib);
        self.map.borrow_mut().of = None;
        // the loader resolves through this library from now on; its in-flight work for the old one is
        // stale (the cache is not: entries are keyed by path, stamp and md5, revalidated on use)
        self.selection.borrow_mut().set_library(Arc::clone(&lib));
        self.mod_stars = osu_library::ModStarCache::start(Arc::clone(&lib));
        self.stars_shown.clear();
        self.stars_seen = None;
        let sets = match prepared.and_then(|p| p.for_library(&lib)) {
            Some(p) => p.sets,
            None => sets_of(&lib),
        };
        self.update_options_beatmap(None);
        self.host.screen.replace_sets(&mut self.host.tree, sets);
        self.refresh_collections();
        // the panels' pictures are keyed by set index in the old list
        self.panel_pics.clear();
        self.bg.shown = None;
        self.bg.asked = None;
        self.bg.cover = None;
        self.bg.asked_id = 0;
        self.menu_bg.reset();
        if let Some(d) = selection {
            self.select(d.set.0 as u32, d.index as u16);
        }
    }

    /// Makes `(s, d)` the selected difficulty (a starting selection: the global beatmap too).
    pub fn select(&mut self, s: u32, d: u16) {
        self.host.screen.model.set_current_beatmap(Some((s, d)));
        self.host.screen.set_global_beatmap(&mut self.host.tree, Some((s, d)));
        self.bg.want(&self.lib, s, d);
        self.update_options_beatmap(Some((s, d)));
    }

    /// The selected map's maximum combo (the perfect-combo colour of the score rows).
    pub fn set_map_max_combo(&mut self, c: Option<u32>) {
        self.host.screen.details.map_max_combo = c;
    }

    /// The saved plays of the selected difficulty, best first, for the details area's local ranking.
    pub fn set_scores(&mut self, md5: Option<Rc<str>>, rows: &[osu_menu::ScoreRow], misses: &[u32], replays: &[bool]) {
        let list: Vec<osu_lazer::song_select::details::LeaderboardScore> = rows
            .iter()
            .enumerate()
            .filter_map(|(i, r)| {
                let id = osu_lazer::song_select::details::ScoreId { md5: md5.as_ref()?.clone(), date_ms: r.date_ms };
                // lazer: APIAccess.LocalUser uses Guest for local rows without a stored user.
                let name = if r.name == crate::scores::PLAYER { crate::lazer_hud::GUEST.into() } else { r.name.clone() };
                Some(osu_lazer::song_select::details::LeaderboardScore { id, rank: r.rank.clone(), name, score: r.score, combo: r.combo, accuracy: r.accuracy, mods: r.mods.clone(), misses: misses.get(i).copied().unwrap_or(0), has_replay: replays.get(i).copied().unwrap_or(false) })
            })
            .collect();
        self.host.screen.details.classic_score = crate::settings::classic_score();
        self.host.screen.details.set_menu_caps(osu_lazer::song_select::details::ScoreMenuCaps { watch_replay: true, ..Default::default() });
        self.host.set_scores(&list);
    }

    /// The saved plays whose leaderboard rows were clicked since the last call.
    pub fn take_score_clicks(&mut self) -> Vec<osu_lazer::song_select::details::ScoreId> {
        self.host.screen.details.take_score_clicks()
    }

    /// New star ratings from the background rater.
    pub fn apply_stars(&mut self, updates: &[osu_library::StarUpdate]) {
        let list: Vec<(u32, u16, f64)> = updates.iter().map(|u| (u.at.set.0 as u32, u.at.index as u16, u.stars)).collect();
        self.host.screen.apply_star_ratings(&list);
    }

    /// The global beatmap changed: the picture follows.
    pub fn beatmap_changed(&mut self, sel: Option<(u32, u16)>) {
        self.update_options_beatmap(sel);
        self.beat.reset();
        if let Some((s, d)) = sel {
            self.bg.want(&self.lib, s, d);
        }
    }

    /// Feeds the carousel the local scores' top ranks (lazer: `BeatmapCarousel.GetBeatmapInfoGuidToTopRankMapping`,
    /// read for every filter pass there) and refilters, so Rank Achieved grouping is right at once.
    fn refresh_local_ranks(&mut self) {
        let ranks: HashMap<String, osu_lazer::song_select::grouping::ScoreRank> = crate::scores::top_ranks()
            .into_iter()
            .filter_map(|(md5, rank)| osu_lazer::song_select::grouping::ScoreRank::from_code(&rank).map(|r| (md5, r)))
            .collect();
        self.host.screen.set_local_ranks(&mut self.host.tree, ranks);
        self.ranks_seen = crate::scores::version();
    }

    /// Song select's picture follows `SongSelectBackgroundBlur` (lazer: `SongSelect.updateBackgroundDim`).
    fn follow_settings(&mut self) {
        self.host.set_prefer_unicode(crate::settings::show_unicode());
        // lazer: FilterControl `config.BindWith(ShowConvertedBeatmaps, showConvertedBeatmapsButton.Active)`; a change refilters
        self.host.set_show_converts(crate::settings::show_converted_beatmaps());
        self.bg.set_blur(if crate::settings::song_select_blur() { background::BLUR_AMOUNT } else { 0.0 });
    }

    /// One frame: the screen's logic, the beat from the preview track (`track_ms`: where the music is in the song, `None` when nothing
    /// plays), the picture's cross-fade. Returns what the app has to do.
    pub fn frame(&mut self, track_ms: Option<f64>, host: &mut Renderer) -> Vec<HostEvent> {
        let (now, dt) = self.lap();
        self.refresh_own_presets();
        // Maintenance's bulk collections delete changed the file behind this screen: re-read it, so the
        // open dropdown stops listing the own collections that are gone
        if crate::own_collections::own_version() != self.collections_seen_version {
            self.refresh_collections();
        }
        self.follow_settings();
        // a play was saved, scores were cleared or lazer's were imported since the ranks were fed: refilter with them
        if crate::scores::version() != self.ranks_seen {
            self.refresh_local_ranks();
        }
        // a dangerous dialog hold (delete a score, clear a difficulty's scores) aborts against the
        // window's real state, checked before the host ticks its dialogs this frame: a `MouseUp`
        // captured by the notification panel (or a release outside the window after focus loss) never
        // reaches the host's tree, and the hold must not complete after the player let go
        if self.host.danger_hold_active()
            && (!crate::hub::physical_left_down() || !crate::hub::window_focused() || crate::updater::panel_visible())
        {
            self.host.abort_danger_holds(now);
        }
        self.host.screen.model.true_random = crate::settings::true_random();
        self.host.menu_cursor_size = crate::settings::menu_cursor_size();
        self.host.cursor_rotation = crate::settings::cursor_rotation();
        self.bg.pump_host(host, dt);
        // a finished selection revision refreshes the wedge and the footer numbers before the host
        // ticks (its md5 reaches the scores through `selection_score_details` in the same menu frame)
        self.pump_selection();
        // lazer: BeatSyncedContainer.cs BeatSyncedContainer.Update. The logo and carousel
        // share the selected map's grid. The logo also needs its kiai changes.
        if let Some(points) = self.map.borrow_mut().logo_points.take() {
            crate::lazer_menu::set_points(&mut self.host.logo_beat, Some(points));
        }
        let events = self.host.frame(now);
        // `PanelSetBackground`'s loads: hand finished panel pictures to the panels (the frame thread never decodes)
        self.panel_pics.pump(&mut self.host.tree, &mut self.host.screen.view, &self.lib);
        // Starting a play hides this screen: the panels' cached pictures (a capped cache of large textures) are
        // not drawn again until the player returns, so drop them now and let them reload then.
        if events.iter().any(|e| matches!(e, HostEvent::Screen(ScreenEvent::Play(..)))) {
            self.panel_pics.clear();
        }
        // the converts toggle was clicked: save it (like the star bounds), so `follow_settings` keeps the new value
        if let Some(v) = self.host.take_show_converts_change() {
            crate::settings::update(|s| s.show_converted_beatmaps = v);
        }
        // the sort and group dropdowns were chosen in: save them (lazer's bound song select config values)
        if let Some(sort) = self.host.take_sort_change() {
            crate::settings::update(|s| s.song_select_sorting_mode = sort.index());
        }
        if let Some(group) = self.host.take_group_change() {
            crate::settings::update(|s| s.song_select_group_mode = group.index());
        }
        // the speed hotkeys' toast (`SpeedChangeToast`): a menu notice here, as the screenshot's toast goes through it
        if let Some(speed) = self.host.take_speed_toast() {
            crate::session::post_plain_notice(osu_lazer::mod_select::model::speed_toast_text(speed));
        }
        if let Some(own) = &mut self.own_presets_while_loading {
            for event in &events {
                if let HostEvent::PresetsChanged(presets) = event {
                    own.clone_from(presets);
                }
            }
        }
        self.tick_stars();
        if let Some(t) = track_ms {
            let m = self.map.borrow();
            if m.of == self.host.screen.selected
                && let Some((i, len, meter)) = self.beat.update(&m.timing, t)
            {
                drop(m);
                self.host.screen.view.on_new_beat(&mut self.host.tree, i, len, meter);
            }
        }
        events
    }

    /// The clock of this frame (ms) and the time since the last one: the wall clock, or the stepped one.
    fn lap(&mut self) -> (f64, f64) {
        if let Some(m) = self.manual {
            let dt = self.last_manual.map_or(0.0, |l| (m - l).max(0.0));
            self.last_manual = Some(m);
            return (m, dt);
        }
        let now = self.started.elapsed().as_secs_f64() * 1000.0;
        let dt = self.last_frame.map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0);
        self.last_frame = Some(std::time::Instant::now());
        (now, dt)
    }

    /// Runs on a clock the caller steps (ms) instead of the wall clock.
    pub fn set_manual_clock(&mut self, ms: f64) {
        self.manual = Some(ms);
    }

    /// Shows `px` (straight RGBA, `size` pixels) as the song select's picture: the default background of the oracle's hosts, which
    /// have no beatmap picture.
    pub fn set_default_picture(&mut self, host: &mut Renderer, rgba: &[u8], size: [u32; 2]) {
        self.bg.show_fading_in(host, rgba, size);
    }

    pub fn transition(&mut self, arriving: bool, resuming: bool, focus_selected: bool) {
        let now = self.started.elapsed().as_secs_f64() * 1000.0;
        self.host.transition(now, arriving, resuming, focus_selected);
        if !arriving {
            // Leaving song select (into the loader and the play, the results, or the main menu): no panel is
            // drawn while another screen is on top, so free the panels' cached pictures; they reload lazily
            // when the player returns. (A play started from the options popover reaches here without `frame`.)
            self.panel_pics.clear();
        }
    }

    pub fn draw_outgoing(&mut self, scene: &mut Scene, w: f32, h: f32) {
        self.host.resize(w, h);
        self.finish_outgoing();
        self.host.draw(scene);
    }

    pub fn finish_outgoing(&mut self) {
        let now = self.started.elapsed().as_secs_f64() * 1000.0;
        self.host.tick_suspended(now);
    }

    /// The picture alone at the grey level `b`, for the loader and the results screen.
    pub fn draw_picture(&mut self, scene: &mut Scene, w: f32, h: f32, b: f32) {
        self.tick_stack(w, h);
        self.bg.draw_with(scene, w, h, b, Some(&self.stack));
    }

    /// Where the pointer is (window pixels), for the background's parallax.
    pub fn set_pointer(&mut self, at: Option<[f32; 2]>) {
        self.pointer = at;
    }

    // lazer: OsuScreenStack.cs OsuScreenStack.setParallax (every screen over these pictures has `BackgroundParallaxAmount` 1)
    // shortcut: a quick restart's loader (amount 0) keeps the default, upgrade when quick restart reaches the loader
    fn tick_stack(&mut self, w: f32, h: f32) {
        let now = self.manual.unwrap_or_else(|| self.started.elapsed().as_secs_f64() * 1000.0);
        self.stack.tick(now, background::DEFAULT_PARALLAX_AMOUNT, self.pointer, [w, h]);
    }

    /// The loader's or the results screen's blur (`PlayerLoader` and `ResultsScreen` `BACKGROUND_BLUR`), which the picture moves to over
    /// 800 ms.
    pub fn set_flow_blur(&mut self, sigma: f32) {
        self.bg.set_blur(sigma);
    }

    // lazer: ResultsScreen.cs ResultsScreen.OnEntering and BackgroundScreenBeatmap.cs DimmableBackground.UpdateVisuals
    // The menu tree was idle for the play. Its next lap must not advance the new blur by the entire song.
    pub(crate) fn inherit_player_blur(&mut self, sigma: f32) {
        self.bg.blur = BlurAnimation::default();
        self.bg.set_blur(sigma);
        self.last_frame = None;
        self.last_manual = None;
    }

    /// The main menu's picture at the grey level `b` (lazer's main menu does not blur it).
    pub fn draw_menu_picture(&mut self, scene: &mut Scene, w: f32, h: f32, b: f32) {
        self.tick_stack(w, h);
        self.menu_bg.draw(scene, w, h, b, &self.stack);
    }

    fn menu_bg_inputs(&self) -> crate::menu_bg::MenuBgInputs {
        let beatmap = self.host.screen.model.current_beatmap().and_then(|(s, d)| {
            let (set, diff) = self.lib.difficulty(DifficultyRef { set: SetId(s as usize), index: d as usize })?;
            let file = if diff.background_file.is_empty() {
                set.difficulties.iter().map(|x| x.background_file.as_str()).find(|f| !f.is_empty()).unwrap_or("").to_string()
            } else {
                diff.background_file.to_string()
            };
            Some((s as usize, file))
        });
        let (source, seasonal, skin) = crate::settings::menu_background();
        crate::menu_bg::MenuBgInputs {
            source: osu_lazer::main_menu::background::BackgroundSource::from_setting(source),
            seasonal,
            skin,
            beatmap,
            intro_is_welcome: self.menu_intro_welcome,
        }
    }

    /// Updates the main menu's picture according to `OsuSetting.MenuBackgroundSource`,
    /// the active skin, and the selected beatmap (`BackgroundScreenDefault`).
    // lazer: BackgroundScreenDefault.LoadComplete / createBackground / getBackgroundTextureName / displayNext
    pub fn pump_menu_picture(&mut self, host: &mut Renderer) {
        let (_, dt) = self.lap();
        let inputs = self.menu_bg_inputs();
        self.menu_bg.pump(host, &self.lib, &self.assets, &inputs, dt);
        self.follow_settings();
        self.bg.pump_host(host, dt);
        // take in a landed revision now (the wedge refresh waits for the next song-select frame)
        self.drain_selection();
    }

    /// Requests the next main menu background (`MainMenu.OnResuming` -> `BackgroundScreenDefault.Next`).
    pub fn menu_bg_next(&mut self) {
        let inputs = self.menu_bg_inputs();
        self.menu_bg.next(&inputs);
    }

    /// Records whether the active intro sequence is `IntroSequence.Welcome`.
    pub fn set_menu_intro_welcome(&mut self, welcome: bool) {
        self.menu_intro_welcome = welcome;
    }

    /// Sets `BackgroundScreenDefault.currentDisplay` (the offscreen pictures show the oracle's).
    pub fn set_menu_display(&mut self, display: u32) {
        self.menu_bg.set_display(display);
    }

    /// Advances the picture's loading and cross-fade while another screen is on top (the main menu).
    pub fn pump_picture(&mut self, host: &mut Renderer) {
        let (_, dt) = self.lap();
        self.bg.pump_host(host, dt);
        self.drain_selection();
    }

    pub fn draw_content(&mut self, scene: &mut Scene, w: f32, h: f32) {
        self.host.resize(w, h);
        self.host.draw(scene);
        // lazer: MenuCursorContainer.cs MenuCursorContainer.IsPresent
        let cursor = if crate::screenshot::cursor_visible() { self.host.cursor_quad() } else { None };
        crate::menu_cursor::submit(cursor);
    }

    /// The picture, the screen, and nothing else (the caller adds its notices after).
    pub fn draw(&mut self, scene: &mut Scene, w: f32, h: f32) {
        self.tick_stack(w, h);
        self.bg.draw(scene, w, h, Some(&self.stack));
        self.draw_content(scene, w, h);
    }
}

/// `Textures/Menu/menu-background-{display % 8 + 1}` as straight RGBA.
pub(crate) fn menu_background_picture(assets: &Path, display: u32) -> Option<(Vec<u8>, [u32; 2])> {
    let img = image::open(assets.join(format!("Textures.Menu.menu-background-{}.jpg", display % 8 + 1))).ok()?.to_rgba8();
    let size = [img.width(), img.height()];
    Some((img.into_raw(), size))
}

pub(crate) fn find_md5(lib: &Library, md5: &str) -> Option<(u32, u16)> {
    for (si, s) in lib.sets().iter().enumerate() {
        for (di, d) in s.difficulties.iter().enumerate() {
            if d.md5.as_deref() == Some(md5) {
                return Some((si as u32, di as u16));
            }
        }
    }
    None
}

/// The window key a lazer screen listens to (`None`: the key is not the screen's).
pub fn host_key(code: winit::keyboard::KeyCode) -> Option<HostKey> {
    use winit::keyboard::KeyCode as K;
    Some(match code {
        K::ArrowUp => HostKey::Up,
        K::ArrowDown => HostKey::Down,
        K::ArrowLeft => HostKey::Left,
        K::ArrowRight => HostKey::Right,
        K::PageUp => HostKey::PageUp,
        K::PageDown => HostKey::PageDown,
        K::Home => HostKey::Home,
        K::End => HostKey::End,
        K::Enter | K::NumpadEnter => HostKey::Enter,
        K::Escape => HostKey::Escape,
        K::F1 => HostKey::F(1),
        K::F2 => HostKey::F(2),
        K::F3 => HostKey::F(3),
        K::ShiftLeft | K::ShiftRight => HostKey::Shift,
        K::ControlLeft | K::ControlRight => HostKey::Ctrl,
        _ => return None,
    })
}

/// The keys the open mod select takes besides `host_key`s: Tab (focus the search box), Backspace, Delete, Ctrl (text box modifier) and the letters.
/// Home and End come through `host_key`.
pub fn mods_host_key(code: winit::keyboard::KeyCode) -> Option<HostKey> {
    use winit::keyboard::KeyCode as K;
    Some(match code {
        K::Tab => HostKey::Tab,
        K::Backspace => HostKey::Backspace,
        K::Delete => HostKey::Delete,
        K::ControlLeft | K::ControlRight => HostKey::Ctrl,
        _ => HostKey::Letter((b'A' + crate::keys::LETTERS.iter().position(|&key| key == code)? as u8) as char),
    })
}

#[cfg(test)]
pub(crate) mod tests {

    #[test]
    fn selection_cache_recomputes_combo_after_edit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("edited.osu");
        let map = b"osu file format v14\n\n[General]\nMode:0\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:8\nApproachRate:9\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,500,4,2,0,70,1,0\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
        std::fs::write(&path, map).unwrap();
        let mut cache = super::SelectionCache::default();
        assert_eq!(cache.read(&path).unwrap().1.max_combo, Some(1));
        assert_eq!(cache.read(&path).unwrap().1.max_combo, Some(1));
        let mut edited = map.to_vec();
        edited.extend_from_slice(b"256,192,1500,1,0,0:0:0:0:\n");
        std::fs::write(&path, &edited).unwrap();
        assert_eq!(cache.read(&path).unwrap().1.max_combo, Some(2));
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        edited[map.len()..map.len() + 2].copy_from_slice(b"//");
        std::fs::write(&path, &edited).unwrap();
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(modified).unwrap();
        assert_eq!(cache.read(&path).unwrap().1.max_combo, Some(1));
    }

    #[test]
    fn results_blur_starts_at_the_last_play_frame_not_the_cached_loader() {
        use super::*;
        let songs = tempfile::tempdir().unwrap();
        let lib = Arc::new(Library::open_with_cache(None, songs.path(), None).unwrap());
        let mut select = LazerSelect::new(lib, FontStore::new(100.0), songs.path().to_owned(), [1280.0, 720.0]);
        select.set_manual_clock(100.0);
        select.set_flow_blur(background::LOADER_BLUR);
        select.lap();
        select.set_manual_clock(70_100.0);
        select.inherit_player_blur(2.0);
        select.set_flow_blur(background::RESULTS_BLUR);
        for (time, sigma) in [(70_100.0, 2.0), (70_500.0, 9.75), (70_900.0, 10.0)] {
            select.set_manual_clock(time);
            let (_, dt) = select.lap();
            select.bg.blur.advance(dt);
            assert_eq!(select.bg.blur.value(), sigma);
        }
    }

    #[test]
    fn a_selected_local_map_gets_a_fresh_rating_even_without_mods() {
        use super::*;
        let dir = tempfile::tempdir().unwrap();
        let songs = dir.path().join("fixture");
        std::fs::create_dir(&songs).unwrap();
        let bytes = include_bytes!("../../../reference/maps/linear.osu");
        std::fs::write(songs.join("map.osu"), bytes).unwrap();
        let lib = Arc::new(Library::open_with_cache(None, dir.path(), None).unwrap());
        let mut select = LazerSelect::new(lib, FontStore::new(100.0), dir.path().to_owned(), [1280.0, 720.0]);
        select.host.screen.apply_star_ratings(&[(0, 0, 6.84)]);
        select.select(0, 0);
        let expected = osu_pp::stars(bytes, &osu_pp::Mods::NOMOD).unwrap();
        assert_ne!(expected, 6.84);
        let start = std::time::Instant::now();
        for hidden in [false, true, false] {
            let options = osu_menu::PlayOptions { hidden, ..Default::default() };
            let mods = pp_mods(&options).0;
            let expected = osu_pp::stars(bytes, &mods).unwrap();
            select.mods_changed(&options);
            while select.mods_map().stars != expected || !select.stars_shown.contains(&(0, 0)) {
                assert!(start.elapsed().as_secs() < 5, "rating did not refresh for {mods:?}");
                std::thread::yield_now();
                select.tick_stars();
            }
        }
    }

    #[test]
    fn reloading_an_edited_map_updates_its_ranking_md5_and_combo_together() {
        use super::*;
        let songs = tempfile::tempdir().unwrap();
        let set = songs.path().join("fixture");
        std::fs::create_dir(&set).unwrap();
        let path = set.join("map.osu");
        let mut bytes = include_bytes!("../../../reference/maps/linear.osu").to_vec();
        std::fs::write(&path, &bytes).unwrap();
        let lib = Arc::new(Library::open_with_cache(None, songs.path(), None).unwrap());
        let d = DifficultyRef { set: SetId(0), index: 0 };
        let original_md5 = osu_core::golden::md5_hex(&bytes);
        assert_eq!(lib.difficulty(d).unwrap().1.md5.as_deref(), Some(original_md5.as_str()));
        let mut select = LazerSelect::new(lib, FontStore::new(100.0), songs.path().to_owned(), [1280.0, 720.0]);
        select.select(0, 0);
        // the first parse runs on the worker; the window thread never waits for it inline
        assert!(select.wait_for_selection(std::time::Duration::from_secs(10)), "the worker's revision lands");
        let (md5, combo) = select.selection_score_details(d);
        assert_eq!(md5.as_deref(), Some(original_md5.as_str()));
        let combo = combo.unwrap();

        bytes.extend_from_slice(b"\n256,192,120000,1,0,0:0:0:0:\n");
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(select.selection_score_details(d), (md5, Some(combo)));
        select.host.screen.apply_star_ratings(&[(0, 0, 7.0)]);
        select.host.screen.update(&mut select.host.tree, 1000.0, false);
        assert_eq!(select.host.screen.selected, Some((0, 0)));
        // that refresh asked the worker for the edited file; its md5, timing and combo land together
        assert!(select.wait_for_selection(std::time::Duration::from_secs(10)), "the edited revision lands");
        assert_eq!(select.selection_score_details(d), (Some(osu_core::golden::md5_hex(&bytes).into()), Some(combo + 1)));
    }

    /// Rapid selection changes coalesce on the worker and only the latest revision is ever applied:
    /// the stale map's md5, combo, numbers and timing never overwrite the selection the player is on.
    /// Revisiting a difficulty whose revision was computed answers on the spot, from the cache.
    #[test]
    fn rapid_selection_changes_apply_only_the_latest_and_a_revisit_is_immediate() {
        use super::*;
        let songs = tempfile::tempdir().unwrap();
        let set = songs.path().join("fixture");
        std::fs::create_dir(&set).unwrap();
        let a_bytes = include_bytes!("../../../reference/maps/linear.osu").to_vec();
        let mut b_bytes = a_bytes.clone();
        b_bytes.extend_from_slice(b"\n256,192,120000,1,0,0:0:0:0:\n");
        std::fs::write(set.join("map_a.osu"), &a_bytes).unwrap();
        std::fs::write(set.join("map_b.osu"), &b_bytes).unwrap();
        let lib = Arc::new(Library::open_with_cache(None, songs.path(), None).unwrap());
        let (a_md5, b_md5) = (osu_core::golden::md5_hex(&a_bytes), osu_core::golden::md5_hex(&b_bytes));
        let (a_sel, b_sel) = (find_md5(&lib, &a_md5).expect("map a"), find_md5(&lib, &b_md5).expect("map b"));
        let ref_of = |sel: (u32, u16)| DifficultyRef { set: SetId(sel.0 as usize), index: sel.1 as usize };
        let combo_of = |bytes: &[u8]| osu_judge::ScoreSetup::simulate(&osu_core::load_playable(bytes, &osu_core::Mods::default()).unwrap()).maximum_combo;
        let mut select = LazerSelect::new(lib.clone(), FontStore::new(100.0), songs.path().to_owned(), [1280.0, 720.0]);

        // two selections back to back, with no frame between: only the second may land
        select.select(a_sel.0, a_sel.1);
        select.select(b_sel.0, b_sel.1);
        assert!(select.wait_for_selection(std::time::Duration::from_secs(10)), "the latest revision lands");
        assert_eq!(select.selection_score_details(ref_of(b_sel)), (Some(b_md5.clone().into()), Some(combo_of(&b_bytes))), "map b, not its stale neighbour");
        assert_eq!(select.map.borrow().numbers, compute_selection(&lib.osu_path(ref_of(b_sel)).unwrap()).map(|(_, _, d)| d.numbers), "map b's numbers and counts");

        select.select(a_sel.0, a_sel.1);
        assert!(select.wait_for_selection(std::time::Duration::from_secs(10)), "map a's revision lands");
        assert_eq!(select.selection_score_details(ref_of(a_sel)), (Some(a_md5.clone().into()), Some(combo_of(&a_bytes))));

        // map b's revision landed and was cached whole: revisiting it answers during the selection
        // itself, no wait (map a's first job may have been coalesced away uncomputed, so it waits)
        select.select(b_sel.0, b_sel.1);
        assert_eq!(select.selection_score_details(ref_of(b_sel)), (Some(b_md5.into()), Some(combo_of(&b_bytes))), "a cached revisit is immediate");
        select.select(a_sel.0, a_sel.1);
        assert!(select.wait_for_selection(std::time::Duration::from_secs(10)));
        assert_eq!(select.selection_score_details(ref_of(a_sel)), (Some(a_md5.into()), Some(combo_of(&a_bytes))));
    }

    /// An edit that keeps a file's size and modification time still misses the cache (its md5 is the
    /// revision), and a reread lands the new revision's md5: the ranking cannot keep the old map's.
    #[test]
    fn reread_revalidates_a_same_stamp_edit() {
        use super::*;
        let songs = tempfile::tempdir().unwrap();
        let set = songs.path().join("fixture");
        std::fs::create_dir(&set).unwrap();
        let path = set.join("map.osu");
        let mut bytes = include_bytes!("../../../reference/maps/linear.osu").to_vec();
        std::fs::write(&path, &bytes).unwrap();
        let lib = Arc::new(Library::open_with_cache(None, songs.path(), None).unwrap());
        let d = DifficultyRef { set: SetId(0), index: 0 };
        let mut select = LazerSelect::new(lib, FontStore::new(100.0), songs.path().to_owned(), [1280.0, 720.0]);
        select.select(0, 0);
        assert!(select.wait_for_selection(std::time::Duration::from_secs(10)));
        let (md5, _) = select.selection_score_details(d);
        assert_eq!(md5.as_deref(), Some(osu_core::golden::md5_hex(&bytes).as_str()));

        // one digit in the first hit object: same length, then the original time restored
        let at = bytes.windows(7).position(|w| w == b"256,192".as_slice()).expect("a hit object to edit");
        bytes[at] = b'9';
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        std::fs::write(&path, &bytes).unwrap();
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(modified).unwrap();

        select.reread_selection();
        assert!(select.wait_for_selection(std::time::Duration::from_secs(10)), "the edited revision lands");
        assert_eq!(select.selection_score_details(d).0.as_deref(), Some(osu_core::golden::md5_hex(&bytes).as_str()));
    }

    #[test]
    fn selection_and_cover_timings() {
        use std::time::Instant;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("long.osu");
        std::fs::write(&path, include_bytes!("../../../reference/maps/long_hard.osu")).unwrap();
        let started = Instant::now();
        let bytes = std::fs::read(&path).unwrap();
        let old_header = osu_menu::parse_header(&bytes, true);
        let old_timing = super::parse_timing(&bytes);
        let map = osu_core::load_playable(&std::fs::read(&path).unwrap(), &osu_core::Mods::default()).unwrap();
        let old_combo = osu_judge::ScoreSetup::simulate(&map).maximum_combo;
        let before = started.elapsed();

        let mut cache = super::SelectionCache::default();
        let started = Instant::now();
        let (_, details) = cache.read(&path).unwrap();
        let cold = started.elapsed();
        let started = Instant::now();
        let (_, cached) = cache.read(&path).unwrap();
        let warm = started.elapsed();
        let n = details.numbers;
        assert_eq!((n.circles, n.sliders, n.spinners), (old_header.circles, old_header.sliders, old_header.spinners));
        assert_eq!((n.approach_rate, n.circle_size, n.overall_difficulty, n.drain_rate), (old_header.ar, old_header.cs, old_header.od, old_header.hp));
        assert_eq!(super::carousel_timing(&details.points), old_timing);
        assert_eq!(details.max_combo, Some(old_combo));
        assert_eq!(cached.max_combo, details.max_combo);
        println!("selection long_hard map work: old {:.3} ms, cold {:.3} ms, cached {:.3} ms", before.as_secs_f64() * 1e3, cold.as_secs_f64() * 1e3, warm.as_secs_f64() * 1e3);

        let jpeg = dir.path().join("cover.jpg");
        image::RgbImage::from_fn(2560, 1440, |x, y| image::Rgb([(x % 255) as u8, (y % 255) as u8, ((x ^ y) % 255) as u8])).save(&jpeg).unwrap();
        let started = Instant::now();
        let expected = crate::menu_images::prepare(&std::fs::read(&jpeg).unwrap(), 600, 120).unwrap();
        let miss = started.elapsed();
        let decoded = super::decode_background(&std::fs::read(&jpeg).unwrap()).unwrap();
        let mut bg = super::Background::new(0);
        let key = (1, "cover.jpg".to_owned());
        bg.cover = Some((key, decoded.cover));
        let started = Instant::now();
        let encoded = std::fs::read(&jpeg).unwrap();
        let pixels = bg.cover_pixels(osu_library::SetId(1), "cover.jpg", &encoded).unwrap();
        let hit = started.elapsed();
        assert_eq!(expected, pixels);
        assert!(bg.cover_pixels(osu_library::SetId(1), "other.jpg", &encoded).is_none());
        assert!(bg.cover_pixels(osu_library::SetId(2), "cover.jpg", &encoded).is_none());
        assert!(bg.cover_pixels(osu_library::SetId(1), "cover.jpg", b"edited").is_none());
        println!("loader cover 2560x1440 JPEG: cold {:.3} ms, cached {:.3} ms", miss.as_secs_f64() * 1e3, hit.as_secs_f64() * 1e3);
    }
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/test-support/skip.rs"));
    use super::*;
    use osu_lazer::song_select::carousel::Carousel;
    use osu_lazer::song_select::criteria::FilterCriteria;

    /// How many difficulties of `sets` song select's own filter keeps for `query`, on a freshly built carousel (nothing selected).
    fn matching(sets: Vec<SetInfo>, query: &str) -> usize {
        let mut c = Carousel::new(sets);
        c.set_geometry(800.0, 190.0, 60.0);
        let mut criteria = FilterCriteria::new();
        criteria.apply_queries(query);
        c.filter(criteria);
        c.matched_beatmaps
    }

    /// A fresh library's filters see every difficulty's stored AR/CS/OD/HP before any selection (lazer filters on the stored `BeatmapDifficulty`).
    #[test]
    fn filters_on_difficulty_settings_work_before_anything_is_selected() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let hash = "a".repeat(64);
        let diff = |name: &str, ar: f64, cs: f64, od: f64, hp: f64| {
            serde_json::json!({
                "difficulty_name": name, "md5": format!("md5-{name}"), "osu_sha256": hash, "audio_file": "a.mp3", "background_file": "",
                "length_ms": 90000.0, "bpm": 180.0, "star_rating": 5.0,
                "approach_rate": ar, "circle_size": cs, "overall_difficulty": od, "drain_rate": hp,
            })
        };
        let set = |title: &str, diffs: Vec<serde_json::Value>| {
            serde_json::json!({ "online_id": null, "title": title, "artist": "A", "creator": "C", "date_added_ms": 0, "files": {},
                "title_unicode": if title == "Fast" { "速い" } else { "" }, "artist_unicode": "歌手", "difficulties": diffs })
        };
        let index = serde_json::json!({
            "schema": 1, "files_root": tmp.path(), "collections": [],
            "sets": [
                set("Fast", vec![diff("Easy", 5.0, 4.0, 5.0, 5.0), diff("Insane", 10.0, 4.0, 9.0, 6.0)]),
                set("Slow", vec![diff("Normal", 7.0, 3.5, 6.0, 3.0)]),
            ],
        });
        let path = tmp.path().join("index.json");
        std::fs::write(&path, serde_json::to_vec(&index).expect("json")).expect("write index");
        let lib = Library::open_with_cache(Some(&path), &tmp.path().join("songs"), None).expect("library");
        let sets = sets_of(&lib);
        assert_eq!(matching(sets.clone(), "速い"), 2);
        assert_eq!(matching(sets.clone(), "Fast"), 2);
        assert_eq!(matching(sets.clone(), "歌手"), 3);
        assert_eq!(matching(sets.clone(), ""), 3);
        assert_eq!(matching(sets.clone(), "ar>9"), 1, "only the AR 10 difficulty");
        assert_eq!(matching(sets.clone(), "ar>6"), 2);
        assert_eq!(matching(sets.clone(), "cs<4"), 1);
        assert_eq!(matching(sets.clone(), "od>=9"), 1);
        assert_eq!(matching(sets, "hp<5"), 1);
    }

    /// The same on this PC's real library (the oracle's index): song select's `ar>9` keeps exactly the difficulties the index stores an AR over 9 for.
    #[test]
    fn the_real_library_filters_on_ar_before_any_selection() {
        let index = crate::manifest_dir().join("../../reference/library/index.json");
        let Ok(bytes) = std::fs::read(&index) else {
            skipped!("{} is missing", index.display());
            return;
        };
        let raw: serde_json::Value = serde_json::from_slice(&bytes).expect("index json");
        let count = |f: &dyn Fn(f64) -> bool| {
            raw["sets"].as_array().expect("sets").iter().flat_map(|s| s["difficulties"].as_array().expect("difficulties")).filter(|d| d["approach_rate"].as_f64().is_some_and(f)).count()
        };
        let tmp = tempfile::tempdir().expect("temp dir");
        let lib = Library::open_with_cache(Some(&index), &tmp.path().join("songs"), None).expect("library");
        let sets = sets_of(&lib);
        let over_nine = count(&|ar| ar > 9.0);
        assert!(over_nine > 0, "the real library has AR 10 maps (is the index from before the settings were added? regenerate it with the oracle)");
        assert_eq!(matching(sets.clone(), "ar>9"), over_nine);
        assert_eq!(matching(sets, "ar<4"), count(&|ar| ar < 4.0));
    }

    #[test]
    fn the_cached_logo_follows_kiai_without_adding_carousel_beats() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("timing.osu");
        std::fs::write(&file, b"osu file format v14\n[TimingPoints]\n0,400,4,2,1,70,1,0\n800,-100,4,2,1,70,0,1\n1200,-100,4,2,1,70,0,0\n").unwrap();
        let mut cache = super::SelectionCache::default();
        for _ in 0..2 {
            let (_, details) = cache.read(&file).unwrap();
            assert_eq!(super::carousel_timing(&details.points), [Timing { time: 0.0, beat_length: 400.0, meter: 4 }]);
            let mut beat = osu_lazer::main_menu::BeatSource::default();
            crate::lazer_menu::set_points(&mut beat, Some(details.points));
            for (t, kiai) in [(799.0, false), (800.0, true), (1199.0, true), (1200.0, false)] {
                crate::lazer_menu::set_clock(&mut beat, Some(t));
                assert_eq!(beat.is_kiai_time(), kiai);
            }
        }
    }

    #[test]
    fn the_beat_index_follows_the_timing_point() {
        let timing = [Timing { time: 1000.0, beat_length: 500.0, meter: 4 }, Timing { time: 3000.0, beat_length: 250.0, meter: 3 }];
        let mut b = BeatTracker::default();
        assert_eq!(b.update(&timing, 1100.0), Some((0, 500.0, 4)));
        assert_eq!(b.update(&timing, 1400.0), None, "same beat");
        assert_eq!(b.update(&timing, 1600.0), Some((1, 500.0, 4)));
        // the second point starts its own count
        assert_eq!(b.update(&timing, 3010.0), Some((0, 250.0, 3)));
        // before the first point the index is negative
        b.reset();
        assert_eq!(b.update(&timing, 700.0), Some((-1, 500.0, 4)));
    }

    #[test]
    fn timing_points_keep_only_uninherited_ones() {
        let osu = b"osu file format v14\n[TimingPoints]\n0,400,4,1,0,100,1,0\n1000,-50,4,1,0,100,0,0\n2000,500,3,1,0,100,1,1\n[Colours]\n";
        let early = b"osu file format v4\n[TimingPoints]\n100,500,3\n";
        assert_eq!(parse_timing(early)[0].time, 124.0);
        assert_eq!(crate::lazer_menu::parse_control_points(early).0[0].time, 124.0);
        let t = parse_timing(osu);
        assert_eq!(t, vec![Timing { time: 0.0, beat_length: 400.0, meter: 4 }, Timing { time: 2000.0, beat_length: 500.0, meter: 3 }]);
    }

    /// A 440 Hz sine as a WAV (stereo, 32-bit float, 48 kHz).
    fn sine_wav(frames: usize) -> Vec<u8> {
        let mut data = Vec::with_capacity(frames * 8);
        for i in 0..frames {
            let v = (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5;
            data.extend_from_slice(&v.to_le_bytes());
            data.extend_from_slice(&v.to_le_bytes());
        }
        crate::wav_bytes(2, 48_000, 32, &data)
    }

    /// How many frames of the left channel sound after a play: the position of the last loud frame.
    fn sounding_frames(dev: &mut osu_audio::FakeAudioDevice, at_least: usize) -> usize {
        let mut left = Vec::new();
        while left.len() < at_least {
            left.extend(dev.step().as_chunks::<2>().0.iter().map(|f| f[0]));
        }
        left.iter().rposition(|s| s.abs() > 1e-3).map_or(0, |p| p + 1)
    }

    #[test]
    fn a_sample_with_a_frequency_plays_pitched_by_the_ratio() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Samples.SongSelect.tone.wav"), sine_wav(9_600)).unwrap();
        let (engine, mut dev) = AudioEngine::new_fake(
            osu_audio::AudioConfig::default(),
            osu_audio::FakeDeviceConfig { sample_rate: 48_000, channels: 2, buffer_frames: 480, output_delay: std::time::Duration::from_millis(5) },
        );
        let mut bank = SampleBank::new(Some(dir.path().to_path_buf()));
        let sample = |frequency: f64| HostSample { name: "SongSelect/tone".into(), frequency, volume: 1.0, balance: 0.0 };
        dev.step();
        // 9600 frames at the file's own pitch, half of that at twice the frequency, double at half (lazer's `Frequency` on the channel)
        for (frequency, want) in [(1.0, 9_600usize), (2.0, 4_800), (0.5, 19_200), (1.25, 7_680)] {
            bank.play(&engine, &sample(frequency));
            let got = sounding_frames(&mut dev, want + 4_800);
            assert!(got.abs_diff(want) <= 6, "frequency {frequency}: {got} frames, want {want}");
        }
        // a name with no file stays silent and is not looked for again
        bank.play(&engine, &HostSample { name: "SongSelect/nothing".into(), frequency: 1.5, volume: 1.0, balance: 0.0 });
        assert_eq!(sounding_frames(&mut dev, 960), 0);
        assert_eq!(bank.loaded.len(), 2);
    }

    #[test]
    fn a_cached_song_select_hover_survives_play_cleanup_and_device_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let name = "SongSelect/hover";
        std::fs::write(dir.path().join("Samples.SongSelect.hover.wav"), sine_wav(960)).unwrap();
        let device_cfg = osu_audio::FakeDeviceConfig::default();
        let (engine, mut dev) = AudioEngine::new_fake(osu_audio::AudioConfig::default(), device_cfg.clone());
        let mut bank = SampleBank::new(Some(dir.path().to_owned()));
        let hover = bank.id_of(&engine, name).unwrap();
        let mut cache = crate::session::SampleCache::default();
        cache.use_skin(&engine, Some("first skin"));
        let map_sample = sine_wav(480);
        let old = engine.load_sample(map_sample.clone()).unwrap();
        let sample = HostSample { name: name.into(), frequency: 1.0, volume: 1.0, balance: 0.0 };
        assert!(engine.play_sample_with(hover, 1.0, 0.0));
        let expected = [dev.step().to_vec(), dev.step().to_vec()];
        assert!(expected[1].iter().any(|&v| v != 0.0));

        cache.end_play(&engine);
        cache.use_skin(&engine, Some("next skin"));
        assert_ne!(engine.load_sample(map_sample).unwrap(), old);
        let mut second_bank = SampleBank::new(Some(dir.path().to_owned()));
        assert_eq!(second_bank.id_of(&engine, name), Some(hover));
        assert_eq!(bank.id_of(&engine, name), Some(hover));
        bank.play(&engine, &sample);
        assert_eq!(dev.step(), expected[0]);
        assert_eq!(dev.step(), expected[1]);

        let mut reopened = engine.reopen_fake(device_cfg).unwrap();
        bank.play(&engine, &sample);
        assert_eq!(reopened.step(), expected[0]);
        assert_eq!(reopened.step(), expected[1]);
    }

    /// The picture behind the screens through the renderer: sharp at blur 0 (a picture of any size, cut to fill the window), blurred on
    /// the GPU at lazer's sigma (the frame buffer scaled down by `calculateBlurDownscale`), dimmed by the colour the caller gives.
    #[test]
    fn the_background_is_drawn_sharp_and_blurred_on_the_gpu() {
        let cfg = osu_render::RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
        let Ok(mut r) = pollster::block_on(Renderer::new_offscreen(320, 180, cfg)) else {
            skipped!("no usable GPU adapter");
            return;
        };
        // a 400 x 200 picture (wider than the window: cut at the sides): black and white blocks of 50 px
        let (pw, ph) = (400u32, 200u32);
        let mut rgba = Vec::new();
        for y in 0..ph {
            for x in 0..pw {
                let g = if (x / 50 + y / 50) % 2 == 0 { 255u8 } else { 0 };
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
        }
        let mut bg = Background::new(BG_BUFFER_ID);
        bg.show_fading_in(&mut r, &rgba, [pw, ph]);
        assert_eq!(bg.fade.layers().next(), Some((0, 0.0)));
        bg.fade.advance(background::CROSSFADE_MS);
        assert_eq!(bg.fade.layers().next(), Some((0, 1.0)));
        let render_in = |bg: &Background, r: &mut Renderer, stack: Option<&background::BackgroundStack>| {
            let mut scene = Scene::new();
            bg.draw_with(&mut scene, 320.0, 180.0, 0.9, stack);
            r.render(&scene).unwrap();
            r.read_pixels().unwrap()
        };
        let render = |bg: &Background, r: &mut Renderer| render_in(bg, r, None);
        bg.set_blur(0.0);
        let sharp = render(&bg, &mut r);
        // the window shows the picture's middle 360 x 180 of 400 x 200 (cover), scaled by 320/360: a block edge at picture x = 150
        // is at window x = (150 - 20) * 320 / 360 = 115.6; the colour is dimmed to 0.9
        let at = |img: &image::RgbaImage, x: u32, y: u32| img.get_pixel(x, y).0[0];
        assert!(at(&sharp, 100, 30) >= 224 && at(&sharp, 130, 30) <= 4, "sharp: {} {}", at(&sharp, 100, 30), at(&sharp, 130, 30));
        bg.set_blur(20.0);
        // the blur moves to its target over 800 ms
        assert_eq!(bg.blur.value(), 0.0);
        bg.blur.advance(background::BLUR_FADE_MS);
        let blurred = render(&bg, &mut r);
        // the edge is a ramp now, and the middle of a block is no longer pure
        let (a, b, c) = (at(&blurred, 100, 30), at(&blurred, 116, 30), at(&blurred, 130, 30));
        assert!(a > b && b > c && b > 40 && b < 190, "blurred ramp across the edge: {a} {b} {c}");
        // the blur does not make the picture brighter or darker overall (within the border it smears into)
        let mean = |img: &image::RgbaImage| img.pixels().map(|p| u64::from(p.0[0])).sum::<u64>() as f64 / (320.0 * 180.0);
        assert!((mean(&blurred) - mean(&sharp)).abs() < 6.0, "mean {} vs {}", mean(&blurred), mean(&sharp));

        // The player and song select share the same filter. At 80% user blur
        // the picture must match song select, including cropping and dim (both in the player's place in the screen stack).
        let stack = background::BackgroundStack::settled(PLAY_PARALLAX);
        let blurred = render_in(&bg, &mut r, Some(&stack));
        bg.set_blur(0.0);
        bg.blur.advance(background::BLUR_FADE_MS);
        let sharp = render_in(&bg, &mut r, Some(&stack));
        let mut play = PlayBackground::upload(&mut r, &rgba, [pw, ph], 20.0).unwrap();
        let mut scene = Scene::new();
        let mut draw = |r: &mut Renderer, brightness, cinema| {
            scene.clear();
            scene.set_window_space(true);
            play.draw(&mut scene, [320.0, 180.0], brightness, 0.8, cinema);
            let stats = r.render(&scene).unwrap();
            (r.read_pixels().unwrap(), stats)
        };
        let (filtered, stats) = draw(&mut r, 0.9, false);
        assert_eq!(filtered, blurred);
        assert_eq!(stats.fb_redraws, 1);
        let (dimmed, stats) = draw(&mut r, 0.45, false);
        assert_eq!((stats.fb_redraws, stats.fb_reused), (0, 1));
        assert!(mean(&dimmed) < mean(&filtered));
        let (unfiltered, stats) = draw(&mut r, 0.9, true);
        assert_eq!(unfiltered, sharp);
        assert_eq!(stats.fb_redraws, 0);
        let picture = play.picture.id;
        play.release(&mut r);
        assert!(r.picture_size(picture).is_none());
    }

    /// The picture behind the screens against lazer's own `Background` (oracle `ui-tree background` with `BlurTo(sigma)` on a 1000 x 700
    /// picture, window 1920 x 1080, colour 0.9; goldens in `reference/golden/ui/background-blur`, two fresh runs gave identical
    /// pictures): sharp, and the three blurs of the screens. Measured: mean 0.000/255 and 1/255 at most, at every sigma; a wrong sigma or
    /// buffer scale is off by several 255ths on average.
    #[cfg_attr(not(windows), ignore = "pixel compare against Direct3D-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver")]
    #[test]
    fn the_background_matches_lazers_blurred_background() {
        // 1920 x 1080 and 1366 x 768 (`background-blur-768`, the UI's own size): lazer's sigma is in frame buffer pixels at both sizes
        for (folder, w, h) in [
            ("background-blur", 1920u32, 1080u32),
            ("background-blur-768", 1366, 768),
            // a 2560 x 1440 picture of fine detail, drawn into smaller frame buffers (the way a real map picture is)
            ("background-blur-big/1080", 1920, 1080),
            ("background-blur-big/768", 1366, 768),
        ] {
            background_matches_at(folder, w, h);
        }
    }

    fn background_matches_at(folder: &str, w: u32, h: u32) {
        let dir = crate::manifest_dir().join("../../reference/golden/ui").join(folder);
        let Ok(picture) = image::open(dir.join("picture.png")) else {
            skipped!("{} is missing", dir.display());
            return;
        };
        let cfg = osu_render::RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
        let Ok(mut r) = pollster::block_on(Renderer::new_offscreen(w, h, cfg)) else {
            skipped!("no usable GPU adapter");
            return;
        };
        let rgba = picture.to_rgba8();
        let id = r.create_picture(rgba.as_raw(), rgba.width(), rgba.height()).expect("picture");
        for (sigma, mean_limit, over_limit) in [(0.0f32, 0.05, 0u32), (10.0, 0.05, 0), (15.0, 0.05, 0), (20.0, 0.05, 0)] {
            if !dir.join(format!("blur{sigma}.t300.png")).exists() {
                continue;
            }
            let mut bg = Background::new(BG_BUFFER_ID);
            bg.slots[bg.fade.show_new()] = Some(Picture { id, size: [rgba.width(), rgba.height()] });
            bg.fade.advance(1000.0);
            bg.set_blur(sigma);
            let mut scene = Scene::new();
            bg.draw_with(&mut scene, w as f32, h as f32, 0.9, None);
            r.render(&scene).unwrap();
            let ours = r.read_pixels().unwrap();
            let theirs = image::open(dir.join(format!("blur{sigma}.t300.png"))).expect("golden").to_rgba8();
            assert_eq!(ours.dimensions(), theirs.dimensions());
            let (mut sum, mut over, mut worst) = (0u64, 0u32, 0u8);
            for (a, b) in ours.pixels().zip(theirs.pixels()) {
                let d = (0..3).map(|c| a.0[c].abs_diff(b.0[c])).max().unwrap_or(0);
                sum += (0..3).map(|c| u64::from(a.0[c].abs_diff(b.0[c]))).sum::<u64>();
                over += u32::from(d > 8);
                worst = worst.max(d);
            }
            let mean = sum as f64 / (f64::from(w) * f64::from(h) * 3.0);
            eprintln!("{w}x{h} blur {sigma}: mean {mean:.3}/255, {over} pixels over 8, largest {worst}");
            // the big fine-detail picture is shrunk into the buffer by a plain linear sample: it differs in the last 255ths (measured
            // 0.12 mean, 4 at most), so it has a looser mean limit; a wrong sigma or scale is several 255ths on average
            let mean_limit = if folder.contains("big") { 0.3 } else { mean_limit };
            assert!(mean < mean_limit, "{w}x{h} blur {sigma}: differs from lazer's by {mean:.3}/255 on average");
            assert!(over <= over_limit, "blur {sigma}: {over} pixels differ by more than 8/255");
        }
    }

    /// One set of two difficulties in a temporary library index (md5s `md5-a` / `md5-b`).
    pub(crate) fn two_difficulty_library() -> (tempfile::TempDir, Arc<Library>) {
        let tmp = tempfile::tempdir().expect("temp dir");
        let hash = "a".repeat(64);
        let diff = |name: &str, md5: &str| {
            serde_json::json!({
                "difficulty_name": name, "md5": md5, "osu_sha256": hash, "audio_file": "a.mp3", "background_file": "",
                "length_ms": 90000.0, "bpm": 180.0, "star_rating": 5.0,
                "approach_rate": 9.0, "circle_size": 4.0, "overall_difficulty": 8.0, "drain_rate": 5.0,
            })
        };
        let index = serde_json::json!({
            "schema": 1, "files_root": tmp.path(), "collections": [],
            "sets": [{ "online_id": null, "title": "T", "artist": "A", "creator": "C", "date_added_ms": 0, "files": {},
                "difficulties": [diff("Normal", "md5-a"), diff("Insane", "md5-b")] }],
        });
        let path = tmp.path().join("index.json");
        std::fs::write(&path, serde_json::to_vec(&index).expect("json")).expect("write index");
        let lib = Library::open_with_cache(Some(&path), &tmp.path().join("songs"), None).expect("library");
        (tmp, Arc::new(lib))
    }

    /// The data prepared beside a library open is exactly the data making it on the spot used to make (the sets
    /// and lazers's collections with osu-rs's own applied over them), so handing it to the screen changes nothing
    /// the player sees: it only moves the clone walk off the window thread.
    #[test]
    fn prepared_select_is_the_data_making_it_on_the_spot_makes() {
        let (_tmp, lib) = two_difficulty_library();
        let prep = PreparedSelect::prepare(&lib);
        assert_eq!(prep.sets, sets_of(&lib));
        let expected = current_collections(&lib);
        assert_eq!(prep.collections, expected);
    }

    /// A screen built from the prepared data shows that library's sets, with the preparation's collections
    /// version as seen (an external change after the preparation is then re-read on the first frame, as usual).
    #[test]
    fn a_screen_built_from_prepared_data_shows_that_library() {
        let (_tmp, lib) = two_difficulty_library();
        let prep = PreparedSelect::prepare(&lib);
        let version = prep.collections_version;
        let mut select = LazerSelect::new_prepared(Arc::clone(&lib), FontStore::new(100.0), std::path::PathBuf::new(), [1280.0, 720.0], Some(prep));
        assert_eq!(select.collections_seen_version, version);
        assert_eq!(select.host.screen.model.sets, sets_of(&lib));
        select.select(0, 1);
        assert_eq!(select.host.screen.selected, Some((0, 1)));
    }

    #[test]
    fn a_preparation_from_another_library_is_refused() {
        let (_tmp, lib) = two_difficulty_library();
        let (_other, other) = two_difficulty_library();
        assert!(PreparedSelect::prepare(&other).for_library(&lib).is_none());
        let mut prep = PreparedSelect::prepare(&other);
        prep.sets[0].title = "wrong library".into();
        let select = LazerSelect::new_prepared(Arc::clone(&lib), FontStore::new(100.0), std::path::PathBuf::new(), [1280.0, 720.0], Some(prep));
        assert_eq!(select.host.screen.model.sets, sets_of(&lib), "the fallback makes this library's sets");
    }

    /// A reopened library swaps in the sets prepared for it beside the reopen; a preparation made for the old
    /// library is refused there too and the new sets are made on the spot, as `replace_library` always did.
    #[test]
    fn replace_library_prepared_takes_the_new_librarys_prepared_sets() {
        let (_tmp, lib) = two_difficulty_library();
        let mut select = LazerSelect::new(Arc::clone(&lib), FontStore::new(100.0), std::path::PathBuf::new(), [1280.0, 720.0]);
        // A second library: two sets, so a preparation for the first (one set) cannot be mistaken for its own.
        let tmp2 = tempfile::tempdir().expect("temp dir");
        let diff = |name: &str| serde_json::json!({"difficulty_name": name, "md5": "m", "osu_sha256": "a".repeat(64), "audio_file": "a.mp3", "background_file": "", "length_ms": 1.0, "bpm": 1.0});
        let set = |title: &str| serde_json::json!({"title": title, "artist": "A2", "creator": "C2", "files": {}, "difficulties": [diff("N")]});
        let index = serde_json::json!({"schema": 1, "files_root": tmp2.path(), "collections": [], "sets": [set("Second"), set("Third")]});
        let path = tmp2.path().join("index.json");
        std::fs::write(&path, serde_json::to_vec(&index).expect("json")).expect("write index");
        let lib2 = Arc::new(Library::open_with_cache(Some(&path), &tmp2.path().join("songs"), None).expect("library"));

        select.replace_library_prepared(Arc::clone(&lib2), Some(PreparedSelect::prepare(&lib)));
        assert_eq!(select.host.screen.model.sets, sets_of(&lib2), "the old library's preparation is refused, this library's sets are made");

        select.replace_library_prepared(Arc::clone(&lib2), Some(PreparedSelect::prepare(&lib2)));
        assert_eq!(select.host.screen.model.sets, sets_of(&lib2), "the prepared sets are the new library's");
        assert_eq!(select.host.screen.model.sets[0].title, "Second");
    }

    /// Grouping by Rank Achieved reads the local scores (lazer: `BeatmapCarousel.GetBeatmapInfoGuidToTopRankMapping`):
    /// the difficulty with a saved S groups under S, the other stays Unplayed; clearing its scores puts it back.
    #[test]
    fn grouping_by_rank_achieved_reads_the_local_scores() {
        // `scores::test_lock`: this test imports into and clears from the process-wide score store.
        let _lock = crate::scores::test_lock();
        use osu_lazer::song_select::carousel::Model;
        use osu_lazer::song_select::criteria::GroupMode;

        let Ok(r) = pollster::block_on(Renderer::new_offscreen(1280, 720, Default::default())) else {
            skipped!("no usable GPU adapter");
            return;
        };
        let mut render_host = r;
        let (_tmp, lib) = two_difficulty_library();
        let mut rec = crate::scores::tests::sample("md5-a", 900_000, 1, true);
        rec.rank = "S".to_string();
        crate::scores::import_lazer(vec![rec]);
        let mut select = LazerSelect::new(lib, FontStore::new(100.0), std::path::PathBuf::new(), [1280.0, 720.0]);
        select.host.screen.filter.set_group(&mut select.host.tree, GroupMode::RankAchieved);
        for t in [0.0, 400.0, 800.0] {
            select.set_manual_clock(t);
            select.frame(None, &mut render_host);
        }
        let titles = |select: &LazerSelect| -> Vec<String> {
            select.host.screen.model.items.iter().filter_map(|it| match it.model { Model::Group(k) => Some(select.host.screen.model.group_def(k).title.clone()), _ => None }).collect()
        };
        assert_eq!(titles(&select), ["S", "Unplayed"], "the scored difficulty groups under its rank");

        crate::scores::import_lazer(Vec::new());
        for t in [1200.0, 1600.0] {
            select.set_manual_clock(t);
            select.frame(None, &mut render_host);
        }
        assert_eq!(titles(&select), ["Unplayed"], "after the imported plays go, no difficulty has a rank");
        crate::scores::import_lazer(Vec::new());
    }

    /// The "Show converts" toggle saves its new value (like the star bounds), so `follow_settings` does not snap
    /// it back on the next frame.
    #[test]
    fn the_show_converts_toggle_saves_its_value() {
        let Ok(r) = pollster::block_on(Renderer::new_offscreen(1280, 720, Default::default())) else {
            skipped!("no usable GPU adapter");
            return;
        };
        let mut render_host = r;
        crate::settings::update_live(|s| s.show_converted_beatmaps = true);
        let (_tmp, lib) = two_difficulty_library();
        let mut select = LazerSelect::new(lib, FontStore::new(100.0), std::path::PathBuf::new(), [1280.0, 720.0]);
        for t in [0.0, 100.0] {
            select.set_manual_clock(t);
            select.frame(None, &mut render_host);
        }
        assert!(select.host.screen.filter.create_criteria().allow_converted_beatmaps, "converts on at first");

        // click the toggle (the `ShearedToggleButton` of the filter control), through the host's mouse routing
        let mut toggle = None;
        let mut stack = vec![select.host.screen.filter.root];
        while let Some(n) = stack.pop() {
            let node = select.host.tree.node(n);
            if node.type_name == Some("ShearedToggleButton") && node.is_present() {
                toggle = Some(n);
                break;
            }
            stack.extend(node.children.iter().rev().copied());
        }
        let toggle = toggle.expect("the show converts toggle");
        let quad = select.host.tree.screen_space_draw_quad(toggle);
        select.host.mouse_move((quad.tl.x + quad.br.x) / 2.0, (quad.tl.y + quad.br.y) / 2.0);
        select.host.mouse_button(osu_ui::MouseButton::Left, true);
        select.set_manual_clock(200.0);
        select.frame(None, &mut render_host);
        select.host.mouse_button(osu_ui::MouseButton::Left, false);
        for t in [300.0, 400.0] {
            select.set_manual_clock(t);
            select.frame(None, &mut render_host);
        }
        assert!(!crate::settings::show_converted_beatmaps(), "the toggle saved its new value");
        assert!(!select.host.screen.filter.create_criteria().allow_converted_beatmaps, "and stays off (no snap back)");
        crate::settings::update_live(|s| s.show_converted_beatmaps = true);
    }
}

#[cfg(test)]
mod star_tests {
    use super::pp_mods;

    /// The mods the carousel's stars are rated for are the practice options as osu-pp takes them; options that change nothing are "no change".
    #[test]
    fn options_become_osu_pp_mods() {
        let none = osu_menu::PlayOptions::default();
        assert_eq!(pp_mods(&none), (osu_pp::Mods::NOMOD, false));
        let mut o = osu_menu::PlayOptions { hard_rock: true, hidden: true, ..Default::default() };
        let (m, changes) = pp_mods(&o);
        assert!(changes);
        assert_eq!(m.bits, 8 | 16);
        assert_eq!(m.clock_rate, None);
        o.speed = 1.5;
        let (m, changes) = pp_mods(&o);
        assert!(changes);
        assert_eq!(m.clock_rate, Some(1.5));
        let o = osu_menu::PlayOptions { ar: Some(9.5), ..Default::default() };
        assert!(pp_mods(&o).1);
    }

    /// Relax, Autopilot and the map mods change the rating, so they reach osu-pp (and its cache key); No Fail, Spun Out and Blinds do not.
    #[test]
    fn automation_and_map_mods_change_the_rating() {
        let rx = osu_menu::PlayOptions { assist: osu_menu::AssistOptions { relax: true, ..Default::default() }, ..Default::default() };
        let (m, changes) = pp_mods(&rx);
        assert!(changes && m.bits == 128);
        let ap = osu_menu::PlayOptions { assist: osu_menu::AssistOptions { autopilot: true, ..Default::default() }, ..Default::default() };
        assert!(pp_mods(&ap).1 && pp_mods(&ap).0.bits == 8192);
        let rd = osu_menu::PlayOptions { map_mods: osu_menu::MapModOptions { random: Some(osu_menu::RandomOptions { seed: Some(7), angle_sharpness: 7.0 }), ..Default::default() }, ..Default::default() };
        let (m, changes) = pp_mods(&rd);
        assert!(changes && m.random.map(|r| r.seed) == Some(7) && m.bits & osu_pp::Mods::RANDOM_BIT != 0);
        // the cache keys of a plain and a mirrored rating differ
        let mr = osu_menu::PlayOptions { map_mods: osu_menu::MapModOptions { mirror: Some(0), ..Default::default() }, ..Default::default() };
        assert_ne!(osu_library::ModsKey::from(&pp_mods(&mr).0), osu_library::ModsKey::from(&osu_pp::Mods::NOMOD));
        // two seeds, two reflections and two angle sharpnesses of one map are three different ratings in the cache
        let key = |o: &osu_menu::PlayOptions| osu_library::ModsKey::from(&pp_mods(o).0);
        let rd_of = |seed: i32, sharp: f32| osu_menu::PlayOptions { map_mods: osu_menu::MapModOptions { random: Some(osu_menu::RandomOptions { seed: Some(seed), angle_sharpness: sharp }), ..Default::default() }, ..Default::default() };
        assert_eq!(key(&rd_of(7, 7.0)), key(&rd_of(7, 7.0)));
        assert_ne!(key(&rd_of(7, 7.0)), key(&rd_of(8, 7.0)));
        assert_ne!(key(&rd_of(7, 7.0)), key(&rd_of(7, 9.0)));
        let mr_of = |r: u8| osu_menu::PlayOptions { map_mods: osu_menu::MapModOptions { mirror: Some(r), ..Default::default() }, ..Default::default() };
        assert_ne!(key(&mr_of(0)), key(&mr_of(1)));
        let nf = osu_menu::PlayOptions { no_fail: true, blinds: true, assist: osu_menu::AssistOptions { spun_out: true, ..Default::default() }, ..Default::default() };
        assert_eq!(pp_mods(&nf), (osu_pp::Mods::NOMOD, false));
    }
}
