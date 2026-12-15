//! Drawing the menu into a `Scene`, laid out like osu! stable's song select.
//!
//! Everything is measured from screenshots of stable on the user's PC at 1920 x 1080 (`.assets/stable-ref`, local only)
//! and scales with the window height. The table of numbers is the constants below (1080p window pixels, and base
//! pixels for text: stable's 768 high space, see `look.rs`). Pictures are stable's default skin.
//!
//! | what | value | from |
//! |---|---|---|
//! | closed / expanded pitch, body height | 108 / 130.4, 120 px | 03, 18–21, 31 |
//! | selected panel left, slot centre | x 1058, y 511 (see `geo::m::FOCUS_Y`) | 03, 02-b |
//! | panel picture scale | 0.97 of the base scale | body rows 15..190 of the @2x picture = 120 px |
//! | text in a panel | Light 22 title, Regular 16 artist, Bold 16 difficulty | width fits with the hdmx advances |
//! | info block | Light 25 title, Regular 17, Bold 16, Regular 16, Regular 11 | same |
// stable: matched to the owner's stable captures (stable has no source to port); counted in stable_lines, tools/check/bloat_budget.py

use crate::geo::{Geo, Lay, Rect, Row};
use crate::look;
use crate::menu::{row_key, slide_value, BmItem, Dropdown, Menu};
use crate::model::{GroupMode, SortMode};
use crate::options::Override;
use crate::overlay::{self, ModKind, OvItem, Stepper};
use crate::ui::{alpha, mix, Img, Painter, Weight};
use osu_library::SetId;
use osu_render::{rgb8, Align, Blend, Color, Scene};

const WHITE: Color = [1.0, 1.0, 1.0, 1.0];
const BLACK: Color = [0.0, 0.0, 0.0, 1.0];
const SET_TINT: Color = rgb8(230, 78, 154);
const DIFF_TINT: Color = rgb8(4, 150, 232);
const SEL_TINT: Color = rgb8(244, 250, 252);
/// A collapsed set's thumbnail shows through its pink panel at this opacity; a difficulty row's thumbnail is solid. Fitted on stable's
/// captures (02-b, 03: 0.13 to 0.23 over four sets).
const SET_THUMB_ALPHA: f32 = 0.18;
/// The map picture behind the list is drawn at this brightness. Fitted on stable's captures: stable = 0.5 to 0.65 x ours + about 12
/// over the picture area of 01, 02-b and 03 (ours was undimmed); 0.63 leaves the mean error near zero.
const BG_DIM: Color = [0.63, 0.63, 0.63, 1.0];
const TAB_RED: Color = rgb8(218, 21, 60);
const GREEN: Color = rgb8(130, 230, 40);
const GROUP_BLUE: Color = rgb8(134, 190, 238);
const SORT_GREEN: Color = rgb8(172, 214, 134);
/// Scale of the panel picture relative to the base scale: the body (176 of 206 rows at @2x) is 120 px at 1080p.
const PANEL_SCALE: f32 = 1.0;
/// Where the body starts inside the picture, in base pixels.
const PANEL_INSET: f32 = 9.0;

fn fmt_len(ms: f64) -> String {
    if ms <= 0.0 {
        return "--:--".into();
    }
    let s = (ms / 1000.0).round() as u64;
    format!("{:02}:{:02}", s / 60, s % 60)
}

/// Stable's "Length:" runs from 0 to the end of the last object (Pulse - LP [Insane]: 02:56, the last object at 176.5 s), lazer's
/// playable length from the first object to the last end, so the first object's time is added once the `.osu` has been read.
fn stable_length(playable_ms: f64, header: &Option<Option<crate::header::Header>>) -> f64 {
    match header {
        Some(Some(h)) if playable_ms > 0.0 => playable_ms + h.first_ms,
        _ => playable_ms,
    }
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

fn sort_label(m: SortMode) -> &'static str {
    match m {
        SortMode::Title => "By Title",
        SortMode::Artist => "By Artist",
        SortMode::Creator => "By Creator",
        SortMode::Stars => "By Difficulty",
        SortMode::Length => "By Length",
        SortMode::Bpm => "By BPM",
        SortMode::SetId => "By Date Added",
        SortMode::Rank => "By Rank Achieved",
        SortMode::LastPlayed => "Last Played",
    }
}

/// How far a hovered panel slides left at 1080p (measured from stable's video: 296 px to 192 px from the crop's left
/// edge, 104 px).
const HOVER_SLIDE: f32 = 104.0;

/// A row to draw, with what it needs from the library and the picture slots.
struct RowDraw<'a> {
    row: Row,
    y: f32,
    slide: f32,
    /// The panels' wipe offset (design px): the same for every row, measured with no per-panel stagger.
    wipe: f32,
    selected: bool,
    thumb: Option<Img>,
    title: &'a str,
    artist: &'a str,
    creator: &'a str,
    diff: &'a str,
    stars: Option<f64>,
    rank: Option<&'static str>,
    header: Option<HeaderDraw>,
}

/// What a group header row shows.
struct HeaderDraw {
    maps: u32,
    open: bool,
    focused: bool,
}

