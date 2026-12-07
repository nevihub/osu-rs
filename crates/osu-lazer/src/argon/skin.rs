//! What the Argon hit circle takes from its surroundings: the skin (combo colours, the approach circle picture) and the two settings
//! it reads (`OsuSetting.HitLighting`, `OsuSetting.ComboColourNormalisationAmount`). The same struct carries the Triangles skin's
//! (`SkinKind::Triangles`): the playfield picks the skin's pieces by `kind`.

use super::colour::{argon_combo_colours, triangles_combo_colours};
use crate::triangles::TrianglesTextures;
use super::visibility::ObjectVisibility;
use osu_ui::{Color4, Texture};

/// Which of lazer's built-in skins the playfield draws with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SkinKind {
    /// lazer: osu.Game/Skinning/ArgonSkin.cs and osu.Game.Rulesets.Osu/Skinning/Argon.
    Argon,
    /// lazer: osu.Game/Skinning/TrianglesSkin.cs and osu.Game.Rulesets.Osu/Skinning/Default.
    Triangles,
    /// lazer: osu.Game.Rulesets.Osu/Skinning/Legacy and osu.Game/Skinning/LegacySkin.cs (a file skin, or lazer's built-in "classic").
    Legacy,
}

/// Sample lengths in ms by [`sample_key`].
pub type SampleLengths = std::collections::HashMap<String, f64>;

/// The key a sample has in [`SampleLengths`]: its lookup names, which decide the file a skin answers with.
pub fn sample_key(s: &osu_core::HitSample) -> String {
    let mut key = String::new();
    for n in s.lookup_names() {
        use std::fmt::Write;
        let _ = write!(key, "{n}|");
    }
    key
}

/// lazer: osu.Game/Skinning/ArgonSkin.cs plus the defaults of `OsuConfigManager` (what the oracle's `--skin argon` run has).
pub struct ArgonSkin {
    pub kind: SkinKind,
    /// `textures.Get("Gameplay/osu/approachcircle")` of lazer's own resource store.
    pub approach_circle: Texture,
    /// lazer: OsuConfigManager `OsuSetting.HitLighting` (default `true`).
    pub hit_lighting: bool,
    /// lazer: `OsuRulesetSetting.HitAnimations` (default `true`).
    pub hit_animations: bool,
    /// lazer: `ArgonSkin.Configuration.ComboColours` (or the Triangles skin's, `SkinConfiguration.DEFAULT_COMBO_COLOURS`).
    pub combo_colours: Vec<Color4>,
    /// lazer: OsuConfigManager `OsuSetting.ComboColourNormalisationAmount` (default 0.2).
    pub combo_colour_normalisation: f32,
    /// The Triangles skin's pictures (`Some` for `SkinKind::Triangles`).
    pub triangles: Option<TrianglesTextures>,
    /// `textures.Get("Gameplay/osu/spinner-glow")`: the glow behind the Argon spinner's progress arcs (`None`: no glow is drawn).
    pub spinner_glow: Option<Texture>,
    /// The pictures of the Triangles skin's default pieces (`DefaultSpinner`) a file skin ends at when neither it nor lazer's classic skin has
    /// the piece (`SkinManager.AllSources`: user skin, `DefaultClassicSkin`, `TrianglesSkin`).
    pub default_pieces: Option<TrianglesTextures>,
    /// The pictures and settings of a file skin (`Some` for `SkinKind::Legacy`).
    pub legacy: Option<std::sync::Arc<crate::legacy::LegacyFieldSkin>>,
    /// The length in ms of the sample files a play's spinner ticks play, for the skins whose files are read by the host
    /// (`PausableSkinnableSound.Length`); `None`: every length is 0. Argon's two are known without it (`argon::samples::samples_length`).
    pub sample_lengths: Option<std::sync::Arc<SampleLengths>>,
    /// What Hidden and Traceable do to the object about to be made (the playfield sets `increased` before each one).
    pub vis: ObjectVisibility,
}

impl ArgonSkin {
    pub fn new(approach_circle: Texture) -> ArgonSkin {
        ArgonSkin { kind: SkinKind::Argon, approach_circle, hit_lighting: true, hit_animations: true, combo_colours: argon_combo_colours().to_vec(), combo_colour_normalisation: 0.2, triangles: None, legacy: None, spinner_glow: None, default_pieces: None, sample_lengths: None, vis: ObjectVisibility::default() }
    }

    /// The Triangles (default) skin with lazer's default settings (what the oracle's `--skin triangles` run has).
    pub fn triangles(approach_circle: Texture, textures: TrianglesTextures) -> ArgonSkin {
        ArgonSkin { kind: SkinKind::Triangles, approach_circle, hit_lighting: true, hit_animations: true, combo_colours: triangles_combo_colours().to_vec(), combo_colour_normalisation: 0.2, triangles: Some(textures), legacy: None, spinner_glow: None, default_pieces: None, sample_lengths: None, vis: ObjectVisibility::default() }
    }

    /// A file skin: its combo colours (`SkinConfiguration.ComboColours`) and pictures. `approach_circle` is lazer's own resource, unused by
    /// the legacy pieces.
    pub fn legacy(approach_circle: Texture, skin: std::sync::Arc<crate::legacy::LegacyFieldSkin>) -> ArgonSkin {
        let combo_colours = skin.config.combo_colours.clone();
        ArgonSkin { kind: SkinKind::Legacy, approach_circle, hit_lighting: true, hit_animations: true, combo_colours, combo_colour_normalisation: 0.2, triangles: None, legacy: Some(skin), spinner_glow: None, default_pieces: None, sample_lengths: None, vis: ObjectVisibility::default() }
    }

    /// The skin with the Triangles pictures its missing pieces fall back to (see `default_pieces`).
    pub fn with_default_pieces(mut self, textures: Option<TrianglesTextures>) -> ArgonSkin {
        self.default_pieces = textures;
        self
    }

    /// The skin with the Argon spinner's glow texture.
    pub fn with_spinner_glow(mut self, glow: Texture) -> ArgonSkin {
        self.spinner_glow = Some(glow);
        self
    }

    pub fn is_triangles(&self) -> bool {
        self.kind == SkinKind::Triangles
    }

    pub fn is_legacy(&self) -> bool {
        self.kind == SkinKind::Legacy
    }
}
