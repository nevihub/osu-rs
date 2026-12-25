//! Presentation=Lazer with the Argon skin draws lazer's playfield in a play; Stable presentation, file skins and Hidden keep the
//! legacy painter. Seek and retry give the playfield a fresh play at that time has.
//!
//! Needs lazer's extracted resources (`.assets/lazer`, or `OSU_RS_ASSETS`) and the reference maps.

use osu_app::cursor::Trail;
use osu_app::frame::compose;
use osu_app::hud::{HudInfo, PracticeView};
use osu_app::input::{InputFrame, Judging};
use osu_app::lazer_field::{choose, FieldView, LazerField};
use osu_app::legacy::overlay::{KeyOverlay, ModList};
use osu_app::offscreen::Replay;
use osu_app::play::PlayMode;
use osu_app::playfield::{DrawCtx, Playfield};
use osu_app::settings::Presentation;
use osu_app::skin::Assets;
use osu_core::{load_playable, Mods, PlayableBeatmap};
use osu_lazer::argon::SkinKind;
use osu_lazer::playfield::capture::object_lines;
use osu_render::Scene;
use std::collections::HashMap;
use std::sync::Arc;

fn assets() -> std::path::PathBuf {
    osu_app::skin::asset_dir().expect("lazer's extracted resources: set OSU_RS_ASSETS to the .assets/lazer folder")
}

fn load(map: &str) -> Arc<PlayableBeatmap> {
    let bytes = std::fs::read(crate::common::manifest_dir().join(format!("../../reference/maps/{map}.osu"))).expect("reference map");
    Arc::new(load_playable(&bytes, &Mods::none()).expect("map"))
}

fn info(t: f64, window: [f32; 2]) -> HudInfo {
    HudInfo {
        fail_ms: None,
        time_ms: t,
        rate: 1.0,
        paused: false,
        fps: 240.0,
        frame_ms: 4.2,
        window,
        offset_ms: 0.0,
        offset_age_ms: None,
        auto: false,
        debug: false,
        practice: PracticeView::default(),
        keys: KeyOverlay::new(),
        mods: ModList::default(),
        board: None,
    }
}

const WINDOW: [f32; 2] = [1280.0, 720.0];

fn field_at(f: &mut LazerField, play: &mut PlayMode, map: &Arc<PlayableBeatmap>, t: f64) {
    f.update(play, &FieldView { map, mesh_id_base: 0, t, window: WINDOW, origin: [0.0, 0.0], cursor: [256.0, 192.0], left: false, right: false, in_break: false });
}

/// The hit object subtrees of the field's tree, as the oracle dump has them.
fn dump(f: &LazerField) -> Vec<String> {
    object_lines(f.tree(), &mut HashMap::new(), None)
}

/// Plays `map` with the perfect autoplay up to map time `to` in steps of `step` ms; the field is fed each frame.
fn autoplay(map: &Arc<PlayableBeatmap>, play: &mut PlayMode, field: &mut LazerField, replay: &mut Replay, from: f64, to: f64, step: f64) {
    let mut t = from;
    while t <= to {
        replay.advance(t, |f| play.frame(f.time, &Replay::input_of(f)));
        field_at(field, play, map, t);
        t += step;
    }
}

#[test]
fn the_skin_the_presentation_and_hidden_choose_the_playfield() {
    assert!(choose(Presentation::Lazer, false, Some("argon")));
    assert!(!choose(Presentation::Stable, false, Some("argon")), "Stable keeps the legacy painter");
    assert!(choose(Presentation::Lazer, true, Some("argon")), "a loaded file skin builds lazer's legacy pieces");
    assert!(!choose(Presentation::Stable, true, None), "Stable keeps the legacy painter with a file skin too");
}

/// The Triangles skin builds lazer's playfield with the Triangles pieces: its tree is not the Argon one.
#[test]
fn the_triangles_skin_builds_the_triangles_playfield() {
    let map = load("linear");
    let t = map.objects[0].start_time;
    let mut dumps = Vec::new();
    for kind in [SkinKind::Argon, SkinKind::Triangles] {
        let mut field = LazerField::load(&assets()).expect("lazer's playfield fonts and textures");
        field.set_skin(kind);
        field.begin_play();
        let mut play = PlayMode::new(Arc::clone(&map));
        play.frame(t - 400.0, &InputFrame::default());
        field_at(&mut field, &mut play, &map, t - 400.0);
        assert!(field.is_built());
        dumps.push(dump(&field));
    }
    assert!(!dumps[1].is_empty());
    assert_ne!(dumps[0], dumps[1], "the Triangles pieces differ from the Argon ones");
}

