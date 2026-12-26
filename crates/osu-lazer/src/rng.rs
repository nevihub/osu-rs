//! `osu.Framework.Utils.RNG`: one static `System.Random`. The oracle replaces its implementation with that of `new Random(20261204)`
//! (`UiTreeCommand.SeedFrameworkRng`), which is .NET's compatibility generator for explicit seeds (Knuth's subtractive generator,
//! `Net5CompatSeedImpl`). osu-core has the port of it, so every draw gives the oracle's value.

pub use osu_core::DotNetRandom;
use std::cell::RefCell;

/// The seed the oracle pins (`UiTreeCommand.Run`: `SeedFrameworkRng(20261204)`).
pub const ORACLE_SEED: i32 = 20261204;

thread_local! {
    /// The generator, and how many numbers were drawn (a diagnostic: the oracle's sequence is compared by draw index).
    static SHARED: RefCell<(DotNetRandom, u64)> = RefCell::new((DotNetRandom::new(ORACLE_SEED), 0));
}

/// One draw from the shared generator.
fn draw<T>(next: impl FnOnce(&mut DotNetRandom) -> T) -> T {
    SHARED.with(|r| {
        let (rng, draws) = &mut *r.borrow_mut();
        *draws += 1;
        next(rng)
    })
}

/// Reseeds the shared generator (a new run starts from the oracle's seed).
pub fn reseed(seed: i32) {
    SHARED.with(|r| *r.borrow_mut() = (DotNetRandom::new(seed), 0));
}

/// How many numbers the shared generator has produced since it was seeded.
pub fn draw_count() -> u64 {
    SHARED.with(|r| r.borrow().1)
}

/// `RNG.NextDouble()`
pub fn next_double() -> f64 {
    draw(DotNetRandom::next_double)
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
    draw(|r| r.next_int(max))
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
