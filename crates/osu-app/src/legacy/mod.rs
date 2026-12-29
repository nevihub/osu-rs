//! Drawing the game with a lazer legacy skin (the user's own skin from `reference/library/skins.json`), the way
//! lazer's `Legacy*` pieces and `OsuLegacySkinTransformer` draw it. Which image supplies which element comes from
//! `osu-skin`; this module uploads the images to the renderer and draws them with lazer's transforms.
//!
//! Labels: every drawing rule here is STRONG (read in lazer's source, the `// lazer:` comments name the piece)
//! unless it says otherwise; none is PROVEN by a lazer screenshot (there are none to compare with).
//!
//! The Argon look (`skin.rs`) stays the look when no skin index exists or with `--skin argon`.

pub mod beatmap;
mod draw;
pub mod hud;
mod load;
pub mod overlay;
#[cfg(test)]
mod skin_tests;

pub use draw::{follow_state, PieceArgs, SpinnerArgs};
pub use load::{builtin_hud, builtin_of_class, chosen_class, classic_dir, classic_skin, load, load_skins, load_skins_with_map, load_with_map, load_with_map_scope, pick, pick_classic_for_builtin, BuiltinHud, LoadScope, Picked, Selection};
pub(crate) use load::{load_opened, menu_background_texture, open_skin, release_other_skins, skin_key, skin_reusable, skin_sound, skin_texture, widen, LegacyLoad, OpenedSkin};

use osu_lazer::legacy::animation::FrameSchedule;
use osu_render::{Blend, Color, Scene, SpriteFont, SpriteId};

/// One picture: its renderer id and the size it is drawn at in playfield units (picture pixels divided by the
/// picture's `@2x` scale). `id` is `None` for a 1x1 image: a skin's way to hide an element.
#[derive(Clone, Copy, Debug)]
pub struct Img {
    pub id: Option<SpriteId>,
    pub size: [f32; 2],
    /// The size of the picture in pixels.
    pub px: [f32; 2],
}

impl Img {
    /// Draws the picture centred on `center`, `kx` and `ky` times its size, turned by `angle`, tinted by `color`.
    pub fn draw(&self, scene: &mut Scene, center: [f32; 2], k: [f32; 2], angle: f32, color: Color, blend: Blend) {
        if let Some(id) = self.id
            && color[3] > 0.0
        {
            if crate::drawlog::on() {
                crate::drawlog::image(center, [self.size[0] * k[0], self.size[1] * k[1]], angle, color, blend == Blend::Additive);
            }
            scene.image(id, center, [self.size[0] * k[0], self.size[1] * k[1]], angle, color, blend);
        }
    }

    /// `draw` with the same factor on both axes.
    pub fn draw_k(&self, scene: &mut Scene, center: [f32; 2], k: f32, angle: f32, color: Color, blend: Blend) {
        self.draw(scene, center, [k, k], angle, color, blend);
    }
}

/// Frames of an animated element.
#[derive(Clone, Debug)]
pub struct Anim {
    pub frames: Vec<Img>,
    /// Milliseconds per frame (ignored for one frame).
    pub frame_ms: f64,
    pub looping: bool,
    /// `Animation.AddFrame` display end times, built once when the animation is created.
    schedule: FrameSchedule,
}

impl Anim {
    pub fn new(frames: Vec<Img>, frame_ms: f64, looping: bool) -> Anim {
        let schedule = FrameSchedule::new(frame_ms.max(1e-3), frames.len());
        Anim { frames, frame_ms, looping, schedule }
    }

    /// The frame shown `e` ms after the animation started. lazer: `TextureAnimation` playback.
    pub fn at(&self, e: f64) -> &Img {
        if self.frames.len() == 1 {
            return &self.frames[0];
        }
        &self.frames[self.schedule.frame_at(e, self.looping)]
    }
}

/// One circle piece (`LegacyMainCirclePiece`): circle, overlay, whether the overlay is above the number.
#[derive(Clone, Copy, Debug)]
pub struct CircleSet {
    pub circle: Img,
    pub overlay: Option<Img>,
    pub overlay_above_number: bool,
}

/// The pieces of the slider ball (`LegacySliderBall`).
#[derive(Clone, Debug)]
pub struct BallSet {
    pub frames: Vec<Img>,
    pub nd: Option<Img>,
    pub spec: Option<Img>,
    pub colour: Color,
    pub allow_tint: bool,
}

/// `LegacyReverseArrow`.
#[derive(Clone, Copy, Debug)]
pub struct ArrowSet {
    pub img: Img,
    pub black_on_light: bool,
    pub rotates: bool,
}

