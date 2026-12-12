//! The frame texture of a rounded (screen-scaled) view and the quad that puts it on the surface.
use super::*;

impl Renderer {
    /// Makes the frame texture (a picture of the view rectangle's whole pixels and the surface's format that can be
    /// drawn into) and fills `composite` with the masked quad that puts the frame on the surface. Returns the
    /// texture's view. The scene is drawn at the view's fraction (see `record_pass`), so the texture holds exactly
    /// the `aw` x `ah` pixels the composite quad shows — sizing it to the whole surface drew into and sampled from
    /// texels no pixel ever shows.
    // lazer: osu.Game/Graphics/Containers/ScalingContainer.cs (the sizable container's `Masking` and `CornerRadius`), osu.Framework sh_Masking.h
    pub(super) fn prepare_rounded_frame(&mut self, composite: &mut Scene, view: [f32; 4], radius: f32) -> Option<wgpu::TextureView> {
        let (w, h) = (self.width, self.height);
        // the frame's float rectangle (x, y, vw, vh) and the whole pixels that hold it (x0, y0, aw, ah)
        let x = view[0].clamp(0.0, w as f32 - 1.0);
        let y = view[1].clamp(0.0, h as f32 - 1.0);
        let (vw, vh) = (view[2].clamp(1.0, w as f32 - x), view[3].clamp(1.0, h as f32 - y));
        let (x0, y0) = (x.floor(), y.floor());
        let (aw, ah) = (((x + vw).ceil() - x0).min(w as f32 - x0), ((y + vh).ceil() - y0).min(h as f32 - y0));
        let (fw, fh) = (aw as u32, ah as u32);
        let stale = self.frame_pic.as_ref().is_none_or(|(_, size)| *size != [fw, fh]);
        if stale {
            // the old size's depth attachment goes with the old frame texture; the new size's is made lazily
            // by the first pass that draws sliders into it (or by slider prewarm, see `ensure_frame_depth`)
            self.frame_depth = None;
            if let Some((id, _)) = self.frame_pic.take() {
                self.pictures[id as usize] = None;
            }
            let ui = self.ui_gpu.get_or_insert_with(|| UiGpu::new(&self.device, self.format, &self.bgl));
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("osu-render rounded frame"),
                size: wgpu::Extent3d { width: fw, height: fh, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let tv = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let group = ui.view_group(&self.device, &tv);
            let pic = PictureGpu { _mem: Tracked::new(Kind::Pictures, texture_bytes(fw, fh, 4, 1)), texture, size: [fw, fh], group, _view: tv };
            let index = match self.pictures.iter().position(Option::is_none) {
                Some(i) => {
                    self.pictures[i] = Some(pic);
                    i
                }
                None => {
                    self.pictures.push(Some(pic));
                    self.pictures.len() - 1
                }
            };
            if self.builder.picture_versions.len() <= index {
                self.builder.picture_versions.resize(index + 1, 0);
            }
            self.frame_pic = Some((index as u32, [fw, fh]));
        }
        let (id, _) = self.frame_pic?;
        let tv = self.pictures[id as usize].as_ref()?._view.clone();
        let info = MaskingInfo {
            screen_space_aabb: [x0 as i32, y0 as i32, aw as i32, ah as i32],
            masking_rect: [0.0, 0.0, vw, vh],
            to_masking_space: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [-x, -y, 1.0]],
            corner_radius: radius,
            corner_exponent: 2.0,
            blend_range: 1.0,
            alpha_exponent: 1.0,
            ..Default::default()
        };
        composite.push_masking(&info);
        let quad = Corners { tl: [x0, y0], tr: [x0 + aw, y0], bl: [x0, y0 + ah], br: [x0 + aw, y0 + ah] };
        let mut q = UiQuad::new(UiTexture::Picture(crate::PictureId(id)), quad, Corners::splat([1.0, 1.0, 1.0, 1.0]));
        // The texture is exactly the quad's pixels now: texel coordinate = screen offset from the quad's corner,
        // the same mapping the whole-surface texture had (uv * size), so sampling is unchanged.
        q.texture_rect = Some([0.0, 0.0, 1.0, 1.0]);
        q.blend = Blend::Alpha;
        composite.ui_quad(&q);
        composite.pop_masking();
        Some(tv)
    }

    /// Makes the frame texture's depth attachment if it has none yet; no frame texture, no attachment.
    pub(super) fn ensure_frame_depth(&mut self) {
        if let Some((_, size)) = self.frame_pic {
            ensure_depth(&mut self.frame_depth, &self.device, size);
        }
    }

    /// Drops the frame texture and its depth (scaling off); the next rounded frame makes them again.
    pub(super) fn release_rounded_frame(&mut self) {
        self.frame_depth = None;
        if let Some((id, _)) = self.frame_pic.take() && let Some(slot) = self.pictures.get_mut(id as usize) { *slot = None; }
    }
}
