//! The sound plan: for every sound of a map, which file plays it, how loud and from which side.
//!
//! Built once when the map loads. The play path then only looks cues up in tables: no text, no search, no
//! allocation.
//!
//! Which file (lazer's order, STRONG: read in the source):
//! 1. The map's own sound files, only when lazer's `BeatmapHitsounds` is on (`BeatmapSkinProvidingContainer.
//!    AllowSampleLookup`), and then only for samples with `UseBeatmapSamples` (`LegacyBeatmapSkin.GetSample`),
//!    asking for the custom bank suffix (`UseCustomSampleBanks`).
//! 2. The user's skin, ignoring the custom bank suffix (`LegacySkin.GetSample`, `getLegacyLookupNames`).
//! 3. lazer's classic skin (the fall-back folder), then lazer's own sample resources (`ArgonSkin`, `ArgonProSkin` and `TrianglesSkin` `GetSample`:
//!    `Gameplay/Argon/..` then the bare name; the Triangles skin is the last layer for every skin).
//!
//! With `BeatmapHitsounds` off step 1 is skipped for every hit sound, so a sample with a custom bank suffix
//! (`soft-hitnormal2`) looks for `soft-hitnormal` and the bank-less name in the skin instead.
//!
//! How loud: the sample's own volume, at least 5 % (`DrawableHitObject.MINIMUM_SAMPLE_VOLUME`) and at most 100 %
//! (lazer sets `AudioAdjustments.Volume`, whose `MaxValue` is 1), applied by `SkinnableSound`, times lazer's hitsound volume setting.
//!
//! From which side: `DrawableHitObject.CalculateSamplePlaybackBalance` of the object's horizontal position.

use osu_core::{HitObjectKind, HitSample, NestedKind, PlayableBeatmap, SampleName, Vec2, PLAYFIELD_SIZE};
use osu_skin::{fallback_sample_names, Skin};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// lazer: `DrawableHitObject.MINIMUM_SAMPLE_VOLUME`.
pub const MINIMUM_SAMPLE_VOLUME: i32 = 5;

/// Where a sound file was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Layer {
    /// The map's own files (lazer's beatmap skin).
    Beatmap,
    /// The user's skin.
    Skin,
    /// lazer's classic skin, the fall-back folder.
    Fallback,
    /// lazer's own sample resources: the built-in skin's (Argon, Argon Pro) or the Triangles skin's, the last layer.
    Resources,
}

impl Layer {
    pub fn name(self) -> &'static str {
        match self {
            Layer::Beatmap => "beatmap",
            Layer::Skin => "skin",
            Layer::Fallback => "fall-back",
            Layer::Resources => "lazer resources",
        }
    }
}

/// What the lookup of one sample ended with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// A sound file, from this layer.
    Found(Layer),
    /// A file with no sound in it, or a layered sound the skin switches off: lazer stops looking and plays nothing.
    Silent(Layer),
    /// No layer has any of the names: lazer plays nothing.
    NotFound,
}

/// What a cue is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CueKind {
    Hit(SampleName),
    ComboBreak,
}

impl CueKind {
    /// Number of kinds, for tables indexed by [`CueKind::index`].
    pub const COUNT: usize = 11;

    pub fn index(self) -> usize {
        match self {
            CueKind::Hit(n) => match n {
                SampleName::HitNormal => 0,
                SampleName::HitWhistle => 1,
                SampleName::HitFinish => 2,
                SampleName::HitClap => 3,
                SampleName::SliderTick => 4,
                SampleName::SliderSlide => 5,
                SampleName::SliderWhistle => 6,
                SampleName::SpinnerSpin => 7,
                SampleName::SpinnerBonus => 8,
                SampleName::SpinnerBonusMax => 9,
            },
            CueKind::ComboBreak => 10,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            CueKind::Hit(n) => n.as_str(),
            CueKind::ComboBreak => "combobreak",
        }
    }

    pub fn all() -> [CueKind; Self::COUNT] {
        use SampleName::*;
        [
            CueKind::Hit(HitNormal),
            CueKind::Hit(HitWhistle),
            CueKind::Hit(HitFinish),
            CueKind::Hit(HitClap),
            CueKind::Hit(SliderTick),
            CueKind::Hit(SliderSlide),
            CueKind::Hit(SliderWhistle),
            CueKind::Hit(SpinnerSpin),
            CueKind::Hit(SpinnerBonus),
            CueKind::Hit(SpinnerBonusMax),
            CueKind::ComboBreak,
        ]
    }
}

