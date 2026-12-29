//! The map's own skin: the pictures and `[General]`/`[Colours]` settings its folder carries, as lazer's `LegacyBeatmapSkin` reads them.
//!
//! lazer: `BeatmapSkinProvidingContainer` puts the map's skin before the user's (`SkinStack::with_beatmap`); `BeatmapSkins` lets its
//! pictures, drawables and settings answer, `BeatmapColours` its colours, `BeatmapHitsounds` its samples (`crate::sounds`).
//! With a built-in user skin (Argon, Triangles) and a map that provides legacy resources (a combo font or `hitcircle`), the container also
//! holds lazer's classic skin behind the map's skin: [`MapSkin::classic`] for drawing and [`MapSkinForPlay::classic_fallback`] for the
//! container's source chain (samples gated by `BeatmapHitsounds`, see `crate::sounds`).

use super::load::Picked;
use osu_skin::{FileSet, FontPrefixes, Skin, SkinConfig, SkinOptions};

fn is_picture(name: &str) -> bool {
    let n = name.to_lowercase();
    n.ends_with(".png") || n.ends_with(".jpg") || n.ends_with(".jpeg")
}

/// The font prefixes the map's own `[Fonts]` names (`HitCirclePrefix`, `ScorePrefix`, `ComboPrefix`) and lazer's defaults.
fn prefixes_of(osu: &[u8]) -> FontPrefixes {
    let c = SkinConfig::parse(osu);
    FontPrefixes::with(&[c.hit_circle_prefix(), c.get_string("ScorePrefix"), c.get_string("ComboPrefix")])
}

/// The keys of the `.osu` format (`[General]`, `[Editor]`, `[Metadata]`, `[Difficulty]`): none of them is a skin setting.
const OSU_KEYS: &[&str] = &[
    "AudioFilename", "AudioLeadIn", "AudioHash", "PreviewTime", "Countdown", "SampleSet", "StackLeniency", "Mode", "LetterboxInBreaks",
    "StoryFireInFront", "UseSkinSprites", "AlwaysShowPlayfield", "OverlayPosition", "SkinPreference", "EpilepsyWarning", "CountdownOffset",
    "SpecialStyle", "WidescreenStoryboard", "SamplesMatchPlaybackRate", "Bookmarks", "DistanceSpacing", "BeatDivisor", "GridSize",
    "TimelineZoom", "Title", "TitleUnicode", "Artist", "ArtistUnicode", "Creator", "Version", "Source", "Tags", "BeatmapID", "BeatmapSetID",
    "HPDrainRate", "CircleSize", "OverallDifficulty", "ApproachRate", "SliderMultiplier", "SliderTickRate",
];

/// The lines of the `.osu` a skin lookup could read as a setting, sorted: every `key: value` line is one of its `skin.ini`, but a setting is a
/// bare word (the lines of `[TimingPoints]`, `[Events]` and `[HitObjects]` have commas and numbers) that the format itself does not use.
fn skin_settings(c: &SkinConfig) -> Vec<(&str, &str)> {
    let word = |k: &str| !k.is_empty() && k.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    let mut v: Vec<(&str, &str)> = c.values.iter().filter(|(k, _)| word(k) && !OSU_KEYS.contains(&k.as_str())).map(|(k, v)| (k.as_str(), v.as_str())).collect();
    v.sort_unstable();
    v
}

/// `[Colours]` entries, or a name, an author or a version the `.osu` sets as a skin.
fn has_colours_or_names(c: &SkinConfig) -> bool {
    !c.custom_combo_colours.is_empty() || !c.custom_colours.is_empty() || c.name.is_some() || c.author.is_some() || c.legacy_version != Some(1.0)
}

/// Names what the map's skin answers, and nothing else: the settings, the pictures read and the two flags. Two difficulties of one set,
/// and two maps with no skin, share it, so the loaded pictures are not read again for the next map.
fn content_key(osu: &[u8], files: &[(String, Vec<u8>)], skins: bool, colours: bool) -> String {
    use std::fmt::Write;
    let c = SkinConfig::parse(osu);
    let mut s = format!("{}{}", u8::from(skins), u8::from(colours));
    let _ = write!(s, "|{:?}|{:?}|{:?}|{:?}|{:?}", c.name, c.author, c.legacy_version, c.custom_combo_colours, skin_settings(&c));
    let mut colours_sorted: Vec<_> = c.custom_colours.iter().collect();
    colours_sorted.sort_unstable_by(|a, b| a.0.cmp(b.0));
    let _ = write!(s, "|{colours_sorted:?}");
    for (n, b) in files {
        let _ = write!(s, "|{n}:{}", osu_core::golden::md5_hex(b));
    }
    format!("map:{}", osu_core::golden::md5_hex(s.as_bytes()))
}

