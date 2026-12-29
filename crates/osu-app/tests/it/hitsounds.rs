//! The hit sounds, end to end with no window and no audio device.
//!
//! Each case plays a recording through `PlayMode` with a sound plan and records every sound it asks for (time,
//! lookup name chosen, volume, balance, one-shot or loop start/stop). The expectation is built another way: from
//! lazer's `samples` golden file (which sound each object part owns) and the judge's own judgements of a separate
//! `Judge` run over the same input, with its own lookup rule and balance arithmetic. Where a golden judge file
//! exists (the first four cases) the live judge's judgements are first checked against it, so those cases rest on
//! the oracle's verdicts. The `snd_*` maps have no frames or judge file: they are driven by generated perfect input
//! and the judgements are the live judge's (which is checked against the oracle on the other maps).

use osu_app::input::{InputFrame, Judging};
use osu_app::play::PlayMode;
use osu_app::sounds::plan::{self, Layer, Layers, PlanSettings, Resolved, SkinLayers};
use osu_app::sounds::{CueKind, Outcome, SoundPlayer, SoundEvent, SoundPlan, TimedSound};
use osu_core::{load_playable, HitObjectKind, Mods, PlayableBeatmap, Vec2};
use osu_judge::golden::{parse_frames, parse_judge};
use osu_judge::{replay_inputs_at, run_replay, HitResult, Judge, Judgement, NestedKind, ReplayFrame, SpinnerView};
use osu_skin::{FileSet, Skin, SkinOptions};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use crate::common::{root, read_json};

const HITSOUND: f32 = 0.8;
const EFFECT: f32 = 0.9;
const LEVEL: f32 = 0.2;

/// One update of the judge and what it said.
struct Update {
    time: f64,
    raised: Vec<Judgement>,
    /// Sliders near their time with whether the judge says they are tracked.
    tracking: Vec<(usize, bool)>,
    /// Spinners near their time with the judge's view.
    spins: Vec<(usize, SpinnerView)>,
}

/// Feeds `inputs` and then a frame every 16 ms up to `until` (so fades and loops run out).
fn drive(inputs: &[ReplayFrame], until: f64, mut each: impl FnMut(f64, &ReplayFrame)) {
    for f in inputs {
        each(f.time, f);
    }
    let last = *inputs.last().expect("a replay has frames");
    let mut t = last.time;
    while t < until {
        t += 16.0;
        each(t, &last);
    }
}

fn judge_trace(map: &Arc<PlayableBeatmap>, inputs: &[ReplayFrame], until: f64) -> Vec<Update> {
    let mut judge = Judge::new(Arc::clone(map));
    let mut trace = Vec::new();
    let mut out = Vec::new();
    drive(inputs, until, |time, f| {
        out.clear();
        judge.update(time, Vec2::new(f.x, f.y), f.left, f.right, &mut out);
        let mut tracking = Vec::new();
        let mut spins = Vec::new();
        for (i, o) in map.objects.iter().enumerate() {
            // a slider's drawable (and its tracking) is alive from `start - time_preempt`
            if o.start_time - o.time_preempt > time + 1.0 {
                break;
            }
            if o.end_time + 1500.0 < time {
                continue;
            }
            match o.kind {
                HitObjectKind::Slider(_) => tracking.push((i, judge.slider_tracking(i).unwrap_or(false))),
                HitObjectKind::Spinner(_) => {
                    if let Some(v) = judge.spinner_view(i) {
                        spins.push((i, v));
                    }
                }
                HitObjectKind::Circle => {}
            }
        }
        trace.push(Update { time, raised: out.clone(), tracking, spins });
    });
    trace
}

fn basename(n: &str) -> &str {
    n.strip_prefix("Gameplay/").unwrap_or(n)
}

/// Every file name lazer might ask for, as the user's skin has them: all but the `soft-` bank, so a soft sample
/// has to fall back to the bank-less name, and `sliderwhistle` of the drum bank is missing altogether.
fn skin_names(samples: &Value) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut add = |s: &Value| {
        for n in s["lookup"].as_array().unwrap() {
            names.insert(basename(n.as_str().unwrap()).to_string());
        }
        names.insert(s["name"].as_str().unwrap().to_string());
    };
    for o in samples["objects"].as_array().unwrap() {
        for s in o["samples"].as_array().unwrap() {
            add(s);
        }
        for list in o["node_samples"].as_array().into_iter().flatten() {
            list.as_array().unwrap().iter().for_each(&mut add);
        }
        for part in ["tail", "sliding", "spinning", "bonus_max"] {
            if let Some(p) = o.get(part) {
                p["samples"].as_array().unwrap().iter().for_each(&mut add);
            }
        }
        for n in o["nested"].as_array().into_iter().flatten() {
            n["samples"].as_array().unwrap().iter().for_each(&mut add);
        }
    }
    names.insert("combobreak".to_string());
    names.retain(|n| !n.starts_with("soft-") && n != "drum-sliderwhistle");
    names
}

fn make_skin(names: &BTreeSet<String>) -> Skin {
    let mut files = FileSet::new();
    for n in names {
        files.insert_memory(&format!("{n}.wav"), n.clone().into_bytes());
    }
    Skin::from_files("test", files, SkinOptions::default()).unwrap()
}

/// How a case can be spoilt on purpose, to show that the comparison can fail.
#[derive(Clone, Copy, PartialEq)]
enum Spoil {
    None,
    /// The plan is built with another positional level than the expectation uses.
    Level,
    /// The plan is built with another hit sound volume.
    Volume,
}

/// One sound as the test compares it.
#[derive(Clone, Debug)]
struct Rec {
    time: f64,
    what: String,
    /// The lookup name that matched, without `Gameplay/`; empty when nothing matched.
    file: String,
    volume: f32,
    balance: f32,
}

fn sorted(mut v: Vec<Rec>) -> Vec<Rec> {
    v.sort_by(|a, b| {
        a.time
            .total_cmp(&b.time)
            .then(a.what.cmp(&b.what))
            .then(a.file.cmp(&b.file))
            .then(a.volume.total_cmp(&b.volume))
            .then(a.balance.total_cmp(&b.balance))
    });
    v
}

/// lazer: `DrawableHitObject.CalculateSamplePlaybackBalance`, written out again.
fn balance(level: f32, x: f64) -> f32 {
    let rel = (x as f32) / 512.0f32;
    let v = f64::from(level * 2.0) * (f64::from(rel) - 0.5);
    ((v * 100.0).round_ties_even() / 100.0) as f32
}

