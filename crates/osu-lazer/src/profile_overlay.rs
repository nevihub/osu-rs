//! Lazer's user profile overlay (`UserProfileOverlay`), fed with local data instead of the server: the header (name, total pp,
//! accuracy, play count), the total-pp-over-time line graph, and the Scores / Historical / Recent plays sections, with lazers
//! paginating ("show more"), scrolling, the section tab control and the fullscreen show/hide transforms.
//!
//! lazer: osu.Game/Overlays/UserProfileOverlay.cs (UserProfileOverlay, ProfileSectionTabControl,
//! ProfileSectionsContainer), osu.Game/Overlays/FullscreenOverlay.cs (FullscreenOverlay: width 0.85, centred, masked, shadow edge),
//! osu.Game/Overlays/WaveOverlayContainer.cs (PopIn/PopOut fades), osu.Game/Graphics/Containers/WaveContainer.cs
//! (APPEAR_DURATION 800, DISAPPEAR_DURATION 500, SHADOW_OPACITY 0.2, content slide), osu.Game/Overlays/Profile/ProfileHeader.cs,
//! Header/TopHeaderContainer.cs (username), Header/DetailHeaderContainer.cs, Header/Components/MainDetails.cs (pp value),
//! Header/Components/ExtendedDetails.cs (accuracy, play count), Header/Components/RankGraph.cs + Profile/UserGraph.cs (the line
//! graph model), osu.Game/Graphics/UserInterface/LineGraph.cs (vertex positions), Profile/ProfileSection.cs,
//! Sections/ProfileSubsection.cs, Sections/ProfileSubsectionHeader.cs, Sections/CounterPill.cs,
//! Sections/PaginatedProfileSubsection.cs (5 initially, then 50 a page),
//! osu.Game/Graphics/UserInterface/ShowMoreButton.cs (ChevronIcon 7.5px chevrons either side of the text, Foreground1 to
//! Light1 on hover, 200ms fades; the loading fade of its `LoadingButton` base), Sections/RanksSection.cs,
//! Sections/Ranks/PaginatedScoreContainer.cs (weight 0.95^i for Best), Sections/Ranks/DrawableProfileScore.cs,
//! Sections/Ranks/DrawableProfileWeightedScore.cs, Sections/ProfileItemContainer.cs (hover fade 200), Sections/HistoricalSection.cs,
//! Sections/Historical/ChartProfileSubsection.cs (zero-filled months), Sections/Historical/PlayHistorySubsection.cs,
//! Sections/Historical/ProfileLineChart.cs (tick intervals, height 250), Sections/Historical/UserHistoryGraph.cs,
//! osu.Game/Utils/FormatUtils.cs FormatAccuracy (via `crate::hud::util::format_accuracy`).
//!
//! The rank pill is the results screen's `DrawableRank` (the class `RankBadge` wraps) and the mod icons are
//! `results::widgets::mod_icon`, reused not copied. Dates are `song_select::humanize::humanize` (`DrawableDate`).
//!
//! shortcut: a score row shows "-" for pp whenever pp is missing or the play failed, where lazer
//! distinguishes ranked/loved/processing from `SoloScoreInfo` fields this port's input does not carry; the header's expandable
//! form is the scrolling header of `SectionsContainer` (header slides off, tabs stick) without its centre-tracking calculator.
//! The header is lazers `ProfileHeader` whole (title and tab bars, top, detail with the rank graph, centre buttons,
//! level, bottom bar), fed from local data; online-only pieces stay as lazer shows them with no data (rankings "-",
//! medals and replays watched 0, the level 0, the hidden banner/badge containers, the empty supporter/group/team
//! pieces, the hidden matchmaking/daily displays). Without a rank history the rank graph's slot carries the local
//! pp-over-time line instead. Left out entirely: the Pinned and Firsts rank subsections, most-played beatmaps,
//! replays watched and recent activity (lazer's Recent section), and the header buttons' hover fades, click sounds
//! and online actions (follow, message, popover, external link, cover-toggle corner-radius animation).
//! The section and subsection titles other than "Best performance" and "Play history" are the English web texts as remembered
//! (LEAD: `osu.Game.Resources.Localisation.Web` is not in the source tree).

use crate::colour::{from_hex, OsuColour};
use crate::hud::util::{col, format_accuracy, osu_text, round_half_even, thousands};
use crate::results::accuracy::{DrawableRank, Fixups};
use crate::results::data::ScoreRank;
use crate::results::scroll::Scroll;
use crate::results::textures::ResultsTextures;
use crate::results::widgets::mod_icon;
use crate::song_select::humanize::humanize;
use crate::song_select::theme::OverlayColourProvider;
use crate::song_select::ui::{fill_box, named};
use osu_ui::grid::Dimension;
use osu_ui::*;
use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

mod header;
mod sections;
use header::*;
use sections::*;


/// lazer: `UserProfileOverlay` is a `FullscreenOverlay<ProfileHeader>` on `OverlayColourScheme.Pink` (hue 333).
const PINK: OverlayColourProvider = OverlayColourProvider { hue: 333 };
/// lazer: `WaveOverlayContainer.HORIZONTAL_PADDING`
pub const HORIZONTAL_PADDING: f32 = 50.0;
/// lazer: `ProfileSection`'s content padding is `HORIZONTAL_PADDING - outer_gutter_width` (10)
const SECTION_PADDING: f32 = HORIZONTAL_PADDING - 10.0;
/// lazer: `WaveOverlayContainer.PopIn`: `FadeIn(100, OutQuint)`
const POP_IN_MS: f64 = 100.0;
/// lazer: `WaveContainer.DISAPPEAR_DURATION`
const DISAPPEAR_MS: f64 = 500.0;
/// lazer: `WaveContainer.APPEAR_DURATION`
const APPEAR_MS: f64 = 800.0;
/// lazer: `WaveContainer.SHADOW_OPACITY`
const SHADOW_OPACITY: f32 = 0.2;
/// lazer: `LineGraph`'s reveal (`ResizeWidthTo(1, 1500, OutQuint)`) and `UserGraph.FADE_DURATION` 150 for show/hide
const GRAPH_REVEAL_MS: f64 = 1500.0;
const GRAPH_FADE_MS: f64 = 150.0;
/// lazer: `LineGraph`'s `path.PathRadius = 1` (`SmoothPath`)
const PATH_RADIUS: f32 = 1.0;
/// lazer: `UserLineGraph.UpdateBallPosition`'s move duration (`const int duration = 200`, `Easing.OutQuint`)
const BALL_MOVE_MS: f64 = 200.0;
/// lazer: `UserLineGraph`'s `movingBall` size (`new Vector2(20)`) and border (`BorderThickness = 4`)
const BALL_SIZE: f32 = 20.0;
const BALL_BORDER: f32 = 4.0;
/// lazer: `UserGraphTooltip.PopIn` / `PopOut` fades (200, `Easing.OutQuint`)
const TOOLTIP_FADE_MS: f64 = 200.0;
/// lazer: `ProfileLineChart`'s height
pub const CHART_HEIGHT: f32 = 250.0;
/// lazer: `MainDetails`' rank graph container height (the pp graph's)
pub const PP_GRAPH_HEIGHT: f32 = 60.0;
/// lazer: `TopHeaderContainer`'s `content_height + 2 * vertical_padding`
const TOP_HEADER_HEIGHT: f32 = 65.0 + 2.0 * 10.0;
/// lazer: `TopHeaderContainer.updateCoverState`: the expanded cover's height (250) and avatar size (120, corner 40)
const COVER_EXPANDED_HEIGHT: f32 = 250.0;
const AVATAR_EXPANDED_SIZE: f32 = 120.0;
/// lazer: `TopHeaderContainer.content_height` (the collapsed avatar's size)
const AVATAR_COLLAPSED_SIZE: f32 = 65.0;
/// The header loads' completion offsets after the user lands, measured from the oracle's 300ms snapshot
/// (`profile_overlay_oracle.rs`): the cover wrapper's 1000ms fade, the cover's own 400ms fade, the flag
/// wrapper's 1000ms fade, and the avatar's delayed load (lazer's 200ms from visibility, which the PopIn
/// slide delays past the snapshot).
const COVER_WRAPPER_DELAY_MS: f64 = 116.0;
const COVER_FADE_DELAY_MS: f64 = 246.4;
const FLAG_WRAPPER_DELAY_MS: f64 = 140.0;
const AVATAR_LOAD_DELAY_MS: f64 = 290.0;

/// The empty 128x128 texture a `DrawableAvatar` with no online picture carries in the oracle's dumps
/// (its online texture failed to load offline), made once outside the atlas.
fn avatar_empty_texture() -> Texture {
    static EMPTY: std::sync::OnceLock<Texture> = std::sync::OnceLock::new();
    EMPTY.get_or_init(|| Texture::from_rgba_large("", "", vec![0; 128 * 128 * 4], 128, 128, 1.0).expect("an empty texture")).clone()
}
/// lazer: `ProfileSectionTabControl`'s height
const TAB_HEIGHT: f32 = 40.0;
/// lazer: `PaginatedProfileSubsection.InitialItemsCount`
pub const INITIAL_ITEMS: usize = 5;
/// lazer: `PaginatedProfileSubsection.ItemsPerPage`
pub const ITEMS_PER_PAGE: usize = 50;
/// lazer: `DrawableProfileScore`'s height
const ROW_HEIGHT: f32 = 40.0;
/// lazer: `DrawableProfileScore.performance_width`
const PERFORMANCE_WIDTH: f32 = 100.0;
/// lazer: `ProfileItemContainer`'s hover duration
const HOVER_MS: f64 = 200.0;
/// lazer: `ShowMoreButton.ChevronIcon`'s size (`new Vector2(7.5f)`)
const CHEVRON_SIZE: f32 = 7.5;
/// lazer: `ShowMoreButton`'s `duration` (200): the chevrons' hover colour fade and the loading text fade, `OutQuint`
const SHOW_MORE_FADE_MS: f64 = 200.0;

/// One score row as the overlay draws it (lazer's `SoloScoreInfo` as far as `DrawableProfileScore` reads it).
#[derive(Clone, Debug, PartialEq)]
pub struct ProfileScoreRow {
    pub title: String,
    pub artist: String,
    pub difficulty: String,
    /// when the play was set, ms since 1970 (UTC)
    pub date_ms: i64,
    pub rank: ScoreRank,
    /// mod acronyms, in the order lazer draws them
    pub mods: Vec<String>,
    /// 0..1 (lazer's `SoloScoreInfo.Accuracy`)
    pub accuracy: f64,
    /// the play's pp; `None` while it has none (the row then shows lazers "-" / processing state)
    pub pp: Option<f64>,
    /// the pp weight (`0.95^i` over the best list); `None` computes `0.95^index` as lazer does for Best rows
    pub weight: Option<f64>,
    /// osu-rs only: where the play came from ("osu-rs", "lazer", "stable"), shown after the date
    pub source_label: String,
    pub passed: bool,
}

/// Everything the local profile page draws. Plain data: the app derives it from the local scores (each passed play once, best
/// play per map for the weighted list) and hands it over; accuracies are fractions 0..1.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ProfileData {
    pub name: String,
    /// total pp (the `0.95^i` weighted sum of the best list, no bonus pp)
    pub total_pp: f64,
    /// overall accuracy, 0..1 (lazer's `UserStatistics.Accuracy` is a percent; it is divided by 100 for display there)
    pub accuracy: f64,
    pub play_count: u64,
    pub maps_played: u64,
    /// best plays, pp-sorted (the Ranks section, weighted rows)
    pub best: Vec<ProfileScoreRow>,
    /// the Best header's count when `best` has not arrived yet (lazer's `ScoresBestCount`, known from the user before the scores load); `None`: `best.len()`
    pub best_total: Option<usize>,
    /// recent plays, newest first (plain rows)
    pub recent: Vec<ProfileScoreRow>,
    /// (end_ms, total pp at that time), oldest first
    pub pp_over_time: Vec<(i64, f64)>,
    /// (year, month 1..=12, plays), oldest first
    pub plays_per_month: Vec<(i32, u32, u32)>,
    // ---- lazer's `UserStatistics` as far as the header shows it ----
    /// `RankedScore` (the ExtendedDetails panel's first row)
    pub ranked_score: u64,
    /// `TotalScore`
    pub total_score: u64,
    /// `TotalHits`
    pub total_hits: u64,
    /// `MaxCombo`
    pub max_combo: u64,
    /// `PlayTime` in seconds (`TotalPlayTime`); 0 shows lazers "0h 0m"
    pub play_time_seconds: u64,
    /// `GradesCount` as [XH, X, SH, S, A] (the grade badge counts under MainDetails)
    pub grade_counts: [u64; 5],
    /// `GlobalRank`; `None` shows lazers "-" (online-only)
    pub global_rank: Option<u64>,
    /// `CountryRank`; `None` shows lazers "-" (online-only)
    pub country_rank: Option<u64>,
    /// the achievements count (`Medals`); online-only, 0 locally
    pub medal_count: u64,
    /// `ReplaysWatched` (ExtendedDetails' last row); online-only, 0 locally
    pub replays_watched: u64,
    /// `RankHistory.Data` (the last 88 days of global ranks, 0 = not ranked that day); empty locally
    pub rank_history: Vec<i64>,
    /// `JoinDate` in ms since 1970 (the bottom bar's "Joined ..."); `None` hides the date text
    pub join_date_ms: Option<i64>,
    /// `FollowerCount` (the followers button); online-only, 0 locally
    pub follower_count: u64,
    /// `MappingFollowerCount` (the mapping subscribers button); online-only, 0 locally
    pub mapping_follower_count: u64,
    /// `Level.Current` (the level badge); 0 locally
    pub level: u64,
    /// `Level.Progress` 0..100 (the level progress bar and its percent text); 0 locally
    pub level_progress: u64,
    /// whether the shown user is someone else (lazer's message button shows only then); the local page is the player's own, so the app leaves this false
    pub is_other_user: bool,
}

/// The overlay's sections, in scroll order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileSectionKind {
    Ranks,
    Historical,
    Recent,
}

impl ProfileSectionKind {
    const ALL: [ProfileSectionKind; 3] = [ProfileSectionKind::Ranks, ProfileSectionKind::Historical, ProfileSectionKind::Recent];

    fn title(self) -> &'static str {
        match self {
            // "Scores" is PROVEN (the oracle capture); the others are LEAD: the English web texts (the localisation package is not in the source tree)
            ProfileSectionKind::Ranks => "Scores",
            ProfileSectionKind::Historical => "Historical",
            ProfileSectionKind::Recent => "Recent",
        }
    }
}

/// What the player asked of the host.
#[derive(Clone, Debug, PartialEq)]
pub enum ProfileEvent {
    /// the close button (or Back): the overlay has hidden itself
    Close,
    /// a score row was clicked: its section and its index in that section's list (`best` / `recent`)
    RowClicked { section: ProfileSectionKind, index: usize },
}

