//! The UI part of the `Scene`: what the retained UI layer (`osu-ui`, a port of osu-framework) needs that the
//! immediate-mode shapes do not give it. Everything here is the framework's own drawing contract, in the framework's
//! own terms, in **window pixels** (the scene's space setting does not apply to these commands).
//!
//! # The framework's draw model, as the `Scene` has it
//!
//! * [`Scene::ui_quad`] is `IRenderer.DrawQuad`: four screen-space corners, four vertex colours (a `ColourInfo`), a
//!   texture (or the white pixel), texture coordinates, the texture rectangle, an inflation percentage and a blend range.
//!   The vertex colours are the stored sRGB-encoded values, interpolated as they are (no conversion to linear light),
//!   over the framework's two triangles (BL BR TL and TR TL BR), then multiplied with the texel, as `sh_Texture.fs` does.
//! * [`Scene::push_masking`] / [`Scene::pop_masking`] are `IRenderer.PushMaskingInfo` / `PopMaskingInfo`. As in the
//!   framework, only the innermost masking info is evaluated per pixel (rounded rectangle, exponent, border, blend
//!   range, edge-effect hollow); the outer ones live on as the **intersection of the screen-space bounding boxes** (the
//!   scissor), exactly what `Renderer.setMaskingInfo` does. A change of mask costs no draw call and no state change:
//!   the masks are a table the quads index.
//! * [`Scene::composite_masking_begin`] / [`Scene::composite_masking_end`] are the masking and edge-effect part of
//!   `CompositeDrawableDrawNode.Draw`: they build the `MaskingInfo` from a drawable's numbers (`ApplyState`), draw the edge
//!   effect (`drawEdgeEffect`, glow or shadow with colour, radius, roundness, offset and hollow), and push the mask for
//!   the children.
//! * Text: [`crate::FontStore`] reads osu-framework BMFont fonts (`.bin` plus `_N.png` pages) and gives the glyph metrics
//!   `TextBuilder` needs; a glyph is drawn with `ui_quad` and the glyph's [`UiImage`].
//!
//! Textures are [`UiImage`]s from [`register_ui_image`](crate::register_ui_image): packed into 1024 x 1024 pages with
//! the framework atlas's padding and three mipmap levels (`TextureAtlas`), sampled with the framework's LOD bias of
//! -0.9, uploaded when a frame first draws them.
//!
//! Blending is the framework's `BlendingParameters.Mixture` (source alpha, one minus source alpha; alpha channel one,
//! one), `.Additive` or `.None` ([`Blend::Alpha`], [`Blend::Additive`] and [`Blend::None`]).

use crate::scene::{Blend, Cmd, Color, Scene};
use bytemuck::{Pod, Zeroable};

/// A value per corner of a quad, in the order of the framework's `Quad` and `ColourInfo` fields.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Corners<T> {
    pub tl: T,
    pub tr: T,
    pub bl: T,
    pub br: T,
}

impl<T: Copy> Corners<T> {
    pub fn splat(v: T) -> Self {
        Corners { tl: v, tr: v, bl: v, br: v }
    }
}

/// framework: osu.Framework/Graphics/Textures/WrapMode.cs (the shader's `g_WrapModeS` numbers).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wrap {
    #[default]
    None = 0,
    ClampToEdge = 1,
    ClampToBorder = 2,
    Repeat = 3,
}

/// A picture of the UI atlas, from [`register_ui_image`](crate::register_ui_image).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct UiImage(pub(crate) u32);

/// A picture of any size that is not in the UI atlas, from [`Renderer::create_picture`](crate::Renderer::create_picture): a
/// beatmap's background. It is one texture of its own with no mipmaps (a `LargeTextureStore` texture of the framework, which is
/// not atlased either), drawn whole by a quad whose `texture_rect` picks the part.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PictureId(pub(crate) u32);

/// What a quad is textured with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiTexture {
    /// `IRenderer.WhitePixel`: every texel is white. Boxes and edge effects.
    White,
    Image(UiImage),
    /// A full-size picture (`LargeTextureStore`).
    Picture(PictureId),
}

