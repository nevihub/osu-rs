//! The library copied into compact rows for fast filtering and sorting.

use crate::filter::Criteria;
use osu_library::{DifficultyRef, Library};
use std::cmp::Ordering;
use std::collections::HashMap;

/// How sets are ordered. lazer: osu.Game/Screens/Select/BeatmapCarouselFilterSorting.cs (STRONG): the sort key
/// of a set is the max over its difficulties for BPM and length; ties fall back to title.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SortMode {
    Title,
    Artist,
    Creator,
    /// Individual difficulties, lowest star rating first.
    Stars,
    Length,
    Bpm,
    /// Date added, newest first (lazer's `DateAdded`); sets without a date follow by online id.
    SetId,
    /// Last played, most recent first; sets never played last.
    LastPlayed,
    Rank,
}

impl SortMode {
    // 15-sort-window. LastPlayed is the private order of the Recently Played tab.
    pub const ALL: [SortMode; 8] = [
        Self::Artist, Self::Bpm, Self::Creator, Self::SetId, Self::Stars, Self::Length, Self::Rank, Self::Title,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SortMode::Title => "Title",
            SortMode::Artist => "Artist",
            SortMode::Creator => "Creator",
            SortMode::Stars => "Difficulty",
            SortMode::Length => "Length",
            SortMode::Bpm => "BPM",
            SortMode::SetId => "Date Added",
            SortMode::Rank => "Rank Achieved",
            SortMode::LastPlayed => "Last Played",
        }
    }

    pub fn next(self) -> SortMode {
        let i = self.index();
        Self::ALL.get(i + 1).copied().unwrap_or(Self::ALL[0])
    }

    pub(crate) fn index(self) -> usize {
        SortMode::ALL.iter().position(|m| *m == self).unwrap_or(Self::ALL.len())
    }
}

/// stable's group choices. The five tabs are `TABS`; the drop-down under "Group" offers all of them.
/// The groups and their names follow lazer's `BeatmapCarouselFilterGrouping`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GroupMode {
    Collections,
    RecentlyPlayed,
    Artist,
    Difficulty,
    None,
    Bpm,
    Creator,
    DateAdded,
    Length,
    Mode,
    Rank,
    Title,
}

impl GroupMode {
    /// The drop-down list, in stable's order.
    pub const ALL: [GroupMode; 12] = [
        GroupMode::None,
        GroupMode::Artist,
        GroupMode::Bpm,
        GroupMode::Creator,
        GroupMode::DateAdded,
        GroupMode::Difficulty,
        GroupMode::Length,
        GroupMode::Mode,
        GroupMode::Rank,
        GroupMode::Title,
        GroupMode::Collections,
        GroupMode::RecentlyPlayed,
    ];
    /// The tabs under the Group and Sort boxes, left to right.
    pub const TABS: [GroupMode; 5] =
        [GroupMode::Collections, GroupMode::RecentlyPlayed, GroupMode::Artist, GroupMode::Difficulty, GroupMode::None];

    pub fn label(self) -> &'static str {
        match self {
            GroupMode::Collections => "Collections",
            GroupMode::RecentlyPlayed => "Recently Played",
            GroupMode::Artist => "By Artist",
            GroupMode::Difficulty => "By Difficulty",
            GroupMode::None => "No Grouping",
            GroupMode::Bpm => "By BPM",
            GroupMode::Creator => "By Creator",
            GroupMode::DateAdded => "By Date Added",
            GroupMode::Length => "By Length",
            GroupMode::Mode => "By Mode",
            GroupMode::Rank => "By Rank Achieved",
            GroupMode::Title => "By Title",
        }
    }

    /// Every group has data now (collections may be empty: then everything is "Not in collection").
    pub fn available(self) -> bool {
        true
    }

    /// The order a group puts the sets in inside each header.
    pub fn order(self) -> Option<SortMode> {
        match self {
            GroupMode::Artist => Some(SortMode::Artist),
            GroupMode::Difficulty => Some(SortMode::Stars),
            GroupMode::Bpm => Some(SortMode::Bpm),
            GroupMode::Creator => Some(SortMode::Creator),
            GroupMode::DateAdded => Some(SortMode::SetId),
            GroupMode::Length => Some(SortMode::Length),
            GroupMode::Title => Some(SortMode::Title),
            GroupMode::RecentlyPlayed => Some(SortMode::LastPlayed),
            GroupMode::Rank => Some(SortMode::Rank),
            GroupMode::Mode => Some(SortMode::Title),
            GroupMode::Collections | GroupMode::None => None,
        }
    }
}

