//! The textures the HUD draws (lazer's own resources), loaded once by the host.
//!
//! lazer: `textures.Get(@"KeyCounter/key-up")` (DefaultKeyCounter), `Icons/BeatmapDetails/mod-icon` (ModIcon), `Online/avatar-guest`
//! (DrawableAvatar). The files come from `.assets/lazer` (`extract-lazer-assets --filter Textures.KeyCounter --filter
//! Textures.Online.avatar-guest --filter mod-icon`, kept out of git). The icon glyphs (`SpriteIcon`) come from `osu_ui::icons`.

use osu_ui::icons::{fa, IconStore};
use osu_ui::{Texture, TextureStore};
use std::cell::RefCell;
use std::path::Path;

/// The icons the HUD's `SpriteIcon`s show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// `FontAwesome.Solid.ChevronLeft`
    ChevronLeft,
    /// `FontAwesome.Solid.ChevronRight`
    ChevronRight,
    /// `FontAwesome.Solid.Times`
    Times,
    /// `OsuIcon.Hare`
    Hare,
    /// `OsuIcon.Tortoise`
    Tortoise,
    /// `OsuIcon.ModAutoplay`
    ModAutoplay,
    /// `OsuIcon.ModEasy`
    ModEasy,
    /// `OsuIcon.ModNoFail`
    ModNoFail,
    /// `OsuIcon.ModHalfTime`
    ModHalfTime,
    /// `OsuIcon.ModHardRock`
    ModHardRock,
    /// `OsuIcon.ModSuddenDeath`
    ModSuddenDeath,
    /// `OsuIcon.ModPerfect`
    ModPerfect,
    /// `OsuIcon.ModDoubleTime`
    ModDoubleTime,
    /// `OsuIcon.ModHidden`
    ModHidden,
    /// `OsuIcon.ModFlashlight`
    ModFlashlight,
    /// `OsuIcon.ModTraceable`
    ModTraceable,
}

/// The glyph textures of [`Icon`]. A glyph that could not be loaded is `None` (the `SpriteIcon` then draws nothing).
#[derive(Clone, Default)]
pub struct HudIcons {
    glyphs: [Option<Texture>; 16],
}

impl HudIcons {
    /// Reads the FontAwesome fonts and the `Icons` textures from `assets`; with no fonts there, every glyph is missing.
    pub fn load(assets: &Path) -> HudIcons {
        let Ok(mut store) = IconStore::load(assets) else { return HudIcons::default() };
        HudIcons {
            glyphs: [
                store.solid(fa::CHEVRON_LEFT),
                store.solid(fa::CHEVRON_RIGHT),
                store.solid(fa::TIMES),
                store.osu_icon("hare"),
                store.osu_icon("tortoise"),
                store.osu_icon("Mods/mod-autoplay"),
                store.osu_icon("Mods/mod-easy"),
                store.osu_icon("Mods/mod-no-fail"),
                store.osu_icon("Mods/mod-half-time"),
                store.osu_icon("Mods/mod-hard-rock"),
                store.osu_icon("Mods/mod-sudden-death"),
                store.osu_icon("Mods/mod-perfect"),
                store.osu_icon("Mods/mod-double-time"),
                store.osu_icon("Mods/mod-hidden"),
                store.osu_icon("Mods/mod-flashlight"),
                store.osu_icon("Mods/mod-traceable"),
            ],
        }
    }

    pub fn get(&self, icon: Icon) -> Option<Texture> {
        self.glyphs[icon as usize].clone()
    }
}

thread_local! {
    /// The icons of the HUD being built on this thread (`Hud::new` sets them: lazer's `SpriteIcon` looks its glyph up in the game's font store).
    static ICONS: RefCell<HudIcons> = RefCell::new(HudIcons::default());
}

/// Makes `icons` the glyphs `SpriteIcon`s built from now on on this thread get.
pub fn install_icons(icons: &HudIcons) {
    ICONS.with(|i| *i.borrow_mut() = icons.clone());
}

/// The installed glyph of `icon`.
pub fn icon(icon: Icon) -> Option<Texture> {
    ICONS.with(|i| i.borrow().get(icon))
}

#[derive(Clone, Default)]
pub struct HudTextures {
    pub key_up: Option<Texture>,
    pub key_glow: Option<Texture>,
    pub mod_icon: Option<Texture>,
    /// store `resources/large` (the avatar store: scale adjust 1)
    pub avatar_guest: Option<Texture>,
    pub icons: HudIcons,
}

impl HudTextures {
    /// A missing file leaves its texture `None` (the sprite then draws nothing and has no size).
    pub fn load(assets: &Path) -> HudTextures {
        let mut resources = TextureStore::new(assets, "resources", 2.0);
        let mut large = TextureStore::new(assets, "resources/large", 1.0);
        HudTextures {
            key_up: resources.get("KeyCounter/key-up"),
            key_glow: resources.get("KeyCounter/key-glow"),
            mod_icon: resources.get("Icons/BeatmapDetails/mod-icon"),
            avatar_guest: large.get("Online/avatar-guest"),
            icons: HudIcons::load(assets),
        }
    }

    /// Appends every loaded HUD texture's `UiImage` handle to `out` for atlas prewarming ahead of play.
    pub fn ui_images(&self, out: &mut Vec<osu_render::UiImage>) {
        for tex in [&self.key_up, &self.key_glow, &self.mod_icon, &self.avatar_guest].into_iter().flatten() {
            out.push(tex.image());
        }
        for tex in self.icons.glyphs.iter().flatten() {
            out.push(tex.image());
        }
    }
}
