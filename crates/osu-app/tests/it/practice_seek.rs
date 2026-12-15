//! Practice seek and instant restart, checked against expectations worked out by hand for one tiny map
//! (osu-rs tools, no lazer oracle): the seek landing mid-slider, a seek jumping over a pending slider
//! tail, and a restart pressed mid-slider with the slide loop running. Every case drives the real
//! `PlayMode` with a sound plan through a real `Feeder`, the same order `App::seek_to`/`App::restart`
//! use (judge seek_holding/reset with the held buttons, then `feeder.reset()` + `hold_through`,
//! then the sounds are taken), so a button held through the jump is held, not pressed. No audio device:
//! sounds are the `TimedSound` queue `PlayMode` hands out.
//!
//! The map, by hand (beat 500 ms, OD 5, SliderMultiplier 1.4): velocity is 100 * 1.4 / 500 = 0.28 px/ms,
//! so the 280 px slider starting at 2000 lasts 280 / 0.28 = 1000 ms and ends at 3000. Its tick distance
//! is one beat of travel (140 px), below `length - velocity * 10`, so it has exactly one tick, at
//! 2500 (x 240); the tail is at 3000 (x 380). OD 5 windows are great 49.5 / ok 99.5 / meh 149.5 ms, so
//! a press exactly on a note time is a Great, and the tail is judged at the first frame at or after
//! 3000 - 36 (the tail leniency) = 2964 while tracked, while the slider's own result (and its tail
//! sound) lands at 3000. Cue ids are distinct per part so every sound names its part: 0 circle,
//! 1 slider head, 2 slider tick, 3 slider tail, 4 slide loop, 5 next circle.

use std::sync::Arc;
use osu_app::anim::FollowEvent;
use osu_app::input::{InputFrame, Judging};
use osu_app::play::PlayMode;
use osu_app::sounds::plan::{Cue, CueKind, ObjectCues, Outcome, SoundPlan, Span};
use osu_app::sounds::{LoopKey, SoundEvent, TimedSound};
use osu_app::timed::Feeder;
use osu_core::{load_playable, HitObjectKind, Mods, NestedKind, SampleName};
use osu_judge::HitResult;

const MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n100,100,1000,1,0\n100,200,2000,2,0,L|380:200,1,280\n480,100,4000,1,0\n";

/// The map and a hand-built plan (one cue id per part, as the sound plan is data the director reads).
/// `loop_times` below uses object 1, part 0 throughout.
fn fixture() -> (Arc<osu_core::PlayableBeatmap>, Arc<SoundPlan>) {
    let map = Arc::new(load_playable(MAP.as_bytes(), &Mods::none()).unwrap());
    assert_eq!(map.objects.len(), 3);
    let HitObjectKind::Slider(s) = &map.objects[1].kind else { panic!("object 1 is the slider") };
    assert_eq!(map.objects[1].start_time, 2000.0);
    assert!((map.objects[1].end_time - 3000.0).abs() < 0.01, "slider ends at 3000: {}", map.objects[1].end_time);
    let kinds: Vec<NestedKind> = s.nested.iter().map(|n| n.kind).collect();
    assert_eq!(kinds, [NestedKind::Head, NestedKind::Tick, NestedKind::Tail]);
    let times: Vec<f64> = s.nested.iter().map(|n| n.start_time).collect();
    assert!(times.iter().zip([2000.0, 2500.0, 3000.0]).all(|(t, want)| (*t - want).abs() < 0.01), "nested times {times:?}");
    assert!((s.nested[1].position.x - 240.0).abs() < 0.01 && (s.nested[1].position.y - 200.0).abs() < 0.01, "tick at x 240");
    assert!((s.nested[2].position.x - 380.0).abs() < 0.01, "tail at x 380");

    let cue = |i: u32, kind: CueKind| Cue {
        kind,
        outcome: Outcome::NotFound,
        file: None,
        lookup: format!("practice-seek/cue{i}").into(),
        volume: 1.0,
        balance: 0.0,
    };
    let plan = Arc::new(SoundPlan {
        cues: vec![
            cue(0, CueKind::Hit(SampleName::HitNormal)),
            cue(1, CueKind::Hit(SampleName::HitNormal)),
            cue(2, CueKind::Hit(SampleName::SliderTick)),
            cue(3, CueKind::Hit(SampleName::HitNormal)),
            cue(4, CueKind::Hit(SampleName::SliderSlide)),
            cue(5, CueKind::Hit(SampleName::HitNormal)),
        ],
        files: Vec::new(),
        objects: vec![
            ObjectCues { hit: Span { start: 0, len: 1 }, ..Default::default() },
            ObjectCues {
                parts: vec![Span { start: 1, len: 1 }, Span { start: 2, len: 1 }],
                tail: Span { start: 3, len: 1 },
                looping: Span { start: 4, len: 1 },
                ..Default::default()
            },
            ObjectCues { hit: Span { start: 5, len: 1 }, ..Default::default() },
        ],
        combo_break: None,
        positional: 0.0,
        always_play_first_combo_break: false,
        spinner_frequency_modulate: false,
        stats: Default::default(),
    });
    (map, plan)
}

