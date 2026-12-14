//! Where things are on the window, and the arithmetic of the list rows.
//!
//! Content coordinates run down the list from 0. Every set is one row of `set_h`. The selected set is followed by
//! one row of `diff_h` per difficulty. Everything here is O(1) in the number of sets, so a frame costs by the
//! rows on screen, not by the library.
// stable: 14–21 and 31 (dropdowns, options, collapsed headers and list spacing).

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px < self.x + self.w && py >= self.y && py < self.y + self.h
    }

    pub fn center(&self) -> [f32; 2] {
        [self.x + self.w / 2.0, self.y + self.h / 2.0]
    }
}

/// Window layout for one size. Everything is designed for 1920 x 1080 (osu! stable's song select, measured from
/// screenshots of it) and `s` scales it: `s` is the window height over 1080, `k` (text, pictures) the height over 768;
/// the two differ by the constant 1080 / 768, so every size follows the height alone. Elements sit at the edges
/// they are anchored to (left info top left, tabs and list right, bars bottom), so a wider or narrower window only
/// moves the gap between them.
/// STRONG for stable (its UI is a 1024 x 768 field scaled by height; widescreen only adds width); the clamp by width
/// that used to be here made `s` and `k` disagree below 1700 / 1080 aspect (4:3: boxes small, text big).
#[derive(Clone, Copy, Debug)]
pub struct Geo {
    pub w: f32,
    pub h: f32,
    pub s: f32,
    /// Window pixels per base pixel of stable's 768 high space.
    pub k: f32,
    /// The list column: from the top bar down to the bottom bar, from the left edge of the widest panel to the right
    /// edge of the window.
    pub list: Rect,
    /// Height of a row slot (a panel and the gap under it), for sets and for difficulties.
    pub set_h: f32,
    pub diff_h: f32,
    /// Height of a panel inside its slot.
    pub panel_h: f32,
    /// Space above the first row and below the last one: the distance from the top of the list to the focus line, so
    /// the first and the last row can both reach the focus line.
    pub gap: f32,
    /// Window y of the line the selected row is scrolled to.
    pub focus_y: f32,
    pub top_bar_h: f32,
    pub bottom_bar_y: f32,
}

/// Measured from stable at 1920 x 1080 (see `look.rs` and the table in `draw.rs`).
pub mod m {
    pub const LIST_TOP: f32 = 115.0;
    pub const LIST_BOTTOM: f32 = 955.0;
    /// The bend in the list is centred here. Settled slots have their midpoint 11px above
    /// this line (20, 21, 31), with the picture's centre a further 5px above the slot midpoint.
    pub const FOCUS_Y: f32 = 511.0;
    pub const PITCH: f32 = 130.4;
    pub const PANEL_H: f32 = 120.0;
    /// Left edge of the selected panel.
    pub const PANEL_X: f32 = 1058.0;
}

impl Geo {
    pub fn new(width: u32, height: u32) -> Geo {
        let (w, h) = (width.max(1) as f32, height.max(1) as f32);
        let s = (h / 1080.0).max(0.3);
        let top_bar_h = m::LIST_TOP * s;
        let bottom_bar_y = h - (1080.0 - m::LIST_BOTTOM) * s;
        let x0 = (w - 900.0 * s).max(0.0);
        let list = Rect { x: x0, y: top_bar_h, w: w - x0, h: (bottom_bar_y - top_bar_h).max(1.0) };
        let focus_y = top_bar_h + (m::FOCUS_Y - m::LIST_TOP) * s;
        Geo { w, h, s, k: h / 768.0, list, set_h: 108.0 * s, diff_h: m::PITCH * s, panel_h: m::PANEL_H * s, gap: focus_y - top_bar_h, focus_y, top_bar_h, bottom_bar_y }
    }

    /// The geometry the mods screen is laid out with: the same, but never wider than the window, because that screen is
    /// a 1920 wide field centred in the window (as a whole; stable's own rule at windows narrower than 16:9 is not
    /// known). Equal to `self` at 16:9 and wider.
    /// // shortcut: scaled down uniformly to fit the width and kept at the top; upgrade if stable's behaviour is measured.
    pub fn for_overlay(&self) -> Geo {
        let fit = (self.w / 1920.0).min(self.s);
        Geo { s: fit, k: self.k * fit / self.s, ..*self }
    }