/// A collapsible header of the grouped list.
#[derive(Clone, Debug)]
pub(crate) struct HeaderDef {
    pub title: String,
    pub maps: u32,
}

/// For each of `n` rows (ascending `start_of`, rows separated by a newline in `arena`), whether `term` matches the
/// row in the given [`FastKind`](crate::filter::FastKind). One pass over the whole arena (SIMD `memmem`), so a
/// keystroke costs the text size, not a call per row. Rows are fields joined by newlines (sets: title, artist,
/// creator; difficulties: the name), and `term` holds no newline, so an occurrence never crosses a field edge:
/// isolated/full boundary checks in the arena are the per-field ones (a newline or the arena edge is a field edge).
fn rows_with_mode(arena: &str, term: &str, kind: crate::filter::FastKind, n: usize, start_of: impl Fn(usize) -> usize) -> Vec<bool> {
    use crate::filter::FastKind;
    let mut out = vec![false; n];
    if n == 0 {
        return out;
    }
    let bytes = arena.as_bytes();
    // Edge-of-occurrence checks for isolated/full terms (rare next to the scan itself): a newline or the arena
    // edge is a field edge, so boundary checks on arena neighbours are the per-field ones.
    let (first_word, last_word) = (term.chars().next().is_some_and(is_word_char), term.chars().next_back().is_some_and(is_word_char));
    let edge = |at: usize, end: usize| match kind {
        FastKind::Plain => true,
        FastKind::Full => (at == 0 || bytes[at - 1] == b'\n') && (end == bytes.len() || bytes[end] == b'\n'),
        FastKind::Isolated => {
            let left = at == 0 || bytes[at - 1] == b'\n' || arena[..at].chars().next_back().is_some_and(is_word_char) != first_word;
            let right = end == bytes.len() || bytes[end] == b'\n' || last_word != arena[end..].chars().next().is_some_and(is_word_char);
            left && right
        }
    };
    let finder = memchr::memmem::Finder::new(term);
    let (mut i, mut pos) = (0usize, 0usize);
    while let Some(off) = finder.find(&bytes[pos..]) {
        let at = pos + off;
        while i + 1 < n && start_of(i + 1) <= at {
            i += 1;
        }
        if edge(at, at + term.len()) {
            out[i] = true;
            if i + 1 >= n {
                break;
            }
            i += 1;
            pos = start_of(i);
        } else {
            // This occurrence fails its edges; a later one in the same row may pass.
            pos = at + 1;
        }
    }
    out
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn names_of<'a>(names: &'a str, d: &DiffInfo) -> &'a str {
    &names[d.name[0] as usize..d.name[1] as usize]
}

fn push_lower(out: &mut String, s: &str) {
    if s.is_ascii() {
        out.extend(s.bytes().map(|b| b.to_ascii_lowercase() as char));
    } else {
        out.push_str(&s.to_lowercase());
    }
}

