//! lazer's solo song select (`osu.Game/Screens/Select/SoloSongSelect.cs`, `SongSelect.cs`): the beatmap carousel with its set and
//! difficulty panels, the title wedge, the filter control and keyboard navigation, ported onto `osu-ui`.
//!
//! - `data`: the adapter (`SongSource`) a caller feeds with sets and difficulties.
//! - `criteria`, `filter`: `FilterCriteria` with the search syntax, matching and sorting (lazer's carousel filters).
//! - `carousel`: the carousel model (items, Y positions, selection, traversal, scroll, the virtualised display range).

pub mod carousel;
pub mod collections;
pub mod context_menu;
pub mod criteria;
pub mod data;
pub mod details;
pub mod details_metadata;
pub mod humanize;
pub mod background;
pub mod filter;
mod index_slot;
pub mod query_dates;
pub mod grouping;
pub mod footer;
pub mod footer_mods;
pub mod footer_tooltips;
pub mod footer_slice;
pub mod options_popover;
pub mod options_slice;
pub mod host;
pub mod filter_control;
pub mod menu;
pub mod placeholder;
pub mod wedge;
pub mod synthetic;
pub mod panel;
pub mod panel_standalone;
pub mod screen;
pub mod slice;
pub mod panel_beatmap;
pub mod panel_group;
pub mod panel_background;
pub mod panel_set;
pub mod star;
pub mod theme;
pub mod ui;
pub mod view;
pub mod widgets;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod query_tests;
