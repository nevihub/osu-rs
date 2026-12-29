//! The look of osu! stable's song select: its fonts (Aller, from the user's own stable install) and its default skin
//! pictures, found in the local asset folders at run time.
//!
//! Stable lays everything out in a 1366 x 768 space (`base`) and scales it by `height / 768` (1.40625 at 1080p). Text
//! is made at a small base pixel size with the font's hinted advances and scaled up with the picture, which is why
//! [`osu_render::Scene::stable_text`] works the same way.
//!
//! Folders looked for, in order: `$OSU_RS_ASSETS`, then `.assets` in the working folder, next to the executable, and up
//! from both, then this crate's own repository root. Fonts are in `fonts/`, pictures in `stable-skin/`. Nothing here is
//! in git. When a file is missing the menu draws with the bundled font and plain shapes, and says so once on stderr.

use osu_render::{Color, FontId, LazyImage};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};

fn candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(v) = std::env::var_os("OSU_RS_ASSETS") {
        out.push(PathBuf::from(v));
    }
    let mut starts: Vec<PathBuf> = Vec::new();
    if let Ok(d) = std::env::current_dir() {
        starts.push(d);
    }
    if let Ok(e) = std::env::current_exe()
        && let Some(p) = e.parent()
    {
        starts.push(p.to_path_buf());
    }
    starts.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")));
    for s in starts {
        let mut d: Option<&Path> = Some(&s);
        while let Some(dir) = d {
            out.push(dir.join(".assets"));
            d = dir.parent();
        }
    }
    out
}

fn find_dir(sub: &str) -> Option<PathBuf> {
    candidates().into_iter().map(|c| c.join(sub)).find(|p| p.is_dir())
}

/// The three Aller weights stable uses.
#[derive(Clone, Copy, Debug)]
pub struct StableFonts {
    pub light: FontId,
    pub regular: FontId,
    pub bold: FontId,
    /// FontAwesome, for the small icons (chat bubbles).
    pub icons: Option<FontId>,
}

fn load_fonts() -> Option<StableFonts> {
    let dir = find_dir("fonts")?;
    let load = |name: &str| -> Option<FontId> {
        let bytes = std::fs::read(dir.join(name)).ok()?;
        osu_render::register_font(&bytes, true)
    };
    let light = load("Aller-Light.ttf")?;
    let regular = load("Aller-Regular.ttf")?;
    let bold = load("Aller-Bold.ttf")?;
    // Characters Aller lacks (Japanese and so on): the bundled font draws what it can; the rest is shown as nothing.
    if let Ok(b) = std::fs::read(dir.join("Exo2-Regular.ttf"))
        && let Some(exo) = osu_render::register_font(&b, false)
    {
        for f in [light, regular, bold] {
            osu_render::set_font_fallback(f, exo);
        }
    }
    let icons = std::fs::read(dir.join("FontAwesome.ttf")).ok().and_then(|b| osu_render::register_font(&b, false));
    Some(StableFonts { light, regular, bold, icons })
}

/// The fonts, loaded once per process.
pub fn fonts() -> Option<StableFonts> {
    static F: OnceLock<Option<StableFonts>> = OnceLock::new();
    *F.get_or_init(|| {
        let f = load_fonts();
        if f.is_none() {
            eprintln!("osu-menu: Aller fonts not found in .assets/fonts; text uses the bundled font");
        }
        f
    })
}

/// One picture: its handle and its size in base pixels.
#[derive(Clone, Copy, Debug)]
pub struct Pic {
    pub img: LazyImage,
    pub size: [f32; 2],
}

/// Pictures by name (`menu-button-background`, `star`...). The default art comes from `.assets/stable-skin`; the app may
/// replace pictures with the user's skin through [`set_override`].
#[derive(Default)]
struct Pics {
    map: HashMap<String, Option<Pic>>,
}

fn pics() -> &'static Mutex<Pics> {
    static P: OnceLock<Mutex<Pics>> = OnceLock::new();
    P.get_or_init(|| Mutex::new(Pics::default()))
}

fn skin_dir() -> Option<&'static PathBuf> {
    static D: OnceLock<Option<PathBuf>> = OnceLock::new();
    D.get_or_init(|| {
        let d = find_dir("stable-skin");
        if d.is_none() {
            eprintln!("osu-menu: stable skin pictures not found in .assets/stable-skin; the menu draws plain shapes");
        }
        d
    })
    .as_ref()
}

