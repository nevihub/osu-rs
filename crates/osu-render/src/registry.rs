//! Process-wide registries for fonts and pictures that any `Renderer` loads on first use, so code that only builds a
//! `Scene` (the menu) can bring its own fonts and pictures without holding a renderer.
//!
//! - [`register_image`] keeps RGBA pixels; [`Scene::lazy_sprite`](crate::Scene::lazy_sprite) draws them; each renderer
//!   uploads a picture the first time a scene uses it.
//! - [`register_font`] keeps a TrueType font for [`Scene::stable_text`](crate::Scene::stable_text), which lays text out
//!   the way osu! stable does: glyphs at a small "base" pixel size with the font's own hinted advance widths (`hdmx`
//!   table), then the whole line scaled up by the window scale.

use crate::lazer_font::GlyphCut;
use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::Path;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// A picture registered with [`register_image`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LazyImage(pub(crate) u32);

pub(crate) struct ImageData {
    pub rgba: Vec<u8>,
    pub w: u32,
    pub h: u32,
}

fn images() -> &'static Mutex<Vec<Option<Arc<ImageData>>>> {
    static IMAGES: OnceLock<Mutex<Vec<Option<Arc<ImageData>>>>> = OnceLock::new();
    IMAGES.get_or_init(|| Mutex::new(Vec::new()))
}

/// Keeps a picture (`w * h * 4` bytes of straight RGBA). Returns `None` for a wrong size.
pub fn register_image(rgba: Vec<u8>, w: u32, h: u32) -> Option<LazyImage> {
    if w == 0 || h == 0 || rgba.len() != (w as usize) * (h as usize) * 4 {
        return None;
    }
    let mut g = images().lock().ok()?;
    g.push(Some(Arc::new(ImageData { rgba, w, h })));
    Some(LazyImage(g.len() as u32 - 1))
}

/// Drops the pixels of a registered picture. A scene that still draws it draws nothing; a renderer's GPU copy stays
/// until [`Renderer::remove_lazy_image`](crate::Renderer::remove_lazy_image).
pub fn unregister_image(img: LazyImage) {
    if let Ok(mut g) = images().lock()
        && let Some(slot) = g.get_mut(img.0 as usize)
    {
        *slot = None;
    }
}

pub(crate) fn image_data(i: u32) -> Option<Arc<ImageData>> {
    images().lock().ok()?.get(i as usize).cloned().flatten()
}

/// A picture of the UI atlas as the registry keeps it: pixels, wrap modes and the place the framework's atlas gave it.
/// The pixels are shared (`Arc`): a skin picture the cache decoded is registered by the HUD and the
/// playfield over the same allocation instead of a copy per reader.
pub(crate) struct UiImageData {
    pub rgba: Arc<[u8]>,
    pub w: u32,
    pub h: u32,
    pub wrap_s: crate::ui::Wrap,
    pub wrap_t: crate::ui::Wrap,
    pub place: crate::ui_place::Placement,
    /// The PNG file the pixels came from. Such a picture can rest: `rgba` is empty (as after its upload) and [`ui_image_data`]
    /// reads the file again.
    pub file: Option<Arc<Path>>,
    /// A font glyph that waits on its decoded page: `rgba` is empty, and [`ui_image_data`] cuts the pixels for the upload.
    pub glyph: Option<GlyphCut>,
}

impl UiImageData {
    fn held(&self) -> bool {
        !self.rgba.is_empty() || self.glyph.is_some()
    }
}

/// Pictures for [`Scene::ui_quad`](crate::Scene::ui_quad), kept the same way as [`register_image`]'s: each renderer
/// writes one into its UI atlas pages the first time a scene draws it, at the place the registration gave it.
fn ui_images() -> &'static Mutex<Vec<Option<Arc<UiImageData>>>> {
    static IMAGES: OnceLock<Mutex<Vec<Option<Arc<UiImageData>>>>> = OnceLock::new();
    IMAGES.get_or_init(|| Mutex::new(Vec::new()))
}

thread_local! {
    static UI_REGISTRATIONS: RefCell<Option<Vec<crate::UiImage>>> = const { RefCell::new(None) };
}