/// One judgement picture set (`hit0`, `hit50`, ...): the frames, the particle image of the "new" piece
/// (`LegacyJudgementPieceNew`; without a particle image the set is the "old" piece).
#[derive(Clone, Debug)]
pub struct JudgeSet {
    pub frames: Anim,
    pub particle: Option<Img>,
}

/// Old-style spinner (`LegacyOldStyleSpinner`) and the `LegacySpinner` parts all styles share.
#[derive(Clone, Debug)]
pub struct SpinnerSet {
    pub background: Option<Img>,
    pub background_colour: Color,
    pub circle: Option<Img>,
    pub metre: Option<Img>,
    pub approach: Option<Img>,
    pub rpm: Option<Img>,
    pub spin: Option<Img>,
    pub clear: Option<Img>,
    pub blink: bool,
    /// New style (`LegacyNewStyleSpinner`): the pieces below replace `background`, `circle` and `metre`.
    /// `Some` with no picture id is a 1x1 picture (hidden but present: it still counts for `spinner-middle2`'s turn ratio).
    pub new_style: bool,
    pub glow: Option<Img>,
    pub bottom: Option<Img>,
    pub top: Option<Img>,
    pub middle2: Option<Img>,
    pub middle: Option<Img>,
}

/// `LegacyCursor` and `LegacyCursorTrail`.
#[derive(Clone, Copy, Debug)]
pub struct CursorSet {
    pub cursor: Img,
    pub middle: Option<Img>,
    pub centre: bool,
    pub rotate: bool,
    pub expand: bool,
    pub trail: Option<Img>,
    pub trail_disjoint: bool,
    pub trail_rotate: bool,
}

/// The loaded legacy skin.
pub struct Legacy {
    /// Per-object rotations from the shared replay effects clock, only in headless fixtures.
    pub(crate) miss_rolls: std::collections::HashMap<usize, f32>,
    pub name: String,
    /// Time taken to open the skin and upload its images, in ms.
    pub load_ms: f64,
    pub uploaded: usize,
    /// Which parts of the legacy skin were uploaded to the renderer's image pages.
    pub scope: LoadScope,
    /// Every picture this skin put on the renderer; free them with [`Legacy::free`] when the skin is dropped.
    pub images: Vec<SpriteId>,
    /// `LegacySetting.Version` of the skin.
    pub version: f64,
    pub hit_lighting: bool,
    /// `OsuSetting.ShowCursorTrail`, as read for this play (see `hit_lighting`).
    pub show_trail: bool,
    /// `GameplayCursorSize` (times the beatmap's circle scale when `AutoCursorSize`).
    pub cursor_size: f32,
    pub auto_cursor_size: bool,
    pub combo_normalisation: f32,
    /// Combo colours of the skin (user skin first), as 0..1 floats.
    pub palette: Vec<Color>,
    /// The map's own combo colours replace the skin's (`BeatmapSkins` and `BeatmapColours`).
    pub map_colours: bool,

    pub hit: CircleSet,
    pub head: CircleSet,
    pub tail: CircleSet,
    /// The hit circle number font, `LegacySpriteText(HitCircle)` at 0.8.
    pub number: Option<SpriteFont>,
    pub approach: Option<Img>,
    pub slider_border: Color,
    pub slider_track: Option<Color>,
    pub ball: Option<BallSet>,
    pub follow_circle: Option<Anim>,
    pub score_point: Option<Img>,
    pub arrow: Option<ArrowSet>,
    pub follow_point: Option<Anim>,
    pub miss: Option<JudgeSet>,
    pub meh: Option<JudgeSet>,
    pub ok: Option<JudgeSet>,
    pub great: Option<JudgeSet>,
    pub tick_miss: Option<JudgeSet>,
    pub end_miss: Option<JudgeSet>,
    pub lighting: Option<Img>,
    pub spinner: Option<SpinnerSet>,
    pub cursor: Option<CursorSet>,
    /// `star2`, the cursor particle (`LegacyCursorParticles`), at the cursor's 1.6 shrink, and its tint.
    pub star: Option<Img>,
    pub star_colour: Color,
    pub hud: hud::HudSet,
    /// The spinner whose `clear` picture is up and when it first showed: `(index, map time)`.
    pub(crate) spinner_clear: std::cell::Cell<(usize, f64)>,
}

impl Legacy {
    /// Frees the skin's pictures on the renderer (dropping a `Legacy` alone leaves them there).
    pub fn free(self, r: &mut osu_render::Renderer) {
        for id in self.images {
            r.remove_image(id);
        }
    }

