//! The textures the results screen draws (lazer's own resources), loaded once by the host.
//!
//! lazer: `Icons/BeatmapDetails/mod-icon` (ModIcon), `OsuIcon.RulesetOsu` (DifficultyIcon), FontAwesome glyphs of the bottom buttons
//! (`FontAwesome.Solid.Book`, `Regular.Heart`, `Solid.Download`, `Solid.Play`).

use crate::song_select::ui::Glyphs;
use osu_ui::icons::IconStore;
use osu_ui::{Texture, TextureStore};
use std::path::Path;

#[derive(Clone, Default)]
pub struct ResultsTextures {
    pub mod_icon: Option<Texture>,
    /// `Icons/BeatmapDetails/mod-icon-extender` (ModIcon's extended background)
    pub mod_extender: Option<Texture>,
    /// FontAwesome cog (`ModIcon`'s adjustment marker) and circle (its background)
    pub cog: Option<Texture>,
    pub circle: Option<Texture>,
    pub ruleset_osu: Option<Texture>,
    /// `Mod.Icon` (`OsuIcon.Mod*`) by acronym, of every mod of lazer's osu! table
    pub mods: Vec<(&'static str, Option<Texture>)>,
    pub download: Option<Texture>,
    /// `FontAwesome.Solid.Check` (the replay button's check mark)
    pub check: Option<Texture>,
    pub play: Option<Texture>,
    pub redo: Option<Texture>,
    pub book: Option<Texture>,
    pub heart_regular: Option<Texture>,
    /// `Online/avatar-guest` of the `resources/large` store (what a `DrawableAvatar` shows with no online user)
    pub avatar_guest: Option<Texture>,
    pub glyphs: Glyphs,
}

impl ResultsTextures {
    /// `Mod.Icon` of the mod with `acronym` (`None`: not in the table or the glyph file is missing).
    pub fn mod_glyph(&self, acronym: &str) -> Option<Texture> {
        self.mods.iter().find(|(a, _)| *a == acronym).and_then(|(_, t)| t.clone())
    }

    /// A missing file leaves its texture `None` (the sprite then draws nothing and has no size).
    pub fn load(assets: &Path) -> ResultsTextures {
        let mut resources = TextureStore::new(assets, "resources", 2.0);
        let mut t = ResultsTextures { mod_icon: resources.get("Icons/BeatmapDetails/mod-icon"), mod_extender: resources.get("Icons/BeatmapDetails/mod-icon-extender"), avatar_guest: TextureStore::new(assets, "resources/large", 1.0).get("Online/avatar-guest"), glyphs: Glyphs::load(assets), ..ResultsTextures::default() };
        if let Ok(mut icons) = IconStore::load(assets) {
            t.ruleset_osu = icons.osu_icon("RulesetOsu");
            t.mods = crate::mod_select::model::ModDef::all().iter().map(|d| (d.acronym, icons.osu_icon(d.icon))).collect();
            t.download = icons.solid('\u{f019}');
            t.check = icons.solid('\u{f00c}');
            t.play = icons.solid('\u{f04b}');
            t.redo = icons.solid('\u{f01e}');
            t.book = icons.solid('\u{f02d}');
            t.heart_regular = icons.font_awesome("FontAwesome-Regular", '\u{f004}');
            t.cog = icons.solid('\u{f013}');
            t.circle = icons.solid('\u{f111}');
        }
        t
    }
}
