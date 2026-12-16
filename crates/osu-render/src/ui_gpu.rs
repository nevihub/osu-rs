//! GPU side of the UI quads: the pipelines (framework `Mixture` and `Additive` blending), the UI atlas pages and their
//! bind groups, and the instance and mask buffers. Made the first time a frame draws a UI quad, so a program that
//! never draws one pays nothing (no shader, no pipeline, no memory).

use crate::builder::{PassParams, SpriteRunInst, UiInst, UiRect};
use crate::renderer::GrowBuf;
use crate::ui_atlas::{UiAtlas, MIP_LEVELS};

/// `ui.wgsl` with `pages` page textures declared and switched over: the count is the UI share of the device's
/// sampled-texture budget (at most 32), so a strong GPU binds many atlas pages in one set and rebinding group 1 mid-frame shrinks
/// with it; a weak one passes 8 and the shader is the one from before. The white pixel's slot is `pages` itself.
fn ui_shader_source(pages: u32) -> String {
    let mut decls = String::new();
    let mut sample = String::new();
    let mut page_px = String::new();
    for k in 0..pages {
        decls.push_str(&format!("@group(1) @binding({}) var ui{k}: texture_2d<f32>;\n", k + 1));
        sample.push_str(&format!("        case {k}u: {{ return textureSampleLevel(ui{k}, ui_sampler, uv, lod); }}\n"));
        page_px.push_str(&format!("        case {k}u: {{ return vec2<f32>(textureDimensions(ui{k})); }}\n"));
    }
    include_str!("ui.wgsl")
        .replace("//__UI_TEXTURE_DECLS__", &decls)
        .replace("//__UI_SAMPLE_CASES__", &sample)
        .replace("//__UI_PAGEPX_CASES__", &page_px)
        .replace("__WHITE_SLOT__", &pages.to_string())
}

/// The UI pipelines, made one by one on first use. Making a pipeline compiles its shaders and the driver's machine code in
/// `create_render_pipeline`; on the T480s (DX12) the twelve in a row took ~1.8 s, nearly all in the special shader's first
/// pipeline, and the first menu frame waited for all of them. A frame asks for the ones it draws; a helper thread (`warm`) makes the rest in the
/// background. Slot = `flat * 14 + mode` (modes 0..3 plain masked, 3..6 with a special shader, 6..9 the root-mask
/// fast path; each trio Mixture, Additive, None; 9 plain premul, 10 special premul, 11 nomask premul, 12 sprite-run premul or Windows mixture, 13 Windows sprite-run additive).
pub(crate) struct UiPipes {
    device: wgpu::Device,
    layout: wgpu::PipelineLayout,
    module: wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    slots: [std::sync::OnceLock<wgpu::RenderPipeline>; 28],
}

impl UiPipes {
    /// The pipeline for `mode` (0..14), for a pass with the frame's depth attachment, or `flat` without one (a buffered
    /// container's frame buffer). Makes it if no thread has; waits if another thread is making it right now.
    pub fn get(&self, flat: bool, mode: usize) -> &wgpu::RenderPipeline {
        debug_assert!(mode < 14, "ui mode {mode}");
        let i = usize::from(flat) * 14 + mode;
        self.slots[i].get_or_init(|| {
            let t = std::time::Instant::now();
            let p = self.make(flat, mode);
            if std::env::var_os("OSU_RENDER_TRACE").is_some() {
                println!("render-init: ui pipeline flat={flat} mode={mode} {:.1} ms on {:?}", t.elapsed().as_secs_f64() * 1000.0, std::thread::current().name());
            }
            p
        })
    }

    /// Makes every pipeline not made yet. The special shader's first pipeline goes first: on the T480s (DX12, FXC) it took
    /// 1.65 s where every other one took 1.4 - 3 ms, so it starts as early as possible while the main thread makes the cheap
    /// ones it draws itself. Then the menu's, the Triangles intro's frame-buffer pair (flat Mixture and flat None), the rest.
    pub fn warm(&self) {
        for i in [10, 9, 11, 12, 24, 23, 25, 26, 3, 0, 1, 6, 17, 14, 20, 8, 22, 2, 4, 5, 7, 15, 16, 18, 19, 21] {
            self.get(i >= 14, i % 14);
        }
        if cfg!(windows) {
            self.get(false, 13);
            self.get(true, 13);
        }
    }

