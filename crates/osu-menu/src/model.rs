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
    SetId,
}

impl SortMode {
    pub const ALL: [SortMode; 7] =
        [SortMode::Title, SortMode::Artist, SortMode::Creator, SortMode::Stars, SortMode::Length, SortMode::Bpm, SortMode::SetId];

    pub fn label(self) -> &'static str {
        match self {
            SortMode::Title => "Title",
            SortMode::Artist => "Artist",
            SortMode::Creator => "Mapper",
            SortMode::Stars => "Stars",
            SortMode::Length => "Length",
            SortMode::Bpm => "BPM",
            SortMode::SetId => "Newest",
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

/// stable's group tabs. Only some have data here: there are no collections or play history in the library, so
/// those two are shown disabled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GroupMode {
    Collections,
    RecentlyPlayed,
    Artist,
    Difficulty,
    None,
}

impl GroupMode {
    pub const ALL: [GroupMode; 5] = [GroupMode::Collections, GroupMode::RecentlyPlayed, GroupMode::Artist, GroupMode::Difficulty, GroupMode::None];

    pub fn label(self) -> &'static str {
        match self {
            GroupMode::Collections => "Collections",
            GroupMode::RecentlyPlayed => "Recently Played",
            GroupMode::Artist => "By Artist",
            GroupMode::Difficulty => "By Difficulty",
            GroupMode::None => "No Grouping",
        }
    }

    /// False for the groups the library has no data for.
    pub fn available(self) -> bool {
        !matches!(self, GroupMode::Collections | GroupMode::RecentlyPlayed)
    }

    /// The order a group puts the sets in (shortcut: no collapsible group headers yet; By Artist sorts by artist and
    /// By Difficulty by stars).
    pub fn order(self) -> Option<SortMode> {
        match self {
            GroupMode::Artist => Some(SortMode::Artist),
            GroupMode::Difficulty => Some(SortMode::Stars),
            _ => None,
        }
    }
}

pub(crate) struct SetInfo {
    /// Lower case `title \n artist \n creator`.
    pub hay: String,
    pub title_l: String,
    pub artist_l: String,
    pub creator_l: String,
    pub online_id: Option<u64>,
    /// Index of the first difficulty in `Model::diffs`.
    pub first: u32,
    pub count: u16,
    pub max_stars: f64,
    pub max_len: f64,
    pub max_bpm: f64,
}

pub(crate) struct DiffInfo {
    pub name_l: String,
    pub stars: Option<f64>,
    pub bpm: f64,
    pub len: f64,
}

/// One set in the filtered list: its difficulties are `pool[start..start + len]`, as indices into the set.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Group {
    pub set: u32,
    pub start: u32,
    pub len: u16,
}

pub(crate) struct Model {
    pub sets: Vec<SetInfo>,
    pub diffs: Vec<DiffInfo>,
    /// For every set, its difficulty indices (within the set) sorted by stars, at `first..first + count`.
    pub by_stars: Vec<u16>,
    orders: [Option<Vec<u32>>; 7],
}

/// Header numbers of a difficulty, or NaN when the file could not be read.
pub(crate) type HeaderCache = HashMap<DifficultyRef, [f32; 4]>;