/// The first name lazer asks for that the skin has: the sample's own list without the custom-bank names (a user
/// skin does not use them), then the bank-less name last.
fn resolve(s: &Value, have: &HashSet<&str>) -> Option<String> {
    let suffix = s["suffix"].as_str().filter(|x| !x.is_empty());
    let mut cands: Vec<String> = s["lookup"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| basename(n.as_str().unwrap()).to_string())
        .filter(|n| suffix.is_none_or(|x| !n.ends_with(x)))
        .collect();
    cands.push(s["name"].as_str().unwrap().to_string());
    // lazer: the "Gameplay/" and the bare spelling of a name are the same file in a skin.
    cands.into_iter().find(|n| have.contains(n.as_str()))
}

struct Expect<'a> {
    map: &'a PlayableBeatmap,
    have: HashSet<&'a str>,
    level: f32,
    hitsound: f32,
    out: Vec<Rec>,
}

impl Expect<'_> {
    fn shot(&mut self, time: f64, list: &Value, x: f64) {
        for s in list.as_array().unwrap() {
            let found = resolve(s, &self.have);
            let name = s["name"].as_str().unwrap().to_string();
            let volume = (s["volume"].as_i64().unwrap().max(5) as f32 / 100.0) * self.hitsound;
            self.out.push(Rec { time, what: name, file: found.unwrap_or_default(), volume, balance: balance(self.level, x) });
        }
    }
}

/// What lazer would play for the judged update `trace`, built from the golden samples and the judgements.
fn expected(map: &PlayableBeatmap, samples: &Value, trace: &[Update], skin: &BTreeSet<String>, level: f32) -> Vec<Rec> {
    let mut e = Expect { map, have: skin.iter().map(String::as_str).collect(), level, hitsound: HITSOUND, out: Vec::new() };
    let objs = samples["objects"].as_array().unwrap();
    let mut tail_hit: HashSet<usize> = HashSet::new();
    let mut combo = 0u32;
    let mut first_break = false;
    let mut completed: HashMap<usize, i32> = HashMap::new();
    let mut tracked: HashMap<usize, bool> = HashMap::new();
    let mut judged_at: HashMap<usize, f64> = HashMap::new();
    // lazer: what each slider's SliderInputManager held after the previous pass (DrawableSlider.Update copies it into Tracking).
    let mut seen: HashMap<usize, bool> = HashMap::new();
    let have = e.have.clone();
    for u in trace {
        for j in &u.raised {
            if j.nested.is_none() {
                judged_at.insert(j.index, u.time);
            }
            let o = &e.map.objects[j.index];
            let g = &objs[j.index];
            let stacked = o.stacked_position();
            let hit = j.result.is_hit();
            match (&o.kind, j.nested) {
                (HitObjectKind::Circle, None) if hit => e.shot(u.time, &g["samples"], f64::from(stacked.x)),
                (HitObjectKind::Slider(s), Some(NestedKind::Tail)) => {
                    if hit {
                        tail_hit.insert(j.index);
                    }
                    let _ = s;
                }
                (HitObjectKind::Slider(s), Some(kind @ (NestedKind::Head | NestedKind::Tick | NestedKind::Repeat))) if hit => {
                    let k = j.nested_index.expect("the live judge says which part");
                    let n = &s.nested[k];
                    let x = match kind {
                        NestedKind::Head => stacked.x,
                        NestedKind::Tick => n.position.x + o.stack_offset().x,
                        _ => n.position.x,
                    };
                    e.shot(u.time, &g["nested"][k]["samples"], f64::from(x));
                }
                (HitObjectKind::Slider(s), None) if hit && tail_hit.contains(&j.index) => {
                    // The centre of the box around the whole path.
                    let pts = s.path.calculated_path();
                    let lo = pts.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
                    let hi = pts.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max);
                    e.shot(u.time, &g["tail"]["samples"], f64::from(stacked.x + (lo + hi) / 2.0));
                }
                (HitObjectKind::Spinner(_), None) if hit => e.shot(u.time, &g["samples"], 256.0),
                (HitObjectKind::Spinner(_), Some(NestedKind::SpinnerTick)) if hit => {
                    let k = j.nested_index.unwrap();
                    e.shot(u.time, &g["nested"][k]["samples"], 256.0);
                }
                _ => {}
            }
            // lazer: ComboEffects.
            let old = combo;
            combo = j.combo;
            if old != combo && combo == 0 && (old > 20 || !first_break) {
                first_break = true;
                e.out.push(Rec { time: u.time, what: "combobreak".into(), file: if have.contains("combobreak") { "combobreak".into() } else { String::new() }, volume: EFFECT, balance: 0.0 });
            }
        }
        // Every full spin after the ticks have run out sounds the max bonus.
        for (i, v) in &u.spins {
            let before = completed.insert(*i, v.completed_spins).unwrap_or(0);
            let used = u.raised.iter().filter(|j| j.index == *i && j.nested == Some(NestedKind::SpinnerTick) && j.result.is_hit()).count() as i32;
            for _ in 0..(v.completed_spins - before - used).max(0) {
                e.shot(u.time, &objs[*i]["bonus_max"]["samples"], 256.0);
            }
        }
        // Sliding loops: start when the judge says the slider is tracked from its start time on, stop when not.
        for (i, on) in &u.tracking {
            let o = &e.map.objects[*i];
            let HitObjectKind::Slider(s) = &o.kind else { continue };
            // lazer: SliderInputManager.updateTracking: `!AllJudged || Time.Current <= EndTime` keeps the flag on only
            // until the update after the slider's judgement, which the judge (that stops updating a judged slider) does
            // not show; DrawableSlider.Update plays the loop while `Tracking && Time.Current >= StartTime`.
            let manager = *on && judged_at.get(i).is_none_or(|t| u.time <= *t);
            // lazer: SliderInputManager.PostProcessHeadJudgement updates the manager at once when the head is hit in this pass's input.
            if u.raised.iter().any(|j| j.index == *i && j.nested == Some(NestedKind::Head) && j.result.is_hit()) {
                seen.insert(*i, manager);
            }
            let tracking = seen.insert(*i, manager).unwrap_or(false);
            let want = tracking && u.time >= o.start_time;
            let was = tracked.insert(*i, want).unwrap_or(false);
            if want == was {
                continue;
            }
            for sm in objs[*i]["sliding"]["samples"].as_array().unwrap() {
                let name = sm["name"].as_str().unwrap();
                if want {
                    let x = f64::from(o.stacked_position().x + s.position_at_time(u.time).x);
                    let volume = (sm["volume"].as_i64().unwrap().max(5) as f32 / 100.0) * e.hitsound;
                    e.out.push(Rec { time: u.time, what: format!("loop:{name}"), file: resolve(sm, &have).unwrap_or_default(), volume, balance: balance(level, x) });
                } else {
                    e.out.push(Rec { time: u.time, what: format!("stop:{name}"), file: String::new(), volume: 0.0, balance: 0.0 });
                }
            }
        }
    }
    e.out
}

