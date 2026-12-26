use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

use osu_lazer::results::data::{BeatmapDisplay, HitEvent, ResultsScore};

use crate::lazer_flow::{self, ResultsHandoff};
use crate::scores::ScoreRecord;

type LastPlay = Option<(String, i64, Vec<HitEvent>)>;

pub(super) struct MapSnapshot {
    bytes: Option<Arc<[u8]>>,
    md5: Option<String>,
    ratings: Vec<(osu_pp::Mods, f64)>,
}

impl MapSnapshot {
    pub(super) fn new(bytes: Option<Arc<[u8]>>) -> Self {
        let md5 = bytes.as_deref().map(osu_core::golden::md5_hex);
        Self { bytes, md5, ratings: Vec::new() }
    }

    // lazer: BeatmapDifficultyCache.cs GetDifficultyAsync. At most 20 comparisons
    // share this map revision. Score, accuracy and date cannot change its rating.
    fn stars_for(&mut self, record: &ScoreRecord, stored: f64) -> f64 {
        let Some(bytes) = self.bytes_for(record) else { return stored };
        let mods = lazer_flow::score_mods(record);
        if let Some((_, stars)) = self.ratings.iter().find(|(m, _)| *m == mods) {
            return *stars;
        }
        let Some(stars) = lazer_flow::star_rating(bytes, &mods) else { return stored };
        self.ratings.push((mods, stars));
        stars
    }

    fn bytes_for(&self, record: &ScoreRecord) -> Option<&[u8]> {
        self.bytes.as_deref().filter(|_| self.md5.as_deref() == Some(record.md5.as_str()))
    }

    /// The map's bytes for the calculation of the played score's chart, when they are the map of `record`.
    pub(super) fn shared_bytes_for(&self, record: &ScoreRecord) -> Option<Arc<[u8]>> {
        self.bytes_for(record).and(self.bytes.clone())
    }
}

struct ReplaySnapshot {
    path: PathBuf,
    bytes: Result<Vec<u8>, String>,
}

impl ReplaySnapshot {
    fn read(path: PathBuf) -> Self {
        crate::replays::wait_for(&path);
        let bytes = std::fs::read(&path).map_err(|e| e.to_string());
        Self { path, bytes }
    }
}

// lazer: SoloResultsScreen.cs SoloResultsScreen.FetchScores and ScoreInfoExtensions.OrderByTotalScore.
// records_for returns local passes in descending score order, with earlier dates first on ties.
// Include the played score once even when its save is pending or the replay was opened directly.
pub(super) fn ranked(mut records: Vec<ScoreRecord>, played: &ScoreRecord) -> (i32, impl Iterator<Item = (i32, ScoreRecord)> + use<>) {
    records.retain(|r| r.date_ms != played.date_ms);
    let before = records.partition_point(|r| crate::scores::better(r, played).is_lt());
    let others = records.into_iter().enumerate().map(move |(i, r)| {
        let position = i as i32 + 1 + i32::from(i >= before);
        (position, r)
    });
    (before as i32 + 1, others)
}

pub(super) struct Input {
    record: ScoreRecord,
    position: i32,
    replay: Option<PathBuf>,
}

impl Input {
    pub(super) fn read(record: ScoreRecord, position: i32, path: Option<PathBuf>) -> Self {
        Self { record, position, replay: path }
    }
}

// lazer: ScoreInfo.HitEvents come from the play or from judging its replay. Older local scores keep
// only hit errors and results, which can reconstruct the event chart without positions.
fn hit_events(record: &ScoreRecord, od: f64, map: Option<&[u8]>, replay: Option<&ReplaySnapshot>) -> Vec<HitEvent> {
    events_for(record, od, map, replay, None)
}

