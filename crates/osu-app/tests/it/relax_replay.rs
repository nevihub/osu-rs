//! A Relax play saved as a replay plays back with the judgements of the play.
//!
//! lazer: `OsuModRelax.ApplyToPlayer` + `ReplayRecorder`: with Relax on there is no user input to record, the
//! recorder holds the presses Relax synthesized through the input manager, and playback presses nothing over them.
//! The recording here is marked (`replay_source`), and only a marked recording is played that way: an older osu-rs
//! recording (raw buttons, unmarked) and a keyless JSON trace keep the judging they always had, path by path.

use osu_app::input::{InputFrame, Judging};
use osu_app::offscreen::{load_replay, Replay};
use osu_app::play::PlayMode;
use osu_app::replay_source::{self, EFFECTIVE_FRAMES_VERSION};
use osu_core::{load_playable, Mods};
use osu_judge::{run_replay, HitResult, InputSource, ReplayFrame};
use osu_replay::{ApiMod, Osr, SoloScoreInfo, LATEST_VERSION};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

const CIRCLES: &[u8] = b"osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0\n256,192,2000,1,0\n256,192,3000,1,0\n";

const MIXED: &[u8] = b"osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0\n256,192,2000,1,0\n256,192,3000,1,0\n256,192,4000,2,0,L|316:192,1,120\n256,192,6000,8,0,7000\n";

fn relax_map(bytes: &[u8]) -> Arc<osu_core::PlayableBeatmap> {
    let mut mods = Mods::none();
    mods.assist.relax = true;
    Arc::new(load_playable(bytes, &mods).unwrap())
}

fn record(mods: &[&str]) -> osu_app::scores::ScoreRecord {
    osu_app::scores::ScoreRecord {
        md5: "b".repeat(32),
        set_id: None,
        title: "t".into(),
        difficulty: "d".into(),
        date_ms: 1_796_364_000_000,
        score: 0,
        accuracy: 1.0,
        max_combo: 0,
        great: 0,
        ok: 0,
        meh: 0,
        miss: 0,
        tick_hit: 0,
        tick_miss: 0,
        tail_hit: 0,
        tail_miss: 0,
        max_basic: 0,
        max_tick: 0,
        max_tail: 0,
        mods: mods.iter().map(|m| m.to_string()).collect(),
        mod_specs: Vec::new(),
        rate: 1.0,
        offset_fixed_ms: 0.0,
        offset_beatmap_ms: 0.0,
        offset_extra_ms: 0.0,
        passed: true,
        rank: "A".into(),
        unstable_rate: None,
        hit_errors: Vec::new(),
        hit_results: Vec::new(),
        spinner: Default::default(),
    }
}

fn temp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("osu-rs-relax-replay-{}-{name}", std::process::id()))
}

#[test]
fn a_relax_recording_plays_back_with_the_live_judgements() {
    let map = relax_map(MIXED);
    // the live play: the cursor parked on every object, no button ever pressed by the player
    let mut live = PlayMode::new(Arc::clone(&map));
    let input = InputFrame { cursor: [256.0, 192.0], mouse_seen: true, ..Default::default() };
    for k in 0..=820 {
        live.frame(800.0 + 10.0 * f64::from(k), &input);
    }
    let live_summary = live.snapshot().expect("the live play's numbers");
    assert!(live_summary.hit_events.iter().any(|e| e.result.is_hit()), "the live Relax play hits by itself: {:?}", live_summary.hit_events);
    let recorded = live.recorded_frames().expect("a live play records its input");
    assert!(recorded.iter().any(|f| f.left) && recorded.iter().any(|f| f.right), "the recording holds the synthesized presses, alternating: {} frames", recorded.len());

    // saved the way the score saver saves it, and read back off the file
    let osr = osu_app::replays::osr_of(&record(&["RX"]), &recorded, map.format_version);
    assert_eq!(osr.version, EFFECTIVE_FRAMES_VERSION, "a Relax recording is marked");
    let osr = Osr::decode(&osr.encode().unwrap()).unwrap();
    assert_eq!(replay_source::source_of(&osr), Some(InputSource::Replay));
    assert_eq!(osr.frames, recorded, "the frames survive the file");
    let path = temp("live.osr");
    std::fs::write(&path, osr.encode().unwrap()).unwrap();

    // played back as the window plays a replay file: the judge the file's own source names, fed by the replay stepper
    let mut replay = load_replay(&path, &map).expect("the saved replay loads");
    let _ = std::fs::remove_file(&path);
    assert_eq!(replay.source(), Some(InputSource::Replay));
    let mut watch = PlayMode::new(Arc::clone(&map));
    replay_source::apply(&mut watch, replay.source(), true);
    assert!(watch.recorded_frames().is_none(), "a replay is not re-recorded");
    for k in 0..=2100 {
        let t = 800.0 + 4.0 * f64::from(k);
        replay.advance(t, |f| {
            let frame = Replay::input_of(f);
            watch.frame(f.time, &frame);
        });
    }
    let watched = watch.snapshot().expect("the playback's numbers");

    assert_eq!(watched.hit_events.len(), live_summary.hit_events.len(), "judgement count");
    for (i, (w, l)) in watched.hit_events.iter().zip(live_summary.hit_events.iter()).enumerate() {
        assert_eq!(w.result, l.result, "judgement {i} result (offset {} live {}): {w:?} vs {l:?}", w.time_offset, l.time_offset);
        assert_eq!(w.time_offset, l.time_offset, "judgement {i} offset: {w:?} vs {l:?}");
    }
    assert_eq!(watched, live_summary, "every judgement, combo and accuracy of the playback is the live play's");
}

