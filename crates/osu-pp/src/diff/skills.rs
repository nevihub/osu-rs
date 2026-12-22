//! The skills: aim, speed, reading and flashlight, with the strain and harmonic summations they sit on.
//!
//! lazer: osu.Game.Rulesets.Osu/Difficulty/Skills/Aim.cs, Speed.cs, Reading.cs, Flashlight.cs
//! lazer: osu.Game/Rulesets/Difficulty/Skills/Skill.cs, StrainSkill.cs, VariableLengthStrainSkill.cs, HarmonicSkill.cs (ported, MIT)

use super::eval;
use super::object::Objects;
use super::util::*;
use super::DiffMods;
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::*;
#[cfg(target_arch = "aarch64")]
use std::arch::aarch64::*;

/// The mods the skills look at (lazer: `Skill.Mods`).
#[derive(Clone, Copy)]
struct SkillMods {
    relax: bool,
    autopilot: bool,
    touch_device: bool,
    magnetised: Option<f32>,
    deflate: Option<f32>,
}

impl SkillMods {
    fn of(m: &DiffMods) -> Self {
        Self { relax: m.relax, autopilot: m.autopilot, touch_device: m.touch_device, magnetised: m.magnetised, deflate: m.deflate }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Aim (VariableLengthStrainSkill)
// ---------------------------------------------------------------------------------------------------------------------

/// lazer: VariableLengthStrainSkill.StrainPeak. `section_length` is rounded the way `Math.Round` does (half to even).
#[derive(Clone, Copy, PartialEq, Debug)]
struct StrainPeak {
    value: f64,
    section_length: f64,
}

impl StrainPeak {
    fn new(value: f64, section_length: f64) -> Self {
        Self { value, section_length: section_length.round_ties_even() }
    }

    /// `CompareTo`: reverse sort, highest is first.
    fn compare_to(&self, other: &StrainPeak) -> std::cmp::Ordering {
        // `other.Value.CompareTo(Value)`; NaN sorts before everything in .NET
        compare_f64(other.value, self.value)
    }
}

/// .NET `double.CompareTo`: NaN is smaller than every number and equal to itself.
fn compare_f64(a: f64, b: f64) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    if a < b {
        Less
    } else if a > b {
        Greater
    } else if a == b {
        Equal
    } else if a.is_nan() {
        if b.is_nan() { Equal } else { Less }
    } else {
        Greater
    }
}

/// `List<StrainPeak>.AddInPlace`: `BinarySearch` (the .NET algorithm, so equal values land where lazer puts them), then `Insert`.
fn add_in_place(list: &mut Vec<StrainPeak>, item: StrainPeak) {
    let (mut lo, mut hi) = (0isize, list.len() as isize - 1);
    let mut found = None;
    while lo <= hi {
        let i = lo + ((hi - lo) >> 1);
        match list[i as usize].compare_to(&item) {
            std::cmp::Ordering::Equal => {
                found = Some(i as usize);
                break;
            }
            std::cmp::Ordering::Less => lo = i + 1,
            std::cmp::Ordering::Greater => hi = i - 1,
        }
    }
    list.insert(found.unwrap_or(lo as usize), item);
}

/// The decay-weighted sum of two descending-by-value lists merged on the fly (`rest` peaks first on equal values,
/// as lazer's stable merge does): the merged list is consumed straight into the sum instead of being materialized
/// in a scratch vector and read back, which is the same sequence of strains in the same arithmetic order.
fn merged_decay_sum(rest: &[StrainPeak], pieces: &[StrainPeak], decay_weight: f64, max_section_length: f64) -> f64 {
    // Difficulty is a continuous weighted sum of the sorted strains. Each section starts where the one before ended, so its
    // `DecayWeight^start` is the last `DecayWeight^end`.
    //
    // Section lengths are whole milliseconds (`StrainPeak::new` rounds them), so for the one decay weight and
    // section length `Aim` is built with, `DecayWeight^(t + ms/400)` is `DecayWeight^t * DecayWeight^(ms/400)` with
    // the second factor from a table made once: a multiply per piece instead of a `pow` per piece (there are as
    // many pieces as stored peaks, and this runs on every saved peak). The accumulated rounding of the multiplies
    // is a few ulps of the decay values, far inside the 1e-12 tolerance; anything off the table keeps `pow`.
    static DECAY_STEP: std::sync::OnceLock<Vec<f64>> = std::sync::OnceLock::new();
    let decay_step: Option<&Vec<f64>> =
        (decay_weight == 0.9 && max_section_length == 400.0).then(|| DECAY_STEP.get_or_init(|| (0..=400).map(|ms| pow(0.9, ms as f64 / 400.0)).collect()));
    let mut difficulty = 0.0;
    let mut time = 0.0;
    let mut decay_at_start = pow(decay_weight, time);
    let (mut r, mut p) = (0usize, 0usize);
    while r < rest.len() || p < pieces.len() {
        let strain = if p < pieces.len() && (r >= rest.len() || pieces[p].value > rest[r].value) {
            let s = pieces[p];
            p += 1;
            s
        } else {
            let s = rest[r];
            r += 1;
            s
        };
        let end_time = time + strain.section_length / max_section_length;
        let step = decay_step.as_ref().and_then(|table| {
            let ms = strain.section_length;
            ((0.0..=400.0).contains(&ms) && ms == ms.trunc()).then(|| table[ms as usize])
        });
        let decay_at_end = step.map_or_else(|| pow(decay_weight, end_time), |f| decay_at_start * f);

        // See the comment in lazer's Aim.DifficultyValue for why the weight is this integral of `DecayWeight^x`.
        let weight = decay_at_start - decay_at_end;

        difficulty += strain.value * weight;
        time = end_time;
        decay_at_start = decay_at_end;
    }
    difficulty / (1.0 - decay_weight)
}

/// One `logistic(s / div, ..)` term with the division folded into the argument: `multiplier * (midpoint - s / div)`
/// is `coeff_a - coeff_b * s` with `coeff_a = multiplier * midpoint` and `coeff_b = multiplier / div`, evaluated as
/// one fused multiply-add. The exp argument is clamped to `[-40, 40]`, which saturates the logistic to within one
/// rounding (see [`clamp_exp_arg`]) instead of branching on saturated terms.
#[inline(always)]
fn logistic_term(s: f64, coeff_a: f64, coeff_b: f64, max_value: f64) -> f64 {
    max_value / (1.0 + fast_exp(clamp_exp_arg((-coeff_b).mul_add(s, coeff_a))))
}

/// Adds `t` to lane `idx & 3` of the running sums (the scalar head/tail of [`TermCache::sums`]).
#[inline(always)]
fn add_lane(all: &mut [f64; 4], subset: &mut [f64; 4], idx: usize, t: f64, take: bool) {
    match idx & 3 {
        0 => {
            all[0] += t;
            if take {
                subset[0] += t;
            }
        }
        1 => {
            all[1] += t;
            if take {
                subset[1] += t;
            }
        }
        2 => {
            all[2] += t;
            if take {
                subset[2] += t;
            }
        }
        _ => {
            all[3] += t;
            if take {
                subset[3] += t;
            }
        }
    }
}

/// Four doubles of `exp(x)` for `|x| <= 40` (the caller clamps): the same range reduction and degree-13 Horner
/// Taylor polynomial as [`fast_exp`], in packed form with FMA (the Horner chain overlaps across loop iterations,
/// and it needs far fewer vector registers than an Estrin tree). Within 1 ulp of libm `exp` (measured on a grid
/// over `[-40, 40]`); a NaN lane stays NaN (its `r` is NaN, and NaN times any scale is NaN).
#[cfg(target_arch = "x86_64")]
#[allow(unused_unsafe)]
#[target_feature(enable = "avx2", enable = "fma")]
unsafe fn exp256_avx(x: __m256d) -> __m256d {
    // SAFETY: the caller only calls this under a runtime AVX2+FMA check, and `x` comes from a loaded vector.
    unsafe {
        let y = _mm256_mul_pd(x, _mm256_set1_pd(std::f64::consts::LOG2_E)); // INV_LN2
        let z = _mm256_add_pd(y, _mm256_set1_pd(6755399441055744.0)); // EXP_MAGIC
        let kf = _mm256_sub_pd(z, _mm256_set1_pd(6755399441055744.0));
        let k64 = _mm256_cvtepi32_epi64(_mm256_cvtpd_epi32(kf));
        let scale = _mm256_castsi256_pd(_mm256_slli_epi64::<52>(_mm256_add_epi64(k64, _mm256_set1_epi64x(1023))));
        let r = _mm256_fnmadd_pd(kf, _mm256_set1_pd(0.6931467056274414), x); // LN2_HI
        let r = _mm256_fnmadd_pd(kf, _mm256_set1_pd(4.7493250390316726e-07), r); // LN2_LO
        let mut p = _mm256_set1_pd(1.6059043836821613e-10); // 1/13!
        p = _mm256_fmadd_pd(p, r, _mm256_set1_pd(2.08767569878681e-09)); // 1/12!
        p = _mm256_fmadd_pd(p, r, _mm256_set1_pd(2.505210838544172e-08)); // 1/11!
        p = _mm256_fmadd_pd(p, r, _mm256_set1_pd(2.755731922398589e-07)); // 1/10!
        p = _mm256_fmadd_pd(p, r, _mm256_set1_pd(2.7557319223985893e-06)); // 1/9!
        p = _mm256_fmadd_pd(p, r, _mm256_set1_pd(2.48015873015873e-05)); // 1/8!
        p = _mm256_fmadd_pd(p, r, _mm256_set1_pd(0.0001984126984126984)); // 1/7!
        p = _mm256_fmadd_pd(p, r, _mm256_set1_pd(0.001388888888888889)); // 1/6!
        p = _mm256_fmadd_pd(p, r, _mm256_set1_pd(0.008333333333333333)); // 1/5!
        p = _mm256_fmadd_pd(p, r, _mm256_set1_pd(0.041666666666666664)); // 1/4!
        p = _mm256_fmadd_pd(p, r, _mm256_set1_pd(0.16666666666666666)); // 1/3!
        p = _mm256_fmadd_pd(p, r, _mm256_set1_pd(0.5)); // 1/2!
        p = _mm256_fmadd_pd(p, r, _mm256_set1_pd(1.0));
        p = _mm256_fmadd_pd(p, r, _mm256_set1_pd(1.0));
        _mm256_mul_pd(p, scale)
    }
}

/// The four-wide main loop of [`TermCache::sums`] in AVX2: `values[start..]` from an index aligned to four, terms into
/// the four lanes of `all` (and `subset` for the flagged ones). Returns the first index not processed.
///
/// # Safety
/// The caller must have checked AVX2 and FMA at runtime. `flags` is empty or as long as `values`, and `start` is a
/// multiple of four (the lanes line up with the vector lanes).
#[cfg(target_arch = "x86_64")]
#[allow(clippy::too_many_arguments, unused_unsafe)]
#[target_feature(enable = "avx2", enable = "fma")]
unsafe fn logistic_chunks_avx(
    values: &[f64],
    flags: &[bool],
    coeff_a: f64,
    coeff_b: f64,
    max_value: f64,
    start: usize,
    all: &mut [f64; 4],
    subset: &mut [f64; 4],
) -> usize {
    // SAFETY: see the caller contract above; every load is bounded by the `i + 4 <= len` loop condition (the flags
    // are read as four individual bytes packed into a `u32`, never past the slice end).
    unsafe {
        let mut acc = _mm256_loadu_pd(all.as_ptr());
        let mut sacc = _mm256_loadu_pd(subset.as_ptr());
        let ca = _mm256_set1_pd(coeff_a);
        let cb = _mm256_set1_pd(-coeff_b);
        let mx = _mm256_set1_pd(max_value);
        let forty = _mm256_set1_pd(40.0);
        let neg_forty = _mm256_set1_pd(-40.0);
        let one = _mm256_set1_pd(1.0);
        let base = values.as_ptr();
        let mut i = start;
        if flags.is_empty() {
            while i + 4 <= values.len() {
                let s = _mm256_loadu_pd(base.add(i));
                let arg = _mm256_fmadd_pd(cb, s, ca);
                let arg = _mm256_min_pd(forty, _mm256_max_pd(neg_forty, arg));
                let t = _mm256_div_pd(mx, _mm256_add_pd(one, exp256_avx(arg)));
                acc = _mm256_add_pd(acc, t);
                i += 4;
            }
        } else {
            let fbase = flags.as_ptr().cast::<u8>();
            while i + 4 <= values.len() {
                let s = _mm256_loadu_pd(base.add(i));
                let arg = _mm256_fmadd_pd(cb, s, ca);
                let arg = _mm256_min_pd(forty, _mm256_max_pd(neg_forty, arg));
                let t = _mm256_div_pd(mx, _mm256_add_pd(one, exp256_avx(arg)));
                acc = _mm256_add_pd(acc, t);
                // Four flag bytes (0/1) in the low half-word lanes, expanded to 0.0/1.0 doubles; multiplying by
                // 0.0/1.0 is exact for every finite term, so the subset lanes match adding only flagged terms.
                let packed = std::ptr::read_unaligned(fbase.add(i) as *const u32);
                let f = _mm256_cvtepi32_pd(_mm_cvtepu8_epi32(_mm_cvtsi32_si128(packed as i32)));
                sacc = _mm256_add_pd(sacc, _mm256_mul_pd(t, f));
                i += 4;
            }
        }
        _mm256_storeu_pd(all.as_mut_ptr(), acc);
        _mm256_storeu_pd(subset.as_mut_ptr(), sacc);
        i
    }
}

/// Builds the Taylor moments (see [`logistic_deriv_add`]) over all `values` at centre `u0` in AVX2: four terms per
/// vector through the same series recurrence, accumulated into vector lanes per moment order and combined at the
/// end, with any tail (`values.len() & 3`) added scalar. Returns `false` on a term the Taylor path must not touch
/// (negative/NaN value or non-finite argument), leaving `all`/`sub` untouched by the caller on failure.
///
/// # Safety
/// The caller must have checked AVX2 and FMA at runtime, `flags` must be empty or as long as `values`, and
/// `max_value` must be finite.
#[cfg(target_arch = "x86_64")]
#[allow(clippy::too_many_arguments, unused_unsafe)]
#[target_feature(enable = "avx2", enable = "fma")]
unsafe fn logistic_moments_avx(
    values: &[f64],
    flags: &[bool],
    coeff_a: f64,
    multiplier: f64,
    max_value: f64,
    u0: f64,
    all: &mut [f64; 10],
    sub: &mut [f64; 10],
) -> bool {
    // SAFETY: see the caller contract above; loads are bounded by the chunk loop conditions, flag bytes are read as
    // four individual bytes apiece inside the guarded range.
    unsafe {
        let flagged = !flags.is_empty();
        let ca = _mm256_set1_pd(coeff_a);
        let mult = _mm256_set1_pd(multiplier);
        let u0v = _mm256_set1_pd(u0);
        let maxv = _mm256_set1_pd(max_value);
        let one = _mm256_set1_pd(1.0);
        let zero = _mm256_setzero_pd();
        let forty = _mm256_set1_pd(40.0);
        let neg_forty = _mm256_set1_pd(-40.0);
        let base = values.as_ptr();
        let mut acc = [_mm256_setzero_pd(); 10];
        let mut sacc = [_mm256_setzero_pd(); 10];
        let mut i = 0usize;
        while i + 4 <= values.len() {
            let s = _mm256_loadu_pd(base.add(i));
            // Reject negative/NaN values and non-finite arguments (the scalar path rejects the same terms).
            if _mm256_movemask_pd(_mm256_cmp_pd::<_CMP_GE_OQ>(s, zero)) != 0xF {
                return false;
            }
            let y = _mm256_mul_pd(mult, s);
            let arg = _mm256_fnmadd_pd(y, u0v, ca);
            if _mm256_movemask_pd(_mm256_cmp_pd::<_CMP_UNORD_Q>(arg, arg)) != 0 {
                return false;
            }
            let arg = _mm256_min_pd(forty, _mm256_max_pd(neg_forty, arg));
            let e = exp256_avx(arg);
            let d = _mm256_add_pd(one, e);
            let inv_d = _mm256_div_pd(one, d);
            let mut ej = [_mm256_setzero_pd(); 10];
            for j in 1..10 {
                ej[j] = _mm256_mul_pd(e, _mm256_set1_pd(TAYLOR_INV_FACT[j]));
            }
            let mut l = [_mm256_setzero_pd(); 10];
            l[0] = _mm256_mul_pd(maxv, inv_d);
            for k in 1..10 {
                let mut sum = _mm256_mul_pd(ej[1], l[k - 1]);
                for j in 2..=k {
                    sum = _mm256_fmadd_pd(ej[j], l[k - j], sum);
                }
                l[k] = _mm256_fnmadd_pd(sum, inv_d, zero);
            }
            let f = if flagged {
                let packed = std::ptr::read_unaligned(flags.as_ptr().cast::<u8>().add(i) as *const u32);
                _mm256_cvtepi32_pd(_mm_cvtepu8_epi32(_mm_cvtsi32_si128(packed as i32)))
            } else {
                zero
            };
            let mut factor = one;
            for k in 0..10 {
                let deriv = _mm256_mul_pd(l[k], factor);
                acc[k] = _mm256_add_pd(acc[k], deriv);
                sacc[k] = _mm256_add_pd(sacc[k], _mm256_mul_pd(deriv, f));
                factor = _mm256_mul_pd(factor, _mm256_mul_pd(_mm256_set1_pd(-multiplier), s));
                // `factor` must become FACT[k+1] * (-y)^(k+1) from FACT[k] * (-y)^k: multiply by (-y) * (k+1),
                // folded here as a second multiply by the scalar (k+1) via the set1 count below.
                factor = _mm256_mul_pd(factor, _mm256_set1_pd((k + 1) as f64));
            }
            i += 4;
        }
        let (mut all_m, mut sub_m) = ([0.0; 10], [0.0; 10]);
        for k in 0..10 {
            let mut lanes = [0.0; 4];
            _mm256_storeu_pd(lanes.as_mut_ptr(), acc[k]);
            all_m[k] = (lanes[0] + lanes[1]) + (lanes[2] + lanes[3]);
            _mm256_storeu_pd(lanes.as_mut_ptr(), sacc[k]);
            sub_m[k] = (lanes[0] + lanes[1]) + (lanes[2] + lanes[3]);
        }
        while i < values.len() {
            let take = flagged && flags[i];
            if !logistic_deriv_add(values[i], u0, coeff_a, multiplier, max_value, &mut all_m, &mut sub_m, take) {
                return false;
            }
            i += 1;
        }
        *all = all_m;
        *sub = sub_m;
        true
    }
}

/// Two doubles of `exp(x)` for `|x| <= 40` (the caller clamps): the NEON form of `exp256_avx`, same range
/// reduction and degree-13 Horner polynomial. A NaN lane stays NaN (its reduced argument is NaN, and NaN times
/// any scale is NaN).
///
/// # Safety
/// NEON is part of the aarch64 baseline this is called under (`target_feature = "neon"` holds on the target).
#[cfg(target_arch = "aarch64")]
#[allow(unused_unsafe)]
#[target_feature(enable = "neon")]
unsafe fn exp2_neon(x: float64x2_t) -> float64x2_t {
    // SAFETY: the caller only calls this on aarch64, where NEON f64x2 is baseline.
    unsafe {
        let y = vmulq_f64(x, vdupq_n_f64(std::f64::consts::LOG2_E)); // INV_LN2
        let z = vaddq_f64(y, vdupq_n_f64(6755399441055744.0)); // EXP_MAGIC
        let kf = vsubq_f64(z, vdupq_n_f64(6755399441055744.0));
        let k = vcvtq_s64_f64(kf);
        let scale_bits = vreinterpretq_u64_s64(vshlq_n_s64::<52>(vaddq_s64(k, vdupq_n_s64(1023))));
        let scale = vreinterpretq_f64_u64(scale_bits);
        let r = vfmsq_f64(x, kf, vdupq_n_f64(0.6931467056274414)); // LN2_HI
        let r = vfmsq_f64(r, kf, vdupq_n_f64(4.7493250390316726e-07)); // LN2_LO
        let mut p = vdupq_n_f64(1.6059043836821613e-10); // 1/13!
        p = vfmaq_f64(vdupq_n_f64(2.08767569878681e-09), p, r); // 1/12!
        p = vfmaq_f64(vdupq_n_f64(2.505210838544172e-08), p, r); // 1/11!
        p = vfmaq_f64(vdupq_n_f64(2.755731922398589e-07), p, r); // 1/10!
        p = vfmaq_f64(vdupq_n_f64(2.7557319223985893e-06), p, r); // 1/9!
        p = vfmaq_f64(vdupq_n_f64(2.48015873015873e-05), p, r); // 1/8!
        p = vfmaq_f64(vdupq_n_f64(0.0001984126984126984), p, r); // 1/7!
        p = vfmaq_f64(vdupq_n_f64(0.001388888888888889), p, r); // 1/6!
        p = vfmaq_f64(vdupq_n_f64(0.008333333333333333), p, r); // 1/5!
        p = vfmaq_f64(vdupq_n_f64(0.041666666666666664), p, r); // 1/4!
        p = vfmaq_f64(vdupq_n_f64(0.16666666666666666), p, r); // 1/3!
        p = vfmaq_f64(vdupq_n_f64(0.5), p, r); // 1/2!
        p = vfmaq_f64(vdupq_n_f64(1.0), p, r);
        p = vfmaq_f64(vdupq_n_f64(1.0), p, r);
        vmulq_f64(p, scale)
    }
}

/// Clamps two lanes to `[-40, 40]`, preserving NaN lanes (NEON's FMINNM/FMAXNM would drop a NaN lane to the
/// bound, where the scalar clamp keeps it NaN and the term NaN).
///
/// # Safety
/// NEON is baseline on aarch64, as for [`exp2_neon`].
#[cfg(target_arch = "aarch64")]
#[allow(clippy::too_many_arguments, unused_unsafe)]
#[target_feature(enable = "neon")]
unsafe fn clamp_exp_neon(x: float64x2_t) -> float64x2_t {
    // SAFETY: see `exp2_neon`.
    unsafe {
        let forty = vdupq_n_f64(40.0);
        let neg_forty = vdupq_n_f64(-40.0);
        let unordered = veorq_u64(vceqq_f64(x, x), vdupq_n_u64(u64::MAX));
        let lo = vbslq_f64(vcgtq_f64(x, neg_forty), x, neg_forty);
        let hi = vbslq_f64(vcltq_f64(lo, forty), lo, forty);
        vbslq_f64(unordered, x, hi)
    }
}

/// The two-wide logistic main loop of [`TermCache::sums`] in NEON, processing four values per iteration as two
/// two-wide halves so the lanes keep the scalar loop's grouping by index modulo four. Returns the first index
/// not processed.
///
/// # Safety
/// NEON is baseline on aarch64; `flags` is empty or as long as `values`, and `start` is a multiple of four.
#[cfg(target_arch = "aarch64")]
#[allow(clippy::too_many_arguments, unused_unsafe)]
#[target_feature(enable = "neon")]
unsafe fn logistic_chunks_neon(
    values: &[f64],
    flags: &[bool],
    coeff_a: f64,
    coeff_b: f64,
    max_value: f64,
    start: usize,
    all: &mut [f64; 4],
    subset: &mut [f64; 4],
) -> usize {
    // SAFETY: see the caller contract above; every load is bounded by the `i + 4 <= len` loop condition.
    unsafe {
        let mut acc0 = vld1q_f64(all.as_ptr());
        let mut acc1 = vld1q_f64(all.as_ptr().add(2));
        let mut sacc0 = vld1q_f64(subset.as_ptr());
        let mut sacc1 = vld1q_f64(subset.as_ptr().add(2));
        let ca = vdupq_n_f64(coeff_a);
        let cb = vdupq_n_f64(-coeff_b);
        let mx = vdupq_n_f64(max_value);
        let one = vdupq_n_f64(1.0);
        let zero = vdupq_n_f64(0.0);
        let base = values.as_ptr();
        let flagged = !flags.is_empty();
        // The flagged mask of the two values at `i` (all-ones lanes where flagged): selecting the term with it
        // adds it exactly where the scalar loop does, NaN terms included.
        let flag_mask = |i: usize| -> uint64x2_t {
            let mut m = vdupq_n_u64(0);
            m = vsetq_lane_u64::<0>(0u64.wrapping_sub(flags[i] as u64), m);
            vsetq_lane_u64::<1>(0u64.wrapping_sub(flags[i + 1] as u64), m)
        };
        let mut i = start;
        while i + 4 <= values.len() {
            let s0 = vld1q_f64(base.add(i));
            let arg0 = clamp_exp_neon(vfmaq_f64(ca, cb, s0));
            let t0 = vdivq_f64(mx, vaddq_f64(one, exp2_neon(arg0)));
            acc0 = vaddq_f64(acc0, t0);
            let s1 = vld1q_f64(base.add(i + 2));
            let arg1 = clamp_exp_neon(vfmaq_f64(ca, cb, s1));
            let t1 = vdivq_f64(mx, vaddq_f64(one, exp2_neon(arg1)));
            acc1 = vaddq_f64(acc1, t1);
            if flagged {
                sacc0 = vaddq_f64(sacc0, vbslq_f64(flag_mask(i), t0, zero));
                sacc1 = vaddq_f64(sacc1, vbslq_f64(flag_mask(i + 2), t1, zero));
            }
            i += 4;
        }
        vst1q_f64(all.as_mut_ptr(), acc0);
        vst1q_f64(all.as_mut_ptr().add(2), acc1);
        vst1q_f64(subset.as_mut_ptr(), sacc0);
        vst1q_f64(subset.as_mut_ptr().add(2), sacc1);
        i
    }
}

/// Builds the Taylor moments over all `values` at centre `u0` in NEON: the two-wide form of
/// `logistic_moments_avx`, with any tail (`values.len() & 1`) added scalar. Returns `false` on a term the
/// Taylor path must not touch, leaving `all`/`sub` untouched by the caller on failure.
///
/// # Safety
/// NEON is baseline on aarch64; `flags` must be empty or as long as `values`, and `max_value` must be finite.
#[cfg(target_arch = "aarch64")]
#[allow(clippy::too_many_arguments, unused_unsafe)]
#[target_feature(enable = "neon")]
unsafe fn logistic_moments_neon(
    values: &[f64],
    flags: &[bool],
    coeff_a: f64,
    multiplier: f64,
    max_value: f64,
    u0: f64,
    all: &mut [f64; 10],
    sub: &mut [f64; 10],
) -> bool {
    // SAFETY: see the caller contract above; loads are bounded by the chunk loop conditions.
    unsafe {
        let flagged = !flags.is_empty();
        let ca = vdupq_n_f64(coeff_a);
        let mult = vdupq_n_f64(multiplier);
        let neg_mult = vdupq_n_f64(-multiplier);
        let u0v = vdupq_n_f64(u0);
        let maxv = vdupq_n_f64(max_value);
        let one = vdupq_n_f64(1.0);
        let zero = vdupq_n_f64(0.0);
        let forty = vdupq_n_f64(40.0);
        let neg_forty = vdupq_n_f64(-40.0);
        let inf = vdupq_n_f64(f64::INFINITY);
        let base = values.as_ptr();
        let mut acc = [vdupq_n_f64(0.0); 10];
        let mut sacc = [vdupq_n_f64(0.0); 10];
        let mut i = 0usize;
        while i + 2 <= values.len() {
            let s = vld1q_f64(base.add(i));
            // Reject negative/NaN values and non-finite arguments (the scalar path rejects the same terms).
            let ge = vcgeq_f64(s, zero);
            if vgetq_lane_u64::<0>(ge) == 0 || vgetq_lane_u64::<1>(ge) == 0 {
                return false;
            }
            let y = vmulq_f64(mult, s);
            let arg = vfmsq_f64(ca, y, u0v);
            let finite = vcltq_f64(vabsq_f64(arg), inf);
            if vgetq_lane_u64::<0>(finite) == 0 || vgetq_lane_u64::<1>(finite) == 0 {
                return false;
            }
            let arg = vminq_f64(forty, vmaxq_f64(neg_forty, arg));
            let e = exp2_neon(arg);
            let inv_d = vdivq_f64(one, vaddq_f64(one, e));
            let mut ej = [vdupq_n_f64(0.0); 10];
            for j in 1..10 {
                ej[j] = vmulq_f64(e, vdupq_n_f64(TAYLOR_INV_FACT[j]));
            }
            let mut l = [vdupq_n_f64(0.0); 10];
            l[0] = vmulq_f64(maxv, inv_d);
            for k in 1..10 {
                let mut sum = vmulq_f64(ej[1], l[k - 1]);
                for j in 2..=k {
                    sum = vfmaq_f64(sum, ej[j], l[k - j]);
                }
                l[k] = vfmsq_f64(zero, sum, inv_d);
            }
            let f = if flagged {
                let mut fv = vdupq_n_f64(0.0);
                fv = vsetq_lane_f64::<0>(f64::from(flags[i] as u8), fv);
                vsetq_lane_f64::<1>(f64::from(flags[i + 1] as u8), fv)
            } else {
                zero
            };
            let neg_y = vmulq_f64(neg_mult, s);
            let mut factor = one;
            for k in 0..10 {
                let deriv = vmulq_f64(l[k], factor);
                acc[k] = vaddq_f64(acc[k], deriv);
                sacc[k] = vfmaq_f64(sacc[k], deriv, f);
                factor = vmulq_f64(factor, neg_y);
                factor = vmulq_f64(factor, vdupq_n_f64((k + 1) as f64));
            }
            i += 2;
        }
        let (mut all_m, mut sub_m) = ([0.0; 10], [0.0; 10]);
        for k in 0..10 {
            all_m[k] = vgetq_lane_f64::<0>(acc[k]) + vgetq_lane_f64::<1>(acc[k]);
            sub_m[k] = vgetq_lane_f64::<0>(sacc[k]) + vgetq_lane_f64::<1>(sacc[k]);
        }
        while i < values.len() {
            let take = flagged && flags[i];
            if !logistic_deriv_add(values[i], u0, coeff_a, multiplier, max_value, &mut all_m, &mut sub_m, take) {
                return false;
            }
            i += 1;
        }
        *all = all_m;
        *sub = sub_m;
        true
    }
}

/// Factorials `k!` for the Taylor moments below.
const TAYLOR_FACT: [f64; 10] = [1.0, 1.0, 2.0, 6.0, 24.0, 120.0, 720.0, 5040.0, 40320.0, 362880.0];
/// `1 / k!` for `k` in `0..10`.
const TAYLOR_INV_FACT: [f64; 10] = [
    1.0,
    1.0,
    0.5,
    0.16666666666666666,
    0.041666666666666664,
    0.008333333333333333,
    0.001388888888888889,
    0.0001984126984126984,
    2.48015873015873e-05,
    2.7557319223985893e-06,
];

/// Adds one term's Taylor moments at centre `u0` (derivatives with respect to `u = 1 / div` of
/// `logistic(s, u) = max / (1 + exp(coeff_a - multiplier * s * u))` at `u0`, orders `0..10`) into `all` (and `sub`
/// when `take`). Returns `false` for a term the Taylor path must not touch (negative or NaN `s`, non-finite
/// argument or derivative), leaving the caller to the exact path.
///
/// The derivatives come from the series in `delta = u - u0`: with `e = exp(arg)` at the centre and `y = multiplier *
/// s`, `exp(arg - y * delta)` has coefficients `e / j!` in `delta`, and the logistic's own series coefficients `l_k`
/// satisfy `(1 + E) * L = max`, i.e. `l_0 = max / (1 + e)` and `l_k = -(sum_{j=1..k} (e / j!) * l_{k-j}) / (1 + e)`;
/// the `k`-th derivative at the centre is `k! * l_k * (-y)^k`. Working through `e` (clamped like the exact terms)
/// keeps this finite for saturated terms, whose true derivatives are tiny.
#[allow(clippy::too_many_arguments)]
#[inline(always)]
fn logistic_deriv_add(s: f64, u0: f64, coeff_a: f64, multiplier: f64, max_value: f64, all: &mut [f64; 10], sub: &mut [f64; 10], take: bool) -> bool {
    if s < 0.0 || s.is_nan() {
        return false;
    }
    let y = multiplier * s;
    let arg = coeff_a - y * u0;
    if !arg.is_finite() {
        return false;
    }
    let e = fast_exp(clamp_exp_arg(arg));
    let d = 1.0 + e;
    // The recurrence unrolled with `e / j!` hoisted out of the convolution (the products are the same bits as
    // recomputing them per term, and the sums keep the loop's order): this runs per added value and per build
    // element, and the array-indexed loops kept the moments on the stack.
    let l0 = max_value / d;
    if !l0.is_finite() {
        return false;
    }
    let e2 = e * TAYLOR_INV_FACT[2];
    let e3 = e * TAYLOR_INV_FACT[3];
    let e4 = e * TAYLOR_INV_FACT[4];
    let e5 = e * TAYLOR_INV_FACT[5];
    let e6 = e * TAYLOR_INV_FACT[6];
    let e7 = e * TAYLOR_INV_FACT[7];
    let e8 = e * TAYLOR_INV_FACT[8];
    let e9 = e * TAYLOR_INV_FACT[9];
    let l1 = -(e * l0) / d;
    let l2 = -(e * l1 + e2 * l0) / d;
    let l3 = -(e * l2 + e2 * l1 + e3 * l0) / d;
    let l4 = -(e * l3 + e2 * l2 + e3 * l1 + e4 * l0) / d;
    let l5 = -(e * l4 + e2 * l3 + e3 * l2 + e4 * l1 + e5 * l0) / d;
    let l6 = -(e * l5 + e2 * l4 + e3 * l3 + e4 * l2 + e5 * l1 + e6 * l0) / d;
    let l7 = -(e * l6 + e2 * l5 + e3 * l4 + e4 * l3 + e5 * l2 + e6 * l1 + e7 * l0) / d;
    let l8 = -(e * l7 + e2 * l6 + e3 * l5 + e4 * l4 + e5 * l3 + e6 * l2 + e7 * l1 + e8 * l0) / d;
    let l9 = -(e * l8 + e2 * l7 + e3 * l6 + e4 * l5 + e5 * l4 + e6 * l3 + e7 * l2 + e8 * l1 + e9 * l0) / d;
    let neg_y = -y;
    let p1 = neg_y;
    let p2 = p1 * neg_y;
    let p3 = p2 * neg_y;
    let p4 = p3 * neg_y;
    let p5 = p4 * neg_y;
    let p6 = p5 * neg_y;
    let p7 = p6 * neg_y;
    let p8 = p7 * neg_y;
    let p9 = p8 * neg_y;
    let d0 = TAYLOR_FACT[0] * l0 * 1.0;
    let d1 = TAYLOR_FACT[1] * l1 * p1;
    let d2 = TAYLOR_FACT[2] * l2 * p2;
    let d3 = TAYLOR_FACT[3] * l3 * p3;
    let d4 = TAYLOR_FACT[4] * l4 * p4;
    let d5 = TAYLOR_FACT[5] * l5 * p5;
    let d6 = TAYLOR_FACT[6] * l6 * p6;
    let d7 = TAYLOR_FACT[7] * l7 * p7;
    let d8 = TAYLOR_FACT[8] * l8 * p8;
    let d9 = TAYLOR_FACT[9] * l9 * p9;
    // The loop added each derivative as it checked it, so a rejected term left the earlier ones added; the
    // callers discard the moments on failure (the build locals, or a latched-off valid cache), so checking
    // all ten first changes nothing they can observe.
    if !(d0.is_finite() && d1.is_finite() && d2.is_finite() && d3.is_finite() && d4.is_finite() && d5.is_finite() && d6.is_finite() && d7.is_finite() && d8.is_finite() && d9.is_finite()) {
        return false;
    }
    all[0] += d0;
    all[1] += d1;
    all[2] += d2;
    all[3] += d3;
    all[4] += d4;
    all[5] += d5;
    all[6] += d6;
    all[7] += d7;
    all[8] += d8;
    all[9] += d9;
    if take {
        sub[0] += d0;
        sub[1] += d1;
        sub[2] += d2;
        sub[3] += d3;
        sub[4] += d4;
        sub[5] += d5;
        sub[6] += d6;
        sub[7] += d7;
        sub[8] += d8;
        sub[9] += d9;
    }
    true
}

/// Evaluates a Taylor sum from moments `0..=9`: the sum through order 8 and the magnitude of the order-9 term
/// (the error estimate for truncating there).
fn taylor_eval(moments: &[f64; 10], delta: f64) -> (f64, f64) {
    let mut sum = moments[8] * TAYLOR_INV_FACT[8];
    for k in (0..8).rev() {
        sum = sum * delta + moments[k] * TAYLOR_INV_FACT[k];
    }
    (sum, (moments[9] * TAYLOR_INV_FACT[9] * delta.powi(9)).abs())
}

/// A running sum of `logistic(s / div, ..)` over the values of a skill, serving many queries over an append-only
/// list. It resumes where it stopped while `div` (and the logistic constants) stay the same, summing into four
/// lanes by absolute index (`value[i]` goes to lane `i & 3`, combined as `(lane0 + lane1) + (lane2 + lane3)`), with
/// the four-wide terms evaluated by the packed polynomial `exp` (see [`fast_exp`]). The Taylor path (see
/// `taylor_try`) serves queries whose `div` has moved only a little from derivative moments cached at a centre
/// divisor, error-bounded far inside the 1e-12 golden tolerance. `subset` sums the terms of the values flagged (the
/// slider strains, which are some of the object difficulties, with the same divisor).
#[derive(Default)]
struct TermCache {
    valid: bool,
    div_bits: u64,
    param_bits: [u64; 3],
    flagged: bool,
    n: usize,
    all_lanes: [f64; 4],
    subset_lanes: [f64; 4],
    // Taylor state for changing `div` (see `taylor_try`): derivative moments of the terms at centre inverse-divisor
    // `taylor_u0`, covering the first `taylor_n` values. `taylor_broken` latches off for a list that produced a term
    // the moment code rejects (or that recentres too often to pay), until the list shrinks below the recorded length.
    taylor_valid: bool,
    taylor_broken: bool,
    taylor_broken_n: usize,
    taylor_u0: f64,
    taylor_n: usize,
    taylor_param_bits: [u64; 3],
    taylor_flagged: bool,
    taylor_all: [f64; 10],
    taylor_sub: [f64; 10],
    taylor_since_build: usize,
    taylor_builds: usize,
    /// When `taylor_broken` was latched for recentring too often, the list length at which to try the Taylor
    /// path again (0 = stay broken until the list shrinks below `taylor_broken_n`, a rejected term's latch).
    /// `div` moves fastest right after the list starts, so a latch then must not stop the path for the whole
    /// list: it slows as the list grows, and the retry costs at most one build per retry interval.
    taylor_retry_n: usize,
}

impl TermCache {
    /// The Taylor path for a changed `div`: the sums as a series in `u - taylor_u0` (with `u = 1 / div`) from the
    /// cached derivative moments at the centre, maintained incrementally as values are appended. Served only while
    /// the order-9 term (times a safety factor of 8) is at most `1e-13` of the sum, so the truncation error stays
    /// inside the golden tolerance with margin; past that it recentres (rebuilding the moments at the new centre,
    /// in AVX2 or NEON where available) unless recentres are coming too often to pay for a build against the vectorized
    /// exact pass (fewer than 6 served queries per AVX build, 2 per scalar build), in which case the Taylor path
    /// rests until the list has grown a little further (see `taylor_retry_n`) and the exact path serves meanwhile.
    /// Returns `None` whenever the exact path should serve.
    #[allow(clippy::too_many_arguments)]
    fn taylor_try(&mut self, div: f64, values: &[f64], flags: &[bool], midpoint: f64, multiplier: f64, max_value: f64, param_bits: [u64; 3], flagged: bool) -> Option<(f64, f64)> {
        if self.taylor_param_bits != param_bits || self.taylor_flagged != flagged {
            self.taylor_param_bits = param_bits;
            self.taylor_flagged = flagged;
            self.taylor_valid = false;
            self.taylor_broken = false;
            self.taylor_n = 0;
            self.taylor_all = [0.0; 10];
            self.taylor_sub = [0.0; 10];
            self.taylor_since_build = 0;
            self.taylor_builds = 0;
            self.taylor_retry_n = 0;
        }
        if self.taylor_broken {
            // A rejected term stays in an append-only list, so that latch holds until the list shrinks below
            // it; a recentre-too-often latch instead retries once the list has grown past `taylor_retry_n`.
            let shrunk = values.len() < self.taylor_broken_n;
            let due = self.taylor_retry_n > 0 && values.len() >= self.taylor_retry_n;
            if !shrunk && !due {
                return None;
            }
            self.taylor_broken = false;
            self.taylor_retry_n = 0;
            self.taylor_valid = false;
            self.taylor_n = 0;
            self.taylor_since_build = 0;
            self.taylor_builds = 0;
        }
        if values.len() < self.taylor_n {
            self.taylor_valid = false;
            self.taylor_n = 0;
            self.taylor_since_build = 0;
            self.taylor_builds = 0;
        }
        let u = 1.0 / div;
        if !u.is_finite() || !max_value.is_finite() {
            return None;
        }
        let coeff_a = multiplier * midpoint;
        #[cfg(target_arch = "x86_64")]
        let use_avx = std::is_x86_feature_detected!("avx2") && std::is_x86_feature_detected!("fma");
        #[cfg(not(target_arch = "x86_64"))]
        let use_avx = false;
        #[cfg(target_arch = "aarch64")]
        let use_neon = cfg!(target_feature = "neon");
        #[cfg(not(target_arch = "aarch64"))]
        let use_neon = false;
        if self.taylor_valid {
            for idx in self.taylor_n..values.len() {
                let take = flagged && flags[idx];
                if !logistic_deriv_add(values[idx], self.taylor_u0, coeff_a, multiplier, max_value, &mut self.taylor_all, &mut self.taylor_sub, take) {
                    self.taylor_valid = false;
                    self.taylor_broken = true;
                    self.taylor_broken_n = values.len();
                    return None;
                }
            }
            self.taylor_n = values.len();
            let delta = u - self.taylor_u0;
            if delta == 0.0 {
                return Some((self.taylor_all[0], if flagged { self.taylor_sub[0] } else { 0.0 }));
            }
            let (sum, est) = taylor_eval(&self.taylor_all, delta);
            let (sub, est_sub) = taylor_eval(&self.taylor_sub, delta);
            if delta.abs() <= 0.05 * self.taylor_u0.abs()
                && sum.is_finite()
                && est * 8.0 <= 1e-13 * sum.abs().max(1.0)
                && est_sub * 8.0 <= 1e-13 * sub.abs().max(1.0)
            {
                self.taylor_since_build += 1;
                return Some((sum, if flagged { sub } else { 0.0 }));
            }
            let min_serves = if use_avx { 6 } else { 2 };
            if self.taylor_builds >= 1 && self.taylor_since_build < min_serves {
                self.taylor_valid = false;
                self.taylor_broken = true;
                self.taylor_broken_n = values.len();
                // Retry after the list grows: one wasted build per interval at most, and `div` movement
                // per added object falls as the list grows, so the path usually serves from then on.
                self.taylor_retry_n = values.len() + 16;
                return None;
            }
        }
        // (Re)build the moments at the current centre.
        let (mut all_m, mut sub_m) = ([0.0; 10], [0.0; 10]);
        let built = if use_avx {
            #[cfg(target_arch = "x86_64")]
            {
                // SAFETY: AVX2+FMA were just checked; `flags` matches `values` and `max_value` is finite (above).
                unsafe { logistic_moments_avx(values, flags, coeff_a, multiplier, max_value, u, &mut all_m, &mut sub_m) }
            }
            #[cfg(not(target_arch = "x86_64"))]
            {
                false
            }
        } else if use_neon {
            #[cfg(target_arch = "aarch64")]
            {
                // SAFETY: NEON is baseline on aarch64 (`use_neon`); `flags` matches `values` and `max_value` is finite (above).
                unsafe { logistic_moments_neon(values, flags, coeff_a, multiplier, max_value, u, &mut all_m, &mut sub_m) }
            }
            #[cfg(not(target_arch = "aarch64"))]
            {
                false
            }
        } else {
            let mut ok = true;
            for (idx, &s) in values.iter().enumerate() {
                let take = flagged && flags[idx];
                if !logistic_deriv_add(s, u, coeff_a, multiplier, max_value, &mut all_m, &mut sub_m, take) {
                    ok = false;
                    break;
                }
            }
            ok
        };
        if !built {
            self.taylor_valid = false;
            self.taylor_broken = true;
            self.taylor_broken_n = values.len();
            return None;
        }
        self.taylor_all = all_m;
        self.taylor_sub = sub_m;
        self.taylor_u0 = u;
        self.taylor_n = values.len();
        self.taylor_valid = true;
        self.taylor_builds += 1;
        self.taylor_since_build = 0;
        Some((all_m[0], if flagged { sub_m[0] } else { 0.0 }))
    }

