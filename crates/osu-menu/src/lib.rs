//! The song menu: search, list, details and practice options. Builds a `Scene`; opens no window and plays no sound.
//!
//! The app owns the window, the sound and the game. It feeds [`Event`]s to [`Menu::handle`], calls
//! [`Menu::update`] once per frame, draws with [`Menu::build`], and reacts to the returned [`Action`]s.

mod colour;
mod draw;
pub mod filter;
mod geo;
mod header;
mod menu;
mod model;
mod options;
mod text;

pub use colour::{star_colour, star_text_colour};
pub use header::{parse_header, Header};
pub use menu::{Action, Event, Key, Menu, PlayRequest, Selection, Stats};
pub use model::SortMode;
pub use options::{Override, PlayOptions};
pub use text::{Fonts, REPLACEMENT};