/// The map's skin for a play and whether lazer's `BeatmapSkinProvidingContainer` keeps its classic fallback behind it.
pub struct MapSkinForPlay {
    /// The map's skin for drawing and settings (`None` when it answers nothing or both `BeatmapSkins` and `BeatmapColours` are off).
    pub skin: Option<MapSkin>,
    /// lazer: `BeatmapSkinProvidingContainer` inserts `classicFallback` behind the map's skin when the user's skin is not a legacy one
    /// (here: a built-in skin) and the map provides legacy resources (`OsuLegacySkinTransformer.IsProvidingLegacyResources`). That source
    /// choice is independent of `BeatmapSkins` and `BeatmapColours`; those only gate the container's picture, drawable, setting and
    /// colour lookups. Sample lookup through both the map's skin and the classic fallback is gated by `BeatmapHitsounds` (`crate::sounds`).
    pub classic_fallback: bool,
}

/// The map's skin for a play with the settings now (`BeatmapSkins`, `BeatmapColours`).
///
/// With a file skin the map's pictures go before it. With a built-in skin (Argon, Triangles) lazer's classic skin is inserted behind the
/// map's skin when it provides legacy resources (`OsuLegacySkinTransformer.IsProvidingLegacyResources`: a combo font or `hitcircle`), and
/// only then; with `BeatmapSkins` on the play is classic with the map's pictures over it, with it off the classic skin only answers
/// colours (see [`MapSkin::classic_colours`]). PROVEN against `reference/golden/mapskin-partial`. For the classic fallback in the
/// container's source chain, independent of those two settings, see [`for_play_all`].
// shortcut: a map whose few pictures include no `hitcircle` and no combo font (a cursor alone, say) would change single pieces of the Argon or
// Triangles look (`OsuLegacySkinTransformer` over the built-in skin); that map is not drawn at all here, upgrade with a chain that ends in the
// built-in drawables. With `BeatmapColours` off and `BeatmapSkins` on lazer's classic colours stay out too (the container gates the classic
// skin); ours answer from the classic file skin there.
pub fn for_play(skin: Option<&str>, osu: &[u8], names: &[String], read: &dyn Fn(&str) -> Option<Vec<u8>>) -> Option<MapSkin> {
    for_play_all(skin, osu, names, read).skin
}

/// [`for_play`] and the classic fallback flag, with the settings now (`BeatmapSkins`, `BeatmapColours`).
pub fn for_play_all(skin: Option<&str>, osu: &[u8], names: &[String], read: &dyn Fn(&str) -> Option<Vec<u8>>) -> MapSkinForPlay {
    for_play_all_with(skin, osu, names, read, crate::settings::beatmap_skins(), crate::settings::beatmap_colours())
}

/// [`for_play`] with the two settings given.
pub fn for_play_with(skin: Option<&str>, osu: &[u8], names: &[String], read: &dyn Fn(&str) -> Option<Vec<u8>>, skins: bool, colours: bool) -> Option<MapSkin> {
    for_play_all_with(skin, osu, names, read, skins, colours).skin
}

/// [`for_play_all`] with the two settings given.
pub fn for_play_all_with(skin: Option<&str>, osu: &[u8], names: &[String], read: &dyn Fn(&str) -> Option<Vec<u8>>, skins: bool, colours: bool) -> MapSkinForPlay {
    let Ok(picked) = super::pick(skin) else {
        return MapSkinForPlay { skin: None, classic_fallback: false };
    };
    if picked.is_none() {
        // lazer: BeatmapSkinProvidingContainer.load (`userSkinIsLegacy`, `beatmapProvidingResources`, `classicFallback`)
        // `IsProvidingLegacyResources` looks at the map's own skin, whatever `BeatmapSkins` and `BeatmapColours` say: the container
        // still holds the classic skin behind the map's own skin in its source chain. Those settings gate only what the sources may
        // answer besides samples; the classic file layer is needed for drawing only when one of them is on.
        let probe = MapSkin::read(osu, names, read, true, colours);
        let classic_fallback = probe.as_ref().is_some_and(|p| p.provides_legacy_resources());
        let skin = if !classic_fallback || super::classic_dir().is_none() || (!skins && !colours) {
            None
        } else if skins {
            probe.map(|p| MapSkin { classic: true, ..p })
        } else {
            // `BeatmapSkins` off: the container still holds the classic skin behind the map's, and `BeatmapColours` lets both answer colours
            MapSkin::read(osu, names, read, false, colours).map(|mut m| {
                m.classic_colours = true;
                m
            })
        };
        return MapSkinForPlay { skin, classic_fallback };
    }
    // A map with no skin of its own (the usual one) leaves the chain as the user's skin alone: the loaded pictures are not keyed by its md5, so
    // the next map reuses them instead of reading the user's skin again.
    MapSkinForPlay { skin: MapSkin::read(osu, names, read, skins, colours).filter(|m| !m.is_inert()), classic_fallback: false }
}

