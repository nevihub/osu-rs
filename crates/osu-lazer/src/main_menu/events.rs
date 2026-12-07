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
    for w in ["Regular", "Light", "SemiBold", "Bold"] {
        fonts.add_font_files(assets, &format!("Fonts.Torus.Torus-{w}")).map_err(|e| e.to_string())?;
        fonts.add_font_files(assets, &format!("Fonts.Torus_Alternate.Torus-Alternate-{w}")).map_err(|e| e.to_string())?;
    }
    // lazer: OsuGameBase.cs AddFont(Resources, @"Fonts/Noto/...") after Torus: a glyph Torus lacks (Japanese, Korean, Thai) comes from these
    for name in ["Noto-Basic", "Noto-Bopomofo", "Noto-CJK-Basic", "Noto-CJK-Compatibility", "Noto-Hangul", "Noto-Thai"] {
        add_noto_font(&mut fonts, assets, name)?;
    }
    Ok(fonts)
}

/// One `Fonts/Noto/<name>` font. Four of the six files (`Noto-Basic`, `Noto-CJK-*`, `Noto-Hangul`) declare their info block one byte longer than
/// it is (the font name's terminator is counted twice), which framework's SharpFNT reader does not care about (it reads the fields in turn) and
/// `FontStore::add_font_files` does (it jumps by the declared size); the length is corrected here before the font is added.
// shortcut: the fix lives here because osu-render (`parse_bin`) is another worker's folder; move it there to read the files as SharpFNT does.
fn add_noto_font(fonts: &mut FontStore, assets: &Path, name: &str) -> Result<(), String> {
    let prefix = format!("Fonts.Noto.{name}");
    let read = |file: String| std::fs::read(assets.join(&file)).map_err(|e| format!("{file}: {e}"));
    let mut bin = read(format!("{prefix}.bin"))?;
    // block 1 (info) is the first block, at byte 4: kind, u32 size, 14 fixed bytes, then the zero-terminated name
    if bin.len() > 23 && bin[4] == 1 {
        let declared = u32::from_le_bytes([bin[5], bin[6], bin[7], bin[8]]) as usize;
        if let Some(nul) = bin[23..].iter().position(|&b| b == 0) {
            let actual = 14 + nul + 1;
            if declared == actual + 1 && bin.get(9 + actual) == Some(&2) {
                bin[5..9].copy_from_slice(&(actual as u32).to_le_bytes());
            }
        }
    }
    // the common block (kind 2) holds the page count at byte 8 of its data
    let mut p = 4;
    let mut pages = None;
    while p + 5 <= bin.len() {
        let len = u32::from_le_bytes([bin[p + 1], bin[p + 2], bin[p + 3], bin[p + 4]]) as usize;
        if bin[p] == 2 && p + 5 + 10 <= bin.len() {
            pages = Some(u16::from_le_bytes([bin[p + 5 + 8], bin[p + 5 + 9]]) as usize);
            break;
        }
        p += 5 + len;
    }
    let pages = pages.ok_or_else(|| format!("{prefix}: no common block"))?;
    let width = pages.saturating_sub(1).to_string().len();
    let mut pngs = Vec::with_capacity(pages);
    for i in 0..pages {
        pngs.push(read(format!("{prefix}_{i:0width$}.png"))?);
    }
    let refs: Vec<&[u8]> = pngs.iter().map(Vec::as_slice).collect();
    fonts.add_font(&prefix.replace('.', "/"), &bin, &refs).map_err(|e| e.to_string())
}
