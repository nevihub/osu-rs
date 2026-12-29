//! The group definitions of `BeatmapCarouselFilterGrouping` (which group a difficulty falls in, and the group's order and title).
//!
//! lazer: osu.Game/Screens/Select/BeatmapCarouselFilterGrouping.cs BeatmapCarouselFilterGrouping.getGroups / define*
//! lazer: osu.Game/Screens/Select/BeatmapCarousel.cs GroupDefinition, StarDifficultyGroupDefinition, RankDisplayGroupDefinition, RankedStatusGroupDefinition
//! lazer: osu.Game/Localisation/BeatmapCarouselFilterGroupingStrings.cs (the English titles)
//!
//! Group modes: every mode the offline song select offers is defined here.
//! - `Collections`: the user's collections are not read (lazer's realm `BeatmapCollection`s), so the list is empty and every difficulty
//!   is "Not in collection" (what lazer shows for a user with no collections).
//! - `Favourites`: the favourite sets come from the API (`ILocalUserState.FavouriteBeatmapSets`), empty offline, so no difficulty is in a group.
//! - `MyMaps`: matches the creator's name against the local user's name (`Guest`); the creator's online id is not in `SetInfo`.
//! - `RankAchieved`: the top rank per difficulty comes from the caller (`Carousel::set_local_ranks`); none known means "Unplayed".
//! - `Variant`: osu!standard has one gameplay variant, so lazer falls back to `GroupMode.None`.

use super::criteria::GroupMode;
use super::data::{DifficultyInfo, OnlineStatus, SetInfo};
use std::cmp::Ordering;

/// `GroupedBeatmap.Group == null`
pub const NO_GROUP: u32 = u32::MAX;

pub use crate::results::data::ScoreRank;

impl ScoreRank {
    /// The code a saved score stores (`X`, `XH`, `S`, `SH`, `A`, `B`, `C`, `D`, `F`).
    pub fn from_code(code: &str) -> Option<ScoreRank> {
        Some(match code {
            "XH" => ScoreRank::XH,
            "X" => ScoreRank::X,
            "SH" => ScoreRank::SH,
            "S" => ScoreRank::S,
            "A" => ScoreRank::A,
            "B" => ScoreRank::B,
            "C" => ScoreRank::C,
            "D" => ScoreRank::D,
            "F" => ScoreRank::F,
            _ => return None,
        })
    }

    /// `GetLocalisableDescription` (`BeatmapsStrings.RankD` and so on)
    pub fn description(self) -> &'static str {
        match self {
            ScoreRank::F => "F",
            ScoreRank::D => "D",
            ScoreRank::C => "C",
            ScoreRank::B => "B",
            ScoreRank::A => "A",
            ScoreRank::S => "S",
            ScoreRank::SH => "S+",
            ScoreRank::X => "SS",
            ScoreRank::XH => "SS+",
        }
    }
}

/// Which `GroupDefinition` subclass: the group panel is picked from it (`GetDrawableForDisplay`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GroupKind {
    Plain,
    /// `StarDifficultyGroupDefinition`: `Difficulty.Stars` (the star count the group stands for)
    Stars(i32),
    /// `RankDisplayGroupDefinition`
    Rank(ScoreRank),
    /// `RankedStatusGroupDefinition`
    Status(OnlineStatus),
}

/// lazer: GroupDefinition (`Order`, `Title`; two definitions are equal when their lower-cased titles are)
#[derive(Clone, Debug)]
pub struct GroupDef {
    pub order: i32,
    pub title: String,
    pub kind: GroupKind,
}

impl GroupDef {
    fn new(order: i32, title: impl Into<String>) -> GroupDef {
        GroupDef { order, title: title.into(), kind: GroupKind::Plain }
    }

    /// `uncasedTitle`
    pub fn uncased(&self) -> String {
        self.title.to_lowercase()
    }
}

/// The inputs of the definitions that are not in the data.
#[derive(Clone, Copy, Debug)]
pub struct GroupContext<'a> {
    /// `DateTimeOffset.Now` (ms since 1970)
    pub now_ms: i64,
    /// `criteria.LocalUserUsername`
    pub local_user: &'a str,
}

