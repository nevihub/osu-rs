//! CPU side of a frame: turns a `Scene` into instance lists and draw batches. No GPU calls except
//! glyph uploads into the atlas. All buffers are reused between frames.

use crate::layout::Layout;
use crate::scene::{Align, Cmd, Color, Gradient, Kind, Scene, ShapeCmd, SliderId};
use crate::ui::{MaskRecord, UiCmd, UiTexture, Wrap};
use crate::slider::{MeshArena, SliderInst};
use crate::text::TextAtlas;
use crate::registry::font_data;
use crate::{FontId, RenderError};
use bytemuck::{Pod, Zeroable};

/// Anti-aliasing margin around every quad, in screen pixels.
pub(crate) const AA_MARGIN: f32 = 1.5;
/// Sprite ids from this number up are pictures in image pages (`Renderer::add_image`), below it sprites of the
/// glyph atlas (`Renderer::add_sprite`). Kept small enough for an `f32` to hold it exactly.
pub(crate) const IMAGE_BASE: u32 = 1 << 20;
// The pages one bind group shows are sized by the device at renderer creation (`Renderer::assemble`): the UI set holds
// as many atlas pages as the sampled-texture budget split between the two bind-group systems allows (at most 32 UI
// pages and 31 shape pages; 8 and 7 on a device whose limit is the downlevel 16). A shape or quad picks its texture by slot, so
// shapes of up to this many pages are one draw call and one bind-group run.

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct ShapeInst {
    pub pos: [f32; 2],
    pub half: [f32; 2],
    pub color: [f32; 4],
    pub color2: [f32; 4],
    /// kind, then three kind-specific numbers.
    pub params: [f32; 4],
    /// Three kind-specific numbers, then 1.0 for additive blending.
    pub aux: [f32; 4],
    /// cos, sin of the rotation, screen pixels per space unit, unused.
    pub rot: [f32; 4],
}

/// One `DrawQuad` call of the UI path (see `ui.wgsl`): corners, colours and texture coordinates as the framework's vertices
/// carry them (116 bytes: 4x Unorm16x4 colours and a packed `ids` word).
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct SpriteRunInst {
    pub pos: [f32; 2],
    pub scale: [f32; 2],
    pub fade: f32,
    pub hdr_idx: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct UiInst {
    /// Bottom left, bottom right; top right, top left (window pixels).
    pub pa: [f32; 4],
    pub pb: [f32; 4],
    /// Vertex colours packed as Unorm16x4: bottom left, bottom right, top right, top left.
    pub colours: [[u32; 2]; 4],
    /// Left, top, right, bottom of the (inflated) texture coordinates in page units.
    pub coord: [f32; 4],
    /// Left, top, right, bottom of the texture rectangle in page units.
    pub tex_rect: [f32; 4],
    /// Blend range x, y; the triangle border's thickness and texel size (or shader block index).
    pub misc: [f32; 4],
    /// Packed: bits 0..16 mask index, bits 20..22 wrap S, bits 22..24 wrap T, bits 24..31 shader flags.
    /// Bits 16..20 are unused (the page slot is its own attribute now, so a set can hold more than fifteen pages).
    pub ids: u32,
    /// Page slot in the set's bind group (`FrameBuilder::ui_pages_per_set`: the white pixel; a picture has its own set).
    pub slot: u32,
}

#[inline]
#[allow(clippy::manual_clamp)]
fn u16_norm(x: f32, unit: f32) -> u32 {
    // min/max avoids f32::clamp's NaN branch; cast via i32 avoids saturating u32 float-to-int checks.
    ((x.max(0.0) * unit).min(65535.0) + 0.5) as i32 as u32
}

// lazer: RendererExtensions.DrawQuad multiplies floating-point tints by
// the sampled texel before clamping. Keep headroom for bright combo colours
// while preserving every 8-bit colour exactly (128 steps per code point).
const RGB_UNIT: f32 = 128.0 * 255.0;

#[inline]
fn pack_unorm16x4(c: [f32; 4]) -> [u32; 2] {
    [u16_norm(c[0], RGB_UNIT) | (u16_norm(c[1], RGB_UNIT) << 16), u16_norm(c[2], RGB_UNIT) | (u16_norm(c[3], 65535.0) << 16)]
}

#[inline]
fn pack_colours(c: [[f32; 4]; 4]) -> [[u32; 2]; 4] {
    let c0 = pack_unorm16x4(c[0]);
    if c[0] == c[1] && c[0] == c[2] && c[0] == c[3] {
        [c0; 4]
    } else {
        [c0, pack_unorm16x4(c[1]), pack_unorm16x4(c[2]), pack_unorm16x4(c[3])]
    }
}

/// The pass a UI quad is drawn in (`ui.wgsl` `PassParams`): the window, or a buffered container's frame buffer.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub(crate) struct PassParams {
    /// the window position of the target's top-left corner
    pub origin: [f32; 2],
    /// target pixels per window pixel
    pub scale: [f32; 2],
    /// the target's size in pixels
    pub size: [f32; 2],
    pub pad: [f32; 2],
}

/// Dynamic-offset stride of `PassParams` slots.
pub(crate) const PASS_STRIDE: u64 = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EffectKind {
    Blur,
    Grayscale,
}

/// `effects.wgsl` `Params`. The blur taps' Gaussian weights are precomputed into `weights` (100 taps packed in
/// 25 `vec4`s) so the fragment stage never evaluates `exp()` per tap per pixel; `taps` is how many of them the
/// radius reaches, `center` the middle tap's weight and `total` the sum the shader divides by. One slot is
/// `buffered::PARAM_STRIDE` bytes apart on the GPU.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct EffectParams {
    pub tex_size: [f32; 2],
    pub radius: i32,
    pub taps: i32,
    pub sigma: f32,
    pub center: f32,
    pub direction: [f32; 2],
    pub strength: f32,
    pub total: f32,
    // Padding to the `weights` array's WGSL offset (a `vec4` aligns to 16 there, to 4 in Rust).
    pub _pad: [f32; 2],
    pub weights: [[f32; 4]; 25],
}

const _: () = assert!(std::mem::size_of::<EffectParams>() == 448, "effects.wgsl Params layout");

/// The blur weights of `radius`/`sigma` as `sh_Blur.fs` computes them: the centre tap, then one weight per
/// `k = 2, 4, ..` (at `x = k - 0.5`), stopping at the first `k >= radius` (at most 100 taps), and their total.
/// framework: sh_Blur.fs computeGauss (INV_SQRT_2PI redefined to 0.39894).
fn blur_weights(radius: i32, sigma: f32) -> (f32, f32, i32, [[f32; 4]; 25]) {
    let gauss = |x: f32| 0.39894 * (-0.5 * x * x / (sigma * sigma)).exp() / sigma;
    let center = gauss(0.0);
    let mut total = center;
    let taps = if radius <= 0 { 0 } else { ((radius + 1) / 2).min(100) };
    let mut weights = [[0.0; 4]; 25];
    for t in 0..taps {
        let factor = gauss(1.5 + 2.0 * t as f32) * 2.0;
        total += 2.0 * factor;
        weights[(t / 4) as usize][(t % 4) as usize] = factor;
    }
    (center, total, taps, weights)
}

/// Batches of the UI atlas sets are numbered from 0; from this number up a batch draws the frame buffer `set - FB_SET_BASE`
/// (`region * 3 + which`).
pub(crate) const FB_SET_BASE: u32 = 1 << 24;
/// From this number up a batch draws the picture `set - PICTURE_SET_BASE` (`Renderer::create_picture`).
pub(crate) const PICTURE_SET_BASE: u32 = 1 << 25;

