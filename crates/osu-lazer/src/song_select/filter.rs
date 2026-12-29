//! The carousel's matching and sorting filters, over an index built once per library.
//!
//! lazer: osu.Game/Screens/Select/BeatmapCarouselFilterMatching.cs BeatmapCarouselFilterMatching.CheckCriteriaMatch
//! lazer: osu.Game/Screens/Select/BeatmapCarouselFilterSorting.cs BeatmapCarouselFilterSorting
//! lazer: osu.Game/Utils/OrdinalSortByCaseStringComparer.cs
//!
//! Metadata and difficulty names share a NUL-separated buffer. A plain term can
//! scan that buffer directly or narrow down the results of a cached prefix.

use super::criteria::{fold, fold_str, FilterCriteria, MatchMode, OptionalTextFilter, SortMode};
use super::data::SetInfo;
use osu_core::SongSet;
use std::cmp::Ordering;

pub const FIELD_COUNT: usize = 7;

/// The folded text of a run of sets in a few big blocks: a play lets the index go, and big blocks go back to the system whole
/// where many small ones would leave the heap full of holes.
#[derive(Default)]
struct Part {
    /// per set its seven fields (`author` .. `tags`), then its difficulty names, each followed by `\0`
    text: String,
    /// per set, where its seven fields start in `text` and where the last one ends
    fields: Vec<[u32; FIELD_COUNT + 1]>,
    /// where every difficulty's name ends in `text`
    names: Vec<u32>,
    /// folded `BeatmapMetadata.Author.Username` of the difficulties that have their own (what the `creator=` filter reads), by
    /// place in `names`; the rest have the set's, the first field
    authors: Vec<(u32, String)>,
}

impl Part {
    fn new<S: std::ops::Deref<Target = SongSet>>(sets: &[S]) -> Part {
        fn fields(s: &SongSet) -> [&osu_core::Text; FIELD_COUNT] {
            [&s.creator, &s.artist, &s.artist_unicode, &s.title, &s.title_unicode, &s.song_source, &s.tags]
        }
        let len = |s: &S| fields(s).iter().map(|f| f.len() + 1).sum::<usize>() + s.difficulties.iter().map(|d| d.name.len() + 1).sum::<usize>();
        let mut p = Part {
            text: String::with_capacity(sets.iter().map(len).sum()),
            fields: Vec::with_capacity(sets.len()),
            names: Vec::with_capacity(sets.iter().map(|s| s.difficulties.len()).sum()),
            authors: Vec::new(),
        };
        for s in sets {
            let mut starts = [0; FIELD_COUNT + 1];
            for (i, f) in fields(s).iter().enumerate() {
                starts[i] = p.text.len() as u32;
                p.text.extend(f.chars().map(fold));
                p.text.push('\0');
            }
            starts[FIELD_COUNT] = p.text.len() as u32;
            p.fields.push(starts);
            for d in s.difficulties.iter() {
                if !d.rare().author.is_empty() {
                    p.authors.push((p.names.len() as u32, fold_str(&d.rare().author)));
                }
                p.text.extend(d.name.chars().map(fold));
                p.names.push(p.text.len() as u32);
                p.text.push('\0');
            }
        }
        p
    }

    /// A nonempty term without a NUL cannot cross the separator between fields.
    /// A metadata match covers its whole set. A name match covers just one difficulty.
    fn find_term(&self, finder: &memchr::memmem::Finder<'_>, base: &[u32], out: &mut [u64]) {
        let text = self.text.as_bytes();
        let (mut from, mut set) = (0, 0);
        while let Some(hit) = finder.find(&text[from..]) {
            let at = from + hit;
            while set + 1 < self.fields.len() && self.fields[set + 1][0] as usize <= at {
                set += 1;
            }
            let first = base[set] as usize;
            let end = base[set + 1] as usize;
            if at < self.fields[set][FIELD_COUNT] as usize {
                for i in first..end {
                    set_bit(out, i);
                }
                from = self.fields.get(set + 1).map_or(text.len(), |fields| fields[0] as usize);
            } else {
                // Name ends are local to this part. Bits are global to all parts.
                let offset = base[0] as usize;
                let names = &self.names[first - offset..end - offset];
                let row = names.partition_point(|&pos| pos as usize <= at);
                set_bit(out, first + row);
                from = names[row] as usize + 1;
            }
        }
    }
}