fn plural(n: i64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The header order of a set: headers sort by it, and in every mode it determines the header's title
/// ([`define_group`]), so [`Model::add_headers`] buckets by order alone and builds each title once.
/// lazer: osu.Game/Screens/Select/BeatmapCarouselFilterGrouping.cs BeatmapCarouselFilterGrouping.getGroups (the group order)
fn group_order(mode: GroupMode, s: &SetInfo, d: &DiffInfo, text: &str, now_ms: i64) -> i64 {
    let alpha = |name: &str| -> i64 {
        match name.chars().next() {
            Some(c) if c.is_ascii_digit() => i64::MIN,
            Some(c) if c.is_ascii_alphabetic() => (c.to_ascii_uppercase() as u8 - b'A') as i64,
            _ => i64::MAX,
        }
    };
    let date = |ms: i64| -> i64 {
        let days = (now_ms - ms) as f64 / 86_400_000.0;
        if days < 1.0 {
            0
        } else if days < 2.0 {
            1
        } else if days < 7.0 {
            2
        } else if days < 30.0 {
            3
        } else {
            let mut i = 60;
            while i <= 150 {
                if days < i as f64 {
                    return i;
                }
                i += 30;
            }
            151
        }
    };
    match mode {
        GroupMode::None | GroupMode::Mode => 0,
        GroupMode::Rank => d.rank as i64,
        GroupMode::Artist => alpha(s.text.artist(text)),
        GroupMode::Creator => alpha(s.text.creator(text)),
        GroupMode::Title => alpha(s.text.title(text)),
        GroupMode::DateAdded => date(s.date_added.unwrap_or(0)),
        GroupMode::RecentlyPlayed => match s.last_played {
            Some(ms) => date(ms),
            None => i64::MAX,
        },
        GroupMode::Bpm => {
            let bpm = s.max_bpm.round();
            if bpm < 60.0 { 60 } else if bpm >= 300.0 { 301 } else { (((bpm - 60.0) / 10.0).floor() as i64 + 7) * 10 }
        }
        GroupMode::Difficulty => d.stars.unwrap_or_default().floor() as i64,
        GroupMode::Length => {
            let l = s.max_len;
            for i in 1..6 {
                if l <= i as f64 * 60_000.0 {
                    return i;
                }
            }
            if l <= 600_000.0 { 10 } else { 11 }
        }
        GroupMode::Collections => match s.coll {
            u32::MAX => i64::MAX,
            c => c as i64,
        },
    }
}

/// The title (and star colour) of the header with `order` ([`group_order`]), by lazer's rules (`BeatmapCarouselFilterGrouping.getGroups`).
/// shortcut: a set is put under one header only (by its hardest difficulty for stars, its highest BPM, its longest
/// length, its latest play, its first collection); lazer lists a difficulty under every header it falls in. Upgrade
/// when a set's difficulties often straddle two headers.
fn define_group(mode: GroupMode, coll_names: &[String], order: i64) -> String {
    let text = str::to_owned;
    match mode {
        GroupMode::None => text(""),
        GroupMode::Mode => text("osu!"),
        GroupMode::Rank => text(RANKS[order as usize]),
        GroupMode::Artist | GroupMode::Creator | GroupMode::Title => match order {
            i64::MIN => text("0-9"),
            i64::MAX => text("Other"),
            c => char::from(b'A' + c as u8).to_string(),
        },
        GroupMode::DateAdded | GroupMode::RecentlyPlayed => match order {
            i64::MAX => text("Never"),
            0 => text("Today"),
            1 => text("Yesterday"),
            2 => text("Last week"),
            3 => text("Last month"),
            151 => text("Over 5 months ago"),
            i => plural(i / 30 - 1, "month ago", "months ago"),
        },
        GroupMode::Bpm => match order {
            60 => text("Under 60 BPM"),
            301 => text("Over 300 BPM"),
            i => format!("{} - {} BPM", i - 10, i),
        },
        GroupMode::Difficulty => plural(order, "Star", "Stars"),
        GroupMode::Length => match order {
            10 => text("10 minutes or less"),
            11 => text("Over 10 minutes"),
            i => format!("{} or less", plural(i, "minute", "minutes")),
        },
        GroupMode::Collections => match order {
            i64::MAX => text("Not in collection"),
            c => coll_names[c as usize].clone(),
        },
    }
}

/// Text of one set in `Model::text`, lower case, as title, artist and creator joined by newlines (one slice, so a
/// substring term is answered in one scan); the ends are absolute offsets into the arena.
#[derive(Clone, Copy)]
pub(crate) struct SetText {
    start: u32,
    title_end: u32,
    artist_end: u32,
    end: u32,
}

pub(crate) struct SetInfo {
    pub text: SetText,
    pub online_id: Option<u64>,
    pub date_added: Option<i64>,
    pub last_played: Option<i64>,
    /// First collection holding one of its difficulties, `u32::MAX` for none.
    pub coll: u32,
    /// Index of the first difficulty in `Model::diffs`.
    pub first: u32,
    pub count: u16,
    pub max_len: f64,
    pub max_bpm: f64,
}

pub(crate) const RANKS: [&str; 10] = ["XH", "X", "SH", "S", "A", "B", "C", "D", "F", "Unplayed"];

pub(crate) struct DiffInfo {
    pub rank: usize,
    /// Lower case difficulty name: `[start, end)` in `Model::names`.
    pub name: [u32; 2],
    pub stars: Option<f64>,
    pub bpm: f64,
    pub len: f64,
    /// AR, CS, OD, HP from the library index (lazer's stored `BeatmapDifficulty`), used directly for header
    /// filters when `hdr_known`. The index stores the file's values clamped as lazer's decoder does, so these
    /// are what lazer filters on; an old index without them has lazer's default 5 for all four, which is
    /// indistinguishable from a genuine 5/5/5/5 map and keeps the read-the-file path.
    pub hdr: [f32; 4],
    pub hdr_known: bool,
}

/// One set in the filtered list: its difficulties are `pool[start..start + len]`, as indices into the set.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Group {
    /// The set, or `u32::MAX` for a group header row.
    pub set: u32,
    /// The header this row belongs to (or is), `u32::MAX` when the list is not grouped.
    pub hdr: u32,
    pub start: u32,
    pub len: u16,
}

