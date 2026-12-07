//! Star rating and performance points for osu!standard.
//!
//! Headless: reads `.osu` bytes, no window, no sound, no files.
//!
//! - [`stars`] and [`attributes`]: star rating and skill ratings of a map with mods, ported from lazer's `OsuDifficultyCalculator`
//!   (module [`diff`], MIT). PROVEN against the oracle command
//!   `stars` (`reference/golden/<map>.stars.json`, test `tests/stars_golden.rs`).
//! - [`performance_breakdown`] and [`LivePp`]: performance points, ported from lazer's `OsuPerformanceCalculator` (and, for Classic
//!   scores with a legacy total score, `OsuLegacyScoreMissCalculator`) onto the same difficulty code. PROVEN against the oracle commands
//!   `perf` (`reference/golden/<map>.perf.json`, `tests/perf_golden.rs`) and `pp-state` (`reference/golden/<map>.pp-state.json`,
//!   `tests/pp_state_golden.rs`: the difficulty after N objects as `PerformancePointsCounter` reads it, and the pp of made-up scores of those).
//!
//! shortcut: Blinds is not ported (its pp bonuses), and a map is refused as too suspicious only by its object count and length (rosu-pp
//! also looked at note density and sliders); upgrade when either matters.

pub mod diff;


/// Why a calculation was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PpError {
    /// The `.osu` data would not decode.
    Decode(String),
    /// The map is not osu!standard.
    NotStandard,
    /// The map is too long or has too many objects to calculate (a map built to hang a calculator).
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
    /// `clock_rate` is a plain speed change (osu-rs's practice speed with no DT, NC, HT or DC): the difficulty uses it, the legacy score
    /// multiplier, which lazer takes from the mods, does not.
    pub plain_rate: bool,
    /// Difficulty overrides, used as given (not changed by mods or the clock rate).
    pub ar: Option<f32>,
    pub cs: Option<f32>,
    pub od: Option<f32>,
    pub hp: Option<f32>,
    /// Traceable (`TC`): it has no legacy mod bit.
    pub traceable: bool,
    /// Hidden's "only fade approach circles" setting (needs `HD` in `bits`).
    pub hd_only_fade_approach_circles: bool,
    /// Classic (`CL`) with lazer's default settings, "no slider head accuracy" on: it has no legacy mod bit.
    pub classic: bool,
}

impl Mods {
    pub const NOMOD: Self = Self { bits: 0, clock_rate: None, plain_rate: false, ar: None, cs: None, od: None, hp: None, traceable: false, hd_only_fade_approach_circles: false, classic: false };

    /// The mods as lazer's difficulty calculator takes them. The rate is `clock_rate`, or from the legacy bits (DT, NC 1.5; HT 0.75).
    fn diff_mods(&self) -> diff::DiffMods {
        let rate = self.clock_rate.unwrap_or(if self.bits & (64 | 512) != 0 {
            1.5
        } else if self.bits & 256 != 0 {
            0.75
        } else {
            1.0
        });
        diff::DiffMods {
            easy: self.bits & 2 != 0,
            hard_rock: self.bits & 16 != 0,
            hidden: self.bits & 8 != 0,
            hidden_only_fade_approach_circles: self.hd_only_fade_approach_circles,
            flashlight: self.bits & 1024 != 0,
            clock_rate: rate,
            plain_rate: self.plain_rate,
            overrides: osu_core::DifficultyOverrides { cs: self.cs, ar: self.ar, od: self.od, hp: self.hp },
        }
    }

    /// What the performance calculator reads of the mods (lazer: `score.Mods`), for a score with no result yet.
    fn perf_score(&self) -> diff::perf::PerfScore {
        diff::perf::PerfScore {
            no_fail: self.bits & 1 != 0,
            relax: self.bits & 128 != 0,
            spun_out: self.bits & 4096 != 0,
            autopilot: self.bits & 8192 != 0,
            traceable: self.traceable,
            classic_slider_accuracy: self.classic,
            ..diff::perf::PerfScore::default()
        }
    }
}

