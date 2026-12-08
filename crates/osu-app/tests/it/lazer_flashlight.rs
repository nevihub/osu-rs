//! The Flashlight mod across a play: one light for the whole play (lazer: one `OsuFlashlight` per `Player`), grown in a break.
//!
//! Needs lazer's extracted resources (`.assets/lazer`, or `OSU_RS_ASSETS`) and the reference maps.

use osu_app::input::Judging;
use osu_app::lazer_field::{FieldView, LazerField};
use osu_app::mod_extras::ModExtras;
use osu_app::play::PlayMode;
use osu_core::{load_playable, Mods, PlayableBeatmap};
use osu_lazer::playfield::flashlight::FlashlightSettings;
use std::path::Path;
use std::sync::Arc;

fn load(map: &str) -> Arc<PlayableBeatmap> {
    let bytes = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../reference/maps/{map}.osu"))).expect("reference map");
    Arc::new(load_playable(&bytes, &Mods::none()).expect("map"))
}

fn view(map: &Arc<PlayableBeatmap>, t: f64, window: [f32; 2], cursor: [f32; 2], in_break: bool) -> FieldView<'_> {
    FieldView { map, mesh_id_base: 0, t, window, origin: [0.0, 0.0], cursor, left: false, right: false, in_break }
}

fn field() -> LazerField {
    let dir = osu_app::skin::asset_dir().expect("lazer's extracted resources: set OSU_RS_ASSETS to the .assets/lazer folder");
    let mut f = LazerField::load(&dir).expect("lazer's playfield fonts and textures");
    f.set_mods(false, ModExtras { flashlight: Some(FlashlightSettings::default()), ..ModExtras::default() });
    f.begin_play();
    f
}

/// A resize builds the field again, but the light keeps its place and size; `in_break` grows it to 2.5 times.
#[test]
fn the_light_survives_a_rebuild_and_grows_in_a_break() {
    let map = load("linear");
    let mut field = field();
    let mut play = PlayMode::new(Arc::clone(&map));
    let t = map.objects[0].start_time - 300.0;
    field.update(&mut play, &view(&map, t, [1280.0, 720.0], [100.0, 100.0], false));
    field.update(&mut play, &view(&map, t + 20.0, [1280.0, 720.0], [300.0, 200.0], false));
    let (pos, size) = {
        let l = field.flashlight().expect("the light");
        (l.position(), l.size())
    };
    assert!(pos != [0.0, 0.0] && size == 125.0, "{pos:?} {size}");
    field.update(&mut play, &view(&map, t + 40.0, [1920.0, 1080.0], [300.0, 200.0], false));
    assert_eq!(field.builds(), 1, "the resize rescales in place without rebuilding");
    // the cursor is at another window pixel now, so the light moves on from where it was (it is not made again at 0, 0)
    assert!(field.flashlight().is_some_and(|l| l.position()[0] > pos[0] && l.size() == 125.0), "the same light, where it was");
    play.seek(t + 50.0);
    field.update(&mut play, &view(&map, t + 50.0, [1920.0, 1080.0], [300.0, 200.0], false));
    assert_eq!(field.builds(), 2, "a seek rebuilds the field, and the light survives it");
    assert!(field.flashlight().is_some_and(|l| l.position()[0] > pos[0] && l.size() == 125.0), "the same light after rebuild");
    for k in 0..200 {
        field.update(&mut play, &view(&map, t + 60.0 + 16.0 * f64::from(k), [1920.0, 1080.0], [300.0, 200.0], true));
    }
    assert_eq!(field.flashlight().map(|l| l.size()), Some(312.5), "a break: 2.5 times the size");
}

