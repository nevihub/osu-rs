//! The filter: `FilterCriteria`, its text terms and ranges, and the query syntax of the search box (`star>5 ar<9 "exact phrase"`).
//!
//! lazer: osu.Game/Screens/Select/FilterCriteria.cs FilterCriteria, FilterCriteria.OptionalTextFilter, FilterCriteria.OptionalRange
//! lazer: osu.Game/Screens/Select/FilterQueryParser.cs FilterQueryParser.ApplyQueries
//! lazer: osu.Game/Screens/Select/Filter/SortMode.cs, GroupMode.cs

use super::query_dates::{
    try_parse_bool, try_parse_uint, try_update_date_ago_range, try_update_ranked_date_range, try_update_status_set, update_range_exact, OptionalStatusSet,
    DATE_MAX, DATE_MIN,
};

/// `DateTimeOffset.Now` in ms since 1970
fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// lazer: osu.Game/Screens/Select/Filter/SortMode.cs
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SortMode {
    Artist,
    Author,
    Bpm,
    DateAdded,
    DateRanked,
    DateSubmitted,
    Difficulty,
    LastPlayed,
    Length,
    Source,
    #[default]
    Title,
}

impl SortMode {
    /// The modes in declaration order: the ordinal `OsuConfigManager` stores for `SongSelectSortingMode`.
    pub const ALL: [SortMode; 11] = [
        SortMode::Artist,
        SortMode::Author,
        SortMode::Bpm,
        SortMode::DateAdded,
        SortMode::DateRanked,
        SortMode::DateSubmitted,
        SortMode::Difficulty,
        SortMode::LastPlayed,
        SortMode::Length,
        SortMode::Source,
        SortMode::Title,
    ];

    /// The enum ordinal (`OsuSetting.SongSelectSortingMode`).
    pub fn index(self) -> u8 {
        Self::ALL.iter().position(|m| *m == self).unwrap_or(Self::ALL.len() - 1) as u8
    }

    /// The mode of a stored ordinal; an unknown one is the default (`SortMode.Title`).
    pub fn from_index(i: u8) -> SortMode {
        Self::ALL.get(usize::from(i)).copied().unwrap_or_default()
    }
}

/// lazer: osu.Game/Screens/Select/Filter/GroupMode.cs
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum GroupMode {
    #[default]
    None,
    Artist,
    Author,
    Bpm,
    Collections,
    DateAdded,
    DateRanked,
    Difficulty,
    Favourites,
    LastPlayed,
    Length,
    MyMaps,
    RankAchieved,
    RankedStatus,
    Source,
    Title,
    Variant,
}

impl GroupMode {
    /// The modes in declaration order: the ordinal `OsuConfigManager` stores for `SongSelectGroupMode`.
    pub const ALL: [GroupMode; 17] = [
        GroupMode::None,
        GroupMode::Artist,
        GroupMode::Author,
        GroupMode::Bpm,
        GroupMode::Collections,
        GroupMode::DateAdded,
        GroupMode::DateRanked,
        GroupMode::Difficulty,
        GroupMode::Favourites,
        GroupMode::LastPlayed,
        GroupMode::Length,
        GroupMode::MyMaps,
        GroupMode::RankAchieved,
        GroupMode::RankedStatus,
        GroupMode::Source,
        GroupMode::Title,
        GroupMode::Variant,
    ];

    /// The enum ordinal (`OsuSetting.SongSelectGroupMode`).
    pub fn index(self) -> u8 {
        Self::ALL.iter().position(|m| *m == self).unwrap_or(0) as u8
    }

    /// The mode of a stored ordinal; an unknown one is the default (`GroupMode.None`).
    pub fn from_index(i: u8) -> GroupMode {
        Self::ALL.get(usize::from(i)).copied().unwrap_or_default()
    }
}

/// lazer: FilterCriteria.MatchMode
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum MatchMode {
    #[default]
    Substring,
    IsolatedPhrase,
    FullPhrase,
}

/// lazer: Operator.cs
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Operator {
    Equal,
    NotEqual,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
}

/// `ToUpperInvariant` of one character, as `StringComparison.OrdinalIgnoreCase` compares them (a simple 1:1 mapping).
pub fn fold(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_uppercase();
    }
    let mut up = c.to_uppercase();
    match (up.next(), up.next()) {
        (Some(u), None) => u,
        _ => c,
    }
}

