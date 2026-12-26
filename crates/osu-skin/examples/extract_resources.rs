//! Writes lazer's fonts, pictures and sounds to `<folder>/lazer` and `<folder>/lazer-classic`, from the install (or folder of dlls)
//! that `OSU_RS_LAZER_DIR` names: `cargo run -p osu-skin --example extract_resources -- .assets`
use osu_skin::lazer_resources::{ensure_extracted, find_lazer_install};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let folder = std::env::args_os().nth(1).ok_or("name the folder to write to")?;
    let done = ensure_extracted(&find_lazer_install()?, folder.as_ref())?;
    println!("{} ({:?})", done.lazer_dir.display(), done.report);
    Ok(())
}
