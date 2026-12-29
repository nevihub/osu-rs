//! The renderer's pipelines and when they are made. Making one compiles its shaders (Windows' FXC needs 30 to 300 ms for each
//! of ours) and nothing is drawn before, so on DX12 and Metal they are made side by side on threads that start as soon as the
//! GPU device exists, while the window and the library still open.
use super::*;
use std::sync::mpsc;
use std::thread::JoinHandle;

/// The layout of the renderer's own bind group: the globals, the glyph page, the sampler and the picture pages.
fn base_layout(device: &wgpu::Device, shape_pages_per_set: u32) -> wgpu::BindGroupLayout {
    let vis = wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT;
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("osu-render bgl"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: vis,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ]
        .into_iter()
        .chain((0..shape_pages_per_set).map(|k| wgpu::BindGroupLayoutEntry {
            binding: 3 + k,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }))
        .collect::<Vec<_>>(),
    })
}

/// The shape pipelines: with the frame's depth attachment, and flat without one.
fn shape_pipelines(device: &wgpu::Device, format: wgpu::TextureFormat, pl: &wgpu::PipelineLayout, shape_pages_per_set: u32) -> Pair {
    let shapes_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("shapes"),
        source: wgpu::ShaderSource::Wgsl(shapes_shader_source(shape_pages_per_set).into()),
    });
    let shape_attrs = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4];
    let shape_layout = wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<ShapeInst>() as u64,
        step_mode: wgpu::VertexStepMode::Instance,
        attributes: &shape_attrs,
    };
    // Premultiplied alpha, which also lets one pipeline draw additive shapes (output alpha 0).
    let shape_target = [Some(wgpu::ColorTargetState {
        format,
        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
        write_mask: wgpu::ColorWrites::ALL,
    })];
    let pipeline = |label, depth_stencil| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(pl),
            vertex: wgpu::VertexState {
                module: &shapes_mod,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(shape_layout.clone())],
            },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shapes_mod,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &shape_target,
            }),
            multiview_mask: None,
            cache: None,
        })
    };
    let depth = wgpu::DepthStencilState {
        format: DEPTH_FORMAT,
        depth_write_enabled: Some(false),
        depth_compare: Some(wgpu::CompareFunction::Always),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    };
    // The flat one has no depth attachment, for frames with no sliders (no depth clear then).
    [pipeline("shapes", Some(depth)), pipeline("shapes flat", None)]
}

/// The slider pipelines: the depth pass, then the colour pass.
fn slider_pipelines(device: &wgpu::Device, format: wgpu::TextureFormat, pl: &wgpu::PipelineLayout) -> Pair {
    let slider_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("slider"),
        source: wgpu::ShaderSource::Wgsl(include_str!("../slider.wgsl").into()),
    });

    // Sliders output straight alpha.
    let color_target = [Some(wgpu::ColorTargetState {
        format,
        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
        write_mask: wgpu::ColorWrites::ALL,
    })];
    // The colour pass of a slider also uses the stencil buffer as a "shaded once" mark: it only passes
    // where the stencil differs from this slider's reference value and then writes that value, so two
    // fragments with (nearly) equal depth cannot both blend into the same pixel.
    let once = wgpu::StencilFaceState {
        compare: wgpu::CompareFunction::NotEqual,
        fail_op: wgpu::StencilOperation::Keep,
        depth_fail_op: wgpu::StencilOperation::Keep,
        pass_op: wgpu::StencilOperation::Replace,
    };
    let depth_state = |write: bool, cmp: wgpu::CompareFunction, mark: bool| wgpu::DepthStencilState {
        format: DEPTH_FORMAT,
        depth_write_enabled: Some(write),
        depth_compare: Some(cmp),
        stencil: if mark {
            wgpu::StencilState { front: once, back: once, read_mask: 0xff, write_mask: 0xff }
        } else {
            wgpu::StencilState::default()
        },
        bias: wgpu::DepthBiasState::default(),
    };
    let vert_attrs = wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32x2, 3 => Float32];
    let inst_attrs = wgpu::vertex_attr_array![4 => Float32x4, 5 => Float32x2, 6 => Float32x2, 7 => Float32x2, 8 => Float32x4, 9 => Float32x4, 10 => Float32x4, 11 => Float32x4];
    let slider_buffers = [
        Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<SliderVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &vert_attrs,
        }),
        Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<SliderInst>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &inst_attrs,
        }),
    ];
    let slider_pipeline = |label: &'static str, entry: &'static str, write: bool, cmp, mark: bool, targets: &[Option<wgpu::ColorTargetState>]| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(pl),
            vertex: wgpu::VertexState {
                module: &slider_mod,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &slider_buffers,
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(depth_state(write, cmp, mark)),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &slider_mod,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                targets,
            }),
            multiview_mask: None,
            cache: None,
        })
    };
    // Same attachments as the colour pass, but no colour is written.
    let no_color_write =
        [Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::empty() })];
    let depth =
        slider_pipeline("slider depth", "fs_depth", true, wgpu::CompareFunction::Less, false, &no_color_write);
    let color =
        slider_pipeline("slider color", "fs_color", false, wgpu::CompareFunction::LessEqual, true, &color_target);
    [depth, color]
}

