//! Star ratings for the mods that are selected, for the difficulties the song list shows: osu-rs's `BeatmapDifficultyCache`.
//!
//! lazer: osu.Game/Beatmaps/BeatmapDifficultyCache.cs (`GetBindableDifficulty`, `updateTrackedBindables`, `GetAsync` with its memory cache keyed by
//! beatmap, ruleset and mods, and `updateScheduler`, one thread), osu.Game/Screens/Select/PanelBeatmap.cs (`computeStarRating`:
//! `SongSelect.DIFFICULTY_CALCULATION_DEBOUNCE` = 150 ms; the panel shows `BeatmapInfo.StarRating` until the value arrives).
//!
//! How it maps here:
//! * One thread rates, at background priority. The window thread never waits for it: [`ModStarCache::request`] and [`ModStarCache::get`]
//!   take a lock that the thread holds only to take or put a job, never while it rates.
//! * [`ModStarCache::request`] states what is wanted now (the difficulties on show, for these mods). It replaces the queue: jobs that
//!   are no longer wanted (the list scrolled, the mods changed) are dropped before they start. A rating already under way finishes
//!   (the calculator cannot be stopped) and is kept, since it is correct for its mods.
//! * Ratings are kept by (difficulty id, mods), so going back to earlier mods or scrolling back is answered at once.
//! * A job that is new gets the debounce, so a list that is scrolling past does not start work for every panel; a job that was queued
//!   already keeps its time, and an urgent one (the selected difficulty) starts at once.
//! * [`ModStarCache::generation`] changes when a rating was added: one atomic load per frame.

use crate::stars::lower_priority;
use crate::{DifficultyRef, Library};
use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// `SongSelect.DIFFICULTY_CALCULATION_DEBOUNCE`
pub const DIFFICULTY_CALCULATION_DEBOUNCE: Duration = Duration::from_millis(150);

/// Keeps the cache from growing for ever (a long session scrolling a big list through many mod sets).
const CACHE_LIMIT: usize = 50_000;

/// The mods of a rating as a hashable key (`DifficultyCacheLookup` compares the ordered mods and their settings).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ModsKey {
    bits: u32,
    clock_rate: Option<u64>,
    ar: Option<u32>,
    cs: Option<u32>,
    od: Option<u32>,
    hp: Option<u32>,
    traceable: bool,
    hd_only_fade_approach_circles: bool,
    /// Every other setting of the mods (Random's seed, Mirror's reflection, Magnetised's strength ...): two seeds of one map are two ratings.
    settings: osu_pp::ModSettingsKey,
}

impl From<&osu_pp::Mods> for ModsKey {
    fn from(m: &osu_pp::Mods) -> Self {
        ModsKey {
            bits: m.bits,
            clock_rate: m.clock_rate.map(f64::to_bits),
            ar: m.ar.map(f32::to_bits),
            cs: m.cs.map(f32::to_bits),
            od: m.od.map(f32::to_bits),
            hp: m.hp.map(f32::to_bits),
            traceable: m.traceable,
            hd_only_fade_approach_circles: m.hd_only_fade_approach_circles,
            settings: m.settings_key(),
        }
    }
}

/// One difficulty to rate. `id` names the beatmap in the cache (its md5, or any string that is the same for the same beatmap).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub at: DifficultyRef,
    pub id: String,
    /// Starts at once, without the debounce (the selected difficulty: the wedge and the mod select show it).
    pub urgent: bool,
}

struct Job {
    at: DifficultyRef,
    id: String,
    mods: osu_pp::Mods,
    key: ModsKey,
    ready_at: Instant,
}

#[derive(Default)]
struct State {
    queue: VecDeque<Job>,
    /// `None`: the beatmap cannot be rated with these mods (not osu!standard, unreadable): not tried again.
    cache: HashMap<(String, ModsKey), Option<f64>>,
    stop: bool,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    generation: AtomicU64,
    /// Jobs the thread has started (a measuring aid and what the tests count).
    started: AtomicU64,
    paused: AtomicBool,
}

fn lock(s: &Shared) -> MutexGuard<'_, State> {
    s.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The cache and its rater thread. Dropping it stops the thread (after the rating in hand).
