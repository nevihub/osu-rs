//! The heads-up display in window pixels, laid out the way lazer's Argon skin lays out its main HUD
//! (`ArgonSkin.GetDrawableComponent`, `MainHUDComponents`): accuracy counter top right, combo counter bottom
//! left, song progress along the bottom, a hit error bar on each side. A small debug read-out sits in the
//! top left corner.
//!
//! Everything here is laid out in lazer UI units and scaled by `ui_scale` = min(w / 1024, h / 768) (the HUD sits
//! under OsuGame's DrawSizePreservingFillContainer), so it keeps its look at any window size.
//!
//! Not drawn: the key counter and the wedge behind the score counter.

use crate::hud_anim::format_score;
use crate::textbuf::{Sink, TextBuf};
use crate::input::{HitErrorMark, HudStats, SectionStats};
use crate::skin::{self, Assets, CounterFont, Judgement};
use osu_core::HitWindows;
use osu_render::{Align, Blend, Color, Scene};

/// What the HUD shows besides the judge's numbers.
pub struct HudInfo {
    pub time_ms: f64,
    pub rate: f64,
    pub paused: bool,
    pub fps: f32,
    pub frame_ms: f32,
    pub window: [f32; 2],
    /// `FailAnimationContainer`: ms since the fail animation started (`None`: not failing).
    pub fail_ms: Option<f64>,
    /// The offset in force (ms) and, for a moment after it was changed, how long ago that was.
    pub offset_ms: f64,
    pub offset_age_ms: Option<f64>,
    /// Watch mode: the game plays itself (the keys line says so).
    pub auto: bool,
    /// The debug read-out and the key hints (F1). Off by default.
    pub debug: bool,
    pub practice: PracticeView,
    /// The key overlay's counts (legacy skin).
    pub keys: crate::legacy::overlay::KeyOverlay,
    /// The mods' pictures under the score (legacy skin).
    pub mods: crate::legacy::overlay::ModList,
    /// The saved scores of the map when the scoreboard is on (Tab): `(score, combo)` each.
    pub board: Option<std::sync::Arc<[(u64, u32)]>>,
}

/// What the practice tools show: the section loop, notices, the pitch mode, the fail state.
#[derive(Clone, Debug, Default)]
pub struct PracticeView {
    pub loop_a: Option<f64>,
    pub loop_b: Option<f64>,
    pub attempts: u32,
    pub last: Option<SectionStats>,
    pub best: Option<SectionStats>,
    /// A short message and how long ago it was set (ms).
    pub notice: Option<(std::sync::Arc<str>, f64)>,
    pub pitch_kept: bool,
    /// The live unstable rate and mean error read-out.
    pub show_ur: bool,
    /// The map time the play failed at, when failing is on and it happened.
    pub failed: Option<f64>,
    /// True when `--fail` is on (the fail state can happen).
    pub fail_on: bool,
    pub mouse_buttons: bool,
}

/// How long a notice stays on screen.
pub const NOTICE_MS: f64 = 2200.0;

/// What the judge and the map give the HUD for one frame.
pub struct HudData<'a> {
    pub stats: HudStats,
    pub errors: &'a [HitErrorMark],
    pub windows: Option<HitWindows>,
    /// lazer: CalculatePlayableBounds (first object start, last object end).
    pub first_hit_ms: f64,
    pub last_hit_ms: f64,
}

const WHITE: Color = [1.0, 1.0, 1.0, 1.0];
/// lazer: OsuColour.Blue0, the label colour of the counters.
const BLUE0: Color = [153.0 / 255.0, 221.0 / 255.0, 1.0, 1.0];

/// lazer: ArgonCounterSpriteText: glyph textures are 240 px drawn at 0.125 (30 px), `Spacing` -2.
const GLYPH_SCALE: f32 = 0.125;
const GLYPH_SPACING: f32 = -2.0;
/// Height of the label line above a counter's digits (NumberContainer.Y with the label shown).
const LABEL_HEIGHT: f32 = 12.0;

