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
//! Play does not start song select in stable: it swaps the bars for a second row (Solo, Multi, Back, tops measured
//! at 336/482/628 below), cross-fading in about 170 ms. Solo starts song select; Back (or Esc) returns to the first
//! row. Multi is multiplayer and out of scope here, so it is drawn greyed and does nothing. A hovered bar turns pink
//! and shows its tooltip line under its label (Play's wording is measured from the capture; the others are not seen
//! in any capture and are labelled `shortcut:` at [`MainButton::tooltip`] / [`SubButton::tooltip`]).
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
/// How long the row swap (Play -> Solo/Multi/Back, and Back/Esc -> Play/Options/Exit) takes (ms): measured
/// about 170 ms in stable (one Play click in the walkthrough, frames at 30 fps: first changed frame t=50.83,
/// new row full by about t=50.90-50.97 with the old row's label ghosting until about t=50.97; no measurable
/// slide, a cross-fade). It reuses the cookie slide's ease-out shape ([`ease_out_quad`]) but at this measured
/// length, not [`INTRO_SLIDE_MS`]'s 430 ms: the frames show the swap is far quicker than the cookie opening.
pub const ROW_SWAP_MS: f64 = 170.0;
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
/// The second row's bar tops in the design (Solo, Multi, Back): measured from the walkthrough's submenu at
/// full size (purple runs at x=1400 start at 335/481/626, i.e. 336/482/628 on the 146 px pitch from Play's
/// 262: half a pitch lower, so the three bars are centred on the menu (centre 541) where stable's four main
/// bars (262..818) centre too. Our three main bars keep their stacked tops (see the module doc).
const SUB_BUTTON_TOPS: [f32; 3] = [336.0, 482.0, 628.0];
/// A hovered bar's label shift and tooltip place (design px), measured from the walkthrough frame at t=29.0
/// (1920x1080): the unhovered Play label's ink starts at x=1115 with its cap top at y=288; hovered, the label's
/// ink starts at x=1156 with its cap top at y=276 (shifted +41 x, -12 y), and the tooltip ink ("Enjoy some
/// beat-clicking action!") spans x=1157..1459, y=348..375 inside the bar (top 262, centre 321): its left edge
/// aligns with the hovered label's, and its capitals' middle sits about 42 px below the bar's centre.
const HOVER_LABEL_DX: f32 = 41.0;
const HOVER_LABEL_DY: f32 = -12.0;
const TOOLTIP_DY: f32 = 42.0;
/// The tooltip text size in the design: its measured ink is 302 px wide and about 28 px tall (ascenders to
/// descenders) for Play's 32 characters, against the label's 80 px size; 26 px fits that ink height.
const TOOLTIP_SIZE: f32 = 26.0;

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

    /// The tooltip line a hovered bar shows under its label.
    pub fn tooltip(self) -> &'static str {
        match self {
            // PROVEN-from-frames: read off the hovered Play bar in the walkthrough (t=29.0, the pink bar).
            MainButton::Play => "Enjoy some beat-clicking action!",
            // shortcut: wording not seen in captures, check against stable. Only Play is ever hovered in the
            // walkthrough (a 1 fps scan of the whole recording finds no other hovered bar), so these lines are
            // written plainly rather than guessed as stable's.
            MainButton::Options => "Change the settings",
            // shortcut: wording not seen in captures, check against stable.
            MainButton::Exit => "Quit osu!",
        }
    }
}

/// One of the second row's bars, shown after Play (stable's Solo / Multi / Back).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubButton {
    Solo,
    Multi,
    Back,
}

impl SubButton {
    pub const ALL: [SubButton; 3] = [SubButton::Solo, SubButton::Multi, SubButton::Back];

