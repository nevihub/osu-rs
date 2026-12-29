//! Findings of the judge review: a long frame gap, the score multiplier of slow rates, note lock between circles
//! with the same start time, and the capacity of the alive list.
//!
//! The note lock case is PROVEN against lazer's own player: the oracle (`lazer-oracle judge`) was run on a map with
//! the pattern below and on two hand-written replays; its answers are copied into `note_lock_with_simultaneous_circles`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::cell::Cell;
use std::sync::Arc;

use osu_core::{load_playable, Difficulty, Mods, PlayableBeatmap, Vec2};
use osu_judge::golden::{parse_frames, parse_judge, JudgeFile};
use osu_judge::{replay_inputs_at, run_replay, score_multiplier, HitResult, Judge, Judgement, ReplayFrame};

// ---------------------------------------------------------------------------------------------
// A counting allocator, armed only around the calls that must not allocate.
// ---------------------------------------------------------------------------------------------

struct Counting;

thread_local! {
    // Only the thread that arms the counter is counted, so tests running in parallel do not disturb each other.
    static ARMED: Cell<bool> = const { Cell::new(false) };
    static ALLOCS: Cell<usize> = const { Cell::new(0) };
}

fn note_alloc() {
    if ARMED.try_with(Cell::get).unwrap_or(false) {
        let _ = ALLOCS.try_with(|a| a.set(a.get() + 1));
    }
}

// SAFETY: forwards every allocation to the system allocator unchanged and only counts calls.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note_alloc();
        // SAFETY: the caller upholds `GlobalAlloc::alloc`'s contract; forward the request unchanged.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller passes a live allocation from this allocator for `layout`; forward the free unchanged.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note_alloc();
        // SAFETY: the caller upholds `GlobalAlloc::realloc`'s contract; forward the resize unchanged.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static A: Counting = Counting;

/// How many times the calling thread allocated while `f` ran.
fn counting<R>(f: impl FnOnce() -> R) -> (R, usize) {
    ALLOCS.with(|a| a.set(0));
    ARMED.with(|a| a.set(true));
    let r = f();
    ARMED.with(|a| a.set(false));
    (r, ALLOCS.with(Cell::get))
}

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

fn repo_root() -> PathBuf {
    manifest_dir().join("../..").canonicalize().expect("repo root")
}

fn map_text(od: u8, ar: u8, objects: &str) -> String {
    format!(
        "osu file format v14\n\n[General]\nMode: 0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:{od}\nApproachRate:{ar}\n\
         SliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n{objects}\n"
    )
}

struct Case {
    map: Arc<PlayableBeatmap>,
    frames: Vec<ReplayFrame>,
    golden: JudgeFile,
    passes: Vec<f64>,
}

fn load_case(name: &str) -> Case {
    let root = repo_root();
    let golden_dir = root.join("reference/golden");
    let read = |p: PathBuf| serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap();

    let golden = parse_judge(&read(golden_dir.join(format!("{name}.judge.json")))).expect("judge file");
    let stem: Vec<&str> = name.split('.').collect();
    let frames_file = if stem[2] == "auto" { format!("{}.{}.autoplay.json", stem[0], stem[1]) } else { format!("{name_}.frames.json", name_ = name.trim_end_matches(".judge")) };
    let frames = parse_frames(&read(golden_dir.join(frames_file))).expect("frames file").frames;
    let map_bytes = std::fs::read(root.join("reference/maps").join(format!("{}.osu", stem[0]))).expect("map");
    let map = Arc::new(load_playable(&map_bytes, &Mods::from_codes(&golden.mods).unwrap()).expect("playable"));
    let passes = golden.passes.clone().expect("passes");

    Case { map, frames, golden, passes }
}

/// What a thing that was judged is called: the object, and the nested object when there is one.
type Id = (usize, Option<usize>);

fn id(j: &Judgement) -> Id {
    (j.index, j.nested_index)
}

fn count_by_id(list: &[Judgement]) -> BTreeMap<Id, usize> {
    let mut m = BTreeMap::new();
    for j in list {
        *m.entry(id(j)).or_insert(0) += 1;
    }
    m
}