/// Window pixels per lazer UI unit for the Argon HUD: the same rule as the legacy HUD.
/// lazer: the HUD sits under OsuGame's ScalingContainer (DrawSizePreservingFillContainer, 1024 x 768, `Minimum`).
pub fn ui_scale(w: f32, h: f32) -> f32 {
    crate::legacy::hud::hud_scale(w, h)
}

/// A scene seen in lazer UI units: every position and length given is multiplied by `u` (window pixels per unit).
struct U<'a> {
    scene: &'a mut Scene,
    u: f32,
}

impl U<'_> {
    fn v(&self, p: [f32; 2]) -> [f32; 2] {
        [p[0] * self.u, p[1] * self.u]
    }
    fn rect(&mut self, pos: [f32; 2], size: [f32; 2], color: Color) {
        self.scene.rect(self.v(pos), self.v(size), color);
    }
    #[allow(clippy::too_many_arguments)]
    fn pill(&mut self, c: [f32; 2], size: [f32; 2], corner: f32, fill: Color, border: f32, border_color: Color, blend: Blend) {
        self.scene.pill(self.v(c), self.v(size), 0.0, corner * self.u, fill, border * self.u, border_color, 0.0, 0.0, blend);
    }
    fn disc(&mut self, c: [f32; 2], r: f32, color: Color) {
        self.scene.disc(self.v(c), r * self.u, color, color, Blend::Alpha);
    }
    fn glow(&mut self, c: [f32; 2], r: f32, reach: f32, color: Color, blend: Blend) {
        self.scene.glow(self.v(c), r * self.u, reach * self.u, color, blend);
    }
    fn chevron(&mut self, c: [f32; 2], angle: f32, height: f32, thick: f32, color: Color) {
        self.scene.chevron(self.v(c), angle, height * self.u, thick * self.u, color, Blend::Alpha);
    }
    fn sprite(&mut self, id: osu_render::SpriteId, src: [f32; 4], center: [f32; 2], size: [f32; 2], color: Color) {
        self.scene.sprite(id, src, self.v(center), self.v(size), 0.0, color, Blend::Alpha);
    }
    fn text(&mut self, assets: &Assets, pos: [f32; 2], size: f32, color: Color, align: Align, s: &str) {
        skin::text(self.scene, assets, self.v(pos), size * self.u, 0.0, color, align, s);
    }
    fn plain_text(&mut self, pos: [f32; 2], size: f32, color: Color, align: Align, s: &str) {
        self.scene.text(self.v(pos), size * self.u, color, align, s);
    }
}

fn glyph_size(font: &CounterFont, c: char) -> Option<[f32; 2]> {
    font.glyph(c).map(|s| [s.size[0] * GLYPH_SCALE, s.size[1] * GLYPH_SCALE])
}

/// Width of `s` set in the counter font at scale 1.
fn counter_width(font: &CounterFont, s: &str) -> f32 {
    s.chars().filter_map(|c| glyph_size(font, c)).map(|g| g[0] + GLYPH_SPACING).sum()
}

/// Draws `s` in the counter font with its top-left corner at `pos`. With `wire` it draws the wireframe cell
/// at that opacity for every character instead of the character itself (a dot stays a dot).
fn counter_text(scene: &mut U, font: &CounterFont, pos: [f32; 2], scale: f32, s: &str, color: Color, wire: Option<f32>) {
    let mut x = pos[0];
    for c in s.chars() {
        let Some(g) = glyph_size(font, c) else { continue };
        let size = [g[0] * scale, g[1] * scale];
        let center = [x + size[0] / 2.0, pos[1] + size[1] / 2.0];
        if let Some(a) = wire {
            let w = if c == '.' { font.glyph('.') } else { font.glyph('#') };
            if let Some(w) = w {
                let col = [color[0], color[1], color[2], color[3] * a];
                scene.sprite(w.id, [0.0, 0.0, w.size[0], w.size[1]], center, size, col);
            }
        } else if let Some(sp) = font.glyph(c) {
            scene.sprite(sp.id, [0.0, 0.0, sp.size[0], sp.size[1]], center, size, color);
        }
        x += (g[0] + GLYPH_SPACING) * scale;
    }
}

