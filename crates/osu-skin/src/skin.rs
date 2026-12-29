//! One skin: its files, its `skin.ini`, and lazer's per-skin lookups for textures and samples.

use crate::files::{get_extension, strip_extension, FileSet};
use crate::ini::{Colour, SkinConfig};
use crate::sound::{fallback_sample_names, is_silent, HitSample, Sample, SAMPLE_EXTENSIONS};
use crate::texture::{decode, Texture};
use crate::SkinError;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// Switches that make one `Skin` behave like one of lazer's skin classes.
#[derive(Debug, Clone, Copy)]
pub struct SkinOptions {
    /// lazer: `LegacySkin.AllowHighResolutionSprites` (true; false for a beatmap skin).
    pub allow_high_resolution_sprites: bool,
    /// lazer: `LegacySkin.UseCustomSampleBanks` (false; true for a beatmap skin).
    pub use_custom_sample_banks: bool,
    /// This skin plays lazer's built-in classic skin (`DefaultLegacySkin`). Applies that class's defaults
    /// (slider ball colour 2,170,255, `AllowSliderBallTint` true, version 2.7) and its special cases
    /// (no spinner approach circle, black reverse arrow on light combo colours).
    pub is_classic_default: bool,
    /// lazer: `SkinConfiguration.AllowDefaultComboColoursFallback` (true; false for a beatmap skin).
    pub allow_default_combo_colours: bool,
}

impl Default for SkinOptions {
    fn default() -> Self {
        SkinOptions {
            allow_high_resolution_sprites: true,
            use_custom_sample_banks: false,
            is_classic_default: false,
            allow_default_combo_colours: true,
        }
    }
}

/// A legacy-format skin.
pub struct Skin {
    name: String,
    files: FileSet,
    config: SkinConfig,
    options: SkinOptions,
    cache: Mutex<HashMap<String, Option<Arc<Texture>>>>,
    problems: Mutex<Vec<String>>,
    /// This skin's `Texture::source`.
    id: u32,
}

impl std::fmt::Debug for Skin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Skin").field("name", &self.name).field("files", &self.files.len()).finish()
    }
}

impl Skin {
    /// Builds a skin from its files and reads `skin.ini` from them.
    ///
    /// lazer: Skin constructor. The file `skin.ini` is looked up like any file (case-insensitive, root only).
    /// With a `skin.ini`, the configuration starts as the decoder template (version 1.0), then the class
    /// defaults are applied, then the file is parsed over them. Without one, the version is 2.7 (latest).
    pub fn from_files(name: &str, files: FileSet, options: SkinOptions) -> Result<Skin, SkinError> {
        let mut config = match files.read("skin.ini")? {
            Some((_, bytes)) => {
                let mut c = SkinConfig::template();
                apply_class_defaults(&mut c, &options);
                c.allow_default_combo_colours = options.allow_default_combo_colours;
                c.parse_into(&bytes);
                c
            }
            None => {
                let mut c = SkinConfig::latest();
                apply_class_defaults(&mut c, &options);
                c
            }
        };
        config.allow_default_combo_colours = options.allow_default_combo_colours;
        Ok(Skin {
            name: name.to_string(),
            files,
            config,
            options,
            cache: Mutex::new(HashMap::new()),
            problems: Mutex::new(Vec::new()),
            id: {
                static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
                NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            },
        })
    }

    /// A skin read from a plain folder (the optional fallback source: a copy of lazer's classic skin files,
    /// or any other skin folder).
    pub fn from_folder(dir: &Path, options: SkinOptions) -> Result<Skin, SkinError> {
        let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Skin::from_files(&name, FileSet::from_folder(dir)?, options)
    }

    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn config(&self) -> &SkinConfig {
        &self.config
    }
    pub fn files(&self) -> &FileSet {
        &self.files
    }
    pub fn options(&self) -> &SkinOptions {
        &self.options
    }

    /// Image or sound files that were listed but could not be used (undecodable image).
    /// lazer drops them silently; the list lets a report say why an element is missing.
    pub fn problems(&self) -> Vec<String> {
        self.problems.lock().unwrap().clone()
    }

    /// Drops every decoded picture (a later lookup decodes it again from the files).
    pub fn clear_cache(&self) {
        self.cache.lock().unwrap().clear();
    }

    /// Drops the entry holding this very decode (a holder outside the cache keeps the pixels alive).
    pub fn evict_texture(&self, t: &Arc<Texture>) {
        self.cache.lock().unwrap().retain(|_, v| !matches!(v, Some(x) if Arc::ptr_eq(x, t)));
    }

    /// Drops the pixels of every decoded picture and keeps the rest of it (size, scale, file), for a reader that holds the pixels it
    /// still needs. Until [`clear_cache`](Self::clear_cache) a lookup answers with such a picture.
    pub fn drop_pixels(&self) {
        for t in self.cache.lock().unwrap().values_mut().flatten() {
            *t = Arc::new(Texture { name: t.name.clone(), file: t.file.clone(), rgba: Arc::from([]), ..**t });
        }
    }

    /// What the decode cache holds: entries, and the decoded pixels' bytes (shared `Arc`s counted once per entry).
    pub fn cache_stats(&self) -> (usize, usize) {
        let g = self.cache.lock().unwrap();
        (g.len(), g.values().filter_map(|t| t.as_ref()).map(|t| t.rgba.len()).sum())
    }

    // ---- textures ----------------------------------------------------------------------------------------

