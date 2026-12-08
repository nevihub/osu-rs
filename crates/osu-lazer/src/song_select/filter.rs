//! The carousel's matching and sorting filters, over an index built once per library.
//!
//! lazer: osu.Game/Screens/Select/BeatmapCarouselFilterMatching.cs BeatmapCarouselFilterMatching.CheckCriteriaMatch
//! lazer: osu.Game/Screens/Select/BeatmapCarouselFilterSorting.cs BeatmapCarouselFilterSorting
//! lazer: osu.Game/Utils/OrdinalSortByCaseStringComparer.cs
//!
//! Speed (82k difficulties, one keystroke): the searchable text of each set is folded once into one string
//! (`author \0 artist \0 artist unicode \0 title \0 title unicode \0 source \0 tags`), so a plain term is one `contains`
//! per set instead of seven per difficulty, and the difficulty names are folded once. Results are the same as lazer's per-field checks.

use super::criteria::{fold, fold_str, FilterCriteria, MatchMode, OptionalTextFilter, SortMode};
use super::data::SetInfo;
use std::cmp::Ordering;

/// Folded searchable text of one set and its difficulty names.
pub struct SetText {
    hay: String,
    /// `hay` and the folded difficulty names (each followed by `\0`): one search rejects a set whose metadata and difficulty names all miss
    all_hay: String,
    /// byte offsets in `hay` of the seven fields (`author` .. `tags`) and the end
    field_offsets: [u32; 8],
}

pub const FIELD_COUNT: usize = 7;

impl SetText {
    fn new(s: &SetInfo) -> SetText {
        let fields = [&s.creator, &s.artist, &s.artist_unicode, &s.title, &s.title_unicode, &s.source, &s.tags];
        let mut hay = String::new();
        let mut off = [0u32; 8];
        for (i, f) in fields.iter().enumerate() {
            off[i] = hay.len() as u32;
            hay.extend(f.chars().map(fold));
            hay.push('\0');
        }
        off[7] = hay.len() as u32;
        let mut all_hay = hay.clone();
        for d in &s.difficulties {
            all_hay.extend(d.name.chars().map(fold));
            all_hay.push('\0');
        }
        SetText { hay, all_hay, field_offsets: off }
    }

    /// The folded text of field `i` (without the separator).
    pub fn field(&self, i: usize) -> &str {
        &self.hay[self.field_offsets[i] as usize..self.field_offsets[i + 1] as usize - 1]
    }
}

/// A set of difficulties as bits over `diff_base[set] + difficulty`.
pub type Bits = Vec<u64>;

/// The search index of a library: folded text per set and per difficulty name, and the matches of recent search terms.
pub struct SearchIndex {
    pub sets: Vec<SetText>,
    /// folded difficulty names, `diff_base[set] + difficulty`
    diff_names: Vec<String>,
    /// folded `BeatmapMetadata.Author.Username` of each difficulty (what the `creator=` filter reads), same indexing
    diff_authors: Vec<String>,
    pub diff_base: Vec<u32>,
    /// term (folded, `Substring` mode, not excluding) -> difficulties it matches. Typing extends the term, and a match of the longer
    /// term is a match of every prefix, so a keystroke only looks at what the previous prefix matched.
    cache: std::collections::HashMap<String, std::rc::Rc<Bits>>,
    cache_order: std::collections::VecDeque<String>,
}

const CACHE_LIMIT: usize = 24;

fn bit(bits: &[u64], i: usize) -> bool {
    bits[i >> 6] >> (i & 63) & 1 != 0
}

fn set_bit(bits: &mut [u64], i: usize) {
    bits[i >> 6] |= 1 << (i & 63);
}

impl SearchIndex {
    pub fn new(sets: &[SetInfo]) -> SearchIndex {
        let mut diff_names = Vec::new();
        let mut diff_authors = Vec::new();
        let mut diff_base = Vec::with_capacity(sets.len() + 1);
        for s in sets {
            diff_base.push(diff_names.len() as u32);
            for d in &s.difficulties {
                diff_names.push(fold_str(&d.name));
                diff_authors.push(fold_str(d.author_of(s)));
            }
        }
        diff_base.push(diff_names.len() as u32);
        SearchIndex {
            sets: sets.iter().map(SetText::new).collect(),
            diff_names,
            diff_authors,
            diff_base,
            cache: Default::default(),
            cache_order: Default::default(),
        }
    }

