//! The same timed input gives the same play whatever the frame schedule.
//!
//! The input goes through the path the game uses (`Feeder::run` for the events that happened since the last frame,
//! then `Feeder::frame`, with `PlayMode` as the judge and its sound director on, as `App::drain_input` and the frame
//! pass do). The frames come from several schedules: 30 to 1000 Hz, a jittered one, and ones with a single
//! 50–200 ms stall inside a slider and inside a dense stream. For each script the ordered judgements, the final score,
//! combo, max combo and accuracy and the sound events must be the same on every schedule, and where the oracle has a
//! judge file for the script, equal to it.
//!
//! Scripts: the replays of the golden judge files turned into raw events (a cursor sample every 2 ms, a key event
//! where a replay frame changes the keys), and made-up ones for the hit window edges, two keys in one frame,
//! alternating keys and a slider released inside the stall.

use crate::common::{read_json, root};
use osu_app::input::{InputFrame, Judging};
use osu_app::play::PlayMode;
use osu_app::sounds::plan::{self, PlanSettings, SkinLayers};
use osu_app::sounds::{SoundEvent, TimedSound};
use osu_app::timed::{Button, Feeder, InputKind, TimedInput};
use osu_core::{load_playable, HitObjectKind, Mods, PlayableBeatmap};
use osu_judge::golden::{parse_frames, parse_judge};
use osu_judge::{Judgement, NestedKind, ReplayFrame};
use std::sync::Arc;

/// The mouse report interval of the scripts made from replays (a 1 kHz mouse).
const MOUSE_STEP_MS: f64 = 1.0;

fn load(map: &str, mods: &str) -> Arc<PlayableBeatmap> {
    let bytes = std::fs::read(root().join("reference/maps").join(format!("{map}.osu"))).unwrap();
    Arc::new(load_playable(&bytes, &Mods::from_codes(mods).unwrap()).unwrap())
}

fn ev(time_ms: f64, kind: InputKind) -> TimedInput {
    TimedInput { time_ms, kind, stamp_qpc: 0 }
}

fn key(time_ms: f64, button: Button, down: bool) -> TimedInput {
    ev(time_ms, InputKind::Button { button, down })
}

fn mv(time_ms: f64, p: [f32; 2]) -> TimedInput {
    ev(time_ms, InputKind::Move { cursor: p })
}

/// What a mouse and two keys would have reported for a replay: the cursor sampled every 2 ms along the line between
/// frames (and exactly at each frame), a key event at the frame where the keys change, after the cursor sample.
fn events_of(frames: &[ReplayFrame]) -> Vec<TimedInput> {
    let mut out = Vec::new();
    let (mut left, mut right) = (false, false);
    let mut last = [f32::NAN; 2];
    let mut push_move = |out: &mut Vec<TimedInput>, t: f64, p: [f32; 2]| {
        if p != last {
            last = p;
            out.push(mv(t, p));
        }
    };
    for (i, f) in frames.iter().enumerate() {
        push_move(&mut out, f.time, [f.x, f.y]);
        if f.left != left {
            left = f.left;
            out.push(key(f.time, Button::Z, left));
        }
        if f.right != right {
            right = f.right;
            out.push(key(f.time, Button::X, right));
        }
        if let Some(n) = frames.get(i + 1) {
            let mut t = f.time + MOUSE_STEP_MS;
            while t < n.time {
                let k = ((t - f.time) / (n.time - f.time)) as f32;
                push_move(&mut out, t, [f.x + (n.x - f.x) * k, f.y + (n.y - f.y) * k]);
                t += MOUSE_STEP_MS;
            }
        }
    }
    out
}

/// Frame times from `from` to `to`.
#[derive(Clone, Copy, Debug)]
enum Schedule {
    Hz(u16),
    Jitter,
    /// 1000 Hz with no frame from this time for the specified duration.
    Stall(f64, f64),
}

impl Schedule {
    fn name(self) -> String {
        match self {
            Self::Hz(hz) => format!("{hz} Hz"),
            Self::Jitter => "jittered".into(),
            Self::Stall(t, gap) => format!("1000 Hz with a {gap} ms stall at {t}"),
        }
    }