/// The playable beatmap of `osu` for `mods`, refused when it is not osu!standard, empty or too big to calculate.
fn load(osu: &[u8], mods: &diff::DiffMods) -> Result<osu_core::PlayableBeatmap, PpError> {
    let beatmap = diff::playable(osu, mods).map_err(|e| match e {
        osu_core::Error::Unsupported(m) if m.starts_with("beatmap is for game mode") => PpError::NotStandard,
        e => PpError::Decode(e.to_string()),
    })?;
    let [first, .., last] = beatmap.objects.as_slice() else {
        return if beatmap.objects.is_empty() { Err(PpError::Decode("no hit objects".into())) } else { Ok(beatmap) };
    };
    // rosu-pp's `check_suspicion` limits (object count and length)
    const MAX_OBJECTS: usize = 500_000;
    const DAY_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;
    if beatmap.objects.len() > MAX_OBJECTS || last.start_time - first.start_time > DAY_MS {
        return Err(PpError::TooSuspicious);
    }
    Ok(beatmap)
}

/// The star rating of the map in `osu` (the bytes of a `.osu` file) with `mods`: lazer's `OsuDifficultyCalculator`.
pub fn stars(osu: &[u8], mods: &Mods) -> Result<f64, PpError> {
    Ok(attributes(osu, mods)?.stars)
}

/// The difficulty attributes of a calculation (what lazer's `OsuDifficultyAttributes` holds, the ones the tests compare).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Attributes {
    pub stars: f64,
    pub max_combo: u32,
    pub aim: f64,
    pub speed: f64,
    /// `None` without the Flashlight mod.
    pub flashlight: Option<f64>,
    pub reading: f64,
    pub slider_factor: f64,
    pub speed_note_count: f64,
    pub aim_difficult_slider_count: f64,
    pub aim_difficult_strain_count: f64,
    pub speed_difficult_strain_count: f64,
    pub reading_difficult_note_count: f64,
}

/// lazer: `PerformanceBreakdown`: the performance of a score and of a perfect play of the same map and mods.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Breakdown {
    pub performance: diff::perf::PerfAttributes,
    pub perfect: diff::perf::PerfAttributes,
    /// The map's circle size after the mods (`playableBeatmap.Difficulty.CircleSize`).
    pub circle_size: f32,
}

/// lazer: `PerformanceBreakdownChart.computePerformance` (with `BeatmapDifficultyCache.computeDifficulty`'s perfect score): the pp of
/// `score` on the map in `osu` with `mods`, and of a perfect play (every object a great, every nested object hit, the full combo).
pub fn performance_breakdown(osu: &[u8], mods: &Mods, score: &diff::perf::PerfScore) -> Result<Breakdown, PpError> {
    let d = mods.diff_mods();
    let beatmap = load(osu, &d)?;
    let a = diff::calculate(&beatmap, &d);
    let performance = diff::perf::calculate(&beatmap, &d, &a, score);
    let objects = (a.hit_circle_count + a.slider_count + a.spinner_count) as i32;
    let perfect_score = diff::perf::PerfScore {
        accuracy: 1.0,
        max_combo: a.max_combo as i32,
        great: objects,
        ok: 0,
        meh: 0,
        miss: 0,
        slider_tail_hit: a.slider_count as i32,
        large_tick_miss: 0,
        ..*score
    };
    let perfect = diff::perf::calculate(&beatmap, &d, &a, &perfect_score);
    Ok(Breakdown { performance, perfect, circle_size: beatmap.difficulty.cs })
}

/// The difficulty attributes of the map in `osu` with `mods`, from lazer's `OsuDifficultyCalculator` (see [`diff`]).
pub fn attributes(osu: &[u8], mods: &Mods) -> Result<Attributes, PpError> {
    let d = mods.diff_mods();
    let beatmap = load(osu, &d)?;
    let a = diff::calculate(&beatmap, &d);
    Ok(Attributes {
        stars: a.star_rating,
        max_combo: a.max_combo,
        aim: a.aim_difficulty,
        speed: a.speed_difficulty,
        flashlight: a.flashlight_difficulty,
        reading: a.reading_difficulty,
        slider_factor: a.slider_factor,
        speed_note_count: a.speed_note_count,
        aim_difficult_slider_count: a.aim_difficult_slider_count,
        aim_difficult_strain_count: a.aim_difficult_strain_count,
        speed_difficult_strain_count: a.speed_difficult_strain_count,
        reading_difficult_note_count: a.reading_difficult_note_count,
    })
}