/// A [`Menu`](crate::Menu)'s model of a library, built ahead of time: `Send`, so a worker thread can make it while
/// the menu keeps drawing, and the menu takes it with [`Menu::replace_library_with`](crate::Menu::replace_library_with).
pub struct PreparedModel(pub(crate) Model);

impl PreparedModel {
    /// Copies the library into compact rows and sorts them in every order. The library is not retained (the
    /// model owns its copy), so a plain borrow is enough here; callers holding an `Arc<Library>` pass `&lib`
    /// and rely on deref coercion.
    pub fn new(lib: &Library) -> Self {
        Self::new_with_collections(lib, lib.collections())
    }

    /// Like [`PreparedModel::new`] with the collection list the app merged (lazer's collections with
    /// stable's merged in by name and the app's own creations, renames and deletions applied over them):
    /// the grouping and its headers then show exactly that list, not only the library's own collections.
    /// This crate reads no files for it; the app passes the list in.
    pub fn new_with_collections(lib: &Library, collections: &[osu_library::Collection]) -> Self {
        let mut m = Model::new_with(lib, collections);
        m.warm_orders();
        PreparedModel(m)
    }

    /// No list yet: a menu that is not on show (the lazer look is) keeps the selection and the options, and answers from the
    /// library, until [`Menu::ensure_listed`](crate::Menu::ensure_listed) builds the rows.
    pub fn unlisted(lib: &Library) -> Self {
        // the difficulty a new list starts on: the first set by title, its fewest stars
        let (mut best, mut title) = (None, String::new());
        for (i, s) in lib.sets().iter().enumerate().filter(|(_, s)| !s.difficulties.is_empty()) {
            title.clear();
            push_lower(&mut title, &s.title);
            if best.as_ref().is_none_or(|(_, t)| title < *t) {
                best = Some((i, title.clone()));
            }
        }
        let start = best.and_then(|(i, _)| {
            let stars = |d: &osu_library::Difficulty| d.star_rating.unwrap_or(0.0);
            let (di, _) = lib.sets()[i].difficulties.iter().enumerate().min_by(|a, b| stars(a.1).total_cmp(&stars(b.1)))?;
            Some((i as u32, di as u16))
        });
        PreparedModel(Model { unlisted: true, start, ..Default::default() })
    }
}

