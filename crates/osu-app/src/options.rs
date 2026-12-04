//! The options panel (Ctrl+O): slides in from the left like stable's options, over the menu or a play.
//!
//! No stable screenshot of the options exists on this PC, so the look is a guess from memory of stable (a dark panel
//! the full height of the window, a title, bold section headings with a rule under them, white labels, pink
//! sliders and check boxes), drawn in Torus. It changes [`crate::settings`] live; the window owner applies the
//! change (see `game`). A row says in grey what an option needs to take effect when it is not immediate.

use crate::settings::{self, DisplayMode, FrameLimit, Settings};
use crate::ui_assets::W;
use osu_render::{rgb8, Align, BmFont, Blend, Color, Renderer, Scene};
use std::time::Instant;
use winit::keyboard::KeyCode;

/// The panel's width in the 1920 x 1080 design.
const PANEL_W: f32 = 520.0;
const PAD: f32 = 28.0;
const SLIDE_S: f32 = 0.22;

const PINK: Color = [1.0, 0.4, 0.667, 1.0];
const TRACK: Color = [1.0, 1.0, 1.0, 0.22];
const WHITE: Color = [1.0, 1.0, 1.0, 1.0];
const GREY: Color = [0.62, 0.66, 0.72, 1.0];

/// What a row changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Master,
    Music,
    Effects,
    Offset,
    Exclusive,
    FrameLimit,
    Display,
    Dim,
    CursorSize,
    Skin,
    KeyLeft,
    KeyRight,
    RawInput,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Title,
    Header,
    Slider,
    Check,
    Choice,
    Skin,
    Key,
}

/// left, right, top, bottom
type Edges = (f32, f32, f32, f32);

struct Row {
    field: Option<Field>,
    kind: Kind,
    label: &'static str,
    /// Top and height in design units, from the top of the scrolled content.
    y: f32,
    h: f32,
    /// What taking effect needs, shown in grey.
    note: &'static str,
}

fn rows() -> Vec<Row> {
    let mut v = Vec::new();
    let mut y = 0.0;
    let mut add = |field: Option<Field>, kind: Kind, label: &'static str, h: f32, note: &'static str| {
        v.push(Row { field, kind, label, y, h, note });
        y += h;
    };
    add(None, Kind::Title, "Options", 118.0, "");
    add(None, Kind::Header, "Audio", 74.0, "");
    add(Some(Field::Master), Kind::Slider, "Master volume", 78.0, "");
    add(Some(Field::Music), Kind::Slider, "Music volume", 78.0, "");
    add(Some(Field::Effects), Kind::Slider, "Effect volume", 78.0, "next play");
    add(Some(Field::Offset), Kind::Slider, "Global offset", 78.0, "");
    add(Some(Field::Exclusive), Kind::Check, "Exclusive audio output", 58.0, "next play");
    add(None, Kind::Header, "Graphics", 74.0, "");
    add(Some(Field::FrameLimit), Kind::Choice, "Frame limiter", 104.0, "VSync: restart");
    add(Some(Field::Display), Kind::Choice, "Display mode", 104.0, "");
    add(None, Kind::Header, "Gameplay", 74.0, "");
    add(Some(Field::Dim), Kind::Slider, "Background dim", 78.0, "");
    add(Some(Field::CursorSize), Kind::Slider, "Cursor size", 78.0, "");
    add(None, Kind::Header, "Skin", 74.0, "");
    add(Some(Field::Skin), Kind::Skin, "Skin", 92.0, "next play");
    add(None, Kind::Header, "Input", 74.0, "");
    add(Some(Field::KeyLeft), Kind::Key, "Left key", 62.0, "");
    add(Some(Field::KeyRight), Kind::Key, "Right key", 62.0, "");
    add(Some(Field::RawInput), Kind::Check, "Raw input (stamped when Windows reports it)", 58.0, "next play");
    add(None, Kind::Header, "", 40.0, "");
    v
}