/// `PP.ToLocalisableString("#,##0")` (MainDetails) and `Score.PP.ToLocalisableString("N0")` (the row's performance):
/// rounded to an integer (ties to even, `Math.Round(double)`) with thousands separators.
pub fn format_pp_number(pp: f64) -> String {
    thousands(round_half_even(pp) as i64)
}

/// lazer: `DrawableProfileWeightedScore`: `LocalisableString.Interpolate($"{Score.PP * weight:N0}pp")`.
pub fn weighted_pp_text(pp: f64, weight: f64) -> String {
    format!("{}pp", format_pp_number(pp * weight))
}

/// lazer: `TotalPlayTime.updateTime`: a `TimeSpan` formatted `h'h 'm'm'` (or `d'd 'h'h 'm'm'` past a day).
pub fn format_play_time(seconds: u64) -> String {
    let days = seconds / 86_400;
    let hours = (seconds % 86_400) / 3_600;
    let minutes = (seconds % 3_600) / 60;
    if days > 0 {
        format!("{days}d {hours}h {minutes}m")
    } else {
        format!("{hours}h {minutes}m")
    }
}

/// lazer: `ExtendedDetails.getHitsPerPlay` (integer division; 0 with no plays).
pub fn hits_per_play(total_hits: u64, play_count: u64) -> u64 {
    total_hits.checked_div(play_count).unwrap_or(0)
}

/// lazer: `RankGraph` (`ranked_days = 88`): the graph's data points are the non-zero ranks of the last 88 days,
/// their heights `-log(rank)` (`GetDataPointHeight`), in day order.
pub fn rank_graph_heights(rank_history: &[i64]) -> Vec<f32> {
    rank_history.iter().filter(|&&r| r != 0).map(|&r| -(r as f32).ln()).collect()
}

/// lazer: `RankGraph.GetTooltipContent`: the global rank's text for one filtered point (`index` into the filtered
/// data, so `days = 88 - index + 1`).
pub fn rank_graph_tooltip_content(rank_history: &[i64], index: usize) -> Option<UserGraphTooltipContent> {
    let rank = rank_history.iter().copied().filter(|&r| r != 0).nth(index)?;
    let days = 89i64 - index as i64;
    let time = if days == 0 { "Now".to_string() } else if days == 1 { "1 day ago".to_string() } else { format!("{days} days ago") };
    Some(UserGraphTooltipContent { name: "Global Ranking".into(), count: format!("#{}", thousands(rank)), time })
}

/// lazer: `weight.ToLocalisableString("0%")` (the percent format multiplies by 100 and rounds to an integer).
pub fn weight_percent_text(weight: f64) -> String {
    format!("{}%", round_half_even(weight * 100.0) as i64)
}

/// lazer: `PaginatedScoreContainer.CreateDrawableItem` for Best: `Math.Pow(0.95, drawableItemIndex++)`.
pub fn best_weight(index: usize) -> f64 {
    0.95_f64.powi(index as i32)
}

/// The weight a best row shows: the row's own when the host computed one, else lazers `0.95^index`.
pub fn effective_weight(row: &ProfileScoreRow, index: usize) -> f64 {
    row.weight.unwrap_or_else(|| best_weight(index))
}

/// lazer: `LineGraph.GetYPosition` (with `PathRadius` 1 accounted by the caller): 0 at the top for the maximum value,
/// 1 at the bottom for the minimum; a flat series sits at the top when its value is positive, at the bottom otherwise.
pub fn line_graph_y(value: f32, min: f32, max: f32) -> f32 {
    if max == min {
        return if value > 1.0 { 0.0 } else { 1.0 };
    }
    (max - value) / (max - min)
}

/// lazer: `LineGraph.applyPath` for this graph's values (`DefaultValueCount` is the count, as `UserGraph.redrawGraph` sets it):
/// x spreads over `width - 2` (twice the path radius 1), y over `height - 2`. Fewer than two values draw nothing (`UserGraph`
/// only shows its graph then).
pub fn line_graph_vertices(values: &[f32], width: f32, height: f32) -> Vec<Vec2> {
    if values.len() < 2 || width <= 2.0 || height <= 2.0 {
        return Vec::new();
    }
    let min = values.iter().copied().fold(f32::INFINITY, f32::min);
    let max = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let count = values.len() as f32;
    values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let x = i as f32 / (count - 1.0) * (width - 2.0);
            let y = line_graph_y(*v, min, max) * (height - 2.0);
            v2(x, y)
        })
        .collect()
}

/// lazer: `UserGraph.UserLineGraph.calculateIndex`: the hovered point for a mouse x inside the graph.
/// `Math.Round` defaults to ties-to-even, so `.5` goes to the even neighbour.
pub fn graph_index_at(mouse_x: f32, width: f32, count: usize) -> usize {
    if width <= 0.0 || count == 0 {
        return 0;
    }
    ((mouse_x / width * (count as f32 - 1.0)).round_ties_even()).clamp(0.0, (count - 1) as f32) as usize
}

/// lazer: `UserGraph.UserLineGraph.calculateBallPosition(index)`: `(index / (count - 1), GetYPosition(values[index]))`,
/// both fractions of the graph's size (0 at the left/top). Needs at least two values.
pub fn calculate_ball_position(index: usize, values: &[f32]) -> Vec2 {
    debug_assert!(values.len() > 1 && index < values.len());
    let min = values.iter().copied().fold(f32::INFINITY, f32::min);
    let max = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    v2(index as f32 / (values.len() as f32 - 1.0), line_graph_y(values[index], min, max))
}

/// lazer: `UserGraph.UserGraphTooltipContent` (`Name`, `Count`, `Time`): what the hover tooltip shows for one point.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UserGraphTooltipContent {
    pub name: String,
    pub count: String,
    pub time: String,
}

const MONTHS_FULL: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December",
];
/// lazer: a date's `ToLocalisableString("MMMM yyyy")` (full month name and year).
pub fn month_full_label(year: i32, month: u32) -> String {
    let name = MONTHS_FULL.get(month.wrapping_sub(1) as usize).copied().unwrap_or("?");
    format!("{name} {year}")
}

/// The `(year, month)` of a timestamp in UTC (`civil_from_days` over whole days since the epoch).
fn year_month_of_ms(ms: i64) -> (i32, u32) {
    let (y, m, _) = crate::song_select::humanize::civil_from_days(ms.div_euclid(86_400_000));
    (y as i32, m as u32)
}

/// The pp graph's tooltip for one point: this port's pp-over-time series has no lazer counterpart class, so it takes
/// `UserHistoryGraph.GetTooltipContent`'s shape with the pp value `MainDetails` formats (`"#,##0"`) and the month of the
/// point's end time (`"MMMM yyyy"`); the label is the unit, as lazers counter name stands beside its count.
/// LEAD: the exact label wording (lazer's `UsersStrings` are not in the source tree).
pub fn pp_tooltip_content(pp: f64, end_ms: i64) -> UserGraphTooltipContent {
    let (y, m) = year_month_of_ms(end_ms);
    UserGraphTooltipContent { name: "pp".into(), count: format_pp_number(pp), time: month_full_label(y, m) }
}

/// lazer: `UserHistoryGraph.GetTooltipContent(date, playCount)`: the counter name beside the count (`"N0"`), the month
/// below (`"MMMM yyyy"`). LEAD: the counter name (lazer's `ShowExtraHistoricalMonthlyPlaycountsCountLabel` text is not
/// in the source tree; "plays" is the word the count counts).
pub fn history_tooltip_content(year: i32, month: u32, play_count: u32) -> UserGraphTooltipContent {
    UserGraphTooltipContent { name: "plays".into(), count: thousands(play_count as i64), time: month_full_label(year, month) }
}

/// lazer: `ProfileLineChart.getTickInterval(range, maxTicksCount)`: 1, 2 or 5 times a power of ten, closest to an even split.
pub fn tick_interval(range: i64, max_ticks: i64) -> i64 {
    let exact = range as f32 / (max_ticks - 1) as f32;
    let digits = exact.log10().floor();
    let base = 10f64.powf(digits as f64);
    let multiplier = exact as f64 / base;
    let tick_multiplier = if multiplier < 1.5 {
        1.0
    } else if multiplier < 3.0 {
        2.0
    } else if multiplier < 7.0 {
        5.0
    } else {
        10.0
    };
    ((tick_multiplier * base) as i64).max(1)
}

/// lazer: `ProfileLineChart.createColumnTicks`: months between column ticks for a series of this length.
pub fn months_per_tick(total_months: usize) -> usize {
    if total_months > 80 {
        12
    } else if total_months >= 45 {
        3
    } else if total_months > 20 {
        2
    } else {
        1
    }
}

/// lazer: `ProfileLineChart.createRowTicks`' y for a tick (before the axis inversion in `addRowTick`):
/// `Interpolation.ValueAt(tick, 0, 1, min, max)`, with the flat-series special case (`tick > 1` sits at 1, else 0).
pub fn row_tick_fraction(tick: i64, min: i64, max: i64) -> f32 {
    if min == max {
        return if tick > 1 { 1.0 } else { 0.0 };
    }
    (tick - min) as f32 / (max - min) as f32
}

/// lazer: `ChartProfileSubsection.fillZeroValues`: months missing between the first and last entry appear with 0 plays.
pub fn fill_zero_months(plays: &[(i32, u32, u32)]) -> Vec<(i32, u32, u32)> {
    let mut out: Vec<(i32, u32, u32)> = Vec::with_capacity(plays.len());
    for &(y, m, c) in plays {
        if let Some(&(py, pm, _)) = out.last() {
            let mut cur = (py, pm);
            while (cur.0 * 12 + cur.1 as i32) < y * 12 + m as i32 {
                cur = if cur.1 == 12 { (cur.0 + 1, 1) } else { (cur.0, cur.1 + 1) };
                if cur != (y, m) {
                    out.push((cur.0, cur.1, 0));
                }
            }
        }
        out.push((y, m, c));
    }
    out
}

const MONTHS_SHORT: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
/// lazer: a column tick's `Date.ToLocalisableString("MMM yyyy")`.
fn month_label(year: i32, month: u32) -> String {
    let name = MONTHS_SHORT.get(month.wrapping_sub(1) as usize).copied().unwrap_or("?");
    format!("{name} {year}")
}

#[derive(Default)]
struct Shared {
    events: RefCell<Vec<ProfileEvent>>,
    shown: Cell<bool>,
    /// sections whose "show more" was clicked and the overlay has not paged yet (consumed by `update`)
    show_more: RefCell<Vec<ProfileSectionKind>>,
    /// the tab the click asked to scroll to (consumed by `update`)
    pending_tab: Cell<Option<usize>>,
    active_tab: Cell<usize>,
    /// lazers `ProfileCoverExpanded` (the cover toggle's state; default expanded)
    cover_expanded: Cell<bool>,
}

/// The hover state `UserGraph` keeps between its handlers, the tooltip provider and the ball: the point under the mouse
/// (`hoveredIndex`, -1 for none), the last mouse x in graph space (`lastHoverPosition`), the values and their tooltip
/// contents, and the content object the provider hands out (the same `Rc` until the hovered point changes, as lazer
/// compares tooltip contents by reference).
#[derive(Default)]
struct GraphHover {
    hovered: Cell<i32>,
    last_local_x: Cell<f32>,
    values: RefCell<Vec<f32>>,
    points: RefCell<Vec<UserGraphTooltipContent>>,
    current: RefCell<Option<Rc<UserGraphTooltipContent>>>,
}

impl GraphHover {
    /// `graph.OnBallMove += i => hoveredIndex = i` plus `TooltipContent`'s lookup for that point.
    fn set_hovered(&self, index: usize) {
        if self.hovered.get() == index as i32 {
            return;
        }
        self.hovered.set(index as i32);
        let content = self.points.borrow().get(index).cloned();
        *self.current.borrow_mut() = content.map(Rc::new);
    }

    /// For tests: the hovered point, if any.
    fn hovered_index(&self) -> Option<usize> {
        (self.hovered.get() >= 0).then(|| self.hovered.get() as usize)
    }

    fn tooltip_content(&self) -> Option<UserGraphTooltipContent> {
        self.current.borrow().as_deref().cloned()
    }
}

/// Mesh ids for the graphs' `Path` nodes: the renderer keeps the first points it was given for an id, so every layout of
/// every graph needs a fresh one (the pattern `replay_analysis`'s cursor path uses for its changing vertices).
static PATH_MESH_ID: AtomicU64 = AtomicU64::new(1);

/// One `UserGraph`-modelled line graph: lazers `LineGraph` (a masked `SmoothPath` of radius 1 in yellow, revealing by
/// width) plus `UserLineGraph`'s bar and ball. The path's vertices are recomputed when the size changes.
struct Graph {
    /// the graph area (its size drives the vertices); the masking reveal container sits in it
    area: NodeId,
    /// `LineGraph.maskingContainer`: masked, coloured, revealing layer
    mask: NodeId,
    /// `LineGraph.path`: the `SmoothPath` the line is drawn through
    path: NodeId,
    /// `UserLineGraph.bar`
    bar: NodeId,
    /// `UserLineGraph.movingBall`
    ball: NodeId,
    /// lazers placeholder text (faded in while there is no graph)
    placeholder: NodeId,
    hover: Rc<GraphHover>,
    /// the area's size and window position the mesh was last built at
    last_size: (f32, f32, f32, f32),
    verts: Vec<Vec2>,
    /// the path node fills the masking container (lazer's `SmoothPath { RelativeSizeAxes = Both }`), so its
    /// rect is the graph rect clipped by the reveal; the emit shift is the path radius (see `layout`)
    full_rect: bool,
}

