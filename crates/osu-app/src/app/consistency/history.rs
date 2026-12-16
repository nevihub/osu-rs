//! Bounded local practice history. Only the writer touches the disk during play.
use crate::input::SectionStats;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread,
};

pub(super) type Setup = BTreeMap<String, String>;
#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Book {
    pub setup: Option<Setup>,
    #[serde(default)]
    pub paused: bool,
    pub drills: Vec<Drill>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub(super) struct Drill {
    pub key: String,
    pub range: Option<(f64, f64)>,
    pub recent: Vec<Attempt>,
    pub pinned: Vec<Attempt>,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub(super) struct Attempt {
    pub accuracy: f64,
    pub misses: f64,
    pub bias: Option<f64>,
    pub ur: Option<f64>,
    pub when: i64,
    pub setup: u64,
    pub underruns: u64,
    pub frame_gap: f64,
}

impl Attempt {
    pub fn new(s: SectionStats, setup: u64, underruns: u64, frame_gap: f64) -> Self {
        Self {
            accuracy: s.accuracy * 100.,
            misses: s.misses.into(),
            bias: s.mean_error_ms,
            ur: s.unstable_rate,
            when: crate::scores::now_ms(),
            setup,
            underruns,
            frame_gap,
        }
    }
}

fn median(values: impl Iterator<Item = f64>) -> Option<f64> {
    let mut v: Vec<_> = values.collect();
    if v.is_empty() {
        return None;
    }
    v.sort_unstable_by(f64::total_cmp);
    Some((v[(v.len() - 1) / 2] + v[v.len() / 2]) / 2.)
}

/// Score the values at their displayed precision. A smaller absolute timing
/// error is better regardless of which side of the beat it falls on.
fn metrics(run: &Attempt) -> [Option<f64>; 5] {
    [Some(run.accuracy * 100.), Some(-run.misses), run.bias.map(|v| -v.abs() * 10.), run.ur.map(|v| -v), Some(-run.frame_gap * 10.)]
}

pub(super) fn trends(recent: &[Attempt]) -> Vec<[std::cmp::Ordering; 5]> {
    use std::cmp::Ordering::Equal;
    let median: [Option<f64>; 5] = std::array::from_fn(|i| median(recent.iter().filter_map(|run| metrics(run)[i])));
    recent
        .iter()
        .map(|run| {
            let values = metrics(run);
            std::array::from_fn(|i| {
                let Some((v, m)) = values[i].zip(median[i]) else { return Equal };
                let m = if i == 1 { m } else { m.round_ties_even() };
                v.round_ties_even().partial_cmp(&m).unwrap_or(Equal)
            })
        })
        .collect()
}

/// Compare the newest pass with the other runs visible in the ten-row list.
pub(super) fn compare_last(runs: &[Attempt]) -> String {
    let Some((last, previous)) = runs.split_first() else { return String::new() };
    let Some(acc) = median(previous.iter().map(|r| r.accuracy)) else {
        return format!("{:.2}%  /  Ctrl+J to compare loops", last.accuracy);
    };
    let misses = median(previous.iter().map(|r| r.misses)).unwrap_or_default();
    format!("vs prior {}   {:+.2} pts   {:+.1} misses   Ctrl+J", previous.len(), last.accuracy - acc, last.misses - misses)
}

pub(super) fn changes(recent: &[Attempt], pinned: &[Attempt]) -> Option<String> {
    let diff =
        |field: fn(&Attempt) -> Option<f64>| Some(median(recent.iter().filter_map(field))? - median(pinned.iter().filter_map(field))?);
    let bias = diff(|a| a.bias)?;
    let ur = diff(|a| a.ur)?;
    Some(format!("Mean timing {bias:+.1} ms    Spread {ur:+.0} UR"))
}

pub(super) fn summary(runs: &[Attempt]) -> String {
    if runs.is_empty() {
        return "No completed attempts".into();
    }
    let bias = median(runs.iter().filter_map(|r| r.bias)).map_or("-".into(), |n| format!("{n:+.1}"));
    let ur = median(runs.iter().filter_map(|r| r.ur)).map_or("-".into(), |n| format!("{n:.0}"));
    format!(
        "{:.2}%   {:.1} miss   {bias} ms   {ur} UR",
        median(runs.iter().map(|r| r.accuracy)).unwrap(),
        median(runs.iter().map(|r| r.misses)).unwrap()
    )
}

impl Book {
    pub fn tracking(&self) -> bool {
        self.setup.is_some() && !self.paused
    }
    pub fn find(&self, key: &str, range: Option<(f64, f64)>) -> Option<&Drill> {
        self.drills.iter().find(|d| d.key == key && d.range == range)
    }
    pub fn add(&mut self, key: String, range: Option<(f64, f64)>, run: Attempt) {
        let mut d = match self.drills.iter().position(|d| d.key == key && d.range == range) {
            Some(i) => self.drills.remove(i),
            None => Drill { key, range, ..Default::default() },
        };
        d.recent.insert(0, run);
        d.recent.truncate(10);
        self.drills.insert(0, d);
        self.drills.truncate(32);
    }
}

fn write(path: &Path, book: &Book) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?
    }
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&temp, serde_json::to_vec(book)?)?;
    std::fs::rename(temp, path)
}

struct Writer {
    send: mpsc::SyncSender<()>,
    pending: Arc<Mutex<Option<Book>>>,
    errors: mpsc::Receiver<String>,
    join: thread::JoinHandle<()>,
}
#[derive(Default)]
pub(super) struct Store {
    pub book: Book,
    path: Option<PathBuf>,
    writer: Option<Writer>,
    pub problem: Option<String>,
}

impl Store {
    pub fn open(path: PathBuf) -> Self {
        let mut store = Self::default();
        match std::fs::read(&path).and_then(|b| Ok(serde_json::from_slice(&b)?)) {
            Ok(book) => store.book = book,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => {
                store.problem = Some("Cannot read history. Original file preserved.".into());
                return store;
            }
        }
        store.path = Some(path);
        store
    }

    pub fn save(&mut self) {
        if self.writer.is_none() {
            let Some(path) = self.path.clone() else {
                self.problem.get_or_insert("History unavailable in this session".into());
                return;
            };
            // One wakeup is enough. While disk I/O is in flight, replace the pending
            // snapshot so a burst of attempts always leaves the newest complete book.
            let (send, rx) = mpsc::sync_channel(1);
            let pending = Arc::new(Mutex::new(None));
            let queue = Arc::clone(&pending);
            let (tx, errors) = mpsc::channel();
            let Ok(join) = thread::Builder::new().name("practice-history".into()).spawn(move || {
                while rx.recv().is_ok() {
                    let next = queue.lock().unwrap().take();
                    let Some(book) = next else { continue };
                    if let Err(e) = write(&path, &book) {
                        let _ = tx.send(e.to_string());
                    }
                }
            }) else {
                self.problem = Some("Cannot start history writer".into());
                return;
            };
            self.writer = Some(Writer { send, pending, errors, join });
        }
        let w = self.writer.as_ref().unwrap();
        *w.pending.lock().unwrap() = Some(self.book.clone());
        if let Err(mpsc::TrySendError::Disconnected(_)) = w.send.try_send(()) {
            self.problem = Some("History writer stopped".into());
        }
    }

    pub fn poll(&mut self) {
        if let Some(w) = &self.writer
            && let Ok(e) = w.errors.try_recv()
        {
            crate::say!("practice history: {e}");
            self.problem = Some("History write failed. Check disk space.".into());
        }
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        if let Some(w) = self.writer.take() {
            drop(w.send);
            let _ = w.join.join();
        }
    }
}