    /// `(sum over all values, sum over the flagged ones)`; `flags` is as long as `values` or empty.
    fn sums(&mut self, div: f64, values: &[f64], flags: &[bool], midpoint: f64, multiplier: f64, max_value: f64) -> (f64, f64) {
        let param_bits = [midpoint.to_bits(), multiplier.to_bits(), max_value.to_bits()];
        let flagged = !flags.is_empty();
        let lane_resume = self.valid && self.div_bits == div.to_bits() && self.param_bits == param_bits && self.flagged == flagged && self.n <= values.len();
        if !lane_resume
            && let Some(r) = self.taylor_try(div, values, flags, midpoint, multiplier, max_value, param_bits, flagged)
        {
            return r;
        }
        let (mut start, mut all, mut subset) = (0usize, [0.0; 4], [0.0; 4]);
        if lane_resume {
            (start, all, subset) = (self.n, self.all_lanes, self.subset_lanes);
        }
        let coeff_a = multiplier * midpoint;
        let coeff_b = multiplier / div;

        // Scalar head: align the absolute index to a multiple of four so the main loop's lanes are lanes 0..4.
        while start < values.len() && start & 3 != 0 {
            let t = logistic_term(values[start], coeff_a, coeff_b, max_value);
            add_lane(&mut all, &mut subset, start, t, flagged && flags[start]);
            start += 1;
        }

        // The four-wide main loop: packed AVX2 where the machine has it (the scalar polynomial `exp` does not
        // auto-vectorize reliably, and libm `exp` is slower still), two-wide NEON on aarch64 (which has it
        // by definition), the same four accumulators scalar otherwise.
        #[cfg(target_arch = "x86_64")]
        let use_avx = std::is_x86_feature_detected!("avx2") && std::is_x86_feature_detected!("fma");
        #[cfg(not(target_arch = "x86_64"))]
        let use_avx = false;
        #[cfg(target_arch = "aarch64")]
        let use_neon = cfg!(target_feature = "neon");
        #[cfg(not(target_arch = "aarch64"))]
        let use_neon = false;
        if use_avx {
            #[cfg(target_arch = "x86_64")]
            {
                // SAFETY: AVX2+FMA were just checked; `start` is aligned to four above and `flags` matches `values`.
                start = unsafe { logistic_chunks_avx(values, flags, coeff_a, coeff_b, max_value, start, &mut all, &mut subset) };
            }
        } else if use_neon {
            #[cfg(target_arch = "aarch64")]
            {
                // SAFETY: NEON is baseline on aarch64 (`use_neon`); `start` is aligned to four above and `flags` matches `values`.
                start = unsafe { logistic_chunks_neon(values, flags, coeff_a, coeff_b, max_value, start, &mut all, &mut subset) };
            }
        } else {
            let (mut a0, mut a1, mut a2, mut a3) = (all[0], all[1], all[2], all[3]);
            let (mut b0, mut b1, mut b2, mut b3) = (subset[0], subset[1], subset[2], subset[3]);
            if flagged {
                while start + 4 <= values.len() {
                    let t0 = logistic_term(values[start], coeff_a, coeff_b, max_value);
                    let t1 = logistic_term(values[start + 1], coeff_a, coeff_b, max_value);
                    let t2 = logistic_term(values[start + 2], coeff_a, coeff_b, max_value);
                    let t3 = logistic_term(values[start + 3], coeff_a, coeff_b, max_value);
                    a0 += t0;
                    a1 += t1;
                    a2 += t2;
                    a3 += t3;
                    if flags[start] {
                        b0 += t0;
                    }
                    if flags[start + 1] {
                        b1 += t1;
                    }
                    if flags[start + 2] {
                        b2 += t2;
                    }
                    if flags[start + 3] {
                        b3 += t3;
                    }
                    start += 4;
                }
            } else {
                while start + 4 <= values.len() {
                    a0 += logistic_term(values[start], coeff_a, coeff_b, max_value);
                    a1 += logistic_term(values[start + 1], coeff_a, coeff_b, max_value);
                    a2 += logistic_term(values[start + 2], coeff_a, coeff_b, max_value);
                    a3 += logistic_term(values[start + 3], coeff_a, coeff_b, max_value);
                    start += 4;
                }
            }
            all = [a0, a1, a2, a3];
            subset = [b0, b1, b2, b3];
        }

        while start < values.len() {
            let t = logistic_term(values[start], coeff_a, coeff_b, max_value);
            add_lane(&mut all, &mut subset, start, t, flagged && flags[start]);
            start += 1;
        }

        let all_sum = (all[0] + all[1]) + (all[2] + all[3]);
        let subset_sum = (subset[0] + subset[1]) + (subset[2] + subset[3]);
        self.valid = true;
        self.div_bits = div.to_bits();
        self.param_bits = param_bits;
        self.flagged = flagged;
        self.n = values.len();
        self.all_lanes = all;
        self.subset_lanes = subset;
        (all_sum, if flagged { subset_sum } else { 0.0 })
    }
}

/// One block of the sqrt-decomposed sorted list of [`Harmonic`]: values in descending order, with their weighted sum
/// cached for the global offset (index of the block's first value) it was made at. Blocks hold about 128 values.
struct HarmonicBlock {
    vals: Vec<f64>,
    valid: bool,
    offset: usize,
    sum: f64,
}

/// `HarmonicSkill.DifficultyValue` over the positive object difficulties, kept sorted (highest first) in blocks of
/// about 128 values, with the weights by index made once. [`Harmonic::value`] sums the blocks: a block whose contents
/// and global offset are unchanged since its sum was made contributes that sum in O(1), so a repeat call (or a call
/// after an insertion that only moved later blocks' offsets by one) redoes only the blocks from the insertion point
/// on, each in four lanes so the multiply-adds pipeline instead of chaining. Block partial sums are combined in block
/// order; the grouping differs from a plain sequential sum by a few ulps, far inside the 1e-12 golden tolerance.
struct Harmonic {
    harmonic_scale: f64,
    decay_exponent: f64,
    blocks: Vec<HarmonicBlock>,
    total_len: usize,
    weights: Vec<f64>,
    /// `weight_prefix[k]` is the sum of the first `k` weights, added in order (lazer's `objectWeightSum` for `k` positive difficulties).
    weight_prefix: Vec<f64>,
    /// Bumped on every mutation; `cached` is the last [`Harmonic::value`] result and the version it was made at.
    version: u64,
    cached: Option<(u64, (f64, f64))>,
}

/// The weighted sum `sum(vals[i] * weights[i])` in four lanes by index, combined as `(lane0 + lane1) + (lane2 + lane3)`.
fn block_weighted_sum(vals: &[f64], weights: &[f64]) -> f64 {
    let (mut a0, mut a1, mut a2, mut a3) = (0.0, 0.0, 0.0, 0.0);
    let (vchunks, vrem) = vals.as_chunks::<4>();
    let (wchunks, _wrem) = weights.as_chunks::<4>();
    for (v, w) in vchunks.iter().zip(wchunks) {
        a0 += v[0] * w[0];
        a1 += v[1] * w[1];
        a2 += v[2] * w[2];
        a3 += v[3] * w[3];
    }
    let mut lanes = [a0, a1, a2, a3];
    let start = vals.len() - vrem.len();
    for (i, (&v, &w)) in vrem.iter().zip(weights[start..].iter()).enumerate() {
        lanes[(start + i) & 3] += v * w;
    }
    (lanes[0] + lanes[1]) + (lanes[2] + lanes[3])
}

impl Harmonic {
    fn new(harmonic_scale: f64, decay_exponent: f64) -> Self {
        Self { harmonic_scale, decay_exponent, blocks: Vec::new(), total_len: 0, weights: Vec::new(), weight_prefix: vec![0.0], version: 0, cached: None }
    }