fn events_for(record: &ScoreRecord, od: f64, map: Option<&[u8]>, replay: Option<&ReplaySnapshot>, misses: Option<&mut crate::miss_picker::MissPicker>) -> Vec<HitEvent> {
    let autopilot = record.mods.iter().any(|m| m == "AP");
    if autopilot && record.hit_results.len() != record.hit_errors.len() {
        return Vec::new();
    }
    if !autopilot && let (Some(map), Some(replay)) = (map, replay) {
        let judged = replay.bytes.as_deref().map_err(Clone::clone)
            .and_then(|bytes| osu_replay::Osr::decode(bytes).map_err(|e| e.to_string()))
            .and_then(|osr| {
                let matches = osr.beatmap_md5.eq_ignore_ascii_case(&record.md5);
                crate::replays::events_with_misses(&osr, map, misses.filter(|_| matches))
            });
        match judged {
            Ok(events) => return events.iter().map(Into::into).collect(),
            Err(e) => crate::diag_warn!("osu-app: the replay {} cannot be judged: {e}; using stored hit data", replay.path.display()),
        }
    }
    let errors: Vec<_> = record.hit_errors.iter().map(|&(t, e)| (t as f64, e)).collect();
    lazer_flow::hit_events(&errors, &record.hit_results, od, record.rate)
}

fn add_breakdown(score: &mut ResultsScore, record: &ScoreRecord, map: Option<&[u8]>) {
    if let Some((breakdown, cs)) = map.and_then(|bytes| lazer_flow::performance_breakdown(record, bytes)) {
        score.breakdown = Some(breakdown);
        score.circle_size = cs;
    }
}

/// lazer: `PerformanceBreakdownChart.computePerformance` of the played score on a worker thread: the chart shows its spinner until the receiver
/// has the result (`None` when the calculation is impossible: lazer's chart spins on). The receiver ends with the screen.
pub(super) fn spawn_played_breakdown(record: ScoreRecord, map: Arc<[u8]>) -> Option<Receiver<Option<osu_lazer::results::data::PerformanceBreakdown>>> {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new().name("results-pp-chart".into()).spawn(move || {
        let _ = tx.send(lazer_flow::performance_breakdown(&record, &map).map(|(breakdown, _)| breakdown));
    });
    match spawned {
        Ok(_) => Some(rx),
        Err(e) => {
            crate::diag_warn!("osu-app: could not start the performance chart's calculation: {e}");
            None
        }
    }
}

pub(super) struct SavedScore {
    pub difficulty: osu_library::DifficultyRef,
    pub handoff: ResultsHandoff,
    pub events: Vec<HitEvent>,
}

pub(super) struct PendingScore {
    /// The highlighted difficulty at click time can differ from the score's exact revision.
    pub selected: Option<osu_library::DifficultyRef>,
    pub result: Receiver<Option<SavedScore>>,
}

// Read and verify the exact revision, then reconstruct its chart away from the
// window thread. Each click owns its receiver so stale completions cannot win.
pub(super) fn load_saved(lib: Arc<osu_library::Library>, selected: Option<osu_library::DifficultyRef>, record: ScoreRecord) -> std::io::Result<PendingScore> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new().name("saved-score".into()).spawn(move || {
        let read_revision = |d| {
            let bytes = lib.read_osu(d).ok()?;
            (osu_core::golden::md5_hex(&bytes) == record.md5).then_some((d, bytes))
        };
        let revision = selected.and_then(read_revision).or_else(|| {
            let (set, index) = crate::lazer_select::find_md5(&lib, &record.md5)?;
            read_revision(osu_library::DifficultyRef { set: osu_library::SetId(set as usize), index: index as usize })
        });
        let _ = tx.send(revision.map(|(difficulty, bytes)| {
            let od = osu_core::load_playable(&bytes, &osu_core::Mods::none()).map_or(5.0, |m| f64::from(m.difficulty.od));
            let replay = crate::replays::path_of(&record).map(ReplaySnapshot::read);
            let mut misses = crate::miss_picker::MissPicker::default();
            let events = events_for(&record, od, Some(&bytes), replay.as_ref(), Some(&mut misses));
            let handoff = ResultsHandoff { misses, recording: None, record, map_bytes: Some(bytes.into()), hits: Vec::new(), events: Vec::new(), od, auto: false };
            SavedScore { difficulty, handoff, events }
        }));
    })?;
    Ok(PendingScore { selected, result: rx })
}

