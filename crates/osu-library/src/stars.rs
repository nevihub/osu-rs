//! Star ratings for maps that have none (stable's Songs folder, lazer maps without a stored value), worked out on a
//! background thread with `osu-pp` (rosu-pp) and kept in a cache file keyed by the md5 of the `.osu` file, so each
//! map is rated once.
//!
//! The menu never waits on this: [`Library::open_with_stable`](crate::Library::open_with_stable) only reads the
//! cache file (one read, ~25 bytes per map) and fills in what it finds. [`StarWorker`] rates the rest with a
//! small crew of threads at the lowest priority and hands the results over in batches: the menu polls
//! [`StarWorker::generation`] (an atomic) and, when it changed, calls [`StarWorker::drain`] and
//! [`Library::apply_stars`](crate::Library::apply_stars). Nothing the menu touches is behind a lock the worker holds
//! for more than a push.

use crate::cache::{checksum, In, Out};
use crate::{DifficultyRef, Library, SetFiles};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAGIC: &[u8; 8] = b"OSRSSTR\0";
const VERSION: u32 = 1;
/// Bump when `osu-pp` / rosu-pp is upgraded: old values are then rated again.
const CALC_VERSION: u32 = 2; // 2: osu-pp rates with its port of lazer 2026.1203's OsuDifficultyCalculator, not rosu-pp
const END: u64 = 0x4F53_5253_5354_5221;
/// Stored for a map that cannot be rated (not osu!standard, undecodable), so it is not tried again.
const FAILED: f64 = -1.0;

/// How often the worker hands over results and saves the cache.
const BATCH_MAX: usize = 256;
const BATCH_EVERY: Duration = Duration::from_millis(400);
const SAVE_EVERY: Duration = Duration::from_secs(20);

type Md5 = [u8; 16];

/// The cache file inside `cache_dir`.
pub fn star_cache_file(cache_dir: &Path) -> PathBuf {
    cache_dir.join(format!("star-ratings-v1-calc{CALC_VERSION}.bin"))
}

/// The file every calculator before version 2 wrote; read only, for ratings to show until a map is rated again.
fn old_star_cache_file(cache_dir: &Path) -> PathBuf {
    cache_dir.join("star-ratings-v1.bin")
}

fn parse_md5(s: &str) -> Option<Md5> {
    let b = s.as_bytes();
    if b.len() != 32 {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, o) in out.iter_mut().enumerate() {
        let h = (b[2 * i] as char).to_digit(16)?;
        let l = (b[2 * i + 1] as char).to_digit(16)?;
        *o = (h * 16 + l) as u8;
    }
    Some(out)
}

/// Ratings by map md5; a negative value marks a map that cannot be rated. Empty when the file is missing or damaged.
pub(crate) fn load(cache_dir: &Path) -> HashMap<Md5, f64> {
    let Ok(b) = std::fs::read(star_cache_file(cache_dir)) else { return HashMap::new() };
    decode(&b, true).unwrap_or_default()
}

/// Like [`load`], but also takes ratings an older calculator wrote: shown until the worker has rated the map again.
fn load_any(cache_dir: &Path) -> HashMap<Md5, f64> {
    let mut m = std::fs::read(old_star_cache_file(cache_dir)).ok().and_then(|b| decode(&b, false)).unwrap_or_default();
    m.extend(load(cache_dir));
    m
}

fn decode(b: &[u8], current_calc_only: bool) -> Option<HashMap<Md5, f64>> {
    let body_len = b.len().checked_sub(16)?;
    if u64::from_le_bytes(b[body_len + 8..].try_into().ok()?) != END || u64::from_le_bytes(b[body_len..body_len + 8].try_into().ok()?) != checksum(&b[..body_len]) {
        return None;
    }
    let mut i = In { b: &b[..body_len], at: 0 };
    if i.take(8)? != MAGIC || i.u32()? != VERSION || (i.u32()? != CALC_VERSION && current_calc_only) {
        return None;
    }
    let n = i.count(24)?;
    let mut m = HashMap::with_capacity(n);
    for _ in 0..n {
        let k: Md5 = i.take(16)?.try_into().ok()?;
        m.insert(k, i.f64()?);
    }
    (i.at == i.b.len()).then_some(m)
}