/// Replays the golden passes but leaves out every pass inside `(gap_start, gap_start + gap_len)`. `step` is called
/// for the first pass after the gap instead of a plain `update` when it is given.
fn replay_with_gap(c: &Case, gap_start: f64, gap_len: f64, jump: Option<Jump>) -> (Judge, Vec<Judgement>, usize) {
    let inputs = replay_inputs_at(&c.frames, &c.passes);
    let mut judge = Judge::new(Arc::clone(&c.map));
    let mut out = Vec::new();
    let mut skipped = 0;
    let mut first_after = true;

    for f in &inputs {
        if f.time > gap_start && f.time < gap_start + gap_len {
            skipped += 1;
            continue;
        }

        let jumped = f.time >= gap_start + gap_len && first_after;
        if jumped {
            first_after = false;
        }

        let (pos, l, r) = (Vec2::new(f.x, f.y), f.left, f.right);

        match jump {
            Some(step) if jumped => step(&mut judge, f.time, pos, l, r, &mut out),
            _ => judge.update(f.time, pos, l, r, &mut out),
        }
    }

    (judge, out, skipped)
}

type Jump = fn(&mut Judge, f64, Vec2, bool, bool, &mut Vec<Judgement>);

// ---------------------------------------------------------------------------------------------
// 1. A long frame gap
// ---------------------------------------------------------------------------------------------

/// The middle of a map: a 3 s gap in the passes, as when the window title bar is dragged.
fn gap_of(c: &Case) -> (f64, f64) {
    let n = c.map.objects.len();
    (c.map.objects[n * 2 / 5].start_time + 123.0, 3000.0)
}

fn check_gap_run(c: &Case, judge: &Judge, out: &[Judgement], gap_start: f64, gap_len: f64) {
    // every object has a result, and the play is over
    let unjudged: Vec<usize> = (0..c.map.objects.len()).filter(|&i| judge.object_result(i).is_none()).collect();
    assert!(unjudged.is_empty(), "{} objects have no result after the gap, first {:?}", unjudged.len(), &unjudged[..unjudged.len().min(8)]);
    assert!(judge.all_judged(), "all_judged() is false after the gap");

    // every judged thing is judged exactly once, and it is the same set of things lazer judged
    let ours = count_by_id(out);
    assert!(ours.values().all(|&n| n == 1), "something was judged twice");
    let mut lazer = BTreeMap::new();
    for (k, j) in c.golden.judgements.iter().enumerate() {
        let nested_index = golden_nested_index(&c.map, j);
        let _ = k;
        lazer.insert((j.index, nested_index), 1);
    }
    let only_lazer: Vec<&Id> = lazer.keys().filter(|k| !ours.contains_key(*k)).take(5).collect();
    let only_ours: Vec<&Id> = ours.keys().filter(|k| !lazer.contains_key(*k)).take(5).collect();
    assert!(only_lazer.is_empty() && only_ours.is_empty(), "judged things differ from lazer: only lazer {only_lazer:?}, only ours {only_ours:?}");

    // objects that lie clear of the gap get exactly lazer's verdicts and offsets
    let clear = |i: usize| {
        let o = &c.map.objects[i];
        o.end_time + 700.0 < gap_start || o.start_time > gap_start + gap_len + 700.0
    };
    let mut compared = 0;
    for l in &c.golden.judgements {
        if !clear(l.index) {
            continue;
        }
        let nested_index = golden_nested_index(&c.map, l);
        let o = out.iter().find(|o| id(o) == (l.index, nested_index)).expect("judged");
        assert_eq!((o.result, o.max_result), (l.result, l.max_result), "object {} outside the gap", l.index);
        assert!((o.time_offset - l.time_offset).abs() <= 1e-6, "object {} outside the gap: offset {} vs lazer {}", l.index, o.time_offset, l.time_offset);
        compared += 1;
    }
    assert!(compared > 100, "only {compared} judgements were compared outside the gap");

    // inside the gap nothing was played: no circle hit, every object with a start inside the gap is a miss
    for (i, o) in c.map.objects.iter().enumerate() {
        if o.start_time > gap_start + 50.0 && o.end_time < gap_start + gap_len - 50.0 && matches!(o.kind, osu_core::HitObjectKind::Circle) {
            let (r, _) = judge.object_result(i).unwrap();
            assert_eq!(r, HitResult::Miss, "circle {i} inside the gap");
        }
    }
}

/// The golden files do not hold `nested_index`; find it from the nested object's kind and time.
fn golden_nested_index(map: &PlayableBeatmap, j: &Judgement) -> Option<usize> {
    use osu_core::HitObjectKind;
    let kind = j.nested?;
    match &map.objects[j.index].kind {
        HitObjectKind::Slider(s) => s.nested.iter().position(|n| osu_judge::NestedKind::from(n.kind) == kind && n.start_time == j.time),
        HitObjectKind::Spinner(s) => s.ticks.iter().position(|t| t.start_time == j.time),
        _ => None,
    }
}

