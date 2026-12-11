//! The stable look's main menu: the osu! cookie, its beat pulse, and the Play, Options and Exit bars.
//!
//! Laid out in stable's 1920 x 1080 design (scaled and centred like [`crate::screens`]). The positions are measured
//! from the owner's stable capture `.assets/stable-ref/00-main-menu-buttons.png`: the cookie's outer ring is about
//! 800 px across centred at (690, 540) with the bars open (960, 540 with them shut, `00-main-menu.png`); the bars
//! are 118 px tall on a 146 px pitch from y 262 (Play, then Options, then Exit — stable's Edit and Multiplayer
//! bars are out of scope, so ours stack without their slots). The cookie and bars are drawn here (no stable art
//! is shipped); the background is
//! the skin's `menu-background` picture when the skin has one ([`draw_background`]'s caller supplies it).
//!
//! The intro is stable's shape: the cookie alone in the middle, pulsing, then it slides left and the bars come out
//! from behind it. Clicking the cookie toggles the bars.
//!
//! Timings measured from real stable frames (`docs/research/stable-menu-timings.md`, walkthrough at 30 fps):
//! the open slide is about 430 ms and the click-close about 1830 ms, both ease-out; the cookie's beat pulse rises
//! linearly by about 2.5 % over each beat and snaps back; a hovered bar turns pink without growing. The startup
//! hold still has no measurement (the recording starts long after launch, so no launch is captured):
//! `shortcut:` hold 1500 ms, upgrade when a launch capture exists.
// stable: matched to the owner's stable captures (stable has no source to port); counted in stable_lines, tools/check/bloat_budget.py

use crate::screens::{Rect, View};
use crate::ui_assets::{UiAssets, W};
use osu_lazer::main_menu::beat::{BeatSource, BeatSynced};
use osu_menu::Img;
use osu_render::{rgb8, Align, Blend, Color, Corners, PictureId, Scene, UiQuad, UiTexture};
use std::time::{Duration, Instant};

/// How long the cookie sits alone in the middle before the bars come out (ms).
/// shortcut: 1500 ms is a hand fit; no stable launch is captured in the recordings to measure it from.
pub const INTRO_HOLD_MS: f64 = 1500.0;
/// How long the slide from the shut menu to the open one takes (ms): measured about 430 ms in stable
/// (two click-opens in the walkthrough, cookie centre 480 -> 345 at half scale over frames at 30 fps).
pub const INTRO_SLIDE_MS: f64 = 430.0;
/// How long clicking the cookie to shut the bars takes (ms): measured about 1830 ms in stable (two
/// click-closes, ease-out; far slower than opening).
pub const CLOSE_SLIDE_MS: f64 = 1830.0;
/// Cookie centre x in the design with the bars shut, and with them open.
pub const COOKIE_CLOSED_X: f32 = 960.0;
pub const COOKIE_OPEN_X: f32 = 690.0;
/// The cookie's outer (white ring) radius in the design; the pink inside is [`PINK_RADIUS`].
pub const COOKIE_RADIUS: f32 = 400.0;
const PINK_RADIUS: f32 = 358.0;
/// Button bars in the design: left edge, height, and the top of each bar (a 146 px pitch from Play's measured
/// top at 262: Play, Options, Exit stacked, no slot left for Edit/Multiplayer).
const BUTTON_X: f32 = 990.0;
const BUTTON_H: f32 = 118.0;
const BUTTON_TOPS: [f32; 3] = [262.0, 408.0, 554.0];

const WHITE: Color = [1.0, 1.0, 1.0, 1.0];

/// One of the main menu's bars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MainButton {
    Play,
    Options,
    Exit,
}

impl MainButton {
    pub const ALL: [MainButton; 3] = [MainButton::Play, MainButton::Options, MainButton::Exit];

    pub fn label(self) -> &'static str {
        match self {
            MainButton::Play => "Play",
            MainButton::Options => "Options",
            MainButton::Exit => "Exit",
        }
    }

    fn slot(self) -> usize {
        match self {
            MainButton::Play => 0,
            MainButton::Options => 1,
            MainButton::Exit => 2,
        }
    }
}

