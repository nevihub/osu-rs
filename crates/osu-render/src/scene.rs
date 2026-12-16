//! The `Scene`: a plain, ordered list of shapes for one frame. No game rules live here.
//!
//! Shapes are drawn in the order they were pushed. Every shape method works in the scene's current
//! *space*: osu! playfield pixels (512 x 384, origin top-left; the renderer scales them to the window) by
//! default, or window pixels after `set_window_space(true)`. All lengths of a shape (radius, thickness,
//! glow reach) are in that space, so a shape keeps its look at any window size.
//!
//! Colours are straight RGBA, 0..1 per channel. Every shape takes a [`Blend`]: `Alpha` is normal
//! blending, `Additive` adds colour times alpha to what is behind it (osu-framework's
//! `BlendingParameters.Additive`).

/// Straight (non-premultiplied) RGBA, each channel 0..1.
pub type Color = [f32; 4];

/// Build a colour from 0..255 channels.
pub const fn rgb8(r: u8, g: u8, b: u8) -> Color {
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
}

/// Stable identity of a slider path. Its mesh is built the first time the id is drawn and reused after.
/// The id must change if the path points change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SliderId(pub u64);

/// Radial colour ramp of a legacy slider body (lazer: LegacySliderBody.LegacyDrawableSliderPath.ColourAt). Position
/// 0 is the outer edge of the path, 1 the centre line: a shadow ramp up to `shadow`, the border colour up to
/// `border`, then a straight ramp from the body colour to `inner`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Gradient {
    pub inner: Color,
    pub shadow: f32,
    pub border: f32,
    pub shadow_alpha: f32,
    /// the radial ramp is used (else the flat border and body colours)
    pub legacy: bool,
    /// lazer's 1D path texture edge: coverage grows from 0 at the path's edge to 1 over `aa_portion` (0.02) of the radius
    pub lazer_edge: bool,
}

/// A picture uploaded with `Renderer::add_sprite`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpriteId {
    pub(crate) index: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Blend {
    #[default]
    Alpha,
    Additive,
    /// framework: `BlendingParameters.None` (source One, destination Zero: the quad replaces what is under it). Drawn by UI quads only.
    None,
}

/// Which shader branch draws a shape. Kept in step with `shapes.wgsl`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Disc = 0,
    Ring = 1,
    Chevron = 2,
    Rect = 4,
    Textured = 5,
    Glow = 6,
    Arc = 7,
    Box = 8,
    Pie = 9,
}

/// One instanced shape in space units. See `shapes.wgsl` for what each field means per kind.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ShapeCmd {
    pub kind: Kind,
    pub window: bool,
    pub additive: bool,
    pub pos: [f32; 2],
    /// Half size of the drawn quad in space units, before the anti-aliasing margin.
    pub half: [f32; 2],
    pub color: Color,
    pub color2: Color,
    pub params: [f32; 3],
    pub aux: [f32; 3],
    /// Unit vector the shape is rotated by.
    pub rot: [f32; 2],
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Cmd {
    Shape(ShapeCmd),
    Slider { id: SliderId, pts: u32, pts_len: u32, radius: f32, border: Color, body: Color, alpha: f32, border_frac: f32, start: f32, end: f32, grad: Option<Gradient> },
    Stable { font: u16, base_px: u16, scale: f32, pos: [f32; 2], color: Color, align: Align, text: u32, len: u32 },
    Text { window: bool, middle: bool, pos: [f32; 2], size: f32, color: Color, align: Align, text: u32, len: u32 },
    /// A framework `DrawQuad` (see `ui.rs`).
    Ui(crate::ui::UiCmd),
    /// A run of sprites (index into `Scene::runs`): see `ui::UiSpriteRun`.
    UiRun(u32),
    /// The start of a buffered container's content (`Scene::buffered`, index into `Scene::buffered`).
    BufferBegin(u32),
    BufferEnd,
}