/// The arguments of `IRenderer.DrawQuad`. Use [`UiQuad::new`] and set what differs from the defaults.
#[derive(Clone, Copy, Debug)]
pub struct UiQuad {
    pub texture: UiTexture,
    /// Screen-space (window pixel) corners.
    pub quad: Corners<[f32; 2]>,
    /// Vertex colours (`ColourInfo.*.SRGB`: straight alpha, the stored values).
    pub colour: Corners<Color>,
    /// `textureRect`: the part of the texture used, `[x, y, w, h]` as fractions of the whole texture
    /// (`Texture.GetTextureRect`). `None`: the whole texture.
    pub texture_rect: Option<[f32; 4]>,
    /// `textureCoords`: the texture coordinates the corners show, same units. `None`: `texture_rect`.
    pub texture_coords: Option<[f32; 4]>,
    /// `inflationPercentage`: the quad is inflated by this fraction of the texture rectangle (edge smoothing).
    pub inflation_percentage: [f32; 2],
    /// `blendRangeOverride`.
    pub blend_range_override: Option<[f32; 2]>,
    pub blend: Blend,
    /// `CurrentWrapModeS`, `CurrentWrapModeT` while the texture is bound.
    pub wrap: [Wrap; 2],
    /// lazer's `TriangleBorder` shader (`osu.Game/Graphics/Backgrounds/TrianglesV2.cs`) instead of the texture shader: an
    /// outlined equilateral triangle drawn in the quad, `[thickness, texelSize]` of its `m_BorderData` block. The texture
    /// coordinates of the quad are the triangle's own (`texture_coords` over the white pixel).
    pub triangle: Option<[f32; 2]>,
    /// lazer's Argon health bar shaders instead of the texture shader (the quad is a `Box` with the white pixel).
    pub shader: Option<UiShader>,
}

/// A lazer shader that draws a quad (`TextureShader` of `ArgonHealthDisplayBar` and `ArgonHealthDisplayBackground`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UiShader {
    /// `sh_ArgonBarPath.fs`: the bar's `m_ArgonBarPathParameters` block.
    ArgonBar {
        /// `Size`: the drawable's `DrawSize`
        size: [f32; 2],
        progress_range: [f32; 2],
        path_radius: f32,
        glow_portion: f32,
        bar_colour: [f32; 4],
        glow_colour: [f32; 4],
    },
    /// `sh_ArgonBarPathBackground.fs`: `m_ArgonBarPathBackgroundParameters`.
    ArgonBarBackground { size: [f32; 2] },
    /// `sh_LogoAnimation.fs` (osu.Game/Graphics/Sprites/LogoAnimation.cs): the texel's red channel is when a pixel appears
    /// (`current < progress`), its green channel the alpha. `progress` is `m_AnimationData.progress`.
    LogoAnimation { progress: f32 },
    /// `sh_CircularFlashlight.fs` with `sh_Flashlight.h` (`ModFlashlight.Flashlight`'s `m_FlashlightParameters` block): the quad's colour
    /// has an alpha of `smoothstep(radius, radius * smoothness, distance to position)`, mixed with its full alpha by `dim`. `position`
    /// and `radius` are in window pixels (the shader's screen space).
    Flashlight { position: [f32; 2], radius: f32, dim: f32, smoothness: f32 },
    /// `sh_CircularProgress.fs` (osu-framework's `CircularProgress`, `m_CircularProgressParameters`): the texel's alpha times
    /// `progressAlphaAt` of the quad's own 0..1 position. Drawn over the node's whole rectangle, as the triangulated ring of
    /// `CircularProgressDrawNode.Blit` only leaves out pixels whose alpha is zero. `texel_size` is `1.5 / ScreenSpaceDrawQuad.Size.X`.
    CircularProgress { inner_radius: f32, progress: f32, texel_size: f32, rounded_caps: bool },
    /// lazer's `sh_SpinnerGlow.fs` (`ArgonSpinnerProgressArc.ProgressFill`, `m_ProgressGlowParameters`): the glow texture's column
    /// by the distance to the progress arc, over the quad inflated by `glow_size` (relative to the draw width) on every side. The
    /// quad's texture coordinates are the glow texture's own. Rounded caps always.
    SpinnerGlow { inner_radius: f32, progress: f32, texel_size: f32, glow_size: f32 },
}

impl UiQuad {
    pub fn new(texture: UiTexture, quad: Corners<[f32; 2]>, colour: Corners<Color>) -> Self {
        UiQuad {
            texture,
            quad,
            colour,
            texture_rect: None,
            texture_coords: None,
            inflation_percentage: [0.0; 2],
            blend_range_override: None,
            blend: Blend::Alpha,
            wrap: [Wrap::None; 2],
            triangle: None,
            shader: None,
        }
    }
}

/// One glyph of a text run, as `SpriteText.ScreenSpaceCharacterPart` has it.
#[derive(Clone, Copy, Debug)]
pub struct SpriteTextPart {
    /// `DrawQuad`: the glyph's rectangle inflated by one draw unit per pixel, in screen space.
    pub quad: Corners<[f32; 2]>,
    /// `InflationPercentage`
    pub inflation_percentage: [f32; 2],
    pub texture: UiImage,
}

