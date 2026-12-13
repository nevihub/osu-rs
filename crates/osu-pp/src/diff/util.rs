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

/// `1 / ln(2)`.
const INV_LN2: f64 = std::f64::consts::LOG2_E;
/// `ln(2)` split in two: `LN2_HI` has the low 32 mantissa bits zeroed (so `k * LN2_HI` is exact for the small
/// `k` used here) and `LN2_HI + LN2_LO` is `ln(2)` to well under one ulp.
const LN2_HI: f64 = 0.6931467056274414;
const LN2_LO: f64 = 4.7493250390316726e-07;
/// `2^52 + 2^51`: adding it to a value in `[-40 * INV_LN2, 40 * INV_LN2]` rounds that value to the nearest
/// integer (the spacing at this magnitude is 1), with no libm `round` call.
const EXP_MAGIC: f64 = 6755399441055744.0;

/// A fast `exp` for `|x| <= 40` (callers clamp to that range): range reduction `k = round(x / ln2)`,
/// `r = x - k * ln2` in `[-ln2/2, ln2/2]`, a degree-13 Horner/Taylor polynomial for `exp(r)` (the next term is
/// below `5e-18`), scaled by `2^k` built from its exponent bits. The operations are branch-free plain
/// mul/add/cast/bitcast (the packed form of this is `exp256_avx` in `skills.rs`). Measured against libm `exp`
/// it is within 1 ulp on `[-40, 40]`; a NaN input gives a NaN (the cast to `i32` saturates to 0, `r` stays NaN).
#[inline]
pub fn fast_exp(x: f64) -> f64 {
    let y = x * INV_LN2;
    let z = y + EXP_MAGIC;
    let kf = z - EXP_MAGIC;
    let k = kf as i32;
    let r = x - kf * LN2_HI - kf * LN2_LO;
    let mut p = 1.6059043836821613e-10; // 1/13!
    p = p * r + 2.08767569878681e-09; // 1/12!
    p = p * r + 2.505210838544172e-08; // 1/11!
    p = p * r + 2.755731922398589e-07; // 1/10!
    p = p * r + 2.7557319223985893e-06; // 1/9!
    p = p * r + 2.48015873015873e-05; // 1/8!
    p = p * r + 0.0001984126984126984; // 1/7!
    p = p * r + 0.001388888888888889; // 1/6!
    p = p * r + 0.008333333333333333; // 1/5!
    p = p * r + 0.041666666666666664; // 1/4!
    p = p * r + 0.16666666666666666; // 1/3!
    p = p * r + 0.5; // 1/2!
    p = p * r + 1.0;
    p = p * r + 1.0;
    let scale = f64::from_bits(((k + 1023) as u64) << 52);
    p * scale
}

/// Clamps an `exp` argument to `[-40, 40]`, preserving NaN. Past 40 the logistic values below are saturated to
/// within one rounding: `exp(-40) < 5e-18` so `1 + exp(-40)` is `1.0` in `f64`, and `exp(40)` makes the
/// logistic under `5e-18 * max_value`.
#[inline]
pub fn clamp_exp_arg(x: f64) -> f64 {
    x.clamp(-40.0, 40.0)
}

/// lazer: `DiffUtils.Logistic(x, midpointOffset, multiplier, maxValue)`.
#[inline]
pub fn logistic(x: f64, midpoint_offset: f64, multiplier: f64, max_value: f64) -> f64 {
    max_value / (1.0 + fast_exp(clamp_exp_arg(multiplier * (midpoint_offset - x))))
}

/// lazer: `DiffUtils.Logistic(exponent, maxValue = 1)`.
#[inline]
pub fn logistic_exp(exponent: f64) -> f64 {
    1.0 / (1.0 + fast_exp(clamp_exp_arg(exponent)))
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