type Pair = [wgpu::RenderPipeline; 2];

/// A pipeline set being made, for one surface format.
pub(super) struct Pipelines {
    pub format: wgpu::TextureFormat,
    pub bgl: wgpu::BindGroupLayout,
    pub allow_premul: bool,
    shapes: Job<Pair>,
    sliders: Job<Pair>,
    /// The UI state, handed over before its pipelines are done; `None` where the frame thread makes each on first use.
    ui: Option<mpsc::Receiver<(UiGpu, BufferGpu)>>,
    ui_threads: Vec<JoinHandle<()>>,
}

/// Work under way on a thread, or left for whoever asks for it.
enum Job<T> {
    Running(JoinHandle<T>),
    Later(Box<dyn FnOnce() -> T + Send>),
}

impl<T: Send + 'static> Job<T> {
    fn new(name: &str, threads: bool, work: impl FnOnce() -> T + Send + 'static) -> Self {
        if threads { Job::Running(std::thread::Builder::new().name(name.into()).spawn(work).expect("spawn a pipeline thread")) } else { Job::Later(Box::new(work)) }
    }

    fn take(self) -> T {
        match self {
            Job::Running(h) => h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)),
            Job::Later(work) => work(),
        }
    }
}

impl Pipelines {
    /// Starts the set. `threads` as [`ui_pipeline_thread`] says; without them [`Self::take`] does the work.
    pub fn start(device: &wgpu::Device, format: wgpu::TextureFormat, threads: bool, adapter: wgpu::DeviceType) -> Self {
        // lazer: BlendingParameters.cs BlendingParameters.ApplyDefaultToInherited uses source alpha.
        // On Windows and Mesa software rendering a shader-side multiply rounds differently
        // on UNORM targets. Use the same blend for individual quads and compact sprite runs.
        let allow_premul = !(cfg!(windows) || cfg!(target_os = "linux") && adapter == wgpu::DeviceType::Cpu);
        let (ui_pages, shape_pages) = page_sets(device.limits().max_sampled_textures_per_shader_stage);
        let bgl = base_layout(device, shape_pages);
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("osu-render layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let (d, l) = (device.clone(), pl.clone());
        let shapes = Job::new("shape-pipelines", threads, move || shape_pipelines(&d, format, &l, shape_pages));
        let d = device.clone();
        let sliders = Job::new("slider-pipelines", threads, move || slider_pipelines(&d, format, &pl));
        let mut ui_threads = Vec::new();
        let ui = threads.then(|| {
            let (tx, rx) = mpsc::channel();
            let (ui, fbs) = (UiGpu::new(device, format, &bgl, ui_pages, allow_premul), BufferGpu::new(device, format));
            for part in 0..crate::ui_gpu::WARM_PARTS.len() {
                // whichever thread is done first makes the effect pair
                let (pipes, effects) = (ui.pipes.clone(), fbs.effects.clone());
                ui_threads.extend(std::thread::Builder::new().name(format!("ui-pipelines-{part}")).spawn(move || { pipes.warm(part); std::sync::LazyLock::force(&effects); }));
            }
            let _ = tx.send((ui, fbs));
            rx
        });
        Pipelines { format, bgl, shapes, sliders, ui, ui_threads, allow_premul }
    }

    /// The shape and the slider pipelines (waits for them) and the UI state.
    pub fn take(self) -> (Pair, Pair, Option<mpsc::Receiver<(UiGpu, BufferGpu)>>) {
        (self.shapes.take(), self.sliders.take(), self.ui)
    }

    /// Waits for every thread of a set nobody will draw with: the process must not end inside the driver.
    pub fn finish(self) {
        for job in [self.shapes, self.sliders] {
            if let Job::Running(h) = job {
                let _ = h.join();
            }
        }
        for h in self.ui_threads {
            let _ = h.join();
        }
    }
}