impl Menu {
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
        if cy - lay.row_y(row) > g.panel_h || x < g.panel_x(ry + g.panel_h / 2.0, matches!(row, Row::Set(i) if !self.is_header(i))) + self.wipe.offset() * g.s {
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
        let lay = self.lay();
        let g = lay.geo;
        // Clone the `Arc` (one refcount bump) so the rows can borrow their text from the library while the
        // menu's own fields are borrowed mutably below.
        let lib = self.lib.clone();

        if let Some((s, d)) = self.sel {
            let set = &lib.sets()[s as usize];
            if let Some(diff) = set.difficulties.get(d as usize) {
                self.images.want_background(s as usize, SetId(s as usize), &diff.background_file);
            }
        }
        let mouse = self.mouse;
        let from = self.scroll - g.gap - g.panel_h;
        let to = self.scroll - g.gap + g.list.h;
        let rows_iter: Vec<Row> = lay.rows_between(from, to).collect();
        let sel_d = self.selection();
        let wipe = self.wipe.offset();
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
            if grp.set == u32::MAX {
                let h = &self.hdrs[grp.hdr as usize];
                rows.push(RowDraw {
                    row,
                    y,
                    slide: self.slide.get(&row_key(row)).copied().map_or(0.0, slide_value),
                    wipe,
                    selected: false,
                    thumb: None,
                    title: h.title.as_str(),
                    artist: "",
                    creator: "",
                    diff: "",
                    stars: None,
                    rank: None,
                    header: Some(HeaderDraw { maps: h.maps, open: self.header_open(grp.hdr), focused: self.cursor_hdr == Some(grp.hdr) }),
                });
                continue;
            }
            let set = &lib.sets()[grp.set as usize];
            let mut rd = RowDraw {
                row,
                y,
                slide: self.slide.get(&row_key(row)).copied().map_or(0.0, slide_value),
                wipe,
                selected: false,
                thumb: None,
                title: set.title.as_str(),
                artist: set.artist.as_str(),
                creator: set.creator.as_str(),
                diff: "",
                stars: None,
                rank: None,
                header: None,
            };
            let first_file = match row {
                Row::Set(_) if grp.len > 1 => set.difficulties.iter().map(|d| d.background_file.as_str()).find(|f| !f.is_empty()).unwrap_or(""),
                _ => {
                    let k = match row { Row::Diff(_, k) => k, Row::Set(_) => 0 };
                    let di = self.pool[grp.start as usize + k];
                    let d = &set.difficulties[di as usize];
                    rd.diff = d.name.as_str();
                    let meta = self.model.diff(grp.set, di);
                    rd.stars = meta.stars;
                    rd.rank = crate::model::RANKS.get(meta.rank).copied().filter(|&r| !matches!(r, "Unplayed" | "F"));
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

        let info = sel_d.and_then(|d| lib.difficulty(d).map(|x| (d, x))).map(|(sd_ref, (set, d))| {
            let header = sel_d.and_then(|sd| self.details.get(&sd).copied());
            (set.title.as_str(), set.artist.as_str(), set.creator.as_str(), d.name.as_str(), set.song_source.as_str(), d.length_ms, d.bpm, self.model.diff(sd_ref.set.0 as u32, sd_ref.index as u16).stars, header)
        });
        let opts = self.options;
        let overlay_t = self.overlay_t;
        // Only the mods screen shows the base values.
        let base_vals: Vec<(Override, f32)> = if overlay_t > 0.001 { Override::ALL.iter().map(|o| (*o, self.base_value(*o))).collect() } else { Vec::new() };
        let (sort, reverse, group) = (self.sort, self.reverse, self.group);
        let counts = self.result_counts();
        let scanning = self.scanning();
        let caret_on = (self.caret_t % 1.0) < 0.6;
        let (scroll, max_scroll) = (self.scroll, lay.max_scroll());
        let focus = self.focus;
        let backdrop = self.draw_backdrop;
        let empty = self.groups.is_empty();
        let (dropdown, bm_menu, draw_cursor) = (self.dropdown, self.bm_menu, self.draw_cursor);
        let back_t = self.back_t;

        // The rows of the local ranking count only for the difficulty they were made for.
        let scores: &[crate::scores::ScoreRow] = self.scores.as_ref().filter(|(d, _)| Some(*d) == sel_d).map_or(&[], |(_, r)| r.as_slice());
        let shown_query = format!("{}{}", self.query, self.ime_composition);
        let (query, ignored) = (shown_query.as_str(), self.crit.ignored.as_slice());
        let scan_note = self.scan_note.as_deref();
        let items = bm_menu.then(|| self.bm_items());
        let mut p = Painter { scene, fonts: &mut self.fonts, pics: &mut self.pic_cache, sf: look::fonts(), k: g.k, tmp: String::new() };
        if backdrop {
            p.rect(0.0, 0.0, g.w, g.h, BLACK);
            if let Some((cur, prev, fade)) = bg {
                if let Some(prev) = prev {
                    p.cover(prev, 0.0, 0.0, g.w, g.h, BG_DIM);
                }
                p.cover(cur, 0.0, 0.0, g.w, g.h, [BG_DIM[0], BG_DIM[1], BG_DIM[2], if prev.is_some() { fade } else { 1.0 }]);
            }
        }
        for rd in &rows {
            draw_row(&mut p, &g, rd);
        }
        if empty {
            let msg = if scanning > 0 { "Reading map files for the AR/CS/OD/HP filter..." } else { "No maps match" };
            let c = g.list.center();
            p.st(c[0], c[1], 28, WHITE, Align::Center, Weight::Light, msg, g.list.w);
        }
        draw_scroll(&mut p, &g, scroll, max_scroll);
        if let Some(note) = scan_note {
            // Under the search note, small and grey: the background scan of the stable Songs folder.
            p.st(g.w - 24.0 * g.s, 146.0 * g.s + 52.0 * g.s, 14, [1.0, 1.0, 1.0, 0.6], Align::Right, Weight::Regular, note, 600.0 * g.s);
        }
        let caret_rect = draw_search(&mut p, &g, query, self.query.len(), self.ime_selection, caret_on, counts.1, scanning, ignored);
        self.search_caret_rect = Some(caret_rect);
        draw_top(&mut p, &g, info.as_ref(), &opts, sort, reverse, group, mouse);
        draw_ranking(&mut p, &g, scores);
        draw_bottom(&mut p, &g, &opts, mouse, focus, back_t);
        draw_dropdowns(&mut p, &g, dropdown, sort, group, mouse);
        if let Some(items) = items {
            draw_bm_menu(&mut p, &g, mouse, info.as_ref(), &items, self.picker.as_ref());
        }
        if overlay_t > 0.001 {
            let og = g.for_overlay();
            let keep = p.k;
            p.k = og.k;
            draw_overlay(&mut p, &og, &opts, &base_vals, mouse, overlay_t);
            p.k = keep;
        }
        if draw_cursor && let Some([mx, my]) = mouse {
            // Stable draws its cursor at the picture's pixel size, whatever the window size.
            p.pic_centered("cursor", mx, my, 1.0 / g.k, WHITE);
            p.pic_centered("cursormiddle", mx, my, 1.0 / g.k, WHITE);
        }
        scene.set_window_space(false);
        self.stats.rows_built = rows_built;
        self.stats.shapes = scene.len() - start_len;
    }

    fn handle_resize(&mut self, width: u32, height: u32) {
        let _ = self.handle(crate::menu::Event::Resized { width, height });
    }
}

/// 18-artist-settled and 19-difficulty-settled: a single line on the blue panel.
fn draw_header(p: &mut Painter, g: &Geo, rd: &RowDraw<'_>, h: &HeaderDraw) {
    let s = g.s;
    let x = g.panel_x(rd.y + g.panel_h / 2.0, false) - HOVER_SLIDE * s * rd.slide + rd.wipe * s;
    let tint = if h.focused || h.open { rgb8(35, 89, 191) } else { rgb8(35, 50, 142) };
    let inset = PANEL_INSET * PANEL_SCALE * g.k;
    if p.pic("menu-button-background", x - inset, rd.y - inset, PANEL_SCALE, tint).is_none() {
        p.rect(x, rd.y, g.w - x + 40.0 * s, g.panel_h, tint);
    }
    let tx = x + 29.0 * s;
    let line = format!("{} ({} map{})", rd.title, h.maps, if h.maps == 1 { "" } else { "s" });
    // stable: a group header is not the selected row, so its text takes `SongSelectInactiveText` (white when unset).
    let (_, inactive_text) = look::song_select_colours();
    p.st(tx, rd.y + 72.5 * s, 33, inactive_text, Align::Left, Weight::Light, &line, g.w - tx - 30.0 * s);
}

fn draw_row(p: &mut Painter, g: &Geo, rd: &RowDraw<'_>) {
    if let Some(h) = &rd.header {
        draw_header(p, g, rd, h);
        return;
    }
    let s = g.s;
    let set = matches!(rd.row, Row::Set(_));
    let x = g.panel_x(rd.y + g.panel_h / 2.0, set) - HOVER_SLIDE * s * rd.slide + rd.wipe * s;
    let (y, h) = (rd.y, g.panel_h);
    let (tint, a) = if set {
        (SET_TINT, 1.0)
    } else if rd.selected {
        (SEL_TINT, 0.93)
    } else {
        (DIFF_TINT, 1.0)
    };
    let inset = PANEL_INSET * PANEL_SCALE * g.k;
    let drawn = p.pic("menu-button-background", x - inset, y - inset, PANEL_SCALE, alpha(tint, a)).is_some();
    if !drawn {
        p.rect(x, y, g.w - x + 40.0 * s, h, alpha(tint, a));
    }
    let thumb_w = 160.0 * s;
    match rd.thumb {
        Some(img) => p.cover(img, x, y, thumb_w, h, if set { [1.0, 1.0, 1.0, SET_THUMB_ALPHA] } else { WHITE }),
        None => p.rect(x, y, thumb_w, h, [1.0, 1.0, 1.0, 0.14]),
    }
    let mut tx = x + if set { 179.0 } else { 182.0 } * s;
    if let Some(rank) = rd.rank {
        let icon = format!("ranking-{rank}-small");
        if p.pic_centered(&icon, x + 192.0 * s, y + 60.0 * s, 1.0, WHITE) {
            tx += 39.0 * s;
        }
    }
    let max_w = (g.w - tx - 30.0 * s).max(10.0);
    // stable: the selected row's text is `SongSelectActiveText`, a closed set's is `SongSelectInactiveText` at
    // full strength, and an unselected difficulty's title and artist are the inactive colour at 30% (measured on
    // `.assets/stable-ref/2026-12-15/<skin>/1-song-select.png`: core pixels are exactly the `skin.ini` colours).
    let (active_text, inactive_text) = look::song_select_colours();
    let (title_col, sub_col) = if set {
        (inactive_text, inactive_text)
    } else if rd.selected {
        (active_text, active_text)
    } else {
        (alpha(inactive_text, 0.30), alpha(inactive_text, 0.30))
    };
    p.st(tx, y + 33.0 * s, 22, title_col, Align::Left, Weight::Light, rd.title, max_w);
    let mut sub = std::mem::take(&mut p.tmp);
    sub.clear();
    sub.push_str(rd.artist);
    sub.push_str(" // ");
    sub.push_str(rd.creator);
    let sub_y = if set { 58.0 } else { 62.0 };
    p.st(tx, y + sub_y * s, 16, sub_col, Align::Left, Weight::Regular, &sub, max_w);
    p.tmp = sub;
    if set && rd.diff.is_empty() {
        return;
    }
    let name_col = if rd.selected { active_text } else { inactive_text };
    p.st(tx, y + 87.0 * s, 16, name_col, Align::Left, Weight::Bold, rd.diff, max_w);
    draw_stars(p, g, tx + 12.0 * s, y + 99.0 * s, rd.stars.unwrap_or(0.0), if rd.selected { active_text } else { inactive_text });
}

/// Ten star slots: whole stars full size, the next one by its fraction, the rest small and faint.
fn draw_stars(p: &mut Painter, g: &Geo, x0: f32, cy: f32, stars: f64, col: Color) {
    let s = g.s;
    let star = p.lookup("star");
    for i in 0..10 {
        let cx = x0 + 38.1 * s * i as f32;
        let v = (stars - i as f64).clamp(0.0, 1.0) as f32;
        // 24 px for a full star, 11 px for an empty slot (measured).
        let (size, a) = if v >= 1.0 { (24.0, 1.0) } else if v > 0.0 { (11.0 + 13.0 * v, 1.0) } else { (11.0, 0.40) };
        let c = alpha(if v == 0.0 { WHITE } else { col }, a);
        if let Some(pic) = star {
            let w = size * s;
            let h = w * pic.size[1] / pic.size[0];
            p.scene.lazy_image(pic.img, [cx, cy], [w, h], c);
        } else {
            p.scene.disc([cx, cy], size * s * 0.4, c, c, Blend::Alpha);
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
    p.rect(g.w - 8.0 * s, y, 8.0 * s, th, [1.0, 1.0, 1.0, 0.9]);
}

#[allow(clippy::too_many_arguments)]
fn draw_search(p: &mut Painter, g: &Geo, query: &str, committed_len: usize, ime_selection: (usize, usize), caret_on: bool, matches: usize, scanning: usize, ignored: &[String]) -> ([f32; 2], [f32; 2]) {
    let s = g.s;
    let x = g.rx(1525.0);
    let base = 146.0 * s;
    let left = g.rx(1407.0);
    p.rect(left, 115.0 * s, g.w - left, if query.is_empty() { 50.0 } else { 68.0 } * s, alpha(BLACK, 0.35));
    p.st(g.rx(1430.0), base, 17, GREEN, Align::Left, Weight::Bold, "Search:", 140.0 * s);
    let max_w = g.w - x - 24.0 * s;
    if query.is_empty() {
        p.st(x, base, 17, WHITE, Align::Left, Weight::Bold, "Type to search!", max_w);
        ([x, base - 19.0 * s], [2.0 * s, 24.0 * s])
    } else {
        let clean = p.clean(query);
        let mut start = 0;
        while p.width(&clean[start..], 17, Weight::Bold) > max_w * 0.7 && start < clean.len() {
            start += clean[start..].chars().next().map_or(1, char::len_utf8);
        }
        let shown = clean[start..].to_string();
        let w = p.width(&shown, 17, Weight::Bold);
        p.st(x, base, 17, WHITE, Align::Left, Weight::Bold, &shown, max_w);
        // The IME composition (after the committed query) carries its selection underlined, with the caret at the
        // selection's start. Byte offsets into `shown` are taken from the raw query lengths: `clean` swaps undrawable
        // characters one-for-one, so this is exact unless such a character sits before the composition.
        let comp_byte = |chars_into_comp: usize| -> usize {
            let comp = &query[committed_len.min(query.len())..];
            let byte = committed_len + comp.chars().take(chars_into_comp).map(char::len_utf8).sum::<usize>();
            byte.saturating_sub(start).min(shown.len())
        };
        let composing = query.len() > committed_len;
        let caret_x = if composing { x + p.width(&shown[..comp_byte(ime_selection.0)], 17, Weight::Bold) } else { x + w };
        if composing {
            let a = caret_x;
            let b = x + p.width(&shown[..comp_byte(ime_selection.1)], 17, Weight::Bold);
            if b > a {
                p.rect(a, base + 4.0 * s, b - a, 2.0 * s, [1.0, 1.0, 1.0, 0.8]);
            }
        }
        if caret_on {
            p.rect(caret_x + 2.0 * s, base - 19.0 * s, 2.0 * s, 24.0 * s, WHITE);
        }
        let caret_rect = ([caret_x, base - 19.0 * s], [2.0 * s, 24.0 * s]);
        let note = if scanning > 0 {
            format!("reading maps, {scanning} left")
        } else if !ignored.is_empty() {
            format!("no data for: {}", ignored.join(", "))
        } else {
            format!("{matches} {} found!", if matches == 1 { "match" } else { "matches" })
        };
        p.st(g.rx(1429.0), base + 21.0 * s, 15, WHITE, Align::Left, Weight::Bold, &note, 460.0 * s);
        caret_rect
    }
}

/// title, artist, creator, difficulty name, song source, length (ms, lazer's playable length), BPM, stars, header numbers.
type Info<'a> = (&'a str, &'a str, &'a str, &'a str, &'a str, f64, f64, Option<f64>, Option<Option<crate::header::Header>>);

#[allow(clippy::too_many_arguments)]
fn draw_top(p: &mut Painter, g: &Geo, info: Option<&Info<'_>>, opts: &crate::options::PlayOptions, sort: SortMode, reverse: bool, group: GroupMode, mouse: Option<[f32; 2]>) {
    let s = g.s;
    // The black bar, the left block and the blue lines are one picture.
    if p.pic("songselect-top", 0.0, 0.0, 1.0, WHITE).is_none() {
        p.rect(0.0, 0.0, g.w, 110.0 * s, BLACK);
        p.rect(0.0, 0.0, 510.0 * s, 205.0 * s, BLACK);
        p.rect(0.0, 205.0 * s - 3.5 * s, 510.0 * s, 3.5 * s, rgb8(49, 94, 237));
        p.rect(700.0 * s, 110.0 * s, g.w - 700.0 * s, 3.5 * s, rgb8(49, 94, 237));
    }
    // The picture is 1366 base pixels wide: on a window wider than that, black fills to the right.
    let pw = p.lookup("songselect-top").map_or(0.0, |q| q.size[0] * g.k);
    if pw < g.w {
        p.rect(pw, 0.0, g.w - pw, 110.0 * s, BLACK);
        p.rect(pw, 110.0 * s, g.w - pw, 3.5 * s, rgb8(49, 94, 237));
    }
    // The status picture: stable shows a question mark for a map without an online status.
    p.pic("selection-question", 16.0 * s, 10.0 * s, 1.0, WHITE);

    let x = 6.0 * s;
    match info {
        Some((title, artist, creator, diff, source, len, bpm, stars, header)) => {
            // Stable puts the song's source in front of the artist ("osu! (tieff) - Sunflower [Collab Normal]"), measured on four captures.
            let name = if source.is_empty() { format!("{artist} - {title} [{diff}]") } else { format!("{source} ({artist}) - {title} [{diff}]") };
            p.st(55.0 * s, 26.0 * s, 25, WHITE, Align::Left, Weight::Light, &name, g.w * 0.6 - 55.0 * s);
            p.st(56.0 * s, 48.0 * s, 17, WHITE, Align::Left, Weight::Regular, &format!("Mapped by {creator}"), 600.0 * s);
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
            p.st(x, 75.0 * s, 16, WHITE, Align::Left, Weight::Bold, &format!("Length: {} BPM: {} Objects: {}", fmt_len(stable_length(*len, header)), fmt_bpm(*bpm), objects), 640.0 * s);
            p.st(x, 102.0 * s, 16, WHITE, Align::Left, Weight::Regular, &format!("Circles: {c} Sliders: {sl} Spinners: {sp}"), 640.0 * s);
            let ov = |o: Override, v: Option<f32>| match opts.get(o) {
                Some(x) => format!("{x:.1}").trim_end_matches(".0").to_string(),
                None => v.map_or("-".into(), |v| format!("{v:.1}").trim_end_matches(".0").to_string()),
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
                stars.map_or("-".to_string(), |v| format!("{:.2}", (v * 100.0).floor() / 100.0).trim_end_matches('0').trim_end_matches('.').to_string())
            );
            p.st(5.0 * s, 121.0 * s, 11, WHITE, Align::Left, Weight::Regular, &small, 560.0 * s);
            let w = p.width(&small, 11, Weight::Regular);
            p.pic("star", 5.0 * s + w + 2.0 * s, 110.0 * s, 0.19, WHITE);
        }
        None => p.st(55.0 * s, 26.0 * s, 25, WHITE, Align::Left, Weight::Light, "No map selected", 600.0 * s),
    }

    // Group and Sort: a label, the box with the current choice, and the group tabs.
    p.st(g.rx(1127.0), 74.0 * s, 30, GROUP_BLUE, Align::Left, Weight::Light, "Group", 130.0 * s);
    p.st(g.rx(1547.0), 74.0 * s, 30, SORT_GREEN, Align::Left, Weight::Light, "Sort", 90.0 * s);
    let gl = group.label_for_box();
    draw_box(p, g, g.group_box(), gl, GROUP_BLUE);
    let sl = format!("{}{}", sort_label(sort), if reverse { " (reversed)" } else { "" });
    draw_box(p, g, g.sort_box(), &sl, SORT_GREEN);
    let hov = |r: Rect| mouse.is_some_and(|[x, y]| r.contains(x, y));
    // Tabs: each is drawn over the one before it; the chosen one last, in white.
    for pass in 0..2 {
        for (i, m) in GroupMode::TABS.iter().enumerate() {
            let on = *m == group;
            if (pass == 1) != on {
                continue;
            }
            let r = g.tab(i);
            let tab_w = 143.0 * g.k;
            let col = if on {
                WHITE
            } else if !m.available() {
                rgb8(190, 30, 55)
            } else if hov(r) {
                rgb8(238, 60, 96)
            } else {
                TAB_RED
            };
            let (tx, ty) = (r.x, r.y - 1.0 * s);
            if p.pic("selection-tab", tx, ty, 1.0, col).is_none() {
                p.rect(r.x, r.y, r.w - 1.0 * s, r.h, col);
            }
            let _ = tab_w;
            let tc = if on { BLACK } else if m.available() { WHITE } else { [1.0, 1.0, 1.0, 0.7] };
            p.st(r.x + 90.0 * s, 100.0 * s, 13, tc, Align::Center, Weight::Bold, m.label(), 160.0 * s);
        }
    }
}

impl GroupMode {
    fn label_for_box(self) -> &'static str {
        self.label()
    }
}

/// A drop-down box: black, with a thin coloured outline, the current choice and a chevron.
fn draw_box(p: &mut Painter, g: &Geo, r: Rect, text: &str, edge: Color) {
    let s = g.s;
    p.pill(r.x, r.y, r.w, r.h, 5.0 * s, alpha(edge, 0.9));
    p.pill(r.x + 1.0 * s, r.y + 1.0 * s, r.w - 2.0 * s, r.h - 2.0 * s, 4.0 * s, BLACK);
    p.st(r.x + 7.0 * s, r.y + 23.5 * s, 18, WHITE, Align::Left, Weight::Regular, text, r.w - 50.0 * s);
    p.scene.chevron([r.x + r.w - 24.0 * s, r.y + r.h / 2.0 - 2.0 * s], std::f32::consts::FRAC_PI_2, 13.0 * s, 4.0 * s, WHITE, Blend::Alpha);
}

fn draw_dropdowns(p: &mut Painter, g: &Geo, dd: Option<Dropdown>, sort: SortMode, group: GroupMode, mouse: Option<[f32; 2]>) {
    let Some(dd) = dd else { return };
    let s = g.s;
    let (bx, n) = match dd {
        Dropdown::Group => (g.group_box(), GroupMode::ALL.len()),
        Dropdown::Sort => (g.sort_box(), SortMode::ALL.len()),
    };
    let top = g.dd_item(bx, 0);
    p.pill(top.x, top.y, top.w, n as f32 * top.h, 6.0 * s, alpha(BLACK, 0.93));
    for i in 0..n {
        let (label, current) = match dd {
            Dropdown::Group => (GroupMode::ALL[i].label(), GroupMode::ALL[i] == group),
            Dropdown::Sort => (sort_label(SortMode::ALL[i]), SortMode::ALL[i] == sort),
        };
        let r = g.dd_item(bx, i);
        if mouse.is_some_and(|[x, y]| r.contains(x, y)) {
            p.rect(r.x, r.y, r.w, r.h, rgb8(30, 60, 110));
        }
        let weight = if current { Weight::Bold } else { Weight::Regular };
        p.st(r.x + 21.0 * s, r.y + 24.0 * s, 16, WHITE, Align::Left, weight, label, r.w - 25.0 * s);
    }
}

// 16-options-window. Use the player's three-piece button art, including its transparent border.
fn draw_bm_menu(p: &mut Painter, g: &Geo, mouse: Option<[f32; 2]>, info: Option<&Info<'_>>, items: &[BmItem], picker: Option<&crate::menu::CollectionPicker>) {
    let s = g.s;
    p.rect(0.0, 0.0, g.w, g.h, alpha(BLACK, 0.95));
    let title = info.map_or_else(|| "No map selected".to_owned(), |i| format!("{} - {}", i.1, i.0));
    let prompt = if picker.is_some() { "Click to add or remove this difficulty. Scroll for more, or type a new name and press Enter." } else { "What do you want to do with this beatmap?" };
    p.st(12.0 * s, 46.0 * s, 33, WHITE, Align::Left, Weight::Light, &title, g.w - 24.0 * s);
    p.st(12.0 * s, 101.0 * s, 33, WHITE, Align::Left, Weight::Light, prompt, g.w - 24.0 * s);
    for (i, item) in items.iter().enumerate() {
        let r = g.bm_item(i, items.len());
        let hot = mouse.is_some_and(|[x, y]| r.contains(x, y));
        let dynamic;
        let (label, col) = match item {
            BmItem::Manage => ("Manage Collections", rgb8(134, 185, 30)),
            BmItem::Collection(i) => {
                let picker = picker.expect("collection item requires a picker");
                let c = &picker.collections[*i];
                let included = c.md5s.contains(&picker.md5);
                dynamic = format!("{} {}", if included { "Remove from" } else { "Add to" }, c.name);
                (dynamic.as_str(), if included { rgb8(188, 105, 197) } else { rgb8(134, 185, 30) })
            }
            BmItem::Create => {
                let picker = picker.expect("new collection requires a picker");
                let name = picker.name.trim();
                dynamic = if name.is_empty() { "Type a new collection name".to_owned() }
                    else if picker.collections.iter().any(|c| c.name.eq_ignore_ascii_case(name)) { "That name is already in use".to_owned() }
                    else { format!("Create and add to {name}") };
                (dynamic.as_str(), rgb8(134, 185, 30))
            }
            BmItem::OpenMods => ("Mods (F1)", rgb8(235, 49, 0)),
            BmItem::ResetPractice => ("Reset practice options", rgb8(235, 49, 0)),
            BmItem::ClearSearch => ("Clear search", rgb8(188, 105, 197)),
            BmItem::ClearScoresDisabled => ("Clear local scores", rgb8(70, 70, 70)),
            BmItem::Cancel => ("Cancel", rgb8(108, 108, 108)),
        };
        let col = if hot && !matches!(item, BmItem::ClearScoresDisabled) { mix(col, WHITE, 0.2) } else { col };
        let y = r.y - 5.5 * s;
        let h = 90.0 * s;
        let cap = 20.0 * s;
        let inset = 13.0 * s;
        if p.pic_rect("button-middle", r.x + inset, y, r.w - 2.0 * inset, h, col) {
            p.pic_rect("button-left", r.x + inset - cap, y, cap, h, col);
            p.pic_rect("button-right", r.x + r.w - inset, y, cap, h, col);
        } else {
            p.pill(r.x, r.y, r.w, r.h, 5.0 * s, col);
        }
        let line = if picker.is_some() { label.to_owned() } else { format!("{}. {label}", i + 1) };
        p.st(g.w / 2.0, r.y + 54.0 * s, 41, WHITE, Align::Center, Weight::Regular, &line, r.w - 20.0 * s);
    }
}

/// The "Local Ranking" box and the list under it: the saved scores of the selected difficulty, best first. With none,
/// stable's own "No records set!" picture.
// shortcut: stable's own row look was not measured (no screenshot of a played map's ranking list); the rows are a guess
// from memory, and there is no scrolling past the rows that fit. Measure when a stable screenshot with scores exists.
fn draw_ranking(p: &mut Painter, g: &Geo, scores: &[crate::scores::ScoreRow]) {
    let s = g.s;
    let r = g.ranking_box();
    p.rect(r.x, r.y, r.w, r.h, rgb8(235, 240, 250));
    p.rect(r.x + 1.0 * s, r.y + 1.0 * s, r.w - 2.0 * s, r.h - 2.0 * s, BLACK);
    p.st(r.x + 7.0 * s, r.y + 24.0 * s, 19, WHITE, Align::Left, Weight::Light, "Local Ranking", r.w - 60.0 * s);
    p.scene.chevron([r.x + r.w - 24.0 * s, r.y + r.h / 2.0 - 2.0 * s], std::f32::consts::FRAC_PI_2, 13.0 * s, 4.0 * s, WHITE, Blend::Alpha);
    // The chat button next to it: stable draws a speech bubbles icon in a bordered box.
    let c = Rect { x: 467.0 * s, y: 167.0 * s, w: 30.0 * s, h: 30.0 * s };
    p.pill(c.x, c.y, c.w, c.h, 5.0 * s, rgb8(240, 220, 130));
    p.pill(c.x + 2.0 * s, c.y + 2.0 * s, c.w - 4.0 * s, c.h - 4.0 * s, 4.0 * s, rgb8(14, 14, 24));
    match p.sf.and_then(|f| f.icons) {
        // FontAwesome "comments".
        Some(ic) => p.scene.stable_text(ic, 17, p.k, [c.x + c.w / 2.0, c.y + 21.0 * s], WHITE, Align::Center, "\u{f086}"),
        None => p.st(c.x + c.w / 2.0, c.y + 21.0 * s, 16, WHITE, Align::Center, Weight::Bold, "...", c.w),
    }
    if scores.is_empty() {
        if p.pic("selection-norecords", 14.0 * s, 226.0 * s, 1.0, WHITE).is_none() {
            p.st(20.0 * s, 260.0 * s, 20, [0.4, 0.8, 1.0, 1.0], Align::Left, Weight::Light, "No records set!", 400.0 * s);
        }
        return;
    }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
    let (top, pitch, h) = (r.y + r.h + 9.0 * s, 64.0 * s, 60.0 * s);
    let fit = (((g.bottom_bar_y - 8.0 * s) - top) / pitch).floor().max(0.0) as usize;
    for (i, row) in scores.iter().take(fit).enumerate() {
        let y = top + i as f32 * pitch;
        // The rank letter of the first row lights it, as stable tints the best row.
        p.rect(r.x, y, r.w, h, [0.0, 0.0, 0.0, 0.62]);
        p.rect(r.x, y, 4.0 * s, h, if i == 0 { rgb8(255, 204, 34) } else { rgb8(60, 110, 200) });
        p.st(r.x + 14.0 * s, y + 38.0 * s, 15, [1.0, 1.0, 1.0, 0.55], Align::Left, Weight::Bold, &format!("#{}", i + 1), 40.0 * s);
        let icon = format!("ranking-{}-small", row.rank);
        if p.pic(&icon, r.x + 58.0 * s, y + 14.0 * s, 1.0, WHITE).is_none() {
            p.st(r.x + 58.0 * s, y + 38.0 * s, 22, WHITE, Align::Left, Weight::Bold, &row.rank, 50.0 * s);
        }
        let tx = r.x + 128.0 * s;
        p.st(tx, y + 22.0 * s, 15, WHITE, Align::Left, Weight::Bold, &row.name, 140.0 * s);
        p.st(tx, y + 42.0 * s, 13, WHITE, Align::Left, Weight::Regular, &format!("Score: {}", crate::scores::thousands(row.score)), 200.0 * s);
        p.st(tx, y + 56.0 * s, 11, [1.0, 1.0, 1.0, 0.75], Align::Left, Weight::Regular, &format!("{}x   {:.2}%", row.combo, row.accuracy * 100.0), 200.0 * s);
        let rx = r.x + r.w - 10.0 * s;
        p.st(rx, y + 22.0 * s, 14, rgb8(255, 204, 34), Align::Right, Weight::Bold, &row.mods, 110.0 * s);
        p.st(rx, y + 56.0 * s, 11, [1.0, 1.0, 1.0, 0.6], Align::Right, Weight::Regular, &crate::scores::ago(now, row.date_ms), 110.0 * s);
    }
    // shortcut: a click on a row does nothing yet (stable opens the replay; replays are not built); wire it when they are.
}

/// The skin's back button at the window's bottom left, at the picture's own size (`t` seconds of menu time).
/// Frames (`menu-back-0`, ...) loop at 59 fps (the rate the results screen's same button uses) and draw at 90%
/// unless hovered; a single picture draws at full strength. `false` when the skin has neither (the default skin).
// stable: matched to `.assets/stable-ref/2026-12-15/<skin>/1-song-select.png` bottom-left corners.
fn draw_menu_back(p: &mut Painter, g: &Geo, mouse: Option<[f32; 2]>, t: f32) -> bool {
    let mut frames: Vec<look::Pic> = Vec::new();
    let mut i = 0;
    while let Some(pic) = p.lookup(&format!("menu-back-{i}")) {
        frames.push(pic);
        i += 1;
    }
    let (pic, animated) = if frames.is_empty() {
        match p.lookup("menu-back") {
            Some(pic) => (pic, false),
            None => return false,
        }
    } else {
        let n = frames.len();
        let at = ((t * 59.0).floor() as i64).rem_euclid(n as i64) as usize;
        (frames[at], n > 1)
    };
    let size = [pic.size[0] * g.k, pic.size[1] * g.k];
    let y = g.h - size[1];
    let hot = mouse.is_some_and(|[mx, my]| mx >= 0.0 && mx < size[0] && my >= y && my < g.h);
    let a = if hot || !animated { 1.0 } else { 0.9 };
    p.scene.lazy_image(pic.img, [size[0] / 2.0, y + size[1] / 2.0], size, [1.0, 1.0, 1.0, a]);
    true
}

fn draw_bottom(p: &mut Painter, g: &Geo, opts: &crate::options::PlayOptions, mouse: Option<[f32; 2]>, focus: Override, back_t: f32) {
    let s = g.s;
    // The black bar with its blue line: one picture stretched over the width.
    let bar_h = 101.0 * g.k;
    if !p.pic_rect("songselect-bottom", 0.0, g.h - bar_h, g.w, bar_h, WHITE) {
        p.rect(0.0, g.bottom_bar_y, g.w, g.h - g.bottom_bar_y, BLACK);
        p.rect(0.0, g.bottom_bar_y - 2.0 * s, g.w, 4.0 * s, rgb8(49, 94, 237));
    }
    let hov = |r: Rect| mouse.is_some_and(|[x, y]| r.contains(x, y));
    let defs: [(Rect, &str, &str, bool); 4] = [
        (g.mode_btn(), "selection-mode", "selection-mode-over", false),
        (g.mods_btn(), "selection-mods", "selection-mods-over", true),
        (g.random_btn(), "selection-random", "selection-random-over", true),
        (g.options_btn(), "selection-options", "selection-options-over", true),
    ];
    for (r, name, over, live) in defs {
        let pic = if live && hov(r) { over } else { name };
        if p.pic(pic, r.x, r.y, 1.0, WHITE).is_none() {
            p.rect(r.x, r.y, r.w, r.h, rgb8(40, 40, 44));
        }
    }
    // The mode icon: osu!standard only.
    let m = g.mode_btn();
    p.pic_centered("mode-osu-small", m.x + m.w / 2.0 + 2.0 * s, m.y + 48.0 * s, 1.0, WHITE);
    // Back: the skin's `menu-back` picture (animated `menu-back-0..N` when it has frames) flush bottom-left, as
    // stable draws it on the 2026-12-15 captures; without one, stable's pink slanted button below.
    let b = g.back_btn();
    if !draw_menu_back(p, g, mouse, back_t) {
        let col = if hov(b) { rgb8(255, 96, 178) } else { rgb8(238, 51, 153) };
        // The picture's opaque part is 313 x 88 of 320 x 116: scale so that part fills the button.
        if !p.pic_rect("back-button-layer", b.x, b.y, b.w * 320.0 / 313.0, b.h * 116.0 / 88.0, col) {
            p.rect(b.x, b.y, b.w - 12.0 * s, b.h, col);
        }
        p.scene.disc([b.x + 20.0 * s, b.y + b.h / 2.0], 15.0 * s, WHITE, WHITE, Blend::Alpha);
        p.scene.chevron([b.x + 19.0 * s, b.y + b.h / 2.0], std::f32::consts::PI, 13.0 * s, 3.0 * s, col, Blend::Alpha);
        p.st(b.x + 53.0 * s, b.y + 44.0 * s, 21, WHITE, Align::Left, Weight::Light, "back", 70.0 * s);
    }
    // Where stable shows the player ("Guest / Click to sign in!") this client shows the practice options in force.
    let mut parts = vec![format!("{:.2}x", opts.speed)];
    for (on, label) in [(opts.easy, "EZ"), (opts.hard_rock, "HR"), (opts.hidden, "HD"), (opts.auto, "Auto")] {
        if on {
            parts.push(label.into());
        }
    }
    for o in Override::ALL {
        if let Some(v) = opts.get(o) {
            parts.push(format!("{} {:.1}", o.label(), v));
        }
    }
    let ux = 999.0 * s;
    p.st(ux, g.h - 85.0 * s, 19, WHITE, Align::Left, Weight::Light, "Practice", 500.0 * s);
    p.st(ux, g.h - 62.0 * s, 14, WHITE, Align::Left, Weight::Regular, &parts.join("   "), 640.0 * s);
    p.st(ux, g.h - 40.0 * s, 11, [1.0, 1.0, 1.0, 0.55], Align::Left, Weight::Regular, &format!("F1 mods   F2 random   F3 options   Tab sort   Enter play   picking {}", focus.label()), 640.0 * s);
    // The bar at the bottom middle.
    p.pill(1057.0 * s, g.h - 15.0 * s, 276.0 * s, 12.0 * s, 6.0 * s, rgb8(150, 150, 150));
    p.pill(1058.0 * s, g.h - 14.0 * s, 274.0 * s, 10.0 * s, 5.0 * s, rgb8(52, 52, 52));
    // The cookie.
    let (cc, cr) = g.cookie();
    if !p.pic_centered("menu-osu", cc[0], cc[1], 2.0 * cr / (540.0 * g.k), WHITE) {
        p.scene.disc(cc, cr, rgb8(255, 140, 192), rgb8(233, 88, 156), Blend::Alpha);
    }
}

fn draw_overlay(p: &mut Painter, g: &Geo, o: &crate::options::PlayOptions, base: &[(Override, f32)], mouse: Option<[f32; 2]>, t: f32) {
    let s = g.s;
    let lay = overlay::layout(g);
    p.rect(0.0, 0.0, g.w, g.h, [0.0, 0.0, 0.0, 0.94 * t]);
    let white = alpha(WHITE, t);
    p.st(lay.desc_x, lay.desc_baseline[0], 33, white, Align::Left, Weight::Light, "Mods provide different ways to enjoy gameplay. Some have an effect on the score you can", g.w);
    p.st(lay.desc_x, lay.desc_baseline[1], 33, white, Align::Left, Weight::Light, "achieve during ranked play. Others are just for fun.", g.w);
    let multi = score_multiplier(o);
    p.st(g.w / 2.0, lay.multiplier_baseline, 41, white, Align::Center, Weight::Light, &format!("Score Multiplier: {multi:.2}x"), g.w);
    let green = alpha(rgb8(60, 205, 30), t);
    let orange = alpha(rgb8(255, 90, 20), t);
    p.st(lay.cat_x, lay.cat_baseline[0], 33, green, Align::Left, Weight::Light, "Difficulty Reduction", 430.0 * s);
    p.st(lay.cat_x, lay.cat_baseline[1], 33, orange, Align::Left, Weight::Light, "Difficulty Increase", 430.0 * s);
    p.st(lay.cat_x, lay.cat_baseline[2], 33, white, Align::Left, Weight::Light, "Special", 430.0 * s);
    p.st(lay.practice_label.0, lay.practice_label.1, 33, white, Align::Left, Weight::Light, "Practice", 430.0 * s);
    let hov = |r: &Rect| mouse.is_some_and(|[x, y]| r.contains(x, y));
    let mut tip: Option<(String, [f32; 2])> = None;
    for (item, r) in &lay.items {
        match item {
            OvItem::Mod(k) => {
                let on = match k {
                    ModKind::Easy => o.easy,
                    ModKind::HardRock => o.hard_rock,
                    ModKind::Hidden => o.hidden,
                    ModKind::Half => (o.speed - 0.75).abs() < 1e-9,
                    ModKind::Double => (o.speed - 1.5).abs() < 1e-9,
                    ModKind::Auto => o.auto,
                    ModKind::NoFail => o.no_fail,
                    ModKind::SuddenDeath => o.sudden_death,
                    ModKind::Flashlight => o.flashlight,
                    ModKind::Relax => o.assist.relax,
                    ModKind::Autopilot => o.assist.autopilot,
                    ModKind::SpunOut => o.assist.spun_out,
                    ModKind::ScoreV2 => false,
                };
                let works = k.works();
                let hot = hov(r);
                let grow = if on { 1.12 } else if hot && works { 1.08 } else { 1.0 };
                let a = t * if works { 1.0 } else { 0.35 } * if on || hot || !works { 1.0 } else { 0.92 };
                // The pictures have a transparent rim: stable draws the opaque part at the full 90 x 87.
                let (c, w, h) = (r.center(), r.w * grow * 1.075, r.h * grow * 1.075);
                if on {
                    p.scene.pill(c, [w + 6.0 * s, h + 6.0 * s], 0.0, 8.0 * s, [0.0; 4], 3.0 * s, alpha(WHITE, t), 12.0 * s, 0.5 * t, Blend::Alpha);
                }
                if let Some(pic) = p.lookup(k.picture()) {
                    p.scene.lazy_image(pic.img, c, [w, h], [1.0, 1.0, 1.0, a]);
                } else {
                    p.pill(c[0] - w / 2.0, c[1] - h / 2.0, w, h, 6.0 * s, alpha(rgb8(70, 90, 130), a));
                    p.st(c[0], c[1] + 6.0 * s, 14, alpha(WHITE, a), Align::Center, Weight::Bold, k.name(), r.w);
                }
                if hot {
                    tip = Some((k.tip(), [r.x + r.w * 0.5, r.y + r.h * 0.85]));
                }
            }
            OvItem::Slider(_) => {}
            OvItem::Reset => bar(p, g, r, "1. Reset All Mods", rgb8(229, 52, 0), hov(r), t, lay.bar_baseline[0]),
            OvItem::Close => bar(p, g, r, "2. Close", rgb8(150, 150, 150), hov(r), t, lay.bar_baseline[1]),
        }
    }
    for (st, r) in &lay.cells {
        let (label, value, frac, set) = match st {
            Stepper::Speed => ("Speed".to_string(), format!("{:.2}x", o.speed), ((o.speed - crate::options::SPEED_MIN) / (crate::options::SPEED_MAX - crate::options::SPEED_MIN)) as f32, (o.speed - 1.0).abs() > 1e-9),
            Stepper::Diff(ov) => {
                let b = base.iter().find(|(k, _)| k == ov).map_or(5.0, |(_, v)| *v);
                match o.get(*ov) {
                    Some(v) => (ov.label().to_string(), format!("{v:.1}"), v / 10.0, true),
                    None => (ov.label().to_string(), format!("{b:.1}"), b / 10.0, false),
                }
            }
        };
        let col = if set { rgb8(255, 170, 50) } else { [1.0, 1.0, 1.0, 0.7] };
        p.st(r.x, r.y + 25.0 * s, 15, alpha(GROUP_BLUE, t), Align::Left, Weight::Regular, &label, r.w);
        p.st(r.x + r.w, r.y + 25.0 * s, 15, alpha(col, t), Align::Right, Weight::Regular, &value, r.w);
        // The slider: a thin bar with a round handle.
        let (bx, by) = (r.x, r.y + 56.0 * s);
        p.rect(bx, by - 2.0 * s, r.w, 4.0 * s, alpha([1.0, 1.0, 1.0, 0.35], t));
        p.rect(bx, by - 2.0 * s, r.w * frac.clamp(0.0, 1.0), 4.0 * s, alpha(if set { rgb8(255, 170, 50) } else { [0.8, 0.8, 0.8, 1.0] }, t));
        let hx = bx + r.w * frac.clamp(0.0, 1.0);
        p.scene.disc([hx, by], 8.0 * s, alpha(WHITE, t), alpha(WHITE, t), Blend::Alpha);
    }
    if let Some((text, at)) = tip {
        // Stable's tooltip: a small box with a thin outline just right of and below the pointer.
        let at = mouse.map_or(at, |[x, y]| [x + 10.0 * s, y + 12.0 * s]);
        let w = p.width(&text, 13, Weight::Regular) + 8.0 * s;
        let x = at[0].min(g.w - w - 4.0 * s);
        let y = at[1];
        p.rect(x - 1.0 * s, y - 1.0 * s, w + 2.0 * s, 22.0 * s, alpha(rgb8(200, 200, 220), t));
        p.rect(x, y, w, 20.0 * s, alpha(BLACK, t));
        p.st(x + 4.0 * s, y + 15.0 * s, 13, white, Align::Left, Weight::Regular, &text, g.w);
    }
}

/// stable's score multiplier of the mods that work here (Easy 0.5, Half Time 0.3, Hard Rock 1.06, Hidden 1.06, Double
/// Time 1.12, No Fail 0.5, Flashlight 1.12, Spun Out 0.9, Relax and Autopilot 0; Sudden Death and Auto 1), as stable's
/// mod select shows them in `.assets/stable-ref/2026-12-15/default/multiplier-*.png` and `05-mods-auto.png`.
fn score_multiplier(o: &crate::options::PlayOptions) -> f64 {
    let mut m = 1.0;
    if o.no_fail {
        m *= 0.5;
    }
    if o.flashlight {
        m *= 1.12;
    }
    if o.assist.spun_out {
        m *= 0.9;
    }
    if o.assist.relax || o.assist.autopilot {
        m = 0.0;
    }
    if o.easy {
        m *= 0.5;
    }
    if o.hard_rock {
        m *= 1.06;
    }
    if o.hidden {
        m *= 1.06;
    }
    if o.speed < 1.0 {
        m *= 0.3;
    } else if o.speed > 1.0 {
        m *= 1.12;
    }
    m
}

#[allow(clippy::too_many_arguments)]
fn bar(p: &mut Painter, g: &Geo, r: &Rect, label: &str, col: Color, hover: bool, t: f32, baseline: f32) {
    let c = if hover { mix(col, WHITE, 0.15) } else { col };
    let c = alpha(c, t);
    // stable: the skin's three-piece `button-left` / `button-middle` / `button-right`, tinted with the bar's
    // colour, drawn 90 units tall over the 78-unit bar (the same pieces and numbers as the Options window in
    // `draw_bm_menu`; measured on `.assets/stable-ref/2026-12-15/<skin>/2-mods.png`, e.g. Aristia's tinted
    // outline at y716 and y805 around the y722 bar). A skin without the pieces keeps the plain bar.
    let s = g.s;
    let (y, h, cap, inset) = (r.y - 5.5 * s, 90.0 * s, 20.0 * s, 13.0 * s);
    if p.pic_rect("button-middle", r.x + inset, y, r.w - 2.0 * inset, h, c) {
        p.pic_rect("button-left", r.x + inset - cap, y, cap, h, c);
        p.pic_rect("button-right", r.x + r.w - inset, y, cap, h, c);
    } else {
        p.rect(r.x, r.y, r.w, r.h, c);
    }
    p.st(r.x + r.w / 2.0, baseline, 43, alpha(WHITE, t), Align::Center, Weight::Light, label, r.w);
}

#[cfg(test)]
mod multiplier_tests {
    use super::score_multiplier;
    use crate::options::PlayOptions;

    /// The "Score Multiplier" text of real stable's mod select (captures named in `score_multiplier`'s doc).
    #[test]
    fn score_multiplier_text_matches_stable_captures() {
        let shown = |f: &dyn Fn(&mut PlayOptions)| {
            let mut o = PlayOptions::default();
            f(&mut o);
            format!("{:.2}", score_multiplier(&o))
        };
        assert_eq!(shown(&|o| o.no_fail = true), "0.50");
        assert_eq!(shown(&|o| o.sudden_death = true), "1.00");
        assert_eq!(shown(&|o| o.flashlight = true), "1.12");
        assert_eq!(shown(&|o| o.assist.relax = true), "0.00");
        assert_eq!(shown(&|o| o.assist.autopilot = true), "0.00");
        assert_eq!(shown(&|o| o.assist.spun_out = true), "0.90");
        assert_eq!(shown(&|o| o.auto = true), "1.00");
        assert_eq!(shown(&|o| { o.hidden = true; o.hard_rock = true; o.speed = 1.5; }), "1.26");
    }
}
