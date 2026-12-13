//! The sample node chain of a hit object, as plain named containers (no sound is played here).
//!
//! lazer: osu.Game/Rulesets/Objects/Drawables/DrawableHitObject.cs (`Samples = new PausableSkinnableSound`),
//! osu.Game/Skinning/SkinnableSound.cs, PoolableSkinnableSample.cs, osu.Framework/Audio/Sample/DrawableSample.cs. The chain per sample is
//! `PoolableSkinnableSample > AudioContainer > Container > DrawableSample` (the two inner containers fill their parent).

use osu_core::HitSample;
use super::skin::{ArgonSkin, SkinKind};
use osu_ui::{Axes, Kind, NodeId, Tree};

/// Adds `PausableSkinnableSound > AudioContainer > Container > { PoolableSkinnableSample ... }` under `parent`.
pub fn add_samples(tree: &mut Tree, parent: NodeId, samples: &[HitSample]) -> NodeId {
    let sound = add_sound_chain(tree, parent);
    fill_samples(tree, sound, samples);
    sound
}

/// `add_samples` with no sample yet: the chain a pooled drawable keeps (`fill_samples` adds the ones of its hit object).
pub fn add_sound_chain(tree: &mut Tree, parent: NodeId) -> NodeId {
    let sound = tree.add(parent, Kind::Container);
    tree.set_type_name(sound, "PausableSkinnableSound");
    let audio = tree.add(sound, Kind::Container);
    tree.set_type_name(audio, "AudioContainer");
    let inner = tree.add(audio, Kind::Container);
    tree.set_type_name(inner, "Container");
    sound
}

/// The container the `PoolableSkinnableSample`s of a sound chain hang in.
pub fn sample_holder(tree: &Tree, sound: NodeId) -> NodeId {
    let audio = tree.node(sound).children[0];
    tree.node(audio).children[0]
}

/// Adds the samples of a hit object to a chain made by `add_sound_chain` (`DrawableHitObject.OnApply`: `Samples.Samples = ...`).
pub fn fill_samples(tree: &mut Tree, sound: NodeId, samples: &[HitSample]) {
    fill_samples_for(tree, sound, samples, None);
}

/// [`fill_samples`] resolving each sample against `skin` (`None`: Argon's resource list).
pub fn fill_samples_for(tree: &mut Tree, sound: NodeId, samples: &[HitSample], skin: Option<&ArgonSkin>) {
    let inner = sample_holder(tree, sound);
    for s in samples {
        let p = tree.add(inner, Kind::Container);
        tree.set_type_name(p, "PoolableSkinnableSample");
        let a = tree.add(p, Kind::Container);
        tree.set_type_name(a, "AudioContainer");
        tree.set_relative_size_axes(a, Axes::BOTH);
        let c = tree.add(a, Kind::Container);
        tree.set_type_name(c, "Container");
        tree.set_relative_size_axes(c, Axes::BOTH);
        let d = tree.add(c, Kind::Container);
        tree.set_type_name(d, "DrawableSample");
        tree.set_name(d, &sample_name_for(skin, s));
    }
}

/// Removes the samples of a chain (`DrawableHitObject.OnFree`: `Samples.ClearSamples()`).
pub fn clear_samples(tree: &mut Tree, sound: NodeId) {
    let inner = sample_holder(tree, sound);
    while let Some(&c) = tree.node(inner).children.last() {
        tree.remove(c);
    }
}

/// `PausableSkinnableSound.Length`: the longest of the samples, in ms (`DrawableSample.Length`).
/// Argon: PROVEN (the oracle's alive flags of the bonus ticks in spinner_heavy.osu; the lengths are those of the Argon resource files,
/// 13251 and 41345 frames at 44100 Hz). Triangles and a file skin: STRONG (`DrawableSample.Length` is the length of the file the skin chain
/// answers with, `skin.sample_lengths`, which the host measures from the same files its sound plan plays); 0 for a sample nothing has.
pub fn samples_length(skin: &ArgonSkin, samples: &[HitSample]) -> f64 {
    samples
        .iter()
        .map(|s| match skin.sample_lengths.as_ref().and_then(|l| l.get(s)) {
            Some(&length) => length,
            None if skin.kind == SkinKind::Argon => match sample_name_for(Some(skin), s).as_str() {
                "Gameplay/Argon/spinnerbonus" => 13251.0 / 44100.0 * 1000.0,
                "Gameplay/Argon/spinnerbonus-max" => 41345.0 / 44100.0 * 1000.0,
                _ => 0.0,
            },
            None => 0.0,
        })
        .fold(0.0, f64::max)
}

