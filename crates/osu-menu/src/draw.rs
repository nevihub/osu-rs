//! Drawing the menu into a `Scene`, laid out like osu! stable's song select (1920 x 1080 design, scaled by `Geo::s`).

use crate::geo::{Geo, Lay, Rect, Row};
use crate::menu::Menu;
use crate::model::SortMode;
use crate::options::Override;
use crate::overlay::{self, OvItem, Stepper};
use crate::ui::{alpha, mix, Img, Painter, Ui, Weight};
use osu_library::SetId;
use osu_render::{rgb8, Align, Blend, Color, Scene};

const BLUE_LINE: Color = rgb8(49, 94, 237);
const WHITE: Color = [1.0, 1.0, 1.0, 1.0];
const BLACK: Color = [0.0, 0.0, 0.0, 1.0];
const SET_STOPS: [(f32, Color); 3] = [(0.0, rgb8(189, 59, 123)), (0.45, rgb8(226, 71, 144)), (1.0, rgb8(214, 66, 136))];
const DIFF_STOPS: [(f32, Color); 3] = [(0.0, rgb8(3, 114, 176)), (0.45, rgb8(6, 145, 224)), (1.0, rgb8(1, 134, 210))];
const SEL_STOPS: [(f32, Color); 3] = [(0.0, rgb8(181, 180, 183)), (0.4, rgb8(249, 244, 241)), (1.0, rgb8(221, 214, 211))];
const TAB_RED: Color = rgb8(218, 21, 60);
const GREEN: Color = rgb8(130, 230, 40);
const LABEL_BLUE: Color = rgb8(92, 168, 232);

fn fmt_len(ms: f64) -> String {
    if ms <= 0.0 {
        return "--:--".into();
    }
    let s = (ms / 1000.0).round() as u64;
    format!("{:02}:{:02}", s / 60, s % 60)
}

fn fmt_bpm(b: f64) -> String {
    if b <= 0.0 {
        "-".into()
    } else if (b - b.round()).abs() < 0.05 {
        format!("{b:.0}")
    } else {
        format!("{b:.1}")
    }
}

fn tab_label(m: SortMode) -> &'static str {
    match m {
        SortMode::Title => "By Title",
        SortMode::Artist => "By Artist",
        SortMode::Creator => "By Mapper",
        SortMode::Stars => "By Stars",
        SortMode::Length => "By Length",
        SortMode::Bpm => "By BPM",
        SortMode::SetId => "Newest",
    }
}

/// A row to draw, with what it needs from the library and the picture slots.
struct RowDraw {
    row: Row,
    y: f32,
    hovered: bool,
    selected: bool,
    thumb: Option<Img>,
    title: String,
    artist: String,
    creator: String,
    diff: String,
    stars: Option<f64>,
}

