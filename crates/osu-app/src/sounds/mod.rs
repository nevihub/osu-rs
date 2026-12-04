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
use osu_skin::{Skin, SkinOptions};
use plan::{PlanSettings, SkinLayers};

/// Where the map's own files come from, for lazer's `BeatmapHitsounds` setting when it is on.
pub type FileReader<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

/// Works out every sound of `map`: the layers of lazer's lookup (the map's own files only when
/// `settings.beatmap_hitsounds` and `set_files` are given, then the user's skin chosen by `skin`, then the classic
/// fall-back) and the plan over them.
pub fn make_plan(map: &PlayableBeatmap, skin: Option<&str>, settings: &AudioSettings, set_files: Option<FileReader<'_>>) -> Result<SoundPlan, String> {
    let picked = crate::legacy::pick(skin)?;
    let (user, fallback) = match picked {
        Some(p) => (Some(p.user), p.fallback),
        // The Argon look has no sound files here: lazer's classic skin stands in for it.
        // shortcut: Argon's own samples are not extracted, so the classic ones play; extract them to be exact.
        None => {
            let classic = crate::legacy::classic_dir()
                .map(|d| Skin::from_folder(&d, SkinOptions { is_classic_default: true, ..SkinOptions::default() }))
                .transpose()
                .map_err(|e| e.to_string())?;
            (None, classic)
        }
    };
    let beatmap = match (settings.beatmap_hitsounds, set_files) {
        (true, Some(read)) => Some(plan::beatmap_skin(map, read)),
        _ => None,
    };
    let layers = SkinLayers { beatmap, user, fallback };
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
