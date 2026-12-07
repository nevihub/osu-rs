//! lazer: `LegacyBeatmapSkin` reads the map's `[General]`: its `SpinnerFrequencyModulate` answers before the user's skin (when `BeatmapSkins`
//! is on), and its `LayeredHitSounds: 0` silences its own layered samples (`LegacySkinTransformer.GetSample`).

use crate::common::root;
use osu_app::sounds::plan::{self, PlanSettings, SkinLayers};
use osu_core::{load_playable, Mods};
use osu_skin::{FileSet, Skin, SkinOptions};
use std::sync::Arc;

const SET: PlanSettings = PlanSettings { hitsound: 1.0, effect: 1.0, positional: 0.2, always_play_first_combo_break: true };

#[test]
fn a_maps_spinner_setting_answers_before_the_users_skin() {
    let bytes = std::fs::read(root().join("reference/maps/spinner_heavy.osu")).unwrap();
    let map = Arc::new(load_playable(&bytes, &Mods::none()).unwrap());
    let config = |on: bool| Some(osu_skin::SkinConfig::parse(format!("[General]\nSpinnerFrequencyModulate: {}\n", u8::from(on)).as_bytes()));
    let user = || Some(Skin::from_files("user", FileSet::new(), SkinOptions::default()).unwrap());
    let none = plan::build(&map, &SkinLayers { user: user(), ..Default::default() }, SET).unwrap();
    assert!(none.spinner_frequency_modulate, "nobody says: lazer's default is on");
    let off = plan::build(&map, &SkinLayers { user: user(), map_config: config(false), ..Default::default() }, SET).unwrap();
    assert!(!off.spinner_frequency_modulate, "the map's own setting answers first");
    let on = plan::build(&map, &SkinLayers { user: user(), map_config: config(true), ..Default::default() }, SET).unwrap();
    assert!(on.spinner_frequency_modulate);
}

#[test]
fn the_map_sound_skin_carries_the_osu_as_its_config() {
    let osu = std::fs::read(root().join("reference/maps/spinner_heavy.osu")).unwrap();
    let map = load_playable(&osu, &Mods::none()).unwrap();
    let mut text = String::from_utf8_lossy(&osu).into_owned();
    text = text.replacen("[General]", "[General]\nLayeredHitSounds: 0", 1);
    let skin = plan::beatmap_skin(&map, text.as_bytes(), &|_| None);
    assert_eq!(skin.config().layered_hit_sounds(), Some(false));
}
