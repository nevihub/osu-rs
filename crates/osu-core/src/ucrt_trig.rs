//! lazer: .NET MathF.Sin / MathF.Cos / MathF.Atan2 on Windows (UCRT sinf, cosf, atan2f), ported from AMD AOCL-LibM.
//!
//! `sinf`, `cosf` and `atan2f` returning exactly the bits the Windows Universal CRT
//! (UCRT, `ucrtbase.dll`) returns on its x64 FMA3 code path, on every platform.
//!
//! On Windows the game still calls the OS functions (see `generate.rs`). Off Windows,
//! lazer's Random/Target Practice object generation must reproduce those bits to the
//! last bit: every open-source libm (glibc, musl, and `libm`-crate `f64` casts) is
//! correctly rounded where UCRT is 1 ulp away from correctly rounded, which moved
//! generated positions by about 1e-3 px and failed the golden tests.
//!
//! Ported from AMD AOCL-LibM (`amd/aocl-libm-ose`), whose scalar FMA3 kernels are
//! (in structure, constants and operation order) the implementations UCRT ships:
//! - `sinf`/`cosf`: `src/isa/avx2/gas/sinf_fma3.S`, `cosf_fma3.S` and the macros
//!   `sin_piby4_sf_fma3`, `cos_piby4_sf_fma3`, `range_e_5_sf_fma3` and
//!   `call_remainder_piby2_f` in `src/isa/avx2/include/trig_func.h`.
//! - `atan2f`: `src/ref/atan2f.c`.
//!
//! All arithmetic is `f64` exactly as in those sources. A fused multiply-add is used
//! only where the original uses one (`mul_add`); every other operation rounds once,
//! so this file must not rely on FP contraction (Rust never contracts `a * b + c`
//! into an FMA on its own).
//!
//! Verified bit-for-bit against UCRT answers recorded on Windows
//! (`ucrt_sincos.bin`: 2,590,843 rows; `ucrt_atan2.bin`: 1,500,000 rows; the
//! `#[cfg(test)]` tests at the bottom of this file check both the recorded vectors
//! when present and a small embedded sample everywhere).
//!
//! Licence (AMD AOCL-LibM, BSD-3-Clause; required because the ported constants and
//! algorithm steps are AMD's):
//!
//! Copyright (C) 2008-2022 Advanced Micro Devices, Inc. All rights reserved.
//! Copyright (C) 2008-2026 Advanced Micro Devices, Inc. All rights reserved.
//!
//! Redistribution and use in source and binary forms, with or without modification,
//! are permitted provided that the following conditions are met:
//! 1. Redistributions of source code must retain the above copyright notice,
//!    this list of conditions and the following disclaimer.
//! 2. Redistributions in binary form must reproduce the above copyright notice,
//!    this list of conditions and the following disclaimer in the documentation
//!    and/or other materials provided with the distribution.
//! 3. Neither the name of the copyright holder nor the names of its contributors
//!    may be used to endorse or promote products derived from this software without
//!    specific prior written permission.
//!
//! THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND
//! ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE IMPLIED
//! WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE DISCLAIMED.
//! IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT,
//! INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING,
//! BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA,
//! OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
//! WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE)
//! ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE
//! POSSIBILITY OF SUCH DAMAGE.

/// Indefinite quiet NaN (`0xffc00000`), the x64 result for `sinf(±inf)`/`cosf(±inf)`.
const INDEF_NAN_F32: u32 = 0xffc0_0000;
const QUIET_NAN_F32: u32 = 0x0040_0000;

// sinf_fma3.S early-exit thresholds, as f64 bit patterns of |x| (doubles compare the
// same way as the assembly's signed integer compares on the sign-cleared bits).
const MASK_PI_BY_4: u64 = 0x3fe9_21fb_5444_2d18;
const MASK_2_M7: u64 = 0x3f80_0000_0000_0000;
const MASK_2_M13: u64 = 0x3f20_0000_0000_0000;
/// `0x415312d000000000` = 5,000,000.0: Cody-Waite vs Payne-Hanek cut.
const E5_BITS: u64 = 0x4153_12d0_0000_0000;

// Polynomial coefficients (.L_Sin / .L_Cos in trig_func.h).
const SIN_S1: f64 = f64::from_bits(0xbfc5_5555_5555_5555);
const SIN_S2: f64 = f64::from_bits(0x3f81_1111_1111_0bb3);
const SIN_S3: f64 = f64::from_bits(0xbf2a_01a0_19e8_3e5c);
const SIN_S4: f64 = f64::from_bits(0x3ec7_1de3_796c_de01);
const COS_C1: f64 = f64::from_bits(0x3fa5_5555_5555_5555);
const COS_C2: f64 = f64::from_bits(0xbf56_c16c_16c1_6967);
const COS_C3: f64 = f64::from_bits(0x3efa_01a0_19f4_ec91);
const COS_C4: f64 = f64::from_bits(0xbe92_7e4f_a17f_667b);
const POINT_166: f64 = f64::from_bits(0x3fc5_5555_5555_5555); // 1/6
const TWO_BY_PI: f64 = f64::from_bits(0x3fe4_5f30_6dc9_c883);
const PI_BY_2_HEAD: f64 = f64::from_bits(0x3ff9_21fb_5440_0000);
const PI_BY_2_1TAIL: f64 = f64::from_bits(0x3dd0_b461_1a62_6331);
const PI_BY_2_LEAD: f64 = f64::from_bits(0x3ff9_21fb_5444_2d18);

// 2/pi bit stream (.L__Pibits in trig_func.h), used by Payne-Hanek reduction.
const PI_BITS: &[u8] = &[
    224, 241, 27, 193, 12, 88, 33, 116, 53, 126, 196, 126, 237, 175, 169, 75, 74, 41, 222, 231, 28,
    244, 236, 197, 151, 175, 31, 235, 158, 212, 181, 168, 127, 121, 154, 253, 24, 61, 221, 38, 44,
    159, 60, 251, 217, 180, 125, 180, 41, 104, 45, 70, 188, 188, 63, 96, 22, 120, 255, 95, 226,
    127, 236, 160, 228, 247, 46, 126, 17, 114, 210, 231, 76, 13, 230, 88, 71, 230, 4, 249, 125,
    209, 154, 192, 113, 166, 19, 18, 237, 186, 212, 215, 8, 162, 251, 156, 166, 196, 114, 172, 119,
    248, 115, 72, 70, 39, 168, 187, 36, 25, 128, 75, 55, 9, 233, 184, 145, 220, 134, 21, 239, 122,
    175, 142, 69, 249, 7, 65, 14, 241, 100, 86, 138, 109, 3, 119, 211, 212, 71, 95, 157, 240, 167,
    84, 16, 57, 185, 13, 230, 139, 2, 0, 0, 0, 0, 0, 0, 0,
];

// atan2f (ref/atan2f.c) constants.
const PI_D: f64 = f64::from_bits(0x4009_21fb_5444_2d18);
const PI_BY_2_D: f64 = f64::from_bits(0x3ff9_21fb_5444_2d18);
const PI_BY_4_D: f64 = f64::from_bits(0x3fe9_21fb_5444_2d18);
const THREE_PI_BY_4_D: f64 = f64::from_bits(0x4002_d97c_7f33_21d2);
// Polynomial coefficients from ref/atan2f.c, as bits (the C decimal literals
// 0.33333333333224095522, 0.33333333333333170500, 0.19999999999393223405 and
// 0.14285713561807169030 round to exactly these doubles).
const ATAN_C_GENERAL: f64 = f64::from_bits(0x3fd5_5555_5555_0877);
const ATAN_D0: f64 = f64::from_bits(0x3fd5_5555_5555_5538);
const ATAN_D1: f64 = f64::from_bits(0x3fc9_9999_9996_43a3);
const ATAN_D2: f64 = f64::from_bits(0x3fc2_4924_82bd_6be1);