    fn make(&self, flat: bool, mode: usize) -> wgpu::RenderPipeline {
        let device = &self.device;
        let ui_attrs = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Unorm16x4, 3 => Unorm16x4, 4 => Unorm16x4, 5 => Unorm16x4, 6 => Float32x4, 7 => Float32x4, 8 => Float32x4, 9 => Uint32, 10 => Uint32];
        let sprite_attrs = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32, 3 => Uint32];
        let buffers = if mode >= 12 {
            [Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<SpriteRunInst>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &sprite_attrs })]
        } else {
            [Some(wgpu::VertexBufferLayout { array_stride: std::mem::size_of::<UiInst>() as u64, step_mode: wgpu::VertexStepMode::Instance, attributes: &ui_attrs })]
        };
        // framework: BlendingParameters.Mixture and .Additive (source alpha; the alpha channel adds up).
        let one = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::One, operation: wgpu::BlendOperation::Add };
        // BlendingParameters.None: source One, destination Zero in both colour and alpha (the quad replaces what is under it).
        let replace = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::Zero, operation: wgpu::BlendOperation::Add };
        // Unified premultiplied Mixture + Additive for opaque main targets.
        let premul = wgpu::BlendComponent { src_factor: wgpu::BlendFactor::One, dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add };
        let (blend, name, vertex_entry, entry, special) = if mode >= 9 && !(cfg!(windows) && mode >= 12) {
            let (vertex_entry, entry, special) = match mode {
                12 => ("vs_sprite_run", "fs_nomask_pm", " sprite_run"),
                11 => ("vs_nomask", "fs_nomask_pm", " nomask"),
                10 => ("vs_main", "fs_main_pm", " special"),
                _ => ("vs_main", "fs_plain_pm", ""),
            };
            (wgpu::BlendState { color: premul, alpha: premul }, "premul", vertex_entry, entry, special)
        } else {
            let (dst, name) = match mode % 3 {
                0 => (wgpu::BlendFactor::OneMinusSrcAlpha, "mixture"),
                1 => (wgpu::BlendFactor::One, "additive"),
                _ => (wgpu::BlendFactor::Zero, "none"),
            };
            let blend = match dst {
                wgpu::BlendFactor::Zero => wgpu::BlendState { color: replace, alpha: replace },
                _ => wgpu::BlendState { color: wgpu::BlendComponent { src_factor: wgpu::BlendFactor::SrcAlpha, dst_factor: dst, operation: wgpu::BlendOperation::Add }, alpha: one },
            };
            let (vertex_entry, entry, special) = match mode {
                // Keep compact runs on the same fixed-function blend as their individual Windows quads.
                12 | 13 => ("vs_sprite_run", "fs_nomask", " sprite_run"),
                6.. => ("vs_nomask", "fs_nomask", " nomask"),
                3.. => ("vs_main", "fs_main", " special"),
                _ => ("vs_main", "fs_plain", ""),
            };
            (blend, name, vertex_entry, entry, special)
        };
        let label = format!("ui {name}{special}{}", if flat { " flat" } else { "" });
        let target = [Some(wgpu::ColorTargetState { format: self.format, blend: Some(blend), write_mask: wgpu::ColorWrites::ALL })];
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(&label),
            layout: Some(&self.layout),
            vertex: wgpu::VertexState { module: &self.module, entry_point: Some(vertex_entry), compilation_options: Default::default(), buffers: &buffers },
            primitive: wgpu::PrimitiveState::default(),
            // The frame's render pass has a depth/stencil attachment (the slider passes); quads neither test nor write it.
            depth_stencil: (!flat).then(|| wgpu::DepthStencilState {
                format: crate::renderer::DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::Always),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState { module: &self.module, entry_point: Some(entry), compilation_options: Default::default(), targets: &target }),
            multiview_mask: None,
            cache: None,
        })
    }
}

pub(crate) struct UiGpu {
    pub atlas: UiAtlas,
    /// Pages one bind group shows (the UI share of the sampled-texture budget, at most 32).
    pages_per_set: u32,
    pages_bgl: wgpu::BindGroupLayout,
    masks_bgl: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    dummy_view: wgpu::TextureView,
    /// The eighteen pipelines, each made the first time it is asked for (see `UiPipes`).
    pub pipes: std::sync::Arc<UiPipes>,
    pass_bgl: wgpu::BindGroupLayout,
    /// `PassParams` slots (`builder::PASS_STRIDE` apart), read with a dynamic offset.
    pub pass_buf: GrowBuf,
    pass_bg: Option<wgpu::BindGroup>,
    /// Last uploaded pass params; when equal to `builder.passes` we skip re-uploading `pass_buf`.
    pub last_passes: Vec<PassParams>,
    sets: Vec<Option<wgpu::BindGroup>>,
    pub inst_buf: GrowBuf,
    pub sprite_run_buf: GrowBuf,
    pub mask_buf: GrowBuf,
    mask_bg: Option<wgpu::BindGroup>,
    /// Length and 128-bit hash of the last uploaded `mask_buf` bytes; skips re-uploading when unchanged.
    pub last_masks_sig: (usize, u64, u64),
}