/// One sound the game can ask for: a sample of one object part with its loudness and side.
#[derive(Clone, Debug)]
pub struct Cue {
    pub kind: CueKind,
    pub outcome: Outcome,
    /// Index into [`SoundPlan::files`]; `None` for silent and missing sounds.
    pub file: Option<u32>,
    /// The lookup name that matched; for a missing sound the first name lazer asked for.
    pub lookup: Arc<str>,
    /// 0 to 1: the sample's volume (at least 5 %) times the hitsound volume. Master volume is the audio bus.
    pub volume: f32,
    /// -1 to 1, from the object's horizontal position. Loops get theirs from the moving ball (0 for spinners).
    pub balance: f32,
}

/// A run of cues in [`SoundPlan::cues`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub start: u32,
    pub len: u32,
}

impl Span {
    pub fn range(self) -> std::ops::Range<usize> {
        self.start as usize..(self.start + self.len) as usize
    }
}

/// The cues of one hit object.
#[derive(Clone, Debug, Default)]
pub struct ObjectCues {
    /// A circle's samples when hit; a spinner's when it ends hit. (A slider has none of its own.)
    pub hit: Span,
    /// A slider: the samples of each nested object by index into `Slider::nested` (head, tick, repeat; the tail has none).
    pub parts: Vec<Span>,
    /// A slider: the samples it plays itself when it ends with its tail hit.
    pub tail: Span,
    /// A slider's sliding loops, or a spinner's spinning loop.
    pub looping: Span,
    /// A spinner: the sound of each bonus tick.
    pub bonus: Span,
    /// A spinner: the sound of each extra spin after every tick is used up.
    pub bonus_max: Span,
    /// A slider: the horizontal centre of its path in playfield pixels (lazer: the drawable's draw quad centre).
    pub centre_x: f32,
}

/// A distinct sound file the plan needs loaded into the audio engine.
#[derive(Clone)]
pub struct PlanFile {
    pub layer: Layer,
    /// The file name as the layer lists it.
    pub name: String,
    /// Shared by the plan, the decode worker and the RIFF fallback.
    pub bytes: Arc<Vec<u8>>,
}

/// Facts about the lookups, for the report.
#[derive(Clone, Debug, Default)]
pub struct PlanStats {
    /// Distinct samples (by lookup names) that resolved to each outcome.
    pub in_beatmap: usize,
    pub in_skin: usize,
    pub in_fallback: usize,
    pub silent: usize,
    pub not_found: usize,
    /// The first lookup name of every sample nothing had.
    pub missing_names: Vec<String>,
}

/// Everything the play path needs.
pub struct SoundPlan {
    pub cues: Vec<Cue>,
    pub files: Vec<PlanFile>,
    /// By index into `PlayableBeatmap::objects`.
    pub objects: Vec<ObjectCues>,
    /// lazer: `ComboEffects` plays `Gameplay/combobreak`.
    pub combo_break: Option<u32>,
    pub positional: f32,
    pub always_play_first_combo_break: bool,
    /// lazer: `SpinnerFrequencyModulate` of the skin.
    pub spinner_frequency_modulate: bool,
    pub stats: PlanStats,
}

/// The settings a plan is built with.
#[derive(Clone, Copy, Debug)]
pub struct PlanSettings {
    /// lazer: `HitsoundVolume`.
    pub hitsound: f32,
    /// lazer: `VolumeEffect`, for the combo break sound.
    pub effect: f32,
    /// lazer: `PositionalHitsoundsLevel`.
    pub positional: f32,
    pub always_play_first_combo_break: bool,
}

/// One answer of the layers.
pub struct Resolved {
    pub outcome: Outcome,
    /// The lookup name that matched (or the first one asked for).
    pub lookup: String,
    /// The file as the layer lists it, with its bytes, for a found sound.
    pub file: Option<(String, Vec<u8>)>,
}

/// Where sounds are looked for. Real implementation: [`SkinLayers`].
pub trait Layers {
    /// A hit sample, lazer's `GetSample(HitSampleInfo)` through every layer.
    fn hit(&self, s: &HitSample) -> Result<Resolved, String>;
    /// A sample that is no hit sample (`SampleInfo`), looked up by name.
    fn plain(&self, name: &str) -> Result<Resolved, String>;
    /// lazer: the skin's `SpinnerFrequencyModulate` (true when no skin says).
    fn spinner_frequency_modulate(&self) -> bool {
        true
    }
}

/// lazer: `LegacySkin.getLegacyLookupNames` followed by `getFallbackSampleNames`, over the names `s` asks for.
/// `use_custom_sample_banks` is true for a beatmap skin and false for the user's skin.
pub fn legacy_lookup_names(s: &HitSample, use_custom_sample_banks: bool) -> Vec<String> {
    let base: Vec<String> = s.lookup_names().map(|n| n.to_string()).collect();
    let mut names = fallback_sample_names(&base);
    if let Some(suffix) = s.suffix.map(|n| n.to_string()).filter(|n| !n.is_empty()) {
        // lazer: a skin that can use custom banks must use the suffix; one that cannot must not.
        names.retain(|n| n.ends_with(&suffix) == use_custom_sample_banks);
    }
    // lazer: also for compatibility, the bank-less "universal" name is the last resort.
    names.push(s.name.as_str().to_string());
    names
}

