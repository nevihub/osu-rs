//! Opening the skin and uploading its images.

use super::hud::{HealthSet, HudSet};
use super::{Anim, ArrowSet, BallSet, CircleSet, CursorSet, Img, JudgeSet, Legacy, SpinnerSet};
use osu_render::{Color, Renderer, SpriteFont};
use osu_skin::elements::{self, CircleKind, Judgement, JudgementKind};
use osu_skin::{Colour, Font, Skin, SkinIndex, SkinOptions, SkinStack, Tex};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// Which skin the window draws with.
pub enum Selection {
    /// The Argon look: no index, or `--skin argon`, or the selected skin has no image files.
    Argon,
    Legacy(Box<Legacy>),
}

/// How the classic fall-back folder comes to exist, for the message when it is missing.
const EXTRACT_COMMAND: &str = if cfg!(windows) {
    "start the program with a window: it gets lazer's resources into %LOCALAPPDATA%\\osu-rs\\lazer-resources on launch (from an osu!lazer install, or by a one-time download)"
} else {
    "start the program with a window: it gets lazer's resources into its osu-rs data folder (lazer-resources) on launch (from an osu!lazer install, or by a one-time download)"
};

/// Where lazer's classic skin files are: `$OSU_RS_CLASSIC`, else the `lazer-classic` folder that
/// [`crate::skin::prepare_assets`] extracts from the player's lazer, else `.assets/lazer-classic` of a development checkout.
pub fn classic_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("OSU_RS_CLASSIC") {
        let p = PathBuf::from(p);
        if p.is_dir() {
            return Some(p);
        }
    }
    crate::skin::cache_classic_dir().or_else(|| crate::skin::dev_dir("lazer-classic"))
}

/// The largest side of a picture uploaded as it is (an image page is 4096 px and a picture keeps a border pixel each side).
const MAX_PICTURE: u32 = 4000;

/// Uploads pictures once each and remembers them.
struct Uploader<'a> {
    r: &'a mut Renderer,
    stack: &'a SkinStack,
    /// Pictures already uploaded, by the skin, file and pixel size they decoded from (never by allocation: an evicted
    /// decode's address can be reused by a different picture's decode).
    seen: HashMap<(u32, String, u32, u32, u32), Img>,
    count: usize,
    /// Every picture put on the renderer, so the skin can free them (see `Legacy::images`).
    ids: Vec<osu_render::SpriteId>,
    classic: bool,
    skin: String,
    /// False while reading a part this play's legacy painter does not draw: its pictures are read (a missing one still fails the
    /// skin) but not put on the renderer, and drawing one draws nothing.
    upload: bool,
    /// A dry first pass over `build`: pictures are read (so their decoded sizes are known) but nothing is
    /// uploaded or evicted, and the sizes that the real pass will upload land in `sizes` for
    /// [`Renderer::presize_image_pages`]. The decode cache keeps every picture for the real pass, which
    /// evicts each as it uploads: the load's CPU peak is the whole skin briefly, against plain `add_image`
    /// growth copying pages on the GPU path.
    collect: bool,
    /// The sizes the real pass uploads, in upload order (shrunk where a picture is).
    sizes: Vec<(u32, u32)>,
}

/// The size a picture is uploaded at: shrunk to fit an image page where needed (see `Uploader::img`).
fn upload_dims(t: &Tex) -> (u32, u32) {
    if t.width > MAX_PICTURE || t.height > MAX_PICTURE {
        let k = MAX_PICTURE as f32 / t.width.max(t.height) as f32;
        (((t.width as f32 * k) as u32).max(1), ((t.height as f32 * k) as u32).max(1))
    } else {
        (t.width, t.height)
    }
}

impl Uploader<'_> {
    fn img(&mut self, t: &Tex) -> Result<Img, String> {
        let key = (t.source, t.file.clone(), t.width, t.height, t.scale.to_bits());
        if let Some(i) = self.seen.get(&key) {
            return Ok(*i);
        }
        if !self.upload {
            // Read only to fail on a missing element: the pixels are not uploaded, so the cache copy goes now
            // (a later reader decodes again). The caller's own clone keeps the sizes it reads here. A collect
            // pass keeps it instead, for the real pass that follows.
            if !self.collect {
                self.stack.evict_texture(t);
            }
            return Ok(Img { id: None, size: [t.display_width(), t.display_height()], px: [t.width as f32, t.height as f32] });
        }
        if self.collect {
            // The dry pass: remember the size the real pass uploads (uploading nothing, keeping the decode
            // cached for it), and dedupe like it will.
            let img = if t.is_placeholder() {
                Img { id: None, size: [1.0, 1.0], px: [1.0, 1.0] }
            } else {
                let (w, h) = upload_dims(t);
                self.sizes.push((w, h));
                Img { id: None, size: [t.display_width(), t.display_height()], px: [w as f32, h as f32] }
            };
            self.seen.insert(key, img);
            return Ok(img);
        }
        let img = if t.is_placeholder() {
            // A 1x1 image hides its element (lazer counts it as found, so nothing else is asked).
            Img { id: None, size: [1.0, 1.0], px: [1.0, 1.0] }
        } else {
            // shortcut: a picture larger than an image page (a skin with a 4096 px wide `score-percent`) is shrunk to
            // fit, drawn at the size it has; lazer keeps it as a standalone texture. Upgrade if one is ever blurry.
            let (w, h) = upload_dims(t);
            let shrunk;
            let rgba: &[u8] = if (w, h) != (t.width, t.height) {
                let src = image::RgbaImage::from_raw(t.width, t.height, t.rgba.to_vec())
                    .ok_or_else(|| format!("the picture {} has a wrong buffer size", t.file))?;
                shrunk = image::imageops::resize(&src, w, h, image::imageops::FilterType::Triangle).into_raw();
                &shrunk
            } else {
                &t.rgba
            };
            let id = self
                .r
                .add_image(rgba, w, h)
                .ok_or_else(|| format!("the picture {} ({}x{}) does not fit the renderer's image pages", t.file, t.width, t.height))?;
            self.count += 1;
            self.ids.push(id);
            Img { id: Some(id), size: [t.display_width(), t.display_height()], px: [w as f32, h as f32] }
        };
        self.seen.insert(key, img);
        // The pixels are on the renderer now: the cache's copy goes (a later reader decodes again), so the
        // load's peak is one picture over the base instead of the whole skin beside its GPU pages.
        self.stack.evict_texture(t);
        Ok(img)
    }

    fn opt(&mut self, t: &Option<Tex>) -> Result<Option<Img>, String> {
        t.as_ref().map(|t| self.img(t)).transpose()
    }

    fn anim(&mut self, a: &osu_skin::Animation) -> Result<Anim, String> {
        let frames = a.frames.iter().map(|t| self.img(t)).collect::<Result<Vec<_>, _>>()?;
        Ok(Anim { frames, frame_ms: a.frame_length_ms.unwrap_or(1000.0 / 60.0), looping: a.looping })
    }

    /// The error for an element that neither skin has although lazer's classic skin does.
    fn missing(&self, what: &str) -> String {
        if self.classic {
            format!("skin {:?} and the classic fall-back both lack the element {what}", self.skin)
        } else {
            format!(
                "skin {:?} has no {what} and the classic fall-back skin is not installed; {EXTRACT_COMMAND}",
                self.skin
            )
        }
    }

    fn need<T>(&self, what: &str, v: Option<T>) -> Result<T, String> {
        v.ok_or_else(|| self.missing(what))
    }
}