/// Captures only pictures registered on this thread, so unrelated background loads stay lazy.
pub fn capture_ui_registrations<R>(load: impl FnOnce() -> R) -> (R, Vec<crate::UiImage>) {
    struct ResetCapture;
    impl Drop for ResetCapture {
        fn drop(&mut self) {
            UI_REGISTRATIONS.with(|slot| slot.borrow_mut().take());
        }
    }

    UI_REGISTRATIONS.with(|slot| {
        let mut slot = slot.borrow_mut();
        assert!(slot.is_none(), "nested UI registration capture");
        *slot = Some(Vec::new());
    });
    let _reset = ResetCapture;
    let result = load();
    let images = UI_REGISTRATIONS.with(|slot| slot.borrow_mut().take().expect("active UI registration capture"));
    (result, images)
}

/// [`register_ui_image_in`] for an unnamed picture of the game's texture store with no wrap (`WrapMode.None`).
pub fn register_ui_image(rgba: Vec<u8>, w: u32, h: u32) -> Option<crate::UiImage> {
    register_ui_image_in(crate::UiStore::Textures, None, rgba, w, h, crate::Wrap::None, crate::Wrap::None)
}

/// framework: `TextureStore.loadRaw`: keeps a picture for the UI atlas (`w * h * 4` bytes of straight RGBA, the pixels of one
/// framework texture) and gives it its place in the atlas of `store` now, as the framework does when it makes the texture
/// (`TextureAtlas.Add`): the place depends on the order of the registrations, not on when a scene first draws it. `name`
/// is the texture's lookup name (a glyph: `Torus-Bold/S`); a name that [`set_ui_atlas_script`](crate::set_ui_atlas_script)
/// knows takes the recorded place. `wrap_s` and `wrap_t` are the wrap modes of the texture (they decide the padding).
/// Returns `None` for a wrong buffer size. A picture an atlas page cannot hold (more than 976 pixels on a side) gets a texture of
/// its own at its full size, as the framework gives such a texture no atlas (`TextureStore.Get`); it takes no atlas place.
///
/// The picture stays for the whole session (game icons, glyphs, lazer's resources). For a picture that goes away, see
/// [`register_ui_image_leased`] and [`register_ui_image_large`].
pub fn register_ui_image_in(
    store: crate::UiStore,
    name: Option<&str>,
    rgba: Vec<u8>,
    w: u32,
    h: u32,
    wrap_s: crate::Wrap,
    wrap_t: crate::Wrap,
) -> Option<crate::UiImage> {
    register_ui_image_shared(store, name, Arc::from(rgba.into_boxed_slice()), w, h, wrap_s, wrap_t)
}

/// [`register_ui_image_in`] over pixels already shared (a skin cache's decoded picture): no copy is made.
pub fn register_ui_image_shared(
    store: crate::UiStore,
    name: Option<&str>,
    rgba: Arc<[u8]>,
    w: u32,
    h: u32,
    wrap_s: crate::Wrap,
    wrap_t: crate::Wrap,
) -> Option<crate::UiImage> {
    if w == 0 || h == 0 || rgba.len() != (w as usize) * (h as usize) * 4 {
        return None;
    }
    let place = crate::ui_place::place(store, name, w, h)?;
    push_ui_image(UiImageData { rgba, w, h, wrap_s, wrap_t, place, file: None, glyph: None })
}

/// [`register_ui_image_in`] (no wrap) for a glyph of a font page. Its pixels are cut when a renderer uploads it, or now with `cut_now`.
pub(crate) fn register_ui_glyph(store: crate::UiStore, name: &str, glyph: GlyphCut, w: u32, h: u32, cut_now: bool) -> Option<crate::UiImage> {
    let place = crate::ui_place::place(store, Some(name), w, h)?;
    let (rgba, glyph) = if cut_now { (glyph.pixels(w, h), None) } else { (Arc::from([]), Some(glyph)) };
    push_ui_image(UiImageData { rgba, w, h, wrap_s: crate::Wrap::None, wrap_t: crate::Wrap::None, place, file: None, glyph })
}