    fn diff_author(&self, set: usize, diff: usize) -> &str {
        &self.diff_authors[self.diff_base[set] as usize + diff]
    }

    pub fn diff_name(&self, set: usize, diff: usize) -> &str {
        &self.diff_names[self.diff_base[set] as usize + diff]
    }

    pub fn clear_cache(&mut self) {
        self.cache.clear();
        self.cache_order.clear();
    }

    /// The number of difficulties (the bit count of a [`Bits`]).
    pub fn diff_count(&self) -> usize {
        self.diff_names.len()
    }

    pub fn words(&self) -> usize {
        self.diff_names.len().div_ceil(64)
    }

    /// The difficulties `f` matches as a search term (`BeatmapInfo.Match` for one term: the difficulty name or the metadata).
    pub fn term_bits(&mut self, f: &OptionalTextFilter) -> std::rc::Rc<Bits> {
        let cacheable = f.match_mode() == MatchMode::Substring && !f.exclude_term;
        if cacheable && let Some(hit) = self.cache.get(f.folded_term()) {
            return hit.clone();
        }
        let mut out = vec![0u64; self.words()];
        let n_sets = self.sets.len();
        if cacheable {
            let finder = memchr::memmem::Finder::new(f.folded_term().as_bytes());
            // the longest cached prefix of the term bounds what can match
            let term = f.folded_term();
            let prefix = (1..term.len()).rev().filter(|&l| term.is_char_boundary(l)).find_map(|l| self.cache.get(&term[..l]).cloned());
            match prefix {
                Some(cand) => {
                    let mut cur_set = 0usize;
                    let mut cur_match = false;
                    let mut cur_end = 0usize; // first flat index after `cur_set`
                    let mut cur_valid = false;
                    for (w, &word) in cand.iter().enumerate() {
                        let mut bits = word;
                        while bits != 0 {
                            let i = w * 64 + bits.trailing_zeros() as usize;
                            bits &= bits - 1;
                            if !cur_valid || i >= cur_end {
                                // advance to the set that holds `i`
                                while self.diff_base[cur_set + 1] as usize <= i {
                                    cur_set += 1;
                                }
                                cur_end = self.diff_base[cur_set + 1] as usize;
                                cur_match = finder.find(self.sets[cur_set].hay.as_bytes()).is_some();
                                cur_valid = true;
                            }
                            if cur_match || finder.find(self.diff_names[i].as_bytes()).is_some() {
                                set_bit(&mut out, i);
                            }
                        }
                    }
                }
                None => {
                    for si in 0..n_sets {
                        let (a, b) = (self.diff_base[si] as usize, self.diff_base[si + 1] as usize);
                        if finder.find(self.sets[si].all_hay.as_bytes()).is_none() {
                            continue;
                        }
                        if finder.find(self.sets[si].hay.as_bytes()).is_some() {
                            for i in a..b {
                                set_bit(&mut out, i);
                            }
                        } else {
                            for (i, name) in self.diff_names.iter().enumerate().take(b).skip(a) {
                                if finder.find(name.as_bytes()).is_some() {
                                    set_bit(&mut out, i);
                                }
                            }
                        }
                    }
                }
            }
        } else {
            // a phrase match is also a substring match: only those candidates need the phrase check
            let candidates = if f.exclude_term { None } else { Some(self.term_bits(&f.as_substring())) };
            for si in 0..n_sets {
                let (a, b) = (self.diff_base[si] as usize, self.diff_base[si + 1] as usize);
                for i in a..b {
                    if candidates.as_ref().is_some_and(|c| !bit(c, i)) {
                        continue;
                    }
                    let t = Texts { set: &self.sets[si], diff_name: &self.diff_names[i], diff_author: &self.diff_authors[i] };
                    if f.matches_folded(t.diff_name) || t.metadata_matches(f) {
                        set_bit(&mut out, i);
                    }
                }
            }
        }
        let rc = std::rc::Rc::new(out);
        if cacheable {
            let key = f.folded_term().to_string();
            self.cache.insert(key.clone(), rc.clone());
            self.cache_order.push_back(key);
            while self.cache_order.len() > CACHE_LIMIT {
                if let Some(old) = self.cache_order.pop_front() {
                    self.cache.remove(&old);
                }
            }
        }
        rc
    }