/// Where the menu is in its opening (pure, so it can be tested at any time).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// 0 = the cookie alone in the middle, 1 = the bars fully out.
    pub open: f32,
    /// The cookie's centre in design pixels.
    pub cookie_center: [f32; 2],
}

/// Ease-out quadratic: fast start, settling tail. Both stable slides follow this shape in the frames
/// (the open reaches about 80 % of its travel by its halfway frame; the close decelerates the same way).
fn ease_out_quad(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t) * (1.0 - t)
}

/// The layout `ms` after the menu first showed.
pub fn layout_at(ms: f64) -> Layout {
    let open = ease_out_quad(((ms - INTRO_HOLD_MS) / INTRO_SLIDE_MS) as f32);
    Layout {
        open,
        cookie_center: [COOKIE_CLOSED_X + (COOKIE_OPEN_X - COOKIE_CLOSED_X) * open, 540.0],
    }
}

/// The cookie's beat pulse: measured in stable as a slow rise of about 2.5 % over the beat, snapping back
/// to rest at the beat (a 10-frame sawtooth at 30 fps in the recording, on the menu track's beat).
pub fn pulse_scale(since_beat_ms: f64, beat_ms: f64) -> f32 {
    if beat_ms <= 0.0 {
        return 1.0;
    }
    let t = (since_beat_ms.max(0.0) / beat_ms).clamp(0.0, 1.0) as f32;
    1.0 + 0.025 * t
}

fn x(v: &View, design: f32) -> f32 {
    v.ox + design * v.s
}

fn y(v: &View, design: f32) -> f32 {
    v.oy + design * v.s
}

/// The button's rectangle before any slide or hover growth, in window pixels.
pub fn button_rect(v: &View, b: MainButton) -> Rect {
    Rect {
        x: x(v, BUTTON_X),
        y: y(v, BUTTON_TOPS[b.slot()]),
        w: 555.0 * v.s,
        h: BUTTON_H * v.s,
    }
}

/// The button's rectangle at opening `open`: the bars slide out from behind the cookie by up to about
/// 300 design px (measured from the bars' right edge during the slide; the cookie moving left uncovers
/// most of the travel). A hovered bar keeps this rectangle: in stable it only turns pink (see
/// [`draw_button`]), it does not grow.
pub fn button_rect_at(v: &View, b: MainButton, open: f32, _hover: bool) -> Rect {
    let mut r = button_rect(v, b);
    r.x -= (1.0 - open) * 300.0 * v.s;
    r
}

/// The button under a point, once the bars are (nearly) fully out.
pub fn hit_button(v: &View, open: f32, px: f32, py: f32) -> Option<MainButton> {
    if open < 0.98 {
        return None;
    }
    MainButton::ALL.iter().copied().find(|b| button_rect_at(v, *b, open, false).contains(px, py))
}

/// Whether a point is on the cookie (its white ring), at the layout and pulse drawn.
pub fn hit_cookie(v: &View, layout: Layout, pulse: f32, px: f32, py: f32) -> bool {
    let c = [x(v, layout.cookie_center[0]), y(v, layout.cookie_center[1])];
    let r = COOKIE_RADIUS * v.s * pulse;
    (px - c[0]).powi(2) + (py - c[1]).powi(2) <= r * r
}

/// The state of one run's stable main menu: when it first showed (the intro runs from there, and only there —
/// coming back from song select later finds it long open), whether the welcome sound was asked for, and the beat.
pub struct StableMain {
    started: Instant,
    welcomed: bool,
    beat: BeatSynced,
    /// A click-driven slide in progress (or finished): when it began, the open fraction it started
    /// from, the one it ends at, and its full duration in ms. `None` until the cookie is first clicked,
    /// when the startup intro ([`layout_at`]) drives the menu.
    slide: Option<(Instant, f32, f32, f64)>,
}

impl StableMain {
    pub fn new(started: Instant) -> Self {
        StableMain { started, welcomed: false, beat: BeatSynced::new(60.0), slide: None }
    }

    pub fn elapsed_ms(&self, now: Instant) -> f64 {
        now.duration_since(self.started).as_secs_f64() * 1000.0
    }