    /// x from the right edge: stable's right side items keep their distance from the window's right edge.
    pub fn rx(&self, v: f32) -> f32 {
        self.w - (1920.0 - v) * self.s
    }

    /// The i-th group tab under the Group and Sort boxes, at the top right.
    pub fn tab(&self, i: usize) -> Rect {
        let s = self.s;
        Rect { x: self.rx(1038.0 + 166.5 * i as f32), y: 80.0 * s, w: 166.5 * s, h: 28.0 * s }
    }

    pub fn group_box(&self) -> Rect {
        Rect { x: self.rx(1250.0), y: 40.0 * self.s, w: 270.0 * self.s, h: 32.0 * self.s }
    }

    pub fn sort_box(&self) -> Rect {
        Rect { x: self.rx(1630.0), y: 40.0 * self.s, w: 268.0 * self.s, h: 32.0 * self.s }
    }

    /// The "Global Ranking" box at the left, below the info block.
    pub fn ranking_box(&self) -> Rect {
        Rect { x: 10.0 * self.s, y: 165.0 * self.s, w: 433.0 * self.s, h: 33.0 * self.s }
    }

    /// Row `i` of the drop-down list under `bx`.
    pub fn dd_item(&self, bx: Rect, i: usize) -> Rect {
        let h = 36.9 * self.s;
        Rect { x: bx.x, y: bx.y + bx.h + 6.0 * self.s + i as f32 * h, w: bx.w, h }
    }

    /// 16-options-window: six 79 px buttons, centred at x962 on a 112.5 px pitch.
    pub fn bm_item(&self, i: usize, n: usize) -> Rect {
        let w = (1018.0 * self.s).min(self.w * 0.95);
        let y = 518.5 + (i as f32 - (n - 1) as f32 / 2.0) * 112.5;
        Rect { x: (self.w - w) / 2.0 + 2.0 * self.s, y: y * self.s, w, h: 79.0 * self.s }
    }

    /// The buttons of the bottom bar.
    pub fn mode_btn(&self) -> Rect {
        self.bottom_btn(316.0, 122.0)
    }
    pub fn mods_btn(&self) -> Rect {
        self.bottom_btn(445.0, 103.0)
    }
    pub fn random_btn(&self) -> Rect {
        self.bottom_btn(553.0, 103.0)
    }
    pub fn options_btn(&self) -> Rect {
        self.bottom_btn(661.0, 104.0)
    }
    fn bottom_btn(&self, x: f32, w: f32) -> Rect {
        let y = self.h - 127.0 * self.s;
        Rect { x: x * self.s, y, w: w * self.s, h: self.h - y }
    }
    pub fn back_btn(&self) -> Rect {
        Rect { x: 0.0, y: self.h - 83.0 * self.s, w: 132.0 * self.s, h: 63.0 * self.s }
    }
    /// The osu! cookie at the bottom right: its centre and radius.
    pub fn cookie(&self) -> ([f32; 2], f32) {
        ([self.w - 88.0 * self.s, self.h - 67.0 * self.s], 172.0 * self.s)
    }

    /// Left edge of a panel whose middle is at window y `cy`: panels bend away from the selected one, as stable's do
    /// (measured: a straight slope of about 0.158 px per px of distance for difficulties, 0.13 to 0.16 for closed
    /// sets, which also sit about 100 px further right).
    pub fn panel_x(&self, cy: f32, set: bool) -> f32 {
        let s = self.s;
        let d = (cy - self.focus_y) / s;
        let off = if set {
            if d >= 0.0 { (120.0 + 0.134 * (d - 130.0)).max(0.0) } else { (134.0 + 0.16 * (-d - 131.0)).max(0.0) }
        } else if d >= 0.0 {
            (0.158 * d - 7.6).max(0.0)
        } else if -d < 131.0 {
            21.2 * (-d / 131.0)
        } else {
            0.158 * -d + 0.5
        };
        self.w - (1920.0 - m::PANEL_X - off) * s
    }
}

