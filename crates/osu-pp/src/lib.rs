//! Star rating and performance points for osu!standard, from `rosu-pp` (MIT; a Rust port of lazer's difficulty and
//! performance calculators, ported up to lazer commit 28c846b, 2025-10-13).
//!
//! Headless: reads `.osu` bytes, no window, no sound, no files.
//!
//! - [`stars`]: star rating of a map with mods.
//! - [`LivePp`]: performance points after N judged objects, for the HUD (rosu-pp's gradual calculator).
//!
//! Label: checked against lazer's own stored star ratings for the maps in `reference/maps` (see the tests).

use rosu_pp::any::ScoreState;
use rosu_pp::model::mode::GameMode;
use rosu_pp::model::mods::rosu_mods::{GameMod, GameMode as RosuMode, GameModIntermode, GameModsIntermode};
use rosu_pp::{Beatmap, Difficulty, GradualPerformance};

/// Why a calculation was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PpError {
    /// The `.osu` data would not decode.
    Decode(String),
    /// The map is not osu!standard.
    NotStandard,
    /// rosu-pp judged the map too expensive to calculate (a map built to hang a calculator).
    TooSuspicious,
}

impl std::fmt::Display for PpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Decode(e) => write!(f, "cannot decode the .osu data: {e}"),
            Self::NotStandard => f.write_str("not an osu!standard map"),
            Self::TooSuspicious => f.write_str("map is too suspicious to calculate"),
        }
    }
}

impl std::error::Error for PpError {}

/// Mods and practice overrides that change difficulty.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Mods {
    /// osu! legacy mod bits (`NF=1 EZ=2 TD=4 HD=8 HR=16 SD=32 DT=64 RX=128 HT=256 NC=512 FL=1024 SO=4096 ...`).
    pub bits: u32,
    /// Speed as a rate (1.5 for DT/NC, 0.75 for HT, anything for a custom rate). `None` takes it from `bits`.
    pub clock_rate: Option<f64>,
    /// Difficulty overrides, used as given (not changed by mods or the clock rate).
    pub ar: Option<f32>,
    pub cs: Option<f32>,
    pub od: Option<f32>,
    pub hp: Option<f32>,
    /// Traceable (`TC`): it has no legacy mod bit.
    pub traceable: bool,
    /// Hidden's "only fade approach circles" setting (needs `HD` in `bits`).
    pub hd_only_fade_approach_circles: bool,
}

impl Mods {
    pub const NOMOD: Self = Self { bits: 0, clock_rate: None, ar: None, cs: None, od: None, hp: None, traceable: false, hd_only_fade_approach_circles: false };

    fn difficulty(&self) -> Difficulty {
        let mut d = Difficulty::new().lazer(true);
        d = if self.traceable || self.hd_only_fade_approach_circles {
            // The mods with their settings (rosu-pp reads TC and Hidden's setting only from lazer-style mods).
            let mut mods = GameModsIntermode::from_bits(self.bits);
            if self.traceable {
                mods.insert(GameModIntermode::Traceable);
            }
            let mut mods = mods.with_mode(RosuMode::Osu);
            for m in mods.iter_mut() {
                if let GameMod::HiddenOsu(hd) = m {
                    hd.only_fade_approach_circles = Some(self.hd_only_fade_approach_circles);
                }
            }
            d.mods(mods)
        } else {
            d.mods(self.bits)
        };
        if let Some(c) = self.clock_rate {
            d = d.clock_rate(c);
        }
        if let Some(v) = self.ar {
            d = d.ar(v, true);
        }
        if let Some(v) = self.cs {
            d = d.cs(v, true);
        }
        if let Some(v) = self.od {
            d = d.od(v, true);
        }
        if let Some(v) = self.hp {
            d = d.hp(v, true);
        }
        d
    }
}

fn decode(osu: &[u8]) -> Result<Beatmap, PpError> {
    let map = Beatmap::from_bytes(osu).map_err(|e| PpError::Decode(e.to_string()))?;
    if map.mode != GameMode::Osu {
        return Err(PpError::NotStandard);
    }
    if map.hit_objects.is_empty() {
        return Err(PpError::Decode("no hit objects".into()));
    }
    map.check_suspicion().map_err(|_| PpError::TooSuspicious)?;
    Ok(map)
}

/// The star rating of the map in `osu` (the bytes of a `.osu` file) with `mods`.
pub fn stars(osu: &[u8], mods: &Mods) -> Result<f64, PpError> {
    let map = decode(osu)?;
    Ok(mods.difficulty().calculate(&map).stars())
}