/// The straight RGBA pixels of a picture file.
pub fn read_ui_file(file: &Path) -> Option<(Arc<[u8]>, u32, u32)> {
    let img = image::load_from_memory(&std::fs::read(file).ok()?).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    Some((img.into_raw().into(), w, h))
}

/// [`register_ui_image_shared`] (no wrap) for the pixels [`read_ui_file`] gave for `file`: they can be let go
/// ([`rest_ui_images`]) and drawn from the file again.
pub fn register_ui_image_file(name: &str, file: Arc<Path>, rgba: Arc<[u8]>, w: u32, h: u32) -> Option<crate::UiImage> {
    if w == 0 || h == 0 || rgba.len() != (w as usize) * (h as usize) * 4 {
        return None;
    }
    let place = crate::ui_place::place(crate::UiStore::Textures, Some(name), w, h)?;
    push_ui_image(UiImageData { rgba, w, h, wrap_s: crate::Wrap::None, wrap_t: crate::Wrap::None, place, file: Some(file), glyph: None })
}

/// Whether `img` has a texture of its own instead of a place in the atlas (more than 976 pixels on a side).
pub fn ui_image_stands_alone(img: crate::UiImage) -> bool {
    ui_images().lock().is_ok_and(|g| g.get(img.0 as usize).and_then(Option::as_ref).is_some_and(|d| d.place.page == crate::ui_place::STANDALONE))
}

/// How often [`rest_ui_images`] ran, and the pictures it let go that [`wake_ui_images`] has not read again.
static RESTING: Mutex<(u32, Vec<u32>)> = Mutex::new((0, Vec::new()));

/// `d` over other pixels: none for a resting picture.
fn over(d: &UiImageData, rgba: Arc<[u8]>) -> Arc<UiImageData> {
    Arc::new(UiImageData { rgba, w: d.w, h: d.h, wrap_s: d.wrap_s, wrap_t: d.wrap_t, place: d.place, file: d.file.clone(), glyph: None })
}

/// Drops the decoded pixels of the file pictures `which` (their file) picks that no renderer has uploaded yet. One that is
/// drawn meanwhile reads its file then.
pub fn rest_ui_images(which: impl Fn(&Path) -> bool) {
    let (Ok(mut resting), Ok(mut g)) = (RESTING.lock(), ui_images().lock()) else { return };
    resting.0 += 1;
    for (i, slot) in g.iter_mut().enumerate() {
        if let Some(d) = slot && !d.rgba.is_empty() && d.file.as_deref().is_some_and(&which) {
            *slot = Some(over(d, Arc::from([])));
            resting.1.push(i as u32);
        }
    }
}

/// File-backed standalone UI pictures (`place.page == STANDALONE`) whose file matches `which`.
pub(crate) fn standalone_file_ui_images(which: impl Fn(&Path) -> bool) -> Vec<u32> {
    let Ok(g) = ui_images().lock() else { return Vec::new() };
    g.iter().enumerate().filter_map(|(i, slot)| {
        let d = slot.as_ref()?;
        (d.place.page == crate::ui_place::STANDALONE && d.file.as_deref().is_some_and(&which)).then_some(i as u32)
    }).collect()
}

/// Marks evicted file-backed UI pictures as resting so [`wake_ui_images`] decodes them in the background before return.
pub(crate) fn mark_ui_images_resting(ids: &[u32]) {
    if ids.is_empty() { return }
    if let (Ok(mut resting), Ok(mut g)) = (RESTING.lock(), ui_images().lock()) {
        resting.0 += 1;
        for &i in ids {
            if let Some(Some(d)) = g.get_mut(i as usize) && d.file.is_some() {
                if !d.rgba.is_empty() { *d = over(d, Arc::from([])); }
                if !resting.1.contains(&i) { resting.1.push(i); }
            }
        }
    }
}

