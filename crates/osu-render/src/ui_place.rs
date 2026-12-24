//! Where a UI picture sits in a texture atlas: a port of osu-framework's `TextureAtlas` placement, kept for the whole
//! process (not per renderer), because the framework fixes a texture's place when the texture is made, in the order the
//! game asked for textures.
//!
//! framework: osu.Framework/Graphics/Textures/TextureAtlas.cs TextureAtlas (PADDING, Reset, Add, canFitEmptyTextureAtlas,
//! findPosition), TextureStore.cs (max_atlas_size = 1024, one atlas per store; the `FontStore` of lazer owns the glyph
//! atlas, the game's `TextureStore` the other).
//!
//! A page is 1024 x 1024. Each picture has `PAD` (12) pixels of padding on every side, so two neighbours are `PADDING` (24)
//! apart. The white pixel the framework puts at (0, 0) of every page shifts the first picture to x = 25, which is why the
//! x of pictures in a row is not a multiple of anything. The position decides how the mipmap levels cut the picture (levels
//! are made over the whole page), so it is part of what a pixel check sees.
//!
//! lazer's atlas order is the order its game asked for textures, which this crate cannot know: [`set_script`] gives the
//! order a recorded lazer run produced (`ORACLE_ATLAS_LOG` of `tools/lazer-oracle`): every named picture asked for later
//! takes the place the script gave that name, and pictures the script does not know are placed after its last entry.

use crate::ui::Wrap;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

pub(crate) const UI_PAGE: u32 = 1024;
/// lazer: osu.Framework/Graphics/Textures/TextureAtlas.cs TextureAtlas.PADDING = (1 << MAX_MIPMAP_LEVELS) * Sprite.MAX_EDGE_SMOOTHNESS = 8 * 3.
pub(crate) const PADDING: u32 = 24;
/// framework: `BackingAtlasTexture` is made with PADDING / 2: the padding of one picture on each side.
pub(crate) const PAD: u32 = PADDING / 2;
/// lazer: osu.Framework/Graphics/Textures/TextureAtlas.cs TextureAtlas.WHITE_PIXEL_SIZE.
pub(crate) const WHITE_PIXEL_SIZE: u32 = 1;
/// lazer: osu.Framework/Graphics/Textures/TextureAtlas.cs TextureAtlas.maxFittableWidth: the biggest picture a page holds.
pub(crate) const MAX_IMAGE: u32 = UI_PAGE - 2 * PADDING;

/// `Placement::page` of a picture no atlas page holds: it has a texture of its own (framework: `TextureStore.Get` falls back to
/// `renderer.CreateTexture` when `Atlas.Add` returns null). It takes no atlas place, so the order of the atlas is the same with or
/// without such pictures.
pub(crate) const STANDALONE: u32 = u32::MAX;

/// The atlases of the UI: one per framework texture store that atlases.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum UiStore {
    /// lazer's `TextureStore` of the game and of skins (`Textures`): sprites, icons, the argon counter digits.
    Textures = 0,
    /// The `FontStore`'s atlas: one picture per glyph.
    Fonts = 1,
}

const STORES: usize = 2;

/// Where a picture sits: the process-wide page number and the top-left pixel of the picture (without its padding).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Placement {
    pub page: u32,
    pub x: u32,
    pub y: u32,
}

/// lazer: osu.Framework/Graphics/Textures/TextureAtlas.cs TextureAtlas (its placement state)
struct Atlas {
    /// The page being filled; `None` until the first picture (framework: `atlasTexture == null`).
    page: Option<u32>,
    /// framework: `currentPosition`.
    x: u32,
    y: u32,
    /// framework: the largest `Bounds.Bottom` of `subTextureBounds` (the list is cleared on a new row).
    max_bottom: u32,
}

impl Atlas {
    const fn new() -> Self {
        Atlas { page: None, x: 0, y: 0, max_bottom: 0 }
    }

