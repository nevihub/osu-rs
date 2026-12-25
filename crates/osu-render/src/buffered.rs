//! Buffered containers: osu-framework's `BufferedContainer` / `BufferedDrawNode` drawing, as the `Scene` has it.
//!
//! The children of a buffered container are drawn into an offscreen frame buffer (the *main buffer*) the size of the
//! container's screen-space rectangle, the effects (`sh_Blur` as a horizontal and a vertical pass, `sh_Grayscale`) are
//! drawn from buffer to buffer, and the result is blitted into the parent target as a quad (`DrawFrameBuffer`).
//!
//! # What the `Scene` takes
//!
//! [`Scene::buffered_begin`] ... children (`ui_quad`, masks, text, ...) ... [`Scene::buffered_end`]. The commands between
//! the two are the container's child draw nodes (`CompositeDrawableDrawNode.Draw` of the container itself, so its own
//! masking and edge effect are part of them). `buffered_end` adds what `BufferedContainerDrawNode.DrawContents` draws.
//! Only UI quads may be drawn inside (the older shapes and slider bodies panic: `todo!`).
//!
//! # Caching
//!
//! framework: `BufferedDrawNode.Draw`: `if (RequiresRedraw)` the buffers are filled, else the buffers of the last redraw are
//! blitted again. The framework's version is a counter of `Invalidation.DrawNode` calls (`updateVersion`), and a container
//! that is not `cachedFrameBuffer` invalidates itself every frame. Here a cached container's version is a hash of what its
//! children would draw (their quads relative to the container's top-left corner, with their masks) and of its own effect
//! settings: the buffers are redrawn exactly when a child draws something else (moving the container does not redraw, a
//! child's colour change does). Where the framework would keep a stale buffer for a change it does not invalidate on, this
//! draws the fresh one. A container that is not cached redraws every frame, as the framework does.
//!
//! framework: osu.Framework/Graphics/BufferedDrawNode.cs, Graphics/BufferedDrawNodeSharedData.cs,
//! Graphics/Containers/BufferedContainer.cs, BufferedContainer.DrawNode.cs, Resources/Shaders/sh_Blur.fs, sh_Grayscale.fs.

use crate::builder::{EffectKind, EffectParams, Region};
use crate::renderer::GrowBuf;
use crate::scene::{Blend, Cmd, Color, Scene};
use crate::ui::{Corners, MaskingInfo, UiQuad, UiTexture};
use std::{collections::{HashMap, VecDeque}, sync::{Arc, LazyLock}};

/// What `BufferedContainerDrawNode.ApplyState` takes from the container. See [`Scene::buffered_begin`].
#[derive(Clone, Copy, Debug)]
pub struct BufferedBegin {
    /// Identifies the container from frame to frame (its frame buffers and the cache).
    pub id: u64,
    /// `screenSpaceDrawRectangle`: the container's `ScreenSpaceDrawQuad.AABBFloat` (clipped to the root node when the
    /// container is not cached), `[x, y, width, height]` in window pixels.
    pub rect: [f32; 4],
    /// `BackgroundColour`: what the main buffer is cleared to.
    pub background: Color,
    /// `FrameBufferScale`
    pub frame_buffer_scale: [f32; 2],
    /// `BlurSigma` and `Blur.KernelSize` of each axis.
    pub blur_sigma: [f32; 2],
    pub blur_radius: [i32; 2],
    /// `BlurRotation` in degrees.
    pub blur_rotation: f32,
    pub grayscale: f32,
    /// `DrawOriginal`
    pub draw_original: bool,
    /// `EffectPlacement.InFront`
    pub effect_in_front: bool,
    /// The container's real `DrawColourInfo.Colour` (`FrameBufferDrawColour`).
    pub colour: Corners<Color>,
    /// The container's own blending (`DrawNode.Draw`'s `SetBlend`), which the original is blitted with when it goes first.
    pub blend: Blend,
    /// `DrawColourInfo.Colour` with `ApplyChild(EffectColour)`: what the effect buffer is blitted with.
    pub effect_colour: Corners<Color>,
    /// `DrawEffectBlending`
    pub effect_blend: Blend,
    /// `UsingCachedFrameBuffer`
    pub cached: bool,
}