/// Reads the resting pictures' files again, each file once, until a new [`rest_ui_images`]. For a worker thread.
pub fn wake_ui_images() {
    let (run, ids) = RESTING.lock().map(|mut r| (r.0, std::mem::take(&mut r.1))).unwrap_or_default();
    let mut files: HashMap<Arc<Path>, Vec<u32>> = HashMap::new();
    for i in ids {
        if let Some(file) = resting_file(i) { files.entry(file).or_default().push(i) }
    }
    let mut files: Vec<_> = files.into_iter().collect();
    while let Some((file, ids)) = files.pop() {
        let read = read_ui_file(&file);
        let Ok(mut resting) = RESTING.lock() else { return };
        if resting.0 != run {
            resting.1.extend(ids.into_iter().chain(files.into_iter().flat_map(|(_, ids)| ids)));
            return;
        }
        let Some((rgba, ..)) = read else { continue };
        for i in ids { fill(i, &rgba); }
    }
}

fn resting_file(i: u32) -> Option<Arc<Path>> {
    let g = ui_images().lock().ok()?;
    let d = g.get(i as usize)?.as_ref()?;
    d.file.clone().filter(|_| d.rgba.is_empty())
}

fn fill(i: u32, rgba: &Arc<[u8]>) {
    if let Ok(mut g) = ui_images().lock()
        && let Some(Some(d)) = g.get_mut(i as usize)
        && d.rgba.is_empty()
        && rgba.len() == d.w as usize * d.h as usize * 4
    {
        *d = over(d, Arc::clone(rgba));
    }
}

fn push_ui_image(data: UiImageData) -> Option<crate::UiImage> {
    let mut g = ui_images().lock().ok()?;
    g.push(Some(Arc::new(data)));
    let image = crate::UiImage(g.len() as u32 - 1);
    UI_REGISTRATIONS.with(|slot| {
        if let Some(images) = slot.borrow_mut().as_mut() {
            images.push(image);
        }
    });
    Some(image)
}

/// The owner of a UI picture that goes away: when the last owner drops it, the picture is queued for release, and the next frame
/// of every renderer frees what it holds (the pixels, the atlas count, a texture of its own). Nothing is freed mid-frame: the
/// queue is drained once, before a frame's pictures are uploaded.
///
/// lazer: `TextureWithRefCount` / `LargeTextureStore` (a texture is purged when every consumer let go), `Skin.Dispose` (a skin's
/// texture store is disposed with the skin).
#[derive(Debug)]
pub struct UiImageLease(pub(crate) crate::UiImage);

impl UiImageLease {
    pub fn image(&self) -> crate::UiImage {
        self.0
    }
}

impl Drop for UiImageLease {
    fn drop(&mut self) {
        if let Ok(mut q) = release_queue().lock() {
            q.push(self.0.0);
            RELEASE_PENDING.store(true, Ordering::Release);
        }
    }
}

fn release_queue() -> &'static Mutex<Vec<u32>> {
    static Q: OnceLock<Mutex<Vec<u32>>> = OnceLock::new();
    Q.get_or_init(|| Mutex::new(Vec::new()))
}

static RELEASE_PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The pictures whose last owner dropped since the last call (empty after one atomic load when none did). A renderer frees each
/// one and then the registry forgets its pixels, so a renderer never meets a freed picture half-way.
pub(crate) fn take_released() -> Vec<u32> {
    if !RELEASE_PENDING.swap(false, Ordering::Acquire) {
        return Vec::new();
    }
    release_queue().lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
}

/// [`register_ui_image_in`] for a picture that goes away with its owner: it takes an atlas place like any other (the framework's
/// atlas never gives space back, so the place stays taken), but its pixels and its share of its page are freed after the
/// owner drops. Used for a user skin's pictures, which lazer disposes when the skin changes.
pub fn register_ui_image_leased(
    store: crate::UiStore,
    name: Option<&str>,
    rgba: Vec<u8>,
    w: u32,
    h: u32,
    wrap_s: crate::Wrap,
    wrap_t: crate::Wrap,
) -> Option<UiImageLease> {
    register_ui_image_in(store, name, rgba, w, h, wrap_s, wrap_t).map(UiImageLease)
}

