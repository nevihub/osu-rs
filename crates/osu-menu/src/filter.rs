//! The search text rules of lazer's song select (STRONG: read in the source), for the data the library has.
//!
//! lazer: osu.Game/Screens/Select/FilterQueryParser.cs FilterQueryParser.ApplyQueries and its
//! TryUpdateCriteriaRange / TryUpdateCriteriaText / tryUpdateLengthRange, osu.Game/Screens/Select/FilterCriteria.cs
//! FilterCriteria.SearchText / OptionalRange / OptionalTextFilter.
//!
//! Not ported: the `[difficulty name]` bracket form, and every key whose value the library index lacks (see
//! [`IGNORED_KEYS`]); those keys are removed from the text, as lazer removes keys it understands, and listed in
//! [`Criteria::ignored`].

/// Keys lazer understands that cannot filter here: the index has no such data. They are stripped from the search
/// text and reported in [`Criteria::ignored`].
pub const IGNORED_KEYS: &[&str] =
    &["lastplayed", "ranked", "created", "submitted", "played", "divisor", "status", "source", "tag"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

/// lazer: FilterCriteria.OptionalRange<T>.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range<T> {
    pub min: Option<T>,
    pub max: Option<T>,
    pub lower_inclusive: bool,
    pub upper_inclusive: bool,
    pub invert: bool,
}

impl<T> Default for Range<T> {
    fn default() -> Self {
        Self { min: None, max: None, lower_inclusive: false, upper_inclusive: false, invert: false }
    }
}

impl<T: PartialOrd + Copy> Range<T> {
    pub fn has_filter(&self) -> bool {
        self.min.is_some() || self.max.is_some()
    }

    pub fn contains(&self, v: T) -> bool {
        let mut ok = true;
        if let Some(min) = self.min {
            ok &= v > min || (v == min && self.lower_inclusive);
        }
        if let Some(max) = self.max {
            ok &= v < max || (v == max && self.upper_inclusive);
        }
        ok != self.invert
    }
}

macro_rules! update_range {
    ($name:ident, $t:ty, $double:expr) => {
        // lazer: FilterQueryParser.tryUpdateCriteriaRange (the double overload also makes >= and <= inclusive
        // when the tolerance is 0; the float overload does not).
        fn $name(range: &mut Range<$t>, op: Op, value: $t, tol: $t) {
            range.invert = false;
            match op {
                Op::Ne | Op::Eq => {
                    range.invert = op == Op::Ne;
                    range.min = Some(value - tol);
                    range.max = Some(value + tol);
                    if tol == 0.0 {
                        range.lower_inclusive = true;
                        range.upper_inclusive = true;
                    }
                }
                Op::Gt => range.min = Some(value + tol),
                Op::Ge => {
                    range.min = Some(value - tol);
                    if $double && tol == 0.0 {
                        range.lower_inclusive = true;
                    }
                }
                Op::Lt => range.max = Some(value - tol),
                Op::Le => {
                    range.max = Some(value + tol);
                    if $double && tol == 0.0 {
                        range.upper_inclusive = true;
                    }
                }
            }
        }
    };
}
update_range!(update_range_f64, f64, true);
update_range!(update_range_f32, f32, false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Substring,
    Isolated,
    Full,
}

/// How [`TextFilter::fast_kind`] answers a term in one arena scan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FastKind {
    Plain,
    Isolated,
    Full,
}

/// lazer: FilterCriteria.OptionalTextFilter. The term is stored lower case.
#[derive(Clone, Debug, PartialEq)]
pub struct TextFilter {
    term: String,
    mode: Mode,
    exclude: bool,
}

impl TextFilter {
    fn new(raw: &str, exclude: bool) -> Self {
        let (term, mode) = if raw.starts_with('"') {
            if raw.ends_with("\"!") && raw.len() >= 3 {
                (raw.trim_end_matches('!').trim_matches('"'), Mode::Full)
            } else {
                (raw.trim_matches('"'), Mode::Isolated)
            }
        } else {
            (raw, Mode::Substring)
        };
        Self { term: term.to_lowercase(), mode, exclude }
    }