/// A built-in skin of lazer that has samples of its own and no sound files in a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Builtin {
    /// lazer: `ArgonSkin.GetSample`: `Gameplay/Argon/..` in the resources, then the bare name.
    Argon,
    /// lazer: `ArgonProSkin.GetSample`: `Gameplay/ArgonPro/..`, `Gameplay/Argon/..`, then the bare name.
    ArgonPro,
    /// lazer: `TrianglesSkin.GetSample`: the bare name in the resources.
    Triangles,
}

impl Builtin {
    /// The skin a lazer skin class name stands for (`osu.Game.Skinning.ArgonSkin`); `None` for any other class.
    pub fn of_class(class: &str) -> Option<Builtin> {
        match class.rsplit('.').next()? {
            "ArgonSkin" => Some(Builtin::Argon),
            "ArgonProSkin" => Some(Builtin::ArgonPro),
            "TrianglesSkin" => Some(Builtin::Triangles),
            _ => None,
        }
    }

    /// The names the skin's `GetSample` asks the resources for, for the lookup name `lookup`, in order.
    pub fn resource_names(self, lookup: &str) -> Vec<String> {
        let sub = |dir: &str| lookup.replace("Gameplay/", &format!("Gameplay/{dir}/"));
        match self {
            Builtin::Argon => vec![sub("Argon"), lookup.to_string()],
            Builtin::ArgonPro => vec![sub("ArgonPro"), sub("Argon"), lookup.to_string()],
            Builtin::Triangles => vec![lookup.to_string()],
        }
    }
}

/// lazer's sample resources (`osu.Game.Resources` `Samples/..`), as the extracted flat files
/// (`Samples.Gameplay.Argon.normal-hitnormal.wav` is the resource `Gameplay/Argon/normal-hitnormal`).
pub enum Resources {
    /// A folder of extracted files.
    Dir(std::path::PathBuf),
    /// Named files in memory (tests), keyed by the flat file name.
    Memory(HashMap<String, Vec<u8>>),
}

impl Resources {
    /// lazer: osu.Framework `SampleStore` over the `Samples` resources: the name, then with `.wav`, then `.mp3`.
    pub fn get(&self, name: &str) -> Option<(String, Vec<u8>)> {
        let flat = name.replace('/', ".");
        for ext in ["wav", "mp3"] {
            let file = format!("Samples.{flat}.{ext}");
            let bytes = match self {
                Resources::Dir(d) => std::fs::read(d.join(&file)).ok(),
                Resources::Memory(m) => m.get(&file).cloned(),
            };
            if let Some(b) = bytes {
                return Some((file, b));
            }
        }
        None
    }

    fn resolved(&self, names: &[String], matched: &str) -> Option<Resolved> {
        for n in names {
            if let Some((file, bytes)) = self.get(n) {
                return Some(if osu_skin::is_silent(&bytes) {
                    Resolved { outcome: Outcome::Silent(Layer::Resources), lookup: matched.to_string(), file: None }
                } else {
                    Resolved { outcome: Outcome::Found(Layer::Resources), lookup: matched.to_string(), file: Some((file, bytes)) }
                });
            }
        }
        None
    }
}

/// The skins of one play, in lazer's order (`SkinManager.AllSources`, behind the map's own files): the map's own files
/// (maybe), the selected skin (a folder skin, or a built-in one), lazer's classic skin behind a folder skin, and
/// the Triangles skin's resources last.
#[derive(Default)]
pub struct SkinLayers {
    pub beatmap: Option<Skin>,
    pub user: Option<Skin>,
    /// lazer's classic skin behind a folder skin, or behind the map's own skin for a built-in user skin when the map provides
    /// legacy resources (`BeatmapSkinProvidingContainer`); `None` when `BeatmapHitsounds` blocks that second layer.
    pub fallback: Option<Skin>,
    /// The selected skin when it is a built-in one (then `user` is empty).
    pub builtin: Option<Builtin>,
    /// lazer's sample resources; with none, the built-in and Triangles steps find nothing.
    pub resources: Option<Resources>,
    /// The map's `[General]` as `LegacyBeatmapSkin` reads it, when `BeatmapSkins` is on (`BeatmapSkinProvidingContainer.AllowConfigurationLookup`):
    /// it answers `SpinnerFrequencyModulate` before the user's skin.
    pub map_config: Option<osu_skin::SkinConfig>,
}