/// One buffered container of the frame, as the builder lays it out.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Region {
    /// `BufferedBegin::background`: what the main buffer is cleared to.
    pub background: Color,
    pub id: u64,
    /// The buffers' size in pixels.
    pub size: [u32; 2],
    /// What the contents are: equal versions draw the same buffer. A container that is not cached always differs.
    pub version: u64,
    pub cached: bool,
    /// Index into `FrameBuilder::batches` of the end marker.
    pub end_batch: usize,
    /// Pass parameter slot (`passes[slot]`).
    pub slot: u32,
    /// This container's effect passes: `effects[effect_first..effect_first + effect_count]`.
    pub effect_first: u32,
    pub effect_count: u32,
    /// Which of the three textures the frame draws.
    pub needs: [bool; 3],
    /// The buffers its blits read: all a container needs while nothing in it changes.
    pub shown: [bool; 3],
}

/// One effect pass in the order of drawing.
#[derive(Clone, Copy, Debug)]
pub(crate) struct EffectRec {
    pub kind: EffectKind,
    pub params: EffectParams,
}

/// Where a picture of the UI atlas sits: its page and its rectangle in page units.
#[derive(Clone, Copy, Debug)]
pub(crate) struct UiRect {
    pub page: u32,
    /// Left, top, right, bottom in 0..1 of the page.
    pub rect: [f32; 4],
    /// Width and height in pixels.
    pub size: [u32; 2],
    /// Width and height in texels of the page's texture, the top left part of the page (`UiPage::size`). `rect` stays in page
    /// units; a picture with a texture of its own has the whole page here, and its `rect` is the whole texture.
    pub page_px: [u32; 2],
}

#[derive(Clone, Copy)]
pub(crate) enum Batch {
    /// Shape instances `first..first + count`, drawn with bind group `set` (the glyph atlas and image pages
    /// `set * shape_pages_per_set + 1 ..`).
    Shapes { first: u32, count: u32, set: u32, clip_arc: bool },
    /// Sliders `slider_draws[first..first + count]` whose bounding boxes do not overlap: the depth pre-pass of all
    /// of them, then the colour pass of all of them. Nothing is shared between them, so this looks the same as
    /// drawing them one after the other.
    Sliders { first: u32, count: u32 },
    /// UI quads `ui[first..first + count]`, all in UI atlas set `set` and one blend mode.
    Ui { first: u32, count: u32, set: u32, blend_mode: u8 },
    /// Compact 24-byte sprite run instances `sprite_runs[first..first + count]` (CursorTrail), in UI atlas set `set`.
    SpriteRun { first: u32, count: u32, set: u32, additive: bool },
    /// The start (`begin`) or the end of a buffered container's content, `regions[region]`.
    Region { region: u32, begin: bool },
}

/// One slider body: `ranges` are index ranges `(first, count)` into the mesh arena, drawn with `base_vertex`;
/// a count of 0 is unused.
#[derive(Clone, Copy)]
pub(crate) struct SliderDraw {
    pub inst: u32,
    pub base_vertex: i32,
    pub ranges: [(u32, u32); 2],
}

/// Most sliders in one group; the overlap test is quadratic.
const GROUP_MAX: usize = 32;

/// Where a picture of an image page sits: `x`, `y` is its top-left texel inside the page (the replicated
/// border pixel is outside it).
#[derive(Clone, Copy)]
pub(crate) struct ImageRect {
    pub page: u32,
    /// Width and height of the page in texels.
    /// The texture's width and height, which are what a texel position is divided by (a power of two for a page that grows, so
    /// the quotient is exact and does not depend on how much of the page is allocated).
    pub page_w: f32,
    pub page_h: f32,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// The share of the window a run of nomask quads may cover and still be drawn by the plain shader (see `push_ui_inner`).
const SMALL_RUN: f32 = 1.0 / 16.0;

pub(crate) struct FrameBuilder {
    pub layout: Layout,
    pub atlas: TextAtlas,
    pub arena: MeshArena,
    pub shapes: Vec<ShapeInst>,
    pub ui: Vec<UiInst>,
    pub sprite_runs: Vec<SpriteRunInst>,
    /// The mask table of the frame: for each scene the root mask (its window), the scene's masks and its shader blocks.
    pub masks: Vec<MaskRecord>,
    /// Per mask record: whether it carries a border colour (rebuilt with `masks` in `build_masks`, so the
    /// per-quad invisible check does not rescan the border colours every quad).
    mask_borders: Vec<bool>,
    /// The buffered containers of the frame, the effect passes of all of them, and the pass parameter slots (0 is the window).
    pub regions: Vec<Region>,
    pub effects: Vec<EffectRec>,
    pub passes: Vec<PassParams>,
    /// Open regions: (index into `regions`, index of the first UI instance of its content, whether another container was seen inside).
    region_stack: Vec<(u32, usize, bool)>,
    /// `(picture, version)` of the pictures the frame's quads draw, in order, and where each open region's part starts
    pic_log: Vec<(u32, u32)>,
    pic_stack: Vec<usize>,
    /// the version of each picture (`Renderer::update_picture` makes it a new one): a cached container redraws when it changes
    pub picture_versions: Vec<u32>,
    /// Where the scene being built starts in `masks` (its root mask), its first shader block, and its first region in `regions`.
    mask_base: u32,
    shader_base: u32,
    region_base: u32,
    /// Where each registered UI picture the renderer holds sits (`None`: not uploaded).
    pub ui_rects: Vec<Option<UiRect>>,
    pub window: [f32; 2],
    /// Where the window pass's viewport starts on the surface (`Scene::view`).
    pub view_origin: [f32; 2],
    /// Whether the main pass target has opaque alpha (bg[3] >= 1.0), allowing Mixture and Additive to share one premultiplied pipeline.
    pub opaque_main_target: bool,
    /// Allow Mixture and Additive UI quads to share the shader's premultiplied path.
    pub allow_premul: bool,
    ui_run_start: usize,
    ui_run_set: u32,
    ui_run_add: u8,
    /// Pixels the open run's quads cover (see [`SMALL_RUN`]).
    ui_run_px: f32,
    pub sliders: Vec<SliderInst>,
    pub batches: Vec<Batch>,
    pub slider_draws: Vec<SliderDraw>,
    /// Bounding boxes (playfield units) of the sliders in the open group, which starts at `group_start`.
    group_bounds: Vec<[f32; 4]>,
    group_start: usize,
    pub frame: u64,
    /// Pictures of the image pages; `page` counts from 1 (0 is the glyph atlas).
    pub images: Vec<ImageRect>,
    slider_index: u32,
    slab: f32,
    run_start: usize,
    run_set: u32,
    /// Slider meshes are dropped (least recently used first) only when the arena passes this many bytes.
    pub mesh_budget: usize,
    /// Pages one UI bind group shows; the white pixel's slot. Sized by the device (see the module note on page sets).
    pub ui_pages_per_set: u32,
    /// Image pages one shape bind group shows (besides the glyph atlas in slot 0).
    pub shape_pages_per_set: u32,
    /// Atlas sprite index of every registered picture the renderer has uploaded (`u32::MAX`: not yet).
    pub lazy: Vec<u32>,
    /// Glyphs of the line being laid out (reused).
    line_glyphs: Vec<crate::text::Glyph>,
    /// Glyphs of the stable-style line being laid out, with their pen positions (reused).
    stable_glyphs: Vec<(crate::text::Glyph, f32)>,
}

impl FrameBuilder {
    pub fn new(layout: Layout, atlas: TextAtlas, ui_pages_per_set: u32, shape_pages_per_set: u32, allow_premul: bool) -> Self {
        Self {
            layout,
            atlas,
            arena: MeshArena::default(),
            // Capacities for a dense gameplay frame, reserved once here so the steady state (and a denser
            // moment than the first second) grows nothing on the frame path.
            shapes: Vec::with_capacity(2048),
            ui: Vec::with_capacity(2048),
            sprite_runs: Vec::with_capacity(256),
            masks: Vec::with_capacity(64),
            mask_borders: Vec::with_capacity(64),
            regions: Vec::with_capacity(8),
            effects: Vec::with_capacity(16),
            passes: Vec::with_capacity(8),
            region_stack: Vec::with_capacity(8),
            pic_log: Vec::with_capacity(64),
            pic_stack: Vec::with_capacity(8),
            picture_versions: Vec::with_capacity(32),
            mask_base: 0,
            shader_base: 0,
            region_base: 0,
            ui_rects: Vec::with_capacity(512),
            window: [1.0, 1.0],
            view_origin: [0.0; 2],
            opaque_main_target: false,
            allow_premul,
            ui_run_start: 0,
            ui_run_set: 0,
            ui_run_add: 0,
            ui_run_px: 0.0,
            sliders: Vec::with_capacity(64),
            batches: Vec::with_capacity(128),
            slider_draws: Vec::with_capacity(64),
            group_bounds: Vec::with_capacity(32),
            group_start: 0,
            frame: 0,
            images: Vec::with_capacity(64),
            slider_index: 0,
            slab: 1.0,
            run_start: 0,
            run_set: 0,
            mesh_budget: 64 << 20,
            ui_pages_per_set: ui_pages_per_set.max(1),
            shape_pages_per_set: shape_pages_per_set.max(1),
            lazy: Vec::with_capacity(256),
            line_glyphs: Vec::with_capacity(64),
            stable_glyphs: Vec::with_capacity(64),
        }
    }

