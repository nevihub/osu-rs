//! What the results screen is given: lazer's `ScoreInfo` (the part the screen reads), the beatmap it was set on, and the hit events.
//!
//! lazer: osu.Game/Scoring/ScoreInfo.cs ScoreInfo, osu.Game/Scoring/ScoreRank.cs ScoreRank, osu.Game/Scoring/ScoreInfoExtensions.cs
//! (`GetStatisticsForDisplay`, `GetMaximumAchievableCombo`), osu.Game/Rulesets/Ruleset.cs `GetHitResultsForDisplay`,
//! osu.Game.Rulesets.Osu/OsuRuleset.cs (`GetValidHitResults`, `GetDisplayNameForHitResult`),
//! osu.Game/Rulesets/Scoring/ScoreProcessor.cs (`AccuracyCutoffFromRank`), osu.Game/Rulesets/Scoring/HitResult.cs (`Order`).
//!
//! The app builds a [`ResultsScore`] from its `osu-judge` results (counts per hit result, maximum combo, accuracy, total score, mods) and
//! its hit events; nothing here depends on the window.

use osu_judge::HitResult;

/// lazer: ScoreRank. The order is the enum's (`F` is -1), `Ord` compares as lazer does.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Hash)]
pub enum ScoreRank {
    F = -1,
    D,
    C,
    B,
    A,
    S,
    SH,
    X,
    XH,
}

impl ScoreRank {
    /// The bundled fallback after the skin's own applause, if any.
    // lazer: ResultsScreen.cs ResultsScreen.PlayApplause
    pub fn applause_sample(self) -> &'static str {
        match self {
            Self::F | Self::D => "Results/applause-d",
            Self::C => "Results/applause-c",
            Self::B => "Results/applause-b",
            Self::A => "Results/applause-a",
            Self::S | Self::SH | Self::X | Self::XH => "Results/applause-s",
        }
    }

    /// `ScoreRank.ToString()`
    pub fn name(self) -> &'static str {
        match self {
            ScoreRank::F => "F",
            ScoreRank::D => "D",
            ScoreRank::C => "C",
            ScoreRank::B => "B",
            ScoreRank::A => "A",
            ScoreRank::S => "S",
            ScoreRank::SH => "SH",
            ScoreRank::X => "X",
            ScoreRank::XH => "XH",
        }
    }

    /// lazer: DrawableRank.GetRankLetter
    pub fn letter(self) -> &'static str {
        match self {
            ScoreRank::SH => "S",
            ScoreRank::X | ScoreRank::XH => "SS",
            other => other.name(),
        }
    }
}

/// lazer: ScoreProcessor.AccuracyCutoffFromRank (`accuracy_cutoff_*`). Not defined for `F`.
pub fn accuracy_cutoff_from_rank(rank: ScoreRank) -> f64 {
    match rank {
        ScoreRank::X | ScoreRank::XH => 1.0,
        ScoreRank::S | ScoreRank::SH => 0.95,
        ScoreRank::A => 0.9,
        ScoreRank::B => 0.8,
        ScoreRank::C => 0.7,
        ScoreRank::D => 0.0,
        ScoreRank::F => panic!("AccuracyCutoffFromRank is not defined for F"),
    }
}

/// lazer: `Mod.AdjustRank` of the `IApplicableToScoreProcessor` mods: Hidden and Flashlight turn X into XH and S into SH, the
/// other osu! mods that implement it (Blinds, Bloom, Bubbles, Muted, NoScope, AccuracyChallenge) keep the rank.
pub fn adjust_rank(mods: &[String], mut rank: ScoreRank) -> ScoreRank {
    for m in mods {
        // ModHidden.AdjustRank, ModFlashlight.AdjustRank (OsuModTraceable and OsuModDeflate etc. derive from neither)
        if m == "HD" || m == "FL" {
            rank = match rank {
                ScoreRank::X => ScoreRank::XH,
                ScoreRank::S => ScoreRank::SH,
                other => other,
            };
        }
    }
    rank
}

