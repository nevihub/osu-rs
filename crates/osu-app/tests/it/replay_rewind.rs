//! Rewinding a replay rebuilds the judge from the recorded input instead of a practice
//! reset/skip: earlier verdicts and sliders or spinners alive at the target stay, the history's
//! effects are not emitted again, and straight playback matches the rewind through a repeated
//! slider and a spinner. Practice seeks keep their reset/skip rule.

use std::fmt::Write as _;
use std::sync::Arc;
use osu_app::autoplay;
use osu_app::input::{InputFrame, Judging};
use osu_app::lazer_field::{FieldView, LazerField};
use osu_app::offscreen::Replay;
use osu_app::play::PlayMode;
use osu_app::sounds::plan::{self, PlanSettings, SkinLayers};
use osu_app::sounds::{SoundPlan, TimedSound};
use osu_core::{load_playable, HitObjectKind, Mods, NestedKind, PlayableBeatmap};
use osu_ui::NodeId;

const MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0\n100,100,2000,2,0,L|380:100,2,280\n256,192,5000,8,0,9000\n256,192,10000,1,0\n";
const HELD_SLIDER_MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n100,100,1000,2,0,L|380:100,1,280\n";

const REPEAT_AT: f64 = 2800.0;
const SPINNER_AT: f64 = 6400.0;

fn fixture() -> (Arc<PlayableBeatmap>, Vec<osu_judge::ReplayFrame>) {
    let map = Arc::new(load_playable(MAP.as_bytes(), &Mods::none()).unwrap());
    let HitObjectKind::Slider(slider) = &map.objects[1].kind else { panic!("object 1 is the slider") };
    assert!(slider.nested.iter().any(|n| n.kind == NestedKind::Repeat), "the slider repeats");
    assert_eq!(map.objects[1].start_time, 2000.0);
    assert!(map.objects[1].end_time > 3000.0, "the repeat is inside the slider: end {}", map.objects[1].end_time);
    let HitObjectKind::Spinner(_) = &map.objects[2].kind else { panic!("object 2 is the spinner") };
    assert_eq!((map.objects[2].start_time, map.objects[2].end_time), (5000.0, 9000.0));
    let frames = autoplay::perfect_frames(&map);
    assert!(!frames.is_empty());
    (map, frames)
}

fn input_of(f: &osu_judge::ReplayFrame) -> InputFrame {
    Replay::input_of(f)
}

fn sound_plan(map: &PlayableBeatmap) -> Arc<SoundPlan> {
    Arc::new(plan::build(map, &SkinLayers::default(), PlanSettings { hitsound: 0.8, effect: 0.9, positional: 0.2, always_play_first_combo_break: true }).unwrap())
}

/// All observable judge/play state after playback, so a straight play and a rewound one can be
/// compared exactly (verdicts, nested part times, follow events, spinner view, stats and history).
fn state(play: &PlayMode, map: &PlayableBeatmap) -> String {
    let mut out = String::new();
    writeln!(out, "stats {:?}", play.stats(f64::INFINITY)).unwrap();
    writeln!(out, "summary {:?}", play.snapshot()).unwrap();
    writeln!(out, "judge now {:?} health {:?} score {:?}", play.judge().now(), play.judge().health(), play.judge().score()).unwrap();
    writeln!(out, "played {:?}", play.played_judgements()).unwrap();
    for (i, o) in map.objects.iter().enumerate() {
        writeln!(out, "object {i} skipped {} result {:?} slider {:?}", play.judge().is_skipped(i), play.result(i), play.slider_result(i)).unwrap();
        match &o.kind {
            HitObjectKind::Slider(s) => {
                for (k, n) in s.nested.iter().enumerate() {
                    writeln!(out, "nested {i}.{k} look {:?} raw {:?}", play.nested(i, k, n.start_time), play.judge().slider_nested_result(i, k)).unwrap();
                }
                writeln!(out, "follow {i} {:?}", play.follow_events(i)).unwrap();
            }
            HitObjectKind::Spinner(sp) => {
                for k in 0..sp.ticks.len() {
                    writeln!(out, "spinner tick {i}.{k} {:?}", play.judge().spinner_tick_result(i, k)).unwrap();
                }
            }
            HitObjectKind::Circle => {}
        }
        writeln!(out, "spinner look {i} {:?}", play.spinner(i)).unwrap();
    }
    out
}

