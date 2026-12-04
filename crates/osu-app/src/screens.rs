//! The pause, fail and results screens, laid out like osu! stable's (1920 x 1080 design, scaled and centred).
//!
//! Buttons are drawn here as stable's chamfered coloured bars; the skin's own pause pictures are not used because the
//! user's skin has a very different (neon) pause design. Rank letters, judgement icons and mod icons come from the skin.

use crate::input::Summary;
use crate::ui_assets::{UiAssets, W};
use osu_menu::Img;
use osu_render::{rgb8, Align, Blend, Color, Scene};

const WHITE: Color = [1.0, 1.0, 1.0, 1.0];

/// A rectangle exactly where asked. osu-render's `Scene::rect` covers 2 px more on the left and top and 1 px more on
/// the right and bottom than it is given (measured: a rect at 100,100 of 50 x 40 fills x 98..=150 and y 98..=140), which
/// puts these screens 1 to 2 px off stable's, so the edges are pulled in here. A proposal for osu-render is in the report.
fn crisp(scene: &mut Scene, pos: [f32; 2], size: [f32; 2], color: Color) {
    scene.rect([pos[0] + 2.0, pos[1] + 2.0], [(size[0] - 3.0).max(0.0), (size[1] - 3.0).max(0.0)], color);
}

/// Like [`crisp`] for one row of a vertical gradient: only the first row has the top edge and only the last the bottom
/// (the rows in between overlap their neighbours' spill).
fn crisp_row(scene: &mut Scene, pos: [f32; 2], size: [f32; 2], color: Color, first: bool, last: bool) {
    let (top, bottom) = (if first { 2.0 } else { 0.0 }, if last { 1.0 } else { 0.0 });
    scene.rect([pos[0] + 2.0, pos[1] + top], [(size[0] - 3.0).max(0.0), (size[1] - top - bottom).max(0.0)], color);
}

/// The 1920 x 1080 design fitted into the window, centred.
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub w: f32,
    pub h: f32,
    pub s: f32,
    pub ox: f32,
    pub oy: f32,
}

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
}

impl View {
    pub fn new(w: f32, h: f32) -> View {
        let s = (w / 1920.0).min(h / 1080.0).max(0.2);
        View { w, h, s, ox: (w - 1920.0 * s) / 2.0, oy: (h - 1080.0 * s) / 2.0 }
    }
    fn x(&self, v: f32) -> f32 {
        self.ox + v * self.s
    }
    fn y(&self, v: f32) -> f32 {
        self.oy + v * self.s
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Continue,
    Retry,
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseKind {
    Pause,
    Fail,
}

impl PauseKind {
    pub fn choices(self) -> &'static [Choice] {
        match self {
            PauseKind::Pause => &[Choice::Continue, Choice::Retry, Choice::Back],
            PauseKind::Fail => &[Choice::Retry, Choice::Back],
        }
    }
}

/// Where button `i` of the screen is (before the hover growth). The fail screen has no Continue and keeps Retry and
/// Back where the pause screen has them.
pub fn button_rect(v: &View, kind: PauseKind, i: usize) -> Rect {
    let slot = match kind {
        PauseKind::Pause => i,
        PauseKind::Fail => i + 1,
    };
    Rect { x: v.x(694.0), y: v.y(252.0 + 247.0 * slot as f32), w: 531.0 * v.s, h: 126.0 * v.s }
}

pub fn hit_choice(v: &View, kind: PauseKind, x: f32, y: f32) -> Option<usize> {
    (0..kind.choices().len()).find(|i| button_rect(v, kind, *i).contains(x, y))
}

fn colours(c: Choice) -> [Color; 3] {
    match c {
        Choice::Continue => [rgb8(170, 209, 12), rgb8(152, 187, 11), rgb8(122, 155, 0)],
        Choice::Retry => [rgb8(255, 150, 0), rgb8(221, 130, 0), rgb8(197, 109, 0)],
        Choice::Back => [rgb8(245, 26, 62), rgb8(212, 22, 54), rgb8(189, 4, 34)],
    }
}

fn label(c: Choice) -> &'static str {
    match c {
        Choice::Continue => "Continue",
        Choice::Retry => "Retry",
        Choice::Back => "Back to Menu",
    }
}

