//! Playfield to window mapping.

/// Playfield size in osu! pixels.
pub const PLAYFIELD_SIZE: [f32; 2] = [512.0, 384.0];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub scale: f32,
    pub offset: [f32; 2],
}

impl Layout {
    /// lazer: osu.Game.Rulesets.Osu/UI/OsuPlayfieldAdjustmentContainer.cs OsuPlayfieldAdjustmentContainer
    /// (ctor and ScalingContainer.Update). The container takes 0.8 of the window in both axes, fits a 4:3
    /// area inside it, centres it, and scales 512 playfield pixels to the width of that area.
    pub fn for_window(width: f32, height: f32) -> Self {
        const PLAYFIELD_SIZE_ADJUST: f32 = 0.8;
        let area_w = (width * PLAYFIELD_SIZE_ADJUST).min(height * PLAYFIELD_SIZE_ADJUST * (4.0 / 3.0));
        let scale = area_w / PLAYFIELD_SIZE[0];
        // lazer: OsuPlayfieldAdjustmentContainer ScalingContainer.Update: gameplay always sets AlignWithStoryboard
        // (DrawableOsuRuleset.CreatePlayfieldAdjustmentContainer), which moves the playfield down 8 osu! px.
        let offset = [
            width / 2.0 - PLAYFIELD_SIZE[0] * scale / 2.0,
            height / 2.0 - PLAYFIELD_SIZE[1] * scale / 2.0 + 8.0 * scale,
        ];
        Self { scale, offset }
    }

    /// The same mapping inside a rectangle of the window (`ScalingContainer` in `Gameplay` mode: the ruleset's content fills the scaled
    /// rectangle, so the playfield is placed as in a window of that size, shifted to the rectangle's corner).
    // lazer: osu.Game/Graphics/Containers/ScalingContainer.cs ScalingContainer.updateSize (sizableContainer MoveTo/ResizeTo)
    pub fn for_rect(rect: [f32; 4]) -> Self {
        let l = Self::for_window(rect[2], rect[3]);
        Self { scale: l.scale, offset: [l.offset[0] + rect[0], l.offset[1] + rect[1]] }
    }

    pub fn to_screen(&self, p: [f32; 2]) -> [f32; 2] {
        [self.offset[0] + p[0] * self.scale, self.offset[1] + p[1] * self.scale]
    }

    pub fn to_playfield(&self, p: [f32; 2]) -> [f32; 2] {
        [(p[0] - self.offset[0]) / self.scale, (p[1] - self.offset[1]) / self.scale]
    }
}

/// Where the frame goes on the surface, set by the host from lazer's screen scaling (`ScalingContainer`). Process-wide so that the
/// renderer (maybe on its own thread), the size the screens lay out for and the pointer mapping all read the same rectangles.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ViewState {
    /// The frame's rectangle (x, y, width, height in surface pixels): the screens are laid out as a window of that size. `None`: the surface.
    pub view: Option<[f32; 4]>,
    /// The playfield's rectangle: the playfield and the cursor are placed as in a window of that size.
    pub play: Option<[f32; 4]>,
    /// The colour outside `view` (premultiplied rgba); `None`: the renderer's background.
    pub backdrop: Option<[f32; 4]>,
    /// The corner radius of `view` (lazer's `ScalingContainer.corner_radius` while it masks); 0: square corners. The frame is then drawn
    /// into a texture and put on the surface under the framework's masking.
    pub corner_radius: f32,
}

/// The process-wide state as a seqlock of plain words: the host writes it once a frame, the main thread and the render thread read it
/// many times a frame (every pointer event too) and never wait for each other or take a lock.
mod shared {
    use super::ViewState;
    use std::sync::atomic::{fence, AtomicU32, Ordering};

    /// flags, view (4), play (4), backdrop (4), corner radius
    const WORDS: usize = 14;
    static SEQ: AtomicU32 = AtomicU32::new(0);
    static DATA: [AtomicU32; WORDS] = [const { AtomicU32::new(0) }; WORDS];