/// lazer: osu.Framework/Graphics/Rendering/MaskingInfo.cs MaskingInfo (without the fields only the opaque-interior pass reads).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MaskingInfo {
    /// `ScreenSpaceAABB`, `[x, y, width, height]` in whole pixels.
    pub screen_space_aabb: [i32; 4],
    /// `MaskingRect`, `[x, y, width, height]` in masking space.
    pub masking_rect: [f32; 4],
    /// `ToMaskingSpace` as osuTK's `Matrix3` (`Row0..Row2`; a position is a row vector).
    pub to_masking_space: [[f32; 3]; 3],
    pub corner_radius: f32,
    pub corner_exponent: f32,
    pub border_thickness: f32,
    pub border_colour: Corners<Color>,
    pub blend_range: f32,
    pub alpha_exponent: f32,
    pub edge_offset: [f32; 2],
    pub hollow: bool,
    pub hollow_corner_radius: f32,
}

/// lazer: osu.Framework/Graphics/Effects/EdgeEffectType.cs EdgeEffectType
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EdgeEffectKind {
    #[default]
    None,
    Glow,
    Shadow,
}

/// lazer: osu.Framework/Graphics/Effects/EdgeEffectParameters.cs EdgeEffectParameters
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EdgeEffect {
    pub kind: EdgeEffectKind,
    pub colour: Color,
    pub offset: [f32; 2],
    pub roundness: f32,
    pub radius: f32,
    pub hollow: bool,
}

/// What `CompositeDrawableDrawNode.ApplyState` reads from a masking composite, plus its `DrawColourInfo.Colour`.
#[derive(Clone, Copy, Debug)]
pub struct CompositeMasking {
    /// `Source.DrawRectangle`, `[x, y, width, height]` (not normalised: the framework normalises it).
    pub draw_rectangle: [f32; 4],
    /// `DrawInfo.Matrix` and `DrawInfo.MatrixInverse` (osuTK `Matrix3` rows).
    pub matrix: [[f32; 3]; 3],
    pub matrix_inverse: [[f32; 3]; 3],
    /// `Source.ScreenSpaceDrawQuad.AABB`, `[x, y, width, height]`.
    pub screen_space_aabb: [i32; 4],
    /// `CornerRadius` (the node applies `effectiveCornerRadius` itself).
    pub corner_radius: f32,
    pub corner_exponent: f32,
    pub border_thickness: f32,
    pub border_colour: Corners<Color>,
    /// `MaskingSmoothness`.
    pub masking_smoothness: f32,
    pub edge_effect: EdgeEffect,
    /// `DrawColourInfo.Colour`.
    pub draw_colour: Corners<Color>,
}

// ---------------------------------------------------------------------------------------------------------------------
// What the scene stores.

/// One masking record as the shader reads it (`ui.wgsl` `Mask`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct MaskRecord {
    pub rows: [[f32; 4]; 3],
    pub rect: [f32; 4],
    pub scissor: [f32; 4],
    /// corner radius, corner exponent, border thickness / blend range, blend range.
    pub p0: [f32; 4],
    /// alpha exponent, edge offset x, y, inner corner radius.
    pub p1: [f32; 4],
    /// is masking, discard inner.
    pub p2: [f32; 4],
    pub border: [[f32; 4]; 4],
}

/// A `DrawQuad` call as the scene keeps it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct UiCmd {
    pub texture: UiTexture,
    /// Bottom left, bottom right, top right, top left.
    pub corners: [[f32; 2]; 4],
    pub colours: [Color; 4],
    pub texture_rect: Option<[f32; 4]>,
    pub texture_coords: Option<[f32; 4]>,
    pub inflation: [f32; 2],
    pub blend_range: Option<[f32; 2]>,
    /// The blend mode: 0 Mixture, 1 Additive, 2 None (see [`Blend`]).
    pub blend_mode: u8,
    pub wrap: [Wrap; 2],
    pub triangle: Option<[f32; 2]>,
    /// Kind (1 bar, 2 background) and index into the scene's shader records.
    pub shader: Option<(u32, u32)>,
    /// Index into the mask table (0 is the renderer's root mask, the scene's masks follow).
    pub mask: u32,
    /// The quad draws a buffered container's frame buffer instead of a picture (`buffered.rs`).
    pub fb: Option<crate::buffered::FbRef>,
}

struct MaskEntry {
    info: MaskingInfo,
    record: u32,
}

/// The renderer's masking stack and scissor stack (framework: `Renderer.maskingStack`, `scissorRectStack`).
#[derive(Default)]
pub(crate) struct UiState {
    pub masks: Vec<MaskRecord>,
    /// The parameter blocks of shader quads, stored as mask records after the masks.
    pub shaders: Vec<MaskRecord>,
    stack: Vec<MaskEntry>,
    /// Scissor rectangles `[x0, y0, x1, y1]` pushed above the root's (which is the window).
    scissors: Vec<[i32; 4]>,
    /// `CurrentMaskingInfo`: `None` is the root one.
    current: Option<MaskingInfo>,
    current_record: u32,
    /// Pictures the frame draws, for the renderer to upload before it builds.
    pub used: Vec<u32>,
    pub quads: u32,
}

