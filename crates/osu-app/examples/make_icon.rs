//! Writes `crates/osu-app/assets/icon.ico` (16, 32, 48 and 256 px), drawn by `osu_app::icon`.
//! `cargo run -p osu-app --example make_icon`
fn main() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/icon.ico");
    std::fs::create_dir_all(path.parent().unwrap()).expect("assets dir");
    std::fs::write(&path, osu_app::icon::ico_bytes(&[16, 32, 48, 256])).expect("write icon.ico");
    println!("wrote {}", path.display());
}