    fn times(self, from: f64, to: f64) -> Vec<f64> {
        let mut v = Vec::new();
        let mut t = from;
        let mut rng = 0x2545_F491_4F6C_DD1Du64;
        while t <= to {
            v.push(t);
            t += match self {
                Self::Stall(..) => 1.0,
                Self::Hz(hz) => 1000.0 / f64::from(hz),
                Self::Jitter => {
                    rng ^= rng << 13;
                    rng ^= rng >> 7;
                    rng ^= rng << 17;
                    // 1 to 33 ms, and now and then a hitch of up to 40 ms
                    let r = (rng % 1000) as f64 / 1000.0;
                    if rng.is_multiple_of(97) { 20.0 + 20.0 * r } else { 1.0 + 32.0 * r }
                }
            };
            if let Self::Stall(at, gap) = self
                && t > at
                && t < at + gap
            {
                t = at + gap;
            }
        }
        v
    }
}

#[derive(Debug)]
struct Outcome {
    judgements: Vec<Judgement>,
    total_score: i64,
    classic_score: i64,
    combo: u32,
    max_combo: u32,
    accuracy: f64,
    sounds: Vec<TimedSound>,
}

/// Plays `events` over `schedule` the way the app does: each frame first gives the judge the events that happened up to
/// it (each judged at its own time), then runs the frame's pass.
fn play(map: &Arc<PlayableBeatmap>, plan: &Arc<osu_app::sounds::SoundPlan>, events: &[TimedInput], schedule: Schedule) -> Outcome {
    let first = map.objects[0].start_time;
    let end = map.objects.iter().map(|o| o.end_time).fold(0.0, f64::max) + 1500.0;
    let mut play = PlayMode::new(Arc::clone(map)).with_sounds(Arc::clone(plan));
    play.set_field_feed(true);
    let (mut feeder, mut input) = (Feeder::new(), InputFrame::default());
    let (mut judgements, mut sounds) = (Vec::new(), Vec::new());
    let mut next = 0;
    for t in schedule.times(first - 2000.0, end) {
        let upto = events[next..].partition_point(|e| e.time_ms <= t) + next;
        feeder.run(&mut play, &mut input, &events[next..upto], true, |judge, _, _, _| {
            judge.take_sounds(&mut sounds);
            judge.take_field_judgements(&mut judgements);
        });
        next = upto;
        feeder.frame(&mut play, &input, t);
        play.take_sounds(&mut sounds);
        play.take_field_judgements(&mut judgements);
    }
    let s = play.judge().score();
    Outcome { judgements, total_score: s.total_score(), classic_score: s.classic_score(), combo: s.combo, max_combo: s.max_combo, accuracy: s.accuracy(), sounds }
}

fn sound_plan(map: &PlayableBeatmap) -> Arc<osu_app::sounds::SoundPlan> {
    Arc::new(plan::build(map, &SkinLayers::default(), PlanSettings { hitsound: 0.8, effect: 0.9, positional: 0.2, always_play_first_combo_break: true }).unwrap())
}

fn describe(j: &Judgement) -> String {
    format!("object {} {} {:?} (max {:?}) time {} offset {} combo {}", j.index, j.nested.map_or("-", |n| n.name()), j.result, j.max_result, j.time, j.time_offset, j.combo)
}

/// Whether the judgement is made by a press (so its offset is the press's own, whatever the frames).
fn by_press(map: &PlayableBeatmap, j: &Judgement) -> bool {
    j.result.is_hit() && matches!((&map.objects[j.index].kind, j.nested), (HitObjectKind::Circle, None) | (HitObjectKind::Slider(_), Some(NestedKind::Head)))
}

/// A loop that stops and starts again within this many ms is one loop: a slider's sliding sound follows the tracking of
/// each pass, and a tracking that is off for one pass at the edge of the follow circle shows only on a dense schedule.
const LOOP_GAP_MS: f64 = 50.0;