impl UiState {
    pub fn clear(&mut self) {
        self.masks.clear();
        self.shaders.clear();
        self.stack.clear();
        self.scissors.clear();
        self.current = None;
        self.current_record = 0;
        self.used.clear();
        self.quads = 0;
    }
}

const ROOT_SCISSOR: [i32; 4] = [-1_000_000, -1_000_000, 1_000_000, 1_000_000];

/// lazer: osu.Framework/Graphics/Primitives/RectangleI.cs RectangleI.Intersect (an empty result is all zeros).
fn intersect(a: [i32; 4], b: [i32; 4]) -> [i32; 4] {
    let x1 = a[0].max(b[0]);
    let x2 = a[2].min(b[2]);
    let y1 = a[1].max(b[1]);
    let y2 = a[3].min(b[3]);
    if x2 >= x1 && y2 >= y1 { [x1, y1, x2, y2] } else { [0, 0, 0, 0] }
}

fn mask_record(info: &MaskingInfo, scissor: [i32; 4], is_masking: bool) -> MaskRecord {
    let r = info.masking_rect;
    let m = info.to_masking_space;
    MaskRecord {
        rows: [[m[0][0], m[0][1], m[0][2], 0.0], [m[1][0], m[1][1], m[1][2], 0.0], [m[2][0], m[2][1], m[2][2], 0.0]],
        rect: [r[0], r[1], r[0] + r[2], r[1] + r[3]],
        scissor: [scissor[0] as f32, scissor[1] as f32, scissor[2] as f32, scissor[3] as f32],
        p0: [info.corner_radius, info.corner_exponent, info.border_thickness / info.blend_range, info.blend_range],
        p1: [info.alpha_exponent, info.edge_offset[0], info.edge_offset[1], if info.hollow { info.hollow_corner_radius } else { 0.0 }],
        p2: [is_masking as u32 as f32, info.hollow as u32 as f32, 0.0, 0.0],
        // The border colour is only read while the thickness is above zero; the columns are TL, BL, TR, BR.
        border: if info.border_thickness > 0.0 {
            [info.border_colour.tl, info.border_colour.bl, info.border_colour.tr, info.border_colour.br]
        } else {
            [[0.0; 4]; 4]
        },
    }
}

/// lazer: osu.Framework/Graphics/Colour/SRGBColour.cs SRGBColour.operator * (multiplied in linear light, with the white fast paths).
fn srgb_mul(a: Color, b: Color) -> Color {
    let white = |c: Color| c[0] == 1.0 && c[1] == 1.0 && c[2] == 1.0;
    if white(a) {
        if a[3] == 1.0 {
            return b;
        }
        return [b[0], b[1], b[2], a[3] * b[3]];
    }
    if white(b) {
        if b[3] == 1.0 {
            return a;
        }
        return [a[0], a[1], a[2], a[3] * b[3]];
    }
    let (la, lb) = (to_linear4(a), to_linear4(b));
    [to_srgb(la[0] * lb[0]), to_srgb(la[1] * lb[1]), to_srgb(la[2] * lb[2]), la[3] * lb[3]]
}