/// [`register_ui_image_leased`] over pixels already shared: no copy is made (see [`register_ui_image_shared`]).
pub fn register_ui_image_leased_shared(
    store: crate::UiStore,
    name: Option<&str>,
    rgba: Arc<[u8]>,
    w: u32,
    h: u32,
    wrap_s: crate::Wrap,
    wrap_t: crate::Wrap,
) -> Option<UiImageLease> {
    register_ui_image_shared(store, name, rgba, w, h, wrap_s, wrap_t).map(UiImageLease)
}

/// A picture with a texture of its own at any size, never in the atlas (framework: `LargeTextureStore`, which "bypasses atlasing and
/// removes textures from memory after dereferenced by all consumers"), freed after the owner drops: a beatmap's cover.
/// shortcut: the texture has the mip chain of an atlas-less picture (a third more memory), where `LargeTextureStore` uses manual
/// mipmaps and so none for a cover; drop the chain when covers are drawn at a minified size by a pixel check.
pub fn register_ui_image_large(rgba: Vec<u8>, w: u32, h: u32) -> Option<UiImageLease> {
    if w == 0 || h == 0 || rgba.len() != (w as usize) * (h as usize) * 4 {
        return None;
    }
    let place = crate::ui_place::Placement { page: crate::ui_place::STANDALONE, x: 0, y: 0 };
    push_ui_image(UiImageData { rgba: Arc::from(rgba.into_boxed_slice()), w, h, wrap_s: crate::Wrap::None, wrap_t: crate::Wrap::None, place, file: None, glyph: None }).map(UiImageLease)
}

/// What the registry holds: pictures still kept for an upload, and the bytes of their pixels (a glyph not cut yet has none).
pub fn ui_registry_stats() -> (usize, usize) {
    let g = ui_images().lock().expect("ui images");
    let live = g.iter().flatten().filter(|d| d.held());
    (live.clone().count(), live.map(|d| d.rgba.len()).sum())
}

/// Drops the pixels of a registered UI picture. A renderer's atlas copy stays until
/// [`Renderer::remove_ui_image`](crate::Renderer::remove_ui_image). Its place stays taken, as in the framework.
pub fn unregister_ui_image(img: crate::UiImage) {
    if let Ok(mut g) = ui_images().lock()
        && let Some(slot) = g.get_mut(img.0 as usize)
    {
        *slot = None;
    }
}

static RELEASE_UI_PIXELS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Makes the renderer that uploads a UI picture drop the registry's pixel copy right after the upload (the atlas page on the
/// GPU, and its mip source on the CPU, keep the picture). Only for a process with one renderer: a second renderer that meets a
/// picture the first one already uploaded would find no pixels and draw nothing. Off by default (tests make many renderers).
pub fn release_ui_pixels_after_upload(on: bool) {
    RELEASE_UI_PIXELS.store(on, Ordering::Relaxed);
}

/// Called after a renderer wrote picture `i` to its atlas.
pub(crate) fn ui_image_uploaded(i: u32) {
    if RELEASE_UI_PIXELS.load(Ordering::Relaxed) {
        if let Ok(mut r) = RESTING.lock() { r.1.retain(|&x| x != i) }
        if let Ok(mut g) = ui_images().lock() && let Some(slot) = g.get_mut(i as usize) {
            *slot = slot.take().filter(|d| d.file.is_some()).map(|d| over(&d, Arc::from([])));
        }
    }
}

/// Picture `i` with its pixels; a glyph's are cut here, for this one use.
pub(crate) fn ui_image_data(i: u32) -> Option<Arc<UiImageData>> {
    let d = ui_image_entry(i)?;
    Some(match &d.glyph { Some(glyph) => over(&d, glyph.pixels(d.w, d.h)), None => d })
}

/// Picture `i` as it is kept, for its size and place: a glyph may not be cut yet.
pub(crate) fn ui_image_entry(i: u32) -> Option<Arc<UiImageData>> {
    if let Some(file) = resting_file(i) { fill(i, &read_ui_file(&file)?.0) }
    ui_images().lock().ok()?.get(i as usize).cloned().flatten().filter(|d| d.held())
}

