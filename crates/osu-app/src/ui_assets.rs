//! What the menu, pause, fail and results screens draw with: Torus fonts (read from the local asset folder), a solid
//! star made here, and pictures of the user's skin (with lazer's classic skin as the fall-back) for rank letters,
//! judgement icons and mod icons.
//!
//! The skin files are decoded once and cached until a play begins (then they are dropped and re-decoded lazily
//! when a screen needs them again); each window uploads them again to its own renderer.

use osu_menu::Img;
use osu_render::{Align, BmFont, BmFontData, Color, Renderer, Scene};
use osu_skin::{Colour, SkinStack, Texture};
use std::cell::Cell;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};

/// Skin pictures the screens use.
const SKIN_PICTURES: &[&str] = &[
    "selection-mod-easy",
    "selection-mod-hardrock",
    "selection-mod-hidden",
    "selection-mod-halftime",
    "selection-mod-doubletime",
    "ranking-title",
    "ranking-perfect",
    "hit300",
    "hit100",
    "hit50",
    "hit0",
    "hit300g",
    "hit100k",
    // The results screen's panel, graph, labels, buttons and two mod icons the menu list lacks.
    "ranking-panel",
    "ranking-graph",
    "ranking-maxcombo",
    "ranking-accuracy",
    "unpause",
    "cursor",
    "cursormiddle",
    "pause-continue",
    "pause-retry",
    "pause-back",
    "pause-replay",
    "pause-overlay",
    "fail-background",
    "selection-mod-nofail",
    "selection-mod-autoplay",
];

/// The skin's rank letters. Only the rank actually shown is ever uploaded ([`UiAssets::ensure_rank`]):
/// eight letters at up to 800 x 1000 texels each (azer8dawn) are several MiB for one drawn picture.
/// Decoded with the rest, kept CPU-side in [`UiAssets::rank_art`].
const RANK_PICTURES: &[&str] = &["ranking-X", "ranking-XH", "ranking-S", "ranking-SH", "ranking-A", "ranking-B", "ranking-C", "ranking-D"];

/// Pictures the pause and fail screens draw (and the menu's mod icons and cursor): the ones a play keeps
/// resident ([`UiAssets::restore_pause_pictures`]) while everything else leaves the GPU for the play's
/// length and pumps back before results open. Everything else in `SKIN_PICTURES` is results-only.
const PAUSE_PICTURES: &[&str] = &["selection-mod-easy", "selection-mod-hardrock", "selection-mod-hidden", "selection-mod-halftime", "selection-mod-doubletime", "selection-mod-nofail", "selection-mod-autoplay", "unpause", "cursor", "cursormiddle", "pause-continue", "pause-retry", "pause-back", "pause-replay", "pause-overlay", "fail-background"];

/// The characters of the skin's score font the results screen draws.
pub const SCORE_GLYPHS: &str = "0123456789,.%x";

/// Most frames of the skin's animated `menu-back` button that are looked for.
const BACK_FRAMES_MAX: usize = 120;

/// What the skin stack gave: pictures by name, the names the user's own skin supplies (not its fall-back), the score
/// font's glyphs and the `menu-back` frames. Cloned out of the cache on demand (every picture is a shared `Arc`).
#[derive(Clone)]
struct SkinArt {
    pics: HashMap<&'static str, Arc<Texture>>,
    user: std::collections::HashSet<&'static str>,
    /// Menu pictures the skin hides with a 1x1 picture (stable hides the element then; the menu must not fall
    /// back to its default art for these).
    hidden: std::collections::HashSet<&'static str>,
    glyphs: HashMap<char, Arc<Texture>>,
    /// The score font's `ScoreOverlap` from `skin.ini` (lazer: `LegacySpriteText.Spacing` is minus this).
    score_overlap: f32,
    /// The skin's version is above 1.0: lazer's ranking panel then lays the score out at scale 1.3 with
    /// spacing +2 instead of 1.05 with spacing `-ScoreOverlap` (`LegacyRankingPanel`).
    score_new_layout: bool,
    back: Vec<Arc<Texture>>,
    /// `SongSelectActiveText` / `SongSelectInactiveText` from `skin.ini` `[Colours]` (stable only; lazer never
    /// reads them), for the song-select panel text.
    song_active: Option<Colour>,
    song_inactive: Option<Colour>,
}

/// Skin pictures only the song menu draws (it takes them through `osu_menu::set_skin_picture`).
const MENU_PICTURES: &[&str] = &[
    "star",
    "star2",
    "cursor",
    "cursormiddle",
    "selection-mod-easy",
    "selection-mod-nofail",
    "selection-mod-halftime",
    "selection-mod-hardrock",
    "selection-mod-suddendeath",
    "selection-mod-doubletime",
    "selection-mod-hidden",
    "selection-mod-flashlight",
    "selection-mod-relax",
    "selection-mod-relax2",
    "selection-mod-spunout",
    "selection-mod-autoplay",
    "selection-mod-scorev2",
    // stable: the song-select pieces the menu already drew from its default skin (`draw.rs`), now in the user's
    // skin when it has them: the list panels, the bottom-bar buttons (and their `-over` forms), the back button,
    // the bottom bar itself, the group tabs and the mode icon. Matched to `.assets/stable-ref/2026-12-15/<skin>`.
    "menu-button-background",
    "selection-mode",
    "selection-mode-over",
    "selection-mods",
    "selection-mods-over",
    "selection-random",
    "selection-random-over",
    "selection-options",
    "selection-options-over",
    "menu-back",
    "button-left",
    "button-middle",
    "button-right",
    "songselect-bottom",
    "selection-tab",
    "mode-osu-small",
    "ranking-XH-small",
    "ranking-X-small",
    "ranking-SH-small",
    "ranking-S-small",
    "ranking-A-small",
    "ranking-B-small",
    "ranking-C-small",
    "ranking-D-small",
];