/// The user's skin chain for a play with `map`: [`super::pick`], or lazer's classic skin alone when the map's skin sits over a built-in skin.
pub fn pick_with(choice: Option<&str>, map: Option<&MapSkin>) -> Result<Option<Picked>, String> {
    if map.is_some_and(|m| m.classic) {
        return super::pick_classic_for_builtin().map(Some).ok_or_else(|| "lazer's classic skin is not available".to_string());
    }
    super::pick(choice)
}

/// The files of one map's skin, read once at the play's start.
pub struct MapSkin {
    key: String,
    osu: Vec<u8>,
    files: Vec<(String, Vec<u8>)>,
    /// `OsuSetting.BeatmapSkins` and `BeatmapColours` when it was read.
    pub skins: bool,
    pub colours: bool,
    /// The user's skin is built in and lazer's classic skin sits behind the map's pictures (see [`for_play`]).
    pub classic: bool,
    /// The user's skin is built in, `BeatmapSkins` is off and the map provides legacy resources: lazer's classic skin sits behind the map's
    /// in the container, where only its colours may answer ([`MapSkin::classic_combo_colours`]).
    pub classic_colours: bool,
}

impl MapSkin {
    /// Reads the pictures of the set some legacy lookup asks for (`names` lists its files, `read` reads one) and keeps the `.osu` as the
    /// skin's config. `None` when both settings are off.
    pub fn read(osu: &[u8], names: &[String], read: &dyn Fn(&str) -> Option<Vec<u8>>, skins: bool, colours: bool) -> Option<MapSkin> {
        if !skins && !colours {
            return None;
        }
        let mut files = Vec::new();
        if skins {
            let prefixes = prefixes_of(osu);
            for n in names.iter().filter(|n| is_picture(n) && osu_skin::is_legacy_lookup(n, &prefixes)) {
                if let Some(bytes) = read(n) {
                    files.push((n.clone(), bytes));
                }
            }
        }
        let key = content_key(osu, &files, skins, colours);
        Some(MapSkin { key, osu: osu.to_vec(), files, skins, colours, classic: false, classic_colours: false })
    }

    /// Names the skin set this map's skin is part of (the playfield and HUD cache pictures by it).
    pub fn key(&self) -> String {
        if self.classic {
            format!("{}:classic", self.key)
        } else {
            self.key.clone()
        }
    }

    /// The number of pictures the map carries for the player.
    pub fn pictures(&self) -> usize {
        self.files.len()
    }

    /// The map's skin answers nothing a lookup could ask: no pictures, no `[Colours]`, and no `[General]`/`[Fonts]` line a skin setting
    /// reads (every `key: value` line of the `.osu` is a setting of its `skin.ini`, so the keys of the format itself are set aside). With
    /// it in the chain every lookup falls through to the user's skin, as without it; lazer's `LegacyBeatmapSkin` of such a map is empty.
    pub fn is_inert(&self) -> bool {
        if !self.files.is_empty() {
            return false;
        }
        let c = SkinConfig::parse(&self.osu);
        !has_colours_or_names(&c) && skin_settings(&c).is_empty()
    }

    /// lazer: `OsuLegacySkinTransformer.IsProvidingLegacyResources` of the map's skin: `HasFont(LegacyFont.Combo)` (the picture
    /// `<ComboPrefix or score>-0`) or `hasHitCircle` (the picture `hitcircle`). PROVEN by `reference/golden/mapskin-partial` (a map with only `hitcircle.png`
    /// plays classic over Argon and Triangles).
    pub fn provides_legacy_resources(&self) -> bool {
        // lazer: LegacySkinTransformer.cs LegacySkinTransformer.IsProvidingLegacyResources, LegacySkinExtensions.cs GetFontPrefix (Combo)
        let prefix = SkinConfig::parse(&self.osu).combo_prefix().map_or_else(|| "score".to_string(), str::to_string);
        let skin = self.skin();
        [format!("{prefix}-0"), "hitcircle".to_string()].iter().any(|n| skin.texture(n).ok().flatten().is_some())
    }