/// lazer: `PerformanceBreakdown` as the chart reads it: the total of the score and of a perfect play, and the display attributes after
/// the total (`GetAttributesForDisplay`: name, value, perfect value).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct PerformanceBreakdown {
    pub total: f64,
    pub perfect_total: f64,
    pub attributes: Vec<(String, f64, f64)>,
}

/// lazer: HitEvent (the part the statistics read): the hit offset of an object the player hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitEvent {
    /// `HitEvent.TimeOffset`: positive is late.
    pub time_offset: f64,
    pub result: HitResult,
    /// `HitObject is HitCircle && !(HitObject is SliderTailCircle)`: the events `OsuRuleset.CreateStatisticsForScore` keeps
    pub timed: bool,
    /// `HitObject.HitWindows != HitWindows.Empty`: false for a slider repeat (`SliderEndCircle`); the graph, the average hit error and the
    /// unstable rate read only these
    pub windows: bool,
    /// `HitEvent.GameplayRate`: the clock rate the play ran at (the unstable rate divides the offsets by it)
    pub gameplay_rate: f64,
    /// `HitEvent.Position`: the cursor where the click that hit the object landed (`None` for objects not clicked: misses, ticks, tails)
    pub position: Option<osu_core::Vec2>,
    /// `HitEvent.HitObject.StackedEndPosition` (the accuracy heatmap and the aim error read it)
    pub object_end: osu_core::Vec2,
    /// `HitEvent.LastHitObject.StackedEndPosition`
    pub last_object_end: Option<osu_core::Vec2>,
}

impl From<&osu_judge::HitEvent> for HitEvent {
    fn from(e: &osu_judge::HitEvent) -> Self {
        HitEvent { time_offset: e.time_offset, result: e.result, timed: e.timed, windows: e.windows, gameplay_rate: e.gameplay_rate, position: e.position, object_end: e.object_end, last_object_end: e.last_object_end }
    }
}

/// lazer: IBeatmapInfo / BeatmapInfo and its metadata (what the panels print).
#[derive(Clone, Debug, Default)]
pub struct BeatmapDisplay {
    pub title: String,
    pub title_unicode: String,
    pub artist: String,
    pub artist_unicode: String,
    pub creator: String,
    pub difficulty_name: String,
    /// Unmodified `BeatmapInfo.StarRating`, used by the ruleset icon in both panel sizes.
    pub base_stars: f64,
    /// `StarDifficulty.Stars` the star display shows (the difficulty cache's value for the score's mods, or `BeatmapInfo.StarRating`)
    pub stars: f64,
    /// `BeatmapInfo.OnlineID` (the metadata link and the favourite button need an online beatmap)
    pub online_id: i32,
    /// `BeatmapSetInfo.OnlineID`
    pub set_online_id: i32,
    /// `BeatmapOnlineStatus.GrantsPerformancePoints()` of the beatmap's status (ranked or approved)
    pub grants_performance_points: bool,
}

/// The local date of the play as `PlayedOnText` prints it (`time.ToLocalTime()`): the app converts to local time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalDateTime {
    pub year: i32,
    /// 1 to 12
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
}

impl LocalDateTime {
    /// `ToLocalisableString("d MMMM yyyy HH:mm")` or `"d MMMM yyyy h:mm tt"` (invariant culture)
    pub fn format(&self, prefer_24_hour: bool) -> String {
        const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
        let month = MONTHS[(self.month.clamp(1, 12) - 1) as usize];
        if prefer_24_hour {
            format!("{} {} {} {:02}:{:02}", self.day, month, self.year, self.hour, self.minute)
        } else {
            let h12 = match self.hour % 12 {
                0 => 12,
                h => h,
            };
            format!("{} {} {} {}:{:02} {}", self.day, month, self.year, h12, self.minute, if self.hour < 12 { "AM" } else { "PM" })
        }
    }
}

