//! lazer: `LegacyBeatmapSkin` reads the map's `[General]`: its `SpinnerFrequencyModulate` answers before the user's skin (when `BeatmapSkins`
//! is on), and its `LayeredHitSounds: 0` silences its own layered samples (`LegacySkinTransformer.GetSample`).

use crate::common::root;
use osu_app::sounds::plan::{self, CueKind, Layer, Outcome, PlanSettings, SkinLayers};
use osu_core::{load_playable, Mods, SampleName};
use osu_skin::{FileSet, Skin, SkinOptions};
use std::sync::Arc;

const SET: PlanSettings = PlanSettings { hitsound: 1.0, effect: 1.0, positional: 0.2, always_play_first_combo_break: true };

#[test]
fn a_maps_spinner_setting_answers_before_the_users_skin() {
    let bytes = std::fs::read(root().join("reference/maps/spinner_heavy.osu")).unwrap();
    let map = Arc::new(load_playable(&bytes, &Mods::none()).unwrap());
    let config = |on: bool| Some(osu_skin::SkinConfig::parse(format!("[General]\nSpinnerFrequencyModulate: {}\n", u8::from(on)).as_bytes()));
    let user = || Some(Skin::from_files("user", FileSet::new(), SkinOptions::default()).unwrap());
    let none = plan::build(&map, &SkinLayers { user: user(), ..Default::default() }, SET).unwrap();
    assert!(none.spinner_frequency_modulate, "nobody says: lazer's default is on");
    let off = plan::build(&map, &SkinLayers { user: user(), map_config: config(false), ..Default::default() }, SET).unwrap();
    assert!(!off.spinner_frequency_modulate, "the map's own setting answers first");
    let on = plan::build(&map, &SkinLayers { user: user(), map_config: config(true), ..Default::default() }, SET).unwrap();
    assert!(on.spinner_frequency_modulate);
}

#[test]
fn the_map_sound_skin_carries_the_osu_as_its_config() {
    let osu = std::fs::read(root().join("reference/maps/spinner_heavy.osu")).unwrap();
    let map = load_playable(&osu, &Mods::none()).unwrap();
    let mut text = String::from_utf8_lossy(&osu).into_owned();
    text = text.replacen("[General]", "[General]\nLayeredHitSounds: 0", 1);
    let skin = plan::beatmap_skin(&map, text.as_bytes(), &|_| None);
    assert_eq!(skin.config().layered_hit_sounds(), Some(false));
}

/// lazer: `LegacySkinTransformer.GetSample` silences a layered `LegacyHitSampleInfo` in a skin whose
/// `LayeredHitSounds` config is false, without ending the search for the other samples of the same hit.
/// The slider's tick and sliding-normal samples keep the layered flag through `With("slidertick")` and
/// `With("sliderslide")`, while the whistle and sliding-whistle samples (not layered) still play from the
/// user skin. This is the user-skin boundary the oracle sound-skin capture does not ask (it queries only
/// non-layered samples).
#[test]
fn user_skin_layered_hit_sounds_off_silences_only_the_layered_samples() {
    let map = load_playable(
        b"osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n100,200,1000,2,2,L|380:200,1,280\n",
        &Mods::none(),
    )
    .unwrap();
    let mut files = FileSet::new();
    files.insert_memory("skin.ini", b"[General]\nLayeredHitSounds: 0\n".to_vec());
    for name in ["normal-hitnormal.wav", "normal-hitwhistle.wav", "normal-slidertick.wav", "normal-sliderslide.wav", "normal-sliderwhistle.wav"] {
        files.insert_memory(name, vec![1, 2, 3, 4]);
    }
    let user = Skin::from_files("user", files, SkinOptions::default()).unwrap();
    let plan = plan::build(&map, &SkinLayers { user: Some(user), ..Default::default() }, SET).unwrap();
    let cue = |name| plan.cues.iter().find(|c| c.kind == CueKind::Hit(name)).unwrap_or_else(|| panic!("{name:?} cue"));
    assert_eq!(cue(SampleName::HitNormal).outcome, Outcome::Silent(Layer::Skin), "the layered normal sample is silent and stops the lookup");
    assert_eq!(cue(SampleName::HitWhistle).outcome, Outcome::Found(Layer::Skin), "the whistle is not layered");
    assert_eq!(cue(SampleName::SliderTick).outcome, Outcome::Silent(Layer::Skin), "slidertick inherits the layered flag");
    assert_eq!(cue(SampleName::SliderSlide).outcome, Outcome::Silent(Layer::Skin), "sliderslide inherits the layered flag");
    assert_eq!(cue(SampleName::SliderWhistle).outcome, Outcome::Found(Layer::Skin), "sliderwhistle is derived from the non-layered whistle");
}
