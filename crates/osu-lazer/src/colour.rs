//! `OsuColour` and the `Color4Extensions` it is used with.
//!
//! lazer: osu.Game/Graphics/OsuColour.cs OsuColour (the colours the ported screens use)
//! framework: osu.Framework/Extensions/Color4Extensions/Color4Extensions.cs (FromHex, Opacity, Darken, Multiply)

use osu_ui::Color4;

/// `new Color4(r, g, b, a)` from bytes: each is `byte / 255f`.
pub fn color4_bytes(r: u8, g: u8, b: u8, a: u8) -> Color4 {
    Color4::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, a as f32 / 255.0)
}

/// framework: Color4Extensions.FromHex (3, 4, 6 or 8 hex digits, optional `#`)
pub fn from_hex(hex: &str) -> Color4 {
    let h = hex.strip_prefix('#').unwrap_or(hex);
    let digit = |i: usize| u8::from_str_radix(&h[i..i + 1], 16).expect("hex digit");
    let pair = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).expect("hex pair");
    match h.len() {
        3 => color4_bytes(digit(0) * 17, digit(1) * 17, digit(2) * 17, 255),
        4 => color4_bytes(digit(0) * 17, digit(1) * 17, digit(2) * 17, digit(3) * 17),
        6 => color4_bytes(pair(0), pair(2), pair(4), 255),
        8 => color4_bytes(pair(0), pair(2), pair(4), pair(6)),
        _ => panic!("Invalid hex string length!"),
    }
}

/// framework: Color4Extensions.Opacity(float)
pub fn opacity(c: Color4, a: f32) -> Color4 {
    Color4::new(c.r, c.g, c.b, a)
}

/// framework: Color4Extensions.Multiply
pub fn multiply(c: Color4, scalar: f32) -> Color4 {
    assert!(scalar >= 0.0, "Must be non-negative.");
    Color4::new((c.r * scalar).min(1.0), (c.g * scalar).min(1.0), (c.b * scalar).min(1.0), c.a)
}

/// framework: Color4Extensions.Darken
pub fn darken(c: Color4, amount: f32) -> Color4 {
    multiply(c, 1.0 / (1.0 + amount))
}

/// lazer: OsuColour (only what the ported components read)
pub struct OsuColour {
    pub yellow: Color4,
    pub yellow_dark: Color4,
    pub green: Color4,
    pub pink: Color4,
    pub blue: Color4,
    /// lazer: OsuColour.GreySeaFoam
    pub grey_sea_foam: Color4,
    /// lazer: OsuColour.GreySeaFoamDark
    pub grey_sea_foam_dark: Color4,
    /// lazer: OsuColour.GreySeaFoamDarker
    pub grey_sea_foam_darker: Color4,
    /// lazer: OsuColour.Red
    pub red: Color4,
}

impl OsuColour {
    pub fn new() -> OsuColour {
        OsuColour {
            yellow: from_hex("ffcc22"),
            yellow_dark: from_hex("eeaa00"),
            green: from_hex("88b300"),
            pink: from_hex("ff66aa"),
            blue: from_hex("66ccff"),
            grey_sea_foam: from_hex("33413c"),
            grey_sea_foam_dark: from_hex("2c3532"),
            grey_sea_foam_darker: from_hex("1e2422"),
            red: from_hex("ed1121"),
        }
    }
}

impl Default for OsuColour {
    fn default() -> Self {
        OsuColour::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn green_matches_the_golden() {
        // pause-events: the Continue button's colour is [0.5333333611488342, 0.7019608020782471, 0, 1]
        let g = OsuColour::new().green;
        assert_eq!(g.r as f64, 0.5333333611488342);
        assert_eq!(g.g as f64, 0.7019608020782471);
        assert_eq!(g.b, 0.0);
    }
}