/// The hand-played cursor: on the circle, then on the slider head, along the ball at 0.28 px/ms, then on the next circle.
fn cursor_at(t: f64) -> [f32; 2] {
    if t <= 1000.0 {
        [100.0, 100.0]
    } else if t < 2000.0 {
        [100.0, 200.0]
    } else if t <= 3000.0 {
        [100.0 + 0.28 * ((t - 2000.0) as f32), 200.0]
    } else {
        [480.0, 100.0]
    }
}

/// A perfect hand: press the circle exactly at 1000, press the head at 2000 and hold through the slider, press the next circle at 4000.
fn perfect_held(t: f64) -> bool {
    t == 1000.0 || (2000.0..=3000.0).contains(&t) || t == 4000.0
}

struct Harness {
    play: PlayMode,
    feeder: Feeder,
    input: InputFrame,
    sounds: Vec<TimedSound>,
    next: f64,
}

impl Harness {
    fn new(map: Arc<osu_core::PlayableBeatmap>, plan: Arc<SoundPlan>) -> Self {
        Self {
            play: PlayMode::new(map).with_sounds(plan),
            feeder: Feeder::new(),
            input: InputFrame { cursor: [100.0, 100.0], mouse_seen: true, ..Default::default() },
            sounds: Vec::new(),
            next: 0.0,
        }
    }

    fn step(&mut self, t: f64, held: bool) {
        self.input.cursor = cursor_at(t);
        self.input.z = held;
        self.feeder.frame(&mut self.play, &self.input, t);
        let mut out = Vec::new();
        self.play.take_sounds(&mut out);
        self.sounds.extend(out);
    }

    /// Frames every 4 ms up to `to` (inclusive), the button down exactly where `held` says.
    fn run_to(&mut self, to: f64, held: impl Fn(f64) -> bool) {
        while self.next <= to {
            let t = self.next;
            self.step(t, held(t));
            self.next += 4.0;
        }
    }

    /// `App::seek_to`'s judge order: seek with the held buttons baselined, feeder reset,
    /// then take the sounds it stopped.
    fn seek(&mut self, t: f64) {
        self.play.seek_holding(t, self.input.z || self.input.mouse_left, self.input.x || self.input.mouse_right);
        self.feeder.reset();
        self.next = t + 4.0;
        let mut out = Vec::new();
        self.play.take_sounds(&mut out);
        self.sounds.extend(out);
    }

    /// `App::restart`'s judge order: reset, feeder reset + hold-through,
    /// then take the sounds it stopped.
    fn restart(&mut self) {
        self.play.reset();
        self.feeder.reset();
        self.feeder.hold_through(&self.input);
        self.next = 0.0;
        let mut out = Vec::new();
        self.play.take_sounds(&mut out);
        self.sounds.extend(out);
    }

