//! GPU side of the UI quads: the pipelines (framework `Mixture` and `Additive` blending), the UI atlas pages and their
//! bind groups, and the instance and mask buffers. Made the first time a frame draws a UI quad, so a program that
//! never draws one pays nothing (no shader, no pipeline, no memory).

use crate::builder::{PassParams, UiInst, UiRect};
use crate::renderer::GrowBuf;
use crate::ui_atlas::{UiAtlas, MIP_LEVELS, PAGES_PER_SET};

pub(crate) struct UiGpu {
    pub atlas: UiAtlas,
    pages_bgl: wgpu::BindGroupLayout,
    masks_bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    dummy_view: wgpu::TextureView,
    /// `[Mixture, Additive]`, for a pass with the frame's depth attachment.
    pub pipelines: [wgpu::RenderPipeline; 11],
    /// The same without a depth attachment (a buffered container's frame buffer).
    pub pipelines_flat: [wgpu::RenderPipeline; 11],
    pass_bgl: wgpu::BindGroupLayout,
    /// `PassParams` slots (`builder::PASS_STRIDE` apart), read with a dynamic offset.
    pub pass_buf: GrowBuf,
    pass_bg: Option<wgpu::BindGroup>,
    /// Last uploaded pass params; when equal to `builder.passes` we skip re-uploading `pass_buf`.
    pub last_passes: Vec<PassParams>,
    sets: Vec<Option<wgpu::BindGroup>>,
    pub inst_buf: GrowBuf,
    pub mask_buf: GrowBuf,
    mask_bg: Option<wgpu::BindGroup>,
    /// Length and 128-bit hash of the last uploaded `mask_buf` bytes; skips re-uploading when unchanged.
    pub last_masks_sig: (usize, u64, u64),
}