fn save(cache_dir: &Path, m: &HashMap<Md5, f64>) -> bool {
    let mut o = Out(Vec::with_capacity(m.len() * 24 + 64));
    o.0.extend_from_slice(MAGIC);
    o.u32(VERSION);
    o.u32(CALC_VERSION);
    o.u32(m.len() as u32);
    for (k, v) in m {
        o.0.extend_from_slice(k);
        o.f64(*v);
    }
    let sum = checksum(&o.0);
    o.u64(sum);
    o.u64(END);
    if std::fs::create_dir_all(cache_dir).is_err() {
        return false;
    }
    let file = star_cache_file(cache_dir);
    let tmp = file.with_extension(format!("tmp{}", std::process::id()));
    if std::fs::write(&tmp, o.0).is_err() {
        return false;
    }
    if std::fs::rename(&tmp, &file).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    true
}

/// Fills `star_rating` from the cache file for every difficulty that has none. Returns how many were filled.
pub(crate) fn fill_from_cache(sets: &mut [crate::BeatmapSet], cache_dir: &Path) -> usize {
    let m = load_any(cache_dir);
    if m.is_empty() {
        return 0;
    }
    let mut n = 0;
    for d in sets.iter_mut().flat_map(|s| s.difficulties.iter_mut()) {
        if d.star_rating.is_none()
            && let Some(k) = d.md5.as_deref().and_then(parse_md5)
            && let Some(&v) = m.get(&k)
            && v >= 0.0
        {
            d.star_rating = Some(v);
            n += 1;
        }
    }
    n
}

/// One new star rating, for [`Library::apply_stars`].
#[derive(Debug, Clone, PartialEq)]
pub struct StarUpdate {
    pub at: DifficultyRef,
    /// The difficulty's md5; `apply_stars` ignores an update whose md5 no longer matches what is at `at`.
    pub md5: String,
    pub stars: f64,
}

struct Job {
    at: DifficultyRef,
    md5: String,
    key: Md5,
    path: PathBuf,
}

#[derive(Default)]
struct Shared {
    generation: AtomicU64,
    done: AtomicUsize,
    total: AtomicUsize,
    finished: AtomicBool,
    cancel: AtomicBool,
    paused: AtomicBool,
    /// Nanoseconds spent in the calculator (read and decode included), for measuring.
    busy_ns: AtomicU64,
}

/// The background rater. Dropping it stops the thread (after the map in hand) and saves what it has.
pub struct StarWorker {
    shared: Arc<Shared>,
    rx: Mutex<Receiver<Vec<StarUpdate>>>,
}

impl StarWorker {
    /// Starts rating every difficulty of `lib` that has no star rating and is not in the cache file. Reads `.osu`
    /// files only; the only write is the cache file in `cache_dir`. Returns at once.
    pub fn start(lib: &Library, cache_dir: &Path) -> Self {
        let shared = Arc::new(Shared::default());
        let (tx, rx) = channel();
        let known = load(cache_dir);
        let jobs = jobs_for(lib, &known);
        shared.total.store(jobs.len(), Ordering::Relaxed);
        if jobs.is_empty() {
            shared.finished.store(true, Ordering::Release);
        } else {
            let sh = Arc::clone(&shared);
            let dir = cache_dir.to_path_buf();
            let spawned = std::thread::Builder::new().name("star-rating".into()).spawn(move || run(jobs, known, &dir, &sh, &tx));
            if spawned.is_err() {
                shared.finished.store(true, Ordering::Release);
            }
        }
        Self { shared, rx: Mutex::new(rx) }
    }

    /// Changes whenever [`StarWorker::drain`] has something new. One atomic load: call it every frame.
    pub fn generation(&self) -> u64 {
        self.shared.generation.load(Ordering::Acquire)
    }

    /// The ratings found since the last call (empty when none; allocates nothing then).
    pub fn drain(&self) -> Vec<StarUpdate> {
        let rx = self.rx.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = Vec::new();
        while let Ok(mut batch) = rx.try_recv() {
            if all.is_empty() {
                all = std::mem::take(&mut batch);
            } else {
                all.append(&mut batch);
            }
        }
        all
    }

    /// Maps rated so far (including ones that could not be rated), and the number to rate in all.
    pub fn counts(&self) -> (usize, usize) {
        (self.shared.done.load(Ordering::Relaxed), self.shared.total.load(Ordering::Relaxed))
    }

    pub fn is_finished(&self) -> bool {
        self.shared.finished.load(Ordering::Acquire)
    }

    /// Stops the thread before its next map (`true`) or lets it go on (`false`): a play is no place for disk reads.
    pub fn set_paused(&self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Relaxed);
    }

}

impl Drop for StarWorker {
    fn drop(&mut self) {
        self.shared.cancel.store(true, Ordering::Relaxed);
    }
}