fn colour(c: Colour) -> Color {
    c.to_f32()
}

fn err(e: osu_skin::SkinError) -> String {
    e.to_string()
}

/// The skins a choice names, opened but not drawn: the user's, the classic fall-back (when there is one) and
/// lazer's skin settings. `None`: the Argon look, which has no files.
pub struct Picked {
    pub user: Skin,
    pub fallback: Option<Skin>,
    pub index: Arc<SkinIndex>,
}

/// The skin index of this PC's lazer: its database, else `skins.json`. It is built once per process and again only
/// when the file it came from changes (see [`crate::lazer_db`]).
fn cached_index() -> Result<Arc<SkinIndex>, String> {
    crate::lazer_db::skin_index()
}

/// lazer's classic skin (`DefaultLegacySkin`) opened from its files, `None` without lazer's resources.
pub fn classic_skin() -> Option<Skin> {
    Skin::from_folder(&classic_dir()?, SkinOptions { is_classic_default: true, ..SkinOptions::default() }).ok()
}

/// The skin chain of a play whose user skin is built in (Argon, Triangles) and whose map's skin provides legacy resources: lazer inserts
/// its classic skin behind the map's pictures (`BeatmapSkinProvidingContainer` `classicFallback`), so the pictures, the HUD and the
/// sounds there are classic. The classic skin is the file layer here; `None` without lazer's data or resources.
// shortcut: the Argon skin's own pieces behind the classic ones (an element classic has no picture for) are not drawn; upgrade with a chain
// that ends in the built-in drawables.
pub fn pick_classic_for_builtin() -> Option<Picked> {
    let index = cached_index().ok()?;
    Some(Picked { user: classic_skin()?, fallback: None, index })
}

/// A built-in skin whose HUD layout lazer's own code gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinHud {
    Argon,
    Triangles,
}

/// The layout of a lazer skin class (`osu.Game.Skinning.ArgonSkin`, ...); `None` for a file skin or a built-in skin without one here.
pub fn builtin_of_class(class: &str) -> Option<BuiltinHud> {
    let c = class.rsplit('.').next().unwrap_or("");
    if c.starts_with("Argon") {
        Some(BuiltinHud::Argon)
    } else if c == "TrianglesSkin" {
        Some(BuiltinHud::Triangles)
    } else {
        None
    }
}

/// Which of lazer's built-in HUD layouts the chosen skin gives (`choice` is `--skin` as for [`pick`]): `Argon` for the Argon look,
/// `Triangles` for the Triangles skin, `None` for a file skin (its HUD stays the legacy one).
pub fn builtin_hud(choice: Option<&str>) -> Option<BuiltinHud> {
    chosen_class(choice).as_deref().and_then(builtin_of_class)
}

/// The class name (`osu.Game.Skinning.ArgonSkin`, ...) of the skin `choice` names (`--skin` as for [`pick`]); `None` for a
/// folder path or a name nothing matches. With no lazer data the Argon look is what lazer starts with.
pub fn chosen_class(choice: Option<&str>) -> Option<String> {
    const ARGON: &str = "osu.Game.Skinning.ArgonSkin";
    if choice.is_some_and(|c| c.trim().eq_ignore_ascii_case("argon")) {
        return Some(ARGON.to_string());
    }
    if choice.map(Path::new).is_some_and(Path::is_dir) || choice.and_then(crate::own_skins::path_of).is_some() {
        return None;
    }
    // No index (no lazer data): the Argon look is what is drawn, as `pick` has it.
    let Some(index) = cached_index().ok() else {
        return choice.is_none().then(|| ARGON.to_string());
    };
    let entry = match choice {
        Some(c) => {
            let words: Vec<String> = c.split_whitespace().map(str::to_lowercase).collect();
            index.skins.iter().filter(|s| !s.delete_pending).find(|s| {
                let n = s.name.to_lowercase();
                words.iter().all(|w| n.contains(w))
            })?
        }
        None => match index.selected() {
            Some(s) => s,
            None => return Some(ARGON.to_string()),
        },
    };
    Some(entry.class.clone())
}

