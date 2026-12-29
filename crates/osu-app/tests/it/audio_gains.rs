//! Compare live mixer output with audio-gains from the pinned lazer stores and gameplay mixer.
//! A constant stereo WAV isolates the gameplay sound on the left and the effect on the right.
use crate::common::golden;
use osu_app::lazer_settings::apply_change;
use osu_app::settings::Settings;
use osu_app::sounds::plan::{self, Layers, PlanSettings, Resolved};
use osu_app::sounds::{AudioSettings, Layer, LoopKey, Outcome, SoundEvent, SoundPlayer, TimedSound};
use osu_app::track_fx;
use osu_audio::{AudioConfig, AudioEngine, FakeDeviceConfig};
use osu_core::{HitSample, Mods, load_playable};
use osu_lazer::settings::model::SettingChange;
use std::sync::Arc;

const LEVEL: f32 = 0.25;

fn constant(left: f32, right: f32) -> Vec<u8> {
    let frame = [left.to_le_bytes(), right.to_le_bytes()].concat();
    osu_app::wav_bytes(2, 48_000, 32, &frame.repeat(16_000))
}

struct SplitChannels;

impl Layers for SplitChannels {
    fn hit(&self, sample: &HitSample) -> Result<Resolved, String> {
        let name = sample.name.as_str().to_string();
        Ok(Resolved { outcome: Outcome::Found(Layer::Skin), lookup: name.clone(), file: Some((name, constant(LEVEL, 0.0))) })
    }

    fn plain(&self, name: &str) -> Result<Resolved, String> {
        Ok(Resolved { outcome: Outcome::Found(Layer::Skin), lookup: name.into(), file: Some((name.into(), constant(0.0, LEVEL))) })
    }
}