/// At most this many results pictures one [`UiAssets::pump_results`] call uploads, so no frame carries the whole
/// results art (a direct play's one-frame upload measured ~500 ms; see `results_art_pump` in the tests).
pub const RESULTS_PER_PUMP_MAX: usize = 4;

/// The skin's decoded pictures, cached until gameplay begins: entering a play clears it (see
/// [`clear_skin_art_cache`]) so the decoded CPU pixels do not sit beside the play's GPU pages, and the next
/// screen that needs the art re-decodes it lazily. A 1 x 1 picture is a skin hiding the element on purpose; for
/// the screens that is the same as no picture (the stable art or a drawn shape stands in), except `cursormiddle`,
/// which skins hide so often that the hiding is kept.
static SKIN_ART_CACHE: Mutex<Option<SkinArt>> = Mutex::new(None);

/// Drops the cached decoded skin pictures (called when a play begins). Pictures already uploaded to a renderer
/// keep their GPU copies; the next decode happens only when a screen asks again.
pub(crate) fn clear_skin_art_cache() {
    if let Ok(mut art) = SKIN_ART_CACHE.lock() {
        *art = None;
    }
}

/// A per-process skin choice set by tests instead of the `OSU_RS_UI_SKIN` environment variable (tests must not
/// mutate the process environment). Read once, when the cached skin art is first decoded.
static SKIN_CHOICE_FOR_TESTS: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Sets the skin folder or name [`decode_skin_art`] uses in place of lazer's selected skin, and drops the cached
/// art so the next [`UiAssets::load`] decodes the new skin (a test may compare several skins in one process).
pub fn set_skin_choice_for_tests(choice: impl Into<String>) {
    *SKIN_CHOICE_FOR_TESTS.lock().expect("skin choice lock") = Some(choice.into());
    clear_skin_art_cache();
    SKIN_CHOICE_GENERATION.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
}

/// The cached skin art, decoding it first when the cache is empty (after a play cleared it). The decode runs
/// under the lock, as `OnceLock::get_or_init` made concurrent callers wait; the clone out is `Arc`s only.
fn skin_art() -> SkinArt {
    let mut art = SKIN_ART_CACHE.lock().expect("skin art cache lock");
    if art.is_none() {
        *art = Some(decode_skin_art());
    }
    art.as_ref().expect("just decoded").clone()
}

/// The cached skin art when another path already decoded it (`None` after a play cleared the cache).
fn skin_art_cached() -> Option<SkinArt> {
    SKIN_ART_CACHE.lock().ok().and_then(|art| art.clone())
}

/// Decodes the skin art from the files (the work [`skin_art`] caches; a play's results decode runs it on a thread).
fn decode_skin_art() -> SkinArt {
    let mut art = SkinArt { pics: HashMap::new(), user: Default::default(), hidden: Default::default(), glyphs: HashMap::new(), score_overlap: 0.0, score_new_layout: false, back: Vec::new(), song_active: None, song_inactive: None };
    // `OSU_RS_UI_SKIN` (test hook, or `set_skin_choice_for_tests`): a skin folder or name for these pictures
    // instead of lazer's selected skin.
    let choice = SKIN_CHOICE_FOR_TESTS.lock().expect("skin choice lock").clone().or_else(|| std::env::var("OSU_RS_UI_SKIN").ok()).or_else(|| crate::settings::current().skin);
    let Ok(Some(p)) = crate::legacy::pick(choice.as_deref()) else { return art };
    let stack = SkinStack::new(p.user, p.fallback);
    for name in SKIN_PICTURES.iter().chain(MENU_PICTURES).chain(RANK_PICTURES) {
        if art.pics.contains_key(name) {
            continue;
        }
        if let Ok(Some(t)) = stack.texture(name) {
            if t.value.is_placeholder() && *name != "cursormiddle" {
                if MENU_PICTURES.contains(name) {
                    art.hidden.insert(*name);
                }
            } else {
                if t.layer == 0 {
                    art.user.insert(*name);
                }
                art.pics.insert(*name, t.value);
            }
        }
    }
    // lazer: LegacyGlyphStore: the score font's glyph is `<ScorePrefix>-<char>`.
    let score_font = stack.font(osu_skin::Font::Score);
    art.score_overlap = score_font.overlap;
    art.score_new_layout = stack.version() > 1.0;
    let prefix = score_font.prefix;
    for c in SCORE_GLYPHS.chars() {
        if let Ok(Some(g)) = stack.glyph(&prefix, c, None) {
            art.glyphs.insert(c, g.value);
        }
    }
    // stable: `SongSelectActiveText` / `SongSelectInactiveText` (`[Colours]`), through the chain like the score
    // font above; the menu falls back to its default text colours when neither skin sets them.
    art.song_active = stack.custom_colour("SongSelectActiveText").map(|l| l.value);
    art.song_inactive = stack.custom_colour("SongSelectInactiveText").map(|l| l.value);
    // `menu-back-0`, `menu-back-1`, ... until one is missing.
    for i in 0..BACK_FRAMES_MAX {
        match stack.texture(&format!("menu-back-{i}")) {
            Ok(Some(t)) => art.back.push(t.value),
            _ => break,
        }
    }
    // A skin with only the plain `menu-back` (no frames: Cinia, azer8dawn in the 2026-12-15 captures) draws that
    // one picture on the results screen, as song select's `draw_menu_back` does; the default skin has neither,
    // so its pink button stands. (`pics` holds no placeholder-hidden picture.)
    if art.back.is_empty()
        && let Some(t) = art.pics.get("menu-back")
    {
        art.back.push(std::sync::Arc::clone(t));
    }
    art
}

fn skin_pictures() -> HashMap<&'static str, Arc<Texture>> {
    skin_art().pics
}

/// The decoded rank letters of `art`, for [`UiAssets::ensure_rank`].
fn rank_arts(art: &SkinArt) -> HashMap<&'static str, Arc<Texture>> {
    RANK_PICTURES.iter().filter_map(|&n| art.pics.get(n).map(|t| (n, Arc::clone(t)))).collect()
}