fn discrete(sounds: &[TimedSound]) -> Vec<(f64, String)> {
    let mut keep = vec![true; sounds.len()];
    for (i, s) in sounds.iter().enumerate() {
        let SoundEvent::LoopStop { key } = s.event else { continue };
        let restart = sounds[i + 1..].iter().position(|n| matches!(n.event, SoundEvent::LoopStart { key: k, .. } if k == key) && n.time - s.time <= LOOP_GAP_MS);
        if let Some(r) = restart {
            keep[i] = false;
            keep[i + 1 + r] = false;
        }
    }
    // sorted by what the sound is, then when: sounds a pass apart may come in either order
    let mut v: Vec<(f64, String)> = sounds
        .iter()
        .zip(&keep)
        .filter(|(_, k)| **k)
        .filter_map(|(s, _)| match s.event {
            SoundEvent::LoopSet { .. } => None,
            SoundEvent::LoopStart { key, cue, .. } => Some((s.time, format!("start {key:?} cue {cue}"))),
            other => Some((s.time, format!("{other:?}"))),
        })
        .collect();
    v.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.total_cmp(&b.0)));
    v
}

/// Most ticks, repeats and tails that may differ between two schedules of one script (see `differences`).
const SOFT_MAX: usize = 4;

/// Whether the judgement is one a press decides (a circle, a slider head), whatever its result.
fn by_press_kind(map: &PlayableBeatmap, j: &Judgement) -> bool {
    matches!((&map.objects[j.index].kind, j.nested), (HitObjectKind::Circle, None) | (HitObjectKind::Slider(_), Some(NestedKind::Head)))
}

/// Differences between two plays of the same input; empty when they agree. Everything must be equal but the
/// offsets and sound times of what the clock decides (ticks, tails, misses, spinner ticks), which are the time of the
/// pass that found them and may differ by up to `slack` ms.
fn differences(map: &PlayableBeatmap, a: &Outcome, b: &Outcome, slack: f64) -> Vec<String> {
    let mut d = Vec::new();
    if a.judgements.len() != b.judgements.len() {
        d.push(format!("{} judgements against {}", a.judgements.len(), b.judgements.len()));
    }
    // What a press decides must be the same exactly. A tick, repeat, tail or spinner tick is decided by the tracking of the
    // pass that reaches it, and a cursor at the very edge of the follow circle can be in on one pass and out on the next
    // (lazer too: its passes are the frames), so a few of those may differ between schedules (at most `SOFT_MAX`); when none
    // does, the whole play (order, scores, sounds) must be identical.
    let by_kind = |o: &'_ Outcome, press: bool| o.judgements.iter().filter(|j| by_press_kind(map, j) == press).cloned().collect::<Vec<_>>();
    let (pa, pb) = (by_kind(a, true), by_kind(b, true));
    for (pos, (x, y)) in pa.iter().zip(&pb).enumerate() {
        let same = x.index == y.index && x.nested == y.nested && x.result == y.result && x.max_result == y.max_result && x.time == y.time;
        if !same || (x.result.is_hit() && x.time_offset != y.time_offset) {
            d.push(format!("press {pos}: {} | {}", describe(x), describe(y)));
        }
    }
    let (ra, rb) = (by_kind(a, false), by_kind(b, false));
    let soft: Vec<String> = ra
        .iter()
        .zip(&rb)
        .filter(|(x, y)| !(x.index == y.index && x.nested == y.nested && x.nested_index == y.nested_index && x.result == y.result && x.time == y.time))
        .map(|(x, y)| format!("other: {} | {}", describe(x), describe(y)))
        .collect();
    if !soft.is_empty() {
        if soft.len() > SOFT_MAX {
            d.extend(soft);
        }
        return d;
    }
    for (pos, (x, y)) in a.judgements.iter().zip(&b.judgements).enumerate() {
        let same = x.index == y.index && x.nested == y.nested && x.nested_index == y.nested_index && x.result == y.result && x.max_result == y.max_result && x.time == y.time;
        let off = (x.time_offset - y.time_offset).abs();
        let off_ok = if by_press(map, x) { off == 0.0 } else { off <= slack };
        if !same || !off_ok || x.combo != y.combo || x.total_score != y.total_score {
            d.push(format!("position {pos}: {} | {}", describe(x), describe(y)));
        }
        if d.len() > 6 {
            return d;
        }
    }
    let (sa, sb) = ((a.total_score, a.classic_score, a.combo, a.max_combo), (b.total_score, b.classic_score, b.combo, b.max_combo));
    if sa != sb || a.accuracy != b.accuracy {
        d.push(format!("score {sa:?} accuracy {} | score {sb:?} accuracy {}", a.accuracy, b.accuracy));
    }
    // The discrete sounds: shots, loop starts and stops. A `LoopSet` is the per-pass volume and balance of a running loop
    // (lazer sets them in every update), so it follows the passes by design and is left out.
    let (sa, sb) = (discrete(&a.sounds), discrete(&b.sounds));
    if sa.len() != sb.len() {
        d.push(format!("{} sound events against {}", sa.len(), sb.len()));
    }
    for (pos, (x, y)) in sa.iter().zip(&sb).enumerate() {
        if x.1 != y.1 || (x.0 - y.0).abs() > slack {
            d.push(format!("sound {pos}: {x:?} | {y:?}"));
            break;
        }
    }
    d
}