/// lazer: ScoreInfo, the fields the results screen reads.
#[derive(Clone, Debug)]
pub struct ResultsScore {
    /// The identity of the score (`ScoreInfo.Equals`: the same score, whatever else changed).
    pub id: u64,
    /// `ScoreInfo.User.Username`
    pub username: String,
    pub total_score: i64,
    pub accuracy: f64,
    pub max_combo: i32,
    pub rank: ScoreRank,
    /// `ScoreInfo.Mods` acronyms, in `AsOrdered()` order
    pub mods: Vec<String>,
    /// Saved settings for recognised mods. Older scores may carry only the acronym.
    pub configured_mods: Vec<crate::mod_select::model::Mod>,
    /// `ScoreInfo.Statistics` by `HitResult::index()`
    pub statistics: [i32; HitResult::COUNT],
    /// `ScoreInfo.MaximumStatistics`
    pub maximum_statistics: [i32; HitResult::COUNT],
    pub beatmap: BeatmapDisplay,
    /// `ScoreInfo.Date` in local time; `None` is `default` (no "played on" text)
    pub date: Option<LocalDateTime>,
    /// `ScoreInfo.PP`
    pub pp: Option<f64>,
    /// Background calculator answer for a score without `PP`, applied on the first update when available.
    pub pp_calculated: Option<f64>,
    /// `ScoreInfo.Position` (the rank on the leaderboard, `#n` on a contracted panel)
    pub position: Option<i32>,
    /// `ScoreInfo.HitEvents` (empty without a replay)
    pub hit_events: Vec<HitEvent>,
    /// What `PerformanceBreakdownChart` shows once its calculation finished; `None` shows the loading spinner while `breakdown_pending` and
    /// leaves the chart empty otherwise.
    pub breakdown: Option<PerformanceBreakdown>,
    /// The chart's calculation runs in the background: the chart shows its spinner until the host calls `ResultsScreen::set_performance`
    /// (lazer's `computePerformance` task finishing). shortcut: a score with no calculation at all (`breakdown` `None`, not pending) leaves
    /// the chart empty where lazer would spin for ever; upgrade when the host can tell a failed calculation from one never asked for.
    pub breakdown_pending: bool,
    /// `playableBeatmap.Difficulty.CircleSize` (the accuracy heatmap's object radius)
    pub circle_size: f32,
    /// `User.IsBot` (an autoplay score): no flair
    pub is_bot: bool,
}

impl ResultsScore {
    pub fn configured_mod(&self, acronym: &str) -> Option<&crate::mod_select::model::Mod> {
        self.configured_mods.iter().find(|m| m.def.acronym == acronym)
    }

    // lazer: PerformanceStatistic.cs PerformanceStatistic.hasUnrankedMods
    pub fn has_unranked_mods(&self) -> bool {
        self.mods.iter().any(|code| match self.configured_mod(code) {
            Some(m) => !crate::song_select::footer_mods::is_ranked(m),
            None => !crate::mod_select::model::ModDef::find(code).is_some_and(|d| d.ranked),
        })
    }

    pub fn statistic(&self, r: HitResult) -> i32 {
        self.statistics[r.index()]
    }

    pub fn maximum_statistic(&self, r: HitResult) -> i32 {
        self.maximum_statistics[r.index()]
    }

    /// lazer: ScoreInfoExtensions.GetMaximumAchievableCombo: the maximum statistics of the results that increase combo.
    pub fn maximum_achievable_combo(&self) -> i32 {
        HitResult::ALL.iter().filter(|r| r.increases_combo()).map(|r| self.maximum_statistics[r.index()]).sum()
    }

    /// lazer: ScoreInfoExtensions.GetStatisticsForDisplay for the osu! ruleset.
    pub fn statistics_for_display(&self) -> Vec<HitResultDisplayStatistic> {
        let mut out = Vec::new();
        for &(r, name) in OSU_DISPLAY_ORDER {
            let value = self.statistic(r);
            match r {
                HitResult::SmallTickHit | HitResult::LargeTickHit | HitResult::SliderTailHit | HitResult::LargeBonus | HitResult::SmallBonus => {
                    let count = self.maximum_statistic(r);
                    if count > 0 {
                        out.push(HitResultDisplayStatistic { result: r, count: value, max_count: Some(count), display_name: name });
                    }
                }
                _ => out.push(HitResultDisplayStatistic { result: r, count: value, max_count: None, display_name: name }),
            }
        }
        out
    }
}

