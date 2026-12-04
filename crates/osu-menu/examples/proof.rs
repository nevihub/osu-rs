//! Pictures and speed numbers from the user's real library (local only).
//! `cargo run -p osu-menu --release --example proof` writes `crates/osu-menu/proof/*.png` and prints timings.
//! Without `reference/library/index.json` it prints a notice and does nothing.

use osu_library::Library;
use osu_menu::{Event, Key, Menu, PlayOptions};
use osu_render::{RenderConfig, Renderer, Scene};
use std::path::{Path, PathBuf};
use std::time::Instant;

fn shot(r: &mut Renderer, menu: &mut Menu, w: u32, h: u32, name: &str, dir: &Path) {
    r.resize(w, h);
    let mut scene = Scene::new();
    for _ in 0..30 {
        menu.update(0.05);
    }
    menu.build(&mut scene, w, h);
    r.render(&scene).expect("render");
    let img = r.read_pixels().expect("pixels");
    img.save(dir.join(name)).expect("save");
    println!("{name}: {}x{} rows_built={} shapes={}", w, h, menu.stats().rows_built, menu.stats().shapes);
}

fn type_text(menu: &mut Menu, s: &str) {
    menu.handle(Event::Text(s.to_string()));
}

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let index = root.join("../../reference/library/index.json");
    if !index.exists() {
        println!("SKIPPED: {} is absent", index.display());
        return;
    }
    let dir = root.join("proof");
    std::fs::create_dir_all(&dir).unwrap();
    let songs = std::env::temp_dir().join("osu-menu-proof-no-songs");
    let t = Instant::now();
    let lib = Library::open(Some(&index), &songs).expect("open library");
    println!("library open: {:.1} ms ({} sets)", t.elapsed().as_secs_f64() * 1e3, lib.sets().len());
    let t = Instant::now();
    let mut menu = Menu::new(&lib);
    println!("Menu::new: {:.2} ms", t.elapsed().as_secs_f64() * 1e3);

    let mut r = pollster::block_on(Renderer::new_offscreen(1280, 720, RenderConfig::default())).expect("gpu");
    println!("adapter: {}", r.adapter_name());

    // 1. the list with a set open, a few sets down
    for _ in 0..12 {
        menu.handle(Event::Key(Key::Down));
    }
    menu.handle(Event::Key(Key::Right));
    menu.set_options(PlayOptions::default());
    shot(&mut r, &mut menu, 1280, 720, "01-list.png", &dir);

    // 2. a search with few results (first letters of an early title)
    menu.set_query("");
    let (set, _) = menu.selection().map(|d| lib.difficulty(d).unwrap()).unwrap();
    let word = set.title.split_whitespace().next().unwrap_or("a").to_string();
    type_text(&mut menu, &word);
    println!("search '{}' -> {:?}", word, menu.result_counts());
    shot(&mut r, &mut menu, 1280, 720, "02-search.png", &dir);

    // 3. stars filter
    menu.set_query("");
    type_text(&mut menu, "stars>6.5 bpm>=200");
    println!("search 'stars>6.5 bpm>=200' -> {:?}", menu.result_counts());
    shot(&mut r, &mut menu, 1280, 720, "03-stars-filter.png", &dir);

    // 4. options strip changed
    menu.set_query("");
    menu.handle(Event::Key(Key::Down));
    for _ in 0..5 { menu.handle(Event::Key(Key::F(2))); }
    menu.handle(Event::Key(Key::F(4)));
    menu.handle(Event::Key(Key::F(5)));
    menu.handle(Event::Key(Key::F(6)));
    for _ in 0..3 { menu.handle(Event::Key(Key::F(8))); }
    menu.handle(Event::Key(Key::F(6)));
    menu.handle(Event::Key(Key::F(6)));
    for _ in 0..4 { menu.handle(Event::Key(Key::F(7))); }
    menu.handle(Event::MouseMove { x: 900.0, y: 300.0 });
    shot(&mut r, &mut menu, 1280, 720, "04-options.png", &dir);

    // 5. 1920x1080
    shot(&mut r, &mut menu, 1920, 1080, "05-1080p.png", &dir);
    shot(&mut r, &mut menu, 2560, 1440, "06-1440p.png", &dir);
    shot(&mut r, &mut menu, 1280, 720, "07-720p-again.png", &dir);

    // The set with Japanese characters, if any.
    if let Some(i) = lib.sets().iter().position(|s| !(s.title.clone() + &s.artist + &s.creator).is_ascii()) {
        let w = lib.sets()[i].title.split_whitespace().next().unwrap_or("").to_string();
        let _ = w;
        menu.set_query("");
        let d = osu_library::DifficultyRef { set: osu_library::SetId(i), index: 0 };
        menu.select(d);
        shot(&mut r, &mut menu, 1280, 720, "08-non-latin.png", &dir);
    }

    // ---- speed ----
    let mut menu = Menu::new(&lib);
    let q = "abcdefghij";
    let mut worst = 0.0f64;
    let mut worst_c = ' ';
    let mut total = 0.0;
    for c in q.chars() {
        let t = Instant::now();
        menu.handle(Event::Text(c.to_string()));
        let ms = t.elapsed().as_secs_f64() * 1e3;
        total += ms;
        if ms > worst {
            worst = ms;
            worst_c = c;
        }
    }
    println!("keystrokes of '{q}': worst {worst:.3} ms (at '{worst_c}'), mean {:.3} ms", total / 10.0);
    // from empty: the first letter on the full library, repeated for several letters
    for q in ["a", "e", "the", "stars>5", "length>2:00 bpm<150"] {
        menu.set_query("");
        let t = Instant::now();
        menu.set_query(q);
        println!("query '{q}' from empty: {:.3} ms -> {:?}", t.elapsed().as_secs_f64() * 1e3, menu.result_counts());
    }
    menu.set_query("");
    menu.set_query(""); // warm
    let mut scene = Scene::new();
    menu.build(&mut scene, 1920, 1080);
    let frames = 600;
    let mut worst = 0.0f64;
    let mut sum = 0.0f64;
    for i in 0..frames {
        // fast scrolling: wheel every frame, down and up
        menu.handle(Event::Wheel(if (i / 150) % 2 == 0 { -3.0 } else { 3.0 }));
        let t = Instant::now();
        menu.update(1.0 / 144.0);
        scene.clear();
        menu.build(&mut scene, 1920, 1080);
        let ms = t.elapsed().as_secs_f64() * 1e3;
        sum += ms;
        worst = worst.max(ms);
    }
    println!("update+build while scrolling (1920x1080, {frames} frames): mean {:.3} ms, worst {:.3} ms, rows {} shapes {}", sum / frames as f64, worst, menu.stats().rows_built, menu.stats().shapes);
    // detail read
    let t = Instant::now();
    let mut n = 0;
    for _ in 0..40 {
        menu.handle(Event::Key(Key::Down));
        menu.update(0.1);
        n += 1;
    }
    println!("select + detail read (cold, {} moves): mean {:.3} ms", n, t.elapsed().as_secs_f64() * 1e3 / n as f64);
    // AR filter scan
    menu.set_query("ar>=9.5 stars>6");
    let t = Instant::now();
    let mut ticks = 0;
    while menu.scanning() > 0 || ticks == 0 {
        menu.update(1.0 / 60.0);
        ticks += 1;
        if ticks > 100_000 { break; }
    }
    println!("'ar>=9.5 stars>6': {:?} after {} updates, {:.0} ms wall, worst-case budget 2 ms each", menu.result_counts(), ticks, t.elapsed().as_secs_f64() * 1e3);
}