fn jobs_for(lib: &Library, known: &HashMap<Md5, f64>) -> Vec<Job> {
    let mut jobs = Vec::new();
    for (si, set) in lib.sets.iter().enumerate() {
        for (di, d) in set.difficulties.iter().enumerate() {
            // lazer's own rating is final; any other rating came from the cache, maybe from an older calculator
            if d.star_rating.is_some() && matches!(set.files, SetFiles::Lazer(_)) {
                continue;
            }
            let Some(md5) = d.md5.as_ref() else { continue };
            let Some(key) = parse_md5(md5) else { continue };
            if known.contains_key(&key) {
                continue;
            }
            let path = match &set.files {
                SetFiles::Lazer(_) => match lib.lazer_root.as_ref().and_then(|r| crate::lazer::hash_path(r, &d.osu_ref).ok()) {
                    Some(p) => p,
                    None => continue,
                },
                SetFiles::Dir { dir, .. } | SetFiles::Folder(dir) => dir.join(&d.osu_ref),
            };
            jobs.push(Job { at: DifficultyRef { set: crate::SetId(si), index: di }, md5: md5.clone(), key, path });
        }
    }
    jobs
}

/// One map rated by a crew worker: cache key, rating (`None` if it could not be rated), menu update if rated.
type Rated = (Md5, Option<f64>, Option<StarUpdate>);

/// A crew worker: claims maps one by one (an atomic counter, so a paused/cancelled crew stops together), rates each, hands the result to [`run`].
fn rate_worker(jobs: &[Job], next: &AtomicUsize, sh: &Shared, tx: &Sender<Rated>) {
    lower_priority();
    loop {
        while sh.paused.load(Ordering::Relaxed) && !sh.cancel.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(50));
        }
        if sh.cancel.load(Ordering::Relaxed) {
            break;
        }
        let Some(job) = jobs.get(next.fetch_add(1, Ordering::Relaxed)) else { break };
        let t = Instant::now();
        let r = std::fs::read(&job.path).ok().and_then(|b| osu_pp::stars(&b, &osu_pp::Mods::NOMOD).ok()).filter(|s| s.is_finite() && *s >= 0.0);
        sh.busy_ns.fetch_add(t.elapsed().as_nanos() as u64, Ordering::Relaxed);
        let update = r.map(|stars| StarUpdate { at: job.at, md5: job.md5.clone(), stars });
        if tx.send((job.key, r, update)).is_err() {
            break;
        }
    }
}

fn run(jobs: Vec<Job>, mut cache: HashMap<Md5, f64>, dir: &Path, sh: &Shared, tx: &Sender<Vec<StarUpdate>>) {
    lower_priority();
    let mut batch: Vec<StarUpdate> = Vec::new();
    let mut last_batch = Instant::now();
    let mut last_save = Instant::now();
    let mut unsaved = false;
    // A small crew rates in parallel; this thread only collects, so batched hand-over/saves keep their timings.
    let crew = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(2, 4).min(jobs.len().max(1));
    let next = AtomicUsize::new(0);
    let (wt, wr) = channel::<Rated>();
    std::thread::scope(|s| {
        for _ in 0..crew {
            let wt = wt.clone();
            let (jobs, next) = (&jobs, &next);
            s.spawn(move || rate_worker(jobs, next, sh, &wt));
        }
        drop(wt);
        for rated in wr.iter() {
            let (key, r, update) = rated;
            cache.insert(key, r.unwrap_or(FAILED));
            unsaved = true;
            if let Some(u) = update {
                batch.push(u);
            }
            sh.done.fetch_add(1, Ordering::Relaxed);
            if !batch.is_empty() && (batch.len() >= BATCH_MAX || last_batch.elapsed() >= BATCH_EVERY) {
                let _ = tx.send(std::mem::take(&mut batch));
                sh.generation.fetch_add(1, Ordering::Release);
                last_batch = Instant::now();
            }
            if unsaved && last_save.elapsed() >= SAVE_EVERY {
                save(dir, &cache);
                unsaved = false;
                last_save = Instant::now();
            }
        }
    });
    if !batch.is_empty() {
        let _ = tx.send(batch);
        sh.generation.fetch_add(1, Ordering::Release);
    }
    if unsaved {
        save(dir, &cache);
    }
    sh.finished.store(true, Ordering::Release);
}

/// Background priority for the calling thread (CPU, disk and memory): the menu always wins. Other systems: no-op.
#[cfg(windows)]
pub(crate) fn lower_priority() {
    unsafe extern "system" {
        fn GetCurrentThread() -> isize;
        fn SetThreadPriority(thread: isize, priority: i32) -> i32;
    }
    const THREAD_MODE_BACKGROUND_BEGIN: i32 = 0x0001_0000;
    // SAFETY: both are plain kernel32 calls with a pseudo-handle for the current thread and an integer.
    unsafe {
        SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
    }
}

#[cfg(not(windows))]
pub(crate) fn lower_priority() {}