/// lazer: ArgonAccuracyCounter. Whole part, then the fraction at half size, then the percent sign, each
/// behind its wireframe at 0.25 opacity. The whole part sits `LABEL_HEIGHT` lower under the label.
fn accuracy(scene: &mut U, assets: &Assets, window_w: f32, acc: f64) {
    use std::fmt::Write;
    let mut text = TextBuf::<16>::new();
    let _ = write!(text, "{:.2}", (acc * 100.0).clamp(0.0, 100.0));
    let (whole, frac) = text.as_str().split_once('.').unwrap_or((text.as_str(), "00"));
    let mut frac_text = TextBuf::<8>::new();
    let _ = write!(frac_text, ".{frac}");
    let frac = frac_text.as_str();
    let (right, top) = (window_w - 20.0, 20.0);
    let Some(font) = assets.counter.as_ref() else {
        let mut with_percent = TextBuf::<20>::new();
        let _ = write!(with_percent, "{}%", text.as_str());
        scene.plain_text([right, top + 4.0], 32.0, WHITE, Align::Right, with_percent.as_str());
        return;
    };
    let w_whole = counter_width(font, "###");
    let w_frac = counter_width(font, ".##") * 0.5;
    let w_pct = counter_width(font, "#");
    let left = right - (w_whole + w_frac + w_pct);
    scene.text(assets, [left + 2.5, top], 12.0, BLUE0, Align::Left, "ACCURACY");
    // The whole part is right-aligned in its box.
    let off = w_whole - counter_width(font, whole);
    counter_text(scene, font, [left, top + LABEL_HEIGHT], 1.0, "###", WHITE, Some(0.25));
    counter_text(scene, font, [left + off, top + LABEL_HEIGHT], 1.0, whole, WHITE, None);
    counter_text(scene, font, [left + w_whole, top], 0.5, ".##", WHITE, Some(0.25));
    counter_text(scene, font, [left + w_whole, top], 0.5, frac, WHITE, None);
    counter_text(scene, font, [left + w_whole + w_frac, top], 1.0, "#", WHITE, Some(0.25));
    counter_text(scene, font, [left + w_whole + w_frac, top], 1.0, "%", WHITE, None);
}

/// lazer: ArgonComboCounter at scale 1.3, bottom left at (36, height - 66). The count is followed by an
/// `x`; the wireframe has one cell per character. Not drawn: the pulse on a combo change.
fn combo(scene: &mut U, assets: &Assets, window_h: f32, combo: u32) {
    use std::fmt::Write;
    const SCALE: f32 = 1.3;
    let mut text = TextBuf::<16>::new();
    let _ = write!(text, "{combo}x");
    let (wire, text) = (crate::textbuf::wire(text.len()), text.as_str());
    let left = 36.0;
    let height = (LABEL_HEIGHT + 30.0) * SCALE;
    let top = window_h - 66.0 - height;
    scene.text(assets, [left + 2.5 * SCALE, top], 12.0 * SCALE, BLUE0, Align::Left, "COMBO");
    match assets.counter.as_ref() {
        Some(font) => {
            let digits_top = top + LABEL_HEIGHT * SCALE;
            counter_text(scene, font, [left, digits_top], SCALE, wire, WHITE, Some(0.25));
            counter_text(scene, font, [left, digits_top], SCALE, text, WHITE, None);
        }
        None => scene.plain_text([left, top + LABEL_HEIGHT * SCALE], 36.0, WHITE, Align::Left, text),
    }
}

/// lazer: ArgonScoreCounter in the main HUD: no label, right edge at x 250, y 50, the wireframe behind the digits
/// (at least six), the number rolling over 250 ms. Not drawn: the wedge pieces behind it.
fn score_counter(scene: &mut U, assets: &Assets, t: f64, score: u64) {
    let shown = assets.hud.score.shown(t, score as i64, 250.0);
    let mut text = TextBuf::<24>::new();
    format_score(shown, 6, &mut text);
    let (right, top) = (250.0, 50.0);
    let Some(font) = assets.counter.as_ref() else {
        scene.plain_text([right, top], 32.0, WHITE, Align::Right, text.as_str());
        return;
    };
    let wire = crate::textbuf::wire(text.len());
    let left = right - counter_width(font, text.as_str());
    counter_text(scene, font, [left, top], 1.0, wire, WHITE, Some(0.25));
    counter_text(scene, font, [left, top], 1.0, text.as_str(), WHITE, None);
}