fn assert_only_active_loops(play: &mut PlayMode, object: u32, when: &str) {
    let mut sounds: Vec<TimedSound> = Vec::new();
    play.take_sounds(&mut sounds);
    assert!(!sounds.is_empty(), "{when}: restart the active loop");
    for s in &sounds {
        assert!(matches!(s.event, osu_app::sounds::SoundEvent::LoopStart { key, .. } if key.object == object), "{when}: stale sound {s:?}");
    }
    let mut field = Vec::new();
    play.take_field_judgements(&mut field);
    assert!(field.is_empty(), "{when}: rebuilt history must not queue playfield judgements: {}", field.len());
    let mut hud = Vec::new();
    play.take_hud_judgements(&mut hud);
    assert!(hud.is_empty(), "{when}: rebuilt history must not queue HUD judgements: {}", hud.len());
    let mut blocked = Vec::new();
    play.take_blocked(&mut blocked);
    assert!(blocked.is_empty(), "{when}: rebuilt history must not queue blocked presses: {blocked:?}");
}

fn field_at(field: &mut LazerField, play: &mut PlayMode, map: &Arc<PlayableBeatmap>, t: f64) {
    field.update(play, &FieldView {
        map,
        mesh_id_base: 0,
        t,
        window: [1280.0, 720.0],
        origin: [0.0, 0.0],
        cursor: [100.0, 100.0],
        left: true,
        right: false,
        in_break: false,
    });
}

/// `(scale.x, scale.y, alpha)` of the one live Argon follow circle.
fn follow_circle_state(field: &LazerField) -> (f32, f32, f32) {
    let tree = field.tree();
    let mut found = Vec::new();
    for i in 0..tree.slot_count() as u32 {
        let node = tree.node(NodeId(i));
        if node.type_name == Some("ArgonFollowCircle") && node.parent.is_some() {
            found.push((node.scale.x, node.scale.y, node.alpha));
        }
    }
    assert_eq!(found.len(), 1, "one Argon follow circle on the field");
    found[0]
}

