//! The picture behind a play (`lazer_select/play_background.rs`).

use super::*;

/// The whole fade from the loader's blur at 1080p, in the buffers made ahead and in ones made in place: the same pixels.
#[test]
fn the_fade_into_a_play_draws_the_same_in_buffers_made_ahead() {
    let rgba: Vec<u8> = (0..1280 * 720u32).flat_map(|i| [(i % 1280 / 5) as u8, (i / 1280 / 3) as u8, (i % 7 * 36) as u8, 255]).collect();
    let mut plays = [true, false].map(|ahead| {
        let mut r = pollster::block_on(Renderer::new_offscreen(1920, 1080, osu_render::RenderConfig::default())).unwrap();
        let mut play = PlayBackground::upload(&mut r, &rgba, [1280, 720], 0.0).unwrap();
        if ahead { play.begin(&mut r, background::LOADER_BLUR, 0.0, false) }
        for _ in 0..12 { r.render(&Scene::new()).unwrap(); }
        (r, play)
    });
    assert_eq!(osu_render::gpu_memory().frame_buffers, 4 * 3 * (1239 * 697 + 1652 * 930 + 2065 * 1162), "the three sizes the fade steps through");
    let mut blur = BlurAnimation::default();
    blur.set_target(background::LOADER_BLUR);
    blur.set_target(0.0);
    for ms in (0..=800).step_by(20) {
        let [ahead, plain] = plays.each_mut().map(|(r, play)| {
            let mut scene = Scene::new();
            scene.set_window_space(true);
            play.picture.draw(&mut scene, [1920.0, 1080.0], [0.7, 0.7, 0.7, 1.0], blur.value(), PLAY_BUFFER_ID, Some(&play.stack));
            r.render(&scene).unwrap();
            r.read_pixels().unwrap()
        });
        assert!(ahead == plain, "{ms} ms into the fade");
        blur.advance(20.0);
    }
}
