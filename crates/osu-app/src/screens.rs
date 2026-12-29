//! The pause, fail and results screens, laid out like osu! stable's (1920 x 1080 design, scaled and centred).
//!
//! Buttons are the skin's `pause-continue` / `pause-retry` / `pause-back` pictures when the skin provides them
//! (drawn at stable's 1080 / 768 scale, centred on the button, as measured on `09-pause.png`); without them the
//! chamfered coloured bars stable draws for its built-in skin stand in. Rank letters, judgement icons and mod
//! icons come from the skin.
// stable: 09-pause, 13-results, 22–24, 26, 29 and 30 in .assets/stable-ref

use crate::input::Summary;
use crate::skin::Judgement;
use crate::ui_assets::{UiAssets, W};
use osu_menu::Img;
use osu_render::{rgb8, Align, Blend, Color, Scene};

const WHITE: Color = [1.0, 1.0, 1.0, 1.0];

/// A rectangle exactly where asked (osu-render's `Scene::rect` covers exactly its pixels since the rect-edge fix).
fn crisp(scene: &mut Scene, pos: [f32; 2], size: [f32; 2], color: Color) {
    scene.rect(pos, size, color);
}

/// One row of a vertical gradient.
fn crisp_row(scene: &mut Scene, pos: [f32; 2], size: [f32; 2], color: Color, _first: bool, _last: bool) {
    scene.rect(pos, size, color);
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
fn button(scene: &mut Scene, r: Rect, cut: f32, stops: [Color; 3], lift: f32, s: f32, fade: f32) {
    chamfered(scene, r, cut, [[0.0, 0.0, 0.0, fade]; 3], 0.0);
    let e = 1.5 * s.max(0.6);
    let stops = stops.map(|c| [c[0], c[1], c[2], c[3] * fade]);
    chamfered(scene, Rect { x: r.x + e, y: r.y + e, w: r.w - 2.0 * e, h: r.h - 2.0 * e }, (cut - e).max(0.0), stops, lift);
}

/// The skin picture of a pause or fail button, when the skin provides one.
fn button_picture(c: Choice) -> &'static str {
    match c {
        Choice::Continue => "pause-continue",
        Choice::Retry => "pause-retry",
        Choice::Back => "pause-back",
    }
}

// The bright rim in 26-after-continue and 29-resume-off-target is 94 px across.
// shortcut: use its visible edge as the click boundary until edge clicks are recorded.
const TARGET_RADIUS: f32 = 47.0;

pub fn resume_hit(v: &View, target: [f32; 2], pointer: [f32; 2]) -> bool {
    (target[0] - pointer[0]).hypot(target[1] - pointer[1]) <= TARGET_RADIUS * v.s
}

/// Stable's centred instruction stays still while the player finds the paused cursor.
pub fn draw_resume(scene: &mut Scene, ui: &UiAssets, v: &View, target: [f32; 2], pointer: [f32; 2], elapsed_ms: f64) {
    scene.set_window_space(true);
    let s = v.s;
    // The first target frame is already partly lit. The HUD reaches full brightness
    // another 433 ms later in 25, 367 ms in 28. The target accepts presses throughout.
    let remaining = 1.0 - (elapsed_ms / 420.0).clamp(0.0, 1.0) as f32;
    if remaining > 0.0 {
        scene.rect([0.0, 0.0], [v.w, v.h], [0.0, 0.0, 0.0, 0.39 * remaining]);
    }
    if let Some(img) = ui.tex.get("unpause") {
        pic_c(scene, v, *img, [960.0, 540.0], SKIN_K, WHITE);
    } else {
        ui.stable_look(Some(s * SKIN_K));
        let panel = Rect { x: v.x(693.0), y: v.y(476.0), w: 534.0 * s, h: 128.0 * s };
        let orange = rgb8(255, 168, 0);
        chamfered(scene, panel, 23.0 * s, [orange; 3], 0.0);
        let inner = Rect { x: panel.x + 2.0 * s, y: panel.y + 2.0 * s, w: panel.w - 4.0 * s, h: panel.h - 4.0 * s };
        chamfered(scene, inner, 22.0 * s, [rgb8(54, 51, 49), rgb8(45, 42, 40), rgb8(22, 20, 18)], 0.0);
        scene.ring([v.x(773.0), v.y(535.0)], 42.0 * s, 8.0 * s, orange, orange, 0.0, Blend::Alpha);
        for (y, line) in [(518.0, "Click on the orange"), (560.0, "cursor to continue play!")] {
            ui.text(scene, v.x(1022.0), v.y(y), 37.0 * s, WHITE, Align::Center, W::Light, line);
        }
        ui.stable_look(None);
    }
    // shortcut: approximate the pulsing halo and rotating inner marks until a full cycle is sampled.
    let phase = elapsed_ms as f32 * std::f32::consts::TAU / 1000.0;
    let r = TARGET_RADIUS * s;
    let orange = rgb8(255, 168, 0);
    scene.glow(target, r, (44.0 + 28.0 * phase.sin()) * s, [1.0, 0.42, 0.0, 0.85], Blend::Additive);
    scene.disc(target, r, [0.0, 0.0, 0.0, 0.94], [0.0, 0.0, 0.0, 0.94], Blend::Alpha);
    scene.ring(target, r, 9.0 * s, orange, orange, 0.0, Blend::Alpha);
    for a in [phase, phase + std::f32::consts::PI] {
        scene.arc(target, 29.0 * s, 10.0 * s, a, 0.78, [1.0, 0.65, 0.0, 0.55], 0.0, Blend::Alpha);
    }
    draw_screen_cursor(scene, ui, v, pointer);
}

pub fn draw_screen_cursor(scene: &mut Scene, ui: &UiAssets, v: &View, pointer: [f32; 2]) {
    let s = v.s;
    scene.set_window_space(true);
    if let Some(img) = ui.tex.get("cursor") {
        for pic in [Some(img), ui.tex.get("cursormiddle")].into_iter().flatten() {
            scene.image(pic.id, pointer, pic.size.map(|n| n * SKIN_K * s), 0.0, WHITE, Blend::Alpha);
        }
    } else {
        scene.ring(pointer, 27.0 * s, 5.0 * s, WHITE, WHITE, 0.2, Blend::Alpha);
    }
    scene.set_window_space(false);
}

/// How long the fail screen's dim and buttons take to fade in after the slow-down (real milliseconds).
/// Measured from both recorded fails: the background sky pixel and the Retry button's colour both run
/// linearly from undimmed to full over about 300 ms (see `docs/research/stable-fail-resume-timings.md`).
pub const FAIL_SCREEN_FADE_MS: f64 = 300.0;
/// LEAD: recordings 25 and 28 start paused. Keep the results fade duration until entry is recorded.
pub const PAUSE_SCREEN_FADE_MS: f64 = FADE_IN_MS;

/// The pause screen (Continue, Retry, Back to Menu) or the fail screen (Retry, Back to Menu) over the frozen
/// play, fully faded in. [`draw_pause_faded`] is the same screen part-way through its fade-in.
#[allow(clippy::too_many_arguments)]
pub fn draw_pause(scene: &mut Scene, ui: &UiAssets, v: &View, kind: PauseKind, hover: Option<usize>, fail_text: Option<&str>) {
    draw_pause_faded(scene, ui, v, kind, hover, fail_text, 1.0);
}