impl Menu<'_> {
    /// The row whose panel is under the window point, if any. A panel is only where it is drawn: its left edge bends
    /// with its height.
    pub(crate) fn row_at_point(&self, lay: &Lay, x: f32, y: f32) -> Option<Row> {
        let g = &lay.geo;
        if y < g.list.y || y >= g.bottom_bar_y {
            return None;
        }
        let cy = y - g.list.y - g.gap + self.scroll;
        let row = lay.row_at(cy)?;
        let ry = g.list.y + g.gap + lay.row_y(row) - self.scroll;
        if cy - lay.row_y(row) > g.panel_h || x < g.panel_x(ry + g.panel_h / 2.0, matches!(row, Row::Set(_))) {
            return None;
        }
        Some(row)
    }

    /// Draws the menu for a window of `width` x `height` pixels. Adds to `scene` and leaves it in window space off.
    pub fn build(&mut self, scene: &mut Scene, width: u32, height: u32) {
        if (width as f32, height as f32) != (self.geo.w, self.geo.h) {
            self.handle_resize(width, height);
        }
        let start_len = scene.len();
        scene.set_window_space(true);
        let g = self.geo;
        let lay = self.lay();

        // What the picture slots should hold, and the rows on screen.
        if let Some((s, d)) = self.sel {
            let set = &self.lib.sets()[s as usize];
            if let Some(diff) = set.difficulties.get(d as usize) {
                self.images.want_background(s as usize, SetId(s as usize), &diff.background_file);
            }
        }
        let mouse = self.mouse;
        let hover_row = if self.overlay { None } else { mouse.and_then(|[mx, my]| self.row_at_point(&lay, mx, my)) };
        let from = self.scroll - g.gap - g.set_h;
        let to = self.scroll - g.gap + g.list.h;
        let rows_iter: Vec<Row> = lay.rows_between(from, to).collect();
        let sel_d = self.selection();
        let mut rows = Vec::with_capacity(rows_iter.len());
        for row in rows_iter {
            let y = g.list.y + g.gap + lay.row_y(row) - self.scroll;
            if y + g.panel_h < g.top_bar_h || y > g.bottom_bar_y {
                continue;
            }
            let gi = match row {
                Row::Set(gi) | Row::Diff(gi, _) => gi,
            };
            let grp = self.groups[gi];
            let set = &self.lib.sets()[grp.set as usize];
            let mut rd = RowDraw {
                row,
                y,
                hovered: hover_row == Some(row),
                selected: false,
                thumb: None,
                title: set.title.clone(),
                artist: set.artist.clone(),
                creator: set.creator.clone(),
                diff: String::new(),
                stars: None,
            };
            let first_file = match row {
                Row::Set(_) => set.difficulties.iter().map(|d| d.background_file.as_str()).find(|f| !f.is_empty()).unwrap_or(""),
                Row::Diff(_, k) => {
                    let di = self.pool[grp.start as usize + k];
                    let d = &set.difficulties[di as usize];
                    rd.diff = d.name.clone();
                    rd.stars = d.star_rating;
                    rd.selected = sel_d.is_some_and(|s| s.set.0 == grp.set as usize && s.index == di as usize);
                    if d.background_file.is_empty() {
                        set.difficulties.iter().map(|d| d.background_file.as_str()).find(|f| !f.is_empty()).unwrap_or("")
                    } else {
                        d.background_file.as_str()
                    }
                }
            };
            rd.thumb = self.images.thumb(grp.set as usize, SetId(grp.set as usize), first_file);
            rows.push(rd);
        }
        let rows_built = rows.len();
        let bg = self.images.background();

        // The left block's facts.
        let info = sel_d.and_then(|d| self.lib.difficulty(d)).map(|(set, d)| {
            let header = sel_d.and_then(|sd| self.details.get(&sd).copied());
            (set.title.clone(), set.artist.clone(), set.creator.clone(), d.name.clone(), d.length_ms, d.bpm, d.star_rating, header)
        });
        let opts = self.options;
        let base_vals: Vec<(Override, f32)> = Override::ALL.iter().map(|o| (*o, self.base_value(*o))).collect();
        let (sort, reverse, query) = (self.sort, self.reverse, self.query.clone());
        let counts = self.result_counts();
        let total = self.model.sets.len();
        let scanning = self.scanning();
        let ignored = self.crit.ignored.clone();
        let caret_on = (self.caret_t % 1.0) < 0.6;
        let (scroll, max_scroll) = (self.scroll, lay.max_scroll());
        let focus = self.focus;
        let overlay_t = self.overlay_t;
        let backdrop = self.draw_backdrop;
        let empty = self.groups.is_empty();

        let mut p = Painter { scene, fonts: &mut self.fonts, ui: self.ui.as_ref() };
        // Behind everything: the map's picture, dimmed.
        if backdrop {
            p.rect(0.0, 0.0, g.w, g.h, rgb8(14, 16, 26));
            if let Some((cur, prev, fade)) = bg {
                let dim = 0.78;
                if let Some(prev) = prev {
                    p.cover(prev, 0.0, 0.0, g.w, g.h, [dim, dim, dim, 1.0]);
                }
                p.cover(cur, 0.0, 0.0, g.w, g.h, [dim, dim, dim, if prev.is_some() { fade } else { 1.0 }]);
            }
        }
        for rd in &rows {
            draw_row(&mut p, &g, rd);
        }
        if empty {
            let msg = if scanning > 0 { "Reading map files for the AR/CS/OD/HP filter..." } else { "No maps match" };
            let c = g.list.center();
            p.text(c[0], c[1], 34.0 * g.s, WHITE, Align::Center, Weight::Regular, msg, g.list.w);
        }
        draw_scroll(&mut p, &g, scroll, max_scroll);
        draw_search(&mut p, &g, &query, caret_on, counts, total, scanning, &ignored);
        draw_top(&mut p, &g, info.as_ref(), &opts, sort, reverse);
        draw_bottom(&mut p, &g, &opts, mouse, focus);
        if overlay_t > 0.001 {
            draw_overlay(&mut p, &g, &opts, &base_vals, mouse, overlay_t);
        }
        scene.set_window_space(false);
        self.stats.rows_built = rows_built;
        self.stats.shapes = scene.len() - start_len;
    }

    fn handle_resize(&mut self, width: u32, height: u32) {
        // `handle(Event::Resized)` does the same; this keeps `build` correct if the app only passes sizes to it.
        let _ = self.handle(crate::menu::Event::Resized { width, height });
    }
}