    /// The combo colours of lazer's classic skin when it answers colours behind the map's skin over a built-in skin (see
    /// [`MapSkin::classic_colours`]); the map's own `[Colours]` come first and are the playfield's `map_combo_colours`.
    pub fn classic_combo_colours(&self) -> Option<Vec<osu_ui::Color4>> {
        if !self.classic_colours {
            return None;
        }
        let skin = super::load::classic_skin()?;
        let colour = |c: osu_skin::Colour| osu_ui::Color4::new(f32::from(c.r) / 255.0, f32::from(c.g) / 255.0, f32::from(c.b) / 255.0, f32::from(c.a) / 255.0);
        Some(skin.config().combo_colours()?.iter().map(|&c| colour(c)).collect())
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

    const PLAIN_A: &str = "osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\nSampleSet: Normal\n\n[Metadata]\nTitle:A\nVersion:Easy\nTags:x y\n\n[Difficulty]\nCircleSize:4\n\n[Events]\n0,0,\"bg.jpg\",0,0\nSample,1000,0,\"x.wav\",70\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0,0:0:0:0:\n";
    const PLAIN_B: &str = "osu file format v14\n\n[General]\nAudioFilename: a.mp3\nMode: 0\nSampleSet: Soft\n\n[Metadata]\nTitle:A\nVersion:Hard\n\n[Difficulty]\nCircleSize:5\n\n[HitObjects]\n100,100,2000,1,0,0:0:0:0:\n256,192,3000,1,0,0:0:0:0:\n";

    /// A map with no skin of its own (no pictures, no `[Colours]`, no skin setting) adds nothing to the chain, and two maps with the same skin
    /// are named alike, so changing the map does not read the user's skin again.
    #[test]
    fn a_map_without_a_skin_leaves_the_chain_alone_and_equal_skins_share_a_key() {
        let names: Vec<String> = ["audio.mp3", "bg.jpg", "sb/x.png"].iter().map(|s| s.to_string()).collect();
        let read = |n: &str| Some(n.as_bytes().to_vec());
        let a = MapSkin::read(PLAIN_A.as_bytes(), &names, &read, true, true).unwrap();
        let b = MapSkin::read(PLAIN_B.as_bytes(), &names, &read, true, true).unwrap();
        assert!(a.is_inert() && b.is_inert());
        assert_eq!(a.key(), b.key(), "the difficulty and the timing of the map do not change what its skin answers");
        // what a lookup could ask makes it count: a picture, a colour, a setting, a font prefix
        let pic = MapSkin::read(PLAIN_A.as_bytes(), &["hitcircle.png".to_string()], &read, true, true).unwrap();
        assert!(!pic.is_inert() && pic.key() != a.key());
        let colour = format!("{PLAIN_A}\n[Colours]\nSliderBorder: 1,2,3\n");
        let c = MapSkin::read(colour.as_bytes(), &names, &read, true, true).unwrap();
        assert!(!c.is_inert() && c.key() != a.key());
        let setting = PLAIN_A.replace("[General]\n", "[General]\nCursorRotate: 0\n");
        let s = MapSkin::read(setting.as_bytes(), &names, &read, true, true).unwrap();
        assert!(!s.is_inert() && s.key() != a.key());
        let fonts = format!("{PLAIN_A}\n[Fonts]\nHitCirclePrefix: foo\n");
        assert!(!MapSkin::read(fonts.as_bytes(), &names, &read, true, true).unwrap().is_inert());
        // the same pictures under another difficulty are one skin
        let pic_b = MapSkin::read(PLAIN_B.as_bytes(), &["hitcircle.png".to_string()], &read, true, true).unwrap();
        assert_eq!(pic.key(), pic_b.key());
    }



    #[test]
    fn only_pictures_a_lookup_asks_for_are_read_and_the_osu_gives_the_colours() {
        let names: Vec<String> = ["hitcircle.png", "SliderB3.png", "sb/bg.png", "audio.mp3", "bg.jpg", "reversearrow.png"].iter().map(|s| s.to_string()).collect();
        let read = |n: &str| Some(n.as_bytes().to_vec());
        let m = MapSkin::read(OSU.as_bytes(), &names, &read, true, true).unwrap();
        assert_eq!(m.pictures(), 3, "the storyboard art, the sound and the background are not read; an element no user skin has is");
        let skin = m.skin();
        assert!(skin.files().contains("hitcircle.png") && skin.files().contains("sliderb3.png") && skin.files().contains("reversearrow.png"));
        // [Colours] of the .osu answers as the map's skin.ini, with BeatmapSkins off too
        let colours_only = MapSkin::read(OSU.as_bytes(), &names, &read, false, true).unwrap();
        assert_eq!(colours_only.pictures(), 0);
        assert_eq!(colours_only.stack(empty_user(), None).slider_border(), osu_skin::Colour::new(9, 8, 7, 255));
        // BeatmapColours off: the colours stay out
        let skins_only = MapSkin::read(OSU.as_bytes(), &names, &read, true, false).unwrap();
        assert_eq!(skins_only.stack(empty_user(), None).slider_border(), osu_skin::Colour::WHITE);
        assert!(MapSkin::read(OSU.as_bytes(), &names, &read, false, false).is_none());
        assert_ne!(m.key(), colours_only.key(), "the pictures are cached per map and setting");
    }

    #[test]
    fn a_combo_font_makes_the_map_provide_legacy_resources() {
        let png = {
            let mut v = Vec::new();
            image::RgbaImage::new(2, 2).write_to(&mut std::io::Cursor::new(&mut v), image::ImageFormat::Png).unwrap();
            v
        };
        let read = move |_: &str| Some(png.clone());
        let with: Vec<String> = vec!["score-0.png".into()];
        assert!(MapSkin::read(OSU.as_bytes(), &with, &read, true, true).unwrap().provides_legacy_resources());
        let without: Vec<String> = vec!["hitcircleoverlay.png".into()];
        assert!(!MapSkin::read(OSU.as_bytes(), &without, &read, true, true).unwrap().provides_legacy_resources());
        // lazer: `OsuLegacySkinTransformer.IsProvidingLegacyResources` is also true with `hitcircle` alone
        let circle_only: Vec<String> = vec!["hitcircle.png".into(), "cursor.png".into()];
        assert!(MapSkin::read(OSU.as_bytes(), &circle_only, &read, true, true).unwrap().provides_legacy_resources());
        let cursor_only: Vec<String> = vec!["cursor.png".into()];
        assert!(!MapSkin::read(OSU.as_bytes(), &cursor_only, &read, true, true).unwrap().provides_legacy_resources());
        // the hit circle numbers are another font (`LegacyFont.HitCircle`)
        let numbers: Vec<String> = vec!["default-0.png".into()];
        assert!(!MapSkin::read(OSU.as_bytes(), &numbers, &read, true, true).unwrap().provides_legacy_resources());
        // ComboPrefix of the map's own [Fonts] moves the font; HitCirclePrefix does not
        let prefixed: Vec<String> = vec!["fnt-0.png".into()];
        for (key, provides) in [("ComboPrefix", true), ("HitCirclePrefix", false)] {
            let osu = format!("{OSU}\n[Fonts]\n{key}: fnt\n");
            assert_eq!(MapSkin::read(osu.as_bytes(), &prefixed, &read, true, true).unwrap().provides_legacy_resources(), provides, "{key}");
        }
    }

    /// lazer: `BeatmapSkinProvidingContainer` inserts `classicFallback` behind the map's own skin for a built-in user skin whenever
    /// the map provides legacy resources, whatever `BeatmapSkins` and `BeatmapColours` say; those settings only gate pictures,
    /// settings and colours. `BeatmapHitsounds` gates samples, which `crate::sounds` applies.
    #[test]
    fn builtin_classic_fallback_is_independent_of_skins_and_colours() {
        let png = {
            let mut v = Vec::new();
            image::RgbaImage::new(2, 2).write_to(&mut std::io::Cursor::new(&mut v), image::ImageFormat::Png).unwrap();
            v
        };
        let read = move |_: &str| Some(png.clone());
        let with_hitcircle: Vec<String> = vec!["hitcircle.png".into()];
        for (skins, colours) in [(true, true), (true, false), (false, true), (false, false)] {
            let choice = for_play_all_with(Some("argon"), OSU.as_bytes(), &with_hitcircle, &read, skins, colours);
            assert!(choice.classic_fallback, "hitcircle provides legacy resources (skins {skins}, colours {colours})");
            if !skins && !colours {
                assert!(choice.skin.is_none(), "neither pictures nor colours answer with both gates off");
            }
        }
        let without_resources: Vec<String> = vec!["cursor.png".into()];
        for (skins, colours) in [(true, true), (false, true), (false, false)] {
            let choice = for_play_all_with(Some("argon"), OSU.as_bytes(), &without_resources, &read, skins, colours);
            assert!(!choice.classic_fallback, "a cursor alone provides no legacy resources (skins {skins}, colours {colours})");
        }
    }
}