#[test]
fn a_long_gap_in_one_update_judges_every_object() {
    // The plain `update` after a 3 s stall: objects that were not alive yet must not be dropped without a result.
    let c = load_case("bezier_heavy.NM.auto");
    let (g0, len) = gap_of(&c);
    let (judge, out, skipped) = replay_with_gap(&c, g0, len, None);
    assert!(skipped > 100, "the gap skipped only {skipped} passes");
    check_gap_run(&c, &judge, &out, g0, len);
}

fn stepped(j: &mut Judge, t: f64, p: Vec2, l: bool, r: bool, out: &mut Vec<Judgement>) {
    j.update_stepped(t, p, l, r, out);
}

#[test]
fn a_long_gap_stepped_like_frame_stability_matches_lazer_outside_the_gap() {
    for name in ["bezier_heavy.NM.auto", "long_hard.NM.auto", "stacks.NM.auto"] {
        let c = load_case(name);
        let (g0, len) = gap_of(&c);
        let (judge, out, skipped) = replay_with_gap(&c, g0, len, Some(stepped));
        assert!(skipped > 100, "{name}: the gap skipped only {skipped} passes");
        check_gap_run(&c, &judge, &out, g0, len);

        // the catch-up is in order: results come in the order lazer would raise them, so the pass time of
        // objects judged by time never goes backwards
        let times: Vec<f64> = out.iter().filter(|j| j.nested.is_none() && j.result == HitResult::Miss).map(|j| j.time).collect();
        let inside: Vec<f64> = times.iter().copied().filter(|&t| t > g0 + 700.0 && t < g0 + len - 700.0).collect();
        assert!(inside.windows(2).all(|w| w[0] <= w[1]), "{name}: misses in the gap are out of order");
    }
}

#[test]
fn update_stepped_moves_in_sixtieths_of_a_second() {
    // lazer: FrameStabilityContainer.applyFrameStability.
    let mut j = judge_for_spinner();
    let mut out = Vec::new();
    let c = Vec2::new(256.0, 192.0);

    // the first call is one pass straight to the time (first consumption)
    assert_eq!(j.update_stepped(100.0, c, false, false, &mut out), 1);
    assert_eq!(j.now(), 100.0);
    // 20 ms ahead is not more than 1.2 sixtieths: one pass
    assert_eq!(j.update_stepped(120.0, c, false, false, &mut out), 1);
    // 3 s ahead: steps of 1/60 s, then the remainder
    let passes = j.update_stepped(3120.0, c, false, false, &mut out);
    assert_eq!(j.now(), 3120.0);
    assert!((180..=181).contains(&passes), "{passes} passes");
    // a time in the past is one pass that changes nothing
    assert_eq!(j.update_stepped(10.0, c, false, false, &mut out), 1);
    assert_eq!(j.now(), 3120.0);
}

fn judge_for_spinner() -> Judge {
    let map = load_playable(map_text(5, 9, "256,192,1000,12,0,3000").as_bytes(), &Mods::default()).expect("map");
    Judge::new(Arc::new(map))
}

#[test]
fn a_long_gap_with_sliders_and_spinners_in_it() {
    let c = load_case("spinner_heavy.NM.auto");
    let spinner_at = c.map.objects.iter().position(|o| matches!(o.kind, osu_core::HitObjectKind::Spinner(_))).expect("a spinner");
    let o = &c.map.objects[spinner_at];
    let g0 = o.start_time - 300.0;
    let (judge, out, _) = replay_with_gap(&c, g0, o.end_time - o.start_time + 600.0, Some(stepped));
    assert!(judge.all_judged());
    let (r, _) = judge.object_result(spinner_at).unwrap();
    assert_eq!(r, HitResult::Miss, "a spinner nobody spun is a miss");
    assert!(count_by_id(&out).values().all(|&n| n == 1));
}

// ---------------------------------------------------------------------------------------------
// 2. Live speed
// ---------------------------------------------------------------------------------------------

/// Turns the cursor 30 degrees per 20 ms pass around a spinner for 36 passes at `rate`, setting the rate before the
/// spin starts when `live` is given instead of loading the map with it.
fn spin_total(map_rate: f64, live_rate: Option<f64>) -> (f32, i32, f64) {
    let mods = Mods { rate: map_rate, ..Mods::none() };
    let map = load_playable(map_text(5, 9, "256,192,1000,12,0,30000").as_bytes(), &mods).expect("map");
    let mut j = Judge::new(Arc::new(map));
    let mut out = Vec::new();
    let centre = Vec2::new(256.0, 192.0);
    let at = |degrees: f32| {
        let a = degrees.to_radians();
        Vec2::new(centre.x + 100.0 * a.cos(), centre.y + 100.0 * a.sin())
    };

    j.update(500.0, at(0.0), false, false, &mut out);
    if let Some(r) = live_rate {
        j.set_rate(r);
    }

    let (mut angle, mut t) = (80.0, 1000.0);
    j.update(t, at(angle), true, false, &mut out);
    for _ in 0..36 {
        angle += 30.0;
        t += 20.0;
        j.update(t, at(angle), true, false, &mut out);
    }

    let v = j.spinner_view(0).unwrap();
    (v.total_rotation, v.completed_spins, j.rate())
}