fn draw_row(p: &mut Painter, g: &Geo, rd: &RowDraw) {
    let s = g.s;
    let set = matches!(rd.row, Row::Set(_));
    let x = g.panel_x(rd.y + g.panel_h / 2.0, set) - if rd.hovered { 30.0 * s } else { 0.0 };
    let (y, h) = (rd.y, g.panel_h);
    let w = g.w - x + 40.0 * s;
    let stops: &[(f32, Color)] = if set { &SET_STOPS } else if rd.selected { &SEL_STOPS } else { &DIFF_STOPS };
    p.vgrad(x, y, w, h, stops);
    if rd.hovered {
        p.rect(x, y, w, h, [1.0, 1.0, 1.0, 0.10]);
    }
    let thumb_w = 160.0 * s;
    match rd.thumb {
        Some(img) => p.cover(img, x, y, thumb_w, h, WHITE),
        None => p.rect(x, y, thumb_w, h, [1.0, 1.0, 1.0, 0.14]),
    }
    let tx = x + 181.0 * s;
    let max_w = (g.w - tx - 30.0 * s).max(10.0);
    let (title_col, sub_col) = if set {
        (WHITE, WHITE)
    } else if rd.selected {
        (BLACK, BLACK)
    } else {
        ([1.0, 1.0, 1.0, 0.30], [1.0, 1.0, 1.0, 0.30])
    };
    p.text(tx, y + 23.0 * s, 31.0 * s, title_col, Align::Left, Weight::Regular, &rd.title, max_w);
    if set {
        p.text(tx, y + 49.0 * s, 24.0 * s, sub_col, Align::Left, Weight::Regular, &format!("{} // {}", rd.artist, rd.creator), max_w);
        return;
    }
    p.text(tx, y + 49.0 * s, 24.0 * s, sub_col, Align::Left, Weight::Regular, &format!("{} // {}", rd.artist, rd.creator), max_w);
    let name_col = if rd.selected { BLACK } else { WHITE };
    p.text(tx, y + 75.0 * s, 24.0 * s, name_col, Align::Left, Weight::Bold, &rd.diff, max_w);
    draw_stars(p, g, tx + 13.0 * s, y + 102.0 * s, rd.stars.unwrap_or(0.0), if rd.selected { BLACK } else { WHITE });
}

/// Ten star slots: whole stars full size, the next one by its fraction, the rest small and faint.
fn draw_stars(p: &mut Painter, g: &Geo, x0: f32, cy: f32, stars: f64, col: Color) {
    let s = g.s;
    for i in 0..10 {
        let cx = x0 + 38.0 * s * i as f32;
        let v = (stars - i as f64).clamp(0.0, 1.0) as f32;
        let (size, a) = if v >= 1.0 { (26.0, 1.0) } else if v > 0.0 { (11.0 + 15.0 * v, 1.0) } else { (11.0, 0.40) };
        let c = alpha(col, a);
        match p.ui.and_then(|u| u.star) {
            Some(img) => p.scene.sprite(img.id, [0.0, 0.0, img.size[0], img.size[1]], [cx, cy], [size * s, size * s * img.size[1] / img.size[0]], 0.0, c, Blend::Alpha),
            None => p.scene.disc([cx, cy], size * s * 0.4, c, c, Blend::Alpha),
        }
    }
}

fn draw_scroll(p: &mut Painter, g: &Geo, scroll: f32, max: f32) {
    if max <= 0.0 {
        return;
    }
    let s = g.s;
    let track = g.list.h - 60.0 * s;
    let th = 45.0 * s;
    let y = g.list.y + 30.0 * s + (track - th) * (scroll / max).clamp(0.0, 1.0);
    p.rect(g.w - 6.0 * s, y, 6.0 * s, th, [1.0, 1.0, 1.0, 0.9]);
}