#[test]
fn an_unmarked_relax_recording_keeps_the_judging_it_always_had() {
    // an older osu-rs recording of a Relax play: the player's raw buttons (here: none), at lazers version, unmarked
    let keyless: Vec<ReplayFrame> = [0.0, 1000.0, 2000.0, 3000.0].iter().map(|&time| ReplayFrame { time, x: 256.0, y: 192.0, left: false, right: false }).collect();
    let mut old = Osr::new("b".repeat(32).as_str(), "tester");
    assert_eq!(old.version, LATEST_VERSION);
    old.info = Some(SoloScoreInfo {
        mods: vec![ApiMod { acronym: "RX".into(), settings: BTreeMap::new() }],
        client_version: "osu-rs".into(),
        ..SoloScoreInfo::default()
    });
    old.frames = keyless.clone();
    assert_eq!(replay_source::source_of(&old), None, "an unmarked file is never reinterpreted");

    // its hit chart (the results screen path) judged it with Relax synthesizing over the frames, as `run_replay` does
    let events = osu_app::replays::hit_events_of(&old, CIRCLES).unwrap();
    assert_eq!(events.len(), 3, "old hit chart: {events:?}");
    assert!(events.iter().all(|e| e.result.is_hit()), "old hit chart hits by synthesis: {events:?}");

    // and the window's watch judged it from its recorded keys alone (none pressed): three misses, as before
    let map = relax_map(CIRCLES);
    let mut watch = PlayMode::new(Arc::clone(&map));
    watch.set_replaying(true);
    for k in 0..=280 {
        let t = 800.0 + 10.0 * f64::from(k);
        let pressed = keyless.iter().rev().find(|f| f.time <= t).is_some_and(|f| f.left || f.right);
        watch.frame(t, &InputFrame { cursor: [256.0, 192.0], z: pressed, mouse_seen: true, ..Default::default() });
    }
    let summary = watch.snapshot().expect("the old watch's numbers");
    assert_eq!(summary.hit_events.len(), 3);
    assert!(summary.hit_events.iter().all(|e| e.result == HitResult::Miss), "old watch misses on keyless frames: {:?}", summary.hit_events);

    // only a Relax recording carries the mark; a plain recording keeps the version it always had
    let plain = osu_app::replays::osr_of(&record(&[]), &keyless, 14);
    assert_eq!(plain.version, LATEST_VERSION);
    assert_eq!(replay_source::source_of(&plain), None);
}

#[test]
fn a_keyless_json_trace_keeps_its_judging() {
    // a JSON input trace with positions but no key presses: unmarked, so the picture paths judge it as before (a
    // live judge, Relax pressing), and `run_replay` over its frames still synthesizes (the golden RX frames' path)
    let frames: Vec<ReplayFrame> = [0.0, 1000.0, 2000.0, 3000.0].iter().map(|&time| ReplayFrame { time, x: 256.0, y: 192.0, left: false, right: false }).collect();
    let doc = serde_json::json!({
        "schema": 1, "mods": ["RX"], "profile": "trace",
        "frames": frames.iter().map(|f| serde_json::json!({"time": f.time, "x": f.x, "y": f.y, "left": false, "right": false})).collect::<Vec<_>>(),
    });
    let path = temp("trace.json");
    std::fs::write(&path, doc.to_string()).unwrap();
    let map = relax_map(CIRCLES);
    let replay = load_replay(&path, &map).expect("the trace loads");
    let _ = std::fs::remove_file(&path);
    assert_eq!(replay.source(), None, "a JSON trace carries no mark");

    let outcome = run_replay(Arc::clone(&map), &frames);
    assert_eq!(outcome.judgements.len(), 3, "trace judgements: {:?}", outcome.judgements);
    assert!(outcome.judgements.iter().all(|j| j.result.is_hit()), "run_replay still synthesizes over a keyless trace: {:?}", outcome.judgements);
}