    /// How a term can be answered by one scan over an arena (see `model::rows_with_mode`): plain substring,
    /// isolated phrase or full field, when the term is not empty, holds no newline and is not an exclusion.
    /// Exclusions and newline terms keep the per-row checks, exactly as before.
    pub(crate) fn fast_kind(&self) -> Option<(FastKind, &str)> {
        if self.exclude || self.term.is_empty() || self.term.contains(char::from(10)) {
            return None;
        }
        let kind = match self.mode {
            Mode::Substring => FastKind::Plain,
            Mode::Isolated => FastKind::Isolated,
            Mode::Full => FastKind::Full,
        };
        Some((kind, self.term.as_str()))
    }

    pub fn has_filter(&self) -> bool {
        !self.term.is_empty()
    }

    /// Does a plain search term match the set-level fields? `hay` is the three fields joined by a newline, which
    /// answers substring terms in one scan (a term never holds a newline).
    pub fn matches_set(&self, hay: &str, title: &str, artist: &str, creator: &str) -> bool {
        if self.mode == Mode::Substring {
            return hay.contains(self.term.as_str());
        }
        self.matches(title) || self.matches(artist) || self.matches(creator)
    }

    /// `value` must already be lower case.
    pub fn matches(&self, value: &str) -> bool {
        if self.term.is_empty() {
            return true;
        }
        if value.is_empty() {
            return self.exclude;
        }
        let r = match self.mode {
            Mode::Substring => value.contains(self.term.as_str()),
            Mode::Full => value == self.term,
            Mode::Isolated => isolated(value, &self.term),
        };
        r != self.exclude
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Regex `(^|\b)term($|\b)`.
fn isolated(value: &str, term: &str) -> bool {
    let boundary = |i: usize| -> bool {
        let before = value[..i].chars().next_back().is_some_and(is_word);
        let after = value[i..].chars().next().is_some_and(is_word);
        before != after
    };
    let mut from = 0;
    while let Some(p) = value[from..].find(term) {
        let s = from + p;
        let e = s + term.len();
        if (s == 0 || boundary(s)) && (e == value.len() || boundary(e)) {
            return true;
        }
        from = s + value[s..].chars().next().map_or(1, char::len_utf8);
    }
    false
}

/// The parsed search text.
#[derive(Clone, Debug, Default)]
pub struct Criteria {
    /// Plain search terms, all required; each matches title, artist, creator or difficulty name.
    pub terms: Vec<TextFilter>,
    /// Set when the text is one bare number: a set whose online id equals it also matches.
    pub search_number: Option<i64>,
    pub stars: Range<f64>,
    pub bpm: Range<f64>,
    /// Milliseconds.
    pub length: Range<f64>,
    pub ar: Range<f32>,
    pub cs: Range<f32>,
    pub od: Range<f32>,
    pub hp: Range<f32>,
    pub creator: Option<TextFilter>,
    pub artist: Option<TextFilter>,
    pub title: Option<TextFilter>,
    pub diff: Option<TextFilter>,
    /// Keys understood by lazer but not usable here (see [`IGNORED_KEYS`]), in the order typed.
    pub ignored: Vec<String>,
}

impl Criteria {
    /// True when AR, CS, OD or HP is filtered (those values are not in the index).
    pub fn needs_header(&self) -> bool {
        self.ar.has_filter() || self.cs.has_filter() || self.od.has_filter() || self.hp.has_filter()
    }

    /// lazer: BeatmapCarouselFilterMatching.Filter, star rating floored to two decimals
    /// (FloorToDecimalDigits). `stars` is `None` when the index has none (counts as 0).
    pub fn matches_numbers(&self, stars: Option<f64>, bpm: f64, length_ms: f64) -> bool {
        (!self.stars.has_filter() || self.stars.contains(floor2(stars.unwrap_or(0.0))))
            && (!self.length.has_filter() || self.length.contains(length_ms))
            && (!self.bpm.has_filter() || self.bpm.contains(bpm))
    }

    pub fn matches_header(&self, ar: f32, cs: f32, od: f32, hp: f32) -> bool {
        (!self.ar.has_filter() || self.ar.contains(ar))
            && (!self.cs.has_filter() || self.cs.contains(cs))
            && (!self.od.has_filter() || self.od.contains(od))
            && (!self.hp.has_filter() || self.hp.contains(hp))
    }
}

fn floor2(x: f64) -> f64 {
    (x * 100.0).floor() / 100.0
}

/// Parses the search box text.
pub fn parse(query: &str) -> Criteria {
    let mut c = Criteria::default();
    if query.is_empty() {
        return c;
    }
    let mut remaining = query.to_string();
    let mut removed: Vec<&str> = Vec::new();
    for (key, op, value, whole) in scan_queries(query) {
        if key.bytes().any(|b| b.is_ascii_uppercase()) || !key.is_ascii() {
            if apply_key(&mut c, &key.to_lowercase(), op, value) {
                removed.push(whole);
            }
        } else if apply_key(&mut c, key, op, value) {
            removed.push(whole);
        }
    }
    for r in &removed {
        remaining = remaining.replace(r, "");
    }
    // lazer: FilterCriteria.SearchText. Quoted segments first, then the rest split on spaces.
    let segments = quoted_segments(&remaining);
    let mut rest = remaining;
    let mut terms = Vec::new();
    for seg in &segments {
        terms.push(TextFilter::new(seg, false));
        rest = rest.replace(seg.as_str(), "");
    }
    terms.extend(rest.split(' ').filter(|s| !s.is_empty()).map(|s| TextFilter::new(s, false)));
    if terms.len() == 1 {
        c.search_number = terms[0].term.parse::<i32>().ok().map(i64::from);
    }
    c.terms = terms;
    c
}

/// Regex `("[^"]+"[!]?)`.
fn quoted_segments(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'"'
            && let Some(j) = s[i + 1..].find('"')
            && j > 0
        {
            let mut end = i + 1 + j + 1;
            if b.get(end) == Some(&b'!') {
                end += 1;
            }
            out.push(s[i..end].to_string());
            i = end;
            continue;
        }
        i += 1;
    }
    out
}

/// Regex `\b(?<key>\w+)(?<op>(!?(:|=)|(>|<)(:|=)?))(?<value>(".*?"[!]?)|(\S*))` over `s`: (key, op, value, whole match).
fn scan_queries(s: &str) -> Vec<(&str, Op, &str, &str)> {
    let mut out = Vec::new();
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let mut k = 0;
    while k < chars.len() {
        let (pos, ch) = chars[k];
        let prev_word = k > 0 && is_word(chars[k - 1].1);
        if !is_word(ch) || prev_word {
            k += 1;
            continue;
        }
        let mut e = k;
        while e < chars.len() && is_word(chars[e].1) {
            e += 1;
        }
        let key_end = chars.get(e).map_or(s.len(), |c| c.0);
        let rest = &s[key_end..];
        let (op, oplen) = if let Some(r) = rest.strip_prefix("!:").or_else(|| rest.strip_prefix("!=")) {
            (Op::Ne, rest.len() - r.len())
        } else if rest.starts_with(':') || rest.starts_with('=') {
            (Op::Eq, 1)
        } else if rest.starts_with(">=") || rest.starts_with(">:") {
            (Op::Ge, 2)
        } else if rest.starts_with("<=") || rest.starts_with("<:") {
            (Op::Le, 2)
        } else if rest.starts_with('>') {
            (Op::Gt, 1)
        } else if rest.starts_with('<') {
            (Op::Lt, 1)
        } else {
            k = e;
            continue;
        };
        let vstart = key_end + oplen;
        let vrest = &s[vstart..];
        let vlen = if let Some(inner) = vrest.strip_prefix('"') {
            match inner.find('"') {
                Some(j) => {
                    let mut l = 1 + j + 1;
                    if vrest[l..].starts_with('!') {
                        l += 1;
                    }
                    l
                }
                None => vrest.find(char::is_whitespace).unwrap_or(vrest.len()),
            }
        } else {
            vrest.find(char::is_whitespace).unwrap_or(vrest.len())
        };
        let end = vstart + vlen;
        out.push((&s[pos..key_end], op, &s[vstart..end], &s[pos..end]));
        while k < chars.len() && chars[k].0 < end {
            k += 1;
        }
        if vlen == 0 {
            // `\S*` matched nothing; the scan resumes right after the operator.
            while k < chars.len() && chars[k].0 < vstart {
                k += 1;
            }
        }
    }
    out
}

fn parse_float(v: &str) -> Option<f64> {
    // .NET NumberStyles.AllowDecimalPoint: digits with at most one point, no sign, no exponent.
    let digits = v.chars().filter(|c| *c != '.').count();
    if digits == 0 || v.matches('.').count() > 1 || !v.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    v.parse::<f64>().ok()
}

fn apply_key(c: &mut Criteria, key: &str, op: Op, value: &str) -> bool {
    match key {
        "star" | "stars" | "sr" => parse_float(value).is_some_and(|v| {
            update_range_f64(&mut c.stars, op, v, 0.0);
            true
        }),
        "ar" => float_range(&mut c.ar, op, value),
        "dr" | "hp" => float_range(&mut c.hp, op, value),
        "cs" => float_range(&mut c.cs, op, value),
        "od" => float_range(&mut c.od, op, value),
        "bpm" => parse_float(value).is_some_and(|v| {
            update_range_f64(&mut c.bpm, op, v, 0.5);
            true
        }),
        "length" => update_length(&mut c.length, op, value),
        "creator" | "author" | "mapper" => text_filter(&mut c.creator, op, value),
        "artist" => text_filter(&mut c.artist, op, value),
        "title" => text_filter(&mut c.title, op, value),
        "diff" => text_filter(&mut c.diff, op, value),
        "lastplayed" | "ranked" | "created" | "submitted" | "played" | "divisor" | "status" | "source" | "tag" => {
            // Understood by lazer, so it leaves the text; but no data here.
            c.ignored.push(key.to_string());
            true
        }
        _ => false,
    }
}

fn float_range(r: &mut Range<f32>, op: Op, value: &str) -> bool {
    // lazer parses a float; f32 here so results match to the last digits.
    match parse_float(value).and_then(|_| value.parse::<f32>().ok()) {
        Some(v) => {
            update_range_f32(r, op, v, 0.05);
            true
        }
        None => false,
    }
}

fn text_filter(slot: &mut Option<TextFilter>, op: Op, value: &str) -> bool {
    match op {
        Op::Eq | Op::Ne => {
            *slot = Some(TextFilter::new(value, op == Op::Ne));
            true
        }
        _ => false,
    }
}

/// lazer: FilterQueryParser.tryUpdateLengthRange. Accepts `h:m:s`, `1h2m3s` style and bare seconds.
fn update_length(range: &mut Range<f64>, op: Op, val: &str) -> bool {
    // (value text, scale in ms) parts in lazer's order: seconds, minutes, hours.
    let mut parts: Vec<(String, f64)> = Vec::new();
    let colon: Vec<&str> = val.split(':').collect();
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    if (colon.len() == 2 || colon.len() == 3) && colon.iter().all(|p| digits(p)) {
        parts.push((colon[colon.len() - 1].to_string(), 1000.0));
        parts.push((colon[colon.len() - 2].to_string(), 60000.0));
        if colon.len() == 3 {
            parts.push((colon[0].to_string(), 3600000.0));
        }
    } else if let Some(p) = unit_form(val) {
        parts = p;
    } else if parse_float(val).is_some() && val.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        parts.push((val.to_string(), 1000.0));
    } else {
        return false;
    }
    // Note: lazer's regex `^(?<seconds>\d+(\.\d+)?)$` needs digits on both sides of the point.
    let mut total = 0.0;
    let mut min_scale = 3_600_000.0f64;
    let n = parts.len();
    for (i, (text, scale)) in parts.iter().enumerate() {
        let Some(len) = parse_float(text) else { return false };
        if i != n - 1 && len >= 60.0 {
            return false;
        }
        if i != 0 && text.contains('.') {
            return false;
        }
        total += len * scale;
        min_scale = min_scale.min(*scale);
    }
    update_range_f64(range, op, total, min_scale / 2.0);
    true
}