impl SkinLayers {
    fn layers(&self) -> impl Iterator<Item = (Layer, &Skin)> {
        [(Layer::Beatmap, self.beatmap.as_ref()), (Layer::Skin, self.user.as_ref()), (Layer::Fallback, self.fallback.as_ref())]
            .into_iter()
            .filter_map(|(l, s)| s.map(|s| (l, s)))
    }

    /// The built-in skin's own lookup, then the Triangles skin's (`SkinManager.AllSources` yields it last for any other skin).
    fn lookup_in_resources(&self, names: &[String]) -> Option<Resolved> {
        let res = self.resources.as_ref()?;
        let matched = |n: &str| n.to_string();
        if let Some(b) = self.builtin {
            // lazer: foreach lookup name: skin files (none), then each resource spelling.
            for n in names {
                if let Some(r) = res.resolved(&b.resource_names(n), &matched(n)) {
                    return Some(r);
                }
            }
        }
        if self.builtin != Some(Builtin::Triangles) {
            for n in names {
                if let Some(r) = res.resolved(&Builtin::Triangles.resource_names(n), &matched(n)) {
                    return Some(r);
                }
            }
        }
        None
    }

    fn found(layer: Layer, sample: osu_skin::Sample) -> Resolved {
        if sample.silent {
            Resolved { outcome: Outcome::Silent(layer), lookup: sample.lookup, file: None }
        } else {
            Resolved { outcome: Outcome::Found(layer), lookup: sample.lookup, file: Some((sample.file.unwrap_or_default(), sample.bytes)) }
        }
    }
}

impl Layers for SkinLayers {
    fn hit(&self, s: &HitSample) -> Result<Resolved, String> {
        for (layer, skin) in self.layers() {
            // lazer: `LegacySkinTransformer.GetSample` runs before the wrapped skin's own `GetSample`: a layered sound in a skin
            // without layered hit sounds is silence, even for a map sample that `LegacyBeatmapSkin.GetSample` would skip below.
            if s.layered && skin.config().layered_hit_sounds() == Some(false) {
                return Ok(Resolved { outcome: Outcome::Silent(layer), lookup: s.name.as_str().to_string(), file: None });
            }
            // lazer: LegacyBeatmapSkin.GetSample: a map's own files serve only samples that ask for them.
            if layer == Layer::Beatmap && !s.use_beatmap_samples {
                continue;
            }
            let names = legacy_lookup_names(s, skin.options().use_custom_sample_banks);
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            if let Some(sample) = skin.sample(&refs).map_err(|e| e.to_string())? {
                return Ok(Self::found(layer, sample));
            }
        }
        let names: Vec<String> = s.lookup_names().map(|n| n.to_string()).collect();
        if let Some(r) = self.lookup_in_resources(&names) {
            return Ok(r);
        }
        let first = s.lookup_names().next().map_or_else(|| s.name.as_str().to_string(), |n| n.to_string());
        Ok(Resolved { outcome: Outcome::NotFound, lookup: first, file: None })
    }

    fn plain(&self, name: &str) -> Result<Resolved, String> {
        for (layer, skin) in self.layers() {
            if let Some(sample) = skin.sample(&[name]).map_err(|e| e.to_string())? {
                return Ok(Self::found(layer, sample));
            }
        }
        if let Some(r) = self.lookup_in_resources(&[name.to_string()]) {
            return Ok(r);
        }
        Ok(Resolved { outcome: Outcome::NotFound, lookup: name.to_string(), file: None })
    }

    fn spinner_frequency_modulate(&self) -> bool {
        // lazer: `ISkinSource.GetConfig` walks the chain: the map's skin first (only when `BeatmapSkins` is on, `map_config`), then the user's.
        self.map_config
            .iter()
            .find_map(|c| c.spinner_frequency_modulate())
            .or_else(|| self.user.iter().chain(self.fallback.iter()).find_map(|s| s.config().spinner_frequency_modulate()))
            .unwrap_or(true)
    }
}