#[test]
fn spinner_rotation_follows_the_live_rate() {
    // lazer: SpinnerRotationTracker.AddRotation: delta * Math.Abs(GetTrueGameplayRate()).
    let (at1, _, r1) = spin_total(1.0, None);
    assert!((at1 - 1080.0).abs() < 0.05 && r1 == 1.0);

    // loaded at 1.5x
    let (loaded, _, _) = spin_total(1.5, None);
    assert!((loaded - 1620.0).abs() < 0.1, "{loaded}");

    // the speed keys change it to 1.5x while the map was loaded at 1x
    let (live, _, r) = spin_total(1.0, Some(1.5));
    assert_eq!(r, 1.5);
    assert!((live - 1620.0).abs() < 0.1, "live rate 1.5 gave {live} degrees, not 1620");

    // and to 0.5x
    let (slow, _, _) = spin_total(1.0, Some(0.5));
    assert!((slow - 540.0).abs() < 0.1, "{slow}");

    // the map's own rate is the start; the live rate replaces it
    let (replaced, _, _) = spin_total(1.5, Some(1.0));
    assert!((replaced - 1080.0).abs() < 0.1, "{replaced}");
}

#[test]
fn the_live_rate_survives_reset_and_seek_and_is_stamped_on_results() {
    let map = load_playable(map_text(5, 9, "256,192,1000,1,0
256,192,2000,1,0").as_bytes(), &Mods::default()).expect("map");
    let mut j = Judge::new(Arc::new(map));
    j.set_rate(0.7);
    j.reset();
    assert_eq!(j.rate(), 0.7);
    j.seek(500.0);
    assert_eq!(j.rate(), 0.7);

    let mut out = Vec::new();
    j.update(500.0, Vec2::new(256.0, 192.0), false, false, &mut out);
    j.update(1000.0, Vec2::new(256.0, 192.0), true, false, &mut out);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].gameplay_rate, 0.7);
}

// ---------------------------------------------------------------------------------------------
// 3. Score multiplier of slow rates
// ---------------------------------------------------------------------------------------------

#[test]
fn score_multiplier_stays_positive_and_follows_lazers_half_time_range() {
    // lazer: ModHalfTime.SpeedChange is a BindableDouble(0.75) with MinValue 0.5, MaxValue 0.99, Precision 0.01;
    // ModDoubleTime's is 1.01..2. OsuScoreMultiplierCalculatorV2.halfTimeMultiplier gives 0.2 at 0.5x and rises by
    // 0.07 per 0.05x; lazer has no mod with a lower rate, so the rate is clamped like the setting is.
    let d = Difficulty::default();
    let at = |rate: f64| score_multiplier(&Mods { rate, ..Mods::none() }, &d);

    let mut last = 0.0;
    for k in 25..=200 {
        let rate = f64::from(k) / 100.0;
        let m = at(rate);
        assert!(m > 0.0, "rate {rate}: multiplier {m}");
        assert!(m >= last - 1e-12, "rate {rate}: multiplier {m} fell below {last}");
        last = m;
    }

    for k in 25..50 {
        assert!((at(f64::from(k) / 100.0) - 0.2).abs() < 1e-12, "rate {}", f64::from(k) / 100.0);
    }

    assert!((at(0.5) - 0.2).abs() < 1e-12);
    assert!((at(0.75) - 0.55).abs() < 1e-12);
    assert!((at(0.99) - 0.83).abs() < 1e-12);
    assert_eq!(at(1.0), 1.0);
    assert!((at(1.5) - 1.23).abs() < 1e-12);
    // 2.0: value 2.0, penalty 0.01: 0.46 + 1 - 0.01
    assert!((at(2.0) - 1.45).abs() < 1e-12);
    // above lazer's range
    assert!((at(2.5) - at(2.0)).abs() < 1e-12);
    // the rate a player types is what counts, not the float noise of the speed keys
    assert!((at(0.9) - at(0.1 * 9.0 + 1e-13)).abs() < 1e-12 && (at(0.9) - at(0.9 - 1e-13)).abs() < 1e-12);
}

