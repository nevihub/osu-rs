//! The HUD of a legacy (file) skin: the layout `LegacySkin` and the osu! ruleset's `OsuLegacySkinTransformer` give `MainHUDComponents`,
//! and the components they hold.
//!
//! - [`skin`]: what the HUD reads from a skin ([`skin::LegacySkinSource`]) and the loader of its textures and glyph stores.
//! - [`text`]: `LegacySpriteText`, the number pictures of the skin as a font.
//! - [`counters`]: `LegacyScoreCounter`, `LegacyAccuracyCounter`, `LegacyDefaultComboCounter`.
//! - [`health`]: `LegacyHealthDisplay`. [`progress`]: `LegacySongProgress`. [`keys`]: `LegacyKeyCounterDisplay`.
//!   [`hit_error`]: `LegacyBarHitErrorMeter`.
//!
//! The layout itself (`GlobalSkinnableContainers.MainHUDComponents` with and without the ruleset) is in `overlay.rs` with the Argon and
//! Triangles ones.

pub mod counters;
pub mod health;
pub mod hit_error;
pub mod keys;
pub mod progress;
pub mod skin;
pub mod text;

pub use skin::{FolderSkin, FolderSkinStack, LegacyHudConfig, LegacyHudSkin, LegacySkinSource, SkinAnimation, SkinImage};
