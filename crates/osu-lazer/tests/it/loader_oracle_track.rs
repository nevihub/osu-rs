//! The player loader's track preview against lazer's own answer: the beatmap track's volume adjustment and the two
//! audio filters (`lowPassFilter`, `highPassFilter`) at every snapshot.
//!
//! Golden `reference/golden/ui/player-loader/track/player-loader.json`: `ui-tree player-loader --map
//! reference/maps/linear.osu --size 1920x1080 --step-ms 4 --freeze-player-load
//! --times 0,200,324,652,1000,1252,1800,2400,2600` (two fresh runs byte-identical except `wall_ms`/`host_time`,
//! checked with `same_dump.py`). Each snapshot's `"track"` is lazer's `PlayerLoader.volumeAdjustment` value and both
//! filters' `Cutoff`/`IsAttached`, read by reflection in the oracle (`ResultsOracle.LoaderTrackExtra`).
//!
//! Compared: our screen's events (`TrackVolume`, `Filters`, `TrackStop`) fed into `TrackAudio` at their times give the
//! same cutoffs (exact) and volume at every snapshot while the filters are attached; once lazer suspends the loader
//! (the push at 2300 ms) the filters are detached and then removed, and ours reports the same removed state with the
//! adjustment gone (effective volume 1). The loader's own sounds are the traced samples of the other loader captures
//! (`loader_oracle_settings.rs`).

use osu_lazer::player_loader::events::PlayerLoaderEvent;
use osu_lazer::player_loader::LoaderConfig;
use osu_lazer::track_audio::{LoaderFilter, TrackAudio, MAX_LOWPASS_CUTOFF};
use serde_json::Value;

use super::player_loader_slice::{linear, slice_with};
use crate::common::root;

#[test]
fn loader_track_volume_and_filters_match_the_oracle() {
    let golden_path = root().join("reference/golden/ui/player-loader/track/player-loader.json");
    if !golden_path.exists() {
        skipped!("no golden {}", golden_path.display());
        return;
    }
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).expect("golden")).expect("json");
    let snaps = golden["snapshots"].as_array().expect("snapshots");
    let times: Vec<f64> = snaps.iter().map(|s| s["time"].as_f64().unwrap()).collect();

    // the player loads 200 ms after it is asked for (at 650 ms), as in the oracle (Loading at 652, Ready at 1000)
    let Some(mut s) = slice_with(1920, 1080, &times, &linear(), 200.0, LoaderConfig::default()) else { return };
    s.run(*times.last().unwrap());

    // the requests, at the oracle's times: volume 1 at once, low-pass 1000 over 650 ms OutQuint, high-pass 300 at once
    // then 0 over 1250 ms, and at the push (2300 ms) the volume fading to 0 over 300 ms OutCubic with the track stopped
    let at = |pred: &dyn Fn(&PlayerLoaderEvent) -> bool| -> Vec<f64> {
        s.events.iter().filter(|(_, e)| pred(e)).map(|(t, _)| *t).collect()
    };
    assert_eq!(at(&|e| matches!(e, PlayerLoaderEvent::TrackVolume { value: 1.0, duration: 0.0, .. })), vec![0.0, 2304.0], "volume set at enter and removed at suspend: {:?}", s.events);
    assert_eq!(
        at(&|e| matches!(e, PlayerLoaderEvent::TrackVolume { value: 0.0, duration: 300.0, easing: osu_ui::Easing::OutCubic })),
        vec![2300.0],
        "the push fade at 2300 ms: {:?}",
        s.events
    );
    assert_eq!(at(&|e| matches!(e, PlayerLoaderEvent::TrackStop)), vec![2304.0], "track stop at suspend: {:?}", s.events);
    assert_eq!(
        s.events.iter().filter(|(_, e)| matches!(e, PlayerLoaderEvent::Filters(LoaderFilter::LowPass { cutoff: 1000, duration: 650.0, easing: osu_ui::Easing::OutQuint }))).map(|(t, _)| *t).collect::<Vec<_>>(),
        vec![0.0]
    );

    // feed the events into the track model in time order and read it at every snapshot
    let mut fx = TrackAudio::default();
    let mut next = 0;
    let mut removed = false;
    for snap in snaps {
        let t = snap["time"].as_f64().unwrap();
        while next < s.events.len() && s.events[next].0 <= t {
            let (et, e) = &s.events[next];
            next += 1;
            match e {
                PlayerLoaderEvent::TrackVolume { value, duration, easing } => fx.loader_volume(*et, *value, *duration, *easing),
                PlayerLoaderEvent::Filters(f) => {
                    removed |= matches!(f, LoaderFilter::Remove);
                    fx.loader_filter(*et, *f);
                }
                _ => {}
            }
        }
        fx.update(t);
        let want = &snap["track"];
        let low = &want["low_pass"];
        let high = &want["high_pass"];
        if low.is_null() {
            // lazer removed both filters (the content-out finished): ours removed them at suspend and never rebuilt
            assert!(removed, "t={t}: the oracle's filters are gone but ours were not removed");
            continue;
        }
        if removed {
            // lazer disposed the filters at suspend: they detach with their cutoffs frozen, and the volume adjustment
            // is removed with them (the bindable keeps fading in the background, inaudibly: the track is stopped)
            assert_eq!(low["attached"].as_bool(), Some(false), "t={t}: low-pass detached after suspend");
            assert_eq!(high["attached"].as_bool(), Some(false), "t={t}: high-pass detached after suspend");
            assert!((f64::from(fx.fx().volume) - 1.0).abs() < 1e-6, "t={t}: volume {} after removal", fx.fx().volume);
            continue;
        }
        let want_low = low["cutoff"].as_i64().unwrap() as i32;
        let want_high = high["cutoff"].as_i64().unwrap() as i32;
        // lazer's AudioFilter detaches at the pass-through cutoff (MAX_LOWPASS_CUTOFF / 1): attached is derived from the value
        assert_eq!(low["attached"].as_bool().unwrap(), want_low < MAX_LOWPASS_CUTOFF, "t={t}: low-pass attached rule");
        assert_eq!(high["attached"].as_bool().unwrap(), want_high > 1, "t={t}: high-pass attached rule");
        if want_low < MAX_LOWPASS_CUTOFF {
            assert_eq!(fx.fx().low_pass[1], want_low, "t={t}: low-pass cutoff {} vs oracle {want_low}", fx.fx().low_pass[1]);
        }
        assert_eq!(fx.fx().high_pass[0], want_high, "t={t}: high-pass cutoff {} vs oracle {want_high}", fx.fx().high_pass[0]);
        // while the adjustment is on the track its value is the loader's volume (1 until the push)
        let want_volume = want["volume"].as_f64().unwrap();
        assert!((f64::from(fx.fx().volume) - want_volume).abs() < 1e-6, "t={t}: volume {} vs oracle {want_volume}", fx.fx().volume);
    }
}