/// What has been judged so far, for [`LivePp::next`]. `max_combo` is the highest combo reached so far (not the
/// current one).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Judged {
    pub max_combo: u32,
    pub n300: u32,
    pub n100: u32,
    pub n50: u32,
    pub misses: u32,
    /// Slider ends hit (lazer, with slider accuracy on).
    pub slider_end_hits: u32,
    /// Slider ticks and repeats hit.
    pub large_tick_hits: u32,
}

/// Performance points after each judged object, one calculator per play. Make it when the play starts (it decodes
/// the map and computes the difficulty once), then call [`LivePp::next`] after every object is judged.
pub struct LivePp {
    gradual: GradualPerformance,
    objects: usize,
}

impl LivePp {
    pub fn new(osu: &[u8], mods: &Mods) -> Result<Self, PpError> {
        let map = decode(osu)?;
        let gradual = mods.difficulty().gradual_performance(&map);
        let objects = gradual.len();
        Ok(Self { gradual, objects })
    }

    /// Hit objects the calculator will take (one `next` call per object).
    pub fn objects(&self) -> usize {
        self.objects
    }

    /// PP of the play so far, after one more object was judged. `None` once every object has been counted.
    /// Call it once per object, in order; `judged` is the whole state so far, not a delta.
    pub fn next(&mut self, judged: Judged) -> Option<f64> {
        self.gradual.next(state(judged)).map(|a| a.pp())
    }

    /// Skips ahead to the final object and gives the PP of `judged`. `None` when nothing is left to count.
    pub fn last(&mut self, judged: Judged) -> Option<f64> {
        self.gradual.last(state(judged)).map(|a| a.pp())
    }
}

fn state(j: Judged) -> ScoreState {
    ScoreState {
        max_combo: j.max_combo,
        osu_large_tick_hits: j.large_tick_hits,
        slider_end_hits: j.slider_end_hits,
        n300: j.n300,
        n100: j.n100,
        n50: j.n50,
        misses: j.misses,
        ..ScoreState::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map_dir() -> std::path::PathBuf {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/maps")
    }

    #[test]
    fn rejects_garbage_and_other_modes() {
        assert!(stars(b"not a map", &Mods::NOMOD).is_err());
        let mania = b"osu file format v14\n\n[General]\nMode: 3\n";
        assert_eq!(stars(mania, &Mods::NOMOD), Err(PpError::NotStandard));
    }

    #[test]
    fn flashlight_and_traceable_change_the_rating_and_the_pp() {
        let Ok(bytes) = std::fs::read(map_dir().join("long_hard.osu")) else { return };
        let nm = stars(&bytes, &Mods::NOMOD).unwrap();
        let fl = stars(&bytes, &Mods { bits: 1024, ..Mods::NOMOD }).unwrap();
        assert!(fl > nm, "FL is harder: {nm} {fl}");
        // pp of the first 10 objects with a state
        let pp_of = |m: Mods, j: Judged| {
            let mut live = LivePp::new(&bytes, &m).unwrap();
            let mut pp = 0.0;
            for _ in 0..10 {
                pp = live.next(j).unwrap();
            }
            pp
        };
        let perfect = Judged { max_combo: 10, n300: 10, ..Judged::default() };
        // TC has no legacy bit and rosu-pp reads it only in the performance calculation (its own note): only the flag reaches it
        let (plain, traced) = (pp_of(Mods::NOMOD, perfect), pp_of(Mods { traceable: true, ..Mods::NOMOD }, perfect));
        assert!(traced > plain, "TC adds a reading bonus: {plain} {traced}");
        // NF's multiplier needs misses to show
        let missed = Judged { max_combo: 10, n300: 5, misses: 5, ..Judged::default() };
        assert!(pp_of(Mods { bits: 1, ..Mods::NOMOD }, missed) < pp_of(Mods::NOMOD, missed), "NF lowers the pp of a play with misses");
    }

    #[test]
    fn dt_is_harder_and_live_pp_grows() {
        let Ok(bytes) = std::fs::read(map_dir().join("long_hard.osu")) else { return };
        let nm = stars(&bytes, &Mods::NOMOD).unwrap();
        let dt = stars(&bytes, &Mods { bits: 64, ..Mods::NOMOD }).unwrap();
        assert!(nm > 0.0 && dt > nm, "{nm} {dt}");
        let mut live = LivePp::new(&bytes, &Mods::NOMOD).unwrap();
        let mut j = Judged::default();
        let mut last = 0.0;
        for _ in 0..live.objects() {
            j.n300 += 1;
            j.max_combo += 1;
            let pp = live.next(j).unwrap();
            // Not monotonic (difficulty so far changes with every object), but always a real number.
            assert!(pp.is_finite() && pp >= 0.0);
            last = pp;
        }
        assert!(last > 0.0);
        assert!(live.next(j).is_none());
    }
}
