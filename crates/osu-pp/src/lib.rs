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
//! - [`standardised_from_legacy`]: a stable (score v1) total score converted to lazers standardised score
//!   (`StandardisedScoreMigrationTools.UpdateFromLegacy`, osu! only), as lazer stores it for a freshly imported stable play. PROVEN
//!   against the oracle command `legacy-score-convert` (`reference/golden/stable-import/legacy-score-convert.json`, test
//!   `tests/legacy_score_golden.rs`): 333 cases, both totals and the accuracy exact.
//!
//! PROVEN for every mod: `tests/pp_mods_golden.rs` compares stars and pp of 167 mod sets (every mod alone and in combinations) on ten maps with
//! the oracle command `pp-mods` (`reference/golden/pp-mods/`), difficulty to 1e-16 and performance to 1e-13 relative.
//!
//! Mods: every osu!standard mod lazer has is representable in [`Mods`]. The ones that change a calculator are Easy, Hard Rock, Difficulty
//! Adjust, the rate mods (Double Time, Nightcore, Half Time, Daycore, a custom rate), Hidden, Traceable, Flashlight, Touch Device, Relax,
//! Autopilot, Magnetised, Deflate, Blinds, No Fail, Spun Out, Classic, Score V2, Freeze Frame (it stretches the preempt), and Mirror, Random
//! and Target Practice (they rebuild the objects). Every other mod (Sudden Death, Perfect, Strict Tracking, Alternate, Single Tap, Accuracy Challenge, Autoplay, Cinema, the
//! other Fun mods) is read by neither calculator, so it has nothing to pass: the oracle goldens `reference/golden/pp-mods` show it.
//!
//! The "too suspicious" check is rosu-pp's `Beatmap::check_suspicion` for osu!standard (lazer has no such check, only a 10 s time limit
//! on a calculation): object count, length, note density and sliders far off the playfield or with a huge number of repeats.
//!
//! shortcut: Wind Up, Wind Down and Adaptive Speed change the rate while playing; lazer's `CalculateRateWithMods` takes their rate at
//! time 0 (their start value, 1.0 for Wind Up and Wind Down), and so do we (they pass no rate); upgrade if the app plays them.
#[cfg(test)]
pub(crate) fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}


pub mod diff;
pub use diff::StrainPeaks;

mod legacy_score;

pub use legacy_score::{standardised_from_legacy, LegacyScoreConverter, LegacyScoreInput, StandardisedScore};


/// Why a calculation was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PpError {
    /// The `.osu` data would not decode.
    Decode(String),
    /// The map is not osu!standard.
    NotStandard,
    /// The map is too long or has too many objects to calculate (a map built to hang a calculator).
    TooSuspicious,
    /// A legacy score conversion lazer refuses (lazer's `InvalidOperationException`: a beatmap with no hit objects, or a conversion whose
    /// result is negative), or a score shape lazer cannot convert deterministically (Target Practice's drawn seed).
    InvalidScore(String),
}

impl std::fmt::Display for PpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Decode(e) => write!(f, "cannot decode the .osu data: {e}"),
            Self::NotStandard => f.write_str("not an osu!standard map"),
            Self::TooSuspicious => f.write_str("map is too suspicious to calculate"),
            Self::InvalidScore(e) => write!(f, "cannot convert the legacy score: {e}"),
        }
    }
}

impl std::error::Error for PpError {}

/// The settings of the mods that `bits` and the plain fields of [`Mods`] leave out, as a hashable key (floats as their bits): a cache of
/// ratings keyed on the mods (lazer's `DifficultyCacheLookup` compares each mod's settings) tells two seeds, two reflections or two
/// Magnetised strengths apart with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ModSettingsKey {
    plain_rate: bool,
    classic: bool,
    blinds: bool,
    score_v2: bool,
    freeze_frame: bool,
    magnetised: Option<u32>,
    deflate: Option<u32>,
    /// Mirror's reflection: 0 horizontal, 1 vertical, 2 both.
    mirror: Option<u8>,
    /// Random's seed and angle sharpness.
    random: Option<(i32, u32)>,
    /// Target Practice's seed and metronome.
    target_practice: Option<(i32, bool)>,
}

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
    /// Blinds (`BL`): it has no legacy mod bit.
    pub blinds: bool,
    /// Score V2 (`SV2`).
    pub score_v2: bool,
    /// Magnetised (`MG`) with its attraction strength (lazer: `OsuModMagnetised.AttractionStrength`, default 0.5).
    pub magnetised: Option<f32>,
    /// Deflate (`DF`) with its start scale (lazer: `OsuModDeflate.StartScale`, default 2).
    pub deflate: Option<f32>,
    /// Mirror (`MR`), Random (`RD`) and Target Practice (`TP`) with their settings: they rebuild the map's objects (Touch Device is the
    /// legacy bit 4).
    pub mirror: Option<osu_core::MirrorMod>,
    pub random: Option<osu_core::RandomMod>,
    pub target_practice: Option<osu_core::TargetPracticeMod>,
    /// Freeze Frame (`FR`).
    pub freeze_frame: bool,
}

