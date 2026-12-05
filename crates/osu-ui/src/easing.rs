//! Every member of osu-framework's `Easing` enum.
//!
//! framework: osu.Framework/Graphics/Easing.cs Easing, osu.Framework/Graphics/Transforms/DefaultEasingFunction.cs DefaultEasingFunction.ApplyEasing
//! The C# expressions with `--time` / `time -= x` change `time` in the middle of an expression; every such
//! expression is written here with the same evaluation order.

use std::f64::consts::PI;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Easing {
    #[default]
    None,
    Out,
    In,
    InQuad,
    OutQuad,
    InOutQuad,
    InCubic,
    OutCubic,
    InOutCubic,
    InQuart,
    OutQuart,
    InOutQuart,
    InQuint,
    OutQuint,
    InOutQuint,
    InSine,
    OutSine,
    InOutSine,
    InExpo,
    OutExpo,
    InOutExpo,
    InCirc,
    OutCirc,
    InOutCirc,
    InElastic,
    OutElastic,
    OutElasticHalf,
    OutElasticQuarter,
    InOutElastic,
    InBack,
    OutBack,
    InOutBack,
    InBounce,
    OutBounce,
    InOutBounce,
    OutPow10,
}

/// All members, in the enum's order.
pub const ALL_EASINGS: [Easing; 36] = [
    Easing::None,
    Easing::Out,
    Easing::In,
    Easing::InQuad,
    Easing::OutQuad,
    Easing::InOutQuad,
    Easing::InCubic,
    Easing::OutCubic,
    Easing::InOutCubic,
    Easing::InQuart,
    Easing::OutQuart,
    Easing::InOutQuart,
    Easing::InQuint,
    Easing::OutQuint,
    Easing::InOutQuint,
    Easing::InSine,
    Easing::OutSine,
    Easing::InOutSine,
    Easing::InExpo,
    Easing::OutExpo,
    Easing::InOutExpo,
    Easing::InCirc,
    Easing::OutCirc,
    Easing::InOutCirc,
    Easing::InElastic,
    Easing::OutElastic,
    Easing::OutElasticHalf,
    Easing::OutElasticQuarter,
    Easing::InOutElastic,
    Easing::InBack,
    Easing::OutBack,
    Easing::InOutBack,
    Easing::InBounce,
    Easing::OutBounce,
    Easing::InOutBounce,
    Easing::OutPow10,
];

impl Easing {
    /// The C# name (`Easing.OutQuint.ToString()`).
    pub fn name(self) -> String {
        format!("{self:?}")
    }

    pub fn parse(s: &str) -> Easing {
        ALL_EASINGS.iter().copied().find(|e| format!("{e:?}") == s).unwrap_or_else(|| panic!("unknown Easing {s:?}"))
    }