/// Chooses and opens the skin. `choice` is `--skin`: `None` is the selected skin of lazer, `argon` the Argon look,
/// anything else the words of a skin name.
pub fn pick(choice: Option<&str>) -> Result<Option<Picked>, String> {
    if choice.is_some_and(|c| c.trim().eq_ignore_ascii_case("argon")) {
        return Ok(None);
    }
    // A folder path: a skin outside lazer's store (stable's Skins folder), with lazer's settings still read from the
    // index when there is one.
    let own = choice.and_then(crate::own_skins::path_of);
    if let Some(dir) = own.as_deref().or(choice.map(Path::new).filter(|p| p.is_dir())) {
        let index = cached_index().map_err(|e| format!("--skin {}: {e} (lazer's settings come from its database or the index)", dir.display()))?;
        let fallback = match classic_dir() {
            Some(d) => Some(Skin::from_folder(&d, SkinOptions { is_classic_default: true, ..SkinOptions::default() }).map_err(err)?),
            None => None,
        };
        return Ok(Some(Picked { user: Skin::from_folder(dir, SkinOptions::default()).map_err(err)?, fallback, index }));
    }
    let index = match cached_index() {
        Ok(i) => i,
        Err(e) => {
            return match choice {
                Some(c) => Err(format!("--skin {c:?}: {e} (the skins come from lazer's database, or from the index of the lazer database tool)")),
                // No lazer data at all is normal on a PC without lazer; a database or index that is there but bad is not.
                None => {
                    if !e.contains("cannot find reference/library/skins.json") {
                        crate::diag_warn!("skins: {e}; drawing the Argon look");
                    }
                    Ok(None)
                }
            };
        }
    };
    let entry = match choice {
        Some(c) => {
            let words: Vec<String> = c.split_whitespace().map(str::to_lowercase).collect();
            let found = index.skins.iter().filter(|s| !s.delete_pending).find(|s| {
                let n = s.name.to_lowercase();
                words.iter().all(|w| n.contains(w))
            });
            match found {
                Some(s) => s,
                None => {
                    let names: Vec<&str> = index.skins.iter().map(|s| s.name.as_str()).collect();
                    return Err(format!("--skin {c:?}: no skin name contains all those words; the index has: {}", names.join(" | ")));
                }
            }
        }
        None => match index.selected() {
            Some(s) => s,
            None => return Ok(None),
        },
    };
    let classic_path = classic_dir();
    let classic_opts = SkinOptions { is_classic_default: true, ..SkinOptions::default() };
    let (user, fallback) = if entry.class.ends_with("DefaultLegacySkin") {
        // lazer's own classic skin selected: its files are the user layer.
        let dir = classic_path.clone().ok_or_else(|| {
            format!("the selected skin is lazer's classic skin, which needs lazer's resources; {EXTRACT_COMMAND}")
        })?;
        (Skin::from_folder(&dir, classic_opts).map_err(err)?, None)
    } else if entry.is_file_skin() {
        let fb = match &classic_path {
            Some(dir) => Some(Skin::from_folder(dir, classic_opts).map_err(err)?),
            None => None,
        };
        (index.open_entry(entry).map_err(err)?, fb)
    } else {
        // Argon, Triangles and the 2008 skin have no image files here; Argon and Triangles have their own drawing (`lazer_field`, `lazer_hud`).
        return match choice {
            Some(c) if builtin_of_class(&entry.class).is_none() => Err(format!("--skin {c:?} is {} ({}), a built-in skin without image files and without a layout here; only `argon` and the Triangles skin are available", entry.name, entry.class)),
            _ => Ok(None),
        };
    };
    Ok(Some(Picked { user, fallback, index }))
}

/// The active user skin opened (the folder `choice` names, else the selected skin of the index), or `None` for a
/// built-in skin or when no skin can be opened. Shared by the menu background and the menu's skin sounds.
fn active_skin(choice: Option<&str>) -> Option<Skin> {
    if choice.is_some_and(|c| c.trim().eq_ignore_ascii_case("argon")) {
        return None;
    }
    if let Some(dir) = choice.and_then(crate::own_skins::path_of).as_deref().or(choice.map(Path::new).filter(|p| p.is_dir())) {
        return Skin::from_folder(dir, SkinOptions::default()).ok();
    }
    let index = cached_index().ok()?;
    let entry = match choice {
        Some(c) => {
            let words: Vec<String> = c.split_whitespace().map(str::to_lowercase).collect();
            index.skins.iter().filter(|s| !s.delete_pending).find(|s| {
                let n = s.name.to_lowercase();
                words.iter().all(|w| n.contains(w))
            })?
        }
        None => index.selected()?,
    };
    if !entry.is_file_skin() {
        return None;
    }
    index.open_entry(entry).ok()
}

/// Loads the active user skin's `menu-background` texture (`SkinBackground`) as straight RGBA,
/// or `None` when the skin is built-in or lacks a readable `menu-background` image.
// lazer: osu.Game/Graphics/Backgrounds/SkinBackground.cs SkinBackground.load
pub(crate) fn menu_background_texture(choice: Option<&str>) -> Option<(Vec<u8>, [u32; 2])> {
    // A default (built-in) skin class keeps lazer's rotating pictures, exactly as before this shared the lookup.
    if chosen_class(choice).is_some_and(|cls| osu_lazer::main_menu::background::is_default_skin_class(&cls)) {
        return None;
    }
    let tex = active_skin(choice)?.texture("menu-background").ok().flatten()?;
    Some((tex.rgba.to_vec(), [tex.width, tex.height]))
}

/// A menu cursor layer as straight RGBA, with its pixel size and display size.
pub(crate) fn skin_texture(choice: Option<&str>, name: &str) -> Option<(Vec<u8>, [u32; 2], [f32; 2])> {
    // Take the cursor and centre from the same skin. A skin with a complete
    // one-piece cursor must never acquire Classic's cross on top of it.
    let user = active_skin(choice);
    let skin = match user {
        Some(s) if s.texture("cursor").ok().flatten().is_some() => s,
        _ => classic_skin()?,
    };
    let tex = skin.texture(name).ok().flatten()?;
    if tex.is_placeholder() {
        return None;
    }
    Some((tex.rgba.to_vec(), [tex.width, tex.height], [tex.display_width(), tex.display_height()]))
}

/// The active user skin's sound `name` (`welcome`, `menuclick`, ...), or `None` when the skin does not have it
/// (or silences it): the caller stays silent then, as stable does without the file.
/// lazer: LegacySkin.GetSample (non-hit samples, tried bare and with `.wav`/`.mp3`/`.ogg`).
pub(crate) fn skin_sound(choice: Option<&str>, name: &str) -> Option<Vec<u8>> {
    let sample = active_skin(choice)?.sample(&[name]).ok().flatten()?;
    (!sample.silent && !sample.bytes.is_empty()).then_some(sample.bytes)
}

/// Opens the skin and uploads its images (see [`pick`]).
pub fn load(r: &mut Renderer, choice: Option<&str>) -> Result<Selection, String> {
    load_with_map(r, choice, None)
}

/// Which parts of a legacy skin go on the renderer's image pages. Under Presentation=Lazer, lazer's HUD and playfield draw a file skin
/// from their own UI atlas copies, so the legacy painter's copies of those parts would only take memory (a play with a file skin:
/// about 100 MB less private memory at the peak). [`widen`] brings a part back when lazer's piece is not there after all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadScope {
    pub field: bool,
    pub hud: bool,
}

impl LoadScope {
    pub const ALL: Self = Self { field: true, hud: true };

    /// The parts the legacy painter draws in a play of `presentation` (lazer's playfield only when `allow_lazer_field`).
    pub fn for_play(presentation: crate::settings::Presentation, skin_choice: Option<&str>, allow_lazer_field: bool) -> Self {
        let lazer_hud = crate::lazer_hud::choose(presentation, true, skin_choice).is_some();
        let lazer_field = allow_lazer_field && crate::lazer_field::choose(presentation, true, skin_choice);
        Self { field: !lazer_field, hud: !lazer_hud }
    }