/// lazer: ArgonHealthDisplay at (50, 20), 300 wide, bar height 30, path radius 10: a dark track, the white main bar
/// up to the health, and the glow part (red after a miss) from the health up to where the health was. The line
/// to the left of the bar is the `BoxElement` of the main HUD.
/// // shortcut: the bar is a straight pill and the glow a soft disc; lazer draws the path with its own shader
/// (`ArgonBarPath`), which is not in the source tree here (LEAD for its exact shape). Upgrade with the shader's code.
fn health_bar(scene: &mut U, assets: &Assets, t: f64, st: &HudStats) {
    let a = assets.hud.health.argon(t, st.health, st.last_miss_ms);
    let (x0, len, cy, r) = (60.0f32, 280.0f32, 30.0f32, 10.0f32);
    let track = [0.08, 0.09, 0.13, 0.55];
    scene.pill([x0 + len / 2.0, cy], [len + 2.0 * r - 2.0, 2.0 * r], r, track, 1.5, [1.0, 1.0, 1.0, 0.18], Blend::Alpha);
    scene.rect([0.0, cy - 1.5], [45.0, 3.0], WHITE);
    let end = |f: f64| x0 + len * f.clamp(0.0, 1.0) as f32;
    if a.glow > a.main + 0.002 {
        let (x1, x2) = (end(a.main), end(a.glow));
        // From white-blue to the red of lazer's miss colours.
        let k = a.miss;
        let col = [1.0, 1.0 - 0.64 * k, 1.0 - 0.64 * k, 0.55 + 0.35 * k];
        scene.pill([(x1 + x2) / 2.0, cy], [(x2 - x1).max(2.0 * r), 2.0 * r], r, col, 0.0, col, Blend::Additive);
    }
    if a.main_alpha > 0.0 {
        let x1 = end(a.main);
        let w = (x1 - x0).max(0.0) + 2.0 * r;
        scene.pill([x0 - r + w / 2.0, cy], [w, 2.0 * r], r, WHITE, 0.0, WHITE, Blend::Additive);
        scene.glow([x1, cy], r * 0.6, 14.0, [0.49, 0.84, 0.99, 0.5], Blend::Additive);
    }
}

fn clock_text(buf: &mut impl std::fmt::Write, ms: f64) {
    let s = (ms.abs() / 1000.0).floor() as i64;
    let _ = write!(buf, "{}{}:{:02}", if ms < 0.0 { "-" } else { "" }, s / 60, s % 60);
}

/// The rectangle (window pixels `[x, y, width, height]`) of `song_progress`'s bar: the stable
/// timeline marks sit on it (`Playfield::stable_timeline_frame`).
pub fn progress_bar_rect(window: [f32; 2]) -> [f32; 4] {
    let u = ui_scale(window[0], window[1]);
    let (w, h) = (window[0] / u, window[1] / u);
    let bar_w = w * 0.9;
    [(w - bar_w) / 2.0 * u, (h - 20.0) * u, bar_w * u, 10.0 * u]
}