// ---------------------------------------------------------------------------------------------
// 4. Note lock with two circles at the same time
// ---------------------------------------------------------------------------------------------

/// Pattern (OD 5, AR 5): A (100,100) and B (400,300) both at 3000, C (250,200) at 3010, D (300,250) at 5000.
/// Variant 1 hits B at 2995, then C at 2998. Variant 2 hits A at 2995, then C at 2998. Then D is hit at 4995.
/// lazer's answers (oracle `judge`, files kept next to the report) in the list order of its judgements:
///   variant 1: B Great -5, A Miss -2, C Great -12, D Great -5
///   variant 2: A Great -5, B Miss 152, C Miss 158, D Great -5
fn note_lock_run(first: (f32, f32)) -> Vec<(usize, HitResult, f64)> {
    let objects = "100,100,3000,5,0,0:0:0:0:\n400,300,3000,1,0,0:0:0:0:\n250,200,3010,1,0,0:0:0:0:\n300,250,5000,1,0,0:0:0:0:";
    let map = Arc::new(load_playable(map_text(5, 5, objects).as_bytes(), &Mods::default()).expect("map"));
    let f = |time: f64, p: (f32, f32), left: bool| ReplayFrame { time, x: p.0, y: p.1, left, right: false };
    let c = (250.0, 200.0);
    let d = (300.0, 250.0);
    let frames = [
        f(0.0, first, false),
        f(2990.0, first, false),
        f(2995.0, first, true),
        f(2996.0, first, false),
        f(2997.0, c, false),
        f(2998.0, c, true),
        f(2999.0, c, false),
        f(4990.0, d, false),
        f(4995.0, d, true),
        f(4996.0, d, false),
        f(7000.0, d, false),
    ];
    let outcome = run_replay(map, &frames);
    assert!(outcome.finished);
    outcome.judgements.iter().map(|j| (j.index, j.result, j.time_offset)).collect()
}

#[test]
fn streamed_playback_inputs_equal_resampling_the_full_recorded_passes() {
    use osu_judge::{playback_inputs, run_replay_autopilot, run_replay_with_source, InputSource};

    let objects = "100,192,3000,1,0\n400,192,3000,1,0\n260,192,3125,1,0\n100,192,6000,2,0,L|380:192,3,280\n118,192,6500,1,0";
    let f = |time, x, left, right| ReplayFrame { time, x, y: 192.0, left, right };
    let frames = [
        f(500.0, 100.0, false, false),
        f(3010.0, 260.0, true, false),
        f(3010.0, 260.0, false, false),
        f(3010.0, 260.0, false, true),
        f(3020.5, 260.0, false, false),
        f(6000.0, 100.0, true, false),
        f(6010.0, 100.0, false, false),
        f(6500.0, 118.0, false, true),
        f(6504.5, 118.0, false, false),
    ];
    for code in ["NM", "CL", "DT", "HT", "RX", "AP"] {
        let mods = Mods::from_codes(code).unwrap();
        let map = Arc::new(load_playable(map_text(2, 8, objects).as_bytes(), &mods).unwrap());
        let auto = map.mods.assist.autopilot.then_some(frames.as_slice());
        for raw in [frames.as_slice(), &[]] {
            for source in [None, Some(InputSource::LegacyReplay), Some(InputSource::Replay)] {
                let full = match source {
                    Some(src) => run_replay_with_source(Arc::clone(&map), raw, auto, src),
                    None => run_replay_autopilot(Arc::clone(&map), raw, auto, &mut |_, _| {}),
                };
                let expected = replay_inputs_at(raw, &full.passes);
                let got = playback_inputs(Arc::clone(&map), Arc::from(raw), auto, source);
                assert_eq!(got.len(), expected.len());
                for (i, (a, b)) in got.iter().zip(expected).enumerate() {
                    assert_eq!(*a, b, "mods={code} source={source:?} pass={i}");
                }
            }
        }
    }
}