    /// Atlas page and uv rectangle `[u0, v0, u1, v1]` of part `src = [x, y, w, h]` (picture pixels) of a sprite.
    fn sprite_uv(&self, index: u32, src: [f32; 4]) -> Option<(u32, [f32; 4])> {
        if index < IMAGE_BASE {
            return self.atlas.sprite_uv(index, src).map(|uv| (0, uv));
        }
        let r = self.images.get((index - IMAGE_BASE) as usize).filter(|r| r.w != 0)?;
        let (x, y) = (r.x as f32 + src[0].clamp(0.0, r.w as f32), r.y as f32 + src[1].clamp(0.0, r.h as f32));
        let (x1, y1) = ((x + src[2]).min((r.x + r.w) as f32), (y + src[3]).min((r.y + r.h) as f32));
        Some((r.page, [x / r.page_w, y / r.page_h, x1 / r.page_w, y1 / r.page_h]))
    }

    /// Size in pixels of a sprite of either kind.
    pub fn sprite_size(&self, index: u32) -> Option<[u32; 2]> {
        if index < IMAGE_BASE {
            return self.atlas.sprite_size(index);
        }
        self.images.get((index - IMAGE_BASE) as usize).filter(|r| r.w != 0).map(|r| [r.w, r.h])
    }

    /// Ends the run of shapes that started at `run_start` as one batch.
    fn flush(&mut self) {
        self.flush_shapes(false);
    }

    fn flush_shapes(&mut self, clip_arc: bool) {
        if self.shapes.len() > self.run_start {
            self.close_group();
            self.batches.push(Batch::Shapes {
                first: self.run_start as u32,
                count: (self.shapes.len() - self.run_start) as u32,
                set: self.run_set,
                clip_arc,
            });
        }
        self.run_start = self.shapes.len();
    }

    /// Ends the open slider group, if any, as one batch.
    fn close_group(&mut self) {
        if self.slider_draws.len() > self.group_start {
            self.batches.push(Batch::Sliders {
                first: self.group_start as u32,
                count: (self.slider_draws.len() - self.group_start) as u32,
            });
        }
        self.group_start = self.slider_draws.len();
        self.group_bounds.clear();
    }

    /// The next shapes need bind group `set`: start a new batch when that differs from the current one.
    fn use_set(&mut self, set: u32) {
        if set != self.run_set {
            self.flush();
            self.run_set = set;
        }
    }

    /// Starts a frame of `scenes`: empties the frame's lists. Then, per render target, [`begin_target`](Self::begin_target) and an
    /// [`append`](Self::append) for each scene drawn into it.
    pub fn begin_frame<'a>(&mut self, scenes: impl Iterator<Item = &'a Scene>, queue: &wgpu::Queue) {
        self.frame += 1;
        self.shapes.clear();
        self.ui.clear();
        self.sprite_runs.clear();
        self.sliders.clear();
        self.batches.clear();
        self.slider_draws.clear();
        self.masks.clear();
        self.mask_borders.clear();
        self.regions.clear();
        self.effects.clear();
        self.passes.clear();
        self.pic_log.clear();
        if self.atlas.full {
            self.atlas.reset();
        }
        // Glyphs need the whole atlas texture: make it so before any sprite uv of this frame is divided by its height.
        if !self.atlas.is_full_height() && scenes.flat_map(|s| &s.cmds).any(|c| matches!(c, Cmd::Text { .. } | Cmd::Stable { .. })) {
            self.atlas.ensure_full_height(queue);
        }
        // Keep what the previous frame drew: callers may draw it by id alone.
        self.arena.evict_over_budget(self.frame - 1, self.mesh_budget);
    }

    /// The next scenes share one render target, and so one depth range for their `sliders` slider bodies.
    pub fn begin_target(&mut self, sliders: u32) {
        self.slider_index = 0;
        self.slab = 1.0 / sliders.max(1) as f32;
    }

    /// Adds a scene, laid out by `layout`, `window` and `view_origin`. Returns its batches and its window's slot in `passes`.
    pub fn append(&mut self, scene: &Scene, queue: &wgpu::Queue) -> Result<(std::ops::Range<usize>, u32), RenderError> {
        self.ui_run_start = self.ui.len();
        self.ui_run_set = 0;
        self.ui_run_add = 0;
        self.ui_run_px = 0.0;
        self.group_bounds.clear();
        self.group_start = self.slider_draws.len();
        self.run_start = self.shapes.len();
        self.run_set = 0;
        self.region_stack.clear();
        self.pic_stack.clear();
        self.region_base = self.regions.len() as u32;
        let first = self.batches.len();
        let slot = self.passes.len() as u32;
        self.passes.push(PassParams { origin: [0.0; 2], scale: [1.0; 2], size: self.window, pad: self.view_origin });
        if scene.ui.quads > 0 {
            self.build_masks(scene);
        }
        for cmd in &scene.cmds {
            match *cmd {
                Cmd::BufferBegin(i) => {
                    self.flush_ui();
                    self.flush();
                    self.close_group();
                    self.begin_region(scene, i);
                }
                Cmd::BufferEnd => {
                    self.flush_ui();
                    self.flush();
                    self.close_group();
                    self.end_region();
                }
                Cmd::Ui(ref u) => {
                    self.flush();
                    self.close_group();
                    self.push_ui(u);
                }
                Cmd::UiRun(i) => {
                    self.flush();
                    self.close_group();
                    self.push_run(scene, i);
                }
                Cmd::Slider { .. } | Cmd::Shape(_) | Cmd::Stable { .. } | Cmd::Text { .. } if !self.region_stack.is_empty() => {
                    todo!("osu-render: shapes, text and slider bodies of the older Scene API inside a buffered container (only UI quads are drawn into frame buffers)")
                }
                Cmd::Slider { id, pts, pts_len, radius, border, body, alpha, border_frac, start, end, grad } => {
                    self.flush_ui();
                    self.flush();
                    let pts = &scene.points[pts as usize..(pts + pts_len) as usize];
                    self.push_slider(id, pts, radius, border, body, alpha, border_frac, start, end, grad)?;
                    self.run_start = self.shapes.len();
                }
                other => {
                    self.flush_ui();
                    self.push_shapes(other, scene, queue)
                }
            }
        }
        self.flush_ui();
        self.flush();
        self.close_group();
        Ok((first..self.batches.len(), slot))
    }