    /// Difficulties matching every search term (all bits set when there are none).
    pub fn terms_bits(&mut self, terms: &[OptionalTextFilter]) -> Bits {
        let mut acc: Option<Bits> = None;
        for t in terms {
            let b = self.term_bits(t);
            match &mut acc {
                None => acc = Some((*b).clone()),
                Some(a) => a.iter_mut().zip(b.iter()).for_each(|(x, y)| *x &= *y),
            }
        }
        acc.unwrap_or_else(|| vec![u64::MAX; self.words()])
    }

    /// Whether difficulty `flat` is in `bits`.
    pub fn has(bits: &[u64], flat: usize) -> bool {
        bit(bits, flat)
    }
}

/// What a text filter needs to see of a difficulty.
struct Texts<'a> {
    set: &'a SetText,
    diff_name: &'a str,
    diff_author: &'a str,
}

impl Texts<'_> {
    /// lazer: BeatmapMetadataInfoExtensions.Match(metadata, filter) (the seven fields)
    fn metadata_matches(&self, f: &OptionalTextFilter) -> bool {
        if f.match_mode() == MatchMode::Substring && !f.exclude_term {
            return self.set.hay.contains(f.folded_term());
        }
        (0..FIELD_COUNT).any(|i| f.matches_folded(self.set.field(i)))
    }
}

/// lazer: BeatmapInfoExtensions.Match(beatmapInfo, filters): every term must match the difficulty name or the metadata.
fn match_terms(terms: &[OptionalTextFilter], t: &Texts) -> bool {
    terms.iter().all(|f| f.matches_folded(t.diff_name) || t.metadata_matches(f))
}

/// lazer: osu.Game/Beatmaps/BeatmapInfoExtensions.cs `BeatmapInfoExtensions.AllowGameplayWithRuleset` (ruleset ids are `OnlineID`s, 0 = osu!;
/// the equal-`ShortName` test is an equal-id test for the four built-in rulesets).
///
/// Conversion only goes from an osu! map to another ruleset, so with `ruleset` = 0 (the only one this client has) the flag changes nothing.
pub fn allow_gameplay_with_ruleset(beatmap_ruleset: i32, ruleset: i32, allow_conversion: bool) -> bool {
    if beatmap_ruleset == ruleset {
        return true;
    }
    allow_conversion && beatmap_ruleset == 0 && ruleset != 0
}