#[allow(clippy::too_many_arguments)]
fn draw_search(p: &mut Painter, g: &Geo, query: &str, caret_on: bool, counts: (usize, usize), total: usize, scanning: usize, ignored: &[String]) {
    let s = g.s;
    let x = g.w - (1920.0 - 1430.0) * s;
    let cy = 137.0 * s;
    p.text(x - 112.0 * s, cy, 28.0 * s, GREEN, Align::Left, Weight::Bold, "Search:", 140.0 * s);
    let max_w = g.w - x - 24.0 * s;
    if query.is_empty() {
        p.text(x, cy, 28.0 * s, WHITE, Align::Left, Weight::Semi, "Type to search!", max_w);
    } else {
        let size = 28.0 * s;
        // Show the tail of a long query so the caret stays visible.
        let clean = p.clean(query);
        let mut start = 0;
        while p.width(&clean[start..], size, Weight::Semi) > max_w * 0.7 && start < clean.len() {
            start += clean[start..].chars().next().map_or(1, char::len_utf8);
        }
        let shown = clean[start..].to_string();
        let w = p.width(&shown, size, Weight::Semi);
        p.text(x, cy, size, WHITE, Align::Left, Weight::Semi, &shown, max_w);
        if caret_on {
            p.rect(x + w + 2.0 * s, cy - 14.0 * s, 2.0 * s, 28.0 * s, WHITE);
        }
        let note = if scanning > 0 {
            format!("reading maps, {scanning} left")
        } else if !ignored.is_empty() {
            format!("no data for: {}", ignored.join(", "))
        } else {
            format!("{} of {} sets", counts.0, total)
        };
        p.text(g.w - 24.0 * s, cy + 30.0 * s, 20.0 * s, [1.0, 1.0, 1.0, 0.85], Align::Right, Weight::Regular, &note, 600.0 * s);
    }
}

type Info = (String, String, String, String, f64, f64, Option<f64>, Option<Option<crate::header::Header>>);