/// One frame's shapes. Keep one around and `clear()` it each frame: it reuses its memory.
#[derive(Default)]
pub struct Scene {
    pub(crate) cmds: Vec<Cmd>,
    pub(crate) text: String,
    pub(crate) points: Vec<[f32; 2]>,
    pub(crate) slider_count: u32,
    /// Registered pictures the frame uses (renderers upload the ones they lack before building).
    pub(crate) lazy_used: Vec<u32>,
    /// Masks, scissors and pictures of the UI quads (`ui.rs`).
    pub(crate) ui: crate::ui::UiState,
    /// Sprite runs of the frame (`ui::UiSpriteRun`) and their parts.
    pub(crate) runs: Vec<crate::ui::RunRec>,
    pub(crate) run_parts: Vec<crate::ui::SpritePart>,
    /// The buffered containers of the frame (`buffered.rs`) and the open ones.
    pub(crate) buffered: Vec<crate::buffered::BufferedBegin>,
    pub(crate) buffered_stack: Vec<u32>,
    window: bool,
    /// Where on the surface the frame is drawn (x, y, width, height in surface pixels): the frame is laid out as a window of that size
    /// and clipped to it, the rest of the surface is cleared. `None`: the whole surface. Not reset by `clear`; set it every frame.
    /// lazer: `ScalingContainer` (`ScalingMode.Everything`, `ExcludeOverlays`): the game fills the user's rectangle.
    pub view: Option<[f32; 4]>,
    /// The corner radius of `view` (lazer's `ScalingContainer` masking); 0: square. Like `view`, not reset by `clear`; `ViewState::corner_radius`
    /// is the process-wide one used when `view` is not set on the scene.
    pub corner_radius: f32,
    /// Where the playfield goes (same units), when it is not the window: `ScalingMode.Gameplay`. Window-space shapes (the HUD) stay put.
    pub play_rect: Option<[f32; 4]>,
    /// The clear colour when `view` is set: the surface outside it (and the pixels of it nothing covers); `None`: the renderer's background.
    pub backdrop: Option<[f32; 4]>,
    /// A scene drawn first over the whole surface (clearing it), under this scene's `view`: what shows around a scaled frame.
    pub under: Option<Box<Scene>>,
    /// A scene drawn last over the whole surface, ignoring `view` and `play_rect`: what screen scaling leaves unscaled (lazer's overlays).
    pub over: Option<Box<Scene>>,
    /// Cleared `under` and `over` scenes kept by `clear` for `under_scene` and `over_scene` to reuse, so a scaled frame allocates none.
    spare_under: Option<Box<Scene>>,
    spare_over: Option<Box<Scene>>,
}

fn blend_flag(b: Blend) -> bool {
    if b == Blend::None {
        todo!("osu-render: BlendingParameters.None for the older Scene API's shapes (only UI quads replace)");
    }
    b == Blend::Additive
}

impl Scene {
    pub fn new() -> Self {
        // Capacities for a dense gameplay frame, reserved once here so filling the scene in steady
        // play grows nothing (callers keep one scene and `clear()` it every frame).
        let mut s = Self::default();
        s.cmds.reserve(4096);
        s.text.reserve(4096);
        s.points.reserve(8192);
        s.lazy_used.reserve(64);
        s.ui.masks.reserve(64);
        s.ui.shaders.reserve(16);
        s.ui.used.reserve(256);
        s.runs.reserve(32);
        s.run_parts.reserve(512);
        s.buffered.reserve(4);
        s.buffered_stack.reserve(8);
        s
    }

    /// Remove all shapes, keeping the allocated memory. The space returns to the playfield.
    pub fn clear(&mut self) {
        self.cmds.clear();
        self.text.clear();
        self.points.clear();
        self.slider_count = 0;
        self.lazy_used.clear();
        self.ui.clear();
        self.runs.clear();
        self.run_parts.clear();
        self.buffered.clear();
        self.buffered_stack.clear();
        self.window = false;
        if let Some(mut u) = self.under.take() {
            u.clear();
            self.spare_under = Some(u);
        }
        if let Some(mut o) = self.over.take() {
            o.clear();
            self.spare_over = Some(o);
        }
    }

