//! The osu! ruleset's legacy (file) skin pieces, ported onto `osu-ui` as the Argon ones in `crate::argon` are.
//!
//! lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/*.cs, osu.Game/Skinning/LegacyJudgementPiece{Old,New}.cs,
//! osu.Game/Skinning/LegacyKiaiFlashingDrawable.cs.
//!
//! The hit circle drawable, the slider and spinner drawables and the playfield layers are shared with the Argon skin
//! (`crate::argon`, `crate::playfield`): they pick these pieces when their `ArgonSkin` is `SkinKind::Legacy`.
//!
//! - `skin`: what the pieces read from a skin ([`skin::LegacyFieldSkin`]) and the loader.
//! - `circle`: `LegacyMainCirclePiece`, `LegacyApproachCircle` (and the slider head and tail pieces built on them).
//! - `judgement`: `LegacyJudgementPieceOld` / `LegacyJudgementPieceNew` and the lighting.

pub mod animation;
pub mod circle;
pub mod judgement;
pub mod skin;
pub mod slider;
pub mod spinner;

pub use skin::{BallPics, CursorPics, Frames, LegacyFieldConfig, LegacyFieldSkin, LegacySourceConfig, SpinnerPics};