/// Folded searchable text of one set and its difficulty names.
#[derive(Clone, Copy)]
struct SetText<'a> {
    part: &'a Part,
    fields: &'a [u32; FIELD_COUNT + 1],
    /// the first difficulty of the set in `Part::names`
    first: usize,
}

impl<'a> SetText<'a> {
    fn cut(&self, from: usize, to: usize) -> &'a str {
        &self.part.text[from..to]
    }

    /// The seven fields, each followed by `\0`: a plain term is one `contains` in it.
    fn hay(&self) -> &'a str {
        self.cut(self.fields[0] as usize, self.fields[FIELD_COUNT] as usize)
    }

    fn diff_name(&self, diff: usize) -> &'a str {
        let from = if diff == 0 { self.fields[FIELD_COUNT] } else { self.part.names[self.first + diff - 1] + 1 };
        self.cut(from as usize, self.part.names[self.first + diff] as usize)
    }

    fn diff_author(&self, diff: usize) -> &'a str {
        let own = self.part.authors.binary_search_by_key(&((self.first + diff) as u32), |(at, _)| *at);
        own.map_or_else(|_| self.field(0), |i| &self.part.authors[i].1)
    }

    /// The folded text of field `i` (without the separator).
    fn field(&self, i: usize) -> &'a str {
        self.cut(self.fields[i] as usize, self.fields[i + 1] as usize - 1)
    }
}

/// A set of difficulties as bits over `diff_base[set] + difficulty`.
pub type Bits = Vec<u64>;

/// The search index of a library: folded text per set and per difficulty name, and the matches of recent search terms.
pub struct SearchIndex {
    parts: Vec<Part>,
    /// how many sets each part holds (the last one may hold fewer)
    part_sets: usize,
    pub diff_base: Vec<u32>,
    /// term (folded, `Substring` mode, not excluding) -> difficulties it matches. Typing extends the term, and a match of the longer
    /// term is a match of every prefix, so a selective prefix can narrow the next search.
    cache: std::collections::HashMap<String, std::sync::Arc<Bits>>,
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
    pub fn new<S: std::ops::Deref<Target = SongSet> + Sync>(sets: &[S]) -> SearchIndex {
        // Folding a big library's text takes a while on one core, with the window waiting: a thread for every part of the sets.
        let threads = if sets.len() < 1000 { 1 } else { std::thread::available_parallelism().map_or(1, |n| n.get().min(8)) };
        let part_sets = sets.len().div_ceil(threads).max(1);
        let parts = std::thread::scope(|scope| {
            let parts: Vec<_> = sets.chunks(part_sets).map(|part| scope.spawn(|| Part::new(part))).collect();
            parts.into_iter().map(|part| part.join().expect("fold the search text")).collect()
        });
        let mut diff_base = Vec::with_capacity(sets.len() + 1);
        diff_base.push(0);
        let mut end = 0;
        diff_base.extend(sets.iter().map(|s| {
            end += s.difficulties.len() as u32;
            end
        }));
        SearchIndex { parts, part_sets, diff_base, cache: Default::default(), cache_order: Default::default() }
    }