impl Graph {
    fn new(tree: &mut Tree, input: &mut InputManager, parent: NodeId, type_name: &'static str, p: OverlayColourProvider) -> Graph {
        let yellow = OsuColour::new().yellow;
        // lazer: UserGraph is a Container holding a padded Container (with the UserLineGraph) and the placeholder text
        let outer = tree.add(parent, Kind::Container);
        tree.set_type_name(outer, type_name);
        rel_both(tree, outer);
        let inner = tree.add(outer, Kind::Container);
        rel_both(tree, inner);
        let area = tree.add(inner, Kind::Container);
        tree.set_type_name(area, "UserLineGraph");
        tree.set_relative_size_axes(area, Axes::BOTH);
        tree.set_width(area, 1.0);
        tree.set_height(area, 1.0);
        tree.set_input(area, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        // `LineGraph.maskingContainer` (Masking, RelativeSizeAxes Both, Colour = LineColour = Yellow) holding the path
        let mask = tree.add(area, Kind::Container);
        tree.set_type_name(mask, "Container");
        tree.set_relative_size_axes(mask, Axes::BOTH);
        tree.set_width(mask, 1.0);
        tree.set_height(mask, 1.0);
        tree.set_masking(mask, true);
        tree.set_colour(mask, col(yellow));
        // `path = new SmoothPath { AutoSizeAxes = None, RelativeSizeAxes = Both, PathRadius = 1 }`: in this tree the
        // node's position and size are the vertices' bounds (see `layout`), as `replay_analysis`'s cursor path does,
        // because emit places a vertex at `node position + (vertex - vertexBounds.TopLeft)`.
        let path = tree.add(mask, Kind::Path);
        tree.set_type_name(path, "SmoothPath");
        tree.set_path_radius(path, PATH_RADIUS);
        // `UserLineGraph.bar`: the vertical bar with the ball, outside the masking container, hidden until hovered
        let bar = tree.add(area, Kind::Container);
        tree.set_type_name(bar, "Bar");
        tree.set_anchor(bar, Anchor::TOP_LEFT);
        tree.set_origin(bar, Anchor::TOP_CENTRE);
        tree.set_relative_size_axes(bar, Axes::Y);
        tree.set_height(bar, 1.0);
        tree.set_auto_size_axes(bar, Axes::X);
        tree.set_relative_position_axes(bar, Axes::BOTH);
        tree.set_alpha(bar, 0.0);
        let line = tree.add(bar, Kind::Box);
        tree.set_anchor(line, Anchor::CENTRE);
        tree.set_origin(line, Anchor::CENTRE);
        tree.set_relative_size_axes(line, Axes::Y);
        tree.set_height(line, 1.0);
        tree.set_width(line, 2.0);
        tree.set_colour(line, col(yellow));
        let ball = tree.add(bar, Kind::Container);
        tree.set_type_name(ball, "CircularContainer");
        tree.set_anchor(ball, Anchor::TOP_CENTRE);
        tree.set_origin(ball, Anchor::CENTRE);
        tree.set_size(ball, v2(BALL_SIZE, BALL_SIZE));
        tree.set_masking(ball, true);
        tree.set_corner_radius(ball, BALL_SIZE / 2.0);
        tree.set_border_thickness(ball, BALL_BORDER);
        tree.set_border_colour(ball, ColourInfo::from_color4(yellow));
        tree.set_relative_position_axes(ball, Axes::Y);
        // `movingBall.BorderColour = line.Colour = colours.Yellow`; `ballBg.Colour = colourProvider.Background5`
        let ball_bg = fill_box(tree, ball);
        tree.set_colour(ball_bg, col(p.background5()));
        let placeholder = osu_text(tree, outer, "", font(12.0, FontWeight::Regular, false));
        tree.set_anchor(placeholder, Anchor::CENTRE);
        tree.set_origin(placeholder, Anchor::CENTRE);
        tree.set_colour(placeholder, col(p.content1()));
        tree.set_alpha(placeholder, 1.0);
        let hover = Rc::new(GraphHover::default());
        // `UserGraph.GetCustomTooltip() => new UserGraphTooltip()`
        {
            let state = hover.clone();
            let create: CreateTooltip = Rc::new(|tree, parent| Box::new(UserGraphTooltip::build(tree, parent)) as Box<dyn Tooltip>);
            tree.set_tooltip(
                area,
                Some(TooltipProvider::new(move || {
                    state.current.borrow().clone().map(|c| TooltipContent::Custom {
                        kind: "UserGraphTooltip",
                        data: c as Rc<dyn Any>,
                        create: create.clone(),
                    })
                })),
            );
        }
        // `UserGraph.OnHover` / `OnMouseMove` / `OnHoverLost`
        {
            let state = hover.clone();
            input.set_handler(
                area,
                Box::new(move |tree, _ctx, ev| match &ev.kind {
                    EventKind::Hover => {
                        let has_graph = state.values.borrow().len() > 1;
                        if has_graph {
                            update_ball_position(tree, &state, bar, ball, area, ev.mouse_position);
                            // `ShowBar`: `bar.FadeIn(FADE_DURATION)`
                            tree.apply_op(bar, Op::FadeIn { duration: GRAPH_FADE_MS, easing: Easing::Out });
                        }
                        has_graph
                    }
                    EventKind::MouseMove { .. } => {
                        if state.values.borrow().len() > 1 {
                            update_ball_position(tree, &state, bar, ball, area, ev.mouse_position);
                        }
                        false
                    }
                    EventKind::HoverLost => {
                        // `HideBar`: `bar.FadeOut(FADE_DURATION)`
                        tree.apply_op(bar, Op::FadeOut { duration: GRAPH_FADE_MS, easing: Easing::Out });
                        false
                    }
                    _ => false,
                }),
            );
        }
        Graph { area, mask, path, bar, ball, placeholder, hover, last_size: (0.0, 0.0, 0.0, 0.0), verts: Vec::new(), full_rect: false }
    }

    /// `UserGraph.redrawGraph`: the hover resets; a graph needs more than one point; the reveal runs when the values change.
    fn set_values(&mut self, tree: &mut Tree, values: Vec<f32>, points: Vec<UserGraphTooltipContent>) {
        let has_graph = values.len() > 1;
        self.hover.hovered.set(-1);
        *self.hover.current.borrow_mut() = None;
        *self.hover.values.borrow_mut() = values;
        *self.hover.points.borrow_mut() = points;
        self.last_size = (0.0, 0.0, 0.0, 0.0);
        self.verts.clear();
        if has_graph {
            // FadeIn, not set_alpha: a FadeOut from the empty state may still be running and would overwrite the set
            tree.apply_op(self.mask, Op::FadeIn { duration: GRAPH_FADE_MS, easing: Easing::Out });
            tree.set_width(self.mask, 0.0);
            tree.apply_op(self.mask, Op::ResizeWidthTo { width: 1.0, duration: GRAPH_REVEAL_MS, easing: Easing::OutQuint });
            tree.apply_op(self.placeholder, Op::FadeOut { duration: GRAPH_FADE_MS, easing: Easing::Out });
            // `if (IsHovered) graph.UpdateBallPosition(lastHoverPosition)`
            if tree.node(self.area).input.is_hovered {
                let local_x = self.hover.last_local_x.get();
                update_ball_at_local_x(tree, &self.hover, self.bar, self.ball, local_x);
            }
        } else {
            tree.apply_op(self.mask, Op::FadeOut { duration: GRAPH_FADE_MS, easing: Easing::Out });
            tree.apply_op(self.placeholder, Op::FadeIn { duration: GRAPH_FADE_MS, easing: Easing::Out });
        }
    }

    /// `LineGraph`'s path (`RelativeSizeAxes = Both` in the masking container): the node fills the container,
    /// so the reveal clips it and its rect is the graph rect (the header's rank graph, whose oracle compare
    /// reads the rect). The drawn line shifts by the path radius (emit places `vertex - bounds.TopLeft`).
    fn set_full_rect_path(&mut self, tree: &mut Tree) {
        self.full_rect = true;
        tree.set_relative_size_axes(self.path, Axes::BOTH);
        tree.set_width(self.path, 1.0);
        tree.set_height(self.path, 1.0);
        tree.set_position(self.path, Vec2::ZERO);
    }

    /// `LineGraph.Update` / `applyPath` at the area's current size: the `SmoothPath` vertices, drawn by osu-ui's
    /// slider-mesh path route as `replay_analysis`'s cursor path draws (`set_path_render` with a fresh mesh id, the node
    /// at the vertices' bounds minimum so emit's `vertex - bounds.TopLeft` lands back on the graph's own coordinates).
    /// A radius-1 path through this route needs both the `full` polyline (emit draws nothing without it) and its own mesh
    /// id per layout (a shared id would reuse the first graph's points).
    // shortcut: the `SmoothPath` node's rect is the vertex bounds, lazer's is the whole graph rect (the oracle compare cuts the node), when osu-ui's `Path` can place vertices inside a full-size node
    fn layout(&mut self, tree: &mut Tree) {
        let ds = tree.draw_size(self.area);
        // osu-ui's emitter bakes a path's window position into its mesh the first time a mesh id is sent, so a graph
        // that moved (the page sliding in, a scroll) needs a new mesh id as much as a resized one does
        let at = tree.screen_space_draw_quad(self.area).tl;
        let key = (ds.x, ds.y, at.x, at.y);
        if ds.x <= 2.0 || ds.y <= 2.0 || key == self.last_size {
            return;
        }
        self.last_size = key;
        let verts = line_graph_vertices(&self.hover.values.borrow(), ds.x, ds.y);
        self.verts.clone_from(&verts);
        tree.set_path_vertices(self.path, &verts);
        let mesh_id = PATH_MESH_ID.fetch_add(1, Ordering::Relaxed);
        tree.set_path_render(self.path, Arc::from(verts.as_slice()), mesh_id);
        if self.full_rect {
            // the node already fills the masking container (`set_full_rect_path`); only the vertices move
            return;
        }
        match tree.path(self.path) {
            Some(state) => {
                let b = state.vertex_bounds();
                tree.set_position(self.path, v2(b.x, b.y));
                tree.set_size(self.path, v2(b.w, b.h));
            }
            None => {
                tree.set_position(self.path, Vec2::ZERO);
                tree.set_size(self.path, Vec2::ZERO);
            }
        }
    }

    fn vertices(&self) -> Vec<Vec2> {
        self.verts.clone()
    }
}

/// `UserLineGraph.UpdateBallPosition(mouseXPosition)`: snap the bar and ball to the nearest point (200 ms, `OutQuint`).
fn update_ball_position(tree: &mut Tree, hover: &GraphHover, bar: NodeId, ball: NodeId, area: NodeId, mouse_screen: Vec2) {
    let local_x = tree.to_local_space(area, mouse_screen).x;
    let width = tree.draw_size(area).x;
    update_ball_at_local_x_width(tree, hover, bar, ball, local_x, width);
}

/// As [`update_ball_position`] for a mouse x already in graph space and a known width.
fn update_ball_at_local_x_width(tree: &mut Tree, hover: &GraphHover, bar: NodeId, ball: NodeId, local_x: f32, width: f32) {
    let (index, pos) = {
        let values = hover.values.borrow();
        if values.len() < 2 {
            return;
        }
        let index = graph_index_at(local_x, width, values.len());
        (index, calculate_ball_position(index, &values))
    };
    hover.last_local_x.set(local_x);
    tree.apply_op(bar, Op::MoveToX { x: pos.x, duration: BALL_MOVE_MS, easing: Easing::OutQuint });
    tree.apply_op(ball, Op::MoveToY { y: pos.y, duration: BALL_MOVE_MS, easing: Easing::OutQuint });
    hover.set_hovered(index);
}

fn update_ball_at_local_x(tree: &mut Tree, hover: &GraphHover, bar: NodeId, ball: NodeId, local_x: f32) {
    // the width route needs the area, which this redraw-path does not pass; recover it from the bar's parent
    let area = tree.node(bar).parent.expect("the bar sits in the graph area");
    let width = tree.draw_size(area).x;
    update_ball_at_local_x_width(tree, hover, bar, ball, local_x, width);
}

/// lazer: `UserGraph.UserGraphTooltip`: the dark rounded box with the bold label and regular counter on one row and
/// the time under them, fading in and out over 200 ms (`OutQuint`) and following the pointer (`Move`: instant once,
/// then a 200 ms `MoveTo`).
pub struct UserGraphTooltip {
    root: NodeId,
    label: NodeId,
    counter: NodeId,
    bottom_text: NodeId,
    visible: bool,
    instant_move: bool,
}

impl UserGraphTooltip {
    fn build(tree: &mut Tree, parent: NodeId) -> UserGraphTooltip {
        let root = named(tree, parent, "UserGraphTooltip");
        tree.set_auto_size_axes(root, Axes::BOTH);
        tree.set_masking(root, true);
        tree.set_corner_radius(root, 10.0);
        tree.set_alpha(root, 0.0);
        let background = fill_box(tree, root);
        // `background.Colour = colours.Gray1` (lazers `OsuColour.Gray1` is `#111`)
        tree.set_colour(background, col(from_hex("111")));
        let flow = tree.add(root, Kind::FillFlow);
        tree.set_auto_size_axes(flow, Axes::BOTH);
        tree.set_direction(flow, FillDirection::Vertical);
        tree.set_padding(flow, pad(10.0, 10.0, 10.0, 10.0));
        let row = tree.add(flow, Kind::FillFlow);
        tree.set_auto_size_axes(row, Axes::BOTH);
        tree.set_direction(row, FillDirection::Horizontal);
        tree.set_spacing(row, v2(3.0, 0.0));
        let label = osu_text(tree, row, "", font(12.0, FontWeight::Bold, false));
        let counter = osu_text(tree, row, "", font(12.0, FontWeight::Regular, false));
        tree.set_anchor(counter, Anchor::BOTTOM_LEFT);
        tree.set_origin(counter, Anchor::BOTTOM_LEFT);
        let bottom_text = osu_text(tree, flow, "", font(12.0, FontWeight::Regular, false));
        UserGraphTooltip { root, label, counter, bottom_text, visible: false, instant_move: true }
    }
}

impl Tooltip for UserGraphTooltip {
    fn node(&self) -> NodeId {
        self.root
    }

    /// lazer: `UserGraphTooltip.SetContent`: a null content changes nothing.
    fn set_content(&mut self, tree: &mut Tree, content: &Rc<dyn Any>) {
        let Some(content) = content.downcast_ref::<UserGraphTooltipContent>() else { return };
        tree.set_text(self.label, &content.name);
        tree.set_text(self.counter, &content.count);
        tree.set_text(self.bottom_text, &content.time);
    }

    /// `PopIn`: `instantMove |= !IsPresent`, then `FadeIn(200, Easing.OutQuint)`
    fn show(&mut self, tree: &mut Tree) {
        if self.visible {
            return;
        }
        self.visible = true;
        self.instant_move |= !tree.node(self.root).is_present();
        tree.apply_op(self.root, Op::FadeIn { duration: TOOLTIP_FADE_MS, easing: Easing::OutQuint });
    }

    /// `PopOut`: `FadeOut(200, Easing.OutQuint)`
    fn hide(&mut self, tree: &mut Tree) {
        if !self.visible {
            return;
        }
        self.visible = false;
        tree.apply_op(self.root, Op::FadeOut { duration: TOOLTIP_FADE_MS, easing: Easing::OutQuint });
    }

