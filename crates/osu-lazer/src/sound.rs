//! `SkinnableSound`: the drawables a sample lives in. They draw nothing and have no size; the oracle dumps them, so the tree has them.
//!
//! lazer: osu.Game/Skinning/SkinnableSound.cs SkinnableSound (`SkinnableSound > AudioContainer > Container > PoolableSkinnableSample >
//! AudioContainer > Container > DrawableSample`)

use osu_ui::*;

/// The nodes of one `SkinnableSound`.
#[derive(Clone, Copy, Debug)]
pub struct SkinnableSound {
    /// The `SkinnableSound` itself (volume transforms and `IsPlaying` are its).
    pub node: NodeId,
    /// The `DrawableSample` at the bottom.
    pub sample: NodeId,
}

/// `new SkinnableSound(new SampleInfo(name))` added to `parent`.
pub fn add_skinnable_sound(tree: &mut Tree, parent: NodeId, sample_name: &str) -> SkinnableSound {
    let node = tree.add(parent, Kind::Container);
    tree.set_type_name(node, "SkinnableSound");
    let audio = tree.add(node, Kind::Container);
    tree.set_type_name(audio, "AudioContainer");
    let container = tree.add(audio, Kind::Container);
    let poolable = tree.add(container, Kind::Container);
    tree.set_type_name(poolable, "PoolableSkinnableSample");
    let inner_audio = tree.add(poolable, Kind::Container);
    tree.set_type_name(inner_audio, "AudioContainer");
    tree.set_relative_size_axes(inner_audio, Axes::BOTH);
    tree.set_width(inner_audio, 1.0);
    tree.set_height(inner_audio, 1.0);
    let inner = tree.add(inner_audio, Kind::Container);
    tree.set_relative_size_axes(inner, Axes::BOTH);
    tree.set_width(inner, 1.0);
    tree.set_height(inner, 1.0);
    let sample = tree.add(inner, Kind::Container);
    tree.set_type_name(sample, "DrawableSample");
    tree.set_name(sample, sample_name);
    SkinnableSound { node, sample }
}
