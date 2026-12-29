//! What the main menu tells the app, and the state the pieces of the screen share.

use crate::report::{Reporter, SamplePlay};
use osu_render::FontStore;
use osu_ui::icons::IconStore;
use osu_ui::{Texture, TextureStore};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

/// What the app does in answer to the main menu (the callbacks of lazer's `ButtonSystem` and `MainMenu`).
#[derive(Clone, Debug, PartialEq)]
pub enum MainMenuEvent {
    /// `ButtonSystem.OnSolo`: push the solo song select (the "solo" button, or `PresentBeatmap`).
    Solo,
    /// `ButtonSystem.OnSettings`: `settings.ToggleVisibility()`.
    Settings,
    /// `ButtonSystem.OnBeatmapListing`: `beatmapListing.ToggleVisibility()` (the browse button; only when the host enabled it).
    BeatmapListing,
    /// `MainMenu.OnExiting` ran to its end: the screen faded out over 3 s (`this.FadeOut(3000)`), the game closes now.
    Exit,
    /// `MainMenu.OnExiting` started the goodbye (`Buttons.State = Exit`, the 3 s fade): the app stops its own input and shows nothing else.
    ExitStarted,
    /// `MainMenu.OnExiting` wants `ConfirmExitDialog` (an exit by Esc press that was not a full hold, or with notifications busy). The dialog
    /// is not ported (`PopupDialog`); the app confirms with `MainMenuScreen::exit_confirmed` or cancels with `exit_cancelled`.
    ExitConfirmRequested,
    /// `ScrollAdjustsVolume`: the volume overlay's `Adjust(IncreaseVolume, delta, precise)`.
    AdjustVolume { delta: f32, precise: bool },
    /// The menu music's tracks: `MenuMusic` asked to play (`MainMenu` hands control back after a screen) or the hold-to-exit overlay
    /// dims it (`HoldToConfirmOverlay`: audio volume `1 - progress * 0.7`).
    HoldVolume(f64),
    /// `ButtonSystem` went to this state (`StateChanged`): the app dims its background (`ApplyToBackground FadeColour`).
    ButtonSystemState(super::button::ButtonSystemState),
}

/// The events a handler or an update produced, until the host takes them.
#[derive(Clone, Default)]
pub struct Outbox {
    events: Rc<RefCell<Vec<MainMenuEvent>>>,
    /// the volume adjustment of the audio manager the samples play through (`HoldToConfirmOverlay`'s `audioVolume`); 0 until set
    volume: Rc<Cell<Option<f64>>>,
}

impl Outbox {
    pub fn push(&self, e: MainMenuEvent) {
        self.events.borrow_mut().push(e);
    }

    pub fn take(&self) -> Vec<MainMenuEvent> {
        std::mem::take(&mut *self.events.borrow_mut())
    }

    /// `audio.Samples` volume adjustment (1 is none)
    pub fn set_global_volume(&self, v: f64) {
        self.volume.set(Some(v));
    }

    /// `sample.Play()` of `name` (resources store) at `frequency`: written to the trace and handed to the app.
    pub fn play(&self, rep: &mut dyn Reporter, name: &str, frequency: f64) {
        let mut p = SamplePlay::new(name);
        p.frequency = frequency;
        p.global_volume = self.volume.get().unwrap_or(1.0);
        // the report is the one hand-over: the host plays what the reporter collected (a second `MainMenuEvent` copy played every sample twice)
        p.report(rep);
    }
}

/// The pictures the menu draws: lazer's textures (`Menu/logo`, `Icons/...`) and the icon fonts.
pub struct Assets {
    pub textures: TextureStore,
    pub icons: Option<IconStore>,
    dir: std::path::PathBuf,
    /// `LargeTextureStore`'s cache, by name: `Get` on this store returns the same texture for a name, never a second
    /// registration of the same picture (framework: `LargeTextureStore.TryGetCached`). Per `Assets` (one store holder, its
    /// own folder), so a skin picture of the same name, which never passes through here, stays a different picture.
    large: HashMap<String, Option<Texture>>,
}