/// Regex `^((?<hours>\d+(\.\d+)?)h)?((?<minutes>\d+(\.\d+)?)m)?((?<seconds>\d+(\.\d+)?)s)?$`, parts as
/// seconds, minutes, hours. Returns `None` for no match (an empty text matches the regex but has no parts, so the
/// caller's later forms get their turn).
fn unit_form(val: &str) -> Option<Vec<(String, f64)>> {
    let mut rest = val;
    let mut found: Vec<(String, f64)> = Vec::new();
    for (unit, scale) in [('h', 3_600_000.0), ('m', 60_000.0), ('s', 1000.0)] {
        if let Some(p) = rest.find(unit) {
            let num = &rest[..p];
            let ok = !num.is_empty()
                && num.chars().all(|c| c.is_ascii_digit() || c == '.')
                && num.matches('.').count() <= 1
                && !num.starts_with('.')
                && !num.ends_with('.');
            if !ok {
                return None;
            }
            found.push((num.to_string(), scale));
            rest = &rest[p + 1..];
        }
    }
    if !rest.is_empty() || found.is_empty() {
        return None;
    }
    found.reverse(); // seconds, minutes, hours
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stars(q: &str, s: f64) -> bool {
        parse(q).matches_numbers(Some(s), 100.0, 60000.0)
    }

    #[test]
    fn stars_operators() {
        assert!(stars("stars>5", 5.01) && !stars("stars>5", 5.0) && !stars("stars>5", 4.99));
        assert!(stars("stars>=5", 5.0) && !stars("stars>=5", 4.99));
        assert!(stars("stars<5", 4.99) && !stars("stars<5", 5.0));
        assert!(stars("stars<=5", 5.0) && !stars("stars<=5", 5.01));
        assert!(stars("stars=5", 5.0) && !stars("stars=5", 5.01));
        assert!(stars("stars!=5", 5.5) && !stars("stars!=5", 5.0));
        assert!(stars("sr:5.5", 5.5) && stars("star>5", 6.0));
        // floored to two decimals, as lazer does
        assert!(stars("stars<5", 4.999) && !stars("stars>5", 5.009));
        assert!(stars("stars>4 stars<6", 5.0) && !stars("stars>4 stars<6", 6.5));
    }

    #[test]
    fn bpm_tolerance_half() {
        let m = |q: &str, b: f64| parse(q).matches_numbers(Some(1.0), b, 0.0);
        assert!(m("bpm=180", 180.4) && !m("bpm=180", 180.5) && m("bpm=180", 179.6));
        assert!(m("bpm>200", 200.6) && !m("bpm>200", 200.5));
        assert!(m("bpm>=200", 199.6) && !m("bpm>=200", 199.5));
        assert!(m("bpm<200", 199.4) && !m("bpm<200", 199.5));
        assert!(m("bpm<=200", 200.4) && !m("bpm<=200", 200.5));
    }

    #[test]
    fn length_forms() {
        let m = |q: &str, ms: f64| parse(q).matches_numbers(Some(1.0), 1.0, ms);
        // `length>2:00` has tolerance 500 ms: strictly more than 120.5 s
        assert!(m("length>2:00", 121_000.0) && !m("length>2:00", 120_500.0));
        assert!(m("length<90", 89_000.0) && !m("length<90", 89_500.0));
        assert!(m("length=1m30s", 90_000.0) && m("length=1m30s", 90_400.0) && !m("length=1m30s", 91_000.0));
        assert!(m("length>=1:00:00", 3_600_000.0));
        // unit form `2m` has tolerance 30 s (minScale / 2): `<` means below 90 s
        assert!(m("length<2m", 89_000.0) && !m("length<2m", 91_000.0));
        assert!(m("length<=1.5m", 90_000.0));
        // not a length: stays as search text
        let c = parse("length>abc");
        assert!(!c.length.has_filter() && c.terms.len() == 1);
    }

    #[test]
    fn ar_cs_od_hp_ranges() {
        let c = parse("ar=9 cs>=4 od<8 hp!=5");
        assert!(c.needs_header());
        assert!(c.matches_header(9.0, 4.0, 7.0, 6.0));
        assert!(!c.matches_header(9.1, 4.0, 7.0, 6.0));
        assert!(!c.matches_header(9.0, 3.9, 7.0, 6.0));
        assert!(!c.matches_header(9.0, 4.0, 8.0, 6.0));
        assert!(!c.matches_header(9.0, 4.0, 7.0, 5.0));
        // float overload: >= is not inclusive at the bound after tolerance (min = v - 0.05, exclusive)
        let c = parse("ar>=9");
        assert!(c.matches_header(9.0, 0.0, 0.0, 0.0) && !c.matches_header(8.95, 0.0, 0.0, 0.0));
        assert!(parse("dr>6").hp.has_filter());
    }

    #[test]
    fn text_keys() {
        let c = parse("artist=camellia title=\"exit this\" mapper!=sotarks diff:insane");
        assert!(c.terms.is_empty());
        assert!(c.artist.as_ref().unwrap().matches("camellia"));
        assert!(c.artist.as_ref().unwrap().matches("dj camellia feat"));
        assert!(!c.artist.as_ref().unwrap().matches("other"));
        let t = c.title.as_ref().unwrap();
        assert!(t.matches("exit this earth's atomosphere") && !t.matches("exitthis"));
        assert!(c.creator.as_ref().unwrap().matches("someone") && !c.creator.as_ref().unwrap().matches("sotarks"));
        assert!(c.diff.as_ref().unwrap().matches("insane+"));
        // full phrase
        let c = parse("title=\"abc\"!");
        assert!(c.title.as_ref().unwrap().matches("abc") && !c.title.as_ref().unwrap().matches("abcd"));
        // < and > are not valid for text keys: stays in the text
        let c = parse("artist>x");
        assert!(c.artist.is_none() && c.terms.len() == 1);
    }

    #[test]
    fn plain_words_and_quotes() {
        let c = parse("  foo   bar ");
        assert_eq!(c.terms.len(), 2);
        let c = parse("\"two words\" x");
        assert_eq!(c.terms.len(), 2);
        assert!(c.terms.iter().any(|t| t.matches("a two words b")));
        assert_eq!(parse("12345").search_number, Some(12345));
        assert_eq!(parse("12345 a").search_number, None);
        let c = parse("stars>5 blue stars<7");
        assert_eq!(c.terms.len(), 1);
    }

    #[test]
    fn keys_without_data_are_stripped_and_reported() {
        let c = parse("blue status=ranked tag:x played=yes");
        assert_eq!(c.terms.len(), 1);
        assert_eq!(c.ignored, ["status", "tag", "played"]);
        assert!(IGNORED_KEYS.contains(&"source"));
    }

    #[test]
    fn isolated_phrase_needs_word_edges() {
        assert!(isolated("the red sun", "red"));
        assert!(!isolated("reddish", "red"));
        assert!(isolated("a-b", "b"));
    }
}