/// Whether every menu-back frame is the same size, so one reserved slot can hold each in turn.
fn back_uniform(frames: &[Arc<Texture>]) -> bool {
    frames.windows(2).all(|w| w[0].width == w[1].width && w[0].height == w[1].height)
}

/// The sizes the menu-back upload plans for: one frame (the slot) where the frames are uniform, every frame
/// where they are not.
fn back_plan_sizes(frames: &[Arc<Texture>]) -> Vec<(u32, u32)> {
    if back_uniform(frames) {
        frames.first().map_or_else(Vec::new, |t| vec![(t.width, t.height)])
    } else {
        frames.iter().map(|t| (t.width, t.height)).collect()
    }
}

/// Reads the skin's pictures on a helper thread, so that it overlaps with the window and GPU start-up (the first
/// caller of [`skin_pictures`] would otherwise do it on the window thread).
pub fn warm_up() {
    warm_up_with_backend(osu_render::RenderConfig::default().backend);
}

/// The song menu's warm-up: under Presentation=Lazer only the GPU instance and adapter are prewarmed. The stable art
/// (the skin's pictures, the four Torus bitmap fonts) is read when something asks for it, so a run that never draws it
/// holds none of it.
pub fn warm_up_menu(backend: osu_render::BackendPreference) {
    if crate::settings::presentation() == crate::settings::Presentation::Lazer {
        static ONCE: std::sync::Once = std::sync::Once::new();
        if !ONCE.is_completed() {
            ONCE.call_once(|| {});
            osu_render::Renderer::prewarm(backend);
        }
    } else {
        warm_up_with_backend(backend);
    }
}

/// A direct play's warm-up: under Presentation=Lazer only the GPU prewarm runs, and the Torus decode threads
/// only when Aller is missing (the results decode runs near the map's end, see `play_ui`).
pub fn warm_up_direct(backend: osu_render::BackendPreference) {
    if crate::settings::presentation() != crate::settings::Presentation::Lazer {
        warm_up_with_backend(backend);
        return;
    }
    static ONCE: std::sync::Once = std::sync::Once::new();
    if ONCE.is_completed() {
        return;
    }
    ONCE.call_once(|| {});
    osu_render::Renderer::prewarm(backend);
    std::thread::Builder::new().name("aller-decode".into()).spawn(|| {
        if aller().is_none() {
            for name in FONT_NAMES {
                std::thread::Builder::new().name("torus-decode".into()).spawn(move || {
                    font_data(name);
                }).ok();
            }
        }
    }).ok();
}

/// Like [`warm_up`], prewarming the GPU instance and adapter for the chosen `backend`.
pub fn warm_up_with_backend(backend: osu_render::BackendPreference) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    if ONCE.is_completed() {
        return;
    }
    ONCE.call_once(|| {});
    std::thread::Builder::new().name("skin-pictures".into()).spawn(|| {
        skin_pictures();
    }).ok();
    osu_render::Renderer::prewarm(backend);
    // The four Torus fonts decode (PNG and the smaller pictures) one thread each, ready when the renderer is.
    for name in FONT_NAMES {
        std::thread::Builder::new().name("torus-decode".into()).spawn(move || {
            font_data(name);
        }).ok();
    }
}

const FONT_NAMES: [&str; 4] = ["Torus-Light", "Torus-Regular", "Torus-SemiBold", "Torus-Bold"];