    /// Every part `want` needs is uploaded.
    pub fn covers(self, want: Self) -> bool {
        (!want.field || self.field) && (!want.hud || self.hud)
    }
}

/// What a loaded skin chain is for: the skin setting, and the map when its own skin is part of the chain.
pub(crate) fn skin_key(skin: Option<&str>, map: Option<&super::beatmap::MapSkin>) -> Option<String> {
    match map {
        Some(m) => Some(format!("{} + {}", skin.unwrap_or(""), m.key())),
        None => skin.map(str::to_string),
    }
}

/// A cached skin loaded for `loaded_for` (with `cached` its pictures, when it is a file skin) still serves a play that wants `want`
/// and draws the parts in `scope` with the legacy painter.
pub(crate) fn skin_reusable(loaded_for: Option<&str>, want: Option<&str>, cached: Option<&Legacy>, scope: LoadScope) -> bool {
    loaded_for == want && cached.is_none_or(|l| l.scope.covers(scope))
}

/// One skin opened for a play: its chain and index, shared by the legacy load, lazer's HUD and lazer's
/// playfield. Each reader drops a picture's decode once it has uploaded (or copied) it, so the readers
/// decode theirs again instead of the play holding every decode beside the GPU copies. Cloning it only
/// shares the chain. It lives for the attach only: the three readers keep what they uploaded, so a plain
/// retry reopens nothing, and holding every decoded picture for the whole play would only add to its peak.
#[derive(Clone)]
pub(crate) struct OpenedSkin {
    pub stack: Arc<osu_skin::SkinStack>,
    pub index: Arc<SkinIndex>,
    /// [`skin_key`] of the choice and map this was opened for.
    pub skin_key: Option<String>,
    /// The key the HUD and playfield caches name this skin by: the user's name, with the map's skin's key behind it.
    pub load_key: String,
}

/// Opens the skin `choice` names for a play with `map` (see [`super::beatmap::pick_with`]), without
/// uploading anything: [`load_opened`] uploads the legacy part of it, `StackSource` reads the rest.
pub(crate) fn open_skin(choice: Option<&str>, map: Option<&super::beatmap::MapSkin>) -> Result<Option<OpenedSkin>, String> {
    let Some(p) = super::beatmap::pick_with(choice, map)? else { return Ok(None) };
    let name = p.user.name().to_string();
    let stack = match map {
        Some(m) => m.stack(p.user, p.fallback),
        None => SkinStack::new(p.user, p.fallback),
    };
    let load_key = match map {
        Some(m) => format!("{name}+{}", m.key()),
        None => name.clone(),
    };
    Ok(Some(OpenedSkin { stack: Arc::new(stack), index: p.index, skin_key: skin_key(choice, map), load_key }))
}

/// Uploads the pictures of an [`OpenedSkin`] the legacy painter draws in `scope` (see [`load_with_map_scope`]).
pub(crate) fn load_opened(r: &mut Renderer, opened: &OpenedSkin, scope: LoadScope) -> Result<Selection, String> {
    let started = Instant::now();
    let mut legacy = load_skins_from_stack(r, &opened.stack, &opened.index, scope)?;
    legacy.load_ms = started.elapsed().as_secs_f64() * 1000.0;
    // The pictures are on the GPU: the cache's decoded copies (a skin's ~40 MB, probed or cropped pictures
    // included) would otherwise sit beside them to the play's peak. The HUD and playfield readers that run
    // next decode what they draw again (the same files, the same pixels).
    opened.stack.clear_cache();
    Ok(Selection::Legacy(Box::new(legacy)))
}

/// After a play attached lazer's HUD and playfield: when one of them is not there after all (its skin pictures or lazer's files failed to
/// load) the legacy painter draws that part, so a skin loaded without it is loaded again with it, from the skin already opened for
/// the play. Runtime settings carry over. The old load's pictures are freed before the new upload, so the two never sit on the
/// renderer together; if the reload then fails the play draws without the legacy part rather than with a freed one.
pub(crate) fn widen(r: &mut Renderer, legacy: &mut Option<Legacy>, need: LoadScope, opened: Option<&OpenedSkin>) {
    widen_with(r, legacy, need, opened, load_opened);
}

fn widen_with(r: &mut Renderer, legacy: &mut Option<Legacy>, need: LoadScope, opened: Option<&OpenedSkin>, load: impl FnOnce(&mut Renderer, &OpenedSkin, LoadScope) -> Result<Selection, String>) {
    let Some(old) = legacy.as_ref().filter(|l| !l.scope.covers(need)) else { return };
    let scope = LoadScope { field: old.scope.field || need.field, hud: old.scope.hud || need.hud };
    let name = old.name.clone();
    let Some(opened) = opened else {
        crate::diag_warn!("osu-app: the legacy pictures of {name} for lazer's missing HUD or playfield: the skin is not opened");
        return;
    };
    let old = legacy.take().expect("checked above");
    let (cursor_size, auto_cursor_size, hit_lighting, show_trail, map_colours) = (old.cursor_size, old.auto_cursor_size, old.hit_lighting, old.show_trail, old.map_colours);
    old.free(r);
    match load(r, opened, scope) {
        Ok(Selection::Legacy(mut l)) => {
            (l.cursor_size, l.auto_cursor_size, l.hit_lighting, l.show_trail, l.map_colours) = (cursor_size, auto_cursor_size, hit_lighting, show_trail, map_colours);
            *legacy = Some(*l);
        }
        Ok(Selection::Argon) => {}
        Err(e) => crate::diag_warn!("osu-app: the legacy pictures of {name} for lazer's missing HUD or playfield: {e}"),
    }
}

/// [`load`] for one play: the map's own skin goes before the user's (`BeatmapSkinProvidingContainer`), so the stable-look painter draws the
/// map's pictures as lazer's pieces do. With a built-in user skin and a map that provides legacy resources the chain is classic (see
/// [`super::beatmap::for_play`]).
pub fn load_with_map(r: &mut Renderer, choice: Option<&str>, map: Option<&super::beatmap::MapSkin>) -> Result<Selection, String> {
    load_with_map_scope(r, choice, map, LoadScope::ALL)
}

/// [`load_with_map`] putting on the renderer only the pictures of the parts in `scope` (always the cursor). Every part is still read,
/// so a skin fails to load for the same missing elements whatever the scope.
pub fn load_with_map_scope(r: &mut Renderer, choice: Option<&str>, map: Option<&super::beatmap::MapSkin>, scope: LoadScope) -> Result<Selection, String> {
    let started = Instant::now();
    let Some(opened) = open_skin(choice, map)? else { return Ok(Selection::Argon) };
    match load_opened(r, &opened, scope)? {
        Selection::Legacy(mut l) => {
            l.load_ms = started.elapsed().as_secs_f64() * 1000.0;
            Ok(Selection::Legacy(l))
        }
        argon => Ok(argon),
    }
}

