//! The sample node chain of a hit object, as plain named containers (no sound is played here).
//!
//! lazer: osu.Game/Rulesets/Objects/Drawables/DrawableHitObject.cs (`Samples = new PausableSkinnableSound`),
//! osu.Game/Skinning/SkinnableSound.cs, PoolableSkinnableSample.cs, osu.Framework/Audio/Sample/DrawableSample.cs. The chain per sample is
//! `PoolableSkinnableSample > AudioContainer > Container > DrawableSample` (the two inner containers fill their parent).

use osu_core::HitSample;
use super::skin::{sample_key, ArgonSkin, SkinKind};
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
        tree.set_name(d, &sample_name(s));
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
        .map(|s| match skin.kind {
            SkinKind::Argon => match sample_name(s).as_str() {
                "Gameplay/Argon/spinnerbonus" => 13251.0 / 44100.0 * 1000.0,
                "Gameplay/Argon/spinnerbonus-max" => 41345.0 / 44100.0 * 1000.0,
                _ => 0.0,
            },
            _ => skin.sample_lengths.as_ref().and_then(|l| l.get(&sample_key(s))).copied().unwrap_or(0.0),
        })
        .fold(0.0, f64::max)
}

/// The name of the sample the Argon skin resolves (`Gameplay/Argon/<bank>-<name>`): the best lookup name, in the skin's folder.
// shortcut: the first lookup name is taken as found (no check against the skin's sample list), when the sample set of a skin is ported.
pub fn sample_name(s: &HitSample) -> String {
    // PROVEN (oracle `player --skin argon`, spinner_heavy.osu): the Argon resources have no banked spinner samples; `spinnerspin` and
    // `spinnerbonus-max` resolve to the bankless `Gameplay/Argon/<name>`.
    // shortcut: the spinner lookups are matched by name, not against the Argon sample list, when the sample set of a skin is ported.
    let spinner = s.lookup_names().map(|n| n.to_string()).find(|n| n.strip_prefix("Gameplay/").is_some_and(|r| r.starts_with("spinner")));
    let first = spinner.or_else(|| s.lookup_names().next().map(|n| n.to_string())).unwrap_or_default();
    match first.strip_prefix("Gameplay/") {
        Some(rest) => format!("Gameplay/Argon/{rest}"),
        None => first,
    }
}