/// lazer: osu.Framework/Extensions/Color4Extensions/Color4Extensions.cs Color4Extensions.ToLinear (gamma 2.4)
fn to_linear(c: f32) -> f32 {
    if c == 1.0 {
        return 1.0;
    }
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// lazer: osu.Framework/Extensions/Color4Extensions/Color4Extensions.cs Color4Extensions.ToSRGB
fn to_srgb(c: f32) -> f32 {
    if c == 1.0 {
        return 1.0;
    }
    if c < 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

fn to_linear4(c: Color) -> Color {
    [to_linear(c[0]), to_linear(c[1]), to_linear(c[2]), c[3]]
}

/// osuTK `Matrix3.ExtractScale`: the lengths of the three row vectors.
fn extract_scale(m: &[[f32; 3]; 3]) -> [f32; 3] {
    let len = |r: &[f32; 3]| (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt();
    [len(&m[0]), len(&m[1]), len(&m[2])]
}

/// `Vector2 * Matrix3` of a point (osuTK; `Vector2Extensions.Transform`): the row-vector product with the third row as translation.
fn transform(m: &[[f32; 3]; 3], p: [f32; 2]) -> [f32; 2] {
    [m[0][0] * p[0] + m[1][0] * p[1] + m[2][0], m[0][1] * p[0] + m[1][1] * p[1] + m[2][1]]
}

/// lazer: osu.Framework/Graphics/Primitives/Quad.cs Quad.AABB
fn quad_aabb(q: &[[f32; 2]; 4]) -> [i32; 4] {
    let min_x = q.iter().map(|p| p[0]).fold(f32::INFINITY, f32::min).floor() as i32;
    let min_y = q.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min).floor() as i32;
    let max_x = q.iter().map(|p| p[0]).fold(f32::NEG_INFINITY, f32::max).ceil() as i32;
    let max_y = q.iter().map(|p| p[1]).fold(f32::NEG_INFINITY, f32::max).ceil() as i32;
    [min_x, min_y, max_x - min_x, max_y - min_y]
}

/// One sprite of a [`UiSpriteRun`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpritePart {
    /// The sprite's position in the run's local space.
    pub position: [f32; 2],
    pub scale: [f32; 2],
    /// Multiplies the alpha of the run's colours.
    pub fade: f32,
}

/// What the sprites of a [`UiSpriteRun`] share: a textured quad per sprite, centred on its position by the origin, sized by the
/// texture and the sprite's scale, moved to window pixels by `matrix`. The numbers are the ones lazer's `CursorTrail` draw node uses
/// (`TrailDrawNode.Draw`); [`SpriteGeom::quad`] is the quad one sprite stands for. A run is the same picture
/// as that many [`Scene::ui_quad`] calls, drawn with less work: the renderer forms the instances in one loop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpriteGeom {
    pub texture: UiTexture,
    /// `DrawInfo.Matrix` rows (osuTK `Matrix3`: `[row][column]`), local space to window pixels.
    pub matrix: [[f32; 3]; 3],
    /// The texture's display width and height.
    pub size: [f32; 2],
    /// `TrailOrigin` as a fraction of the size.
    pub origin: [f32; 2],
    pub cursor_scale: [f32; 2],
    /// Vertex colours: bottom left, bottom right, top right, top left (straight alpha); a sprite's `fade` multiplies the alpha.
    pub colours: [[f32; 4]; 4],
    pub blend: Blend,
    /// `MathF.Sin(angle)` and `MathF.Cos(angle)` of the parts' rotation about their own positions (`TrailDrawNode.angle`: `PartRotation` in
    /// radians when `AllowPartRotation`, else 0, so `0.0` and `1.0`).
    pub sin: f32,
    pub cos: f32,
}

impl SpriteGeom {
    /// Window pixel corners of a sprite: bottom left, bottom right, top right, top left.
    #[inline]
    pub fn corners(&self, p: &SpritePart) -> [[f32; 2]; 4] {
        let pos = p.position;
        let (w, h, o, cs) = (self.size[0], self.size[1], self.origin, self.cursor_scale);
        let left = pos[0] - w * o[0] * p.scale[0] * cs[0];
        let right = pos[0] + w * (1.0 - o[0]) * p.scale[0] * cs[0];
        let bottom = pos[1] + h * (1.0 - o[1]) * p.scale[1] * cs[1];
        let top = pos[1] - h * o[1] * p.scale[1] * cs[1];
        // lazer: TrailDrawNode.rotateAround
        let (sin, cos) = (self.sin, self.cos);
        let m = &self.matrix;
        let corner = |x: f32, y: f32| {
            let xt = x - pos[0];
            let yt = y - pos[1];
            let lx = (xt * cos - yt * sin) + pos[0];
            let ly = (xt * sin + yt * cos) + pos[1];
            // framework: Vector2Extensions.Transform
            [m[0][0] * lx + m[1][0] * ly + m[2][0], m[0][1] * lx + m[1][1] * ly + m[2][1]]
        };
        [corner(left, bottom), corner(right, bottom), corner(right, top), corner(left, top)]
    }

    #[inline]
    pub fn colours(&self, p: &SpritePart) -> [[f32; 4]; 4] {
        let f = |c: [f32; 4]| [c[0], c[1], c[2], c[3] * p.fade];
        [f(self.colours[0]), f(self.colours[1]), f(self.colours[2]), f(self.colours[3])]
    }

    /// The `DrawQuad` call a sprite stands for.
    pub fn quad(&self, p: &SpritePart) -> UiQuad {
        let [bl, br, tr, tl] = self.corners(p);
        let [cbl, cbr, ctr, ctl] = self.colours(p);
        let mut q = UiQuad::new(self.texture, Corners { bl, br, tr, tl }, Corners { bl: cbl, br: cbr, tr: ctr, tl: ctl });
        // TexturePosition is the texture's rectangle (`GetTextureRect`: the whole picture)
        q.texture_coords = Some([0.0, 0.0, 1.0, 1.0]);
        q.blend = self.blend;
        q
    }
}