fn lerp(a: Color, b: Color, t: f32) -> Color {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, a[3] + (b[3] - a[3]) * t]
}

/// A bar with its top-left and bottom-right corners cut, filled top to bottom through `stops` (top, middle, bottom).
fn chamfered(scene: &mut Scene, r: Rect, cut: f32, stops: [Color; 3], lift: f32) {
    let rows = (r.h / 2.0).ceil().max(1.0) as usize;
    let step = r.h / rows as f32;
    for i in 0..rows {
        let t = (i as f32 + 0.5) / rows as f32;
        let c = if t < 0.5 { lerp(stops[0], stops[1], t * 2.0) } else { lerp(stops[1], stops[2], (t - 0.5) * 2.0) };
        let c = lerp(c, WHITE, lift);
        let ty = i as f32 * step;
        let left = (cut - ty).max(0.0);
        let right = (cut - (r.h - ty - step)).max(0.0);
        crisp_row(scene, [r.x + left, r.y + ty], [r.w - left - right, step + 0.5], c, i == 0, i + 1 == rows);
    }
}

/// A chamfered button as stable draws it: a thin black edge round the colour.
fn button(scene: &mut Scene, r: Rect, cut: f32, stops: [Color; 3], lift: f32, s: f32) {
    chamfered(scene, r, cut, [[0.0, 0.0, 0.0, 1.0]; 3], 0.0);
    let e = 1.5 * s.max(0.6);
    chamfered(scene, Rect { x: r.x + e, y: r.y + e, w: r.w - 2.0 * e, h: r.h - 2.0 * e }, (cut - e).max(0.0), stops, lift);
}

/// The pause screen (Continue, Retry, Back to Menu) or the fail screen (Retry, Back to Menu) over the frozen play.
#[allow(clippy::too_many_arguments)]
pub fn draw_pause(scene: &mut Scene, ui: &UiAssets, v: &View, kind: PauseKind, hover: Option<usize>, fail_text: Option<&str>) {
    scene.set_window_space(true);
    ui.stable_look(Some(v.s * 1080.0 / 768.0));
    scene.rect([0.0, 0.0], [v.w, v.h], [0.0, 0.0, 0.0, if kind == PauseKind::Fail { 0.80 } else { 0.72 }]);
    // The strip along the bottom (stable's "Visual Settings" bar, collapsed).
    crisp(scene, [0.0, v.y(980.0)], [v.w, v.h - v.y(980.0)], [0.0, 0.0, 0.0, 0.85]);
    crisp(scene, [0.0, v.y(980.0)], [v.w, 6.0 * v.s], rgb8(32, 92, 176));
    ui.text(scene, v.x(8.0), v.y(1012.0), 42.2 * v.s, rgb8(160, 205, 235), Align::Left, W::Bold, "Visual");
    ui.text(scene, v.x(120.0), v.y(1044.0), 42.2 * v.s, WHITE, Align::Left, W::Bold, "Settings");
    if let Some(t) = fail_text {
        ui.text(scene, v.x(27.0), v.y(40.0), 34.0 * v.s, WHITE, Align::Left, W::Semi, t);
        ui.text(scene, v.x(27.0), v.y(77.0), 34.0 * v.s, WHITE, Align::Left, W::Semi, "Press R to retry");
    }
    for (i, c) in kind.choices().iter().enumerate() {
        let mut r = button_rect(v, kind, i);
        let hot = hover == Some(i);
        if hot {
            // The hovered button grows around its middle.
            let k = 1.1;
            let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            r = Rect { x: cx - r.w * k / 2.0, y: cy - r.h * k / 2.0, w: r.w * k, h: r.h * k };
        }
        button(scene, r, 24.0 * v.s, colours(*c), if hot { 0.10 } else { 0.0 }, v.s);
        ui.text(scene, r.x + r.w / 2.0, r.y + r.h / 2.0 - 2.5 * v.s, 62.0 * v.s * if hot { 1.1 } else { 1.0 }, WHITE, Align::Center, W::Light, label(*c));
    }
    ui.stable_look(None);
    scene.set_window_space(false);
}