/// atan(j/256) for j = 16..=256 as f64 bits (table in ref/atan2f.c).
const ATAN_JBY256: [u64; 241] = [
    0x3faff55bb72cfde9,
    0x3fb0f99ea71d52a6,
    0x3fb1f86dbf082d58,
    0x3fb2f719318a4a9a,
    0x3fb3f59f0e7c559d,
    0x3fb4f3fd677292fb,
    0x3fb5f2324fd2d7b2,
    0x3fb6f03bdcea4b0c,
    0x3fb7ee182602f10e,
    0x3fb8ebc54478fb28,
    0x3fb9e94153cfdcf1,
    0x3fbae68a71c722b8,
    0x3fbbe39ebe6f07c3,
    0x3fbce07c5c3cca32,
    0x3fbddd21701eba6e,
    0x3fbed98c2190043a,
    0x3fbfd5ba9aac2f6d,
    0x3fc068d584212b3d,
    0x3fc0e6adccf40881,
    0x3fc1646541060850,
    0x3fc1e1fafb043726,
    0x3fc25f6e171a535c,
    0x3fc2dcbdb2fba1ff,
    0x3fc359e8edeb99a3,
    0x3fc3d6eee8c6626c,
    0x3fc453cec6092a9e,
    0x3fc4d087a9da4f17,
    0x3fc54d18ba11570a,
    0x3fc5c9811e3ec269,
    0x3fc645bfffb3aa73,
    0x3fc6c1d4898933d8,
    0x3fc73dbde8a7d201,
    0x3fc7b97b4bce5b02,
    0x3fc8350be398ebc7,
    0x3fc8b06ee2879c28,
    0x3fc92ba37d050271,
    0x3fc9a6a8e96c8626,
    0x3fca217e601081a5,
    0x3fca9c231b403279,
    0x3fcb1696574d780b,
    0x3fcb90d7529260a2,
    0x3fcc0ae54d768466,
    0x3fcc84bf8a742e6d,
    0x3fccfe654e1d5395,
    0x3fcd77d5df205736,
    0x3fcdf110864c9d9d,
    0x3fce6a148e96ec4d,
    0x3fcee2e1451d980c,
    0x3fcf5b75f92c80dd,
    0x3fcfd3d1fc40dbe4,
    0x3fd025fa510665b5,
    0x3fd061eea03d6290,
    0x3fd09dc597d86362,
    0x3fd0d97ee509acb3,
    0x3fd1151a362431c9,
    0x3fd150973a9ce546,
    0x3fd18bf5a30bf178,
    0x3fd1c735212dd883,
    0x3fd2025567e47c95,
    0x3fd23d562b381041,
    0x3fd278372057ef45,
    0x3fd2b2f7fd9b5fe2,
    0x3fd2ed987a823cfe,
    0x3fd328184fb58951,
    0x3fd362773707ebcb,
    0x3fd39cb4eb76157b,
    0x3fd3d6d129271134,
    0x3fd410cbad6c7d32,
    0x3fd44aa436c2af09,
    0x3fd4845a84d0c21b,
    0x3fd4bdee586890e6,
    0x3fd4f75f73869978,
    0x3fd530ad9951cd49,
    0x3fd569d88e1b4cd7,
    0x3fd5a2e0175e0f4e,
    0x3fd5dbc3fbbe768d,
    0x3fd614840309cfe1,
    0x3fd64d1ff635c1c5,
    0x3fd685979f5fa6fd,
    0x3fd6bdeac9cbd76c,
    0x3fd6f61941e4def0,
    0x3fd72e22d53aa2a9,
    0x3fd7660752817501,
    0x3fd79dc6899118d1,
    0x3fd7d5604b63b3f7,
    0x3fd80cd46a14b1d0,
    0x3fd84422b8df95d7,
    0x3fd87b4b0c1ebedb,
    0x3fd8b24d394a1b25,
    0x3fd8e92916f5cde8,
    0x3fd91fde7cd0c662,
    0x3fd9566d43a34907,
    0x3fd98cd5454d6b18,
    0x3fd9c3165cc58107,
    0x3fd9f93066168001,
    0x3fda2f233e5e530b,
    0x3fda64eec3cc23fc,
    0x3fda9a92d59e98cf,
    0x3fdad00f5422058b,
    0x3fdb056420ae9343,
    0x3fdb3a911da65c6c,
    0x3fdb6f962e737efb,
    0x3fdba473378624a5,
    0x3fdbd9281e528191,
    0x3fdc0db4c94ec9ef,
    0x3fdc42191ff11eb6,
    0x3fdc76550aad71f8,
    0x3fdcaa6872f3631b,
    0x3fdcde53432c1350,
    0x3fdd121566b7f2ad,
    0x3fdd45aec9ec862b,
    0x3fdd791f5a1226f4,
    0x3fddac670561bb4f,
    0x3fdddf85bb026974,
    0x3fde127b6b0744af,
    0x3fde4548066cf51a,
    0x3fde77eb7f175a34,
    0x3fdeaa65c7cf28c4,
    0x3fdedcb6d43f8434,
    0x3fdf0ede98f393cf,
    0x3fdf40dd0b541417,
    0x3fdf72b221a4e495,
    0x3fdfa45dd3029258,
    0x3fdfd5e0175fdf83,
    0x3fe0039c73c1a40b,
    0x3fe01c341e82422d,
    0x3fe034b709250488,
    0x3fe04d25314342e5,
    0x3fe0657e94db30cf,
    0x3fe07dc3324e9b38,
    0x3fe095f30861a58f,
    0x3fe0ae0e1639866c,
    0x3fe0c6145b5b43da,
    0x3fe0de05d7aa6f7c,
    0x3fe0f5e28b67e295,
    0x3fe10daa77307a0d,
    0x3fe1255d9bfbd2a8,
    0x3fe13cfbfb1b056e,
    0x3fe1548596376469,
    0x3fe16bfa6f5137e1,
    0x3fe1835a88be7c13,
    0x3fe19aa5e5299f99,
    0x3fe1b1dc87904284,
    0x3fe1c8fe7341f64f,
    0x3fe1e00babdefeb3,
    0x3fe1f7043557138a,
    0x3fe20de813e823b1,
    0x3fe224b74c1d192a,
    0x3fe23b71e2cc9e6a,
    0x3fe25217dd17e501,
    0x3fe268a940696da6,
    0x3fe27f261273d1b3,
    0x3fe2958e59308e30,
    0x3fe2abe21aded073,
    0x3fe2c2215e024465,
    0x3fe2d84c2961e48b,
    0x3fe2ee628406cbca,
    0x3fe30464753b090a,
    0x3fe31a52048874be,
    0x3fe3302b39b78856,
    0x3fe345f01cce37bb,
    0x3fe35ba0b60eccce,
    0x3fe3713d0df6c503,
    0x3fe386c52d3db11e,
    0x3fe39c391cd41719,
    0x3fe3b198e5e2564a,
    0x3fe3c6e491c78dc4,
    0x3fe3dc1c2a188504,
    0x3fe3f13fb89e96f4,
    0x3fe4064f47569f48,
    0x3fe41b4ae06fea41,
    0x3fe430328e4b26d5,
    0x3fe445065b795b55,
    0x3fe459c652badc7f,
    0x3fe46e727efe4715,
    0x3fe4830aeb5f7bfd,
    0x3fe4978fa3269ee1,
    0x3fe4ac00b1c71762,
    0x3fe4c05e22de94e4,
    0x3fe4d4a8023414e8,
    0x3fe4e8de5bb6ec04,
    0x3fe4fd013b7dd17e,
    0x3fe51110adc5ed81,
    0x3fe5250cbef1e9fa,
    0x3fe538f57b89061e,
    0x3fe54ccaf0362c8f,
    0x3fe5608d29c70c34,
    0x3fe5743c352b33b9,
    0x3fe587d81f732fba,
    0x3fe59b60f5cfab9d,
    0x3fe5aed6c5909517,
    0x3fe5c2399c244260,
    0x3fe5d58987169b18,
    0x3fe5e8c6941043cf,
    0x3fe5fbf0d0d5cc49,
    0x3fe60f084b46e05e,
    0x3fe6220d115d7b8d,
    0x3fe634ff312d1f3b,
    0x3fe647deb8e20b8f,
    0x3fe65aabb6c07b02,
    0x3fe66d663923e086,
    0x3fe6800e4e7e2857,
    0x3fe692a40556fb6a,
    0x3fe6a5276c4b0575,
    0x3fe6b798920b3d98,
    0x3fe6c9f7855c3198,
    0x3fe6dc44551553ae,
    0x3fe6ee7f10204aef,
    0x3fe700a7c5784633,
    0x3fe712be84295198,
    0x3fe724c35b4fae7b,
    0x3fe736b65a172dff,
    0x3fe748978fba8e0f,
    0x3fe75a670b82d8d8,
    0x3fe76c24dcc6c6c0,
    0x3fe77dd112ea22c7,
    0x3fe78f6bbd5d315e,
    0x3fe7a0f4eb9c19a2,
    0x3fe7b26cad2e50fd,
    0x3fe7c3d311a6092b,
    0x3fe7d528289fa093,
    0x3fe7e66c01c114fd,
    0x3fe7f79eacb97898,
    0x3fe808c03940694a,
    0x3fe819d0b7158a4c,
    0x3fe82ad036000005,
    0x3fe83bbec5cdee22,
    0x3fe84c9c7653f7ea,
    0x3fe85d69576cc2c5,
    0x3fe86e2578f87ae5,
    0x3fe87ed0eadc5a2a,
    0x3fe88f6bbd023118,
    0x3fe89ff5ff57f1f7,
    0x3fe8b06fc1cf3dfe,
    0x3fe8c0d9145cf49d,
    0x3fe8d13206f8c4ca,
    0x3fe8e17aa99cc05d,
    0x3fe8f1b30c44f167,
    0x3fe901db3eeef187,
    0x3fe911f35199833b,
    0x3fe921fb54442d18,
];

fn sin_cos_special_f32(x: f32) -> f32 {
    let bits = x.to_bits();
    if bits & 0x007f_ffff == 0 {
        // Infinity: the x64 indefinite QNaN.
        f32::from_bits(INDEF_NAN_F32)
    } else {
        // NaN: quieted, payload preserved.
        f32::from_bits(bits | QUIET_NAN_F32)
    }
}

fn sin_kernel(r: f64) -> f64 {
    // sin_piby4_sf_fma3: acc = S3; acc = fma(r^2, S4, acc); acc = fma(acc, r^2, S2);
    // acc = fma(acc, r^2, S1); result = fma(r^3, acc, r).
    let x2 = r * r;
    let mut acc = SIN_S3;
    acc = x2.mul_add(SIN_S4, acc);
    acc = acc.mul_add(x2, SIN_S2);
    acc = acc.mul_add(x2, SIN_S1);
    let x3 = x2 * r;
    x3.mul_add(acc, r)
}