impl UiGpu {
    /// `group0` is the renderer's own bind group layout (its binding 0, the globals, is the only one the shader reads).
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, group0: &wgpu::BindGroupLayout, pages_per_set: u32) -> Self {
        let pages_per_set = pages_per_set.max(1);
        // Visible in the vertex stage too: it asks each page's size (`textureDimensions`) once per vertex and
        // passes it flat to the fragment stage, instead of the fragment switching over it per pixel.
        let tex_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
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
        entries.extend((0..pages_per_set).map(|k| tex_entry(1 + k)));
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
            source: wgpu::ShaderSource::Wgsl(ui_shader_source(pages_per_set).into()),
        });
        let pipes = std::sync::Arc::new(UiPipes { device: device.clone(), layout, module, format, slots: Default::default() });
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
            pages_per_set,
            pages_bgl,
            masks_bgl,
            sampler,
            dummy_view,
            pipes,
            pass_bgl,
            pass_buf: GrowBuf::new(device, "ui pass params", wgpu::BufferUsages::UNIFORM),
            pass_bg: None,
            last_passes: Vec::new(),
            sets: Vec::new(),
            inst_buf: GrowBuf::new(device, "ui instances", wgpu::BufferUsages::VERTEX),
            sprite_run_buf: GrowBuf::new(device, "ui sprite runs", wgpu::BufferUsages::VERTEX),
            mask_buf: GrowBuf::new(device, "ui masks", wgpu::BufferUsages::STORAGE),
            mask_bg: None,
            last_masks_sig: (0, 0, 0),
        }
    }

    /// Notes the final page bounds for a known batch (see [`UiAtlas::presize_batch`]); standalones are skipped.
    pub fn presize_images(&mut self, device: &wgpu::Device, images: &[crate::UiImage]) {
        let rects: Vec<_> = images.iter().filter_map(|img| crate::registry::ui_image_data(img.0)).filter(|d| d.place.page != crate::ui_place::STANDALONE).map(|d| (d.place.page, crate::ui_atlas::block_rect((d.place.x as usize, d.place.y as usize, d.w as usize, d.h as usize)))).collect();
        if !rects.is_empty() { self.atlas.presize_batch(device, &rects); }
    }

    /// Packs a registered picture into the atlas and records where it is.
    pub fn upload_image(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, rects: &mut Vec<Option<UiRect>>, handle: u32) {
        let Some(data) = crate::registry::ui_image_data(handle) else { return };
        let Some((rect, fresh)) = self.atlas.add(device, queue, &data) else { return };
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
        if let Some(g) = self.sets.get_mut(page / self.pages_per_set as usize) {
            *g = None;
        }
    }

    /// The bind groups the frame needs, made when missing: one per set of pages, and the masks.
    pub fn ensure_bind_groups(&mut self, device: &wgpu::Device, sets_needed: usize) {
        let want = self.atlas.page_count().div_ceil(self.pages_per_set as usize).max(sets_needed).max(1);
        if self.sets.len() < want {
            self.sets.resize_with(want, || None);
        }
        for k in 0..want {
            if self.sets[k].is_some() {
                continue;
            }
            let views: Vec<&wgpu::TextureView> = (0..self.pages_per_set as usize)
                .map(|j| self.atlas.pages.get(k * self.pages_per_set as usize + j).and_then(Option::as_ref).map_or(&self.dummy_view, |p| &p.view))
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
        entries.extend((0..self.pages_per_set).map(|j| wgpu::BindGroupEntry {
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

#[cfg(test)]
mod tests {
    use super::ui_shader_source;

    /// The generated shader declares exactly the set's pages, switches over them, and leaves no placeholder.
    #[test]
    fn the_ui_shader_is_generated_for_the_sets_page_count() {
        for pages in [8u32, 16, 32] {
            let src = ui_shader_source(pages);
            assert!(!src.contains("__UI_") && !src.contains("__WHITE_SLOT__"), "placeholder left for {pages}");
            assert!(src.contains(&format!("@binding({pages}) var ui{}: texture_2d<f32>;", pages - 1)), "last page declared for {pages}");
            assert!(src.contains(&format!("const WHITE_SLOT: u32 = {pages}u;")), "white slot for {pages}");
            assert!(src.contains(&format!("case {}u: {{ return textureSampleLevel(ui{}, ui_sampler, uv, lod); }}", pages - 1, pages - 1)), "sample case for {pages}");
        }
    }
}