/// lazer: ScoreProcessor.RankFromScore and OsuScoreProcessor (a miss caps S at A), with ModHidden's silver ranks.
pub fn rank_of(accuracy: f64, misses: u32, hidden: bool) -> &'static str {
    let r = if accuracy >= 1.0 {
        "X"
    } else if accuracy >= 0.95 {
        if misses > 0 {
            "A"
        } else {
            "S"
        }
    } else if accuracy >= 0.9 {
        "A"
    } else if accuracy >= 0.8 {
        "B"
    } else if accuracy >= 0.7 {
        "C"
    } else {
        "D"
    };
    match (r, hidden) {
        ("X", true) => "XH",
        ("S", true) => "SH",
        _ => r,
    }
}

fn rank_colour(rank: &str) -> Color {
    match rank {
        "X" | "XH" => rgb8(255, 224, 120),
        "S" | "SH" => rgb8(255, 190, 40),
        "A" => rgb8(130, 220, 20),
        "B" => rgb8(60, 160, 255),
        "C" => rgb8(190, 100, 255),
        _ => rgb8(255, 70, 70),
    }
}

/// Everything the results screen shows.
pub struct ResultView<'a> {
    /// "Artist - Title [Difficulty]"
    pub title: &'a str,
    pub creator: &'a str,
    /// What was played: speed and mods.
    pub played: &'a str,
    pub summary: &'a Summary,
    pub rank: &'static str,
    /// Names of the mods in force, for their icons: `easy`, `hardrock`, `hidden`.
    pub mods: Vec<&'static str>,
    /// Section loop: attempts so far and the best accuracy.
    pub attempts: Option<(u32, Option<f64>)>,
    pub background: Option<Img>,
}

pub fn back_rect(v: &View) -> Rect {
    Rect { x: 0.0, y: v.y(997.0), w: 132.0 * v.s, h: 63.0 * v.s }
}

/// The pink back button of stable's bottom-left corner.
pub fn draw_back(scene: &mut Scene, ui: &UiAssets, b: Rect, v: &View, hover: bool) {
    let col = if hover { rgb8(255, 96, 178) } else { rgb8(238, 51, 153) };
    let rows = (b.h / 2.0).ceil().max(1.0) as usize;
    for i in 0..rows {
        let t = i as f32 / rows as f32;
        let right = b.x + b.w - 12.0 * v.s * t;
        scene.rect([b.x, b.y + b.h * t], [right - b.x, b.h / rows as f32 + 0.5], lerp(col, rgb8(200, 30, 120), t * 0.6));
    }
    scene.disc([b.x + 30.0 * v.s, b.y + b.h / 2.0], 15.0 * v.s, WHITE, WHITE, Blend::Alpha);
    scene.chevron([b.x + 29.0 * v.s, b.y + b.h / 2.0], std::f32::consts::PI, 13.0 * v.s, 3.0 * v.s, col, Blend::Alpha);
    ui.text(scene, b.x + 56.0 * v.s, b.y + b.h / 2.0, 28.0 * v.s, WHITE, Align::Left, W::Regular, "back");
}

fn draw_img(scene: &mut Scene, img: Img, center: [f32; 2], height: f32, color: Color) {
    let w = height * img.size[0] / img.size[1];
    scene.image(img.id, center, [w, height], 0.0, color, Blend::Alpha);
}

/// A number with a dark shadow, like the outlined digits of stable's results.
#[allow(clippy::too_many_arguments)]
fn shadowed(scene: &mut Scene, ui: &UiAssets, x: f32, cy: f32, size: f32, color: Color, align: Align, w: W, s: &str, off: f32) {
    ui.text(scene, x + off, cy + off, size, [0.0, 0.0, 0.0, 0.55], align, w, s);
    ui.text(scene, x, cy, size, color, align, w, s);
}

