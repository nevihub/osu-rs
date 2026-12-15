//! The replay tools' one analysis from the frames and map the replay player itself uses:
//! an own play rewatched from the results (its recorded input, as `watch_result` builds the
//! replay) gets the same events as the `.osr` path for the same frames, and autoplay gets
//! its perfect play's analysis — no mistakes, so the mistake keys seek nowhere and
//! "practice this" finds no section (each checked at the holder the keys read).
//!
//! The map is the hand-encoded one from `replay_stats.rs` (beat 500 ms, OD 5): a circle at
//! 1000, a slider at 2000 (head 2000, tick 2500, tail 3000), then circles at 4000, 4500,
//! 5000, 6000 and 7000.

use osu_app::autoplay::perfect_frames;
use osu_app::mod_extras::ModExtras;
use osu_app::offscreen::Replay;
use osu_app::replay_analysis::{EventKind, ReplayAnalysis};
use osu_app::replay_stats::ReplayStatsHolder;
use osu_core::{load_playable, Mods};
use osu_judge::{InputSource, ReplayFrame};
use osu_replay::Osr;
use std::sync::Arc;

const MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n100,100,1000,1,0\n100,200,2000,2,0,L|380:200,1,280\n480,100,4000,1,0\n480,100,4500,1,0\n480,100,5000,1,0\n480,100,6000,1,0\n480,100,7000,1,0\n";

fn waited(holder: &mut ReplayStatsHolder) -> Arc<ReplayAnalysis> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        if let Some(a) = holder.analysis() {
            return a;
        }
        assert!(std::time::Instant::now() < deadline, "the analysis thread never delivered");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

fn kind_time(a: &ReplayAnalysis) -> Vec<(f64, EventKind)> {
    a.events().iter().map(|e| (e.time, e.kind)).collect()
}

#[test]
fn a_rewatched_own_play_gets_the_same_events_as_the_osr_path_for_the_same_frames() {
    // Perfect autoplay input, then hand edits (as in `replay_stats.rs`): the circle at 1000
    // pressed 120 ms late (Meh), the slider's button released across its tick at 2500
    // (slider break), the circle at 4000 never pressed (Miss), the circle at 5000 pressed
    // 80 ms late (Ok). The other objects stay perfect.
    let map = Arc::new(load_playable(MAP.as_bytes(), &Mods::none()).unwrap());
    let mut frames = perfect_frames(&map);
    for f in &mut frames {
        if (1000.0..1120.0).contains(&f.time) || (2430.0..=2570.0).contains(&f.time) || (3950.0..=4150.0).contains(&f.time) || (5000.0..5080.0).contains(&f.time) {
            f.left = false;
            f.right = false;
        }
    }
    for (time, x, y) in [(1120.0, 100.0, 100.0), (5080.0, 480.0, 100.0)] {
        frames.push(ReplayFrame { time, x, y, left: true, right: false });
    }
    frames.sort_by(|a, b| a.time.total_cmp(&b.time));

    // The `.osr` path: the same frames round-tripped through a written replay file.
    let mut osr = Osr::new(&osu_core::golden::md5_hex(MAP.as_bytes()), "tester");
    osr.frames = frames.clone();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("play.osr");
    std::fs::write(&path, osr.encode().unwrap()).unwrap();
    let mut from_file = crate::replay_stats::from_osr(&path, Arc::from(MAP.as_bytes()));
    let file_analysis = waited(&mut from_file);

    // The rewatch path: the replay player over the frames in memory, as `watch_result`
    // builds it from an own play's recording, and its holder from that replay and map.
    let replay = Replay::from_frames_with_source(&map, &frames, Some(InputSource::Replay));
    let mut rewound = ReplayStatsHolder::for_player(&replay, &map, &Mods::none(), &ModExtras::default(), Arc::from(MAP.as_bytes()));
    let rewatch_analysis = waited(&mut rewound);

    let expected = [(1000.0, EventKind::Meh), (2500.0, EventKind::SliderBreak), (4000.0, EventKind::Miss), (5000.0, EventKind::Ok)];
    assert_eq!(kind_time(&rewatch_analysis), expected, "the rewatch analysis is non-empty and as encoded");
    assert_eq!(rewatch_analysis.events(), file_analysis.events(), "the same frames give the same events by either path");
    assert_eq!(rewound.analyses(), 1, "one rewatched play, one analysis");
    assert_eq!(rewound.mistake_seek(0.0, true, false, -1000.0), from_file.mistake_seek(0.0, true, false, -1000.0), "the next-mistake seek (the 2500 break) agrees");
    assert_eq!(rewound.mistake_seek(0.0, true, false, -1000.0), Some(1500.0));
    assert_eq!(rewound.practice_section_at(6500.0), Some((2000.0, 5000.0)), "the 4000 miss is the last mistake at or before 6500");
    assert!(rewound.readout_text_at(7000.0).is_some(), "the hit-error readout has its analysis");
}

