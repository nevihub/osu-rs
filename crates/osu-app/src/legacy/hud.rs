//! The legacy HUD in window pixels, laid out as lazer's default legacy layout does
//! (`LegacySkin.GetDrawableComponent` for `MainHUDComponents`, with and without a ruleset): score counter and
//! accuracy counter at the top right, the song progress circle left of the accuracy, the combo counter at the
//! bottom left, the health display at the top left, the bar hit error meter at the bottom centre.

use super::{Anim, Img, Legacy};
use crate::anim::{out_quad, progress};
use crate::hud::{HudData, HudInfo};
use crate::input::HudStats;
use crate::skin::Judgement;
use osu_render::{Blend, Color, Scene, SpriteFont};
use crate::textbuf::TextBuf;
use std::cell::Cell;
use std::fmt::Write;

/// lazer: LegacyHealthDisplay's pieces.
#[derive(Clone, Debug)]
pub struct HealthSet {
    pub bg: Img,
    pub fill: Option<Anim>,
    pub marker: Option<Img>,
    pub danger: Option<Img>,
    pub danger2: Option<Img>,
    pub new_style: bool,
}

/// The HUD pictures and the little state its animations need.
pub struct HudSet {
    pub combo: Option<SpriteFont>,
    pub score: Option<SpriteFont>,
    /// The score font with glyphs as wide as their pictures: the spinner's texts.
    pub spinner_score: Option<SpriteFont>,
    pub health: Option<HealthSet>,
    /// lazer: LegacyKeyCounterDisplay's `inputoverlay-background` and LegacyKeyCounter's `inputoverlay-key`.
    pub key_bg: Option<Img>,
    pub key: Option<Img>,
    /// `[Colours] InputOverlayText` (black when the skin has none).
    pub key_text: Color,
    /// The `scoreentry` font the key counts are set in.
    pub key_count: Option<SpriteFont>,
    /// The `selection-mod-*` pictures by mod code.
    pub mod_icons: Vec<(&'static str, Img)>,
    /// Combo seen last frame: `(combo, map time it changed, combo before)`.
    combo_state: Cell<(u32, f64, u32)>,
    /// The score roll and the health fill.
    pub anim: crate::hud_anim::HudState,
}

impl HudSet {
    pub fn new(combo: Option<SpriteFont>, score: Option<SpriteFont>, health: Option<HealthSet>) -> Self {
        Self { combo, score, spinner_score: None, health, key_bg: None, key: None, key_text: [0.0, 0.0, 0.0, 1.0], key_count: None, mod_icons: Vec::new(), combo_state: Cell::new((0, f64::NEG_INFINITY, 0)), anim: Default::default() }
    }
}

const WHITE: Color = [1.0; 4];

/// The legacy score counter's digit count: stable writes the score with 8 digits, leading zeros kept.
pub const LEGACY_SCORE_DIGITS: usize = 8;

/// Stable's accuracy text: units from the right edge and below the score text.
const ACC_RIGHT_MARGIN: f32 = 9.2;
const ACC_TOP_MARGIN: f32 = 5.4;
/// The pie's gap to the accuracy text (lazer says 18; stable's frame shows 8 beside the glyph bearings).
const PIE_GAP: f32 = 8.0;

/// lazer: LegacySkin.STABLE_MAGIC_SCALE_FACTOR.
const MAGIC: f32 = 1.6;
pub(crate) const METER_HEIGHT:f32=3.0*MAGIC*4.0;

/// A filled pie from `start` (radians, 0 = +x, clockwise on screen) over `sweep`: one renderer pie shape.
fn pie(scene: &mut Units, c: [f32; 2], r: f32, start: f32, sweep: f32, color: Color) {
    if sweep.abs() < 1e-4 {
        return;
    }
    scene.scene.pie(scene.v(c), r * scene.u, start + sweep / 2.0, (sweep.abs() / 2.0).min(std::f32::consts::PI), color, Blend::Alpha);
}

/// Window pixels per lazer UI unit for the HUD.
/// lazer: the HUD (`HUDOverlay`, built in `Player.createOverlayComponents`) sits under `OsuGame`'s ScalingContainers,
/// whose `ScalingDrawSizePreservingFillContainer` is a `DrawSizePreservingFillContainer` with `TargetDrawSize`
/// 1024 x 768 and the default strategy `Minimum`: scale = min(w / 1024, h / 768)
/// (osu-framework DrawSizePreservingFillContainer.cs Update, `case Minimum`; OsuGame.cs `ScalingContainerTargetDrawSize`).
/// STRONG. The user's `UIScale` multiplies it in those containers (ScalingContainer.cs, applyUIScale): `osu_lazer::ui_scale`.
pub fn hud_scale(w: f32, h: f32) -> f32 {
    (w / 1024.0).min(h / 768.0).max(0.01) * osu_lazer::ui_scale::current()
}

/// A scene seen in lazer UI units: everything given to it is multiplied by `u` (window pixels per unit).
pub(super) struct Units<'a> {
    pub(super) scene: &'a mut Scene,
    pub(super) u: f32,
}