/// The results screen: the map's picture dimmed, the score box, the 300/100/50 grid, combo and accuracy, the rank letter,
/// and our practice numbers where stable has its replay button.
pub fn draw_results(scene: &mut Scene, ui: &UiAssets, v: &View, r: &ResultView, hover_back: bool) {
    scene.set_window_space(true);
    ui.stable_look(Some(v.s * 1080.0 / 768.0));
    let s = v.s;
    let sm = r.summary;
    // Background.
    scene.rect([0.0, 0.0], [v.w, v.h], rgb8(16, 22, 36));
    if let Some(img) = r.background {
        let (iw, ih) = (img.size[0], img.size[1]);
        let k = (v.w / iw).max(v.h / ih);
        scene.image(img.id, [v.w / 2.0, v.h / 2.0], [iw * k, ih * k], 0.0, [0.6, 0.6, 0.6, 1.0], Blend::Alpha);
    }
    // The top band with the map's names.
    scene.rect([0.0, 0.0], [v.w, v.y(135.0) - 1.0], [0.09, 0.05, 0.055, 0.82]);
    ui.text(scene, v.x(8.0), v.y(26.0), 42.0 * s, WHITE, Align::Left, W::Regular, r.title);
    ui.text(scene, v.x(8.0), v.y(63.0), 31.0 * s, WHITE, Align::Left, W::Light, &format!("Beatmap by {}", r.creator));
    ui.text(scene, v.x(8.0), v.y(96.0), 31.0 * s, WHITE, Align::Left, W::Light, r.played);
    match ui.tex.get("ranking-title") {
        Some(img) => draw_img(scene, *img, [v.x(1620.0), v.y(66.0)], 128.0 * s, WHITE),
        None => ui.text(scene, v.x(1870.0), v.y(70.0), 150.0 * s, WHITE, Align::Right, W::Light, "Ranking"),
    }
    // Score box.
    crisp(scene, [v.x(14.0), v.y(158.0)], [846.0 * s, 98.0 * s], rgb8(227, 204, 164));
    ui.text(scene, v.x(26.0), v.y(208.0), 84.0 * s, [1.0, 1.0, 1.0, 0.4], Align::Left, W::Light, "Score");
    shadowed(scene, ui, v.x(256.0), v.y(210.0), 130.0 * s, WHITE, Align::Left, W::Bold, &format!("{:08}", sm.total_score), 3.0 * s);
    // The blue panel with the counts.
    let (px, py, pw, ph) = (v.x(14.0), v.y(278.0), 846.0 * s, 562.0 * s);
    for i in 0..28 {
        let t = i as f32 / 28.0;
        crisp_row(scene, [px, py + ph * t], [pw, ph / 28.0 + 0.6], lerp(rgb8(62, 125, 211), rgb8(55, 110, 187), t), i == 0, i == 27);
    }
    ui.text(scene, v.x(24.0), v.y(325.0), 90.0 * s, [0.12, 0.25, 0.6, 0.45], Align::Left, W::Light, "Results");
    let judge = |scene: &mut Scene, name: &str, fallback: &str, col: Color, cx: f32, cy: f32| match ui.tex.get(name) {
        Some(img) => draw_img(scene, *img, [v.x(cx), v.y(cy)], 100.0 * s, WHITE),
        None => ui.text(scene, v.x(cx), v.y(cy), 46.0 * s, col, Align::Center, W::Semi, fallback),
    };
    let count = |scene: &mut Scene, n: u32, cx: f32, cy: f32| shadowed(scene, ui, v.x(cx), v.y(cy), 104.0 * s, WHITE, Align::Left, W::Regular, &format!("{n}x"), 2.5 * s);
    let rows = [360.0, 495.0, 630.0];
    judge(scene, "hit300", "300", rgb8(120, 215, 255), 90.0, rows[0]);
    count(scene, sm.great, 180.0, rows[0]);
    judge(scene, "hit100", "100", rgb8(170, 225, 70), 90.0, rows[1]);
    count(scene, sm.ok, 180.0, rows[1]);
    judge(scene, "hit50", "50", rgb8(255, 205, 60), 90.0, rows[2]);
    count(scene, sm.meh, 180.0, rows[2]);
    // Right column: where stable has geki, katu and miss, we have the slider parts and the misses.
    ui.text(scene, v.x(540.0), v.y(rows[0]), 30.0 * s, [0.85, 0.95, 1.0, 1.0], Align::Center, W::Semi, "ticks");
    count(scene, sm.tick_hit, 630.0, rows[0]);
    ui.text(scene, v.x(540.0), v.y(rows[1]), 30.0 * s, [0.85, 0.95, 1.0, 1.0], Align::Center, W::Semi, "ends");
    count(scene, sm.tail_hit, 630.0, rows[1]);
    judge(scene, "hit0", "X", rgb8(255, 70, 80), 540.0, rows[2]);
    count(scene, sm.miss, 630.0, rows[2]);
    // Combo and accuracy.
    ui.text(scene, v.x(18.0), v.y(715.0), 67.0 * s, [1.0, 1.0, 1.0, 0.38], Align::Left, W::Light, "Combo");
    shadowed(scene, ui, v.x(33.0), v.y(779.0), 112.0 * s, WHITE, Align::Left, W::Regular, &format!("{}x", sm.max_combo), 2.5 * s);
    ui.text(scene, v.x(418.0), v.y(715.0), 67.0 * s, [1.0, 1.0, 1.0, 0.38], Align::Left, W::Light, "Accuracy");
    shadowed(scene, ui, v.x(438.0), v.y(779.0), 112.0 * s, WHITE, Align::Left, W::Regular, &format!("{:.2}%", sm.accuracy * 100.0), 2.5 * s);
    // The performance graph's panel (under the "Perfect" picture). Its numbers show only while the pointer is over it.
    draw_graph_panel(scene, ui, graph_rect(v), s, sm);
    // "Full combo" where stable says Perfect.
    if sm.miss == 0 && sm.tick_miss == 0 && sm.tail_miss == 0 {
        match ui.tex.get("ranking-perfect") {
            Some(img) => scene.image(img.id, [v.x(570.0), v.y(965.0)], [520.0 * s, 520.0 * s * img.size[1] / img.size[0]], 0.0, WHITE, Blend::Alpha),
            None => shadowed(scene, ui, v.x(570.0), v.y(965.0), 150.0 * s, rgb8(255, 175, 30), Align::Center, W::Regular, "Perfect", 3.0 * s),
        }
    }
    // The rank letter.
    let key = format!("ranking-{}", r.rank);
    match ui.tex.get(key.as_str()) {
        Some(img) => draw_img(scene, *img, [v.x(1650.0), v.y(430.0)], 560.0 * s, WHITE),
        None => ui.text(scene, v.x(1650.0), v.y(430.0), 640.0 * s, rank_colour(r.rank), Align::Center, W::Bold, r.rank.trim_end_matches('H')),
    }
    for (i, m) in r.mods.iter().enumerate() {
        let name = format!("selection-mod-{}", m.replace("hr", "hardrock"));
        if let Some(img) = ui.tex.get(name.as_str()) {
            draw_img(scene, *img, [v.x(1840.0 - 100.0 * i as f32), v.y(590.0)], 90.0 * s, WHITE);
        }
    }
    let [px, py] = crate::hub::pointer();
    if graph_rect(v).contains(px, py) {
        tooltip(scene, ui, v, r, [px, py]);
    }
    draw_back(scene, ui, back_rect(v), v, hover_back);
    ui.stable_look(None);
    scene.set_window_space(false);
}

