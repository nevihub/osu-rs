mod all_judged;
mod boundaries;
mod golden_judge;
mod replay_passes;
mod reset_seek;
mod rules;
mod score_health;
mod slider_tracking;

fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}