impl Units<'_> {
    pub(super) fn v(&self, p: [f32; 2]) -> [f32; 2] {
        [p[0] * self.u, p[1] * self.u]
    }
    fn rect(&mut self, pos: [f32; 2], size: [f32; 2], color: Color) {
        self.scene.rect(self.v(pos), self.v(size), color);
    }
    fn disc(&mut self, c: [f32; 2], r: f32, top: Color, bottom: Color, blend: Blend) {
        self.scene.disc(self.v(c), r * self.u, top, bottom, blend);
    }
    #[allow(clippy::too_many_arguments)]
    fn ring(&mut self, c: [f32; 2], r: f32, thick: f32, top: Color, bottom: Color, fill: f32, blend: Blend) {
        self.scene.ring(self.v(c), r * self.u, thick * self.u, top, bottom, fill, blend);
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn sprite_text(&mut self, font: &SpriteFont, pos: [f32; 2], anchor: [f32; 2], scale: f32, color: Color, blend: Blend, s: &str) {
        self.scene.sprite_text(font, self.v(pos), anchor, scale * self.u, color, blend, s);
    }
    fn sprite(&mut self, id: osu_render::SpriteId, src: [f32; 4], center: [f32; 2], size: [f32; 2], color: Color) {
        self.scene.sprite(id, src, self.v(center), self.v(size), 0.0, color, Blend::Alpha);
    }
    pub(super) fn img(&mut self, img: &Img, center: [f32; 2], k: f32, color: Color, blend: Blend) {
        img.draw_k(self.scene, self.v(center), k * self.u, 0.0, color, blend);
    }
}

impl Legacy {
    /// Draws the legacy HUD pieces (not the debug read-out or the result panel).
    pub fn draw_hud(&self, scene: &mut Scene, h: &HudInfo, d: &HudData) {
        let (w, hh) = (h.window[0], h.window[1]);
        // The HUD is laid out in units; the window is `w / u` by `hh / u` of them (anchors at its edges).
        let u = hud_scale(w, hh);
        let mut s = Units { scene, u };
        let (uw, uh) = (w / u, hh / u);
        self.health_display(&mut s, h.time_ms, &d.stats);
        let score_bottom = self.score_counter(&mut s, uw, h.time_ms, d.stats.display_score);
        let acc_box = self.accuracy_counter(&mut s, uw, score_bottom, d.stats.accuracy);
        self.song_progress(&mut s, acc_box, h.time_ms, d.first_hit_ms, d.last_hit_ms);
        self.combo_counter(&mut s, uh, d.stats.combo, h.time_ms);
        self.hit_error_meter(&mut s, uw, uh, d, h.time_ms);
        self.mod_icons(&mut s, uw, h);
        self.key_overlay(&mut s, uw, uh, h);
        let scene = s.scene;
        self.scoreboard(scene, h, d);
        self.practice_strip(scene, w, hh, h, d);
    }