    fn set(&self, set: usize) -> SetText<'_> {
        let (part, at) = (&self.parts[set / self.part_sets], set % self.part_sets);
        let base = self.diff_base[set - at];
        SetText { part, fields: &part.fields[at], first: (self.diff_base[set] - base) as usize }
    }

    pub fn clear_cache(&mut self) {
        self.cache.clear();
        self.cache_order.clear();
    }

    pub fn words(&self) -> usize {
        (self.diff_base[self.diff_base.len() - 1] as usize).div_ceil(64)
    }

    /// The difficulties `f` matches as a search term (`BeatmapInfo.Match` for one term: the difficulty name or the metadata).
    pub fn term_bits(&mut self, f: &OptionalTextFilter) -> std::sync::Arc<Bits> {
        let cacheable = f.match_mode() == MatchMode::Substring && !f.exclude_term;
        if cacheable && let Some(hit) = self.cache.get(f.folded_term()) {
            return hit.clone();
        }
        let mut out = vec![0u64; self.words()];
        let n_sets = self.diff_base.len() - 1;
        if cacheable {
            let finder = memchr::memmem::Finder::new(f.folded_term().as_bytes());
            // the longest cached prefix of the term bounds what can match
            let term = f.folded_term();
            let prefix = (1..term.len()).rev().filter(|&l| term.is_char_boundary(l)).find_map(|l| self.cache.get(&term[..l]).cloned());
            // A very broad prefix costs more to revisit one difficulty at a time
            // than scanning the contiguous text. Either path produces the same bits.
            let plain = !term.is_empty() && !term.contains('\0');
            let prefix = prefix.filter(|hits| !plain || hits.iter().map(|w| w.count_ones()).sum::<u32>() <= self.diff_base[n_sets] / 2);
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
                                cur_match = finder.find(self.set(cur_set).hay().as_bytes()).is_some();
                                cur_valid = true;
                            }
                            if cur_match || finder.find(self.set(cur_set).diff_name(i - self.diff_base[cur_set] as usize).as_bytes()).is_some() {
                                set_bit(&mut out, i);
                            }
                        }
                    }
                }
                None if plain => {
                    for (p, part) in self.parts.iter().enumerate() {
                        part.find_term(&finder, &self.diff_base[p * self.part_sets..], &mut out);
                    }
                }
                None => {
                    // Empty terms and literal NULs need the original field boundaries.
                    for si in 0..n_sets {
                        let (a, b) = (self.diff_base[si] as usize, self.diff_base[si + 1] as usize);
                        let set = self.set(si);
                        let in_hay = finder.find(set.hay().as_bytes()).is_some();
                        for i in a..b {
                            if in_hay || finder.find(set.diff_name(i - a).as_bytes()).is_some() {
                                set_bit(&mut out, i);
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
                    let set = self.set(si);
                    let t = Texts { set, diff_name: set.diff_name(i - a), diff_author: set.diff_author(i - a) };
                    if f.matches_folded(t.diff_name) || t.metadata_matches(f) {
                        set_bit(&mut out, i);
                    }
                }
            }
        }
        let rc = std::sync::Arc::new(out);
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
    set: SetText<'a>,
    diff_name: &'a str,
    diff_author: &'a str,
}

