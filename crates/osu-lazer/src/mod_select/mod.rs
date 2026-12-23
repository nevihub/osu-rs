//! lazer's mod select overlay (`osu.Game/Overlays/Mods`) for osu!standard, ported onto `osu-ui`.
//!
//! - `model`, `table`: the mods, their settings, compatibility, the selection rule and the score multiplier.
//! - `parts`: `ModSwitchSmall`, `ModSwitchTiny` and the mod panel.
//! - `overlay`: the header, the columns, the search box and the customisation panel.
//! - `footer`: `ModSelectFooterContent` and the `ScreenFooter` shell of the headless slice.
//! - `layer`: the overlay as a layer of a window's tree (the app's use).
//! - `slice`: a headless run of the overlay in the oracle's dump shape (the `mod-select` target of `tools/lazer-oracle`).

mod add_preset;
pub mod attributes;
mod button_tooltip;
pub mod footer;
pub mod layer;
pub mod model;
pub mod overlay;
mod overlay_ime;
pub mod parts;
mod preset_column;
mod preset_tooltip;
pub mod presets;
pub mod search;
mod sheared_button;
pub mod slice;
mod table;