impl Model {
    pub fn new(lib: &Library) -> Self {
        let mut sets = Vec::with_capacity(lib.sets().len());
        let mut diffs = Vec::new();
        let mut by_stars = Vec::new();
        for s in lib.sets() {
            let first = diffs.len() as u32;
            let (title_l, artist_l, creator_l) = (s.title.to_lowercase(), s.artist.to_lowercase(), s.creator.to_lowercase());
            let mut max_stars = 0.0f64;
            let (mut max_len, mut max_bpm) = (0.0f64, 0.0f64);
            for d in &s.difficulties {
                max_stars = max_stars.max(d.star_rating.unwrap_or(0.0));
                max_len = max_len.max(d.length_ms);
                max_bpm = max_bpm.max(d.bpm);
                diffs.push(DiffInfo { name_l: d.name.to_lowercase(), stars: d.star_rating, bpm: d.bpm, len: d.length_ms });
            }
            let mut idx: Vec<u16> = (0..s.difficulties.len() as u16).collect();
            idx.sort_by(|a, b| {
                let (da, db) = (&diffs[(first + *a as u32) as usize], &diffs[(first + *b as u32) as usize]);
                da.stars.unwrap_or(0.0).total_cmp(&db.stars.unwrap_or(0.0))
            });
            by_stars.extend(idx);
            sets.push(SetInfo {
                hay: format!("{title_l}\n{artist_l}\n{creator_l}"),
                title_l,
                artist_l,
                creator_l,
                online_id: s.online_id,
                first,
                count: s.difficulties.len() as u16,
                max_stars,
                max_len,
                max_bpm,
            });
        }
        Model { sets, diffs, by_stars, orders: Default::default() }
    }

    pub fn diff(&self, set: u32, di: u16) -> &DiffInfo {
        &self.diffs[(self.sets[set as usize].first + di as u32) as usize]
    }

    /// Set indices in the order of `mode`, computed once per mode.
    fn order(&mut self, mode: SortMode) -> Vec<u32> {
        let slot = mode.index();
        if self.orders[slot].is_none() {
            let mut v: Vec<u32> = (0..self.sets.len() as u32).collect();
            let sets = &self.sets;
            let cmp = |a: &u32, b: &u32| -> Ordering {
                let (x, y) = (&sets[*a as usize], &sets[*b as usize]);
                let primary = match mode {
                    SortMode::Title => x.title_l.cmp(&y.title_l),
                    SortMode::Artist => x.artist_l.cmp(&y.artist_l).then_with(|| x.title_l.cmp(&y.title_l)),
                    SortMode::Creator => x.creator_l.cmp(&y.creator_l),
                    SortMode::Stars => x.max_stars.total_cmp(&y.max_stars),
                    SortMode::Length => x.max_len.total_cmp(&y.max_len),
                    SortMode::Bpm => x.max_bpm.total_cmp(&y.max_bpm),
                    SortMode::SetId => y.online_id.unwrap_or(0).cmp(&x.online_id.unwrap_or(0)),
                };
                primary.then_with(|| x.title_l.cmp(&y.title_l)).then_with(|| a.cmp(b))
            };
            v.sort_by(cmp);
            self.orders[slot] = Some(v);
        }
        self.orders[slot].clone().unwrap_or_default()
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
    ) {
        groups.clear();
        pool.clear();
        pending.clear();
        let mut order = self.order(mode);
        if reverse {
            order.reverse();
        }
        let need_header = crit.needs_header();
        let mut set_bits: Vec<bool> = vec![false; crit.terms.len()];
        for &si in &order {
            let s = &self.sets[si as usize];
            if crit.artist.as_ref().is_some_and(|f| !f.matches(&s.artist_l))
                || crit.title.as_ref().is_some_and(|f| !f.matches(&s.title_l))
                || crit.creator.as_ref().is_some_and(|f| !f.matches(&s.creator_l))
            {
                continue;
            }
            // Per term: does it match a field shared by the whole set?
            for (i, t) in crit.terms.iter().enumerate() {
                set_bits[i] = t.matches_set(&s.hay, &s.title_l, &s.artist_l, &s.creator_l);
            }
            let number_hit = crit.search_number.is_some_and(|n| s.online_id.is_some_and(|id| id as i64 == n));
            let start = pool.len() as u32;
            for k in 0..s.count {
                let di = self.by_stars[(s.first + k as u32) as usize];
                let d = &self.diffs[(s.first + di as u32) as usize];
                let text_ok = number_hit || crit.terms.iter().enumerate().all(|(i, t)| set_bits[i] || t.matches(&d.name_l));
                if !text_ok {
                    continue;
                }
                if crit.diff.as_ref().is_some_and(|f| !f.matches(&d.name_l)) {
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
                groups.push(Group { set: si, start, len: len as u16 });
            }
        }
    }
}