    /// The scene drawn first over the whole surface (`under`): a scene kept from an earlier frame is reused.
    pub fn under_scene(&mut self) -> &mut Scene {
        let spare = &mut self.spare_under;
        self.under.get_or_insert_with(|| spare.take().unwrap_or_default())
    }

    /// The scene drawn last over the whole surface (`over`): a scene kept from an earlier frame is reused.
    pub fn over_scene(&mut self) -> &mut Scene {
        let spare = &mut self.spare_over;
        self.over.get_or_insert_with(|| spare.take().unwrap_or_default())
    }

    pub fn is_empty(&self) -> bool {
        self.cmds.is_empty()
    }

    pub fn len(&self) -> usize {
        self.cmds.len()
    }

    /// Choose the space of the shapes pushed from now on: window pixels (true) or playfield pixels.
    pub fn set_window_space(&mut self, window: bool) {
        self.window = window;
    }

    fn shape(&mut self, kind: Kind, pos: [f32; 2], half: [f32; 2], blend: Blend) -> ShapeCmd {
        ShapeCmd {
            kind,
            window: self.window,
            additive: blend_flag(blend),
            pos,
            half,
            color: [0.0; 4],
            color2: [0.0; 4],
            params: [0.0; 3],
            aux: [0.0; 3],
            rot: [1.0, 0.0],
        }
    }

    fn push(&mut self, s: ShapeCmd) {
        self.cmds.push(Cmd::Shape(s));
    }

    /// Slider body from a polyline. `radius` is half the body width. The outer `border_frac` of the radius
    /// is `border`, the rest `body`; `alpha` multiplies both. `start`/`end` are the visible fractions of
    /// the path length (0..1) for snaking. The mesh is built the first time `id` is seen; later frames
    /// should use [`Scene::slider_body_cached`], which skips copying the points.
    #[allow(clippy::too_many_arguments)]
    pub fn slider_body(
        &mut self,
        id: SliderId,
        points: &[[f32; 2]],
        radius: f32,
        border: Color,
        body: Color,
        border_frac: f32,
        alpha: f32,
        start: f32,
        end: f32,
    ) {
        let pts = self.points.len() as u32;
        self.points.extend_from_slice(points);
        self.slider_count += 1;
        self.cmds.push(Cmd::Slider { id, pts, pts_len: points.len() as u32, radius, border, body, alpha, border_frac, start, end, grad: None });
    }

    /// Slider body with lazer's legacy radial colour ramp, as `slider_body` otherwise (an empty `points` reuses the
    /// mesh of an id drawn before). From the outer edge of the path (position 0) to the centre line (position 1):
    /// black fading to `shadow_alpha` black over `shadow` of the radius, `border` colour up to `border_portion`,
    /// then `outer` fading linearly to `inner`. `alpha` multiplies everything.
    /// lazer: osu.Game.Rulesets.Osu/Skinning/Legacy/LegacySliderBody.cs LegacyDrawableSliderPath.ColourAt.
    #[allow(clippy::too_many_arguments)]
    pub fn slider_body_gradient(
        &mut self,
        id: SliderId,
        points: &[[f32; 2]],
        radius: f32,
        border: Color,
        outer: Color,
        inner: Color,
        shadow: f32,
        shadow_alpha: f32,
        border_portion: f32,
        alpha: f32,
        start: f32,
        end: f32,
    ) {
        let pts = self.points.len() as u32;
        self.points.extend_from_slice(points);
        self.slider_count += 1;
        let grad = Some(Gradient { inner, shadow, border: border_portion, shadow_alpha, legacy: true, lazer_edge: false });
        self.cmds.push(Cmd::Slider { id, pts, pts_len: points.len() as u32, radius, border, body: outer, alpha, border_frac: 0.0, start, end, grad });
    }