/// `getGroupsBy` of one difficulty: the group it falls in (`None`: the difficulty is in no group and is dropped).
/// `stars` is its rating and `rank` is the difficulty's top local rank (`GetLocalUserTopRanks`).
pub fn define_group(mode: GroupMode, set: &SetInfo, diff: &DifficultyInfo, stars: f64, rank: Option<ScoreRank>, ctx: &GroupContext) -> Option<GroupDef> {
    Some(match mode {
        GroupMode::None | GroupMode::Variant => return None,
        GroupMode::Artist => alphabetically(&set.artist),
        GroupMode::Author => alphabetically(&set.creator),
        GroupMode::Title => alphabetically(&set.title),
        GroupMode::DateAdded => by_date(set.date_added(), ctx.now_ms),
        GroupMode::DateRanked => by_ranked_date(set.dates().ranked_ms),
        GroupMode::LastPlayed => match diff.last_played_ms {
            None => GroupDef::new(i32::MAX, "Never"),
            Some(d) => by_date(d, ctx.now_ms),
        },
        GroupMode::RankedStatus => by_status(set.status),
        // FormatUtils.RoundBPM: (int)Math.Round(bpm), half to even
        GroupMode::Bpm => by_bpm(diff.bpm.round_ties_even() as i32),
        GroupMode::Difficulty => by_stars(stars),
        GroupMode::Length => by_length(diff.length_ms),
        GroupMode::Source => {
            if set.song_source.is_empty() {
                GroupDef::new(1, "Unsourced")
            } else {
                GroupDef::new(0, set.song_source.clone())
            }
        }
        // no collections: every difficulty is in `notInCollection`
        GroupMode::Collections => GroupDef::new(i32::MAX, "Not in collection"),
        GroupMode::MyMaps => {
            if set.creator == ctx.local_user {
                GroupDef::new(0, "My maps")
            } else {
                return None;
            }
        }
        GroupMode::RankAchieved => match rank {
            Some(r) => GroupDef { order: -(r as i32), title: r.description().to_string(), kind: GroupKind::Rank(r) },
            None => GroupDef::new(i32::MAX, "Unplayed"),
        },
        // no favourite sets offline
        GroupMode::Favourites => return None,
    })
}

/// `OrderBy(g => g.Group.Order).ThenBy(g => g.Group.Title.ToString())`
///
/// The tie-break is .NET's `Comparer<string>.Default`, `CompareInfo.Compare` with `CompareOptions.None` on the thread's culture (the framework
/// sets it from the system's, `GameHost` locale), which is ICU's collation: see [`culture_compare`].
pub fn compare_defs(a: &GroupDef, b: &GroupDef) -> Ordering {
    a.order.cmp(&b.order).then_with(|| culture_compare(&a.title, &b.title))
}

/// `Comparer<string>.Default.Compare(a, b)`: the CLDR root collation at tertiary strength (ICU's, as .NET on Windows and Linux uses it; the
/// cultures without a tailoring of their own, such as en-US, compare with the root rules). PROVEN: `tests/it/grouping_collation.rs` compares
/// every pair of 397 strings (accents, symbols, digits, kana, CJK, full width, mixed case, real titles) with the oracle's `string-compare`
/// (two byte-identical runs, 157609 pairs, none differs). shortcut: a culture with its own tailoring (a Swedish or a Japanese system) sorts
/// differently in lazer; upgrade when the system culture is read.
pub fn culture_compare(a: &str, b: &str) -> Ordering {
    thread_local! {
        // `new_root` is the same root collation `try_new` with default preferences resolves to (the `und` metadata: not tailored, default
        // diacritics, no reordering), built from the root singletons only: the compiled provider's per-locale tailoring data (the bulk of
        // `icu_collator_data`) is never referenced, so the linker drops it.
        static COLLATOR: icu_collator::CollatorBorrowed<'static> = const {
            let mut options = icu_collator::options::CollatorOptions::default();
            options.strength = Some(icu_collator::options::Strength::Tertiary);
            icu_collator::CollatorBorrowed::new_root(options)
        };
    }
    COLLATOR.with(|c| c.compare(a, b))
}

fn alphabetically(name: &str) -> GroupDef {
    let first = name.chars().next().unwrap_or('\0');
    if first.is_ascii_digit() {
        GroupDef::new(i32::MIN, "0-9")
    } else if first.is_ascii_alphabetic() {
        let up = first.to_ascii_uppercase();
        GroupDef::new(up as i32 - 'A' as i32, up.to_string())
    } else {
        GroupDef::new(i32::MAX, "Other")
    }
}