    /// lazer: osu.Framework/Graphics/Textures/TextureAtlas.cs TextureAtlas.Reset
    fn reset(&mut self, next_page: &mut u32) {
        self.page = Some(*next_page);
        *next_page += 1;
        // the white pixel's bounds are the first entry of subTextureBounds
        self.max_bottom = WHITE_PIXEL_SIZE;
        self.x = PADDING + WHITE_PIXEL_SIZE;
        self.y = PADDING;
    }

    /// lazer: osu.Framework/Graphics/Textures/TextureAtlas.cs TextureAtlas.canFitEmptyTextureAtlas
    fn can_fit(w: u32, h: u32) -> bool {
        let max = MAX_IMAGE;
        if w > max || h > max {
            return false;
        }
        !(w + WHITE_PIXEL_SIZE > max && h + WHITE_PIXEL_SIZE > max)
    }

    /// lazer: osu.Framework/Graphics/Textures/TextureAtlas.cs TextureAtlas.Add (without the texture object): `None` when the picture cannot fit an empty page.
    fn add(&mut self, next_page: &mut u32, w: u32, h: u32) -> Option<Placement> {
        if !Self::can_fit(w, h) {
            return None;
        }
        let (x, y) = self.find_position(next_page, w, h);
        self.max_bottom = self.max_bottom.max(y + h);
        Some(Placement { page: self.page.expect("a page after find_position"), x, y })
    }

    /// lazer: osu.Framework/Graphics/Textures/TextureAtlas.cs TextureAtlas.findPosition (its recursion is a loop).
    fn find_position(&mut self, next_page: &mut u32, w: u32, h: u32) -> (u32, u32) {
        if self.page.is_none() {
            self.reset(next_page);
        }
        loop {
            if self.y + h + PADDING > UI_PAGE {
                self.reset(next_page);
            }
            if self.x + w + PADDING > UI_PAGE {
                let max_y = self.max_bottom + PADDING;
                self.max_bottom = 0;
                self.x = PADDING;
                self.y = max_y;
                continue;
            }
            let at = (self.x, self.y);
            self.x += w + PADDING;
            return at;
        }
    }
}

struct Store {
    atlas: Atlas,
    /// The entries of the current script, in order (to see that the same script is set again).
    script_entries: Vec<UiScriptEntry>,
    /// Where the script put each name: name -> (place, width, height).
    script: HashMap<String, (Placement, u32, u32)>,
    /// What `set_ui_atlas_script` answered for `script_entries`.
    script_answer: Vec<Option<(u32, u32, u32)>>,
}

impl Store {
    fn new() -> Self {
        Store { atlas: Atlas::new(), script_entries: Vec::new(), script: HashMap::new(), script_answer: Vec::new() }
    }
}

struct Places {
    stores: [Store; STORES],
    next_page: u32,
    taken: usize,
}

fn places() -> &'static Mutex<Places> {
    static P: OnceLock<Mutex<Places>> = OnceLock::new();
    P.get_or_init(|| {
        Mutex::new(Places { stores: [Store::new(), Store::new()], next_page: 0, taken: 0 })
    })
}

/// The place of a new `w` x `h` picture of `store`, called `name` when it has a name. A name the script knows takes the
/// script's place, every time it is asked for (and panics when the size differs: that would be a different picture than
/// lazer's). A picture no page holds is [`STANDALONE`].
pub(crate) fn place(store: UiStore, name: Option<&str>, w: u32, h: u32) -> Option<Placement> {
    let mut g = places().lock().ok()?;
    let g = &mut *g;
    let st = &mut g.stores[store as usize];
    if let Some(name) = name
        && let Some(&(p, sw, sh)) = st.script.get(name)
    {
        assert!(
            (sw, sh) == (w, h),
            "atlas script: {name} is {sw}x{sh} in the recorded lazer run, {w}x{h} here"
        );
        return Some(p);
    }
    g.taken += 1;
    Some(st.atlas.add(&mut g.next_page, w, h).unwrap_or(Placement { page: STANDALONE, x: 0, y: 0 }))
}

