//! CPU side of a frame: turns a `Scene` into instance lists and draw batches. No GPU calls except
//! glyph uploads into the atlas. All buffers are reused between frames.

use crate::layout::Layout;
use crate::scene::{Align, Cmd, Color, Kind, Scene, ShapeCmd, SliderId};
use crate::slider::{MeshArena, SliderInst};
use crate::text::TextAtlas;
use crate::RenderError;
use bytemuck::{Pod, Zeroable};

/// Anti-aliasing margin around every quad, in screen pixels.
const AA_MARGIN: f32 = 1.5;
/// Meshes unused for this many frames are dropped.
const MESH_MAX_AGE: u64 = 1200;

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

#[derive(Clone, Copy)]
pub(crate) enum Batch {
    Shapes { first: u32, count: u32 },
    Slider { inst: u32, first_index: u32, index_count: u32, base_vertex: i32, cap_first: u32, cap_count: u32 },
}

pub(crate) struct FrameBuilder {
    pub layout: Layout,
    pub atlas: TextAtlas,
    pub arena: MeshArena,
    pub shapes: Vec<ShapeInst>,
    pub sliders: Vec<SliderInst>,
    pub batches: Vec<Batch>,
    pub frame: u64,
    slider_index: u32,
    slab: f32,
}

impl FrameBuilder {
    pub fn new(layout: Layout, atlas: TextAtlas) -> Self {
        Self {
            layout,
            atlas,
            arena: MeshArena::default(),
            shapes: Vec::new(),
            sliders: Vec::new(),
            batches: Vec::new(),
            frame: 0,
            slider_index: 0,
            slab: 1.0,
        }
    }

    pub fn build(&mut self, scene: &Scene, queue: &wgpu::Queue) -> Result<(), RenderError> {
        self.frame += 1;
        self.shapes.clear();
        self.sliders.clear();
        self.batches.clear();
        self.slider_index = 0;
        self.slab = 1.0 / scene.slider_count.max(1) as f32;
        if self.atlas.full {
            self.atlas.reset();
        }
        if self.frame.is_multiple_of(240) {
            self.arena.evict(self.frame, MESH_MAX_AGE);
        }
        let mut run_start = 0usize;
        for cmd in &scene.cmds {
            match *cmd {
                Cmd::Slider { id, pts, pts_len, radius, border, body, alpha, border_frac, start, end } => {
                    if self.shapes.len() > run_start {
                        self.batches.push(Batch::Shapes {
                            first: run_start as u32,
                            count: (self.shapes.len() - run_start) as u32,
                        });
                    }
                    let pts = &scene.points[pts as usize..(pts + pts_len) as usize];
                    self.push_slider(id, pts, radius, border, body, alpha, border_frac, start, end)?;
                    run_start = self.shapes.len();
                }
                other => self.push_shapes(other, scene, queue),
            }
        }
        if self.shapes.len() > run_start {
            self.batches.push(Batch::Shapes {
                first: run_start as u32,
                count: (self.shapes.len() - run_start) as u32,
            });
        }
        Ok(())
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
    ) -> Result<(), RenderError> {
        if !pts.is_empty() && !self.arena.entries.contains_key(&id.0) {
            self.arena.insert(id.0, pts, self.frame);
        }
        let Some(e) = self.arena.entries.get_mut(&id.0) else {
            return Err(RenderError::UnknownSlider(id.0));
        };
        e.last_used = self.frame;
        if alpha <= 0.0 || e.pts.is_empty() || end <= start {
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
        });
        let snaking = start > 0.0 || end < 1.0;
        let (c0, c1) = e.cap_range();
        self.batches.push(Batch::Slider {
            inst,
            first_index: e.istart + i0,
            index_count: i1 - i0,
            base_vertex: e.vstart as i32,
            cap_first: e.istart + c0,
            cap_count: if snaking { c1 - c0 } else { 0 },
        });
        Ok(())
    }

    fn push_shapes(&mut self, cmd: Cmd, scene: &Scene, queue: &wgpu::Queue) {
        match cmd {
            Cmd::Slider { .. } => unreachable!("sliders are handled by build"),
            Cmd::Shape(s) => self.shape(&s),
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
        let (unit, pos) = if s.window { (1.0, s.pos) } else { (self.layout.scale, self.layout.to_screen(s.pos)) };
        let pad = AA_MARGIN / unit;
        let add = if s.additive { 1.0 } else { 0.0 };
        let (color2, aux) = if s.kind == Kind::Textured {
            // `color2` holds the source rectangle in picture pixels and `aux.x` the picture.
            let Some(uv) = self.atlas.sprite_uv(s.aux[0] as u32, s.color2) else { return };
            (uv, [0.0, 0.0, 0.0, add])
        } else {
            (s.color2, [s.aux[0], s.aux[1], s.aux[2], add])
        };
        self.shapes.push(ShapeInst {
            pos,
            half: [s.half[0] + pad, s.half[1] + pad],
            color: s.color,
            color2,
            params: [s.kind as u32 as f32, s.params[0], s.params[1], s.params[2]],
            aux,
            rot: [s.rot[0], s.rot[1], unit, 0.0],
        });
    }

    /// One line of text; `x` is the left, centre or right edge, `baseline` the baseline y.
    #[allow(clippy::too_many_arguments)]
    fn line(&mut self, queue: &wgpu::Queue, s: &str, x: f32, baseline: f32, px: u16, color: Color, align: Align) {
        let mut width = 0.0;
        for ch in s.chars() {
            width += self.atlas.glyph(queue, ch, px).advance;
        }
        let mut pen = match align {
            Align::Left => x,
            Align::Center => x - width / 2.0,
            Align::Right => x - width,
        };
        for ch in s.chars() {
            let g = self.atlas.glyph(queue, ch, px);
            if g.size[0] > 0.0 {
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
    }
}