    /// The combo colour of an object, normalised as `DrawableHitObject.UpdateComboColour` does.
    pub fn combo_colour(&self, index: i32, with_offsets: i32, map_colours: &[[u8; 3]]) -> Color {
        let c = if self.map_colours && crate::settings::beatmap_colours() && !map_colours.is_empty() {
            let c = map_colours[with_offsets.rem_euclid(map_colours.len() as i32) as usize];
            [f32::from(c[0]) / 255.0, f32::from(c[1]) / 255.0, f32::from(c[2]) / 255.0, 1.0]
        } else {
            self.palette[index.rem_euclid(self.palette.len() as i32) as usize]
        };
        normalise(c, self.combo_normalisation)
    }
}

/// lazer: DrawableHitObject.UpdateComboColour: lerps the colour towards the same hue and saturation at perceived
/// brightness 0.6 by `amount`. lazer: osu.Game/Graphics/HSPAColour.cs.
pub fn normalise(c: Color, amount: f32) -> Color {
    if amount == 0.0 {
        return c;
    }
    let n = hspa_with_p(c, 0.6);
    let k = amount.abs().clamp(0.0, 1.0);
    [c[0] + (n[0] - c[0]) * k, c[1] + (n[1] - c[1]) * k, c[2] + (n[2] - c[2]) * k, c[3]]
}

const P_R: f32 = 0.299;
const P_G: f32 = 0.587;
const P_B: f32 = 0.114;