/// How many atlas places have been given out in this process (the framework's atlas never gives one back): a number that keeps
/// growing during play is a picture registered again and again.
pub fn ui_places_taken() -> usize {
    places().lock().map_or(0, |g| g.taken)
}

/// One entry of a recorded atlas order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiScriptEntry {
    pub name: String,
    pub width: u32,
    pub height: u32,
}

/// Starts the atlas of `store` afresh (a new page, as after `TextureAtlas.Reset`) and places `entries` in order, as lazer's
/// game asked for them. Pictures registered later with one of these names (see
/// [`register_ui_image_in`](crate::register_ui_image_in)) take the recorded place, whenever they are registered; any other
/// picture goes after the last entry. Returns where each entry went: (page number as the process counts them, x, y), `None`
/// for an entry no page holds. Setting the very same entries again changes nothing, so tests that run side by side in one
/// process may each set the script. Call it before the pictures of the store are registered.
pub fn set_ui_atlas_script(store: UiStore, entries: &[UiScriptEntry]) -> Vec<Option<(u32, u32, u32)>> {
    let mut g = places().lock().expect("atlas places");
    let g = &mut *g;
    let st = &mut g.stores[store as usize];
    if st.script_entries == entries {
        return st.script_answer.clone();
    }
    st.atlas = Atlas::new();
    st.script.clear();
    let answer: Vec<Option<(u32, u32, u32)>> = entries
        .iter()
        .map(|e| {
            let p = st.atlas.add(&mut g.next_page, e.width, e.height)?;
            st.script.insert(e.name.clone(), (p, e.width, e.height));
            Some((p.page, p.x, p.y))
        })
        .collect();
    st.script_entries = entries.to_vec();
    st.script_answer = answer.clone();
    answer
}

/// framework: BackingAtlasTexture.SetData applies the padding by the wrap modes: a picture whose wrap is not `None` keeps its
/// alpha in the padding.
pub(crate) fn keeps_alpha(w: Wrap) -> bool {
    w != Wrap::None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(sizes: &[(u32, u32)]) -> Vec<Placement> {
        let mut a = Atlas::new();
        let mut next = 0;
        sizes.iter().map(|&(w, h)| a.add(&mut next, w, h).unwrap()).collect()
    }

    #[test]
    fn first_pictures_follow_the_row() {
        let p = run(&[(312, 442), (312, 442), (66, 68)]);
        assert_eq!((p[0].x, p[0].y), (25, 24));
        assert_eq!((p[1].x, p[1].y), (25 + 312 + 24, 24));
        assert_eq!((p[2].x, p[2].y), (25 + 2 * (312 + 24), 24));
    }

    #[test]
    fn a_full_row_starts_the_next_below_its_bottom() {
        // 25 + 500 + 24 = 549; a second 500 wide needs 549 + 500 + 24 > 1024: new row at x = 24, y = bottom of the row + 24
        let p = run(&[(500, 100), (500, 130), (10, 10)]);
        assert_eq!((p[0].x, p[0].y), (25, 24));
        assert_eq!((p[1].x, p[1].y), (24, 24 + 100 + 24));
        assert_eq!((p[2].x, p[2].y), (24 + 500 + 24, 24 + 100 + 24));
    }

    #[test]
    fn a_full_page_starts_a_new_one() {
        let p = run(&[(900, 900), (900, 900)]);
        assert_ne!(p[0].page, p[1].page);
        assert_eq!((p[1].x, p[1].y), (25, 24));
    }

    #[test]
    fn too_big_pictures_have_no_place() {
        let mut a = Atlas::new();
        let mut next = 0;
        assert!(a.add(&mut next, 977, 10).is_none());
        assert!(a.add(&mut next, 976, 976).is_none());
        assert!(a.add(&mut next, 976, 10).is_some());
    }
}