/// A restart is a new `Player` in lazer: the light starts again at 0, 0 and full size. A new play does too.
#[test]
fn a_restart_and_a_new_play_start_the_light_again() {
    let map = load("linear");
    let mut field = field();
    let mut play = PlayMode::new(Arc::clone(&map));
    let t = map.objects[0].start_time - 300.0;
    field.update(&mut play, &view(&map, t, [1280.0, 720.0], [100.0, 100.0], false));
    field.update(&mut play, &view(&map, t + 20.0, [1280.0, 720.0], [300.0, 200.0], true));
    assert!(field.flashlight().is_some_and(|l| l.position() != [0.0, 0.0]));
    field.restart();
    assert!(field.flashlight().is_none());
    play.reset();
    field.update(&mut play, &view(&map, t, [1280.0, 720.0], [300.0, 200.0], false));
    let l = field.flashlight().expect("a new light");
    assert_eq!((l.position(), l.size()), ([0.0, 0.0], 125.0));
    field.begin_play();
    assert!(field.flashlight().is_none(), "a new play: a new light");
}

/// lazer: `OsuFlashlight.OnMouseMove` runs for every mouse event of a frame, each with the frame's `ElapsedFrameTime`. A host that hands the field every
/// move (`push_cursor_move`: the raw input path, the winit path and each replay pass) gets the light a standalone `Flashlight` fed the same
/// events gets; a frame with one move at its end (the old way) trails behind.
#[test]
fn every_mouse_move_of_a_frame_steers_the_light() {
    use osu_lazer::playfield::flashlight::Flashlight;
    use osu_lazer::playfield::Playfield;
    let map = load("linear");
    let window = [1280.0, 720.0];
    let settings = FlashlightSettings::default();
    let t0 = map.objects[0].start_time - 300.0;
    let win = |p: [f32; 2]| Playfield::to_window(window, p[0], p[1]);
    let (mut one, mut many, mut pair) = (field(), field(), field());
    let (mut p1, mut p2, mut p3) = (PlayMode::new(Arc::clone(&map)), PlayMode::new(Arc::clone(&map)), PlayMode::new(Arc::clone(&map)));
    let mut standalone = Flashlight::new(settings);
    let mut standalone_pair = Flashlight::new(settings);
    // the first frame has no `ElapsedFrameTime`: nobody moves
    one.update(&mut p1, &view(&map, t0, window, [100.0, 100.0], false));
    many.update(&mut p2, &view(&map, t0, window, [100.0, 100.0], false));
    pair.update(&mut p3, &view(&map, t0, window, [100.0, 100.0], false));
    standalone.update(t0, win([100.0, 100.0]), 0, false, &[]);
    standalone_pair.update(t0, win([100.0, 100.0]), 0, false, &[]);
    let path = [[150.0, 120.0], [220.0, 160.0], [300.0, 200.0]];
    one.update(&mut p1, &view(&map, t0 + 16.0, window, path[2], false));
    for p in path {
        many.push_cursor_move(p);
    }
    many.update(&mut p2, &view(&map, t0 + 16.0, window, path[2], false));
    standalone.update_with_moves(t0 + 16.0, path.map(win), 0, false, &[]);
    // a replay pass: two events at its cursor (`FLASHLIGHT_EVENTS_PER_PASS`)
    for _ in 0..osu_lazer::playfield::capture::FLASHLIGHT_EVENTS_PER_PASS {
        pair.push_cursor_move(path[2]);
    }
    pair.update(&mut p3, &view(&map, t0 + 16.0, window, path[2], false));
    standalone_pair.update_with_events(t0 + 16.0, win(path[2]), 0, false, &[], osu_lazer::playfield::capture::FLASHLIGHT_EVENTS_PER_PASS);
    let at = |f: &LazerField| f.flashlight().expect("light").position();
    let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3;
    assert!(near(at(&many), standalone.position()), "{:?} vs {:?}", at(&many), standalone.position());
    assert!(near(at(&pair), standalone_pair.position()), "{:?} vs {:?}", at(&pair), standalone_pair.position());
    let dest = win(path[2]);
    let gap = |p: [f32; 2]| (dest[0] - p[0]).hypot(dest[1] - p[1]);
    assert!(gap(at(&many)) < gap(at(&one)), "three moves follow closer than one: {:?} vs {:?}", at(&many), at(&one));
    // the moves were used up: a frame without events and the cursor where it was moves the light no further
    many.update(&mut p2, &view(&map, t0 + 32.0, window, path[2], false));
    assert!(near(at(&many), standalone.position()), "a frame without mouse events moves nothing");
}