/// A frame buffer of a region as a `UiCmd` texture: 0 the main buffer, 1 and 2 the two effect buffers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FbRef {
    pub region: u32,
    pub which: u8,
}

/// One effect pass of a container.
#[derive(Clone, Copy, Debug)]
pub(crate) struct EffectPass {
    pub kind: EffectKind,
    /// the blur direction in degrees
    pub rotation: f32,
    pub radius: i32,
    pub sigma: f32,
    pub strength: f32,
}

impl BufferedBegin {
    /// The effect passes in the framework's order (`PopulateContents`).
    pub(crate) fn passes(&self) -> impl Iterator<Item = EffectPass> + use<> {
        let b = *self;
        [
            (b.blur_radius[0] > 0).then_some(EffectPass { kind: EffectKind::Blur, rotation: b.blur_rotation, radius: b.blur_radius[0], sigma: b.blur_sigma[0], strength: 0.0 }),
            (b.blur_radius[1] > 0).then_some(EffectPass { kind: EffectKind::Blur, rotation: b.blur_rotation + 90.0, radius: b.blur_radius[1], sigma: b.blur_sigma[1], strength: 0.0 }),
            (b.grayscale > 0.0).then_some(EffectPass { kind: EffectKind::Grayscale, rotation: 0.0, radius: 0, sigma: 0.0, strength: b.grayscale }),
        ]
        .into_iter()
        .flatten()
    }

    /// Which buffer holds the final effect: 0 the main buffer when there is no pass, else 1 or 2 (`GetNextEffectBuffer` cycles).
    pub(crate) fn effect_buffer(&self) -> u8 {
        match self.passes().count() {
            0 => 0,
            n => 1 + ((n - 1) % 2) as u8,
        }
    }
}

/// framework: BufferedDrawNode.Draw's `frameBufferSize`: the buffers of a container `drawn` pixels big at `FrameBufferScale` `scale`.
pub fn frame_buffer_size(drawn: [f32; 2], scale: [f32; 2]) -> [u32; 2] {
    std::array::from_fn(|i| (drawn[i] * scale[i]).ceil().max(1.0) as u32)
}

