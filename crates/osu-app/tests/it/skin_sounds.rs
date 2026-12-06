//! Which sample file lazer's skins resolve a hit sound to, for the built-in skins.
//!
//! lazer: `ArgonSkin.GetSample` (`Gameplay/Argon/..` resources, then the bare name), `ArgonProSkin.GetSample`
//! (`Gameplay/ArgonPro/..`, `Gameplay/Argon/..`, bare), `TrianglesSkin.GetSample` (bare), and `SkinManager.AllSources`
//! (the selected skin, lazer's classic skin behind a folder skin, the Triangles skin last). STRONG: read in the source; the
//! oracle has no audio device to ask. The tables below are written by hand from those lookups over the resource list
//! of `osu.Game.Resources` (`Samples/Gameplay/..`), and a second test checks that list against the extracted files.

use osu_app::sounds::plan::{Builtin, Layers, Resources, SkinLayers};
use osu_app::sounds::{Layer, Outcome};
use osu_core::{Bank, HitSample, SampleClass, SampleName};
use osu_skin::{FileSet, Skin, SkinOptions};
use std::collections::{BTreeSet, HashMap};

/// Every `Samples.Gameplay.*` file lazer's resources hold.
const GAMEPLAY: &str = "Gameplay.Argon.combobreak.wav Gameplay.Argon.drum-hitclap.wav Gameplay.Argon.drum-hitfinish.wav Gameplay.Argon.drum-hitnormal.wav Gameplay.Argon.drum-hitwhistle.wav Gameplay.Argon.drum-sliderslide.wav Gameplay.Argon.drum-slidertick.wav Gameplay.Argon.failsound-alt.wav Gameplay.Argon.failsound.wav Gameplay.Argon.fountain-loop.wav Gameplay.Argon.fountain-shoot.wav Gameplay.Argon.normal-hitclap.wav Gameplay.Argon.normal-hitfinish.wav Gameplay.Argon.normal-hitnormal.wav Gameplay.Argon.normal-hitwhistle.wav Gameplay.Argon.normal-sliderslide.wav Gameplay.Argon.normal-slidertick.wav Gameplay.Argon.normal-sliderwhistle.wav Gameplay.Argon.rank-down.wav Gameplay.Argon.rank-up.wav Gameplay.Argon.soft-hitclap.wav Gameplay.Argon.soft-hitfinish.wav Gameplay.Argon.soft-hitnormal.wav Gameplay.Argon.soft-hitwhistle.wav Gameplay.Argon.soft-sliderslide.wav Gameplay.Argon.soft-slidertick.wav Gameplay.Argon.soft-sliderwhistle.wav Gameplay.Argon.spinnerbonus-max.wav Gameplay.Argon.spinnerbonus.wav Gameplay.Argon.spinnerspin.wav Gameplay.Argon.taiko-drum-hitclap.wav Gameplay.Argon.taiko-drum-hitnormal.wav Gameplay.Argon.taiko-normal-hitclap.wav Gameplay.Argon.taiko-normal-hitnormal.wav Gameplay.Argon.taiko-soft-hitclap.wav Gameplay.Argon.taiko-soft-hitnormal.wav Gameplay.Argon.taiko-strong-hitclap.wav Gameplay.Argon.taiko-strong-hitflourish.wav Gameplay.Argon.taiko-strong-hitnormal.wav Gameplay.ArgonPro.drum-hitclap.wav Gameplay.ArgonPro.drum-hitfinish.wav Gameplay.ArgonPro.drum-hitnormal.wav Gameplay.ArgonPro.drum-hitwhistle.wav Gameplay.ArgonPro.drum-sliderslide.wav Gameplay.ArgonPro.drum-slidertick.wav Gameplay.ArgonPro.drum-sliderwhistle.wav Gameplay.ArgonPro.normal-hitclap.wav Gameplay.ArgonPro.normal-hitfinish.wav Gameplay.ArgonPro.normal-hitnormal.wav Gameplay.ArgonPro.normal-hitwhistle.wav Gameplay.ArgonPro.normal-sliderslide.wav Gameplay.ArgonPro.normal-slidertick.wav Gameplay.ArgonPro.normal-sliderwhistle.wav Gameplay.ArgonPro.soft-hitclap.wav Gameplay.ArgonPro.soft-hitfinish.wav Gameplay.ArgonPro.soft-hitnormal.wav Gameplay.ArgonPro.soft-hitwhistle.wav Gameplay.ArgonPro.soft-sliderslide.wav Gameplay.ArgonPro.soft-slidertick.wav Gameplay.ArgonPro.soft-sliderwhistle.wav Gameplay.catch-banana.wav Gameplay.combobreak.mp3 Gameplay.drum-hitclap.wav Gameplay.drum-hitfinish.wav Gameplay.drum-hitnormal.wav Gameplay.drum-hitwhistle.wav Gameplay.drum-sliderslide.wav Gameplay.drum-slidertick.wav Gameplay.drum-sliderwhistle.wav Gameplay.failsound.wav Gameplay.nightcore-clap.wav Gameplay.nightcore-finish.wav Gameplay.nightcore-hat.wav Gameplay.nightcore-kick.wav Gameplay.normal-hitclap.wav Gameplay.normal-hitfinish.wav Gameplay.normal-hitnormal.wav Gameplay.normal-hitwhistle.wav Gameplay.normal-sliderslide.wav Gameplay.normal-slidertick.wav Gameplay.normal-sliderwhistle.wav Gameplay.pause-loop.mp3 Gameplay.restart.wav Gameplay.resume-countdown.wav Gameplay.sectionfail.mp3 Gameplay.sectionpass.mp3 Gameplay.soft-hitclap.wav Gameplay.soft-hitfinish.wav Gameplay.soft-hitnormal.wav Gameplay.soft-hitwhistle.wav Gameplay.soft-sliderslide.wav Gameplay.soft-slidertick.wav Gameplay.soft-sliderwhistle.wav Gameplay.spinnerbonus.wav Gameplay.spinnerspin.wav";

