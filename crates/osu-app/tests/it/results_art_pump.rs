//! A direct Lazer play's deferred results art (`play_ui`) is never uploaded in one frame: the pictures decode
//! on a background thread and upload a few a frame, and the results screen opens only once they are all up.
//! This drives that pump frame by frame on an offscreen renderer (the loop that showed the pending change's
//! ~500 ms one-frame upload). Run with `OSU_RS_UI_SKIN=<.assets/stable-skin>` so the skin's own results art
//! (ranking panel included) is used: a machine with no skin the picker can open has nothing to pace.

use osu_app::ui_assets::{RESULTS_PER_PUMP_MAX, UiAssets};
use osu_render::{RenderConfig, Renderer, Scene};
use std::time::{Duration, Instant};

fn median_empty_frame_ms(r: &mut Renderer) -> f64 {
    let scene = Scene::new();
    let mut times = Vec::new();
    for _ in 0..30 {
        let t = Instant::now();
        r.render(&scene).expect("empty frame");
        times.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(|a, b| a.partial_cmp(b).unwrap());
    times[times.len() / 2]
}

fn uploaded(ui: &UiAssets) -> usize {
    ui.tex.len() + ui.glyphs.len() + ui.back_frames.len()
}

#[test]
fn results_art_uploads_paced_over_frames() {
    let Ok(mut r) = pollster::block_on(Renderer::new_offscreen(64, 64, RenderConfig::default())) else {
        skipped!("no GPU adapter");
        return;
    };
    let median = median_empty_frame_ms(&mut r);
    let mut ui = UiAssets::load_play(&mut r);
    assert_eq!(uploaded(&ui), 0, "a direct Lazer play starts with none of the results art");

    let (mut frames, mut max_pump_ms) = (0usize, 0.0f64);
    loop {
        let before = uploaded(&ui);
        let t = Instant::now();
        let done = ui.pump_results(&mut r, Duration::from_micros(500));
        max_pump_ms = max_pump_ms.max(t.elapsed().as_secs_f64() * 1000.0);
        frames += 1;
        let delta = uploaded(&ui) - before;
        assert!(delta <= RESULTS_PER_PUMP_MAX, "frame {frames}: {delta} results pictures in one frame (the one-frame upload is back)");
        if done {
            break;
        }
        assert!(frames < 100_000, "the paced upload never finished");
        if delta == 0 {
            std::thread::sleep(Duration::from_millis(1)); // the decode is running; real frames tick at the refresh rate
        }
    }
    let total = uploaded(&ui);
    println!("HITCH_LOOP median_empty_frame_ms={median:.3} paced_frames={frames} total_pictures={total} max_pump_ms={max_pump_ms:.3}");
    if total == 0 {
        eprintln!("results art pump: no skin results art on this machine (no skin the picker can open); nothing to pace");
        return;
    }
    assert!(frames > 1, "all {total} results pictures landed in a single frame");
    // Generous on purpose (a loaded machine, one large picture, one 64 MiB page allocation): the structural
    // cap above is the guard; this only catches a whole-art frame again (~500-600 ms against a ~0.1 ms median).
    assert!(max_pump_ms <= median + 50.0, "slowest pump frame {max_pump_ms:.3} ms against a {median:.3} ms median empty frame");

    println!("pump image pages: {:?}", r.image_memory());
    // The paced upload lands exactly what the one-shot full load lands.
    let full = UiAssets::load(&mut r);
    assert_eq!(ui.tex.len(), full.tex.len(), "skin pictures");
    assert_eq!(ui.glyphs.len(), full.glyphs.len(), "score glyphs");
    assert_eq!(ui.back_frames.len(), full.back_frames.len(), "menu-back frames");
    assert_eq!(ui.skin_results, full.skin_results, "the skin results panel verdict");
    drop(r);
    drop(full);
    drop(ui);
    // A fresh one-shot load's pages, then freeing them gives the memory back and the pump brings
    // the art back (the star is the load's alone, so the count comes back one short of the load's).
    let mut r2 = pollster::block_on(Renderer::new_offscreen(64, 64, RenderConfig::default())).expect("renderer2");
    let t0 = Instant::now();
    let mut fresh = UiAssets::load(&mut r2);
    let loaded = r2.image_memory();
    println!("load image pages: {loaded:?} in {:.3} ms", t0.elapsed().as_secs_f64() * 1000.0);
    assert!(loaded.bytes > 0, "the load uploaded no picture pages");
    fresh.free_pictures(&mut r2);
    let freed = r2.image_memory();
    println!("after free_pictures: {freed:?}");
    assert!(freed.bytes < loaded.bytes, "freeing the art must give its pages back");
    assert!(fresh.tex.is_empty() && fresh.glyphs.is_empty() && fresh.back_frames.is_empty() && fresh.star.is_none(), "the art is forgotten");
    fresh.load_results(&mut r2);
    let reloaded = r2.image_memory();
    println!("after reload: {reloaded:?}");
    assert_eq!(reloaded.images, loaded.images - 1, "the pump uploads the art again (the star was the load's alone)");
}