/// The map's own sound files as a skin, for the `BeatmapHitsounds` on case. Only files some sample may ask for
/// are read: `read` is asked for every candidate name (bare and with each sound extension).
/// The `.osu` is its `skin.ini` (`LegacyBeatmapSkin`: `LegacySkinDecoder` reads `[General]`), so a map's `LayeredHitSounds: 0` silences its
/// layered samples (`LegacySkinTransformer.GetSample`).
pub fn beatmap_skin(map: &PlayableBeatmap, osu: &[u8], read: &dyn Fn(&str) -> Option<Vec<u8>>) -> Skin {
    let mut files = osu_skin::FileSet::new();
    files.insert_memory("skin.ini", osu.to_vec());
    let mut seen = HashSet::new();
    let mut asked = HashSet::new();
    let mut probe = |name: &str, files: &mut osu_skin::FileSet| {
        if seen.contains(name) {
            return;
        }
        seen.insert(name.to_string());
        let mut cands = vec![name.to_string()];
        cands.extend(osu_skin::SAMPLE_EXTENSIONS.iter().map(|e| format!("{name}.{e}")));
        for c in cands {
            if let Some(bytes) = read(&c) {
                files.insert_memory(&c, bytes);
            }
        }
    };
    let mut ask = |s: &HitSample, files: &mut osu_skin::FileSet| {
        if s.use_beatmap_samples && asked.insert(SampleKey::of(s)) {
            for n in legacy_lookup_names(s, true) {
                probe(&n, files);
            }
        }
    };
    for o in &map.objects {
        for s in &o.samples {
            ask(s, &mut files);
        }
        match &o.kind {
            HitObjectKind::Circle => {}
            HitObjectKind::Slider(sl) => {
                for list in &sl.node_samples {
                    list.iter().for_each(|s| ask(s, &mut files));
                }
                sl.tail_samples.iter().chain(sl.tick_sample.iter()).chain(sl.sliding_samples.iter()).for_each(|s| ask(s, &mut files));
            }
            HitObjectKind::Spinner(sp) => {
                sp.spinning_samples.iter().chain([&sp.bonus_sample, &sp.bonus_max_sample]).for_each(|s| ask(s, &mut files));
            }
        }
    }
    probe("Gameplay/combobreak", &mut files);
    probe("combobreak", &mut files);
    Skin::from_files("beatmap", files, osu_skin::SkinOptions { use_custom_sample_banks: true, allow_high_resolution_sprites: false, allow_default_combo_colours: false, ..Default::default() })
        .expect("a skin made of files in memory always opens")
}

/// lazer: `DrawableHitObject.CalculateSamplePlaybackBalance` for a horizontal playfield position `x` in pixels.
///
/// `level` is `PositionalHitsoundsLevel`. lazer works in float for the level and the relative position, in double
/// for the product, and rounds to two decimals (to even on a tie, as `Math.Round` does).
// shortcut: lazer's relative position is a float32 screen-space ratio (at 1920x1080 the playfield starts at
// 383.99993896484375 and is 1152.0000610351562 wide), which pushes the exact ties x = 96, 160, 224 up by one hundredth;
// here they round to even. 6 of 167 paired samples on the three fixture maps differ by 0.01. Upgrade: port the float32 layout
// chain of OsuPlayfieldAdjustmentContainer for the window size in use.
pub fn playback_balance(level: f32, x: f32) -> f32 {
    let rel = x / PLAYFIELD_SIZE.x;
    let adjust = f64::from(level * 2.0);
    let v = adjust * (f64::from(rel) - 0.5);
    ((v * 100.0).round_ties_even() / 100.0) as f32
}

/// The volume a sample plays at: its own volume, at least 5 % (`MINIMUM_SAMPLE_VOLUME`) and at most 100 % (`AudioAdjustments.Volume`
/// clamps to 1), as a fraction.
// lazer: SkinnableSound.updateSamples (`Math.Max(s.Volume, MinimumSampleVolume) / 100.0` into the clamped `Volume` bindable)
pub fn sample_volume(s: &HitSample) -> f32 {
    s.volume.clamp(MINIMUM_SAMPLE_VOLUME, 100) as f32 / 100.0
}

/// The fields used by HitSample::lookup_names and the layer switches.
/// Volume and position belong to each cue, even when it shares the file.
#[derive(PartialEq, Eq, Hash)]
struct SampleKey {
    name: SampleName,
    bank: osu_core::Bank,
    suffix: Option<i32>,
    filename: Option<Arc<str>>,
    layered: bool,
    use_beatmap_samples: bool,
}

impl SampleKey {
    fn of(s: &HitSample) -> Self {
        Self {
            name: s.name,
            bank: s.bank,
            suffix: s.suffix,
            filename: s.filename.clone(),
            layered: s.layered,
            use_beatmap_samples: s.use_beatmap_samples,
        }
    }
}

struct Builder<'a> {
    layers: &'a dyn Layers,
    set: PlanSettings,
    memo: HashMap<SampleKey, usize>,
    resolutions: Vec<(Outcome, Arc<str>, Option<u32>)>,
    files: Vec<PlanFile>,
    file_index: HashMap<(Layer, String), u32>,
    cues: Vec<Cue>,
}

