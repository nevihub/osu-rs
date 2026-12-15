//! The options panel (Ctrl+O): osu! stable's options screen, as it looks at 1920 x 1080 in the user's own screenshots
//! (`.assets/stable-options`): a black strip of section icons at the left with a pink marker beside the active one,
//! a translucent dark panel (x 90 to 705) with the title, a search line that sticks to the top when scrolled, big
//! light-blue section headings, bold sub-headings with a thin line down the left of each group, pink round check
//! boxes, thin pink sliders with a hollow knob, dark drop-downs with a chevron, blue full-width buttons, and the
//! pink `back` button at the bottom left. Text is Aller (the user's stable fonts); icons are FontAwesome.
//!
//! Only the settings this client has are shown, under the stable section and sub-heading they belong to. Every
//! number below is in 1920 x 1080 design pixels read off the screenshots; stable lays text out in 1366 x 768 base
//! pixels, so a font size is a base size and the scale to the window is `1080 / 768` times the view scale.
//!
//! The panel changes [`crate::settings`] live; the window owner applies the change (see `game`). A row says in grey
//! what an option needs to take effect when it is not immediate.
// stable: matched to the owner's stable captures (stable has no source to port); counted in stable_lines, tools/check/bloat_budget.py

use crate::settings::{self, Controls, DisplayMode, Presentation, FrameLimit, Settings};
use crate::ui_assets::{self, Aller, W};
use osu_render::{rgb8, Align, BmFont, Blend, Color, FontId, Renderer, Scene, SpriteId};
use std::sync::OnceLock;
use std::time::Instant;
use winit::keyboard::KeyCode;

/// Window pixels per stable base pixel on the 1920 x 1080 design.
const UNIT: f32 = 1080.0 / 768.0;
const STRIP_W: f32 = 90.0;
const PANEL_R: f32 = 705.0;
const X_LINE: f32 = 124.0;
const X_TEXT: f32 = 139.0;
const X_CHECK: f32 = 153.0;
const X_CHECK_LABEL: f32 = 175.0;
const X_BOX_R: f32 = 687.0;
const BTN_L: f32 = 140.0;
const BTN_R: f32 = 680.0;
const ROW_H: f32 = 52.5;
const BTN_ROW_H: f32 = 67.5;
const OPT_H: f32 = 32.0;
/// A group's line top to its first row's top.
const GROUP_HEAD: f32 = 41.25;
const GROUP_GAP: f32 = 57.75;
const SECTION_GAP: f32 = 104.75;
const FIRST_GROUP_Y: f32 = 405.0;
/// The section's big heading sits this far above its first group's line top.
const BIG_ABOVE: f32 = 64.5;
const SLIDE_S: f32 = 0.22;
/// Scrolling per wheel notch, in design pixels (shortcut: stable's notch size is not in the screenshots).
const NOTCH: f32 = 90.0;

const PINK: Color = [0.933, 0.463, 0.565, 1.0];
const WHITE: Color = [1.0, 1.0, 1.0, 1.0];
const GREY: Color = [0.62, 0.62, 0.62, 1.0];
const HEADING_BLUE: Color = [0.361, 0.843, 0.988, 1.0];
const BUTTON: Color = [0.055, 0.518, 0.647, 1.0];
const BUTTON_HOT: Color = [0.1, 0.6, 0.75, 1.0];
const BACK_PINK: Color = [0.933, 0.2, 0.6, 1.0];

/// The nine section icons of the strip (FontAwesome): General, Graphics, Gameplay, Audio, Skin, Input, Editor, Online,
/// Maintenance.
const ICONS: [char; 9] = ['\u{f013}', '\u{f108}', '\u{f10c}', '\u{f026}', '\u{f1fc}', '\u{f11b}', '\u{f040}', '\u{f0ac}', '\u{f0ad}'];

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
    Presentation,
    Controls,
    StatsStyle,
    Dim,
    CursorSize,
    Skin,
    KeyLeft,
    KeyRight,
    RawInput,
    DisableMouse,
    HitLighting,
    LightenBreaks,
    ShowLoader,
    FastMode,
    StableRules,
    CheckUpdates,
    OpenFolder,
    ClearCache,
    ExportDiagnostics,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Slider,
    Check,
    Dropdown,
    Button,
    /// An entry of the open drop-down.
    Entry,
}

/// A row definition: field, kind, label (stable's wording where the setting is the same), grey note.
type Def = (Field, Kind, &'static str, &'static str);
type GroupDef = (&'static str, &'static [Def]);
/// A section: name, strip icon index, groups.
type SectionDef = (&'static str, usize, &'static [GroupDef]);

const SECTIONS: &[SectionDef] = &[
    // Stable's General holds sign-in, language and updates; the one thing osu-rs has of it is the "Open osu! folder"
    // button, here for the program's own folder.
    (
        "GENERAL",
        0,
        &[
            ("FOLDER", &[(Field::OpenFolder, Kind::Button, "Open osu-rs folder", "")]),
            // osu-rs's own switch: on, it looks for a newer release when it starts and downloads it in the background (src/updater.rs); off, it
            // makes no network request at all
            ("UPDATES", &[(Field::CheckUpdates, Kind::Check, "Check for updates at start", "")]),
        ],
    ),
    (
        "GRAPHICS",
        1,
        &[
            (
                "RENDERER",
                &[(Field::FrameLimit, Kind::Dropdown, "Frame limiter:", "VSync: restart")],
            ),
            ("LAYOUT", &[(Field::Display, Kind::Dropdown, "Display mode:", "")]),
            // osu-rs's own choice (docs/LAZER-PORT.md): lazer's screens and HUD, or what was copied from stable.
            ("PRESENTATION", &[(Field::Presentation, Kind::Dropdown, "Screens and HUD:", ""), (Field::StableRules, Kind::Check, "Stable rules", "Classic mod and score")]),
            // osu-rs's own: where the stats overlay (Ctrl+F11) shows its detail rows
            ("STATS OVERLAY", &[(Field::StatsStyle, Kind::Dropdown, "Stats overlay:", "")]),
            ("DETAIL SETTINGS", &[(Field::HitLighting, Kind::Check, "Hit lighting", "next play")]),
        ],
    ),
    (
        "GAMEPLAY",
        2,
        &[
            ("GENERAL", &[(Field::Dim, Kind::Slider, "Background dim:", ""), (Field::LightenBreaks, Kind::Check, "Lighten playfield during breaks", "")]),
            // osu-rs's own choice (docs/LAZER-PORT.md): lazer's Esc and bindings, or stable's.
            ("CONTROLS", &[(Field::Controls, Kind::Dropdown, "Esc and bindings:", "")]),
            // osu-rs's own choice: lazer's player loader holds the play for about 2.3 s; off, the play starts when it is loaded.
            ("PLAYER LOADER", &[(Field::ShowLoader, Kind::Check, "Show player loader", "lazer screens")]),
            // osu-rs's own (2026-12-09): no intro, instant screens, overlays, loader and results; gameplay unchanged.
            ("FAST MODE", &[(Field::FastMode, Kind::Check, "Fast mode", "instant screens")]),
        ],
    ),
    (
        "AUDIO",
        3,
        &[
            ("DEVICES", &[(Field::Exclusive, Kind::Check, "Exclusive audio output", "in gameplay only")]),
            (
                "VOLUME",
                &[(Field::Master, Kind::Slider, "Master:", ""), (Field::Music, Kind::Slider, "Music:", ""), (Field::Effects, Kind::Slider, "Effect:", "next play")],
            ),
            ("OFFSET ADJUSTMENT", &[(Field::Offset, Kind::Slider, "Universal offset:", "")]),
        ],
    ),
    (
        "SKIN",
        4,
        &[("SKIN", &[(Field::Skin, Kind::Dropdown, "Current skin:", "next play"), (Field::CursorSize, Kind::Slider, "Cursor size:", "")])],
    ),
    (
        "INPUT",
        5,
        &[
            ("MOUSE", &[(Field::RawInput, Kind::Check, "Raw input", "next play"), (Field::DisableMouse, Kind::Check, "Disable mouse buttons during gameplay", "F10")]),
            ("KEYBOARD", &[(Field::KeyLeft, Kind::Button, "Left key", ""), (Field::KeyRight, Kind::Button, "Right key", "")]),
        ],
    ),
    ("MAINTENANCE", 8, &[("GENERAL", &[(Field::ClearCache, Kind::Button, "Clear cache", ""), (Field::ExportDiagnostics, Kind::Button, "Export diagnostics", "")])]),
];