    /// Keeps `v` if it counts (`> 0`), in its place of the descending order (equal values are the same bits, so their order is no matter).
    /// The block it lands in is invalidated; later blocks keep their sums but their global offsets move by one, which
    /// [`Harmonic::value`] sees and redoes only those blocks. A block that grows past 256 values splits in half.
    fn insert(&mut self, v: f64) {
        if v <= 0.0 {
            return;
        }
        if self.blocks.is_empty() {
            self.blocks.push(HarmonicBlock { vals: Vec::new(), valid: false, offset: 0, sum: 0.0 });
        }
        // First block whose last (smallest) value is `<= v`; values above it all belong before, the rest after.
        let b = self.blocks.partition_point(|blk| blk.vals.last().is_some_and(|&last| last > v)).min(self.blocks.len() - 1);
        let split_at = {
            let blk = &mut self.blocks[b];
            let at = blk.vals.partition_point(|&x| x > v);
            blk.vals.insert(at, v);
            blk.valid = false;
            (blk.vals.len() > 256).then_some(blk.vals.len() / 2)
        };
        if let Some(mid) = split_at {
            let tail = self.blocks[b].vals.split_off(mid);
            self.blocks.insert(b + 1, HarmonicBlock { vals: tail, valid: false, offset: 0, sum: 0.0 });
        }
        self.total_len += 1;
        self.version += 1;
    }