    pub fn label(self) -> &'static str {
        match self {
            SubButton::Solo => "Solo",
            SubButton::Multi => "Multi",
            SubButton::Back => "Back",
        }
    }

    /// The tooltip line a hovered bar shows under its label. No bar of this row is hovered anywhere in the
    /// walkthrough (the submenu is up for about 1.4 s with the cursor resting on the cookie), so none of
    /// these wordings is seen.
    pub fn tooltip(self) -> &'static str {
        match self {
            // shortcut: wording not seen in captures, check against stable.
            SubButton::Solo => "Play a beatmap on your own",
            // shortcut: wording not seen in captures, check against stable.
            SubButton::Multi => "Playing with others is not available",
            // shortcut: wording not seen in captures, check against stable.
            SubButton::Back => "Back to the main menu",
        }
    }

    /// Whether the bar does anything: Multiplayer is online play, out of scope (`AGENTS.md`), so it is drawn
    /// greyed and inert (stable draws it purple for a guest; ours greys it instead of leaving it out).
    pub fn enabled(self) -> bool {
        !matches!(self, SubButton::Multi)
    }

    fn slot(self) -> usize {
        match self {
            SubButton::Solo => 0,
            SubButton::Multi => 1,
            SubButton::Back => 2,
        }
    }
}

/// Which row of bars the menu shows: the first row (Play, Options, Exit) or the second (Solo, Multi, Back).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuRow {
    Main,
    Play,
}

impl MenuRow {
    /// The row's position in [`Layout::row_blend`]: 0 = the main row fully shown, 1 = the Play row.
    fn blend(self) -> f32 {
        match self {
            MenuRow::Main => 0.0,
            MenuRow::Play => 1.0,
        }
    }

    /// The other row.
    pub fn other(self) -> MenuRow {
        match self {
            MenuRow::Main => MenuRow::Play,
            MenuRow::Play => MenuRow::Main,
        }
    }
}

/// A bar of either row, as hit by [`hit_bar`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarHit {
    Main(MainButton),
    Sub(SubButton),
}

/// Where the menu is in its opening (pure, so it can be tested at any time).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// 0 = the cookie alone in the middle, 1 = the bars fully out.
    pub open: f32,
    /// The cookie's centre in design pixels.
    pub cookie_center: [f32; 2],
    /// The row the bars are swapping to (or settled on): [`MenuRow::Main`] or [`MenuRow::Play`].
    pub row: MenuRow,
    /// Where the row swap has got to, in row space: 0 = [`MenuRow::Main`] fully shown, 1 = [`MenuRow::Play`]
    /// fully shown. Between them both rows are drawn cross-faded (main at `1 - row_blend`, Play at
    /// `row_blend`), as in the walkthrough frames.
    pub row_blend: f32,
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
        row: MenuRow::Main,
        row_blend: 0.0,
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

/// A second-row button's rectangle before any slide, in window pixels.
pub fn sub_button_rect(v: &View, b: SubButton) -> Rect {
    Rect {
        x: x(v, BUTTON_X),
        y: y(v, SUB_BUTTON_TOPS[b.slot()]),
        w: 555.0 * v.s,
        h: BUTTON_H * v.s,
    }
}

/// A second-row button's rectangle at opening `open`, slid out from behind the cookie like the first row's
/// (see [`button_rect_at`]).
pub fn sub_button_rect_at(v: &View, b: SubButton, open: f32, _hover: bool) -> Rect {
    let mut r = sub_button_rect(v, b);
    r.x -= (1.0 - open) * 300.0 * v.s;
    r
}

/// The second-row button under a point, once the bars are (nearly) fully out (row-agnostic geometry, like
/// [`hit_button`]; [`hit_bar`] is the row-aware test the menu acts on).
pub fn hit_sub_button(v: &View, open: f32, px: f32, py: f32) -> Option<SubButton> {
    if open < 0.98 {
        return None;
    }
    SubButton::ALL.iter().copied().find(|b| sub_button_rect_at(v, *b, open, false).contains(px, py))
}

/// Whether the row swap in `layout` has settled on its target row (the same 0.98 progress the bars'
/// own slide uses before they take clicks).
fn row_settled(layout: Layout) -> bool {
    (layout.row_blend - layout.row.blend()).abs() < 0.02
}

/// The bar under a point at `layout`: a bar of the settled row once the bars are (nearly) fully out, and
/// nothing while they are sliding or the rows are still cross-fading. The greyed Multi counts as a hit (it
/// takes the click and does nothing), so a click on it cannot fall through to the cookie.
pub fn hit_bar(v: &View, layout: Layout, px: f32, py: f32) -> Option<BarHit> {
    if layout.open < 0.98 || !row_settled(layout) {
        return None;
    }
    match layout.row {
        MenuRow::Main => hit_button(v, layout.open, px, py).map(BarHit::Main),
        MenuRow::Play => hit_sub_button(v, layout.open, px, py).map(BarHit::Sub),
    }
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
    /// The row the bars are on (or swapping to).
    row: MenuRow,
    /// A row swap in progress (or finished): when it began, the blend it started from, the one it ends
    /// at (0 or 1), and its duration in ms ([`ROW_SWAP_MS`] scaled by the distance still to travel, like
    /// [`StableMain::slide_to`]). `None` while settled on [`MenuRow::Main`] before the first swap.
    row_swap: Option<(Instant, f32, f32, f64)>,
}

