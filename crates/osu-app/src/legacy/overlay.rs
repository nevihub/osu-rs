//! The legacy HUD's side pieces: the key overlay (counts of K1, K2, M1, M2), the mod icons under the score, and the
//! scoreboard on the left (Tab). Their state and layout are plain functions with tests; the drawing is at the end.
//!
//! The key overlay is lazer's `LegacyKeyCounterDisplay` / `LegacyKeyCounter`; the mod icons and the scoreboard are
//! measured on the user's stable recording (lazer has no legacy position for the in-play mod display, and its legacy
//! leaderboard is lazer's own list design).

use super::hud::Units;
use super::Legacy;
use crate::anim::out_quad;
use crate::hud::{HudData, HudInfo};
use crate::input::InputFrame;
use crate::textbuf::TextBuf;
use osu_render::{Align, Blend, Color, Scene};
use std::fmt::Write;

// ---------------------------------------------------------------------------------------------------------------
// key overlay
// ---------------------------------------------------------------------------------------------------------------

/// The four keys, in lazer's order (`OsuInputManager` key counters): two keyboard keys, two mouse buttons.
pub const KEY_NAMES: [&str; 4] = ["K1", "K2", "M1", "M2"];
/// lazer: LegacyKeyCounter.transition_duration.
const KEY_TRANSITION_MS: f64 = 160.0;
/// lazer: the pressed key's container scale.
const KEY_PRESSED_SCALE: f32 = 0.8;

/// lazer: LegacyCursor.Expand / Contract as `OsuCursorContainer` calls them: every press of a button action
/// (`LeftButton` is K1 or M1, `RightButton` K2 or M2) calls `Expand` (`ScaleTo(1)`, then `ScaleTo(1.3, 100, Out)`, so a
/// press with the other button held starts over) and a release calls `Contract` (`ScaleTo(1, 100, Out)`) once no button
/// is down. The transforms start at the time of the input, so it is noted per pass, not per drawn frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CursorExpand {
    /// Map time of the last change and the scale then.
    t0: f64,
    from: f32,
    buttons: [bool; 2],
}

impl CursorExpand {
    const fn new() -> Self {
        Self { t0: f64::NEG_INFINITY, from: 1.0, buttons: [false; 2] }
    }

    fn target(&self) -> f32 {
        if self.buttons[0] || self.buttons[1] { CURSOR_PRESSED_SCALE } else { 1.0 }
    }

    /// The scale at `t`.
    pub fn scale(&self, t: f64) -> f32 {
        if t < self.t0 {
            return self.target();
        }
        self.from + (self.target() - self.from) * out_quad(((t - self.t0) / CURSOR_EXPAND_MS).clamp(0.0, 1.0)) as f32
    }

    fn observe(&mut self, now: [bool; 2], t: f64) {
        if t < self.t0 {
            // time went back (a seek or a restart): stand where the buttons say
            *self = Self { t0: f64::NEG_INFINITY, from: if now[0] || now[1] { CURSOR_PRESSED_SCALE } else { 1.0 }, buttons: now };
            return;
        }
        let pressed = (now[0] && !self.buttons[0]) || (now[1] && !self.buttons[1]);
        let released_all = (self.buttons[0] || self.buttons[1]) && !now[0] && !now[1];
        if pressed {
            *self = Self { t0: t, from: 1.0, buttons: now };
        } else if released_all {
            *self = Self { t0: t, from: self.scale(t), buttons: now };
        } else {
            self.buttons = now;
        }
    }
}

/// lazer: LegacyCursor `pressed_scale`.
const CURSOR_PRESSED_SCALE: f32 = 1.3;
/// lazer: LegacyCursor.Expand / Contract duration.
const CURSOR_EXPAND_MS: f64 = 100.0;

/// How many times each key was pressed this play, whether it is down, and the little animation state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyOverlay {
    pub down: [bool; 4],
    pub count: [u32; 4],
    /// Map time of the last press or release of each key, and the scale it started the transition from.
    changed: [f64; 4],
    from: [f32; 4],
    /// Map time of the first press (the name text gives way to the count, 160 ms).
    first: [f64; 4],
    /// The cursor's expand state, which follows the same inputs.
    pub cursor: CursorExpand,
}