/// A Lazer play builds lazer's playfield and draws it; without it (Stable) the legacy painter draws, as before.
#[test]
fn a_lazer_play_builds_lazer_playfield_and_a_stable_play_the_old_one() {
    let map = load("repeat_sliders");
    let mut pf = Playfield::new((*map).clone());
    let mut play = PlayMode::new(Arc::clone(&map));
    let assets_none = Assets::default();
    let trail = Trail::new();
    let mut field = LazerField::load(&assets()).expect("lazer's playfield fonts and textures");
    field.begin_play();
    assert!(!field.is_built(), "nothing is built before the first frame");
    let (mut lazer_scene, mut stable_scene, mut unbuilt_scene) = (Scene::new(), Scene::new(), Scene::new());
    let mut unbuilt = LazerField::load(&assets()).expect("second copy");
    let t0 = map.objects[0].start_time;
    for i in 0..120 {
        let t = t0 - 500.0 + f64::from(i) * 25.0;
        let input = InputFrame { cursor: [256.0, 192.0], mouse_seen: true, ..InputFrame::default() };
        play.frame(t, &input);
        field_at(&mut field, &mut play, &map, t);
        let hi = info(t, WINDOW);
        let ctx = DrawCtx { assets: &assets_none, judge: &play, legacy: None };
        compose(&mut lazer_scene, &mut pf, t, &input, &trail, &hi, &ctx, None, Some(&mut field));
        compose(&mut stable_scene, &mut pf, t, &input, &trail, &hi, &ctx, None, None);
        // a playfield that is not built draws nothing and the legacy painter stays
        compose(&mut unbuilt_scene, &mut pf, t, &input, &trail, &hi, &ctx, None, Some(&mut unbuilt));
    }
    assert!(field.is_built());
    assert_eq!(field.builds(), 1);
    assert!(!unbuilt.is_built());
    assert_eq!(stable_scene.len(), unbuilt_scene.len(), "without lazer's playfield the legacy painter draws");
    assert_ne!(lazer_scene.len(), stable_scene.len(), "lazer's playfield replaces the legacy painter");
    let nodes = field.tree().node_count();
    assert!(nodes > 100, "lazer's objects are trees of nodes, got {nodes}");
    println!("lazer scene {} commands, legacy scene {} commands, {nodes} nodes", lazer_scene.len(), stable_scene.len());
}

/// Every judgement the judge raises reaches the playfield once, in autoplay as with no input at all.
#[test]
fn the_playfield_gets_every_judgement_the_judge_makes() {
    let map = load("repeat_sliders");
    let end = map.objects.iter().map(|o| o.end_time).fold(0.0, f64::max) + 1000.0;
    let first = map.objects[0].start_time - 2000.0;
    for auto in [true, false] {
        let mut play = PlayMode::new(Arc::clone(&map));
        play.set_hud_feed(true);
        let mut field = LazerField::load(&assets()).expect("lazer's playfield fonts and textures");
        field.begin_play();
        let mut replay = osu_app::autoplay::replay(&map);
        let mut t = first;
        let mut kept = Vec::new();
        while t <= end {
            if auto {
                replay.advance(t, |f| play.frame(f.time, &Replay::input_of(f)));
            } else {
                play.frame(t, &InputFrame::default());
            }
            field_at(&mut field, &mut play, &map, t);
            play.take_hud_judgements(&mut kept);
            t += 16.0;
        }
        assert!(!kept.is_empty());
        assert_eq!(field.applied() as usize, kept.len(), "autoplay={auto}: the judge raised {} judgements", kept.len());
        let state = play.hud_state(end);
        println!("autoplay={auto}: {} judgements, combo {}, misses {}", kept.len(), state.combo, state.miss_count);
        if auto {
            assert_eq!(state.miss_count, 0, "autoplay misses nothing");
        } else {
            assert_eq!(state.miss_count as usize, map.objects.len(), "no input misses every object");
        }
    }
}