    #[allow(clippy::too_many_arguments)]
    fn push_slider(
        &mut self,
        id: SliderId,
        pts: &[[f32; 2]],
        radius: f32,
        border: Color,
        body: Color,
        alpha: f32,
        border_frac: f32,
        start: f32,
        end: f32,
        grad: Option<Gradient>,
    ) -> Result<(), RenderError> {
        // One map lookup on the steady path (the mesh is already tessellated); the miss path hashes twice.
        let e = match self.arena.entries.get_mut(&id.0) {
            Some(e) => e,
            None => {
                if pts.is_empty() {
                    return Err(RenderError::UnknownSlider(id.0));
                }
                self.arena.insert(id.0, pts, self.frame);
                self.arena.entries.get_mut(&id.0).expect("just inserted")
            }
        };
        e.last_used = self.frame;
        // lazer: Path.DrawNode.drawSegment and sh_CircularProgressUtils.dstToLine
        // still draw the circular end when a snaking path shrinks to one point.
        // The geometry is shared by Argon and legacy skins, even without a colour ramp.
        let point = end == start && grad.is_some_and(|g| g.lazer_edge);
        if alpha <= 0.0 || e.pts.is_empty() || (end <= start && !point) {
            return Ok(());
        }
        let len = e.total_len();
        let (s0, s1) = (start.clamp(0.0, 1.0) * len, end.clamp(0.0, 1.0) * len);
        let arc0 = if start <= 0.0 { -1e30 } else { s0 };
        let arc1 = if end >= 1.0 { 1e30 } else { s1 };
        let (i0, i1) = e.index_range(arc0, arc1, radius);
        if i0 >= i1 {
            return Ok(());
        }
        let (head, tail) = (e.point_at(s1), e.point_at(s0));
        let k = self.slider_index;
        self.slider_index += 1;
        let base = 1.0 - (k + 1) as f32 * self.slab;
        let inst = self.sliders.len() as u32;
        self.sliders.push(SliderInst {
            color: [border[0], border[1], border[2], border[3] * alpha],
            body: [body[0], body[1], body[2], body[3] * alpha],
            head,
            tail,
            arcs: [arc0, arc1],
            misc: [radius, base, self.slab * 0.99, border_frac],
            inner: grad.map_or([0.0; 4], |g| [g.inner[0], g.inner[1], g.inner[2], g.inner[3] * alpha]),
            // ramp.w: 1 radial ramp, 2 lazer's path texture edge, 3 both
            ramp: grad.map_or([0.0; 4], |g| [g.shadow, g.border, g.shadow_alpha * alpha, g.legacy as u8 as f32 + 2.0 * g.lazer_edge as u8 as f32]),
        });
        let snaking = start > 0.0 || end < 1.0;
        let ranges = e.draw_ranges((i0, i1), snaking).map(|(a, b)| (e.istart + a, b - a));
        let base_vertex = e.vstart as i32;
        // The body reaches `radius` plus the anti-aliasing margin around the path; 3 px is generous.
        let m = radius + 3.0 / self.layout.scale;
        let b = [e.bounds[0] - m, e.bounds[1] - m, e.bounds[2] + m, e.bounds[3] + m];
        let apart = |o: &[f32; 4]| b[2] < o[0] || o[2] < b[0] || b[3] < o[1] || o[3] < b[1];
        if self.group_bounds.len() >= GROUP_MAX || !self.group_bounds.iter().all(apart) {
            self.close_group();
        }
        self.group_bounds.push(b);
        self.slider_draws.push(SliderDraw { inst, base_vertex, ranges });
        Ok(())
    }

    /// framework: BufferedDrawNode.Draw (`RequiresRedraw` and the effect buffers): lays out the container's frame buffers and the
    /// pass its content is drawn in. Everything drawn until `end_region` goes into the frame buffer.
    fn begin_region(&mut self, scene: &Scene, scene_index: u32) {
        let b = &scene.buffered[scene_index as usize];
        let size = crate::frame_buffer_size([b.rect[2], b.rect[3]], b.frame_buffer_scale);
        let region = self.regions.len() as u32;
        // `PushOrtho(screenSpaceDrawRectangle)` over a viewport of the buffer's size
        let slot = self.passes.len() as u32;
        self.passes.push(PassParams {
            origin: [b.rect[0], b.rect[1]],
            scale: [size[0] as f32 / b.rect[2].max(f32::MIN_POSITIVE), size[1] as f32 / b.rect[3].max(f32::MIN_POSITIVE)],
            size: [size[0] as f32, size[1] as f32],
            pad: [0.0; 2],
        });
        // the effect passes read the buffer before and write the next: effect buffers are cycled
        let effect_first = self.effects.len() as u32;
        let mut count = 0u32;
        for p in b.passes() {
            let rad = p.rotation.to_radians();
            let (center, total, taps, weights) = if p.kind == EffectKind::Blur {
                blur_weights(p.radius, p.sigma)
            } else {
                (0.0, 0.0, 0, [[0.0; 4]; 25])
            };
            self.effects.push(EffectRec {
                kind: p.kind,
                params: EffectParams {
                    tex_size: [size[0] as f32, size[1] as f32],
                    radius: p.radius,
                    taps,
                    sigma: p.sigma,
                    center,
                    direction: [rad.cos(), rad.sin()],
                    strength: p.strength,
                    total,
                    _pad: [0.0; 2],
                    weights,
                },
            });
            count += 1;
        }
        let needs = [true, count >= 1, count >= 2];
        let shown = [0, 1, 2].map(|k| k == b.effect_buffer() || k == 0 && b.draw_original);
        if let Some(outer) = self.region_stack.last_mut() {
            outer.2 = true;
        }
        self.regions.push(Region {
            background: b.background,
            id: b.id,
            size,
            version: 0,
            cached: b.cached,
            end_batch: 0,
            slot,
            effect_first,
            effect_count: count,
            needs,
            shown,
        });
        self.batches.push(Batch::Region { region, begin: true });
        self.region_stack.push((region, self.ui.len(), false));
        self.pic_stack.push(self.pic_log.len());
        self.ui_run_start = self.ui.len();
    }

    fn end_region(&mut self) {
        let (region, start, nested) = self.region_stack.pop().expect("a region is open");
        let pic_start = self.pic_stack.pop().unwrap_or(0);
        let end_batch = self.batches.len();
        self.batches.push(Batch::Region { region, begin: false });
        self.ui_run_start = self.ui.len();
        let r = self.regions[region as usize];
        // an uncached container (and one that holds another) draws every frame
        let version = if r.cached && !nested {
            self.region_version(region, start, pic_start)
        } else {
            self.frame.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ u64::from(region) ^ 0xD1B5_4A32_D192_ED03
        };
        self.regions[region as usize].version = version;
        self.regions[region as usize].end_batch = end_batch;
    }

