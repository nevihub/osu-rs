//! Hit sounds: lazer's own settings ([`settings`]), the sound of every note of a map worked out once at load
//! ([`plan`]), the decisions made while playing ([`director`]) and the audio engine calls ([`player`]).

pub mod director;
pub mod plan;
pub mod player;
pub mod settings;

pub use director::{Director, LoopKey, SoundEvent, TimedSound};
pub use plan::{CueKind, Layer, Outcome, SoundPlan};
pub use player::{Decoded, LoadReport, PlayStats, SoundPlayer, SoundsAhead};
pub use settings::AudioSettings;

use osu_core::PlayableBeatmap;
use plan::{PlanSettings, SkinLayers};

/// Where the map's own files come from, for lazer's `BeatmapHitsounds` setting when it is on.
pub type FileReader<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

/// What answers `Gameplay/failsound` in a play, found while it loads. The sound itself is read and decoded when the play fails: a skin's can
/// be a whole song (3 MB, 46 MB decoded).
pub enum FailSound {
    /// The skin with the file: the map's own files, the user's skin or lazer's classic one.
    Skin(Box<osu_skin::Skin>),
    /// One of lazer's resources.
    Resource(std::path::PathBuf),
}

impl FailSound {
    pub fn read(&self) -> Option<Vec<u8>> {
        match self {
            FailSound::Skin(skin) => skin.sample(&[FAIL_SOUND]).ok()?.map(|s| s.bytes),
            FailSound::Resource(path) => std::fs::read(path).ok(),
        }
    }
}

const FAIL_SOUND: &str = "Gameplay/failsound";

/// lazer: FailAnimationContainer.load (`SampleInfo("Gameplay/failsound")` through the skin chain): the map's own files (`set_files`: `None`
/// with `BeatmapHitsounds` off) answer first (`BeatmapSkinProvidingContainer.AllowSampleLookup`), then `layers`. A silent file ends the
/// search: that skin fails without a sound.
// shortcut: the fail sound plays at full volume on the sample channel.
fn find_fail_sound(mut layers: SkinLayers, set_files: Option<FileReader<'_>>) -> Option<FailSound> {
    use plan::Layers;
    let map_files = set_files.map(map_fail_sound_files).unwrap_or_default();
    layers.beatmap = (!map_files.is_empty()).then(|| {
        let mut files = osu_skin::FileSet::new();
        for (n, b) in map_files {
            files.insert_memory(&n, b);
        }
        osu_skin::Skin::from_files("beatmap", files, osu_skin::SkinOptions { use_custom_sample_banks: true, allow_high_resolution_sprites: false, allow_default_combo_colours: false, ..Default::default() })
            .expect("a skin made of files in memory always opens")
    });
    let found = layers.plain(FAIL_SOUND).ok()?;
    let skin = match found.outcome {
        Outcome::Found(Layer::Beatmap) => layers.beatmap,
        Outcome::Found(Layer::Skin) => layers.user,
        Outcome::Found(Layer::Fallback) => layers.fallback,
        Outcome::Found(Layer::Resources) => return Some(FailSound::Resource(crate::skin::asset_dir()?.join(found.file?.0))),
        _ => None,
    };
    skin.map(|s| FailSound::Skin(Box::new(s)))
}

/// Whether lazer's classic skin behind the map's own skin for a built-in user skin may answer samples: the map provides legacy
/// resources (`classic_fallback`) and `BeatmapHitsounds` is on. lazer's `BeatmapSkinProvidingContainer.AllowSampleLookup` wraps every
/// source in the container (the map's skin and the classic fallback alike), so `BeatmapHitsounds` gates the classic fallback too.
pub(crate) fn classic_fallback_for_samples(classic_fallback: bool, settings: &AudioSettings) -> bool {
    classic_fallback && settings.beatmap_hitsounds
}

/// The fail sound alone, for a play without hit sounds (see [`make_plan_and_fail_sound`]). `classic_fallback` is the classic skin
/// behind the map's skin for a built-in user skin; callers pass false when `BeatmapHitsounds` is off (`AllowSampleLookup` gates it).
pub fn fail_sound(skin: Option<&str>, set_files: Option<FileReader<'_>>, classic_fallback: bool) -> Option<FailSound> {
    find_fail_sound(open_layers(skin, classic_fallback).ok()?, set_files)
}

/// The map's own `failsound` files, by the names a `Gameplay/failsound` lookup may find them under (with each sound extension).
fn map_fail_sound_files(read: FileReader<'_>) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for base in ["Gameplay/failsound", "failsound"] {
        let names = std::iter::once(base.to_string()).chain(osu_skin::SAMPLE_EXTENSIONS.iter().map(|e| format!("{base}.{e}")));
        for n in names {
            if let Some(b) = read(&n) {
                out.push((n, b));
            }
        }
    }
    out
}