impl Builder<'_> {
    fn file(&mut self, layer: Layer, name: String, bytes: Vec<u8>) -> u32 {
        let next = self.files.len() as u32;
        let id = *self.file_index.entry((layer, name.clone())).or_insert(next);
        if id == next {
            self.files.push(PlanFile { layer, name, bytes: Arc::new(bytes) });
        }
        id
    }

    fn record(&mut self, r: Resolved) -> usize {
        let file = r.file.map(|(name, bytes)| {
            let layer = match r.outcome {
                Outcome::Found(l) => l,
                _ => unreachable!("only found sounds carry a file"),
            };
            self.file(layer, name, bytes)
        });
        self.resolutions.push((r.outcome, Arc::from(r.lookup.as_str()), file));
        self.resolutions.len() - 1
    }

    /// One cue for `s`, to be played with `balance`.
    fn cue(&mut self, s: &HitSample, balance: f32) -> Result<(), String> {
        let key = SampleKey::of(s);
        let at = match self.memo.get(&key) {
            Some(&i) => i,
            None => {
                let r = self.layers.hit(s)?;
                let i = self.record(r);
                self.memo.insert(key, i);
                i
            }
        };
        let (outcome, lookup, file) = self.resolutions[at].clone();
        self.cues.push(Cue {
            kind: CueKind::Hit(s.name),
            outcome,
            file,
            lookup,
            volume: sample_volume(s) * self.set.hitsound,
            balance,
        });
        Ok(())
    }

    fn span(&mut self, samples: &[HitSample], balance: f32) -> Result<Span, String> {
        let start = self.cues.len() as u32;
        for s in samples {
            self.cue(s, balance)?;
        }
        Ok(Span { start, len: samples.len() as u32 })
    }
}