/// lazer: HSPAColour(colour) with `P` replaced, converted back (`ToColor4`).
fn hspa_with_p(c: Color, p: f32) -> Color {
    let (r, g, b) = (c[0], c[1], c[2]);
    // lazer: HSPAColour(Color4)
    let (mut h, mut s) = (0.0f32, 0.0f32);
    if !(r == g && r == b) {
        if r >= g && r >= b {
            if b >= g {
                h = 1.0 - 1.0 / 6.0 * (b - g) / (r - g);
                s = 1.0 - g / r;
            } else {
                h = 0.0 / 6.0 + 1.0 / 6.0 * (g - b) / (r - b);
                s = 1.0 - b / r;
            }
        } else if g >= r && g >= b {
            if r >= b {
                h = 2.0 / 6.0 - 1.0 / 6.0 * (r - b) / (g - b);
                s = 1.0 - b / g;
            } else {
                h = 2.0 / 6.0 + 1.0 / 6.0 * (b - r) / (g - r);
                s = 1.0 - r / g;
            }
        } else if g >= r {
            h = 4.0 / 6.0 - 1.0 / 6.0 * (g - r) / (b - r);
            s = 1.0 - r / b;
        } else {
            h = 4.0 / 6.0 + 1.0 / 6.0 * (r - g) / (b - g);
            s = 1.0 - g / b;
        }
    }
    // lazer: HSPAColour.ToColor4
    let min_over_max = 1.0 - s;
    let (out_r, out_g, out_b);
    if min_over_max > 0.0 {
        let m = min_over_max;
        if h < 1.0 / 6.0 {
            let h = 6.0 * h;
            let part = 1.0 + h * (1.0 / m - 1.0);
            out_b = p / (P_R / m / m + P_G * part * part + P_B).sqrt();
            out_r = out_b / m;
            out_g = out_b + h * (out_r - out_b);
        } else if h < 2.0 / 6.0 {
            let h = 6.0 * (-h + 2.0 / 6.0);
            let part = 1.0 + h * (1.0 / m - 1.0);
            out_b = p / (P_G / m / m + P_R * part * part + P_B).sqrt();
            out_g = out_b / m;
            out_r = out_b + h * (out_g - out_b);
        } else if h < 3.0 / 6.0 {
            let h = 6.0 * (h - 2.0 / 6.0);
            let part = 1.0 + h * (1.0 / m - 1.0);
            out_r = p / (P_G / m / m + P_B * part * part + P_R).sqrt();
            out_g = out_r / m;
            out_b = out_r + h * (out_g - out_r);
        } else if h < 4.0 / 6.0 {
            let h = 6.0 * (-h + 4.0 / 6.0);
            let part = 1.0 + h * (1.0 / m - 1.0);
            out_r = p / (P_B / m / m + P_G * part * part + P_R).sqrt();
            out_b = out_r / m;
            out_g = out_r + h * (out_b - out_r);
        } else if h < 5.0 / 6.0 {
            let h = 6.0 * (h - 4.0 / 6.0);
            let part = 1.0 + h * (1.0 / m - 1.0);
            out_g = p / (P_B / m / m + P_R * part * part + P_G).sqrt();
            out_b = out_g / m;
            out_r = out_g + h * (out_b - out_g);
        } else {
            let h = 6.0 * (-h + 1.0);
            let part = 1.0 + h * (1.0 / m - 1.0);
            out_g = p / (P_R / m / m + P_B * part * part + P_G).sqrt();
            out_r = out_g / m;
            out_b = out_g + h * (out_r - out_g);
        }
    } else if h < 1.0 / 6.0 {
        let h = 6.0 * h;
        out_r = (p * p / (P_R + P_G * h * h)).sqrt();
        out_g = out_r * h;
        out_b = 0.0;
    } else if h < 2.0 / 6.0 {
        let h = 6.0 * (-h + 2.0 / 6.0);
        out_g = (p * p / (P_G + P_R * h * h)).sqrt();
        out_r = out_g * h;
        out_b = 0.0;
    } else if h < 3.0 / 6.0 {
        let h = 6.0 * (h - 2.0 / 6.0);
        out_g = (p * p / (P_G + P_B * h * h)).sqrt();
        out_b = out_g * h;
        out_r = 0.0;
    } else if h < 4.0 / 6.0 {
        let h = 6.0 * (-h + 4.0 / 6.0);
        out_b = (p * p / (P_B + P_G * h * h)).sqrt();
        out_g = out_b * h;
        out_r = 0.0;
    } else if h < 5.0 / 6.0 {
        let h = 6.0 * (h - 4.0 / 6.0);
        out_b = (p * p / (P_B + P_R * h * h)).sqrt();
        out_r = out_b * h;
        out_g = 0.0;
    } else {
        let h = 6.0 * (-h + 1.0);
        out_r = (p * p / (P_R + P_B * h * h)).sqrt();
        out_b = out_r * h;
        out_g = 0.0;
    }
    [out_r, out_g, out_b, c[3]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalise_moves_brightness_towards_point_six() {
        let c = [1.0, 0.0, 0.0, 1.0];
        let p = |c: Color| (c[0] * c[0] * P_R + c[1] * c[1] * P_G + c[2] * c[2] * P_B).sqrt();
        let n = hspa_with_p(c, 0.6);
        assert!((p(n) - 0.6).abs() < 1e-4, "brightness {}", p(n));
        let half = normalise(c, 0.5);
        assert!((half[0] - (1.0 + (n[0] - 1.0) * 0.5)).abs() < 1e-6);
        assert_eq!(normalise(c, 0.0), c);
    }

    #[test]
    fn anim_frames_loop_or_stop() {
        let img = |w: f32| Img { id: None, size: [w, w], px: [w, w] };
        let a = Anim::new(vec![img(1.0), img(2.0), img(3.0)], 10.0, true);
        assert_eq!(a.at(0.0).size[0], 1.0);
        assert_eq!(a.at(15.0).size[0], 2.0);
        assert_eq!(a.at(35.0).size[0], 1.0);
        let fast = Anim::new((0..16).map(|i| img(i as f32)).collect(), 1000.0 / 60.0, true);
        assert_eq!((fast.at(249.0).size[0], fast.at(250.0).size[0]), (14.0, 15.0));
        let b = Anim::new(a.frames.clone(), a.frame_ms, false);
        assert_eq!(b.at(1000.0).size[0], 3.0);
    }

    #[test]
    fn anim_at_uses_the_accumulated_frame_schedule() {
        let img = |w: f32| Img { id: None, size: [w, w], px: [w, w] };
        let frames = |n: usize| (0..n).map(|i| img(i as f32)).collect::<Vec<_>>();
        let length = 1000.0 / 60.0;
        // Six 60 fps frames accumulate to 100.00000000000001 ms, so 100 ms is still frame 5: not
        // frame 6 (seven frames) and not wrapped to frame 0 (six looping frames).
        for looping in [true, false] {
            let six = Anim::new(frames(6), length, looping);
            let seven = Anim::new(frames(7), length, looping);
            assert_eq!(six.at(100.0).size[0], 5.0, "6 frames, looping {looping}");
            assert_eq!(seven.at(100.0).size[0], 5.0, "7 frames, looping {looping}");
        }
        // lazer: Animation.updateFrameIndex advances at PlaybackPosition >= DisplayEndTime.
        // At the sixth end, a loop wraps, a finished animation holds, and a longer one advances.
        let end = 100.00000000000001;
        assert_eq!(Anim::new(frames(6), length, true).at(end).size[0], 0.0);
        assert_eq!(Anim::new(frames(6), length, false).at(end).size[0], 5.0);
        let seven = Anim::new(frames(7), length, false);
        assert_eq!(seven.at(end).size[0], 6.0);
        assert_eq!(seven.at(1000.0).size[0], 6.0);
    }
}