#[test]
fn forced_miss_order_follows_reused_drawables_for_simultaneous_circles() {
    // lazer: StartTimeOrderedHitPolicy.HandleHit. Two circles at 6000 are missed by
    // hitting the third at 6010. The first pair's fades decide which slot is reused first.
    let objects = "100,192,3000,1,0\n400,192,3300,1,0\n100,192,6000,1,0\n400,192,6000,1,0\n260,192,6125,1,0\n300,250,9800,1,0";
    let map = Arc::new(load_playable(map_text(2, 8, objects).as_bytes(), &Mods::default()).unwrap());
    let f = |time, x, left| ReplayFrame { time, x, y: 192.0, left, right: false };

    for (a, b, want) in [(true, true, [3, 2]), (false, false, [3, 2]), (true, false, [2, 3])] {
        let frames = [
            f(1500.0, 100.0, false),
            f(3000.0, 100.0, a),
            f(3010.0, 100.0, false),
            f(3300.0, 400.0, b),
            f(3320.0, 400.0, false),
            f(5990.0, 260.0, false),
            f(6010.0, 260.0, true),
            f(6030.0, 260.0, false),
            f(10400.0, 260.0, false),
        ];
        let outcome = run_replay(Arc::clone(&map), &frames);
        let missed: Vec<_> = outcome.judgements.iter().filter(|j| j.result == HitResult::Miss && j.time_offset == 10.0).map(|j| j.index).collect();
        assert_eq!(missed, want, "first pair hit: {a}, {b}");
        assert_eq!((outcome.judgements[4].index, outcome.judgements[4].result), (4, HitResult::Ok));
    }
}

#[test]
fn note_lock_with_simultaneous_circles_matches_lazer() {
    use HitResult::{Great, Miss};
    let want1 = [(1, Great, -5.0), (0, Miss, -2.0), (2, Great, -12.0), (3, Great, -5.0)];
    let want2 = [(0, Great, -5.0), (1, Miss, 152.0), (2, Miss, 158.0), (3, Great, -5.0)];

    for (name, got, want) in [("hit B first", note_lock_run((400.0, 300.0)), want1), ("hit A first", note_lock_run((100.0, 100.0)), want2)] {
        assert_eq!(got.len(), want.len(), "{name}: {got:?}");
        for (g, w) in got.iter().zip(&want) {
            assert!(g.0 == w.0 && g.1 == w.1 && (g.2 - w.2).abs() < 1e-6, "{name}: lazer {w:?}, ours {g:?} (all: {got:?})");
        }
    }
}

// ---------------------------------------------------------------------------------------------
// 5. Capacity
// ---------------------------------------------------------------------------------------------

#[test]
fn update_does_not_allocate_with_500_notes_alive_at_once() {
    // 500 stacked circles 2 ms apart at AR 0 (preempt 1800 ms): all of them are alive together.
    let mut objects = String::new();
    for k in 0..500 {
        objects.push_str(&format!("256,192,{},1,0,0:0:0:0:\n", 5000 + k * 2));
    }
    let map = Arc::new(load_playable(map_text(5, 0, &objects).as_bytes(), &Mods::default()).expect("map"));
    let mut judge = Judge::new(Arc::clone(&map));
    let mut out: Vec<Judgement> = Vec::with_capacity(4096);
    let cursor = Vec2::new(256.0, 192.0);

    let (_, allocs) = counting(|| {
        let mut t = 0.0;
        while t < 7500.0 {
            // click now and then, so hits and misses both happen
            let down = (t as i64 / 16) % 7 == 0;
            judge.update(t, cursor, down, false, &mut out);
            t += 16.0;
        }
    });

    assert!(judge.all_judged(), "{} judgements", out.len());
    assert_eq!(allocs, 0, "update allocated {allocs} times");
}

#[test]
fn due_slider_ticks_precede_repeats_through_gaps_and_restarts() {
    // Two 500 ms spans with three ticks each, then the tail 36 ms early while held.
    let text = map_text(5, 9, "256,192,1000,2,0,L|396:192,2,140").replace("SliderTickRate:1", "SliderTickRate:4");
    let map = Arc::new(load_playable(text.as_bytes(), &Mods::none()).unwrap());
    let mut judge = Judge::new(map);
    let mut out = Vec::new();
    let start = Vec2::new(256.0, 192.0);
    for attempt in 0..3 {
        match attempt {
            1 => judge.reset(),
            2 => judge.seek(900.0),
            _ => {}
        }
        out.clear();
        judge.update(900.0, start, false, false, &mut out);
        judge.update(1000.0, start, true, false, &mut out);
        judge.update(1900.0, start, true, false, &mut out);
        judge.update(1963.99, start, true, false, &mut out);
        let order: Vec<_> = out.iter().filter_map(|j| j.nested_index).collect();
        assert_eq!(order, [0, 1, 2, 3, 5, 6, 7, 4]);
        judge.update(1964.0, start, true, false, &mut out);
        assert_eq!(out.last().unwrap().result, HitResult::SliderTailHit);
        judge.update(2000.0, start, true, false, &mut out);
        assert!(judge.all_judged());
        assert_eq!(judge.slider_tracking(0), Some(true));
        judge.update(2001.0, start, true, false, &mut out);
        assert_eq!(judge.slider_tracking(0), Some(false));
        assert_eq!(out.len(), 10);
    }
}