impl Scene {
    /// Starts a buffered container's content: the commands up to [`Scene::buffered_end`] are drawn into the container's
    /// frame buffer (the framework pushes a masking info that does not inherit the enclosing scissors, and a viewport and
    /// projection of the buffer's rectangle).
    ///
    /// framework: BufferedDrawNode.Draw, establishFrameBufferViewport
    pub fn buffered_begin(&mut self, b: &BufferedBegin) {
        let idx = self.buffered.len() as u32;
        self.buffered.push(*b);
        self.buffered_stack.push(idx);
        self.cmds.push(Cmd::BufferBegin(idx));
        // The framework's scissor is in frame buffer pixels (`frameBufferSize + 1` after `PushScissorOffset`); the shader here tests it
        // against the quad's screen position, so it is the container's rectangle in screen pixels (the same at `FrameBufferScale` 1,
        // where a smaller buffer would otherwise cut the content to its top-left corner).
        let info = MaskingInfo {
            screen_space_aabb: [b.rect[0].floor() as i32, b.rect[1].floor() as i32, b.rect[2].ceil() as i32 + 1, b.rect[3].ceil() as i32 + 1],
            // shortcut: the framework's masking space is the screen (identity matrix, the rectangle in screen pixels); this one is
            // the same rectangle in coordinates relative to the container's corner, which tests the same pixels but makes the
            // content's version independent of where the container is. Upgrade: only if a pixel at the buffer's edge differs.
            masking_rect: [0.0, 0.0, b.rect[2], b.rect[3]],
            to_masking_space: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [-b.rect[0], -b.rect[1], 1.0]],
            blend_range: 1.0,
            alpha_exponent: 1.0,
            ..Default::default()
        };
        self.push_masking_overwrite(&info);
    }

    /// Ends the content and draws what `BufferedContainerDrawNode.DrawContents` does: the effect buffer (and the original) as
    /// quads over the container's rectangle, in the enclosing target and masks.
    pub fn buffered_end(&mut self) {
        let idx = self.buffered_stack.pop().expect("buffered_end without buffered_begin");
        self.pop_masking();
        self.cmds.push(Cmd::BufferEnd);
        let b = self.buffered[idx as usize];
        if b.rect[2] <= 0.0 || b.rect[3] <= 0.0 {
            return;
        }
        // DrawFrameBuffer(.., DrawRectangle, ..): the quad of the rectangle
        let (x, y, w, h) = (b.rect[0], b.rect[1], b.rect[2], b.rect[3]);
        let quad = Corners { tl: [x, y], tr: [x + w, y], bl: [x, y + h], br: [x + w, y + h] };
        let blit = |scene: &mut Scene, which: u8, colour: Corners<Color>, blend: Blend| {
            let mut q = UiQuad::new(UiTexture::White, quad, colour);
            q.blend = blend;
            scene.ui_quad(&q);
            if let Some(Cmd::Ui(u)) = scene.cmds.last_mut() {
                u.fb = Some(FbRef { region: idx, which });
            }
        };
        if b.draw_original && b.effect_in_front {
            blit(self, 0, b.colour, b.blend);
        }
        blit(self, b.effect_buffer(), b.effect_colour, b.effect_blend);
        if b.draw_original && !b.effect_in_front {
            // `SetBlend(effectBlending)` is still in force
            blit(self, 0, b.colour, b.effect_blend);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// GPU side.

/// One texture of a region: the frame buffer, its bind group for the UI shader (slot 0) and for the effect shaders.
pub(crate) struct FbTex {
    pub view: wgpu::TextureView,
    pub ui_group: wgpu::BindGroup,
    pub src_group: wgpu::BindGroup,
    _texture: wgpu::Texture,
    _mem: crate::gpu_mem::Tracked,
}

fn bytes([w, h]: [u32; 2]) -> u64 {
    crate::gpu_mem::texture_bytes(w, h, 4, 1)
}

impl FbTex {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat, src_bgl: &wgpu::BindGroupLayout, sampler: &wgpu::Sampler, size: [u32; 2], ui_group: &dyn Fn(&wgpu::TextureView) -> wgpu::BindGroup) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("osu-render frame buffer"),
            size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let src_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("osu-render effect source"),
            layout: src_bgl,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
            ],
        });
        let ui_group = ui_group(&view);
        FbTex { view, ui_group, src_group, _texture: texture, _mem: crate::gpu_mem::Tracked::new(crate::gpu_mem::Kind::FrameBuffers, bytes(size)) }
    }

    fn bytes(&self) -> u64 {
        bytes([self._texture.width(), self._texture.height()])
    }
}

/// The frame buffers of one container (`BufferedDrawNodeSharedData`): the main buffer and the two effect buffers.
#[derive(Default)]
pub(crate) struct FbEntry {
    pub size: [u32; 2],
    pub tex: [Option<FbTex>; 3],
    /// `SharedData.DrawVersion`: what the buffers hold; `None` until drawn.
    pub drawn: Option<u64>,
    pub last_frame: u64,
    /// The last frame its content was drawn in.
    redrawn: u64,
}

/// The blur and the grayscale pipeline, made when first asked for: a container without effects needs neither. A warm thread
/// (see `Pipelines::start`) makes them, at the latest [`Renderer::prewarm_ui_images`](crate::Renderer::prewarm_ui_images) does, before a play.
pub(crate) type Effects = Arc<LazyLock<[wgpu::RenderPipeline; 2], Box<dyn FnOnce() -> [wgpu::RenderPipeline; 2] + Send>>>;