fn plural(n: i32, one: &str, many: &str) -> String {
    if n == 1 { one.replace("{0}", &n.to_string()) } else { many.replace("{0}", &n.to_string()) }
}

// lazer: BeatmapCarouselFilterGrouping.cs getGroupsBy. A date leaves its
// current group exactly at the upper bound. The last two groups are older
// dates and maps that were never played.
const DATE_LIMITS: [i64; 8] = [1, 2, 7, 30, 60, 90, 120, 150];
pub(super) const DATE_GROUPS: usize = DATE_LIMITS.len() + 2;

pub(super) fn date_bucket(date_ms: Option<i64>, now_ms: i64) -> (usize, i64) {
    const DAY: i64 = 86_400_000;
    let Some(date) = date_ms else { return (DATE_GROUPS - 1, i64::MAX) };
    let days = now_ms.saturating_sub(date) as f64 / DAY as f64;
    let bucket = DATE_LIMITS.partition_point(|&limit| days >= limit as f64);
    let until = DATE_LIMITS.get(bucket).map_or(i64::MAX, |limit| date.saturating_add(limit * DAY));
    (bucket, until)
}

fn by_date(date_ms: i64, now_ms: i64) -> GroupDef {
    match date_bucket(Some(date_ms), now_ms).0 {
        0 => GroupDef::new(0, "Today"),
        1 => GroupDef::new(1, "Yesterday"),
        2 => GroupDef::new(2, "Last week"),
        3 => GroupDef::new(3, "Last month"),
        i if i < DATE_LIMITS.len() => {
            let limit = DATE_LIMITS[i] as i32;
            GroupDef::new(limit, plural(limit / 30 - 1, "{0} month ago", "{0} months ago"))
        }
        _ => GroupDef::new(151, plural(5, "Over {0} month ago", "Over {0} months ago")),
    }
}

/// The proleptic Gregorian year of a day count since 1970-01-01 (Howard Hinnant's `civil_from_days`).
fn year_of_ms(ms: i64) -> i32 {
    let z = ms.div_euclid(86_400_000) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }) as i32
}

fn by_ranked_date(date_ms: Option<i64>) -> GroupDef {
    match date_ms {
        None => GroupDef::new(0, "Unranked"),
        Some(d) => {
            let year = year_of_ms(d);
            GroupDef::new(-year, year.to_string())
        }
    }
}

fn by_status(status: OnlineStatus) -> GroupDef {
    let (order, title) = match status {
        OnlineStatus::Ranked | OnlineStatus::Approved => (0, "Ranked"),
        OnlineStatus::Qualified => (1, "Qualified"),
        OnlineStatus::Wip => (2, "WIP"),
        OnlineStatus::Pending => (3, "Pending"),
        OnlineStatus::Graveyard => (4, "Graveyard"),
        OnlineStatus::LocallyModified => (5, "Local"),
        OnlineStatus::None => (6, "Unknown"),
        OnlineStatus::Loved => (7, "Loved"),
    };
    let status = if matches!(status, OnlineStatus::Approved) { OnlineStatus::Ranked } else { status };
    GroupDef { order, title: title.to_string(), kind: GroupKind::Status(status) }
}

fn by_bpm(bpm: i32) -> GroupDef {
    if bpm < 60 {
        return GroupDef::new(60, "Under 60 BPM");
    }
    let mut i = 70;
    while i <= 300 {
        if bpm < i {
            return GroupDef::new(i, format!("{} - {} BPM", i - 10, i));
        }
        i += 10;
    }
    GroupDef::new(301, "Over 300 BPM")
}

fn by_stars(stars: f64) -> GroupDef {
    // truncation is intentional - compare `FormatUtils.FormatStarRating()`
    let star_int = stars as i32;
    if star_int == 0 {
        return GroupDef { order: 0, title: "Below 1 star".to_string(), kind: GroupKind::Stars(0) };
    }
    if star_int < 15 {
        return GroupDef { order: star_int, title: plural(star_int, "{0} star", "{0} stars"), kind: GroupKind::Stars(star_int) };
    }
    GroupDef { order: 15, title: "Over 15 stars".to_string(), kind: GroupKind::Stars(15) }
}