    /// Several at once, when most of the list is new: everything (kept and new) is sorted and reblocked by 128.
    fn insert_many(&mut self, values: impl Iterator<Item = f64>) {
        let mut all: Vec<f64> = Vec::new();
        for blk in &self.blocks {
            all.extend_from_slice(&blk.vals);
        }
        all.extend(values.filter(|&v| v > 0.0));
        all.sort_unstable_by(|a, b| compare_f64(*b, *a));
        self.total_len = all.len();
        self.blocks = all
            .chunks(128)
            .map(|c| HarmonicBlock { vals: c.to_vec(), valid: false, offset: 0, sum: 0.0 })
            .collect();
        self.version += 1;
    }

    fn grow_weights(&mut self, n: usize) {
        while self.weights.len() < n {
            let index = self.weights.len();
            // Use a harmonic sum that considers each object of the map according to a predefined weight.
            let weight = (1.0 + (self.harmonic_scale / (1.0 + index as f64)))
                / (pow(index as f64, self.decay_exponent) + 1.0 + (self.harmonic_scale / (1.0 + index as f64)));
            let prefix = self.weight_prefix[index] + weight;
            self.weights.push(weight);
            self.weight_prefix.push(prefix);
        }
    }

    /// `(difficulty, object weight sum)` of the kept difficulties. Blocks before the last insertion point are
    /// reused as-is; the rest are redone (their offsets moved), and a call with no insertion since the last one
    /// returns the cached result.
    fn value(&mut self) -> (f64, f64) {
        if let Some((ver, r)) = self.cached
            && ver == self.version
        {
            return r;
        }
        self.grow_weights(self.total_len);
        let mut difficulty = 0.0;
        let mut offset = 0usize;
        for blk in &mut self.blocks {
            if !blk.valid || blk.offset != offset {
                blk.sum = block_weighted_sum(&blk.vals, &self.weights[offset..offset + blk.vals.len()]);
                blk.offset = offset;
                blk.valid = true;
            }
            difficulty += blk.sum;
            offset += blk.vals.len();
        }
        let r = (difficulty, self.weight_prefix[self.total_len]);
        self.cached = Some((self.version, r));
        r
    }

