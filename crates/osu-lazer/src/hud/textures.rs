//! The textures the HUD draws (lazer's own resources), loaded once by the host.
//!
//! lazer: `textures.Get(@"KeyCounter/key-up")` (DefaultKeyCounter), `Icons/BeatmapDetails/mod-icon` (ModIcon), `Online/avatar-guest`
//! (DrawableAvatar). The files come from `.assets/lazer` (`extract-lazer-assets --filter Textures.KeyCounter --filter
//! Textures.Online.avatar-guest --filter mod-icon`, kept out of git).

use osu_ui::{Texture, TextureStore};
use std::path::Path;

#[derive(Clone, Default)]
pub struct HudTextures {
    pub key_up: Option<Texture>,
    pub key_glow: Option<Texture>,
    pub mod_icon: Option<Texture>,
    /// store `resources/large` (the avatar store: scale adjust 1)
    pub avatar_guest: Option<Texture>,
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
        }
    }
}