impl UiGpu {
    /// `group0` is the renderer's own bind group layout (its binding 0, the globals, is the only one the shader reads).
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, group0: &wgpu::BindGroupLayout) -> Self {
        let tex_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let mut entries = vec![wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        }];
        entries.extend((0..PAGES_PER_SET).map(|k| tex_entry(1 + k)));
        let pages_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("osu-render ui pages"), entries: &entries });
        let masks_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("osu-render ui masks"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });
        let pass_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("osu-render ui pass"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: true, min_binding_size: wgpu::BufferSize::new(std::mem::size_of::<crate::builder::PassParams>() as u64) },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("osu-render ui layout"),
            bind_group_layouts: &[Some(group0), Some(&pages_bgl), Some(&masks_bgl), Some(&pass_bgl)],
            immediate_size: 0,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ui"),
            source: wgpu::ShaderSource::Wgsl(include_str!("ui.wgsl").into()),
        });
        let attrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Unorm16x4, 3 => Unorm16x4, 4 => Unorm16x4, 5 => Unorm16x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4, 9 => Uint32];
        let buffers = [Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<UiInst>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &attrs })];
        // framework: BlendingParameters.Mixture and .Additive (source alpha; the alpha channel adds up).
        let one = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
        // BlendingParameters.None: source One, destination Zero in both colour and alpha (the quad replaces what is under it).
        let replace = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::Zero, operation: wgpu::BlendOperation::Add };
        let blend = |src: wgpu::BlendFactor, dst: wgpu::BlendFactor| match dst {
            wgpu::BlendFactor::Zero => wgpu::BlendState { color: replace, alpha: replace },
            _ => wgpu::BlendState { color: wgpu::BlendComponent { src_factor: src, dst_factor: dst, operation: wgpu::BlendOperation::Add }, alpha: one },
        };
        let make = |label: &'static str, dst: wgpu::BlendFactor, depth: bool, entry: &'static str, vertex: &'static str| {
            let target = [Some(wgpu::ColorTargetState { format, blend: Some(blend(wgpu::BlendFactor::SrcAlpha, dst)), write_mask: wgpu::ColorWrites::ALL })];
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState { module: &module, entry_point: Some(vertex), compilation_options: Default::default(), buffers: &buffers },
                primitive: wgpu::PrimitiveState::default(),
                // The frame's render pass has a depth/stencil attachment (the slider passes); quads neither test nor write it.
                depth_stencil: depth.then(|| wgpu::DepthStencilState {
                    format: crate::renderer::DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Always),
                    stencil: wgpu::StencilState::default(),
                    bias: wgpu::DepthBiasState::default(),
                }),
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState { module: &module, entry_point: Some(entry), compilation_options: Default::default(), targets: &target }),
                multiview_mask: None,
                cache: None,
            })
        };
        let all = |depth: bool| {
            let (mix, add, none) = (wgpu::BlendFactor::OneMinusSrcAlpha, wgpu::BlendFactor::One, wgpu::BlendFactor::Zero);
            [
                make("ui mixture", mix, depth, "fs_plain", "vs_main"),
                make("ui additive", add, depth, "fs_plain", "vs_main"),
                make("ui none", none, depth, "fs_plain", "vs_main"),
                make("ui mixture special", mix, depth, "fs_main", "vs_main"),
                make("ui additive special", add, depth, "fs_main", "vs_main"),
                make("ui none special", none, depth, "fs_main", "vs_main"),
                make("ui mixture unmasked", mix, depth, "fs_plain_unmasked", "vs_main"),
                make("ui additive unmasked", add, depth, "fs_plain_unmasked", "vs_main"),
                make("ui none unmasked", none, depth, "fs_plain_unmasked", "vs_main"),
                make("ui mixture ring", mix, depth, "fs_plain_unmasked", "vs_ring"),
                make("ui additive ring", add, depth, "fs_plain_unmasked", "vs_ring"),
            ]
        };
        let (pipelines, pipelines_flat) = (all(true), all(false));
        // framework: the texture sampler (linear, linear mipmaps, clamp), mip levels 0..MAX_MIPMAP_LEVELS.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("osu-render ui sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            lod_min_clamp: 0.0,
            lod_max_clamp: (MIP_LEVELS - 1) as f32,
            ..Default::default()
        });
        let dummy_view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("osu-render ui empty page"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        UiGpu {
            atlas: UiAtlas::default(),
            pages_bgl,
            masks_bgl,
            sampler,
            dummy_view,
            pipelines,
            pipelines_flat,
            pass_bgl,
            pass_buf: GrowBuf::new(device, "ui pass params", wgpu::BufferUsages::UNIFORM),
            pass_bg: None,
            last_passes: Vec::new(),
            sets: Vec::new(),
            inst_buf: GrowBuf::new(device, "ui instances", wgpu::BufferUsages::VERTEX),
            mask_buf: GrowBuf::new(device, "ui masks", wgpu::BufferUsages::STORAGE),
            mask_bg: None,
            last_masks_sig: (0, 0, 0),
        }
    }

    /// Packs a registered picture into the atlas and records where it is.
    pub fn upload_image(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, rects: &mut Vec<Option<UiRect>>, handle: u32) {
        let Some(data) = crate::registry::ui_image_data(handle) else { return };
        let Some((mut rect, fresh)) = self.atlas.add(device, queue, &data) else { return };
        rect.hole = transparent_hole(&data.rgba, data.w, data.h);
        drop(data);
        crate::registry::ui_image_uploaded(handle);
        if rects.len() <= handle as usize {
            rects.resize(handle as usize + 1, None);
        }
        rects[handle as usize] = Some(rect);
        if let Some(page) = fresh {
            // the page's texture was made or made again: every picture on it is divided by the new size
            for r in rects.iter_mut().flatten().filter(|r| r.page == rect.page) {
                r.page_px = rect.page_px;
            }
            self.invalidate_set(page);
        }
    }

    /// Frees a picture of the atlas (its page goes when it was the last on it).
    pub fn remove_image(&mut self, rects: &mut [Option<UiRect>], handle: u32) -> bool {
        let Some(slot) = rects.get_mut(handle as usize) else { return false };
        let Some(r) = slot.take() else { return false };
        if let Some(page) = self.atlas.remove(r.page) {
            self.invalidate_set(page);
        }
        true
    }

    fn invalidate_set(&mut self, page: usize) {
        if let Some(g) = self.sets.get_mut(page / PAGES_PER_SET as usize) {
            *g = None;
        }
    }

    /// The bind groups the frame needs, made when missing: one per set of pages, and the masks.
    pub fn ensure_bind_groups(&mut self, device: &wgpu::Device, sets_needed: usize) {
        let want = self.atlas.page_count().div_ceil(PAGES_PER_SET as usize).max(sets_needed).max(1);
        if self.sets.len() < want {
            self.sets.resize_with(want, || None);
        }
        for k in 0..want {
            if self.sets[k].is_some() {
                continue;
            }
            let views: Vec<&wgpu::TextureView> = (0..PAGES_PER_SET as usize)
                .map(|j| self.atlas.pages.get(k * PAGES_PER_SET as usize + j).and_then(Option::as_ref).map_or(&self.dummy_view, |p| &p.view))
                .collect();
            let mut entries = vec![wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Sampler(&self.sampler) }];
            entries.extend(views.iter().enumerate().map(|(j, v)| wgpu::BindGroupEntry { binding: 1 + j as u32, resource: wgpu::BindingResource::TextureView(v) }));
            self.sets[k] = Some(device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("osu-render ui pages"), layout: &self.pages_bgl, entries: &entries }));
        }
        if self.pass_bg.is_none() {
            self.pass_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("osu-render ui pass"),
                layout: &self.pass_bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer: &self.pass_buf.buf, offset: 0, size: wgpu::BufferSize::new(std::mem::size_of::<crate::builder::PassParams>() as u64) }),
                }],
            }));
        }
        if self.mask_bg.is_none() {
            self.mask_bg = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("osu-render ui masks"),
                layout: &self.masks_bgl,
                entries: &[wgpu::BindGroupEntry { binding: 0, resource: self.mask_buf.buf.as_entire_binding() }],
            }));
        }
    }

    /// A bind group that shows `view` as the page of slot 0 (a frame buffer drawn as a quad).
    pub fn view_group(&self, device: &wgpu::Device, view: &wgpu::TextureView) -> wgpu::BindGroup {
        let mut entries = vec![wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::Sampler(&self.sampler) }];
        entries.extend((0..PAGES_PER_SET).map(|j| wgpu::BindGroupEntry {
            binding: 1 + j,
            resource: wgpu::BindingResource::TextureView(if j == 0 { view } else { &self.dummy_view }),
        }));
        device.create_bind_group(&wgpu::BindGroupDescriptor { label: Some("osu-render ui frame buffer"), layout: &self.pages_bgl, entries: &entries })
    }

    /// The pass parameter buffer was replaced by a bigger one.
    pub fn pass_replaced(&mut self) {
        self.pass_bg = None;
    }

    pub fn pass(&self) -> &wgpu::BindGroup {
        self.pass_bg.as_ref().expect("ui pass made")
    }

    /// The mask buffer was replaced by a bigger one.
    pub fn masks_replaced(&mut self) {
        self.mask_bg = None;
    }

    pub fn set(&self, k: u32) -> &wgpu::BindGroup {
        self.sets[k as usize].as_ref().expect("ui set made")
    }

    pub fn masks(&self) -> &wgpu::BindGroup {
        self.mask_bg.as_ref().expect("ui masks made")
    }
}

/// The radius in texels of the disc around the centre of an RGBA8 picture in which every texel has alpha 0, or 0 when the picture
/// is too big, too far from square, or has no hole of at least a quarter of its half size (the approach circle's ring has).
/// Distances are to the nearest point of a texel with alpha above 0, so the disc touches none.
fn transparent_hole(rgba: &[u8], w: u32, h: u32) -> f32 {
    if !(16..=512).contains(&w) || !(16..=512).contains(&h) || w.max(h) > 2 * w.min(h) || rgba.len() < (w * h * 4) as usize {
        return 0.0;
    }
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    let need = w.min(h) as f32 / 8.0;
    let mut best = f32::MAX;
    for y in 0..h {
        let dy = ((y as f32 + 0.5 - cy).abs() - 0.5).max(0.0);
        for x in 0..w {
            if rgba[((y * w + x) * 4 + 3) as usize] == 0 {
                continue;
            }
            let dx = ((x as f32 + 0.5 - cx).abs() - 0.5).max(0.0);
            best = best.min(dx.hypot(dy));
            if best < need {
                return 0.0;
            }
        }
    }
    if best == f32::MAX { 0.0 } else { best }
}