fn load_png(dir: &Path, name: &str) -> Option<Pic> {
    // `@2x` pictures are twice the base size.
    for (suffix, k) in [("@2x", 2.0f32), ("", 1.0)] {
        let Ok(bytes) = std::fs::read(dir.join(format!("{name}{suffix}.png"))) else { continue };
        let Ok(im) = image::load_from_memory(&bytes) else { continue };
        let im = im.into_rgba8();
        let (w, h) = im.dimensions();
        let img = osu_render::register_image(im.into_raw(), w, h)?;
        return Some(Pic { img, size: [w as f32 / k, h as f32 / k] });
    }
    None
}

/// The picture called `name`, or `None` when neither an override nor the default art has it.
pub fn pic(name: &str) -> Option<Pic> {
    let mut g = pics().lock().ok()?;
    if let Some(p) = g.map.get(name) {
        return *p;
    }
    let p = skin_dir().and_then(|d| load_png(d, name));
    g.map.insert(name.to_string(), p);
    p
}

/// Bumped whenever a picture is replaced, so a [`PicCache`] knows to start again.
static GENERATION: AtomicU32 = AtomicU32::new(0);

/// Pictures looked up by a menu so far, so that drawing a frame takes no lock (`pic` locks the registry). Filled on first
/// use of a name and emptied when a picture is replaced.
#[derive(Default)]
pub(crate) struct PicCache {
    generation: u32,
    entries: Vec<(String, Option<Pic>)>,
}

impl PicCache {
    pub(crate) fn get(&mut self, name: &str) -> Option<Pic> {
        let g = GENERATION.load(Ordering::Acquire);
        if g != self.generation {
            self.entries.clear();
            self.generation = g;
        }
        if let Some((_, p)) = self.entries.iter().find(|(n, _)| n == name) {
            return *p;
        }
        let p = pic(name);
        self.entries.push((name.to_string(), p));
        p
    }
}

/// The skin's `SongSelectActiveText` / `SongSelectInactiveText` colours (`skin.ini` `[Colours]`, set by the app
/// through [`set_song_select_colours`]); `None` on either side means the skin does not set it.
fn song_colours() -> &'static Mutex<(Option<Color>, Option<Color>)> {
    static C: OnceLock<Mutex<(Option<Color>, Option<Color>)>> = OnceLock::new();
    C.get_or_init(|| Mutex::new((None, None)))
}

/// Gives the menu the skin's song-select text colours (`None` keeps that side's default).
pub fn set_song_select_colours(active: Option<Color>, inactive: Option<Color>) {
    if let Ok(mut c) = song_colours().lock() {
        *c = (active, inactive);
    }
}

/// The resolved song-select text colours: the skin's, or the defaults stable's default skin shows (measured on
/// `.assets/stable-ref/2026-12-15/default/1-song-select.png`: black text on the selected panel, white elsewhere).
pub fn song_select_colours() -> (Color, Color) {
    let (active, inactive) = song_colours().lock().map(|c| *c).unwrap_or((None, None));
    (active.unwrap_or([0.0, 0.0, 0.0, 1.0]), inactive.unwrap_or([1.0, 1.0, 1.0, 1.0]))
}

/// Drops every skin picture given with [`set_override`] (and the default art looked up so far, which reloads on next
/// use), so another skin's pictures can be given without the last skin's left behind where the new one has none.
pub fn clear_overrides() {
    if let Ok(mut g) = pics().lock() {
        g.map.clear();
        GENERATION.fetch_add(1, Ordering::Release);
    }
    if let Ok(mut c) = song_colours().lock() {
        *c = (None, None);
    }
}

/// Replaces (or adds) the picture `name` with RGBA pixels from the user's skin. `scale` is 2 for an `@2x` file, else 1:
/// the size in base pixels is the pixel size over it.
pub fn set_override(name: &str, rgba: Vec<u8>, w: u32, h: u32, scale: f32) {
    let Some(img) = osu_render::register_image(rgba, w, h) else { return };
    if let Ok(mut g) = pics().lock() {
        g.map.insert(name.to_string(), Some(Pic { img, size: [w as f32 / scale, h as f32 / scale] }));
        GENERATION.fetch_add(1, Ordering::Release);
    }
}