/// What has been judged so far, for [`LivePp::next`]. `max_combo` is the highest combo reached so far (not the
/// current one).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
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
    /// Slider ticks and repeats missed (lazer: `LargeTickMiss`).
    pub large_tick_misses: u32,
    /// lazer: `ScoreProcessor.Accuracy`. `None` takes it from the counts, as the oracle's `perf` shapes do (a 300 is 1, a 100 a third, a 50 a sixth).
    pub accuracy: Option<f64>,
    /// lazer: `ScoreInfo.LegacyTotalScore`: the total score of a score set on stable and imported (`None` for a play of this client). With
    /// Classic's slider setting it makes the miss estimate come from the score (`OsuLegacyScoreMissCalculator`).
    pub legacy_total_score: Option<i64>,
}

impl Judged {
    fn accuracy(&self) -> f64 {
        self.accuracy.unwrap_or_else(|| {
            let judged = self.n300 + self.n100 + self.n50 + self.misses;
            if judged == 0 { 1.0 } else { (f64::from(self.n300) * 300.0 + f64::from(self.n100) * 100.0 + f64::from(self.n50) * 50.0) / (f64::from(judged) * 300.0) }
        })
    }
}

/// Performance points after each judged object, one calculator per play. Make it when the play starts (it decodes
/// the map and builds the difficulty objects once), then call [`LivePp::next`] after every object is judged: the difficulty after N objects
/// is made as the play reaches it, as lazer's `PerformancePointsCounter` reads it from `CalculateTimed`.
pub struct LivePp {
    timed: diff::Timed,
    mods: diff::DiffMods,
    /// The mods' part of the score.
    score: diff::perf::PerfScore,
    /// The attributes of the last object counted.
    current: Option<diff::DiffAttributes>,
}

impl LivePp {
    pub fn new(osu: &[u8], mods: &Mods) -> Result<Self, PpError> {
        let d = mods.diff_mods();
        let beatmap = load(osu, &d)?;
        Ok(Self { timed: diff::Timed::new(beatmap, &d), mods: d, score: mods.perf_score(), current: None })
    }

    /// Hit objects the calculator will take (one `next` call per object).
    pub fn objects(&self) -> usize {
        self.timed.len()
    }

    /// PP of the play so far, after one more object was judged. `None` once every object has been counted.
    /// Call it once per object, in order; `judged` is the whole state so far, not a delta.
    pub fn next(&mut self, judged: Judged) -> Option<f64> {
        let attributes = self.timed.advance()?;
        let pp = self.pp(&attributes, judged);
        self.current = Some(attributes);
        Some(pp)
    }

    /// Skips ahead to the final object and gives the PP of `judged`. `None` when nothing is left to count.
    pub fn last(&mut self, judged: Judged) -> Option<f64> {
        let attributes = self.timed.last()?;
        let pp = self.pp(&attributes, judged);
        self.current = Some(attributes);
        Some(pp)
    }

    /// The difficulty attributes after the objects counted so far (`None` before the first).
    pub fn attributes(&self) -> Option<&diff::DiffAttributes> {
        self.current.as_ref()
    }

    /// PP of another state of the play at the objects counted so far (the same attributes as the last [`LivePp::next`]); `None` before the first.
    pub fn current(&self, judged: Judged) -> Option<f64> {
        self.current_performance(judged).map(|p| p.total)
    }

    /// [`LivePp::current`] with every attribute of lazer's `OsuPerformanceAttributes`.
    pub fn current_performance(&self, judged: Judged) -> Option<diff::perf::PerfAttributes> {
        self.current.as_ref().map(|a| self.performance(a, judged))
    }

    /// lazer: `PerformancePointsCounter.onJudgementChanged`: `performanceCalculator.Calculate(scoreInfo, attributes).Total`.
    fn pp(&self, attributes: &diff::DiffAttributes, j: Judged) -> f64 {
        self.performance(attributes, j).total
    }

    fn performance(&self, attributes: &diff::DiffAttributes, j: Judged) -> diff::perf::PerfAttributes {
        let score = diff::perf::PerfScore {
            accuracy: j.accuracy(),
            max_combo: j.max_combo as i32,
            great: j.n300 as i32,
            ok: j.n100 as i32,
            meh: j.n50 as i32,
            miss: j.misses as i32,
            slider_tail_hit: j.slider_end_hits as i32,
            large_tick_miss: j.large_tick_misses as i32,
            legacy_total_score: j.legacy_total_score,
            ..self.score
        };
        diff::perf::calculate(self.timed.beatmap(), &self.mods, attributes, &score)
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
        // TC has no legacy bit: the flag reaches the difficulty and the performance side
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