/// The longest search text.
const QUERY_MAX: usize = 40;

/// Whether a row (label, in group, in section) matches the search words: every word is somewhere in the row's label,
/// its sub-heading or its section name, ignoring case. No words match everything.
fn matches(query: &str, label: &str, group: &str, section: &str) -> bool {
    let hay = format!("{label} {group} {section}").to_lowercase();
    query.split_whitespace().all(|w| hay.contains(&w.to_lowercase()))
}

/// This program's own folder (never lazer's): `%APPDATA%\osu-rs` on Windows, `$XDG_DATA_HOME/osu-rs`
/// or `~/.local/share/osu-rs` on Linux (`crate::paths::app_data_dir`).
fn app_dir() -> Option<std::path::PathBuf> {
    crate::paths::app_data_dir()
}

fn is_cache_file(name: &str) -> bool {
    (name.starts_with("lazer-index-") || name.starts_with("skin-index-")) && name.ends_with(".bin")
}

/// Deletes the index caches osu-rs made in `dir` (files named `lazer-index-*.bin` and `skin-index-*.bin`, nothing
/// else). Returns how many went. A missing folder is an empty cache.
fn clear_cache_in(dir: &std::path::Path) -> Result<usize, String> {
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(format!("cannot read the cache folder: {e}")),
    };
    let mut n = 0;
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if is_cache_file(&name) && e.file_type().is_ok_and(|t| t.is_file()) {
            std::fs::remove_file(e.path()).map_err(|er| format!("cannot delete {name}: {er}"))?;
            n += 1;
        }
    }
    Ok(n)
}

pub(crate) fn open_folder() -> Result<(), String> {
    let dir = app_dir().ok_or("no app-data folder is set")?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program).arg(&dir).spawn().map(|_| ()).map_err(|e| format!("cannot open the file manager ({program}): {e}"))
}

struct Item {
    field: Field,
    kind: Kind,
    label: &'static str,
    note: &'static str,
    /// Top and height in design pixels from the top of the scrolled content.
    y: f32,
    h: f32,
    /// For an [`Kind::Entry`]: its index in the open drop-down.
    entry: usize,
}

struct Group {
    name: &'static str,
    y: f32,
    h: f32,
}

struct Section {
    name: &'static str,
    icon: usize,
    /// The middle of the big heading's capitals.
    head_y: f32,
}

struct Layout {
    items: Vec<Item>,
    groups: Vec<Group>,
    sections: Vec<Section>,
    /// The bottom of the last group.
    end: f32,
}

/// The drop-down choices of `f` as text, and the current one.
fn choices(f: Field, set: &Settings, skins: &[String]) -> (Vec<String>, usize) {
    match f {
        Field::FrameLimit => {
            let frames = set.frame_limit.choices_with_current();
            let at = frames.iter().position(|c| *c == set.frame_limit).unwrap();
            (FrameLimit::labels(&frames, None), at)
        }
        Field::Display => (DisplayMode::CHOICES.iter().map(|c| c.label().to_string()).collect(), DisplayMode::CHOICES.iter().position(|c| *c == set.display).unwrap_or(0)),
        Field::Presentation => (Presentation::CHOICES.iter().map(|c| c.label().to_string()).collect(), Presentation::CHOICES.iter().position(|c| *c == set.presentation).unwrap_or(0)),
        Field::StatsStyle => (vec!["Details beside the playfield".to_string(), "FPS box, hover for details".to_string()], usize::from(set.stats_style.min(1))),
        Field::Controls => (Controls::CHOICES.iter().map(|c| c.label().to_string()).collect(), Controls::CHOICES.iter().position(|c| *c == set.controls).unwrap_or(0)),
        _ => {
            let mut v = vec!["lazer's selected skin".to_string()];
            v.extend(skins.iter().cloned());
            let at = set.skin.as_ref().and_then(|n| skins.iter().position(|s| s == n)).map_or(0, |i| i + 1);
            (v, at)
        }
    }
}

fn choose(f: Field, i: usize, skins: &[String]) {
    match f {
        Field::FrameLimit => {
            if let Some(c) = FrameLimit::CHOICES.get(i) {
                settings::update(|s| s.frame_limit = *c);
            }
        }
        Field::Display => {
            if let Some(c) = DisplayMode::CHOICES.get(i) {
                settings::update(|s| s.display = *c);
            }
        }
        Field::Presentation => {
            if let Some(c) = Presentation::CHOICES.get(i) {
                settings::update(|s| s.presentation = *c);
            }
        }
        Field::StatsStyle => {
            settings::update(|s| s.stats_style = i.min(1) as u8);
        }
        Field::Controls => {
            if let Some(c) = Controls::CHOICES.get(i) {
                settings::update(|s| s.controls = *c);
            }
        }
        _ => {
            let name = if i == 0 { None } else { skins.get(i - 1).cloned() };
            settings::update(|s| s.skin = name);
        }
    }
}

fn layout(open: Option<Field>, set: &Settings, skins: &[String], query: &str) -> Layout {
    let (mut items, mut groups, mut sections) = (Vec::new(), Vec::new(), Vec::new());
    let mut y = FIRST_GROUP_Y;
    for (name, icon, gdefs) in SECTIONS {
        let shown = |gname: &str, defs: &[Def]| defs.iter().any(|d| matches(query, d.2, gname, name));
        if !gdefs.iter().any(|(g, d)| shown(g, d)) {
            continue;
        }
        sections.push(Section { name, icon: *icon, head_y: y - BIG_ABOVE });
        for (gname, all) in *gdefs {
            let defs: Vec<Def> = all.iter().filter(|d| matches(query, d.2, gname, name)).copied().collect();
            if defs.is_empty() {
                continue;
            }
            let gy = y;
            let mut iy = gy + GROUP_HEAD;
            for (field, kind, label, note) in defs {
                let h = if kind == Kind::Button { BTN_ROW_H } else { ROW_H };
                items.push(Item { field, kind, label, note, y: iy, h, entry: 0 });
                iy += h;
                if kind == Kind::Dropdown && open == Some(field) {
                    for k in 0..choices(field, set, skins).0.len() {
                        items.push(Item { field, kind: Kind::Entry, label: "", note: "", y: iy, h: OPT_H, entry: k });
                        iy += OPT_H;
                    }
                }
            }
            groups.push(Group { name: gname, y: gy, h: iy - gy });
            y = iy + GROUP_GAP;
        }
        y += SECTION_GAP - GROUP_GAP;
    }
    Layout { items, groups, sections, end: y - SECTION_GAP }
}

/// Slider range, step and the text of its value.
fn slider(f: Field, s: &Settings) -> (f64, f64, f64, f64, String) {
    match f {
        Field::Master => (0.0, 1.0, 0.01, f64::from(s.master), format!("{:.0}%", s.master * 100.0)),
        Field::Music => (0.0, 1.0, 0.01, f64::from(s.music), format!("{:.0}%", s.music * 100.0)),
        Field::Effects => (0.0, 1.0, 0.01, f64::from(s.hitsound), format!("{:.0}%", s.hitsound * 100.0)),
        Field::Offset => (-200.0, 200.0, 1.0, s.offset_ms, format!("{:+.0} ms", s.offset_ms)),
        Field::Dim => (0.0, 1.0, 0.01, f64::from(s.dim), format!("{:.0}%", s.dim * 100.0)),
        _ => (0.1, 2.0, 0.01, f64::from(s.cursor_size), format!("{:.2}x", s.cursor_size)),
    }
}

