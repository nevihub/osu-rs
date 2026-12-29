//! The sample node chain of a hit object, as plain named containers (no sound is played here).
//!
//! lazer: osu.Game/Rulesets/Objects/Drawables/DrawableHitObject.cs (`Samples = new PausableSkinnableSound`),
//! osu.Game/Skinning/SkinnableSound.cs, PoolableSkinnableSample.cs, osu.Framework/Audio/Sample/DrawableSample.cs. The chain per sample is
//! `PoolableSkinnableSample > AudioContainer > Container > DrawableSample` (the two inner containers fill their parent).

use osu_core::{HitObject, HitObjectKind, HitSample, NestedKind};
use super::skin::{ArgonSkin, SkinKind};
use osu_ui::{Axes, Kind, NodeId, Tree};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::Arc;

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
/// The resolved name comes from the per-sample cache (see [`cached_name`]): a cache hit clones an `Arc`
/// and allocates nothing here; the one heap copy left is `Tree::set_name`'s own `String` for the node.
pub fn fill_samples_for(tree: &mut Tree, sound: NodeId, samples: &[HitSample], skin: Option<&ArgonSkin>) {
    let inner = sample_holder(tree, sound);
    let mode = mode_of(skin);
    let mut buf = NameBuf::new();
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
        match mode {
            Some(mode) => {
                let name = cached_name(mode, s);
                tree.set_name(d, &name);
            }
            None => {
                resolve_name(&view_of(skin), s, &mut buf);
                tree.set_name(d, buf.as_str());
            }
        }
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
            None if skin.kind == SkinKind::Argon => argon_resource_length(skin, s),
            None => 0.0,
        })
        .fold(0.0, f64::max)
}

/// The length of Argon's two built-in spinner bonus files (`DrawableSample.Length`): compares the resolved
/// name (the per-sample cache when the skin carries no sample list, a stack buffer otherwise) without building it.
fn argon_resource_length(skin: &ArgonSkin, s: &HitSample) -> f64 {
    fn by_name(name: &str) -> f64 {
        match name {
            "Gameplay/Argon/spinnerbonus" => 13251.0 / 44100.0 * 1000.0,
            "Gameplay/Argon/spinnerbonus-max" => 41345.0 / 44100.0 * 1000.0,
            _ => 0.0,
        }
    }
    match mode_of(Some(skin)) {
        Some(mode) => by_name(&cached_name(mode, s)),
        None => {
            let mut buf = NameBuf::new();
            resolve_name(&view_of(Some(skin)), s, &mut buf);
            by_name(buf.as_str())
        }
    }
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

/// How a sample resolves when the skin carries no sample list of its own (`skin.sample_names` is `None`, or
/// there is no skin): a pure function of the sample, so its answer is cached per `HitSample` (see [`cached_name`]).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum NameMode {
    Argon,
    Triangles,
    Legacy,
}

fn mode_of(skin: Option<&ArgonSkin>) -> Option<NameMode> {
    match skin {
        None => Some(NameMode::Argon),
        Some(sk) if sk.sample_names.is_none() => Some(match sk.kind {
            SkinKind::Argon => NameMode::Argon,
            SkinKind::Triangles => NameMode::Triangles,
            SkinKind::Legacy => NameMode::Legacy,
        }),
        Some(_) => None,
    }
}

/// The resolved name of `s` in `mode`, computed once per distinct sample and then shared: the cache is filled
/// at map load ([`warm_sample_names`]), so creating a hit object (which fills its samples' nodes) only clones
/// the `Arc`. The cache grows with the distinct samples ever resolved on this thread (banks × names × suffixes
/// of the maps played; a few hundred entries). A skin with its own sample list (`mode_of` is `None`) is not
/// cached: its answer depends on the list, not on the sample alone.
fn cached_name(mode: NameMode, s: &HitSample) -> Arc<str> {
    thread_local! {
        // Split by mode so hits borrow even samples with a long custom filename.
        static NAME_CACHE: RefCell<[HashMap<HitSample, Arc<str>>; 3]> = RefCell::new(Default::default());
    }
    NAME_CACHE.with(|cache| {
        if let Some(name) = cache.borrow()[mode as usize].get(s) {
            return Arc::clone(name);
        }
        let view = SkinView { kind: match mode { NameMode::Argon => SkinKind::Argon, NameMode::Triangles => SkinKind::Triangles, NameMode::Legacy => SkinKind::Legacy }, set: None };
        let mut buf = NameBuf::new();
        resolve_name(&view, s, &mut buf);
        let name: Arc<str> = Arc::from(buf.as_str());
        cache.borrow_mut()[mode as usize].insert(s.clone(), Arc::clone(&name));
        name
    })
}

