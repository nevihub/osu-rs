//! What the Argon hit circle takes from its surroundings: the skin (combo colours, the approach circle picture) and the two settings
//! it reads (`OsuSetting.HitLighting`, `OsuSetting.ComboColourNormalisationAmount`).

use super::colour::argon_combo_colours;
use osu_ui::{Color4, Texture};

/// lazer: osu.Game/Skinning/ArgonSkin.cs plus the defaults of `OsuConfigManager` (what the oracle's `--skin argon` run has).
pub struct ArgonSkin {
    /// `textures.Get("Gameplay/osu/approachcircle")` of lazer's own resource store.
    pub approach_circle: Texture,
    /// lazer: OsuConfigManager `OsuSetting.HitLighting` (default `true`).
    pub hit_lighting: bool,
    /// lazer: `OsuRulesetSetting.HitAnimations` (default `true`).
    pub hit_animations: bool,
    /// lazer: `ArgonSkin.Configuration.ComboColours`.
    pub combo_colours: [Color4; 6],
    /// lazer: OsuConfigManager `OsuSetting.ComboColourNormalisationAmount` (default 0.2).
    pub combo_colour_normalisation: f32,
}

impl ArgonSkin {
    pub fn new(approach_circle: Texture) -> ArgonSkin {
        ArgonSkin { approach_circle, hit_lighting: true, hit_animations: true, combo_colours: argon_combo_colours(), combo_colour_normalisation: 0.2 }
    }
}