    fn mark(&self) -> usize {
        self.sounds.len()
    }
}

#[test]
fn a_missed_circle_and_a_pending_slider_tail_end_one_attempt_without_leaking_into_the_next() {
    let (map, plan) = fixture();
    let mut h = Harness::new(Arc::clone(&map), plan);
    let args = osu_app::args::parse(["--loop", "1000,2900", "--loop-lead-in", "400"].into_iter().map(String::from)).unwrap();
    let mut section = osu_app::practice::SectionLoop::from_args(&args);
    h.play.set_section(section.range());
    h.run_to(2900.0, |t| t >= 2000.0 && perfect_held(t));
    assert_eq!(h.play.judge().object_result(0).unwrap().0, HitResult::Miss);
    assert!(h.play.slider_result(1).is_none(), "the 3000 ms tail is outside the section");
    let jump = section.check_settled(2900.0, &h.play, 0.0, &map).unwrap();
    assert_eq!(jump, 600.0);
    assert_eq!(section.attempts, 1);
    let first = section.last.unwrap();
    assert_eq!(first.misses, 1);
    assert_eq!(first.mean_error_ms, Some(0.0));
    let mark = h.mark();
    h.seek(jump);
    assert_eq!(loop_times(&h.sounds[mark..], false), [600.0]);
    assert_eq!(h.play.section_stats().judged, 0);
    assert_eq!(h.play.section_stats().mean_error_ms, None);
    h.run_to(2900.0, perfect_held);
    assert_eq!(section.check_settled(2900.0, &h.play, 0.0, &map), Some(600.0));
    assert_eq!(section.attempts, 2);
    assert_eq!(section.last.unwrap().misses, 0);
    assert_eq!(section.best.unwrap().accuracy, 1.0);
    assert!(section.best.unwrap().beats(&first));
    assert_eq!(shots(&h.sounds[mark..]), [(0, 1000.0), (1, 2000.0), (2, 2500.0)]);
    section.clear();
    section.set_a(2000.0);
    assert!(section.set_b(2200.0));
    assert_eq!(section.target(2000.0, 0.0), 1600.0, "the lead-in applies to keyboard loops too");
}

fn shots(sounds: &[TimedSound]) -> Vec<(u32, f64)> {
    sounds.iter().filter_map(|s| match s.event { SoundEvent::Shot { cue } => Some((cue, s.time)), _ => None }).collect()
}

fn loop_times(sounds: &[TimedSound], start: bool) -> Vec<f64> {
    sounds
        .iter()
        .filter_map(|s| match s.event {
            SoundEvent::LoopStart { key, .. } if start && key.object == 1 => Some(s.time),
            SoundEvent::LoopStop { key } if !start && key.object == 1 => Some(s.time),
            _ => None,
        })
        .collect()
}