/// After a seek or an instant restart the playfield is the one a fresh play at that time builds, and goes on as it does.
#[test]
fn seek_and_retry_give_the_tree_of_a_fresh_play_at_that_time() {
    let map = load("repeat_sliders");
    let first = map.objects[0].start_time - 2000.0;
    let mut field = LazerField::load(&assets()).expect("lazer's playfield fonts and textures");
    field.begin_play();
    let mut play = PlayMode::new(Arc::clone(&map));
    let mut replay = osu_app::autoplay::replay(&map);
    autoplay(&map, &mut play, &mut field, &mut replay, first, 4200.0, 16.0);
    assert_eq!(field.builds(), 1);
    let before = dump(&field);
    assert!(!before.is_empty());

    // seek back, then forward, as the practice keys do: the judge forgets, the field is built again
    for target in [1500.0, 3000.0, 800.0] {
        play.seek(target);
        replay.seek_to(target);
        field_at(&mut field, &mut play, &map, target);

        let mut fresh_play = PlayMode::new(Arc::clone(&map));
        fresh_play.seek(target);
        let mut fresh = LazerField::load(&assets()).expect("fresh field");
        fresh.begin_play();
        field_at(&mut fresh, &mut fresh_play, &map, target);
        let (a, b) = (dump(&field), dump(&fresh));
        assert!(!a.is_empty(), "seek to {target}: objects are on show");
        assert_eq!(a, b, "seek to {target}: the tree of a fresh play");

        // and both go on alike with the same autoplay input
        let mut fresh_replay = osu_app::autoplay::replay(&map);
        fresh_replay.seek_to(target);
        let mut t = target + 16.0;
        for _ in 0..40 {
            replay.advance(t, |f| play.frame(f.time, &Replay::input_of(f)));
            fresh_replay.advance(t, |f| fresh_play.frame(f.time, &Replay::input_of(f)));
            // the judgement pieces draw from lazer's shared RNG.Random: both fields see the same numbers
            osu_lazer::rng::reseed(t as i32);
            field_at(&mut field, &mut play, &map, t);
            osu_lazer::rng::reseed(t as i32);
            field_at(&mut fresh, &mut fresh_play, &map, t);
            t += 16.0;
        }
        let (a, b) = (dump(&field), dump(&fresh));
        assert!(a.len() > 20, "{target} + 640 ms: objects are on show ({} lines)", a.len());
        assert_eq!(a, b, "{target} + 640 ms: the same after going on");
    }
    assert_eq!(field.builds(), 4, "one build at the start and one per seek");

    // instant restart (the judge's reset)
    play.reset();
    replay.seek_to(first);
    field_at(&mut field, &mut play, &map, first);
    let mut fresh_play = PlayMode::new(Arc::clone(&map));
    let mut fresh = LazerField::load(&assets()).expect("fresh field");
    fresh.begin_play();
    field_at(&mut fresh, &mut fresh_play, &map, first);
    assert_eq!(dump(&field), dump(&fresh), "retry: the tree of a fresh play");
    // the lead-in shows nothing yet: go on to the first objects
    let mut fresh_replay = osu_app::autoplay::replay(&map);
    fresh_replay.seek_to(first);
    let mut t = first;
    for _ in 0..140 {
        t += 16.0;
        replay.advance(t, |f| play.frame(f.time, &Replay::input_of(f)));
        fresh_replay.advance(t, |f| fresh_play.frame(f.time, &Replay::input_of(f)));
        osu_lazer::rng::reseed(t as i32);
        field_at(&mut field, &mut play, &map, t);
        osu_lazer::rng::reseed(t as i32);
        field_at(&mut fresh, &mut fresh_play, &map, t);
    }
    let (a, b) = (dump(&field), dump(&fresh));
    assert!(a.len() > 20, "retry + 2240 ms: objects are on show ({} lines)", a.len());
    assert_eq!(a, b, "retry: the same after going on");
    assert_eq!(field.builds(), 5);
}

/// A seek or a restart keeps the map's prepared sliders; another map (what mods and difficulty overrides make), skin or sample
/// table prepares them again, and the field is then the one a fresh play builds.
#[test]
fn a_rebuilt_field_reuses_the_prep_of_the_same_map_and_look_only() {
    let map = load("repeat_sliders");
    let at = map.objects[0].start_time;
    let bytes = std::fs::read(crate::common::manifest_dir().join("../../reference/maps/repeat_sliders.osu")).expect("reference map");
    let mut hard_rock = Mods::none();
    hard_rock.hard_rock = true;
    let mut small = Mods::none();
    small.overrides.cs = Some(7.0);
    let mut field = LazerField::load(&assets()).expect("lazer's playfield fonts and textures");
    field.begin_play();
    let mut play = PlayMode::new(Arc::clone(&map));
    play.seek(at);
    field_at(&mut field, &mut play, &map, at);
    let prep = |f: &LazerField| Arc::clone(f.playfield().expect("built").prep());
    let first = prep(&field);
    play.seek(at + 100.0);
    field_at(&mut field, &mut play, &map, at + 100.0);
    assert!(Arc::ptr_eq(&first, &prep(&field)), "a seek keeps it");
    play.reset();
    play.seek(at);
    field_at(&mut field, &mut play, &map, at);
    assert!(Arc::ptr_eq(&first, &prep(&field)), "a restart keeps it");

    // the same play goes on with another map object: equal content, Hard Rock, a circle size override
    for mods in [Mods::none(), hard_rock, small] {
        let last = prep(&field);
        let other = Arc::new(load_playable(&bytes, &mods).expect("map"));
        let mut play = PlayMode::new(Arc::clone(&other));
        play.seek(at);
        field_at(&mut field, &mut play, &other, at);
        assert!(!Arc::ptr_eq(&last, &prep(&field)), "another map prepares its own");
        let mut fresh = LazerField::load(&assets()).expect("fresh field");
        fresh.begin_play();
        let mut fresh_play = PlayMode::new(Arc::clone(&other));
        fresh_play.seek(at);
        field_at(&mut fresh, &mut fresh_play, &other, at);
        assert!(!dump(&field).is_empty());
        assert_eq!(dump(&field), dump(&fresh), "the tree of a fresh play");
    }

    play.seek(at);
    field_at(&mut field, &mut play, &map, at);
    let mut last = prep(&field);
    type Change = fn(&mut LazerField);
    let changes: [(&str, Change); 2] = [("skin", |f| f.set_skin(SkinKind::Triangles)), ("sample lengths", |f| f.set_sample_lengths(Some(Arc::default())))];
    for (what, change) in changes {
        change(&mut field);
        play.seek(at);
        field_at(&mut field, &mut play, &map, at);
        let now = prep(&field);
        assert!(!Arc::ptr_eq(&last, &now), "another {what} prepares again");
        last = now;
    }
    // a new play starts from nothing
    field.begin_play();
    field_at(&mut field, &mut play, &map, at);
    assert!(!Arc::ptr_eq(&last, &prep(&field)));
}