/// lazer: BeatmapCarouselFilterMatching.CheckCriteriaMatch. `ruleset` is `criteria.Ruleset` (osu!standard here).
///
/// `terms_checked`: the search terms were already matched through [`SearchIndex::terms_bits`] (the numeric id fallback needs `false`).
pub fn check_criteria_match(index: &SearchIndex, sets: &[SetInfo], set: usize, diff: usize, criteria: &FilterCriteria, ruleset: i32, terms_checked: bool) -> bool {
    let s = &sets[set];
    let d = &s.difficulties[diff];
    // criteria.Ruleset == null || beatmap.AllowGameplayWithRuleset(criteria.Ruleset, criteria.AllowConvertedBeatmaps)
    let mut matched = allow_gameplay_with_ruleset(d.ruleset, ruleset, criteria.allow_converted_beatmaps);
    if let Some(sel) = criteria.selected_beatmap_set {
        // only check ruleset equality or convertability for selected beatmap
        return s.id == sel && matched;
    }
    if !matched {
        return false;
    }
    let texts = Texts { set: &index.sets[set], diff_name: index.diff_name(set, diff), diff_author: index.diff_author(set, diff) };
    if !criteria.search_terms.is_empty() && !terms_checked {
        matched = match_terms(&criteria.search_terms, &texts);
        // if a match wasn't found via text matching of terms, do a second catch-all check matching against online IDs.
        if !matched && let Some(n) = criteria.search_number {
            matched = d.online_id == n || s.online_id == n;
        }
    }
    if !matched {
        return false;
    }
    let star = (d.star_rating * 100.0).floor() / 100.0; // FloorToDecimalDigits(2)
    matched &= !criteria.star_difficulty.has_filter() || criteria.star_difficulty.is_in_range(star);
    // lazer: BeatmapCarouselFilterMatching.cs BeatmapCarouselFilterMatching.CheckCriteriaMatch
    matched &= !criteria.user_star_difficulty.has_filter() || criteria.user_star_difficulty.is_in_range(d.star_rating);
    matched &= !criteria.approach_rate.has_filter() || criteria.approach_rate.is_in_range(d.approach_rate);
    matched &= !criteria.drain_rate.has_filter() || criteria.drain_rate.is_in_range(d.drain_rate);
    matched &= !criteria.circle_size.has_filter() || criteria.circle_size.is_in_range(d.circle_size);
    matched &= !criteria.overall_difficulty.has_filter() || criteria.overall_difficulty.is_in_range(d.overall_difficulty);
    matched &= !criteria.length.has_filter() || criteria.length.is_in_range(d.length_ms);
    matched &= !criteria.last_played.has_filter() || criteria.last_played.is_in_range(d.last_played_ms.unwrap_or(super::query_dates::DATE_MIN));
    matched &= !criteria.date_ranked.has_filter() || s.date_ranked_ms.is_some_and(|v| criteria.date_ranked.is_in_range(v));
    matched &= !criteria.date_submitted.has_filter() || s.date_submitted_ms.is_some_and(|v| criteria.date_submitted.is_in_range(v));
    matched &= !criteria.bpm.has_filter() || criteria.bpm.is_in_range(d.bpm);
    matched &= !criteria.beat_divisor.has_filter() || criteria.beat_divisor.is_in_range(d.beat_divisor);
    // shortcut: the set's status stands for the difficulty's `Status` (lazer stores one per difficulty; equal after import), upgrade with per-difficulty data
    matched &= criteria.online_status.is_in_range(s.status);
    if !matched {
        return false;
    }
    if criteria.creator.has_filter() {
        matched &= criteria.creator.matches_folded(texts.diff_author);
    }
    if criteria.artist.has_filter() {
        let (a, au) = (criteria.artist.matches_folded(texts.set.field(1)), criteria.artist.matches_folded(texts.set.field(2)));
        matched &= if criteria.artist.exclude_term { a && au } else { a || au };
    }
    if criteria.title.has_filter() {
        let (a, au) = (criteria.title.matches_folded(texts.set.field(3)), criteria.title.matches_folded(texts.set.field(4)));
        matched &= if criteria.title.exclude_term { a && au } else { a || au };
    }
    matched &= !criteria.difficulty_name.has_filter() || criteria.difficulty_name.matches_folded(texts.diff_name);
    matched &= !criteria.source.has_filter() || criteria.source.matches_folded(texts.set.field(5));
    for tag_filter in &criteria.user_tags {
        if tag_filter.exclude_term {
            // every user tag must pass an excluding filter
            for tag in &s.user_tags {
                matched &= tag_filter.matches(tag);
            }
        } else {
            let any = s.user_tags.iter().any(|t| tag_filter.matches(t));
            matched &= any;
        }
    }
    if matched && let Some(hashes) = &criteria.collection_md5 {
        matched &= hashes.contains(&d.md5);
    }
    matched
}

/// `StringComparer.OrdinalIgnoreCase` on UTF-16 code units of the upper-cased text.
fn units(s: &str, folded: bool) -> impl Iterator<Item = u16> + '_ {
    s.chars().flat_map(move |c| {
        let c = if folded { fold(c) } else { c };
        let mut buf = [0u16; 2];
        let n = c.encode_utf16(&mut buf).len();
        let [a, b] = buf;
        [a, b].into_iter().take(n)
    })
}

fn cmp_units(a: impl Iterator<Item = u16>, b: impl Iterator<Item = u16>) -> Ordering {
    a.cmp(b)
}

/// lazer: OrdinalSortByCaseStringComparer.Compare
pub fn ordinal_sort_by_case(a: &str, b: &str) -> Ordering {
    let r = cmp_units(units(a, true), units(b, true));
    if r != Ordering::Equal {
        return r;
    }
    // negative of the ordinal compare, to place lowercase letters before uppercase
    cmp_units(units(a, false), units(b, false)).reverse()
}

/// lazer: BeatmapCarouselFilterGrouping.ShouldGroupBeatmapsTogether
pub fn should_group_beatmaps_together(criteria: &FilterCriteria) -> bool {
    use super::criteria::GroupMode;
    if criteria.sort == SortMode::Difficulty || criteria.group == GroupMode::Difficulty {
        return false;
    }
    if criteria.sort == SortMode::LastPlayed && criteria.group == GroupMode::LastPlayed {
        return false;
    }
    if criteria.group == GroupMode::RankAchieved {
        return false;
    }
    true
}

fn cmp_opt<T: Ord>(a: Option<T>, b: Option<T>) -> Ordering {
    // Nullable.Compare: null sorts before any value
    a.cmp(&b)
}