#[test]
fn take_until_rewind_matches_straight_playback_through_slider_repeat_and_spinner() {
    let (map, frames) = fixture();
    let plan = sound_plan(&map);

    // Straight playback, with the sounds it makes.
    let mut straight = PlayMode::new(Arc::clone(&map)).with_sounds(Arc::clone(&plan));
    straight.set_field_feed(true);
    straight.set_hud_feed(true);
    let mut straight_replay = Replay::from_frames(&map, &frames);
    let mut straight_sounds: Vec<TimedSound> = Vec::new();
    while let Some(f) = straight_replay.take_until(f64::INFINITY) {
        straight.frame(f.time, &input_of(&f));
        let mut out = Vec::new();
        straight.take_sounds(&mut out);
        straight_sounds.extend(out);
    }
    let want = state(&straight, &map);
    assert!(straight_sounds.iter().any(|s| s.time > SPINNER_AT), "the straight play makes sounds after the spinner rewind point");

    // Play past the repeated slider, rewind into it, play past the spinner, rewind into it, finish.
    let mut play = PlayMode::new(Arc::clone(&map)).with_sounds(Arc::clone(&plan));
    play.set_field_feed(true);
    play.set_hud_feed(true);
    let mut replay = Replay::from_frames(&map, &frames);
    let feed_until = |replay: &mut Replay, play: &mut PlayMode, until: f64| {
        while let Some(f) = replay.take_until(until) {
            play.frame(f.time, &input_of(&f));
        }
    };
    feed_until(&mut replay, &mut play, 4500.0);
    replay.seek_play(REPEAT_AT, &mut play);
    assert_only_active_loops(&mut play, 1, "rewind into the repeated slider");
    assert!(play.judge().object_result(0).is_some(), "the earlier circle's verdict is kept");
    assert!(!play.judge().is_skipped(1), "the active slider is not skipped");
    assert!(play.judge().slider_nested_result(1, 0).is_some(), "the slider head verdict is kept");
    let HitObjectKind::Slider(slider) = &map.objects[1].kind else { unreachable!() };
    let repeat = slider.nested.iter().position(|n| n.kind == NestedKind::Repeat).expect("a repeat");
    assert!(play.judge().object_result(1).is_none(), "the slider is still active at {REPEAT_AT}");
    assert!(play.judge().slider_nested_result(1, repeat).is_none(), "the repeat is still ahead at {REPEAT_AT}");

    feed_until(&mut replay, &mut play, 9600.0);
    replay.seek_play(SPINNER_AT, &mut play);
    assert_only_active_loops(&mut play, 2, "rewind into the spinner");
    assert!(play.judge().object_result(1).is_some(), "the completed repeated slider verdict is kept");
    assert!(!play.judge().is_skipped(2), "the active spinner is not skipped");
    assert!(play.judge().object_result(2).is_none(), "the spinner is still active at {SPINNER_AT}");
    let view = play.judge().spinner_view(2).expect("the spinner view");
    assert!(view.total_rotation > 0.0 && view.progress > 0.0, "the spinner's rotation up to {SPINNER_AT} is kept: {view:?}");

    let mut after: Vec<TimedSound> = Vec::new();
    while let Some(f) = replay.take_until(f64::INFINITY) {
        play.frame(f.time, &input_of(&f));
        let mut out = Vec::new();
        play.take_sounds(&mut out);
        after.extend(out);
    }
    assert_eq!(state(&play, &map), want, "rewinding and replaying ends in the straight play's state");
    let expected_sounds: Vec<TimedSound> = straight_sounds.into_iter().filter(|s| s.time > SPINNER_AT).collect();
    assert_eq!(after, expected_sounds, "after the rewind only new sounds are emitted (no historical duplicates)");
}

#[test]
fn advance_rewind_matches_straight_playback_through_slider_repeat_and_spinner() {
    const STEP: f64 = 16.0;
    let (map, frames) = fixture();
    let plan = sound_plan(&map);
    let lead_in = map.objects[0].start_time - 2000.0;
    let grid = |t: f64| lead_in + ((t - lead_in) / STEP).floor() * STEP;
    let (repeat_at, spinner_at) = (grid(REPEAT_AT), grid(SPINNER_AT));
    assert!(repeat_at > 2000.0 && repeat_at < 3000.0, "repeat_at {repeat_at} is inside the slider before its repeat");
    assert!(spinner_at > 5000.0 && spinner_at < 9000.0, "spinner_at {spinner_at} is inside the spinner");
    let end = 11000.0;

    let mut straight = PlayMode::new(Arc::clone(&map)).with_sounds(Arc::clone(&plan));
    let mut straight_replay = Replay::from_frames(&map, &frames);
    let mut t = lead_in;
    while t <= end {
        straight_replay.advance(t, |f| straight.frame(f.time, &input_of(f)));
        t += STEP;
    }
    let want = state(&straight, &map);

    let mut play = PlayMode::new(Arc::clone(&map)).with_sounds(plan);
    let mut replay = Replay::from_frames(&map, &frames);
    let mut t = lead_in;
    while t <= 4500.0 {
        replay.advance(t, |f| play.frame(f.time, &input_of(f)));
        t += STEP;
    }
    replay.seek_play(repeat_at, &mut play);
    assert_only_active_loops(&mut play, 1, "advance rewind into the repeated slider");
    assert!(play.judge().object_result(0).is_some(), "the earlier circle's verdict is kept");
    assert!(!play.judge().is_skipped(1) && play.judge().object_result(1).is_none(), "the repeated slider is active, not skipped");
    let mut t = repeat_at + STEP;
    while t <= 9600.0 {
        replay.advance(t, |f| play.frame(f.time, &input_of(f)));
        t += STEP;
    }
    replay.seek_play(spinner_at, &mut play);
    assert_only_active_loops(&mut play, 2, "advance rewind into the spinner");
    assert!(play.judge().object_result(1).is_some(), "the repeated slider verdict is kept");
    assert!(!play.judge().is_skipped(2) && play.judge().object_result(2).is_none(), "the spinner is active, not skipped");
    let view = play.judge().spinner_view(2).expect("the spinner view");
    assert!(view.total_rotation > 0.0 && view.progress > 0.0, "the spinner's rotation is kept: {view:?}");
    let mut t = spinner_at + STEP;
    while t <= end {
        replay.advance(t, |f| play.frame(f.time, &input_of(f)));
        t += STEP;
    }
    assert_eq!(state(&play, &map), want, "advance rewind and replay ends in the straight play's state");
}