/// A changed window size rescales the existing playfield in place (keeping live drawables and hit animations),
/// and a new play frees the old one.
#[test]
fn a_resize_rescales_in_place_and_a_new_play_frees_the_old_one() {
    let map = load("linear");
    let mut field = LazerField::load(&assets()).expect("lazer's playfield fonts and textures");
    field.begin_play();
    let mut play = PlayMode::new(Arc::clone(&map));
    let mut replay = osu_app::autoplay::replay(&map);
    let t_hit = map.objects[0].start_time;
    // Play through the first circle hit so its hit animation is active, then resize mid-animation
    let mut t = t_hit - 500.0;
    while t <= t_hit + 40.0 {
        replay.advance(t, |f| play.frame(f.time, &Replay::input_of(f)));
        field.update(&mut play, &FieldView { map: &map, mesh_id_base: 0, t, window: [1280.0, 720.0], origin: [0.0, 0.0], cursor: [256.0, 192.0], left: false, right: false, in_break: false });
        t += 16.0;
    }
    let before_resize = dump(&field);
    assert!(before_resize.iter().any(|l| l.contains("DrawableHitCircle")), "hit circle animation is visible before resize");
    field.update(&mut play, &FieldView { map: &map, mesh_id_base: 0, t: t + 16.0, window: [1920.0, 1080.0], origin: [0.0, 0.0], cursor: [256.0, 192.0], left: false, right: false, in_break: false });
    assert_eq!(field.builds(), 1, "resize must not rebuild the playfield");
    let after_resize = dump(&field);
    assert!(after_resize.iter().any(|l| l.contains("DrawableHitCircle")), "hit circle animation survives resize");
    // Verify the resized playfield geometry matches a fresh playfield built directly at 1920x1080
    let mut fresh = LazerField::load(&assets()).expect("fresh");
    fresh.begin_play();
    let mut fresh_play = PlayMode::new(Arc::clone(&map));
    let mut fresh_replay = osu_app::autoplay::replay(&map);
    let mut ft = t_hit - 500.0;
    while ft <= t_hit + 40.0 {
        fresh_replay.advance(ft, |f| fresh_play.frame(f.time, &Replay::input_of(f)));
        osu_lazer::rng::reseed(ft as i32);
        fresh.update(&mut fresh_play, &FieldView { map: &map, mesh_id_base: 0, t: ft, window: [1920.0, 1080.0], origin: [0.0, 0.0], cursor: [256.0, 192.0], left: false, right: false, in_break: false });
        ft += 16.0;
    }
    osu_lazer::rng::reseed((t + 16.0) as i32);
    fresh.update(&mut fresh_play, &FieldView { map: &map, mesh_id_base: 0, t: t + 16.0, window: [1920.0, 1080.0], origin: [0.0, 0.0], cursor: [256.0, 192.0], left: false, right: false, in_break: false });
    // Compare the first DrawableHitCircle quad between resized and fresh-at-1920x1080
    let circle_quad = |lines: &[String]| -> serde_json::Value {
        lines.iter().find_map(|l| {
            let v: serde_json::Value = serde_json::from_str(l).ok()?;
            (v["type"] == "DrawableHitCircle").then(|| v["quad"].clone())
        }).expect("DrawableHitCircle quad")
    };
    assert_eq!(circle_quad(&after_resize), circle_quad(&dump(&fresh)), "resized playfield matches fresh 1920x1080 geometry");
    let nodes = field.tree().node_count();
    field.begin_play();
    assert!(!field.is_built());
    assert!(field.tree().node_count() < nodes, "the old play's nodes are freed");
}