/// Resolves every sound of `map` and lays out the cues.
pub fn build(map: &PlayableBeatmap, layers: &dyn Layers, set: PlanSettings) -> Result<SoundPlan, String> {
    let mut b = Builder {
        layers,
        set,
        memo: HashMap::new(),
        resolutions: Vec::new(),
        files: Vec::new(),
        file_index: HashMap::new(),
        cues: Vec::with_capacity(map.objects.len() * 2),
    };
    let bal = |x: f32| playback_balance(set.positional, x);
    let mut objects = Vec::with_capacity(map.objects.len());
    for o in &map.objects {
        let mut oc = ObjectCues::default();
        let stacked = o.stacked_position();
        match &o.kind {
            HitObjectKind::Circle => oc.hit = b.span(&o.samples, bal(stacked.x))?,
            HitObjectKind::Slider(s) => {
                // lazer: the drawable of each nested object sits at its own place (see DrawableSliderHead, ...Tick, ...Repeat).
                let offset: Vec2 = o.stack_offset();
                for (k, n) in s.nested.iter().enumerate() {
                    let x = match n.kind {
                        // The head is drawn at the slider's own (stacked) position.
                        NestedKind::Head => stacked.x,
                        // A tick sits at its position relative to the slider's, so the slider's stack offset shows.
                        NestedKind::Tick => n.position.x + offset.x,
                        // lazer: `Position = HitObject.Position - DrawableSlider.Position` where the drawable's
                        // position is the stacked one: the repeat's own unstacked position lands on screen.
                        NestedKind::Repeat => n.position.x,
                        NestedKind::Tail => stacked.x,
                    };
                    let span = b.span(s.nested_samples(k), bal(x))?;
                    oc.parts.push(span);
                }
                // lazer: the slider's draw quad is the box of its whole path; its centre is the balance position.
                let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
                for p in s.path.calculated_path() {
                    lo = lo.min(p.x);
                    hi = hi.max(p.x);
                }
                oc.centre_x = if lo <= hi { stacked.x + (lo + hi) / 2.0 } else { stacked.x };
                oc.tail = b.span(&s.tail_samples, bal(oc.centre_x))?;
                oc.looping = b.span(&s.sliding_samples, 0.0)?;
            }
            HitObjectKind::Spinner(s) => {
                // The spinner and its ticks sit at the playfield centre: no balance.
                oc.hit = b.span(&o.samples, bal(PLAYFIELD_SIZE.x / 2.0))?;
                oc.looping = b.span(&s.spinning_samples, 0.0)?;
                oc.bonus = b.span(std::slice::from_ref(&s.bonus_sample), bal(PLAYFIELD_SIZE.x / 2.0))?;
                oc.bonus_max = b.span(std::slice::from_ref(&s.bonus_max_sample), bal(PLAYFIELD_SIZE.x / 2.0))?;
            }
        }
        objects.push(oc);
    }

    // lazer: ComboEffects: `new SampleInfo("Gameplay/combobreak")`, a plain sample at full volume, centred.
    let r = layers.plain("Gameplay/combobreak")?;
    let at = b.record(r);
    let (outcome, lookup, file) = b.resolutions[at].clone();
    let combo_break = Some(b.cues.len() as u32);
    b.cues.push(Cue { kind: CueKind::ComboBreak, outcome, file, lookup, volume: set.effect, balance: 0.0 });

    let mut stats = PlanStats::default();
    for (outcome, lookup, _) in &b.resolutions {
        match outcome {
            Outcome::Found(Layer::Beatmap) => stats.in_beatmap += 1,
            Outcome::Found(Layer::Skin) => stats.in_skin += 1,
            Outcome::Found(Layer::Fallback | Layer::Resources) => stats.in_fallback += 1,
            Outcome::Silent(_) => stats.silent += 1,
            Outcome::NotFound => {
                stats.not_found += 1;
                stats.missing_names.push(lookup.to_string());
            }
        }
    }
    Ok(SoundPlan {
        cues: b.cues,
        files: b.files,
        objects,
        combo_break,
        positional: set.positional,
        always_play_first_combo_break: set.always_play_first_combo_break,
        spinner_frequency_modulate: layers.spinner_frequency_modulate(),
        stats,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use osu_core::{Bank, HitSample};

    #[test]
    fn balance_follows_lazer_rounding() {
        assert_eq!(playback_balance(0.2, 256.0), 0.0);
        assert_eq!(playback_balance(0.2, 0.0), -0.2);
        assert_eq!(playback_balance(0.2, 512.0), 0.2);
        // 0.4 * (100 / 512 - 0.5) = -0.1219: two decimals.
        assert_eq!(playback_balance(0.2, 100.0), -0.12);
        assert_eq!(playback_balance(0.0, 100.0), 0.0);
        assert_eq!(playback_balance(1.0, 0.0), -1.0);
    }

    fn sample(name: SampleName, bank: Bank, suffix: Option<i32>) -> HitSample {
        HitSample {
            name,
            bank,
            suffix,
            volume: 70,
            use_beatmap_samples: suffix.is_some(),
            editor_auto_bank: true,
            class: osu_core::SampleClass::Legacy,
            layered: false,
            bank_specified: true,
            filename: None,
        }
    }

    #[test]
    fn user_skin_ignores_the_suffix_and_beatmap_skin_requires_it() {
        let s = sample(SampleName::HitNormal, Bank::Soft, Some(2));
        let user = legacy_lookup_names(&s, false);
        assert_eq!(user, ["Gameplay/soft-hitnormal", "soft-hitnormal", "Gameplay/hitnormal", "hitnormal", "hitnormal"]);
        let beatmap = legacy_lookup_names(&s, true);
        assert_eq!(beatmap, ["Gameplay/soft-hitnormal2", "soft-hitnormal2", "hitnormal"]);
        // No suffix: nothing is filtered in either.
        let plain = sample(SampleName::HitNormal, Bank::Soft, None);
        assert_eq!(legacy_lookup_names(&plain, false), legacy_lookup_names(&plain, true));
        assert_eq!(sample_volume(&s), 0.7);
    }

    #[test]
    fn layered_silence_runs_before_the_maps_use_beatmap_samples_filter() {
        use osu_skin::{FileSet, Skin, SkinOptions};
        let bytes = vec![1u8, 2, 3, 4];
        let mut map_files = FileSet::new();
        map_files.insert_memory("skin.ini", b"[General]\nLayeredHitSounds: 0\n".to_vec());
        map_files.insert_memory("normal-hitnormal.wav", bytes.clone());
        let map = Skin::from_files("map", map_files, SkinOptions { use_custom_sample_banks: true, ..Default::default() }).unwrap();
        let mut user_files = FileSet::new();
        user_files.insert_memory("normal-hitnormal.wav", bytes);
        let user = Skin::from_files("user", user_files, SkinOptions::default()).unwrap();
        let layers = SkinLayers { beatmap: Some(map), user: Some(user), ..Default::default() };

        // lazer: `LegacySkinTransformer.GetSample` returns silence before `LegacyBeatmapSkin.GetSample` skips a sample that
        // does not ask for the map's files, so the user's file must not answer.
        let not_map = HitSample { layered: true, use_beatmap_samples: false, ..sample(SampleName::HitNormal, Bank::Normal, None) };
        let r = layers.hit(&not_map).unwrap();
        assert_eq!(r.outcome, Outcome::Silent(Layer::Beatmap));
        assert!(r.file.is_none());
        // A sample that asks for the map's files is silenced by the same setting.
        let map_owned = HitSample { layered: true, use_beatmap_samples: true, ..sample(SampleName::HitNormal, Bank::Normal, None) };
        assert_eq!(layers.hit(&map_owned).unwrap().outcome, Outcome::Silent(Layer::Beatmap));
        // A non-layered sample skips the map's files and finds the user's.
        let plain = sample(SampleName::HitNormal, Bank::Normal, None);
        assert_eq!(layers.hit(&plain).unwrap().outcome, Outcome::Found(Layer::Skin));
    }

    #[test]
    fn sample_volume_caps_at_full_volume() {
        let mut s = sample(SampleName::HitNormal, Bank::Normal, None);
        s.volume = 150;
        assert_eq!(sample_volume(&s), 1.0, "lazer's volume bindable caps an object's volume at 100%");
        s.volume = 100;
        assert_eq!(sample_volume(&s), 1.0);
        s.volume = 0;
        assert_eq!(sample_volume(&s), 0.05);
    }

    #[test]
    fn the_classic_fallback_answers_samples_before_builtin_resources() {
        use osu_skin::{FileSet, Skin, SkinOptions};
        let wav = vec![1u8, 2, 3, 4];
        let classic = {
            let mut files = FileSet::new();
            files.insert_memory("normal-hitnormal.wav", wav.clone());
            Skin::from_files("classic", files, SkinOptions { is_classic_default: true, ..Default::default() }).unwrap()
        };
        let resources = || -> Option<Resources> {
            let mut m = std::collections::HashMap::new();
            m.insert("Samples.Gameplay.Argon.normal-hitnormal.wav".to_string(), wav.clone());
            Some(Resources::Memory(m))
        };
        let s = sample(SampleName::HitNormal, Bank::Normal, None);
        let with_fallback = SkinLayers { fallback: Some(classic), builtin: Some(Builtin::Argon), resources: resources(), ..Default::default() };
        let r = with_fallback.hit(&s).unwrap();
        assert_eq!(r.outcome, Outcome::Found(Layer::Fallback));
        assert_eq!(r.file.as_ref().map(|(name, _)| name.as_str()), Some("normal-hitnormal.wav"));
        // BeatmapHitsounds off leaves no classic fallback: the built-in skin's own resource answers.
        let without_fallback = SkinLayers { fallback: None, builtin: Some(Builtin::Argon), resources: resources(), ..Default::default() };
        assert_eq!(without_fallback.hit(&s).unwrap().outcome, Outcome::Found(Layer::Resources));
    }

    struct CountingLayers(std::cell::Cell<usize>);

    impl Layers for CountingLayers {
        fn hit(&self, s: &HitSample) -> Result<Resolved, String> {
            self.0.set(self.0.get() + 1);
            Ok(Resolved {
                outcome: Outcome::NotFound,
                lookup: s.lookup_names().next().map_or_else(|| s.name.as_str().to_string(), |n| n.to_string()),
                file: None,
            })
        }

        fn plain(&self, name: &str) -> Result<Resolved, String> {
            Ok(Resolved { outcome: Outcome::NotFound, lookup: name.to_string(), file: None })
        }
    }

    #[test]
    fn beatmap_skin_asks_for_each_distinct_lookup_once() {
        use std::cell::RefCell;
        // Three circles whose samples differ only in volume: their lookup names are the same.
        let bytes = b"osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,1:0:2:50:\n256,192,2000,1,0,1:0:2:70:\n256,192,3000,1,0,1:0:2:0:\n";
        let map = osu_core::load_playable(bytes, &osu_core::Mods::none()).unwrap();
        let calls = RefCell::new(Vec::<String>::new());
        let read = |name: &str| {
            calls.borrow_mut().push(name.to_string());
            if name == "normal-hitnormal2.wav" { Some(vec![1, 2, 3, 4]) } else { None }
        };
        let skin = beatmap_skin(&map, bytes, &read);
        let calls = calls.borrow();
        // One sample's names (3 names, the bare name and each extension), then combobreak's two.
        assert_eq!(calls.len(), 20, "each distinct lookup name is read once, not once per object: {calls:?}");
        assert_eq!(calls.iter().filter(|n| *n == "normal-hitnormal2.wav").count(), 1);
        assert!(skin.files().contains("normal-hitnormal2.wav"));
    }

    #[test]
    fn plan_memo_shares_a_resolution_across_volumes() {
        let bytes = b"osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,1:0:0:50:\n256,192,2000,1,0,1:0:0:80:\n256,192,3000,1,0,2:0:0:80:\n";
        let map = osu_core::load_playable(bytes, &osu_core::Mods::none()).unwrap();
        let layers = CountingLayers(std::cell::Cell::new(0));
        let plan = build(&map, &layers, PlanSettings { hitsound: 1.0, effect: 1.0, positional: 0.0, always_play_first_combo_break: false }).unwrap();
        assert_eq!(layers.0.get(), 2, "normal and soft each resolve once");
        assert_eq!(plan.cues.len(), 4, "one cue per circle plus combobreak");
        assert_eq!(plan.cues[0].volume, 50.0 / 100.0);
        assert_eq!(plan.cues[1].volume, 80.0 / 100.0);
        assert_eq!(&*plan.cues[0].lookup, &*plan.cues[1].lookup);
        assert_ne!(&*plan.cues[1].lookup, &*plan.cues[2].lookup);
    }
}