/// Rewinding into a held single-span slider restores its hit head on the rebuilt playfield: with
/// snaking out, the body shows only the part from the current position to the end instead of the
/// whole path, and the rebuilt history neither queues judgements nor sounds nor shows a past
/// judgement.
#[test]
fn rewind_into_held_single_span_slider_restores_head_state_without_past_effects() {
    let map = Arc::new(load_playable(HELD_SLIDER_MAP.as_bytes(), &Mods::none()).unwrap());
    let HitObjectKind::Slider(slider) = &map.objects[0].kind else { panic!("object 0 is the slider") };
    assert_eq!(slider.span_count(), 1, "the slider has one span");
    let (start, end) = (map.objects[0].start_time, map.objects[0].end_time);
    let mid = start + (end - start) * 0.5;
    let frames = autoplay::perfect_frames(&map);
    let plan = sound_plan(&map);
    let mut play = PlayMode::new(Arc::clone(&map)).with_sounds(plan);
    play.set_field_feed(true);
    play.set_hud_feed(true);
    let mut replay = Replay::from_frames(&map, &frames);
    replay.seek_play(mid, &mut play);
    assert!(play.judge().slider_nested_result(0, 0).is_some_and(|(r, _)| r.is_hit()), "the held slider's head was hit before the target");
    assert!(play.judge().object_result(0).is_none(), "the slider is still active at the target");
    assert_only_active_loops(&mut play, 0, "rewind into the held single-span slider");

    let Some(assets) = osu_app::skin::asset_dir() else {
        skipped!("lazer's extracted resources are missing");
        return;
    };
    let mut field = LazerField::load(&assets).expect("lazer's playfield fonts and textures");
    field.begin_play();
    field.update(&mut play, &FieldView {
        map: &map,
        mesh_id_base: 0,
        t: mid,
        window: [1280.0, 720.0],
        origin: [0.0, 0.0],
        cursor: [100.0, 100.0],
        left: true,
        right: false,
        in_break: false,
    });
    assert_eq!(field.applied(), 0, "restoring the rebuilt history applies no new judgements");
    let tree = field.tree();
    let (mut shown_judgements, mut ranges) = (0, Vec::new());
    for i in 0..tree.slot_count() as u32 {
        let id = NodeId(i);
        let node = tree.node(id);
        if node.type_name == Some("DrawableOsuJudgement") && node.parent.is_some() {
            shown_judgements += 1;
        }
        if node.type_name == Some("DrawableSliderPath")
            && let Some(path) = tree.path(id)
        {
            ranges.push(path.range);
        }
    }
    assert_eq!(shown_judgements, 0, "a past judgement is not shown after the seek");
    assert_eq!(ranges.len(), 1, "the active slider has one body path");
    let want = ((mid - start) / (end - start)) as f32;
    let [range_start, range_end] = ranges[0];
    assert!((range_start - want).abs() < 1e-3, "snaking out keeps the remaining part of the slider: range starts at {range_start}, want {want} (full path before the fix)");
    assert!((range_end - 1.0).abs() < 1e-3, "the body reaches the slider end: range ends at {range_end}");
}