    /// `Move(pos)`: instant the first time, then `MoveTo(pos, 200, Easing.OutQuint)`
    fn move_to(&mut self, tree: &mut Tree, pos: Vec2, _elapsed: f64) {
        if self.instant_move {
            tree.set_position(self.root, pos);
            self.instant_move = false;
        } else {
            tree.apply_op(self.root, Op::MoveTo { position: pos, duration: BALL_MOVE_MS, easing: Easing::OutQuint });
        }
    }
}

fn pad(top: f32, right: f32, bottom: f32, left: f32) -> MarginPadding {
    MarginPadding { top, right, bottom, left }
}

fn font(size: f32, weight: FontWeight, italics: bool) -> FontUsage {
    OsuFont::get_font(Typeface::Torus, size, weight, italics, false)
}

fn anchor_origin(tree: &mut Tree, n: NodeId, a: Anchor) {
    tree.set_anchor(n, a);
    tree.set_origin(n, a);
}

fn rel_both(tree: &mut Tree, n: NodeId) {
    tree.set_relative_size_axes(n, Axes::BOTH);
    tree.set_width(n, 1.0);
    tree.set_height(n, 1.0);
}

fn rel_x(tree: &mut Tree, n: NodeId) {
    tree.set_relative_size_axes(n, Axes::X);
    tree.set_width(n, 1.0);
}

fn vflow(tree: &mut Tree, parent: NodeId, type_name: &'static str) -> NodeId {
    let f = tree.add(parent, Kind::FillFlow);
    tree.set_type_name(f, type_name);
    tree.set_relative_size_axes(f, Axes::X);
    tree.set_width(f, 1.0);
    tree.set_auto_size_axes(f, Axes::Y);
    tree.set_direction(f, FillDirection::Vertical);
    f
}

fn hflow_auto(tree: &mut Tree, parent: NodeId) -> NodeId {
    let f = tree.add(parent, Kind::FillFlow);
    tree.set_direction(f, FillDirection::Horizontal);
    tree.set_auto_size_axes(f, Axes::BOTH);
    f
}

/// The local profile overlay. Built hidden; `set_data` feeds it, `take_events` drains what the player asked for.
pub struct ProfileOverlay {
    /// the overlay root (`FullscreenOverlay`: 85% wide, centred, masked)
    pub root: NodeId,
    content: NodeId,
    /// `WaveContainer.wavesContainer`: its height follows the content's slide (`UpdateAfterChildren`)
    waves_container: NodeId,
    /// `WaveContainer`'s four waves with their `FinalPosition`s
    waves: Vec<(NodeId, f32)>,
    scroll: Scroll,
    shared: Rc<Shared>,
    p: OverlayColourProvider,
    textures: ResultsTextures,
    fixups: Fixups,
    data: Option<ProfileData>,
    // header nodes (`ProfileHeader`)
    header: NodeId,
    username: NodeId,
    /// the rank graph (`RankGraph`); locally it also carries the pp-over-time line when there is no rank history
    rank_graph: Graph,
    /// the cover background's delayed-load wrapper and its `Cover` (created when the load lands)
    cover_wrapper: NodeId,
    cover_node: Option<NodeId>,
    cover_stage: u8,
    /// the avatar's delayed-load wrapper and its `DrawableAvatar` (created when the load lands)
    avatar_wrapper: NodeId,
    avatar_node: Option<NodeId>,
    avatar_stage: u8,
    /// the flag's delayed-load wrapper (its fade starts when the user lands)
    flag_wrapper: NodeId,
    flag_stage: u8,
    global_rank_value: NodeId,
    country_rank_value: NodeId,
    medal_value: NodeId,
    pp_value: NodeId,
    play_time_value: NodeId,
    grade_counts: [NodeId; 5],
    /// ExtendedDetails' value texts, in lazers row order
    ext_values: [NodeId; 8],
    ext_panel: NodeId,
    /// when the avatar's delayed load started counting (overlay clock, ms)
    avatar_since: f64,
    followers_value: NodeId,
    mapping_value: NodeId,
    message_content: NodeId,
    actions_button: NodeId,
    level_text: NodeId,
    level_progress_fill: NodeId,
    level_progress_text: NodeId,
    join_date_text: NodeId,
    // tabs
    tabs: NodeId,
    tab_texts: Vec<NodeId>,
    close_button: NodeId,
    // sections
    spacer: NodeId,
    pages: Vec<NodeId>,
    best_flow: NodeId,
    best_more: NodeId,
    /// `ShowMoreButton.textContainer` (faded out while a page loads, as lazers `LoadingButton` does)
    best_more_text: NodeId,
    best_counter: NodeId,
    chart_root: NodeId,
    history_graph: Graph,
    tick_row_labels: NodeId,
    tick_row_lines: NodeId,
    tick_column_labels: NodeId,
    tick_column_lines: NodeId,
    row_ticks: Vec<NodeId>,
    column_ticks: Vec<NodeId>,
    recent_flow: NodeId,
    recent_more: NodeId,
    recent_more_text: NodeId,
    recent_counter: NodeId,
    best_rows: Vec<NodeId>,
    recent_rows: Vec<NodeId>,
    best_visible: usize,
    recent_visible: usize,
    /// the loading layer (`LoadingLayer`), shown while no data has landed
    loading: NodeId,
    now: f64,
}

impl ProfileOverlay {
    /// Builds the overlay under `parent` (a container the size of the window), hidden and in lazers loading state.
    /// `textures` draws the rows' mod icons (`mod_icon`); the default (all `None`) draws their acronyms instead.
    pub fn new(tree: &mut Tree, input: &mut InputManager, parent: NodeId, textures: ResultsTextures) -> ProfileOverlay {
        let p = PINK;
        let shared = Rc::new(Shared::default());
        shared.cover_expanded.set(true);
        // lazer: FullscreenOverlay: RelativeSizeAxes = Both, Width = 0.85, TopCentre, Masking, hollow shadow edge
        let root = named(tree, parent, "UserProfileOverlay");
        tree.set_anchor(root, Anchor::TOP_CENTRE);
        tree.set_origin(root, Anchor::TOP_CENTRE);
        tree.set_relative_size_axes(root, Axes::BOTH);
        tree.set_width(root, 0.85);
        tree.set_height(root, 1.0);
        tree.set_masking(root, true);
        tree.set_edge_effect(root, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 10.0, roundness: 0.0, offset: v2(0.0, 1.0), colour: Color4::new(0.0, 0.0, 0.0, 0.0), hollow: true });
        tree.set_alpha(root, 0.0);
        tree.set_input(root, InputProps { handle_positional_input: true, handle_non_positional_input: true, key_binding_handler: true, propagate_input: false, ..InputProps::DEFAULT });
        // `WaveOverlayContainer.Waves`: the `WaveContainer` (Masking, RelativeSizeAxes Both) between the overlay root
        // and its content; the four waves sit in its masked top-anchored container, behind the content
        let waves_root = named(tree, root, "WaveContainer");
        tree.set_relative_size_axes(waves_root, Axes::BOTH);
        tree.set_width(waves_root, 1.0);
        tree.set_height(waves_root, 1.0);
        tree.set_masking(waves_root, true);
        let waves_container = tree.add(waves_root, Kind::Container);
        tree.set_type_name(waves_container, "WavesContainer");
        tree.set_anchor(waves_container, Anchor::TOP_CENTRE);
        tree.set_origin(waves_container, Anchor::TOP_CENTRE);
        tree.set_relative_size_axes(waves_container, Axes::X);
        tree.set_width(waves_container, 1.0);
        tree.set_masking(waves_container, true);
        // `WaveContainer`'s waves (rotation, final Y, top-right anchored) with `FullscreenOverlay.UpdateColours`' shades
        // and each `Wave`'s shadow edge effect (`Color4.Black.Opacity(50)`, radius 20)
        let wave_specs: [(f32, f32, bool); 4] = [(13.0, -930.0, false), (-7.0, -560.0, true), (4.0, -390.0, false), (-2.0, -220.0, true)];
        let wave_colours = [p.light4(), p.light3(), p.dark4(), p.dark3()];
        let mut waves: Vec<(NodeId, f32)> = Vec::with_capacity(4);
        for (i, &(rotation, final_y, top_right)) in wave_specs.iter().enumerate() {
            let wave = tree.add(waves_container, Kind::Container);
            tree.set_type_name(wave, "Wave");
            tree.set_relative_size_axes(wave, Axes::X);
            tree.set_width(wave, 1.5);
            tree.set_masking(wave, true);
            tree.set_edge_effect(wave, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 20.0, roundness: 0.0, offset: Vec2::ZERO, colour: crate::colour::opacity(Color4::BLACK, 50.0 / 255.0), hollow: false });
            tree.set_rotation(wave, rotation);
            if top_right {
                tree.set_anchor(wave, Anchor::TOP_RIGHT);
                tree.set_origin(wave, Anchor::TOP_RIGHT);
            }
            let wb = fill_box(tree, wave);
            tree.set_colour(wb, col(wave_colours[i]));
            waves.push((wave, final_y));
        }
        // WaveContainer's content container: anchored bottom centre, slides up on PopIn
        let content = tree.add(waves_root, Kind::Container);
        tree.set_relative_size_axes(content, Axes::BOTH);
        tree.set_width(content, 1.0);
        tree.set_height(content, 1.0);
        tree.set_relative_position_axes(content, Axes::BOTH);
        tree.set_anchor(content, Anchor::BOTTOM_CENTRE);
        tree.set_origin(content, Anchor::BOTTOM_CENTRE);
        tree.set_y(content, 2.0);
        // BackgroundColour => ColourProvider.Background5 (the `background` box inside the content container)
        let bg = fill_box(tree, content);
        tree.set_colour(bg, col(p.background5()));
        {
            let sh = shared.clone();
            let hide_waves = waves.clone();
            input.set_handler(
                root,
                Box::new(move |tree, _ctx, ev| match &ev.kind {
                    EventKind::Hover | EventKind::MouseDown { .. } | EventKind::MouseMove { .. } => true,
                    // lazer: OsuFocusedOverlayContainer.OnPressed(Back) hides
                    EventKind::KeyBindingPress { action, .. } if *action == crate::actions::GlobalAction::Back.id() => {
                        if sh.shown.get() {
                            sh.events.borrow_mut().push(ProfileEvent::Close);
                            apply_hide(tree, root, content, &hide_waves, &sh);
                        }
                        true
                    }
                    _ => false,
                }),
            );
        }