    /// Slider body as lazer's `SmoothPath` draws it (`DrawableSliderPath`): the path's 1D colour texture is the border colour up to
    /// `border_portion` of the radius from the outer edge, then `body` (flat, with `inner` `None`) or a straight ramp from `body` at the
    /// border to `inner` on the centre line (`DefaultDrawableSliderPath.ColourAt`), with the texture's anti-aliasing ramp at the edge
    /// (alpha from 0 at the edge to full at `aa_portion` 0.02 of the radius, no coverage outside it). `alpha` multiplies everything.
    /// `shadow` (with `inner`) is `LegacyDrawableSliderPath`'s shadow ring: black from alpha 0 at the edge to `shadow.1` over `shadow.0` of
    /// the radius, before the border. An empty `points` reuses the mesh of an id drawn before.
    /// lazer: osu-framework `SmoothPath.validateTexture`, osu.Game.Rulesets.Osu/Skinning/SliderBody.cs.
    #[allow(clippy::too_many_arguments)]
    pub fn slider_body_lazer(
        &mut self,
        id: SliderId,
        points: &[[f32; 2]],
        radius: f32,
        border: Color,
        body: Color,
        inner: Option<Color>,
        border_portion: f32,
        shadow: Option<(f32, f32)>,
        alpha: f32,
        start: f32,
        end: f32,
    ) {
        let pts = self.points.len() as u32;
        self.points.extend_from_slice(points);
        self.slider_count += 1;
        let (shadow, shadow_alpha) = shadow.unwrap_or((-1.0, 0.0));
        let grad = Some(Gradient { inner: inner.unwrap_or(body), shadow, border: border_portion, shadow_alpha, legacy: inner.is_some(), lazer_edge: true });
        self.cmds.push(Cmd::Slider { id, pts, pts_len: points.len() as u32, radius, border, body, alpha, border_frac: border_portion, start, end, grad });
    }

    /// Slider body whose id was drawn before. Rendering fails with `RenderError::UnknownSlider` if the
    /// renderer does not hold a mesh for `id` (never drawn with points, or evicted after long disuse).
    #[allow(clippy::too_many_arguments)]
    pub fn slider_body_cached(
        &mut self,
        id: SliderId,
        radius: f32,
        border: Color,
        body: Color,
        border_frac: f32,
        alpha: f32,
        start: f32,
        end: f32,
    ) {
        self.slider_count += 1;
        self.cmds.push(Cmd::Slider { id, pts: 0, pts_len: 0, radius, border, body, alpha, border_frac, start, end, grad: None });
    }

    /// Filled circle. The colour runs from `top` (top edge) to `bottom` (bottom edge) in a vertical
    /// gradient; pass the same colour twice for a flat fill.
    pub fn disc(&mut self, center: [f32; 2], radius: f32, top: Color, bottom: Color, blend: Blend) {
        let mut s = self.shape(Kind::Disc, center, [radius, radius], blend);
        s.color = top;
        s.color2 = bottom;
        s.params = [radius, 0.0, 0.0];
        self.push(s);
    }

    /// Circle outline of `thickness` inside `radius`, with the same vertical colour gradient as `disc`.
    /// `fill` (0..1) also fills the inside with the gradient at that fraction of its alpha.
    #[allow(clippy::too_many_arguments)]
    pub fn ring(&mut self, center: [f32; 2], radius: f32, thickness: f32, top: Color, bottom: Color, fill: f32, blend: Blend) {
        let mut s = self.shape(Kind::Ring, center, [radius, radius], blend);
        s.color = top;
        s.color2 = bottom;
        s.params = [radius, thickness, fill];
        self.push(s);
    }

    /// Soft disc: full colour inside `radius` (may be 0), fading to nothing over `reach` further out with
    /// squared falloff (osu-framework's glow and shadow edge effect).
    pub fn glow(&mut self, center: [f32; 2], radius: f32, reach: f32, color: Color, blend: Blend) {
        let r = radius + reach;
        let mut s = self.shape(Kind::Glow, center, [r, r], blend);
        s.color = color;
        s.params = [radius, reach, 0.0];
        self.push(s);
    }