impl Default for KeyOverlay {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyOverlay {
    pub const fn new() -> Self {
        Self { down: [false; 4], count: [0; 4], changed: [f64::NEG_INFINITY; 4], from: [1.0; 4], first: [f64::NEG_INFINITY; 4], cursor: CursorExpand::new() }
    }

    /// A new play: counts back to 0. Keys held right now are held, not pressed.
    pub fn reset(&mut self, input: &InputFrame) {
        *self = Self::new();
        self.down = Self::pressed(input);
        self.cursor.buttons = [self.down[0] || self.down[2], self.down[1] || self.down[3]];
        self.cursor.from = self.cursor.target();
    }

    fn pressed(input: &InputFrame) -> [bool; 4] {
        [input.z, input.x, input.mouse_left, input.mouse_right]
    }

    /// The input as it is at map time `t`: a key that went down since the last call counts one press.
    /// lazer: KeyCounter.Activate counts each press (`CountPresses`).
    pub fn observe(&mut self, input: &InputFrame, t: f64) {
        self.observe_counting(input, t, true);
    }

    /// `observe` with lazer's `InputTrigger.IsCounting`: while it is false (break time) a press moves the key but adds nothing to its count.
    // lazer: osu.Game/Screens/Play/HUD/InputTrigger.cs InputTrigger.Activate, Player.onBreakTimeChanged (`IsCounting = !IsBreakTime`)
    pub fn observe_counting(&mut self, input: &InputFrame, t: f64, counting: bool) {
        let now = Self::pressed(input);
        self.cursor.observe([now[0] || now[2], now[1] || now[3]], t);
        #[allow(clippy::needless_range_loop)]
        for i in 0..4 {
            if now[i] == self.down[i] {
                continue;
            }
            self.from[i] = self.scale(i, t);
            self.changed[i] = t;
            self.down[i] = now[i];
            if now[i] {
                if counting {
                    self.count[i] += 1;
                }
                if self.first[i] == f64::NEG_INFINITY {
                    self.first[i] = t;
                }
            }
        }
    }

    /// The scale of key `i` at `t`: 1 to 0.8 while pressed, back to 1 on release, each over 160 ms (Easing.Out).
    pub fn scale(&self, i: usize, t: f64) -> f32 {
        let target = if self.down[i] { KEY_PRESSED_SCALE } else { 1.0 };
        let k = ((t - self.changed[i]) / KEY_TRANSITION_MS).clamp(0.0, 1.0);
        let k = if self.changed[i] == f64::NEG_INFINITY { 1.0 } else { out_quad(k) as f32 };
        self.from[i] + (target - self.from[i]) * k
    }

    /// How much of the count (rather than the key's name) shows: 0 before the first press, 1 after 160 ms.
    pub fn count_alpha(&self, i: usize, t: f64) -> f32 {
        if self.first[i] == f64::NEG_INFINITY || t < self.first[i] {
            return 0.0;
        }
        out_quad(((t - self.first[i]) / KEY_TRANSITION_MS).clamp(0.0, 1.0)) as f32
    }
}

/// Where the key overlay's pieces sit, in units, for a screen `uw` x `uh` units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyLayout {
    /// Top left of the background before it is turned a quarter turn, i.e. its pivot.
    pub bg_pivot: [f32; 2],
    /// Centres of the four keys.
    pub keys: [[f32; 2]; 4],
}

/// lazer: OsuLegacySkinTransformer puts the display at `CentreRight`, origin `TopRight`, offset (0, -40) * 1.6;
/// LegacyKeyCounterDisplay puts the key flow at the top right, `Y = 7.35`, 46 units a key, spacing 1.2.
pub fn key_layout(uw: f32, uh: f32) -> KeyLayout {
    let top = uh / 2.0 - 40.0 * 1.6;
    let mut keys = [[0.0; 2]; 4];
    for (i, k) in keys.iter_mut().enumerate() {
        *k = [uw - 23.0, top + 7.35 + 23.0 + i as f32 * (46.0 + 1.2)];
    }
    // The background: anchor top right, origin top left, X = 1.
    KeyLayout { bg_pivot: [uw + 1.0, top], keys }
}