    /// What a cached container's buffers hold, as a number: its effect settings and everything its content draws, relative to
    /// the container's top-left corner (so that moving the container is not a change).
    fn region_version(&self, region: u32, start: usize, pic_start: usize) -> u64 {
        // Adjacent quads often share a mask. Reuse its container-relative digest only within this call.
        let mut last_mask = None;
        struct Fnv(u64);
        impl Fnv {
            // One multiply per word, not per byte: this runs over every quad of every cached container
            // every frame just to answer "unchanged?", and the version is only ever compared for equality
            // within this renderer's lifetime, so a word-wise fold answers the same question.
            fn word(&mut self, w: u32) {
                self.0 = (self.0 ^ u64::from(w)).wrapping_mul(0x0100_0000_01b3);
            }
            fn f(&mut self, v: f32) {
                self.word(v.to_bits());
            }
            fn fs(&mut self, v: &[f32]) {
                for x in v {
                    self.f(*x);
                }
            }
        }
        let r = &self.regions[region as usize];
        let pass = self.passes[r.slot as usize];
        let (ox, oy) = (pass.origin[0], pass.origin[1]);
        let mut h = Fnv(0xcbf2_9ce4_8422_2325);
        h.word(r.size[0]);
        h.word(r.size[1]);
        h.fs(&pass.scale);
        for e in &self.effects[r.effect_first as usize..(r.effect_first + r.effect_count) as usize] {
            h.fs(bytemuck::cast_slice(std::slice::from_ref(&e.params)));
        }
        h.fs(&r.background);
        // the masks of the content, made relative to the corner: a masking position is `[x y 1] * M`, so the translation row
        // becomes `row2 + ox * row0 + oy * row1`. One digest per run of quads sharing a mask: the
        // same 45 words, folded from the same seed, then folded into `h` as a single word.
        let mask_digest = |m: &MaskRecord| -> u64 {
            let mut d = Fnv(0xcbf2_9ce4_8422_2325);
            for c in 0..3 {
                let t = m.rows[2][c] + ox * m.rows[0][c] + oy * m.rows[1][c];
                d.f(m.rows[0][c]);
                d.f(m.rows[1][c]);
                d.f(t);
            }
            d.fs(&m.rect);
            d.fs(&[m.scissor[0] - ox, m.scissor[1] - oy, m.scissor[2] - ox, m.scissor[3] - oy]);
            d.fs(&m.p0);
            d.fs(&m.p1);
            d.fs(&m.p2);
            for b in &m.border {
                d.fs(b);
            }
            d.0
        };
        for &(p, v) in &self.pic_log[pic_start..] {
            h.word(p);
            h.word(v);
        }
        for u in &self.ui[start..] {
            h.fs(&[u.pa[0] - ox, u.pa[1] - oy, u.pa[2] - ox, u.pa[3] - oy, u.pb[0] - ox, u.pb[1] - oy, u.pb[2] - ox, u.pb[3] - oy]);
            for c in &u.colours {
                h.word(c[0]);
                h.word(c[1]);
            }
            h.fs(&u.coord);
            h.fs(&u.tex_rect);
            h.fs(&u.misc[..2]);
            if (u.ids >> 24) & 6 != 0 {
                // an Argon bar: the block is a record of the mask table
                if let Some(b) = self.masks.get(u.misc[2] as usize) {
                    h.fs(&b.rows[0]);
                    h.fs(&b.rows[1]);
                    h.fs(&b.rows[2]);
                    h.fs(&b.rect);
                }
            } else {
                h.f(u.misc[2]);
            }
            h.f(u.misc[3]);
            let k = u.ids & 0xFFFF;
            let digest = match last_mask {
                Some((prev, digest)) if prev == k => digest,
                _ => {
                    let digest = self.masks.get(k as usize).map(&mask_digest);
                    last_mask = Some((k, digest));
                    digest
                }
            };
            if let Some(d) = digest {
                h.0 = (h.0 ^ d).wrapping_mul(0x0100_0000_01b3);
            }
            h.word(u.ids >> 16);
            h.word(u.slot);
        }
        h.0
    }

    /// Ends the run of UI quads that started at `ui_run_start` as one batch.
    fn flush_ui(&mut self) {
        if self.ui.len() > self.ui_run_start {
            self.batches.push(Batch::Ui {
                first: self.ui_run_start as u32,
                count: (self.ui.len() - self.ui_run_start) as u32,
                set: self.ui_run_set,
                blend_mode: self.ui_run_add,
            });
        }
        self.ui_run_start = self.ui.len();
        self.ui_run_px = 0.0;
    }

