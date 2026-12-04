//! Drawing the menu into a `Scene`, and the hit regions of the clickable chips.

use crate::colour::{star_colour, star_text_colour};
use crate::geo::{Lay, Rect, Row};
use crate::menu::Menu;
use crate::model::SortMode;
use crate::options::Override;
use crate::text::Fonts;
use osu_library::DifficultyRef;
use osu_render::{rgb8, Align, Blend, Color, Scene};

const BACKDROP: Color = [0.055, 0.055, 0.075, 1.0];
const PANEL: Color = [0.095, 0.095, 0.125, 0.96];
const ROW: Color = [0.15, 0.15, 0.195, 0.96];
const ROW_HOVER: Color = [0.20, 0.20, 0.26, 0.97];
const ROW_OPEN: Color = [0.30, 0.19, 0.29, 0.98];
const DIFF_ROW: Color = [0.115, 0.115, 0.155, 0.96];
const DIFF_HOVER: Color = [0.17, 0.17, 0.22, 0.97];
const DIFF_SEL: Color = [0.33, 0.22, 0.32, 0.98];
const ACCENT: Color = rgb8(0xff, 0x66, 0xaa);
const TEXT: Color = [0.96, 0.96, 0.98, 1.0];
const TEXT_DIM: Color = [0.68, 0.69, 0.76, 1.0];
const TEXT_FAINT: Color = [0.50, 0.51, 0.58, 1.0];
const CHIP: Color = [0.17, 0.17, 0.22, 1.0];
const CHIP_ON: Color = [0.95, 0.42, 0.67, 1.0];
const BAR_BG: Color = [0.2, 0.2, 0.26, 1.0];
const BAR_FILL: Color = [0.42, 0.72, 0.98, 1.0];

fn alpha(c: Color, a: f32) -> Color {
    [c[0], c[1], c[2], c[3] * a]
}

/// What a clickable chip in the options strip does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChipKind {
    SpeedDown,
    SpeedLabel,
    SpeedUp,
    Easy,
    HardRock,
    Hidden,
    Pick(Override),
}

pub(crate) struct Chip {
    pub rect: Rect,
    pub kind: ChipKind,
    pub label: String,
    pub on: bool,
    pub focused: bool,
}

/// Text placed by its vertical centre, cut to `max_w` with an ellipsis.
struct Painter<'s> {
    scene: &'s mut Scene,
    fonts: &'s mut Fonts,
}

impl Painter<'_> {
    /// `cy` is the vertical centre of the capital letters; `x` is the left, centre or right edge by `align`.
    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, x: f32, cy: f32, size: f32, color: Color, align: Align, s: &str, max_w: f32) {
        let px = Fonts::px(size);
        let s = self.fonts.fit(s, px, max_w);
        if s.is_empty() || color[3] <= 0.0 {
            return;
        }
        self.scene.text([x, cy - px as f32 * 0.57], px as f32, color, align, &s);
    }

    fn width(&mut self, s: &str, size: f32) -> f32 {
        let px = Fonts::px(size);
        let s = self.fonts.clean(s);
        self.fonts.width(&s, px)
    }

    #[allow(clippy::too_many_arguments)]
    fn pill(&mut self, r: Rect, corner: f32, fill: Color, border: f32, border_color: Color, glow: f32, glow_alpha: f32) {
        if fill[3] <= 0.0 && border <= 0.0 && glow <= 0.0 {
            return;
        }
        self.scene.pill(r.center(), [r.w, r.h], 0.0, corner, fill, border, border_color, glow, glow_alpha, Blend::Alpha);
    }
}