    /// The legacy HUD has no progress bar to put the loop points on: while a loop point is set, a thin strip along the
    /// bottom of the window shows the progress of the map with them.
    /// osu-rs's own practice display (not a lazer piece; the pie above stays), drawn only while a loop point is set.
    fn practice_strip(&self, scene: &mut Scene, w: f32, h: f32, info: &HudInfo, d: &HudData) {
        let pv = &info.practice;
        if pv.loop_a.is_none() && pv.loop_b.is_none() {
            return;
        }
        let (bar_w, bar_h) = (w * 0.9, 6.0);
        let x0 = (w - bar_w) / 2.0;
        let top = h - bar_h - 26.0;
        let (first, last) = (d.first_hit_ms, d.last_hit_ms);
        let track = [0.2, 0.2, 0.2, 0.5];
        scene.rect([x0, top], [bar_w, bar_h], track);
        if last > first {
            let k = ((info.time_ms.min(last) - first) / (last - first)).clamp(0.0, 1.0) as f32;
            scene.rect([x0, top], [bar_w * k, bar_h], [0.9, 0.9, 0.9, 0.9]);
        }
        let assets = crate::skin::Assets::default();
        crate::hud::loop_markers(scene, &assets, x0, bar_w, top, bar_h, first, last, pv);
    }

    /// lazer: LegacyScoreCounter: `LegacySpriteText(Score)`, fixed width, anchored top right, scale 0.96, 10 px
    /// beside the edge. Returns the bottom of the text.
    /// // stable: 8 digits with leading zeros (seen in the PADORU recording); lazer pads to 6 (the user chose stable's look).
    fn score_counter(&self, scene: &mut Units, w: f32, t: f64, score: u64) -> f32 {
        let Some(font) = &self.hud.score else { return 0.0 };
        // lazer: LegacyScoreCounter rolls the number over 1000 ms (Easing.Out) and ScoreCounter pads it to 6 digits.
        let shown = self.hud.anim.score.shown(t, score as i64, 1000.0);
        let mut s = TextBuf::<24>::new();
        crate::hud_anim::format_score(shown, LEGACY_SCORE_DIGITS, &mut s);
        let k = 0.96;
        scene.sprite_text(font, [w - 10.0, 0.0], [1.0, 0.0], k, WHITE, Blend::Alpha, s.as_str());
        font.measure(s.as_str())[1] * k
    }

    /// lazer: LegacyAccuracyCounter: scale 0.6 * 0.96, top right with margins 17 and 9, below the score counter.
    /// // stable: measured on the PADORU recording at 1080p, the text sits 11 px further right and 6 px higher than
    /// lazer's margins give (right margin 9.2 units, top 5.4 units).
    /// Returns `(right edge x, top y, width, height)` of the text.
    fn accuracy_counter(&self, scene: &mut Units, w: f32, score_bottom: f32, acc: f64) -> [f32; 4] {
        let Some(font) = &self.hud.score else { return [w - ACC_RIGHT_MARGIN, score_bottom + ACC_TOP_MARGIN, 0.0, 0.0] };
        let mut s = TextBuf::<24>::new();
        let _ = write!(s, "{:.2}%", (acc * 100.0).clamp(0.0, 100.0));
        let k = 0.6 * 0.96;
        let (right, top) = (w - ACC_RIGHT_MARGIN, score_bottom + ACC_TOP_MARGIN);
        scene.sprite_text(font, [right, top], [1.0, 0.0], k, WHITE, Blend::Alpha, s.as_str());
        let m = font.measure(s.as_str());
        [right, top, m[0] * k, m[1] * k]
    }