/// Stable's performance graph: bottom middle of the results screen (measured on `13-results.png`).
pub fn graph_rect(v: &View) -> Rect {
    Rect { x: v.x(368.0), y: v.y(861.0), w: 431.0 * v.s, h: 200.0 * v.s }
}

/// The error (ms) at which the curve is at the bottom of the graph.
// shortcut: stable's own vertical scale of the performance graph was not measured; 100 ms (twice the 50 window of OD 5
// is about 100) is a guess, upgrade it by comparing a played-by-hand stable screenshot.
const GRAPH_FULL_SCALE_MS: f64 = 100.0;

/// The curve of the graph: for each column of `cols`, the mean absolute hit error of the hits near it (a short moving
/// window), as 0 (no error, top) to 1 (`GRAPH_FULL_SCALE_MS` or worse, bottom). Columns before the first hit stay at
/// the top; columns with no hit near them keep the previous value.
pub fn graph_curve(sm: &Summary, cols: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; cols];
    let (t0, t1) = sm.span_ms;
    if cols == 0 || sm.hit_errors.is_empty() || t1 <= t0 {
        return out;
    }
    let mut sum = vec![0.0f64; cols];
    let mut n = vec![0u32; cols];
    for h in sm.hit_errors.iter() {
        let c = (((h.time_ms - t0) / (t1 - t0)) * cols as f64).floor().clamp(0.0, cols as f64 - 1.0) as usize;
        sum[c] += h.error_ms.abs();
        n[c] += 1;
    }
    const REACH: usize = 3;
    let mut last = 0.0f32;
    for (c, o) in out.iter_mut().enumerate() {
        let (lo, hi) = (c.saturating_sub(REACH), (c + REACH).min(cols - 1));
        let (s, k) = (lo..=hi).fold((0.0f64, 0u32), |a, i| (a.0 + sum[i], a.1 + n[i]));
        if k > 0 {
            last = ((s / f64::from(k)) / GRAPH_FULL_SCALE_MS).clamp(0.0, 1.0) as f32;
        }
        *o = last;
    }
    out
}

