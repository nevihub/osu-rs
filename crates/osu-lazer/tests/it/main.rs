include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/test-support/skip.rs"));

mod argon_playfield;
mod circle_states;
mod dialog_slice;
mod fail_drop;
mod hud_pixels;
mod intro_slice;
mod main_menu_slice;
mod mod_select;
mod mods_playfield;
mod player_loader_slice;
mod results_slice;
mod settings_pixels;
mod settings_slice;
mod slider_meshes;
mod song_select_footer;
mod song_select_options;
mod song_select_logic;
mod song_select_scores;
mod spinner_pool;
mod spinner_glow_pixels;
mod tooltip;
mod toolbar_slice;
mod triangles_playfield;

/// The atlas order is process-wide state of osu-render: every check that renders offscreen holds this lock, so the pixel checks of all
/// modules do not interleave (each test file used to be its own process).
pub static PIXEL_CHECKS: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn pixel_lock() -> std::sync::MutexGuard<'static, ()> {
    PIXEL_CHECKS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