#[derive(Default)]
pub(crate) struct Model {
    /// No rows were built ([`PreparedModel::unlisted`]); `start` is then the first selection.
    pub unlisted: bool,
    pub start: Option<(u32, u16)>,
    pub sets: Vec<SetInfo>,
    pub diffs: Vec<DiffInfo>,
    /// All sets' lower case text, one after the other (see [`SetText`]).
    text: String,
    /// All difficulty names, lower case, one after the other.
    names: String,
    /// For every set, its difficulty indices (within the set) sorted by stars, at `first..first + count`.
    pub by_stars: Vec<u16>,
    orders: [Option<Vec<u32>>; SortMode::ALL.len() + 1],
    pub coll_names: Vec<String>,
}

/// Header numbers of a difficulty, or NaN when the file could not be read.
pub(crate) type HeaderCache = HashMap<DifficultyRef, [f32; 4]>;

impl SetText {
    fn hay<'a>(&self, a: &'a str) -> &'a str {
        &a[self.start as usize..self.end as usize]
    }
    fn title<'a>(&self, a: &'a str) -> &'a str {
        &a[self.start as usize..self.title_end as usize]
    }
    fn artist<'a>(&self, a: &'a str) -> &'a str {
        &a[self.title_end as usize + 1..self.artist_end as usize]
    }
    fn creator<'a>(&self, a: &'a str) -> &'a str {
        &a[self.artist_end as usize + 1..self.end as usize]
    }
}

impl Model {
    pub fn memberships(collections: &[osu_library::Collection]) -> HashMap<&str, u32> {
        let mut memberships = HashMap::new();
        for (i, c) in collections.iter().enumerate() {
            for m in &c.md5s {
                memberships.entry(m.as_str()).or_insert(i as u32);
            }
        }
        memberships
    }

    pub fn new(lib: &Library) -> Self {
        Self::new_with(lib, lib.collections())
    }

    /// Like [`Model::new`] with an explicit collection list (built by the app, see
    /// [`PreparedModel::new_with_collections`]): set memberships and the collection headers come from
    /// `collections`, so a merged list (for example stable's collections beside lazers) shows as it is.
    pub fn new_with(lib: &Library, collections: &[osu_library::Collection]) -> Self {
        let mut sets = Vec::with_capacity(lib.sets().len());
        let mut text = String::with_capacity(lib.sets().len() * 64);
        let count = lib.sets().iter().map(|s| s.difficulties.len()).sum();
        let mut names = String::with_capacity(lib.sets().iter().flat_map(|s| s.difficulties.iter()).map(|d| d.name.len() + 1).sum());
        let mut diffs = Vec::with_capacity(count);
        let mut by_stars = Vec::with_capacity(count);
        let md5_coll = Self::memberships(collections);
        for s in lib.sets() {
            let mut coll = u32::MAX;
            let mut last_played: Option<i64> = None;
            let first = diffs.len() as u32;
            let start = text.len() as u32;
            push_lower(&mut text, &s.title);
            let title_end = text.len() as u32;
            text.push(char::from(10));
            push_lower(&mut text, &s.artist);
            let artist_end = text.len() as u32;
            text.push(char::from(10));
            push_lower(&mut text, &s.creator);
            let end = text.len() as u32;
            text.push(char::from(10));
            let (mut max_len, mut max_bpm) = (0.0f64, 0.0f64);
            for d in s.difficulties.iter() {
                if let Some(c) = d.md5.as_ref().and_then(|m| m.with_str(|m| md5_coll.get(m))) {
                    coll = coll.min(*c);
                }
                last_played = last_played.max(d.last_played_ms);
                max_len = max_len.max(d.length_ms);
                max_bpm = max_bpm.max(d.bpm);
                let n0 = names.len() as u32;
                push_lower(&mut names, &d.name);
                let n1 = names.len() as u32;
                names.push(char::from(10));
                let hdr = [d.approach_rate, d.circle_size, d.overall_difficulty, d.drain_rate];
                let hdr_known = !(hdr[0] == 5.0 && hdr[1] == 5.0 && hdr[2] == 5.0 && hdr[3] == 5.0);
                diffs.push(DiffInfo { rank: RANKS.len() - 1, name: [n0, n1], stars: d.star_rating, bpm: d.bpm, len: d.length_ms, hdr, hdr_known });
            }
            let mut idx: Vec<u16> = (0..s.difficulties.len() as u16).collect();
            idx.sort_by(|a, b| {
                let (da, db) = (&diffs[(first + *a as u32) as usize], &diffs[(first + *b as u32) as usize]);
                da.stars.unwrap_or(0.0).total_cmp(&db.stars.unwrap_or(0.0))
            });
            by_stars.extend(idx);
            sets.push(SetInfo {
                text: SetText { start, title_end, artist_end, end },
                online_id: s.online_id,
                date_added: s.date_added_ms,
                last_played,
                coll,
                first,
                count: s.difficulties.len() as u16,
                max_len,
                max_bpm,
            });
        }
        Model { sets, diffs, text, names, by_stars, coll_names: collections.iter().map(|c| c.name.clone()).collect(), ..Default::default() }
    }

