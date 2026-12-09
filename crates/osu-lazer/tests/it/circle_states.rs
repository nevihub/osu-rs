//! The hit circle's state machine against what the lazer source says (`DrawableHitObject.UpdateState`, `DrawableHitCircle`'s state
//! transforms). The Hit path is proven against the oracle (`examples/circle_check.rs`); the Miss path is STRONG (read in the source):
//! no golden has a missed circle, because the oracle's autoplay never misses.

use osu_core::{load_playable, HitWindows, Mods};
use osu_lazer::argon::circle::result_for;
use osu_lazer::argon::{ArgonSkin, ArmedState, HitCircleScene, HitResult};
use osu_render::FontStore;
use osu_ui::*;
use crate::common::{root};

fn rig() -> Option<(Tree, HitCircleScene)> {
    let assets = root().join(".assets/lazer");
    let mut fonts = FontStore::new(100.0);
    for w in ["Regular", "Light", "SemiBold", "Bold"] {
        if fonts.add_font_files(&assets, &format!("Fonts.Torus.Torus-{w}")).is_err() {
            skipped!(".assets/lazer has no fonts");
            return None;
        }
    }
    let approach = TextureStore::new(&assets, "resources", 2.0).get("Gameplay/osu/approachcircle")?;
    let map = std::fs::read(root().join("reference/maps/linear.osu")).expect("reference/maps/linear.osu");
    let playable = load_playable(&map, &Mods::none()).expect("linear.osu");
    let mut tree = Tree::new();
    tree.set_fonts(fonts);
    let r = tree.root();
    tree.set_size(r, v2(1920.0, 1080.0));
    let scene = HitCircleScene::new(&mut tree, r, ClockId(0), &playable.objects, ArgonSkin::new(approach));
    Some((tree, scene))
}

fn step(tree: &mut Tree, scene: &mut HitCircleScene, from: f64, to: f64) {
    let mut t = from;
    while t < to {
        t += 4.0;
        scene.set_time(tree, t);
    }
    scene.finish_frame(tree);
}

#[test]
fn hit_windows_pick_the_result_like_hitwindows_resultfor() {
    // lazer: HitWindows.ResultFor; OD 5: great 49.5, ok 99.5, meh 149.5, miss 400
    let w = HitWindows::for_overall_difficulty(5.0);
    assert_eq!(result_for(&w, 0.0), HitResult::Great);
    assert_eq!(result_for(&w, -49.0), HitResult::Great);
    assert_eq!(result_for(&w, 60.0), HitResult::Ok);
    assert_eq!(result_for(&w, -120.0), HitResult::Meh);
    assert_eq!(result_for(&w, 300.0), HitResult::Miss);
    assert_eq!(result_for(&w, 401.0), HitResult::None);
    assert!(HitResult::Meh.is_hit() && !HitResult::Miss.is_hit() && !HitResult::None.is_hit());
}

