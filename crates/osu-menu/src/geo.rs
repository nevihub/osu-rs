//! Where things are on the window, and the arithmetic of the list rows.
//!
//! Content coordinates run down the list from 0. Every set is one row of `set_h`. The selected set is followed by
//! one row of `diff_h` per difficulty. Everything here is O(1) in the number of sets, so a frame costs by the
//! rows on screen, not by the library.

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

/// Window layout for one size. `s` is the scale from the 1280x720 design.
#[derive(Clone, Copy, Debug)]
pub struct Geo {
    pub w: f32,
    pub h: f32,
    pub s: f32,
    pub left: Rect,
    pub search: Rect,
    pub list: Rect,
    pub opts: Rect,
    pub set_h: f32,
    pub diff_h: f32,
    /// Space above the first row and below the last one, also the width of the fade at the list edges.
    pub gap: f32,
}

impl Geo {
    pub fn new(width: u32, height: u32) -> Geo {
        let (w, h) = (width.max(1) as f32, height.max(1) as f32);
        let s = (w / 1280.0).min(h / 720.0).max(0.4);
        let pad = 20.0 * s;
        let opts_h = 64.0 * s;
        let opts = Rect { x: pad, y: h - pad - opts_h, w: w - 2.0 * pad, h: opts_h };
        let left_w = (440.0 * s).min(w * 0.4);
        let col_top = pad;
        let col_bottom = opts.y - 12.0 * s;
        let left = Rect { x: pad, y: col_top, w: left_w, h: col_bottom - col_top };
        let rx = pad * 2.0 + left_w;
        let rw = (w - rx - pad).max(1.0);
        let bar_h = 46.0 * s;
        let search = Rect { x: rx, y: col_top, w: rw, h: bar_h };
        let list = Rect { x: rx, y: col_top + bar_h + 4.0 * s, w: rw, h: (col_bottom - col_top - bar_h - 4.0 * s).max(1.0) };
        Geo { w, h, s, left, search, list, opts, set_h: 62.0 * s, diff_h: 44.0 * s, gap: 14.0 * s }
    }
}

/// One row of the list: a set (by position in the filtered list) or a difficulty of the selected set.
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
}

impl Lay {
    fn open_h(&self) -> f32 {
        self.sm as f32 * self.geo.diff_h
    }

    pub fn set_y(&self, g: usize) -> f32 {
        let after = self.sp.is_some_and(|p| p < g);
        g as f32 * self.geo.set_h + if after { self.open_h() } else { 0.0 }
    }

    pub fn diff_y(&self, k: usize) -> f32 {
        let p = self.sp.unwrap_or(0);
        (p + 1) as f32 * self.geo.set_h + k as f32 * self.geo.diff_h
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
        self.n as f32 * self.geo.set_h + self.open_h()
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
        let g = &self.geo;
        let Some(p) = self.sp else { return Some(Row::Set(((cy / g.set_h) as usize).min(self.n - 1))) };
        let open_top = (p + 1) as f32 * g.set_h;
        if cy < open_top {
            Some(Row::Set((cy / g.set_h) as usize))
        } else if cy < open_top + self.open_h() {
            Some(Row::Diff(p, (((cy - open_top) / g.diff_h) as usize).min(self.sm - 1)))
        } else {
            Some(Row::Set(((p + 1) + ((cy - open_top - self.open_h()) / g.set_h) as usize).min(self.n - 1)))
        }
    }

    pub fn next_row(&self, r: Row) -> Option<Row> {
        let after_set = |g: usize| (g + 1 < self.n).then_some(Row::Set(g + 1));
        match r {
            Row::Set(g) if self.sp == Some(g) && self.sm > 0 => Some(Row::Diff(g, 0)),
            Row::Set(g) => after_set(g),
            Row::Diff(g, k) if k + 1 < self.sm => Some(Row::Diff(g, k + 1)),
            Row::Diff(g, _) => after_set(g),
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
        Lay { geo: Geo::new(1280, 720), n, sp, sm }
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
        assert_eq!(count, 105);
        assert_eq!(l.row_at(l.content_h()), None);
        assert_eq!(l.row_at(-1.0), None);
        let total: f32 = 100.0 * l.geo.set_h + 5.0 * l.geo.diff_h;
        assert!((l.content_h() - total).abs() < 1e-3);
    }

    #[test]
    fn window_of_rows_is_small() {
        let l = lay(14_000, Some(7000), 8);
        let y = l.set_y(7000) - 100.0;
        let rows: Vec<_> = l.rows_between(y, y + l.geo.list.h).collect();
        let most = (l.geo.list.h / l.geo.diff_h).ceil() as usize + 2;
        assert!(!rows.is_empty() && rows.len() <= most, "{} rows", rows.len());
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
        for (w, h) in [(1280, 720), (1920, 1080), (2560, 1440), (960, 540)] {
            let g = Geo::new(w, h);
            assert!(g.left.x + g.left.w < g.search.x, "{w}x{h}");
            assert!(g.search.x + g.search.w <= g.w && g.list.y + g.list.h <= g.opts.y, "{w}x{h}");
            assert!(g.list.h > 2.0 * g.set_h, "{w}x{h}");
        }
    }
}