pub struct ModStarCache {
    shared: Arc<Shared>,
}

/// What [`ModStarCache::get`] knows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Rated {
    Stars(f64),
    /// Cannot be rated with these mods.
    Failed,
    /// Not rated yet.
    Pending,
}

impl ModStarCache {
    /// Rates with `rate`, called on the cache's thread with a difficulty and the mods; `None` for one that cannot be rated.
    pub fn start_with<F>(rate: F) -> Self
    where
        F: Fn(DifficultyRef, &osu_pp::Mods) -> Option<f64> + Send + 'static,
    {
        let shared = Arc::new(Shared { state: Mutex::new(State::default()), wake: Condvar::new(), generation: AtomicU64::new(0), started: AtomicU64::new(0), paused: AtomicBool::new(false) });
        let sh = Arc::clone(&shared);
        let spawned = std::thread::Builder::new().name("mod-star-rating".into()).spawn(move || run(&sh, rate));
        if spawned.is_err() {
            lock(&shared).stop = true;
        }
        ModStarCache { shared }
    }

    /// Rates the difficulties of `lib` with osu-pp: the `.osu` file is read on the thread.
    pub fn start(lib: Arc<Library>) -> Self {
        Self::start_with(move |at, mods| lib.read_osu(at).ok().and_then(|b| osu_pp::stars(&b, mods).ok()).filter(|s| s.is_finite() && *s >= 0.0))
    }

    /// Changes whenever a rating was added. One atomic load: call it every frame.
    pub fn generation(&self) -> u64 {
        self.shared.generation.load(Ordering::Acquire)
    }

    /// How many ratings the thread has started (not the ones answered from the cache).
    pub fn started(&self) -> u64 {
        self.shared.started.load(Ordering::Relaxed)
    }

    /// The rating of a beatmap for `mods`, if the thread has it.
    pub fn get(&self, id: &str, mods: &osu_pp::Mods) -> Rated {
        match lock(&self.shared).cache.get(&(id.to_string(), ModsKey::from(mods))) {
            Some(Some(s)) => Rated::Stars(*s),
            Some(None) => Rated::Failed,
            None => Rated::Pending,
        }
    }

    /// Everything that is wanted now: the ratings of `wanted` for `mods` that are not known are queued, in this order (the first one first); every
    /// other queued job is dropped (`updateTrackedBindables` cancels the earlier requests). `debounce` is the delay of a job that was not queued
    /// already and is not urgent. Returns how many are not known yet.
    pub fn request(&self, mods: &osu_pp::Mods, wanted: &[Wanted], debounce: Duration) -> usize {
        let key = ModsKey::from(mods);
        let now = Instant::now();
        let mut st = lock(&self.shared);
        let mut old = std::mem::take(&mut st.queue);
        let mut pending = 0;
        for w in wanted {
            if st.cache.contains_key(&(w.id.clone(), key)) {
                continue;
            }
            pending += 1;
            if st.queue.iter().any(|j| j.id == w.id) {
                continue;
            }
            let kept = old.iter().position(|j| j.id == w.id && j.key == key).and_then(|i| old.remove(i));
            let ready_at = match kept {
                Some(j) => j.ready_at,
                None if w.urgent => now,
                None => now + debounce,
            };
            st.queue.push_back(Job { at: w.at, id: w.id.clone(), mods: *mods, key, ready_at });
        }
        drop(st);
        self.shared.wake.notify_all();
        pending
    }

    /// Holds the thread back (a test and measuring aid): jobs wait in the queue until [`ModStarCache::resume`].
    pub fn pause(&self) {
        self.shared.paused.store(true, Ordering::Relaxed);
    }

    pub fn resume(&self) {
        self.shared.paused.store(false, Ordering::Relaxed);
        self.shared.wake.notify_all();
    }

    /// How many jobs wait.
    pub fn queued(&self) -> usize {
        lock(&self.shared).queue.len()
    }
}

impl Drop for ModStarCache {
    fn drop(&mut self) {
        lock(&self.shared).stop = true;
        self.shared.wake.notify_all();
    }
}

