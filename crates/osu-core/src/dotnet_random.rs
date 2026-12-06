//! `System.Random(int seed)` of .NET, so a seed gives the same numbers as lazer's Random, Target Practice and Mirror mods.
//!
//! .NET: `System.Random` with a seed uses `Net5CompatSeedImpl` (`CompatPrng`), Knuth's subtractive generator. `NextDouble` is
//! `InternalSample() * (1.0 / int.MaxValue)`. The unseeded generator is a different algorithm and is not needed here: lazer's mods
//! always seed (`Seed.Value ??= RNG.Next()`).

const MBIG: i32 = i32::MAX;
const MSEED: i32 = 161_803_398;

/// .NET's seeded `System.Random`.
#[derive(Clone, Debug)]
pub struct DotNetRandom {
    seed_array: [i32; 56],
    inext: usize,
    inextp: usize,
}

impl DotNetRandom {
    /// `new Random(seed)`.
    pub fn new(seed: i32) -> Self {
        let mut seed_array = [0i32; 56];
        let subtraction = if seed == i32::MIN { i32::MAX } else { seed.abs() };
        let mut mj = MSEED - subtraction;
        seed_array[55] = mj;
        let mut mk = 1i32;
        let mut ii = 0usize;
        for _ in 1..55 {
            ii += 21;
            if ii >= 55 {
                ii -= 55;
            }
            seed_array[ii] = mk;
            mk = mj.wrapping_sub(mk);
            if mk < 0 {
                mk = mk.wrapping_add(MBIG);
            }
            mj = seed_array[ii];
        }
        for _ in 1..5 {
            for i in 1..56 {
                let mut n = i + 30;
                if n >= 55 {
                    n -= 55;
                }
                seed_array[i] = seed_array[i].wrapping_sub(seed_array[1 + n]);
                if seed_array[i] < 0 {
                    seed_array[i] = seed_array[i].wrapping_add(MBIG);
                }
            }
        }
        DotNetRandom { seed_array, inext: 0, inextp: 21 }
    }

    fn internal_sample(&mut self) -> i32 {
        let mut loc_inext = self.inext + 1;
        if loc_inext >= 56 {
            loc_inext = 1;
        }
        let mut loc_inextp = self.inextp + 1;
        if loc_inextp >= 56 {
            loc_inextp = 1;
        }
        let mut ret = self.seed_array[loc_inext].wrapping_sub(self.seed_array[loc_inextp]);
        if ret == MBIG {
            ret -= 1;
        }
        if ret < 0 {
            ret = ret.wrapping_add(MBIG);
        }
        self.seed_array[loc_inext] = ret;
        self.inext = loc_inext;
        self.inextp = loc_inextp;
        ret
    }

    /// `Random.NextDouble()`: 0 up to (not including) 1.
    pub fn next_double(&mut self) -> f64 {
        self.internal_sample() as f64 * (1.0 / MBIG as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Values of `new Random(seed).NextDouble()` printed by lazer's runtime (`lazer-oracle mod-probe`); the full 24-value streams are
    /// compared in `tests/it/mod_goldens.rs`.
    #[test]
    fn a_seed_gives_the_stream_of_dotnet() {
        let first = |seed: i32, n: usize| {
            let mut r = DotNetRandom::new(seed);
            (0..n).map(|_| r.next_double()).last().unwrap()
        };
        assert_eq!(first(0, 1), 0.7262432699679598);
        assert_eq!(first(0, 24), 0.032625198379450104);
        assert_eq!(first(12345, 24), 0.707505481181436);
        assert_eq!(first(-7, 24), 0.4780463536633394);
        assert_eq!(first(987654321, 24), 0.2727602395567858);
        // int.MaxValue: the seed's absolute value is used, and it equals seed 0 apart from the last digits
        assert_eq!(first(i32::MAX, 24), 0.032625194654159806);
    }
}