/// Intro logo pixels decoded ahead of the menu build, keyed by (assets folder, texture name) and taken once by `oversized`; `None` from
/// then on, so a decode that comes too late is dropped.
type IntroLogoCache = Mutex<HashMap<(std::path::PathBuf, String), Option<(Vec<u8>, u32, u32)>>>;

static INTRO_LOGO_PIXELS: OnceLock<IntroLogoCache> = OnceLock::new();
static INTRO_LOGO_WARMING: AtomicBool = AtomicBool::new(false);

fn intro_logo_cache() -> &'static IntroLogoCache {
    INTRO_LOGO_PIXELS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// One oversized picture decoded to straight RGBA pixels: `Textures.<name>.png` in `dir`, as `oversized` has always read it.
fn decode_png_rgba(dir: &Path, name: &str) -> Option<(Vec<u8>, u32, u32)> {
    let file = format!("Textures.{}.png", name.replace('/', "."));
    let bytes = std::fs::read(dir.join(file)).ok()?;
    let img = image::load_from_memory(&bytes).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    Some((img.into_raw(), w, h))
}

impl Assets {
    /// From the extracted resources in `assets` (`.assets/lazer`). Missing pictures are `None` where used: the drawable keeps its size and
    /// draws nothing.
    pub fn load(assets: &Path) -> Assets {
        Assets { textures: TextureStore::new(assets, "resources", 2.0), icons: IconStore::load(assets).ok(), dir: assets.to_path_buf(), large: HashMap::new() }
    }

    pub fn texture(&mut self, name: &str) -> Option<Texture> {
        match self.textures.get(name) {
            Some(t) => Some(t),
            None => self.oversized(name, "resources"),
        }
    }

    /// Starts decoding the Triangles intro logo's two pictures on a background thread, so the menu build pays no PNG decode
    /// (the app calls this at process start, beside the settings warm-up, while the window and renderer are being made).
    /// Once per process; until the thread lands in [`INTRO_LOGO_PIXELS`], `oversized` decodes inline exactly as it did before.
    pub fn warm_intro_logos(dir: &Path) {
        if INTRO_LOGO_WARMING.swap(true, Ordering::Relaxed) {
            return;
        }
        let dir = dir.to_path_buf();
        std::thread::Builder::new()
            .name("intro-logo-decode".into())
            .spawn(move || {
                for name in ["Intro/Triangles/logo-highlight", "Intro/Triangles/logo-background"] {
                    if let Some(px) = decode_png_rgba(&dir, name) {
                        intro_logo_cache().lock().unwrap_or_else(|e| e.into_inner()).entry((dir.clone(), name.to_string())).or_insert(Some(px));
                    }
                }
            })
            .ok();
    }

    /// Whether both warmed intro logo pictures are decoded (tests and probes poll this instead of sleeping).
    pub fn intro_logos_ready(dir: &Path) -> bool {
        let cache = intro_logo_cache().lock().unwrap_or_else(|e| e.into_inner());
        ["Intro/Triangles/logo-highlight", "Intro/Triangles/logo-background"]
            .iter()
            .all(|name| cache.contains_key(&(dir.to_path_buf(), name.to_string())))
    }

    /// The pixels of a picture the UI atlas cannot hold (more than 976 pixels on a side), decoded by the warm-up thread
    /// when it finished in time (taken once) or inline otherwise: `None` for a smaller picture.
    fn oversized_rgba(&self, name: &str) -> Option<(Vec<u8>, u32, u32)> {
        let warmed = intro_logo_cache().lock().unwrap_or_else(|e| e.into_inner()).insert((self.dir.clone(), name.to_string()), None).flatten();
        let (rgba, w, h) = warmed.or_else(|| decode_png_rgba(&self.dir, name))?;
        (w > 976 || h > 976).then_some((rgba, w, h))
    }