/// Slider range, step and the text of its value.
fn slider(f: Field, s: &Settings) -> (f64, f64, f64, f64, String) {
    match f {
        Field::Master => (0.0, 1.0, 0.01, f64::from(s.master), format!("{:.0}%", s.master * 100.0)),
        Field::Music => (0.0, 1.0, 0.01, f64::from(s.music), format!("{:.0}%", s.music * 100.0)),
        Field::Effects => (0.0, 1.0, 0.01, f64::from(s.effects), format!("{:.0}%", s.effects * 100.0)),
        Field::Offset => (-200.0, 200.0, 1.0, s.offset_ms, format!("{:+.0} ms", s.offset_ms)),
        Field::Dim => (0.0, 1.0, 0.01, f64::from(s.dim), format!("{:.0}%", s.dim * 100.0)),
        _ => (0.1, 2.0, 0.01, f64::from(s.cursor_size), format!("{:.2}x", s.cursor_size)),
    }
}

fn set_slider(f: Field, v: f64) {
    settings::update(|s| match f {
        Field::Master => s.master = v as f32,
        Field::Music => s.music = v as f32,
        Field::Effects => s.effects = v as f32,
        Field::Offset => s.offset_ms = v,
        Field::Dim => s.dim = v as f32,
        Field::CursorSize => s.cursor_size = v as f32,
        _ => {}
    });
}

struct Fonts {
    light: BmFont,
    regular: BmFont,
    semi: BmFont,
    bold: BmFont,
}

fn load_fonts(r: &mut Renderer) -> Option<Fonts> {
    let dir = crate::skin::asset_dir()?;
    let load = |r: &mut Renderer, name: &str| {
        let bin = std::fs::read(dir.join(format!("Fonts.Torus.{name}.bin"))).ok()?;
        let png = std::fs::read(dir.join(format!("Fonts.Torus.{name}_0.png"))).ok()?;
        BmFont::load(r, &bin, &png)
    };
    Some(Fonts { light: load(r, "Torus-Light")?, regular: load(r, "Torus-Regular")?, semi: load(r, "Torus-SemiBold")?, bold: load(r, "Torus-Bold")? })
}

pub struct Options {
    open: bool,
    /// 0 (hidden) to 1 (in), eased on show.
    slide: f32,
    scroll: f32,
    fonts: Option<Fonts>,
    fonts_tried: bool,
    /// The design scale and the window size of the last paint (events are placed by it).
    scale: f32,
    size: (f32, f32),
    last: Option<Instant>,
    drag: Option<Field>,
    /// A key row waiting for a key.
    capture: Option<Field>,
    skins: Vec<String>,
    /// A note under the title (an error, a refused key).
    message: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            open: false,
            slide: 0.0,
            scroll: 0.0,
            fonts: None,
            fonts_tried: false,
            scale: 1.0,
            size: (1280.0, 720.0),
            last: None,
            drag: None,
            capture: None,
            skins: Vec::new(),
            message: None,
        }
    }
}

fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

