//! Replay mistake keys, "practice this" and the hit-error readout, checked against values
//! worked out by hand (osu-rs's own tools, no lazer oracle).
//!
//! The map is the hand-encoded one from `replay_analysis.rs` (beat 500 ms, OD 5): a circle at
//! 1000, a slider at 2000 (head 2000, tick 2500, tail 3000), then circles at 4000, 4500, 5000,
//! 6000 and 7000. First object 1000, last end 7000; AR 5 preempt 1200 ms, so the play's lead-in
//! (first object − max(2000, preempt), never past 0) is -1000 ms.
//!
//! The hand-encoded play: slider tick missed at 2500 (a slider break), Ok (+60 at 2×, i.e. +30)
//! at 4000, Meh (-10) at 5000, circle missed at 7000; timed hits at -40 (1000), +20 (2000 head),
//! +30 (4000), +10 (4500), -10 (5000), +50 (6000). Mistakes are therefore 2500 and 7000 only.

use osu_app::autoplay::perfect_frames;
use osu_app::playfield::Playfield;
use osu_app::replay_analysis::{EventKind, ReplayAnalysis};
use osu_app::replay_stats::{mistake_seek_target, practice_section_for, ReplayStatsHolder, NEXT_MISTAKE_KEY, PRACTICE_THIS_KEY, PREV_MISTAKE_KEY};
use osu_core::{load_playable, Mods};
use osu_judge::{HitResult, Judgement, JudgementScore, NestedKind, ReplayFrame};
use osu_replay::Osr;
use std::sync::Arc;

const MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n100,100,1000,1,0\n100,200,2000,2,0,L|380:200,1,280\n480,100,4000,1,0\n480,100,4500,1,0\n480,100,5000,1,0\n480,100,6000,1,0\n480,100,7000,1,0\n";

fn judgement(index: usize, nested: Option<NestedKind>, time: f64, result: HitResult, max_result: HitResult, offset: f64, rate: f64) -> Judgement {
    Judgement {
        index,
        nested,
        nested_index: None,
        time,
        end_time: time,
        time_offset: offset,
        result,
        max_result,
        total_score: 0,
        combo: 0,
        health_before: 0.0,
        health_change: 0.0,
        health: 0.0,
        gameplay_rate: rate,
        position: None,
        score: JudgementScore::default(),
    }
}

fn hand_analysis() -> ReplayAnalysis {
    let map = load_playable(MAP.as_bytes(), &Mods::none()).unwrap();
    let judgements = vec![
        judgement(0, None, 1000.0, HitResult::Great, HitResult::Great, -40.0, 1.0),
        judgement(1, Some(NestedKind::Head), 2000.0, HitResult::Great, HitResult::Great, 20.0, 1.0),
        judgement(1, Some(NestedKind::Tick), 2500.0, HitResult::LargeTickMiss, HitResult::LargeTickHit, 0.0, 1.0),
        judgement(1, Some(NestedKind::Tail), 3000.0, HitResult::IgnoreMiss, HitResult::SliderTailHit, 0.0, 1.0),
        judgement(1, None, 2000.0, HitResult::IgnoreHit, HitResult::IgnoreHit, 0.0, 1.0),
        judgement(2, None, 4000.0, HitResult::Ok, HitResult::Great, 60.0, 2.0),
        judgement(3, None, 4500.0, HitResult::Great, HitResult::Great, 10.0, 1.0),
        judgement(4, None, 5000.0, HitResult::Meh, HitResult::Great, -10.0, 1.0),
        judgement(5, None, 6000.0, HitResult::Great, HitResult::Great, 50.0, 1.0),
        judgement(6, None, 7000.0, HitResult::Miss, HitResult::Great, 180.0, 1.0),
    ];
    ReplayAnalysis::from_judgements(&map, judgements)
}

fn lead_in() -> f64 {
    let map = load_playable(MAP.as_bytes(), &Mods::none()).unwrap();
    let lead_in = Playfield::new(Arc::new(map)).lead_in_ms();
    assert_eq!(lead_in, -1000.0, "first object 1000 minus max(2000, 1200), capped at 0 from below");
    lead_in
}

#[test]
fn the_mistake_keys_are_f8_f9_and_f6() {
    use winit::keyboard::KeyCode;
    assert_eq!(PREV_MISTAKE_KEY, KeyCode::F8);
    assert_eq!(NEXT_MISTAKE_KEY, KeyCode::F9);
    assert_eq!(PRACTICE_THIS_KEY, KeyCode::F6);
}

#[test]
fn a_holder_without_an_analysis_has_no_readout_or_seek() {
    let mut holder = ReplayStatsHolder::from_analysis(hand_analysis());
    assert_eq!(holder.readout_text_at(999.0).as_deref(), Some("UR - (last 1 s -) · mean -"));
    // An empty holder (an unanalysable replay) has no readout and no seek.
    let mut empty = ReplayStatsHolder::empty();
    assert_eq!(empty.readout_text_at(5000.0), None);
    assert_eq!(empty.mistake_seek(0.0, true, false, lead_in()), None);
    assert_eq!(empty.practice_section_at(6500.0), None);
}