/// The centre and the (unrotated) size of the background after lazer's quarter turn about its top left corner and
/// the horizontal 1.05 stretch: it hangs down from the pivot and reaches left by its height.
pub fn key_background(pivot: [f32; 2], size: [f32; 2]) -> ([f32; 2], [f32; 2]) {
    let w = size[0] * 1.05;
    ([pivot[0] - size[1] / 2.0, pivot[1] + w / 2.0], [w, size[1]])
}

// ---------------------------------------------------------------------------------------------------------------
// mod icons
// ---------------------------------------------------------------------------------------------------------------

/// The skin picture of a mod code (`selection-mod-*`), for the mods this client has.
pub fn mod_picture(code: &str) -> Option<&'static str> {
    Some(match code {
        "AT" => "selection-mod-autoplay",
        "NF" => "selection-mod-nofail",
        "EZ" => "selection-mod-easy",
        "HT" => "selection-mod-halftime",
        "HR" => "selection-mod-hardrock",
        "DT" => "selection-mod-doubletime",
        "HD" => "selection-mod-hidden",
        _ => return None,
    })
}

/// Every mod code that has a picture.
pub const MOD_CODES: [&str; 7] = ["AT", "NF", "EZ", "HT", "HR", "DT", "HD"];

/// The mods in play, as codes, at most eight.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ModList {
    codes: [&'static str; 8],
    n: usize,
}

impl ModList {
    pub fn push(&mut self, code: &'static str) {
        if self.n < self.codes.len() {
            self.codes[self.n] = code;
            self.n += 1;
        }
    }
    pub fn as_slice(&self) -> &[&'static str] {
        &self.codes[..self.n]
    }
}

/// Centre of the first (rightmost) mod icon and the step to the next, in units, for a screen `uw` units wide.
/// // stable: measured on the PADORU recording at 1080p (icon centre 68 px from the right, 212 px down); the step to
/// further icons is a guess (a quarter of an icon's width, overlapping, leftwards).
pub fn mod_slot(uw: f32, index: usize, icon_w: f32) -> [f32; 2] {
    const FIRST_FROM_RIGHT: f32 = 48.4;
    const Y: f32 = 150.8;
    [uw - FIRST_FROM_RIGHT - index as f32 * icon_w * 0.75, Y]
}

// ---------------------------------------------------------------------------------------------------------------
// the scoreboard (Tab)
// ---------------------------------------------------------------------------------------------------------------

/// One line of the scoreboard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoardRow {
    /// 1 is the best.
    pub rank: usize,
    pub score: u64,
    pub combo: u32,
    /// The play that is going on.
    pub live: bool,
}

/// Most lines shown.
pub const BOARD_MAX_ROWS: usize = 8;

/// The lines of the scoreboard (no heap: it is built every frame).
#[derive(Clone, Copy, Debug)]
pub struct Board {
    rows: [BoardRow; BOARD_MAX_ROWS],
    n: usize,
}

impl Board {
    pub fn as_slice(&self) -> &[BoardRow] {
        &self.rows[..self.n]
    }
}

/// The scoreboard of a play: the saved scores of the map, best first, with the live play put in its place by score;
/// a saved score at least as high stays above the live one. At most `max_rows` lines (and `BOARD_MAX_ROWS`); when the
/// live play ranks lower than that it takes the last line, so the player always sees themselves. No saved score: no
/// scoreboard.
pub fn board_rows(saved_best_first: &[(u64, u32)], live: (u64, u32), max_rows: usize) -> Board {
    let blank = BoardRow { rank: 0, score: 0, combo: 0, live: false };
    let mut b = Board { rows: [blank; BOARD_MAX_ROWS], n: 0 };
    let max = max_rows.min(BOARD_MAX_ROWS);
    if saved_best_first.is_empty() || max == 0 {
        return b;
    }
    let saved = saved_best_first;
    let above = saved.iter().take_while(|r| r.0 >= live.0).count();
    let live_row = BoardRow { rank: above + 1, score: live.0, combo: live.1, live: true };
    let at = |p: usize| -> BoardRow {
        match p.cmp(&above) {
            std::cmp::Ordering::Less => BoardRow { rank: p + 1, score: saved[p].0, combo: saved[p].1, live: false },
            std::cmp::Ordering::Equal => live_row,
            std::cmp::Ordering::Greater => BoardRow { rank: p + 1, score: saved[p - 1].0, combo: saved[p - 1].1, live: false },
        }
    };
    let total = saved.len() + 1;
    if above < max || total <= max {
        for (p, row) in b.rows.iter_mut().enumerate().take(total.min(max)) {
            *row = at(p);
        }
        b.n = total.min(max);
    } else {
        for (p, row) in b.rows.iter_mut().enumerate().take(max - 1) {
            *row = at(p);
        }
        b.rows[max - 1] = live_row;
        b.n = max;
    }
    b
}