impl Options {
    /// Shown or still sliding away.
    pub fn visible(&self) -> bool {
        self.open || self.slide > 0.0
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn toggle(&mut self) {
        self.set_open(!self.open);
    }

    pub fn set_open(&mut self, open: bool) {
        self.open = open;
        self.drag = None;
        self.capture = None;
        self.message = None;
        self.last = Some(Instant::now());
        if open && self.skins.is_empty() {
            self.skins = settings::skin_names();
        }
    }

    fn panel_w(&self) -> f32 {
        PANEL_W * self.scale
    }

    /// The panel's left edge in pixels (it slides in from the left).
    fn left(&self) -> f32 {
        -(1.0 - ease(self.slide)) * self.panel_w()
    }

    pub fn in_panel(&self, p: [f32; 2]) -> bool {
        p[0] < self.left() + self.panel_w()
    }

    fn content_h(&self) -> f32 {
        rows().last().map_or(0.0, |r| r.y + r.h) * self.scale
    }

    fn max_scroll(&self) -> f32 {
        (self.content_h() - self.size.1).max(0.0)
    }

    /// The row's top in window pixels.
    fn row_top(&self, r: &Row) -> f32 {
        r.y * self.scale - self.scroll
    }

    fn track_rect(&self, r: &Row) -> (f32, f32, f32) {
        // left, right, y of the middle
        let s = self.scale;
        let l = self.left() + PAD * s;
        (l, self.left() + self.panel_w() - PAD * s, self.row_top(r) + 56.0 * s)
    }

    /// The pills of a choice row: (field value index, left, right, top, bottom).
    fn pills(&self, r: &Row, n: usize) -> Vec<(f32, f32, f32, f32)> {
        let s = self.scale;
        let l = self.left() + PAD * s;
        let w = (self.panel_w() - 2.0 * PAD * s) / n as f32;
        let top = self.row_top(r) + 44.0 * s;
        (0..n).map(|i| (l + w * i as f32, l + w * (i + 1) as f32, top, top + 44.0 * s)).collect()
    }

    fn skin_arrows(&self, r: &Row) -> (Edges, Edges) {
        let s = self.scale;
        let top = self.row_top(r) + 38.0 * s;
        let l = self.left() + PAD * s;
        let rr = self.left() + self.panel_w() - PAD * s;
        ((l, l + 46.0 * s, top, top + 46.0 * s), (rr - 46.0 * s, rr, top, top + 46.0 * s))
    }

    fn slider_value_at(&self, f: Field, r: &Row, x: f32, s: &Settings) -> f64 {
        let (lo, hi, step, _, _) = slider(f, s);
        let (l, rr, _) = self.track_rect(r);
        let t = f64::from(((x - l) / (rr - l)).clamp(0.0, 1.0));
        let v = lo + (hi - lo) * t;
        ((v / step).round() * step).clamp(lo, hi)
    }

    fn row_of(&self, field: Field) -> Option<Row> {
        rows().into_iter().find(|r| r.field == Some(field))
    }

    // ---- events -------------------------------------------------------------------------------------------------

    /// The pointer moved (window pixels). A drag follows it.
    pub fn pointer_moved(&mut self, p: [f32; 2]) {
        if let Some(f) = self.drag
            && let Some(r) = self.row_of(f)
        {
            let s = settings::current();
            let v = self.slider_value_at(f, &r, p[0], &s);
            set_slider(f, v);
        }
    }

    /// A left click at `p`. Returns true when the panel took it (always while it is open).
    pub fn click(&mut self, p: [f32; 2]) -> bool {
        if !self.open {
            return false;
        }
        if !self.in_panel(p) {
            self.set_open(false);
            return true;
        }
        self.capture = None;
        self.message = None;
        let s = settings::current();
        for r in rows() {
            let Some(f) = r.field else { continue };
            let top = self.row_top(&r);
            if p[1] < top || p[1] >= top + r.h * self.scale {
                continue;
            }
            match r.kind {
                Kind::Slider => {
                    let (l, rr, _) = self.track_rect(&r);
                    if p[1] >= top + 26.0 * self.scale && p[0] >= l - 10.0 && p[0] <= rr + 10.0 {
                        self.drag = Some(f);
                        let v = self.slider_value_at(f, &r, p[0], &s);
                        set_slider(f, v);
                    }
                }
                Kind::Check => match f {
                    Field::Exclusive => {
                        settings::update(|s| s.exclusive_audio = !s.exclusive_audio);
                    }
                    _ => {
                        settings::update(|s| s.raw_input = !s.raw_input);
                    }
                },
                Kind::Choice => {
                    let n = if f == Field::FrameLimit { FrameLimit::CHOICES.len() } else { DisplayMode::CHOICES.len() };
                    for (i, (l, rr, t, b)) in self.pills(&r, n).into_iter().enumerate() {
                        if p[0] >= l && p[0] < rr && p[1] >= t && p[1] < b {
                            if f == Field::FrameLimit {
                                settings::update(|s| s.frame_limit = FrameLimit::CHOICES[i]);
                            } else {
                                settings::update(|s| s.display = DisplayMode::CHOICES[i]);
                            }
                        }
                    }
                }
                Kind::Skin => {
                    let (a, b) = self.skin_arrows(&r);
                    let inside = |q: (f32, f32, f32, f32)| p[0] >= q.0 && p[0] < q.1 && p[1] >= q.2 && p[1] < q.3;
                    if inside(a) {
                        self.step_skin(-1);
                    } else if inside(b) {
                        self.step_skin(1);
                    }
                }
                Kind::Key => {
                    self.capture = Some(f);
                }
                _ => {}
            }
        }
        true
    }

    pub fn release(&mut self) {
        self.drag = None;
    }

    pub fn wheel(&mut self, lines: f32) {
        if self.open {
            self.scroll = (self.scroll - lines * 60.0 * self.scale).clamp(0.0, self.max_scroll());
        }
    }

    fn step_skin(&mut self, d: i32) {
        if self.skins.is_empty() {
            return;
        }
        let cur = settings::current().skin;
        let at = self.skins.iter().position(|n| Some(n) == cur.as_ref()).map_or(0, |i| i as i32);
        let n = self.skins.len() as i32;
        let next = self.skins[(at + d).rem_euclid(n) as usize].clone();
        settings::update(|s| s.skin = Some(next));
    }

    /// A key went down while the panel is open. Returns true when the panel used it (it takes every key).
    pub fn key(&mut self, code: KeyCode) -> bool {
        if !self.open {
            return false;
        }
        if let Some(f) = self.capture {
            self.capture = None;
            if code == KeyCode::Escape {
                return true;
            }
            let Some(scan) = settings::scan_of_key(code) else {
                self.message = Some("That key cannot be used (extended keys are not supported).".into());
                return true;
            };
            let label = key_label(code);
            let (left, right) = {
                let s = settings::current();
                (s.key_left.scan, s.key_right.scan)
            };
            if (f == Field::KeyLeft && scan == right) || (f == Field::KeyRight && scan == left) {
                self.message = Some("Both buttons cannot use the same key.".into());
                return true;
            }
            settings::update(|s| {
                let b = settings::KeyBinding { scan, label };
                if f == Field::KeyLeft {
                    s.key_left = b;
                } else {
                    s.key_right = b;
                }
            });
            return true;
        }
        match code {
            KeyCode::Escape => self.set_open(false),
            KeyCode::PageDown => self.wheel(-8.0),
            KeyCode::PageUp => self.wheel(8.0),
            KeyCode::ArrowDown => self.wheel(-2.0),
            KeyCode::ArrowUp => self.wheel(2.0),
            _ => {}
        }
        true
    }

    // ---- drawing ------------------------------------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn text(&self, scene: &mut Scene, x: f32, cy: f32, size: f32, color: Color, align: Align, w: W, s: &str) {
        let font = self.fonts.as_ref().map(|f| match w {
            W::Light => &f.light,
            W::Regular => &f.regular,
            W::Semi => &f.semi,
            W::Bold => &f.bold,
        });
        match font {
            Some(f) => {
                let clean: String = s.chars().map(|c| if c == ' ' || f.has(c) { c } else { '?' }).collect();
                f.draw_mid(scene, [x, cy], size, color, align, &clean);
            }
            None => scene.text([x, cy - size * 0.57], size, color, align, s),
        }
    }

