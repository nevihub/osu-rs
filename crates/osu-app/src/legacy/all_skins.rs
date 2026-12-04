//! Loads every skin of the user's lazer library (read-only) through the real loader and prints one line each.
//! `cargo test -p osu-app all_skins -- --ignored --nocapture`. Needs a GPU adapter, `reference/library/skins.json`
//! and the classic fall-back folder.

use osu_render::{RenderConfig, Renderer};
use osu_skin::{Skin, SkinIndex, SkinOptions};

#[test]
#[ignore = "reads the user's whole skin library"]
fn all_skins() {
    let index = SkinIndex::load(&crate::paths::skin_index().unwrap()).unwrap();
    let classic = super::load::classic_dir().expect("no .assets/lazer-classic");
    let (mut ok, mut bad) = (0, 0);
    for e in index.skins.iter().filter(|e| e.is_file_skin()) {
        let t = std::time::Instant::now();
        // A renderer per skin: the pictures of one skin must not fill the GPU for the next.
        let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
        let mut r = pollster::block_on(Renderer::new_offscreen(16, 16, cfg)).expect("no usable GPU adapter");
        let fb = Skin::from_folder(&classic, SkinOptions { is_classic_default: true, ..SkinOptions::default() }).unwrap();
        let res = index
            .open_entry(e)
            .map_err(|e| e.to_string())
            .and_then(|u| super::load::load_skins(&mut r, u, Some(fb), &index));
        match res {
            Ok(l) => {
                ok += 1;
                let sp = l.spinner.as_ref().map_or("none", |s| if s.new_style { "new" } else { "old" });
                let j = |s: &Option<super::JudgeSet>| s.as_ref().map_or('-', |s| if s.particle.is_some() { 'P' } else { 'o' });
                println!(
                    "OK   v{:<4} {:>5.0}ms spinner={sp} judge[0,50,100,300]={}{}{}{} | {}",
                    l.version, t.elapsed().as_secs_f64() * 1000.0, j(&l.miss), j(&l.meh), j(&l.ok), j(&l.great), e.name
                );
            }
            Err(m) => {
                bad += 1;
                println!("FAIL {} | {m}", e.name);
            }
        }
    }
    println!("loaded {ok}, failed {bad}");
    assert_eq!(bad, 0);
}
