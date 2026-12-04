//! CPU side of a frame: turns a `Scene` into instance lists and draw batches. No GPU calls except
//! glyph uploads into the atlas. All buffers are reused between frames.

use crate::layout::Layout;
use crate::scene::{Align, Approach, Cmd, Color, Scene, SliderId};
use crate::slider::{MeshArena, SliderInst};
use crate::text::TextAtlas;
use crate::RenderError;
use bytemuck::{Pod, Zeroable};

const KIND_DISC: f32 = 0.0;
const KIND_RING: f32 = 1.0;
const KIND_ARROW: f32 = 2.0;
const KIND_SPINNER: f32 = 3.0;
const KIND_RECT: f32 = 4.0;
const KIND_TEXTURED: f32 = 5.0;
const KIND_GLOW: f32 = 6.0;

/// Spinner disc radius in playfield pixels.
const SPINNER_RADIUS: f32 = 150.0;
/// Meshes unused for this many frames are dropped.
const MESH_MAX_AGE: u64 = 1200;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct ShapeInst {
    pub pos: [f32; 2],
    pub half: [f32; 2],
    pub color: [f32; 4],
    pub color2: [f32; 4],
    pub params: [f32; 4],
    pub rot: [f32; 2],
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

fn with_alpha(c: Color, a: f32) -> Color {
    [c[0], c[1], c[2], c[3] * a]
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
                Cmd::Slider { id, pts, pts_len, radius, color, alpha, start, end } => {
                    if self.shapes.len() > run_start {
                        self.batches.push(Batch::Shapes {
                            first: run_start as u32,
                            count: (self.shapes.len() - run_start) as u32,
                        });
                    }
                    let pts = &scene.points[pts as usize..(pts + pts_len) as usize];
                    self.push_slider(id, pts, radius, color, alpha, start, end)?;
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
        color: Color,
        alpha: f32,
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
        let alpha = alpha * color[3];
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
            color: [color[0], color[1], color[2], alpha],
            head,
            tail,
            arcs: [arc0, arc1],
            misc: [radius, base, self.slab * 0.99, 0.0],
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
        let scale = self.layout.scale;
        const WHITE: Color = [1.0, 1.0, 1.0, 1.0];
        match cmd {
            Cmd::Slider { .. } => unreachable!("sliders are handled by build"),
            Cmd::HitCircle { pos, radius, color, alpha, number, approach } => {
                let c = self.layout.to_screen(pos);
                let r = radius * scale;
                let fill = with_alpha(color, alpha);
                self.disc(c, r, (r * 0.09).max(1.5), fill, with_alpha(WHITE, alpha), 0.35);
                if number > 0 {
                    self.number(queue, number, c, r, with_alpha(WHITE, alpha));
                }
                if let Some(Approach { scale: s, alpha: aa }) = approach {
                    let light = [
                        color[0] + (1.0 - color[0]) * 0.35,
                        color[1] + (1.0 - color[1]) * 0.35,
                        color[2] + (1.0 - color[2]) * 0.35,
                        1.0,
                    ];
                    self.ring(c, r * s, (r * 0.06).max(1.5), with_alpha(light, aa), 0.0);
                }
            }
            Cmd::SliderBall { pos, radius, alpha } => {
                let c = self.layout.to_screen(pos);
                let r = radius * scale;
                self.disc(c, r, (r * 0.1).max(1.5), [0.15, 0.17, 0.22, 0.75 * alpha], [1.0, 1.0, 1.0, alpha], 0.0);
            }
            Cmd::FollowCircle { pos, radius, alpha } => {
                let c = self.layout.to_screen(pos);
                let r = radius * scale;
                self.ring(c, r, (r * 0.04).max(1.5), with_alpha(WHITE, alpha), 0.2);
            }
            Cmd::Tick { pos, radius, alpha } => {
                let c = self.layout.to_screen(pos);
                let r = (radius * scale).max(1.5);
                self.disc(c, r, 0.0, with_alpha(WHITE, alpha), with_alpha(WHITE, alpha), 0.0);
            }
            Cmd::Arrow { pos, angle, radius, alpha } => {
                let c = self.layout.to_screen(pos);
                let s = radius * scale;
                self.shapes.push(ShapeInst {
                    pos: c,
                    half: [s + 2.0, s + 2.0],
                    color: with_alpha(WHITE, alpha),
                    color2: [0.0; 4],
                    params: [KIND_ARROW, s, 0.0, 0.0],
                    rot: [angle.cos(), angle.sin()],
                });
            }
            Cmd::Spinner { pos, rotation, progress, alpha } => {
                let c = self.layout.to_screen(pos);
                let r = SPINNER_RADIUS * scale;
                self.shapes.push(ShapeInst {
                    pos: c,
                    half: [r + 2.0, r + 2.0],
                    color: [0.35, 0.65, 1.0, alpha],
                    color2: [0.0; 4],
                    params: [KIND_SPINNER, r, progress.clamp(0.0, 1.0), 0.0],
                    rot: [rotation.cos(), rotation.sin()],
                });
            }
            Cmd::Cursor { pos, radius } => {
                let c = self.layout.to_screen(pos);
                let r = radius * scale;
                self.glow(c, r * 2.4, [1.0, 1.0, 1.0, 0.3]);
                self.disc(c, r, (r * 0.2).max(1.5), [1.0, 1.0, 1.0, 0.12], [1.0, 1.0, 1.0, 0.95], 0.0);
                self.disc(c, (r * 0.16).max(1.5), 0.0, WHITE, WHITE, 0.0);
            }
            Cmd::TrailPoint { pos, radius, alpha } => {
                let c = self.layout.to_screen(pos);
                self.glow(c, radius * scale * 1.2, [1.0, 1.0, 1.0, 0.45 * alpha]);
            }
            Cmd::Judgement { pos, kind, alpha } => {
                let c = self.layout.to_screen(pos);
                let px = (26.0 * scale).round().max(6.0) as u16;
                let g0 = self.atlas.glyph(queue, '0', px);
                let baseline = c[1] + g0.offset[1] + g0.size[1] / 2.0;
                self.line(queue, kind.label(), c[0], baseline, px, with_alpha(kind.color(), alpha), Align::Center);
            }
            Cmd::Text { pos, size, color, align, text, len } => {
                let s = &scene.text[text as usize..(text + len) as usize];
                let px = size.round().clamp(1.0, 512.0) as u16;
                let baseline = pos[1] + self.atlas.ascent(px);
                self.line(queue, s, pos[0], baseline, px, color, align);
            }
            Cmd::Rect { pos, size, color } => {
                self.shapes.push(ShapeInst {
                    pos: [pos[0] + size[0] / 2.0, pos[1] + size[1] / 2.0],
                    half: [size[0] / 2.0, size[1] / 2.0],
                    color,
                    color2: [0.0; 4],
                    params: [KIND_RECT, 0.0, 0.0, 0.0],
                    rot: [1.0, 0.0],
                });
            }
        }
    }

    fn disc(&mut self, c: [f32; 2], r: f32, border: f32, fill: Color, border_col: Color, grad: f32) {
        self.shapes.push(ShapeInst {
            pos: c,
            half: [r + 1.5, r + 1.5],
            color: fill,
            color2: border_col,
            params: [KIND_DISC, r, border, grad],
            rot: [1.0, 0.0],
        });
    }

    fn ring(&mut self, c: [f32; 2], r: f32, thick: f32, color: Color, fill_alpha: f32) {
        self.shapes.push(ShapeInst {
            pos: c,
            half: [r + 1.5, r + 1.5],
            color,
            color2: [0.0; 4],
            params: [KIND_RING, r, thick, fill_alpha],
            rot: [1.0, 0.0],
        });
    }

    fn glow(&mut self, c: [f32; 2], r: f32, color: Color) {
        self.shapes.push(ShapeInst {
            pos: c,
            half: [r, r],
            color,
            color2: [0.0; 4],
            params: [KIND_GLOW, r, 0.0, 0.0],
            rot: [1.0, 0.0],
        });
    }

    /// Combo number centred on a circle. No heap allocation: digits go through a stack buffer.
    fn number(&mut self, queue: &wgpu::Queue, mut n: u32, c: [f32; 2], r: f32, color: Color) {
        let mut buf = [0u8; 10];
        let mut i = buf.len();
        while n > 0 || i == buf.len() {
            i -= 1;
            buf[i] = b'0' + (n % 10) as u8;
            n /= 10;
        }
        let digits = &buf[i..];
        let k = if digits.len() >= 3 { 0.62 } else { 0.8 };
        let px = (r * k).round().max(4.0) as u16;
        let g0 = self.atlas.glyph(queue, '0', px);
        let baseline = c[1] + g0.offset[1] + g0.size[1] / 2.0;
        let s = std::str::from_utf8(digits).unwrap_or("");
        self.line(queue, s, c[0], baseline, px, color, Align::Center);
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
                    params: [KIND_TEXTURED, 0.0, 0.0, 0.0],
                    rot: [1.0, 0.0],
                });
            }
            pen += g.advance;
        }
    }
}