fn aggregate_max(s: &SetInfo, f: impl Fn(&super::data::DifficultyInfo) -> f64) -> Option<f64> {
    s.difficulties.iter().filter(|d| !d.hidden).map(f).fold(None, |m, v| Some(m.map_or(v, |m: f64| if v > m { v } else { m })))
}

fn compare_aggregate(a: &SetInfo, b: &SetInfo, f: impl Fn(&super::data::DifficultyInfo) -> f64 + Copy) -> Ordering {
    match (aggregate_max(a, f), aggregate_max(b, f)) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some(x), Some(y)) => x.partial_cmp(&y).unwrap_or(Ordering::Equal),
    }
}

/// lazer: BeatmapCarouselFilterSorting.compare (the part that orders two beatmaps of different sets, or any two when `aggregate` is false)
pub fn compare_beatmaps(sa: &SetInfo, da: usize, sb: &SetInfo, db: usize, sort: SortMode, aggregate: bool) -> Ordering {
    let (a, b) = (&sa.difficulties[da], &sb.difficulties[db]);
    let title = |x: &SetInfo, y: &SetInfo| ordinal_sort_by_case(&x.title, &y.title);
    let mut c = match sort {
        SortMode::Artist => {
            let c = ordinal_sort_by_case(&sa.artist, &sb.artist);
            if c == Ordering::Equal { title(sa, sb) } else { c }
        }
        SortMode::Title => title(sa, sb),
        SortMode::Author => ordinal_sort_by_case(&sa.creator, &sb.creator),
        SortMode::Source => ordinal_sort_by_case(&sa.source, &sb.source),
        SortMode::Difficulty => a.star_rating.partial_cmp(&b.star_rating).unwrap_or(Ordering::Equal),
        SortMode::DateAdded => sb.date_added_ms.cmp(&sa.date_added_ms),
        SortMode::DateRanked => cmp_opt(sb.date_ranked_ms, sa.date_ranked_ms),
        SortMode::DateSubmitted => cmp_opt(sb.date_submitted_ms, sa.date_submitted_ms),
        SortMode::LastPlayed => {
            if aggregate {
                compare_aggregate(sb, sa, |d| d.last_played_ms.map_or(i64::MIN / 1000, |v| v / 1000) as f64)
            } else {
                cmp_opt(b.last_played_ms, a.last_played_ms)
            }
        }
        SortMode::Bpm => {
            if aggregate { compare_aggregate(sa, sb, |d| d.bpm) } else { a.bpm.partial_cmp(&b.bpm).unwrap_or(Ordering::Equal) }
        }
        SortMode::Length => {
            if aggregate { compare_aggregate(sa, sb, |d| d.length_ms) } else { a.length_ms.partial_cmp(&b.length_ms).unwrap_or(Ordering::Equal) }
        }
    };
    // If the initial sort could not differentiate, attempt to use Title then DateAdded to order sets in a stable fashion.
    if c == Ordering::Equal {
        c = title(sa, sb);
    }
    if c == Ordering::Equal {
        c = sb.date_added_ms.cmp(&sa.date_added_ms);
    }
    // If both failed to break the tie, fallback to our internal GUID for stability.
    if c == Ordering::Equal {
        c = sb.id.cmp(&sa.id);
    }
    c
}

/// lazer: BeatmapCarouselFilterSorting.compareDifficulty: ruleset, then star rating (stable for equal ones)
pub fn compare_difficulty(a: &super::data::DifficultyInfo, b: &super::data::DifficultyInfo) -> Ordering {
    a.ruleset.cmp(&b.ruleset).then(a.star_rating.partial_cmp(&b.star_rating).unwrap_or(Ordering::Equal))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sort_by_case_puts_lowercase_first_on_ties() {
        assert_eq!(ordinal_sort_by_case("abc", "ABD"), Ordering::Less);
        assert_eq!(ordinal_sort_by_case("abc", "ABC"), Ordering::Less);
        assert_eq!(ordinal_sort_by_case("ABC", "abc"), Ordering::Greater);
        assert_eq!(ordinal_sort_by_case("a", "ab"), Ordering::Less);
    }

    #[test]
    fn utf16_order_not_code_point_order() {
        // U+FF61 (BMP, 0xFF61) sorts after U+10000 (surrogates 0xD800..) in UTF-16, before it in code points
        assert_eq!(ordinal_sort_by_case("\u{FF61}", "\u{10000}"), Ordering::Greater);
    }
}