/// A resize that changes the aspect ratio (1366x768 to 884x561) rescales to the layout a fresh
/// playfield built at the new size has.
#[test]
fn a_resize_to_a_different_aspect_matches_a_fresh_playfield() {
    let map = load("linear");
    let mut field = LazerField::load(&assets()).expect("lazer's playfield fonts and textures");
    field.begin_play();
    let mut play = PlayMode::new(Arc::clone(&map));
    let mut replay = osu_app::autoplay::replay(&map);
    let t_hit = map.objects[0].start_time;
    let mut t = t_hit - 500.0;
    while t <= t_hit + 40.0 {
        replay.advance(t, |f| play.frame(f.time, &Replay::input_of(f)));
        field.update(&mut play, &FieldView { map: &map, mesh_id_base: 0, t, window: [1366.0, 768.0], origin: [0.0, 0.0], cursor: [256.0, 192.0], left: false, right: false, in_break: false });
        t += 16.0;
    }
    field.update(&mut play, &FieldView { map: &map, mesh_id_base: 0, t: t + 16.0, window: [884.0, 561.0], origin: [0.0, 0.0], cursor: [256.0, 192.0], left: false, right: false, in_break: false });
    assert_eq!(field.builds(), 1, "resize must not rebuild the playfield");
    let after_resize = dump(&field);
    let mut fresh = LazerField::load(&assets()).expect("fresh");
    fresh.begin_play();
    let mut fresh_play = PlayMode::new(Arc::clone(&map));
    let mut fresh_replay = osu_app::autoplay::replay(&map);
    let mut ft = t_hit - 500.0;
    while ft <= t_hit + 40.0 {
        fresh_replay.advance(ft, |f| fresh_play.frame(f.time, &Replay::input_of(f)));
        osu_lazer::rng::reseed(ft as i32);
        fresh.update(&mut fresh_play, &FieldView { map: &map, mesh_id_base: 0, t: ft, window: [884.0, 561.0], origin: [0.0, 0.0], cursor: [256.0, 192.0], left: false, right: false, in_break: false });
        ft += 16.0;
    }
    osu_lazer::rng::reseed((t + 16.0) as i32);
    fresh.update(&mut fresh_play, &FieldView { map: &map, mesh_id_base: 0, t: t + 16.0, window: [884.0, 561.0], origin: [0.0, 0.0], cursor: [256.0, 192.0], left: false, right: false, in_break: false });
    let circle_quad = |lines: &[String]| -> serde_json::Value {
        lines.iter().find_map(|l| {
            let v: serde_json::Value = serde_json::from_str(l).ok()?;
            (v["type"] == "DrawableHitCircle").then(|| v["quad"].clone())
        }).expect("DrawableHitCircle quad")
    };
    assert_eq!(circle_quad(&after_resize), circle_quad(&dump(&fresh)), "resized playfield matches fresh 884x561 geometry");
}

/// The circular pieces of the objects on show are round: every `Circle` node that is drawn has its corner radius (set in the
/// frame after its object was made).
#[test]
fn the_circles_on_show_are_round() {
    let map = load("repeat_sliders");
    let mut field = LazerField::load(&assets()).expect("lazer's playfield fonts and textures");
    field.begin_play();
    let mut play = PlayMode::new(Arc::clone(&map));
    let mut replay = osu_app::autoplay::replay(&map);
    autoplay(&map, &mut play, &mut field, &mut replay, map.objects[0].start_time - 2000.0, 1500.0, 16.0);
    let mut shown = 0;
    for l in dump(&field) {
        let v: serde_json::Value = serde_json::from_str(&l).expect("dump line");
        if v["type"] == "Circle" && v["alpha"].as_f64().is_some_and(|a| a > 0.5) {
            shown += 1;
            assert!(v["corner_radius"].as_f64().is_some_and(|r| r > 0.0), "a square circle piece: {}", v["path"]);
        }
    }
    assert!(shown > 3, "circle pieces are on show ({shown})");
}