pub(super) fn played_score(handoff: &ResultsHandoff, beatmap: &BeatmapDisplay, map: &MapSnapshot, classic: bool, saved: Option<Vec<HitEvent>>, watching_replay: bool, last_play: &mut LastPlay) -> ResultsScore {
    let record = &handoff.record;
    let bytes = map.bytes_for(record);
    let local = saved.is_none() && !handoff.auto && !watching_replay;
    let events = if let Some(events) = saved {
        events
    } else if handoff.events.is_empty() {
        hit_events(record, handoff.od, bytes, None)
    } else {
        handoff.events.iter().map(Into::into).collect()
    };
    // lazer: SubmittingPlayer.cs OnExiting sets LastLocalUserScore only on leaving play.
    if local {
        *last_play = Some((record.md5.clone(), record.date_ms, events.clone()));
    }
    // the stored rating for now: the modded one is calculated on a thread (`spawn_played_stars`) and set on the panel when it arrives, so
    // opening the results does not pay a full difficulty calculation on the frame thread
    let beatmap = beatmap.clone();
    let mut score = lazer_flow::results_score_in_mode(record, events, &beatmap, handoff.auto, handoff.auto, classic);
    if let Some((name, date)) = &handoff.recording {
        score.username.clone_from(name);
        score.date = lazer_flow::local_date(*date);
    }
    // the heatmap's radius is known at once; the chart's pp arrives later (`spawn_played_breakdown`), so it shows its spinner meanwhile
    if let Some(cs) = bytes.and_then(|b| lazer_flow::circle_size(record, b)) {
        score.circle_size = cs;
        score.breakdown_pending = true;
    }
    score
}

/// lazer: `ExpandedPanelMiddleContent.load`'s `beatmapDifficultyCache.GetDifficultyAsync(...).GetResultSafely()` for the played score, on a
/// worker thread: the panel shows the stored rating until the receiver has the local one (`ResultsRun::set_stars`).
/// The receiver ends with the screen.
pub(super) fn spawn_played_stars(record: ScoreRecord, map: Arc<[u8]>, stored: f64) -> Option<Receiver<f64>> {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new().name("results-stars".into()).spawn(move || {
        let _ = tx.send(lazer_flow::stars_with_mods(&record, Some(&map), stored));
    });
    match spawned {
        Ok(_) => Some(rx),
        Err(e) => {
            crate::diag_warn!("osu-app: could not start the played score's star rating calculation: {e}");
            None
        }
    }
}

/// Takes the played score's stars when the background calculation has delivered them (and drops the receiver then, or when the thread ended).
pub(super) fn poll_played_stars(rx: &mut Option<Receiver<f64>>) -> Option<f64> {
    match rx.as_ref()?.try_recv() {
        Ok(stars) => {
            *rx = None;
            Some(stars)
        }
        Err(TryRecvError::Disconnected) => {
            *rx = None;
            None
        }
        Err(TryRecvError::Empty) => None,
    }
}

pub(super) struct Comparisons {
    rx: Receiver<ComparisonScore>,
    cancelled: Arc<AtomicBool>,
}

pub(super) struct ComparisonScore {
    pub score: ResultsScore,
    pub totals: [i64; 2],
}

struct Job {
    map: MapSnapshot,
    beatmap: BeatmapDisplay,
    od: f64,
    inputs: Vec<Input>,
    tx: Sender<ComparisonScore>,
    cancelled: Arc<AtomicBool>,
}

#[derive(Default)]
pub(super) struct Worker(Option<Sender<Job>>);

