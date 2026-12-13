//! The Flashlight mod across a play: one light for the whole play (lazer: one `OsuFlashlight` per `Player`), grown in a break.
//!
//! Needs lazer's extracted resources (`.assets/lazer`, or `OSU_RS_ASSETS`) and the reference maps.

use osu_app::input::Judging;
use osu_app::lazer_field::{FieldView, LazerField};
use osu_app::mod_extras::ModExtras;
use osu_app::play::PlayMode;
use osu_core::{load_playable, Mods, PlayableBeatmap};
use osu_lazer::playfield::flashlight::FlashlightSettings;
use std::sync::Arc;

fn load(map: &str) -> Arc<PlayableBeatmap> {
    let bytes = std::fs::read(crate::common::manifest_dir().join(format!("../../reference/maps/{map}.osu"))).expect("reference map");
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

/// Feed the oracle's raw script through the live event queue, before the judge can coalesce moves.
/// The expected positions come from the actual OsuFlashlight drawable in ui-tree flashlight.
#[test]
fn live_flashlight_matches_the_framework_through_bursts_still_frames_and_seeks() {
    use osu_lazer::playfield::Playfield;
    let Some(doc) = crate::common::golden("reference/golden/ui/flashlight/flashlight.json") else { return };
    let snapshots = doc["snapshots"].as_array().unwrap();
    assert_eq!(snapshots.len(), 37);
    let mut events = doc["script"].as_array().unwrap().iter().peekable();
    let map = load("linear");
    let mut live = field();
    let mut play = PlayMode::new(Arc::clone(&map));
    let window = [0, 1].map(|i| doc["size"][i].as_f64().unwrap() as f32);
    let origin = Playfield::to_window(window, 0.0, 0.0);
    let scale = Playfield::pixels_per_osu_pixel(window);
    let mut cursor = [0.0; 2];
    let mut now = 0.0;
    let mut next = 0;
    for _ in 0..1000 {
        // t=0 captures LoadComplete. The first movement is delivered on the next update.
        while now > 0.0 && events.peek().is_some_and(|e| e["type"] == "move" && e["t"].as_f64().unwrap() <= now) {
            let sample = events.next().unwrap();
            cursor = [
                (sample["x"].as_f64().unwrap() as f32 - origin[0]) / scale,
                (sample["y"].as_f64().unwrap() as f32 - origin[1]) / scale,
            ];
            live.push_live_move(cursor);
        }
        live.update(&mut play, &view(&map, now, window, cursor, false));
        let snap = &snapshots[next];
        if snap["time"].as_f64() == Some(now) {
            let actual = live.flashlight().unwrap().position();
            for axis in 0..2 {
                let units = snap["nodes"][0]["draw_size"][axis].as_f64().unwrap();
                let want = snap["flashlight"]["position"][axis].as_f64().unwrap() * f64::from(window[axis]) / units;
                assert!((f64::from(actual[axis]) - want).abs() < 0.001, "{now} axis {axis}: {actual:?} vs {want}");
            }
            next += 1;
            if next == snapshots.len() {
                break;
            }
        }
        if events.peek().is_some_and(|e| e["type"] == "seek" && e["t"].as_f64() == Some(now)) {
            now = events.next().unwrap()["seek_to"].as_f64().unwrap();
            play.seek(now);
        }
        now += 4.0;
    }
    assert_eq!(next, snapshots.len());
    assert!(events.next().is_none());
}