/// The graph's blue panel with its two captions and, when there were hits, the curve.
fn draw_graph_panel(scene: &mut Scene, ui: &UiAssets, g: Rect, s: f32, sm: &Summary) {
    crisp(scene, [g.x, g.y], [g.w, g.h], [0.0, 0.0, 0.0, 1.0]);
    let rows = 40;
    for i in 0..rows {
        let t = i as f32 / (rows - 1) as f32;
        let c = lerp(rgb8(22, 90, 174), rgb8(15, 47, 86), t);
        let (ih, iw) = (g.h - 3.0 * s, g.w - 3.0 * s);
        crisp_row(scene, [g.x + 1.5 * s, g.y + 1.5 * s + ih * i as f32 / rows as f32], [iw, ih / rows as f32 + 0.6], c, i == 0, i == rows - 1);
    }
    // The curve: a 4 px yellow-green line, 414 px wide from the panel's left edge, as measured on `13-results.png`
    // (a play with no error runs along the top).
    let (x0, y0, w, h, thick) = (g.x + 3.0 * s, g.y + 3.0 * s, 414.0 * s, g.h - 6.0 * s, 4.0 * s);
    let step = 3.0 * s;
    let cols = (w / step).floor().max(1.0) as usize;
    let curve = graph_curve(sm, cols);
    let y_of = |v: f32| y0 + (h - thick) * v;
    let line = rgb8(154, 205, 50);
    for (i, &v) in curve.iter().enumerate() {
        let next = curve.get(i + 1).copied().unwrap_or(v);
        let (a, b) = (y_of(v), y_of(next));
        let (top, bottom) = (a.min(b), a.max(b) + thick);
        let width = if i + 1 == curve.len() { w - step * i as f32 } else { step };
        crisp(scene, [x0 + step * i as f32, top], [width, bottom - top], line);
    }
    ui.text(scene, g.x + 4.0 * s, g.y + 16.0 * s, 26.0 * s, rgb8(190, 215, 240), Align::Left, W::Light, "performance");
    ui.text(scene, g.x + g.w - 50.0 * s, g.y + g.h - 14.0 * s, 24.0 * s, rgb8(190, 215, 240), Align::Left, W::Light, "time");
}