    /// Puts a star rating that arrived after the model was built into difficulty `di` of `set`: the set's best, the
    /// order of its difficulties and the star-sorted list of sets (made again on its next use).
    pub fn set_stars(&mut self, set: u32, di: u16, stars: f64) {
        let first = self.sets[set as usize].first as usize;
        self.diffs[first + di as usize].stars = Some(stars);
        let count = self.sets[set as usize].count as usize;
        let diffs = &self.diffs;
        self.by_stars[first..first + count]
            .sort_by(|a, b| diffs[first + *a as usize].stars.unwrap_or(0.0).total_cmp(&diffs[first + *b as usize].stars.unwrap_or(0.0)));
    }

    pub fn diff(&self, set: u32, di: u16) -> &DiffInfo {
        &self.diffs[(self.sets[set as usize].first + di as u32) as usize]
    }

    /// Set indices in the order of `mode`.
    fn order(&self, mode: SortMode) -> Vec<u32> {
        let mut v: Vec<u32> = (0..self.sets.len() as u32).collect();
        let sets = &self.sets;
        let text = self.text.as_str();
        let cmp = |a: &u32, b: &u32| -> Ordering {
            let (x, y) = (&sets[*a as usize], &sets[*b as usize]);
            let (xt, yt) = (x.text.title(text), y.text.title(text));
            let primary = match mode {
                SortMode::Title => xt.cmp(yt),
                SortMode::Artist => x.text.artist(text).cmp(y.text.artist(text)).then_with(|| xt.cmp(yt)),
                SortMode::Creator => x.text.creator(text).cmp(y.text.creator(text)),
                SortMode::Stars | SortMode::Rank => xt.cmp(yt),
                SortMode::Length => x.max_len.total_cmp(&y.max_len),
                SortMode::Bpm => x.max_bpm.total_cmp(&y.max_bpm),
                SortMode::SetId => y.date_added.cmp(&x.date_added).then_with(|| y.online_id.unwrap_or(0).cmp(&x.online_id.unwrap_or(0))),
                SortMode::LastPlayed => y.last_played.cmp(&x.last_played),
            };
            primary.then_with(|| xt.cmp(yt)).then_with(|| a.cmp(b))
        };
        v.sort_by(cmp);
        v
    }

    /// [`Self::order`], computed once per mode.
    fn ensure_order(&mut self, mode: SortMode) {
        if self.orders[mode.index()].is_none() {
            self.orders[mode.index()] = Some(self.order(mode));
        }
    }