fn draw_top(p: &mut Painter, g: &Geo, info: Option<&Info>, opts: &crate::options::PlayOptions, sort: SortMode, reverse: bool) {
    let s = g.s;
    let line = 3.5 * s;
    // The black bar and the left block with its curved corner.
    p.rect(0.0, 0.0, g.w, 110.0 * s, BLACK);
    p.rect(0.0, 0.0, 510.0 * s, 205.0 * s, BLACK);
    let (cx, cy, rx, ry) = (700.0 * s, 205.0 * s, 190.0 * s, 93.0 * s);
    let steps = (93.0 * s).max(8.0) as usize;
    for i in 0..steps {
        let y0 = 110.0 * s + (cy - 110.0 * s) * i as f32 / steps as f32;
        let ym = y0 + 0.5;
        let k = ((cy - ym) / ry).clamp(0.0, 1.0);
        let xe = cx - rx * (1.0 - k * k).sqrt();
        p.rect(0.0, y0, xe, (cy - 110.0 * s) / steps as f32 + 0.6, BLACK);
    }
    p.rect(0.0, 205.0 * s - line, 510.0 * s, line, BLUE_LINE);
    p.rect(700.0 * s, 110.0 * s, g.w - 700.0 * s, line, BLUE_LINE);
    let segs = 40;
    let pt = |i: usize| {
        let th = std::f32::consts::FRAC_PI_2 * i as f32 / segs as f32;
        [cx - rx * th.sin(), cy - ry * th.cos() + line / 2.0]
    };
    for i in 0..segs {
        let (a, b) = (pt(i), pt(i + 1));
        let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        let ang = (b[1] - a[1]).atan2(b[0] - a[0]);
        p.scene.pill(mid, [len + 1.5 * s, line], ang, line / 2.0, BLUE_LINE, 0.0, [0.0; 4], 0.0, 0.0, Blend::Alpha);
    }

    // Facts about the selected difficulty.
    let x = 6.0 * s;
    match info {
        Some((title, artist, creator, diff, len, bpm, stars, header)) => {
            let name = format!("{artist} - {title} [{diff}]");
            p.text(x + 38.0 * s, 15.0 * s, 38.0 * s, WHITE, Align::Left, Weight::Light, &name, 1500.0 * s - 38.0 * s);
            p.text(x + 50.0 * s, 41.0 * s, 24.0 * s, WHITE, Align::Left, Weight::Regular, &format!("Mapped by {creator}"), 600.0 * s);
            let (c, sl, sp) = match header {
                Some(Some(h)) => (h.circles.to_string(), h.sliders.to_string(), h.spinners.to_string()),
                Some(None) => ("?".into(), "?".into(), "?".into()),
                None => ("...".into(), "...".into(), "...".into()),
            };
            let objects = match header {
                Some(Some(h)) => (h.circles + h.sliders + h.spinners).to_string(),
                Some(None) => "?".into(),
                None => "...".into(),
            };
            p.text(x, 67.0 * s, 24.0 * s, WHITE, Align::Left, Weight::Bold, &format!("Length: {} BPM: {} Objects: {}", fmt_len(*len), fmt_bpm(*bpm), objects), 640.0 * s);
            p.text(x, 94.0 * s, 24.0 * s, WHITE, Align::Left, Weight::Regular, &format!("Circles: {c} Sliders: {sl} Spinners: {sp}"), 640.0 * s);
            let ov = |o: Override, v: Option<f32>| match opts.get(o) {
                Some(x) => format!("{x:.1}"),
                None => v.map_or("-".into(), |v| format!("{v:.1}")),
            };
            let hv = |f: fn(&crate::header::Header) -> f32| match header {
                Some(Some(h)) => Some(f(h)),
                _ => None,
            };
            let small = format!(
                "CS:{} AR:{} OD:{} HP:{} Star Rating: {}",
                ov(Override::Cs, hv(|h| h.cs)),
                ov(Override::Ar, hv(|h| h.ar)),
                ov(Override::Od, hv(|h| h.od)),
                ov(Override::Hp, hv(|h| h.hp)),
                stars.map_or("-".to_string(), |v| format!("{v:.2}"))
            );
            p.text(x, 117.0 * s, 17.0 * s, WHITE, Align::Left, Weight::Regular, &small, 560.0 * s);
            let w = p.width(&small, 17.0 * s, Weight::Regular);
            if let Some(img) = p.ui.and_then(|u| u.star) {
                p.scene.sprite(img.id, [0.0, 0.0, img.size[0], img.size[1]], [x + w + 9.0 * s, 117.0 * s], [15.0 * s, 15.0 * s * img.size[1] / img.size[0]], 0.0, WHITE, Blend::Alpha);
            }
        }
        None => p.text(x + 10.0 * s, 30.0 * s, 30.0 * s, WHITE, Align::Left, Weight::Light, "No map selected", 600.0 * s),
    }
    // Sort: the label, the box with the current mode, and the tabs.
    let rx = |v: f32| g.w - (1920.0 - v) * s;
    p.text(rx(1546.0), 60.0 * s, 44.0 * s, LABEL_BLUE, Align::Left, Weight::Light, "Sort", 90.0 * s);
    let bx = Rect { x: rx(1630.0), y: 40.0 * s, w: 268.0 * s, h: 30.0 * s };
    p.rect(bx.x, bx.y, bx.w, bx.h, WHITE);
    p.rect(bx.x + 1.5 * s, bx.y + 1.5 * s, bx.w - 3.0 * s, bx.h - 3.0 * s, BLACK);
    p.text(bx.x + 8.0 * s, bx.y + bx.h / 2.0, 26.0 * s, WHITE, Align::Left, Weight::Regular, &format!("{}{}", tab_label(sort), if reverse { " (reversed)" } else { "" }), bx.w - 50.0 * s);
    p.scene.chevron([bx.x + bx.w - 22.0 * s, bx.y + bx.h / 2.0 - 2.0 * s], std::f32::consts::FRAC_PI_2, 11.0 * s, 2.5 * s, WHITE, Blend::Alpha);
    for (i, m) in SortMode::ALL.iter().enumerate() {
        let r = g.tab(i);
        let on = *m == sort;
        p.rect(r.x, r.y, r.w - 1.0 * s, r.h, if on { WHITE } else { TAB_RED });
        p.text(r.x + r.w / 2.0, r.y + r.h / 2.0, 20.0 * s, if on { BLACK } else { WHITE }, Align::Center, Weight::Semi, tab_label(*m), r.w - 8.0 * s);
    }
}