/// [`draw_pause`] at fade-in progress `fade` (0 = the frozen play alone, 1 = the finished screen).
/// The fail dim, buttons and lines come up together. The pause buttons enter in stages.
#[allow(clippy::too_many_arguments)]
// shortcut: drawn the same under Presentation=Lazer and Stable (stable's look); upgrade when osu-lazer's PauseOverlay/FailOverlay is wired.
pub fn draw_pause_faded(scene: &mut Scene, ui: &UiAssets, v: &View, kind: PauseKind, hover: Option<usize>, fail_text: Option<&str>, fade: f32) {
    let fade = fade.clamp(0.0, 1.0);
    let faded = |c: Color| [c[0], c[1], c[2], c[3] * fade];
    scene.set_window_space(true);
    ui.stable_look(Some(v.s * 1080.0 / 768.0));
    // 22-pause-continue has the same dim and green as 24, with the other buttons
    // at 66% brightness. 24/26 share a frozen frame: white 255 becomes 51.
    // shortcut: infer the stagger from those stills. Neither video covers pause entry.
    let leading = if kind == PauseKind::Pause { (fade * 1.5).min(1.0) } else { fade };
    scene.rect([0.0, 0.0], [v.w, v.h], [0.0, 0.0, 0.0, 0.80 * leading]);
    // The skin's full-window pause or fail picture, when it has one, over the dimmed play and under the buttons.
    // shortcut: no capture has either element (the default skin has neither), so it covers the window under the
    // dim; upgrade its place and strength when a skin with one is captured in stable.
    let overlay = match kind {
        PauseKind::Pause => ui.tex.get("pause-overlay"),
        PauseKind::Fail => ui.tex.get("fail-background"),
    };
    if let Some(img) = overlay {
        let (iw, ih) = (img.size[0], img.size[1]);
        let k = (v.w / iw).max(v.h / ih);
        scene.image(img.id, [v.w / 2.0, v.h / 2.0], [iw * k, ih * k], 0.0, [1.0, 1.0, 1.0, fade], Blend::Alpha);
    }
    // The strip along the bottom (stable's "Visual Settings" bar, collapsed).
    crisp(scene, [0.0, v.y(980.0)], [v.w, v.h - v.y(980.0)], [0.0, 0.0, 0.0, 0.85 * fade]);
    // Measured on `09-pause.png`: the blue line is rows 979-985 of (0, 78, 155).
    crisp(scene, [0.0, v.y(979.0)], [v.w, 7.0 * v.s], faded(rgb8(0, 78, 155)));
    ui.text(scene, v.x(8.0), v.y(1012.0), 42.2 * v.s, faded(rgb8(160, 205, 235)), Align::Left, W::Bold, "Visual");
    ui.text(scene, v.x(120.0), v.y(1044.0), 42.2 * v.s, faded(WHITE), Align::Left, W::Bold, "Settings");
    if let Some(t) = fail_text {
        ui.text(scene, v.x(27.0), v.y(40.0), 34.0 * v.s, faded(WHITE), Align::Left, W::Semi, t);
        ui.text(scene, v.x(27.0), v.y(77.0), 34.0 * v.s, faded(WHITE), Align::Left, W::Semi, "Press R to retry");
    }
    for (i, c) in kind.choices().iter().enumerate() {
        let mut r = button_rect(v, kind, i);
        let hot = hover == Some(i);
        let grow = match (hot, kind) {
            (false, _) => 1.0,
            (true, PauseKind::Pause) => 1.0 + 0.1 * fade.sqrt(),
            (true, PauseKind::Fail) => 1.1,
        };
        let fade = if hot { leading } else { fade };
        if hot {
            let k = grow;
            let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
            r = Rect { x: cx - r.w * k / 2.0, y: cy - r.h * k / 2.0, w: r.w * k, h: r.h * k };
        }
        if let Some(img) = ui.tex.get(button_picture(*c)) {
            // The skin's own button picture (label baked in), at stable's 1080 / 768 scale centred on the
            // button: measured on `09-pause.png`, where the green ink lands x 695-1223, y 254-376.
            let (w, h) = (img.size[0] * SKIN_K * v.s * grow, img.size[1] * SKIN_K * v.s * grow);
            let tint = if leading > 0.0 { fade / leading } else { 0.0 };
            scene.image(img.id, [r.x + r.w / 2.0, r.y + r.h / 2.0], [w, h], 0.0, [tint, tint, tint, leading], Blend::Alpha);
            continue;
        }
        // No brightening on hover: the fail capture's hovered Back button has the plain button's colours (it only grows).
        button(scene, r, 24.0 * v.s, colours(*c), 0.0, v.s, fade);
        ui.text(scene, r.x + r.w / 2.0, r.y + r.h / 2.0 - 2.5 * v.s, 62.0 * v.s * grow, [1.0, 1.0, 1.0, fade], Align::Center, W::Light, label(*c));
    }
    ui.stable_look(None);
    scene.set_window_space(false);
}