    /// lazer: LegacySongProgress: a pie of the progress in a 33 unit circle with a 2 unit white outline and a 4 unit
    /// dot in the middle, left of the accuracy counter (18 units gap), centred on its height.
    fn song_progress(&self, scene: &mut Units, acc: [f32; 4], t: f64, first: f64, last: f64) {
        let size = 33.0;
        let c = [acc[0] - acc[2] - PIE_GAP - size / 2.0, acc[1] + acc[3] / 2.0];
        let r = size * 0.92 / 2.0;
        if t < first {
            // lazer: the intro runs backwards in green (199, 255, 47) at opacity 0.6; it counts the 2 s lead-in down.
            let k = (1.0 - ((first - t) / 2000.0).clamp(0.0, 1.0)) as f32;
            pie(scene, c, r, -std::f32::consts::FRAC_PI_2, -std::f32::consts::TAU * (1.0 - k), [199.0 / 255.0, 1.0, 47.0 / 255.0, 0.6]);
        } else if last > first {
            let k = ((t.min(last) - first) / (last - first)).clamp(0.0, 1.0) as f32;
            pie(scene, c, r, -std::f32::consts::FRAC_PI_2, std::f32::consts::TAU * k, [1.0, 1.0, 1.0, 0.6]);
        }
        scene.ring(c, size / 2.0, 2.0, WHITE, WHITE, 0.0, Blend::Alpha);
        scene.disc(c, 2.0, WHITE, WHITE, Blend::Alpha);
    }

    /// lazer: LegacyDefaultComboCounter at scale 1.28 in the bottom left corner, margin 10. A new combo of one more
    /// pops out: a 1.56 times larger additive copy shrinks and fades over 300 ms, and the number itself changes
    /// 160 ms in with a small bounce.
    fn combo_counter(&self, scene: &mut Units, h: f32, combo: u32, t: f64) {
        let Some(font) = &self.hud.combo else { return };
        let (last, at, before) = self.hud.combo_state.get();
        let (mut last, mut at, mut before) = (last, at, before);
        if combo != last || t < at {
            before = if t < at { combo } else { last };
            at = if combo == last + 1 { t } else { f64::NEG_INFINITY };
            last = combo;
            self.hud.combo_state.set((last, at, before));
        }
        let incremented = at.is_finite();
        let e = t - at;
        let shown = if incremented && e < 160.0 { before } else { combo };
        if shown == 0 {
            return;
        }
        let mut text = TextBuf::<16>::new();
        let _ = write!(text, "{shown}x");
        let text = text.as_str();
        let m = font.measure(text);
        // stable: the PADORU recording has the number 5.5 units further left and 2 units lower than lazer's margin of 10.
        // Against the 2026-12-15 captures the ink sits a further 1.4 units left, and lower by (font height - 34) / 2
        // units (0 on the 35-unit fonts, about 9 on the 49-unit one; measured per skin, within 2 px on all five).
        // shortcut: the (font height - 34) / 2 drop is fitted to five skins' captures; replace it with stable's anchor rule once found.
        let (k0, left, bottom) = (1.28f32, 3.1f32, h - 8.0 + ((m[1] - 34.0) / 2.0).max(0.0));
        // The small bounce of the number (In then Out, 50 ms each) after the change.
        let bounce = if incremented && (160.0..260.0).contains(&e) {
            let x = (e - 160.0) / 100.0;
            1.0 + 0.1 * if x < 0.5 { (x * 2.0).powi(2) } else { 1.0 - out_quad((x - 0.5) * 2.0) } as f32
        } else {
            1.0
        };
        // The text box's centre; the bounce scales about the box's own origin point (left, 0.625 of its height + 9).
        let local_centre = [m[0] / 2.0, -m[1] / 2.0];
        let pivot = [0.0, -m[1] + (0.625 * m[1] + 9.0)];
        let sc = |p: [f32; 2], s: f32| [pivot[0] + (p[0] - pivot[0]) * s, pivot[1] + (p[1] - pivot[1]) * s];
        let win = |p: [f32; 2]| [left + p[0] * k0, bottom + p[1] * k0];
        scene.sprite_text(font, win(sc(local_centre, bounce)), [0.5, 0.5], k0 * bounce, WHITE, Blend::Alpha, text);
        if incremented && e < 300.0 {
            let p = (e / 300.0) as f32;
            let s = 1.56 + (1.0 - 1.56) * p;
            let alpha = 0.6 * (1.0 - p);
            let mut text2 = TextBuf::<16>::new();
            let _ = write!(text2, "{combo}x");
            let text = text2.as_str();
            let m2 = font.measure(text);
            let pivot2 = [3.0, -m2[1] + (0.625 * m2[1] + 9.0)];
            let c0 = [m2[0] / 2.0, -m2[1] / 2.0];
            let c = [pivot2[0] + (c0[0] - pivot2[0]) * s, pivot2[1] + (c0[1] - pivot2[1]) * s];
            scene.sprite_text(font, win(c), [0.5, 0.5], k0 * s, [1.0, 1.0, 1.0, alpha], Blend::Additive, text);
        }
    }