    /// The same for `sorted`: positive values, highest first.
    fn value_of(&mut self, sorted: &[f64]) -> (f64, f64) {
        self.grow_weights(sorted.len());
        let mut difficulty = 0.0;
        for (&obj, &weight) in sorted.iter().zip(&self.weights) {
            difficulty += obj * weight;
        }
        (difficulty, self.weight_prefix[sorted.len()])
    }
}

/// The factors of Aim.getReducedStrainPeaks for a piece starting `offset` ms into the reduced time, by the
/// millisecond, made once with the same expression (`log10` of the clamped lerp) so the numbers are the same bits
/// as computing them. Offsets are sums of whole-millisecond section lengths and 20 ms chunks, hence whole
/// milliseconds; past the reduced time the factor is the one at its end, as the clamp in the expression gives.
fn reduction_table() -> &'static [f64] {
    const REDUCED_SECTION_TIME: i32 = 4000;
    const REDUCED_STRAIN_BASELINE: f64 = 0.727;
    fn compute(offset: f64) -> f64 {
        let scale = lerp(1.0, 10.0, (offset / REDUCED_SECTION_TIME as f64).clamp(0.0, 1.0)).log10();
        lerp(REDUCED_STRAIN_BASELINE, 1.0, scale)
    }
    static TABLE: std::sync::OnceLock<Vec<f64>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| (0..=REDUCED_SECTION_TIME).map(|i| compute(i as f64)).collect())
}

pub struct Aim {
    pub include_sliders: bool,
    mods: SkillMods,
    /// lazer: Skill.ObjectDifficulties
    pub object_difficulties: Vec<f64>,
    slider_strains: Vec<f64>,
    /// Per object difficulty: it is also one of `slider_strains`.
    slider_flags: Vec<bool>,
    /// The highest of `slider_strains` (`NEG_INFINITY` before one).
    slider_max: f64,
    counts: TermCache,
    sliders: TermCache,
    /// `difficulty_value` of the peaks as they are; cleared when a peak is saved or the first object starts.
    value_cache: Option<f64>,
    scratch: Vec<StrainPeak>,
    /// The expanded peaks (the highest ones, until their section lengths reach the reduced time) and their sorted
    /// pieces from the last full reduction, kept so a later reduction whose expanded peaks are unchanged can reuse
    /// the pieces instead of remaking and resorting them (most saved peaks land below the expanded ones). Valid
    /// only when `prev_reduced_normal` (the last full reduction took the normal branch).
    prev_expanded: Vec<StrainPeak>,
    prev_pieces: Vec<StrainPeak>,
    prev_reduced_normal: bool,
    current_strain: f64,
    // VariableLengthStrainSkill
    decay_weight: f64,
    max_section_length: i32,
    current_section_peak: f64,
    current_section_begin: f64,
    current_section_end: f64,
    max_stored_length: f64,
    strain_peaks: Vec<StrainPeak>,
    /// The same peaks in time order: (section begin in rate-adjusted time, peak value, rounded section length).
    /// lazer's `strain_peaks` is sorted by value and pruned, so it has lost the times and the low peaks.
    timed_peaks: Vec<(f64, f64, f64)>,
    total_length: f64,
    queued_strains: Vec<(f64, f64)>,
    final_peak: Option<StrainPeak>,
}

impl Aim {
    pub fn new(include_sliders: bool, mods: &DiffMods) -> Self {
        let decay_weight = 0.9;
        Self {
            include_sliders,
            mods: SkillMods::of(mods),
            object_difficulties: Vec::new(),
            slider_strains: Vec::new(),
            slider_flags: Vec::new(),
            slider_max: f64::NEG_INFINITY,
            counts: TermCache::default(),
            sliders: TermCache::default(),
            value_cache: None,
            scratch: Vec::new(),
            prev_expanded: Vec::new(),
            prev_pieces: Vec::new(),
            prev_reduced_normal: false,
            current_strain: 0.0,
            decay_weight,
            max_section_length: 400,
            current_section_peak: 0.0,
            current_section_begin: 0.0,
            current_section_end: 0.0,
            max_stored_length: 11.0 / (1.0 - decay_weight),
            strain_peaks: Vec::new(),
            timed_peaks: Vec::new(),
            total_length: 0.0,
            queued_strains: Vec::new(),
            final_peak: None,
        }
    }

    fn strain_decay(ms: f64) -> f64 {
        pow(0.2, ms / 1000.0)
    }

    fn calculate_initial_strain(&self, o: &Objects, time: f64, current: usize) -> f64 {
        self.current_strain * Self::strain_decay(time - o.d[current - 1].start_time)
    }

    fn strain_value_at(&mut self, o: &Objects, current: usize, shared: &eval::AimShared) -> f64 {
        if self.mods.autopilot {
            return 0.0;
        }

        let decay = shared.decay;

        self.current_strain *= decay;
        self.current_strain += self.calculate_adjusted_difficulty(o, current, shared) * (1.0 - decay);

        if o.base(current).as_slider().is_some() {
            self.slider_strains.push(self.current_strain);
            self.slider_max = mmax(self.slider_max, self.current_strain);
        }

        self.current_strain
    }

    fn calculate_adjusted_difficulty(&self, o: &Objects, current: usize, shared: &eval::AimShared) -> f64 {
        const SKILL_MULTIPLIER_SNAP: f64 = 70.9;
        const SKILL_MULTIPLIER_AGILITY: f64 = 2.35;
        const SKILL_MULTIPLIER_FLOW: f64 = 242.0;

        let snap_difficulty = eval::snap_aim(o, current, self.include_sliders, shared) * SKILL_MULTIPLIER_SNAP;
        let agility_difficulty = shared.agility * SKILL_MULTIPLIER_AGILITY;
        let flow_difficulty = eval::flow_aim(o, current, self.include_sliders, shared) * SKILL_MULTIPLIER_FLOW;

        let mut total_difficulty = self.calculate_total_value(snap_difficulty, agility_difficulty, flow_difficulty);

        if let Some(strength) = self.mods.magnetised {
            total_difficulty *= 1.0 - f64::from(strength);
        }

        total_difficulty *= 0.985 + powi(mmax(0.0, o.d[current].overall_difficulty()), 2) / 4000.0;

        total_difficulty
    }

    fn calculate_total_value(&self, mut snap_difficulty: f64, agility_difficulty: f64, mut flow_difficulty: f64) -> f64 {
        const SKILL_MULTIPLIER_TOTAL: f64 = 1.12;
        const COMBINED_SNAP_NORM_EXPONENT: f64 = 1.2;

        // We compare flow to combined snap and agility because snap by itself doesn't have enough difficulty to be above flow on streams
        let mut combined_snap_difficulty = norm(COMBINED_SNAP_NORM_EXPONENT, &[snap_difficulty, agility_difficulty]);

        let p_snap = Self::calculate_snap_flow_probability(flow_difficulty / combined_snap_difficulty);
        let p_flow = 1.0 - p_snap;

        if self.mods.touch_device {
            // we don't adjust agility here since agility represents TD difficulty in a decent enough way
            snap_difficulty = pow(snap_difficulty, 0.89);
            combined_snap_difficulty = norm(COMBINED_SNAP_NORM_EXPONENT, &[snap_difficulty, agility_difficulty]);
        }

        if self.mods.relax {
            combined_snap_difficulty *= 0.75;
            flow_difficulty *= 0.6;
        }

        let total_difficulty = combined_snap_difficulty * p_snap + flow_difficulty * p_flow;

        total_difficulty * SKILL_MULTIPLIER_TOTAL
    }

