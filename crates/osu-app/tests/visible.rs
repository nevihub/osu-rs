//! The visible-objects window must equal a scan of every object, on real maps.

use osu_app::visible::VisibleIndex;
use osu_core::{load_playable, Mods};
use std::path::PathBuf;

fn map(name: &str) -> Vec<u8> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reference/maps").join(name);
    std::fs::read(&p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()))
}

#[test]
fn window_matches_brute_force() {
    for name in ["long_hard.osu", "spinner_heavy.osu", "repeat_sliders.osu", "multi_bpm.osu", "stacks.osu"] {
        for mods in ["NM", "DT+HR", "EZ+HT"] {
            let m = load_playable(&map(name), &Mods::from_codes(mods).unwrap()).unwrap();
            let idx = VisibleIndex::new(&m.objects);
            let end = m.objects.iter().map(|o| o.end_time).fold(0.0, f64::max);
            let mut out = Vec::new();
            let mut t = -3000.0;
            let mut nonempty = 0;
            while t < end + 3000.0 {
                idx.at(t, &mut out);
                assert_eq!(out, idx.at_brute_force(t), "{name} {mods} t={t}");
                nonempty += usize::from(!out.is_empty());
                t += 37.0;
            }
            assert!(nonempty > 10, "{name} never shows anything");
        }
    }
}