    /// framework: DefaultEasingFunction.ApplyEasing
    pub fn apply(self, time: f64) -> f64 {
        let elastic_const = 2.0 * PI / 0.3;
        let elastic_const2 = 0.3 / 4.0;
        let back_const = 1.70158f64;
        let back_const2 = back_const * 1.525;
        let bounce_const = 1.0 / 2.75;
        let expo_offset = 2.0f64.powf(-10.0);
        let elastic_offset_full = 2.0f64.powf(-11.0);
        let elastic_offset_half = 2.0f64.powf(-10.0) * ((0.5 - elastic_const2) * elastic_const).sin();
        let elastic_offset_quarter = 2.0f64.powf(-10.0) * ((0.25 - elastic_const2) * elastic_const).sin();
        let in_out_elastic_offset = 2.0f64.powf(-10.0) * ((1.0 - elastic_const2 * 1.5) * elastic_const / 1.5).sin();

        let mut time = time;
        match self {
            Easing::None => time,
            Easing::In | Easing::InQuad => time * time,
            Easing::Out | Easing::OutQuad => time * (2.0 - time),
            Easing::InOutQuad => {
                if time < 0.5 {
                    return time * time * 2.0;
                }
                time -= 1.0;
                time * time * -2.0 + 1.0
            }
            Easing::InCubic => time * time * time,
            Easing::OutCubic => {
                time -= 1.0;
                time * time * time + 1.0
            }
            Easing::InOutCubic => {
                if time < 0.5 {
                    return time * time * time * 4.0;
                }
                time -= 1.0;
                time * time * time * 4.0 + 1.0
            }
            Easing::InQuart => time * time * time * time,
            Easing::OutQuart => {
                time -= 1.0;
                1.0 - time * time * time * time
            }
            Easing::InOutQuart => {
                if time < 0.5 {
                    return time * time * time * time * 8.0;
                }
                time -= 1.0;
                time * time * time * time * -8.0 + 1.0
            }
            Easing::InQuint => time * time * time * time * time,
            Easing::OutQuint => {
                time -= 1.0;
                time * time * time * time * time + 1.0
            }
            Easing::InOutQuint => {
                if time < 0.5 {
                    return time * time * time * time * time * 16.0;
                }
                time -= 1.0;
                time * time * time * time * time * 16.0 + 1.0
            }
            Easing::InSine => 1.0 - (time * PI * 0.5).cos(),
            Easing::OutSine => (time * PI * 0.5).sin(),
            Easing::InOutSine => 0.5 - 0.5 * (PI * time).cos(),
            Easing::InExpo => 2.0f64.powf(10.0 * (time - 1.0)) + expo_offset * (time - 1.0),
            Easing::OutExpo => -(2.0f64.powf(-10.0 * time)) + 1.0 + expo_offset * time,
            Easing::InOutExpo => {
                if time < 0.5 {
                    return 0.5 * (2.0f64.powf(20.0 * time - 10.0) + expo_offset * (2.0 * time - 1.0));
                }
                1.0 - 0.5 * (2.0f64.powf(-20.0 * time + 10.0) + expo_offset * (-2.0 * time + 1.0))
            }
            Easing::InCirc => 1.0 - (1.0 - time * time).sqrt(),
            Easing::OutCirc => {
                time -= 1.0;
                (1.0 - time * time).sqrt()
            }
            Easing::InOutCirc => {
                time *= 2.0;
                if time < 1.0 {
                    return 0.5 - 0.5 * (1.0 - time * time).sqrt();
                }
                time -= 2.0;
                0.5 * (1.0 - time * time).sqrt() + 0.5
            }
            Easing::InElastic => -(2.0f64.powf(-10.0 + 10.0 * time)) * ((1.0 - elastic_const2 - time) * elastic_const).sin() + elastic_offset_full * (1.0 - time),
            Easing::OutElastic => 2.0f64.powf(-10.0 * time) * ((time - elastic_const2) * elastic_const).sin() + 1.0 - elastic_offset_full * time,
            Easing::OutElasticHalf => 2.0f64.powf(-10.0 * time) * ((0.5 * time - elastic_const2) * elastic_const).sin() + 1.0 - elastic_offset_half * time,
            Easing::OutElasticQuarter => 2.0f64.powf(-10.0 * time) * ((0.25 * time - elastic_const2) * elastic_const).sin() + 1.0 - elastic_offset_quarter * time,
            Easing::InOutElastic => {
                time *= 2.0;
                if time < 1.0 {
                    return -0.5 * (2.0f64.powf(-10.0 + 10.0 * time) * ((1.0 - elastic_const2 * 1.5 - time) * elastic_const / 1.5).sin() - in_out_elastic_offset * (1.0 - time));
                }
                time -= 1.0;
                0.5 * (2.0f64.powf(-10.0 * time) * ((time - elastic_const2 * 1.5) * elastic_const / 1.5).sin() - in_out_elastic_offset * time) + 1.0
            }
            Easing::InBack => time * time * ((back_const + 1.0) * time - back_const),
            Easing::OutBack => {
                time -= 1.0;
                time * time * ((back_const + 1.0) * time + back_const) + 1.0
            }
            Easing::InOutBack => {
                time *= 2.0;
                if time < 1.0 {
                    return 0.5 * time * time * ((back_const2 + 1.0) * time - back_const2);
                }
                time -= 2.0;
                0.5 * (time * time * ((back_const2 + 1.0) * time + back_const2) + 2.0)
            }
            Easing::InBounce => {
                time = 1.0 - time;
                if time < bounce_const {
                    return 1.0 - 7.5625 * time * time;
                }
                if time < 2.0 * bounce_const {
                    time -= 1.5 * bounce_const;
                    return 1.0 - (7.5625 * time * time + 0.75);
                }
                if time < 2.5 * bounce_const {
                    time -= 2.25 * bounce_const;
                    return 1.0 - (7.5625 * time * time + 0.9375);
                }
                time -= 2.625 * bounce_const;
                1.0 - (7.5625 * time * time + 0.984375)
            }
            Easing::OutBounce => {
                if time < bounce_const {
                    return 7.5625 * time * time;
                }
                if time < 2.0 * bounce_const {
                    time -= 1.5 * bounce_const;
                    return 7.5625 * time * time + 0.75;
                }
                if time < 2.5 * bounce_const {
                    time -= 2.25 * bounce_const;
                    return 7.5625 * time * time + 0.9375;
                }
                time -= 2.625 * bounce_const;
                7.5625 * time * time + 0.984375
            }
            Easing::InOutBounce => {
                if time < 0.5 {
                    return 0.5 - 0.5 * Easing::OutBounce.apply(1.0 - time * 2.0);
                }
                Easing::OutBounce.apply((time - 0.5) * 2.0) * 0.5 + 0.5
            }
            Easing::OutPow10 => {
                time -= 1.0;
                time * time.powf(10.0) + 1.0
            }
        }
    }
}