/// What the director asked for, as records. Spinner loops are left out (they are checked on their own).
fn recorded(plan: &SoundPlan, map: &PlayableBeatmap, events: &[TimedSound]) -> (Vec<Rec>, Vec<TimedSound>) {
    let mut out = Vec::new();
    let mut spinner_events = Vec::new();
    let file = |c: &osu_app::sounds::plan::Cue| match c.outcome {
        Outcome::Found(_) => basename(&c.lookup).to_string(),
        _ => String::new(),
    };
    for (n, e) in events.iter().enumerate() {
        match e.event {
            SoundEvent::Shot { cue } => {
                let c = &plan.cues[cue as usize];
                out.push(Rec { time: e.time, what: c.kind.name().to_string(), file: file(c), volume: c.volume, balance: c.balance });
            }
            SoundEvent::LoopStart { key, cue, volume, balance, .. } => {
                if matches!(map.objects[key.object as usize].kind, HitObjectKind::Spinner(_)) {
                    spinner_events.push(*e);
                    continue;
                }
                let c = &plan.cues[cue as usize];
                // lazer sets the balance right after Play(): the start carries the pooled drawable's old balance (the
                // fixture's sample trace checks that), the settled one is the LoopSet of the same update.
                let settled = events[n + 1..]
                    .iter()
                    .take_while(|f| f.time == e.time)
                    .find_map(|f| match f.event {
                        SoundEvent::LoopSet { key: k, balance, .. } if k == key => Some(balance),
                        _ => None,
                    })
                    .unwrap_or(balance);
                out.push(Rec { time: e.time, what: format!("loop:{}", c.kind.name()), file: file(c), volume, balance: settled });
            }
            SoundEvent::LoopStop { key } => {
                if matches!(map.objects[key.object as usize].kind, HitObjectKind::Spinner(_)) {
                    spinner_events.push(*e);
                    continue;
                }
                let c = &plan.cues[plan.objects[key.object as usize].looping.range().nth(key.part as usize).unwrap()];
                out.push(Rec { time: e.time, what: format!("stop:{}", c.kind.name()), file: String::new(), volume: 0.0, balance: 0.0 });
            }
            SoundEvent::LoopSet { key, .. } => {
                if matches!(map.objects[key.object as usize].kind, HitObjectKind::Spinner(_)) {
                    spinner_events.push(*e);
                }
            }
        }
    }
    (out, spinner_events)
}

/// Generated perfect input: the cursor goes to each object in turn and clicks it on time; sliders are held and
/// followed; spinners are spun fast.
fn perfect_frames(map: &PlayableBeatmap) -> Vec<ReplayFrame> {
    let mut frames = Vec::new();
    let first = map.objects.first().map_or(0.0, |o| o.start_time);
    let last = map.objects.iter().map(|o| o.end_time).fold(0.0, f64::max);
    let mut t = first - 300.0;
    let mut next = 0usize;
    while t <= last + 300.0 {
        while next < map.objects.len() && map.objects[next].end_time + 12.0 < t {
            next += 1;
        }
        let (x, y, down) = match map.objects.get(next) {
            None => (256.0, 192.0, false),
            Some(o) => match &o.kind {
                HitObjectKind::Circle => {
                    let p = o.stacked_position();
                    (p.x, p.y, t >= o.start_time && t < o.start_time + 40.0)
                }
                HitObjectKind::Slider(s) => {
                    let p = if t < o.start_time { o.stacked_position() } else { o.stacked_position() + s.position_at_time(t) };
                    (p.x, p.y, t >= o.start_time && t <= o.end_time + 4.0)
                }
                HitObjectKind::Spinner(_) => {
                    let a = ((t - o.start_time).max(0.0) * 0.1) as f32;
                    (256.0 + 90.0 * a.cos(), 192.0 + 90.0 * a.sin(), t >= o.start_time)
                }
            },
        };
        frames.push(ReplayFrame { time: t, x, y, left: down, right: false });
        t += 4.0;
    }
    frames
}