impl Library {
    /// Puts new star ratings (from [`StarWorker::drain`]) into the library. An update whose md5 no longer matches the
    /// difficulty at its place (the library was changed since the worker started) is skipped. Returns how many were
    /// applied.
    pub fn apply_stars(&mut self, updates: &[StarUpdate]) -> usize {
        let mut n = 0;
        for u in updates {
            if let Some(d) = self.sets.get_mut(u.at.set.0).and_then(|s| s.difficulties.get_mut(u.at.index))
                && d.md5.as_deref() == Some(u.md5.as_str())
            {
                d.star_rating = Some(u.stars);
                n += 1;
            }
        }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_calculators_ratings_are_shown_but_not_trusted() {
        let dir = std::env::temp_dir().join(format!("osu-rs-stars-old-{}", std::process::id()));
        let mut m = HashMap::new();
        m.insert([7u8; 16], 4.25);
        assert!(save(&dir, &m));
        // move it to the old file name as an older calculator's: calc version at bytes 12..16, then a fresh checksum
        let file = old_star_cache_file(&dir);
        std::fs::rename(star_cache_file(&dir), &file).unwrap();
        let mut b = std::fs::read(&file).unwrap();
        let body = b.len() - 16;
        b[12..16].copy_from_slice(&(CALC_VERSION - 1).to_le_bytes());
        let sum = checksum(&b[..body]);
        b[body..body + 8].copy_from_slice(&sum.to_le_bytes());
        std::fs::write(&file, &b).unwrap();
        assert!(load(&dir).is_empty(), "the worker does not trust an older calculator");
        assert_eq!(load_any(&dir).get(&[7u8; 16]), Some(&4.25), "the menu shows it until then");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn md5_hex_parses() {
        assert_eq!(parse_md5("00ff10000000000000000000000000ab").unwrap()[..3], [0x00, 0xff, 0x10]);
        assert!(parse_md5("zz").is_none());
        assert!(parse_md5(&"g".repeat(32)).is_none());
    }

    #[test]
    fn worker_rates_a_stable_map_once_and_the_cache_serves_the_next_open() {
        let map = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/maps/long_hard.osu");
        let Ok(bytes) = std::fs::read(&map) else { return };
        let root = tempfile::tempdir().unwrap();
        let songs = root.path().join("Songs");
        std::fs::create_dir_all(songs.join("1 set")).unwrap();
        std::fs::write(songs.join("1 set").join("a.osu"), &bytes).unwrap();
        let cache = root.path().join("cache");
        crate::refresh_stable_cache(&songs, &cache).unwrap();
        let none = root.path().join("none");
        let mut lib = Library::open_with_stable(None, &none, Some(&cache), Some(&songs)).unwrap();
        let r = DifficultyRef { set: crate::SetId(0), index: 0 };
        assert_eq!(lib.difficulty(r).unwrap().1.star_rating, None);
        let w = StarWorker::start(&lib, &cache);
        let t = Instant::now();
        while !w.is_finished() && t.elapsed() < Duration::from_secs(60) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(w.is_finished());
        assert_ne!(w.generation(), 0);
        let up = w.drain();
        assert_eq!(up.len(), 1);
        assert!(w.drain().is_empty());
        assert_eq!(lib.apply_stars(&up), 1);
        let stars = lib.difficulty(r).unwrap().1.star_rating.unwrap();
        assert!((stars - osu_pp::stars(&bytes, &osu_pp::Mods::NOMOD).unwrap()).abs() < 1e-12);
        // Once the worker has saved, the next open has the rating and a second worker has nothing to do.
        let lib2 = Library::open_with_stable(None, &none, Some(&cache), Some(&songs)).unwrap();
        assert_eq!(lib2.difficulty(r).unwrap().1.star_rating, Some(stars));
        assert!(StarWorker::start(&lib2, &cache).is_finished());
        // A difficulty at the place with another md5 is not touched.
        let mut bad = up[0].clone();
        bad.md5 = "0".repeat(32);
        assert_eq!(lib.apply_stars(&[bad]), 0);
    }

    #[test]
    fn cache_round_trips_and_rejects_damage() {
        let dir = tempfile::tempdir().unwrap();
        let mut m = HashMap::new();
        m.insert([1u8; 16], 5.25);
        m.insert([2u8; 16], FAILED);
        assert!(save(dir.path(), &m));
        assert_eq!(load(dir.path()), m);
        let f = star_cache_file(dir.path());
        let mut b = std::fs::read(&f).unwrap();
        b[20] ^= 1;
        std::fs::write(&f, b).unwrap();
        assert!(load(dir.path()).is_empty());
    }
}
