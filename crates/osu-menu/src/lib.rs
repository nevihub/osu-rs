//! The song menu: search, list, details and practice options. Builds a `Scene`; opens no window and plays no sound.
//!
//! The app owns the window, the sound and the game. It feeds [`Event`]s to [`Menu::handle`], calls
//! [`Menu::update`] once per frame, draws with [`Menu::build`], and reacts to the returned [`Action`]s.

#![forbid(unsafe_code)]

mod colour;
mod draw;
pub mod filter;
mod geo;
mod header;
mod images;
mod overlay;
mod ui;
#[cfg(test)]
mod ui_tests;
mod menu;
mod look;
mod model;
mod options;
mod scan_note;
mod scores;
mod wipe;
mod text;

pub use colour::star_colour;
pub use wipe::WIPE_OUT_MS;
pub use images::{ImageKey, ImageKind, Want};
pub use header::{parse_header, Header};
pub use menu::{Action, Event, Key, ListRow, Menu, PlayRequest, Selection, Stats};
pub use look::{clear_overrides as clear_skin_pictures, set_override as set_skin_picture, set_song_select_colours};
pub use model::{GroupMode, PreparedModel, SortMode};
pub use options::{AccuracyChallengeOptions, AssistOptions, ClassicOptions, MapModOptions, Override, PlayOptions, RandomOptions, TargetPracticeOptions};
pub use ui::{Img, Ui, Weight};
pub use scan_note::scan_line;
pub use scores::ScoreRow;
pub use text::{Fonts, REPLACEMENT};