impl Worker {
    pub(super) fn start(&mut self, map: MapSnapshot, beatmap: BeatmapDisplay, od: f64, inputs: Vec<Input>) -> Option<Comparisons> {
        if inputs.is_empty() {
            return None;
        }
        if self.0.is_none() {
            let (tx, rx) = mpsc::channel::<Job>();
            if let Err(e) = std::thread::Builder::new().name("results-comparisons".into()).spawn(move || {
                while let Ok(job) = rx.recv() {
                    job.run();
                }
            }) {
                crate::diag_warn!("osu-app: could not start replay comparisons: {e}");
                return None;
            }
            self.0 = Some(tx);
        }
        let (tx, rx) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let job = Job { map, beatmap, od, inputs, tx, cancelled: Arc::clone(&cancelled) };
        if self.0.as_ref()?.send(job).is_err() {
            self.0 = None;
            crate::diag_warn!("osu-app: replay comparison worker stopped");
            return None;
        }
        Some(Comparisons { rx, cancelled })
    }
}

impl Job {
    fn run(mut self) {
        for (i, input) in self.inputs.into_iter().enumerate() {
            if self.cancelled.load(Ordering::Relaxed) {
                break;
            }
            let record = &input.record;
            let stars = self.map.stars_for(record, self.beatmap.stars);
            let bytes = self.map.bytes_for(record);
            let replay = input.replay.map(ReplaySnapshot::read);
            let events = hit_events(record, self.od, bytes, replay.as_ref());
            let beatmap = BeatmapDisplay { stars, ..self.beatmap.clone() };
            let mut score = lazer_flow::results_score_in_mode(record, events, &beatmap, false, false, false);
            score.position = Some(input.position);
            // Retain the four comparison charts previously calculated at screen open.
            if i < 4 {
                add_breakdown(&mut score, record, bytes);
            }
            let totals = lazer_flow::results_totals(record);
            if self.tx.send(ComparisonScore { score, totals }).is_err() {
                break;
            }
        }
    }
}