/// A replay seek into a slider whose head was hit restores the follow-circle tracking transition
/// at its original time: at the target the circle is at the same stage of its press animation as
/// straight playback, while the rebuilt history still emits no HUD or sound effects.
#[test]
fn replay_seek_restores_follow_circle_tracking_animation_at_the_original_time() {
    const STEP: f64 = 16.0;
    let map = Arc::new(load_playable(HELD_SLIDER_MAP.as_bytes(), &Mods::none()).unwrap());
    let frames = autoplay::perfect_frames(&map);
    let lead_in = map.objects[0].start_time - 2000.0;
    let start = map.objects[0].start_time;
    let target = lead_in + ((start + 112.0 - lead_in) / STEP).floor() * STEP;
    assert!(target > start && target < start + 300.0, "target {target} is mid-way through the 300 ms press animation");
    let Some(assets) = osu_app::skin::asset_dir() else {
        skipped!("lazer's extracted resources are missing");
        return;
    };

    // Straight playback: the follow circle's press animation is partway through at `target`.
    let mut straight = PlayMode::new(Arc::clone(&map));
    straight.set_field_feed(true);
    let mut straight_field = LazerField::load(&assets).expect("lazer's playfield fonts and textures");
    straight_field.begin_play();
    let mut straight_replay = Replay::from_frames(&map, &frames);
    let mut t = lead_in;
    while t <= target + 1e-9 {
        straight_replay.advance(t, |f| straight.frame(f.time, &input_of(f)));
        field_at(&mut straight_field, &mut straight, &map, t);
        t += STEP;
    }
    let want = follow_circle_state(&straight_field);
    assert!(want.2 > 0.01 && want.2 < 0.999, "straight playback is mid press-fade at {target}: {want:?}");
    assert!(want.0 > 1.01 && want.0 < 2.39, "straight playback is mid press-scale at {target}: {want:?}");

    // Play past the target, then seek back: the rebuilt field must restore the original tracking
    // transition time instead of starting the press animation at the seek target.
    let plan = sound_plan(&map);
    let mut seek = PlayMode::new(Arc::clone(&map)).with_sounds(plan);
    seek.set_field_feed(true);
    seek.set_hud_feed(true);
    let mut seek_replay = Replay::from_frames(&map, &frames);
    let mut t = lead_in;
    while t <= target + 400.0 {
        seek_replay.advance(t, |f| seek.frame(f.time, &input_of(f)));
        t += STEP;
    }
    seek_replay.seek_play(target, &mut seek);
    assert_only_active_loops(&mut seek, 0, "replay seek into the tracking slider");
    let mut seek_field = LazerField::load(&assets).expect("lazer's playfield fonts and textures");
    seek_field.begin_play();
    field_at(&mut seek_field, &mut seek, &map, target);
    assert_eq!(seek_field.applied(), 0, "restoring the rebuilt history applies no new judgements");
    let tree = seek_field.tree();
    let shown_judgements = (0..tree.slot_count() as u32).filter(|&i| {
        let node = tree.node(NodeId(i));
        node.type_name == Some("DrawableOsuJudgement") && node.parent.is_some()
    }).count();
    assert_eq!(shown_judgements, 0, "a past judgement is not shown after the seek");
    let got = follow_circle_state(&seek_field);
    assert!(
        (got.0 - want.0).abs() < 1e-3 && (got.1 - want.1).abs() < 1e-3 && (got.2 - want.2).abs() < 1e-3,
        "the sought follow circle is at the straight play's animation stage at {target}: got {got:?}, want {want:?}"
    );
}

#[test]
fn seek_practice_still_resets_and_skips_objects_before_the_jump() {
    let (map, frames) = fixture();
    let mut replay = Replay::from_frames(&map, &frames);
    let mut play = PlayMode::new(Arc::clone(&map));
    replay.seek_practice(REPEAT_AT, &mut play);
    assert!(play.judge().is_skipped(0), "the earlier circle is skipped");
    assert!(play.judge().is_skipped(1), "the slider starting before the jump is skipped");
    assert!(!play.judge().is_skipped(2), "the later spinner is fresh");
    assert_eq!(play.judge().now(), REPEAT_AT);
    assert!(play.judge().object_result(0).is_none());
}