#[test]
fn nested_samples_keep_their_file_lengths_after_resampling_and_slot_reuse() {
    let map = load_playable(b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\
        [TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n100,192,1000,2,0,L|380:192,2,280,0|8|0\n", &Mods::none()).unwrap();
    let osu_core::HitObjectKind::Slider(sl) = &map.objects[0].kind else { panic!("expected slider") };
    let samples = |kind| sl.nested_samples(sl.nested.iter().position(|n| n.kind == kind).unwrap());
    let repeat = samples(osu_core::NestedKind::Repeat);
    let tick = samples(osu_core::NestedKind::Tick);
    assert_eq!((repeat.len(), tick.len()), (2, 1));
    let mut plan = plan::build(&map, &SplitChannels, PlanSettings {
        hitsound: 1.0, effect: 1.0, positional: 0.0, always_play_first_combo_break: true,
    }).unwrap();
    for file in &mut plan.files {
        if file.name == repeat[0].name.as_str() {
            file.bytes = osu_app::wav_bytes(1, 44_100, 16, &vec![0; 36_366 * 2]).into();
        }
    }
    let (audio, _device) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
    let (player, report) = SoundPlayer::load(&audio, Arc::new(plan)).unwrap();
    assert!(report.undecodable.is_empty());
    let lengths = player.sample_lengths(&audio, &map);
    assert!((lengths[&repeat[0]] - 824.62585034).abs() < 1e-6);
    for s in [&repeat[1], &tick[0]] {
        assert!((lengths[s] - 1000.0 / 3.0).abs() < 1e-6);
    }
    audio.clear_samples_from(0).unwrap();
    audio.load_sample(constant(LEVEL, 0.0)).unwrap();
    assert!(player.sample_lengths(&audio, &map).values().all(|&ms| ms == 0.0));
}

#[test]
fn the_first_tick_with_a_cue_sets_the_shared_length_even_when_silent() {
    let map = load_playable(b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\
        [TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n100,192,1000,2,0,L|380:192,2,280,0|8|0\n", &Mods::none()).unwrap();
    let osu_core::HitObjectKind::Slider(sl) = &map.objects[0].kind else { panic!("expected slider") };
    let ticks: Vec<_> = sl.nested.iter().enumerate().filter(|(_, n)| n.kind == osu_core::NestedKind::Tick).map(|(k, _)| k).collect();
    assert_eq!(ticks.len(), 2);
    let sample = &sl.nested_samples(ticks[0])[0];
    assert_eq!(sl.nested_samples(ticks[1]), std::slice::from_ref(sample));
    for (empty, expected) in [(true, 1000.0 / 3.0), (false, 0.0)] {
        let mut plan = plan::build(&map, &SplitChannels, PlanSettings {
            hitsound: 1.0, effect: 1.0, positional: 0.0, always_play_first_combo_break: true,
        }).unwrap();
        let first = &mut plan.objects[0].parts[ticks[0]];
        assert_eq!(first.len, 1);
        if empty {
            first.len = 0;
        } else {
            plan.cues[first.start as usize].file = None;
        }
        let (audio, _device) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
        let (player, _) = SoundPlayer::load(&audio, Arc::new(plan)).unwrap();
        let ms = player.sample_lengths(&audio, &map)[sample];
        assert!((ms - expected).abs() < 1e-6, "empty first span = {empty}, got {ms} ms");
    }
}

fn check_live_volumes(loops: bool) {
    let Some(g) = golden("reference/golden/overlays/audio-gains.json") else { return };
    let frames = g["snapshots"].as_array().unwrap();
    assert_eq!(frames.len(), 9);
    let map = load_playable(b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\
        [TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,1000,2,0,L|380:192,1,124\n", &Mods::none()).unwrap();
    let mut settings = Settings { hitsound: 0.0, sample: 0.0, ..Settings::default() };
    let mut gains = AudioSettings::default();
    gains.update_volumes(&settings);
    let plan_gains = gains.unscaled_samples();
    let plan = Arc::new(plan::build(&map, &SplitChannels, PlanSettings {
        hitsound: plan_gains.hitsound, effect: plan_gains.effect,
        positional: 0.0, always_play_first_combo_break: true,
    }).unwrap());
    let (audio, mut device) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
    let (music, mut track) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
    music.load_music(constant(LEVEL, LEVEL)).unwrap();
    music.play();
    track_fx::set_volumes(&audio, &gains);
    let (mut player, report) = SoundPlayer::load(&audio, plan.clone()).unwrap();
    assert!(report.undecodable.is_empty());
    let slider = &plan.objects[0];
    let event = |event| TimedSound { time: 1000.0, event };
    if loops {
        let cue = slider.looping.start;
        assert!(slider.looping.len > 0);
        let slide = SoundEvent::LoopStart { key: LoopKey { object: 0, part: 0 }, cue,
            volume: plan.cues[cue as usize].volume, balance: 0.0, ratio: 1.0 };
        player.apply(&audio, &[event(slide)]);
        let effect = audio.load_sample(constant(0.0, LEVEL)).unwrap();
        audio.start_loop(effect, 1.0, 0.0, 1.0).unwrap();
    } else {
        let hit = slider.parts[0].start;
        player.apply(&audio, &[event(SoundEvent::Shot { cue: hit }), event(SoundEvent::Shot { cue: plan.combo_break.unwrap() })]);
    }
    // Start muted and keep these exact voices alive through all volume changes.
    assert!(device.step().iter().all(|&sample| sample == 0.0));
    track.step();
    for frame in frames {
        let input = |key: &str| frame["input"][key].as_f64().unwrap();
        for change in [
            SettingChange::MasterVolume(input("master")), SettingChange::MusicVolume(input("music")),
            SettingChange::EffectVolume(input("effect")), SettingChange::HitsoundVolume(input("hitsound")),
        ] {
            apply_change(&mut settings, &change, &[], &[]);
        }
        gains.update_volumes(&settings);
        track_fx::set_volumes(&audio, &gains);
        track_fx::set_volumes(&music, &gains);
        let mixed = device.step();
        let song = track.step();
        for (key, channel, samples) in [("hitsound", 0, &mixed), ("effect", 1, &mixed), ("track", 0, &song)] {
            let want = frame["probe"][key].as_f64().unwrap() as f32;
            for sample in samples.iter().skip(channel).step_by(2) {
                let actual = *sample / LEVEL;
                assert!((actual - want).abs() <= 1e-5, "{key} {actual}, expected {want} at {frame}");
            }
        }
    }
}

#[test]
fn a_ringing_hit_and_combo_break_follow_separate_sliders() {
    check_live_volumes(false);
}

#[test]
fn slider_and_effect_loops_follow_separate_sliders_without_restarting() {
    check_live_volumes(true);
}

#[test]
fn reusing_a_sample_and_loop_slot_keeps_the_new_voices_gain() {
    let (audio, mut dev) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
    let id = audio.load_sample(constant(LEVEL, LEVEL)).unwrap();
    audio.set_mix_volumes(1.0, 1.0, 0.0, 1.0);
    for gameplay in [false, true, false] {
        let h = if gameplay { audio.start_hit_loop(id, 1.0, 0.0, 1.0) } else { audio.start_loop(id, 1.0, 0.0, 1.0) }.unwrap();
        dev.step();
        let expected = if gameplay { LEVEL } else { 0.0 };
        assert!(dev.step().iter().all(|&v| (v - expected).abs() < 1e-6));
        audio.stop_loop(h);
        dev.pull_frames(4800);
    }
    // The watched sample is mixed through the level meter's scratch buffer. It
    // still uses its own gain when the same file also plays as an effect.
    audio.watch_sample(Some(id));
    assert!(audio.play_sample_with(id, 1.0, 1.0));
    assert!(audio.play_sample_timed(id, 1.0, -1.0, Default::default()));
    assert!(dev.step().as_chunks::<2>().0.iter().all(|&v| v == [LEVEL, 0.0]));
    audio.set_mix_volumes(1.0, 1.0, 1.0, 0.0);
    assert!(dev.step().as_chunks::<2>().0.iter().all(|&v| v == [0.0, LEVEL]));
}