/// Uploads the pictures of a user skin (and its optional fall-back) and builds the look. `index` gives lazer's
/// gameplay settings.
pub fn load_skins(r: &mut Renderer, user: Skin, fallback: Option<Skin>, index: &SkinIndex) -> Result<Legacy, String> {
    load_skins_with_map(r, user, fallback, index, None)
}

/// [`load_skins`] with the map's own skin in front of the chain.
pub fn load_skins_with_map(r: &mut Renderer, user: Skin, fallback: Option<Skin>, index: &SkinIndex, map: Option<&super::beatmap::MapSkin>) -> Result<Legacy, String> {
    load_skins_with_map_scope(r, user, fallback, index, map, LoadScope::ALL)
}

fn load_skins_with_map_scope(r: &mut Renderer, user: Skin, fallback: Option<Skin>, index: &SkinIndex, map: Option<&super::beatmap::MapSkin>, scope: LoadScope) -> Result<Legacy, String> {
    let stack = match map {
        Some(m) => m.stack(user, fallback),
        None => SkinStack::new(user, fallback),
    };
    load_skins_from_stack(r, &stack, index, scope)
}

/// [`load_skins_with_map_scope`] over a chain already opened: each picture's decode leaves the chain's
/// cache once uploaded, so the play's other readers (lazer HUD and playfield) decode theirs again.
fn load_skins_from_stack(r: &mut Renderer, stack: &SkinStack, index: &SkinIndex, scope: LoadScope) -> Result<Legacy, String> {
    let started = Instant::now();
    let name = stack.user().name().to_string();
    // A dry pass first: it reads the same pictures `build` uploads (failing on the same missing elements,
    // with nothing on the renderer yet) and hands their decoded sizes to `presize_image_pages`, so the real
    // pass makes each page whole at its final size instead of growing copies (a classic skin's pages fell
    // from ~72 MiB to ~52 MiB measured; see the file-skin test). The decodes stay cached between the passes.
    let mut collect = Uploader { r, stack, seen: HashMap::new(), count: 0, ids: Vec::new(), classic: stack.fallback().is_some(), skin: name.clone(), upload: true, collect: true, sizes: Vec::new() };
    build(&mut collect, stack, index, scope)?;
    let sizes = std::mem::take(&mut collect.sizes);
    collect.r.presize_image_pages(&sizes);
    drop(collect);
    let mut up = Uploader { r, stack, seen: HashMap::new(), count: 0, ids: Vec::new(), classic: stack.fallback().is_some(), skin: name.clone(), upload: true, collect: false, sizes: Vec::new() };
    let mut legacy = match build(&mut up, stack, index, scope) {
        Ok(l) => l,
        Err(e) => {
            // Do not leave the pictures of a skin that failed on the renderer.
            for id in std::mem::take(&mut up.ids) {
                up.r.remove_image(id);
            }
            up.r.set_full_image_pages(false);
            return Err(e);
        }
    };
    up.r.set_full_image_pages(false);
    legacy.images = std::mem::take(&mut up.ids);
    legacy.name = name;
    legacy.uploaded = up.count;
    legacy.scope = scope;
    legacy.load_ms = started.elapsed().as_secs_f64() * 1000.0;
    Ok(legacy)
}

fn circle_set(up: &mut Uploader, stack: &SkinStack, kind: CircleKind, what: &str) -> Result<CircleSet, String> {
    let p = up.need("hitcircle", stack.circle(kind).map_err(err)?)?;
    let circle = up.need(what, p.circle)?;
    let circle = up.img(&circle.value)?;
    let overlay = match &p.overlay {
        Some(o) => Some(up.img(&o.value)?),
        None => None,
    };
    Ok(CircleSet { circle, overlay, overlay_above_number: p.overlay_above_number })
}

fn judge_set(up: &mut Uploader, stack: &SkinStack, kind: JudgementKind, what: &str) -> Result<Option<JudgeSet>, String> {
    match stack.judgement(kind).map_err(err)? {
        None => Err(up.missing(what)),
        Some(l) => match l.value {
            Judgement::Animation { animation, particle } => {
                let frames = up.anim(&animation)?;
                let particle = up.opt(&particle)?;
                Ok(Some(JudgeSet { frames, particle }))
            }
            // A deliberate nothing, or the old skin's slider points: not drawn.
            Judgement::Nothing | Judgement::SliderPoint(_) => Ok(None),
        },
    }
}