    /// lazer: LegacyHealthDisplay at the top left: the background picture, the fill masked to the health (it moves to
    /// the health by `Interpolation.ValueAt` over the frame time, OutQuint), the marker at the end of the fill. A hit
    /// bulges the marker and flashes a copy of it; the new style tints fill and marker with `getFillColour`, the old
    /// style swaps the marker for its danger pictures. Not ported: the fill-up animation at the start of a play.
    fn health_display(&self, scene: &mut Units, t: f64, st: &HudStats) {
        let Some(hp) = &self.hud.health else { return };
        let top_left = |img: &Img| [img.size[0] / 2.0, img.size[1] / 2.0];
        scene.img(&hp.bg, top_left(&hp.bg), 1.0, WHITE, Blend::Alpha);
        let health = st.health;
        let frac = self.hud.anim.health.legacy_fill(t, health).clamp(0.0, 1.0) as f32;
        let p = if hp.new_style { [7.5 * MAGIC, 7.8 * MAGIC] } else { [3.0 * MAGIC, 10.0 * MAGIC] };
        let tint = if hp.new_style {
            let c = crate::hud_anim::legacy_fill_colour(health);
            [c[0], c[1], c[2], 1.0]
        } else {
            WHITE
        };
        let Some(a) = &hp.fill else { return };
        let f = a.at(t);
        if let Some(id) = f.id
            && frac > 0.0
        {
            let w = f.size[0] * frac;
            scene.sprite(id, [0.0, 0.0, f.px[0] * frac, f.px[1]], [p[0] + w / 2.0, p[1] + f.size[1] / 2.0], [w, f.size[1]], tint);
        }
        let c = [p[0] + f.size[0] * frac, p[1] + if hp.new_style { f.size[1] / 2.0 } else { 0.0 }];
        let img = if hp.new_style {
            hp.marker.as_ref()
        } else if health < 0.2 {
            hp.danger2.as_ref().or(hp.danger.as_ref()).or(hp.marker.as_ref())
        } else if health < 0.5 {
            hp.danger.as_ref().or(hp.marker.as_ref())
        } else {
            hp.marker.as_ref()
        };
        let Some(m) = img else { return };
        let e = t - st.last_hit_ms;
        let scale = crate::hud_anim::marker_scale(e);
        // lazer: the new style marker is additive from half health up.
        let blend = if hp.new_style && health >= 0.5 { Blend::Additive } else { Blend::Alpha };
        scene.img(m, c, scale, if hp.new_style { tint } else { WHITE }, blend);
        let epic = st.last_hit_health >= 0.5;
        if let Some((k, alpha)) = crate::hud_anim::marker_explode(e, epic) {
            scene.img(m, c, k, [1.0, 1.0, 1.0, alpha], if epic { Blend::Additive } else { Blend::Alpha });
        }
    }