/// Stable's "Perfect" (full combo): nothing missed — no circle/slider miss, no tick miss and no
/// slider-end miss — and every basic judgement of the map was judged: a play that started or sought
/// past objects (or judged nothing at all) has their statistics missing, so it is not a full combo
/// however clean the rest was (the same statistics the score is saved from). `Summary::tail_miss`
/// counts a Classic play's missed tails too (they are judged `SmallTickMiss` there,
/// `SliderTailCircle.LegacyTailJudgement`), so such a play is not perfect either. A summary whose
/// `max_basic` was not recorded (0) keeps the plain no-miss rule.
fn is_full_combo(sm: &Summary) -> bool {
    sm.miss == 0
        && sm.tick_miss == 0
        && sm.tail_miss == 0
        && (sm.max_basic == 0 || sm.great + sm.ok + sm.meh + sm.miss >= sm.max_basic)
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
    /// "Played by <player> on <date time>." (stable's third header line).
    pub played: &'a str,
    pub summary: &'a Summary,
    pub rank: &'static str,
    /// Names of the mods in force, for their `selection-mod-<name>` icons, left to right (see [`mod_icon_order`]).
    pub mods: Vec<&'static str>,
    /// Health at even steps over the play (0..1). With no history only an all-miss curve can be inferred.
    pub life: &'a [f32],
    /// stable's geki and katu counts (see [`geki_katu`]).
    pub geki_katu: (u32, u32),
    /// The play was a watched replay (Auto): stable has no Retry button then and Watch replay takes its place.
    pub watched: bool,
    /// Milliseconds since the results screen opened (the back button's animation, the graph's reveal).
    pub since_open_ms: f64,
    /// Section loop: attempts so far and the best accuracy.
    pub attempts: Option<(u32, Option<f64>)>,
    pub background: Option<Img>,
    /// This play beat the best score saved before it.
    pub new_best: bool,
    /// The pointer in the pixels this screen is laid out in (the screens' remapped pointer), for the graph
    /// tooltip and the skin Retry button's hover. Under `ExcludeOverlays` the hub's pointer is in window pixels
    /// while the frame is offset, so drawing must not read it.
    pub pointer: [f32; 2],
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
    // The white circle's centre, measured on `13-results.png` (its ink starts at x = 6).
    scene.disc([b.x + 21.0 * v.s, b.y + b.h / 2.0], 15.0 * v.s, WHITE, WHITE, Blend::Alpha);
    scene.chevron([b.x + 20.0 * v.s, b.y + b.h / 2.0], std::f32::consts::PI, 13.0 * v.s, 3.0 * v.s, col, Blend::Alpha);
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
/// Retry and Watch Replay. The practice numbers live in the performance tooltip.
// shortcut: drawn and timed (RESULTS_OPEN_MS, black_after_end) the same under Presentation=Lazer and Stable; upgrade when osu-lazer's ResultsScreen is wired.
pub fn draw_results(scene: &mut Scene, ui: &UiAssets, v: &View, r: &ResultView, hover_back: bool) {
    if ui.skin_results {
        draw_results_skin(scene, ui, v, r, hover_back);
    } else {
        draw_results_default(scene, ui, v, r, hover_back);
    }
}

/// The results screen of stable's default skin (no `ranking-panel` of the user's own).
fn draw_results_default(scene: &mut Scene, ui: &UiAssets, v: &View, r: &ResultView, hover_back: bool) {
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
    // Line centres measured on `13-results.png` (ink 8-48, 51-79, 82-110).
    ui.text(scene, v.x(8.0), v.y(21.0), 42.0 * s, WHITE, Align::Left, W::Regular, r.title);
    ui.text(scene, v.x(8.0), v.y(62.0), 29.0 * s, WHITE, Align::Left, W::Light, &format!("Beatmap by {}", r.creator));
    ui.text(scene, v.x(8.0), v.y(93.0), 31.0 * s, WHITE, Align::Left, W::Light, r.played);
    match ui.tex.get("ranking-title") {
        // Ink x 1363-1867, centred (1615, 87) at 1080/768 per picture pixel, as on `13-results.png`.
        Some(img) => draw_img(scene, *img, [v.x(1615.0), v.y(87.0)], img.size[1] * SKIN_K * s, WHITE),
        None => ui.text(scene, v.x(1870.0), v.y(70.0), 150.0 * s, WHITE, Align::Right, W::Light, "Ranking"),
    }
    // Score box (x 15-859, y 158-255 on `13-results.png`, darkening towards its foot).
    for i in 0..24 {
        let t = i as f32 / 24.0;
        crisp(scene, [v.x(15.0), v.y(158.0) + 98.0 * s * t], [845.0 * s, 98.0 * s / 24.0 + 0.6], lerp(rgb8(227, 204, 164), rgb8(178, 159, 125), t));
    }
    ui.text(scene, v.x(26.0), v.y(208.0), 84.0 * s, [1.0, 1.0, 1.0, 0.4], Align::Left, W::Light, "Score");
    shadowed(scene, ui, v.x(253.0), v.y(206.0), 104.0 * s, WHITE, Align::Left, W::Bold, &format!("{:08}", sm.total_score), 3.0 * s);
    // shortcut: stable's own mark for a new best was not seen (no screenshot); a small gold line on the score box stands
    // in. Replace it when a stable results screenshot of a beaten best exists.
    if r.new_best {
        ui.text(scene, v.x(844.0), v.y(178.0), 30.0 * s, rgb8(255, 204, 34), Align::Right, W::Bold, "New personal best!");
    }
    // The blue panel with the counts (x 15-859, y 278-839 on `13-results.png`): flat to its middle, then darkening.
    let (px, py, pw, ph) = (v.x(15.0), v.y(278.0), 845.0 * s, 562.0 * s);
    for i in 0..28 {
        let t = i as f32 / 28.0;
        let c = if t < 0.5 { rgb8(62, 125, 211) } else { lerp(rgb8(62, 125, 211), rgb8(38, 91, 164), (t - 0.5) * 2.0) };
        crisp_row(scene, [px, py + ph * t], [pw, ph / 28.0 + 0.6], c, i == 0, i == 27);
    }
    ui.text(scene, v.x(24.0), v.y(325.0), 90.0 * s, [0.12, 0.25, 0.6, 0.45], Align::Left, W::Light, "Results");
    // The icons at 0.7 px per picture pixel, as the skin layout draws them (measured on `13-results.png`).
    let judge = |scene: &mut Scene, name: &str, fallback: &str, col: Color, cx: f32, cy: f32| match ui.tex.get(name) {
        Some(img) => draw_img(scene, *img, [v.x(cx), v.y(cy)], img.size[1] * 0.7 * s, WHITE),
        None => ui.text(scene, v.x(cx), v.y(cy), 46.0 * s, col, Align::Center, W::Semi, fallback),
    };
    let count = |scene: &mut Scene, n: u32, cx: f32, cy: f32| shadowed(scene, ui, v.x(cx), v.y(cy), 88.0 * s, WHITE, Align::Left, W::Regular, &format!("{n}x"), 2.5 * s);
    let rows = [360.0, 495.0, 630.0];
    judge(scene, "hit300", "300", rgb8(120, 215, 255), 90.0, rows[0]);
    count(scene, sm.great, 180.0, rows[0]);
    judge(scene, "hit100", "100", rgb8(170, 225, 70), 90.0, rows[1]);
    count(scene, sm.ok, 180.0, rows[1]);
    judge(scene, "hit50", "50", rgb8(255, 205, 60), 90.0, rows[2]);
    count(scene, sm.meh, 180.0, rows[2]);
    // Right column: geki, katu and misses, as stable has them.
    judge(scene, "hit300g", "300g", rgb8(120, 215, 255), 540.0, rows[0]);
    count(scene, r.geki_katu.0, 630.0, rows[0]);
    judge(scene, "hit100k", "100k", rgb8(170, 225, 70), 540.0, rows[1]);
    count(scene, r.geki_katu.1, 630.0, rows[1]);
    judge(scene, "hit0", "X", rgb8(255, 70, 80), 540.0, rows[2]);
    count(scene, sm.miss, 629.0, rows[2]);
    // Combo and accuracy (label and value ink measured on `13-results.png`).
    ui.text(scene, v.x(18.0), v.y(711.0), 67.0 * s, [1.0, 1.0, 1.0, 0.38], Align::Left, W::Light, "Combo");
    shadowed(scene, ui, v.x(33.0), v.y(777.0), 90.0 * s, WHITE, Align::Left, W::Regular, &format!("{}x", sm.max_combo), 2.5 * s);
    ui.text(scene, v.x(418.0), v.y(711.0), 67.0 * s, [1.0, 1.0, 1.0, 0.38], Align::Left, W::Light, "Accuracy");
    // Sizes fitted per string on `13-results.png`: Aller's widths differ from the score glyphs' by string.
    shadowed(scene, ui, v.x(438.0), v.y(776.0), 80.0 * s, WHITE, Align::Left, W::Regular, &format!("{:.2}%", sm.accuracy * 100.0), 2.5 * s);
    // The performance graph's panel (under the "Perfect" picture). Its numbers show only while the pointer is over it.
    draw_graph_panel(scene, ui, graph_rect(v), s);
    draw_performance(scene, v, r);
    // "Full combo" where stable says Perfect.
    if is_full_combo(sm) {
        match ui.tex.get("ranking-perfect") {
            // Ink x 271-899, y 887-1047 on `13-results.png`: centred (585, 964) at 1080/768 per picture pixel.
            Some(img) => draw_img(scene, *img, [v.x(585.0), v.y(964.0)], img.size[1] * SKIN_K * s, WHITE),
            None => shadowed(scene, ui, v.x(585.0), v.y(964.0), 150.0 * s, rgb8(255, 175, 30), Align::Center, W::Regular, "Perfect", 3.0 * s),
        }
    }
    // The rank letter: every grade at the skin's scale (the SS in 13-results and the D in 23-results-nofail).
    let key = format!("ranking-{}", r.rank);
    match ui.tex.get(key.as_str()) {
        Some(img) => draw_img(scene, *img, [v.x(1650.0), v.y(451.0)], img.size[1] * SKIN_K * s, WHITE),
        None => ui.text(scene, v.x(1650.0), v.y(451.0), 640.0 * s, rank_colour(r.rank), Align::Center, W::Bold, r.rank.trim_end_matches('H')),
    }
    let n_mods = r.mods.len();
    for (i, m) in r.mods.iter().enumerate() {
        let name = format!("selection-mod-{}", m.replace("hr", "hardrock"));
        if let Some(img) = ui.tex.get(name.as_str()) {
            draw_img(scene, *img, [v.x(1832.0 - 46.5 * (n_mods - 1 - i) as f32), v.y(585.0)], img.size[1] * SKIN_K * s, WHITE);
        }
    }
    draw_result_buttons(scene, ui, v, r);
    let [px, py] = r.pointer;
    if graph_rect(v).contains(px, py) {
        tooltip(scene, ui, v, r, [px, py]);
    }
    if !draw_skin_back(scene, ui, v, r, hover_back) {
        draw_back(scene, ui, back_rect(v), v, hover_back);
    }
    ui.stable_look(None);
    scene.set_window_space(false);
}

// ---- The results screen of a skin with its own `ranking-panel` --------------------------------------------------
//
// Positions are in the 1920 x 1080 design, measured on stable's own 1080p screenshot and recording (Aristia skin,
// `results-top.jpg` and the PADORU recording). Stable lays a skin's pictures out at 1080 / 768 window pixels per skin
// pixel. The skin supplies the panel (with the SCORE, COMBO and ACCURACY words baked in), the score font, the hit icons,
// the grade, the graph, PERFECT, the two buttons and the animated back button.

/// Window pixels per skin pixel at the 1920 x 1080 design (stable: 1080 / 768).
const SKIN_K: f32 = 1080.0 / 768.0;
/// Where the panel picture's top-left corner sits (the divider line of the picture lands on y = 264.8).
const PANEL_AT: [f32; 2] = [0.0, 144.0];
/// The graph picture's top-left corner (its frame's top-left lands on 370, 864).
const GRAPH_AT: [f32; 2] = [361.6, 855.6];
/// PERFECT picture: centre.
const PERFECT_AT: [f32; 2] = [582.3, 967.3];
/// The D in 23-results-nofail uses native scale. The S in 13-results is 8% larger.
/// The grade picture's centre.
const GRADE_AT: [f32; 2] = [1651.0, 449.3];
/// Mod icons: centre of the right-most, the step to the next one on its left, and the row.
const MOD_LAST_X: f32 = 1832.0;
const MOD_STEP: f32 = 46.5;
const MOD_Y: f32 = 585.0;
/// Retry and Watch replay buttons: picture flush with the right edge, centre rows.
const RETRY_Y: f32 = 810.0;
const REPLAY_Y: f32 = 944.5;
/// The buttons are drawn this strong (stable dims them until the pointer is over them).
const BUTTON_ALPHA: f32 = 0.55;
const BUTTON_ALPHA_HOT: f32 = 1.0;
/// Score font: pixels per glyph pixel the glyph is drawn at, and its cell (glyph width times this) in a run.
/// The cell was 1.97 on the Aristia digits; the default skin's digits on `13-results.png` run 14 px wider (469 against 455).
const SCORE_FONT: (f32, f32) = (1.78, 2.03);
const COUNT_FONT: (f32, f32) = (1.52, 1.58);
/// Centre rows of the three hit-count lines, the columns of the icons and of the numbers (left edge of the first glyph).
const COUNT_ROWS: [f32; 3] = [359.5, 495.0, 630.0];
const ICON_X: [f32; 2] = [90.0, 540.0];
const COUNT_X: [f32; 2] = [180.0, 629.5];
/// The hit icons are drawn at this many pixels per picture pixel (the skin's `hit100.png` is made at twice the size).
const ICON_SCALE: f32 = 0.7;
/// The score run's centre: stable centres it (lazer: `LegacyRankingPanel`'s score text, Origin Centre), so a skin with
/// narrower digits keeps the same centre instead of the same left edge. Ink centre x 492.5 on `13-results.png`.
const SCORE_AT: [f32; 2] = [492.5, 211.3];
const COMBO_AT: [f32; 2] = [33.0, 778.0];
const ACCURACY_AT: [f32; 2] = [436.0, 778.0];
/// The life curve: left end, width at full reveal, the y of full health, the drop to no health, the line's thickness.
const LIFE_X: f32 = 370.0;
const LIFE_W: f32 = 417.0;
const LIFE_TOP: f32 = 864.0;
const LIFE_DROP: f32 = 194.0;
const LIFE_THICK: f32 = 4.0;
/// The curve draws itself left to right at this many pixels a second, starting a little before the screen opens.
const LIFE_REVEAL_PER_S: f32 = 104.0;
const LIFE_REVEAL_LEAD_S: f32 = 0.15;
/// stable: the curve is green while health is at least this, red below.
const LIFE_GREEN_FROM: f32 = 0.5;
/// The back button's animation: frames a second, and the time after opening at which it shows its first frame.
const BACK_FPS: f64 = 59.0;
const BACK_PHASE_MS: f64 = 700.0;
/// The map's picture is drawn this bright, and darkens by up to this much (black alpha) towards the bottom.
const BG_BRIGHTNESS: f32 = 0.75;
const BG_FOOT_DARK: f32 = 0.2;

/// Which of a skin's mod icons the results show, in the order stable draws them (left to right).
pub fn mod_icon_order() -> &'static [&'static str] {
    &["easy", "halftime", "hardrock", "doubletime", "hidden", "nofail", "autoplay"]
}

