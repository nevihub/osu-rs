//! The picture names lazer's osu!standard legacy skin pieces ask for. A beatmap's folder holds storyboard art and backgrounds too: only a
//! file one of these lookups would find is part of the map's skin.
//!
//! STRONG: the names are the string literals of lazer's `OsuLegacySkinTransformer`, the `Legacy*` osu pieces (`LegacyMainCirclePiece`,
//! `LegacySliderBall`, `LegacyCursor*`, `LegacyReverseArrow`, `Legacy*Spinner`, ...), `LegacySkin.GetTexture`/`GetDrawableComponent`
//! (judgement, particle and slider-miss pictures), `LegacyHealthDisplay`, `LegacyKeyCounter*`, `LegacyRankDisplay`, `LegacySpriteText`
//! and `LegacySkinExtensions.GetFontPrefix`.

/// Fixed lookup names (lower case, without extension). A skin may also ship numbered frames of each (`name-0`, `name0`).
pub const LEGACY_PICTURE_NAMES: &[&str] = &[
    // OsuLegacySkinTransformer, LegacyMainCirclePiece, LegacyApproachCircle
    "hitcircle",
    "hitcircleoverlay",
    "approachcircle",
    "followpoint",
    "sliderstartcircle",
    "sliderstartcircleoverlay",
    "sliderendcircle",
    "sliderendcircleoverlay",
    "sliderfollowcircle",
    "sliderb",
    "sliderb-nd",
    "sliderb-spec",
    "sliderscorepoint",
    "sliderpoint10",
    "sliderpoint30",
    "reversearrow",
    // judgements and their particles (LegacySkin.GetDrawableComponent), slider misses
    "hit0",
    "hit50",
    "hit100",
    "hit100k",
    "hit300",
    "hit300g",
    "hit300k",
    "particle50",
    "particle100",
    "particle300",
    "sliderendmiss",
    "slidertickmiss",
    "lighting",
    // spinners
    "spinner-approachcircle",
    "spinner-background",
    "spinner-bottom",
    "spinner-circle",
    "spinner-clear",
    "spinner-glow",
    "spinner-metre",
    "spinner-middle",
    "spinner-middle2",
    "spinner-rpm",
    "spinner-spin",
    "spinner-top",
    // cursor
    "cursor",
    "cursormiddle",
    "cursortrail",
    "cursor-ripple",
    "cursor-smoke",
    "star2",
    // HUD pieces of the legacy layout
    "scorebar-bg",
    "scorebar-colour",
    "scorebar-marker",
    "scorebar-ki",
    "scorebar-kidanger",
    "scorebar-kidanger2",
    "inputoverlay-background",
    "inputoverlay-key",
    "ranking-title",
    "ranking-x-small",
    "ranking-xh-small",
    "ranking-s-small",
    "ranking-sh-small",
    "ranking-a-small",
    "ranking-b-small",
    "ranking-c-small",
    "ranking-d-small",
    "button-left",
    "button-middle",
    "button-right",
];

/// The glyph suffixes of a legacy font (`LegacySpriteText`, `LegacyFont`): digits and these.
const GLYPH_SUFFIXES: &[&str] = &["comma", "dot", "percent", "x"];

/// The font prefixes a skin may use (`LegacySkinExtensions.GetFontPrefix`): `HitCirclePrefix` (default `default`), `ScorePrefix` and
/// `ComboPrefix` (default `score`).
#[derive(Clone, Debug)]
pub struct FontPrefixes(pub Vec<String>);

impl FontPrefixes {
    /// The defaults plus the prefixes `settings` names (`[Fonts]` values of a skin.ini).
    pub fn with(settings: &[Option<&str>]) -> Self {
        let mut v: Vec<String> = ["default", "score"].iter().map(|s| s.to_string()).collect();
        for p in settings.iter().flatten() {
            let p = p.trim().replace('\\', "/").to_lowercase();
            if !p.is_empty() && !v.contains(&p) {
                v.push(p);
            }
        }
        FontPrefixes(v)
    }
}

/// A picture file name reduced to what a lookup would ask for: lower case, no extension, no `@2x`.
fn lookup_stem(file: &str) -> String {
    let lower = file.replace('\\', "/").to_lowercase();
    let no_ext = lower.rsplit_once('.').map_or(lower.as_str(), |(s, _)| s);
    no_ext.strip_suffix("@2x").unwrap_or(no_ext).to_string()
}

/// Whether a lookup of lazer's osu!standard legacy pieces could find the picture `file` (`name`, `name-N` or `nameN` of a fixed name, or a
/// glyph of a font with one of `prefixes`).
pub fn is_legacy_lookup(file: &str, prefixes: &FontPrefixes) -> bool {
    let n = file.to_lowercase();
    if !(n.ends_with(".png") || n.ends_with(".jpg") || n.ends_with(".jpeg")) {
        return false;
    }
    let s = lookup_stem(file);
    if LEGACY_PICTURE_NAMES.contains(&s.as_str()) {
        return true;
    }
    let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
    if LEGACY_PICTURE_NAMES.iter().any(|name| s.strip_prefix(name).is_some_and(|rest| digits(rest) || rest.strip_prefix('-').is_some_and(digits))) {
        return true;
    }
    prefixes.0.iter().any(|p| s.strip_prefix(p.as_str()).and_then(|r| r.strip_prefix('-')).is_some_and(|g| digits(g) || GLYPH_SUFFIXES.contains(&g)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_frames_and_fonts() {
        let p = FontPrefixes::with(&[Some("Fonts/Mine")]);
        for yes in ["hitcircle.png", "HitCircleOverlay@2x.PNG", "sliderb3.png", "followpoint-12.png", "hit300g.png", "default-5.png", "score-comma.png", "Fonts/Mine-7.png", "spinner-spin.jpg"] {
            assert!(is_legacy_lookup(yes, &p), "{yes}");
        }
        for no in ["bg.jpg", "sb/storyboard.png", "hitcircle.mp3", "default-a.png", "mine-7.png", "hitcircles.png"] {
            assert!(!is_legacy_lookup(no, &p), "{no}");
        }
    }
}