    /// lazer: LegacyBarHitErrorMeter at the bottom centre: a black 0.6 background, the hit windows as coloured bars
    /// (widest at the back), a centre line, a line per hit at its error (additive, 0.4 fading to nothing over 10 s) and
    /// an arrow at the smoothed average error.
    /// // stable: the 2026-12-15 captures (all five skins agree) measure exactly lazer's sizes at 1080p - the
    /// 170/116/62 ms windows span 383/261/139 px, the meter is 27 px tall with a 7 px coloured bar and a 12 x 6 px
    /// arrow inside its top edge - in stable's own bar colours. See `bar_geometry`.
    fn hit_error_meter(&self, scene: &mut Units, w: f32, h: f32, d: &HudData, t: f64) {
        let Some(win) = d.windows else { return };
        let max = win.meh.max(1.0);
        let g = bar_geometry(w, h, max);
        scene.rect([g.cx - g.full / 2.0, g.cy - g.height / 2.0], [g.full, g.height], [0.0, 0.0, 0.0, 0.6]);
        for (len, col) in [(win.meh, BAR_MEH), (win.ok, BAR_OK), (win.great, BAR_GREAT)] {
            // lazer: each zone is a box (window, bar_height) * MAGIC wide, centred on the meter.
            let bw = len as f32 * g.per_ms;
            scene.rect([g.cx - bw / 2.0, g.cy - g.bar / 2.0], [bw, g.bar], col);
        }
        let mut floating = 0.0f32;
        for m in d.errors {
            let e = t - m.time_ms;
            if !(0.0..10_000.0).contains(&e) {
                continue;
            }
            // lazer: getRelativeJudgementPosition: error / max window / 2 of the meter's width.
            let rel = ((m.error_ms / max) as f32 / 2.0).clamp(-0.5, 0.5);
            floating = floating * 0.8 + rel * 0.2;
            let col = bar_colour(m.kind);
            let a = 0.4 * (1.0 - progress(e, 0.0, 10_000.0) as f32);
            scene.rect([g.cx + rel * g.full - 1.5, g.cy - g.height / 2.0], [3.0, g.height], [col[0], col[1], col[2], a]);
        }
        // The centre line over the hit lines (lazer adds the lines additively, which leaves a white line white).
        scene.rect([g.cx - STEM_WIDTH / 2.0, g.cy - g.height / 2.0], [STEM_WIDTH, g.height], WHITE);
        let ax = g.cx + floating * g.full;
        // lazer: the arrow is anchored at the meter's top centre and flipped (Scale 1,-1) to point down inside it.
        let (top, aw, ah) = (g.cy - g.height / 2.0, ARROW_SIZE[0], ARROW_SIZE[1]);
        for (x, y, rw, rh) in arrow_rows(ax, top, aw, ah, ARROW_ROWS) {
            scene.rect([x, y], [rw, rh], WHITE);
        }
    }
}

/// Stable's bar colours (the `50`, `100` and `300` zones of its hit error meter), read from the PADORU recording.
const BAR_MEH: Color = [218.0 / 255.0, 173.0 / 255.0, 70.0 / 255.0, 1.0];
const BAR_OK: Color = [85.0 / 255.0, 226.0 / 255.0, 17.0 / 255.0, 1.0];
const BAR_GREAT: Color = [48.0 / 255.0, 187.0 / 255.0, 231.0 / 255.0, 1.0];

/// The bar colour of a judgement (a miss never lands on the bar; it takes the 50 colour).
fn bar_colour(kind: Judgement) -> Color {
    match kind {
        Judgement::Great => BAR_GREAT,
        Judgement::Ok => BAR_OK,
        Judgement::Meh | Judgement::Miss => BAR_MEH,
    }
}

/// The centre line's width in units (4 px at 1080p, 1.406 px per unit), and lazer's arrow size
/// (`Vector2(17, 8) * 0.6` units: 14 x 7 px at 1080p; the captures' arrow ink is 12 x 6 px).
const STEM_WIDTH: f32 = 3.0;
const ARROW_SIZE: [f32; 2] = [17.0 * 0.6, 8.0 * 0.6];
const ARROW_ROWS: usize = 12;

/// Where the bar sits, in units.
#[derive(Clone, Copy, Debug, PartialEq)]
struct BarGeometry {
    /// Centre of the bar.
    cx: f32,
    cy: f32,
    /// Full length (the widest window's box), units per ms, height of the coloured bar and of the whole meter.
    full: f32,
    per_ms: f32,
    bar: f32,
    height: f32,
}