    /// A function that turns the ratio of snap : flow into the probability of snapping/flowing.
    fn calculate_snap_flow_probability(ratio: f64) -> f64 {
        const K: f64 = 7.27;

        if ratio == 0.0 {
            return 0.0;
        }
        if ratio.is_nan() {
            return 1.0;
        }

        logistic_exp(-K * ratio.ln())
    }

    /// lazer: Skill.Process + VariableLengthStrainSkill.ProcessInternal
    pub fn process(&mut self, o: &Objects, current: usize, shared: &eval::AimShared) {
        let sliders = self.slider_strains.len();
        let v = self.process_internal(o, current, shared);
        self.slider_flags.push(self.slider_strains.len() > sliders);
        self.object_difficulties.push(v);
    }

    fn process_internal(&mut self, o: &Objects, current: usize, shared: &eval::AimShared) -> f64 {
        let cur_start = o.d[current].start_time;

        // If we're on the first object, set up the first section to end `MaxSectionLength` after it.
        if current == 0 {
            self.value_cache = None;
            self.current_section_begin = cur_start;
            self.current_section_end = self.current_section_begin + self.max_section_length as f64;

            // No work is required for first object after calculating difficulty
            self.current_section_peak = self.strain_value_at(o, current, shared);
            return self.current_section_peak;
        }

        self.backfill_peaks(o, current);

        let current_strain = self.strain_value_at(o, current, shared);

        // If the current strain is larger than the current peak, begin a new peak
        // Otherwise, add the current strain to the queue
        if current_strain > self.current_section_peak {
            // Clear the queue since none of the strains inside of it will be contributing to the difficulty.
            self.queued_strains.clear();

            // End the current section with the new peak
            self.save_current_peak(cur_start - self.current_section_begin);

            // Set up the new section to start at the current object with the current strain
            self.current_section_begin = cur_start;
            self.current_section_end = self.current_section_begin + self.max_section_length as f64;
            self.current_section_peak = current_strain;
        } else {
            // Empty the queue of smaller elements as they won't be relevant to difficulty
            while let Some(&(strain, _)) = self.queued_strains.last() {
                if strain < current_strain {
                    self.queued_strains.pop();
                } else {
                    break;
                }
            }

            self.queued_strains.push((current_strain, cur_start));
        }

        current_strain
    }

    fn backfill_peaks(&mut self, o: &Objects, current: usize) {
        let cur_start = o.d[current].start_time;
        while cur_start > self.current_section_end {
            // Save the current peak, marking the end of the section.
            self.save_current_peak(self.current_section_end - self.current_section_begin);
            self.current_section_begin = self.current_section_end;

            // If we have any strains queued, then we will use those until the object falls into the new section.
            if !self.queued_strains.is_empty() {
                let (strain, start_time) = self.queued_strains.remove(0);

                // We want the section to end `MaxSectionLength` after the strain we're using as an influence.
                self.current_section_end = start_time + self.max_section_length as f64;
                self.current_section_peak = self.calculate_initial_strain(o, self.current_section_begin, current);

                // Only use the queued strain if it contributes more difficulty.
                self.current_section_peak = mmax(self.current_section_peak, strain);
            } else {
                // We don't have any prior strains to take as a reference, so end the new section `MaxSectionLength` after it starts.
                self.current_section_end = self.current_section_begin + self.max_section_length as f64;
                self.current_section_peak = self.calculate_initial_strain(o, self.current_section_begin, current);
            }
        }
    }

    /// lazer: VariableLengthStrainSkill.saveCurrentPeak
    fn save_current_peak(&mut self, section_length: f64) {
        self.value_cache = None;
        if let Some(fp) = self.final_peak.take() {
            if let Some(pos) = self.strain_peaks.iter().position(|p| *p == fp) {
                self.strain_peaks.remove(pos);
            }
            if let Some(pos) = self.timed_peaks.iter().rposition(|(b, _, _)| *b == self.current_section_begin) {
                self.timed_peaks.remove(pos);
            }
        }

        let peak = StrainPeak::new(self.current_section_peak, section_length);
        self.timed_peaks.push((self.current_section_begin, peak.value, peak.section_length));

        add_in_place(&mut self.strain_peaks, peak);
        self.total_length += section_length;

        // Remove from the back of our strain peaks if there's any which are too deep to contribute to difficulty.
        while self.total_length > self.max_stored_length * self.max_section_length as f64 {
            let last = self.strain_peaks.pop().expect("the stored length is positive");
            self.total_length -= last.section_length;
        }
    }

    /// lazer: GetCurrentStrainPeaks (adds the unfinished section once).
    fn current_strain_peaks(&mut self) -> &[StrainPeak] {
        if self.final_peak.is_none() {
            let fp = StrainPeak::new(self.current_section_peak, self.current_section_end - self.current_section_begin);
            self.timed_peaks.push((self.current_section_begin, fp.value, fp.section_length));
            self.final_peak = Some(fp);
            add_in_place(&mut self.strain_peaks, fp);
        }
        &self.strain_peaks
    }

    /// lazer: VariableLengthStrainSkill.GetCurrentStrainPeaks, in time order (the stored list is sorted by value).
    pub fn timed_peaks(&mut self) -> &[(f64, f64, f64)] {
        self.current_strain_peaks();
        &self.timed_peaks
    }

    /// lazer: VariableLengthStrainSkill.CountTopWeightedStrains and Aim.CountTopWeightedSliders for one difficulty value, as `(strains, sliders)`.
    /// The slider strains are some of the object difficulties, so each term is made once.
    pub fn count_top_weighted(&mut self, difficulty_value: f64) -> (f64, f64) {
        if self.object_difficulties.is_empty() {
            return (0.0, 0.0);
        }

        // What would the top strain be if all strain values were identical
        let consistent_top_strain = difficulty_value * (1.0 - self.decay_weight);

        if consistent_top_strain == 0.0 {
            return (self.object_difficulties.len() as f64, 0.0);
        }

        // Use a weighted sum of all strains. Constants are arbitrary and give nice values
        let (all, sliders) = self.counts.sums(consistent_top_strain, &self.object_difficulties, &self.slider_flags, 0.88, 10.0, 1.1);
        (all, if self.slider_strains.is_empty() { 0.0 } else { sliders })
    }

    /// lazer: Aim.GetDifficultSliders
    pub fn get_difficult_sliders(&mut self) -> f64 {
        if self.slider_strains.is_empty() {
            return 0.0;
        }

        let max_slider_strain = self.slider_max;

        if max_slider_strain == 0.0 {
            return 0.0;
        }

        self.sliders.sums(max_slider_strain, &self.slider_strains, &[], 0.5, 12.0, 1.0).0
    }

    /// lazer: Aim.DifficultyValue. The value of the same peaks is kept until a peak is saved.
    pub fn difficulty_value(&mut self) -> f64 {
        // the unfinished section counts once (`GetCurrentStrainPeaks`)
        self.current_strain_peaks();
        if let Some(v) = self.value_cache {
            return v;
        }
        let v = self.compute_difficulty_value();
        self.value_cache = Some(v);
        v
    }

    fn compute_difficulty_value(&mut self) -> f64 {
        let mut scratch = std::mem::take(&mut self.scratch);

        // Fast path: if the expanded peaks (the highest ones until their section lengths reach 4000 ms) are the
        // same list as at the last full reduction, their pieces are the same sorted list, so only the merge with
        // the (changed) remaining peaks is redone. Most saved peaks land below the expanded ones. Anything else
        // takes the full reduction below and refreshes the snapshot.
        const REDUCED_SECTION_TIME: f64 = 4000.0;
        let positive = self.strain_peaks.partition_point(|p| p.value > 0.0);
        let mut cumulative = 0.0;
        let mut expanded_end = positive;
        let mut reaches = false;
        for (idx, peak) in self.strain_peaks[..positive].iter().enumerate() {
            cumulative += peak.section_length;
            if cumulative >= REDUCED_SECTION_TIME {
                expanded_end = idx + 1;
                reaches = true;
                break;
            }
        }
        let (decay_weight, max_section_length) = (self.decay_weight, self.max_section_length as f64);
        let difficulty = if reaches && self.prev_reduced_normal && self.prev_expanded.len() == expanded_end && self.prev_expanded[..] == self.strain_peaks[..expanded_end] {
            merged_decay_sum(&self.strain_peaks[expanded_end..positive], &self.prev_pieces, decay_weight, max_section_length)
        } else {
            let (peaks, skip_count) = self.reduced_strain_peaks(&mut scratch);
            if skip_count <= peaks {
                self.prev_expanded.clear();
                self.prev_expanded.extend_from_slice(&scratch[..skip_count]);
                self.prev_pieces.clear();
                self.prev_pieces.extend_from_slice(&scratch[peaks..]);
                self.prev_reduced_normal = true;
                merged_decay_sum(&scratch[skip_count..peaks], &scratch[peaks..], decay_weight, max_section_length)
            } else {
                self.prev_reduced_normal = false;
                merged_decay_sum(&scratch[skip_count..], &[], decay_weight, max_section_length)
            }
        };

        self.scratch = scratch;
        difficulty
    }