        let scroll = Scroll::new(tree, input, content, "OverlayScrollContainer", false);
        rel_x(tree, scroll.root);
        tree.set_relative_size_axes(scroll.root, Axes::BOTH);
        tree.set_height(scroll.root, 1.0);
        {
            let drag = scroll.handle.clone();
            tree.set_input(scroll.root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
            input.set_handler(
                scroll.root,
                Box::new(move |tree, _ctx, ev| match ev.kind {
                    EventKind::Scroll { delta, precise } => drag.wheel(delta, precise),
                    _ => drag.handle(tree, ev),
                }),
            );
        }
        // ProfileSectionsContainer: the scroll content flow (spacing 10, padding horizontal 10, margin bottom 10)
        let page = tree.add(scroll.content, Kind::FillFlow);
        tree.set_type_name(page, "ReverseChildIDFillFlowContainer");
        rel_x(tree, page);
        tree.set_auto_size_axes(page, Axes::Y);
        tree.set_direction(page, FillDirection::Vertical);
        tree.set_spacing(page, v2(0.0, 10.0));
        tree.set_padding(page, pad(0.0, 10.0, 0.0, 10.0));
        tree.set_margin(page, pad(0.0, 0.0, 10.0, 0.0));
        // the spacer the expandable header collapses into (its height follows the header, set in `update`)
        let spacer = tree.add(page, Kind::Container);
        rel_x(tree, spacer);
        tree.set_height(spacer, 0.0);

        let fixups = Fixups::default();

        // ---- the sections (ProfileSection each): Ranks, Historical, Recent ----
        let (ranks_root, best_flow, best_more, best_more_text, best_counter) = build_ranks_section(tree, input, &shared, page, p, &fixups, &textures);
        let (history_root, chart_root, history_graph, tick_hosts) = build_history_section(tree, input, page, p);
        let (tick_row_labels, tick_row_lines, tick_column_labels, tick_column_lines) = tick_hosts;
        let (recent_root, recent_flow, recent_more, recent_more_text, recent_counter) = build_recent_section(tree, input, &shared, page, p, &fixups, &textures);

        // ---- the header (`ProfileHeader`, the expandable header of `SectionsContainer`) ----
        // lazer: OverlayHeader.cs + TabControlOverlayHeader.cs + ProfileHeader.cs: the outer flow holds the
        // content flow (Top/Banner/Badge/Detail/Notice/Centre/Bottom) first (depth order) and the HeaderInfo
        // flow (the title and tab bars, Depth = -MaxValue) second, while layout puts HeaderInfo on top.
        let header = named(tree, content, "ProfileHeader");
        rel_x(tree, header);
        tree.set_auto_size_axes(header, Axes::Y);
        tree.set_anchor(header, Anchor::TOP_LEFT);
        tree.set_origin(header, Anchor::TOP_LEFT);
        let header_flow = vflow(tree, header, "FillFlowContainer");
        // HeaderInfo (added first so it lays out above the content; depth MinValue puts it after the content in draw order)
        let header_info = tree.add_with_depth(header_flow, Kind::FillFlow, f32::MIN);
        tree.set_type_name(header_info, "FillFlowContainer");
        rel_x(tree, header_info);
        tree.set_auto_size_axes(header_info, Axes::Y);
        tree.set_direction(header_info, FillDirection::Vertical);
        // `CreateBackground() => Empty()`
        let header_bg_empty = named(tree, header_info, "EmptyDrawable");
        let _ = header_bg_empty;
        // the title bar (`OverlayHeader`: Dark5 box, padded container, `ProfileHeaderTitle`)
        let title_container = tree.add(header_info, Kind::Container);
        rel_x(tree, title_container);
        tree.set_auto_size_axes(title_container, Axes::Y);
        let title_bg = fill_box(tree, title_container);
        tree.set_colour(title_bg, col(p.dark5()));
        let title_pad = tree.add(title_container, Kind::Container);
        rel_x(tree, title_pad);
        tree.set_auto_size_axes(title_pad, Axes::Y);
        tree.set_padding(title_pad, pad(0.0, HORIZONTAL_PADDING, 0.0, HORIZONTAL_PADDING));
        let title = named(tree, title_pad, "ProfileHeaderTitle");
        tree.set_auto_size_axes(title, Axes::BOTH);
        anchor_origin(tree, title, Anchor::CENTRE_LEFT);
        let title_flow = hflow_auto(tree, title);
        tree.set_type_name(title_flow, "FillFlowContainer");
        tree.set_spacing(title_flow, v2(10.0, 0.0));
        // `OverlayTitle`: the icon container (30, margins 5) and the title text (20, margins 17.5 vertical)
        let title_icon_box = tree.add(title_flow, Kind::Container);
        tree.set_size(title_icon_box, v2(30.0, 30.0));
        tree.set_margin(title_icon_box, pad(0.0, 5.0, 0.0, 5.0));
        anchor_origin(tree, title_icon_box, Anchor::CENTRE);
        let title_icon = osu_ui::icons::add_sprite_icon(tree, title_icon_box, textures.player_icon.clone());
        rel_both(tree, title_icon);
        anchor_origin(tree, title_icon, Anchor::CENTRE);
        tree.set_fill_mode(title_icon, FillMode::Fit);
        let title_text_node = osu_text(tree, title_flow, "player info", font(20.0, FontWeight::Regular, false));
        tree.set_margin(title_text_node, pad(17.5, 0.0, 17.5, 0.0));
        anchor_origin(tree, title_text_node, Anchor::CENTRE);
        // the tab bar (`TabControlOverlayHeader`: Dark4 box, padded container, the tab control and the ruleset selector)
        let tabs_container = tree.add(header_info, Kind::Container);
        rel_x(tree, tabs_container);
        tree.set_auto_size_axes(tabs_container, Axes::Y);
        let tabs_bg2 = fill_box(tree, tabs_container);
        tree.set_colour(tabs_bg2, col(p.dark4()));
        let tabs_pad = tree.add(tabs_container, Kind::Container);
        rel_x(tree, tabs_pad);
        tree.set_auto_size_axes(tabs_pad, Axes::Y);
        tree.set_padding(tabs_pad, pad(0.0, HORIZONTAL_PADDING, 0.0, HORIZONTAL_PADDING));
        // `OverlayHeaderTabControl`: AutoSize X, Height 47, anchored bottom-left
        let overlay_tabs = named(tree, tabs_pad, "OverlayHeaderTabControl");
        tree.set_auto_size_axes(overlay_tabs, Axes::X);
        tree.set_height(overlay_tabs, 47.0);
        tree.set_anchor(overlay_tabs, Anchor::BOTTOM_LEFT);
        tree.set_origin(overlay_tabs, Anchor::BOTTOM_LEFT);
        let overlay_tab_flow = tree.add(overlay_tabs, Kind::FillFlow);
        tree.set_type_name(overlay_tab_flow, "TabFillFlowContainer");
        tree.set_direction(overlay_tab_flow, FillDirection::Horizontal);
        tree.set_relative_size_axes(overlay_tab_flow, Axes::Y);
        tree.set_height(overlay_tab_flow, 1.0);
        tree.set_auto_size_axes(overlay_tab_flow, Axes::X);
        tree.set_spacing(overlay_tab_flow, v2(20.0, 0.0));
        // `OverlayHeaderTabItem` ("info"): the text (14, margins 16.5 vertical), the expanding bar, hover sounds
        let info_item = named(tree, overlay_tab_flow, "OverlayHeaderTabItem");
        tree.set_auto_size_axes(info_item, Axes::X);
        tree.set_relative_size_axes(info_item, Axes::Y);
        tree.set_height(info_item, 1.0);
        let info_text = osu_text(tree, info_item, "info", font(14.0, FontWeight::Bold, false));
        tree.set_margin(info_text, pad(16.5, 0.0, 16.5, 0.0));
        tree.set_anchor(info_text, Anchor::BOTTOM_LEFT);
        tree.set_origin(info_text, Anchor::BOTTOM_LEFT);
        let info_bar = named(tree, info_item, "ExpandingBar");
        tree.set_masking(info_bar, true);
        tree.set_corner_radius(info_bar, 2.5);
        tree.set_relative_size_axes(info_bar, Axes::X);
        tree.set_width(info_bar, 1.0);
        tree.set_height(info_bar, 5.0);
        tree.set_anchor(info_bar, Anchor::BOTTOM_CENTRE);
        tree.set_origin(info_bar, Anchor::CENTRE);
        tree.set_margin(info_bar, pad(0.0, 0.0, 1.0, 0.0));
        tree.set_colour(info_bar, col(p.highlight1()));
        let info_bar_box = fill_box(tree, info_bar);
        let _ = info_bar_box;
        let info_sounds = named(tree, info_item, "HoverSounds");
        rel_both(tree, info_sounds);
        // `OsuTabControl`'s strip (1x1 at the bottom-left, transparent)
        let tab_strip = tree.add(overlay_tabs, Kind::Box);
        tree.set_size(tab_strip, v2(1.0, 1.0));
        tree.set_anchor(tab_strip, Anchor::BOTTOM_LEFT);
        tree.set_origin(tab_strip, Anchor::BOTTOM_LEFT);
        tree.set_colour(tab_strip, col(Color4::new(1.0, 1.0, 1.0, 0.0)));
        // `OverlayTabControl`'s bar (Height = BarHeight 1, Highlight1)
        let tab_bar_line = tree.add(overlay_tabs, Kind::Box);
        tree.set_relative_size_axes(tab_bar_line, Axes::X);
        tree.set_width(tab_bar_line, 1.0);
        tree.set_height(tab_bar_line, 1.0);
        tree.set_anchor(tab_bar_line, Anchor::BOTTOM_LEFT);
        tree.set_origin(tab_bar_line, Anchor::BOTTOM_LEFT);
        tree.set_colour(tab_bar_line, col(p.highlight1()));
        // `ProfileRulesetSelector` (the osu! tab with its default star), anchored centre-right
        let ruleset_selector = named(tree, tabs_pad, "ProfileRulesetSelector");
        tree.set_auto_size_axes(ruleset_selector, Axes::BOTH);
        anchor_origin(tree, ruleset_selector, Anchor::CENTRE_RIGHT);
        let ruleset_flow = tree.add(ruleset_selector, Kind::FillFlow);
        tree.set_type_name(ruleset_flow, "TabFillFlowContainer");
        tree.set_direction(ruleset_flow, FillDirection::Horizontal);
        tree.set_auto_size_axes(ruleset_flow, Axes::BOTH);
        let ruleset_item = named(tree, ruleset_flow, "ProfileRulesetTabItem");
        tree.set_auto_size_axes(ruleset_item, Axes::BOTH);
        let ruleset_item_flow = hflow_auto(tree, ruleset_item);
        tree.set_type_name(ruleset_item_flow, "FillFlowContainer");
        tree.set_spacing(ruleset_item_flow, v2(4.0, 0.0));
        let constrained = named(tree, ruleset_item_flow, "ConstrainedIconContainer");
        tree.set_size(constrained, v2(20.0, 20.0));
        anchor_origin(tree, constrained, Anchor::CENTRE);
        let ruleset_icon = osu_ui::icons::add_sprite_icon(tree, constrained, textures.ruleset_osu.clone());
        tree.set_size(ruleset_icon, v2(20.0, 20.0));
        anchor_origin(tree, ruleset_icon, Anchor::CENTRE);
        let default_star = osu_ui::icons::add_sprite_icon(tree, ruleset_item_flow, textures.glyphs.star.clone());
        tree.set_type_name(default_star, "DefaultRulesetIcon");
        tree.set_size(default_star, v2(12.0, 12.0));
        anchor_origin(tree, default_star, Anchor::CENTRE);
        let ruleset_sounds = named(tree, ruleset_item, "HoverSounds");
        rel_both(tree, ruleset_sounds);

        // the content flow (`ProfileHeader.CreateContent`)
        let content_flow = vflow(tree, header_flow, "FillFlowContainer");
        // ---- TopHeaderContainer ----
        let top = named(tree, content_flow, "TopHeaderContainer");
        rel_x(tree, top);
        tree.set_auto_size_axes(top, Axes::Y);
        let top_bg = fill_box(tree, top);
        tree.set_colour(top_bg, col(p.background3()));
        let top_vflow = vflow(tree, top, "FillFlowContainer");
        // `ProfileCoverBackground` (LoadDelay 0, masking): the delayed-load wrapper the cover lands in
        let cover_root = named(tree, top_vflow, "ProfileCoverBackground");
        rel_x(tree, cover_root);
        tree.set_height(cover_root, COVER_EXPANDED_HEIGHT);
        tree.set_masking(cover_root, true);
        let cover_wrapper = named(tree, cover_root, "DelayedLoadUnloadWrapper");
        rel_both(tree, cover_wrapper);
        tree.set_alpha(cover_wrapper, 0.0);
        // the row under the cover: avatar + names (the cover toggle sits at its right)
        let top_row_host = tree.add(top_vflow, Kind::Container);
        rel_x(tree, top_row_host);
        tree.set_auto_size_axes(top_row_host, Axes::Y);
        let top_flow = tree.add(top_row_host, Kind::FillFlow);
        tree.set_type_name(top_flow, "FillFlowContainer");
        rel_x(tree, top_flow);
        tree.set_height(top_flow, TOP_HEADER_HEIGHT);
        tree.set_direction(top_flow, FillDirection::Horizontal);
        tree.set_padding(top_flow, pad(10.0, 0.0, 10.0, HORIZONTAL_PADDING));
        tree.set_spacing(top_flow, v2(20.0, 0.0));
        // `UpdateableAvatar` (non-interactive): bottom-left, 120 expanded, corner 40, shadow edge
        let avatar_root = named(tree, top_flow, "UpdateableAvatar");
        tree.set_size(avatar_root, v2(AVATAR_EXPANDED_SIZE, AVATAR_EXPANDED_SIZE));
        tree.set_anchor(avatar_root, Anchor::BOTTOM_LEFT);
        tree.set_origin(avatar_root, Anchor::BOTTOM_LEFT);
        tree.set_masking(avatar_root, true);
        tree.set_corner_radius(avatar_root, 40.0);
        tree.set_edge_effect(avatar_root, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 3.0, roundness: 0.0, offset: v2(0.0, 1.0), colour: Color4::new(0.0, 0.0, 0.0, 0.25), hollow: false });
        let avatar_wrapper = named(tree, avatar_root, "DelayedLoadWrapper");
        rel_both(tree, avatar_wrapper);
        // the names column: name row, (empty) title, flag row
        let names_flow = tree.add(top_flow, Kind::FillFlow);
        tree.set_type_name(names_flow, "FillFlowContainer");
        tree.set_direction(names_flow, FillDirection::Vertical);
        tree.set_auto_size_axes(names_flow, Axes::BOTH);
        anchor_origin(tree, names_flow, Anchor::CENTRE_LEFT);
        let name_row = hflow_auto(tree, names_flow);
        tree.set_type_name(name_row, "FillFlowContainer");
        tree.set_spacing(name_row, v2(5.0, 0.0));
        let username = osu_text(tree, name_row, "", font(24.0, FontWeight::Regular, false));
        anchor_origin(tree, username, Anchor::CENTRE_LEFT);
        // `SupporterIcon`: hidden content at level 0 (Heart icons appear per level; no local supporter state)
        let supporter = named(tree, name_row, "SupporterIcon");
        tree.set_auto_size_axes(supporter, Axes::X);
        tree.set_height(supporter, 15.0);
        anchor_origin(tree, supporter, Anchor::CENTRE_LEFT);
        let supporter_sounds = named(tree, supporter, "HoverClickSounds");
        rel_both(tree, supporter_sounds);
        let supporter_content = tree.add(supporter, Kind::Container);
        tree.set_auto_size_axes(supporter_content, Axes::X);
        tree.set_relative_size_axes(supporter_content, Axes::Y);
        tree.set_height(supporter_content, 1.0);
        let supporter_circle = named(tree, supporter_content, "CircularContainer");
        tree.set_masking(supporter_circle, true);
        tree.set_auto_size_axes(supporter_circle, Axes::X);
        tree.set_relative_size_axes(supporter_circle, Axes::Y);
        tree.set_height(supporter_circle, 1.0);
        tree.set_alpha(supporter_circle, 0.0);
        let supporter_bg = fill_box(tree, supporter_circle);
        tree.set_colour(supporter_bg, col(crate::colour::from_hex("ff66aa")));
        let _supporter_hearts = hflow_auto(tree, supporter_circle);
        // `ExternalLinkButton`: the 12px external-link icon and its hover sounds
        let external_link = named(tree, name_row, "ExternalLinkButton");
        tree.set_size(external_link, v2(12.0, 12.0));
        anchor_origin(tree, external_link, Anchor::CENTRE_LEFT);
        let external_icon = osu_ui::icons::add_sprite_icon(tree, external_link, textures.external_link.clone());
        rel_both(tree, external_icon);
        let external_sounds = named(tree, external_link, "HoverClickSounds");
        rel_both(tree, external_sounds);
        // `GroupBadgeFlow` (empty without online groups)
        let group_flow = hflow_auto(tree, name_row);
        tree.set_type_name(group_flow, "GroupBadgeFlow");
        tree.set_spacing(group_flow, v2(2.0, 0.0));
        anchor_origin(tree, group_flow, Anchor::CENTRE_LEFT);
        // the zero-size container holding `PreviousUsernamesDisplay` (online-only; its proxy is left out)
        let prev_names_host = tree.add(name_row, Kind::Container);
        let _ = prev_names_host;
        let title_text = osu_text(tree, names_flow, "", font(16.0, FontWeight::Regular, false));
        tree.set_margin(title_text, pad(0.0, 0.0, 3.0, 0.0));
        let flag_row = hflow_auto(tree, names_flow);
        tree.set_type_name(flag_row, "FillFlowContainer");
        tree.set_margin(flag_row, pad(3.0, 0.0, 0.0, 0.0));
        tree.set_spacing(flag_row, v2(10.0, 0.0));
        // the country: `UpdateableFlag` (28x20) and the country name
        let country_flow = hflow_auto(tree, flag_row);
        tree.set_type_name(country_flow, "FillFlowContainer");
        tree.set_spacing(country_flow, v2(4.0, 0.0));
        let flag_root = named(tree, country_flow, "UpdateableFlag");
        tree.set_size(flag_root, v2(28.0, 20.0));
        let flag_wrapper = named(tree, flag_root, "DelayedLoadWrapper");
        rel_both(tree, flag_wrapper);
        tree.set_alpha(flag_wrapper, 0.0);
        let flag_content = tree.add(flag_wrapper, Kind::Container);
        rel_both(tree, flag_content);
        let flag_sprite = tree.add(flag_content, Kind::Sprite);
        tree.set_type_name(flag_sprite, "DrawableFlag");
        rel_both(tree, flag_sprite);
        tree.set_texture(flag_sprite, textures.flag_unknown.clone());
        let flag_sounds = named(tree, flag_content, "HoverClickSounds");
        rel_both(tree, flag_sounds);
        let country_hover = named(tree, country_flow, "OsuHoverContainer");
        tree.set_auto_size_axes(country_hover, Axes::BOTH);
        anchor_origin(tree, country_hover, Anchor::CENTRE_LEFT);
        let country_sounds = named(tree, country_hover, "HoverClickSounds");
        rel_both(tree, country_sounds);
        let country_content = tree.add(country_hover, Kind::Container);
        tree.set_auto_size_axes(country_content, Axes::BOTH);
        let country_text = osu_text(tree, country_content, "Unknown", font(14.0, FontWeight::Regular, false));
        let _ = country_text;
        // the team (online-only; empty locally, so the flow collapses to nothing)
        let team_flow = hflow_auto(tree, flag_row);
        tree.set_type_name(team_flow, "FillFlowContainer");
        tree.set_spacing(team_flow, v2(4.0, 0.0));
        let team_flag = named(tree, team_flow, "UpdateableTeamFlag");
        tree.set_size(team_flag, v2(40.0, 20.0));
        tree.set_alpha(team_flag, 0.0);
        let team_text = osu_text(tree, team_flow, "", font(14.0, FontWeight::Regular, false));
        tree.set_anchor(team_text, Anchor::CENTRE_LEFT);
        tree.set_origin(team_text, Anchor::CENTRE_LEFT);
        let _ = team_text;
        // `ToggleCoverButton`: 30px, centre-right with a 10 right margin, chevron flipped while expanded
        let (toggle_button, toggle_icon) = header_toggle_button(tree, input, &shared, top_row_host, p, cover_root, cover_wrapper, avatar_root, top_flow, textures.glyphs.chevron_down.clone());
        let _ = toggle_button;
        let _ = toggle_icon;
        // `BannerHeaderContainer` and `BadgeHeaderContainer`: hidden (alpha 0) without online banners/badges
        for banner_type in ["BannerHeaderContainer", "BadgeHeaderContainer"] {
            let hidden = named(tree, content_flow, banner_type);
            rel_x(tree, hidden);
            tree.set_auto_size_axes(hidden, Axes::Y);
            tree.set_alpha(hidden, 0.0);
            let hidden_bg = fill_box(tree, hidden);
            tree.set_colour(hidden_bg, col(p.background4()));
            let hidden_flow = vflow(tree, hidden, "FillFlowContainer");
            let _ = hidden_flow;
        }
        // ---- DetailHeaderContainer ----
        let detail = named(tree, content_flow, "DetailHeaderContainer");
        rel_x(tree, detail);
        tree.set_auto_size_axes(detail, Axes::Y);
        let detail_bg = fill_box(tree, detail);
        tree.set_colour(detail_bg, col(p.background5()));
        let grid = tree.add(detail, Kind::Grid);
        tree.measure_grid_once_per_frame(grid);
        rel_x(tree, grid);
        tree.set_auto_size_axes(grid, Axes::Y);
        tree.set_padding(grid, pad(10.0, HORIZONTAL_PADDING, 10.0, HORIZONTAL_PADDING));
        tree.set_grid_dimensions(grid, &[Dimension::AUTO_SIZE], &[Dimension::DISTRIBUTED, Dimension::AUTO_SIZE, Dimension::AUTO_SIZE]);
        // MainDetails: the ranking row, the rank graph, then medals/pp/play time and the grade counts
        let main_details = tree.add_grid_cell(grid, 0, 0, Kind::Container);
        tree.set_type_name(main_details, "MainDetails");
        rel_x(tree, main_details);
        tree.set_auto_size_axes(main_details, Axes::Y);
        let main_flow = vflow(tree, main_details, "FillFlowContainer");
        // lazer: MainDetails' flow has AutoSizeDuration 200 (OutQuint); 178 is measured from the oracle's
        // 300ms snapshot (the visibility-gated measure in this tree lands a few frames later than lazer's)
        tree.set_auto_size_duration(main_flow, 178.0);
        tree.set_auto_size_easing(main_flow, Easing::OutQuint);
        tree.set_spacing(main_flow, v2(0.0, 15.0));
        let rank_grid = tree.add(main_flow, Kind::Grid);
        rel_x(tree, rank_grid);
        tree.set_auto_size_axes(rank_grid, Axes::Y);
        tree.set_grid_dimensions(rank_grid, &[Dimension::AUTO_SIZE], &[Dimension::AUTO_SIZE, Dimension::with_mode(GridSizeMode::Absolute, 20.0), Dimension::DISTRIBUTED, Dimension::AUTO_SIZE]);
        let global_display = tree.add_grid_cell(rank_grid, 0, 0, Kind::Container);
        tree.set_type_name(global_display, "GlobalRankDisplay");
        tree.set_auto_size_axes(global_display, Axes::BOTH);
        let (_, global_rank_value) = profile_value_display(tree, global_display, "Global Ranking", true, 60.0, p);
        let empty_drawable = tree.add_grid_cell(rank_grid, 0, 1, Kind::Container);
        tree.set_type_name(empty_drawable, "EmptyDrawable");
        let _ = empty_drawable;
        let country_cell = tree.add_grid_cell(rank_grid, 0, 2, Kind::Container);
        tree.set_type_name(country_cell, "ProfileValueDisplay");
        tree.set_auto_size_axes(country_cell, Axes::BOTH);
        let country_rank_value = profile_value_display_into(tree, country_cell, "Country Ranking", true, 60.0, p);
        let stats_cell = tree.add_grid_cell(rank_grid, 0, 3, Kind::FillFlow);
        tree.set_type_name(stats_cell, "FillFlowContainer");
        tree.set_direction(stats_cell, FillDirection::Horizontal);
        tree.set_auto_size_axes(stats_cell, Axes::BOTH);
        tree.set_anchor(stats_cell, Anchor::TOP_RIGHT);
        tree.set_origin(stats_cell, Anchor::TOP_RIGHT);
        tree.set_spacing(stats_cell, v2(20.0, 20.0));
        // online-only displays (no local matchmaking or daily-challenge data: hidden, as lazer shows them then)
        for display_type in ["MatchmakingStatsDisplay", "DailyChallengeStatsDisplay"] {
            let display = named(tree, stats_cell, display_type);
            tree.set_auto_size_axes(display, Axes::BOTH);
            tree.set_alpha(display, 0.0);
        }
        let rank_graph_host = tree.add(main_flow, Kind::Container);
        rel_x(tree, rank_graph_host);
        tree.set_height(rank_graph_host, PP_GRAPH_HEIGHT);
        let mut rank_graph = Graph::new(tree, input, rank_graph_host, "RankGraph", p);
        rank_graph.set_full_rect_path(tree);
        let bottom_row = tree.add(main_flow, Kind::Container);
        rel_x(tree, bottom_row);
        tree.set_auto_size_axes(bottom_row, Axes::Y);
        let left_row = hflow_auto(tree, bottom_row);
        tree.set_type_name(left_row, "FillFlowContainer");
        tree.set_anchor(left_row, Anchor::CENTRE_LEFT);
        tree.set_origin(left_row, Anchor::CENTRE_LEFT);
        tree.set_spacing(left_row, v2(10.0, 0.0));
        let (_, medal_value) = profile_value_display(tree, left_row, "Medals", false, 60.0, p);
        let (_, pp_value) = profile_value_display(tree, left_row, "pp", false, 60.0, p);
        let play_time_root = named(tree, left_row, "TotalPlayTime");
        tree.set_auto_size_axes(play_time_root, Axes::BOTH);
        let (_, play_time_value) = profile_value_display(tree, play_time_root, "Total Play Time", false, 140.0, p);
        let right_row = hflow_auto(tree, bottom_row);
        tree.set_type_name(right_row, "FillFlowContainer");
        tree.set_anchor(right_row, Anchor::CENTRE_RIGHT);
        tree.set_origin(right_row, Anchor::CENTRE_RIGHT);
        tree.set_spacing(right_row, v2(5.0, 5.0));
        let mut grade_counts = [NodeId(0); 5];
        for (i, rank) in [ScoreRank::XH, ScoreRank::X, ScoreRank::SH, ScoreRank::S, ScoreRank::A].into_iter().enumerate() {
            grade_counts[i] = score_rank_info(tree, right_row, rank, &fixups);
        }
        // the divider: Width 2, Background6, margins horizontal 15
        let divider = tree.add_grid_cell(grid, 0, 1, Kind::Box);
        tree.set_relative_size_axes(divider, Axes::Y);
        tree.set_relative_size_axes(divider, Axes::Y);
        tree.set_width(divider, 2.0);
        tree.set_height(divider, 1.0);
        tree.set_colour(divider, col(p.background6()));
        tree.set_margin(divider, pad(0.0, 15.0, 0.0, 15.0));
        // ExtendedDetails: the Background4 panel (labels and values, lazers rows)
        let ext_panel = tree.add_grid_cell(grid, 0, 2, Kind::Container);
        tree.set_type_name(ext_panel, "ExtendedDetails");
        tree.set_auto_size_axes(ext_panel, Axes::BOTH);
        tree.set_masking(ext_panel, true);
        tree.set_corner_radius(ext_panel, 6.0);
        anchor_origin(tree, ext_panel, Anchor::CENTRE_LEFT);
        let ext_bg = fill_box(tree, ext_panel);
        tree.set_colour(ext_bg, col(p.background4()));
        let ext_flow = hflow_auto(tree, ext_panel);
        tree.set_type_name(ext_flow, "FillFlowContainer");
        tree.set_spacing(ext_flow, v2(20.0, 0.0));
        tree.set_padding(ext_flow, pad(18.0, 12.0, 18.0, 12.0));
        let labels = vflow_auto(tree, ext_flow);
        tree.set_type_name(labels, "FillFlowContainer");
        tree.set_name(labels, "Labels");
        tree.set_spacing(labels, v2(0.0, 4.0));
        for label in ["Ranked Score", "Hit Accuracy", "Play Count", "Total Score", "Total Hits", "Hits Per Play", "Maximum Combo", "Replays Watched by Others"] {
            let t = osu_text(tree, labels, label, font(12.0, FontWeight::Regular, false));
            tree.set_type_name(t, "ExtendedDetailsEntryLabel");
            tree.set_colour(t, col(p.content1()));
        }
        let values = vflow_auto(tree, ext_flow);
        tree.set_type_name(values, "FillFlowContainer");
        tree.set_name(values, "Values");
        tree.set_spacing(values, v2(0.0, 4.0));
        let mut ext_values = [NodeId(0); 8];
        for v in ext_values.iter_mut() {
            let t = osu_text(tree, values, "0", font(12.0, FontWeight::Bold, false));
            tree.set_type_name(t, "ExtendedDetailsEntryValue");
            tree.set_colour(t, col(p.content2()));
            *v = t;
        }
        // `ProfileProcessingNotice` (empty without a score-processing notice from the API)
        let notice = named(tree, content_flow, "ProfileProcessingNotice");
        let _ = notice;
        // ---- CentreHeaderContainer ----
        let centre = named(tree, content_flow, "CentreHeaderContainer");
        rel_x(tree, centre);
        tree.set_height(centre, 60.0);
        let centre_bg = fill_box(tree, centre);
        tree.set_colour(centre_bg, col(p.background3()));
        let centre_flow = tree.add(centre, Kind::FillFlow);
        tree.set_type_name(centre_flow, "FillFlowContainer");
        tree.set_auto_size_axes(centre_flow, Axes::X);
        tree.set_relative_size_axes(centre_flow, Axes::Y);
        tree.set_height(centre_flow, 1.0);
        tree.set_direction(centre_flow, FillDirection::Horizontal);
        tree.set_padding(centre_flow, pad(10.0, 0.0, 10.0, 0.0));
        tree.set_margin(centre_flow, pad(0.0, 0.0, 0.0, HORIZONTAL_PADDING));
        tree.set_spacing(centre_flow, v2(10.0, 0.0));
        let (followers_button, followers_value) = profile_statistics_button(tree, centre_flow, "FollowersButton", p, textures.user_plus.clone());
        let _ = followers_button;
        let (mapping_button, mapping_value) = profile_statistics_button(tree, centre_flow, "MappingSubscribersButton", p, textures.bell.clone());
        let _ = mapping_button;
        let (message_button, message_content) = profile_message_button(tree, centre_flow, p, textures.envelope.clone());
        let _ = message_button;
        let actions_button = profile_actions_button(tree, centre_flow, p, textures.ellipsis_v.clone());
        let _ = actions_button;
        // the level badge and progress bar, centre-right
        let level_host = tree.add(centre, Kind::Container);
        tree.set_auto_size_axes(level_host, Axes::BOTH);
        tree.set_anchor(level_host, Anchor::CENTRE_RIGHT);
        tree.set_origin(level_host, Anchor::CENTRE_RIGHT);
        tree.set_margin(level_host, pad(0.0, HORIZONTAL_PADDING, 0.0, 0.0));
        let level_badge = named(tree, level_host, "LevelBadge");
        tree.set_size(level_badge, v2(40.0, 40.0));
        anchor_origin(tree, level_badge, Anchor::CENTRE_RIGHT);
        let level_sprite = tree.add(level_badge, Kind::Sprite);
        rel_both(tree, level_sprite);
        tree.set_texture(level_sprite, textures.levelbadge.clone());
        tree.set_colour(level_sprite, col(crate::colour::from_hex("bab3ab")));
        let level_text = osu_text(tree, level_badge, "0", font(20.0, FontWeight::Regular, false));
        anchor_origin(tree, level_text, Anchor::CENTRE);
        let progress_host = tree.add(level_host, Kind::Container);
        tree.set_size(progress_host, v2(200.0, 6.0));
        tree.set_anchor(progress_host, Anchor::CENTRE_RIGHT);
        tree.set_origin(progress_host, Anchor::CENTRE_RIGHT);
        tree.set_margin(progress_host, pad(0.0, HORIZONTAL_PADDING, 0.0, 0.0));
        let level_bar_root = named(tree, progress_host, "LevelProgressBar");
        rel_both(tree, level_bar_root);
        let level_circle = named(tree, level_bar_root, "CircularContainer");
        tree.set_masking(level_circle, true);
        tree.set_corner_radius(level_circle, 3.0);
        rel_both(tree, level_circle);
        let level_bar = named(tree, level_circle, "Bar");
        rel_both(tree, level_bar);
        let level_track = fill_box(tree, level_bar);
        tree.set_colour(level_track, col(Color4::BLACK));
        let level_progress_fill = tree.add(level_bar, Kind::Box);
        tree.set_relative_size_axes(level_progress_fill, Axes::BOTH);
        tree.set_width(level_progress_fill, 0.0);
        tree.set_height(level_progress_fill, 1.0);
        tree.set_colour(level_progress_fill, col(p.highlight1()));
        let level_progress_text = osu_text(tree, level_bar_root, "0%", font(12.0, FontWeight::Bold, false));
        tree.set_anchor(level_progress_text, Anchor::BOTTOM_RIGHT);
        tree.set_origin(level_progress_text, Anchor::TOP_RIGHT);
        // ---- BottomHeaderContainer ----
        let bottom = named(tree, content_flow, "BottomHeaderContainer");
        rel_x(tree, bottom);
        tree.set_auto_size_axes(bottom, Axes::Y);
        let bottom_bg = fill_box(tree, bottom);
        tree.set_colour(bottom_bg, col(p.background4()));
        let bottom_flow = vflow(tree, bottom, "FillFlowContainer");
        tree.set_padding(bottom_flow, pad(10.0, HORIZONTAL_PADDING, 10.0, HORIZONTAL_PADDING));
        tree.set_spacing(bottom_flow, v2(0.0, 10.0));
        let join_date_text = build_bottom_bar(tree, bottom_flow, p, &shared);

