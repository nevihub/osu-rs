//! The map's own skin: the pictures and `[General]`/`[Colours]` settings its folder carries, as lazer's `LegacyBeatmapSkin` reads them.
//!
//! lazer: `BeatmapSkinProvidingContainer` puts the map's skin before the user's (`SkinStack::with_beatmap`); `BeatmapSkins` lets its
//! pictures, drawables and settings answer, `BeatmapColours` its colours, `BeatmapHitsounds` its samples (`crate::sounds`).

use osu_skin::{FileSet, Skin, SkinOptions};
use std::collections::HashSet;

/// A picture file name reduced to the element it may stand for: lower case, no extension, no `@2x`, no frame number
/// (`sliderb3.png` and `Followpoint-12@2x.png` give `sliderb` and `followpoint`).
fn element_stem(name: &str) -> String {
    let lower = name.replace('\\', "/").to_lowercase();
    let no_ext = lower.rsplit_once('.').map_or(lower.as_str(), |(s, _)| s);
    let no_scale = no_ext.strip_suffix("@2x").unwrap_or(no_ext);
    no_scale.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end_matches('-').to_string()
}

fn is_picture(name: &str) -> bool {
    let n = name.to_lowercase();
    n.ends_with(".png") || n.ends_with(".jpg") || n.ends_with(".jpeg")
}

/// The element names the user's skin and lazer's classic skin know: a map file with another name is storyboard or background art that no
/// gameplay lookup asks for, so it is not read.
// shortcut: an element only the map's skin has and neither of these has (a picture lazer's legacy lookups would ask for but the classic
// skin lacks) is missed; upgrade by listing lazer's legacy lookup names in osu-skin.
pub fn known_elements(skins: &[&Skin]) -> HashSet<String> {
    skins.iter().flat_map(|s| s.files().names()).filter(|n| is_picture(n)).map(element_stem).collect()
}

/// The map's skin for a play with the settings now (`BeatmapSkins`, `BeatmapColours`), when the user's skin is a file skin.
// shortcut: a built-in user skin (Argon, Triangles) gets no map skin; lazer inserts the classic skin behind the map's pictures there
// (`BeatmapSkinProvidingContainer` `classicFallback`); upgrade when the Argon look takes a skin chain.
pub fn for_play(skin: Option<&str>, osu: &[u8], names: &[String], read: &dyn Fn(&str) -> Option<Vec<u8>>) -> Option<MapSkin> {
    let (skins, colours) = (crate::settings::beatmap_skins(), crate::settings::beatmap_colours());
    if !skins && !colours {
        return None;
    }
    let picked = super::pick(skin).ok()??;
    let mut skins_of = vec![&picked.user];
    skins_of.extend(picked.fallback.as_ref());
    let known = known_elements(&skins_of);
    MapSkin::read(osu, names, read, &known, skins, colours)
}

/// The files of one map's skin, read once at the play's start.
pub struct MapSkin {
    key: String,
    osu: Vec<u8>,
    files: Vec<(String, Vec<u8>)>,
    /// `OsuSetting.BeatmapSkins` and `BeatmapColours` when it was read.
    pub skins: bool,
    pub colours: bool,
}

impl MapSkin {
    /// Reads the element pictures of the set (`names` lists its files, `read` reads one) and keeps the `.osu` as the skin's config.
    /// `None` when both settings are off.
    pub fn read(osu: &[u8], names: &[String], read: &dyn Fn(&str) -> Option<Vec<u8>>, known: &HashSet<String>, skins: bool, colours: bool) -> Option<MapSkin> {
        if !skins && !colours {
            return None;
        }
        let mut files = Vec::new();
        if skins {
            for n in names.iter().filter(|n| is_picture(n) && known.contains(&element_stem(n))) {
                if let Some(bytes) = read(n) {
                    files.push((n.clone(), bytes));
                }
            }
        }
        let key = format!("map:{}:{}{}", osu_core::golden::md5_hex(osu), u8::from(skins), u8::from(colours));
        Some(MapSkin { key, osu: osu.to_vec(), files, skins, colours })
    }

