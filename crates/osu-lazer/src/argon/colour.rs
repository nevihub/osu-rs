//! Colour helpers the hit circle uses: the framework's `Color4Extensions`, lazer's `HSPAColour`, the Argon skin's combo colours and the
//! combo colour normalisation of `DrawableHitObject.UpdateComboColour`.

use osu_ui::colour::lerp_color4;
use osu_ui::Color4;

/// framework: osu.Framework/Extensions/Color4Extensions/Color4Extensions.cs Color4Extensions.Multiply(Color4, float)
pub fn multiply(c: Color4, scalar: f32) -> Color4 {
    assert!(scalar >= 0.0, "scalar must not be negative");
    Color4::new((c.r * scalar).min(1.0), (c.g * scalar).min(1.0), (c.b * scalar).min(1.0), c.a)
}

/// framework: Color4Extensions.Darken
pub fn darken(c: Color4, amount: f32) -> Color4 {
    multiply(c, 1.0 / (1.0 + amount))
}

/// framework: Color4Extensions.Opacity(Color4, float)
pub fn opacity(c: Color4, a: f32) -> Color4 {
    Color4::new(c.r, c.g, c.b, a)
}

/// osuTK `new Color4(byte, byte, byte, byte)`
pub fn color4_bytes(r: u8, g: u8, b: u8, a: u8) -> Color4 {
    Color4::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a as f32 / 255.0)
}

/// lazer: osu.Game/Skinning/ArgonSkin.cs ArgonSkin.SetDefaultConfiguration (`Configuration.DefaultComboColours`; the combo colours
/// the circle gets, `SkinComboColourLookup` -> `getComboColour`).
pub fn argon_combo_colours() -> [Color4; 6] {
    [
        color4_bytes(241, 116, 0, 255), // orange
        color4_bytes(0, 241, 53, 255),  // green
        color4_bytes(0, 82, 241, 255),  // blue
        color4_bytes(241, 0, 0, 255),   // red
        color4_bytes(232, 235, 0, 255), // yellow
        color4_bytes(92, 0, 241, 255),  // purple
    ]
}

/// lazer: osu.Game/Skinning/SkinConfiguration.cs `DEFAULT_COMBO_COLOURS` (the Triangles skin has no colours of its own).
pub fn triangles_combo_colours() -> [Color4; 4] {
    [color4_bytes(255, 192, 0, 255), color4_bytes(0, 202, 0, 255), color4_bytes(18, 124, 255, 255), color4_bytes(242, 24, 57, 255)]
}

const P_R: f32 = 0.299;
const P_G: f32 = 0.587;
const P_B: f32 = 0.114;

/// lazer: osu.Game/Graphics/HSPAColour.cs HSPAColour
#[derive(Clone, Copy, Debug)]
pub struct Hspa {
    pub h: f32,
    pub s: f32,
    pub p: f32,
    pub a: f32,
}

impl Hspa {
    /// lazer: HSPAColour(Color4)
    pub fn from_color4(c: Color4) -> Hspa {
        let mut h = 0.0f32;
        let mut s = 0.0f32;
        let p = (c.r * c.r * P_R + c.g * c.g * P_G + c.b * c.b * P_B).sqrt();
        let a = c.a;
        if c.r == c.g && c.r == c.b {
            return Hspa { h, s, p, a };
        }
        if c.r >= c.g && c.r >= c.b {
            if c.b >= c.g {
                h = 1.0 - 1.0 / 6.0 * (c.b - c.g) / (c.r - c.g); // 6f / 6
                s = 1.0 - c.g / c.r;
            } else {
                h = 0.0 / 6.0 + 1.0 / 6.0 * (c.g - c.b) / (c.r - c.b);
                s = 1.0 - c.b / c.r;
            }
        } else if c.g >= c.r && c.g >= c.b {
            if c.r >= c.b {
                h = 2.0 / 6.0 - 1.0 / 6.0 * (c.r - c.b) / (c.g - c.b);
                s = 1.0 - c.b / c.g;
            } else {
                h = 2.0 / 6.0 + 1.0 / 6.0 * (c.b - c.r) / (c.g - c.r);
                s = 1.0 - c.r / c.g;
            }
        } else if c.g >= c.r {
            h = 4.0 / 6.0 - 1.0 / 6.0 * (c.g - c.r) / (c.b - c.r);
            s = 1.0 - c.r / c.b;
        } else {
            h = 4.0 / 6.0 + 1.0 / 6.0 * (c.r - c.g) / (c.b - c.g);
            s = 1.0 - c.g / c.b;
        }
        Hspa { h, s, p, a }
    }