pub(crate) struct BufferGpu {
    pub entries: HashMap<u64, FbEntry>,
    /// The container buffers are made ahead for ([`BufferGpu::reserve`]), those made and the sizes of those still to make.
    owner: u64,
    spares: Vec<([u32; 2], FbTex)>,
    ahead: Vec<[u32; 2]>,
    /// Buffers no container needs any more, on their way out (see [`BufferGpu::step`]).
    retired: VecDeque<FbTex>,
    format: wgpu::TextureFormat,
    pub effects: Effects,
    params_bgl: wgpu::BindGroupLayout,
    src_bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    pub params: GrowBuf,
    params_bg: Option<wgpu::BindGroup>,
}

/// Dynamic-offset stride of the effect parameter slots (an `EffectParams` with its precomputed blur weights).
pub(crate) const PARAM_STRIDE: u64 = 512;
/// Frames a container's buffers are kept without being drawn. Four frames covers a container hidden for a
/// blink (a menu page switch and back) without holding tens of megabytes of menu/pause blur buffers idle.
const KEEP_FRAMES: u64 = 4;
/// Frames without a change after which a container keeps only the buffers its blits read. The blurred background of a play is
/// drawn once: its main buffer and the first blur pass's would otherwise stay for the whole play, a screenful of pixels each.
const SETTLED_FRAMES: u64 = 240;
/// The most the buffers made ahead ever hold together. A size waits until it fits; one whose three buffers never do is not made ahead.
const RESERVE_BYTES: u64 = 64 << 20;
/// Past this many bytes of retired buffers more than one a frame goes: a container resized every frame (a dragged window edge) retires
/// three a frame, which would fill the memory.
const RETIRED_BYTES: u64 = 256 << 20;