fn build(up: &mut Uploader, stack: &SkinStack, index: &SkinIndex, scope: LoadScope) -> Result<Legacy, String> {
    let version = stack.version();
    up.upload = scope.field;
    let hit = circle_set(up, stack, CircleKind::HitCircle, "hitcircle")?;
    let head = circle_set(up, stack, CircleKind::SliderHead, "hitcircle")?;
    let tail = circle_set(up, stack, CircleKind::SliderTail, "hitcircle")?;

    // lazer: OsuLegacySkinTransformer HitCircleText + LegacySpriteText.
    let number = match stack.hit_circle_number().map_err(err)? {
        Some(n) => {
            let mut font = SpriteFont::new(-n.spec.overlap);
            for ch in '0'..='9' {
                if let Some(g) = stack.glyph(&n.spec.prefix, ch, Some(n.max_glyph_size)).map_err(err)? {
                    let img = up.img(&g.value)?;
                    if let Some(id) = img.id {
                        font.insert(ch, id, img.size);
                    }
                }
            }
            Some(font)
        }
        None => None,
    };

    let approach = {
        let t = up.need("approachcircle", stack.approach_circle().map_err(err)?)?;
        Some(up.img(&t.value)?)
    };
    let ball = match stack.slider_ball().map_err(err)? {
        Some(b) => {
            let frames = b.frames.iter().map(|t| up.img(t)).collect::<Result<Vec<_>, _>>()?;
            Some(BallSet { frames, nd: up.opt(&b.nd)?, spec: up.opt(&b.spec)?, colour: colour(b.colour), allow_tint: b.allow_tint })
        }
        None => return Err(up.missing("sliderb")),
    };
    let follow_circle = match stack.slider_follow_circle().map_err(err)? {
        Some(a) => Some(up.anim(&a)?),
        None => return Err(up.missing("sliderfollowcircle")),
    };
    let score_point = match stack.slider_score_point().map_err(err)? {
        Some(a) => Some(up.img(&a.frames[0])?),
        None => return Err(up.missing("sliderscorepoint")),
    };
    let arrow = match stack.reverse_arrow().map_err(err)? {
        Some(a) => {
            let t = up.need("reversearrow", a.texture)?;
            Some(ArrowSet { img: up.img(&t.value)?, black_on_light: a.tint_black_on_light_combo, rotates: a.rotates })
        }
        None => return Err(up.missing("hitcircle")),
    };
    let follow_point = match stack.follow_point().map_err(err)? {
        Some(a) => Some(up.anim(&a)?),
        None => return Err(up.missing("followpoint")),
    };
    let miss = judge_set(up, stack, JudgementKind::Miss, "hit0")?;
    let meh = judge_set(up, stack, JudgementKind::Meh, "hit50")?;
    let ok = judge_set(up, stack, JudgementKind::Ok, "hit100")?;
    let great = judge_set(up, stack, JudgementKind::Great, "hit300")?;
    let tick_miss = judge_set(up, stack, JudgementKind::LargeTickMiss, "slidertickmiss")?;
    let end_miss = judge_set(up, stack, JudgementKind::SliderEndMiss, "sliderendmiss")?;
    // Options > Graphics > Detail settings > Hit lighting (seeded from lazer's `HitLighting`).
    let (hit_lighting, show_trail) = { let s = crate::settings::current(); (s.hit_lighting, s.cursor_trail) };
    let lighting = match stack.texture("lighting").map_err(err)? {
        Some(t) => Some(up.img(&t.value)?),
        None => None,
    };

    // The pieces are fetched one by one through the chain and dropped after their upload: holding them all
    // together (the old `stack.spinner()` parts) made the load's peak the whole spinner beside the GPU pages.
    let spinner = match stack.spinner_meta().map_err(err)? {
        Some(s) => {
            // Only the style's own pieces (plus rpm/spin/clear) are fetched, as `stack.spinner()` gathered them.
            let names: &[&str] = match s.style {
                elements::SpinnerStyle::NewStyle => &["spinner-glow", "spinner-bottom", "spinner-top", "spinner-middle2", "spinner-middle", "spinner-approachcircle", "spinner-rpm", "spinner-spin", "spinner-clear"],
                elements::SpinnerStyle::OldStyle => &["spinner-background", "spinner-circle", "spinner-metre", "spinner-approachcircle", "spinner-rpm", "spinner-spin", "spinner-clear"],
            };
            let part = |up: &mut Uploader, stack: &SkinStack, name: &str| -> Result<Option<Img>, String> {
                if !names.contains(&name) {
                    return Ok(None);
                }
                match stack.texture(name).map_err(err)? {
                    Some(t) => Ok(Some(up.img(&t.value)?)),
                    None => Ok(None),
                }
            };
            Some(SpinnerSet {
                background: part(up, stack, "spinner-background")?,
                background_colour: colour(s.background_colour),
                circle: part(up, stack, "spinner-circle")?,
                metre: part(up, stack, "spinner-metre")?,
                // lazer: LegacyNewStyleSpinner has no approach circle when the classic skin supplies `spinner-top`.
                approach: if s.approach_circle { part(up, stack, "spinner-approachcircle")? } else { None },
                rpm: part(up, stack, "spinner-rpm")?,
                spin: part(up, stack, "spinner-spin")?,
                clear: part(up, stack, "spinner-clear")?,
                blink: s.blink,
                new_style: s.style == elements::SpinnerStyle::NewStyle,
                glow: part(up, stack, "spinner-glow")?,
                bottom: part(up, stack, "spinner-bottom")?,
                top: part(up, stack, "spinner-top")?,
                middle2: part(up, stack, "spinner-middle2")?,
                middle: part(up, stack, "spinner-middle")?,
            })
        }
        None => return Err(up.missing("spinner-background")),
    };

    up.upload = true;
    let cursor = match stack.cursor().map_err(err)? {
        Some(c) => {
            let trail = stack.cursor_trail().map_err(err)?;
            Some(CursorSet {
                cursor: up.img(&c.cursor)?,
                middle: up.opt(&c.middle)?,
                centre: c.centre,
                rotate: c.rotate,
                expand: c.expand,
                trail: match &trail {
                    Some(t) => Some(up.img(&t.texture)?),
                    None => None,
                },
                trail_disjoint: trail.as_ref().is_none_or(|t| t.disjoint),
                trail_rotate: trail.as_ref().is_none_or(|t| t.rotate),
            })
        }
        None => return Err(up.missing("cursor")),
    };
    // lazer: LegacySkin.STABLE_MAGIC_SCALE_FACTOR on cursor, cursormiddle and cursortrail.
    let cursor = cursor.map(|mut c| {
        let k = osu_skin::STABLE_MAGIC_SCALE_FACTOR;
        let shrink = |i: &mut Img| i.size = [i.size[0] / k, i.size[1] / k];
        shrink(&mut c.cursor);
        if let Some(m) = c.middle.as_mut() {
            shrink(m);
        }
        if let Some(t) = c.trail.as_mut() {
            shrink(t);
        }
        c
    });

    // lazer: LegacyCursorParticles: `star2` (also at 1.6 x) tinted by `StarBreakAdditive`.
    let star = match stack.texture("star2").map_err(err)? {
        Some(t) => {
            let mut i = up.img(&t.value)?;
            let k = osu_skin::STABLE_MAGIC_SCALE_FACTOR;
            i.size = [i.size[0] / k, i.size[1] / k];
            Some(i)
        }
        None => None,
    };
    let star_colour = colour(stack.star_break_additive());

    up.upload = scope.hud;
    let mut hud = load_hud(up, stack)?;
    if scope.field && !scope.hud {
        // the spinner's texts are the playfield painter's
        up.upload = true;
        hud.spinner_score = number_font(up, stack, Font::Score, false)?;
    }
    up.upload = true;

    let palette: Vec<Color> = stack.combo_colours().iter().map(|c| colour(*c)).collect();
    Ok(Legacy {
        miss_rolls: Default::default(),
        name: String::new(),
        load_ms: 0.0,
        uploaded: 0,
        scope,
        images: Vec::new(),
        version,
        hit_lighting,
        show_trail,
        cursor_size: index.setting_f64("GameplayCursorSize").unwrap_or(1.0) as f32,
        auto_cursor_size: index.setting_bool("AutoCursorSize").unwrap_or(false),
        combo_normalisation: index.setting_f64("ComboColourNormalisationAmount").unwrap_or(0.2) as f32,
        palette,
        // lazer: `BeatmapColours` alone gates the map's combo colours (`SkinProvidingContainer.AllowColourLookup`); osu-rs's own setting
        // is read when a colour is picked (`Legacy::combo_colour`)
        map_colours: true,
        hit,
        head,
        tail,
        number,
        approach,
        slider_border: colour(stack.slider_border()),
        slider_track: stack.slider_track_override().map(colour),
        ball,
        follow_circle,
        score_point,
        arrow,
        follow_point,
        miss,
        meh,
        ok,
        great,
        tick_miss,
        end_miss,
        lighting,
        spinner,
        cursor,
        star,
        star_colour,
        hud,
        spinner_clear: std::cell::Cell::new((usize::MAX, 0.0)),
    })
}

