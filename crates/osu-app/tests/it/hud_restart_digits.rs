//! The HUD's score and combo digits are drawn from the first frame of a play that was restarted: a restart resets the judge (the HUD
//! builds its tree again) and the glyph pictures of the counters must still have their atlas copies, not draw as empty boxes.

use osu_app::frame::compose;
use osu_app::hud::{HudInfo, PracticeView};
use osu_app::input::{InputFrame, Judging};
use osu_app::lazer_hud::{LazerHud, PlayView};
use osu_app::legacy::overlay::{KeyOverlay, ModList};
use osu_app::play::PlayMode;
use osu_app::playfield::{DrawCtx, Playfield};
use osu_app::skin::Assets;
use osu_core::{load_playable, Mods};
use osu_lazer::hud::HudSkin;
use osu_render::{RenderConfig, Renderer, Scene};
use std::path::Path;
use std::sync::Arc;

const WINDOW: [f32; 2] = [1280.0, 720.0];

fn info(t: f64) -> HudInfo {
    HudInfo {
        fail_ms: None,
        time_ms: t,
        rate: 1.0,
        paused: false,
        fps: 240.0,
        frame_ms: 4.2,
        window: WINDOW,
        offset_ms: 0.0,
        offset_age_ms: None,
        auto: false,
        debug: false,
        practice: PracticeView::default(),
        keys: KeyOverlay::new(),
        mods: ModList::default(),
        board: None,
    }
}

/// Pixels of the counters' corner (score at the top right, combo at the bottom left) that are lit.
fn lit(r: &mut Renderer, scene: &Scene) -> (usize, usize) {
    r.render(scene).expect("frame");
    r.settle();
    let img = r.read_pixels().expect("pixels");
    let count = |x0: u32, y0: u32, x1: u32, y1: u32| {
        let mut n = 0;
        for y in y0..y1 {
            for x in x0..x1 {
                let p = img.get_pixel(x, y).0;
                if p[0] as u32 + p[1] as u32 + p[2] as u32 > 450 {
                    n += 1;
                }
            }
        }
        n
    };
    (count(WINDOW[0] as u32 - 420, 0, WINDOW[0] as u32, 110), count(0, WINDOW[1] as u32 - 130, 300, WINDOW[1] as u32))
}

#[test]
fn counter_digits_draw_from_the_first_frame_after_a_restart() {
    let Some(assets) = osu_app::skin::asset_dir() else {
        skipped!("lazer's extracted resources are not here");
        return;
    };
    let Ok(mut r) = pollster::block_on(Renderer::new_offscreen(WINDOW[0] as u32, WINDOW[1] as u32, RenderConfig::default())) else {
        skipped!("no GPU adapter");
        return;
    };
    let bytes = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/maps/linear.osu")).expect("reference map");
    let map = Arc::new(load_playable(&bytes, &Mods::none()).expect("map"));
    let mut pf = Playfield::new((*map).clone());
    let assets_none = Assets::default();
    let trail = osu_app::cursor::Trail::new();
    let keys = KeyOverlay::new();
    let mods = Mods::none();
    // the game's setting: one renderer, the registry's pixels go once uploaded
    osu_render::release_ui_pixels_after_upload(true);
    let mut hud = LazerHud::load(&assets).expect("lazer's HUD fonts and textures");
    r.prewarm_ui_images(hud.prewarm_images());
    hud.begin_play(HudSkin::Argon);
    let mut play = PlayMode::new(Arc::clone(&map));
    let t0 = map.objects[0].start_time;
    let mut lit_after: Vec<(String, (usize, usize))> = Vec::new();
    // the same few frames after the start, after one restart and after a second
    for attempt in 0..3 {
        if attempt > 0 {
            play.reset();
            hud.begin_play(HudSkin::Argon);
        }
        for i in 0..6 {
            let t = t0 - 800.0 + f64::from(i) * 16.0;
            let input = InputFrame { cursor: [256.0, 192.0], mouse_seen: true, ..InputFrame::default() };
            play.frame(t, &input);
            let view = PlayView { pf: &pf, t, input: &input, keys: &keys, window: WINDOW, mods: &mods, rate: 1.0, auto: false, hold: Default::default() };
            hud.update(&mut play, &view);
            let mut scene = Scene::new();
            let ctx = DrawCtx { assets: &assets_none, judge: &play, legacy: None };
            compose(&mut scene, &mut pf, t, &input, &trail, &info(t), &ctx, Some(&mut hud), None);
            let n = lit(&mut r, &scene);
            lit_after.push((format!("attempt {attempt} frame {i}"), n));
        }
    }
    for (name, n) in &lit_after {
        println!("{name}: lit pixels (score corner, combo corner) {n:?}");
    }
    let first = lit_after[5].1;
    assert!(first.0 > 200, "the score digits draw in a play: {first:?}");
    for (name, n) in &lit_after[6..] {
        assert!(n.0 * 10 >= first.0 * 7, "{name}: the score corner is as lit as before the restart: {n:?} vs {first:?}");
    }
}

