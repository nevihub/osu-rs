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
// shortcut: the map's own files are not asked (lazer's `LegacyBeatmapSkin` can carry a `failsound`), the fail sound plays at full volume
// on the sample channel; upgrade with the beatmap layer when a map with one shows up.
pub fn fail_sound_file(skin: Option<&str>) -> Option<Vec<u8>> {
    use plan::Layers;
    let picked = crate::legacy::pick(skin).ok()??;
    let layers = SkinLayers { beatmap: None, user: Some(picked.user), fallback: picked.fallback, builtin: None, resources: None };
    let r = layers.plain("Gameplay/failsound").ok()?;
    match r.outcome {
        Outcome::Found(Layer::Skin | Layer::Fallback) => r.file.map(|(_, bytes)| bytes),
        _ => None,
    }
}

/// Works out every sound of `map`: the layers of lazer's lookup (the map's own files only when
/// `settings.beatmap_hitsounds` and `set_files` are given, then the user's skin chosen by `skin`, then the classic
/// fall-back) and the plan over them.
pub fn make_plan(map: &PlayableBeatmap, skin: Option<&str>, settings: &AudioSettings, set_files: Option<FileReader<'_>>) -> Result<SoundPlan, String> {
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
            (None, None, builtin)
        }
    };
    let beatmap = match (settings.beatmap_hitsounds, set_files) {
        (true, Some(read)) => Some(plan::beatmap_skin(map, read)),
        _ => None,
    };
    let layers = SkinLayers { beatmap, user, fallback, builtin, resources };
    plan::build(
        map,
        &layers,
        PlanSettings {
            hitsound: settings.hitsound,
            effect: settings.effect,
            positional: settings.positional,
            always_play_first_combo_break: settings.always_play_first_combo_break,
        },
    )
}
