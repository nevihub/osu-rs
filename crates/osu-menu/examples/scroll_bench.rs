//! Menu cost while the song list scrolls: `Menu::update` + `Menu::build` and `Renderer::render` (offscreen), per frame.
//! `cargo run -p osu-menu --release --example scroll_bench -- [index.json] [frames]`
//! Default index: `reference/library/index.json` (the user's library, copied; 4029 sets). Pictures are loaded as the app
//! does, so thumbnails and backgrounds are on screen.

use osu_library::Library;
use osu_menu::{Event, Menu};
use osu_render::{RenderConfig, Renderer, Scene};
use std::path::PathBuf;
use std::time::Instant;

const THUMB: [u32; 2] = [192, 144];
const BG: [u32; 2] = [1280, 720];

fn pump(menu: &mut Menu, lib: &Library, r: &mut Renderer) {
    for want in menu.take_image_wants() {
        match lib.read_file(want.set, &want.file) {
            Ok(bytes) => {
                let [w, h] = [want.slot.size[0] as u32, want.slot.size[1] as u32];
                let px = image::load_from_memory(&bytes).map(|i| i.resize_to_fill(w, h, image::imageops::FilterType::Triangle).to_rgba8().into_raw()).ok();
                match px {
                    Some(px) => {
                        if menu.accept_image(want.key, want.ticket) {
                            r.update_image(want.slot.id, &px, w, h);
                        }
                    }
                    None => menu.image_failed(want.key, want.ticket),
                }
            }
            Err(_) => menu.image_failed(want.key, want.ticket),
        }
    }
}

fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() - 1) as f64 * p) as usize]
}

fn main() {
    let index = std::env::args().nth(1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reference/library/index.json"));
    let frames: usize = std::env::args().nth(2).and_then(|s| s.parse().ok()).unwrap_or(1000);
    let lib = Library::open(Some(&index), &std::env::temp_dir().join("osu-rs-scrollbench-songs")).expect("library");
    let (w, h) = (1920, 1080);
    let t = Instant::now();
    let mut r = pollster::block_on(Renderer::new_offscreen(w, h, RenderConfig::default())).expect("gpu");
    println!("renderer creation {:?}", t.elapsed());
    let mut menu = Menu::new(&lib);
    menu.draw_cursor = true;
    let thumbs: Vec<_> = (0..40).filter_map(|_| r.reserve_image(THUMB[0], THUMB[1]).map(|id| osu_menu::Img { id, size: [THUMB[0] as f32, THUMB[1] as f32] })).collect();
    let bgs: Vec<_> = (0..2).filter_map(|_| r.reserve_image(BG[0], BG[1]).map(|id| osu_menu::Img { id, size: [BG[0] as f32, BG[1] as f32] })).collect();
    menu.set_thumb_slots(thumbs);
    menu.set_background_slots(bgs);
    menu.handle(Event::MouseMove { x: 1300.0, y: 240.0 });
    let mut scene = Scene::new();
    for _ in 0..120 {
        menu.update(1.0 / 60.0);
        scene.clear();
        menu.build(&mut scene, w, h);
        pump(&mut menu, &lib, &mut r);
        r.render(&scene).expect("render");
        r.wait_idle();
    }
    let (mut build, mut render, mut total) = (Vec::new(), Vec::new(), Vec::new());
    let mut last = osu_render::FrameStats::default();
    let mut shapes = 0;
    for i in 0..frames {
        if i % 25 == 0 {
            menu.handle(Event::Wheel(if (i / 25) % 2 == 0 { -3.0 } else { 3.0 }));
        }
        let t0 = Instant::now();
        menu.update(1.0 / 144.0);
        scene.clear();
        menu.build(&mut scene, w, h);
        let tb = t0.elapsed();
        shapes = scene.len();
        let st = r.render(&scene).expect("render");
        last = st;
        build.push(tb.as_secs_f64() * 1e6);
        render.push(st.cpu_time.as_secs_f64() * 1e6);
        total.push(t0.elapsed().as_secs_f64() * 1e6);
        if i % 16 == 15 {
            r.wait_idle();
        }
        pump(&mut menu, &lib, &mut r);
    }
    r.wait_idle();
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    println!(
        "{frames} frames: update+build mean {:.1} us p50 {:.1} p99 {:.1} | render cpu mean {:.1} p50 {:.1} p99 {:.1} | total p50 {:.1} p99 {:.1} us | {shapes} shapes, {} draw calls, {} pipeline switches, {} KiB uploaded/frame (last)",
        mean(&build),
        pct(&mut build, 0.5),
        pct(&mut build, 0.99),
        mean(&render),
        pct(&mut render, 0.5),
        pct(&mut render, 0.99),
        pct(&mut total, 0.5),
        pct(&mut total, 0.99),
        last.draw_calls,
        last.pipeline_switches,
        last.bytes_uploaded / 1024
    );
    println!("image memory {:?}", r.image_memory());
}