impl BufferGpu {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let params_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("osu-render effect params"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true, min_binding_size: wgpu::BufferSize::new(std::mem::size_of::<EffectParams>() as u64) },
                count: None,
            }],
        });
        let src_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("osu-render effect source"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture { sample_type: wgpu::TextureSampleType::Float { filterable: true }, view_dimension: wgpu::TextureViewDimension::D2, multisampled: false },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry { binding: 1, visibility: wgpu::ShaderStages::FRAGMENT, ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering), count: None },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("osu-render effect layout"),
            bind_group_layouts: &[Some(&params_bgl), Some(&src_bgl)],
            immediate_size: 0,
        });
        let dev = device.clone();
        let effects: Effects = Arc::new(LazyLock::new(Box::new(move || {
            let module = dev.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("effects"), source: wgpu::ShaderSource::Wgsl(include_str!("effects.wgsl").into()) });
            // BlendingParameters.None: the pass replaces what is in the target
            [("osu-render blur", "fs_blur"), ("osu-render grayscale", "fs_gray")].map(|(label, entry)| dev.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some("vs_main"), compilation_options: Default::default(), buffers: &[] },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            }))
        })));
        // framework: the frame buffer's texture is filtered linearly and has no mipmaps
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("osu-render effect sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        BufferGpu {
            entries: HashMap::new(),
            owner: 0,
            spares: Vec::new(),
            ahead: Vec::new(),
            retired: VecDeque::new(),
            format,
            effects,
            params_bgl,
            src_bgl,
            sampler,
            params: GrowBuf::new(device, "effect params", wgpu::BufferUsages::UNIFORM),
            params_bg: None,
        }
    }

    pub fn params_replaced(&mut self) {
        self.params_bg = None;
    }

    /// Makes the parameter bind group when it is missing (after the buffer grew).
    pub fn ensure_params_group(&mut self, device: &wgpu::Device) {
        let (bgl, buf) = (&self.params_bgl, &self.params.buf);
        self.params_bg.get_or_insert_with(|| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("osu-render effect params"),
                layout: bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: buf, offset: 0, size: wgpu::BufferSize::new(std::mem::size_of::<EffectParams>() as u64) }),
                }],
            })
        });
    }

    pub fn params_group(&self) -> &wgpu::BindGroup {
        self.params_bg.as_ref().expect("effect params group made")
    }

    /// Makes (or resizes) the textures a region needs, or frees the ones it no longer does (see [`SETTLED_FRAMES`]), and marks
    /// the entry used this frame. `ui_group` makes the UI shader's bind
    /// group of a texture view.
    pub fn ensure(&mut self, device: &wgpu::Device, r: &Region, frame: u64, ui_group: &dyn Fn(&wgpu::TextureView) -> wgpu::BindGroup) {
        let max = device.limits().max_texture_dimension_2d;
        let size = r.size.map(|v| v.min(max));
        let own = r.id == self.owner;
        let e = self.entries.entry(r.id).or_default();
        e.last_frame = frame;
        if e.size != size {
            e.size = size;
            self.retired.extend(e.tex.iter_mut().filter_map(Option::take));
            e.drawn = None;
        }
        if e.drawn == Some(r.version) && (0..3).all(|k| !r.shown[k] || e.tex[k].is_some()) {
            if frame.saturating_sub(e.redrawn) > SETTLED_FRAMES {
                self.retired.extend(e.tex.iter_mut().zip(r.shown).filter_map(|(tex, shown)| if shown { None } else { tex.take() }));
            }
            return;
        }
        e.redrawn = frame;
        for (k, need) in r.needs.into_iter().enumerate() {
            if need && e.tex[k].is_none() {
                let ahead = self.spares.iter().position(|(owned, _)| own && *owned == size).map(|i| self.spares.swap_remove(i).1);
                e.tex[k] = Some(ahead.unwrap_or_else(|| FbTex::new(device, self.format, &self.src_bgl, &self.sampler, size, ui_group)));
                // a fresh texture has nothing in it
                e.drawn = None;
                self.ahead.retain(|s| !own || *s != size);
            }
        }
    }

    /// Retires the buffers of containers that were not drawn for a while.
    pub fn evict(&mut self, frame: u64) {
        let gone = self.entries.extract_if(|_, e| frame.saturating_sub(e.last_frame) > KEEP_FRAMES);
        self.retired.extend(gone.flat_map(|(_, e)| e.tex.into_iter().flatten()));
    }

    /// See [`Renderer::reserve_frame_buffers`](crate::Renderer::reserve_frame_buffers). Buffers already made for one of `sizes` stay.
    pub fn reserve(&mut self, max: u32, id: u64, sizes: &[[u32; 2]]) {
        self.owner = id;
        self.ahead = sizes.iter().map(|s| s.map(|v| v.min(max))).filter(|s| 3 * bytes(*s) <= RESERVE_BYTES).flat_map(|s| [s; 3]).collect();
        let ahead = &mut self.ahead;
        let unused = self.spares.extract_if(.., |(size, _)| ahead.iter().position(|s| s == size).map(|i| ahead.remove(i)).is_none());
        self.retired.extend(unused.map(|(_, tex)| tex));
    }

    /// Once per frame: makes one buffer ahead and frees one retired one, as several in one frame cost it up to 2 ms.
    pub fn step(&mut self, device: &wgpu::Device, ui_group: &dyn Fn(&wgpu::TextureView) -> wgpu::BindGroup) {
        let mut waiting: u64 = self.retired.iter().map(FbTex::bytes).sum();
        while let Some(tex) = self.retired.pop_front() {
            waiting -= tex.bytes();
            if waiting <= RETIRED_BYTES { break }
        }
        let Some(&size) = self.ahead.first() else { return };
        if self.spares.iter().map(|(_, tex)| tex.bytes()).sum::<u64>() + bytes(size) <= RESERVE_BYTES {
            self.ahead.remove(0);
            self.spares.push((size, FbTex::new(device, self.format, &self.src_bgl, &self.sampler, size, ui_group)));
        }
    }
}