/// The tooltip's lines: stable's three ("Accuracy:", the early and late averages, the unstable rate), then ours.
pub fn tooltip_lines(sm: &Summary, attempts: Option<(u32, Option<f64>)>) -> Vec<String> {
    let mut lines: Vec<String> = vec!["Accuracy:".to_string()];
    lines.push(match (sm.early_ms, sm.late_ms, sm.hit_errors.is_empty()) {
        (_, _, true) => "Error: no hits".to_string(),
        (early, late, false) => format!("Error: {:.2}ms - {:+.2}ms avg", early.unwrap_or(0.0), late.unwrap_or(0.0)),
    });
    lines.push(format!("Unstable Rate: {}", sm.unstable_rate.map_or("-".into(), |u| format!("{u:.2}"))));
    if let Some(m) = sm.mean_error_ms {
        lines.push(format!("Average error {m:+.2}ms"));
    }
    if let Some((n, best)) = attempts {
        lines.push(format!("Section attempts: {n}{}", best.map_or(String::new(), |b| format!(", best {:.2}%", b * 100.0))));
    }
    if let Some(t) = sm.would_fail_ms {
        lines.push(format!("lazer would fail at {:.1} s", t / 1000.0));
    }
    lines
}

/// The tooltip stable shows over the graph: the timing numbers (here also the practice numbers).
fn tooltip(scene: &mut Scene, ui: &UiAssets, v: &View, r: &ResultView, at: [f32; 2]) {
    let lines = tooltip_lines(r.summary, r.attempts);
    let size = 24.0 * v.s;
    let w = lines.iter().map(|l| ui.width(size, W::Regular, l)).fold(0.0f32, f32::max) + 24.0 * v.s;
    let h = (lines.len() as f32 * 32.0 + 12.0) * v.s;
    let x = (at[0] + 14.0 * v.s).min(v.w - w - 2.0).max(0.0);
    let y = (at[1] + 18.0 * v.s).min(v.h - h - 2.0).max(0.0);
    crisp(scene, [x, y], [w, h], [0.0, 0.0, 0.0, 0.88]);
    for (i, l) in lines.iter().enumerate() {
        ui.text(scene, x + 12.0 * v.s, y + (22.0 + 32.0 * i as f32) * v.s, size, WHITE, Align::Left, W::Regular, l);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_follow_lazer() {
        assert_eq!(rank_of(1.0, 0, false), "X");
        assert_eq!(rank_of(1.0, 0, true), "XH");
        assert_eq!(rank_of(0.96, 0, false), "S");
        assert_eq!(rank_of(0.96, 1, false), "A");
        assert_eq!(rank_of(0.96, 0, true), "SH");
        assert_eq!(rank_of(0.85, 0, false), "B");
        assert_eq!(rank_of(0.5, 3, false), "D");
    }

    #[test]
    fn tooltip_reads_like_stable() {
        use crate::input::HitSample;
        let h = |e: f64| HitSample { time_ms: 0.0, error_ms: e };
        let errors = [h(-4.0), h(-2.0), h(3.0)];
        let (early_ms, late_ms) = crate::input::early_late(&errors);
        let sm = Summary {
            accuracy: 1.0,
            max_combo: 3,
            great: 3,
            ok: 0,
            meh: 0,
            miss: 0,
            tick_hit: 0,
            tick_miss: 0,
            tail_hit: 0,
            tail_miss: 0,
            mean_error_ms: Some(-1.0),
            unstable_rate: Some(41.6),
            total_score: 1,
            would_fail_ms: None,
            hit_errors: errors.as_slice().into(),
            early_ms,
            late_ms,
            span_ms: (0.0, 100.0),
        };
        let l = tooltip_lines(&sm, Some((2, Some(0.5))));
        assert_eq!(&l[..3], ["Accuracy:", "Error: -3.00ms - +3.00ms avg", "Unstable Rate: 41.60"]);
        assert_eq!(l[4], "Section attempts: 2, best 50.00%");
        let c = graph_curve(&sm, 10);
        assert_eq!(c.len(), 10);
        assert!(c.iter().all(|v| (0.0..=1.0).contains(v)) && c[0] > 0.0);
    }

    #[test]
    fn buttons_hit_where_drawn() {
        let v = View::new(1920.0, 1080.0);
        assert_eq!(hit_choice(&v, PauseKind::Pause, 900.0, 300.0), Some(0));
        assert_eq!(hit_choice(&v, PauseKind::Fail, 900.0, 560.0), Some(0));
        assert_eq!(hit_choice(&v, PauseKind::Fail, 900.0, 300.0), None);
    }
}