    /// Draws the panel. `pointer` is the window pixel under the pointer.
    pub fn paint(&mut self, scene: &mut Scene, r: &mut Renderer, pointer: [f32; 2]) {
        if !self.fonts_tried {
            self.fonts = load_fonts(r);
            self.fonts_tried = true;
        }
        let now = Instant::now();
        let dt = self.last.map_or(0.0, |l| (now - l).as_secs_f32());
        self.last = Some(now);
        let step = dt / SLIDE_S;
        self.slide = if self.open { (self.slide + step).min(1.0) } else { (self.slide - step).max(0.0) };
        let (w, h) = r.size();
        self.size = (w as f32, h as f32);
        let s = (w as f32 / 1920.0).min(h as f32 / 1080.0).max(0.2);
        self.scale = s;
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
        if !self.visible() {
            return;
        }
        let set = settings::current();
        let left = self.left();
        let pw = self.panel_w();
        scene.set_window_space(true);
        // The rest of the screen is dimmed while the panel is out.
        scene.rect([left + pw, 0.0], [w as f32 - left - pw, h as f32], [0.0, 0.0, 0.0, 0.3 * ease(self.slide)]);
        scene.rect([left, 0.0], [pw, h as f32], [0.035, 0.04, 0.06, 0.94]);
        scene.rect([left + pw - 2.0 * s, 0.0], [2.0 * s, h as f32], [PINK[0], PINK[1], PINK[2], 0.8]);
        for row in rows() {
            let top = self.row_top(&row);
            if top + row.h * s < 0.0 || top > h as f32 {
                continue;
            }
            self.paint_row(scene, &row, top, &set, pointer);
        }
        // A scroll bar when the content is longer than the window.
        if self.max_scroll() > 0.0 {
            let frac = self.size.1 / self.content_h();
            let bh = (self.size.1 * frac).max(30.0);
            let by = (self.size.1 - bh) * self.scroll / self.max_scroll();
            scene.rect([left + pw - 8.0 * s, by], [5.0 * s, bh], [1.0, 1.0, 1.0, 0.25]);
        }
        scene.set_window_space(false);
    }