/// stable: a combo section ends before each new-combo object and at the last object. A section whose hits were all
/// 300 gives a geki; one with no 50 and no miss that was not all 300 gives a katu.
/// shortcut: a slider counts by its head's result (lazer judges the head as its own hit); stable gives the slider one
/// result from its head, ticks and end. Upgrade when the judge exposes the slider's whole result.
pub fn geki_katu(kinds: &[Judgement], new_combo: &[bool]) -> (u32, u32) {
    let (mut geki, mut katu) = (0, 0);
    let (mut all_great, mut clean) = (true, true);
    for (i, k) in kinds.iter().enumerate() {
        all_great &= *k == Judgement::Great;
        clean &= matches!(k, Judgement::Great | Judgement::Ok);
        let ends = i + 1 == kinds.len() || new_combo.get(i + 1).copied().unwrap_or(false);
        if ends {
            if all_great {
                geki += 1;
            } else if clean {
                katu += 1;
            }
            (all_great, clean) = (true, true);
        }
    }
    (geki, katu)
}

/// stable's geki and katu counts over the objects' results (see [`geki_katu`]).
/// Objects a seek jumped over are not in the score's statistics, so they are not sections here
/// either (their placeholder `Great` result is for drawing only).
pub fn geki_katu_of(objects: &[osu_core::HitObject], result: impl Fn(usize) -> Option<crate::input::ObjectResult>) -> (u32, u32) {
    let mut kinds: Vec<Judgement> = Vec::with_capacity(objects.len());
    let mut new_combo: Vec<bool> = Vec::with_capacity(objects.len());
    for (i, o) in objects.iter().enumerate() {
        match result(i) {
            Some(r) if r.skipped => {}
            Some(r) => {
                kinds.push(r.kind);
                new_combo.push(o.new_combo);
            }
            None => {
                kinds.push(Judgement::Miss);
                new_combo.push(o.new_combo);
            }
        }
    }
    geki_katu(&kinds, &new_combo)
}

/// Left edges of the glyphs of a run: each glyph sits in a cell of `width * cell` and is centred in it.
/// Returns the cell edges (one more than glyphs; the last is the run's width).
pub fn glyph_cells(widths: &[f32], overlap: f32, cell: f32) -> Vec<f32> {
    let mut out = Vec::with_capacity(widths.len() + 1);
    let mut x = 0.0;
    out.push(x);
    for w in widths {
        x += (w - overlap) * cell;
        out.push(x);
    }
    out
}

/// y of the life curve's top edge for health `hp`, in design pixels.
pub fn life_y(hp: f32) -> f32 {
    LIFE_TOP + (1.0 - hp.clamp(0.0, 1.0)) * LIFE_DROP
}

/// How far (design pixels) the life curve has drawn itself `since_open_ms` after the screen opened.
pub fn life_reveal(since_open_ms: f64) -> f32 {
    ((since_open_ms as f32 / 1000.0 + LIFE_REVEAL_LEAD_S) * LIFE_REVEAL_PER_S).clamp(0.0, LIFE_W)
}

/// The back button's frame at `since_open_ms` (a loop of `n` frames).
pub fn back_frame(since_open_ms: f64, n: usize) -> usize {
    if n == 0 {
        return 0;
    }
    (((since_open_ms - BACK_PHASE_MS) * BACK_FPS / 1000.0).floor() as i64).rem_euclid(n as i64) as usize
}

/// The Retry button's clickable box (its picture's visible part).
pub fn retry_rect(v: &View) -> Rect {
    // pause-retry.png is 1024 x 90 and flush right; its picture is visible over x 838..1022, y 12..78.
    let (x0, x1) = (1920.0 - (1024.0 - 838.0) * SKIN_K, 1920.0 - (1024.0 - 1022.0) * SKIN_K);
    let (y0, y1) = (RETRY_Y - 33.0 * SKIN_K, RETRY_Y + 33.0 * SKIN_K);
    Rect { x: v.x(x0), y: v.y(y0), w: (x1 - x0) * v.s, h: (y1 - y0) * v.s }
}