impl Texts<'_> {
    /// lazer: BeatmapMetadataInfoExtensions.Match(metadata, filter) (the seven fields)
    fn metadata_matches(&self, f: &OptionalTextFilter) -> bool {
        if f.match_mode() == MatchMode::Substring && !f.exclude_term {
            return self.set.hay().contains(f.folded_term());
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
/// `stars` is the difficulty's `StarRating`. `terms_checked`: the search terms were already matched through [`SearchIndex::terms_bits`] (the numeric id fallback needs `false`).
#[allow(clippy::too_many_arguments)] // `CheckCriteriaMatch`'s inputs, with the beatmap as its place and stars
pub fn check_criteria_match(index: &SearchIndex, sets: &[SetInfo], set: usize, diff: usize, stars: f64, criteria: &FilterCriteria, ruleset: i32, terms_checked: bool) -> bool {
    let s = &sets[set];
    let d = &s.difficulties[diff];
    // criteria.Ruleset == null || beatmap.AllowGameplayWithRuleset(criteria.Ruleset, criteria.AllowConvertedBeatmaps)
    let mut matched = allow_gameplay_with_ruleset(d.rare().ruleset, ruleset, criteria.allow_converted_beatmaps);
    if let Some(sel) = criteria.selected_beatmap_set {
        // only check ruleset equality or convertability for selected beatmap
        return s.id == sel && matched;
    }
    if !matched {
        return false;
    }
    let text = index.set(set);
    let texts = Texts { set: text, diff_name: text.diff_name(diff), diff_author: text.diff_author(diff) };
    if !criteria.search_terms.is_empty() && !terms_checked {
        matched = match_terms(&criteria.search_terms, &texts);
        // if a match wasn't found via text matching of terms, do a second catch-all check matching against online IDs.
        if !matched && let Some(n) = criteria.search_number {
            matched = d.rare().online_id == n || s.online() == n;
        }
    }
    if !matched {
        return false;
    }
    let star = (stars * 100.0).floor() / 100.0; // FloorToDecimalDigits(2)
    matched &= !criteria.star_difficulty.has_filter() || criteria.star_difficulty.is_in_range(star);
    // lazer: BeatmapCarouselFilterMatching.cs BeatmapCarouselFilterMatching.CheckCriteriaMatch
    matched &= !criteria.user_star_difficulty.has_filter() || criteria.user_star_difficulty.is_in_range(stars);
    matched &= !criteria.approach_rate.has_filter() || criteria.approach_rate.is_in_range(d.approach_rate);
    matched &= !criteria.drain_rate.has_filter() || criteria.drain_rate.is_in_range(d.drain_rate);
    matched &= !criteria.circle_size.has_filter() || criteria.circle_size.is_in_range(d.circle_size);
    matched &= !criteria.overall_difficulty.has_filter() || criteria.overall_difficulty.is_in_range(d.overall_difficulty);
    matched &= !criteria.length.has_filter() || criteria.length.is_in_range(d.length_ms);
    matched &= !criteria.last_played.has_filter() || criteria.last_played.is_in_range(d.last_played_ms.unwrap_or(super::query_dates::DATE_MIN));
    matched &= !criteria.date_ranked.has_filter() || s.dates().ranked_ms.is_some_and(|v| criteria.date_ranked.is_in_range(v));
    matched &= !criteria.date_submitted.has_filter() || s.dates().submitted_ms.is_some_and(|v| criteria.date_submitted.is_in_range(v));
    matched &= !criteria.bpm.has_filter() || criteria.bpm.is_in_range(d.bpm);
    matched &= !criteria.beat_divisor.has_filter() || criteria.beat_divisor.is_in_range(d.rare().beat_divisor);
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
        matched &= d.md5.as_ref().is_some_and(|m| m.with_str(|m| hashes.contains(m)));
    }
    matched
}

/// `StringComparer.OrdinalIgnoreCase` on UTF-16 code units of the upper-cased text.
fn folded_units(s: &str) -> impl Iterator<Item = u16> + '_ {
    s.chars().flat_map(move |c| {
        let c = fold(c);
        let mut buf = [0u16; 2];
        let n = c.encode_utf16(&mut buf).len();
        let [a, b] = buf;
        [a, b].into_iter().take(n)
    })
}

/// lazer: OrdinalSortByCaseStringComparer.Compare
pub fn ordinal_sort_by_case(a: &str, b: &str) -> Ordering {
    // Equal UTF-8 prefixes need no folding. Each differing ASCII byte is one UTF-16
    // unit. For a difference inside a multibyte character, restart at its first byte:
    // Unicode folding can map a non-ASCII character onto an ASCII one.
    for (i, (x, y)) in a.bytes().zip(b.bytes()).enumerate() {
        if x == y {
            continue;
        }
        if !x.is_ascii() || !y.is_ascii() {
            let start = a.floor_char_boundary(i);
            return folded_units(&a[start..]).cmp(folded_units(&b[start..]))
                .then_with(|| b.encode_utf16().cmp(a.encode_utf16()));
        }
        let order = x.to_ascii_uppercase().cmp(&y.to_ascii_uppercase());
        if order != Ordering::Equal {
            return order;
        }
    }
    // With only ASCII case differences, reverse byte order is reverse ordinal order.
    a.len().cmp(&b.len()).then_with(|| b.cmp(a))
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
    s.difficulties.iter().filter(|d| !d.rare().hidden).map(f).fold(None, |m, v| Some(m.map_or(v, |m: f64| if v > m { v } else { m })))
}