/// One row of the list: a closed set (by position in the filtered list) or a difficulty of the open set. The open set
/// has no row of its own: its difficulties stand in its place, as in stable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Set(usize),
    Diff(usize, usize),
}

/// The list's row arithmetic for `n` sets with set `sp` open and showing `sm` difficulties.
#[derive(Clone, Copy, Debug)]
pub struct Lay {
    pub geo: Geo,
    pub n: usize,
    pub sp: Option<usize>,
    pub sm: usize,
    /// The closed row sliding out and the extra room on each side of it (03 vs 31).
    pub hover: Option<(usize, f32)>,
}

impl Lay {
    // Closed panels overlap by 12px. Leave a full pitch before the expanded row.
    fn lead(&self) -> f32 {
        if self.sp.is_some_and(|p| p > 0) { self.geo.diff_h - self.geo.set_h } else { 0.0 }
    }

    fn hover_gap(&self, i: usize) -> f32 {
        let Some((row, gap)) = self.hover else { return 0.0 };
        match i.cmp(&row) {
            std::cmp::Ordering::Less => -gap,
            std::cmp::Ordering::Equal => 0.0,
            std::cmp::Ordering::Greater => gap,
        }
    }

    fn open_h(&self) -> f32 {
        self.sm as f32 * self.geo.diff_h
    }

    /// Top of set `g`'s row. For the open set this is where its difficulties start.
    pub fn set_y(&self, g: usize) -> f32 {
        let after = self.sp.is_some_and(|p| p < g);
        let before = if after { g - 1 } else { g };
        let lead = if self.sp.is_some_and(|p| p <= g) { self.lead() } else { 0.0 };
        before as f32 * self.geo.set_h + self.hover_gap(g) + lead + if after { self.open_h() } else { 0.0 }
    }

    pub fn diff_y(&self, k: usize) -> f32 {
        let p = self.sp.unwrap_or(0);
        self.set_y(p) + k as f32 * self.geo.diff_h
    }

    pub fn row_y(&self, r: Row) -> f32 {
        match r {
            Row::Set(g) => self.set_y(g),
            Row::Diff(_, k) => self.diff_y(k),
        }
    }

    pub fn row_h(&self, r: Row) -> f32 {
        match r {
            Row::Set(_) => self.geo.set_h,
            Row::Diff(..) => self.geo.diff_h,
        }
    }

    pub fn content_h(&self) -> f32 {
        self.hover_gap(self.n) + if self.sp.is_some() {
            (self.n.saturating_sub(1)) as f32 * self.geo.set_h + self.open_h() + self.lead()
        } else {
            self.n as f32 * self.geo.set_h
        }
    }

    /// Distance the list can scroll.
    pub fn max_scroll(&self) -> f32 {
        (self.content_h() + 2.0 * self.geo.gap - self.geo.list.h).max(0.0)
    }

    /// The row at content y `cy`, or `None` outside the list.
    pub fn row_at(&self, cy: f32) -> Option<Row> {
        if cy < 0.0 || cy >= self.content_h() || self.n == 0 {
            return None;
        }
        if let Some((i, gap)) = self.hover {
            let mut base = *self;
            base.hover = None;
            let top = base.set_y(i);
            return if cy < top {
                base.row_at((cy + gap).min(top - 0.01))
            } else if cy < top + self.geo.set_h + gap {
                Some(Row::Set(i))
            } else {
                base.row_at(cy - gap)
            };
        }
        let g = &self.geo;
        let Some(p) = self.sp else { return Some(Row::Set(((cy / g.set_h) as usize).min(self.n - 1))) };
        let open_top = self.diff_y(0);
        if cy < open_top {
            Some(Row::Set(((cy / g.set_h) as usize).min(p - 1)))
        } else if cy < open_top + self.open_h() {
            Some(Row::Diff(p, (((cy - open_top) / g.diff_h) as usize).min(self.sm - 1)))
        } else {
            Some(Row::Set(((p + 1) + ((cy - open_top - self.open_h()) / g.set_h) as usize).min(self.n - 1)))
        }
    }

