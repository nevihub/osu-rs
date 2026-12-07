//! Reads a lazer skin: files, `skin.ini`, images, sounds. No window, no GPU, no drawing, no audio decoding.
//!
//! The pieces:
//! - [`SkinIndex`] loads `reference/library/skins.json` and opens a skin (the selected one, or by id) from lazer's
//!   file store, read-only.
//! - [`Skin`] is one skin: [`Skin::texture`] (lazer `LegacySkin.GetTexture`), [`Skin::sample`] /
//!   [`Skin::hit_sample`] (`GetSample`), and [`Skin::config`] (the parsed [`SkinConfig`], lazer `SkinConfiguration`).
//! - [`SkinStack`] is the user's skin plus an optional fallback skin (a plain folder, standing in for lazer's built-in
//!   classic skin) and implements lazer's chain lookups: animations, fonts, colours, samples. The osu!standard
//!   pieces (`circle`, `slider_ball`, `cursor`, `spinner`, `judgement`, `health_bar`, ...) are in [`elements`].
//! - [`rules`] is the table the drawing job needs: element, rule, lazer source line.
//!
//! Images are decoded to RGBA8 with **straight (not pre-multiplied) alpha**; see [`Texture`].
//!
//! Labels used in the docs: PROVEN = checked against something lazer produced; STRONG = read in lazer's source;
//! LEAD = a guess. Nothing in this crate is PROVEN against a lazer run yet: it is all STRONG (ported from source).

mod cache;
mod error;
pub mod elements;
mod files;
mod index;
mod lookups;
mod ini;
pub mod lazer_resources;
pub mod nuget;
mod skin;
mod sound;
mod stack;
mod texture;
pub mod rules;

pub use cache::default_cache_dir;
pub use error::SkinError;
pub use files::FileSet;
pub use index::{SkinEntry, SkinFiles, SkinFilesIter, SkinIndex};
pub use lookups::{is_legacy_lookup, FontPrefixes, LEGACY_PICTURE_NAMES};
pub use ini::{Colour, Section, SkinConfig, DEFAULT_COMBO_COLOURS, LATEST_VERSION};
pub use skin::{Skin, SkinOptions};
pub use sound::{fallback_sample_names, is_silent, HitSample, Sample, SAMPLE_EXTENSIONS};
pub use stack::{glyph_lookup_name, Animation, AnimationSpec, Font, FontSpec, Located, SkinStack, Tex};
pub use texture::{Texture, STABLE_MAGIC_SCALE_FACTOR};