/// Many sprites that share a [`SpriteGeom`]: see there. Cheap to refill each frame (`parts` keeps its memory).
#[derive(Clone, Debug)]
pub struct UiSpriteRun {
    pub geom: SpriteGeom,
    pub parts: Vec<SpritePart>,
}

/// A run as the scene keeps it: its parts are `Scene::run_parts[first..first + count]`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RunRec {
    pub geom: SpriteGeom,
    pub mask: u32,
    pub first: u32,
    pub count: u32,
}

impl UiSpriteRun {
    /// The `DrawQuad` calls of the run, in order.
    pub fn quads(&self) -> impl Iterator<Item = UiQuad> + '_ {
        self.parts.iter().map(|p| self.geom.quad(p))
    }
}

impl Scene {
    /// A run of sprites (see [`SpriteGeom`]): the same as a [`Scene::ui_quad`] call of [`SpriteGeom::quad`] for each part, in order.
    pub fn ui_sprite_run(&mut self, run: &UiSpriteRun) {
        if run.parts.is_empty() {
            return;
        }
        if let UiTexture::Image(img) = run.geom.texture
            && self.ui.used.last() != Some(&img.0)
        {
            self.ui.used.push(img.0);
        }
        self.ui.quads += run.parts.len() as u32;
        let first = self.run_parts.len() as u32;
        self.run_parts.extend_from_slice(&run.parts);
        self.runs.push(RunRec { geom: run.geom, mask: self.ui.current_record, first, count: run.parts.len() as u32 });
        self.cmds.push(Cmd::UiRun(self.runs.len() as u32 - 1));
    }
}

/// The scene's record of one `DrawQuad`.
pub(crate) fn ui_cmd(q: &UiQuad, shader: Option<(u32, u32)>, mask: u32) -> UiCmd {
    let (tl, tr, bl, br) = (q.quad.tl, q.quad.tr, q.quad.bl, q.quad.br);
    let c = &q.colour;
    UiCmd {
        texture: q.texture,
        corners: [bl, br, tr, tl],
        colours: [c.bl, c.br, c.tr, c.tl],
        texture_rect: q.texture_rect,
        texture_coords: q.texture_coords,
        inflation: q.inflation_percentage,
        blend_range: q.blend_range_override,
        blend_mode: match q.blend {
            Blend::Alpha => 0,
            Blend::Additive => 1,
            Blend::None => 2,
        },
        wrap: q.wrap,
        triangle: q.triangle,
        shader,
        mask,
        fb: None,
    }
}

impl Scene {
    /// `IRenderer.DrawQuad`. See the module notes.
    pub fn ui_quad(&mut self, q: &UiQuad) {
        if let UiTexture::Image(img) = q.texture
            && self.ui.used.last() != Some(&img.0)
        {
            self.ui.used.push(img.0);
        }
        self.ui.quads += 1;
        // The shader's block goes into the mask table after the masks (`ui.wgsl` reads it as a `Mask`: rows 0..2 and rect).
        let shader = q.shader.map(|sh| {
            let zero = MaskRecord { rows: [[0.0; 4]; 3], rect: [0.0; 4], scissor: [0.0; 4], p0: [0.0; 4], p1: [0.0; 4], p2: [0.0; 4], border: [[0.0; 4]; 4] };
            let (kind, rec) = match sh {
                UiShader::ArgonBar { size, progress_range, path_radius, glow_portion, bar_colour, glow_colour } => (
                    1,
                    MaskRecord { rows: [bar_colour, glow_colour, [size[0], size[1], progress_range[0], progress_range[1]]], rect: [path_radius, glow_portion, 0.0, 0.0], ..zero },
                ),
                UiShader::Flashlight { position, radius, dim, smoothness } => (4, MaskRecord { rows: [[position[0], position[1], radius, dim], [smoothness, 0.0, 0.0, 0.0], [0.0; 4]], ..zero }),
                UiShader::ArgonBarBackground { size } => (2, MaskRecord { rows: [[0.0; 4], [0.0; 4], [size[0], size[1], 0.0, 0.0]], ..zero }),
                UiShader::LogoAnimation { progress } => (3, MaskRecord { rows: [[0.0; 4], [0.0; 4], [progress, 0.0, 0.0, 0.0]], ..zero }),
                UiShader::CircularProgress { inner_radius, progress, texel_size, rounded_caps } => (5, MaskRecord { rows: [[inner_radius, progress, texel_size, f32::from(u8::from(rounded_caps))], [0.0; 4], [0.0; 4]], ..zero }),
                UiShader::SpinnerGlow { inner_radius, progress, texel_size, glow_size } => (6, MaskRecord { rows: [[inner_radius, progress, texel_size, glow_size], [0.0; 4], [0.0; 4]], ..zero }),
            };
            self.ui.shaders.push(rec);
            (kind, self.ui.shaders.len() as u32 - 1)
        });
        self.cmds.push(Cmd::Ui(ui_cmd(q, shader, self.ui.current_record)));
    }