/// Lowering the beatmap offset in a play moves map time back by a few ms with no rebuild (Minus, `nudge_beatmap_offset`): every
/// drawable of lazer's playfield (follow points, sliders, spinners) must take the earlier frame time instead of stopping.
#[test]
fn a_frame_time_a_few_ms_earlier_does_not_stop_the_field() {
    for name in ["repeat_sliders", "linear", "spinner_heavy"] {
        let map = load(name);
        let end = map.objects.iter().map(|o| o.end_time).fold(0.0, f64::max) + 500.0;
        let mut field = LazerField::load(&assets()).expect("lazer's playfield fonts and textures");
        field.begin_play();
        let mut play = PlayMode::new(Arc::clone(&map));
        let mut replay = osu_app::autoplay::replay(&map);
        let mut t = map.objects[0].start_time - 2000.0;
        let mut n = 0;
        while t <= end {
            replay.advance(t, |f| play.frame(f.time, &Replay::input_of(f)));
            field_at(&mut field, &mut play, &map, t);
            n += 1;
            if n % 7 == 0 {
                // the key press: the map time of the next frame is 5 ms earlier than this one
                field_at(&mut field, &mut play, &map, t - 5.0);
            }
            t += 16.0;
        }
        assert_eq!(field.builds(), 1, "{name}: no rebuild was needed");
    }
}

#[test]
fn after_a_backward_frame_the_field_comes_back_to_the_same_tree() {
    // follow points rebuild their waiting list on a rewind; the forward cursor must start again, or connections never come back
    for name in ["repeat_sliders", "linear"] {
        let map = load(name);
        let end = map.objects.iter().map(|o| o.end_time).fold(0.0, f64::max) + 500.0;
        let run = |back: bool| {
            let mut field = LazerField::load(&assets()).expect("lazer's playfield fonts and textures");
            field.begin_play();
            let mut play = PlayMode::new(Arc::clone(&map));
            let mut replay = osu_app::autoplay::replay(&map);
            let mut t = map.objects[0].start_time - 2000.0;
            let mut n = 0;
            let mut counts = Vec::new();
            while t <= end {
                replay.advance(t, |f| play.frame(f.time, &Replay::input_of(f)));
                field_at(&mut field, &mut play, &map, t);
                counts.push(field.tree().node_count());
                n += 1;
                if back && n % 7 == 0 {
                    field_at(&mut field, &mut play, &map, t - 5.0);
                }
                t += 16.0;
            }
            counts
        };
        let (plain, with_back) = (run(false), run(true));
        let differ = plain.iter().zip(&with_back).filter(|(a, b)| a != b).count();
        assert_eq!(differ, 0, "{name}: {differ} of {} frames have a different tree after backward frames", plain.len());
    }
}

/// A file skin (lazer's classic skin, read from its folder as the app reads it) builds lazer's legacy pieces: the tree has the legacy
/// types and is not the Argon one.
#[test]
fn a_file_skin_builds_the_legacy_playfield() {
    let Some(dir) = osu_app::legacy::classic_dir() else {
        skipped!("lazer's classic skin folder is not here");
        return;
    };
    let map = load("linear");
    let t = map.objects[0].start_time;
    let classic = || osu_skin::Skin::from_folder(&dir, osu_skin::SkinOptions { is_classic_default: true, ..Default::default() }).expect("classic skin");
    let mut field = LazerField::load(&assets()).expect("lazer's playfield fonts and textures");
    field.load_skin_stack("classic", osu_skin::SkinStack::new(classic(), None)).expect("the file skin's pictures");
    field.set_skin(SkinKind::Legacy);
    field.begin_play();
    let mut play = PlayMode::new(Arc::clone(&map));
    play.frame(t - 400.0, &InputFrame::default());
    field_at(&mut field, &mut play, &map, t - 400.0);
    assert!(field.is_built());
    let lines = dump(&field);
    assert!(lines.iter().any(|l| l.contains("LegacyMainCirclePiece") || l.contains("LegacyCirclePiece") || l.contains("SkinnableDrawable")), "legacy pieces: {lines:?}");
    let mut argon = LazerField::load(&assets()).expect("fields");
    argon.begin_play();
    let mut play = PlayMode::new(Arc::clone(&map));
    play.frame(t - 400.0, &InputFrame::default());
    field_at(&mut argon, &mut play, &map, t - 400.0);
    assert_ne!(lines, dump(&argon), "the file skin's pieces differ from the Argon ones");
}