/// `value.ToUpperInvariant()` (the form the carousel stores to match against).
pub fn fold_str(s: &str) -> String {
    s.chars().map(fold).collect()
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// lazer: FilterCriteria.OptionalTextFilter
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OptionalTextFilter {
    search_term: String,
    /// `search_term` folded (what `Matches` compares with)
    folded: String,
    match_mode: MatchMode,
    /// `ExcludeTerm`
    pub exclude_term: bool,
}

impl OptionalTextFilter {
    pub fn new(term: &str) -> Self {
        let mut f = OptionalTextFilter::default();
        f.set_search_term(term);
        f
    }

    /// `HasFilter`
    pub fn has_filter(&self) -> bool {
        !self.search_term.is_empty()
    }

    pub fn search_term(&self) -> &str {
        &self.search_term
    }

    pub fn match_mode(&self) -> MatchMode {
        self.match_mode
    }

    /// The folded term (for a caller that matches against folded text itself).
    pub fn folded_term(&self) -> &str {
        &self.folded
    }

    /// The same term as a plain substring filter (what a phrase match implies, used to narrow candidates).
    pub fn as_substring(&self) -> OptionalTextFilter {
        OptionalTextFilter { search_term: self.search_term.clone(), folded: self.folded.clone(), match_mode: MatchMode::Substring, exclude_term: false }
    }

    /// lazer: OptionalTextFilter.SearchTerm set
    pub fn set_search_term(&mut self, value: &str) {
        let mut t = value.to_string();
        if t.starts_with('"') {
            // length check ensures that the quote character in the `StartsWith()` check above and the `EndsWith()` check below is not the same character.
            if t.ends_with("\"!") && t.len() >= 3 {
                t = t.trim_end_matches('!').trim_matches('"').to_string();
                self.match_mode = MatchMode::FullPhrase;
            } else {
                t = t.trim_matches('"').to_string();
                self.match_mode = MatchMode::IsolatedPhrase;
            }
        } else {
            self.match_mode = MatchMode::Substring;
        }
        self.folded = fold_str(&t);
        self.search_term = t;
    }

    /// lazer: OptionalTextFilter.Matches
    pub fn matches(&self, value: &str) -> bool {
        if !self.has_filter() {
            return true;
        }
        // search term is guaranteed to be non-empty, so if the string we're comparing is empty, it's not matching
        if value.is_empty() {
            return self.exclude_term;
        }
        self.matches_folded(&fold_str(value))
    }

    /// `Matches` on text that is already folded and not empty.
    pub fn matches_folded(&self, value: &str) -> bool {
        if !self.has_filter() {
            return true;
        }
        if value.is_empty() {
            return self.exclude_term;
        }
        let mut result = match self.match_mode {
            MatchMode::Substring => value.contains(self.folded.as_str()),
            MatchMode::IsolatedPhrase => isolated_phrase(value, &self.folded),
            MatchMode::FullPhrase => value == self.folded,
        };
        if self.exclude_term {
            result = !result;
        }
        result
    }
}

/// `Regex.IsMatch(value, @"(^|\b)term($|\b)", IgnoreCase)` on folded text and term.
fn isolated_phrase(value: &str, term: &str) -> bool {
    // `\b` at byte `i`: exactly one of the characters around it is a word character
    let boundary = |i: usize| -> bool {
        let before = value[..i].chars().next_back().is_some_and(is_word);
        let after = value[i..].chars().next().is_some_and(is_word);
        before != after
    };
    let mut from = 0;
    while let Some(found) = value[from..].find(term) {
        let i = from + found;
        let end = i + term.len();
        if (i == 0 || boundary(i)) && (end == value.len() || boundary(end)) {
            return true;
        }
        // overlapping matches count too: continue one character after the start
        from = i + value[i..].chars().next().map_or(1, char::len_utf8);
        if from > value.len() {
            break;
        }
    }
    false
}

/// lazer: FilterCriteria.OptionalRange<T>
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OptionalRange<T> {
    pub min: Option<T>,
    pub max: Option<T>,
    pub is_lower_inclusive: bool,
    pub is_upper_inclusive: bool,
    pub invert_range: bool,
}

impl<T> Default for OptionalRange<T> {
    fn default() -> Self {
        OptionalRange { min: None, max: None, is_lower_inclusive: false, is_upper_inclusive: false, invert_range: false }
    }
}

impl<T: PartialOrd + Copy> OptionalRange<T> {
    pub fn has_filter(&self) -> bool {
        self.max.is_some() || self.min.is_some()
    }

    pub fn is_in_range(&self, value: T) -> bool {
        let mut lower = true;
        let mut upper = true;
        if let Some(min) = self.min {
            lower = value > min || (value == min && self.is_lower_inclusive);
        }
        if let Some(max) = self.max {
            upper = value < max || (value == max && self.is_upper_inclusive);
        }
        let result = lower && upper;
        if self.invert_range { !result } else { result }
    }
}

/// lazer: FilterQueryParser.tryUpdateCriteriaRange (the float and double overloads; `tolerance` as given there)
fn update_range<T>(range: &mut OptionalRange<T>, op: Operator, value: T, tolerance: T) -> bool
where
    T: Copy + PartialEq + std::ops::Add<Output = T> + std::ops::Sub<Output = T> + Default,
{
    range.invert_range = false;
    let zero = T::default();
    match op {
        Operator::NotEqual | Operator::Equal => {
            if op == Operator::NotEqual {
                range.invert_range = true;
            }
            range.min = Some(value - tolerance);
            range.max = Some(value + tolerance);
            if tolerance == zero {
                range.is_lower_inclusive = true;
                range.is_upper_inclusive = true;
            }
        }
        Operator::Greater => range.min = Some(value + tolerance),
        Operator::GreaterOrEqual => {
            range.min = Some(value - tolerance);
            // the double overload makes a zero tolerance inclusive; the float overload never does
            if tolerance == zero && std::mem::size_of::<T>() == 8 {
                range.is_lower_inclusive = true;
            }
        }
        Operator::Less => range.max = Some(value - tolerance),
        Operator::LessOrEqual => {
            range.max = Some(value + tolerance);
            if tolerance == zero && std::mem::size_of::<T>() == 8 {
                range.is_upper_inclusive = true;
            }
        }
    }
    true
}

/// `float.TryParse(value, NumberStyles.AllowDecimalPoint, InvariantCulture)`: digits with at most one point, no sign.
fn parse_decimal(value: &str) -> Option<f64> {
    if value.is_empty() || value.matches('.').count() > 1 || !value.chars().all(|c| c.is_ascii_digit() || c == '.') || value == "." {
        return None;
    }
    value.parse::<f64>().ok()
}

/// lazer: FilterCriteria
#[derive(Clone, Debug, Default)]
pub struct FilterCriteria {
    pub group: GroupMode,
    pub sort: SortMode,
    /// `SelectedBeatmapSet` (scoping to one set): the set's id
    pub selected_beatmap_set: Option<u64>,
    /// `AllowConvertedBeatmaps` (`ShowConvertedBeatmaps`)
    pub allow_converted_beatmaps: bool,
    pub star_difficulty: OptionalRange<f64>,
    pub user_star_difficulty: OptionalRange<f64>,
    pub approach_rate: OptionalRange<f32>,
    pub drain_rate: OptionalRange<f32>,
    pub circle_size: OptionalRange<f32>,
    pub overall_difficulty: OptionalRange<f32>,
    pub length: OptionalRange<f64>,
    pub bpm: OptionalRange<f64>,
    pub beat_divisor: OptionalRange<i32>,
    pub online_status: OptionalStatusSet,
    /// dates are milliseconds since 1970 (UTC); `DateTimeOffset.MinValue` is `query_dates::DATE_MIN`
    pub last_played: OptionalRange<i64>,
    pub date_ranked: OptionalRange<i64>,
    pub date_submitted: OptionalRange<i64>,
    pub creator: OptionalTextFilter,
    pub artist: OptionalTextFilter,
    pub title: OptionalTextFilter,
    pub difficulty_name: OptionalTextFilter,
    pub source: OptionalTextFilter,
    pub user_tags: Vec<OptionalTextFilter>,
    pub search_terms: Vec<OptionalTextFilter>,
    pub search_number: Option<i32>,
    /// `CollectionBeatmapMD5Hashes`: the difficulties of the chosen collection (`None` = all beatmaps)
    pub collection_md5: Option<std::rc::Rc<std::collections::HashSet<String>>>,
    search_text: String,
}

impl FilterCriteria {
    /// `new FilterCriteria { Group, Sort }` with the defaults lazer's config gives (`GroupMode.None`, `SortMode.Title`).
    pub fn new() -> Self {
        FilterCriteria::default()
    }

    pub fn search_text(&self) -> &str {
        &self.search_text
    }

    /// lazer: FilterCriteria.SearchText set
    pub fn set_search_text(&mut self, value: &str) {
        self.search_text = value.to_string();
        let mut terms: Vec<OptionalTextFilter> = Vec::new();
        let mut remaining = value.to_string();

        // Match either an open difficulty tag to the end of string, or match a closed one with a whitespace after it.
        // regex: `(^|\s)\[(.*)(\]\s|$)`
        for (matched, inner) in difficulty_segments(value) {
            self.difficulty_name = OptionalTextFilter::new(inner.trim_end_matches(']'));
            remaining = remaining.replace(&matched, "");
        }

        // First handle quoted segments to ensure we keep inline spaces in exact matches. regex: `("[^"]+"[!]?)`
        for q in quoted_segments(value) {
            terms.push(OptionalTextFilter::new(&q));
            remaining = remaining.replace(&q, "");
        }

        // Then handle the rest splitting on any spaces.
        terms.extend(remaining.split(' ').filter(|s| !s.is_empty()).map(OptionalTextFilter::new));

        self.search_number = None;
        if terms.len() == 1
            && let Some(n) = parse_i32(terms[0].search_term())
        {
            self.search_number = Some(n);
        }
        self.search_terms = terms;
    }

    /// lazer: FilterQueryParser.ApplyQueries: consumes the `key op value` parts of `query` into the criteria and keeps the rest as text.
    pub fn apply_queries(&mut self, query: &str) {
        let mut rest = query.to_string();
        for m in query_matches(query) {
            if self.try_parse_keyword(&m.key.to_lowercase(), m.op, &m.value) {
                rest = rest.replace(&m.whole, "");
            }
        }
        self.set_search_text(&rest);
    }

    fn try_parse_keyword(&mut self, key: &str, op: Operator, value: &str) -> bool {
        let float_range = |range: &mut OptionalRange<f32>, tol: f32| parse_decimal(value).is_some_and(|v| update_range(range, op, v as f32, tol));
        match key {
            "star" | "stars" | "sr" => parse_decimal(value).is_some_and(|v| update_range(&mut self.star_difficulty, op, v, 0.0)),
            "ar" => float_range(&mut self.approach_rate, 0.05),
            "dr" | "hp" => float_range(&mut self.drain_rate, 0.05),
            "cs" => float_range(&mut self.circle_size, 0.05),
            "od" => float_range(&mut self.overall_difficulty, 0.05),
            "bpm" => parse_decimal(value).is_some_and(|v| update_range(&mut self.bpm, op, v, 0.5)),
            "length" => try_update_length_range(&mut self.length, op, value),
            "lastplayed" => try_update_date_ago_range(&mut self.last_played, op, value, now_ms()),
            "ranked" => try_update_ranked_date_range(&mut self.date_ranked, op, value),
            "created" | "submitted" => try_update_ranked_date_range(&mut self.date_submitted, op, value),
            "played" => {
                let Some(mut played) = try_parse_bool(value) else { return false };
                // Unplayed beatmaps are filtered on DateTimeOffset.MinValue.
                if op == Operator::NotEqual {
                    played = !played;
                }
                if played {
                    self.last_played.min = Some(DATE_MIN);
                    self.last_played.max = Some(DATE_MAX);
                    self.last_played.is_lower_inclusive = false;
                } else {
                    self.last_played.min = Some(DATE_MIN);
                    self.last_played.max = Some(DATE_MIN);
                    self.last_played.is_lower_inclusive = true;
                    self.last_played.is_upper_inclusive = true;
                }
                true
            }
            "divisor" => try_parse_uint(value).is_some_and(|v| update_range_exact(&mut self.beat_divisor, op, v)),
            "status" => try_update_status_set(&mut self.online_status, op, value),
            "creator" | "author" | "mapper" => update_text(&mut self.creator, op, value),
            "artist" => update_text(&mut self.artist, op, value),
            "title" => update_text(&mut self.title, op, value),
            "diff" => update_text(&mut self.difficulty_name, op, value),
            "source" => update_text(&mut self.source, op, value),
            "tag" => {
                let mut f = OptionalTextFilter::default();
                update_text(&mut f, op, value);
                self.user_tags.push(f);
                true
            }
            _ => false,
        }
    }

    /// Whether anything besides the search terms (and the ruleset) restricts the matches: ranges, creator / artist / title / difficulty /
    /// source text filters, user tags.
    pub fn has_non_term_filters(&self) -> bool {
        self.star_difficulty.has_filter()
            || self.user_star_difficulty.has_filter()
            || self.approach_rate.has_filter()
            || self.drain_rate.has_filter()
            || self.circle_size.has_filter()
            || self.overall_difficulty.has_filter()
            || self.length.has_filter()
            || self.bpm.has_filter()
            || self.beat_divisor.has_filter()
            || self.online_status.is_restricted()
            || self.last_played.has_filter()
            || self.date_ranked.has_filter()
            || self.date_submitted.has_filter()
            || self.collection_md5.is_some()
            || self.creator.has_filter()
            || self.artist.has_filter()
            || self.title.has_filter()
            || self.difficulty_name.has_filter()
            || self.source.has_filter()
            || !self.user_tags.is_empty()
    }

    /// lazer: FilterCriteria.RequiresSorting
    pub fn requires_sorting(&self, new: &FilterCriteria) -> bool {
        if self.sort != new.sort {
            return true;
        }
        matches!(self.sort, SortMode::LastPlayed | SortMode::Bpm | SortMode::Length | SortMode::Difficulty)
    }
}

fn update_text(f: &mut OptionalTextFilter, op: Operator, value: &str) -> bool {
    match op {
        Operator::NotEqual => {
            f.exclude_term = true;
            f.set_search_term(value);
            true
        }
        Operator::Equal => {
            f.set_search_term(value);
            true
        }
        _ => false,
    }
}

fn parse_i32(s: &str) -> Option<i32> {
    // `int.TryParse(s, out parsed)`: optional sign, digits
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    t.parse::<i32>().ok()
}

/// lazer: FilterQueryParser.tryUpdateLengthRange
fn try_update_length_range(range: &mut OptionalRange<f64>, op: Operator, val: &str) -> bool {
    // three shapes: `[h:]m:s`, `<n>h<n>m<n>s` (each part optional), `<n>` (seconds)
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    let decimal = |s: &str| parse_decimal(s).is_some();
    let mut parts: Vec<String> = Vec::new();
    let colons: Vec<&str> = val.split(':').collect();
    if (colons.len() == 2 || colons.len() == 3) && colons.iter().all(|p| digits(p)) {
        let (h, m, s) = if colons.len() == 3 { (Some(colons[0]), colons[1], colons[2]) } else { (None, colons[0], colons[1]) };
        parts.push(format!("{s}s"));
        parts.push(format!("{m}m"));
        if let Some(h) = h {
            parts.push(format!("{h}h"));
        }
    } else if decimal(val) {
        parts.push(format!("{val}s"));
    } else {
        // `^((?<hours>\d+(\.\d+)?)h)?((?<minutes>\d+(\.\d+)?)m)?((?<seconds>\d+(\.\d+)?)s)?$`
        let mut rest = val;
        let mut h = None;
        let mut m = None;
        let mut s = None;
        for (unit, slot) in [('h', &mut h), ('m', &mut m), ('s', &mut s)] {
            if let Some(i) = rest.find(unit) {
                let num = &rest[..i];
                if decimal(num) && num.chars().next().is_some_and(|c| c.is_ascii_digit()) && !num.ends_with('.') {
                    *slot = Some(num.to_string());
                    rest = &rest[i + 1..];
                }
            }
        }
        if !rest.is_empty() || (h.is_none() && m.is_none() && s.is_none()) {
            return false;
        }
        if let Some(s) = s {
            parts.push(format!("{s}s"));
        }
        if let Some(m) = m {
            parts.push(format!("{m}m"));
        }
        if let Some(h) = h {
            parts.push(format!("{h}h"));
        }
    }

    let mut total = 0.0;
    let mut min_scale = 3_600_000i64;
    let n = parts.len();
    for (i, part) in parts.iter().enumerate() {
        let no_unit = part.trim_end_matches(['m', 's', 'h']);
        let Some(length) = parse_decimal(no_unit) else { return false };
        if i != n - 1 && length >= 60.0 {
            return false;
        }
        if i != 0 && no_unit.contains('.') {
            return false;
        }
        let scale: i64 = if part.ends_with("ms") {
            1
        } else if part.ends_with('s') {
            1000
        } else if part.ends_with('m') {
            60_000
        } else if part.ends_with('h') {
            3_600_000
        } else {
            1000
        };
        total += length * scale as f64;
        min_scale = min_scale.min(scale);
    }
    update_range(range, op, total, min_scale as f64 / 2.0)
}

struct QueryMatch {
    whole: String,
    key: String,
    op: Operator,
    value: String,
}

/// The matches of `\b(?<key>\w+)(?<op>(!?(:|=)|(>|<)(:|=)?))(?<value>(".*?"[!]?)|(\S*))` in `query`.
fn query_matches(query: &str) -> Vec<QueryMatch> {
    let chars: Vec<char> = query.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if !(is_word(chars[i]) && (i == 0 || !is_word(chars[i - 1]))) {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < chars.len() && is_word(chars[j]) {
            j += 1;
        }
        // operator
        let (op, op_len) = match (chars.get(j), chars.get(j + 1)) {
            (Some('!'), Some(':')) | (Some('!'), Some('=')) => (Operator::NotEqual, 2),
            (Some(':'), _) | (Some('='), _) => (Operator::Equal, 1),
            (Some('>'), Some(':')) | (Some('>'), Some('=')) => (Operator::GreaterOrEqual, 2),
            (Some('<'), Some(':')) | (Some('<'), Some('=')) => (Operator::LessOrEqual, 2),
            (Some('>'), _) => (Operator::Greater, 1),
            (Some('<'), _) => (Operator::Less, 1),
            _ => {
                i = j;
                continue;
            }
        };
        let vstart = j + op_len;
        let mut vend = vstart;
        let mut quoted = false;
        if chars.get(vstart) == Some(&'"')
            && let Some(close) = (vstart + 1..chars.len()).find(|&k| chars[k] == '"' && chars[vstart + 1..k].iter().all(|&c| c != '\n'))
        {
            vend = close + 1;
            if chars.get(vend) == Some(&'!') {
                vend += 1;
            }
            quoted = true;
        }
        if !quoted {
            while vend < chars.len() && !chars[vend].is_whitespace() {
                vend += 1;
            }
        }
        out.push(QueryMatch {
            whole: chars[i..vend].iter().collect(),
            key: chars[i..j].iter().collect(),
            op,
            value: chars[vstart..vend].iter().collect(),
        });
        i = vend.max(i + 1);
    }
    out
}

/// Matches of `(^|\s)\[(.*)(\]\s|$)` as (whole match, group 2). `.*` is greedy, so the last `]` followed by a space wins.
fn difficulty_segments(value: &str) -> Vec<(String, String)> {
    let chars: Vec<char> = value.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        // `(^|\s)\[`
        let (start, open) = if chars[i] == '[' && i == 0 { (i, i) } else if chars[i].is_whitespace() && chars.get(i + 1) == Some(&'[') { (i, i + 1) } else {
            i += 1;
            continue;
        };
        let body = open + 1;
        // greedy: try the longest group 2 first; the group ends at `\]\s` (the `]` and the space belong to the match) or at the end
        let mut found = None;
        let mut e = chars.len();
        loop {
            // end of line must be the end of the text (no newline handling needed)
            if e == chars.len() {
                found = Some((e, e));
                break;
            }
            if e >= body && chars.get(e) == Some(&']') && chars.get(e + 1).is_some_and(|c| c.is_whitespace()) {
                found = Some((e, e + 2));
                break;
            }
            if e == body {
                break;
            }
            e -= 1;
        }
        match found {
            Some((g2_end, m_end)) => {
                let _ = start;
                out.push((chars[start..m_end].iter().collect(), chars[body..g2_end].iter().collect()));
                i = m_end.max(i + 1);
            }
            None => i += 1,
        }
    }
    out
}