fn cos_kernel(r: f64) -> f64 {
    // cos_piby4_sf_fma3: acc = C3; acc = fma(r^2, C4, acc); acc = fma(acc, r^2, C2);
    // acc = fma(acc, r^2, C1); result = fma(r^4, acc, 1 - r^2/2).
    let x2 = r * r;
    let t = 1.0 - 0.5 * x2;
    let mut acc = COS_C3;
    acc = x2.mul_add(COS_C4, acc);
    acc = acc.mul_add(x2, COS_C2);
    acc = acc.mul_add(x2, COS_C1);
    let x4 = x2 * x2;
    x4.mul_add(acc, t)
}

/// `range_e_5_sf_fma3`: two-piece Cody-Waite reduction of `absx` mod pi/2.
/// Returns `(region, r)` with `absx = n*(pi/2) + r`, `region = n & 3`.
/// The tail correction (`rr` in the assembly) is computed there but the scalar
/// float kernels ignore it, so it is not computed here either.
fn range_e5(absx: f64) -> (u32, f64) {
    let nd = TWO_BY_PI.mul_add(absx, 0.5);
    let n = nd as i32;
    let region = (n & 3) as u32;
    let nf = n as f64;
    let rhead = (-nf).mul_add(PI_BY_2_HEAD, absx);
    let rtail = PI_BY_2_1TAIL * nf;
    (region, rhead - rtail)
}

fn le_u64(bytes: &[u8]) -> u64 {
    let mut buf = [0u8; 8];
    buf.copy_from_slice(&bytes[..8]);
    u64::from_le_bytes(buf)
}

/// `call_remainder_piby2_f`: Payne-Hanek reduction of the double whose
/// sign-cleared bits are `axbits`, mod pi/2. Transcribed operation for operation
/// (64-bit multiplies, the "point five" rounding/not step, word masking, and the
/// truncating renormalisation of the fraction to a double, then times pi/2).
fn remainder_piby2_f(axbits: u64) -> (u32, f64) {
    let xexp = ((axbits >> 52) as i32) - 1023;
    let last = (134 - (xexp >> 3)) as usize;
    let w1 = le_u64(&PI_BITS[last..]);
    let w2 = le_u64(&PI_BITS[last + 8..]);
    let w3 = le_u64(&PI_BITS[last + 16..]);
    let sig = (axbits & ((1u64 << 52) - 1)) | (1u64 << 52);

    let p1 = (sig as u128) * (w1 as u128);
    let mut r8 = p1 as u64;
    let carry1 = (p1 >> 64) as u64;
    let p2 = (sig as u128) * (w2 as u128) + (carry1 as u128);
    let mut r9 = p2 as u64;
    let carry2 = (p2 >> 64) as u64;
    let p3 = (sig as u128) * (w3 as u128);
    let mut r10 = carry2.wrapping_add(p3 as u64);

    let resexp = (xexp & 7) as u32;
    let shift = 54 - resexp;
    let ltb = r10 >> shift;
    let pf = (r10 >> (shift - 1)) & 1;
    let mut signbit = 0u64;
    if pf == 1 {
        r10 = !r10;
        r9 = !r9;
        r8 = !r8;
        signbit = 1u64 << 63;
    }
    let region = ((ltb + pf) & 3) as u32;

    let ib = resexp + 10;
    r10 = (r10 << ib) >> ib;

    let mut exp_base: i32 = resexp as i32 - 54;
    if r10 == 0 {
        r10 = r9;
        r9 = r8;
        exp_base -= 64;
    }
    if r10 == 0 {
        // Fraction is exactly zero (the assembly's `bsr` on zero is undefined);
        // cannot occur for the recorded vectors. Return (±)0 like a zero residual.
        return (region, f64::from_bits(signbit));
    }
    let hsb = 63 - r10.leading_zeros() as i32;
    let exp_field = exp_base + hsb + 1023;

    let new_r10 = if hsb > 52 {
        r10 >> ((hsb - 52) as u32)
    } else if hsb < 52 {
        let s = (52 - hsb) as u32;
        (r10 << s) | (r9 >> (64 - s))
    } else {
        r10
    };

    let bits_r = ((exp_field as u64) << 52) | (new_r10 & ((1u64 << 52) - 1)) | signbit;
    (region, f64::from_bits(bits_r) * PI_BY_2_LEAD)
}

/// UCRT `sinf` on the FMA3 path.
pub(crate) fn sinf(x: f32) -> f32 {
    let xbits = x.to_bits();
    let axf = xbits & 0x7fff_ffff;
    if axf >= 0x7f80_0000 {
        return sin_cos_special_f32(x);
    }
    let xd = f64::from(x);
    let adbits = xd.to_bits() & 0x7fff_ffff_ffff_ffff;

    if adbits <= MASK_PI_BY_4 {
        if adbits >= MASK_2_M7 {
            return sin_kernel(xd) as f32;
        }
        if adbits >= MASK_2_M13 {
            let x3 = (xd * xd) * xd;
            return (-x3).mul_add(POINT_166, xd) as f32;
        }
        return x;
    }

    let absxd = xd.abs();
    let (region, r) = if adbits >= E5_BITS {
        remainder_piby2_f(adbits)
    } else {
        range_e5(absxd)
    };
    let result = if region & 1 == 1 {
        cos_kernel(r)
    } else {
        sin_kernel(r)
    };
    let flip = ((xbits >> 31) == 1) ^ (region >= 2);
    if flip {
        (-result) as f32
    } else {
        result as f32
    }
}

/// UCRT `cosf` on the FMA3 path.
pub(crate) fn cosf(x: f32) -> f32 {
    let axf = x.to_bits() & 0x7fff_ffff;
    if axf >= 0x7f80_0000 {
        return sin_cos_special_f32(x);
    }
    let xd = f64::from(x);
    let adbits = xd.to_bits() & 0x7fff_ffff_ffff_ffff;

    if adbits <= MASK_PI_BY_4 {
        if adbits >= MASK_2_M7 {
            return cos_kernel(xd) as f32;
        }
        // VFNMADD213SD: 1 - (0.5*x)*x, fused.
        return (-(0.5 * xd)).mul_add(xd, 1.0) as f32;
    }

    let absxd = xd.abs();
    let (region, r) = if adbits >= E5_BITS {
        remainder_piby2_f(adbits)
    } else {
        range_e5(absxd)
    };
    let result = if region & 1 == 0 {
        cos_kernel(r)
    } else {
        sin_kernel(r)
    };
    if region == 1 || region == 2 {
        (-result) as f32
    } else {
        result as f32
    }
}

fn scale_down_double(ux: u64, k: i32) -> u64 {
    // scaleDownDouble from libm_inlines_amd.h (used on atan2f's denormal path).
    const SIGNBIT: u64 = 1u64 << 63;
    const EXPBITS: u64 = 0x7ff0_0000_0000_0000;
    let xsign = ux & SIGNBIT;
    let ax = ux & !SIGNBIT;
    let n = (((ax & EXPBITS) >> 52) as i32) - k;
    let uy = if n > 0 {
        (ax & !EXPBITS) | ((n as u64) << 52)
    } else {
        let mut uy = (ax & !EXPBITS) | 0x0010_0000_0000_0000;
        let shift = 1 - n;
        if shift > 53 {
            uy = 0;
        } else {
            uy >>= (shift - 1) as u32;
            uy = (uy >> 1) + (uy & 1);
        }
        uy
    };
    xsign | uy
}