/// lazer: SkinManager.AllSources is user skin, `DefaultClassicSkin`, then `TrianglesSkin`. A file skin with no cursor, cursortrail or spinner
/// picture, and no classic skin behind it, ends at the Triangles skin's default pieces: the play frame builds them instead of stopping.
#[test]
fn a_file_skin_without_cursor_trail_or_spinner_pictures_falls_back_to_the_default_pieces() {
    let dir = tempfile::tempdir().expect("temp folder");
    for name in ["hitcircle.png", "hitcircleoverlay.png"] {
        image::RgbaImage::from_pixel(128, 128, image::Rgba([200, 80, 80, 255])).save(dir.path().join(name)).expect("picture");
    }
    let map = load("spinner_heavy");
    let spinner_start = map.objects.iter().find(|o| matches!(o.kind, osu_core::HitObjectKind::Spinner(_))).map(|o| o.start_time).expect("a spinner");
    let user = osu_skin::Skin::from_folder(dir.path(), osu_skin::SkinOptions::default()).expect("skin folder");
    let mut field = LazerField::load(&assets()).expect("lazer's playfield fonts and textures");
    field.load_skin_stack("bare", osu_skin::SkinStack::new(user, None)).expect("a skin without those pictures is no longer refused");
    field.set_skin(SkinKind::Legacy);
    field.begin_play();
    let mut play = PlayMode::new(Arc::clone(&map));
    for t in [spinner_start - 400.0, spinner_start + 300.0] {
        play.frame(t, &InputFrame::default());
        field_at(&mut field, &mut play, &map, t);
    }
    assert!(field.is_built());
    let tree = field.tree();
    let names: Vec<&str> = (0..tree.slot_count() as u32).filter_map(|i| tree.node(osu_ui::NodeId(i)).type_name).collect();
    for want in ["DefaultCursor", "DefaultCursorTrail", "DefaultSpinner"] {
        assert!(names.contains(&want), "{want} is the fallback piece: {names:?}");
    }
    for not in ["LegacyCursor", "LegacyCursorTrail", "LegacyNewStyleSpinner", "LegacyOldStyleSpinner"] {
        assert!(!names.contains(&not), "{not} needs the skin's own picture");
    }
}

/// lazer: `BeatmapSkinProvidingContainer`: the map's own `hitcircle` answers before the user's skin's, only with `BeatmapSkins` on.
#[test]
fn a_maps_own_pictures_come_before_the_users_skin_when_beatmap_skins_are_on() {
    let dir = tempfile::tempdir().expect("temp folder");
    for name in ["hitcircle.png", "hitcircleoverlay.png"] {
        image::RgbaImage::from_pixel(128, 128, image::Rgba([200, 80, 80, 255])).save(dir.path().join(name)).expect("picture");
    }
    let map = load("linear");
    let t = map.objects[0].start_time;
    let osu = std::fs::read(crate::common::manifest_dir().join("../../reference/maps/linear.osu")).expect("reference map");
    let names = vec!["hitcircle.png".to_string(), "hitcircleoverlay.png".to_string(), "storyboard.png".to_string()];
    let read = |n: &str| {
        let mut out = std::io::Cursor::new(Vec::new());
        let side = if n == "hitcircle.png" { 48 } else { 96 };
        image::RgbaImage::from_pixel(side, side, image::Rgba([30, 200, 30, 255])).write_to(&mut out, image::ImageFormat::Png).ok()?;
        Some(out.into_inner())
    };
    let user = || osu_skin::Skin::from_folder(dir.path(), osu_skin::SkinOptions::default()).expect("skin folder");
    let lines_with = |map_skin: Option<osu_app::legacy::beatmap::MapSkin>| {
        let mut field = LazerField::load(&assets()).expect("lazer's playfield fonts and textures");
        let key = map_skin.as_ref().map_or("user".to_string(), |m| m.key());
        let stack = match &map_skin {
            Some(m) => m.stack(user(), None),
            None => osu_skin::SkinStack::new(user(), None),
        };
        field.load_skin_stack(&key, stack).expect("the file skin's pictures");
        field.set_skin(SkinKind::Legacy);
        field.begin_play();
        let mut play = PlayMode::new(Arc::clone(&map));
        play.frame(t - 400.0, &InputFrame::default());
        field_at(&mut field, &mut play, &map, t - 400.0);
        // the store name carries the map's key; the pictures are what is compared
        dump(&field).into_iter().map(|l| l.replace(&format!("skin:{key}"), "skin:S")).collect::<Vec<_>>()
    };
    let user_only = lines_with(None);
    let on = lines_with(osu_app::legacy::beatmap::MapSkin::read(&osu, &names, &read, true, true));
    let off = lines_with(osu_app::legacy::beatmap::MapSkin::read(&osu, &names, &read, false, true));
    assert_ne!(user_only, on, "the map's own circle picture changes the circle");
    assert_eq!(user_only, off, "with BeatmapSkins off the map's pictures are not asked");
}

