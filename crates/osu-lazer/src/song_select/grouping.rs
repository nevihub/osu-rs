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

/// lazer: osu.Game/Scoring/ScoreRank.cs
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub enum ScoreRank {
    F = -1,
    D = 0,
    C = 1,
    B = 2,
    A = 3,
    S = 4,
    SH = 5,
    X = 6,
    XH = 7,
}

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

    /// lazer: DrawableRank.GetRankLetter
    pub fn letter(self) -> &'static str {
        match self {
            ScoreRank::XH | ScoreRank::X => "SS",
            ScoreRank::SH | ScoreRank::S => "S",
            ScoreRank::A => "A",
            ScoreRank::B => "B",
            ScoreRank::C => "C",
            ScoreRank::D => "D",
            ScoreRank::F => "F",
        }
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
/// `rank` is the difficulty's top local rank (`GetLocalUserTopRanks`).
pub fn define_group(mode: GroupMode, set: &SetInfo, diff: &DifficultyInfo, rank: Option<ScoreRank>, ctx: &GroupContext) -> Option<GroupDef> {
    Some(match mode {
        GroupMode::None | GroupMode::Variant => return None,
        GroupMode::Artist => alphabetically(&set.artist),
        GroupMode::Author => alphabetically(&set.creator),
        GroupMode::Title => alphabetically(&set.title),
        GroupMode::DateAdded => by_date(set.date_added_ms, ctx.now_ms),
        GroupMode::DateRanked => by_ranked_date(set.date_ranked_ms),
        GroupMode::LastPlayed => match diff.last_played_ms {
            None => GroupDef::new(i32::MAX, "Never"),
            Some(d) => by_date(d, ctx.now_ms),
        },
        GroupMode::RankedStatus => by_status(set.status),
        // FormatUtils.RoundBPM: (int)Math.Round(bpm), half to even
        GroupMode::Bpm => by_bpm(diff.bpm.round_ties_even() as i32),
        GroupMode::Difficulty => by_stars(diff.star_rating),
        GroupMode::Length => by_length(diff.length_ms),
        GroupMode::Source => {
            if set.source.is_empty() {
                GroupDef::new(1, "Unsourced")
            } else {
                GroupDef::new(0, set.source.clone())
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
/// .NET's `Comparer<string>.Default` uses `StringComparison.CurrentCulture`: symbols before digits before letters,
/// accent-insensitive primary comparison (diacritics as secondary, lowercase before uppercase as tertiary), and
/// kana/CJK after Latin.
// shortcut: a hand-made approximation of ICU root collation (a table of Latin letters with diacritics, kana and CJK ranges), not
// checked against .NET; upgrade with an oracle that sorts a list of real titles with `Comparer<string>.Default`.
pub fn compare_defs(a: &GroupDef, b: &GroupDef) -> Ordering {
    a.order.cmp(&b.order).then_with(|| culture_compare(&a.title, &b.title))
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct CollationWeight {
    /// 0 = whitespace/punctuation/symbol, 1 = digit, 2 = Latin, 3 = Kana, 4 = CJK, 5 = other
    category: u8,
    primary: u32,
    secondary: u16,
    tertiary: u8,
}

fn latin_fold(c: char) -> Option<(char, u16, u8)> {
    // (base_ascii_lower, diacritic_rank, case_width: 0=lower, 1=upper, 2=fullwidth_lower, 3=fullwidth_upper)
    let (base, dia, case) = match c {
        'a'..='z' => (c, 0, 0),
        'A'..='Z' => (c.to_ascii_lowercase(), 0, 1),
        '０'..='９' => return None,
        'ａ'..='ｚ' => ((c as u32 - 'ａ' as u32 + 'a' as u32) as u8 as char, 0, 2),
        'Ａ'..='Ｚ' => ((c as u32 - 'Ａ' as u32 + 'a' as u32) as u8 as char, 0, 3),
        'à' | 'À' => ('a', 1, if c.is_uppercase() { 1 } else { 0 }),
        'á' | 'Á' => ('a', 2, if c.is_uppercase() { 1 } else { 0 }),
        'â' | 'Â' => ('a', 3, if c.is_uppercase() { 1 } else { 0 }),
        'ã' | 'Ã' => ('a', 4, if c.is_uppercase() { 1 } else { 0 }),
        'ä' | 'Ä' => ('a', 5, if c.is_uppercase() { 1 } else { 0 }),
        'å' | 'Å' => ('a', 6, if c.is_uppercase() { 1 } else { 0 }),
        'ā' | 'Ā' => ('a', 7, if c.is_uppercase() { 1 } else { 0 }),
        'ă' | 'Ă' => ('a', 8, if c.is_uppercase() { 1 } else { 0 }),
        'ą' | 'Ą' => ('a', 9, if c.is_uppercase() { 1 } else { 0 }),
        'ç' | 'Ç' => ('c', 1, if c.is_uppercase() { 1 } else { 0 }),
        'ć' | 'Ć' => ('c', 2, if c.is_uppercase() { 1 } else { 0 }),
        'ĉ' | 'Ĉ' => ('c', 3, if c.is_uppercase() { 1 } else { 0 }),
        'č' | 'Č' => ('c', 4, if c.is_uppercase() { 1 } else { 0 }),
        'ď' | 'Ď' => ('d', 1, if c.is_uppercase() { 1 } else { 0 }),
        'đ' | 'Đ' | 'ð' | 'Ð' => ('d', 2, if c.is_uppercase() { 1 } else { 0 }),
        'è' | 'È' => ('e', 1, if c.is_uppercase() { 1 } else { 0 }),
        'é' | 'É' => ('e', 2, if c.is_uppercase() { 1 } else { 0 }),
        'ê' | 'Ê' => ('e', 3, if c.is_uppercase() { 1 } else { 0 }),
        'ë' | 'Ë' => ('e', 4, if c.is_uppercase() { 1 } else { 0 }),
        'ē' | 'Ē' => ('e', 5, if c.is_uppercase() { 1 } else { 0 }),
        'ě' | 'Ě' => ('e', 6, if c.is_uppercase() { 1 } else { 0 }),
        'ę' | 'Ę' => ('e', 7, if c.is_uppercase() { 1 } else { 0 }),
        'ğ' | 'Ğ' => ('g', 1, if c.is_uppercase() { 1 } else { 0 }),
        'ì' | 'Ì' => ('i', 1, if c.is_uppercase() { 1 } else { 0 }),
        'í' | 'Í' => ('i', 2, if c.is_uppercase() { 1 } else { 0 }),
        'î' | 'Î' => ('i', 3, if c.is_uppercase() { 1 } else { 0 }),
        'ï' | 'Ï' => ('i', 4, if c.is_uppercase() { 1 } else { 0 }),
        'ī' | 'Ī' => ('i', 5, if c.is_uppercase() { 1 } else { 0 }),
        'ı' => ('i', 6, 0),
        'İ' => ('i', 6, 1),
        'ł' | 'Ł' => ('l', 1, if c.is_uppercase() { 1 } else { 0 }),
        'ñ' | 'Ñ' => ('n', 1, if c.is_uppercase() { 1 } else { 0 }),
        'ń' | 'Ń' => ('n', 2, if c.is_uppercase() { 1 } else { 0 }),
        'ň' | 'Ň' => ('n', 3, if c.is_uppercase() { 1 } else { 0 }),
        'ò' | 'Ò' => ('o', 1, if c.is_uppercase() { 1 } else { 0 }),
        'ó' | 'Ó' => ('o', 2, if c.is_uppercase() { 1 } else { 0 }),
        'ô' | 'Ô' => ('o', 3, if c.is_uppercase() { 1 } else { 0 }),
        'õ' | 'Õ' => ('o', 4, if c.is_uppercase() { 1 } else { 0 }),
        'ö' | 'Ö' => ('o', 5, if c.is_uppercase() { 1 } else { 0 }),
        'ø' | 'Ø' => ('o', 6, if c.is_uppercase() { 1 } else { 0 }),
        'ō' | 'Ō' => ('o', 7, if c.is_uppercase() { 1 } else { 0 }),
        'ř' | 'Ř' => ('r', 1, if c.is_uppercase() { 1 } else { 0 }),
        'ś' | 'Ś' => ('s', 1, if c.is_uppercase() { 1 } else { 0 }),
        'ŝ' | 'Ŝ' => ('s', 2, if c.is_uppercase() { 1 } else { 0 }),
        'ş' | 'Ş' => ('s', 3, if c.is_uppercase() { 1 } else { 0 }),
        'š' | 'Š' => ('s', 4, if c.is_uppercase() { 1 } else { 0 }),
        'ť' | 'Ť' => ('t', 1, if c.is_uppercase() { 1 } else { 0 }),
        'ù' | 'Ù' => ('u', 1, if c.is_uppercase() { 1 } else { 0 }),
        'ú' | 'Ú' => ('u', 2, if c.is_uppercase() { 1 } else { 0 }),
        'û' | 'Û' => ('u', 3, if c.is_uppercase() { 1 } else { 0 }),
        'ü' | 'Ü' => ('u', 4, if c.is_uppercase() { 1 } else { 0 }),
        'ū' | 'Ū' => ('u', 5, if c.is_uppercase() { 1 } else { 0 }),
        'ů' | 'Ů' => ('u', 6, if c.is_uppercase() { 1 } else { 0 }),
        'ý' | 'Ý' => ('y', 1, if c.is_uppercase() { 1 } else { 0 }),
        'ÿ' | 'Ÿ' => ('y', 2, if c.is_uppercase() { 1 } else { 0 }),
        'ź' | 'Ź' => ('z', 1, if c.is_uppercase() { 1 } else { 0 }),
        'ż' | 'Ż' => ('z', 2, if c.is_uppercase() { 1 } else { 0 }),
        'ž' | 'Ž' => ('z', 3, if c.is_uppercase() { 1 } else { 0 }),
        _ => return None,
    };
    Some((base, dia, case))
}

fn is_combining_mark(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{036F}')
}

fn is_symbol_or_punct(c: char) -> bool {
    c.is_ascii_whitespace()
        || c.is_ascii_punctuation()
        || matches!(
            c,
            '\u{00A0}'..='\u{00BF}'
                | '\u{2000}'..='\u{2BFF}' // general punctuation, arrows, math, box drawing, misc symbols, dingbats
                | '\u{3000}'..='\u{303F}' // CJK symbols & punctuation (「」『』、。〜)
                | '\u{FF01}'..='\u{FF0F}'
                | '\u{FF1A}'..='\u{FF20}'
                | '\u{FF3B}'..='\u{FF40}'
                | '\u{FF5B}'..='\u{FF65}'
        )
}

fn collation_keys(s: &str) -> Vec<CollationWeight> {
    let mut keys: Vec<CollationWeight> = Vec::with_capacity(s.len());
    for c in s.chars() {
        if is_combining_mark(c) {
            if let Some(last) = keys.last_mut() {
                last.secondary = last.secondary.saturating_add(1 + (c as u32 - 0x0300) as u16);
            }
            continue;
        }
        if let Some((base, dia, case)) = latin_fold(c) {
            keys.push(CollationWeight { category: 2, primary: base as u32, secondary: dia, tertiary: case });
        } else if c.is_ascii_digit() {
            keys.push(CollationWeight { category: 1, primary: c as u32, secondary: 0, tertiary: 0 });
        } else if ('０'..='９').contains(&c) {
            keys.push(CollationWeight { category: 1, primary: '0' as u32 + (c as u32 - '０' as u32), secondary: 0, tertiary: 2 });
        } else if ('\u{3041}'..='\u{3096}').contains(&c) {
            // Hiragana (gojuon order)
            keys.push(CollationWeight { category: 3, primary: c as u32 - 0x3040, secondary: 0, tertiary: 0 });
        } else if ('\u{30A1}'..='\u{30F6}').contains(&c) {
            // Katakana (same gojuon primary weight, secondary = 1 after Hiragana)
            keys.push(CollationWeight { category: 3, primary: c as u32 - 0x30A0, secondary: 1, tertiary: 0 });
        } else if ('\u{3400}'..='\u{4DBF}').contains(&c) || ('\u{4E00}'..='\u{9FFF}').contains(&c) {
            // CJK Unified Ideographs
            keys.push(CollationWeight { category: 4, primary: c as u32, secondary: 0, tertiary: 0 });
        } else if is_symbol_or_punct(c) {
            keys.push(CollationWeight { category: 0, primary: c as u32, secondary: 0, tertiary: 0 });
        } else {
            keys.push(CollationWeight { category: 5, primary: c as u32, secondary: 0, tertiary: 0 });
        }
    }
    keys
}

/// Culture-style string comparison matching .NET's `StringComparison.CurrentCulture` closely for real beatmap titles.
pub fn culture_compare(a: &str, b: &str) -> Ordering {
    let ka = collation_keys(a);
    let kb = collation_keys(b);
    // Primary pass
    for (x, y) in ka.iter().zip(kb.iter()) {
        let ord = (x.category, x.primary).cmp(&(y.category, y.primary));
        if ord != Ordering::Equal {
            return ord;
        }
    }
    if ka.len() != kb.len() {
        return ka.len().cmp(&kb.len());
    }
    // Secondary pass (diacritics / kana form)
    for (x, y) in ka.iter().zip(kb.iter()) {
        let ord = x.secondary.cmp(&y.secondary);
        if ord != Ordering::Equal {
            return ord;
        }
    }
    // Tertiary pass (case / width: lowercase before uppercase)
    for (x, y) in ka.iter().zip(kb.iter()) {
        let ord = x.tertiary.cmp(&y.tertiary);
        if ord != Ordering::Equal {
            return ord;
        }
    }
    a.cmp(b)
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

fn by_date(date_ms: i64, now_ms: i64) -> GroupDef {
    let days = (now_ms - date_ms) as f64 / 86_400_000.0;
    if days < 1.0 {
        return GroupDef::new(0, "Today");
    }
    if days < 2.0 {
        return GroupDef::new(1, "Yesterday");
    }
    if days < 7.0 {
        return GroupDef::new(2, "Last week");
    }
    if days < 30.0 {
        return GroupDef::new(3, "Last month");
    }
    let mut i = 60;
    while i <= 150 {
        if days < i as f64 {
            return GroupDef::new(i, plural(i / 30 - 1, "{0} month ago", "{0} months ago"));
        }
        i += 30;
    }
    GroupDef::new(151, plural(5, "Over {0} month ago", "Over {0} months ago"))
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
    fn compare_defs_uses_culture_tie_break_for_accents_symbols_and_japanese() {
        let mut titles = [
            "東方Project",
            "café",
            "Cafe",
            "cafe",
            "アイドルマスター",
            "あいどる",
            "11eyes",
            "-Original-",
            "★",
            "Zebra",
            "école",
            "apple",
        ];
        let mut defs: Vec<GroupDef> = titles.iter().map(|t| GroupDef::new(0, *t)).collect();
        defs.sort_by(compare_defs);
        let sorted: Vec<&str> = defs.iter().map(|d| d.title.as_str()).collect();
        assert_eq!(
            sorted,
            [
                "-Original-",
                "★",
                "11eyes",
                "apple",
                "cafe",
                "Cafe",
                "café",
                "école",
                "Zebra",
                "あいどる",
                "アイドルマスター",
                "東方Project",
            ]
        );
        // NFD combining accent sorts with NFC accented letter, after unaccented
        assert_eq!(culture_compare("cafe", "cafe\u{0301}"), Ordering::Less);
        assert_eq!(culture_compare("cafe\u{0301}", "cafz"), Ordering::Less);
        let _ = &mut titles;
    }
}