/// A number font (`LegacySpriteText`): the glyph images of `prefix`, `0-9 , . % x`.
fn number_font(up: &mut Uploader, stack: &SkinStack, font: Font, fixed: bool) -> Result<Option<SpriteFont>, String> {
    let spec = stack.font(font);
    if !stack.has_font(font).map_err(err)? {
        return Ok(None);
    }
    let mut f = SpriteFont::new(-spec.overlap);
    if fixed {
        f = f.fixed_width('5', &[',', '.', '%', 'x']);
    }
    for ch in "0123456789,.%x".chars() {
        if let Some(g) = stack.glyph(&spec.prefix, ch, None).map_err(err)? {
            let img = up.img(&g.value)?;
            if let Some(id) = img.id {
                f.insert(ch, id, img.size);
            }
        }
    }
    Ok(Some(f))
}

fn load_hud(up: &mut Uploader, stack: &SkinStack) -> Result<HudSet, String> {
    // lazer: LegacyDefaultComboCounter's LegacySpriteText is not FixedWidth (only the score counter's is):
    // a `1` takes its own narrow advance instead of the `5` cell it was centred in.
    let combo = number_font(up, stack, Font::Combo, false)?;
    let score = number_font(up, stack, Font::Score, true)?;
    let health = match stack.health_bar().map_err(err)? {
        Some(h) => {
            let bg = up.img(&h.bg)?;
            let fill = match &h.fill {
                Some(a) => Some(up.anim(a)?),
                None => None,
            };
            let marker = if h.new_style { up.opt(&h.marker)? } else { up.opt(&h.ki)? };
            let danger = if h.new_style { None } else { up.opt(&h.ki_danger)? };
            let danger2 = if h.new_style { None } else { up.opt(&h.ki_danger2)? };
            Some(HealthSet { bg, fill, marker, danger, danger2, new_style: h.new_style })
        }
        None => return Err(up.missing("scorebar-bg")),
    };
    let mut hud = HudSet::new(combo, score, health);
    // lazer: LegacyKeyCounterDisplay / LegacyKeyCounter: GetTexture is optional, the display just draws nothing without them.
    hud.key_bg = stack.texture("inputoverlay-background").map_err(err)?.map(|l| up.img(&l.value)).transpose()?;
    hud.key = stack.texture("inputoverlay-key").map_err(err)?.map(|l| up.img(&l.value)).transpose()?;
    hud.key_text = stack.custom_colour("InputOverlayText").map_or([0.0, 0.0, 0.0, 1.0], |c| colour(c.value));
    // lazer: LegacySpinner's bonus and rpm texts are `LegacySpriteText`s without `FixedWidth` (only the score and accuracy
    // counters set it).
    hud.spinner_score = number_font(up, stack, Font::Score, false)?;
    hud.key_count = number_font(up, stack, Font::ScoreEntry, true)?;
    for code in super::overlay::MOD_CODES {
        if let Some(name) = super::overlay::mod_picture(code)
            && let Some(l) = stack.texture(name).map_err(err)?
        {
            hud.mod_icons.push((code, up.img(&l.value)?));
        }
    }
    Ok(hud)
}

#[cfg(test)]
mod scope_tests {
    use super::{load_skins_from_stack, skin_reusable, widen_with, LoadScope, OpenedSkin, Selection, Uploader};

    fn classic_opened() -> OpenedSkin {
        let dir = crate::legacy::classic_dir().expect("lazer's classic skin");
        let skin = || osu_skin::Skin::from_folder(&dir, osu_skin::SkinOptions { is_classic_default: true, ..Default::default() }).unwrap();
        let index = osu_skin::SkinIndex { lazer_version: String::new(), files_root: dir.clone(), selected_skin_id: None, selected_skin_found: false, settings: Default::default(), skins: Vec::new() };
        OpenedSkin { stack: std::sync::Arc::new(osu_skin::SkinStack::new(skin(), Some(skin()))), index: std::sync::Arc::new(index), skin_key: None, load_key: "classic".to_string() }
    }

    fn classic(r: &mut osu_render::Renderer, opened: &OpenedSkin, scope: LoadScope) -> super::Legacy {
        load_skins_from_stack(r, &opened.stack, &opened.index, scope).unwrap()
    }

    #[test]
    fn a_narrow_load_keeps_the_cursor_and_a_fallback_widens_it() {
        let mut r = pollster::block_on(osu_render::Renderer::new_offscreen(64, 64, Default::default())).unwrap();
        let opened = classic_opened();
        let full = classic(&mut r, &opened, LoadScope::ALL);
        let full_count = full.uploaded;
        let narrow = classic(&mut r, &opened, LoadScope { field: false, hud: false });
        let narrow_count = narrow.uploaded;
        assert!(narrow.uploaded < full.uploaded, "{} of {}", narrow.uploaded, full.uploaded);
        assert!(narrow.cursor.as_ref().is_some_and(|c| c.cursor.id.is_some()), "the cursor is always uploaded");
        assert!(narrow.hit.circle.id.is_none() && full.hit.circle.id.is_some());
        let old_cursor = narrow.cursor.as_ref().and_then(|c| c.cursor.id);
        let mut legacy = Some(narrow);
        legacy.as_mut().unwrap().cursor_size = 0.5;
        // lazer's HUD failed to load: the legacy HUD draws, so its pictures come from the skin already
        // opened, after the old load's pictures are freed (never two uploads of the cursor at once)
        widen_with(&mut r, &mut legacy, LoadScope { field: false, hud: true }, Some(&opened), |r, opened, scope| {
            assert!(old_cursor.is_some_and(|id| r.sprite_size(id).is_none()), "the old cursor is freed before the new upload");
            Ok(Selection::Legacy(Box::new(classic(r, opened, scope))))
        });
        let l = legacy.unwrap();
        assert_eq!(l.scope, LoadScope { field: false, hud: true });
        assert!(l.hit.circle.id.is_none() && l.uploaded > narrow_count && l.uploaded < full_count, "{narrow_count} < {} < {full_count}", l.uploaded);
        assert_eq!(l.cursor_size, 0.5, "the play's settings carry over");
        // a scope that covers the need loads nothing again
        let mut legacy = Some(full);
        widen_with(&mut r, &mut legacy, LoadScope::ALL, Some(&opened), |_, _, _| panic!("no reload"));
    }