#[test]
fn autoplay_gets_a_perfect_analysis_and_the_mistake_tools_find_nothing() {
    let map = Arc::new(load_playable(MAP.as_bytes(), &Mods::none()).unwrap());
    // Autoplay as `new_play` builds it: the perfect input as a replay for the judge.
    let replay = osu_app::autoplay::replay(&map);
    let mut holder = ReplayStatsHolder::for_player(&replay, &map, &Mods::none(), &ModExtras::default(), Arc::from(MAP.as_bytes()));
    let a = waited(&mut holder);
    assert!(a.events().is_empty(), "a perfect play marks no mistakes: {:?}", a.events());
    assert_eq!(holder.analyses(), 1, "one autoplay, one analysis");
    assert!(!holder.graph().is_empty(), "the timeline marks get their difficulty graph with the same run");
    // The keys read through the holder: with no mistakes there is nowhere to seek and no
    // section to practise, whatever the time or whether 50s/100s count too — nothing harmful.
    for t in [0.0, 2500.0, 4000.0, 7000.0] {
        assert_eq!(holder.mistake_seek(t, true, true, -1000.0), None, "next from {t}");
        assert_eq!(holder.mistake_seek(t, false, true, -1000.0), None, "previous from {t}");
        assert_eq!(holder.practice_section_at(t), None, "practice this at {t}");
    }
    // The readout still works: perfect hits at offset 0.
    assert_eq!(holder.readout_text_at(7000.0).as_deref(), Some("UR 0.0 (last 1 s 0.0) · mean +0.0 ms"));
}

/// A replaced holder (a difficulty change rebuilds the map and its analysis mid-replay,
/// `install_map`) has a fresh generation, so the host hands the new marks over once per
/// analysis in both looks: the HUD and the stable playfield record the generation handed.
#[test]
fn a_replaced_holders_analysis_reaches_the_timeline_marks_in_both_looks() {
    use osu_app::lazer_hud::LazerHud;
    use osu_app::playfield::Playfield;
    use osu_lazer::hud::HudSkin;
    use osu_lazer::replay_timeline::{ReplayTimelineData, TimelineKind};
    let map = Arc::new(load_playable(MAP.as_bytes(), &Mods::none()).unwrap());
    let replay = osu_app::autoplay::replay(&map);
    let mut first = ReplayStatsHolder::for_player(&replay, &map, &Mods::none(), &ModExtras::default(), Arc::from(MAP.as_bytes()));
    let _ = waited(&mut first);
    let mut second = ReplayStatsHolder::for_player(&replay, &map, &Mods::none(), &ModExtras::default(), Arc::from(MAP.as_bytes()));
    let _ = waited(&mut second);
    assert!(first.generation() != 0 && second.generation() != 0, "each analysis run has a generation");
    assert_ne!(first.generation(), second.generation(), "a replaced analysis is a new generation");

    let data = |t: f64| Some(ReplayTimelineData { events: vec![(t, TimelineKind::Miss)], graph: vec![(t, 0.5)] });
    // The lazer look: the HUD outlives the rebuild, so its handed generation must lag the new holder's.
    let assets = osu_app::skin::asset_dir().expect("lazer's extracted resources: set OSU_RS_ASSETS to the .assets/lazer folder");
    let mut hud = LazerHud::load(&assets).unwrap();
    hud.begin_play(HudSkin::Argon);
    hud.set_replay_timeline(first.generation(), data(1000.0));
    assert_eq!(hud.replay_timeline_gen(), first.generation());
    assert_ne!(hud.replay_timeline_gen(), second.generation(), "the host hands the replaced analysis over");
    hud.set_replay_timeline(second.generation(), data(2000.0));
    assert_eq!(hud.replay_timeline_gen(), second.generation(), "and then it is handed over once");
    // The stable look: the playfield records the same generations.
    let mut pf = Playfield::new(Arc::clone(&map));
    pf.set_stable_timeline(first.generation(), data(1000.0));
    assert_eq!(pf.stable_timeline_gen, first.generation());
    assert_ne!(pf.stable_timeline_gen, second.generation(), "the host hands the replaced analysis over");
    pf.set_stable_timeline(second.generation(), data(2000.0));
    assert_eq!(pf.stable_timeline_gen, second.generation(), "and then it is handed over once");
}