fn aggregate_key(set: &SetInfo, sort: SortMode) -> Option<f64> {
    match sort {
        SortMode::Bpm => aggregate_max(set, |d| d.bpm),
        SortMode::Length => aggregate_max(set, |d| d.length_ms),
        SortMode::LastPlayed => aggregate_max(set, |d| d.last_played_ms.map_or(i64::MIN / 1000, |v| v / 1000) as f64),
        _ => None,
    }
}

fn compare_keys(a: Option<f64>, b: Option<f64>, sort: SortMode) -> Ordering {
    let order = a.partial_cmp(&b).unwrap_or(Ordering::Equal);
    if sort == SortMode::LastPlayed { order.reverse() } else { order }
}

// The maximum over visible difficulties is constant throughout a set sort. Compute
// it once per set rather than walking both sets on every comparison.
pub(super) fn sort_sets(sets: &[SetInfo], order: &mut [u32], sort: SortMode) {
    if matches!(sort, SortMode::Bpm | SortMode::Length | SortMode::LastPlayed) {
        let keys: Vec<_> = sets.iter().map(|s| aggregate_key(s, sort)).collect();
        order.sort_by(|&a, &b| {
            compare_keys(keys[a as usize], keys[b as usize], sort)
                .then_with(|| break_tie(&sets[a as usize], &sets[b as usize]))
        });
    } else {
        order.sort_by(|&a, &b| compare_beatmaps(&sets[a as usize], 0, &sets[b as usize], 0, (0.0, 0.0), sort, true));
    }
}

fn break_tie(a: &SetInfo, b: &SetInfo) -> Ordering {
    ordinal_sort_by_case(&a.title, &b.title)
        .then_with(|| b.date_added().cmp(&a.date_added()))
        .then_with(|| b.id.cmp(&a.id))
}

/// lazer: BeatmapCarouselFilterSorting.compare (the part that orders two beatmaps of different sets, or any two when `aggregate` is false)
/// `stars` are their `StarRating`s.
pub fn compare_beatmaps(sa: &SetInfo, da: usize, sb: &SetInfo, db: usize, stars: (f64, f64), sort: SortMode, aggregate: bool) -> Ordering {
    let (a, b) = (&sa.difficulties[da], &sb.difficulties[db]);
    let primary = match sort {
        SortMode::Artist => ordinal_sort_by_case(&sa.artist, &sb.artist),
        SortMode::Title => Ordering::Equal,
        SortMode::Author => ordinal_sort_by_case(&sa.creator, &sb.creator),
        SortMode::Source => ordinal_sort_by_case(&sa.song_source, &sb.song_source),
        SortMode::Difficulty => stars.0.partial_cmp(&stars.1).unwrap_or(Ordering::Equal),
        SortMode::DateAdded => sb.date_added().cmp(&sa.date_added()),
        SortMode::DateRanked => cmp_opt(sb.dates().ranked_ms, sa.dates().ranked_ms),
        SortMode::DateSubmitted => cmp_opt(sb.dates().submitted_ms, sa.dates().submitted_ms),
        SortMode::LastPlayed | SortMode::Bpm | SortMode::Length if aggregate => {
            compare_keys(aggregate_key(sa, sort), aggregate_key(sb, sort), sort)
        }
        SortMode::LastPlayed => cmp_opt(b.last_played_ms, a.last_played_ms),
        SortMode::Bpm => a.bpm.partial_cmp(&b.bpm).unwrap_or(Ordering::Equal),
        SortMode::Length => a.length_ms.partial_cmp(&b.length_ms).unwrap_or(Ordering::Equal),
    };
    primary.then_with(|| break_tie(sa, sb))
}