    /// All sets' orders, computed now, a thread each (the menu does it off the UI thread before it swaps a new model in).
    pub fn warm_orders(&mut self) {
        let model = &*self;
        let missing = SortMode::ALL.into_iter().filter(|m| model.orders[m.index()].is_none());
        let made: Vec<(usize, Vec<u32>)> = std::thread::scope(|s| {
            let jobs: Vec<_> = missing.map(|m| s.spawn(move || (m.index(), model.order(m)))).collect();
            jobs.into_iter().map(|j| j.join().expect("sort the sets")).collect()
        });
        for (slot, order) in made {
            self.orders[slot] = Some(order);
        }
    }

    /// Filters and orders the library. Difficulties that pass everything except a header filter whose file has not
    /// been read yet are returned in `pending` and left out of the groups.
    #[allow(clippy::too_many_arguments)]
    pub fn build_groups(
        &mut self,
        crit: &Criteria,
        mode: SortMode,
        reverse: bool,
        lib_ids: impl Fn(u32, u16) -> DifficultyRef,
        headers: &HeaderCache,
        groups: &mut Vec<Group>,
        pool: &mut Vec<u16>,
        pending: &mut Vec<DifficultyRef>,
        group: GroupMode,
        now_ms: i64,
        hdrs: &mut Vec<HeaderDef>,
    ) -> usize {
        hdrs.clear();
        groups.clear();
        pool.clear();
        pending.clear();
        self.ensure_order(mode);
        // Taken out for the loop (the rows are read from `self`) and put back after: no copy per keystroke.
        let order = self.orders[mode.index()].take().unwrap_or_default();
        let n = order.len();
        let (text, names) = (self.text.as_str(), self.names.as_str());
        let need_header = crit.needs_header();
        let mut set_bits: Vec<bool> = vec![false; crit.terms.len()];
        // Fast terms (plain, isolated, full): which sets and which difficulty names contain them, one scan each.
        let fast: Vec<Option<(Vec<bool>, Vec<bool>)>> = crit
            .terms
            .iter()
            .map(|t| {
                let (kind, term) = t.fast_kind()?;
                let sets = rows_with_mode(text, term, kind, self.sets.len(), |i| self.sets[i].text.start as usize);
                let diffs = rows_with_mode(names, term, kind, self.diffs.len(), |i| self.diffs[i].name[0] as usize);
                Some((sets, diffs))
            })
            .collect();
        for k in 0..n {
            let si = if reverse { order[n - 1 - k] } else { order[k] };
            let s = &self.sets[si as usize];
            if crit.artist.as_ref().is_some_and(|f| !f.matches(s.text.artist(text)))
                || crit.title.as_ref().is_some_and(|f| !f.matches(s.text.title(text)))
                || crit.creator.as_ref().is_some_and(|f| !f.matches(s.text.creator(text)))
            {
                continue;
            }
            // Per term: does it match a field shared by the whole set?
            for (i, t) in crit.terms.iter().enumerate() {
                set_bits[i] = match &fast[i] {
                    Some((hit, _)) => hit[si as usize],
                    None => t.matches_set(s.text.hay(text), s.text.title(text), s.text.artist(text), s.text.creator(text)),
                };
            }
            let number_hit = crit.search_number.is_some_and(|n| s.online_id.is_some_and(|id| id as i64 == n));
            let start = pool.len() as u32;
            for k in 0..s.count {
                let di = self.by_stars[(s.first + k as u32) as usize];
                let d = &self.diffs[(s.first + di as u32) as usize];
                let gi = (s.first + di as u32) as usize;
                let text_ok = number_hit
                    || crit.terms.iter().enumerate().all(|(i, t)| {
                        set_bits[i]
                            || match &fast[i] {
                                // Fast terms are never exclusions, so the hit stands as-is; an empty name matches
                                // nothing (and an exclusion term, answered per row below, would want `exclude`).
                                Some((_, hit)) => hit[gi],
                                None => t.matches(names_of(names, d)),
                            }
                    });
                if !text_ok {
                    continue;
                }
                if crit.diff.as_ref().is_some_and(|f| !f.matches(names_of(names, d))) {
                    continue;
                }
                if !crit.matches_numbers(d.stars, d.bpm, d.len) {
                    continue;
                }
                if need_header {
                    if d.hdr_known {
                        // The index has the values lazer filters on: no file read, no pending scan.
                        if d.hdr.iter().any(|v| v.is_nan()) || !crit.matches_header(d.hdr[0], d.hdr[1], d.hdr[2], d.hdr[3]) {
                            continue;
                        }
                    } else {
                        let r = lib_ids(si, di);
                        match headers.get(&r) {
                            None => {
                                pending.push(r);
                                continue;
                            }
                            Some(h) => {
                                if h.iter().any(|v| v.is_nan()) || !crit.matches_header(h[0], h[1], h[2], h[3]) {
                                    continue;
                                }
                            }
                        }
                    }
                }
                pool.push(di);
            }
            let len = pool.len() as u32 - start;
            if len > 0 {
                groups.push(Group { set: si, hdr: u32::MAX, start, len: len as u16 });
            }
        }
        self.orders[mode.index()] = Some(order);
        let set_count = groups.len();
        // 15 and 20 show pink rows from multiple sets interleaved by individual difficulty.
        // Each row points into the original pool, so there is still one copy of each matching index.
        if matches!(mode, SortMode::Stars | SortMode::Rank) || matches!(group, GroupMode::Difficulty | GroupMode::Rank) {
            let sets = std::mem::take(groups);
            groups.reserve(pool.len());
            for g in sets {
                groups.extend((g.start..g.start + u32::from(g.len)).map(|start| Group { start, len: 1, ..g }));
            }
            let diff = |g: &Group| self.diff(g.set, pool[g.start as usize]);
            groups.sort_by(|a, b| {
                let (x, y) = (diff(a), diff(b));
                let order = if mode == SortMode::Rank {
                    x.rank.cmp(&y.rank)
                } else {
                    x.stars.unwrap_or_default().total_cmp(&y.stars.unwrap_or_default())
                };
                if reverse { order.reverse() } else { order }
            });
        }
        if group != GroupMode::None {
            self.add_headers(group, now_ms, groups, pool, hdrs);
        }
        set_count
    }

