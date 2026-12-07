//! `osu.Framework.Utils.RNG`: one static `System.Random`. The oracle replaces its implementation with that of `new Random(20261204)`
//! (`UiTreeCommand.SeedFrameworkRng`), which is .NET's compatibility generator for explicit seeds (Knuth's subtractive generator,
//! `Net5CompatSeedImpl`); this is a port of it, so every draw gives the oracle's value.

use std::cell::RefCell;

/// The seed the oracle pins (`UiTreeCommand.Run`: `SeedFrameworkRng(20261204)`).
pub const ORACLE_SEED: i32 = 20261204;

const MBIG: i32 = i32::MAX;
const MSEED: i32 = 161_803_398;

/// .NET `System.Random(seed)` (`Net5CompatSeedImpl`).
#[derive(Clone)]
pub struct DotNetRandom {
    seed_array: [i32; 56],
    inext: usize,
    inextp: usize,
    /// How many numbers were drawn (a diagnostic: the oracle's sequence is compared by draw index).
    draws: u64,
}

impl DotNetRandom {
    pub fn new(seed: i32) -> DotNetRandom {
        let mut a = [0i32; 56];
        let subtraction = if seed == i32::MIN { i32::MAX } else { seed.abs() };
        let mut mj = MSEED - subtraction;
        a[55] = mj;
        let mut mk = 1i32;
        let mut ii = 0usize;
        for _ in 1..55 {
            ii += 21;
            if ii >= 55 {
                ii -= 55;
            }
            a[ii] = mk;
            mk = mj.wrapping_sub(mk);
            if mk < 0 {
                mk = mk.wrapping_add(MBIG);
            }
            mj = a[ii];
        }
        for _ in 1..5 {
            for i in 1..56 {
                let mut n = i + 30;
                if n >= 55 {
                    n -= 55;
                }
                a[i] = a[i].wrapping_sub(a[1 + n]);
                if a[i] < 0 {
                    a[i] = a[i].wrapping_add(MBIG);
                }
            }
        }
        DotNetRandom { seed_array: a, inext: 0, inextp: 21, draws: 0 }
    }

    fn internal_sample(&mut self) -> i32 {
        self.draws += 1;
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

    /// `Random.NextDouble()`
    pub fn next_double(&mut self) -> f64 {
        self.internal_sample() as f64 * (1.0 / MBIG as f64)
    }

    /// `Random.Next(maxValue)`
    pub fn next_int(&mut self, max: i32) -> i32 {
        (self.next_double() * max as f64) as i32
    }
}

thread_local! {
    static SHARED: RefCell<DotNetRandom> = RefCell::new(DotNetRandom::new(ORACLE_SEED));
}

/// Reseeds the shared generator (a new run starts from the oracle's seed).
pub fn reseed(seed: i32) {
    SHARED.with(|r| *r.borrow_mut() = DotNetRandom::new(seed));
}

/// How many numbers the shared generator has produced since it was seeded.
pub fn draw_count() -> u64 {
    SHARED.with(|r| r.borrow().draws)
}

/// `RNG.NextDouble()`
pub fn next_double() -> f64 {
    SHARED.with(|r| r.borrow_mut().next_double())
}

/// `RNG.NextDouble(maxValue)`
pub fn next_double_max(max: f64) -> f64 {
    next_double() * max
}

/// `RNG.NextDouble(minValue, maxValue)`
pub fn next_double_range(min: f64, max: f64) -> f64 {
    min + next_double() * (max - min)
}

/// `RNG.NextSingle()`
pub fn next_single() -> f32 {
    next_double() as f32
}

/// `RNG.Next(maxValue)`
pub fn next_int(max: i32) -> i32 {
    SHARED.with(|r| r.borrow_mut().next_int(max))
}

/// `RNG.Next(minValue, maxValue)`
pub fn next_int_range(min: i32, max: i32) -> i32 {
    next_int(max - min) + min
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first oracle hover sound (`pause-events`, t = 300) has frequency 1 + RNG.NextDouble(-0.02, 0.02) = 0.9920478885863199: it is
    /// one of the draws of the pinned sequence (the tree built before it takes a number of draws).
    #[test]
    fn oracle_sequence_contains_first_hover_frequency() {
        let mut r = DotNetRandom::new(ORACLE_SEED);
        let mut found = None;
        for i in 0..2000 {
            let f = 0.98 + r.next_double() * (1.02 - 0.98);
            if f == 0.9920478885863199 {
                found = Some(i);
                break;
            }
        }
        assert!(found.is_some(), "the pinned RNG sequence does not produce the first hover frequency");
        println!("first hover frequency is draw {found:?}");
    }

    #[test]
    fn locate_oracle_frequencies() {
        let vals = [0.9920478885863199f64, 1.0021684955349976, 1.0133333356647443, 0.9987754440953841, 1.0055766673888529, 0.799054049958689, 0.9926048772235424];
        for v in vals {
            let mut r = DotNetRandom::new(ORACLE_SEED);
            let mut hits = Vec::new();
            for i in 0..1500 {
                let d = r.next_double();
                for var in [0.2f64, 0.1, 0.05, 0.04, 0.02, 0.01, 0.5, 0.25] {
                    if 1.0 - var + d * 2.0 * var == v || (1.0 - var) + d * ((1.0 + var) - (1.0 - var)) == v {
                        hits.push((i, var));
                    }
                }
            }
            println!("{v}: {hits:?}");
        }
    }
}
