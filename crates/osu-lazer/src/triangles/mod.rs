//! The Triangles (default) skin's osu!standard gameplay pieces, ported onto `osu-ui` as the Argon ones in `crate::argon` are.
//!
//! lazer: osu.Game.Rulesets.Osu/Skinning/Default/*.cs (the pieces), osu.Game/Skinning/TrianglesSkin.cs,
//! osu.Game.Rulesets.Osu/Skinning/Default/OsuTrianglesSkinTransformer.cs.
//!
//! The hit circle drawable, the slider and spinner drawables and the playfield layers are shared with the Argon skin
//! (`crate::argon`, `crate::playfield`): they pick these pieces when their `ArgonSkin` is `SkinKind::Triangles`.
//!
//! - `main_circle_piece`: `MainCirclePiece` and what is in it (`GlowPiece`, `CirclePiece`, `NumberPiece`, `FlashPiece`, `ExplodePiece`).
//! - `pieces`: `TrianglesPiece` (the older `Triangles` class, in `osu-ui`) and the small pieces the skin shares.
//! - `spinner`: `DefaultSpinner` and the pieces below it.
//!
//! The slider pieces (`DefaultSliderBody`, `DefaultFollowCircle`, `DefaultSliderBall`, `DefaultReverseArrow`, the default tick) are
//! built where the Argon ones are, in `crate::playfield::slider` and `crate::playfield::nested`.

pub mod main_circle_piece;
pub mod pieces;
pub mod spinner;

use osu_ui::Texture;
use std::path::Path;

/// The pictures of lazer's resource store the Triangles pieces draw (`textures.Get(...)`).
#[derive(Clone)]
pub struct TrianglesTextures {
    /// `Gameplay/osu/disc` (`CirclePiece`)
    pub disc: Texture,
    /// `Gameplay/osu/ring-glow` (`GlowPiece`)
    pub ring_glow: Texture,
    /// `FontAwesome.Solid.Asterisk` (`SpinnerCentreLayer`'s symbol), see `load_asterisk`
    pub asterisk: Texture,
    /// The particles of the hit circle drawables that went back to their pools, see `main_circle_piece::TrianglesPools`. Clones of
    /// the textures share it.
    pub pools: main_circle_piece::TrianglesPools,
}

/// The `FontAwesome-Solid` glyph `Asterisk` as a texture. `framework_fonts`:
/// `reference/upstream/osu-framework/osu.Framework/Resources/Fonts/FontAwesome5`.
pub fn load_asterisk(framework_fonts: &Path) -> Result<Texture, String> {
    let bin = std::fs::read(framework_fonts.join("FontAwesome-Solid.fnt")).map_err(|e| format!("FontAwesome-Solid.fnt: {e}"))?;
    let mut pages = Vec::new();
    for p in 0..9 {
        match std::fs::read(framework_fonts.join(format!("FontAwesome-Solid_{p}.png"))) {
            Ok(b) => pages.push(b),
            Err(_) => break,
        }
    }
    let refs: Vec<&[u8]> = pages.iter().map(Vec::as_slice).collect();
    let mut store = osu_render::FontStore::new(100.0);
    store.add_font("Fonts/FontAwesome5/FontAwesome-Solid", &bin, &refs).map_err(|e| e.to_string())?;
    let g = store.get("FontAwesome-Solid", '\u{f069}').ok_or("FontAwesome-Solid has no asterisk glyph")?;
    let image = g.texture.ok_or("the asterisk glyph has no pixels")?;
    Ok(Texture::from_image("FontAwesome-Solid/asterisk", "fonts", image, (g.width * 100.0).round() as u32, (g.height * 100.0).round() as u32, 100.0))
}