    /// Piece of a ring with round caps, like osu-framework's `CircularProgress` with rounded caps. The
    /// piece is centred on direction `angle` (radians, 0 = +x, y grows downward) and spans `half_angle`
    /// either side of it, measured along the outer edge. `thickness` goes inward from `radius`. `soft` > 0
    /// blurs the outside edge over that many pixels (a glow); 0 is a sharp edge.
    #[allow(clippy::too_many_arguments)]
    pub fn arc(&mut self, center: [f32; 2], radius: f32, thickness: f32, angle: f32, half_angle: f32, color: Color, soft: f32, blend: Blend) {
        let r = radius + soft;
        let mut s = self.shape(Kind::Arc, center, [r, r], blend);
        s.color = color;
        s.params = [radius, thickness, half_angle];
        s.aux = [soft, 0.0, 0.0];
        s.rot = [angle.cos(), angle.sin()];
        self.push(s);
    }

    /// Filled circular sector (pie slice) of `radius`, centred on direction `angle` (radians, 0 = +x, y grows
    /// downward) and spanning `half_angle` (up to pi, a whole disc) either side of it. One shape, one coverage
    /// value per pixel: no overlap, so a translucent colour is even.
    pub fn pie(&mut self, center: [f32; 2], radius: f32, angle: f32, half_angle: f32, color: Color, blend: Blend) {
        let mut s = self.shape(Kind::Pie, center, [radius, radius], blend);
        s.color = color;
        s.params = [radius, 0.0, half_angle.clamp(0.0, std::f32::consts::PI)];
        s.rot = [angle.cos(), angle.sin()];
        self.push(s);
    }

    /// Rounded rectangle (`size` full width and height, `corner` radius) rotated by `angle` radians.
    /// `fill` fills it, `border` (colour `border_color`) is drawn inside its edge. `glow_reach` > 0 adds
    /// a soft glow of `border_color` at `glow_alpha` around and under it.
    #[allow(clippy::too_many_arguments)]
    pub fn pill(
        &mut self,
        center: [f32; 2],
        size: [f32; 2],
        angle: f32,
        corner: f32,
        fill: Color,
        border: f32,
        border_color: Color,
        glow_reach: f32,
        glow_alpha: f32,
        blend: Blend,
    ) {
        let half = [size[0] / 2.0 + glow_reach, size[1] / 2.0 + glow_reach];
        let mut s = self.shape(Kind::Box, center, half, blend);
        s.color = border_color;
        s.color2 = fill;
        s.params = [corner.min(size[0] / 2.0).min(size[1] / 2.0), border, glow_reach];
        s.aux = [glow_alpha, size[0] / 2.0, size[1] / 2.0];
        s.rot = [angle.cos(), angle.sin()];
        self.push(s);
    }

    /// Chevron `>` pointing along `angle`, `height` tall, drawn with a round stroke of `thickness`.
    pub fn chevron(&mut self, center: [f32; 2], angle: f32, height: f32, thickness: f32, color: Color, blend: Blend) {
        let h = height / 2.0 + thickness;
        let mut s = self.shape(Kind::Chevron, center, [h, h], blend);
        s.color = color;
        s.params = [height / 2.0, thickness, 0.0];
        s.rot = [angle.cos(), angle.sin()];
        self.push(s);
    }

    /// Axis-aligned rectangle; `pos` is the top-left corner.
    pub fn rect(&mut self, pos: [f32; 2], size: [f32; 2], color: Color) {
        let half = [size[0] / 2.0, size[1] / 2.0];
        let mut s = self.shape(Kind::Rect, [pos[0] + half[0], pos[1] + half[1]], half, Blend::Alpha);
        s.color = color;
        s.aux = [0.0, half[0], half[1]];
        self.push(s);
    }