    pub fn next_row(&self, r: Row) -> Option<Row> {
        let after_set = |g: usize| {
            if self.sp == Some(g + 1) && self.sm > 0 {
                Some(Row::Diff(g + 1, 0))
            } else {
                (g + 1 < self.n).then_some(Row::Set(g + 1))
            }
        };
        match r {
            Row::Set(g) => after_set(g),
            Row::Diff(g, k) if k + 1 < self.sm => Some(Row::Diff(g, k + 1)),
            Row::Diff(g, _) => (g + 1 < self.n).then_some(Row::Set(g + 1)),
        }
    }

    /// Rows that touch the content span `[from, to)`, in order.
    pub fn rows_between(&self, from: f32, to: f32) -> RowIter {
        let first = self.row_at(from.max(0.0));
        RowIter { lay: *self, cur: first, to }
    }
}

pub struct RowIter {
    lay: Lay,
    cur: Option<Row>,
    to: f32,
}

impl Iterator for RowIter {
    type Item = Row;
    fn next(&mut self) -> Option<Row> {
        let r = self.cur?;
        if self.lay.row_y(r) >= self.to {
            return None;
        }
        self.cur = self.lay.next_row(r);
        Some(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lay(n: usize, sp: Option<usize>, sm: usize) -> Lay {
        Lay { geo: Geo::new(1280, 720), n, sp, sm, hover: None }
    }

    #[test]
    fn row_at_inverts_row_y() {
        let l = lay(100, Some(10), 5);
        let mut r = Some(Row::Set(0));
        let mut count = 0;
        while let Some(row) = r {
            let (y, h) = (l.row_y(row), l.row_h(row));
            assert_eq!(l.row_at(y + 0.01), Some(row));
            assert_eq!(l.row_at(y + h - 0.01), Some(row));
            r = l.next_row(row);
            count += 1;
        }
        assert_eq!(count, 104);
        assert_eq!(l.row_at(l.content_h()), None);
        assert_eq!(l.row_at(-1.0), None);
        let total: f32 = 98.0 * l.geo.set_h + 6.0 * l.geo.diff_h;
        assert!((l.content_h() - total).abs() < 1e-3);
    }

    #[test]
    fn sliding_a_closed_row_out_leaves_a_full_pitch_on_each_side() {
        let mut l = lay(10, Some(6), 4);
        let y = l.set_y(3);
        l.hover = Some((3, l.geo.diff_h - l.geo.set_h));
        assert_eq!(l.set_y(3), y);
        for i in [2, 3] {
            assert!((l.set_y(i + 1) - l.set_y(i) - l.geo.diff_h).abs() < 0.001);
        }
        for i in 1..10 {
            let row = if i == 6 { Row::Diff(i, 0) } else { Row::Set(i) };
            assert_eq!(l.row_at(l.row_y(row) + 1.0), Some(row));
        }
    }

    #[test]
    fn window_of_rows_is_small() {
        let l = lay(14_000, Some(7000), 8);
        let y = l.set_y(7000) - 100.0;
        let rows: Vec<_> = l.rows_between(y, y + l.geo.list.h).collect();
        let most = (l.geo.list.h / l.geo.diff_h).ceil() as usize + 2;
        assert!(!rows.is_empty() && rows.len() <= most, "{} rows", rows.len());
    }

    /// Sizes the user plays on or may: 16:10 (laptops), 16:9, 4:3, 21:9, and a 2560 x 1600 panel.
    const SIZES: [(u32, u32); 9] = [(1920, 1200), (1280, 800), (2560, 1600), (1024, 768), (2560, 1080), (1280, 720), (1920, 1080), (2560, 1440), (960, 540)];

    #[test]
    fn one_scale_from_the_height_and_edge_anchors() {
        for (w, h) in SIZES {
            let g = Geo::new(w, h);
            // One scale: height over 1080 for layout, over 768 for text and pictures, whatever the width.
            assert!((g.s - h as f32 / 1080.0).abs() < 1e-6, "{w}x{h}: s");
            assert!((g.k / g.s - 1080.0 / 768.0).abs() < 1e-4, "{w}x{h}: k and s disagree");
            // The left info block keeps its margin and top in scaled units; the bars sit on the bottom edge and
            // the right-hand controls keep their distance from the right edge.
            assert!((g.ranking_box().x - 10.0 * g.s).abs() < 1e-3 && (g.ranking_box().y - 165.0 * g.s).abs() < 1e-3);
            assert!((g.w - (g.sort_box().x + g.sort_box().w) - 22.0 * g.s).abs() < 1e-2, "{w}x{h}: sort box off the right edge");
            assert!((g.h - g.back_btn().y - 83.0 * g.s).abs() < 1e-2, "{w}x{h}: bottom bar");
            assert!((g.top_bar_h - 115.0 * g.s).abs() < 1e-3);
            assert!((g.h - g.bottom_bar_y - 125.0 * g.s).abs() < 1e-2);
        }
    }

    #[test]
    fn nothing_of_the_layout_leaves_the_window() {
        for (w, h) in SIZES {
            let g = Geo::new(w, h);
            let mut rects = vec![g.group_box(), g.sort_box(), g.ranking_box(), g.mode_btn(), g.mods_btn(), g.random_btn(), g.options_btn(), g.back_btn()];
            rects.extend((0..5).map(|i| g.tab(i)));
            for (i, r) in rects.iter().enumerate() {
                // The tabs may start left of the sort box but all must stay on screen.
                assert!(r.x >= -0.01 && r.y >= -0.01 && r.x + r.w <= g.w + 0.01 && r.y + r.h <= g.h + 0.01, "{w}x{h}: rect {i} {r:?} outside");
            }
            // Text anchors of the info block: the title baseline (26 units) and the left margin (6 units) are inside.
            assert!(6.0 * g.s > 0.0 && 26.0 * g.s < g.h);
            // The osu! cookie bleeds off the bottom right on purpose; its centre is inside.
            let (c, r) = g.cookie();
            assert!(c[0] > 0.0 && c[0] < g.w && c[1] > 0.0 && c[1] < g.h && r > 0.0);
        }
    }

    #[test]
    fn no_open_set_and_empty() {
        let l = lay(3, None, 0);
        assert_eq!(l.row_at(l.geo.set_h * 2.5), Some(Row::Set(2)));
        assert_eq!(lay(0, None, 0).row_at(0.0), None);
        assert_eq!(lay(0, None, 0).rows_between(0.0, 500.0).count(), 0);
    }

    #[test]
    fn layout_fits_common_sizes() {
        for (w, h) in SIZES {
            let g = Geo::new(w, h);
            assert!(g.list.x + g.list.w <= g.w + 0.01 && g.list.y + g.list.h <= g.bottom_bar_y + 0.01, "{w}x{h}");
            assert!(g.list.h > 5.0 * g.set_h, "{w}x{h}");
            assert!(g.panel_x(g.focus_y, false) >= g.w * 0.4, "{w}x{h}: the list stays on the right");
        }
    }

    #[test]
    fn open_set_has_no_header_row() {
        let l = lay(5, Some(2), 3);
        // Set(0), Set(1), Diff(2, 0..3), Set(3), Set(4)
        let mut r = Some(Row::Set(0));
        let mut rows = Vec::new();
        while let Some(x) = r {
            rows.push(x);
            r = l.next_row(x);
        }
        assert_eq!(rows.len(), 7);
        assert_eq!(rows[2], Row::Diff(2, 0));
        assert_eq!(rows[5], Row::Set(3));
        assert_eq!(l.set_y(3), l.geo.set_h + 4.0 * l.geo.diff_h);
        // the first row of a list whose first set is open is its first difficulty
        let l = lay(2, Some(0), 2);
        assert_eq!(l.row_at(1.0), Some(Row::Diff(0, 0)));
    }
}