/// Seek back to 2600 (mid-slider, after its tick, before its tail) from a finished perfect play:
/// the slider counts as not played, its completed sounds are forgotten, and the next note still hits.
#[test]
fn seek_back_to_mid_slider_skips_the_slider_and_its_sounds() {
    let (map, plan) = fixture();
    let mut h = Harness::new(map, plan);

    // The perfect play first, exactly as computed above: head press and loop start at 2000, tick at
    // 2500, tail sound at the 3000 slider end, next circle at 4000; follow Press/Tick/End.
    h.run_to(4100.0, perfect_held);
    assert_eq!(shots(&h.sounds), [(0, 1000.0), (1, 2000.0), (2, 2500.0), (3, 3000.0), (5, 4000.0)]);
    assert_eq!(loop_times(&h.sounds, true).len(), 1, "one slide loop start");
    let follow: Vec<FollowEvent> = h.play.follow_events(1).unwrap().to_vec();
    assert_eq!(follow, vec![FollowEvent::Press(2000.0), FollowEvent::Tick(2500.0), FollowEvent::End(3000.0)]);

    let mark = h.mark();
    h.seek(2600.0);
    assert!(h.sounds[mark..].is_empty(), "nothing was looping, so the seek stops nothing: {:?}", &h.sounds[mark..]);
    // Objects starting before 2600 are skipped, the rest is fresh.
    assert!(h.play.judge().is_skipped(0) && h.play.judge().is_skipped(1) && !h.play.judge().is_skipped(2));
    assert!(h.play.result(1).unwrap().skipped);
    assert_eq!(h.play.result(1).unwrap().time_ms, 2000.0);
    assert!((0..3).all(|k| h.play.judge().slider_nested_result(1, k).is_none()), "no nested result survives");
    assert!(h.play.follow_events(1).unwrap().is_empty(), "follow events forgotten");
    let st = h.play.stats(2600.0);
    assert_eq!((st.combo, st.max_combo, st.score), (0, 0, 0));
    let sm = h.play.snapshot().unwrap();
    assert_eq!((sm.great, sm.miss, sm.tick_hit, sm.tick_miss, sm.tail_hit, sm.tail_miss), (0, 0, 0, 0, 0, 0));

    // Going on over the skipped slider makes no slider sound at all; the next circle hits at 4000.
    h.run_to(4100.0, |t| t == 4000.0);
    assert_eq!(shots(&h.sounds[mark..]), [(5, 4000.0)]);
    assert!(loop_times(&h.sounds[mark..], true).is_empty() && loop_times(&h.sounds[mark..], false).is_empty());
    assert!(h.play.follow_events(1).unwrap().is_empty());
    let sm = h.play.snapshot().unwrap();
    assert_eq!((sm.great, sm.ok, sm.meh, sm.miss, sm.max_combo), (1, 0, 0, 0, 1));
    assert!((sm.accuracy - 1.0).abs() < 1e-12, "the one judged object is a Great");
    let next = h.play.result(2).unwrap();
    assert!(!next.skipped && next.time_ms == 4000.0, "next circle hit on time: {next:?}");
}

/// While following the slider at 2900 its tail is still pending (due at 2964 by leniency, sound at
/// 3000). Seeking forward to 3500 jumps over it: the loop stops at the seek time and the tail,
/// the head and the tick never sound or count again.
#[test]
fn seek_forward_over_a_pending_tail_drops_the_tail() {
    let (map, plan) = fixture();
    let mut h = Harness::new(map, plan);
    h.run_to(2900.0, perfect_held);

    // Pending: head and tick judged on time, tail and slider itself not yet, loop running.
    assert_eq!(h.play.judge().slider_nested_result(1, 0), Some((HitResult::Great, 2000.0)));
    assert_eq!(h.play.judge().slider_nested_result(1, 1), Some((HitResult::LargeTickHit, 2500.0)));
    assert_eq!(h.play.judge().slider_nested_result(1, 2), None, "the tail is pending at 2900");
    assert_eq!(h.play.judge().object_result(1), None);
    assert_eq!(shots(&h.sounds), [(0, 1000.0), (1, 2000.0), (2, 2500.0)]);
    let starts = loop_times(&h.sounds, true);
    assert_eq!(starts.len(), 1);
    assert!((2000.0..=2004.0).contains(&starts[0]), "loop starts with the head hit: {starts:?}");
    assert!(loop_times(&h.sounds, false).is_empty(), "the loop is still running");
    assert_eq!(h.play.follow_events(1).unwrap().to_vec(), vec![FollowEvent::Press(2000.0), FollowEvent::Tick(2500.0)]);

    let mark = h.mark();
    h.seek(3500.0);
    assert_eq!(
        h.sounds[mark..].to_vec(),
        vec![TimedSound { time: 3500.0, event: SoundEvent::LoopStop { key: LoopKey { object: 1, part: 0 } } }],
        "the seek stops the running loop at the seek time"
    );
    assert!(h.play.judge().is_skipped(1));
    assert!((0..3).all(|k| h.play.judge().slider_nested_result(1, k).is_none()));
    assert_eq!(h.play.judge().object_result(1), None, "a skipped slider has no result");
    assert!(h.play.follow_events(1).unwrap().is_empty());
    let sm = h.play.snapshot().unwrap();
    assert_eq!((sm.great, sm.miss, sm.tick_hit, sm.tail_hit, sm.tail_miss, sm.max_combo), (0, 0, 0, 0, 0, 0));

    h.run_to(4100.0, |t| t == 4000.0);
    assert_eq!(shots(&h.sounds[mark..]), [(5, 4000.0)], "no tail sound from the pending tail");
    assert!(loop_times(&h.sounds[mark..], true).is_empty());
    let sm = h.play.snapshot().unwrap();
    assert_eq!((sm.great, sm.tick_hit, sm.tail_hit, sm.max_combo), (1, 0, 0, 1));
}

