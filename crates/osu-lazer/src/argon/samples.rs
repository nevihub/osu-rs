//! The sample node chain of a hit object, as plain named containers (no sound is played here).
//!
//! lazer: osu.Game/Rulesets/Objects/Drawables/DrawableHitObject.cs (`Samples = new PausableSkinnableSound`),
//! osu.Game/Skinning/SkinnableSound.cs, PoolableSkinnableSample.cs, osu.Framework/Audio/Sample/DrawableSample.cs. The chain per sample is
//! `PoolableSkinnableSample > AudioContainer > Container > DrawableSample` (the two inner containers fill their parent).

use osu_core::HitSample;
use osu_ui::{Axes, Kind, NodeId, Tree};

/// Adds `PausableSkinnableSound > AudioContainer > Container > { PoolableSkinnableSample ... }` under `parent`.
pub fn add_samples(tree: &mut Tree, parent: NodeId, samples: &[HitSample]) -> NodeId {
    let sound = tree.add(parent, Kind::Container);
    tree.set_type_name(sound, "PausableSkinnableSound");
    let audio = tree.add(sound, Kind::Container);
    tree.set_type_name(audio, "AudioContainer");
    let inner = tree.add(audio, Kind::Container);
    tree.set_type_name(inner, "Container");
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
    sound
}

/// The name of the sample the Argon skin resolves (`Gameplay/Argon/<bank>-<name>`): the best lookup name, in the skin's folder.
// shortcut: the first lookup name is taken as found (no check against the skin's sample list), when the sample set of a skin is ported.
pub fn sample_name(s: &HitSample) -> String {
    let first = s.lookup_names().next().map(|n| n.to_string()).unwrap_or_default();
    match first.strip_prefix("Gameplay/") {
        Some(rest) => format!("Gameplay/Argon/{rest}"),
        None => first,
    }
}