fn draw_bottom(p: &mut Painter, g: &Geo, opts: &crate::options::PlayOptions, mouse: Option<[f32; 2]>, focus: Override) {
    let s = g.s;
    let y0 = g.bottom_bar_y;
    p.rect(0.0, y0, g.w, g.h - y0, BLACK);
    p.rect(0.0, y0 - 2.0 * s, g.w, 4.0 * s, BLUE_LINE);
    let hov = |r: Rect| mouse.is_some_and(|[x, y]| r.contains(x, y));
    // Four buttons, each with a coloured line on top.
    let defs: [(Rect, Color, bool); 4] = [
        (g.mode_btn(), rgb8(150, 65, 255), false),
        (g.mods_btn(), rgb8(226, 76, 183), true),
        (g.random_btn(), rgb8(151, 227, 2), true),
        (g.options_btn(), rgb8(2, 163, 255), false),
    ];
    for (r, col, live) in defs {
        let a = if live { 1.0 } else { 0.55 };
        let lift = if live && hov(r) { 0.08 } else { 0.0 };
        // A dimmed button is mixed with the black bar by hand: see-through strips would show their seams.
        let dim = |c: Color| mix(BLACK, c, a);
        p.vgrad(r.x, r.y, r.w, r.h, &[(0.0, dim([0.26 + lift, 0.26 + lift, 0.27 + lift, 1.0])), (1.0, dim([0.13 + lift, 0.13 + lift, 0.14 + lift, 1.0]))]);
        p.rect(r.x, r.y, 1.0_f32.max(s), r.h, dim([0.3, 0.3, 0.3, 1.0]));
        p.rect(r.x + r.w - 1.0_f32.max(s), r.y, 1.0_f32.max(s), r.h, dim([0.3, 0.3, 0.3, 1.0]));
        p.rect(r.x, r.y, r.w, 4.0 * s, dim(col));
    }
    let c = |r: Rect| r.x + r.w / 2.0;
    let m = g.mode_btn();
    let ring = [0.95, 0.95, 0.95, 0.55];
    p.scene.ring([c(m), y0 + 45.0 * s], 21.0 * s, 3.5 * s, ring, ring, 0.0, Blend::Alpha);
    p.text(c(m), y0 + 45.0 * s, 24.0 * s, ring, Align::Center, Weight::Bold, "1", 30.0 * s);
    p.text(c(m), g.h - 30.0 * s, 26.0 * s, [1.0, 1.0, 1.0, 0.55], Align::Center, Weight::Regular, "Mode", m.w);
    let mods = g.mods_btn();
    p.text(c(mods), y0 + 60.0 * s, 26.0 * s, WHITE, Align::Center, Weight::Regular, "Mods", mods.w);
    p.text(mods.x + mods.w - 10.0 * s, g.h - 12.0 * s, 17.0 * s, [1.0, 1.0, 1.0, 0.85], Align::Right, Weight::Regular, "F1", 40.0 * s);
    let rnd = g.random_btn();
    p.text(c(rnd), y0 + 60.0 * s, 26.0 * s, WHITE, Align::Center, Weight::Regular, "Random", rnd.w);
    let op = g.options_btn();
    p.text(c(op), y0 + 48.0 * s, 26.0 * s, [1.0, 1.0, 1.0, 0.55], Align::Center, Weight::Regular, "Beatmap", op.w);
    p.text(c(op), y0 + 77.0 * s, 26.0 * s, [1.0, 1.0, 1.0, 0.55], Align::Center, Weight::Regular, "Options", op.w);
    // Back: a pink slanted button at the left.
    let b = g.back_btn();
    let col = if hov(b) { rgb8(255, 96, 178) } else { rgb8(238, 51, 153) };
    let rows = (b.h / (2.0 * s).max(1.0)).ceil() as usize;
    for i in 0..rows {
        let t = i as f32 / rows as f32;
        let yy = b.y + b.h * t;
        let right = b.x + b.w - 12.0 * s * t;
        let left = b.x + 28.0 * s * (1.0 - t * 0.0).min(1.0) * (if t < 0.0 { 1.0 } else { 0.0 });
        p.rect(left, yy, right - left, b.h / rows as f32 + 0.6, mix(col, rgb8(200, 30, 120), t * 0.6));
    }
    p.scene.disc([b.x + 30.0 * s, b.y + b.h / 2.0], 15.0 * s, WHITE, WHITE, Blend::Alpha);
    p.scene.chevron([b.x + 29.0 * s, b.y + b.h / 2.0], std::f32::consts::PI, 13.0 * s, 3.0 * s, col, Blend::Alpha);
    p.text(b.x + 56.0 * s, b.y + b.h / 2.0, 30.0 * s, WHITE, Align::Left, Weight::Regular, "back", 70.0 * s);
    // The practice options in force, where stable shows the player.
    let mut parts = vec![format!("{:.2}x", opts.speed)];
    if opts.easy {
        parts.push("EZ".into());
    }
    if opts.hard_rock {
        parts.push("HR".into());
    }
    if opts.hidden {
        parts.push("HD".into());
    }
    for o in Override::ALL {
        if let Some(v) = opts.get(o) {
            parts.push(format!("{} {:.1}", o.label(), v));
        }
    }
    let ux = 998.0 * s;
    p.text(ux, g.h - 94.0 * s, 28.0 * s, WHITE, Align::Left, Weight::Semi, "Practice", 500.0 * s);
    p.text(ux, g.h - 68.0 * s, 22.0 * s, WHITE, Align::Left, Weight::Regular, &parts.join("   "), 640.0 * s);
    p.text(ux, g.h - 40.0 * s, 17.0 * s, [1.0, 1.0, 1.0, 0.55], Align::Left, Weight::Regular, &format!("F1 options   Tab sort   Enter play   picking {}", focus.label()), 640.0 * s);
    // The cookie.
    let (cc, cr) = g.cookie();
    let halo = [1.0, 1.0, 1.0, 0.16];
    p.scene.ring(cc, cr + 20.0 * s, 14.0 * s, halo, halo, 0.0, Blend::Alpha);
    p.scene.disc(cc, cr, rgb8(255, 140, 192), rgb8(233, 88, 156), Blend::Alpha);
    p.scene.ring(cc, cr - 4.0 * s, 9.0 * s, WHITE, WHITE, 0.0, Blend::Alpha);
    p.text(cc[0] - 6.0 * s, cc[1], 150.0 * s, WHITE, Align::Center, Weight::Bold, "osu!", 700.0 * s);
}