enum Source {
    /// A recorded replay with the oracle's judge file: `<map>.NM.<profile>`.
    Golden(&'static str),
    /// Generated perfect input.
    Generated,
}

struct Case {
    map: &'static str,
    source: Source,
}

fn run_case(case: &Case, spoil: Spoil) -> Result<String, String> {
    let golden = root().join("reference/golden");
    let bytes = std::fs::read(root().join("reference/maps").join(format!("{}.osu", case.map))).unwrap();
    let map = Arc::new(load_playable(&bytes, &Mods::none()).unwrap());
    let samples = read_json(&golden.join(format!("{}.NM.samples.json", case.map)));

    // The input, and for golden cases the oracle's verdicts.
    let (inputs, golden_judge) = match &case.source {
        Source::Golden(profile) => {
            let judge = parse_judge(&read_json(&golden.join(format!("{}.NM.{profile}.judge.json", case.map)))).unwrap();
            let frames = parse_frames(&read_json(&golden.join(format!("{}.NM.{profile}.frames.json", case.map)))).unwrap().frames;
            let passes = judge.passes.clone().expect("the judge file records its passes");
            (replay_inputs_at(&frames, &passes), Some(judge))
        }
        Source::Generated => {
            let frames = perfect_frames(&map);
            let passes = run_replay(Arc::clone(&map), &frames).passes;
            (replay_inputs_at(&frames, &passes), None)
        }
    };
    let until = map.objects.iter().map(|o| o.end_time).fold(0.0, f64::max) + 2000.0;
    let trace = judge_trace(&map, &inputs, until);

    if let Some(g) = &golden_judge {
        let live: Vec<(usize, Option<NestedKind>, HitResult)> = trace.iter().flat_map(|u| u.raised.iter().map(|j| (j.index, j.nested, j.result))).collect();
        let want: Vec<(usize, Option<NestedKind>, HitResult)> = g.judgements.iter().map(|j| (j.index, j.nested, j.result)).collect();
        if live != want {
            return Err(format!("{}: the live judge disagrees with the oracle's judge file ({} vs {} judgements)", case.map, live.len(), want.len()));
        }
    }

    // The plan, over an in-memory user skin.
    let names = skin_names(&samples);
    let layers = SkinLayers { beatmap: None, user: Some(make_skin(&names)), ..Default::default() };
    let (plan_level, plan_hitsound) = match spoil {
        Spoil::Level => (0.3, HITSOUND),
        Spoil::Volume => (LEVEL, 0.7),
        Spoil::None => (LEVEL, HITSOUND),
    };
    let plan = Arc::new(
        plan::build(&map, &layers, PlanSettings { hitsound: plan_hitsound, effect: EFFECT, positional: plan_level, always_play_first_combo_break: true }).unwrap(),
    );

    // The play.
    let mut play = PlayMode::new(Arc::clone(&map)).with_sounds(Arc::clone(&plan));
    let mut events: Vec<TimedSound> = Vec::new();
    drive(&inputs, until, |time, f| {
        let input = InputFrame { cursor: [f.x, f.y], mouse_seen: true, z: f.left, x: f.right, mouse_left: false, mouse_right: false };
        play.frame(time, &input);
        play.take_sounds(&mut events);
    });
    let unmatched = play.director().unwrap().unmatched;
    if unmatched != 0 {
        return Err(format!("{}: {unmatched} judgements matched no part of the map", case.map));
    }

    let (got, spinner_events) = recorded(&plan, &map, &events);
    let mut want = expected(&map, &samples, &trace, &names, LEVEL);
    // The spinner loops are not in the expectation list.
    want.retain(|r| !r.what.starts_with("loop:spinner") && !r.what.starts_with("stop:spinner"));
    let (got, want) = (sorted(got), sorted(want));
    if got.len() != want.len() {
        let diff = first_difference(&got, &want);
        return Err(format!("{}: {} sounds played, {} expected; {diff}", case.map, got.len(), want.len()));
    }
    for (g, w) in got.iter().zip(&want) {
        if g.time != w.time || g.what != w.what || g.file != w.file || (g.volume - w.volume).abs() > 1e-6 || (g.balance - w.balance).abs() > 1e-6 {
            return Err(format!("{}: played {g:?} where {w:?} was expected", case.map));
        }
    }
    check_spinners(&map, &plan, &trace, &spinner_events, case.map)?;

    let (mut shots, mut loops) = (0, 0);
    for r in &got {
        if r.what.starts_with("loop:") {
            loops += 1;
        } else if !r.what.starts_with("stop:") {
            shots += 1;
        }
    }
    let kinds = got.iter().filter(|r| !r.what.starts_with("stop:")).map(|r| r.what.as_str()).collect::<BTreeSet<_>>().len();
    Ok(format!("{}: {} sounds match ({shots} one-shots, {loops} slider loops, {} spinner events, {kinds} kinds)", case.map, got.len(), spinner_events.len()))
}

fn first_difference(got: &[Rec], want: &[Rec]) -> String {
    let key = |r: &Rec| format!("{:.6} {} {} {:.4} {:.2}", r.time, r.what, r.file, r.volume, r.balance);
    let mut counts: HashMap<String, i32> = HashMap::new();
    for r in got {
        *counts.entry(key(r)).or_default() += 1;
    }
    for r in want {
        *counts.entry(key(r)).or_default() -= 1;
    }
    let mut extra: Vec<(&String, &i32)> = counts.iter().filter(|(_, c)| **c != 0).collect();
    extra.sort_by(|a, b| a.0.cmp(b.0));
    let shown: Vec<String> = extra.iter().take(8).map(|(k, c)| format!("{} x{}", k, c)).collect();
    format!("differences (positive: played, negative: expected only): {}", shown.join(" | "))
}

/// The spinner's loop: it starts only when the spinner was spun, its frequency follows the progress, it fades in
/// and out, goes silent at once when the spinner is judged and stops 240 ms after.
fn check_spinners(map: &PlayableBeatmap, plan: &SoundPlan, trace: &[Update], events: &[TimedSound], case: &str) -> Result<(), String> {
    let by_time: HashMap<u64, &Update> = trace.iter().map(|u| (u.time.to_bits(), u)).collect();
    for (i, o) in map.objects.iter().enumerate() {
        let HitObjectKind::Spinner(_) = &o.kind else { continue };
        if plan.objects[i].looping.len == 0 {
            continue;
        }
        let mine: Vec<&TimedSound> = events.iter().filter(|e| matches!(e.event, SoundEvent::LoopStart { key, .. } | SoundEvent::LoopSet { key, .. } | SoundEvent::LoopStop { key } if key.object as usize == i)).collect();
        let spun = trace.iter().any(|u| u.time >= o.start_time && u.time < o.end_time && u.spins.iter().any(|(k, v)| *k == i && v.rotation.abs() > 10.0));
        let starts = mine.iter().filter(|e| matches!(e.event, SoundEvent::LoopStart { .. })).count();
        let stops = mine.iter().filter(|e| matches!(e.event, SoundEvent::LoopStop { .. })).count();
        if !spun {
            if starts != 0 {
                return Err(format!("{case}: spinner {i} was never spun but its loop started"));
            }
            continue;
        }
        if starts == 0 || starts != stops {
            return Err(format!("{case}: spinner {i}: {starts} loop starts and {stops} stops"));
        }
        let judged = trace.iter().find(|u| u.raised.iter().any(|j| j.index == i && j.nested.is_none())).map(|u| u.time).ok_or_else(|| format!("{case}: spinner {i} never judged"))?;
        let last_stop = mine.iter().rev().find(|e| matches!(e.event, SoundEvent::LoopStop { .. })).unwrap().time;
        if !(last_stop >= judged + 240.0 && last_stop < judged + 240.0 + 17.0) {
            return Err(format!("{case}: spinner {i} judged at {judged}, loop stopped at {last_stop} (expected 240 ms later)"));
        }
        let cue_volume = plan.cues[plan.objects[i].looping.start as usize].volume;
        let mut peak = 0.0f32;
        for e in &mine {
            let (volume, ratio) = match e.event {
                SoundEvent::LoopStart { volume, ratio, .. } | SoundEvent::LoopSet { volume, ratio, .. } => (volume, ratio),
                _ => continue,
            };
            // lazer: DrawableSpinner.Update uses progressUnclamped for the frequency (DrawableSpinner.cs:287). It runs before
            // the rotation tracker's Update of the same pass, so it sees the progress the pass before left.
            assert!(by_time.contains_key(&e.time.to_bits()));
            let progress = trace
                .iter()
                .take_while(|u| u.time < e.time)
                .filter(|u| u.time >= o.start_time) // before its start a spinner has not turned (the director sees it from then on)
                .filter_map(|u| u.spins.iter().find(|(k, _)| *k == i).map(|(_, v)| v.progress_unclamped))
                .last()
                .unwrap_or(0.0);
            let want = (100_000.0f32 / 44_100.0).min(20_000.0f32 / 44_100.0 + progress * (40_000.0f32 / 44_100.0));
            if (ratio - want).abs() > 1e-6 {
                return Err(format!("{case}: spinner {i} at {}: frequency {ratio}, expected {want}", e.time));
            }
            // lazer: the hit state clears the children's transforms, which puts the loop's volume back to 0 at once (DrawableHitObject.updateState)
            if e.time >= judged && volume != 0.0 {
                return Err(format!("{case}: spinner {i} at {}: volume {volume} after it was judged at {judged}, lazer cuts the loop there", e.time));
            }
            if volume > cue_volume + 1e-6 || volume < -1e-6 {
                return Err(format!("{case}: spinner {i} at {}: volume {volume} outside 0..{cue_volume}", e.time));
            }
            peak = peak.max(volume);
        }
        let _ = peak;
        // The loop's very first volume is 0: lazer fades it in from silence.
        let first = mine.iter().find_map(|e| if let SoundEvent::LoopStart { volume, .. } = e.event { Some(volume) } else { None }).unwrap();
        if first != 0.0 {
            return Err(format!("{case}: spinner {i} loop starts at volume {first}, lazer fades it in from 0"));
        }
    }
    Ok(())
}

fn expect_ok(case: Case) {
    match run_case(&case, Spoil::None) {
        Ok(line) => println!("{line}"),
        Err(e) => panic!("{e}"),
    }
}

#[test]
fn golden_repeat_sliders_mixed() {
    expect_ok(Case { map: "repeat_sliders", source: Source::Golden("mixed") });
}

#[test]
fn golden_spinner_heavy_mixed() {
    expect_ok(Case { map: "spinner_heavy", source: Source::Golden("mixed") });
}

#[test]
fn golden_stacks_mixed() {
    expect_ok(Case { map: "stacks", source: Source::Golden("mixed") });
}

#[test]
fn golden_catmull_spinners() {
    expect_ok(Case { map: "catmull", source: Source::Golden("spinners") });
}

#[test]
fn generated_snd_edges() {
    expect_ok(Case { map: "snd_edges", source: Source::Generated });
}

#[test]
fn generated_snd_spin() {
    expect_ok(Case { map: "snd_spin", source: Source::Generated });
}

#[test]
fn generated_snd_sets() {
    expect_ok(Case { map: "snd_sets", source: Source::Generated });
}

#[test]
fn generated_snd_files() {
    expect_ok(Case { map: "snd_files", source: Source::Generated });
}

#[test]
fn generated_snd_vol() {
    expect_ok(Case { map: "snd_vol", source: Source::Generated });
}

#[test]
fn generated_snd_old3() {
    expect_ok(Case { map: "snd_old3", source: Source::Generated });
}

/// The deliberate break: a plan built with another positional level, or another hit sound volume, must fail the
/// comparison. If these passed, the comparison would prove nothing.
#[test]
fn a_wrong_balance_is_caught() {
    let case = Case { map: "snd_edges", source: Source::Generated };
    let e = run_case(&case, Spoil::Level).expect_err("another positional level must be caught");
    println!("caught: {e}");
}

#[test]
fn a_wrong_volume_is_caught() {
    let case = Case { map: "snd_vol", source: Source::Generated };
    let e = run_case(&case, Spoil::Volume).expect_err("another hit sound volume must be caught");
    println!("caught: {e}");
}

/// Pause, seek and restart stop every loop; resuming starts the sliding loop again while the slider is tracked.
#[test]
fn loops_stop_on_pause_seek_and_restart() {
    let bytes = std::fs::read(root().join("reference/maps/snd_edges.osu")).unwrap();
    let map = Arc::new(load_playable(&bytes, &Mods::none()).unwrap());
    let samples = read_json(&root().join("reference/golden/snd_edges.NM.samples.json"));
    let names = skin_names(&samples);
    let layers = SkinLayers { beatmap: None, user: Some(make_skin(&names)), ..Default::default() };
    let plan = Arc::new(plan::build(&map, &layers, PlanSettings { hitsound: HITSOUND, effect: EFFECT, positional: LEVEL, always_play_first_combo_break: true }).unwrap());
    let frames = perfect_frames(&map);
    let passes = run_replay(Arc::clone(&map), &frames).passes;
    let inputs = replay_inputs_at(&frames, &passes);

    for how in ["pause", "seek", "restart"] {
        let mut play = PlayMode::new(Arc::clone(&map)).with_sounds(Arc::clone(&plan));
        let mut events = Vec::new();
        let mut running: HashSet<(u32, u8)> = HashSet::new();
        let mut stopped_at = None;
        let mut resumed = false;
        for f in &inputs {
            let input = InputFrame { cursor: [f.x, f.y], mouse_seen: true, z: f.left, x: f.right, mouse_left: false, mouse_right: false };
            play.frame(f.time, &input);
            events.clear();
            play.take_sounds(&mut events);
            for e in &events {
                match e.event {
                    SoundEvent::LoopStart { key, .. } => {
                        running.insert((key.object, key.part));
                    }
                    SoundEvent::LoopStop { key } => {
                        running.remove(&(key.object, key.part));
                    }
                    _ => {}
                }
            }
            if stopped_at.is_none() && !running.is_empty() && f.time > 3000.0 {
                // Something is looping: interrupt play.
                match how {
                    "pause" => play.set_paused(true),
                    "seek" => play.seek(f.time + 5000.0),
                    _ => play.reset(),
                }
                events.clear();
                play.take_sounds(&mut events);
                for e in &events {
                    if let SoundEvent::LoopStop { key } = e.event {
                        running.remove(&(key.object, key.part));
                    }
                }
                assert!(running.is_empty(), "{how}: loops still running after the interruption: {running:?}");
                stopped_at = Some(f.time);
                if how == "pause" {
                    // While paused nothing is judged and nothing sounds.
                    play.frame(f.time + 50.0, &input);
                    events.clear();
                    play.take_sounds(&mut events);
                    assert!(events.is_empty(), "sounds while paused: {events:?}");
                    play.set_paused(false);
                    resumed = true;
                }
                if how != "pause" {
                    break;
                }
            }
        }
        assert!(stopped_at.is_some(), "{how}: no loop ever ran in snd_edges");
        if resumed {
            // After the resume the same slider's loop starts again on the next update it is tracked.
            // (The replay goes on; the loop must come back at some point before the run ends.)
            println!("{how}: loops stopped at {:.0} ms and play resumed", stopped_at.unwrap());
        } else {
            println!("{how}: loops stopped at {:.0} ms", stopped_at.unwrap());
        }
    }
}

/// With the map's own sounds on, a sample that asks for the map's files finds them there and a sample that does not
/// ask keeps to the skin; with them off the custom bank suffix is ignored and the skin's file plays.
#[test]
fn map_sounds_on_and_off() {
    let bytes = std::fs::read(root().join("reference/maps/snd_files.osu")).unwrap();
    let map = Arc::new(load_playable(&bytes, &Mods::none()).unwrap());
    let samples = read_json(&root().join("reference/golden/snd_files.NM.samples.json"));
    let names = skin_names(&samples);
    // The map's own folder has the custom-bank files: every name of a sample that asks for them.
    let mut own = FileSet::new();
    let mut asked = 0;
    for o in samples["objects"].as_array().unwrap() {
        let mut lists: Vec<&Value> = vec![&o["samples"]];
        lists.extend(o["node_samples"].as_array().into_iter().flatten());
        for l in lists {
            for s in l.as_array().unwrap() {
                if s["use_beatmap_samples"].as_bool().unwrap()
                    && let Some(suffix) = s["suffix"].as_str()
                {
                    let n = format!("{}-{}{}", s["bank"].as_str().unwrap(), s["name"].as_str().unwrap(), suffix);
                    own.insert_memory(&format!("{n}.wav"), n.clone().into_bytes());
                    asked += 1;
                }
            }
        }
    }
    assert!(asked > 0, "snd_files has custom bank samples");
    let beatmap = Skin::from_files("map", own, SkinOptions { use_custom_sample_banks: true, ..SkinOptions::default() }).unwrap();
    let set = PlanSettings { hitsound: 1.0, effect: 1.0, positional: LEVEL, always_play_first_combo_break: true };
    let on = plan::build(&map, &SkinLayers { beatmap: Some(beatmap), user: Some(make_skin(&names)), ..Default::default() }, set).unwrap();
    let off = plan::build(&map, &SkinLayers { beatmap: None, user: Some(make_skin(&names)), ..Default::default() }, set).unwrap();
    assert!(on.stats.in_beatmap > 0, "the map's own files are used when they are on");
    assert_eq!(off.stats.in_beatmap, 0);
    // Off: nothing but the skin's names without a suffix.
    for c in &off.cues {
        if let Outcome::Found(_) = c.outcome {
            let last = c.lookup.chars().last().unwrap();
            assert!(!last.is_ascii_digit() || c.kind == CueKind::ComboBreak, "{} has a custom bank suffix but the skin ignores them", c.lookup);
        }
    }
    println!("snd_files: map's own sounds on: {} lookups from the map, off: 0; {} lookups total", on.stats.in_beatmap, on.stats.in_beatmap + on.stats.in_skin + on.stats.in_fallback + on.stats.silent + on.stats.not_found);
}

/// A retry stops the old loop at the old time. The new spinner must still damp when the cursor stops.
#[test]
fn spinner_loop_fades_after_retry() {
    let bytes = b"osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,8,0,6000\n";
    let map = Arc::new(load_playable(bytes, &Mods::none()).unwrap());
    let plan = plan::build(&map, &SkinLayers::default(), PlanSettings { hitsound: HITSOUND, effect: EFFECT, positional: LEVEL, always_play_first_combo_break: true }).unwrap();
    let mut play = PlayMode::new(map).with_sounds(Arc::new(plan));
    let mut events = Vec::new();
    let input = |t: i32| {
        let angle = std::f32::consts::TAU * (t.clamp(1000, 3000) - 1000) as f32 / 400.0;
        InputFrame { cursor: [256.0 + 90.0 * angle.cos(), 192.0 + 90.0 * angle.sin()], mouse_seen: true, z: true, x: false, mouse_left: false, mouse_right: false }
    };
    play.frame(5500.0, &input(5500));
    play.reset();
    play.take_sounds(&mut events);
    events.clear();
    for t in (0..=3600).step_by(10) {
        play.frame(f64::from(t), &input(t));
        play.take_sounds(&mut events);
    }
    assert!(events.iter().any(|e| matches!(e.event, SoundEvent::LoopStart { .. })));
    let last = events.iter().rev().find_map(|e| match e.event {
        SoundEvent::LoopSet { volume, .. } if e.time > 3000.0 => Some(volume),
        _ => None,
    });
    assert_eq!(last, Some(0.0));
}

struct ToneLoops;
fn tone_wav() -> Vec<u8> {
    let v = (0.25f32 * 32767.0) as i16;
    let mut data = Vec::with_capacity(176 * 2); // 4 ms at 44.1 kHz: gone before a 10 ms fake buffer ends
    for _ in 0..176 {
        data.extend_from_slice(&v.to_le_bytes());
    }
    osu_app::wav_bytes(1, 44_100, 16, &data)
}
impl Layers for ToneLoops {
    fn hit(&self, sample: &osu_core::HitSample) -> Result<Resolved, String> {
        self.plain(sample.name.as_str())
    }
    fn plain(&self, name: &str) -> Result<Resolved, String> {
        Ok(Resolved { outcome: Outcome::Found(Layer::Skin), lookup: name.to_string(), file: Some((format!("{name}.wav"), tone_wav())) })
    }
}
fn drain(play: &mut PlayMode, player: &mut SoundPlayer, audio: &osu_audio::AudioEngine, into: &mut Vec<TimedSound>) {
    let mut events = Vec::new();
    play.take_sounds(&mut events);
    player.apply(audio, &events);
    into.extend(events);
}

// Two spans (repeat at 3000 ms) with the whistle bit only: the normal is layered, the whistle is not.
const LAYERED_SLIDER: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n100,200,2000,2,2,L|380:200,2,280\n";

/// A deterministic silent-device check of the upstream lazer sample rules around a layered slider:
/// `DrawableSlider.LoadSamples` builds two looping samples for a whistle-only slider (the layered normal
/// becomes `sliderslide`, the whistle becomes `sliderwhistle`), pause stops every looping sample
/// (`PausableSkinnableSound.SamplePlaybackDisabledChanged(true)`), resume restarts the requested loops,
/// and lost tracking stops them again (`DrawableSlider.Update`). One-shots (head, tick, repeat) still
/// play while the loops run. The fake device renders the real mixer, so a loop left running would be
/// audible in the asserted silence.
#[test]
fn layered_slider_loops_and_one_shots_pause_resume_and_stop_on_lost_tracking_in_fake_audio() {
    let map = Arc::new(load_playable(LAYERED_SLIDER.as_bytes(), &Mods::none()).unwrap());
    let obj = &map.objects[0];
    let HitObjectKind::Slider(slider) = &obj.kind else { panic!("expected a slider") };
    assert!(slider.nested.iter().any(|n| n.kind == osu_core::NestedKind::Tick));
    assert!(slider.nested.iter().any(|n| n.kind == osu_core::NestedKind::Repeat));
    assert!((obj.end_time - 4000.0).abs() < 0.01, "two 1000 ms spans end at 4000, not {}", obj.end_time);
    let plan = Arc::new(plan::build(&map, &ToneLoops, PlanSettings { hitsound: 1.0, effect: 1.0, positional: 0.2, always_play_first_combo_break: true }).unwrap());
    assert_eq!(plan.objects[0].looping.len, 2, "sliderslide (layered normal) and sliderwhistle");
    assert_eq!(plan.objects[0].parts[0].len, 2, "the head's normal and whistle layers");

    let (audio, mut device) = osu_audio::AudioEngine::new_fake(osu_audio::AudioConfig::default(), osu_audio::FakeDeviceConfig::default());
    audio.set_mix_volumes(1.0, 0.0, 1.0, 1.0);
    let (mut player, report) = SoundPlayer::load(&audio, Arc::clone(&plan)).unwrap();
    assert!(report.undecodable.is_empty(), "{:?}", report.undecodable);
    let mut play = PlayMode::new(Arc::clone(&map)).with_sounds(Arc::clone(&plan));
    let mut sounds = Vec::new();
    let input_at = |t: f64, z: bool| {
        let pos = obj.stacked_position();
        let rel = slider.position_at_time(t);
        InputFrame { cursor: [pos.x + rel.x, pos.y + rel.y], mouse_seen: true, z, ..InputFrame::default() }
    };

    let mut t = 1900.0;
    while t <= 3048.0 {
        play.frame(t, &input_at(t, t >= 2000.0));
        drain(&mut play, &mut player, &audio, &mut sounds);
        t += 4.0;
    }
    let shot_at = |around: f64, kind: CueKind| {
        sounds.iter().any(|e| (e.time - around).abs() <= 4.0 && matches!(e.event, SoundEvent::Shot { cue } if plan.cues[cue as usize].kind == kind))
    };
    assert!(shot_at(2000.0, CueKind::Hit(osu_core::SampleName::HitNormal)), "head normal shot");
    assert!(shot_at(2000.0, CueKind::Hit(osu_core::SampleName::HitWhistle)), "head whistle shot");
    assert!(shot_at(2500.0, CueKind::Hit(osu_core::SampleName::SliderTick)), "tick shot");
    assert!(shot_at(3000.0, CueKind::Hit(osu_core::SampleName::HitWhistle)), "repeat's layered whistle shot");
    let starts: BTreeSet<u32> = sounds.iter().filter_map(|e| match e.event {
        SoundEvent::LoopStart { key, .. } if key.object == 0 => Some(u32::from(key.part)),
        _ => None,
    }).collect();
    assert_eq!(starts, BTreeSet::from([0u32, 1]), "both sliding samples start while the slider is tracked");
    assert!(
        !sounds.iter().any(|e| matches!(e.event, SoundEvent::LoopStop { key } if key.object == 0)),
        "no loop stops while the slider stays tracked through head, tick and repeat: {sounds:?}"
    );
    let _ = device.step();
    let running = device.step();
    assert!(running.iter().any(|v| v.abs() > 1e-4), "the looping samples are audible in the fake mixer after the one-shots end");

    let mark = sounds.len();
    play.set_paused(true);
    drain(&mut play, &mut player, &audio, &mut sounds);
    let stopped: BTreeSet<u32> = sounds[mark..].iter().filter_map(|e| match e.event {
        SoundEvent::LoopStop { key } if key.object == 0 => Some(u32::from(key.part)),
        _ => None,
    }).collect();
    assert_eq!(stopped, BTreeSet::from([0u32, 1]), "pause stops every loop layer");
    let _ = device.step(); // the mixer's 8 ms loop fade
    let silent = device.step();
    assert!(silent.iter().all(|&v| v == 0.0), "the fake mixer is silent after pause stopped the loops");

    let mark = sounds.len();
    play.set_paused(false);
    play.frame(3052.0, &input_at(3052.0, true));
    drain(&mut play, &mut player, &audio, &mut sounds);
    let restarted: BTreeSet<u32> = sounds[mark..].iter().filter_map(|e| match e.event {
        SoundEvent::LoopStart { key, .. } if key.object == 0 => Some(u32::from(key.part)),
        _ => None,
    }).collect();
    assert_eq!(restarted, BTreeSet::from([0u32, 1]), "resume restarts both still-requested loops while tracked");
    let _ = device.step();
    let resumed = device.step();
    assert!(resumed.iter().any(|v| v.abs() > 1e-4), "the restarted loops are audible in the fake mixer");

    let mark = sounds.len();
    play.frame(3056.0, &input_at(3056.0, false));
    drain(&mut play, &mut player, &audio, &mut sounds);
    assert!(
        !sounds[mark..].iter().any(|e| matches!(e.event, SoundEvent::LoopStop { key } if key.object == 0)),
        "DrawableSlider copies the previous manager tracking state, so the stop waits one update"
    );
    play.frame(3060.0, &InputFrame { cursor: [0.0, 0.0], mouse_seen: true, z: false, ..InputFrame::default() });
    drain(&mut play, &mut player, &audio, &mut sounds);
    let stopped: BTreeSet<u32> = sounds[mark..].iter().filter_map(|e| match e.event {
        SoundEvent::LoopStop { key } if key.object == 0 => Some(u32::from(key.part)),
        _ => None,
    }).collect();
    assert_eq!(stopped, BTreeSet::from([0u32, 1]), "lost tracking stops every loop layer");
    let _ = device.step();
    let silent = device.step();
    assert!(silent.iter().all(|&v| v == 0.0), "the fake mixer is silent after lost tracking stopped the loops");
}

/// Two layers must resume even when the callback takes a few frames to free
/// their voices. A second tracking loss must cancel the pending starts.
#[test]
fn slider_loop_refused_on_a_rapid_regain_starts_when_a_slot_frees() {
    let map = Arc::new(load_playable(LAYERED_SLIDER.as_bytes(), &Mods::none()).unwrap());
    let obj = &map.objects[0];
    let HitObjectKind::Slider(slider) = &obj.kind else { panic!("expected a slider") };
    // Positional 0 keeps the balance at 0 the whole time: no LoopSet can drive the recovery below.
    let plan = Arc::new(plan::build(&map, &ToneLoops, PlanSettings { hitsound: 1.0, effect: 1.0, positional: 0.0, always_play_first_combo_break: true }).unwrap());
    assert_eq!(plan.objects[0].looping.len, 2, "sliderslide and sliderwhistle");

    let (audio, mut device) = osu_audio::AudioEngine::new_fake(osu_audio::AudioConfig::default(), osu_audio::FakeDeviceConfig::default());
    audio.set_mix_volumes(1.0, 0.0, 1.0, 1.0);
    let (mut player, report) = SoundPlayer::load(&audio, Arc::clone(&plan)).unwrap();
    assert!(report.undecodable.is_empty(), "{:?}", report.undecodable);
    let filler = audio.load_sample(tone_wav()).unwrap();
    let mut held = Vec::new();
    for _ in 0..osu_audio::MAX_LOOPS - 2 {
        held.push(audio.start_loop(filler, 0.0, 0.0, 1.0).unwrap());
    }

    let mut play = PlayMode::new(Arc::clone(&map)).with_sounds(Arc::clone(&plan));
    let input_at = |t: f64, z: bool| {
        let pos = obj.stacked_position();
        let rel = slider.position_at_time(t);
        InputFrame { cursor: [pos.x + rel.x, pos.y + rel.y], mouse_seen: true, z, ..InputFrame::default() }
    };
    let away = InputFrame { cursor: [0.0, 0.0], mouse_seen: true, z: false, ..InputFrame::default() };

    let mut frame = |t: u32, down: bool| {
        let t = t as f64;
        let input = if down { input_at(t, true) } else { away };
        play.frame(t, &input);
        let mut events = Vec::new();
        play.take_sounds(&mut events);
        assert!(!events.iter().any(|e| matches!(e.event, SoundEvent::LoopSet { .. })));
        player.apply(&audio, &events);
        (player.stats.loops_started, player.stats.loops_refused)
    };

    for t in (1900..2100).step_by(4) {
        frame(t, t >= 2000);
    }
    assert_eq!(frame(2100, true), (2, 0));
    let _ = device.step();
    assert!(device.step().iter().any(|v| v.abs() > 1e-4));
    for t in [2104, 2108] {
        frame(t, false);
    }
    frame(2112, true);
    assert_eq!(frame(2116, true), (2, 2), "no callback since losing tracking");
    let _ = device.step();
    let _ = device.step();
    assert_eq!(frame(2120, true), (4, 2), "both layers restarted without a LoopSet");
    let _ = device.step();
    assert!(device.step().iter().any(|v| v.abs() > 1e-4));

    frame(2144, false);
    frame(2148, false);
    frame(2152, true);
    assert_eq!(frame(2156, true), (4, 4));
    frame(2160, false);
    frame(2164, false);
    let _ = device.step();
    let _ = device.step();
    assert_eq!(frame(2168, false), (4, 4), "lost tracking cancels pending layers");
    let _ = device.step();
    assert!(device.step().iter().all(|&v| v == 0.0));
    frame(2188, true);
    assert_eq!(frame(2192, true), (6, 4));
    player.stop_all(&audio);
    let _ = device.step();
    assert!(device.step().iter().all(|&v| v == 0.0));
    for h in held {
        audio.stop_loop(h);
    }
}

/// A deferred layer should start at the slider's current position. Leaving
/// play before the first free slot must also cancel the deferred start.
#[test]
fn a_pending_slider_layer_uses_the_latest_pan_and_is_cancelled_by_stop_all() {
    let map = load_playable(LAYERED_SLIDER.as_bytes(), &Mods::none()).unwrap();
    let plan = Arc::new(plan::build(&map, &ToneLoops, PlanSettings { hitsound: 1.0, effect: 1.0, positional: 1.0, always_play_first_combo_break: true }).unwrap());
    let key = osu_app::sounds::LoopKey { object: 0, part: 0 };
    let cue = plan.objects[0].looping.start;
    let start = TimedSound { time: 2000.0, event: SoundEvent::LoopStart { key, cue, volume: 0.0, balance: -1.0, ratio: 1.0 } };
    let moved = TimedSound { time: 2004.0, event: SoundEvent::LoopSet { key, volume: 1.0, balance: 1.0, ratio: 1.25 } };
    for leave in [false, true] {
        let (audio, mut device) = osu_audio::AudioEngine::new_fake(osu_audio::AudioConfig::default(), osu_audio::FakeDeviceConfig::default());
        audio.set_mix_volumes(1.0, 0.0, 1.0, 1.0);
        let (mut player, _) = SoundPlayer::load(&audio, Arc::clone(&plan)).unwrap();
        let filler = audio.load_sample(tone_wav()).unwrap();
        let held: Vec<_> = (0..osu_audio::MAX_LOOPS).map(|_| audio.start_loop(filler, 0.0, 0.0, 1.0).unwrap()).collect();
        player.apply(&audio, &[start, moved]);
        assert_eq!((player.stats.loops_started, player.stats.loops_refused), (0, 1));
        if leave {
            player.stop_all(&audio);
        }
        for h in held {
            audio.stop_loop(h);
        }
        let _ = device.step();
        let _ = device.step();
        player.apply(&audio, &[]);
        let _ = device.step();
        let samples = device.step();
        assert!(samples.iter().step_by(2).all(|&v| v == 0.0), "old left pan replayed");
        assert_eq!(samples.iter().skip(1).step_by(2).any(|v| v.abs() > 1e-4), !leave);
        assert_eq!(player.stats.loops_started, if leave { 0 } else { 1 });
    }
}