#[test]
fn the_holder_analyses_a_written_replay_once_on_its_thread() {
    // Perfect autoplay input, then hand edits (as in `replay_analysis.rs`): the circle at 1000
    // pressed 120 ms late (Meh), the slider button released across its 2500 tick (slider
    // break), the circle at 4000 never pressed (Miss).
    let map = load_playable(MAP.as_bytes(), &Mods::none()).unwrap();
    let mut frames = perfect_frames(&map);
    for f in &mut frames {
        if (1000.0..1120.0).contains(&f.time) || (2430.0..=2570.0).contains(&f.time) || (3950.0..=4150.0).contains(&f.time) {
            f.left = false;
            f.right = false;
        }
    }
    frames.push(ReplayFrame { time: 1120.0, x: 100.0, y: 100.0, left: true, right: false });
    frames.sort_by(|a, b| a.time.total_cmp(&b.time));
    let mut osr = Osr::new(&osu_core::golden::md5_hex(MAP.as_bytes()), "tester");
    osr.frames = frames;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("play.osr");
    std::fs::write(&path, osr.encode().unwrap()).unwrap();
    let mut holder = crate::replay_stats::from_osr(&path, Arc::from(MAP.as_bytes()));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while holder.analysis().is_none() {
        assert!(std::time::Instant::now() < deadline, "the analysis thread never delivered");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let a = holder.analysis().unwrap();
    assert_eq!(a.events()[0].kind, EventKind::Meh);
    assert_eq!(mistake_seek_target(&a, 0.0, true, false, -1000.0), Some(1500.0), "the 2500 slider break");
    assert_eq!(practice_section_for(&a, 6500.0), Some((2000.0, 5000.0)), "the 4000 miss is the last mistake at or before 6500");
}

#[test]
fn an_autopilot_replay_leaves_the_holder_empty() {
    let mut osr = Osr::new(&osu_core::golden::md5_hex(MAP.as_bytes()), "tester");
    osr.info = Some(osu_replay::SoloScoreInfo { mods: vec![osu_replay::ApiMod { acronym: "AP".into(), settings: Default::default() }], ..Default::default() });
    osr.frames = vec![ReplayFrame { time: 0.0, x: 0.0, y: 0.0, left: false, right: false }];
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("auto.osr");
    std::fs::write(&path, osr.encode().unwrap()).unwrap();
    let mut holder = crate::replay_stats::from_osr(&path, Arc::from(MAP.as_bytes()));
    // The thread refuses it at once; give it a moment, then the holder is (still) empty.
    std::thread::sleep(std::time::Duration::from_millis(500));
    assert!(holder.analysis().is_none());
    assert_eq!(holder.mistake_seek(0.0, true, false, -1000.0), None, "the keys do nothing");
    assert_eq!(holder.readout_text_at(5000.0), None, "no readout");
}

#[test]
fn one_watched_replay_is_analysed_exactly_once() {
    // The holder's worker is the only analysis of this replay: the timeline marks, the keys and
    // the readout all read it, so asking again (as the frame path does) never rejudges.
    let map = load_playable(MAP.as_bytes(), &Mods::none()).unwrap();
    let frames = perfect_frames(&map);
    let mut osr = Osr::new(&osu_core::golden::md5_hex(MAP.as_bytes()), "tester");
    osr.frames = frames;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("play.osr");
    std::fs::write(&path, osr.encode().unwrap()).unwrap();
    let mut holder = crate::replay_stats::from_osr(&path, Arc::from(MAP.as_bytes()));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while holder.analysis().is_none() {
        assert!(std::time::Instant::now() < deadline, "the analysis thread never delivered");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    for _ in 0..3 {
        assert!(holder.analysis().is_some());
    }
    assert_eq!(holder.analyses(), 1, "one watched replay, one analysis");
    assert!(!holder.graph().is_empty(), "the difficulty graph came with the same run");
}

/// The holder for the `.osr` at `path`, read and rejudged as a watched file is (`analyze_with`).
pub fn from_osr(path: &std::path::Path, osu_bytes: Arc<[u8]>) -> ReplayStatsHolder {
    let path = path.to_path_buf();
    ReplayStatsHolder::start(move || {
        let osr = osu_practice::replay_setup::read(&path)?;
        let analysis = ReplayAnalysis::analyze_with(&osr, &osu_bytes, &|_| false)?;
        let graph = osu_practice::replay_analysis::difficulty_graph(&osu_bytes, &osu_pp::Mods::default()).unwrap_or_default();
        Ok((Arc::new(analysis), graph))
    })
}