    fn paint_row(&self, scene: &mut Scene, row: &Row, top: f32, set: &Settings, pointer: [f32; 2]) {
        let s = self.scale;
        let l = self.left() + PAD * s;
        let rr = self.left() + self.panel_w() - PAD * s;
        match row.kind {
            Kind::Title => {
                self.text(scene, l, top + 48.0 * s, 62.0 * s, WHITE, Align::Left, W::Light, row.label);
                let sub = self.message.as_deref().unwrap_or("Ctrl+O closes. Esc closes.");
                let col = if self.message.is_some() { rgb8(255, 140, 140) } else { GREY };
                self.text(scene, l, top + 94.0 * s, 20.0 * s, col, Align::Left, W::Regular, sub);
            }
            Kind::Header => {
                if row.label.is_empty() {
                    return;
                }
                self.text(scene, l, top + 40.0 * s, 34.0 * s, PINK, Align::Left, W::Bold, row.label);
                scene.rect([l, top + 62.0 * s], [rr - l, 2.0 * s], [1.0, 1.0, 1.0, 0.18]);
            }
            Kind::Slider => {
                let Some(f) = row.field else { return };
                let (lo, hi, _, v, text) = slider(f, set);
                self.text(scene, l, top + 22.0 * s, 25.0 * s, WHITE, Align::Left, W::Regular, row.label);
                self.text(scene, rr, top + 22.0 * s, 25.0 * s, PINK, Align::Right, W::Semi, &text);
                if !row.note.is_empty() {
                    let lw = self.fonts.as_ref().map_or(0.0, |f| f.regular.width(row.label, 25.0 * s));
                    self.text(scene, l + lw + 12.0 * s, top + 24.0 * s, 19.0 * s, GREY, Align::Left, W::Regular, row.note);
                }
                let (tl, tr, ty) = self.track_rect(row);
                let t = ((v - lo) / (hi - lo)) as f32;
                scene.rect([tl, ty - 2.0 * s], [tr - tl, 4.0 * s], TRACK);
                scene.rect([tl, ty - 2.0 * s], [(tr - tl) * t, 4.0 * s], PINK);
                let hot = self.drag == Some(f) || (pointer[0] >= tl - 10.0 && pointer[0] <= tr + 10.0 && pointer[1] >= ty - 14.0 * s && pointer[1] <= ty + 14.0 * s);
                let hr = if hot { 11.0 } else { 9.0 } * s;
                scene.disc([tl + (tr - tl) * t, ty], hr, WHITE, WHITE, Blend::Alpha);
            }
            Kind::Check => {
                let Some(f) = row.field else { return };
                let on = if f == Field::Exclusive { set.exclusive_audio } else { set.raw_input };
                let cy = top + 29.0 * s;
                let box_ = 30.0 * s;
                let hot = pointer[1] >= top && pointer[1] < top + row.h * s && pointer[0] < self.left() + self.panel_w();
                scene.pill([l + box_ / 2.0, cy], [box_, box_], 0.0, 5.0 * s, if on { PINK } else { [1.0, 1.0, 1.0, if hot { 0.16 } else { 0.08 }] }, 2.0 * s, if on { PINK } else { [1.0, 1.0, 1.0, 0.5] }, 0.0, 0.0, Blend::Alpha);
                if on {
                    scene.chevron([l + box_ / 2.0 - 2.0 * s, cy], std::f32::consts::FRAC_PI_2, 12.0 * s, 3.0 * s, WHITE, Blend::Alpha);
                }
                self.text(scene, l + box_ + 16.0 * s, cy, 24.0 * s, WHITE, Align::Left, W::Regular, row.label);
                if !row.note.is_empty() {
                    self.text(scene, rr, cy, 19.0 * s, GREY, Align::Right, W::Regular, row.note);
                }
            }
            Kind::Choice => {
                let Some(f) = row.field else { return };
                self.text(scene, l, top + 22.0 * s, 25.0 * s, WHITE, Align::Left, W::Regular, row.label);
                if !row.note.is_empty() {
                    self.text(scene, rr, top + 24.0 * s, 19.0 * s, GREY, Align::Right, W::Regular, row.note);
                }
                let (labels, sel): (Vec<String>, usize) = if f == Field::FrameLimit {
                    (FrameLimit::CHOICES.iter().map(|c| c.label()).collect(), FrameLimit::CHOICES.iter().position(|c| *c == set.frame_limit).unwrap_or(0))
                } else {
                    (DisplayMode::CHOICES.iter().map(|c| c.label().to_string()).collect(), DisplayMode::CHOICES.iter().position(|c| *c == set.display).unwrap_or(0))
                };
                for (i, (pl, pr, pt, pb)) in self.pills(row, labels.len()).into_iter().enumerate() {
                    let on = i == sel;
                    let hot = pointer[0] >= pl && pointer[0] < pr && pointer[1] >= pt && pointer[1] < pb;
                    let fill = if on { PINK } else { [1.0, 1.0, 1.0, if hot { 0.2 } else { 0.1 }] };
                    scene.pill([(pl + pr) / 2.0, (pt + pb) / 2.0], [pr - pl - 4.0 * s, pb - pt], 0.0, 6.0 * s, fill, 0.0, fill, 0.0, 0.0, Blend::Alpha);
                    self.text(scene, (pl + pr) / 2.0, (pt + pb) / 2.0, 19.0 * s, WHITE, Align::Center, if on { W::Semi } else { W::Regular }, &labels[i]);
                }
            }
            Kind::Skin => {
                self.text(scene, l, top + 20.0 * s, 25.0 * s, WHITE, Align::Left, W::Regular, row.label);
                self.text(scene, rr, top + 22.0 * s, 19.0 * s, GREY, Align::Right, W::Regular, row.note);
                let (a, b) = self.skin_arrows(row);
                for (q, dir) in [(a, 1.0f32), (b, -1.0)] {
                    let hot = pointer[0] >= q.0 && pointer[0] < q.1 && pointer[1] >= q.2 && pointer[1] < q.3;
                    scene.pill([(q.0 + q.1) / 2.0, (q.2 + q.3) / 2.0], [q.1 - q.0, q.3 - q.2], 0.0, 6.0 * s, [1.0, 1.0, 1.0, if hot { 0.22 } else { 0.1 }], 0.0, WHITE, 0.0, 0.0, Blend::Alpha);
                    scene.chevron([(q.0 + q.1) / 2.0 + dir * 2.0 * s, (q.2 + q.3) / 2.0], if dir > 0.0 { std::f32::consts::PI } else { 0.0 }, 16.0 * s, 3.0 * s, WHITE, Blend::Alpha);
                }
                let name = set.skin.clone().unwrap_or_else(|| "lazer's selected skin".into());
                let mut shown = name;
                let max_w = (b.0 - a.1) - 16.0 * s;
                while shown.chars().count() > 3 && self.fonts.as_ref().is_some_and(|f| f.regular.width(&shown, 22.0 * s) > max_w) {
                    shown.pop();
                    shown.pop();
                    shown.push('…');
                }
                self.text(scene, (a.1 + b.0) / 2.0, (a.2 + a.3) / 2.0, 22.0 * s, PINK, Align::Center, W::Semi, &shown.replace('…', "."));
            }
            Kind::Key => {
                let Some(f) = row.field else { return };
                let cy = top + 31.0 * s;
                self.text(scene, l, cy, 25.0 * s, WHITE, Align::Left, W::Regular, row.label);
                let k = if f == Field::KeyLeft { &set.key_left } else { &set.key_right };
                let (bw, bh) = (150.0 * s, 42.0 * s);
                let waiting = self.capture == Some(f);
                let hot = pointer[0] >= rr - bw && pointer[0] < rr && pointer[1] >= cy - bh / 2.0 && pointer[1] < cy + bh / 2.0;
                let fill = if waiting { PINK } else { [1.0, 1.0, 1.0, if hot { 0.22 } else { 0.1 }] };
                scene.pill([rr - bw / 2.0, cy], [bw, bh], 0.0, 6.0 * s, fill, 0.0, fill, 0.0, 0.0, Blend::Alpha);
                self.text(scene, rr - bw / 2.0, cy, 22.0 * s, WHITE, Align::Center, W::Semi, if waiting { "press a key" } else { &k.label });
            }
        }
    }
}

