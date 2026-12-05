//! Which map pictures the menu shows, and where they live. The menu owns the slots (fixed places in the renderer's
//! image pages that the app reserved) and decides which map goes in which; the app reads and decodes the files off the
//! frame path and uploads them. See [`Want`].

use crate::ui::Img;
use osu_library::SetId;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ImageKind {
    /// The small picture on a panel.
    Thumb,
    /// The picture behind the whole menu.
    Background,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ImageKey {
    pub kind: ImageKind,
    pub set: usize,
}

/// A picture the menu asks the app to load: read `file` of set `set`, scale it to cover `slot.size` (cut to the slot's
/// shape from the middle) and upload it into `slot` with `Renderer::update_image`, but only when
/// [`crate::Menu::accept_image`] says the request is still wanted. Answer failures with
/// [`crate::Menu::image_failed`].
#[derive(Clone, Debug)]
pub struct Want {
    pub key: ImageKey,
    pub set: SetId,
    pub file: String,
    pub slot: Img,
    /// Tells a request from a later one for the same slot.
    pub ticket: u64,
}

struct Slot {
    img: Img,
    key: Option<ImageKey>,
    ready: bool,
    ticket: u64,
    last_used: u64,
}

#[derive(Default)]
pub(crate) struct Images {
    thumbs: Vec<Slot>,
    bg: Vec<Slot>,
    wants: Vec<Want>,
    frame: u64,
    ticket: u64,
    /// Sets whose file is missing or unreadable: not asked for again.
    none: HashSet<usize>,
    bg_none: HashSet<usize>,
    /// Slot index and set of the background on show and of the one fading out.
    bg_cur: Option<(usize, usize)>,
    bg_prev: Option<usize>,
    pub bg_fade: f32,
    /// The background slot a request is filling, and for which set.
    bg_pending: Option<(usize, usize)>,
}

const FADE_S: f32 = 0.4;

impl Images {
    pub fn set_thumb_slots(&mut self, slots: Vec<Img>) {
        self.thumbs = slots.into_iter().map(|img| Slot { img, key: None, ready: false, ticket: 0, last_used: 0 }).collect();
        self.reset_state();
    }

    pub fn set_bg_slots(&mut self, slots: Vec<Img>) {
        self.bg = slots.into_iter().map(|img| Slot { img, key: None, ready: false, ticket: 0, last_used: 0 }).collect();
        self.reset_state();
    }

    /// Forgets which picture is where (the renderer changed).
    pub fn clear(&mut self) {
        self.thumbs.clear();
        self.bg.clear();
        self.reset_state();
    }

    /// Forgets which set each picture belongs to but keeps the slots (the library under the menu was replaced, so
    /// set numbers mean other sets now).
    pub fn forget_pictures(&mut self) {
        self.none.clear();
        self.bg_none.clear();
        self.reset_state();
    }

    fn reset_state(&mut self) {
        self.wants.clear();
        self.bg_cur = None;
        self.bg_prev = None;
        self.bg_pending = None;
        self.bg_fade = 1.0;
        for s in self.thumbs.iter_mut().chain(self.bg.iter_mut()) {
            s.key = None;
            s.ready = false;
        }
    }

    pub fn begin_frame(&mut self, dt: f32) {
        self.frame += 1;
        if self.bg_prev.is_some() {
            self.bg_fade += dt / FADE_S;
            if self.bg_fade >= 1.0 {
                self.bg_fade = 1.0;
                self.bg_prev = None;
            }
        }
    }

    /// The thumbnail of `set`, when it is loaded. Asks for it when it is not and a slot can be had. `file` is the
    /// background file name of the set's difficulty ("" for none).
    pub fn thumb(&mut self, set: usize, id: SetId, file: &str) -> Option<Img> {
        if self.thumbs.is_empty() || file.is_empty() || self.none.contains(&set) {
            return None;
        }
        let key = ImageKey { kind: ImageKind::Thumb, set };
        if let Some(s) = self.thumbs.iter_mut().find(|s| s.key == Some(key)) {
            s.last_used = self.frame;
            return s.ready.then_some(s.img);
        }
        // The slot not used for the longest time and not on screen in this frame.
        let frame = self.frame;
        let victim = self.thumbs.iter_mut().filter(|s| s.last_used < frame).min_by_key(|s| s.last_used)?;
        self.ticket += 1;
        victim.key = Some(key);
        victim.ready = false;
        victim.ticket = self.ticket;
        victim.last_used = frame;
        self.wants.push(Want { key, set: id, file: file.to_string(), slot: victim.img, ticket: self.ticket });
        None
    }

    /// Tells the picture the selected set should have behind the menu.
    pub fn want_background(&mut self, set: usize, id: SetId, file: &str) {
        if self.bg.is_empty() || file.is_empty() || self.bg_none.contains(&set) {
            return;
        }
        if self.bg_cur.is_some_and(|(_, s)| s == set) || self.bg_pending.is_some_and(|(_, s)| s == set) {
            return;
        }
        // Fill the slot that is not on show.
        let shown = self.bg_cur.map(|(i, _)| i);
        let Some(idx) = (0..self.bg.len()).find(|i| Some(*i) != shown) else { return };
        if self.bg_prev == Some(idx) {
            self.bg_prev = None;
            self.bg_fade = 1.0;
        }
        self.ticket += 1;
        let key = ImageKey { kind: ImageKind::Background, set };
        let s = &mut self.bg[idx];
        s.key = Some(key);
        s.ready = false;
        s.ticket = self.ticket;
        self.bg_pending = Some((idx, set));
        self.wants.retain(|w| w.key.kind != ImageKind::Background);
        self.wants.push(Want { key, set: id, file: file.to_string(), slot: s.img, ticket: self.ticket });
    }

    /// The picture behind the menu: (current, fading-out one, fade 0..1 of the current).
    pub fn background(&self) -> Option<(Img, Option<Img>, f32)> {
        let (i, _) = self.bg_cur?;
        Some((self.bg[i].img, self.bg_prev.map(|p| self.bg[p].img), self.bg_fade))
    }

    pub fn take_wants(&mut self) -> Vec<Want> {
        std::mem::take(&mut self.wants)
    }

    /// True when the request is still wanted (its slot was not given to something else); the picture then counts as
    /// loaded from now on.
    pub fn accept(&mut self, key: ImageKey, ticket: u64) -> bool {
        match key.kind {
            ImageKind::Thumb => match self.thumbs.iter_mut().find(|s| s.key == Some(key) && s.ticket == ticket) {
                Some(s) => {
                    s.ready = true;
                    true
                }
                None => false,
            },
            ImageKind::Background => {
                let Some((idx, set)) = self.bg_pending else { return false };
                if set != key.set || self.bg[idx].ticket != ticket {
                    return false;
                }
                self.bg[idx].ready = true;
                self.bg_prev = self.bg_cur.map(|(i, _)| i);
                self.bg_cur = Some((idx, set));
                self.bg_pending = None;
                self.bg_fade = if self.bg_prev.is_some() { 0.0 } else { 1.0 };
                true
            }
        }
    }

    pub fn failed(&mut self, key: ImageKey, ticket: u64) {
        match key.kind {
            ImageKind::Thumb => {
                if let Some(s) = self.thumbs.iter_mut().find(|s| s.key == Some(key) && s.ticket == ticket) {
                    s.key = None;
                    s.last_used = 0;
                    self.none.insert(key.set);
                }
            }
            ImageKind::Background => {
                if self.bg_pending.is_some_and(|(i, set)| set == key.set && self.bg[i].ticket == ticket) {
                    self.bg_pending = None;
                    self.bg_none.insert(key.set);
                }
            }
        }
    }
}