#[test]
fn a_circle_nobody_hits_is_missed_when_it_can_no_longer_be_hit() {
    let Some((mut tree, mut scene)) = rig() else { return };
    let idx = scene.index_of(6410.0).expect("circle 6410");
    let meh = scene.objects()[idx].hit_windows.expect("windows").meh;
    // appears at 6410 - 600 (AR 8), nothing hits it
    step(&mut tree, &mut scene, 5000.0, 6410.0 + meh - 4.0);
    assert_eq!(scene.circle(idx).expect("alive").state(), ArmedState::Idle);
    // the first frame after start + meh misses it (UpdateResult(false) in UpdateAfterChildren)
    step(&mut tree, &mut scene, 6410.0 + meh - 4.0, 6410.0 + meh + 8.0);
    let c = scene.circle(idx).expect("alive after the miss");
    assert_eq!(c.state(), ArmedState::Miss);
    assert_eq!(c.result(), HitResult::Miss);
    let miss_time = c.hit_state_update_time();
    assert!(miss_time > 6410.0 + meh && miss_time <= 6410.0 + meh + 8.0, "the miss is applied at the frame that finds it: {miss_time}");

    // Miss: `this.FadeOut(100)` from the hit state time, the approach circle was already gone at the start time
    let root = c.root;
    let approach = c.approach_circle;
    step(&mut tree, &mut scene, 6410.0 + meh + 8.0, miss_time + 52.0);
    let t = tree.clock_time(ClockId(0));
    let alpha = tree.node(root).alpha;
    let expect = 1.0 - ((t - miss_time) / 100.0) as f32;
    assert!((alpha - expect).abs() < 1e-4, "alpha {alpha} at {} ms after the miss, expected {expect}", t - miss_time);
    assert_eq!(tree.node(approach).alpha, 0.0);
    // The `Delay(800).FadeOut()` of UpdateHitStateTransforms is a later Alpha transform, and adding `FadeOut(100)` for the same
    // property removes the transforms after it (TargetGroupingTransformTracker.AddTransform: "Remove all existing following
    // transforms touching the same property"). `Expire()` then takes LatestTransformEndTime (+1) of what is left: the 100 ms fade.
    let end = tree.node(root).lifetime_end;
    assert!((end - (miss_time + 101.0)).abs() < 1e-6, "lifetime end {end}, expected {}", miss_time + 101.0);
}

/// `DrawableExtensions.Shake` with `ShakeDuration = 30` (the circle's `ShakeContainer`): +8 after 15 ms, -8 after 45, +8 after 75, -8
/// after 105, back to 0 after 120 (the oracle's `mods-cl-slider` dump shows -8 at its second step).
#[test]
fn shake_moves_the_container_like_lazer() {
    let Some((mut tree, mut scene)) = rig() else {
        skipped!("no assets");
        return;
    };
    scene.set_time(&mut tree, 6000.0);
    let idx = scene.index_of(6410.0).expect("circle 6410");
    let node = scene.circle_mut(idx).expect("alive").shake_container;
    scene.circle_mut(idx).expect("alive").shake(&mut tree);
    for (dt, want) in [(15.0, 8.0), (45.0, -8.0), (75.0, 8.0), (105.0, -8.0), (120.0, 0.0)] {
        scene.set_time(&mut tree, 6000.0 + dt);
        let x = tree.node(node).position.x;
        assert!((x - want).abs() < 1e-3, "{dt} ms after the shake: x {x}, want {want}");
    }
}

/// lazer: `KiaiFlash` (`BeatSyncedContainer` with `EarlyActivationMilliseconds = 80`): on a kiai beat its child fades to 0.25
/// over the early activation (OutQuint), then out over `max(80, beatLength - 80)` (OutSine). A non-kiai beat leaves it at 0.
/// The playfield feeds the piece this way every frame (`Playfield::begin_frame` -> `CirclePieceKind::update_beat`).
#[test]
fn argon_kiai_flash_fires_on_kiai_beats() {
    use osu_lazer::argon::circle::CirclePieceKind;
    use osu_lazer::main_menu::beat::{BeatSource, EffectPoint, TimingPoint};
    let Some((mut tree, mut scene)) = rig() else { return };
    let src = |time: f64, kiai: bool| BeatSource {
        clock_running: true,
        clock_time: time,
        clock_rate: 1.0,
        timing_points: Some(vec![TimingPoint { id: 1, time: 0.0, beat_length: 400.0, numerator: 4, omit_first_bar_line: false }]),
        effect_points: Some(vec![EffectPoint { time: 0.0, kiai }]),
        ..Default::default()
    };
    scene.set_time(&mut tree, 6000.0);
    let idx = scene.index_of(6410.0).expect("circle 6410");
    let child = match &scene.circle(idx).expect("alive").piece {
        CirclePieceKind::Argon(p) => p.kiai_flash.child,
        _ => panic!("the rig skin is Argon"),
    };
    // a non-kiai beat (beat 15 at 6000 ms + 80 early) leaves the flash hidden
    scene.circle_mut(idx).expect("alive").piece.update_beat(&mut tree, &src(6000.0, false), 6000.0);
    tree.update();
    assert_eq!(tree.node(child).alpha, 0.0, "no flash without kiai");
    // the next beat (at 6400 ms + 80 early) is kiai: the flash reaches 0.25 as its fade-in ends
    tree.set_clock_time(ClockId(0), 6400.0);
    scene.circle_mut(idx).expect("alive").piece.update_beat(&mut tree, &src(6400.0, true), 6400.0);
    tree.update();
    let alpha = tree.node(child).alpha;
    assert!((alpha - 0.25).abs() < 0.02, "kiai flash alpha {alpha} at the end of its fade-in, want 0.25");
    // and it fades out over beatLength - 80 = 320 ms (OutSine)
    tree.set_clock_time(ClockId(0), 6400.0 + 320.0);
    tree.update();
    let alpha = tree.node(child).alpha;
    assert!(alpha.abs() < 0.02, "kiai flash alpha {alpha} at the end of its fade-out, want 0");
}