    pub fn layout(&self, now: Instant) -> Layout {
        let open = match self.slide {
            None => layout_at(self.elapsed_ms(now)).open,
            Some((at, from, to, dur_ms)) => {
                let t = if dur_ms > 0.0 { (now.duration_since(at).as_secs_f64() * 1000.0 / dur_ms) as f32 } else { 1.0 };
                from + (to - from) * ease_out_quad(t)
            }
        };
        Layout { open, cookie_center: [COOKIE_CLOSED_X + (COOKIE_OPEN_X - COOKIE_CLOSED_X) * open, 540.0] }
    }

    /// Opens the bars at once (the cookie was clicked during the intro).
    pub fn open_now(&mut self, now: Instant) {
        self.slide = None;
        let open_after = INTRO_HOLD_MS + INTRO_SLIDE_MS + 50.0;
        if self.elapsed_ms(now) < open_after {
            self.started = now - Duration::from_millis(open_after as u64);
        }
    }

    /// Starts a click slide toward `to` (1 = bars out, 0 = shut) from wherever the menu is now, timed
    /// by the measured full-travel durations (open [`INTRO_SLIDE_MS`], close [`CLOSE_SLIDE_MS`]).
    fn slide_to(&mut self, now: Instant, to: f32) {
        let from = self.layout(now).open;
        let full = if to > from { INTRO_SLIDE_MS } else { CLOSE_SLIDE_MS };
        let dur = (full * (to - from).abs() as f64).max(1.0);
        self.slide = Some((now, from, to, dur));
    }

    /// The cookie was clicked: in stable it toggles the bars (open about 430 ms, shut about 1830 ms).
    pub fn toggle_cookie(&mut self, now: Instant) {
        let open = self.layout(now).open;
        self.slide_to(now, if open > 0.5 { 0.0 } else { 1.0 });
    }

    /// `true` the first time it is asked: the welcome sound plays once, when the menu first shows.
    pub fn take_welcome(&mut self) -> bool {
        let first = !self.welcomed;
        self.welcomed = true;
        first
    }

    /// One frame of the cookie's beat: feeds the menu music's beat and returns the pulse scale to draw with.
    pub fn pulse(&mut self, src: &BeatSource, own_ms: f64) -> f32 {
        self.beat.update(src, own_ms, 1.0);
        pulse_scale(self.beat.time_since_last_beat, self.beat.timing.beat_length)
    }
}

fn lerp(a: Color, b: Color, t: f32) -> Color {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, a[3] + (b[3] - a[3]) * t]
}

/// The bars' right edge in the capture bulges out in the middle (1490 at the Play bar's top, 1541 mid-menu, 1489
/// at the Exit bar's bottom); a shallow arc fits it.
fn button_right(design_y: f32) -> f32 {
    1524.0 - (design_y - 540.0).powi(2) * 0.00055
}

/// The background: the skin's `menu-background` picture covering the window, or a drawn gradient without one,
/// dimmed as the bars open (stable darkens the picture behind the open menu).
pub fn draw_background(scene: &mut Scene, v: &View, bg: Option<Img>, open: f32) {
    scene.set_window_space(true);
    match bg {
        Some(img) if img.size[0] > 0.0 && img.size[1] > 0.0 => {
            let k = (v.w / img.size[0]).max(v.h / img.size[1]);
            scene.image(img.id, [v.w / 2.0, v.h / 2.0], [img.size[0] * k, img.size[1] * k], 0.0, WHITE, Blend::Alpha);
        }
        _ => {
            // No menu-background in the skin: a deep purple-to-pink gradient stands in for stable's own picture.
            // shortcut: the built-in picture is not ours to ship; upgrade if the skin chain gains a default one.
            let rows = 24;
            for i in 0..rows {
                let t = i as f32 / (rows - 1) as f32;
                let top = rgb8(38, 24, 64);
                let mid = rgb8(92, 44, 96);
                let bot = rgb8(52, 28, 62);
                let c = if t < 0.5 { lerp(top, mid, t * 2.0) } else { lerp(mid, bot, (t - 0.5) * 2.0) };
                scene.rect([0.0, v.h * t], [v.w, v.h / rows as f32 + 1.0], c);
            }
        }
    }
    if open > 0.0 {
        // Measured about 0.35 alpha on the open menu (a static background patch keeps about 66 % of its
        // brightness with the bars out in the walkthrough frames).
        scene.rect([0.0, 0.0], [v.w, v.h], [0.0, 0.0, 0.0, 0.35 * open]);
    }
}

