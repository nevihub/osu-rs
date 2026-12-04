//! The menu's state and input handling. Drawing is in `draw.rs`.

use crate::filter::{self, Criteria};
use crate::geo::{Geo, Lay, Row};
use crate::header::{parse_header, Header};
use crate::model::{Group, HeaderCache, Model, SortMode};
use crate::options::{Override, PlayOptions};
use crate::text::Fonts;
use osu_library::{DifficultyRef, Library, SetId};
use std::collections::HashMap;
use std::time::Instant;

/// Keys the menu understands. The app maps its window keys to these.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    /// Previous difficulty of the open set.
    Left,
    /// Next difficulty of the open set.
    Right,
    Enter,
    /// Clears the search; with an empty search it quits.
    Escape,
    Backspace,
    /// Clears the whole search.
    Delete,
    /// Next sort mode.
    Tab,
    /// Function keys, for the practice options:
    /// F1/F2 speed down/up, F3 Easy, F4 Hard Rock, F5 Hidden, F6 pick AR/CS/OD/HP, F7/F8 value down/up,
    /// F9 clear the picked value, F10 reverse the sort.
    F(u8),
}

/// What happened in the window.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// Typed text (not key presses): goes into the search box.
    Text(String),
    Key(Key),
    /// Mouse wheel in notches; positive scrolls the list up.
    Wheel(f32),
    MouseMove { x: f32, y: f32 },
    /// Left button pressed at the position.
    Click { x: f32, y: f32 },
    Resized { width: u32, height: u32 },
}

/// The chosen difficulty and options, to start playing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayRequest {
    pub difficulty: DifficultyRef,
    pub options: PlayOptions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub difficulty: DifficultyRef,
    /// The set differs from the previous selection (a preview needs restarting; a new difficulty of the same set
    /// does not).
    pub set_changed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Play(PlayRequest),
    SelectionChanged(Selection),
    /// Escape with an empty search.
    Quit,
}

/// Counters of the last `build`, for tests and speed checks.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub rows_built: usize,
    pub shapes: usize,
}

pub struct Menu<'a> {
    pub(crate) lib: &'a Library,
    pub(crate) model: Model,
    pub(crate) fonts: Fonts,
    pub(crate) query: String,
    pub(crate) crit: Criteria,
    pub(crate) sort: SortMode,
    pub(crate) reverse: bool,
    pub(crate) groups: Vec<Group>,
    pub(crate) pool: Vec<u16>,
    /// Position in `groups` of every set, `u32::MAX` when filtered out.
    pos_of_set: Vec<u32>,
    pub(crate) sel: Option<(u32, u16)>,
    reported: Option<(u32, u16)>,
    pub(crate) scroll: f32,
    target: f32,
    pub(crate) geo: Geo,
    pub(crate) mouse: Option<[f32; 2]>,
    pub(crate) caret_t: f32,
    pub(crate) options: PlayOptions,
    pub(crate) focus: Override,
    headers: HeaderCache,
    pending: Vec<DifficultyRef>,
    pending_done: usize,
    since_refilter: f32,
    pub(crate) details: HashMap<DifficultyRef, Option<Header>>,
    sel_age: f32,
    pub(crate) stats: Stats,
    /// Draw a dark backdrop over the whole window first. Turn it off to show something behind the menu.
    pub draw_backdrop: bool,
}

pub(crate) fn dref(set: u32, di: u16) -> DifficultyRef {
    DifficultyRef { set: SetId(set as usize), index: di as usize }
}

/// How long the selection must rest before its `.osu` is read for the details panel.
const DETAIL_DELAY: f32 = 0.06;
/// Time `update` may spend reading `.osu` headers for AR/CS/OD/HP filters, per call.
const SCAN_BUDGET_MS: f64 = 2.0;