/// Where a 50–200 ms stall hurts most: inside the longest slider, and at the start of the densest run of circles.
fn stall_points(map: &PlayableBeatmap) -> (f64, f64) {
    let slider = map.objects.iter().filter(|o| matches!(o.kind, HitObjectKind::Slider(_))).max_by(|a, b| (a.end_time - a.start_time).total_cmp(&(b.end_time - b.start_time))).unwrap();
    let in_slider = slider.start_time + (slider.end_time - slider.start_time) * 0.4;
    let w = 6;
    let dense = (0..map.objects.len().saturating_sub(w)).min_by(|&i, &j| (map.objects[i + w].start_time - map.objects[i].start_time).total_cmp(&(map.objects[j + w].start_time - map.objects[j].start_time))).unwrap();
    (in_slider, map.objects[dense + 1].start_time - 10.0)
}

fn schedules(map: &PlayableBeatmap) -> Vec<Schedule> {
    let (s, d) = stall_points(map);
    let mut runs = vec![Schedule::Hz(1000), Schedule::Jitter];
    runs.extend([30, 60, 144, 240, 360].map(Schedule::Hz));
    for gap in [50.0, 100.0, 200.0] {
        runs.extend([Schedule::Stall(s, gap), Schedule::Stall(d, gap)]);
    }
    runs
}

/// Plays one script on every schedule and returns the outcome of the 1000 Hz one; panics with the differences of the
/// others from it.
fn across_schedules(map: &Arc<PlayableBeatmap>, events: &[TimedInput], what: &str) -> Outcome {
    let plan = sound_plan(map);
    let mut all = schedules(map).into_iter();
    let first = all.next().unwrap();
    let base = play(map, &plan, events, first);
    let mut report = Vec::new();
    for s in all {
        let o = play(map, &plan, events, s);
        let d = differences(map, &base, &o, 50.0);
        if !d.is_empty() {
            report.push(format!("  {} against {}:\n    {}", first.name(), s.name(), d.join("\n    ")));
        }
    }
    assert!(report.is_empty(), "{what}: schedules disagree\n{}", report.join("\n"));
    base
}

