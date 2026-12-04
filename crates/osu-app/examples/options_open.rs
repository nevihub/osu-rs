//! The options panel, offscreen on the real GPU (it needs the user's stable fonts in `.assets/fonts`).
//! `cargo run -p osu-app --release --example options_open [warm] [png=<file>] [scroll=<design px>] [bg=<png>]`
//! Without arguments it prints the first-open cost (the first `paint`). With `warm` the fonts are decoded first by
//! `ui_assets::warm_up`, as the game does at start-up. With `png=` it saves the 1920 x 1080 picture there (a flat
//! grey stands in for the menu behind the panel unless `bg=` names a picture); `scroll=` puts the panel at that scroll.
use osu_app::options::Options;
use osu_render::{RenderConfig, Renderer, Scene};
use std::time::{Duration, Instant};

fn arg(name: &str) -> Option<String> {
    std::env::args().find_map(|a| a.strip_prefix(&format!("{name}=")).map(str::to_string))
}

fn main() {
    let warm = std::env::args().any(|a| a == "warm");
    let mut r = pollster::block_on(Renderer::new_offscreen(1920, 1080, RenderConfig::default())).expect("gpu");
    if warm {
        osu_app::ui_assets::warm_up();
        std::thread::sleep(Duration::from_millis(1500));
    }
    let mut o = Options::default();
    o.set_open(true);
    let png = arg("png");
    if png.is_some() {
        // A finished slide, so that the panel is in place.
        o.finish_slide();
    }
    if let Some(s) = arg("scroll").and_then(|s| s.parse::<f32>().ok()) {
        o.set_scroll(s);
    }
    if let Some(q) = arg("query") {
        // Typed as the window would give it: one key down per character.
        for c in q.chars() {
            let code = if c == ' ' { winit::keyboard::KeyCode::Space } else { winit::keyboard::KeyCode::KeyA };
            o.key_event(code, Some(&c.to_string()), false);
        }
    }
    let mut scene = Scene::new();
    if let Some(path) = png {
        match arg("bg").and_then(|p| image::open(p).ok()) {
            Some(img) => {
                let img = img.to_rgba8();
                let (w, h) = img.dimensions();
                let id = r.add_image(img.as_raw(), w, h).expect("bg");
                scene.set_window_space(true);
                scene.image(id, [960.0, 540.0], [1920.0, 1080.0], 0.0, [1.0; 4], osu_render::Blend::Alpha);
            }
            None => {
                scene.set_window_space(true);
                scene.rect([0.0, 0.0], [1920.0, 1080.0], [0.5, 0.5, 0.5, 1.0]);
            }
        }
        scene.set_window_space(false);
        o.paint(&mut scene, &mut r, [0.0, 0.0]);
        r.render(&scene).expect("render");
        r.read_pixels().expect("pixels").save(&path).expect("save");
        println!("wrote {path}");
        return;
    }
    let t = Instant::now();
    o.paint(&mut scene, &mut r, [0.0, 0.0]);
    println!("options first open (warm={warm}): {:.2} ms", t.elapsed().as_secs_f64() * 1000.0);
}