    /// `IRenderer.PushMaskingInfo(info)`: quads drawn from now on are masked by `info` (and clipped to the
    /// intersection of its bounding box with the enclosing ones) until the matching [`Scene::pop_masking`].
    pub fn push_masking(&mut self, info: &MaskingInfo) {
        self.ui.stack.push(MaskEntry { info: *info, record: 0 });
        self.set_masking_info(info, false);
        let last = self.ui.stack.len() - 1;
        self.ui.stack[last].record = self.ui.current_record;
    }

    /// `IRenderer.PushMaskingInfo(info, overwritePreviousScissor: true)`: as [`Scene::push_masking`], but the enclosing masks'
    /// scissors do not clip (the frame buffer of a buffered container is drawn without them).
    pub(crate) fn push_masking_overwrite(&mut self, info: &MaskingInfo) {
        self.ui.stack.push(MaskEntry { info: *info, record: 0 });
        self.set_masking_info(info, true);
        let last = self.ui.stack.len() - 1;
        self.ui.stack[last].record = self.ui.current_record;
    }

    /// `IRenderer.PopMaskingInfo`. Panics when no mask is pushed (the framework asserts).
    pub fn pop_masking(&mut self) {
        assert!(!self.ui.stack.is_empty(), "pop_masking without a push_masking");
        self.ui.stack.pop();
        // framework: Renderer.setMaskingInfo(maskingStack.Peek(), isPushing: false, ...): nothing happens when the
        // current info already equals the one below; else the scissor goes back. The record of the entry that becomes
        // current again carries the scissor it was made with.
        let (peek, record) = match self.ui.stack.last() {
            Some(e) => (Some(e.info), e.record),
            None => (None, 0),
        };
        if self.ui.current != peek {
            self.ui.scissors.pop();
            self.ui.current = peek;
            self.ui.current_record = record;
        }
    }

    /// lazer: osu.Framework/Graphics/Rendering/Renderer.cs Renderer.setMaskingInfo, pushing (the viewport scale is 1,
    /// the scissor offset zero, and nothing is batched by state here, so no flush).
    ///
    /// `overwrite_scissor` is `PushMaskingInfo(info, overwritePreviousScissor: true)`: the scissor is the info's own box, not its
    /// intersection with the enclosing ones.
    fn set_masking_info(&mut self, info: &MaskingInfo, overwrite_scissor: bool) {
        if self.ui.current.as_ref() == Some(info) {
            return;
        }
        let a = info.screen_space_aabb;
        let actual = [a[0], a[1], a[0] + a[2], a[1] + a[3]];
        let top = self.ui.scissors.last().copied().unwrap_or(ROOT_SCISSOR);
        let scissor = if overwrite_scissor { actual } else { intersect(top, actual) };
        self.ui.scissors.push(scissor);
        // The stack was pushed before this call, so masking is active when it is not empty.
        self.ui.masks.push(mask_record(info, scissor, !self.ui.stack.is_empty()));
        self.ui.current = Some(*info);
        // Record 0 is the root; the scene's records follow.
        self.ui.current_record = self.ui.masks.len() as u32;
    }