fn run<F: Fn(DifficultyRef, &osu_pp::Mods) -> Option<f64>>(sh: &Shared, rate: F) {
    lower_priority();
    loop {
        let job = {
            let mut st = lock(sh);
            loop {
                if st.stop {
                    return;
                }
                let now = Instant::now();
                let paused = sh.paused.load(Ordering::Relaxed);
                let ready = if paused { None } else { st.queue.iter().position(|j| j.ready_at <= now) };
                if let Some(i) = ready {
                    break st.queue.remove(i).expect("the position is in the queue");
                }
                let wait = if paused { None } else { st.queue.iter().map(|j| j.ready_at).min().map(|t| t.saturating_duration_since(now)) };
                st = match wait {
                    Some(d) => sh.wake.wait_timeout(st, d).unwrap_or_else(std::sync::PoisonError::into_inner).0,
                    None => sh.wake.wait(st).unwrap_or_else(std::sync::PoisonError::into_inner),
                };
            }
        };
        sh.started.fetch_add(1, Ordering::Relaxed);
        let stars = rate(job.at, &job.mods);
        let mut st = lock(sh);
        if st.cache.len() >= CACHE_LIMIT {
            st.cache.clear();
        }
        st.cache.insert((job.id, job.key), stars);
        drop(st);
        sh.generation.fetch_add(1, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Sender};

    fn w(set: usize, urgent: bool) -> Wanted {
        Wanted { at: DifficultyRef { set: crate::SetId(set), index: 0 }, id: format!("map{set}"), urgent }
    }

    fn wait_for(cache: &ModStarCache, want: impl Fn(&ModStarCache) -> bool) {
        let t = Instant::now();
        while !want(cache) {
            assert!(t.elapsed() < Duration::from_secs(30), "timed out");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn map_bytes() -> Option<Vec<u8>> {
        let map = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/maps/long_hard.osu");
        match std::fs::read(&map) {
            Ok(b) => Some(b),
            Err(e) => {
                assert!(std::env::var_os("OSU_RS_ALLOW_SKIP").is_some_and(|v| v == "1"), "{} is missing ({e}); set OSU_RS_ALLOW_SKIP=1 to skip", map.display());
                None
            }
        }
    }

    /// PROVEN (by osu-pp): the cache answers with what osu-pp rates for the same file and mods, not the unmodded value.
    #[test]
    fn the_value_is_what_osu_pp_rates_for_the_mods() {
        let Some(bytes) = map_bytes() else { return };
        let bytes = Arc::new(bytes);
        let b = Arc::clone(&bytes);
        let cache = ModStarCache::start_with(move |_, mods| osu_pp::stars(&b, mods).ok());
        let hr_dt = osu_pp::Mods { bits: 16, clock_rate: Some(1.5), ..osu_pp::Mods::NOMOD };
        let ez = osu_pp::Mods { bits: 2, ..osu_pp::Mods::NOMOD };
        let custom = osu_pp::Mods { ar: Some(10.0), cs: Some(6.0), ..osu_pp::Mods::NOMOD };
        let want = |mods: &osu_pp::Mods| osu_pp::stars(&bytes, mods).unwrap();
        for mods in [osu_pp::Mods::NOMOD, hr_dt, ez, custom] {
            cache.request(&mods, &[w(0, true)], Duration::ZERO);
            wait_for(&cache, |c| c.get("map0", &mods) != Rated::Pending);
            assert_eq!(cache.get("map0", &mods), Rated::Stars(want(&mods)));
        }
        assert_ne!(want(&osu_pp::Mods::NOMOD), want(&hr_dt), "the mods change the rating");
        // a second look is answered from the cache: nothing new is rated
        let n = cache.started();
        assert_eq!(cache.request(&hr_dt, &[w(0, true)], Duration::ZERO), 0);
        assert_eq!(cache.started(), n);
    }

    /// Jobs that are no longer wanted are dropped before they start: only the rating in hand and what is wanted at the end are rated.
    #[test]
    fn stale_jobs_are_dropped() {
        let (done_tx, done_rx) = channel::<usize>();
        let (gate_tx, gate_rx) = channel::<()>();
        let gate_rx = Mutex::new(gate_rx);
        let seen: Arc<Mutex<Vec<usize>>> = Arc::new(Mutex::new(Vec::new()));
        let s2 = Arc::clone(&seen);
        let started_tx: Mutex<Sender<usize>> = Mutex::new(done_tx);
        let cache = ModStarCache::start_with(move |at, mods| {
            s2.lock().unwrap().push(at.set.0);
            started_tx.lock().unwrap().send(at.set.0).unwrap();
            // the first job waits here until the test lets it go
            if at.set.0 == 0 {
                gate_rx.lock().unwrap().recv().unwrap();
            }
            Some(at.set.0 as f64 + f64::from(mods.bits))
        });
        let nm = osu_pp::Mods::NOMOD;
        let hr = osu_pp::Mods { bits: 16, ..nm };
        // 0 starts and blocks; 1 and 2 wait behind it
        cache.request(&nm, &[w(0, true), w(1, true), w(2, true)], Duration::ZERO);
        assert_eq!(done_rx.recv_timeout(Duration::from_secs(30)).unwrap(), 0);
        assert_eq!(cache.queued(), 2);
        // the mods change and only 3 is on show: 1 and 2 are stale
        cache.request(&hr, &[w(3, true)], Duration::ZERO);
        assert_eq!(cache.queued(), 1, "the stale jobs left the queue");
        gate_tx.send(()).unwrap();
        wait_for(&cache, |c| c.get("map3", &hr) != Rated::Pending);
        // the rating in hand finished and is kept for its own mods
        wait_for(&cache, |c| c.get("map0", &nm) != Rated::Pending);
        assert_eq!(cache.get("map0", &nm), Rated::Stars(0.0));
        assert_eq!(cache.get("map3", &hr), Rated::Stars(19.0));
        assert_eq!(cache.get("map1", &nm), Rated::Pending);
        assert_eq!(cache.get("map2", &nm), Rated::Pending);
        assert_eq!(*seen.lock().unwrap(), vec![0, 3], "1 and 2 were never rated");
    }

    /// A job queued for the debounce keeps its time, a new one gets its own, and one that left the view does not run.
    #[test]
    fn the_debounce_waits_for_new_jobs_only() {
        let rated: Arc<Mutex<Vec<usize>>> = Arc::new(Mutex::new(Vec::new()));
        let r2 = Arc::clone(&rated);
        let cache = ModStarCache::start_with(move |at, _| {
            r2.lock().unwrap().push(at.set.0);
            Some(1.0)
        });
        let nm = osu_pp::Mods::NOMOD;
        let debounce = Duration::from_millis(600);
        cache.request(&nm, &[w(5, false), w(6, false)], debounce);
        std::thread::sleep(Duration::from_millis(300));
        assert!(rated.lock().unwrap().is_empty(), "nothing starts inside the debounce");
        // 6 scrolled away, 7 came in, 5 stays: 5 keeps its time
        cache.request(&nm, &[w(5, false), w(7, false)], debounce);
        wait_for(&cache, |c| c.get("map5", &nm) != Rated::Pending);
        assert!(cache.get("map7", &nm) == Rated::Pending, "7 has its own delay");
        wait_for(&cache, |c| c.get("map7", &nm) != Rated::Pending);
        assert_eq!(cache.get("map6", &nm), Rated::Pending);
        assert_eq!(*rated.lock().unwrap(), vec![5, 7]);
    }

    /// Difficulties that cannot be rated are remembered, not tried again.
    #[test]
    fn a_failure_is_kept() {
        let cache = ModStarCache::start_with(|_, _| None);
        let nm = osu_pp::Mods::NOMOD;
        cache.request(&nm, &[w(1, true)], Duration::ZERO);
        wait_for(&cache, |c| c.get("map1", &nm) != Rated::Pending);
        assert_eq!(cache.get("map1", &nm), Rated::Failed);
        let n = cache.started();
        assert_eq!(cache.request(&nm, &[w(1, true)], Duration::ZERO), 0);
        assert_eq!(cache.started(), n);
    }
}
