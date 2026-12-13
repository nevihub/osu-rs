//! Seeded real MusicController on libraries imported into a scratch Realm.
use crate::common::{golden_json, root};
use osu_lazer::music::{Playlist, Request, TrackChange};

#[test]
fn previous_next_and_restart_follow_the_music_controller() {
    for (name, size) in [("single", 1), ("three", 3), ("five", 5)] {
        let Some(doc) = golden_json(&root().join(format!("reference/golden/ui/music-navigation/{name}.json"))) else { return };
        let run = &doc["snapshots"][0]["music_navigation"];
        assert_eq!(run["order"].as_array().unwrap().len(), size);
        let mut current = run["initial"].as_u64().unwrap() as usize;
        let mut playlist = Playlist::new(run["seed"].as_i64().unwrap() as i32);
        let steps = run["steps"].as_array().unwrap();
        assert_eq!(steps.len(), 54);
        for (i, step) in steps.iter().enumerate() {
            assert_eq!(step["before"], current, "{name} before step {i}");
            let at = step["at"].as_f64().unwrap();
            let request = if step["previous"] == true { Request::Previous { track_ms: at } } else { Request::Next };
            let random = match step["algorithm"].as_str().unwrap() {
                "Random" => true,
                "RandomPermutation" => false,
                other => panic!("unknown random algorithm {other}"),
            };
            let change = playlist.navigate(0..size, Some(current), request, random, step["allowed"].as_bool().unwrap());
            let result = match change {
                TrackChange::None => {
                    assert_eq!(step["time"].as_f64(), Some(at));
                    "None"
                }
                TrackChange::Restart => {
                    assert_eq!(step["time"].as_f64(), Some(0.0));
                    "Restart"
                }
                TrackChange::Play(set) => {
                    current = set;
                    if matches!(request, Request::Next) { "Next" } else { "Previous" }
                }
            };
            assert_eq!(step["result"], result, "{name} step {i}");
            assert_eq!(step["after"], current, "{name} step {i}: {step}");
        }
    }
}

#[test]
fn a_library_swap_discards_the_old_track_indices() {
    let mut p = Playlist::new(12);
    assert_eq!(p.initial(0..0, false), None);
    assert_eq!(p.initial(3..4, false), Some(3));
    assert_eq!(p.initial(3..5, false), Some(3));
    assert_eq!(p.navigate(0..0, None, Request::Next, false, true), TrackChange::None);
    assert!(matches!(p.navigate(10..15, None, Request::Next, false, true), TrackChange::Play(10..=14)));
    p.navigate(10..15, None, Request::Next, false, true);
    p.reset();
    assert_eq!(p.navigate([1, 4].into_iter(), Some(1), Request::Previous { track_ms: 0.0 }, false, true), TrackChange::Play(4));
}