    /// Names the skin set this map's skin is part of (the playfield and HUD cache pictures by it).
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The number of pictures the map carries for the player.
    pub fn pictures(&self) -> usize {
        self.files.len()
    }

    /// lazer: `LegacyBeatmapSkin` (`AllowHighResolutionSprites` off, custom sample banks on, no default combo colours); the `.osu` is its
    /// `skin.ini` (`LegacySkinDecoder` reads `[General]` and `[Colours]` from it).
    pub fn skin(&self) -> Skin {
        let mut set = FileSet::new();
        set.insert_memory("skin.ini", self.osu.clone());
        for (n, b) in &self.files {
            set.insert_memory(n, b.clone());
        }
        Skin::from_files("beatmap", set, SkinOptions { use_custom_sample_banks: true, allow_high_resolution_sprites: false, allow_default_combo_colours: false, ..Default::default() })
            .expect("a skin made of files in memory always opens")
    }

    /// The user's chain with this map's skin in front, as `BeatmapSkinProvidingContainer` gates it.
    pub fn stack(&self, user: Skin, fallback: Option<Skin>) -> osu_skin::SkinStack {
        osu_skin::SkinStack::new(user, fallback).with_beatmap(self.skin(), self.skins, self.colours)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OSU: &str = "osu file format v14\n\n[General]\nMode: 0\nSampleSet: Normal\n\n[Colours]\nCombo1 : 1,2,3\nSliderBorder : 9,8,7\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";

    fn empty_user() -> Skin {
        Skin::from_files("user", FileSet::new(), SkinOptions::default()).unwrap()
    }

    #[test]
    fn only_pictures_some_skin_knows_are_read_and_the_osu_gives_the_colours() {
        let known: HashSet<String> = ["hitcircle", "sliderb"].iter().map(|s| s.to_string()).collect();
        let names: Vec<String> = ["hitcircle.png", "SliderB3.png", "sb/bg.png", "audio.mp3", "bg.jpg"].iter().map(|s| s.to_string()).collect();
        let read = |n: &str| Some(n.as_bytes().to_vec());
        let m = MapSkin::read(OSU.as_bytes(), &names, &read, &known, true, true).unwrap();
        assert_eq!(m.pictures(), 2, "the storyboard art, the sound and the background are not read");
        let skin = m.skin();
        assert!(skin.files().contains("hitcircle.png") && skin.files().contains("sliderb3.png"));
        // [Colours] of the .osu answers as the map's skin.ini, with BeatmapSkins off too
        let colours_only = MapSkin::read(OSU.as_bytes(), &names, &read, &known, false, true).unwrap();
        assert_eq!(colours_only.pictures(), 0);
        assert_eq!(colours_only.stack(empty_user(), None).slider_border(), osu_skin::Colour::new(9, 8, 7, 255));
        // BeatmapColours off: the colours stay out
        let skins_only = MapSkin::read(OSU.as_bytes(), &names, &read, &known, true, false).unwrap();
        assert_eq!(skins_only.stack(empty_user(), None).slider_border(), osu_skin::Colour::WHITE);
        assert!(MapSkin::read(OSU.as_bytes(), &names, &read, &known, false, false).is_none());
        assert_ne!(m.key(), colours_only.key(), "the pictures are cached per map and setting");
    }

    #[test]
    fn stems_drop_extension_scale_and_frame_numbers() {
        assert_eq!(element_stem("Sliderb3.PNG"), "sliderb");
        assert_eq!(element_stem("followpoint-12@2x.png"), "followpoint");
        assert_eq!(element_stem("score-comma.png"), "score-comma");
        assert_eq!(element_stem("hit100k.png"), "hit100k");
    }
}