/// One bar: a purple trapezoid (rows, following [`button_right`]) with its label and small right-hand mark.
fn draw_button(scene: &mut Scene, ui: &UiAssets, v: &View, b: MainButton, open: f32, hot: bool) {
    let r = button_rect_at(v, b, open, hot);
    let top = BUTTON_TOPS[b.slot()];
    let rows = (r.h / 2.0).ceil().max(1.0) as usize;
    let step = r.h / rows as f32;
    // Hover measured in stable: the bar turns pink (about (240, 110, 160)) and shows its tooltip line,
    // without growing; unhovered it is the purple gradient below. (The tooltip text itself is not drawn:
    // same shortcut as before, see the research doc.)
    let stops = if hot {
        [rgb8(248, 118, 170), rgb8(238, 96, 158), rgb8(228, 78, 140)]
    } else {
        [rgb8(140, 110, 216), rgb8(112, 84, 196), rgb8(96, 70, 178)]
    };
    for i in 0..rows {
        let t = (i as f32 + 0.5) / rows as f32;
        let dy = top + t * BUTTON_H;
        let right = x(v, button_right(dy)) + (r.x - x(v, BUTTON_X));
        let c = if t < 0.5 { lerp(stops[0], stops[1], t * 2.0) } else { lerp(stops[1], stops[2], (t - 0.5) * 2.0) };
        let w = (right - r.x).max(0.0);
        scene.rect([r.x, r.y + i as f32 * step], [w, step + 0.5], c);
    }
    let cy = r.y + r.h / 2.0;
    let size = 80.0 * v.s;
    ui.text(scene, r.x + 125.0 * v.s, cy, size, WHITE, Align::Left, W::Light, b.label());
    // The small mark at the bar's right, as in the capture: Play's two key circles, Options' two squares, Exit's door.
    let mx = r.x + 430.0 * v.s;
    match b {
        MainButton::Play => {
            for (dx, glyph) in [(0.0, "1"), (52.0, "2")] {
                let c = [mx + dx * v.s, cy + 8.0 * v.s];
                scene.disc(c, 21.0 * v.s, WHITE, WHITE, Blend::Alpha);
                scene.disc(c, 16.0 * v.s, rgb8(112, 84, 196), rgb8(112, 84, 196), Blend::Alpha);
                ui.text(scene, c[0], c[1], 26.0 * v.s, WHITE, Align::Center, W::Regular, glyph);
            }
        }
        MainButton::Options => {
            for (dy, glyph) in [(-16.0, "+"), (16.0, "x")] {
                let p = [mx + 10.0 * v.s, cy + dy * v.s];
                scene.rect([p[0] - 13.0 * v.s, p[1] - 13.0 * v.s], [26.0 * v.s, 26.0 * v.s], WHITE);
                scene.rect([p[0] - 9.0 * v.s, p[1] - 9.0 * v.s], [18.0 * v.s, 18.0 * v.s], rgb8(112, 84, 196));
                ui.text(scene, p[0], p[1], 22.0 * v.s, WHITE, Align::Center, W::Regular, glyph);
            }
        }
        MainButton::Exit => {
            let p = [mx + 16.0 * v.s, cy];
            scene.rect([p[0] - 17.0 * v.s, p[1] - 26.0 * v.s], [34.0 * v.s, 52.0 * v.s], WHITE);
            scene.rect([p[0] - 13.0 * v.s, p[1] - 22.0 * v.s], [26.0 * v.s, 44.0 * v.s], rgb8(112, 84, 196));
            scene.disc([p[0] + 8.0 * v.s, p[1]], 3.0 * v.s, WHITE, WHITE, Blend::Alpha);
        }
    }
}

/// The skin's cursor pictures for these screens, uploaded as full-size pictures: the cursor itself and its
/// centre picture, each with the size to draw it at (the picture's display size, as stable draws its cursor at
/// the picture's pixel size whatever the window size).
pub struct CursorPics {
    pub cursor: (PictureId, [f32; 2]),
    pub middle: Option<(PictureId, [f32; 2])>,
}

