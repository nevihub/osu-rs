//! Hit sounds: lazer's own settings ([`settings`]), the sound of every note of a map worked out once at load
//! ([`plan`]), the decisions made while playing ([`director`]) and the audio engine calls ([`player`]).

pub mod director;
pub mod plan;
pub mod player;
pub mod report;
pub mod settings;

pub use director::{Director, LoopKey, SoundEvent, TimedSound};
pub use plan::{CueKind, Layer, Outcome, SoundPlan};
pub use player::{LoadReport, PlayStats, SoundPlayer};
pub use settings::AudioSettings;

use osu_core::PlayableBeatmap;
use plan::{PlanSettings, SkinLayers};

/// Where the map's own files come from, for lazer's `BeatmapHitsounds` setting when it is on.
pub type FileReader<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

/// lazer: the fail sound, `SampleInfo("Gameplay/failsound")` through the skin chain (`FailAnimationContainer`): the file of a folder skin
/// (or of lazer's classic skin behind it) that answers `Gameplay/failsound`, with its bytes. `None` for a built-in skin (its samples are
/// lazer's resources, played by name) or when no layer has the file.
/// `map_files` are the map's own `failsound` files ([`map_fail_sound_files`], empty when `BeatmapHitsounds` is off): lazer's
/// `LegacyBeatmapSkin` answers first (`BeatmapSkinProvidingContainer.AllowSampleLookup`).
// shortcut: the fail sound plays at full volume on the sample channel.
pub fn fail_sound_file(skin: Option<&str>, map_files: &[(String, Vec<u8>)], classic_behind_map: bool) -> Option<Vec<u8>> {
    use plan::Layers;
    // A built-in skin has no file of its own: the map's `failsound` still answers first, then lazer's classic skin when it sits behind
    // the map's pictures (`BeatmapSkinProvidingContainer`), then the skin's own resource by name (the caller).
    let (user, fallback) = match crate::legacy::pick(skin).ok()? {
        Some(p) => (Some(p.user), p.fallback),
        None => (None, if classic_behind_map { crate::legacy::classic_skin() } else { None }),
    };
    if user.is_none() && fallback.is_none() && map_files.is_empty() {
        return None;
    }
    let beatmap = (!map_files.is_empty()).then(|| {
        let mut files = osu_skin::FileSet::new();
        for (n, b) in map_files {
            files.insert_memory(n, b.clone());
        }
        osu_skin::Skin::from_files("beatmap", files, osu_skin::SkinOptions { use_custom_sample_banks: true, allow_high_resolution_sprites: false, allow_default_combo_colours: false, ..Default::default() })
            .expect("a skin made of files in memory always opens")
    });
    let layers = SkinLayers { beatmap, user, fallback, builtin: None, resources: None, map_config: None };
    let r = layers.plain("Gameplay/failsound").ok()?;
    match r.outcome {
        Outcome::Found(Layer::Beatmap | Layer::Skin | Layer::Fallback) => r.file.map(|(_, bytes)| bytes),
        _ => None,
    }
}

/// The map's own `failsound` files, by the names a `Gameplay/failsound` lookup may find them under (with each sound extension).
pub fn map_fail_sound_files(read: FileReader<'_>) -> Vec<(String, Vec<u8>)> {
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

/// The length of a sample file in ms (0 when it does not decode).
fn sample_length_ms(bytes: Vec<u8>) -> f64 {
    osu_audio::AudioEngine::sample_duration_ms(bytes).unwrap_or(0.0)
}

/// The length in ms of the file each spinner's bonus samples resolved to in `plan` (lazer: `DrawableSample.Length`), by
/// `osu_lazer::argon::sample_key`. A sample with no file (silent or missing) has no entry, so its length is 0.
pub fn spinner_sample_lengths(map: &PlayableBeatmap, plan: &SoundPlan) -> osu_lazer::argon::SampleLengths {
    use osu_core::HitObjectKind;
    let mut by_file: std::collections::HashMap<u32, f64> = std::collections::HashMap::new();
    let mut out = osu_lazer::argon::SampleLengths::new();
    for (o, cues) in map.objects.iter().zip(&plan.objects) {
        let HitObjectKind::Spinner(sp) = &o.kind else { continue };
        for (sample, span) in [(&sp.bonus_sample, cues.bonus), (&sp.bonus_max_sample, cues.bonus_max)] {
            let Some(file) = plan.cues[span.range()].iter().find_map(|c| c.file) else { continue };
            let ms = *by_file.entry(file).or_insert_with(|| sample_length_ms(plan.files[file as usize].bytes.clone()));
            out.insert(osu_lazer::argon::sample_key(sample), ms);
        }
    }
    out
}

/// Works out every sound of `map`: the layers of lazer's lookup (the map's own files only when
const HITSOUND_BAKE_MIN: f32 = 0.05;

/// `settings.beatmap_hitsounds` and `set_files` are given, then the user's skin chosen by `skin`, then the classic
/// fall-back) and the plan over them.
pub fn make_plan(map: &PlayableBeatmap, skin: Option<&str>, settings: &AudioSettings, osu: &[u8], set_files: Option<FileReader<'_>>, classic_behind_map: bool) -> Result<SoundPlan, String> {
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
            (None, if classic_behind_map { crate::legacy::classic_skin() } else { None }, builtin)
        }
    };
    let beatmap = match (settings.beatmap_hitsounds, set_files) {
        (true, Some(read)) => Some(plan::beatmap_skin(map, osu, read)),
        _ => None,
    };
    let map_config = crate::settings::beatmap_skins().then(|| osu_skin::SkinConfig::parse(osu));
    let layers = SkinLayers { beatmap, user, fallback, builtin, resources, map_config };
    plan::build(
        map,
        &layers,
        PlanSettings {
            // the live volume scales from this at play time (`SoundPlayer::set_hitsound`): 0 would lose the ratio
            hitsound: settings.hitsound.max(HITSOUND_BAKE_MIN),
            effect: settings.effect,
            positional: settings.positional,
            always_play_first_combo_break: settings.always_play_first_combo_break,
        },
    )
}

#[cfg(test)]
mod length_tests {
    use super::sample_length_ms;

    /// A mono 16-bit 44.1 kHz WAV of `frames` frames.
    fn wav(frames: u32) -> Vec<u8> {
        let data = frames * 2;
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + data).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&44100u32.to_le_bytes());
        b.extend_from_slice(&88200u32.to_le_bytes());
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&16u16.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&data.to_le_bytes());
        b.resize(b.len() + data as usize, 0);
        b
    }

    /// The length the field gives a spinner tick's sample is the file's frames over its rate (the Argon `spinnerbonus` is 13251 frames).
    #[test]
    fn a_wave_files_length_is_its_frames_over_its_rate() {
        assert!((sample_length_ms(wav(13251)) - 13251.0 / 44.1).abs() < 0.01);
        assert_eq!(sample_length_ms(b"not audio".to_vec()), 0.0);
    }
}