/// The label for a key: letters and digits as they are, other keys by name.
pub fn key_label(code: KeyCode) -> String {
    let d = format!("{code:?}");
    if let Some(c) = d.strip_prefix("Key").filter(|c| c.len() == 1) {
        return c.to_string();
    }
    if let Some(c) = d.strip_prefix("Digit").filter(|c| c.len() == 1) {
        return c.to_string();
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_do_not_overlap_and_every_field_has_a_row() {
        let rs = rows();
        for w in rs.windows(2) {
            assert!((w[0].y + w[0].h - w[1].y).abs() < 1e-3);
        }
        for f in [Field::Master, Field::Music, Field::Effects, Field::Offset, Field::Exclusive, Field::FrameLimit, Field::Display, Field::Dim, Field::CursorSize, Field::Skin, Field::KeyLeft, Field::KeyRight, Field::RawInput] {
            assert!(rs.iter().any(|r| r.field == Some(f)), "{f:?}");
        }
    }

    #[test]
    fn key_labels() {
        assert_eq!(key_label(KeyCode::KeyZ), "Z");
        assert_eq!(key_label(KeyCode::Digit4), "4");
        assert_eq!(key_label(KeyCode::Space), "Space");
    }

    #[test]
    fn slider_value_snaps_to_its_step() {
        let o = Options { scale: 1.0, ..Options::default() };
        let r = o.row_of(Field::Offset).unwrap();
        let (l, rr, _) = o.track_rect(&r);
        let s = Settings::default();
        // The middle of the track is 0 ms; a third of the way in is -66.67, snapped to a whole ms.
        assert_eq!(o.slider_value_at(Field::Offset, &r, (l + rr) / 2.0, &s), 0.0);
        let v = o.slider_value_at(Field::Offset, &r, l + (rr - l) / 3.0, &s);
        assert_eq!(v, v.round());
        assert_eq!(o.slider_value_at(Field::Offset, &r, rr + 500.0, &s), 200.0);
    }
}
