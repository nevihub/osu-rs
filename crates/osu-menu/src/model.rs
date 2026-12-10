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
    /// Highest star rating in the set, lowest first.
    Stars,
    Length,
    Bpm,
    /// Online set id, newest (largest id) first. The index has no date; ids grow with upload time (LEAD), so this is
    /// a stand-in for lazer's "date added" until the library gains a date.
    /// Date added, newest first (lazer's `DateAdded`); sets without a date follow by online id.
    SetId,
    /// Last played, most recent first; sets never played last.
    LastPlayed,
}

impl SortMode {
    pub const ALL: [SortMode; 8] = [
        SortMode::Title,
        SortMode::Artist,
        SortMode::Creator,
        SortMode::Stars,
        SortMode::Length,
        SortMode::Bpm,
        SortMode::SetId,
        SortMode::LastPlayed,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SortMode::Title => "Title",
            SortMode::Artist => "Artist",
            SortMode::Creator => "Mapper",
            SortMode::Stars => "Stars",
            SortMode::Length => "Length",
            SortMode::Bpm => "BPM",
            SortMode::SetId => "Newest",
            SortMode::LastPlayed => "Last Played",
        }
    }

    pub fn next(self) -> SortMode {
        let i = SortMode::ALL.iter().position(|m| *m == self).unwrap_or(0);
        SortMode::ALL[(i + 1) % SortMode::ALL.len()]
    }

    pub(crate) fn index(self) -> usize {
        SortMode::ALL.iter().position(|m| *m == self).unwrap_or(0)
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
    Title,
}

impl GroupMode {
    /// The drop-down list, in stable's order.
    pub const ALL: [GroupMode; 10] = [
        GroupMode::None,
        GroupMode::Difficulty,
        GroupMode::Artist,
        GroupMode::Bpm,
        GroupMode::Creator,
        GroupMode::DateAdded,
        GroupMode::Length,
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
            GroupMode::Collections | GroupMode::None => None,
        }
    }
}

/// A collapsible header of the grouped list.
#[derive(Clone, Debug)]
pub(crate) struct HeaderDef {
    pub title: String,
    /// lazer's `GroupDefinition.Order`: headers are sorted by it, then by title.
    #[allow(dead_code)]
    pub order: i64,
    /// Stars of a By Difficulty header, for its colour.
    pub stars: Option<f64>,
    /// Sets under it (after filtering).
    pub sets: u32,
}