impl Drop for Comparisons {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

impl Comparisons {
    pub(super) fn update(&self, mut publish: impl FnMut(ComparisonScore)) -> bool {
        // Bound UI work when several scores arrive between frames.
        match self.rx.try_recv() {
            Ok(score) => publish(score),
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scores::tests::sample;
    use std::time::{Duration, Instant};

    fn osu() -> &'static [u8] {
        crate::reference_file("maps/long_hard.osu")
    }

    #[test]
    fn repeated_scores_share_only_the_same_revision_mods_and_rate() {
        let mut map = MapSnapshot::new(Some(Arc::from(osu())));
        let mut row = sample(&osu_core::golden::md5_hex(osu()), 800_000, 1, true);
        row.mods.clear();
        row.rate = 1.0;
        let expected = osu_pp::stars(osu(), &osu_pp::Mods::NOMOD).unwrap();
        for date in 1..=20 {
            row.date_ms = date;
            row.score += 1;
            assert_eq!(map.stars_for(&row, 0.0), expected);
        }
        assert_eq!(map.ratings.len(), 1);
        row.rate = 1.25;
        assert_ne!(map.stars_for(&row, 0.0), expected);
        row.mods.push("HR".into());
        assert_eq!(map.stars_for(&row, 0.0), lazer_flow::stars_with_mods(&row, Some(osu()), 0.0));
        assert_eq!(map.ratings.len(), 3);
        row.md5 = "a different revision".into();
        assert_eq!(map.stars_for(&row, 4.0), 4.0);
    }

    #[test]
    fn results_rank_includes_the_current_play_once_even_before_it_is_saved() {
        let played = sample("map", 700_000, 3, true);
        for saved in [false, true] {
            let mut records = vec![sample("map", 800_000, 1, true), sample("map", 700_000, 2, true)];
            if saved {
                records.push(played.clone());
            }
            records.push(sample("map", 700_000, 4, true));
            let (position, others) = ranked(records, &played);
            assert_eq!(position, 3);
            assert_eq!(others.map(|(rank, r)| (rank, r.date_ms)).collect::<Vec<_>>(), [(1, 1), (2, 2), (4, 4)]);
        }
        let (position, mut others) = ranked(vec![sample("map", 652_706, 1, true)], &played);
        assert_eq!(position, 1);
        assert_eq!(others.next().unwrap().0, 2);
    }

    #[test]
    fn results_keep_the_hud_name_without_replacing_a_recorded_player() {
        let mut handoff = ResultsHandoff { misses: Default::default(), recording: None, record: sample("map", 900_000, 1, true), map_bytes: None, hits: Vec::new(), events: Vec::new(), od: 8.0, auto: false };
        let snapshot = MapSnapshot::new(None);
        let name = |h: &ResultsHandoff| played_score(h, &BeatmapDisplay::default(), &snapshot, false, None, h.recording.is_some(), &mut None).username;
        assert_eq!(name(&handoff), crate::lazer_hud::GUEST);
        handoff.auto = true;
        assert_eq!(name(&handoff), "Autoplay");
        handoff.auto = false;
        handoff.recording = Some(("Player".into(), 1));
        assert_eq!(name(&handoff), "Player");
    }

    #[test]
    fn late_results_can_use_either_score_scale_until_the_screen_leaves() {
        let record = sample("map", 900_000, 1, true);
        let handoff = ResultsHandoff { misses: Default::default(), recording: None, record: record.clone(), map_bytes: None, hits: Vec::new(), events: Vec::new(), od: 8.0, auto: false };
        let mut last_play = None;
        let beatmap = BeatmapDisplay::default();
        let played = played_score(&handoff, &beatmap, &MapSnapshot::new(None), false, None, false, &mut last_play);
        let comparison = lazer_flow::results_score_in_mode(&record, Vec::new(), &beatmap, false, false, false);
        let totals = lazer_flow::results_totals(&record);
        let (tx, rx) = mpsc::channel();
        let pending = Comparisons { rx, cancelled: Arc::default() };
        let cancelled = Arc::clone(&pending.cancelled);
        for classic in [false, true] {
            tx.send(ComparisonScore { score: comparison.clone(), totals }).unwrap_or_else(|_| panic!("comparison receiver dropped"));
            assert!(pending.update(|row| assert_eq!(row.totals[usize::from(classic)], record.display_score(classic) as i64)));
        }
        assert_ne!(totals[0], totals[1]);
        drop(pending);
        assert!(cancelled.load(Ordering::Relaxed));
        assert!(tx.send(ComparisonScore { score: comparison, totals }).is_err());
        assert!(!played.hit_events.is_empty());
        assert_eq!(last_play, Some((record.md5.clone(), record.date_ms, played.hit_events)));
    }

    #[test]
    fn played_breakdown_uses_the_original_map_after_its_file_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.osu");
        std::fs::write(&path, osu()).unwrap();
        let bytes: Arc<[u8]> = std::fs::read(&path).unwrap().into();
        let record = sample(&osu_core::golden::md5_hex(&bytes), 900_000, 1, true);
        let handoff = ResultsHandoff { misses: Default::default(), recording: None, record, map_bytes: Some(bytes), hits: Vec::new(), events: Vec::new(), od: 8.0, auto: false };
        std::fs::write(&path, b"changed").unwrap();

        let beatmap = BeatmapDisplay::default();
        let original = MapSnapshot::new(handoff.map_bytes.clone());
        let changed = MapSnapshot::new(Some(std::fs::read(path).unwrap().into()));
        assert!(played_score(&handoff, &beatmap, &original, false, None, false, &mut None).breakdown_pending);
        assert!(!played_score(&handoff, &beatmap, &changed, false, None, false, &mut None).breakdown_pending);
        // the chart's calculation takes the original map's bytes only
        assert!(original.shared_bytes_for(&handoff.record).is_some());
        assert!(changed.shared_bytes_for(&handoff.record).is_none());
        let late = spawn_played_breakdown(handoff.record.clone(), original.shared_bytes_for(&handoff.record).unwrap()).unwrap().recv_timeout(std::time::Duration::from_secs(30)).unwrap();
        assert!(late.is_some_and(|b| b.perfect_total > 0.0));
    }