    /// lazer: HSPAColour.ToColor4
    pub fn to_color4(self) -> Color4 {
        let min_over_max = 1.0 - self.s;
        let mut result = Color4::new(0.0, 0.0, 0.0, self.a);
        let mut h = self.h;
        let p = self.p;
        if min_over_max > 0.0 {
            if h < 1.0 / 6.0 {
                h = 6.0 * (h - 0.0 / 6.0);
                let part = 1.0 + h * (1.0 / min_over_max - 1.0);
                result.b = p / (P_R / min_over_max / min_over_max + P_G * part * part + P_B).sqrt();
                result.r = result.b / min_over_max;
                result.g = result.b + h * (result.r - result.b);
            } else if h < 2.0 / 6.0 {
                h = 6.0 * (-h + 2.0 / 6.0);
                let part = 1.0 + h * (1.0 / min_over_max - 1.0);
                result.b = p / (P_G / min_over_max / min_over_max + P_R * part * part + P_B).sqrt();
                result.g = result.b / min_over_max;
                result.r = result.b + h * (result.g - result.b);
            } else if h < 3.0 / 6.0 {
                h = 6.0 * (h - 2.0 / 6.0);
                let part = 1.0 + h * (1.0 / min_over_max - 1.0);
                result.r = p / (P_G / min_over_max / min_over_max + P_B * part * part + P_R).sqrt();
                result.g = result.r / min_over_max;
                result.b = result.r + h * (result.g - result.r);
            } else if h < 4.0 / 6.0 {
                h = 6.0 * (-h + 4.0 / 6.0);
                let part = 1.0 + h * (1.0 / min_over_max - 1.0);
                result.r = p / (P_B / min_over_max / min_over_max + P_G * part * part + P_R).sqrt();
                result.b = result.r / min_over_max;
                result.g = result.r + h * (result.b - result.r);
            } else if h < 5.0 / 6.0 {
                h = 6.0 * (h - 4.0 / 6.0);
                let part = 1.0 + h * (1.0 / min_over_max - 1.0);
                result.g = p / (P_B / min_over_max / min_over_max + P_R * part * part + P_G).sqrt();
                result.b = result.g / min_over_max;
                result.r = result.g + h * (result.b - result.g);
            } else {
                h = 6.0 * (-h + 1.0); // 6f / 6
                let part = 1.0 + h * (1.0 / min_over_max - 1.0);
                result.g = p / (P_R / min_over_max / min_over_max + P_B * part * part + P_G).sqrt();
                result.r = result.g / min_over_max;
                result.b = result.g + h * (result.r - result.g);
            }
        } else if h < 1.0 / 6.0 {
            h = 6.0 * (h - 0.0 / 6.0);
            result.r = (p * p / (P_R + P_G * h * h)).sqrt();
            result.g = result.r * h;
            result.b = 0.0;
        } else if h < 2.0 / 6.0 {
            h = 6.0 * (-h + 2.0 / 6.0);
            result.g = (p * p / (P_G + P_R * h * h)).sqrt();
            result.r = result.g * h;
            result.b = 0.0;
        } else if h < 3.0 / 6.0 {
            h = 6.0 * (h - 2.0 / 6.0);
            result.g = (p * p / (P_G + P_B * h * h)).sqrt();
            result.b = result.g * h;
            result.r = 0.0;
        } else if h < 4.0 / 6.0 {
            h = 6.0 * (-h + 4.0 / 6.0);
            result.b = (p * p / (P_B + P_G * h * h)).sqrt();
            result.g = result.b * h;
            result.r = 0.0;
        } else if h < 5.0 / 6.0 {
            h = 6.0 * (h - 4.0 / 6.0);
            result.b = (p * p / (P_B + P_R * h * h)).sqrt();
            result.r = result.b * h;
            result.g = 0.0;
        } else {
            h = 6.0 * (-h + 1.0); // 6f / 6
            result.r = (p * p / (P_R + P_B * h * h)).sqrt();
            result.b = result.r * h;
            result.g = 0.0;
        }
        result
    }
}

/// lazer: osu.Game/Rulesets/Objects/Drawables/DrawableHitObject.cs DrawableHitObject.UpdateComboColour: the combo colour of the skin,
/// moved towards the same colour at perceived brightness 0.6 by `normalisation` (`ComboColourNormalisationAmount`, 0.2 by default).
pub fn accent_colour(skin_colours: &[Color4], combo_index: i32, normalisation: f32) -> Color4 {
    // IHasComboInformation.GetComboColour -> SkinComboColourLookup -> ArgonSkin.getComboColour (`colourIndex % Count`)
    let mut colour = skin_colours[(combo_index as usize) % skin_colours.len()];
    if normalisation != 0.0 {
        let mut hspa = Hspa::from_color4(colour);
        hspa.p = 0.6;
        // Interpolation.ValueAt(Math.Abs(value), colour, hspa.ToColor4(), 0, 1)
        colour = lerp_color4(normalisation.abs() as f64, colour, hspa.to_color4(), 0.0, 1.0, |x| x);
    }
    colour
}