/// A slider's new value is a change (the snapped value differs from the current one).
fn slider_changed(cur: f64, v: f64) -> bool {
    (cur - v).abs() > 1e-6
}

/// Sets a slider live (in memory, heard and seen at once). The file is written when the drag ends.
fn set_slider(f: Field, v: f64) {
    if !slider_changed(slider(f, &settings::current()).3, v) {
        return;
    }
    settings::update_live(|s| match f {
        Field::Master => s.master = v as f32,
        Field::Music => s.music = v as f32,
        Field::Effects => s.hitsound = v as f32,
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

fn load_torus(r: &mut Renderer) -> Option<Fonts> {
    // The pictures were decoded on workers by `ui_assets::warm_up`; this only uploads them.
    let up = |r: &mut Renderer, name: &'static str| BmFont::upload(r, ui_assets::font_data(name)?);
    Some(Fonts { light: up(r, "Torus-Light")?, regular: up(r, "Torus-Regular")?, semi: up(r, "Torus-SemiBold")?, bold: up(r, "Torus-Bold")? })
}

/// FontAwesome from the user's stable fonts, registered once per process.
fn icon_font() -> Option<FontId> {
    static F: OnceLock<Option<FontId>> = OnceLock::new();
    *F.get_or_init(|| {
        let dir = ui_assets::font_dir()?;
        osu_render::register_font(&std::fs::read(dir.join("FontAwesome.ttf")).ok()?, false)
    })
}

/// What the panel draws with. Aller when the user's stable fonts are there, else the Torus fonts.
struct Fx {
    aller: Option<Aller>,
    icons: Option<FontId>,
    torus: Option<Fonts>,
    /// Stable's `back-button-layer` picture and its size in design pixels.
    back: Option<(SpriteId, [f32; 2])>,
}

fn load_fx(r: &mut Renderer) -> Fx {
    let aller = ui_assets::aller();
    let torus = if aller.is_none() { load_torus(r) } else { None };
    // shortcut: the back button picture is stable art read from `.assets/stable-skin`; without it a drawn shape stands in.
    let back = (|| {
        let dir = ui_assets::font_dir()?.parent()?.join("stable-skin");
        let im = image::open(dir.join("back-button-layer@2x.png")).ok()?.to_rgba8();
        let (w, h) = im.dimensions();
        let id = r.add_image(im.as_raw(), w, h)?;
        Some((id, [w as f32, h as f32]))
    })();
    Fx { aller, icons: icon_font(), torus, back }
}

pub struct Options {
    open: bool,
    /// 0 (hidden) to 1 (in), eased on show.
    slide: f32,
    /// Scroll in design pixels, eased towards `target`.
    scroll: f32,
    target: f32,
    fx: Option<Fx>,
    fx_tried: bool,
    /// The design scale and the window size of the last paint (events are placed by it).
    scale: f32,
    size: (f32, f32),
    last: Option<Instant>,
    drag: Option<Field>,
    /// A key row waiting for a key.
    capture: Option<Field>,
    /// The drop-down that is open.
    dropdown: Option<Field>,
    fps_entry: Option<settings::FpsEntry>,
    skins: Vec<String>,
    /// A note under the title (an error, a refused key).
    message: Option<String>,
    /// The search text.
    query: String,
    /// Where the search caret sat at the last paint (window pixels), for the IME candidate window.
    search_caret: Option<(osu_ui::Vec2, osu_ui::Vec2)>,
    /// The IME composition being composed into the search box (shown after `query`, with its selection underlined),
    /// as the stable song search shows it (`osu_menu::Menu::ime_preedit`).
    ime_composition: String,
    /// The IME selection inside `ime_composition`, in characters.
    ime_selection: (usize, usize),
    /// An empty preedit was held back one step: the window sends one right before every commit, and only a
    /// following non-commit event (the IME disabling) makes it the cancellation it looks like.
    ime_pending_empty: bool,
}

/// One paint of the search line (see `Options::search_line`): the text to show, the IME selection's underline
/// span and the caret offset, the last two in design pixels from the text's left edge.
struct SearchLine {
    text: String,
    underline: Option<(f32, f32)>,
    caret: f32,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            open: false,
            slide: 0.0,
            scroll: 0.0,
            target: 0.0,
            fx: None,
            fx_tried: false,
            scale: 1.0,
            size: (1280.0, 720.0),
            last: None,
            drag: None,
            capture: None,
            dropdown: None,
            fps_entry: None,
            skins: Vec::new(),
            message: None,
            query: String::new(),
            search_caret: None,
            ime_composition: String::new(),
            ime_selection: (0, 0),
            ime_pending_empty: false,
        }
    }
}

fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn with_alpha(c: Color, a: f32) -> Color {
    [c[0], c[1], c[2], c[3] * a]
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
        self.end_drag();
        self.capture = None;
        self.fps_entry = None;
        self.dropdown = None;
        self.message = None;
        self.ime_composition.clear();
        self.ime_selection = (0, 0);
        self.ime_pending_empty = false;
        self.last = Some(Instant::now());
        if open && self.skins.is_empty() {
            self.skins = settings::skin_names();
        }
    }

    fn lay(&self) -> Layout {
        layout(self.dropdown, &settings::current(), &self.skins, &self.query)
    }

    /// The panel's left edge in pixels (it slides in from the left).
    fn left(&self) -> f32 {
        -(1.0 - ease(self.slide)) * PANEL_R * self.scale
    }

    pub fn in_panel(&self, p: [f32; 2]) -> bool {
        p[0] < self.left() + PANEL_R * self.scale
    }

    fn max_scroll(&self, lay: &Layout) -> f32 {
        // The last group can come up to a quarter of the way up the window, as in stable.
        (lay.end + 250.0 - self.size.1 / self.scale).max(0.0)
    }

    /// Window pixels to design pixels: x from the panel's left edge, y in the scrolled content.
    fn to_design(&self, p: [f32; 2]) -> [f32; 2] {
        [(p[0] - self.left()) / self.scale, p[1] / self.scale + self.scroll]
    }

    // ---- text ---------------------------------------------------------------------------------------------------

    /// Width in design pixels of `s` at stable base size `base`.
    fn width(&self, base: u16, w: W, s: &str) -> f32 {
        match &self.fx {
            Some(Fx { aller: Some(a), .. }) => osu_render::text_width(a.font(w), base, s) * UNIT,
            Some(Fx { torus: Some(f), .. }) => {
                let f = match w {
                    W::Light => &f.light,
                    W::Regular => &f.regular,
                    W::Semi => &f.semi,
                    W::Bold => &f.bold,
                };
                f.width(s, base as f32 * UNIT)
            }
            _ => s.chars().count() as f32 * base as f32 * UNIT * 0.5,
        }
    }

    /// Text at design x and screen y (the middle of the capitals), stable base size `base`.
    #[allow(clippy::too_many_arguments)]
    fn tx(&self, scene: &mut Scene, x: f32, cy: f32, base: u16, w: W, color: Color, align: Align, s: &str) {
        let k = self.scale;
        let (px, py) = (self.left() + x * k, cy * k);
        match &self.fx {
            Some(Fx { aller: Some(a), .. }) => {
                let unit = UNIT * k;
                scene.stable_text(a.font(w), base, unit, [px, py + 0.365 * base as f32 * unit], color, align, s);
            }
            Some(Fx { torus: Some(f), .. }) => {
                let f = match w {
                    W::Light => &f.light,
                    W::Regular => &f.regular,
                    W::Semi => &f.semi,
                    W::Bold => &f.bold,
                };
                let clean: String = s.chars().map(|c| if c == ' ' || f.has(c) { c } else { '?' }).collect();
                f.draw_mid(scene, [px, py], base as f32 * UNIT * k, color, align, &clean);
            }
            _ => scene.text([px, py - base as f32 * UNIT * k * 0.57], base as f32 * UNIT * k, color, align, s),
        }
    }

    /// A FontAwesome glyph centred on design x and screen y, `base` stable pixels big.
    fn icon(&self, scene: &mut Scene, x: f32, cy: f32, base: u16, color: Color, ch: char) {
        let Some(Fx { icons: Some(f), .. }) = &self.fx else { return };
        let k = self.scale;
        let unit = UNIT * k;
        let mut b = [0u8; 4];
        // FontAwesome's glyphs centre about 0.36 em above the baseline.
        scene.stable_text(*f, base, unit, [self.left() + x * k, cy * k + 0.36 * base as f32 * unit], color, Align::Center, ch.encode_utf8(&mut b));
    }

    // ---- geometry -----------------------------------------------------------------------------------------------

    /// A slider's track, left and right in design x.
    fn track(&self, it: &Item) -> (f32, f32) {
        (X_TEXT + self.width(17, W::Regular, it.label) + 16.0, 684.0)
    }

    /// A drop-down's box left edge in design x.
    fn box_left(&self, it: &Item) -> f32 {
        X_TEXT + self.width(17, W::Regular, it.label) + 18.0
    }

    fn slider_value_at(&self, it: &Item, dx: f32, s: &Settings) -> f64 {
        let (lo, hi, step, _, _) = slider(it.field, s);
        let (l, r) = self.track(it);
        let t = f64::from(((dx - l) / (r - l)).clamp(0.0, 1.0));
        let v = lo + (hi - lo) * t;
        ((v / step).round() * step).clamp(lo, hi)
    }

    fn item_of(&self, lay: &Layout, field: Field) -> Option<usize> {
        lay.items.iter().position(|i| i.field == field && i.kind != Kind::Entry)
    }

    /// The icon strip's icon centres in screen design y.
    fn icon_y(i: usize) -> f32 {
        176.0 + 90.1 * i as f32
    }

    /// The section whose icon is lit: the last one whose heading has come up past the middle of the window.
    fn active_section(&self, lay: &Layout) -> usize {
        let mut a = 0;
        for (i, s) in lay.sections.iter().enumerate() {
            if s.head_y - self.scroll < 540.0 {
                a = i;
            }
        }
        a
    }

    // ---- events -------------------------------------------------------------------------------------------------

    /// The pointer moved (window pixels). A drag follows it.
    pub fn pointer_moved(&mut self, p: [f32; 2]) {
        if let Some(f) = self.drag {
            let lay = self.lay();
            if let Some(i) = self.item_of(&lay, f) {
                let s = settings::current();
                let v = self.slider_value_at(&lay.items[i], self.to_design(p)[0], &s);
                set_slider(f, v);
            }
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
        self.fps_entry = None;
        self.message = None;
        let k = self.scale;
        let [dx, dy] = self.to_design(p);
        let sy = p[1] / k;
        // The back button.
        if dx < 130.0 && sy >= 998.0 {
            self.set_open(false);
            return true;
        }
        let lay = self.lay();
        // The strip: jump to a section.
        if dx < STRIP_W {
            for (i, sec) in lay.sections.iter().enumerate() {
                if (sy - Self::icon_y(sec.icon)).abs() < 45.0 {
                    self.target = (sec.head_y - 150.0).clamp(0.0, self.max_scroll(&lay));
                    let _ = i;
                }
            }
            return true;
        }
        let set = settings::current();
        let open_before = self.dropdown;
        self.dropdown = None;
        for it in &lay.items {
            if dy < it.y || dy >= it.y + it.h {
                continue;
            }
            match it.kind {
                Kind::Slider => {
                    let (l, r) = self.track(it);
                    if dx >= l - 12.0 && dx <= r + 12.0 {
                        self.drag = Some(it.field);
                        let v = self.slider_value_at(it, dx, &set);
                        set_slider(it.field, v);
                    }
                }
                Kind::Check => {
                    match it.field {
                        Field::Exclusive => settings::update(|s| s.exclusive_audio = !s.exclusive_audio),
                        Field::HitLighting => settings::update(|s| s.hit_lighting = !s.hit_lighting),
                        Field::LightenBreaks => settings::update(|s| s.lighten_during_breaks = !s.lighten_during_breaks),
                        Field::DisableMouse => settings::update(|s| s.disable_mouse_buttons = !s.disable_mouse_buttons),
                        Field::ShowLoader => settings::update(|s| s.show_loader = !s.show_loader),
                        Field::FastMode => settings::update(|s| s.fast_mode = !s.fast_mode),
                        Field::StableRules => settings::update(|s| s.stable_rules = !s.stable_rules),
                        Field::CheckUpdates => settings::update(|s| s.check_updates = !s.check_updates),
                        _ => settings::update(|s| s.raw_input = !s.raw_input),
                    };
                }
                Kind::Dropdown => {
                    if dx >= self.box_left(it) && open_before != Some(it.field) {
                        self.dropdown = Some(it.field);
                    }
                }
                Kind::Entry => {
                    if dx >= X_BOX_R - 360.0 {
                        if it.field == Field::FrameLimit && it.entry == set.frame_limit.choices_with_current().len() {
                            self.fps_entry = Some(settings::FpsEntry::default());
                        } else {
                            choose(it.field, it.entry, &self.skins);
                        }
                    }
                }
                Kind::Button => {
                    if (BTN_L..BTN_R).contains(&dx) && (it.y + 14.0..it.y + 54.0).contains(&dy) {
                        match it.field {
                            Field::OpenFolder => {
                                if let Err(e) = open_folder() {
                                    self.message = Some(e);
                                }
                            }
                            Field::ClearCache => {
                                self.message = Some(match osu_library::default_cache_dir().ok_or("no cache folder".to_string()).and_then(|d| clear_cache_in(&d)) {
                                    Ok(n) => format!("Cache cleared ({n} files); it is rebuilt at the next start."),
                                    Err(e) => e,
                                });
                            }
                            Field::ExportDiagnostics => {
                                let mut shown = None;
                                crate::diag::export_and_reveal(|m| shown = Some(m));
                                self.message = shown;
                            }
                            f => self.capture = Some(f),
                        }
                    }
                }
            }
        }
        true
    }

    pub fn release(&mut self) {
        self.end_drag();
    }

    /// A drag ends: the slider's value is written to the settings file (it moved live without writing).
    fn end_drag(&mut self) {
        if self.drag.take().is_some() {
            settings::save_now();
        }
    }

    pub fn wheel(&mut self, lines: f32) {
        if self.open {
            self.target -= lines * NOTCH;
            let lay = self.lay();
            self.target = self.target.clamp(0.0, self.max_scroll(&lay));
        }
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
            KeyCode::Escape => {
                if !self.ime_composition.is_empty() {
                    // Cancelling the composition first (where the IME does not eat the key itself and send the
                    // cancellation as `ime_disabled`): the committed query is untouched.
                    self.ime_disabled();
                } else if self.dropdown.is_some() {
                    self.dropdown = None;
                } else if !self.query.is_empty() {
                    // LEAD: stable clears the search text first and closes on the next Escape.
                    self.set_query(String::new());
                } else {
                    self.set_open(false);
                }
            }
            KeyCode::Backspace => {
                let mut q = self.query.clone();
                q.pop();
                self.set_query(q);
            }
            KeyCode::PageDown => self.wheel(-8.0),
            KeyCode::PageUp => self.wheel(8.0),
            KeyCode::ArrowDown => self.wheel(-2.0),
            KeyCode::ArrowUp => self.wheel(2.0),
            _ => {}
        }
        true
    }

    /// Replaces the search text; the list starts again from the top.
    fn set_query(&mut self, q: String) {
        self.query = q;
        self.dropdown = None;
        self.target = 0.0;
        self.scroll = 0.0;
    }

    /// The search text.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// A key went down while the panel is open, with the text it makes (if any). Returns true: the panel takes every
    /// key, so the screens behind never see it. A key row waiting for a key gets the key, not the text.
    pub fn key_event(&mut self, code: KeyCode, text: Option<&str>, ctrl: bool) -> bool {
        if let Some(entry) = &mut self.fps_entry {
            if entry.key(code, text.filter(|_| !ctrl)) {
                self.fps_entry = None;
            }
            return true;
        }
        let capturing = self.capture.is_some();
        self.key(code);
        if !capturing && !ctrl && self.open {
            for c in text.unwrap_or("").chars().filter(|c| !c.is_control()) {
                if self.query.chars().count() < QUERY_MAX && !(c == ' ' && (self.query.is_empty() || self.query.ends_with(' '))) {
                    let mut q = self.query.clone();
                    q.push(c);
                    self.set_query(q);
                }
            }
        }
        true
    }

    /// One IME preedit for the search box (the search caret is always at the end, so the composition replaces the
    /// previous one at the end of the query; `cursor` is winit's byte selection inside `text`). An empty preedit
    /// is held back one step, as in the stable song search (`osu_menu::Menu::ime_preedit`): the window sends one
    /// right before every commit, and only a following non-commit event makes it the cancellation it looks like.
    pub fn ime_preedit(&mut self, text: &str, cursor: Option<(usize, usize)>) {
        if !self.open || self.capture.is_some() || self.fps_entry.is_some() {
            self.ime_pending_empty = false;
            self.ime_composition.clear();
            self.ime_selection = (0, 0);
            return;
        }
        if text.is_empty() {
            self.ime_pending_empty = true;
            return;
        }
        self.ime_pending_empty = false;
        self.ime_selection = match cursor {
            Some((start, end)) => {
                // winit's cursor bytes are char boundaries; floor anyway so a stray offset cannot panic
                let to_chars = |byte: usize| {
                    let mut byte = byte.min(text.len());
                    while byte > 0 && !text.is_char_boundary(byte) {
                        byte -= 1;
                    }
                    text[..byte].chars().count()
                };
                let start = to_chars(start);
                (start, to_chars(end).max(start))
            }
            None => {
                let n = text.chars().count();
                (n, n)
            }
        };
        self.ime_composition = text.to_string();
    }

    /// The IME was disabled (the composition cancelled): whatever was being composed is dropped, never committed.
    pub fn ime_disabled(&mut self) {
        self.ime_pending_empty = false;
        self.ime_composition.clear();
        self.ime_selection = (0, 0);
    }

    /// An IME commit for the search box: the confirmed text joins the query like typed text, without consuming a
    /// key capture, and the composition it came from is gone. The composition itself is drawn by the paint, after
    /// the query with its selection underlined (see `search_line`), as in the stable song search.
    pub fn ime_commit(&mut self, text: &str) {
        self.ime_disabled();
        if let Some(entry) = &mut self.fps_entry {
            entry.type_digits(text);
            return;
        }
        if !self.open || self.capture.is_some() {
            return;
        }
        for c in text.chars().filter(|c| !c.is_control()) {
            if self.query.chars().count() < QUERY_MAX && !(c == ' ' && (self.query.is_empty() || self.query.ends_with(' '))) {
                let mut q = self.query.clone();
                q.push(c);
                self.set_query(q);
            }
        }
    }

    /// What the search line shows: the committed query with the composition after it (or the placeholder when both
    /// are empty), the composition selection's underline span and the caret's offset from the text's left edge, in
    /// design pixels. The caret sits at the selection's start while composing, at the end of the shown text otherwise.
    fn search_line(&self) -> SearchLine {
        let comp_byte = |chars: usize| self.ime_composition.char_indices().nth(chars).map_or(self.ime_composition.len(), |(b, _)| b);
        let composing = !self.ime_composition.is_empty();
        let shown = if self.query.is_empty() && !composing {
            "Type to search!".to_string()
        } else {
            format!("{}{}", self.query, self.ime_composition)
        };
        let (sel0, sel1) = (self.ime_selection.0.min(self.ime_composition.chars().count()), self.ime_selection.1.min(self.ime_composition.chars().count()));
        let caret = if composing {
            self.width(25, W::Light, &format!("{}{}", self.query, &self.ime_composition[..comp_byte(sel0)]))
        } else {
            self.width(25, W::Light, &shown)
        };
        let underline = if composing && sel1 > sel0 {
            let a = self.width(25, W::Light, &format!("{}{}", self.query, &self.ime_composition[..comp_byte(sel0)]));
            let b = self.width(25, W::Light, &format!("{}{}", self.query, &self.ime_composition[..comp_byte(sel1)]));
            Some((a, b))
        } else {
            None
        };
        SearchLine { text: shown, underline, caret }
    }

    /// The IME candidate-window rectangle at the search caret, as last painted (window pixels).
    pub fn ime_rect(&self) -> Option<(osu_ui::Vec2, osu_ui::Vec2)> {
        if self.open { self.search_caret } else { None }
    }

    /// The search caret's rectangle in window pixels for a paint at search-line design y `sy`, scale `k` and
    /// caret offset `caret` (design pixels from the text's left edge, see `search_line`).
    fn caret_rect(&self, sy: f32, k: f32, caret: f32) -> (osu_ui::Vec2, osu_ui::Vec2) {
        (osu_ui::v2(self.left() + (300.0 + caret) * k, sy * k), osu_ui::v2(2.0 * k, 25.0 * k))
    }

    // ---- drawing ------------------------------------------------------------------------------------------------

    /// Draws the panel. `pointer` is the window pixel under the pointer.
    pub fn paint(&mut self, scene: &mut Scene, r: &mut Renderer, pointer: [f32; 2]) {
        if !self.fx_tried {
            self.fx = Some(load_fx(r));
            self.fx_tried = true;
        }
        let now = Instant::now();
        let dt = self.last.map_or(0.0, |l| (now - l).as_secs_f32());
        self.last = Some(now);
        let step = dt / SLIDE_S;
        self.slide = if self.open { (self.slide + step).min(1.0) } else { (self.slide - step).max(0.0) };
        let (w, h) = r.size();
        self.size = (w as f32, h as f32);
        let k = (w as f32 / 1920.0).min(h as f32 / 1080.0).max(0.2);
        self.scale = k;
        let lay = self.lay();
        let max = self.max_scroll(&lay);
        self.target = self.target.clamp(0.0, max);
        // Smooth scroll: the shown scroll chases the target.
        self.scroll = if (self.target - self.scroll).abs() < 0.3 { self.target } else { self.scroll + (self.target - self.scroll) * (1.0 - (-dt * 16.0).exp()) };
        self.scroll = self.scroll.clamp(0.0, max);
        if !self.visible() {
            return;
        }
        let set = settings::current();
        let sc = self.scroll;
        let left = self.left();
        let win_h = h as f32;
        let hot_dx = (pointer[0] - left) / k;
        let hot_dy = pointer[1] / k + sc;
        scene.set_window_space(true);
        // The strip (black) and the panel (black at 70 %) over the screen as it is.
        scene.rect([left, 0.0], [STRIP_W * k, win_h], rgb8(8, 8, 8));
        scene.rect([left + STRIP_W * k, 0.0], [(PANEL_R - STRIP_W) * k, win_h], [0.0, 0.0, 0.0, 0.7]);

        // The big section headings, bright once they are past the middle of the window.
        let active = self.active_section(&lay);
        for sec in &lay.sections {
            let y = sec.head_y - sc;
            if !(-60.0..1140.0).contains(&y) {
                continue;
            }
            let a = 1.0 - 0.6 * smoothstep(500.0, 565.0, y);
            self.tx(scene, 675.0, y, 32, W::Light, with_alpha(HEADING_BLUE, a), Align::Right, sec.name);
        }
        // Title, subtitle and the search line scroll with the content.
        self.tx(scene, 397.5, 111.0 - sc, 27, W::Light, WHITE, Align::Center, "Options");
        let (sub, col) = match &self.message {
            Some(m) => (m.as_str(), rgb8(255, 140, 140)),
            None => ("Change the way osu! behaves", PINK),
        };
        self.tx(scene, 397.5, 151.0 - sc, 19, W::Light, col, Align::Center, sub);

        for g in &lay.groups {
            let y = g.y - sc;
            if y + g.h < -10.0 || y > 1090.0 {
                continue;
            }
            scene.rect([left + X_LINE * k, y * k], [4.0 * k, g.h * k], [1.0, 1.0, 1.0, 0.17]);
            self.tx(scene, X_TEXT, y + 12.5, 17, W::Bold, WHITE, Align::Left, g.name);
        }
        for it in &lay.items {
            let y = it.y - sc;
            if y + it.h < -10.0 || y > 1090.0 {
                continue;
            }
            self.paint_item(scene, it, y, &set, [hot_dx, hot_dy]);
        }

        // The darker band the search line sits in once the content has scrolled under it.
        let band = 0.5 * smoothstep(40.0, 110.0, sc);
        if band > 0.0 {
            scene.rect([left + STRIP_W * k, 0.0], [(PANEL_R - STRIP_W) * k, 90.0 * k], [0.0, 0.0, 0.0, band]);
        }
        // Search: it sticks to the top.
        let sy = (244.5 - sc).max(43.0);
        self.icon(scene, 273.5, sy + 3.5, 27, WHITE, '\u{f002}');
        let line = self.search_line();
        self.tx(scene, 300.0, sy, 25, W::Light, WHITE, Align::Left, &line.text);
        // The IME composition's selection is underlined, just under the baseline (as in the stable song search).
        if let Some((a, b)) = line.underline
            && b > a
        {
            scene.rect([left + (300.0 + a) * k, (sy + 14.0) * k], [(b - a) * k, 2.0 * k], [1.0, 1.0, 1.0, 0.8]);
        }
        self.search_caret = Some(self.caret_rect(sy, k, line.caret));

        // The strip: icons, the lit one white, with the pink marker; icons of sections this client has no settings for
        // are drawn dimmer.
        for (i, ch) in ICONS.iter().enumerate() {
            let cy = Self::icon_y(i);
            let lit = lay.sections.get(active).is_some_and(|s| s.icon == i);
            let has = SECTIONS.iter().any(|s| s.1 == i);
            let c = if lit { WHITE } else if has { [0.647, 0.647, 0.647, 1.0] } else { [0.647, 0.647, 0.647, 0.4] };
            self.icon(scene, 44.0, cy + 0.5, 23, c, *ch);
            if lit {
                scene.rect([left + (STRIP_W - 9.0) * k, (cy - 41.5) * k], [9.0 * k, 90.0 * k], PINK);
            }
        }
        self.paint_back(scene, [hot_dx, pointer[1] / k]);
        // A slider's value, while it is hovered or dragged (stable shows it in a tool tip).
        for it in lay.items.iter().filter(|i| i.kind == Kind::Slider) {
            let y = it.y - sc;
            let (l, rr) = self.track(it);
            let over = hot_dy >= it.y && hot_dy < it.y + it.h && hot_dx >= l - 12.0 && hot_dx <= rr + 12.0;
            if self.drag == Some(it.field) || over {
                let (lo, hi, _, v, text) = slider(it.field, &set);
                let kx = l + (rr - l) * ((v - lo) / (hi - lo)) as f32;
                let tw = self.width(14, W::Regular, &text) + 16.0;
                let ty = y + ROW_H / 2.0 - 30.0;
                scene.pill([left + kx * k, ty * k], [tw * k, 22.0 * k], 0.0, 3.0 * k, [0.0, 0.0, 0.0, 0.85], 1.0 * k, [1.0, 1.0, 1.0, 0.25], 0.0, 0.0, Blend::Alpha);
                self.tx(scene, kx, ty, 14, W::Regular, WHITE, Align::Center, &text);
            }
        }
        scene.set_window_space(false);
    }

    fn paint_item(&self, scene: &mut Scene, it: &Item, y: f32, set: &Settings, hot: [f32; 2]) {
        let k = self.scale;
        let left = self.left();
        let over = hot[0] >= STRIP_W && hot[0] < PANEL_R && hot[1] >= it.y && hot[1] < it.y + it.h;
        let mid = y + it.h / 2.0;
        let note = |this: &Self, scene: &mut Scene, ny: f32, al: Align, x: f32| {
            if !it.note.is_empty() {
                this.tx(scene, x, ny, 10, W::Regular, GREY, al, it.note);
            }
        };
        match it.kind {
            Kind::Check => {
                if over {
                    scene.rect([left + STRIP_W * k, y * k], [(PANEL_R - STRIP_W) * k, it.h * k], [0.03, 0.03, 0.03, 0.97]);
                }
                let on = match it.field {
                    Field::Exclusive => set.exclusive_audio,
                    Field::HitLighting => set.hit_lighting,
                    Field::LightenBreaks => set.lighten_during_breaks,
                    Field::DisableMouse => set.disable_mouse_buttons,
                    Field::ShowLoader => set.show_loader,
                    Field::FastMode => set.fast_mode,
                    Field::StableRules => set.stable_rules,
                    Field::CheckUpdates => set.check_updates,
                    _ => set.raw_input,
                };
                let fill = if on { PINK } else { [0.0; 4] };
                scene.pill([left + X_CHECK * k, mid * k], [17.0 * k, 17.0 * k], 0.0, 8.5 * k, fill, 2.0 * k, PINK, 0.0, 0.0, Blend::Alpha);
                self.tx(scene, X_CHECK_LABEL, mid - 3.0, 17, W::Regular, WHITE, Align::Left, it.label);
                note(self, scene, mid, Align::Right, X_BOX_R);
            }
            Kind::Slider => {
                if over {
                    scene.rect([left + STRIP_W * k, y * k], [(PANEL_R - STRIP_W) * k, it.h * k], [0.03, 0.03, 0.03, 0.97]);
                }
                let (lo, hi, _, v, _) = slider(it.field, set);
                self.tx(scene, X_TEXT, mid, 17, W::Regular, WHITE, Align::Left, it.label);
                let (l, r) = self.track(it);
                let t = ((v - lo) / (hi - lo)) as f32;
                let kx = l + (r - l) * t;
                scene.rect([left + l * k, (mid - 1.0) * k], [(r + 4.0 - l) * k, 2.0 * k], with_alpha(PINK, 0.85));
                scene.rect([left + l * k, (mid - 1.0) * k], [(kx - l) * k, 2.0 * k], PINK);
                scene.pill([left + kx * k, mid * k], [22.0 * k, 22.0 * k], 0.0, 11.0 * k, [0.0; 4], 2.0 * k, PINK, 0.0, 0.0, Blend::Alpha);
                note(self, scene, y + 5.0, Align::Right, X_BOX_R);
            }
            Kind::Dropdown => {
                if over {
                    scene.rect([left + STRIP_W * k, y * k], [(PANEL_R - STRIP_W) * k, it.h * k], [0.03, 0.03, 0.03, 0.97]);
                }
                self.tx(scene, X_TEXT, mid, 17, W::Regular, WHITE, Align::Left, it.label);
                let bl = self.box_left(it);
                scene.rect([left + bl * k, (mid - 15.5) * k], [(X_BOX_R - bl) * k, 32.0 * k], [0.0, 0.0, 0.0, 0.5]);
                let (names, at) = choices(it.field, set, &self.skins);
                let open = self.dropdown == Some(it.field);
                let mut shown = names.get(at).cloned().unwrap_or_default();
                if it.field == Field::FrameLimit && let Some(entry) = &self.fps_entry {
                    shown = entry.label();
                }
                while shown.chars().count() > 3 && self.width(18, W::Regular, &shown) > X_BOX_R - bl - 56.0 {
                    shown.pop();
                }
                self.tx(scene, bl + 4.0, mid + 1.0, 18, W::Regular, WHITE, Align::Left, &shown);
                scene.chevron([left + 665.0 * k, (mid + 1.0) * k], if open { -std::f32::consts::FRAC_PI_2 } else { std::f32::consts::FRAC_PI_2 }, 16.0 * k, 4.0 * k, WHITE, Blend::Alpha);
                note(self, scene, y + 5.0, Align::Right, X_BOX_R);
            }
            Kind::Entry => {
                let bl = X_BOX_R - 360.0;
                let (names, at) = choices(it.field, set, &self.skins);
                let hov = over && hot[0] >= bl;
                scene.rect([left + bl * k, y * k], [(X_BOX_R - bl) * k, it.h * k], [0.0, 0.0, 0.0, if hov { 0.8 } else { 0.6 }]);
                let name = names.get(it.entry).map_or("", |n| n.as_str());
                let c = if it.entry == at { PINK } else { WHITE };
                self.tx(scene, bl + 8.0, mid, 17, W::Regular, c, Align::Left, name);
            }
            Kind::Button => {
                let (top, bh) = (y + 14.0, 40.0);
                let waiting = self.capture == Some(it.field);
                let btn_over = hot[0] >= BTN_L && hot[0] < BTN_R && hot[1] >= it.y + 14.0 && hot[1] < it.y + 54.0;
                let c = if waiting { BACK_PINK } else if btn_over { BUTTON_HOT } else { BUTTON };
                scene.pill([left + (BTN_L + BTN_R) / 2.0 * k, (top + bh / 2.0) * k], [(BTN_R - BTN_L) * k, bh * k], 0.0, 2.0 * k, c, 1.0 * k, [0.0, 0.0, 0.0, 0.25], 0.0, 0.0, Blend::Alpha);
                // Stable's top gradient (captures + skin `button-middle`): 0.84 of the flat colour rising to flat over 16 px to the flat rgb8(14,132,165) (`.assets/stable-options` 02, 03, 08); hover unmeasured.
                for i in 0..if waiting { 0 } else { 16u32 } {
                    let f = 0.84 + 0.16 * i as f32 / 15.0;
                    scene.rect([left + (BTN_L + 1.0) * k, (top + i as f32) * k], [(BTN_R - BTN_L - 2.0) * k, k], [c[0] * f, c[1] * f, c[2] * f, 1.0]);
                }
                let text = match it.field {
                    Field::KeyLeft | Field::KeyRight if waiting => format!("{}: press a key", it.label),
                    Field::KeyLeft => format!("{}: {}", it.label, set.key_left.label),
                    Field::KeyRight => format!("{}: {}", it.label, set.key_right.label),
                    _ => it.label.to_string(),
                };
                self.tx(scene, (BTN_L + BTN_R) / 2.0, top + bh / 2.0, 17, W::Regular, WHITE, Align::Center, &text);
            }
        }
    }

    /// Stable's pink `back` button at the bottom left (always on top of the strip).
    fn paint_back(&self, scene: &mut Scene, hot: [f32; 2]) {
        let k = self.scale;
        let left = self.left();
        let (x, y, w, h) = (0.0, 998.0, 130.0, 63.0);
        let over = hot[0] >= 0.0 && hot[0] < w && hot[1] >= y;
        let c = if over { rgb8(255, 96, 178) } else { BACK_PINK };
        match self.fx.as_ref().and_then(|f| f.back) {
            Some((id, [pw, ph])) => {
                // The picture's opaque part is 313 x 88 of 320 x 116 (as the song menu draws it): stretch that part over the button.
                let (sw, sh) = (w * pw / 313.0, h * ph / 88.0);
                scene.image(id, [left + (x + sw / 2.0) * k, (y + sh / 2.0) * k], [sw * k, sh * k], 0.0, c, Blend::Alpha);
            }
            None => scene.rect([left + x * k, y * k], [(w - 8.0) * k, h * k], c),
        }
        let (cx, cy) = (20.0, y + h / 2.0 - 0.5);
        scene.disc([left + cx * k, cy * k], 15.0 * k, WHITE, WHITE, Blend::Alpha);
        scene.chevron([left + (cx - 1.0) * k, cy * k], std::f32::consts::PI, 13.0 * k, 3.0 * k, c, Blend::Alpha);
        self.tx(scene, 55.0, cy + 1.5, 20, W::Light, WHITE, Align::Left, "back");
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
        let lay = layout(None, &Settings::default(), &[], "");
        for w in lay.items.windows(2) {
            assert!(w[0].y + w[0].h <= w[1].y + 1e-3, "{:?} overlaps {:?}", w[0].field, w[1].field);
        }
        for f in [Field::Master, Field::Music, Field::Effects, Field::Offset, Field::Exclusive, Field::FrameLimit, Field::Display, Field::Presentation, Field::Controls, Field::Dim, Field::CursorSize, Field::Skin, Field::KeyLeft, Field::KeyRight, Field::RawInput, Field::DisableMouse, Field::HitLighting, Field::LightenBreaks, Field::ShowLoader, Field::StableRules, Field::CheckUpdates, Field::OpenFolder, Field::ClearCache, Field::ExportDiagnostics] {
            assert!(lay.items.iter().any(|r| r.field == f), "{f:?}");
        }
    }

    #[test]
    fn first_group_and_heading_sit_where_stable_puts_them() {
        let lay = layout(None, &Settings::default(), &[], "");
        // Stable at scroll 0: the first group's line starts at 405 and the big heading is 64.5 above it.
        assert_eq!(lay.groups[0].y, 405.0);
        assert!((lay.sections[0].head_y - (405.0 - 64.5)).abs() < 1e-3);
    }

    #[test]
    fn custom_fps_appears_in_the_stable_dropdown_and_typing_skips_search() {
        let set = Settings { frame_limit: FrameLimit::Fps(165), ..Settings::default() };
        let (items, at) = choices(Field::FrameLimit, &set, &[]);
        assert_eq!(items[at], "165 fps");
        assert_eq!(items.last().unwrap(), "Custom FPS...");
        let mut o = Options::default();
        o.set_open(true);
        o.fps_entry = Some(settings::FpsEntry::default());
        o.key_event(KeyCode::Digit1, Some("165"), false);
        assert!(o.fps_entry.as_ref().unwrap().label().contains("165"));
        o.key_event(KeyCode::Escape, None, false);
        assert!(o.fps_entry.is_none() && o.is_open() && o.query().is_empty());
    }

    #[test]
    fn open_dropdown_adds_entries() {
        let skins = vec!["a".to_string(), "b".to_string()];
        let closed = layout(None, &Settings::default(), &skins, "");
        let open = layout(Some(Field::Skin), &Settings::default(), &skins, "");
        assert_eq!(open.items.len(), closed.items.len() + 3);
        assert!(open.end > closed.end);
    }

    fn shown(q: &str) -> (Vec<&'static str>, Vec<&'static str>, Vec<&'static str>) {
        let lay = layout(None, &Settings::default(), &[], q);
        (lay.items.iter().map(|i| i.label).collect(), lay.groups.iter().map(|g| g.name).collect(), lay.sections.iter().map(|s| s.name).collect())
    }

    #[test]
    fn search_filters_rows_and_hides_empty_headings() {
        // A label word, any case.
        let (rows, groups, secs) = shown("OFFS");
        assert_eq!(rows, ["Universal offset:"]);
        assert_eq!(groups, ["OFFSET ADJUSTMENT"]);
        assert_eq!(secs, ["AUDIO"]);
        // A sub-heading name shows all its rows.
        let (rows, groups, _) = shown("volume");
        assert_eq!(rows, ["Master:", "Music:", "Effect:"]);
        assert_eq!(groups, ["VOLUME"]);
        // A section name shows all its groups.
        let (rows, groups, secs) = shown("input");
        assert_eq!(rows, ["Raw input", "Disable mouse buttons during gameplay", "Left key", "Right key"]);
        assert_eq!(groups, ["MOUSE", "KEYBOARD"]);
        assert_eq!(secs, ["INPUT"]);
        // Several words must all match.
        assert_eq!(shown("raw input").0, ["Raw input"]);
        assert_eq!(shown("  raw   zzz ").0, Vec::<&str>::new());
        // Nothing typed (or only spaces): everything.
        assert_eq!(shown("").0.len(), shown("   ").0.len());
        let (rows, _, secs) = shown("zzz");
        assert!(rows.is_empty() && secs.is_empty());
        // The first group of what is left sits where stable puts the first group.
        assert_eq!(layout(None, &Settings::default(), &[], "skin").groups[0].y, 405.0);
    }

    #[test]
    fn typing_edits_the_search_and_escape_clears_before_closing() {
        let mut o = Options::default();
        o.set_open(true);
        o.key_event(KeyCode::KeyS, Some("s"), false);
        o.key_event(KeyCode::KeyK, Some("K"), false);
        o.key_event(KeyCode::Space, Some(" "), false);
        assert_eq!(o.query(), "sK ");
        o.key_event(KeyCode::KeyA, Some("a"), true); // Ctrl+A is not text
        assert_eq!(o.query(), "sK ");
        o.key_event(KeyCode::Backspace, Some("\u{8}"), false);
        assert_eq!(o.query(), "sK");
        o.key_event(KeyCode::Escape, None, false);
        assert_eq!(o.query(), "");
        assert!(o.is_open(), "the first Escape only clears the text");
        o.key_event(KeyCode::Escape, None, false);
        assert!(!o.is_open());
    }

    #[test]
    fn ime_composition_shows_after_the_query_underlined_with_the_caret_at_its_selection() {
        let mut o = Options::default();
        o.set_open(true);
        o.set_query("vo".into());
        // A three-character composition; winit's selection is the first character, in bytes.
        o.ime_preedit("あいう", Some((0, 3)));
        assert_eq!(o.query(), "vo", "composing does not commit anything");
        let line = o.search_line();
        assert_eq!(line.text, "voあいう");
        let whole = o.width(25, W::Light, "vo");
        assert_eq!(line.caret, whole, "the caret sits at the composition selection's start");
        let (a, b) = line.underline.expect("the selection is underlined");
        assert_eq!(a, whole);
        assert!(b > a, "the underline spans the selected character");
        assert_eq!(b, o.width(25, W::Light, "voあ"));
        // The candidate window rect paint stores is at that caret (panel slid fully in).
        o.slide = 1.0;
        let (pos, size) = o.caret_rect(43.0, 2.0, line.caret);
        assert_eq!(pos.x, (300.0 + whole) * 2.0);
        assert_eq!(pos.y, 86.0);
        assert_eq!((size.x, size.y), (4.0, 50.0));
        o.search_caret = Some((pos, size));
        assert_eq!(o.ime_rect(), Some((pos, size)));
        o.set_open(false);
        assert_eq!(o.ime_rect(), None, "no candidate window while the panel is closed");
        assert!(o.ime_composition.is_empty(), "closing drops the composition");
    }

    #[test]
    fn ime_preedit_selection_bytes_floor_to_characters() {
        let mut o = Options::default();
        o.set_open(true);
        o.ime_preedit("あいう", Some((4, 7)));
        assert_eq!(o.ime_selection, (1, 2));
        o.ime_preedit("ab", None);
        assert_eq!(o.ime_selection, (2, 2), "no cursor leaves the caret at the end");
        assert_eq!(o.search_line().underline, None, "an empty selection has no underline");
    }

    #[test]
    fn ime_commit_enters_its_text_and_clears_the_composition() {
        let mut o = Options::default();
        o.set_open(true);
        o.set_query("vo".into());
        o.ime_preedit("あ", Some((0, 3)));
        // The window sends an empty preedit right before the commit: held back, the composition still shows.
        o.ime_preedit("", None);
        assert_eq!(o.ime_composition, "あ");
        o.ime_commit("あ");
        assert_eq!(o.query(), "voあ");
        assert!(o.ime_composition.is_empty());
        let line = o.search_line();
        assert_eq!(line.text, "voあ");
        assert_eq!(line.caret, o.width(25, W::Light, "voあ"), "the caret is at the end of the committed text");
    }

    #[test]
    fn ime_disabled_and_escape_cancel_the_composition_without_touching_the_query() {
        let mut o = Options::default();
        o.set_open(true);
        o.set_query("ab".into());
        o.ime_preedit("c", None);
        o.ime_disabled();
        assert!(o.ime_composition.is_empty());
        assert_eq!(o.query(), "ab");
        o.ime_preedit("c", None);
        o.key_event(KeyCode::Escape, None, false);
        assert!(o.ime_composition.is_empty(), "Escape cancels the composition first");
        assert_eq!(o.query(), "ab", "and does not clear the committed query");
        assert!(o.is_open());
    }

    #[test]
    fn ime_preedit_is_refused_while_a_key_row_waits_for_a_key() {
        let mut o = Options::default();
        o.set_open(true);
        o.capture = Some(Field::KeyLeft);
        o.ime_preedit("c", None);
        assert!(o.ime_composition.is_empty());
        o.ime_commit("c");
        assert_eq!(o.query(), "", "a commit does not consume a key capture either");
    }

    #[test]
    fn escape_closes_a_dropdown_before_clearing_the_text() {
        let mut o = Options::default();
        o.set_open(true);
        o.key_event(KeyCode::KeyF, Some("f"), false);
        o.dropdown = Some(Field::FrameLimit);
        o.key_event(KeyCode::Escape, None, false);
        assert!(o.dropdown.is_none());
        assert_eq!(o.query(), "f");
        o.key_event(KeyCode::Escape, None, false);
        assert_eq!(o.query(), "");
        assert!(o.is_open());
    }

    #[test]
    fn a_key_row_waiting_for_a_key_does_not_take_text() {
        let mut o = Options::default();
        o.set_open(true);
        o.capture = Some(Field::KeyLeft);
        o.key_event(KeyCode::KeyC, Some("c"), false);
        assert_eq!(o.query(), "");
        assert!(o.capture.is_none());
    }

    #[test]
    fn clear_cache_deletes_only_osu_rs_index_files() {
        let d = std::env::temp_dir().join(format!("osu-rs-clear-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("sub")).unwrap();
        for f in ["lazer-index-00ff.bin", "skin-index-00ff.bin", "other.bin", "lazer-index-1.txt", "notes.txt"] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        std::fs::write(d.join("sub").join("lazer-index-2.bin"), b"x").unwrap();
        assert_eq!(clear_cache_in(&d), Ok(2));
        let mut left: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["lazer-index-1.txt", "notes.txt", "other.bin", "sub"]);
        assert!(d.join("sub").join("lazer-index-2.bin").exists());
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(clear_cache_in(&d), Ok(0));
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
        let lay = layout(None, &Settings::default(), &[], "");
        let it = &lay.items[o.item_of(&lay, Field::Offset).unwrap()];
        let (l, rr) = o.track(it);
        let s = Settings::default();
        // The middle of the track is 0 ms; a third of the way in is -66.67, snapped to a whole ms.
        assert_eq!(o.slider_value_at(it, (l + rr) / 2.0, &s), 0.0);
        let v = o.slider_value_at(it, l + (rr - l) / 3.0, &s);
        assert_eq!(v, v.round());
        assert_eq!(o.slider_value_at(it, rr + 500.0, &s), 200.0);
    }
}

#[cfg(test)]
mod slider_tests {
    use super::slider_changed;

    #[test]
    fn an_unchanged_snapped_value_is_not_a_change() {
        assert!(!slider_changed(0.5, 0.5));
        assert!(!slider_changed(f64::from(0.37f32), 0.37f32 as f64));
        assert!(slider_changed(0.5, 0.51));
    }
}