fn fmt_len(ms: f64) -> String {
    if ms <= 0.0 {
        return "-:--".into();
    }
    let s = (ms / 1000.0).round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

fn fmt_bpm(b: f64) -> String {
    if b <= 0.0 {
        "- bpm".into()
    } else if (b - b.round()).abs() < 0.05 {
        format!("{:.0} bpm", b)
    } else {
        format!("{:.1} bpm", b)
    }
}

fn fmt_stars(st: Option<f64>) -> String {
    st.map_or("-".to_string(), |s| format!("{s:.2}"))
}

impl Menu<'_> {
    // ---- chips (also used for clicks) ----

    fn sort_label(&self) -> String {
        format!("Sort: {} {}", self.sort.label(), if self.reverse { "\u{25B2}" } else { "\u{25BC}" })
    }

    /// The clickable sort label at the right end of the search bar.
    pub(crate) fn sort_chip(&self) -> Rect {
        let g = &self.geo;
        let w = (150.0 * g.s).min(g.search.w * 0.3);
        Rect { x: g.search.x + g.search.w - w - 8.0 * g.s, y: g.search.y + 7.0 * g.s, w, h: g.search.h - 14.0 * g.s }
    }

    fn effective(&self, o: Override) -> String {
        self.options.get(o).map_or("-".to_string(), |v| format!("{v:.1}"))
    }

    pub(crate) fn chips(&mut self) -> Vec<Chip> {
        let g = self.geo;
        let size = 14.0 * g.s;
        let h = 28.0 * g.s;
        let y = g.opts.y + 9.0 * g.s;
        let mut x = g.opts.x + 14.0 * g.s;
        let gap = 8.0 * g.s;
        let mut out = Vec::new();
        let speed = format!("Speed {:.2}x", self.options.speed);
        let (o, focus) = (self.options, self.focus);
        let mut items: Vec<(ChipKind, String, bool, bool, f32)> = vec![
            (ChipKind::SpeedDown, "-".into(), false, false, 28.0 * g.s),
            (ChipKind::SpeedLabel, speed, false, false, 0.0),
            (ChipKind::SpeedUp, "+".into(), false, false, 28.0 * g.s),
            (ChipKind::Easy, "EZ".into(), o.easy, false, 0.0),
            (ChipKind::HardRock, "HR".into(), o.hard_rock, false, 0.0),
            (ChipKind::Hidden, "HD".into(), o.hidden, false, 0.0),
        ];
        for ov in Override::ALL {
            let label = format!("{} {}", ov.label(), self.effective(ov));
            items.push((ChipKind::Pick(ov), label, o.get(ov).is_some(), ov == focus, 0.0));
        }
        let mut p = Painter { scene: &mut Scene::new(), fonts: &mut self.fonts };
        for (kind, label, on, focused, fixed_w) in items {
            let w = if fixed_w > 0.0 { fixed_w } else { p.width(&label, size) + 22.0 * g.s };
            // A little room before the first chip of a group.
            if matches!(kind, ChipKind::Easy | ChipKind::Pick(Override::Ar)) {
                x += 10.0 * g.s;
            }
            out.push(Chip { rect: Rect { x, y, w, h }, kind, label, on, focused });
            x += w + if matches!(kind, ChipKind::SpeedDown | ChipKind::SpeedLabel) { 2.0 * g.s } else { gap };
        }
        out
    }

    pub(crate) fn chip_at(&mut self, x: f32, y: f32) -> Option<ChipKind> {
        if !self.geo.opts.contains(x, y) {
            return None;
        }
        self.chips().into_iter().find(|c| c.rect.contains(x, y)).map(|c| c.kind)
    }

    pub(crate) fn press_chip(&mut self, kind: ChipKind) {
        match kind {
            ChipKind::SpeedDown => self.options.step_speed(-1),
            ChipKind::SpeedUp => self.options.step_speed(1),
            ChipKind::SpeedLabel => {}
            ChipKind::Easy => self.options.toggle_easy(),
            ChipKind::HardRock => self.options.toggle_hard_rock(),
            ChipKind::Hidden => self.options.toggle_hidden(),
            ChipKind::Pick(o) => self.focus = o,
        }
    }

    // ---- build ----

    /// Draws the menu for a window of `width` x `height` pixels. Adds to `scene` and leaves it in window space off.
    pub fn build(&mut self, scene: &mut Scene, width: u32, height: u32) {
        if (width as f32, height as f32) != (self.geo.w, self.geo.h) {
            self.geo = crate::geo::Geo::new(width, height);
            self.handle_resize();
        }
        let start_len = scene.len();
        scene.set_window_space(true);
        let g = self.geo;
        if self.draw_backdrop {
            scene.rect([0.0, 0.0], [g.w, g.h], BACKDROP);
        }
        let lay = self.lay();
        let sel_d = self.selection();
        let mouse = self.mouse;
        let hover_row = mouse.and_then(|[mx, my]| {
            g.list.contains(mx, my).then(|| lay.row_at(my - g.list.y - g.gap + self.scroll)).flatten()
        });
        // Rows. Only those inside the list are made; those near an edge fade in or out.
        let from = self.scroll - g.gap;
        let to = self.scroll + g.list.h;
        let mut rows_built = 0;
        let rows: Vec<Row> = lay.rows_between(from, to).collect();
        let sel_set = self.sel.map(|(s, _)| s);
        for row in rows {
            let y = g.list.y + g.gap + lay.row_y(row) - self.scroll;
            let h = lay.row_h(row);
            let margin = (y - g.list.y).min(g.list.y + g.list.h - (y + h));
            if margin < 0.0 {
                continue;
            }
            let a = (margin / g.gap).clamp(0.0, 1.0);
            if a <= 0.0 {
                continue;
            }
            let rect = Rect { x: g.list.x, y, w: g.list.w - 14.0 * g.s, h: h - 6.0 * g.s };
            let mut p = Painter { scene, fonts: &mut self.fonts };
            let hovered = hover_row == Some(row);
            match row {
                Row::Set(gi) => {
                    let grp = self.groups[gi];
                    let set = &self.lib.sets()[grp.set as usize];
                    let open = Some(grp.set) == sel_set;
                    let stars: Vec<Option<f64>> = self.pool[grp.start as usize..grp.start as usize + grp.len as usize]
                        .iter()
                        .map(|d| self.model.diff(grp.set, *d).stars)
                        .collect();
                    draw_set_row(&mut p, &g, rect, a, open, hovered, &set.title, &set.artist, &set.creator, &stars);
                }
                Row::Diff(gi, k) => {
                    let grp = self.groups[gi];
                    let di = self.pool[grp.start as usize + k];
                    let set = &self.lib.sets()[grp.set as usize];
                    let d = &set.difficulties[di as usize];
                    let selected = sel_d.is_some_and(|s| s.set.0 == grp.set as usize && s.index == di as usize);
                    draw_diff_row(&mut p, &g, rect, a, selected, hovered, &d.name, d.star_rating, d.length_ms, d.bpm);
                }
            }
            rows_built += 1;
        }
        // Scroll bar.
        let max = lay.max_scroll();
        if max > 0.0 {
            let track = Rect { x: g.list.x + g.list.w - 6.0 * g.s, y: g.list.y + g.gap, w: 4.0 * g.s, h: g.list.h - 2.0 * g.gap };
            let thumb_h = (track.h * g.list.h / (lay.content_h() + 2.0 * g.gap)).max(24.0 * g.s);
            let ty = track.y + (track.h - thumb_h) * (self.scroll / max).clamp(0.0, 1.0);
            let mut p = Painter { scene, fonts: &mut self.fonts };
            p.pill(track, 2.0 * g.s, [1.0, 1.0, 1.0, 0.06], 0.0, [0.0; 4], 0.0, 0.0);
            p.pill(Rect { y: ty, h: thumb_h, ..track }, 2.0 * g.s, [1.0, 1.0, 1.0, 0.30], 0.0, [0.0; 4], 0.0, 0.0);
        }
        if self.groups.is_empty() {
            let msg = if self.scanning() > 0 { "Reading map files for the AR/CS/OD/HP filter..." } else { "No maps match" };
            let mut p = Painter { scene, fonts: &mut self.fonts };
            let c = g.list.center();
            p.text(c[0], c[1], 20.0 * g.s, TEXT_DIM, Align::Center, msg, g.list.w - 40.0 * g.s);
        }
        self.draw_search(scene);
        self.draw_details(scene);
        self.draw_options(scene);
        scene.set_window_space(false);
        self.stats.rows_built = rows_built;
        self.stats.shapes = scene.len() - start_len;
    }

    fn handle_resize(&mut self) {
        // `handle(Event::Resized)` does the same; this keeps `build` correct if the app only passes sizes to it.
        let _ = self.handle(crate::menu::Event::Resized { width: self.geo.w as u32, height: self.geo.h as u32 });
    }

    fn draw_search(&mut self, scene: &mut Scene) {
        let g = self.geo;
        let r = g.search;
        let counts = self.result_counts();
        let total = self.model.sets.len();
        let mut right = format!("{} of {} sets", counts.0, total);
        if self.scanning() > 0 {
            right = format!("reading maps, {} left", self.scanning());
        } else if !self.crit.ignored.is_empty() {
            right = format!("no data for: {}", self.crit.ignored.join(", "));
        }
        let sort_label = self.sort_label();
        let sort = self.sort_chip();
        let caret_on = (self.caret_t % 1.0) < 0.6;
        let query = self.query.clone();
        let mut p = Painter { scene, fonts: &mut self.fonts };
        p.pill(r, 10.0 * g.s, PANEL, 0.0, [0.0; 4], 0.0, 0.0);
        p.pill(sort, 8.0 * g.s, CHIP, 0.0, [0.0; 4], 0.0, 0.0);
        p.text(sort.x + sort.w / 2.0, sort.y + sort.h / 2.0, 14.0 * g.s, TEXT, Align::Center, &sort_label, sort.w - 12.0 * g.s);
        let right_w = (p.width(&right, 13.0 * g.s)).min(r.w * 0.34);
        let right_x = sort.x - 14.0 * g.s;
        p.text(right_x, r.y + r.h / 2.0, 13.0 * g.s, TEXT_FAINT, Align::Right, &right, right_w);
        let qx = r.x + 16.0 * g.s;
        let qw = (right_x - right_w - 24.0 * g.s - qx).max(10.0);
        let size = 18.0 * g.s;
        if query.is_empty() {
            // The caret sits at the start of the box; the hint text starts after it with a small gap.
            let caret_w = 2.0 * g.s;
            let gap = caret_w + 6.0 * g.s;
            p.text(qx + gap, r.y + r.h / 2.0, size, TEXT_FAINT, Align::Left, "Type to search   (stars>5  bpm<200  artist=...)", qw - gap);
            if caret_on {
                p.scene.rect([qx, r.y + r.h / 2.0 - 10.0 * g.s], [caret_w, 20.0 * g.s], [1.0, 1.0, 1.0, 0.8]);
            }
        } else {
            // Show the tail of a long query so the caret stays visible.
            let px = Fonts::px(size);
            let clean = p.fonts.clean(&query);
            let mut start = 0;
            while p.fonts.width(&clean[start..], px) > qw - 4.0 * g.s {
                start += clean[start..].chars().next().map_or(1, char::len_utf8);
                if start >= clean.len() {
                    break;
                }
            }
            let shown = clean[start..].to_string();
            let w = p.fonts.width(&shown, px);
            p.text(qx, r.y + r.h / 2.0, size, TEXT, Align::Left, &shown, qw);
            if caret_on {
                p.scene.rect([qx + w + 1.0 * g.s, r.y + r.h / 2.0 - 10.0 * g.s], [2.0 * g.s, 20.0 * g.s], [ACCENT[0], ACCENT[1], ACCENT[2], 1.0]);
            }
        }
    }

    fn draw_details(&mut self, scene: &mut Scene) {
        let g = self.geo;
        let r = g.left;
        let sel = self.selection();
        let header = sel.and_then(|d| self.details.get(&d).copied());
        let base = sel.and_then(|d| self.lib.difficulty(d));
        let opts = self.options;
        let mut p = Painter { scene, fonts: &mut self.fonts };
        p.pill(r, 12.0 * g.s, PANEL, 0.0, [0.0; 4], 0.0, 0.0);
        let Some((set, d)) = base else {
            p.text(r.x + r.w / 2.0, r.y + r.h / 2.0, 18.0 * g.s, TEXT_DIM, Align::Center, "No map selected", r.w - 20.0 * g.s);
            return;
        };
        let (x, w) = (r.x + 20.0 * g.s, r.w - 40.0 * g.s);
        let mut y = r.y + 34.0 * g.s;
        p.text(x, y, 24.0 * g.s, TEXT, Align::Left, &set.title, w);
        y += 30.0 * g.s;
        p.text(x, y, 17.0 * g.s, TEXT_DIM, Align::Left, &set.artist, w);
        y += 26.0 * g.s;
        p.text(x, y, 14.0 * g.s, TEXT_FAINT, Align::Left, &format!("mapped by {}", set.creator), w);
        y += 34.0 * g.s;
        // Difficulty name with its star badge.
        let badge_w = 74.0 * g.s;
        p.text(x, y, 18.0 * g.s, TEXT, Align::Left, &d.name, w - badge_w - 10.0 * g.s);
        let stars = d.star_rating;
        star_badge(&mut p, &g, Rect { x: x + w - badge_w, y: y - 13.0 * g.s, w: badge_w, h: 26.0 * g.s }, stars, 1.0, 15.0);
        y += 26.0 * g.s;
        p.scene.rect([x, y], [w, 1.0_f32.max(g.s)], [1.0, 1.0, 1.0, 0.08]);
        y += 24.0 * g.s;
        // Facts in two columns.
        let col = w / 2.0;
        let fact = |p: &mut Painter, cx: f32, cy: f32, label: &str, value: &str| {
            p.text(cx, cy, 12.0 * g.s, TEXT_FAINT, Align::Left, label, col - 10.0 * g.s);
            p.text(cx, cy + 20.0 * g.s, 18.0 * g.s, TEXT, Align::Left, value, col - 10.0 * g.s);
        };
        fact(&mut p, x, y, "LENGTH", &fmt_len(d.length_ms));
        fact(&mut p, x + col, y, "BPM", fmt_bpm(d.bpm).trim_end_matches(" bpm"));
        y += 52.0 * g.s;
        let (c, s, sp) = match header {
            Some(Some(h)) => (h.circles.to_string(), h.sliders.to_string(), h.spinners.to_string()),
            Some(None) => ("?".into(), "?".into(), "?".into()),
            None => ("...".into(), "...".into(), "...".into()),
        };
        let third = w / 3.0;
        for (i, (label, v)) in [("CIRCLES", c), ("SLIDERS", s), ("SPINNERS", sp)].iter().enumerate() {
            let cx = x + third * i as f32;
            p.text(cx, y, 12.0 * g.s, TEXT_FAINT, Align::Left, label, third - 6.0 * g.s);
            p.text(cx, y + 20.0 * g.s, 18.0 * g.s, TEXT, Align::Left, v, third - 6.0 * g.s);
        }
        y += 56.0 * g.s;
        // Difficulty bars; an override shows next to the map's own value.
        let vals = match header {
            Some(Some(h)) => [Some(h.cs), Some(h.ar), Some(h.od), Some(h.hp)],
            _ => [None; 4],
        };
        let rows = [("CS", Override::Cs), ("AR", Override::Ar), ("OD", Override::Od), ("HP", Override::Hp)];
        for (i, (label, ov)) in rows.iter().enumerate() {
            let yy = y + i as f32 * 30.0 * g.s;
            p.text(x, yy, 13.0 * g.s, TEXT_DIM, Align::Left, label, 40.0 * g.s);
            let bar = Rect { x: x + 44.0 * g.s, y: yy - 4.0 * g.s, w: w - 44.0 * g.s - 92.0 * g.s, h: 8.0 * g.s };
            p.pill(bar, 4.0 * g.s, BAR_BG, 0.0, [0.0; 4], 0.0, 0.0);
            let over = opts.get(*ov);
            if let Some(v) = vals[i] {
                let fw = bar.w * (v / 10.0).clamp(0.0, 1.0);
                if fw > 0.5 {
                    p.pill(Rect { w: fw, ..bar }, 4.0 * g.s, if over.is_some() { alpha(BAR_FILL, 0.45) } else { BAR_FILL }, 0.0, [0.0; 4], 0.0, 0.0);
                }
            }
            if let Some(o) = over {
                let fw = bar.w * (o / 10.0).clamp(0.0, 1.0);
                if fw > 0.5 {
                    p.pill(Rect { w: fw, h: bar.h * 0.5, y: bar.y + bar.h * 0.25, ..bar }, 2.0 * g.s, ACCENT, 0.0, [0.0; 4], 0.0, 0.0);
                }
            }
            let text = match (vals[i], over) {
                (Some(v), Some(o)) => format!("{v:.1} > {o:.1}"),
                (Some(v), None) => format!("{v:.1}"),
                (None, Some(o)) => format!("? > {o:.1}"),
                (None, None) => "...".to_string(),
            };
            p.text(x + w, yy, 13.0 * g.s, if over.is_some() { ACCENT } else { TEXT }, Align::Right, &text, 90.0 * g.s);
        }
    }

    fn draw_options(&mut self, scene: &mut Scene) {
        let g = self.geo;
        let chips = self.chips();
        let mouse = self.mouse;
        let mut p = Painter { scene, fonts: &mut self.fonts };
        p.pill(g.opts, 12.0 * g.s, PANEL, 0.0, [0.0; 4], 0.0, 0.0);
        for c in &chips {
            let hovered = mouse.is_some_and(|[mx, my]| c.rect.contains(mx, my)) && c.kind != ChipKind::SpeedLabel;
            let fill = if c.on { CHIP_ON } else if hovered { [0.24, 0.24, 0.31, 1.0] } else { CHIP };
            let (border, bc) = if c.focused { (2.0 * g.s, ACCENT) } else { (0.0, [0.0; 4]) };
            let text_col = if c.on { [0.1, 0.05, 0.08, 1.0] } else { TEXT };
            if c.kind == ChipKind::SpeedLabel {
                p.text(c.rect.x + c.rect.w / 2.0, c.rect.y + c.rect.h / 2.0, 14.0 * g.s, text_col, Align::Center, &c.label, c.rect.w);
                continue;
            }
            p.pill(c.rect, 7.0 * g.s, fill, border, bc, 0.0, 0.0);
            p.text(c.rect.x + c.rect.w / 2.0, c.rect.y + c.rect.h / 2.0, 14.0 * g.s, text_col, Align::Center, &c.label, c.rect.w - 6.0 * g.s);
        }
        let hint = "F1/F2 speed   F3 EZ   F4 HR   F5 HD   F6 pick AR/CS/OD/HP   F7/F8 value   F9 clear   Tab sort   F10 reverse   Enter play   Esc clear/quit";
        p.text(g.opts.x + 16.0 * g.s, g.opts.y + g.opts.h - 16.0 * g.s, 12.0 * g.s, TEXT_FAINT, Align::Left, hint, g.opts.w - 32.0 * g.s);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_set_row(p: &mut Painter, g: &crate::geo::Geo, r: Rect, a: f32, open: bool, hovered: bool, title: &str, artist: &str, creator: &str, stars: &[Option<f64>]) {
    let fill = if open { ROW_OPEN } else if hovered { ROW_HOVER } else { ROW };
    if open {
        p.pill(r, 12.0 * g.s, alpha(fill, a), 2.0 * g.s, alpha(ACCENT, a), 10.0 * g.s, 0.22 * a);
    } else {
        p.pill(r, 12.0 * g.s, alpha(fill, a), 0.0, [0.0; 4], 0.0, 0.0);
    }
    // The spread of difficulties: one small bar per difficulty, star coloured, at the right end.
    let bar_w = 7.0 * g.s;
    let gap = 3.0 * g.s;
    let shown = stars.len().min(14);
    let spread_w = shown as f32 * (bar_w + gap);
    for (i, st) in stars.iter().take(shown).enumerate() {
        let col = st.map_or([0.5, 0.5, 0.5, 1.0], star_colour);
        let x = r.x + r.w - 16.0 * g.s - spread_w + i as f32 * (bar_w + gap);
        let hh = 24.0 * g.s;
        // Dark star colours would vanish on the panel: a light outline keeps them visible.
        p.pill(Rect { x, y: r.y + (r.h - hh) / 2.0, w: bar_w, h: hh }, 3.0 * g.s, alpha(col, a), 1.0, [0.8, 0.8, 0.9, 0.35 * a], 0.0, 0.0);
    }
    let text_w = r.w - 34.0 * g.s - spread_w - 14.0 * g.s;
    p.text(r.x + 18.0 * g.s, r.y + r.h * 0.34, 18.0 * g.s, alpha(TEXT, a), Align::Left, title, text_w);
    p.text(r.x + 18.0 * g.s, r.y + r.h * 0.72, 13.0 * g.s, alpha(TEXT_DIM, a), Align::Left, &format!("{artist}   /   {creator}"), text_w);
}

#[allow(clippy::too_many_arguments)]
fn draw_diff_row(p: &mut Painter, g: &crate::geo::Geo, r: Rect, a: f32, selected: bool, hovered: bool, name: &str, stars: Option<f64>, len: f64, bpm: f64) {
    let r = Rect { x: r.x + 26.0 * g.s, w: r.w - 26.0 * g.s, ..r };
    let fill = if selected { DIFF_SEL } else if hovered { DIFF_HOVER } else { DIFF_ROW };
    if selected {
        p.pill(r, 10.0 * g.s, alpha(fill, a), 2.0 * g.s, alpha(ACCENT, a), 8.0 * g.s, 0.2 * a);
    } else {
        p.pill(r, 10.0 * g.s, alpha(fill, a), 0.0, [0.0; 4], 0.0, 0.0);
    }
    let cy = r.y + r.h / 2.0;
    let col = stars.map_or([0.5, 0.5, 0.5, 1.0], star_colour);
    p.scene.disc([r.x + 18.0 * g.s, cy], 7.0 * g.s, alpha([0.85, 0.85, 0.92, 1.0], a), alpha([0.85, 0.85, 0.92, 1.0], a), Blend::Alpha);
    p.scene.disc([r.x + 18.0 * g.s, cy], 5.5 * g.s, alpha(col, a), alpha(col, a), Blend::Alpha);
    let badge_w = 64.0 * g.s;
    let bpm_w = 78.0 * g.s;
    let len_w = 48.0 * g.s;
    let badge = Rect { x: r.x + r.w - 14.0 * g.s - badge_w, y: cy - 11.0 * g.s, w: badge_w, h: 22.0 * g.s };
    star_badge(p, g, badge, stars, a, 13.0);
    let len_x = badge.x - 12.0 * g.s;
    p.text(len_x, cy, 13.0 * g.s, alpha(TEXT_DIM, a), Align::Right, &fmt_len(len), len_w);
    let bpm_x = len_x - len_w - 10.0 * g.s;
    p.text(bpm_x, cy, 13.0 * g.s, alpha(TEXT_DIM, a), Align::Right, &fmt_bpm(bpm), bpm_w);
    let name_w = (bpm_x - bpm_w - (r.x + 38.0 * g.s) - 10.0 * g.s).max(0.0);
    p.text(r.x + 38.0 * g.s, cy, 15.0 * g.s, alpha(TEXT, a), Align::Left, name, name_w);
}

/// lazer's star badge: a pill in the star colour with the rating in its text colour.
fn star_badge(p: &mut Painter, g: &crate::geo::Geo, r: Rect, stars: Option<f64>, a: f32, text_size: f32) {
    let (fill, text) = match stars {
        Some(s) => (star_colour(s), star_text_colour(s)),
        None => ([0.35, 0.35, 0.4, 1.0], [0.9, 0.9, 0.9, 1.0]),
    };
    // Very dark badges (9+ stars) get a thin light border so the pill stays visible on the dark panel.
    let border = if fill[0] + fill[1] + fill[2] < 0.6 { 1.5 * g.s } else { 0.0 };
    p.pill(r, r.h / 2.0, alpha(fill, a), border, alpha([0.85, 0.85, 0.95, 1.0], a), 0.0, 0.0);
    let label = format!("{} *", fmt_stars(stars));
    p.text(r.x + r.w / 2.0, r.y + r.h / 2.0, text_size * g.s, alpha(text, a), Align::Center, &label, r.w - 6.0 * g.s);
}

// `DifficultyRef` and `SortMode` appear in the signatures above through `Menu`; keep the imports honest.
#[allow(dead_code)]
fn _types(_: DifficultyRef, _: SortMode, _: Lay) {}