/// Resolves every sample of `objects` (the names hit-object creation fills its sample nodes with, always the
/// Argon resource resolution of [`fill_samples`]) into the cache: called at map load, so creation during play
/// never resolves a name.
pub fn warm_sample_names(objects: &[HitObject]) {
    for o in objects {
        for s in &o.samples {
            cached_name(NameMode::Argon, s);
        }
        match &o.kind {
            HitObjectKind::Circle => {}
            HitObjectKind::Slider(sl) => {
                for s in sl.tail_samples.iter().chain(&sl.sliding_samples) {
                    cached_name(NameMode::Argon, s);
                }
                // All ticks use the same sample. Heads and repeats have separate node samples.
                let mut have_tick = false;
                for (k, nested) in sl.nested.iter().enumerate() {
                    if nested.kind == NestedKind::Tick {
                        if have_tick { continue; }
                        have_tick = true;
                    }
                    for s in sl.nested_samples(k) {
                        cached_name(NameMode::Argon, s);
                    }
                }
            }
            HitObjectKind::Spinner(sp) => {
                for s in sp.spinning_samples.iter().chain(std::iter::once(&sp.bonus_max_sample)).chain(std::iter::once(&sp.bonus_sample)) {
                    cached_name(NameMode::Argon, s);
                }
            }
        }
    }
}

/// A lookup name being resolved: stack storage for the usual short names, heap only for a long file name.
struct NameBuf {
    small: [u8; 128],
    len: usize,
    big: Option<Vec<u8>>,
}

impl NameBuf {
    fn new() -> NameBuf {
        NameBuf { small: [0; 128], len: 0, big: None }
    }

    fn clear(&mut self) {
        self.len = 0;
        if let Some(b) = &mut self.big {
            b.clear();
        }
    }

    fn as_str(&self) -> &str {
        // every write is a `&str` slice or an ASCII literal, so the bytes stay valid UTF-8
        match &self.big {
            Some(b) => std::str::from_utf8(b).expect("lookup name bytes are UTF-8"),
            None => std::str::from_utf8(&self.small[..self.len]).expect("lookup name bytes are UTF-8"),
        }
    }

    fn copy_from(&mut self, other: &NameBuf) {
        self.clear();
        let _ = self.write_str(other.as_str());
    }
}

impl std::fmt::Write for NameBuf {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        if let Some(b) = &mut self.big {
            b.extend_from_slice(s.as_bytes());
            return Ok(());
        }
        if self.len + s.len() <= self.small.len() {
            self.small[self.len..self.len + s.len()].copy_from_slice(s.as_bytes());
            self.len += s.len();
        } else {
            let mut b = Vec::with_capacity(self.len + s.len());
            b.extend_from_slice(&self.small[..self.len]);
            b.extend_from_slice(s.as_bytes());
            self.big = Some(b);
        }
        Ok(())
    }
}

/// `lookup` with every `Gameplay/` segment rewritten to `Gameplay/Argon/` (lazer: ArgonSkin's sample lookup),
/// written into `out` instead of allocating the replaced string.
fn argon_variant(lookup: &str, out: &mut NameBuf) {
    out.clear();
    let mut rest = lookup;
    while let Some(i) = rest.find("Gameplay/") {
        let _ = out.write_str(&rest[..i]);
        let _ = out.write_str("Gameplay/Argon/");
        rest = &rest[i + "Gameplay/".len()..];
    }
    let _ = out.write_str(rest);
}

/// What [`resolve_name`] needs of a skin: its kind and, when it carries one, its sample list.
struct SkinView<'a> {
    kind: SkinKind,
    set: Option<&'a HashSet<String>>,
}

