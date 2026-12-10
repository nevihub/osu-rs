//! `--sound-report`: plays a recorded replay through the judge and the sound director with no window and no audio
//! device, and prints what would have sounded.

use super::plan::{CueKind, Layer, Outcome, SoundPlan};
use super::{make_plan, AudioSettings, SoundEvent, TimedSound};
use crate::args::Args;
use crate::input::{InputFrame, Judging};
use crate::loader::Loaded;
use crate::offscreen::{load_replay, Replay};
use crate::play::PlayMode;
use std::sync::Arc;
use std::time::Instant;

/// How many sounds of each kind and each lookup outcome a run made.
#[derive(Clone, Debug, Default)]
pub struct Tally {
    /// One-shots by [`CueKind::index`].
    pub shots: [u64; CueKind::COUNT],
    /// Loops started by [`CueKind::index`].
    pub loops: [u64; CueKind::COUNT],
    /// Sounds (one-shots and loop starts) by outcome: beatmap, skin, fall-back, silent on purpose, found nothing.
    pub by_outcome: [u64; 5],
    /// The lookup names of the sounds that found nothing, each once.
    pub missing: Vec<String>,
    /// The lookup names that are silent on purpose, with how often each sounded.
    pub silent: Vec<(String, u64)>,
}

fn outcome_slot(o: Outcome) -> usize {
    match o {
        Outcome::Found(Layer::Beatmap) => 0,
        Outcome::Found(Layer::Skin) => 1,
        Outcome::Found(Layer::Fallback | Layer::Resources) => 2,
        Outcome::Silent(_) => 3,
        Outcome::NotFound => 4,
    }
}

pub fn tally(plan: &SoundPlan, events: &[TimedSound]) -> Tally {
    let mut t = Tally::default();
    for e in events {
        let (cue, is_loop) = match e.event {
            SoundEvent::Shot { cue } => (cue, false),
            SoundEvent::LoopStart { cue, .. } => (cue, true),
            _ => continue,
        };
        let c = &plan.cues[cue as usize];
        if is_loop {
            t.loops[c.kind.index()] += 1;
        } else {
            t.shots[c.kind.index()] += 1;
        }
        t.by_outcome[outcome_slot(c.outcome)] += 1;
        if let Outcome::Silent(_) = c.outcome {
            match t.silent.iter_mut().find(|(n, _)| **n == *c.lookup) {
                Some((_, k)) => *k += 1,
                None => t.silent.push((c.lookup.to_string(), 1)),
            }
        }
        if c.outcome == Outcome::NotFound && !t.missing.iter().any(|m| **m == *c.lookup) {
            t.missing.push(c.lookup.to_string());
        }
    }
    t
}

/// Feeds every pass of `replay` to `play`, then frames every 16 ms until `until` so loops run out, and returns
/// every sound event in order.
pub fn play_through(play: &mut PlayMode, replay: &mut Replay, until: f64) -> Vec<TimedSound> {
    let mut events = Vec::new();
    let mut input = InputFrame::default();
    while let Some(f) = replay.take_until(f64::INFINITY) {
        input = Replay::input_of(&f);
        play.frame(f.time, &input);
        play.take_sounds(&mut events);
    }
    let mut t = replay.end_time();
    while t < until {
        t += 16.0;
        play.frame(t, &input);
        play.take_sounds(&mut events);
    }
    events
}

pub fn print_tally(plan: &SoundPlan, events: &[TimedSound]) {
    let t = tally(plan, events);
    println!("sounds by kind (one-shots / loop starts):");
    for k in CueKind::all() {
        let (s, l) = (t.shots[k.index()], t.loops[k.index()]);
        if s + l > 0 {
            println!("  {:<16} {:>6} / {}", k.name(), s, l);
        }
    }
    let total: u64 = t.by_outcome.iter().sum();
    println!(
        "sounds by where the file came from: map {}, skin {}, fall-back {}, silent on purpose {}, found nothing {} (of {total})",
        t.by_outcome[0], t.by_outcome[1], t.by_outcome[2], t.by_outcome[3], t.by_outcome[4]
    );
    if !t.silent.is_empty() {
        let list: Vec<String> = t.silent.iter().map(|(n, k)| format!("{n} x{k}")).collect();
        println!("silent on purpose (file with no sound, or a layered sound the skin switches off): {}", list.join(", "));
    }
    if t.missing.is_empty() {
        println!("names that found nothing: none");
    } else {
        println!("names that found nothing: {}", t.missing.join(", "));
    }
}

pub fn run(args: &Args, loaded: Loaded) -> Result<(), String> {
    let settings = AudioSettings::load().with_volumes(args.volume, args.music_volume, args.effects_volume);
    let started = Instant::now();
    let reader = loaded.set_files.as_deref();
    let classic = reader.and_then(|read| crate::legacy::beatmap::for_play(args.skin.as_deref(), &loaded.osu_bytes, &loaded.set_names, read)).is_some_and(|m| m.classic);
    let plan = Arc::new(make_plan(&loaded.map, args.skin.as_deref(), &settings, &loaded.osu_bytes, reader, classic)?);
    println!("sound plan: {:.0} ms, {} cues, {} distinct files ({} KiB)", started.elapsed().as_secs_f64() * 1000.0, plan.cues.len(), plan.files.len(), plan.files.iter().map(|f| f.bytes.len()).sum::<usize>() / 1024);
    println!(
        "distinct lookups: map {}, skin {}, fall-back {}, silent on purpose {}, found nothing {}",
        plan.stats.in_beatmap, plan.stats.in_skin, plan.stats.in_fallback, plan.stats.silent, plan.stats.not_found
    );
    let map = Arc::new(loaded.map.clone());
    let path = args.replay.as_ref().ok_or("--sound-report needs --replay")?;
    let mut replay = load_replay(path, &map)?;
    let mut play = PlayMode::new(Arc::clone(&map)).with_sounds(Arc::clone(&plan));
    crate::replay_source::apply(&mut play, replay.source(), false);
    let until = map.objects.iter().map(|o| o.end_time).fold(0.0, f64::max) + 2000.0;
    let events = play_through(&mut play, &mut replay, until);
    println!("{} sound events for {} objects", events.len(), map.objects.len());
    print_tally(&plan, &events);
    if let Some(d) = play.director() {
        println!("judgements that matched no part of the map: {}", d.unmatched);
    }
    Ok(())
}