/// `1234567` as `1,234,567`, written into `out`.
pub fn thousands(n: u64, out: &mut impl crate::textbuf::Sink) {
    out.clear();
    let mut digits = [0u8; 20];
    let mut len = 0;
    let mut m = n;
    loop {
        digits[len] = b'0' + (m % 10) as u8;
        len += 1;
        m /= 10;
        if m == 0 {
            break;
        }
    }
    for i in (0..len).rev() {
        let _ = out.write_char(digits[i] as char);
        if i > 0 && i % 3 == 0 {
            let _ = out.write_char(',');
        }
    }
}

/// Layout of the scoreboard in 1080p pixels (scaled by the window height / 1080), read from the recording.
pub const BOARD_WIDTH: f32 = 200.0;
pub const BOARD_ROW_H: f32 = 80.0;
/// The middle of the whole board, 8 px above the screen's middle.
pub const BOARD_MIDDLE: f32 = 532.0;

/// Top of the first line, in 1080p pixels.
pub fn board_top(rows: usize) -> f32 {
    BOARD_MIDDLE - BOARD_ROW_H * rows as f32 / 2.0
}

// ---------------------------------------------------------------------------------------------------------------
// drawing
// ---------------------------------------------------------------------------------------------------------------

const WHITE: Color = [1.0; 4];
/// lazer: LegacyKeyCounterDisplay's active colours: the two keyboard keys, the two mouse buttons.
const ACTIVE_TOP: Color = [1.0, 222.0 / 255.0, 0.0, 1.0];
const ACTIVE_BOTTOM: Color = [248.0 / 255.0, 0.0, 158.0 / 255.0, 1.0];

/// Draws `s` in Aller (stable's text face) at `base` pixels per em, `scale` window px per base px, vertically
/// centred on window y `cy`; falls back to the renderer's own font when the Aller files are not installed.
#[allow(clippy::too_many_arguments)]
fn text_mid(scene: &mut Scene, x: f32, cy: f32, base: f32, scale: f32, color: Color, align: Align, bold: bool, s: &str) {
    match crate::ui_assets::aller() {
        Some(a) => {
            let f = a.font(if bold { crate::ui_assets::W::Bold } else { crate::ui_assets::W::Regular });
            scene.stable_text(f, base.round().max(1.0) as u16, scale, [x, cy + 0.365 * base * scale], color, align, s);
        }
        None => scene.text([x, cy - base * scale * 0.57], base * scale, color, align, s),
    }
}

impl Legacy {
    /// lazer: LegacyKeyCounterDisplay. Each key is its picture (tinted while down, scaled to 0.8), with the key's
    /// name on it until the first press and the count after.
    pub(super) fn key_overlay(&self, scene: &mut Units, uw: f32, uh: f32, h: &HudInfo) {
        let (Some(bg), Some(key)) = (&self.hud.key_bg, &self.hud.key) else { return };
        let lay = key_layout(uw, uh);
        let (c, size) = key_background(lay.bg_pivot, bg.size);
        let u = scene.u;
        bg.draw(scene.scene, [c[0] * u, c[1] * u], [size[0] / bg.size[0] * u, size[1] / bg.size[1] * u], std::f32::consts::FRAC_PI_2, WHITE, Blend::Alpha);
        let k = &h.keys;
        let text = self.hud.key_text;
        #[allow(clippy::needless_range_loop)]
        for i in 0..4 {
            let s = k.scale(i, h.time_ms);
            let tint = if !k.down[i] {
                WHITE
            } else if i < 2 {
                ACTIVE_TOP
            } else {
                ACTIVE_BOTTOM
            };
            scene.img(key, lay.keys[i], s, tint, Blend::Alpha);
            let a = k.count_alpha(i, h.time_ms);
            let c = lay.keys[i];
            // The name fades out as the count fades in; both are inside the scaled container.
            if a < 1.0 {
                text_mid(scene.scene, c[0] * u, c[1] * u, 16.0 * s, u, [text[0], text[1], text[2], text[3] * (1.0 - a)], Align::Center, false, KEY_NAMES[i]);
            }
            if a > 0.0 {
                let mut n = TextBuf::<12>::new();
                let _ = write!(n, "{}", k.count[i]);
                let col = [text[0], text[1], text[2], text[3] * a];
                match &self.hud.key_count {
                    Some(f) => scene.sprite_text(f, c, [0.5, 0.5], s, col, Blend::Alpha, n.as_str()),
                    // shortcut: the skin has no `scoreentry` digits: Aller bold at the size stable's count digits have.
                    None => text_mid(scene.scene, c[0] * u, c[1] * u, 12.0 * s, u, col, Align::Center, true, n.as_str()),
                }
            }
        }
    }