fn cursor_quad(pic: (PictureId, [f32; 2]), at: [f32; 2]) -> UiQuad {
    let [w, h] = pic.1;
    let mut q = UiQuad::new(
        UiTexture::Picture(pic.0),
        Corners {
            tl: [at[0] - w / 2.0, at[1] - h / 2.0],
            tr: [at[0] + w / 2.0, at[1] - h / 2.0],
            bl: [at[0] - w / 2.0, at[1] + h / 2.0],
            br: [at[0] + w / 2.0, at[1] + h / 2.0],
        },
        Corners::splat(WHITE),
    );
    q.blend = Blend::Alpha;
    q
}

/// The cursor for these screens (the window's own cursor is hidden in the menu): the centre picture goes into
/// the scene here, the cursor itself is submitted to the shared painter ([`crate::menu_cursor`]), which draws
/// it last, over the overlays — as the stable song list's cursor ends up in the same place. The caller is in
/// window space. Nothing is submitted without the skin's cursor picture or while a screenshot hides it.
pub fn submit_cursor(scene: &mut Scene, pics: Option<&CursorPics>, at: [f32; 2]) {
    let pics = pics.filter(|_| crate::screenshot::cursor_visible());
    match pics {
        Some(p) => {
            if let Some(m) = p.middle {
                scene.ui_quad(&cursor_quad(m, at));
            }
            crate::menu_cursor::submit(Some(cursor_quad(p.cursor, at)));
        }
        None => crate::menu_cursor::submit(None),
    }
}

/// The whole menu over its background: the bars first (the cookie covers their left ends), then the cookie,
/// then the cursor (submitted, not drawn here, except its centre picture).
#[allow(clippy::too_many_arguments)]
pub fn draw(scene: &mut Scene, ui: &UiAssets, v: &View, bg: Option<Img>, layout: Layout, pulse: f32, pointer: [f32; 2], cursor: Option<&CursorPics>) {
    draw_background(scene, v, bg, layout.open);
    ui.stable_look(Some(v.s * 1080.0 / 768.0));
    if layout.open > 0.0 {
        for b in MainButton::ALL {
            let hot = hit_button(v, layout.open, pointer[0], pointer[1]) == Some(b);
            draw_button(scene, ui, v, b, layout.open, hot);
        }
    }
    let c = [x(v, layout.cookie_center[0]), y(v, layout.cookie_center[1])];
    let outer = COOKIE_RADIUS * v.s * pulse;
    scene.disc(c, outer, WHITE, WHITE, Blend::Alpha);
    scene.disc(c, PINK_RADIUS * v.s * pulse, rgb8(242, 112, 172), rgb8(230, 88, 156), Blend::Alpha);
    // "osu!" sized to sit inside the pink, as stable draws it.
    let mut size = 320.0 * v.s;
    let w = ui.width(size, W::Bold, "osu!");
    if w > 0.0 {
        size *= (580.0 * v.s / w).min(1.0);
    }
    ui.text(scene, c[0], c[1], size, WHITE, Align::Center, W::Bold, "osu!");
    ui.stable_look(None);
    submit_cursor(scene, cursor, pointer);
    scene.set_window_space(false);
}

/// How long the stable loading screen shows at the very least, even when the map loads faster (ms). Measured
/// in the walkthrough: a play start from song select wipes the panels away in about 230 ms straight into the
/// gameplay background — no loading screen at all when the map is ready at once. This minimum keeps our
/// (needed, while the play builds) loader screen to that wipe's length instead of holding it longer.
pub const LOADER_MIN_MS: f64 = 230.0;

/// The stable look's loading screen before a play: the map is being prepared behind it (the flow's `Load`), and
/// once it is ready the screen hands over (`Start`) — but never before [`LOADER_MIN_MS`]. (Stable's screen
/// fades, about 200 ms measured menu-to-song-select, belong to the screen flow, not to this screen.)
/// shortcut: drawn from memory of stable's loading screen (dimmed picture, a turning ring, the map's name);
/// the walkthrough's play start shows no loader (the map was ready, panels wiped in about 230 ms), so a slow
/// load's real stable screen is still unmeasured — upgrade when one is captured.
pub struct StableLoader {
    started: Instant,
    loaded: bool,
    asked: bool,
    /// "Artist - Title [Version]" of the map loading.
    pub title: String,
}