/// The default 411 × 122 picture has a 530 × 123 coloured face at 1080p (23-results-nofail).
/// Full-width custom skins keep the inset box of the Aristia layout.
fn result_button_rect(v: &View, img: Img, y: f32) -> Rect {
    if img.size == [411.0, 122.0] {
        Rect { x: v.x(1366.0), y: v.y(y - 61.0), w: 530.0 * v.s, h: 123.0 * v.s }
    } else {
        let mut rect = retry_rect(v);
        rect.y += (y - RETRY_Y) * v.s;
        rect
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultButton {
    Retry,
    Replay,
}

fn result_buttons(ui: &UiAssets, watched: bool) -> impl Iterator<Item = (ResultButton, Img, f32)> {
    let retry = ui.tex.get("pause-retry").filter(|_| !watched).map(|&img| (ResultButton::Retry, img, RETRY_Y));
    let replay = ui.tex.get("pause-replay").map(|&img| (ResultButton::Replay, img, if watched { RETRY_Y } else { REPLAY_Y }));
    retry.into_iter().chain(replay)
}

pub fn result_button_at(ui: &UiAssets, v: &View, watched: bool, [x, y]: [f32; 2]) -> Option<ResultButton> {
    result_buttons(ui, watched).find(|&(_, img, row)| result_button_rect(v, img, row).contains(x, y)).map(|(button, _, _)| button)
}

fn draw_result_buttons(scene: &mut Scene, ui: &UiAssets, v: &View, r: &ResultView) {
    let hover = result_button_at(ui, v, r.watched, r.pointer);
    for (button, img, row) in result_buttons(ui, r.watched) {
        let alpha = if Some(button) == hover { BUTTON_ALPHA_HOT } else { BUTTON_ALPHA };
        let pos = [1920.0 - img.size[0] * SKIN_K, row - img.size[1] * SKIN_K / 2.0];
        pic_tl(scene, v, img, pos, SKIN_K, [1.0, 1.0, 1.0, alpha]);
    }
}

/// The back button's clickable box: the skin's `menu-back` button when there is one, else the drawn pink one.
pub fn back_hit(ui: &UiAssets, v: &View) -> Rect {
    match ui.back_slot.or_else(|| ui.back_frames.first().copied()) {
        Some(f) => {
            let (w, h) = (f.size[0] * SKIN_K, f.size[1] * SKIN_K);
            Rect { x: 0.0, y: v.y(1080.0 - h * 0.45), w: w * 0.7 * v.s, h: h * 0.45 * v.s }
        }
        _ => back_rect(v),
    }
}

/// A picture with its top-left corner at design point `at`, `k` window pixels per picture pixel.
fn pic_tl(scene: &mut Scene, v: &View, img: Img, at: [f32; 2], k: f32, color: Color) {
    let (w, h) = (img.size[0] * k * v.s, img.size[1] * k * v.s);
    scene.image(img.id, [v.x(at[0]) + w / 2.0, v.y(at[1]) + h / 2.0], [w, h], 0.0, color, Blend::Alpha);
}

/// A picture centred on design point `at`.
fn pic_c(scene: &mut Scene, v: &View, img: Img, at: [f32; 2], k: f32, color: Color) {
    let (w, h) = (img.size[0] * k * v.s, img.size[1] * k * v.s);
    scene.image(img.id, [v.x(at[0]), v.y(at[1])], [w, h], 0.0, color, Blend::Alpha);
}

/// `text` in the skin's score font, its first cell at design x `x` and the glyphs' middle at design y `cy`
/// (the hit counts, combo and accuracy: these overlap by the skin's `ScoreOverlap`).
fn glyph_text(scene: &mut Scene, ui: &UiAssets, v: &View, text: &str, at: [f32; 2], font: (f32, f32)) {
    glyph_run(scene, ui, v, text, at[0], at[1], font, ui.score_overlap);
}

/// `text` in the skin's score font, centred on design x `cx` (the score digits).
/// lazer: `LegacyRankingPanel`'s score text is `LegacySpriteText` with `FixedWidth` (every digit takes the
/// `5` glyph's advance; `LegacySpriteText.FixedWidthReferenceCharacter`) at scale 1.3 for a skin above
/// version 1.0 (1.05 otherwise), with its spacing then overridden to +2 (minus `ScoreOverlap` otherwise,
/// the `LegacySpriteText` load value). At the 1920x1080 design size one UI unit is 1080/768 px, so the
/// advance is `(width of `5` + spacing) * scale * 1080/768` design pixels; checked against the five
/// 2026-12-15 skins' `6-results.png`, whose digit centres are uniformly spaced by that advance within
/// about a pixel (the old own-width cells drifted by up to 22 px on the default skin's `1`, and applying
/// `ScoreOverlap` on top of the new-layout +2 spacing is what put azer8dawn's row 54 px out).
fn glyph_text_centred(scene: &mut Scene, ui: &UiAssets, v: &View, text: &str, cx: f32, cy: f32, font: (f32, f32)) {
    let Some(five) = ui.glyphs.get(&'5') else {
        let total = glyph_run_cells(ui, text, font, 0.0).last().copied().unwrap_or(0.0);
        glyph_run(scene, ui, v, text, cx - total / 2.0, cy, font, 0.0);
        return;
    };
    let (spacing, k) = if ui.score_new_layout { (2.0, 1.3 * 1080.0 / 768.0) } else { (-ui.score_overlap, 1.05 * 1080.0 / 768.0) };
    let w5 = five.size[0] * k;
    let advance = (five.size[0] + spacing) * k;
    let n = text.chars().count();
    if n == 0 {
        return;
    }
    let mut x = cx - (advance * (n as f32 - 1.0) + w5) / 2.0 + w5 / 2.0;
    for c in text.chars() {
        if let Some(g) = ui.glyphs.get(&c) {
            pic_c(scene, v, *g, [x, cy], font.0, WHITE);
        }
        x += advance;
    }
}

/// The cell edges of `text` in design pixels (one more than the characters): each glyph's own width times the cell
/// factor, neighbours overlapping by `overlap` glyph pixels (lazer: `LegacySpriteText.Spacing` is minus the font's
/// overlap). Measured on the five 2026-12-15 skins: the counts, combo and accuracy start within 3 px of stable's
/// digits with the overlap and own widths (lazer's fixed-width digits put the default skin's `1` up to 23 px off).
fn glyph_run_cells(ui: &UiAssets, text: &str, font: (f32, f32), overlap: f32) -> Vec<f32> {
    let widths: Vec<f32> = text.chars().map(|c| ui.glyphs.get(&c).map_or(25.0, |g| g.size[0])).collect();
    glyph_cells(&widths, overlap, font.1)
}

#[allow(clippy::too_many_arguments)]
fn glyph_run(scene: &mut Scene, ui: &UiAssets, v: &View, text: &str, x0: f32, cy: f32, font: (f32, f32), overlap: f32) {
    let cells = glyph_run_cells(ui, text, font, overlap);
    for (i, c) in text.chars().enumerate() {
        if let Some(g) = ui.glyphs.get(&c) {
            // The overlap is taken off after each cell, so the glyph is centred on the cell without it.
            let cx = x0 + (cells[i] + cells[i + 1] + overlap * font.1) / 2.0;
            pic_c(scene, v, *g, [cx, cy], font.0, WHITE);
        }
    }
}

/// The skin's back button at the bottom left, flush with the corner at the picture's own size: the same rule as
/// song select's `draw_menu_back` (osu-menu), with this screen's frame phase ([`back_frame`]). Animated frames
/// draw at 90% unless hovered; a skin's one plain `menu-back` picture draws at full strength. `false` when the
/// skin has neither (the default skin), so the drawn pink button stands.
// stable: matched to `.assets/stable-ref/2026-12-15/<skin>/6-results.png` bottom-left corners (azer8dawn's ink
// x 37-85, y 984-1060 is its 88 x 90 picture at SKIN_K; Cinia's white shape likewise).
fn draw_skin_back(scene: &mut Scene, ui: &UiAssets, v: &View, r: &ResultView, hover_back: bool) -> bool {
    // One slot holding the current frame (synced before the draw, see `UiAssets::sync_back_frame`), or every
    // frame uploaded where the skin's frames are not one size.
    let n = ui.back_count();
    if n == 0 {
        return false;
    }
    let f = match ui.back_slot {
        Some(slot) => slot,
        None => ui.back_frames[back_frame(r.since_open_ms, n)],
    };
    let a = if hover_back || n == 1 { 1.0 } else { 0.9 };
    pic_tl(scene, v, f, [0.0, 1080.0 - f.size[1] * SKIN_K], SKIN_K, [1.0, 1.0, 1.0, a]);
    true
}

/// The results screen laid out like stable's with the user's skin.
fn draw_results_skin(scene: &mut Scene, ui: &UiAssets, v: &View, r: &ResultView, hover_back: bool) {
    scene.set_window_space(true);
    ui.stable_look(Some(v.s * SKIN_K));
    let s = v.s;
    let sm = r.summary;
    // The map's picture, a little dimmed and darker towards the foot.
    scene.rect([0.0, 0.0], [v.w, v.h], [0.0, 0.0, 0.0, 1.0]);
    if let Some(img) = r.background {
        let (iw, ih) = (img.size[0], img.size[1]);
        let k = (v.w / iw).max(v.h / ih);
        let b = BG_BRIGHTNESS;
        scene.image(img.id, [v.w / 2.0, v.h / 2.0], [iw * k, ih * k], 0.0, [b, b, b, 1.0], Blend::Alpha);
    }
    let rows = 24;
    for i in 0..rows {
        let (a, b) = (135.0 + 945.0 * i as f32 / rows as f32, 135.0 + 945.0 * (i + 1) as f32 / rows as f32);
        let dark = BG_FOOT_DARK * (i as f32 / (rows - 1) as f32);
        crisp(scene, [0.0, v.y(a)], [v.w, (b - a) * s + 0.6], [0.0, 0.0, 0.0, dark]);
    }
    // The top band with the map's names.
    scene.rect([0.0, 0.0], [v.w, v.y(135.0)], [0.0, 0.0, 0.0, 0.77]);
    // Line centres measured on `13-results.png` (ink 8-48, 51-79, 82-110).
    ui.text(scene, v.x(8.0), v.y(21.0), 42.0 * s, WHITE, Align::Left, W::Regular, r.title);
    ui.text(scene, v.x(8.0), v.y(62.0), 29.0 * s, WHITE, Align::Left, W::Light, &format!("Beatmap by {}", r.creator));
    ui.text(scene, v.x(8.0), v.y(93.0), 31.0 * s, WHITE, Align::Left, W::Light, r.played);
    if let Some(img) = ui.tex.get("ranking-title") {
        // Measured on `13-results.png`: the picture's ink is x 1363-1867, so its right edge sits at 1877, not flush.
        pic_tl(scene, v, *img, [1920.0 - 43.0 - img.size[0] * SKIN_K, 0.0], SKIN_K, WHITE);
    }
    // The panel picture, and the numbers on it.
    if let Some(img) = ui.tex.get("ranking-panel") {
        pic_tl(scene, v, *img, PANEL_AT, SKIN_K, WHITE);
    }
    glyph_text_centred(scene, ui, v, &format!("{:08}", sm.total_score), SCORE_AT[0], SCORE_AT[1], SCORE_FONT);
    let counts = [[sm.great, r.geki_katu.0], [sm.ok, r.geki_katu.1], [sm.meh, sm.miss]];
    let icons = [["hit300", "hit300g"], ["hit100", "hit100k"], ["hit50", "hit0"]];
    for row in 0..3 {
        for col in 0..2 {
            if let Some(img) = ui.tex.get(icons[row][col]) {
                pic_c(scene, v, *img, [ICON_X[col], COUNT_ROWS[row] - 3.0], ICON_SCALE, WHITE);
            }
            glyph_text(scene, ui, v, &format!("{}x", counts[row][col]), [COUNT_X[col], COUNT_ROWS[row]], COUNT_FONT);
        }
    }
    if let Some(img) = ui.tex.get("ranking-maxcombo") {
        pic_tl(scene, v, *img, [12.0, 675.0], SKIN_K, WHITE);
    }
    if let Some(img) = ui.tex.get("ranking-accuracy") {
        pic_tl(scene, v, *img, [410.0, 675.0], SKIN_K, WHITE);
    }
    glyph_text(scene, ui, v, &format!("{}x", sm.max_combo), COMBO_AT, COUNT_FONT);
    glyph_text(scene, ui, v, &format!("{:.2}%", sm.accuracy * 100.0), ACCURACY_AT, COUNT_FONT);
    // The graph with the life curve, and PERFECT for a play with no combo break.
    if let Some(img) = ui.tex.get("ranking-graph") {
        pic_tl(scene, v, *img, GRAPH_AT, SKIN_K, WHITE);
    }
    draw_performance(scene, v, r);
    if is_full_combo(sm)
        && let Some(img) = ui.tex.get("ranking-perfect")
    {
        pic_c(scene, v, *img, PERFECT_AT, SKIN_K, WHITE);
    }
    // The grade and the mods.
    let key = format!("ranking-{}", r.rank);
    match ui.tex.get(key.as_str()) {
        Some(img) => pic_c(scene, v, *img, GRADE_AT, SKIN_K, WHITE),
        None => ui.text(scene, v.x(GRADE_AT[0]), v.y(GRADE_AT[1]), 640.0 * s, rank_colour(r.rank), Align::Center, W::Bold, r.rank.trim_end_matches('H')),
    }
    let n = r.mods.len();
    for (i, m) in r.mods.iter().enumerate() {
        if let Some(img) = ui.tex.get(format!("selection-mod-{m}").as_str()) {
            pic_c(scene, v, *img, [MOD_LAST_X - MOD_STEP * (n - 1 - i) as f32, MOD_Y], SKIN_K, WHITE);
        }
    }
    let [px, py] = r.pointer;
    draw_result_buttons(scene, ui, v, r);
    // The skin's back button, bottom left.
    if !draw_skin_back(scene, ui, v, r, hover_back) {
        draw_back(scene, ui, back_rect(v), v, hover_back);
    }
    if graph_hover_rect(v).contains(px, py) {
        tooltip(scene, ui, v, r, [px, py]);
    }
    ui.stable_look(None);
    scene.set_window_space(false);
}

/// The graph picture's visible part, where the pointer brings up the timing numbers.
fn graph_hover_rect(v: &View) -> Rect {
    Rect { x: v.x(GRAPH_AT[0] + 6.0 * SKIN_K), y: v.y(GRAPH_AT[1] + 6.0 * SKIN_K), w: 316.0 * SKIN_K * v.s, h: (1080.0 - GRAPH_AT[1] - 6.0 * SKIN_K) * v.s }
}

/// Both panel styles plot health. A play with no successful hits has no timing errors to plot.
fn draw_performance(scene: &mut Scene, v: &View, r: &ResultView) {
    let sm = r.summary;
    if sm.miss == 0 || sm.great != 0 || sm.ok != 0 || sm.meh != 0 || sm.tick_hit != 0 || sm.tail_hit != 0 {
        draw_life(scene, v, r.life, r.since_open_ms);
        return;
    }
    // 23-results-nofail: the first red segment joins (371,947) to (384,1060).
    // shortcut: scale its duration with time to empty health (or four misses without
    // a history). Check the first sample and slope on other drain rates and maps.
    let empty = r.life.iter().position(|&hp| hp <= 0.0).filter(|_| r.life.len() > 1);
    // A short attempt may end before health runs out. Preserve that history.
    if empty.is_none() && r.life.len() > 1 {
        draw_life(scene, v, r.life, r.since_open_ms);
        return;
    }
    let run = empty.map_or(4.0 / sm.miss as f32, |i| 0.64 * i as f32 / (r.life.len() - 1) as f32);
    let width = (LIFE_W * run).clamp(1.0, LIFE_W);
    let reveal = life_reveal(r.since_open_ms);
    let dx = reveal.min(width);
    let dy = 113.0 * dx / width;
    let red = rgb8(255, 0, 0);
    let s = v.s;
    scene.pill(
        [v.x(371.25 + dx * 0.5), v.y(947.0 + dy * 0.5)],
        [(dx.hypot(dy) + LIFE_THICK) * s, 4.8 * s],
        dy.atan2(dx),
        2.0 * s,
        red,
        0.0,
        red,
        0.0,
        0.0,
        Blend::Alpha,
    );
    if reveal > width {
        crisp(scene, [v.x(371.0 + width), v.y(life_y(0.0))], [(reveal - width) * s, LIFE_THICK * s], red);
    }
}

/// The life curve: `life` spread over `LIFE_W` pixels, drawn as far as `life_reveal` allows, green at half health or
/// better and red below.
fn draw_life(scene: &mut Scene, v: &View, life: &[f32], since_open_ms: f64) {
    if life.len() < 2 {
        return;
    }
    let reveal = life_reveal(since_open_ms);
    let step = 2.0;
    let cols = (reveal / step).ceil() as usize;
    let at = |x: f32| -> f32 {
        let f = (x / LIFE_W).clamp(0.0, 1.0) * (life.len() - 1) as f32;
        let (i, t) = (f.floor() as usize, f.fract());
        let j = (i + 1).min(life.len() - 1);
        life[i] + (life[j] - life[i]) * t
    };
    for c in 0..cols {
        let x = c as f32 * step;
        let w = (reveal - x).min(step);
        let (a, b) = (life_y(at(x)), life_y(at(x + step)));
        let (top, bottom) = (a.min(b), a.max(b) + LIFE_THICK);
        // A column is green only while the line stays at or above half health across it.
        let hp = at(x).min(at(x + step));
        let col = if hp >= LIFE_GREEN_FROM { rgb8(154, 205, 50) } else { rgb8(228, 12, 20) };
        crisp(scene, [v.x(LIFE_X + x), v.y(top)], [(w + 0.4) * v.s, (bottom - top) * v.s], col);
    }
}

/// stable's local time for the header: `12/4/2026 10:27:44 PM` (month/day/year, 12-hour clock).
pub fn played_on_text(year: i32, month: u32, day: u32, hour: u32, minute: u32, second: u32) -> String {
    let h12 = match hour % 12 {
        0 => 12,
        h => h,
    };
    format!("{month}/{day}/{year} {h12}:{minute:02}:{second:02} {}", if hour < 12 { "AM" } else { "PM" })
}

/// The local date and time now, as the results header shows it.
pub fn played_on_now() -> String {
    let t = crate::local_time::now();
    played_on_text(t.year, t.month, t.day, t.hour, t.minute, t.second)
}

// ---- From the last object to the results screen ----------------------------------------------------------------
//
// Measured on stable's 1080p60 recording of PADORU (last object ends at 34.61 s): the picture's mean brightness is
// steady from 35.5 s, falls to black between 37.55 and 37.75 s (200 ms), stays black until 37.90 s, then the results
// come up to full brightness by 38.30 s (400 ms). From the end of the last object that is:

/// The fade to black starts this long after the last object ends (real milliseconds).
pub const FADE_OUT_AT_MS: f64 = 2950.0;
pub const FADE_OUT_MS: f64 = 200.0;
/// Black for this long, then the results screen opens.
pub const BLACK_HOLD_MS: f64 = 140.0;
/// The results screen's fade-in (real milliseconds): a linear ramp measured on the recorded results
/// entrance (whole-frame brightness fits 445 ms, residuals within 0.01 of the ramp; the same fit reads
/// the fade to black as 180 ms against the 200 ms above). See `docs/research/stable-fail-resume-timings.md`.
pub const FADE_IN_MS: f64 = 450.0;
/// The results screen opens this long after the last object ends.
pub const RESULTS_OPEN_MS: f64 = FADE_OUT_AT_MS + FADE_OUT_MS + BLACK_HOLD_MS;

/// Real milliseconds since the last object ended at map time `t` (the clock runs `rate` map ms per real ms).
pub fn since_end_ms(t: f64, end_ms: f64, rate: f64) -> f64 {
    (t - end_ms) / rate.max(0.01)
}

/// A `since_open_ms` at which the life curve is fully revealed (for fast mode: results show at once).
pub const LIFE_REVEALED_MS: f64 = 60_000.0;

/// [`black_after_end`] under fast mode: no fade to black and no wait, the results simply open.
pub fn black_after_end_fast(since_end: f64, fast: bool) -> f32 {
    if fast {
        0.0
    } else {
        black_after_end(since_end)
    }
}

/// How black the screen is `since_end` real milliseconds after the last object: 0 while the play shows, up to 1
/// for the held black, back to 0 as the results come up.
pub fn black_after_end(since_end: f64) -> f32 {
    let out = (since_end - FADE_OUT_AT_MS) / FADE_OUT_MS;
    let into = (since_end - RESULTS_OPEN_MS) / FADE_IN_MS;
    if since_end < RESULTS_OPEN_MS {
        out.clamp(0.0, 1.0) as f32
    } else {
        (1.0 - into).clamp(0.0, 1.0) as f32
    }
}

/// Stable's performance graph: bottom middle of the results screen (measured on `13-results.png`).
pub fn graph_rect(v: &View) -> Rect {
    Rect { x: v.x(368.0), y: v.y(861.0), w: 431.0 * v.s, h: 200.0 * v.s }
}

/// The performance panel. Both results paths draw the same health history over it.
fn draw_graph_panel(scene: &mut Scene, ui: &UiAssets, g: Rect, s: f32) {
    crisp(scene, [g.x, g.y], [g.w, g.h], [0.0, 0.0, 0.0, 1.0]);
    let rows = 40;
    for i in 0..rows {
        let t = i as f32 / (rows - 1) as f32;
        let c = lerp(rgb8(22, 90, 174), rgb8(15, 47, 86), t);
        let (ih, iw) = (g.h - 3.0 * s, g.w - 3.0 * s);
        crisp_row(scene, [g.x + 1.5 * s, g.y + 1.5 * s + ih * i as f32 / rows as f32], [iw, ih / rows as f32 + 0.6], c, i == 0, i == rows - 1);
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

// lazer: Player.cs Player.progressToResults. The first callback starts score preparation
// and returns unconditionally. Even a ready local score is pushed on the next callback.
const LAZER_RESULTS_DELAY_MS: f64 = 1000.0;
const LAZER_SCORE_POLL_MS: f64 = 50.0;

/// How long after the last object the results screen opens: stable's measured wait, lazer's shorter one, or
/// nothing at all in fast mode (the screen changes at once).
pub fn results_open_delay(fast: bool, lazer_results: bool) -> f64 {
    if fast {
        0.0
    } else if lazer_results {
        LAZER_RESULTS_DELAY_MS + LAZER_SCORE_POLL_MS
    } else {
        RESULTS_OPEN_MS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fast_mode_opens_the_results_at_once() {
        // off: lazer's 1 s display delay and first preparation poll, stable's measured 3.29 s wait
        assert_eq!(results_open_delay(false, true), 1050.0);
        assert_eq!(results_open_delay(false, false), RESULTS_OPEN_MS);
        // on: the results screen opens the moment the play ends, under either presentation
        assert_eq!(results_open_delay(true, true), 0.0);
        assert_eq!(results_open_delay(true, false), 0.0);
    }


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

    /// A missed slider tail (a Classic play's `SmallTickMiss`, counted in `tail_miss` by the
    /// snapshot) breaks the full combo just like a missed tick or circle does.
    #[test]
    fn a_missed_tail_breaks_the_full_combo() {
        let summary = |miss: u32, tick_miss: u32, tail_miss: u32| Summary {
            accuracy: 1.0,
            max_combo: 3,
            great: 3,
            ok: 0,
            meh: 0,
            miss,
            tick_hit: 0,
            tick_miss,
            tail_hit: 0,
            tail_miss,
            spinner: Default::default(),
            max_basic: 0,
            max_tick: 0,
            max_tail: 0,
            mean_error_ms: None,
            unstable_rate: None,
            total_score: 1,
            would_fail_ms: None,
            hit_errors: std::sync::Arc::from([]),
            hit_events: std::sync::Arc::from([]),
            early_ms: None,
            late_ms: None,
            span_ms: (0.0, 100.0),
        };
        assert!(is_full_combo(&summary(0, 0, 0)));
        assert!(!is_full_combo(&summary(1, 0, 0)));
        assert!(!is_full_combo(&summary(0, 1, 0)));
        assert!(!is_full_combo(&summary(0, 0, 1)), "one missed (classic) tail is not a full combo");
    }

    /// A play that judged nothing (or only part of the map, after a seek) is not a full combo even
    /// with no misses: the statistics it is judged by include what the map would have given.
    #[test]
    fn a_partial_play_is_not_a_full_combo() {
        let summary = |great: u32, max_basic: u32| Summary {
            accuracy: 1.0,
            max_combo: great,
            great,
            ok: 0,
            meh: 0,
            miss: 0,
            tick_hit: 0,
            tick_miss: 0,
            tail_hit: 0,
            tail_miss: 0,
            spinner: Default::default(),
            max_basic,
            max_tick: 0,
            max_tail: 0,
            mean_error_ms: None,
            unstable_rate: None,
            total_score: 1,
            would_fail_ms: None,
            hit_errors: std::sync::Arc::from([]),
            hit_events: std::sync::Arc::from([]),
            early_ms: None,
            late_ms: None,
            span_ms: (0.0, 100.0),
        };
        assert!(!is_full_combo(&summary(0, 88)), "nothing judged (started past the map)");
        assert!(!is_full_combo(&summary(78, 88)), "the first part sought past");
        assert!(is_full_combo(&summary(88, 88)), "the whole map judged clean");
    }

    #[test]
    fn tooltip_reads_like_stable() {
        use crate::input::HitSample;
        let h = |e: f64| HitSample { time_ms: 0.0, error_ms: e, result: osu_judge::HitResult::Great };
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
            spinner: Default::default(),
            max_basic: 0,
            max_tick: 0,
            max_tail: 0,
            mean_error_ms: Some(-1.0),
            unstable_rate: Some(41.6),
            total_score: 1,
            would_fail_ms: None,
            hit_errors: errors.as_slice().into(),
            hit_events: std::sync::Arc::from([]),
            early_ms,
            late_ms,
            span_ms: (0.0, 100.0),
        };
        let l = tooltip_lines(&sm, Some((2, Some(0.5))));
        assert_eq!(&l[..3], ["Accuracy:", "Error: -3.00ms - +3.00ms avg", "Unstable Rate: 41.60"]);
        assert_eq!(l[4], "Section attempts: 2, best 50.00%");
    }

    #[test]
    fn transition_follows_the_recording() {
        // Measured on stable's recording: black from 2.94 s to 3.29 s after the last object, results full at 3.74 s
        // (fade-in 450 ms: the recorded entrance's brightness fits a 445 ms linear ramp).
        assert_eq!(black_after_end(-100.0), 0.0);
        assert_eq!(black_after_end(FADE_OUT_AT_MS), 0.0);
        assert!((black_after_end(FADE_OUT_AT_MS + 100.0) - 0.5).abs() < 1e-6);
        assert_eq!(black_after_end(FADE_OUT_AT_MS + FADE_OUT_MS), 1.0);
        assert_eq!(black_after_end(RESULTS_OPEN_MS - 1.0), 1.0);
        assert_eq!(black_after_end(RESULTS_OPEN_MS), 1.0);
        assert!((black_after_end(RESULTS_OPEN_MS + FADE_IN_MS / 2.0) - 0.5).abs() < 1e-6);
        assert_eq!(black_after_end(RESULTS_OPEN_MS + FADE_IN_MS), 0.0);
        assert_eq!(black_after_end(60_000.0), 0.0);
        assert_eq!(RESULTS_OPEN_MS, 3290.0);
        assert_eq!(FADE_IN_MS, 450.0);
        // At 2x the clock runs two map ms per real ms.
        assert_eq!(since_end_ms(11_000.0, 10_000.0, 2.0), 500.0);
    }

    #[test]
    fn fast_mode_has_no_fade_to_black_before_results() {
        // off: halfway through the fade to black the screen is half black
        assert!(black_after_end_fast(FADE_OUT_AT_MS + 100.0, false) > 0.4);
        // on: no fade at any moment, and the life curve starts fully revealed
        assert_eq!(black_after_end_fast(FADE_OUT_AT_MS + 100.0, true), 0.0);
        assert_eq!(black_after_end_fast(RESULTS_OPEN_MS, true), 0.0);
        assert_eq!(life_reveal(LIFE_REVEALED_MS), LIFE_W);
    }

    #[test]
    fn counts_of_geki_and_katu() {
        use Judgement::{Great as G, Meh, Miss, Ok};
        // Sections: [G G] [G Ok] [G Meh] [G Miss] [G]
        let kinds = [G, G, G, Ok, G, Meh, G, Miss, G];
        let nc = [true, false, true, false, true, false, true, false, true];
        assert_eq!(geki_katu(&kinds, &nc), (2, 1));
        assert_eq!(geki_katu(&[], &[]), (0, 0));
        // No new-combo flag at all: the whole map is one section.
        assert_eq!(geki_katu(&[G, Ok], &[true, false]), (0, 1));
    }

    #[test]
    fn glyph_cells_and_life_maths() {
        assert_eq!(glyph_cells(&[25.0, 15.0], 0.0, 2.0), vec![0.0, 50.0, 80.0]);
        assert_eq!(glyph_cells(&[25.0, 15.0], 5.0, 2.0), vec![0.0, 40.0, 60.0]);
        assert_eq!(life_y(1.0), LIFE_TOP);
        assert_eq!(life_y(0.0), LIFE_TOP + LIFE_DROP);
        assert_eq!(life_y(2.0), LIFE_TOP);
        assert!((life_reveal(100.0) - 26.0).abs() < 0.01, "25 px at 0.1 s into the screen, as recorded");
        assert_eq!(life_reveal(60_000.0), LIFE_W);
        assert_eq!(back_frame(BACK_PHASE_MS, 59), 0);
        assert_eq!(back_frame(BACK_PHASE_MS + 1000.0, 59), 0);
        assert!(back_frame(0.0, 59) < 59);
        assert_eq!(back_frame(5.0, 0), 0);
    }

    #[test]
    fn played_on_reads_like_stable() {
        assert_eq!(played_on_text(2026, 12, 4, 22, 27, 44), "12/4/2026 10:27:44 PM");
        assert_eq!(played_on_text(2026, 1, 9, 0, 5, 3), "1/9/2026 12:05:03 AM");
        assert_eq!(played_on_text(2026, 1, 9, 12, 0, 0), "1/9/2026 12:00:00 PM");
    }

    #[test]
    fn retry_button_sits_at_the_right_edge() {
        let v = View::new(1920.0, 1080.0);
        let r = retry_rect(&v);
        assert!(r.contains(1870.0, 810.0) && !r.contains(1870.0, 944.0) && !r.contains(1000.0, 810.0));
        assert!(r.x + r.w <= 1920.0);
    }

    #[test]
    fn buttons_hit_where_drawn() {
        let v = View::new(1920.0, 1080.0);
        assert_eq!(hit_choice(&v, PauseKind::Pause, 900.0, 300.0), Some(0));
        assert_eq!(hit_choice(&v, PauseKind::Fail, 900.0, 560.0), Some(0));
        assert_eq!(hit_choice(&v, PauseKind::Fail, 900.0, 300.0), None);
    }
}
