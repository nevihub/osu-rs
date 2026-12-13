//! Run the app's own autoplay and health processor at the stepped player's cadence. The oracle
//! supplies only observation times and expected panel edges. No health or hit data is fed back.

use crate::common::root;
use osu_app::{autoplay, input::Judging, offscreen::Replay, play::PlayMode, replay_source};
use osu_core::{Mods, load_playable};
use std::sync::Arc;

#[test]
fn every_blind_panel_follows_autoplay_through_the_break() {
    compare("spinner_heavy", "break-bl", 27);
}

#[test]
fn every_blind_panel_follows_autoplay_from_the_first_object() {
    compare("linear", "mods-bl", 7);
}

fn compare(name: &str, folder: &str, count: usize) {
    let path = root().join(format!("reference/golden/ui/{folder}/{name}.json"));
    let Ok(raw) = std::fs::read(&path) else {
        skipped!("no golden {}", path.display());
        return;
    };
    let golden: serde_json::Value = serde_json::from_slice(&raw).unwrap();
    let snapshots = golden["snapshots"].as_array().unwrap();
    assert_eq!(snapshots.len(), count);
    let bytes = std::fs::read(root().join(format!("reference/maps/{name}.osu"))).unwrap();
    assert_eq!(golden["map_md5"], osu_core::golden::md5_hex(&bytes));
    let map = Arc::new(load_playable(&bytes, &Mods { blinds: true, ..Mods::none() }).unwrap());
    let mut play = PlayMode::new(Arc::clone(&map));
    let mut replay = autoplay::replay(&map);
    replay_source::apply(&mut play, replay.source(), true);

    let mut time = snapshots[0]["gameplay_time"].as_f64().unwrap() - snapshots[0]["time"].as_f64().unwrap();
    let step = golden["step_ms"].as_f64().unwrap();
    assert_eq!(step, 4.0);
    let mut worst = (0.0, 0.0);
    let mut multi = 0;
    for snap in snapshots {
        let t = snap["gameplay_time"].as_f64().unwrap();
        while time <= t {
            let mut passes = 0;
            replay.advance(time, |f| {
                play.replay_frame(f.time, &Replay::input_of(f), time);
                passes += 1;
            });
            multi += usize::from(passes > 1);
            time += step;
        }
        let layout = play.blinds().unwrap().layout(t, (384.0, 1536.0), 1920.0);
        let panels: Vec<_> = snap["nodes"].as_array().unwrap().iter().filter(|n| n["type"] == "ModBlindsPanel").collect();
        assert_eq!(panels.len(), 4);
        for (i, edge) in [layout.bg_left_x, layout.panel_left_x, layout.bg_right_x, layout.panel_right_x].into_iter().enumerate() {
            let expected = panels[i]["quad"][if i < 2 { 2 } else { 0 }].as_f64().unwrap() as f32;
            let delta = (edge - expected).abs();
            if delta > worst.0 { worst = (delta, t); }
        }
    }
    assert!(multi > 0, "no grouped replay passes");
    eprintln!("{name}: {multi} frames with multiple passes, worst Blinds edge difference {} px at {} ms", worst.0, worst.1);
    assert!(worst.0 < 0.5, "panel edge off by {} px at {} ms", worst.0, worst.1);

    // Reset and seek both clear the previous attempt's easing without dropping the mod or its break schedule.
    let edge = |play: &PlayMode| play.blinds().unwrap().layout(time, (384.0, 1536.0), 1920.0).panel_left_x;
    let fresh = edge(&PlayMode::new(Arc::clone(&map)));
    let before = edge(&play);
    play.reset();
    assert_eq!(edge(&play), fresh);
    if name == "spinner_heavy" {
        assert!((before - fresh).abs() > 1.0, "test must reset during a fade");
        play.frame(time - 500.0, &Default::default());
        play.frame(time, &Default::default());
        assert!((edge(&play) - fresh).abs() > 1.0);
        play.seek(0.0);
        assert_eq!(edge(&play), fresh);
    }
}