/// Matches of `("[^"]+"[!]?)`.
fn quoted_segments(value: &str) -> Vec<String> {
    let chars: Vec<char> = value.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '"'
            && let Some(close) = (i + 1..chars.len()).find(|&k| chars[k] == '"')
            && close > i + 1
        {
            let mut end = close + 1;
            if chars.get(end) == Some(&'!') {
                end += 1;
            }
            out.push(chars[i..end].iter().collect());
            i = end;
            continue;
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn criteria(text: &str) -> FilterCriteria {
        let mut c = FilterCriteria::new();
        c.apply_queries(text);
        c
    }

    #[test]
    fn sort_and_group_indices_follow_lazers_enum_order() {
        // lazer: SortMode.cs / GroupMode.cs declaration order (the config stores the enum ordinal).
        assert_eq!(SortMode::Artist.index(), 0);
        assert_eq!(SortMode::Difficulty.index(), 6);
        assert_eq!(SortMode::Title.index(), 10);
        assert_eq!(SortMode::from_index(10), SortMode::Title);
        assert_eq!(SortMode::from_index(99), SortMode::Title);
        assert_eq!(GroupMode::None.index(), 0);
        assert_eq!(GroupMode::Collections.index(), 4);
        assert_eq!(GroupMode::Title.index(), 15);
        assert_eq!(GroupMode::Variant.index(), 16);
        assert_eq!(GroupMode::from_index(4), GroupMode::Collections);
        assert_eq!(GroupMode::from_index(99), GroupMode::None);
    }

    #[test]
    fn plain_words_split_on_spaces() {
        let c = criteria("  hello   world ");
        let t: Vec<&str> = c.search_terms.iter().map(|t| t.search_term()).collect();
        assert_eq!(t, ["hello", "world"]);
    }

    #[test]
    fn quoted_terms_keep_spaces_and_modes() {
        let c = criteria("\"a b\" \"c d\"! x");
        let t: Vec<(&str, MatchMode)> = c.search_terms.iter().map(|t| (t.search_term(), t.match_mode())).collect();
        assert_eq!(t, [("a b", MatchMode::IsolatedPhrase), ("c d", MatchMode::FullPhrase), ("x", MatchMode::Substring)]);
    }

    #[test]
    fn difficulty_in_brackets() {
        // the regex `(^|\s)\[(.*)(\]\s|$)` is greedy: a closed tag followed by more text runs to the end of the text
        let c = criteria("song [Insane] other");
        assert_eq!(c.difficulty_name.search_term(), "Insane] other");
        let c = criteria("song [Insane]");
        assert_eq!(c.difficulty_name.search_term(), "Insane");
        let t: Vec<&str> = c.search_terms.iter().map(|t| t.search_term()).collect();
        assert_eq!(t, ["song"]);
        let c = criteria("song [Ins");
        assert_eq!(c.difficulty_name.search_term(), "Ins");
    }

    #[test]
    fn numeric_keywords() {
        let c = criteria("stars>5 ar<=9.5 length>2:30 bpm=180 rest");
        assert_eq!(c.star_difficulty.min, Some(5.0));
        assert!((c.approach_rate.max.unwrap() - 9.55).abs() < 1e-5);
        assert_eq!(c.length.min, Some(150_000.0 + 500.0));
        assert_eq!((c.bpm.min, c.bpm.max), (Some(179.5), Some(180.5)));
        let t: Vec<&str> = c.search_terms.iter().map(|t| t.search_term()).collect();
        assert_eq!(t, ["rest"]);
        assert!(c.star_difficulty.is_in_range(5.01) && !c.star_difficulty.is_in_range(5.0));
    }

    #[test]
    fn text_keywords_and_exclusion() {
        let c = criteria("artist=\"foo bar\" creator!=bob tag=x tag=y");
        assert_eq!(c.artist.search_term(), "foo bar");
        assert!(c.creator.exclude_term && c.creator.search_term() == "bob");
        assert_eq!(c.user_tags.len(), 2);
        assert!(c.search_terms.is_empty());
        // a creator `bob` must not match; others and (for an excluding filter) empty values do
        assert!(!c.creator.matches("Bob") && c.creator.matches("alice") && c.creator.matches(""));
    }

    #[test]
    fn single_number_is_search_number() {
        assert_eq!(criteria("12345").search_number, Some(12345));
        assert_eq!(criteria("12345 x").search_number, None);
    }

    #[test]
    fn match_modes() {
        let sub = OptionalTextFilter::new("ell");
        assert!(sub.matches("HELLO") && !sub.matches("hxllo"));
        let iso = OptionalTextFilter::new("\"ell\"");
        assert!(!iso.matches("hello") && iso.matches("say ell now") && iso.matches("ell"));
        let full = OptionalTextFilter::new("\"hello\"!");
        assert!(full.matches("HELLO") && !full.matches("hello!"));
    }
}