/// The pixels and size of a registered UI picture while the registry still has them (see [`release_ui_pixels_after_upload`]), to
/// register the same picture again without a second copy.
pub fn ui_image_pixels(img: crate::UiImage) -> Option<(Arc<[u8]>, u32, u32)> {
    let g = ui_images().lock().ok()?;
    g.get(img.0 as usize)?.as_ref().filter(|d| !d.rgba.is_empty()).map(|d| (Arc::clone(&d.rgba), d.w, d.h))
}

/// A font registered with [`register_font`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FontId(pub(crate) u16);

pub(crate) struct FontData {
    pub font: fontdue::Font,
    /// Indexed by ppem (0..=255): advance per glyph index (the `hdmx` table); empty where the font has no record.
    hdmx: Vec<Vec<u8>>,
    /// Glyph indices of the old-style digits (`zero.alt`...), when asked for and present.
    alt_digits: Option<[u16; 10]>,
    fallback: AtomicU32,
}

/// Fonts live for the whole process, so they are leaked into fixed slots: a lookup (per character, per frame) is two
/// atomic loads and no lock. Registering is rare (startup).
const MAX_FONTS: usize = 64;
static FONTS: [OnceLock<&'static FontData>; MAX_FONTS] = [const { OnceLock::new() }; MAX_FONTS];
static FONT_COUNT: AtomicUsize = AtomicUsize::new(0);

fn be16(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(i..i + 2)?.try_into().ok()?))
}
fn be32(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

fn table<'a>(font: &'a [u8], tag: &[u8; 4]) -> Option<&'a [u8]> {
    let n = be16(font, 4)? as usize;
    for k in 0..n {
        let e = 12 + 16 * k;
        if font.get(e..e + 4)? == tag {
            let (off, len) = (be32(font, e + 8)? as usize, be32(font, e + 12)? as usize);
            return font.get(off..off + len);
        }
    }
    None
}

fn parse_hdmx(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut out = vec![Vec::new(); 256];
    let (Some(hdmx), Some(maxp)) = (table(bytes, b"hdmx"), table(bytes, b"maxp")) else { return out };
    let (Some(records), Some(size), Some(glyphs)) = (be16(hdmx, 2), be32(hdmx, 4), be16(maxp, 4)) else { return out };
    for r in 0..records as usize {
        let at = 8 + r * size as usize;
        let Some(rec) = hdmx.get(at..at + 2 + glyphs as usize) else { break };
        out[rec[0] as usize] = rec[2..].to_vec();
    }
    out
}

/// Glyph index of the first custom glyph name in `post` (format 2) that equals `name`.
fn glyph_by_name(post: &[u8], name: &str) -> Option<u16> {
    if be32(post, 0)? != 0x0002_0000 {
        return None;
    }
    let n = be16(post, 32)? as usize;
    let mut names = Vec::new();
    let mut p = 34 + 2 * n;
    while p < post.len() {
        let l = post[p] as usize;
        names.push(post.get(p + 1..p + 1 + l)?);
        p += 1 + l;
    }
    for g in 0..n {
        let idx = be16(post, 34 + 2 * g)? as usize;
        if idx >= 258 && names.get(idx - 258).is_some_and(|s| *s == name.as_bytes()) {
            return Some(g as u16);
        }
    }
    None
}

