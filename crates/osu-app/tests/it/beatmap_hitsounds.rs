//! Actual shot requests and their selected files against SampleChannelBass.Play
//! from the pinned Player, on the same seven taps and five beatmap WAVs.

use crate::common::{golden, isolated_home, root};
use osu_app::input::{InputFrame, Judging};
use osu_app::play::PlayMode;
use osu_app::sounds::{self, AudioSettings, Layer, SoundEvent, SoundPlayer};
use osu_audio::AudioEngine;
use osu_core::{Mods, load_playable};
use serde_json::Value;
use std::sync::Arc;

fn map_file(name: &str) -> Option<Vec<u8>> {
    match name.to_ascii_lowercase().as_str() {
        "normal-hitnormal.wav" | "normal-hitnormal2.wav" | "soft-hitwhistle2.wav" |
        "custom.wav" | "drum-hitclap.wav" => Some(osu_app::wav_bytes(1, 44100, 16, &[0; 4410])),
        _ => None,
    }
}

fn compare(trace: &Value, enabled: bool, pictures: bool) {
    let own = osu_app::settings::update_live(|s| {
        s.beatmap_hitsounds = Some(enabled);
        s.beatmap_skins = pictures;
        s.beatmap_colours = pictures;
    });
    let settings = AudioSettings::default().with_overrides(None, own.beatmap_hitsounds, None);
    let chart = include_str!("../../../../tools/lazer-oracle/scripts/beatmap-hitsounds.osu").replace("\r\n", "\n");
    let bytes = chart.as_bytes();
    assert_eq!(trace["map_md5"], osu_core::golden::md5_hex(bytes));
    let map = Arc::new(load_playable(bytes, &Mods::none()).unwrap());
    let plan = Arc::new(sounds::make_plan(&map, Some("classic"), &settings, bytes, Some(&map_file), false).unwrap());
    let mut play = PlayMode::new(map.clone()).with_sounds(plan.clone());
    let (audio, mut device) = AudioEngine::new_fake(Default::default(), Default::default());
    let (mut player, report) = SoundPlayer::load(&audio, plan.clone()).unwrap();
    assert_eq!(report.left_out, 0);
    assert!(report.undecodable.is_empty(), "{:?}", report.undecodable);

    let snaps = trace["snapshots"].as_array().unwrap();
    let expected = trace["trace"].as_array().unwrap().iter().filter(|e| e["kind"] == "sample").collect::<Vec<_>>();
    assert_eq!((map.objects.len(), snaps.len(), expected.len()), (7, 7, 10));
    let mut sounds = vec![];
    for obj in &map.objects {
        let p = obj.stacked_position();
        let mut input = InputFrame { cursor: [p.x, p.y], mouse_seen: true, ..Default::default() };
        play.frame(obj.start_time - 100.0, &input);
        input.z = true;
        play.frame(obj.start_time, &input);
        let mut events = Vec::new();
        play.take_sounds(&mut events);
        player.apply(&audio, &events);
        device.step();
        sounds.extend(events);
    }
    assert_eq!(sounds.len(), expected.len());
    for (event, sample) in sounds.iter().zip(expected) {
        let SoundEvent::Shot { cue } = event.event else { panic!("unexpected loop: {event:?}") };
        let cue = &plan.cues[cue as usize];
        let file = &plan.files[cue.file.unwrap_or_else(|| panic!("missing file for {cue:?}")) as usize];
        let frame = snaps.iter().find(|s| s["time"] == sample["t"]).unwrap();
        let label = format!("hitsounds={enabled} pictures={pictures} at {} ms: {cue:?} {}", event.time, file.name);
        assert!((event.time - frame["gameplay_time"].as_f64().unwrap()).abs() < 0.001, "{label}");
        assert_eq!(sample["looping"], false);
        assert_eq!(sample["name"], cue.lookup.as_ref(), "{label}");
        let name = sample["name"].as_str().unwrap();
        let wav = format!("{}.wav", name.trim_end_matches(".wav"));
        assert_eq!(file.name, wav, "{label}");
        let store = match file.layer {
            Layer::Beatmap => "beatmap/hitSamples",
            Layer::Skin => "skin:osu! \"classic\" (2013)/hitSamples",
            other => panic!("unexpected layer {other:?}: {label}"),
        };
        assert_eq!(sample["store"], store, "{label}");
        assert!((sample["balance"].as_f64().unwrap() - f64::from(cue.balance)).abs() < 0.00001, "{label}");
        assert!((sample["volume"].as_f64().unwrap() - f64::from(cue.volume)).abs() < 0.00001, "{label}");
    }
    assert_eq!((player.stats.total_shots(), player.stats.dropped, player.stats.silent), (10, 0, 0));
}

#[test]
fn map_hitsounds_change_the_played_files_independently_of_skins_and_colours() {
    if !root().join(".assets/lazer").is_dir() || !root().join(".assets/lazer-classic").is_dir() {
        skipped!("missing lazer or classic assets");
        return;
    }
    let Some(on) = golden("reference/golden/beatmap-hitsounds/on.json") else { return };
    let Some(off) = golden("reference/golden/beatmap-hitsounds/off.json") else { return };
    let Some(audio_only) = golden("reference/golden/beatmap-hitsounds/audio-only.json") else { return };
    isolated_home("beatmap_hitsounds::map_hitsounds_change_the_played_files_independently_of_skins_and_colours", |_| {
        compare(&on, true, true);
        compare(&off, false, true);
        compare(&audio_only, true, false);
    });
}