    #[test]
    fn autopilot_chart_uses_saved_results_even_when_a_replay_is_available() {
        let mut record = sample("map", 900_000, 1, true);
        record.mods = vec!["AP".into()];
        record.rate = 0.5;
        record.hit_errors = vec![(1000, 0.0)];
        record.hit_results = vec![osu_judge::HitResult::Ok.index() as u8];
        let mut replay = crate::replays::osr_of(&record, &[], 14);
        assert!(crate::replays::setup_of(&replay).unwrap().mods.assist.autopilot);
        let ht = replay.info.as_mut().unwrap().mods.iter_mut().find(|m| m.acronym == "HT").unwrap();
        ht.settings.insert("speed_change".into(), serde_json::json!(1e-12));
        let snapshot = ReplaySnapshot { path: PathBuf::from("test-autopilot.osr"), bytes: Ok(replay.encode().unwrap()) };

        let events = hit_events(&record, 8.0, Some(osu()), Some(&snapshot));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].result, osu_judge::HitResult::Ok);
        assert_eq!(events[0].gameplay_rate, 0.5);
        assert!(crate::replays::hit_events_of(&replay, osu()).unwrap().is_empty());

        record.hit_results.clear();
        assert!(hit_events(&record, 8.0, Some(osu()), Some(&snapshot)).is_empty());
        record.hit_errors.clear();
        assert!(hit_events(&record, 8.0, Some(osu()), Some(&snapshot)).is_empty());
    }

    #[test]
    fn twenty_saved_replay_comparisons_timings() {
        let dir = tempfile::tempdir().unwrap();
        let map = osu_core::load_playable(osu(), &osu_core::Mods::default()).unwrap();
        let frames = crate::autoplay::perfect_frames(&map);
        let md5 = osu_core::golden::md5_hex(osu());
        let beatmap = BeatmapDisplay::default();
        let od = f64::from(map.difficulty.od);
        let mut records = Vec::new();
        for date in 1..=21 {
            let mut record = sample(&md5, 900_000 - date as u64, date, true);
            record.mods.clear();
            record.rate = 1.0;
            let file = dir.path().join(format!("{date}.osr"));
            let replay = crate::replays::osr_of(&record, &frames, map.format_version);
            std::fs::write(&file, replay.encode().unwrap()).unwrap();
            records.push((record, file));
        }
        let (record, replay) = records.remove(0);
        let handoff = ResultsHandoff { misses: Default::default(), recording: None, record, map_bytes: Some(Arc::from(osu())), hits: Vec::new(), events: Vec::new(), od, auto: false };

        let started = Instant::now();
        let snapshot = MapSnapshot::new(handoff.map_bytes.clone());
        let events = hit_events(&handoff.record, od, Some(osu()), Some(&ReplaySnapshot::read(replay.clone())));
        let baseline = played_score(&handoff, &beatmap, &snapshot, false, Some(events.clone()), false, &mut None);
        let expected: Vec<_> = records.iter().enumerate().map(|(i, (record, file))| {
            let events = crate::replays::read(file).and_then(|osr| crate::replays::hit_events_of(&osr, osu())).unwrap();
            let mut score = lazer_flow::results_score_in_mode(record, events.iter().map(Into::into).collect(), &beatmap, false, false, false);
            if i < 4 {
                add_breakdown(&mut score, record, Some(osu()));
            }
            score
        }).collect();
        let before = started.elapsed();
        let live_handoff = ResultsHandoff {
            events: crate::replays::read(&replay).and_then(|osr| crate::replays::hit_events_of(&osr, osu())).unwrap(),
            ..handoff.clone()
        };
        let started = Instant::now();
        let live = played_score(&live_handoff, &beatmap, &snapshot, false, None, false, &mut None);
        let live_primary = started.elapsed();
        let started = Instant::now();
        let snapshot = MapSnapshot::new(handoff.map_bytes.clone());
        let mut last_play = None;
        let played = played_score(&handoff, &beatmap, &snapshot, false, Some(events), false, &mut last_play);
        let inputs = records.into_iter().enumerate().map(|(i, (record, path))| Input::read(record, i as i32 + 1, Some(path))).collect();
        let mut worker = Worker::default();
        let load = worker.start(snapshot, beatmap, od, inputs).unwrap();
        let open = started.elapsed();
        let mut ui_polls = Duration::ZERO;
        let mut actual = Vec::new();
        loop {
            let poll = Instant::now();
            let alive = load.update(|row| actual.push(row.score));
            ui_polls += poll.elapsed();
            if !alive {
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(70));
            std::thread::sleep(Duration::from_millis(2));
        }
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        println!("results 20 comparison replays: old synchronous {:.3} ms, new open {:.3} ms, polls {:.3} ms, all scores after {:.3} ms", ms(before), ms(open), ms(ui_polls), ms(started.elapsed()));
        println!("results primary with live hit events: {:.3} ms", ms(live_primary));
        assert_eq!(baseline.hit_events, played.hit_events);
        assert_eq!(live.hit_events, played.hit_events);
        assert_eq!((baseline.breakdown_pending, baseline.circle_size), (played.breakdown_pending, played.circle_size));
        assert_eq!(actual.len(), 20);
        for (a, b) in actual.iter().zip(&expected) {
            assert_eq!((a.id, a.total_score), (b.id, b.total_score));
            assert_eq!(a.hit_events, b.hit_events);
            assert_eq!(a.breakdown, b.breakdown);
        }
        assert!(last_play.is_none(), "opening a saved score must not replace calibration history");
    }

    /// The played score opens with the stored rating (no difficulty calculation on this thread); the modded rating arrives from
    /// `spawn_played_stars` with the same value the calculation gives directly. The printed times are the before/after of the move (the
    /// calculation itself is unchanged, only its thread).
    #[test]
    fn played_stars_are_calculated_in_the_background() {
        let md5 = osu_core::golden::md5_hex(osu());
        let mut record = sample(&md5, 900_000, 1, true);
        record.mods = vec!["DT".into()];
        record.rate = 1.5;
        record.hit_errors.clear();
        record.hit_results.clear();
        let beatmap = BeatmapDisplay { stars: 4.0, ..BeatmapDisplay::default() };
        let handoff = ResultsHandoff { misses: Default::default(), recording: None, record: record.clone(), map_bytes: Some(Arc::from(osu())), hits: Vec::new(), events: Vec::new(), od: 8.0, auto: false };
        let snapshot = MapSnapshot::new(handoff.map_bytes.clone());
        let t = Instant::now();
        let played = played_score(&handoff, &beatmap, &snapshot, false, None, false, &mut None);
        let open_ms = t.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(played.beatmap.stars, 4.0, "the stored rating shows until the background answer arrives");
        let t = Instant::now();
        let rx = spawn_played_stars(record.clone(), Arc::from(osu()), 4.0).expect("the background calculation starts");
        let arrived = rx.recv_timeout(Duration::from_secs(30)).expect("the background answer arrives");
        let bg_ms = t.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(arrived, lazer_flow::stars_with_mods(&record, Some(osu()), 4.0), "the same value as the synchronous calculation");
        assert!(arrived > 4.0, "DT is harder than the stored rating: {arrived}");
        println!("results open (DT play): played_score {open_ms:.2} ms on this thread, modded stars {arrived:.4} after {bg_ms:.2} ms in the background");
        // NoMod can have an old library rating too.
        let mut nomod = record;
        nomod.mods.clear();
        nomod.rate = 1.0;
        let rx = spawn_played_stars(nomod, Arc::from(osu()), 4.0).unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(30)).unwrap(), osu_pp::stars(osu(), &osu_pp::Mods::NOMOD).unwrap());
    }
}