/// `w` and `h` are the screen in units, `max` the widest window (ms).
fn bar_geometry(w: f32, h: f32, max: f64) -> BarGeometry {
    // lazer: LegacyBarHitErrorMeter: bar_height 3, the meter (bar_height * 4) * MAGIC tall, the coloured bar
    // bar_height * MAGIC tall, and each zone's box (window, bar_height) * MAGIC - so the meter's full length is
    // the widest window * MAGIC, centred. At 1080p that is 2.25 px per ms (169.5 ms -> 381 px; stable ink 383).
    let bar = 3.0 * MAGIC;
    let height = METER_HEIGHT;
    let per_ms = MAGIC;
    BarGeometry { cx: w / 2.0, cy: h - height / 2.0, full: max as f32 * per_ms, per_ms, bar, height }
}

/// A solid triangle pointing down, as `rows` stacked rectangles `(x, y, width, height)`; `top` is its top edge and
/// `ax` the x of its tip.
/// // shortcut: stacked rectangles without anti-aliasing instead of a triangle primitive.
fn arrow_rows(ax: f32, top: f32, w: f32, h: f32, rows: usize) -> impl Iterator<Item = (f32, f32, f32, f32)> {
    let rh = h / rows as f32;
    (0..rows).map(move |i| {
        let k = 1.0 - (i as f32 + 0.5) / rows as f32;
        let rw = (w * k).max(rh);
        // Each row reaches half a row into the next, so no seam of half-covered pixels shows between them.
        (ax - rw / 2.0, top + rh * i as f32, rw, if i + 1 < rows { rh * 1.5 } else { rh })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_matches_the_captures_at_1080p() {
        // 1920 x 1080: 1.40625 px per unit. Wave Island [Easy] (OD3) windows are 61.5/115.5/169.5 ms; the
        // 2026-12-15 captures show those zones spanning 139/261/383 px, the meter at y 1053..1079 (centre
        // 1066) with a 7 px coloured bar - lazer's LegacyBarHitErrorMeter sizes at this window.
        let u = hud_scale(1920.0, 1080.0);
        let g = bar_geometry(1920.0 / u, 1080.0 / u, 169.5);
        let px = |v: f32| v * u;
        assert!((px(g.full) - 383.0).abs() < 3.0, "{}", px(g.full));
        assert!((px(61.5 * g.per_ms) - 139.0).abs() < 3.0, "{}", px(61.5 * g.per_ms));
        assert!((px(g.cy) - 1066.0).abs() < 1.5, "{}", px(g.cy));
        assert!((px(g.bar) - 7.0).abs() < 1.0);
        assert!((px(g.cx) - 960.0).abs() < 0.1);
    }

    #[test]
    fn the_arrow_narrows_to_its_tip_and_fills_its_height() {
        let rows: Vec<_> = arrow_rows(100.0, 10.0, 20.0, 12.0, 12).collect();
        assert_eq!(rows.len(), 12);
        assert!(rows[0].2 > rows[11].2);
        assert!((rows[0].1 - 10.0).abs() < 1e-5);
        let bottom = rows[11].1 + rows[11].3;
        assert!((bottom - 22.0).abs() < 1e-4);
        // Rows overlap their neighbour.
        assert!(rows[0].1 + rows[0].3 > rows[1].1);
        // Centred on the tip's x.
        for r in &rows {
            assert!((r.0 + r.2 / 2.0 - 100.0).abs() < 1e-4);
        }
    }

    #[test]
    fn the_legacy_score_has_eight_digits() {
        let mut s = TextBuf::<24>::new();
        crate::hud_anim::format_score(415_046, LEGACY_SCORE_DIGITS, &mut s);
        assert_eq!(s.as_str(), "00415046");
        crate::hud_anim::format_score(123_456_789, LEGACY_SCORE_DIGITS, &mut s);
        assert_eq!(s.as_str(), "123456789");
    }
}