    /// A texture the UI atlas cannot hold (more than 976 pixels on a side: `Menu/logo` is 1024 x 1024). The framework gives such a texture
    /// no atlas; osu-render gives it a texture of its own at the file's size.
    fn oversized(&self, name: &str, store: &str) -> Option<Texture> {
        let (rgba, w, h) = self.oversized_rgba(name)?;
        Texture::from_rgba(name, store, rgba, w, h, 2.0)
    }

    /// `LargeTextureStore.Get(name)` (`Intro/Triangles/logo-highlight`): a picture too big for the atlas, kept in lazer's `resources/large`
    /// store. Cached by name on this store, and leased: the framework purges a large texture when every consumer let go
    /// (`LargeTextureStore` refcount), so the intro logo's two 1295x1295 pictures leave the GPU with the logo instead of
    /// staying registered (and uploaded) for the whole session. The upload is the same standalone texture either way.
    pub fn large_texture(&mut self, name: &str) -> Option<Texture> {
        if let Some(t) = self.large.get(name) {
            return t.clone();
        }
        let t = self
            .oversized_rgba(name)
            .and_then(|(rgba, w, h)| Texture::from_rgba_large(name, "resources/large", rgba, w, h, 2.0))
            .or_else(|| self.textures.get(name));
        self.large.insert(name.to_string(), t.clone());
        t
    }

    /// `OsuIcon.*` by its description (`"settings"`, `"EditCircle"`).
    pub fn osu_icon(&mut self, description: &str) -> Option<Texture> {
        self.icons.as_mut().and_then(|i| i.osu_icon(description))
    }

    /// `FontAwesome.Solid.*`
    pub fn solid(&mut self, ch: char) -> Option<Texture> {
        self.icons.as_mut().and_then(|i| i.solid(ch))
    }
}

/// The fonts of lazer's text (`Torus`, `Torus-Alternate`, then the `Noto` fallbacks).
pub fn load_fonts(assets: &Path) -> FontStore {
    try_load_fonts(assets).expect("lazer fonts in .assets/lazer")
}