/// A wav with one sample of data, so it is not silent.
fn wav() -> Vec<u8> {
    let mut v = b"RIFF".to_vec();
    v.extend(40u32.to_le_bytes());
    v.extend(b"WAVEfmt ");
    v.extend(16u32.to_le_bytes());
    v.extend([1, 0, 1, 0]);
    v.extend(44100u32.to_le_bytes());
    v.extend(88200u32.to_le_bytes());
    v.extend([2, 0, 16, 0]);
    v.extend(b"data");
    v.extend(4u32.to_le_bytes());
    v.extend([1, 2, 3, 4]);
    v
}

fn memory() -> Resources {
    Resources::Memory(GAMEPLAY.split(' ').map(|n| (format!("Samples.{n}"), wav())).collect::<HashMap<_, _>>())
}

fn hit(name: SampleName, bank: Bank, suffix: Option<i32>) -> HitSample {
    HitSample {
        name,
        bank,
        suffix,
        volume: 100,
        use_beatmap_samples: false,
        editor_auto_bank: true,
        class: SampleClass::Legacy,
        layered: false,
        bank_specified: true,
        filename: None,
    }
}

fn layers(builtin: Option<Builtin>) -> SkinLayers {
    SkinLayers { builtin, resources: Some(memory()), ..Default::default() }
}

/// The file a hit resolves to, or `none`.
fn file_of(l: &SkinLayers, s: &HitSample) -> (String, Option<Layer>) {
    let r = l.hit(s).unwrap();
    match (r.outcome, r.file) {
        (Outcome::Found(layer), Some((f, _))) => (f, Some(layer)),
        (Outcome::NotFound, None) => ("none".into(), None),
        (o, f) => panic!("unexpected {o:?} {f:?}"),
    }
}

use Bank::{Drum, Normal, Soft};
use SampleName::*;

#[test]
fn argon_resolves_its_own_samples_first() {
    let l = layers(Some(Builtin::Argon));
    // (sample, expected file). The 2 suffix has no file anywhere, so the bank name answers.
    let table = [
        (hit(HitNormal, Normal, None), "Samples.Gameplay.Argon.normal-hitnormal.wav"),
        (hit(HitNormal, Soft, Some(2)), "Samples.Gameplay.Argon.soft-hitnormal.wav"),
        (hit(HitWhistle, Drum, None), "Samples.Gameplay.Argon.drum-hitwhistle.wav"),
        (hit(HitFinish, Soft, None), "Samples.Gameplay.Argon.soft-hitfinish.wav"),
        (hit(HitClap, Drum, Some(3)), "Samples.Gameplay.Argon.drum-hitclap.wav"),
        (hit(SliderTick, Drum, None), "Samples.Gameplay.Argon.drum-slidertick.wav"),
        (hit(SliderSlide, Soft, None), "Samples.Gameplay.Argon.soft-sliderslide.wav"),
        (hit(SliderWhistle, Normal, None), "Samples.Gameplay.Argon.normal-sliderwhistle.wav"),
        // Argon has no drum slider whistle: the next lookup spelling is the bare resource of the Triangles skin.
        (hit(SliderWhistle, Drum, None), "Samples.Gameplay.drum-sliderwhistle.wav"),
        // The spinner samples have no bank in Argon: the bank names miss and `Gameplay/spinnerspin` finds them.
        (hit(SpinnerSpin, Normal, None), "Samples.Gameplay.Argon.spinnerspin.wav"),
        (hit(SpinnerBonus, Soft, None), "Samples.Gameplay.Argon.spinnerbonus.wav"),
    ];
    for (s, want) in table {
        let (file, layer) = file_of(&l, &s);
        assert_eq!(file, want, "{:?} {:?} {:?}", s.name, s.bank, s.suffix);
        assert_eq!(layer, Some(Layer::Resources));
    }
}