impl Mods {
    /// The legacy bits of the mods that change the map (lazer's `LegacyMods`): no calculator reads them, but `bits` is what the song select's
    /// rating cache is keyed on, so a Random, Mirror or Target Practice play does not get the rating of the plain map. The map mods' settings are
    /// in `osu-library`'s `ModsKey` through [`Mods::settings_key`].
    pub const RANDOM_BIT: u32 = 1 << 21;
    pub const TARGET_BIT: u32 = 1 << 23;
    pub const SCORE_V2_BIT: u32 = 1 << 29;
    pub const MIRROR_BIT: u32 = 1 << 30;

    /// Sets the mods that rebuild the map (Mirror, Random, Target Practice) and their legacy bits.
    pub fn set_map_mods(&mut self, mirror: Option<osu_core::MirrorMod>, random: Option<osu_core::RandomMod>, target_practice: Option<osu_core::TargetPracticeMod>) {
        self.bits &= !(Self::MIRROR_BIT | Self::RANDOM_BIT | Self::TARGET_BIT);
        self.bits |= if mirror.is_some() { Self::MIRROR_BIT } else { 0 } | if random.is_some() { Self::RANDOM_BIT } else { 0 } | if target_practice.is_some() { Self::TARGET_BIT } else { 0 };
        (self.mirror, self.random, self.target_practice) = (mirror, random, target_practice);
    }

    pub const NOMOD: Self = Self {
        bits: 0,
        clock_rate: None,
        plain_rate: false,
        ar: None,
        cs: None,
        od: None,
        hp: None,
        traceable: false,
        hd_only_fade_approach_circles: false,
        classic: false,
        blinds: false,
        score_v2: false,
        magnetised: None,
        deflate: None,
        mirror: None,
        random: None,
        target_practice: None,
        freeze_frame: false,
    };

    /// See [`ModSettingsKey`].
    pub fn settings_key(&self) -> ModSettingsKey {
        ModSettingsKey {
            plain_rate: self.plain_rate,
            classic: self.classic,
            blinds: self.blinds,
            score_v2: self.score_v2,
            freeze_frame: self.freeze_frame,
            magnetised: self.magnetised.map(f32::to_bits),
            deflate: self.deflate.map(f32::to_bits),
            mirror: self.mirror.map(|m| match m.reflection {
                osu_core::MirrorType::Horizontal => 0,
                osu_core::MirrorType::Vertical => 1,
                osu_core::MirrorType::Both => 2,
            }),
            random: self.random.map(|r| (r.seed, r.angle_sharpness.to_bits())),
            target_practice: self.target_practice.map(|t| (t.seed, t.metronome)),
        }
    }