    /// The mod icons under the score, rightmost first.
    pub(super) fn mod_icons(&self, scene: &mut Units, uw: f32, h: &HudInfo) {
        for (n, code) in h.mods.as_slice().iter().enumerate() {
            let Some((_, img)) = self.hud.mod_icons.iter().find(|(c, _)| c == code) else { continue };
            let at = mod_slot(uw, n, img.size[0]);
            scene.img(img, at, 1.0, WHITE, Blend::Alpha);
        }
    }

    /// The scoreboard of the map's saved scores with the live play (Tab), at the left, as stable shows it.
    pub(super) fn scoreboard(&self, scene: &mut Scene, h: &HudInfo, d: &HudData) {
        let Some(saved) = &h.board else { return };
        let board = board_rows(saved, (d.stats.score, d.stats.combo), BOARD_MAX_ROWS);
        let rows = board.as_slice();
        if rows.is_empty() {
            return;
        }
        let k = h.window[1] / 1080.0;
        let top = board_top(rows.len());
        for (i, r) in rows.iter().enumerate() {
            let y = (top + BOARD_ROW_H * i as f32) * k;
            let bg = if r.live { [1.0, 1.0, 1.0, 0.052] } else { [0.15, 0.55, 0.75, 0.07] };
            scene.rect([0.0, y], [BOARD_WIDTH * k, BOARD_ROW_H * k], bg);
            scene.rect([0.0, y], [BOARD_WIDTH * k, k.max(1.0)], [1.0, 1.0, 1.0, 0.03]);
            let mut rank = TextBuf::<8>::new();
            let _ = write!(rank, "{}", r.rank);
            text_mid(scene, 167.0 * k, y + 28.0 * k, 37.0, k, [1.0, 1.0, 1.0, 0.11], Align::Center, false, rank.as_str());
            if r.live {
                text_mid(scene, 5.0 * k, y + 21.0 * k, 26.0, k, [0.93, 0.93, 0.93, 1.0], Align::Left, false, "osu!");
            }
            let mut score = TextBuf::<24>::new();
            thousands(r.score, &mut score);
            text_mid(scene, 6.0 * k, y + 60.0 * k, 21.0, k, [0.82, 0.82, 0.82, 1.0], Align::Left, false, score.as_str());
            let mut combo = TextBuf::<16>::new();
            let _ = write!(combo, "{}x", r.combo);
            text_mid(scene, 187.0 * k, y + 60.0 * k, 21.0, k, [0.42, 0.78, 0.8, 1.0], Align::Right, false, combo.as_str());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(z: bool, x: bool, l: bool, r: bool) -> InputFrame {
        InputFrame { z, x, mouse_left: l, mouse_right: r, ..Default::default() }
    }

    #[test]
    fn the_cursor_expands_from_the_time_of_the_press_and_starts_over_on_a_second_button() {
        let mut k = KeyOverlay::new();
        assert_eq!(k.cursor.scale(0.0), 1.0);
        k.observe(&input(true, false, false, false), 1000.0);
        assert_eq!(k.cursor.scale(1000.0), 1.0);
        assert!((k.cursor.scale(1100.0) - 1.3).abs() < 1e-6);
        // 50 ms in: 1 + 0.3 * (1 - 0.5^2)
        assert!((k.cursor.scale(1050.0) - 1.225).abs() < 1e-5);
        // the other button goes down while the first is held: Expand again, from 1
        k.observe(&input(true, true, false, false), 1200.0);
        assert_eq!(k.cursor.scale(1200.0), 1.0);
        // letting go of one keeps it expanded
        k.observe(&input(false, true, false, false), 1400.0);
        assert!((k.cursor.scale(1400.0) - 1.3).abs() < 1e-6);
        // the mouse button is the same action as the key: pressing it is a new press of the left button
        k.observe(&input(false, true, true, false), 1450.0);
        assert_eq!(k.cursor.scale(1450.0), 1.0);
        assert!((k.cursor.scale(1500.0) - 1.225).abs() < 1e-5);
        // both gone: contract from where it stood
        k.observe(&input(false, false, false, false), 1500.0);
        assert!((k.cursor.scale(1550.0) - 1.05625).abs() < 1e-4);
        assert_eq!(k.cursor.scale(1700.0), 1.0);
    }

    #[test]
    fn a_press_counts_once_however_long_it_is_held() {
        let mut k = KeyOverlay::new();
        k.observe(&input(true, false, false, false), 100.0);
        k.observe(&input(true, false, false, false), 120.0);
        k.observe(&input(false, false, false, false), 150.0);
        k.observe(&input(true, true, false, false), 200.0);
        assert_eq!(k.count, [2, 1, 0, 0]);
        assert_eq!(k.down, [true, true, false, false]);
    }

    #[test]
    fn a_press_in_break_time_moves_the_key_but_is_not_counted() {
        // lazer: InputTrigger.Activate adds to the count only while `IsCounting`; the key still goes down (and up)
        let mut k = KeyOverlay::new();
        k.observe_counting(&input(true, false, false, false), 100.0, false);
        assert_eq!(k.count, [0, 0, 0, 0]);
        assert_eq!(k.down, [true, false, false, false]);
        k.observe_counting(&input(false, false, false, false), 150.0, false);
        k.observe_counting(&input(true, false, false, false), 200.0, true);
        assert_eq!(k.count, [1, 0, 0, 0]);
    }

    #[test]
    fn a_reset_forgets_the_counts_and_takes_held_keys_as_held() {
        let mut k = KeyOverlay::new();
        k.observe(&input(true, true, false, false), 10.0);
        k.reset(&input(true, false, false, false));
        assert_eq!(k.count, [0; 4]);
        k.observe(&input(true, false, false, false), 20.0);
        assert_eq!(k.count, [0; 4], "still held, not a press");
        k.observe(&input(false, false, false, false), 30.0);
        k.observe(&input(true, false, false, false), 40.0);
        assert_eq!(k.count[0], 1);
    }

    #[test]
    fn a_key_shrinks_to_point_eight_in_160_ms_and_grows_back() {
        let mut k = KeyOverlay::new();
        assert_eq!(k.scale(0, 0.0), 1.0);
        k.observe(&input(true, false, false, false), 1000.0);
        assert!((k.scale(0, 1000.0) - 1.0).abs() < 1e-6);
        assert!((k.scale(0, 1160.0) - 0.8).abs() < 1e-6);
        // Let go half way: the scale grows back from where it was.
        k.observe(&input(false, false, false, false), 1080.0);
        let mid = k.scale(0, 1080.0);
        assert!(mid > 0.8 && mid < 1.0, "{mid}");
        assert!((k.scale(0, 1240.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn the_count_replaces_the_name_after_the_first_press() {
        let mut k = KeyOverlay::new();
        assert_eq!(k.count_alpha(2, 5.0), 0.0);
        k.observe(&input(false, false, true, false), 500.0);
        assert_eq!(k.count_alpha(2, 500.0), 0.0);
        assert_eq!(k.count_alpha(2, 700.0), 1.0);
        assert_eq!(k.count_alpha(0, 700.0), 0.0);
    }

    #[test]
    fn the_keys_sit_where_the_recording_has_them() {
        // 1080p: 1.40625 px per unit; the recording has the first key's centre at y 492 and the pitch 66.7 px.
        let u = crate::legacy::hud::hud_scale(1920.0, 1080.0);
        let l = key_layout(1920.0 / u, 1080.0 / u);
        assert!((l.keys[0][1] * u - 492.7).abs() < 1.0, "{}", l.keys[0][1] * u);
        assert!(((l.keys[1][1] - l.keys[0][1]) * u - 66.4).abs() < 1.0);
        assert!((l.keys[0][0] * u - (1920.0 - 23.0 * u)).abs() < 0.01);
        // The background's top is at y 450 px.
        assert!((l.bg_pivot[1] * u - 450.0).abs() < 0.5);
    }

    #[test]
    fn the_background_hangs_down_and_left_of_its_pivot() {
        let (c, size) = key_background([1000.0, 100.0], [193.0, 90.0]);
        assert!((size[0] - 193.0 * 1.05).abs() < 1e-3);
        assert!((c[0] - (1000.0 - 45.0)).abs() < 1e-3);
        assert!((c[1] - (100.0 + 193.0 * 1.05 / 2.0)).abs() < 1e-3);
    }

    #[test]
    fn mods_have_pictures_and_the_list_caps_at_eight() {
        assert_eq!(mod_picture("AT"), Some("selection-mod-autoplay"));
        assert_eq!(mod_picture("XX"), None);
        for c in MOD_CODES {
            assert!(mod_picture(c).is_some());
        }
        let mut m = ModList::default();
        for _ in 0..12 {
            m.push("HD");
        }
        assert_eq!(m.as_slice().len(), 8);
    }

    fn th(n: u64) -> String {
        let mut b = TextBuf::<24>::new();
        thousands(n, &mut b);
        b.as_str().to_string()
    }

    #[test]
    fn the_live_play_takes_its_place_by_score() {
        let saved = [(300, 50), (200, 30), (100, 20)];
        let b = board_rows(&saved, (250, 40), 8);
        let r = b.as_slice();
        let order: Vec<(u64, bool)> = r.iter().map(|x| (x.score, x.live)).collect();
        assert_eq!(order, [(300, false), (250, true), (200, false), (100, false)]);
        let ranks: Vec<usize> = r.iter().map(|x| x.rank).collect();
        assert_eq!(ranks, [1, 2, 3, 4]);
        assert_eq!(r[1].combo, 40);
    }

    #[test]
    fn an_equal_saved_score_stays_above_the_live_play() {
        let b = board_rows(&[(200, 30)], (200, 10), 8);
        let r = b.as_slice();
        assert!(!r[0].live && r[1].live);
        assert_eq!((r[0].rank, r[1].rank), (1, 2));
    }

    #[test]
    fn the_live_play_leads_with_no_better_score() {
        let b = board_rows(&[(200, 30)], (0, 0), 8);
        assert!(!b.as_slice()[0].live);
        let b = board_rows(&[(200, 30)], (900, 5), 8);
        assert!(b.as_slice()[0].live && b.as_slice()[0].rank == 1);
    }

    #[test]
    fn the_live_play_is_always_listed_even_when_it_ranks_low() {
        let saved: Vec<(u64, u32)> = (1..=20).map(|i| (1000 - i, 5)).collect();
        let b = board_rows(&saved, (10, 1), 8);
        let r = b.as_slice();
        assert_eq!(r.len(), 8);
        assert!(r[7].live);
        assert_eq!(r[7].rank, 21);
        assert_eq!(r[0].rank, 1);
        assert!(r[..7].iter().all(|x| !x.live));
        // A play that ranks inside the list is not moved.
        let b = board_rows(&saved, (995, 1), 8);
        let r = b.as_slice();
        assert_eq!(r.len(), 8);
        assert_eq!(r.iter().find(|x| x.live).map(|x| x.rank), Some(6));
        assert_eq!(r[6].rank, 7);
    }

    #[test]
    fn no_saved_score_means_no_board() {
        assert!(board_rows(&[], (5, 1), 8).as_slice().is_empty());
    }

    #[test]
    fn scores_get_thousands_separators() {
        assert_eq!(th(0), "0");
        assert_eq!(th(999), "999");
        assert_eq!(th(1000), "1,000");
        assert_eq!(th(8496), "8,496");
        assert_eq!(th(178194), "178,194");
        assert_eq!(th(1_234_567), "1,234,567");
    }

    #[test]
    fn the_board_is_centred_near_the_middle_of_the_screen() {
        assert_eq!(board_top(2), 452.0);
        assert_eq!(board_top(1), 492.0);
    }
}
