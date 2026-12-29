//! The game window: joins rules, sound and drawing. See AGENTS.md.
#![recursion_limit = "512"] // the settings file is one `json!` literal with many keys
#[cfg(test)]
pub(crate) fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}
/// A file under `reference/`, read when the test runs: those are not in git, so `include_bytes!` would stop every test of a clean
/// checkout from compiling, and not only the ones that need the file.
#[cfg(test)]
pub(crate) fn reference_file(path: &str) -> &'static [u8] {
    let path = manifest_dir().join("../../reference").join(path);
    std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())).leak()
}

pub mod edition;
pub mod anim;
#[cfg(feature = "memprof")]
pub mod memprof;
pub mod audio_render;
pub mod autoplay;
pub mod break_dim;
pub mod app;
pub mod args;
pub mod console;
pub mod changelog;
pub mod clipboard;
pub mod cursor;
pub mod diag;
pub mod dropped;
pub mod event_loop;
pub mod firstrun;
pub mod net;
pub mod drawlog;
pub mod fixture;
pub mod fps_view;
pub mod gpu_guard;
pub mod frame;
pub mod game;
pub mod handoff;
pub mod hidden;
pub mod hub;
pub mod icon;
pub mod hud;
pub mod hud_anim;
pub mod input;
pub mod input_modes;
pub mod input_pacing;
pub mod keys;
pub mod latency_view;
pub mod tablet_view;
pub mod lazer_db;
pub mod lazer_field;
pub mod legacy_flashlight;
pub mod lazer_flow;
pub mod mod_presets;
pub mod own_collections;
pub mod panel_pictures;
pub mod own_skins;
pub mod stable;
pub mod stable_collections;
pub mod stable_osz;
pub mod lazer_hud;
pub mod lazer_menu;
pub mod lazer_mods;
pub mod mod_extras;
pub mod lazer_settings;
pub mod lazer_listing;
pub mod lazer_profile;
pub mod listing_net;
pub mod lazer_toolbar;
pub mod menu_bg;
pub mod menu_cursor;
pub mod lazer_volume;
pub mod track_fx;
pub mod lazer_play;
pub mod lazer_replay;
pub mod beat_sounds;
pub mod lazer_select;
pub mod legacy;
mod local_time;
pub mod menu_images;
pub mod menu_screen;
pub mod motion_early_redraw;
pub mod music_gate;
pub mod loader;
pub mod maintenance;
pub mod notice;
pub mod skin_browser;
pub mod startup_tips;
pub mod offsets;
mod object_window;
pub mod offscreen;
pub mod offscreen_screens;
pub mod options;
pub mod overlay;
pub mod pacing;
pub mod paths;
pub mod play;
pub mod play_keys;
pub mod play_ui;
pub mod playfield;
pub mod practice;
mod practice_ui;
pub mod miss_picker;
pub use osu_practice::practice_report;
pub mod profile;
pub mod prewarm;
pub mod probe;
pub mod qos;
pub mod rawinput;
pub mod lazer_scores;
pub mod stable_scores;
pub use osu_practice::replay_analysis;
pub mod replay_stats;
pub mod replay_source;
pub mod replay_watch;
pub mod replays;
pub mod scores;
pub mod scaling;
pub mod scroll_input;
pub mod screenshot;
pub mod screens;
pub mod session;
pub mod settings;
pub mod screen_flow;
pub mod stable_main;
pub mod skin;
pub mod sounds;
pub mod textbuf;
pub mod timed;
pub mod ui_assets;
pub mod updater;
pub mod visible;
#[cfg(windows)]
pub mod wake_clock;
/// Builds a WAV file: a canonical 44-byte header for `channels` channels at `rate` Hz and `bits` bits
/// per sample (32-bit IEEE float, the rest PCM), then `data`. `#[doc(hidden)]`, not `#[cfg(test)]`: integration
/// tests link this library built without `cfg(test)`.
#[doc(hidden)]
pub fn wav_bytes(channels: u16, rate: u32, bits: u16, data: &[u8]) -> Vec<u8> {
    let block_align = channels * (bits / 8);
    let format: u16 = if bits == 32 { 3 } else { 1 };
    let mut out = Vec::with_capacity(44 + data.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&format.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * u32::from(block_align)).to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    out
}