    /// The scene's part of the mask table: the root mask the renderer starts a frame with, then the scene's.
    /// framework: Renderer.cs Renderer.BeginFrame (the first `PushMaskingInfo`).
    fn build_masks(&mut self, scene: &Scene) {
        let (w, h) = (self.window[0], self.window[1]);
        self.mask_base = self.masks.len() as u32;
        self.masks.push(MaskRecord {
            rows: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]],
            rect: [0.0, 0.0, w, h],
            scissor: [0.0, 0.0, w, h],
            p0: [0.0, 2.5, 0.0, 1.0],
            p1: [1.0, 0.0, 0.0, 0.0],
            p2: [0.0; 4],
            border: [[0.0; 4]; 4],
        });
        self.masks.extend_from_slice(&scene.ui.masks);
        // shader quads' blocks follow the masks
        self.shader_base = self.masks.len() as u32;
        self.masks.extend_from_slice(&scene.ui.shaders);
        self.mask_borders.extend(self.masks[self.mask_base as usize..].iter().map(|m| m.border.iter().any(|c| c.iter().any(|v| *v != 0.0))));
    }

    /// A run of sprites (`Scene::ui_sprite_run`): the first becomes an instance the way `push_ui` makes it, the others copy that one and
    /// take their own corners and colours (everything else is the same for the whole run).
    fn push_run(&mut self, scene: &Scene, i: u32) {
        let r = scene.runs[i as usize];
        let parts = &scene.run_parts[r.first as usize..(r.first + r.count) as usize];
        let gc = r.geom.colours;
        let uniform_col = gc[0] == gc[1] && gc[0] == gc[2] && gc[0] == gc[3];
        // Compact 24-byte GPU SpriteRun path (5x smaller upload than UiInst's 120 bytes) for root-mask
        // uniform-colour runs of >= 16 sprites (CursorTrail) on opaque main targets.
        if self.opaque_main_target
            && self.region_stack.is_empty()
            && r.mask == 0
            && parts.len() >= 16
            && uniform_col
            && matches!(r.geom.blend, crate::scene::Blend::Alpha | crate::scene::Blend::Additive)
        {
            let resolved = match r.geom.texture {
                UiTexture::White => Some(([0.0f32, 0.0, 1.0, 1.0], 0u32, self.ui_pages_per_set)),
                UiTexture::Image(img) => self.ui_rects.get(img.0 as usize).and_then(|o| *o).map(|rect| {
                    let k = rect.page_px.map(|v| crate::ui_atlas::UI_PAGE as f32 / v as f32);
                    (
                        [rect.rect[0] * k[0], rect.rect[1] * k[1], rect.rect[2] * k[0], rect.rect[3] * k[1]],
                        rect.page / self.ui_pages_per_set,
                        rect.page % self.ui_pages_per_set,
                    )
                }),
                UiTexture::Picture(_) => None,
            };
            if let Some((coord, set, slot)) = resolved {
                let base_a = gc[0][3];
                let first = self.sprite_runs.len() as u32;
                let hdr_idx = self.masks.len() as u32;
                let is_add = matches!(r.geom.blend, crate::scene::Blend::Additive);
                let m = r.geom.matrix;
                self.sprite_runs.reserve(parts.len());
                for p in parts {
                    if base_a * p.fade <= 0.0 {
                        continue;
                    }
                    self.sprite_runs.push(SpriteRunInst { pos: p.position, scale: p.scale, fade: p.fade, hdr_idx });
                }
                let count = self.sprite_runs.len() as u32 - first;
                if count > 0 {
                    self.flush_ui();
                    self.masks.push(MaskRecord {
                        rows: [
                            [m[0][0], m[0][1], m[1][0], m[1][1]],
                            [m[2][0], m[2][1], r.geom.sin, r.geom.cos],
                            [r.geom.size[0] * r.geom.cursor_scale[0], r.geom.size[1] * r.geom.cursor_scale[1], r.geom.origin[0], r.geom.origin[1]],
                        ],
                        rect: coord,
                        scissor: gc[0],
                        // Store slot and additive flag as plain normal floats (no bitcast/subnormal float risk).
                        p0: [slot as f32, if is_add { 1.0 } else { 0.0 }, 0.0, 0.0],
                        p1: [0.0; 4],
                        p2: [0.0; 4],
                        border: [[0.0; 4]; 4],
                    });
                    self.mask_borders.push(false);
                    self.batches.push(Batch::SpriteRun { first, count, set, additive: is_add });
                }
                return;
            }
        }
        let before = self.ui.len();
        // The first part is pushed even when invisible: it is the template the others copy (an invisible
        // template draws nothing, and each later part is filtered below exactly as its own quad would be).
        self.push_ui_inner(&crate::ui::ui_cmd(&r.geom.quad(&parts[0]), None, r.mask), false);
        if self.ui.len() == before {
            // the picture is not in the atlas: the whole run draws nothing
            return;
        }
        let template = self.ui[before];
        self.ui.reserve(parts.len() - 1);
        // The conditions of `ui_invisible`, for a run's plain quads (no triangle/shader by construction).
        let can_skip = !matches!(r.geom.blend, crate::scene::Blend::None) && !self.masked_border(r.mask);
        // Fast path for unrotated axis-aligned runs (Argon/Triangles cursor trails): skips 4x rotation and
        // zero cross-terms while preserving bit-exact `SpriteGeom::corners` arithmetic.
        let m = r.geom.matrix;
        let axis_aligned = r.geom.sin == 0.0 && r.geom.cos == 1.0 && m[0][1] == 0.0 && m[1][0] == 0.0;
        let (ox, oy) = (r.geom.origin[0], r.geom.origin[1]);
        let (w, h, cs) = (r.geom.size[0], r.geom.size[1], r.geom.cursor_scale);
        let corners_fast = |p: &crate::ui::SpritePart| -> ([f32; 4], [f32; 4]) {
            if axis_aligned {
                let left = p.position[0] - w * ox * p.scale[0] * cs[0];
                let right = p.position[0] + w * (1.0 - ox) * p.scale[0] * cs[0];
                let bottom = p.position[1] + h * (1.0 - oy) * p.scale[1] * cs[1];
                let top = p.position[1] - h * oy * p.scale[1] * cs[1];
                let x0 = m[0][0] * left + m[2][0];
                let x1 = m[0][0] * right + m[2][0];
                let y0 = m[1][1] * top + m[2][1];
                let y1 = m[1][1] * bottom + m[2][1];
                ([x0, y1, x1, y1], [x1, y0, x0, y0])
            } else {
                let [bl, br, tr, tl] = r.geom.corners(p);
                ([bl[0], bl[1], br[0], br[1]], [tr[0], tr[1], tl[0], tl[1]])
            }
        };
        if uniform_col {
            // Fast path for cursor trail: RGB is constant across the whole run, only alpha * fade varies.
            let rg = u16_norm(gc[0][0], RGB_UNIT) | (u16_norm(gc[0][1], RGB_UNIT) << 16);
            let b = u16_norm(gc[0][2], RGB_UNIT);
            let base_a = gc[0][3];
            for p in &parts[1..] {
                if can_skip && base_a * p.fade <= 0.0 {
                    continue;
                }
                let (pa, pb) = corners_fast(p);
                let mut inst = template;
                inst.pa = pa;
                inst.pb = pb;
                let c = [rg, b | (u16_norm(base_a * p.fade, 65535.0) << 16)];
                inst.colours = [c; 4];
                self.ui.push(inst);
            }
        } else {
            for p in &parts[1..] {
                if can_skip && r.geom.colours(p).iter().all(|c| c[3] <= 0.0) {
                    continue;
                }
                let (pa, pb) = corners_fast(p);
                let mut inst = template;
                inst.pa = pa;
                inst.pb = pb;
                inst.colours = pack_colours(r.geom.colours(p));
                self.ui.push(inst);
            }
        }
    }

    /// One `IRenderer.DrawQuad`: resolves the picture to its place in the atlas and forms the vertex data.
    /// framework: Graphics/Rendering/RendererExtensions.cs RendererExtensions.DrawQuad
    fn push_ui(&mut self, u: &UiCmd) {
        self.push_ui_inner(u, true);
    }

    /// Whether the scene's mask record `mask` carries a border colour: such a quad can show pixels even at alpha 0.
    fn masked_border(&self, mask: u32) -> bool {
        self.mask_borders.get((self.mask_base + mask) as usize).copied().unwrap_or(false)
    }

    fn push_ui_inner(&mut self, u: &UiCmd, skip_invisible: bool) {
        // A picture that is not in the atlas (not registered, or removed) draws nothing.
        let (rect, size, page, slot) = match (u.texture, u.fb) {
            // a frame buffer: its own texture, the whole of it, in slot 0 of a bind group of its own
            (_, Some(_)) => ([0.0, 0.0, 1.0, 1.0], [1u32, 1u32], 0u32, 0u32),
            (UiTexture::White, None) => ([0.0, 0.0, 1.0, 1.0], [1u32, 1u32], 0u32, self.ui_pages_per_set),
            // a picture of its own: the whole texture, in slot 0 of a bind group of its own
            (UiTexture::Picture(p), None) => {
                self.pic_log.push((p.0, self.picture_versions.get(p.0 as usize).copied().unwrap_or(0)));
                ([0.0, 0.0, 1.0, 1.0], [1u32, 1u32], 0u32, 0u32)
            }
            (UiTexture::Image(img), None) => {
                let Some(Some(r)) = self.ui_rects.get(img.0 as usize) else { return };
                // page units to the texture's own: a power-of-two scale, so exact
                let k = r.page_px.map(|v| crate::ui_atlas::UI_PAGE as f32 / v as f32);
                ([r.rect[0] * k[0], r.rect[1] * k[1], r.rect[2] * k[0], r.rect[3] * k[1]], r.size, r.page, r.page % self.ui_pages_per_set)
            }
        };
        // A quad whose every corner alpha is 0 shades nothing under Mixture/Additive (both pipelines scale the
        // source by its alpha, ui_gpu.rs), yet a faded-out element still costs its full fill. Replace blending
        // (None) writes rgb regardless of alpha and the special shaders may not read the colour alpha, so those
        // stay. A masked quad can still show its mask record's border (get_rounded_color in ui.wgsl returns the
        // border colour unscaled by the quad alpha), so masked quads stay too unless their record has no border.
        // `push_run` passes false for its template part, which later parts copy.
        if skip_invisible && u.blend_mode != 2 && !self.masked_border(u.mask) && u.triangle.is_none() && u.shader.is_none() && u.colours.iter().all(|c| c[3] <= 0.0) {
            return;
        }
        let set = match (u.fb, u.texture) {
            (Some(f), _) => FB_SET_BASE + (self.region_base + f.region) * 3 + u32::from(f.which),
            (None, UiTexture::Picture(p)) => PICTURE_SET_BASE + p.0,
            (None, _) => page / self.ui_pages_per_set,
        };
        // `Texture.GetTextureRect(area)`: fractions of the texture to fractions of the page.
        let map = |a: [f32; 4]| -> [f32; 4] {
            let (rw, rh) = (rect[2] - rect[0], rect[3] - rect[1]);
            [rect[0] + a[0] * rw, rect[1] + a[1] * rh, a[2] * rw, a[3] * rh]
        };
        let ltrb = |r: [f32; 4]| [r[0], r[1], r[0] + r[2], r[1] + r[3]];
        let area = u.texture_rect.unwrap_or([0.0, 0.0, 1.0, 1.0]);
        let tex = map(area);
        let inflation = [u.inflation[0] * tex[2], u.inflation[1] * tex[3]];
        let mut tex_rect = ltrb(tex);
        // If clamp to edge is active, allow the texture coordinates to penetrate by half the repeated atlas margin width.
        let mut grow = [0.0f32; 2];
        if u.wrap[0] == Wrap::ClampToEdge {
            grow[0] = 4.0 / size[0] as f32;
        }
        if u.wrap[1] == Wrap::ClampToEdge {
            grow[1] = 4.0 / size[1] as f32;
        }
        if grow != [0.0; 2] {
            tex_rect = [tex_rect[0] - grow[0], tex_rect[1] - grow[1], tex_rect[2] + grow[0], tex_rect[3] + grow[1]];
        }
        let coord = ltrb(map(u.texture_coords.unwrap_or(area)));
        let coord = [coord[0] - inflation[0], coord[1] - inflation[1], coord[2] + inflation[0], coord[3] + inflation[1]];
        let blend_range = u.blend_range.unwrap_or(inflation);

        // Modes 0 to 2 are the blend modes with the plain fragment shader, 3 to 5 the same with the one that has every special
        // case (triangle, bars, glows, flashlight, ...), 6 to 8 the root-mask fast path (`fs_nomask`): the plain one needs
        // fewer registers, so more pixels run at once, and the fast path additionally skips the mask table entirely.
        // The fast path's conditions are the ones under which the plain shader's masking is a no-op: the root mask
        // (index 0, whose scissor is the window rectangle), no blend range, no wrapping, and the window pass (a quad
        // inside a buffered container never carries the root mask, but the stack check keeps that obvious).
        let c = &u.corners;
        // Per-vertex `quad_lod` assumes an affine (parallelogram) quad; route any non-parallelogram textured quad to `eval_main`.
        let special = u.triangle.is_some() || u.shader.is_some()
            || (slot != self.ui_pages_per_set && ((c[0][0] + c[2][0] - c[1][0] - c[3][0]).abs() > 1e-3 || (c[0][1] + c[2][1] - c[1][1] - c[3][1]).abs() > 1e-3));
        let nomask = u.mask == 0
            && !special
            && blend_range == [0.0, 0.0]
            && u.wrap[0] == Wrap::None
            && u.wrap[1] == Wrap::None
            && self.region_stack.is_empty();
        let use_premul = self.allow_premul && self.opaque_main_target && self.region_stack.is_empty() && u.blend_mode <= 1;
        // Premultiplied quads take the plain pipeline (9, or 10 when special) whether or not they are
        // nomask: under the `nomask` conditions above the plain shader's masking against the root record
        // is a no-op, so the pixels are the same, and one pipeline for both keeps masked and unmasked
        // quads in one batch instead of ping-ponging pipelines (each switch is replayed at `finish`).
        let mode = if use_premul {
            if special { 10 } else { 9 }
        } else if nomask && u.blend_mode == 0 && set >= PICTURE_SET_BASE
            && self.view_origin == [0.0; 2] && self.window.iter().all(|v| v.fract() == 0.0)
        {
            // A standalone picture has one mip in slot zero. For an integral, origin-aligned
            // view Segment::set_view already clips exactly to the root mask.
            11
        } else {
            u.blend_mode + if special { 3 } else if nomask { 6 } else { 0 }
        };
        // The plain shader draws a nomask quad to the same pixels (its masking against the root record is a no-op), so a few small
        // ones join the masked quads around them: one draw instead of a pipeline switch each way. Big ones keep the leaner shader.
        let px = ((c[1][0] - c[0][0]) * (c[3][1] - c[0][1]) - (c[1][1] - c[0][1]) * (c[3][0] - c[0][0])).abs();
        let small = SMALL_RUN * self.window[0] * self.window[1];
        let mode = if set == self.ui_run_set && self.ui.len() > self.ui_run_start {
            if (6..9).contains(&mode) && mode - 6 == self.ui_run_add && px <= small {
                mode - 6
            } else {
                if mode < 3 && mode + 6 == self.ui_run_add && self.ui_run_px <= small {
                    self.ui_run_add = mode;
                }
                mode
            }
        } else {
            mode
        };
        if set != self.ui_run_set || mode != self.ui_run_add {
            self.flush_ui();
            self.ui_run_set = set;
            self.ui_run_add = mode;
        }
        self.ui_run_px += px;
        let mask = self.mask_base + u.mask;
        debug_assert!(mask <= 0xFFFF, "mask index {mask} exceeds u16");
        let flags = if u.triangle.is_some() { 1u32 << 24 } else { 0 }
            | match u.shader {
                Some((1, _)) => 1u32 << 25,
                Some((2, _)) => 1u32 << 26,
                Some((3, _)) => 1u32 << 27,
                Some((4, _)) => 1u32 << 28,
                Some((5, _)) => 1u32 << 29,
                Some((6, _)) => 1u32 << 30,
                _ => 0,
            }
            | if use_premul && u.blend_mode == 1 { 1u32 << 31 } else { 0 };
        let ids = (mask & 0xFFFF) | (((u.wrap[0] as u32) & 3) << 20) | (((u.wrap[1] as u32) & 3) << 22) | flags;
        // lazer: Triangles.Draw uses a hard edge (TriangleBorder, texelSize = 0).
        // Align its interpolated UVs with the Linux Vulkan raster grid (8 subpixel
        // bits on the reference device). Outlined triangles have their own smoothing.
        #[cfg(target_os = "linux")]
        let c = if matches!(u.triangle, Some([_, 0.0])) {
            c.map(|xy| xy.map(|v| (v * 256.0).round_ties_even() / 256.0))
        } else { *c };
        self.ui.push(UiInst {
            pa: [c[0][0], c[0][1], c[1][0], c[1][1]],
            pb: [c[2][0], c[2][1], c[3][0], c[3][1]],
            colours: pack_colours(u.colours),
            coord,
            tex_rect,
            misc: match (u.triangle, u.shader) {
                (Some(t), _) => [blend_range[0], blend_range[1], t[0], t[1]],
                (None, Some((_, k))) => [blend_range[0], blend_range[1], (self.shader_base + k) as f32, 0.0],
                _ => [blend_range[0], blend_range[1], 0.0, 0.0],
            },
            ids,
            slot,
        });
    }

    fn push_shapes(&mut self, cmd: Cmd, scene: &Scene, queue: &wgpu::Queue) {
        match cmd {
            Cmd::Slider { .. } | Cmd::Ui(_) | Cmd::UiRun(_) | Cmd::BufferBegin(_) | Cmd::BufferEnd => unreachable!("sliders, UI quads and buffered containers are handled by build"),
            Cmd::Shape(s) => self.shape(&s),
            Cmd::Stable { font, base_px, scale, pos, color, align, text, len } => {
                let s = &scene.text[text as usize..(text + len) as usize];
                self.stable_line(queue, FontId(font), base_px, scale, pos, color, align, s);
            }
            Cmd::Text { window, middle, pos, size, color, align, text, len } => {
                let s = &scene.text[text as usize..(text + len) as usize];
                let (unit, c) = if window { (1.0, pos) } else { (self.layout.scale, self.layout.to_screen(pos)) };
                let px = (size * unit).round().clamp(1.0, 512.0) as u16;
                let baseline = if middle {
                    let g0 = self.atlas.glyph(queue, '0', px);
                    c[1] + g0.offset[1] + g0.size[1] / 2.0
                } else {
                    c[1] + self.atlas.ascent(px)
                };
                self.line(queue, s, c[0], baseline, px, color, align);
            }
        }
    }

    fn shape(&mut self, s: &ShapeCmd) {
        // The shape shader premultiplies by the colour alpha (finish in shapes.wgsl), so an alpha-0 shape
        // blends nothing; skip its fill and its upload. A Disc or Ring blends towards color2 (its vertical
        // gradient) and a Box fills from it, so those need both alphas 0.
        let uses_color2 = matches!(s.kind, Kind::Disc | Kind::Ring | Kind::Box);
        if s.color[3] <= 0.0 && (!uses_color2 || s.color2[3] <= 0.0) {
            return;
        }
        let (unit, pos) = if s.window { (1.0, s.pos) } else { (self.layout.scale, self.layout.to_screen(s.pos)) };
        let add = if s.additive { 1.0 } else { 0.0 };
        let textured = s.kind == Kind::Textured;
        let (color2, aux, pad) = if textured {
            // `color2` holds the source rectangle in picture pixels and `aux.x` the picture. A textured quad
            // has no anti-aliasing margin: it would stretch the picture.
            let index = if s.aux[1] >= 2.0 { self.lazy.get((s.aux[1] - 2.0) as usize).copied().unwrap_or(u32::MAX) } else { s.aux[0] as u32 };
            let Some((page, uv)) = self.sprite_uv(index, s.color2) else { return };
            // Which of the bind group's textures: 0 is the glyph atlas, 1.. the pages of the set.
            let slot = if page == 0 { 0 } else { (page - 1) % self.shape_pages_per_set + 1 };
            if page != 0 {
                self.use_set((page - 1) / self.shape_pages_per_set);
            }
            (uv, [slot as f32, 0.0, 0.0, add], 0.0)
        } else {
            (s.color2, [s.aux[0], s.aux[1], s.aux[2], add], AA_MARGIN / unit)
        };
        // A negative half size mirrors the shape (the uv corners stay with the vertices).
        let grow = |h: f32| if h < 0.0 { h - pad } else { h + pad };
        // Give large arcs their own scissor. Small arcs stay batched to save a draw call.
        let clip_arc = s.kind == Kind::Arc && s.params[0] * unit >= 128.0
            && (0.0..=std::f32::consts::FRAC_PI_2).contains(&s.params[2])
            && (0.0..=s.params[0]).contains(&s.params[1]) && s.aux[0] >= 0.0;
        if clip_arc {
            self.flush();
        }
        self.shapes.push(ShapeInst {
            pos,
            half: [grow(s.half[0]), grow(s.half[1])],
            color: s.color,
            color2,
            params: [s.kind as u32 as f32, s.params[0], s.params[1], s.params[2]],
            aux,
            rot: [s.rot[0], s.rot[1], unit, 0.0],
        });
        if clip_arc {
            self.flush_shapes(true);
        }
    }

    /// One line of text; `x` is the left, centre or right edge, `baseline` the baseline y.
    #[allow(clippy::too_many_arguments)]
    fn line(&mut self, queue: &wgpu::Queue, s: &str, x: f32, baseline: f32, px: u16, color: Color, align: Align) {
        // One cache lookup per glyph: the first pass keeps the glyphs for the second.
        let mut glyphs = std::mem::take(&mut self.line_glyphs);
        glyphs.clear();
        let mut width = 0.0;
        for ch in s.chars() {
            let g = self.atlas.glyph(queue, ch, px);
            width += g.advance;
            glyphs.push(g);
        }
        let mut pen = match align {
            Align::Left => x,
            Align::Center => x - width / 2.0,
            Align::Right => x - width,
        };
        for &g in &glyphs {
            if g.size[0] > 0.0 && color[3] > 0.0 {
                let left = (pen + g.offset[0]).round();
                let top = (baseline - g.offset[1] - g.size[1]).round();
                self.shapes.push(ShapeInst {
                    pos: [left + g.size[0] / 2.0, top + g.size[1] / 2.0],
                    half: [g.size[0] / 2.0, g.size[1] / 2.0],
                    color,
                    color2: g.uv,
                    params: [Kind::Textured as u32 as f32, 0.0, 0.0, 0.0],
                    aux: [0.0; 4],
                    rot: [1.0, 0.0, 1.0, 0.0],
                });
            }
            pen += g.advance;
        }
        self.line_glyphs = glyphs;
    }

    /// One line of stable-style text: glyphs at `base_px` on whole base pixels, drawn `scale` times bigger.
    #[allow(clippy::too_many_arguments)]
    fn stable_line(&mut self, queue: &wgpu::Queue, font: FontId, base_px: u16, scale: f32, pos: [f32; 2], color: Color, align: Align, s: &str) {
        let Some(main) = font_data(font) else { return };
        // (glyph, pen x in base pixels); the buffer is reused between lines.
        let mut glyphs = std::mem::take(&mut self.stable_glyphs);
        glyphs.clear();
        let mut pen = 0.0f32;
        for ch in s.chars() {
            let Some((f, gi)) = main.resolve(font, ch) else { continue };
            let fd = if f == font {
                main
            } else {
                let Some(d) = font_data(f) else { continue };
                d
            };
            let g = self.atlas.glyph_indexed(queue, f.0, fd, gi, base_px);
            glyphs.push((g, pen));
            pen += fd.advance(gi, base_px);
        }
        let x0 = match align {
            Align::Left => pos[0],
            Align::Center => pos[0] - pen * scale / 2.0,
            Align::Right => pos[0] - pen * scale,
        };
        for &(g, pen) in &glyphs {
            if g.size[0] > 0.0 {
                let (w, h) = (g.size[0] * scale, g.size[1] * scale);
                let left = x0 + (pen + g.offset[0]) * scale;
                let top = pos[1] - (g.offset[1] + g.size[1]) * scale;
                self.shapes.push(ShapeInst {
                    pos: [left + w / 2.0, top + h / 2.0],
                    half: [w / 2.0, h / 2.0],
                    color,
                    color2: g.uv,
                    params: [Kind::Textured as u32 as f32, 0.0, 0.0, 0.0],
                    aux: [0.0; 4],
                    rot: [1.0, 0.0, 1.0, 0.0],
                });
            }
        }
        self.stable_glyphs = glyphs;
    }
}