/// Restart at 2600, mid-slider, Z still held from following it: the loop stops at the last frame time
/// (2600), the held button is masked by the feeder through the restart (the first circle is missed,
/// at the first frame past its 149.5 ms meh window, 1152), and a clean replay of the slider then
/// sounds and counts exactly as worked out.
#[test]
fn restart_mid_slider_stops_the_loop_and_replays_the_attempt() {
    let (map, plan) = fixture();
    let mut h = Harness::new(map, plan);
    h.run_to(2600.0, perfect_held);
    assert_eq!(shots(&h.sounds), [(0, 1000.0), (1, 2000.0), (2, 2500.0)], "attempt 1 reached the tick, tail pending");
    assert_eq!(loop_times(&h.sounds, true).len(), 1, "the slide loop is running at the restart");

    let mark = h.mark();
    h.restart();
    assert_eq!(
        h.sounds[mark..].to_vec(),
        vec![TimedSound { time: 2600.0, event: SoundEvent::LoopStop { key: LoopKey { object: 1, part: 0 } } }],
        "the restart stops the loop at the last frame time"
    );
    assert!(h.play.result(0).is_none() && !h.play.judge().is_skipped(0), "a fresh judge, nothing skipped");
    assert!(h.play.follow_events(1).unwrap().is_empty());
    assert_eq!((h.play.stats(0.0).combo, h.play.stats(0.0).score), (0, 0));

    // Still holding Z until 1200 (masked through the restart: no press at the 1000 circle), released
    // by 1200, then a normal head press at 2000 held through the slider and the next circle at 4000.
    h.run_to(4100.0, |t| t < 1200.0 || (2000.0..=3000.0).contains(&t) || t == 4000.0);
    assert_eq!(shots(&h.sounds[mark..]), [(1, 2000.0), (2, 2500.0), (3, 3000.0), (5, 4000.0)], "no circle sound in attempt 2");
    assert_eq!(loop_times(&h.sounds[mark..], true).len(), 1, "one new loop start");
    let stops = loop_times(&h.sounds[mark..], false);
    assert_eq!(stops.len(), 2, "the restart stop plus the natural stop");
    assert!(stops[1] > 3000.0 && stops[1] <= 3016.0, "the loop stops one pass or two after the slider ends: {stops:?}");
    assert_eq!(h.play.follow_events(1).unwrap().to_vec(), vec![FollowEvent::Press(2000.0), FollowEvent::Tick(2500.0), FollowEvent::End(3000.0)]);

    assert_eq!(h.play.judge().object_result(0), Some((HitResult::Miss, 1152.0)), "held button: the circle times out");
    assert_eq!(h.play.judge().slider_nested_result(1, 0), Some((HitResult::Great, 2000.0)));
    assert_eq!(h.play.judge().slider_nested_result(1, 1), Some((HitResult::LargeTickHit, 2500.0)));
    assert_eq!(h.play.judge().slider_nested_result(1, 2), Some((HitResult::SliderTailHit, 2964.0)), "tail at end - 36 ms leniency");
    let sm = h.play.snapshot().unwrap();
    assert_eq!((sm.great, sm.ok, sm.meh, sm.miss), (2, 0, 0, 1));
    assert_eq!((sm.tick_hit, sm.tick_miss, sm.tail_hit, sm.tail_miss), (1, 0, 1, 0));
    assert_eq!(sm.max_combo, 4, "head, tick, tail, next circle");
}