/// Keeps a TrueType font. With `oldstyle_digits` the digits `0..9` are drawn with the font's `*.alt` glyphs (Aller's
/// old-style figures, which is what stable shows). The same font asked for again (the menu and the play each load stable's)
/// is the one already kept: a parsed font holds its outlines, megabytes for five of them.
pub fn register_font(bytes: &[u8], oldstyle_digits: bool) -> Option<FontId> {
    static KEPT: Mutex<Vec<(u64, FontId)>> = Mutex::new(Vec::new());
    let mut h = DefaultHasher::new();
    (bytes, oldstyle_digits).hash(&mut h);
    let key = h.finish();
    // Held until the font is parsed, so two threads asking at once parse it once.
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, id)) = kept.iter().find(|(k, _)| *k == key) {
        return Some(*id);
    }
    // Only fonts using `*.alt` old-style digits call `rasterize_indexed` on unmapped glyphs.
    let settings = fontdue::FontSettings { load_substitutions: oldstyle_digits, ..fontdue::FontSettings::default() };
    let font = fontdue::Font::from_bytes(bytes, settings).ok()?;
    let alt_digits = if oldstyle_digits {
        let post = table(bytes, b"post");
        let names = ["zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine"];
        let mut a = [0u16; 10];
        let mut ok = post.is_some();
        for (i, n) in names.iter().enumerate() {
            match post.and_then(|p| glyph_by_name(p, &format!("{n}.alt"))) {
                Some(g) => a[i] = g,
                None => ok = false,
            }
        }
        ok.then_some(a)
    } else {
        None
    };
    let data = FontData { font, hdmx: parse_hdmx(bytes), alt_digits, fallback: AtomicU32::new(0) };
    let n = FONT_COUNT.fetch_add(1, Ordering::AcqRel);
    if n >= MAX_FONTS {
        FONT_COUNT.store(MAX_FONTS, Ordering::Release);
        return None;
    }
    FONTS[n].set(Box::leak(Box::new(data))).ok()?;
    let id = FontId(n as u16);
    kept.push((key, id));
    Some(id)
}

/// Characters `font` lacks are taken from `fallback`.
pub fn set_font_fallback(font: FontId, fallback: FontId) {
    if let Some(d) = font_data(font) {
        d.fallback.store(fallback.0 as u32 + 1, Ordering::Relaxed);
    }
}

pub(crate) fn font_data(f: FontId) -> Option<&'static FontData> {
    FONTS.get(f.0 as usize)?.get().copied()
}

impl FontData {
    /// The font that draws `ch` (this one or a fallback) and its glyph index there; `None` when nobody has it.
    pub fn resolve(&self, me: FontId, ch: char) -> Option<(FontId, u16)> {
        if ch == ' ' || ch == '\u{a0}' {
            return Some((me, self.font.lookup_glyph_index(' ')));
        }
        if let Some(alt) = &self.alt_digits
            && ch.is_ascii_digit()
        {
            return Some((me, alt[(ch as u8 - b'0') as usize]));
        }
        let g = self.font.lookup_glyph_index(ch);
        if g != 0 {
            return Some((me, g));
        }
        let fb = match self.fallback.load(Ordering::Relaxed) {
            0 => return None,
            v => FontId(v as u16 - 1),
        };
        font_data(fb)?.resolve(fb, ch)
    }

    /// Advance in whole base pixels at `ppem`: the font's hinted width when its `hdmx` has the size, else the rounded
    /// scaled advance.
    pub fn advance(&self, gi: u16, ppem: u16) -> f32 {
        if let Some(w) = self.hdmx[ppem.min(255) as usize].get(gi as usize) {
            return *w as f32;
        }
        self.font.metrics_indexed(gi, ppem as f32).advance_width.round()
    }
}

/// Advance in base pixels of `ch` at `ppem` in `font` (or its fallback); 0 for a character nobody has.
pub fn char_advance(font: FontId, ppem: u16, ch: char) -> f32 {
    let Some(fd) = font_data(font) else { return 0.0 };
    match fd.resolve(font, ch) {
        Some((f, gi)) if f == font => fd.advance(gi, ppem),
        Some((f, gi)) => font_data(f).map_or(0.0, |d| d.advance(gi, ppem)),
        None => 0.0,
    }
}

/// Width in base pixels of `s` at `ppem` in `font`, as [`Scene::stable_text`](crate::Scene::stable_text) lays it out.
/// Characters nobody has count as zero.
pub fn text_width(font: FontId, ppem: u16, s: &str) -> f32 {
    let mut w = 0.0;
    for ch in s.chars() {
        w += char_advance(font, ppem, ch);
    }
    w
}

/// Whether `font` (or its fallback) can draw `ch`.
pub fn font_has(font: FontId, ch: char) -> bool {
    font_data(font).is_some_and(|d| d.resolve(font, ch).is_some())
}