/// `load_fonts` for a caller that reports a missing font instead of stopping.
pub fn try_load_fonts(assets: &Path) -> Result<FontStore, String> {
    use std::path::PathBuf;
    use std::sync::Mutex;
    static CACHE: Mutex<Option<(PathBuf, osu_render::WeakFontStore)>> = Mutex::new(None);
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(fonts) = cache.as_ref().filter(|(path, _)| path == assets).and_then(|(_, fonts)| fonts.upgrade()) {
        return Ok(fonts);
    }
    // Game.cs adds FontAwesome before lazer's fonts, also used by text fallback.
    let mut fonts = osu_ui::icons::font_awesome_store(assets)?;
    for w in ["Regular", "Light", "SemiBold", "Bold"] {
        fonts.add_font_files(assets, &format!("Fonts.Torus.Torus-{w}")).map_err(|e| e.to_string())?;
        fonts.add_font_files(assets, &format!("Fonts.Torus_Alternate.Torus-Alternate-{w}")).map_err(|e| e.to_string())?;
    }
    // lazer: OsuGameBase.cs AddFont: Inter (after Torus-Alternate, before Noto) and Venera (last): the rank letters and the mod acronyms are Venera
    for name in ["Inter-Regular", "Inter-RegularItalic", "Inter-Light", "Inter-LightItalic", "Inter-SemiBold", "Inter-SemiBoldItalic", "Inter-Bold", "Inter-BoldItalic"] {
        fonts.add_font_files(assets, &format!("Fonts.Inter.{name}")).map_err(|e| e.to_string())?;
    }
    // lazer: OsuGameBase.cs AddFont(Resources, @"Fonts/Noto/...") after Torus: a glyph Torus lacks (Japanese, Korean, Thai) comes from these
    for name in ["Noto-Basic", "Noto-Bopomofo", "Noto-CJK-Basic", "Noto-CJK-Compatibility", "Noto-Hangul", "Noto-Thai"] {
        fonts.add_font_files(assets, &format!("Fonts.Noto.{name}")).map_err(|e| e.to_string())?;
    }
    for w in ["Light", "Bold", "Black"] {
        fonts.add_font_files(assets, &format!("Fonts.Venera.Venera-{w}")).map_err(|e| e.to_string())?;
    }
    *cache = Some((assets.to_path_buf(), fonts.downgrade()));
    Ok(fonts)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The warm-up decode lands both intro logo pictures for `oversized` to take; a later build decodes inline and matches.
    #[test]
    fn warmed_intro_logo_pictures_serve_the_large_texture() {
        let dir = crate::manifest_dir().join("../../.assets/lazer");
        if !dir.join("Textures.Intro.Triangles.logo-highlight.png").exists() {
            return;
        }
        Assets::warm_intro_logos(&dir);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !Assets::intro_logos_ready(&dir) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(Assets::intro_logos_ready(&dir), "the decode thread never finished");
        let mut assets = Assets::load(&dir);
        let warmed = assets.large_texture("Intro/Triangles/logo-highlight").expect("warmed logo-highlight");
        let mut again = Assets::load(&dir);
        let inlined = again.large_texture("Intro/Triangles/logo-highlight").expect("inline-decoded logo-highlight");
        assert_eq!((warmed.width(), warmed.height()), (inlined.width(), inlined.height()), "warmed and inline pictures agree");
        assert!(warmed.width() > 976 && warmed.height() > 976, "a standalone-sized picture: {}x{}", warmed.width(), warmed.height());
    }

    /// A picture the menu decoded itself, before the thread was done with it, is not kept a second time.
    #[test]
    fn a_warmed_intro_logo_that_comes_too_late_is_dropped() {
        let dir = crate::manifest_dir().join("../../.assets/lazer");
        if !dir.join("Textures.Intro.Triangles.logo-highlight.png").exists() || !dir.join("Textures.Intro.Triangles.logo-background.png").exists() {
            return;
        }
        assert!(Assets::load(&dir).large_texture("Intro/Triangles/logo-highlight").is_some());
        Assets::warm_intro_logos(&dir);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !Assets::intro_logos_ready(&dir) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let kept = |name: &str| intro_logo_cache().lock().unwrap().get(&(dir.clone(), name.to_string())).expect("the thread is done").is_some();
        assert!(!kept("Intro/Triangles/logo-highlight"), "the thread's copy is dropped");
        assert!(kept("Intro/Triangles/logo-background"), "the other picture still waits for its taker");
        assert!(Assets::load(&dir).large_texture("Intro/Triangles/logo-background").is_some());
        assert!(!kept("Intro/Triangles/logo-background"));
    }

    /// `LargeTextureStore.Get` caches by name: a second `Get` of one name on one store returns the same texture (one
    /// registration, one upload), while the other intro picture stays a different texture.
    #[test]
    fn large_texture_gets_one_registration_per_store_and_name() {
        let dir = crate::manifest_dir().join("../../.assets/lazer");
        if !dir.join("Textures.Intro.Triangles.logo-highlight.png").exists() || !dir.join("Textures.Intro.Triangles.logo-background.png").exists() {
            return;
        }
        let mut assets = Assets::load(&dir);
        let first = assets.large_texture("Intro/Triangles/logo-highlight").expect("logo-highlight");
        let second = assets.large_texture("Intro/Triangles/logo-highlight").expect("logo-highlight again");
        assert_eq!(first, second, "a second Get of the same name re-registered the picture");
        assert_eq!(first.image(), second.image(), "a second Get of the same name gave the picture a second registration");
        let background = assets.large_texture("Intro/Triangles/logo-background").expect("logo-background");
        assert_ne!(first.image(), background.image(), "highlight and background are two different pictures");
    }
}