    /// The masking and edge-effect part of `CompositeDrawableDrawNode.Draw` for a masking composite: the edge effect is
    /// drawn first (with the composite's own mask not yet pushed), then the mask is pushed for the children. Pair with
    /// [`Scene::composite_masking_end`] after the children.
    ///
    /// lazer: osu.Framework/Graphics/Containers/CompositeDrawable.DrawNode.cs CompositeDrawableDrawNode.ApplyState, drawEdgeEffect, Draw
    pub fn composite_masking_begin(&mut self, c: &CompositeMasking) {
        // ApplyState
        let scale = extract_scale(&c.matrix_inverse);
        let blend_range = c.masking_smoothness * (scale[0] + scale[1]) / 2.0;
        let effective_corner_radius = c.corner_radius * 0.8 * c.corner_exponent / 2.0 + 0.2 * c.corner_radius;
        let r = c.draw_rectangle;
        // DrawRectangle.Normalize()
        let normalised = [r[0].min(r[0] + r[2]), r[1].min(r[1] + r[3]), r[2].abs(), r[3].abs()];
        let info = MaskingInfo {
            screen_space_aabb: c.screen_space_aabb,
            masking_rect: normalised,
            to_masking_space: c.matrix_inverse,
            corner_radius: effective_corner_radius,
            corner_exponent: c.corner_exponent,
            border_thickness: c.border_thickness,
            border_colour: c.border_colour,
            blend_range,
            alpha_exponent: 1.0,
            ..Default::default()
        };

        // drawEdgeEffect
        let e = &c.edge_effect;
        if e.kind != EdgeEffectKind::None && e.radius > 0.0 && e.colour[3] > 0.0 {
            // effectRect = MaskingRect.Inflate(radius).Offset(offset)
            let rect = [
                info.masking_rect[0] - e.radius + e.offset[0],
                info.masking_rect[1] - e.radius + e.offset[1],
                info.masking_rect[2] + 2.0 * e.radius,
                info.masking_rect[3] + 2.0 * e.radius,
            ];
            // Quad.FromRectangle(effectRect) * DrawInfo.Matrix
            let p = |x: f32, y: f32| transform(&c.matrix, [x, y]);
            let (tl, tr, bl, br) = (p(rect[0], rect[1]), p(rect[0] + rect[2], rect[1]), p(rect[0], rect[1] + rect[3]), p(rect[0] + rect[2], rect[1] + rect[3]));
            let quad = Corners { tl, tr, bl, br };
            let edge_info = MaskingInfo {
                screen_space_aabb: quad_aabb(&[tl, tr, br, bl]),
                masking_rect: rect,
                corner_radius: info.corner_radius + e.radius + e.roundness,
                border_thickness: 0.0,
                // HACK in the framework: the blend range carries the radius, which gives the linear alpha gradient along it.
                blend_range: e.radius,
                alpha_exponent: 2.0,
                edge_offset: e.offset,
                hollow: e.hollow,
                hollow_corner_radius: info.corner_radius + e.radius,
                ..info
            };
            self.push_masking(&edge_info);
            let mut colour = Corners::splat(e.colour);
            colour.tl[3] *= c.draw_colour.tl[3];
            colour.bl[3] *= c.draw_colour.bl[3];
            colour.tr[3] *= c.draw_colour.tr[3];
            colour.br[3] *= c.draw_colour.br[3];
            let mut q = UiQuad::new(UiTexture::White, quad, colour);
            q.blend = if e.kind == EdgeEffectKind::Glow { Blend::Additive } else { Blend::Alpha };
            // The original masking blend range rides in the vertex blend range.
            q.blend_range_override = Some([info.blend_range, info.blend_range]);
            self.ui_quad(&q);
            self.pop_masking();
        }

        // Draw: the border colour of the children's mask is multiplied with the draw colour.
        let mut info = info;
        if info.border_thickness > 0.0 {
            info.border_colour = Corners {
                tl: srgb_mul(info.border_colour.tl, c.draw_colour.tl),
                bl: srgb_mul(info.border_colour.bl, c.draw_colour.bl),
                tr: srgb_mul(info.border_colour.tr, c.draw_colour.tr),
                br: srgb_mul(info.border_colour.br, c.draw_colour.br),
            };
        }
        self.push_masking(&info);
    }

    /// `SpriteTextDrawNode.Draw`: every glyph of a run as a quad with the run's colour (and, first, the same quad moved
    /// by the shadow offset with the shadow's colour). The caller computes what `SpriteTextDrawNode` computes from the
    /// drawable (the quads: `ToScreenSpace(character.DrawRectangle.Inflate(inflation))`, the inflation percentages) and the
    /// final shadow colour (`DrawColourInfo.Colour.ApplyChild(shadowColour.MultiplyAlpha(shadowAlpha))`, with
    /// `shadowAlpha = pow(max(avg.r, avg.g, avg.b), 2)`); this call draws them in the framework's order.
    ///
    /// lazer: osu.Framework/Graphics/Sprites/SpriteText.DrawNode.cs SpriteTextDrawNode.Draw
    pub fn ui_sprite_text(&mut self, parts: &[SpriteTextPart], colour: Corners<Color>, shadow: Option<(Corners<Color>, [f32; 2])>, blend: Blend) {
        for p in parts {
            if let Some((shadow_colour, off)) = shadow {
                let q = p.quad;
                let moved = |v: [f32; 2]| [v[0] + off[0], v[1] + off[1]];
                let mut s = UiQuad::new(UiTexture::Image(p.texture), Corners { tl: moved(q.tl), tr: moved(q.tr), bl: moved(q.bl), br: moved(q.br) }, shadow_colour);
                s.inflation_percentage = p.inflation_percentage;
                s.blend = blend;
                self.ui_quad(&s);
            }
            let mut g = UiQuad::new(UiTexture::Image(p.texture), p.quad, colour);
            g.inflation_percentage = p.inflation_percentage;
            g.blend = blend;
            self.ui_quad(&g);
        }
    }

    /// Pops the mask [`Scene::composite_masking_begin`] pushed (after the composite's children).
    pub fn composite_masking_end(&mut self) {
        self.pop_masking();
    }
}
