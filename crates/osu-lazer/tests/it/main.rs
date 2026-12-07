include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/test-support/skip.rs"));

mod argon_playfield;
mod beatmap_listing;
mod circle_states;
mod dialog_slice;
mod fps_counter;
mod fail_drop;
mod hud_pixels;
mod intro_slice;
mod main_menu_slice;
mod mod_select;
mod mod_select_panel;
mod mod_select_presets;
mod mods_playfield;
mod notification;
mod pointer_cursor;
mod player_loader_pixels;
mod player_loader_slice;
mod results_slice;
mod settings_pixels;
mod settings_slice;
mod slider_meshes;
mod song_select_collections;
mod song_select_score_menu;
mod song_select_footer;
mod song_select_options;
mod song_select_logic;
mod song_select_scores;
mod spinner_pool;
mod spinner_glow_pixels;
mod tooltip;
mod toolbar_slice;
mod volume_overlay;
mod triangles_playfield;

#[path = "../common/mod.rs"]
mod common;
pub use common::pixel_lock;
