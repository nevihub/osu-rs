//! The colours song select reads: `OverlayColourProvider` (hue of `OverlayColourScheme.Blue`), the star difficulty spectrum of `OsuColour`,
//! and small colour helpers shared by the panels and wedges.
//!
//! lazer: osu.Game/Overlays/OverlayColourProvider.cs OverlayColourProvider, osu.Game/Graphics/OsuColour.cs OsuColour.ForStarDifficulty,
//! osu.Game/Utils/ColourUtils.cs ColourUtils.SampleFromLinearGradient, osu-framework Graphics/Colour4.cs Colour4.FromHSL

use crate::colour::from_hex;
use osu_ui::colour::lerp_color4;
use osu_ui::Color4;

/// framework: Colour4.FromHSL (float arithmetic as written there)
pub fn from_hsl(hue: f32, saturation: f32, lightness: f32, alpha: f32) -> Color4 {
    let c = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let h = hue * 6.0;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b);
    if (0.0..1.0).contains(&h) {
        (r, g, b) = (c, x, 0.0);
    } else if (1.0..2.0).contains(&h) {
        (r, g, b) = (x, c, 0.0);
    } else if (2.0..3.0).contains(&h) {
        (r, g, b) = (0.0, c, x);
    } else if (3.0..4.0).contains(&h) {
        (r, g, b) = (0.0, x, c);
    } else if (4.0..5.0).contains(&h) {
        (r, g, b) = (x, 0.0, c);
    } else if (5.0..=6.0).contains(&h) {
        (r, g, b) = (c, 0.0, x);
    } else {
        (r, g, b) = (0.0, 0.0, 0.0);
    }
    let m = lightness - c * 0.5;
    Color4::new(r + m, g + m, b + m, alpha)
}

/// lazer: `OverlayColourProvider` (song select owns one with `OverlayColourScheme.Blue`, hue 200)
#[derive(Clone, Copy, Debug)]
pub struct OverlayColourProvider {
    pub hue: i32,
}

impl OverlayColourProvider {
    pub const BLUE: OverlayColourProvider = OverlayColourProvider { hue: 200 };
    /// `OverlayColourScheme.Aquamarine` (hue 160)
    pub const AQUAMARINE: OverlayColourProvider = OverlayColourProvider { hue: 160 };
    /// `OverlayColourScheme.Purple` (hue 255), the notification overlay's
    pub const PURPLE: OverlayColourProvider = OverlayColourProvider { hue: 255 };

    fn get(&self, saturation: f32, lightness: f32) -> Color4 {
        from_hsl(self.hue as f32 / 360.0, saturation, lightness, 1.0)
    }
    pub fn highlight1(&self) -> Color4 {
        self.get(1.0, 0.7)
    }
    pub fn highlight2(&self) -> Color4 {
        self.get(0.5, 0.45)
    }
    pub fn content1(&self) -> Color4 {
        self.get(0.4, 1.0)
    }
    pub fn content2(&self) -> Color4 {
        self.get(0.4, 0.9)
    }
    pub fn colour3(&self) -> Color4 {
        self.get(0.6, 0.5)
    }
    pub fn light1(&self) -> Color4 {
        self.get(0.4, 0.8)
    }
    pub fn light2(&self) -> Color4 {
        self.get(0.4, 0.75)
    }
    pub fn light3(&self) -> Color4 {
        self.get(0.4, 0.7)
    }
    pub fn light4(&self) -> Color4 {
        self.get(0.4, 0.5)
    }
    pub fn dark1(&self) -> Color4 {
        self.get(0.2, 0.35)
    }
    pub fn dark2(&self) -> Color4 {
        self.get(0.2, 0.3)
    }
    pub fn dark3(&self) -> Color4 {
        self.get(0.2, 0.25)
    }
    pub fn dark4(&self) -> Color4 {
        self.get(0.2, 0.2)
    }
    pub fn dark5(&self) -> Color4 {
        self.get(0.2, 0.15)
    }
    pub fn dark6(&self) -> Color4 {
        self.get(0.2, 0.1)
    }
    pub fn foreground1(&self) -> Color4 {
        self.get(0.1, 0.6)
    }
    pub fn background1(&self) -> Color4 {
        self.get(0.1, 0.4)
    }
    pub fn background2(&self) -> Color4 {
        self.get(0.1, 0.3)
    }
    pub fn background3(&self) -> Color4 {
        self.get(0.1, 0.25)
    }
    pub fn background4(&self) -> Color4 {
        self.get(0.1, 0.2)
    }
    pub fn background5(&self) -> Color4 {
        self.get(0.1, 0.15)
    }
    pub fn background6(&self) -> Color4 {
        self.get(0.1, 0.1)
    }
}