/// lazer: BeatmapCarouselFilterSorting.compareDifficulty: ruleset, then star rating (stable for equal ones)
pub fn compare_difficulty(a: (&super::data::DifficultyInfo, f64), b: (&super::data::DifficultyInfo, f64)) -> Ordering {
    a.0.rare().ruleset.cmp(&b.0.rare().ruleset).then(a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal))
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
    fn ascii_and_mixed_prefixes_preserve_the_full_utf16_tie_break() {
        let strings = ["", "A", "a", "aB", "Ab", "aBé", "AbÉ", "abc", "abſ", "abS", "aß", "aSS", "a夜", "a夜a", "A夜A", "a🎶", "a🎵", "a\u{FF61}"];
        for a in strings {
            for b in strings {
                let expected = fold_str(a).encode_utf16().cmp(fold_str(b).encode_utf16()).then_with(|| b.encode_utf16().cmp(a.encode_utf16()));
                assert_eq!(ordinal_sort_by_case(a, b), expected, "{a} / {b}");
            }
        }
    }

    #[test]
    fn utf16_order_not_code_point_order() {
        // U+FF61 (BMP, 0xFF61) sorts after U+10000 (surrogates 0xD800..) in UTF-16, before it in code points
        assert_eq!(ordinal_sort_by_case("\u{FF61}", "\u{10000}"), Ordering::Greater);
    }

    /// A tiny deterministic generator for the search tests (no rand dependency).
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }

        fn pick<'a>(&mut self, pool: &[&'a str]) -> &'a str {
            pool[(self.next() % pool.len() as u64) as usize]
        }

        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    fn generated_sets(rng: &mut Rng, n: usize) -> Vec<SetInfo> {
        const CREATORS: [&str; 6] = ["peppy", "Remmi", "Azeria", "Blue Dragon", "x", ""];
        const ARTISTS: [&str; 6] = ["Camellia", "DJ Sharpnel", "siromaru", "AAAA", "夜桜の歌", ""];
        const TITLES: [&str; 7] = ["Blue Archive", "TitIe [Easy]", "a b c", "Stream Burst!!", "にゃんこ大戦争", "x", ""];
        const SOURCES: [&str; 4] = ["osu!", "Taiko no Tatsujin", "", "beatmania"];
        const TAGS: [&str; 5] = ["jumpstream 4k", "stream burst", "chordjack stamina", "abc def", ""];
        const NAMES: [&str; 7] = ["Normal", "[Hard]", "Insane", "Extra", "Expert+", "a", ""];
        (0..n)
            .map(|i| {
                let mut s = SetInfo::new(i as u64 + 1, rng.pick(&TITLES), rng.pick(&ARTISTS), rng.pick(&CREATORS));
                s.title_unicode = rng.pick(&TITLES).into();
                s.artist_unicode = rng.pick(&ARTISTS).into();
                s.song_source = rng.pick(&SOURCES).into();
                s.tags = rng.pick(&TAGS).into();
                for _ in 0..=rng.below(5) {
                    s.push(super::super::data::DifficultyInfo { name: rng.pick(&NAMES).into(), ..Default::default() });
                }
                s
            })
            .collect()
    }

    /// The old rule, written out inside the test: `all_hay` is `hay` cloned with the difficulty names appended, a set whose
    /// `all_hay` misses the term is skipped, a set whose `hay` hits matches every difficulty, else a difficulty matches by its
    /// folded name. The index after the suffix-only change must give these flat difficulty indices for every term.
    fn old_reference(sets: &[SetInfo], term: &str) -> Vec<usize> {
        let mut out = Vec::new();
        let mut flat = 0usize;
        for s in sets {
            let fields = [&s.creator, &s.artist, &s.artist_unicode, &s.title, &s.title_unicode, &s.song_source, &s.tags];
            let mut hay = String::with_capacity(fields.iter().map(|f| f.len() + 1).sum());
            for f in fields {
                hay.extend(f.chars().map(fold));
                hay.push('\0');
            }
            let mut all_hay = hay.clone();
            for d in s.difficulties.iter() {
                all_hay.extend(d.name.chars().map(fold));
                all_hay.push('\0');
            }
            if all_hay.contains(term) {
                if hay.contains(term) {
                    for _ in s.difficulties.iter() {
                        out.push(flat);
                        flat += 1;
                    }
                    continue;
                }
                for d in s.difficulties.iter() {
                    if fold_str(&d.name).contains(term) {
                        out.push(flat);
                    }
                    flat += 1;
                }
            } else {
                flat += s.difficulties.len();
            }
        }
        out
    }

    fn flat_bits(index: &mut SearchIndex, term: &str) -> Vec<usize> {
        let bits = index.term_bits(&OptionalTextFilter::new(term));
        (0..index.diff_base[index.diff_base.len() - 1] as usize).filter(|&i| bit(&bits, i)).collect()
    }

    #[test]
    fn part_scans_match_per_field_search_across_empty_sets_and_duplicate_names() {
        let mut rng = Rng(0x3d86_c013_8479_6cb4);
        let mut sets = generated_sets(&mut rng, 1027);
        for (i, s) in sets.iter_mut().enumerate() {
            if i % 17 == 0 {
                s.difficulties = Vec::new().into();
                s.tags = "桜".into();
            } else if i % 5 == 0 {
                s.difficulties = ["", "桜猫", "桜猫", "猫", "hardhard"].map(|name| {
                    super::super::data::DifficultyInfo { name: name.into(), ..Default::default() }
                }).to_vec().into();
            }
        }
        let mut index = SearchIndex::new(&sets);
        for terms in [["桜", "桜猫"], ["a", "ar"], ["hard", "hardhard"], ["猫", "猫h"], ["", "s\0i"]] {
            index.clear_cache();
            for term in terms {
                let f = OptionalTextFilter::new(term);
                assert_eq!(flat_bits(&mut index, term), old_reference(&sets, f.folded_term()), "{term:?}");
            }
        }
    }

    #[test]
    fn the_index_matches_the_old_all_hay_rule() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
        let sets = generated_sets(&mut rng, 300);
        let mut index = SearchIndex::new(&sets);

        let mut terms: Vec<String> = ["", "zzz", "insane", "INSANE", "Expert+", "a", "ab", "normal", "hard", "stream", "burst", "夜桜", "にゃん", "[easy]", "easy]", "\0", "s\0i", "x\0x"].iter().map(|s| s.to_string()).collect();
        // a term spanning the junction (end of `hay`, start of the first difficulty name) and substrings of the generated text
        for s in &sets[..40] {
            if let (Some(last), Some(first)) = (s.tags.chars().last(), s.difficulties.first()) {
                let first_c: String = first.name.chars().next().map_or_else(String::new, |c| c.to_string());
                terms.push(format!("{last}\0{first_c}"));
            }
            for word in [s.title.as_str(), s.artist.as_str(), s.difficulties.first().map_or("", |d| d.name.as_str())] {
                if word.len() >= 3 {
                    if let Some(mid) = word.get(1..word.len() - 1) {
                        terms.push(mid.to_string());
                    }
                    if let Some(head) = word.get(..2) {
                        terms.push(head.to_string());
                    }
                }
            }
        }
        for term in &terms {
            let f = OptionalTextFilter::new(term);
            assert_eq!(f.match_mode(), MatchMode::Substring, "{term:?} must stay a substring term");
            assert_eq!(flat_bits(&mut index, term), old_reference(&sets, f.folded_term()), "term {term:?}");
        }
        // typed prefixes, in order, exercise the cached-prefix path of `term_bits`
        for base in ["insane", "expert+", "stream burst", "camellia"] {
            for len in 1..=base.len() {
                let term = &base[..len];
                let f = OptionalTextFilter::new(term);
                assert_eq!(flat_bits(&mut index, term), old_reference(&sets, f.folded_term()), "prefix {term:?}");
            }
        }
        // several terms at once are the intersection of the old answers
        let pair = [OptionalTextFilter::new("stream"), OptionalTextFilter::new("insane")];
        let both: Vec<usize> = {
            let bits = index.terms_bits(&pair);
            (0..index.diff_base[index.diff_base.len() - 1] as usize).filter(|&i| bit(&bits, i)).collect()
        };
        let stream = old_reference(&sets, &fold_str("stream"));
        let want: Vec<usize> = stream.into_iter().filter(|i| old_reference(&sets, &fold_str("insane")).contains(i)).collect();
        assert_eq!(both, want, "two terms");
    }
}