    /// lazer: LegacySkin.GetTexture.
    ///
    /// Tries `<name>@2x` first (scale 2) when high-resolution sprites are allowed, then `<name>` (scale 1).
    /// Each candidate is looked up as the exact name, then `.png`, then `.jpg` appended
    /// (osu.Framework TextureLoaderStore); the first existing file is the only one tried, and a file that
    /// does not decode counts as absent. Names are case-insensitive and `\` equals `/`.
    ///
    /// `Ok(None)` when the skin has no such image. Results are cached.
    pub fn texture(&self, component_name: &str) -> Result<Option<Arc<Texture>>, SkinError> {
        if component_name.is_empty() {
            return Ok(None);
        }
        if let Some(hit) = self.cache.lock().unwrap().get(component_name) {
            return Ok(hit.clone());
        }
        let tex = self.texture_uncached(component_name)?;
        self.cache.lock().unwrap().insert(component_name.to_string(), tex.clone());
        Ok(tex)
    }

    fn texture_uncached(&self, component_name: &str) -> Result<Option<Arc<Texture>>, SkinError> {
        let mut name = component_name.to_string();
        match component_name {
            "Menu/fountain-star" => name = "star2".into(),
            "Intro/Welcome/welcome_text" => name = "welcome_text".into(),
            _ => {}
        }
        let mut found: Option<(f32, Texture)> = None;
        if self.options.allow_high_resolution_sprites {
            // Stable strips `@2x` from names that carry it; lazer does the same.
            name = name.replace("@2x", "");
            let two = format!("{}@2x{}", strip_extension(&name), get_extension(&name));
            if let Some(t) = self.load(&name, &two)? {
                found = Some((2.0, t));
            }
        }
        if found.is_none()
            && let Some(t) = self.load(&name, &name)?
        {
            found = Some((1.0, t));
        }
        Ok(found.map(|(scale, mut t)| {
            t.scale = scale;
            Arc::new(t)
        }))
    }

    /// osu.Framework TextureLoaderStore: the candidates `name`, `name.png`, `name.jpg`; first existing wins.
    fn load(&self, component: &str, file_name: &str) -> Result<Option<Texture>, SkinError> {
        for cand in [file_name.to_string(), format!("{file_name}.png"), format!("{file_name}.jpg")] {
            if let Some((listed, bytes)) = self.files.read(&cand)? {
                let decoded = decode(&bytes);
                // Release a disk read before allocating the shared pixel buffer.
                drop(bytes);
                return Ok(match decoded {
                    Some((width, height, rgba)) => {
                        Some(Texture { name: component.to_string(), file: listed.to_owned(), source: self.id, width, height, scale: 1.0, rgba: Arc::from(rgba.into_boxed_slice()) })
                    }
                    None => {
                        self.problems.lock().unwrap().push(format!("{listed}: not a readable PNG/JPEG image"));
                        None
                    }
                });
            }
        }
        Ok(None)
    }

    // ---- samples -----------------------------------------------------------------------------------------

    /// lazer: LegacySkin.GetSample for a non-hit sample: each of `lookup_names`, then its last `/` piece,
    /// tried as the bare name and with `.wav`, `.mp3`, `.ogg`; the first existing file wins.
    pub fn sample(&self, lookup_names: &[&str]) -> Result<Option<Sample>, SkinError> {
        let names: Vec<String> = lookup_names.iter().map(|s| s.to_string()).collect();
        self.sample_candidates(&fallback_sample_names(&names))
    }

    /// lazer: LegacySkin.GetSample for a hit sample (`getLegacyLookupNames`). Does not apply the
    /// `LayeredHitSounds` rule, which lives in the transformer; see [`Skin::hit_sample_with_layering`].
    pub fn hit_sample(&self, hit: &HitSample) -> Result<Option<Sample>, SkinError> {
        self.sample_candidates(&hit.legacy_lookup_names(self.options.use_custom_sample_banks))
    }

    /// lazer: LegacySkinTransformer.GetSample + LegacySkin.GetSample. A layered hit sound in a skin that sets
    /// `LayeredHitSounds` to false is a silent sample with no file (it still ends the search).
    pub fn hit_sample_with_layering(&self, hit: &HitSample) -> Result<Option<Sample>, SkinError> {
        if hit.is_layered && self.config.layered_hit_sounds() == Some(false) {
            return Ok(Some(Sample { lookup: hit.name.clone(), file: None, bytes: Vec::new(), silent: true }));
        }
        self.hit_sample(hit)
    }

    fn sample_candidates(&self, names: &[String]) -> Result<Option<Sample>, SkinError> {
        for lookup in names {
            if lookup.is_empty() {
                continue;
            }
            let mut files = vec![lookup.clone()];
            files.extend(SAMPLE_EXTENSIONS.iter().map(|e| format!("{lookup}.{e}")));
            for f in files {
                if let Some((listed, bytes)) = self.files.read(&f)? {
                    let silent = is_silent(&bytes);
                    return Ok(Some(Sample { lookup: lookup.clone(), file: Some(listed.to_owned()), bytes: bytes.into_owned(), silent }));
                }
            }
        }
        Ok(None)
    }

    /// Colour helper used by the stack: this skin's own `[Colours]` entry.
    pub fn custom_colour(&self, key: &str) -> Option<Colour> {
        self.config.colour(key)
    }
}

/// lazer: DefaultLegacySkin.SetDefaultConfiguration.
fn apply_class_defaults(c: &mut SkinConfig, options: &SkinOptions) {
    if options.is_classic_default {
        c.custom_colours.insert("SliderBall".into(), Colour::new(2, 170, 255, 255));
        c.values.insert("AllowSliderBallTint".into(), "true".into());
        c.legacy_version = Some(crate::ini::LATEST_VERSION);
        c.is_latest_version = true;
    }
}