/// lazer: OsuColour.STAR_DIFFICULTY_DEFINED_COLOUR_CUTOFF
pub const STAR_DIFFICULTY_DEFINED_COLOUR_CUTOFF: f32 = 6.5;
/// lazer: OsuColour.STAR_DIFFICULTY_TEXT_GRADIENT_CUTOFF
pub const STAR_DIFFICULTY_TEXT_GRADIENT_CUTOFF: f32 = 9.0;

fn star_spectrum() -> [(f32, Color4); 13] {
    [
        (0.1, from_hex("aaaaaa")),
        (0.1, from_hex("4290fb")),
        (1.25, from_hex("4fc0ff")),
        (2.0, from_hex("4fffd5")),
        (2.5, from_hex("7cff4f")),
        (3.3, from_hex("f6f05c")),
        (4.2, from_hex("ff8068")),
        (4.9, from_hex("ff4e6f")),
        (5.8, from_hex("c645b8")),
        (6.7, from_hex("6563de")),
        (7.7, from_hex("18158e")),
        (9.0, Color4::BLACK),
        (10.0, Color4::BLACK),
    ]
}

fn star_text_spectrum() -> [(f32, Color4); 5] {
    [(9.0, from_hex("f6f05c")), (9.9, from_hex("ff8068")), (10.6, from_hex("ff4e6f")), (11.5, from_hex("c645b8")), (12.4, from_hex("6563de"))]
}

/// lazer: ColourUtils.SampleFromLinearGradient (with `Interpolation.ValueAt(float, Color4, ...)`)
pub fn sample_from_linear_gradient(gradient: &[(f32, Color4)], point: f32) -> Color4 {
    if point < gradient[0].0 {
        return gradient[0].1;
    }
    for w in gradient.windows(2) {
        let (start, end) = (w[0], w[1]);
        if point >= end.0 {
            continue;
        }
        return lerp_color4(point as f64, start.1, end.1, start.0 as f64, end.0 as f64, |x| x);
    }
    gradient[gradient.len() - 1].1
}

/// `Math.Round(value, 2, MidpointRounding.AwayFromZero)` as a float
fn round2(v: f64) -> f32 {
    // shortcut: .NET rounds the double's exact binary value; `(v * 100).round() / 100` agrees except where the product rounds up to .5
    ((v * 100.0).round() / 100.0) as f32
}

/// lazer: OsuColour.ForStarDifficulty
pub fn for_star_difficulty(star: f64) -> Color4 {
    sample_from_linear_gradient(&star_spectrum(), round2(star))
}

/// lazer: OsuColour.ForStarDifficultyText
pub fn for_star_difficulty_text(star: f64) -> Color4 {
    if star < STAR_DIFFICULTY_DEFINED_COLOUR_CUTOFF as f64 {
        return Color4::new(0.0, 0.0, 0.0, 0.75);
    }
    if star < STAR_DIFFICULTY_TEXT_GRADIENT_CUTOFF as f64 {
        return from_hex("ffd966");
    }
    sample_from_linear_gradient(&star_text_spectrum(), round2(star))
}

/// lazer: `OsuColour.Blue`
pub fn osu_blue() -> Color4 {
    from_hex("66ccff")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_matches_the_golden() {
        // ss-1920x1080: the panel's Background3 / Background4 gradient
        let p = OverlayColourProvider::BLUE;
        let b3 = p.background3();
        assert!((b3.r - 0.225).abs() < 1e-6 && (b3.g - 0.258_333_33).abs() < 1e-6 && (b3.b - 0.275).abs() < 1e-6, "{b3:?}");
        let b4 = p.background4();
        assert!((b4.g - 0.206_666_66).abs() < 1e-6, "{b4:?}");
    }

    #[test]
    fn star_colour_of_3_40_matches_the_golden() {
        // the panel's background box: [0.968_711_9, 0.905_596_8, 0.366_380_63]
        let c = for_star_difficulty(3.4);
        assert!((c.r - 0.968_711_9).abs() < 1e-6 && (c.g - 0.905_596_8).abs() < 1e-6 && (c.b - 0.366_380_63).abs() < 1e-6, "{c:?}");
    }
}