/// UCRT `atan2f` (AMD ref/atan2f.c): all arithmetic in f64, rounded to f32 at the end.
pub(crate) fn atan2f(fy: f32, fx: f32) -> f32 {
    let ufy = fy.to_bits();
    let ufx = fx.to_bits();
    let xneg = ufx >> 31;
    let yneg = ufy >> 31;
    let aufx = ufx & 0x7fff_ffff;
    let aufy = ufy & 0x7fff_ffff;

    let xexp = ((ufx >> 23) & 0xff) as i32;
    let yexp = ((ufy >> 23) & 0xff) as i32;
    let diffexp = yexp - xexp;

    if aufx > 0x7f80_0000 || aufy > 0x7f80_0000 {
        // NaN propagates (x's payload first), quieted.
        let bits = if aufx > 0x7f80_0000 { ufx } else { ufy };
        return f32::from_bits(bits | QUIET_NAN_F32);
    }
    if aufy == 0 {
        if xneg == 1 {
            return (if yneg == 1 { -PI_D } else { PI_D }) as f32;
        }
        return fy;
    }
    if aufx == 0 {
        return (if yneg == 1 { -PI_BY_2_D } else { PI_BY_2_D }) as f32;
    }

    // Infinities. In ref/atan2f.c these fall out of the diffexp branches below,
    // except a finite-but-huge x with infinite y (diffexp <= 26), where the C code
    // would index its table out of range; IEEE 754 gives ±pi/2 there.
    let xinf = aufx == 0x7f80_0000;
    let yinf = aufy == 0x7f80_0000;
    if yinf {
        if xinf {
            if xneg == 1 {
                return (if yneg == 1 {
                    -THREE_PI_BY_4_D
                } else {
                    THREE_PI_BY_4_D
                }) as f32;
            }
            return (if yneg == 1 { -PI_BY_4_D } else { PI_BY_4_D }) as f32;
        }
        return (if yneg == 1 { -PI_BY_2_D } else { PI_BY_2_D }) as f32;
    }
    if xinf {
        if xneg == 1 {
            return (if yneg == 1 { -PI_D } else { PI_D }) as f32;
        }
        return (if yneg == 1 { -0.0f64 } else { 0.0f64 }) as f32;
    }

    let x = f64::from(fx);
    let y = f64::from(fy);

    if diffexp > 26 {
        return (if yneg == 1 { -PI_BY_2_D } else { PI_BY_2_D }) as f32;
    } else if diffexp < -13 && xneg == 0 {
        if diffexp < -150 {
            return f32::from_bits(yneg << 31);
        } else if diffexp < -126 {
            let pow2_100 = f64::from_bits(((100i64 + 1023) as u64) << 52);
            let q = (y * pow2_100) / x;
            let rbits = scale_down_double(q.to_bits(), 100);
            return f64::from_bits(rbits) as f32;
        } else {
            return (y / x) as f32;
        }
    } else if diffexp < -26 && xneg == 1 {
        return (if yneg == 1 { -PI_D } else { PI_D }) as f32;
    }

    let mut u = x.abs();
    let mut v = y.abs();
    let swap_vu = u < v;
    if swap_vu {
        std::mem::swap(&mut u, &mut v);
    }
    let vbyu = v / u;

    let mut q: f64;
    if vbyu > 0.0625 {
        let index = (256.0 * vbyu + 0.5) as i32;
        let idx = index as f64;
        let r = (256.0 * v - idx * u) / (256.0 * u + idx * v);
        let s = r * r;
        q = f64::from_bits(ATAN_JBY256[(index - 16) as usize]) + r - r * s * ATAN_C_GENERAL;
    } else if vbyu < 1.0e-4 {
        q = vbyu;
    } else {
        let s = vbyu * vbyu;
        q = vbyu - vbyu * s * (ATAN_D0 - s * (ATAN_D1 - s * ATAN_D2));
    }

    if swap_vu {
        q = PI_BY_2_D - q;
    }
    if xneg == 1 {
        q = PI_D - q;
    }
    if yneg == 1 {
        q = -q;
    }
    q as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Embedded sample of UCRT answers: (x bits, sinf bits, cosf bits).
    /// Chosen to include every row of the first 200,000 where UCRT differs from the
    /// correctly rounded value (none for sincos), plus evenly spaced rows where
    /// UCRT differs from correctly rounded across the whole recorded file, plus
    /// evenly spaced ordinary rows from the first 200,000. Generated by script from
    /// /home/nevi/audit/ucrt/ucrt_sincos.bin; do not edit by hand.
    static SAMPLE_SINCOS: &[(u32, u32, u32)] = &[
        (0x39800000, 0x39800000, 0x3f800000),
        (0x39824fda, 0x39824fda, 0x3f7fffff),
        (0x3984a015, 0x3984a015, 0x3f7fffff),
        (0x3986efef, 0x3986efef, 0x3f7fffff),
        (0x3989402a, 0x3989402a, 0x3f7fffff),
        (0x398b9004, 0x398b9004, 0x3f7fffff),
        (0x398de03f, 0x398de03f, 0x3f7fffff),
        (0x39903019, 0x39903019, 0x3f7fffff),
        (0x39928054, 0x39928054, 0x3f7fffff),
        (0x3994d02e, 0x3994d02e, 0x3f7fffff),
        (0x39972069, 0x39972069, 0x3f7fffff),
        (0x39997043, 0x39997043, 0x3f7fffff),
        (0x399bc07e, 0x399bc07e, 0x3f7fffff),
        (0x399e1058, 0x399e1058, 0x3f7fffff),
        (0x39a06093, 0x39a06093, 0x3f7fffff),
        (0x39a2b06d, 0x39a2b06d, 0x3f7fffff),
        (0x39a500a8, 0x39a500a8, 0x3f7fffff),
        (0x39a75082, 0x39a75082, 0x3f7fffff),
        (0x39a9a0bd, 0x39a9a0bd, 0x3f7fffff),
        (0x39abf097, 0x39abf097, 0x3f7fffff),
        (0x39ae40d2, 0x39ae40d2, 0x3f7fffff),
        (0x39b090ac, 0x39b090ac, 0x3f7fffff),
        (0x39b2e0e7, 0x39b2e0e7, 0x3f7fffff),
        (0x39b530c1, 0x39b530c1, 0x3f7fffff),
        (0x39b780fc, 0x39b780fc, 0x3f7fffff),
        (0x39b9d0d6, 0x39b9d0d6, 0x3f7fffff),
        (0x39bc2111, 0x39bc2111, 0x3f7fffff),
        (0x39be70eb, 0x39be70eb, 0x3f7fffff),
        (0x39c0c126, 0x39c0c126, 0x3f7fffff),
        (0x39c31100, 0x39c31100, 0x3f7fffff),
        (0x39c5613b, 0x39c5613b, 0x3f7fffff),
        (0x39c7b115, 0x39c7b115, 0x3f7fffff),
        (0x39ca0150, 0x39ca0150, 0x3f7fffff),
        (0x39cc512a, 0x39cc512a, 0x3f7fffff),
        (0x39cea165, 0x39cea165, 0x3f7fffff),
        (0x39d0f13f, 0x39d0f13f, 0x3f7fffff),
        (0x39d3417a, 0x39d3417a, 0x3f7fffff),
        (0x39d59154, 0x39d59154, 0x3f7fffff),
        (0x39d7e18f, 0x39d7e18f, 0x3f7fffff),
        (0x39da3169, 0x39da3169, 0x3f7fffff),
        (0x39dc81a4, 0x39dc81a4, 0x3f7fffff),
        (0x39ded17e, 0x39ded17e, 0x3f7ffffe),
        (0x39e121b9, 0x39e121b9, 0x3f7ffffe),
        (0x39e37193, 0x39e37193, 0x3f7ffffe),
        (0x39e5c1ce, 0x39e5c1ce, 0x3f7ffffe),
        (0x39e811a8, 0x39e811a8, 0x3f7ffffe),
        (0x39ea61e3, 0x39ea61e2, 0x3f7ffffe),
        (0x39ecb1bd, 0x39ecb1bc, 0x3f7ffffe),
        (0x39ef01f8, 0x39ef01f7, 0x3f7ffffe),
        (0x39f151d2, 0x39f151d1, 0x3f7ffffe),
        (0x39f3a20d, 0x39f3a20c, 0x3f7ffffe),
        (0x39f5f1e7, 0x39f5f1e6, 0x3f7ffffe),
        (0x39f84222, 0x39f84221, 0x3f7ffffe),
        (0x39fa91fc, 0x39fa91fb, 0x3f7ffffe),
        (0x39fce237, 0x39fce236, 0x3f7ffffe),
        (0x39ff3211, 0x39ff3210, 0x3f7ffffe),
        (0x3a01824c, 0x3a01824c, 0x3f7ffffe),
        (0x3a03d226, 0x3a03d226, 0x3f7ffffe),
        (0x3a062261, 0x3a062261, 0x3f7ffffe),
        (0x3a08723b, 0x3a08723b, 0x3f7ffffe),
        (0x3a0ac276, 0x3a0ac276, 0x3f7ffffe),
        (0x3a0d1250, 0x3a0d1250, 0x3f7ffffe),
        (0x3a0f628b, 0x3a0f628b, 0x3f7ffffd),
        (0x3a11b265, 0x3a11b265, 0x3f7ffffd),
        (0x3a1402a0, 0x3a14029f, 0x3f7ffffd),
        (0x3a16527a, 0x3a165279, 0x3f7ffffd),
        (0x3a18a2b5, 0x3a18a2b4, 0x3f7ffffd),
        (0x3a1af28f, 0x3a1af28e, 0x3f7ffffd),
        (0x3a1d42ca, 0x3a1d42c9, 0x3f7ffffd),
        (0x3a1f92a4, 0x3a1f92a3, 0x3f7ffffd),
        (0x3a21e2df, 0x3a21e2de, 0x3f7ffffd),
        (0x3a2432b9, 0x3a2432b8, 0x3f7ffffd),
        (0x3a2682f4, 0x3a2682f3, 0x3f7ffffd),
        (0x3a28d2ce, 0x3a28d2cd, 0x3f7ffffd),
        (0x3a2b2309, 0x3a2b2308, 0x3f7ffffc),
        (0x3a2d72e3, 0x3a2d72e2, 0x3f7ffffc),
        (0x3a2fc31e, 0x3a2fc31d, 0x3f7ffffc),
        (0x3a3212f8, 0x3a3212f7, 0x3f7ffffc),
        (0x3a346333, 0x3a346332, 0x3f7ffffc),
        (0x3a36b30d, 0x3a36b30c, 0x3f7ffffc),
        (0x3a390348, 0x3a390347, 0x3f7ffffc),
        (0x3a3b5322, 0x3a3b5321, 0x3f7ffffc),
        (0x3a3da35d, 0x3a3da35c, 0x3f7ffffc),
        (0x3a3ff337, 0x3a3ff336, 0x3f7ffffc),
        (0x3a424372, 0x3a424371, 0x3f7ffffb),
        (0x3a44934c, 0x3a44934b, 0x3f7ffffb),
        (0x3a46e387, 0x3a46e386, 0x3f7ffffb),
        (0x3a493361, 0x3a493360, 0x3f7ffffb),
        (0x3a4b839c, 0x3a4b839b, 0x3f7ffffb),
        (0x3a4dd376, 0x3a4dd375, 0x3f7ffffb),
        (0x3a5023b1, 0x3a5023b0, 0x3f7ffffb),
        (0x3a52738b, 0x3a52738a, 0x3f7ffffb),
        (0x3a54c3c6, 0x3a54c3c4, 0x3f7ffffa),
        (0x3a5713a0, 0x3a57139e, 0x3f7ffffa),
        (0x3a5963db, 0x3a5963d9, 0x3f7ffffa),
        (0x3a5bb3b5, 0x3a5bb3b3, 0x3f7ffffa),
        (0x3a5e03f0, 0x3a5e03ee, 0x3f7ffffa),
        (0x3a6053ca, 0x3a6053c8, 0x3f7ffffa),
        (0x3a62a405, 0x3a62a403, 0x3f7ffffa),
        (0x3a64f3df, 0x3a64f3dd, 0x3f7ffffa),
        (0x3a67441a, 0x3a674418, 0x3f7ffff9),
        (0x3a6993f4, 0x3a6993f2, 0x3f7ffff9),
        (0x3a6be42f, 0x3a6be42d, 0x3f7ffff9),
        (0x3a6e3409, 0x3a6e3407, 0x3f7ffff9),
        (0x3a708444, 0x3a708442, 0x3f7ffff9),
        (0x3a72d41e, 0x3a72d41c, 0x3f7ffff9),
        (0x3a752459, 0x3a752457, 0x3f7ffff9),
        (0x3a777433, 0x3a777431, 0x3f7ffff9),
        (0x3a79c46e, 0x3a79c46c, 0x3f7ffff8),
        (0x3a7c1448, 0x3a7c1445, 0x3f7ffff8),
        (0x3a7e6483, 0x3a7e6480, 0x3f7ffff8),
        (0x3a80b45d, 0x3a80b45c, 0x3f7ffff8),
        (0x3a830498, 0x3a830497, 0x3f7ffff8),
        (0x3a855472, 0x3a855470, 0x3f7ffff7),
        (0x3a87a4ad, 0x3a87a4ab, 0x3f7ffff7),
        (0x3a89f487, 0x3a89f485, 0x3f7ffff7),
        (0x3a8c44c2, 0x3a8c44c0, 0x3f7ffff6),
        (0x3a8e949c, 0x3a8e949a, 0x3f7ffff6),
        (0x3a90e4d7, 0x3a90e4d5, 0x3f7ffff6),
        (0x3a9334b1, 0x3a9334af, 0x3f7ffff5),
        (0x3a9584ec, 0x3a9584ea, 0x3f7ffff5),
        (0x3a97d4c6, 0x3a97d4c4, 0x3f7ffff5),
        (0x3a9a2501, 0x3a9a24ff, 0x3f7ffff4),
        (0x3a9c74db, 0x3a9c74d9, 0x3f7ffff4),
        (0x3a9ec516, 0x3a9ec513, 0x3f7ffff4),
        (0x3aa114f0, 0x3aa114ed, 0x3f7ffff3),
        (0x3aa3652b, 0x3aa36528, 0x3f7ffff3),
        (0x3aa5b505, 0x3aa5b502, 0x3f7ffff3),
        (0x3b2b94b6, 0x3b2b94a9, 0x3f7fffc6),
        (0x3bac23c0, 0x3bac238c, 0x3f7fff18),
        (0x3bc7ae0f, 0x3bc7adbe, 0x3f7ffec8),
        (0x3bd46a2b, 0x3bd469ca, 0x3f7ffe9f),
        (0x3bdc665e, 0x3bdc65f1, 0x3f7ffe84),
        (0x3be69df5, 0x3be69d78, 0x3f7ffe60),
        (0x3bf2bdf5, 0x3bf2bd63, 0x3f7ffe34),
        (0x3bf8b616, 0x3bf8b579, 0x3f7ffe1d),
        (0x3bfedf79, 0x3bfeded1, 0x3f7ffe04),
        (0x3f0d1070, 0x3f06087a, 0x3f5a1baa),
        (0x3f1f5fe3, 0x3f1546fa, 0x3f4ff8cd),
        (0x3f229802, 0x3f17e172, 0x3f4e140c),
        (0x3f2712f5, 0x3f1b76bb, 0x3f4b638a),
        (0x3f2bb3cc, 0x3f1f1d84, 0x3f488b8a),
        (0x3f2eaeea, 0x3f21708d, 0x3f46adc2),
        (0x3f308097, 0x3f22d8e9, 0x3f4586cf),
        (0x3f32ad95, 0x3f24852b, 0x3f4422ac),
        (0x3f34f6fe, 0x3f2643ff, 0x3f42a875),
        (0x3f362f36, 0x3f2730eb, 0x3f41dd1d),
        (0x3f387c69, 0x3f28ed5f, 0x3f405a50),
        (0x3f3b014f, 0x3f2acfd5, 0x3f3eae63),
        (0x3f3c3f97, 0x3f2bbc63, 0x3f3dd971),
        (0x3f3dc7c2, 0x3f2cde6d, 0x3f3cd17d),
        (0x3f3e5578, 0x3f2d46d9, 0x3f3c71af),
        (0x3f3eccd3, 0x3f2d9ea2, 0x3f3c20d1),
        (0x3f3fdec6, 0x3f2e6790, 0x3f3b669b),
        (0x3f409383, 0x3f2eebb3, 0x3f3aeb4a),
        (0x3f414a25, 0x3f2f70e0, 0x3f3a6e51),
        (0x3f4273f7, 0x3f30494c, 0x3f39a1b9),
        (0x3f4371d5, 0x3f31010b, 0x3f38f28c),
        (0x3f448a9a, 0x3f31cb78, 0x3f382ffc),
        (0x3f4522ec, 0x3f3238f0, 0x3f37c612),
        (0x3f45e42a, 0x3f32c376, 0x3f373f55),
        (0x3f469702, 0x3f33434f, 0x3f36c246),
        (0x3f472ac8, 0x3f33acb0, 0x3f365aad),
        (0x3f47d975, 0x3f3428f3, 0x3f35dfea),
        (0x3f487cc4, 0x3f349cd4, 0x3f356cd7),
        (0x3f490d82, 0x3f35034b, 0x3f35069c),
        (0x3f49a99e, 0x3f35718d, 0x3f349819),
        (0x3f4a6a7b, 0x3f35f967, 0x3f340f34),
        (0x3f4a9916, 0x3f361a2c, 0x3f33ee10),
        (0x3f4ab45e, 0x3f362d57, 0x3f33daa7),
        (0x3f4bc287, 0x3f36eabf, 0x3f331a02),
        (0x3f4c9471, 0x3f377d5e, 0x3f3283c9),
        (0x3f4d8752, 0x3f382668, 0x3f31d563),
        (0x3f4ead5a, 0x3f38f22f, 0x3f31016c),
        (0x3f4fcbce, 0x3f39b7cb, 0x3f30320b),
        (0x3f504b1e, 0x3f3a0f54, 0x3f2fd599),
        (0x3f50d873, 0x3f3a704b, 0x3f2f6ec6),
        (0x3f51e5da, 0x3f3b2881, 0x3f2eaa32),
        (0x3f530ca4, 0x3f3bf126, 0x3f2dd23a),
        (0x3f544cd1, 0x3f3cc9f9, 0x3f2ce6a4),
        (0x3f557d75, 0x3f3d9733, 0x3f2c0581),
        (0x3f570601, 0x3f3e9e1b, 0x3f2ae200),
        (0x3f584e23, 0x3f3f7886, 0x3f29ed20),
        (0x3f5a0a37, 0x3f409e2a, 0x3f289ffd),
        (0x3f5b543e, 0x3f4176ec, 0x3f27a720),
        (0x3f5d7762, 0x3f42db83, 0x3f260826),
        (0x3f5fadd9, 0x3f444908, 0x3f245765),
        (0x3f6131d9, 0x3f45413b, 0x3f232d2a),
        (0x3f654925, 0x3f47d64f, 0x3f2000e5),
        (0x3f67e09c, 0x3f49725b, 0x3f1df8e5),
        (0x3f6b4571, 0x3f4b85f2, 0x3f1b49ad),
        (0x3f748d2f, 0x3f510482, 0x3f13cf3a),
        (0x3f85a5ee, 0x3f5d4eef, 0x3f00ae29),
        (0x400dc349, 0x3f4caf6b, 0xbf19c0bf),
        (0x4010d33e, 0x3f4518cb, 0xbf235dff),
        (0x4012881f, 0x3f40abcf, 0xbf289066),
        (0x40142829, 0x3f3c5441, 0xbf2d66d5),
        (0x4014ef77, 0x3f3a34b4, 0xbf2fae04),
        (0x4015cd20, 0x3f37cfe8, 0xbf322ecb),
        (0x4016934b, 0x3f35a4c1, 0xbf346498),
        (0x4017018e, 0x3f346ceb, 0xbf359c7c),
        (0x4017a4dd, 0x3f329b37, 0xbf37668f),
        (0x40188a1a, 0x3f3005d9, 0xbf39e1af),
        (0x40192026, 0x3f2e502b, 0xbf3b7c5e),
        (0x401a0cf7, 0x3f2b95c9, 0xbf3dfc55),
        (0x401bc054, 0x3f267a0b, 0xbf427a3e),
        (0x401e20da, 0x3f1f23f3, 0xbf48866f),
        (0x40722577, 0xbf1947eb, 0xbf4d09f7),
        (0x4076c03e, 0xbf279fa2, 0xbf417d6a),
        (0x40782d21, 0xbf2be40e, 0xbf3db587),
        (0x4078e05a, 0xbf2df4aa, 0xbf3bd147),
        (0x4079c77c, 0xbf309681, 0xbf395848),
        (0x407a6d11, 0xbf3273b7, 0xbf378cff),
        (0x407b0440, 0xbf34235b, 0xbf35e574),
        (0x407bbc05, 0xbf362abd, 0xbf33dd4a),
        (0x407cc9cd, 0xbf391a92, 0xbf30d730),
        (0x407dd8b8, 0xbf3c00a4, 0xbf2dc179),
        (0x407f3b60, 0xbf3fb829, 0xbf29a551),
        (0x4080e119, 0xbf464402, 0xbf21f25b),
        (0x40ac334e, 0xbf48d656, 0x3f1ebf10),
        (0x40adf3ee, 0xbf3fd8d2, 0x3f298060),
        (0x40af00f4, 0xbf3a2d9a, 0x3f2fb58b),
        (0x40afc9c6, 0xbf35d0b5, 0x3f34384c),
        (0x40b03db8, 0xbf333f14, 0x3f36c66c),
        (0x40b14f4a, 0xbf2d0b3a, 0x3f3ca870),
        (0x40b2c422, 0xbf2447fd, 0x3f4455ed),
        (0x40d96473, 0x3efa17b9, 0x3f5f61bc),
        (0x40e059b0, 0x3f2a4a9c, 0x3f3f2566),
        (0x40e14133, 0x3f2f9fe9, 0x3f3a4202),
        (0x40e1b8ef, 0x3f325401, 0x3f37abce),
        (0x40e278a9, 0x3f3693db, 0x3f337295),
        (0x40e36395, 0x3f3ba5d7, 0x3f2e2385),
        (0x40e493d8, 0x3f41fc12, 0x3f270cff),
        (0x40e645b1, 0x3f4a8e37, 0x3f1c8c46),
        (0x41087c1c, 0x3f47a65e, 0xbf203cb2),
        (0x4109bb26, 0x3f3a9385, 0xbf2f494f),
        (0x410a56e1, 0x3f33c753, 0xbf36406a),
        (0x410b2d57, 0x3f29fe81, 0xbf3f6918),
        (0x41209dcc, 0xbf137070, 0xbf51476a),
        (0x4122be49, 0xbf2de05a, 0xbf3be414),
        (0x41238b46, 0xbf370ed5, 0xbf32f520),
        (0x41247abe, 0xbf4133a9, 0xbf27f49f),
        (0x413b58d8, 0xbf418935, 0x3f279205),
        (0x413c73e3, 0xbf3580f8, 0x3f34889a),
        (0x413d5ff2, 0xbf2acdc5, 0x3f3eb03c),
        (0x4152fad7, 0x3f14b7c4, 0x3f505f4e),
        (0x4154efc1, 0x3f2d06b7, 0x3f3cac94),
        (0x41558997, 0x3f33fd1b, 0x3f360b4e),
        (0x4156e8d6, 0x3f42eb49, 0x3f25f5a0),
        (0x416dbad0, 0x3f404da1, 0xbf28fbcf),
        (0x416e9e89, 0x3f369db8, 0xbf33688c),
        (0x416f46c5, 0x3f2f1868, 0xbf3ac16a),
        (0x4171bb60, 0x3f107d20, 0xbf5353a6),
        (0x4183c761, 0xbf312d3f, 0xbf38c834),
        (0x418f483d, 0xbf4ea06a, 0x3f172245),
        (0x4190a83e, 0xbf31bbbe, 0x3f383f29),
        (0x419cbe64, 0x3f2d42d3, 0x3f3c7562),
        (0x419d56b6, 0x3f3ac927, 0x3f2f1027),
        (0x41a9376f, 0x3f3e78ba, 0xbf2b0ba8),
        (0x41aa422f, 0x3f26a485, 0xbf4255da),
        (0x41b666bb, 0xbf393e40, 0xbf30b1cf),
        (0x41c1a78e, 0xbf4c96f8, 0x3f19e147),
        (0x41c31f0d, 0xbf2d1ad6, 0x3f3c9a1e),
        (0x41cf322b, 0x3f319d00, 0x3f385ccc),
        (0x41d0792a, 0x3f4caa67, 0x3f19c76d),
        (0x41dbcc8e, 0x3f378bb2, 0xbf32750d),
        (0x41de68f2, 0x3ee949a6, 0xbf63e1cc),
        (0x41e8835c, 0xbf35d0c8, 0xbf343838),
        (0x41f4610d, 0xbf436d3e, 0x3f255c85),
        (0x41f53c0f, 0xbf30a927, 0x3f394681),
        (0x41ffe127, 0x3f09eec0, 0x3f57a9c4),
        (0x4206e833, 0x3f3d0ac4, 0xbf2c9fca),
        (0x420d8890, 0xbf3c30c7, 0xbf2d8d55),
        (0x42141a87, 0xbf1f9d6e, 0x3f4825ca),
        (0x4219ede7, 0x3f349fa8, 0x3f356a06),
        (0x422099a2, 0x3f231615, 0xbf455451),
        (0x422c15f2, 0xbf51d713, 0x3f12a3b1),
        (0x4232ba7a, 0x3f24e1df, 0x3f43d4c4),
        (0x42331b7a, 0x3f36aa70, 0x3f335b98),
        (0x423995f3, 0x3f2a3b8b, 0xbf3f32d1),
        (0x424038f7, 0xbf4d7b0e, 0xbf18b02f),
        (0x424b4827, 0x3f06e494, 0x3f5993cf),
        (0x424c4af2, 0x3f39031d, 0x3f30efb9),
        (0x4252d9e1, 0x3f23cd32, 0xbf44bc6b),
        (0x4258e6d9, 0xbf3ae313, 0xbf2ef479),
        (0x42655e60, 0x3f367aa8, 0x3f338c35),
        (0x4271945a, 0xbf25d249, 0xbf43095c),
        (0x42780db0, 0xbf3ae8a5, 0x3f2eee87),
        (0x427e9936, 0x3f3ac86a, 0x3f2f10f0),
        (0x428578da, 0xbf30d828, 0xbf3919a5),
        (0x428ef0b7, 0x3f353748, 0xbf34d291),
        (0x42953809, 0xbf35a167, 0x3f3467f8),
        (0x429ba8a8, 0x3f26f2ef, 0xbf421281),
        (0x42a21824, 0xbf17b365, 0x3f4e35f5),
        (0x42ab461e, 0xbf3a1cd2, 0xbf2fc751),
        (0x42b493ec, 0x3f3ab274, 0xbf2f285c),
        (0x42bdf081, 0x3f292da8, 0x3f4021c8),
        (0x42c73962, 0xbf4b8069, 0x3f1b50ee),
        (0x42cda6f9, 0x3f3fb995, 0xbf29a3b5),
        (0x42d3ca4c, 0xbf4b8660, 0x3f1b491d),
        (0x42dd0ad7, 0xbf0928bd, 0xbf5827e9),
        (0x42e3ef68, 0x3f43b5d4, 0x3f250697),
        (0x42ed21ee, 0xbf3a2a96, 0x3f2fb8bd),
        (0x42f371f7, 0x3f378eff, 0xbf3271a8),
        (0x42f9cab7, 0xbf31cd4c, 0x3f382e37),
        (0x464951cc, 0xbf33a102, 0xbf36662e),
        (0x49bb382a, 0x3f4033d6, 0x3f291925),
        (0x499f6c1c, 0x3f3eb3c9, 0xbf2ac9cc),
        (0x4e47bb13, 0x3f20d49a, 0xbf472c15),
        (0x40153fdb, 0x3f395776, 0xbf30975e),
        (0x4ba4a718, 0x3f325269, 0x3f37ad5a),
        (0x48b11cbd, 0xbf305ff8, 0xbf398c2e),
        (0x46edd58b, 0x3f2c5dc8, 0x3f3d46f5),
        (0x41721be2, 0x3f0b784f, 0xbf56ac12),
        (0x4d64d285, 0xbf2f5800, 0xbf3a85b6),
        (0x44daa284, 0x3f35943a, 0xbf34753b),
        (0x410b3e14, 0x3f2935e6, 0xbf401a86),
        (0x4c864598, 0xbf37c404, 0xbf323b0e),
        (0x4079502d, 0xbf2f3bca, 0xbf3aa037),
        (0x4c89ee97, 0xbf3a51f0, 0x3f2f8f03),
        (0xbbbbc98c, 0xbbbbc949, 0x3f7ffeec),
        (0xbbd92ea0, 0xbbd92e38, 0x3f7ffe8f),
        (0xbbfc5970, 0xbbfc58cd, 0x3f7ffe0e),
        (0xbf1f5fe3, 0xbf1546fa, 0x3f4ff8cd),
        (0xbf290a86, 0xbf1d05a1, 0x3f4a3033),
        (0xbf307baa, 0xbf22d51c, 0x3f4589f1),
        (0xbf38b847, 0xbf291a56, 0x3f4032ca),
        (0xbf3d1b5b, 0xbf2c5f1e, 0x3f3d45be),
        (0xbf3f23f9, 0xbf2ddea3, 0x3f3be5ac),
        (0xbf40a9de, 0xbf2efc05, 0x3f3adc03),
        (0xbf4351a0, 0xbf30e9c5, 0x3f3908d0),
        (0xbf45d3df, 0xbf32b7cc, 0x3f374ab5),
        (0xbf47996c, 0xbf33fb6f, 0x3f360cf5),
        (0xbf496262, 0xbf353f45, 0x3f34ca8f),
        (0xbf4a9afb, 0xbf361b81, 0x3f33ecb7),
        (0xbf4c6be6, 0xbf376116, 0x3f32a0d6),
        (0xbf504b1e, 0xbf3a0f54, 0x3f2fd599),
        (0xbf54c734, 0xbf3d1c8c, 0x3f2c8c4f),
        (0xbf57aa12, 0xbf3f0b78, 0x3f2a67b3),
        (0xbf5b75f7, 0xbf418d00, 0x3f278da2),
        (0xbf611753, 0xbf453052, 0x3f234199),
        (0xbf6ebb53, 0xbf4d9a8a, 0x3f1885c7),
        (0xc00e2c9f, 0xbf4bb148, 0xbf1b10d1),
        (0xc0149e00, 0xbf3b13bc, 0xbf2ec071),
        (0xc016b7ab, 0xbf353e1d, 0xbf34cbb8),
        (0xc0182a3d, 0xbf311b80, 0xbf38d937),
        (0xc01a8a62, 0xbf2a2032, 0xbf3f4b27),
        (0xc077af55, 0x3f2a6ddf, 0xbf3f05f5),
        (0xc07a02f9, 0x3f31427c, 0xbf38b3d5),
        (0xc07c9768, 0x3f388f1a, 0xbf3168ba),
        (0xc07ff3e7, 0x3f419e2a, 0xbf2779cd),
        (0xc0adcfef, 0x3f409704, 0x3f28a827),
        (0xc0b01163, 0x3f343b9e, 0x3f35cd6a),
        (0xc0b375d7, 0x3f1ffbdc, 0x3f47da57),
        (0xc0e1f226, 0xbf339b49, 0x3f366bd1),
        (0xc0e51815, 0xbf44a7e6, 0x3f23e5d4),
        (0xc109e1cc, 0xbf38e9fd, 0xbf3109fc),
        (0xc1209dcc, 0x3f137070, 0xbf51476a),
        (0xc1247abe, 0x3f4133a9, 0xbf27f49f),
        (0xc13c8e08, 0x3f345907, 0x3f35b03d),
        (0xc155a238, 0xbf35147e, 0x3f34f568),
        (0xc16eb2ff, 0xbf35b7b5, 0xbf345181),
        (0xc171bb60, 0xbf107d20, 0xbf5353a6),
        (0xc18fe9a7, 0x3f4215f8, 0x3f26eee7),
        (0xc19d9110, 0xbf3fb279, 0x3f29abbe),
        (0xc1b63cac, 0x3f359361, 0xbf347616),
        (0xc1cedf30, 0xbf29ffe5, 0x3f3f67dc),
        (0xc1e8c488, 0x3f3b7520, 0xbf2e57f4),
        (0xc1ffe127, 0xbf09eec0, 0x3f57a9c4),
        (0xc2139f01, 0x3f368a40, 0x3f337c5b),
        (0xc22c33e1, 0x3f4d76eb, 0x3f18b5bf),
        (0xc23f7b83, 0x3f2de2b3, 0xbf3be1e9),
        (0xc24c860e, 0xbf42e96d, 0x3f25f7d0),
        (0xc2657275, 0xbf39f709, 0x3f2fef4a),
        (0xc27f3c85, 0xbf5436cf, 0x3f0f2ead),
        (0xc29ea914, 0x3f35ecd2, 0xbf341bea),
        (0xc2b493ec, 0xbf3ab274, 0xbf2f285c),
        (0xc2cac1d5, 0xbf3fec8a, 0x3f296a0c),
        (0xc2e093ab, 0x3f393a20, 0x3f30b623),
        (0xc2f99ec3, 0x3f40f05d, 0x3f2841e9),
        (0xca065809, 0xbf1ed48f, 0xbf48c557),
        (0xccb3c25d, 0xbf31b099, 0xbf3849e8),
        (0xc239cbc2, 0xbf1ff48b, 0xbf47e032),
        (0xca343e8c, 0xbf32bd70, 0x3f374535),
    ];

    /// Embedded sample of UCRT answers: (y bits, x bits, atan2f bits), chosen the
    /// same way (the 12 differing rows in the first 200,000 are included).
    static SAMPLE_ATAN2: &[(u32, u32, u32)] = &[
        (0x426cda83, 0x43fa273e, 0x3df1445f),
        (0x43fd8a08, 0xc244426e, 0x3fd568a5),
        (0x44102b82, 0x44087258, 0x3f501b1f),
        (0xc28c71a4, 0xc1bb51c4, 0xbff2422c),
        (0x43dd3615, 0x26fd4fbe, 0x3fc90fdb),
        (0x44141b67, 0x419d891d, 0x3fc4cf11),
        (0xc373a870, 0xc32d5e43, 0xc00c1c15),
        (0xc39a5307, 0x43b7ff7f, 0xbf32aa78),
        (0xc2fc2dde, 0xa9ec8b73, 0xbfc90fdb),
        (0x430637ff, 0x42942dab, 0x3f888054),
        (0x437622d5, 0x43fae2a8, 0x3ee97efa),
        (0x43a23e2a, 0xbc3fa388, 0x3fc91109),
        (0xbbc56b12, 0x42b2f86f, 0xb88d31a4),
        (0xc35d7817, 0xc3adcd6d, 0xc024c1a4),
        (0xc405bed3, 0xc19a247c, 0xbfcdab83),
        (0xc2a203dd, 0x43eaf9cf, 0xbe2ecb23),
        (0xc34860ac, 0xc31c60b7, 0xc00ef15a),
        (0x439a6205, 0x41c04912, 0x3fbf1e2f),
        (0xbc446447, 0x43eaf595, 0xb7d5fa8a),
        (0x3ba264ff, 0x43616c82, 0x37b86be5),
        (0xc209fa04, 0x43b54203, 0xbdc24965),
        (0x4382333d, 0xc3f23a8a, 0x40297f38),
        (0xc3303848, 0x44125604, 0xbe95b878),
        (0x3d58c513, 0x440c6f43, 0x38c59382),
        (0xa87a5a54, 0x43e320b0, 0xa40d16b9),
        (0x4380f0ff, 0x437b4bdb, 0x3f4c5f8c),
        (0xc3563290, 0xc21e0bac, 0xbfe06921),
        (0xc34bdc17, 0xc25022fe, 0xbfe90cdf),
        (0x43080911, 0x43cabccf, 0x3ea5bb7c),
        (0xacfe5754, 0xc38adca8, 0xc0490fdb),
        (0xc2cd4d37, 0xc3bf9837, 0xc0384f82),
        (0x3820c386, 0x43e32768, 0x33b52dd3),
        (0x43e10df8, 0x43977fc1, 0x3f7a7261),
        (0xa8da55d9, 0x2fbaa05c, 0xb895bf7b),
        (0xb0260fa7, 0xc31bcc44, 0xc0490fdb),
        (0x3d192fb5, 0x43f5cf4a, 0x389f896f),
        (0xc19fac3c, 0x43aa0919, 0xbd701f6b),
        (0x3d589f58, 0x440f79dd, 0x38c141a9),
        (0xc2c5d5fb, 0xac21dcb7, 0xbfc90fdb),
        (0xc384c515, 0xc3f3524f, 0xc0291803),
        (0x43b5385d, 0xc2ce3b5e, 0x3fec8a85),
        (0xc253cdee, 0xc2d2b293, 0xc02b410f),
        (0xc29b1375, 0x21f382b0, 0xbfc90fdb),
        (0x43cca92a, 0xc22674dc, 0x3fd607d7),
        (0x1e5463cc, 0xc309ad06, 0x40490fdb),
        (0xbd6ac422, 0x4414d101, 0xb8c9ed56),
        (0xc3899494, 0xc3858f19, 0xc015d8e9),
        (0xc2884b62, 0xc40a7e8d, 0xc0413a76),
        (0x43541865, 0xc3a6219f, 0x4024b394),
        (0xc40314c5, 0x43e9dbf9, 0xbf57a74a),
        (0x41f2b96a, 0x21f19fd0, 0x3fc90fdb),
        (0xbf88f304, 0x431110c3, 0xbbf1ac3d),
        (0x4379977c, 0xc407f249, 0x402d85c0),
        (0x4307146f, 0x40074acd, 0x3fc70f17),
        (0xc410fc28, 0x43581c74, 0xbf9b6764),
        (0x264d960e, 0x4396eada, 0x222e5dfa),
        (0xc357fd88, 0x43904092, 0xbf24840c),
        (0xc3bb4d85, 0x436b0b62, 0xbf81561f),
        (0xc3249502, 0xc2314302, 0xbfeaba92),
        (0x43d5f439, 0x43b30f5e, 0x3f5fbb49),
        (0x430af6e8, 0xc16fd5a5, 0x3fd6d0d2),
        (0xbcfed863, 0x43e3a1c0, 0xb88f4d6c),
        (0x43861950, 0xc3a2e3a8, 0x401cfb3b),
        (0x43c248cc, 0xc1a93373, 0x3fd005af),
        (0xc23859ca, 0xc352f322, 0xc03b4bb3),
        (0xbd70e6cb, 0x440a4751, 0xb8defea8),
        (0x36dcf3ec, 0x407a26f8, 0x35e21e36),
        (0x3cdb0789, 0x438d160c, 0x38c6b6c0),
        (0xbb777f8e, 0x438b3f1b, 0xb7638234),
        (0xc3ae4fd3, 0x43ac4732, 0xbf4a9066),
        (0xc35917a6, 0xc4040cbc, 0xc0301acb),
        (0x4376940c, 0x440b6677, 0x3ed52d0a),
        (0xc1832ebc, 0xc9468e84, 0xc0490f86),
        (0xc401597f, 0xc29be316, 0xbfdc335a),
        (0xa5d0bfd9, 0x221da507, 0xbfc84e87),
        (0xc31093d2, 0xb81b8ff7, 0xbfc90fdd),
        (0xc1e01134, 0x48a45b6c, 0xb8ae8072),
        (0x3cf04efc, 0x4409ba02, 0x385f565d),
        (0x42590625, 0x49162168, 0x38b90869),
        (0x3bf75c5e, 0x42d187b0, 0x38971c49),
        (0xbd341b09, 0x440472ba, 0xb8ae0e93),
        (0x42a75160, 0x4967cc79, 0x38b8c975),
        (0xbb11b6df, 0x430f2f3a, 0xb78242f7),
        (0x3bcb3530, 0x433ce1db, 0x3809b53f),
        (0xbadb248c, 0x41a102b4, 0xb8ae36c1),
        (0x3c8e1e89, 0x434b273c, 0x38b316d0),
        (0x3cf230a0, 0x43f86469, 0x38799b96),
        (0xbd6f370b, 0x440cd77f, 0xb8d96758),
        (0x3ceab7ff, 0x44039a21, 0x38644b56),
        (0xbd2a3517, 0x43ff62a8, 0xb8aa9df5),
        (0xa1b1e3a1, 0x2876517a, 0xb8b8e19a),
        (0xba922092, 0x41446595, 0xb8be7975),
        (0xa52de113, 0x2c15d9ea, 0xb8948634),
        (0xbc5fdbec, 0x43621e84, 0xb87d70f3),
        (0xbb81843a, 0x425dba9f, 0xb89588f1),
        (0x3d08ce74, 0x43a85149, 0x38d012e0),
        (0xbd7c23cb, 0x44117346, 0xb8dde3b9),
        (0xb959efc7, 0x4021e26f, 0xb8ac51d8),
        (0x30806e4e, 0x3742b789, 0x38a8da10),
        (0xbd768106, 0x440da35f, 0xb8dec4b8),
        (0xbae6ab00, 0x419278ac, 0xb8c99422),
        (0x41f8f28f, 0x489957a8, 0x38cfce04),
        (0x3c8ca231, 0x435bf2c1, 0x38a3af51),
        (0x3c07a16a, 0x43d51ea6, 0x37a2eb76),
        (0xbb9f4757, 0x427c7525, 0xb8a1837d),
        (0x3b64d77e, 0x424801bd, 0x3892742a),
        (0x3af9ff9a, 0x419f28eb, 0x38c90df4),
        (0xbb219f76, 0x426c63e0, 0xb82f07c9),
        (0x39ac640d, 0x407772dc, 0x38b2592b),
        (0x3b4917b0, 0x43ce46c9, 0x36f99101),
        (0xb3d49815, 0x3a90ab65, 0xb8bc1915),
        (0xbd1b46b2, 0x43fff2d1, 0xb89b4eb2),
        (0x3d0b41d3, 0x441248f5, 0x3873b381),
        (0x3c5be870, 0x4373b1b4, 0x3867033f),
        (0xbd472979, 0x441043dd, 0xb8b0b525),
        (0xbb762983, 0x42e89223, 0xb8077af2),
        (0xbacd1c07, 0x43668327, 0xb6e3c9d4),
        (0x3d7459d0, 0x44045524, 0x38ec59cc),
        (0xb9eea926, 0x40864a21, 0xb8e37b9d),
        (0x412848c8, 0x47efbe92, 0x38b3b1d3),
        (0xbd69323a, 0x440659c3, 0xb8de2c59),
        (0x41249c0e, 0x480c570c, 0x389622b4),
        (0xbbf1585d, 0x42e022aa, 0xb889d406),
        (0xbc3d72b1, 0x4387a8ac, 0xb832c09c),
        (0x428a4454, 0x494fd256, 0x38aa521b),
        (0xbbc0fc83, 0x4292de03, 0xb8a831c9),
        (0x3c9b0b51, 0x43bda5bd, 0x38514a41),
        (0xbb6c8fd0, 0x432b4c2f, 0xb7b0c492),
    ];

    #[test]
    fn embedded_ucrt_sample_matches() {
        for &(xb, sb, cb) in SAMPLE_SINCOS {
            let x = f32::from_bits(xb);
            assert_eq!(sinf(x).to_bits(), sb, "sinf({x:?} bits {xb:#010x})");
            assert_eq!(cosf(x).to_bits(), cb, "cosf({x:?} bits {xb:#010x})");
        }
        for &(yb, xb, ab) in SAMPLE_ATAN2 {
            let (y, x) = (f32::from_bits(yb), f32::from_bits(xb));
            assert_eq!(atan2f(y, x).to_bits(), ab, "atan2f({y:?}, {x:?})");
        }
    }

    #[test]
    fn ucrt_recorded_vectors_match_when_present() {
        let dir = std::path::Path::new("/home/nevi/audit/ucrt");
        let sincos_path = dir.join("ucrt_sincos.bin");
        if !sincos_path.exists() {
            eprintln!(
                "skipping UCRT sincos vector check: {} not present \
                 (vectors recorded on the Windows PC; rerun where /home/nevi/audit/ucrt exists)",
                sincos_path.display()
            );
            return;
        }
        let data = std::fs::read(&sincos_path).expect("read ucrt_sincos.bin");
        assert_eq!(data.len() % 12, 0, "ucrt_sincos.bin length");
        let (mut sin_bad, mut cos_bad) = (0u64, 0u64);
        for row in data.as_chunks::<12>().0 {
            let get = |i: usize| {
                u32::from_le_bytes([row[4 * i], row[4 * i + 1], row[4 * i + 2], row[4 * i + 3]])
            };
            let (xb, sb, cb) = (get(0), get(1), get(2));
            let x = f32::from_bits(xb);
            if sinf(x).to_bits() != sb {
                sin_bad += 1;
            }
            if cosf(x).to_bits() != cb {
                cos_bad += 1;
            }
        }
        assert_eq!(
            (sin_bad, cos_bad),
            (0, 0),
            "UCRT sincos mismatches over {} rows",
            data.len() / 12
        );

        let atan2_path = dir.join("ucrt_atan2.bin");
        if !atan2_path.exists() {
            eprintln!(
                "skipping UCRT atan2 vector check: {} not present",
                atan2_path.display()
            );
            return;
        }
        let data = std::fs::read(&atan2_path).expect("read ucrt_atan2.bin");
        assert_eq!(data.len() % 12, 0, "ucrt_atan2.bin length");
        let mut bad = 0u64;
        for row in data.as_chunks::<12>().0 {
            let get = |i: usize| {
                u32::from_le_bytes([row[4 * i], row[4 * i + 1], row[4 * i + 2], row[4 * i + 3]])
            };
            if atan2f(f32::from_bits(get(0)), f32::from_bits(get(1))).to_bits() != get(2) {
                bad += 1;
            }
        }
        assert_eq!(
            bad,
            0,
            "UCRT atan2 mismatches over {} rows",
            data.len() / 12
        );
    }

    #[test]
    fn specials_match_ucrt() {
        assert_eq!(sinf(0.0).to_bits(), 0.0f32.to_bits());
        assert_eq!(sinf(-0.0).to_bits(), (-0.0f32).to_bits());
        assert_eq!(cosf(0.0).to_bits(), 1.0f32.to_bits());
        assert_eq!(cosf(-0.0).to_bits(), 1.0f32.to_bits());
        assert_eq!(sinf(f32::INFINITY).to_bits(), INDEF_NAN_F32);
        assert_eq!(cosf(f32::NEG_INFINITY).to_bits(), INDEF_NAN_F32);
        let nan = f32::from_bits(0x7fc0_0001);
        assert_eq!(sinf(nan).to_bits(), 0x7fc0_0001);
        assert_eq!(
            cosf(f32::from_bits(0x7f80_0001)).to_bits(),
            0x7f80_0001u32 | QUIET_NAN_F32
        );
        assert_eq!(atan2f(0.0, 1.0).to_bits(), 0.0f32.to_bits());
        assert_eq!(atan2f(-0.0, 1.0).to_bits(), (-0.0f32).to_bits());
        assert_eq!(atan2f(0.0, -1.0).to_bits(), (PI_D as f32).to_bits());
        assert_eq!(atan2f(1.0, 0.0).to_bits(), (PI_BY_2_D as f32).to_bits());
        assert_eq!(
            atan2f(f32::INFINITY, 1.0).to_bits(),
            (PI_BY_2_D as f32).to_bits()
        );
        assert_eq!(atan2f(1.0, f32::INFINITY).to_bits(), 0.0f32.to_bits());
        assert_eq!(
            atan2f(f32::INFINITY, f32::INFINITY).to_bits(),
            (PI_BY_4_D as f32).to_bits()
        );
    }
}