impl<'a> Menu<'a> {
    pub fn new(lib: &'a Library) -> Self {
        let model = Model::new(lib);
        let n = model.sets.len();
        let mut m = Menu {
            lib,
            model,
            fonts: Fonts::new(),
            query: String::new(),
            crit: Criteria::default(),
            sort: SortMode::Title,
            reverse: false,
            groups: Vec::new(),
            pool: Vec::new(),
            pos_of_set: vec![u32::MAX; n],
            sel: None,
            reported: None,
            scroll: 0.0,
            target: 0.0,
            geo: Geo::new(1280, 720),
            mouse: None,
            caret_t: 0.0,
            options: PlayOptions::default(),
            focus: Override::Ar,
            headers: HashMap::new(),
            pending: Vec::new(),
            pending_done: 0,
            since_refilter: 0.0,
            details: HashMap::new(),
            sel_age: 0.0,
            stats: Stats::default(),
            draw_backdrop: true,
        };
        m.refilter(true);
        m.reported = m.sel;
        m
    }

    // ---- what the app can read and set ----

    /// The difficulty the cursor is on.
    pub fn selection(&self) -> Option<DifficultyRef> {
        self.sel.map(|(s, d)| dref(s, d))
    }

    /// Moves the cursor to `d` (a starting selection). A search that hides it is cleared. Returns false when the
    /// library has no such difficulty. Reports no action; the app reads `selection()` after.
    pub fn select(&mut self, d: DifficultyRef) -> bool {
        if self.lib.difficulty(d).is_none() {
            return false;
        }
        let (s, di) = (d.set.0 as u32, d.index as u16);
        if !self.in_list(s, di) {
            self.query.clear();
            self.refilter(true);
        }
        if !self.in_list(s, di) {
            return false;
        }
        self.sel = Some((s, di));
        self.reported = self.sel;
        self.reveal(true);
        self.scroll = self.target;
        true
    }

    pub fn options(&self) -> &PlayOptions {
        &self.options
    }