fn view_of(skin: Option<&ArgonSkin>) -> SkinView<'_> {
    match skin {
        None => SkinView { kind: SkinKind::Argon, set: None },
        Some(sk) => SkinView { kind: sk.kind, set: sk.sample_names.as_deref() },
    }
}

/// Resolves `s` in `HitSampleInfo.LookupNames` order (`ISkin.GetSample`) into `out`, building each lookup
/// name on the stack instead of allocating it per lookup.
///
/// lazer: osu.Game/Skinning/ArgonSkin.cs GetSample, LegacySkin.cs GetSample, TrianglesSkin.cs GetSample
fn resolve_name(view: &SkinView<'_>, s: &HitSample, out: &mut NameBuf) {
    fn first_lookup(s: &HitSample, out: &mut NameBuf) {
        out.clear();
        if let Some(first) = s.lookup_names().next() {
            let _ = write!(out, "{first}");
        }
    }
    let mut l = NameBuf::new();
    let mut argon = NameBuf::new();
    if let Some(set) = view.set {
        for lookup in s.lookup_names() {
            l.clear();
            let _ = write!(l, "{lookup}");
            match view.kind {
                SkinKind::Argon => {
                    argon_variant(l.as_str(), &mut argon);
                    if set.contains(argon.as_str()) {
                        out.copy_from(&argon);
                        return;
                    }
                    if set.contains(l.as_str()) {
                        out.copy_from(&l);
                        return;
                    }
                }
                SkinKind::Legacy => {
                    if set.contains(l.as_str()) {
                        out.copy_from(&l);
                        return;
                    }
                    if let Some(tail) = l.as_str().rsplit('/').next()
                        && set.contains(tail)
                    {
                        out.clear();
                        let _ = out.write_str(tail);
                        return;
                    }
                }
                SkinKind::Triangles => {
                    if set.contains(l.as_str()) {
                        out.copy_from(&l);
                        return;
                    }
                }
            }
        }
        first_lookup(s, out);
        return;
    }

    match view.kind {
        SkinKind::Argon => {
            for lookup in s.lookup_names() {
                l.clear();
                let _ = write!(l, "{lookup}");
                argon_variant(l.as_str(), &mut argon);
                if ARGON_RESOURCE_SAMPLES.contains(&argon.as_str()) {
                    out.copy_from(&argon);
                    return;
                }
                if TRIANGLES_RESOURCE_SAMPLES.contains(&l.as_str()) {
                    out.copy_from(&l);
                    return;
                }
            }
            l.clear();
            if let Some(first) = s.lookup_names().next() {
                let _ = write!(l, "{first}");
            }
            argon_variant(l.as_str(), out);
        }
        SkinKind::Triangles => {
            for lookup in s.lookup_names() {
                l.clear();
                let _ = write!(l, "{lookup}");
                if TRIANGLES_RESOURCE_SAMPLES.contains(&l.as_str()) {
                    out.copy_from(&l);
                    return;
                }
            }
            first_lookup(s, out);
        }
        SkinKind::Legacy => first_lookup(s, out),
    }
}

/// Resolves `s` against `skin`'s sample list in `HitSampleInfo.LookupNames` order (`ISkin.GetSample`).
///
/// lazer: osu.Game/Skinning/ArgonSkin.cs GetSample, LegacySkin.cs GetSample, TrianglesSkin.cs GetSample
pub fn sample_name_for(skin: Option<&ArgonSkin>, s: &HitSample) -> String {
    match mode_of(skin) {
        Some(mode) => cached_name(mode, s).to_string(),
        None => {
            let mut buf = NameBuf::new();
            resolve_name(&view_of(skin), s, &mut buf);
            buf.as_str().to_string()
        }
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

    #[test]
    fn a_cached_sample_is_shared_within_its_mode_only() {
        let a = make_hit(SampleName::HitNormal, Bank::Normal, Some(2));
        let first = cached_name(NameMode::Argon, &a);
        let legacy = cached_name(NameMode::Legacy, &a);
        assert!(!Arc::ptr_eq(&first, &legacy));
        assert_ne!(&*first, &*legacy);
        assert!(Arc::ptr_eq(&first, &cached_name(NameMode::Argon, &a.clone())));
    }
}