impl StableMain {
    pub fn new(started: Instant) -> Self {
        StableMain { started, welcomed: false, beat: BeatSynced::new(60.0), slide: None, row: MenuRow::Main, row_swap: None }
    }

    pub fn elapsed_ms(&self, now: Instant) -> f64 {
        now.duration_since(self.started).as_secs_f64() * 1000.0
    }

    /// Where the row swap has got to at `now`, in row space (see [`Layout::row_blend`]).
    pub fn row_blend(&self, now: Instant) -> f32 {
        match self.row_swap {
            None => self.row.blend(),
            Some((at, from, to, dur_ms)) => {
                let t = if dur_ms > 0.0 { (now.duration_since(at).as_secs_f64() * 1000.0 / dur_ms) as f32 } else { 1.0 };
                from + (to - from) * ease_out_quad(t)
            }
        }
    }

    /// The row the bars are on (or swapping to).
    pub fn row(&self) -> MenuRow {
        self.row
    }

    pub fn layout(&self, now: Instant) -> Layout {
        let open = match self.slide {
            None => layout_at(self.elapsed_ms(now)).open,
            Some((at, from, to, dur_ms)) => {
                let t = if dur_ms > 0.0 { (now.duration_since(at).as_secs_f64() * 1000.0 / dur_ms) as f32 } else { 1.0 };
                from + (to - from) * ease_out_quad(t)
            }
        };
        Layout {
            open,
            cookie_center: [COOKIE_CLOSED_X + (COOKIE_OPEN_X - COOKIE_CLOSED_X) * open, 540.0],
            row: self.row,
            row_blend: self.row_blend(now),
        }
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
    /// Shutting the bars also returns to the first row, so reopening always shows Play first.
    /// shortcut: what row stable reopens on is not captured (no close from the submenu in the walkthrough);
    /// upgrade if a capture shows it.
    pub fn toggle_cookie(&mut self, now: Instant) {
        let open = self.layout(now).open;
        let to = if open > 0.5 { 0.0 } else { 1.0 };
        if to == 0.0 {
            self.row = MenuRow::Main;
            self.row_swap = None;
        }
        self.slide_to(now, to);
    }

    /// Starts a row swap toward `to` from wherever the blend is now, timed by the measured full-swap
    /// duration scaled by the distance still to travel (a mid-swap reversal takes proportionally less).
    /// `true` if a swap started (the menu was not already heading for `to`).
    fn swap_to_row(&mut self, now: Instant, to: MenuRow) -> bool {
        if self.row == to {
            return false;
        }
        let from = self.row_blend(now);
        let dur = (ROW_SWAP_MS * (to.blend() - from).abs() as f64).max(1.0);
        self.row_swap = Some((now, from, to.blend(), dur));
        self.row = to;
        true
    }

    /// Play was clicked (or Enter on the first row): swap to the Solo/Multi/Back row.
    pub fn open_play_row(&mut self, now: Instant) -> bool {
        self.swap_to_row(now, MenuRow::Play)
    }

    /// Back was clicked (or Esc on the second row): swap back to the Play/Options/Exit row.
    pub fn back_to_main_row(&mut self, now: Instant) -> bool {
        self.swap_to_row(now, MenuRow::Main)
    }

    /// Esc on the menu: on the second row it goes back to the first (as Back does); on the first row it
    /// does nothing (Exit quits, as before). `true` if the Esc was taken.
    pub fn press_escape(&mut self, now: Instant) -> bool {
        self.back_to_main_row(now)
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
                let t = i as f32 / rows as f32;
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

fn with_alpha(c: Color, a: f32) -> Color {
    [c[0], c[1], c[2], c[3] * a]
}

/// The small right-hand mark each bar carries, as in the capture.
#[derive(Clone, Copy)]
enum BarMark {
    PlayKeys,
    OptionsSquares,
    ExitDoor,
    SoloFlame,
    MultiFlames,
    BackArrow,
}

/// One bar, of either row: a purple trapezoid (rows, following [`button_right`]) with its label and small
/// right-hand mark, drawn at `alpha` (the row cross-fade). A hovered enabled bar turns pink and shows its
/// tooltip line under its label, without growing (measured in stable, see [`HOVER_LABEL_DX`]); a disabled
/// bar (Multi) is greyed and only ever shows its tooltip.
#[allow(clippy::too_many_arguments)]
fn draw_bar(scene: &mut Scene, ui: &UiAssets, v: &View, rect: Rect, top: f32, label: &str, tooltip: &str, mark: BarMark, hot: bool, show_tooltip: bool, disabled: bool, alpha: f32) {
    let r = rect;
    let rows = (r.h / 2.0).ceil().max(1.0) as usize;
    let step = r.h / rows as f32;
    let stops = if disabled {
        [rgb8(128, 124, 138), rgb8(108, 104, 120), rgb8(94, 90, 106)]
    } else if hot {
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
        scene.rect([r.x, r.y + i as f32 * step], [w, step + 0.5], with_alpha(c, alpha));
    }
    let cy = r.y + r.h / 2.0;
    let size = 76.0 * v.s;
    // The hovered label shifts right and up to make room for its tooltip (measured, see HOVER_LABEL_DX).
    // The measured shift is for Play. Options already occupies the width up to the checkboxes.
    let shift = if show_tooltip && !matches!(mark, BarMark::OptionsSquares) { HOVER_LABEL_DX } else { 0. };
    let label_x = r.x + (125. + shift) * v.s;
    let label_y = cy + if show_tooltip { HOVER_LABEL_DY * v.s } else { 0.0 };
    let label_alpha = alpha * if disabled { 0.6 } else { 1.0 };
    static ITALIC: std::sync::OnceLock<Option<osu_render::FontId>> = std::sync::OnceLock::new();
    let italic = ITALIC.get_or_init(|| {
        let bytes = std::fs::read(crate::ui_assets::font_dir()?.join("Exo2-MediumItalic.ttf")).ok()?;
        osu_render::register_font(&bytes, false)
    });
    if let Some(font) = italic {
        let px = size.round().max(1.);
        scene.stable_text(*font, px as u16, size / px, [label_x, label_y + size * 0.34], with_alpha(WHITE, label_alpha), Align::Left, label);
    } else {
        ui.text(scene, label_x, label_y, size, with_alpha(WHITE, label_alpha), Align::Left, W::Regular, label);
    }
    if show_tooltip {
        ui.text(scene, label_x, cy + TOOLTIP_DY * v.s, TOOLTIP_SIZE * v.s, with_alpha(WHITE, alpha), Align::Left, W::Light, tooltip);
    }
    // The small mark at the bar's right, as in the capture.
    let mx = r.x + 430.0 * v.s;
    let inner = with_alpha(if disabled { rgb8(108, 104, 120) } else { rgb8(112, 84, 196) }, alpha);
    let white = with_alpha(WHITE, alpha);
    match mark {
        BarMark::PlayKeys => {
            for (dx, glyph) in [(0.0, "1"), (52.0, "2")] {
                let c = [mx + dx * v.s, cy + (14. - dx * 0.5) * v.s];
                scene.disc(c, 23.0 * v.s, white, white, Blend::Alpha);
                scene.disc(c, 16.0 * v.s, inner, inner, Blend::Alpha);
                ui.text(scene, c[0], c[1], 26.0 * v.s, white, Align::Center, W::Regular, glyph);
            }
        }
        BarMark::OptionsSquares => {
            for (dy, glyph) in [(-16.0, "+"), (16.0, "x")] {
                let p = [mx + (15.0 + dy * 0.8) * v.s, cy + dy * v.s];
                scene.rect([p[0] - 13.0 * v.s, p[1] - 13.0 * v.s], [26.0 * v.s, 26.0 * v.s], white);
                scene.rect([p[0] - 9.0 * v.s, p[1] - 9.0 * v.s], [18.0 * v.s, 18.0 * v.s], inner);
                ui.text(scene, p[0], p[1], 22.0 * v.s, white, Align::Center, W::Regular, glyph);
            }
        }
        BarMark::ExitDoor => {
            let p = [mx + 16.0 * v.s, cy];
            scene.rect([p[0] - 17.0 * v.s, p[1] - 26.0 * v.s], [34.0 * v.s, 52.0 * v.s], white);
            scene.rect([p[0] - 13.0 * v.s, p[1] - 22.0 * v.s], [26.0 * v.s, 44.0 * v.s], inner);
            scene.disc([p[0] + 8.0 * v.s, p[1]], 3.0 * v.s, white, white, Blend::Alpha);
        }
        // Solo's and Multi's marks in the capture are flame-ringed circles; drawn here as ringed discs
        // (stable's flame picture is not ours to ship).
        BarMark::SoloFlame | BarMark::MultiFlames => {
            let discs: &[(f32, f32)] = if matches!(mark, BarMark::SoloFlame) { &[(26.0, 24.0)] } else { &[(4.0, 19.0), (44.0, 23.0)] };
            for &(dx, rad) in discs {
                let c = [mx + dx * v.s, cy];
                scene.disc(c, rad * v.s, white, white, Blend::Alpha);
                scene.disc(c, rad * 0.72 * v.s, inner, inner, Blend::Alpha);
                scene.disc(c, rad * 0.3 * v.s, white, white, Blend::Alpha);
            }
        }
        BarMark::BackArrow => {
            ui.text(scene, mx + 24.0 * v.s, cy, 56.0 * v.s, white, Align::Center, W::Light, "<");
        }
    }
}

fn draw_main_button(scene: &mut Scene, ui: &UiAssets, v: &View, b: MainButton, open: f32, hot: bool, alpha: f32) {
    let mark = match b {
        MainButton::Play => BarMark::PlayKeys,
        MainButton::Options => BarMark::OptionsSquares,
        MainButton::Exit => BarMark::ExitDoor,
    };
    draw_bar(scene, ui, v, button_rect_at(v, b, open, hot), BUTTON_TOPS[b.slot()], b.label(), b.tooltip(), mark, hot, hot, false, alpha);
}

#[allow(clippy::too_many_arguments)]
fn draw_sub_button(scene: &mut Scene, ui: &UiAssets, v: &View, b: SubButton, open: f32, hot: bool, show_tooltip: bool, alpha: f32) {
    let mark = match b {
        SubButton::Solo => BarMark::SoloFlame,
        SubButton::Multi => BarMark::MultiFlames,
        SubButton::Back => BarMark::BackArrow,
    };
    draw_bar(scene, ui, v, sub_button_rect_at(v, b, open, hot), SUB_BUTTON_TOPS[b.slot()], b.label(), b.tooltip(), mark, hot, show_tooltip, !b.enabled(), alpha);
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

/// Use the active skin's cursor and centre as one layer above all menu overlays.
pub fn submit_cursor(pics: Option<&CursorPics>, at: [f32; 2]) {
    if let Some(p) = pics.filter(|_| crate::screenshot::cursor_visible()) {
        crate::menu_cursor::submit_layers(Some(cursor_quad(p.cursor, at)), p.middle.map(|m| cursor_quad(m, at)));
    } else {
        crate::menu_cursor::submit(None);
    }
}

/// A fixed pattern in cookie space so the facets move with the beat. Keep all
/// three corners inside the pink disc without adding a separate mask pass.
fn facets(scene: &mut Scene, [x, y]: [f32; 2], radius: f32) {
    for i in 0..74 {
        let ring = ((i as f32 + 1.) / 75.).sqrt();
        let r = (0.055 + (i * 23 % 19) as f32 * 0.009).min(1. - ring);
        let (sin, cos) = (i as f32 * 2.39996).sin_cos();
        let cx = x + cos * ring * radius;
        let cy = y + sin * ring * radius;
        let h = radius * r * if i % 3 == 0 { -1. } else { 1. };
        let w = 0.866 * h.abs();
        let tip = [cx, cy - h];
        let base = cy + h * 0.5;
        let shade = if i % 4 == 0 { [0.57, 0.02, 0.28, 0.085] } else { [1., 1., 1., 0.045 + (i % 5) as f32 * 0.019] };
        let vertices = Corners { tl: tip, tr: tip, bl: [cx - w, base], br: [cx + w, base] };
        scene.ui_quad(&UiQuad::new(UiTexture::White, vertices, Corners::splat(shade)));
    }
}

/// The whole menu over its background: the bars first (the cookie covers their left ends), then the cookie,
/// then the cursor (submitted to the shared painter).
#[allow(clippy::too_many_arguments)]
pub fn draw(scene: &mut Scene, ui: &UiAssets, v: &View, bg: Option<Img>, layout: Layout, pulse: f32, pointer: [f32; 2], cursor: Option<&CursorPics>) {
    draw_background(scene, v, bg, layout.open);
    ui.stable_look(Some(v.s * 1080.0 / 768.0));
    if layout.open > 0.0 {
        // Both rows while they cross-fade (the incoming row on top), the settled row alone.
        let hit = hit_bar(v, layout, pointer[0], pointer[1]);
        let main_alpha = 1.0 - layout.row_blend;
        let sub_alpha = layout.row_blend;
        let draw_main = |scene: &mut Scene| {
            if main_alpha > 0.001 {
                for b in MainButton::ALL {
                    let hot = hit == Some(BarHit::Main(b));
                    draw_main_button(scene, ui, v, b, layout.open, hot, main_alpha);
                }
            }
        };
        let draw_sub = |scene: &mut Scene| {
            if sub_alpha > 0.001 {
                for b in SubButton::ALL {
                    let over = hit == Some(BarHit::Sub(b));
                    draw_sub_button(scene, ui, v, b, layout.open, over && b.enabled(), over, sub_alpha);
                }
            }
        };
        if layout.row == MenuRow::Play {
            draw_main(scene);
            draw_sub(scene);
        } else {
            draw_sub(scene);
            draw_main(scene);
        }
    }
    let c = [x(v, layout.cookie_center[0]), y(v, layout.cookie_center[1])];
    let outer = COOKIE_RADIUS * v.s * pulse;
    // The soft shadow reaches over the inner ends of the buttons.
    for n in 1..=6 {
        let shade = [0.035, 0.01, 0.06, 0.055];
        scene.disc(c, outer * (1. + n as f32 * 0.015), shade, shade, Blend::Alpha);
    }
    scene.disc(c, outer, WHITE, WHITE, Blend::Alpha);
    let rim = rgb8(255, 236, 246);
    scene.disc(c, outer * 0.93, rim, rim, Blend::Alpha);
    let radius = PINK_RADIUS * v.s * pulse;
    scene.disc(c, radius, rgb8(243, 112, 173), rgb8(230, 92, 156), Blend::Alpha);
    facets(scene, c, radius);
    let size = 302.0 * v.s * pulse;
    let size = size * (550. * v.s * pulse / ui.width(size, W::Bold, "osu!").max(1.)).min(1.);
    ui.text(scene, c[0], c[1] + 5. * v.s, size, [0.4, 0., 0.2, 0.22], Align::Center, W::Bold, "osu!");
    ui.text(scene, c[0], c[1], size, WHITE, Align::Center, W::Bold, "osu!");
    ui.stable_look(None);
    submit_cursor(cursor, pointer);
    scene.set_window_space(false);
}

/// How long the stable loading screen shows at the very least, even when the map loads faster (ms). Measured
/// in the walkthrough: a play start from song select wipes the panels away in about 230 ms straight into the
/// gameplay background — no loading screen at all when the map is ready at once. This minimum keeps our
/// (needed, while the play builds) loader screen to that wipe's length instead of holding it longer.
pub const LOADER_MIN_MS: f64 = 230.0;

/// The stable look's loading screen before a play: the map is being prepared behind it (the flow's `Load`), and
/// once it is ready the screen hands over (`Start`) — after [`LOADER_MIN_MS`] unless Fast mode skips the wipe. (Stable's screen
/// fades, about 200 ms measured menu-to-song-select, belong to the screen flow, not to this screen.)
/// shortcut: drawn from memory of stable's loading screen (dimmed picture, a turning ring, the map's name);
/// the walkthrough's play start shows no loader (the map was ready, panels wiped in about 230 ms), so a slow
/// load's real stable screen is still unmeasured — upgrade when one is captured.
pub struct StableLoader {
    started: Instant,
    loaded: bool,
    asked: bool,
    fast: bool,
    /// "Artist - Title [Version]" of the map loading.
    pub title: String,
}

impl StableLoader {
    pub fn new(started: Instant, title: String, fast: bool) -> Self {
        StableLoader { started, loaded: false, asked: false, fast, title }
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

    pub fn ready(&self, now: Instant, active: bool) -> bool {
        self.loaded && if self.fast { active } else { self.elapsed_ms(now) >= LOADER_MIN_MS }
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
    submit_cursor(cursor, pointer);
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
        let mut l = StableLoader::new(t0, "Title".into(), false);
        assert!(l.take_prepare());
        assert!(!l.take_prepare(), "the load is asked for once");
        assert!(!l.ready(t0 + Duration::from_secs(5), true), "not ready before the play is loaded");
        l.mark_loaded();
        assert!(!l.ready(t0, true), "nor before the minimum showing time");
        assert!(l.ready(t0 + Duration::from_millis(LOADER_MIN_MS as u64), true));
        l.fast = true;
        assert!(l.ready(t0, true) && !l.ready(t0, false));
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

    #[test]
    fn play_swaps_to_the_solo_row_and_esc_swaps_back() {
        // Measured in stable: the swap cross-fades in about 170 ms (frames at 30 fps, t=50.83..50.97 in the
        // walkthrough), ease-out like the cookie slide but far quicker than its 430 ms.
        assert_eq!(ROW_SWAP_MS, 170.0);
        let t0 = Instant::now();
        let mut m = StableMain::new(t0 - Duration::from_millis(60_000));
        assert_eq!(m.layout(t0).row, MenuRow::Main);
        assert_eq!(m.layout(t0).row_blend, 0.0);
        assert!(!m.press_escape(t0), "Esc on the first row does nothing (Exit quits there)");
        assert!(m.open_play_row(t0), "Play starts the swap to the Solo row");
        assert!(!m.open_play_row(t0), "and not again while heading there");
        let mid = m.layout(t0 + Duration::from_millis((ROW_SWAP_MS / 2.0) as u64));
        assert_eq!(mid.row, MenuRow::Play);
        assert!((mid.row_blend - 0.75).abs() < 1e-6, "ease-out: three quarters swapped half-way, got {}", mid.row_blend);
        let done = t0 + Duration::from_millis(ROW_SWAP_MS as u64);
        assert_eq!(m.layout(done).row_blend, 1.0, "the Solo row is fully in at the measured swap length");
        assert!(m.press_escape(done), "Esc on the Solo row goes back, like Back");
        let back = done + Duration::from_millis(ROW_SWAP_MS as u64);
        assert_eq!(m.layout(back).row, MenuRow::Main);
        assert_eq!(m.layout(back).row_blend, 0.0, "the first row is fully back at the measured swap length");
        assert!(!m.press_escape(back), "Esc there does nothing again");
    }

    #[test]
    fn reversing_mid_swap_settles_back_on_the_first_row() {
        let t0 = Instant::now();
        let mut m = StableMain::new(t0 - Duration::from_millis(60_000));
        assert!(m.open_play_row(t0));
        let half = t0 + Duration::from_millis((ROW_SWAP_MS / 2.0) as u64);
        assert!(m.press_escape(half), "Esc mid-swap reverses it");
        // The way back is the distance still to travel (blend 0.75) at the same rate: settled 0.75 swaps later
        // (plus a few ms: the duration truncates to whole ms, leaving the blend a hair above 0 at the mark).
        let settled = half + Duration::from_millis((ROW_SWAP_MS * 0.75) as u64 + 5);
        assert_eq!(m.layout(settled).row, MenuRow::Main);
        assert_eq!(m.layout(settled).row_blend, 0.0);
    }

    #[test]
    fn the_solo_row_sits_where_the_capture_measured_it() {
        let v = View::new(1920.0, 1080.0);
        assert_eq!((sub_button_rect(&v, SubButton::Solo).y, sub_button_rect(&v, SubButton::Solo).h), (336.0, 118.0));
        assert_eq!(sub_button_rect(&v, SubButton::Multi).y, 482.0);
        assert_eq!(sub_button_rect(&v, SubButton::Back).y, 628.0);
        assert_eq!(hit_sub_button(&v, 1.0, 1300.0, 395.0), Some(SubButton::Solo));
        assert_eq!(hit_sub_button(&v, 1.0, 1300.0, 541.0), Some(SubButton::Multi));
        assert_eq!(hit_sub_button(&v, 1.0, 1300.0, 687.0), Some(SubButton::Back));
        assert_eq!(hit_sub_button(&v, 1.0, 1300.0, 467.0), None, "the gap between the Solo row's bars takes no click");
        assert_eq!(hit_sub_button(&v, 0.5, 1300.0, 395.0), None, "nor while the bars are sliding out");
        // The centred three-bar block: the Solo row's middle bar sits on the menu's centre line (540).
        assert_eq!(sub_button_rect(&v, SubButton::Multi).y + BUTTON_H / 2.0, 541.0);
    }

    #[test]
    fn hit_bar_only_takes_the_settled_rows_bars() {
        let v = View::new(1920.0, 1080.0);
        let t0 = Instant::now();
        let mut m = StableMain::new(t0 - Duration::from_millis(60_000));
        // First row settled: its bars, not the Solo row's (Solo's centre y=395 lies in no first-row bar).
        let main = m.layout(t0);
        assert_eq!(hit_bar(&v, main, 1300.0, 321.0), Some(BarHit::Main(MainButton::Play)));
        assert_eq!(hit_bar(&v, main, 1300.0, 395.0), None);
        // Mid-swap (half-way, blend 0.75): neither row takes clicks.
        assert!(m.open_play_row(t0));
        let mid = m.layout(t0 + Duration::from_millis((ROW_SWAP_MS / 2.0) as u64));
        assert_eq!(hit_bar(&v, mid, 1300.0, 395.0), None, "no Solo click while the rows are still cross-fading");
        assert_eq!(hit_bar(&v, mid, 1300.0, 321.0), None, "nor a Play click");
        // Settled on the Solo row: its bars (greyed Multi included, so it takes the click and does nothing),
        // and the first row's Play bar (y=321, above Solo) takes nothing.
        let sub = m.layout(t0 + Duration::from_millis(ROW_SWAP_MS as u64));
        assert_eq!(hit_bar(&v, sub, 1300.0, 395.0), Some(BarHit::Sub(SubButton::Solo)));
        assert_eq!(hit_bar(&v, sub, 1300.0, 541.0), Some(BarHit::Sub(SubButton::Multi)));
        assert_eq!(hit_bar(&v, sub, 1300.0, 687.0), Some(BarHit::Sub(SubButton::Back)));
        assert_eq!(hit_bar(&v, sub, 1300.0, 321.0), None, "the first row is gone under the Solo row");
        // Bars shut: nothing takes clicks on either row.
        let shut = Layout { open: 0.0, ..sub };
        assert_eq!(hit_bar(&v, shut, 1300.0, 395.0), None);
    }

    #[test]
    fn every_bar_has_its_tooltip_line() {
        // Play's line is read off the hovered bar in the walkthrough (t=29.0); the rest are plain wordings
        // (no other bar is hovered in any capture), marked `shortcut:` at their match arms.
        assert_eq!(MainButton::Play.tooltip(), "Enjoy some beat-clicking action!");
        let texts: Vec<&str> = MainButton::ALL.iter().map(|b| b.tooltip()).chain(SubButton::ALL.iter().map(|b| b.tooltip())).collect();
        assert!(texts.iter().all(|t| !t.is_empty()), "no bar is without a tooltip line: {texts:?}");
        let mut seen = std::collections::HashSet::new();
        assert!(texts.iter().all(|t| seen.insert(*t)), "no two bars share a line: {texts:?}");
        assert!(SubButton::Solo.enabled() && SubButton::Back.enabled(), "Solo and Back act");
        assert!(!SubButton::Multi.enabled(), "Multi is greyed out of scope (online play)");
    }

    #[test]
    fn shutting_the_cookie_returns_to_the_first_row() {
        let t0 = Instant::now();
        let mut m = StableMain::new(t0 - Duration::from_millis(60_000));
        assert!(m.open_play_row(t0));
        let t1 = t0 + Duration::from_millis(ROW_SWAP_MS as u64);
        assert_eq!(m.layout(t1).row, MenuRow::Play);
        m.toggle_cookie(t1);
        assert_eq!(m.row(), MenuRow::Main, "shutting the bars drops back to the first row");
        assert_eq!(m.layout(t1).row_blend, 0.0);
    }
}