    pub fn set_options(&mut self, o: PlayOptions) {
        self.options = o;
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn set_query(&mut self, q: &str) {
        self.query = q.to_string();
        self.refilter(true);
    }

    pub fn sort(&self) -> SortMode {
        self.sort
    }

    pub fn set_sort(&mut self, mode: SortMode, reverse: bool) {
        self.sort = mode;
        self.reverse = reverse;
        self.refilter(true);
    }

    /// Sets and difficulties in the filtered list.
    pub fn result_counts(&self) -> (usize, usize) {
        (self.groups.len(), self.pool.len())
    }

    /// Filter keys the library cannot serve, as typed in the search so far.
    pub fn ignored_keys(&self) -> &[String] {
        &self.crit.ignored
    }

    pub fn stats(&self) -> Stats {
        self.stats
    }

    /// Current scroll position in pixels (content coordinates).
    pub fn scroll(&self) -> f32 {
        self.scroll
    }

    /// Where the scroll is heading.
    pub fn scroll_target(&self) -> f32 {
        self.target
    }

    // ---- list state ----

    fn in_list(&self, s: u32, di: u16) -> bool {
        let p = self.pos_of_set[s as usize];
        p != u32::MAX && {
            let g = self.groups[p as usize];
            self.pool[g.start as usize..g.start as usize + g.len as usize].contains(&di)
        }
    }

    pub(crate) fn sel_pos(&self) -> Option<usize> {
        let (s, _) = self.sel?;
        let p = self.pos_of_set[s as usize];
        (p != u32::MAX).then_some(p as usize)
    }

    pub(crate) fn lay(&self) -> Lay {
        let sp = self.sel_pos();
        Lay { geo: self.geo, n: self.groups.len(), sp, sm: sp.map_or(0, |p| self.groups[p].len as usize) }
    }

    pub(crate) fn group_diffs(&self, g: usize) -> &[u16] {
        let gr = self.groups[g];
        &self.pool[gr.start as usize..gr.start as usize + gr.len as usize]
    }

    fn stars_of(&self, s: u32, di: u16) -> f64 {
        self.model.diff(s, di).stars.unwrap_or(0.0)
    }

    /// Filters and sorts again. With `snap` the scroll jumps to keep the selection in view.
    fn refilter(&mut self, snap: bool) {
        self.crit = filter::parse(&self.query);
        let mut groups = std::mem::take(&mut self.groups);
        let mut pool = std::mem::take(&mut self.pool);
        let mut pending = std::mem::take(&mut self.pending);
        self.model.build_groups(
            &self.crit,
            self.sort,
            self.reverse,
            dref,
            &self.headers,
            &mut groups,
            &mut pool,
            &mut pending,
        );
        self.groups = groups;
        self.pool = pool;
        self.pending = pending;
        self.pending_done = 0;
        self.since_refilter = 0.0;
        self.pos_of_set.iter_mut().for_each(|p| *p = u32::MAX);
        for (i, g) in self.groups.iter().enumerate() {
            self.pos_of_set[g.set as usize] = i as u32;
        }
        let old = self.sel;
        // Keep the selection when it is still listed; else the nearest star rating in the first set.
        let keep = old.filter(|(s, d)| self.in_list(*s, *d));
        self.sel = match (keep, old) {
            (Some(k), _) => Some(k),
            (None, old) => {
                let want = old.map(|(s, d)| self.stars_of(s, d)).unwrap_or(0.0);
                let in_same_set = old.and_then(|(s, _)| {
                    let p = self.pos_of_set[s as usize];
                    (p != u32::MAX).then_some(p as usize)
                });
                let g = in_same_set.or(if self.groups.is_empty() { None } else { Some(0) });
                g.map(|g| self.nearest(g, want))
            }
        };
        if snap {
            self.reveal(true);
            self.scroll = self.target;
        } else {
            self.clamp_scroll();
        }
    }

    /// The difficulty of list position `g` whose stars are closest to `want`.
    fn nearest(&self, g: usize, want: f64) -> (u32, u16) {
        let set = self.groups[g].set;
        let best = self
            .group_diffs(g)
            .iter()
            .copied()
            .min_by(|a, b| (self.stars_of(set, *a) - want).abs().total_cmp(&(self.stars_of(set, *b) - want).abs()))
            .unwrap_or(0);
        (set, best)
    }

    fn clamp_scroll(&mut self) {
        let max = self.lay().max_scroll();
        self.target = self.target.clamp(0.0, max);
        self.scroll = self.scroll.clamp(0.0, max);
    }

    /// Chooses the scroll target so the open set and the chosen difficulty are in view. With `centre` the set also
    /// moves to the upper part of the list.
    fn reveal(&mut self, centre: bool) {
        let lay = self.lay();
        let Some(p) = lay.sp else {
            self.clamp_scroll();
            return;
        };
        let view = lay.geo.list.h - 2.0 * lay.geo.gap;
        let top = lay.set_y(p);
        let bottom = top + lay.geo.set_h + lay.sm as f32 * lay.geo.diff_h;
        let mut t = if centre { top - view * 0.3 } else { self.target };
        t = t.max(bottom - view).min(top);
        if let Some((_, d)) = self.sel
            && let Some(k) = self.group_diffs(p).iter().position(|x| *x == d)
        {
            let dtop = lay.diff_y(k);
            t = t.max(dtop + lay.geo.diff_h - view).min(dtop);
        }
        self.target = t.clamp(0.0, lay.max_scroll());
    }

    /// Changes the selection and keeps the rows on screen where they were: the rows below the old and new open sets
    /// move when one closes and another opens.
    fn set_selection(&mut self, new: Option<(u32, u16)>, centre: bool) {
        let before = self.lay();
        let anchor = before.row_at((self.scroll - before.geo.gap).max(0.0) + 0.5).map(|r| match r {
            Row::Set(g) | Row::Diff(g, _) => g,
        });
        let anchor_y = anchor.map(|g| before.set_y(g));
        self.sel = new;
        let after = self.lay();
        if let (Some(g), Some(y0)) = (anchor, anchor_y) {
            let shift = after.set_y(g) - y0;
            self.scroll += shift;
            self.target += shift;
        }
        self.clamp_scroll();
        self.reveal(centre);
    }

    fn select_group(&mut self, g: usize, centre: bool) {
        if g >= self.groups.len() {
            return;
        }
        let want = self.sel.map(|(s, d)| self.stars_of(s, d)).unwrap_or(0.0);
        let sel = self.nearest(g, want);
        self.set_selection(Some(sel), centre);
    }

    fn move_sets(&mut self, delta: isize) {
        if self.groups.is_empty() {
            return;
        }
        let cur = self.sel_pos().unwrap_or(0) as isize;
        let g = (cur + delta).clamp(0, self.groups.len() as isize - 1) as usize;
        if Some(g) != self.sel_pos() {
            self.select_group(g, true);
        }
    }

    fn move_diff(&mut self, delta: isize) {
        let (Some(p), Some((s, d))) = (self.sel_pos(), self.sel) else { return };
        let diffs = self.group_diffs(p);
        let k = diffs.iter().position(|x| *x == d).unwrap_or(0) as isize;
        let nk = (k + delta).clamp(0, diffs.len() as isize - 1) as usize;
        let nd = diffs[nk];
        if nd != d {
            self.set_selection(Some((s, nd)), false);
        }
    }

    fn page(&self) -> isize {
        ((self.geo.list.h / self.geo.set_h) as isize - 1).max(1)
    }

    // ---- input ----

    pub fn handle(&mut self, ev: Event) -> Vec<Action> {
        let mut out = Vec::new();
        match ev {
            Event::Text(t) => {
                let before = self.query.len();
                self.query.extend(t.chars().filter(|c| !c.is_control()));
                if self.query.len() != before {
                    self.query_changed();
                }
            }
            Event::Key(k) => self.key(k, &mut out),
            Event::Wheel(n) => {
                let max = self.lay().max_scroll();
                self.target = (self.target - n * self.geo.set_h * 1.5).clamp(0.0, max);
            }
            Event::MouseMove { x, y } => self.mouse = Some([x, y]),
            Event::Click { x, y } => {
                self.mouse = Some([x, y]);
                self.click(x, y, &mut out);
            }
            Event::Resized { width, height } => {
                self.geo = Geo::new(width, height);
                self.reveal(false);
                self.clamp_scroll();
            }
        }
        self.sync(&mut out);
        out
    }

    fn query_changed(&mut self) {
        self.caret_t = 0.0;
        self.refilter(true);
    }

    fn key(&mut self, k: Key, out: &mut Vec<Action>) {
        match k {
            Key::Up => self.move_sets(-1),
            Key::Down => self.move_sets(1),
            Key::PageUp => self.move_sets(-self.page()),
            Key::PageDown => self.move_sets(self.page()),
            Key::Home => self.move_sets(-(self.groups.len() as isize)),
            Key::End => self.move_sets(self.groups.len() as isize),
            Key::Left => self.move_diff(-1),
            Key::Right => self.move_diff(1),
            Key::Enter => self.play(out),
            Key::Escape => {
                if self.query.is_empty() {
                    out.push(Action::Quit);
                } else {
                    self.query.clear();
                    self.query_changed();
                }
            }
            Key::Backspace => {
                if self.query.pop().is_some() {
                    self.query_changed();
                }
            }
            Key::Delete => {
                if !self.query.is_empty() {
                    self.query.clear();
                    self.query_changed();
                }
            }
            Key::Tab => {
                self.sort = self.sort.next();
                self.refilter(true);
            }
            Key::F(n) => self.function_key(n),
        }
    }

    fn function_key(&mut self, n: u8) {
        match n {
            1 => self.options.step_speed(-1),
            2 => self.options.step_speed(1),
            3 => self.options.toggle_easy(),
            4 => self.options.toggle_hard_rock(),
            5 => self.options.toggle_hidden(),
            6 => self.focus = self.focus.next(),
            7 => self.step_focus(-1),
            8 => self.step_focus(1),
            9 => self.options.set(self.focus, None),
            10 => {
                self.reverse = !self.reverse;
                self.refilter(true);
            }
            _ => {}
        }
    }

    /// The map's own value of an override, when its `.osu` has been read; else 5.
    fn base_value(&self, o: Override) -> f32 {
        let h = self.selection().and_then(|d| match self.details.get(&d) {
            Some(Some(h)) => Some([h.ar, h.cs, h.od, h.hp]),
            _ => self.headers.get(&d).copied(),
        });
        match (h, o) {
            (Some(h), Override::Ar) if !h[0].is_nan() => h[0],
            (Some(h), Override::Cs) if !h[1].is_nan() => h[1],
            (Some(h), Override::Od) if !h[2].is_nan() => h[2],
            (Some(h), Override::Hp) if !h[3].is_nan() => h[3],
            _ => 5.0,
        }
    }

    fn step_focus(&mut self, steps: i32) {
        let base = self.base_value(self.focus);
        self.options.step_override(self.focus, steps, base);
    }

    fn play(&mut self, out: &mut Vec<Action>) {
        if let Some(d) = self.selection() {
            out.push(Action::Play(PlayRequest { difficulty: d, options: self.options }));
        }
    }

    fn click(&mut self, x: f32, y: f32, out: &mut Vec<Action>) {
        if let Some(chip) = self.chip_at(x, y) {
            self.press_chip(chip);
            return;
        }
        if self.geo.search.contains(x, y) {
            if self.sort_chip().contains(x, y) {
                self.sort = self.sort.next();
                self.refilter(true);
            }
            return;
        }
        if !self.geo.list.contains(x, y) {
            return;
        }
        let lay = self.lay();
        let cy = y - lay.geo.list.y - lay.geo.gap + self.scroll;
        match lay.row_at(cy) {
            Some(Row::Set(g)) => {
                if Some(g) != lay.sp {
                    self.select_group(g, false);
                }
            }
            Some(Row::Diff(g, k)) => {
                let d = self.group_diffs(g)[k];
                let set = self.groups[g].set;
                if self.sel == Some((set, d)) {
                    self.play(out);
                } else {
                    self.set_selection(Some((set, d)), false);
                }
            }
            None => {}
        }
    }

    // ---- time ----

    /// Advances smooth scrolling and the caret, reads the selected map's details once it rests, and works on any
    /// AR/CS/OD/HP filter for at most about 2 ms. Returns actions when the filter work changed the selection.
    pub fn update(&mut self, dt: f32) -> Vec<Action> {
        let dt = dt.clamp(0.0, 0.25);
        self.caret_t += dt;
        let k = 1.0 - (-dt * 16.0).exp();
        self.scroll += (self.target - self.scroll) * k;
        if (self.target - self.scroll).abs() < 0.3 {
            self.scroll = self.target;
        }
        self.sel_age += dt;
        if self.sel_age >= DETAIL_DELAY
            && let Some(d) = self.selection()
        {
            self.load_detail(d);
        }
        self.scan_headers(dt);
        let mut out = Vec::new();
        self.sync(&mut out);
        out
    }

    fn load_detail(&mut self, d: DifficultyRef) {
        if self.details.contains_key(&d) {
            return;
        }
        let h = self.lib.read_osu(d).ok().map(|b| parse_header(&b, true));
        if let Some(h) = h {
            self.headers.entry(d).or_insert([h.ar, h.cs, h.od, h.hp]);
        }
        self.details.insert(d, h);
    }

    /// Reads headers of difficulties waiting on an AR/CS/OD/HP filter.
    fn scan_headers(&mut self, dt: f32) {
        self.since_refilter += dt;
        if self.pending_done >= self.pending.len() {
            return;
        }
        let start = Instant::now();
        let mut read = 0usize;
        while self.pending_done < self.pending.len() && start.elapsed().as_secs_f64() * 1000.0 < SCAN_BUDGET_MS {
            let d = self.pending[self.pending_done];
            self.pending_done += 1;
            let v = match self.lib.read_osu(d) {
                Ok(b) => {
                    let h = parse_header(&b, false);
                    [h.ar, h.cs, h.od, h.hp]
                }
                Err(_) => [f32::NAN; 4],
            };
            self.headers.insert(d, v);
            read += 1;
        }
        let finished = self.pending_done >= self.pending.len();
        if read > 0 && (finished || self.since_refilter > 0.25) {
            self.refilter(false);
        }
    }

    /// Difficulties still waiting for their `.osu` to be read for an AR/CS/OD/HP filter.
    pub fn scanning(&self) -> usize {
        self.pending.len().saturating_sub(self.pending_done)
    }

    fn sync(&mut self, out: &mut Vec<Action>) {
        if self.sel != self.reported {
            if let Some((s, d)) = self.sel {
                out.push(Action::SelectionChanged(Selection {
                    difficulty: dref(s, d),
                    set_changed: self.reported.map(|r| r.0) != Some(s),
                }));
            }
            self.reported = self.sel;
            self.sel_age = 0.0;
        }
    }
}
