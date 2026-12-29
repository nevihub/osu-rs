mod golden;
mod golden_samples;
mod malformed_beatmap;
mod mod_goldens;
mod samples_rules;
mod storyboard_start;

fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}