#[test]
fn a_tick_due_before_a_missed_head_is_checked_again_on_the_next_pass() {
    let text = map_text(5, 9, "256,192,1000,2,0,L|396:192,1,140").replace("SliderTickRate:1", "SliderTickRate:8");
    let mut judge = Judge::new(Arc::new(load_playable(text.as_bytes(), &Mods::none()).unwrap()));
    let mut out = Vec::new();
    for t in [900.0, 1063.0, 1160.0] {
        judge.update(t, Vec2::ZERO, false, false, &mut out);
    }
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].nested_index, Some(0));
    judge.update(1160.0, Vec2::ZERO, false, false, &mut out);
    assert_eq!(out.iter().filter_map(|j| j.nested_index).collect::<Vec<_>>(), [0, 1, 2]);
    assert!(out.iter().all(|j| !j.result.is_hit()));
}

#[test]
fn an_out_of_order_slider_tick_still_fires_on_its_own_pass() {
    let text = map_text(5, 9, "256,192,1000,2,0,L|396:192,1,140").replace("SliderTickRate:1", "SliderTickRate:4");
    let mut map = load_playable(text.as_bytes(), &Mods::none()).unwrap();
    let osu_core::HitObjectKind::Slider(slider) = &mut map.objects[0].kind else { unreachable!() };
    slider.nested.swap(1, 2);
    let mut judge = Judge::new(Arc::new(map));
    let mut out = Vec::new();
    for t in [900.0, 1000.0, 1125.0, 1250.0] {
        judge.update(t, Vec2::new(256.0, 192.0), t >= 1000.0, false, &mut out);
    }
    assert_eq!(out.iter().filter_map(|j| j.nested_index).collect::<Vec<_>>(), [0, 2, 1]);
}

#[test]
fn score_setup_streams_nested_results_without_allocations() {
    let text = map_text(5, 9, "256,192,1000,1,0\n256,192,2000,2,0,L|356:192,2,140\n256,192,4000,8,0,8000");
    for (mods, tail) in [("NM", HitResult::SliderTailHit), ("CL", HitResult::SmallTickHit)] {
        let map = load_playable(text.as_bytes(), &Mods::from_codes(mods).unwrap()).unwrap();
        let (setup, allocs) = counting(|| osu_judge::ScoreSetup::simulate(&map));
        assert_eq!(allocs, 0, "{mods}");
        assert_eq!(setup.maximum_statistics[tail.index()], 1);
        assert_eq!(setup.max_basic_judgements, 3);
        assert!(setup.maximum_statistics[HitResult::SmallBonus.index()] > 0);
        assert!(setup.maximum_statistics[HitResult::LargeBonus.index()] > 0);
    }
}

#[test]
fn a_first_frame_far_past_the_objects_counts_them_as_not_played() {
    // lazer's lifetime manager never makes an object alive whose whole lifetime is past at the first frame, so it is
    // never judged. Like an object skipped by a seek, it must not keep `all_judged` false.
    let map = load_playable(map_text(5, 9, "256,192,1000,1,0\n256,192,2000,1,0\n256,192,9000,1,0").as_bytes(), &Mods::default()).expect("map");
    let mut j = Judge::new(Arc::new(map));
    let mut out = Vec::new();
    j.update(8000.0, Vec2::new(0.0, 0.0), false, false, &mut out);
    assert!(out.is_empty());
    assert!(j.is_skipped(0) && j.is_skipped(1) && !j.is_skipped(2));
    j.update(9500.0, Vec2::new(0.0, 0.0), false, false, &mut out);
    assert!(j.all_judged());
    assert_eq!(out.len(), 1);
}

fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}

#[test]
fn classic_previous_stack_uses_the_alive_list_before_this_update() {
    // lazer: LegacyHitPolicy.CheckHittable. The circle missed at 6680 shields
    // the next press from a stacked slider through the input phase at 6781.
    // A later tie switches the storage of the alive list without changing it here.
    let mods = Mods::from_codes("CL").unwrap();
    let f = |time, x, left, right| ReplayFrame { time, x, y: 192.0, left, right };
    for extra in ["", "\n400,250,9800,1,0"] {
        let objects = format!("100,192,6000,2,0,L|380:192,3,280\n100,192,6500,1,0\n300,192,6781,1,0\n300,250,9800,1,0{extra}");
        let map = Arc::new(load_playable(map_text(2, 8, &objects).as_bytes(), &mods).unwrap());
        assert!(map.objects[0].stack_height > 0);
        for (press, expected) in [(6781.0, HitResult::Great), (6782.0, HitResult::Miss)] {
            let frames = [
                f(4500.0, 100.0, false, false),
                f(5800.0, 100.0, false, false),
                f(6000.0, 100.0, true, false),
                f(6010.0, 100.0, false, false),
                f(6675.0, 300.0, false, false),
                f(6680.0, 300.0, false, false),
                f(press - 1.0, 300.0, false, false),
                f(press, 300.0, false, true),
                f(press + 25.0, 300.0, false, false),
                f(10400.0, 300.0, false, false),
            ];
            let outcome = run_replay(Arc::clone(&map), &frames);
            let result = |i| outcome.judgements.iter().find(|j| j.index == i).unwrap();
            assert_eq!((result(1).result, result(1).time_offset), (HitResult::Miss, 180.0));
            assert_eq!(result(2).result, expected, "press={press} extra={extra}");
        }
    }
}

