//! Small maths helpers with lazer's exact arithmetic.
//!
//! lazer: osu.Game/Rulesets/Difficulty/Utils/DiffUtils.cs, osu.Framework/Utils/Interpolation.cs (Lerp)

use std::f64::consts::PI;

/// C# `Math.Min(double, double)`: a NaN in either argument gives NaN (Rust's `f64::min` would skip it).
#[inline]
pub fn mmin(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if a < b { a } else { b }
}

/// C# `Math.Max(double, double)`, NaN-propagating.
#[inline]
pub fn mmax(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if a > b { a } else { b }
}

/// lazer: `double.DegreesToRadians`.
#[inline]
pub fn deg_to_rad(degrees: f64) -> f64 {
    (degrees * PI) / 180.0
}

/// lazer: `DiffUtils.Pow(double, double)` (`Math.Pow`).
#[inline]
pub fn pow(x: f64, exponent: f64) -> f64 {
    x.powf(exponent)
}

/// lazer: `DiffUtils.Pow(double, int)`, the overload C# picks for an `int` exponent: repeated multiplication up to 5.
#[inline]
pub fn powi(x: f64, exponent: i32) -> f64 {
    match exponent {
        0 => 1.0,
        1 => x,
        2 => x * x,
        3 => x * x * x,
        4 => x * x * x * x,
        5 => x * x * x * x * x,
        _ => x.powf(exponent as f64),
    }
}

/// lazer: `DiffUtils.MillisecondsToBPM(ms, delimiter)`.
#[inline]
pub fn milliseconds_to_bpm(ms: f64, delimiter: i32) -> f64 {
    60000.0 / (ms * delimiter as f64)
}

/// lazer: `DiffUtils.BPMToMilliseconds(bpm, delimiter)`.
#[inline]
pub fn bpm_to_milliseconds(bpm: f64, delimiter: i32) -> f64 {
    60000.0 / delimiter as f64 / bpm
}

/// lazer: `DiffUtils.Logistic(x, midpointOffset, multiplier, maxValue)`.
#[inline]
pub fn logistic(x: f64, midpoint_offset: f64, multiplier: f64, max_value: f64) -> f64 {
    max_value / (1.0 + (multiplier * (midpoint_offset - x)).exp())
}

/// lazer: `DiffUtils.Logistic(exponent, maxValue = 1)`.
#[inline]
pub fn logistic_exp(exponent: f64) -> f64 {
    1.0 / (1.0 + exponent.exp())
}

/// lazer: `DiffUtils.Norm(p, values)`.
pub fn norm(p: f64, values: &[f64]) -> f64 {
    let mut sum = 0.0;
    for &x in values {
        sum += pow(x, p);
    }
    pow(sum, 1.0 / p)
}

/// lazer: `DiffUtils.Smoothstep`.
#[inline]
pub fn smoothstep(x: f64, start: f64, end: f64) -> f64 {
    let x = ((x - start) / (end - start)).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// lazer: `DiffUtils.Smootherstep`.
#[inline]
pub fn smootherstep(x: f64, start: f64, end: f64) -> f64 {
    let x = ((x - start) / (end - start)).clamp(0.0, 1.0);
    x * x * x * (x * (6.0 * x - 15.0) + 10.0)
}

/// lazer: `DiffUtils.SmoothstepBellCurve(x)` (the one-argument overload).
#[inline]
pub fn smoothstep_bell_curve(x: f64) -> f64 {
    let x = 0.5 - (x - 0.5).abs();
    let x = (x * 2.0).clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// lazer: `DiffUtils.ReverseLerp`.
#[inline]
pub fn reverse_lerp(x: f64, start: f64, end: f64) -> f64 {
    ((x - start) / (end - start)).clamp(0.0, 1.0)
}

/// lazer: `Interpolation.Lerp(double, double, double)`.
#[inline]
pub fn lerp(start: f64, final_: f64, amount: f64) -> f64 {
    start + (final_ - start) * amount
}

/// .NET `double.Lerp(a, b, t)`: `a * (1 - t) + b * t` (not the same rounding as [`lerp`]).
#[inline]
pub fn lerp_net(a: f64, b: f64, t: f64) -> f64 {
    (a * (1.0 - t)) + (b * t)
}

/// lazer: DiffUtils.SQRT2
pub const SQRT2: f64 = std::f64::consts::SQRT_2;

/// lazer: DiffUtils.Erf (Abramowitz and Stegun 7.1.26).
pub fn erf(x: f64) -> f64 {
    if x == 0.0 {
        return 0.0;
    }
    if x.is_nan() {
        return f64::NAN;
    }
    if x.is_infinite() {
        return x.signum();
    }
    let t = 1.0 / (1.0 + 0.327_591_1 * x.abs());
    let tau = t * (0.254_829_592 + t * (-0.284_496_736 + t * (1.421_413_741 + t * (-1.453_152_027 + t * 1.061_405_429))));
    let e = 1.0 - tau * (-x * x).exp();
    if x >= 0.0 {
        e
    } else {
        -e
    }
}

/// lazer: DiffUtils.ErfInv
pub fn erf_inv(x: f64) -> f64 {
    if x <= -1.0 {
        return f64::NEG_INFINITY;
    }
    if x >= 1.0 {
        return f64::INFINITY;
    }
    if x == 0.0 {
        return 0.0;
    }
    const A: f64 = 0.147;
    let sgn = x.signum();
    let x = x.abs();
    let ln = (1.0 - x * x).ln();
    let t1 = 2.0 / (std::f64::consts::PI * A) + ln / 2.0;
    let t2 = ln / A;
    let base = (t1 * t1 - t2).sqrt() - t1;
    let c = if x >= 0.85 { pow((x - 0.85) / 0.293, 8.0) } else { 0.0 };
    sgn * (base.sqrt() + c)
}
