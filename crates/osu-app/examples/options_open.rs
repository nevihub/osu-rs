//! First-open cost of the options panel (its first `paint`, which loads the Torus fonts), offscreen on the real GPU.
//! `cargo run -p osu-app --release --example options_open [warm]`: with `warm` the fonts are decoded first by
//! `ui_assets::warm_up`, as the game does at start-up; without it the panel pays for any decode itself.
use osu_app::options::Options;
use osu_render::{RenderConfig, Renderer, Scene};
use std::time::{Duration, Instant};

fn main() {
    let warm = std::env::args().any(|a| a == "warm");
    let mut r = pollster::block_on(Renderer::new_offscreen(1920, 1080, RenderConfig::default())).expect("gpu");
    if warm {
        osu_app::ui_assets::warm_up();
        std::thread::sleep(Duration::from_millis(1500));
    }
    let mut o = Options::default();
    o.set_open(true);
    let mut scene = Scene::new();
    let t = Instant::now();
    o.paint(&mut scene, &mut r, [0.0, 0.0]);
    println!("options first open (warm={warm}): {:.2} ms", t.elapsed().as_secs_f64() * 1000.0);
}