    fn pack(s: &ViewState) -> [u32; WORDS] {
        let mut w = [0u32; WORDS];
        w[0] = s.view.is_some() as u32 | (s.play.is_some() as u32) << 1 | (s.backdrop.is_some() as u32) << 2;
        for (k, r) in [s.view, s.play, s.backdrop].into_iter().enumerate() {
            for (i, v) in r.unwrap_or([0.0; 4]).into_iter().enumerate() {
                w[1 + k * 4 + i] = v.to_bits();
            }
        }
        w[13] = s.corner_radius.to_bits();
        w
    }

    fn unpack(w: &[u32; WORDS]) -> ViewState {
        let rect = |k: usize| [0, 1, 2, 3].map(|i| f32::from_bits(w[1 + k * 4 + i]));
        ViewState {
            view: (w[0] & 1 != 0).then(|| rect(0)),
            play: (w[0] & 2 != 0).then(|| rect(1)),
            backdrop: (w[0] & 4 != 0).then(|| rect(2)),
            corner_radius: f32::from_bits(w[13]),
        }
    }

    pub fn store(s: &ViewState) {
        let w = pack(s);
        // take the writer's turn (odd sequence), write, release (even again)
        let mut seq = SEQ.load(Ordering::Relaxed);
        loop {
            if seq & 1 == 0 {
                match SEQ.compare_exchange_weak(seq, seq.wrapping_add(1), Ordering::Acquire, Ordering::Relaxed) {
                    Ok(_) => break,
                    Err(now) => seq = now,
                }
            } else {
                std::hint::spin_loop();
                seq = SEQ.load(Ordering::Relaxed);
            }
        }
        for (d, v) in DATA.iter().zip(w) {
            d.store(v, Ordering::Relaxed);
        }
        SEQ.store(seq.wrapping_add(2), Ordering::Release);
    }

    pub fn load() -> ViewState {
        loop {
            let before = SEQ.load(Ordering::Acquire);
            if before & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            let mut w = [0u32; WORDS];
            for (v, d) in w.iter_mut().zip(DATA.iter()) {
                *v = d.load(Ordering::Relaxed);
            }
            fence(Ordering::Acquire);
            if SEQ.load(Ordering::Relaxed) == before {
                return unpack(&w);
            }
        }
    }
}

pub fn set_view_state(s: ViewState) {
    shared::store(&s);
}

pub fn view_state() -> ViewState {
    shared::load()
}

/// The size the screens lay out for: the view's, or the surface's `(width, height)`.
pub fn view_size(surface: (u32, u32)) -> (u32, u32) {
    match view_state().view {
        Some(v) => (v[2].round().max(1.0) as u32, v[3].round().max(1.0) as u32),
        None => surface,
    }
}

/// A surface position (pointer) as the screens see it: relative to the view's corner.
pub fn window_to_view(p: [f32; 2]) -> [f32; 2] {
    match view_state().view {
        Some(v) => [p[0] - v[0], p[1] - v[1]],
        None => p,
    }
}

/// The playfield mapping now, for a surface of `surface` pixels, as the next frame draws it. Takes positions of the view
/// (`window_to_view` first), or of the surface when only the playfield's rectangle is set.
pub fn current_layout(surface: (u32, u32)) -> Layout {
    let s = view_state();
    match (s.play, s.view) {
        (Some(r), _) => Layout::for_rect(r),
        (None, Some(v)) => Layout::for_window(v[2], v[3]),
        _ => Layout::for_window(surface.0 as f32, surface.1 as f32),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn the_view_state_round_trips_and_readers_never_see_a_torn_one() {
        let a = ViewState { view: Some([1.0, 2.0, 3.0, 4.0]), play: None, backdrop: Some([0.1, 0.2, 0.3, 0.4]), corner_radius: 7.5 };
        let b = ViewState { view: None, play: Some([5.0, 6.0, 7.0, 8.0]), backdrop: None, corner_radius: 9.5 };
        set_view_state(a);
        assert_eq!(view_state(), a);
        let stop = AtomicBool::new(false);
        std::thread::scope(|s| {
            let reader = s.spawn(|| {
                let mut seen = 0u32;
                loop {
                    let v = view_state();
                    assert!(v == a || v == b, "torn read {v:?}");
                    seen += 1;
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                }
                seen
            });
            for i in 0..20_000 {
                set_view_state(if i % 2 == 0 { b } else { a });
            }
            stop.store(true, Ordering::Relaxed);
            assert!(reader.join().expect("reader") > 0);
        });
        set_view_state(ViewState::default());
    }
}