fn by_length(length_ms: f64) -> GroupDef {
    for i in 1..6 {
        if length_ms <= i as f64 * 60_000.0 {
            return GroupDef::new(i, plural(i, "{0} minute or less", "{0} minutes or less"));
        }
    }
    if length_ms <= 10.0 * 60_000.0 {
        return GroupDef::new(10, "10 minutes or less");
    }
    GroupDef::new(11, "Over 10 minutes")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn year_of_known_dates() {
        assert_eq!(year_of_ms(0), 1970);
        assert_eq!(year_of_ms(1_700_000_000_000), 2023);
        assert_eq!(year_of_ms(-1), 1969);
        // 2000-02-29 and 2000-03-01
        assert_eq!(year_of_ms(951_782_400_000), 2000);
        assert_eq!(year_of_ms(951_868_800_000), 2000);
    }

    #[test]
    fn titles_and_orders() {
        assert_eq!(alphabetically("7 Seconds").title, "0-9");
        assert_eq!(alphabetically("dohna").title, "D");
        assert_eq!(alphabetically("dohna").order, 3);
        assert_eq!(alphabetically("ありがとう").title, "Other");
        assert_eq!(by_bpm(59).title, "Under 60 BPM");
        assert_eq!(by_bpm(60).title, "60 - 70 BPM");
        assert_eq!(by_bpm(301).title, "Over 300 BPM");
        assert_eq!(by_stars(0.4).title, "Below 1 star");
        assert_eq!(by_stars(1.9).title, "1 star");
        assert_eq!(by_stars(6.0).title, "6 stars");
        assert_eq!(by_stars(20.0).title, "Over 15 stars");
        assert_eq!(by_length(60_000.0).title, "1 minute or less");
        assert_eq!(by_length(61_000.0).title, "2 minutes or less");
        assert_eq!(by_length(500_000.0).title, "10 minutes or less");
        let now = 1_000 * 86_400_000;
        assert_eq!(by_date(now - 3 * 86_400_000, now).title, "Last week");
        assert_eq!(by_date(now - 45 * 86_400_000, now).title, "1 month ago");
        assert_eq!(by_date(now - 400 * 86_400_000, now).title, "Over 5 months ago");
    }

    #[test]
    fn next_date_boundary_is_the_first_title_change_after_now() {
        const DAY: i64 = 86_400_000;
        let at = |date: i64, t: i64| {
            let d = by_date(date, t);
            (d.order, d.title)
        };
        // Dates and offsets spread over every bucket, both sides of every threshold, and ahead of the date.
        for date in [0, 1_700_000_000_000, -3 * DAY, 951_782_400_000] {
            for step in -16..=1600i64 {
                let now = date + step * (DAY / 4);
                let here = at(date, now);
                let (_, boundary) = date_bucket(Some(date), now);
                if boundary == i64::MAX {
                    assert_eq!(at(date, now + 400 * DAY), here, "the last bucket never changes: date {date}, now {now}");
                } else {
                    assert!(boundary > now, "date {date}, now {now}, boundary {boundary}");
                    assert_eq!(at(date, boundary - 1), here, "same bucket just before the boundary: date {date}, now {now}");
                    assert_ne!(at(date, boundary), here, "the bucket changes at the boundary: date {date}, now {now}");
                }
            }
        }
    }

    #[test]
    fn compare_defs_uses_culture_tie_break_for_accents_symbols_and_japanese() {
        let mut defs: Vec<GroupDef> = ["東方Project", "café", "Cafe", "cafe", "アイドルマスター", "あいどる", "11eyes", "-Original-", "★", "Zebra", "école", "apple"].iter().map(|t| GroupDef::new(0, *t)).collect();
        defs.sort_by(compare_defs);
        let sorted: Vec<&str> = defs.iter().map(|d| d.title.as_str()).collect();
        // (the oracle's matrix holds the exhaustive check: `tests/it/grouping_collation.rs`)
        assert_eq!(sorted, ["-Original-", "★", "11eyes", "apple", "cafe", "Cafe", "café", "école", "Zebra", "あいどる", "アイドルマスター", "東方Project"]);
        // NFD combining accent sorts with NFC accented letter, after unaccented
        assert_eq!(culture_compare("cafe", "cafe\u{0301}"), Ordering::Less);
        assert_eq!(culture_compare("cafe\u{0301}", "cafz"), Ordering::Less);
        assert_eq!(culture_compare("café", "cafe\u{0301}"), Ordering::Equal);
    }
}