    /// Part of an uploaded picture, tinted by `color` (the picture's colour times `color`). `src` is the
    /// source rectangle in picture pixels `[x, y, w, h]` (use `[0, 0, w, h]` for all of it); the part is
    /// drawn `size` big, centred on `center` and rotated by `angle`.
    #[allow(clippy::too_many_arguments)]
    pub fn sprite(&mut self, sprite: SpriteId, src: [f32; 4], center: [f32; 2], size: [f32; 2], angle: f32, color: Color, blend: Blend) {
        let mut s = self.shape(Kind::Textured, center, [size[0] / 2.0, size[1] / 2.0], blend);
        s.color = color;
        // The renderer turns picture pixels into atlas uv; the index and source go in `color2` and `aux`.
        s.color2 = src;
        s.aux = [sprite.index as f32, 1.0, 0.0];
        s.rot = [angle.cos(), angle.sin()];
        self.push(s);
    }

    /// A whole picture (added with `Renderer::add_image` or `add_sprite`) drawn `size` big (a negative width or height
    /// mirrors it), centred on `center`, rotated by `angle` radians, tinted by `color`.
    #[allow(clippy::too_many_arguments)]
    pub fn image(&mut self, sprite: SpriteId, center: [f32; 2], size: [f32; 2], angle: f32, color: Color, blend: Blend) {
        self.sprite(sprite, [0.0, 0.0, 1.0e9, 1.0e9], center, size, angle, color, blend);
    }

    /// Text with the bundled font. `pos` is the top of the line; x is the left, centre or right edge
    /// depending on `align`. `size` is the font size in pixels of the current space.
    pub fn text(&mut self, pos: [f32; 2], size: f32, color: Color, align: Align, s: &str) {
        let text = self.text.len() as u32;
        self.text.push_str(s);
        self.cmds.push(Cmd::Text { window: self.window, middle: false, pos, size, color, align, text, len: s.len() as u32 });
    }

    /// Text centred on `center` both ways: the line's digits (cap height of the font) are centred
    /// vertically. For numbers on circles and similar marks.
    pub fn text_centered(&mut self, center: [f32; 2], size: f32, color: Color, s: &str) {
        let text = self.text.len() as u32;
        self.text.push_str(s);
        self.cmds.push(Cmd::Text { window: self.window, middle: true, pos: center, size, color, align: Align::Center, text, len: s.len() as u32 });
    }

    /// A registered picture (see [`register_image`](crate::register_image)); as [`Scene::sprite`] otherwise. `src` is
    /// in picture pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn lazy_sprite(&mut self, img: crate::LazyImage, src: [f32; 4], center: [f32; 2], size: [f32; 2], angle: f32, color: Color, blend: Blend) {
        let mut s = self.shape(Kind::Textured, center, [size[0] / 2.0, size[1] / 2.0], blend);
        s.color = color;
        s.color2 = src;
        s.aux = [0.0, 2.0 + img.0 as f32, 0.0];
        s.rot = [angle.cos(), angle.sin()];
        if self.lazy_used.last() != Some(&img.0) {
            self.lazy_used.push(img.0);
        }
        self.push(s);
    }

    /// A whole registered picture drawn `size` big, centred on `center`.
    pub fn lazy_image(&mut self, img: crate::LazyImage, center: [f32; 2], size: [f32; 2], color: Color) {
        self.lazy_sprite(img, [0.0, 0.0, 1.0e9, 1.0e9], center, size, 0.0, color, Blend::Alpha);
    }

    /// Text laid out like osu! stable's (window space): glyphs of `font` at `base_px` pixels with the font's hinted
    /// advances, the pen on whole base pixels, then everything scaled by `scale` (window pixels per base pixel).
    /// `pos` is the left, centre or right end (by `align`) at the baseline, in window pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn stable_text(&mut self, font: crate::FontId, base_px: u16, scale: f32, pos: [f32; 2], color: Color, align: Align, s: &str) {
        let text = self.text.len() as u32;
        self.text.push_str(s);
        self.cmds.push(Cmd::Stable { font: font.0, base_px, scale, pos, color, align, text, len: s.len() as u32 });
    }
}
