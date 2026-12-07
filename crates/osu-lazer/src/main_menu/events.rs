//! What the main menu tells the app, and the state the pieces of the screen share.

use crate::report::{Reporter, SamplePlay};
use osu_render::FontStore;
use osu_ui::icons::IconStore;
use osu_ui::{Texture, TextureStore};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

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
    /// A sample of lazer's resources (`Menu/...`, `UI/...`) to play: name, volume, frequency as lazer's `SampleChannel` had them.
    Sound(SamplePlay),
    /// `StarFountainSounds`: a call on the fountains' shoot or loop sample.
    Fountain(crate::star_fountain::FountainSound),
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
        p.report(rep);
        self.push(MainMenuEvent::Sound(p));
    }
}

/// The pictures the menu draws: lazer's textures (`Menu/logo`, `Icons/...`) and the icon fonts.
pub struct Assets {
    pub textures: TextureStore,
    pub icons: Option<IconStore>,
    dir: std::path::PathBuf,
}

impl Assets {
    /// From the extracted resources in `assets` (`.assets/lazer`). Missing pictures are `None` where used: the drawable keeps its size and
    /// draws nothing.
    pub fn load(assets: &Path) -> Assets {
        Assets { textures: TextureStore::new(assets, "resources", 2.0), icons: IconStore::load(assets).ok(), dir: assets.to_path_buf() }
    }

    pub fn texture(&mut self, name: &str) -> Option<Texture> {
        match self.textures.get(name) {
            Some(t) => Some(t),
            None => self.oversized(name, "resources"),
        }
    }

    /// A texture the UI atlas cannot hold (more than 976 pixels on a side: `Menu/logo` is 1024 x 1024). The framework gives such a texture
    /// no atlas; osu-render gives it a texture of its own at the file's size.
    fn oversized(&self, name: &str, store: &str) -> Option<Texture> {
        let file = format!("Textures.{}.png", name.replace('/', "."));
        let bytes = std::fs::read(self.dir.join(file)).ok()?;
        let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
        let (w, h) = img.dimensions();
        if w <= 976 && h <= 976 {
            return None;
        }
        Texture::from_rgba(name, store, img.into_raw(), w, h, 2.0)
    }

    /// `LargeTextureStore.Get(name)` (`Intro/Triangles/logo-highlight`): a picture too big for the atlas, kept in lazer's `resources/large`
    /// store.
    pub fn large_texture(&mut self, name: &str) -> Option<Texture> {
        self.oversized(name, "resources/large").or_else(|| self.textures.get(name))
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
    let mut fonts = FontStore::new(100.0);
    // framework: Game.cs `addFont(Fonts, Resources, "Fonts/FontAwesome5/FontAwesome-Solid"|"-Regular"|"-Brands")` come before lazer's fonts: a glyph the text's
    // own font lacks (`TextFlowContainer.AddIcon` is a text with the icon's character) is found there, as `FontStore.Get(null, character)` does
    for family in ["FontAwesome-Solid", "FontAwesome-Regular", "FontAwesome-Brands"] {
        let stem = format!("osu.Framework.Resources.Fonts.FontAwesome5.{family}");
        let fnt = std::fs::read(assets.join(format!("{stem}.fnt"))).map_err(|e| format!("{stem}.fnt: {e}"))?;
        let mut pages = Vec::new();
        while let Ok(b) = std::fs::read(assets.join(format!("{stem}_{}.png", pages.len()))) {
            pages.push(b);
        }
        let refs: Vec<&[u8]> = pages.iter().map(Vec::as_slice).collect();
        fonts.add_font(&format!("Fonts/FontAwesome5/{family}"), &fnt, &refs).map_err(|e| e.to_string())?;
    }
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
    Ok(fonts)
}
