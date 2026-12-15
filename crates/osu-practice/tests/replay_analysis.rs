//! Replay analyzer data, checked against values worked out by hand (osu-rs's own tool, so no
//! lazer oracle: each expectation below is computed in the comments from the judgements encoded).
//!
//! The map, by hand (beat 500 ms, OD 5, SliderMultiplier 1.4, as in `practice_seek.rs`): a circle
//! at 1000, a 280 px slider at 2000 lasting 1000 ms (head 2000, one tick 2500, tail 3000), then
//! circles at 4000, 4500, 5000, 6000 and 7000. First object 1000, last object end 7000.
use osu_practice::replay_analysis::{difficulty_graph, EventKind, HitErrorStats, ReplayAnalysis};
use osu_core::{load_playable, Mods};
use osu_judge::{HitResult, Judgement, JudgementScore, NestedKind, ReplayFrame};
use osu_replay::Osr;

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

/// The hand-encoded play: circle Great (-40), slider head Great (+20), slider tick missed,
/// slider tail dropped (IgnoreMiss, keeps combo), slider itself IgnoreHit, Ok at 4000 (+60 at
/// 2x, i.e. +30), Great at 4500 (+10), Meh at 5000 (-10), Great at 6000 (+50), miss at 7000.
fn hand_analysis() -> ReplayAnalysis {
    let map = load_playable(MAP.as_bytes(), &Mods::none()).unwrap();
    assert_eq!(map.objects.len(), 7);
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

fn kind_time(a: &ReplayAnalysis) -> Vec<(f64, EventKind)> {
    a.events().iter().map(|e| (e.time, e.kind)).collect()
}

fn close(got: Option<f64>, want: f64) {
    let got = got.expect("a value");
    assert!((got - want).abs() < 1e-9, "{got} against {want}");
}

#[test]
fn hand_encoded_events_are_the_tick_break_the_ok_the_meh_and_the_miss() {
    let a = hand_analysis();
    // The dropped tail at 3000 and the slider's own IgnoreHit raise no event.
    assert_eq!(kind_time(&a), [(2500.0, EventKind::SliderBreak), (4000.0, EventKind::Ok), (5000.0, EventKind::Meh), (7000.0, EventKind::Miss)]);
    assert_eq!(a.events()[0].object_index, 1, "the break belongs to the slider");
    assert_eq!(a.first_time(), 1000.0);
    assert_eq!(a.last_end_time(), 7000.0);
}

#[test]
fn next_and_previous_skip_ties_at_t_and_respect_kinds() {
    let a = hand_analysis();
    let all = [EventKind::Miss, EventKind::SliderBreak, EventKind::Meh, EventKind::Ok];
    // Ties at exactly t are skipped, in both directions.
    assert_eq!(a.next_event_after(2500.0, &all).map(|e| e.time), Some(4000.0));
    assert_eq!(a.prev_event_before(4000.0, &all).map(|e| e.time), Some(2500.0));
    assert_eq!(a.prev_event_before(2500.0, &all), None);
    assert_eq!(a.next_event_after(7000.0, &all), None);
    // Kind filters.
    assert_eq!(a.next_event_after(0.0, &[EventKind::Miss]).map(|e| e.time), Some(7000.0));
    assert_eq!(a.next_event_after(2500.0, &[EventKind::SliderBreak]), None, "the break at t is skipped and there is no later one");
    assert_eq!(a.next_event_after(2499.0, &[EventKind::SliderBreak]).map(|e| e.time), Some(2500.0));
    assert_eq!(a.prev_event_before(10_000.0, &[EventKind::Meh]).map(|e| e.time), Some(5000.0));
    assert_eq!(a.next_event_after(0.0, &[]), None, "no kinds, no event");
}

#[test]
fn global_and_local_hit_errors_match_hand_worked_numbers() {
    let a = hand_analysis();
    // Rate-divided errors by hand: -40 (1000), +20 (2000 head), +60/2 = +30 (4000), +10 (4500),
    // -10 (5000), +50 (6000). The tick miss, tail and miss contribute nothing.
    // Global up to 5000: -40, 20, 30, 10, -10 -> sum 10, mean 2; squared deviations from 2 are
    // 1764 + 324 + 784 + 64 + 144 = 3080; variance 3080/5 = 616; UR = 10 * sqrt(616).
    let g = a.global_hit_errors_at(5000.0);
    assert_eq!(g.count, 5);
    close(g.mean_ms, 2.0);
    close(g.unstable_rate, 248.19347291981714);
    // Up to 4000: -40, 20, 30 -> mean 10/3; deviations -130/3, 50/3, 80/3, squares sum 25800/9;
    // variance 8600/9; UR = 10 * sqrt(8600/9). (Without the 2x division the +60 would give mean 40/3.)
    let g = a.global_hit_errors_at(4000.0);
    assert_eq!(g.count, 3);
    close(g.mean_ms, 10.0 / 3.0);
    close(g.unstable_rate, 309.12061651652346);
    // Before the first hit: nothing. At the first hit: one hit, UR 0.
    assert_eq!(a.global_hit_errors_at(999.0), HitErrorStats { count: 0, mean_ms: None, unstable_rate: None });
    let one = a.global_hit_errors_at(1000.0);
    assert_eq!(one.count, 1);
    close(one.mean_ms, -40.0);
    close(one.unstable_rate, 0.0);
    // Local, last 1000 ms (t-1000, t]: at 5000 the hits are +10 (4500) and -10 (5000) -> mean 0,
    // population std 10, UR 100. The +30 at exactly 4000 = t-1000 is out.
    let l = a.local_hit_errors_at(5000.0);
    assert_eq!(l.count, 2);
    close(l.mean_ms, 0.0);
    close(l.unstable_rate, 100.0);
    // At 6000 the window (5000, 6000] holds only the +50 at 6000: the -10 at exactly t-1000 is out.
    let l = a.local_hit_errors_at(6000.0);
    assert_eq!(l.count, 1);
    close(l.mean_ms, 50.0);
    close(l.unstable_rate, 0.0);
    // At 4000 the window (3000, 4000] holds only the +30 there.
    let l = a.local_hit_errors_at(4000.0);
    assert_eq!(l.count, 1);
    close(l.mean_ms, 30.0);
}

#[test]
fn hit_errors_are_divided_by_the_playback_rate() {
    // +45 ms and +75 ms late at 1.5x are +30 and +50 in real time: mean 40, population std 10,
    // UR 100. Un-divided they would be mean 60, UR 150.
    let map = load_playable(MAP.as_bytes(), &Mods::none()).unwrap();
    let a = ReplayAnalysis::from_judgements(
        &map,
        vec![
            judgement(0, None, 1000.0, HitResult::Great, HitResult::Great, 45.0, 1.5),
            judgement(2, None, 4000.0, HitResult::Great, HitResult::Great, 75.0, 1.5),
        ],
    );
    let g = a.global_hit_errors_at(4000.0);
    assert_eq!(g.count, 2);
    close(g.mean_ms, 40.0);
    close(g.unstable_rate, 100.0);
}

#[test]
fn practice_section_clamps_to_the_first_object_and_the_last_end() {
    let a = hand_analysis();
    // A = t - 2000 clamped to 1000 (first object), B = t + 1000 clamped to 7000 (last end).
    assert_eq!(a.practice_section(2500.0), (1000.0, 3500.0), "low end clamped: 500 -> 1000");
    assert_eq!(a.practice_section(4000.0), (2000.0, 5000.0), "unclamped");
    assert_eq!(a.practice_section(7000.0), (5000.0, 7000.0), "high end clamped: 8000 -> 7000");
    assert_eq!(a.practice_section(1000.0), (1000.0, 2000.0));
}

/// A hand-built map: slow jumps at 1000, 2000, 3000, a dense burst every 125 ms from 4000 to 6000
/// alternating between the two corners, then slow jumps at 7000, 8000, 9000. First difficulty object
/// (the second hit object) at 2000, last object at 9000.
fn dense_map() -> String {
    let mut s = String::from("osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n");
    let add = |s: &mut String, t: u32, far: bool| {
        let (x, y) = if far { (412, 284) } else { (100, 100) };
        s.push_str(&format!("{x},{y},{t},1,0\n"));
    };
    add(&mut s, 1000, false);
    add(&mut s, 2000, true);
    add(&mut s, 3000, false);
    for i in 0..17 {
        add(&mut s, 4000 + i * 125, i % 2 == 1);
    }
    add(&mut s, 7000, false);
    add(&mut s, 8000, true);
    add(&mut s, 9000, false);
    s
}

#[test]
fn the_difficulty_graph_peaks_in_the_dense_part_and_is_normalised() {
    let graph = difficulty_graph(dense_map().as_bytes(), &osu_pp::Mods::NOMOD).unwrap();
    // Sections of 400 map-ms from the first difficulty object at 2000 to the last object at 9000:
    // (9000 - 2000) / 400 + 1 = 18 points, at 2000, 2400, ..., 8800.
    assert_eq!(graph.len(), 18);
    assert_eq!(graph[0].0, 2000.0);
    for w in graph.windows(2) {
        assert_eq!(w[1].0 - w[0].0, 400.0, "points in time order, 400 ms apart");
    }
    assert!(graph.iter().all(|p| (0.0..=1.0).contains(&p.1)), "values within 0..=1: {graph:?}");
    assert!(graph.iter().any(|p| p.1 == 1.0), "the tallest point is exactly 1.0");
    let peak = graph.iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
    assert!((4000.0..=6000.0).contains(&peak.0), "the tallest point at {} lies in the dense part (4000..=6000)", peak.0);
}

#[test]
fn the_difficulty_graph_with_double_time_has_600_map_ms_sections() {
    let dt = osu_pp::Mods { bits: 64, clock_rate: Some(1.5), ..osu_pp::Mods::NOMOD };
    let graph = difficulty_graph(dense_map().as_bytes(), &dt).unwrap();
    // 400 ms of rate-adjusted time is 600 map-ms at 1.5x: (9000 - 2000) / 600 + 1 = 12 points,
    // still starting at the first difficulty object in map time, 2000.
    assert_eq!(graph.len(), 12);
    assert_eq!(graph[0].0, 2000.0, "map-time origin");
    for w in graph.windows(2) {
        assert_eq!(w[1].0 - w[0].0, 600.0, "600 map-ms apart at Double Time");
    }
    assert!(graph.iter().all(|p| (0.0..=1.0).contains(&p.1)));
    assert!(graph.iter().any(|p| p.1 == 1.0));
    let peak = graph.iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
    assert!((4000.0..=6000.0).contains(&peak.0), "the tallest point at {} lies in the dense part", peak.0);
}

#[test]
fn the_difficulty_graph_of_an_empty_map_is_empty() {
    let empty = "osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n";
    assert_eq!(difficulty_graph(empty.as_bytes(), &osu_pp::Mods::NOMOD), Ok(Vec::new()));
}

/// Hand-built perfect input for `MAP`: press exactly on each object (following a slider's
/// ball while held, in 16 ms steps), let go 50 ms after it ends.
fn perfect_frames(map: &osu_core::PlayableBeatmap) -> Vec<ReplayFrame> {
    let mut frames = Vec::new();
    for (i, o) in map.objects.iter().enumerate() {
        let (left, right) = (i % 2 == 0, i % 2 == 1);
        let p = o.stacked_position();
        frames.push(ReplayFrame { time: o.start_time, x: p.x, y: p.y, left, right });
        if let osu_core::HitObjectKind::Slider(s) = &o.kind {
            let mut j = 16.0;
            while o.start_time + j < o.end_time {
                let q = s.position_at_time(o.start_time + j);
                frames.push(ReplayFrame { time: o.start_time + j, x: p.x + q.x, y: p.y + q.y, left, right });
                j += 16.0;
            }
            let e = o.stacked_end_position();
            frames.push(ReplayFrame { time: o.end_time, x: e.x, y: e.y, left, right });
        }
        frames.push(ReplayFrame { time: o.end_time + 50.0, x: p.x, y: p.y, left: false, right: false });
    }
    frames.sort_by(|a, b| a.time.total_cmp(&b.time));
    frames
}

#[test]
fn a_rejudged_replay_gives_the_encoded_meh_slider_break_miss_and_ok() {
    // Perfect autoplay input, then hand edits (OD 5 windows: great 49.5, ok 99.5, meh 149.5 ms):
    // the circle at 1000 is pressed 120 ms late (Meh), the slider's button is released across its
    // tick at 2500 (tick missed, head and tail still hit), the circle at 4000 is never pressed
    // (Miss), and the circle at 5000 is pressed 80 ms late (Ok). The other circles stay perfect.
    let map = load_playable(MAP.as_bytes(), &Mods::none()).unwrap();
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
    let mut osr = Osr::new(&osu_core::golden::md5_hex(MAP.as_bytes()), "tester");
    osr.frames = frames;
    let a = ReplayAnalysis::analyze(&osr, MAP.as_bytes()).unwrap();
    assert_eq!(kind_time(&a), [(1000.0, EventKind::Meh), (2500.0, EventKind::SliderBreak), (4000.0, EventKind::Miss), (5000.0, EventKind::Ok)]);
    // Timed hits only: the Meh, the slider head, the perfect circles at 4500, 6000 and 7000, and
    // the Ok. The missed tick, the tail (no hit windows) and the miss are out.
    assert_eq!(a.global_hit_errors_at(f64::INFINITY).count, 6);
}