/// lazer: HitResultDisplayStatistic
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HitResultDisplayStatistic {
    pub result: HitResult,
    pub count: i32,
    pub max_count: Option<i32>,
    pub display_name: &'static str,
}

/// `Ruleset.GetHitResultsForDisplay()` of the osu! ruleset, in `OrderAttribute` order (Great 1, Ok 3, Meh 4, Miss 5, LargeTickHit 6,
/// SmallTickHit 7, SliderTailHit 8, LargeBonus 9, SmallBonus 10), with `OsuRuleset.GetDisplayNameForHitResult`. The names are what
/// the screen prints before `ToUpper` / `ToTitle`.
pub const OSU_DISPLAY_ORDER: &[(HitResult, &str)] = &[
    (HitResult::Great, "great"),
    (HitResult::Ok, "OK"),
    (HitResult::Meh, "meh"),
    (HitResult::Miss, "miss"),
    (HitResult::LargeTickHit, "slider tick"),
    (HitResult::SmallTickHit, "slider end"),
    (HitResult::SliderTailHit, "slider end"),
    (HitResult::LargeBonus, "spinner bonus"),
    (HitResult::SmallBonus, "spinner spin"),
];

/// `HitResult.Perfect` is the 7th value: `s.Result <= HitResult.Perfect` is the results that sort before it in the enum
/// (None, Miss, Meh, Ok, Good, Great, Perfect): the first row of the bottom statistics.
pub fn is_basic_result(r: HitResult) -> bool {
    matches!(r, HitResult::Miss | HitResult::Meh | HitResult::Ok | HitResult::Good | HitResult::Great | HitResult::Perfect)
}

/// `statistics` array from `(result, count)` pairs.
pub fn stats(pairs: &[(HitResult, i32)]) -> [i32; HitResult::COUNT] {
    let mut s = [0; HitResult::COUNT];
    for &(r, n) in pairs {
        s[r.index()] = n;
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_statistics_of_the_oracle_score() {
        let score = ResultsScore {
            id: 1,
            username: "oracle".into(),
            total_score: 1_234_567,
            accuracy: 0.9654,
            max_combo: 321,
            rank: ScoreRank::A,
            mods: vec![],
            configured_mods: vec![],
            statistics: stats(&[(HitResult::Great, 300), (HitResult::Ok, 12), (HitResult::Meh, 3), (HitResult::Miss, 2), (HitResult::LargeTickHit, 50), (HitResult::SliderTailHit, 20)]),
            maximum_statistics: stats(&[(HitResult::Great, 317), (HitResult::LargeTickHit, 50), (HitResult::SliderTailHit, 20)]),
            beatmap: BeatmapDisplay::default(),
            date: None,
            pp: None,
            pp_calculated: None,
            position: None,
            hit_events: vec![],
            breakdown: None,
            breakdown_pending: false,
            circle_size: 5.0,
            is_bot: false,
        };
        let names: Vec<_> = score.statistics_for_display().iter().map(|s| (s.display_name, s.count, s.max_count)).collect();
        assert_eq!(
            names,
            vec![("great", 300, None), ("OK", 12, None), ("meh", 3, None), ("miss", 2, None), ("slider tick", 50, Some(50)), ("slider end", 20, Some(20))]
        );
        assert_eq!(score.maximum_achievable_combo(), 387);
    }

    #[test]
    fn date_format() {
        let d = LocalDateTime { year: 2026, month: 12, day: 4, hour: 6, minute: 0 };
        assert_eq!(d.format(true), "4 December 2026 06:00");
        assert_eq!(d.format(false), "4 December 2026 6:00 AM");
    }
}