impl StableLoader {
    pub fn new(started: Instant, title: String) -> Self {
        StableLoader { started, loaded: false, asked: false, title }
    }

    pub fn elapsed_ms(&self, now: Instant) -> f64 {
        now.duration_since(self.started).as_secs_f64() * 1000.0
    }

    /// Whether the load has been asked for yet.
    pub fn asked(&self) -> bool {
        self.asked
    }

    /// `true` once: the first frame asks for the play to be loaded.
    pub fn take_prepare(&mut self) -> bool {
        let first = !self.asked;
        self.asked = true;
        first
    }

    /// The play is loaded: the loader may hand over once its minimum showing time is past.
    pub fn mark_loaded(&mut self) {
        self.loaded = true;
    }

    pub fn ready(&self, now: Instant) -> bool {
        self.loaded && self.elapsed_ms(now) >= LOADER_MIN_MS
    }
}

/// The loading screen: the menu background dimmed hard, a ring turning in the middle, the map's name top-left
/// and "Loading..." under the ring.
#[allow(clippy::too_many_arguments)]
pub fn draw_loader(scene: &mut Scene, ui: &UiAssets, v: &View, bg: Option<Img>, title: &str, elapsed_ms: f64, pointer: [f32; 2], cursor: Option<&CursorPics>) {
    draw_background(scene, v, bg, 1.0);
    scene.set_window_space(true);
    scene.rect([0.0, 0.0], [v.w, v.h], [0.0, 0.0, 0.0, 0.35]);
    ui.stable_look(Some(v.s * 1080.0 / 768.0));
    let c = [x(v, 960.0), y(v, 540.0)];
    let angle = (elapsed_ms / 1000.0 * std::f64::consts::TAU) as f32;
    scene.arc(c, 90.0 * v.s, 13.0 * v.s, angle, 2.2, [1.0, 1.0, 1.0, 0.9], 0.0, Blend::Alpha);
    scene.disc(c, 34.0 * v.s, rgb8(242, 112, 172), rgb8(230, 88, 156), Blend::Alpha);
    ui.text(scene, x(v, 960.0), y(v, 700.0), 44.0 * v.s, WHITE, Align::Center, W::Light, "Loading...");
    ui.text(scene, x(v, 28.0), y(v, 52.0), 38.0 * v.s, WHITE, Align::Left, W::Light, title);
    ui.stable_look(None);
    submit_cursor(scene, cursor, pointer);
    scene.set_window_space(false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_intro_is_closed_then_open() {
        let shut = layout_at(0.0);
        assert_eq!(shut.open, 0.0);
        assert_eq!(shut.cookie_center, [COOKIE_CLOSED_X, 540.0]);
        let mid = layout_at(INTRO_HOLD_MS + INTRO_SLIDE_MS / 2.0);
        assert!((mid.open - 0.75).abs() < 1e-6, "ease-out: three quarters open half-way through the slide, got {}", mid.open);
        assert!(mid.cookie_center[0] > COOKIE_OPEN_X && mid.cookie_center[0] < COOKIE_CLOSED_X);
        let open = layout_at(INTRO_HOLD_MS + INTRO_SLIDE_MS);
        assert_eq!(open.open, 1.0);
        assert_eq!(open.cookie_center, [COOKIE_OPEN_X, 540.0]);
        assert_eq!(layout_at(120_000.0).open, 1.0, "later visits stay open");
    }

    #[test]
    fn the_pulse_rises_over_the_beat_and_snaps_back() {
        // Measured in stable: a linear rise of about 2.5 % per beat, back at rest on the beat itself.
        assert!((pulse_scale(0.0, 500.0) - 1.0).abs() < 1e-6);
        assert!((pulse_scale(250.0, 500.0) - 1.0125).abs() < 1e-6);
        assert!((pulse_scale(500.0, 500.0) - 1.025).abs() < 1e-6);
        assert!((pulse_scale(2000.0, 500.0) - 1.025).abs() < 1e-6, "clamped at the top until the next beat");
        assert_eq!(pulse_scale(100.0, 0.0), 1.0, "no beat length, no pulse");
    }

    #[test]
    fn measured_open_and_close_slide_durations() {
        // Open: about 430 ms, three quarters travelled half-way (ease-out); shut again well after.
        assert_eq!(INTRO_SLIDE_MS, 430.0);
        assert_eq!(CLOSE_SLIDE_MS, 1830.0);
        let t0 = Instant::now();
        let mut m = StableMain::new(t0 - Duration::from_millis(60_000));
        assert_eq!(m.layout(t0).open, 1.0, "long-open menu starts open");
        m.toggle_cookie(t0);
        let mid_close = m.layout(t0 + Duration::from_millis((CLOSE_SLIDE_MS / 2.0) as u64));
        assert!((mid_close.open - 0.25).abs() < 0.02, "half-way through the measured close, a quarter remains, got {}", mid_close.open);
        assert_eq!(m.layout(t0 + Duration::from_millis(CLOSE_SLIDE_MS as u64)).open, 0.0, "shut at the measured close length");
        let t1 = t0 + Duration::from_millis(CLOSE_SLIDE_MS as u64);
        m.toggle_cookie(t1);
        assert_eq!(m.layout(t1 + Duration::from_millis(INTRO_SLIDE_MS as u64)).open, 1.0, "open again at the measured open length");
    }

    #[test]
    fn the_loader_minimum_is_the_measured_wipe_length() {
        assert_eq!(LOADER_MIN_MS, 230.0, "the measured song-select wipe length");
    }

    #[test]
    fn buttons_sit_where_the_capture_measured_them() {
        let v = View::new(1920.0, 1080.0);
        assert_eq!((button_rect(&v, MainButton::Play).y, button_rect(&v, MainButton::Play).h), (262.0, 118.0));
        assert_eq!(button_rect(&v, MainButton::Options).y, 408.0);
        assert_eq!(button_rect(&v, MainButton::Exit).y, 554.0);
        assert_eq!(hit_button(&v, 1.0, 1300.0, 321.0), Some(MainButton::Play));
        assert_eq!(hit_button(&v, 1.0, 1300.0, 467.0), Some(MainButton::Options));
        assert_eq!(hit_button(&v, 1.0, 1300.0, 613.0), Some(MainButton::Exit));
        assert_eq!(hit_button(&v, 1.0, 1300.0, 394.0), None, "the gap between the stacked bars takes no click");
        assert_eq!(hit_button(&v, 0.0, 1300.0, 321.0), None, "the bars take no clicks while shut");
        assert_eq!(hit_button(&v, 0.5, 1300.0, 321.0), None, "nor while sliding");
    }

    #[test]
    fn the_cookie_hit_follows_the_layout() {
        let v = View::new(1920.0, 1080.0);
        let shut = layout_at(0.0);
        assert!(hit_cookie(&v, shut, 1.0, 960.0, 540.0));
        assert!(hit_cookie(&v, shut, 1.0, 1200.0, 540.0), "the shut cookie reaches x 1200 (960 + 240)");
        assert!(!hit_cookie(&v, shut, 1.0, 960.0 + COOKIE_RADIUS + 2.0, 540.0));
        let open = layout_at(10_000.0);
        assert!(hit_cookie(&v, open, 1.0, 690.0, 540.0));
        assert!(!hit_cookie(&v, open, 1.0, 690.0 + COOKIE_RADIUS + 2.0, 540.0));
    }

    #[test]
    fn the_loader_asks_once_and_waits_for_its_minimum() {
        let t0 = Instant::now();
        let mut l = StableLoader::new(t0, "Title".into());
        assert!(l.take_prepare());
        assert!(!l.take_prepare(), "the load is asked for once");
        assert!(!l.ready(t0 + Duration::from_secs(5)), "not ready before the play is loaded");
        l.mark_loaded();
        assert!(!l.ready(t0), "nor before the minimum showing time");
        assert!(l.ready(t0 + Duration::from_millis(LOADER_MIN_MS as u64)));
    }

    #[test]
    fn welcome_is_taken_once_and_the_cookie_click_opens() {
        let t0 = Instant::now();
        let mut m = StableMain::new(t0);
        assert!(m.take_welcome());
        assert!(!m.take_welcome());
        assert_eq!(m.layout(t0).open, 0.0);
        m.open_now(t0);
        assert_eq!(m.layout(t0).open, 1.0);
    }
}