/// lazer: ArgonSongProgress (+ ArgonSongProgressBar, SongProgressInfo): a 10 px rounded bar, 90 % of the
/// window wide, 10 px above the bottom: grey track at 0.3 opacity, white-grey fill, the elapsed time at its
/// left end and the time left at its right end, 10 px above it. Not drawn: the difficulty graph.
#[allow(clippy::too_many_arguments)]
fn song_progress(scene: &mut U, assets: &Assets, w: f32, h: f32, time_ms: f64, first: f64, last: f64, pv: &PracticeView) {
    let bar_w = w * 0.9;
    let x0 = (w - bar_w) / 2.0;
    let (bar_h, bar_bottom) = (10.0, h - 10.0);
    let bar_top = bar_bottom - bar_h;
    let progress = if last > first { ((time_ms.min(last) - first) / (last - first)).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let track = [0.2, 0.2, 0.2, 0.3];
    scene.pill([w / 2.0, bar_top + bar_h / 2.0], [bar_w, bar_h], 5.0, track, 0.0, track, Blend::Alpha);
    if progress > 0.0 {
        let fw = (bar_w * progress).max(bar_h);
        let fill = [0.9, 0.9, 0.9, 1.0];
        scene.pill([x0 + fw / 2.0, bar_top + bar_h / 2.0], [fw, bar_h], 5.0, fill, 0.0, fill, Blend::Alpha);
    }
    loop_markers_u(scene, assets, x0, bar_w, bar_top, bar_h, first, last, pv);
    let mut buf = TextBuf::<24>::new();
    // Info row: 22 px tall, its bottom 10 px above the bar.
    let text_top = bar_top - 10.0 - 22.0 + 2.0;
    clock_text(&mut buf, time_ms - first);
    scene.text(assets, [x0, text_top], 18.0, WHITE, Align::Left, buf.as_str());
    Sink::clear(&mut buf);
    clock_text(&mut buf, last - time_ms);
    scene.text(assets, [x0 + bar_w, text_top], 18.0, WHITE, Align::Right, buf.as_str());
}

const LOOP_A: Color = [0.35, 1.0, 0.5, 1.0];
const LOOP_B: Color = [1.0, 0.45, 0.4, 1.0];

/// Point A and point B of the practice section over a progress bar that runs from `first` to `last` (map ms) across
/// `bar_w` pixels from `x0`: the part between them shaded, a line and a letter at each point.
#[allow(clippy::too_many_arguments)]
pub fn loop_markers(scene: &mut Scene, assets: &Assets, x0: f32, bar_w: f32, bar_top: f32, bar_h: f32, first: f64, last: f64, pv: &PracticeView) {
    loop_markers_u(&mut U { scene, u: 1.0 }, assets, x0, bar_w, bar_top, bar_h, first, last, pv);
}

#[allow(clippy::too_many_arguments)]
fn loop_markers_u(scene: &mut U, assets: &Assets, x0: f32, bar_w: f32, bar_top: f32, bar_h: f32, first: f64, last: f64, pv: &PracticeView) {
    if last <= first || (pv.loop_a.is_none() && pv.loop_b.is_none()) {
        return;
    }
    let at = |t: f64| x0 + bar_w * ((t - first) / (last - first)).clamp(0.0, 1.0) as f32;
    if let (Some(a), Some(b)) = (pv.loop_a, pv.loop_b) {
        let (xa, xb) = (at(a), at(b));
        scene.rect([xa, bar_top], [(xb - xa).max(1.0), bar_h], [1.0, 0.9, 0.3, 0.35]);
    }
    for (t, col, name) in [(pv.loop_a, LOOP_A, "A"), (pv.loop_b, LOOP_B, "B")] {
        let Some(t) = t else { continue };
        let x = at(t);
        scene.rect([x - 1.5, bar_top - 5.0], [3.0, bar_h + 10.0], col);
        scene.text(assets, [x, bar_top - 24.0], 14.0, col, Align::Center, name);
    }
}

/// The attempt read-out, the live unstable rate, the rate and pitch line, the notice and the fail overlay: the same
/// in both looks, in window pixels.
/// Writes `v` with `f`, or `-` when there is none.
fn write_opt<W: std::fmt::Write>(w: &mut W, v: Option<f64>, f: impl FnOnce(&mut W, f64) -> std::fmt::Result) -> std::fmt::Result {
    match v {
        Some(v) => f(w, v),
        None => w.write_str("-"),
    }
}

/// `ur_line`: the unstable rate line may show (the legacy skin has none, as stable has none).
fn practice_overlay(scene: &mut Scene, assets: &Assets, h: &HudInfo, d: &HudData, ur_line: bool) {
    use std::fmt::Write;
    let (w, hh) = (h.window[0], h.window[1]);
    let pv = &h.practice;
    let mut buf = TextBuf::<160>::new();
    if let (Some(a), Some(b)) = (pv.loop_a, pv.loop_b) {
        // Top centre, under the rate line: the right edge holds the accuracy and pp counters in both looks.
        let mid = w / 2.0;
        let mut y = 54.0;
        let _ = write!(buf, "LOOP {:.1}s - {:.1}s   attempt {}", a / 1000.0, b / 1000.0, pv.attempts);
        skin::text(scene, assets, [mid, y], 16.0, 0.0, WHITE, Align::Center, buf.as_str());
        for (label, st) in [("last", &pv.last), ("best", &pv.best)] {
            y += 22.0;
            Sink::clear(&mut buf);
            match st {
                Some(s) => {
                    let _ = write!(buf, "{label}  {:.2}%   {} miss   UR ", s.accuracy * 100.0, s.misses);
                    let _ = write_opt(&mut buf, s.unstable_rate, |b, u| write!(b, "{u:.1}"));
                    if let Some(mean) = s.mean_error_ms {
                        let _ = write!(buf, "   {mean:+.1} ms");
                    }
                }
                None => {
                    let _ = write!(buf, "{label}  -");
                }
            }
            skin::text(scene, assets, [mid, y], 14.0, 0.0, BLUE0, Align::Center, buf.as_str());
        }
    } else if pv.loop_a.is_some() || pv.loop_b.is_some() {
        Sink::clear(&mut buf);
        let _ = write!(buf, "loop point {} set: press {} for the other", if pv.loop_a.is_some() { "A" } else { "B" }, if pv.loop_a.is_some() { "O" } else { "I" });
        skin::text(scene, assets, [w / 2.0, 54.0], 14.0, 0.0, BLUE0, Align::Center, buf.as_str());
    }
    if pv.show_ur && ur_line {
        Sink::clear(&mut buf);
        let _ = buf.write_str("UR ");
        let _ = write_opt(&mut buf, d.stats.unstable_rate, |b, u| write!(b, "{u:.1}"));
        let _ = buf.write_str("   mean ");
        let _ = write_opt(&mut buf, d.stats.mean_error_ms, |b, m| write!(b, "{m:+.1} ms"));
        skin::text(scene, assets, [w / 2.0, hh - 62.0], 15.0, 0.0, [1.0, 1.0, 1.0, 0.85], Align::Center, buf.as_str());
    }
    if (h.rate - 1.0).abs() > 1e-9 {
        Sink::clear(&mut buf);
        let _ = write!(buf, "{:.2}x   pitch {}", h.rate, if pv.pitch_kept { "kept" } else { "follows speed" });
        skin::text(scene, assets, [w / 2.0, 30.0], 14.0, 0.0, [0.8, 0.9, 1.0, 0.8], Align::Center, buf.as_str());
    }
    if let Some((text, age)) = pv.notice.as_ref().filter(|n| n.1 < NOTICE_MS) {
        let a = (1.0 - (age / NOTICE_MS).powi(4)) as f32;
        skin::text(scene, assets, [w / 2.0, hh - 130.0], 22.0, 0.0, [1.0, 1.0, 1.0, a], Align::Center, text);
    }
    if let Some(at) = pv.failed {
        scene.rect([0.0, 0.0], [w, hh], [0.0, 0.0, 0.0, 0.55]);
        skin::text(scene, assets, [w / 2.0, hh / 2.0 - 50.0], 64.0, 4.0, [1.0, 0.35, 0.35, 1.0], Align::Center, "FAILED");
        Sink::clear(&mut buf);
        let _ = write!(buf, "health ran out at {:.1}s   press R to restart", at / 1000.0);
        skin::text(scene, assets, [w / 2.0, hh / 2.0 + 30.0], 20.0, 0.0, WHITE, Align::Center, buf.as_str());
    }
}

/// lazer: BarHitErrorMeter as the Argon skin places it: one on each side of the screen, vertically
/// centred, 200 px tall. A 2 px colour axis (Meh, Ok and Great windows each way from the centre, early at the
/// top), a centre marker, one 14 x 4 line per hit that grows in over 100 ms and fades over 5 s, and a
/// chevron at the moving average of the errors. Not drawn: the early and late icons.
fn hit_error_meter(scene: &mut U, w: f32, h: f32, left: bool, d: &HudData, time_ms: f64) {
    let Some(win) = d.windows else { return };
    let max = win.meh.max(1.0);
    let cx = if left { 17.0 } else { w - 17.0 };
    let cy = h / 2.0;
    let layers = [(win.meh, Judgement::Meh), (win.ok, Judgement::Ok), (win.great, Judgement::Great)];
    for (i, (len, kind)) in layers.iter().enumerate() {
        let half = (*len / max) as f32 * 100.0;
        let c = kind.color();
        for up in [true, false] {
            let edge = |from: f32, to: f32| if up { [cx - 1.0, cy - to] } else { [cx - 1.0, cy + from] };
            if i == 0 {
                // The widest bar fades out over its last 20 %.
                let solid = half * 0.8;
                scene.rect(edge(0.0, solid), [2.0, solid], c);
                let steps = 8;
                let seg = (half - solid) / steps as f32;
                for s in 0..steps {
                    let a = 1.0 - (s as f32 + 0.5) / steps as f32;
                    let from = solid + seg * s as f32;
                    scene.rect(edge(from, from + seg), [2.0, seg], [c[0], c[1], c[2], a]);
                }
            } else {
                scene.rect(edge(0.0, half), [2.0, half], c);
            }
        }
    }
    // Centre marker: a circle of the Great colour with a darker one half its size in front.
    let g = Judgement::Great.color();
    scene.disc([cx, cy], 4.0, g);
    let dark = skin::darken(g, 0.3);
    scene.disc([cx, cy], 2.0, dark);

    // Judgement lines, oldest first so the newest ends up on top.
    let pos = |err: f64| ((err / max + 1.0) / 2.0).clamp(0.0, 1.0) as f32;
    let mut avg = 0.0f64;
    for m in d.errors {
        avg = avg * 0.9 + m.error_ms * 0.1;
        let e = time_ms - m.time_ms;
        if !(0.0..5100.0).contains(&e) {
            continue;
        }
        let (alpha, width) = if e < 100.0 {
            let k = crate::anim::out_quint(e / 100.0) as f32;
            (0.6 * k, k)
        } else {
            let k = ((e - 100.0) / 5000.0) as f32;
            (0.6 * (1.0 - k), 1.0 - k.powi(5))
        };
        let col = m.kind.color();
        let y = cy - 100.0 + pos(m.error_ms) * 200.0;
        let col = [col[0], col[1], col[2], alpha];
        if width > 0.0 {
            scene.pill([cx, y], [14.0 * width, 4.0], 2.0, col, 0.0, col, Blend::Additive);
        }
    }
    // Average chevron, 8 px, beside the axis, pointing at it.
    let ay = cy - 100.0 + pos(avg) * 200.0;
    let ax = if left { 6.0 } else { w - 6.0 };
    scene.chevron([ax, ay], if left { 0.0 } else { std::f32::consts::PI }, 8.0, 2.0, WHITE);
}

/// `lazer_drawn`: lazer's HUD was drawn this frame (see `lazer_hud`), so the skin pieces are left out; the read-outs of the practice
/// tools (stats, speed, loop, notices, offsets) are drawn either way.
pub fn draw(scene: &mut Scene, h: &HudInfo, d: &HudData, assets: &Assets, legacy: Option<&crate::legacy::Legacy>, lazer_drawn: bool) {
    use std::fmt::Write;
    scene.set_window_space(true);
    let (w, hh) = (h.window[0], h.window[1]);

    if lazer_drawn {
        // lazer's HUD is in the scene already
    } else if let Some(l) = legacy {
        l.draw_hud(scene, h, d);
    } else {
        // Laid out in lazer UI units: the screen is (w / u, h / u) units.
        let u = ui_scale(w, hh);
        let (uw, uh) = (w / u, hh / u);
        let mut s = U { scene, u };
        health_bar(&mut s, assets, h.time_ms, &d.stats);
        score_counter(&mut s, assets, h.time_ms, d.stats.display_score);
        accuracy(&mut s, assets, uw, d.stats.accuracy);
        combo(&mut s, assets, uh, d.stats.combo);
        song_progress(&mut s, assets, uw, uh, h.time_ms, d.first_hit_ms, d.last_hit_ms, &h.practice);
        hit_error_meter(&mut s, uw, uh, true, d, h.time_ms);
        hit_error_meter(&mut s, uw, uh, false, d, h.time_ms);
    }

    let mut buf = TextBuf::<96>::new();
    if h.debug {
        // Debug read-out and the key list, top left (F1).
        let dim = [0.8, 0.85, 1.0, 0.6];
        let _ = write!(buf, "{:.2}x   {:.0} fps   {:.2} ms{}", h.rate, h.fps, h.frame_ms, if h.paused { "   paused" } else { "" });
        scene.text([14.0, 8.0], 13.0, dim, Align::Left, buf.as_str());
        let hits = if h.auto { "watching: the game plays itself" } else if h.practice.mouse_buttons { "your hit keys / mouse buttons hit" } else { "your hit keys hit (mouse buttons off)" };
        let lines = [
            hits,
            "Esc pause menu   Space skip intro   hold ~ retry   F7 frame limit   F10 mouse buttons   F1 hide this list",
            "Left / Right  seek 5 s       [ ]  rate -/+ 0.05       T  pitch kept / follows speed",
            "Alt + Left / Right  previous / next beatmap bookmark",
            "F8 / F9  previous / next mistake in a replay (Shift also 50s/100s)   F6  practice that mistake",
            "I  loop point A here   O  point B here   P  clear the loop (the play jumps back from B)",
            "Up / Down  AR +/- 0.1        PageUp / PageDown  CS +/- 0.1   (restarts the judge)",
            "U  live unstable rate and mean error on / off",
            ",  .  offset -/+ 1 ms (this run)",
            "Alt +/-  beatmap offset (saved for this map)",
            "flags: --ar --cs --od --hp  --loop A,B  --fail  --mods HD  --no-mouse-buttons",
            "the play pauses when the window loses focus",
        ];
        for (i, l) in lines.iter().enumerate() {
            scene.text([14.0, 26.0 + 15.0 * i as f32], 11.0, [0.8, 0.85, 1.0, 0.55], Align::Left, l);
        }
    } else if h.paused && crate::settings::presentation() != crate::settings::Presentation::Stable {
        scene.text([w / 2.0, 8.0], 16.0, [1.0, 1.0, 1.0, 0.7], Align::Center, "paused");
    }
    practice_overlay(scene, assets, h, d, legacy.is_none());
    if let Some(age) = h.offset_age_ms.filter(|a| *a < OFFSET_TOAST_MS) {
        let a = (1.0 - (age / OFFSET_TOAST_MS).powi(4)) as f32;
        Sink::clear(&mut buf);
        let _ = write!(buf, "offset {:+.0} ms", h.offset_ms);
        scene.text([w / 2.0, hh - 90.0], 22.0, [1.0, 1.0, 1.0, a], Align::Center, buf.as_str());
    }
}

/// How long the offset read-out stays on screen after a change.
const OFFSET_TOAST_MS: f64 = 1800.0;

#[cfg(test)]
mod tests {
    use super::ui_scale;

    #[test]
    fn ui_scale_is_min_of_width_and_height_ratio() {
        assert_eq!(ui_scale(1024.0, 768.0), 1.0);
        assert_eq!(ui_scale(1280.0, 720.0), 720.0 / 768.0);
        assert_eq!(ui_scale(1920.0, 1080.0), 1080.0 / 768.0);
        assert_eq!(ui_scale(3840.0, 2160.0), 2160.0 / 768.0);
        // Narrower than 4:3: the width limits.
        assert_eq!(ui_scale(800.0, 1200.0), 800.0 / 1024.0);
    }
}