/// For each of `n` rows (ascending `start_of`, rows separated by a newline in `arena`), whether `term` occurs in it.
/// One pass over the whole arena (SIMD `memmem`), so a keystroke costs the text size, not a call per row.
fn rows_with(arena: &str, term: &str, n: usize, start_of: impl Fn(usize) -> usize) -> Vec<bool> {
    let mut out = vec![false; n];
    let finder = memchr::memmem::Finder::new(term);
    let (bytes, mut i, mut pos) = (arena.as_bytes(), 0usize, 0usize);
    while n > 0 && let Some(off) = finder.find(&bytes[pos..]) {
        let at = pos + off;
        while i + 1 < n && start_of(i + 1) <= at {
            i += 1;
        }
        out[i] = true;
        if i + 1 >= n {
            break;
        }
        pos = start_of(i + 1);
    }
    out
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

/// The header a set goes under, by lazer's rules (`BeatmapCarouselFilterGrouping.getGroups`).
/// shortcut: a set is put under one header only (by its hardest difficulty for stars, its highest BPM, its longest
/// length, its latest play, its first collection); lazer lists a difficulty under every header it falls in. Upgrade
/// when a set's difficulties often straddle two headers.
fn define_group(mode: GroupMode, s: &SetInfo, text: &str, coll_names: &[String], now_ms: i64) -> (i64, String, Option<f64>) {
    let alpha = |name: &str| -> (i64, String, Option<f64>) {
        match name.chars().next() {
            Some(c) if c.is_ascii_digit() => (i64::MIN, "0-9".into(), None),
            Some(c) if c.is_ascii_alphabetic() => ((c.to_ascii_uppercase() as u8 - b'A') as i64, c.to_ascii_uppercase().to_string(), None),
            _ => (i64::MAX, "Other".into(), None),
        }
    };
    let date = |ms: i64| -> (i64, String, Option<f64>) {
        let days = (now_ms - ms) as f64 / 86_400_000.0;
        let (o, t) = if days < 1.0 {
            (0, "Today".to_string())
        } else if days < 2.0 {
            (1, "Yesterday".into())
        } else if days < 7.0 {
            (2, "Last week".into())
        } else if days < 30.0 {
            (3, "Last month".into())
        } else {
            let mut found = None;
            let mut i = 60;
            while i <= 150 {
                if days < i as f64 {
                    found = Some((i, plural(i / 30 - 1, "month ago", "months ago")));
                    break;
                }
                i += 30;
            }
            found.unwrap_or((151, "Over 5 months ago".into()))
        };
        (o, t, None)
    };
    match mode {
        GroupMode::None => (0, String::new(), None),
        GroupMode::Artist => alpha(s.text.artist(text)),
        GroupMode::Creator => alpha(s.text.creator(text)),
        GroupMode::Title => alpha(s.text.title(text)),
        GroupMode::DateAdded => date(s.date_added.unwrap_or(0)),
        GroupMode::RecentlyPlayed => match s.last_played {
            Some(ms) => date(ms),
            None => (i64::MAX, "Never".into(), None),
        },
        GroupMode::Bpm => {
            let bpm = s.max_bpm.round();
            if bpm < 60.0 {
                (60, "Under 60 BPM".into(), None)
            } else if bpm >= 300.0 {
                (301, "Over 300 BPM".into(), None)
            } else {
                let i = (((bpm - 60.0) / 10.0).floor() as i64 + 7) * 10;
                (i, format!("{} - {} BPM", i - 10, i), None)
            }
        }
        GroupMode::Difficulty => {
            let n = s.max_stars.floor() as i64;
            let col = Some(n as f64 + 0.5);
            if n == 0 {
                (0, "Below 1 star".into(), Some(0.5))
            } else if n < 15 {
                (n, plural(n, "star", "stars"), col)
            } else {
                (15, "Over 15 stars".into(), col)
            }
        }
        GroupMode::Length => {
            let l = s.max_len;
            for i in 1..6 {
                if l <= i as f64 * 60_000.0 {
                    return (i, format!("{} or less", plural(i, "minute", "minutes")), None);
                }
            }
            if l <= 600_000.0 { (10, "10 minutes or less".into(), None) } else { (11, "Over 10 minutes".into(), None) }
        }
        GroupMode::Collections => match s.coll {
            u32::MAX => (i64::MAX, "Not in collection".into(), None),
            c => (c as i64, coll_names[c as usize].clone(), None),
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
    pub max_stars: f64,
    pub max_len: f64,
    pub max_bpm: f64,
}

pub(crate) struct DiffInfo {
    /// Lower case difficulty name: `[start, end)` in `Model::names`.
    pub name: [u32; 2],
    pub stars: Option<f64>,
    pub bpm: f64,
    pub len: f64,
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
        let mut m = Model::new(lib);
        m.warm_orders();
        PreparedModel(m)
    }
}

pub(crate) struct Model {
    pub sets: Vec<SetInfo>,
    pub diffs: Vec<DiffInfo>,
    /// All sets' lower case text, one after the other (see [`SetText`]).
    text: String,
    /// All difficulty names, lower case, one after the other.
    names: String,
    /// For every set, its difficulty indices (within the set) sorted by stars, at `first..first + count`.
    pub by_stars: Vec<u16>,
    orders: [Option<Vec<u32>>; 8],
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
    pub fn new(lib: &Library) -> Self {
        let mut sets = Vec::with_capacity(lib.sets().len());
        let mut text = String::with_capacity(lib.sets().len() * 64);
        let mut names = String::new();
        let mut diffs = Vec::new();
        let mut by_stars = Vec::new();
        let mut md5_coll: HashMap<&str, u32> = HashMap::new();
        for (ci, c) in lib.collections().iter().enumerate() {
            for m in &c.md5s {
                md5_coll.entry(m.as_str()).or_insert(ci as u32);
            }
        }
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
            let mut max_stars = 0.0f64;
            let (mut max_len, mut max_bpm) = (0.0f64, 0.0f64);
            for d in &s.difficulties {
                if let Some(c) = d.md5.as_deref().and_then(|m| md5_coll.get(m)) {
                    coll = coll.min(*c);
                }
                last_played = last_played.max(d.last_played_ms);
                max_stars = max_stars.max(d.star_rating.unwrap_or(0.0));
                max_len = max_len.max(d.length_ms);
                max_bpm = max_bpm.max(d.bpm);
                let n0 = names.len() as u32;
                push_lower(&mut names, &d.name);
                let n1 = names.len() as u32;
                names.push(char::from(10));
                diffs.push(DiffInfo { name: [n0, n1], stars: d.star_rating, bpm: d.bpm, len: d.length_ms });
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
                max_stars,
                max_len,
                max_bpm,
            });
        }
        Model { sets, diffs, text, names, by_stars, orders: Default::default(), coll_names: lib.collections().iter().map(|c| c.name.clone()).collect() }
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
        self.sets[set as usize].max_stars = diffs[first..first + count].iter().fold(0.0f64, |m, d| m.max(d.stars.unwrap_or(0.0)));
        self.orders[SortMode::Stars.index()] = None;
    }

    pub fn diff(&self, set: u32, di: u16) -> &DiffInfo {
        &self.diffs[(self.sets[set as usize].first + di as u32) as usize]
    }

    /// Set indices in the order of `mode`, computed once per mode.
    fn ensure_order(&mut self, mode: SortMode) {
        let slot = mode.index();
        if self.orders[slot].is_none() {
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
                    SortMode::Stars => x.max_stars.total_cmp(&y.max_stars),
                    SortMode::Length => x.max_len.total_cmp(&y.max_len),
                    SortMode::Bpm => x.max_bpm.total_cmp(&y.max_bpm),
                    SortMode::SetId => y.date_added.cmp(&x.date_added).then_with(|| y.online_id.unwrap_or(0).cmp(&x.online_id.unwrap_or(0))),
                    SortMode::LastPlayed => y.last_played.cmp(&x.last_played),
                };
                primary.then_with(|| xt.cmp(yt)).then_with(|| a.cmp(b))
            };
            v.sort_by(cmp);
            self.orders[slot] = Some(v);
        }
    }

    /// All sets' orders, computed now (the menu does it off the UI thread before it swaps a new model in).
    pub fn warm_orders(&mut self) {
        for m in SortMode::ALL {
            self.ensure_order(m);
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
    ) {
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
        // Plain terms: which sets and which difficulty names contain them, found in one scan each.
        let fast: Vec<Option<(Vec<bool>, Vec<bool>)>> = crit
            .terms
            .iter()
            .map(|t| {
                let (term, _) = t.plain_substring()?;
                let sets = rows_with(text, term, self.sets.len(), |i| self.sets[i].text.start as usize);
                let diffs = rows_with(names, term, self.diffs.len(), |i| self.diffs[i].name[0] as usize);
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
                            || match (&fast[i], t.plain_substring()) {
                                (Some((_, hit)), Some((_, exclude))) => if d.name[0] == d.name[1] { exclude } else { hit[gi] != exclude },
                                _ => t.matches(names_of(names, d)),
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
                pool.push(di);
            }
            let len = pool.len() as u32 - start;
            if len > 0 {
                groups.push(Group { set: si, hdr: u32::MAX, start, len: len as u16 });
            }
        }
        self.orders[mode.index()] = Some(order);
        if group != GroupMode::None {
            self.add_headers(group, now_ms, groups, hdrs);
        }
    }

    /// Puts the sets (already in sort order) under their headers: each header row, then its sets.
    fn add_headers(&self, mode: GroupMode, now_ms: i64, groups: &mut Vec<Group>, headers: &mut Vec<HeaderDef>) {
        type Key = (i64, String, Option<f64>);
        let mut keyed: Vec<(Key, Group)> =
            groups.drain(..).map(|g| (define_group(mode, &self.sets[g.set as usize], &self.text, &self.coll_names, now_ms), g)).collect();
        // Stable sort: sets keep their order inside a header.
        keyed.sort_by(|a, b| (a.0.0, &a.0.1).cmp(&(b.0.0, &b.0.1)));
        let mut cur: Option<(i64, String)> = None;
        for ((order, title, stars), mut g) in keyed {
            if cur.as_ref() != Some(&(order, title.clone())) {
                cur = Some((order, title.clone()));
                headers.push(HeaderDef { title, order, stars, sets: 0 });
                groups.push(Group { set: u32::MAX, hdr: headers.len() as u32 - 1, start: 0, len: 0 });
            }
            let h = headers.len() as u32 - 1;
            headers[h as usize].sets += 1;
            g.hdr = h;
            groups.push(g);
        }
    }
}
