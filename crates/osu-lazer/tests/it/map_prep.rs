//! [`MapPrep`] is taken over by a rebuilt playfield only when the map and everything it was made from are the same.

use osu_core::{load_playable, Mods};
use osu_lazer::argon::{ArgonSkin, SkinKind};
use osu_lazer::playfield::slider::MapPrep;
use osu_ui::TextureStore;
use std::collections::HashSet;
use std::sync::Arc;

#[test]
fn every_input_of_the_prep_is_part_of_its_key() {
    let root = crate::common::root();
    let Some(approach) = TextureStore::new(root.join(".assets/lazer"), "resources", 2.0).get("Gameplay/osu/approachcircle") else {
        skipped!(".assets/lazer has no approach circle");
        return;
    };
    let bytes = std::fs::read(root.join("reference/maps/repeat_sliders.osu")).expect("reference map");
    let load = || Arc::new(load_playable(&bytes, &Mods::none()).expect("map"));
    let map = load();
    let skin = || ArgonSkin::new(approach.clone());
    let prep = MapPrep::new(Arc::clone(&map), &skin());
    assert!(prep.sliders.iter().any(Option::is_some));
    assert!(prep.fits(&map, &skin()));
    assert!(!prep.fits(&load(), &skin()), "an equal map that is another object");
    type Change = fn(&mut ArgonSkin);
    let changes: [(&str, Change); 5] = [
        ("snaking in", |s| s.snaking_in = false),
        ("snaking out", |s| s.snaking_out = false),
        ("skin kind", |s| s.kind = SkinKind::Triangles),
        ("sample lengths", |s| s.sample_lengths = Some(Arc::default())),
        ("sample names", |s| s.sample_names = Some(Arc::new(HashSet::new()))),
    ];
    for (what, change) in changes {
        let mut other = skin();
        change(&mut other);
        assert!(!prep.fits(&map, &other), "{what}");
        assert!(MapPrep::new(Arc::clone(&map), &other).fits(&map, &other), "{what}: its own prep fits");
    }
}
