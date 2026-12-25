//! The picture behind a play.

use super::*;

/// lazer: `OsuScreenStack.setParallax` under `Player`
pub(super) const PLAY_PARALLAX: f32 = background::DEFAULT_PARALLAX_AMOUNT * background::PLAYER_PARALLAX;
const PLAY_BUFFER_ID: u64 = 0x4247_504c_4159_0000;

/// The player uses the same GPU filter as song select. Its picture survives
/// practice restarts and is returned to the renderer when the play detaches.
pub(crate) struct PlayBackground {
    pub(super) picture: Picture,
    blur: BlurAnimation,
    last: std::time::Instant,
    stack: background::BackgroundStack,
    /// The window size the renderer holds frame buffers for, made ahead for the fade from the loader's blur.
    pub(crate) reserved: Option<(u32, u32)>,
}

impl PlayBackground {
    pub(crate) fn upload(host: &mut Renderer, bytes: &[u8], size: [u32; 2], initial: f32) -> Option<Self> {
        let id = host.create_picture(bytes, size[0], size[1])?;
        let mut blur = BlurAnimation::default();
        blur.set_target(initial);
        Some(Self { picture: Picture { id, size }, blur, last: std::time::Instant::now(), stack: background::BackgroundStack::settled(PLAY_PARALLAX), reserved: None })
    }

    /// The play starts from the loader's blur `initial`: the fade to the player's own begins with the first frame drawn. Its frame
    /// buffers are made ahead ([`Renderer::reserve_frame_buffers`]); also called behind the loader, with the blur it is expected to have.
    pub(crate) fn begin(&mut self, host: &mut Renderer, initial: f32, user_blur: f32, cinema: bool) {
        self.blur = BlurAnimation::default();
        self.blur.set_target(initial);
        self.last = std::time::Instant::now();
        let mut fade = self.blur;
        fade.set_target(background::blur_target(0.0, user_blur, cinema));
        let (w, h) = host.size();
        let [_, _, w, h] = self.stack.rect([w as f32, h as f32]);
        let mut sizes = Vec::new();
        while !cinema && !fade.settled() {
            let (scale, sigma) = background::frame_buffer_blur(fade.value());
            let size = osu_render::frame_buffer_size([w, h], [scale; 2]);
            if osu_ui::tree::blur_kernel_size(sigma) > 0 && sizes.last() != Some(&size) { sizes.push(size) }
            fade.advance(1.0);
        }
        host.reserve_frame_buffers(PLAY_BUFFER_ID, &sizes);
        self.reserved = Some(host.size());
    }

    /// Lets go what is left of the buffers made ahead once the fade is over (or would be if the dim did not hide it by now), or when the
    /// window has another size.
    pub(crate) fn end_reserve(&mut self, host: &mut Renderer) {
        if self.reserved.is_some_and(|size| size != host.size() || self.blur_now().settled()) {
            self.reserved = None;
            host.reserve_frame_buffers(PLAY_BUFFER_ID, &[]);
        }
    }

    // lazer: BackgroundScreenBeatmap.cs DimmableBackground.UpdateVisuals
    pub(crate) fn current_blur(&self) -> f32 {
        self.blur_now().value()
    }

    fn blur_now(&self) -> BlurAnimation {
        let mut blur = self.blur;
        blur.advance(self.last.elapsed().as_secs_f64() * 1000.0);
        blur
    }

    pub(crate) fn release(self, host: &mut Renderer) {
        host.remove_picture(self.picture.id);
        host.reserve_frame_buffers(PLAY_BUFFER_ID, &[]);
    }

    // lazer: BackgroundScreenBeatmap.DimmableBackground.UpdateVisuals
    // The background is on the screen clock. Pausing, seeking or changing the
    // track rate must not stop, restart or accelerate a settings transition.
    pub(crate) fn draw(&mut self, scene: &mut Scene, window: [f32; 2], bright: f32, user_blur: f32, cinema: bool) {
        let now = std::time::Instant::now();
        let elapsed = (now - self.last).as_secs_f64() * 1000.0;
        self.blur.advance(elapsed);
        if crate::settings::presentation() == crate::settings::Presentation::Lazer {
            let pointer = crate::hub::pointer();
            self.stack.update(PLAY_PARALLAX, (pointer != [-1.0; 2]).then_some(pointer), window, elapsed);
        }
        self.last = now;
        self.blur.set_target(background::blur_target(0.0, user_blur, cinema));
        let sigma = if cinema { 0.0 } else { self.blur.value() };
        self.picture.draw(scene, window, [bright, bright, bright, 1.0], sigma, PLAY_BUFFER_ID, Some(&self.stack));
    }
}

#[cfg(test)]
#[path = "../../tests/it/play_background_tests.rs"]
mod tests;