    #[test]
    fn a_failed_widen_frees_the_old_skin_first() {
        let mut r = pollster::block_on(osu_render::Renderer::new_offscreen(64, 64, Default::default())).unwrap();
        let opened = classic_opened();
        let narrow = classic(&mut r, &opened, LoadScope { field: false, hud: false });
        let old_cursor = narrow.cursor.as_ref().and_then(|c| c.cursor.id);
        let mut legacy = Some(narrow);
        // both lazer pieces failed to attach (a forced failure): the widen reload fails too, and the old
        // load is already freed, so nothing points at freed pictures
        widen_with(&mut r, &mut legacy, LoadScope::ALL, Some(&opened), |r, _, _| {
            assert!(old_cursor.is_some_and(|id| r.sprite_size(id).is_none()), "the old cursor is freed before the reload is tried");
            Err("forced attach failure".to_string())
        });
        assert!(legacy.is_none(), "a failed widen leaves no skin behind");
    }

    // The uploader evicts each decode after uploading it, so a later decode can reuse a freed decode's
    // address. Dedupe must key by the picture (file and size), never by that address: with pointer keys a
    // different picture landing on a freed address was mistaken for the uploaded one (uploads fell 65 -> 38
    // on the classic skin and wrong pictures were drawn). Each B below is allocated right after the previous
    // picture was dropped, which is exactly when the allocator hands the freed block back.
    #[test]
    fn a_picture_reusing_a_freed_pictures_address_is_uploaded_as_itself() {
        fn tex(file: &str, w: u32, h: u32, px: [u8; 4]) -> osu_skin::Tex {
            let mut rgba = Vec::with_capacity((w * h * 4) as usize);
            rgba.extend(std::iter::repeat_n(px, (w * h) as usize).flatten());
            std::sync::Arc::new(osu_skin::Texture { name: file.to_string(), file: file.to_string(), source: 0, width: w, height: h, scale: 1.0, rgba: std::sync::Arc::from(rgba.into_boxed_slice()) })
        }
        let mut r = pollster::block_on(osu_render::Renderer::new_offscreen(64, 64, Default::default())).unwrap();
        let opened = classic_opened();
        let (id_a, mut bs, count) = {
            let mut up = Uploader { r: &mut r, stack: &opened.stack, seen: std::collections::HashMap::new(), count: 0, ids: Vec::new(), classic: false, skin: "test".to_string(), upload: true, collect: false, sizes: Vec::new() };
            let a = tex("a.png", 8, 8, [255, 0, 0, 255]);
            let id_a = up.img(&a).unwrap().id.expect("uploaded");
            drop(a);
            let mut bs = Vec::new();
            for i in 0..8 {
                let b = tex(&format!("b{i}.png"), 16, 4, [0, 0, 255, 255]);
                let img_b = up.img(&b).unwrap();
                assert_ne!(img_b.id, Some(id_a), "b{i} was taken for the dropped a");
                assert_eq!(img_b.px, [16.0, 4.0], "b{i} drew with a's size");
                bs.push(img_b.id.unwrap());
            }
            // ...and the same picture again still dedupes by file, not by its new allocation.
            let a2 = tex("a.png", 8, 8, [255, 0, 0, 255]);
            assert_eq!(up.img(&a2).unwrap().id, Some(id_a));
            // The same file name from another skin of the stack is another picture.
            let other = std::sync::Arc::new(osu_skin::Texture { source: 7, ..(*tex("a.png", 8, 8, [0, 255, 0, 255])).clone() });
            assert_ne!(up.img(&other).unwrap().id, Some(id_a), "another skin's a.png was taken for this one");
            (id_a, bs, up.count)
        };
        assert_eq!(r.sprite_size(id_a), Some([8, 8]));
        for id in bs.drain(..) {
            assert_eq!(r.sprite_size(id), Some([16, 4]));
        }
        assert_eq!(count, 10, "every distinct picture uploaded once");
    }

    // Prints the image pages a big file skin's legacy load lands on (the presize measurement; run with
    // `--nocapture`). A missing skin folder (no `.assets`) leaves nothing to measure.
    #[test]
    fn legacy_load_image_pages_for_a_file_skin() {
        let dir = std::env::var("OSU_RS_UI_SKIN").map(std::path::PathBuf::from).unwrap_or_else(|_| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.assets/stable-skins/Aristia(Edit)+trail"));
        if !dir.is_dir() {
            return;
        }
        let mut r = pollster::block_on(osu_render::Renderer::new_offscreen(64, 64, Default::default())).unwrap();
        let user = osu_skin::Skin::from_folder(&dir, osu_skin::SkinOptions::default()).unwrap();
        let stack = osu_skin::SkinStack::new(user, super::classic_skin());
        let index = osu_skin::SkinIndex { lazer_version: String::new(), files_root: dir.clone(), selected_skin_id: None, selected_skin_found: false, settings: Default::default(), skins: Vec::new() };
        let legacy = load_skins_from_stack(&mut r, &stack, &index, LoadScope::ALL).unwrap();
        println!("legacy file-skin load: uploaded={} load_ms={:.1} image_memory={:?}", legacy.uploaded, legacy.load_ms, r.image_memory());
    }

    #[test]
    fn cached_skin_is_dropped_when_the_setting_changed() {
        let all = LoadScope::ALL;
        assert!(skin_reusable(Some("a"), Some("a"), None, all));
        assert!(skin_reusable(None, None, None, all));
        assert!(!skin_reusable(Some("a"), Some("b"), None, all));
        assert!(!skin_reusable(Some("a"), None, None, all));
    }

    #[test]
    fn a_scope_covers_only_its_parts() {
        let none = LoadScope { field: false, hud: false };
        let hud = LoadScope { field: false, hud: true };
        assert!(LoadScope::ALL.covers(hud) && LoadScope::ALL.covers(none));
        assert!(hud.covers(none) && hud.covers(hud));
        assert!(!hud.covers(LoadScope::ALL) && !none.covers(hud));
    }
}