    /// Puts the sets (already in sort order) under their headers: each header row, then its sets.
    fn add_headers(&self, mode: GroupMode, now_ms: i64, groups: &mut Vec<Group>, pool: &[u16], headers: &mut Vec<HeaderDef>) {
        // Bucket by header order alone (the order determines the title in every mode, see `group_order`): one
        // integer sort of packed (order, input index) keys, stable within a bucket because the input index is the
        // tie-break, and each bucket's title built once from its first set. The result is the same list the
        // (order, title) stable sort produced, without a string allocation per set.
        let input: Vec<Group> = std::mem::take(groups);
        let bucket = |g: &Group| group_order(mode, &self.sets[g.set as usize], self.diff(g.set, pool[g.start as usize]), &self.text, now_ms);
        let mut keys: Vec<u64> = input
            .iter()
            .enumerate()
            .map(|(i, g)| {
                let o = bucket(g);
                // Map the order onto u32 monotonically (the i64::MIN/MAX sentinels to the ends; every real order
                // is small), then pack (order, input index) into one sortable u64.
                let m = if o == i64::MIN {
                    0u32
                } else if o == i64::MAX {
                    u32::MAX
                } else {
                    (o as u32).wrapping_add(1 << 31)
                };
                ((m as u64) << 32) | i as u64
            })
            .collect();
        keys.sort_unstable();
        let mut cur: Option<u64> = None;
        for key in keys {
            let gi = (key & 0xffff_ffff) as usize;
            let mut g = input[gi];
            let hi = key >> 32;
            if cur != Some(hi) {
                cur = Some(hi);
                let title = define_group(mode, &self.coll_names, bucket(&g));
                headers.push(HeaderDef { title, maps: 0 });
                groups.push(Group { set: u32::MAX, hdr: headers.len() as u32 - 1, start: 0, len: 0 });
            }
            let h = headers.len() as u32 - 1;
            headers[h as usize].maps += u32::from(g.len);
            g.hdr = h;
            groups.push(g);
        }
    }
}