/// The same flash on the Triangles skin's piece (`Skinning/Default/MainCirclePiece`'s `CirclePiece`, which holds the same `KiaiFlash`).
#[test]
fn triangles_kiai_flash_fires_on_kiai_beats() {
    use osu_lazer::argon::circle::CirclePieceKind;
    use osu_lazer::main_menu::beat::{BeatSource, EffectPoint, TimingPoint};
    use osu_lazer::triangles::{load_asterisk, TrianglesTextures};
    let assets = root().join(".assets/lazer");
    let mut fonts = FontStore::new(100.0);
    for w in ["Regular", "Light", "SemiBold", "Bold"] {
        if fonts.add_font_files(&assets, &format!("Fonts.Torus.Torus-{w}")).is_err() {
            skipped!(".assets/lazer has no fonts");
            return;
        }
    }
    let mut store = TextureStore::new(&assets, "resources", 2.0);
    let (Some(approach), Some(disc), Some(ring_glow)) = (store.get("Gameplay/osu/approachcircle"), store.get("Gameplay/osu/disc"), store.get("Gameplay/osu/ring-glow")) else {
        skipped!(".assets/lazer has no Triangles pictures");
        return;
    };
    let Ok(asterisk) = load_asterisk(&root().join("reference/upstream/osu-framework/osu.Framework/Resources/Fonts/FontAwesome5")) else {
        skipped!("no FontAwesome fonts");
        return;
    };
    let map = std::fs::read(root().join("reference/maps/linear.osu")).expect("reference/maps/linear.osu");
    let playable = load_playable(&map, &Mods::none()).expect("linear.osu");
    let mut tree = Tree::new();
    tree.set_fonts(fonts);
    let r = tree.root();
    tree.set_size(r, v2(1920.0, 1080.0));
    let textures = TrianglesTextures { disc, ring_glow, asterisk, pools: Default::default() };
    let mut scene = HitCircleScene::new(&mut tree, r, ClockId(0), &playable.objects, ArgonSkin::triangles(approach, textures));
    let src = BeatSource {
        clock_running: true,
        clock_time: 6400.0,
        clock_rate: 1.0,
        timing_points: Some(vec![TimingPoint { id: 1, time: 0.0, beat_length: 400.0, numerator: 4, omit_first_bar_line: false }]),
        effect_points: Some(vec![EffectPoint { time: 0.0, kiai: true }]),
        ..Default::default()
    };
    scene.set_time(&mut tree, 6400.0);
    let idx = scene.index_of(6410.0).expect("circle 6410");
    let child = match &scene.circle(idx).expect("alive").piece {
        CirclePieceKind::Triangles(p) => p.kiai_flash.child,
        _ => panic!("the rig skin is Triangles"),
    };
    scene.circle_mut(idx).expect("alive").piece.update_beat(&mut tree, &src, 6400.0);
    tree.update();
    let alpha = tree.node(child).alpha;
    assert!((alpha - 0.25).abs() < 0.02, "Triangles kiai flash alpha {alpha} at the end of its fade-in, want 0.25");
}