fn digit_stack(colour: u8) -> (tempfile::TempDir, osu_skin::SkinStack) {
    let dir = tempfile::tempdir().expect("temp folder");
    for d in 0..10u8 {
        image::RgbaImage::from_pixel(24, 32, image::Rgba([255, 255, 255, 255])).save(dir.path().join(format!("score-{d}.png"))).expect("picture");
    }
    image::RgbaImage::from_pixel(64, 8, image::Rgba([colour, 20, 20, 255])).save(dir.path().join("scorebar-bg.png")).expect("picture");
    let user = osu_skin::Skin::from_folder(dir.path(), osu_skin::SkinOptions::default()).expect("skin folder");
    (dir, osu_skin::SkinStack::new(user, None))
}

/// The same with a file skin's number glyphs (their pictures belong to the skin and are freed with it).
#[test]
fn file_skin_digits_draw_from_the_first_frame_after_restarts_and_reloads() {
    let Some(assets) = osu_app::skin::asset_dir() else {
        skipped!("lazer's extracted resources are not here");
        return;
    };
    let Ok(mut r) = pollster::block_on(Renderer::new_offscreen(WINDOW[0] as u32, WINDOW[1] as u32, RenderConfig::default())) else {
        skipped!("no GPU adapter");
        return;
    };
    let bytes = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/maps/linear.osu")).expect("reference map");
    let map = Arc::new(load_playable(&bytes, &Mods::none()).expect("map"));
    let mut pf = Playfield::new((*map).clone());
    let assets_none = Assets::default();
    let trail = osu_app::cursor::Trail::new();
    let keys = KeyOverlay::new();
    let mods = Mods::none();
    let mut hud = LazerHud::load(&assets).expect("lazer's HUD fonts and textures");
    let mut play = PlayMode::new(Arc::clone(&map));
    let t0 = map.objects[0].start_time;
    let mut dirs = Vec::new();
    let mut results = Vec::new();
    // attempt 0: first load; 1: an instant restart; 2: the skin read again (same name, as a retry through the loader does after a
    // skin change); 3: another skin and back
    for attempt in 0..4 {
        match attempt {
            0 | 2 => {
                let (dir, stack) = digit_stack(40);
                dirs.push(dir);
                r.prewarm_new_ui_images(|_| hud.load_skin_stack("same", stack).expect("skin"));
            }
            3 => {
                let (dir, stack) = digit_stack(90);
                dirs.push(dir);
                r.prewarm_new_ui_images(|_| hud.load_skin_stack("other", stack).expect("skin"));
            }
            _ => {}
        }
        if attempt > 0 {
            play.reset();
        }
        hud.begin_play(HudSkin::Legacy);
        r.prewarm_ui_images(hud.prewarm_images());
        for i in 0..6 {
            let t = t0 - 800.0 + f64::from(i) * 16.0;
            let input = InputFrame { cursor: [256.0, 192.0], mouse_seen: true, ..InputFrame::default() };
            play.frame(t, &input);
            let view = PlayView { pf: &pf, t, input: &input, keys: &keys, window: WINDOW, mods: &mods, rate: 1.0, auto: false, hold: Default::default() };
            hud.update(&mut play, &view);
            let mut scene = Scene::new();
            let ctx = DrawCtx { assets: &assets_none, judge: &play, legacy: None };
            compose(&mut scene, &mut pf, t, &input, &trail, &info(t), &ctx, Some(&mut hud), None);
            r.release_dropped_ui_images();
            let n = lit(&mut r, &scene);
            println!("attempt {attempt} frame {i}: lit {n:?}");
            results.push((attempt, i, n));
        }
    }
    let reference = results[5].2;
    assert!(reference.0 > 100, "the file skin's score digits draw in a play: {reference:?}");
    for (attempt, i, n) in &results[6..] {
        assert!(n.0 * 10 >= reference.0 * 7, "attempt {attempt} frame {i}: the score corner is as lit as in the first attempt: {n:?} vs {reference:?}");
    }
}