// PROVEN: lazer-oracle judge, v2026.1203.0, OD 2. At the same press time a
// different preceding update changes whether the slider still catches the click.
#[test]
fn classic_slider_head_only_blocks_while_present_on_the_previous_update() {
    for (hit, animations, press, last_blocked, first_free) in [
        (false, true, 6282.0, 6280.75, 6281.0), // missed at 6180, 100 ms fade
        (false, false, 6282.0, 6280.75, 6281.0),
        (true, true, 6803.0, 6800.75, 6801.0), // hit at 6000, delayed fade
        (true, false, 6062.0, 6060.75, 6061.0), // same hit, only the 60 ms fade
    ] {
        let objects = format!("100,192,6000,2,0,L|380:192,3,280\n118,192,{press},1,0\n300,250,9800,1,0");
        let mods = Mods { classic: Some(osu_core::ClassicMod::default()), ..Mods::none() };
        let map = Arc::new(load_playable(map_text(2, 8, &objects).as_bytes(), &mods).unwrap());
        for live in [false, true] {
            for (previous, allowed) in [(last_blocked, false), (first_free, true)] {
                let mut judge = Judge::new(Arc::clone(&map));
                let mut out = Vec::new();
                let head = Vec2::new(100.0, 192.0);
                let circle = Vec2::new(118.0, 192.0);
                judge.set_hit_animations(animations);
                judge.update(5800.0, head, false, false, &mut out);
                judge.update(6000.0, head, hit, false, &mut out);
                judge.update(6010.0, head, false, false, &mut out);
                if !hit {
                    judge.update(6180.0, circle, false, false, &mut out);
                }
                // Toggling animations must not change the fade already in progress.
                judge.set_hit_animations(!animations);
                let expected = if hit { (HitResult::LargeTickHit, 6000.0) } else { (HitResult::LargeTickMiss, 6180.0) };
                assert_eq!(judge.slider_nested_result(0, 0), Some(expected));
                judge.update(previous, circle, false, false, &mut out);
                if live {
                    judge.apply_live_input(circle, false, true, &mut out);
                } else {
                    judge.update(press, circle, false, true, &mut out);
                }
                assert_eq!(judge.object_result(1).map(|r| r.0), allowed.then_some(HitResult::Great), "hit={hit} animations={animations} previous={previous} live={live}");
            }
        }
    }
}

#[test]
fn classic_playback_uses_the_hit_animation_setting_when_the_head_is_judged() {
    use osu_judge::{run_replay_for_playback, InputSource};

    let objects = "100,192,6000,2,0,L|380:192,3,280\n118,192,6500,1,0\n300,250,9800,1,0";
    let mods = Mods { classic: Some(osu_core::ClassicMod::default()), ..Mods::none() };
    let map = Arc::new(load_playable(map_text(2, 8, objects).as_bytes(), &mods).unwrap());
    let f = |time, x, left, right| ReplayFrame { time, x, y: 192.0, left, right };
    let frames = [
        f(4500.0, 100.0, false, false),
        f(5800.0, 100.0, false, false),
        f(6000.0, 100.0, true, false),
        f(6010.0, 100.0, false, false),
        f(6499.0, 118.0, false, false),
        f(6500.0, 118.0, false, true),
        f(6520.0, 118.0, false, false),
        f(10400.0, 118.0, false, false),
    ];
    for source in [None, Some(InputSource::Replay), Some(InputSource::LegacyReplay)] {
        for (animations, expected) in [(true, HitResult::Miss), (false, HitResult::Great)] {
            let outcome = run_replay_for_playback(Arc::clone(&map), &frames, None, source, animations);
            let circle = outcome.judgements.iter().find(|j| j.index == 1).unwrap();
            assert_eq!(circle.result, expected, "source={source:?} animations={animations}");
        }
    }
}