fn icon_name(item: OvItem) -> &'static str {
    match item {
        OvItem::Easy => "easy",
        OvItem::HardRock => "hardrock",
        OvItem::Hidden => "hidden",
        OvItem::Half => "halftime",
        _ => "doubletime",
    }
}

fn draw_overlay(p: &mut Painter, g: &Geo, o: &crate::options::PlayOptions, base: &[(Override, f32)], mouse: Option<[f32; 2]>, t: f32) {
    let s = g.s;
    let lay = overlay::layout(g);
    p.rect(0.0, 0.0, g.w, g.h, [0.0, 0.0, 0.0, 0.78 * t]);
    let white = alpha(WHITE, t);
    p.text(12.0 * s, lay.header_y[0], 40.0 * s, white, Align::Left, Weight::Light, "Practice options for the next play: speed, Easy, Hard Rock, Hidden and", g.w - 24.0 * s);
    p.text(12.0 * s, lay.header_y[1], 40.0 * s, white, Align::Left, Weight::Light, "fixed AR, CS, OD and HP. Nothing here changes a score kept anywhere.", g.w - 24.0 * s);
    p.text(g.w / 2.0, lay.multiplier_y, 56.0 * s, white, Align::Center, Weight::Light, &format!("Speed: {:.2}x", o.speed), g.w);
    let green = alpha(rgb8(60, 205, 30), t);
    let orange = alpha(rgb8(255, 90, 20), t);
    p.text(lay.cat_x, lay.cat_y[0], 48.0 * s, green, Align::Left, Weight::Light, "Difficulty Reduction", 430.0 * s);
    p.text(lay.cat_x, lay.cat_y[1], 48.0 * s, orange, Align::Left, Weight::Light, "Difficulty Increase", 430.0 * s);
    p.text(lay.cat_x, lay.cat_y[2], 48.0 * s, white, Align::Left, Weight::Light, "Practice", 430.0 * s);
    let hov = |r: &Rect| mouse.is_some_and(|[x, y]| r.contains(x, y));
    for (item, r) in &lay.items {
        let on = match item {
            OvItem::Easy => o.easy,
            OvItem::HardRock => o.hard_rock,
            OvItem::Hidden => o.hidden,
            OvItem::Half => (o.speed - 0.75).abs() < 1e-9,
            OvItem::Double => (o.speed - 1.5).abs() < 1e-9,
            _ => false,
        };
        match item {
            OvItem::Easy | OvItem::HardRock | OvItem::Hidden | OvItem::Half | OvItem::Double => {
                let k = if on { 1.12 } else if hov(r) { 1.05 } else { 1.0 };
                let a = t * if on { 1.0 } else { 0.8 };
                let (c, sz) = (r.center(), r.w * k);
                let ring = alpha(WHITE, a);
                if on {
                    p.scene.pill(c, [sz + 8.0 * s, sz + 8.0 * s], 0.0, 12.0 * s, [0.0; 4], 3.0 * s, ring, 10.0 * s, 0.35 * a, Blend::Alpha);
                }
                match p.ui.and_then(|u: &Ui| u.icon(icon_name(*item))) {
                    Some(img) => p.scene.image(img.id, c, [sz, sz], 0.0, [1.0, 1.0, 1.0, a], Blend::Alpha),
                    None => {
                        let (col, label) = match item {
                            OvItem::Easy => (rgb8(96, 172, 44), "Easy"),
                            OvItem::HardRock => (rgb8(150, 14, 44), "Hard Rock"),
                            OvItem::Hidden => (rgb8(222, 160, 18), "Hidden"),
                            OvItem::Half => (rgb8(96, 96, 108), "Half 0.75x"),
                            _ => (rgb8(110, 64, 200), "Double 1.5x"),
                        };
                        p.scene.pill(c, [sz, sz], 0.0, 9.0 * s, alpha(col, a), 0.0, [0.0; 4], 0.0, 0.0, Blend::Alpha);
                        p.text(c[0], c[1] + sz * 0.26, 17.0 * s, alpha(WHITE, a), Align::Center, Weight::Semi, label, sz - 6.0 * s);
                    }
                }
            }
            OvItem::Minus(_) | OvItem::Plus(_) => {
                let fill = if hov(r) { rgb8(120, 120, 136) } else { rgb8(70, 70, 82) };
                p.pill(r.x, r.y, r.w, r.h, 6.0 * s, alpha(fill, t));
                p.text(r.x + r.w / 2.0, r.y + r.h / 2.0, 34.0 * s, white, Align::Center, Weight::Bold, if matches!(item, OvItem::Minus(_)) { "-" } else { "+" }, r.w);
            }
            OvItem::Reset => bar(p, g, r, "1. Reset All Mods", rgb8(229, 52, 0), hov(r), t),
            OvItem::Close => bar(p, g, r, "2. Close", rgb8(150, 150, 150), hov(r), t),
        }
    }
    for (st, r) in &lay.cells {
        let (label, value, set) = match st {
            Stepper::Speed => ("SPEED".to_string(), format!("{:.2}x", o.speed), (o.speed - 1.0).abs() > 1e-9),
            Stepper::Diff(ov) => {
                let b = base.iter().find(|(k, _)| k == ov).map_or(5.0, |(_, v)| *v);
                match o.get(*ov) {
                    Some(v) => (ov.label().to_string(), format!("{v:.1}"), true),
                    None => (ov.label().to_string(), format!("{b:.1}"), false),
                }
            }
        };
        p.text(r.x, r.y + 14.0 * s, 22.0 * s, alpha(LABEL_BLUE, t), Align::Left, Weight::Semi, &label, 120.0 * s);
        p.text(r.x, r.y + 58.0 * s, 44.0 * s, if set { alpha(rgb8(255, 170, 50), t) } else { alpha([1.0, 1.0, 1.0, 0.6], t) }, Align::Left, Weight::Light, &value, 125.0 * s);
    }
}

fn bar(p: &mut Painter, g: &Geo, r: &Rect, label: &str, col: Color, hover: bool, t: f32) {
    let c = if hover { mix(col, WHITE, 0.15) } else { col };
    p.rect(r.x, r.y, r.w, r.h, alpha(c, t));
    p.text(r.x + r.w / 2.0, r.y + r.h / 2.0, 60.0 * g.s, alpha(WHITE, t), Align::Center, Weight::Regular, label, r.w);
}