/// `FailAnimationContainer` against the oracle: `ui-tree fail` (reference/golden/ui/fail.json, a player with no input that fails; the
/// snapshot at 8000 ms is 392 ms into the animation, the ones from 12000 ms are its end). `Content` (scale, rotation, colour, quad) and the red
/// flash layer (alpha) of ours are compared with the oracle's nodes of the same type. 392 ms is read from the flash layer's alpha
/// (`FadeOutFromOne(1000)`), the rest of the animation is then checked against it.
#[test]
fn fail_animation_matches_lazer() {
    let golden = crate::common::manifest_dir().join("../../reference/golden/ui/fail.json");
    if !golden.exists() {
        skipped!("reference/golden/ui/fail.json is missing");
        return;
    }
    let dump: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&golden).unwrap()).unwrap();
    let snaps = dump["snapshots"].as_array().unwrap();
    let find = |snap: usize, ty: &str, pred: &dyn Fn(&serde_json::Value) -> bool| -> serde_json::Value {
        let nodes = snaps[snap]["nodes"].as_array().unwrap();
        let fail = nodes.iter().find(|n| n["type"] == "FailAnimationContainer").unwrap()["path"].as_str().unwrap().to_string();
        nodes
            .iter()
            .filter(|n| n["path"].as_str().unwrap().starts_with(&format!("{fail}.")) && n["path"].as_str().unwrap()[fail.len() + 1..].matches('.').count() == 0)
            .find(|n| n["type"] == ty && pred(n))
            .unwrap_or_else(|| panic!("no {ty} child of the FailAnimationContainer in snapshot {snap}"))
            .clone()
    };
    let f = |v: &serde_json::Value| v.as_f64().unwrap();
    let is_flash = |n: &serde_json::Value| n["quad"][0].as_f64() == Some(0.0) && n["quad"][4].as_f64() == Some(1920.0);
    // the animation's own time: 392 ms (snapshot 1) and its end (snapshot 2, filters and flash gone)
    let flash = find(1, "Box", &is_flash);
    let mid_ms = (1.0 - f(&flash["alpha"])) * 1000.0;
    assert!((mid_ms - 392.0).abs() < 1.0, "the flash layer says {mid_ms} ms");

    let map = load("linear");
    let mut field = LazerField::load(&assets()).expect("lazer's playfield fonts and textures");
    field.begin_play();
    let mut play = PlayMode::new(Arc::clone(&map));
    let t = map.objects[0].start_time;
    play.frame(t, &InputFrame::default());
    let window = [1920.0, 1080.0];
    field.update(&mut play, &FieldView { map: &map, mesh_id_base: 0, t, window, origin: [0.0, 0.0], cursor: [256.0, 192.0], left: false, right: false, in_break: false });
    let (content, _black, flash_node) = field.fail_nodes().expect("built");

    for (snap, ms, label) in [(1usize, mid_ms, "392 ms"), (2, 2600.0, "the end")] {
        field.set_fail_progress(Some(ms), t);
        let _ = field.tree();
        let mut tree_scene = Scene::new();
        field.draw(&mut tree_scene);
        let tree = field.tree();
        // golden's Content: the child of the FailAnimationContainer that has a scale
        let want = find(snap, "Container", &|n| n["scale"].is_array());
        let ws = want["scale"][0].as_f64().unwrap();
        assert!((f64::from(tree.node(content).scale.x) - ws).abs() < 1e-5, "{label}: scale {} want {ws}", tree.node(content).scale.x);
        let wr = f(&want["rotation"]);
        assert!((f64::from(tree.node(content).rotation) - wr).abs() < 1e-4, "{label}: rotation {} want {wr}", tree.node(content).rotation);
        // the colour Content draws its children with
        let wc: Vec<f64> = want["draw_colour"].as_array().unwrap().iter().map(f).collect();
        let got = tree.draw_colour_info(content).colour.tl.0;
        for (g, w) in [got.r, got.g, got.b].into_iter().zip(&wc) {
            assert!((f64::from(g) - w).abs() < 1e-4, "{label}: colour {g} want {w}");
        }
        // where it lands on the screen
        let q = tree.screen_space_draw_quad(content);
        let wq: Vec<f64> = want["quad"].as_array().unwrap().iter().map(f).collect();
        let gq = [q.tl.x, q.tl.y, q.tr.x, q.tr.y, q.br.x, q.br.y, q.bl.x, q.bl.y];
        for (g, w) in gq.iter().zip(&wq) {
            assert!((f64::from(*g) - w).abs() < 0.02, "{label}: quad {gq:?} want {wq:?}");
        }
        // the red flash layer: gone at the end (the oracle drops it from its list: alpha 0)
        let want_alpha = if snap == 1 { f(&flash["alpha"]) } else { 0.0 };
        assert!((f64::from(tree.node(flash_node).alpha) - want_alpha).abs() < 1e-5, "{label}: flash alpha {}", tree.node(flash_node).alpha);
    }
}