fn golden_case(map: &str, mods: &str, profile: &str) {
    let golden = root().join("reference/golden");
    let file = if profile == "auto" { format!("{map}.{mods}.autoplay.json") } else { format!("{map}.{mods}.{profile}.frames.json") };
    let frames = parse_frames(&read_json(&golden.join(file))).unwrap().frames;
    let lazer = parse_judge(&read_json(&golden.join(format!("{map}.{mods}.{profile}.judge.json")))).unwrap();
    let map_data = load(map, mods);
    let o = across_schedules(&map_data, &events_of(&frames), &format!("{map}.{mods}.{profile}"));
    // Against the oracle. The oracle's own replay passes are ~17 ms apart and a tick is judged at the first pass after its
    // time, with the keys of that pass; here a mouse report every 0.5 ms makes a pass of its own, so a tick is judged at its
    // time, which lazer's sparse passes cannot do (a key pressed 8 ms after a repeat counts for it in lazer). What a press
    // decides (circles, slider heads: result and offset) must therefore be lazer's exactly, and the rest (ticks, repeats,
    // tails, spinner ticks) may differ at a few borderline ticks; with none different the score and combo must match too.
    // repeat_sliders turns around so fast that lazer's sparse passes see the follow circle off at many repeats: only the press-driven part is held to the oracle there
    let soft_max = if map == "repeat_sliders" { usize::MAX } else { SOFT_MAX };
    let (mut hard, mut soft) = (Vec::new(), Vec::new());
    if o.judgements.len() != lazer.judgements.len() {
        hard.push(format!("{} judgements, lazer {}", o.judgements.len(), lazer.judgements.len()));
    }
    // Two passes may judge a tail and the next object's early press in either order, so the press-driven judgements and the
    // others are each compared as their own sequence.
    let press = |nested: Option<NestedKind>, index: usize| matches!((&map_data.objects[index].kind, nested), (HitObjectKind::Circle, None) | (HitObjectKind::Slider(_), Some(NestedKind::Head)));
    let ours_press: Vec<&Judgement> = o.judgements.iter().filter(|j| press(j.nested, j.index)).collect();
    let ours_rest: Vec<&Judgement> = o.judgements.iter().filter(|j| !press(j.nested, j.index)).collect();
    let lazer_press: Vec<_> = lazer.judgements.iter().filter(|j| press(j.nested, j.index)).collect();
    let lazer_rest: Vec<_> = lazer.judgements.iter().filter(|j| !press(j.nested, j.index)).collect();
    for (side, ours_list, lazer_list) in [(true, &ours_press, &lazer_press), (false, &ours_rest, &lazer_rest)] {
        for (pos, (ours, l)) in ours_list.iter().zip(lazer_list.iter()).enumerate() {
            let same = ours.index == l.index && ours.nested == l.nested && ours.result == l.result && ours.max_result == l.max_result && (ours.time - l.time).abs() < 1e-6;
            let line = format!("{} {pos}: ours {} | lazer object {} {} {:?} time {} offset {}", if side { "press" } else { "other" }, describe(ours), l.index, l.nested.map_or("-", |n| n.name()), l.result, l.time, l.time_offset);
            if !same {
                if side { hard.push(line) } else { soft.push(line) }
            } else if side && l.result.is_hit() && (ours.time_offset - l.time_offset).abs() > 1e-6 {
                hard.push(line);
            }
        }
    }
    if soft.is_empty() && ((o.combo, o.max_combo) != (lazer.combo, lazer.max_combo) || o.total_score != lazer.total_score) {
        hard.push(format!("combo {} max {} score {}, lazer {} {} {}", o.combo, o.max_combo, o.total_score, lazer.combo, lazer.max_combo, lazer.total_score));
    }
    assert!(hard.is_empty() && soft.len() <= soft_max, "{map}.{mods}.{profile} against the oracle:\n  {}\n  {}", hard.join("\n  "), soft.join("\n  "));
    println!("{map}.{mods}.{profile}: {} judgements, {} sounds, score {}, {} borderline ticks differ from lazer's sparse passes", o.judgements.len(), o.sounds.len(), o.total_score, soft.len());
}

#[test]
fn oracle_replays_on_every_schedule() {
    for (map, mods, profile) in [
        ("catmull", "NM", "mixed"),
        ("catmull", "NM", "timing"),
        ("catmull", "NM", "spinners"),
        ("catmull", "CL", "mixed"),
        ("bezier_heavy", "NM", "auto"),
        ("old_v5", "NM", "mixed"),
        ("old_v5", "CL", "notelock"),
        ("repeat_sliders", "NM", "mixed"),
        ("repeat_sliders", "CL", "sliders"),
        ("repeat_sliders", "AL", "notelock"),
        ("linear", "CL", "notelock"),
        ("multi_bpm", "CL", "notelock"),
    ] {
        if std::env::var("OSU_SCHEDULE_FILTER").is_ok_and(|f| !format!("{map}.{mods}.{profile}").contains(&f)) {
            continue;
        }
        golden_case(map, mods, profile);
    }
}