    /// lazer: Aim.getReducedStrainPeaks. `scratch` ends holding the positive peaks followed by the sorted 20 ms
    /// pieces of the highest ones (or, when the peaks run out first, the pieces of pieces sorted in place); the
    /// caller merges and sums them. Returns `(peaks, skip_count)`: the piece boundary and how many of the peaks
    /// were expanded into pieces.
    fn reduced_strain_peaks(&self, strains: &mut Vec<StrainPeak>) -> (usize, usize) {
        const REDUCED_SECTION_TIME: i32 = 4000;


        // Sections with 0 strain are excluded to avoid worst-case time complexity of the following sort. The peaks are
        // kept highest first, so the positive ones are a prefix and copy in one go.
        strains.clear();
        let positive = self.strain_peaks.partition_point(|p| p.value > 0.0);
        strains.extend_from_slice(&self.strain_peaks[..positive]);
        let peaks = strains.len();

        const CHUNK_SIZE: i32 = 20;
        let mut time = 0.0;
        let mut skip_count = 0usize;

        // We are reducing the highest strains first to account for extreme difficulty spikes
        // Strains are split into 20ms chunks to try to mitigate inconsistencies caused by reducing strains
        let factors = reduction_table();
        while strains.len() > skip_count && time < REDUCED_SECTION_TIME as f64 {
            let strain = strains[skip_count];

            let mut added_time = 0.0;
            while added_time < strain.section_length {
                // intentionally add at end and sort afterwards, should be cheaper.
                // `time` and `added_time` are whole milliseconds (`StrainPeak::new` rounds section lengths, chunks are
                // 20 ms), so the factor is the table entry at that offset; the piece's section length is a whole number
                // of milliseconds too, so building the peak directly is the same bits as `StrainPeak::new`'s rounding.
                let offset = time + added_time;
                let chunk = mmin(CHUNK_SIZE as f64, strain.section_length - added_time);
                strains.push(StrainPeak { value: strain.value * factors[(offset as usize).min(factors.len() - 1)], section_length: chunk });
                added_time += CHUNK_SIZE as f64;
            }

            time += strain.section_length;
            skip_count += 1;
        }

        // `OrderByDescending(p => p.Value)` is stable. The peaks left are in order already, so only the pieces are sorted
        // and the two lists merged, a peak first when the values are equal. The pieces sort is unstable: it is the hot
        // path (a stable sort allocates a scratch buffer on every call), and the order of pieces with equal values does
        // not matter beyond rounding, since a run of equal values contributes `value * (decay at its start - decay at
        // its end)` however its pieces are ordered inside the run. (Pieces of pieces, when the peaks run out before the
        // reduced time does, take the plain sort.)
        if skip_count <= peaks {
            // Every value here is `> 0` (peaks are filtered to positive strains and factors are in (0, 1]), so descending by
            // bit pattern is descending by value, and sorting by the key extracted per comparison beats comparing floats.
            strains[peaks..].sort_unstable_by_key(|p| std::cmp::Reverse(p.value.to_bits()));
        } else {
            strains[skip_count..].sort_unstable_by_key(|p| std::cmp::Reverse(p.value.to_bits()));
        }
        (peaks, skip_count)
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Harmonic skills (Speed, Reading)
// ---------------------------------------------------------------------------------------------------------------------

/// lazer: HarmonicSkill.CountTopWeightedObjectDifficulties up to its sum: `consistent_top_object`, or `None` when the count is 0.
fn consistent_top_object(object_difficulties: &[f64], object_weight_sum: f64, difficulty_value: f64) -> Option<f64> {
    if object_difficulties.is_empty() || object_weight_sum == 0.0 {
        return None;
    }

    // What would the top difficulty be if all object difficulties were identical
    let consistent_top_object = difficulty_value / object_weight_sum;

    (consistent_top_object != 0.0).then_some(consistent_top_object)
}

pub struct Speed {
    mods: SkillMods,
    pub object_difficulties: Vec<f64>,
    slider_strains: Vec<f64>,
    /// Per object difficulty: it is also one of `slider_strains`.
    slider_flags: Vec<bool>,
    /// The highest object difficulty (`NEG_INFINITY` before one).
    max_strain: f64,
    harmonic: Harmonic,
    counts: TermCache,
    relevant: TermCache,
    object_weight_sum: f64,
    current_strain: f64,
}

impl Speed {
    const HARMONIC_SCALE: f64 = 20.0;
    const DECAY_EXPONENT: f64 = 0.9;

    pub fn new(mods: &DiffMods) -> Self {
        Self {
            mods: SkillMods::of(mods),
            object_difficulties: Vec::new(),
            slider_strains: Vec::new(),
            slider_flags: Vec::new(),
            max_strain: f64::NEG_INFINITY,
            harmonic: Harmonic::new(Self::HARMONIC_SCALE, Self::DECAY_EXPONENT),
            counts: TermCache::default(),
            relevant: TermCache::default(),
            object_weight_sum: 0.0,
            current_strain: 0.0,
        }
    }

    fn strain_decay(ms: f64) -> f64 {
        pow(0.3, ms / 1000.0)
    }

    fn record(&mut self, difficulty: f64, slider: bool) {
        if slider {
            self.slider_strains.push(difficulty);
        }
        self.slider_flags.push(slider);
        self.object_difficulties.push(difficulty);
        self.max_strain = mmax(self.max_strain, difficulty);
        self.harmonic.insert(difficulty);
    }

    pub fn process(&mut self, o: &Objects, current: usize) {
        const SKILL_MULTIPLIER: f64 = 1.16;

        if self.mods.relax {
            // lazer: `ObjectDifficultyOf` returns 0 (the difficulty is still recorded)
            self.record(0.0, false);
            return;
        }

        let decay = Self::strain_decay(o.d[current].adjusted_delta_time);

        let mut difficulty = eval::speed(o, current, decay);
        if self.mods.autopilot {
            difficulty *= 0.5;
        }

        self.current_strain *= decay;
        self.current_strain += difficulty * (1.0 - decay) * SKILL_MULTIPLIER;

        let current_rhythm = eval::rhythm(o, current);

        let total_strain = self.current_strain * current_rhythm;

        self.record(total_strain, o.base(current).as_slider().is_some());
    }

    /// lazer: HarmonicSkill.CountTopWeightedObjectDifficulties and Speed.CountTopWeightedSliders for one difficulty value, as
    /// `(objects, sliders)`: the slider strains are some of the object difficulties, so each term is made once.
    pub fn count_top_weighted(&mut self, difficulty_value: f64) -> (f64, f64) {
        let Some(consistent_top_object) = consistent_top_object(&self.object_difficulties, self.object_weight_sum, difficulty_value) else {
            return (0.0, 0.0);
        };
        let (all, sliders) = self.counts.sums(consistent_top_object, &self.object_difficulties, &self.slider_flags, 0.88, 10.0, 1.1);
        (all, if self.slider_strains.is_empty() { 0.0 } else { sliders })
    }

    pub fn difficulty_value(&mut self) -> f64 {
        let (v, w) = self.harmonic.value();
        self.object_weight_sum = w;
        v
    }

    /// lazer: Speed.RelevantObjectCount
    pub fn relevant_object_count(&mut self) -> f64 {
        if self.object_difficulties.is_empty() {
            return 0.0;
        }

        let max_strain = self.max_strain;

        if max_strain == 0.0 {
            return 0.0;
        }

        self.relevant.sums(max_strain, &self.object_difficulties, &[], 0.5, 12.0, 1.0).0
    }
}

pub struct Reading {
    mods: SkillMods,
    pub object_difficulties: Vec<f64>,
    /// The object difficulties above 0, in the order of the objects.
    positives: Vec<f64>,
    harmonic: Harmonic,
    /// `reduced_note_count` is final (an object came after `reduced_duration`): the transformed difficulties of the positives are kept
    /// sorted in `harmonic`, the first `scaled` of them.
    frozen: bool,
    scaled: usize,
    scratch: Vec<f64>,
    counts: TermCache,
    object_weight_sum: f64,
    has_hidden_mod: bool,
    current_strain: f64,
    reduced_note_count: f64,
    reduced_duration: Option<f64>,
}

impl Reading {
    const HARMONIC_SCALE: f64 = 1.0;
    const DECAY_EXPONENT: f64 = 0.9;

    /// `has_hidden_mod`: Hidden is on and its "only fade approach circles" setting is off.
    pub fn new(has_hidden_mod: bool, mods: &DiffMods) -> Self {
        Self {
            mods: SkillMods::of(mods),
            object_difficulties: Vec::new(),
            positives: Vec::new(),
            harmonic: Harmonic::new(Self::HARMONIC_SCALE, Self::DECAY_EXPONENT),
            frozen: false,
            scaled: 0,
            scratch: Vec::new(),
            counts: TermCache::default(),
            object_weight_sum: 0.0,
            has_hidden_mod,
            current_strain: 0.0,
            reduced_note_count: 0.0,
            reduced_duration: None,
        }
    }

    fn strain_decay(ms: f64) -> f64 {
        pow(0.8, ms / 1000.0)
    }

    pub fn process(&mut self, o: &Objects, current: usize) {
        const SKILL_MULTIPLIER: f64 = 2.5;
        const REDUCED_DIFFICULTY_DURATION: f64 = 60.0 * 1000.0;

        let decay = Self::strain_decay(o.d[current].delta_time);

        self.current_strain *= decay;
        self.current_strain += self.calculate_adjusted_difficulty(o, current, Self::strain_decay(o.d[current].adjusted_delta_time)) * (1.0 - decay) * SKILL_MULTIPLIER;

        // `current.StartTime` refers to the start time of the first object in the case that `reducedDuration` is yet to be set.
        let reduced_duration = *self.reduced_duration.get_or_insert(o.d[current].start_time + REDUCED_DIFFICULTY_DURATION);

        if o.d[current].start_time <= reduced_duration {
            self.reduced_note_count += 1.0;
        } else {
            // the objects come in order of time: no later one counts
            self.frozen = true;
        }

        self.object_difficulties.push(self.current_strain);
        if self.current_strain > 0.0 {
            self.positives.push(self.current_strain);
        }
    }

    fn calculate_adjusted_difficulty(&self, o: &Objects, current: usize, decay: f64) -> f64 {
        let mut difficulty = eval::reading(o, current, self.has_hidden_mod, decay);

        if self.mods.touch_device {
            difficulty = pow(difficulty, 0.89);
        }
        if let Some(strength) = self.mods.magnetised {
            difficulty *= 1.0 - f64::from(strength);
        }
        if self.mods.relax {
            difficulty *= 0.4;
        }
        if self.mods.autopilot {
            difficulty *= 0.1;
        }

        difficulty *= 0.825 + pow(mmax(0.0, o.d[current].overall_difficulty()), 2.2) / 1125.0;

        difficulty
    }

    /// lazer: Reading.GetTransformedDifficulties, for the positive difficulty at `index` among the positives.
    fn transform(reduced_note_count: f64, index: usize, difficulty: f64) -> f64 {
        const REDUCED_DIFFICULTY_BASE_LINE: f64 = 0.0; // Assume the first seconds are completely memorised

        if (index as f64) < reduced_note_count {
            let scale = lerp(1.0, 10.0, (index as f64 / reduced_note_count).clamp(0.0, 1.0)).log10();
            difficulty * lerp(REDUCED_DIFFICULTY_BASE_LINE, 1.0, scale)
        } else {
            difficulty
        }
    }

    /// lazer: Reading.DifficultyValue. While the count of reduced notes still grows every transformed difficulty changes with it, so the list is
    /// made again; after that each positive is transformed once, by its place among the positives, and kept in a sorted list.
    pub fn difficulty_value(&mut self) -> f64 {
        let (v, w) = if self.frozen {
            let positives = std::mem::take(&mut self.positives);
            let rnc = self.reduced_note_count;
            if self.scaled == 0 {
                let transformed = positives.iter().enumerate().map(|(i, &d)| Self::transform(rnc, i, d));
                self.harmonic.insert_many(transformed);
            } else {
                for (i, &d) in positives.iter().enumerate().skip(self.scaled) {
                    let t = Self::transform(rnc, i, d);
                    self.harmonic.insert(t);
                }
            }
            self.scaled = positives.len();
            self.positives = positives;
            self.harmonic.value()
        } else {
            let mut scratch = std::mem::take(&mut self.scratch);
            scratch.clear();
            let rnc = self.reduced_note_count;
            scratch.extend(self.positives.iter().enumerate().map(|(i, &d)| Self::transform(rnc, i, d)));
            scratch.sort_unstable_by(|a, b| compare_f64(*b, *a));
            // Objects with 0 difficulty are excluded
            scratch.retain(|&v| v > 0.0);
            let r = self.harmonic.value_of(&scratch);
            self.scratch = scratch;
            r
        };
        self.object_weight_sum = w;
        v
    }

    pub fn count_top_weighted_object_difficulties(&mut self, difficulty_value: f64) -> f64 {
        let Some(consistent_top_object) = consistent_top_object(&self.object_difficulties, self.object_weight_sum, difficulty_value) else {
            return 0.0;
        };
        self.counts.sums(consistent_top_object, &self.object_difficulties, &[], 1.15, 5.0, 1.1).0
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Flashlight (StrainSkill)
// ---------------------------------------------------------------------------------------------------------------------

pub struct Flashlight {
    mods: SkillMods,
    total_objects: usize,
    hidden: bool,
    hidden_fades_body: bool,
    current_strain: f64,
    // StrainSkill
    current_section_peak: f64,
    current_section_end: f64,
    strain_peaks: Vec<f64>,
    /// The finished sections added in order (the same sum as adding the list again each time).
    peaks_sum: f64,
}

impl Flashlight {
    const SECTION_LENGTH: i32 = 400;

    pub fn new(total_objects: usize, hidden: bool, hidden_fades_body: bool, mods: &DiffMods) -> Self {
        Self { mods: SkillMods::of(mods), total_objects, hidden, hidden_fades_body, current_strain: 0.0, current_section_peak: 0.0, current_section_end: 0.0, strain_peaks: Vec::new(), peaks_sum: 0.0 }
    }

    fn strain_decay(ms: f64) -> f64 {
        pow(0.15, ms / 1000.0)
    }

    fn calculate_initial_strain(&self, o: &Objects, time: f64, current: usize) -> f64 {
        self.current_strain * Self::strain_decay(time - o.d[current - 1].start_time)
    }

    /// lazer: Skill.Process + StrainSkill.ProcessInternal
    pub fn process(&mut self, o: &Objects, current: usize) {
        let section_length = Self::SECTION_LENGTH as f64;
        let start = o.d[current].start_time;

        // The first object doesn't generate a strain, so we begin with an incremented section end
        if current == 0 {
            self.current_section_end = (start / section_length).ceil() * section_length;
        }

        while start > self.current_section_end {
            self.strain_peaks.push(self.current_section_peak);
            self.peaks_sum += self.current_section_peak;
            // startNewSectionFrom
            self.current_section_peak = self.calculate_initial_strain(o, self.current_section_end, current);
            self.current_section_end += section_length;
        }

        let strain = self.strain_value_at(o, current);
        self.current_section_peak = mmax(strain, self.current_section_peak);
    }

    fn strain_value_at(&mut self, o: &Objects, current: usize) -> f64 {
        const SKILL_MULTIPLIER: f64 = 0.058;

        self.current_strain *= Self::strain_decay(o.d[current].delta_time);
        self.current_strain += self.calculate_adjusted_difficulty(o, current) * SKILL_MULTIPLIER;

        self.current_strain
    }

    fn calculate_adjusted_difficulty(&self, o: &Objects, current: usize) -> f64 {
        let mut difficulty = eval::flashlight(o, current, self.hidden, self.hidden_fades_body);

        if self.mods.touch_device {
            difficulty = pow(difficulty, 0.9);
        }
        if let Some(strength) = self.mods.magnetised {
            difficulty *= 1.0 - f64::from(strength);
        }
        if let Some(start_scale) = self.mods.deflate {
            difficulty *= reverse_lerp(f64::from(start_scale), 11.0, 1.0).clamp(0.1, 1.0);
        }
        if self.mods.relax {
            difficulty *= 0.7;
        }
        if self.mods.autopilot {
            difficulty *= 0.4;
        }

        difficulty *= 0.985 + powi(mmax(0.0, o.d[current].overall_difficulty()), 2) / 4000.0;

        difficulty
    }

    /// lazer: Flashlight.DifficultyValue
    pub fn difficulty_value(&self) -> f64 {
        // `GetCurrentStrainPeaks().Sum()`: the finished sections, then the current one
        let mut sum = self.peaks_sum;
        sum += self.current_section_peak;

        let total = self.total_objects as f64;
        // Account for shorter maps having a higher ratio of 0 combo/100 combo flashlight radius.
        sum *= 0.7 + 0.1 * mmin(1.0, total / 200.0) + (if self.total_objects > 200 { 0.2 * mmin(1.0, (total - 200.0) / 200.0) } else { 0.0 });

        sum
    }
}

/// The skills' sums as they were before they were made incremental (full recomputation from the recorded values): the tests compare the
/// incremental ones with them within the golden 1e-12 rounding bound.
#[cfg(test)]
pub mod reference {
    use super::*;

    impl Aim {
    /// lazer: VariableLengthStrainSkill.CountTopWeightedStrains
    pub fn ref_count_top_weighted_strains(&self, difficulty_value: f64) -> f64 {
        if self.object_difficulties.is_empty() {
            return 0.0;
        }

        // What would the top strain be if all strain values were identical
        let consistent_top_strain = difficulty_value * (1.0 - self.decay_weight);

        if consistent_top_strain == 0.0 {
            return self.object_difficulties.len() as f64;
        }

        // Use a weighted sum of all strains. Constants are arbitrary and give nice values
        let mut sum = 0.0;
        for &s in &self.object_difficulties {
            sum += logistic(s / consistent_top_strain, 0.88, 10.0, 1.1);
        }
        sum
    }

    /// lazer: Aim.CountTopWeightedSliders
    pub fn ref_count_top_weighted_sliders(&self, difficulty_value: f64) -> f64 {
        if self.slider_strains.is_empty() {
            return 0.0;
        }
        // What would the top strain be if all strain values were identical
        let consistent_top_strain = difficulty_value * (1.0 - self.decay_weight);
        if consistent_top_strain == 0.0 {
            return 0.0;
        }
        let mut sum = 0.0;
        for &s in &self.slider_strains {
            sum += logistic(s / consistent_top_strain, 0.88, 10.0, 1.1);
        }
        sum
    }

    /// lazer: Aim.GetDifficultSliders
    pub fn ref_get_difficult_sliders(&self) -> f64 {
        if self.slider_strains.is_empty() {
            return 0.0;
        }

        let max_slider_strain = self.slider_strains.iter().copied().fold(f64::NEG_INFINITY, mmax);

        if max_slider_strain == 0.0 {
            return 0.0;
        }

        let mut sum = 0.0;
        for &s in &self.slider_strains {
            sum += logistic(s / max_slider_strain, 0.5, 12.0, 1.0);
        }
        sum
    }

    /// lazer: Aim.DifficultyValue
    pub fn ref_difficulty_value(&mut self) -> f64 {
        let mut difficulty = 0.0;
        let mut time = 0.0;

        let strains = self.ref_reduced_strain_peaks();
        let (decay_weight, max_section_length) = (self.decay_weight, self.max_section_length as f64);

        // Difficulty is a continuous weighted sum of the sorted strains
        for strain in strains {
            // See the comment in lazer's Aim.DifficultyValue for why the weight is this integral of `DecayWeight^x`.
            let start_time = time;
            let end_time = time + strain.section_length / max_section_length;

            let weight = pow(decay_weight, start_time) - pow(decay_weight, end_time);

            difficulty += strain.value * weight;
            time = end_time;
        }

        difficulty / (1.0 - decay_weight)
    }

    /// `ref_difficulty_value` of a fresh aim skill holding exactly `peaks` (value, section length), as the
    /// calculator's own stored peaks hold them: inserted in order, so the sorted list is the calculator's.
    pub fn ref_difficulty_value_of_peaks(peaks: &[(f64, f64)]) -> f64 {
        let mut aim = Aim::new(true, &DiffMods::NONE);
        for &(value, section_length) in peaks {
            add_in_place(&mut aim.strain_peaks, StrainPeak::new(value, section_length));
        }
        aim.ref_difficulty_value()
    }

    /// lazer: Aim.getReducedStrainPeaks. A sorted list of strain peaks with the highest values reduced.
    fn ref_reduced_strain_peaks(&mut self) -> Vec<StrainPeak> {
        const REDUCED_SECTION_TIME: i32 = 4000;
        const REDUCED_STRAIN_BASELINE: f64 = 0.727;

        // Sections with 0 strain are excluded to avoid worst-case time complexity of the following sort.
        let mut strains: Vec<StrainPeak> = self.current_strain_peaks().iter().copied().filter(|p| p.value > 0.0).collect();

        const CHUNK_SIZE: i32 = 20;
        let mut time = 0.0;
        let mut skip_count = 0usize;

        // We are reducing the highest strains first to account for extreme difficulty spikes
        // Strains are split into 20ms chunks to try to mitigate inconsistencies caused by reducing strains
        while strains.len() > skip_count && time < REDUCED_SECTION_TIME as f64 {
            let strain = strains[skip_count];

            let mut added_time = 0.0;
            while added_time < strain.section_length {
                let scale = lerp(1.0, 10.0, ((time + added_time) / REDUCED_SECTION_TIME as f64).clamp(0.0, 1.0)).log10();

                // intentionally add at end and sort afterwards, should be cheaper.
                strains.push(StrainPeak::new(
                    strain.value * lerp(REDUCED_STRAIN_BASELINE, 1.0, scale),
                    mmin(CHUNK_SIZE as f64, strain.section_length - added_time),
                ));
                added_time += CHUNK_SIZE as f64;
            }

            time += strain.section_length;
            skip_count += 1;
        }

        let mut rest: Vec<StrainPeak> = strains.split_off(skip_count);
        // `OrderByDescending(p => p.Value)`: stable
        rest.sort_by(|a, b| compare_f64(b.value, a.value));
        rest
    }
    }


    impl Speed {
        pub fn ref_difficulty_value(&mut self) -> f64 {
            let (v, w) = harmonic_difficulty_value(&self.object_difficulties, Self::HARMONIC_SCALE, Self::DECAY_EXPONENT);
            self.object_weight_sum = w;
            v
        }

        /// The harmonic difficulty value (lazer: Speed.DifficultyValue) of the given object strains.
        pub fn ref_difficulty_value_of_objects(objects: &[f64]) -> f64 {
            harmonic_difficulty_value(objects, Self::HARMONIC_SCALE, Self::DECAY_EXPONENT).0
        }

        pub fn ref_count_top_weighted_object_difficulties(&self, difficulty_value: f64) -> f64 {
            count_top_weighted(&self.object_difficulties, self.object_weight_sum, difficulty_value, 0.88, 10.0)
        }

        pub fn ref_count_top_weighted_sliders(&self, difficulty_value: f64) -> f64 {
            if self.slider_strains.is_empty() || self.object_weight_sum == 0.0 {
                return 0.0;
            }
            // What would the top note be if all note values were identical
            let consistent_top_object = difficulty_value / self.object_weight_sum;
            if consistent_top_object == 0.0 {
                return 0.0;
            }
            let mut sum = 0.0;
            for &s in &self.slider_strains {
                sum += logistic(s / consistent_top_object, 0.88, 10.0, 1.1);
            }
            sum
        }

        pub fn ref_relevant_object_count(&self) -> f64 {
            if self.object_difficulties.is_empty() {
                return 0.0;
            }

            let max_strain = self.object_difficulties.iter().copied().fold(f64::NEG_INFINITY, mmax);

            if max_strain == 0.0 {
                return 0.0;
            }

            let mut sum = 0.0;
            for &s in &self.object_difficulties {
                sum += logistic(s / max_strain, 0.5, 12.0, 1.0);
            }
            sum
        }
    }

    impl Reading {
        /// lazer: Reading.GetTransformedDifficulties
        fn ref_transformed_difficulties(&self) -> Vec<f64> {
            let mut difficulties: Vec<f64> = self.object_difficulties.iter().copied().filter(|&v| v > 0.0).collect();

            const REDUCED_DIFFICULTY_BASE_LINE: f64 = 0.0; // Assume the first seconds are completely memorised

            let mut i = 0usize;
            while (i as f64) < mmin(difficulties.len() as f64, self.reduced_note_count) {
                let scale = lerp(1.0, 10.0, (i as f64 / self.reduced_note_count).clamp(0.0, 1.0)).log10();
                difficulties[i] *= lerp(REDUCED_DIFFICULTY_BASE_LINE, 1.0, scale);
                i += 1;
            }

            difficulties
        }

        pub fn ref_difficulty_value(&mut self) -> f64 {
            let transformed = self.ref_transformed_difficulties();
            let (v, w) = harmonic_difficulty_value(&transformed, Self::HARMONIC_SCALE, Self::DECAY_EXPONENT);
            self.object_weight_sum = w;
            v
        }

        pub fn ref_count_top_weighted_object_difficulties(&self, difficulty_value: f64) -> f64 {
            count_top_weighted(&self.object_difficulties, self.object_weight_sum, difficulty_value, 1.15, 5.0)
        }
    }

    impl Flashlight {
        pub fn ref_difficulty_value(&self) -> f64 {
            // `GetCurrentStrainPeaks().Sum()`: the finished sections, then the current one
            let mut sum = 0.0;
            for &p in &self.strain_peaks {
                sum += p;
            }
            sum += self.current_section_peak;

            let total = self.total_objects as f64;
            sum *= 0.7 + 0.1 * mmin(1.0, total / 200.0) + (if self.total_objects > 200 { 0.2 * mmin(1.0, (total - 200.0) / 200.0) } else { 0.0 });

            sum
        }
    }

/// lazer: HarmonicSkill.DifficultyValue. Returns the difficulty and the sum of the object weights.
fn harmonic_difficulty_value(difficulties: &[f64], harmonic_scale: f64, decay_exponent: f64) -> (f64, f64) {
    let mut object_weight_sum = 0.0;
    if difficulties.is_empty() {
        return (0.0, object_weight_sum);
    }

    let mut difficulty = 0.0;

    // Objects with 0 difficulty are excluded to avoid worst-case time complexity of the following sort.
    let mut sorted: Vec<f64> = difficulties.to_vec();
    sorted.sort_by(|a, b| compare_f64(*b, *a));
    for (index, obj) in sorted.into_iter().filter(|&v| v > 0.0).enumerate() {
        // Use a harmonic sum that considers each object of the map according to a predefined weight.
        let weight = (1.0 + (harmonic_scale / (1.0 + index as f64))) / (pow(index as f64, decay_exponent) + 1.0 + (harmonic_scale / (1.0 + index as f64)));

        object_weight_sum += weight;

        difficulty += obj * weight;
    }

    (difficulty, object_weight_sum)
}

/// lazer: HarmonicSkill.CountTopWeightedObjectDifficulties (the Speed version; Reading has its own constants below).
fn count_top_weighted(object_difficulties: &[f64], object_weight_sum: f64, difficulty_value: f64, midpoint: f64, multiplier: f64) -> f64 {
    if object_difficulties.is_empty() {
        return 0.0;
    }
    if object_weight_sum == 0.0 {
        return 0.0;
    }

    // What would the top difficulty be if all object difficulties were identical
    let consistent_top_object = difficulty_value / object_weight_sum;

    if consistent_top_object == 0.0 {
        return 0.0;
    }

    let mut sum = 0.0;
    for &d in object_difficulties {
        sum += logistic(d / consistent_top_object, midpoint, multiplier, 1.1);
    }
    sum
}
}

#[cfg(all(test, any(target_arch = "x86_64", target_arch = "aarch64")))]
#[test]
fn differential_simd_logistic_lanes_match_scalar_bits() {
    #[cfg(target_arch = "x86_64")]
    if !(std::is_x86_feature_detected!("avx2") && std::is_x86_feature_detected!("fma")) {
        return;
    }
    #[cfg(target_arch = "x86_64")]
    use logistic_chunks_avx as kernel;
    #[cfg(target_arch = "aarch64")]
    use logistic_chunks_neon as kernel;

    let values: Vec<_> = (0..257).map(|i| ((i * 139) % 257) as f64 / 13.0).collect();
    let flags: Vec<_> = (0..values.len()).map(|i| i % 3 == 0).collect();
    for len in [4, 5, 6, 7, 28, 79, 256, 257] {
        for mask in [&flags[..len], &[][..]] {
            let (mut all, mut subset) = ([0.0; 4], [0.0; 4]);
            // SAFETY: checked AVX2/FMA above or baseline NEON. Start is aligned and mask is empty or covers every lane.
            let end = unsafe { kernel(&values[..len], mask, 15.0, 4.5, 1.1, 0, &mut all, &mut subset) };
            assert_eq!(end, len / 4 * 4);
            let (mut full, mut selected) = ([0.0; 4], [0.0; 4]);
            for i in 0..end {
                add_lane(&mut full, &mut selected, i, logistic_term(values[i], 15.0, 4.5, 1.1), !mask.is_empty() && mask[i]);
            }
            assert_eq!(all.map(f64::to_bits), full.map(f64::to_bits));
            assert_eq!(subset.map(f64::to_bits), selected.map(f64::to_bits));
        }
    }
}