/// A Torus font's decoded pictures, made once per process (a caller waits when another thread is making them).
pub(crate) fn font_data(name: &'static str) -> Option<&'static BmFontData> {
    static CACHE: [OnceLock<Option<BmFontData>>; 4] = [OnceLock::new(), OnceLock::new(), OnceLock::new(), OnceLock::new()];
    let i = FONT_NAMES.iter().position(|n| *n == name)?;
    CACHE[i]
        .get_or_init(|| {
            let dir = crate::skin::asset_dir()?;
            let bin = std::fs::read(dir.join(format!("Fonts.Torus.{name}.bin"))).ok()?;
            let png = std::fs::read(dir.join(format!("Fonts.Torus.{name}_0.png"))).ok()?;
            BmFontData::decode(&bin, &png)
        })
        .as_ref()
}

/// Gives the song menu the user's skin pictures (`star`, `star2`, `cursor`, `cursormiddle`, the mod icons, the
/// stable song-select pieces and the `SongSelect*Text` colours); what the skin lacks stays the stable art. Once
/// per skin choice; the pictures are registered with the renderer lazily.
pub fn install_menu_pictures() {
    use std::sync::atomic::Ordering;
    static INSTALLED: Mutex<Option<u64>> = Mutex::new(None);
    let mut installed = INSTALLED.lock().unwrap_or_else(|e| e.into_inner());
    let current = SKIN_CHOICE_GENERATION.load(Ordering::Acquire);
    if *installed == Some(current) {
        return;
    }
    if installed.is_some() {
        osu_menu::clear_skin_pictures();
    }
    let art = skin_art();
    for name in MENU_PICTURES {
        if let Some(t) = art.pics.get(name) {
            osu_menu::set_skin_picture(name, t.rgba.to_vec(), t.width, t.height, t.scale);
        }
    }
    // Pictures the skin hides with a 1x1: give the menu a transparent 1x1 instead of its default art.
    for name in &art.hidden {
        osu_menu::set_skin_picture(name, vec![0, 0, 0, 0], 1, 1, 1.0);
    }
    // The animated back button's frames, as `menu-back-0`, `menu-back-1`, ... (the menu loops them; a skin with
    // only the plain `menu-back` above draws that instead).
    for (i, t) in art.back.iter().enumerate() {
        osu_menu::set_skin_picture(&format!("menu-back-{i}"), t.rgba.to_vec(), t.width, t.height, t.scale);
    }
    osu_menu::set_song_select_colours(art.song_active.map(|c| c.to_f32()), art.song_inactive.map(|c| c.to_f32()));
    *installed = Some(current);
}

/// Bumped when the skin choice changes ([`set_skin_choice_for_tests`]), so [`install_menu_pictures`] gives the menu the
/// new skin's pictures instead of keeping the first ones for the whole process.
static SKIN_CHOICE_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The Aller weights osu! stable draws its pause and results text with, from the user's own stable install
/// (`.assets/fonts`, found the way osu-menu's `look.rs` finds it). `None` without the files: the Torus fonts then draw.
#[derive(Clone, Copy)]
pub struct Aller {
    light: osu_render::FontId,
    regular: osu_render::FontId,
    bold: osu_render::FontId,
}

pub(crate) fn font_dir() -> Option<PathBuf> {
    let mut starts: Vec<PathBuf> = Vec::new();
    if let Some(v) = std::env::var_os("OSU_RS_ASSETS") {
        // Either the `.assets` folder itself or the folder above it.
        let v = PathBuf::from(v);
        starts.push(v.join("fonts"));
        starts.push(v.join(".assets").join("fonts"));
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(d) = std::env::current_dir() {
        roots.push(d);
    }
    if let Ok(e) = std::env::current_exe()
        && let Some(p) = e.parent()
    {
        roots.push(p.to_path_buf());
    }
    roots.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")));
    for r in roots {
        let mut d: Option<&Path> = Some(&r);
        while let Some(dir) = d {
            starts.push(dir.join(".assets").join("fonts"));
            d = dir.parent();
        }
    }
    starts.into_iter().find(|p| p.join("Aller-Regular.ttf").is_file())
}

impl Aller {
    /// The font of weight `w` (Semi draws as Bold, as on the pause screen).
    pub(crate) fn font(&self, w: W) -> osu_render::FontId {
        match w {
            W::Light => self.light,
            W::Regular => self.regular,
            W::Semi | W::Bold => self.bold,
        }
    }
}

/// Registers the Aller fonts with the renderer, once per process (the registry is global).
pub fn aller() -> Option<Aller> {
    static A: OnceLock<Option<Aller>> = OnceLock::new();
    *A.get_or_init(|| {
        let a = (|| {
            let dir = font_dir()?;
            let load = |name: &str| osu_render::register_font(&std::fs::read(dir.join(name)).ok()?, true);
            let (light, regular, bold) = (load("Aller-Light.ttf")?, load("Aller-Regular.ttf")?, load("Aller-Bold.ttf")?);
            // Characters Aller lacks (Japanese and so on) come from Exo 2 where it has them.
            if let Ok(b) = std::fs::read(dir.join("Exo2-Regular.ttf"))
                && let Some(exo) = osu_render::register_font(&b, false)
            {
                for f in [light, regular, bold] {
                    osu_render::set_font_fallback(f, exo);
                }
            }
            Some(Aller { light, regular, bold })
        })();
        if a.is_none() {
            crate::diag_warn!("ui: Aller fonts not found in .assets/fonts; pause and results use the Torus fonts");
        }
        a
    })
}

#[derive(Clone)]
pub struct UiFonts {
    pub light: BmFont,
    pub regular: BmFont,
    pub semi: BmFont,
    pub bold: BmFont,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum W {
    Light,
    Regular,
    Semi,
    Bold,
}

/// One results picture awaiting upload by [`UiAssets::pump_results`]. The menu-back frames travel as one item:
/// they upload as a single reserved slot ([`UiAssets::upload_back`]), not one picture per frame.
#[derive(Clone)]
enum ResultsItem {
    Pic(&'static str, Arc<Texture>),
    Glyph(char, Arc<Texture>),
    Back(Vec<Arc<Texture>>),
}

/// One window's uploaded fonts and pictures. Cloned for the menu's own stable screens (the clone shares the
/// uploaded fonts and pictures; it is not a second upload).
#[derive(Clone)]
pub struct UiAssets {
    pub fonts: Option<UiFonts>,
    pub star: Option<Img>,
    /// Skin pictures by name; `size` is the size to draw at (pixels over the picture's `@2x` scale).
    pub tex: HashMap<&'static str, Img>,
    /// The user's own skin supplies `ranking-panel`, so the results screen is laid out round that picture the way
    /// stable does.
    pub skin_results: bool,
    /// The score font's glyphs, for the skin's results screen.
    pub glyphs: HashMap<char, Img>,
    /// The score font's `ScoreOverlap` (`skin.ini` `[Fonts]`), in the glyphs' display pixels.
    pub score_overlap: f32,
    /// The skin's version is above 1.0 (lazer: `LegacyRankingPanel`'s new layout: score scale 1.3, spacing +2).
    pub score_new_layout: bool,
    /// Frames of the skin's `menu-back` button when they are not all one size (see `back_slot`): every frame
    /// uploaded, as before. Empty in the usual uniform case and when the skin has no `menu-back` (the
    /// default skin).
    pub back_frames: Vec<Img>,
    /// The menu-back slot in the usual case: one reserved picture holding the current frame (Aristia's 59
    /// `@2x` frames are ~25 MiB resident for one drawn picture; the slot is one frame). `back_art` keeps the
    /// decoded frames CPU-side and [`UiAssets::sync_back_frame`] rewrites the slot as the animation advances.
    pub back_slot: Option<Img>,
    /// The decoded menu-back frames behind `back_slot` (empty with the `back_frames` fall-back).
    pub back_art: Vec<Arc<Texture>>,
    /// Which frame `back_slot` currently holds.
    pub back_slot_frame: usize,
    /// The decoded rank letters (`RANK_PICTURES`), kept CPU-side until the shown rank uploads its one letter
    /// ([`UiAssets::ensure_rank`]); cleared with the results art while a play runs.
    pub rank_art: HashMap<&'static str, Arc<Texture>>,
    /// Whether the results art is uploaded (a `load_play` carries only the pause/fail fonts until the end).
    pub(crate) results_loaded: bool,
    /// Results pictures decoded but not yet uploaded, biggest first.
    results_queue: VecDeque<ResultsItem>,
    /// The background decode's channel, while its thread runs. The decoded copy is owned by the queue (Arcs),
    /// so pixels free as they upload; the shared cache is used only when another path already decoded it.
    results_rx: Option<Arc<Mutex<mpsc::Receiver<SkinArt>>>>,
    results_queue_built: bool,
    results_user_panel: bool,
    results_panel_ok: bool,
    /// Texels queued in all; past a 1024² page the pump presizes its pages (see `pump_results`).
    results_area: u64,
    /// Picture sizes queued, in upload order, for that presizing.
    results_sizes: Vec<(u32, u32)>,
    results_prepared: bool,
    /// Window pixels per stable base pixel while a screen that draws in stable's font is being built; 0 otherwise.
    unit: Cell<f32>,
}

fn load_font(r: &mut Renderer, name: &'static str) -> Option<BmFont> {
    BmFont::upload(r, font_data(name)?)
}

/// The sizes of one Torus font's four uploaded levels, from its page PNG's header: `BmFontData::decode`
/// (osu-render bmfont) uploads the page and its 0.5 / 0.25 / 0.125 resizes, rounded. If those scales
/// change, a plan made from these sizes only goes stale; placements stay correct.
fn torus_level_sizes(name: &'static str) -> Vec<(u32, u32)> {
    use std::io::Read;
    let Some(dir) = crate::skin::asset_dir() else { return Vec::new() };
    let Ok(mut f) = std::fs::File::open(dir.join(format!("Fonts.Torus.{name}_0.png"))) else { return Vec::new() };
    let mut head = [0u8; 24];
    if f.read_exact(&mut head).is_err() || &head[..8] != b"\x89PNG\r\n\x1a\n" {
        return Vec::new();
    }
    let (w, h) = (u32::from_be_bytes(head[16..20].try_into().expect("png width")), u32::from_be_bytes(head[20..24].try_into().expect("png height")));
    [1.0f32, 0.5, 0.25, 0.125].iter().map(|&s| (((w as f32 * s).round() as u32).max(1), ((h as f32 * s).round() as u32).max(1))).collect()
}

/// The four Torus bitmap fonts uploaded (their sixteen levels planned into right-sized pages first),
/// or `None` when any file is missing.
fn torus_fonts(r: &mut Renderer) -> Option<UiFonts> {
    let mut sizes: Vec<(u32, u32)> = Vec::new();
    for &name in &FONT_NAMES {
        sizes.extend(torus_level_sizes(name));
    }
    if !sizes.is_empty() {
        r.presize_image_pages(&sizes);
    }
    let fonts = (|| {
        Some(UiFonts {
            light: load_font(r, "Torus-Light")?,
            regular: load_font(r, "Torus-Regular")?,
            semi: load_font(r, "Torus-SemiBold")?,
            bold: load_font(r, "Torus-Bold")?,
        })
    })();
    r.set_full_image_pages(false);
    fonts
}

/// A solid white five-pointed star, 64 x 64, with soft edges.
fn star_pixels() -> Vec<u8> {
    const N: usize = 64;
    let pts: Vec<[f32; 2]> = (0..10)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
            let r = if i % 2 == 0 { 31.0 } else { 12.5 };
            [32.0 + r * a.cos(), 33.5 + r * a.sin()]
        })
        .collect();
    let inside = |x: f32, y: f32| {
        let mut c = false;
        let mut j = pts.len() - 1;
        for i in 0..pts.len() {
            let (a, b) = (pts[i], pts[j]);
            if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
                c = !c;
            }
            j = i;
        }
        c
    };
    let mut out = vec![255u8; N * N * 4];
    for y in 0..N {
        for x in 0..N {
            let mut hit = 0;
            for sy in 0..4 {
                for sx in 0..4 {
                    if inside(x as f32 + (sx as f32 + 0.5) / 4.0, y as f32 + (sy as f32 + 0.5) / 4.0) {
                        hit += 1;
                    }
                }
            }
            out[(y * N + x) * 4 + 3] = (hit * 255 / 16) as u8;
        }
    }
    out
}

impl UiAssets {
    pub fn load(r: &mut Renderer) -> UiAssets {
        let fonts = torus_fonts(r);
        if fonts.is_none() {
            crate::diag_warn!("ui: the Torus fonts are not in .assets/lazer; text uses the bundled font");
        }
        let art = skin_art();
        let pics = skin_pictures();
        // Biggest first, like the results queue: the packer then puts the large pictures down first
        // and fills around them, instead of whichever order the hash map happens to walk in.
        let mut pic_list: Vec<(&'static str, &Arc<Texture>)> = pics.iter().filter(|(n, _)| SKIN_PICTURES.contains(n)).map(|(n, t)| (*n, t)).collect();
        pic_list.sort_by_key(|(_, t)| std::cmp::Reverse(u64::from(t.width) * u64::from(t.height)));
        // The glyphs upload only with the user's panel; predicted here for the plan (the upload below
        // still checks for real, and a panel that fails to upload just leaves the plan's pages to the
        // pictures after the glyphs).
        let panel_predicted = art.user.contains("ranking-panel") && pic_list.iter().any(|(n, _)| *n == "ranking-panel");
        let mut glyph_list: Vec<(char, &Arc<Texture>)> = art.glyphs.iter().map(|(c, t)| (*c, t)).collect();
        glyph_list.sort_by_key(|(c, _)| *c);
        // Every size in upload order, so the renderer can plan right-sized pages and make each whole
        // at its first picture (no growth copies, no 4096x4096 page for a 20 MiB batch).
        let mut sizes: Vec<(u32, u32)> = vec![(64, 64)];
        sizes.extend(pic_list.iter().map(|(_, t)| (t.width, t.height)));
        if panel_predicted {
            sizes.extend(glyph_list.iter().map(|(_, t)| (t.width, t.height)));
        }
        // The back button uploads as one slot (one frame) where its frames are one size, every frame where not.
        sizes.extend(back_plan_sizes(&art.back));
        r.presize_image_pages(&sizes);
        let star = r.add_image(&star_pixels(), 64, 64).map(|id| Img { id, size: [64.0, 64.0] });
        let mut tex = HashMap::new();
        for &(name, t) in &pic_list {
            if let Some(id) = r.add_image(&t.rgba, t.width, t.height) {
                tex.insert(name, Img { id, size: [t.display_width(), t.display_height()] });
            }
        }
        let skin_results = art.user.contains("ranking-panel") && tex.contains_key("ranking-panel");
        let mut glyphs = HashMap::new();
        if skin_results {
            for &(c, t) in &glyph_list {
                if let Some(id) = r.add_image(&t.rgba, t.width, t.height) {
                    glyphs.insert(c, Img { id, size: [t.display_width(), t.display_height()] });
                }
            }
        }
        let mut assets = UiAssets { fonts, star, tex, skin_results, glyphs, score_overlap: art.score_overlap, score_new_layout: art.score_new_layout, back_frames: Vec::new(), back_slot: None, back_art: Vec::new(), back_slot_frame: 0, rank_art: rank_arts(&art), unit: Cell::new(0.0), results_loaded: true, results_queue: VecDeque::new(), results_rx: None, results_queue_built: true, results_user_panel: false, results_panel_ok: false, results_area: 0, results_sizes: Vec::new(), results_prepared: false };
        // The back button is drawn on either results layout, so it uploads with or without a skin panel
        // (the glyphs above are the skin panel's alone): one slot holding one frame at a time.
        assets.upload_back(r, &art.back);
        r.set_full_image_pages(false);
        assets
    }

    /// A direct play under Presentation=Lazer: only its stable pause/fail text. The Torus fonts upload only
    /// when Aller is missing (their fallback); the results art follows near the map's end (`pump_results`).
    pub fn load_play(r: &mut Renderer) -> UiAssets {
        let fonts = if aller().is_some() { None } else { torus_fonts(r) };
        if fonts.is_none() && aller().is_none() {
            crate::diag_warn!("ui: the Torus fonts are not in .assets/lazer; text uses the bundled font");
        }
        UiAssets { fonts, star: None, tex: HashMap::new(), skin_results: false, glyphs: HashMap::new(), score_overlap: 0.0, score_new_layout: false, back_frames: Vec::new(), back_slot: None, back_art: Vec::new(), back_slot_frame: 0, rank_art: HashMap::new(), unit: Cell::new(0.0), results_loaded: false, results_queue: VecDeque::new(), results_rx: None, results_queue_built: false, results_user_panel: false, results_panel_ok: false, results_area: 0, results_sizes: Vec::new(), results_prepared: false }
    }

    /// Uploads the results art [`UiAssets::load_play`] left out, paced: at most [`RESULTS_PER_PUMP_MAX`]
    /// pictures and `budget` of upload time per call (one picture always goes, so a large one can exceed it).
    /// Returns whether the art is fully uploaded; results must not open before it returns true.
    pub fn pump_results(&mut self, r: &mut Renderer, budget: Duration) -> bool {
        if self.results_loaded {
            return true;
        }
        self.poll_results_decode();
        if !self.results_queue_built {
            return false;
        }
        if !self.results_prepared {
            self.results_prepared = true;
            // Past a 1024x1024 page, growing copies the page and waits for the GPU (10-35 ms a growth);
            // plan the queued pictures' pages right-sized and allocate each whole at its first picture.
            // Below that, growth copies are small. (A failed ranking panel drops the glyphs and back
            // frames from the queue; the plan then just leaves its later pages to the remaining
            // pictures and is cleared when the pump finishes.)
            if self.results_area > 1024 * 1024 {
                r.presize_image_pages(&self.results_sizes);
            }
        }
        let started = Instant::now();
        let mut uploaded = 0usize;
        while uploaded < RESULTS_PER_PUMP_MAX {
            let Some(item) = self.results_queue.pop_front() else { break };
            uploaded += 1;
            match item {
                ResultsItem::Pic(name, t) => {
                    let img = r.add_image(&t.rgba, t.width, t.height).map(|id| Img { id, size: [t.display_width(), t.display_height()] });
                    if name == "ranking-panel" {
                        self.results_panel_ok = img.is_some();
                        if img.is_none() {
                            // Without the panel the glyphs are not drawn, and the queued back slot drops with them here.
                            self.results_queue.retain(|i| matches!(i, ResultsItem::Pic(..)));
                        }
                    }
                    if let Some(img) = img {
                        self.tex.insert(name, img);
                    }
                }
                ResultsItem::Glyph(c, t) => {
                    if let Some(id) = r.add_image(&t.rgba, t.width, t.height) {
                        self.glyphs.insert(c, Img { id, size: [t.display_width(), t.display_height()] });
                    }
                }
                ResultsItem::Back(frames) => self.upload_back(r, &frames),
            }
            if started.elapsed() >= budget {
                break;
            }
        }
        if self.results_queue.is_empty() {
            self.skin_results = self.results_user_panel && self.results_panel_ok;
            self.results_loaded = true;
            self.results_rx = None;
            r.set_full_image_pages(false);
        }
        self.results_loaded
    }

    /// Queues the decoded art for [`UiAssets::pump_results`]: pictures biggest first (page growth lands early),
    /// then, with a skin results panel, the score glyphs; the `menu-back` frames queue either way.
    fn build_results_queue(&mut self, art: &SkinArt) {
        let mut pics: Vec<(&'static str, Arc<Texture>)> = art.pics.iter().filter(|(n, _)| SKIN_PICTURES.contains(n)).map(|(n, t)| (*n, Arc::clone(t))).collect();
        pics.sort_by_key(|(_, t)| std::cmp::Reverse(u64::from(t.width) * u64::from(t.height)));
        self.results_user_panel = art.user.contains("ranking-panel") && art.pics.contains_key("ranking-panel");
        self.score_overlap = art.score_overlap;
        self.score_new_layout = art.score_new_layout;
        self.results_sizes.clear();
        for (name, t) in &pics {
            // Pictures a selective free kept resident (the pause art through a play) are not uploaded again.
            if self.tex.contains_key(name) {
                continue;
            }
            self.results_area += u64::from(t.width) * u64::from(t.height);
            self.results_sizes.push((t.width, t.height));
            self.results_queue.push_back(ResultsItem::Pic(name, Arc::clone(t)));
        }
        if self.results_user_panel {
            let mut glyphs: Vec<(char, Arc<Texture>)> = art.glyphs.iter().map(|(c, t)| (*c, Arc::clone(t))).collect();
            glyphs.sort_by_key(|(c, _)| *c);
            for (c, t) in glyphs {
                if self.glyphs.contains_key(&c) {
                    continue;
                }
                self.results_area += u64::from(t.width) * u64::from(t.height);
                self.results_sizes.push((t.width, t.height));
                self.results_queue.push_back(ResultsItem::Glyph(c, t));
            }
        }
        // The back button is drawn on either results layout (see `load`), so it queues either way: one item
        // for the slot (or every frame where they are not one size), planned at the slot's size.
        self.rank_art = rank_arts(art);
        for &(w, h) in &back_plan_sizes(&art.back) {
            self.results_area += u64::from(w) * u64::from(h);
            self.results_sizes.push((w, h));
        }
        if !art.back.is_empty() {
            self.results_queue.push_back(ResultsItem::Back(art.back.clone()));
        }
        self.results_queue_built = true;
    }

    /// Starts (once) the background decode, or queues the shared cache when another path already decoded it.
    /// A thread that cannot start (or dies) falls back to decoding here, at the cost of the hitch avoided.
    fn poll_results_decode(&mut self) {
        if self.results_queue_built {
            return;
        }
        if let Some(art) = skin_art_cached() {
            self.build_results_queue(&art);
            return;
        }
        let Some(rx) = self.results_rx.clone() else {
            let (tx, rx) = mpsc::channel();
            match std::thread::Builder::new().name("results-art-decode".into()).spawn(move || {
                let _ = tx.send(decode_skin_art());
            }) {
                Ok(_) => self.results_rx = Some(Arc::new(Mutex::new(rx))),
                Err(_) => self.build_results_queue(&decode_skin_art()),
            }
            return;
        };
        match rx.lock().unwrap_or_else(|e| e.into_inner()).try_recv() {
            Ok(art) => self.build_results_queue(&art),
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.results_rx = None;
                self.build_results_queue(&skin_art());
            }
        }
    }

    /// Uploads all the deferred results art now (decode wait included). Outside a play only.
    pub fn load_results(&mut self, r: &mut Renderer) {
        while !self.pump_results(r, Duration::from_micros(500)) {
            if !self.results_queue_built {
                std::thread::sleep(Duration::from_micros(200));
            }
        }
    }

    /// Uploads the menu-back frames: one slot holding frame 0 (the decoded frames stay in `back_art` for
    /// [`UiAssets::sync_back_frame`]) where they are one size, every frame in `back_frames` where they are not.
    fn upload_back(&mut self, r: &mut Renderer, frames: &[Arc<Texture>]) {
        self.back_slot = None;
        self.back_frames.clear();
        self.back_art.clear();
        self.back_slot_frame = 0;
        if frames.is_empty() {
            return;
        }
        if back_uniform(frames) {
            let t = &frames[0];
            if let Some(id) = r.add_image(&t.rgba, t.width, t.height) {
                self.back_slot = Some(Img { id, size: [t.display_width(), t.display_height()] });
                self.back_art = frames.to_vec();
            }
            return;
        }
        for t in frames {
            if let Some(id) = r.add_image(&t.rgba, t.width, t.height) {
                self.back_frames.push(Img { id, size: [t.display_width(), t.display_height()] });
            }
        }
    }

    /// How many menu-back frames there are (the slot's held frames, or the fall-back's uploads).
    pub fn back_count(&self) -> usize {
        if self.back_slot.is_some() { self.back_art.len() } else { self.back_frames.len() }
    }

    /// Puts the menu-back frame the animation shows at `since_open_ms` into its slot, when it has advanced
    /// (one `update_image` of one frame; measured well under a millisecond, see the pump test). A fall-back
    /// set (frames not one size) is already fully uploaded and needs nothing.
    pub fn sync_back_frame(&mut self, r: &mut Renderer, since_open_ms: f64) {
        let Some(slot) = self.back_slot else { return };
        let n = self.back_art.len();
        if n <= 1 {
            return;
        }
        let idx = crate::screens::back_frame(since_open_ms, n);
        if idx != self.back_slot_frame {
            let t = &self.back_art[idx];
            if r.update_image(slot.id, &t.rgba, t.width, t.height) {
                self.back_slot_frame = idx;
            }
        }
    }

    /// Uploads the rank letter for `rank` (one of `X XH S SH A B C D`) when the results screen shows it, and
    /// says whether the skin has that letter (`tex` holds it after). The other seven letters stay CPU-side in
    /// `rank_art`: a skin's eight letters are several MiB for the one letter drawn.
    pub fn ensure_rank(&mut self, r: &mut Renderer, rank: &str) -> bool {
        let wanted = format!("ranking-{rank}");
        let Some(&name) = RANK_PICTURES.iter().find(|&&n| n == wanted) else { return false };
        if self.tex.contains_key(name) {
            return true;
        }
        let Some(t) = self.rank_art.get(name) else { return false };
        if let Some(id) = r.add_image(&t.rgba, t.width, t.height) {
            self.tex.insert(name, Img { id, size: [t.display_width(), t.display_height()] });
        }
        self.tex.contains_key(name)
    }

    /// Frees every picture this set uploaded to `r`, so its image pages drop while no screen draws
    /// them (a play, say), and forgets the results art: [`UiAssets::pump_results`] uploads it again
    /// when the screen next needs it. Reloading costs the cached decode (while the skin art cache
    /// lives) plus the paced upload, not a re-decode; measured one-shot loads are 18-35 ms for the
    /// skins in the tests, which the pump spreads over frames. The fonts stay uploaded.
    pub fn free_pictures(&mut self, r: &mut Renderer) {
        if let Some(star) = self.star.take() {
            r.remove_image(star.id);
        }
        for (_, img) in self.tex.drain() {
            r.remove_image(img.id);
        }
        for (_, img) in self.glyphs.drain() {
            r.remove_image(img.id);
        }
        for img in self.back_frames.drain(..) {
            r.remove_image(img.id);
        }
        if let Some(slot) = self.back_slot.take() {
            r.remove_image(slot.id);
        }
        self.back_art.clear();
        self.back_slot_frame = 0;
        self.rank_art.clear();
        self.skin_results = false;
        self.results_loaded = false;
        self.results_queue.clear();
        self.results_sizes.clear();
        self.results_rx = None;
        self.results_queue_built = false;
        self.results_user_panel = false;
        self.results_panel_ok = false;
        self.results_area = 0;
        self.results_prepared = false;
    }

    /// Uploads the pictures a play draws itself (the pause and fail screens', the cursor's, the menu's mod
    /// icons and the star; [`PAUSE_PICTURES`]) from the decoded skin art. Paired with [`UiAssets::free_pictures`]
    /// at play start over a fully loaded set: freeing only the results subset would leave the pause pictures'
    /// pages resident, so the whole set leaves and just this small set comes back (its pages are a MiB or two
    /// against the results art's tens). The results art stays forgotten for the pump to bring back.
    pub fn restore_pause_pictures(&mut self, r: &mut Renderer) {
        let art = skin_art();
        // Right-sized pages for the batch, as everywhere else (unpresized, one large overlay picture grew a
        // 4096x4096 page for azer8dawn measured).
        let mut sizes: Vec<(u32, u32)> = Vec::new();
        if self.star.is_none() {
            sizes.push((64, 64));
        }
        for &name in PAUSE_PICTURES {
            if !self.tex.contains_key(name)
                && let Some(t) = art.pics.get(name)
            {
                sizes.push((t.width, t.height));
            }
        }
        if !sizes.is_empty() {
            r.presize_image_pages(&sizes);
        }
        if self.star.is_none()
            && let Some(id) = r.add_image(&star_pixels(), 64, 64)
        {
            self.star = Some(Img { id, size: [64.0, 64.0] });
        }
        for &name in PAUSE_PICTURES {
            if self.tex.contains_key(name) {
                continue;
            }
            if let Some(t) = art.pics.get(name)
                && let Some(id) = r.add_image(&t.rgba, t.width, t.height)
            {
                self.tex.insert(name, Img { id, size: [t.display_width(), t.display_height()] });
            }
        }
        r.set_full_image_pages(false);
    }

    /// The menu's fonts and pictures. `None` without the fonts.
    pub fn menu_ui(&self) -> Option<osu_menu::Ui> {
        let f = self.fonts.as_ref()?;
        let icons = [("easy", "selection-mod-easy"), ("hardrock", "selection-mod-hardrock"), ("hidden", "selection-mod-hidden"), ("halftime", "selection-mod-halftime"), ("doubletime", "selection-mod-doubletime")]
            .iter()
            .filter_map(|(n, f)| self.tex.get(f).map(|i| (n.to_string(), *i)))
            .collect();
        Some(osu_menu::Ui { light: f.light.clone(), regular: f.regular.clone(), semi: f.semi.clone(), bold: f.bold.clone(), star: self.star, icons })
    }

    /// Starts (`Some(window px per base px)`) or ends (`None`) drawing in stable's Aller. Stable lays out in 1366 x 768
    /// base pixels, so on the 1920 x 1080 design the unit is `view scale x 1080 / 768`. Without the fonts nothing changes.
    pub fn stable_look(&self, unit: Option<f32>) {
        // Aller is registered the first time a screen asks for stable's look (pause, fail, results), not at start-up.
        self.unit.set(match unit {
            Some(u) if aller().is_some() => u,
            _ => 0.0,
        });
    }

    /// The Aller font for weight `w` while [`stable_look`](Self::stable_look) is on.
    fn aller_font(&self, w: W) -> Option<(osu_render::FontId, f32)> {
        let unit = self.unit.get();
        if unit <= 0.0 {
            return None;
        }
        let a = aller()?;
        Some((
            match w {
                W::Light => a.light,
                W::Regular => a.regular,
                W::Semi | W::Bold => a.bold,
            },
            unit,
        ))
    }

    fn font(&self, w: W) -> Option<&BmFont> {
        let f = self.fonts.as_ref()?;
        Some(match w {
            W::Light => &f.light,
            W::Regular => &f.regular,
            W::Semi => &f.semi,
            W::Bold => &f.bold,
        })
    }

    /// Text with the middle of its capitals at window y `cy`.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&self, scene: &mut Scene, x: f32, cy: f32, size: f32, color: Color, align: Align, w: W, s: &str) {
        if let Some((font, unit)) = self.aller_font(w) {
            // Stable draws at a whole base size, scaled; the middle of the capitals (Aller: 0.73 em) is put at `cy`.
            let base = (size / unit).round().max(1.0);
            scene.stable_text(font, base as u16, unit, [x, cy + 0.365 * base * unit], color, align, s);
            return;
        }
        match self.font(w) {
            Some(f) => {
                let clean: String = s.chars().map(|c| if c == ' ' || f.has(c) { c } else { '?' }).collect();
                f.draw_mid(scene, [x, cy], size, color, align, &clean);
            }
            None => scene.text([x, cy - size * 0.57], size, color, align, s),
        }
    }

    pub fn width(&self, size: f32, w: W, s: &str) -> f32 {
        if let Some((font, unit)) = self.aller_font(w) {
            let base = (size / unit).round().max(1.0);
            return osu_render::text_width(font, base as u16, s) * unit;
        }
        match self.font(w) {
            Some(f) => f.width(s, size),
            None => s.chars().count() as f32 * size * 0.62,
        }
    }
}
