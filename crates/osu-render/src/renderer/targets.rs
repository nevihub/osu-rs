//! Render targets and page-set sizing: the depth and offscreen textures, and how many image pages one
//! bind-group set holds on this device (split from renderer.rs to keep it under the file-size budget).

use super::*;

/// Pages per bind-group set from the device's sampled-texture limit (at most 64 requested; see `required_limits`).
/// The limit counts every sampled texture of the pipeline layout, and the UI layout holds both systems' textures
/// (group 0: the glyph atlas and the shape pages; group 1: the UI pages), so the budget is split between them:
/// half and half less the atlas. A budget of 16 is exactly the old fixed sets (8 UI pages, 7 shape pages); 32
/// gives 16 and 15, 64 gives 32 and 15 (the shape set is capped at 15 pages: its shader is compiled on the
/// start-up thread, and a 31-way texture switch is slow work for the DX12 compiler; the UI shader's pipelines
/// are made on the warm thread). `OSU_RENDER_PAGES_PER_SET=N` caps the UI set (for measuring).
pub(super) fn page_sets(sampled_textures: u32) -> (u32, u32) {
    let cap = std::env::var("OSU_RENDER_PAGES_PER_SET").ok().and_then(|v| v.parse::<u32>().ok()).filter(|&n| n > 0);
    page_sets_capped(sampled_textures, cap)
}

pub(super) fn page_sets_capped(sampled_textures: u32, cap_override: Option<u32>) -> (u32, u32) {
    let budget = sampled_textures.clamp(1, 64);
    // The glyph atlas (group 0, slot 1) always takes one, and the shape set keeps at least one page.
    let shapes_default = (budget / 2).saturating_sub(1).clamp(1, 15);
    let ui_cap = budget.saturating_sub(1 + shapes_default).clamp(1, 32);
    let ui = cap_override.map_or(ui_cap, |n| n.clamp(1, ui_cap));
    let shapes = budget.saturating_sub(ui + 1).clamp(1, 15);
    (ui, shapes)
}

/// `shapes.wgsl` with `pages` image-page textures declared and switched over (see `page_sets`).
pub(super) fn shapes_shader_source(pages: u32) -> String {
    let mut decls = String::new();
    let mut cases = String::new();
    for k in 1..=pages {
        decls.push_str(&format!("@group(0) @binding({}) var page{k}: texture_2d<f32>;\n", k + 2));
        cases.push_str(&format!("        case {k}u: {{ return textureSampleLevel(page{k}, atlas_sampler, uv, 0.0); }}\n"));
    }
    include_str!("../shapes.wgsl").replace("//__SHAPE_TEXTURE_DECLS__", &decls).replace("//__SHAPE_SAMPLE_CASES__", &cases)
}

pub(super) fn depth_texture(device: &wgpu::Device, w: u32, h: u32) -> (wgpu::TextureView, Tracked) {
    let view = device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("osu-render depth"),
            size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&wgpu::TextureViewDescriptor::default());
    // Depth24PlusStencil8: 4 bytes a texel on most drivers
    (view, Tracked::new(Kind::Depth, texture_bytes(w, h, 4, 1)))
}

pub(super) fn ensure_depth(slot: &mut Option<(wgpu::TextureView, Tracked, [u32; 2])>, device: &wgpu::Device, size: [u32; 2]) {
    if slot.as_ref().is_none_or(|(_, _, s)| *s != size) {
        let (view, mem) = depth_texture(device, size[0], size[1]);
        *slot = Some((view, mem, size));
    }
}

pub(super) fn offscreen_target(device: &wgpu::Device, format: wgpu::TextureFormat, w: u32, h: u32) -> Target {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("osu-render offscreen"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    Target::Offscreen { texture, view, _mem: Tracked::new(Kind::Target, texture_bytes(w, h, 4, 1)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Set sizes follow the device's sampled-texture limit, capped at 32; a limit of 8 keeps the old 8-and-7 sets.
    #[test]
    fn page_sets_follow_the_sampled_texture_limit() {
        assert_eq!(page_sets_capped(16, None), (8, 7), "the old fixed sets");
        assert_eq!(page_sets_capped(32, None), (16, 15));
        assert_eq!(page_sets_capped(64, None), (32, 15), "the shape set is capped at 15 pages");
        assert_eq!(page_sets_capped(128, None), (32, 15), "the budget is capped at 64");
        assert_eq!(page_sets_capped(64, Some(8)), (8, 15), "the measuring cap wins, the shape set keeps the rest");
        for pages in [7u32, 15, 31] {
            let src = shapes_shader_source(pages);
            assert!(!src.contains("__SHAPE_"), "placeholder left for {pages}");
            assert!(src.contains(&format!("@binding({}) var page{pages}: texture_2d<f32>;", pages + 2)), "last page declared for {pages}");
        }
    }
}