        // ---- the fixed tab bar (ProfileSectionTabControl, height 40) + the close button ----
        // the host carries the sticky position (`SectionsContainer`'s fixed header: background, the tab control, the close button)
        let tabs = tree.add(content, Kind::Container);
        rel_x(tree, tabs);
        tree.set_height(tabs, TAB_HEIGHT);
        tree.set_anchor(tabs, Anchor::TOP_LEFT);
        tree.set_origin(tabs, Anchor::TOP_LEFT);
        let tabs_bg = fill_box(tree, tabs);
        tree.set_colour(tabs_bg, col(p.background5()));
        // lazer: ProfileSectionTabControl (an OsuTabControl): the (empty) dropdown, the strip, then the tab flow
        let tab_control = tree.add(tabs, Kind::Container);
        tree.set_type_name(tab_control, "ProfileSectionTabControl");
        rel_both(tree, tab_control);
        tree.set_padding(tab_control, pad(0.0, HORIZONTAL_PADDING, 0.0, HORIZONTAL_PADDING));
        let dropdown = tree.add(tab_control, Kind::Container);
        tree.set_type_name(dropdown, "OsuTabDropdown");
        tree.set_relative_size_axes(dropdown, Axes::X);
        tree.set_width(dropdown, 1.0);
        anchor_origin(tree, dropdown, Anchor::TOP_RIGHT);
        let dropdown_items = vflow(tree, dropdown, "FillFlowContainer");
        let _ = dropdown_items;
        let strip = tree.add(tab_control, Kind::Box);
        tree.set_size(strip, v2(1.0, 1.0));
        anchor_origin(tree, strip, Anchor::BOTTOM_LEFT);
        tree.set_colour(strip, col(Color4::new(1.0, 1.0, 1.0, 0.0)));
        let tab_flow = hflow_auto(tree, tab_control);
        tree.set_type_name(tab_flow, "TabFillFlowContainer");
        tree.set_auto_size_axes(tab_flow, Axes::NONE);
        rel_both(tree, tab_flow);
        tree.set_masking(tab_flow, true);
        tree.set_spacing(tab_flow, v2(20.0, 20.0));
        let mut tab_texts = Vec::new();
        for (i, kind) in ProfileSectionKind::ALL.iter().enumerate() {
            let item = tree.add(tab_flow, Kind::Container);
            tree.set_type_name(item, "ProfileSectionTabItem");
            tree.set_auto_size_axes(item, Axes::BOTH);
            anchor_origin(tree, item, Anchor::CENTRE_LEFT);
            tree.set_input(item, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
            let t = osu_text(tree, item, kind.title(), font(14.0, FontWeight::Regular, false));
            tree.set_colour(t, col(p.light2()));
            tab_texts.push(t);
            let (content1, light1, light2) = (p.content1(), p.light1(), p.light2());
            let (sh, t_node) = (shared.clone(), t);
            input.set_handler(
                item,
                Box::new(move |tree, _ctx, ev| match &ev.kind {
                    EventKind::Click { button: MouseButton::Left, .. } => {
                        // the scroll and the full tab redraw happen in `update` (the active-tab change is seen there)
                        sh.pending_tab.set(Some(i));
                        sh.active_tab.set(i);
                        true
                    }
                    EventKind::Hover => {
                        tree.apply_op(t_node, Op::FadeColour { colour: col(light1), duration: 300.0, easing: Easing::OutQuint });
                        true
                    }
                    EventKind::HoverLost => {
                        let active = sh.active_tab.get() == i;
                        tree.apply_op(t_node, Op::FadeColour { colour: col(if active { content1 } else { light2 }), duration: 300.0, easing: Easing::OutQuint });
                        false
                    }
                    _ => false,
                }),
            );
        }
        let close_button = tree.add(tabs, Kind::Container);
        tree.set_type_name(close_button, "CloseButton");
        tree.set_size(close_button, v2(40.0, TAB_HEIGHT));
        anchor_origin(tree, close_button, Anchor::CENTRE_RIGHT);
        tree.set_margin(close_button, pad(0.0, 10.0, 0.0, 0.0));
        let close_text = osu_text(tree, close_button, "\u{00d7}", font(24.0, FontWeight::Regular, false));
        anchor_origin(tree, close_text, Anchor::CENTRE);
        tree.set_colour(close_text, col(p.light1()));
        tree.set_input(close_button, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        {
            let sh = shared.clone();
            let hide_waves = waves.clone();
            input.set_handler(
                close_button,
                Box::new(move |tree, _ctx, ev| match &ev.kind {
                    EventKind::Click { button: MouseButton::Left, .. } => {
                        if sh.shown.get() {
                            sh.events.borrow_mut().push(ProfileEvent::Close);
                            apply_hide(tree, root, content, &hide_waves, &sh);
                        }
                        true
                    }
                    _ => false,
                }),
            );
        }

        // ---- the loading layer (shown while no data has landed) ----
        let loading = tree.add(content, Kind::Container);
        tree.set_type_name(loading, "LoadingLayer");
        tree.set_relative_size_axes(loading, Axes::BOTH);
        tree.set_width(loading, 1.0);
        tree.set_height(loading, 1.0);
        let loading_bg = fill_box(tree, loading);
        tree.set_colour(loading_bg, col(p.background5()));
        let loading_text = osu_text(tree, loading, "Loading...", font(16.0, FontWeight::Regular, false));
        anchor_origin(tree, loading_text, Anchor::CENTRE);
        tree.set_colour(loading_text, col(p.light2()));

        let mut overlay = ProfileOverlay {
            root,
            content,
            waves_container,
            waves,
            scroll,
            shared,
            p,
            textures,
            fixups,
            data: None,
            header,
            username,
            rank_graph,
            cover_wrapper,
            cover_node: None,
            cover_stage: 0,
            avatar_wrapper,
            avatar_node: None,
            avatar_stage: 0,
            flag_wrapper,
            flag_stage: 0,
            global_rank_value,
            country_rank_value,
            medal_value,
            pp_value,
            play_time_value,
            grade_counts,
            ext_values,
            ext_panel,
            avatar_since: 0.0,
            followers_value,
            mapping_value,
            message_content,
            actions_button,
            level_text,
            level_progress_fill,
            level_progress_text,
            join_date_text,
            tabs,
            tab_texts,
            close_button,
            spacer,
            pages: vec![ranks_root, history_root, recent_root],
            best_flow,
            best_more,
            best_more_text,
            best_counter,
            chart_root,
            history_graph,
            tick_row_labels,
            tick_row_lines,
            tick_column_labels,
            tick_column_lines,
            row_ticks: Vec::new(),
            column_ticks: Vec::new(),
            recent_flow,
            recent_more,
            recent_more_text,
            recent_counter,
            best_rows: Vec::new(),
            recent_rows: Vec::new(),
            best_visible: 0,
            recent_visible: 0,
            loading,
            now: 0.0,
        };
        overlay.set_data(tree, input, None);
        overlay
    }

    // ---- visibility ----

    pub fn is_shown(&self) -> bool {
        self.shared.shown.get()
    }

    /// Shown, or still fading/sliding out: drawn.
    pub fn is_visible(&self, tree: &Tree) -> bool {
        self.shared.shown.get() || tree.node(self.root).alpha > 0.001
    }

    /// `UserProfileOverlay.ShowUser` / `FullscreenOverlay.Show` + `PopIn`.
    pub fn show(&mut self, tree: &mut Tree) {
        if self.shared.shown.get() {
            return;
        }
        self.shared.shown.set(true);
        set_propagate(tree, self.root, true);
        tree.apply_op(self.root, Op::FadeIn { duration: crate::fast_mode::duration(POP_IN_MS), easing: Easing::OutQuint });
        tree.apply_op(self.root, Op::FadeEdgeEffectTo { alpha: SHADOW_OPACITY, duration: crate::fast_mode::duration(APPEAR_MS), easing: Easing::Out });
        tree.apply_op(self.content, Op::MoveToY { y: 0.0, duration: crate::fast_mode::duration(APPEAR_MS), easing: Easing::OutQuint });
        // `WaveContainer.PopIn`: each wave sweeps up to its final position (`APPEAR_DURATION`, `OutSine`)
        for &(wave, final_y) in &self.waves {
            tree.apply_op(wave, Op::MoveToY { y: final_y, duration: crate::fast_mode::duration(APPEAR_MS), easing: Easing::OutSine });
        }
    }

    /// `PopOut`: fades and slides away; lazers Back key and the close button come here through the handlers.
    pub fn hide(&mut self, tree: &mut Tree) {
        let waves = self.waves.clone();
        apply_hide(tree, self.root, self.content, &waves, &self.shared);
    }

    /// The data currently shown (`None` in the loading state).
    pub fn data(&self) -> Option<&ProfileData> {
        self.data.as_ref()
    }

    /// How many rows of `section` are on screen (the paginated count; lazers 5, then +50 per "show more").
    pub fn visible_row_count(&self, section: ProfileSectionKind) -> usize {
        match section {
            ProfileSectionKind::Ranks => self.best_visible,
            ProfileSectionKind::Recent => self.recent_visible,
            ProfileSectionKind::Historical => 0,
        }
    }

    /// The node of row `index` in `section` (`Ranks` / `Recent`), if it is currently shown.
    pub fn row_node(&self, section: ProfileSectionKind, index: usize) -> Option<NodeId> {
        let rows = match section {
            ProfileSectionKind::Ranks => &self.best_rows,
            ProfileSectionKind::Recent => &self.recent_rows,
            ProfileSectionKind::Historical => return None,
        };
        rows.get(index).copied()
    }

    /// The close button's node.
    pub fn close_node(&self) -> NodeId {
        self.close_button
    }

    /// `WaveContainer.wavesContainer`.
    pub fn waves_container_node(&self) -> NodeId {
        self.waves_container
    }

    /// `WaveContainer`'s four waves with their final Y positions, in lazer's order.
    pub fn wave_nodes(&self) -> &[(NodeId, f32)] {
        &self.waves
    }

    /// The pp graph's current path vertices (lazers `LineGraph` positions at the graph's current size).
    pub fn pp_graph_vertices(&self, _tree: &Tree) -> Vec<Vec2> {
        self.rank_graph.vertices()
    }

    /// The play-history graph's current path vertices.
    pub fn history_graph_vertices(&self, _tree: &Tree) -> Vec<Vec2> {
        self.history_graph.vertices()
    }

    /// The pp graph's area node (`LineGraph`: the hover and tooltip target).
    pub fn pp_graph_area(&self) -> NodeId {
        self.rank_graph.area
    }

    /// The play-history graph's area node.
    pub fn history_graph_area(&self) -> NodeId {
        self.history_graph.area
    }

    /// The pp graph's hover bar node.
    pub fn pp_graph_bar_node(&self) -> NodeId {
        self.rank_graph.bar
    }

    /// The play-history graph's hover bar node.
    pub fn history_graph_bar_node(&self) -> NodeId {
        self.history_graph.bar
    }

    /// The pp graph's hover ball node.
    pub fn pp_graph_ball_node(&self) -> NodeId {
        self.rank_graph.ball
    }

    /// The point the mouse hovers on the pp graph, if any (`UserGraph.hoveredIndex`).
    pub fn pp_graph_hovered_index(&self) -> Option<usize> {
        self.rank_graph.hover.hovered_index()
    }

    /// The point the mouse hovers on the play-history graph, if any.
    pub fn history_graph_hovered_index(&self) -> Option<usize> {
        self.history_graph.hover.hovered_index()
    }

    /// The tooltip content for the pp graph's hovered point, if any (`UserGraph.TooltipContent`).
    pub fn pp_graph_tooltip_content(&self) -> Option<UserGraphTooltipContent> {
        self.rank_graph.hover.tooltip_content()
    }

    /// The tooltip content for the play-history graph's hovered point, if any.
    pub fn history_graph_tooltip_content(&self) -> Option<UserGraphTooltipContent> {
        self.history_graph.hover.tooltip_content()
    }

    pub fn take_events(&mut self) -> Vec<ProfileEvent> {
        std::mem::take(&mut *self.shared.events.borrow_mut())
    }

    /// Is `screen` over the shown overlay?
    pub fn contains(&self, tree: &Tree, screen: Vec2) -> bool {
        self.shared.shown.get() && tree.receive_positional_input_at(self.root, screen)
    }

    /// One frame: pending "show more" pagings and tab scrolls, the expandable header / sticky tabs geometry
    /// (`SectionsContainer`), the graphs' layouts at their current sizes, and the rank pills' fixups.
    pub fn update(&mut self, tree: &mut Tree, input: &mut InputManager, now_ms: f64) {
        self.now = now_ms;
        self.fixups.pre_update(tree, now_ms);
        self.update_header_loads(tree);
        // "show more": lazers next page (rows are built here because building a row registers its input handler)
        let pending: Vec<ProfileSectionKind> = std::mem::take(&mut *self.shared.show_more.borrow_mut());
        for section in pending {
            self.page_in(tree, input, section);
        }
        // the tab click: scroll the section to under the stuck tab bar
        if let Some(tab) = self.shared.pending_tab.take() {
            let y = self.section_scroll_target(tree, tab);
            self.scroll.scroll_to(tree, y, true);
        }
        // SectionsContainer: the expandable header slides off, the fixed tabs stick to the top
        let offset = self.scroll.current;
        let header_h = tree.draw_size(self.header).y as f64;
        if header_h > 0.0 {
            tree.set_y(self.header, -offset as f32);
            tree.set_y(self.tabs, (header_h - offset).max(0.0) as f32);
            let spacer_h = header_h + TAB_HEIGHT as f64;
            if (tree.draw_size(self.spacer).y as f64 - spacer_h).abs() > 0.5 {
                tree.set_height(self.spacer, spacer_h as f32);
            }
        }
        // the active tab follows the scroll (SectionsContainer's selected section)
        let active = self.active_section(tree);
        if active != self.shared.active_tab.get() {
            self.shared.active_tab.set(active);
            self.redraw_tabs(tree);
        }
        self.rank_graph.layout(tree);
        self.history_graph.layout(tree);
        // `Wave.Update`: `Height = Parent.Parent.DrawSize.Y * 1.5` (the height cannot be relative: the waves
        // container's height itself shrinks as the content moves up)
        let root_h = tree.draw_size(self.root).y;
        if root_h > 0.0 {
            for &(wave, _) in &self.waves {
                tree.set_height(wave, root_h * 1.5);
            }
        }
        self.fixups.update(tree);
    }

    pub fn update_after_children(&mut self, tree: &mut Tree, elapsed: f64) {
        self.scroll.update_after_children(tree, elapsed);
        // after the scroll has moved the page, so the lines never trail it by a frame
        self.rank_graph.layout(tree);
        self.history_graph.layout(tree);
        // `WaveContainer.UpdateAfterChildren`: the waves container only covers what the sliding content leaves exposed
        let dh = tree.draw_size(self.root).y;
        if dh > 0.0 {
            let exposed = dh - (tree.draw_size(self.content).y - tree.node(self.content).position.y * dh);
            tree.set_height(self.waves_container, exposed.max(0.0));
        }
    }

    // ---- internals ----

    fn page_in(&mut self, tree: &mut Tree, input: &mut InputManager, section: ProfileSectionKind) {
        match section {
            ProfileSectionKind::Ranks => {
                let total = self.data.as_ref().map(|d| d.best.len()).unwrap_or(0);
                self.best_visible = (self.best_visible + ITEMS_PER_PAGE).min(total);
            }
            ProfileSectionKind::Recent => {
                let total = self.data.as_ref().map(|d| d.recent.len()).unwrap_or(0);
                self.recent_visible = (self.recent_visible + ITEMS_PER_PAGE).min(total);
            }
            ProfileSectionKind::Historical => return,
        }
        self.rebuild_rows(tree, input, section);
    }

    fn rebuild_rows(&mut self, tree: &mut Tree, input: &mut InputManager, section: ProfileSectionKind) {
        let (flow, rows, visible, weighted) = match section {
            ProfileSectionKind::Ranks => (self.best_flow, &mut self.best_rows, self.best_visible, true),
            ProfileSectionKind::Recent => (self.recent_flow, &mut self.recent_rows, self.recent_visible, false),
            ProfileSectionKind::Historical => return,
        };
        for n in rows.drain(..) {
            self.fixups.forget_subtree(tree, n);
            tree.remove(n);
        }
        let Some(data) = &self.data else { return };
        let list: &[ProfileScoreRow] = if weighted { &data.best } else { &data.recent };
        let mut built = Vec::new();
        for (index, row) in list.iter().take(visible).enumerate() {
            let node = build_row(tree, input, flow, row, index, weighted, &self.p, &self.textures, &self.fixups, &self.shared);
            // lazer: ReverseChildIDFillFlowContainer lays children out in add order and lists them the other way round
            tree.change_child_depth(node, index as f32);
            built.push(node);
        }
        *rows = built;
        // the "show more" button shows while another page exists (lazers limit+1 probe)
        let (button, text_container) = if weighted { (self.best_more, self.best_more_text) } else { (self.recent_more, self.recent_more_text) };
        tree.set_alpha(button, if list.len() > visible { 1.0 } else { 0.0 });
        // `LoadingButton.OnLoadFinished`: the text (and its chevrons) fade back in over 200ms
        tree.apply_op(text_container, Op::FadeIn { duration: SHOW_MORE_FADE_MS, easing: Easing::OutQuint });
    }

    fn section_scroll_target(&self, tree: &Tree, tab: usize) -> f64 {
        if tab == 0 {
            return 0.0;
        }
        let Some(sec) = self.pages.get(tab) else { return 0.0 };
        let spacer_h = tree.draw_size(self.spacer).y as f64;
        let sec_y = tree.node(*sec).position.y as f64;
        (spacer_h + sec_y - TAB_HEIGHT as f64).max(0.0)
    }

    fn active_section(&self, tree: &Tree) -> usize {
        let spacer_h = tree.draw_size(self.spacer).y as f64;
        let offset = self.scroll.current;
        let mut active = 0;
        for (i, sec) in self.pages.iter().enumerate() {
            let top = spacer_h + tree.node(*sec).position.y as f64 - offset;
            if top <= TAB_HEIGHT as f64 + 1.0 {
                active = i;
            }
        }
        active
    }

    fn redraw_tabs(&self, tree: &mut Tree) {
        redraw_tabs(tree, &self.tab_texts, self.shared.active_tab.get(), self.p.content1(), self.p.light2());
    }

    fn build_history_ticks(&mut self, tree: &mut Tree, plays: &[(i32, u32, u32)]) {
        // ChartProfileSubsection: hide the chart with at most one filled month
        let filled = fill_zero_months(plays);
        self.history_graph.set_values(
            tree,
            filled.iter().map(|&(_, _, c)| c as f32).collect(),
            filled.iter().map(|&(y, m, c)| history_tooltip_content(y, m, c)).collect(),
        );
        let show_chart = filled.len() > 1;
        tree.set_alpha(self.chart_root, if show_chart { 1.0 } else { 0.0 });
        tree.set_height(self.chart_root, if show_chart { CHART_HEIGHT } else { 0.0 });
        if !show_chart {
            return;
        }
        let (row_ticks, column_ticks, row_lines, column_lines) = (self.tick_row_labels, self.tick_column_labels, self.tick_row_lines, self.tick_column_lines);
        let counts: Vec<i64> = filled.iter().map(|&(_, _, c)| c as i64).collect();
        let min = *counts.iter().min().unwrap_or(&0);
        let max = *counts.iter().max().unwrap_or(&0);
        let interval = tick_interval(max - min, 6);
        if interval > 0 {
            let mut tick = 0;
            while tick <= max {
                if tick >= min {
                    let frac = row_tick_fraction(tick, min, max);
                    let y = -frac;
                    let label = osu_text(tree, row_ticks, &thousands(tick), font(12.0, FontWeight::Regular, false));
                    tree.set_type_name(label, "TickText");
                    tree.set_anchor(label, Anchor::BOTTOM_RIGHT);
                    tree.set_origin(label, Anchor::CENTRE_RIGHT);
                    tree.set_relative_position_axes(label, Axes::Y);
                    tree.set_y(label, y);
                    tree.set_margin(label, pad(0.0, 3.0, 0.0, 0.0));
                    tree.set_colour(label, col(self.p.foreground1()));
                    self.row_ticks.push(label);
                    let line = tree.add(row_lines, Kind::Box);
                    tree.set_type_name(line, "TickLine");
                    tree.set_edge_smoothness(line, v2(1.0, 1.0));
                    tree.set_anchor(line, Anchor::BOTTOM_RIGHT);
                    tree.set_origin(line, Anchor::CENTRE_RIGHT);
                    tree.set_relative_size_axes(line, Axes::X);
                    tree.set_width(line, 1.0);
                    tree.set_relative_position_axes(line, Axes::Y);
                    tree.set_y(line, y);
                    tree.set_height(line, 0.1);
                    tree.set_colour(line, col(self.p.background6()));
                    self.row_ticks.push(line);
                }
                tick += interval;
            }
        }
        let total = filled.len();
        let per = months_per_tick(total);
        let mut i = 0;
        while i < total {
            let x = i as f32 / (total - 1) as f32;
            let (y, m, _) = filled[i];
            let label = osu_text(tree, column_ticks, &month_label(y, m), font(12.0, FontWeight::SemiBold, false));
            tree.set_type_name(label, "TickText");
            tree.set_origin(label, Anchor::CENTRE_LEFT);
            tree.set_relative_position_axes(label, Axes::X);
            tree.set_x(label, x);
            tree.set_rotation(label, 45.0);
            tree.set_colour(label, col(self.p.foreground1()));
            self.column_ticks.push(label);
            let line = tree.add(column_lines, Kind::Box);
            tree.set_type_name(line, "TickLine");
            tree.set_edge_smoothness(line, v2(1.0, 1.0));
            tree.set_origin(line, Anchor::TOP_CENTRE);
            tree.set_relative_size_axes(line, Axes::Y);
            tree.set_height(line, 1.0);
            tree.set_relative_position_axes(line, Axes::X);
            tree.set_x(line, x);
            tree.set_width(line, 0.1);
            tree.set_colour(line, col(self.p.background6()));
            self.column_ticks.push(line);
            i += per;
        }
    }

    fn clear_ticks(&mut self, tree: &mut Tree) {
        for n in self.row_ticks.drain(..) {
            tree.remove(n);
        }
        for n in self.column_ticks.drain(..) {
            tree.remove(n);
        }
    }
}

fn set_propagate(tree: &mut Tree, root: NodeId, value: bool) {
    let mut input = tree.node(root).input;
    input.propagate_input = value;
    tree.set_input(root, input);
}

/// `FullscreenOverlay.PopOut` + `WaveOverlayContainer.PopOut` + `WaveContainer.PopOut`.
fn apply_hide(tree: &mut Tree, root: NodeId, content: NodeId, waves: &[(NodeId, f32)], shared: &Shared) {
    if !shared.shown.get() {
        return;
    }
    shared.shown.set(false);
    set_propagate(tree, root, false);
    tree.apply_op(root, Op::FadeOut { duration: crate::fast_mode::duration(DISAPPEAR_MS), easing: Easing::InQuint });
    tree.apply_op(root, Op::FadeEdgeEffectTo { alpha: 0.0, duration: crate::fast_mode::duration(DISAPPEAR_MS), easing: Easing::In });
    tree.apply_op(content, Op::MoveToY { y: 2.0, duration: crate::fast_mode::duration(DISAPPEAR_MS), easing: Easing::In });
    // `Wave.PopOut`: each wave sweeps down to the WaveContainer's height (`DISAPPEAR_DURATION`, `InSine`)
    let root_h = tree.draw_size(root).y;
    for &(wave, _) in waves {
        tree.apply_op(wave, Op::MoveToY { y: root_h, duration: crate::fast_mode::duration(DISAPPEAR_MS), easing: Easing::InSine });
    }
}

/// `ProfileSectionTabItem.updateState` (without the hover colour, which the handlers apply).
fn redraw_tabs(tree: &mut Tree, texts: &[NodeId], active: usize, content1: Color4, light2: Color4) {
    for (i, t) in texts.iter().enumerate() {
        let is_active = i == active;
        tree.set_font(*t, font(14.0, if is_active { FontWeight::SemiBold } else { FontWeight::Regular }, false));
        tree.apply_op(*t, Op::FadeColour { colour: col(if is_active { content1 } else { light2 }), duration: 300.0, easing: Easing::OutQuint });
    }
}

/// A vertical flow that sizes to its content (`AutoSizeAxes = Both`).
fn vflow_auto(tree: &mut Tree, parent: NodeId) -> NodeId {
    let f = tree.add(parent, Kind::FillFlow);
    tree.set_direction(f, FillDirection::Vertical);
    tree.set_auto_size_axes(f, Axes::BOTH);
    f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pp_and_weight_formats_match_lazers_format_strings() {
        assert_eq!(format_pp_number(1234.4), "1,234");
        assert_eq!(format_pp_number(1234.6), "1,235");
        assert_eq!(format_pp_number(0.0), "0");
        assert_eq!(weighted_pp_text(1000.0, 0.95), "950pp");
        assert_eq!(weighted_pp_text(1000.0, best_weight(1)), "950pp");
        assert_eq!(weight_percent_text(0.95), "95%");
        assert_eq!(weight_percent_text(best_weight(1)), "95%");
        assert_eq!(weight_percent_text(best_weight(2)), "90%");
        assert_eq!(weight_percent_text(best_weight(3)), "86%");
        assert_eq!(weight_percent_text(1.0), "100%");
    }

    #[test]
    fn line_graph_vertices_match_line_graph_apply_path() {
        // values 10, 20, 30 over 102x52 (radius 1): x = i/2 * 100, y = (max-v)/(max-min) * 50
        let verts = line_graph_vertices(&[10.0, 20.0, 30.0], 102.0, 52.0);
        assert_eq!(verts, vec![v2(0.0, 50.0), v2(50.0, 25.0), v2(100.0, 0.0)]);
        // flat positive sits at the top, flat zero at the bottom (GetYPosition's special case)
        assert_eq!(line_graph_vertices(&[5.0, 5.0], 102.0, 52.0), vec![v2(0.0, 0.0), v2(100.0, 0.0)]);
        assert_eq!(line_graph_vertices(&[0.0, 0.0], 102.0, 52.0), vec![v2(0.0, 50.0), v2(100.0, 50.0)]);
        assert!(line_graph_vertices(&[7.0], 102.0, 52.0).is_empty(), "one point draws nothing");
        assert_eq!(graph_index_at(0.0, 100.0, 3), 0);
        assert_eq!(graph_index_at(49.0, 100.0, 3), 1);
        assert_eq!(graph_index_at(100.0, 100.0, 3), 2);
        assert_eq!(graph_index_at(999.0, 100.0, 3), 2);
        // `Math.Round` ties to even: 0.5 -> 0, 1.5 -> 2
        assert_eq!(graph_index_at(25.0, 100.0, 3), 0);
        assert_eq!(graph_index_at(75.0, 100.0, 3), 2);
        // `calculateBallPosition`: fractions of the graph size
        assert_eq!(calculate_ball_position(0, &[10.0, 20.0, 30.0]), v2(0.0, 1.0));
        assert_eq!(calculate_ball_position(1, &[10.0, 20.0, 30.0]), v2(0.5, 0.5));
        assert_eq!(calculate_ball_position(2, &[10.0, 20.0, 30.0]), v2(1.0, 0.0));
    }

    #[test]
    fn graph_tooltip_contents_match_the_format_strings() {
        // pp: "pp" beside `#,##0`, the month (`MMMM yyyy`) of the point's end time (2023-11-14T22:13:20Z)
        assert_eq!(
            pp_tooltip_content(12345.6, 1_700_000_000_000),
            UserGraphTooltipContent { name: "pp".into(), count: "12,346".into(), time: "November 2023".into() }
        );
        // history: the counter name beside `N0`, the month below
        assert_eq!(
            history_tooltip_content(2026, 3, 30),
            UserGraphTooltipContent { name: "plays".into(), count: "30".into(), time: "March 2026".into() }
        );
        assert_eq!(history_tooltip_content(2026, 1, 1234).count, "1,234");
    }

    #[test]
    fn chart_ticks_and_zero_fill_match_profile_line_chart() {
        // getTickInterval: range 90 over 6 ticks -> exact 18 -> base 10, multiplier 1.8 -> 2 -> 20
        assert_eq!(tick_interval(90, 6), 20);
        // range 4 -> exact 0.8 -> digits -1, base 0.1, multiplier 8 -> 10 -> 1
        assert_eq!(tick_interval(4, 6), 1);
        assert_eq!(months_per_tick(20), 1);
        assert_eq!(months_per_tick(21), 2);
        assert_eq!(months_per_tick(45), 3);
        assert_eq!(months_per_tick(81), 12);
        assert_eq!(row_tick_fraction(0, 0, 10), 0.0);
        assert_eq!(row_tick_fraction(10, 0, 10), 1.0);
        assert_eq!(row_tick_fraction(0, 5, 5), 0.0);
        assert_eq!(row_tick_fraction(5, 5, 5), 1.0);
        let filled = fill_zero_months(&[(2026, 1, 3), (2026, 4, 2)]);
        assert_eq!(filled, vec![(2026, 1, 3), (2026, 2, 0), (2026, 3, 0), (2026, 4, 2)]);
        let filled = fill_zero_months(&[(2025, 12, 1), (2026, 2, 1)]);
        assert_eq!(filled, vec![(2025, 12, 1), (2026, 1, 0), (2026, 2, 1)]);
    }
}