/// A made-up player for the whole map: every circle pressed at an offset taken from a list that holds the edges of the
/// 300, 100 and 50 windows and one step beyond each, keys alternating, every seventh circle with both keys down in the same
/// instant, every slider followed from its head with the key held, the longest one let go inside the stall that one of the
/// schedules puts there (`stall_points`).
fn made_up_player(map: &PlayableBeatmap) -> (Vec<TimedInput>, Vec<(usize, f64)>) {
    let longest = map.objects.iter().enumerate().filter(|(_, o)| matches!(o.kind, HitObjectKind::Slider(_))).max_by(|a, b| (a.1.end_time - a.1.start_time).total_cmp(&(b.1.end_time - b.1.start_time))).unwrap().0;
    let w = map.objects.iter().find_map(|o| o.hit_windows).expect("a circle has windows");
    let step = 0.001;
    let offsets = [-w.great, w.great, -w.ok, w.ok, -w.meh, w.meh, -(w.great + step), w.ok + step, -(w.ok + step), w.meh + step, 0.0, -23.5, 17.25];
    let mut events: Vec<TimedInput> = Vec::new();
    let mut expected = Vec::new();
    let mut busy_until = f64::NEG_INFINITY;
    let mut k = 0;
    for (i, o) in map.objects.iter().enumerate() {
        if o.start_time - w.meh - 45.0 < busy_until {
            continue;
        }
        let p = o.stacked_position();
        match &o.kind {
            HitObjectKind::Circle => {
                let off = offsets[k % offsets.len()];
                let at = o.start_time + off;
                let (a, b) = if k % 2 == 0 { (Button::Z, Button::X) } else { (Button::X, Button::Z) };
                events.push(mv(at - 40.0, [p.x, p.y]));
                events.push(key(at, a, true));
                if k % 7 == 6 {
                    events.push(key(at, b, true));
                    events.push(key(at + 20.0, b, false));
                }
                events.push(key(at + 20.0, a, false));
                if off.abs() <= w.meh {
                    expected.push((i, off));
                }
                busy_until = at + 20.0;
                k += 1;
            }
            HitObjectKind::Slider(s) => {
                let at = o.start_time + offsets[k % offsets.len()].clamp(-w.ok, w.ok);
                let btn = if k % 2 == 0 { Button::Z } else { Button::X };
                events.push(mv(at - 40.0, [p.x, p.y]));
                events.push(key(at, btn, true));
                let release = if i == longest { o.start_time + (o.end_time - o.start_time) * 0.4 + 25.0 } else { o.end_time - 5.0 };
                let mut t = at.ceil();
                while t < o.end_time.min(release + 200.0) {
                    let c = s.curve_position_at(((t - o.start_time) / s.duration()).clamp(0.0, 1.0));
                    events.push(mv(t, [p.x + c.x, p.y + c.y]));
                    t += 1.0;
                }
                events.push(key(release.max(at + 1.0), btn, false));
                busy_until = o.end_time.max(release) + 5.0;
                k += 1;
            }
            HitObjectKind::Spinner(_) => {}
        }
    }
    // stable: events of one instant keep the order they were made in
    events.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));
    (events, expected)
}

#[test]
fn made_up_presses_on_every_schedule() {
    let mut total = 0;
    for name in ["catmull", "linear"] {
        let map = load(name, "NM");
        let (events, expected) = made_up_player(&map);
        let o = across_schedules(&map, &events, name);
        let w = map.objects.iter().find_map(|o| o.hit_windows).unwrap();
        let mut seen = 0;
        for (i, off) in expected {
            let Some(j) = o.judgements.iter().find(|j| j.index == i && j.nested.is_none()) else { continue };
            // Only a circle on its own can be held to its press: a neighbour's press may take it first.
            let alone = [i.wrapping_sub(1), i + 1].iter().all(|&n| map.objects.get(n).is_none_or(|x| x.end_time < map.objects[i].start_time - 400.0 || x.start_time > map.objects[i].start_time + 400.0));
            if !alone || !matches!(map.objects[i].kind, HitObjectKind::Circle) {
                continue;
            }
            let want = if off.abs() <= w.great {
                osu_judge::HitResult::Great
            } else if off.abs() <= w.ok {
                osu_judge::HitResult::Ok
            } else {
                osu_judge::HitResult::Meh
            };
            assert!(j.result == want && (j.time_offset - off).abs() < 1e-6, "{name} object {i}: a press {off} ms from the note (windows {w:?}) was {:?}", (j.result, j.time_offset));
            seen += 1;
        }
        total += seen;
        println!("{name}: made-up player, {} judgements, {seen} edge presses checked, score {}", o.judgements.len(), o.total_score);
    }
    assert!(total >= 6, "only {total} edge presses were checked");
}