/// Samples shipped in `osu.Game.Resources/Samples/Gameplay/Argon/`.
///
/// lazer: osu.Game/Skinning/ArgonSkin.cs (`ArgonSkin.GetSample`)
const ARGON_RESOURCE_SAMPLES: &[&str] = &[
    "Gameplay/Argon/combobreak",
    "Gameplay/Argon/drum-hitclap",
    "Gameplay/Argon/drum-hitfinish",
    "Gameplay/Argon/drum-hitnormal",
    "Gameplay/Argon/drum-hitwhistle",
    "Gameplay/Argon/drum-sliderslide",
    "Gameplay/Argon/drum-slidertick",
    "Gameplay/Argon/failsound",
    "Gameplay/Argon/failsound-alt",
    "Gameplay/Argon/fountain-loop",
    "Gameplay/Argon/fountain-shoot",
    "Gameplay/Argon/normal-hitclap",
    "Gameplay/Argon/normal-hitfinish",
    "Gameplay/Argon/normal-hitnormal",
    "Gameplay/Argon/normal-hitwhistle",
    "Gameplay/Argon/normal-sliderslide",
    "Gameplay/Argon/normal-slidertick",
    "Gameplay/Argon/normal-sliderwhistle",
    "Gameplay/Argon/rank-down",
    "Gameplay/Argon/rank-up",
    "Gameplay/Argon/soft-hitclap",
    "Gameplay/Argon/soft-hitfinish",
    "Gameplay/Argon/soft-hitnormal",
    "Gameplay/Argon/soft-hitwhistle",
    "Gameplay/Argon/soft-sliderslide",
    "Gameplay/Argon/soft-slidertick",
    "Gameplay/Argon/soft-sliderwhistle",
    "Gameplay/Argon/spinnerbonus",
    "Gameplay/Argon/spinnerbonus-max",
    "Gameplay/Argon/spinnerspin",
];

/// Samples shipped in `osu.Game.Resources/Samples/Gameplay/` (Triangles / default fallback).
///
/// lazer: osu.Game/Skinning/TrianglesSkin.cs (`TrianglesSkin.GetSample`)
const TRIANGLES_RESOURCE_SAMPLES: &[&str] = &[
    "Gameplay/combobreak",
    "Gameplay/drum-hitclap",
    "Gameplay/drum-hitfinish",
    "Gameplay/drum-hitnormal",
    "Gameplay/drum-hitwhistle",
    "Gameplay/drum-sliderslide",
    "Gameplay/drum-slidertick",
    "Gameplay/drum-sliderwhistle",
    "Gameplay/failsound",
    "Gameplay/normal-hitclap",
    "Gameplay/normal-hitfinish",
    "Gameplay/normal-hitnormal",
    "Gameplay/normal-hitwhistle",
    "Gameplay/normal-sliderslide",
    "Gameplay/normal-slidertick",
    "Gameplay/normal-sliderwhistle",
    "Gameplay/soft-hitclap",
    "Gameplay/soft-hitfinish",
    "Gameplay/soft-hitnormal",
    "Gameplay/soft-hitwhistle",
    "Gameplay/soft-sliderslide",
    "Gameplay/soft-slidertick",
    "Gameplay/soft-sliderwhistle",
    "Gameplay/spinnerbonus",
    "Gameplay/spinnerspin",
];