/// Seek to just before the slider while Z is held (the loop-jump case): the held key must not press the
/// head (it times out missed), yet it counts as held, so the slider tracks and the follow circle turns
/// on at the slider's start, exactly as it would have without the seek. The circle before the seek point
/// stays skipped.
#[test]
fn a_key_held_through_a_seek_tracks_the_slider_without_pressing_its_head() {
    let (map, plan) = fixture();
    let mut h = Harness::new(map, plan);
    h.input.z = true;
    h.seek(1900.0);
    assert!(h.play.judge().is_skipped(0) && !h.play.judge().is_skipped(1), "the earlier circle stays skipped, the slider is fresh");
    h.run_to(2200.0, |_| true);
    assert_eq!(h.play.judge().slider_nested_result(1, 0).unwrap().0, HitResult::Miss, "held through the seek: no press on the head");
    let follow = h.play.follow_events(1).unwrap();
    assert!(matches!(follow.first(), Some(FollowEvent::Press(t)) if *t >= 2000.0 && *t <= 2012.0), "the follow circle turns on at the slider start: {follow:?}");
    assert!(!shots(&h.sounds).contains(&(1, 2000.0)), "no head sound: {:?}", shots(&h.sounds));
}

/// Seek to before a spinner while Z is held: spinning needs the button held, not a press, so the held
/// key spins from the spinner's start without ever pressing anything.
#[test]
fn a_key_held_through_a_seek_spins_a_spinner() {
    const SPINNER: &[u8] = b"osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,2000,8,0,5000\n";
    let map = Arc::new(load_playable(SPINNER, &Mods::none()).unwrap());
    let mut play = PlayMode::new(map);
    let mut feeder = Feeder::new();
    let mut input = InputFrame { cursor: [256.0, 192.0], mouse_seen: true, z: true, ..Default::default() };
    play.seek_holding(1500.0, true, false);
    feeder.reset();
    feeder.frame(&mut play, &input, 2000.0);
    assert!(play.judge().spinner_view(0).unwrap().spinning, "held through the seek: the spinner spins");
    feeder.frame(&mut play, &input, 2500.0);
    assert!(play.judge().spinner_view(0).unwrap().spinning);
    input.z = false;
    feeder.frame(&mut play, &input, 2600.0);
    assert!(!play.judge().spinner_view(0).unwrap().spinning, "released: no longer spinning");
}

/// The AR/CS rebuild path (`practice::fresh_play` with the held buttons): the same held-through behavior
/// as a seek - no press on the head, tracking on - and the object before the rebuild point stays skipped.
#[test]
fn a_rebuilt_play_keeps_a_held_button_held_not_pressed() {
    let (map, _) = fixture();
    let mut play = osu_app::practice::fresh_play(map, None, 1900.0, 1.0, (false, Default::default()), None, Some((true, false)));
    let mut feeder = Feeder::new();
    let mut input = InputFrame { cursor: [100.0, 200.0], mouse_seen: true, z: true, ..Default::default() };
    for t in [1904.0, 2000.0, 2050.0] {
        input.cursor = cursor_at(t);
        feeder.frame(&mut play, &input, t);
    }
    assert!(play.judge().is_skipped(0), "the object before the rebuild point stays skipped");
    assert_eq!(play.judge().slider_nested_result(1, 0), None, "no press on the head while held");
    assert_eq!(play.judge().slider_tracking(1), Some(true), "held: the slider tracks");
}