/// Opens the skins of a play, without the map's own files: the user's skin chosen by `skin`, then the classic fall-back.
/// `classic_fallback` is lazer's classic skin behind the map's own skin for a built-in user skin (`BeatmapSkinProvidingContainer`);
/// callers gate it by `BeatmapHitsounds` for sample lookups (`classic_fallback_for_samples`).
fn open_layers(skin: Option<&str>, classic_fallback: bool) -> Result<SkinLayers, String> {
    let picked = crate::legacy::pick(skin)?;
    // lazer: SkinManager.AllSources: the selected skin, lazer's classic skin behind a folder skin, the Triangles resources last.
    let resources = crate::skin::asset_dir().map(plan::Resources::Dir);
    let (user, fallback, builtin) = match picked {
        Some(p) => (Some(p.user), p.fallback, None),
        // A built-in skin: its samples are lazer's own resources (`ArgonSkin.GetSample`).
        None => {
            // A built-in skin of another class has no samples of its own: only the Triangles resources answer.
            let builtin = crate::legacy::chosen_class(skin).as_deref().and_then(plan::Builtin::of_class);
            if resources.is_none() {
                return Err("lazer's sample resources are not extracted, so the built-in skin has no hit sounds; start the program once with lazer installed (or set OSU_RS_ASSETS)".to_string());
            }
            // lazer's classic skin sits behind the map's own files when the map provides legacy resources (`BeatmapSkinProvidingContainer`)
            (None, if classic_fallback { crate::legacy::classic_skin() } else { None }, builtin)
        }
    };
    Ok(SkinLayers { beatmap: None, user, fallback, builtin, resources, map_config: None })
}

/// Works out every sound of `map`: the layers of lazer's lookup (the map's own files only when
/// `settings.beatmap_hitsounds` and `set_files` are given, then [`open_layers`]) and the plan over them. `classic_fallback` is the
/// classic skin behind the map's skin for a built-in user skin, independent of `BeatmapSkins`/`BeatmapColours`; it answers samples
/// only while `settings.beatmap_hitsounds` is on.
pub fn make_plan(map: &PlayableBeatmap, skin: Option<&str>, settings: &AudioSettings, osu: &[u8], set_files: Option<FileReader<'_>>, classic_fallback: bool) -> Result<SoundPlan, String> {
    make_plan_and_fail_sound(map, skin, settings, osu, set_files, classic_fallback).map(|(plan, _)| plan)
}

/// [`make_plan`] and the play's fail sound, from the same opened skins.
pub fn make_plan_and_fail_sound(map: &PlayableBeatmap, skin: Option<&str>, settings: &AudioSettings, osu: &[u8], set_files: Option<FileReader<'_>>, classic_fallback: bool) -> Result<(SoundPlan, Option<FailSound>), String> {
    let set_files = set_files.filter(|_| settings.beatmap_hitsounds);
    // lazer: `BeatmapSkinProvidingContainer.AllowSampleLookup` gates both the map's own skin and the classic fallback behind it.
    let mut layers = open_layers(skin, classic_fallback_for_samples(classic_fallback, settings))?;
    layers.beatmap = set_files.map(|read| plan::beatmap_skin(map, osu, read));
    layers.map_config = crate::settings::beatmap_skins().then(|| osu_skin::SkinConfig::parse(osu));
    let plan = plan::build(
        map,
        &layers,
        PlanSettings {
            hitsound: settings.hitsound,
            effect: settings.effect,
            positional: settings.positional,
            always_play_first_combo_break: settings.always_play_first_combo_break,
        },
    )?;
    Ok((plan, find_fail_sound(layers, set_files)))
}

#[cfg(test)]
mod length_tests {
    fn sample_length_ms(bytes: Vec<u8>) -> f64 {
        osu_audio::AudioEngine::sample_duration_ms(bytes).unwrap_or(0.0)
    }

    /// A mono 16-bit 44.1 kHz WAV of `frames` frames.
    fn wav(frames: u32) -> Vec<u8> {
        crate::wav_bytes(1, 44_100, 16, &vec![0u8; frames as usize * 2])
    }

    /// The length the field gives a spinner tick's sample is the file's frames over its rate (the Argon `spinnerbonus` is 13251 frames).
    #[test]
    fn a_wave_files_length_is_its_frames_over_its_rate() {
        assert!((sample_length_ms(wav(13251)) - 13251.0 / 44.1).abs() < 0.01);
        assert_eq!(sample_length_ms(b"not audio".to_vec()), 0.0);
    }
}

#[cfg(test)]
mod fallback_tests {
    use super::*;

    #[test]
    fn beatmap_hitsounds_gates_the_classic_fallback_for_samples() {
        let on = AudioSettings::default();
        let off = AudioSettings { beatmap_hitsounds: false, ..on };
        assert!(classic_fallback_for_samples(true, &on));
        assert!(!classic_fallback_for_samples(true, &off), "BeatmapHitsounds off disables the classic fallback's sample lookup too");
        assert!(!classic_fallback_for_samples(false, &on), "no classic fallback behind a map without legacy resources");
    }
}