#[test]
fn argon_pro_prefers_its_own_then_argon() {
    let l = layers(Some(Builtin::ArgonPro));
    let table = [
        (hit(HitNormal, Normal, None), "Samples.Gameplay.ArgonPro.normal-hitnormal.wav"),
        (hit(SliderWhistle, Drum, None), "Samples.Gameplay.ArgonPro.drum-sliderwhistle.wav"),
        (hit(HitClap, Soft, Some(2)), "Samples.Gameplay.ArgonPro.soft-hitclap.wav"),
        // Argon Pro has no spinner samples: Argon's answer.
        (hit(SpinnerSpin, Drum, None), "Samples.Gameplay.Argon.spinnerspin.wav"),
        (hit(SpinnerBonus, Normal, None), "Samples.Gameplay.Argon.spinnerbonus.wav"),
    ];
    for (s, want) in table {
        assert_eq!(file_of(&l, &s).0, want, "{:?} {:?} {:?}", s.name, s.bank, s.suffix);
    }
}

#[test]
fn triangles_uses_the_bare_resources() {
    let l = layers(Some(Builtin::Triangles));
    let table = [
        (hit(HitNormal, Normal, None), "Samples.Gameplay.normal-hitnormal.wav"),
        (hit(HitWhistle, Soft, Some(2)), "Samples.Gameplay.soft-hitwhistle.wav"),
        (hit(SliderWhistle, Drum, None), "Samples.Gameplay.drum-sliderwhistle.wav"),
        (hit(SpinnerSpin, Normal, None), "Samples.Gameplay.spinnerspin.wav"),
        (hit(SpinnerBonus, Drum, None), "Samples.Gameplay.spinnerbonus.wav"),
    ];
    for (s, want) in table {
        assert_eq!(file_of(&l, &s).0, want, "{:?} {:?} {:?}", s.name, s.bank, s.suffix);
    }
}

#[test]
fn a_folder_skin_ends_at_the_triangles_resources() {
    // A skin with one file: that sample comes from it, the rest from lazer's Triangles resources
    // (`SkinManager.AllSources`: the skin, then the Triangles skin; no classic skin in this table).
    let mut files = FileSet::new();
    files.insert_memory("normal-hitnormal.wav", wav());
    let user = Skin::from_files("t", files, SkinOptions::default()).unwrap();
    let l = SkinLayers { user: Some(user), resources: Some(memory()), ..Default::default() };
    let (f, layer) = file_of(&l, &hit(HitNormal, Normal, None));
    assert_eq!((f.as_str(), layer), ("normal-hitnormal.wav", Some(Layer::Skin)));
    let (f, layer) = file_of(&l, &hit(HitClap, Drum, None));
    assert_eq!((f.as_str(), layer), ("Samples.Gameplay.drum-hitclap.wav", Some(Layer::Resources)));
    // No resources and no files: nothing, as lazer plays nothing.
    let none = SkinLayers::default();
    assert_eq!(file_of(&none, &hit(HitClap, Drum, None)).0, "none");
}

#[test]
fn the_combo_break_sample_follows_the_skin() {
    let want = [
        (Builtin::Argon, "Samples.Gameplay.Argon.combobreak.wav"),
        // Argon Pro has none: Argon's.
        (Builtin::ArgonPro, "Samples.Gameplay.Argon.combobreak.wav"),
        (Builtin::Triangles, "Samples.Gameplay.combobreak.mp3"),
    ];
    for (b, file) in want {
        let r = layers(Some(b)).plain("Gameplay/combobreak").unwrap();
        assert_eq!(r.outcome, Outcome::Found(Layer::Resources));
        assert_eq!(r.file.unwrap().0, file, "{b:?}");
    }
}

#[test]
fn the_listed_resources_are_what_is_extracted() {
    let Some(dir) = osu_app::skin::asset_dir() else {
        assert!(std::env::var_os("OSU_RS_ALLOW_SKIP").is_some(), "lazer's resources are not extracted; set OSU_RS_ALLOW_SKIP=1 to skip");
        return;
    };
    let on_disk: BTreeSet<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| n.strip_prefix("Samples.").map(str::to_string))
        .filter(|n| n.starts_with("Gameplay."))
        .collect();
    let listed: BTreeSet<String> = GAMEPLAY.split(' ').map(str::to_string).collect();
    assert_eq!(on_disk, listed);
}