    /// Adds the mod `acronym` with `settings` (lazer's setting names, as `APIMod` writes them: `approach_rate`, or `ApproachRate`; the value as
    /// text) to the set, as lazer's calculators read it (see the module docs for which mods they read). A setting left out is lazer's default.
    /// Every mod of lazer's osu! ruleset is accepted; the ones no calculator reads change nothing. An unknown acronym, a setting that does not
    /// parse, or a Random or Target Practice with no `seed` (the mod would draw one) is an error.
    pub fn apply_code(&mut self, acronym: &str, settings: &[(&str, &str)]) -> Result<(), String> {
        let key = |k: &str| k.chars().filter(|c| *c != '_').collect::<String>().to_ascii_lowercase();
        let get = |name: &str| settings.iter().find(|(k, _)| key(k) == name).map(|(_, v)| *v);
        let number = |name: &str| -> Result<Option<f64>, String> {
            get(name).map(|v| v.parse::<f64>().map_err(|_| format!("{acronym}: setting {name} needs a number, got {v:?}"))).transpose()
        };
        let boolean = |name: &str, default: bool| -> Result<bool, String> {
            match get(name).map(str::to_ascii_lowercase).as_deref() {
                None => Ok(default),
                Some("true") => Ok(true),
                Some("false") => Ok(false),
                Some(v) => Err(format!("{acronym}: setting {name} needs true or false, got {v:?}")),
            }
        };
        let seed = |name: &str| -> Result<i32, String> {
            get(name).ok_or_else(|| format!("{acronym}: needs a seed (lazer draws a random one without)"))?.parse::<i32>().map_err(|_| format!("{acronym}: the seed is no integer"))
        };
        let rate = |default: f64| -> Result<f64, String> { Ok(number("speedchange")?.unwrap_or(default)) };
        let single = |name: &str| -> Result<Option<f32>, String> { Ok(number(name)?.map(|v| v as f32)) };
        match acronym.to_ascii_uppercase().as_str() {
            "NF" => self.bits |= 1,
            "EZ" => self.bits |= 2,
            "TD" => self.bits |= 4,
            "HD" => {
                self.bits |= 8;
                self.hd_only_fade_approach_circles = boolean("onlyfadeapproachcircles", false)?;
            }
            "HR" => self.bits |= 16,
            "DT" => {
                self.bits |= 64;
                self.clock_rate = Some(rate(1.5)?);
            }
            "NC" => {
                self.bits |= 64 | 512;
                self.clock_rate = Some(rate(1.5)?);
            }
            "HT" | "DC" => {
                self.bits |= 256;
                self.clock_rate = Some(rate(0.75)?);
            }
            "RX" => self.bits |= 128,
            "FL" => self.bits |= 1024,
            "SO" => self.bits |= 4096,
            "AP" => self.bits |= 8192,
            "TC" => self.traceable = true,
            "BL" => self.blinds = true,
            "SV2" => {
                self.score_v2 = true;
                self.bits |= Self::SCORE_V2_BIT;
            }
            "FR" => self.freeze_frame = true,
            "CL" => self.classic = boolean("nosliderheadaccuracy", true)?,
            "MG" => self.magnetised = Some(single("attractionstrength")?.unwrap_or(0.5)),
            "DF" => self.deflate = Some(single("startscale")?.unwrap_or(2.0)),
            "DA" => {
                (self.cs, self.ar, self.od, self.hp) = (single("circlesize")?, single("approachrate")?, single("overalldifficulty")?, single("drainrate")?);
            }
            "MR" => {
                let reflection = match get("reflection").map(str::to_ascii_lowercase).as_deref() {
                    None | Some("horizontal" | "0") => osu_core::MirrorType::Horizontal,
                    Some("vertical" | "1") => osu_core::MirrorType::Vertical,
                    Some("both" | "2") => osu_core::MirrorType::Both,
                    Some(v) => return Err(format!("MR: unknown reflection {v:?}")),
                };
                self.mirror = Some(osu_core::MirrorMod { reflection });
                self.bits |= Self::MIRROR_BIT;
            }
            "RD" => {
                self.random = Some(osu_core::RandomMod {
                    seed: seed("seed")?,
                    angle_sharpness: single("anglesharpness")?.unwrap_or(osu_core::RandomMod::ANGLE_SHARPNESS_DEFAULT),
                });
                self.bits |= Self::RANDOM_BIT;
            }
            "TP" => {
                self.target_practice = Some(osu_core::TargetPracticeMod { seed: seed("seed")?, metronome: boolean("metronome", true)? });
                self.bits |= Self::TARGET_BIT;
            }
            // lazer's other osu! mods: neither calculator reads them (Wind Up, Wind Down and Adaptive Speed give their rate at time 0, 1.0)
            "SD" | "PF" | "ST" | "AC" | "AL" | "SG" | "AT" | "CN" | "TR" | "WG" | "SI" | "GR" | "WU" | "WD" | "BR" | "AD" | "MU" | "NS" | "RP" | "AS" | "BU" | "SY" | "DP" | "BM" => {}
            other => return Err(format!("{other} is no mod of lazer's osu! ruleset")),
        }
        Ok(())
    }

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
            relax: self.bits & 128 != 0,
            autopilot: self.bits & 8192 != 0,
            touch_device: self.bits & 4 != 0,
            magnetised: self.magnetised,
            deflate: self.deflate,
            mirror: self.mirror,
            random: self.random,
            target_practice: self.target_practice,
            freeze_frame: self.freeze_frame,
        }
    }

    /// What the performance calculator reads of the mods (lazer: `score.Mods`), for a score with no result yet.
    pub fn perf_score(&self) -> diff::perf::PerfScore {
        diff::perf::PerfScore {
            no_fail: self.bits & 1 != 0,
            relax: self.bits & 128 != 0,
            spun_out: self.bits & 4096 != 0,
            autopilot: self.bits & 8192 != 0,
            traceable: self.traceable,
            blinds: self.blinds,
            classic_slider_accuracy: self.classic,
            score_v2: self.score_v2,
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
    if beatmap.objects.is_empty() {
        return Err(PpError::Decode("no hit objects".into()));
    }
    if too_suspicious(&beatmap.objects) {
        return Err(PpError::TooSuspicious);
    }
    Ok(beatmap)
}

/// rosu-pp's `Beatmap::check_suspicion` for osu!standard (`TooSuspicious::new` and `check_osu`, MIT): too many objects, too long, notes too dense,
/// or too many sliders far outside the playfield or with an absurd number of repeats. The checks run on the playable objects (after the mods,
/// positions as the stacking leaves them out), where rosu-pp reads the file's objects; a mod moves an object by at most the playfield.
fn too_suspicious(objects: &[osu_core::HitObject]) -> bool {
    // rosu-pp: THRESHOLD of `too_many_objects`, `too_long` (DAY_MS), THRESHOLD_1S, THRESHOLD_10S, `suspicious_slider` and `SliderState::eval`
    const MAX_OBJECTS: usize = 500_000;
    const DAY_MS: f64 = 24.0 * 60.0 * 60.0 * 1000.0;
    /// 200 notes per 1 s = 12000 BPM
    const PER_1S: usize = 200;
    /// 500 notes per 10 s = 3000 BPM
    const PER_10S: usize = 500;
    /// osu!'s max position is 131072 and the playfield is 512x384
    const POSITION_LIMIT: f32 = 10_000.0;
    /// osu!'s max repeat count is 9000
    const REPEATS_LIMIT: i32 = 1000;
    const CUTOFF: usize = 128;

    if objects.len() > MAX_OBJECTS {
        return true;
    }
    if let [first, .., last] = objects
        && last.start_time - first.start_time > DAY_MS
    {
        return true;
    }

    let far = |p: osu_core::Vec2| p.x.abs() > POSITION_LIMIT || p.y.abs() > POSITION_LIMIT;
    let (mut repeats_beyond, mut position_beyond) = (0usize, 0usize);
    for (i, h) in objects.iter().enumerate() {
        let dense = (objects.len() > i + PER_1S && objects[i + PER_1S].start_time - h.start_time < 1000.0)
            || (objects.len() > i + PER_10S && objects[i + PER_10S].start_time - h.start_time < 10_000.0);
        if dense {
            return true;
        }
        if let osu_core::HitObjectKind::Slider(s) = &h.kind {
            if s.repeat_count > REPEATS_LIMIT {
                if far(h.position) {
                    return true;
                }
                repeats_beyond += 1;
            } else if far(h.position) {
                position_beyond += 1;
            }
        }
    }
    position_beyond > CUTOFF || repeats_beyond > CUTOFF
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

/// The map's circle size after `mods` (`playableBeatmap.Difficulty.CircleSize`: the accuracy heatmap's object radius), without the difficulty
/// calculation that [`performance_breakdown`] runs.
pub fn circle_size(osu: &[u8], mods: &Mods) -> Result<f32, PpError> {
    Ok(load(osu, &mods.diff_mods())?.difficulty.cs)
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

/// The strain peaks of the map in `osu` with `mods`, in time order (see [`StrainPeaks`] for the time bases):
/// the aim section peaks and the speed object strains the star calculation itself computes on this map.
/// A map with no hit objects gives empty peaks; a map the star calculation refuses is refused here too.
/// lazer: osu.Game/Rulesets/Difficulty/Skills/VariableLengthStrainSkill.cs GetCurrentStrainPeaks, osu.Game.Rulesets.Osu/Difficulty/Skills/Speed.cs ObjectDifficultyOf
pub fn strain_peaks(osu: &[u8], mods: &Mods) -> Result<StrainPeaks, PpError> {
    let d = mods.diff_mods();
    let beatmap = diff::playable(osu, &d).map_err(|e| match e {
        osu_core::Error::Unsupported(m) if m.starts_with("beatmap is for game mode") => PpError::NotStandard,
        e => PpError::Decode(e.to_string()),
    })?;
    if beatmap.objects.is_empty() {
        return Ok(StrainPeaks { aim: Vec::new(), speed: Vec::new() });
    }
    if too_suspicious(&beatmap.objects) {
        return Err(PpError::TooSuspicious);
    }
    Ok(diff::strain_peaks(&beatmap, &d))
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
    /// Timed attributes produced so far, indexed by beatmap object order for O(1) backward lookups.
    cache: Vec<diff::DiffAttributes>,
}

impl LivePp {
    pub fn new(osu: &[u8], mods: &Mods) -> Result<Self, PpError> {
        let d = mods.diff_mods();
        let beatmap = load(osu, &d)?;
        Ok(Self { timed: diff::Timed::new(beatmap, &d), mods: d, score: mods.perf_score(), current: None, cache: Vec::new() })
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
        self.cache.push(attributes);
        self.current = Some(attributes);
        Some(pp)
    }

    /// PP of `judged` using the timed difficulty attributes at beatmap object `index` (`None` if out of bounds).
    /// Advances the timed calculator up to `index` once and caches every intermediate entry so backward lookups are O(1).
    pub fn at(&mut self, index: usize, judged: Judged) -> Option<f64> {
        if index >= self.timed.len() {
            return None;
        }
        while self.cache.len() <= index {
            let attributes = self.timed.advance()?;
            self.cache.push(attributes);
        }
        let attributes = *self.cache.get(index)?;
        self.current = Some(attributes);
        Some(self.pp(&attributes, judged))
    }

    /// Skips ahead to the final object and gives the PP of `judged`. `None` when the map has no objects.
    pub fn last(&mut self, judged: Judged) -> Option<f64> {
        let last_idx = self.timed.len().checked_sub(1)?;
        self.at(last_idx, judged)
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
        crate::manifest_dir().join("../../reference/maps")
    }

    /// A v14 map of circles at the given times.
    fn map_of_circles(times: impl IntoIterator<Item = u64>) -> Vec<u8> {
        let mut s = String::from("osu file format v14\n\n[General]\nMode: 0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n");
        for t in times {
            s.push_str(&format!("256,192,{t},1,0,0:0:0:0:\n"));
        }
        s.into_bytes()
    }

    #[test]
    fn suspicious_maps_are_refused_as_rosu_pp_refuses_them() {
        // 201 notes within a second is more than 12000 BPM (rosu-pp: `too_dense`), 501 within ten seconds more than 3000 BPM
        assert_eq!(stars(&map_of_circles((0..=200).map(|i| 1000 + i * 4)), &Mods::NOMOD), Err(PpError::TooSuspicious));
        assert_eq!(stars(&map_of_circles((0..=500).map(|i| 1000 + i * 19)), &Mods::NOMOD), Err(PpError::TooSuspicious));
        // a map longer than a day
        assert_eq!(stars(&map_of_circles([1000, 90_000_000]), &Mods::NOMOD), Err(PpError::TooSuspicious));
        // 200 notes in a second and 500 in ten are the limits themselves
        assert!(stars(&map_of_circles((0..200).map(|i| 1000 + i * 5)), &Mods::NOMOD).is_ok());
        assert!(stars(&map_of_circles((0..500).map(|i| 1000 + i * 20)), &Mods::NOMOD).is_ok());
    }

    fn obj(time: f64, x: f32, y: f32, kind: osu_core::HitObjectKind) -> osu_core::HitObject {
        osu_core::HitObject {
            start_time: time,
            end_time: time,
            position: osu_core::Vec2::new(x, y),
            stack_height: 0,
            scale: 1.0,
            time_preempt: 0.0,
            time_fade_in: 0.0,
            new_combo: false,
            combo_offset: 0,
            combo_index: 0,
            combo_index_with_offsets: 0,
            index_in_combo: 0,
            last_in_combo: false,
            hit_windows: None,
            kiai: false,
            samples: Vec::new(),
            kind,
        }
    }

    fn circle_at(time: f64, x: f32, y: f32) -> osu_core::HitObject {
        obj(time, x, y, osu_core::HitObjectKind::Circle)
    }

    fn plain_circle(time: f64) -> osu_core::HitObject {
        circle_at(time, 256.0, 192.0)
    }

    fn slider_at(time: f64, x: f32, y: f32, repeat_count: i32) -> osu_core::HitObject {
        obj(
            time,
            x,
            y,
            osu_core::HitObjectKind::Slider(osu_core::Slider {
                path: osu_core::SliderPath::new(Vec::new(), None, true),
                repeat_count,
                slider_velocity_multiplier: 0.0,
                generate_ticks: false,
                tick_distance_multiplier: 0.0,
                velocity: 0.0,
                tick_distance: f64::INFINITY,
                span_duration: 0.0,
                start_time: time,
                end_time: time,
                end_position: osu_core::Vec2::new(x, y),
                nested: Vec::new(),
                node_samples: Vec::new(),
                tail_samples: Vec::new(),
                tick_sample: None,
                sliding_samples: Vec::new(),
            }),
        )
    }

    /// Every limit of rosu-pp's `Beatmap::check_suspicion` (osu!standard) sat on exactly: the limit itself passes, one past it refuses.
    /// `too_suspicious` is tested directly so the 500000-object limit costs no parse; `stars` above covers the same verdicts through a file.
    #[test]
    fn suspicion_limits_sit_exactly_on_rosu_pps_boundaries() {
        // object count: 500000 passes, 500001 refuses (20 ms spacing: no density or length refusal can fire first or instead)
        assert!(!too_suspicious(&(0..500_000).map(|i| plain_circle(i as f64 * 20.0)).collect::<Vec<_>>()), "exactly 500000 objects");
        assert!(too_suspicious(&(0..=500_000).map(|i| plain_circle(i as f64 * 20.0)).collect::<Vec<_>>()), "500001 objects");
        // length: a day exactly passes, a day and a millisecond refuses; fewer than two objects never refuse for length
        assert!(!too_suspicious(&[plain_circle(0.0), plain_circle(86_400_000.0)]), "exactly one day");
        assert!(too_suspicious(&[plain_circle(0.0), plain_circle(86_400_001.0)]), "one day and 1 ms");
        assert!(!too_suspicious(&[plain_circle(1000.0), plain_circle(1000.0 + 86_400_000.0)]), "one day from a nonzero start");
        assert!(too_suspicious(&[plain_circle(1000.0), plain_circle(1000.0 + 86_400_001.0)]), "one day and 1 ms from a nonzero start");
        assert!(!too_suspicious(&[plain_circle(0.0)]), "one object");
        assert!(!too_suspicious(&[]), "no objects");
        // density per second: the 201st note inside 1000 ms refuses, at exactly 1000 ms it passes, and 200 notes at one instant pass (the look-ahead index itself)
        let mut within_1s: Vec<_> = (0..200).map(|i| plain_circle(i as f64 * 4.0)).collect();
        within_1s.push(plain_circle(999.0));
        assert!(too_suspicious(&within_1s), "201 notes within 999 ms");
        let mut at_1s_limit: Vec<_> = (0..200).map(|i| plain_circle(i as f64 * 4.0)).collect();
        at_1s_limit.push(plain_circle(1000.0));
        assert!(!too_suspicious(&at_1s_limit), "201 notes spanning exactly 1000 ms");
        assert!(!too_suspicious(&(0..200).map(|_| plain_circle(0.0)).collect::<Vec<_>>()), "200 notes at one instant");
        // density per ten seconds: the 501st note inside 10000 ms refuses (no 1 s window fires: 20 ms spacing), at exactly 10000 ms it passes, 500 notes pass by the look-ahead index
        assert!(!too_suspicious(&(0..500).map(|i| plain_circle(i as f64 * 20.0)).collect::<Vec<_>>()), "500 notes 20 ms apart");
        let mut within_10s: Vec<_> = (0..500).map(|i| plain_circle(i as f64 * 20.0)).collect();
        within_10s.push(plain_circle(9999.0));
        assert!(too_suspicious(&within_10s), "501 notes within 9999 ms");
        assert!(!too_suspicious(&(0..=500).map(|i| plain_circle(i as f64 * 20.0)).collect::<Vec<_>>()), "501 notes spanning exactly 10000 ms");
        // one slider far out with too many repeats is a red flag at once, on either axis and either side; exactly on the position limit it is not far
        for (x, y) in [(10001.0, 0.0), (-10001.0, 0.0), (0.0, 10001.0), (0.0, -10001.0)] {
            assert!(too_suspicious(&[slider_at(0.0, x, y, 1001)]), "red flag slider at ({x}, {y})");
        }
        for (x, y) in [(10000.0, 0.0), (-10000.0, 0.0), (0.0, 10000.0), (0.0, -10000.0)] {
            assert!(!too_suspicious(&[slider_at(0.0, x, y, 1001)]), "slider exactly on the position limit at ({x}, {y})");
        }
        // far sliders without many repeats: 128 pass, the 129th refuses; sliders exactly on the limit never count
        let far_sliders = |n: usize, x: f32, y: f32| (0..n).map(|i| slider_at(i as f64 * 100.0, x, y, 0)).collect::<Vec<_>>();
        assert!(!too_suspicious(&far_sliders(128, 10001.0, 0.0)), "128 far sliders");
        assert!(too_suspicious(&far_sliders(129, 10001.0, 0.0)), "129 far sliders");
        assert!(too_suspicious(&far_sliders(129, 0.0, -10001.0)), "129 far sliders below");
        assert!(!too_suspicious(&far_sliders(129, 10000.0, 0.0)), "129 sliders exactly on the limit");
        let mut one_far = far_sliders(128, 10000.0, 0.0);
        one_far.push(slider_at(12800.0, 10001.0, 0.0, 0));
        assert!(!too_suspicious(&one_far), "128 on the limit and one past it");
        // near sliders with too many repeats: 128 pass, the 129th refuses; exactly 1000 repeats is not too many
        let repeated = |n: usize, repeats: i32| (0..n).map(|i| slider_at(i as f64 * 100.0, 256.0, 192.0, repeats)).collect::<Vec<_>>();
        assert!(!too_suspicious(&repeated(128, 1001)), "128 sliders with 1001 repeats");
        assert!(too_suspicious(&repeated(129, 1001)), "129 sliders with 1001 repeats");
        assert!(!too_suspicious(&repeated(129, 1000)), "129 sliders with exactly 1000 repeats");
        // both counters at the cutoff pass together; circles far out count for neither
        let mut both_at_cutoff = far_sliders(128, 0.0, 10001.0);
        both_at_cutoff.extend((0..128).map(|i| slider_at(12800.0 + i as f64 * 100.0, 256.0, 192.0, 1001)));
        assert!(!too_suspicious(&both_at_cutoff), "128 far and 128 repeated sliders");
        assert!(!too_suspicious(&(0..129).map(|i| circle_at(i as f64 * 100.0, 20000.0, 20000.0)).collect::<Vec<_>>()), "129 far circles");
    }

    /// `Mods::perf_score` carries the three flags lazers performance calculator reads from a score and no other test pins (the pp-mods
    /// goldens are skipped by the mutation runs, and Autopilot's score flag changes nothing the difficulty side does not already).
    #[test]
    fn perf_score_carries_autopilot_blinds_and_score_v2() {
        let ap = Mods { bits: 8192, ..Mods::NOMOD }.perf_score();
        assert!(ap.autopilot && !ap.blinds && !ap.score_v2, "AP bits: {ap:?}");
        let bl = Mods { blinds: true, ..Mods::NOMOD }.perf_score();
        assert!(bl.blinds && !bl.autopilot && !bl.score_v2, "BL flag: {bl:?}");
        let sv2 = Mods { score_v2: true, ..Mods::NOMOD }.perf_score();
        assert!(sv2.score_v2 && !sv2.autopilot && !sv2.blinds, "SV2 flag: {sv2:?}");
        let none = Mods::NOMOD.perf_score();
        assert!(!none.autopilot && !none.blinds && !none.score_v2, "no mods: {none:?}");
        assert!(!Mods { bits: 128, ..Mods::NOMOD }.perf_score().autopilot, "Relax is not Autopilot");
        let mut coded = Mods::NOMOD;
        coded.apply_code("AP", &[]).unwrap();
        coded.apply_code("BL", &[]).unwrap();
        coded.apply_code("SV2", &[]).unwrap();
        let coded = coded.perf_score();
        assert!(coded.autopilot && coded.blinds && coded.score_v2, "by code: {coded:?}");
    }

    /// AP, BL and SV2 change the pp where lazer changes it (oracle `pp-mods`, map `long_hard`: NM 401.65142073347357, BL
    /// 1313.5044851657644, AP 146.8699112181267, CL 396.06181596590375; SV2 alone equals NM there, because lazer only reads SV2
    /// with Classic slider accuracy or a legacy score, `OsuPerformanceCalculator`).
    #[test]
    fn autopilot_blinds_and_score_v2_change_the_pp_where_lazer_says_they_do() {
        let Ok(bytes) = std::fs::read(map_dir().join("long_hard.osu")) else { return };
        let perfect_pp = |mods: Mods| performance_breakdown(&bytes, &mods, &mods.perf_score()).unwrap().perfect.total;
        let close = |got: f64, want: f64| (got - want).abs() <= 1e-9 * want.abs().max(1.0);
        let nm = perfect_pp(Mods::NOMOD);
        assert!(close(nm, 401.65142073347357), "NM perfect pp {nm}");
        let bl = perfect_pp(Mods { blinds: true, ..Mods::NOMOD });
        assert!(close(bl, 1313.5044851657644) && bl > nm, "BL perfect pp {bl} vs NM {nm}");
        let ap = perfect_pp(Mods { bits: 8192, ..Mods::NOMOD });
        assert!(close(ap, 146.8699112181267) && ap < nm, "AP perfect pp {ap} vs NM {nm}");
        let sv2 = perfect_pp(Mods { score_v2: true, ..Mods::NOMOD });
        assert!(close(sv2, nm), "SV2 alone changes no pp value in lazer's goldens: {sv2} vs NM {nm}");
        let cl = perfect_pp(Mods { classic: true, ..Mods::NOMOD });
        assert!(close(cl, 396.06181596590375), "CL perfect pp {cl}");
        let sv2_cl = perfect_pp(Mods { classic: true, score_v2: true, ..Mods::NOMOD });
        assert!(sv2_cl > cl + 1.0, "SV2 with Classic counts slider ends in accuracy again: CL {cl}, SV2+CL {sv2_cl}");
        // the score-side AP flag alone zeroes the aim value (lazer: `OsuPerformanceCalculator` reads Autopilot from the score's mods);
        // with AP the difficulty side zeroes the aim difficulty as well, which the golden above already pins
        let ap_flags = Mods { bits: 8192, ..Mods::NOMOD }.perf_score();
        let scored = performance_breakdown(&bytes, &Mods::NOMOD, &ap_flags).unwrap();
        assert_eq!(scored.perfect.aim, 0.0, "AP score flag on a no-mod difficulty");
        assert!(scored.perfect.total < nm, "AP score flag lowers the total: {} vs NM {nm}", scored.perfect.total);
    }

    #[test]
    fn mods_are_read_from_codes_and_settings() {
        let mut m = Mods::NOMOD;
        m.apply_code("DT", &[("speed_change", "1.3")]).unwrap();
        m.apply_code("HD", &[("only_fade_approach_circles", "True")]).unwrap();
        m.apply_code("DA", &[("ApproachRate", "9.5"), ("circle_size", "6")]).unwrap();
        m.apply_code("BL", &[]).unwrap();
        m.apply_code("MG", &[]).unwrap();
        assert_eq!((m.clock_rate, m.bits & 8 != 0, m.hd_only_fade_approach_circles), (Some(1.3), true, true));
        assert_eq!((m.ar, m.cs, m.od), (Some(9.5), Some(6.0), None));
        assert!(m.blinds && m.magnetised == Some(0.5));
        // a mod with no effect on either calculator is accepted and changes nothing
        let before = m;
        for code in ["SD", "PF", "ST", "AC", "AL", "SG", "AT", "CN", "WG", "BM"] {
            m.apply_code(code, &[]).unwrap();
        }
        assert_eq!(m, before);
        // the map mods need a seed (lazer draws one without), and a code of another ruleset is an error
        assert!(m.apply_code("RD", &[]).is_err() && m.apply_code("TP", &[]).is_err() && m.apply_code("XX", &[]).is_err());
        m.apply_code("RD", &[("seed", "5")]).unwrap();
        assert!(m.bits & Mods::RANDOM_BIT != 0 && m.random.is_some());
        // Relax, Autopilot, Spun Out and Touch Device are the legacy bits
        let mut m = Mods::NOMOD;
        for code in ["RX", "SO", "TD"] {
            m.apply_code(code, &[]).unwrap();
        }
        assert_eq!(m.bits, 128 | 4096 | 4);
        assert!(m.perf_score().relax && m.perf_score().spun_out);
    }

    #[test]
    fn relax_and_autopilot_zero_the_skills_lazer_zeroes() {
        let Ok(bytes) = std::fs::read(map_dir().join("long_hard.osu")) else { return };
        let rx = attributes(&bytes, &Mods { bits: 128, ..Mods::NOMOD }).unwrap();
        let ap = attributes(&bytes, &Mods { bits: 8192, ..Mods::NOMOD }).unwrap();
        assert_eq!(rx.speed, 0.0, "Relax has no speed skill");
        assert_eq!(ap.aim, 0.0, "Autopilot has no aim skill");
        assert!(rx.aim > 0.0 && ap.speed > 0.0);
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

    #[test]
    fn live_pp_last_populates_cache_for_subsequent_at() {
        let Ok(bytes) = std::fs::read(map_dir().join("long_hard.osu")) else { return };
        let mut live = LivePp::new(&bytes, &Mods::NOMOD).unwrap();
        let j = Judged { max_combo: 10, n300: 10, ..Judged::default() };
        let last_pp = live.last(j).expect("last() must return Some");
        let first_pp = live.at(0, j).expect("at(0) after last() must return Some");

        let mut fresh = LivePp::new(&bytes, &Mods::NOMOD).unwrap();
        let want_first = fresh.at(0, j).unwrap();
        let want_last = fresh.at(fresh.objects() - 1, j).unwrap();
        assert!((last_pp - want_last).abs() < 1e-12);
        assert!((first_pp - want_first).abs() < 1e-12);
    }
}
