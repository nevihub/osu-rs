//! osu!lazer's game-side UI components and gameplay drawables, ported onto `osu-ui` (the framework layer) and drawn through
//! `osu-render`. Every class carries a `// lazer: <file> <Class.Method>` mark.
//!
//! - `argon`: the Argon skin's hit circle (`DrawableHitCircle`, `ArgonMainCirclePiece`, the approach circle).
//! - `triangles`: the Triangles (default) skin's gameplay pieces, picked by the playfield when its skin is `SkinKind::Triangles`.
//! - the pause menu slice (`PauseOverlay`, `GameplayMenuOverlay`, `DialogButton`, `HoverSounds`, `TrianglesV2`, `OsuColour`):
//!   modules are added as they are ported.
//!
//! Slice checks (docs/LAZER-PORT.md step 3) are in `examples/` and `tests/`; `check/` holds the compare helpers.
#![forbid(unsafe_code)]

#[cfg(test)]
pub(crate) fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}


pub mod actions;
pub mod screen_scaling;
pub mod ui_scale;
pub mod argon;
pub mod button;
pub mod clipboard;
pub mod atlas_log;
pub mod beatmap_listing;
pub mod break_tracker;
pub mod changelog;
pub mod colour;
pub mod collections_slice;
pub mod cursor;
pub mod delayed_resume;
pub mod dialog;
pub mod drawer;
pub mod dropdown_core;
pub mod osu_dropdown;
pub mod fast_mode;
pub mod fps_counter;
pub mod dialog_slice;
pub mod hit_object_order;
pub mod hover;
pub mod hud;
pub mod lang;
mod lang_data;
pub mod legacy;
pub mod main_menu;
pub mod music;
pub mod mod_select;
pub mod overlay;
pub mod notification;
pub mod number_format;
pub mod popover;
pub mod player_loader;
pub mod playfield;
pub mod profile_overlay;
pub mod results;
pub mod replay_analysis;
pub mod replay_overlay;
pub mod replay_timeline;
pub mod stable_tools;
pub mod report;
pub mod resume;
pub mod rng;
pub mod screen_fx;
pub mod scroll_drag;
pub mod selection;
pub mod spm;
pub mod settings;
mod slider_sound;
pub mod slice;
pub mod slice_rig;
pub mod song_select;
pub mod sound;
pub mod text;
pub mod text_box_view;
pub mod text_edit;
pub mod toolbar;
pub mod toolbar_slice;
pub mod volume;
pub mod track_audio;
pub mod tooltip;
pub mod triangles;