/// Resolves `s` against `skin`'s sample list in `HitSampleInfo.LookupNames` order (`ISkin.GetSample`).
///
/// lazer: osu.Game/Skinning/ArgonSkin.cs GetSample, LegacySkin.cs GetSample, TrianglesSkin.cs GetSample
pub fn sample_name_for(skin: Option<&ArgonSkin>, s: &HitSample) -> String {
    let kind = skin.map_or(SkinKind::Argon, |sk| sk.kind);
    if let Some(set) = skin.and_then(|sk| sk.sample_names.as_ref()) {
        for lookup in s.lookup_names() {
            let l = lookup.to_string();
            match kind {
                SkinKind::Argon => {
                    let argon = l.replace("Gameplay/", "Gameplay/Argon/");
                    if set.contains(&argon) {
                        return argon;
                    }
                    if set.contains(&l) {
                        return l;
                    }
                }
                SkinKind::Legacy => {
                    if set.contains(&l) {
                        return l;
                    }
                    if let Some(tail) = l.rsplit('/').next()
                        && set.contains(tail)
                    {
                        return tail.to_string();
                    }
                }
                SkinKind::Triangles => {
                    if set.contains(&l) {
                        return l;
                    }
                }
            }
        }
        return s.lookup_names().next().map(|n| n.to_string()).unwrap_or_default();
    }

    match kind {
        SkinKind::Argon => {
            for lookup in s.lookup_names() {
                let l = lookup.to_string();
                let argon = l.replace("Gameplay/", "Gameplay/Argon/");
                if ARGON_RESOURCE_SAMPLES.contains(&argon.as_str()) {
                    return argon;
                }
                if TRIANGLES_RESOURCE_SAMPLES.contains(&l.as_str()) {
                    return l;
                }
            }
            let first = s.lookup_names().next().map(|n| n.to_string()).unwrap_or_default();
            first.replace("Gameplay/", "Gameplay/Argon/")
        }
        SkinKind::Triangles => {
            for lookup in s.lookup_names() {
                let l = lookup.to_string();
                if TRIANGLES_RESOURCE_SAMPLES.contains(&l.as_str()) {
                    return l;
                }
            }
            s.lookup_names().next().map(|n| n.to_string()).unwrap_or_default()
        }
        SkinKind::Legacy => s.lookup_names().next().map(|n| n.to_string()).unwrap_or_default(),
    }
}

/// The name of the sample the Argon skin resolves (`Gameplay/Argon/<bank>-<name>`): checks each lookup name against Argon's sample list.
pub fn sample_name(s: &HitSample) -> String {
    sample_name_for(None, s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use osu_core::{Bank, SampleClass, SampleName};

    fn make_hit(name: SampleName, bank: Bank, suffix: Option<i32>) -> HitSample {
        HitSample {
            name,
            bank,
            suffix,
            volume: 100,
            use_beatmap_samples: true,
            editor_auto_bank: false,
            class: SampleClass::Legacy,
            layered: false,
            bank_specified: true,
            filename: None,
        }
    }

    #[test]
    fn argon_lookup_falls_through_missing_banked_names_to_matching_resource() {
        let spin = make_hit(SampleName::SpinnerSpin, Bank::Normal, Some(2));
        assert_eq!(sample_name(&spin), "Gameplay/Argon/spinnerspin");

        // Argon has no drum-sliderwhistle: falls through to Triangles' Gameplay/drum-sliderwhistle.
        let drum_whistle = make_hit(SampleName::SliderWhistle, Bank::Drum, None);
        assert_eq!(sample_name(&drum_whistle), "Gameplay/drum-sliderwhistle");
    }

    #[test]
    fn legacy_skin_sample_list_checks_each_lookup_name_in_order() {
        let tex = osu_ui::Texture::from_rgba("t", "t", vec![255; 4], 1, 1, 1.0).expect("tex");
        let mut skin = ArgonSkin::new(tex);
        skin.kind = SkinKind::Legacy;
        let mut set = std::collections::HashSet::new();
        set.insert("normal-hitnormal".to_string());
        skin.sample_names = Some(std::sync::Arc::new(set));

        let hit = make_hit(SampleName::HitNormal, Bank::Normal, Some(2));
        assert_eq!(sample_name_for(Some(&skin), &hit), "normal-hitnormal");
    }
}
