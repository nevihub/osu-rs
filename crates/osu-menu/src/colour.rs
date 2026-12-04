//! lazer's star rating colours.

use osu_render::{rgb8, Color};

// lazer: osu.Game/Graphics/OsuColour.cs OsuColour.STAR_DIFFICULTY_SPECTRUM
const SPECTRUM: [(f32, Color); 13] = [
    (0.1, rgb8(0xaa, 0xaa, 0xaa)),
    (0.1, rgb8(0x42, 0x90, 0xfb)),
    (1.25, rgb8(0x4f, 0xc0, 0xff)),
    (2.0, rgb8(0x4f, 0xff, 0xd5)),
    (2.5, rgb8(0x7c, 0xff, 0x4f)),
    (3.3, rgb8(0xf6, 0xf0, 0x5c)),
    (4.2, rgb8(0xff, 0x80, 0x68)),
    (4.9, rgb8(0xff, 0x4e, 0x6f)),
    (5.8, rgb8(0xc6, 0x45, 0xb8)),
    (6.7, rgb8(0x65, 0x63, 0xde)),
    (7.7, rgb8(0x18, 0x15, 0x8e)),
    (9.0, rgb8(0, 0, 0)),
    (10.0, rgb8(0, 0, 0)),
];

// lazer: osu.Game/Graphics/OsuColour.cs OsuColour.STAR_DIFFICULTY_TEXT_SPECTRUM
const TEXT_SPECTRUM: [(f32, Color); 5] = [
    (9.0, rgb8(0xf6, 0xf0, 0x5c)),
    (9.9, rgb8(0xff, 0x80, 0x68)),
    (10.6, rgb8(0xff, 0x4e, 0x6f)),
    (11.5, rgb8(0xc6, 0x45, 0xb8)),
    (12.4, rgb8(0x65, 0x63, 0xde)),
];

const ORANGE1: Color = rgb8(0xff, 0xd9, 0x66);

// lazer: osu.Game/Utils/ColourUtils.cs ColourUtils.SampleFromLinearGradient
fn sample(gradient: &[(f32, Color)], point: f32) -> Color {
    if point < gradient[0].0 {
        return gradient[0].1;
    }
    for w in gradient.windows(2) {
        let (a, b) = (w[0], w[1]);
        if point >= b.0 {
            continue;
        }
        let t = (point - a.0) / (b.0 - a.0);
        return std::array::from_fn(|i| a.1[i] + (b.1[i] - a.1[i]) * t);
    }
    gradient[gradient.len() - 1].1
}

fn round2(x: f64) -> f32 {
    ((x * 100.0).abs() + 0.5).floor().copysign(x) as f32 / 100.0
}

/// The colour of a star rating. lazer: OsuColour.ForStarDifficulty (STRONG: read in the source).
pub fn star_colour(stars: f64) -> Color {
    sample(&SPECTRUM, round2(stars))
}

/// The colour of the number inside a star badge. lazer: OsuColour.ForStarDifficultyText.
pub fn star_text_colour(stars: f64) -> Color {
    if stars < 6.5 {
        [0.0, 0.0, 0.0, 0.75]
    } else if stars < 9.0 {
        ORANGE1
    } else {
        sample(&TEXT_SPECTRUM, round2(stars))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ends_and_midpoints() {
        assert_eq!(star_colour(0.0), rgb8(0xaa, 0xaa, 0xaa));
        assert_eq!(star_colour(2.0), rgb8(0x4f, 0xff, 0xd5));
        assert_eq!(star_colour(12.0), rgb8(0, 0, 0));
        let t = (1.75f32 - 1.25) / 0.75;
        let mid = star_colour(1.75);
        let (a, b) = (rgb8(0x4f, 0xc0, 0xff), rgb8(0x4f, 0xff, 0xd5));
        assert!((mid[1] - (a[1] + (b[1] - a[1]) * t)).abs() < 1e-4 && (mid[2] - (a[2] + (b[2] - a[2]) * t)).abs() < 1e-4);
    }

    #[test]
    fn text_colour_ranges() {
        assert_eq!(star_text_colour(3.0), [0.0, 0.0, 0.0, 0.75]);
        assert_eq!(star_text_colour(7.0), ORANGE1);
        assert_eq!(star_text_colour(9.0), rgb8(0xf6, 0xf0, 0x5c));
    }
}
